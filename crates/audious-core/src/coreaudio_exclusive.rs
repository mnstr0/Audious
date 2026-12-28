//! Exclusive access to a sound card through Core Audio (macOS).
//!
//! The macOS counterpart of `exclusive.rs` and `hw_volume.rs`. On a Mac, bit-perfect playback
//! means:
//!
//! - **Hog mode**: Core Audio's own exclusive access. While Audious holds a device, no other app
//!   (nor the system's alert sounds) can play through it, so nothing is mixed into the music.
//!   See [`Hog`].
//! - **The file's sample rate**: cpal already switches the device clock to the track's rate when
//!   it opens a stream.
//! - **The DAC's best physical format**: the sample layout the hardware really runs at. We pick
//!   the one with the most bits at the track's rate (see [`use_best_physical_format`] and
//!   `physical_format.rs`), and afterwards read back what the card runs at
//!   ([`running_format`]). Audious hands macOS 32-bit float samples, which keep 24 bits exactly,
//!   so up to 24-bit files reach the DAC unchanged.
//! - **The DAC's own volume control**, if it has one, for the volume slider, so the samples
//!   aren't scaled (see [`DeviceVolume`]).
//!
//! Apple's Core Audio is a C library, so every call into it is `unsafe`: Rust can't check the
//! pointers we hand it. The calls all go through a few small helpers below ([`get_value`],
//! [`get_list`], [`set_value`]), each with a comment saying why it is used correctly.

use std::ffi::c_void;
use std::fmt;
use std::mem::{MaybeUninit, size_of};
use std::process::Command;
use std::ptr::{NonNull, null, null_mut};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait};
use objc2_core_audio::{
	AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectHasProperty,
	AudioObjectID, AudioObjectIsPropertySettable, AudioObjectPropertyAddress,
	AudioObjectSetPropertyData, AudioStreamRangedDescription, kAudioDevicePropertyDeviceUID,
	kAudioDevicePropertyHogMode, kAudioDevicePropertyMute, kAudioDevicePropertyNominalSampleRate,
	kAudioDevicePropertyStreams, kAudioDevicePropertyVolumeScalar, kAudioHardwarePropertyDevices,
	kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
	kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject,
	kAudioStreamPropertyAvailablePhysicalFormats, kAudioStreamPropertyPhysicalFormat,
};
use objc2_core_audio_types::{
	AudioStreamBasicDescription, kAudioFormatFlagIsFloat, kAudioFormatFlagIsNonMixable,
	kAudioFormatLinearPCM,
};
use objc2_core_foundation::{CFRetained, CFString};

use crate::error::{Error, Result};
use crate::physical_format::{self, PhysicalFormat};

/// The start of cpal's id for a Core Audio device; the rest is the device's UID.
const CPAL_PREFIX: &str = "coreaudio:";

/// How long a sound card gets to switch to a new physical format.
const FORMAT_SWITCH_WAIT: Duration = Duration::from_secs(1);

/// A Core Audio output device that exclusive mode can use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
	/// Core Audio's unique id for the device (its UID). Stays the same from one session to the
	/// next, so it is what the settings remember.
	pub uid: String,
	/// The device's name, e.g. `Schiit Unison USB`.
	pub name: String,
}

impl Card {
	/// The id cpal knows the device by (see [`crate::output::find_device`]).
	pub fn device_id(&self) -> String {
		format!("{CPAL_PREFIX}{}", self.uid)
	}

	/// The text that names this device in the settings and for [`resolve_card`].
	pub fn selector(&self) -> String {
		self.uid.clone()
	}

	/// This same device, after it was unplugged and plugged back in. Never settles for another
	/// one, unlike [`resolve_card`].
	pub fn find_again(&self) -> Result<Self> {
		cards()?
			.into_iter()
			.find(|c| c.uid == self.uid)
			.ok_or_else(|| Error::Device(format!("{} isn't connected", self.name)))
	}

	/// The name of the card's own volume control that the volume slider moves in exclusive
	/// mode, or `None` if it has none and the volume is turned down in software.
	pub fn volume_control(&self) -> Option<String> {
		let device = device_for_uid(&self.uid)?;
		(!volume_elements(device).is_empty()).then(|| "Volume".to_string())
	}
}

impl fmt::Display for Card {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(&self.name)
	}
}

