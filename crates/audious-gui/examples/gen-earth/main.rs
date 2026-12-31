//! Makes the Earth visualizer's maps from public data: NASA's, NOAA's, ESA's and Natural Earth's.
//!
//! ```bash
//! cargo run -p audious-gui --example gen-earth -- MAP [FILE...]
//! cargo fmt
//! ```
//!
//! `MAP` says what to make: `land`, `ice`, `lights`, `moon` or `stars`. The top of the file of
//! that name, next to this one, says where its data comes from. The data is downloaded with
//! `curl`, or read from the `FILE`s if there are any (each map lists its own). `cargo fmt` then
//! lays the numbers out in the usual style. After `land`, make `ice` too: it needs the outlines
//! of the ice sheets.
//!
//! This is a tool for developers, not part of the player, which only has the files it writes.

mod dry_land;
mod ice;
mod land;
mod lights;
mod moon;
mod picture;
mod shallow_sea;
mod source;
mod stars;
mod tracing;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: gen-earth land|ice|lights|moon|stars [FILE...]";

fn main() -> ExitCode {
	let mut args = std::env::args().skip(1);
	let map = args.next().unwrap_or_default();
	let files: Vec<PathBuf> = args.map(PathBuf::from).collect();
	let made = match map.as_str() {
		"land" => land::make(&files),
		"ice" => ice::make(&files),
		"lights" => lights::make(&files),
		"moon" => moon::make(&files),
		"stars" => stars::make(&files),
		_ => Err(USAGE.to_string()),
	};
	match made {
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

/// The full path of a file in `crates/audious-gui`.
fn crate_file(name: &str) -> PathBuf {
	Path::new(env!("CARGO_MANIFEST_DIR")).join(name)
}

/// Write one of the player's source files.
fn write_source(name: &str, text: &str) -> Result<(), String> {
	let path = crate_file(name);
	std::fs::write(&path, text).map_err(|e| format!("can't write {}: {e}", path.display()))
}

/// Degrees as whole hundredths, the unit of the files. Exactly half goes to the even number.
fn hundredths(value: f64) -> i32 {
	(value * 100.0).round_ties_even() as i32
}
