//! The New Earth visualizer: the planet as a film camera in space would catch it.
//!
//! It is a second take on the idea behind Earth ([`crate::earth`]), closer to the PS3's Earth music
//! visualizer in the things that one does its own way: great storms under real shadows, air whose
//! colors come from how it scatters sunlight, a nearly black sea with the sun's glint on it, glare
//! from everything too bright, rays round the sun, and directed shots, each with a sun of its own.
//! Like the PS3's it has no city lights, and it ignores the music: it moves while music plays and
//! rests when it stops.
//!
//! Only the ideas are the PS3's: none of Sony's code, shaders, settings, camera paths or images are
//! used. The land comes from the same public maps as Earth's (see [`crate::earth_land`]); the clouds
//! are made up.
//!
//! How a frame is put together, from the back to the front (see [`paint_new_earth`]):
//! 1. **The sky**: the real stars, planets, Moon and sun for the shot's moment
//!    ([`crate::earth_sky`]).
//! 2. **The land** as it would look in full sunlight, its soft colors first and then sharp shapes for
//!    mountains, deserts, snow and ice.
//! 3. **The sea**, cut out along the real coastlines.
//! 4. **The light** ([`crate::new_earth_light`]): one see-through sheet holding day and night, the
//!    air, the clouds ([`crate::new_earth_weather`]) and their shadows, the glint and the glare.
//! 5. **The sun's rays**, drawn over everything, as they are made in the lens.
//!
//! Where the camera is comes from [`crate::new_earth_shots`].

use std::f32::consts::TAU;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use gpui::{Bounds, ContentMask, Hsla, Pixels, Point, Rgba, Window, fill, point, px};

use crate::earth::{EarthColors, fade_between, globe_map, paint_shapes, place_seen, slope_shift};
use crate::earth_globe::{
	Camera, Outline, Vector, disc_outline, fill_path, latitude_of, layer_shapes, longitude_of,
};
use crate::earth_grain::paint_grain;
use crate::earth_maps::{Ground, Rgb, blend};
use crate::earth_sheet::{Ink, Inks, Sheet, Tolerance};
use crate::earth_sky::{AirAhead, paint_moon, paint_planets, paint_stars, paint_sun, sky_at};
use crate::lines::{eased, unit};
use crate::new_earth_light::{EarthMaps, Light, Metering, SunGlare, globe_radius};
use crate::new_earth_shots::{aim, darkness, moment, showing};
use crate::new_earth_weather::Weather;
use crate::state::Transport;
use crate::valleys::smoothstep;

/// How long the film takes to reach full speed after play is pressed, and to drift to a halt after a
/// stop. (Pausing freezes it at once.)
const START_TIME: Duration = Duration::from_millis(1500);
const SETTLE_TIME: Duration = Duration::from_millis(3000);
/// How fast the clouds drift eastwards over the ground (radians a second).
const CLOUD_DRIFT: f32 = 0.00035;
/// The light's sheet is made of at most about this many of its smallest squares, however big the
/// picture is, and they are never smaller than this (pixels).
const FINEST_SQUARES: f32 = 40_000.0;
const FINEST: f32 = 2.0;
/// How long a stretch of time (seconds) a sheet is worked out for (see [`crate::earth_sheet`]).
const STRETCH: f32 = 1.0 / 12.0;
/// The land's smallest squares are this much bigger than the light's: it changes more softly.
const LAND_ROUGHER: f32 = 2.0;
const LAND_TOLERANCE: Tolerance = Tolerance {
	dark: 0.007,
	bright: 0.014,
};
/// In the dark sky a square even two of the screen's steps off shows as a block in the glow.
const LIGHT_TOLERANCE: Tolerance = Tolerance {
	dark: 0.003,
	bright: 0.016,
};
/// How far from the globe's edge (pixels) the ground's grain stays (see [`crate::earth_grain`]).
const GRAIN_MARGIN: f32 = 4.0;

