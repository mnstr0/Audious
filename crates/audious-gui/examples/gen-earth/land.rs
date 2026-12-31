//! Makes `src/earth_land.rs` from Natural Earth's maps, NOAA's ETOPO 2022 and NASA's Blue Marble.
//!
//! Natural Earth (<https://www.naturalearthdata.com>) is in the public domain: free to use for
//! any purpose, with no credit required. This uses its simplified world land outlines (1:110m),
//! its ice sheets and glaciers (1:110m) and its map of where the sea is deeper than 200 metres
//! (1:10m, for the shallow seas), as GeoJSON.
//!
//! ETOPO 2022 (NOAA National Centers for Environmental Information, 2022: ETOPO 2022 15
//! Arc-Second Global Relief Model, <https://doi.org/10.25921/fd45-gt74>) gives the height of the
//! land and the depth of the sea. It may be used and redistributed for free. This asks NOAA's
//! ERDDAP server for every 20th of its points (one every twelfth of a degree), and traces where
//! the land rises above a few heights, and where the sea is deeper than a few depths.
//!
//! Blue Marble: Next Generation (NASA Earth Observatory, by Reto Stöckli, NASA's Goddard Space
//! Flight Center) is NASA's cloud-free picture of the Earth by day, here for August 2004. NASA's
//! images are free to re-use, including commercially; NASA asks to be credited. This works out
//! from its colors how dry the land looks, and traces the dry land in four steps, from dry
//! grassland to the palest dunes. No part of the picture itself is kept.
//!
//! It writes them all as Rust constants for the Earth visualizer: the land to draw, its ice,
//! deserts and heights, and the shallow and deep seas round it. (The snow and the ice's own
//! heights come from `ice.rs`, and the lights at night from `lights.rs`.)
//!
//! `FILE`s: `ne_110m_land.geojson`, `ne_110m_glaciated_areas.geojson`,
//! `ne_10m_bathymetry_K_200.geojson`, the Blue Marble JPEG, then the four bands of heights, from
//! south to north (see `BANDS` in `tracing.rs`).

use std::path::PathBuf;

use serde_json::Value;

use crate::picture::{Grey, fill_shape, gaussian_blurred, open_colors};
use crate::tracing::{
	Point, area, contours, edges_of, for_each_height, point_count, rust_list, straightened,
};
use crate::{dry_land, shallow_sea, source, write_source};

const LAND_SOURCE: &str = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/\
	master/geojson/ne_110m_land.geojson";
const ICE_SOURCE: &str = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/\
	master/geojson/ne_110m_glaciated_areas.geojson";
const DEEP_SOURCE: &str = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/\
	master/geojson/ne_10m_bathymetry_K_200.geojson";
const BLUE_MARBLE_SOURCE: &str = "https://assets.science.nasa.gov/content/dam/science/esd/eo/\
	images/bmng/bmng-base/august/world.200408.3x5400x2700.jpg";
const OUTPUT: &str = "src/earth_land.rs";
/// Ice outlines are thinned to a point at least this far (degrees) from the last, to match the
/// coarse land outlines and keep the drawing cheap.
const THIN_STEP: f64 = 0.5;
/// Straightened outlines are filled in again with points at most this far apart (degrees),
/// because the visualizer draws each edge as a straight line through space, not along the globe.
const LONGEST_EDGE: f64 = 2.0;
/// The heights, the depths and the dry land are traced on a grid with this many squares to a
/// degree. An outline crosses each square where the value between the squares' middles would be
/// just right (see `contours`), so it is smooth.
pub const FINE: usize = 6;
pub const FINE_COLUMNS: usize = 360 * FINE;
pub const FINE_ROWS: usize = 180 * FINE;
/// The heights the land is traced at (metres), for the relief: low hills and plateaus, high
/// plateaus and ranges, and the highest mountains, leaving out Antarctica (all ice) and land
/// under the ice outlines.
const HEIGHTS: [f64; 3] = [500.0, 1500.0, 3000.0];
/// The depths the sea is traced at (metres), from the deep ocean floor to the deepest basins and
/// trenches.
const DEPTHS: [f64; 4] = [3000.0, 4000.0, 4800.0, 5500.0];
/// One step of brightness in the picture a height is traced from is this many metres.
const METRES: f64 = 8.0;

/// How to trace the outlines of one kind of ground.
pub struct Tracing {
	/// How much the grid is blurred first (squares), to leave out specks.
	pub blur: f32,
	/// How far an outline may stray from a straight line (degrees).
	pub straighten: f64,
	/// The smallest outline kept (square degrees).
	pub smallest: f64,
}
const RELIEF: Tracing = Tracing {
	blur: 1.0,
	straighten: 0.12,
	smallest: 0.35,
};
const DEPTH: Tracing = Tracing {
	blur: 2.2,
	straighten: 0.2,
	smallest: 2.0,
};

