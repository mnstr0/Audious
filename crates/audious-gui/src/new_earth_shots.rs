//! The camera shots of the New Earth visualizer.
//!
//! The PS3's Earth is filmed from thirty recorded camera paths, each with a sun of its own. Many
//! hardly move at all: a long lens hangs on the edge of the globe and lets it turn. Others start far
//! out in space and swoop in. These shots borrow that way of filming; every path, lens and number is
//! our own (see [`SHOTS`]).
//!
//! Each [`Shot`] picks a day of the year and where the sun stands, then works out the moment that
//! gives exactly that light. So the stars, the planets and the Moon behind it are the real ones for
//! that moment.

use crate::earth_globe::{Aim, Vector, cross, dot, longitude_of, normalised, plus, scaled};
use crate::earth_maps::on_globe;
use crate::earth_shots::compass;
use crate::earth_sky::sun_direction;
use crate::valleys::smoothstep;

/// How long the picture takes to go to black, and to come back, round a change of shot (seconds).
const FADE: f32 = 2.2;
/// The start of the year the shots are set in: 1 January 2026, UTC (seconds after 1 January 1970).
const YEAR: f64 = 1_767_225_600.0;
const DAY: f64 = 86_400.0;
/// How far apart shots that follow each other can be in [`SHOTS`]. None shares a factor with how
/// many shots there are, so stepping by it comes to every shot once before any comes again.
const STRIDES: [usize; 6] = [3, 7, 9, 11, 13, 17];

/// The camera at one end of a shot.
#[derive(Debug, Clone, Copy)]
struct Pose {
	/// The place it is over (degrees), and how far it is from the Earth's middle (Earth radii).
	longitude: f32,
	latitude: f32,
	distance: f32,
	/// How far it looks away from straight down: 0 is straight down, 1 is the globe's edge.
	tilt: f32,
	/// Which way it looks over the ground when tilted (degrees clockwise from north, or from the
	/// sun's direction, see [`Shot::sunward`]).
	bearing: f32,
	/// How far the picture leans over (degrees).
	roll: f32,
	/// How wide its lens sees, across the picture's shorter side (degrees).
	lens: f32,
}

/// A [`Pose`], in the order of its fields.
const fn pose(
	(longitude, latitude): (f32, f32),
	distance: f32,
	tilt: f32,
	bearing: f32,
	roll: f32,
	lens: f32,
) -> Pose {
	Pose {
		longitude,
		latitude,
		distance,
		tilt,
		bearing,
		roll,
		lens,
	}
}

/// One shot: a steady move from one pose to another, under a sun of its own.
#[derive(Debug, Clone, Copy)]
struct Shot {
	seconds: f32,
	/// The day of the year, which decides how far north the sun stands.
	day: f64,
	/// How far east of the camera's first place it is noon as the shot starts (degrees).
	sun_east: f32,
	/// Whether bearings are counted from the sun's direction instead of from north.
	sunward: bool,
	from: Pose,
	to: Pose,
}

const fn shot(seconds: f32, day: f64, sun_east: f32, sunward: bool, ends: [Pose; 2]) -> Shot {
	Shot {
		seconds,
		day,
		sun_east,
		sunward,
		from: ends[0],
		to: ends[1],
	}
}

