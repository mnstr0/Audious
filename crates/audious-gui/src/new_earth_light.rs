//! The light in the New Earth visualizer: sunshine scattered by the air, clouds, the sun's shine on
//! the sea, and the glare of whatever is too bright for the film.
//!
//! The PS3's Earth works its light out the way nature does, and this follows the same ideas with our
//! own sums:
//!
//! **Air.** Molecules knock blue light about more than red. So the air glows blue by day, sunlight
//! that has come a long way through it is orange, and along the line between day and night the sky goes
//! through every shade between. Nothing here is painted that color: it all comes out of how much air
//! the light has crossed (see [`air_crossed`] and [`Light::air`]).
//!
//! **Ozone.** A thin layer of ozone high up swallows some green, yellow and red light but hardly any
//! blue. By day it barely shows. Around sunrise and sunset light crosses it at a slant, and it keeps
//! the twilight blue (see [`through_ozone`]).
//!
//! **Film.** Light adds up without limit here, and is only squeezed into what a screen can show at the
//! very end (see [`film`]). An exposure is chosen for each picture, as a camera would.
//!
//! **Glare.** Whatever is still too bright spills over its surroundings as a soft glow (see
//! [`Glow`]): sunlit storms, the sun's glint on the sea, and above all the sun itself.
//!
//! Everything between the camera and the ground lets a share of the ground through, and adds light of
//! its own. One see-through color can say both, so all of it is drawn as one sheet (see
//! [`crate::earth_sheet`]).

use crate::earth_globe::{
	Camera, Vector, dot, limb_at, normalised, plus, project_far, scaled, stretched_unit,
};
use crate::earth_maps::{Ground, Rgb, blend};
use crate::earth_sheet::Ink;
use crate::earth_sky::sun_shows;
use crate::new_earth_weather::Weather;
use crate::valleys::{lerp, smoothstep};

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
/// thin to see from here. On a small globe it is at least this many of the sheet's smallest squares.
pub const AIR_HEIGHT: f32 = 0.0038;
const AIR_SQUARES: f32 = 0.8;
/// How many heights up the air is still drawn.
const AIR_ENDS: f32 = 9.0;
/// How high the clouds float (Earth radii). Real ones are lower; this shows their shadows.
const CLOUD_HEIGHT: f32 = 0.0045;
/// How far their shadows can fall (radians), however low the sun.
const LONGEST_SHADOW: f32 = 0.022;
/// How dark their shadows are, and how bright sunlit cloud is.
const SHADOW: f32 = 0.72;
const CLOUD_WHITE: f32 = 0.86;
/// How strongly the side of a cloud facing the sun stands out.
const CLOUD_RELIEF: f32 = 1.1;
/// Where the ground is seen flatter than this (1 straight down, 0 along it), this many looks at the
/// clouds are averaged (see [`edge_stretch`]).
const FLATTEST: f32 = 0.35;
const EDGE_LOOKS: usize = 4;
/// How strongly the sea throws back the sun, how sharply, and the same for its wide sheen.
const GLINT: (f32, f32) = (1.15, 300.0);
const SHEEN: (f32, f32) = (0.12, 24.0);
/// The light left on the night side (moonlight and airglow).
const NIGHT: Rgb = [0.0010, 0.0014, 0.0024];
/// The exposure aims for this average brightness, goes this much of the way there, and stays within
/// these limits.
const EXPOSURE_AIM: f32 = 0.20;
const EXPOSURE_PULL: f32 = 0.55;
const EXPOSURE_LIMITS: (f32, f32) = (0.8, 2.2);
/// How much more than white the film takes in before it is fully burnt out.
const FILM_WHITE: f32 = 3.2;
/// How much stronger film makes the difference between dark and light (0 not at all).
const CONTRAST: f32 = 0.55;
/// Light above this (after exposure) spills into glare.
const SPILLS_ABOVE: f32 = 0.62;
/// How strong the near and the wide glow are.
const GLOW_STRENGTH: (f32, f32) = (0.26, 0.22);
/// The color of the sun's own glare.
const SUN_COLOR: Rgb = [1.0, 0.93, 0.80];
/// The two shades of ground (as a screen shows them) that the see-through sheet comes out exactly
/// right for. Any shade between them is very nearly right.
const DARK_GROUND: f32 = 0.10;
const BRIGHT_GROUND: f32 = 0.60;

