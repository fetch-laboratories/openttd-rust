/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The installed zlib: the calls of `zlib.h` that the game's formats make, over two streams that
//! each end with their value.
//!
//! The feature `zlib` builds this module, and `CMake` sets it where it finds the library. A
//! stream takes its input and output as slices for one call, so the library keeps no pointer to
//! either of them between calls.

use std::ffi::{CStr, c_char, c_int, c_uint, c_ulong, c_void};
use std::ptr::null_mut;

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
const DEFAULT_COMPRESSION: c_int = -1;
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

impl Stream {
    /// A stream without buffers, which uses the library's own allocator.
    const fn new() -> Self {
        Self {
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
        }
    }

    /// Run one call of the library on `input` and `output`.
    fn step(
        &mut self,
        input: &[u8],
        output: &mut [u8],
        call: impl FnOnce(&mut Self) -> c_int,
    ) -> Step {
        let (avail_in, avail_out) = (bounded(input.len()), bounded(output.len()));
        self.next_in = input.as_ptr();
        self.avail_in = avail_in;
        self.next_out = output.as_mut_ptr();
        self.avail_out = avail_out;
        let status = Status(call(self));
        let step = Step {
            status,
            read: (avail_in - self.avail_in) as usize,
            written: (avail_out - self.avail_out) as usize,
        };
        // The buffers end with this call.
        self.next_in = std::ptr::null();
        self.avail_in = 0;
        self.next_out = null_mut();
        self.avail_out = 0;
        step
    }

    /// `msg`: the library's text for its last error.
    #[expect(unsafe_code, reason = "a view of the library's constant text")]
    fn message(&self) -> Option<&'static CStr> {
        // SAFETY: The library points `msg` at nothing or at one of its string constants.
        (!self.msg.is_null()).then(|| unsafe { CStr::from_ptr(self.msg) })
    }
}

/// A stream that compresses. Its record is boxed because the library's state points back at it.
pub(crate) struct Deflate(Box<Stream>);

impl Deflate {
    /// `deflateInit2` with the default level, memory and strategy, and a window of
    /// `1 << window_bits` bytes. `deflateInit` is the same with [`MAX_WBITS`].
    #[expect(unsafe_code, reason = "opens a stream of the library")]
    pub(crate) fn new(window_bits: c_int) -> Result<Self, Status> {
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
        let mut stream = Box::new(Stream::new());
        // SAFETY: The stream is the library's record, which stays in its box until it is ended.
        let status = Status(unsafe {
            deflateInit2_(
                &raw mut *stream,
                DEFAULT_COMPRESSION,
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
        unsafe { deflateEnd(&raw mut *self.0) };
    }
}

/// A stream that decompresses, boxed likewise.
pub(crate) struct Inflate(Box<Stream>);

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
        let mut stream = Box::new(Stream::new());
        // SAFETY: As in `Deflate::new`.
        let status = Status(unsafe {
            inflateInit2_(&raw mut *stream, window_bits, VERSION.as_ptr(), STREAM_SIZE)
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
        unsafe { inflateEnd(&raw mut *self.0) };
    }
}

/// `crc32`: the checksum `crc` of some bytes, continued over `data`. That of no bytes is 0.
#[expect(unsafe_code, reason = "a call of the library on live bytes")]
#[cfg_attr(
    not(any(windows, target_pointer_width = "32")),
    expect(
        clippy::cast_possible_truncation,
        reason = "a checksum of 32 bits in the library's unsigned long"
    )
)]
#[cfg_attr(
    any(windows, target_pointer_width = "32"),
    expect(
        clippy::unnecessary_cast,
        reason = "the library's unsigned long has 32 bits here"
    )
)]
pub(crate) fn crc32(mut crc: u32, data: &[u8]) -> u32 {
    unsafe extern "C" {
        #[link_name = "crc32"]
        fn zlib_crc32(crc: c_ulong, buf: *const u8, len: c_uint) -> c_ulong;
    }
    for part in data.chunks(c_uint::MAX as usize) {
        // SAFETY: `part` is readable for its length, which a `uInt` holds.
        crc = unsafe { zlib_crc32(c_ulong::from(crc), part.as_ptr(), bounded(part.len())) } as u32;
    }
    crc
}
