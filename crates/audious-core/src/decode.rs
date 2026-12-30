//! File probing and decoding to interleaved `f32`, built on symphonia.

use std::fs::File;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use symphonia::core::codecs::audio::well_known::{CODEC_ID_ALAC, CODEC_ID_OPUS};
use symphonia::core::codecs::audio::{
	AudioCodecId, AudioCodecParameters, AudioDecoder, AudioDecoderOptions,
};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::well_known::{
	FORMAT_ID_FLAC, FORMAT_ID_MP1, FORMAT_ID_MP2, FORMAT_ID_MP3, FORMAT_ID_OGG,
};
use symphonia::core::formats::{
	FormatOptions, FormatReader, SeekMode, SeekTo, SeekedTo, Track, TrackType,
};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::{MetadataOptions, StandardTag};
use symphonia::core::units::{Time, TimeBase, Timestamp};

use crate::codecs;
use crate::error::{Error, Result};
use crate::format::StreamSpec;
use crate::formats;
use crate::mpeg_header::hide_empty_header;
use crate::ogg_chain::{self, SharedSource};
use crate::preload::Preload;
use crate::replay_gain::{self, MeasuredParts, ReplayGainTags};

/// Static description of a track.
#[derive(Debug, Clone)]
pub struct TrackInfo {
	pub path: PathBuf,
	/// Container format, e.g. "FLAC", "Ogg", "RIFF WAVE".
	pub container: String,
	/// Codec, e.g. "Free Lossless Audio Codec".
	pub codec: String,
	/// True if the codec stores the audio exactly (PCM, FLAC, ALAC, WavPack...). False for lossy codecs
	/// (MP3, AAC, Vorbis, Opus) and for any codec we don't recognise.
	pub lossless: bool,
	/// True for DSD, which is stored exactly but has to be converted to PCM to be played.
	pub dsd: bool,
	pub spec: StreamSpec,
	pub duration: Option<Duration>,
	/// Total samples per channel (audio frames) in the track, if the file says.
	pub total_frames: Option<u64>,
	/// Average bitrate in kbit/s: file size × 8 ÷ duration. `None` if the length is unknown.
	pub bitrate_kbps: Option<u32>,
	pub title: Option<String>,
	pub artist: Option<String>,
	pub album: Option<String>,
	/// All tags as raw key/value pairs.
	pub tags: Vec<(String, String)>,
	/// ReplayGain values from the tags (all `None` if the file has none), with any the tags
	/// lack filled in from the library's ReplayGain scan.
	pub replay_gain: ReplayGainTags,
	/// Which of `replay_gain`'s values came from the library's ReplayGain scan rather than the
	/// file's tags.
	pub replay_gain_measured: MeasuredParts,
}

impl TrackInfo {
	/// Title tag, or the file name if there is none.
	pub fn display_name(&self) -> String {
		match (&self.artist, &self.title) {
			(Some(a), Some(t)) => format!("{a} - {t}"),
			(None, Some(t)) => t.clone(),
			_ => self
				.path
				.file_name()
				.map(|n| n.to_string_lossy().into_owned())
				.unwrap_or_default(),
		}
	}
}

/// A chunk of decoded audio.
pub struct Chunk<'a> {
	/// Interleaved samples in `[-1.0, 1.0]`.
	pub samples: &'a [f32],
	/// Presentation time of the first frame in the chunk, if known.
	pub position: Option<Duration>,
}

/// Decodes one file into interleaved `f32` chunks.
pub struct Decoder {
	stream: Stream,
	/// The recordings that follow each other in the file, if there are several.
	chain: Option<Chain>,
	info: TrackInfo,
	buf: Vec<f32>,
	buf_pos: Option<Duration>,
	/// The first chunk is decoded during `open` to learn the true stream spec; it is handed out
	/// by the first call to `next_chunk`.
	pending: bool,
	/// After a seek, decoded audio before this timestamp is discarded for sample-accurate seeking.
	skip_until: Option<Timestamp>,
	/// The time stamp the next packet should have, to notice when some are missing. `None` when
	/// that isn't known (after a seek, at the start of a FLAC file, or if the clock doesn't count
	/// single frames).
	expected_ts: Option<Timestamp>,
	/// See [`Decoder::is_damaged`].
	damaged: bool,
}

impl Decoder {
	/// Open `path`, reading it straight from the file.
	pub fn open(path: impl AsRef<Path>) -> Result<Self> {
		let path = path.as_ref();
		let started = Instant::now();
		let file = File::open(path).map_err(|source| Error::open(path, source))?;
		// Read the size now: `MediaSourceStream::new` takes ownership of `file` (it is moved),
		// so we can't use it afterwards. `.ok()` turns a failure into `None` instead of an error.
		let file_bytes = file.metadata().ok().map(|m| m.len());
		Self::open_source(path, Box::new(file), file_bytes, started)
	}

	/// Open `path`, taking every byte that `preload` has already copied into memory from there
	/// instead of the file. Starts as fast as [`Decoder::open`]: nothing waits for the copy.
	pub(crate) fn open_preloaded(path: &Path, preload: &Preload) -> Result<Self> {
		let started = Instant::now();
		let file = File::open(path).map_err(|source| Error::open(path, source))?;
		let len = file
			.metadata()
			.map_err(|source| Error::open(path, source))?
			.len();
		let source = preload.source(file, len);
		Self::open_source(path, Box::new(source), Some(len), started)
	}

