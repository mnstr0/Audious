//! The camera of the New Canyons visualizer (see [`crate::new_canyons`]), and how it finds what it
//! sees of the land.
//!
//! The picture is worked out in narrow upright *columns*. Everything a column shows lies along one
//! straight way over the land, so [`trace`] follows that way from near to far. Land that reaches higher
//! up the picture than all the land before it can be seen. The rest is hidden and never painted.

use crate::canyon::smoothstep;
use crate::new_canyons_land::{AHEAD, HALF_WIDTH, Land, Point};
use crate::new_canyons_shots::{Rgb, Shot, blend};

use gpui::{Bounds, Pixels};

/// A column is this many pixels of the screen wide, or wider where there would be more than
/// [`MOST_COLUMNS`].
const COLUMN_PIXELS: f32 = 2.0;
const MOST_COLUMNS: f32 = 740.0;
/// A ghost of the picture only has every so many columns.
const GHOST_COLUMNS: usize = 2;
/// The edges of a ghost are blurred at least this far (pixels), so its wide columns don't show.
const GHOST_BLUR: f32 = 7.0;
/// Half the camera's view from side to side is at least and at most this wide (the tangent of the
/// angle), so tall bands show enough land and flat strips aren't stretched.
const ACROSS: (f32, f32) = (0.55, 1.9);
/// Steps along the land (world units): the first and shortest, how much longer they get with distance,
/// and the longest.
const FIRST_STEP: f32 = 0.45;
const STEP_GROWTH: f32 = 0.02;
const LONGEST_STEP: f32 = 1.3;
/// How many times finer the steps are where a ridge is looked for.
const RIDGE_STEPS: usize = 10;
/// Two steps are painted as one strip if the color between them is this close to an even fade.
const COLOR_DETAIL: f32 = 0.017;
/// Strips are at least this tall (pixels), or this share of the picture's height if that is more,
/// unless they are at the top of a ridge.
const SHORTEST: f32 = 2.5;
const SHORTEST_SHARE: f32 = 1.0 / 210.0;
/// Strips are at most about this tall, so small differences can't add up.
const TALLEST: f32 = 30.0;
/// The widest an edge gets blurred (pixels).
const WIDEST_BLUR: f32 = 14.0;
/// The furthest one ridge can climb from a column to the next (pixels). Further apart, they are two.
const STEEPEST: f32 = 40.0;

/// The camera: where it is, and how it turns places into pixels.
///
/// The picture is *shifted* up or down instead of the camera tilted, as architects' cameras do. That
/// keeps upright things upright, so a column of the picture is one straight way over the land.
#[derive(Debug, Clone, Copy)]
pub struct View {
	x: f32,
	y: f32,
	z: f32,
	/// The way it looks over the ground: how far to the right and how far ahead, together one long.
	right: f32,
	ahead: f32,
	/// One unit to the side or up, one unit away, is this many pixels.
	zoom: f32,
	/// The middle of the band and the height of the horizon on screen (pixels).
	middle: f32,
	horizon: f32,
	left: f32,
	top: f32,
	width: f32,
	height: f32,
}

impl View {
	/// The camera of `shot` after flying `distance` over `land`, for a band with these `bounds`.
	pub fn new(shot: &Shot, land: &Land, distance: f32, bounds: Bounds<Pixels>) -> Self {
		let (left, top) = (f32::from(bounds.left()), f32::from(bounds.top()));
		let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
		let zoom = (height / 2.0 / shot.lens)
			.min(width / 2.0 / ACROSS.0)
			.max(width / 2.0 / ACROSS.1);
		let (right, ahead) = shot.turn.to_radians().sin_cos();
		View {
			x: shot.x,
			y: shot.up.max(land.clear_height(shot.x, distance, shot)),
			z: distance,
			right,
			ahead,
			zoom,
			middle: left + width / 2.0,
			horizon: top + height / 2.0 - zoom * shot.down,
			left,
			top,
			width,
			height,
		}
	}

	/// The middle of the band on screen (pixels).
	pub fn centre(&self) -> (f32, f32) {
		(self.middle, self.top + self.height / 2.0)
	}

