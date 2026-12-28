//! The shots of the New Canyons visualizer (see [`crate::new_canyons`]): where the camera is, which
//! way it looks, how the land moves, and the colors. The flight glides from one to the next.
//!
//! The PS3's presets look down, up, sideways and back, some of them fast and some hardly moving, in
//! darkness and in bright haze. These cover the same range, and every number is our own.

use crate::canyon::{lerp, smoothstep};

/// A color as red, green and blue, each from 0 to 1.
pub type Rgb = [f32; 3];

/// How long a shot lasts, and how long the camera takes to glide to the next (seconds).
const SHOT_TIME: f32 = 22.0;
const GLIDE_TIME: f32 = 6.0;
/// How long it takes to see every shot once (seconds).
pub const TOUR_ROUND: f32 = SHOTS.len() as f32 * (SHOT_TIME + GLIDE_TIME);
/// How many viewing angles the colors are worked out for.
const ANGLES: usize = 256;

/// How the land is seen for a while. Lengths are in world units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot {
	/// Where the camera is: to the right of the land's middle, and up.
	pub x: f32,
	pub up: f32,
	/// Which way it looks: degrees to the right of straight ahead.
	pub turn: f32,
	/// How far down it looks, as the tangent of the angle (0 is level, 1 is 45 degrees, below 0 is up).
	pub down: f32,
	/// Half of what it sees from top to bottom, as the tangent of the angle. Above 1 is a very wide
	/// lens.
	pub lens: f32,
	/// How fast it flies (each second).
	pub speed: f32,

	/// How high the highest peaks are.
	pub height: f32,
	/// How rough the surface is.
	pub bumps: f32,
	/// Beyond this far ahead the land stands taller than it is, this strongly.
	pub settles: f32,
	pub far_stretch: f32,

	/// How far ahead the middle of the band of light is, how far it reaches to either side of that,
	/// and how strong its light is.
	pub band: f32,
	pub band_width: f32,
	pub glow: f32,
	/// How high the loudest music lifts the land in the band.
	pub heave: f32,
	/// The ripples round the band: their strength, their length, and how much of them is left far away
	/// from it (0 to 1).
	pub ripple: f32,
	pub ripple_length: f32,
	pub ripple_reach: f32,

	/// The color of land that faces the camera.
	pub face: Rgb,
	/// How much red, green and blue land seen from the side has on top of that, and how quickly each of
	/// them comes in as the land turns away (1 evenly, higher only at the very edge).
	pub edge: Rgb,
	pub edge_power: Rgb,
	/// The band's light.
	pub light: Rgb,
	/// The fog, which is also the sky, and how far away it starts and hides everything.
	pub fog: Rgb,
	pub fog_from: f32,
	pub fog_to: f32,

	/// How far away the camera is focused, and how blurred edges get away from there (0 not at all).
	pub focus: f32,
	pub blur: f32,
	/// How visible the ghosts of the last pictures are, and how many times larger they grow in a
	/// second.
	pub ghosts: f32,
	pub ghost_growth: f32,
}

/// The shot the others are written as changes to.
const PLAIN: Shot = Shot {
	x: 0.0,
	up: 26.0,
	turn: 0.0,
	down: 0.6,
	lens: 0.62,
	speed: 16.0,
	height: 17.0,
	bumps: 0.16,
	settles: 60.0,
	far_stretch: 0.35,
	band: 52.0,
	band_width: 26.0,
	glow: 0.8,
	heave: 9.0,
	ripple: 0.3,
	ripple_length: 26.0,
	ripple_reach: 0.15,
	face: [0.02, 0.02, 0.04],
	edge: [1.0, 1.0, 1.0],
	edge_power: [2.0, 2.0, 2.0],
	light: [1.0, 0.9, 0.7],
	fog: [0.0, 0.0, 0.0],
	fog_from: 50.0,
	fog_to: 150.0,
	focus: 45.0,
	blur: 0.4,
	ghosts: 0.0,
	ghost_growth: 1.0,
};

