//! Buttons: an icon, a label, or both, in one of a few looks.
//!
//! ```ignore
//! Button::new("play")
//! .icon(IconName::Play)
//! .ghost()
//! .small()
//! .tooltip_for_action("Play / Pause", &PlayPause, CONTEXT)
//! .on_click(cx.listener(|this, _, _, cx| this.toggle_pause(cx)))
//! ```
//!
//! Buttons in popups should also call [`Button::focusable`], so Tab and W/S stop on them and
//! F, Space or Enter presses them. Buttons in the main window stay out of the keyboard's way:
//! there the keys drive the playlist and library, and each toolbar button has a shortcut.

use std::rc::Rc;

use gpui::{
	Action, App, ClickEvent, Div, ElementId, FocusHandle, Hsla, InteractiveElement, Interactivity,
	IntoElement, KeyContext, NoAction, ParentElement, Pixels, Rems, RenderOnce, Role, SharedString,
	Stateful, StatefulInteractiveElement, Styled, Window, actions, div, prelude::FluentBuilder, px,
	relative, transparent_black,
};

use super::a11y::{OnSpokenPress, description, toggled};
use super::keys::bind;
use super::menu::binding_text;
use super::overlay::{FocusNext, FocusPrevious};
use super::{ActiveTheme, Icon, IconName, Theme, Tooltip, h_flex, rems_from_px};

actions!(audious_button, [Press]);

/// The key context of a button that has keyboard focus.
const BUTTON_CONTEXT: &str = "AudiousButton";

/// The key context of a [`button_row`].
const BUTTON_ROW_CONTEXT: &str = "AudiousButtonRow";

/// Binds the keys for a focused button. GPUI itself presses a focused button when Space or
/// Enter is released; binding them to `NoAction` here stops the key going on to a shortcut
/// first (Space would otherwise also play or pause). F is bound to [`Press`].
///
/// In a [`button_row`], A/D and ←/→ move between the buttons, matching their side-by-side
/// layout; W/S and ↑/↓ are switched off there (Tab and Shift+Tab still work). Call once at
/// startup.
pub fn init(cx: &mut App) {
	let context = Some(BUTTON_CONTEXT);
	cx.bind_keys([
		bind("space", NoAction, context),
		bind("enter", NoAction, context),
		bind("f", Press, context),
	]);
	let row = Some(BUTTON_ROW_CONTEXT);
	cx.bind_keys([
		bind("a", FocusPrevious, row),
		bind("left", FocusPrevious, row),
		bind("d", FocusNext, row),
		bind("right", FocusNext, row),
		bind("w", NoAction, row),
		bind("up", NoAction, row),
		bind("s", NoAction, row),
		bind("down", NoAction, row),
	]);
}

/// A row of [`Button::focusable`] buttons side by side, such as a popup's "No" and "Yes":
/// A/D and ←/→ move between them (see [`init`]). The popup handles the moves, so use it
/// inside a dialog.
pub fn button_row() -> Div {
	h_flex().key_context(BUTTON_ROW_CONTEXT).gap_2()
}

/// A keyboard focus for [`pressable`], kept between redraws under `key` (which must be
/// unique among its siblings). Tab and W/S stop on it.
pub fn keyed_focus(key: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> FocusHandle {
	window
		.use_keyed_state((key.into(), "focus"), cx, |_, cx| {
			cx.focus_handle().tab_stop(true)
		})
		.read(cx)
		.clone()
}

/// Makes a clickable element that isn't a [`Button`] (a link, an entry in a list) work like
/// a [`Button::focusable`] one: Tab and W/S stop on it (`focus` must be a tab stop, e.g. from
/// [`keyed_focus`]), a ring in the accent color shows it has focus, and a click or F, Space
/// or Enter runs `on_press`. Use it instead of the element's own `on_click`. Give the element a
/// `role` and an `aria_label` first, so that a screen reader can say what it is.
pub fn pressable(
	element: Stateful<Div>,
	focus: &FocusHandle,
	on_press: impl Fn(&mut Window, &mut App) + 'static,
	window: &Window,
	cx: &App,
) -> Stateful<Div> {
	let ring = if focus.is_focused(window) {
		cx.theme().primary
	} else {
		transparent_black()
	};
	let on_press = Rc::new(on_press);
	let click = on_press.clone();
	let reader = on_press.clone();
	element
		.key_context(BUTTON_CONTEXT)
		.track_focus(focus)
		// Always a border, see-through until focused, so focus doesn't change the size.
		.border_1()
		.border_color(ring)
		.on_click(move |_, window, cx| click(window, cx))
		.on_spoken_press(move |window, cx| reader(window, cx))
		.on_action(move |_: &Press, window, cx| on_press(window, cx))
}

/// How big a button is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Size {
	XSmall,
	Small,
	Medium,
}

