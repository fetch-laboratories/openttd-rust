/* Altered from libpng; `png.rs` has its notice and licence. */
//! `png_read_png` with the three transforms that the game asks for: samples of less than a byte
//! each get one, unscaled; those of 16 bits lose the low half; and alpha is dropped.
//!
//! The file is one that a player downloads. A chunk is read in pieces, a row has the size that a
//! header within the library's limits gives it, and each loop reads from the file or ends, so a
//! file costs no more than its length and the size of its image allow.
//!
//! What the library prints about a damaged ancillary chunk, whose contents the game never reads,
//! is left out (#1041).

use super::{
    ChunkName, ColourType, Header, INVALID_HEADER, MAX_PALETTE_LENGTH, SIGNATURE, UINT_31_MAX,
    zlib_message,
};
use crate::stdio::{self, FileHandle};
use crate::zlib::{Flush, Inflate, Status, Step, crc32};
use std::ops::Range;

/// `PNG_USER_CHUNK_MALLOC_MAX`: a longer chunk than this gets a warning.
const USER_CHUNK_MALLOC_MAX: u64 = 8_000_000;
/// `PNG_INFLATE_BUF_SIZE`: the pieces in which data that is not used is read.
const INFLATE_BUF_SIZE: u32 = 1024;
/// `PNG_IDAT_READ_SIZE`: the pieces in which the image's data is read.
const IDAT_READ_SIZE: u32 = 8192;

/// The ancillary chunks that the library knows, which may not come before `IHDR`.
const KNOWN_ANCILLARY: [&[u8; 4]; 18] = [
    b"bKGD", b"cHRM", b"eXIf", b"gAMA", b"hIST", b"iCCP", b"iTXt", b"oFFs", b"pCAL", b"pHYs",
    b"sBIT", b"sCAL", b"sPLT", b"sRGB", b"tEXt", b"tIME", b"tRNS", b"zTXt",
];

/// The columns and rows of a pass over the image: the first one, and the step to the next.
#[derive(Clone, Copy)]
struct Pass {
    left: u32,
    top: u32,
    across: u32,
    down: u32,
}

const fn pass(left: u32, top: u32, across: u32, down: u32) -> Pass {
    Pass {
        left,
        top,
        across,
        down,
    }
}

/// The one pass of an image that is not interlaced.
const WHOLE: [Pass; 1] = [pass(0, 0, 1, 1)];
/// The seven passes of an interlaced image.
const ADAM7: [Pass; 7] = [
    pass(0, 0, 8, 8),
    pass(4, 0, 8, 8),
    pass(0, 4, 4, 8),
    pass(2, 0, 4, 4),
    pass(0, 2, 2, 4),
    pass(1, 0, 2, 2),
    pass(0, 1, 1, 2),
];

/// A decoded image.
#[derive(Debug)]
pub(crate) struct Image {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// The samples of a pixel, 1 or 3.
    pub(crate) channels: usize,
    /// The colours that the pixels of a palette image index.
    pub(crate) palette: Option<Vec<[u8; 3]>>,
    /// A byte for each sample, row by row; empty where they were not kept.
    pub(crate) samples: Vec<u8>,
}

/// The file was refused, and `stderr` says why.
#[derive(Debug)]
pub(crate) struct Refused;

/// The text of `png_error`.
type Error = String;

#[cfg(test)]
thread_local! {
    static STDERR: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

/// Run `call` while capturing every `libpng` warning/error line that would be written to `stderr`.
#[cfg(test)]
pub(crate) fn capture_stderr<T>(call: impl FnOnce() -> T) -> (T, Vec<String>) {
    STDERR.with_borrow_mut(|slot| *slot = Some(Vec::new()));
    let value = call();
    let lines = STDERR.with_borrow_mut(|slot| slot.take().unwrap_or_default());
    (value, lines)
}

fn emit_stderr(line: &str) {
    #[cfg(test)]
    if STDERR.with_borrow_mut(|slot| {
        if let Some(lines) = slot.as_mut() {
            lines.push(line.trim_end_matches('\n').to_owned());
            return true;
        }
        false
    }) {
        return;
    }
    stdio::print(stdio::stderr(), line.as_bytes());
}

/// `png_default_warning`.
fn warning(message: &str) {
    emit_stderr(&format!("libpng warning: {message}\n"));
}

/// The state of a file that is read (`png_struct`).
struct Reader<'a> {
    file: &'a mut FileHandle,
    /// The current chunk, and the checksum of what was read of it.
    chunk: ChunkName,
    crc: u32,
    /// `PNG_HAVE_IHDR`, with what it says.
    header: Option<Header>,
    /// `PNG_HAVE_PLTE`.
    have_plte: bool,
    /// `PNG_HAVE_IDAT`.
    have_idat: bool,
    palette: Vec<[u8; 3]>,
}

