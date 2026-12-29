//! The visualizer band under the toolbar. View → Change Visualizer… picks what it draws
//! (see [`VisualizerPreset`]):
//!
//! - **Blur Scope**, modelled on Audacious's Blur Scope: the waveform in the color picked in
//!   Settings → Customization → Visualizer, on black, with old waveforms spreading out like smoke
//!   as Audacious's repeated pixel blurs make them (drawn on the GPU, see [`crate::blur_scope`]).
//! - **Theme Blur Scope**: Blur Scope in the theme's accent color, on the band's theme
//!   background.
//! - **Dynamic Blur Scope**: Blur Scope in colors taken from the playing track's cover (picked
//!   once per track, in the background, see [`ColorGrid`]), the smoke shifting into a third
//!   cover color as it fades. Tracks without a cover use the Theme Blur Scope colors.
//! - **Lava Lamp**: an ASCII-art lava lamp in the theme's accent color, with the band as its
//!   glass (see [`crate::lava_lamp`]). Playing warms the lamp to a steady heat, so the wax moves
//!   a little faster and swells; how loud the music is makes no difference. How
//!   many blobs there are and how big is rolled at random each time a new album starts, and
//!   stays the same while that album plays, in both Lava Lamps. Coming back to an album later
//!   rolls a new lamp.
//! - **Dynamic Lava Lamp**: Lava Lamp in colors taken from the playing track's cover, like
//!   Dynamic Blur Scope. The band takes the cover's most common color, and the wax is shaded by
//!   *hot zones* (see [`crate::lava_lamp`]): it runs from a cool color through the cover's
//!   accent to a glowing core where it is hottest. A track without a cover gets exactly the
//!   normal Lava Lamp: the theme's colors and the same blobs.
//! - **Spectrum**: a classic spectrum analyser on black, with green-to-red bars and caps that
//!   float at each bar's peak for a moment before falling. It turns itself up for quiet music,
//!   fits more bars into a wider band, and smooths spikes into hills (see [`crate::spectrum`]).
//! - **Theme Spectrum**: Spectrum in two colors from the theme: the accent color for the bars
//!   and caps, and the band color (as Blur Scope and Lava Lamp use) for the background.
//! - **Dynamic Spectrum**: Spectrum in the Dynamic Lava Lamp's cover colors and hot zones: the
//!   lamp's background behind, and bars that glow hottest (the lamp's core) at the bottom of
//!   the band, the wax color halfway up, and cool at the top. Tracks without a cover use the
//!   Theme Spectrum colors.
//! - **Spectrogram**: the last seconds of music as a scrolling picture, bass at the bottom and
//!   treble at the top, glowing where it was loud (see [`crate::spectrogram`]). **Theme
//!   Spectrogram** and **Dynamic Spectrogram** draw it in the colors of Theme and Dynamic
//!   Spectrum.
//! - **Lines**: a broad silk of fine, glowing threads sweeping through 3D space, plucked by
//!   each part of the music, over a sky in the month's color that follows the time of day, seen through a perspective
//!   camera (see [`crate::lines`]). The idea comes from the PS3's menu wave; the drawing is our
//!   own.
//! - **Theme Lines**: Lines in the theme's band color (behind) and accent color (the lines).
//! - **Dynamic Lines**: Lines in colors from the playing track's cover, picked like Dynamic Blur
//!   Scope's (a background, a line color made to stand out against it, and a third color for
//!   the ribbons' sheen and glow). Tracks without a cover use the Theme Lines colors.
//! - **Ribbons**, **Theme Ribbons** and **Dynamic Ribbons**: the same, in the same colors, but
//!   with three narrower ribbons instead of one, moved by the bass, the middle and the treble.
//! - **New Lines**: one sheer, finely striped veil shedding glitter, over a sky in the month's
//!   color, seen by turns from close by and from further back (see [`crate::new_lines`]). Closer to
//!   the PS3's menu background and music player than Lines.
//!   Only in its own colors.
//! - **Valleys**: a flight over a dreamlike land built from the music, past a glowing line that
//!   shows its spectrum (the left channel on the left, the right one on the right, treble in the
//!   middle) and sends a pulse of light down the
//!   land with each beat. Canyons and valleys roll by as scenes, each with its own colors (see
//!   [`crate::valleys`]). The idea comes from the PS3's Canyon visualizer; the drawing is our own.
//! - **Theme Valleys**: Valleys in the theme's band color (sky and low ground) and accent color
//!   (peaks and light) in every scene.
//! - **Dynamic Valleys**: Valleys in colors from the playing track's cover, picked like Dynamic
//!   Lines'. Tracks without a cover use the Theme Valleys colors.
//! - **Canyons**: a rippling sheet of canyons filmed from every side, whose colors change with
//!   the angle it is seen from, under a wide band of light (see [`crate::canyons`]). Its idea
//!   comes from the PS3's Canyon visualizer too; the drawing is our own.
//! - **Earth**: the planet filmed from orbit in slow camera moves, with real sunlight, air and
//!   city lights (see [`crate::earth`]). It ignores the music, like the PS3's Earth visualizer
//!   that inspired it; the drawing is our own and the maps come from public data.
//! - **Theme Earth**: Earth in the theme's band color (space) and accent color (land).
//! - **Dynamic Earth**: Earth in colors from the playing track's cover, picked like Dynamic
//!   Lines'. Tracks without a cover use the Theme Earth colors.
//! - **New Earth**: the planet under great storms, in short directed shots with a sun of their own,
//!   with glare, sun rays and air colored by how it scatters light (see [`crate::new_earth`]).
//!   Closer to the PS3's Earth than Earth is, and it ignores the music as well.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::ui::ActiveTheme;
use audious_library::settings::{LinesOptions, Settings, VisualizerColor, VisualizerPreset};
use gpui::{
	AnyElement, App, Context, Entity, Hsla, IntoElement, ParentElement, Render, Styled, Task,
	Window, black, canvas, div, fill, rgb,
};

use audious_core::Scope;

use crate::blur_scope::{self, BlurScope, ScopeColors, Smoke, paint_blur_scope};
use crate::canyons::{self, CanyonsScene};
use crate::clock::local_time;
use crate::cover::ColorGrid;
use crate::earth::{EarthColors, EarthScene, EarthSheets, paint_earth};
use crate::earth_maps::{Ground, Maps};
use crate::earth_sky::unix_now;
use crate::lava_lamp::{LampStyle, LavaLamp, WaxColors, dimmed, fresh_seed, paint_lamp};
use crate::lines::{
	LOUDNESS_SAMPLES, LinesColors, LinesScene, LinesShape, current_month, daylight, level,
	loudness, paint_lines,
};
use crate::new_earth::{NewEarthScene, NewEarthSheets, paint_new_earth};
use crate::new_earth_weather::Weather;
use crate::new_lines::{Glitter, Sky, paint_new_lines};
use crate::now_playing::NowPlayingPanel;
use crate::silk::SILK_BANDS;
use crate::spectrogram::{self, Spectrogram, SpectrogramColors};
use crate::spectrum::{Spectrum, SpectrumColors, bar_count, measure, paint_spectrum, window_len};
use crate::state::{AppState, Transport, seed};
use crate::valleys::{
	GroundCache, LINE_BANDS, PICTURE_LEAD, VALLEYS_BANDS, ValleysColors, ValleysScene,
	paint_valleys, smoothstep,
};

/// The length of one frame when the visualizer is limited to 60 frames per second.
const FRAME_60: Duration = Duration::from_nanos(16_666_667);
/// The length of one frame while another window has the focus: 30 frames per second.
const FRAME_30: Duration = Duration::from_nanos(33_333_333);
/// A frame may come this much early. It can only appear on a monitor refresh, and those don't come
/// exactly on time, so without this one a hair early would be passed over and the rate would sag.
const FRAME_EARLY: Duration = Duration::from_millis(4);

