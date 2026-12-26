/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Filters used for saving and loading savegames, from `saveload_filter.h` and `saveload.cpp`,
//! and the table of the formats they make.
//!
//! A filter owns the next one of its chain, down to the one that reads or writes the file or the
//! network. A load runs on its caller's thread. A save's filters go to the thread
//! `ottd:savegame`, so they are [`Send`] and touch no game state.

use super::SaveLoadVersion;
use crate::debug::debug;
use crate::stdio::{self, FileHandle};
use crate::strings_type::StringID;
#[cfg(any(feature = "liblzma", feature = "lzo", feature = "zlib"))]
use crate::table::strings::STR_GAME_SAVELOAD_ERROR_BROKEN_INTERNAL_ERROR;
use crate::table::strings::{
    STR_GAME_SAVELOAD_ERROR_BROKEN_SAVEGAME, STR_GAME_SAVELOAD_ERROR_FILE_NOT_WRITEABLE,
};
use std::ffi::c_long;

/// What `SlError` is given: the error of a load or save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SaveLoadError {
    /// The translatable error message to show.
    pub(crate) string: StringID,
    /// An extra error message coming from one of the APIs.
    pub(crate) extra_msg: Vec<u8>,
}

impl SaveLoadError {
    /// `SlError(string, extra_msg)`.
    pub(crate) fn new(string: StringID, extra_msg: impl Into<Vec<u8>>) -> Self {
        Self {
            string,
            extra_msg: extra_msg.into(),
        }
    }

    /// `SlErrorCorrupt(msg)`.
    pub(crate) fn corrupt(msg: impl Into<Vec<u8>>) -> Self {
        Self::new(STR_GAME_SAVELOAD_ERROR_BROKEN_SAVEGAME, msg)
    }
}

/// Interface for filtering a savegame till it is loaded.
pub(crate) trait LoadFilter {
    /// Read up to `buf.len()` bytes from the savegame. Returns the number of actually read
    /// bytes.
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, SaveLoadError>;

    /// Reset this filter to read from the beginning of the file.
    fn reset(&mut self);
}

/// Interface for filtering a savegame till it is written.
pub(crate) trait SaveFilter: Send {
    /// Write the bytes into the savegame.
    fn write(&mut self, buf: &[u8]) -> Result<(), SaveLoadError>;

    /// Prepare everything to finish writing the savegame.
    fn finish(&mut self) -> Result<(), SaveLoadError>;
}

/// Yes, simply reading from a file.
pub(crate) struct FileReader {
    /// The file to read from.
    file: FileHandle,
    /// The begin of the file.
    begin: c_long,
}

impl FileReader {
    /// Create the file reader, so it reads from a specific file.
    pub(crate) fn new(file: FileHandle) -> Self {
        let begin = file.tell();
        Self { file, begin }
    }
}

impl LoadFilter for FileReader {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, SaveLoadError> {
        Ok(self.file.read(buf))
    }

    fn reset(&mut self) {
        self.file.clear_error();
        if self
            .file
            .seek(stdio::position_to_size(self.begin), stdio::SEEK_SET)
            != 0
        {
            debug!(sl, 1, "Could not reset the file reading");
        }
    }
}

impl Drop for FileReader {
    /// Make sure everything is cleaned up.
    fn drop(&mut self) {
        crate::session::set_savegame_size(stdio::position_to_size(self.file.tell() - self.begin));
    }
}

/// Yes, simply writing to a file.
pub(crate) struct FileWriter {
    /// The file to write to, until the savegame is finished.
    file: Option<FileHandle>,
}

impl FileWriter {
    /// Create the file writer, so it writes to a specific file.
    pub(crate) const fn new(file: FileHandle) -> Self {
        Self { file: Some(file) }
    }

    /// Close the file, and keep the size of what it holds.
    fn close(&mut self) {
        if let Some(file) = self.file.take() {
            crate::session::set_savegame_size(stdio::position_to_size(file.tell()));
        }
    }
}

