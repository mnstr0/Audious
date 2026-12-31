//! What the maps need done to pictures: reading, blurring, shrinking and filling in shapes.
//!
//! The maps were first made with Pillow, Python's picture library. The functions here work the
//! same way, down to the rounding, so the maps stay as they are when they are made again. The
//! `image` crate's own blurring and shrinking round differently. The methods are Pillow's
//! (`BoxBlur.c`, `Draw.c` and `Resample.c`), used under its licence:
//!
//! Copyright © 1997-2011 by Secret Labs AB
//! Copyright © 1995-2011 by Fredrik Lundh and contributors
//! Copyright © 2010 by Jeffrey 'Alex' Clark and contributors
//!
//! By obtaining, using, and/or copying this software and/or its associated documentation, you
//! agree that you have read, understood, and will comply with the following terms and
//! conditions:
//!
//! Permission to use, copy, modify and distribute this software and its documentation for any
//! purpose and without fee is hereby granted, provided that the above copyright notice appears
//! in all copies, and that both that copyright notice and this permission notice appear in
//! supporting documentation, and that the name of Secret Labs AB or the author not be used in
//! advertising or publicity pertaining to distribution of the software without specific, written
//! prior permission.
//!
//! SECRET LABS AB AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE,
//! INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL SECRET
//! LABS AB OR THE AUTHOR BE LIABLE FOR ANY SPECIAL, INDIRECT OR CONSEQUENTIAL DAMAGES OR ANY
//! DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF
//! CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE
//! OR PERFORMANCE OF THIS SOFTWARE.

use image::RgbImage;

/// A picture in greys: a byte (0 is black, 255 white) for each pixel, row by row from the top.
#[derive(Clone)]
pub struct Grey {
	pub width: usize,
	pub height: usize,
	pub pixels: Vec<u8>,
}

impl Grey {
	/// A black picture.
	pub fn new(width: usize, height: usize) -> Self {
		Self {
			width,
			height,
			pixels: vec![0; width * height],
		}
	}

	/// The picture with its rows as columns.
	fn turned(&self) -> Self {
		let mut turned = Self::new(self.height, self.width);
		for (y, row) in self.pixels.chunks_exact(self.width).enumerate() {
			for (x, &pixel) in row.iter().enumerate() {
				turned.pixels[x * self.height + y] = pixel;
			}
		}
		turned
	}
}

/// Read a JPEG, PNG or TIFF picture.
pub fn open_colors(data: &[u8]) -> Result<RgbImage, String> {
	image::load_from_memory(data)
		.map(|picture| picture.into_rgb8())
		.map_err(|e| format!("can't read the picture: {e}"))
}

/// The picture in greys. Green counts for most, as the eye sees it brightest.
pub fn grey_from_colors(picture: &RgbImage) -> Grey {
	let grey = |pixel: &image::Rgb<u8>| {
		let [red, green, blue] = pixel.0.map(u32::from);
		// Shares of 65,536, plus a half to round.
		((red * 19_595 + green * 38_470 + blue * 7_471 + 32_768) >> 16) as u8
	};
	Grey {
		width: picture.width() as usize,
		height: picture.height() as usize,
		pixels: picture.pixels().map(grey).collect(),
	}
}

/// The picture blurred by `sigma` pixels (a "Gaussian" blur, made of three box blurs).
pub fn gaussian_blurred(picture: &Grey, sigma: f32) -> Grey {
	const PASSES: usize = 3;
	// The size of box that gives this much blur, from "Theoretical Foundations of Gaussian
	// Convolution by Extended Box Filtering" (Gwosdek and others, 2011).
	let variance = sigma * sigma / PASSES as f32;
	let length = (12.0 * f64::from(variance) + 1.0).sqrt() as f32;
	let whole = ((f64::from(length) - 1.0) / 2.0).floor() as f32;
	let mut part = (2.0 * whole + 1.0) * (whole * (whole + 1.0) - 3.0 * variance);
	part /= 6.0 * (variance - (whole + 1.0) * (whole + 1.0));
	box_blurred(picture, whole + part, PASSES)
}

