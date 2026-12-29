//! The New Lines visualizer: one sheer veil of light turning in the air, shedding fine glitter,
//! over a sky in the color of the month.
//!
//! The idea comes from the PS3's menu background, and from the scene of it that its music player
//! shows. Only ideas are borrowed: the shapes, numbers, colors and drawing here are our own.
//!
//! - *Two views.* The PS3 keeps a wide, calm view for its menu, and a closer one for its music
//!   player, seen more along the veil, moving faster and glowing harder. Here the camera glides from
//!   one to the other and back (see [`closeness`]), starting close.
//! - *Two highlights.* The veil is nearly clear seen face on. A thin, bright rim runs along it just
//!   before it is seen from the side, and a narrow sheen where it is turned about half way (see
//!   [`light_on`]).
//! - *Stripes.* It is woven from fine stripes. Where they get too fine to see they melt into a satin.
//! - *Glare.* Whatever is bright spills light into the air round it (see [`Glare`]).
//! - *Glitter as dust.* Hundreds of flecks a pixel or two wide come off the veil, coast away, sink a
//!   little and wander. Most are too dim to see at any moment, and those aren't painted at all. Once
//!   off the veil they move and turn on their own: a pulse in the veil pushes those near it out the
//!   way it is going, and they coast on when the veil swings back (see [`Glitter`]).
//! - *The sky* has a color for each corner. It follows the month and the time of day: near black at
//!   the bottom at night, and warm at dawn and dusk, when the veil is brightest. In the close view one
//!   corner is always dark.
//!
//! It shares its clock ([`LinesScene`]), its lens ([`View`]) and its painting tools with Lines and
//! Ribbons (see [`crate::lines`] and [`crate::silk`]).
//!
//! **The music.** Louder music makes the veil swell, glow and move faster, each frequency band sends
//! a ripple along it (see [`Strings`]) that pushes the glitter out, and treble makes the glitter
//! sparkle.

use crate::lava_lamp::mix;
use crate::lines::{
	FRICTION, LinesScene, View, circle, coasted, daylight, defocus, flake_angle, life_envelope,
	shimmer, twilight, unit, wandered,
};
use crate::silk::{Point3, Strings, dot, facing, minus, paint_strip, spot, unit_long};
use crate::valleys::{lerp, smoothstep};

use gpui::{
	Bounds, BoxShadow, ContentMask, Corners, Hsla, Pixels, Rgba, Window, fill, hsla,
	linear_color_stop, linear_gradient, point, px, white,
};

/// The veil is worked out at this many steps across its width and along its length, and painted
/// in pieces this many steps long. A piece must be an even number of steps (see
/// [`paint_strip`]).
const ROWS: usize = 120;
const COLUMNS: usize = 72;
const PIECE: usize = 6;
const _: () = assert!(COLUMNS.is_multiple_of(PIECE) && PIECE.is_multiple_of(2));
/// How long the camera stays close, how long it stays back, and how long it glides between the two
/// (seconds of scene time).
const CLOSE_TIME: f32 = 50.0;
const BACK_TIME: f32 = 30.0;
const GLIDE_TIME: f32 = 9.0;
/// How much faster everything moves in the close view (0.8 is 80% faster).
const FASTER: f32 = 0.8;
/// How far away the middle of the veil is (world units), and how strongly it comes nearer from left
/// to right, seen from back and from close by.
const DISTANCE: (f32, f32) = (4.0, 2.75);
const APPROACH: (f32, f32) = (0.27, 0.50);
/// How steeply it climbs from left to right in the close view.
const CLIMB: f32 = 0.16;
/// How far past the edges of the view the veil's ends reach (1 would stop right at them).
const REACH: f32 = 1.4;
/// How wide the veil is (world units).
const WIDTH: f32 = 1.25;
/// How far a band of music moves the veil at most (world units).
const LIFT: f32 = 0.3;
/// How visible the veil is seen face on, how much more in its rim, in its narrow sheen and in the
/// soft light round that, and where the music lifts it.
const FACE_ON: f32 = 0.045;
const RIM: f32 = 0.70;
const SHEEN: f32 = 0.50;
const SOFT_SHEEN: f32 = 0.15;
const LIT_BY_MUSIC: f32 = 0.14;
/// How squarely the veil faces us in the middle of its rim and of its sheen (0 seen from the side to
/// 1 face on), and how far either side of there each of the lights reaches.
const RIM_AT: f32 = 0.05;
const RIM_REACH: f32 = 0.08;
const SHEEN_AT: f32 = 0.52;
const SHEEN_REACH: f32 = 0.045;
const SOFT_REACH: f32 = 0.24;
/// How much brighter the veil is at dawn and dusk.
const TWILIGHT_VEIL: f32 = 0.35;
/// The most any one strip covers what is behind it.
const MAX_COVER: f32 = 0.88;
/// How much brighter and dimmer than the rest a stripe can be (0.8 is up to 80%), and how wide the
/// stripes are on screen (pixels) when they start to show and when they show fully.
const STRIPES: f32 = 0.8;
const STRIPES_SHOW: (f32, f32) = (1.3, 3.6);
/// How many strips are painted as one where they are too narrow for their stripes to show. Finer ones
/// than the pixels would leave a false pattern (moiré).
const BUNDLE: usize = 3;
const _: () = assert!(ROWS.is_multiple_of(BUNDLE));
/// How much the veil and the glitter take on the color of the sky (0 is pure white).
const VEIL_TINT: f32 = 0.1;

/// How many flecks of glitter there are. Only the few catching the light are painted.
const FLECKS: usize = 1000;
/// The shortest and longest a fleck lives (seconds).
const LIFE: (f32, f32) = (4.0, 9.0);
/// How far from the veil a fleck can start, the speed it leaves at, and the speeds it drifts
/// along and sinks at (world units, and world units per second).
const START_SPREAD: f32 = 0.12;
const THROW: f32 = 0.3;
const DRIFT: f32 = 0.035;
const SINK: f32 = 0.012;
/// How fast a pulse throws a fleck off, for each world unit the veil moves (per second); from how far
/// away it still does (world units); how far to the sides flecks scatter (0 would send them all
/// straight along the pulse); and how much faster they spin for it (radians per world unit a second).
const PUSH: f32 = 4.5;
const PUSH_REACH: f32 = 0.35;
const SCATTER: f32 = 0.6;
const PUSH_SPIN: f32 = 5.0;
/// Flecks never come closer to the camera than this (world units).
const NEAREST: f32 = 1.0;
/// After a gap this long (seconds), such as while another visualizer was showing, the glitter starts
/// afresh.
const LONG_GAP: f32 = 1.0;
/// How far flecks stray at random, compared with the glitter of Lines (which measures in shares
/// of the view, so this also turns that into world units).
const STRAY: f32 = 4.0;
/// A fleck's width three units away, in a band 900 pixels high, and the smallest it is painted
/// (pixels).
const FLECK_SIZE: f32 = 3.4;
const MIN_FLECK: f32 = 1.3;
/// How briefly a fleck flashes (higher is briefer), and how visible it is between flashes.
const FLASH_SHARPNESS: i32 = 40;
const FLECK_DIM: f32 = 0.1;
/// How much treble brightens the flecks between their flashes.
const SPARKLE: f32 = 0.35;
/// Flecks fainter than this aren't painted.
const TOO_DIM: f32 = 0.02;
/// From this brightness a fleck also gets a soft halo, this many times its own width.
const HALO_FROM: f32 = 0.45;
const HALO_SIZE: f32 = 3.0;

