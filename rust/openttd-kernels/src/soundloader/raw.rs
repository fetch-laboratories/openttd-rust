/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Loading of raw sounds (`soundloader_raw.cpp`), used as a fallback if other sound loaders fail.

use crate::random_access_file_type::RandomAccessFile;
use crate::sound_type::SoundEntry;

/// Sample rate of raw pcm samples.
const RAW_SAMPLE_RATE: u16 = 11025;
/// Bit depths of raw pcm samples.
const RAW_SAMPLE_BITS: u8 = 8;

/// `SoundLoader_Raw::Load`.
pub(super) fn load(
    sound: &mut SoundEntry,
    file: &mut RandomAccessFile,
    new_format: bool,
    data: &mut Vec<u8>,
) -> bool {
    /* Raw sounds are apecial case for the jackhammer sound (name in Windows sample.cat is "Corrupt sound")
     * It's not a RIFF file, but raw PCM data.
     * We no longer compare by name as the same file in the DOS sample.cat does not have a unique name. */

    // Raw sounds are not permitted in a new format file.
    if new_format {
        return false;
    }

    sound.channels = 1;
    sound.rate = RAW_SAMPLE_RATE;
    sound.bits_per_sample = RAW_SAMPLE_BITS;

    // Allocate an extra sample to ensure the runtime resampler doesn't go out of bounds.
    data.reserve(sound.file_size + 1);
    data.resize(sound.file_size, 0);
    file.read_block(data);

    super::unsigned_to_signed(data);

    true
}