impl Size {
	/// Height (20, 24 or 32 pixels at the default size); icon-only buttons are square.
	fn height(self) -> Rems {
		match self {
			Size::XSmall => rems_from_px(20.),
			Size::Small => rems_from_px(24.),
			Size::Medium => rems_from_px(32.),
		}
	}

	/// Space left and right of the content, for buttons with a label.
	fn padding_x(self) -> Rems {
		match self {
			Size::XSmall => rems_from_px(4.),
			Size::Small => rems_from_px(8.),
			Size::Medium => rems_from_px(10.),
		}
	}

	/// Icon size (12, 14 or 16 pixels at the default size).
	fn icon(self) -> Rems {
		match self {
			Size::XSmall => rems_from_px(12.),
			Size::Small => rems_from_px(14.),
			Size::Medium => rems_from_px(16.),
		}
	}
}

/// What a button looks like.
#[derive(Clone, Copy, Debug)]
enum Variant {
	/// No background until hovered; for toolbars and icon buttons.
	Ghost,
	/// A thin border and no fill.
	Outline,
	/// Colors chosen by the caller.
	Custom(ButtonCustomVariant),
}

/// The colors one button state uses.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Colors {
	bg: Hsla,
	fg: Hsla,
	hover_bg: Hsla,
	hover_fg: Hsla,
	/// Background while the mouse button is held down on it.
	pressed_bg: Hsla,
	/// Background while `selected` (e.g. the open menu's title).
	selected_bg: Hsla,
	border: Option<Hsla>,
}

impl Variant {
	/// The colors for this look in `theme`.
	fn colors(self, theme: &Theme) -> Colors {
		match self {
			Variant::Ghost => Colors {
				bg: transparent_black(),
				fg: theme.foreground,
				// A softer hover on dark themes, where the hover color stands out more.
				hover_bg: theme.list_hover.opacity(if theme.dark { 0.5 } else { 1.0 }),
				hover_fg: theme.foreground,
				pressed_bg: theme.list_active,
				selected_bg: theme.list_active,
				border: None,
			},
			Variant::Outline => Colors {
				bg: transparent_black(),
				fg: theme.foreground,
				hover_bg: theme.list_hover,
				hover_fg: theme.foreground,
				pressed_bg: theme.list_active,
				selected_bg: theme.list_active,
				border: Some(theme.border),
			},
			Variant::Custom(c) => Colors {
				bg: c.color.opacity(0.2),
				fg: c.foreground,
				hover_bg: c.hover,
				hover_fg: c.hover_foreground.unwrap_or(c.foreground),
				pressed_bg: c.active,
				selected_bg: c.active,
				border: None,
			},
		}
	}
}

/// Caller-chosen colors for [`Button::custom`].
#[derive(Clone, Copy, Debug, Default)]
pub struct ButtonCustomVariant {
	color: Hsla,
	foreground: Hsla,
	hover: Hsla,
	active: Hsla,
	hover_foreground: Option<Hsla>,
}

impl ButtonCustomVariant {
	/// All colors transparent; set the ones you need.
	pub fn new() -> Self {
		Self::default()
	}

	/// Fill color. It is drawn at 20% strength, so pass a full-strength color.
	pub fn color(mut self, color: Hsla) -> Self {
		self.color = color;
		self
	}

	/// Text and icon color.
	pub fn foreground(mut self, color: Hsla) -> Self {
		self.foreground = color;
		self
	}

	/// Fill while hovered.
	pub fn hover(mut self, color: Hsla) -> Self {
		self.hover = color;
		self
	}

	/// Fill while pressed.
	pub fn active(mut self, color: Hsla) -> Self {
		self.active = color;
		self
	}

