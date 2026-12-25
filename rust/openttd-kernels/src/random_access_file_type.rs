/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Class related to random access to files (`random_access_file_type.h`).
//!
//! The record is the base of the C++ `RandomAccessFile`, whose constructor and destructor call
//! this module and which `SpriteFile` derives from. An export's `file` names a live record that
//! only the calling thread uses, under the game-state mutex or at startup.

use crate::debug::{Bytes, debug, format};
use crate::fileio_func::{PATHSEPCHAR, fio_fopen_file};
use crate::fileio_type::Subdirectory;
use crate::industrytype::NativeVec;
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::stdio::{SEEK_CUR, SEEK_SET, close_file, position_to_size, read_file, seek_file};
use std::ffi::{c_int, c_void};

/// The number of bytes to allocate for the buffer.
pub const RANDOM_ACCESS_BUFFER_SIZE: usize = 512;

crate::abi::shared_records! {
    fn abi_record;
    /// `RandomAccessFile`: a file from which bytes, words and double words are read in
    /// (potentially) a random order.
    ///
    /// This is mostly intended to be used for things that can be read from GRFs when needed,
    /// so the graphics but also the sounds. This also ties into the spritecache as it uses
    /// these files to load the sprites from when needed.
    #[derive(Debug)]
    "OpenTTDRandomAccessFile" ["random_access_file"] => pub struct RandomAccessFile {
        /// Full name of the file; relative path to subdir plus the extension of the file.
        pub filename: NativeVec<u8> => "RustVector<uint8_t>",
        /// Simplified lowercase name of the file; only the name, no path or extension.
        pub simplified_filename: NativeVec<u8> => "RustVector<uint8_t>",
        /// The `FILE *` of the open file, which the record owns.
        pub file_handle: *mut c_void,
        /// Position in the file of the end of the read buffer.
        pub pos: usize,
        /// Start position of file. May be non-zero if file is within a tar file.
        pub start_pos: usize,
        /// End position of file.
        pub end_pos: usize,
        /// Current position within the local buffer.
        pub buffer: usize,
        /// The end of the valid bytes of the local buffer.
        pub buffer_end: usize,
        /// Local buffer when read from file.
        pub buffer_start: [u8; RANDOM_ACCESS_BUFFER_SIZE],
    }
}

/// Why a file did not open; the C++ constructor turns each into its `UserError`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenStatus(u8);
impl OpenStatus {
    /// The file is open.
    pub const OPEN: Self = Self(0);
    /// "Cannot open file '{}'".
    pub const CANNOT_OPEN: Self = Self(1);
    /// "Cannot read file '{}'".
    pub const CANNOT_READ: Self = Self(2);
}

impl RandomAccessFile {
    /// `RandomAccessFile::RandomAccessFile(filename, subdir)`: open the file with the name
    /// `filename` at the disk, searched for in the sub directory `subdir`.
    pub(crate) fn new(filename: &[u8], subdir: Subdirectory) -> Result<Self, OpenStatus> {
        let mut file_size = 0;
        let file_handle = fio_fopen_file(filename, b"rb", subdir, Some(&mut file_size))
            .ok_or(OpenStatus::CANNOT_OPEN)?;

        // When files are in a tar-file, the begin of the file might not be at 0.
        let pos = file_handle.tell();
        if pos < 0 {
            return Err(OpenStatus::CANNOT_READ);
        }
        let pos = position_to_size(pos);

        // Store the filename without path and extension
        let t = filename.iter().rposition(|&c| c == PATHSEPCHAR);
        let name_without_path = &filename[t.map_or(0, |t| t + 1)..];
        let dot = name_without_path.iter().rposition(|&c| c == b'.');
        let mut simplified_filename =
            name_without_path[..dot.unwrap_or(name_without_path.len())].to_vec();
        crate::byte_strings::strtolower(&mut simplified_filename, 0);

        let mut file = Self {
            filename: NativeVec::from_vec(filename.to_vec()),
            simplified_filename: NativeVec::from_vec(simplified_filename),
            file_handle: file_handle.release(),
            pos: 0,
            // Make a note of start and end position for readers who check bounds.
            start_pos: pos,
            end_pos: pos.wrapping_add(file_size),
            buffer: 0,
            buffer_end: 0,
            buffer_start: [0; RANDOM_ACCESS_BUFFER_SIZE],
        };
        file.seek_to(pos, SEEK_SET);
        Ok(file)
    }

