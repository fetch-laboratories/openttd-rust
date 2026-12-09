/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `spriteloader/sprite_file_type.hpp`: the `SpriteFile` record.

/// `SpriteFile`: a `RandomAccessFile` with some extra information specific for sprite files.
/// A C++ record, opaque to Rust.
#[repr(C)]
pub struct SpriteFile {
    _private: [u8; 0],
}
