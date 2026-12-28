//! The land of the New Canyons visualizer (see [`crate::new_canyons`]): a long sheet of heights that
//! grows far ahead of the camera, and how it ripples, heaves and shines in every frame.
//!
//! The sheet is a grid. Each of its *rows* runs across the flight. What a row is born with (its
//! canyons, and the music as it appeared) stays the same, and the way it moves is worked out from that
//! again for every frame.

use std::f32::consts::TAU;

use crate::canyon::{lerp, smoothstep, value_noise};
use crate::lines::unit;
use crate::new_canyons::BANDS;
use crate::new_canyons_shots::{Rgb, Shot, blend};
use crate::new_canyons_view::View;
use crate::spectrum::level_at;

/// How many points a row has. They are one world unit apart, as the rows are.
const COLUMNS: usize = 161;
/// Half the sheet's width (world units).
pub const HALF_WIDTH: f32 = (COLUMNS - 1) as f32 / 2.0;
/// How far the sheet reaches behind and ahead of the camera (world units).
pub const BEHIND: i64 = 70;
pub const AHEAD: i64 = 170;
const ROWS: usize = (BEHIND + AHEAD + 1) as usize;
/// How far from its far and near ends the sheet starts to dissolve into the fog (world units).
const END_FADE: f32 = 35.0;
/// The valley the camera flies along where the land is higher than it: how far to either side of the
/// camera its floor reaches and where its slopes end, and how far below the camera the highest land on
/// its floor is (world units).
const VALLEY_FLOOR: f32 = 4.0;
const VALLEY_END: f32 = 18.0;
const CLEARANCE: f32 = 2.5;

/// The music now.
pub struct Music {
	/// How loud each band is (0 to 1), bass first.
	pub levels: [f32; BANDS],
	/// How loud it is altogether (0 to 1).
	pub loudness: f32,
}

/// What one point of the land is born with.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Seed {
	/// Its height, from 0 (a canyon's floor) to 1 (the flat top of a peak).
	height: f32,
	/// How much a fine bump there tilts the surface to the right and ahead.
	bump: (f32, f32),
}

/// One point of the land in this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
	/// Its height (world units).
	pub height: f32,
	pub color: Rgb,
}

/// The sheet of land.
pub struct Land {
	/// Every row's seeds. Row number `z` is kept in place `z % ROWS`, so a new row takes the place of
	/// the one that has just dropped out behind the camera.
	seeds: Vec<Seed>,
	/// The number of the newest row, which is also how far along the flight it lies.
	newest: i64,
	/// The points in this frame, row by row from the one furthest back.
	points: Vec<Point>,
	/// Moves the canyons somewhere else in every flight.
	offset: f32,
}

impl Land {
	/// The land for flight number `number`, before any music.
	pub fn new(number: u32) -> Self {
		let mut land = Land {
			seeds: vec![Seed::default(); ROWS * COLUMNS],
			newest: -BEHIND - 1,
			points: vec![Point::default(); ROWS * COLUMNS],
			offset: 900.0 * unit(number ^ 0x5EED),
		};
		land.grow(0.0, &[0.0; BANDS]);
		land
	}

	/// Add the rows that have come into reach now the camera has flown `distance`, shaped by the
	/// music at `levels` (each band 0 to 1, bass first).
	pub fn grow(&mut self, distance: f32, levels: &[f32; BANDS]) {
		let last = distance.floor() as i64 + AHEAD;
		for row in self.newest + 1..=last {
			let from = Self::slot(row);
			for column in 0..COLUMNS {
				self.seeds[from + column] = self.seed(column, row, levels);
			}
		}
		self.newest = self.newest.max(last);
	}

	/// Where row number `row` starts in [`Land::seeds`].
	fn slot(row: i64) -> usize {
		row.rem_euclid(ROWS as i64) as usize * COLUMNS
	}

	/// What the point at `column` of row number `row` is born with.
	fn seed(&self, column: usize, row: i64, levels: &[f32; BANDS]) -> Seed {
		let across = column as f32 / (COLUMNS - 1) as f32;
		let (x, z) = (column as f32, row as f32 + self.offset);
		// Broad mountains with narrower ridges on them. Multiplying the two leaves deep, open
		// canyons where either is low.
		let mountains = value_noise(x / 15.0 + 3.0, z / 21.0);
		let ridges = value_noise(x / 6.5 + 40.0, z / 10.0 + 9.0);
		let shape = mountains * (0.35 + 1.25 * ridges);
		let music = level_at(levels, across);
		let height = shape * (0.75 + 1.3 * music) + 0.18 * music;
		let bump = |far: f32| 2.0 * value_noise(x / 1.9 + far, z / 2.6 + far) - 1.0;
		Seed {
			// Whatever would stand higher than 1 is cut off flat, with a slightly rounded rim.
			height: flat_topped(height),
			bump: (bump(70.0), bump(170.0)),
		}
	}

