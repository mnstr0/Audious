//! The light in the Earth visualizer: sunshine, air, clouds and night, worked out together
//! for any line of sight and drawn as one sheet over the globe.
//!
//! **Air.** A haze thickens towards the globe's edge, where we look through the air at a slant.
//! Its colors aren't painted on: they come from how much air sunlight has crossed (see
//! [`scattered_light`] and [`crate::earth_air`]). So it is blue by day,
//! orange where day meets night with blue above, and it burns round a low sun. Only how solid it
//! looks is our own choice, to keep the middle of the globe clear. The thickest air, right by the
//! edge and a little way out into space, is drawn apart, as it is too fine for a sheet (see
//! [`crate::earth`]).
//!
//! **Sunlight** crossing the air is knocked about by its molecules, blue light much more than
//! red, so what reaches the ground from a low sun is dim and has turned orange. The land shows that
//! color, and so does the sun's shine on the sea (see [`ground_sunlight_table`]); clouds stand above the thickest air and lose less (see
//! [`sunlight_table`]). The light of land and clouds far away turns a little warmer in the same way,
//! as it crosses the air to us (see [`warmed_by_air`]).
//!
//! **Clouds** ([`crate::earth_weather`]) float over the ground, are lit by the same reddened
//! sunlight, brighter on the side facing the sun, and cast shadows away from it. They turn
//! warm at sunset (see [`Light::cloud_sunlight`]), while the ground below fades through blue.
//!
//! **Glow.** Whatever is too bright for the film, such as sunlit storms and the sun's shine on the
//! sea, spills a little light over its surroundings (see [`Light::measure_glow`]), and past the globe's
//! edge into space (see [`Light::spill`]).
//!
//! **Exposure.** Sunlight is thousands of times brighter than a screen. As on film, the
//! brightest parts are squeezed so they whiten gently instead of cutting off (see [`film`]),
//! and the exposure adjusts to how bright the view is (see [`Light::exposure`]).
//!
//! **One sheet.** Everything between the camera and the ground does two things: it lets a
//! share of the ground through, and adds light of its own. That is exactly what one
//! see-through color does when painted over something. So a [`Veil`] says both for one line of
//! sight, and the whole globe needs just one layer of them (see [`crate::earth_sheet`]).

use std::sync::OnceLock;

use crate::earth::EarthColors;
use crate::earth_air::{
	AIR_HEIGHT, Glow, air_crossed, air_light, filtered, ozone_crossed, ozone_left,
	scattered_our_way, sun_past_edge, sunlight_on_ground, through_ozone,
};
use crate::earth_eclipse::{MoonShadow, covered_by_earth, moon_at, moon_shadow};
use crate::earth_globe::{
	Camera, Vector, dot, length, limb_point, normalised, plus, scaled, stretched_unit,
};
use crate::earth_maps::{Maps, Rgb};
use crate::earth_sheet::Ink;
use crate::earth_sky::Sky;
use crate::earth_sky::{flash_place, sun_flash, sun_shows};
use crate::valleys::{lerp, smoothstep};

/// The haze over the globe: how solid it gets at the very edge, and how thick the air is.
const HAZE: f32 = 0.45;
const HAZE_THICK: f32 = 0.22;
/// How solid the thin blue veil of air is that lies over the whole globe, its middle too. Much more
/// than this makes the land look blurry.
const THIN_HAZE: f32 = 0.06;
/// How near the globe's edge (how close the line of sight comes to its middle, 1 at the edge) the
/// haze starts and ends going over from the light where we look to the light over the edge.
const EDGE_AIR: (f32, f32) = (0.7, 0.9);
/// How much of the haze the thickest clouds stand above, seen from straight above. Towards the
/// globe's edge they sink into it, as we look through more and more air to see them.
const HAZE_UNDER_CLOUDS: f32 = 0.6;
/// How squarely we have to look down on clouds (the sine of the angle to the ground) for them to
/// show fully. Nearer the globe's edge they fade into the air, so no bright cloud stops short
/// there.
const CLOUDS_CLEAR: f32 = 0.34;
/// The sine of the sun's angle as its top edge sets (a little below the horizon, as the air
/// bends its light).
const SUNSET: f32 = -0.01454;
/// The dim blue light the sky still gives the ground after sunset: its color and strength, and
/// the sun's angles (as for [`SUNSET`]) where it starts and is full. It never gets weaker towards
/// the day, so it can't show as a stripe between day and night.
const TWILIGHT: Rgb = [0.0001, 0.0003, 0.0009];
const TWILIGHT_REACH: (f32, f32) = (SUNSET - 0.24, SUNSET + 0.1);
/// How bright the air by day is taken to be before film squeezes it, however much of it there is:
/// how solid it looks already says that. And how deep its colors are: a screen's own brightness
/// curve alone would make this 0.45, which looks pale over the dark of space.
const DAY_AIR: f32 = 0.9;
const AIR_DEPTH: f32 = 1.1;
/// Air that shows less strongly than this (1 is as by day) is dimmed further.
const DIM_AIR: f32 = 0.6;
/// The table of the haze's light (see [`haze_light`]): for how many steepnesses and heights of the
/// sun, and from which height (the sine of its angle).
const HAZE_STEEPS: usize = 96;
const HAZE_SUNS: usize = 256;
const HAZE_LOWEST_SUN: f32 = -0.3;
/// The sunlight table's air: how high it reaches and how much higher makes it about a third as
/// thick (Earth radii).
const AIR_TOP: f32 = 0.055;
const AIR_THINNING: f32 = 0.0085;
/// How much red, green and blue light straight down through the air loses to scattering.
/// Blue has the shortest waves and scatters most (as one over the wavelength to the fourth
/// power).
const SCATTERED: Rgb = [0.0115, 0.031, 0.074];
/// The same for dust, which scatters all colors alike.
const DUST: f32 = 0.005;
/// How dark the night side's ground is, next to full daylight, and how much a full Moon adds.
const NIGHT: f32 = 0.0035;
const MOONLIGHT: f32 = 0.012;
/// The night's light on the clouds is a little blue, as our eyes see it.
const MOONLIT: Rgb = [0.75, 0.9, 1.2];
/// How brightly sunlit ground is lit, next to the clouds.
const GROUND: f32 = 1.12;
/// How much light the ground and the clouds get from the sky, next to full sunlight. It is blue, so
/// it is what colors the shadows.
const SKY: Rgb = [0.041, 0.066, 0.117];
/// How much of the sky's blue shows in the color of sunlit land. On flat ground it would cancel out
/// a low sun's orange, but real ground is full of slopes: those facing the sun catch more of it and
/// see less of the sky, and turn gold.
const SKY_ON_SLOPES: f32 = 0.35;

/// How far past the globe's edge its shading reaches (pixels). The light's squares are a few
/// pixels wide, so with less than this some of the bright ground at the edge would peep out from
/// under the night's shading, as dots that come and go as the globe turns.
const OVERHANG: f32 = 2.5;
/// Haze, clouds and shine fade out of the sheet over this last stretch before the globe's edge
/// (Earth radii), or over `LAST_SQUARES` of the sheet's squares if that is wider. The rim's
/// smooth bands take over there: ending in the sheet, they would show the squares' corners as a
/// zigzag.
const LAST_HAZE: f32 = 0.028;
const LAST_SQUARES: f32 = 3.0;

/// How white a cloud in full sunlight is, how dark a shadow it casts, and how strongly its side
/// facing the sun stands out.
const CLOUD_WHITE: f32 = 0.95;
const CLOUD_SHADOW: f32 = 0.72;
const CLOUD_RELIEF: f32 = 1.1;
/// Clouds tower up, so their sides catch a low sun that only skims the ground: how much of its
/// light they get, and the sun's angles (as for [`SUNSET`]) where that starts and is full.
const CLOUD_SIDES: f32 = 0.035;
const CLOUD_SIDES_REACH: (f32, f32) = (SUNSET - 0.09, SUNSET + 0.07);
/// How much of a town's light still glimmers through the thickest clouds.
const TOWN_GLIMMER: f32 = 0.06;
/// How high the clouds are (Earth radii). Real ones are lower; this shows their shadows.
const CLOUD_HEIGHT: f32 = 0.0045;
/// How far their shadows can fall (Earth radii), however low the sun.
const LONGEST_SHADOW: f32 = 0.022;
/// How wide a patch of cloud is averaged, next to how far apart the places looked at are: wide
/// enough that a bright cloud's edge spreads over a few squares of the sheet, or it would look
/// blocky. The same for the clouds' shadows, and how many spots long a patch is at most by the
/// globe's edge.
const CLOUD_SOFT: f32 = 1.5;
const SHADOW_SOFT: f32 = 1.5;
const MOST_SPOTS: f32 = 6.0;