/// How long a frame should last, or `None` to follow the monitor. `slow_down` is true when the
/// visualizer should save power because the user is working in another window; it wins over the
/// 60 FPS limit.
fn frame_length(limit_60: bool, slow_down: bool) -> Option<Duration> {
	if slow_down {
		Some(FRAME_30)
	} else if limit_60 {
		Some(FRAME_60)
	} else {
		None
	}
}

/// Whether it is time for the next frame at a monitor refresh that comes `since` the last one was
/// started, where frames should last `length`.
fn frame_is_due(since: Duration, length: Duration) -> bool {
	since + FRAME_EARLY >= length
}

/// The Blur Scope colors: the waveform in the color picked in Settings, on the black the
/// band is painted with for this preset (see `render`).
fn chosen_scope_colors(settings: &Settings) -> ScopeColors {
	ScopeColors {
		wave: rgb(blur_scope_rgb(settings)).into(),
		trail: None,
		background: None,
	}
}

/// The Blur Scope waveform color chosen in `settings`, as `0xRRGGBB`.
pub fn blur_scope_rgb(settings: &Settings) -> u32 {
	visualizer_rgb(settings.blur_scope_color, settings.blur_scope_custom_rgb)
}

/// The shade drawn for each color offered in Settings → Customization → Visualizer, as
/// `0xRRGGBB`. The presets are all bright, so they stand out on the black Blur Scope
/// background. `Custom` uses `custom_rgb` (the picked color), or Green if there is none.
pub fn visualizer_rgb(color: VisualizerColor, custom_rgb: Option<u32>) -> u32 {
	const GREEN: u32 = 0x30d158;
	match color {
		VisualizerColor::Red => 0xff3b30,
		VisualizerColor::Orange => 0xff9500,
		VisualizerColor::Yellow => 0xffd60a,
		VisualizerColor::Green => GREEN,
		VisualizerColor::Teal => 0x2dd4bf,
		VisualizerColor::Cyan => 0x32d2ff,
		VisualizerColor::Blue => 0x0a84ff,
		VisualizerColor::Purple => 0xbf5af2,
		VisualizerColor::Pink => 0xff375f,
		VisualizerColor::White => 0xffffff,
		VisualizerColor::Custom => custom_rgb.unwrap_or(GREEN),
	}
}

/// The Theme Blur Scope colors, from the theme.
fn theme_scope_colors(cx: &App) -> ScopeColors {
	ScopeColors {
		wave: cx.theme().bar,
		trail: None,
		background: None,
	}
}

/// The colors a Lava Lamp is drawn in.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LampColors {
	/// The wax.
	wax: WaxColors,
	/// Whether the background is dark, so the hottest wax glows lighter rather than darker.
	dark: bool,
	/// Painted over the band's theme background; `None` leaves the theme background showing.
	background: Option<Hsla>,
}

/// The normal Lava Lamp colors, from the theme.
fn theme_lava_colors(cx: &App) -> LampColors {
	let theme = cx.theme();
	LampColors {
		wax: WaxColors::Accent(theme.bar),
		dark: theme.dark,
		background: None,
	}
}

/// The Theme Spectrum colors: the theme's accent for the bars, its band color behind them.
fn theme_spectrum_colors(cx: &App) -> SpectrumColors {
	let theme = cx.theme();
	SpectrumColors::TwoColor {
		bar: theme.bar,
		background: theme.sidebar,
	}
}

/// The Theme Spectrogram colors: the theme's accent, dimmed where the music is quiet, on its band
/// color.
fn theme_spectrogram_colors(cx: &App) -> SpectrogramColors {
	let theme = cx.theme();
	SpectrogramColors::HotZones {
		cool: dimmed(theme.bar, theme.sidebar),
		warm: theme.bar,
		dark: theme.dark,
		background: None,
	}
}

/// A number for Valleys' tour of its scenes, from the clock, so each start of the app takes a
/// different route.
fn tour_number() -> u32 {
	SystemTime::now()
		.duration_since(UNIX_EPOCH)
		// Only the last digits change from one start to the next, so losing the first ones is fine.
		.map_or(0, |since| since.as_secs() as u32)
}

/// The sample rate of the music playing now. 48 kHz is a fair guess before the engine has told us.
fn playing_rate(state: &AppState) -> u32 {
	state
		.now
		.as_ref()
		.map_or(48_000, |now| now.output.sample_rate)
}

/// The Theme Valleys colors: the theme's band color for the sky and the low ground, its accent
/// color for the peaks and the light.
fn theme_valleys_colors(cx: &App) -> ValleysColors {
	let theme = cx.theme();
	ValleysColors::Theme {
		band: theme.sidebar,
		accent: theme.bar,
	}
}

/// The Theme Earth colors: the theme's band color for space, its accent color for the land.
fn theme_earth_colors(cx: &App) -> EarthColors {
	let theme = cx.theme();
	EarthColors::Theme {
		band: theme.sidebar,
		accent: theme.bar,
	}
}

/// The ribbons a Lines or Ribbons preset draws: three for the Ribbons presets, one for the
/// rest.
fn lines_shape(preset: VisualizerPreset) -> LinesShape {
	match preset {
		VisualizerPreset::Ribbons
		| VisualizerPreset::ThemeRibbons
		| VisualizerPreset::DynamicRibbons => LinesShape::ThreeRibbons,
		_ => LinesShape::OneRibbon,
	}
}

/// The Customization options for a shape: Ribbons' for three ribbons, Lines' for one.
fn lines_options(settings: &Settings, shape: LinesShape) -> LinesOptions {
	match shape {
		LinesShape::OneRibbon => settings.lines,
		LinesShape::ThreeRibbons => settings.ribbons,
	}
}

/// The Theme Lines colors: the theme's band color behind, its accent color for the lines.
fn theme_lines_colors(cx: &App) -> LinesColors {
	let theme = cx.theme();
	LinesColors::Theme {
		band: theme.sidebar,
		accent: theme.bar,
	}
}