/// The glare is worked out on a grid of this many squares, which reaches this far past each side of
/// the band (a share of its size), as light just outside it spills in too.
const GLARE_COLUMNS: usize = 72;
const GLARE_ROWS: usize = 44;
const GLARE_MARGIN: f32 = 0.2;
/// How bright the veil has to be to spill light, and how strong the near and the wide glare are, each
/// seen from back and from close by.
const SPILLS_ABOVE: (f32, f32) = (0.16, 0.07);
const NEAR_GLARE: (f32, f32) = (0.55, 1.1);
const WIDE_GLARE: (f32, f32) = (0.55, 1.5);
/// How much stronger loud music makes the glare.
const LOUD_GLARE: f32 = 0.6;
/// The most the glare can whiten the sky.
const MOST_GLARE: f32 = 0.75;
/// The sky and its glare are painted together, as this many upright strips cut into this many
/// pieces.
const SKY_COLUMNS: usize = 320;
const SKY_ROWS: usize = 20;

/// The sky by day for every month, January first: the color at the top and at the bottom, each
/// as (hue in degrees, saturation, lightness). Silver, gold, fresh green, pink, green, lavender,
/// teal, blue, purple, amber, brown and red.
const MONTH_SKIES: [[(f32, f32, f32); 2]; 12] = [
	[(215.0, 0.08, 0.56), (215.0, 0.1, 0.36)],
	[(44.0, 0.8, 0.42), (52.0, 0.75, 0.3)],
	[(84.0, 0.65, 0.36), (100.0, 0.65, 0.23)],
	[(345.0, 0.5, 0.58), (338.0, 0.62, 0.42)],
	[(128.0, 0.65, 0.27), (118.0, 0.7, 0.16)],
	[(286.0, 0.45, 0.54), (258.0, 0.48, 0.4)],
	[(176.0, 0.75, 0.36), (182.0, 0.8, 0.26)],
	[(226.0, 0.85, 0.22), (196.0, 0.8, 0.4)],
	[(296.0, 0.5, 0.42), (282.0, 0.55, 0.28)],
	[(36.0, 0.88, 0.42), (46.0, 0.9, 0.3)],
	[(28.0, 0.55, 0.22), (34.0, 0.45, 0.3)],
	[(8.0, 0.72, 0.44), (4.0, 0.75, 0.28)],
];
/// How light the top of the sky is at night compared with by day, and how light and colorful
/// the bottom is then.
const NIGHT_TOP: f32 = 0.6;
const NIGHT_BOTTOM: (f32, f32) = (0.4, 0.03);

/// The warm light low in the sky at dawn and at dusk (hue in degrees, saturation, lightness), and how
/// strongly it shows.
const DAWN: (f32, f32, f32) = (350.0, 0.62, 0.64);
const DUSK: (f32, f32, f32) = (24.0, 0.88, 0.52);
const WARMTH: f32 = 0.7;
/// In the close view: how dark the dark corner is, how much lighter the one opposite, how much duller
/// the top left, and how far round the color wheel (degrees) the bottom right is.
const DARK_CORNER: f32 = 0.10;
const LIGHT_CORNER: f32 = 0.28;
const DULL_CORNER: f32 = 0.72;
const TURNED_CORNER: f32 = 34.0;

/// The sky's colors at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sky {
	top: Hsla,
	bottom: Hsla,
	/// The color low in the sky on the right, warm at dawn and dusk.
	low: Hsla,
	/// How much it is dawn or dusk (0 to 1).
	twilight: f32,
}

/// `(hue in degrees, saturation, lightness)` as a color.
fn color((hue, saturation, light): (f32, f32, f32)) -> Hsla {
	hsla(hue / 360.0, saturation, light, 1.0)
}

impl Sky {
	/// The sky in `month` (1 to 12; anything else counts as the nearest month) at `hour` (local time,
	/// 0 up to 24) on `day` of the year (0 on 1 January).
	pub fn new(month: u8, hour: f32, day: f32) -> Self {
		let [top, bottom] = MONTH_SKIES[usize::from(month.clamp(1, 12)) - 1];
		let light = daylight(hour, day);
		let night_top = color((top.0, top.1, top.2 * NIGHT_TOP));
		let night_bottom = color((top.0, NIGHT_BOTTOM.0, NIGHT_BOTTOM.1));
		let bottom = mix(night_bottom, color(bottom), light);
		let twilight = twilight(light);
		let warm = color(if hour < 12.0 { DAWN } else { DUSK });
		Sky {
			top: mix(night_top, color(top), light),
			bottom,
			low: mix(bottom, warm, WARMTH * twilight),
			twilight,
		}
	}

	/// The color of the veil and its glow: white with a little of the sky in it.
	fn veil(self) -> Hsla {
		mix(white(), self.top, VEIL_TINT)
	}

	/// How bright the veil is, compared with by day and at night.
	fn veil_light(self) -> f32 {
		1.0 + TWILIGHT_VEIL * self.twilight
	}

	/// The colors of the corners, seen from as `close` as that (see [`closeness`]): top left, top
	/// right, bottom left and bottom right.
	fn corners(self, close: f32) -> [Rgba; 4] {
		let black = hsla(self.top.h, 0.5, 0.0, 1.0);
		let turned = Hsla {
			h: (self.low.h + TURNED_CORNER / 360.0).fract(),
			..self.low
		};
		let back = [
			self.top,
			self.top,
			mix(self.bottom, self.low, 0.35),
			self.low,
		];
		let near = [
			mix(black, self.top, DULL_CORNER),
			mix(self.top, white(), LIGHT_CORNER),
			mix(black, self.bottom, DARK_CORNER),
			// Its own color at noon and at night; the warm light needs no turning.
			mix(turned, self.low, self.twilight),
		];
		std::array::from_fn(|k| mix(back[k], near[k], close).to_rgb())
	}
}

