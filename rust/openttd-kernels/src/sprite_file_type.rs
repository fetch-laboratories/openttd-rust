/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `spriteloader/sprite_file_type.hpp`: the `SpriteFile` record.

use crate::random_access_file_type::RandomAccessFile;
use std::ffi::c_int;

/// `SpriteFile`: a `RandomAccessFile` with some extra information specific for sprite files.
/// A C++ record, of which Rust knows the base record it starts with.
#[repr(C)]
pub struct SpriteFile {
    _private: [u8; 0],
}

/// The base record of an open `SpriteFile`.
///
/// The file is live and used by one thread, under the game-state mutex or at startup, as long
/// as the reference is used: `_cur_gps.file` during a loading stage, or a file of the sprite
/// cache, which stays open. Each method's borrow of the record ends with the call.
#[derive(Clone, Copy)]
pub(crate) struct SpriteFileRef(*mut SpriteFile);

impl SpriteFileRef {
    /// The file at `file`.
    pub(crate) fn at(file: *mut SpriteFile) -> Self {
        Self(file)
    }

    /// The C++ object, for the services that take it.
    pub(crate) fn as_ptr(self) -> *mut SpriteFile {
        self.0
    }

    /// Call a method of the base record.
    #[expect(
        unsafe_code,
        reason = "one borrow per call of the record at the start of a live file"
    )]
    fn with<R>(self, call: impl FnOnce(&mut RandomAccessFile) -> R) -> R {
        let file: *mut std::ffi::c_void = self.0.cast();
        // SAFETY: The type's contract. `override_sound.inc` checks that the object starts with
        // the record.
        call(unsafe { &mut *file.cast::<RandomAccessFile>() })
    }

    /// `GetPos`.
    pub(crate) fn get_pos(self) -> usize {
        self.with(|file| file.get_pos())
    }

    /// `ReadBlock`.
    pub(crate) fn read_block(self, block: &mut [u8]) {
        self.with(|file| file.read_block(block));
    }

    /// `ReadByte`.
    pub(crate) fn read_byte(self) -> u8 {
        self.with(RandomAccessFile::read_byte)
    }

    /// `ReadDword`.
    pub(crate) fn read_dword(self) -> u32 {
        self.with(RandomAccessFile::read_dword)
    }

    /// `ReadWord`.
    pub(crate) fn read_word(self) -> u16 {
        self.with(RandomAccessFile::read_word)
    }

    /// `SeekTo`.
    pub(crate) fn seek_to(self, pos: usize, mode: c_int) {
        self.with(|file| file.seek_to(pos, mode));
    }

    /// `SkipBytes`.
    pub(crate) fn skip_bytes(self, n: usize) {
        self.with(|file| file.skip_bytes(n));
    }
}