/// How many places across and down the glow is worked out at.
const GLOW_COLUMNS: usize = 40;
const GLOW_ROWS: usize = 24;
/// How many looks across and down are averaged for each of those places, so that the thin bright edge
/// of the globe can't slip between them and make the glow flicker.
const GLOW_LOOKS: usize = 3;

/// What the maps say about the ground and sky.
#[derive(Clone, Copy)]
pub struct EarthMaps<'a> {
	pub ground: &'a Ground,
	pub weather: &'a Weather,
}

/// A line of sight: what it lets through, and the light it adds, before the film.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Seen {
	/// Whether it ends at the ground, not in space.
	ground: bool,
	/// How much of a sunlit ground's own color gets through, for each color of light.
	through: Rgb,
	/// How much of what lies behind the air (the stars) is hidden.
	hides: f32,
	added: Rgb,
}

/// What a camera measures over the whole picture before taking it. That takes thousands of looks, so
/// frames blend it from pictures measured in the background (see [`Metering::towards`]).
#[derive(Clone)]
pub struct Metering {
	/// How bright the picture is taken: 1 as it comes, more is brighter.
	exposure: f32,
	glow: Glow,
}

impl Default for Metering {
	fn default() -> Self {
		Metering {
			exposure: 1.0,
			glow: Glow::default(),
		}
	}
}

impl Metering {
	/// The metering `share` (0 to 1) of the way from this picture to `other`, one of the same size.
	pub fn towards(&self, other: &Metering, share: f32) -> Metering {
		Metering {
			exposure: lerp(self.exposure, other.exposure, share),
			glow: self.glow.towards(&other.glow, share),
		}
	}
}

/// The light in one picture.
pub struct Light<'a> {
	camera: Camera,
	/// Where the sun is as the round globe sees it, and where it really is.
	sun: Vector,
	true_sun: Vector,
	maps: EarthMaps<'a>,
	/// How far round the clouds have drifted (the sine and cosine of the angle).
	drift: (f32, f32),
	/// How far apart the places are that it is looked at (pixels).
	apart: f32,
	/// How quickly the air thins out (see [`AIR_HEIGHT`]).
	air_height: f32,
	metering: Metering,
	/// The sun on screen: its place, how much of it shows, and its color through the air.
	sun_glare: Option<SunGlare>,
}

/// The sun as the lens sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunGlare {
	pub x: f32,
	pub y: f32,
	/// How strong it is (0 to 1), and its color.
	pub shows: f32,
	pub color: Rgb,
	/// What its size is measured by: half the picture's shorter side (pixels).
	pub unit: f32,
}

impl<'a> Light<'a> {
	/// The light for `camera`, with the sun in direction `sun` and the clouds drifted eastwards by
	/// `drift` (radians), looked at every `apart` pixels, for a picture `size` pixels big. Without a
	/// `metering` it is measured here, which is slow.
	pub fn new(
		camera: Camera,
		sun: Vector,
		maps: EarthMaps<'a>,
		drift: f32,
		apart: f32,
		size: (f32, f32),
		metering: Option<Metering>,
	) -> Self {
		let radius = globe_radius(camera);
		let mut light = Light {
			camera,
			sun: stretched_unit(sun),
			true_sun: sun,
			maps,
			drift: drift.sin_cos(),
			apart,
			air_height: AIR_HEIGHT.max(AIR_SQUARES * apart / radius),
			metering: Metering::default(),
			sun_glare: None,
		};
		light.sun_glare = light.sun_in_lens(size);
		if let Some(metering) = metering {
			light.metering = metering;
			return light;
		}
		// Each look here stands for a wide patch, so clouds are averaged over as much.
		light.apart = Glow::apart(size.0);
		let seen = Glow::looks(camera, size, |x, y| light.look(x, y).seen_over(0.03));
		let exposure = exposure_for(&seen);
		let glow = Glow::new(camera, size, &seen, exposure, SPILLS_ABOVE);
		light.metering = Metering { exposure, glow };
		light.apart = apart;
		light
	}

