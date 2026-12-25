/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Loading of wav sounds (`soundloader_wav.cpp`).

use crate::debug::debug;
use crate::math::align;
use crate::random_access_file_type::RandomAccessFile;
use crate::services_assert::{native_assert, not_reached};
use crate::sound_type::SoundEntry;

const DEFAULT_SAMPLE_RATE: u16 = 11025;

/// `std::byteswap<uint32_t>` of the multi-character constant `tag`: what `ReadDword` gives for it.
const fn tag(tag: [u8; 4]) -> u32 {
    u32::from_le_bytes(tag)
}

const RIFF: u32 = tag(*b"RIFF");
const WAVE: u32 = tag(*b"WAVE");
const FMT: u32 = tag(*b"fmt ");
const DATA: u32 = tag(*b"data");

/// `SoundLoader_Wav::Load`: wav file (RIFF/WAVE) sound loader.
pub(super) fn load(
    sound: &mut SoundEntry,
    file: &mut RandomAccessFile,
    new_format: bool,
    data: &mut Vec<u8>,
) -> bool {
    // Check RIFF/WAVE header.
    if file.read_dword() != RIFF {
        return false;
    }
    file.read_dword(); // Skip data size
    if file.read_dword() != WAVE {
        return false;
    }

    // Read riff tags
    loop {
        let tag = file.read_dword();
        let mut size = file.read_dword();

        if tag == FMT {
            if !load_format(sound, file, new_format) {
                return false;
            }

            // We've read 16 bytes of this chunk, we can skip anything extra.
            size = size.wrapping_sub(16);
        } else if tag == DATA {
            return load_samples(sound, file, size as usize, data);
        }

        // Skip rest of chunk.
        if size > 0 {
            file.skip_bytes(size as usize);
        }
    }
}

/// The `fmt ` chunk of `SoundLoader_Wav::Load`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the uint16_t rate and the uint8_t channels and bits_per_sample SoundLoader_Wav::Load stores wider reads to"
)]
fn load_format(sound: &mut SoundEntry, file: &mut RandomAccessFile, new_format: bool) -> bool {
    let format = file.read_word();
    if format != 1 {
        debug!(
            grf,
            0, "SoundLoader_Wav: Unsupported format {format}, expected 1 (uncompressed PCM)."
        );
        return false;
    }

    sound.channels = file.read_word() as u8;
    if sound.channels != 1 {
        debug!(
            grf,
            0, "SoundLoader_Wav: Unsupported channels {}, expected 1.", sound.channels
        );
        return false;
    }

    sound.rate = file.read_dword() as u16;
    if !new_format {
        sound.rate = DEFAULT_SAMPLE_RATE; // All old samples should be played at 11025 Hz.
    }

    file.read_dword(); // avg bytes per second
    file.read_word(); // alignment

    sound.bits_per_sample = file.read_word() as u8;
    if sound.bits_per_sample != 8 && sound.bits_per_sample != 16 {
        debug!(
            grf,
            0,
            "SoundLoader_Wav: Unsupported bits_per_sample {}, expected 8 or 16.",
            sound.bits_per_sample
        );
        return false;
    }
    true
}

/// The `data` chunk of `SoundLoader_Wav::Load`, which is the last one it reads.
fn load_samples(
    sound: &SoundEntry,
    file: &mut RandomAccessFile,
    size: usize,
    data: &mut Vec<u8>,
) -> bool {
    let alignment = usize::from(sound.channels) * usize::from(sound.bits_per_sample) / 8;
    // `Align`'s assertion. Without a `fmt ` chunk before it, `alignment` is 0, and what `Align`
    // then returns is 0.
    native_assert!(alignment & alignment.wrapping_sub(1) == 0 && alignment != 0);
    if alignment == 0 && size != 0 || alignment != 0 && align(size, alignment) != size {
        // Ensure length is aligned correctly for channels and BPS.
        debug!(grf, 0, "SoundLoader_Wav: Unexpected end of stream.");
        return false;
    }

    if size == 0 {
        return true; // No need to continue.
    }

    // Allocate an extra sample to ensure the runtime resampler doesn't go out of bounds.
    data.reserve(size + alignment);
    data.resize(size, 0);

    file.read_block(data);

    match sound.bits_per_sample {
        8 => super::unsigned_to_signed(data),

        16 => {
            // 16-bit samples in wav files are little endian, and may need to be converted to
            // native endian.
            if cfg!(target_endian = "big") {
                for sample in data.chunks_exact_mut(2) {
                    sample.swap(0, 1);
                }
            }
        }

        _ => not_reached(),
    }

    true
}
