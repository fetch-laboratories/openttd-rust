/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The shared vehicle boundary: the canonical record and engine handles, the base `Vehicle`
//! and `GroundVehicle` service tables, and `vehicle.cpp`'s `GetNewVehiclePos`,
//! `VehicleLengthChanged` and `Vehicle::IsWaitingForUnbunching`. The tables are declared in `src/rust/vehicle_ffi.h`
//! and filled in `src/rust/vehicle_services.cpp`.
//!
//! A handle names a record that stays live until its shell is deleted, and every access to
//! it is serialized by the game-state mutex. Callers end every owner borrow before a service
//! that can reenter Rust.
#[cfg(test)]
pub(crate) mod error_tests;
pub(crate) mod lifecycle;
pub(crate) mod maintenance;
pub(crate) mod occupancy;
pub(crate) mod scheduler;
pub(crate) mod visits;

use crate::command::{PostedCommand, command_do_discard};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::debug::{Bytes, debug};
use crate::direction_func::{change_dir, dir_difference};
use crate::direction_type::{DirDiff, Direction};
use crate::engine::Lifecycle;
use crate::engine_type::EngineID;
use crate::map_func::Map;
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_config::GRFBug;
use crate::openttd::PauseMode;
use crate::services_assert::{native_assert, shared};
use crate::session::CmdPause;
use crate::string_validation::str_make_valid;
use crate::strings_func::{get_encoded_string, get_string};
use crate::strings_type::{StringID, StringParameterData};
use crate::table::strings::{STR_NEWGRF_BROKEN, STR_NEWGRF_BROKEN_VEHICLE_LENGTH};
use crate::vehicle_base::VehicleRecord;
use crate::vehicle_func::GetNewVehiclePosResult;
use crate::vehicle_type::VehicleType;
use std::ptr::NonNull;

/// Non-null live vehicle handle; `Option<VehicleRef>` crosses as a nullable pointer.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleRef(pub NonNull<VehicleRecord>);

impl VehicleRef {
    /// The handle of a non-null record.
    pub(crate) fn of(record: *mut VehicleRecord) -> Self {
        // A null record is a broken caller contract, as the native dereference would be.
        Self(NonNull::new(record).expect("vehicle record pointer is non-null"))
    }

    /// The handle of a record, or `None` for a null record.
    pub(crate) fn of_nullable(record: *mut VehicleRecord) -> Option<Self> {
        NonNull::new(record).map(Self)
    }

    /// `Vehicle::GetEngine`: retrieves the engine of the vehicle.
    /// `v.engine_type` names a valid engine.
    pub(crate) fn get_engine(
        self,
        s: &(impl crate::engine_capabilities::EnginePoolSource + ?Sized),
    ) -> EngineRef {
        crate::engine_capabilities::get(s, self.engine_type())
    }
}

/// Non-null live engine handle.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct EngineRef(pub NonNull<Lifecycle>);