impl SaveFilter for FileWriter {
    fn write(&mut self, buf: &[u8]) -> Result<(), SaveLoadError> {
        /* We're in the process of shutting down, i.e. in "failure" mode. */
        let Some(file) = &mut self.file else {
            return Ok(());
        };

        if file.write(buf) == buf.len() {
            Ok(())
        } else {
            Err(SaveLoadError::new(
                STR_GAME_SAVELOAD_ERROR_FILE_NOT_WRITEABLE,
                "",
            ))
        }
    }

    fn finish(&mut self) -> Result<(), SaveLoadError> {
        self.close();
        Ok(())
    }
}

impl Drop for FileWriter {
    /// Make sure everything is cleaned up.
    fn drop(&mut self) {
        self.close();
    }
}

/// Buffer size for the LZO compressor.
#[cfg(any(feature = "lzo", test))]
const LZO_BUFFER_SIZE: usize = 8192;
/// The size of a block's header: the checksum of what follows it, then the packed size.
#[cfg(any(feature = "lzo", test))]
const LZO_HEADER_SIZE: usize = 2 * size_of::<u32>();
/// Buffer size from the LZO docs plus the chunk header size.
#[cfg(any(feature = "lzo", test))]
const LZO_BLOCK_SIZE: usize = LZO_BUFFER_SIZE + LZO_BUFFER_SIZE / 16 + 64 + 3 + LZO_HEADER_SIZE;

/// The checksum and the packed size that a block's header states in a savegame of `version`.
#[cfg(any(feature = "lzo", test))]
fn lzo_header(
    header: [u8; LZO_HEADER_SIZE],
    version: SaveLoadVersion,
) -> Result<(u32, usize), SaveLoadError> {
    let [c0, c1, c2, c3, s0, s1, s2, s3] = header;
    let (checksum, size) = ([c0, c1, c2, c3], [s0, s1, s2, s3]);
    let (checksum, size) = if version == SaveLoadVersion::SL_MIN_VERSION {
        (u32::from_ne_bytes(checksum), u32::from_ne_bytes(size))
    } else {
        (u32::from_be_bytes(checksum), u32::from_be_bytes(size))
    };

    /* Check if size is bad */
    let size = size as usize;
    if size >= LZO_BLOCK_SIZE {
        return Err(SaveLoadError::corrupt("Inconsistent size"));
    }
    Ok((checksum, size))
}

/// The savegame format `lzo`.
#[cfg(feature = "lzo")]
mod lzo_format {
    use super::{
        LZO_BLOCK_SIZE, LZO_BUFFER_SIZE, LZO_HEADER_SIZE, LoadFilter, SaveFilter, SaveLoadError,
        internal_error, lzo_header,
    };
    use crate::lzo::{Lzo, WorkMemory};
    use crate::services_assert::native_assert;
    use crate::table::strings::STR_GAME_SAVELOAD_ERROR_FILE_NOT_READABLE;

    // `lzo1x_1_compress` writes a whole block behind the header.
    const _: () = assert!(LZO_BLOCK_SIZE == LZO_HEADER_SIZE + Lzo::bound(LZO_BUFFER_SIZE));

    /// Filter using LZO compression.
    pub(super) struct LzoLoadFilter {
        /// Chained to the (savegame) filters.
        chain: Box<dyn LoadFilter>,
        lzo: Lzo,
        /// The packed size as the header states it, then the packed bytes. The original's buffer
        /// lacks the four bytes for the largest sizes that it takes.
        block: Box<[u8]>,
    }

    impl LzoLoadFilter {
        /// Initialise this filter; `chain` is the next filter in this chain.
        pub(super) fn create(
            chain: Box<dyn LoadFilter>,
        ) -> Result<Box<dyn LoadFilter>, SaveLoadError> {
            let Some(lzo) = Lzo::init() else {
                return Err(internal_error("cannot initialize decompressor"));
            };
            Ok(Box::new(Self {
                chain,
                lzo,
                block: vec![0; size_of::<u32>() + LZO_BLOCK_SIZE].into_boxed_slice(),
            }))
        }
    }

