//! The retro interface's own colors: one ink on black, like an old screen. (It can also be drawn
//! in a theme's colors.) The black takes a
//! little color from the playing track's cover. The Android app has the same look, worked out in
//! its `interface_colors.rs`; keep the numbers here the same as there.

use audious_library::settings::RetroInk;
use gpui::{Hsla, rgb};

use crate::cover::readable_on;
use crate::ui::{DEFAULT_DANGER, mix};

/// The shade of each color the interface can be drawn in, as `0xRRGGBB`.
pub fn ink_rgb(ink: RetroInk) -> u32 {
	match ink {
		RetroInk::Amber => 0xf59653,
		RetroInk::Green => 0x5fe07a,
		RetroInk::Cyan => 0x5cd3e6,
		RetroInk::Blue => 0x8aabff,
		// Indigo and violet are only in this app so far, not in the Android one.
		RetroInk::Indigo => 0xa59eff,
		RetroInk::Violet => 0xc792ff,
		RetroInk::Pink => 0xf28ac6,
		RetroInk::Red => 0xff8778,
		RetroInk::White => 0xe8e8de,
	}
}

/// The black of an old screen, with nothing playing or a cover without color.
const BLACK: u32 = 0x0f100b;
/// How light and how colorful the tinted black is: enough to see the color, and dark enough to
/// still be the black behind the ink.
const PAPER_LIGHTNESS: f32 = 0.08;
const PAPER_MAX_SATURATION: f32 = 0.6;

/// The interface's colors when drawn in `ink`, by name (see `crate::ui::COLOR_KEYS`). `cover` is the strongest
/// color of the playing track's cover, or `None` without a cover or for a black and white one.
///
/// "It worked", "careful" and "something went wrong" keep their usual green, orange and red (made
/// lighter if needed): there the color itself says something.
pub fn colors(ink: RetroInk, cover: Option<Hsla>) -> Vec<(&'static str, Hsla)> {
	let ink: Hsla = rgb(ink_rgb(ink)).into();
	let paper = paper(cover);
	let bright = mix(ink, gpui::white(), 0.45);
	let line = mix(paper, ink, 0.45);
	let fill = mix(paper, ink, 0.22);
	let panel = mix(paper, ink, 0.07);
	vec![
		("window_background", paper),
		("foreground", ink),
		("muted_foreground", mix(paper, ink, 0.82)),
		("primary", bright),
		("primary_track", fill),
		("bar", ink),
		("muted", fill),
		("secondary", panel),
		("border", line),
		("sidebar", paper),
		("list_hover", panel),
		("list_active", fill),
		("popover", paper),
		("danger", readable_on(DEFAULT_DANGER, paper)),
	]
}

/// The background: a very dark shade of the cover's color, or plain black.
fn paper(cover: Option<Hsla>) -> Hsla {
	cover.map_or(rgb(BLACK).into(), |color| Hsla {
		s: color.s.min(PAPER_MAX_SATURATION),
		l: PAPER_LIGHTNESS,
		a: 1.0,
		..color
	})
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::cover::contrast;
	use crate::ui::Theme;
	use gpui::hsla;

	/// The whole theme of `ink` for `cover`, as the views see it.
	fn theme(ink: RetroInk, cover: Option<Hsla>) -> Theme {
		let colors = colors(ink, cover);
		Theme::from_colors(true, |key| {
			colors.iter().find(|(k, _)| *k == key).map(|&(_, c)| c)
		})
	}

	#[test]
	fn without_a_cover_color_the_background_is_black() {
		assert_eq!(
			theme(RetroInk::Amber, None).window_background,
			rgb(BLACK).into()
		);
	}

	#[test]
	fn the_cover_tints_the_background_and_not_the_ink() {
		let blue = hsla(0.6, 0.9, 0.5, 1.0);
		let ink = RetroInk::Amber;
		let theme = theme(ink, Some(blue));
		assert_eq!(theme.window_background.h, blue.h);
		assert_eq!(theme.window_background.l, PAPER_LIGHTNESS);
		assert_eq!(theme.foreground, rgb(ink_rgb(ink)).into());
	}

	#[test]
	fn text_is_readable_on_every_cover() {
		for (ink, hue) in RetroInk::ALL
			.into_iter()
			.flat_map(|ink| (0..36).map(move |hue| (ink, hue)))
		{
			let theme = theme(ink, Some(hsla(hue as f32 / 36.0, 1.0, 0.5, 1.0)));
			// 4.5 is what the accessibility guidelines ask for.
			for (text, background) in [
				(theme.foreground, theme.list_active),
				(theme.muted_foreground, theme.list_hover),
				(theme.success, theme.background),
				(theme.warning, theme.background),
				(theme.danger, theme.background),
			] {
				let ratio = contrast(text, background);
				assert!(
					ratio >= 4.5,
					"{ink:?}, hue {hue}: {text:?} on {background:?}: {ratio}"
				);
			}
			assert!(
				contrast(theme.primary, theme.background)
					> contrast(theme.foreground, theme.background),
				"the playing track is brighter than the others"
			);
		}
	}
}