/// All output devices, as cpal lists them.
pub fn cards() -> Result<Vec<Card>> {
	let devices = cpal::default_host()
		.output_devices()
		.map_err(|e| Error::Device(e.to_string()))?;
	Ok(devices
		.filter_map(|d| {
			let id = d.id().ok()?.to_string();
			let uid = id.strip_prefix(CPAL_PREFIX)?.to_string();
			let name = d
				.description()
				.map(|desc| desc.to_string())
				.unwrap_or_else(|_| uid.clone());
			Some(Card { uid, name })
		})
		.collect())
}

/// Find a card by its UID, or a case-insensitive part of its name or UID (`schiit`).
pub fn resolve_card(selector: &str) -> Result<Card> {
	let cards = cards()?;
	let sel = selector.trim();
	let lower = sel.to_lowercase();
	let found = cards.iter().find(|c| c.uid == sel).or_else(|| {
		cards.iter().find(|c| {
			c.name.to_lowercase().contains(&lower) || c.uid.to_lowercase().contains(&lower)
		})
	});
	found.cloned().ok_or_else(|| {
		let list: Vec<String> = cards.iter().map(|c| format!("  {}", c.name)).collect();
		Error::Device(format!(
			"no sound device matching '{sel}'. Available devices:\n{}",
			list.join("\n")
		))
	})
}

/// The UID in a cpal device id (`coreaudio:<uid>`), if it is a Core Audio one.
pub(crate) fn uid_of_device_id(id: &str) -> Option<&str> {
	id.strip_prefix(CPAL_PREFIX)
}

// ----- Hog mode -----

/// While alive, keeps every other app off the device (Core Audio's "hog mode"). Dropping it
/// puts the device's physical format back to how it was found and lets other apps use the
/// device again.
///
/// macOS ends hog mode by itself when our process ends, however it ends, so a crash can't
/// leave the device locked.
pub struct Hog {
	device: AudioObjectID,
	name: String,
	/// The device's output stream and its physical format when we took it, to put back.
	saved_format: Option<(AudioObjectID, AudioStreamBasicDescription)>,
}

impl Hog {
	/// Take hog mode on `card`. Fails if another app holds it.
	pub fn acquire(card: &Card) -> Result<Self> {
		let device = device_for_uid(&card.uid)
			.ok_or_else(|| Error::Device(format!("{card}: device not found")))?;
		let own = own_pid();
		match hog_owner(device) {
			Some(pid) if pid == own => {}
			Some(pid) => {
				return Err(Error::DeviceBusy {
					device: card.name.clone(),
					holder: Some(holder_text(pid)),
				});
			}
			None => {
				// Setting the property *toggles* hog mode: it takes it when nobody has it (and
				// gives it back when we have it). The value passed in is ignored.
				let mut pid = own;
				set_value(device, &address(kAudioDevicePropertyHogMode), &mut pid).map_err(
					|status| {
						Error::Device(format!(
							"{card}: taking exclusive access failed (Core Audio error {status})"
						))
					},
				)?;
				if hog_owner(device) != Some(own) {
					return Err(Error::Device(format!(
						"{card}: macOS didn't give Audious exclusive access"
					)));
				}
			}
		}
		log::info!("{card}: exclusive access (hog mode) taken");
		let saved_format = output_stream(device).and_then(|stream| {
			let format = get_value(stream, &address(kAudioStreamPropertyPhysicalFormat)).ok()?;
			Some((stream, format))
		});
		Ok(Self {
			device,
			name: card.name.clone(),
			saved_format,
		})
	}
}

impl Drop for Hog {
	fn drop(&mut self) {
		if let Some((stream, mut format)) = self.saved_format {
			let format_address = address(kAudioStreamPropertyPhysicalFormat);
			let now = get_value::<AudioStreamBasicDescription>(stream, &format_address).ok();
			if now.is_some_and(|now| !same_format(&now, &format))
				&& let Err(status) = set_value(stream, &format_address, &mut format)
			{
				log::warn!(
					"{}: putting its sample format back failed (Core Audio error {status})",
					self.name
				);
			}
		}
		if hog_owner(self.device) == Some(own_pid()) {
			// Toggles hog mode off again (see `acquire`).
			let mut pid = own_pid();
			match set_value(self.device, &address(kAudioDevicePropertyHogMode), &mut pid) {
				Ok(()) => log::info!("{}: exclusive access (hog mode) released", self.name),
				Err(status) => log::warn!(
					"{}: releasing exclusive access failed (Core Audio error {status})",
					self.name
				),
			}
		}
	}
}