    impl LoadFilter for LzoLoadFilter {
        fn read(&mut self, buf: &mut [u8]) -> Result<usize, SaveLoadError> {
            native_assert!(buf.len() >= LZO_BUFFER_SIZE);

            let unreadable =
                |text: &str| SaveLoadError::new(STR_GAME_SAVELOAD_ERROR_FILE_NOT_READABLE, text);

            /* Read header*/
            let mut header = [0; LZO_HEADER_SIZE];
            if self.chain.read(&mut header)? != header.len() {
                return Err(unreadable("File read failed"));
            }
            let (checksum, size) = lzo_header(header, crate::saveload::version())?;

            /* Read block */
            let block = &mut self.block[..size_of::<u32>() + size];
            let (stated_size, packed) = block.split_at_mut(size_of::<u32>());
            stated_size.copy_from_slice(&header[size_of::<u32>()..]);
            if self.chain.read(packed)? != size {
                return Err(unreadable(""));
            }

            /* Verify checksum */
            if checksum != self.lzo.adler32(0, block) {
                return Err(SaveLoadError::corrupt("Bad checksum"));
            }

            /* Decompress */
            self.lzo
                .decompress(&block[size_of::<u32>()..], buf)
                .ok_or_else(|| unreadable(""))
        }

        fn reset(&mut self) {
            self.chain.reset();
        }
    }

    /// Filter using LZO compression.
    pub(super) struct LzoSaveFilter {
        /// Chained to the (savegame) filters.
        chain: Box<dyn SaveFilter>,
        lzo: Lzo,
        wrkmem: WorkMemory,
        /// A block's header, then its packed bytes.
        block: Box<[u8]>,
    }

    impl LzoSaveFilter {
        /// Initialise this filter; `chain` is the next filter in this chain.
        pub(super) fn create(
            chain: Box<dyn SaveFilter>,
            _compression_level: u8,
        ) -> Result<Box<dyn SaveFilter>, SaveLoadError> {
            let Some(lzo) = Lzo::init() else {
                return Err(internal_error("cannot initialize compressor"));
            };
            Ok(Box::new(Self {
                chain,
                lzo,
                wrkmem: WorkMemory::new(),
                block: vec![0; LZO_BLOCK_SIZE].into_boxed_slice(),
            }))
        }
    }

    impl SaveFilter for LzoSaveFilter {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the original's cast of a packed block's size"
        )]
        fn write(&mut self, buf: &[u8]) -> Result<(), SaveLoadError> {
            let mut rest = buf;
            loop {
                /* Compress up to LZO_BUFFER_SIZE bytes at once. */
                let (chunk, next) = rest.split_at(rest.len().min(LZO_BUFFER_SIZE));
                let packed = &mut self.block[LZO_HEADER_SIZE..];
                let length = self.lzo.compress(chunk, packed, &mut self.wrkmem);
                let block = &mut self.block[..LZO_HEADER_SIZE + length];
                block[size_of::<u32>()..LZO_HEADER_SIZE]
                    .copy_from_slice(&(length as u32).to_be_bytes());
                let checksum = self.lzo.adler32(0, &block[size_of::<u32>()..]);
                block[..size_of::<u32>()].copy_from_slice(&checksum.to_be_bytes());
                self.chain.write(block)?;

                /* Move to next data chunk. */
                rest = next;
                if rest.is_empty() {
                    return Ok(());
                }
            }
        }

        fn finish(&mut self) -> Result<(), SaveLoadError> {
            self.chain.finish()
        }
    }
}

/// Filter without any compression.
struct NoCompLoadFilter {
    /// Chained to the (savegame) filters.
    chain: Box<dyn LoadFilter>,
}

impl NoCompLoadFilter {
    /// Initialise this filter; `chain` is the next filter in this chain.
    fn create(chain: Box<dyn LoadFilter>) -> Result<Box<dyn LoadFilter>, SaveLoadError> {
        Ok(Box::new(Self { chain }))
    }
}

