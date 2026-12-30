//! The Earth visualizer's camera shots: where the camera flies, and which way it looks.
//!
//! The PS3's Earth is filmed like a documentary: thirty recorded camera paths that swoop in,
//! skim along the horizon, zoom in with a long lens or drift far away, hardly ever with the
//! Earth plainly in the middle. These shots borrow that idea; every path and number here is
//! our own (see [`SHOTS`]). Each shot glides from its first [`Pose`] to its last, some by way of
//! others (see [`Shot::pose_at`]), then the picture fades to black and back on the next (see
//! [`shot_at`]). The shots come in a random order, different for every film (see [`order`]).
//!
//! A few more shots go to look at an eclipse, and join the others only while there is one (see
//! [`eclipse_shot_at`]).

use crate::earth_eclipse::{Eclipse, MoonShadow};
use crate::earth_globe::{
	Aim, Vector, cross, dot, latitude_of, longitude_of, normalised, plus, scaled, surface,
};
use crate::earth_sky::Sky;
use crate::lines::unit;
use crate::valleys::smoothstep;

/// How long the picture takes to fade to black, and back again, on either side of a change of
/// shot (seconds).
const FADE: f32 = 1.8;

/// Where a shot's longitudes and latitudes are counted from.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Course {
	/// The map: latitude as usual, and longitude from wherever it is noon right now.
	Map,
	/// The sun: the place where it is overhead is 0, 0, and it is the opposite side of the
	/// Earth from there whatever the season. For sunrises and sunsets, which need the camera
	/// to line up with the sun.
	Sun,
	/// The middle of the Moon's shadow, in a solar eclipse, which is 0, 0: the camera goes along
	/// with it as it crosses the Earth.
	Shadow,
	/// An orbit round the Earth, for flights that go a long way round it or right over a pole,
	/// where a map's directions spin. The place it sets out from is 0, 0. Longitude is how far
	/// along it the camera has come, latitude how far to the left of it, and bearings are counted
	/// from its left: 90 is straight ahead along it.
	Orbit {
		/// The longitude (from wherever it is noon right now) and latitude it sets out from.
		over: (f32, f32),
		/// The compass bearing it sets out on (degrees clockwise from north).
		heading: f32,
	},
}

/// Which way a camera that isn't looking straight down looks.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Towards {
	/// A compass bearing on the ground below (degrees clockwise from north).
	Bearing(f32),
	/// Wherever the sun is.
	Sun,
}

/// Which way is up in the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Upright {
	/// North, as on a map.
	North,
	/// Away from the ground, so the horizon lies level across the picture.
	Horizon,
}

/// Where the camera is and how it looks, at one end of a shot.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pose {
	/// The place it is above (degrees), counted as the shot's [`Course`] says.
	longitude: f32,
	latitude: f32,
	/// How far it is from the Earth's middle (Earth radii; the ground is 1).
	distance: f32,
	/// How far it looks from straight down (0) towards the horizon (1). Above 1 looks past it.
	tilt: f32,
	/// How far the picture is turned (degrees, clockwise).
	roll: f32,
	/// How wide a view it has: from the middle to the nearest edge of the picture (degrees).
	lens: f32,
}

/// One camera shot.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shot {
	/// How long it lasts (seconds of scene time, which only runs while music plays).
	seconds: f32,
	course: Course,
	towards: Towards,
	upright: Upright,
	/// Where the camera goes, from first to last, taking equally long from each to the next.
	poses: &'static [Pose],
}

/// A [`Pose`], in the order of its fields.
const fn pose(
	longitude: f32,
	latitude: f32,
	distance: f32,
	tilt: f32,
	roll: f32,
	lens: f32,
) -> Pose {
	Pose {
		longitude,
		latitude,
		distance,
		tilt,
		roll,
		lens,
	}
}