	/// Text and icon color while hovered (default: unchanged).
	pub fn hover_foreground(mut self, color: Hsla) -> Self {
		self.hover_foreground = Some(color);
		self
	}
}

/// What runs when a button is clicked. Shared (`Rc`) because both a click and the F key
/// call it.
type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// What runs when a screen reader presses a button (see [`Button::on_spoken_press`]).
type SpokenPress = Rc<dyn Fn(&mut Window, &mut App)>;

/// A clickable button with an icon and/or a label.
#[derive(IntoElement)]
pub struct Button {
	/// The element underneath. Keeping it here lets callers attach extra mouse handlers
	/// (`on_mouse_down`, ...) through [`InteractiveElement`].
	base: Stateful<gpui::Div>,
	/// The id given to [`Button::new`]; drop-downs use it to remember their open menu.
	pub(super) id: ElementId,
	icon: Option<IconName>,
	/// An icon after the label, e.g. the arrow on a drop-down.
	trailing_icon: Option<IconName>,
	label: Option<SharedString>,
	tooltip: Option<SharedString>,
	/// The action whose shortcut is shown after the tooltip text, and the key context it is
	/// bound in (see [`Button::tooltip_for_action`]).
	tooltip_action: Option<(Box<dyn Action>, &'static str)>,
	variant: Variant,
	/// Text and icon color in place of the look's own (see [`Button::label_color`]).
	label_color: Option<Hsla>,
	size: Size,
	radius: Pixels,
	/// Drawn pressed-in (see [`Button::selected`]); drop-downs add "my menu is open" to it.
	pub(super) selected: bool,
	disabled: bool,
	/// Whether the button can take keyboard focus (see [`Button::focusable`]).
	focusable: bool,
	/// Whether the button takes keyboard focus as it is drawn (see [`Button::take_focus`]).
	take_focus: bool,
	/// What a screen reader calls the button (see [`Button::spoken_name`]).
	spoken_name: Option<SharedString>,
	/// Whether something around the button speaks for it (see [`Button::spoken_by_parent`]).
	spoken_by_parent: bool,
	/// On or off, for a button that switches something (see [`Button::toggled`]).
	toggled: Option<bool>,
	/// Whether the menu it opens is open; `None` for a button without one.
	pub(super) expanded: Option<bool>,
	/// Whether the keyboard is on it (see [`Button::keyboard_here`]).
	keyboard_here: bool,
	/// What a screen reader's press runs, if not `on_click` (see [`Button::on_spoken_press`]).
	on_spoken_press: Option<SpokenPress>,
	on_click: Option<ClickHandler>,
}

impl Button {
	/// A new button. `id` must be unique among its siblings; GPUI uses it to track hover and
	/// clicks between frames. Ghost-style and medium-sized until told otherwise.
	pub fn new(id: impl Into<ElementId>) -> Self {
		let id = id.into();
		Self {
			base: div().id(id.clone()),
			id,
			icon: None,
			trailing_icon: None,
			label: None,
			tooltip: None,
			tooltip_action: None,
			variant: Variant::Ghost,
			label_color: None,
			size: Size::Medium,
			radius: px(6.),
			selected: false,
			disabled: false,
			focusable: false,
			take_focus: false,
			spoken_name: None,
			spoken_by_parent: false,
			toggled: None,
			expanded: None,
			keyboard_here: false,
			on_spoken_press: None,
			on_click: None,
		}
	}

	/// Show an icon after the label, e.g. a down arrow on a drop-down.
	pub fn trailing_icon(mut self, icon: IconName) -> Self {
		self.trailing_icon = Some(icon);
		self
	}

	/// Show an icon (before the label, if there is one).
	pub fn icon(mut self, icon: IconName) -> Self {
		self.icon = Some(icon);
		self
	}

	/// Show a text label.
	pub fn label(mut self, label: impl Into<SharedString>) -> Self {
		self.label = Some(label.into());
		self
	}

	/// Show `text` when the mouse rests on the button.
	pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
		self.tooltip = Some(text.into());
		self
	}