/// The sea, nearly black as in a satellite's picture, and the shallows along the coasts.
const SEA: Rgb = [0.020, 0.045, 0.115];
const SHALLOWS: Rgb = [0.028, 0.085, 0.165];
/// Land right at the globe's edge, where the soft colors stop short.
pub const PLAIN_LAND: Rgb = [0.25, 0.26, 0.15];
/// Dry grassland, near-desert, sand and the palest dunes, and how strongly each is painted: the
/// ground's own texture shows through.
pub const DRY: [(Rgb, f32); 4] = [
	([0.52, 0.42, 0.26], 0.20),
	([0.67, 0.51, 0.33], 0.20),
	([0.82, 0.64, 0.43], 0.22),
	([0.91, 0.76, 0.55], 0.30),
];
/// Hills, highlands and high mountains, the same way.
pub const HEIGHTS: [(Rgb, f32); 3] = [
	([0.30, 0.25, 0.14], 0.18),
	([0.40, 0.31, 0.20], 0.26),
	([0.47, 0.38, 0.28], 0.38),
];
/// How strong the shadowed and the sunlit side of a height are.
const SLOPES: (f32, f32) = (0.22, 0.07);
/// Thin snow, thick snow and ice.
const WHITES: [(Rgb, f32); 3] = [
	([0.80, 0.84, 0.90], 0.62),
	([0.92, 0.94, 0.97], 0.90),
	([0.89, 0.93, 0.97], 0.96),
];
/// How much stronger the land's soft colors are made.
const RICHER: f32 = 1.35;
/// The red earth of Australia: its color, its middle (degrees) and how far it reaches.
const RED_EARTH: Rgb = [0.62, 0.30, 0.15];
const RED_MIDDLE: (f32, f32) = (131.0, -25.0);
const RED_REACH: (f32, f32) = (15.0, 8.0);

/// How many rays the sun has, the shortest and longest (shares of half the picture's shorter side),
/// and how wide they are at the sun (the same).
const RAYS: u32 = 18;
const RAY_LENGTHS: (f32, f32) = (0.22, 0.95);
const RAY_WIDTH: f32 = 0.011;
const RAY_STRENGTH: f32 = 0.34;
/// How slowly the rays turn (radians a second).
const RAY_TURN: f32 = 0.006;

/// Where the film has got to.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NewEarthScene {
	/// How long it has run (seconds). It stands still while the music does.
	time: f32,
	/// How fast it runs, from 0 (still) to 1 (full speed).
	speed: f32,
	/// Which film it is: a random number that decides the order of its shots.
	film: u32,
}

impl NewEarthScene {
	/// A fresh film, picked by the random number `seed`, that doesn't open on the shot `last` was
	/// showing.
	pub fn after(last: Option<NewEarthScene>, seed: u32) -> Self {
		let mut film = seed;
		if let Some(last) = last {
			while showing(0.0, film) == showing(last.time, last.film) {
				film = film.wrapping_add(1);
			}
		}
		Self {
			film,
			..Self::default()
		}
	}

	/// The number of its weather (see [`Weather::new`]).
	pub fn weather(self) -> u32 {
		self.film
	}

	/// Move on by `elapsed` real time. Playing eases up to full speed, stopping eases down to a halt
	/// and pausing freezes it at once. Returns whether it is still moving (so whether another frame
	/// is needed).
	pub fn advance(&mut self, elapsed: Duration, transport: Transport) -> bool {
		match transport {
			Transport::Paused => return false,
			Transport::Playing => self.speed = eased(self.speed, elapsed, START_TIME, true),
			Transport::Stopped => self.speed = eased(self.speed, elapsed, SETTLE_TIME, false),
		}
		self.time += elapsed.as_secs_f32() * self.speed;
		transport == Transport::Playing || self.speed > 0.0
	}

	/// How dark the picture is, for the change of shot. A film that came to rest in the middle of one
	/// isn't left dark.
	fn darkness(self) -> f32 {
		darkness(self.time, self.film) * self.speed
	}

	/// The same film `seconds` later.
	fn later(self, seconds: f32) -> Self {
		Self {
			time: self.time + seconds,
			..self
		}
	}
}

/// The sheets of land and light for one stretch of time (see [`STRETCH`]).
#[derive(Default)]
struct Sheets {
	land: Sheet,
	light: Sheet,
	/// What the camera measured at the start and at the end.
	metering: [Metering; 2],
}

