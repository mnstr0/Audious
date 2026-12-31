//! Small helpers for what screen readers are told.
//!
//! GPUI passes an element on to the system's screen reader (Orca, VoiceOver, Narrator) once it
//! has an id and a `role`. Our widgets add their names and states themselves; this file holds
//! what several of them share.

use accesskit::{Live, Node, TextPosition, TextSelection};
use gpui::{
	A11ySubtreeBuilder, AccessibleAction, App, Div, InteractiveElement, IntoElement, Role,
	SharedString, Stateful, StatefulInteractiveElement, Styled, Toggled, Window, div, px,
};

use super::menu::close_open_menu;
use super::text_edit::TextEdit;

/// Adds [`OnSpokenPress::on_spoken_press`] to elements. (A trait can give a type from another
/// crate, here GPUI's `Stateful<Div>`, a method of our own.)
pub trait OnSpokenPress {
	/// Run `handler` when a screen reader presses the element. An open menu closes first, as it
	/// does for a mouse click outside it; a screen reader's press is no click, so the menu
	/// wouldn't notice it by itself.
	fn on_spoken_press(self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self;
}

impl OnSpokenPress for Stateful<Div> {
	fn on_spoken_press(self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
		self.on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
			close_open_menu(window, cx);
			handler(window, cx)
		})
	}
}

/// Adds [`SpokenLine::spoken_line`] to elements.
pub trait SpokenLine {
	/// Let screen readers read the element as one line of text. For text drawn in pieces or
	/// with its label beside it; `gpui::text!` is enough for plain text.
	fn spoken_line(self, text: impl Into<SharedString>) -> Self;
}

impl SpokenLine for Stateful<Div> {
	fn spoken_line(self, text: impl Into<SharedString>) -> Self {
		// A label's text is its value; the systems' screen readers get it as the name.
		self.role(Role::Label).aria_value(text)
	}
}

/// Something invisible that makes a running screen reader say `text` whenever it changes,
/// once it has finished what it is saying.
pub fn announcement(id: &'static str, text: impl Into<SharedString>) -> impl IntoElement {
	div()
		.id(id)
		.role(Role::Status)
		.aria_label(text)
		.a11y_synthetic_children(|builder| builder.parent_node().set_live(Live::Polite))
		.absolute()
		.top_0()
		.left_0()
		.size(px(1.))
}

/// Tells screen readers the text, cursor and selection of a text box, so they can say what is
/// typed and deleted and what the cursor moves over. On Linux `aria_value` alone isn't passed on.
pub fn speak_typed_text(edit: &TextEdit, builder: &mut A11ySubtreeBuilder) {
	let id = builder.synthetic_node_id("typed-text");
	let mut run = Node::new(Role::TextRun);
	run.set_value(edit.text());
	run.set_character_lengths(character_lengths(edit.text()));
	run.set_word_starts(edit.word_starts());
	// Added even when the box is empty: the first letter typed is a change to this text.
	builder.push_child(id, run);
	let position = |character_index| TextPosition {
		node: id,
		character_index,
	};
	let (anchor, cursor) = edit.selection_in_characters();
	builder.parent_node().set_text_selection(TextSelection {
		anchor: position(anchor),
		focus: position(cursor),
	});
}

/// How many bytes each character of `text` takes up.
fn character_lengths(text: &str) -> Vec<u8> {
	text.chars().map(|c| c.len_utf8() as u8).collect()
}

/// Something on or off, the way screen readers are told it.
pub fn toggled(on: bool) -> Toggled {
	if on { Toggled::True } else { Toggled::False }
}

/// The extra text read after a control's name. GPUI has no way yet to say that a control is
/// greyed out, so the text says it.
pub fn description(text: Option<SharedString>, disabled: bool) -> Option<SharedString> {
	match (text, disabled) {
		(text, false) => text,
		(None, true) => Some("Unavailable".into()),
		(Some(text), true) => Some(format!("Unavailable. {text}").into()),
	}
}

/// Whether a row that opens and closes is open, in words, for the systems where the screen
/// reader isn't told that by `aria_expanded`. On Linux, AccessKit (the library GPUI hands
/// everything to) leaves it out.
pub fn open_state(open: bool) -> Option<&'static str> {
	open_state_in(open, cfg!(target_os = "linux"))
}

/// [`open_state`] with the platform passed in, so both can be tested anywhere.
fn open_state_in(open: bool, linux: bool) -> Option<&'static str> {
	linux.then_some(if open { "Open" } else { "Closed" })
}

/// The name of a control whose value is in words ("Preset", "Jazz"). On Linux AccessKit only
/// passes on values that are numbers, so there the value goes into the name: "Preset: Jazz".
/// Set `aria_value` as well, for the other systems.
pub fn name_with_value(name: &str, value: &str) -> SharedString {
	name_with_value_in(name, value, cfg!(target_os = "linux"))
}

/// [`name_with_value`] with the platform passed in, so both can be tested anywhere.
fn name_with_value_in(name: &str, value: &str, linux: bool) -> SharedString {
	if linux {
		format!("{name}: {value}").into()
	} else {
		name.to_string().into()
	}
}

/// Joins what a row shows into one line to read out, leaving out the empty parts.
pub fn joined(parts: &[&str]) -> String {
	let filled: Vec<&str> = parts
		.iter()
		.copied()
		.filter(|part| !part.is_empty())
		.collect();
	filled.join(", ")
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_greyed_out_control_says_so() {
		assert_eq!(description(None, false), None);
		assert_eq!(description(None, true), Some("Unavailable".into()));
		assert_eq!(
			description(Some("Needs a restart.".into()), true),
			Some("Unavailable. Needs a restart.".into())
		);
	}

	#[test]
	fn only_linux_needs_open_and_closed_in_words() {
		assert_eq!(open_state_in(true, true), Some("Open"));
		assert_eq!(open_state_in(false, true), Some("Closed"));
		assert_eq!(open_state_in(true, false), None);
	}

	#[test]
	fn only_linux_has_the_value_in_the_name() {
		assert_eq!(name_with_value_in("Preset", "Jazz", true), "Preset: Jazz");
		assert_eq!(name_with_value_in("Preset", "Jazz", false), "Preset");
	}

	#[test]
	fn accented_letters_and_emoji_count_as_one_character() {
		assert_eq!(character_lengths("aé🎵"), [1, 2, 4]);
	}

	#[test]
	fn joining_skips_what_is_missing() {
		assert_eq!(joined(&["Song", "", "3:45"]), "Song, 3:45");
		assert_eq!(joined(&["", ""]), "");
	}
}