    /// [`RandomAccessFile::new`] of a file that has to open: the game ends with the constructor's
    /// `UserError` when it does not.
    pub(crate) fn open(filename: &[u8], subdir: Subdirectory) -> Self {
        let status = match Self::new(filename, subdir) {
            Ok(file) => return file,
            Err(status) => status,
        };
        let action = if status == OpenStatus::CANNOT_OPEN {
            "open"
        } else {
            "read"
        };
        crate::gfxinit::user_error(&format(format_args!(
            "Cannot {action} file '{}'",
            Bytes(filename)
        )))
    }

    /// `GetPos`: get position in the file.
    pub(crate) fn get_pos(&self) -> usize {
        self.pos
            .wrapping_add(self.buffer)
            .wrapping_sub(self.buffer_end)
    }

    /// `AtEndOfFile`: whether the current position is at or after the end of the file.
    pub(crate) fn at_end_of_file(&self) -> bool {
        self.get_pos() >= self.end_pos
    }

    /// `SeekTo`: seek in the current file to `pos`, which `SEEK_CUR` makes relative to the
    /// current position and `SEEK_SET` absolute.
    pub(crate) fn seek_to(&mut self, mut pos: usize, mode: c_int) {
        if mode == SEEK_CUR {
            pos = pos.wrapping_add(self.get_pos());
        }

        self.pos = pos;
        if seek_file(self.file_handle, self.pos, SEEK_SET) < 0 {
            debug!(
                misc,
                0,
                "Seeking in {} failed",
                Bytes(self.filename.as_slice())
            );
        }

        // Reset the buffer, so the next ReadByte will read bytes from the file.
        self.buffer = 0;
        self.buffer_end = 0;
    }

    /// `ReadByte`: read a byte from the file, or 0 when there is none.
    #[expect(unsafe_code, reason = "a C runtime read into the record's buffer")]
    pub(crate) fn read_byte(&mut self) -> u8 {
        if self.buffer == self.buffer_end {
            self.buffer = 0;
            // SAFETY: The record owns its open file, and the buffer is writable for its size.
            let size = unsafe {
                read_file(
                    self.file_handle,
                    self.buffer_start.as_mut_ptr(),
                    RANDOM_ACCESS_BUFFER_SIZE,
                )
            };
            self.pos = self.pos.wrapping_add(size);
            self.buffer_end = size;

            if size == 0 {
                return 0;
            }
        }
        let byte = self.buffer_start[self.buffer];
        self.buffer += 1;
        byte
    }

    /// `ReadWord`: read a word (16 bits) from the file (in low endian format).
    pub(crate) fn read_word(&mut self) -> u16 {
        let b = self.read_byte();
        u16::from_le_bytes([b, self.read_byte()])
    }

    /// `ReadDword`: read a double word (32 bits) from the file (in low endian format).
    pub(crate) fn read_dword(&mut self) -> u32 {
        let b = u32::from(self.read_word());
        (u32::from(self.read_word()) << 16) | b
    }

    /// `ReadBlock` into raw storage, which may be uninitialized: read a block of `size` bytes.
    ///
    /// # Safety
    /// `ptr` is writable for `size` bytes, which are not the record's.
    #[expect(unsafe_code, reason = "copies and reads into the caller's raw block")]
    pub(crate) unsafe fn read_block_into(&mut self, mut ptr: *mut u8, mut size: usize) {
        if self.buffer != self.buffer_end {
            let to_copy = size.min(self.buffer_end - self.buffer);
            let buffered = &self.buffer_start[self.buffer..self.buffer + to_copy];
            // SAFETY: This function's contract, with `to_copy` at most `size`.
            unsafe { ptr.copy_from_nonoverlapping(buffered.as_ptr(), to_copy) };
            self.buffer += to_copy;
            size -= to_copy;
            if size == 0 {
                return;
            }
            // SAFETY: As above.
            ptr = unsafe { ptr.add(to_copy) };
        }

        // SAFETY: As above, and the record owns its open file.
        let read = unsafe { read_file(self.file_handle, ptr, size) };
        self.pos = self.pos.wrapping_add(read);
    }

