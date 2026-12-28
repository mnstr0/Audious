//! The New Canyons visualizer: a flight over a sheet of canyons that shimmers as the angle you see it
//! from changes, while a wide band of light sweeps over it and sets it rippling with the music.
//!
//! The idea comes from the PS3's Canyon music visualizer, looked at afresh: how its presets and its
//! drawing really work, and nothing carried over from Canyon (see [`crate::canyon`]). Only ideas are
//! borrowed. The shapes, numbers, colors and drawing here are our own.
//!
//! - *Color comes from the viewing angle.* There is no sun. Land facing the camera shows one color and
//!   land seen from the side another, so every slope changes as the camera passes (see
//!   [`Shot::color_facing`]).
//! - *A band of light* moves ahead of the camera, wide and soft, and brightest on high ground. The land
//!   carries on past it.
//! - *The land moves.* It ripples around the band, heaves with the music inside it, and far ahead it
//!   stands taller and settles as it comes nearer (see [`crate::new_canyons_land`]).
//! - *The camera looks any way*: down, up, to the side or back, through narrow and very wide lenses
//!   (see [`crate::new_canyons_shots`]).
//! - *Film*: blurred edges away from the focus, a little grain, and in some shots ghosts of the whole
//!   picture.
//!
//! **The music.** How the PS3 feeds music into its land can't be seen in its files, so this part is
//! made up. The bass is on one side of the land and the treble on the other. New land is higher where
//! its part of the music is loud as it appears, and the band of light heaves and glows with what is
//! heard now.
//!
//! **Drawing.** For every few pixels across the picture, the view is followed out over the land from
//! near to far, and only what isn't hidden is painted, as upright rectangles (see
//! [`crate::new_canyons_view`]).
//!
//! **Left out.** GPUI has no shaders of our own and can't read back the last frame, so a true focus blur
//! and true feedback aren't possible. Here only the edges of the land are blurred, and the ghosts are
//! the last few pictures painted again, more coarsely.

use std::sync::Arc;
use std::time::Duration;

use crate::lines::{eased, followed, unit};
use crate::new_canyons_land::{Land, Music};
use crate::new_canyons_shots::{Rgb, Shot, TOUR_ROUND, shot_at};
use crate::new_canyons_view::{Picture, Strip, View, trace};
use crate::spectrum::Spectrum;
use crate::state::Transport;

use gpui::{
	Bounds, ContentMask, Corners, Pixels, RenderImage, Rgba, Window, fill, linear_color_stop,
	linear_gradient, point, px, size,
};
use image::{Frame, RgbaImage};

/// How many frequency bands of the music shape the land.
pub const BANDS: usize = 32;
/// How much the highest band is turned up (decibels), and the others evenly less down to nothing for
/// the lowest, as music has less and less power towards the treble.
const TREBLE_BOOST: f32 = 22.0;
/// How long the flight takes to reach full speed after play is pressed, and to halt after a stop.
const START_TIME: Duration = Duration::from_millis(900);
const SETTLE_TIME: Duration = Duration::from_millis(2500);
/// Once stopped, the scene keeps moving until the loudness has faded below this.
const SETTLED: f32 = 0.01;
/// The longest step the flight takes at once (seconds), such as after the window was hidden.
const LONGEST_STEP: f32 = 0.25;

/// How many ghosts of the picture there are, and how long after each other they were left (seconds).
const GHOSTS: usize = 3;
const GHOST_TIME: f32 = 0.09;
/// How much of a ghost is left with each one that is older.
const GHOST_FADE: f32 = 0.62;

/// The film grain: how wide its square picture is (pixels), how strong it is (0 to 255), and how often
/// it changes in a second.
const GRAIN_SIZE: u32 = 192;
const GRAIN: f32 = 12.0;
const GRAIN_RATE: f32 = 24.0;

/// A picture of the land from a moment ago.
struct Ghost {
	strips: Vec<Strip>,
	/// When it was painted (seconds of flight).
	time: f32,
}

/// The flight, the land under it, and what it needs to paint them.
pub struct NewCanyonsScene {
	/// How long the camera has flown (seconds), which picks the shot, and how far (world units).
	time: f32,
	distance: f32,
	/// How fast it flies, from 0 (still) to 1 (full speed).
	speed: f32,
	/// How loud the music has been lately, smoothed, from 0 to 1.
	loudness: f32,
	/// The music's bands, bass first, moving like the Spectrum visualizer's bars.
	spectrum: Spectrum,
	land: Land,
	/// The last pictures, newest first, and the band they were painted for.
	ghosts: Vec<Ghost>,
	ghosts_for: Bounds<Pixels>,
	grain: Arc<RenderImage>,
}

