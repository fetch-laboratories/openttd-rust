/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The installed LZO library: the calls of `lzo1x.h` that the savegame format `lzo` makes.
//!
//! The feature `lzo` builds this module, and `CMake` sets it where it finds the library. The
//! library keeps no pointer to a buffer between calls.

use std::ffi::{c_char, c_int, c_long, c_short, c_uint, c_void};
use std::ptr::null_mut;

/// `LZO_VERSION` of the release whose header the declarations here follow. The library reads it
/// only to refuse 0.
const VERSION: c_uint = 0x20a0;
/// `LZO_E_OK`.
const OK: c_int = 0;
/// The entries of `LZO1X_1_MEM_COMPRESS`, each of `lzo_sizeof_dict_t` bytes: a pointer's size.
const DICTIONARY_ENTRIES: usize = 16384;

/// A successful `lzo_init`, which every other call of the library needs first.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lzo(());

impl Lzo {
    /// `lzo_init`, a macro that has the library compare the sizes of the caller's types with its
    /// own; `None` where it refuses them.
    #[expect(unsafe_code, reason = "a call of the library without a precondition")]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "sizes of single values, which lzoconf.h also casts to int"
    )]
    pub(crate) fn init() -> Option<Self> {
        unsafe extern "C" {
            fn __lzo_init_v2(
                version: c_uint,
                short: c_int,
                int: c_int,
                long: c_int,
                lzo_uint32: c_int,
                lzo_uint: c_int,
                dictionary: c_int,
                char_pointer: c_int,
                void_pointer: c_int,
                callback: c_int,
            ) -> c_int;
        }
        /// `lzo_callback_t`.
        #[repr(C)]
        struct Callback {
            alloc: *mut c_void,
            free: *mut c_void,
            progress: *mut c_void,
            user1: *mut c_void,
            user2: usize,
            user3: usize,
        }
        // SAFETY: The call takes numbers alone.
        let status = unsafe {
            __lzo_init_v2(
                VERSION,
                size_of::<c_short>() as c_int,
                size_of::<c_int>() as c_int,
                size_of::<c_long>() as c_int,
                size_of::<u32>() as c_int,
                size_of::<usize>() as c_int,
                size_of::<*mut u8>() as c_int,
                size_of::<*mut c_char>() as c_int,
                size_of::<*mut c_void>() as c_int,
                size_of::<Callback>() as c_int,
            )
        };
        (status == OK).then_some(Self(()))
    }

    /// `lzo_adler32`: the checksum `c` of some bytes, continued over `data`.
    #[expect(unsafe_code, reason = "a call of the library on live bytes")]
    pub(crate) fn adler32(self, c: u32, data: &[u8]) -> u32 {
        unsafe extern "C" {
            fn lzo_adler32(c: u32, buf: *const u8, len: usize) -> u32;
        }
        // SAFETY: `data` is readable for its length.
        unsafe { lzo_adler32(c, data.as_ptr(), data.len()) }
    }

    /// `lzo1x_decompress_safe`: unpack the block `input` into `output`. Returns the number of
    /// bytes unpacked, or `None` for a block that does not unpack or does not fit.
    #[expect(unsafe_code, reason = "a call of the library on live buffers")]
    pub(crate) fn decompress(self, input: &[u8], output: &mut [u8]) -> Option<usize> {
        unsafe extern "C" {
            fn lzo1x_decompress_safe(
                src: *const u8,
                src_len: usize,
                dst: *mut u8,
                dst_len: *mut usize,
                wrkmem: *mut c_void,
            ) -> c_int;
        }
        let mut length = output.len();
        // SAFETY: `input` is readable and `output` writable for their lengths, which this call
        // keeps to, and it uses no work memory.
        let status = unsafe {
            lzo1x_decompress_safe(
                input.as_ptr(),
                input.len(),
                output.as_mut_ptr(),
                &raw mut length,
                null_mut(),
            )
        };
        (status == OK).then_some(length)
    }

    /// The most bytes that a block of `length` bytes can pack into, from the library's
    /// documentation.
    pub(crate) const fn bound(length: usize) -> usize {
        length + length / 16 + 64 + 3
    }

    /// `lzo1x_1_compress`: pack `input` into `output`, which holds at least [`Self::bound`] of
    /// its length. Returns the packed length.
    #[expect(unsafe_code, reason = "a call of the library on live buffers")]
    pub(crate) fn compress(
        self,
        input: &[u8],
        output: &mut [u8],
        wrkmem: &mut WorkMemory,
    ) -> usize {
        unsafe extern "C" {
            fn lzo1x_1_compress(
                src: *const u8,
                src_len: usize,
                dst: *mut u8,
                dst_len: *mut usize,
                wrkmem: *mut c_void,
            ) -> c_int;
        }
        let output = &mut output[..Self::bound(input.len())];
        let mut length = 0;
        // SAFETY: `input` is readable for its length, the library writes no more than the bound
        // that `output` holds, and the work memory has the size and alignment it asks for. It
        // always succeeds.
        unsafe {
            lzo1x_1_compress(
                input.as_ptr(),
                input.len(),
                output.as_mut_ptr(),
                &raw mut length,
                wrkmem.0.as_mut_ptr().cast(),
            )
        };
        length
    }
}

/// `LZO1X_1_MEM_COMPRESS` bytes of memory for [`Lzo::compress`].
pub(crate) struct WorkMemory(Box<[usize]>);

impl WorkMemory {
    pub(crate) fn new() -> Self {
        Self(vec![0; DICTIONARY_ENTRIES].into_boxed_slice())
    }
}
