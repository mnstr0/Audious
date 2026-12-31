//! Running small scripts in KWin, KDE Plasma's window manager.
//!
//! KWin can do things to a window that Wayland doesn't let the program itself do. It takes
//! scripts over D-Bus, the message system Linux desktop programs talk through. On other
//! desktops there is no KWin, and [`run`] returns an error.

use std::path::Path;

use anyhow::{Context, ensure};
use audious_library::paths;
use zbus::Connection;
use zbus::connection::Builder;

/// KWin's name on the session bus.
const DESTINATION: &str = "org.kde.KWin";
/// Where KWin loads and unloads scripts.
const SCRIPTING_PATH: &str = "/Scripting";
const SCRIPTING_INTERFACE: &str = "org.kde.kwin.Scripting";
/// One loaded script.
const SCRIPT_INTERFACE: &str = "org.kde.kwin.Script";

/// Have KWin run `script` once. `job` says what it is for, in the name KWin knows it by.
pub async fn run(job: &str, script: &str) -> anyhow::Result<()> {
	let connection = Builder::session().build().await?;
	let name = format!("audious-{job}-{}", std::process::id());
	// KWin only takes a script as a file.
	let file = paths::cache_dir().join(format!("{name}.js"));
	paths::write_atomic(&file, script.as_bytes())?;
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