impl LoadFilter for NoCompLoadFilter {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, SaveLoadError> {
        self.chain.read(buf)
    }

    fn reset(&mut self) {
        self.chain.reset();
    }
}

/// Filter without any compression.
struct NoCompSaveFilter {
    /// Chained to the (savegame) filters.
    chain: Box<dyn SaveFilter>,
}

impl NoCompSaveFilter {
    /// Initialise this filter; `chain` is the next filter in this chain.
    fn create(
        chain: Box<dyn SaveFilter>,
        _compression_level: u8,
    ) -> Result<Box<dyn SaveFilter>, SaveLoadError> {
        Ok(Box::new(Self { chain }))
    }
}

impl SaveFilter for NoCompSaveFilter {
    fn write(&mut self, buf: &[u8]) -> Result<(), SaveLoadError> {
        self.chain.write(buf)
    }

    fn finish(&mut self) -> Result<(), SaveLoadError> {
        self.chain.finish()
    }
}

/// What a call of a library's stream did.
#[cfg(any(feature = "liblzma", feature = "zlib"))]
enum Outcome {
    /// It goes on.
    Ok,
    /// The stream has ended.
    StreamEnd,
    /// Anything else that the library returns.
    Error,
}

/// A step of a library's stream: its outcome, the bytes of the input it took, and the bytes of
/// the output it filled.
#[cfg(any(feature = "liblzma", feature = "zlib"))]
type Step = (Outcome, usize, usize);

/// A library's stream that decompresses.
#[cfg(any(feature = "liblzma", feature = "zlib"))]
trait Decompressor: Sized {
    /// The error message of a failed call.
    const ERROR: &'static str;

    /// Open a stream.
    fn open() -> Option<Self>;

    /// Decompress some of `input` into `output`.
    fn step(&mut self, input: &[u8], output: &mut [u8]) -> Step;
}

/// A library's stream that compresses.
#[cfg(any(feature = "liblzma", feature = "zlib"))]
trait Compressor: Sized {
    /// The error message of a failed call.
    const ERROR: &'static str;

    /// Open a stream with the requested level of compression.
    fn open(compression_level: u8) -> Option<Self>;

    /// Compress some of `input` into `output`; `finish` once there is no more input to come.
    fn step(&mut self, input: &[u8], output: &mut [u8], finish: bool) -> Step;
}

/// `STR_GAME_SAVELOAD_ERROR_BROKEN_INTERNAL_ERROR` with `text`.
#[cfg(any(feature = "liblzma", feature = "lzo", feature = "zlib"))]
fn internal_error(text: &str) -> SaveLoadError {
    SaveLoadError::new(STR_GAME_SAVELOAD_ERROR_BROKEN_INTERNAL_ERROR, text)
}

/// Filter using Zlib or LZMA compression: `ZlibLoadFilter` and `LZMALoadFilter`, whose bodies
/// differ in the library alone.
#[cfg(any(feature = "liblzma", feature = "zlib"))]
struct StreamLoadFilter<D> {
    /// Chained to the (savegame) filters.
    chain: Box<dyn LoadFilter>,
    /// Stream state that we are reading from.
    stream: D,
    /// Buffer for reading from the file.
    fread_buf: Box<[u8]>,
    /// The part of the buffer that the stream has not taken yet.
    unread: std::ops::Range<usize>,
}

#[cfg(any(feature = "liblzma", feature = "zlib"))]
impl<D: Decompressor + 'static> StreamLoadFilter<D> {
    /// Initialise this filter; `chain` is the next filter in this chain.
    fn create(chain: Box<dyn LoadFilter>) -> Result<Box<dyn LoadFilter>, SaveLoadError> {
        let stream = D::open().ok_or_else(|| internal_error("cannot initialize decompressor"))?;
        Ok(Box::new(Self {
            chain,
            stream,
            fread_buf: vec![0; super::MEMORY_CHUNK_SIZE].into_boxed_slice(),
            unread: 0..0,
        }))
    }
}

