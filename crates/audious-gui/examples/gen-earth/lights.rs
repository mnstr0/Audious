//! Makes `src/earth_lights.rs` from NASA's Black Marble 2016.
//!
//! Black Marble 2016 is NASA's cloud-free picture of the Earth at night: the light that towns,
//! roads, harbours and gas flares shine up into the sky, as the Suomi NPP satellite's VIIRS
//! instrument saw it through 2016. This reads its greyscale world map, one pixel every 0.1
//! degrees, as published by NASA's Earth Observatory ("NASA Earth Observatory images by Joshua
//! Stevens, using Suomi NPP VIIRS data from Miguel Román, NASA's Goddard Space Flight Center").
//! Earth Observatory images are free to re-use, including commercially; NASA asks to be
//! credited.
//!
//! From the map it works out two things for the Earth visualizer:
//! - Towns: the brightest spots, at least `SPACING` degrees apart, each in its true place.
//! - Threads: thin lines joining neighbouring towns into a web, only where the map itself shows
//!   light the whole way from one to the other. Nothing is filled in across the dark. Where
//!   several towns are close together, two are joined when no third makes a better stop between
//!   them, and brighter ways count as shorter.
//!
//! `FILE`: `BlackMarble_2016_01deg_gray_geo.tif`.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::picture::{Grey, box_blurred, open_colors};
use crate::{hundredths, source, write_source};

const SOURCE: &str = "https://assets.science.nasa.gov/content/dam/science/esd/eo/images/\
	imagerecords/144000/144897/BlackMarble_2016_01deg_gray_geo.tif";
const OUTPUT: &str = "src/earth_lights.rs";
/// The map's pixels are this many degrees across, starting at 180 degrees west and 90 north.
const PIXEL: f64 = 0.1;
/// The dimmest pixel (0 to 255) that can be a town. Lower finds more villages, but every town
/// and thread has to be drawn on every frame.
const DIMMEST: u8 = 20;
/// The closest two towns can be (degrees).
const SPACING: f64 = 0.25;
/// The longest a thread can be (degrees).
const REACH: f64 = 1.0;
/// A pixel this bright counts as fully lit along a thread.
const LIT: f64 = 40.0;
/// A pixel below this counts as unlit, and no thread crosses it.
const DARK: u8 = 8;

/// The towns found so far, kept by the whole degree they are in, to find neighbours fast.
#[derive(Default)]
struct Towns {
	/// Each town's longitude and latitude.
	places: Vec<(f64, f64)>,
	/// The numbers of the towns in each square degree.
	cells: HashMap<(i32, i32), Vec<usize>>,
}

impl Towns {
	fn add(&mut self, lon: f64, lat: f64) {
		let cell = (lon.floor() as i32, lat.floor() as i32);
		self.cells.entry(cell).or_default().push(self.places.len());
		self.places.push((lon, lat));
	}

	/// Each town closer than `reach` degrees, as `(its number, how far it is)`.
	fn near(&self, (lon, lat): (f64, f64), reach: f64) -> Vec<(usize, f64)> {
		// Degrees of longitude get narrower towards the poles.
		let narrow = lat.to_radians().cos().max(0.1);
		let (down, across) = (reach.ceil() as i32, (reach / narrow).ceil() as i32);
		let (column, row) = (lon.floor() as i32, lat.floor() as i32);
		let mut found = Vec::new();
		for y in row - down..=row + down {
			for x in column - across..=column + across {
				for &town in self.cells.get(&(x, y)).into_iter().flatten() {
					let (other_lon, other_lat) = self.places[town];
					let distance = ((other_lon - lon) * narrow).hypot(other_lat - lat);
					if distance < reach {
						found.push((town, distance));
					}
				}
			}
		}
		found
	}
}

/// A way from one town to a neighbour.
struct Route {
	/// The neighbour's number.
	to: usize,
	/// How long the way counts as: a brighter way counts as shorter.
	length: f64,
	/// How lit it is, from 0 to 1.
	lit: f64,
}

/// A line of light between two towns.
struct Thread {
	from: usize,
	to: usize,
	/// How lit the way is, from 0 to 1.
	lit: f64,
}

/// Make the file. Returns a line saying what was written.
pub fn make(files: &[PathBuf]) -> Result<String, String> {
	let picture = open_colors(&source::load(files.first(), SOURCE)?)?;
	// The picture is grey, so its red, green and blue are the same.
	let map = Grey {
		width: picture.width() as usize,
		height: picture.height() as usize,
		pixels: picture.pixels().map(|pixel| pixel[0]).collect(),
	};
	if (map.width, map.height) != (3600, 1800) {
		return Err(format!(
			"expected a map of 3600 x 1800 pixels, not {} x {}",
			map.width, map.height
		));
	}
	let towns = find_towns(&map);
	let threads = find_threads(&towns, &map);

	// A town is as bright as the 3 by 3 pixels round it, so a big city outshines a lone lamp.
	let around = box_blurred(&map, 1.0, 1);
	let rows: Vec<String> = towns
		.places
		.iter()
		.map(|&(lon, lat)| {
			let light = f64::from(around.pixels[pixel_at(&map, lon, lat)]);
			let percent = (light * 100.0 / 255.0).round_ties_even();
			format!("[{}, {}, {percent}]", hundredths(lon), hundredths(lat))
		})
		.collect();
	let ends: Vec<String> = threads
		.iter()
		.map(|thread| format!("{}, {}, {}", thread.from, thread.to, hundredths(thread.lit)))
		.collect();
	let text = format!(
		"\
//! The Earth's lights at night, from NASA's Black Marble 2016 (NASA Earth Observatory
//! images by Joshua Stevens, using Suomi NPP VIIRS data from Miguel Román, NASA's
//! Goddard Space Flight Center), which NASA lets anyone re-use, crediting NASA.
//!
//! Generated by `examples/gen-earth/lights.rs`; don't edit by hand. The towns are the
//! map's brightest spots, at least {SPACING} degrees apart. A thread joins two
//! neighbouring towns only where the map shows light the whole way between them.

/// Every town, brightest spot first, as `[longitude, latitude, brightness]`: its place in
/// hundredths of a degree, and its brightness in hundredths of the map's brightest.
pub const TOWNS: &[[i16; 3]] = &[{}];

/// The threads of light joining neighbouring towns, three numbers each: the two towns
/// (their places in [`TOWNS`]), and how lit the way between them is, in hundredths.
pub const THREADS: &[u16] = &[{}];
",
		rows.join(", "),
		ends.join(", ")
	);
	write_source(OUTPUT, &text)?;
	Ok(format!(
		"wrote {OUTPUT}: {} towns, {} threads",
		rows.len(),
		threads.len()
	))
}