/// Every shot. (Days: 80 is the start of spring in the north, 172 of summer, 265 of autumn.)
#[rustfmt::skip]
const SHOTS: [Shot; 20] = [
	// The whole globe in three quarter light, drifting past Africa.
	shot(110.0, 190.0, -52.0, false, [
		pose((22.0, 12.0), 5.2, 0.0, 90.0, -8.0, 26.0),
		pose((-4.0, 22.0), 4.6, 0.2, 90.0, -2.0, 26.0),
	]),
	// Sunrise over the edge, seen through a long lens.
	shot(90.0, 84.0, 157.0, true, [
		pose((-150.0, 4.0), 2.3, 0.97, 0.0, 4.0, 19.0),
		pose((-136.0, 0.0), 2.25, 0.99, -3.0, -3.0, 21.0),
	]),
	// Hanging over the storms of the north Atlantic, looking along them to the edge.
	shot(120.0, 150.0, -38.0, false, [
		pose((-38.0, 34.0), 2.1, 0.62, 48.0, -10.0, 24.0),
		pose((-26.0, 38.0), 2.1, 0.66, 62.0, -4.0, 24.0),
	]),
	// In from deep space: a bright crescent grows until it fills the picture.
	shot(130.0, 300.0, 104.0, false, [
		pose((60.0, -14.0), 15.0, 0.0, 90.0, 14.0, 21.0),
		pose((84.0, 6.0), 3.0, 0.45, 80.0, 0.0, 25.0),
	]),
	// The Sahara and the Red Sea, straight down.
	shot(100.0, 200.0, 24.0, false, [
		pose((14.0, 20.0), 2.6, 0.1, 80.0, 12.0, 24.0),
		pose((40.0, 24.0), 2.5, 0.12, 80.0, 6.0, 24.0),
	]),
	// The sun's glint sliding over the Pacific.
	shot(110.0, 90.0, 22.0, true, [
		pose((-168.0, -8.0), 2.7, 0.42, 0.0, -9.0, 27.0),
		pose((-150.0, 2.0), 2.5, 0.46, 8.0, 0.0, 27.0),
	]),
	// Day turning into night across the Americas.
	shot(120.0, 100.0, -86.0, false, [
		pose((-84.0, 14.0), 3.4, 0.2, 100.0, -16.0, 25.0),
		pose((-74.0, -8.0), 3.2, 0.25, 100.0, -10.0, 25.0),
	]),
	// The blue edge of the day, very close through the longest lens.
	shot(80.0, 172.0, 62.0, false, [
		pose((100.0, 18.0), 3.8, 0.94, 40.0, 0.0, 6.5),
		pose((112.0, 22.0), 3.8, 0.95, 50.0, 5.0, 6.5),
	]),
	// Skimming low over the southern ocean towards the ice.
	shot(120.0, 350.0, 12.0, false, [
		pose((20.0, -38.0), 1.55, 0.82, 165.0, 6.0, 40.0),
		pose((52.0, -46.0), 1.5, 0.84, 180.0, -5.0, 40.0),
	]),
	// Sunset: the last light runs along the edge and goes out.
	shot(90.0, 265.0, -148.0, true, [
		pose((10.0, 8.0), 2.4, 0.98, 4.0, -7.0, 24.0),
		pose((24.0, 10.0), 2.4, 0.98, 0.0, 2.0, 24.0),
	]),
	// Australia, red in the middle of a dark sea.
	shot(100.0, 20.0, -20.0, false, [
		pose((150.0, -36.0), 2.9, 0.18, 300.0, 18.0, 22.0),
		pose((128.0, -26.0), 2.7, 0.12, 300.0, 6.0, 22.0),
	]),
	// Pulling away until the globe is small among the stars.
	shot(120.0, 60.0, 78.0, false, [
		pose((-60.0, 26.0), 2.4, 0.3, 270.0, -6.0, 30.0),
		pose((-96.0, 10.0), 12.0, 0.0, 270.0, -18.0, 24.0),
	]),
	// The Himalayas and the plains below them, leaning into the picture.
	shot(110.0, 110.0, -34.0, false, [
		pose((78.0, 16.0), 1.9, 0.48, 12.0, -12.0, 26.0),
		pose((92.0, 20.0), 1.85, 0.52, 350.0, -4.0, 26.0),
	]),
	// A half lit globe hanging nearly still to one side.
	shot(90.0, 172.0, 92.0, false, [
		pose((-20.0, 20.0), 7.5, 0.7, 250.0, 22.0, 17.0),
		pose((-16.0, 18.0), 7.4, 0.62, 250.0, 20.0, 17.0),
	]),
	// Over the pole in its long summer day.
	shot(110.0, 175.0, 60.0, false, [
		pose((-30.0, 62.0), 2.5, 0.25, 0.0, 0.0, 28.0),
		pose((20.0, 74.0), 2.4, 0.2, 0.0, 14.0, 28.0),
	]),
	// Into the sun: the Earth a black disc with a burning edge.
	shot(90.0, 40.0, 172.0, true, [
		pose((70.0, -4.0), 3.6, 0.78, 0.0, 9.0, 26.0),
		pose((95.0, 0.0), 3.3, 0.92, 0.0, 0.0, 26.0),
	]),
	// The Amazon's thunderclouds and the Andes in low light.
	shot(110.0, 270.0, -66.0, false, [
		pose((-52.0, -6.0), 2.0, 0.4, 250.0, 10.0, 26.0),
		pose((-66.0, -16.0), 1.95, 0.45, 235.0, 4.0, 26.0),
	]),
	// Europe under passing fronts.
	shot(100.0, 130.0, 30.0, false, [
		pose((-6.0, 36.0), 2.3, 0.3, 40.0, -14.0, 22.0),
		pose((16.0, 42.0), 2.2, 0.34, 40.0, -6.0, 22.0),
	]),
	// A thin crescent, still and far off.
	shot(80.0, 320.0, 138.0, false, [
		pose((140.0, 12.0), 8.5, 0.35, 270.0, -24.0, 15.0),
		pose((146.0, 10.0), 8.3, 0.3, 270.0, -20.0, 15.0),
	]),
	// Falling towards the Indian Ocean until the horizon opens out.
	shot(120.0, 10.0, 36.0, false, [
		pose((62.0, -4.0), 4.8, 0.05, 130.0, -10.0, 28.0),
		pose((78.0, -18.0), 1.6, 0.8, 130.0, 4.0, 38.0),
	]),
];

