//! The weather in the Earth and New Earth visualizers: a map of the clouds round the whole globe.
//!
//! The clouds the PS3 wraps round its Earth are a satellite's: storms wound into spirals with long
//! fronts trailing behind them, sheets of fine dapples over the cooler seas, and clumps of
//! thunderclouds along the equator. This map is made up from random numbers to look like that. No
//! picture is copied, and every weather is different.
//!
//! How the clouds at one place are worked out (see [`Winds::clouds`]):
//! 1. Each [`Storm`] near it winds the air round its middle, and lays its front there.
//! 2. Random patterns are read at the place the wound-up air came from, which draws them out into
//!    curls.
//! 3. Dapples and thin high streaks are added in the gaps.

use std::f32::consts::TAU;
use std::thread;

use crate::earth_globe::{Vector, dot, plus, scaled};
use crate::earth_maps::{Ground, cloudy_noise, on_globe, quick_angle};
use crate::earth_shots::compass;
use crate::lines::unit;
use crate::valleys::smoothstep;

/// How many squares the map is across and down: about a twelfth of a degree each.
const COLUMNS: usize = 4096;
const ROWS: usize = COLUMNS / 2;
/// How many maps are kept, each half as wide and high as the last, for looking from further away.
const MAPS: usize = 7;
/// How many storms there are in each half of the globe.
const STORMS: usize = 9;
/// How far from the equator storms lie, and how far they reach (degrees).
const STORM_LATITUDES: (f32, f32) = (33.0, 64.0);
const STORM_REACH: (f32, f32) = (7.0, 14.0);
/// How many times its own reach away a storm still moves the air.
const STORM_ENDS: f32 = 3.4;
/// How far a storm winds the air round at its middle (radians).
const WINDING: f32 = 3.4;
/// How tightly a front curls in towards the middle of its storm.
const FRONT_CURL: f32 = 1.7;

/// A storm: clouds wound round a middle, with a front trailing behind it.
#[derive(Debug, Clone, Copy)]
struct Storm {
	/// Its middle, and which way is east and north there (one unit long each).
	middle: Vector,
	east: Vector,
	north: Vector,
	/// How far it reaches (radians).
	reach: f32,
	/// Which way round it turns: 1 anticlockwise, as storms do north of the equator, or -1.
	turn: f32,
	/// Where round the storm its front starts (radians).
	front: f32,
	/// How thick its front is (0 to 1).
	strength: f32,
}

/// What the storms do to the air at one place.
struct Wound {
	/// Where the air came from.
	from: Vector,
	/// How much of a storm's front lies here (0 to 1).
	front: f32,
	/// How clear the air behind a front is swept (0 to 1).
	swept: f32,
}

impl Storm {
	/// Storm `number` of a `weather`, north of the equator if `north`.
	fn new(weather: u32, number: usize, north: bool) -> Self {
		let seed = weather ^ (number as u32 * 16 + u32::from(north) * 8).wrapping_mul(0x9E37_79B9);
		let random = |k: u32, (from, to): (f32, f32)| from + (to - from) * unit(seed ^ k);
		// Spread round the globe, each somewhere in its own share of it.
		let longitude = 360.0 * (number as f32 + random(1, (0.1, 0.9))) / STORMS as f32 - 180.0;
		let latitude = random(2, STORM_LATITUDES);
		let turn = if north { 1.0 } else { -1.0 };
		let middle = on_globe(longitude, turn * latitude);
		let (east, up) = compass(middle);
		Storm {
			middle,
			east,
			north: up,
			reach: random(3, STORM_REACH).to_radians(),
			turn,
			// Fronts trail towards the equator.
			front: turn * random(4, (-1.9, -0.7)),
			strength: random(5, (0.65, 1.0)),
		}
	}

