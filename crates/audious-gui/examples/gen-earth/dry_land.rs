//! Traces the dry land, for `land.rs`, from the colors of NASA's Blue Marble.

use std::collections::{BTreeSet, HashMap, HashSet};

use image::RgbImage;

use crate::hundredths;
use crate::land::{FINE, FINE_COLUMNS, FINE_ROWS, Tracing, blurred, outlines};
use crate::picture::{Grey, shrunk};
use crate::tracing::{Links, Point, area, edges_of, twice_flat_area};

/// How dry the land must look (see `dryness`) for each step: dry grassland, near-desert, bare
/// sand, and the palest dunes. The Congo scores about 0, France 35, the Great Plains 105, Iran
/// 170 and the Sahara 225.
const DRYNESS: [u8; 4] = [90, 130, 172, 222];
/// Land further from the equator than this (degrees) is never dry: its bare ground is tundra.
const DRIEST_LATITUDE: f64 = 56.0;
const TRACING: Tracing = Tracing {
	blur: 1.6,
	straighten: 0.1,
	smallest: 0.5,
};
/// How far (squares) the dry land is carried out over the sea before it is cut off at the coast,
/// so it reaches the coast everywhere.
const OVER_SEA: usize = 12;

/// The dry land's outlines, one list per step in `DRYNESS`, cut off at the coasts of the `land`
/// outlines.
pub fn layers(picture: &RgbImage, land: &[&[Point]]) -> Result<[Vec<Vec<Point>>; 4], String> {
	let small = shrunk(picture, FINE_COLUMNS as u32, FINE_ROWS as u32);
	let mut scores: Vec<Option<f64>> = small
		.pixels()
		.map(|pixel| {
			let [red, green, blue] = pixel.0.map(f64::from);
			// The sea is nearly black and blue. `None` marks it.
			(red >= blue && red + green + blue > 40.0).then(|| dryness(red, green, blue))
		})
		.collect();
	remove_shores(&mut scores);
	spread(&mut scores);

	let mut grid = Grey::new(FINE_COLUMNS, FINE_ROWS);
	for (square, score) in scores.iter().enumerate() {
		let lat = 90.0 - ((square / FINE_COLUMNS) as f64 + 0.5) / FINE as f64;
		if lat.abs() < DRIEST_LATITUDE {
			let score = score.unwrap_or(0.0).clamp(0.0, 255.0);
			grid.pixels[square] = score.round_ties_even() as u8;
		}
	}
	let grid = blurred(&grid, TRACING.blur);
	let mut found = DRYNESS.map(|driest| outlines(&grid, driest, &TRACING));
	for layer in &mut found {
		*layer = cut_to_land(layer, land)?;
	}
	Ok(found)
}

/// How dry ground of this color (each 0 to 255) looks: bare ground is redder than it is green,
/// and bright. Snow is bright too, but not yellowish, so its brightness doesn't count.
fn dryness(red: f64, green: f64, blue: f64) -> f64 {
	let brightness = (red + green + blue) / 3.0;
	2.0 * (red - green) + brightness.min(2.5 * (red - blue).max(0.0))
}

/// The squares of the fine grid round `square`, and itself. The grid's east and west ends meet.
fn neighbours(square: usize) -> impl Iterator<Item = usize> {
	let (row, column) = (square / FINE_COLUMNS, square % FINE_COLUMNS);
	let rows = row.saturating_sub(1)..(row + 2).min(FINE_ROWS);
	let columns = [column + FINE_COLUMNS - 1, column, column + 1].map(|x| x % FINE_COLUMNS);
	rows.flat_map(move |y| columns.map(|x| y * FINE_COLUMNS + x))
}

/// Make the squares of `grid` on a shore (next to a `None` one) `None` too, where there is land
/// further in to take their place (see `spread`). They are part sea, which is dark, so they look
/// greener than they are and would put a false green border round every dry coast.
fn remove_shores(grid: &mut [Option<f64>]) {
	let by_the_sea: Vec<bool> = (0..grid.len())
		.map(|square| neighbours(square).any(|near| grid[near].is_none()))
		.collect();
	for square in 0..grid.len() {
		// Only land has a square that isn't by the sea next to it.
		if by_the_sea[square] && neighbours(square).any(|near| !by_the_sea[near]) {
			grid[square] = None;
		}
	}
}

/// Give the `None` squares of `grid` within `OVER_SEA` squares of a filled one the average of
/// their filled neighbours, working outwards a square at a time.
fn spread(grid: &mut [Option<f64>]) {
	let mut edge: Vec<usize> = (0..grid.len())
		.filter(|&square| grid[square].is_some())
		.collect();
	for _ in 0..OVER_SEA {
		let empty: BTreeSet<usize> = edge
			.iter()
			.flat_map(|&square| neighbours(square))
			.filter(|&near| grid[near].is_none())
			.collect();
		// Work them all out before filling any in, so none counts as another's neighbour yet.
		let found: Vec<f64> = empty
			.iter()
			.map(|&square| {
				let near: Vec<f64> = neighbours(square).filter_map(|n| grid[n]).collect();
				near.iter().sum::<f64>() / near.len() as f64
			})
			.collect();
		edge = empty.into_iter().collect();
		for (&square, score) in edge.iter().zip(found) {
			grid[square] = Some(score);
		}
	}
}

