/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handler for canals (`newgrf/newgrf_act0_canals.cpp`).
//!
//! The body runs under the loader's contract (`newgrf_loading.rs`'s module comment).
use crate::debug::grf_msg;
use crate::newgrf::{CanalFeature, GRFFileRef};
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_callbacks::CanalCallbackMasks;
use crate::newgrf_internal::ChangeInfoResult;

/// `CanalChangeInfo`: define properties for water features.
/// @param first Local ID of the first water feature.
/// @param last Local ID of the last water feature.
/// @param prop The property to change.
/// @param buf The property value.
/// @return `ChangeInfoResult`.
///
/// `grffile` is `_cur_gps.grffile`.
pub(crate) fn canal_change_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    if last > u32::from(CanalFeature::CF_END.to_underlying()) {
        grf_msg!(
            1,
            "CanalChangeInfo: Canal feature 0x{:02X} is invalid, max {}, ignoring",
            last,
            CanalFeature::CF_END.to_underlying()
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    for id in first..last {
        // `CanalProperties *cp = &_cur_gps.grffile->canal_local_properties[id]`.
        let id = id as usize;

        match prop {
            0x08 => grffile.set_canal_local_properties_callback_mask(
                id,
                CanalCallbackMasks::from_base(buf.read_byte()?),
            ),

            0x09 => grffile.set_canal_local_properties_flags(id, buf.read_byte()?),

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}
