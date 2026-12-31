//! What the land and the ice share: reading NOAA's ETOPO 2022, and tracing outlines round parts
//! of a grid.

use std::collections::{BTreeSet, HashMap};
use std::hash::Hash;
use std::path::PathBuf;

use crate::{hundredths, source};

/// A place, as (longitude, latitude) in degrees.
pub type Point = (f64, f64);

/// The latitudes asked for, in bands, as one request for them all is too big.
const BANDS: [(f64, f64); 4] = [
	(-89.9583, -60.0417),
	(-59.9583, 0.0),
	(0.0417, 54.9583),
	(55.0417, 89.9583),
];

/// Where to download one band of ETOPO 2022: every 20th of its points, each way.
fn etopo_url((south, north): (f64, f64)) -> String {
	format!(
		"https://coastwatch.pfeg.noaa.gov/erddap/griddap/ETOPO_2022_v1_15s.dods\
		?z%5B({south}):20:({north})%5D%5B(-179.9583):20:(179.9583)%5D"
	)
}

/// Give `visit` the latitude, longitude and height (metres, the sea's depth below zero) of every
/// point of ETOPO 2022, one every twelfth of a degree. They come from `files` (one for each of
/// `BANDS`), or are downloaded if there are none.
pub fn for_each_height(
	files: &[PathBuf],
	mut visit: impl FnMut(f64, f64, f64),
) -> Result<(), String> {
	if !files.is_empty() && files.len() != BANDS.len() {
		return Err(format!("expected {} files of heights", BANDS.len()));
	}
	for (k, band) in BANDS.into_iter().enumerate() {
		let data = source::load(files.get(k), &etopo_url(band))?;
		let (heights, latitudes, longitudes) =
			read_heights(&data).ok_or("the heights aren't in the expected (DODS) format")?;
		for (row, &lat) in heights.chunks_exact(longitudes.len()).zip(&latitudes) {
			for (&height, &lon) in row.iter().zip(&longitudes) {
				visit(lat, lon, if height.is_nan() { 0.0 } else { height });
			}
		}
	}
	Ok(())
}

/// The heights, latitudes and longitudes in a DODS answer, or `None` if it isn't one.
fn read_heights(data: &[u8]) -> Option<(Vec<f64>, Vec<f64>, Vec<f64>)> {
	const START: &[u8] = b"\nData:\n";
	let start = data.windows(START.len()).position(|part| part == START)?;
	let mut rest = &data[start + START.len()..];
	let heights = numbers(&mut rest, |bytes| f64::from(f32::from_be_bytes(bytes)))?;
	let latitudes = numbers(&mut rest, f64::from_be_bytes)?;
	let longitudes = numbers(&mut rest, f64::from_be_bytes)?;
	let complete = !heights.is_empty() && heights.len() == latitudes.len() * longitudes.len();
	complete.then_some((heights, latitudes, longitudes))
}

/// Take a list of numbers off the front of `data`: its length twice (4 bytes each), then the
/// numbers, all with the biggest byte first.
fn numbers<const SIZE: usize>(data: &mut &[u8], number: fn([u8; SIZE]) -> f64) -> Option<Vec<f64>> {
	let count = u32::from_be_bytes(*data.first_chunk()?) as usize;
	let (list, rest) = data.get(8..)?.split_at_checked(count * SIZE)?;
	*data = rest;
	let (list, _) = list.as_chunks();
	Some(list.iter().map(|&bytes| number(bytes)).collect())
}

/// Which place each place leads to, so that outlines can be followed. Some lead to several.
pub struct Links<Place> {
	/// The places in the order they were added, so the outlines always come in the same order.
	order: Vec<Place>,
	/// How many of `order` have been looked at by `first`.
	passed: usize,
	ends: HashMap<Place, Vec<Place>>,
}

impl<Place: Copy + Eq + Hash> Links<Place> {
	pub fn new() -> Self {
		Self {
			order: Vec::new(),
			passed: 0,
			ends: HashMap::new(),
		}
	}

	/// Lead from `start` to `end`.
	pub fn add(&mut self, start: Place, end: Place) {
		let ends = self.ends.entry(start).or_default();
		if ends.is_empty() {
			self.order.push(start);
		}
		ends.push(end);
	}

	/// The first place added that still leads somewhere.
	pub fn first(&mut self) -> Option<Place> {
		while let Some(&place) = self.order.get(self.passed) {
			if self.ends.contains_key(&place) {
				return Some(place);
			}
			self.passed += 1;
		}
		None
	}