/// The picture with each pixel the average of those up to `radius` away, across and down, done
/// `passes` times. The pixels at the edge count as going on outside the picture.
pub fn box_blurred(picture: &Grey, radius: f32, passes: usize) -> Grey {
	let mut blurred = picture.clone();
	// Across first, then down, by turning the picture on its side and back.
	for _ in 0..2 {
		for row in blurred.pixels.chunks_exact_mut(blurred.width) {
			for _ in 0..passes {
				blur_row(row, radius);
			}
		}
		blurred = blurred.turned();
	}
	blurred
}

/// Replace each pixel of a row by the average of those up to `radius` away.
fn blur_row(row: &mut [u8], radius: f32) {
	let old = row.to_vec();
	let last = old.len() as isize - 1;
	let at = |place: isize| u32::from(old[place.clamp(0, last) as usize]);
	// The pixels wholly within the radius count fully (`share`), and the next one each way only
	// partly (`far_share`). The shares are counted in 16,777,216ths (2 to the 24th).
	let whole = radius as isize;
	let share = ((1 << 24) as f32 / (radius * 2.0 + 1.0)) as u32;
	let far_share = ((1 << 24) - (whole as u32 * 2 + 1) * share) / 2;
	let mut sum: u32 = (-whole..=whole).map(at).sum();
	for (x, pixel) in row.iter_mut().enumerate() {
		let x = x as isize;
		let far = at(x - whole - 1) + at(x + whole + 1);
		*pixel = ((sum * share + far * far_share + (1 << 23)) >> 24) as u8;
		sum = sum + at(x + whole + 1) - at(x - whole);
	}
}

/// The picture with each pixel the brightest of those up to `radius` away, across and down.
pub fn widened(picture: &Grey, radius: usize) -> Grey {
	let mut wide = picture.clone();
	for _ in 0..2 {
		let old = wide.pixels.clone();
		for (y, row) in wide.pixels.chunks_exact_mut(wide.width).enumerate() {
			let old = &old[y * wide.width..][..wide.width];
			for (x, pixel) in row.iter_mut().enumerate() {
				let near = &old[x.saturating_sub(radius)..(x + radius + 1).min(old.len())];
				*pixel = near.iter().copied().max().unwrap_or(0);
			}
		}
		wide = wide.turned();
	}
	wide
}

/// The picture made smaller, each pixel the average of those it takes the place of.
pub fn shrunk(picture: &RgbImage, width: u32, height: u32) -> RgbImage {
	let across = shares(picture.width(), width);
	let narrow = RgbImage::from_fn(width, picture.height(), |x, y| {
		mixed(&across[x as usize], |from| picture.get_pixel(from, y))
	});
	let down = shares(picture.height(), height);
	RgbImage::from_fn(width, height, |x, y| {
		mixed(&down[y as usize], |from| narrow.get_pixel(x, from))
	})
}

/// The pixels that make up a new one: the first one's place, and how much each counts, in
/// 4,194,304ths (2 to the 22nd).
struct Share {
	first: u32,
	each: Vec<i32>,
}

/// How to make `new` pixels in a row from `old` ones: the share for each.
fn shares(old: u32, new: u32) -> Vec<Share> {
	let scale = f64::from(old) / f64::from(new);
	let reach = 0.5 * scale;
	(0..new)
		.map(|place| {
			let centre = (f64::from(place) + 0.5) * scale;
			let first = (centre - reach + 0.5) as u32;
			let end = ((centre + reach + 0.5) as u32).min(old);
			// A pixel counts if its middle is in the space the new one takes up.
			let counts: Vec<bool> = (first..end)
				.map(|from| {
					let off = (f64::from(from) - centre + 0.5) * (1.0 / scale);
					off > -0.5 && off <= 0.5
				})
				.collect();
			let share = 1.0 / counts.iter().filter(|&&counts| counts).count() as f64;
			let whole = (0.5 + share * f64::from(1 << 22)) as i32;
			let each = counts.iter().map(|&counts| i32::from(counts) * whole);
			Share {
				first,
				each: each.collect(),
			}
		})
		.collect()
}

/// The color made of these shares of the pixels that `pixel` gives.
fn mixed<'a>(share: &Share, pixel: impl Fn(u32) -> &'a image::Rgb<u8>) -> image::Rgb<u8> {
	let mut sums = [1 << 21; 3];
	for (from, part) in (share.first..).zip(&share.each) {
		for (sum, value) in sums.iter_mut().zip(pixel(from).0) {
			*sum += i32::from(value) * part;
		}
	}
	image::Rgb(sums.map(|sum| (sum >> 22).clamp(0, 255) as u8))
}

