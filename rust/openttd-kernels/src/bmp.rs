/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Read support for bmps (`bmp.h`, `bmp.cpp`).

use crate::bitmath_func::{gb, gb_u8};
use crate::random_access_file_type::RandomAccessFile;
use crate::stdio::SEEK_SET;

/// `BmpInfo::compression`: the pixels are stored as they are.
const UNCOMPRESSED: u32 = 0;
/// 8-bit RLE.
const RLE8: u32 = 1;
/// 4-bit RLE.
const RLE4: u32 = 2;

/// `BmpInfo`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BmpInfo {
    /// offset of bitmap data from .bmp file beginning
    pub(crate) offset: usize,
    /// bitmap width
    pub(crate) width: u32,
    /// bitmap height
    pub(crate) height: u32,
    /// true if OS/2 1.x or windows 2.x bitmap
    pub(crate) os2_bmp: bool,
    /// bits per pixel
    pub(crate) bpp: u16,
    /// compression method (0 = none, 1 = 8-bit RLE, 2 = 4-bit RLE)
    pub(crate) compression: u32,
    /// number of colours in palette
    pub(crate) palette_size: u32,
}

/// The padding of a line, `GB(4 - bytes, 0, 2)`, which the original counts from whole bytes.
const fn padding(bytes: u32) -> usize {
    gb(4_u32.wrapping_sub(bytes), 0, 2) as usize
}

/// The lines of a bitmap as they are stored, from the last one up. The width is not 0.
fn lines(bitmap: &mut [u8], bytes: usize) -> impl Iterator<Item = &mut [u8]> {
    bitmap.chunks_exact_mut(bytes).rev()
}

/// Reads a 1 bpp uncompressed bitmap.
/// The bitmap is converted to a 8 bpp bitmap.
fn bmp_read1(file: &mut RandomAccessFile, info: &BmpInfo, bitmap: &mut [u8]) -> bool {
    let pad = padding(info.width / 8);
    for pixel_row in lines(bitmap, info.width as usize) {
        for pixels in pixel_row.chunks_mut(8) {
            if file.at_end_of_file() {
                return false; // the file is shorter than expected
            }
            let b = file.read_byte();
            for (pixel, i) in pixels.iter_mut().zip((0..8).rev()) {
                *pixel = gb_u8(b, i, 1);
            }
        }
        // Padding for 32 bit align
        file.skip_bytes(pad);
    }
    true
}

/// Reads a 4 bpp uncompressed bitmap.
/// The bitmap is converted to a 8 bpp bitmap.
fn bmp_read4(file: &mut RandomAccessFile, info: &BmpInfo, bitmap: &mut [u8]) -> bool {
    let pad = padding(info.width / 2);
    for pixel_row in lines(bitmap, info.width as usize) {
        for pixels in pixel_row.chunks_mut(2) {
            if file.at_end_of_file() {
                return false; // the file is shorter than expected
            }
            let b = file.read_byte();
            for (pixel, half) in pixels.iter_mut().zip([gb_u8(b, 4, 4), gb_u8(b, 0, 4)]) {
                *pixel = half;
            }
        }
        // Padding for 32 bit align
        file.skip_bytes(pad);
    }
    true
}

/// Reads a 8 bpp bitmap.
fn bmp_read8(file: &mut RandomAccessFile, info: &BmpInfo, bitmap: &mut [u8]) -> bool {
    let pad = padding(info.width);
    for pixel_row in lines(bitmap, info.width as usize) {
        if file.at_end_of_file() {
            return false; // the file is shorter than expected
        }
        for pixel in pixel_row {
            *pixel = file.read_byte();
        }
        // Padding for 32 bit align
        file.skip_bytes(pad);
    }
    true
}

/// Reads a 24 bpp uncompressed bitmap.
fn bmp_read24(file: &mut RandomAccessFile, info: &BmpInfo, bitmap: &mut [u8]) -> bool {
    let pad = padding(info.width.wrapping_mul(3));
    for pixel_row in lines(bitmap, info.width as usize * 3) {
        for pixel in pixel_row.as_chunks_mut::<3>().0 {
            if file.at_end_of_file() {
                return false; // the file is shorter than expected
            }
            // The file has blue, green and red.
            for channel in pixel.iter_mut().rev() {
                *channel = file.read_byte();
            }
        }
        // Padding for 32 bit align
        file.skip_bytes(pad);
    }
    true
}