    /// `ReadBlock`: read a block; bytes past the end of the file keep their values.
    #[expect(unsafe_code, reason = "a read into the block")]
    pub(crate) fn read_block(&mut self, block: &mut [u8]) {
        // SAFETY: `block` is writable for its length and is not the borrowed record.
        unsafe { self.read_block_into(block.as_mut_ptr(), block.len()) };
    }

    /// `SkipBytes`: skip `n` bytes ahead in the file.
    pub(crate) fn skip_bytes(&mut self, n: usize) {
        native_assert!(self.buffer_end >= self.buffer);
        let remaining = self.buffer_end - self.buffer;
        if n <= remaining {
            self.buffer += n;
        } else {
            self.seek_to(n, SEEK_CUR);
        }
    }
}

impl Drop for RandomAccessFile {
    #[expect(unsafe_code, reason = "closes the file the record owns")]
    fn drop(&mut self) {
        // SAFETY: The record owns its open file and closes it once.
        unsafe { close_file(self.file_handle) };
    }
}

/* Exports for the C++ class of random_access_file_type.h. */

/// `RandomAccessFile::RandomAccessFile`: fill the uninitialized `file` when the status is
/// [`OpenStatus::OPEN`], and leave it alone otherwise.
///
/// # Safety
/// `file` is storage for the record, and `filename` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that fills the caller's storage")]
pub unsafe extern "C" fn openttd_rust_random_access_file_open(
    file: *mut RandomAccessFile,
    filename: ByteSpan,
    subdir: Subdirectory,
) -> OpenStatus {
    // SAFETY: This function's contract.
    match RandomAccessFile::new(unsafe { filename.bytes() }, subdir) {
        Ok(record) => {
            // SAFETY: As above; the storage holds no record yet.
            unsafe { file.write(record) };
            OpenStatus::OPEN
        }
        Err(status) => status,
    }
}

/// `RandomAccessFile::~RandomAccessFile`: close the file and free its names.
///
/// # Safety
/// `file` names a live record, which no caller uses afterwards.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that ends the caller's record")]
pub unsafe extern "C" fn openttd_rust_random_access_file_close(file: *mut RandomAccessFile) {
    // SAFETY: This function's contract.
    unsafe { file.drop_in_place() };
}

/// `RandomAccessFile::AtEndOfFile`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_random_access_file_at_end(file: &RandomAccessFile) -> u8 {
    u8::from(file.at_end_of_file())
}

/// `RandomAccessFile::GetPos`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_random_access_file_get_pos(file: &RandomAccessFile) -> usize {
    file.get_pos()
}

/// `RandomAccessFile::ReadBlock`.
///
/// # Safety
/// `ptr` is writable for `size` bytes, which are not the record's.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's raw block")]
pub unsafe extern "C" fn openttd_rust_random_access_file_read_block(
    file: &mut RandomAccessFile,
    ptr: *mut u8,
    size: usize,
) {
    // SAFETY: This function's contract.
    unsafe { file.read_block_into(ptr, size) };
}

/// `RandomAccessFile::ReadByte`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_random_access_file_read_byte(file: &mut RandomAccessFile) -> u8 {
    file.read_byte()
}

/// `RandomAccessFile::ReadDword`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_random_access_file_read_dword(file: &mut RandomAccessFile) -> u32 {
    file.read_dword()
}

/// `RandomAccessFile::ReadWord`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_random_access_file_read_word(file: &mut RandomAccessFile) -> u16 {
    file.read_word()
}

/// `RandomAccessFile::SeekTo`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_random_access_file_seek_to(
    file: &mut RandomAccessFile,
    pos: usize,
    mode: c_int,
) {
    file.seek_to(pos, mode);
}

/// `RandomAccessFile::SkipBytes`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_random_access_file_skip_bytes(
    file: &mut RandomAccessFile,
    n: usize,
) {
    file.skip_bytes(n);
}

#[cfg(test)]
mod tests;