/// Every shot, in the order the flight goes through them: near neighbors differ a lot.
const SHOTS: [Shot; 14] = [
	// Forge: across black land with burning edges, the light crossing the view.
	Shot {
		x: 34.0,
		up: 27.0,
		turn: -38.0,
		down: 0.62,
		speed: 11.0,
		face: [0.05, 0.0, 0.02],
		edge: [1.25, 0.85, 0.35],
		edge_power: [1.5, 3.2, 6.0],
		light: [1.0, 0.7, 0.2],
		fog: [0.09, 0.015, 0.02],
		..PLAIN
	},
	// Whiteout: pale land in bright haze, seen through a wide lens.
	Shot {
		x: -8.0,
		up: 30.0,
		turn: 14.0,
		down: 0.55,
		lens: 1.0,
		speed: 30.0,
		height: 22.0,
		face: [0.78, 0.86, 0.95],
		edge: [-0.75, -0.55, -0.25],
		edge_power: [1.4, 1.8, 2.6],
		light: [1.0, 0.45, 0.32],
		fog: [0.93, 0.96, 0.98],
		fog_from: 25.0,
		fog_to: 130.0,
		glow: 0.75,
		..PLAIN
	},
	// Undertow: hardly moving, steep down on long, slow ripples.
	Shot {
		x: 10.0,
		up: 46.0,
		turn: 24.0,
		down: 1.35,
		lens: 0.6,
		speed: 3.5,
		height: 15.0,
		band: 38.0,
		band_width: 34.0,
		ripple: 0.7,
		ripple_length: 15.0,
		ripple_reach: 0.7,
		face: [0.0, 0.07, 0.17],
		edge: [0.7, 1.0, 1.0],
		edge_power: [4.5, 1.9, 1.1],
		light: [0.3, 1.0, 0.8],
		fog: [0.0, 0.03, 0.09],
		focus: 55.0,
		..PLAIN
	},
	// Lift-off: from the canyon floor, looking up at the peaks.
	Shot {
		x: -20.0,
		up: 5.0,
		turn: 10.0,
		down: -0.3,
		lens: 0.85,
		speed: 20.0,
		height: 30.0,
		heave: 14.0,
		band: 45.0,
		far_stretch: 0.8,
		face: [0.1, 0.02, 0.14],
		edge: [1.0, 0.55, 0.9],
		edge_power: [1.6, 3.0, 1.2],
		light: [1.0, 0.85, 0.55],
		fog: [0.93, 0.56, 0.44],
		fog_from: 15.0,
		fog_to: 125.0,
		glow: 0.85,
		..PLAIN
	},
	// Wake: looking back at where it came from, leaving ghosts.
	Shot {
		x: 6.0,
		up: 25.0,
		turn: 168.0,
		down: 0.55,
		lens: 0.8,
		speed: 21.0,
		band: -30.0,
		band_width: 22.0,
		face: [0.02, 0.05, 0.05],
		edge: [0.55, 1.0, 0.75],
		edge_power: [4.0, 1.4, 2.2],
		light: [0.95, 1.0, 0.15],
		fog: [0.02, 0.09, 0.08],
		fog_from: 25.0,
		fog_to: 66.0,
		ghosts: 0.4,
		ghost_growth: 0.72,
		..PLAIN
	},
	// Rush: low, wide and very fast through the dark.
	Shot {
		x: 0.0,
		up: 19.0,
		turn: -6.0,
		down: 0.28,
		lens: 1.35,
		speed: 44.0,
		height: 19.0,
		band: 60.0,
		band_width: 17.0,
		heave: 13.0,
		face: [0.01, 0.01, 0.05],
		edge: [0.95, 0.45, 1.1],
		edge_power: [3.0, 5.0, 1.3],
		light: [0.55, 0.95, 1.0],
		fog: [0.02, 0.0, 0.08],
		ghosts: 0.36,
		ghost_growth: 1.7,
		blur: 0.7,
		..PLAIN
	},
	// Dune: warm, bright and calm, across the ridges.
	Shot {
		x: -46.0,
		up: 29.0,
		turn: 58.0,
		down: 0.6,
		speed: 7.0,
		height: 14.0,
		bumps: 0.26,
		band: 26.0,
		band_width: 24.0,
		face: [0.96, 0.7, 0.46],
		edge: [-0.35, -0.55, -0.4],
		edge_power: [2.2, 1.4, 1.0],
		light: [1.0, 0.98, 0.88],
		fog: [0.98, 0.86, 0.7],
		fog_from: 35.0,
		fog_to: 120.0,
		..PLAIN
	},
	// Signal: nearly black land that only the band shows.
	Shot {
		x: -28.0,
		up: 34.0,
		turn: 26.0,
		down: 0.8,
		speed: 14.0,
		height: 21.0,
		bumps: 0.08,
		band_width: 40.0,
		glow: 1.0,
		ripple: 0.5,
		ripple_length: 19.0,
		face: [0.0, 0.0, 0.0],
		edge: [0.5, 0.55, 0.65],
		edge_power: [4.5, 4.5, 3.6],
		light: [1.0, 0.16, 0.1],
		fog: [0.0, 0.0, 0.0],
		blur: 0.6,
		..PLAIN
	},
	// Meadow: fresh greens under a pale sky.
	Shot {
		x: 22.0,
		up: 27.0,
		turn: -16.0,
		down: 0.5,
		lens: 0.75,
		speed: 24.0,
		face: [0.05, 0.3, 0.2],
		edge: [0.95, 0.8, 0.35],
		edge_power: [2.6, 1.1, 4.5],
		light: [1.0, 1.0, 0.8],
		fog: [0.72, 0.9, 0.8],
		fog_from: 25.0,
		fog_to: 135.0,
		..PLAIN
	},
	// Tilt: almost straight down on a slow sheet of oil.
	Shot {
		x: -5.0,
		up: 52.0,
		turn: -75.0,
		down: 2.2,
		lens: 0.75,
		speed: 5.0,
		height: 24.0,
		bumps: 0.3,
		band: 4.0,
		band_width: 38.0,
		glow: 0.5,
		ripple: 0.55,
		ripple_length: 32.0,
		ripple_reach: 0.5,
		face: [0.05, 0.0, 0.12],
		edge: [1.3, 1.3, 1.2],
		edge_power: [1.1, 2.6, 1.7],
		light: [1.0, 0.55, 0.45],
		fog: [0.03, 0.0, 0.07],
		focus: 48.0,
		..PLAIN
	},
	// Skyline: from below, silver peaks against a white sky.
	Shot {
		x: 25.0,
		up: 8.0,
		turn: -30.0,
		down: -0.12,
		lens: 0.6,
		speed: 9.0,
		height: 26.0,
		heave: 15.0,
		band: 40.0,
		band_width: 20.0,
		face: [0.12, 0.15, 0.2],
		edge: [0.6, 0.62, 0.62],
		edge_power: [1.8, 1.5, 1.2],
		light: [0.1, 0.5, 1.0],
		fog: [0.95, 0.96, 0.97],
		fog_from: 10.0,
		fog_to: 115.0,
		..PLAIN
	},
	// Reactor: acid edges, short ripples and ghosts flying outwards.
	Shot {
		x: 38.0,
		up: 28.0,
		turn: -52.0,
		down: 0.62,
		lens: 0.8,
		speed: 18.0,
		ripple: 0.55,
		ripple_length: 11.0,
		ripple_reach: 0.35,
		band: 30.0,
		face: [0.0, 0.04, 0.02],
		edge: [0.95, 1.2, 0.5],
		edge_power: [2.4, 1.2, 6.0],
		light: [1.0, 0.95, 0.25],
		fog: [0.0, 0.06, 0.05],
		ghosts: 0.42,
		ghost_growth: 1.45,
		..PLAIN
	},
	// Porcelain: blue shadows on white land, looking back over the shoulder.
	Shot {
		x: 30.0,
		up: 32.0,
		turn: -122.0,
		down: 0.75,
		lens: 0.7,
		speed: 10.0,
		height: 20.0,
		bumps: 0.1,
		band: -12.0,
		band_width: 24.0,
		face: [0.9, 0.93, 0.98],
		edge: [-0.85, -0.7, -0.35],
		edge_power: [1.5, 1.7, 2.4],
		light: [1.0, 0.7, 0.15],
		fog: [0.72, 0.8, 0.93],
		fog_from: 30.0,
		fog_to: 85.0,
		..PLAIN
	},
	// Afterglow: rose and teal, tall far mountains sinking into place.
	Shot {
		x: 0.0,
		up: 31.0,
		turn: 5.0,
		down: 0.45,
		lens: 0.55,
		speed: 26.0,
		height: 20.0,
		settles: 45.0,
		far_stretch: 1.1,
		band: 75.0,
		band_width: 36.0,
		face: [0.02, 0.14, 0.2],
		edge: [1.1, 0.5, 0.45],
		edge_power: [1.3, 2.4, 1.8],
		light: [1.0, 0.6, 0.2],
		fog: [0.36, 0.12, 0.25],
		fog_from: 55.0,
		fog_to: 165.0,
		..PLAIN
	},
];