crate::abi::service_table! {
    fn abi_service_table;
    /// Base `Vehicle` operations and writes shared by every vehicle type.
    "OpenTTDVehicleServices" ["vehicle_services"] => pub struct VehicleServices {
        /// `Vehicle::UpdateViewport(true)`.
        pub base_viewport: extern "C" fn(VehicleRef),
        /// `DeleteDepotHighlightOfVehicle(v)` (`depot_gui.cpp`).
        pub delete_depot_highlight: extern "C" fn(VehicleRef),
        /// `DeleteGroupHighlightOfVehicle(v)` (`group_gui.cpp`).
        pub delete_group_highlight: extern "C" fn(VehicleRef),
        /// Frees the shell and its record, the end of a deletion: only
        /// [`lifecycle::delete_vehicle`] calls it. The handle is dead afterwards.
        pub destroy: extern "C" fn(VehicleRef),
        /// `&_engine_pool.descriptor`: the engine pool's descriptor, Rust's own record.
        pub engine_pool: *const *const crate::pool::PoolDescriptor,
        /// `AfterLoadVehiclesPhase2`'s last statements: `v->sprite_cache.old_coord.left` becomes
        /// `INVALID_COORD`, then `v->UpdateViewport(false)`.
        pub load_viewport: extern "C" fn(VehicleRef),
        pub maintenance: *const maintenance::Services,
        /// `Vehicle::MarkAllViewportsDirty()`, whose result the callers discard.
        pub mark_all_viewports_dirty: extern "C" fn(VehicleRef),
        /// `new Train()` and so on for the type's class, or `new Vehicle()` for `VEH_INVALID`.
        pub new_vehicle: extern "C" fn(VehicleType) -> VehicleRef,
        /// Immutable process-wide vehicle resolver services.
        pub newgrf: extern "C" fn() -> *const crate::newgrf_vehicle::Services,
        /// The same canonical orders table used by visits/refit.
        pub orders: extern "C" fn() -> *const crate::orders::Leaves,
        /// `~Vehicle`'s `UpdateVehicleViewportHash(v, INVALID_COORD, 0, old_left, old_top)`.
        pub remove_from_viewport_hash: extern "C" fn(VehicleRef),
        /// `StopGlobalFollowVehicle(v)` (`vehicle_gui.cpp`).
        pub stop_global_follow: extern "C" fn(VehicleRef),
        /// Virtual `UpdateDeltaXY()`.
        pub update_delta: extern "C" fn(VehicleRef),
        /// The static station and depot visit table (`vehicle/visits.rs`), resolved on use.
        pub visits: extern "C" fn() -> *const visits::Services,
    }
}
/// The immutable process-wide table a getter field returns.
#[allow(unsafe_code)]
fn table<T>(getter: extern "C" fn() -> *const T) -> &'static T {
    // SAFETY: Each getter field returns a table that lives for the process.
    unsafe { &*getter() }
}

impl VehicleServices {
    /// The immutable process-wide vehicle resolver services.
    pub(crate) fn newgrf(&self) -> &'static crate::newgrf_vehicle::Services {
        table(self.newgrf)
    }
    /// The immutable process-wide station and depot visit table.
    pub(crate) fn visits(&self) -> &'static visits::Services {
        table(self.visits)
    }
    /// The immutable process-wide orders services, shared by every controller.
    pub(crate) fn orders(&self) -> &'static crate::orders::Leaves {
        table(self.orders)
    }
    /// The immutable process-wide vehicle scheduler's table, which names each controller's.
    pub(crate) fn scheduler(&self) -> &'static scheduler::SchedulerServices {
        self.orders().scheduler()
    }
    /// `VehicleEnterDepot(v)`.
    pub(crate) fn enter_depot(&self, v: VehicleRef) {
        visits::enter_depot(v, self.visits());
    }
    /// `v->UpdatePositionAndViewport()`: update the position of the vehicle, and update the
    /// viewport. `map` gives the entry's map, which only the position update reads.
    pub(crate) fn update_position_and_viewport(&self, v: VehicleRef, map: impl FnOnce() -> Map) {
        if v.r#type() != VehicleType::VEH_EFFECT {
            occupancy::update_position(v, map());
        }
        (self.base_viewport)(v);
    }
    /// `v->HandleLoading(mode)`: handle the loading of the vehicle; when not it skips
    /// through dummy orders and does nothing in all other cases. `mode` is whether this is
    /// the non-first call for this vehicle in this tick.
    ///
    /// The `switch` on `current_order.GetType()` is tested here, inline at each controller's
    /// call, because most calls take its `default: return;`; `visits::handle_loading` holds
    /// the `OT_LOADING` and `OT_DUMMY` arms out of line.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn handle_loading(&self, v: VehicleRef, mode: bool) {
        if matches!(
            v.current_order().get_type(),
            crate::order_type::OrderType::OT_LOADING | crate::order_type::OrderType::OT_DUMMY
        ) {
            visits::handle_loading(v, mode, self.visits());
        }
    }
    /// `ErrorUnknownCallbackResult(e->GetGRFID(), callback, result)` for an engine's callback
    /// result.
    pub(crate) fn unknown_callback_result(
        &self,
        engine: EngineRef,
        callback: CallbackID,
        result: u16,
    ) {
        let capabilities = self.newgrf().capabilities;
        crate::newgrf_commons::error_unknown_callback_result(
            crate::engine_capabilities::get_grfid(capabilities, engine),
            callback,
            result,
        );
    }
}