	/// Work out where every point is, and its color, after flying `distance`: the ripples round the
	/// band of light of `shot`, the heave of the `music` in it, the valley the camera flies along, and
	/// the color seen from `view`.
	pub fn shape(&mut self, shot: &Shot, view: &View, distance: f32, music: &Music) {
		let first = self.first_row();
		let beat: Vec<f32> = (0..COLUMNS)
			.map(|column| level_at(&music.levels, column as f32 / (COLUMNS - 1) as f32))
			.collect();
		// The camera keeps its height, so the land has to stay below it.
		let floor = valley(shot, music.loudness);
		let lowered: Vec<f32> = (0..COLUMNS)
			.map(|column| {
				let aside = (column as f32 - HALF_WIDTH - shot.x).abs();
				lerp(floor, 1.0, smoothstep(VALLEY_FLOOR, VALLEY_END, aside))
			})
			.collect();
		for i in 0..ROWS {
			let row = first + i as i64;
			let ahead = row as f32 - distance;
			let wave = Wave::at(ahead, shot, music.loudness);
			let seeds = &self.seeds[Self::slot(row)..][..COLUMNS];
			let points = &mut self.points[i * COLUMNS..][..COLUMNS];
			for (column, point) in points.iter_mut().enumerate() {
				let heave = shot.heave * wave.near * beat[column];
				let height = shot.height * seeds[column].height * wave.stretch + heave;
				point.height = lowered[column] * height;
			}
		}
		let colors = shot.colors_by_angle();
		for i in 0..ROWS {
			let row = first + i as i64;
			let ahead = row as f32 - distance;
			let near = Wave::at(ahead, shot, music.loudness).near;
			let ends = (1.0 - smoothstep(AHEAD as f32 - END_FADE, AHEAD as f32 - 2.0, ahead))
				* smoothstep(2.0 - BEHIND as f32, END_FADE - BEHIND as f32, ahead);
			for column in 0..COLUMNS {
				let seed = self.seeds[Self::slot(row) + column];
				let height = self.points[i * COLUMNS + column].height;
				let (right, on) = self.slope(i, column);
				let slope = (
					right + shot.bumps * seed.bump.0,
					on + shot.bumps * seed.bump.1,
				);
				let place = (column as f32 - HALF_WIDTH, height, ahead);
				let (facing, away) = view.sees(place, slope);
				let land = colors[(facing * (colors.len() - 1) as f32) as usize];
				let high = (height / shot.height).clamp(0.0, 1.0);
				let glow = near * (0.3 + 0.7 * high) * lerp(0.35, 1.0, beat[column]);
				// More of it is caught by slopes seen from the side, so their shapes still show.
				let caught = glow * lerp(1.0, 0.45, facing);
				let lit = blend(land, shot.light, (shot.glow * caught).min(0.95));
				// The sheet dissolves towards its sides as well.
				let side = (place.0 / HALF_WIDTH).abs().powi(4);
				let clear = (1.0 - smoothstep(shot.fog_from, shot.fog_to, away)) * ends;
				self.points[i * COLUMNS + column].color =
					blend(shot.fog, lit, clear * (1.0 - side).max(0.0));
			}
		}
	}

	/// The number of the row furthest back.
	fn first_row(&self) -> i64 {
		self.newest - (ROWS as i64 - 1)
	}

	/// How steeply the land rises to the right and ahead at `column` of the `i`th row in this frame.
	fn slope(&self, i: usize, column: usize) -> (f32, f32) {
		let height = |i: usize, column: usize| self.points[i * COLUMNS + column].height;
		let rise = |from: f32, to: f32, steps: usize| (to - from) / steps.max(1) as f32;
		let (left, right) = (column.saturating_sub(1), (column + 1).min(COLUMNS - 1));
		let (back, on) = (i.saturating_sub(1), (i + 1).min(ROWS - 1));
		(
			rise(height(i, left), height(i, right), right - left),
			rise(height(back, column), height(on, column), on - back),
		)
	}

	/// The land at `x` to the right of the sheet's middle and `z` along the flight (world units),
	/// blended between the four points round it, or `None` beside the sheet.
	pub fn at(&self, x: f32, z: f32) -> Option<Point> {
		let (x, z) = (x + HALF_WIDTH, z - self.first_row() as f32);
		if x < 0.0 || z < 0.0 || x >= (COLUMNS - 1) as f32 || z >= (ROWS - 1) as f32 {
			return None;
		}
		let (column, row) = (x as usize, z as usize);
		let (across, on) = (x - column as f32, z - row as f32);
		let from = row * COLUMNS + column;
		let near = between(self.points[from], self.points[from + 1], across);
		let from = from + COLUMNS;
		let far = between(self.points[from], self.points[from + 1], across);
		Some(between(near, far, on))
	}
}

