//! A window of its own for a menu that doesn't fit in the app's window.
//!
//! Menus are normally drawn inside the window. In a small window, a long one (such as the
//! Playlist menu) had to be pushed over the menu bar, and its last entries were cut off. On
//! Wayland such a menu gets a *popup*: a small extra window that the desktop places next to its
//! button, wherever the screen has room. GPUI has no popups on X11, macOS and Windows; there
//! every menu stays inside the window.
//!
//! The popup only shows the menu and takes the mouse. The keyboard, the shortcuts and what a
//! screen reader hears stay with the app's window, where the menu is still present but takes
//! no room (see [`menu_layer`]).

use std::cell::Cell;
use std::rc::Rc;

use gpui::popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions};
use gpui::{
	Anchor, AnyElement, AnyWindowHandle, App, AppContext, Bounds, Context, DismissEvent, Entity,
	InteractiveElement, IntoElement, ParentElement, Pixels, Point, Render, Size, Styled,
	WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
	anchored, canvas, deferred, div, point, prelude::FluentBuilder, px, size,
};

use super::menu::PopupMenu;
use super::{ActiveTheme, rems_from_px};

/// Space between a menu and the button it belongs to, in pixels at normal size.
const GAP: f32 = 4.0;
/// Menus inside the window keep this far from its edges, in pixels.
const MARGIN: f32 = 8.0;

/// Where an open menu is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
	/// Not decided: the menu's size isn't known until it has been laid out once.
	Unknown,
	/// Inside the app's window.
	InWindow,
	/// In a popup, which may still be opening.
	Popup,
}

/// Whether menus can have a popup here.
fn popups_supported(cx: &App) -> bool {
	cfg!(target_os = "linux") && cx.compositor_name() == "Wayland"
}

/// Where a menu belongs: the point it hangs from, which of its corners is there, and how far
/// from the point that corner is kept.
#[derive(Clone, Copy)]
struct Spot {
	at: Point<Pixels>,
	anchor: Anchor,
	gap: Point<Pixels>,
}

impl Spot {
	/// The area a menu of this size takes up if nothing is in its way.
	fn area(&self, size: Size<Pixels>) -> Bounds<Pixels> {
		let corner = self.at + self.gap;
		let (right, bottom) = sides(self.anchor);
		let x = if right {
			corner.x - size.width
		} else {
			corner.x
		};
		let y = if bottom {
			corner.y - size.height
		} else {
			corner.y
		};
		Bounds::new(point(x, y), size)
	}
}

/// Whether `anchor` is on the right, and whether it is at the bottom.
fn sides(anchor: Anchor) -> (bool, bool) {
	(
		matches!(anchor, Anchor::TopRight | Anchor::BottomRight),
		matches!(anchor, Anchor::BottomLeft | Anchor::BottomRight),
	)
}

/// Whether `area` is inside a window of this size, with the margin around it.
fn fits(area: Bounds<Pixels>, window: Size<Pixels>) -> bool {
	let margin = px(MARGIN);
	area.left() >= margin
		&& area.top() >= margin
		&& area.right() <= window.width - margin
		&& area.bottom() <= window.height - margin
}

/// Shows the open `menu` on top of everything. Its `anchor` corner hangs from the top-left corner
/// of the element this is put in, `indent` pixels (at normal size) to the right.
pub fn menu_layer(menu: &Entity<PopupMenu>, anchor: Anchor, indent: f32, cx: &App) -> AnyElement {
	let place = match menu.read(cx).place() {
		Place::Unknown if !popups_supported(cx) => Place::InWindow,
		place => place,
	};
	// Where the menu hangs from. Filled in when this element is laid out, which is before the
	// menu is, because `deferred` puts that off until the end.
	let at = Rc::new(Cell::new(Point::default()));
	let measured_at = at.clone();
	let (_, bottom) = sides(anchor);
	let measured = menu.clone();
	div()
		.child(
			canvas(
				move |bounds, _, _| measured_at.set(bounds.origin),
				|_, _, _, _| {},
			)
			.absolute(),
		)
		.child(deferred(
			anchored()
				.anchor(anchor)
				.snap_to_window_with_margin(px(MARGIN))
				.child(
					div()
						.relative()
						.ml(rems_from_px(indent))
						.map(|d| {
							if bottom {
								d.mb(rems_from_px(GAP))
							} else {
								d.mt(rems_from_px(GAP))
							}
						})
						.map(|d| match place {
							// For the one frame it takes to measure the menu.
							Place::Unknown => d.opacity(0.),
							Place::InWindow => d.occlude(),
							Place::Popup => d.size_0().overflow_hidden(),
						})
						.child(menu.clone())
						.when(place == Place::Unknown, |d| {
							d.child(
								canvas(
									move |bounds, window, cx| {
										let unit = rems_from_px(1.).to_pixels(window.rem_size());
										let gap = if bottom { -GAP } else { GAP };
										let spot = Spot {
											at: at.get(),
											anchor,
											gap: point(unit * indent, unit * gap),
										};
										// Not from inside the drawing itself, where asking for
										// another frame would be ignored.
										window.defer(cx, move |window, cx| {
											choose_place(&measured, spot, bounds.size, window, cx)
										});
									},
									|_, _, _, _| {},
								)
								.absolute()
								.size_full(),
							)
						}),
				),
		))
		.into_any_element()
}