	/// The shared part of the `open` functions: probe `source` (the contents of `path`, which
	/// is `file_bytes` long) and get ready to decode its audio track.
	fn open_source(
		path: &Path,
		source: Box<dyn MediaSource>,
		file_bytes: Option<u64>,
		started: Instant,
	) -> Result<Self> {
		let (mut stream, chain) = open_streams(path, source)?;
		let params = &stream.params;
		let duration = match &chain {
			Some(chain) => Some(chain.duration),
			None => stream.duration(),
		};
		let num_frames = stream.num_frames.filter(|_| chain.is_none());
		let total_frames = total_frames(num_frames, duration, params.sample_rate);
		let spec = StreamSpec {
			sample_rate: params.sample_rate.unwrap_or(0),
			channels: channel_count(params),
			bits_per_sample: bits_per_sample(params),
			float: float_bits(params.codec).is_some(),
		};
		let lossless = is_lossless(params.codec);
		let dsd = params.codec == formats::samples::CODEC_ID_DSD;
		let container = stream.reader.format_info().long_name.to_string();
		let codec = stream.decoder.codec_info().long_name.to_string();

		let (title, artist, album, tags, replay_gain) = read_tags(stream.reader.as_mut());

		let mut this = Decoder {
			skip_until: stream.starts_with_padding.then_some(stream.start),
			expected_ts: stream.first_ts(),
			damaged: false,
			stream,
			chain,
			info: TrackInfo {
				path: path.to_owned(),
				container,
				codec,
				lossless,
				dsd,
				spec,
				duration,
				total_frames,
				bitrate_kbps: file_bytes.and_then(|bytes| average_kbps(bytes, duration)),
				title,
				artist,
				album,
				tags,
				replay_gain,
				replay_gain_measured: MeasuredParts::default(),
			},
			buf: Vec::new(),
			buf_pos: None,
			pending: false,
		};

		// Decode the first packet: the decoded buffer is the authoritative source for the rate and
		// channel count (some containers don't declare them up front).
		if this.decode_next()? {
			this.pending = true;
		}
		// Some formats only give the bit depth once the decoder knows it.
		if this.info.spec.bits_per_sample.is_none() {
			this.info.spec.bits_per_sample = this.stream.decoder.codec_params().bits_per_sample;
		}
		if this.info.spec.sample_rate == 0 || this.info.spec.channels == 0 {
			return Err(Error::Unsupported(
				"could not determine sample rate / channels".into(),
			));
		}
		log_slow_read("opening", path, started.elapsed());
		Ok(this)
	}

	pub fn info(&self) -> &TrackInfo {
		&self.info
	}

	/// Whether part of a lossless file turned out to be unreadable and was left out, so what has
	/// been decoded is no longer exactly what was recorded. Always false for lossy files, where a
	/// packet that can't be decoded is normal after a seek.
	pub fn is_damaged(&self) -> bool {
		self.damaged
	}

	/// Fill in ReplayGain values the file's tags lack from `measured` (see
	/// [`ReplayGainTags::fill_missing`]), and note which were measured.
	pub(crate) fn fill_missing_replay_gain(&mut self, measured: &ReplayGainTags) {
		self.info.replay_gain_measured = self.info.replay_gain.fill_missing(measured);
	}

