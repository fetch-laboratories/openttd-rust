/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `cargopacket_sl.cpp`: code handling saving and loading of cargo packets, and
//! `CargoPacket::AfterLoad`. The rows are the packet pool's records (`cargopacket.rs`), which
//! the table addresses in place; a record is reached by reference only between codec calls.
//! `after_load` runs under the contract of `cargo_storage.rs`, once the pointers are fixed.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_null, slc_var, sle_condvar, sle_var};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, iterate_array,
    set_array_index, version_before,
};
use crate::cargo_storage::{StationCargoList, VehicleCargoList};
use crate::cargo_type::CargoType;
use crate::cargopacket::{CARGOPACKET_POOL, CargoPacket, CargoPacketID};
use crate::map_func::World;
use crate::raw_field::{read_field, write_field};
use crate::services::Services;
use crate::station::BaseStation;
use crate::station_type::StationID;
use crate::tile_type::TileIndex;
use std::mem::offset_of;

/// `_cargopacket_desc`.
static CARGOPACKET_DESC: [SaveLoad; 13] = [
    sle_var(
        b"source",
        offset_of!(CargoPacket, first_station),
        VarTypes::SLE_UINT16,
    ),
    sle_var(
        b"source_xy",
        offset_of!(CargoPacket, source_xy),
        VarTypes::SLE_UINT32,
    ),
    sle_condvar(
        b"loaded_at_xy",
        offset_of!(CargoPacket, next_hop),
        VarTypes::SLE_FILE_U32.or(VarTypes::SLE_VAR_U16),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_REMOVE_LOADED_AT_XY,
    ),
    sle_condvar(
        b"loaded_at_xy",
        offset_of!(CargoPacket, next_hop),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_REMOVE_LOADED_AT_XY,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_var(
        b"count",
        offset_of!(CargoPacket, count),
        VarTypes::SLE_UINT16,
    ),
    sle_condvar(
        b"days_in_transit",
        offset_of!(CargoPacket, periods_in_transit),
        VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_MORE_CARGO_AGE,
    ),
    sle_condvar(
        b"days_in_transit",
        offset_of!(CargoPacket, periods_in_transit),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_MORE_CARGO_AGE,
        SaveLoadVersion::SLV_PERIODS_IN_TRANSIT_RENAME,
    ),
    sle_condvar(
        b"periods_in_transit",
        offset_of!(CargoPacket, periods_in_transit),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_PERIODS_IN_TRANSIT_RENAME,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_var(
        b"feeder_share",
        offset_of!(CargoPacket, feeder_share),
        VarTypes::SLE_INT64,
    ),
    sle_condvar(
        b"source_type",
        offset_of!(CargoPacket, source_type),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SLV_125,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"source_id",
        offset_of!(CargoPacket, source_id),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_125,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"travelled.x",
        offset_of!(CargoPacket, travelled_x),
        VarTypes::SLE_INT16,
        SaveLoadVersion::SLV_CARGO_TRAVELLED,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"travelled.y",
        offset_of!(CargoPacket, travelled_y),
        VarTypes::SLE_INT16,
        SaveLoadVersion::SLV_CARGO_TRAVELLED,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// Original field order for `_cargopacket_desc`.
static CARGOPACKET_SL_COMPAT: [SaveLoadCompat; 9] = [
    slc_var(b"source"),
    slc_var(b"source_xy"),
    slc_var(b"loaded_at_xy"),
    slc_var(b"count"),
    slc_var(b"days_in_transit"),
    slc_var(b"feeder_share"),
    slc_var(b"source_type"),
    slc_var(b"source_id"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_121),
];

/// `CAPAChunkHandler`.
pub(super) struct CapaChunkHandler;

/// The chunk of the cargo packets.
pub(super) static CAPA: CapaChunkHandler = CapaChunkHandler;

impl RustChunkHandler for CapaChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"CAPA")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    #[expect(unsafe_code, reason = "reads each live packet's index")]
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &CARGOPACKET_DESC)?;

        for cp in CARGOPACKET_POOL.iter() {
            set_array_index(read_field!(cp, index).base());
            sl_object(services, cp.cast(), &CARGOPACKET_DESC)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_sign_loss,
        reason = "CargoPacketID(index) converts the int to uint32_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &CARGOPACKET_DESC, &CARGOPACKET_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let cp = CARGOPACKET_POOL
                .allocate_at(CargoPacketID::from_base(index as u32), CargoPacket::new)
                .map_err(corrupt)?;
            sl_object(services, cp.cast(), &slt)?;
        }
        Ok(())
    }
}

