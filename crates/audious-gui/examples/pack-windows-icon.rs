//! Packs an icon (`.ico`) into a Windows resource file (`.res`), for `scripts/gen-windows-icon.sh`.
//!
//! ```bash
//! cargo run -p audious-gui --example pack-windows-icon -- IN.ico OUT.res
//! ```
//!
//! A `.res` file is what Microsoft's resource compiler would make of an icon: a list of numbered
//! "resources" that the linker copies into the program. All its numbers have the smallest byte
//! first.
//!
//! This is a tool for developers, not part of the player.

use std::process::ExitCode;

/// The kinds of resource: one picture, and the list of an icon's pictures.
const PICTURE: u16 = 3;
const PICTURE_LIST: u16 = 14;
/// The language the resources are marked as: American English.
const ENGLISH: u16 = 0x0409;
/// How Windows may keep a resource in memory. Only old versions look at it.
const MEMORY_FLAGS: u16 = 0x1030;

fn main() -> ExitCode {
	let args: Vec<String> = std::env::args().skip(1).collect();
	let [input, output] = args.as_slice() else {
		eprintln!("usage: pack-windows-icon IN.ico OUT.res");
		return ExitCode::FAILURE;
	};
	match pack_file(input, output) {
		Ok(count) => {
			println!("Wrote {output} ({count} sizes)");
			ExitCode::SUCCESS
		}
		Err(message) => {
			eprintln!("{message}");
			ExitCode::FAILURE
		}
	}
}

/// Pack the icon in the file `input` into the file `output`. Returns how many pictures it has.
fn pack_file(input: &str, output: &str) -> Result<usize, String> {
	let icon = std::fs::read(input).map_err(|e| format!("can't read {input}: {e}"))?;
	let pictures = read_icon(&icon).ok_or_else(|| format!("{input} isn't an icon"))?;
	std::fs::write(output, pack(&pictures)).map_err(|e| format!("can't write {output}: {e}"))?;
	Ok(pictures.len())
}

/// One picture of an icon.
struct Picture<'a> {
	/// Its size, colors and length in bytes, as Windows wants them in the list.
	about: &'a [u8],
	data: &'a [u8],
}

/// The pictures in an `.ico` file, or `None` if it isn't one.
fn read_icon(icon: &[u8]) -> Option<Vec<Picture<'_>>> {
	let (header, _) = icon.split_first_chunk::<6>()?;
	let [0, 0, 1, 0, low, high] = *header else {
		return None;
	};
	let count = usize::from(u16::from_le_bytes([low, high]));
	(0..count)
		.map(|number| {
			let (about, place) = icon.get(6 + 16 * number..)?.get(..16)?.split_at(12);
			let size = u32::from_le_bytes(*about.last_chunk()?) as usize;
			let start = u32::from_le_bytes(*place.first_chunk()?) as usize;
			let data = icon.get(start..start.checked_add(size)?)?;
			Some(Picture { about, data })
		})
		.collect()
}

/// The `.res` file for an icon.
fn pack(pictures: &[Picture]) -> Vec<u8> {
	// Every `.res` file starts with an empty entry.
	let mut file = resource(0, 0, 0, 0, &[]);
	let count = pictures.len() as u16;
	let mut list: Vec<u8> = [0, 1, count]
		.into_iter()
		.flat_map(u16::to_le_bytes)
		.collect();
	for (number, picture) in (1..).zip(pictures) {
		file.extend(resource(
			PICTURE,
			number,
			MEMORY_FLAGS,
			ENGLISH,
			picture.data,
		));
		list.extend(picture.about);
		list.extend(number.to_le_bytes());
	}
	// GPUI looks for icon number 1.
	file.extend(resource(PICTURE_LIST, 1, MEMORY_FLAGS, ENGLISH, &list));
	file
}

/// One entry of a `.res` file: a 32-byte header, then the data, padded to a multiple of 4 bytes.
fn resource(kind: u16, number: u16, memory: u16, language: u16, data: &[u8]) -> Vec<u8> {
	let mut entry = Vec::new();
	entry.extend((data.len() as u32).to_le_bytes());
	entry.extend(32_u32.to_le_bytes());
	// 0xFFFF says that a number follows, not a name.
	for value in [0xFFFF, kind, 0xFFFF, number] {
		entry.extend(value.to_le_bytes());
	}
	entry.extend(0_u32.to_le_bytes());
	entry.extend(memory.to_le_bytes());
	entry.extend(language.to_le_bytes());
	// Two version numbers, unused.
	entry.extend([0; 8]);
	entry.extend(data);
	entry.resize(entry.len().next_multiple_of(4), 0);
	entry
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_picture_is_packed_with_its_list() {
		let mut icon = vec![0, 0, 1, 0, 1, 0];
		icon.extend([16, 16, 0, 0, 1, 0, 32, 0, 5, 0, 0, 0, 22, 0, 0, 0]);
		icon.extend(b"hello");
		let pictures = read_icon(&icon).expect("it is an icon");
		let file = pack(&pictures);
		// The empty entry, the picture (5 bytes padded to 8), and the list (20 bytes).
		assert_eq!(file.len(), 32 + (32 + 8) + (32 + 20));
		assert_eq!(&file[64..72], b"hello\0\0\0");
		assert_eq!(
			&file[104..],
			[
				0, 0, 1, 0, 1, 0, 16, 16, 0, 0, 1, 0, 32, 0, 5, 0, 0, 0, 1, 0
			]
		);
	}

	#[test]
	fn other_files_are_refused() {
		assert!(read_icon(b"").is_none());
		assert!(read_icon(b"not an icon").is_none());
		// A picture that should be past the end of the file.
		let mut icon = vec![0, 0, 1, 0, 1, 0];
		icon.extend([16, 16, 0, 0, 1, 0, 32, 0, 5, 0, 0, 0, 99, 0, 0, 0]);
		assert!(read_icon(&icon).is_none());
	}
}