	/// Decode the next chunk. Returns `None` at end of stream.
	pub fn next_chunk(&mut self) -> Result<Option<Chunk<'_>>> {
		if self.pending {
			self.pending = false;
		} else if !self.decode_next()? {
			return Ok(None);
		}
		Ok(Some(Chunk {
			samples: &self.buf,
			position: self.buf_pos,
		}))
	}

	/// Seek to `pos`. Returns the position actually reached. A position at or past the end of
	/// the track lands just before the end instead (see [`seek_target`]).
	pub fn seek(&mut self, pos: Duration) -> Result<Duration> {
		let pos = seek_target(pos, self.info.duration);
		if let Some(chain) = &self.chain {
			let link = chain.link_at(pos);
			if link != chain.current {
				self.open_link(link)?;
			}
		}
		let stream = &mut self.stream;
		// Where to go within the stream. The end of a recording in the middle of a chain can't be
		// seeked to either, so go to just before it and skip the rest while decoding.
		let wanted = pos.saturating_sub(stream.position);
		let reachable = match &self.chain {
			Some(_) => seek_target(wanted, stream.duration()),
			None => wanted,
		};
		let reachable = if stream.starts_with_padding {
			reachable.saturating_sub(OPUS_PREROLL)
		} else {
			reachable
		};
		let time = reachable + stream.start_time();
		let path = &self.info.path;
		let mut seeked = stream.seek(time).map_err(|e| Error::read(path, e))?;
		let required = seeked.required_ts;
		// Symphonia's Matroska reader often lands on the packet after the right one. Try again from
		// a little earlier, and skip the rest while decoding.
		for step_back in SEEK_STEPS_BACK {
			if seeked.actual_ts <= required || time.is_zero() {
				break;
			}
			// The Matroska reader would find the packet it has ready again, so take that out.
			if stream.reader.next_packet().is_err() {
				break;
			}
			seeked = stream
				.seek(time.saturating_sub(step_back))
				.map_err(|e| Error::read(path, e))?;
		}
		stream.decoder.reset();
		self.pending = false;
		self.expected_ts = None;
		// The reader lands on the packet containing the target; trim up to it while decoding.
		let target = required.max(stream.start);
		let target = target.saturating_add(stream.ticks(wanted - reachable));
		// If it still landed too late, playback starts there.
		let target = target.max(seeked.actual_ts);
		self.skip_until = Some(target);
		Ok(self.stream.position_of(target).unwrap_or(pos))
	}

	/// Switch to recording number `link` of a chained file, at its start.
	fn open_link(&mut self, link: usize) -> Result<()> {
		let Some(chain) = &mut self.chain else {
			return Ok(());
		};
		let mut stream = chain.open(&self.info.path, link)?;
		stream.position = chain.links[link].position;
		chain.current = link;
		self.skip_until = stream.starts_with_padding.then_some(stream.start);
		self.expected_ts = stream.first_ts();
		self.stream = stream;
		Ok(())
	}

	/// Go on to the next recording of a chained file. Returns `false` if there is none.
	fn open_next_link(&mut self) -> Result<bool> {
		let next = self.chain.as_ref().map(|chain| chain.current + 1);
		match next.filter(|&next| self.chain.as_ref().is_some_and(|c| next < c.links.len())) {
			Some(next) => self.open_link(next).map(|()| true),
			None => Ok(false),
		}
	}

	/// Decode packets until one yields audio. Returns `false` at end of stream.
	fn decode_next(&mut self) -> Result<bool> {
		loop {
			let started = Instant::now();
			let next = self.stream.reader.next_packet();
			log_slow_read("reading", &self.info.path, started.elapsed());
			let packet = match next {
				Ok(Some(p)) => p,
				// The end, or where another recording starts that isn't in `chain`.
				Ok(None) | Err(SymError::ResetRequired) => {
					self.check_end();
					if self.open_next_link()? {
						continue;
					}
					return Ok(false);
				}
				Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
					self.check_end();
					if self.open_next_link()? {
						continue;
					}
					return Ok(false);
				}
				Err(e) => return Err(Error::read(&self.info.path, e)),
			};
			if packet.track_id != self.stream.track_id {
				continue;
			}
			let mut pts = packet.pts;
			// Symphonia's FLAC reader drops frames with a wrong checksum without a word. All
			// that shows is a jump in the time stamps.
			if self.expected_ts.is_some_and(|expected| pts > expected) {
				log::warn!("{}: audio is missing", self.info.path.display());
				self.damaged |= self.info.lossless;
			}
			self.expected_ts = self
				.stream
				.counts_frames()
				.then(|| pts.saturating_add(packet.dur));
			let decoded = match self.stream.decoder.decode(&packet) {
				Ok(d) => d,
				// Corrupt packet: skip it and keep going.
				Err(SymError::DecodeError(e)) => {
					log::warn!("skipping undecodable packet: {e}");
					self.damaged |= self.info.lossless;
					continue;
				}
				Err(SymError::IoError(e)) => {
					log::warn!("skipping packet after IO error: {e}");
					self.damaged |= self.info.lossless;
					continue;
				}
				Err(e) => return Err(e.into()),
			};
			// A PCM file that was cut off ends in a packet with less audio than it should have. If
			// the file doesn't give its length, that is normal.
			if self.expected_ts.is_some()
				&& self.stream.num_frames.is_some()
				&& is_linear_pcm(self.stream.params.codec)
				&& (decoded.frames() as u64) < packet.dur.get()
			{
				log::warn!("{}: the end is missing", self.info.path.display());
				self.damaged = true;
			}
			if decoded.frames() == 0 {
				continue;
			}

			let spec = decoded.spec();
			self.info.spec.sample_rate = spec.rate();
			self.info.spec.channels = spec.channels().count() as u16;

			self.buf.clear();
			decoded.copy_to_vec_interleaved(&mut self.buf);

			if let Some(target) = self.skip_until {
				let ch = self.info.spec.channels.max(1) as usize;
				let skip = self.frames_between(pts, target);
				if skip >= self.buf.len() / ch {
					continue; // entirely before the seek target
				}
				self.buf.drain(..skip * ch);
				self.skip_until = None;
				if skip > 0 {
					pts = target;
				}
			}

			self.buf_pos = self.stream.position_of(pts);
			return Ok(true);
		}
	}

	/// At the end of a stream: note if it stopped before the length its header gives, because the
	/// file was cut off or its last frames were unreadable.
	fn check_end(&mut self) {
		let Some((reached, frames)) = self.expected_ts.zip(self.stream.num_frames) else {
			return;
		};
		if reached < self.stream.start.saturating_add(frames.into()) {
			log::warn!("{}: the end is missing", self.info.path.display());
			self.damaged |= self.info.lossless;
		}
	}

	/// Number of audio frames from `from` to `to` (0 if `to` is not after `from`).
	fn frames_between(&self, from: Timestamp, to: Timestamp) -> usize {
		let delta = to.get().saturating_sub(from.get());
		if delta <= 0 {
			return 0;
		}
		let secs = self
			.stream
			.time_base
			.and_then(|tb| tb.calc_time(Timestamp::new(delta)))
			.map_or(0.0, |t| t.as_secs_f64());
		(secs * self.info.spec.sample_rate as f64).round() as usize
	}
}

/// One recording being decoded: usually the whole file, or one link of a chained one.
struct Stream {
	reader: Box<dyn FormatReader>,
	decoder: Box<dyn AudioDecoder>,
	params: AudioCodecParameters,
	track_id: u32,
	time_base: Option<TimeBase>,
	/// The time stamp of the first frame that is heard. Not 0 in an Ogg file if its clock was
	/// already running when the recording started, or if it is Opus, where the clock also counts
	/// the padding at the start.
	start: Timestamp,
	/// Whether what comes before `start` is padding that has to be dropped.
	starts_with_padding: bool,
	/// Frames from `start` to the end, if known.
	num_frames: Option<u64>,
	/// The same in units of `time_base`.
	ticks: Option<u64>,
	/// Where in the file `start` is heard: after the earlier links of a chain.
	position: Duration,
}

impl Stream {
	/// Get ready to decode the audio track of `source`, the contents of `path` or part of them.
	fn open(path: &Path, source: Box<dyn MediaSource>) -> Result<Self> {
		let mss = MediaSourceStream::new(source, Default::default());

		let mut hint = Hint::new();
		if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
			hint.with_extension(ext);
		}

		let mut reader = probe(path, &hint, mss)?;
		if is_mpeg_audio(reader.as_ref()) && audio_track(reader.as_ref())?.num_frames == Some(0) {
			log::warn!("{}: its header gives no length", path.display());
			let source = hide_empty_header(reader.into_inner())
				.map_err(|e| Error::read(path, SymError::IoError(e)))?;
			reader = probe(path, &hint, source)?;
		}

		let track = audio_track(reader.as_ref())?;
		let mut params = track
			.codec_params
			.as_ref()
			.and_then(|p| p.audio())
			.ok_or(Error::NoAudioTrack)?
			.clone();
		let track_id = track.id;
		let time_base = track.time_base;