/// The process holding hog mode on `device`, or `None` if every app may use it.
fn hog_owner(device: AudioObjectID) -> Option<i32> {
	let pid: i32 = get_value(device, &address(kAudioDevicePropertyHogMode)).ok()?;
	(pid != -1).then_some(pid)
}

/// The error naming the app that holds a device in hog mode: the device with the cpal id
/// `selected`, or any device if that is `None`. `None` if no other app holds it.
pub(crate) fn held_by_other(selected: Option<&str>) -> Option<Error> {
	cards()
		.ok()?
		.into_iter()
		.filter(|card| selected.is_none_or(|id| card.device_id() == id))
		.find_map(|card| {
			let pid = hog_owner(device_for_uid(&card.uid)?).filter(|&pid| pid != own_pid())?;
			Some(Error::DeviceBusy {
				device: card.name,
				holder: Some(holder_text(pid)),
			})
		})
}

/// How messages name the process `pid`: `Plex (process 42)`, or `process 42` if its name can't
/// be found.
fn holder_text(pid: i32) -> String {
	// `ps` comes with macOS. It prints the path of the process's program and nothing else.
	let path = Command::new("/bin/ps")
		.args(["-o", "comm=", "-p", &pid.to_string()])
		.output()
		.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
		.unwrap_or_default();
	match app_name(&path) {
		Some(name) => format!("{name} (process {pid})"),
		None => format!("process {pid}"),
	}
}

/// The app a program belongs to: `Plex` for `/Applications/Plex.app/Contents/MacOS/Plex`. For a
/// program outside an app, its file name.
fn app_name(path: &str) -> Option<&str> {
	path.split('/')
		.find_map(|part| part.strip_suffix(".app"))
		.or_else(|| path.rsplit('/').next())
		.filter(|name| !name.is_empty())
}

/// Our process id, as Core Audio's `pid_t` (an `i32`).
fn own_pid() -> i32 {
	// Process ids on macOS are at most 99 999, so this never falls back.
	i32::try_from(std::process::id()).unwrap_or(-1)
}

// ----- Physical format -----

/// Switch the device with this cpal id to its physical format with the most bits at `rate`
/// (see [`physical_format::pick_best`]). Call it after cpal has opened the stream, since cpal
/// sets a format of its own while opening. Failing leaves the device as it was, so it is only
/// logged; [`running_format`] then reports what it really runs at.
pub fn use_best_physical_format(device_id: &str, rate: u32, channels: u16) {
	let Some(stream) = uid_of_device_id(device_id)
		.and_then(device_for_uid)
		.and_then(output_stream)
	else {
		log::warn!("{device_id}: no output stream found; leaving its sample format alone");
		return;
	};
	let offered: Vec<AudioStreamRangedDescription> = get_list(
		stream,
		&address(kAudioStreamPropertyAvailablePhysicalFormats),
	)
	.unwrap_or_default();
	// Only plain PCM that Core Audio may mix. "Non-mixable" formats are for passing encoded
	// audio (like Dolby) through to a receiver.
	let usable: Vec<(PhysicalFormat, AudioStreamBasicDescription)> = offered
		.iter()
		.filter(|r| is_mixable_pcm(&r.mFormat))
		.map(|r| {
			let format = PhysicalFormat {
				min_rate: r.mSampleRateRange.mMinimum,
				max_rate: r.mSampleRateRange.mMaximum,
				..describe(&r.mFormat)
			};
			(format, r.mFormat)
		})
		.collect();
	let formats: Vec<PhysicalFormat> = usable.iter().map(|(f, _)| *f).collect();
	let Some(best) = physical_format::pick_best(&formats, rate, channels) else {
		log::warn!("{device_id}: no physical format at {rate} Hz; leaving it alone");
		return;
	};
	let mut wanted = usable[best].1;
	wanted.mSampleRate = f64::from(rate);

	let format_address = address(kAudioStreamPropertyPhysicalFormat);
	let current = get_value::<AudioStreamBasicDescription>(stream, &format_address).ok();
	if current.is_some_and(|c| same_format(&c, &wanted)) {
		return;
	}
	if let Err(status) = set_value(stream, &format_address, &mut wanted) {
		log::warn!("{device_id}: switching its sample format failed (Core Audio error {status})");
		return;
	}
	// The card switches a moment later; wait so the check after opening sees the new format.
	let deadline = Instant::now() + FORMAT_SWITCH_WAIT;
	while Instant::now() < deadline {
		let now = get_value::<AudioStreamBasicDescription>(stream, &format_address).ok();
		if now.is_some_and(|n| same_format(&n, &wanted)) {
			log::info!(
				"{device_id}: physical format now {}",
				describe_text(&wanted)
			);
			return;
		}
		std::thread::sleep(Duration::from_millis(10));
	}
	log::warn!("{device_id}: the sample format didn't switch in time");
}