/// What a set of sheets is for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Frame {
	scene: NewEarthScene,
	bounds: Bounds<Pixels>,
	scale: f32,
}

/// The sheets being shown, and those that follow, which are worked out in the background meanwhile. No
/// frame of a picture that is already moving waits for them: if they are late, the last ones stay a
/// moment longer.
#[derive(Default)]
pub struct NewEarthSheets {
	shown: Sheets,
	/// What the shown sheets are for. Their stretch of time starts at its scene's time.
	seen: Option<Frame>,
	/// What the next ones are for, and the thread working them out.
	next: Option<(Frame, JoinHandle<Sheets>)>,
	/// Those shown last, whose memory the next ones are written into.
	spare: Sheets,
}

impl Frame {
	/// Whether it shows the same film in the same place as `other`, at whatever time and speed.
	fn follows(self, other: Frame) -> bool {
		(self.scene.film, self.bounds, self.scale) == (other.scene.film, other.bounds, other.scale)
	}

	/// How wide and high the picture is (pixels).
	fn size(self) -> (f32, f32) {
		let size = self.bounds.size;
		(f32::from(size.width), f32::from(size.height))
	}

	/// The camera.
	fn camera(self) -> Camera {
		let (left, top) = (self.bounds.origin.x, self.bounds.origin.y);
		let (width, height) = self.size();
		let aim = aim(self.scene.time, self.scene.film);
		Camera::new(aim, left.into(), top.into(), width, height)
	}

	/// How wide the light's smallest squares are (pixels): small enough for the globe's size, but
	/// never so many that they take too long.
	fn finest(self) -> f32 {
		let (width, height) = self.size();
		let globe = std::f32::consts::PI * (1.15 * globe_radius(self.camera())).powi(2);
		((width * height).min(globe) / FINEST_SQUARES)
			.sqrt()
			.max(FINEST)
	}

	/// The light in it, looked at every `finest` pixels, with a `metering` if it is known (see
	/// [`Light::new`]).
	fn light(self, maps: EarthMaps, finest: f32, metering: Option<Metering>) -> Light {
		let sun = sky_at(moment(self.scene.time, self.scene.film)).sun;
		let drift = self.scene.time * CLOUD_DRIFT;
		Light::new(
			self.camera(),
			sun,
			maps,
			drift,
			finest,
			self.size(),
			metering,
		)
	}
}

impl NewEarthSheets {
	/// Get ready for `now`: move on to the next stretch of time once the last is over, and have the
	/// one after it worked out in the background. Returns how far through its stretch `now` is (0 to
	/// 1).
	fn refresh(&mut self, now: Frame, weather: &Arc<Weather>) -> f32 {
		let age = match self.seen {
			Some(seen) if seen.follows(now) => (now.scene.time - seen.scene.time).max(0.0),
			_ => f32::INFINITY,
		};
		if age == f32::INFINITY {
			// Nothing for this picture yet, so this once the frame has to wait.
			self.shown = work_out(std::mem::take(&mut self.shown), now, weather);
			self.seen = Some(now);
			self.next = None;
		} else if age >= STRETCH
			&& let Some((starts, next)) = self.next.take_if(|(_, next)| next.is_finished())
		{
			let next = next.join().expect("working out the sheets never fails");
			self.spare = std::mem::replace(&mut self.shown, next);
			self.seen = Some(starts);
		}
		let Some(seen) = self.seen else {
			return 0.0;
		};
		// Not before the picture has moved on: while the window is being resized every frame is a new
		// picture, and the next stretch would never be used.
		if now.scene.time > seen.scene.time && self.next.is_none() {
			// It carries on exactly where this stretch ends. If that is already over, it starts from
			// now instead: working out what has gone by would leave every later one late as well.
			let mut after = seen;
			after.scene.time = (seen.scene.time + STRETCH).max(now.scene.time);
			// The thread may outlive this frame, so it gets a share in the weather. Cloning an `Arc`
			// only counts one more owner; the map isn't copied.
			let weather = Arc::clone(weather);
			let spare = std::mem::take(&mut self.spare);
			let work = move || work_out(spare, after, &weather);
			self.next = Some((after, thread::spawn(work)));
		}
		((now.scene.time - seen.scene.time) / STRETCH).clamp(0.0, 1.0)
	}
}