/// The shots. Each round of the film shows them all once, in a random order (see [`order`]).
const SHOTS: [Shot; 35] = [
	// The whole globe, its evening side in view, slowly coming closer.
	Shot {
		seconds: 150.0,
		course: Course::Map,
		towards: Towards::Bearing(90.0),
		upright: Upright::North,
		poses: &[
			pose(58.0, 24.0, 3.5, 0.0, 0.0, 20.5),
			pose(-22.0, 12.0, 2.9, 0.1, 0.0, 20.5),
		],
	},
	// Sunrise: from the night side, the sun comes up over the Earth's edge.
	Shot {
		seconds: 115.0,
		course: Course::Sun,
		towards: Towards::Sun,
		upright: Upright::Horizon,
		poses: &[
			pose(171.0, 6.0, 2.3, 0.94, 6.0, 17.0),
			pose(136.0, -5.0, 2.12, 0.96, -5.0, 17.0),
		],
	},
	// Up through the southern seas, the globe filling half the picture.
	Shot {
		seconds: 140.0,
		course: Course::Map,
		towards: Towards::Bearing(55.0),
		upright: Upright::North,
		poses: &[
			pose(84.0, -42.0, 4.1, 0.62, 12.0, 12.5),
			pose(12.0, -8.0, 3.8, 0.55, 4.0, 12.5),
		],
	},
	// Low over the day side, skimming along the horizon.
	Shot {
		seconds: 130.0,
		course: Course::Map,
		towards: Towards::Bearing(62.0),
		upright: Upright::Horizon,
		poses: &[
			pose(-52.0, 14.0, 1.85, 0.86, -7.0, 19.0),
			pose(24.0, 40.0, 1.7, 0.88, 5.0, 19.0),
		],
	},
	// Night: the lights of the cities pass below.
	Shot {
		seconds: 180.0,
		course: Course::Map,
		towards: Towards::Bearing(340.0),
		upright: Upright::North,
		poses: &[
			pose(-152.0, 42.0, 2.3, 0.35, 0.0, 17.0),
			pose(-232.0, 20.0, 2.15, 0.45, -8.0, 17.0),
		],
	},
	// Far out, the globe small and to one side among the stars.
	Shot {
		seconds: 90.0,
		course: Course::Map,
		towards: Towards::Bearing(255.0),
		upright: Upright::North,
		poses: &[
			pose(104.0, -14.0, 11.5, 0.8, 0.0, 11.0),
			pose(62.0, 6.0, 8.0, 0.7, 5.0, 11.0),
		],
	},
	// A long lens on the line between day and night.
	Shot {
		seconds: 165.0,
		course: Course::Map,
		towards: Towards::Bearing(20.0),
		upright: Upright::North,
		poses: &[
			pose(96.0, -24.0, 4.8, 0.3, -14.0, 6.0),
			pose(66.0, 32.0, 4.5, 0.4, 10.0, 6.5),
		],
	},
	// Diving from far away to just above the ground.
	Shot {
		seconds: 105.0,
		course: Course::Map,
		towards: Towards::Bearing(205.0),
		upright: Upright::Horizon,
		poses: &[
			pose(-64.0, 30.0, 6.5, 0.1, 16.0, 17.0),
			pose(-18.0, 4.0, 1.8, 0.86, 0.0, 19.0),
		],
	},
	// Round the top of the world.
	Shot {
		seconds: 125.0,
		course: Course::Map,
		towards: Towards::Bearing(180.0),
		upright: Upright::Horizon,
		poses: &[
			pose(128.0, 62.0, 2.7, 0.45, 9.0, 16.0),
			pose(-6.0, 74.0, 2.5, 0.6, -9.0, 16.0),
		],
	},
	// Close on the sea where it mirrors the sun.
	Shot {
		seconds: 95.0,
		course: Course::Map,
		towards: Towards::Bearing(262.0),
		upright: Upright::North,
		poses: &[
			pose(58.0, 8.0, 3.0, 0.6, 0.0, 10.0),
			pose(34.0, -12.0, 2.8, 0.42, 10.0, 11.0),
		],
	},
	// Sunset: the sun sinks behind the Earth's edge and night falls.
	Shot {
		seconds: 100.0,
		course: Course::Sun,
		towards: Towards::Sun,
		upright: Upright::Horizon,
		poses: &[
			pose(-134.0, -8.0, 2.5, 0.9, -9.0, 20.0),
			pose(-164.0, 5.0, 2.7, 0.98, 4.0, 20.0),
		],
	},
	// Round the bottom of the world.
	Shot {
		seconds: 135.0,
		course: Course::Map,
		towards: Towards::Bearing(20.0),
		upright: Upright::Horizon,
		poses: &[
			pose(-96.0, -58.0, 3.2, 0.5, -16.0, 14.0),
			pose(38.0, -70.0, 2.9, 0.4, 8.0, 15.0),
		],
	},
	// Zooming out from a small patch of the evening side.
	Shot {
		seconds: 85.0,
		course: Course::Map,
		towards: Towards::Bearing(120.0),
		upright: Upright::North,
		poses: &[
			pose(66.0, 36.0, 4.4, 0.35, -10.0, 5.5),
			pose(40.0, 20.0, 4.6, 0.1, 0.0, 16.0),
		],
	},
	// Leaving the Earth behind.
	Shot {
		seconds: 200.0,
		course: Course::Map,
		towards: Towards::Bearing(300.0),
		upright: Upright::North,
		poses: &[
			pose(4.0, 26.0, 2.0, 0.55, 8.0, 18.0),
			pose(88.0, -10.0, 9.5, 0.0, 0.0, 15.0),
		],
	},
	// From the southern seas right over the South Pole and up the other side, and at last a look
	// out past the Earth's edge.
	Shot {
		seconds: 195.0,
		course: Course::Orbit {
			over: (82.0, -52.0),
			heading: 184.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 3.5, 0.6, 4.0, 11.0),
			pose(50.0, 0.0, 3.6, 0.3, 0.0, 11.0),
			pose(100.0, 0.0, 3.7, 0.45, -4.0, 11.0),
			pose(150.0, 0.0, 3.9, 1.15, 0.0, 11.0),
		],
	},
	// The Earth swings in from the side of the picture, slides across it and out on the other side.
	Shot {
		seconds: 135.0,
		course: Course::Orbit {
			over: (98.0, 66.0),
			heading: 206.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 7.6, 3.4, 82.0, 15.0),
			pose(38.0, 0.0, 5.6, 1.8, 85.0, 15.0),
			pose(76.0, 0.0, 3.9, 0.2, 88.0, 15.0),
			pose(115.0, 0.0, 2.8, -1.2, 92.0, 15.0),
		],
	},
	// Looking out past the Earth's edge, along the line between day and night and over the top.
	Shot {
		seconds: 180.0,
		course: Course::Orbit {
			over: (84.0, 14.0),
			heading: 352.0,
		},
		towards: Towards::Bearing(0.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 5.2, 1.7, 38.0, 12.5),
			pose(45.0, 0.0, 5.1, 1.4, 42.0, 11.5),
			pose(135.0, 0.0, 5.1, 1.35, 42.0, 11.5),
		],
	},
	// In from far away, then round the Earth with its edge across the picture.
	Shot {
		seconds: 240.0,
		course: Course::Orbit {
			over: (-60.0, 18.0),
			heading: 105.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 11.0, 0.25, -52.0, 11.0),
			pose(45.0, 0.0, 7.4, 0.25, -52.0, 10.5),
			pose(90.0, 0.0, 4.6, 0.35, -44.0, 10.0),
			pose(130.0, 0.0, 4.1, 1.05, -30.0, 10.0),
			pose(175.0, 0.0, 4.1, 1.15, -26.0, 10.0),
		],
	},
	// Down on the sunny side, from the southern seas to the Arctic, the picture upside down.
	Shot {
		seconds: 190.0,
		course: Course::Orbit {
			over: (-44.0, -34.0),
			heading: 38.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 3.2, 0.3, 186.0, 12.0),
			pose(60.0, 0.0, 2.95, 0.3, 204.0, 12.0),
			pose(125.0, 0.0, 3.7, 0.42, 228.0, 10.0),
		],
	},
	// From day into night, right over the North Pole.
	Shot {
		seconds: 170.0,
		course: Course::Orbit {
			over: (-54.0, 46.0),
			heading: 8.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 4.3, 0.4, -32.0, 8.0),
			pose(115.0, 0.0, 4.2, 0.42, -24.0, 8.0),
		],
	},
	// From the afternoon into the night over the southern seas, leaning over.
	Shot {
		seconds: 150.0,
		course: Course::Orbit {
			over: (38.0, -37.0),
			heading: 84.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 4.7, 0.7, 118.0, 8.5),
			pose(80.0, 0.0, 4.7, 0.66, 124.0, 8.5),
		],
	},
	// A long lens on the horizon as the ground comes over it.
	Shot {
		seconds: 200.0,
		course: Course::Orbit {
			over: (-46.0, 20.0),
			heading: 128.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 2.35, 0.97, 3.0, 5.2),
			pose(110.0, 0.0, 2.3, 0.99, -3.0, 5.2),
		],
	},
	// A very long lens on the thin air at the Earth's edge.
	Shot {
		seconds: 200.0,
		course: Course::Orbit {
			over: (-112.0, -40.0),
			heading: 70.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 5.2, 1.05, -40.0, 3.0),
			pose(35.0, 0.0, 5.2, 1.02, -36.0, 3.0),
			pose(70.0, 0.0, 5.2, 0.99, -34.0, 3.0),
		],
	},
	// Mostly space: the Earth's edge rolls by at the side of the picture.
	Shot {
		seconds: 150.0,
		course: Course::Orbit {
			over: (66.0, -32.0),
			heading: 196.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 6.5, 2.2, -64.0, 16.0),
			pose(140.0, 0.0, 6.5, 2.15, -70.0, 16.0),
		],
	},
	// Zooming out from a small patch to the whole globe, and in again on another.
	Shot {
		seconds: 190.0,
		course: Course::Orbit {
			over: (-128.0, -62.0),
			heading: 24.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 5.2, 0.6, 2.0, 5.2),
			pose(24.0, 0.0, 5.2, 0.65, 2.0, 12.0),
			pose(48.0, 0.0, 5.2, 0.8, 0.0, 22.0),
			pose(72.0, 0.0, 5.2, 0.86, -8.0, 11.0),
			pose(96.0, 0.0, 5.2, 0.84, -22.0, 5.2),
		],
	},
	// A wide view that looks up from below the Earth, sweeps across it and out over the top.
	Shot {
		seconds: 70.0,
		course: Course::Orbit {
			over: (98.0, 20.0),
			heading: 238.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 3.6, 1.3, 2.0, 21.0),
			pose(14.0, 0.0, 3.35, 0.62, 2.0, 21.0),
			pose(28.0, 0.0, 3.25, 0.0, 1.0, 21.0),
			pose(42.0, 0.0, 3.35, -0.62, 0.0, 21.0),
			pose(56.0, 0.0, 3.6, -1.3, 0.0, 21.0),
		],
	},
	// The horizon stood on end, with space on one side of the picture and the Earth on the other.
	Shot {
		seconds: 220.0,
		course: Course::Orbit {
			over: (48.0, -22.0),
			heading: 42.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 2.35, 1.33, 86.0, 21.0),
			pose(180.0, 0.0, 2.35, 1.33, 94.0, 21.0),
		],
	},
	// Close over the ground from the southern day to the Arctic night, upside down.
	Shot {
		seconds: 190.0,
		course: Course::Orbit {
			over: (-30.0, -46.0),
			heading: 356.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 2.2, 0.48, 177.0, 16.0),
			pose(150.0, 0.0, 2.2, 0.5, 184.0, 16.0),
		],
	},
	// Deep in space, the Earth in a corner of the picture.
	Shot {
		seconds: 150.0,
		course: Course::Orbit {
			over: (40.0, 34.0),
			heading: 18.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 9.4, 3.5, -106.0, 18.0),
			pose(140.0, 0.0, 9.4, 3.5, -114.0, 18.0),
		],
	},
	// Low over the ground from day into night, the horizon leaning steeply.
	Shot {
		seconds: 200.0,
		course: Course::Orbit {
			over: (-46.0, -6.0),
			heading: 16.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 2.3, 0.84, -54.0, 16.0),
			pose(145.0, 0.0, 2.3, 0.86, -48.0, 16.0),
		],
	},
	// The whole globe from far away, as the picture slowly turns upright.
	Shot {
		seconds: 80.0,
		course: Course::Orbit {
			over: (-96.0, -66.0),
			heading: 350.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 8.8, 0.08, -56.0, 17.0),
			pose(5.0, 0.0, 8.8, 0.08, -56.0, 17.0),
			pose(11.0, 0.0, 8.8, 0.08, -28.0, 17.0),
			pose(16.0, 0.0, 8.8, 0.08, 0.0, 17.0),
		],
	},
	// Nothing but stars, until the camera swings round to the Earth.
	Shot {
		seconds: 90.0,
		course: Course::Orbit {
			over: (-126.0, -14.0),
			heading: 160.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 10.4, 5.0, -44.0, 17.0),
			pose(10.0, 0.0, 10.1, 4.2, -42.0, 17.0),
			pose(28.0, 0.0, 9.5, 1.7, -38.0, 17.0),
			pose(44.0, 0.0, 9.1, 0.3, -36.0, 17.0),
			pose(52.0, 0.0, 9.0, 0.2, -36.0, 17.0),
		],
	},
	// Once nearly all the way round, through day and night, turning to look out past the edge.
	Shot {
		seconds: 280.0,
		course: Course::Orbit {
			over: (-118.0, -4.0),
			heading: 142.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 3.75, 0.8, -174.0, 11.0),
			pose(75.0, 0.0, 3.75, 0.76, -174.0, 11.0),
			pose(150.0, 0.0, 3.7, 0.47, -166.0, 11.0),
			pose(225.0, 0.0, 3.75, 0.6, -100.0, 11.0),
			pose(300.0, 0.0, 3.85, 1.1, -78.0, 11.0),
		],
	},
	// A long lens near the horizon, upside down.
	Shot {
		seconds: 230.0,
		course: Course::Orbit {
			over: (-34.0, 66.0),
			heading: 62.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 3.8, 0.88, 163.0, 5.0),
			pose(65.0, 0.0, 4.2, 0.88, 167.0, 5.4),
			pose(130.0, 0.0, 4.5, 0.88, 169.0, 6.4),
		],
	},
	// Once round the Earth, looking nearly straight down.
	Shot {
		seconds: 290.0,
		course: Course::Orbit {
			over: (-142.0, -4.0),
			heading: 146.0,
		},
		towards: Towards::Bearing(90.0),
		upright: Upright::Horizon,
		poses: &[
			pose(0.0, 0.0, 3.4, 0.28, 72.0, 11.5),
			pose(85.0, 0.0, 3.4, 0.28, 72.0, 11.5),
			pose(170.0, 0.0, 3.4, 0.24, 62.0, 11.5),
			pose(255.0, 0.0, 3.4, 0.15, 8.0, 11.5),
			pose(340.0, 0.0, 3.4, 0.2, -40.0, 11.5),
		],
	},
];

