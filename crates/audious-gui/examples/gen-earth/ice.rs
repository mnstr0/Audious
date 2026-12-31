//! Makes the Earth visualizer's snow and the heights of its ice sheets from NOAA's ETOPO 2022.
//!
//! ETOPO 2022 (NOAA National Centers for Environmental Information, 2022: ETOPO 2022 15
//! Arc-Second Global Relief Model, <https://doi.org/10.25921/fd45-gt74>) gives the height of the
//! ground, or of the ice on top of it. It may be used and redistributed for free. This asks
//! NOAA's ERDDAP server for every 20th of its points (one every twelfth of a degree).
//!
//! It writes two files:
//! - `src/earth_snow.rs`: the outlines of the snow on the mountains, in the format of
//!   `earth_land.rs`: all of it, and the parts where it lies thick;
//! - `assets/earth/ice-heights.png`: a map with a square every quarter degree, from the north
//!   pole down and from longitude -180 eastwards, like the maps in `earth_maps.rs`. Red and green
//!   together (256 * red + green) are the square's average height (metres), but only on the ice
//!   sheets and just round them; elsewhere 0, which keeps the file small.
//!
//! The outlines of the ice sheets come from `src/earth_land.rs`, so make `land` first.
//!
//! `FILE`s: the four bands of heights, from south to north (see `BANDS` in `tracing.rs`).

use std::path::PathBuf;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{Rgb, RgbImage};

use crate::picture::{Grey, fill_shape, gaussian_blurred, widened};
use crate::tracing::{
	Point, area, contours, for_each_height, point_count, rust_list, straightened,
};
use crate::{crate_file, write_source};

const LAND: &str = "src/earth_land.rs";
const HEIGHTS: &str = "assets/earth/ice-heights.png";
const SNOW: &str = "src/earth_snow.rs";
/// Squares to a degree in the map of the heights.
const PER_DEGREE: usize = 4;
const COLUMNS: usize = 360 * PER_DEGREE;
const ROWS: usize = 180 * PER_DEGREE;
/// The snow is traced on a finer grid: a square for each point.
const FINE: usize = 12;
const FINE_COLUMNS: usize = 360 * FINE;
const FINE_ROWS: usize = 180 * FINE;
/// Where snow lies all year: above this height (metres) at each latitude (south is negative). It
/// is highest not at the equator but in the dry belts beside the tropics, where little snow
/// falls, so the high but dry plateau of Tibet is mostly bare. Further from the equator, the
/// south is snowier than the north. These are round numbers of our own.
const SNOWLINE: [(f64, f64); 15] = [
	(-70.0, 600.0),
	(-50.0, 1100.0),
	(-40.0, 2300.0),
	(-33.0, 4000.0),
	(-26.0, 5500.0),
	(-18.0, 5100.0),
	(-8.0, 4600.0),
	(0.0, 4600.0),
	(12.0, 5000.0),
	(22.0, 5700.0),
	(33.0, 5600.0),
	(42.0, 3700.0),
	(47.0, 2450.0),
	(60.0, 1600.0),
	(70.0, 900.0),
];
/// Snow starts this far (metres) below the snowline.
const PATCHY_BELOW: f64 = 500.0;
/// Snow covers everything this far (metres) above the snowline.
const PATCHY_ABOVE: f64 = 600.0;
/// How much the snow cover (0 to 255) is blurred before it is traced (squares).
const SNOW_BLUR: f32 = 1.5;
/// One layer of snow.
struct Layer {
	name: &'static str,
	doc: &'static str,
	/// It is traced where the cover reaches this.
	cover: u8,
	/// Patches smaller than this (square degrees) are left out.
	smallest: f64,
}
const LAYERS: [Layer; 2] = [
	Layer {
		name: "SNOW",
		doc: "/// All the snow on the mountains that lies all year. An outline inside another cuts a hole.",
		cover: 45,
		smallest: 0.06,
	},
	Layer {
		name: "THICK_SNOW",
		doc: "/// The parts of [`SNOW`] where it lies thick, on the highest ground.",
		cover: 92,
		smallest: 0.035,
	},
];
/// Outlines are straightened where they stray less than this (degrees) from a straight line.
const STRAIGHTEN: f64 = 0.045;
/// All land south of this latitude is under the ice sheet.
const ANTARCTICA: f64 = -60.0;
/// How many squares round the ice also keep their heights, so slopes at the edge are right.
const ROUND: usize = 3;