	/// Show `text` and the keyboard shortcut of `action` when the mouse rests on the button,
	/// e.g. "Toggle library (Ctrl+B)". `context` is the key context the shortcut is bound in.
	/// The shortcut is looked up when the tooltip opens, so it always matches the real key.
	pub fn tooltip_for_action(
		mut self,
		text: impl Into<SharedString>,
		action: &dyn Action,
		context: &'static str,
	) -> Self {
		self.tooltip = Some(text.into());
		self.tooltip_action = Some((action.boxed_clone(), context));
		self
	}

	/// No background until hovered.
	pub fn ghost(mut self) -> Self {
		self.variant = Variant::Ghost;
		self
	}

	/// A thin border and no fill.
	pub fn outline(mut self) -> Self {
		self.variant = Variant::Outline;
		self
	}

	/// Use the caller's colors.
	pub fn custom(mut self, colors: ButtonCustomVariant) -> Self {
		self.variant = Variant::Custom(colors);
		self
	}

	/// Draw the text and icon in `color`, hovered or not, keeping the rest of the look.
	/// `None` leaves the look's own color.
	pub fn label_color(mut self, color: Option<Hsla>) -> Self {
		self.label_color = color;
		self
	}

	/// 24px tall.
	pub fn small(mut self) -> Self {
		self.size = Size::Small;
		self
	}

	/// 20px tall.
	pub fn xsmall(mut self) -> Self {
		self.size = Size::XSmall;
		self
	}

	/// Corner radius; a large value such as `px(999.)` gives a pill shape.
	pub fn rounded(mut self, radius: Pixels) -> Self {
		self.radius = radius;
		self
	}

	/// Draw as pressed-in, e.g. the title of the menu that is open.
	pub fn selected(mut self, selected: bool) -> Self {
		self.selected = selected;
		self
	}

	/// A disabled button is faded, has no hover effect and ignores clicks. Its tooltip still
	/// shows, so it can explain why the button can't be used yet.
	pub fn disabled(mut self, disabled: bool) -> Self {
		self.disabled = disabled;
		self
	}

	/// Run `handler` when the button is clicked.
	pub fn on_click(
		mut self,
		handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
	) -> Self {
		self.on_click = Some(Rc::new(handler));
		self
	}

	/// Let the keyboard reach the button: Tab and W/S stop on it (a ring shows it has focus),
	/// and F, Space or Enter press it. For buttons in popups. A disabled button is skipped.
	pub fn focusable(mut self) -> Self {
		self.focusable = true;
		self
	}

	/// With `take` true, put the keyboard on the button as it is drawn, e.g. to give it back
	/// to the button that opened a popup once the popup closes. Pass `true` for one frame
	/// only, or the button keeps pulling the focus back. Needs [`Button::focusable`].
	pub fn take_focus(mut self, take: bool) -> Self {
		self.take_focus = take;
		self
	}

	/// What a screen reader calls the button. Without this it reads the label or, if there is
	/// none, the tooltip, so only a button with neither (or an unclear one) needs it.
	pub fn spoken_name(mut self, name: impl Into<SharedString>) -> Self {
		self.spoken_name = Some(name.into());
		self
	}

	/// Leave the button out for screen readers, because the row or frame around it already says
	/// what it is and can press it. Otherwise it would be read twice.
	pub fn spoken_by_parent(mut self) -> Self {
		self.spoken_by_parent = true;
		self
	}

	/// Tell a screen reader that the button switches something, and whether that is on.
	pub fn toggled(mut self, on: bool) -> Self {
		self.toggled = Some(on);
		self
	}

	/// Tell a screen reader that the button opens a menu, and whether that is open.
	pub fn expanded(mut self, open: bool) -> Self {
		self.expanded = Some(open);
		self
	}

	/// Tell a screen reader that the keyboard is on this button, for a panel that keeps the
	/// keyboard focus itself and moves its own highlight (the library).
	pub fn keyboard_here(mut self, here: bool) -> Self {
		self.keyboard_here = here;
		self
	}

	/// Run `handler` when a screen reader presses the button. Only for a button that reacts to
	/// the mouse going down instead of having an [`Button::on_click`], which works by itself.
	pub fn on_spoken_press(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
		self.on_spoken_press = Some(Rc::new(handler));
		self
	}

	/// What a screen reader calls the menu this button opens. The label comes last, as on a
	/// drop-down it is often the current choice.
	pub(super) fn menu_name(&self) -> Option<SharedString> {
		let name = self.spoken_name.as_ref().or(self.tooltip.as_ref());
		name.or(self.label.as_ref()).cloned()
	}

