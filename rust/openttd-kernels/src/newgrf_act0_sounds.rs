/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handler for sounds (`newgrf/newgrf_act0_sounds.cpp`).
//!
//! The body runs under the loader's contract (`newgrf_loading.rs`'s module comment). The
//! `SoundEntry` records are `_sounds`' (`newgrf_sound.rs`); no entry is kept across a call
//! that allocates sounds.
use crate::debug::grf_msg;
use crate::math::clamp;
use crate::newgrf::GRFFileRef;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_sound::get_sound;
use crate::sound_type::{ORIGINAL_SAMPLE_COUNT, SOUND_EFFECT_MAX_VOLUME, SoundID};

/// `SoundEffectChangeInfo`: define properties for sound effects.
/// @param first Local ID of the first sound.
/// @param last Local ID of the last sound.
/// @param prop The property to change.
/// @param buf The property value.
/// @return `ChangeInfoResult`.
///
/// `grffile` is `_cur_gps.grffile`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "GetSound's SoundID parameter, which narrows the uint sum as the original's call does"
)]
pub(crate) fn sound_effect_change_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;
    if first == last {
        return Ok(ret);
    }
    let shared = grffile.shared();

    if grffile.sound_offset() == 0 {
        grf_msg!(1, "SoundEffectChangeInfo: No effects defined, skipping");
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    if last.wrapping_sub(ORIGINAL_SAMPLE_COUNT) > u32::from(grffile.num_sounds()) {
        grf_msg!(
            1,
            "SoundEffectChangeInfo: Attempting to change undefined sound effect ({}), max ({}). Ignoring.",
            last,
            ORIGINAL_SAMPLE_COUNT + u32::from(grffile.num_sounds())
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    for _id in first..last {
        let sound = get_sound(
            shared,
            SoundID::from_base(
                first
                    .wrapping_add(grffile.sound_offset())
                    .wrapping_sub(ORIGINAL_SAMPLE_COUNT) as u16,
            ),
        );

        match prop {
            // Relative volume
            0x08 => sound.set_volume(0, clamp(buf.read_byte()?, 0, SOUND_EFFECT_MAX_VOLUME)),

            // Priority
            0x09 => sound.set_priority(0, buf.read_byte()?),

            // Override old sound
            0x0A => {
                let orig_sound = SoundID::from_base(u16::from(buf.read_byte()?));

                if u32::from(orig_sound.base()) >= ORIGINAL_SAMPLE_COUNT {
                    grf_msg!(
                        1,
                        "SoundEffectChangeInfo: Original sound {} not defined (max {})",
                        orig_sound.base(),
                        ORIGINAL_SAMPLE_COUNT
                    );
                } else {
                    let old_sound = get_sound(shared, orig_sound);

                    // Literally copy the data of the new sound over the original
                    old_sound.assign(0, sound);
                }
            }

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}
