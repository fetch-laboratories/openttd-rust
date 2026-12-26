/* Altered from libpng; `png.rs` has its notice and licence. */
//! Writing an image row by row, without filters or interlacing: the files that `png_write_info`,
//! `png_write_row` with `png_set_flush` and `png_write_end` make of the game's screenshots.
//!
//! An image has 8 bits a pixel and a palette, or 24 without one. An error leaves the file as far
//! as it was written.

use super::{ChunkName, ColourType, Header, INVALID_HEADER, SIGNATURE, zlib_message};
use crate::stdio::{self, FileHandle};
use crate::zlib::{DEFAULT_COMPRESSION, Deflate, Flush, MAX_WBITS, Status, crc32};

/// The rows after which `png_set_flush` has the data flushed.
const FLUSH_ROWS: u32 = 512;
/// `PNG_ZBUF_SIZE`: the size of each `IDAT` but the last.
const ZBUF_SIZE: usize = 8192;
/// The size above which the window is not made smaller.
const SMALL_DATA: usize = 16384;

/// The text of `png_error`.
pub(crate) type Error = &'static str;

/// `png_deflate_claim`: a stream for `data_size` bytes, whose window is no larger than they need.
fn deflate_for(data_size: usize) -> Result<Deflate, Error> {
    let mut window_bits = MAX_WBITS;
    if data_size <= SMALL_DATA {
        let mut half_window_size = 1 << (MAX_WBITS - 1);
        // zlib requires an extra 262 bytes in the window to see the whole of the data.
        while data_size + 262 <= half_window_size {
            half_window_size >>= 1;
            window_bits -= 1;
        }
    }
    Deflate::new(DEFAULT_COMPRESSION, window_bits).map_err(|status| zlib_message(None, status))
}

/// `optimize_cmf`: put the window that `data_size` bytes need into the header of their
/// compressed stream, whose reader does not need the extra 262 bytes.
fn optimize_cmf(stream: &mut [u8], data_size: usize) {
    let [cmf, flags, ..] = stream else {
        return;
    };
    // Compression method 8 with a window that the library knows.
    if data_size > SMALL_DATA || *cmf & 0x0F != 8 || *cmf & 0xF0 > 0x70 {
        return;
    }
    let mut window = *cmf >> 4;
    let mut half_window_size = 1_usize << (window + 7);
    if data_size > half_window_size {
        return;
    }
    loop {
        half_window_size >>= 1;
        window -= 1;
        if window == 0 || data_size > half_window_size {
            break;
        }
    }
    *cmf = *cmf & 0x0F | window << 4;
    // The two bytes are a multiple of 31.
    let level = *flags & 0xE0;
    let rest = u16::from_be_bytes([*cmf, level]) % 31;
    *flags = level + 31 - rest.to_be_bytes()[1];
}

/// A file that is written, chunk by chunk.
struct Writer<'a>(&'a mut FileHandle);

impl Writer<'_> {
    /// `png_default_write_data`.
    fn write_data(&mut self, data: &[u8]) -> Result<(), Error> {
        if self.0.write(data) == data.len() {
            Ok(())
        } else {
            Err("Write Error")
        }
    }

    /// `png_write_complete_chunk` with data of two parts, of which each may be empty.
    fn write_chunk(&mut self, name: ChunkName, head: &[u8], tail: &[u8]) -> Result<(), Error> {
        let length = u32::try_from(head.len() + tail.len())
            .ok()
            .filter(|&length| length <= super::UINT_31_MAX)
            .ok_or("length exceeds PNG maximum")?;
        self.write_data([length.to_be_bytes(), name.0].as_flattened())?;
        let mut crc = crc32(0, &name.0);
        for data in [head, tail] {
            if !data.is_empty() {
                self.write_data(data)?;
                crc = crc32(crc, data);
            }
        }
        self.write_data(&crc.to_be_bytes())
    }

    /// `png_write_zTXt`: a text, compressed.
    fn write_compressed_text(&mut self, keyword: &[u8], text: &[u8]) -> Result<(), Error> {
        let mut stream = deflate_for(text.len())?;
        let mut compressed = Vec::new();
        let mut input = text;
        let mut buffer = [0; 1024];
        loop {
            let step = stream.deflate(input, &mut buffer, Flush::FINISH);
            input = &input[step.read..];
            compressed.extend_from_slice(&buffer[..step.written]);
            match step.status {
                Status::OK => {}
                Status::STREAM_END => break,
                status => return Err(zlib_message(stream.message(), status)),
            }
        }
        optimize_cmf(&mut compressed, text.len());
        // The compression method, 0, stands between the end of the keyword and the text.
        self.write_chunk(ChunkName::ZTXT, &[keyword, b"\0\0"].concat(), &compressed)
    }
}

/// The text that a file has beside its image.
pub(crate) struct Texts<'a> {
    /// `Software`.
    pub(crate) software: &'a [u8],
    /// `Description`, which is written compressed.
    pub(crate) description: &'a [u8],
}