/// How far the camera has moved in from the wide view (0) to the close one (1) at `time` (seconds of
/// scene time).
fn closeness(time: f32) -> f32 {
	let into = time.rem_euclid(ROUND);
	if into < CLOSE_TIME {
		1.0
	} else if into < CLOSE_TIME + GLIDE_TIME {
		1.0 - smoothstep(0.0, GLIDE_TIME, into - CLOSE_TIME)
	} else {
		smoothstep(ROUND - GLIDE_TIME, ROUND, into)
	}
}

/// How long it takes to go from the close view to the wide one and back.
const ROUND: f32 = CLOSE_TIME + BACK_TIME + 2.0 * GLIDE_TIME;

/// How far the veil's own clock has got at `time`: it runs faster the closer the camera is.
///
/// Its speed is `1 + FASTER * closeness`, so this is that speed added up since the start (its
/// *integral*). Multiplying the time by the speed instead would make the veil race and run
/// backwards whenever the speed changes.
fn veil_time(time: f32) -> f32 {
	let rounds = (time / ROUND).floor();
	let into = time - rounds * ROUND;
	// `smoothstep` added up from its start to `share` of the way through a glide.
	let glided = |share: f32| GLIDE_TIME * (share.powi(3) - share.powi(4) / 2.0);
	let away = ((into - CLOSE_TIME) / GLIDE_TIME).clamp(0.0, 1.0);
	let home = ((into - ROUND + GLIDE_TIME) / GLIDE_TIME).clamp(0.0, 1.0);
	let close = into.min(CLOSE_TIME) + away * GLIDE_TIME - glided(away) + glided(home);
	let each_round = CLOSE_TIME + GLIDE_TIME;
	time + FASTER * (rounds * each_round + close)
}

/// What everything in the picture needs to place itself.
#[derive(Debug, Clone, Copy)]
struct Shot {
	/// The lens. Its time is the veil's (see [`veil_time`]).
	view: View,
	/// How close the camera is (see [`closeness`]).
	close: f32,
}

impl Shot {
	/// The shot of `scene` in a band of the given place and size (pixels).
	fn new(left: f32, top: f32, width: f32, height: f32, scene: &LinesScene) -> Self {
		let mut view = View::for_band(left, top, width, height, scene);
		let close = closeness(view.time);
		view.time = veil_time(view.time);
		Shot { view, close }
	}

	/// The value for this shot of something that is `back` in the wide view and `near` in the close.
	fn between(&self, (back, near): (f32, f32)) -> f32 {
		lerp(back, near, self.close)
	}
}

/// How far away the veil is on average at `side` (-1 at the left edge of the view to 1 at the right),
/// for how close the camera is.
fn distance(side: f32, shot: &Shot) -> f32 {
	shot.between(DISTANCE) * (-shot.between(APPROACH) * side).exp()
}

/// Where the veil is at `along` (0 at its left end to 1 at its right) and `across` (0 at one edge
/// to 1 at the other), moved up by `lift` (world units).
///
/// Every part of its movement is a few slow waves of unrelated lengths and speeds added up, so
/// it never visibly repeats.
fn place(along: f32, across: f32, lift: f32, shot: &Shot) -> Point3 {
	let view = &shot.view;
	let time = view.time;
	let side = REACH * (2.0 * along - 1.0);
	// Wide windows show more waves instead of the same ones stretched flat.
	let a = side * view.frame.waves;
	let q = across - 0.5;
	// It comes out of the distance on the left and passes close by on the right.
	let depth = distance(side, shot) * (1.0 + 0.08 * (1.7 * a + 0.16 * time).sin());
	let swell = 0.85 + 0.3 * view.energy;
	let path = swell
		* view.frame.rise
		* (0.26 * (1.55 * a - 0.17 * time + 0.4).sin()
			+ 0.13 * (2.7 * a + 0.23 * time + 2.0).sin()
			+ shot.close * CLIMB * side)
		- 0.06;
	// How far it is turned out of lying flat (radians).
	let turn =
		0.55 + 0.95 * (1.3 * a - 0.13 * time + 1.1).sin() + 0.45 * (2.5 * a + 0.19 * time).sin();
	// Its cross-section isn't straight: it bows one way and then the other along the veil, with a
	// smaller ripple on top.
	let bow = 0.24 * (1.1 * a + 0.15 * time + 0.7).sin() * (1.0 - 4.0 * q * q)
		+ 0.07 * (6.0 * q + 2.1 * a - 0.29 * time).sin();
	let (sin, cos) = turn.sin_cos();
	let up = (WIDTH * q * sin + bow * cos) * view.frame.size;
	// A flat strip's larger veil is only larger up and down, or it would bulge at the camera.
	let away = (WIDTH * q * cos - bow * sin) * view.frame.size.min(1.0);
	// Where the veil passes close by it is squeezed in depth, or it would run into the camera.
	let ahead = depth + 0.8 * away * (depth / 3.0).min(1.0);
	[
		// Measured at its final distance, so its ends always stay outside the view.
		side * view.half_width * ahead,
		path * view.half_height * depth + up + lift * view.frame.size,
		ahead,
	]
}

/// How visible the veil is where it faces us as `squarely` as that (0 seen from the side to 1 face
/// on), and how much of that its stripes carry.
fn light_on(squarely: f32) -> (f32, f32) {
	let bump = |middle: f32, reach: f32| (-((squarely - middle) / reach).powi(2)).exp();
	// Up quickly to the rim, and away again more slowly.
	let rim = smoothstep(0.0, RIM_AT, squarely) * (-(squarely - RIM_AT).max(0.0) / RIM_REACH).exp();
	let striped =
		SHEEN * bump(SHEEN_AT, SHEEN_REACH) + SOFT_SHEEN * bump(SHEEN_AT, SOFT_REACH) + FACE_ON;
	(RIM * rim + striped, striped)
}

/// A place on the veil worked out for this frame.
#[derive(Debug, Clone, Copy)]
struct Knot {
	x: f32,
	y: f32,
	/// How visible it is, and how much of that its stripes carry.
	cover: f32,
	striped: f32,
}

/// The whole veil for this frame, as `bright` as that: [`ROWS`] + 1 rows of [`COLUMNS`] + 1 places, left to right.
fn knots(shot: &Shot, strings: &Strings, bright: f32) -> Vec<Vec<Knot>> {
	let view = &shot.view;
	// Every place, and how far the music has moved it.
	let grid: Vec<Vec<(Point3, f32)>> = (0..=ROWS)
		.map(|row| {
			let across = row as f32 / ROWS as f32;
			let places = (0..=COLUMNS).map(|column| {
				let along = column as f32 / COLUMNS as f32;
				let heard = view.energy * strings.at(across, along);
				(place(along, across, LIFT * heard, shot), heard)
			});
			places.collect()
		})
		.collect();
	let knot = |row: usize, column: usize| {
		let (place, heard) = grid[row][column];
		// What is square to both directions along the surface is the way it faces.
		let left = grid[row][column.saturating_sub(1)].0;
		let right = grid[row][(column + 1).min(COLUMNS)].0;
		let front = grid[row.saturating_sub(1)][column].0;
		let back = grid[(row + 1).min(ROWS)][column].0;
		let faces = facing(minus(right, left), minus(back, front));
		let (x, y) = view.on_screen(place);
		let squarely = dot(faces, view.towards_camera(place)).abs().min(1.0);
		let (cover, striped) = light_on(squarely);
		let lit = LIT_BY_MUSIC * heard.max(0.0);
		Knot {
			x,
			y,
			cover: bright * (cover + lit),
			striped: bright * (striped + lit),
		}
	};
	(0..=ROWS)
		.map(|row| (0..=COLUMNS).map(|column| knot(row, column)).collect())
		.collect()
}