	/// Wind the air at `p` round this storm, adding to what other storms did.
	fn wind(&self, p: Vector, wound: &mut Wound) {
		let (x, y) = (dot(p, self.east), dot(p, self.north));
		let far = x.hypot(y) / self.reach;
		if far > STORM_ENDS || dot(p, self.middle) < 0.0 {
			return;
		}
		let fades = smoothstep(STORM_ENDS, 1.0, far);
		let angle = self.turn * WINDING * (-1.2 * far).exp() * fades;
		let (sin, cos) = angle.sin_cos();
		let moved = (x * cos + y * sin, y * cos - x * sin);
		wound.from = plus(
			wound.from,
			plus(
				scaled(self.east, moved.0 - x),
				scaled(self.north, moved.1 - y),
			),
		);
		let around = y.atan2(x) + self.turn * FRONT_CURL * (far + 0.06).ln() - self.front;
		let along = around.cos();
		let ends = smoothstep(STORM_ENDS, 1.6, far) * smoothstep(0.02, 0.2, far);
		// Wide near the storm, and narrower the further it trails.
		let edge = 0.62 + 0.08 * far;
		let front = smoothstep(edge, edge + 0.3, along) * ends;
		let heart = 0.8 * smoothstep(0.5, 0.1, far);
		wound.front = wound.front.max(self.strength * front.max(heart));
		wound.swept = wound
			.swept
			.max(smoothstep(0.1, -0.6, along) * smoothstep(2.0, 0.9, far));
	}
}

/// Everything that decides a weather's clouds.
struct Winds {
	weather: u32,
	/// Where the sea is.
	ground: &'static Ground,
	storms: Vec<Storm>,
}

impl Winds {
	fn new(weather: u32) -> Self {
		let half = |north: bool| (0..STORMS).map(move |k| Storm::new(weather, k, north));
		Winds {
			weather,
			ground: Ground::shared(),
			storms: half(true).chain(half(false)).collect(),
		}
	}

	/// How thick the clouds are at `p` on the globe (0 to 1).
	fn clouds(&self, p: Vector) -> f32 {
		let noise = |p: Vector, scale: f32, seed: u32, octaves: u32| {
			cloudy_noise(p, scale, seed ^ self.weather, octaves)
		};
		let push = |p: Vector, scale: f32, seed: u32| -> Vector {
			let along = |k: u32| noise(p, scale, seed + k, 3) - 0.5;
			(along(0), along(1), along(2))
		};
		// Fronts and storms wander, so that none is a perfect curve.
		let wandered = plus(p, scaled(push(p, 5.0, 101), 0.13));
		let mut wound = Wound {
			from: p,
			front: 0.0,
			swept: 0.0,
		};
		for storm in &self.storms {
			storm.wind(wandered, &mut wound);
		}
		let from = plus(wound.from, scaled(push(wound.from, 3.0, 111), 0.34));
		let from = plus(from, scaled(push(from, 11.0, 121), 0.07));
		// Winds blow mostly from east to west and back, and draw clouds out that way.
		let blown = (from.0, 2.2 * from.1, from.2);

		let latitude = p.1.clamp(-1.0, 1.0).asin().to_degrees();
		let belt = |middle: f32, wide: f32| (-((latitude.abs() - middle) / wide).powi(2)).exp();
		let belts = 0.11 * (-((latitude - 6.0) / 7.0).powi(2)).exp() + 0.09 * belt(54.0, 15.0)
			- 0.08 * belt(23.0, 10.0);
		let gathered = smoothstep(0.47, 0.70, noise(blown, 2.9, 131, 3) + belts);
		let torn = noise(blown, 12.0, 141, 7);
		let specks = noise(p, 70.0, 151, 3);

		// The masses of cloud, torn at their edges, and thinned where a storm swept the air clear.
		let cover = (0.75 * gathered * (1.0 - 0.8 * wound.swept)).max(wound.front);
		let fibre = 0.72 * torn + 0.28 * specks;
		let ragged = smoothstep(0.62 - 0.30 * cover, 0.92 - 0.30 * cover, fibre + 0.12);
		// Uneven all the way through, or thick cloud would look like paint.
		let grain = smoothstep(0.30, 0.66, 0.6 * noise(blown, 24.0, 161, 6) + 0.4 * specks);
		let deep = 0.28 + 0.72 * grain;
		let masses = ragged * smoothstep(0.02, 0.5, cover) * (deep + 0.25 * wound.front).min(1.0);

		// Sheets of small dapples, over the seas of the dry belts mostly, and hardly ever over land.
		let sheet = smoothstep(
			0.53,
			0.70,
			noise(from, 3.4, 171, 5) + 0.10 * belt(26.0, 14.0),
		);
		// Read half way to where the wind took it, so they are drawn out only a little.
		let half_blown = plus(scaled(p, 0.7), scaled(from, 0.3));
		let sea = 0.15 + 0.85 * self.ground.sea(p);
		let dapples = 0.34 * sea * sheet * smoothstep(0.30, 0.78, noise(half_blown, 190.0, 181, 2));

		// Thin, high streaks.
		let drawn = (from.0, 5.0 * from.1, from.2);
		let streaks = 0.30 * smoothstep(0.50, 0.80, noise(drawn, 6.0, 191, 7));

		let thin = dapples.max(streaks) * (1.0 - 0.7 * wound.swept);
		(masses + thin * (1.0 - masses)).clamp(0.0, 1.0)
	}
}

