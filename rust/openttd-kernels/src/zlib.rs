/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The installed zlib: the calls of `zlib.h` that the game's formats make, over two streams that
//! each end with their value, and the reader of a `.gz` file.
//!
//! The feature `zlib` builds this module, and `CMake` sets it where it finds the library. A
//! stream takes its input and output as slices for one call, so the library keeps no pointer to
//! either of them between calls.

use std::ffi::{CStr, c_char, c_int, c_uint, c_ulong, c_void};
use std::ptr::{NonNull, null_mut};

/// `z_stream`.
#[repr(C)]
struct Stream {
    next_in: *const u8,
    avail_in: c_uint,
    total_in: c_ulong,
    next_out: *mut u8,
    avail_out: c_uint,
    total_out: c_ulong,
    msg: *const c_char,
    state: *mut c_void,
    zalloc: Option<unsafe extern "C" fn(*mut c_void, c_uint, c_uint) -> *mut c_void>,
    zfree: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
    opaque: *mut c_void,
    data_type: c_int,
    adler: c_ulong,
    reserved: c_ulong,
}

/// What a call of the library returns.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Status(c_int);
impl Status {
    /// `Z_OK`.
    pub(crate) const OK: Self = Self(0);
    /// `Z_STREAM_END`.
    pub(crate) const STREAM_END: Self = Self(1);
    /// `Z_NEED_DICT`.
    pub(crate) const NEED_DICT: Self = Self(2);
    /// `Z_STREAM_ERROR`.
    pub(crate) const STREAM_ERROR: Self = Self(-2);
    /// `Z_DATA_ERROR`.
    pub(crate) const DATA_ERROR: Self = Self(-3);
    /// `Z_MEM_ERROR`.
    pub(crate) const MEM_ERROR: Self = Self(-4);
    /// `Z_BUF_ERROR`.
    pub(crate) const BUF_ERROR: Self = Self(-5);
}

/// How much of what it holds back a call writes out.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Flush(c_int);
impl Flush {
    /// `Z_NO_FLUSH`.
    pub(crate) const NO_FLUSH: Self = Self(0);
    /// `Z_SYNC_FLUSH`.
    pub(crate) const SYNC_FLUSH: Self = Self(2);
    /// `Z_FINISH`.
    pub(crate) const FINISH: Self = Self(4);
}

/// `Z_DEFAULT_COMPRESSION`.
pub(crate) const DEFAULT_COMPRESSION: c_int = -1;
/// `Z_DEFLATED`.
const DEFLATED: c_int = 8;
/// `DEF_MEM_LEVEL`.
const DEFAULT_MEM_LEVEL: c_int = 8;
/// `Z_DEFAULT_STRATEGY`.
const DEFAULT_STRATEGY: c_int = 0;
/// `MAX_WBITS`: a window of 32 KiB, the largest there is.
pub(crate) const MAX_WBITS: c_int = 15;
/// The part of `ZLIB_VERSION` that the library compares with its own: the major version.
const VERSION: &CStr = c"1";
/// `sizeof(z_stream)`, which the library compares with its own.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "a size of about a hundred bytes, which zlib.h also passes as int"
)]
const STREAM_SIZE: c_int = size_of::<Stream>() as c_int;

/// What one call did.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Step {
    /// What it returned.
    pub(crate) status: Status,
    /// The bytes of the input it took.
    pub(crate) read: usize,
    /// The bytes of the output it filled.
    pub(crate) written: usize,
}

/// A length as `uInt`; what is longer is left for the next call.
fn bounded(length: usize) -> c_uint {
    c_uint::try_from(length).unwrap_or(c_uint::MAX)
}

/// The library's record in memory of its own. The library's state points back at the record, so
/// it is read and written only through the pointer that the library got.
struct Record(NonNull<Stream>);

impl Record {
    /// A stream without buffers, which uses the library's own allocator.
    fn new() -> Self {
        let stream = Box::new(Stream {
            next_in: std::ptr::null(),
            avail_in: 0,
            total_in: 0,
            next_out: null_mut(),
            avail_out: 0,
            total_out: 0,
            msg: std::ptr::null(),
            state: null_mut(),
            zalloc: None,
            zfree: None,
            opaque: null_mut(),
            data_type: 0,
            adler: 0,
            reserved: 0,
        });
        Self(NonNull::from(Box::leak(stream)))
    }

    /// Run one call of the library on `input` and `output`.
    #[expect(unsafe_code, reason = "fields of the record this value owns")]
    fn step(
        &mut self,
        input: &[u8],
        output: &mut [u8],
        call: impl FnOnce(*mut Stream) -> c_int,
    ) -> Step {
        let stream = self.0.as_ptr();
        let (avail_in, avail_out) = (bounded(input.len()), bounded(output.len()));
        // SAFETY: The record is live and only this value reaches it. No reference to it is held
        // over the call, in which the library uses it.
        unsafe {
            (*stream).next_in = input.as_ptr();
            (*stream).avail_in = avail_in;
            (*stream).next_out = output.as_mut_ptr();
            (*stream).avail_out = avail_out;
            let status = Status(call(stream));
            let step = Step {
                status,
                read: (avail_in - (*stream).avail_in) as usize,
                written: (avail_out - (*stream).avail_out) as usize,
            };
            // The buffers end with this call.
            (*stream).next_in = std::ptr::null();
            (*stream).avail_in = 0;
            (*stream).next_out = null_mut();
            (*stream).avail_out = 0;
            step
        }
    }

