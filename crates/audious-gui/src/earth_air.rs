//! How the Earth visualizer's air scatters sunlight, and the glow of whatever is too bright.
//!
//! The PS3's Earth works its light out the way nature does, and this follows the same ideas with our
//! own sums. [`crate::earth_light`] puts the picture together from them.
//!
//! **Air.** Molecules knock blue light about more than red. So the air glows blue by day, sunlight
//! that has come a long way through it is orange, and along the line between day and night the sky goes
//! through every shade between. Nothing here is painted that color: it all comes out of how much air
//! the light has crossed (see [`air_crossed`] and [`air_light`]).
//!
//! **Ozone.** A thin layer of ozone high up swallows some green, yellow and red light but hardly any
//! blue. By day it barely shows. Around sunrise and sunset light crosses it at a slant, and it keeps
//! the twilight blue (see [`through_ozone`]).
//!
//! **Glow.** Whatever is still too bright spills over its surroundings as a soft glow (see
//! [`Glow`]), such as sunlit storms and the sun's glint on the sea.

use crate::earth_globe::Camera;
use crate::earth_maps::{Rgb, blend};
use crate::valleys::smoothstep;

/// How much of the red, green and blue light coming straight down the air's molecules scatter: the
/// real air's, for light of 640, 550 and 450 millionths of a millimetre.
const SCATTERED: Rgb = [0.052, 0.097, 0.221];
/// How much haze and dust scatter, the same for every color.
const HAZE: f32 = 0.014;
/// How much of the red, green and blue light coming straight down the ozone layer swallows, for the
/// same light as [`SCATTERED`]: the ozone usually overhead (300 Dobson units) times how much each
/// bit of it takes, from the IUPAC (2004) table in the MPI-Mainz UV/VIS Spectral Atlas.
const SWALLOWED: Rgb = [0.024, 0.028, 0.002];
/// How high the middle of the ozone layer is, and between which heights a line of sight passing over
/// the globe's edge leaves it behind. Measured in [`AIR_HEIGHT`]s, as the air is drawn too deep and
/// the ozone has to keep its place in it: about 22, 15 and 35 km in the real air.
const OZONE_HEIGHT: f32 = 2.75;
const OZONE_ENDS: (f32, f32) = (1.9, 4.4);
/// How strongly haze throws light forwards, which makes the air burn round a low sun.
const HAZE_FORWARD: f32 = 0.80;
/// How much more light there is than what was scattered only once.
const SCATTERED_AGAIN: f32 = 1.2;
/// How much of the air sunlight crosses on its way to a line of sight reddens what it lights there.
/// This is what stacks a sunrise's colors: orange next to the ground, blue in the thin air above.
const REDDENS: f32 = 0.35;
/// How quickly the air thins out with height (Earth radii). The real air's is a third of this, too
/// thin to see from here.
pub const AIR_HEIGHT: f32 = 0.0038;
/// How strong the near and the wide glow are.
const GLOW_STRENGTH: (f32, f32) = (0.26, 0.22);
/// How many places across and down the glow is worked out at.
const GLOW_COLUMNS: usize = 40;
const GLOW_ROWS: usize = 24;
/// How many looks across and down are averaged for each of those places, so that the thin bright edge
/// of the globe can't slip between them and make the glow flicker.
const GLOW_LOOKS: usize = 3;

/// How much of the light the air's molecules and its haze scatter goes our way, looking `toward_sun`
/// (how directly, 1 to -1): molecules a little more forwards and back, haze mostly forwards.
pub fn scattered_our_way(toward_sun: f32) -> (f32, f32) {
	let molecules = 0.75 * (1.0 + toward_sun * toward_sun);
	let g = HAZE_FORWARD;
	let forward = (1.0 + g * g - 2.0 * g * toward_sun).max(1e-3);
	let haze = ((1.0 - g * g) / (forward * forward.sqrt())).min(14.0);
	(molecules, haze)
}

/// The light added by air, where a line of sight crosses `crossed` of it (1 is all the air
/// straight up) and sunlight has crossed `to_sun` to get there, and how much gets through it.
/// `molecules` and `haze` are how much of what they scatter comes towards us (see
/// [`scattered_our_way`]).
///
/// Its heart is the exact answer for light scattered once in a flat layer of air.
pub fn air_light(crossed: f32, to_sun: f32, (molecules, haze): (f32, f32)) -> (Rgb, Rgb) {
	let share = crossed / (crossed + to_sun).max(1e-6);
	let mut added = [0.0; 3];
	let mut clear = [0.0; 3];
	for k in 0..3 {
		let scatters = SCATTERED[k] + HAZE;
		let pattern = (SCATTERED[k] * molecules + HAZE * haze) / scatters;
		let lit = 1.0 - (-scatters * (crossed + to_sun)).exp();
		let lit = lit * (-scatters * REDDENS * to_sun).exp();
		added[k] = 0.25 * SCATTERED_AGAIN * pattern * share * lit;
		clear[k] = (-scatters * crossed).exp();
	}
	(added, clear)
}