/// How many times its own height the land under the flight path of `shot` stands at, so its highest
/// peaks stay below the camera: 1 where the camera is above them anyway. `loudness` is the music's (0
/// to 1).
fn valley(shot: &Shot, loudness: f32) -> f32 {
	let here = Wave::at(0.0, shot, loudness);
	let highest = shot.height * here.stretch + shot.heave * here.near;
	((shot.up - CLEARANCE) / highest).clamp(0.0, 1.0)
}

/// How the land at one distance ahead of the camera is moving.
struct Wave {
	/// How near the middle of the band of light it is: 1 there, 0 past its edges.
	near: f32,
	/// How many times its own height it stands at.
	stretch: f32,
}

impl Wave {
	/// The wave `ahead` of the camera (world units) in `shot`, with the music this loud (0 to 1).
	fn at(ahead: f32, shot: &Shot, loudness: f32) -> Self {
		let from_band = (ahead - shot.band).abs();
		let near = 1.0 - smoothstep(0.0, shot.band_width, from_band);
		let ripple = (TAU * from_band / shot.ripple_length).cos()
			* (shot.ripple_reach + (1.0 - shot.ripple_reach) * near);
		let far = ((ahead - shot.settles) / 60.0).max(0.0);
		Wave {
			near,
			stretch: (1.0 + shot.ripple * (0.25 + 0.75 * loudness) * ripple)
				* (1.0 + shot.far_stretch * far * far),
		}
	}
}

/// `height` cut off flat at 1. The last bit below it bends over, so the rim isn't a sharp crease.
fn flat_topped(height: f32) -> f32 {
	const BENDS_AT: f32 = 0.8;
	if height < BENDS_AT {
		return height.max(0.0);
	}
	// It starts off as steep as the slope below, and is level when it reaches 1.
	let over = ((height - BENDS_AT) / (2.0 * (1.0 - BENDS_AT))).min(1.0);
	BENDS_AT + (1.0 - BENDS_AT) * over * (2.0 - over)
}

/// The point `share` (0 to 1) of the way from `a` to `b`.
fn between(a: Point, b: Point, share: f32) -> Point {
	Point {
		height: lerp(a.height, b.height, share),
		color: blend(a.color, b.color, share),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The heights born across row 0 with every band at `level`.
	fn born(level: f32) -> Vec<f32> {
		let land = Land::new(1);
		let levels = [level; BANDS];
		(0..COLUMNS)
			.map(|column| land.seed(column, 0, &levels).height)
			.collect()
	}

	#[test]
	fn louder_music_makes_higher_land_that_is_never_above_the_top() {
		let sum = |level: f32| born(level).iter().sum::<f32>();
		assert!(sum(1.0) > 1.5 * sum(0.0));
		assert!(born(1.0).iter().all(|height| (0.0..=1.0).contains(height)));
		let quiet = born(0.0);
		let (low, high) = quiet
			.iter()
			.fold((1.0_f32, 0.0_f32), |(l, h), v| (l.min(*v), h.max(*v)));
		assert!(high - low > 0.2, "it isn't flat in silence");
	}

	#[test]
	fn peaks_are_cut_off_flat_without_a_step() {
		assert_eq!(flat_topped(0.5), 0.5);
		assert_eq!(flat_topped(1.3), 1.0);
		assert_eq!(flat_topped(9.0), 1.0);
		for step in 0..200 {
			let height = step as f32 * 0.01;
			let rise = flat_topped(height + 0.01) - flat_topped(height);
			assert!((-1e-6..0.0101).contains(&rise));
		}
	}

	#[test]
	fn bass_and_treble_shape_opposite_sides() {
		let land = Land::new(1);
		let mut bass = [0.0; BANDS];
		bass[..6].fill(1.0);
		let height = |column: usize, levels: &[f32; BANDS]| land.seed(column, 0, levels).height;
		assert!(height(12, &bass) > height(12, &[0.0; BANDS]) + 0.1);
		assert_eq!(height(140, &bass), height(140, &[0.0; BANDS]));
	}

	#[test]
	fn the_sheet_always_covers_the_same_stretch_round_the_camera() {
		let mut land = Land::new(1);
		for distance in [0.0, 3.4, 100.0, 5000.7] {
			land.grow(distance, &[0.5; BANDS]);
			assert!(land.at(0.0, distance - BEHIND as f32 + 1.0).is_some());
			assert!(land.at(0.0, distance + AHEAD as f32 - 1.5).is_some());
			assert!(land.at(HALF_WIDTH + 1.0, distance).is_none());
		}
	}

	#[test]
	fn a_row_keeps_what_it_was_born_with() {
		let mut land = Land::new(1);
		land.grow(20.0, &[0.7; BANDS]);
		let row = 20 + AHEAD;
		let before = land.seeds[Land::slot(row)..][..COLUMNS].to_vec();
		land.grow(150.0, &[0.0; BANDS]);
		assert_eq!(before, land.seeds[Land::slot(row)..][..COLUMNS]);
	}
}
