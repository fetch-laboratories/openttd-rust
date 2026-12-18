/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `cheat_sl.cpp` and `compat/cheat_sl_compat.h`: code handling saving and loading of cheats.
//! The table addresses `_cheats`, a Rust static (`cheat.rs`), in place.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_null, slc_var, sle_condvar, sle_var};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt,
    get_field_length, iterate_array, set_array_index, version_before,
};
use crate::cheat::cheats;
use crate::cheat_type::Cheats;
use std::mem::offset_of;

/// `_cheats_desc`.
static CHEATS_DESC: [SaveLoad; 18] = [
    sle_var(
        b"magic_bulldozer.been_used",
        offset_of!(Cheats, magic_bulldozer.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"magic_bulldozer.value",
        offset_of!(Cheats, magic_bulldozer.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"switch_company.been_used",
        offset_of!(Cheats, switch_company.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"switch_company.value",
        offset_of!(Cheats, switch_company.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"money.been_used",
        offset_of!(Cheats, money.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"money.value",
        offset_of!(Cheats, money.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"crossing_tunnels.been_used",
        offset_of!(Cheats, crossing_tunnels.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"crossing_tunnels.value",
        offset_of!(Cheats, crossing_tunnels.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"no_jetcrash.been_used",
        offset_of!(Cheats, no_jetcrash.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"no_jetcrash.value",
        offset_of!(Cheats, no_jetcrash.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"change_date.been_used",
        offset_of!(Cheats, change_date.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"change_date.value",
        offset_of!(Cheats, change_date.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"setup_prod.been_used",
        offset_of!(Cheats, setup_prod.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"setup_prod.value",
        offset_of!(Cheats, setup_prod.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"edit_max_hl.been_used",
        offset_of!(Cheats, edit_max_hl.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"edit_max_hl.value",
        offset_of!(Cheats, edit_max_hl.value),
        VarTypes::SLE_BOOL,
    ),
    sle_condvar(
        b"station_rating.been_used",
        offset_of!(Cheats, station_rating.been_used),
        VarTypes::SLE_BOOL,
        SaveLoadVersion::SLV_STATION_RATING_CHEAT,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"station_rating.value",
        offset_of!(Cheats, station_rating.value),
        VarTypes::SLE_BOOL,
        SaveLoadVersion::SLV_STATION_RATING_CHEAT,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// Original field order for `_cheats_desc`.
static CHEATS_SL_COMPAT: [SaveLoadCompat; 22] = [
    slc_var(b"magic_bulldozer.been_used"),
    slc_var(b"magic_bulldozer.value"),
    slc_var(b"switch_company.been_used"),
    slc_var(b"switch_company.value"),
    slc_var(b"money.been_used"),
    slc_var(b"money.value"),
    slc_var(b"crossing_tunnels.been_used"),
    slc_var(b"crossing_tunnels.value"),
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    // Need to be two NULL fields. See Load_CHTS().
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_var(b"no_jetcrash.been_used"),
    slc_var(b"no_jetcrash.value"),
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    // Need to be two NULL fields. See Load_CHTS().
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_var(b"change_date.been_used"),
    slc_var(b"change_date.value"),
    slc_var(b"setup_prod.been_used"),
    slc_var(b"setup_prod.value"),
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    // Need to be two NULL fields. See Load_CHTS().
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_var(b"edit_max_hl.been_used"),
    slc_var(b"edit_max_hl.value"),
];

/// The cheats.
pub(super) struct ChtsChunkHandler;

/// The chunk of the cheats.
pub(super) static CHTS: ChtsChunkHandler = ChtsChunkHandler;

impl RustChunkHandler for ChtsChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"CHTS")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &CHEATS_DESC)?;

        set_array_index(0);
        sl_object(services, cheats().cast(), &CHEATS_DESC)
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let mut slt = sl_compat_table_header(services, &CHEATS_DESC, &CHEATS_SL_COMPAT)?;

        if version_before(SaveLoadVersion::SLV_TABLE_CHUNKS) {
            let mut count = get_field_length();
            let mut oslt = Vec::new();

            /* Cheats were added over the years without a savegame bump. They are
             * stored as 2 SLE_BOOLs per entry. "count" indicates how many SLE_BOOLs
             * are stored for this savegame. So read only "count" SLE_BOOLs (and in
             * result "count / 2" cheats). */
            for sld in slt {
                // `count` is a `size_t`: a field length of 0 wraps, and every entry is kept.
                count = count.wrapping_sub(1);
                oslt.push(sld);

                if count == 0 {
                    break;
                }
            }
            slt = oslt;
        }

        if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? == -1 {
            return Ok(());
        }
        sl_object(services, cheats().cast(), &slt)?;
        if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? != -1 {
            return Err(corrupt("Too many CHTS entries"));
        }
        Ok(())
    }
}