	/// How squarely the land at `(x, height, ahead)` faces the camera (0 to 1), if it rises to the
	/// right and ahead as steeply as `slope`, and how far away it is. `x` counts from the land's
	/// middle and `ahead` from the camera.
	pub fn sees(&self, (x, height, ahead): (f32, f32, f32), slope: (f32, f32)) -> (f32, f32) {
		let to_camera = (self.x - x, self.y - height, -ahead);
		let away = (to_camera.0 * to_camera.0 + to_camera.1 * to_camera.1 + ahead * ahead).sqrt();
		// The surface faces the way (-right, 1, -ahead).
		let towards = to_camera.1 - slope.0 * to_camera.0 - slope.1 * to_camera.2;
		let long = (1.0 + slope.0 * slope.0 + slope.1 * slope.1).sqrt() * away.max(0.01);
		((towards / long).abs().min(1.0), away)
	}

	/// Where land `height` high and `depth` into the picture is on screen, from top to bottom.
	fn screen_y(&self, height: f32, depth: f32) -> f32 {
		self.horizon + self.zoom * (self.y - height) / depth
	}
}

/// An upright rectangle of the picture, fading from the color at its top to the one at its bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
	/// Its edges on screen (pixels).
	pub left: f32,
	pub right: f32,
	pub top: f32,
	pub bottom: f32,
	/// The colors at its top and bottom, and how visible each of them is (0 to 1).
	pub colors: (Rgb, Rgb),
	pub visible: (f32, f32),
}

/// What the camera sees, as strips in the order to paint them.
pub struct Picture {
	pub strips: Vec<Strip>,
	/// The same more coarsely, for the ghost this picture leaves; empty in shots without ghosts.
	pub ghost: Vec<Strip>,
}

/// One place seen in a column: how far down the screen, and its color.
type Seen = (f32, Rgb);

/// A piece of land seen in a column without a gap, up to the ridge that hides what is behind it.
struct Slope {
	/// Its places from the bottom to the ridge.
	seen: Vec<Seen>,
	/// How far away the ridge is.
	away: f32,
}

impl Slope {
	/// How far down the screen its foot and its ridge are.
	fn ends(&self) -> (f32, f32) {
		let y = |seen: Option<&Seen>| seen.map_or(0.0, |&(y, _)| y);
		(y(self.seen.first()), y(self.seen.last()))
	}
}

/// Everything `view` sees of `land`. `scale` is how many pixels of the screen a pixel is.
pub fn trace(view: &View, land: &Land, shot: &Shot, scale: f32) -> Picture {
	let pixels = view.width * scale;
	let wide = COLUMN_PIXELS.max((pixels / MOST_COLUMNS).ceil()) / scale;
	let columns = (view.width / wide).ceil() as usize;
	let (mut strips, mut ghost) = (Vec::new(), Vec::new());
	// The slopes of the column before, to tell how steeply this one's ridges climb.
	let mut before: Vec<Slope> = Vec::new();
	for column in 0..columns {
		let left = view.left + column as f32 * wide;
		let slopes = slopes(view, land, left + wide / 2.0);
		let in_ghost = shot.ghosts > 0.0 && column.is_multiple_of(GHOST_COLUMNS);
		// Far slopes first, so the soft edges of nearer ones are painted over them.
		for slope in slopes.iter().rev() {
			let strip = |upper: Seen, lower: Seen| Strip {
				left,
				right: left + wide,
				top: upper.0,
				bottom: lower.0,
				colors: (upper.1, lower.1),
				visible: (1.0, 1.0),
			};
			let (_, ridge) = slope.ends();
			let color = slope.seen.last().map_or(shot.fog, |&(_, color)| color);
			let edge = |soft: f32| Strip {
				visible: (0.0, 1.0),
				..strip((ridge - soft, color), (ridge, color))
			};
			let soft = edge_softness(slope, &before, shot);
			let solid = slope.seen.windows(2).map(|pair| strip(pair[1], pair[0]));
			if in_ghost {
				let blurred = edge(GHOST_COLUMNS as f32 * soft + GHOST_BLUR);
				let right = left + wide * GHOST_COLUMNS as f32;
				let parts = std::iter::once(blurred).chain(solid.clone());
				ghost.extend(parts.map(|strip| Strip { right, ..strip }));
			}
			strips.push(edge(soft));
			strips.extend(solid);
		}
		before = slopes;
	}
	Picture { strips, ghost }
}