/// Turn `sheets` into those for the stretch of time that starts with `frame`.
fn work_out(mut sheets: Sheets, frame: Frame, weather: &Weather) -> Sheets {
	let maps = EarthMaps {
		ground: Ground::shared(),
		weather,
	};
	let finest = frame.finest();
	let lights = [0.0, 0.5, 1.0].map(|share| {
		let frame = Frame {
			scene: frame.scene.later(share * STRETCH),
			..frame
		};
		frame.light(maps, finest, None)
	});
	let lights = lights.each_ref();
	// Copied (they are small), as the lights they belong to end with this function.
	sheets.metering = [lights[0], lights[2]].map(|light| light.metering().clone());
	let Frame { bounds, scale, .. } = frame;
	let inks = Inks::over_time(lights.map(|light| move |x, y| light.ink(x, y)));
	sheets
		.light
		.work_out(bounds, finest, scale, LIGHT_TOLERANCE, inks);
	let finest = LAND_ROUGHER * finest;
	let inks = Inks::over_time(
		lights.map(|light| move |x, y| land_ink(light.camera(), x, y, finest, maps.ground)),
	);
	sheets
		.land
		.work_out(bounds, finest, scale, LAND_TOLERANCE, inks);
	sheets
}

/// The land's soft color at `(x, y)` on screen. It covers the sea as well, which is painted over it.
/// It fades out a few squares (each `finest` pixels wide) from the globe's edge, so that none sticks
/// out.
fn land_ink(camera: Camera, x: f32, y: f32, finest: f32, ground: &Ground) -> Ink {
	let Some(place) = place_seen(camera, x, y, 2.0 * finest) else {
		return [0.0; 4];
	};
	let shows = smoothstep(0.05, 0.3, camera.facing(place));
	let [r, g, b] = land_color(ground.color(place), place).map(|c| c * shows);
	[r, g, b, shows]
}

/// The land at `place`, whose climate's color is `climate`, as a satellite's camera sees it: deeper
/// and less yellow than from nearby, and red in the middle of Australia.
pub fn land_color(climate: Rgb, place: Vector) -> Rgb {
	let [r, g, b] = climate;
	// Forest is darkest; bare ground keeps its brightness.
	let green = smoothstep(0.0, 0.08, g - r);
	let deep = 0.88 - 0.28 * green;
	let color = [r * deep, g * (deep + 0.02), b * (deep + 0.06)];
	// Richer, as the air between will pale it.
	let grey = 0.3 * color[0] + 0.59 * color[1] + 0.11 * color[2];
	let color = color.map(|c| (grey + RICHER * (c - grey)).clamp(0.0, 1.0));
	let (longitude, latitude) = (longitude_of(place), latitude_of(place));
	let (x, y) = (
		(longitude.to_degrees() - RED_MIDDLE.0) / RED_REACH.0,
		(latitude.to_degrees() - RED_MIDDLE.1) / RED_REACH.1,
	);
	blend(color, RED_EARTH, 0.75 * (-x * x - y * y).exp())
}