/// The shots that go to look at an eclipse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EclipseShot {
	/// The Moon's shadow on the Earth.
	Shadow,
	/// The Moon covering the sun, seen from inside its shadow.
	CoveredSun,
	/// The Moon in the Earth's shadow.
	CopperMoon,
}

impl Eclipse {
	/// The shots that show it.
	pub fn shots(self) -> &'static [EclipseShot] {
		match self {
			Eclipse::Solar => &[EclipseShot::Shadow, EclipseShot::CoveredSun],
			Eclipse::Lunar => &[EclipseShot::CopperMoon],
		}
	}
}

/// The shot of a solar eclipse: over the Moon's shadow on the day side, coming closer.
const SOLAR_ECLIPSE: Shot = Shot {
	seconds: ECLIPSE_SECONDS,
	course: Course::Shadow,
	towards: Towards::Bearing(0.0),
	upright: Upright::North,
	poses: &[
		pose(16.0, -12.0, 3.2, 0.0, 0.0, 18.0),
		pose(-9.0, 7.0, 2.1, 0.0, 0.0, 18.0),
	],
};

/// The shot of the Moon covering the sun: how far from the Earth's middle the camera is (Earth
/// radii), how far to the side of the shadow's middle it can be, the share of that it starts and
/// ends at, and how wide a view it has at the start and end (degrees, as for [`Pose::lens`]).
const COVERED_DISTANCE: f32 = 1.5;
const COVERED_ASIDE: f32 = 0.45;
const COVERED_GLIDE: (f32, f32) = (1.0, -0.72);
const COVERED_LENS: (f32, f32) = (1.35, 1.0);

