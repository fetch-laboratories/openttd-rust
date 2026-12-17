/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handler for badges (`newgrf/newgrf_act0_badges.cpp`).
//!
//! The body runs under the loader's contract (`newgrf_loading.rs`'s module comment). A badge
//! `GetBadge` returns is not kept across `GetOrCreateBadge`, which may grow the badges.
use crate::debug::grf_msg;
use crate::newgrf::GRFFileRef;
use crate::newgrf_badge::{get_badge, get_or_create_badge};
use crate::newgrf_badge_type::BadgeFlags;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_internal::ChangeInfoResult;

/// `BadgeChangeInfo`: define properties for badges.
///
/// `grffile` is `_cur_gps.grffile`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the badge map's uint16_t key, which every tag below last < UINT16_MAX fits, and \
              static_cast<BadgeFlags>(buf.ReadDWord()), the uint8_t set from the uint32_t"
)]
pub(crate) fn badge_change_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;
    let shared = grffile.shared();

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
            None
        } else {
            it.map(|index| get_badge(shared, index))
        };

        match prop {
            // Label
            0x08 => {
                let label = buf.read_string_bytes();
                let index = get_or_create_badge(shared, label);
                grffile.set_badge_map(id as u16, index);
            }

            // Flags
            0x09 => {
                let flags = buf.read_dword()?;
                // Always a badge: an undefined tag returned above.
                if let Some(badge) = badge {
                    // `static_cast<BadgeFlags>`, which truncates to the set's byte.
                    badge.set_flags(BadgeFlags::from_base(flags as u8));
                }
            }

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}