impl NewCanyonsScene {
	/// A flight about to start. `number` picks the shot it starts with.
	pub fn on_tour(number: u32) -> Self {
		let mut spectrum = Spectrum::default();
		spectrum.set_bar_count(BANDS);
		let time = unit(number) * TOUR_ROUND;
		NewCanyonsScene {
			time,
			distance: 0.0,
			speed: 0.0,
			loudness: 0.0,
			spectrum,
			land: Land::new(number),
			ghosts: Vec::new(),
			ghosts_for: Bounds::default(),
			grain: Arc::new(grain()),
		}
	}

	/// Move the flight on by `elapsed` real time, with the music at `level` (0 to 1, see
	/// [`crate::lines::level`]) and its [`BANDS`] bands at `bands_db` (decibels, bass first; empty
	/// without music). Pausing freezes it; stopping lets it settle. Returns whether it is still
	/// moving, so needs another frame.
	pub fn advance(
		&mut self,
		elapsed: Duration,
		transport: Transport,
		level: f32,
		bands_db: &[f32],
	) -> bool {
		let playing = match transport {
			Transport::Paused => return false,
			Transport::Playing => true,
			Transport::Stopped => false,
		};
		if playing {
			let step = TREBLE_BOOST / (BANDS - 1) as f32;
			let boosted: Vec<f32> = bands_db
				.iter()
				.enumerate()
				.map(|(band, db)| db + step * band as f32)
				.collect();
			self.speed = eased(self.speed, elapsed, START_TIME, true);
			self.loudness = followed(self.loudness, level, elapsed);
			self.spectrum.update(&boosted, elapsed);
		} else {
			self.speed = eased(self.speed, elapsed, SETTLE_TIME, false);
			self.loudness = followed(self.loudness, 0.0, elapsed);
			self.spectrum.update(&[], elapsed);
		}
		let step = elapsed.as_secs_f32().min(LONGEST_STEP) * self.speed;
		self.time += step;
		self.distance += step * shot_at(self.time).speed;
		let levels = self.spectrum.levels();
		self.land.grow(self.distance, &levels);
		playing || self.speed > 0.0 || self.loudness > SETTLED || !self.spectrum.is_resting()
	}

	/// Paint the scene into `bounds`.
	pub fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window) {
		if bounds.size.width <= px(0.0) || bounds.size.height <= px(0.0) {
			return;
		}
		let shot = shot_at(self.time);
		let music = Music {
			levels: self.spectrum.levels(),
			loudness: self.loudness,
		};
		let view = View::new(&shot, &self.land, self.distance, bounds);
		self.land.shape(&shot, &view, self.distance, &music);
		let picture = trace(&view, &self.land, &shot, window.scale_factor());
		if self.ghosts_for != bounds {
			self.ghosts.clear();
			self.ghosts_for = bounds;
		}
		window.with_content_mask(Some(ContentMask { bounds }), |window| {
			// One layer keeps GPUI from sorting thousands of strips: they are painted in this order.
			window.paint_layer(|window| {
				window.paint_quad(fill(bounds, rgba(shot.fog, 1.0)));
				for strip in &picture.strips {
					paint_strip(strip, window);
				}
				self.paint_ghosts(&shot, &view, window);
			});
			window.paint_layer(|window| self.paint_grain(bounds, window));
		});
		self.leave_ghost(picture);
	}

	/// Remember the picture just painted as a ghost, if it is time for the next one.
	fn leave_ghost(&mut self, picture: Picture) {
		let newest = self.ghosts.first().map(|ghost| ghost.time);
		if newest.is_some_and(|time| self.time - time < GHOST_TIME) {
			return;
		}
		if picture.ghost.is_empty() {
			self.ghosts.clear();
			return;
		}
		self.ghosts.truncate(GHOSTS - 1);
		let ghost = Ghost {
			strips: picture.ghost,
			time: self.time,
		};
		self.ghosts.insert(0, ghost);
	}

	/// Paint the ghosts of the last pictures over the land, oldest first. Each has grown or shrunk a
	/// little more than the one after it.
	fn paint_ghosts(&self, shot: &Shot, view: &View, window: &mut Window) {
		let (centre_x, centre_y) = view.centre();
		for (i, ghost) in self.ghosts.iter().enumerate().rev() {
			let visible = shot.ghosts * GHOST_FADE.powi(i as i32);
			if visible < 0.01 {
				continue;
			}
			let growth = shot.ghost_growth.powf(self.time - ghost.time);
			let grown = |centre: f32, place: f32| centre + growth * (place - centre);
			for strip in &ghost.strips {
				let moved = Strip {
					left: grown(centre_x, strip.left),
					right: grown(centre_x, strip.right),
					top: grown(centre_y, strip.top),
					bottom: grown(centre_y, strip.bottom),
					visible: (visible * strip.visible.0, visible * strip.visible.1),
					..*strip
				};
				paint_strip(&moved, window);
			}
		}
	}

	/// Paint the film grain over `bounds`, as tiles of one small picture. The tiles jump to another
	/// place [`GRAIN_RATE`] times a second.
	fn paint_grain(&self, bounds: Bounds<Pixels>, window: &mut Window) {
		let tile = GRAIN_SIZE as f32 / window.scale_factor();
		let turn = 2 * (self.time * GRAIN_RATE) as u32;
		let first = |start: Pixels, seed: u32| f32::from(start) - unit(seed) * tile;
		let mut y = first(bounds.top(), turn);
		while y < f32::from(bounds.bottom()) {
			let mut x = first(bounds.left(), turn + 1);
			while x < f32::from(bounds.right()) {
				let place = Bounds::new(point(px(x), px(y)), size(px(tile), px(tile)));
				let grain = Arc::clone(&self.grain);
				if let Err(error) =
					window.paint_image(place, place, Corners::default(), grain, 0, false)
				{
					log::warn!("could not paint the film grain: {error}");
					return;
				}
				x += tile;
			}
			y += tile;
		}
	}
}

