//! One Audious at a time on Linux.
//!
//! Opening a song from a file manager starts the program again. That second copy finds the first
//! one over D-Bus (the message system Linux desktop programs talk through), hands it the files
//! and quits. Two copies would play over each other and overwrite each other's playlists.
//!
//! Copies with different settings folders don't count as the same Audious, so a test run with
//! its own folders can go next to the normal player.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use audious_library::paths;
use futures::channel::mpsc::UnboundedSender;
use gpui::App;
use zbus::Connection;
use zbus::connection::Builder;

use crate::kwin;

const OBJECT_PATH: &str = "/io/github/mnstr0/audious";
const INTERFACE: &str = "io.github.mnstr0.audious";
/// How long the running Audious gets to answer before this copy starts normally instead.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);
/// D-Bus allows names of 255 characters; this much of the folder leaves room for the rest.
const LONGEST_FOLDER: usize = 150;

/// What came of [`claim`].
pub enum Claim {
	/// This is the only Audious. Others find it for as long as the connection is kept. `None` if
	/// that can't be arranged, for example without a session bus.
	Only(Option<Connection>),
	/// Another Audious is running and has taken over the files.
	HandedOver,
}

/// The part of the running Audious that other copies talk to.
struct Receiver {
	files: UnboundedSender<Vec<PathBuf>>,
}

#[zbus::interface(name = "io.github.mnstr0.audious")]
impl Receiver {
	/// Play these files and show the window; with no files, only show the window. Paths are sent
	/// as bytes because Linux file names don't have to be valid text.
	fn open(&self, files: Vec<Vec<u8>>) {
		let files = files.into_iter().map(path_from_bytes).collect();
		// Fails only while the program is quitting.
		let _ = self.files.unbounded_send(files);
	}
}

fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
	OsString::from_vec(bytes).into()
}

/// Become the one Audious, or hand `files` to the one already running. Files that later copies
/// hand over are sent to `incoming`.
pub fn claim(files: &[PathBuf], incoming: UnboundedSender<Vec<PathBuf>>) -> Claim {
	let name = bus_name(&paths::config_dir());
	// Nothing else is running yet, so it is fine to block until the bus has answered.
	futures::executor::block_on(async {
		match own(&name, incoming).await {
			Ok(connection) => Claim::Only(Some(connection)),
			Err(zbus::Error::NameTaken) => match hand_over(&name, files).await {
				Ok(()) => Claim::HandedOver,
				Err(e) => {
					log::warn!("the running Audious doesn't answer, starting another: {e}");
					Claim::Only(None)
				}
			},
			Err(e) => {
				log::warn!("cannot check for a running Audious: {e}");
				Claim::Only(None)
			}
		}
	})
}

/// Take `name` on the session bus. The bus gives it to one program only, so of two copies
/// started at the same moment exactly one gets it.
///
/// Unless told otherwise, `zbus` takes a name away from whoever has it, and lets others do so.
async fn own(name: &str, files: UnboundedSender<Vec<PathBuf>>) -> zbus::Result<Connection> {
	Builder::session()
		.serve_at(OBJECT_PATH, Receiver { files })
		.name(name)
		.replace_existing_names(false)
		.allow_name_replacements(false)
		.build()
		.await
}

/// Give `files` to the Audious that owns `name`.
async fn hand_over(name: &str, files: &[PathBuf]) -> zbus::Result<()> {
	let files: Vec<&[u8]> = files.iter().map(|f| f.as_os_str().as_bytes()).collect();
	let connection = Builder::session()
		.method_timeout(ANSWER_TIMEOUT)
		.build()
		.await?;
	connection
		.call_method(Some(name), OBJECT_PATH, Some(INTERFACE), "Open", &(files,))
		.await?;
	Ok(())
}

/// The bus name for the Audious that keeps its settings in `config_dir`. Names may only hold
/// plain letters, digits and `_`, so everything else becomes `_`.
fn bus_name(config_dir: &Path) -> String {
	let folder: Vec<char> = config_dir
		.to_string_lossy()
		.chars()
		.map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
		.collect();
	// The end of a long path says more than its start.
	let end = &folder[folder.len().saturating_sub(LONGEST_FOLDER)..];
	format!("{INTERFACE}.at_{}", end.iter().collect::<String>())
}

/// Bring the window in front of the others. Wayland only allows that for a program the user has
/// just used, so on KDE Plasma this asks KWin. Other desktops may only mark the window as
/// wanting attention.
pub fn bring_forward(cx: &mut App) {
	cx.spawn(async |cx| {
		let Err(e) = kwin::run("bring-forward", &script(std::process::id())).await else {
			return;
		};
		log::info!("cannot ask KWin to bring the window forward: {e:#}");
		cx.update(|cx| {
			if let Some(window) = cx.windows().first() {
				let _ = window.update(cx, |_, window, _| window.activate_window());
			}
		});
	})
	.detach();
}

/// The KWin script that shows and focuses the window of process `pid`.
fn script(pid: u32) -> String {
	format!(
		"for (const w of workspace.windowList()) {{\n\
		\tif (w.pid === {pid} && w.normalWindow) {{\n\
		\t\tw.minimized = false;\n\
		\t\tworkspace.activeWindow = w;\n\
		\t}}\n\
		}}\n"
	)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn each_settings_folder_has_its_own_valid_name() {
		let normal = bus_name(Path::new("/home/me/.config/audious"));
		assert_eq!(
			normal,
			"io.github.mnstr0.audious.at__home_me__config_audious"
		);
		assert_ne!(normal, bus_name(Path::new("/tmp/test/config/audious")));
		let long = bus_name(Path::new(&format!("/{}/é/audious", "x".repeat(400))));
		assert!(long.len() <= 255 && long.is_ascii());
		assert!(long.ends_with("___audious"));
	}

	#[test]
	fn a_file_name_that_is_not_text_survives_the_trip() {
		let odd = b"/music/caf\xe9.flac".to_vec();
		let path = path_from_bytes(odd.clone());
		assert_eq!(path.as_os_str().as_bytes(), odd);
	}

	#[test]
	fn the_script_shows_only_our_own_window() {
		assert!(script(42).contains("w.pid === 42 &&"));
		assert!(script(42).contains("workspace.activeWindow = w;"));
	}
}