/// `ShowNewGrfVehicleError`: displays a "`NewGrf` Bug" error message for a engine, and pauses the
/// game if not networking.
///
/// - `engine`: the engine that caused the problem.
/// - `part1`: part 1 of the error message, taking the grfname as parameter 1.
/// - `part2`: part 2 of the error message, taking the engine as parameter 2.
/// - `bug_type`: flag to check and set in grfconfig.
/// - `critical`: shall the "`OpenTTD` might crash"-message be shown when the player tries to
///   unpause?
#[expect(
    unsafe_code,
    reason = "field-sized accesses to the current config of the engine's file, and its name"
)]
pub(crate) fn show_newgrf_vehicle_error(
    vs: &VehicleServices,
    engine: EngineID,
    part1: StringID,
    part2: StringID,
    bug_type: GRFBug,
    critical: bool,
) {
    use StringParameterData::{Empty, Integer, String};

    let capabilities = vs.newgrf().capabilities;
    let e = crate::engine_capabilities::get(capabilities, engine);
    let grfconfig = crate::newgrf_config::get_grf_config(
        crate::engine_capabilities::get_grfid(capabilities, e),
        u32::MAX,
    );

    // Missing GRF. Nothing useful can be done in this situation.
    if grfconfig.is_null() {
        return;
    }

    // `GetName(*grfconfig)`: a view of the config's name.
    // SAFETY: The config stays live and its name unchanged: nothing below changes the list of
    // configs, and each view ends with the call that reads it.
    let name = move || unsafe { (*grfconfig).get_name().bytes() };
    let params2 = [Empty, Integer(engine.base().into())];

    // SAFETY: A field-sized load of the live config.
    let bugs = unsafe { (*grfconfig).grf_bugs };
    if !bugs.test(bug_type) {
        // SAFETY: A field-sized store to the live config.
        unsafe { (*grfconfig).grf_bugs = bugs.set(bug_type) };
        crate::error::show_error_message(
            &get_encoded_string(part1, &[String(name())]),
            &get_encoded_string(part2, &params2),
            crate::error::WarningLevel::WL_CRITICAL,
            0,
            0,
            &crate::strings_type::EncodedString::default(),
            crate::company_type::CompanyID::Invalid,
        );
        if !crate::command_post::networking() {
            let mode = if critical {
                PauseMode::Error
            } else {
                PauseMode::Normal
            };
            command_do_discard(
                shared(),
                DoCommandFlags::from_element(DoCommandFlag::Execute),
                |out, flags| CmdPause { mode, pause: true }.proc(out, flags),
            );
        }
    }

    // debug output
    debug!(
        grf,
        0,
        "{}",
        Bytes(&str_make_valid(&get_string(part1, [String(name())])))
    );

    debug!(
        grf,
        0,
        "{}",
        Bytes(&str_make_valid(&get_string(part2, params2)))
    );
}

/// `VehicleLengthChanged`: logs a bug in GRF and shows a warning message if this is for the
/// first time this happened. `u` is the first vehicle of the chain.
#[expect(
    unsafe_code,
    reason = "a field-sized load of the current config of the engine's file"
)]
pub(crate) fn vehicle_length_changed(vs: &VehicleServices, u: VehicleRef) {
    /* show a warning once for each engine in whole game and once for each GRF after each game load */
    let grf_prop = u.get_engine(vs.newgrf().capabilities).grf_prop();
    let grfid = grf_prop.grfid();
    let grfconfig = crate::newgrf_config::get_grf_config(grfid, u32::MAX);
    if crate::gamelog::grf_bug_reverse(grfid, grf_prop.local_id())
        // SAFETY: As in the original, the engine's file has a live config in the current list.
        || !unsafe { (*grfconfig).grf_bugs }.test(GRFBug::VehLength)
    {
        show_newgrf_vehicle_error(
            vs,
            u.engine_type(),
            STR_NEWGRF_BROKEN,
            STR_NEWGRF_BROKEN_VEHICLE_LENGTH,
            GRFBug::VehLength,
            true,
        );
    }
}