/// Make the files. Returns a line saying what was written.
pub fn make(files: &[PathBuf]) -> Result<String, String> {
	let land = crate_file(LAND);
	let land = std::fs::read_to_string(&land)
		.map_err(|e| format!("can't read {}: {e}", land.display()))?;
	let sheets = ice_outlines(&land).ok_or(format!("no ice outlines in {LAND}"))?;
	let fine_ice = ice_sheets(&sheets, FINE);

	let mut totals = vec![0.0; COLUMNS * ROWS];
	let mut counts = vec![0_u32; COLUMNS * ROWS];
	let mut cover = Grey::new(FINE_COLUMNS, FINE_ROWS);
	for_each_height(files, |lat, lon, height| {
		let square = square_at(lat, lon, PER_DEGREE);
		totals[square] += height.max(0.0);
		counts[square] += 1;
		let fine = square_at(lat, lon, FINE);
		if height > 0.0 && lat >= ANTARCTICA && fine_ice.pixels[fine] == 0 {
			cover.pixels[fine] = snow_cover(lat, height);
		}
	})?;

	let layers = snow_outlines(&cover);
	write_snow(&layers)?;
	let near_ice = widened(&ice_sheets(&sheets, PER_DEGREE), ROUND);
	let heights = RgbImage::from_fn(COLUMNS as u32, ROWS as u32, |x, y| {
		let square = y as usize * COLUMNS + x as usize;
		if near_ice.pixels[square] == 0 || counts[square] == 0 {
			return Rgb([0, 0, 0]);
		}
		let height = (totals[square] / f64::from(counts[square])).round_ties_even() as u16;
		let [high, low] = height.to_be_bytes();
		Rgb([high, low, 0])
	});
	let size = write_heights(&heights)?;
	Ok(format!(
		"wrote {SNOW}: snow {} outlines ({} points), thick snow {} outlines ({} points)\n\
		wrote {HEIGHTS} ({size} bytes)",
		layers[0].len(),
		point_count(&layers[0]),
		layers[1].len(),
		point_count(&layers[1]),
	))
}

/// The square a place is in, on a grid of the world with `per_degree` squares to a degree.
fn square_at(lat: f64, lon: f64, per_degree: usize) -> usize {
	let row = ((90.0 - lat) * per_degree as f64) as usize;
	let column = ((lon + 180.0) * per_degree as f64) as usize;
	row.min(180 * per_degree - 1) * 360 * per_degree + column.min(360 * per_degree - 1)
}

/// How much snow (0 to 255) lies on ground this high (metres).
fn snow_cover(lat: f64, height: f64) -> u8 {
	let over = (height - snowline(lat) + PATCHY_BELOW) / (PATCHY_BELOW + PATCHY_ABOVE);
	(255.0 * over.clamp(0.0, 1.0)).round_ties_even() as u8
}

/// How high (metres) the land must be for snow to lie all year at latitude `lat`.
fn snowline(lat: f64) -> f64 {
	let (southernmost, northernmost) = (SNOWLINE[0], SNOWLINE[SNOWLINE.len() - 1]);
	let lat = lat.clamp(southernmost.0, northernmost.0);
	for pair in SNOWLINE.windows(2) {
		let ((south, a), (north, b)) = (pair[0], pair[1]);
		if lat < north {
			return a + (b - a) * (lat - south) / (north - south);
		}
	}
	northernmost.1
}

/// The outlines of the ice sheets, read from the text of `earth_land.rs`.
fn ice_outlines(land: &str) -> Option<Vec<Vec<Point>>> {
	let (_, ice) = land.split_once("pub const ICE: &[&[i16]] = &[")?;
	let (ice, _) = ice.split_once("];")?;
	let outlines = ice.split("&[").skip(1).map(|outline| {
		let numbers: Vec<f64> = outline
			.split(|c: char| c != '-' && !c.is_ascii_digit())
			.filter_map(|number| number.parse().ok())
			.collect();
		let (places, _) = numbers.as_chunks::<2>();
		places
			.iter()
			.map(|[lon, lat]| (lon / 100.0, lat / 100.0))
			.collect()
	});
	Some(outlines.collect())
}