		let is_ogg = reader.format_info().format == FORMAT_ID_OGG;
		let mut start = if is_ogg {
			track.start_ts.max(Timestamp::ZERO)
		} else {
			Timestamp::ZERO
		};
		let starts_with_padding = is_ogg && params.codec == CODEC_ID_OPUS;
		if starts_with_padding {
			start = start.saturating_add(u64::from(track.delay.unwrap_or(0)).into());
			// It is dropped by its time stamps here, which also works after a seek and when the
			// clock doesn't start at 0. So the decoder must not drop it as well.
			codecs::opus::clear_pre_skip(&mut params);
		}
		// An Ogg file gives the time stamp of its end, not its length.
		let before_start = start.get().unsigned_abs();
		let num_frames = track.num_frames.map(|n| n.saturating_sub(before_start));
		let ticks = track.duration.map(|d| d.get().saturating_sub(before_start));

		// "Gapless" drops the padding an encoder adds around the music. An MP3 without a header
		// that says how much there is has a length that is only a guess, and trimming the track to
		// that would cut off its end.
		let gapless = !is_mpeg_audio(reader.as_ref()) || track.delay.is_some();
		let options = AudioDecoderOptions::default().gapless(gapless);
		let decoder = codecs::registry().make_audio_decoder(&params, &options)?;

		Ok(Self {
			reader,
			decoder,
			params,
			track_id,
			time_base,
			start,
			starts_with_padding,
			num_frames,
			ticks,
			position: Duration::ZERO,
		})
	}

	/// Whether the stream's clock goes up by one for every frame. Some containers (Matroska)
	/// round to milliseconds, so their time stamps never quite add up.
	fn counts_frames(&self) -> bool {
		let per_frame = self.params.sample_rate.and_then(TimeBase::try_from_recip);
		per_frame.is_some() && per_frame == self.time_base
	}

	/// The time stamp the first packet should have, if that is known. A FLAC file cut out of a
	/// longer one without encoding it again keeps its old time stamps, so there it can be any.
	fn first_ts(&self) -> Option<Timestamp> {
		let is_flac = self.reader.format_info().format == FORMAT_ID_FLAC;
		(self.counts_frames() && !is_flac).then_some(self.start)
	}

	fn duration(&self) -> Option<Duration> {
		match (
			self.ticks,
			self.time_base,
			self.num_frames,
			self.params.sample_rate,
		) {
			(Some(d), Some(tb), _, _) => tb.calc_duration(d.into()).map(time_to_duration),
			(_, _, Some(n), Some(rate)) => Some(Duration::from_secs_f64(n as f64 / rate as f64)),
			_ => None,
		}
	}

	/// Go to the packet that holds what the stream's clock calls `time`.
	fn seek(&mut self, time: Duration) -> symphonia::core::errors::Result<SeekedTo> {
		let time = Time::try_from_secs_f64(time.as_secs_f64()).unwrap_or(Time::ZERO);
		self.reader.seek(
			SeekMode::Accurate,
			SeekTo::Time {
				time,
				track_id: Some(self.track_id),
			},
		)
	}

	/// What the stream's clock says at its start.
	fn start_time(&self) -> Duration {
		self.time_base
			.and_then(|tb| tb.calc_time(self.start))
			.map_or(Duration::ZERO, time_to_duration)
	}

	/// `length` in units of the stream's clock.
	fn ticks(&self, length: Duration) -> symphonia::core::units::Duration {
		let ticks = self
			.time_base
			.zip(Time::try_from_secs_f64(length.as_secs_f64()))
			.and_then(|(tb, time)| tb.calc_timestamp(time))
			.map_or(0, |ts| ts.get().unsigned_abs());
		ticks.into()
	}

	/// Where in the file the frame with time stamp `ts` is heard.
	fn position_of(&self, ts: Timestamp) -> Option<Duration> {
		let since_start = Timestamp::new(ts.get().saturating_sub(self.start.get()));
		if since_start.is_negative() {
			return Some(self.position);
		}
		self.time_base
			.and_then(|tb| tb.calc_time(since_start))
			.map(|time| self.position + time_to_duration(time))
	}
}

/// The recordings that follow each other in a chained Ogg file (see [`ogg_chain`]).
struct Chain {
	source: SharedSource,
	links: Vec<Link>,
	/// The one being decoded.
	current: usize,
	/// The length of all of them together.
	duration: Duration,
}

struct Link {
	/// Where in the file it is, in bytes.
	bytes: std::ops::Range<u64>,
	/// Where in the track it starts.
	position: Duration,
}

impl Chain {
	fn open(&self, path: &Path, link: usize) -> Result<Stream> {
		let section = self.source.section(self.links[link].bytes.clone());
		Stream::open(path, Box::new(section))
	}

	/// The recording heard at `pos`.
	fn link_at(&self, pos: Duration) -> usize {
		let after = self.links.partition_point(|link| link.position <= pos);
		after.saturating_sub(1)
	}
}

/// Open `source`, the contents of `path`. If it is a chained Ogg file, this returns its first
/// recording and the whole chain.
///
/// Everything after the decoder expects one sample rate and channel count per track, so a chain
/// ends before a recording that differs in those.
fn open_streams(path: &Path, mut source: Box<dyn MediaSource>) -> Result<(Stream, Option<Chain>)> {
	let ranges = ogg_chain::find_links(source.as_mut())
		.map_err(|e| Error::read(path, SymError::IoError(e)))?;
	let Some(first) = ranges.first() else {
		let source =
			hide_flac_end_tag(path, source).map_err(|e| Error::read(path, SymError::IoError(e)))?;
		return Ok((Stream::open(path, source)?, None));
	};
	let source = SharedSource::new(source);
	let stream = Stream::open(path, Box::new(source.section(first.clone())))?;
	let mut chain = Chain {
		source,
		links: Vec::new(),
		current: 0,
		duration: Duration::ZERO,
	};
	for bytes in ranges {
		let link = if chain.links.is_empty() {
			Ok((kind(&stream.params), stream.duration()))
		} else {
			Stream::open(path, Box::new(chain.source.section(bytes.clone())))
				.map(|link| (kind(&link.params), link.duration()))
		};
		let number = chain.links.len() + 1;
		match link {
			Ok((found, Some(duration))) if found == kind(&stream.params) => {
				chain.links.push(Link {
					bytes,
					position: chain.duration,
				});
				chain.duration += duration;
			}
			Ok(_) => {
				log::warn!(
					"{}: stops before recording {number}, which has another format",
					path.display()
				);
				break;
			}
			Err(e) => {
				log::warn!("{}: stops before recording {number}: {e}", path.display());
				break;
			}
		}
	}
	let chain = (!chain.links.is_empty()).then_some(chain);
	Ok((stream, chain))
}