	/// Adds what a screen reader needs to `base`: the button's name, state and shortcut, and a
	/// way to press it.
	fn speak(&self, base: Stateful<Div>, window: &Window) -> Stateful<Div> {
		if self.spoken_by_parent {
			return base;
		}
		let (name, extra) = spoken_text(
			self.spoken_name.as_ref(),
			self.label.as_ref(),
			self.tooltip.as_ref(),
		);
		// Looking a shortcut up takes a little work, so only when somebody is listening.
		let shortcut = self
			.tooltip_action
			.as_ref()
			.filter(|_| window.is_a11y_active())
			.and_then(|(action, context)| {
				let context = KeyContext::parse(context).expect("key contexts are valid constants");
				window.highest_precedence_binding_for_action_in_context(action.as_ref(), context)
			})
			.map(|binding| binding_text(&binding));
		let click = self.on_click.clone().map(|handler| -> SpokenPress {
			Rc::new(move |window, cx| handler(&ClickEvent::default(), window, cx))
		});
		let press = self.on_spoken_press.clone().or(click);
		let press = press.filter(|_| !self.disabled);
		base.role(Role::Button)
			.when_some(name, |b, name| b.aria_label(name))
			.when_some(description(extra, self.disabled), |b, text| {
				b.aria_description(text)
			})
			.when_some(shortcut, |b, keys| b.aria_keyshortcuts(keys))
			.when_some(self.toggled, |b, on| b.aria_toggled(toggled(on)))
			.when_some(self.expanded, |b, open| b.aria_expanded(open))
			.when(self.keyboard_here, |b| b.aria_active_descendant())
			.when_some(press, |b, handler| {
				b.on_spoken_press(move |window, cx| handler(window, cx))
			})
	}
}

/// What a screen reader says for a button: its name, and anything the tooltip adds to that.
fn spoken_text(
	spoken_name: Option<&SharedString>,
	label: Option<&SharedString>,
	tooltip: Option<&SharedString>,
) -> (Option<SharedString>, Option<SharedString>) {
	match spoken_name.or(label) {
		Some(name) => (Some(name.clone()), tooltip.cloned()),
		None => (tooltip.cloned(), None),
	}
}

/// Gives the button GPUI's mouse-event methods (`on_mouse_down`, `on_hover`, ...), by
/// handing GPUI the element underneath.
impl InteractiveElement for Button {
	fn interactivity(&mut self) -> &mut Interactivity {
		self.base.interactivity()
	}
}