#[cfg(any(feature = "liblzma", feature = "zlib"))]
impl<D: Decompressor> LoadFilter for StreamLoadFilter<D> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, SaveLoadError> {
        let mut filled = 0;
        loop {
            /* read more bytes from the file? */
            if self.unread.is_empty() {
                self.unread = 0..self.chain.read(&mut self.fread_buf)?;
            }

            /* inflate the data */
            let input = &self.fread_buf[self.unread.clone()];
            let (outcome, read, written) = self.stream.step(input, &mut buf[filled..]);
            self.unread.start += read;
            filled += written;
            match outcome {
                Outcome::Ok if filled != buf.len() => {}
                Outcome::Ok | Outcome::StreamEnd => return Ok(filled),
                Outcome::Error => return Err(internal_error(D::ERROR)),
            }
        }
    }

    fn reset(&mut self) {
        self.chain.reset();
    }
}

/// Filter using Zlib or LZMA compression: `ZlibSaveFilter` and `LZMASaveFilter`, whose bodies
/// differ in the library alone.
#[cfg(any(feature = "liblzma", feature = "zlib"))]
struct StreamSaveFilter<C> {
    /// Chained to the (savegame) filters.
    chain: Box<dyn SaveFilter>,
    /// Stream state that we are writing to.
    stream: C,
    /// Buffer for writing to the file.
    fwrite_buf: Box<[u8]>,
}

#[cfg(any(feature = "liblzma", feature = "zlib"))]
impl<C: Compressor + Send + 'static> StreamSaveFilter<C> {
    /// Initialise this filter; `chain` is the next filter in this chain, and
    /// `compression_level` the requested level of compression.
    fn create(
        chain: Box<dyn SaveFilter>,
        compression_level: u8,
    ) -> Result<Box<dyn SaveFilter>, SaveLoadError> {
        let stream = C::open(compression_level)
            .ok_or_else(|| internal_error("cannot initialize compressor"))?;
        Ok(Box::new(Self {
            chain,
            stream,
            fwrite_buf: vec![0; super::MEMORY_CHUNK_SIZE].into_boxed_slice(),
        }))
    }
}

#[cfg(any(feature = "liblzma", feature = "zlib"))]
impl<C: Compressor> StreamSaveFilter<C> {
    /// Helper loop for writing the data `p`; `finish` ends the stream.
    fn write_loop(&mut self, mut p: &[u8], finish: bool) -> Result<(), SaveLoadError> {
        loop {
            let (outcome, read, written) = self.stream.step(p, &mut self.fwrite_buf, finish);
            p = &p[read..];

            /* bytes were emitted? */
            if written != 0 {
                self.chain.write(&self.fwrite_buf[..written])?;
            }
            match outcome {
                Outcome::Ok if !p.is_empty() || written == self.fwrite_buf.len() => {}
                Outcome::Ok | Outcome::StreamEnd => return Ok(()),
                Outcome::Error => return Err(internal_error(C::ERROR)),
            }
        }
    }
}

#[cfg(any(feature = "liblzma", feature = "zlib"))]
impl<C: Compressor + Send> SaveFilter for StreamSaveFilter<C> {
    fn write(&mut self, buf: &[u8]) -> Result<(), SaveLoadError> {
        self.write_loop(buf, false)
    }

    fn finish(&mut self) -> Result<(), SaveLoadError> {
        self.write_loop(&[], true)?;
        self.chain.finish()
    }
}

/// The streams of the savegame format `zlib`.
#[cfg(feature = "zlib")]
mod zlib_streams {
    use super::{Compressor, Decompressor, Outcome, Step};
    use crate::zlib::{self, Deflate, Flush, Inflate, MAX_WBITS, Status};

    fn step(step: &zlib::Step) -> Step {
        let outcome = match step.status {
            Status::OK => Outcome::Ok,
            Status::STREAM_END => Outcome::StreamEnd,
            _ => Outcome::Error,
        };
        (outcome, step.read, step.written)
    }

    impl Decompressor for Inflate {
        const ERROR: &'static str = "inflate() failed";