/// The sun's reflection on the sea, from its wide shine to its dazzling middle: how tight each part
/// is, and how strong. They fade out slowly, as waves spread the real one out. One wide
/// bright part alone would be burnt out nearly to its edge, and look like a white ball.
const SHINE: [(f32, f32); 3] = [(22.0, 0.13), (110.0, 0.30), (600.0, 0.80)];
/// The Moon's, at full Moon.
const MOONSHINE: f32 = 0.006;
/// How much stronger both get towards the globe's edge, where we look along the water: it is a
/// better mirror the flatter light strikes it.
const EDGE_MIRROR: f32 = 2.5;

/// The sun's glare in the camera's lens: a tight glow and a wide, faint one. For each, how
/// strong it is at the sun and how far away it has halved (an angle, radians).
const GLARE_GLOWS: [(f32, f32); 2] = [(0.8, 0.026), (0.16, 0.16)];
/// The glare's color out in space, and how far from the sun it reaches (radians). The air turns it
/// a deeper orange as the sun nears the globe's edge (see [`glare_past_edge`]).
const GLARE_COLOR: Rgb = [1.0, 0.76, 0.5];
const GLARE_REACH: f32 = 1.1;
/// What the flash adds to that as the sun crosses the globe's edge (see [`sun_flash`]): a broad
/// bloom, as for [`GLARE_GLOWS`], and a streak level with the edge, as a film camera's lens draws.
/// For the streak: how strong it is, and how far away it has halved along itself and across.
const FLASH_BLOOMS: [(f32, f32); 2] = [(1.0, 0.067), (0.2, 0.285)];
const FLASH_STREAK: (f32, f32, f32) = (0.45, 0.27, 0.011);
/// How bright it all is, next to what turns a screen white.
const FLASH_POWER: f32 = 2.7;
/// Light above this (after exposure) spills into the glow, and how strong that is.
const SPILLS_ABOVE: f32 = 0.4;
const GLOW: f32 = 0.5;
/// How far past the globe's edge the glow reaches into space (Earth radii), and how strongly its
/// faintest part is held back there: a screen shows even very little light as a grey fog.
const SPILL_REACH: f32 = 0.4;
const SPILL_FOG: f32 = 0.15;
/// How quickly bright light whitens on film (see [`film`]), and the brightest light that counts
/// for the exposure, so the sun's glare alone doesn't darken a picture.
const FILM_SPEED: f32 = 1.4;
const BRIGHTEST: f32 = 2.0;
/// The exposure: what the average brightness is brought towards, how far it goes to get
/// there (0 not at all, 1 all the way), and its limits.
const EXPOSURE_AIM: f32 = 0.2;
const EXPOSURE_PULL: f32 = 0.42;
const EXPOSURE_LIMITS: (f32, f32) = (0.55, 1.9);

/// The dimmest and brightest ground a veil is worked out for (see [`Light::veil`]): the
/// darkest sea and bright sand.
const DARK_GROUND: f32 = 0.012;
const BRIGHT_GROUND: f32 = 0.45;
/// Land neither dark nor bright, for which the color of the light on it is worked out.
const MIDDLE_GROUND: f32 = 0.15;

/// The table of how much sunlight reaches the ground has this many heights of the sun in the
/// sky, from `LOWEST_SUN` (the sine of its angle) to overhead.
const SUN_ANGLES: usize = 192;
const LOWEST_SUN: f32 = -0.45;

/// What lies between the camera and what is behind, along one line of sight, as one
/// see-through color.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Veil {
	/// The light it adds (0 to 1, as a screen shows it).
	pub added: Rgb,
	/// How much it hides of what is behind (0 clear, 1 solid).
	pub hides: f32,
}

/// The same in real brightness, before film squeezes it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Raw {
	/// The share of the ground's (or the stars') red, green and blue light that gets through.
	through: Rgb,
	added: Rgb,
	/// How much of the ground is land (0 to 1).
	land: f32,
	/// The air over it, as a screen shows it: its color and how solid it looks (0 to 1).
	air: (Rgb, f32),
	/// How far inside the globe's edge this is: 1 well inside, 0 on the edge and outside.
	inside: f32,
}

impl Raw {
	/// The light that reaches the camera from ground that throws back `ground` of its light.
	fn seen_over(self, ground: f32) -> Rgb {
		std::array::from_fn(|k| ground * self.through[k] + self.added[k])
	}
}

/// A line of sight from the camera, seen from the round globe.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sight {
	/// Which way it goes (one unit long).
	direction: Vector,
	/// How far along it is nearest to the globe's middle, and how near that is.
	nearest: f32,
	clearance: f32,
}

impl Sight {
	fn new(camera: Camera, ray: Vector) -> Self {
		let direction = normalised(ray);
		let from = camera.round_at;
		let nearest = -dot(from, direction);
		Sight {
			direction,
			nearest,
			clearance: (dot(from, from) - nearest * nearest).max(0.0).sqrt(),
		}
	}

	/// How far along it hits the ground. (Only for one that does.)
	fn hits(self) -> f32 {
		self.nearest - (1.0 - self.clearance * self.clearance).max(0.0).sqrt()
	}
}

/// Everything about the light in one frame.
pub struct Light<'a> {
	camera: Camera,
	/// Where the sun and Moon are, as the round globe sees them.
	sun: Vector,
	moon: Vector,
	/// Where the sun really is, and how strong its glare is (0 to 1), once dimmed by the air.
	true_sun: Vector,
	glare: f32,
	/// The color of its glare (see [`glare_past_edge`]).
	glare_color: Rgb,
	/// How strong the flash of the sun crossing the globe's edge is (0 to 1), where its middle
	/// is seen (see [`flash_place`]), and which way is up from the edge there (directions from
	/// the camera).
	flash: (f32, Vector, Vector),
	/// How full the Moon is (0 to 1), less in a lunar eclipse.
	full_moon: f32,
	/// The Moon's shadow on the Earth, in a solar eclipse.
	moon_shadow: Option<MoonShadow>,
	/// The ground's and clouds' maps, once they are ready.
	maps: Option<&'a Maps>,
	/// How far round the clouds have drifted (the sine and cosine of the angle).
	drift: (f32, f32),
	/// The sunlight high up, where the clouds are, and on the ground (see [`sunlight_table`]).
	sunlight: &'static [Rgb],
	ground_sunlight: &'static [Rgb],
	exposure: f32,
	/// The glow of all that is too bright, once it is measured (see [`Light::measure_glow`]).
	glow: Glow,
	/// How far apart the places are that it is looked at (pixels, see [`Light::look_every`]).
	apart: f32,
	/// The colors to draw in.
	colors: EarthColors,
}

impl<'a> Light<'a> {
	/// The light for `camera`, with the sun and Moon in directions `sun` and `moon`, and the
	/// clouds drifted eastwards by `drift` (radians), drawn in `colors`.
	pub fn new(
		camera: Camera,
		sun: Vector,
		moon: Vector,
		drift: f32,
		maps: Option<&'a Maps>,
		colors: EarthColors,
	) -> Self {
		let round_sun = stretched_unit(sun);
		let edge = limb_point(camera, round_sun);
		let middle = flash_place(camera, sun);
		let up = normalised(plus(edge, scaled(middle, -dot(edge, middle))));
		let (glare_color, glare_strength) = glare_past_edge(camera.clearance(sun) - 1.0);
		Light {
			camera,
			sun: round_sun,
			moon: stretched_unit(moon),
			true_sun: sun,
			glare: glare_strength * sun_shows(camera, sun),
			glare_color,
			flash: (sun_flash(camera, sun), middle, up),
			full_moon: (1.0 - dot(sun, moon)) / 2.0,
			moon_shadow: None,
			maps,
			drift: drift.sin_cos(),
			sunlight: sunlight_table(),
			ground_sunlight: ground_sunlight_table(),
			exposure: 1.0,
			glow: Glow::default(),
			apart: 1.0,
			colors,
		}
	}

	/// Set the exposure for a picture reaching from `(left, top)` to `(right, bottom)`: a dark
	/// view is lifted, a bright one held back, as a camera does.
	///
	/// It is worked out from a coarse grid of looks across the picture, so it changes as
	/// smoothly as the view does.
	pub fn expose(&mut self, left: f32, top: f32, right: f32, bottom: f32) {
		const ACROSS: usize = 12;
		let at =
			|from: f32, to: f32, k: usize| from + (to - from) * (k as f32 + 0.5) / ACROSS as f32;
		let mut sum = 0.0;
		for row in 0..ACROSS {
			for column in 0..ACROSS {
				let raw = self.look(at(left, right, column), at(top, bottom, row));
				sum += brightness(raw.seen_over(MIDDLE_GROUND)).min(BRIGHTEST);
			}
		}
		let average = sum / (ACROSS * ACROSS) as f32;
		self.exposure = (EXPOSURE_AIM / average.max(1e-3))
			.powf(EXPOSURE_PULL)
			.clamp(EXPOSURE_LIMITS.0, EXPOSURE_LIMITS.1);
	}