/// Draws the chosen visualizer. Redraws itself every frame while music plays.
pub struct VisualizerPanel {
	state: Entity<AppState>,
	/// For the dynamic presets: the now-playing panel, which loads each cover and boils it down
	/// to its colors, so the cover is read and decoded only once.
	now_playing: Entity<NowPlayingPanel>,
	/// For the dynamic presets: the cover last drawn, kept so its colors stay after a stop
	/// (the state forgets the track the moment playback stops).
	shown: Option<Arc<ColorGrid>>,
	/// For the Blur Scopes: the waveforms of the last few ticks.
	blur_scope: BlurScope,
	/// For the Blur Scopes: the smoke the old waveforms make, kept from frame to frame. Shared
	/// with the canvas that paints it, like `valleys_ground` below.
	blur_smoke: Rc<RefCell<Smoke>>,
	/// For Lava Lamp: where the wax is and how hot the lamp is.
	lava: LavaLamp,
	/// For Lava Lamp: when the wax was last moved on; `None` while paused or stopped, so it
	/// doesn't jump when playback resumes.
	last_lava: Option<Instant>,
	/// For both Lava Lamps: the album (see [`album_key`]) the blobs were last rolled for. `None`
	/// until the first track plays.
	lava_album: Option<String>,
	/// For Spectrum: the bars and their caps.
	spectrum: Spectrum,
	/// For Spectrum: when the bars were last moved on; `None` while paused or at rest, so they
	/// don't jump when playback resumes.
	last_spectrum: Option<Instant>,
	/// For Spectrum: how wide the band was when last painted, in pixels, which decides how many
	/// bars fit. Only the painter learns the width, after `render`, so it writes it here for
	/// the next frame. `Rc` (a shared pointer) lets the panel and the painter hold the same
	/// value, and `Cell` lets either change it without needing `&mut`; both are for use on one
	/// thread, which is all the UI uses.
	band_width: Rc<Cell<f32>>,
	/// For Spectrogram: the picture so far, shared with its canvas like `valleys_ground` below, and
	/// when it last moved on.
	spectrogram: Rc<RefCell<Spectrogram>>,
	last_spectrogram: Option<Instant>,
	/// For Lines: where the ribbons are in their movement.
	lines: LinesScene,
	/// For Lines: when the scene was last moved on; `None` while paused or still, so it doesn't
	/// jump when playback resumes.
	last_lines: Option<Instant>,
	/// New Lines' glitter, which moves on its own. Shared with the canvas that paints it.
	new_lines_glitter: Rc<RefCell<Glitter>>,
	/// For Valleys: where the flight is.
	valleys: ValleysScene,
	/// For Valleys: when the flight was last moved on; `None` while paused or still, so it
	/// doesn't jump when playback resumes.
	last_valleys: Option<Instant>,
	/// For Valleys: each ground point's height, kept from frame to frame. It is shared with the
	/// canvas that paints Valleys (which runs after `render` returns) through an `Rc`, a pointer
	/// both can hold; `RefCell` lets the painting change it through that shared pointer.
	valleys_ground: Rc<RefCell<GroundCache>>,
	/// For Canyons: the flight and its land, shared with the canvas like `valleys_ground`, and when
	/// it last moved on.
	canyons: Rc<RefCell<CanyonsScene>>,
	last_canyons: Option<Instant>,
	/// For Earth: how far its film has got; `None` before the first visit.
	earth: Option<EarthScene>,
	/// For Earth: when the film was last moved on; `None` while paused or still, so it
	/// doesn't jump when playback resumes.
	last_earth: Option<Instant>,
	/// For Earth: its land and light as last painted, shared with its canvas like
	/// `valleys_ground`.
	earth_sheets: Rc<RefCell<EarthSheets>>,
	/// For Earth: the maps that are ready, with the clouds showing now and those coming next (see
	/// [`Self::current_earth_maps`]). Shared with its canvas.
	earth_maps: Vec<Arc<Maps>>,
	/// For Earth: whether maps are being worked out (see [`Self::current_earth_maps`]).
	earth_maps_asked: bool,
	/// For Earth: when this visit was first drawn with its maps ready, for fading it in (see
	/// [`earth_hidden`]).
	earth_opened: Option<Instant>,
	/// For New Earth: its film, when it was last moved on, and its sheets, like Earth's.
	new_earth: Option<NewEarthScene>,
	last_new_earth: Option<Instant>,
	new_earth_sheets: Rc<RefCell<NewEarthSheets>>,
	/// For New Earth: the clouds of this visit, or `None` until they are ready (see
	/// [`Self::arrive_at_new_earth`]).
	new_earth_weather: Option<Arc<Weather>>,
	/// The visualizer drawn last time, to notice arriving at Earth from another one.
	last_preset: Option<VisualizerPreset>,
	/// When the last frame was drawn, to space the next one out when the speed is limited.
	last_frame: Instant,
	/// Whether the next frame is already being waited for while the speed is limited (see
	/// [`VisualizerPanel::wait_for_frame`]).
	awaiting_frame: bool,
	/// For Blur Scope: the pending timer that draws its next tick (a `Task` is a background job
	/// that stops if it is dropped).
	next_tick: Option<Task<()>>,
}

impl VisualizerPanel {
	/// Create the panel. It redraws when the app state changes (e.g. play is pressed), and when
	/// the now-playing panel has loaded a new cover.
	pub fn new(
		state: Entity<AppState>,
		now_playing: Entity<NowPlayingPanel>,
		cx: &mut Context<Self>,
	) -> Self {
		// A new track (state) may start a new album, which rolls new blobs.
		cx.observe(&state, |this, _, cx| {
			this.pick_lava_blobs(cx);
			cx.notify();
		})
		.detach();
		cx.observe(&now_playing, |_, _, cx| cx.notify()).detach();
		Self {
			state,
			now_playing,
			shown: None,
			blur_scope: BlurScope::default(),
			blur_smoke: Rc::default(),
			lava: LavaLamp::resting(),
			last_lava: None,
			lava_album: None,
			spectrum: Spectrum::default(),
			last_spectrum: None,
			band_width: Rc::new(Cell::new(0.0)),
			spectrogram: Rc::default(),
			last_spectrogram: None,
			lines: LinesScene::default(),
			last_lines: None,
			new_lines_glitter: Rc::default(),
			valleys: ValleysScene::on_tour(tour_number()),
			last_valleys: None,
			valleys_ground: Rc::default(),
			canyons: Rc::new(RefCell::new(CanyonsScene::on_tour(tour_number()))),
			last_canyons: None,
			earth: None,
			last_earth: None,
			earth_sheets: Rc::default(),
			earth_maps: Vec::new(),
			earth_maps_asked: false,
			earth_opened: None,
			new_earth: None,
			last_new_earth: None,
			new_earth_sheets: Rc::default(),
			new_earth_weather: None,
			last_preset: None,
			last_frame: Instant::now(),
			awaiting_frame: false,
			next_tick: None,
		}
	}