/// Which shot of `film` plays at `time` (seconds since it began), and how far into it that is.
fn playing(time: f32, film: u32) -> (usize, f32) {
	let stride = STRIDES[film as usize % STRIDES.len()];
	let first = film as usize / STRIDES.len() % SHOTS.len();
	let round: f32 = SHOTS.iter().map(|shot| shot.seconds).sum();
	let mut into = time.max(0.0) % round;
	let mut number = first;
	for _ in 1..SHOTS.len() {
		let seconds = SHOTS[number].seconds;
		if into < seconds {
			break;
		}
		into -= seconds;
		number = (number + stride) % SHOTS.len();
	}
	(number, into)
}

/// The number of the shot `film` shows at `time`.
pub fn showing(time: f32, film: u32) -> usize {
	playing(time, film).0
}

/// How dark the picture is at `time`, for the change of shot (0 to 1). The first shot opens in full
/// light.
pub fn darkness(time: f32, film: u32) -> f32 {
	let (number, into) = playing(time, film);
	let left = SHOTS[number].seconds - into;
	let starting = if time > into {
		smoothstep(FADE, 0.0, into)
	} else {
		0.0
	};
	starting.max(smoothstep(FADE, 0.0, left))
}

/// The moment the sky of `film` shows at `time` (seconds after 1 January 1970, UTC). It runs at its
/// real speed within a shot.
pub fn moment(time: f32, film: u32) -> f64 {
	let (number, into) = playing(time, film);
	SHOTS[number].starts() + f64::from(into)
}

/// Where the camera of `film` is at `time`, and which way it looks.
pub fn aim(time: f32, film: u32) -> Aim {
	let (number, into) = playing(time, film);
	let shot = SHOTS[number];
	shot.aim(into / shot.seconds, sun_direction(moment(time, film)))
}

impl Shot {
	/// The moment it starts: the time on its day when the sun stands where it asks.
	fn starts(self) -> f64 {
		let midday = YEAR + (self.day + 0.5) * DAY;
		let wanted = f64::from(self.from.longitude + self.sun_east);
		let there = f64::from(longitude_of(sun_direction(midday)).to_degrees());
		// The sun moves west over the ground, once round in a day.
		let west = (there - wanted + 180.0).rem_euclid(360.0) - 180.0;
		midday + west / 360.0 * DAY
	}

	/// Where the camera is `share` (0 to 1) of the way through, with the sun in direction `sun`.
	fn aim(self, share: f32, sun: Vector) -> Aim {
		let Pose {
			longitude,
			latitude,
			distance,
			tilt,
			bearing,
			roll,
			lens,
		} = self.from.towards(self.to, share);
		let over = on_globe(longitude, latitude);
		let (east, north) = compass(over);
		let north_turn = if self.sunward {
			dot(sun, east).atan2(dot(sun, north))
		} else {
			0.0
		};
		let (sin, cos) = (north_turn + bearing.to_radians()).sin_cos();
		let level = plus(scaled(east, sin), scaled(north, cos));
		// How far the globe's edge is from straight down.
		let edge = (1.0 / distance).asin();
		let (sin, cos) = (tilt * edge).sin_cos();
		let forward = normalised(plus(scaled(over, -cos), scaled(level, sin)));
		// Up is away from the ground when looking along it, and north when looking down.
		let upright = plus(scaled(over, tilt), scaled(north, 1.0 - tilt));
		let right = normalised(cross(forward, upright));
		let up = cross(right, forward);
		let (sin, cos) = roll.to_radians().sin_cos();
		Aim {
			at: scaled(over, distance),
			forward,
			up: normalised(plus(scaled(up, cos), scaled(right, sin))),
			zoom: 1.0 / (lens.to_radians() / 2.0).tan(),
		}
	}
}