	/// The glow that everything too bright in a picture `size` pixels big spills over what is round
	/// it. That takes thousands of looks, so it is only for work in the background.
	pub fn measure_glow(&mut self, size: (f32, f32)) -> Glow {
		let apart = self.apart;
		// Each look stands for a wide patch, so clouds are averaged over as much.
		self.apart = Glow::apart(size.0);
		let seen = Glow::looks(self.camera, size, |x, y| {
			self.look(x, y).seen_over(MIDDLE_GROUND)
		});
		self.apart = apart;
		Glow::new(self.camera, size, &seen, self.exposure, SPILLS_ABOVE)
	}

	/// Show `glow` in the picture (see [`Light::measure_glow`]).
	pub fn set_glow(&mut self, glow: Glow) {
		self.glow = glow;
	}

	/// How far past the globe's edge the sheet's shading may show, corners of its squares
	/// included (pixels).
	pub fn overhang(&self) -> f32 {
		OVERHANG.max(self.apart) + 1.5 * self.apart
	}

	/// Let the eclipse in `sky`, if there is one, take its light away.
	pub fn eclipse(&mut self, sky: Sky) {
		self.moon_shadow = moon_shadow(sky);
		self.full_moon *= 1.0 - covered_by_earth(sky, moon_at(sky));
	}

	/// How much of the sun the Moon leaves uncovered at `place` (1 except in an eclipse).
	fn uncovered(&self, place: Vector) -> f32 {
		self.moon_shadow
			.map_or(1.0, |shadow| 1.0 - shadow.covered(place))
	}

	/// Get ready to be looked at every `apart` pixels. Clouds are then averaged over that
	/// distance, so none slip through in between.
	pub fn look_every(&mut self, apart: f32) {
		self.apart = apart;
	}

	/// The camera it is for.
	pub fn camera(&self) -> Camera {
		self.camera
	}

	/// Where the sun is, as the round globe sees it.
	pub fn sun(&self) -> Vector {
		self.sun
	}

	/// The exposure (see [`Light::expose`]): 1 as it comes, more is brighter.
	pub fn exposure(&self) -> f32 {
		self.exposure
	}

	/// What to paint over whatever is at `(x, y)` on screen.
	///
	/// Film squeezes bright light, so the same ground shows less through a bright haze than a
	/// dark one. The veil is made to come out exactly right for the darkest and for bright
	/// ground, and everything between follows.
	pub fn veil(&self, x: f32, y: f32) -> Veil {
		let raw = self.look(x, y);
		let glare = self.glare(x, y);
		// It ends with the globe: from there on it is painted apart (see [`Light::spill`]).
		let glow = self.glow.at(x, y).map(|glow| GLOW * glow * raw.inside);
		let shown = |ground: f32| -> Rgb {
			let light = raw.seen_over(ground);
			std::array::from_fn(|k| film(light[k] * self.exposure + glow[k]))
		};
		let (dark, bright) = (shown(DARK_GROUND), shown(BRIGHT_GROUND));
		let (dark_plain, bright_plain) = (film(DARK_GROUND), film(BRIGHT_GROUND));
		let contrast = |k: usize| (bright[k] - dark[k]) / (bright_plain - dark_plain);
		let through = if raw.through == [1.0; 3] && raw.added == [0.0; 3] {
			1.0
		} else {
			(0.35 * contrast(0) + 0.45 * contrast(1) + 0.2 * contrast(2)).clamp(0.0, 1.0)
		};
		let (tint, keeps) = self.tint(raw);
		let lit = self.colors.lit(std::array::from_fn(|k| {
			(dark[k] - through * dark_plain + tint[k]).clamp(0.0, 1.0 - through * keeps)
				* raw.inside
		}));
		let glare = self.colors.lit(
			self.glare_color
				.map(|color| glare * color.powf(1.0 - glare)),
		);
		// The air lies over the ground, and the glare over everything, in the lens itself.
		let (air, solid) = raw.air;
		let added: Rgb = std::array::from_fn(|k| {
			let hazy = lit[k] * (1.0 - solid) + air[k] * solid;
			hazy + glare[k] * (1.0 - hazy)
		});
		// Nothing can add more light than it hides.
		let most = added[0].max(added[1]).max(added[2]);
		Veil {
			added,
			hides: (1.0 - through * keeps * (1.0 - solid)).max(most),
		}
	}

	/// The glow at `(x, y)` on screen that spills past the globe's edge into space. It takes over
	/// gently where that of [`Light::veil`] fades out, just inside the edge, so no line shows.
	pub fn spill(&self, x: f32, y: f32) -> Ink {
		let sight = Sight::new(self.camera, self.camera.ray(x, y));
		if sight.nearest <= 0.0 {
			return [0.0; 4];
		}
		let outside = 1.0 - self.inside(sight.clearance);
		let shows = outside * smoothstep(1.0 + SPILL_REACH, 1.0, sight.clearance);
		if shows <= 0.0 {
			return [0.0; 4];
		}
		let glow = self.glow.at(x, y).map(|glow| film(GLOW * glow));
		let most = strongest(glow);
		let shows = shows * most / (most + SPILL_FOG);
		let [r, g, b] = self.colors.lit(glow.map(|glow| shows * glow));
		// It hides no more than it has to, so the stars stay in sight.
		[r, g, b, r.max(g).max(b)]
	}

	/// How far inside the globe's edge a line of sight is that comes this close to its middle (Earth
	/// radii): 1 well inside, 0 on the edge and outside.
	fn inside(&self, clearance: f32) -> f32 {
		let pixel = length(self.camera.round_at) / self.camera.focal;
		let last = LAST_HAZE.max(LAST_SQUARES * self.apart * pixel);
		smoothstep(1.0, 1.0 - last, clearance)
	}

	/// What the color of the light on land adds to it, as a screen shows it: gold where the sun is
	/// low, and blue in the shadows, where only the sky's light falls. And how much of the ground
	/// still shows (0 to 1). The sea is so dark that the light in the air over it hides its own.
	///
	/// One see-through color lets as much red through as blue, so this has to be added. Gold is
	/// mostly a lack of blue, though: there, as much of the ground is hidden as blue is missing,
	/// and its red and green are added back.
	fn tint(&self, raw: Raw) -> (Rgb, f32) {
		let even = brightness(raw.through);
		if raw.land <= 0.0 || raw.through == [even; 3] {
			return ([0.0; 3], 1.0);
		}
		let shown = |through: f32| film(MIDDLE_GROUND * through * self.exposure);
		let plain = shown(even);
		let [red, _, blue] = raw.through.map(shown);
		let missing = if red > blue {
			(plain - blue).max(0.0)
		} else {
			0.0
		};
		let added = raw.through.map(|through| {
			// Right for ground neither dark nor bright.
			raw.land * (shown(through) - (plain - missing)).max(0.0)
		});
		(added, 1.0 - raw.land * missing / plain.max(1e-6))
	}

	/// How strong the sun's glare is at `(x, y)` on screen (0 to 1), its flash by the globe's
	/// edge included.
	pub fn glare(&self, x: f32, y: f32) -> f32 {
		let (flash, middle, up) = self.flash;
		if self.glare <= 0.0 && flash <= 0.0 {
			return 0.0;
		}
		// The angle from the sun, or near enough: the straight distance between directions.
		let ray = normalised(self.camera.true_ray(x, y));
		let away = plus(ray, scaled(self.true_sun, -1.0));
		let angle = length(away);
		let sum: f32 = GLARE_GLOWS
			.iter()
			.map(|(strength, half)| strength / (1.0 + (angle / half).powi(2)))
			.sum();
		let glare = self.glare * sum.min(1.0) * smoothstep(GLARE_REACH, 0.0, angle);
		if flash <= 0.0 {
			return glare;
		}
		let away = plus(ray, scaled(middle, -1.0));
		let angle = length(away);
		let bloom: f32 = FLASH_BLOOMS
			.iter()
			.map(|(strength, half)| strength / (1.0 + (angle / half).powi(2)))
			.sum();
		let across = dot(away, up);
		let along = (angle * angle - across * across).max(0.0).sqrt();
		let (strength, half_along, half_across) = FLASH_STREAK;
		let streak =
			strength / (1.0 + (along / half_along).powi(2) + (across / half_across).powi(2));
		// The streak goes as the flash squared, so it is gone before the round glow is.
		let streak = streak * flash;
		// Like film, it nears full white ever more slowly, so the white has no hard edge. As the
		// flash goes, the white shrinks towards the sun instead of turning grey.
		let light = FLASH_POWER * flash * (bloom + streak);
		let bright = (1.0 - (-light).exp()) * smoothstep(1.3 * GLARE_REACH, 0.0, angle);
		// Two lights together, never more than white.
		1.0 - (1.0 - glare) * (1.0 - bright)
	}

	/// How much of a small light on the ground at `p` (a town) gets through the clouds.
	pub fn through_clouds(&self, p: Vector) -> f32 {
		town_through(self.cloud(p, 0.0))
	}

	/// How thick the clouds are over `p`, after their drift, on average over a patch `across` wide
	/// (an angle, radians).
	fn cloud(&self, p: Vector, across: f32) -> f32 {
		self.maps.map_or(0.0, |maps| {
			maps.clouds().clouds(self.under_clouds(p), across)
		})
	}