/// Length of an ID3v1 tag: "TAG" and 125 bytes with the title, artist and so on.
const ID3V1_LEN: u64 = 128;

/// `source` without the ID3v1 tag that old taggers put after the audio of a FLAC file. Symphonia
/// takes it for a part of the last frame, whose checksum is then wrong, and drops the frame.
fn hide_flac_end_tag(
	path: &Path,
	mut source: Box<dyn MediaSource>,
) -> std::io::Result<Box<dyn MediaSource>> {
	let is_flac = path
		.extension()
		.is_some_and(|ext| ext.eq_ignore_ascii_case("flac"));
	let audio_end = source.byte_len().and_then(|len| len.checked_sub(ID3V1_LEN));
	let Some(audio_end) = audio_end.filter(|_| is_flac && source.is_seekable()) else {
		return Ok(source);
	};
	let mut marker = [0; 3];
	source.seek(SeekFrom::Start(audio_end))?;
	source.read_exact(&mut marker)?;
	source.seek(SeekFrom::Start(0))?;
	if marker != *b"TAG" {
		return Ok(source);
	}
	Ok(Box::new(SharedSource::new(source).section(0..audio_end)))
}

/// What has to be the same for two recordings to be played as one track.
fn kind(params: &AudioCodecParameters) -> (AudioCodecId, Option<u32>, u16) {
	(params.codec, params.sample_rate, channel_count(params))
}

fn channel_count(params: &AudioCodecParameters) -> u16 {
	params.channels.as_ref().map_or(0, |c| c.count() as u16)
}

/// The details of the chained Ogg file `path`, or `None` if it is an ordinary file. Tag readers
/// work out the length from the clock at the end, which only covers the last recording.
pub fn chained_ogg_info(path: &Path) -> Option<TrackInfo> {
	let mut file = File::open(path).ok()?;
	if ogg_chain::find_links(&mut file).ok()?.is_empty() {
		return None;
	}
	Decoder::open(path).ok().map(|dec| dec.info().clone())
}

/// Work out what kind of file `source` (the contents of `path`) is, and get ready to read it.
fn probe(
	path: &Path,
	hint: &Hint,
	source: MediaSourceStream<'static>,
) -> Result<Box<dyn FormatReader>> {
	formats::probe()
		.probe(
			hint,
			source,
			FormatOptions::default(),
			MetadataOptions::default(),
		)
		.map_err(|e| Error::read(path, e))
}

/// The track to play: the file's default audio track, or else the first we know the codec of.
fn audio_track(reader: &dyn FormatReader) -> Result<&Track> {
	reader
		.default_track(TrackType::Audio)
		.or_else(|| reader.first_track_known_codec(TrackType::Audio))
		.ok_or(Error::NoAudioTrack)
}

/// True for a plain MP3 file (or its older relatives MP1 and MP2), not one inside another
/// container.
fn is_mpeg_audio(reader: &dyn FormatReader) -> bool {
	[FORMAT_ID_MP1, FORMAT_ID_MP2, FORMAT_ID_MP3].contains(&reader.format_info().format)
}

/// True for codecs that store the audio exactly: linear PCM and the lossless compressed codecs.
///
/// Anything not on the list counts as lossy, so an unknown codec is never labelled bit-perfect
/// by mistake.
fn is_lossless(codec: AudioCodecId) -> bool {
	use symphonia::core::codecs::audio::well_known::*;
	let lossless_compressed = [
		CODEC_ID_FLAC,
		CODEC_ID_ALAC,
		CODEC_ID_WAVPACK,
		CODEC_ID_MONKEYS_AUDIO,
		CODEC_ID_TTA,
		CODEC_ID_TRUEHD,
		formats::samples::CODEC_ID_SHORTEN,
		formats::samples::CODEC_ID_DSD,
	]
	.contains(&codec);
	is_linear_pcm(codec) || lossless_compressed
}

/// True for plain, uncompressed samples.
fn is_linear_pcm(codec: AudioCodecId) -> bool {
	use symphonia::core::codecs::audio::well_known::*;
	// Symphonia numbers every linear PCM variant (integer and float, either byte order) in one
	// block. A-law and mu-law come after it; they squeeze samples into 8 bits, which is lossy.
	(CODEC_ID_PCM_S32LE..=CODEC_ID_PCM_F64BE_PLANAR).contains(&codec)
}

/// Bits per sample, if the file says.
fn bits_per_sample(params: &AudioCodecParameters) -> Option<u32> {
	if params.codec == CODEC_ID_ALAC {
		// MP4 leaves the bit depth out, and CAF says 0, but ALAC keeps it in its own settings.
		return alac_bits(params.extra_data.as_deref()?);
	}
	params
		.bits_per_sample
		.filter(|&bits| bits > 0)
		.or(float_bits(params.codec))
}

/// The bit depth in an ALAC "magic cookie", the settings the encoder leaves for the decoder.
fn alac_bits(mut cookie: &[u8]) -> Option<u32> {
	// Old files put one or two 12-byte headers in front.
	for header in [b"frma", b"alac"] {
		if cookie.get(4..8) == Some(header) {
			cookie = cookie.get(12..)?;
		}
	}
	// It starts with the frame length (4 bytes) and the version (1 byte).
	let bits = u32::from(*cookie.get(5)?);
	[16, 20, 24, 32].contains(&bits).then_some(bits)
}