impl RenderOnce for Button {
	fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let base = std::mem::replace(&mut self.base, div().id(self.id.clone()));
		let base = self.speak(base, window);
		let mut colors = self.variant.colors(cx.theme());
		if let Some(color) = self.label_color {
			colors.fg = color;
			colors.hover_fg = color;
		}
		let ring = cx.theme().primary;
		let size = self.size;
		let icon_only = self.label.is_none();
		let interactive = !self.disabled;
		// The keyboard focus, kept between redraws under the button's id.
		let focus = (self.focusable && interactive).then(|| {
			window
				.use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| {
					cx.focus_handle().tab_stop(true)
				})
				.read(cx)
				.clone()
		});
		if self.take_focus
			&& let Some(handle) = &focus
		{
			window.focus(handle, cx);
		}
		let focused = focus.as_ref().is_some_and(|f| f.is_focused(window));
		let press = self.on_click.clone().filter(|_| interactive);
		let tooltip_action = self.tooltip_action;

		base.flex()
			.flex_shrink_0()
			.items_center()
			.justify_center()
			.gap_1()
			.h(size.height())
			.map(|b| {
				if icon_only {
					b.w(size.height())
				} else {
					b.px(size.padding_x())
				}
			})
			.when(!cx.theme().style.square_corners, |b| b.rounded(self.radius))
			.line_height(relative(1.25))
			.whitespace_nowrap()
			.map(|b| match size {
				Size::XSmall => b.text_xs(),
				Size::Small | Size::Medium => b.text_sm(),
			})
			.text_color(colors.fg)
			// A focusable button always has a border (see-through unless it has one anyway), so
			// coloring it to show keyboard focus doesn't change the button's size.
			.map(|b| match (focused, colors.border) {
				(true, _) => b.border_1().border_color(ring),
				(false, Some(border)) => b.border_1().border_color(border),
				(false, None) if focus.is_some() => b.border_1().border_color(transparent_black()),
				(false, None) => b,
			})
			.when(self.disabled, |b| b.opacity(0.5))
			.map(|b| {
				if self.selected {
					b.bg(colors.selected_bg)
				} else if self.disabled {
					b.bg(colors.bg)
				} else {
					b.bg(colors.bg)
						.hover(|s| s.bg(colors.hover_bg).text_color(colors.hover_fg))
						.active(|s| s.bg(colors.pressed_bg))
				}
			})
			.when_some(focus, |b, handle| {
				b.key_context(BUTTON_CONTEXT).track_focus(&handle)
			})
			.when_some(press, |b, handler| {
				b.on_action(move |_: &Press, window, cx| {
					handler(&ClickEvent::default(), window, cx)
				})
			})
			.when_some(self.on_click.filter(|_| interactive), |b, handler| {
				b.on_click(move |event, window, cx| handler(event, window, cx))
			})
			.when_some(self.tooltip, |b, text| {
				b.tooltip(move |window, cx| {
					let tooltip = match &tooltip_action {
						Some((action, context)) => {
							Tooltip::for_action(text.clone(), action.as_ref(), context)
						}
						None => Tooltip::text(text.clone()),
					};
					tooltip.build(window, cx)
				})
			})
			.when_some(self.icon, |b, icon| {
				b.child(Icon::new(icon).size(size.icon()))
			})
			.when_some(self.label, |b, label| {
				if self.trailing_icon.is_some() {
					// A drop-down shows whatever was picked, which can be long: cut it off
					// at the arrow rather than let it spill out of a narrow button.
					b.child(div().min_w_0().truncate().child(label))
				} else {
					b.child(label)
				}
			})
			.when_some(self.trailing_icon, |b, icon| {
				b.child(Icon::new(icon).size(size.icon()))
			})
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use gpui::hsla;

	#[test]
	fn custom_fill_is_a_fifth_strength() {
		let red = hsla(0., 1., 0.5, 1.);
		let colors = Variant::Custom(ButtonCustomVariant::new().color(red)).colors(&test_theme());
		assert_eq!(colors.bg, red.opacity(0.2));
	}

	#[test]
	fn custom_hover_text_defaults_to_normal_text() {
		let white = hsla(0., 0., 1., 1.);
		let grey = hsla(0., 0., 0.5, 1.);
		let plain = ButtonCustomVariant::new().foreground(white);
		assert_eq!(Variant::Custom(plain).colors(&test_theme()).hover_fg, white);
		let with_hover = plain.hover_foreground(grey);
		assert_eq!(
			Variant::Custom(with_hover).colors(&test_theme()).hover_fg,
			grey
		);
	}

	#[test]
	fn a_button_is_called_by_its_label_or_else_its_tooltip() {
		let (label, tooltip) = (SharedString::from("Reset"), SharedString::from("Back to 0"));
		assert_eq!(
			spoken_text(None, Some(&label), Some(&tooltip)),
			(Some(label.clone()), Some(tooltip.clone()))
		);
		assert_eq!(
			spoken_text(None, None, Some(&tooltip)),
			(Some(tooltip.clone()), None)
		);
		let name = SharedString::from("Pause");
		assert_eq!(
			spoken_text(Some(&name), None, Some(&tooltip)),
			(Some(name.clone()), Some(tooltip))
		);
	}

	#[test]
	fn only_outline_has_a_border() {
		let theme = test_theme();
		assert!(Variant::Outline.colors(&theme).border.is_some());
		assert!(Variant::Ghost.colors(&theme).border.is_none());
	}

	#[test]
	fn icon_sizes_grow_with_the_button() {
		assert!(Size::XSmall.icon().0 < Size::Small.icon().0);
		assert!(Size::Small.icon().0 < Size::Medium.icon().0);
		assert!(Size::XSmall.icon().0 < Size::XSmall.height().0);
	}

	fn test_theme() -> Theme {
		Theme::from_colors(true, |_| None)
	}
}