	/// The same, much quicker but less smooth: good enough for a shadow's soft edge.
	fn cloud_roughly(&self, p: Vector, across: f32) -> f32 {
		self.maps.map_or(0.0, |maps| {
			maps.clouds().clouds_roughly(self.under_clouds(p), across)
		})
	}

	/// `p` on the globe, as a place on the map of the clouds, which have drifted over it.
	fn under_clouds(&self, p: Vector) -> Vector {
		let (sin, cos) = self.drift;
		(p.0 * cos - p.2 * sin, p.1, p.2 * cos + p.0 * sin)
	}

	/// The same for the clouds seen at `p` along `direction`, on average over what lies between
	/// there and the next place looked at. Towards the globe's edge the ground is seen at a slant,
	/// so that patch is long and thin: it is looked at in several spots in a row.
	fn cloud_seen(&self, p: Vector, direction: Vector, slant: f32) -> f32 {
		let across = CLOUD_SOFT * self.apart / self.camera.ground_scale(p);
		let long = (1.0 / slant).clamp(1.0, MOST_SPOTS);
		// Along the ground, away from the camera.
		let away = normalised(plus(direction, scaled(p, -dot(p, direction))));
		// One spot in the middle and more on either side. The outermost count only as far as the
		// patch reaches over them: were they to join all at once, that would show as a line
		// across the clouds.
		let (mut sum, mut side) = (self.cloud(p, across), 1.0);
		loop {
			let share = ((long + 1.0) / 2.0 - side).min(1.0);
			if share <= 0.0 {
				return sum / long;
			}
			for along in [-side * across, side * across] {
				sum += share * self.cloud(normalised(plus(p, scaled(away, along))), across);
			}
			side += 1.0;
		}
	}

	/// The light along the line of sight at `(x, y)` on screen.
	fn look(&self, x: f32, y: f32) -> Raw {
		let sight = Sight::new(self.camera, self.camera.ray(x, y));
		let Sight {
			direction,
			nearest,
			clearance,
		} = sight;
		// The globe's own edge is smoothed over a pixel, so its shading reaches a little past it.
		// Otherwise its bright ground would show there as a dotted line on the night side.
		let pixel = length(self.camera.round_at) / self.camera.focal;
		let overhang = OVERHANG.max(self.apart);
		if nearest <= 0.0 || clearance >= 1.0 + overhang * pixel {
			return Raw {
				through: [1.0; 3],
				added: [0.0; 3],
				land: 0.0,
				air: ([0.0; 3], 0.0),
				inside: 0.0,
			};
		}
		// Where the line of sight comes nearest to the globe's middle: on its visible edge, right
		// over the edge, or level with it.
		let closest = plus(self.camera.round_at, scaled(direction, nearest));
		let inside = self.inside(clearance);
		let place = normalised(plus(self.camera.round_at, scaled(direction, sight.hits())));
		let facing = lerp(
			dot(place, self.sun),
			dot(closest, self.sun),
			smoothstep(EDGE_AIR.0, EDGE_AIR.1, clearance),
		);
		let (color, solid) = self.air(clearance, facing, dot(direction, self.sun));
		// In an eclipse, the air has less light to scatter too.
		let air = (color, solid * inside * self.uncovered(place));
		self.ground(place, direction, air, inside)
	}

	/// The haze over the globe, as a screen shows it: its color and how solid it looks. `clearance`
	/// is how close the line of sight comes to the globe's middle (1 at its edge), `facing` how much
	/// the sun faces the air there (as for [`SUNSET`]), and `toward_sun` how directly we look
	/// towards the sun (1 to -1).
	fn air(&self, clearance: f32, facing: f32, toward_sun: f32) -> (Rgb, f32) {
		// The more slantwise we look down, the more air there is in the way. Squaring it keeps the
		// middle of the globe clear, but for a thin veil.
		let steep = (1.0 - clearance * clearance).max(1e-4).sqrt();
		let solid = THIN_HAZE + HAZE * (1.0 - (-HAZE_THICK * (1.0 / steep - 1.0).powi(2)).exp());
		let (color, lit) = air_shown(haze_light(steep, facing), toward_sun);
		(self.colors.lit(color), solid * lit)
	}

	/// The light from the ground at `place` and the clouds over it, seen along `direction`,
	/// before the air covers it.
	/// `air` is the haze over it, which the clouds partly stand above, and `inside` fades out all
	/// that is added to the ground by the globe's edge (1 well inside it, 0 on it).
	fn ground(&self, place: Vector, direction: Vector, air: (Rgb, f32), inside: f32) -> Raw {
		let up = dot(place, self.sun);
		let uncovered = self.uncovered(place);
		let sun = in_table(self.ground_sunlight, up).map(|light| light * uncovered);
		let facing = up.max(0.0);
		// Light from the sky, which lasts a little after sunset.
		let sky = sky_light(up).map(|light| light * uncovered);
		let moon = self.full_moon * dot(place, self.moon).max(0.0);
		let night = NIGHT + MOONLIGHT * moon;
		// The clouds are a little above the ground, so a slanting look meets them earlier.
		let steep = -dot(place, direction);
		let slant = steep.max(0.15);
		let above = plus(place, scaled(direction, -CLOUD_HEIGHT / slant));
		let cloud = self.cloud_seen(above, direction, steep.max(1e-3));
		// A little way towards the sun: what is there shades this place.
		let across = plus(self.sun, scaled(place, -up));
		let patch = self.apart / self.camera.ground_scale(place);
		let shading = if up > -0.1 {
			let fall = shadow_reach(up);
			let towards = normalised(plus(place, scaled(across, fall)));
			self.cloud_roughly(towards, SHADOW_SOFT * patch + 0.3 * fall)
		} else {
			0.0
		};
		// Where the clouds get thinner towards the sun, their side catches its light; where they
		// get thicker, others stand in the way.
		let slope = if cloud > 0.01 && up > -0.1 {
			let patch = CLOUD_SOFT * patch;
			let towards = normalised(plus(above, scaled(across, 0.004 + patch)));
			cloud - self.cloud_roughly(towards, patch)
		} else {
			0.0
		};
		let relief = (1.0 + CLOUD_RELIEF * slope * (1.0 - 0.6 * up.max(0.0))).clamp(0.45, 1.5);

		// Low sun lights slanted ground a little more than a flat floor would get.
		let facing = low_sun_boost(facing);
		let shadow = 1.0 - CLOUD_SHADOW * shading;
		let solid = hidden_by(cloud) * smoothstep(0.0, CLOUDS_CLEAR, steep) * inside;
		let cloud_sun = self.cloud_sunlight(up).map(|light| light * uncovered);
		let cloud_light =
			|k: usize| CLOUD_WHITE * (cloud_sun[k] * relief + sky[k]) + night * MOONLIT[k];
		let sea = self.maps.map_or(1.0, |maps| maps.sea(place));
		// Only land shows the color of the sun's light. On the sea it would leave a warm stripe
		// between day and night.
		let lit = sun.map(|light| facing * lerp(light, brightness(sun), sea));
		let shine = if sea > 0.0 {
			self.shine(place, direction, sea * shadow * uncovered)
		} else {
			[0.0; 3]
		};
		let (from, to) = TWILIGHT_REACH;
		let dusk = smoothstep(from, to, up);
		let glow = TWILIGHT.map(|color| dusk * color);
		let (color, haze) = air;
		let ground = ground_light(lit.map(|light| GROUND * light * shadow), sky, night, sea);
		let far_ground = warmed_by_air(ground, self.ground_sunlight, steep);
		let shine = warmed_by_air(shine, self.ground_sunlight, steep);
		// Clouds stand above the thickest air.
		let clouds = warmed_by_air(std::array::from_fn(cloud_light), self.sunlight, steep);
		Raw {
			// The sea is so dark that the light in the air over it hides its own color.
			through: std::array::from_fn(|k| {
				(lerp(far_ground[k], ground[k], sea) * (1.0 - solid)).min(1.0)
			}),
			added: std::array::from_fn(|k| {
				clouds[k] * solid + (shine[k] + glow[k]) * (1.0 - solid) * inside
			}),
			air: (
				color,
				haze * (1.0 - HAZE_UNDER_CLOUDS * solid * smoothstep(0.1, 0.55, steep)),
			),
			land: 1.0 - sea,
			inside,
		}
	}

	/// The sun's and Moon's reflection on the sea at `place`, seen along `direction`, where
	/// `strength` (0 to 1) of it can shine. Waves tilt the water every way a little, so it is
	/// a soft patch rather than a mirror image.
	fn shine(&self, place: Vector, direction: Vector, strength: f32) -> Rgb {
		let strength = strength * mirror(-dot(place, direction));
		// How nearly the water has to lie flat to reflect a light in direction `to` at the
		// camera (1 exactly flat).
		let flat = |to: Vector| dot(normalised(plus(to, scaled(direction, -1.0))), place).max(0.0);
		let up = dot(place, self.sun);
		let mut shine = [0.0; 3];
		if up > 0.0 {
			let flatness = flat(self.sun);
			let sun: f32 = SHINE
				.iter()
				.map(|(tight, bright)| bright * tight_shine(flatness, *tight))
				.sum();
			// It comes from the water, under all of the air.
			let sunlight = in_table(self.ground_sunlight, up);
			shine = sunlight.map(|light| light * sun * strength * smoothstep(0.0, 0.12, up));
		}
		let moon_up = dot(place, self.moon);
		if moon_up > 0.0 && up < 0.0 {
			let moon = MOONSHINE * self.full_moon * tight_shine(flat(self.moon), 130.0) * strength;
			shine = shine.map(|light| light + moon * smoothstep(0.0, -0.15, up));
		}
		shine
	}