	/// Ask for another frame. Normally that is the monitor's next refresh; with the 60 FPS
	/// limit on, or in the background (unless turned off in Settings), it is the first refresh by
	/// which the frame has lasted long enough. A full-screen window keeps its speed without the
	/// focus: it may be playing on a second monitor. GPUI redraws the window when it gains or loses
	/// the focus, so the speed changes at once.
	fn request_next_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		// Blur Scope isn't showing any more.
		self.next_tick = None;
		let settings = &self.state.read(cx).settings;
		let background = !window.is_window_active() && !window.is_fullscreen();
		let slow_down = background && settings.visualizer_slow_unfocused;
		match frame_length(settings.visualizer_60fps, slow_down) {
			None => window.request_animation_frame(),
			// The window may be drawn for other reasons meanwhile; one wait is enough.
			Some(length) if !self.awaiting_frame => {
				self.awaiting_frame = true;
				Self::wait_for_frame(length, window, cx);
			}
			Some(_) => {}
		}
	}

	/// Look at each of the monitor's refreshes whether the next frame is due, and draw it then. (A
	/// timer would go off somewhere between two refreshes, and a frame that takes a while to draw
	/// would then often miss the next one, which looks like stuttering.)
	fn wait_for_frame(length: Duration, window: &Window, cx: &Context<Self>) {
		// Weak: waiting for a frame doesn't keep a closed visualizer alive.
		let this = cx.entity().downgrade();
		window.on_next_frame(move |window, cx| {
			this.update(cx, |this, cx| {
				if frame_is_due(this.last_frame.elapsed(), length) {
					this.awaiting_frame = false;
					cx.notify();
				} else {
					Self::wait_for_frame(length, window, cx);
				}
			})
			.ok(); // this only fails once the visualizer is gone
		});
	}

	/// The playing track's cover grid, if it has been loaded and the track has one.
	fn current_art(&self, cx: &App) -> Option<Arc<ColorGrid>> {
		let path = &self.state.read(cx).now.as_ref()?.info.path;
		self.now_playing.read(cx).cover_grid(path)
	}

	/// For the dynamic presets: the cover whose colors to draw in. While stopped, the last
	/// cover is kept so the picture stays in its colors; a track without a cover (or nothing
	/// played yet) gives `None`.
	fn dynamic_cover(&mut self, cx: &Context<Self>) -> Option<&Arc<ColorGrid>> {
		match self.current_art(cx) {
			Some(grid) => self.shown = Some(grid),
			None if self.state.read(cx).transport != Transport::Stopped => self.shown = None,
			None => {} // stopped: the state has forgotten the track, but the picture remains
		}
		self.shown.as_ref()
	}

	/// For Dynamic Blur Scope: the colors of the playing track's cover (see
	/// [`Self::dynamic_cover`]), or the theme's.
	fn dynamic_scope_colors(&mut self, cx: &Context<Self>) -> ScopeColors {
		match self.dynamic_cover(cx) {
			Some(grid) => ScopeColors {
				wave: grid.scope_wave,
				trail: grid.scope_trail,
				background: Some(grid.scope_background),
			},
			None => theme_scope_colors(cx),
		}
	}

	/// For Dynamic Lava Lamp: the playing track's cover colors (see [`Self::dynamic_cover`]),
	/// or the theme's. The wax's hot zones run from the cover's rim color (or a dimmed wax
	/// color, if it has none) through its wax color, on the lamp background picked from the
	/// cover (see `cover::lamp_colors`).
	fn dynamic_lava_colors(&mut self, cx: &Context<Self>) -> LampColors {
		match self.dynamic_cover(cx) {
			Some(grid) => {
				let background = grid.lamp_background;
				let warm = grid.lamp_wax;
				let cool = grid.lamp_rim.unwrap_or_else(|| dimmed(warm, background));
				LampColors {
					wax: WaxColors::HotZones { cool, warm },
					dark: background.l < 0.5,
					background: Some(background),
				}
			}
			None => theme_lava_colors(cx),
		}
	}

	/// For Dynamic Spectrum: the Dynamic Lava Lamp's colors for the playing track's cover (see
	/// [`Self::dynamic_lava_colors`]), so the bars get the same hot zones as the wax. Without
	/// a cover the lamp falls back to the theme's single accent, and the spectrum to the Theme
	/// Spectrum colors.
	/// For Dynamic Lines: the playing track's cover colors (see [`Self::dynamic_cover`]), or
	/// the Theme Lines colors. Uses the colors picked for Dynamic Blur Scope, because they
	/// were chosen for thin lines that must stand out against their background.
	fn dynamic_lines_colors(&mut self, cx: &Context<Self>) -> LinesColors {
		match self.dynamic_cover(cx) {
			Some(grid) => LinesColors::Dynamic {
				background: grid.scope_background,
				line: grid.scope_wave,
				sheen: grid.scope_trail,
			},
			None => theme_lines_colors(cx),
		}
	}

	/// For Dynamic Valleys: the playing track's cover colors (see [`Self::dynamic_cover`]), or
	/// the Theme Valleys colors. Uses the same cover colors as Dynamic Lines: a background, a
	/// line color picked to stand out against it, and a third color for the haze and light.
	fn dynamic_valleys_colors(&mut self, cx: &Context<Self>) -> ValleysColors {
		match self.dynamic_cover(cx) {
			Some(grid) => ValleysColors::Dynamic {
				background: grid.scope_background,
				line: grid.scope_wave,
				light: grid.scope_trail,
			},
			None => theme_valleys_colors(cx),
		}
	}

	/// For Dynamic Earth: the playing track's cover colors (see [`Self::dynamic_cover`]), or
	/// the Theme Earth colors. Uses the same cover colors as Dynamic Lines.
	fn dynamic_earth_colors(&mut self, cx: &Context<Self>) -> EarthColors {
		match self.dynamic_cover(cx) {
			Some(grid) => EarthColors::Dynamic {
				background: grid.scope_background,
				line: grid.scope_wave,
				light: grid.scope_trail,
			},
			None => theme_earth_colors(cx),
		}
	}

	fn dynamic_spectrum_colors(&mut self, cx: &Context<Self>) -> SpectrumColors {
		let lamp = self.dynamic_lava_colors(cx);
		match (lamp.wax, lamp.background) {
			(WaxColors::HotZones { cool, warm }, Some(background)) => SpectrumColors::HotZones {
				cool,
				warm,
				dark: lamp.dark,
				background,
			},
			_ => theme_spectrum_colors(cx),
		}
	}

	/// For Dynamic Spectrogram: the same cover colors as Dynamic Spectrum, or the Theme
	/// Spectrogram colors.
	fn dynamic_spectrogram_colors(&mut self, cx: &Context<Self>) -> SpectrogramColors {
		let lamp = self.dynamic_lava_colors(cx);
		match lamp.wax {
			WaxColors::HotZones { cool, warm } => SpectrogramColors::HotZones {
				cool,
				warm,
				dark: lamp.dark,
				background: lamp.background,
			},
			WaxColors::Accent(_) => theme_spectrogram_colors(cx),
		}
	}

	/// Blur Scope moves on in fixed 30 ms ticks rather than every display frame (see
	/// [`crate::blur_scope`]), so it asks to be drawn again when the next tick is due.
	fn render_blur_scope(&mut self, colors: ScopeColors, cx: &mut Context<Self>) -> AnyElement {
		let now = Instant::now();
		let state = self.state.read(cx);
		let transport = state.transport;
		let scope = state.scope();
		let take_wave = || {
			let mut wave = vec![0.0; blur_scope::SAMPLES];
			if let Some(scope) = scope {
				scope.snapshot_smoothed(&mut wave);
			}
			wave.into()
		};
		self.next_tick = None;
		if self.blur_scope.advance(now, transport, take_wave) {
			let wait = self.blur_scope.until_next_tick(now);
			self.next_tick = Some(cx.spawn(async move |this, cx| {
				cx.background_executor().timer(wait).await;
				this.update(cx, |_, cx| cx.notify()).ok();
			}));
		}
		// The canvas paints after `render` returns, so it gets its own list of the waveforms.
		let waves = self.blur_scope.waves();
		let ticks = self.blur_scope.ticks();
		let smoke = self.blur_smoke.clone();
		let fade = self.blur_scope.fade();
		canvas(
			|_, _, _| {},
			move |bounds, _, window, _| {
				if let Some(background) = colors.background {
					window.paint_quad(fill(bounds, background.opacity(fade)));
				}
				// Inside a layer, every quad and glow shares one draw order, so GPUI skips
				// working out which of them lies on top of which. They are still drawn in the
				// order painted (oldest first), so the picture is the same.
				let mut smoke = smoke.borrow_mut();
				window.paint_layer(|window| {
					paint_blur_scope(bounds, &waves, ticks, &mut smoke, colors, window)
				})
			},
		)
		.size_full()
		.into_any_element()
	}

	/// For both Lava Lamps: roll a new number and sizes of blobs when a different album starts
	/// playing (see [`is_new_album`]), and keep them while the same album plays on. Called
	/// whenever the app state changes, even while the lamp is hidden, so it is already right
	/// when the lamp is shown.
	///
	/// This follows the album rather than the cover: a track's cover loads in the background a
	/// moment after the track starts, so the cover would seem to change on every track.
	fn pick_lava_blobs(&mut self, cx: &App) {
		let state = self.state.read(cx);
		let album = state.now.as_ref().map(|now| {
			// The file's album tag, else the library's. (Not `now_labels`, which says
			// "Unknown Release" for every untagged track and would lump them all together.)
			let path = &now.info.path;
			let tag = now.info.album.as_deref();
			let library = state.track(path).and_then(|track| track.album.as_deref());
			album_key(tag.or(library), path)
		});
		if is_new_album(self.lava_album.as_deref(), album.as_deref()) {
			self.lava.set_seed(fresh_seed());
			self.lava_album = album;
		}
	}

	/// For Lava Lamp: move the wax on while music plays, at a steady heat. Paused, the
	/// wax freezes where it is. Stopped, the lamp cools and the blobs sink to rest in the pool,
	/// then it stops animating until the music starts again. Returns whether to keep animating.
	fn heat_lava(&mut self, cx: &Context<Self>) -> bool {
		let state = self.state.read(cx);
		if state.transport == Transport::Paused {
			self.last_lava = None;
			return false;
		}
		let now = Instant::now();
		let elapsed = self.last_lava.map_or(Duration::ZERO, |last| now - last);
		self.last_lava = Some(now);
		if state.transport == Transport::Stopped {
			let cooling = self.lava.cool(elapsed);
			if !cooling {
				self.last_lava = None;
			}
			return cooling;
		}
		self.lava.advance(elapsed);
		true
	}

	fn render_lava_lamp(
		&mut self,
		colors: LampColors,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		if self.heat_lava(cx) {
			self.request_next_frame(window, cx);
		}
		let lamp = self.lava;
		let style = LampStyle {
			colors: colors.wax,
			dark: colors.dark,
			// The font name is a `SharedString` (a cheaply shared string), so this copies a
			// pointer, not the text. The canvas needs its own because it paints after `render`.
			font_family: cx.theme().mono_font_family.clone(),
		};
		canvas(
			|_, _, _| {},
			move |bounds, _, window, _| {
				if let Some(background) = colors.background {
					window.paint_quad(fill(bounds, background));
				}
				paint_lamp(bounds, lamp, style, window)
			},
		)
		.size_full()
		.into_any_element()
	}

	/// For Spectrum: move the bars on towards the newest audio while music plays. Paused, they
	/// freeze where they are. Stopped, they and their caps sink to the bottom, then animation
	/// stops until the music starts again. Returns whether to keep animating.
	fn update_spectrum(&mut self, cx: &Context<Self>) -> bool {
		self.spectrum
			.set_bar_count(bar_count(self.band_width.get()));
		let state = self.state.read(cx);
		if state.transport == Transport::Paused {
			self.last_spectrum = None;
			return false;
		}
		let now = Instant::now();
		let elapsed = self.last_spectrum.map_or(Duration::ZERO, |last| now - last);
		self.last_spectrum = Some(now);
		let playing = state.transport == Transport::Playing;
		let band_db = match (playing, state.scope()) {
			(true, Some(scope)) => {
				// The scope holds audio at the sound card's rate; 48 kHz is a fair guess for
				// the moment before the engine has told us.
				let rate = state
					.now
					.as_ref()
					.map_or(48_000, |now| now.output.sample_rate);
				let mut samples = vec![0.0; window_len(rate)];
				scope.snapshot_smoothed(&mut samples);
				measure(&samples, rate, self.spectrum.bar_count())
			}
			// Stopped (or no audio device): no bands at all, so the bars sink.
			_ => Vec::new(),
		};
		self.spectrum.update(&band_db, elapsed);
		if !playing && self.spectrum.is_resting() {
			self.last_spectrum = None;
			return false;
		}
		true
	}

	fn render_spectrum(
		&mut self,
		colors: SpectrumColors,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		if self.update_spectrum(cx) {
			self.request_next_frame(window, cx);
		}
		// `Spectrum` is `Copy`, so the canvas (which paints after `render` returns) gets its
		// own copy of the bars.
		let spectrum = self.spectrum;
		// Another handle to the same width (copying the pointer, not making a second width).
		let band_width = Rc::clone(&self.band_width);
		let in_blocks = cx.theme().style.block_spectrum;
		canvas(
			|_, _, _| {},
			move |bounds, _, window, _| {
				band_width.set(f32::from(bounds.size.width));
				paint_spectrum(bounds, spectrum, colors, in_blocks, window)
			},
		)
		.size_full()
		.into_any_element()
	}

	/// For Spectrogram: add the music heard since the last frame to the picture (see
	/// [`Spectrogram::advance`]). Returns whether to keep animating.
	fn update_spectrogram(&mut self, cx: &Context<Self>) -> bool {
		let now = Instant::now();
		let elapsed = self
			.last_spectrogram
			.map_or(Duration::ZERO, |last| now - last);
		let state = self.state.read(cx);
		let scope = state.scope();
		let rate = playing_rate(state);
		let listen = |lead: Duration| match &scope {
			Some(scope) => {
				let mut samples = vec![0.0; spectrogram::samples_per_column(rate)];
				scope.snapshot_heard(&mut samples, lead);
				measure(&samples, rate, spectrogram::ROWS)
			}
			None => Vec::new(),
		};
		let moving = self
			.spectrogram
			.borrow_mut()
			.advance(elapsed, state.transport, listen);
		self.last_spectrogram = moving.then_some(now);
		moving
	}

	fn render_spectrogram(
		&mut self,
		colors: SpectrogramColors,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		if self.update_spectrogram(cx) {
			self.request_next_frame(window, cx);
		}
		let picture = Rc::clone(&self.spectrogram);
		canvas(
			|_, _, _| {},
			move |bounds, _, window, cx| {
				picture.borrow_mut().paint(bounds, colors, window, cx);
			},
		)
		.size_full()
		.into_any_element()
	}

	/// For Lines, Ribbons and New Lines: move the scene on by the time since the last frame, with the sound
	/// being heard now plucking the silk (see [`LinesScene::advance`]), unless `music_pulse` is
	/// off. Returns whether to keep animating.
	fn update_lines(&mut self, music_pulse: bool, cx: &Context<Self>) -> bool {
		let now = Instant::now();
		let elapsed = self.last_lines.map_or(Duration::ZERO, |last| now - last);
		// What is coming out of the speakers now, so the silk moves with the beat.
		let heard = |scope: &Scope, out: &mut [f32]| scope.snapshot_heard(out, PICTURE_LEAD);
		// With the pulse off the ribbons hear silence, so they keep their calm idle motion.
		let (level, bands) = if music_pulse {
			(
				self.music_level(heard, cx),
				self.band_levels(heard, SILK_BANDS, cx),
			)
		} else {
			(0.0, Vec::new())
		};
		let transport = self.state.read(cx).transport;
		let moving = self.lines.advance(elapsed, transport, level, &bands);
		self.last_lines = moving.then_some(now);
		moving
	}

	/// For Lines and Valleys: how loud the music is, as a level from 0 to 1 (see [`level`]).
	/// Paused, stopped or without an audio device it is 0. `snapshot` picks which audio is
	/// measured.
	fn music_level(&self, snapshot: fn(&Scope, &mut [f32]), cx: &Context<Self>) -> f32 {
		let state = self.state.read(cx);
		match (state.transport, state.scope()) {
			(Transport::Playing, Some(scope)) => {
				let mut samples = vec![0.0; LOUDNESS_SAMPLES];
				snapshot(&scope, &mut samples);
				level(loudness(&samples))
			}
			_ => 0.0,
		}
	}

	/// For Lines and Valleys: how loud each of `count` frequency bands is (decibels, bass first, see
	/// [`measure`]), or nothing when no music is playing. `snapshot` picks which audio is measured.
	fn band_levels(
		&self,
		snapshot: fn(&Scope, &mut [f32]),
		count: usize,
		cx: &Context<Self>,
	) -> Vec<f32> {
		let state = self.state.read(cx);
		match (state.transport, state.scope()) {
			(Transport::Playing, Some(scope)) => {
				let rate = playing_rate(state);
				let mut samples = vec![0.0; window_len(rate)];
				snapshot(&scope, &mut samples);
				measure(&samples, rate, count)
			}
			_ => Vec::new(),
		}
	}

	/// For Valleys' line of light: how loud each of [`LINE_BANDS`] frequency bands is in the left
	/// and in the right channel, as [`Self::band_levels`] gives them, in what is heard now.
	fn stereo_band_levels(&self, cx: &Context<Self>) -> (Vec<f32>, Vec<f32>) {
		let state = self.state.read(cx);
		match (state.transport, state.scope()) {
			(Transport::Playing, Some(scope)) => {
				let rate = playing_rate(state);
				let (left, right) = scope.snapshot_heard_stereo(window_len(rate), PICTURE_LEAD);
				(
					measure(&left, rate, LINE_BANDS),
					measure(&right, rate, LINE_BANDS),
				)
			}
			_ => (Vec::new(), Vec::new()),
		}
	}

	/// For Valleys: fly on by the time since the last frame, faster the louder the newest audio is.
	/// The line of light takes its shape from what is heard, and the land its shape from the line
	/// (see [`ValleysScene::move_line`] and [`ValleysScene::advance`]). Returns whether to keep animating.
	fn update_valleys(&mut self, cx: &Context<Self>) -> bool {
		let now = Instant::now();
		let elapsed = self.last_valleys.map_or(Duration::ZERO, |last| now - last);
		let transport = self.state.read(cx).transport;
		let music = self.music_level(Scope::snapshot_smoothed, cx);
		// What is coming out of the speakers now, so the line jumps with the beat.
		let heard = |scope: &Scope, out: &mut [f32]| scope.snapshot_heard(out, PICTURE_LEAD);
		let bands = self.band_levels(heard, VALLEYS_BANDS, cx);
		let (left, right) = self.stereo_band_levels(cx);
		// The line first: the land it passes over takes its shape.
		let line_moving = self.valleys.move_line(elapsed, transport, &left, &right);
		let flying = self.valleys.advance(elapsed, transport, music, &bands);
		let moving = flying || line_moving;
		self.last_valleys = moving.then_some(now);
		moving
	}

	/// For Canyons: fly on by the time since the last frame, with the music that is heard now (see
	/// [`CanyonsScene::advance`]). Returns whether to keep animating.
	fn update_canyons(&mut self, cx: &Context<Self>) -> bool {
		let now = Instant::now();
		let elapsed = self.last_canyons.map_or(Duration::ZERO, |last| now - last);
		let transport = self.state.read(cx).transport;
		let heard = |scope: &Scope, out: &mut [f32]| scope.snapshot_heard(out, PICTURE_LEAD);
		let level = self.music_level(heard, cx);
		let bands = self.band_levels(heard, canyons::BANDS, cx);
		let moving = self
			.canyons
			.borrow_mut()
			.advance(elapsed, transport, level, &bands);
		self.last_canyons = moving.then_some(now);
		moving
	}

	/// For Earth: start a fresh scene: another film, opening on another shot than the last one
	/// (see [`EarthScene::after`]), under new clouds.
	fn arrive_at_earth(&mut self) {
		// Only the seed's last digits are wanted: they change the fastest.
		self.earth = Some(EarthScene::after(self.earth, seed() as u32, unix_now()));
		self.last_earth = None;
		self.earth_opened = None;
	}

	/// For Earth: move the film on by the time since the last frame (see
	/// [`EarthScene::advance`]). Returns whether to keep animating.
	fn update_earth(&mut self, cx: &Context<Self>) -> bool {
		let now = Instant::now();
		let elapsed = self.last_earth.map_or(Duration::ZERO, |last| now - last);
		let transport = self.state.read(cx).transport;
		let moving = self
			.earth
			.as_mut()
			.is_some_and(|earth| earth.advance(elapsed, transport, unix_now()));
		self.last_earth = moving.then_some(now);
		moving
	}

	/// For Earth: the maps to draw now, or `None` until they are ready. Any that are missing, for
	/// now or for soon (see [`EarthScene::weathers`]), are worked out on a background thread, one
	/// at a time, as each takes a noticeable moment; then Earth is drawn again.
	fn current_earth_maps(
		&mut self,
		scene: EarthScene,
		cx: &mut Context<Self>,
	) -> Option<Arc<Maps>> {
		let weathers = scene.weathers();
		let maps = &mut self.earth_maps;
		maps.retain(|maps| weathers.contains(&maps.weather()));
		let ready = |weather: u32| maps.iter().find(|maps| maps.weather() == weather);
		// Another pointer to the same maps, not a copy of them (`Arc` counts its pointers, and
		// works across threads).
		let now = ready(weathers[0]).cloned();
		let missing = weathers.into_iter().find(|&w| ready(w).is_none());
		if let Some(weather) = missing.filter(|_| !self.earth_maps_asked) {
			self.earth_maps_asked = true;
			let maps = cx
				.background_executor()
				.spawn(async move { Maps::new(weather) });
			cx.spawn(async move |this, cx| {
				let maps = maps.await;
				// This only fails if the window has closed meanwhile.
				this.update(cx, |this, cx| {
					this.earth_maps.push(Arc::new(maps));
					this.earth_maps_asked = false;
					cx.notify();
				})
				.ok();
			})
			.detach();
		}
		now
	}

	fn render_earth(
		&mut self,
		colors: EarthColors,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let maps = self.current_earth_maps(self.earth.unwrap_or_default(), cx);
		self.earth_opened = maps
			.as_ref()
			.map(|_| self.earth_opened.unwrap_or_else(Instant::now));
		let hidden = earth_hidden(self.earth_opened.map(|opened| opened.elapsed()));
		// Even while paused, the fade has to run to its end.
		let fading = maps.is_some() && hidden > 0.0;
		if self.update_earth(cx) || fading {
			self.request_next_frame(window, cx);
		}
		// `EarthScene` is `Copy`, so the canvas (which paints after `render` returns) gets its
		// own copy of the scene.
		let scene = self.earth.unwrap_or_default();
		// Where the sun and Moon really are, by the clock (see [`EarthScene::sky`]).
		let sky = scene.sky();
		// Another pointer to the same sheets, like the maps.
		let sheets = Rc::clone(&self.earth_sheets);
		canvas(
			|_, _, _| {},
			move |bounds, _, window, _| {
				if let Some(maps) = &maps {
					let sheets = &mut sheets.borrow_mut();
					paint_earth(bounds, scene, sky, colors, Some(maps), sheets, window);
				}
				if hidden > 0.0 {
					window.paint_quad(fill(bounds, colors.space().opacity(hidden)));
				}
			},
		)
		.size_full()
		.into_any_element()
	}

	fn render_valleys(
		&mut self,
		colors: ValleysColors,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		if self.update_valleys(cx) {
			self.request_next_frame(window, cx);
		}
		// `ValleysScene` is `Copy`, so the canvas (which paints after `render` returns) gets its
		// own copy of the scene.
		let scene = self.valleys;
		// Copying the `Rc` only copies the pointer; both point to the same cache.
		let ground = Rc::clone(&self.valleys_ground);
		canvas(
			|_, _, _| {},
			move |bounds, _, window, _| {
				paint_valleys(bounds, scene, colors, &mut ground.borrow_mut(), window);
			},
		)
		.size_full()
		.into_any_element()
	}

	/// For New Earth: start another film (see [`NewEarthScene::after`]), and have its clouds worked
	/// out on a background thread, as that takes a noticeable moment.
	fn arrive_at_new_earth(&mut self, cx: &mut Context<Self>) {
		// Only the seed's last digits are wanted: they change the fastest.
		let scene = NewEarthScene::after(self.new_earth, seed() as u32);
		self.new_earth = Some(scene);
		self.last_new_earth = None;
		self.earth_opened = None;
		self.new_earth_weather = None;
		let weather = cx.background_executor().spawn(async move {
			// The ground's maps are made ready here too, or the first frame would wait for them.
			Ground::shared();
			Weather::new(scene.weather())
		});
		cx.spawn(async move |this, cx| {
			let weather = weather.await;
			// This only fails if the window has closed meanwhile.
			this.update(cx, |this, cx| {
				// Unless another visit has begun since.
				if this.new_earth.map(NewEarthScene::weather) == Some(scene.weather()) {
					this.new_earth_weather = Some(Arc::new(weather));
					cx.notify();
				}
			})
			.ok();
		})
		.detach();
	}

	/// For New Earth: move the film on, as [`Self::update_earth`] does for Earth.
	fn update_new_earth(&mut self, cx: &Context<Self>) -> bool {
		let now = Instant::now();
		let elapsed = self
			.last_new_earth
			.map_or(Duration::ZERO, |last| now - last);
		let transport = self.state.read(cx).transport;
		let moving = self
			.new_earth
			.as_mut()
			.is_some_and(|earth| earth.advance(elapsed, transport));
		self.last_new_earth = moving.then_some(now);
		moving
	}

	fn render_new_earth(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
		// Another pointer to the same clouds, not a copy of them.
		let weather = self.new_earth_weather.clone();
		self.earth_opened = weather
			.as_ref()
			.map(|_| self.earth_opened.unwrap_or_else(Instant::now));
		let hidden = earth_hidden(self.earth_opened.map(|opened| opened.elapsed()));
		// Even while paused, the fade has to run to its end.
		let fading = weather.is_some() && hidden > 0.0;
		// The film waits for its clouds, so that none of it is missed.
		if weather.is_some() && self.update_new_earth(cx) || fading {
			self.request_next_frame(window, cx);
		}
		let scene = self.new_earth.unwrap_or_default();
		let sheets = Rc::clone(&self.new_earth_sheets);
		canvas(
			|_, _, _| {},
			move |bounds, _, window, _| {
				if let Some(weather) = &weather {
					paint_new_earth(bounds, scene, weather, &mut sheets.borrow_mut(), window);
				}
				if hidden > 0.0 {
					window.paint_quad(fill(bounds, black().opacity(hidden)));
				}
			},
		)
		.size_full()
		.into_any_element()
	}

	fn render_canyons(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
		if self.update_canyons(cx) {
			self.request_next_frame(window, cx);
		}
		let scene = Rc::clone(&self.canyons);
		canvas(
			|_, _, _| {},
			move |bounds, _, window, _| scene.borrow_mut().paint(bounds, window),
		)
		.size_full()
		.into_any_element()
	}

	fn render_lines(
		&mut self,
		shape: LinesShape,
		colors: LinesColors,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let options = lines_options(&self.state.read(cx).settings, shape);
		if self.update_lines(options.music_pulse, cx) {
			self.request_next_frame(window, cx);
		}
		// `LinesScene` is `Copy`, so the canvas (which paints after `render` returns) gets its
		// own copy of the scene.
		let scene = self.lines;
		let glitter = options.glitter;
		canvas(
			|_, _, _| {},
			move |bounds, _, window, _| paint_lines(bounds, &scene, shape, colors, glitter, window),
		)
		.size_full()
		.into_any_element()
	}

	/// New Lines' veil moves on exactly as Lines does, so it shares its scene. Its glitter has a
	/// memory of its own.
	fn render_new_lines(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
		let options = self.state.read(cx).settings.new_lines;
		if self.update_lines(options.music_pulse, cx) {
			self.request_next_frame(window, cx);
		}
		// Copied for the canvas, as in `render_lines`.
		let scene = self.lines;
		let glitter = Rc::clone(&self.new_lines_glitter);
		let now = local_time();
		let sky = Sky::new(current_month(), now.hour, now.day);
		canvas(
			|_, _, _| {},
			move |bounds, _, window, _| {
				let mut glitter = glitter.borrow_mut();
				let shown = options.glitter.then_some(&mut *glitter);
				paint_new_lines(bounds, &scene, sky, shown, window)
			},
		)
		.size_full()
		.into_any_element()
	}
}

