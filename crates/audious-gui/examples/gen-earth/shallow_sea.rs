//! Traces the shallow seas, for `land.rs`: everywhere not deeper than 200 metres.
//!
//! They are worked out on a grid of squares: each square is deep or shallow (by its middle), and
//! the shallow squares' outlines are traced. Natural Earth's deep-sea map comes cut into tiles,
//! and tracing a grid joins them up again.

use std::collections::BTreeMap;

use crate::land::{Polygon, filled_in};
use crate::tracing::{Links, Point, edges_of, straightened, twice_flat_area};

/// The grid's squares are this many degrees across.
const GRID_STEP: f64 = 0.5;
const COLUMNS: usize = 720;
const ROWS: usize = 360;
/// Traced outlines are straightened where they stray less than this (degrees) from a straight
/// line.
const STRAIGHTEN: f64 = 0.15;
/// Shallow patches and deep holes smaller than this (square degrees) are left out.
const SMALLEST: f64 = 1.0;

/// A corner of the grid's squares, as (column, row) from the south-west.
type Corner = (i32, i32);

/// For each square of the world (rows south to north, squares west to east), whether something
/// is so.
struct Grid(Vec<bool>);

impl Grid {
	/// Whether it is so for this square. Outside the grid, it isn't.
	fn at(&self, column: i32, row: i32) -> bool {
		(0..COLUMNS as i32).contains(&column)
			&& (0..ROWS as i32).contains(&row)
			&& self.0[row as usize * COLUMNS + column as usize]
	}
}

/// The outlines of the shallow seas (with the land they surround) and the deep holes in them,
/// from the polygons of the `deep` sea. Each outline runs through the middles of the traced
/// squares' sides, which cuts their corners for a smoother edge.
pub fn outlines(deep: &[Polygon]) -> Vec<Vec<Point>> {
	let mut found = Vec::new();
	for ring in traced(&shallow_squares(deep)) {
		let corners: Vec<Point> = ring
			.iter()
			.map(|&(column, row)| (f64::from(column), f64::from(row)))
			.collect();
		let middles: Vec<Point> = edges_of(&corners)
			.map(|((x1, y1), (x2, y2))| {
				(
					-180.0 + (x1 + x2) / 2.0 * GRID_STEP,
					-90.0 + (y1 + y2) / 2.0 * GRID_STEP,
				)
			})
			.collect();
		if twice_flat_area(&middles).abs() / 2.0 < SMALLEST {
			continue;
		}
		let points = filled_in(&straightened(&middles, STRAIGHTEN, 1.0));
		if points.len() >= 3 {
			found.push(points);
		}
	}
	found
}

/// The squares whose middle isn't inside a deep polygon.
fn shallow_squares(deep: &[Polygon]) -> Grid {
	let mut shallow = Grid(vec![true; COLUMNS * ROWS]);
	for polygon in deep {
		// Between the 1st and 2nd crossing along a row is inside, then the 3rd and 4th...
		for (row, mut lons) in row_crossings(polygon) {
			lons.sort_by(f64::total_cmp);
			for pair in lons.as_chunks::<2>().0 {
				let [start, end] = pair
					.map(|lon| ((lon + 180.0) / GRID_STEP - 0.5).ceil() as usize)
					.map(|column| column.min(COLUMNS));
				shallow.0[row * COLUMNS..][start..end].fill(false);
			}
		}
	}
	shallow
}

/// Where each row's middle line crosses a polygon's edges (its outline and holes).
fn row_crossings(polygon: &Polygon) -> BTreeMap<usize, Vec<f64>> {
	let mut crossings: BTreeMap<usize, Vec<f64>> = BTreeMap::new();
	for ring in std::iter::once(&polygon.outline).chain(&polygon.holes) {
		for ((x1, y1), (x2, y2)) in edges_of(ring) {
			let (low, high) = (y1.min(y2), y1.max(y2));
			let first = ((low + 90.0) / GRID_STEP - 0.5).ceil() as usize;
			for row in first..ROWS {
				let lat = -90.0 + (row as f64 + 0.5) * GRID_STEP;
				if lat >= high {
					break;
				}
				let lon = x1 + (lat - y1) / (y2 - y1) * (x2 - x1);
				crossings.entry(row).or_default().push(lon);
			}
		}
	}
	crossings
}

/// The outlines of the grid's squares, each going round with the squares on its left (so
/// anticlockwise round shallow patches, clockwise round deep holes in them). Patches at the
/// edges are cut along the 180th meridian and the poles.
fn traced(grid: &Grid) -> Vec<Vec<Corner>> {
	let mut links = Links::new();
	for r in 0..ROWS as i32 {
		for c in 0..COLUMNS as i32 {
			if !grid.at(c, r) {
				continue;
			}
			if !grid.at(c, r - 1) {
				links.add((c, r), (c + 1, r));
			}
			if !grid.at(c + 1, r) {
				links.add((c + 1, r), (c + 1, r + 1));
			}
			if !grid.at(c, r + 1) {
				links.add((c + 1, r + 1), (c, r + 1));
			}
			if !grid.at(c - 1, r) {
				links.add((c, r + 1), (c, r));
			}
		}
	}
	let mut found = Vec::new();
	while let Some(start) = links.first() {
		found.push(follow(&mut links, start));
	}
	found
}

/// Follow one outline from `start` until it is back there, removing its links.
fn follow(links: &mut Links<Corner>, start: Corner) -> Vec<Corner> {
	let mut ring = vec![start];
	let mut here = start;
	let mut left = None;
	loop {
		// Where there are two ways on (squares touching only at a corner), turn left, which
		// keeps such squares in separate outlines.
		let number = links
			.ends(here)
			.iter()
			.position(|&end| Some(end) == left)
			.unwrap_or(0);
		let there = links
			.take(here, number)
			.expect("an outline of squares is always closed");
		if there == start {
			return ring;
		}
		let heading = (there.0 - here.0, there.1 - here.1);
		left = Some((there.0 - heading.1, there.1 + heading.0));
		here = there;
		ring.push(here);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn grid_of(squares: &[(usize, usize)]) -> Grid {
		let mut grid = Grid(vec![false; COLUMNS * ROWS]);
		for (column, row) in squares {
			grid.0[row * COLUMNS + column] = true;
		}
		grid
	}

	#[test]
	fn squares_touching_at_a_corner_stay_apart() {
		let rings = traced(&grid_of(&[(3, 3), (4, 4)]));
		assert_eq!(
			rings,
			[
				[(3, 3), (4, 3), (4, 4), (3, 4)],
				[(4, 4), (5, 4), (5, 5), (4, 5)],
			]
		);
	}

	#[test]
	fn a_deep_square_is_not_shallow() {
		let polygon = Polygon {
			outline: vec![(10.0, 10.0), (11.0, 10.0), (11.0, 11.0), (10.0, 11.0)],
			holes: vec![vec![(10.0, 10.0), (10.5, 10.0), (10.5, 10.5), (10.0, 10.5)]],
		};
		let shallow = shallow_squares(&[polygon]);
		let deep: Vec<usize> = (0..COLUMNS * ROWS).filter(|&k| !shallow.0[k]).collect();
		// All four squares but the one in the hole.
		assert_eq!(
			deep,
			[
				200 * COLUMNS + 381,
				201 * COLUMNS + 380,
				201 * COLUMNS + 381
			]
		);
	}
}