impl Pose {
	/// `share` (0 to 1) of the way from this pose to another. The distance changes by an equal share
	/// of itself each second, or a swoop would seem to rush at its end.
	fn towards(self, to: Pose, share: f32) -> Pose {
		let mix = |a: f32, b: f32| a + (b - a) * share;
		Pose {
			longitude: mix(self.longitude, to.longitude),
			latitude: mix(self.latitude, to.latitude),
			distance: self.distance * (to.distance / self.distance).powf(share),
			tilt: mix(self.tilt, to.tilt),
			bearing: mix(self.bearing, to.bearing),
			roll: mix(self.roll, to.roll),
			lens: mix(self.lens, to.lens),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::earth_globe::{Camera, length, stretched_unit};
	use crate::earth_sky::sun_shows;

	#[test]
	fn every_film_shows_every_shot_once_before_repeating_one() {
		let round: f32 = SHOTS.iter().map(|shot| shot.seconds).sum();
		for film in 0..200 {
			let mut seen: Vec<usize> = Vec::new();
			let mut time = 0.0;
			while time < round - 1.0 {
				let (number, _) = playing(time + 0.5, film);
				seen.push(number);
				time += SHOTS[number].seconds;
			}
			assert_ne!(seen[0], seen[SHOTS.len() - 1]);
			seen.sort_unstable();
			assert!(seen.into_iter().eq(0..SHOTS.len()), "film {film}");
		}
	}

	#[test]
	fn a_shot_starts_with_the_sun_where_it_asks() {
		for shot in SHOTS {
			let sun = sun_direction(shot.starts());
			let wanted = shot.from.longitude + shot.sun_east;
			let off = longitude_of(sun).to_degrees() - wanted;
			let off = (off + 180.0).rem_euclid(360.0) - 180.0;
			// The sun's own yearly path makes the days a little uneven.
			assert!(off.abs() < 0.05, "off by {off}");
		}
	}

	#[test]
	fn the_camera_stays_square_and_moves_smoothly() {
		for shot in SHOTS {
			let sun = sun_direction(shot.starts());
			let mut last: Option<Aim> = None;
			for step in 0..=200 {
				let aim = shot.aim(step as f32 / 200.0, sun);
				assert!((length(aim.forward) - 1.0).abs() < 1e-4);
				assert!((length(aim.up) - 1.0).abs() < 1e-4);
				assert!(dot(aim.forward, aim.up).abs() < 1e-4);
				assert!(length(aim.at) > 1.3, "too close to the ground");
				if let Some(last) = last {
					let turned = length(plus(aim.forward, scaled(last.forward, -1.0)));
					assert!(turned < 0.03, "the camera jumped by {turned}");
				}
				last = Some(aim);
			}
		}
	}

	#[test]
	fn the_sun_comes_up_in_the_sunrise_and_goes_down_in_the_sunset() {
		let shows = |number: usize, share: f32| {
			let shot = SHOTS[number];
			let sun = sun_direction(shot.starts() + f64::from(share * shot.seconds));
			sun_shows(
				Camera::new(shot.aim(share, sun), 0.0, 0.0, 1600.0, 900.0),
				sun,
			)
		};
		assert_eq!((shows(1, 0.0), shows(1, 1.0)), (0.0, 1.0));
		assert_eq!((shows(9, 0.0), shows(9, 1.0)), (1.0, 0.0));
	}

	#[test]
	fn the_shots_have_day_and_night_in_them() {
		let heights = SHOTS.map(|shot| {
			let sun = sun_direction(shot.starts());
			dot(normalised(shot.aim(0.0, sun).at), stretched_unit(sun))
		});
		assert!(heights.iter().filter(|height| **height > 0.5).count() >= 6);
		assert!(heights.iter().filter(|height| **height < 0.0).count() >= 4);
	}

	#[test]
	fn the_picture_is_black_between_shots_and_opens_in_light() {
		let film = 4;
		let first = SHOTS[showing(0.0, film)].seconds;
		assert_eq!(darkness(0.0, film), 0.0);
		assert!(darkness(first - 0.01, film) > 0.99);
		assert!(darkness(first + 0.01, film) > 0.99);
		assert_eq!(darkness(first + FADE + 0.1, film), 0.0);
	}
}