	/// How much sunlight falls on the clouds where the sun is `up` in the sky (as for
	/// [`Light::sunlight`]): white by day, then cream, orange and a dull red as it sets.
	fn cloud_sunlight(&self, up: f32) -> Rgb {
		let facing = low_sun_boost(up.max(0.0));
		let (from, to) = CLOUD_SIDES_REACH;
		let sides = CLOUD_SIDES * smoothstep(from, to, up);
		let caught = facing + sides * (1.0 - facing);
		self.sunlight(up).map(|light| light * caught)
	}

	/// How much sunlight gets to the clouds where the sun is `up` in the sky
	/// (the sine of its angle above the horizon).
	fn sunlight(&self, up: f32) -> Rgb {
		in_table(self.sunlight, up)
	}
}

/// What `table` (see [`sun_table`]) says for a sun `up` in the sky (the sine of its angle).
fn in_table(table: &[Rgb], up: f32) -> Rgb {
	let place = ((up - LOWEST_SUN) / (1.0 - LOWEST_SUN)).clamp(0.0, 1.0) * (SUN_ANGLES - 1) as f32;
	let left = (place as usize).min(SUN_ANGLES - 2);
	let (a, b) = (table[left], table[left + 1]);
	std::array::from_fn(|k| a[k] + (b[k] - a[k]) * (place - left as f32))
}

/// The color of the glare of a sun seen `above` the globe's edge (Earth radii), and how much of its
/// strength the air there leaves (0 to 1). The flash of a sun crossing the edge only takes on the
/// color: it is so bright that it burns out the film either way.
fn glare_past_edge(above: f32) -> (Rgb, f32) {
	let light = sun_past_edge(above.max(0.0) / AIR_HEIGHT, AIR_HEIGHT);
	let most = strongest(light);
	let color = std::array::from_fn(|k| GLARE_COLOR[k] * light[k] / most);
	(color, most)
}

/// What the air does to the color of light on its way up to us from far away: `table` says how much
/// of each color is left after crossing the same air (see [`sun_table`]), where we look down at
/// `steep` (1 straight down to 0 along the ground). Only the color changes, as the haze already
/// hides what is far away (see [`Light::air`]).
fn warmed_by_air(light: Rgb, table: &[Rgb], steep: f32) -> Rgb {
	let warmed = filtered(light, in_table(table, steep));
	let paler = brightness(light) / brightness(warmed).max(1e-9);
	warmed.map(|light| light * paler)
}

/// How much of the ground a `cloud` this thick (0 to 1) hides: thin cloud is see-through, and
/// thick cloud hides everything.
fn hidden_by(cloud: f32) -> f32 {
	1.0 - (1.0 - cloud).max(0.0).powf(1.5)
}

/// How much of a town's light gets through a `cloud` this thick (0 to 1). Clouds hide it as they
/// do the ground, so they show against the lights even where they are too dark to see themselves.
fn town_through(cloud: f32) -> f32 {
	1.0 - (1.0 - TOWN_GLIMMER) * hidden_by(cloud)
}

/// The light of the sky itself where the sun is `up` in it (the sine of its angle). It lasts a
/// little after sunset.
fn sky_light(up: f32) -> Rgb {
	SKY.map(|sky| sky * smoothstep(-0.12, 0.25, up))
}

/// The light on ground that gets `direct` sunlight, and the light of the `sky` and the `night`. Its
/// color on land is that of slopes facing the sun (see [`SKY_ON_SLOPES`]), its brightness that of
/// flat ground. `sea` is how much of the ground is water (0 to 1), which has no slopes.
fn ground_light(direct: Rgb, sky: Rgb, night: f32, sea: f32) -> Rgb {
	let with_sky =
		|share: f32| -> Rgb { std::array::from_fn(|k| direct[k] + share * sky[k] + night) };
	let color = with_sky(lerp(SKY_ON_SLOPES, 1.0, sea));
	let brighter = brightness(with_sky(1.0)) / brightness(color);
	color.map(|light| light * brighter)
}

/// How far towards the sun the cloud is whose shadow falls on a place (Earth radii) where the sun
/// is `up` in the sky (the sine of its angle): the lower the sun, the further.
fn shadow_reach(up: f32) -> f32 {
	(CLOUD_HEIGHT / up.max(0.05)).min(LONGEST_SHADOW)
}

/// How much light a slope gets where a flat floor would get `facing` (0 to 1): a little more
/// when the sun is low.
fn low_sun_boost(facing: f32) -> f32 {
	facing * (1.35 - 0.35 * facing)
}

/// The light that sunlit air sends our way for each bit its molecules scatter towards us, and for
/// each bit its haze does (see [`scattered_our_way`]).
type AirLight = [Rgb; 2];

/// How the air looks on a screen `up` over the globe's edge (in [`AIR_HEIGHT`]s): its color, and how
/// strongly it shows (0 dark to 1 as by day). `facing` is how much the sun faces the air there (as
/// for [`SUNSET`]) and `toward_sun` how directly we look towards the sun (1 to -1).
pub fn air_over_edge(up: f32, facing: f32, toward_sun: f32) -> (Rgb, f32) {
	air_shown(scattered_light(0.0, up, facing), toward_sun)
}

/// The same for air whose light is `air`.
fn air_shown([by_molecules, by_haze]: AirLight, toward_sun: f32) -> (Rgb, f32) {
	let (molecules, haze) = scattered_our_way(toward_sun);
	let light: Rgb = std::array::from_fn(|k| molecules * by_molecules[k] + haze * by_haze[k]);
	let most = strongest(light);
	let bright = film(most);
	let full = (bright / film(DAY_AIR)).min(1.0);
	// Before dawn, the air would glow like embers otherwise.
	let lit = full * smoothstep(0.0, DIM_AIR, full);
	if lit < 1e-3 {
		return ([0.0; 3], 0.0);
	}
	// Squeezing each color of light by itself would turn bright air grey. So only the strongest
	// is, and the others keep their place next to it. None may go past the brightest a screen can
	// show, or the others would catch up with it and turn a fading orange sunset olive green.
	let shown = (bright / lit).min(1.0);
	(
		light.map(|light| shown * (light / most).powf(AIR_DEPTH)),
		lit,
	)
}

/// The sunlight that air scatters towards us, brought to [`DAY_AIR`] by day. The line of sight meets
/// the ground at `steep` (1 straight down to 0 along it), or passes `up` over it (in
/// [`AIR_HEIGHT`]s). `facing` is as for [`air_over_edge`].
///
/// The light comes in through the ozone layer, which keeps the twilight blue.
fn scattered_light(steep: f32, up: f32, facing: f32) -> AirLight {
	let thin = (-up).exp();
	// Right at the edge the line of sight leaves the air again, and crosses as much once more.
	let crossed = air_crossed(steep, AIR_HEIGHT) * (1.0 + (-steep * 22.0).exp()) * thin;
	let light = |facing: f32, our_way: (f32, f32)| {
		let (added, _) = air_light(crossed, air_crossed(facing, AIR_HEIGHT) * thin, our_way);
		// A camera takes the light of day for white, ozone and all, so only what a lower sun's
		// light crosses on top of that changes the color.
		let ozone = ozone_crossed(facing, AIR_HEIGHT) - 1.0;
		filtered(added, through_ozone(ozone_left(up) * ozone))
	};
	let day = strongest(light(1.0, scattered_our_way(0.0)));
	let exposure = DAY_AIR / day.max(1e-9);
	[(1.0, 0.0), (0.0, 1.0)].map(|part| light(facing, part).map(|light| light * exposure))
}

