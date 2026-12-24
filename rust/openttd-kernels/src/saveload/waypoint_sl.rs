/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `waypoint_sl.cpp`: code handling loading of the waypoints that were not stations yet, and
//! their conversion.
//!
//! `CHKP` loads the old waypoints into a process-wide list, which `AfterLoadGame` turns into
//! waypoints of the station pool. The list is serialized by the game-state mutex. A row is
//! addressed by the codec for one call at a time, and no borrow of the list spans a call that
//! can reach it.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, sle_condref, sle_condsstr, sle_condvar, sle_var};
use super::object::sl_object;
use super::strings_sl::copy_from_old_name;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion, Status, VarTypes, corrupt,
    iterate_array, shared_services, version_before,
};
use crate::base_station_base::{self, BaseStation, StationPoolSource, StationRectMode};
use crate::bitmath_func::{gb_u8, has_bit};
use crate::company_type::Owner;
use crate::debug::debug;
use crate::game_state::GameState;
use crate::map_func::{Map, World};
use crate::newgrf_class::ClassSpec;
use crate::newgrf_station::{StationClass, StationClassID, StationSpec, commands};
use crate::order_type::OrderType;
use crate::orders::{Leaves, OrderRef, iterate_lists};
use crate::services::{ByteSpan, Services};
use crate::station_type::{StationFacilities, StationFacility, StationID};
use crate::strings_type::StringID;
use crate::table::strings::STR_SV_STNAME_WAYPOINT;
use crate::tile_type::{TileIndex, TileType};
use crate::timer_game_calendar::CalendarDate;
use crate::town::record::TOWN_POOL;
use crate::town_type::{TownHandle, TownID};
use crate::vehicle_base::vehicles;
use crate::vehicle_type::VehicleType;
use std::mem::offset_of;

/// `OldWaypointID`.
type OldWaypointID = u16;

/// Helper structure to convert from the old waypoint system.
struct OldWaypoint {
    index: OldWaypointID,
    xy: TileIndex,
    town_index: TownID,
    /// The town; its reference number between loading and pointer fixing.
    town: *mut TownHandle,
    town_cn: u16,
    string_id: StringID,
    name: Vec<u8>,
    delete_ctr: u8,
    build_date: CalendarDate,
    localidx: u8,
    grfid: u32,
    spec: *const StationSpec,
    owner: Owner,

    new_index: StationID,
}

impl OldWaypoint {
    /// `emplace_back()`'s value-initialised row, of the old index `index`.
    const fn new(index: OldWaypointID) -> Self {
        Self {
            index,
            xy: TileIndex::from_base(0),
            town_index: TownID::from_base(0),
            town: std::ptr::null_mut(),
            town_cn: 0,
            string_id: StringID::from_base(0),
            name: Vec::new(),
            delete_ctr: 0,
            build_date: CalendarDate::from_base(0),
            localidx: 0,
            grfid: 0,
            spec: std::ptr::null(),
            owner: Owner::from_base(0),
            new_index: StationID::from_base(0),
        }
    }
}

/// Temporary array with old waypoints.
static OLD_WAYPOINTS: GameState<Vec<OldWaypoint>> = GameState::new(Vec::new());

/// Run `f` on the old waypoints. `f` calls nothing that reaches them again.
#[expect(unsafe_code, reason = "borrows the process-wide list")]
fn with_old_waypoints<R>(f: impl FnOnce(&mut Vec<OldWaypoint>) -> R) -> R {
    // SAFETY: The module's contract: serialized, and the only borrow until `f` returns.
    f(unsafe { &mut *OLD_WAYPOINTS.get() })
}

/// `UpdateWaypointOrder`: update the waypoint orders to get the new waypoint ID. `o` is the
/// order to check.
fn update_waypoint_order(old_waypoints: &[OldWaypoint], o: OrderRef) {
    if !o.view().is_type(OrderType::OT_GOTO_WAYPOINT) {
        return;
    }

    for wp in old_waypoints {
        if wp.index != o.view().get_destination().base() {
            continue;
        }

        o.set_destination(wp.new_index.into());
        return;
    }
}

/// The error at which `MoveWaypointsToBaseStations` stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MoveError {
    /// `SlError(STR_ERROR_TOO_MANY_STATIONS_LOADING)`.
    TooManyStations,
    /// `SlErrorCorrupt("Waypoint with invalid tile")`.
    InvalidTile,
}