        fn open() -> Option<Self> {
            Self::new(MAX_WBITS).ok()
        }

        fn step(&mut self, input: &[u8], output: &mut [u8]) -> Step {
            step(&self.inflate(input, output))
        }
    }

    impl Compressor for Deflate {
        const ERROR: &'static str = "zlib returned error code";

        fn open(compression_level: u8) -> Option<Self> {
            Self::new(i32::from(compression_level), MAX_WBITS).ok()
        }

        fn step(&mut self, input: &[u8], output: &mut [u8], finish: bool) -> Step {
            let flush = if finish {
                Flush::FINISH
            } else {
                Flush::NO_FLUSH
            };
            step(&self.deflate(input, output, flush))
        }
    }
}

/// The streams of the savegame format `lzma`.
#[cfg(feature = "liblzma")]
mod lzma_streams {
    use super::{Compressor, Decompressor, Outcome, Step};
    use crate::lzma::{self, Action, Decoder, Encoder, Status};

    fn step(step: &lzma::Step) -> Step {
        let outcome = match step.status {
            Status::OK => Outcome::Ok,
            Status::STREAM_END => Outcome::StreamEnd,
            _ => Outcome::Error,
        };
        (outcome, step.read, step.written)
    }

    impl Decompressor for Decoder {
        const ERROR: &'static str = "liblzma returned error code";

        fn open() -> Option<Self> {
            /* Allow saves up to 256 MB uncompressed */
            Self::new(1 << 28).ok()
        }

        fn step(&mut self, input: &[u8], output: &mut [u8]) -> Step {
            step(&self.code(input, output))
        }
    }

    impl Compressor for Encoder {
        const ERROR: &'static str = "liblzma returned error code";

        fn open(compression_level: u8) -> Option<Self> {
            Self::new(compression_level).ok()
        }

        fn step(&mut self, input: &[u8], output: &mut [u8], finish: bool) -> Step {
            let action = if finish { Action::FINISH } else { Action::RUN };
            step(&self.code(input, output, action))
        }
    }
}

/// Constructor for a load filter.
type InitLoad = fn(Box<dyn LoadFilter>) -> Result<Box<dyn LoadFilter>, SaveLoadError>;
/// Constructor for a save filter.
type InitWrite = fn(Box<dyn SaveFilter>, u8) -> Result<Box<dyn SaveFilter>, SaveLoadError>;

/// The format for a reader/writer type of a savegame.
pub(crate) struct SaveLoadFormat {
    /// Name of the compressor/decompressor (debug-only).
    pub(crate) name: &'static str,
    /// The 4-letter tag by which it is identified in the savegame.
    pub(crate) tag: [u8; 4],

    /// Constructor for the load filter.
    pub(crate) init_load: Option<InitLoad>,
    /// Constructor for the save filter.
    pub(crate) init_write: Option<InitWrite>,

    /// The minimum compression level of this format.
    pub(crate) min_compression: u8,
    /// The default compression level of this format.
    pub(crate) default_compression: u8,
    /// The maximum compression level of this format.
    pub(crate) max_compression: u8,
}

impl SaveLoadFormat {
    /// A format of a library that this game is built without.
    #[cfg(not(all(feature = "liblzma", feature = "lzo", feature = "zlib")))]
    const fn unavailable(name: &'static str, tag: [u8; 4]) -> Self {
        Self {
            name,
            tag,
            init_load: None,
            init_write: None,
            min_compression: 0,
            default_compression: 0,
            max_compression: 0,
        }
    }
}

pub(crate) const SAVEGAME_TAG_LZO: [u8; 4] = *b"OTTD";
const SAVEGAME_TAG_NONE: [u8; 4] = *b"OTTN";
const SAVEGAME_TAG_ZLIB: [u8; 4] = *b"OTTZ";
const SAVEGAME_TAG_LZMA: [u8; 4] = *b"OTTX";