    /// `msg`: the library's text for its last error.
    #[expect(unsafe_code, reason = "a view of the library's constant text")]
    fn message(&self) -> Option<&'static CStr> {
        // SAFETY: The record is live, and the library points `msg` at nothing or at one of its
        // string constants.
        unsafe {
            let msg = (*self.0.as_ptr()).msg;
            (!msg.is_null()).then(|| CStr::from_ptr(msg))
        }
    }
}

impl Drop for Record {
    #[expect(unsafe_code, reason = "frees the record this value owns")]
    fn drop(&mut self) {
        // SAFETY: `new` made the record from a box. Its stream has ended or was never opened, so
        // the library no longer points at it.
        drop(unsafe { Box::from_raw(self.0.as_ptr()) });
    }
}

/// A stream that compresses.
pub(crate) struct Deflate(Record);

// SAFETY: The value alone owns its record and the state behind it, which the library ties to no
// thread.
#[expect(unsafe_code, reason = "the library's streams belong to no thread")]
unsafe impl Send for Deflate {}

impl Deflate {
    /// `deflateInit2` with the compression `level`, the default memory and strategy, and a window
    /// of `1 << window_bits` bytes. `deflateInit` is the same with [`MAX_WBITS`].
    #[expect(unsafe_code, reason = "opens a stream of the library")]
    pub(crate) fn new(level: c_int, window_bits: c_int) -> Result<Self, Status> {
        unsafe extern "C" {
            fn deflateInit2_(
                strm: *mut Stream,
                level: c_int,
                method: c_int,
                window_bits: c_int,
                mem_level: c_int,
                strategy: c_int,
                version: *const c_char,
                stream_size: c_int,
            ) -> c_int;
        }
        let stream = Record::new();
        // SAFETY: The stream is the library's record, which stays in its place until it is ended.
        let status = Status(unsafe {
            deflateInit2_(
                stream.0.as_ptr(),
                level,
                DEFLATED,
                window_bits,
                DEFAULT_MEM_LEVEL,
                DEFAULT_STRATEGY,
                VERSION.as_ptr(),
                STREAM_SIZE,
            )
        });
        if status == Status::OK {
            Ok(Self(stream))
        } else {
            Err(status)
        }
    }

    /// `deflate`.
    #[expect(unsafe_code, reason = "a call of the library on the open stream")]
    pub(crate) fn deflate(&mut self, input: &[u8], output: &mut [u8], flush: Flush) -> Step {
        unsafe extern "C" {
            fn deflate(strm: *mut Stream, flush: c_int) -> c_int;
        }
        // SAFETY: The stream is open, and `step` gives it buffers of the lengths it states.
        self.0
            .step(input, output, |stream| unsafe { deflate(stream, flush.0) })
    }

    /// The library's text for its last error.
    pub(crate) fn message(&self) -> Option<&'static CStr> {
        self.0.message()
    }
}

impl Drop for Deflate {
    #[expect(unsafe_code, reason = "ends the stream this value owns")]
    fn drop(&mut self) {
        unsafe extern "C" {
            fn deflateEnd(strm: *mut Stream) -> c_int;
        }
        // SAFETY: The value owns the open stream and ends it once.
        unsafe { deflateEnd(self.0.0.as_ptr()) };
    }
}

/// A stream that decompresses.
pub(crate) struct Inflate(Record);

impl Inflate {
    /// `inflateInit2` with a window of `1 << window_bits` bytes, or with 0 of the size that the
    /// data states. `inflateInit` is the same with [`MAX_WBITS`].
    #[expect(unsafe_code, reason = "opens a stream of the library")]
    pub(crate) fn new(window_bits: c_int) -> Result<Self, Status> {
        unsafe extern "C" {
            fn inflateInit2_(
                strm: *mut Stream,
                window_bits: c_int,
                version: *const c_char,
                stream_size: c_int,
            ) -> c_int;
        }
        let stream = Record::new();
        // SAFETY: As in `Deflate::new`.
        let status = Status(unsafe {
            inflateInit2_(
                stream.0.as_ptr(),
                window_bits,
                VERSION.as_ptr(),
                STREAM_SIZE,
            )
        });
        if status == Status::OK {
            Ok(Self(stream))
        } else {
            Err(status)
        }
    }