impl Render for VisualizerPanel {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		self.last_frame = Instant::now();
		let preset = self.state.read(cx).settings.visualizer_preset;
		if arrives_at_earth(self.last_preset, preset) {
			self.arrive_at_earth();
		}
		if preset == VisualizerPreset::NewEarth && self.last_preset != Some(preset) {
			self.arrive_at_new_earth(cx);
		}
		if self.last_preset.is_some_and(is_spectrogram) && !is_spectrogram(preset) {
			self.spectrogram.borrow_mut().clear(window, cx);
			self.last_spectrogram = None;
		}
		self.last_preset = Some(preset);
		let content = match preset {
			VisualizerPreset::BlurScope => {
				self.shown = None;
				let colors = chosen_scope_colors(&self.state.read(cx).settings);
				self.render_blur_scope(colors, cx)
			}
			VisualizerPreset::ThemeBlurScope => {
				self.shown = None;
				let colors = theme_scope_colors(cx);
				self.render_blur_scope(colors, cx)
			}
			VisualizerPreset::DynamicBlurScope => {
				let colors = self.dynamic_scope_colors(cx);
				self.render_blur_scope(colors, cx)
			}
			VisualizerPreset::LavaLamp => {
				self.shown = None;
				let colors = theme_lava_colors(cx);
				self.render_lava_lamp(colors, window, cx)
			}
			VisualizerPreset::DynamicLavaLamp => {
				let colors = self.dynamic_lava_colors(cx);
				self.render_lava_lamp(colors, window, cx)
			}
			VisualizerPreset::Spectrum => {
				self.shown = None;
				self.render_spectrum(SpectrumColors::Classic, window, cx)
			}
			VisualizerPreset::ThemeSpectrum => {
				self.shown = None;
				let colors = theme_spectrum_colors(cx);
				self.render_spectrum(colors, window, cx)
			}
			VisualizerPreset::DynamicSpectrum => {
				let colors = self.dynamic_spectrum_colors(cx);
				self.render_spectrum(colors, window, cx)
			}
			VisualizerPreset::Spectrogram => {
				self.shown = None;
				self.render_spectrogram(SpectrogramColors::Heat, window, cx)
			}
			VisualizerPreset::ThemeSpectrogram => {
				self.shown = None;
				let colors = theme_spectrogram_colors(cx);
				self.render_spectrogram(colors, window, cx)
			}
			VisualizerPreset::DynamicSpectrogram => {
				let colors = self.dynamic_spectrogram_colors(cx);
				self.render_spectrogram(colors, window, cx)
			}
			VisualizerPreset::Lines | VisualizerPreset::Ribbons => {
				self.shown = None;
				let now = local_time();
				let colors = LinesColors::Classic {
					month: current_month(),
					daylight: daylight(now.hour, now.day),
				};
				self.render_lines(lines_shape(preset), colors, window, cx)
			}
			VisualizerPreset::ThemeLines | VisualizerPreset::ThemeRibbons => {
				self.shown = None;
				let colors = theme_lines_colors(cx);
				self.render_lines(lines_shape(preset), colors, window, cx)
			}
			VisualizerPreset::DynamicLines | VisualizerPreset::DynamicRibbons => {
				let colors = self.dynamic_lines_colors(cx);
				self.render_lines(lines_shape(preset), colors, window, cx)
			}
			VisualizerPreset::NewLines => {
				self.shown = None;
				self.render_new_lines(window, cx)
			}
			VisualizerPreset::Valleys => {
				self.shown = None;
				self.render_valleys(ValleysColors::Classic, window, cx)
			}
			VisualizerPreset::ThemeValleys => {
				self.shown = None;
				let colors = theme_valleys_colors(cx);
				self.render_valleys(colors, window, cx)
			}
			VisualizerPreset::DynamicValleys => {
				let colors = self.dynamic_valleys_colors(cx);
				self.render_valleys(colors, window, cx)
			}
			VisualizerPreset::Canyons => {
				self.shown = None;
				self.render_canyons(window, cx)
			}
			VisualizerPreset::Earth => {
				self.shown = None;
				self.render_earth(EarthColors::Natural, window, cx)
			}
			VisualizerPreset::NewEarth => {
				self.shown = None;
				self.render_new_earth(window, cx)
			}
			VisualizerPreset::ThemeEarth => {
				self.shown = None;
				let colors = theme_earth_colors(cx);
				self.render_earth(colors, window, cx)
			}
			VisualizerPreset::DynamicEarth => {
				let colors = self.dynamic_earth_colors(cx);
				self.render_earth(colors, window, cx)
			}
		};
		// The dynamic presets paint the cover's color over the theme's. Spectrum is always on
		// black; Theme and Dynamic Spectrum paint their own background. Blur Scope (in the
		// color picked in Settings) is always on black too.
		let background = match preset {
			VisualizerPreset::ThemeBlurScope
			| VisualizerPreset::DynamicBlurScope
			| VisualizerPreset::LavaLamp
			| VisualizerPreset::DynamicLavaLamp
			| VisualizerPreset::ThemeSpectrum
			| VisualizerPreset::DynamicSpectrum
			| VisualizerPreset::ThemeSpectrogram
			| VisualizerPreset::DynamicSpectrogram
			| VisualizerPreset::ThemeLines
			| VisualizerPreset::DynamicLines
			| VisualizerPreset::ThemeRibbons
			| VisualizerPreset::DynamicRibbons
			| VisualizerPreset::ThemeValleys
			| VisualizerPreset::DynamicValleys
			| VisualizerPreset::ThemeEarth
			| VisualizerPreset::DynamicEarth => cx.theme().sidebar,
			VisualizerPreset::BlurScope
			| VisualizerPreset::Spectrum
			| VisualizerPreset::Spectrogram
			| VisualizerPreset::Lines
			| VisualizerPreset::Ribbons
			| VisualizerPreset::NewLines
			| VisualizerPreset::Valleys
			| VisualizerPreset::Canyons
			| VisualizerPreset::Earth
			| VisualizerPreset::NewEarth => black(),
		};
		div().size_full().bg(background).child(content)
	}
}