	/// The camera it is for.
	pub fn camera(&self) -> Camera {
		self.camera
	}

	/// The exposure: 1 as it comes, more is brighter.
	pub fn exposure(&self) -> f32 {
		self.metering.exposure
	}

	/// What was measured over the whole picture.
	pub fn metering(&self) -> &Metering {
		&self.metering
	}

	/// The sun in the lens, if any of it is in sight.
	pub fn sun_glare(&self) -> Option<SunGlare> {
		self.sun_glare
	}

	/// The color to paint over whatever is at `(x, y)` on screen.
	pub fn ink(&self, x: f32, y: f32) -> Ink {
		let seen = self.look(x, y);
		let glow = self.metering.glow.at(x, y);
		let sun = self.sun_glare.map_or([0.0; 3], |sun| sun.at(x, y));
		let shown = |ground: f32| -> Rgb {
			std::array::from_fn(|k| {
				let light = ground * ground * seen.through[k] + seen.added[k];
				film(light * self.metering.exposure + glow[k] + sun[k])
			})
		};
		let (added, hides): (Rgb, f32) = if seen.ground {
			let (dark, bright) = (shown(DARK_GROUND), shown(BRIGHT_GROUND));
			let contrast = |k: usize| (bright[k] - dark[k]) / (BRIGHT_GROUND - DARK_GROUND);
			// One see-through color can't let more red than blue through, so take the mean of them.
			let through = 0.35 * contrast(0) + 0.45 * contrast(1) + 0.2 * contrast(2);
			let through = through.clamp(0.0, 1.0);
			(
				dark.map(|dark| (dark - through * DARK_GROUND).max(0.0)),
				1.0 - through,
			)
		} else {
			(shown(0.0), seen.hides)
		};
		// Nothing can add more light than it hides.
		let most = added[0].max(added[1]).max(added[2]);
		[added[0], added[1], added[2], hides.max(most).min(1.0)]
	}

	/// What the line of sight through `(x, y)` on screen meets.
	fn look(&self, x: f32, y: f32) -> Seen {
		let direction = normalised(self.camera.ray(x, y));
		let from = self.camera.round_at;
		let nearest = -dot(from, direction);
		let clearance = (dot(from, from) - nearest * nearest).max(0.0).sqrt();
		if nearest <= 0.0 || clearance > 1.0 + AIR_ENDS * self.air_height {
			return Seen::NOTHING;
		}
		let toward_sun = dot(direction, self.sun);
		if clearance >= 1.0 {
			let place = plus(from, scaled(direction, nearest));
			let thin = (-(clearance - 1.0) / self.air_height).exp();
			// Fade the last wisps to nothing where the sheet stops.
			let thin = thin
				* smoothstep(
					AIR_ENDS,
					AIR_ENDS - 3.0,
					(clearance - 1.0) / self.air_height,
				);
			let crossed = 2.0 * air_crossed(0.0, self.air_height) * thin;
			let height = dot(normalised(place), self.sun);
			let to_sun = air_crossed(height, self.air_height) * thin;
			let (added, clear) = air_light(crossed, to_sun, scattered_our_way(toward_sun));
			// The light it adds comes in through the ozone and out again. What lies behind the
			// globe's edge shines through the layer twice.
			let left = ozone_left((clearance - 1.0) / self.air_height);
			let view_ozone = left * ozone_crossed(0.0, self.air_height);
			let sun_ozone = left * ozone_crossed(height, self.air_height);
			let added = filtered(added, through_ozone(sun_ozone + view_ozone));
			let clear = filtered(clear, through_ozone(2.0 * view_ozone));
			return Seen {
				ground: false,
				through: [0.0; 3],
				hides: 1.0 - clear[1],
				added,
			};
		}
		let across = (1.0 - clearance * clearance).sqrt();
		let place = plus(from, scaled(direction, nearest - across));
		self.ground(place, direction, across, toward_sun)
	}