/// A shape on the map, with the holes in it. No outline repeats its first point.
pub struct Polygon {
	pub outline: Vec<Point>,
	pub holes: Vec<Vec<Point>>,
}

/// Make the file. Returns a line saying what was written.
pub fn make(files: &[PathBuf]) -> Result<String, String> {
	let land = polygons(&source::load(files.first(), LAND_SOURCE)?)?;
	let ice: Vec<Vec<Point>> = polygons(&source::load(files.get(1), ICE_SOURCE)?)?
		.iter()
		.filter_map(|polygon| thinned(&polygon.outline))
		.collect();
	let deep = polygons(&source::load(files.get(2), DEEP_SOURCE)?)?;
	let shelf = shallow_sea::outlines(&deep);

	let blue_marble = open_colors(&source::load(files.get(3), BLUE_MARBLE_SOURCE)?)?;
	let coasts: Vec<&[Point]> = land.iter().map(|p| p.outline.as_slice()).collect();
	let dry = dry_land::layers(&blue_marble, &coasts)?;

	let average = average_heights(files.get(4..).unwrap_or_default())?;
	let open_land: Vec<f64> = average
		.iter()
		.zip(under_ice(&ice).pixels)
		.map(|(&height, iced)| if iced > 0 { 0.0 } else { height })
		.collect();
	let heights = HEIGHTS.map(|height| reaching(&open_land, height, &RELIEF));
	let below: Vec<f64> = average.iter().map(|height| -height).collect();
	let depths = DEPTHS.map(|depth| reaching(&below, depth, &DEPTH));

	let mut water = Vec::new();
	let mut outlines = Vec::new();
	for polygon in land {
		outlines.push(polygon.outline);
		water.extend(polygon.holes);
	}
	let points = |layers: &[Vec<Vec<Point>>]| -> Vec<usize> {
		layers.iter().map(|layer| point_count(layer)).collect()
	};
	let summary = format!(
		"wrote {OUTPUT}: {} land outlines ({} points), {} water ({} points), {} ice ({} points), \
		{} shallow sea ({} points); points in the dry land {:?}, the heights {:?} and the \
		depths {:?}",
		outlines.len(),
		point_count(&outlines),
		water.len(),
		point_count(&water),
		ice.len(),
		point_count(&ice),
		shelf.len(),
		point_count(&shelf),
		points(&dry),
		points(&heights),
		points(&depths),
	);

	let [dry_grassland, near_desert, sand, dunes] = dry;
	let [hills, highlands, high_mountains] = heights;
	let [deep_sea, deeper_sea, abyss, deepest_sea] = depths;
	let lists = [
		rust_list(
			"LAND",
			"/// The outline of every piece of land: continents and islands.",
			&outlines,
		),
		rust_list(
			"WATER",
			"/// Water inside the land outlines (such as the Caspian Sea), painted over the land.",
			&water,
		),
		rust_list(
			"ICE",
			"/// Ice sheets and glaciers, such as Greenland's and Antarctica's.",
			&ice,
		),
		rust_list(
			"DRY_GRASSLAND",
			"/// Dry land: grassland and scrub, and all drier land inside it. An outline inside\n\
			/// another cuts a hole, such as a greener valley.",
			&dry_grassland,
		),
		rust_list(
			"NEAR_DESERT",
			"/// Drier land with few plants, as for [`DRY_GRASSLAND`], such as Iran.",
			&near_desert,
		),
		rust_list(
			"SAND",
			"/// Bare desert, as for [`DRY_GRASSLAND`], such as the Sahara.",
			&sand,
		),
		rust_list(
			"DUNES",
			"/// The palest, barest sand, as for [`DRY_GRASSLAND`], such as the Sahara's sand seas.",
			&dunes,
		),
		rust_list(
			"HILLS",
			"/// Land higher than 500 metres (on average over a sixth of a degree), outside Antarctica\n\
			/// and the ice. An outline inside another cuts a hole, such as a valley.",
			&hills,
		),
		rust_list(
			"HIGHLANDS",
			"/// Land higher than 1,500 metres, as for [`HILLS`].",
			&highlands,
		),
		rust_list(
			"HIGH_MOUNTAINS",
			"/// Land higher than 3,000 metres, as for [`HILLS`], such as the Himalayas and the Andes.",
			&high_mountains,
		),
		rust_list(
			"SHELF",
			"/// The shallow seas (no deeper than 200 metres) with the land they surround, and the\n\
			/// deep holes in them. Drawn together as one shape, where an outline inside another\n\
			/// cuts a hole (and one inside that fills it again).",
			&shelf,
		),
		rust_list(
			"DEEP_SEA",
			"/// The deep ocean floor: sea deeper than 3,000 metres. An outline inside another cuts a\n\
			/// hole, such as a mid-ocean ridge or a shallower rise.",
			&deep_sea,
		),
		rust_list(
			"DEEPER_SEA",
			"/// Sea deeper than 4,000 metres, as for [`DEEP_SEA`].",
			&deeper_sea,
		),
		rust_list(
			"ABYSS",
			"/// Sea deeper than 4,800 metres, as for [`DEEP_SEA`].",
			&abyss,
		),
		rust_list(
			"DEEPEST_SEA",
			"/// The deepest basins and trenches: sea deeper than 5,500 metres, as for [`DEEP_SEA`].",
			&deepest_sea,
		),
	];
	write_source(OUTPUT, &format!("{HEADER}\n{}", lists.join("\n")))?;
	Ok(summary)
}