/// The edges of some outlines, with a list of which reach into each whole degree of latitude, to
/// find nearby ones fast.
struct Edges {
	all: Vec<(Point, Point)>,
	by_latitude: HashMap<i32, Vec<usize>>,
}

impl Edges {
	fn new(outlines: &[Vec<Point>]) -> Self {
		let all: Vec<_> = outlines.iter().flat_map(|ring| edges_of(ring)).collect();
		let mut by_latitude: HashMap<i32, Vec<usize>> = HashMap::new();
		for (k, &edge) in all.iter().enumerate() {
			for lat in latitudes(edge) {
				by_latitude.entry(lat).or_default().push(k);
			}
		}
		Self { all, by_latitude }
	}

	/// The numbers of the edges that reach into a whole degree of latitude.
	fn near(&self, lat: i32) -> &[usize] {
		self.by_latitude.get(&lat).map_or(&[], Vec::as_slice)
	}

	/// Whether a place is inside the outlines: a line east from it crosses them an odd number of
	/// times.
	fn surround(&self, (lon, lat): Point) -> bool {
		let crossed = self.near(lat.floor() as i32).iter().filter(|&&k| {
			let ((x1, y1), (x2, y2)) = self.all[k];
			(y1 > lat) != (y2 > lat) && lon < x1 + (lat - y1) / (y2 - y1) * (x2 - x1)
		});
		crossed.count() % 2 == 1
	}
}

/// The whole degrees of latitude an edge reaches into.
fn latitudes(((_, y1), (_, y2)): (Point, Point)) -> std::ops::RangeInclusive<i32> {
	y1.min(y2).floor() as i32..=y1.max(y2).floor() as i32
}

/// Where two edges cross: how far along each (0 to 1), or `None` if they don't.
fn crossing((a, b): (Point, Point), (c, d): (Point, Point)) -> Option<(f64, f64)> {
	let (along, other) = ((b.0 - a.0, b.1 - a.1), (d.0 - c.0, d.1 - c.1));
	let between = (c.0 - a.0, c.1 - a.1);
	let across = along.0 * other.1 - along.1 * other.0;
	if across == 0.0 {
		return None;
	}
	let s = (between.0 * other.1 - between.1 * other.0) / across;
	let t = (between.0 * along.1 - between.1 * along.0) / across;
	(0.0 < s && s < 1.0 && 0.0 < t && t < 1.0).then_some((s, t))
}

/// Places that edges are cut at: how far along the edge (0 to 1), and where.
type Cuts = Vec<Vec<(f64, Point)>>;

/// The parts of `outlines` (which have their inside on the left) that are on `land`. Both are cut
/// into pieces where they cross; the pieces of each that lie inside the other are then joined end
/// to end into the new outlines.
fn cut_to_land(outlines: &[Vec<Point>], land: &[&[Point]]) -> Result<Vec<Vec<Point>>, String> {
	let coasts: Vec<Vec<Point>> = land
		.iter()
		.map(|ring| {
			// As they are in the file, so that both fit together there.
			let mut ring: Vec<Point> = ring.iter().copied().map(rounded).collect();
			if twice_flat_area(&ring) <= 0.0 {
				ring.reverse();
			}
			ring
		})
		.collect();
	let (dry, coast) = (Edges::new(outlines), Edges::new(&coasts));
	let mut dry_cuts: Cuts = vec![Vec::new(); dry.all.len()];
	let mut coast_cuts: Cuts = vec![Vec::new(); coast.all.len()];
	for (i, &edge) in dry.all.iter().enumerate() {
		let near: BTreeSet<usize> = latitudes(edge)
			.flat_map(|lat| coast.near(lat))
			.copied()
			.collect();
		for j in near {
			if let Some((s, t)) = crossing(edge, coast.all[j]) {
				let ((ax, ay), (bx, by)) = edge;
				let place = (ax + s * (bx - ax), ay + s * (by - ay));
				dry_cuts[i].push((s, place));
				coast_cuts[j].push((t, place));
			}
		}
	}
	let mut links = Links::new();
	add_pieces_inside(&mut links, &dry, dry_cuts, &coast);
	add_pieces_inside(&mut links, &coast, coast_cuts, &dry);
	let corners: HashSet<PlaceBits> = coasts.iter().flatten().copied().map(bits).collect();
	let mut found = joined(links)?;
	for point in found.iter_mut().flatten() {
		if !corners.contains(&bits(*point)) {
			*point = rounded_inland(*point, &coast);
		}
	}
	Ok(found)
}