/// A square of film grain: black and white specks, each see-through by a random amount.
fn grain() -> RenderImage {
	let mut picture = RgbaImage::new(GRAIN_SIZE, GRAIN_SIZE);
	for (i, pixel) in picture.pixels_mut().enumerate() {
		// Two random numbers together, so most specks are faint.
		let speck = unit(2 * i as u32) + unit(2 * i as u32 + 1) - 1.0;
		let shade = if speck > 0.0 { 255 } else { 0 };
		pixel.0 = [shade, shade, shade, (GRAIN * speck.abs()) as u8];
	}
	RenderImage::new(vec![Frame::new(picture)])
}

/// `color` (red, green, blue), this `visible` (0 to 1).
fn rgba([r, g, b]: Rgb, visible: f32) -> Rgba {
	Rgba {
		r,
		g,
		b,
		a: visible,
	}
}

/// Paint one strip: an upright rectangle that fades from its top color to its bottom one.
fn paint_strip(strip: &Strip, window: &mut Window) {
	let place = Bounds::from_corners(
		point(px(strip.left), px(strip.top)),
		point(px(strip.right), px(strip.bottom)),
	);
	// An angle of 180 runs a gradient downwards.
	let fade = linear_gradient(
		180.0,
		linear_color_stop(rgba(strip.colors.0, strip.visible.0), 0.0),
		linear_color_stop(rgba(strip.colors.1, strip.visible.1), 1.0),
	);
	window.paint_quad(fill(place, fade));
}

#[cfg(test)]
mod tests {
	use super::*;

	const FRAME: Duration = Duration::from_millis(20);

	/// `scene` after `frames` more frames of music with every band at `db`.
	fn play(scene: &mut NewCanyonsScene, frames: usize, db: f32) {
		for _ in 0..frames {
			assert!(scene.advance(FRAME, Transport::Playing, 0.8, &[db; BANDS]));
		}
	}

	#[test]
	fn pausing_freezes_and_stopping_settles() {
		let mut scene = NewCanyonsScene::on_tour(0);
		play(&mut scene, 100, -20.0);
		let (time, distance) = (scene.time, scene.distance);
		assert!(!scene.advance(FRAME, Transport::Paused, 0.8, &[]));
		assert_eq!((scene.time, scene.distance), (time, distance));
		let moving = (0..1000).filter(|_| scene.advance(FRAME, Transport::Stopped, 0.0, &[]));
		assert!(moving.count() < 1000);
		assert_eq!(scene.speed, 0.0);
	}

	#[test]
	fn loudness_does_not_change_the_flight() {
		let flown = |db: f32| {
			let mut scene = NewCanyonsScene::on_tour(5);
			play(&mut scene, 200, db);
			scene.distance
		};
		assert_eq!(flown(-10.0), flown(-70.0));
	}

	#[test]
	fn a_very_long_step_is_harmless() {
		let mut scene = NewCanyonsScene::on_tour(u32::MAX);
		play(&mut scene, 100, -20.0);
		let before = scene.distance;
		let hour = Duration::from_secs(3600);
		scene.advance(hour, Transport::Playing, 1.0, &[-20.0; BANDS]);
		assert!(scene.distance > before && scene.distance < before + 20.0);
	}
}