/// Paint `scene` into `bounds`, under the clouds of `weather`. `sheets` are kept from frame to frame
/// (see [`NewEarthSheets`]).
///
/// Soft squares are painted in layers covering the whole picture (`paint_layer`), and shapes outside
/// them, for the reasons [`crate::earth::paint_earth`] gives.
pub fn paint_new_earth(
	bounds: Bounds<Pixels>,
	scene: NewEarthScene,
	weather: &Arc<Weather>,
	sheets: &mut NewEarthSheets,
	window: &mut Window,
) {
	let colors = EarthColors::Natural;
	window.paint_quad(fill(bounds, colors.space()));
	let frame = Frame {
		scene,
		bounds,
		scale: window.scale_factor(),
	};
	let (width, height) = frame.size();
	if width <= 0.0 || height <= 0.0 {
		return;
	}
	let share = sheets.refresh(frame, weather);
	let maps = EarthMaps {
		ground: Ground::shared(),
		weather,
	};
	let [start, end] = &sheets.shown.metering;
	let light = frame.light(maps, frame.finest(), Some(start.towards(end, share)));
	let camera = light.camera();
	let sky = sky_at(moment(scene.time, scene.film));
	window.with_content_mask(Some(ContentMask { bounds }), |window| {
		// Stars show best in a dark picture, and a bright globe drowns them.
		let stars = light.exposure().min(1.6);
		// The light's sheet, painted over them, dims them where they are behind the air.
		let air = AirAhead::Clear;
		paint_stars(bounds, camera, sky.stars, stars, air, colors, window);
		paint_planets(bounds, camera, sky, stars, air, colors, window);
		paint_moon(camera, sky, air, colors, window);
		window.paint_layer(|window| paint_sun(camera, sky.sun, colors, window));
		if let Some(globe) = fill_path(&[&disc_outline(camera)]) {
			window.paint_path(globe, painted(PLAIN_LAND, 1.0));
		}
		sheets.shown.land.paint(share, window);
		paint_land(camera, sky.sun, window);
		paint_sea(camera, window);
		window.paint_layer(|window| {
			let hidden = |x: f32, y: f32| {
				place_seen(camera, x, y, GRAIN_MARGIN)?;
				Some(light.ink(x, y)[3])
			};
			paint_grain(bounds, hidden, window);
		});
		sheets.shown.light.paint(share, window);
		if let Some(sun) = light.sun_glare() {
			paint_rays(sun, scene, window);
		}
		let dark = scene.darkness();
		if dark > 0.0 {
			window.paint_quad(fill(bounds, colors.space().opacity(dark)));
		}
	});
}

/// `color` with opacity `alpha`, ready to paint with.
fn painted([r, g, b]: Rgb, alpha: f32) -> Hsla {
	Hsla::from(Rgba { r, g, b, a: alpha })
}

/// Paint what the maps know about the land as sharp shapes: mountains, dry land, snow and ice.
/// Whatever stands up from the ground gets a shadowed side away from the `sun`, and a lit one.
fn paint_land(camera: Camera, sun: Vector, window: &mut Window) {
	let map = globe_map();
	let shift = slope_shift(camera, sun);
	let mut layer = |outlines: &[Outline], (color, alpha): (Rgb, f32), stands_up: bool| {
		let shapes = layer_shapes(camera, outlines);
		if let Some((x, y)) = shift.filter(|_| stands_up) {
			paint_shapes(&shapes, (-x, -y), painted([0.0; 3], SLOPES.0), window);
			paint_shapes(&shapes, (x, y), painted([1.0; 3], SLOPES.1), window);
		}
		paint_shapes(&shapes, (0.0, 0.0), painted(color, alpha), window);
	};
	for (outlines, look) in map.heights.iter().zip(HEIGHTS) {
		layer(outlines, look, true);
	}
	for (outlines, look) in map.dry.iter().zip(DRY) {
		layer(outlines, look, false);
	}
	let [thin, thick, ice] = WHITES;
	layer(&map.snow[0], thin, true);
	layer(&map.snow[1], thick, true);
	layer(&map.ice, ice, false);
}

/// Paint the sea over whatever isn't land, along the real coastlines. Shapes are filled where an odd
/// number of outlines lie round a spot, so adding the whole globe's outline to the land's fills
/// everything but the land.
fn paint_sea(camera: Camera, window: &mut Window) {
	let map = globe_map();
	let all_but = |outlines: &[Outline]| {
		let mut shapes = layer_shapes(camera, outlines);
		shapes.push(disc_outline(camera));
		shapes
	};
	let nowhere = (0.0, 0.0);
	paint_shapes(&all_but(&map.land), nowhere, painted(SHALLOWS, 1.0), window);
	paint_shapes(&all_but(&map.shelf), nowhere, painted(SEA, 1.0), window);
	paint_shapes(
		&layer_shapes(camera, &map.water),
		nowhere,
		painted(SEA, 1.0),
		window,
	);
}