/// Find each old waypoint's custom spec, and before `SLV_17` write its index to the map.
fn find_specs(w: &World<'_>, old_waypoints: &mut [OldWaypoint]) {
    /* In version 17, ground type is moved from m2 to m4 for depots and
     * waypoints to make way for storing the index in m2. The custom graphics
     * id which was stored in m4 is now saved as a grf/id reference in the
     * waypoint struct. */
    if version_before(SaveLoadVersion::SLV_17) {
        for wp in old_waypoints {
            if wp.delete_ctr != 0 {
                continue; // The waypoint was deleted
            }

            /* Waypoint indices were not added to the map prior to this. */
            let tile = wp.xy;
            let _ = w.types.set_m2(tile, wp.index);

            if has_bit(World::byte(w.types.m3(tile)), 4) {
                wp.spec = StationClass::get(StationClassID::STAT_CLASS_WAYP)
                    .get_spec(u32::from(World::byte(w.types.m4(tile))) + 1);
            }
        }
    } else {
        /* As of version 17, we recalculate the custom graphic ID of waypoints
         * from the GRF ID / station index. */
        for wp in old_waypoints {
            let class = StationClass::get(StationClassID::STAT_CLASS_WAYP);
            let found = (0..class.get_spec_count())
                .map(|index| class.get_spec(index))
                .find(|&spec| {
                    !spec.is_null()
                        && StationSpec::grfid(spec) == wp.grfid
                        && StationSpec::local_id(spec) == u16::from(wp.localidx)
                });
            if let Some(spec) = found {
                wp.spec = spec;
            }
        }
    }
}

/// Whether `tile` is the rail waypoint tile of the old waypoint `index`.
fn is_old_waypoint_tile(w: &World<'_>, tile: TileIndex, index: OldWaypointID) -> bool {
    w.is_tile_type(tile, TileType::MP_RAILWAY)
        && gb_u8(World::byte(w.types.m5(tile)), 6, 2) == 2 // RAIL_TILE_WAYPOINT
        && World::word(w.types.m2(tile)) == index
}

/// The tile of the old waypoint `wp`, or `INVALID_TILE`.
fn find_tile(w: &World<'_>, wp: &OldWaypoint) -> TileIndex {
    let t = wp.xy;
    /* Sometimes waypoint (sign) locations became disconnected from their actual location in
     * the map array. If this is the case, try to locate the actual location in the map array */
    if is_old_waypoint_tile(w, t, wp.index) {
        return t;
    }
    debug!(
        sl,
        0,
        "Found waypoint tile {} with invalid position",
        t.base()
    );
    for tile in Map::iterate(w.types.count()) {
        if is_old_waypoint_tile(w, tile, wp.index) {
            debug!(sl, 0, "Found actual waypoint position at {}", tile.base());
            return tile;
        }
    }
    TileIndex::INVALID_TILE
}

/// Make the waypoint of the old waypoint `wp` at its tile `t`.
#[expect(unsafe_code, reason = "extends the new record's rectangle")]
fn make_waypoint(w: &World<'_>, wp: &OldWaypoint, t: TileIndex) -> *mut BaseStation {
    let s = commands(w.shared);
    let new_wp = (s.new_waypoint)(t.base());
    base_station_base::set_town(new_wp, wp.town);
    base_station_base::set_town_cn(new_wp, wp.town_cn);
    base_station_base::set_name(new_wp, ByteSpan::of(&wp.name));
    base_station_base::set_delete_ctr(new_wp, 0); // Just reset delete counter for once.
    base_station_base::set_build_date(new_wp, wp.build_date);
    base_station_base::set_owner(new_wp, wp.owner);
    base_station_base::set_string_id(new_wp, STR_SV_STNAME_WAYPOINT);

    /* The tile might've been reserved! */
    let m5 = World::byte(w.types.m5(t));
    let reserved = !version_before(SaveLoadVersion::SLV_100) && has_bit(m5, 4);

    /* The tile really has our waypoint, so reassign the map array */
    (s.make_rail_waypoint)(
        t.base(),
        w.owner(t).base(),
        base_station_base::index(new_wp).base(),
        gb_u8(m5, 0, 1),
        0,
        w.get_rail_type(t),
    );
    base_station_base::add_facilities(
        new_wp,
        StationFacilities::from_element(StationFacility::Train),
    );
    base_station_base::set_owner(new_wp, w.owner(t));

    w.set_rail_station_reservation(t, reserved);

    if !wp.spec.is_null() {
        let specindex = crate::station_association::allocate(wp.spec, new_wp);
        if specindex.valid {
            crate::station_association::assign(wp.spec, new_wp, specindex.value);
        }
        (s.set_custom_rail_index)(t.base(), if specindex.valid { specindex.value } else { 0 });
    }
    // SAFETY: The new live record, which nothing else borrows for the call.
    unsafe { &mut *base_station_base::rect(new_wp) }.before_add_tile(
        t,
        StationRectMode::ADD_FORCE,
        &crate::station::Ctx::from_world(w),
    );
    new_wp
}

