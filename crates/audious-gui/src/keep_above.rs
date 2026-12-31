//! Keeping the miniplayer above other windows on KDE Plasma.
//!
//! On Wayland a program can't put its own window in front of the others. KWin, Plasma's window
//! manager, can: a script run by it (see `kwin.rs`) may switch a window's "Keep Above Others"
//! property, the same one as in the title bar's right-click menu.
//! On other desktops there is no KWin to ask, and the miniplayer stays an ordinary window.

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::App;

use crate::kwin;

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
	kwin::run("keep-above", &script(std::process::id(), on)).await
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