/// Paint the rays round the sun: thin needles of light, each of its own length, that a lens makes
/// round something so bright. They turn very slowly, and no two suns have quite the same ones.
fn paint_rays(sun: SunGlare, scene: NewEarthScene, window: &mut Window) {
	let middle = (sun.x, sun.y);
	for ray in 0..RAYS {
		let (angle, long) = ray_shape(ray, scene);
		let long = long * sun.unit * sun.shows.sqrt();
		let (sin, cos) = angle.sin_cos();
		let half = RAY_WIDTH * sun.unit / 2.0;
		let at = |along: f32, aside: f32| -> Point<Pixels> {
			point(
				px(middle.0 + along * cos - aside * sin),
				px(middle.1 + along * sin + aside * cos),
			)
		};
		let (heart, tip) = (at(0.0, 0.0), at(long, 0.0));
		let corners = [at(0.0, half), at(0.0, -half), tip];
		let area = corners
			.iter()
			.fold(Bounds::from_corners(tip, tip), |area, corner| {
				area.union(&Bounds::from_corners(*corner, *corner))
			});
		let color = painted(sun.color, RAY_STRENGTH * sun.shows);
		if let Some(path) = fill_path(&[&corners]) {
			window.paint_path(path, fade_between(area, (tip, heart), color));
		}
	}
}

/// Which way ray number `ray` points (radians), and how long it is (see [`RAY_LENGTHS`]).
fn ray_shape(ray: u32, scene: NewEarthScene) -> (f32, f32) {
	let seed = scene.film.wrapping_mul(64) + ray;
	let apart = TAU / RAYS as f32;
	let angle = (ray as f32 + 0.8 * unit(seed)) * apart + scene.time * RAY_TURN;
	let (short, long) = RAY_LENGTHS;
	// Mostly short ones, and a few long.
	(angle, short + (long - short) * unit(seed ^ 0x5A5A).powi(3))
}

#[cfg(test)]
mod tests {
	use std::sync::OnceLock;

	use gpui::size;

	use super::*;

	fn frame(time: f32, film: u32, w: f32, h: f32) -> Frame {
		Frame {
			scene: NewEarthScene {
				time,
				film,
				speed: 1.0,
			},
			bounds: Bounds::new(point(px(0.0), px(0.0)), size(px(w), px(h))),
			scale: 1.0,
		}
	}

	/// A quick weather for tests that are not about the clouds.
	fn weather() -> Arc<Weather> {
		static WEATHER: OnceLock<Arc<Weather>> = OnceLock::new();
		Arc::clone(WEATHER.get_or_init(|| Arc::new(Weather::new(5))))
	}

	#[test]
	fn every_place_in_every_shot_has_a_real_color() {
		let weather = weather();
		let maps = EarthMaps {
			ground: Ground::shared(),
			weather: &weather,
		};
		// Through a whole film, in a wide window and a tall one.
		for step in 0..70 {
			for (width, height) in [(1600.0, 900.0), (500.0, 900.0)] {
				let frame = frame(step as f32 * 30.0, 3, width, height);
				let light = frame.light(maps, frame.finest(), None);
				for k in 0..200 {
					let (x, y) = (unit(k) * width, unit(k + 1000) * height);
					let ink = light.ink(x, y);
					assert!(ink.iter().all(|part| (0.0..=1.0).contains(part)), "{ink:?}");
					// See-through color can't add more light than it hides.
					assert!(ink[..3].iter().all(|part| *part <= ink[3]));
				}
			}
		}
	}

	#[test]
	fn the_film_runs_with_the_music() {
		let mut scene = NewEarthScene::after(None, 7);
		let second = Duration::from_secs(1);
		for _ in 0..3 {
			assert!(scene.advance(second, Transport::Playing));
		}
		let still = scene;
		assert!(!scene.advance(second, Transport::Paused));
		assert_eq!(scene, still);
		assert!(scene.advance(second, Transport::Stopped));
		for _ in 0..3 {
			scene.advance(second, Transport::Stopped);
		}
		let rested = scene;
		assert!(!scene.advance(second, Transport::Stopped));
		assert_eq!(scene, rested);
	}