/// How much air light crosses coming from a place where it stands `height` above the ground (the
/// sine of the angle; below 0 it comes from under the horizon), counted in how much there is
/// straight up. `air_height` is how quickly the air thins out.
///
/// This is a well-known short stand-in for the *Chapman function*.
pub fn air_crossed(height: f32, air_height: f32) -> f32 {
	let along = (std::f32::consts::FRAC_PI_2 / air_height).sqrt();
	let above = |height: f32| along / ((along - 1.0) * height + 1.0);
	if height >= 0.0 {
		return above(height);
	}
	// The line dips down to thicker air and up again: twice the way from its lowest point, less the
	// part behind us.
	let thicker = (height * height / (2.0 * air_height)).min(20.0).exp();
	2.0 * along * thicker - above(-height)
}

/// How much of the ozone layer light crosses when it stands `height` above the ground, counted like
/// [`air_crossed`]. The layer is high up, so even level light crosses it at a slant, and less of it
/// than of the air below. Light from under the horizon skims the ground on its way, so it crosses as
/// much as level light.
pub fn ozone_crossed(height: f32, air_height: f32) -> f32 {
	let height = height.max(0.0);
	let layer = 1.0 + OZONE_HEIGHT * air_height;
	1.0 / (1.0 - (1.0 - height * height) / (layer * layer)).sqrt()
}

/// How much of the ozone layer is still above a place `up` over the ground (in [`AIR_HEIGHT`]s): 1
/// is all of it.
pub fn ozone_left(up: f32) -> f32 {
	smoothstep(OZONE_ENDS.1, OZONE_ENDS.0, up)
}

/// What is left of light once it has crossed `crossed` of the ozone layer.
pub fn through_ozone(crossed: f32) -> Rgb {
	SWALLOWED.map(|swallows| (-swallows * crossed).exp())
}

/// `light` once a share `through` of each of its colors has got through.
pub fn filtered(light: Rgb, through: Rgb) -> Rgb {
	std::array::from_fn(|k| light[k] * through[k])
}

/// What is left of sunlight where it reaches the ground with the sun `height` up in the sky (as for
/// [`air_crossed`]), next to a sun straight overhead: dimmer and more orange the lower it is.
pub fn sunlight_on_ground(height: f32) -> Rgb {
	after_air(
		air_crossed(height, AIR_HEIGHT),
		ozone_crossed(height, AIR_HEIGHT),
	)
}

/// What is left of sunlight once it has crossed `crossed` of the air and `ozone` of the ozone layer.
/// As a camera is set to do, it takes the light of a sun straight overhead for white.
fn after_air(crossed: f32, ozone: f32) -> Rgb {
	let scattered = SCATTERED.map(|scatters| (-(scatters + HAZE) * (crossed - 1.0).max(0.0)).exp());
	filtered(scattered, through_ozone((ozone - 1.0).max(0.0)))
}

/// What is left of the light of a sun seen `above` the globe's edge (in air heights, `air_height`
/// each), as its glare shows it: next to the edge it shines through the air, and turns orange.
pub fn sun_past_edge(above: f32, air_height: f32) -> Rgb {
	let light = after_air(
		0.5 * air_crossed(0.0, air_height) * (-0.6 * above).exp(),
		0.5 * ozone_crossed(0.0, air_height) * ozone_left(above),
	);
	light.map(|light| light.powf(0.6))
}

/// How much of the light of something behind the globe's edge (a star, the Moon) gets through the
/// air, seen `above` the edge (in [`AIR_HEIGHT`]s): next to none right by the ground, and more red
/// than blue.
pub fn left_past_edge(above: f32) -> Rgb {
	let above = above.max(0.0);
	let crossed = 2.0 * air_crossed(0.0, AIR_HEIGHT) * (-above).exp();
	let ozone = 2.0 * ozone_left(above) * ozone_crossed(0.0, AIR_HEIGHT);
	let clear = SCATTERED.map(|scatters| (-(scatters + HAZE) * crossed).exp());
	filtered(clear, through_ozone(ozone))
}