/// The compressed data of an image, which runs through one or more `IDAT` chunks.
struct ImageData {
    stream: Inflate,
    /// `zstream_start`: no byte of the stream was read yet.
    at_start: bool,
    /// `PNG_FLAG_ZSTREAM_ENDED`.
    ended: bool,
    /// `idat_size`: what is left of the current chunk.
    left: u32,
    buffer: Box<[u8; IDAT_READ_SIZE as usize]>,
    /// The part of the buffer that the stream has not taken.
    input: Range<usize>,
}

impl Reader<'_> {
    fn chunk_error(&self, message: &str) -> Error {
        self.chunk.message(message)
    }

    fn chunk_warning(&self, message: &str) {
        warning(&self.chunk.message(message));
    }

    /// `png_default_read_data`.
    fn read_data(&mut self, data: &mut [u8]) -> Result<(), Error> {
        if self.file.read(data) == data.len() {
            Ok(())
        } else {
            Err("Read Error".into())
        }
    }

    /// `png_crc_read`.
    fn crc_read(&mut self, data: &mut [u8]) -> Result<(), Error> {
        self.read_data(data)?;
        self.crc = crc32(self.crc, data);
        Ok(())
    }

    /// `png_crc_finish`: skip the rest of the chunk's data and compare its checksum. The warning
    /// for an ancillary chunk is left out.
    fn crc_finish(&mut self, mut skip: u32) -> Result<(), Error> {
        let mut unused = [0; INFLATE_BUF_SIZE as usize];
        while skip > 0 {
            let length = skip.min(INFLATE_BUF_SIZE);
            self.crc_read(&mut unused[..length as usize])?;
            skip -= length;
        }
        let mut crc = [0; 4];
        self.read_data(&mut crc)?;
        if u32::from_be_bytes(crc) != self.crc && !self.chunk.is_ancillary() {
            return Err(self.chunk_error("CRC error"));
        }
        Ok(())
    }

    /// `png_read_sig`.
    fn read_signature(&mut self) -> Result<(), Error> {
        let mut signature = [0; 8];
        self.read_data(&mut signature)?;
        if signature == SIGNATURE {
            Ok(())
        } else if signature[..4] == SIGNATURE[..4] {
            Err("PNG file corrupted by ASCII conversion".into())
        } else {
            Err("Not a PNG file".into())
        }
    }

    /// `png_get_uint_31`.
    fn uint_31(bytes: [u8; 4]) -> Result<u32, Error> {
        let value = u32::from_be_bytes(bytes);
        if value > UINT_31_MAX {
            return Err("PNG unsigned integer out of range".into());
        }
        Ok(value)
    }

    /// `png_read_chunk_header`: begin the next chunk and return the length of its data.
    fn read_chunk_header(&mut self) -> Result<u32, Error> {
        let mut length = [0; 4];
        let mut name = [0; 4];
        let mut both = [0; 8];
        self.read_data(&mut both)?;
        length.copy_from_slice(&both[..4]);
        name.copy_from_slice(&both[4..]);
        let length = Self::uint_31(length)?;
        self.chunk = ChunkName(name);
        self.crc = crc32(0, &name);
        if !self.chunk.is_valid() {
            return Err(self.chunk_error("invalid chunk type"));
        }
        // `png_check_chunk_length`.
        if u64::from(length) > self.chunk_limit() && !self.chunk.is_ancillary() {
            self.chunk_warning("chunk data is too large");
        }
        Ok(length)
    }

    /// The length above which `png_check_chunk_length` warns: more for the image's data, whose
    /// size the header gives.
    fn chunk_limit(&self) -> u64 {
        if self.chunk != ChunkName::IDAT {
            return USER_CHUNK_MALLOC_MAX;
        }
        // Without a header each of the factors is 0.
        let (width, height, sample, interlaced) =
            self.header.as_ref().map_or((0, 0, 1, false), |header| {
                (
                    u64::from(header.width) * header.colour_type.channels() as u64,
                    u64::from(header.height),
                    if header.bit_depth > 8 { 2 } else { 1 },
                    header.interlace_type != 0,
                )
            });
        let row = width * sample + 1 + if interlaced { 6 } else { 0 };
        let data = if height > u64::from(u32::MAX) / row {
            u64::from(UINT_31_MAX)
        } else {
            height * row
        };
        // zlib+deflate overhead
        let data = data + 6 + 5 * (data / row.min(32566) + 1);
        USER_CHUNK_MALLOC_MAX.max(data.min(u64::from(UINT_31_MAX)))
    }

    /// `png_handle_IHDR`.
    fn handle_ihdr(&mut self, length: u32) -> Result<(), Error> {
        if self.header.is_some() {
            return Err(self.chunk_error("out of place"));
        }
        if length != 13 {
            return Err(self.chunk_error("invalid"));
        }
        let mut data = [0; 13];
        self.crc_read(&mut data)?;
        self.crc_finish(0)?;
        let [w0, w1, w2, w3, h0, h1, h2, h3, rest @ ..] = data;
        let [
            bit_depth,
            colour_type,
            compression_type,
            filter_type,
            interlace_type,
        ] = rest;
        let header = Header {
            width: Self::uint_31([w0, w1, w2, w3])?,
            height: Self::uint_31([h0, h1, h2, h3])?,
            bit_depth,
            colour_type: ColourType(colour_type),
            compression_type,
            filter_type,
            interlace_type,
        };
        let mut refused = false;
        for problem in header.problems() {
            warning(problem);
            refused = true;
        }
        if refused {
            return Err(INVALID_HEADER.into());
        }
        self.header = Some(header);
        Ok(())
    }

    /// `png_handle_PLTE`.
    fn handle_plte(&mut self, length: u32) -> Result<(), Error> {
        let Some(header) = self.header else {
            return Err(self.chunk_error("missing IHDR"));
        };
        // The check of the place comes second, so that a palette behind the image is refused
        // where there was one before it.
        if self.have_plte {
            return Err(self.chunk_error("duplicate"));
        }
        if self.have_idat {
            self.crc_finish(length)?;
            self.chunk_warning("out of place");
            return Ok(());
        }
        self.have_plte = true;

        if !header.colour_type.is_coloured() {
            self.crc_finish(length)?;
            self.chunk_warning("ignored in grayscale PNG");
            return Ok(());
        }

        let is_palette = header.colour_type == ColourType::PALETTE;
        let entries = length / 3;
        if entries > MAX_PALETTE_LENGTH || !length.is_multiple_of(3) {
            self.crc_finish(length)?;
            if is_palette {
                return Err(self.chunk_error("invalid"));
            }
            self.chunk_warning("invalid");
            return Ok(());
        }

        // If the palette has 256 or fewer entries but is too large for the bit depth, the extra
        // entries are cut without a message.
        let max_palette_length = if is_palette {
            1 << header.bit_depth
        } else {
            MAX_PALETTE_LENGTH
        };
        let kept = entries.min(max_palette_length);
        let mut palette = vec![[0; 3]; kept as usize];
        self.crc_read(palette.as_flattened_mut())?;
        self.crc_finish((entries - kept) * 3)?;
        // `png_set_PLTE`.
        if palette.is_empty() {
            return Err("Invalid palette".into());
        }
        self.palette = palette;
        Ok(())
    }

    /// `png_handle_IEND`.
    fn handle_iend(&mut self, length: u32) -> Result<(), Error> {
        if self.header.is_none() || !self.have_idat {
            return Err(self.chunk_error("out of place"));
        }
        self.crc_finish(length)?;
        if length != 0 {
            self.chunk_warning("invalid");
        }
        Ok(())
    }

    /// Read past a chunk that is none of the four, as `png_handle_unknown` and the handlers of
    /// the ancillary chunks do.
    fn handle_other(&mut self, length: u32) -> Result<(), Error> {
        if self.header.is_none() && KNOWN_ANCILLARY.contains(&&self.chunk.0) {
            return Err(self.chunk_error("missing IHDR"));
        }
        self.crc_finish(length)?;
        if self.chunk.is_ancillary() {
            Ok(())
        } else {
            Err(self.chunk_error("unhandled critical chunk"))
        }
    }

    /// `png_read_info`: read up to the image's data. Returns the header and the length of the
    /// first `IDAT`.
    fn read_info(&mut self) -> Result<(Header, u32), Error> {
        self.read_signature()?;
        loop {
            let length = self.read_chunk_header()?;
            match self.chunk {
                ChunkName::IDAT => {
                    let Some(header) = self.header else {
                        return Err(self.chunk_error("Missing IHDR before IDAT"));
                    };
                    if header.colour_type == ColourType::PALETTE && !self.have_plte {
                        return Err(self.chunk_error("Missing PLTE before IDAT"));
                    }
                    self.have_idat = true;
                    return Ok((header, length));
                }
                ChunkName::IHDR => self.handle_ihdr(length)?,
                ChunkName::IEND => self.handle_iend(length)?,
                ChunkName::PLTE => self.handle_plte(length)?,
                _ => self.handle_other(length)?,
            }
        }
    }

    /// `png_read_end`: read the chunks behind the image, up to `IEND`.
    fn read_end(&mut self) -> Result<(), Error> {
        let mut chunk_after_idat = false;
        loop {
            let length = self.read_chunk_header()?;
            chunk_after_idat |= self.chunk != ChunkName::IDAT;
            match self.chunk {
                ChunkName::IEND => return self.handle_iend(length),
                ChunkName::IHDR => self.handle_ihdr(length)?,
                ChunkName::IDAT => {
                    // More data is ignored, whatever its length, but not without a message when
                    // it is behind another chunk.
                    if chunk_after_idat {
                        self.chunk_warning("..Too many IDATs found");
                    }
                    self.crc_finish(length)?;
                }
                ChunkName::PLTE => self.handle_plte(length)?,
                _ => self.handle_other(length)?,
            }
        }
    }
}