/// The light spilling from the bright parts of the veil, on a grid over the band and a little past it.
struct Glare {
	left: f32,
	top: f32,
	/// How big a square is (pixels).
	square: (f32, f32),
	light: Vec<f32>,
}

impl Glare {
	/// The glare of the veil at `knots`, for a band of the given place and size (pixels).
	fn new(shot: &Shot, knots: &[Vec<Knot>], (left, top): (f32, f32), size: (f32, f32)) -> Self {
		let reach = 1.0 + 2.0 * GLARE_MARGIN;
		let square = (
			reach * size.0 / GLARE_COLUMNS as f32,
			reach * size.1 / GLARE_ROWS as f32,
		);
		let (left, top) = (left - GLARE_MARGIN * size.0, top - GLARE_MARGIN * size.1);
		let mut spilt = vec![0.0; GLARE_COLUMNS * GLARE_ROWS];
		let above = shot.between(SPILLS_ABOVE);
		for rows in knots.windows(2) {
			for (this, next) in rows[0].windows(2).zip(&rows[1]) {
				let (knot, beside) = (this[0], this[1]);
				let light = knot.cover - above;
				let (x, y) = ((knot.x - left) / square.0, (knot.y - top) / square.1);
				let inside =
					x >= 0.0 && y >= 0.0 && x < GLARE_COLUMNS as f32 && y < GLARE_ROWS as f32;
				if light <= 0.0 || !inside {
					continue;
				}
				// How much of the square the patch of veil from here to its neighbors fills.
				let along = (beside.x - knot.x, beside.y - knot.y);
				let across = (next.x - knot.x, next.y - knot.y);
				let patch = (along.0 * across.1 - along.1 * across.0).abs();
				let fills = (patch / (square.0 * square.1)).min(1.0);
				spilt[y as usize * GLARE_COLUMNS + x as usize] += light * fills;
			}
		}
		let near = spread(&spread(&spilt, 1), 2);
		let wide = spread(&spread(&near, 5), 6);
		let loud = 1.0 + LOUD_GLARE * shot.view.energy;
		let (near_strength, wide_strength) = (
			loud * shot.between(NEAR_GLARE),
			loud * shot.between(WIDE_GLARE),
		);
		let light = near
			.iter()
			.zip(&wide)
			.map(|(near, wide)| near_strength * near + wide_strength * wide)
			// Squeezed towards the most it may be, so it never flattens off.
			.map(|light| MOST_GLARE * (1.0 - (-light / MOST_GLARE).exp()))
			.collect();
		Glare {
			left,
			top,
			square,
			light,
		}
	}

	/// How strong it is at `(x, y)` on screen (0 to 1), blended between the squares' middles.
	fn at(&self, x: f32, y: f32) -> f32 {
		let place = |from: f32, square: f32, count: usize, at: f32| {
			((at - from) / square - 0.5).clamp(0.0, (count - 1) as f32 - 0.001)
		};
		let x = place(self.left, self.square.0, GLARE_COLUMNS, x);
		let y = place(self.top, self.square.1, GLARE_ROWS, y);
		let first = y as usize * GLARE_COLUMNS + x as usize;
		let row = |first: usize| lerp(self.light[first], self.light[first + 1], x.fract());
		lerp(row(first), row(first + GLARE_COLUMNS), y.fract())
	}
}

/// `light` on the grid of a [`Glare`], each square's spread evenly over those up to `reach` away.
fn spread(light: &[f32], reach: usize) -> Vec<f32> {
	let along = |light: &[f32], count: usize, stride: usize| -> Vec<f32> {
		(0..light.len())
			.map(|square| {
				let at = square / stride % count;
				let first = square - at * stride;
				let near = at.saturating_sub(reach)..=(at + reach).min(count - 1);
				let sum: f32 = near.map(|k| light[first + k * stride]).sum();
				sum / (2 * reach + 1) as f32
			})
			.collect()
	};
	along(&along(light, GLARE_COLUMNS, 1), GLARE_ROWS, GLARE_COLUMNS)
}

/// Paint `scene` into `bounds`: the `sky` with the veil's glare in it, then the veil, then its
/// `glitter`, moved on to this moment. Without `glitter` there are no flecks.
pub fn paint_new_lines(
	bounds: Bounds<Pixels>,
	scene: &LinesScene,
	sky: Sky,
	glitter: Option<&mut Glitter>,
	window: &mut Window,
) {
	let width = f32::from(bounds.size.width);
	let height = f32::from(bounds.size.height);
	if width <= 0.0 || height <= 0.0 {
		return;
	}
	let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
	let shot = Shot::new(left, top, width, height, scene);
	let knots = knots(&shot, scene.strings(), sky.veil_light());
	let glare = Glare::new(&shot, &knots, (left, top), (width, height));
	// The veil's ends are outside the band, so clip it.
	window.with_content_mask(Some(ContentMask { bounds }), |window| {
		window.paint_layer(|window| {
			paint_sky(bounds, sky.corners(shot.close), sky.veil(), &glare, window);
		});
		paint_veil(&shot, &knots, sky.veil(), window);
		let Some(glitter) = glitter else {
			return;
		};
		glitter.move_on(&shot, scene);
		let sparkle = SPARKLE * scene.strings().sparkle() * shot.view.energy;
		// In a layer of its own, so GPUI doesn't mix the glitter in between the veil's paths (see
		// `paint_lines`).
		window.paint_layer(|window| {
			for fleck in glitter.flecks(sparkle, &shot) {
				paint_fleck(fleck, sky.veil(), window);
			}
		});
	});
}