/// [`scattered_light`] over the ground, looked up in a table, as it is needed for every spot of the
/// haze.
fn haze_light(steep: f32, facing: f32) -> AirLight {
	static TABLE: OnceLock<Vec<AirLight>> = OnceLock::new();
	let table = TABLE.get_or_init(|| {
		(0..HAZE_STEEPS * HAZE_SUNS)
			.map(|k| {
				let steep = (k / HAZE_SUNS) as f32 / (HAZE_STEEPS - 1) as f32;
				let sun = (k % HAZE_SUNS) as f32 / (HAZE_SUNS - 1) as f32;
				let facing = HAZE_LOWEST_SUN + (1.0 - HAZE_LOWEST_SUN) * sun;
				scattered_light(steep * steep, 0.0, facing)
			})
			.collect()
	});
	// Which entries it lies between, and how far along.
	let between = |share: f32, entries: usize| {
		let place = share.clamp(0.0, 1.0) * (entries - 1) as f32;
		let low = (place as usize).min(entries - 2);
		(low, place - low as f32)
	};
	let (row, down) = between(steep.max(0.0).sqrt(), HAZE_STEEPS);
	let sun = (facing - HAZE_LOWEST_SUN) / (1.0 - HAZE_LOWEST_SUN);
	let (column, across) = between(sun, HAZE_SUNS);
	let at = |row: usize, column: usize| &table[row * HAZE_SUNS + column];
	let corners = [
		(at(row, column), (1.0 - down) * (1.0 - across)),
		(at(row, column + 1), (1.0 - down) * across),
		(at(row + 1, column), down * (1.0 - across)),
		(at(row + 1, column + 1), down * across),
	];
	std::array::from_fn(|part| {
		std::array::from_fn(|k| {
			corners
				.iter()
				.map(|(air, share)| share * air[part][k])
				.sum()
		})
	})
}

/// The strongest of a light's three colors.
fn strongest(light: Rgb) -> f32 {
	light[0].max(light[1]).max(light[2])
}

/// How much sunlight gets to the clouds for each height of the sun in the sky (see
/// [`Light::sunlight`]), worked out once.
fn sunlight_table() -> &'static [Rgb] {
	static TABLE: OnceLock<Vec<Rgb>> = OnceLock::new();
	TABLE.get_or_init(|| {
		sun_table(|up| {
			let air = air_towards_sun(up);
			SCATTERED.map(|scattered| (-air * (scattered + DUST)).exp())
		})
	})
}

/// The same for the ground, under all of the air (see [`sunlight_on_ground`]).
fn ground_sunlight_table() -> &'static [Rgb] {
	static TABLE: OnceLock<Vec<Rgb>> = OnceLock::new();
	TABLE.get_or_init(|| sun_table(sunlight_on_ground))
}

/// `light` for each height of the sun in the sky, from [`LOWEST_SUN`] to overhead.
fn sun_table(light: impl Fn(f32) -> Rgb) -> Vec<Rgb> {
	(0..SUN_ANGLES)
		.map(|k| LOWEST_SUN + (1.0 - LOWEST_SUN) * k as f32 / (SUN_ANGLES - 1) as f32)
		.map(light)
		.collect()
}

/// How much air sunlight crosses to reach the ground, next to coming straight down, where the
/// sun is `up` in the sky (the sine of its angle above the horizon). Where the Earth is in the
/// way, far too much for any light to get through.
fn air_towards_sun(up: f32) -> f32 {
	const PARTS: usize = 200;
	let top = 1.0 + AIR_TOP;
	let way = -up + (up * up + top * top - 1.0).max(0.0).sqrt();
	let part = way / PARTS as f32;
	(0..PARTS)
		.map(|k| {
			let far = (k as f32 + 0.5) * part;
			let middle = (1.0 + far * far + 2.0 * far * up).sqrt();
			// Below the ground counts as ever thicker air, so the Earth's shadow has a soft
			// edge.
			(-(middle - 1.0) / AIR_THINNING).min(6.0).exp() * part / AIR_THINNING
		})
		.sum()
}

/// How much more of a light the sea reflects where we look down on it at `steep` (1 straight down
/// to 0 along it), next to straight down.
fn mirror(steep: f32) -> f32 {
	1.0 + EDGE_MIRROR * (1.0 - steep).clamp(0.0, 1.0).powi(3)
}

/// How much of a reflection shows where the water lies `flatness` (0 to 1) as it should for a
/// mirror: the larger `tight` is, the closer to 1 it has to be. (The same as raising it to that
/// power, but quick to work out.)
fn tight_shine(flatness: f32, tight: f32) -> f32 {
	let off = tight * (1.0 - flatness);
	if off > 9.0 { 0.0 } else { (-off).exp() }
}

/// How bright a color looks: mostly its green.
fn brightness(color: Rgb) -> f32 {
	0.25 * color[0] + 0.55 * color[1] + 0.2 * color[2]
}