/// The place in a compressed bitmap at which the next pixel goes.
struct Cursor<'a> {
    bitmap: &'a mut [u8],
    width: u32,
    x: u32,
    y: u32,
}

/// What an escape without pixels of its own leads to.
enum Escape {
    /// The bitmap goes on.
    Next,
    /// The bitmap is complete.
    End,
    /// The bitmap is damaged.
    Damaged,
    /// So many pixels follow as they are.
    Pixels(u8),
}

impl<'a> Cursor<'a> {
    fn new(info: &BmpInfo, bitmap: &'a mut [u8]) -> Self {
        Self {
            bitmap,
            width: info.width,
            x: 0,
            y: info.height - 1,
        }
    }

    /// Whether pixels are missing.
    fn is_unfinished(&self) -> bool {
        self.y != 0 || self.x < self.width
    }

    /// Whether the line has no more room.
    fn line_is_full(&self) -> bool {
        self.x >= self.width
    }

    /// Store a pixel on a line that is not full.
    fn put(&mut self, pixel: u8) {
        self.bitmap[self.y as usize * self.width as usize + self.x as usize] = pixel;
        self.x += 1;
    }

    /// Follow the escape `c`.
    fn escape(&mut self, file: &mut RandomAccessFile, c: u8) -> Escape {
        match c {
            // end of line
            0 => {
                self.x = 0;
                if self.y == 0 {
                    return Escape::Damaged;
                }
                self.y -= 1;
                Escape::Next
            }
            // end of bitmap
            1 => Escape::End,
            // delta
            2 => {
                if file.at_end_of_file() {
                    return Escape::Damaged;
                }
                let dx = u32::from(file.read_byte());
                let dy = u32::from(file.read_byte());

                // Check for over- and underflow.
                if self.x + dx >= self.width || dy > self.y {
                    return Escape::Damaged;
                }

                self.x += dx;
                self.y -= dy;
                Escape::Next
            }
            // uncompressed
            _ => Escape::Pixels(c),
        }
    }
}

/// Reads a 4-bit RLE compressed bitmap.
/// The bitmap is converted to a 8 bpp bitmap.
fn bmp_read4_rle(file: &mut RandomAccessFile, info: &BmpInfo, bitmap: &mut [u8]) -> bool {
    let mut cursor = Cursor::new(info, bitmap);
    while cursor.is_unfinished() {
        if file.at_end_of_file() {
            return false; // the file is shorter than expected
        }

        let n = file.read_byte();
        let c = file.read_byte();
        if n != 0 {
            // Apparently it is common to encounter BMPs where the count of
            // pixels to be written is higher than the remaining line width.
            // Ignore the superfluous pixels instead of reporting an error.
            for i in 0..n {
                if cursor.line_is_full() {
                    break;
                }
                cursor.put(gb_u8(c, if i % 2 == 0 { 4 } else { 0 }, 4));
            }
            continue;
        }
        let count = match cursor.escape(file, c) {
            Escape::Next => continue,
            Escape::End => return true,
            Escape::Damaged => return false,
            Escape::Pixels(count) => count,
        };
        let mut b = 0;
        for i in 0..count {
            // The original looks for the end of the file only before it reads a byte.
            if i % 2 == 0 && file.at_end_of_file() || cursor.line_is_full() {
                return false;
            }
            if i % 2 == 0 {
                b = file.read_byte();
                cursor.put(gb_u8(b, 4, 4));
            } else {
                cursor.put(gb_u8(b, 0, 4));
            }
        }
        // Padding for 16 bit align
        file.skip_bytes(usize::from(count).div_ceil(2) % 2);
    }
    true
}

/// Reads a 8-bit RLE compressed bpp bitmap.
fn bmp_read8_rle(file: &mut RandomAccessFile, info: &BmpInfo, bitmap: &mut [u8]) -> bool {
    let mut cursor = Cursor::new(info, bitmap);
    while cursor.is_unfinished() {
        if file.at_end_of_file() {
            return false; // the file is shorter than expected
        }

        let n = file.read_byte();
        let c = file.read_byte();
        if n != 0 {
            // Apparently it is common to encounter BMPs where the count of
            // pixels to be written is higher than the remaining line width.
            // Ignore the superfluous pixels instead of reporting an error.
            for _ in 0..n {
                if cursor.line_is_full() {
                    break;
                }
                cursor.put(c);
            }
            continue;
        }
        let count = match cursor.escape(file, c) {
            Escape::Next => continue,
            Escape::End => return true,
            Escape::Damaged => return false,
            Escape::Pixels(count) => count,
        };
        for _ in 0..count {
            if file.at_end_of_file() || cursor.line_is_full() {
                return false;
            }
            cursor.put(file.read_byte());
        }
        // Padding for 16 bit align
        file.skip_bytes(usize::from(count % 2));
    }
    true
}

