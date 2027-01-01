/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Random access file specialised for accessing sprites (`spriteloader/sprite_file_type.hpp`).

use crate::fileio_type::Subdirectory;
use crate::random_access_file_type::RandomAccessFile;
use crate::stdio::SEEK_SET;
use std::ffi::c_int;

/// `_grf_cont_v2_sig`: signature of a container version 2 GRF.
pub(crate) const GRF_CONT_V2_SIG: [u8; 8] = [b'G', b'R', b'F', 0x82, 0x0D, 0x0A, 0x1A, 0x0A];

/// `SpriteFile`: a `RandomAccessFile` with some extra information specific for sprite files. It
/// automatically detects and stores the container version upload opening the file.
///
/// C++ sees only the record it starts with.
#[repr(C)]
#[derive(Debug)]
pub struct SpriteFile {
    file: RandomAccessFile,
    /// Whether or not a remap of the palette is required for this file.
    palette_remap: bool,
    /// Container format of the sprite file.
    container_version: u8,
    /// The begin of the content of the sprite file, i.e. after the container metadata.
    content_begin: usize,
}

impl SpriteFile {
    /// `SpriteFile::SpriteFile`: open the file with the name `filename` at the disk, searched for
    /// in the sub directory `subdir`. `palette_remap` is whether a palette remap needs to be
    /// performed for this file. The game ends when the file does not open.
    pub(crate) fn new(filename: &[u8], subdir: Subdirectory, palette_remap: bool) -> Self {
        let mut file = RandomAccessFile::open(filename, subdir);
        let container_version = get_grf_container_version(&mut file);
        Self {
            content_begin: file.get_pos(),
            file,
            palette_remap,
            container_version,
        }
    }

    /// `GetFilename`: the filename of the opened file with the path from the sub directory and the
    /// extension.
    pub(crate) fn get_filename(&self) -> &[u8] {
        self.file.filename.as_slice()
    }

    /// `GetSimplifiedFilename`: the simplified lowercase name of the opened file, without path or
    /// extension.
    pub(crate) fn get_simplified_filename(&self) -> &[u8] {
        self.file.simplified_filename.as_slice()
    }
}

/// `GetGRFContainerVersion`: the container version of the currently opened GRF file, or 0 if the
/// file is corrupt/no GRF file.
fn get_grf_container_version(file: &mut RandomAccessFile) -> u8 {
    let pos = file.get_pos();

    if file.read_word() == 0 {
        // Check for GRF container version 2, which is identified by the bytes
        // '47 52 46 82 0D 0A 1A 0A' at the start of the file.
        for expected_sig_byte in GRF_CONT_V2_SIG {
            if file.read_byte() != expected_sig_byte {
                return 0; // Invalid format
            }
        }

        return 2;
    }

    // Container version 1 has no header, rewind to start.
    file.seek_to(pos, SEEK_SET);
    1
}

/// An open `SpriteFile`.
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

    /// The file's address, which the records that name it keep.
    pub(crate) fn as_ptr(self) -> *mut SpriteFile {
        self.0
    }

    /// Call a method of the record.
    #[expect(unsafe_code, reason = "one borrow per call of a live file")]
    fn with<R>(self, call: impl FnOnce(&mut SpriteFile) -> R) -> R {
        // SAFETY: The type's contract.
        call(unsafe { &mut *self.0 })
    }

    /// `GetContainerVersion`: the version number of container type used by the file.
    pub(crate) fn get_container_version(self) -> u8 {
        self.with(|file| file.container_version)
    }

    /// `NeedsPaletteRemap`: whether a palette remap is needed when loading sprites from this file.
    pub(crate) fn needs_palette_remap(self) -> bool {
        self.with(|file| file.palette_remap)
    }

    /// `SeekToBegin`: seek to the begin of the content, i.e. the position just after the container
    /// version has been determined.
    pub(crate) fn seek_to_begin(self) {
        self.with(|file| file.file.seek_to(file.content_begin, SEEK_SET));
    }

    /// `GetSimplifiedFilename`, copied for a message.
    pub(crate) fn get_simplified_filename(self) -> Vec<u8> {
        self.with(|file| file.get_simplified_filename().to_vec())
    }

    /// `GetPos`.
    pub(crate) fn get_pos(self) -> usize {
        self.with(|file| file.file.get_pos())
    }

    /// `ReadBlock`.
    pub(crate) fn read_block(self, block: &mut [u8]) {
        self.with(|file| file.file.read_block(block));
    }

    /// `ReadByte`.
    pub(crate) fn read_byte(self) -> u8 {
        self.with(|file| file.file.read_byte())
    }

    /// `ReadDword`.
    pub(crate) fn read_dword(self) -> u32 {
        self.with(|file| file.file.read_dword())
    }

    /// `ReadWord`.
    pub(crate) fn read_word(self) -> u16 {
        self.with(|file| file.file.read_word())
    }

    /// `SeekTo`.
    pub(crate) fn seek_to(self, pos: usize, mode: c_int) {
        self.with(|file| file.file.seek_to(pos, mode));
    }

    /// `SkipBytes`.
    pub(crate) fn skip_bytes(self, n: usize) {
        self.with(|file| file.file.skip_bytes(n));
    }
}