/// How long each eclipse shot lasts (seconds of scene time).
pub const ECLIPSE_SECONDS: f32 = 130.0;
/// The shot of a lunar eclipse: how far away the camera is (Earth radii) and how wide a view it
/// has (degrees, as for [`Pose::lens`]): a long lens, as the Moon is only half a degree wide.
const MOONRISE_DISTANCE: f32 = 5.0;
const MOONRISE_LENS: f32 = 2.6;
/// How high the Moon is over the Earth's edge as it starts and ends (degrees), and how far under
/// the Moon the camera looks.
const MOONRISE: (f32, f32) = (0.55, 2.4);
const UNDER_MOON: f32 = 0.7;

/// The camera's aim `into` seconds into the eclipse shot `shot`, with the sun and Moon as in `sky`;
/// and how dark the picture is, as for [`shot_at`].
pub fn eclipse_shot_at(shot: EclipseShot, into: f32, sky: Sky) -> (Aim, f32) {
	let share = (into / ECLIPSE_SECONDS).clamp(0.0, 1.0);
	let aim = match shot {
		EclipseShot::Shadow => SOLAR_ECLIPSE.aim(share, sky.sun, MoonShadow::new(sky).spot),
		EclipseShot::CoveredSun => moon_over_sun(share, sky),
		EclipseShot::CopperMoon => moonrise(share, sky),
	};
	let ending = smoothstep(FADE, 0.0, ECLIPSE_SECONDS - into);
	(aim, ending.max(smoothstep(FADE, 0.0, into)))
}

/// The camera's aim `share` (0 to 1) of the way through the shot of a lunar eclipse: from the
/// day side, looking past the Earth's edge at the Moon as it rises over it.
fn moonrise(share: f32, sky: Sky) -> Aim {
	let height = MOONRISE.0 + (MOONRISE.1 - MOONRISE.0) * share;
	let horizon = (1.0 / MOONRISE_DISTANCE).asin();
	let (sin, cos) = (horizon + height.to_radians()).sin_cos();
	let moon_at = scaled(sky.moon, sky.moon_distance);
	// The camera's place depends on where it sees the Moon, which depends a little on its place.
	// Starting from how the Earth's middle sees it, a few rounds settle that.
	let (mut at, mut to_moon, mut up) = (sky.moon, sky.moon, sky.moon);
	for _ in 0..6 {
		up = compass(to_moon).1;
		at = scaled(
			plus(scaled(to_moon, -cos), scaled(up, sin)),
			MOONRISE_DISTANCE,
		);
		to_moon = normalised(plus(moon_at, scaled(at, -1.0)));
	}
	let (sin, cos) = UNDER_MOON.to_radians().sin_cos();
	let forward = normalised(plus(scaled(to_moon, cos), scaled(up, -sin)));
	Aim {
		at,
		forward,
		up: normalised(plus(up, scaled(forward, -dot(up, forward)))),
		zoom: 1.0 / MOONRISE_LENS.to_radians().tan(),
	}
}

/// The camera's aim `share` (0 to 1) of the way through the shot of the Moon covering the sun. The
/// camera is a little way over the Earth in the Moon's shadow, with the Earth behind it, and glides
/// across the shadow, so the Moon glides over the sun: slowest in the middle, where it hides it.
fn moon_over_sun(share: f32, sky: Sky) -> Aim {
	let shadow = MoonShadow::new(sky);
	let middle = shadow.middle_at(COVERED_DISTANCE);
	let (from, to) = COVERED_GLIDE;
	let along = from + (to - from) * share;
	let to_sun = normalised(plus(shadow.sun, scaled(middle, -1.0)));
	let (east, north) = compass(to_sun);
	let across = plus(scaled(east, 0.94), scaled(north, 0.34));
	let at = plus(middle, scaled(across, COVERED_ASIDE * along.powi(3)));
	let forward = normalised(plus(shadow.sun, scaled(at, -1.0)));
	let lens = COVERED_LENS.0 * (COVERED_LENS.1 / COVERED_LENS.0).powf(share);
	Aim {
		at,
		forward,
		up: normalised(plus(north, scaled(forward, -dot(north, forward)))),
		zoom: 1.0 / lens.to_radians().tan(),
	}
}