/// Now that the menu's size is known: leave it in the window if it fits there, or else open a
/// popup for it.
fn choose_place(
	menu: &Entity<PopupMenu>,
	spot: Spot,
	size: Size<Pixels>,
	window: &mut Window,
	cx: &mut App,
) {
	if menu.read(cx).place() != Place::Unknown {
		return;
	}
	if fits(spot.area(size), window.viewport_size()) {
		menu.update(cx, |menu, cx| menu.set_place(Place::InWindow, cx));
		return;
	}
	menu.update(cx, |menu, cx| {
		menu.set_place(Place::Popup, cx);
		menu.close_with_window_focus(window, cx);
	});
	let shown = menu.downgrade();
	let (parent, rem_size) = (window.window_handle(), window.rem_size());
	let opened = cx.open_window(popup_options(parent, spot, size), move |window, cx| {
		cx.new(|cx| MenuWindow::new(shown, parent, rem_size, window, cx))
	});
	let menu = menu.downgrade();
	cx.spawn(async move |cx| {
		if let Err(e) = opened.await {
			log::warn!("cannot open a popup for the menu, so it stays in the window: {e:#}");
			// Fails only if the menu has been closed meanwhile.
			let _ = menu.update(cx, |menu, cx| menu.set_place(Place::InWindow, cx));
		}
	})
	.detach();
}

/// The popup window for a menu of this size.
fn popup_options(parent: AnyWindowHandle, spot: Spot, menu: Size<Pixels>) -> WindowOptions {
	// The menu extends away from the corner it hangs from.
	let gravity = match sides(spot.anchor) {
		(false, false) => PopupGravity::BottomRight,
		(true, false) => PopupGravity::BottomLeft,
		(false, true) => PopupGravity::TopRight,
		(true, true) => PopupGravity::TopLeft,
	};
	// Whole pixels, rounded up, so no entry is cut off.
	let menu = size(menu.width.ceil(), menu.height.ceil());
	WindowOptions {
		kind: WindowKind::AnchoredPopup(PopupOptions {
			parent,
			anchor_rect: Bounds::new(spot.at, size(px(1.), px(1.))),
			anchor: PopupAnchor::TopLeft,
			gravity,
			// At the edge of the screen: open the other way, or else move along, or else shrink
			// (the entries then scroll).
			constraint_adjustment: PopupConstraintAdjustment::FLIP_Y
				| PopupConstraintAdjustment::SLIDE_X
				| PopupConstraintAdjustment::SLIDE_Y
				| PopupConstraintAdjustment::RESIZE_Y,
			offset: spot.gap,
			// The keyboard stays with the app's window.
			grab: false,
		}),
		window_bounds: Some(WindowBounds::Windowed(Bounds::new(Point::default(), menu))),
		window_background: WindowBackgroundAppearance::Transparent,
		titlebar: None,
		focus: false,
		..Default::default()
	}
}

/// What a menu's popup shows: the menu, filling it.
struct MenuWindow {
	/// Weak, so the popup doesn't keep a menu alive that has been closed.
	menu: WeakEntity<PopupMenu>,
	/// The app's window, where the picked entry runs.
	parent: AnyWindowHandle,
	/// The app window's magnification.
	rem_size: Pixels,
}

impl MenuWindow {
	fn new(
		menu: WeakEntity<PopupMenu>,
		parent: AnyWindowHandle,
		rem_size: Pixels,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		if let Some(menu) = menu.upgrade() {
			cx.observe(&menu, |_, _, cx| cx.notify()).detach();
			// A menu closes by saying so, or by being replaced (another title in the menu bar).
			cx.subscribe_in(&menu, window, |_, _, _: &DismissEvent, window, _| {
				window.remove_window()
			})
			.detach();
			cx.observe_release_in(&menu, window, |_, _, window, _| window.remove_window())
				.detach();
		} else {
			// Closed before the popup was there.
			window.remove_window();
		}
		Self {
			menu,
			parent,
			rem_size,
		}
	}
}

impl Render for MenuWindow {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		window.set_rem_size(self.rem_size);
		let height = window.viewport_size().height;
		let font = cx.theme().font_family.clone();
		let parent = self.parent;
		let sheet = self
			.menu
			.update(cx, |menu, cx| menu.popup_sheet(parent, height, window, cx));
		// An error means the menu has just been closed; this window is about to close too.
		div().size_full().font_family(font).children(sheet.ok())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn spot(anchor: Anchor) -> Spot {
		Spot {
			at: point(px(100.), px(200.)),
			anchor,
			gap: point(px(0.), px(4.)),
		}
	}

	#[test]
	fn a_menu_extends_away_from_the_corner_it_hangs_from() {
		let menu = size(px(50.), px(80.));
		let below = spot(Anchor::TopLeft).area(menu);
		assert_eq!(below.origin, point(px(100.), px(204.)));
		let below_left = spot(Anchor::TopRight).area(menu);
		assert_eq!(below_left.origin, point(px(50.), px(204.)));
		let mut above = spot(Anchor::BottomRight);
		above.gap.y = px(-4.);
		assert_eq!(above.area(menu).origin, point(px(50.), px(116.)));
	}

	#[test]
	fn only_a_menu_that_would_be_pushed_or_cut_off_leaves_the_window() {
		let area = spot(Anchor::TopLeft).area(size(px(50.), px(80.)));
		// It ends at 150 by 284; the margin is 8.
		assert!(fits(area, size(px(158.), px(292.))));
		assert!(!fits(area, size(px(157.), px(292.))), "too narrow");
		assert!(!fits(area, size(px(158.), px(291.))), "too low");
		let far_left = spot(Anchor::TopRight).area(size(px(95.), px(80.)));
		assert!(!fits(far_left, size(px(500.), px(500.))));
	}
}