/// A map of the clouds.
pub struct Weather {
	/// How thick the clouds are (0 to 255), then the same with squares twice as wide, and so on.
	maps: Vec<Vec<u8>>,
}

impl Weather {
	/// The clouds of `weather`; each number gives a different sky. It takes a noticeable moment,
	/// so call it away from the window's own thread.
	pub fn new(weather: u32) -> Self {
		let winds = Winds::new(weather);
		let mut map = vec![0; COLUMNS * ROWS];
		// Half the processor's cores at most, which leaves room for the music and the window.
		let threads = thread::available_parallelism().map_or(1, |cores| (cores.get() / 2).max(1));
		let rows = ROWS.div_ceil(threads);
		// Threads in a scope all end before it does, so they may borrow `winds` and the map.
		thread::scope(|scope| {
			for (part, squares) in map.chunks_mut(rows * COLUMNS).enumerate() {
				let winds = &winds;
				scope.spawn(move || {
					for (k, square) in squares.iter_mut().enumerate() {
						let (row, column) = (part * rows + k / COLUMNS, k % COLUMNS);
						let per_degree = COLUMNS as f32 / 360.0;
						let longitude = (column as f32 + 0.5) / per_degree - 180.0;
						let latitude = 90.0 - (row as f32 + 0.5) / per_degree;
						*square = (winds.clouds(on_globe(longitude, latitude)) * 255.0) as u8;
					}
				});
			}
		});
		Self::from_map(map)
	}

	/// The clouds on `map`, with the smaller versions of it worked out.
	fn from_map(map: Vec<u8>) -> Self {
		let mut maps = vec![map];
		for level in 1..MAPS {
			let next = halved(&maps[level - 1], COLUMNS >> (level - 1));
			maps.push(next);
		}
		Weather { maps }
	}

	/// How thick the clouds are in direction `p` from the Earth's middle (0 to 1), on average over
	/// a patch `across` wide (an angle, radians). Looking at single spots instead would catch or
	/// miss thin wisps by chance, and they would flicker as they move.
	pub fn clouds(&self, p: Vector, across: f32) -> f32 {
		let level = (across * COLUMNS as f32 / TAU)
			.max(1.0)
			.log2()
			.min((MAPS - 1) as f32);
		let (finer, share) = (level as usize, level.fract());
		let near = self.on_map(finer, p);
		if share < 0.02 {
			return near;
		}
		near + (self.on_map(finer + 1, p) - near) * share
	}

	/// The same, much quicker but less smooth: good enough for a shadow's soft edge.
	pub fn clouds_roughly(&self, p: Vector, across: f32) -> f32 {
		let level = (across * COLUMNS as f32 / TAU).max(1.0).log2().round() as usize;
		let level = level.min(MAPS - 1);
		let (columns, rows) = (COLUMNS >> level, ROWS >> level);
		let (x, y) = place_on_map(p, columns);
		let (left, top) = (x.floor(), y.floor());
		let (across, down) = (x - left, y - top);
		let column = (left as i32).rem_euclid(columns as i32) as usize;
		let next = (column + 1) % columns;
		let row = |k: i32| (top as i32 + k).clamp(0, rows as i32 - 1) as usize * columns;
		let map = &self.maps[level];
		let along = |row: usize| {
			let (a, b) = (f32::from(map[row + column]), f32::from(map[row + next]));
			a + (b - a) * across
		};
		let (above, below) = (along(row(0)), along(row(1)));
		(above + (below - above) * down) / 255.0
	}

