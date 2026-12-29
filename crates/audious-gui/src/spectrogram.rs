//! The Spectrogram visualizer: a picture of the music's recent past. Every moment is one thin
//! column, bass at the bottom and treble at the top, colored by how loud each pitch was. New
//! columns appear at the right edge and push the older ones to the left, so a held note draws a
//! line, a drum beat a stripe, and a rising note a slope.
//!
//! Theme Spectrogram and Dynamic Spectrogram are the same picture in the theme's colors and in
//! the colors of the playing track's cover (see [`SpectrogramColors`]).
//!
//! The idea comes from the "voiceprint" in Audacious's Winamp skins (audacious-plugins,
//! `src/skins-qt/vis.cc`), a tiny scrolling picture with a "fire" color version. None of its code
//! is used. The loudness of each pitch is measured as for the Spectrum visualizer (see
//! [`crate::spectrum::measure`]), and quiet music is turned up in the same way.
//!
//! The picture is kept as *tiles*: small images of [`TILE_COLUMNS`] columns side by side. A full
//! tile never changes, so the graphics card keeps it and only draws it further to the left each
//! frame. Only the newest tile is made again when a column joins it.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
	App, Bounds, ContentMask, Corners, Hsla, Pixels, RenderImage, Rgba, Window, fill, point, px,
	rgb, size,
};
use image::{Frame, ImageBuffer};

use crate::lava_lamp::{hot_zone_color, mix};
use crate::spectrum::{adjust_boost, level_from_db, window_len};
use crate::state::Transport;
use crate::valleys::PICTURE_LEAD;

/// How many pitches each column shows: about two for every semitone.
pub const ROWS: usize = 192;
/// How many columns are added each second, and how wide each is in pixels. Together they set how
/// fast the picture moves.
const COLUMNS_PER_SECOND: f32 = 60.0;
const COLUMN_WIDTH: f32 = 2.0;
/// The most columns added in one frame. After a longer gap (the window was hidden, say) the time
/// in between is skipped, as its sound is no longer known.
const MAX_CATCH_UP: usize = 4;
/// How many columns one tile holds, and how many tiles are kept: enough to fill a band 5120
/// pixels wide.
const TILE_COLUMNS: usize = 16;
const MAX_TILES: usize = 160;
/// How far the picture is turned up at first, in decibels: about right for most music, so the
/// first seconds aren't too dark while [`adjust_boost`] finds the best setting.
const FIRST_BOOST: f32 = 15.0;
/// In the theme's and the cover's colors, sounds less hot than this fade into the background.
const FADE_BELOW: f32 = 0.4;

/// The Spectrogram's own colors at evenly spaced levels, from silence to the loudest: black,
/// violet, red, orange and pale yellow, like glowing metal.
const HEAT: [u32; 6] = [0x000000, 0x1f0c48, 0x7a1b6d, 0xd8433e, 0xfba40a, 0xfcffc4];

/// Which colors a spectrogram is painted in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpectrogramColors {
	/// Black through violet, red and orange to pale yellow.
	Heat,
	/// The Dynamic Lava Lamp's hot-zone ramp: quiet sounds are `cool`, louder ones `warm`, and the
	/// loudest a core that is lighter on a `dark` background and darker on a light one. The
	/// quietest fade into `background`, or into the band's theme background if it is `None`.
	HotZones {
		cool: Hsla,
		warm: Hsla,
		dark: bool,
		background: Option<Hsla>,
	},
}

impl SpectrogramColors {
	/// The color of a sound at `level`, from 0 (silence) to 1 (the loudest).
	fn at(self, level: f32) -> Hsla {
		let level = level.clamp(0.0, 1.0);
		match self {
			SpectrogramColors::Heat => {
				let place = level * (HEAT.len() - 1) as f32;
				let below = (place as usize).min(HEAT.len() - 2);
				let color = |i: usize| rgb(HEAT[i]).into();
				mix(color(below), color(below + 1), place - below as f32)
			}
			SpectrogramColors::HotZones {
				cool, warm, dark, ..
			} => {
				// Most of the music lies around the middle levels. Squaring makes those darker, so
				// that the loudest notes stand out.
				let hotness = level * level;
				hot_zone_color(cool, warm, dark, hotness).opacity((hotness / FADE_BELOW).min(1.0))
			}
		}
	}

	/// The color painted behind the picture, if it isn't the band's own.
	fn background(self) -> Option<Hsla> {
		match self {
			SpectrogramColors::Heat => None,
			SpectrogramColors::HotZones { background, .. } => background,
		}
	}

	/// The color of every level a column can hold, as the blue, green, red and see-through bytes
	/// GPUI wants in an image.
	fn palette(self) -> Vec<[u8; 4]> {
		(0..=u8::MAX)
			.map(|level| {
				let color = Rgba::from(self.at(f32::from(level) / 255.0));
				[color.b, color.g, color.r, color.a].map(|part| (part * 255.0).round() as u8)
			})
			.collect()
	}
}