/// The top of the file.
const HEADER: &str = "\
//! The world's land, ice, dry land and shallow seas. The land, ice and shallow seas are
//! from Natural Earth's 1:110m land polygons and glaciated areas and 1:10m bathymetry
//! (<https://www.naturalearthdata.com>), which are in
//! the public domain; and the land's heights and the deep seas, from NOAA's
//! ETOPO 2022 (NOAA National Centers for Environmental Information, 2022: ETOPO 2022
//! 15 Arc-Second Global Relief Model, <https://doi.org/10.25921/fd45-gt74>), which may
//! be used and redistributed for free. The dry land is traced from the colors of NASA's
//! Blue Marble: Next Generation (NASA Earth Observatory, Reto Stöckli).
//!
//! Generated by `examples/gen-earth/land.rs`; don't edit by hand. Places are in whole
//! hundredths of a degree (east and north positive; 12345 is 123.45 degrees). Each
//! outline is a flat list of `longitude, latitude` pairs, going round the shape once
//! without repeating the first point.
";

/// Every polygon in a GeoJSON file.
fn polygons(geojson: &[u8]) -> Result<Vec<Polygon>, String> {
	let data: Value =
		serde_json::from_slice(geojson).map_err(|e| format!("not a GeoJSON file: {e}"))?;
	let features = data["features"].as_array().ok_or("not a GeoJSON map")?;
	let mut found = Vec::new();
	for feature in features {
		let shape = &feature["geometry"];
		match shape["type"].as_str() {
			Some("Polygon") => found.push(polygon(&shape["coordinates"])),
			Some("MultiPolygon") => {
				let several = shape["coordinates"].as_array().into_iter().flatten();
				found.extend(several.map(polygon));
			}
			_ => {}
		}
	}
	found
		.into_iter()
		.collect::<Option<Vec<Polygon>>>()
		.ok_or_else(|| "a shape in the GeoJSON file can't be read".to_string())
}

/// One polygon from its GeoJSON coordinates: its outline, then its holes.
fn polygon(coordinates: &Value) -> Option<Polygon> {
	let rings: Option<Vec<Vec<Point>>> = coordinates.as_array()?.iter().map(ring).collect();
	let mut rings = rings?.into_iter();
	Some(Polygon {
		outline: rings.next()?,
		holes: rings.collect(),
	})
}

/// One closed outline from its GeoJSON coordinates, without the repeated last point.
fn ring(coordinates: &Value) -> Option<Vec<Point>> {
	let place = |place: &Value| Some((place[0].as_f64()?, place[1].as_f64()?));
	let mut points: Vec<Point> = coordinates
		.as_array()?
		.iter()
		.map(place)
		.collect::<Option<_>>()?;
	if points.len() > 1 && points.first() == points.last() {
		points.pop();
	}
	(!points.is_empty()).then_some(points)
}

/// `ring` with points closer than `THIN_STEP` degrees to the last kept one left out, or `None` if
/// too little is left to make a shape.
fn thinned(ring: &[Point]) -> Option<Vec<Point>> {
	let mut kept: Vec<Point> = Vec::new();
	for &(lon, lat) in ring {
		let far_enough = kept
			.last()
			.is_none_or(|last| (lon - last.0).hypot(lat - last.1) >= THIN_STEP);
		if far_enough {
			kept.push((lon, lat));
		}
	}
	(kept.len() >= 3).then_some(kept)
}

