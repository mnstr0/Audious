//! Convert a Zed theme file into an Audious theme file.
//!
//! Audious doesn't read Zed themes. This tool is for refreshing the built-in themes in
//! `crates/audious-gui/assets/themes/` from their upstream projects (see the README there), or
//! for turning any Zed theme into one you can put in Audious's own themes folder.
//!
//! ```bash
//! cargo run -p audious-library --example convert-zed-theme -- IN.json OUT.json \
//!     [--source URL] [--licence TEXT]
//! ```
//!
//! Only the colors Audious uses are kept. The format is described in
//! `crates/audious-gui/assets/themes/README.md`.

use std::process::ExitCode;

use serde::{Serialize, Serializer};
use serde_json::Value;

const USAGE: &str = "usage: convert-zed-theme IN.json OUT.json [--source URL] [--licence TEXT]";

/// Each Audious color and the Zed keys it comes from, first match wins. Colors Audious works
/// out from others (such as `secondary` or `table_head`) are left out, so a converted theme
/// looks exactly as the Zed theme did when Audious still read Zed files.
const COLORS: &[(&str, &[&str])] = &[
	("foreground", &["text"]),
	("muted_foreground", &["text.muted"]),
	("primary", &["text.accent"]),
	("window_background", &["background"]),
	("background", &["editor.background"]),
	("sidebar", &["panel.background", "surface.background"]),
	("muted", &["element.background"]),
	("border", &["border"]),
	("list_hover", &["ghost_element.hover", "element.hover"]),
	(
		"list_active",
		&["ghost_element.selected", "element.selected"],
	),
	("tab_bar", &["tab_bar.background"]),
	("title_bar", &["title_bar.background"]),
	("status_bar", &["status_bar.background"]),
	(
		"popover",
		&["elevated_surface.background", "surface.background"],
	),
	("drop_target", &["drop_target.background"]),
	("success", &["success"]),
	("warning", &["warning"]),
	("danger", &["error"]),
];

/// What was asked for on the command line.
#[derive(Debug, Default, PartialEq)]
struct Options {
	input: String,
	output: String,
	source: Option<String>,
	licence: Option<String>,
}

/// An Audious theme file. The fields are written in this order.
#[derive(Serialize)]
struct ThemeFile {
	#[serde(skip_serializing_if = "Option::is_none")]
	source: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	licence: Option<String>,
	converted_from: &'static str,
	themes: Vec<Theme>,
}

