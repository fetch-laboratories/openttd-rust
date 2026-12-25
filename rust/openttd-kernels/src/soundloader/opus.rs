/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Loading of opus sounds (`soundloader_opus.cpp`), through the installed `opusfile` library.
//!
//! The feature `opusfile` builds this module, and `CMake` sets it where it finds the library.

use crate::debug::debug;
use crate::random_access_file_type::RandomAccessFile;
use crate::sound_type::SoundEntry;
use crate::stdio::SEEK_SET;
use std::ffi::{c_int, c_void};
use std::marker::PhantomData;

/// `OpusFile` always decodes at 48kHz.
const OPUS_SAMPLE_RATE: u16 = 48000;
/// `OpusFile` `op_read()` uses 16 bits per sample.
const OPUS_SAMPLE_BITS: u8 = 16;

/// For good results, you will need at least 57 bytes (for a pure Opus-only stream).
const MIN_OPUS_FILE_SIZE: usize = 57;

/// It is recommended that this be large enough for at least 120 ms of data at 48 kHz per channel (5760 values per channel).
/// Smaller buffers will simply return less data, possibly consuming more memory to buffer the data internally.
const DECODE_BUFFER_SAMPLES: usize = 5760 * 2;
const DECODE_BUFFER_BYTES: usize = DECODE_BUFFER_SAMPLES * size_of::<i16>();

/// `AutoRelease<OggOpusFile, op_free>`: an open stream, which reads the bytes it borrows until it
/// is freed.
struct OggOpusFile<'a> {
    of: *mut c_void,
    data: PhantomData<&'a [u8]>,
}

impl<'a> OggOpusFile<'a> {
    /// `op_open_memory`: `None` where it reports an error.
    #[expect(unsafe_code, reason = "opens a stream of the library")]
    fn open_memory(data: &'a [u8]) -> Option<Self> {
        unsafe extern "C" {
            fn op_open_memory(data: *const u8, size: usize, error: *mut c_int) -> *mut c_void;
        }
        let mut error = 0;
        // SAFETY: `data` is readable for its length and outlives the stream.
        let of = unsafe { op_open_memory(data.as_ptr(), data.len(), &raw mut error) };
        let stream = Self {
            of,
            data: PhantomData,
        };
        (error == 0).then_some(stream)
    }

    /// `op_read`: decode into `buffer`. Returns the number of samples read per channel, 0 at the
    /// end or a negative error, and the index of the link they came from.
    ///
    /// The library counts the size of the buffer in values. The original passes its size in
    /// bytes, which no packet of one or two channels reaches; a sound with more is refused.
    #[expect(unsafe_code, reason = "a call of the library on the open stream")]
    fn read(&mut self, buffer: &mut [i16]) -> (c_int, c_int) {
        unsafe extern "C" {
            fn op_read(of: *mut c_void, pcm: *mut i16, buf_size: c_int, li: *mut c_int) -> c_int;
        }
        let size = c_int::try_from(buffer.len()).unwrap_or(c_int::MAX);
        let mut link_index = 0;
        // SAFETY: The stream is open, and `buffer` is writable for `size` values.
        let read = unsafe { op_read(self.of, buffer.as_mut_ptr(), size, &raw mut link_index) };
        (read, link_index)
    }

    /// `op_channel_count`: the number of channels of the link.
    #[expect(unsafe_code, reason = "a call of the library on the open stream")]
    fn channel_count(&self, link_index: c_int) -> c_int {
        unsafe extern "C" {
            fn op_channel_count(of: *const c_void, li: c_int) -> c_int;
        }
        // SAFETY: The stream is open.
        unsafe { op_channel_count(self.of, link_index) }
    }
}

impl Drop for OggOpusFile<'_> {
    #[expect(unsafe_code, reason = "frees the stream this value owns")]
    fn drop(&mut self) {
        unsafe extern "C" {
            fn op_free(of: *mut c_void);
        }
        // SAFETY: The value owns the stream and frees it once; the library ignores a null one.
        unsafe { op_free(self.of) };
    }
}

/// `SoundLoader_Opus::Load`.
#[expect(
    unsafe_code,
    reason = "a test of the first bytes by the library, which stores nothing for a null head"
)]
pub(super) fn load(
    sound: &mut SoundEntry,
    file: &mut RandomAccessFile,
    new_format: bool,
    data: &mut Vec<u8>,
) -> bool {
    unsafe extern "C" {
        fn op_test(head: *mut c_void, initial_data: *const u8, initial_bytes: usize) -> c_int;
    }

    if !new_format {
        return false;
    }

    // At least 57 bytes are needed for an Opus-only file.
    if sound.file_size < MIN_OPUS_FILE_SIZE {
        return false;
    }

    // Test if data is an Ogg Opus stream, as identified by the initial file header.
    let filepos = file.get_pos();
    let mut tmp = vec![0; MIN_OPUS_FILE_SIZE];
    file.read_block(&mut tmp);
    // SAFETY: `tmp` is readable for its length.
    if unsafe { op_test(std::ptr::null_mut(), tmp.as_ptr(), tmp.len()) } != 0 {
        return false;
    }

    // Read the whole file into memory.
    tmp.resize(sound.file_size, 0);
    file.seek_to(filepos, SEEK_SET);
    file.read_block(&mut tmp);

    let Some(mut of) = OggOpusFile::open_memory(&tmp) else {
        debug!(grf, 0, "SoundLoader_Opus: Unable to open stream.");
        return false;
    };

    let mut buffer = vec![0; DECODE_BUFFER_SAMPLES];
    let mut datapos = 0;
    loop {
        // The room stays allocated after a failure, and the framerate window counts it.
        data.resize(datapos + DECODE_BUFFER_BYTES, 0);

        let (read, link_index) = of.read(&mut buffer);
        if read == 0 {
            break;
        }

        let Ok(read) = usize::try_from(read) else {
            debug!(grf, 0, "SoundLoader_Opus: Unexpected end of stream.");
            data.clear();
            return false;
        };

        let channels = of.channel_count(link_index);
        if channels != 1 {
            debug!(
                grf,
                0, "SoundLoader_Opus: Unsupported channels {channels}, expected 1."
            );
            data.clear();
            return false;
        }

        for value in &buffer[..read] {
            data[datapos..][..size_of::<i16>()].copy_from_slice(&value.to_ne_bytes());
            datapos += size_of::<i16>();
        }
    }

    // OpusFile always decodes at 48kHz.
    sound.channels = 1;
    sound.bits_per_sample = OPUS_SAMPLE_BITS;
    sound.rate = OPUS_SAMPLE_RATE;

    // We resized by DECODE_BUFFER_BYTES just before finally reading zero bytes, undo this.
    data.truncate(datapos);

    true
}
