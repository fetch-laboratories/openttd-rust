/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Generic functions for replacing base sounds data (`base_media_sounds.h`), with the members of
//! `sound.cpp` that belong to a sounds set. [`crate::base_media_base`] states the contract.

use crate::base_media_base::{BaseSet, Set};
use crate::base_media_func::{BaseMedia, check_whole_md5, fill_set_details};
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::ini_type::IniLoadFile;

/// `BaseSounds::ini_set`: the set as saved in the config file. C++ reads and writes it in place, under
/// the game-state mutex.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_base_sounds_ini_set")]
pub(crate) static BASE_SOUNDS_INI_SET: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());

/// `BaseSounds::ini_set.empty()`.
#[expect(unsafe_code, reason = "reads a string that C++ shares")]
pub(crate) fn ini_set_empty() -> bool {
    // SAFETY: The static's contract; the borrow ends here.
    unsafe { &*BASE_SOUNDS_INI_SET.get() }.is_empty()
}

/// `BaseSounds::ini_set`: a copy of the setting's bytes.
#[cfg(test)]
#[expect(unsafe_code, reason = "reads a string that C++ shares")]
pub(crate) fn ini_set() -> Vec<u8> {
    // SAFETY: As `ini_set_empty`.
    unsafe { &*BASE_SOUNDS_INI_SET.get() }.to_vec()
}

/// `BaseSounds::ini_set = name`.
#[expect(unsafe_code, reason = "assigns a string that C++ shares")]
pub(crate) fn set_ini_set(name: &[u8]) {
    // SAFETY: The static's contract, and `name` is live for the call.
    unsafe { NativeVec::assign(BASE_SOUNDS_INI_SET.get(), name.as_ptr(), name.len()) };
}

crate::abi::shared_records! {
    fn abi_record;
    /// `SoundsSet`: all data of a sounds set.
    #[derive(Debug)]
    "OpenTTDSoundsSet" ["base_media_sounds"] => pub struct SoundsSet {
        /// `BaseSet<SoundsSet>`.
        pub base: BaseSet => "OpenTTDBaseSet",
    }
}

/// `BaseMedia<SoundsSet>`.
static MEDIA: BaseMedia<SoundsSet> = BaseMedia::new();

impl Set for SoundsSet {
    /// `_sound_file_names`: names corresponding to the sound set's files.
    const FILENAMES: &'static [&'static str] = &["samples"];
    const SEARCH_IN_TARS: bool = true;
    const SET_TYPE: &'static str = "sounds";
    const EXTENSION: &'static [u8] = b".obs"; // OpenTTD Base Sounds

    fn new() -> Self {
        Self {
            base: BaseSet::new(Self::FILENAMES.len()),
        }
    }

    fn base(&self) -> &BaseSet {
        &self.base
    }

    fn fill_set_details(&mut self, ini: &IniLoadFile, path: &[u8], full_filename: &[u8]) -> bool {
        let check = check_whole_md5;
        fill_set_details::<Self>(&mut self.base, ini, path, full_filename, true, check)
    }

    fn media() -> &'static BaseMedia<Self> {
        &MEDIA
    }
}