impl Shot {
	/// This shot, `share` (0 to 1) of the way to `other`.
	fn towards(&self, other: &Shot, share: f32) -> Shot {
		let mix = |part: fn(&Shot) -> f32| lerp(part(self), part(other), share);
		let color = |part: fn(&Shot) -> Rgb| blend(part(self), part(other), share);
		Shot {
			x: mix(|shot| shot.x),
			up: mix(|shot| shot.up),
			turn: mix(|shot| shot.turn),
			down: mix(|shot| shot.down),
			lens: mix(|shot| shot.lens),
			speed: mix(|shot| shot.speed),
			height: mix(|shot| shot.height),
			bumps: mix(|shot| shot.bumps),
			settles: mix(|shot| shot.settles),
			far_stretch: mix(|shot| shot.far_stretch),
			band: mix(|shot| shot.band),
			band_width: mix(|shot| shot.band_width),
			glow: mix(|shot| shot.glow),
			heave: mix(|shot| shot.heave),
			ripple: mix(|shot| shot.ripple),
			ripple_length: mix(|shot| shot.ripple_length),
			ripple_reach: mix(|shot| shot.ripple_reach),
			face: color(|shot| shot.face),
			edge: color(|shot| shot.edge),
			edge_power: color(|shot| shot.edge_power),
			light: color(|shot| shot.light),
			fog: color(|shot| shot.fog),
			fog_from: mix(|shot| shot.fog_from),
			fog_to: mix(|shot| shot.fog_to),
			focus: mix(|shot| shot.focus),
			blur: mix(|shot| shot.blur),
			ghosts: mix(|shot| shot.ghosts),
			ghost_growth: mix(|shot| shot.ghost_growth),
		}
	}

