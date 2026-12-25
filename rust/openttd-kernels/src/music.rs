/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The songs that `OpenTTD` knows (`music.cpp`): the CAT files of DOS music, and the members of a
//! music set. [`crate::base_media_base`] states the contract of the sets.

use crate::base_media_base::{BaseSet, ChecksumResult, Set};
use crate::base_media_func::{BaseMedia, check_whole_md5, fill_set_details};
use crate::base_media_music::{MusicSet, MusicSongInfo, MusicTrackType, NUM_SONGS_AVAILABLE};
use crate::debug::{Bytes, debug, format};
use crate::fileio_func::{PATHSEPCHAR, fio_check_file_exists};
use crate::fileio_type::Subdirectory;
use crate::industrytype::NativeVec;
use crate::ini_type::{IniGroup, IniLoadFile};
use crate::integer::parse_integer;
use crate::news_func::Sink;
use crate::random_access_file_type::{OpenStatus, RandomAccessFile};
use crate::services::ByteSpan;
use crate::stdio::SEEK_SET;
use openttd_core::string_consumer::StringConsumer;
use openttd_core::string_validation::str_make_valid;
use std::ffi::c_void;

/// `RandomAccessFile file(filename, BASESET_DIR)`, whose constructor ends the game when the file
/// does not open.
fn open_cat_file(filename: &[u8]) -> RandomAccessFile {
    let status = match RandomAccessFile::new(filename, Subdirectory::BASESET_DIR) {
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

/// The CAT file with the reader at the table entry `entrynum`, or `None` where there is no such
/// file or entry.
fn open_cat_entry(filename: &[u8], entrynum: usize) -> Option<RandomAccessFile> {
    if !fio_check_file_exists(filename, Subdirectory::BASESET_DIR) {
        return None;
    }

    let mut file = open_cat_file(filename);
    let ofs = file.read_dword();
    let entry_count = (ofs / 8) as usize;
    if entrynum >= entry_count {
        return None;
    }

    file.seek_to(entrynum * 8, SEEK_SET);
    Some(file)
}

/// `GetMusicCatEntryName`: read the name of a music CAT file entry. `entrynum` is the index of
/// the entry whose name to read. Returns the name if it could be read.
fn get_music_cat_entry_name(filename: &[u8], entrynum: usize) -> Option<Vec<u8>> {
    let mut file = open_cat_entry(filename, entrynum)?;
    let entrypos = file.read_dword() as usize;
    file.seek_to(entrypos, SEEK_SET);
    let namelen = file.read_byte();

    let mut name = vec![0; usize::from(namelen)];
    file.read_block(&mut name);
    Some(str_make_valid(&name))
}

/// `GetMusicCatEntryData`: read the full data of the music CAT file entry with the index
/// `entrynum`.
fn get_music_cat_entry_data(filename: &[u8], entrynum: usize) -> Option<Vec<u8>> {
    let mut file = open_cat_entry(filename, entrynum)?;
    let entrypos = file.read_dword() as usize;
    let entrylen = file.read_dword() as usize;
    file.seek_to(entrypos, SEEK_SET);
    let namelen = file.read_byte();
    file.skip_bytes(usize::from(namelen));

    let mut data = vec![0; entrylen];
    file.read_block(&mut data);
    Some(data)
}

/// `BaseMedia<MusicSet>`.
static MEDIA: BaseMedia<MusicSet> = BaseMedia::new();

impl Set for MusicSet {
    /// `_music_file_names`: names corresponding to the music set's files.
    const FILENAMES: &'static [&'static str] = &MUSIC_FILE_NAMES;
    const SEARCH_IN_TARS: bool = false;
    const SET_TYPE: &'static str = "music";
    const EXTENSION: &'static [u8] = b".obm"; // OpenTTD Base Music

    fn new() -> Self {
        Self {
            base: BaseSet::new(Self::FILENAMES.len()),
            songinfo: [const { MusicSongInfo::new() }; NUM_SONGS_AVAILABLE],
            num_available: 0,
        }
    }

    fn base(&self) -> &BaseSet {
        &self.base
    }

    fn fill_set_details(&mut self, ini: &IniLoadFile, path: &[u8], full_filename: &[u8]) -> bool {
        let check = check_whole_md5;
        fill_set_details::<Self>(&mut self.base, ini, path, full_filename, true, check)
            && self.fill_song_info(ini)
    }

    fn media() -> &'static BaseMedia<Self> {
        &MEDIA
    }
}

/// `_music_file_names`.
const MUSIC_FILE_NAMES: [&str; NUM_SONGS_AVAILABLE] = [
    "theme", //
    "old_0", "old_1", "old_2", "old_3", "old_4", "old_5", "old_6", "old_7", "old_8",
    "old_9", //
    "new_0", "new_1", "new_2", "new_3", "new_4", "new_5", "new_6", "new_7", "new_8",
    "new_9", //
    "ezy_0", "ezy_1", "ezy_2", "ezy_3", "ezy_4", "ezy_5", "ezy_6", "ezy_7", "ezy_8", "ezy_9",
];

/// A value of an ini item that is there and not empty.
fn present(item: Option<Option<&[u8]>>) -> Option<&[u8]> {
    item.flatten().filter(|value| !value.is_empty())
}

