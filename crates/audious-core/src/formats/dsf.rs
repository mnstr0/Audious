//! DSF (`.dsf`), Sony's file format for DSD, the one-bit sound of Super Audio CDs. The sound is
//! converted to ordinary samples while reading; `dsd.rs` explains how.
//!
//! After the headers, the file is a row of groups. A group has a block of 4096 bytes for each
//! channel, one after the other. An ID3 tag, as in MP3 files, can follow. The layout is described in Sony's "DSF File Format
//! Specification", version 1.01.
//!
//! Converting to PCM at 176.4 kHz is also what foobar2000's DSD Decoder does by default. That is
//! where the idea comes from; none of its code is used.

use std::io::{Cursor, Seek, SeekFrom};

use symphonia::core::common::FourCc;
use symphonia::core::errors::{Result, decode_error, unsupported_error};
use symphonia::core::formats::probe::{ProbeDataMatchSpec, ProbeFormatData};
use symphonia::core::formats::{FormatId, FormatInfo};
use symphonia::core::io::{MediaSource, MediaSourceStream, ReadBytes};
use symphonia::core::meta::{MetadataOptions, MetadataReader, MetadataRevision};
use symphonia::default::meta::Id3v2Reader;

use super::dsd::{self, Converter};
use super::samples::CODEC_ID_DSD;
use super::{Block, Layout, Source, channels, read_up_to};

/// The size of the first part of the header, which also helps to recognise the format.
const DSD_CHUNK_LEN: u64 = 28;
/// Bytes of one channel in a group. The specification allows no other size.
const BLOCK_LEN: usize = 4096;
/// The largest tag to read. Covers can be big, but a damaged file mustn't fill the memory.
const MAX_TAG_LEN: u64 = 64 << 20;
/// The "channel type" for front left, front right, centre and subwoofer. The player takes any
/// four channels for two at the front and two at the back, so these would come out wrong.
const FOUR_WITH_SUBWOOFER: u32 = 5;

pub(super) struct Dsf {
	converter: Converter,
	/// Where the first group is in the file.
	start: u64,
	/// Where the ID3 tag is in the file, or 0 if there is none.
	tag_start: u64,
	/// Bytes of DSD for each channel in the whole file.
	bytes_per_channel: u64,
	/// Samples per channel after converting.
	frames: u64,
	/// Whether the first bit in time is the highest of its byte, rather than the lowest.
	highest_bit_first: bool,
	/// The group to read next.
	next_group: u64,
	/// The sample to make next.
	next_frame: u64,
	/// For each channel, the bytes read but still needed. They start with the first byte that
	/// the filter covers for `next_frame`.
	waiting: Vec<Vec<u8>>,
	/// Bytes of each channel to leave out of the next group, after a seek.
	skip: usize,
}

impl Dsf {
	/// Read the next group and add its bytes to `waiting`.
	fn read_group(&mut self, file: &mut MediaSourceStream<'_>) -> Result<()> {
		let group_len = BLOCK_LEN * self.waiting.len();
		let data = read_up_to(file, group_len as u64)?;
		if data.len() < group_len {
			return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
		}
		// The last group is filled up with zeros, which aren't part of the sound.
		let before = self.next_group * BLOCK_LEN as u64;
		let used = (self.bytes_per_channel - before).min(BLOCK_LEN as u64) as usize;
		self.next_group += 1;

		let skip = std::mem::take(&mut self.skip).min(used);
		for (waiting, block) in self.waiting.iter_mut().zip(data.as_chunks::<BLOCK_LEN>().0) {
			let sound = &block[skip..used];
			if self.highest_bit_first {
				waiting.extend(sound.iter().map(|byte| byte.reverse_bits()));
			} else {
				waiting.extend_from_slice(sound);
			}
		}
		Ok(())
	}

	/// Whether every group has been read.
	fn all_read(&self) -> bool {
		self.next_group * BLOCK_LEN as u64 >= self.bytes_per_channel
	}
}