/// What the device with this cpal id runs at right now: its clock rate and its physical format.
/// `None` if Core Audio can't tell us.
pub fn running_format(device_id: &str) -> Option<(f64, PhysicalFormat)> {
	let device = device_for_uid(uid_of_device_id(device_id)?)?;
	let rate: f64 = get_value(device, &address(kAudioDevicePropertyNominalSampleRate)).ok()?;
	let stream = output_stream(device)?;
	let format: AudioStreamBasicDescription =
		get_value(stream, &address(kAudioStreamPropertyPhysicalFormat)).ok()?;
	if !is_mixable_pcm(&format) {
		return None;
	}
	Some((rate, describe(&format)))
}

/// The parts of a Core Audio format description that `physical_format` looks at.
fn describe(format: &AudioStreamBasicDescription) -> PhysicalFormat {
	PhysicalFormat {
		min_rate: format.mSampleRate,
		max_rate: format.mSampleRate,
		channels: format.mChannelsPerFrame,
		bits: format.mBitsPerChannel,
		float: format.mFormatFlags & kAudioFormatFlagIsFloat != 0,
	}
}

/// A format for the log, e.g. `96000 Hz / 2 ch / 24-bit integer`.
fn describe_text(format: &AudioStreamBasicDescription) -> String {
	let kind = if format.mFormatFlags & kAudioFormatFlagIsFloat != 0 {
		"float"
	} else {
		"integer"
	};
	format!(
		"{} Hz / {} ch / {}-bit {kind}",
		format.mSampleRate, format.mChannelsPerFrame, format.mBitsPerChannel
	)
}

fn is_mixable_pcm(format: &AudioStreamBasicDescription) -> bool {
	format.mFormatID == kAudioFormatLinearPCM
		&& format.mFormatFlags & kAudioFormatFlagIsNonMixable == 0
}

/// Whether two formats are the same for our purposes: rate, channels, bits and kind.
fn same_format(a: &AudioStreamBasicDescription, b: &AudioStreamBasicDescription) -> bool {
	(a.mSampleRate - b.mSampleRate).abs() < 1.0
		&& a.mChannelsPerFrame == b.mChannelsPerFrame
		&& a.mBitsPerChannel == b.mBitsPerChannel
		&& a.mBytesPerFrame == b.mBytesPerFrame
		&& a.mFormatFlags == b.mFormatFlags
}

// ----- Volume -----

/// The device's own volume control, held for an exclusive-mode session. Dropping it puts the
/// control back to how it was found. Works like `hw_volume.rs` on Linux, but Core Audio's
/// volume is already a 0 to 1 scale that sounds even, as the menu bar's slider uses it.
///
/// Many devices also have a mute switch, separate from the level. While we hold the device in hog
/// mode nothing else can turn it off, not even the Mac's volume keys, so raising the volume here
/// has to.
pub struct DeviceVolume {
	device: AudioObjectID,
	/// The channels the control is on: `0` for one control over all of them, otherwise one
	/// per channel (`1`, `2`, ...).
	elements: Vec<u32>,
	/// The level of each element when we found it, to put back.
	saved: Vec<(u32, f32)>,
	/// The channels a mute switch is on (none if the device has no such switch), numbered as in
	/// `elements`, and whether each was muted when we found it, to put back.
	saved_mutes: Vec<(u32, bool)>,
}

impl DeviceVolume {
	/// The volume control of the device with this cpal id. `None` if it has none we can set
	/// (then the slider stays in software).
	pub fn open(device_id: &str) -> Option<Self> {
		let device = device_for_uid(uid_of_device_id(device_id)?)?;
		let elements = volume_elements(device);
		if elements.is_empty() {
			log::info!("{device_id}: no volume control; volume stays in software");
			return None;
		}
		let saved: Vec<(u32, f32)> = elements
			.iter()
			.filter_map(|&e| Some((e, get_value(device, &volume_address(e)).ok()?)))
			.collect();
		let saved_mutes = settable_elements(device, kAudioDevicePropertyMute)
			.into_iter()
			.filter_map(|e| Some((e, is_muted(device, e)?)))
			.collect();
		log::info!("{device_id}: volume slider drives the device's own volume");
		Some(Self {
			device,
			elements,
			saved,
			saved_mutes,
		})
	}