/// Each eclipse shot has a turn once in this many of the film's own shots. An eclipse is over in a
/// few hours, so they don't wait for all of the [`SHOTS`].
const ECLIPSE_ROUND: usize = 14;

/// The eclipse shot that film number `film` shows next, once `played` of the [`SHOTS`] have ended,
/// if there is an `eclipse` now and it is a shot's turn. Each has its turn once in every
/// [`ECLIPSE_ROUND`] shots, at a random change of shot of its own, but never at the first.
pub fn eclipse_turn(film: u32, played: usize, eclipse: Eclipse) -> Option<EclipseShot> {
	let round = played / ECLIPSE_ROUND;
	let mut turns: [usize; ECLIPSE_ROUND - 1] = std::array::from_fn(|k| k + 1);
	for k in (1..turns.len()).rev() {
		let dice = unit(film.wrapping_mul(1_009) ^ (round * 7_919 + k) as u32);
		turns.swap(k, (dice * (k + 1) as f32) as usize);
	}
	let now = played % ECLIPSE_ROUND;
	let shots = eclipse.shots().iter().zip(turns);
	shots
		.filter(|(_, turn)| *turn == now)
		.map(|(&shot, _)| shot)
		.next()
}

/// The camera's aim at scene time `time` (seconds) of film number `film`, with the sun in
/// direction `sun`; and how dark the picture is (0 to 1). The picture fades to black and back
/// over [`FADE`] on either side of a change, so the camera never jumps in plain sight.
pub fn shot_at(time: f32, film: u32, sun: Vector) -> (Aim, f32) {
	let (played, into) = playing(time, film);
	let shot = SHOTS[shot_number(film, played)];
	let ending = smoothstep(FADE, 0.0, shot.seconds - into);
	// The very first shot starts in full light; the others fade in.
	let starting = if played > 0 {
		smoothstep(FADE, 0.0, into)
	} else {
		0.0
	};
	let aim = shot.aim(into / shot.seconds, sun, sun);
	(aim, ending.max(starting))
}

/// Which of the [`SHOTS`] is showing at scene time `time` of film number `film`.
pub fn showing(time: f32, film: u32) -> usize {
	shot_number(film, playing(time, film).0)
}

/// How many shots of film number `film` have ended by scene time `time`. It goes up by one at each
/// change of shot, when the picture is black.
pub fn shots_ended(time: f32, film: u32) -> usize {
	playing(time, film).0
}

/// How many times film number `film` has shown every one of the [`SHOTS`] by scene time `time`.
pub fn rounds(time: f32, film: u32) -> usize {
	playing(time, film).0 / SHOTS.len()
}

/// Which of the [`SHOTS`] film number `film` shows once `played` others have ended.
fn shot_number(film: u32, played: usize) -> usize {
	order(film, played / SHOTS.len())[played % SHOTS.len()]
}

/// The order film number `film` shows the [`SHOTS`] in, the `round`th time through them. Each
/// round shows every shot once, in an order of its own, and never opens on the shot the last
/// round ended on. The same film always gives the same orders, so nothing has to be remembered.
fn order(film: u32, round: usize) -> [usize; SHOTS.len()] {
	let mut order = shuffled(film, round);
	// Swapping the first two leaves the last alone, so `shuffled` knows how a round ends.
	if round > 0 && order[0] == shuffled(film, round - 1)[SHOTS.len() - 1] {
		order.swap(0, 1);
	}
	order
}

/// The numbers of the [`SHOTS`], shuffled (Fisher-Yates: each place in turn, from the last,
/// swaps with a random one up to it).
fn shuffled(film: u32, round: usize) -> [usize; SHOTS.len()] {
	let mut order = std::array::from_fn(|k| k);
	for k in (1..order.len()).rev() {
		let dice = unit(film.wrapping_mul(977) ^ (round * order.len() + k) as u32);
		order.swap(k, (dice * (k + 1) as f32) as usize);
	}
	order
}

/// How many shots of film number `film` have ended by scene time `time`, and how far it is into
/// the one playing (seconds).
fn playing(time: f32, film: u32) -> (usize, f32) {
	// Every round shows every shot, so they all last equally long.
	let round: f32 = SHOTS.iter().map(|shot| shot.seconds).sum();
	let rounds = (time / round).floor();
	let mut into = time - rounds * round;
	let before = rounds as usize * SHOTS.len();
	for played in before..before + SHOTS.len() {
		let seconds = SHOTS[shot_number(film, played)].seconds;
		if into < seconds {
			return (played, into);
		}
		into -= seconds;
	}
	// Only reached when rounding puts `time` a hair past the end of a round: the next starts.
	(before + SHOTS.len(), 0.0)
}

impl Shot {
	/// Where the camera is `share` (0 to 1) of the way through the shot: gliding through each of its
	/// poses in turn, or steadily from one to the other if there are only two. Distance and lens
	/// change by the same *factor* each second, so coming closer looks as fast from far away as from
	/// nearby.
	fn pose_at(self, share: f32) -> Pose {
		let last = self.poses.len() - 1;
		let along = share.clamp(0.0, 1.0) * last as f32;
		let leg = (along as usize).min(last - 1);
		let glide = |value: fn(&Pose) -> f32| {
			let at = |k: usize| value(&self.poses[k]);
			let (from, to) = (at(leg), at(leg + 1));
			// At either end, the flight is taken to come from or carry on straight.
			let before = if leg > 0 {
				at(leg - 1)
			} else {
				2.0 * from - to
			};
			let after = if leg + 1 < last {
				at(leg + 2)
			} else {
				2.0 * to - from
			};
			curve([before, from, to, after], along - leg as f32)
		};
		Pose {
			longitude: glide(|pose| pose.longitude),
			latitude: glide(|pose| pose.latitude),
			distance: glide(|pose| pose.distance.ln()).exp(),
			tilt: glide(|pose| pose.tilt),
			roll: glide(|pose| pose.roll),
			lens: glide(|pose| pose.lens.ln()).exp(),
		}
	}

