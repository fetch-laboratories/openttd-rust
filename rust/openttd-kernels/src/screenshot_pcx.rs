/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! PCX screenshots provider (`screenshot_pcx.cpp`).

use crate::debug::debug;
use crate::math::clamp_u;
use crate::screenshot::{Draw, LineBuffer, Picture};
use crate::stdio::FileHandle;

/// `sizeof(PcxHeader)`.
const HEADER_SIZE: usize = 128;

/// The header of a file of 8 bits a pixel, `PcxHeader`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's uint sizes stored as uint16_t"
)]
fn header(w: u32, h: u32) -> [u8; HEADER_SIZE] {
    let mut pcx = [0; HEADER_SIZE];
    // manufacturer, version, rle and bpp
    pcx[..4].copy_from_slice(&[10, 5, 1, 8]);
    let words = [
        (8, w.wrapping_sub(1)),  // xmax
        (10, h.wrapping_sub(1)), // ymax
        (12, 320),               // hdpi
        (14, 320),               // vdpi
        (66, w),                 // pitch
        (68, 1),                 // cpal
        (70, w),                 // width
        (72, h),                 // height
    ];
    pcx[65] = 1; // planes
    for (at, value) in words {
        pcx[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
    }
    pcx
}

/// Compress a line of pixels, which is not empty.
fn compress(pixels: &[u8], out: &mut Vec<u8>) {
    let mut store = |runchar: u8, runcount: u8| {
        if runcount > 1 || runchar & 0xC0 == 0xC0 {
            out.push(0xC0 | runcount);
        }
        out.push(runchar);
    };
    let mut runchar = pixels[0];
    let mut runcount = 1;

    // for each pixel...
    for &ch in &pixels[1..] {
        if ch != runchar || runcount >= 0x3F {
            store(runchar, runcount);
            runcount = 0;
            runchar = ch;
        }
        runcount += 1;
    }

    // write remaining bytes..
    store(runchar, runcount);
}

/// `ScreenshotProvider_Pcx::MakeImage`.
pub(crate) fn make_image(name: &[u8], draw: Draw<'_>, picture: &Picture) -> bool {
    let (w, h) = (picture.width, picture.height);
    if picture.pixelformat == 32 {
        debug!(
            misc,
            0, "Can't convert a 32bpp screenshot to PCX format. Please pick another format."
        );
        return false;
    }
    if picture.pixelformat != 8 || w == 0 {
        return false;
    }

    let Some(mut file) = FileHandle::open(name, b"wb") else {
        return false;
    };
    let mut write = |data: &[u8]| file.write(data) == data.len();

    // write pcx header
    if !write(&header(w, h)) {
        return false;
    }

    // use by default 64k temp memory
    let maxlines = clamp_u(65536 / w, 16, 128);

    // now generate the bitmap bits
    let mut buff = LineBuffer::new(w, maxlines, 8); // by default generate 128 lines at a time.
    let mut compressed = Vec::with_capacity(2 * w as usize);

    let mut y = 0;
    while y != h {
        // determine # lines to write
        let n = (h - y).min(maxlines);

        // render the pixels into the buffer
        buff.draw(draw, y, w, n);
        y += n;

        // write them to pcx
        for i in 0..n {
            compressed.clear();
            compress(buff.line(i), &mut compressed);
            if !write(&compressed) {
                return false;
            }
        }
    }

    // write 8-bit colour palette
    let colours = picture.palette.map(|colour| [colour.r, colour.g, colour.b]);
    write(&[12]) && write(colours.as_flattened())
}

#[cfg(test)]
mod tests {
    use super::compress;

    /// Runs end at 63 pixels, and a single pixel that looks like a count has one of its own.
    #[test]
    fn runs_are_cut_at_63_and_high_pixels_are_counted() {
        let mut out = Vec::new();
        let mut line = vec![7; 64];
        line.extend([0xC0, 1, 2, 2]);
        compress(&line, &mut out);
        assert_eq!(out, [0xFF, 7, 7, 0xC1, 0xC0, 1, 0xC2, 2]);
    }
}