/// Paint the sky between the colors of its `corners` (see [`Sky::corners`]), whitened by the `glare`
/// in the color `light`.
///
/// GPUI's gradients have two colors only, so it is painted as pieces side by side, each fading from
/// the color at its top to the one at its bottom. Every spot is painted once: see-through layers
/// would leave rings.
fn paint_sky(
	bounds: Bounds<Pixels>,
	corners: [Rgba; 4],
	light: Hsla,
	glare: &Glare,
	window: &mut Window,
) {
	let light = light.to_rgb();
	let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
	let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
	let scale = window.scale_factor();
	// Pieces end on whole pixels of the screen, so no gaps show between them.
	let whole = |place: f32| (place * scale).round() / scale;
	let shade = |x: f32, y: f32| -> Rgba {
		let (across, down) = ((x - left) / width, (y - top) / height);
		let glare = glare.at(x, y);
		let part = |part: fn(Rgba) -> f32| {
			let above = lerp(part(corners[0]), part(corners[1]), across);
			let below = lerp(part(corners[2]), part(corners[3]), across);
			lerp(lerp(above, below, down), part(light), glare)
		};
		Rgba {
			r: part(|color| color.r),
			g: part(|color| color.g),
			b: part(|color| color.b),
			a: 1.0,
		}
	};
	for column in 0..SKY_COLUMNS {
		let edge = |k: usize| left + width * k as f32 / SKY_COLUMNS as f32;
		let (from, to) = (edge(column), edge(column + 1));
		let middle = (from + to) / 2.0;
		for row in 0..SKY_ROWS {
			let edge = |k: usize| whole(top + height * k as f32 / SKY_ROWS as f32);
			let (above, below) = (edge(row), edge(row + 1));
			let piece = Bounds::from_corners(
				point(px(whole(from)), px(above)),
				point(px(whole(to)), px(below)),
			);
			// An angle of 180 runs a gradient downwards.
			let fade = linear_gradient(
				180.0,
				linear_color_stop(shade(middle, above), 0.0),
				linear_color_stop(shade(middle, below), 1.0),
			);
			window.paint_quad(fill(piece, fade));
		}
	}
}

/// Paint the veil, strip by strip. Each strip is one of its stripes, or a few of them where they are
/// too narrow to tell apart.
fn paint_veil(shot: &Shot, knots: &[Vec<Knot>], color: Hsla, window: &mut Window) {
	let scale = window.scale_factor();
	// How wide the stripe below `row` is on screen (pixels of the screen).
	let wide = |row: usize, column: usize| {
		let (a, b) = (knots[row][column], knots[row + 1][column]);
		scale * (a.x - b.x).hypot(a.y - b.y)
	};
	for bundle in (0..ROWS).step_by(BUNDLE) {
		for from in (0..COLUMNS).step_by(PIECE) {
			let to = from + PIECE;
			let narrow = (bundle..bundle + BUNDLE)
				.all(|row| wide(row, from).max(wide(row, to)) < STRIPES_SHOW.0);
			let rows = if narrow { BUNDLE } else { 1 };
			for row in (bundle..bundle + BUNDLE).step_by(rows) {
				let (this, next) = (&knots[row], &knots[row + rows]);
				let first = this[from].x.min(next[from].x);
				let last = this[to].x.max(next[to].x);
				if !shot.view.shows(first, last) {
					continue;
				}
				let shade = |column: usize| {
					let shows = smoothstep(STRIPES_SHOW.0, STRIPES_SHOW.1, wide(row, column));
					let light = strip_light(row, this[column], next[column], shows);
					color.opacity(light)
				};
				let edge = |row: &[Knot]| row[from..=to].iter().map(|k| spot(k.x, k.y)).collect();
				paint_strip(edge(this), edge(next), (shade(from), shade(to)), window);
			}
		}
	}
}

/// How much the strip below `row`, between the knots `a` and `b`, covers what is behind it, with its
/// stripe showing as much as `shows` (0 to 1).
fn strip_light(row: usize, a: Knot, b: Knot, shows: f32) -> f32 {
	let across = (row as f32 + 0.5) / ROWS as f32;
	// The veil thins out towards both edges, but not to nothing.
	let edges = smoothstep(0.0, 0.1, across) * smoothstep(0.0, 0.1, 1.0 - across);
	let strength = 0.25 + 0.75 * edges;
	let light = (a.cover + b.cover) / 2.0;
	let striped = (a.striped + b.striped) / 2.0;
	(strength * (light + striped * shows * stripe(row))).clamp(0.0, MAX_COVER)
}

/// How much brighter (above 0) or dimmer than the rest of the veil its stripe number `row` is, at
/// most [`STRIPES`]: light and dark by turns, no two quite alike.
fn stripe(row: usize) -> f32 {
	let side = if row.is_multiple_of(2) { 1.0 } else { -1.0 };
	STRIPES * side * (0.35 + 0.65 * unit(row as u32))
}

/// One fleck of glitter, worked out for this frame.
#[derive(Debug, Clone, Copy)]
struct Fleck {
	x: f32,
	y: f32,
	size: f32,
	/// How visible it is (0 to 1).
	alpha: f32,
	/// Where its color is round the rainbow (0 to 1), which only tints it faintly.
	hue: f32,
}

/// One flake of glitter in the 3D world, which moves and turns on its own from frame to frame.
#[derive(Debug, Clone, Copy)]
struct Flake {
	/// Picks this life's random numbers.
	seed: u32,
	/// How long it lives, and how long it has lived (seconds).
	life: f32,
	age: f32,
	/// Where it is, apart from its drifting (see [`Flake::drifted`]), and how fast it moves (world
	/// units per second).
	place: Point3,
	speed: Point3,
	/// How far pulses have turned it, on top of its own tumbling (radians).
	turned: f32,
	/// How far the music had moved the veil beside it in the last frame (see [`Strings::at`]).
	heard: f32,
}

impl Flake {
	/// A random number from 0 to 1, the same for number `k` all through this life.
	fn random(&self, k: u32) -> f32 {
		unit(self.seed.wrapping_add(k))
	}

	/// The same, but evenly from -1 to 1.
	fn either(&self, k: u32) -> f32 {
		2.0 * self.random(k) - 1.0
	}

	/// Flake `i` in its life number `lives`, `age` seconds into it, near the veil in `shot`.
	fn new(i: usize, lives: u32, age: f32, shot: &Shot, strings: &Strings) -> Self {
		let seed = lives
			.wrapping_mul(FLECKS as u32)
			.wrapping_add(i as u32)
			.wrapping_mul(16);
		let mut flake = Flake {
			seed,
			life: lifetime(i),
			age,
			place: [0.0; 3],
			speed: [0.0; 3],
			turned: 0.0,
			heard: 0.0,
		};
		let (along, across) = (flake.random(0), flake.random(1));
		flake.heard = shot.view.energy * strings.at(across, along);
		let veil = place(along, across, LIFT * flake.heard, shot);
		// Thrown off in any direction, slowing down in the air.
		let away = unit_long([flake.either(2), flake.either(3), flake.either(4)]);
		let throw = THROW * flake.random(6);
		let gone = START_SPREAD * flake.random(5) + throw * coasted(age);
		let speed = throw * (-FRICTION * age).exp();
		flake.place = std::array::from_fn(|k| veil[k] + gone * away[k]);
		flake.speed = away.map(|part| speed * part);
		flake
	}

