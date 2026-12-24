/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `station_sl.cpp`: code handling saving and loading of stations. `ROAD`'s rows are the road
//! stop pool's records (`roadstop_base.rs`), which the table addresses in place; a record is
//! reached by reference only between codec calls. The station chunks are C++'s.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_null, slc_var, sle_ref, sle_var};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion, Status, VarTypes, corrupt,
    iterate_array, set_array_index,
};
use crate::base_station_base::BaseStation;
use crate::newgrf_station::commands;
use crate::raw_field::read_field;
use crate::roadstop_base::{ROADSTOP_POOL, RoadStop};
use crate::services::Services;
use crate::station_type::{RoadStopID, StationID};
use crate::tile_type::TileIndex;
use std::mem::offset_of;

/// `_roadstop_desc`.
static ROADSTOP_DESC: [SaveLoad; 3] = [
    sle_var(b"xy", offset_of!(RoadStop, xy), VarTypes::SLE_UINT32),
    sle_var(b"status", offset_of!(RoadStop, status), VarTypes::SLE_UINT8),
    sle_ref(
        b"next",
        offset_of!(RoadStop, next),
        SLRefType::REF_ROADSTOPS,
    ),
];

/// Original field order for `_roadstop_desc`.
static ROADSTOP_SL_COMPAT: [SaveLoadCompat; 10] = [
    slc_var(b"xy"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_45),
    slc_var(b"status"),
    slc_null(4, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_9),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_45),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_26),
    slc_var(b"next"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_45),
    slc_null(4, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_25),
    slc_null(1, SaveLoadVersion::SLV_25, SaveLoadVersion::SLV_26),
];

/// `ROADChunkHandler`.
pub(super) struct RoadChunkHandler;

/// The chunk of the road stops.
pub(super) static ROAD: RoadChunkHandler = RoadChunkHandler;

impl RustChunkHandler for RoadChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"ROAD")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    #[expect(unsafe_code, reason = "reads each live road stop's index")]
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &ROADSTOP_DESC)?;

        for rs in ROADSTOP_POOL.iter() {
            set_array_index(u32::from(read_field!(rs, index).base()));
            sl_object(services, rs.cast(), &ROADSTOP_DESC)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "RoadStopID(index) converts the int to uint16_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &ROADSTOP_DESC, &ROADSTOP_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let rs = ROADSTOP_POOL
                .allocate_at(RoadStopID::from_base(index as u16), |index| {
                    RoadStop::new(index, TileIndex::INVALID_TILE)
                })
                .map_err(corrupt)?;

            sl_object(services, rs.cast(), &slt)?;
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        for rs in ROADSTOP_POOL.iter() {
            sl_object(services, rs.cast(), &ROADSTOP_DESC)?;
        }
        Ok(())
    }
}

/// The free pool index a save names, with the station pool's two errors, as their texts. The
/// native allocation at the index cannot fail after them.
fn free_index(shared: &Services, index: StationID) -> Result<StationID, String> {
    if index >= StationID::End {
        return Err(format!(
            "Station index {} out of range ({})",
            index.base(),
            StationID::End.base()
        ));
    }
    if !BaseStation::get_if_valid(shared, index).is_null() {
        return Err(format!("Station index {} already in use", index.base()));
    }
    Ok(index)
}

/// `new (index) Station()`, or the pool's error.
pub(super) fn new_station_at(
    shared: &Services,
    index: StationID,
) -> Result<*mut BaseStation, String> {
    let index = free_index(shared, index)?;
    Ok((commands(shared).new_station_at)(
        index,
        TileIndex::INVALID_TILE,
    ))
}

/// `new (index) Waypoint()`, or the pool's error.
pub(super) fn new_waypoint_at(
    shared: &Services,
    index: StationID,
) -> Result<*mut BaseStation, String> {
    let index = free_index(shared, index)?;
    Ok((commands(shared).new_waypoint_at)(
        index,
        TileIndex::INVALID_TILE,
    ))
}

#[cfg(test)]
mod tests;