impl ImageData {
    /// The data that begins in the current chunk, of `length` bytes.
    fn new(length: u32) -> Result<Self, Error> {
        // The size of the window is the one in the stream's header.
        let stream = Inflate::new(0).map_err(|status| zlib_message(None, status))?;
        Ok(Self {
            stream,
            at_start: true,
            ended: false,
            left: length,
            buffer: Box::new([0; IDAT_READ_SIZE as usize]),
            input: 0..0,
        })
    }

    /// Have some input, from the next chunk where the current one has no more.
    fn fill(&mut self, reader: &mut Reader) -> Result<(), Error> {
        if !self.input.is_empty() {
            return Ok(());
        }
        while self.left == 0 {
            reader.crc_finish(0)?;
            self.left = reader.read_chunk_header()?;
            if reader.chunk != ChunkName::IDAT {
                return Err("Not enough image data".into());
            }
        }
        let length = self.left.min(IDAT_READ_SIZE);
        self.left -= length;
        self.input = 0..length as usize;
        reader.crc_read(&mut self.buffer[self.input.clone()])?;
        Ok(())
    }

    /// `png_zlib_inflate`: one call of zlib, and its text for what it returned. A window that is
    /// too large is refused here, because some versions of the library do not check it.
    fn inflate(&mut self, output: &mut [u8]) -> (Step, &'static str) {
        let input = &self.buffer[self.input.clone()];
        if self.at_start && input.first().is_some_and(|first| first >> 4 > 7) {
            let refused = Step {
                status: Status::DATA_ERROR,
                read: 0,
                written: 0,
            };
            return (refused, "invalid window size (libpng)");
        }
        self.at_start = false;
        let step = self.stream.inflate(input, output, Flush::NO_FLUSH);
        self.input.start += step.read;
        (step, zlib_message(self.stream.message(), step.status))
    }