/// Where in the map's pixels a place is.
fn pixel_at(map: &Grey, lon: f64, lat: f64) -> usize {
	((90.0 - lat) / PIXEL) as usize * map.width + ((lon + 180.0) / PIXEL) as usize
}

/// The brightest pixels that aren't too close to a brighter one.
fn find_towns(map: &Grey) -> Towns {
	let mut bright: Vec<usize> = (0..map.pixels.len())
		.filter(|&place| map.pixels[place] >= DIMMEST)
		.collect();
	// Brightest first. Equally bright ones stay in the map's order.
	bright.sort_by_key(|&place| std::cmp::Reverse(map.pixels[place]));
	let mut towns = Towns::default();
	for place in bright {
		let lon = -180.0 + ((place % map.width) as f64 + 0.5) * PIXEL;
		let lat = 90.0 - ((place / map.width) as f64 + 0.5) * PIXEL;
		if towns.near((lon, lat), SPACING).is_empty() {
			towns.add(lon, lat);
		}
	}
	towns
}

/// How lit the way between two places is (0 to 1), or `None` if any of it is dark.
fn light_between(start: (f64, f64), end: (f64, f64), distance: f64, map: &Grey) -> Option<f64> {
	let steps = ((distance / PIXEL * 1.5).ceil() as usize).max(2);
	let mut lit = 0.0;
	for step in 1..steps {
		let share = step as f64 / steps as f64;
		let lon = start.0 + (end.0 - start.0) * share;
		let lat = start.1 + (end.1 - start.1) * share;
		let light = map.pixels[pixel_at(map, lon, lat)];
		if light < DARK {
			return None;
		}
		lit += (f64::from(light) / LIT).min(1.0);
	}
	Some(lit / (steps - 1) as f64)
}

/// The threads between the towns.
fn find_threads(towns: &Towns, map: &Grey) -> Vec<Thread> {
	let mut routes: Vec<Vec<Route>> = towns.places.iter().map(|_| Vec::new()).collect();
	for (from, &place) in towns.places.iter().enumerate() {
		for (to, distance) in towns.near(place, REACH) {
			if to <= from {
				continue;
			}
			if let Some(lit) = light_between(place, towns.places[to], distance, map) {
				let length = distance * (1.8 - lit);
				routes[from].push(Route { to, length, lit });
				routes[to].push(Route {
					to: from,
					length,
					lit,
				});
			}
		}
	}
	let mut threads = Vec::new();
	for (from, ways) in routes.iter().enumerate() {
		for way in ways.iter().filter(|way| way.to > from) {
			// A third town with a shorter way to both is a better stop between them.
			let better_stop = ways.iter().any(|first| {
				first.length < way.length
					&& routes[way.to]
						.iter()
						.any(|second| second.to == first.to && second.length < way.length)
			});
			if !better_stop {
				threads.push(Thread {
					from,
					to: way.to,
					lit: way.lit,
				});
			}
		}
	}
	threads
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A dark map of the world with a row of lights on it.
	fn map_with(lights: &[(usize, u8)]) -> Grey {
		let mut map = Grey::new(3600, 1800);
		for &(column, light) in lights {
			map.pixels[900 * 3600 + column] = light;
		}
		map
	}

	#[test]
	fn lit_ways_are_joined_and_dark_ones_are_not() {
		let lit: Vec<(usize, u8)> = (1000..=1005)
			.map(|column| (column, if column % 5 == 0 { 200 } else { 10 }))
			.collect();
		let map = map_with(&lit);
		let towns = find_towns(&map);
		assert_eq!(towns.places.len(), 2);
		assert_eq!(find_threads(&towns, &map).len(), 1);

		let map = map_with(&[(1000, 200), (1005, 200)]);
		let towns = find_towns(&map);
		assert_eq!(towns.places.len(), 2);
		assert!(find_threads(&towns, &map).is_empty());
	}

	#[test]
	fn a_dimmer_neighbour_is_not_a_town_of_its_own() {
		let map = map_with(&[(1000, 100), (1001, 200)]);
		let towns = find_towns(&map);
		assert_eq!(towns.places.len(), 1);
		assert!((towns.places[0].0 - -79.85).abs() < 1e-9);
	}
}