	/// Where `start` leads, in the order added.
	pub fn ends(&self, start: Place) -> &[Place] {
		self.ends.get(&start).map_or(&[], Vec::as_slice)
	}

	/// Follow the link from `start` that was added last, and remove it.
	pub fn take_last(&mut self, start: Place) -> Option<Place> {
		self.take(start, self.ends(start).len().checked_sub(1)?)
	}

	/// Follow a link from `start` by its place in `ends`, and remove it.
	pub fn take(&mut self, start: Place, number: usize) -> Option<Place> {
		let ends = self.ends.get_mut(&start)?;
		let end = ends.remove(number);
		if ends.is_empty() {
			self.ends.remove(&start);
		}
		Some(end)
	}
}

/// The squares of a grid with one more round its edges, which are all 0. The border closes the
/// shapes at the edges of the map.
struct Bordered {
	squares: Vec<u8>,
	width: usize,
	height: usize,
	per_degree: f64,
}

impl Bordered {
	fn new(grid: &[u8], per_degree: usize) -> Self {
		let (columns, rows) = (360 * per_degree, 180 * per_degree);
		let (width, height) = (columns + 2, rows + 2);
		let mut squares = vec![0; width * height];
		for (row, values) in grid.chunks_exact(columns).enumerate() {
			squares[(row + 1) * width + 1..][..columns].copy_from_slice(values);
		}
		Self {
			squares,
			width,
			height,
			per_degree: per_degree as f64,
		}
	}

	/// Where the value would reach `level` between the middles of squares `a` and `b`.
	fn crossing(&self, a: usize, b: usize, level: u8) -> Point {
		let (from, to) = (f64::from(self.squares[a]), f64::from(self.squares[b]));
		let share = (f64::from(level) - from) / (to - from);
		let place = |square: usize| (square / self.width, square % self.width);
		let ((row1, column1), (row2, column2)) = (place(a), place(b));
		let between = |one: usize, two: usize| one as f64 + (two as f64 - one as f64) * share - 1.0;
		let lon = (between(column1, column2) + 0.5) / self.per_degree - 180.0;
		let lat = 90.0 - (between(row1, row2) + 0.5) / self.per_degree;
		// A crossing into the border is on the edge of the map.
		let on_side = column1.min(column2) == 0 || column1.max(column2) == self.width - 1;
		let on_end = row1.min(row2) == 0 || row1.max(row2) == self.height - 1;
		(
			if on_side { 180_f64.copysign(lon) } else { lon },
			if on_end { 90_f64.copysign(lat) } else { lat },
		)
	}
}

/// The closed outlines round everything in `grid` that reaches `level`, with the inside on the
/// right. `grid` covers the world with a byte for each square, `per_degree` of them to a degree,
/// from the north pole down and longitude -180 eastwards. Each square's value is at its middle,
/// and an outline crosses between two middles just where the value would reach `level` (the
/// "marching squares" method), so it isn't tied to the grid's corners. Shapes are cut off at
/// longitude 180 and the poles.
pub fn contours(grid: &[u8], per_degree: usize, level: u8) -> Vec<Vec<Point>> {
	let grid = Bordered::new(grid, per_degree);
	// Each crossing is known by the two squares it is between.
	let mut links: Links<(usize, usize)> = Links::new();
	for row in 0..grid.height - 1 {
		for column in 0..grid.width - 1 {
			let first = row * grid.width + column;
			// Four squares that meet at a corner, going round it.
			let round = [first, first + 1, first + grid.width + 1, first + grid.width];
			let inside = round.map(|square| grid.squares[square] >= level);
			if inside.iter().all(|&square| square == inside[0]) {
				continue;
			}
			// The outline leaves where the inside ends and comes back where it starts. With two
			// of each (a saddle), each end goes to the start before it.
			let crossing_at = |k: usize| {
				let (a, b) = (round[k], round[(k + 1) % 4]);
				(a.min(b), a.max(b))
			};
			let starts_at = |k: usize| !inside[k] && inside[(k + 1) % 4];
			for end in (0..4).filter(|&k| inside[k] && !inside[(k + 1) % 4]) {
				let start = (1..4)
					.map(|back| (end + 4 - back) % 4)
					.find(|&k| starts_at(k))
					.expect("an inside that ends also starts");
				links.add(crossing_at(end), crossing_at(start));
			}
		}
	}
	let mut found = Vec::new();
	while let Some(start) = links.first() {
		let mut ring = Vec::new();
		let mut here = start;
		while let Some(next) = links.take_last(here) {
			ring.push(grid.crossing(here.0, here.1, level));
			here = next;
		}
		if ring.len() >= 3 {
			found.push(ring);
		}
	}
	found
}

