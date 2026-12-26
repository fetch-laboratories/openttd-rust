/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of loading sounds (`soundloader.cpp`).
//!
//! An entry's `file` names a live file that only the calling thread uses, under the game-state
//! mutex.

mod raw;
mod wav;

#[cfg(feature = "opusfile")]
mod opus;

use crate::debug::{Bytes, debug};
use crate::newgrf_sound::load_new_grf_sound;
use crate::random_access_file_type::RandomAccessFile;
use crate::services_assert::{native_assert, not_reached};
use crate::sound_type::{SoundEntry, SoundID, SoundSource};
use crate::stdio::SEEK_SET;
use openttd_core::string_validation::str_make_valid;
use std::sync::Arc;

/// `SoundLoader::Load`: load the sound of `file` at its position into `data`, and its format into
/// `sound`, which keeps what a loader stored before it gave up. `new_format` is whether the file
/// is a `NewGRF` or a set in the new format. Returns whether the loader took the sound.
type Load = fn(
    sound: &mut SoundEntry,
    file: &mut RandomAccessFile,
    new_format: bool,
    data: &mut Vec<u8>,
) -> bool;

/// `ProviderManager<SoundLoader>::GetProviders()`: the sound loaders, in the order of their
/// priorities.
const PROVIDERS: &[Load] = &[
    wav::load,
    #[cfg(feature = "opusfile")]
    opus::load,
    raw::load,
];

/// `LoadSoundData`: `file` is `*sound.file`, and `name` the name of the sound in the file.
pub(crate) fn load_sound_data(
    sound: &mut SoundEntry,
    file: &mut RandomAccessFile,
    new_format: bool,
    sound_id: SoundID,
    name: &[u8],
) -> bool {
    // Check for valid sound size.
    if sound.file_size == 0 || sound.file_size > usize::MAX - 2 {
        return false;
    }

    let pos = file.get_pos();
    let mut data = Vec::new();
    for load in PROVIDERS {
        file.seek_to(pos, SEEK_SET);
        if load(sound, file, new_format, &mut data) {
            break;
        }
    }

    if data.is_empty() {
        debug!(
            grf,
            0,
            "LoadSound [{}]: Failed to load sound '{}' for slot {}",
            Bytes(&file.simplified_filename),
            Bytes(name),
            sound_id.base()
        );
        sound.data = Some(Arc::new(data));
        return false;
    }

    native_assert!(sound.bits_per_sample == 8 || sound.bits_per_sample == 16);
    native_assert!(sound.channels == 1);
    native_assert!(sound.rate != 0);

    debug!(
        grf,
        2,
        "LoadSound [{}]: channels {}, sample rate {}, bits per sample {}, length {}",
        Bytes(&file.simplified_filename),
        sound.channels,
        sound.rate,
        sound.bits_per_sample,
        sound.file_size
    );

    // Mixer always requires an extra sample at the end for the built-in linear resampler.
    let padding = usize::from(sound.channels) * usize::from(sound.bits_per_sample) / 8;
    data.resize(data.len() + padding, 0);
    data.shrink_to_fit();
    sound.data = Some(Arc::new(data));

    true
}

/// `LoadBasesetSound`: `file` is `*sound.file`.
fn load_baseset_sound(
    sound: &mut SoundEntry,
    file: &mut RandomAccessFile,
    new_format: bool,
    sound_id: SoundID,
) -> bool {
    file.seek_to(sound.file_offset, SEEK_SET);

    // Read name of sound for diagnostics.
    let mut name = vec![0; usize::from(file.read_byte())];
    file.read_block(&mut name);

    load_sound_data(sound, file, new_format, sound_id, &str_make_valid(&name))
}

/// `LoadSound`: load the data of the sound `sound_id` from its file, which its caller found.
#[expect(
    unsafe_code,
    reason = "the one borrow of the file an entry names (the module's contract)"
)]
pub(crate) fn load_sound(sound: &mut SoundEntry, sound_id: SoundID) -> bool {
    // SAFETY: The module's contract; the file is no part of the entry.
    let file = unsafe { sound.file.as_mut() }.expect("a sound with a file");
    match sound.source {
        SoundSource::BasesetOldFormat => load_baseset_sound(sound, file, false, sound_id),
        SoundSource::BasesetNewFormat => load_baseset_sound(sound, file, true, sound_id),
        SoundSource::NewGRF => load_new_grf_sound(sound, Some(file), sound_id),
        _ => not_reached(),
    }
}

/// Convert 8-bit samples from unsigned to signed.
fn unsigned_to_signed(data: &mut [u8]) {
    for sample in data {
        *sample ^= 0x80;
    }
}