/// `GetNewVehiclePos`: get position information of a vehicle when moving one pixel in the
/// direction it is facing.
#[inline]
#[must_use]
pub(crate) fn get_new_vehicle_pos(v: VehicleRef, map: Map) -> GetNewVehiclePosResult {
    const DELTA_COORD: [i8; 16] = [
        -1, -1, -1, 0, 1, 1, 1, 0, /* x */
        -1, 0, 1, 1, 1, 0, -1, -1, /* y */
    ];

    let direction = usize::from(v.direction().to_underlying());
    let x = v.x_pos().wrapping_add(i32::from(DELTA_COORD[direction]));
    let y = v
        .y_pos()
        .wrapping_add(i32::from(DELTA_COORD[direction + 8]));

    GetNewVehiclePosResult {
        x,
        y,
        old_tile: v.tile(),
        new_tile: map.tile_virt_xy(x.cast_unsigned(), y.cast_unsigned()),
    }
}

static NEW_DIRECTION_TABLE: [Direction; 9] = [
    Direction::DIR_N,
    Direction::DIR_NW,
    Direction::DIR_W,
    Direction::DIR_NE,
    Direction::DIR_SE,
    Direction::DIR_SW,
    Direction::DIR_E,
    Direction::DIR_SE,
    Direction::DIR_S,
];

/// `GetDirectionTowards`: the direction a vehicle at its position turns to on its way to
/// `(x, y)`, at most 45 degrees from the direction it faces. `DirDifference` and
/// `ChangeDir` keep their native assertions.
pub(crate) fn get_direction_towards(v: VehicleRef, x: i32, y: i32) -> Direction {
    let mut i = 0;

    if y >= v.y_pos() {
        if y != v.y_pos() {
            i += 3;
        }
        i += 3;
    }

    if x >= v.x_pos() {
        if x != v.x_pos() {
            i += 1;
        }
        i += 1;
    }

    let dir = v.direction();

    let dirdiff = dir_difference(NEW_DIRECTION_TABLE[i], dir);
    if dirdiff == DirDiff::DIRDIFF_SAME {
        return dir;
    }
    change_dir(
        dir,
        if dirdiff > DirDiff::DIRDIFF_REVERSE {
            DirDiff::DIRDIFF_45LEFT
        } else {
            DirDiff::DIRDIFF_45RIGHT
        },
    )
}

/// `Vehicle::IsWaitingForUnbunching`: check whether a vehicle inside a depot is waiting
/// for unbunching. True if the vehicle must continue waiting, or false if it may try to
/// leave the depot. `is_in_depot` is the vehicle type's `IsInDepot()`.
pub(crate) fn is_waiting_for_unbunching(v: VehicleRef, is_in_depot: impl FnOnce() -> bool) -> bool {
    native_assert!(is_in_depot());
    crate::orders::is_waiting_for_unbunching(v)
}

/// `GroundVehicle<T>` members, one C++ template instance per vehicle type.
#[repr(C)]
pub struct GroundServices {
    pub physics: &'static crate::ground_vehicle::Services,
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDGroundServices" ["probe"] => GroundServices {
        physics,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tile_type::TileIndex;