/// Bits per sample of a floating-point PCM codec, or `None` for every other codec. WAV files with
/// float samples don't report a bit depth of their own.
fn float_bits(codec: AudioCodecId) -> Option<u32> {
	use symphonia::core::codecs::audio::well_known::*;
	match codec {
		CODEC_ID_PCM_F32LE
		| CODEC_ID_PCM_F32LE_PLANAR
		| CODEC_ID_PCM_F32BE
		| CODEC_ID_PCM_F32BE_PLANAR => Some(32),
		CODEC_ID_PCM_F64LE
		| CODEC_ID_PCM_F64LE_PLANAR
		| CODEC_ID_PCM_F64BE
		| CODEC_ID_PCM_F64BE_PLANAR => Some(64),
		_ => None,
	}
}

/// Samples per channel in the whole track: the container's exact count when it has one,
/// otherwise worked out from the duration and sample rate.
fn total_frames(
	num_frames: Option<u64>,
	duration: Option<Duration>,
	sample_rate: Option<u32>,
) -> Option<u64> {
	num_frames.or_else(|| {
		let (d, rate) = (duration?, sample_rate?);
		Some((d.as_secs_f64() * rate as f64).round() as u64)
	})
}

/// Average bitrate in kbit/s (1 kbit = 1000 bits), or `None` if the length is unknown or zero.
///
/// Includes tag and cover-art bytes, so files with big embedded art read slightly high.
fn average_kbps(file_bytes: u64, duration: Option<Duration>) -> Option<u32> {
	let secs = duration?.as_secs_f64();
	if secs <= 0.0 {
		return None;
	}
	Some((file_bytes as f64 * 8.0 / secs / 1000.0).round() as u32)
}

fn time_to_duration(t: Time) -> Duration {
	Duration::from_secs_f64(t.as_secs_f64().max(0.0))
}

type Tags = (
	Option<String>,
	Option<String>,
	Option<String>,
	Vec<(String, String)>,
	ReplayGainTags,
);

fn read_tags(reader: &mut dyn FormatReader) -> Tags {
	let (mut title, mut artist, mut album) = (None, None, None);
	let mut tags = Vec::new();
	let mut gain = ReplayGainTags::default();
	let mut metadata = reader.metadata();
	let Some(rev) = metadata.skip_to_latest() else {
		return (title, artist, album, tags, gain);
	};
	let per_track = rev.per_track.iter().flat_map(|t| t.metadata.tags.iter());
	for tag in rev.media.tags.iter().chain(per_track) {
		match &tag.std {
			Some(StandardTag::TrackTitle(v)) => title = Some(v.to_string()),
			Some(StandardTag::Artist(v)) => artist = Some(v.to_string()),
			Some(StandardTag::Album(v)) => album = Some(v.to_string()),
			Some(StandardTag::ReplayGainTrackGain(v)) => {
				gain.track_gain = replay_gain::parse_gain(v)
			}
			Some(StandardTag::ReplayGainTrackPeak(v)) => {
				gain.track_peak = replay_gain::parse_peak(v)
			}
			Some(StandardTag::ReplayGainAlbumGain(v)) => {
				gain.album_gain = replay_gain::parse_gain(v)
			}
			Some(StandardTag::ReplayGainAlbumPeak(v)) => {
				gain.album_peak = replay_gain::parse_peak(v)
			}
			_ => {}
		}
		tags.push((tag.raw.key.clone(), tag.raw.value.to_string()));
	}
	// Symphonia has no standard name for Opus's own gain tags, so find them by their raw names.
	// Done last because they win over ordinary gain tags, whichever comes first in the file.
	let r128 = |name: &str| {
		let (_, value) = tags
			.iter()
			.find(|(key, _)| key.eq_ignore_ascii_case(name))?;
		replay_gain::parse_r128_gain(value)
	};
	gain.track_gain = r128("R128_TRACK_GAIN").or(gain.track_gain);
	gain.album_gain = r128("R128_ALBUM_GAIN").or(gain.album_gain);
	(title, artist, album, tags, gain)
}

/// A file operation (opening it, or reading its next packet) slower than this is logged. The
/// engine keeps only about half a second of audio buffered, so a read this slow, often from a
/// network share, can come close to running it dry and being heard as a gap.
const SLOW_READ: Duration = Duration::from_millis(200);

/// Diagnostic: log a file operation on `path` that took longer than [`SLOW_READ`].
fn log_slow_read(what: &str, path: &Path, took: Duration) {
	if took > SLOW_READ {
		log::warn!("{what} {} took {} ms", path.display(), took.as_millis());
	}
}

/// How far before the end of a track a seek to (or past) the end lands. Readers refuse to seek
/// to the exact last instant (FLAC: "unexpected end of file"; Ogg and MP4: "out-of-range");
/// 10 ms before it works for every format, so this leaves a safe margin.
const END_SEEK_MARGIN: Duration = Duration::from_millis(100);

/// How much earlier than asked for to start decoding Opus after a seek. Its sound builds on what
/// came before, so it needs a moment to settle; this is what the standard (RFC 7845) asks for.
const OPUS_PREROLL: Duration = Duration::from_millis(80);

/// How much earlier to try when a seek lands too late. A packet is rarely longer than the first.
const SEEK_STEPS_BACK: [Duration; 3] = [
	Duration::from_millis(200),
	Duration::from_secs(1),
	Duration::from_secs(5),
];