/// Whether the Lava Lamps need new blobs: true when the `playing` album differs from the `last`
/// one they were rolled for (or none was yet). `playing` is `None` when nothing is playing
/// (e.g. stopped), which keeps the blobs as they are.
fn is_new_album(last: Option<&str>, playing: Option<&str>) -> bool {
	match playing {
		Some(album) => last != Some(album),
		None => false,
	}
}

/// What counts as "the album" when picking the Lava Lamp's blobs: the album name, or for a
/// track without one, the folder it is in (an untagged album is usually one folder).
fn album_key(album: Option<&str>, path: &Path) -> String {
	match album {
		Some(album) => album.to_string(),
		None => path
			.parent()
			.map(|folder| folder.display().to_string())
			.unwrap_or_default(),
	}
}

/// Whether one of Earth's presets is drawn in place of `last` (`None` before anything was
/// drawn), so Earth has just been arrived at. Switching between Earth's own color versions
/// isn't arriving: they carry on with the same film and clouds.
fn arrives_at_earth(last: Option<VisualizerPreset>, now: VisualizerPreset) -> bool {
	is_earth(now) && !last.is_some_and(is_earth)
}

/// Whether `preset` is one of Earth's (natural, theme or dynamic colors).
fn is_earth(preset: VisualizerPreset) -> bool {
	matches!(
		preset,
		VisualizerPreset::Earth | VisualizerPreset::ThemeEarth | VisualizerPreset::DynamicEarth
	)
}