/// How loud each pitch was at one moment, bass first, from 0 (silence) to 255 (the loudest).
type Column = [u8; ROWS];

/// Up to [`TILE_COLUMNS`] columns, oldest first, and the image made from them.
#[derive(Default)]
struct Tile {
	columns: Vec<Column>,
	/// `None` until the tile is painted, and again whenever it changes. An `Arc` is a shared
	/// pointer: GPUI holds the same image while drawing it.
	image: Option<Arc<RenderImage>>,
}

impl Tile {
	/// Whether there is nothing to see in this tile.
	fn is_silent(&self) -> bool {
		self.columns.iter().flatten().all(|&level| level == 0)
	}

	/// This tile's image, one column of the music being `column_width` pixels wide in it.
	fn draw(&self, palette: &[[u8; 4]], column_width: usize) -> Option<Arc<RenderImage>> {
		let width = self.columns.len() * column_width;
		let mut pixels = Vec::with_capacity(width * IMAGE_ROWS * 4);
		for y in 0..IMAGE_ROWS {
			let row = row_at(y);
			for column in &self.columns {
				let color = palette[usize::from(column[row])];
				for _ in 0..column_width {
					pixels.extend_from_slice(&color);
				}
			}
		}
		let picture = ImageBuffer::from_raw(width as u32, IMAGE_ROWS as u32, pixels)?;
		Some(Arc::new(RenderImage::new(vec![Frame::new(picture)])))
	}
}

/// How many pixels tall a tile's image is: one for each pitch, and one more at the top and bottom.
/// Stretching an image blends each pixel with the next, and at the very edge the next one belongs
/// to some other image. The two extra rows sit there instead, just outside the band.
const IMAGE_ROWS: usize = ROWS + 2;

/// Which pitch (0 the lowest) is drawn `y` pixels from the top of a tile's image.
fn row_at(y: usize) -> usize {
	(ROWS - y.min(ROWS)).min(ROWS - 1)
}

/// The Spectrogram's picture: the last moments of music.
pub struct Spectrogram {
	/// The oldest tile first. All but the last are full.
	tiles: VecDeque<Tile>,
	/// How much of the next column's time has passed, from 0 to 1.
	next_column: f32,
	/// How far quiet music is turned up (or, below 0, loud music down), in decibels.
	boost: f32,
	/// What the tiles' images were drawn with: the colors and how many screen pixels wide a column
	/// is. When either changes, they are all drawn again.
	drawn_with: Option<(SpectrogramColors, usize)>,
	/// The color of each level (see [`SpectrogramColors::palette`]).
	palette: Vec<[u8; 4]>,
	/// Images no longer needed, to be freed on the graphics card at the next painting.
	unused: Vec<Arc<RenderImage>>,
}

impl Default for Spectrogram {
	fn default() -> Self {
		Self {
			tiles: VecDeque::new(),
			next_column: 0.0,
			boost: FIRST_BOOST,
			drawn_with: None,
			palette: Vec::new(),
			unused: Vec::new(),
		}
	}
}

impl Spectrogram {
	/// Move the picture on by `elapsed`. `listen` measures how loud each of the [`ROWS`] pitches
	/// is, in decibels, in what is heard the given time from now. Paused, the picture stands
	/// still. Stopped, it moves on until the music has left it. Returns whether to keep animating.
	pub fn advance(
		&mut self,
		elapsed: Duration,
		transport: Transport,
		listen: impl Fn(Duration) -> Vec<f32>,
	) -> bool {
		let resting = transport == Transport::Stopped && self.tiles.iter().all(Tile::is_silent);
		if transport == Transport::Paused || resting {
			return false;
		}
		let due = self.next_column + elapsed.as_secs_f32() * COLUMNS_PER_SECOND;
		self.next_column = due.fract();
		let count = (due as usize).min(MAX_CATCH_UP);
		let column_time = Duration::from_secs_f32(1.0 / COLUMNS_PER_SECOND);
		for newer in (0..count).rev() {
			// With several columns to add, the older ones show slightly older sound.
			let age = column_time.mul_f32(newer as f32 + self.next_column);
			let band_db = if transport == Transport::Playing {
				listen(PICTURE_LEAD.saturating_sub(age))
			} else {
				Vec::new()
			};
			self.boost = adjust_boost(self.boost, &band_db, column_time);
			self.push(self.column(&band_db));
		}
		true
	}

	/// The column for these loudnesses (in decibels, bass first). Missing ones are silent.
	fn column(&self, band_db: &[f32]) -> Column {
		std::array::from_fn(|row| {
			band_db.get(row).map_or(0, |db| {
				(level_from_db(db + self.boost) * 255.0).round() as u8
			})
		})
	}