/// The glow that spills from the brightest parts of a picture: how strong it is at places spread
/// evenly over it, which are blended in between.
#[derive(Clone, Default)]
pub struct Glow {
	left: f32,
	top: f32,
	/// How far apart the places are (pixels).
	step: (f32, f32),
	light: Vec<Rgb>,
}

impl Glow {
	/// The places' distances apart, and the first one, for a picture `size` pixels big.
	fn places(camera: Camera, size: (f32, f32)) -> ((f32, f32), (f32, f32)) {
		let step = (
			size.0 / (GLOW_COLUMNS - 1) as f32,
			size.1 / (GLOW_ROWS - 1) as f32,
		);
		let corner = (
			camera.centre_x - size.0 / 2.0,
			camera.centre_y - size.1 / 2.0,
		);
		(step, corner)
	}

	/// How far apart the looks at a picture `width` pixels wide are (see [`Glow::looks`]).
	pub fn apart(width: f32) -> f32 {
		width / (GLOW_COLUMNS * GLOW_LOOKS) as f32
	}

	/// The glow `share` (0 to 1) of the way from this one to `other`, of a picture of the same size.
	pub fn towards(&self, other: &Glow, share: f32) -> Glow {
		let light = self.light.iter().zip(&other.light);
		Glow {
			light: light.map(|(a, b)| blend(*a, *b, share)).collect(),
			..*self
		}
	}

	/// What `look` sees at each of the places.
	pub fn looks(camera: Camera, size: (f32, f32), look: impl Fn(f32, f32) -> Rgb) -> Vec<Rgb> {
		let (step, (left, top)) = Glow::places(camera, size);
		(0..GLOW_COLUMNS * GLOW_ROWS)
			.map(|k| {
				let (column, row) = ((k % GLOW_COLUMNS) as f32, (k / GLOW_COLUMNS) as f32);
				let mut sum = [0.0; 3];
				for near in 0..GLOW_LOOKS * GLOW_LOOKS {
					let off = |k: usize| (k as f32 + 0.5) / GLOW_LOOKS as f32 - 0.5;
					let (x, y) = (off(near % GLOW_LOOKS), off(near / GLOW_LOOKS));
					let light = look(left + (column + x) * step.0, top + (row + y) * step.1);
					sum = std::array::from_fn(|c| sum[c] + light[c].min(4.0));
				}
				sum.map(|sum| sum / (GLOW_LOOKS * GLOW_LOOKS) as f32)
			})
			.collect()
	}

	/// The glow of a picture whose light at the places is `seen`, shot at `exposure`, where all
	/// light above `spills_above` spills over.
	pub fn new(
		camera: Camera,
		size: (f32, f32),
		seen: &[Rgb],
		exposure: f32,
		spills_above: f32,
	) -> Self {
		let (step, (left, top)) = Glow::places(camera, size);
		let spilt: Vec<Rgb> = seen
			.iter()
			.map(|light| light.map(|light| (light * exposure - spills_above).clamp(0.0, 1.8)))
			.collect();
		let near = spread(&spread(&spilt, 1), 1);
		let wide = spread(&spread(&near, 4), 4);
		let light = near
			.iter()
			.zip(&wide)
			.map(|(near, wide)| {
				std::array::from_fn(|k| GLOW_STRENGTH.0 * near[k] + GLOW_STRENGTH.1 * wide[k])
			})
			.collect();
		Glow {
			left,
			top,
			step,
			light,
		}
	}

	/// How strong it is at `(x, y)` on screen.
	pub fn at(&self, x: f32, y: f32) -> Rgb {
		if self.light.is_empty() {
			return [0.0; 3];
		}
		let across = ((x - self.left) / self.step.0).clamp(0.0, (GLOW_COLUMNS - 1) as f32 - 0.001);
		let down = ((y - self.top) / self.step.1).clamp(0.0, (GLOW_ROWS - 1) as f32 - 0.001);
		let (column, row) = (across as usize, down as usize);
		let (across, down) = (across.fract(), down.fract());
		let first = row * GLOW_COLUMNS + column;
		let light = &self.light;
		std::array::from_fn(|k| {
			let top = light[first][k] + (light[first + 1][k] - light[first][k]) * across;
			let below = first + GLOW_COLUMNS;
			let bottom = light[below][k] + (light[below + 1][k] - light[below][k]) * across;
			top + (bottom - top) * down
		})
	}
}

