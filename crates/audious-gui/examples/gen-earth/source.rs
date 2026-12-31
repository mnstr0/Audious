//! Reads the data the maps are made from: from a file, or downloaded with `curl`.

use std::fs::File;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The data in `file`, or downloaded from `url` if there is none.
pub fn load(file: Option<&PathBuf>, url: &str) -> Result<Vec<u8>, String> {
	match file {
		Some(path) => {
			std::fs::read(path).map_err(|e| format!("can't read {}: {e}", path.display()))
		}
		None => output_of(&mut curl(url)),
	}
}

/// Like [`load`], for data packed with gzip, which the `gzip` program unpacks.
pub fn load_gzip(file: Option<&PathBuf>, url: &str) -> Result<Vec<u8>, String> {
	let mut gzip = Command::new("gzip");
	gzip.arg("-dc");
	if let Some(path) = file {
		let packed = File::open(path).map_err(|e| format!("can't read {}: {e}", path.display()))?;
		return output_of(gzip.stdin(packed));
	}
	// Hand what `curl` downloads straight to `gzip`.
	let mut download = curl(url)
		.stdout(Stdio::piped())
		.spawn()
		.map_err(|e| format!("can't run curl: {e}"))?;
	let packed = download.stdout.take().expect("curl's output is piped");
	let unpacked = output_of(gzip.stdin(packed));
	let status = download
		.wait()
		.map_err(|e| format!("can't wait for curl: {e}"))?;
	if !status.success() {
		return Err(format!("the download failed: {url}"));
	}
	unpacked
}

/// The command that downloads `url` and writes it to its output.
fn curl(url: &str) -> Command {
	eprintln!("downloading {url}");
	let mut command = Command::new("curl");
	command.args(["--fail", "--location", "--silent", "--show-error"]);
	// NOAA's server sometimes says it is too busy, so wait a little and ask again.
	command.args(["--retry", "5", "--max-time", "900", url]);
	command
}

/// Run `command`, and return what it writes. Its error messages go to the terminal.
fn output_of(command: &mut Command) -> Result<Vec<u8>, String> {
	let program = command.get_program().to_string_lossy().into_owned();
	let output = command
		.stderr(Stdio::inherit())
		.output()
		.map_err(|e| format!("can't run {program}: {e}"))?;
	if output.status.success() {
		Ok(output.stdout)
	} else {
		Err(format!("{program} failed"))
	}
}