	/// The same for a line of sight in `direction` that meets the ground at `place`, steeply or not
	/// (`steep`, 1 straight down to 0 along the ground).
	fn ground(&self, place: Vector, direction: Vector, steep: f32, toward_sun: f32) -> Seen {
		let sun = self.sun;
		let height = dot(place, sun);
		// Right at the edge the line of sight leaves the ground again, and crosses as much air
		// once more.
		let crossed = air_crossed(steep, self.air_height) * (1.0 + (-steep * 22.0).exp());
		let to_sun = air_crossed(height, self.air_height);
		let (air, clear) = air_light(crossed, to_sun, scattered_our_way(toward_sun));
		let view_ozone = ozone_crossed(steep, self.air_height);
		let sun_ozone = ozone_crossed(height, self.air_height);
		let air = filtered(air, through_ozone(sun_ozone + view_ozone));
		let clear = filtered(clear, through_ozone(view_ozone));
		let sunlight = after_air(to_sun, sun_ozone);
		// The blue light of the sky itself falls on everything too.
		let day = smoothstep(-0.12, 0.25, height);
		let skylight: Rgb = [0.030 * day, 0.048 * day, 0.085 * day];

		let sideways = plus(sun, scaled(place, -height));
		let patch = 1.5 * self.apart / self.camera.ground_scale(place);
		// Clouds float above the ground, so a slanting line of sight meets them nearer to us.
		let above = CLOUD_HEIGHT / steep.max(0.18);
		let cloud_place = normalised(plus(place, scaled(direction, -above)));
		let weather = self.maps.weather;
		let stretch = edge_stretch(patch, steep);
		let cloud = average_along(cloud_place, direction, stretch, |place| {
			weather.clouds(self.under_clouds(place), patch / steep.max(FLATTEST))
		});
		let shadow = if height > -0.03 {
			let fall = (CLOUD_HEIGHT / height.max(0.05)).min(LONGEST_SHADOW);
			let above = normalised(plus(place, scaled(sideways, fall)));
			let blocks = average_along(above, direction, stretch, |place| {
				weather.clouds_roughly(self.under_clouds(place), patch + 0.3 * fall)
			});
			1.0 - SHADOW * blocks
		} else {
			1.0
		};

		let direct = height.max(0.0) * shadow;
		let lit: Rgb = std::array::from_fn(|k| sunlight[k] * direct + skylight[k] + NIGHT[k]);
		let mut added: Rgb = [0.0; 3];
		if height > 0.0 {
			let sea = self.maps.ground.sea(place);
			if sea > 0.0 {
				let half = normalised(plus(sun, scaled(direction, -1.0)));
				let facing = dot(half, place).max(0.0);
				let shine = GLINT.0 * facing.powf(GLINT.1) + SHEEN.0 * facing.powf(SHEEN.1);
				// The sea is a better mirror the flatter the light strikes it.
				let mirror = 1.0 + 2.5 * (1.0 - steep).powi(3);
				let shine = sea * shine * mirror * shadow * smoothstep(0.0, 0.12, height);
				added = sunlight.map(|sunlight| sunlight * shine);
			}
		}

		// Clouds see a little past the edge of night, through thinner air.
		let cloud_height = height + 0.05;
		let cloud_sun = after_air(
			0.6 * air_crossed(cloud_height, self.air_height),
			ozone_crossed(cloud_height, self.air_height),
		);
		let slope = if cloud > 0.01 && height > -0.1 {
			let step = 0.004 + patch;
			let towards_sun = normalised(plus(cloud_place, scaled(sideways, step)));
			cloud
				- average_along(towards_sun, direction, stretch, |place| {
					weather.clouds_roughly(self.under_clouds(place), patch)
				})
		} else {
			0.0
		};
		let relief = (1.0 + CLOUD_RELIEF * slope * (1.0 - 0.6 * height.max(0.0))).clamp(0.45, 1.5);
		let bright = CLOUD_WHITE * cloud_height.max(0.0).powf(0.8) * relief;
		// Thin cloud is see-through; thick cloud hides everything.
		let solid = 1.0 - (1.0 - cloud).max(0.0).powf(1.5);
		let mut through = [0.0; 3];
		for k in 0..3 {
			let white = cloud_sun[k] * bright + skylight[k] + NIGHT[k];
			through[k] = lit[k] * (1.0 - solid) * clear[k];
			added[k] = (added[k] * (1.0 - solid) + white * solid) * clear[k] + air[k];
		}
		Seen {
			ground: true,
			through,
			hides: 0.0,
			added,
		}
	}