	/// The color of land that faces the camera as squarely as `facing`: 1 looks straight at it, 0 is
	/// seen exactly from the side.
	pub fn color_facing(&self, facing: f32) -> Rgb {
		let aside = 1.0 - facing;
		std::array::from_fn(|i| {
			(self.face[i] + self.edge[i] * aside.powf(self.edge_power[i])).clamp(0.0, 1.0)
		})
	}

	/// [`Shot::color_facing`] for [`ANGLES`] angles, from the side to straight on. Looking a color up
	/// is much quicker than working it out for every point of the land.
	pub fn colors_by_angle(&self) -> [Rgb; ANGLES] {
		std::array::from_fn(|i| self.color_facing(i as f32 / (ANGLES - 1) as f32))
	}
}

/// The shot after flying for `time` seconds, on its way to the next one if it is nearly over.
pub fn shot_at(time: f32) -> Shot {
	let each = SHOT_TIME + GLIDE_TIME;
	let into = time.rem_euclid(TOUR_ROUND);
	let number = (into / each) as usize % SHOTS.len();
	let share = smoothstep(SHOT_TIME, each, into % each);
	SHOTS[number].towards(&SHOTS[(number + 1) % SHOTS.len()], share)
}

/// The color `share` (0 to 1) of the way from `a` to `b`.
pub fn blend(a: Rgb, b: Rgb, share: f32) -> Rgb {
	std::array::from_fn(|i| lerp(a[i], b[i], share))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_shot_has_its_turn_and_they_change_smoothly() {
		for (i, shot) in SHOTS.iter().enumerate() {
			assert_eq!(
				shot_at(i as f32 * (SHOT_TIME + GLIDE_TIME) + 1.0).fog,
				shot.fog
			);
		}
		for step in 0..(TOUR_ROUND * 60.0) as usize {
			let time = step as f32 / 60.0;
			let (now, next) = (shot_at(time), shot_at(time + 1.0 / 60.0));
			assert!((now.turn - next.turn).abs() < 1.2, "turning at {time}");
			assert!((now.fog[0] - next.fog[0]).abs() < 0.01);
		}
	}

	#[test]
	fn the_shots_look_every_way_in_light_and_dark() {
		let count = |wanted: fn(&Shot) -> bool| SHOTS.iter().filter(|shot| wanted(shot)).count();
		let bright = |shot: &Shot| shot.fog.iter().sum::<f32>() > 1.5;
		assert!(count(|shot| shot.down > 1.0) >= 2, "steeply down");
		assert!(count(|shot| shot.down < 0.0) >= 2, "up");
		assert!(count(|shot| (30.0..90.0).contains(&shot.turn.abs())) >= 3);
		assert!(count(|shot| shot.turn.abs() > 90.0) >= 2, "back");
		assert!(count(|shot| shot.lens >= 1.0) >= 2, "very wide");
		assert!(SHOTS.iter().filter(|shot| bright(shot)).count() >= 5);
	}

	#[test]
	fn land_changes_color_with_the_angle_it_is_seen_from() {
		for shot in SHOTS {
			let (face, edge) = (shot.color_facing(1.0), shot.color_facing(0.0));
			let change: f32 = face.iter().zip(edge).map(|(a, b)| (a - b).abs()).sum();
			assert!(change > 0.9, "{change}");
			assert_eq!(face, shot.face);
		}
	}
}
