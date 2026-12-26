/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! BMP screenshot provider (`screenshot_bmp.cpp`).

use crate::math::{align, clamp_u};
use crate::screenshot::{Draw, LineBuffer, Picture};
use crate::stdio::FileHandle;

/// `sizeof(BitmapFileHeader)` and `sizeof(BitmapInfoHeader)`.
const FILE_HEADER_SIZE: u32 = 14;
const INFO_HEADER_SIZE: u32 = 40;

/// Whether all of `data` was written.
fn write(f: &mut FileHandle, data: &[u8]) -> bool {
    f.write(data) == data.len()
}

/// `ScreenshotProvider_Bmp::MakeImage`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original aligns a uint"
)]
pub(crate) fn make_image(name: &[u8], draw: Draw<'_>, picture: &Picture) -> bool {
    let (w, mut h) = (picture.width, picture.height);
    let bpp = match picture.pixelformat {
        8 => 1,
        // 32bpp mode is saved as 24bpp BMP
        32 => 3,
        // Only implemented for 8bit and 32bit images so far
        _ => return false,
    }; // bytes per pixel

    let Some(mut file) = FileHandle::open(name, b"wb") else {
        return false;
    };

    // Each scanline must be aligned on a 32bit boundary
    let bytewidth = align(w.wrapping_mul(bpp) as usize, 4) as u32; // bytes per line in file

    // Size of palette. Only present for 8bpp mode
    let pal_size = if picture.pixelformat == 8 { 4 * 256 } else { 0 };

    // Setup the file header
    let off_bits = FILE_HEADER_SIZE + INFO_HEADER_SIZE + pal_size;
    let mut headers = Vec::with_capacity(off_bits as usize);
    headers.extend_from_slice(b"BM");
    headers.extend_from_slice(
        &off_bits
            .wrapping_add(bytewidth.wrapping_mul(h))
            .to_le_bytes(),
    );
    headers.extend_from_slice(&0_u32.to_le_bytes()); // reserved
    headers.extend_from_slice(&off_bits.to_le_bytes());

    // Setup the info header
    headers.extend_from_slice(&INFO_HEADER_SIZE.to_le_bytes());
    headers.extend_from_slice(&w.to_le_bytes());
    headers.extend_from_slice(&h.to_le_bytes());
    headers.extend_from_slice(&1_u16.to_le_bytes()); // planes
    headers.extend_from_slice(&(if bpp == 1 { 8_u16 } else { 24 }).to_le_bytes()); // bitcount
    // compression, sizeimage, xpels, ypels, clrused and clrimp
    headers.extend_from_slice(&[0; 6 * 4]);

    if picture.pixelformat == 8 {
        // Convert the palette to the windows format
        for colour in &picture.palette {
            headers.extend_from_slice(&[colour.b, colour.g, colour.r, 0]);
        }
    }

    // Write file header, info header and palette
    if !write(&mut file, &headers) {
        return false;
    }

    // Try to use 64k of memory, store between 16 and 128 lines
    let bytes_per_line = w.wrapping_mul(picture.pixelformat) / 8;
    let maxlines = clamp_u(65536 / bytes_per_line, 16, 128); // number of lines per iteration

    let mut buff = LineBuffer::new(w, maxlines, picture.pixelformat); // buffer which is rendered to
    let mut line = vec![0; bytewidth as usize]; // one line, stored to file

    // Start at the bottom, since bitmaps are stored bottom up
    while h != 0 {
        let n = h.min(maxlines);
        h -= n;

        // Render the pixels
        buff.draw(draw, h, w, n);

        // Write each line
        for i in (0..n).rev() {
            if picture.pixelformat == 8 {
                // Move to 'line', leave last few pixels in line zeroed
                line[..w as usize].copy_from_slice(buff.line(i));
            } else {
                // Convert from 'native' 32bpp to BMP-like 24bpp.
                for (dst, src) in line.as_chunks_mut::<3>().0.iter_mut().zip(buff.colours(i)) {
                    *dst = [src.b, src.g, src.r];
                }
            }
            // Write to file
            if !write(&mut file, &line) {
                return false;
            }
        }
    }

    true
}