	/// The same on the map halved `level` times: a soft mix of the nine squares round `p`.
	fn on_map(&self, level: usize, p: Vector) -> f32 {
		let (columns, rows) = (COLUMNS >> level, ROWS >> level);
		let (x, y) = place_on_map(p, columns);
		let (column, row) = (x.round(), y.round());
		// How much the square before, the nearest and the next count, together always 1.
		let shares = |off: f32| {
			[
				0.5 * (0.5 - off).powi(2),
				0.75 - off * off,
				0.5 * (0.5 + off).powi(2),
			]
		};
		let (across, down) = (shares(x - column), shares(y - row));
		// Past either edge of the map, longitude carries on from the other.
		let beside = [-1, 0, 1].map(|k| (column as i32 + k).rem_euclid(columns as i32) as usize);
		let mut sum = 0.0;
		for (k, down) in down.into_iter().enumerate() {
			let row = (row as i32 + k as i32 - 1).clamp(0, rows as i32 - 1) as usize;
			for (column, across) in beside.into_iter().zip(across) {
				sum += down * across * f32::from(self.maps[level][row * columns + column]);
			}
		}
		sum / 255.0
	}
}

/// How far across and down direction `p` is on a map `columns` squares wide, counted in its squares
/// from the middle of the first.
fn place_on_map(p: Vector, columns: usize) -> (f32, f32) {
	let per_degree = columns as f32 / 360.0;
	let longitude = quick_angle(p.0, p.2);
	let latitude = quick_angle(p.1, p.0.hypot(p.2));
	(
		(longitude + 180.0) * per_degree - 0.5,
		(90.0 - latitude) * per_degree - 0.5,
	)
}

/// `map`, `columns` squares wide, with squares twice as wide and high: each the average of the four
/// it covers.
fn halved(map: &[u8], columns: usize) -> Vec<u8> {
	(0..map.len() / 4)
		.map(|square| {
			let (row, column) = (square / (columns / 2), square % (columns / 2));
			let first = 2 * row * columns + 2 * column;
			let four = [first, first + 1, first + columns, first + columns + 1];
			let sum: u32 = four.map(|square| u32::from(map[square])).iter().sum();
			((sum + 2) / 4) as u8
		})
		.collect()
}

#[cfg(test)]
mod tests {
	use std::sync::OnceLock;

	use super::*;