	/// The camera's aim `share` (0 to 1) of the way through the shot, with the middle of the
	/// Moon's shadow at `shadow` (only [`Course::Shadow`] uses it).
	fn aim(self, share: f32, sun: Vector, shadow: Vector) -> Aim {
		let pose = self.pose_at(share);
		let (longitude, latitude) = (pose.longitude.to_radians(), pose.latitude.to_radians());
		let on_map = |place| {
			let (east, north) = compass(place);
			(place, east, north)
		};
		let (below, east, north) = match self.course {
			Course::Map => on_map(surface(longitude_of(sun) + longitude, latitude)),
			Course::Sun => on_map(beside(sun, longitude, latitude)),
			Course::Shadow => on_map(beside(shadow, longitude, latitude)),
			Course::Orbit { over, heading } => {
				let from = surface(longitude_of(sun) + over.0.to_radians(), over.1.to_radians());
				on_orbit(from, heading, longitude, latitude)
			}
		};
		let ahead = match self.towards {
			Towards::Bearing(degrees) => {
				let (sin, cos) = degrees.to_radians().sin_cos();
				plus(scaled(north, cos), scaled(east, sin))
			}
			Towards::Sun => normalised(plus(sun, scaled(below, -dot(sun, below)))),
		};
		// From here, the horizon is this far from straight down.
		let horizon = (1.0 / pose.distance).asin();
		let (sin, cos) = (pose.tilt * horizon).sin_cos();
		let forward = plus(scaled(below, -cos), scaled(ahead, sin));
		let up = match self.upright {
			Upright::Horizon => plus(scaled(ahead, cos), scaled(below, sin)),
			Upright::North => normalised(plus(north, scaled(forward, -dot(north, forward)))),
		};
		let right = cross(forward, up);
		let (sin, cos) = pose.roll.to_radians().sin_cos();
		Aim {
			at: scaled(below, pose.distance),
			forward,
			up: plus(scaled(up, cos), scaled(right, sin)),
			zoom: 1.0 / pose.lens.to_radians().tan(),
		}
	}
}

/// The number `share` (0 to 1) of the way from `values[1]` to `values[2]`, on a smooth curve (a
/// *Catmull-Rom spline*) that also takes in the one before and the one after them, so nothing jerks
/// where one stretch of a flight meets the next.
fn curve([before, from, to, after]: [f32; 4], share: f32) -> f32 {
	let bend = 2.0 * before - 5.0 * from + 4.0 * to - after;
	let twist = 3.0 * (from - to) + after - before;
	from + 0.5 * share * (to - before + share * (bend + share * twist))
}

/// The place at `longitude` and `latitude` (radians) when `middle` counts as 0, 0.
fn beside(middle: Vector, longitude: f32, latitude: f32) -> Vector {
	let (east, north) = compass(middle);
	let place = surface(longitude, latitude);
	normalised(plus(
		scaled(middle, place.2),
		plus(scaled(east, place.0), scaled(north, place.1)),
	))
}

/// The place `along` and `aside` (radians) on the orbit that sets out from `from` on the compass
/// bearing `heading` (see [`Course::Orbit`]), and which way is ahead and left there (one unit long
/// each).
fn on_orbit(from: Vector, heading: f32, along: f32, aside: f32) -> (Vector, Vector, Vector) {
	let (east, north) = compass(from);
	let (sin, cos) = heading.to_radians().sin_cos();
	let ahead = plus(scaled(north, cos), scaled(east, sin));
	let left = plus(scaled(north, sin), scaled(east, -cos));
	// The orbit is the equator of a map of its own, turned to where it really is.
	let turned = |v: Vector| {
		plus(
			scaled(ahead, v.0),
			plus(scaled(left, v.1), scaled(from, v.2)),
		)
	};
	let place = surface(along, aside);
	let (on, across) = compass(place);
	(turned(place), turned(on), turned(across))
}