impl Source for Dsf {
	const PROBE_DATA: &'static [ProbeFormatData] = &[ProbeFormatData {
		spec: ProbeDataMatchSpec {
			extensions: &["dsf"],
			mime_types: &["audio/dsf", "audio/x-dsf"],
			markers: &[b"DSD "],
		},
		info: FormatInfo {
			format: FormatId::new(FourCc::new(*b"dsf ")),
			short_name: "dsf",
			long_name: "DSF",
		},
	}];

	fn matches(file: &mut dyn ReadBytes) -> Result<bool> {
		file.ignore_bytes(4)?;
		Ok(file.read_u64()? == DSD_CHUNK_LEN)
	}

	fn open(file: &mut MediaSourceStream<'_>) -> Result<(Self, Layout)> {
		// The name, and the sizes of this part and of the file.
		file.ignore_bytes(DSD_CHUNK_LEN - 8)?;
		let tag_start = file.read_u64()?;

		let format_start = file.pos();
		if file.read_quad_bytes()? != *b"fmt " {
			return decode_error("dsf: no description of the sound");
		}
		let format_len = file.read_u64()?;
		let _version = file.read_u32()?;
		if file.read_u32()? != 0 {
			return unsupported_error("dsf: unknown kind of DSD");
		}
		let channel_type = file.read_u32()?;
		let channels = channels(file.read_u32()? as usize)?;
		if channel_type == FOUR_WITH_SUBWOOFER {
			return unsupported_error("dsf: four channels with a subwoofer");
		}
		let dsd_rate = file.read_u32()?;
		let Some(sample_rate) = dsd::pcm_rate(dsd_rate) else {
			return unsupported_error("dsf: unknown DSD rate");
		};
		let highest_bit_first = match file.read_u32()? {
			1 => false,
			8 => true,
			_ => return unsupported_error("dsf: unknown order of bits"),
		};
		let bits_per_channel = file.read_u64()?;
		if file.read_u32()? as usize != BLOCK_LEN {
			return unsupported_error("dsf: unknown block size");
		}

		let Some(data_start) = format_start.checked_add(format_len) else {
			return decode_error("dsf: impossible header size");
		};
		file.seek(SeekFrom::Start(data_start))?;
		if file.read_quad_bytes()? != *b"data" {
			return decode_error("dsf: no sound");
		}
		// Includes the 12 bytes of this name and size.
		let data_len = file.read_u64()?.saturating_sub(12);
		let start = file.pos();

		// Of a file that was cut off, play the groups that are whole.
		let data_len = data_len.min(super::bytes_left(file));
		let groups = data_len / (BLOCK_LEN * channels.count()) as u64;
		let bytes_per_channel = (bits_per_channel / 8).min(groups * BLOCK_LEN as u64);

		let converter = Converter::new(dsd_rate, sample_rate);
		let frames = bytes_per_channel / converter.bytes_per_sample as u64;
		let layout = Layout {
			codec: CODEC_ID_DSD,
			sample_rate,
			channels: channels.clone(),
			// What the converted samples hold. DSD itself has one bit.
			bits_per_sample: 24,
			frames: Some(frames),
			max_block_frames: (BLOCK_LEN + converter.window()) / converter.bytes_per_sample,
		};
		let mut this = Self {
			converter,
			start,
			tag_start,
			bytes_per_channel,
			frames,
			highest_bit_first,
			next_group: 0,
			next_frame: 0,
			waiting: vec![Vec::new(); channels.count()],
			skip: 0,
		};
		this.seek(file, 0)?;
		Ok((this, layout))
	}

	fn next_block(&mut self, file: &mut MediaSourceStream<'_>) -> Result<Option<Block>> {
		if self.next_frame >= self.frames {
			return Ok(None);
		}
		let window = self.converter.window();
		while self.waiting[0].len() < window {
			if self.all_read() {
				// The filter reaches past the end of the sound for the last few samples.
				for waiting in &mut self.waiting {
					waiting.resize(waiting.len() + window / 2, dsd::SILENCE);
				}
			} else {
				self.read_group(file)?;
			}
		}

		let step = self.converter.bytes_per_sample;
		let ready = (self.waiting[0].len() - window) / step + 1;
		let frames = (ready as u64).min(self.frames - self.next_frame) as usize;
		let mut samples = Vec::with_capacity(frames * self.waiting.len());
		for frame in 0..frames {
			let bytes = frame * step..frame * step + window;
			for waiting in &self.waiting {
				samples.push(self.converter.sample(&waiting[bytes.clone()]));
			}
		}
		for waiting in &mut self.waiting {
			waiting.drain(..frames * step);
		}
		let block = Block::new(self.next_frame, self.waiting.len(), &samples);
		self.next_frame += frames as u64;
		Ok(Some(block))
	}

	fn seek(&mut self, file: &mut MediaSourceStream<'_>, frame: u64) -> Result<()> {
		let frame = frame.min(self.frames);
		// The filter covers as much sound before a sample as after it. Before the first samples
		// there is none, so it gets silence there.
		let middle = frame * self.converter.bytes_per_sample as u64;
		let half = self.converter.window() as u64 / 2;
		let first = middle.saturating_sub(half);
		let silence = half.saturating_sub(middle) as usize;

		let group = first / BLOCK_LEN as u64;
		let group_len = (BLOCK_LEN * self.waiting.len()) as u64;
		file.seek(SeekFrom::Start(self.start + group * group_len))?;
		self.next_group = group;
		self.skip = (first % BLOCK_LEN as u64) as usize;
		self.next_frame = frame;
		for waiting in &mut self.waiting {
			waiting.clear();
			waiting.resize(silence, dsd::SILENCE);
		}
		Ok(())
	}

	fn read_tags(&mut self, file: &mut MediaSourceStream<'_>) -> Result<Option<MetadataRevision>> {
		if self.tag_start == 0 || file.byte_len().is_some_and(|len| self.tag_start >= len) {
			return Ok(None);
		}
		file.seek(SeekFrom::Start(self.tag_start))?;
		let tag = read_up_to(file, MAX_TAG_LEN)?;
		self.seek(file, 0)?;

		let tag = MediaSourceStream::new(Box::new(Cursor::new(tag)), Default::default());
		let read = Id3v2Reader::try_new(tag, MetadataOptions::default())
			.and_then(|mut reader| reader.read_all());
		match read {
			Ok(tags) => Ok(Some(tags.revision)),
			// The music plays just as well without its tags.
			Err(e) => {
				log::warn!("dsf: could not read the tags: {e}");
				Ok(None)
			}
		}
	}
}
