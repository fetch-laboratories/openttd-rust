/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The installed liblzma: the calls of `lzma.h` that the savegame format `lzma` and the texts in
//! `.xz` files make, over two streams that each end with their value.
//!
//! The feature `liblzma` builds this module, and `CMake` sets it where it finds the library. A
//! stream takes its input and output as slices for one call, so the library keeps no pointer to
//! either of them between calls.

use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::ptr::{NonNull, null, null_mut};

/// `lzma_stream`.
#[repr(C)]
struct Stream {
    next_in: *const u8,
    avail_in: usize,
    total_in: u64,
    next_out: *mut u8,
    avail_out: usize,
    total_out: u64,
    allocator: *const c_void,
    internal: *mut c_void,
    reserved_ptr: [*mut c_void; 4],
    seek_pos: u64,
    reserved_int2: u64,
    reserved_int3: usize,
    reserved_int4: usize,
    reserved_enum: [c_uint; 2],
}

/// `lzma_ret`: what a call of the library returns.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Status(c_int);
impl Status {
    /// `LZMA_OK`.
    pub(crate) const OK: Self = Self(0);
    /// `LZMA_STREAM_END`.
    pub(crate) const STREAM_END: Self = Self(1);
    /// `LZMA_BUF_ERROR`.
    pub(crate) const BUF_ERROR: Self = Self(10);
}

/// `lzma_action`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Action(c_int);
impl Action {
    /// `LZMA_RUN`.
    pub(crate) const RUN: Self = Self(0);
    /// `LZMA_FINISH`.
    pub(crate) const FINISH: Self = Self(3);
}

/// `LZMA_CONCATENATED`: the input may hold several streams, one after the other.
pub(crate) const CONCATENATED: u32 = 0x08;

/// `LZMA_CHECK_CRC32`.
const CHECK_CRC32: c_int = 1;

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

/// An open stream, in memory of its own: only this value holds the record's address.
struct Coder(NonNull<Stream>);

// SAFETY: The value alone owns its record and the state behind it, which the library ties to no
// thread.
#[expect(unsafe_code, reason = "the library's streams belong to no thread")]
unsafe impl Send for Coder {}

impl Coder {
    /// Open a stream, which starts as `LZMA_STREAM_INIT`, with a call of the library.
    fn open(start: impl FnOnce(*mut Stream) -> c_int) -> Result<Self, Status> {
        let stream = Self(NonNull::from(Box::leak(Box::new(Stream {
            next_in: null(),
            avail_in: 0,
            total_in: 0,
            next_out: null_mut(),
            avail_out: 0,
            total_out: 0,
            allocator: null(),
            internal: null_mut(),
            reserved_ptr: [null_mut(); 4],
            seek_pos: 0,
            reserved_int2: 0,
            reserved_int3: 0,
            reserved_int4: 0,
            reserved_enum: [0; 2],
        }))));
        let status = Status(start(stream.0.as_ptr()));
        if status == Status::OK {
            Ok(stream)
        } else {
            Err(status)
        }
    }

    /// `lzma_code` on `input` and `output`.
    #[expect(unsafe_code, reason = "a call of the library on the open stream")]
    fn code(&mut self, input: &[u8], output: &mut [u8], action: Action) -> Step {
        unsafe extern "C" {
            fn lzma_code(strm: *mut Stream, action: c_int) -> c_int;
        }
        let stream = self.0.as_ptr();
        // SAFETY: The stream is open and only this value reaches its record, to which no
        // reference is held. The library gets buffers of the lengths stated.
        unsafe {
            (*stream).next_in = input.as_ptr();
            (*stream).avail_in = input.len();
            (*stream).next_out = output.as_mut_ptr();
            (*stream).avail_out = output.len();
            let status = Status(lzma_code(stream, action.0));
            let step = Step {
                status,
                read: input.len() - (*stream).avail_in,
                written: output.len() - (*stream).avail_out,
            };
            // The buffers end with this call.
            (*stream).next_in = null();
            (*stream).avail_in = 0;
            (*stream).next_out = null_mut();
            (*stream).avail_out = 0;
            step
        }
    }
}

impl Drop for Coder {
    #[expect(
        unsafe_code,
        reason = "ends the stream and frees the record this value owns"
    )]
    fn drop(&mut self) {
        unsafe extern "C" {
            fn lzma_end(strm: *mut Stream);
        }
        // SAFETY: `open` made the record from a box and set it as the library's initial value,
        // which `lzma_end` also takes. Afterwards the library no longer points at it.
        unsafe {
            lzma_end(self.0.as_ptr());
            drop(Box::from_raw(self.0.as_ptr()));
        }
    }
}

/// A stream that compresses.
pub(crate) struct Encoder(Coder);

impl Encoder {
    /// `lzma_easy_encoder` with the preset `level` and `LZMA_CHECK_CRC32`.
    #[expect(unsafe_code, reason = "opens a stream of the library")]
    pub(crate) fn new(level: u8) -> Result<Self, Status> {
        unsafe extern "C" {
            fn lzma_easy_encoder(strm: *mut Stream, preset: u32, check: c_int) -> c_int;
        }
        // SAFETY: `open` gives the call a record with the library's initial value.
        Coder::open(|stream| unsafe { lzma_easy_encoder(stream, u32::from(level), CHECK_CRC32) })
            .map(Self)
    }

    /// `lzma_code`.
    pub(crate) fn code(&mut self, input: &[u8], output: &mut [u8], action: Action) -> Step {
        self.0.code(input, output, action)
    }
}

/// A stream that decompresses.
pub(crate) struct Decoder(Coder);

impl Decoder {
    /// `lzma_auto_decoder` with the `flags`, which takes at most `memory_limit` bytes.
    #[expect(unsafe_code, reason = "opens a stream of the library")]
    pub(crate) fn new(memory_limit: u64, flags: u32) -> Result<Self, Status> {
        unsafe extern "C" {
            fn lzma_auto_decoder(strm: *mut Stream, memlimit: u64, flags: u32) -> c_int;
        }
        // SAFETY: As in `Encoder::new`.
        Coder::open(|stream| unsafe { lzma_auto_decoder(stream, memory_limit, flags) }).map(Self)
    }

    /// `lzma_code`.
    pub(crate) fn code(&mut self, input: &[u8], output: &mut [u8], action: Action) -> Step {
        self.0.code(input, output, action)
    }
}

/// `lzma_version_string`: the version of the installed library.
#[expect(unsafe_code, reason = "a call of the library without arguments")]
pub(crate) fn version() -> &'static CStr {
    unsafe extern "C" {
        fn lzma_version_string() -> *const c_char;
    }
    // SAFETY: The call has no precondition, and gives a constant of the library.
    unsafe { CStr::from_ptr(lzma_version_string()) }
}