/// The different saveload formats known/understood by OpenTTD.
pub(crate) static SAVELOAD_FORMATS: [SaveLoadFormat; 4] = [
    /* Roughly 75% larger than zlib level 6 at only ~7% of the CPU usage. */
    #[cfg(feature = "lzo")]
    SaveLoadFormat {
        name: "lzo",
        tag: SAVEGAME_TAG_LZO,
        init_load: Some(lzo_format::LzoLoadFilter::create),
        init_write: Some(lzo_format::LzoSaveFilter::create),
        min_compression: 0,
        default_compression: 0,
        max_compression: 0,
    },
    #[cfg(not(feature = "lzo"))]
    SaveLoadFormat::unavailable("lzo", SAVEGAME_TAG_LZO),
    /* Roughly 5 times larger at only 1% of the CPU usage over zlib level 6. */
    SaveLoadFormat {
        name: "none",
        tag: SAVEGAME_TAG_NONE,
        init_load: Some(NoCompLoadFilter::create),
        init_write: Some(NoCompSaveFilter::create),
        min_compression: 0,
        default_compression: 0,
        max_compression: 0,
    },
    /* After level 6 the speed reduction is significant (1.5x to 2.5x slower per level), but the reduction in filesize is
     * fairly insignificant (~1% for each step). Lower levels become ~5-10% bigger by each level than level 6 while level
     * 1 is "only" 3 times as fast. Level 0 results in uncompressed savegames at about 8 times the cost of "none". */
    #[cfg(feature = "zlib")]
    SaveLoadFormat {
        name: "zlib",
        tag: SAVEGAME_TAG_ZLIB,
        init_load: Some(StreamLoadFilter::<crate::zlib::Inflate>::create),
        init_write: Some(StreamSaveFilter::<crate::zlib::Deflate>::create),
        min_compression: 0,
        default_compression: 6,
        max_compression: 9,
    },
    #[cfg(not(feature = "zlib"))]
    SaveLoadFormat::unavailable("zlib", SAVEGAME_TAG_ZLIB),
    /* Level 2 compression is speed wise as fast as zlib level 6 compression (old default), but results in ~10% smaller saves.
     * Higher compression levels are possible, and might improve savegame size by up to 25%, but are also up to 10 times slower.
     * The next significant reduction in file size is at level 4, but that is already 4 times slower. Level 3 is primarily 50%
     * slower while not improving the filesize, while level 0 and 1 are faster, but don't reduce savegame size much.
     * It's OTTX and not e.g. OTTL because liblzma is part of xz-utils and .tar.xz is preferred over .tar.lzma. */
    #[cfg(feature = "liblzma")]
    SaveLoadFormat {
        name: "lzma",
        tag: SAVEGAME_TAG_LZMA,
        init_load: Some(StreamLoadFilter::<crate::lzma::Decoder>::create),
        init_write: Some(StreamSaveFilter::<crate::lzma::Encoder>::create),
        min_compression: 0,
        default_compression: 2,
        max_compression: 9,
    },
    #[cfg(not(feature = "liblzma"))]
    SaveLoadFormat::unavailable("lzma", SAVEGAME_TAG_LZMA),
];

#[cfg(test)]
mod tests {
    use super::{SaveLoadError, SaveLoadVersion, lzo_header};

    /// A block's header with the size `size` in the file's byte order.
    fn header(size: u32) -> [u8; 8] {
        let mut header = [0x12, 0x34, 0x56, 0x78, 0, 0, 0, 0];
        header[4..].copy_from_slice(&size.to_be_bytes());
        header
    }

    /// The original refuses a size from that of its buffer on, 8,779 bytes, though it needs four
    /// bytes more than the size.
    #[test]
    fn an_lzo_block_is_smaller_than_the_originals_buffer() {
        let version = SaveLoadVersion::SAVEGAME_VERSION;
        assert_eq!(lzo_header(header(8778), version), Ok((0x1234_5678, 8778)));
        assert_eq!(
            lzo_header(header(8779), version),
            Err(SaveLoadError::corrupt("Inconsistent size"))
        );
    }
}