/// Where to actually seek for a request of `pos` in a track `duration` long: `pos` itself,
/// unless that is within [`END_SEEK_MARGIN`] of the end or past it, in which case just before
/// the end. Unknown lengths are left alone.
fn seek_target(pos: Duration, duration: Option<Duration>) -> Duration {
	match duration {
		Some(d) => pos.min(d.saturating_sub(END_SEEK_MARGIN)),
		None => pos,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Decode `dec` to the end, returning all samples.
	fn decode_rest(dec: &mut Decoder) -> Vec<f32> {
		let mut samples = Vec::new();
		while let Some(chunk) = dec.next_chunk().expect("decode") {
			samples.extend_from_slice(chunk.samples);
		}
		samples
	}

	/// A small FLAC file of four frames of 1024 samples.
	const FLAC: &[u8] = include_bytes!("../tests/fixtures/flac_32_side_channel.flac");

	fn open_bytes(bytes: Vec<u8>) -> Decoder {
		let source = Box::new(std::io::Cursor::new(bytes));
		Decoder::open_source(Path::new("test.flac"), source, None, Instant::now()).expect("open")
	}

	/// The FLAC reader leaves out a frame with a wrong checksum without reporting it, so such a
	/// file used to be passed off as bit-perfect.
	#[test]
	fn a_damaged_flac_frame_is_noticed() {
		let mut bytes = FLAC.to_vec();
		let middle = bytes.len() / 2;
		bytes[middle] ^= 0xFF;
		let mut dec = open_bytes(bytes);
		assert!(!dec.is_damaged(), "the first frame is fine");
		let samples = decode_rest(&mut dec);
		assert_eq!(samples.len(), 3 * 1024 * 2, "one frame is missing");
		assert!(dec.is_damaged());
	}

	/// Where each of the four audio frames in [`FLAC`] starts, in bytes.
	fn flac_frame_starts() -> Vec<usize> {
		// A frame starts with a sync code: here always the same two bytes, followed by the same
		// block size and sample rate byte as in the first frame.
		let mut at = 4;
		loop {
			let is_last = FLAC[at] & 0x80 != 0;
			let length = u32::from_be_bytes([0, FLAC[at + 1], FLAC[at + 2], FLAC[at + 3]]);
			at += 4 + length as usize;
			if is_last {
				break;
			}
		}
		let sync = &FLAC[at..at + 3];
		let starts: Vec<usize> = (at..FLAC.len() - 3)
			.filter(|&i| FLAC[i..].starts_with(sync))
			.collect();
		assert_eq!(starts.len(), 4, "frames in the test file");
		starts
	}

	#[test]
	fn alac_bit_depth_is_read_from_its_settings() {
		let cookie = |bits| {
			let mut cookie = vec![0, 0, 16, 0, 0, bits, 40, 10, 14, 2];
			cookie.resize(24, 0);
			cookie
		};
		for bits in [16, 20, 24, 32] {
			assert_eq!(alac_bits(&cookie(bits)), Some(u32::from(bits)));
		}
		assert_eq!(alac_bits(&cookie(0)), None);
		assert_eq!(alac_bits(&[0; 3]), None, "too short");

		let mut old = b"\0\0\0\x0Cfrmaalac\0\0\0\x24alac\0\0\0\0".to_vec();
		old.extend(cookie(16));
		assert_eq!(alac_bits(&old), Some(16));
	}

	#[test]
	fn a_missing_end_is_noticed() {
		let last = flac_frame_starts()[3];
		let mut broken = FLAC.to_vec();
		broken[last + 100] ^= 0xFF;
		for (what, bytes) in [
			("cut between frames", FLAC[..last].to_vec()),
			("cut inside a frame", FLAC[..last + 100].to_vec()),
			("last frame broken", broken),
		] {
			let mut dec = open_bytes(bytes);
			let samples = decode_rest(&mut dec);
			assert_eq!(samples.len(), 3 * 1024 * 2, "{what}");
			assert!(dec.is_damaged(), "{what}");
		}
	}

	#[test]
	fn a_wav_file_that_is_cut_off_is_noticed() {
		let mut wav = b"RIFF\x34\0\0\0WAVEfmt \x10\0\0\0".to_vec();
		// 16-bit stereo at 44.1 kHz.
		wav.extend_from_slice(&[1, 0, 2, 0, 0x44, 0xAC, 0, 0, 0x10, 0xB1, 2, 0, 4, 0, 16, 0]);
		wav.extend_from_slice(b"data\x10\0\0\0");
		wav.extend_from_slice(&[1; 16]);
		let decode = |bytes: &[u8]| {
			let mut dec = open_bytes(bytes.to_vec());
			(decode_rest(&mut dec).len(), dec.is_damaged())
		};
		assert_eq!(decode(&wav), (8, false));
		assert_eq!(decode(&wav[..wav.len() - 8]), (4, true));

		// Programs that write to a pipe can't know the length, and say so with all ones.
		wav[4..8].fill(0xFF);
		wav[40..44].fill(0xFF);
		assert_eq!(decode(&wav), (8, false), "unknown length");
	}

	/// `ffmpeg -c copy` cuts a FLAC file without encoding it again. The frames that are left keep
	/// their old numbers, which used to look as if the start was missing.
	#[test]
	fn a_flac_file_cut_out_of_another_is_not_damaged() {
		let starts = flac_frame_starts();
		let mut cut = FLAC[..starts[0]].to_vec();
		cut.extend_from_slice(&FLAC[starts[1]..]);
		let mut dec = open_bytes(cut);
		let samples = decode_rest(&mut dec);
		assert_eq!(samples.len(), 3 * 1024 * 2);
		assert!(!dec.is_damaged());
	}

	#[test]
	fn a_healthy_file_is_not_called_damaged() {
		let mut dec = open_bytes(FLAC.to_vec());
		decode_rest(&mut dec);
		assert!(!dec.is_damaged());
		dec.seek(Duration::from_millis(60)).expect("seek");
		decode_rest(&mut dec);
		assert!(!dec.is_damaged(), "a seek is not a gap");

		// Old taggers put an ID3v1 tag (128 bytes) after the audio.
		let mut tagged = FLAC.to_vec();
		tagged.extend_from_slice(b"TAG");
		tagged.resize(FLAC.len() + 128, 0);
		let mut dec = open_bytes(tagged);
		let samples = decode_rest(&mut dec);
		assert_eq!(samples.len(), 4 * 1024 * 2, "the last frame is played");
		assert!(!dec.is_damaged(), "a tag at the end is not damage");
	}

	/// Wait (at most 10 s) for `preload` to finish copying.
	fn wait_for(preload: &Preload) {
		let deadline = Instant::now() + Duration::from_secs(10);
		while !preload.is_finished() {
			assert!(Instant::now() < deadline, "preload did not finish");
			std::thread::sleep(Duration::from_millis(5));
		}
	}

	#[test]
	fn preloaded_decoding_matches_reading_the_file() {
		let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-audio");
		for name in [
			"flac_24_96k.flac",
			"wav_16_44k.wav",
			"alac_24_96k.m4a",
			"mp3_320_44k.mp3",
		] {
			let path = dir.join(name);
			if !path.exists() {
				eprintln!(
					"skipping: {} missing (run scripts/gen-test-audio.sh)",
					path.display()
				);
				continue;
			}
			let mut plain = Decoder::open(&path).expect("open");
			let expected = decode_rest(&mut plain);

			// Opened while the copy is still running: reads mix memory and file.
			let preload = Preload::start_after(&path, Duration::ZERO);
			let mut early = Decoder::open_preloaded(&path, &preload).expect("open early");
			assert_eq!(early.info().spec, plain.info().spec, "{name}");
			assert_eq!(early.info().duration, plain.info().duration, "{name}");
			assert!(
				decode_rest(&mut early) == expected,
				"{name}: early samples differ"
			);

			// Opened after the copy finished: everything comes from memory.
			wait_for(&preload);
			let mut late = Decoder::open_preloaded(&path, &preload).expect("open late");
			assert!(
				decode_rest(&mut late) == expected,
				"{name}: late samples differ"
			);

			// Seeking lands on the same audio either way.
			let target = Duration::from_millis(500);
			let mut from_file = Decoder::open(&path).expect("open");
			let mut from_memory = Decoder::open_preloaded(&path, &preload).expect("open");
			assert_eq!(
				from_file.seek(target).expect("seek"),
				from_memory.seek(target).expect("seek"),
				"{name}"
			);
			assert!(
				decode_rest(&mut from_file) == decode_rest(&mut from_memory),
				"{name}"
			);
		}
	}

	#[test]
	fn seeks_to_or_past_the_end_land_just_before_it() {
		let d = Some(Duration::from_secs(200));
		let just_before = Duration::from_secs(200) - END_SEEK_MARGIN;
		assert_eq!(seek_target(Duration::from_secs(200), d), just_before);
		assert_eq!(seek_target(Duration::from_secs(500), d), just_before);
	}

	#[test]
	fn other_seeks_are_unchanged() {
		let d = Some(Duration::from_secs(200));
		assert_eq!(
			seek_target(Duration::from_secs(50), d),
			Duration::from_secs(50)
		);
		assert_eq!(
			seek_target(Duration::from_secs(500), None),
			Duration::from_secs(500)
		);
	}

	#[test]
	fn a_track_shorter_than_the_margin_seeks_to_the_start() {
		let d = Some(Duration::from_millis(40));
		assert_eq!(seek_target(Duration::from_secs(1), d), Duration::ZERO);
	}

	#[test]
	fn lossless_codecs_are_recognised() {
		use symphonia::core::codecs::audio::well_known::*;
		for codec in [
			CODEC_ID_FLAC,
			CODEC_ID_ALAC,
			CODEC_ID_PCM_S16LE,
			CODEC_ID_PCM_S24BE,
			CODEC_ID_PCM_U8,
			CODEC_ID_PCM_F32LE,
		] {
			assert!(is_lossless(codec), "codec {codec} should be lossless");
		}
		for codec in [
			CODEC_ID_MP3,
			CODEC_ID_AAC,
			CODEC_ID_VORBIS,
			CODEC_ID_OPUS,
			CODEC_ID_PCM_ALAW,
			CODEC_ID_PCM_MULAW,
			CODEC_ID_ADPCM_MS,
			AudioCodecId::default(),
		] {
			assert!(!is_lossless(codec), "codec {codec} should be lossy");
		}
	}

	#[test]
	fn total_frames_prefers_exact_count() {
		let d = Some(Duration::from_secs(172));
		assert_eq!(
			total_frames(Some(7_585_123), d, Some(44_100)),
			Some(7_585_123)
		);
		// No exact count: worked out from duration × rate.
		assert_eq!(total_frames(None, d, Some(44_100)), Some(7_585_200));
		assert_eq!(total_frames(None, None, Some(44_100)), None);
		assert_eq!(total_frames(None, d, None), None);
	}

	#[test]
	fn average_kbps_from_size_and_length() {
		// 10 MB over 40 s = 80,000,000 bits / 40 s = 2,000 kbit/s.
		let forty = Some(Duration::from_secs(40));
		assert_eq!(average_kbps(10_000_000, forty), Some(2000));
		assert_eq!(average_kbps(10_000_000, None), None);
		assert_eq!(average_kbps(10_000_000, Some(Duration::ZERO)), None);
	}

	/// The engine fills a file's missing ReplayGain values from the library's measurements and
	/// marks them as measured. (The generated test files have no ReplayGain tags.)
	#[test]
	fn measured_replay_gain_fills_an_untagged_file() {
		let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
			.join("../../test-audio/flac_16_44k.flac");
		if !path.exists() {
			eprintln!("skipping: run scripts/gen-test-audio.sh");
			return;
		}
		let mut dec = Decoder::open(&path).expect("open test file");
		assert_eq!(
			dec.info().replay_gain,
			ReplayGainTags::default(),
			"untagged"
		);
		assert_eq!(dec.info().replay_gain_measured, MeasuredParts::default());

		dec.fill_missing_replay_gain(&ReplayGainTags::default());
		assert_eq!(
			dec.info().replay_gain_measured,
			MeasuredParts::default(),
			"nothing measured, nothing marked"
		);

		let measured = ReplayGainTags {
			track_gain: Some(-8.0),
			track_peak: Some(0.9),
			album_gain: Some(-7.0),
			album_peak: Some(1.0),
		};
		dec.fill_missing_replay_gain(&measured);
		assert_eq!(dec.info().replay_gain, measured);
		assert_eq!(
			dec.info().replay_gain_measured,
			MeasuredParts {
				track: true,
				album: true
			}
		);
	}
}