/// The station tables `after_load` reads the stations and vehicles through.
struct AfterLoad<'a> {
    shared: &'a Services,
    catchment: &'a crate::station::CatchmentServices,
    links: &'a crate::station_service::Links,
    vehicles: &'a crate::newgrf_vehicle::Services,
}

impl<'a> AfterLoad<'a> {
    #[expect(unsafe_code, reason = "borrows the process-lifetime tables")]
    fn new(shared: &'a Services) -> Self {
        // SAFETY: The shared table names the process-lifetime catchment table, and that the
        // visit, link and vehicle tables.
        unsafe {
            let catchment = &*(shared.station_catchment)();
            let links = (*catchment.visits).links;
            Self {
                shared,
                catchment,
                links,
                vehicles: &*links.vehicle_resolver,
            }
        }
    }

    /// `for (Vehicle *v : Vehicle::Iterate())`, each vehicle's tile and `cargo`.
    fn for_each_vehicle(&self, mut body: impl FnMut(TileIndex, *mut VehicleCargoList)) {
        for v in crate::vehicle_base::vehicles(self.shared, self.vehicles) {
            body(v.tile(), v.cargo(self.vehicles));
        }
    }

    /// `for (Station *st : Station::Iterate()) for (GoodsEntry &ge : st->goods)`, each entry's
    /// station and `ge.GetData().cargo`, without the entries that have no data.
    fn for_each_goods_entry(&self, mut body: impl FnMut(*mut BaseStation, *mut StationCargoList)) {
        let mut st = (self.catchment.next_station)(u32::from(StationID::Begin.base()));
        while !st.is_null() {
            for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
                let list = self.links.station_cargo(st, cargo).cast_mut();
                if list.is_null() {
                    continue;
                }
                body(st, list);
            }
            st = (self.catchment.next_station)(u32::from((self.catchment.id)(st).base()) + 1);
        }
    }

    /// `Station::IsValidID(id) ? Station::Get(id)->xy`, `None` where there is no station.
    fn station_xy(&self, id: StationID) -> Option<TileIndex> {
        let st = (self.catchment.station_if_valid)(id);
        (!st.is_null()).then(|| crate::base_station_base::xy(st))
    }
}