/// The place in whole hundredths of a degree, as in the file.
fn rounded((lon, lat): Point) -> Point {
	(
		f64::from(hundredths(lon)) / 100.0,
		f64::from(hundredths(lat)) / 100.0,
	)
}

/// The nearest place in whole hundredths of a degree that is on land. Just rounding would put
/// many places on the coast a little way out to sea.
fn rounded_inland(point: Point, coast: &Edges) -> Point {
	let either_side = |value: f64| [(value * 100.0).floor(), (value * 100.0).ceil()];
	let mut near: Vec<Point> = either_side(point.0)
		.into_iter()
		.flat_map(|lon| either_side(point.1).map(|lat| (lon / 100.0, lat / 100.0)))
		.filter(|&place| coast.surround(place))
		.collect();
	let distance = |place: &Point| (place.0 - point.0).hypot(place.1 - point.1);
	near.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
	near.first().copied().unwrap_or(rounded(point))
}

/// A place in a form that can be looked up: a number with a point can't be a `HashMap` key, but
/// the bits it is stored as can.
type PlaceBits = (u64, u64);

fn bits((lon, lat): Point) -> PlaceBits {
	// Adding 0 makes "minus zero" plain zero, which is stored differently but equal.
	((lon + 0.0).to_bits(), (lat + 0.0).to_bits())
}

/// Cut `edges` at their `cuts`, and add the pieces inside the `others` to `links`.
fn add_pieces_inside(links: &mut Links<PlaceBits>, edges: &Edges, cuts: Cuts, others: &Edges) {
	for (&(start, end), mut cuts) in edges.all.iter().zip(cuts) {
		cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
		let mut stops = vec![start];
		stops.extend(cuts.iter().map(|&(_, place)| place));
		stops.push(end);
		for piece in stops.windows(2) {
			let (a, b) = (piece[0], piece[1]);
			if others.surround(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)) {
				links.add(bits(a), bits(b));
			}
		}
	}
}

/// The outlines made by following the links from piece to piece.
fn joined(mut links: Links<PlaceBits>) -> Result<Vec<Vec<Point>>, String> {
	let mut found = Vec::new();
	while let Some(start) = links.first() {
		let mut ring = Vec::new();
		let mut here = start;
		loop {
			ring.push((f64::from_bits(here.0), f64::from_bits(here.1)));
			here = links
				.take_last(here)
				.ok_or("the dry land's outlines don't join up at a coast")?;
			if here == start {
				break;
			}
		}
		if area(&ring) >= TRACING.smallest / 2.0 {
			found.push(ring);
		}
	}
	Ok(found)
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A square with its inside on the left.
	fn square(west: f64, south: f64, size: f64) -> Vec<Point> {
		let (east, north) = (west + size, south + size);
		vec![(west, south), (east, south), (east, north), (west, north)]
	}

	#[test]
	fn dry_land_stops_at_the_coast() {
		let land = square(0.0, 0.0, 10.0);
		let cut = cut_to_land(&[square(5.0, 5.0, 10.0)], &[&land]).expect("they join up");
		assert_eq!(cut.len(), 1);
		assert_eq!(twice_flat_area(&cut[0]), 50.0);
		// Which way round the coast goes makes no difference.
		let backwards: Vec<Point> = land.iter().rev().copied().collect();
		let same = cut_to_land(&[square(5.0, 5.0, 10.0)], &[&backwards]).expect("they join up");
		assert_eq!(cut, same);
		// Out at sea there is none.
		let sea = cut_to_land(&[square(20.0, 5.0, 10.0)], &[&land]).expect("they join up");
		assert!(sea.is_empty());
	}

	#[test]
	fn rounding_keeps_dry_land_out_of_the_sea() {
		// The sea is east of a slanting coast.
		let land = [(0.0, 0.0), (10.0, 0.0), (13.0, 10.0), (0.0, 10.0)];
		let cut = cut_to_land(&[square(5.0, 3.0, 6.0)], &[&land]).expect("they join up");
		let coast = Edges::new(&[land.to_vec()]);
		// The dry land's corner on the coast is at longitude 10.9, and just inland of it.
		let corner = rounded_inland((10.899, 2.99667), &coast);
		assert!(coast.surround(corner), "{corner:?}");
		let at_sea = |point: &&Point| !coast.surround(**point);
		assert_eq!(cut[0].iter().filter(at_sea).count(), 0, "{cut:?}");
	}

	#[test]
	fn the_world_goes_round() {
		let near: Vec<usize> = neighbours(FINE_COLUMNS).collect();
		assert_eq!(near.len(), 9);
		assert!(near.contains(&(2 * FINE_COLUMNS - 1)));
		assert_eq!(neighbours(0).count(), 6);
	}

	#[test]
	fn sand_scores_higher_than_forest_and_snow() {
		assert!(dryness(220.0, 190.0, 140.0) > 200.0);
		assert!(dryness(30.0, 50.0, 25.0) < 0.0);
		assert_eq!(dryness(250.0, 250.0, 250.0), 0.0);
	}
}