	/// Keep its place in the picture while the camera moves in or out, from the shot `before` to
	/// `now`. That is drawn by moving the veil, so the glitter has to come along.
	fn follow_camera(&mut self, before: &Shot, now: &Shot) {
		let [x, y, depth] = self.place;
		let side = x / (now.view.half_width * depth);
		let nearer = distance(side, now) / distance(side, before);
		let climbed = (now.close - before.close) * CLIMB * side * now.view.frame.rise;
		self.place = [
			x * nearer,
			(y + climbed * now.view.half_height * depth) * nearer,
			depth * nearer,
		];
	}

	/// Let the veil push it, if a pulse is passing close by.
	fn feel_pulse(&mut self, shot: &Shot, strings: &Strings) {
		let [x, y, depth] = self.place;
		let side = x / (shot.view.half_width * depth);
		let along = (side / REACH + 1.0) / 2.0;
		let across = self.random(1);
		let heard = shot.view.energy * strings.at(across, along);
		let moved = heard - self.heard;
		self.heard = heard;
		// Only the veil's way out pushes. If its way back pulled as well, the glitter would end up
		// where it began, just following the veil.
		if heard * moved <= 0.0 {
			return;
		}
		let veil = place(along, across, LIFT * heard, shot);
		let gap = (y - veil[1]).hypot(depth - veil[2]);
		let felt = (-(gap / PUSH_REACH).powi(2)).exp();
		// Added up over a pulse this depends only on how far the veil went, not on how many frames
		// were drawn meanwhile.
		let push = PUSH * LIFT * shot.view.frame.size * moved.abs() * felt;
		let out = unit_long([
			SCATTER * self.either(2),
			moved.signum(),
			SCATTER * self.either(4),
		]);
		for (speed, out) in self.speed.iter_mut().zip(out) {
			*speed += push * out;
		}
	}

	/// Coast on for `seconds`, as the air slows it.
	fn coast(&mut self, seconds: f32) {
		let slowed = (-FRICTION * seconds).exp();
		let [x, y, z] = self.speed;
		self.turned += PUSH_SPIN * x.hypot(y).hypot(z) * seconds;
		for (place, speed) in self.place.iter_mut().zip(&mut self.speed) {
			*place += *speed * coasted(seconds);
			*speed *= slowed;
		}
		self.place[2] = self.place[2].max(NEAREST);
		self.age += seconds;
	}

	/// Where it is with its drifting, sinking and wandering added.
	fn drifted(&self) -> Point3 {
		let [x, y, depth] = self.place;
		let stray = |first: u32| STRAY * wandered(self.age, |swing| self.random(first + swing));
		[
			x + DRIFT * self.age + stray(7),
			y - SINK * self.age + stray(11),
			depth,
		]
	}
}

/// How long flake `i` lives each time (seconds).
fn lifetime(i: usize) -> f32 {
	lerp(LIFE.0, LIFE.1, unit(0x5000_0000 ^ i as u32))
}

/// The glitter. The veil is worked out afresh for every frame from the time and the music, but this
/// is remembered from one frame to the next, so a push can go on after the pulse that gave it.
#[derive(Debug, Default)]
pub struct Glitter {
	flakes: Vec<Flake>,
	/// How many flakes have been born, so every life gets new random numbers.
	lives: u32,
	/// The scene's clock and the shot when it last moved on, or `None` before the first frame.
	last: Option<(f64, Shot)>,
}

impl Glitter {
	/// Move everything on to the moment of `scene`, seen in `shot`.
	fn move_on(&mut self, shot: &Shot, scene: &LinesScene) {
		let now = scene.clock();
		let strings = scene.strings();
		match self.last.replace((now, *shot)) {
			Some((then, before))
				if ((now - then) as f32) < LONG_GAP
					// This changes with the shape of the band, and the veil with it.
					&& before.view.half_width == shot.view.half_width =>
			{
				let seconds = (now - then) as f32;
				for (i, flake) in self.flakes.iter_mut().enumerate() {
					flake.follow_camera(&before, shot);
					flake.feel_pulse(shot, strings);
					flake.coast(seconds);
					if flake.age >= flake.life {
						self.lives = self.lives.wrapping_add(1);
						*flake = Flake::new(i, self.lives, 0.0, shot, strings);
					}
				}
			}
			_ => self.scatter(shot, strings),
		}
	}

	/// Put every flake back near the veil. The random numbers don't change, so the glitter doesn't
	/// flicker while the window is being resized.
	fn scatter(&mut self, shot: &Shot, strings: &Strings) {
		self.lives = 0;
		self.flakes = (0..FLECKS)
			.map(|i| {
				// Each is part-way through its life, so they don't all disappear together.
				let age = lifetime(i) * unit(0x6000_0000 ^ i as u32);
				Flake::new(i, 0, age, shot, strings)
			})
			.collect();
	}

	/// The flakes bright enough to see, with the treble at `sparkle`.
	fn flecks(&self, sparkle: f32, shot: &Shot) -> impl Iterator<Item = Fleck> {
		let clock = self.last.map_or(0.0, |(clock, _)| clock as f32);
		let flakes = self.flakes.iter().enumerate();
		flakes.filter_map(move |(i, flake)| fleck(i, flake, clock, sparkle, shot))
	}
}

/// Flake `i` as it looks when the glitter's clock is at `clock`, with the treble at `sparkle`, or
/// `None` when it is too dim to see.
fn fleck(i: usize, flake: &Flake, clock: f32, sparkle: f32, shot: &Shot) -> Option<Fleck> {
	let view = &shot.view;
	let angle = flake_angle(i, clock) + flake.turned;
	let flash = angle.cos().abs().powi(FLASH_SHARPNESS);
	let place = flake.drifted();
	let depth = place[2];
	let soft = defocus(depth);
	let alive = life_envelope(flake.age / flake.life);
	// Out of focus, the same light is spread over a wider spot.
	let alpha = alive * (FLECK_DIM + sparkle + flash).min(1.0) * (1.0 - 0.6 * soft);
	if alpha < TOO_DIM {
		return None;
	}
	let (x, y) = view.on_screen(place);
	let size = FLECK_SIZE * view.frame.pixels.clamp(0.5, 2.0) * 3.0 / depth.max(1.0);
	Some(Fleck {
		x,
		y,
		size: (size * (1.0 + 0.6 * flash + soft)).max(MIN_FLECK),
		alpha,
		hue: shimmer(i, clock),
	})
}