/// The edges (start, end) of a closed outline.
pub fn edges_of(points: &[Point]) -> impl Iterator<Item = (Point, Point)> {
	let ends = points.iter().skip(1).chain(points.first());
	points.iter().copied().zip(ends.copied())
}

/// Twice the area (square degrees) of a closed outline on the flat map. Above zero if it goes
/// round anticlockwise, and below if clockwise.
pub fn twice_flat_area(points: &[Point]) -> f64 {
	edges_of(points)
		.map(|((x1, y1), (x2, y2))| x1 * y2 - x2 * y1)
		.sum()
}

/// The area (square degrees at the equator) of a closed outline on the globe.
pub fn area(points: &[Point]) -> f64 {
	twice_flat_area(points).abs() / 2.0 * points[0].1.to_radians().cos()
}

/// `points` (a closed outline) without those that stray less than `stray` degrees from a
/// straight line between others (the Douglas-Peucker method). Degrees of longitude count
/// `squeeze` as much as those of latitude: they are shorter away from the equator.
///
/// Where the outline meets the map's edge at longitude 180, it keeps its corner. Otherwise it
/// would stop just short of the edge, and leave a gap to the shape on the other side of it.
pub fn straightened(points: &[Point], stray: f64, squeeze: f64) -> Vec<Point> {
	let count = points.len();
	let on_edge = |i: usize| points[i % count].0.abs() == 180.0;
	// Split the outline at its first point, the point furthest from it, and its corners on the
	// map's edge.
	let mut furthest = (0, 0.0);
	for (i, point) in points.iter().enumerate() {
		let distance = (point.0 - points[0].0).hypot(point.1 - points[0].1);
		if distance > furthest.1 {
			furthest = (i, distance);
		}
	}
	let mut keep = BTreeSet::from([0, furthest.0]);
	keep.extend((0..count).filter(|&i| on_edge(i) && !(on_edge(i + count - 1) && on_edge(i + 1))));
	let stops: Vec<usize> = keep.iter().copied().chain([count]).collect();
	let mut stretches: Vec<(usize, usize)> = stops.windows(2).map(|s| (s[0], s[1])).collect();
	while let Some((first, last)) = stretches.pop() {
		let (a, b) = (points[first], points[last % count]);
		let mut worst = (None, stray);
		for (i, &point) in points.iter().enumerate().take(last).skip(first + 1) {
			let off = off_line(point, a, b, squeeze);
			if off > worst.1 {
				worst = (Some(i), off);
			}
		}
		if let Some(i) = worst.0 {
			keep.insert(i);
			stretches.extend([(first, i), (i, last)]);
		}
	}
	keep.into_iter().map(|i| points[i]).collect()
}

/// How far `point` is from the line through `a` and `b`.
fn off_line(point: Point, a: Point, b: Point, squeeze: f64) -> f64 {
	let [(x, y), (x1, y1), (x2, y2)] = [point, a, b].map(|(x, y)| (x * squeeze, y));
	let length = (x2 - x1).hypot(y2 - y1);
	if length == 0.0 {
		return (x - x1).hypot(y - y1);
	}
	((x2 - x1) * (y1 - y) - (x1 - x) * (y2 - y1)).abs() / length
}

/// Outlines as a Rust constant, each a flat list of `longitude, latitude` pairs in hundredths of
/// a degree.
pub fn rust_list(name: &str, doc: &str, outlines: &[Vec<Point>]) -> String {
	let mut text = format!("{doc}\npub const {name}: &[&[i16]] = &[\n");
	for ring in outlines {
		let numbers: Vec<String> = ring
			.iter()
			.map(|&(lon, lat)| format!("{}, {}", hundredths(lon), hundredths(lat)))
			.collect();
		text += &format!("\t&[{}],\n", numbers.join(", "));
	}
	text + "];\n"
}

/// How many points there are in all these outlines.
pub fn point_count(outlines: &[Vec<Point>]) -> usize {
	outlines.iter().map(Vec::len).sum()
}