/// `BmpReadHeader`: reads bitmap headers, and palette (if any), as red, green and blue; `None`
/// where the bitmap is damaged or of an unsupported kind.
pub(crate) fn bmp_read_header(file: &mut RandomAccessFile) -> Option<(BmpInfo, Vec<[u8; 3]>)> {
    let mut info = BmpInfo::default();
    let mut palette = Vec::new();

    // Reading BMP header
    if file.read_word() != 0x4D42 {
        return None; // signature should be 'BM'
    }
    file.skip_bytes(8); // skip file size and reserved
    info.offset = (file.read_dword() as usize).wrapping_add(file.start_pos);

    // Reading info header
    let mut header_size = file.read_dword();
    if header_size < 12 {
        return None; // info header should be at least 12 bytes long
    }

    info.os2_bmp = header_size == 12; // OS/2 1.x or windows 2.x info header is 12 bytes long

    if info.os2_bmp {
        info.width = u32::from(file.read_word());
        info.height = u32::from(file.read_word());
        header_size -= 8;
    } else {
        info.width = file.read_dword();
        info.height = file.read_dword();
        header_size -= 12;
    }

    if file.read_word() != 1 {
        return None; // BMP can have only 1 plane
    }

    info.bpp = file.read_word();
    if !matches!(info.bpp, 1 | 4 | 8 | 24) {
        // Only 1 bpp, 4 bpp, 8bpp and 24 bpp bitmaps are supported
        return None;
    }

    // Reads compression method if available in info header. The size of an odd header wraps here.
    header_size = header_size.wrapping_sub(4);
    if header_size >= 4 {
        info.compression = file.read_dword();
        header_size -= 4;
    }

    // Only 4-bit and 8-bit rle compression is supported
    if info.compression > RLE4 || (info.compression != UNCOMPRESSED && !matches!(info.bpp, 4 | 8)) {
        return None;
    }

    if info.bpp <= 8 {
        // Reads number of colours if available in info header
        if header_size >= 16 {
            file.skip_bytes(12); // skip image size and resolution
            info.palette_size = file.read_dword(); // number of colours in palette
            file.skip_bytes(header_size as usize - 16); // skip the end of info header
        }

        let maximum_palette_size = 1 << info.bpp;
        if info.palette_size == 0 {
            info.palette_size = maximum_palette_size;
        }

        // More palette colours than palette indices is not supported.
        if info.palette_size > maximum_palette_size {
            return None;
        }

        for _ in 0..info.palette_size {
            let b = file.read_byte();
            let g = file.read_byte();
            let r = file.read_byte();
            palette.push([r, g, b]);
            if !info.os2_bmp {
                file.skip_bytes(1); // unused
            }
        }
    }

    (file.get_pos() <= info.offset).then_some((info, palette))
}

/// `BmpReadBitmap`: reads the bitmap; `None` where it is damaged. The caller has checked that
/// neither side is 0 and that the image is not too large.
///
/// 1 bpp and 4 bpp bitmaps are converted to 8 bpp bitmaps.
pub(crate) fn bmp_read_bitmap(file: &mut RandomAccessFile, info: &BmpInfo) -> Option<Vec<u8>> {
    let bytes = if info.bpp == 24 { 3 } else { 1 };
    let mut bitmap = vec![0; info.width as usize * info.height as usize * bytes];

    // Load image
    file.seek_to(info.offset, SEEK_SET);
    let read = match (info.compression, info.bpp) {
        (RLE8, _) => bmp_read8_rle, // 8-bit RLE compression
        (RLE4, _) => bmp_read4_rle, // 4-bit RLE compression
        // no compression
        (_, 1) => bmp_read1,
        (_, 4) => bmp_read4,
        (_, 8) => bmp_read8,
        _ => bmp_read24,
    };
    read(file, info, &mut bitmap).then_some(bitmap)
}

#[cfg(test)]
mod tests;