/// The first of the file name and its ends behind a path separator that the group `names` holds,
/// with the name of the song; an empty file name where it holds none.
fn find_song_name<'a>(
    filename: &'a [u8],
    names: Option<&'a IniGroup>,
) -> (&'a [u8], Option<&'a [u8]>) {
    let mut trimmed_filename = filename;
    // As we possibly add a path to the filename and we compare
    // on the filename with the path as in the .obm, we need to
    // keep stripping path elements until we find a match.
    while !trimmed_filename.is_empty() {
        // Remove possible double path separator characters from
        // the beginning, so we don't start reading e.g. root.
        while let Some(rest) = trimmed_filename.strip_prefix(&[PATHSEPCHAR]) {
            trimmed_filename = rest;
        }

        let name = present(names.and_then(|names| names.item(trimmed_filename)));
        if name.is_some() {
            return (trimmed_filename, name);
        }

        let next = trimmed_filename.iter().position(|&c| c == PATHSEPCHAR);
        trimmed_filename = next.map_or(&[], |next| &trimmed_filename[next..]);
    }
    (trimmed_filename, None)
}

/// The start and the end of a song in MIDI ticks, `<start>:<end>`.
fn parse_timing(value: &[u8]) -> Option<(u32, u32)> {
    let mut consumer = StringConsumer::new(value);
    let start = consumer.try_read_integer_base::<u32>(10)?;
    if !consumer.read_char_if(b':') {
        return None;
    }
    let end = consumer.try_read_integer_base::<u32>(10)?;
    (!consumer.any_bytes_left()).then_some((start, end))
}

impl MusicSongInfo {
    /// Fill in a song with the CAT file index `index`, assumed to be of the MPS MIDI format.
    /// Returns false where the file has no such song.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "the original stores a parsed uint32_t in the int cat_index"
    )]
    #[expect(
        clippy::cast_sign_loss,
        reason = "the original passes the int cat_index as size_t"
    )]
    fn fill_from_cat(&mut self, filename: &[u8], index: &[u8]) -> bool {
        self.filetype = MusicTrackType::MTT_MPSMIDI;
        let Some(value) = parse_integer(index, 10, 32, false) else {
            debug!(
                grf,
                0,
                "Invalid base music set song index: {}/{}",
                Bytes(filename),
                Bytes(index)
            );
            return false;
        };
        self.cat_index = value as i32;
        let songname = get_music_cat_entry_name(filename, self.cat_index as usize);
        let Some(songname) = songname else {
            debug!(
                grf,
                0,
                "Base music set song missing from CAT file: {}/{}",
                Bytes(filename),
                self.cat_index
            );
            return false;
        };
        self.songname = NativeVec::from_vec(songname);
        true
    }
}

impl MusicSet {
    /// `MusicSet::FillSetDetails` after that of `BaseSet`: the songs of the set's files. Returns
    /// false where the name of a MIDI file's song is missing.
    #[expect(
        clippy::cast_possible_wrap,
        reason = "the original stores the uint ticks in int members"
    )]
    fn fill_song_info(&mut self, ini: &IniLoadFile) -> bool {
        self.num_available = 0;
        let names = ini.group(b"names");
        let catindex = ini.group(b"catindex");
        let timingtrim = ini.group(b"timingtrim");
        let mut tracknr = 1_u8;
        let songs = self.songinfo.iter_mut().zip(&self.base.files);
        for (i, (song, file)) in songs.enumerate() {
            let filename = file.filename.as_slice();
            if filename.is_empty() || file.check_result == ChecksumResult::CR_NO_FILE {
                continue;
            }

            song.filename = NativeVec::from_vec(filename.to_vec());

            let index = catindex.and_then(|group| group.item(MUSIC_FILE_NAMES[i].as_bytes()));
            if let Some(index) = present(index) {
                if !song.fill_from_cat(filename, index) {
                    continue;
                }
            } else {
                song.filetype = MusicTrackType::MTT_STANDARDMIDI;
            }

            let (trimmed_filename, name) = find_song_name(filename, names);

            if song.filetype == MusicTrackType::MTT_STANDARDMIDI {
                let Some(name) = name else {
                    debug!(
                        grf,
                        0,
                        "Base music set song name missing: {}",
                        Bytes(filename)
                    );
                    return false;
                };
                song.songname = NativeVec::from_vec(name.to_vec());
            }
            self.num_available += 1;

            // Number the theme song (if any) track 0, rest are normal
            if i == 0 {
                song.tracknr = 0;
            } else {
                song.tracknr = tracknr;
                tracknr += 1;
            }

            let timing = timingtrim.filter(|_| !trimmed_filename.is_empty());
            let timing = present(timing.and_then(|group| group.item(trimmed_filename)));
            if let Some((start, end)) = timing.and_then(parse_timing) {
                song.override_start = start as i32;
                song.override_end = end as i32;
            }
        }
        true
    }
}

/// `GetMusicCatEntryData`: give the data to `sink` and return whether the entry could be read.
///
/// # Safety
/// `filename` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_get_music_cat_entry_data(
    filename: ByteSpan,
    entrynum: usize,
    sink: Sink,
    target: *mut c_void,
) -> u8 {
    // SAFETY: This function's contract.
    let Some(data) = get_music_cat_entry_data(unsafe { filename.bytes() }, entrynum) else {
        return 0;
    };
    sink(target, data.as_ptr(), data.len());
    1
}

#[cfg(test)]
mod tests;