    /// A fresh record the test leaks.
    fn record(kind: VehicleType) -> VehicleRef {
        VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
            std::ptr::null_mut(),
            kind,
        ))
    }

    /// `GetDirectionTowards` over each cell of `_new_direction_table` (`vehicle.cpp`): the
    /// target above, level with and below the vehicle on each axis. A vehicle facing the
    /// cell's direction keeps it; one facing a direction up to and including a reversal
    /// to the cell's right turns 45 degrees right; beyond that it turns 45 degrees left.
    #[test]
    fn get_direction_towards_turns_by_the_new_direction_table() {
        // The cells in table order, with the target's offset from (100, 100).
        let cells: [(i32, i32, Direction); 9] = [
            (-5, -5, Direction::DIR_N),
            (0, -5, Direction::DIR_NW),
            (5, -5, Direction::DIR_W),
            (-5, 0, Direction::DIR_NE),
            (0, 0, Direction::DIR_SE),
            (5, 0, Direction::DIR_SW),
            (-5, 5, Direction::DIR_E),
            (0, 5, Direction::DIR_SE),
            (5, 5, Direction::DIR_S),
        ];
        let v = record(VehicleType::VEH_AIRCRAFT);
        v.set_xy(100, 100);
        for (dx, dy, want) in cells {
            for facing in 0..8_u8 {
                v.set_direction(Direction::from_underlying(facing));
                // DirDifference(want, facing) = (want - facing) mod 8.
                let diff = want.to_underlying().wrapping_sub(facing) & 7;
                let expected = match diff {
                    0 => want,
                    1..=4 => Direction::from_underlying((facing + 1) & 7),
                    _ => Direction::from_underlying((facing + 7) & 7),
                };
                assert_eq!(
                    get_direction_towards(v, 100 + dx, 100 + dy),
                    expected,
                    "target ({dx}, {dy}) facing {facing}"
                );
            }
        }
    }

    /// `GetNewVehiclePos` moves one pixel by `_delta_coord` and hashes the new position
    /// with `TileVirtXY`; `old_tile` is the vehicle's tile, read as stored.
    #[test]
    fn get_new_vehicle_pos_moves_one_pixel_by_the_delta_table() {
        let map = Map::from_log_x(8);
        let v = record(VehicleType::VEH_ROAD);
        let cases = [
            (Direction::DIR_N, 0x2f, 0x4f, 0x0402),
            (Direction::DIR_NE, 0x2f, 0x50, 0x0502),
            (Direction::DIR_E, 0x2f, 0x51, 0x0502),
            (Direction::DIR_SE, 0x30, 0x51, 0x0503),
            (Direction::DIR_S, 0x31, 0x51, 0x0503),
            (Direction::DIR_SW, 0x31, 0x50, 0x0503),
            (Direction::DIR_W, 0x31, 0x4f, 0x0403),
            (Direction::DIR_NW, 0x30, 0x4f, 0x0403),
        ];
        for (direction, x, y, tile) in cases {
            v.set_x_pos(0x30);
            v.set_y_pos(0x50);
            v.set_tile(TileIndex::from_base(0x0777));
            v.set_direction(direction);
            assert_eq!(
                get_new_vehicle_pos(v, map),
                GetNewVehiclePosResult {
                    x,
                    y,
                    old_tile: TileIndex::from_base(0x0777),
                    new_tile: TileIndex::from_base(tile),
                },
                "{direction:?}"
            );
        }
        // A negative x reaches `TileVirtXY` as the unsigned 0xFFFFFFFF.
        v.set_x_pos(0);
        v.set_direction(Direction::DIR_NE);
        let gp = get_new_vehicle_pos(v, map);
        assert_eq!((gp.x, gp.new_tile), (-1, TileIndex::from_base(0x1000_04ff)));
    }

    /// `GetAdvanceDistance`: an odd (axial) direction needs 192 progress, an even (corner)
    /// one 256.
    #[test]
    fn get_advance_distance_follows_the_direction_parity() {
        let v = record(VehicleType::VEH_ROAD);
        for (direction, distance) in [
            (Direction::DIR_NE, 192),
            (Direction::DIR_SW, 192),
            (Direction::DIR_N, 256),
            (Direction::DIR_E, 256),
        ] {
            v.set_direction(direction);
            assert_eq!(v.get_advance_distance(), distance, "{direction:?}");
        }
    }
}