    /// Note that the stream ended, and warn about more data in its last chunk.
    fn end(&mut self, reader: &Reader) {
        self.ended = true;
        if !self.input.is_empty() || self.left > 0 {
            reader.chunk_warning("Extra compressed data");
        }
    }

    /// `png_read_IDAT_data` for a row, which fills all of `output`.
    fn read(&mut self, reader: &mut Reader, output: &mut [u8]) -> Result<(), Error> {
        let mut filled = 0;
        while filled < output.len() {
            self.fill(reader)?;
            let (step, message) = self.inflate(&mut output[filled..]);
            filled += step.written;
            match step.status {
                Status::OK => {}
                Status::STREAM_END => {
                    self.end(reader);
                    break;
                }
                _ => return Err(reader.chunk_error(message)),
            }
        }
        if filled < output.len() {
            return Err("Not enough image data".into());
        }
        Ok(())
    }

    /// `png_read_finish_IDAT`: read what is left of the stream after the last row, and of its
    /// chunk. An error of zlib is only a warning here, but the data has to be there.
    fn finish(mut self, reader: &mut Reader) -> Result<(), Error> {
        if !self.ended {
            self.swallow(reader)?;
        }
        reader.crc_finish(self.left)
    }

    /// `png_read_IDAT_data` without a row.
    fn swallow(&mut self, reader: &mut Reader) -> Result<(), Error> {
        let mut unused = [0; INFLATE_BUF_SIZE as usize];
        let mut extra = false;
        loop {
            self.fill(reader)?;
            let (step, message) = self.inflate(&mut unused);
            extra |= step.written > 0;
            match step.status {
                Status::OK => {}
                Status::STREAM_END => {
                    self.end(reader);
                    break;
                }
                _ => {
                    reader.chunk_warning(message);
                    return Ok(());
                }
            }
            if !extra {
                break;
            }
        }
        if extra {
            reader.chunk_warning("Too much image data");
        }
        Ok(())
    }
}