	/// Add the newest column, and drop the oldest tile if there are too many.
	fn push(&mut self, column: Column) {
		match self.tiles.back_mut() {
			Some(tile) if tile.columns.len() < TILE_COLUMNS => {
				tile.columns.push(column);
				self.unused.extend(tile.image.take());
			}
			_ => self.tiles.push_back(Tile {
				columns: vec![column],
				image: None,
			}),
		}
		if self.tiles.len() > MAX_TILES {
			let oldest = self.tiles.pop_front();
			self.unused.extend(oldest.and_then(|tile| tile.image));
		}
	}

	/// Forget the images drawn so far, so they are drawn again when next painted.
	fn forget_images(&mut self) {
		let images = self.tiles.iter_mut().filter_map(|tile| tile.image.take());
		self.unused.extend(images);
	}

	/// Forget the whole picture and free its images on the graphics card, for when another
	/// visualizer takes over.
	pub fn clear(&mut self, window: &mut Window, cx: &mut App) {
		self.forget_images();
		self.free_unused(window, cx);
		*self = Self::default();
	}

	/// Free the images no longer needed. GPUI waits until they are off the screen.
	fn free_unused(&mut self, window: &mut Window, cx: &mut App) {
		for image in self.unused.drain(..) {
			cx.drop_image(image, Some(&mut *window));
		}
	}

	/// Paint the picture into `bounds` in `colors`, the newest column at the right edge.
	pub fn paint(
		&mut self,
		bounds: Bounds<Pixels>,
		colors: SpectrogramColors,
		window: &mut Window,
		cx: &mut App,
	) {
		if let Some(background) = colors.background() {
			window.paint_quad(fill(bounds, background));
		}
		// Whole screen pixels, so the images are never stretched sideways.
		let scale = window.scale_factor();
		let column_width = (COLUMN_WIDTH * scale).round().max(1.0) as usize;
		if self.drawn_with != Some((colors, column_width)) {
			self.forget_images();
			self.palette = colors.palette();
			self.drawn_with = Some((colors, column_width));
		}
		// The extra row above and below the pitches lands just outside the band.
		let row_height = bounds.size.height / ROWS as f32;
		let top = bounds.top() - row_height;
		let height = row_height * IMAGE_ROWS as f32;
		// In screen pixels. The newest column slides in from beyond the right edge.
		let band_left = (f32::from(bounds.left()) * scale).round();
		let band_right = (f32::from(bounds.right()) * scale).round();
		let hidden = ((1.0 - self.next_column) * column_width as f32).round();
		let mut right = band_right + hidden;
		let palette = &self.palette;
		let unused = &mut self.unused;
		window.with_content_mask(Some(ContentMask { bounds }), |window| {
			// The tiles don't overlap, so they can share one layer, which saves GPUI from working
			// out which lies on top.
			window.paint_layer(|window| {
				for tile in self.tiles.iter_mut().rev() {
					let width = (tile.columns.len() * column_width) as f32;
					let left = right - width;
					if right <= band_left {
						// Out of sight. It is drawn again if the window gets wider.
						unused.extend(tile.image.take());
					} else if !tile.is_silent() {
						if tile.image.is_none() {
							tile.image = tile.draw(palette, column_width);
						}
						if let Some(image) = &tile.image {
							let place = Bounds::new(
								point(px(left / scale), top),
								size(px(width / scale), height),
							);
							// Cloning an `Arc` copies the pointer, not the picture.
							let image = Arc::clone(image);
							let corners = Corners::default();
							if let Err(error) =
								window.paint_image(place, place, corners, image, 0, false)
							{
								log::debug!("couldn't paint a spectrogram tile: {error}");
							}
						}
					}
					right = left;
				}
			});
		});
		self.free_unused(window, cx);
	}
}

/// How many samples to measure for each column at `sample_rate`: twice as many as Spectrum uses,
/// which tells low notes apart better.
pub fn samples_per_column(sample_rate: u32) -> usize {
	window_len(sample_rate) * 2
}

#[cfg(test)]
mod tests {
	use super::*;
	use gpui::{black, hsla};
	use std::cell::RefCell;

	const FRAME: Duration = Duration::from_nanos(16_666_667);

	/// Loud music at every pitch.
	fn loud(_: Duration) -> Vec<f32> {
		vec![-20.0; ROWS]
	}

	fn column_count(picture: &Spectrogram) -> usize {
		picture.tiles.iter().map(|tile| tile.columns.len()).sum()
	}

	fn play(picture: &mut Spectrogram, frames: usize) {
		for _ in 0..frames {
			assert!(picture.advance(FRAME, Transport::Playing, loud));
		}
	}