/// One side of a shape being filled in. Its ends are whole pixels.
struct Side {
	start: (i32, i32),
	/// Its highest and lowest rows.
	top: i32,
	bottom: i32,
	/// How far it moves to the right for each row down.
	slope: f32,
}

impl Side {
	fn new(start: (i32, i32), end: (i32, i32)) -> Self {
		Self {
			start,
			top: start.1.min(end.1),
			bottom: start.1.max(end.1),
			slope: (end.0 - start.0) as f32 / (end.1 - start.1) as f32,
		}
	}

	/// Where it is on row `y`.
	fn at(&self, y: i32) -> f32 {
		(y - self.start.1) as f32 * self.slope + self.start.0 as f32
	}

	fn reaches(&self, y: i32) -> bool {
		(self.top..=self.bottom).contains(&y)
	}

	/// Whether it has a sloping end on row `y`.
	fn ends_on(&self, y: i32) -> bool {
		(y == self.top || y == self.bottom) && self.slope != 0.0
	}
}

/// Fill in the closed shape with these corners in white, its edges included.
pub fn fill_shape(picture: &mut Grey, corners: &[(f64, f64)]) {
	let corners: Vec<(i32, i32)> = corners.iter().map(|&(x, y)| (x as i32, y as i32)).collect();
	let mut sides = Vec::new();
	for (k, &start) in corners.iter().enumerate() {
		let end = corners[(k + 1) % corners.len()];
		if start.1 == end.1 {
			fill_row(picture, start.1, start.0.min(end.0), start.0.max(end.0));
		} else {
			sides.push(Side::new(start, end));
		}
	}
	let last = corners.iter().map(|corner| corner.1).max().unwrap_or(-1);
	for y in 0..=last.min(picture.height as i32) {
		// Going along the row, the shape starts at one crossing and stops at the next.
		for pair in crossings(&sides, y, last).as_chunks::<2>().0 {
			let from = (f64::from(pair[0]) + 0.5).floor() as i32;
			let to = (f64::from(pair[1]) - 0.5).ceil() as i32;
			fill_row(picture, y, from, to);
		}
	}
}

/// Fill in a row from `from` to `to`, as much of it as is in the picture.
fn fill_row(picture: &mut Grey, y: i32, from: i32, to: i32) {
	let to = to.min(picture.width as i32 - 1);
	if (0..picture.height as i32).contains(&y) && from.max(0) <= to {
		let row = y as usize * picture.width;
		picture.pixels[row + from.max(0) as usize..=row + to as usize].fill(255);
	}
}

/// Where the sides of a shape cross row `y`, from left to right. `last` is its lowest row.
fn crossings(sides: &[Side], y: i32, last: i32) -> Vec<f32> {
	let mut found = Vec::new();
	for (k, side) in sides.iter().enumerate() {
		if !side.reaches(y) {
			continue;
		}
		let here = side.at(y);
		if y == side.bottom && y < last {
			// The side stops here, so it counts twice, as going in and out again.
			found.extend([here, here]);
		} else if side.ends_on(y) {
			found.push(joined_corner(side, &sides[..k], y));
		} else {
			found.push(here);
		}
	}
	found.sort_by(f32::total_cmp);
	found
}

/// Where to cross row `y` at the end of `side`. If it makes a flat, sharp corner with one of the
/// `others`, that is nearer to the next row's crossings, so the point isn't cut off from them.
fn joined_corner(side: &Side, others: &[Side], y: i32) -> f32 {
	let here = side.at(y);
	let next = if y == side.bottom { y - 1 } else { y + 1 };
	let joined = others.iter().find(|other| {
		other.ends_on(y) && here.round() == other.at(y).round() && other.reaches(next)
	});
	let Some(other) = joined else {
		return here;
	};
	let (one, two) = (side.at(next), other.at(next));
	if here > one + 1.0 && here > two + 1.0 {
		one.max(two).round() + 1.0
	} else if here < one - 1.0 && here < two - 1.0 {
		one.min(two).round() - 1.0
	} else {
		here
	}
}