/// `png_read_filter_row_sub`: add the pixel to the left.
fn unfilter_sub(row: &mut [u8], bpp: usize) {
    for i in bpp..row.len() {
        row[i] = row[i].wrapping_add(row[i - bpp]);
    }
}

/// `png_read_filter_row_up`: add the pixel above.
fn unfilter_up(row: &mut [u8], above: &[u8]) {
    for (x, b) in row.iter_mut().zip(above) {
        *x = x.wrapping_add(*b);
    }
}

/// `png_read_filter_row_avg`: add the average of those two.
fn unfilter_avg(row: &mut [u8], above: &[u8], bpp: usize) {
    for i in 0..row.len() {
        let a = if i < bpp { 0 } else { row[i - bpp] };
        row[i] = row[i].wrapping_add(a.midpoint(above[i]));
    }
}

/// `png_read_filter_row_paeth_multibyte_pixel` for pixels of `BPP` bytes: add the neighbour that
/// is the nearest to left + above - above left.
fn unfilter_paeth<const BPP: usize>(row: &mut [u8], above: &[u8]) {
    let (mut a, mut c) = ([0_u8; BPP], [0_u8; BPP]);
    let (pixels, _) = row.as_chunks_mut::<BPP>();
    let (above, _) = above.as_chunks::<BPP>();
    for (pixel, above) in pixels.iter_mut().zip(above) {
        for i in 0..BPP {
            let b = above[i];
            let (left, up, corner) = (i16::from(a[i]), i16::from(b), i16::from(c[i]));
            // How far left + above - above left is from each of the three.
            let (to_left, to_up) = (up - corner, left - corner);
            let (pa, pb, pc) = (to_left.abs(), to_up.abs(), (to_left + to_up).abs());
            // The least of the three, and the earlier one in the case of a tie.
            let nearest = if pa <= pb && pa <= pc {
                a[i]
            } else if pb <= pc {
                b
            } else {
                c[i]
            };
            pixel[i] = pixel[i].wrapping_add(nearest);
            a[i] = pixel[i];
            c[i] = b;
        }
    }
}

/// `png_read_filter_row`: undo the filter of a row, given the row above it in the pass.
fn unfilter(filter: u8, row: &mut [u8], above: &[u8], bpp: usize) -> Result<(), Error> {
    match filter {
        0 => {}
        1 => unfilter_sub(row, bpp),
        2 => unfilter_up(row, above),
        3 => unfilter_avg(row, above, bpp),
        4 => match bpp {
            1 => unfilter_paeth::<1>(row, above),
            2 => unfilter_paeth::<2>(row, above),
            3 => unfilter_paeth::<3>(row, above),
            4 => unfilter_paeth::<4>(row, above),
            6 => unfilter_paeth::<6>(row, above),
            _ => unfilter_paeth::<8>(row, above),
        },
        _ => return Err("bad adaptive filter value".into()),
    }
    Ok(())
}

/// `png_do_read_transformations`: the samples of a row's `width` pixels that the game asked for,
/// a byte each, in `samples` where they are not the row itself.
fn transform<'a>(
    header: &Header,
    width: usize,
    row: &'a [u8],
    samples: &'a mut Vec<u8>,
) -> &'a [u8] {
    let channels = header.colour_type.channels();
    let kept = kept_channels(header.colour_type);
    if header.bit_depth == 8 && kept == channels {
        return row;
    }
    samples.clear();
    if header.bit_depth < 8 {
        // Only pixels of one sample have so few bits.
        let depth = header.bit_depth;
        let mask = (1 << depth) - 1;
        let shifts = (0..8).step_by(usize::from(depth)).rev();
        let unpacked = row
            .iter()
            .flat_map(|byte| shifts.clone().map(move |shift| byte >> shift & mask));
        samples.extend(unpacked.take(width));
    } else {
        let bytes = usize::from(header.bit_depth) / 8;
        for pixel in row.chunks_exact(channels * bytes) {
            samples.extend(pixel.iter().step_by(bytes).take(kept));
        }
    }
    samples
}