	#[test]
	fn a_second_of_music_adds_sixty_columns_at_any_frame_rate() {
		for frames in [30u32, 60, 144] {
			let mut picture = Spectrogram::default();
			for _ in 0..frames {
				picture.advance(Duration::from_secs(1) / frames, Transport::Playing, loud);
			}
			let columns = column_count(&picture);
			assert!((59..=60).contains(&columns), "{columns} at {frames} fps");
		}
	}

	#[test]
	fn a_slow_frame_adds_columns_of_older_and_newer_sound() {
		let leads = RefCell::new(Vec::new());
		let mut picture = Spectrogram::default();
		picture.advance(FRAME * 2, Transport::Playing, |lead| {
			leads.borrow_mut().push(lead);
			loud(lead)
		});
		let leads = leads.into_inner();
		assert_eq!(leads.len(), 2);
		assert!(leads[0] < leads[1], "the older sound comes first");
	}

	#[test]
	fn a_long_gap_is_skipped() {
		let mut picture = Spectrogram::default();
		picture.advance(Duration::from_secs(60), Transport::Playing, loud);
		assert_eq!(column_count(&picture), MAX_CATCH_UP);
	}

	#[test]
	fn pausing_keeps_the_picture_still() {
		let mut picture = Spectrogram::default();
		play(&mut picture, 10);
		let columns = column_count(&picture);
		assert!(!picture.advance(FRAME, Transport::Paused, loud));
		assert_eq!(column_count(&picture), columns);
	}

	#[test]
	fn after_a_stop_the_music_leaves_the_picture_and_it_rests() {
		let mut picture = Spectrogram::default();
		assert!(!picture.advance(FRAME, Transport::Stopped, loud));
		play(&mut picture, 40);
		assert!(picture.advance(FRAME, Transport::Stopped, loud));
		let whole_picture = MAX_TILES * TILE_COLUMNS + 40;
		let rested =
			(0..whole_picture * 2).any(|_| !picture.advance(FRAME, Transport::Stopped, loud));
		assert!(rested);
	}

	#[test]
	fn the_picture_never_grows_past_its_limit() {
		let mut picture = Spectrogram::default();
		play(&mut picture, (MAX_TILES + 3) * TILE_COLUMNS);
		assert_eq!(picture.tiles.len(), MAX_TILES);
	}

	#[test]
	fn treble_is_drawn_above_bass_with_the_edges_repeated() {
		assert_eq!(row_at(0), ROWS - 1);
		assert_eq!(row_at(1), ROWS - 1);
		assert_eq!(row_at(2), ROWS - 2);
		assert_eq!(row_at(IMAGE_ROWS - 2), 0);
		assert_eq!(row_at(IMAGE_ROWS - 1), 0);
	}

	#[test]
	fn a_tile_is_drawn_in_the_colors_of_its_levels() {
		let mut column = [0; ROWS];
		column[0] = 255; // only the lowest pitch sounds
		let tile = Tile {
			columns: vec![[0; ROWS], column],
			image: None,
		};
		let image = tile
			.draw(&SpectrogramColors::Heat.palette(), 3)
			.expect("the picture has the right size");
		assert_eq!(image.size(0).width.0, 6);
		assert_eq!(image.size(0).height.0, IMAGE_ROWS as i32);
		let bytes = image.as_bytes(0).expect("there is one frame");
		// Blue, green, red, solid. The first column is silent, the second loud at the bottom.
		let black = [0, 0, 0, 255];
		let brightest = [0xc4, 0xff, 0xfc, 255];
		let bottom = &bytes[bytes.len() - 6 * 4..];
		assert_eq!(bottom[..4], black);
		assert_eq!(bottom[8..12], black);
		assert_eq!(bottom[12..16], brightest);
		assert_eq!(bottom[20..], brightest);
		assert_eq!(bytes[12..16], black, "treble is silent");
	}

	#[test]
	fn louder_heat_is_always_brighter() {
		let brightness = |level: f32| {
			let color = Rgba::from(SpectrogramColors::Heat.at(level));
			0.299 * color.r + 0.587 * color.g + 0.114 * color.b
		};
		for step in 1..=100 {
			let (before, now) = (step as f32 - 1.0, step as f32);
			assert!(brightness(now / 100.0) > brightness(before / 100.0));
		}
	}

	#[test]
	fn silence_shows_the_background_in_theme_and_cover_colors() {
		let colors = SpectrogramColors::HotZones {
			cool: hsla(0.6, 0.5, 0.3, 1.0),
			warm: hsla(0.1, 0.8, 0.5, 1.0),
			dark: true,
			background: Some(black()),
		};
		assert_eq!(colors.at(0.0).a, 0.0);
		assert_eq!(colors.at(1.0).a, 1.0);
	}
}