/// The body of [`move_waypoints_to_base_stations`] over the list it took.
#[expect(unsafe_code, reason = "updates the live pool descriptor's credit")]
fn convert(
    s: &Services,
    orders: &Leaves,
    old_waypoints: &mut [OldWaypoint],
) -> Result<(), MoveError> {
    let w = World::new(s);
    find_specs(&w, old_waypoints);

    // SAFETY: The process-lifetime descriptor, mutated only under the game-state mutex.
    if !unsafe { s.station_pool().can_allocate(old_waypoints.len()) } {
        return Err(MoveError::TooManyStations);
    }

    /* All saveload conversions have been done. Create the new waypoints! */
    for wp in &mut *old_waypoints {
        let t = find_tile(&w, wp);
        if t == TileIndex::INVALID_TILE {
            return Err(MoveError::InvalidTile);
        }
        wp.new_index = base_station_base::index(make_waypoint(&w, wp, t));
    }

    /* Update the orders of vehicles */
    for ol in iterate_lists(orders) {
        // The original dereferences the first vehicle, which every list of a load has.
        let Some(first) = ol.get_first_shared_vehicle() else {
            crate::services_assert::not_reached()
        };
        if first.r#type() != VehicleType::VEH_TRAIN {
            continue;
        }

        for index in 0..ol.len() {
            update_waypoint_order(old_waypoints, ol.order(index));
        }
    }

    for v in vehicles(s) {
        if v.r#type() != VehicleType::VEH_TRAIN {
            continue;
        }

        // SAFETY: The live vehicle's current order, which nothing else borrows.
        let order = unsafe { &mut *v.current_order_pointer() }.edit();
        update_waypoint_order(old_waypoints, order);
    }
    Ok(())
}

/// `MoveWaypointsToBaseStations`: perform all steps to upgrade from the old waypoints to the
/// new version that uses station. This includes some old saveload mechanics. An error leaves
/// the old waypoints in the list.
fn move_waypoints_to_base_stations(s: &Services, orders: &Leaves) -> Result<(), MoveError> {
    let mut old_waypoints = with_old_waypoints(std::mem::take);
    let result = convert(s, orders, &mut old_waypoints);
    if result.is_err() {
        with_old_waypoints(|list| *list = old_waypoints);
    }
    result
}

/// [`move_waypoints_to_base_stations`] for `AfterLoadGame`: an
/// `OPENTTD_RUST_MOVE_WAYPOINTS_*` result, whose error the caller raises.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_move_waypoints_to_base_stations(
    s: &Services,
    orders: &Leaves,
) -> u8 {
    match move_waypoints_to_base_stations(s, orders) {
        Ok(()) => 0,
        Err(MoveError::TooManyStations) => 1,
        Err(MoveError::InvalidTile) => 2,
    }
}

/// `ResetOldWaypoints`.
fn reset_old_waypoints() {
    with_old_waypoints(|list| *list = Vec::new());
}

/// [`reset_old_waypoints`] for `ResetSaveloadData`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_reset_old_waypoints() {
    reset_old_waypoints();
}