/// The samples of a pixel without its alpha.
const fn kept_channels(colour_type: ColourType) -> usize {
    if colour_type.is_coloured() && colour_type.0 != ColourType::PALETTE.0 {
        3
    } else {
        1
    }
}

/// `png_combine_row`: the place of a pass's pixels in a row of the image.
fn combine(row: &mut [u8], samples: &[u8], channels: usize, pass: Pass) {
    if pass.across == 1 {
        row.copy_from_slice(samples);
        return;
    }
    let places = row
        .chunks_exact_mut(channels)
        .skip(pass.left as usize)
        .step_by(pass.across as usize);
    for (place, pixel) in places.zip(samples.chunks_exact(channels)) {
        place.copy_from_slice(pixel);
    }
}

/// `png_read_image`: read each row of each pass. Returns the samples, if they are kept, and the
/// highest index into a palette.
fn read_image(
    reader: &mut Reader,
    data: &mut ImageData,
    header: &Header,
    keep: bool,
) -> Result<(Vec<u8>, u8), Error> {
    let channels = kept_channels(header.colour_type);
    let stride = header.width as usize * channels;
    let mut image = if keep {
        vec![0; stride * header.height as usize]
    } else {
        Vec::new()
    };
    let passes: &[Pass] = if header.interlace_type == 0 {
        &WHOLE
    } else {
        &ADAM7
    };
    let bpp = (header.colour_type.channels() * usize::from(header.bit_depth)).div_ceil(8);
    let indexes = header.colour_type == ColourType::PALETTE;
    let mut highest = 0;
    let mut samples = Vec::new();
    // Each row with its filter in front.
    let row_size = header.row_bytes(header.width) + 1;
    let (mut row, mut above) = (vec![0; row_size], vec![0; row_size]);
    for &pass in passes {
        // A pass of a small image can have no pixel.
        if header.width <= pass.left || header.height <= pass.top {
            continue;
        }
        let width = (header.width - pass.left).div_ceil(pass.across);
        let size = header.row_bytes(width) + 1;
        above[..size].fill(0);
        for y in (pass.top..header.height).step_by(pass.down as usize) {
            data.read(reader, &mut row[..size])?;
            unfilter(row[0], &mut row[1..size], &above[1..size], bpp)?;
            let shown = transform(header, width as usize, &row[1..size], &mut samples);
            if indexes {
                highest = shown.iter().copied().fold(highest, u8::max);
            }
            if keep {
                let start = y as usize * stride;
                combine(&mut image[start..start + stride], shown, channels, pass);
            }
            std::mem::swap(&mut row, &mut above);
        }
    }
    Ok((image, highest))
}

/// `png_read_png` over the open file. The samples are kept only where `keep` wants them for an
/// image of the width and height it is given.
fn read_png(reader: &mut Reader, keep: impl FnOnce(u32, u32) -> bool) -> Result<Image, Error> {
    let (header, length) = reader.read_info()?;
    let mut data = ImageData::new(length)?;
    let keep = keep(header.width, header.height);
    let (samples, highest) = read_image(reader, &mut data, &header, keep)?;
    data.finish(reader)?;
    let has_palette = header.colour_type == ColourType::PALETTE;
    let entries = reader.palette.len();
    if has_palette && entries < MAX_PALETTE_LENGTH as usize && usize::from(highest) >= entries {
        reader.chunk_warning("Read palette index exceeding num_palette");
    }
    reader.read_end()?;
    Ok(Image {
        width: header.width,
        height: header.height,
        channels: kept_channels(header.colour_type),
        palette: has_palette.then(|| std::mem::take(&mut reader.palette)),
        samples,
    })
}

/// Read a PNG file from its position in `file` on, to the end of the image. The whole file is
/// read and checked before the caller sees its size; `keep` says for a width and a height whether
/// the samples are wanted.
pub(crate) fn read(
    file: &mut FileHandle,
    keep: impl FnOnce(u32, u32) -> bool,
) -> Result<Image, Refused> {
    let mut reader = Reader {
        file,
        chunk: ChunkName([0; 4]),
        crc: 0,
        header: None,
        have_plte: false,
        have_idat: false,
        palette: Vec::new(),
    };
    read_png(&mut reader, keep).map_err(|message| {
        // `png_default_error`.
        emit_stderr(&format!("libpng error: {message}\n"));
        Refused
    })
}