	/// `place` on the ground, as a place on the map of the clouds, which have drifted over it.
	fn under_clouds(&self, place: Vector) -> Vector {
		let (sin, cos) = self.drift;
		(
			place.0 * cos - place.2 * sin,
			place.1,
			place.2 * cos + place.0 * sin,
		)
	}

	/// The sun as the lens sees it, for a picture `size` pixels big.
	fn sun_in_lens(&self, (width, height): (f32, f32)) -> Option<SunGlare> {
		let (x, y) = project_far(self.camera, self.true_sun)?;
		let unit = width.min(height) / 2.0;
		// It fades as it leaves the picture, or its glare would snap off.
		let inside = smoothstep(0.9 * unit, 0.0, self.camera.outside(x, y));
		let shows = sun_shows(self.camera, self.true_sun) * inside;
		if shows <= 0.0 {
			return None;
		}
		// Next to the globe it shines through the air.
		let above = (self.camera.clearance(self.true_sun) - 1.0).max(0.0) / self.air_height;
		let light = sun_past_edge(above, self.air_height);
		Some(SunGlare {
			x,
			y,
			shows,
			color: std::array::from_fn(|k| SUN_COLOR[k] * light[k]),
			unit,
		})
	}
}

impl Seen {
	/// Empty space.
	const NOTHING: Seen = Seen {
		ground: false,
		through: [0.0; 3],
		hides: 0.0,
		added: [0.0; 3],
	};

	/// The light that reaches the camera from ground that throws back `ground` of its light.
	fn seen_over(self, ground: f32) -> Rgb {
		std::array::from_fn(|k| self.through[k] * ground + self.added[k])
	}
}

impl SunGlare {
	/// The light it spills at `(x, y)` on screen.
	fn at(self, x: f32, y: f32) -> Rgb {
		let far = (x - self.x).hypot(y - self.y) / self.unit;
		let near = 0.9 / (1.0 + (far / 0.055).powi(2));
		let wide = 0.20 * (-far / 0.42).exp();
		self.color.map(|color| self.shows * (near + wide) * color)
	}
}

/// How big the globe is on screen: from its middle to its edge (pixels).
pub fn globe_radius(camera: Camera) -> f32 {
	camera.ground_scale(limb_at(camera, 0.0))
}