    /// `inflate` with `Z_NO_FLUSH`.
    #[expect(unsafe_code, reason = "a call of the library on the open stream")]
    pub(crate) fn inflate(&mut self, input: &[u8], output: &mut [u8]) -> Step {
        unsafe extern "C" {
            fn inflate(strm: *mut Stream, flush: c_int) -> c_int;
        }
        // SAFETY: The stream is open, and `step` gives it buffers of the lengths it states.
        self.0.step(input, output, |stream| unsafe {
            inflate(stream, Flush::NO_FLUSH.0)
        })
    }

    /// The library's text for its last error.
    pub(crate) fn message(&self) -> Option<&'static CStr> {
        self.0.message()
    }
}

impl Drop for Inflate {
    #[expect(unsafe_code, reason = "ends the stream this value owns")]
    fn drop(&mut self) {
        unsafe extern "C" {
            fn inflateEnd(strm: *mut Stream) -> c_int;
        }
        // SAFETY: The value owns the open stream and ends it once.
        unsafe { inflateEnd(self.0.0.as_ptr()) };
    }
}

/// `crc32`: the checksum `crc` of some bytes, continued over `data`. That of no bytes is 0.
#[expect(unsafe_code, reason = "a call of the library on live bytes")]
pub(crate) fn crc32(mut crc: u32, data: &[u8]) -> u32 {
    unsafe extern "C" {
        #[link_name = "crc32"]
        fn zlib_crc32(crc: c_ulong, buf: *const u8, len: c_uint) -> c_ulong;
    }
    for part in data.chunks(c_uint::MAX as usize) {
        // SAFETY: `part` is readable for its length, which a `uInt` holds.
        let sum = unsafe { zlib_crc32(c_ulong::from(crc), part.as_ptr(), bounded(part.len())) };
        // The low 32 bits of a `uLong`, which has no more on Windows.
        let [a, b, c, d, ..] = sum.to_le_bytes();
        crc = u32::from_le_bytes([a, b, c, d]);
    }
    crc
}

/// `zlibVersion`: the version of the installed library.
#[expect(unsafe_code, reason = "a call of the library without arguments")]
pub(crate) fn version() -> &'static CStr {
    unsafe extern "C" {
        fn zlibVersion() -> *const c_char;
    }
    // SAFETY: The call has no precondition, and gives a constant of the library.
    unsafe { CStr::from_ptr(zlibVersion()) }
}
/// A `gzFile` for reading, which closes its file with its value.
pub(crate) struct GzFile(NonNull<c_void>);

impl GzFile {
    /// `gzdopen(dup(fileno(file)), "rb")`: read what `file` holds through a descriptor of its own.
    #[expect(unsafe_code, reason = "calls of the C runtime and the library")]
    pub(crate) fn duplicate(file: &crate::stdio::FileHandle) -> Option<Self> {
        unsafe extern "C" {
            #[cfg_attr(windows, link_name = "_fileno")]
            fn fileno(file: *mut c_void) -> c_int;
            #[cfg_attr(windows, link_name = "_dup")]
            fn dup(descriptor: c_int) -> c_int;
            #[cfg_attr(windows, link_name = "_close")]
            fn close(descriptor: c_int) -> c_int;
            fn gzdopen(descriptor: c_int, mode: *const c_char) -> *mut c_void;
        }
        // SAFETY: The handle's open file.
        let descriptor = unsafe { dup(fileno(file.as_ptr())) };
        // SAFETY: The mode is terminated; the library refuses a descriptor of -1.
        let fin = NonNull::new(unsafe { gzdopen(descriptor, c"rb".as_ptr()) });
        if fin.is_none() && descriptor != -1 {
            /* Failing gzdopen does not close the passed file descriptor. */
            // SAFETY: The duplicate, which nothing else uses.
            unsafe { close(descriptor) };
        }
        fin.map(Self)
    }

    /// `gzread`: the number of bytes read, 0 at the end or after an error, or -1.
    #[expect(unsafe_code, reason = "a call of the library")]
    pub(crate) fn read(&mut self, buffer: &mut [u8]) -> c_int {
        unsafe extern "C" {
            fn gzread(file: *mut c_void, buffer: *mut u8, length: c_uint) -> c_int;
        }
        // SAFETY: The live file, and a buffer that is writable for its length.
        unsafe { gzread(self.0.as_ptr(), buffer.as_mut_ptr(), bounded(buffer.len())) }
    }

    /// `gzerror`: the last error.
    #[expect(unsafe_code, reason = "a call of the library")]
    pub(crate) fn error(&mut self) -> Status {
        unsafe extern "C" {
            fn gzerror(file: *mut c_void, number: *mut c_int) -> *const c_char;
        }
        let mut number = 0;
        // SAFETY: The live file, and a number to write to.
        unsafe { gzerror(self.0.as_ptr(), &raw mut number) };
        Status(number)
    }
}

impl Drop for GzFile {
    #[expect(unsafe_code, reason = "closes the file the value owns")]
    fn drop(&mut self) {
        unsafe extern "C" {
            fn gzclose(file: *mut c_void) -> c_int;
        }
        // SAFETY: The value gives its open file up, which is closed once.
        unsafe { gzclose(self.0.as_ptr()) };
    }
}