/// How far the edge of the ridge of `slope` fades out (pixels). At least as far as it climbs or falls
/// from the column before to this one, which hides the columns' steps, and more when it is out of focus.
/// `before` are the slopes in the column before.
fn edge_softness(slope: &Slope, before: &[Slope], shot: &Shot) -> f32 {
	let (foot, ridge) = slope.ends();
	// The same ridge in the column before is about as far away.
	let climbs = before
		.iter()
		.filter(|other| (other.away - slope.away).abs() < 0.08 * slope.away + 2.0)
		.map(|other| (other.ends().1 - ridge).abs())
		.fold(f32::INFINITY, f32::min);
	let climbs = if climbs < STEEPEST { climbs } else { 0.0 };
	let blur = WIDEST_BLUR * shot.blur * smoothstep(6.0, 90.0, (slope.away - shot.focus).abs());
	// A sliver of land that has only just come out from behind a ridge has no room for a wide edge.
	climbs.min(foot - ridge).max(1.0) + blur.min(0.5 * (foot - ridge))
}

/// What is seen of `land` in the column at `screen_x`, nearest first.
fn slopes(view: &View, land: &Land, screen_x: f32) -> Vec<Slope> {
	let aside = (screen_x - view.middle) / view.zoom;
	// One unit deeper into the picture is this far to the right and ahead over the land.
	let step_x = view.right + aside * view.ahead;
	let step_z = view.ahead - aside * view.right;
	let long = step_x.hypot(step_z);
	let bottom = view.top + view.height;
	let shortest = SHORTEST.max(SHORTEST_SHARE * view.height);
	let mut slopes: Vec<Slope> = Vec::new();
	// The land seen so far covers the picture from the bottom up to here.
	let mut covered = bottom;
	let seen_at = |depth: f32| {
		let point = land.at(view.x + step_x * depth, view.z + step_z * depth)?;
		Some((view.screen_y(point.height, depth), point))
	};
	let mut before: Option<(f32, Point)> = None;
	// How deep into the picture the last two steps were.
	let mut last_two = (1.0, 1.0);
	let mut climbing = false;
	let mut depth = 1.0;
	let deepest = (AHEAD as f32 + HALF_WIDTH) / long;
	while depth < deepest && covered > view.top {
		let Some((y, point)) = seen_at(depth) else {
			if before.is_some() {
				break;
			}
			depth += LONGEST_STEP / long;
			continue;
		};
		if y < covered {
			if !climbing {
				// It comes out from behind the last ridge somewhere between the two steps.
				let start = before.map_or(point.color, |(hidden_y, hidden): (f32, Point)| {
					let share = (hidden_y - covered) / (hidden_y - y);
					blend(hidden.color, point.color, share)
				});
				slopes.push(Slope {
					seen: vec![(covered, start)],
					away: 0.0,
				});
			}
			if let Some(slope) = slopes.last_mut() {
				see(&mut slope.seen, (y, point.color), shortest);
				slope.away = depth * long;
			}
			covered = y;
			climbing = true;
		} else {
			if climbing && let Some(slope) = slopes.last_mut() {
				// The ridge itself is somewhere between the steps on both sides of the highest one.
				// Without looking for it, ridges would jump up and down from column to column.
				let (from, to) = (last_two.0, depth);
				covered = (1..RIDGE_STEPS)
					.map(|i| from + (to - from) * i as f32 / RIDGE_STEPS as f32)
					.filter_map(seen_at)
					.map(|(y, _)| y)
					.fold(covered, f32::min);
				if let Some(ridge) = slope.seen.last_mut() {
					ridge.0 = covered;
				}
			}
			climbing = false;
		}
		last_two = (last_two.1, depth);
		before = Some((y, point));
		let far = depth * long;
		depth += (STEP_GROWTH * far).clamp(FIRST_STEP, LONGEST_STEP) / long;
	}
	slopes
}