/// One theme in an Audious theme file.
#[derive(Serialize)]
struct Theme {
	name: String,
	appearance: &'static str,
	blur: bool,
	/// Each color's name and value. A list, so the file keeps the order of `COLORS`.
	#[serde(serialize_with = "as_json_object")]
	colors: Vec<(&'static str, String)>,
}

/// Write a list of names and values as a JSON object: `{"name": "value", ...}`.
fn as_json_object<S: Serializer>(
	colors: &[(&'static str, String)],
	serializer: S,
) -> Result<S::Ok, S::Error> {
	serializer.collect_map(colors.iter().map(|(name, value)| (name, value)))
}

fn main() -> ExitCode {
	let args: Vec<String> = std::env::args().skip(1).collect();
	if args.iter().any(|arg| arg == "-h" || arg == "--help") {
		println!("{USAGE}");
		return ExitCode::SUCCESS;
	}
	match parse_options(args).and_then(convert_file) {
		Ok(summary) => {
			println!("{summary}");
			ExitCode::SUCCESS
		}
		Err(message) => {
			eprintln!("{message}");
			ExitCode::FAILURE
		}
	}
}

/// Read the command line: two file names, and the options anywhere around them.
fn parse_options(args: Vec<String>) -> Result<Options, String> {
	let mut options = Options::default();
	let mut files = Vec::new();
	let mut args = args.into_iter();
	while let Some(arg) = args.next() {
		match arg.as_str() {
			"--source" => options.source = Some(value_after("--source", args.next())?),
			"--licence" => options.licence = Some(value_after("--licence", args.next())?),
			other if other.starts_with('-') => {
				return Err(format!("unknown option {other}\n{USAGE}"));
			}
			_ => files.push(arg),
		}
	}
	let [input, output] = <[String; 2]>::try_from(files).map_err(|_| USAGE.to_string())?;
	options.input = input;
	options.output = output;
	Ok(options)
}

/// The value that follows an option, or an error if the command line ended there.
fn value_after(option: &str, value: Option<String>) -> Result<String, String> {
	value.ok_or_else(|| format!("{option} needs a value\n{USAGE}"))
}

/// Convert the input file and write the output file. Returns a line saying what was written.
fn convert_file(options: Options) -> Result<String, String> {
	let input = &options.input;
	let text = std::fs::read_to_string(input).map_err(|e| format!("can't read {input}: {e}"))?;
	let zed: Value =
		serde_json::from_str(&text).map_err(|e| format!("{input} isn't valid JSON: {e}"))?;
	let themes = convert_themes(&zed)?;
	if themes.is_empty() {
		return Err(format!("no themes found in {input}"));
	}
	let names: Vec<&str> = themes.iter().map(|theme| theme.name.as_str()).collect();
	let summary = format!("{}: {}", options.output, names.join(", "));

	let json = to_json(&ThemeFile {
		source: options.source,
		licence: options.licence,
		converted_from: "a Zed theme, by the convert-zed-theme example of audious-library",
		themes,
	})?;
	std::fs::write(&options.output, json)
		.map_err(|e| format!("can't write {}: {e}", options.output))?;
	Ok(summary)
}

/// The theme file as text, indented with tabs.
fn to_json(file: &ThemeFile) -> Result<Vec<u8>, String> {
	let mut json = Vec::new();
	let tabs = serde_json::ser::PrettyFormatter::with_indent(b"\t");
	file.serialize(&mut serde_json::Serializer::with_formatter(&mut json, tabs))
		.map_err(|e| format!("can't write the theme as JSON: {e}"))?;
	json.push(b'\n');
	Ok(json)
}

/// Every theme in a Zed theme file, which may hold several.
fn convert_themes(zed: &Value) -> Result<Vec<Theme>, String> {
	match zed["themes"].as_array() {
		Some(themes) => themes.iter().map(convert_theme).collect(),
		None => Ok(Vec::new()),
	}
}

/// One Zed theme (an entry of its "themes" list) as an Audious theme.
fn convert_theme(zed: &Value) -> Result<Theme, String> {
	let name = zed["name"].as_str().ok_or("a theme has no name")?;
	// Looking up a key that isn't there gives JSON's `null`, never a crash.
	let style = &zed["style"];
	let mut colors = Vec::new();
	for &(ours, zed_keys) in COLORS {
		let color = zed_keys
			.iter()
			.find_map(|&key| clean_color(style[key].as_str()?, &format!("{name}: {key}")));
		if let Some(color) = color {
			colors.push((ours, color));
		}
	}
	Ok(Theme {
		name: name.to_string(),
		appearance: if zed["appearance"] == "light" {
			"light"
		} else {
			"dark"
		},
		blur: style["background.appearance"] == "blurred",
		colors,
	})
}

/// `value` as `#rgb`, `#rrggbb` or `#rrggbbaa`, or `None` if it isn't a color.
///
/// A value that only lacks its `#` (a typo seen in upstream themes) is repaired, with a note.
fn clean_color(value: &str, place: &str) -> Option<String> {
	let digits = value.strip_prefix('#').unwrap_or(value);
	let is_color =
		matches!(digits.len(), 3 | 6 | 8) && digits.chars().all(|c| c.is_ascii_hexdigit());
	if !is_color {
		eprintln!("  note: {place}: '{value}' isn't a color, left out");
		return None;
	}
	if !value.starts_with('#') {
		eprintln!("  note: {place}: '{value}' has no '#', using '#{value}'");
	}
	Some(format!("#{digits}"))
}

#[cfg(test)]
mod tests {
	use super::*;
	use serde_json::json;

	fn options(args: &[&str]) -> Result<Options, String> {
		parse_options(args.iter().map(|arg| arg.to_string()).collect())
	}

	#[test]
	fn colors_are_checked_and_repaired() {
		assert_eq!(clean_color("#abc", "test").as_deref(), Some("#abc"));
		assert_eq!(
			clean_color("#74ADE8ff", "test").as_deref(),
			Some("#74ADE8ff")
		);
		assert_eq!(clean_color("0f4b6e", "test").as_deref(), Some("#0f4b6e"));
		for wrong in ["", "#", "#abcd", "#ggg", "##abc", "red", "é1"] {
			assert_eq!(clean_color(wrong, "test"), None, "{wrong}");
		}
	}

	#[test]
	fn the_first_usable_color_wins() {
		let theme = convert_theme(&json!({
			"name": "Test",
			"style": {
				"panel.background": "not a color",
				"surface.background": "#222222",
				"ghost_element.hover": "#333333",
				"element.hover": "#444444",
				"text": null,
			},
		}))
		.expect("the theme has a name");
		let colors: Vec<(&str, &str)> = theme
			.colors
			.iter()
			.map(|(name, value)| (*name, value.as_str()))
			.collect();
		assert_eq!(
			colors,
			[
				("sidebar", "#222222"),
				("list_hover", "#333333"),
				("popover", "#222222"),
			]
		);
		assert_eq!((theme.appearance, theme.blur), ("dark", false));
	}

	#[test]
	fn the_file_keeps_its_order_and_layout() {
		let zed = json!({"themes": [{
			"name": "Frappé",
			"appearance": "light",
			"style": {
				"background.appearance": "blurred",
				"border": "#111111",
				"text": "#222222",
			},
		}]});
		let file = ThemeFile {
			source: None,
			licence: Some("MIT".to_string()),
			converted_from: "a test",
			themes: convert_themes(&zed).expect("the theme has a name"),
		};
		let json = String::from_utf8(to_json(&file).expect("it can be written")).expect("UTF-8");
		let expected = r##"{
	"licence": "MIT",
	"converted_from": "a test",
	"themes": [
		{
			"name": "Frappé",
			"appearance": "light",
			"blur": true,
			"colors": {
				"foreground": "#222222",
				"border": "#111111"
			}
		}
	]
}
"##;
		assert_eq!(json, expected);
	}

	#[test]
	fn a_theme_without_a_name_is_an_error() {
		assert!(convert_themes(&json!({"themes": [{"style": {}}]})).is_err());
		assert!(convert_themes(&json!({})).is_ok_and(|themes| themes.is_empty()));
	}

	#[test]
	fn the_command_line_is_read() {
		let read = options(&["in", "--source", "url", "out", "--licence", "MIT"]);
		let expected = Options {
			input: "in".to_string(),
			output: "out".to_string(),
			source: Some("url".to_string()),
			licence: Some("MIT".to_string()),
		};
		assert_eq!(read, Ok(expected));
		for wrong in [
			&["in"][..],
			&["in", "out", "more"],
			&["in", "out", "--source"],
			&["in", "out", "--sauce", "url"],
		] {
			assert!(options(wrong).is_err(), "{wrong:?}");
		}
	}
}