	/// The control's level now, from 0.0 to 1.0: 0.0 if the device is muted.
	pub fn level(&self) -> Option<f32> {
		if self.muted() {
			return Some(0.0);
		}
		let first = *self.elements.first()?;
		get_value(self.device, &volume_address(first)).ok()
	}

	/// Move the control to `volume` (0.0 to 1.0), unmuting the device if that is above 0. Returns
	/// the gain software still has to apply: none if the control took it, all of it if it failed.
	pub fn set(&self, volume: f32) -> f32 {
		let mut ok = self.set_level(volume);
		if volume > 0.0 && self.muted() {
			self.set_mutes(|_| false);
			// The level went first, so unmuting can't be louder than asked. Set it again in case
			// the device ignores its level while muted.
			ok = self.set_level(volume);
		}
		if ok { 1.0 } else { volume }
	}

	/// Whether any channel of the device is muted.
	fn muted(&self) -> bool {
		self.saved_mutes
			.iter()
			.any(|&(element, _)| is_muted(self.device, element) == Some(true))
	}

	/// Mute or unmute each channel, as `mute` says for whether it was muted when we found it.
	fn set_mutes(&self, mute: impl Fn(bool) -> bool) {
		for &(element, was_muted) in &self.saved_mutes {
			let mut value = u32::from(mute(was_muted));
			let mute_address = output_address(kAudioDevicePropertyMute, element);
			if let Err(status) = set_value(self.device, &mute_address, &mut value) {
				log::warn!("setting the device's mute failed (Core Audio error {status})");
			}
		}
	}

	/// Move every channel's level to `volume`. Returns whether that worked.
	fn set_level(&self, volume: f32) -> bool {
		let mut ok = true;
		for &element in &self.elements {
			let mut level = volume;
			if let Err(status) = set_value(self.device, &volume_address(element), &mut level) {
				log::warn!("setting the device volume failed (Core Audio error {status})");
				ok = false;
			}
		}
		ok
	}
}

impl Drop for DeviceVolume {
	fn drop(&mut self) {
		// Muting goes before the level and unmuting after it, so putting them back is never
		// louder than either was.
		self.set_mutes(|was_muted| was_muted || self.muted());
		for &(element, level) in &self.saved {
			let mut level = level;
			let _ = set_value(self.device, &volume_address(element), &mut level);
		}
		self.set_mutes(|was_muted| was_muted);
	}
}

/// The channels of `device` that have a volume we can set: the main control if there is one,
/// otherwise the left and right channels.
fn volume_elements(device: AudioObjectID) -> Vec<u32> {
	settable_elements(device, kAudioDevicePropertyVolumeScalar)
}

/// The channels of `device` whose output property `selector` we can set, as for
/// [`volume_elements`].
fn settable_elements(device: AudioObjectID, selector: u32) -> Vec<u32> {
	let can_set = |element: u32| settable(device, &output_address(selector, element));
	if can_set(kAudioObjectPropertyElementMain) {
		return vec![kAudioObjectPropertyElementMain];
	}
	[1, 2].into_iter().filter(|&e| can_set(e)).collect()
}

/// Whether channel `element` of `device` is muted, or `None` if it can't tell.
fn is_muted(device: AudioObjectID, element: u32) -> Option<bool> {
	let muted: u32 = get_value(device, &output_address(kAudioDevicePropertyMute, element)).ok()?;
	Some(muted != 0)
}

fn volume_address(element: u32) -> AudioObjectPropertyAddress {
	output_address(kAudioDevicePropertyVolumeScalar, element)
}

/// The address of an output property of one channel of a device.
fn output_address(selector: u32, element: u32) -> AudioObjectPropertyAddress {
	AudioObjectPropertyAddress {
		mSelector: selector,
		mScope: kAudioObjectPropertyScopeOutput,
		mElement: element,
	}
}

// ----- Finding devices -----