	#[test]
	fn coming_back_opens_on_another_shot() {
		for seed in 0..60 {
			let last = NewEarthScene::after(None, seed);
			let next = NewEarthScene::after(Some(last), seed);
			assert_ne!(showing(0.0, next.film), showing(0.0, last.film));
		}
	}

	/// Wait until the next sheets are worked out.
	fn wait_for_next(sheets: &NewEarthSheets) {
		let (_, next) = sheets.next.as_ref().expect("the next are on their way");
		while !next.is_finished() {
			thread::yield_now();
		}
	}

	#[test]
	fn a_late_frame_does_not_wait_and_the_next_sheets_catch_up() {
		let mut sheets = NewEarthSheets::default();
		let weather = weather();
		let start = frame(10.0, 0, 160.0, 90.0);
		let at = |seconds: f32| Frame {
			scene: start.scene.later(seconds),
			..start
		};
		sheets.refresh(start, &weather);
		// So late that three stretches have gone by: it shows what there is, and has the sheets for
		// its own time worked out in the background.
		let late = at(3.0 * STRETCH);
		assert_eq!(sheets.refresh(late, &weather), 1.0);
		assert_eq!(sheets.seen, Some(start));
		wait_for_next(&sheets);
		// The next frame picks them up.
		let share = sheets.refresh(at(3.25 * STRETCH), &weather);
		assert!((share - 0.25).abs() < 1e-3, "{share}");
		assert_eq!(sheets.seen, Some(late));
	}

	#[test]
	fn sheets_carry_on_from_one_stretch_to_the_next() {
		let mut sheets = NewEarthSheets::default();
		let weather = weather();
		let start = frame(10.0, 0, 160.0, 90.0);
		let at = |seconds: f32| Frame {
			scene: start.scene.later(seconds),
			..start
		};
		assert_eq!(sheets.refresh(start, &weather), 0.0);
		assert!(sheets.next.is_none(), "nothing has moved yet");
		let share = sheets.refresh(at(0.5 * STRETCH), &weather);
		assert!((share - 0.5).abs() < 1e-3 && sheets.next.is_some());
		wait_for_next(&sheets);
		let share = sheets.refresh(at(1.25 * STRETCH), &weather);
		assert!((share - 0.25).abs() < 1e-3);
	}

	#[test]
	fn metering_blended_between_two_pictures_is_as_good_as_measured() {
		let weather = weather();
		let maps = EarthMaps {
			ground: Ground::shared(),
			weather: &weather,
		};
		for step in 0..8 {
			let start = frame(step as f32 * 70.0 + 10.0, 3, 1600.0, 900.0);
			let at = |share: f32| Frame {
				scene: start.scene.later(share * STRETCH),
				..start
			};
			let measured = |share: f32| at(share).light(maps, start.finest(), None);
			let (first, last) = (measured(0.0), measured(1.0));
			let blended = first.metering().towards(last.metering(), 0.5);
			let blended = at(0.5).light(maps, start.finest(), Some(blended));
			let exact = measured(0.5);
			assert!((blended.exposure() / exact.exposure() - 1.0).abs() < 0.01);
			for k in 0..200 {
				let (x, y) = (unit(k) * 1600.0, unit(k + 1000) * 900.0);
				for (a, b) in blended.ink(x, y).into_iter().zip(exact.ink(x, y)) {
					assert!((a - b).abs() < 0.01, "{a} instead of {b}");
				}
			}
		}
	}

	#[test]
	fn the_sun_has_rays_all_round() {
		let scene = NewEarthScene::after(None, 7);
		let rays: Vec<(f32, f32)> = (0..RAYS).map(|ray| ray_shape(ray, scene)).collect();
		let (short, long) = RAY_LENGTHS;
		assert!(
			rays.iter()
				.all(|(_, length)| (short..=long).contains(length))
		);
		// No two on top of each other, and no wide gap.
		let apart = TAU / RAYS as f32;
		for pair in rays.windows(2) {
			let gap = pair[1].0 - pair[0].0;
			assert!((0.15 * apart..1.85 * apart).contains(&gap));
		}
	}
}