/// Real brightness `light` as film shows it, 0 to 1 on a screen: dim light almost as it is,
/// bright light squeezed more and more as it nears white. (Looked up in a table, as it is needed
/// many times for every spot of the picture.)
fn film(light: f32) -> f32 {
	const SHADES: usize = 2048;
	const MOST: f32 = 4.0;
	static TABLE: OnceLock<Vec<f32>> = OnceLock::new();
	let table = TABLE.get_or_init(|| {
		(0..=SHADES)
			.map(|k| {
				let light = MOST * (k as f32 / SHADES as f32).powi(2);
				// The last step is a screen's own brightness curve.
				(1.0 - (-FILM_SPEED * light).exp()).powf(1.0 / 2.2)
			})
			.collect()
	});
	let at = (light.clamp(0.0, MOST) / MOST).sqrt() * SHADES as f32;
	let low = (at as usize).min(SHADES - 1);
	table[low] + (table[low + 1] - table[low]) * (at - low as f32)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::earth_globe::{Aim, project, surface};
	use crate::earth_shots::compass;

	/// A camera three Earth radii out over `longitude`, looking straight down.
	fn camera_at(longitude: f32) -> Camera {
		camera_over(surface(longitude, 0.3))
	}

	fn camera_over(place: Vector) -> Camera {
		let aim = Aim {
			at: scaled(place, 3.0),
			forward: scaled(place, -1.0),
			up: compass(place).1,
			zoom: 2.0,
		};
		Camera::new(aim, 0.0, 0.0, 800.0, 400.0)
	}

	/// The light on a globe with no clouds or land, sunlit from straight above `sun`.
	fn light(camera: Camera, sun: Vector) -> Light<'static> {
		let mut light = Light::new(
			camera,
			sun,
			scaled(sun, -1.0),
			0.0,
			None,
			EarthColors::Natural,
		);
		light.expose(0.0, 0.0, 800.0, 400.0);
		light
	}

	#[test]
	fn film_never_gets_darker_with_more_light_nor_past_white() {
		let mut last = film(0.0);
		assert!(last.abs() < 1e-6);
		for step in 1..200 {
			let shown = film(step as f32 / 20.0);
			assert!(shown >= last && shown <= 1.0, "{shown} after {last}");
			last = shown;
		}
	}

	#[test]
	fn low_sunlight_turns_orange_and_then_goes_out() {
		let c = camera_at(0.0);
		let light = light(c, c.round_at);
		// How much more red than blue is left of it, the lower the sun the more.
		let redness = |up: f32| {
			let [r, g, b] = light.sunlight(up);
			assert!(r >= g && g >= b);
			r / b
		};
		assert!(redness(1.0) < 1.2, "nearly white at noon");
		assert!(redness(0.02) > 2.0, "orange when low");
		assert!(redness(-0.01) > redness(0.02), "reddest at sunset");
		assert!(brightness(light.sunlight(-0.3)) < 1e-3, "dark at night");
	}

	#[test]
	fn no_warm_stripe_shows_on_the_sea_between_night_and_day() {
		let c = camera_at(0.0);
		// Straight down on the sea, as the sun climbs from deep night to day.
		let sea = |up: f32| {
			let place = scaled(c.forward, -1.0);
			let sun = plus(scaled(place, up), scaled(c.up, (1.0 - up * up).sqrt()));
			let mut light = light(c, sun);
			light.sun = sun;
			// A new Moon: moonlight would fade as the Moon sets, which is not what this is about.
			light.full_moon = 0.0;
			light.ground(place, c.forward, ([0.0; 3], 0.0), 1.0)
		};
		let mut last = 0.0;
		for step in -40..=20 {
			let up = step as f32 / 100.0;
			let raw = sea(up);
			let seen = brightness(raw.seen_over(DARK_GROUND));
			assert!(seen >= last - 1e-6, "{seen} after {last} at {up}");
			last = seen;
			if up < SUNSET {
				assert!(raw.added[2] >= raw.added[0], "{:?} at {up}", raw.added);
			}
		}
		let [red, _, blue] = sea(SUNSET).added;
		assert!(blue > 2.0 * red, "blue at sunset");
	}

	#[test]
	fn the_sea_is_a_better_mirror_towards_the_globes_edge() {
		let c = camera_at(0.0);
		let place = surface(0.0, 0.0);
		let (sideways, _) = compass(place);
		// The sun as far over on one side as we are on the other, so the water lies flat for it.
		let shine = |steep: f32| {
			let aside = scaled(sideways, (1.0 - steep * steep).sqrt());
			let mut light = light(c, place);
			light.sun = plus(scaled(place, steep), aside);
			let shine = light.shine(place, plus(scaled(place, -steep), aside), 1.0);
			brightness(shine) / brightness(in_table(light.ground_sunlight, steep))
		};
		let overhead = shine(1.0);
		assert!(
			(overhead - SHINE.iter().map(|(_, bright)| bright).sum::<f32>()).abs() < 1e-3,
			"{overhead}"
		);
		assert!(shine(0.7) > overhead && shine(0.7) < 1.1 * overhead);
		assert!(shine(0.2) > 2.0 * overhead, "{}", shine(0.2));
	}

	#[test]
	fn the_suns_glare_turns_orange_and_dims_towards_the_globes_edge() {
		let redness = |above: f32| {
			let ([red, _, blue], _) = glare_past_edge(above);
			red / blue
		};
		let strength = |above: f32| glare_past_edge(above).1;
		assert!(strength(0.2) > 0.99 && strength(0.0) < 0.8);
		let in_space = GLARE_COLOR[0] / GLARE_COLOR[2];
		assert!((redness(0.2) - in_space).abs() < 0.01);
		assert!(redness(0.0) > 1.5 * in_space, "{}", redness(0.0));
		for step in 0..50 {
			let above = step as f32 / 1000.0;
			assert!(redness(above) >= redness(above + 0.001));
			assert!(strength(above) <= strength(above + 0.001));
		}
	}

	#[test]
	fn the_suns_shine_on_the_sea_dims_and_turns_orange_as_it_sets() {
		let c = camera_at(0.0);
		let place = surface(0.0, 0.0);
		let (sideways, _) = compass(place);
		// The brightest spot of the shine, with the sun `up` in the sky.
		let shine = |up: f32| {
			let aside = scaled(sideways, (1.0 - up * up).sqrt());
			let mut light = light(c, place);
			light.sun = plus(scaled(place, up), aside);
			light.shine(place, plus(scaled(place, -up), aside), 1.0)
		};
		let redness = |[red, _, blue]: Rgb| red / blue;
		assert!(redness(shine(1.0)) < 1.05, "white at noon");
		assert!(redness(shine(0.35)) < 1.4, "still pale in the afternoon");
		assert!(redness(shine(0.09)) > 2.3, "{}", redness(shine(0.09)));
	}

	#[test]
	fn the_light_of_far_away_places_turns_warm_but_no_dimmer() {
		let c = camera_at(0.0);
		let light = light(c, c.round_at);
		let white = [0.8; 3];
		let redness = |table: &[Rgb], steep: f32| {
			let warmed = warmed_by_air(white, table, steep);
			assert!((brightness(warmed) - brightness(white)).abs() < 1e-5);
			warmed[0] / warmed[2]
		};
		let (ground, clouds) = (light.ground_sunlight, light.sunlight);
		assert!(redness(ground, 1.0) < 1.01, "white from straight above");
		assert!(redness(ground, 0.3) > 1.2);
		assert!(redness(clouds, 0.3) < redness(ground, 0.3), "less air");
		assert_eq!(warmed_by_air([0.0; 3], ground, 0.3), [0.0; 3]);
	}

	#[test]
	fn clouds_turn_warm_at_sunset_and_go_out_at_night() {
		let c = camera_at(0.0);
		let light = light(c, c.round_at);
		let redness = |up: f32| {
			let [red, _, blue] = light.cloud_sunlight(up);
			red / blue
		};
		assert!(redness(0.8) < 1.2, "white by day");
		assert!(redness(0.02) > 1.5 && redness(SUNSET) > redness(0.1));
		// They still catch the sun as the ground loses it.
		assert!(brightness(light.cloud_sunlight(SUNSET)) > 0.002);
		assert!(brightness(light.cloud_sunlight(-0.3)) < 1e-3);
	}

	#[test]
	fn the_air_glows_blue_by_day_and_space_stays_clear() {
		let c = camera_at(0.0);
		let light = light(c, surface(0.3, 0.3));
		// Off to the side of the globe there is nothing to hide the stars.
		assert_eq!(light.veil(5.0, 5.0), Veil::default());
		// By the globe's sunlit edge the air is thickest, and blue.
		let (x, y) = project(c, surface(1.1, 0.3));
		let Veil { added, hides } = light.veil(x, y);
		assert!(added[2] > added[0], "{added:?}");
		assert!(hides > 0.0);
		// The air alone, without the sun's reflection on the sea: thicker towards the edge.
		let solid = |clearance: f32, facing: f32| light.air(clearance, facing, 0.0).1;
		assert!(solid(0.99, 0.8) > solid(0.8, 0.8));
		assert!(solid(0.8, 0.8) > solid(0.2, 0.8));
	}

	#[test]
	fn the_air_turns_orange_at_sunset_and_goes_out_at_night() {
		let light = light(camera_at(0.0), surface(0.3, 0.3));
		for clearance in [0.95, 0.98] {
			let (day, _) = light.air(clearance, 0.8, 0.0);
			assert!(day[2] > day[0], "blue by day: {day:?}");
			let (dusk, solid) = light.air(clearance, SUNSET - 0.03, 0.0);
			assert!(dusk[0] > dusk[2] && solid > 0.0, "orange: {dusk:?}");
			assert_eq!(light.air(clearance, -0.5, 0.0).1, 0.0);
		}
	}

	#[test]
	fn the_last_light_never_turns_green() {
		// From sunset into the night, at every height the rim shows.
		for step in 0..60 {
			let facing = SUNSET - 0.003 * step as f32;
			for up in [0.0, 0.5, 1.0, 2.0, 4.0] {
				let (color, _) = air_over_edge(up, facing, 0.0);
				assert!(
					strongest(color) <= 1.0,
					"{color:?} is past what screens show"
				);
			}
			let ([red, green, _], lit) = air_over_edge(0.5, facing, 0.0);
			assert!(lit == 0.0 || red > green, "{red} {green} at {facing}");
		}
	}

	#[test]
	fn a_sunrise_is_orange_by_the_ground_with_blue_above() {
		let redness = |up: f32| {
			let ([red, _, blue], lit) = air_over_edge(up, SUNSET, 0.9);
			assert!(lit > 0.1, "{lit} at {up}");
			red / blue
		};
		assert!(redness(0.0) > 1.3, "{}", redness(0.0));
		assert!(redness(4.0) < 0.9, "{}", redness(4.0));
		for up in 0..8 {
			assert!(redness(up as f32 / 2.0) > redness((up + 1) as f32 / 2.0));
		}
	}

	#[test]
	fn ozone_keeps_the_twilight_blue() {
		let up = 2.0;
		let [with, _] = scattered_light(0.0, up, SUNSET);
		let thin = (-up).exp();
		let air = |height: f32| air_crossed(height, AIR_HEIGHT) * thin;
		let (without, _) = air_light(2.0 * air(0.0), air(SUNSET), (1.0, 0.0));
		assert!(with[2] / with[0] > 1.1 * without[2] / without[0]);
	}

	#[test]
	fn the_haze_table_is_close_to_the_sums_it_stands_for() {
		for steep in [0.02, 0.1, 0.33, 0.7] {
			for facing in [-0.13, -0.05, 0.003, 0.08, 0.5, 0.97] {
				let (exact, exact_lit) = air_shown(scattered_light(steep, 0.0, facing), 0.6);
				let (color, lit) = air_shown(haze_light(steep, facing), 0.6);
				for k in 0..3 {
					let off = (color[k] * lit - exact[k] * exact_lit).abs();
					assert!(off < 0.01, "{off} at {steep}, {facing}");
				}
			}
		}
	}

	#[test]
	fn the_haze_leaves_the_sheet_gently_before_the_globes_edge() {
		let c = camera_at(0.0);
		let light = light(c, c.up);
		// Up from the middle of the picture to where the line of sight comes this close.
		let haze = |clearance: f32| {
			let (mut near, mut far) = (0.0, c.focal);
			for _ in 0..40 {
				let middle = (near + far) / 2.0;
				if c.clearance(c.ray(c.centre_x, c.centre_y - middle)) < clearance {
					near = middle;
				} else {
					far = middle;
				}
			}
			light.look(c.centre_x, c.centre_y - near).air.1
		};
		assert!(haze(0.96) > 0.05);
		assert!(haze(0.9999) < 0.01);
	}

	#[test]
	fn the_air_burns_round_a_low_sun() {
		// The same air by the globe's edge, looking towards the sun and away from it.
		let bright = |toward_sun: f32| {
			let (color, lit) = air_over_edge(0.0, -0.05, toward_sun);
			brightness(color) * lit
		};
		assert!(
			bright(0.99) > 1.3 * bright(0.3),
			"{} {}",
			bright(0.99),
			bright(0.3)
		);
	}

	#[test]
	fn clouds_by_the_edge_change_gently_from_place_to_place() {
		let maps = Maps::new(0);
		let c = camera_at(0.0);
		let sun = c.forward;
		let mut light = Light::new(
			c,
			scaled(sun, -1.0),
			sun,
			0.0,
			Some(&maps),
			EarthColors::Natural,
		);
		let apart = 2.5;
		light.look_every(apart);
		// Along lines of sight just inside the globe's edge, all the way round.
		let edge = c.focal / length(c.round_at);
		let clouds = |angle: f32, averaged: bool| {
			let reach = 0.985 * edge;
			let (x, y) = (
				c.centre_x + reach * angle.cos(),
				c.centre_y + reach * angle.sin(),
			);
			let sight = Sight::new(c, c.ray(x, y));
			let place = normalised(plus(c.round_at, scaled(sight.direction, sight.hits())));
			let steep = -dot(place, sight.direction);
			if averaged {
				light.cloud_seen(place, sight.direction, steep.max(1e-3))
			} else {
				light.cloud(place, 0.0)
			}
		};
		// How much the clouds change in all from one place looked at to the next.
		let steps = (std::f32::consts::TAU * edge / apart) as usize;
		let angle = |k: usize| k as f32 / steps as f32 * std::f32::consts::TAU;
		let change = |averaged: bool| -> f32 {
			(0..steps)
				.map(|k| (clouds(angle(k + 1), averaged) - clouds(angle(k), averaged)).abs())
				.sum()
		};
		let (averaged, spotted) = (change(true), change(false));
		assert!(averaged < 0.7 * spotted, "{averaged} against {spotted}");
	}

	#[test]
	fn clouds_hide_towns_as_they_hide_the_ground() {
		assert_eq!(town_through(0.0), 1.0, "a clear sky");
		for step in 1..=10 {
			let cloud = step as f32 / 10.0;
			let (town, ground) = (town_through(cloud), 1.0 - hidden_by(cloud));
			assert!(town > ground, "a glimmer gets through {cloud}");
			assert!(town < ground + 0.1, "{town} is too bright under {cloud}");
			assert!(town < town_through(cloud - 0.1), "thicker hides more");
		}
	}

	#[test]
	fn shadows_grow_as_the_sun_sinks_but_only_so_far() {
		// How far a shadow falls with the sun `off` from overhead (the sine of the angle).
		let falls = |off: f32| off * shadow_reach((1.0 - off * off).sqrt());
		assert_eq!(falls(0.0), 0.0, "the sun is right overhead");
		for k in 0..100 {
			let (near, far) = (falls(k as f32 / 100.0), falls((k + 1) as f32 / 100.0));
			assert!(near < far && far <= LONGEST_SHADOW, "{near} then {far}");
		}
	}

	#[test]
	fn no_line_shows_across_clouds_where_they_are_averaged_further() {
		let maps = Maps::new(0);
		let c = camera_at(0.0);
		let mut light = Light::new(
			c,
			scaled(c.forward, -1.0),
			c.forward,
			0.0,
			Some(&maps),
			EarthColors::Natural,
		);
		light.look_every(4.0);
		// Many places, each looked at from straight above to very nearly level with the ground.
		for k in 0..50 {
			let place = surface(k as f32 * 0.02 - 0.5, 0.3);
			let sideways = compass(place).0;
			let cloud = |step: i32| light.cloud_seen(place, sideways, 1.0 - step as f32 / 1000.0);
			for step in 0..900 {
				let jump = (cloud(step + 1) - cloud(step)).abs();
				assert!(jump < 0.01, "{jump} at place {k}, step {step}");
			}
		}
	}

	#[test]
	fn a_veil_never_adds_more_than_it_hides() {
		for sun in [surface(0.0, 0.3), surface(1.6, 0.0), surface(3.0, -0.3)] {
			let light = light(camera_at(0.0), sun);
			for x in (0..800).step_by(20) {
				for y in (0..400).step_by(20) {
					let Veil { added, hides } = light.veil(x as f32, y as f32);
					assert!((0.0..=1.0).contains(&hides));
					assert!(added.iter().all(|a| (0.0..=hides).contains(a)));
				}
			}
		}
	}

	#[test]
	fn the_night_is_dark_and_gets_a_longer_exposure() {
		let c = camera_at(0.0);
		let (day, night) = (light(c, surface(0.5, 0.3)), light(c, surface(3.1, -0.3)));
		assert!(night.exposure() > day.exposure());
		// Away from the bright reflections of the sun and Moon on the sea.
		let (x, y) = project(c, surface(-0.5, 0.0));
		assert!(night.veil(x, y).hides > day.veil(x, y).hides);
	}

	#[test]
	fn shadows_are_blue_and_sunlit_ground_is_not() {
		let c = camera_at(0.0);
		let light = light(c, c.round_at);
		// Land lit by the sky alone, and by the sun as well.
		let land = |sunlight: f32| {
			light
				.tint(Raw {
					through: SKY.map(|sky| (sunlight + sky).min(1.0)),
					land: 1.0,
					..Raw::default()
				})
				.0
		};
		let ([red, _, blue], sunlit) = (land(0.0), land(1.0));
		assert!(red == 0.0 && blue > 0.02, "{red} {blue}");
		assert_eq!(sunlit, [0.0; 3]);
	}

	#[test]
	fn a_low_sun_lights_the_land_dimly_and_in_gold() {
		let c = camera_at(0.0);
		let light = light(c, c.round_at);
		let on_ground = |up: f32| in_table(light.ground_sunlight, up);
		// The gold that a sun `up` in the sky adds to land, or to ground as flat as the `sea`.
		let gold = |up: f32, sea: f32| {
			let direct = on_ground(up).map(|light| GROUND * low_sun_boost(up) * light);
			let ([red, green, blue], keeps) = light.tint(Raw {
				through: ground_light(direct, sky_light(up), NIGHT, sea)
					.map(|light| light.min(1.0)),
				land: 1.0,
				..Raw::default()
			});
			assert!(keeps <= 1.0 && green <= red.max(blue));
			red - blue
		};
		// At least five of a screen's steps, which show, and hardly any without slopes.
		assert!(gold(0.1, 0.0) > 0.02, "{}", gold(0.1, 0.0));
		assert!(gold(0.1, 1.0) < 0.01, "{}", gold(0.1, 1.0));
		assert!(gold(1.0, 0.0).abs() < 0.01, "white at noon");
		// The sky's light alone, as in a shadow, stays just as blue, and nothing gets brighter.
		let shadow = ground_light([0.0; 3], SKY, 0.0, 0.0);
		assert!((0..3).all(|k| (shadow[k] - SKY[k]).abs() < 1e-6));
		let (land, sea) = (
			ground_light([0.1, 0.07, 0.03], SKY, NIGHT, 0.0),
			ground_light([0.1, 0.07, 0.03], SKY, NIGHT, 1.0),
		);
		assert!((brightness(land) - brightness(sea)).abs() < 1e-6);
		assert!(land[0] / land[2] > sea[0] / sea[2]);
		// Clouds stand above the thickest air, so they keep more of a low sun's light.
		assert!(brightness(on_ground(0.1)) < 0.8 * brightness(light.sunlight(0.1)));
		// It fades steadily into the night, with no sudden step.
		for step in 0..100 {
			let up = step as f32 / 100.0;
			let lit = |up: f32| up * brightness(on_ground(up));
			let brighter = lit(up + 0.01) - lit(up);
			assert!((0.0..0.02).contains(&brighter), "{brighter} at {up}");
		}
	}

	#[test]
	fn a_thin_veil_of_day_lies_over_the_middle_of_the_globe() {
		let c = camera_at(0.0);
		// Straight down in the middle of the picture, by day and by night.
		let air = |sun: Vector| light(c, sun).look(c.centre_x, c.centre_y).air;
		let place = scaled(c.forward, -1.0);
		let ([red, _, blue], solid) = air(place);
		assert!(blue > 1.5 * red, "{red} {blue}");
		assert!(solid > 0.03 && solid <= THIN_HAZE, "{solid}");
		assert_eq!(air(c.forward).1, 0.0);
	}

	#[test]
	fn glow_brightens_the_globe_and_the_space_close_round_it() {
		let c = camera_at(0.0);
		let mut light = light(c, c.round_at);
		let looks = |bright: f32| Glow::looks(c, (800.0, 400.0), |_, _| [bright; 3]);
		let middle = |light: &Light| brightness(light.veil(c.centre_x, c.centre_y).added);
		let before = middle(&light);
		// Nothing spills from a picture the film can hold.
		light.set_glow(Glow::new(c, (800.0, 400.0), &looks(0.3), 1.0, SPILLS_ABOVE));
		assert_eq!(middle(&light), before);
		light.set_glow(Glow::new(c, (800.0, 400.0), &looks(2.0), 1.0, SPILLS_ABOVE));
		assert!(middle(&light) > before + 0.02);
		// Up from the middle of the picture to this close to the globe's middle (at its edge, 1).
		let spill = |clearance: f32| {
			let edge = c.focal / length(c.round_at);
			let y = (0..4000)
				.map(|k| c.centre_y - k as f32 / 2000.0 * edge)
				.find(|y| Sight::new(c, c.ray(c.centre_x, *y)).clearance >= clearance);
			light.spill(c.centre_x, y.expect("so far out is in reach"))
		};
		assert_eq!(spill(0.9), [0.0; 4], "the veil's own glow is there");
		assert!(spill(1.01)[3] > 0.05, "{:?}", spill(1.01));
		assert!(spill(1.05)[3] > spill(1.25)[3]);
		assert_eq!(spill(1.0 + SPILL_REACH + 0.01), [0.0; 4]);
		assert_eq!(light.veil(5.0, 5.0), Veil::default());
	}
}