/// Paint one fleck as a tiny disc, with a soft halo while it flashes.
fn paint_fleck(fleck: Fleck, color: Hsla, window: &mut Window) {
	let color = mix(color, hsla(fleck.hue, 0.8, 0.8, 1.0), 0.25);
	let disc = circle(fleck.x, fleck.y, fleck.size);
	let corners = px(fleck.size / 2.0);
	if fleck.alpha > HALO_FROM {
		let strength = (fleck.alpha - HALO_FROM) / (1.0 - HALO_FROM);
		let halo = BoxShadow {
			color: color.opacity(0.7 * strength),
			offset: point(px(0.0), px(0.0)),
			blur_radius: px(HALO_SIZE * fleck.size),
			spread_radius: px(0.0),
			inset: false,
		};
		window.paint_drop_shadows(disc, Corners::all(corners), &[halo]);
	}
	window.paint_quad(fill(disc, color.opacity(fleck.alpha)).corner_radii(corners));
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::silk::SILK_BANDS;
	use crate::state::Transport;
	use std::time::Duration;

	/// Bands from a tall, narrow one to a flat strip.
	const SHAPES: [(f32, f32); 5] = [
		(600.0, 1400.0),
		(656.0, 550.0),
		(1600.0, 900.0),
		(2000.0, 300.0),
		(2000.0, 120.0),
	];

	/// The scene after `seconds` of loud music.
	fn scene_at(seconds: u64) -> LinesScene {
		let mut scene = LinesScene::default();
		let second = Duration::from_secs(1);
		for _ in 0..seconds {
			scene.advance(second, Transport::Playing, 1.0, &[]);
		}
		scene
	}

	/// `check` a view of every band shape at many moments.
	fn in_every_view(check: impl Fn(&Shot, f32, f32)) {
		for seconds in [0, 5, 23, 37, 45, 60, 200, 333] {
			let scene = scene_at(seconds);
			for (width, height) in SHAPES {
				let shot = Shot::new(0.0, 0.0, width, height, &scene);
				check(&shot, width, height);
			}
		}
	}

	#[test]
	fn the_veil_reaches_past_both_sides_and_stays_in_front_of_the_camera() {
		in_every_view(|shot, width, _| {
			for across in [0.0, 0.25, 0.5, 0.75, 1.0] {
				let (left, _) = shot.view.on_screen(place(0.0, across, 0.0, shot));
				let (right, _) = shot.view.on_screen(place(1.0, across, 0.0, shot));
				assert!(left < 0.0 && right > width, "{left} to {right} of {width}");
				for i in 0..=20 {
					let depth = place(i as f32 / 20.0, across, 0.0, shot)[2];
					assert!(depth > 1.0, "{depth}");
				}
			}
		});
	}

	#[test]
	fn the_middle_of_the_veil_stays_inside_the_band() {
		in_every_view(|shot, _, height| {
			for i in 4..=16 {
				let (_, y) = shot.view.on_screen(place(i as f32 / 20.0, 0.5, 0.0, shot));
				assert!(y > 0.0 && y < height, "{y} of {height}");
			}
		});
	}

	#[test]
	fn the_veil_has_a_rim_and_a_sheen_with_dimmer_places_between() {
		let light = |squarely: f32| light_on(squarely).0;
		assert!(
			light(RIM_AT) > 8.0 * light(1.0),
			"face on it is nearly clear"
		);
		assert!(
			light(RIM_AT) > 3.0 * light(0.0),
			"seen exactly from the side it is dim"
		);
		assert!(light(SHEEN_AT) > 2.0 * light(0.30));
		assert!(light(SHEEN_AT) > 2.0 * light(0.75));
		// The stripes never carry more light than there is.
		assert!(
			(0..=100)
				.map(|k| light_on(k as f32 / 100.0))
				.all(|(all, striped)| striped <= all)
		);
	}

	#[test]
	fn the_camera_starts_close_goes_back_and_returns() {
		assert_eq!(closeness(0.0), 1.0);
		assert_eq!(closeness(CLOSE_TIME + GLIDE_TIME + 1.0), 0.0);
		assert_eq!(closeness(ROUND), 1.0);
		for step in 0..3000 {
			let time = step as f32 * 0.1;
			assert!((closeness(time + 0.1) - closeness(time)).abs() < 0.02);
		}
	}

	#[test]
	fn the_veils_clock_never_jumps_and_runs_faster_close_by() {
		for step in 0..3000 {
			let time = step as f32 * 0.1;
			let speed = (veil_time(time + 0.1) - veil_time(time)) / 0.1;
			let wanted = 1.0 + FASTER * closeness(time + 0.05);
			assert!(
				(speed - wanted).abs() < 0.02,
				"{speed} at {time}, not {wanted}"
			);
		}
	}

	#[test]
	fn the_glare_is_strongest_close_by_and_where_the_veil_is_bright() {
		let knots = |cover: f32| -> Vec<Vec<Knot>> {
			let knot = |row: usize, column: usize| Knot {
				x: 700.0 + 3.0 * column as f32,
				y: 400.0 + 2.0 * row as f32,
				cover,
				striped: 0.0,
			};
			(0..=ROWS)
				.map(|row| (0..=COLUMNS).map(|column| knot(row, column)).collect())
				.collect()
		};
		let scene = scene_at(1);
		let mut shot = Shot::new(0.0, 0.0, 1600.0, 900.0, &scene);
		let at = |shot: &Shot, cover: f32, x: f32| {
			Glare::new(shot, &knots(cover), (0.0, 0.0), (1600.0, 900.0)).at(x, 500.0)
		};
		let close = at(&shot, 0.6, 800.0);
		assert!(close > 0.1 && close < MOST_GLARE);
		assert!(
			close > 2.0 * at(&shot, 0.6, 1300.0),
			"it fades with distance"
		);
		assert_eq!(at(&shot, 0.01, 800.0), 0.0, "a dim veil spills nothing");
		shot.close = 0.0;
		assert!(at(&shot, 0.6, 800.0) < close);
	}

	/// A wide band's shot of `scene`.
	fn wide_shot(scene: &LinesScene) -> Shot {
		Shot::new(0.0, 0.0, 1600.0, 900.0, scene)
	}

	/// The glitter of `scene`, freshly scattered.
	fn glitter_of(scene: &LinesScene) -> Glitter {
		let mut glitter = Glitter::default();
		glitter.move_on(&wide_shot(scene), scene);
		glitter
	}

	/// Play `frames` frames (60 a second) with every band at `db`, moving the glitter along.
	fn play(scene: &mut LinesScene, glitter: &mut Glitter, frames: usize, db: f32) {
		for _ in 0..frames {
			let frame = Duration::from_secs_f32(1.0 / 60.0);
			scene.advance(frame, Transport::Playing, 1.0, &[db; SILK_BANDS]);
			glitter.move_on(&wide_shot(scene), scene);
		}
	}

	/// How fast the flakes are going upwards, on average.
	fn rising(glitter: &Glitter) -> f32 {
		let total: f32 = glitter.flakes.iter().map(|flake| flake.speed[1]).sum();
		total / glitter.flakes.len() as f32
	}

	#[test]
	fn glitter_always_stays_in_front_of_the_camera() {
		in_every_view(|shot, _, _| {
			let mut glitter = Glitter::default();
			glitter.scatter(shot, LinesScene::default().strings());
			for flake in &glitter.flakes {
				let [x, y, depth] = flake.drifted();
				assert!(x.is_finite() && y.is_finite() && depth > 0.5);
			}
		});
		// Nor does half a minute of heavy beats throw any of it at the camera, or far away.
		let mut scene = scene_at(5);
		let mut glitter = glitter_of(&scene);
		for _ in 0..60 {
			play(&mut scene, &mut glitter, 6, -10.0);
			play(&mut scene, &mut glitter, 24, -40.0);
			for flake in &glitter.flakes {
				let [x, y, depth] = flake.drifted();
				assert!(x.is_finite() && y.abs() < 8.0, "{x}, {y}");
				assert!((NEAREST..20.0).contains(&depth), "{depth}");
			}
		}
	}

	#[test]
	fn a_pulse_pushes_the_glitter_out_the_way_it_goes_and_it_coasts_on() {
		let mut scene = scene_at(5);
		let mut glitter = glitter_of(&scene);
		play(&mut scene, &mut glitter, 120, -40.0);
		let calm = rising(&glitter);
		play(&mut scene, &mut glitter, 6, -20.0);
		let pushed = rising(&glitter);
		assert!(pushed > calm + 0.03, "{calm} to {pushed}");
		// The veil is let go and swings back, but the glitter still goes on outwards.
		play(&mut scene, &mut glitter, 12, -40.0);
		assert!(rising(&glitter) > calm + 0.01, "{}", rising(&glitter));
	}

	#[test]
	fn glitter_away_from_the_veil_is_not_pushed() {
		let mut scene = scene_at(5);
		let mut glitter = glitter_of(&scene);
		play(&mut scene, &mut glitter, 120, -40.0);
		for flake in &mut glitter.flakes {
			flake.place[1] += 10.0 * PUSH_REACH;
			flake.speed = [0.0; 3];
			flake.age = 0.0;
		}
		play(&mut scene, &mut glitter, 6, -20.0);
		assert!(rising(&glitter).abs() < 0.001, "{}", rising(&glitter));
	}

	#[test]
	fn a_swelling_veil_does_not_carry_the_glitter_with_it() {
		let scene = scene_at(30);
		let mut shot = wide_shot(&scene);
		let mut glitter = glitter_of(&scene);
		let places = |glitter: &Glitter| -> Vec<Point3> {
			glitter.flakes.iter().map(|flake| flake.place).collect()
		};
		let before = places(&glitter);
		let veil = place(0.3, 0.5, 0.0, &shot);
		shot.view.energy = 0.0;
		assert_ne!(place(0.3, 0.5, 0.0, &shot), veil);
		glitter.move_on(&shot, &scene);
		for (now, before) in places(&glitter).iter().zip(&before) {
			for (now, before) in now.iter().zip(before) {
				assert!((now - before).abs() < 0.001, "{before} to {now}");
			}
		}
	}

	#[test]
	fn the_camera_moving_back_takes_the_glitter_along() {
		let scene = scene_at(5);
		let mut shot = wide_shot(&scene);
		let mut glitter = glitter_of(&scene);
		shot.close = 0.0;
		glitter.move_on(&shot, &scene);
		let total: f32 = glitter
			.flakes
			.iter()
			.map(|flake| {
				let side = flake.place[0] / (shot.view.half_width * flake.place[2]);
				flake.place[2] / distance(side, &shot)
			})
			.sum();
		let average = total / FLECKS as f32;
		assert!((0.85..1.15).contains(&average), "{average}");
	}

	#[test]
	fn only_a_few_flecks_flash_at_once() {
		let scene = scene_at(30);
		let glitter = glitter_of(&scene);
		let shot = wide_shot(&scene);
		let flecks = glitter.flecks(0.0, &shot);
		let flashing = flecks.filter(|f| f.alpha > HALO_FROM).count();
		assert!(flashing > 10 && flashing < FLECKS / 5, "{flashing}");
	}

	#[test]
	fn treble_makes_the_glitter_brighter() {
		let scene = scene_at(30);
		let glitter = glitter_of(&scene);
		let shot = wide_shot(&scene);
		let light = |sparkle: f32| -> f32 {
			let flecks = glitter.flecks(sparkle, &shot);
			flecks.map(|f| f.alpha).sum()
		};
		assert!(light(SPARKLE) > 1.5 * light(0.0));
	}

	#[test]
	fn every_month_has_its_own_sky_that_falls_to_near_black_at_night() {
		for month in 1..=12 {
			let (day, night) = (Sky::new(month, 12.5, 80.0), Sky::new(month, 0.0, 80.0));
			assert!(night.top.l < day.top.l && night.bottom.l < day.bottom.l);
			assert!(night.bottom.l < 0.05 && night.top.l > 2.0 * night.bottom.l);
			for other in month + 1..=12 {
				assert_ne!(day, Sky::new(other, 12.5, 80.0));
			}
		}
		// A broken clock can't crash it.
		assert_eq!(Sky::new(0, 12.5, 80.0), Sky::new(1, 12.5, 80.0));
		assert_eq!(Sky::new(13, 12.5, 80.0), Sky::new(12, 12.5, 80.0));
	}

	#[test]
	fn dawn_and_dusk_have_a_light_of_their_own_and_the_brightest_veil() {
		// The middle of dawn and of dusk: where it is most like twilight.
		let brightest = |from: usize, to: usize| {
			(from..to)
				.map(|k| Sky::new(4, k as f32 / 20.0, 80.0))
				.max_by(|a, b| a.twilight.total_cmp(&b.twilight))
				.expect("there are hours to pick from")
		};
		let (dawn, dusk) = (brightest(0, 240), brightest(240, 480));
		assert!(dawn.twilight > 0.9 && dusk.twilight > 0.9);
		assert_ne!(dawn.low, dusk.low);
		for sky in [Sky::new(4, 12.5, 80.0), Sky::new(4, 0.0, 80.0)] {
			assert_eq!(sky.twilight, 0.0);
			assert!(dawn.veil_light() > sky.veil_light());
		}
	}

	#[test]
	fn close_by_one_corner_is_dark_and_the_opposite_one_light() {
		let light = |color: Rgba| color.r + color.g + color.b;
		for month in 1..=12 {
			let corners = Sky::new(month, 12.5, 80.0).corners(1.0).map(light);
			let darkest = corners.iter().copied().fold(f32::INFINITY, f32::min);
			assert_eq!(corners[2], darkest);
			assert!(corners[1] > 3.0 * darkest);
		}
	}
}