/// Whether `preset` is one of the Spectrograms, which share one picture.
fn is_spectrogram(preset: VisualizerPreset) -> bool {
	matches!(
		preset,
		VisualizerPreset::Spectrogram
			| VisualizerPreset::ThemeSpectrogram
			| VisualizerPreset::DynamicSpectrogram
	)
}

/// How long Earth takes to fade in on each visit.
const EARTH_FADE_IN: Duration = Duration::from_millis(900);

/// How much of Earth is still hidden (1 all of it, 0 none) `since_ready`, the time since its maps
/// were ready, or `None` if they aren't. Without them there are no clouds, which would pop up
/// a moment after the rest, so nothing shows until then and it all fades in together.
fn earth_hidden(since_ready: Option<Duration>) -> f32 {
	since_ready.map_or(1.0, |since| {
		1.0 - smoothstep(0.0, EARTH_FADE_IN.as_secs_f32(), since.as_secs_f32())
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn earth_stays_hidden_until_its_clouds_are_ready_then_fades_in() {
		assert_eq!(earth_hidden(None), 1.0);
		assert_eq!(earth_hidden(Some(Duration::ZERO)), 1.0);
		let half_way = earth_hidden(Some(EARTH_FADE_IN / 2));
		assert!((half_way - 0.5).abs() < 0.01, "{half_way}");
		assert_eq!(earth_hidden(Some(EARTH_FADE_IN)), 0.0);
		assert_eq!(earth_hidden(Some(EARTH_FADE_IN * 100)), 0.0);
	}

	#[test]
	fn coming_from_another_visualizer_arrives_at_earth() {
		use VisualizerPreset::{BlurScope, DynamicEarth, Earth, ThemeEarth};
		// At start-up, or coming from another visualizer, is arriving.
		assert!(arrives_at_earth(None, Earth));
		assert!(arrives_at_earth(Some(BlurScope), ThemeEarth));
		// Staying on Earth, or switching between its colors, isn't; nor is leaving it.
		assert!(!arrives_at_earth(Some(Earth), Earth));
		assert!(!arrives_at_earth(Some(Earth), DynamicEarth));
		assert!(!arrives_at_earth(Some(DynamicEarth), ThemeEarth));
		assert!(!arrives_at_earth(Some(Earth), BlurScope));
		assert!(!arrives_at_earth(None, BlurScope));
	}

	#[test]
	fn a_limited_frame_comes_at_the_refresh_closest_to_its_length() {
		// Which refresh of a monitor the next frame comes at.
		let refresh = |hertz: f64, length: Duration| {
			(1..)
				.find(|&n| frame_is_due(Duration::from_secs_f64(f64::from(n) / hertz), length))
				.expect("a frame is due sooner or later")
		};
		assert_eq!(refresh(60.0, FRAME_60), 1);
		assert_eq!(refresh(59.94, FRAME_60), 1);
		assert_eq!(refresh(100.0, FRAME_60), 2);
		assert_eq!(refresh(120.0, FRAME_60), 2);
		assert_eq!(refresh(60.0, FRAME_30), 2);
		assert_eq!(refresh(120.0, FRAME_30), 4);
		// A frame that took too long isn't held up any further.
		assert!(frame_is_due(Duration::from_millis(25), FRAME_60));
	}

	#[test]
	fn the_visualizer_slows_down_in_the_background() {
		assert_eq!(frame_length(false, false), None, "follows the monitor");
		assert_eq!(frame_length(true, false), Some(FRAME_60));
		assert_eq!(frame_length(true, true), Some(FRAME_30));
		assert_eq!(frame_length(false, true), Some(FRAME_30));
	}

	#[test]
	fn lines_and_ribbons_have_their_own_options() {
		let mut settings = Settings::default();
		settings.lines.glitter = false;
		settings.ribbons.music_pulse = false;
		let lines = lines_options(&settings, LinesShape::OneRibbon);
		let ribbons = lines_options(&settings, LinesShape::ThreeRibbons);
		assert!(!lines.glitter && lines.music_pulse);
		assert!(ribbons.glitter && !ribbons.music_pulse);
	}

	#[test]
	fn album_key_is_the_album_or_else_the_folder() {
		let path = Path::new("/music/Some Band/First Album/01 Song.flac");
		assert_eq!(album_key(Some("First Album"), path), "First Album");
		assert_eq!(album_key(None, path), "/music/Some Band/First Album");
		let next_track = Path::new("/music/Some Band/First Album/02 Other.flac");
		assert_eq!(album_key(None, path), album_key(None, next_track));
	}

	#[test]
	fn the_first_album_rolls_a_lamp() {
		assert!(is_new_album(None, Some("Oncle Jazz")));
	}

	#[test]
	fn the_lamp_stays_while_one_album_plays() {
		assert!(!is_new_album(Some("Oncle Jazz"), Some("Oncle Jazz")));
	}

	#[test]
	fn coming_back_to_an_album_rolls_a_new_lamp() {
		// Oncle Jazz, then another album, then Oncle Jazz again: a new roll each time.
		let mut last = None;
		let mut rolls = 0;
		for album in ["Oncle Jazz", "Oncle Jazz", "Other Album", "Oncle Jazz"] {
			if is_new_album(last, Some(album)) {
				rolls += 1;
				last = Some(album);
			}
		}
		assert_eq!(rolls, 3);
	}

	#[test]
	fn stopping_keeps_the_lamp() {
		assert!(!is_new_album(Some("Oncle Jazz"), None));
		assert!(!is_new_album(None, None));
	}
}
