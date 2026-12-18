/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handler for badges (`newgrf/newgrf_act0_badges.cpp`).
//!
//! The body runs under the loader's contract (`newgrf_loading.rs`'s module comment). A badge
//! `GetBadge` returns is not kept across `GetOrCreateBadge`, which may grow the badges, and is
//! written by a field-sized store.
use crate::debug::grf_msg;
use crate::newgrf::GRFFileRef;
use crate::newgrf_badge::{get_badge, get_or_create_badge};
use crate::newgrf_badge_type::BadgeFlags;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_internal::ChangeInfoResult;
use crate::raw_field::{read_field, write_field};

/// `BadgeChangeInfo`: define properties for badges.
///
/// `grffile` is `_cur_gps.grffile`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the badge map's uint16_t key, which every tag below last < UINT16_MAX fits, and \
              static_cast<BadgeFlags>(buf.ReadDWord()), the uint8_t set from the uint32_t"
)]
#[expect(
    unsafe_code,
    reason = "field-sized accesses of the live badge (the module's contract)"
)]
pub(crate) fn badge_change_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    if last >= u32::from(u16::MAX) {
        grf_msg!(
            1,
            "BadgeChangeInfo: Tag {} is invalid, max {}, ignoring",
            last,
            u16::MAX - 1
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    for id in first..last {
        let it = grffile.badge_map_find(id as u16);
        if prop != 0x08 && it.is_none() {
            grf_msg!(
                1,
                "BadgeChangeInfo: Attempt to modify undefined tag {}, ignoring",
                id
            );
            return Ok(ChangeInfoResult::CIR_INVALID_ID);
        }

        let badge = if prop == 0x08 {
            std::ptr::null_mut()
        } else {
            it.map_or(std::ptr::null_mut(), get_badge)
        };

        match prop {
            // Label
            0x08 => {
                let label = buf.read_string_bytes();
                let index = read_field!(get_or_create_badge(label), index);
                grffile.set_badge_map(id as u16, index);
            }

            // Flags
            0x09 => {
                // Always a badge: an undefined tag returned above. `static_cast<BadgeFlags>`,
                // which truncates to the set's byte.
                write_field!(badge, flags, BadgeFlags::from_base(buf.read_dword()? as u8));
            }

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}
