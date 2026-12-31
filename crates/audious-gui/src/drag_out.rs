//! Dragging tracks out of the window, into a file manager or another program.
//!
//! Inside the window the playlist does the dragging itself (see `playlist_view.rs`). Once the
//! mouse leaves the window, only the desktop knows what is under it, so the drag is handed over:
//! the playlist says here which files are on their way out, and the pressed row (marked with
//! [`draggable_out`]) then starts a drag of GPUI's own, which GPUI passes on to the desktop.
//!
//! Not before the mouse has left, because GPUI turns off hovering during its own drags, and
//! dropping tracks on a playlist's tab depends on that.

use std::path::PathBuf;

use gpui::{
	App, AppContext, BorrowAppContext, EmptyView, ExternalDragPayload, FileDragPaths, Global,
	StatefulInteractiveElement,
};

/// The files being dragged while the mouse is outside the window; empty otherwise.
#[derive(Default)]
struct LeavingFiles(Vec<PathBuf>);

impl Global for LeavingFiles {}

/// What GPUI's own drag carries. Nothing in the window accepts it.
struct DragOut;

/// Whether the desktop can take over a drag. GPUI doesn't do that on X11 or Windows, where a drag
/// stays inside the window.
pub fn supported(cx: &App) -> bool {
	supported_on(cx.compositor_name())
}

/// [`supported`] for a given window system, as GPUI names it.
fn supported_on(compositor: &str) -> bool {
	cfg!(target_os = "macos") || compositor == "Wayland"
}

/// The mouse left the window with these files, or (with none) came back or let go of them.
pub fn set_leaving(files: Vec<PathBuf>, cx: &mut App) {
	let unchanged = cx.default_global::<LeavingFiles>().0 == files;
	if unchanged {
		return;
	}
	cx.update_global::<LeavingFiles, _>(|leaving, _| leaving.0 = files);
	// The rows are drawn again, this time as something that can leave the window.
	cx.refresh_windows();
}

/// Lets a drag that began with a press on `row` leave the window, while files are on their way
/// out. Goes on every row that tracks can be dragged from; only the pressed one reacts.
pub fn draggable_out<E: StatefulInteractiveElement>(row: E, cx: &App) -> E {
	let leaving = cx.try_global::<LeavingFiles>();
	if leaving.is_none_or(|leaving| leaving.0.is_empty()) {
		return row;
	}
	row.on_drag(DragOut, |_, _, _, cx| cx.new(|_| EmptyView))
		.external_drag_payload(|_: &DragOut, _, cx| {
			let files = &cx.try_global::<LeavingFiles>()?.0;
			log::info!("dragging {} files out of the window", files.len());
			// Copied, as the drag goes on after this. `false`: not a folder.
			let files = files.iter().map(|file| (file.clone(), false));
			Some(ExternalDragPayload::Files(FileDragPaths::new(files)))
		})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn drags_leave_the_window_only_where_gpui_can_hand_them_over() {
		assert!(supported_on("Wayland"));
		// On a Mac, GPUI gives the window system no name.
		assert_eq!(supported_on(""), cfg!(target_os = "macos"));
		assert_eq!(supported_on("X11"), cfg!(target_os = "macos"));
	}
}