/// `light` at the places of a [`Glow`], each spread evenly over the places up to `reach` away.
fn spread(light: &[Rgb], reach: usize) -> Vec<Rgb> {
	let along = |light: &[Rgb], count: usize, stride: usize| -> Vec<Rgb> {
		(0..light.len())
			.map(|place| {
				let at = place / stride % count;
				let first = place - at * stride;
				let near = at.saturating_sub(reach)..=(at + reach).min(count - 1);
				let mut sum = [0.0; 3];
				for k in near {
					let other = light[first + k * stride];
					sum = std::array::from_fn(|c| sum[c] + other[c]);
				}
				// Past the picture's edge there is nothing, so the edges get less.
				sum.map(|sum| sum / (2 * reach + 1) as f32)
			})
			.collect()
	};
	let across = along(light, GLOW_COLUMNS, 1);
	along(&across, GLOW_ROWS, GLOW_COLUMNS)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn stars_and_the_moon_fade_and_redden_as_they_sink_into_the_air() {
		assert!(left_past_edge(0.0)[1] < 0.02);
		assert!(left_past_edge(9.0).iter().all(|left| *left > 0.99));
		for step in 0..90 {
			let [lower, higher] = [step, step + 1].map(|step| left_past_edge(step as f32 / 10.0));
			assert!((0..3).all(|k| lower[k] <= higher[k]));
		}
		let [red, _, blue] = left_past_edge(2.0);
		assert!(red > 1.3 * blue, "{red} {blue}");
	}

	#[test]
	fn light_crosses_more_air_the_lower_the_sun() {
		assert!((air_crossed(1.0, AIR_HEIGHT) - 1.0).abs() < 1e-3);
		let heights = [1.0, 0.5, 0.2, 0.05, 0.0, -0.01, -0.05, -0.1];
		let crossed = heights.map(|height| air_crossed(height, AIR_HEIGHT));
		assert!(
			crossed.windows(2).all(|pair| pair[1] > pair[0]),
			"{crossed:?}"
		);
		// The two halves of the formula meet at the horizon.
		let (over, under) = (
			air_crossed(1e-6, AIR_HEIGHT),
			air_crossed(-1e-6, AIR_HEIGHT),
		);
		assert!((over - under).abs() < 0.01);
	}

	#[test]
	fn low_sunlight_turns_orange_and_goes_out() {
		let after = |height: f32| {
			after_air(
				air_crossed(height, AIR_HEIGHT),
				ozone_crossed(height, AIR_HEIGHT),
			)
		};
		assert_eq!(after_air(1.0, 1.0), [1.0; 3]);
		let [r, g, b] = after(0.0);
		assert!(r > 1.3 * g && g > 2.0 * b);
		let night = after(-0.35);
		assert!(night.into_iter().all(|light| light < 1e-3));
	}

	#[test]
	fn ozone_turns_twilight_blue_but_hardly_shows_at_noon() {
		// How much bluer white light gets on its way in and out through the ozone.
		let bluer = |height: f32| {
			let [r, _, b] = through_ozone(2.0 * ozone_crossed(height, AIR_HEIGHT));
			b / r
		};
		assert!((ozone_crossed(1.0, AIR_HEIGHT) - 1.0).abs() < 1e-3);
		assert!(bluer(1.0) < 1.05, "noon: {}", bluer(1.0));
		assert!(bluer(0.0) > 1.3, "twilight: {}", bluer(0.0));
		// It lies above most of the air, so level light crosses less of it.
		assert!(ozone_crossed(0.0, AIR_HEIGHT) < air_crossed(0.0, AIR_HEIGHT));
		// Under the horizon nothing jumps, and above the layer there is none left.
		assert_eq!(
			ozone_crossed(-0.1, AIR_HEIGHT),
			ozone_crossed(0.0, AIR_HEIGHT)
		);
		assert_eq!((ozone_left(0.0), ozone_left(5.0)), (1.0, 0.0));
	}

	#[test]
	fn glow_spreads_light_without_adding_any() {
		let mut light = vec![[0.0; 3]; GLOW_COLUMNS * GLOW_ROWS];
		light[12 * GLOW_COLUMNS + 20] = [1.0, 0.5, 0.0];
		let wide = spread(&light, 4);
		let total = |k: usize| wide.iter().map(|light| light[k]).sum::<f32>();
		assert!((total(0) - 1.0).abs() < 1e-4 && (total(1) - 0.5).abs() < 1e-4);
		assert!(wide[12 * GLOW_COLUMNS + 24][0] > 0.0);
		assert_eq!(wide[12 * GLOW_COLUMNS + 25][0], 0.0);
	}
}
