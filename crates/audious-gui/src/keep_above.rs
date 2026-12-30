//! Keeping the miniplayer above other windows on KDE Plasma.
//!
//! On Wayland a program can't put its own window in front of the others. KWin, Plasma's window
//! manager, can: it runs small scripts handed to it over D-Bus, and a script may switch a
//! window's "Keep Above Others" property, the same one as in the title bar's right-click menu.
//! On other desktops there is no KWin to ask, and the miniplayer stays an ordinary window.

use std::path::Path;

use anyhow::{Context, ensure};
use audious_library::paths;
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::App;
use zbus::Connection;
use zbus::connection::Builder;

/// KWin's name on the session bus.
const DESTINATION: &str = "org.kde.KWin";
/// Where KWin loads and unloads scripts.
const SCRIPTING_PATH: &str = "/Scripting";
const SCRIPTING_INTERFACE: &str = "org.kde.kwin.Scripting";
/// One loaded script.
const SCRIPT_INTERFACE: &str = "org.kde.kwin.Script";

/// Switches "Keep Above Others" for Audious's window.
pub struct KeepAbove {
	/// What was last asked for.
	on: bool,
	requests: UnboundedSender<bool>,
}

impl KeepAbove {
	/// Start waiting for requests. They are carried out in the background one after another, so
	/// quickly opening and closing the miniplayer can't end with the wrong one winning.
	pub fn start(cx: &App) -> Self {
		let (requests, mut incoming) = unbounded::<bool>();
		cx.background_executor()
			.spawn(async move {
				while let Some(on) = incoming.next().await {
					match ask_kwin(on).await {
						Ok(()) => log::info!("asked KWin to set keep above others to {on}"),
						Err(e) => log::info!("cannot set keep above others to {on}: {e:#}"),
					}
				}
			})
			.detach();
		Self {
			on: false,
			requests,
		}
	}

	/// Keep the window above others, or stop doing so. Asking for what is already so does
	/// nothing, so a normal window the user keeps above others themselves is left alone.
	pub fn set(&mut self, on: bool) {
		if self.on == on {
			return;
		}
		self.on = on;
		// Fails only while the program is quitting.
		let _ = self.requests.unbounded_send(on);
	}
}

/// Have KWin run the script for `on`.
async fn ask_kwin(on: bool) -> anyhow::Result<()> {
	let connection = Builder::session().build().await?;
	let pid = std::process::id();
	let name = format!("audious-keep-above-{pid}");
	// KWin only takes a script as a file.
	let file = paths::cache_dir().join(format!("{name}.js"));
	paths::write_atomic(&file, script(pid, on).as_bytes())?;
	let result = run_script(&connection, &file, &name).await;
	if let Err(e) = std::fs::remove_file(&file) {
		log::warn!("cannot remove {}: {e}", file.display());
	}
	result
}

/// Load the script in `file` into KWin as `name`, run it and unload it again.
async fn run_script(connection: &Connection, file: &Path, name: &str) -> anyhow::Result<()> {
	let file = file.to_str().context("the script's path isn't UTF-8")?;
	let scripting = Some(SCRIPTING_INTERFACE);
	let reply = connection
		.call_method(
			Some(DESTINATION),
			SCRIPTING_PATH,
			scripting,
			"loadScript",
			&(file, name),
		)
		.await?;
	let id: i32 = reply.body().deserialize()?;
	ensure!(id >= 0, "KWin didn't load the script");
	// KWin answers `run` once the script has finished, so it can be unloaded right after.
	let ran = connection
		.call_method(
			Some(DESTINATION),
			format!("{SCRIPTING_PATH}/Script{id}"),
			Some(SCRIPT_INTERFACE),
			"run",
			&(),
		)
		.await;
	connection
		.call_method(
			Some(DESTINATION),
			SCRIPTING_PATH,
			scripting,
			"unloadScript",
			&(name,),
		)
		.await?;
	ran?;
	Ok(())
}

/// The KWin script that switches the property for the window of process `pid` only, so another
/// running Audious isn't touched.
fn script(pid: u32, on: bool) -> String {
	format!(
		"for (const w of workspace.windowList()) {{\n\
		\tif (w.pid === {pid} && w.normalWindow) w.keepAbove = {on};\n\
		}}\n"
	)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_script_switches_only_our_own_window() {
		let on = script(42, true);
		assert!(on.contains("w.pid === 42 &&"));
		assert!(on.contains("w.keepAbove = true;"));
		assert!(script(42, false).contains("w.keepAbove = false;"));
	}

	#[test]
	fn only_changes_are_sent() {
		let (requests, mut incoming) = unbounded();
		let mut keep_above = KeepAbove {
			on: false,
			requests,
		};
		for on in [false, true, true, false, false] {
			keep_above.set(on);
		}
		drop(keep_above);
		let sent: Vec<bool> = futures::executor::block_on(async {
			let mut sent = Vec::new();
			while let Some(on) = incoming.next().await {
				sent.push(on);
			}
			sent
		});
		assert_eq!(sent, [true, false]);
	}
}