/// An image that is written.
pub(crate) struct Encoder<'a> {
    writer: Writer<'a>,
    stream: Deflate,
    height: u32,
    /// The size of the image with its filters, as `png_image_size` limits it.
    size: usize,
    /// `row_number`: the rows that are written.
    rows: u32,
    /// `flush_rows`: the rows since the last flush.
    flush_rows: u32,
    /// `PNG_HAVE_IDAT`.
    have_idat: bool,
    /// A row, behind its filter.
    row: Vec<u8>,
    /// The data of the next `IDAT`, and how much of it there is.
    buffer: Box<[u8; ZBUF_SIZE]>,
    filled: usize,
}

impl<'a> Encoder<'a> {
    /// `png_set_IHDR` to `png_write_info`: begin a file. `warn` is told what is wrong with the
    /// size before the error that this returns.
    pub(crate) fn new(
        file: &'a mut FileHandle,
        (width, height): (u32, u32),
        palette: Option<&[[u8; 3]; 256]>,
        texts: &Texts,
        warn: impl FnMut(&'static str),
    ) -> Result<Self, Error> {
        let header = Header {
            width,
            height,
            bit_depth: 8,
            colour_type: if palette.is_some() {
                ColourType::PALETTE
            } else {
                ColourType::RGB
            },
            compression_type: 0,
            filter_type: 0,
            interlace_type: 0,
        };
        if header.problems().map(warn).count() > 0 {
            return Err(INVALID_HEADER);
        }

        let mut writer = Writer(file);
        writer.write_data(&SIGNATURE)?;
        let sides = [width.to_be_bytes(), height.to_be_bytes()];
        let kind = [
            header.bit_depth,
            header.colour_type.0,
            header.compression_type,
            header.filter_type,
            header.interlace_type,
        ];
        writer.write_chunk(ChunkName::IHDR, sides.as_flattened(), &kind)?;
        if let Some(palette) = palette {
            writer.write_chunk(ChunkName::PLTE, palette.as_flattened(), &[])?;
        }
        // Both texts end at a NUL.
        let software = stdio::until_nul(texts.software);
        writer.write_chunk(ChunkName::TEXT, b"Software\0", software)?;
        writer.write_compressed_text(b"Description", stdio::until_nul(texts.description))?;

        let row_bytes = header.row_bytes(width);
        // `png_image_size`: exact for a small image, which is all that uses it.
        let size = if row_bytes < 32768 && height < 32768 {
            (row_bytes + 1) * height as usize
        } else {
            usize::MAX
        };
        Ok(Self {
            writer,
            stream: deflate_for(size)?,
            height,
            size,
            rows: 0,
            flush_rows: 0,
            have_idat: false,
            row: vec![0; row_bytes + 1],
            buffer: Box::new([0; ZBUF_SIZE]),
            filled: 0,
        })
    }

    /// `png_write_row`: write the next row, whose bytes `fill` stores.
    pub(crate) fn write_row(&mut self, fill: impl FnOnce(&mut [u8])) -> Result<(), Error> {
        fill(&mut self.row[1..]);
        self.compress(true, Flush::NO_FLUSH)?;
        self.rows += 1;
        if self.rows == self.height {
            self.compress(false, Flush::FINISH)?;
        }
        self.flush_rows += 1;
        if self.flush_rows >= FLUSH_ROWS && self.rows < self.height {
            // `png_write_flush`.
            self.compress(false, Flush::SYNC_FLUSH)?;
            self.flush_rows = 0;
            stdio::flush_file(self.writer.0.as_ptr());
        }
        Ok(())
    }

    /// Write the data that is ready as an `IDAT`, of which the first has the stream's header.
    fn write_idat(&mut self) -> Result<(), Error> {
        let data = &mut self.buffer[..self.filled];
        if !self.have_idat {
            optimize_cmf(data, self.size);
        }
        if !data.is_empty() {
            self.writer.write_chunk(ChunkName::IDAT, data, &[])?;
        }
        self.have_idat = true;
        self.filled = 0;
        Ok(())
    }

    /// `png_compress_IDAT`: compress the row, if it is new, and write each `IDAT` that is full.
    fn compress(&mut self, with_row: bool, flush: Flush) -> Result<(), Error> {
        let mut taken = if with_row { 0 } else { self.row.len() };
        loop {
            let step =
                self.stream
                    .deflate(&self.row[taken..], &mut self.buffer[self.filled..], flush);
            taken += step.read;
            self.filled += step.written;
            if self.filled == ZBUF_SIZE {
                self.write_idat()?;
                // A flush goes on with the same argument until all of its output is written.
                if step.status == Status::OK && flush != Flush::NO_FLUSH {
                    continue;
                }
            }
            match step.status {
                Status::OK if taken < self.row.len() => {}
                Status::OK if flush == Flush::FINISH => {
                    return Err("Z_OK on Z_FINISH with output space");
                }
                Status::OK => return Ok(()),
                Status::STREAM_END if flush == Flush::FINISH => return self.write_idat(),
                status => return Err(zlib_message(self.stream.message(), status)),
            }
        }
    }

    /// `png_write_end`: end the file after its last row.
    pub(crate) fn finish(mut self) -> Result<(), Error> {
        if !self.have_idat {
            return Err("No IDATs written into file");
        }
        self.writer.write_chunk(ChunkName::IEND, &[], &[])
    }
}