	/// The weather for tests, worked out once, as it takes a moment.
	fn weather() -> &'static Weather {
		static WEATHER: OnceLock<Weather> = OnceLock::new();
		WEATHER.get_or_init(|| Weather::new(5))
	}

	#[test]
	fn the_sky_is_partly_cloudy() {
		let map = &weather().maps[MAPS - 1];
		let rows = map.len() / (COLUMNS >> (MAPS - 1));
		let columns = map.len() / rows;
		let (mut cloudy, mut area) = (0.0, 0.0);
		for (k, cloud) in map.iter().enumerate() {
			// Squares near the poles cover less of the globe.
			let row = (k / columns) as f32 + 0.5;
			let share = (std::f32::consts::PI * row / rows as f32).sin();
			cloudy += share * f32::from(*cloud) / 255.0;
			area += share;
		}
		let cover = cloudy / area;
		assert!(
			(0.12..0.5).contains(&cover),
			"{cover} of the globe is covered"
		);
	}

	#[test]
	fn clouds_carry_on_past_the_edges_of_the_map() {
		// The map's left and right edges meet at longitude 180.
		for latitude in [-60.0, -20.0, 5.0, 40.0] {
			let either = [179.999, -179.999]
				.map(|longitude| weather().clouds(on_globe(longitude, latitude), 0.0));
			assert!((either[0] - either[1]).abs() < 0.02);
		}
	}

	#[test]
	fn cloud_thickness_stays_between_none_and_all() {
		for k in 0..5000 {
			let (longitude, latitude) = (unit(k) * 360.0 - 180.0, unit(k + 9000) * 180.0 - 90.0);
			let across = unit(k + 20_000) * 0.3;
			let cloud = weather().clouds(on_globe(longitude, latitude), across);
			assert!((0.0..=1.0001).contains(&cloud));
		}
	}

	#[test]
	fn storms_turn_opposite_ways_either_side_of_the_equator() {
		for k in 0..STORMS {
			let (north, south) = (Storm::new(5, k, true), Storm::new(5, k, false));
			assert!(north.middle.1 > 0.0 && south.middle.1 < 0.0);
			assert_eq!(north.turn, -south.turn);
		}
	}

	#[test]
	fn a_storm_leaves_the_air_far_away_alone() {
		let storm = Storm::new(5, 0, true);
		let far = scaled(storm.middle, -1.0);
		let mut wound = Wound {
			from: far,
			front: 0.0,
			swept: 0.0,
		};
		storm.wind(far, &mut wound);
		assert_eq!((wound.from, wound.front, wound.swept), (far, 0.0, 0.0));
	}

	#[test]
	fn cloud_edges_are_feathered_without_sharp_bends() {
		// Clear sky west of longitude 0, solid cloud east of it.
		let mut map = vec![0; COLUMNS * ROWS];
		for row in map.chunks_mut(COLUMNS) {
			row[COLUMNS / 2..].fill(255);
		}
		let weather = Weather::from_map(map);
		let square = 360.0 / COLUMNS as f32;
		// Looked at ten times in every square, from two squares before the edge to two after.
		let covers: Vec<f32> = (-20..=20)
			.map(|k| weather.clouds(on_globe(k as f32 / 10.0 * square, 10.0), 0.0))
			.collect();
		assert!(covers[0] < 0.01 && covers[40] > 0.99, "{covers:?}");
		let steps: Vec<f32> = covers.windows(2).map(|pair| pair[1] - pair[0]).collect();
		for pair in steps.windows(2) {
			// Mixing only the nearest squares, the slope would jump by 0.1 at once.
			assert!((pair[1] - pair[0]).abs() < 0.03, "{steps:?}");
		}
	}

	/// The clouds of `weather`, looked at every few degrees.
	fn sky(weather: u32) -> Vec<f32> {
		let winds = Winds::new(weather);
		let mut sky = Vec::new();
		for latitude in (-75..=75).step_by(3) {
			for longitude in (-180..180).step_by(3) {
				sky.push(winds.clouds(on_globe(longitude as f32, latitude as f32)));
			}
		}
		sky
	}

	#[test]
	fn every_weather_has_its_own_clouds_but_about_as_many() {
		let skies: Vec<Vec<f32>> = (0..12).map(|k| sky((unit(k) * 4e9) as u32)).collect();
		let average = |sky: &[f32]| sky.iter().sum::<f32>() / sky.len() as f32;
		for (k, sky) in skies.iter().enumerate() {
			let cover = average(sky);
			assert!((0.12..0.5).contains(&cover), "{cover}");
			// No two skies have clouds in the same places.
			for other in &skies[..k] {
				let apart: Vec<f32> = sky.iter().zip(other).map(|(a, b)| (a - b).abs()).collect();
				assert!(average(&apart) > 0.5 * cover, "{}", average(&apart));
			}
		}
	}

	#[test]
	fn clouds_gather_in_the_wet_belts_with_gaps_between() {
		// The mean cover, and the share that is nearly clear, round the globe at one latitude
		// either side of the equator, over several skies.
		let skies = [0, 1, 2, 3].map(Winds::new);
		let round = |latitude: f32| {
			let mut covers = Vec::new();
			for winds in &skies {
				for longitude in -180..180 {
					for latitude in [latitude, -latitude] {
						covers.push(winds.clouds(on_globe(longitude as f32, latitude)));
					}
				}
			}
			let clear = covers.iter().filter(|cover| **cover < 0.02).count();
			let count = covers.len() as f32;
			(covers.iter().sum::<f32>() / count, clear as f32 / count)
		};
		let (stormy, dry) = (round(55.0), round(24.0));
		assert!(stormy.0 > dry.0, "{stormy:?} {dry:?}");
		// Thin dapples and streaks lie over much of the dry belts.
		assert!(stormy.1 > 0.2 && dry.1 > 0.2, "{stormy:?} {dry:?}");
	}
}