/// The fine grid blurred, right round the world: each end of the map is blurred with a strip of
/// the other end beside it, so outlines meet where the two ends do.
pub fn blurred(grid: &Grey, squares: f32) -> Grey {
	let strip = (4.0 * squares).ceil() as usize;
	let mut wide = Grey::new(grid.width + 2 * strip, grid.height);
	for (new, old) in wide
		.pixels
		.chunks_exact_mut(grid.width + 2 * strip)
		.zip(grid.pixels.chunks_exact(grid.width))
	{
		new[..strip].copy_from_slice(&old[grid.width - strip..]);
		new[strip..strip + grid.width].copy_from_slice(old);
		new[strip + grid.width..].copy_from_slice(&old[..strip]);
	}
	let wide = gaussian_blurred(&wide, squares);
	let mut result = Grey::new(grid.width, grid.height);
	for (new, old) in result
		.pixels
		.chunks_exact_mut(grid.width)
		.zip(wide.pixels.chunks_exact(wide.width))
	{
		new.copy_from_slice(&old[strip..strip + grid.width]);
	}
	result
}

/// The outlines round everything in the fine `grid` (already blurred) that reaches `level`, with
/// the inside on the left.
pub fn outlines(grid: &Grey, level: u8, tracing: &Tracing) -> Vec<Vec<Point>> {
	let mut found = Vec::new();
	for mut ring in contours(&grid.pixels, FINE, level) {
		if area(&ring) < tracing.smallest {
			continue;
		}
		let middle = ring.iter().map(|(_, lat)| lat).sum::<f64>() / ring.len() as f64;
		let squeeze = middle.to_radians().cos().max(0.2);
		ring.reverse();
		let points = filled_in(&straightened(&ring, tracing.straighten, squeeze));
		if points.len() >= 3 {
			found.push(points);
		}
	}
	found
}

/// `points` (a closed outline) with points added along any edge longer than `LONGEST_EDGE`
/// degrees. Along the map's edge at longitude 180 they are at whole multiples of it, so the
/// shapes on both sides have the same points there and meet exactly.
pub fn filled_in(points: &[Point]) -> Vec<Point> {
	let mut filled = Vec::new();
	for ((x1, y1), (x2, y2)) in edges_of(points) {
		filled.push((x1, y1));
		if x1 == x2 && x1.abs() == 180.0 {
			let (low, high) = (y1.min(y2), y1.max(y2));
			let first = (low / LONGEST_EDGE).floor() as i32 + 1;
			let end = (high / LONGEST_EDGE).ceil() as i32;
			let mut between: Vec<Point> = (first..end)
				.map(|step| (x1, f64::from(step) * LONGEST_EDGE))
				.collect();
			if y1 >= y2 {
				between.reverse();
			}
			filled.extend(between);
			continue;
		}
		let steps = ((x2 - x1).hypot(y2 - y1) / LONGEST_EDGE).ceil() as u32;
		for step in 1..steps {
			let share = f64::from(step) / f64::from(steps);
			filled.push((x1 + (x2 - x1) * share, y1 + (y2 - y1) * share));
		}
	}
	filled
}

/// ETOPO's average height (metres, the sea's depth below zero) in each square of the fine grid.
fn average_heights(files: &[PathBuf]) -> Result<Vec<f64>, String> {
	let mut totals = vec![0.0; FINE_COLUMNS * FINE_ROWS];
	let mut counts = vec![0_u32; FINE_COLUMNS * FINE_ROWS];
	for_each_height(files, |lat, lon, height| {
		let row = ((90.0 - lat) * FINE as f64) as usize;
		let square = row * FINE_COLUMNS + ((lon + 180.0) * FINE as f64) as usize;
		totals[square] += height;
		counts[square] += 1;
	})?;
	if counts.contains(&0) {
		return Err("the heights don't cover the whole world".to_string());
	}
	Ok(totals
		.iter()
		.zip(counts)
		.map(|(total, count)| total / f64::from(count))
		.collect())
}

/// The fine grid in white under the `ice` outlines and south of latitude -60 (all ice), and black
/// elsewhere.
fn under_ice(ice: &[Vec<Point>]) -> Grey {
	let mut picture = Grey::new(FINE_COLUMNS, FINE_ROWS);
	let scale = FINE as f64;
	for ring in ice {
		let corners: Vec<(f64, f64)> = ring
			.iter()
			.map(|(lon, lat)| ((lon + 180.0) * scale - 0.5, (90.0 - lat) * scale - 0.5))
			.collect();
		fill_shape(&mut picture, &corners);
	}
	picture.pixels[150 * FINE * FINE_COLUMNS..].fill(255);
	picture
}

/// The outlines round everywhere that `heights` (metres, a number for each square of the fine
/// grid) reach `level`.
fn reaching(heights: &[f64], level: f64, tracing: &Tracing) -> Vec<Vec<Point>> {
	// A byte for each square, exact round this level: 128 is just on it.
	let grid = Grey {
		width: FINE_COLUMNS,
		height: FINE_ROWS,
		pixels: heights
			.iter()
			.map(|height| (128.0 + (height - level) / METRES).round_ties_even() as u8)
			.collect(),
	};
	outlines(&blurred(&grid, tracing.blur), 128, tracing)
}
