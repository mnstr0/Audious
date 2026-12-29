//! Turning DSD into ordinary samples (PCM).
//!
//! DSD is the format of Super Audio CDs. Where PCM stores a detailed number for each sample, DSD
//! stores a single bit, but millions of them a second: the more ones among the bits, the higher
//! the wave. Averaging many neighbouring bits therefore gives back the sound. The averaging is
//! done by a filter (a weight for every bit) that keeps what can be heard and removes the strong
//! noise DSD has far above that.
//!
//! The filter runs only where a sample is wanted: one for every 16 bits of standard DSD, which
//! gives 176.4 kHz. The bits come packed in bytes, and a byte has only 256 possible values, so
//! the sum for every value is worked out beforehand and a sample takes just a few additions.

use std::f64::consts::PI;

/// The filter's weights span this many samples of the output.
const FILTER_SPAN: usize = 32;
/// Where the filter has halved the sound, as a fraction of the output's sample rate: about
/// 35 kHz. 20 kHz comes through whole (within 0.04 dB), and nothing is left from 65 kHz on.
const CUTOFF: f64 = 0.2;
/// Eight DSD bits that are silence: as many ones as zeros. (All zeros is a wave held at its
/// lowest point, which would be heard as a click.)
pub(super) const SILENCE: u8 = 0x69;

/// The sample rate DSD of `dsd_rate` bits a second is converted to, or `None` if that isn't a
/// rate DSD comes in. It is 176.4 kHz, or 192 kHz for the rare DSD made from 48 kHz.
pub(super) fn pcm_rate(dsd_rate: u32) -> Option<u32> {
	[176_400, 192_000].into_iter().find(|&rate| {
		// 16 bits a sample is DSD64, the standard kind; 128 bits a sample is DSD512.
		dsd_rate.is_multiple_of(rate) && [16, 32, 64, 128].contains(&(dsd_rate / rate))
	})
}

/// The filter, for one rate of DSD.
pub(super) struct Converter {
	/// For each byte the filter covers, the weighted sum of its bits for all values of the byte.
	tables: Vec<[f32; 256]>,
	/// How many bytes of DSD make one sample.
	pub(super) bytes_per_sample: usize,
}

impl Converter {
	/// `dsd_rate` must be a rate that [`pcm_rate`] turns into `pcm_rate`.
	pub(super) fn new(dsd_rate: u32, pcm_rate: u32) -> Self {
		let bits_per_sample = (dsd_rate / pcm_rate) as usize;
		let weights = filter_weights(bits_per_sample);
		Self {
			tables: weights.as_chunks().0.iter().map(byte_sums).collect(),
			bytes_per_sample: bits_per_sample / 8,
		}
	}

	/// How many bytes the filter covers. Half of them are before the sample and half after it.
	pub(super) fn window(&self) -> usize {
		self.tables.len()
	}

	/// One sample, from the [`Converter::window`] bytes around it. The first bit in time is the
	/// lowest bit of the first byte.
	pub(super) fn sample(&self, bytes: &[u8]) -> f32 {
		let sums = bytes.iter().zip(&self.tables);
		sums.map(|(&byte, table)| table[usize::from(byte)]).sum()
	}
}

/// For all 256 values of a byte: the sum of the 8 `weights`, added for a one and taken away for
/// a zero.
fn byte_sums(weights: &[f64; 8]) -> [f32; 256] {
	std::array::from_fn(|byte| {
		let signed = weights.iter().enumerate().map(|(bit, weight)| {
			if byte >> bit & 1 == 1 {
				*weight
			} else {
				-weight
			}
		});
		signed.sum::<f64>() as f32
	})
}

/// The weights of a low-pass filter for DSD with `bits_per_sample` bits for each sample of the
/// output: a "sinc" wave, which cuts off at [`CUTOFF`], faded out towards both ends with a Blackman-Harris window. Together they are
/// 1, so the level stays the same.
fn filter_weights(bits_per_sample: usize) -> Vec<f64> {
	let count = bits_per_sample * FILTER_SPAN;
	let cutoff = CUTOFF / bits_per_sample as f64;
	let last = count as f64 - 1.0;
	let mut weights: Vec<f64> = (0..count)
		.map(|i| {
			// Never 0, as the middle of an even number of weights is between two of them.
			let from_middle = i as f64 - last / 2.0;
			let sinc = (2.0 * PI * cutoff * from_middle).sin() / (PI * from_middle);
			let turn = 2.0 * PI * i as f64 / last;
			let window = 0.35875 - 0.48829 * turn.cos() + 0.14128 * (2.0 * turn).cos()
				- 0.01168 * (3.0 * turn).cos();
			sinc * window
		})
		.collect();
	let total: f64 = weights.iter().sum();
	weights.iter_mut().for_each(|weight| *weight /= total);
	weights
}

#[cfg(test)]
mod tests {
	use super::*;

	/// How much the filter for `dsd_rate` changes the level at `frequency`, in dB.
	fn level_change_db(dsd_rate: u32, frequency: f64) -> f64 {
		let bits = (dsd_rate / pcm_rate(dsd_rate).expect("a DSD rate")) as usize;
		let rate = f64::from(dsd_rate);
		let (mut across, mut up) = (0.0, 0.0);
		for (i, weight) in filter_weights(bits).iter().enumerate() {
			let angle = 2.0 * PI * frequency / rate * i as f64;
			across += weight * angle.cos();
			up += weight * angle.sin();
		}
		20.0 * f64::hypot(across, up).log10()
	}

	#[test]
	fn knows_the_dsd_rates() {
		for times in [64, 128, 256, 512] {
			assert_eq!(pcm_rate(44_100 * times), Some(176_400));
			assert_eq!(pcm_rate(48_000 * times), Some(192_000));
		}
		for rate in [0, 44_100, 176_400, 2_822_401, u32::MAX] {
			assert_eq!(pcm_rate(rate), None, "{rate}");
		}
	}

	#[test]
	fn keeps_the_music_and_removes_the_noise() {
		for rate in [2_822_400, 5_644_800, 11_289_600, 22_579_200, 3_072_000] {
			for frequency in [20.0, 1000.0, 20_000.0] {
				let change = level_change_db(rate, frequency);
				assert!(change.abs() < 0.05, "{frequency} Hz of {rate}: {change} dB");
			}
			// From half the new rate on, noise would fold back into the music.
			for frequency in (88_200..1_400_000).step_by(5_000) {
				let change = level_change_db(rate, f64::from(frequency));
				assert!(change < -110.0, "{frequency} Hz of {rate}: {change} dB");
			}
		}
	}

	#[test]
	fn all_ones_is_full_scale_and_silence_is_silent() {
		let converter = Converter::new(2_822_400, 176_400);
		let sample = |byte| converter.sample(&vec![byte; converter.window()]);
		assert!((sample(0xFF) - 1.0).abs() < 1e-5);
		assert!((sample(0x00) + 1.0).abs() < 1e-5);
		assert!(sample(SILENCE).abs() < 1e-5);
	}
}