/// The Core Audio device with this UID.
fn device_for_uid(uid: &str) -> Option<AudioObjectID> {
	let devices: Vec<AudioObjectID> = get_list(
		kAudioObjectSystemObject as AudioObjectID,
		&address(kAudioHardwarePropertyDevices),
	)
	.ok()?;
	devices
		.into_iter()
		.find(|&d| device_uid(d).as_deref() == Some(uid))
}

/// A device's UID.
fn device_uid(device: AudioObjectID) -> Option<String> {
	let address = address(kAudioDevicePropertyDeviceUID);
	let mut uid: *mut CFString = null_mut();
	let mut size = size_of::<*mut CFString>() as u32;
	// SAFETY: for this property Core Audio writes one `CFStringRef` (a pointer), and `uid` is a
	// pointer-sized place for it; `size` says so. The other pointers come from references.
	let status = unsafe {
		AudioObjectGetPropertyData(
			device,
			NonNull::from(&address),
			0,
			null(),
			NonNull::from(&mut size),
			NonNull::from(&mut uid).cast::<c_void>(),
		)
	};
	if status != 0 {
		return None;
	}
	let uid = NonNull::new(uid)?;
	// SAFETY: Core Audio hands us a string we now own (Apple's "create rule"); `CFRetained`
	// takes over that ownership and releases the string when dropped.
	let uid = unsafe { CFRetained::from_raw(uid) };
	Some(uid.to_string())
}

/// The device's first output stream: where its physical format lives.
fn output_stream(device: AudioObjectID) -> Option<AudioObjectID> {
	let streams: Vec<AudioObjectID> = get_list(
		device,
		&AudioObjectPropertyAddress {
			mSelector: kAudioDevicePropertyStreams,
			mScope: kAudioObjectPropertyScopeOutput,
			mElement: kAudioObjectPropertyElementMain,
		},
	)
	.ok()?;
	streams.first().copied()
}

// ----- Core Audio property access -----

/// The address of a property of the object as a whole.
fn address(selector: u32) -> AudioObjectPropertyAddress {
	AudioObjectPropertyAddress {
		mSelector: selector,
		mScope: kAudioObjectPropertyScopeGlobal,
		mElement: kAudioObjectPropertyElementMain,
	}
}

/// Plain data that Core Audio reads and writes as raw bytes: numbers and C structs of numbers.
///
/// # Safety
///
/// Every bit pattern, including all zeros, must be a valid value of the type (true for these
/// numbers and for structs made only of them), so whatever Core Audio writes is a valid value.
unsafe trait Plain: Copy {}

// SAFETY: numbers, and C structs made only of numbers: any bytes are a valid value.
unsafe impl Plain for i32 {}
unsafe impl Plain for u32 {}
unsafe impl Plain for f32 {}
unsafe impl Plain for f64 {}
unsafe impl Plain for AudioStreamBasicDescription {}
unsafe impl Plain for AudioStreamRangedDescription {}

/// Read a property whose value is one `T`. The caller picks the `T` that Apple documents for
/// the property (e.g. `f64` for the sample rate). Returns Core Audio's error code on failure.
fn get_value<T: Plain>(
	object: AudioObjectID,
	address: &AudioObjectPropertyAddress,
) -> std::result::Result<T, i32> {
	let mut value = MaybeUninit::<T>::zeroed();
	let mut size = size_of::<T>() as u32;
	// SAFETY: `value` has room for `size` bytes, and Core Audio writes at most `size` bytes.
	// The other pointers come from references, so they are valid for the call.
	let status = unsafe {
		AudioObjectGetPropertyData(
			object,
			NonNull::from(address),
			0,
			null(),
			NonNull::from(&mut size),
			NonNull::from(&mut value).cast::<c_void>(),
		)
	};
	if status != 0 {
		return Err(status);
	}
	// SAFETY: `value` started as all zeros and Core Audio may have overwritten some of its
	// bytes; for a `Plain` type every byte pattern is a valid value.
	Ok(unsafe { value.assume_init() })
}