/// A black picture of the world with the ice sheets in white, this many pixels to a degree.
fn ice_sheets(outlines: &[Vec<Point>], per_degree: usize) -> Grey {
	let mut picture = Grey::new(360 * per_degree, 180 * per_degree);
	let scale = per_degree as f64;
	for outline in outlines {
		let corners: Vec<(f64, f64)> = outline
			.iter()
			.map(|(lon, lat)| ((lon + 180.0) * scale - 0.5, (90.0 - lat) * scale - 0.5))
			.collect();
		fill_shape(&mut picture, &corners);
	}
	picture
}

/// The outlines of each of `LAYERS`, from how much snow lies in each fine square.
fn snow_outlines(cover: &Grey) -> [Vec<Vec<Point>>; 2] {
	let blurred = gaussian_blurred(cover, SNOW_BLUR);
	LAYERS.map(|layer| {
		contours(&blurred.pixels, FINE, layer.cover)
			.into_iter()
			.filter(|ring| area(ring) >= layer.smallest)
			.map(|ring| straightened(&ring, STRAIGHTEN, 1.0))
			.filter(|ring| ring.len() >= 3)
			.collect()
	})
}

/// Write the outlines as Rust constants.
fn write_snow(outlines: &[Vec<Vec<Point>>; 2]) -> Result<(), String> {
	let mut text = String::from(
		"\
//! The snow on the world's mountains, traced from the heights in NOAA's ETOPO 2022 (NOAA
//! National Centers for Environmental Information, 2022: ETOPO 2022 15 Arc-Second Global
//! Relief Model, <https://doi.org/10.25921/fd45-gt74>), which may be used and
//! redistributed for free.
//!
//! Generated by `examples/gen-earth/ice.rs`; don't edit by hand. Outlines are written as in
//! [`crate::earth_land`].
",
	);
	for (layer, rings) in LAYERS.iter().zip(outlines) {
		text += "\n";
		text += &rust_list(layer.name, layer.doc, rings);
	}
	write_source(SNOW, &text)
}

/// Write the map of the heights as a small PNG. Returns its size in bytes.
fn write_heights(heights: &RgbImage) -> Result<usize, String> {
	let mut png = Vec::new();
	let encoder =
		PngEncoder::new_with_quality(&mut png, CompressionType::Best, FilterType::Adaptive);
	heights
		.write_with_encoder(encoder)
		.map_err(|e| format!("can't make the PNG: {e}"))?;
	let path = crate_file(HEIGHTS);
	std::fs::write(&path, &png).map_err(|e| format!("can't write {}: {e}", path.display()))?;
	Ok(png.len())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn snow_lies_above_the_snowline() {
		assert_eq!(snowline(0.0), 4600.0);
		assert_eq!(snowline(6.0), 4800.0);
		assert_eq!(snowline(-89.0), 600.0);
		assert_eq!(snowline(89.0), 900.0);
		assert_eq!(snow_cover(0.0, 4000.0), 0);
		assert_eq!(snow_cover(0.0, 4650.0), 128);
		assert_eq!(snow_cover(0.0, 8000.0), 255);
	}

	#[test]
	fn the_ice_is_found_in_the_land_file() {
		let land = "pub const LAND: &[&[i16]] = &[\n\t&[1, 2, 3, 4],\n];\n\
			pub const ICE: &[&[i16]] = &[\n\t&[\n\t\t-150, 200,\n\t\t0, 50,\n\t],\n\t&[7, 8],\n];\n\
			pub const SAND: &[&[i16]] = &[&[5, 6]];\n";
		let ice = ice_outlines(land).expect("there is ice");
		assert_eq!(ice, [vec![(-1.5, 2.0), (0.0, 0.5)], vec![(0.07, 0.08)]]);
		assert!(ice_outlines("").is_none());
	}
}