/// Which way is east and north on the ground at `place` (one unit long each).
pub fn compass(place: Vector) -> (Vector, Vector) {
	let (sin, cos) = longitude_of(place).sin_cos();
	let east = (cos, 0.0, -sin);
	let (sin_lat, cos_lat) = latitude_of(place).sin_cos();
	(east, (-sin * sin_lat, cos_lat, -cos * sin_lat))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::earth_globe::{Camera, length, limb_point, project, project_far};
	use crate::earth_sky::{moon_from, sky_at};

	/// The sun over the equator, and as far north and south as it gets, at different times.
	const SUNS: [(f32, f32); 5] = [
		(0.0, 0.0),
		(1.0, 23.4),
		(-2.0, -23.4),
		(3.0, 11.0),
		(0.4, -17.0),
	];

	fn suns() -> impl Iterator<Item = Vector> {
		SUNS.into_iter()
			.map(|(longitude, latitude)| surface(longitude, latitude.to_radians()))
	}

	/// The angle between two directions (degrees).
	fn between(a: Vector, b: Vector) -> f32 {
		dot(a, b).clamp(-1.0, 1.0).acos().to_degrees()
	}

	#[test]
	fn the_whole_visible_globe_is_ahead() {
		for sun in suns() {
			for shot in SHOTS {
				for step in 0..=20 {
					let aim = shot.aim(step as f32 / 20.0, sun, sun);
					let down = scaled(normalised(aim.at), -1.0);
					let horizon = (1.0 / length(aim.at)).asin().to_degrees();
					assert!(between(aim.forward, down) + horizon < 85.0, "{shot:?}");
				}
			}
		}
	}

	#[test]
	fn the_camera_stays_square_and_never_jumps_within_a_shot() {
		for sun in suns() {
			for shot in SHOTS {
				let steps = (shot.seconds * 10.0) as usize;
				let mut last: Option<Aim> = None;
				for step in 0..=steps {
					let aim = shot.aim(step as f32 / steps as f32, sun, sun);
					assert!((length(aim.forward) - 1.0).abs() < 1e-3);
					assert!((length(aim.up) - 1.0).abs() < 1e-3);
					assert!(dot(aim.forward, aim.up).abs() < 1e-3);
					if let Some(last) = last {
						// At most half a degree in a tenth of a second.
						assert!(between(aim.up, last.up) < 0.5, "{shot:?}");
						assert!(between(aim.forward, last.forward) < 0.5, "{shot:?}");
					}
					last = Some(aim);
				}
			}
		}
	}

	#[test]
	fn the_sun_rises_and_sets_in_the_sun_shots_all_year() {
		for sun in suns() {
			for shot in SHOTS.iter().filter(|shot| shot.course == Course::Sun) {
				// How far the sun is above the Earth's edge, seen from the camera (degrees).
				let height = |share: f32| {
					let aim = shot.aim(share, sun, sun);
					let down = scaled(normalised(aim.at), -1.0);
					between(sun, down) - (1.0 / length(aim.at)).asin().to_degrees()
				};
				assert!(
					height(0.0) * height(1.0) < 0.0,
					"{} {}",
					height(0.0),
					height(1.0)
				);
				// And it is in the picture as it does.
				let crossing = (0..=100)
					.map(|step| step as f32 / 100.0)
					.min_by(|a, b| height(*a).abs().total_cmp(&height(*b).abs()))
					.expect("there are steps");
				let aim = shot.aim(crossing, sun, sun);
				assert!(between(aim.forward, sun) < shot.poses[0].lens);
			}
		}
	}

	#[test]
	fn each_shot_lasts_its_time_behind_a_fade() {
		let sun = surface(0.0, 0.0);
		assert_eq!(shot_at(0.0, 0, sun).1, 0.0);
		let end = SHOTS[showing(0.0, 0)].seconds;
		assert!(shot_at(end - 0.01, 0, sun).1 > 0.99);
		assert!(shot_at(end + 0.01, 0, sun).1 > 0.99);
		assert_eq!(shot_at(end + 5.0, 0, sun).1, 0.0);
		assert_eq!(playing(end + 5.0, 0), (1, 5.0));
	}

	#[test]
	fn every_round_shows_every_shot_once_and_never_one_twice_running() {
		for film in 0..500 {
			let mut last = None;
			for round in 0..5 {
				let order = order(film, round);
				let mut sorted = order;
				sorted.sort_unstable();
				assert_eq!(sorted, std::array::from_fn(|k| k));
				assert_ne!(last, Some(order[0]), "film {film}, round {round}");
				last = order.last().copied();
			}
		}
	}

	#[test]
	fn films_open_on_any_shot_and_run_in_different_orders() {
		let sun = surface(0.0, 0.0);
		let mut opened = [0; SHOTS.len()];
		for film in 0..100 * SHOTS.len() as u32 {
			let first = showing(0.0, film);
			opened[first] += 1;
			assert_eq!(shot_at(0.0, film, sun).0, SHOTS[first].aim(0.0, sun, sun));
			assert_ne!(order(film, 0), order(film + 1, 0));
			assert_ne!(order(film, 0), order(film, 1));
		}
		// About 100 each.
		assert!(opened.iter().all(|&n| (60..150).contains(&n)), "{opened:?}");
	}

	#[test]
	fn the_film_carries_on_into_the_next_round() {
		let round: f32 = SHOTS.iter().map(|shot| shot.seconds).sum();
		let (played, into) = playing(round + 10.0, 3);
		assert_eq!(played, SHOTS.len());
		assert!((into - 10.0).abs() < 0.01);
		assert_eq!(rounds(round - 1.0, 3), 0);
		assert_eq!(rounds(round + 1.0, 3), 1);
		// The change of round is hidden in the dark, like any other change of shot.
		let sun = surface(0.0, 0.0);
		assert!(shot_at(round - 0.01, 3, sun).1 > 0.99);
		assert!(shot_at(round + 0.01, 3, sun).1 > 0.99);
	}

	/// The camera through the whole of the eclipse shot `shot`, at `when` (seconds since 1970).
	fn eclipse_film(shot: EclipseShot, when: f64) -> Vec<(Camera, Sky)> {
		(0..=130)
			.map(|second| {
				let sky = sky_at(when + f64::from(second));
				let aim = eclipse_shot_at(shot, second as f32, sky).0;
				assert!(dot(aim.forward, aim.up).abs() < 1e-3);
				assert!((length(aim.up) - 1.0).abs() < 1e-3);
				(Camera::new(aim, 0.0, 0.0, 800.0, 600.0), sky)
			})
			.collect()
	}

	#[test]
	fn the_solar_shot_keeps_the_shadow_in_the_picture() {
		// 6 February and 2 August 2027.
		for when in [1_801_929_600.0, 1_817_201_220.0] {
			for (camera, sky) in eclipse_film(EclipseShot::Shadow, when) {
				let spot = MoonShadow::new(sky).spot;
				assert!(camera.facing(spot) > 0.1);
				let (x, y) = project(camera, spot);
				assert!((80.0..720.0).contains(&x) && (60.0..540.0).contains(&y));
			}
		}
	}

	#[test]
	fn the_lunar_shot_shows_the_moon_over_the_earths_edge() {
		// 12 January and 31 December 2028.
		for when in [1_831_263_180.0, 1_861_894_320.0] {
			for (camera, sky) in eclipse_film(EclipseShot::CopperMoon, when) {
				let (moon, _) = moon_from(camera, sky);
				// Wholly clear of the Earth and its air.
				let down = scaled(normalised(camera.at), -1.0);
				let horizon = (1.0 / length(camera.at)).asin().to_degrees();
				assert!(between(moon, down) - horizon > 0.4);
				let (x, y) = project_far(camera, moon).expect("it is ahead");
				assert!(
					(x - 400.0).abs() < 1.0 && (100.0..300.0).contains(&y),
					"{x} {y}"
				);
				// The Earth's edge is in the picture under it.
				let edge = limb_point(camera, moon);
				let (_, y) = project(camera, edge);
				assert!((200.0..600.0).contains(&y), "{y}");
			}
		}
	}

	#[test]
	fn the_moon_covers_the_sun_and_uncovers_it_again() {
		// 2 August 2027 is total; 6 February 2027 leaves a ring; on 14 January 2029 the middle of
		// the shadow misses the Earth.
		for (when, most) in [
			(1_817_201_220.0, 1.0),
			(1_801_929_600.0, 0.86),
			(1_863_105_300.0, 0.7),
		] {
			let covered: Vec<f32> = eclipse_film(EclipseShot::CoveredSun, when)
				.into_iter()
				.map(|(camera, sky)| {
					// The whole Earth is well behind the camera's view.
					let down = scaled(normalised(camera.at), -1.0);
					let horizon = (1.0 / length(camera.at)).asin().to_degrees();
					assert!(between(camera.forward, down) - horizon > 30.0);
					MoonShadow::new(sky).covered_from(camera.at)
				})
				.collect();
			assert!(covered[0] < 0.3, "{}", covered[0]);
			assert!(covered[130] < 0.85, "{}", covered[130]);
			let longest = covered.iter().filter(|&&c| c >= most - 0.02).count();
			assert!(longest > 30, "{when}: covered for {longest} seconds");
		}
	}

	#[test]
	fn each_round_has_room_for_every_eclipse_shot_once() {
		for film in 0..200 {
			for round in 0..3 {
				for eclipse in [Eclipse::Solar, Eclipse::Lunar] {
					let first = round * ECLIPSE_ROUND;
					assert_eq!(eclipse_turn(film, first, eclipse), None);
					let shown: Vec<EclipseShot> = (first..first + ECLIPSE_ROUND)
						.filter_map(|played| eclipse_turn(film, played, eclipse))
						.collect();
					assert_eq!(shown.len(), eclipse.shots().len());
					assert!(eclipse.shots().iter().all(|shot| shown.contains(shot)));
				}
			}
		}
	}

	#[test]
	fn the_shots_differ_like_a_films() {
		let distances = SHOTS.map(|shot| {
			let distances = shot.poses.iter().map(|pose| pose.distance);
			distances.fold(f32::INFINITY, f32::min)
		});
		assert!(distances.iter().any(|d| *d < 1.8), "none is close");
		assert!(distances.iter().any(|d| *d > 7.0), "none is far away");
		assert!(
			SHOTS.iter().any(|shot| shot.poses[0].lens < 7.0),
			"no long lens"
		);
		assert!(SHOTS.iter().filter(|shot| shot.poses[0].tilt > 0.8).count() >= 3);
	}

	#[test]
	fn no_shot_stands_still() {
		let sun = surface(0.0, 0.0);
		for shot in SHOTS {
			let start = normalised(shot.aim(0.0, sun, sun).at);
			// How far round the Earth the camera gets from where it set out (degrees).
			let farthest = (1..=20)
				.map(|step| normalised(shot.aim(step as f32 / 20.0, sun, sun).at))
				.map(|place| between(place, start))
				.fold(0.0, f32::max);
			assert!(farthest > 10.0, "only {farthest} degrees: {shot:?}");
		}
	}

	#[test]
	fn a_flight_passes_through_all_its_poses() {
		let near = |a: f32, b: f32| (a - b).abs() < 1e-3 * (1.0 + b.abs());
		for shot in SHOTS {
			let last = shot.poses.len() - 1;
			for (k, &wanted) in shot.poses.iter().enumerate() {
				let pose = shot.pose_at(k as f32 / last as f32);
				assert!(near(pose.longitude, wanted.longitude), "{pose:?}");
				assert!(near(pose.distance, wanted.distance), "{pose:?}");
				assert!(near(pose.tilt, wanted.tilt), "{pose:?}");
				assert!(near(pose.roll, wanted.roll), "{pose:?}");
				assert!(near(pose.lens, wanted.lens), "{pose:?}");
			}
		}
		// With only two poses, it goes steadily: halfway in time is halfway there.
		let halfway = SHOTS[0].pose_at(0.5);
		assert!(near(halfway.longitude, 18.0) && near(halfway.latitude, 18.0));
		assert!(near(halfway.distance, (3.5_f32 * 2.9).sqrt()));
	}

	#[test]
	fn an_orbit_sets_out_on_its_heading() {
		let from = surface(0.6, 0.4);
		let (east, north) = compass(from);
		for (heading, ahead, left) in [(0.0, north, scaled(east, -1.0)), (90.0, east, north)] {
			let (place, on, across) = on_orbit(from, heading, 0.0, 0.0);
			assert!(between(place, from) < 0.1);
			assert!(between(on, ahead) < 0.1 && between(across, left) < 0.1);
			// A quarter of the way round, it is straight above where it was heading.
			let (place, _, _) = on_orbit(from, heading, 90_f32.to_radians(), 0.0);
			assert!(between(place, ahead) < 0.1);
		}
	}

	#[test]
	fn the_ground_never_races_across_the_picture() {
		// The light's sheet glides well only while the picture moves by less than one of its
		// squares in one of its stretches of time (see `earth.rs`: 100,000 squares, 12 stretches a
		// second). A square picture two units wide is about 316 squares across.
		let fastest_allowed = 2.0 / 316.0 * 12.0;
		let sun = surface(0.0, 0.3);
		for shot in SHOTS {
			let mut fastest: f32 = 0.0;
			for second in 0..shot.seconds as usize {
				let camera = |later: f32| {
					let share = (second as f32 + later) / shot.seconds;
					Camera::new(shot.aim(share, sun, sun), -1.0, -1.0, 2.0, 2.0)
				};
				let (now, next) = (camera(0.0), camera(0.5));
				for spot in 0..2592 {
					let (column, row) = ((spot % 72) as f32, (spot / 72) as f32);
					let latitude = (row * 5.0 - 87.5).to_radians();
					let place = surface((column * 5.0).to_radians(), latitude);
					let (x, y) = project(now, place);
					if now.facing(place) > 0.0 && x.abs() < 1.0 && y.abs() < 1.0 {
						let (to_x, to_y) = project(next, place);
						fastest = fastest.max((to_x - x).hypot(to_y - y) / 0.5);
					}
				}
			}
			assert!(fastest < fastest_allowed, "{fastest}: {shot:?}");
		}
	}
}