/// Read a property whose value is a list of `T` (e.g. the devices of the system).
fn get_list<T: Plain>(
	object: AudioObjectID,
	address: &AudioObjectPropertyAddress,
) -> std::result::Result<Vec<T>, i32> {
	let mut size = 0u32;
	// SAFETY: all pointers come from references, so they are valid for the call.
	let status = unsafe {
		AudioObjectGetPropertyDataSize(
			object,
			NonNull::from(address),
			0,
			null(),
			NonNull::from(&mut size),
		)
	};
	if status != 0 {
		return Err(status);
	}
	let count = size as usize / size_of::<T>();
	if count == 0 {
		return Ok(Vec::new());
	}
	// SAFETY: all zeros is a valid value of a `Plain` type.
	let zero: T = unsafe { MaybeUninit::<T>::zeroed().assume_init() };
	let mut list = vec![zero; count];
	let mut size = (count * size_of::<T>()) as u32;
	// SAFETY: `list` has room for `size` bytes, and Core Audio writes at most `size` bytes, each
	// forming valid `T`s since `T` is `Plain`. The other pointers come from references.
	let status = unsafe {
		AudioObjectGetPropertyData(
			object,
			NonNull::from(address),
			0,
			null(),
			NonNull::from(&mut size),
			NonNull::from(list.as_mut_slice()).cast::<c_void>(),
		)
	};
	if status != 0 {
		return Err(status);
	}
	// The list may have shrunk between the two calls (a device unplugged).
	list.truncate(size as usize / size_of::<T>());
	Ok(list)
}

/// Set a property whose value is one `T`. Takes `&mut` because Core Audio may write the
/// property's new value back into it (hog mode does).
fn set_value<T: Plain>(
	object: AudioObjectID,
	address: &AudioObjectPropertyAddress,
	value: &mut T,
) -> std::result::Result<(), i32> {
	// SAFETY: `value` holds `size_of::<T>()` bytes, which is the size we pass, and it is
	// writable for anything Core Audio writes back. The address comes from a reference.
	let status = unsafe {
		AudioObjectSetPropertyData(
			object,
			NonNull::from(address),
			0,
			null(),
			size_of::<T>() as u32,
			NonNull::from(value).cast::<c_void>(),
		)
	};
	if status == 0 { Ok(()) } else { Err(status) }
}

/// Whether the property exists and may be changed.
fn settable(object: AudioObjectID, address: &AudioObjectPropertyAddress) -> bool {
	// SAFETY: the address comes from a reference, so it is valid for the call.
	if !unsafe { AudioObjectHasProperty(object, NonNull::from(address)) } {
		return false;
	}
	let mut settable: u8 = 0;
	// SAFETY: Core Audio writes one `Boolean` (a byte) into `settable`; both pointers come from
	// references.
	let status = unsafe {
		AudioObjectIsPropertySettable(object, NonNull::from(address), NonNull::from(&mut settable))
	};
	status == 0 && settable != 0
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Changes the volume of a real device for a moment, but plays nothing. Name the device:
	/// `AUDIOUS_TEST_CARD=macbook cargo test -p audious-core --lib -- --ignored muted_device`
	#[test]
	#[ignore = "needs an output device with a mute switch, named in AUDIOUS_TEST_CARD"]
	fn raising_the_volume_unmutes_a_muted_device() {
		let Ok(selector) = std::env::var("AUDIOUS_TEST_CARD") else {
			eprintln!("skipping: set AUDIOUS_TEST_CARD");
			return;
		};
		let card = resolve_card(&selector).expect("the device");
		let hog = Hog::acquire(&card).expect("exclusive access");
		// Dropped last, so it puts everything back as it was before the test.
		let before = DeviceVolume::open(&card.device_id()).expect("a volume control");
		assert!(!before.saved_mutes.is_empty(), "no mute switch");
		before.set_mutes(|_| true);

		let volume = DeviceVolume::open(&card.device_id()).expect("a volume control");
		assert_eq!(volume.level(), Some(0.0), "muted counts as 0");
		assert_eq!(volume.set(0.25), 1.0, "software has nothing left to do");
		assert!(!volume.muted());
		let level = volume.level().expect("a level");
		assert!((level - 0.25).abs() < 0.05, "{level}");

		drop(volume);
		assert!(before.muted(), "muted again, as it was found");
		drop(before);
		drop(hog);
	}

	#[test]
	fn a_holder_is_named_after_its_app() {
		let plex = "/Applications/Plex.app/Contents/MacOS/Plex";
		assert_eq!(app_name(plex), Some("Plex"));
		let helper =
			"/Applications/Some Player.app/Contents/Frameworks/Helper.app/Contents/MacOS/Helper";
		assert_eq!(app_name(helper), Some("Some Player"));
		assert_eq!(app_name("/usr/local/bin/mpv"), Some("mpv"));
		assert_eq!(app_name(""), None);
	}
}
