//! Keeping the computer awake while music plays, and the screen on while the full-screen
//! visualizer plays along.
//!
//! Each is a request to the system that lasts until it is taken back. It is held by a [`Task`]
//! (background work that never finishes by itself): dropping the task drops the request with it,
//! so nothing is left behind however playback ends. The system also forgets the requests of a
//! program that has quit or crashed.

use gpui::{ActivityGuard, App, Task};

/// Shown by the system as the reason, e.g. in Plasma's power management popup.
const SLEEP_REASON: &str = "Playing music";
#[cfg(target_os = "linux")]
const SCREEN_REASON: &str = "Showing the full-screen visualizer";

/// What should be kept from happening right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Wanted {
	/// The computer going to sleep by itself.
	awake: bool,
	/// The screen dimming, locking or switching off.
	screen_on: bool,
}

/// What to ask for while music is `playing` or not, with the full-screen visualizer shown or not.
fn wanted(playing: bool, full_visualizer: bool) -> Wanted {
	Wanted {
		awake: playing,
		screen_on: playing && full_visualizer,
	}
}

/// Holds the requests that are in force.
#[derive(Default)]
pub struct KeepAwake {
	sleep: Option<Task<()>>,
	screen: Option<Task<()>>,
}

impl KeepAwake {
	/// Make or take back requests to match. Asking for what is already so does nothing.
	pub fn update(&mut self, playing: bool, full_visualizer: bool, cx: &App) {
		let wanted = wanted(playing, full_visualizer);
		set(&mut self.sleep, wanted.awake, || prevent_sleep(cx));
		set(&mut self.screen, wanted.screen_on, || keep_screen_on(cx));
	}
}

/// Start the request if it is wanted and not there yet, or drop it if it no longer is.
fn set(request: &mut Option<Task<()>>, on: bool, start: impl FnOnce() -> Task<()>) {
	if !on {
		*request = None;
	} else if request.is_none() {
		*request = Some(start());
	}
}

/// Ask the system not to go to sleep by itself for as long as the task is kept.
fn prevent_sleep(cx: &App) -> Task<()> {
	let request = cx.prevent_idle_sleep(SLEEP_REASON);
	cx.background_executor().spawn(async move {
		match request.await {
			Ok(guard) => hold(guard).await,
			Err(e) => log::info!("cannot keep the computer awake: {e:#}"),
		}
	})
}

/// Keep `guard` until the task running this is dropped.
async fn hold(guard: ActivityGuard) {
	log::info!("keeping the computer awake");
	let _guard = guard;
	std::future::pending::<()>().await;
}

/// Ask the desktop to leave the screen on for as long as the task is kept.
#[cfg(target_os = "linux")]
fn keep_screen_on(cx: &App) -> Task<()> {
	cx.background_executor().spawn(async {
		if let Err(e) = linux::hold_screen_on(SCREEN_REASON).await {
			log::info!("cannot keep the screen on: {e:#}");
		}
	})
}

/// Not available here: GPUI only offers to prevent sleep, which leaves the screen to its timer.
#[cfg(not(target_os = "linux"))]
fn keep_screen_on(_: &App) -> Task<()> {
	Task::ready(())
}

/// The freedesktop `org.freedesktop.ScreenSaver` interface, which KDE Plasma, GNOME and others
/// offer on the session bus.
#[cfg(target_os = "linux")]
mod linux {
	use zbus::connection::Builder;

	const DESTINATION: &str = "org.freedesktop.ScreenSaver";
	const OBJECT_PATH: &str = "/org/freedesktop/ScreenSaver";

	/// Make the request, then wait for ever. The desktop takes it back when the connection that
	/// made it closes, which happens when this is dropped.
	pub async fn hold_screen_on(reason: &str) -> anyhow::Result<()> {
		let connection = Builder::session().build().await?;
		connection
			.call_method(
				Some(DESTINATION),
				OBJECT_PATH,
				Some(DESTINATION),
				"Inhibit",
				&(crate::APP_NAME, reason),
			)
			.await?;
		log::info!("keeping the screen on");
		std::future::pending::<()>().await;
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_playing_music_keeps_the_computer_awake() {
		assert!(wanted(true, false).awake);
		assert!(!wanted(false, false).awake);
		assert!(!wanted(false, true).awake);
	}

	#[test]
	fn the_screen_stays_on_only_for_a_playing_full_screen_visualizer() {
		assert!(wanted(true, true).screen_on);
		assert!(!wanted(true, false).screen_on);
		assert!(!wanted(false, true).screen_on);
	}

	#[test]
	fn a_request_is_made_once_and_dropped_when_no_longer_wanted() {
		let mut request = None;
		set(&mut request, true, || Task::ready(()));
		assert!(request.is_some());
		set(&mut request, true, || panic!("asked twice"));
		set(&mut request, false, || panic!("asked while not wanted"));
		assert!(request.is_none());
	}
}