/// `CargoPacket::AfterLoad`: savegame conversion for cargopackets.
#[expect(unsafe_code, reason = "the live lists of every vehicle and station")]
fn after_load(shared: &Services) {
    let s = AfterLoad::new(shared);

    if version_before(SaveLoadVersion::SLV_44) {
        /* If we remove a station while cargo from it is still en route, payment calculation will assume
         * 0, 0 to be the source of the cargo, resulting in very high payments usually. v->source_xy
         * stores the coordinates, preserving them even if the station is removed. However, if a game is loaded
         * where this situation exists, the cargo-source information is lost. in this case, we set the source
         * to the current tile of the vehicle to prevent excessive profits
         */
        let set_source = |cp: *mut CargoPacket, fallback: TileIndex| {
            let source = s.station_xy(StationID::from_base(read_field!(cp, first_station)));
            write_field!(cp, source_xy, source.unwrap_or(fallback).base());
        };
        s.for_each_vehicle(|tile, list| {
            // SAFETY: The vehicle's live list, which the body does not change.
            for cp in unsafe { &*list }.packets() {
                set_source(cp, tile);
            }
        });

        /* Store position of the station where the goods come from, so there
         * are no very high payments when stations get removed. However, if the
         * station where the goods came from is already removed, the source
         * information is lost. In that case we set it to the position of this
         * station */
        s.for_each_goods_entry(|st, list| {
            // SAFETY: The goods entry's live list, which the body does not change.
            for cp in unsafe { &*list }.packets() {
                set_source(cp, crate::base_station_base::xy(st));
            }
        });
    }

    if version_before(SaveLoadVersion::SLV_120) {
        /* CargoPacket's source should be either StationID::Invalid() or a valid station */
        for cp in CARGOPACKET_POOL.iter() {
            let first_station = StationID::from_base(read_field!(cp, first_station));
            if (s.catchment.station_if_valid)(first_station).is_null() {
                write_field!(cp, first_station, StationID::Invalid.base());
            }
        }
    }

    if !version_before(SaveLoadVersion::SLV_68) {
        /* Only since version 68 we have cargo packets. Savegames from before used
         * 'new CargoPacket' + cargolist.Append so their caches are already
         * correct and do not need rebuilding. */
        // SAFETY: The vehicle's live list and packets.
        s.for_each_vehicle(|_, list| unsafe { VehicleCargoList::invalidate_cache(list) });

        // SAFETY: The goods entry's live list and packets.
        s.for_each_goods_entry(|_, list| unsafe { StationCargoList::invalidate_cache(list) });
    }

    if version_before(SaveLoadVersion::SLV_181) {
        // SAFETY: The vehicle's live list, which nothing else borrows.
        s.for_each_vehicle(|_, list| unsafe { (*list).keep_all() });
    }

    /* Before this version, we didn't track how far cargo actually traveled in vehicles. Make best-effort estimates of this. */
    if version_before(SaveLoadVersion::SLV_CARGO_TRAVELLED) {
        estimate_travelled(&s);
    }

    /* in_vehicle is a NOSAVE; it tells if cargo is in a vehicle or not. Restore the value in here. */
    if crate::services_assert::asserting() {
        s.for_each_vehicle(|_, list| {
            // SAFETY: The vehicle's live list, which the body does not change.
            for cp in unsafe { &*list }.packets() {
                write_field!(cp, in_vehicle, 1);
            }
        });
    }
}

/// `CargoPacket::AfterLoad`'s estimates before `SLV_CARGO_TRAVELLED`.
#[expect(unsafe_code, reason = "the live lists of every vehicle and station")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "`travelled.x = TileX(source_xy) - TileX(st->xy)` narrows the `uint` difference to `int16_t`"
)]
fn estimate_travelled(s: &AfterLoad<'_>) {
    /* Update the cargo-traveled in stations as if they arrived from the source tile. */
    s.for_each_goods_entry(|st, list| {
        let map = World::new(s.shared).dimensions;
        let xy = crate::base_station_base::xy(st);
        // SAFETY: The goods entry's live list, which the body does not change.
        for cp in unsafe { &*list }.packets() {
            let source_xy = TileIndex::from_base(read_field!(cp, source_xy));
            if source_xy != TileIndex::INVALID_TILE && source_xy != xy {
                let x = map.tile_x(source_xy).wrapping_sub(map.tile_x(xy)) as i16;
                let y = map.tile_y(source_xy).wrapping_sub(map.tile_y(xy)) as i16;
                write_field!(cp, travelled_x, x);
                write_field!(cp, travelled_y, y);
            }
        }
    });

    /* Update the cargo-traveled in vehicles as if they were loaded at the source tile. */
    s.for_each_vehicle(|_, list| {
        // SAFETY: The vehicle's live list, which the body does not change.
        for cp in unsafe { &*list }.packets() {
            let source_xy = TileIndex::from_base(read_field!(cp, source_xy));
            if source_xy != TileIndex::INVALID_TILE {
                // SAFETY: A live packet of the list; the reference ends with the call.
                unsafe { (*cp).update_loading_tile(s.shared, source_xy) };
            }
        }
    });
}

/// [`after_load`]'s export, for `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_packet_after_load(shared: &Services) {
    after_load(shared);
}

#[cfg(test)]
mod tests;