/// How much further one look reaches over the ground, away from us, where the ground is seen nearly
/// flat (`steep`, 1 straight down to 0 along it) than the softness of the clouds makes up for. A look
/// is `patch` wide (radians); by the globe's edge it covers a strip many times as long. Clouds there
/// are squeezed finer than the sheet's squares, and would break up into a row of beads.
fn edge_stretch(patch: f32, steep: f32) -> f32 {
	// Even right on the edge, a look reaches only as far as the ground takes to curve away.
	let flattest = patch.sqrt().min(FLATTEST);
	patch / steep.clamp(flattest, FLATTEST) - patch / FLATTEST
}

/// The average of what `look` finds along a strip of ground `stretch` long (radians), which runs in
/// `direction` through `place`.
fn average_along(
	place: Vector,
	direction: Vector,
	stretch: f32,
	look: impl Fn(Vector) -> f32,
) -> f32 {
	if stretch <= 0.0 {
		return look(place);
	}
	let sum: f32 = (0..EDGE_LOOKS)
		.map(|k| {
			let along = (k as f32 + 0.5) / EDGE_LOOKS as f32 - 0.5;
			look(normalised(plus(place, scaled(direction, along * stretch))))
		})
		.sum();
	sum / EDGE_LOOKS as f32
}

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

/// How bright a screen shows `light`: as it is while it is dark, and squeezed more and more towards
/// white, as film does.
fn film(light: f32) -> f32 {
	let squeezed = light * (1.0 + light / (FILM_WHITE * FILM_WHITE)) / (1.0 + 0.55 * light);
	let shown = (1.25 * squeezed).clamp(0.0, 1.0).sqrt();
	// Film deepens its shadows and lifts its lights a little.
	shown + CONTRAST * (smoothstep(0.0, 1.0, shown) - shown)
}

/// The exposure for a picture whose light at places spread over it is `seen`.
fn exposure_for(seen: &[Rgb]) -> f32 {
	let sum: f32 = seen
		.iter()
		.map(|light| (0.3 * light[0] + 0.55 * light[1] + 0.15 * light[2]).min(1.0))
		.sum();
	let average = sum / seen.len().max(1) as f32;
	(EXPOSURE_AIM / average.max(1e-3))
		.powf(EXPOSURE_PULL)
		.clamp(EXPOSURE_LIMITS.0, EXPOSURE_LIMITS.1)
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
	fn film_keeps_the_order_of_shades_and_never_goes_past_white() {
		let shown: Vec<f32> = (0..400).map(|k| film(k as f32 / 50.0)).collect();
		assert_eq!(shown[0], 0.0);
		assert!(shown.windows(2).all(|pair| pair[1] >= pair[0]));
		assert!(shown[399] <= 1.0 && shown[50] > 0.8);
	}

	#[test]
	fn a_dark_picture_is_exposed_longer() {
		let (dark, bright) = (vec![[0.01; 3]; 20], vec![[0.9; 3]; 20]);
		assert_eq!(exposure_for(&dark), EXPOSURE_LIMITS.1);
		assert_eq!(exposure_for(&bright), EXPOSURE_LIMITS.0);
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

	#[test]
	fn clouds_too_fine_for_a_square_are_averaged_by_the_edge() {
		let patch = 0.004;
		// Seen from well above, one look is enough, and right on the edge it still ends somewhere.
		assert_eq!(edge_stretch(patch, 1.0), 0.0);
		assert_eq!(edge_stretch(patch, FLATTEST), 0.0);
		assert!(edge_stretch(patch, 0.0) < 0.1);

		// Clouds in stripes, each pair just as long as the ground one square covers there.
		let steep = 0.1;
		let stripes = |place: Vector| (place.0 * std::f32::consts::TAU * steep / patch).sin();
		let stretch = edge_stretch(patch, steep);
		let strongest = (0..200)
			.map(|k| {
				let place = normalised((k as f32 * 0.0005, 0.0, 1.0));
				average_along(place, (1.0, 0.0, 0.0), stretch, stripes).abs()
			})
			.fold(0.0, f32::max);
		assert!(strongest < 0.5, "stripes show at {strongest}");
	}
}