/// `_old_waypoint_desc`.
static OLD_WAYPOINT_DESC: [SaveLoad; 14] = [
    sle_condvar(
        b"xy",
        offset_of!(OldWaypoint, xy),
        VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_6,
    ),
    sle_condvar(
        b"xy",
        offset_of!(OldWaypoint, xy),
        VarTypes::SLE_UINT32,
        SaveLoadVersion::SLV_6,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"town_index",
        offset_of!(OldWaypoint, town_index),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_12,
        SaveLoadVersion::SLV_122,
    ),
    sle_condref(
        b"town",
        offset_of!(OldWaypoint, town),
        SLRefType::REF_TOWN,
        SaveLoadVersion::SLV_122,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"town_cn",
        offset_of!(OldWaypoint, town_cn),
        VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
        SaveLoadVersion::SLV_12,
        SaveLoadVersion::SLV_89,
    ),
    sle_condvar(
        b"town_cn",
        offset_of!(OldWaypoint, town_cn),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_89,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"string_id",
        offset_of!(OldWaypoint, string_id),
        VarTypes::SLE_STRINGID,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_84,
    ),
    sle_condsstr(
        b"name",
        offset_of!(OldWaypoint, name),
        VarTypes::SLE_STR,
        SaveLoadVersion::SLV_84,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_var(
        b"delete_ctr",
        offset_of!(OldWaypoint, delete_ctr),
        VarTypes::SLE_UINT8,
    ),
    sle_condvar(
        b"build_date",
        offset_of!(OldWaypoint, build_date),
        VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_I32),
        SaveLoadVersion::SLV_3,
        SaveLoadVersion::SLV_31,
    ),
    sle_condvar(
        b"build_date",
        offset_of!(OldWaypoint, build_date),
        VarTypes::SLE_INT32,
        SaveLoadVersion::SLV_31,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"localidx",
        offset_of!(OldWaypoint, localidx),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SLV_3,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"grfid",
        offset_of!(OldWaypoint, grfid),
        VarTypes::SLE_UINT32,
        SaveLoadVersion::SLV_17,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"owner",
        offset_of!(OldWaypoint, owner),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SLV_101,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// `CHKPChunkHandler`.
pub(super) struct ChkpChunkHandler;

/// The chunk of the old waypoints.
pub(super) static CHKP: ChkpChunkHandler = ChkpChunkHandler;

impl RustChunkHandler for ChkpChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"CHKP")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_READONLY
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "static_cast<OldWaypointID>(index)"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        /* Precaution for when loading failed and it didn't get cleared */
        reset_old_waypoints();

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let wp = with_old_waypoints(|list| {
                std::ptr::from_mut(list.push_mut(OldWaypoint::new(index as OldWaypointID)))
            });
            sl_object(services, wp.cast(), &OLD_WAYPOINT_DESC)?;
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let s = shared_services(services);
        for i in 0..with_old_waypoints(|list| list.len()) {
            let wp = with_old_waypoints(|list| std::ptr::from_mut(&mut list[i]));
            sl_object(services, wp.cast(), &OLD_WAYPOINT_DESC)?;

            if version_before(SaveLoadVersion::SLV_12) {
                let (string_id, xy) =
                    with_old_waypoints(|list| (list[i].string_id.base(), list[i].xy));
                let town_cn = if string_id & 0xC000 == 0xC000 {
                    ((string_id >> 8) & 0x3F) as u16
                } else {
                    0
                };
                let town = crate::town::spatial::closest_town_from_tile(s, xy, u32::MAX);
                with_old_waypoints(|list| {
                    list[i].town_cn = town_cn;
                    list[i].town = town.cast_mut();
                });
            } else if version_before(SaveLoadVersion::SLV_122) {
                /* Only for versions 12 .. 122 */
                let town_index = with_old_waypoints(|list| list[i].town_index);
                let Some(town) = TOWN_POOL.get_if_valid(town_index) else {
                    /* Upon a corrupted waypoint we'll likely get here. The next step will be to
                     * loop over all Ptrs procs to nullptr the pointers. However, we don't know
                     * whether we're in the nullptr or "normal" Ptrs proc. So just clear the list
                     * of old waypoints we constructed and then this waypoint (and the other
                     * possibly corrupt ones) will not be queried in the nullptr Ptrs proc run. */
                    with_old_waypoints(Vec::clear);
                    return Err(corrupt("Referencing invalid Town"));
                };
                with_old_waypoints(|list| list[i].town = town);
            }
            if version_before(SaveLoadVersion::SLV_84) {
                with_old_waypoints(|list| list[i].name = copy_from_old_name(list[i].string_id));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