/// Add the place `new` to those `seen`. The last one is dropped if an even fade past it looks the same,
/// or both strips together would be under `shortest` tall (pixels), which leaves far fewer strips to
/// paint.
fn see(seen: &mut Vec<Seen>, new: Seen, shortest: f32) {
	if let [.., start, last] = seen[..] {
		let share = (last.0 - start.0) / (new.0 - start.0).min(-0.001);
		let faded = |i: usize| start.1[i] + share * (new.1[i] - start.1[i]);
		let off = (0..3).map(|i| (faded(i) - last.1[i]).abs());
		let even = off.fold(0.0, f32::max) < COLOR_DETAIL && start.0 - new.0 < TALLEST;
		if start.0 - new.0 < shortest || even {
			seen.pop();
		}
	}
	seen.push(new);
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::new_canyons::BANDS;
	use crate::new_canyons_land::Music;
	use crate::new_canyons_shots::{TOUR_ROUND, shot_at};
	use gpui::{point, px, size};

	/// Bands from a tall, narrow one to a flat strip.
	const SHAPES: [(f32, f32); 5] = [
		(600.0, 1400.0),
		(656.0, 550.0),
		(1600.0, 900.0),
		(3440.0, 1440.0),
		(2000.0, 120.0),
	];

	/// `check` what is seen in every band shape, in and between all shots.
	fn in_every_view(check: impl Fn(&Picture, &View, &Shot)) {
		for (width, height) in SHAPES {
			let bounds = Bounds::new(point(px(20.0), px(10.0)), size(px(width), px(height)));
			let mut land = Land::new(3);
			let music = Music {
				levels: [0.7; BANDS],
				loudness: 0.8,
			};
			for step in 0..28 {
				let shot = shot_at(TOUR_ROUND * step as f32 / 28.0 + 11.0);
				let distance = 37.3 * step as f32;
				land.grow(distance, &music.levels);
				let view = View::new(&shot, &land, distance, bounds);
				land.shape(&shot, &view, distance, &music);
				check(&trace(&view, &land, &shot, 1.0), &view, &shot);
			}
		}
	}

	#[test]
	fn every_view_shows_land_without_too_many_strips() {
		in_every_view(|picture, view, _| {
			let covered: f32 = picture
				.strips
				.iter()
				.filter(|strip| strip.visible.0 == 1.0)
				.map(|strip| (strip.right - strip.left) * (strip.bottom - strip.top))
				.sum();
			let share = covered / (view.width * view.height);
			assert!(share > 0.15, "only {share} of the picture is land");
			assert!(picture.strips.len() < 45_000, "{}", picture.strips.len());
		});
	}

	#[test]
	fn strips_are_the_right_way_up_and_stand_on_each_other() {
		in_every_view(|picture, _, _| {
			for strip in &picture.strips {
				assert!(strip.top <= strip.bottom && strip.left < strip.right);
				assert!(strip.top.is_finite() && strip.bottom.is_finite());
				let colors = strip.colors.0.iter().chain(&strip.colors.1);
				assert!(colors.into_iter().all(|part| (0.0..=1.0).contains(part)));
			}
		});
	}

	#[test]
	fn only_shots_with_ghosts_leave_them() {
		in_every_view(|picture, _, shot| {
			assert_eq!(picture.ghost.is_empty(), shot.ghosts == 0.0);
		});
	}

	#[test]
	fn an_even_fade_becomes_one_strip_and_a_change_of_color_stays() {
		let gray = |shade: f32| [shade; 3];
		let mut seen = vec![(100.0, gray(0.2))];
		for step in 1..=10 {
			let share = step as f32 / 10.0;
			see(
				&mut seen,
				(100.0 - 20.0 * share, gray(0.2 + 0.4 * share)),
				1.0,
			);
		}
		assert_eq!(seen.len(), 2);
		see(&mut seen, (70.0, gray(0.1)), 1.0);
		assert_eq!(seen.len(), 3);
	}
}
