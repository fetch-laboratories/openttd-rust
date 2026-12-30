/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The vehicle scheduler of `vehicle.cpp`: `RunVehicleCalendarDayProc`,
//! `RunEconomyVehicleDayProc` and `CallVehicleTicks` up to its autoreplace loop, which is
//! [`fleet::pending::drain`], with the dispatch of the virtuals `Tick`, `OnNewCalendarDay` and
//! `OnNewEconomyDay`. The session's two entries take the record [`Tables`], whose
//! [`SchedulerServices`] holds the vehicle pool's descriptor and the controllers' tables.
//!
//! The pool and the vehicle records are read in place: the pool through its descriptor, each
//! member through the `VehicleRef` accessor named after it. No reference into a shell, a record
//! or the pool survives a service that can mutate or reenter: a `VehicleRef` is a pointer, each
//! member is loaded or stored at its use, and a walk rereads the pool's extent and slots at each
//! step. The tables are immutable for the process, and no service an entry calls resets the
//! pool, loads a game or yields the game-state mutex.

use super::{VehicleRef, VehicleServices};
use crate::base_station_base::Station;
use crate::bitmath_func::{gb, gb_u8, has_bit};
use crate::framerate_type::{PerformanceAccumulator, PerformanceElement, PerformanceMeasurer};
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID};
use crate::newgrf_sound::VehicleSoundEvent as SoundEvent;
use crate::newgrf_sound::play_vehicle_sound;
use crate::openttd::GameMode;
use crate::pool::{PoolDescriptor, PoolId};
use crate::services_assert::native_assert;
use crate::timer_game_tick::DAY_TICKS;
use crate::vehicle_base::{Pool, VehState, VehStates, VehicleRecord};
use crate::vehicle_type::{VehicleID, VehicleType};
use crate::{
    aircraft, cargo_storage, disaster, effect, fleet, ground_vehicle, newgrf_vehicle, road,
    road_cmd, services, session, ship_control, station_service, timer_game_common, train,
    vehicle_base,
};
use std::mem::MaybeUninit;

crate::abi::service_table! {
    fn abi_service_table;
    "OpenTTDVehicleSchedulerServices" ["scheduler"] => pub struct SchedulerServices {
        /// The aircraft controller's table, immutable for the process.
        pub aircraft: *const aircraft::Leaves,
        /// The disaster vehicle table, immutable for the process.
        pub disaster: *const disaster::Services,
        /// `new (VehicleID(index)) T()` for the class of the vehicle type: the new vehicle's
        /// record. The caller has raised the pool's two errors, after which it cannot fail.
        pub new_vehicle_at: extern "C" fn(VehicleType, VehicleID) -> *mut VehicleRecord,
        /// `&_vehicle_pool.descriptor`: the vehicle pool's descriptor, Rust's own record.
        pub pool: *const *const PoolDescriptor,
        /// The road vehicle controller's table, immutable for the process.
        pub road: *const road::Leaves,
        /// The shared table, immutable for the process.
        pub shared: *const services::Services,
        /// The train controller's table, immutable for the process.
        pub train: *const train::Leaves,
        /// The base vehicle table, immutable for the process.
        pub vehicle: *const VehicleServices,
    }
}
#[repr(C)]
pub struct Tables {
    pub group: *const fleet::GroupServices,
    pub loading: *const station_service::Loading,
    pub refit_cost: *mut services::CommandCost,
    pub refit_temporary: *mut services::CommandCost,
    /// The session frame's road command slot for the vehicle tick; null on the calendar-day
    /// entry.
    pub road_slot: *mut road_cmd::CommandSlot,
    pub scheduler: *const SchedulerServices,
    pub station: *const station_service::World,
    pub transaction: *const fleet::transactions::Services,
    pub visits: *const super::visits::Services,
}

#[allow(unsafe_code)]
impl SchedulerServices {
    /// The vehicle pool, read in place.
    pub(crate) fn pool(&self) -> Pool {
        // SAFETY: The table's descriptor address and the descriptor live for the process.
        unsafe { Pool::from_descriptor(*self.pool) }
    }
    pub(crate) fn aircraft(&self) -> &aircraft::Leaves {
        // SAFETY: Each table link is a process-lifetime table.
        unsafe { &*self.aircraft }
    }
    pub(crate) fn disaster(&self) -> &disaster::Services {
        // SAFETY: As `aircraft`.
        unsafe { &*self.disaster }
    }
    pub(crate) fn road(&self) -> &road::Leaves {
        // SAFETY: As `aircraft`.
        unsafe { &*self.road }
    }
    pub(crate) fn shared(&self) -> &services::Services {
        // SAFETY: As `aircraft`.
        unsafe { &*self.shared }
    }
    pub(crate) fn train(&self) -> &train::Leaves {
        // SAFETY: As `aircraft`.
        unsafe { &*self.train }
    }
    pub(crate) fn vehicle(&self) -> &VehicleServices {
        // SAFETY: As `aircraft`.
        unsafe { &*self.vehicle }
    }
}

/// `v->Tick()`: the virtual's dispatch; true when the vehicle survives. Other types keep the
/// base class's `return true;`.
fn tick(tables: &Tables, s: &SchedulerServices, v: VehicleRef) -> bool {
    match v.r#type() {
        VehicleType::VEH_TRAIN => train::tick(
            train::Handle::from_record(v.0.as_ptr()),
            s.train(),
            s.shared(),
        ),
        VehicleType::VEH_ROAD => road::tick(v, s.road(), tables.road_slot),
        VehicleType::VEH_SHIP => ship_control::scheduler_tick(v, s.vehicle(), s.shared()),
        VehicleType::VEH_AIRCRAFT => aircraft::tick(s.aircraft(), aircraft::Vehicle::of(v)),
        VehicleType::VEH_EFFECT => effect::tick(v, s.vehicle(), s.shared()),
        VehicleType::VEH_DISASTER => disaster::scheduler_tick(s.disaster(), v),
        _ => true,
    }
}
/// `v->OnNewCalendarDay()`: the virtual's dispatch. Effect and disaster vehicles keep the base
/// class's empty body.
fn on_new_calendar_day(s: &SchedulerServices, v: VehicleRef) {
    match v.r#type() {
        VehicleType::VEH_TRAIN => train::on_new_calendar_day(
            train::Handle::from_record(v.0.as_ptr()),
            s.train(),
            s.shared(),
        ),
        VehicleType::VEH_ROAD => road::on_new_calendar_day(v, s.road()),
        // `Ship::OnNewCalendarDay`: calendar day handler.
        VehicleType::VEH_SHIP => super::maintenance::age_vehicle(v, s.vehicle()),
        VehicleType::VEH_AIRCRAFT => {
            aircraft::on_new_calendar_day(s.aircraft(), aircraft::Vehicle::of(v));
        }
        _ => {}
    }
}
/// `v->OnNewEconomyDay()`: the virtual's dispatch. Effect and disaster vehicles keep the base
/// class's empty body.
fn on_new_economy_day(s: &SchedulerServices, v: VehicleRef) {
    match v.r#type() {
        VehicleType::VEH_TRAIN => train::on_new_economy_day(
            train::Handle::from_record(v.0.as_ptr()),
            s.train(),
            s.shared(),
        ),
        VehicleType::VEH_ROAD => road::on_new_economy_day(v, s.road()),
        VehicleType::VEH_SHIP => ship_control::on_new_economy_day(v, s.vehicle(), s.shared()),
        VehicleType::VEH_AIRCRAFT => {
            aircraft::on_new_economy_day(s.aircraft(), aircraft::Vehicle::of(v));
        }
        _ => {}
    }
}

/// `RunVehicleCalendarDayProc`: age all vehicles, spreading out the action using the current
/// `TimerGameCalendar::date_fract`.
#[allow(unsafe_code)]
fn run_vehicle_calendar_day_proc(s: &SchedulerServices) {
    if session::game_mode() != GameMode::GM_NORMAL {
        return;
    }

    let pool = s.pool();
    // Run the calendar day proc for every DAY_TICKS vehicle starting at
    // TimerGameCalendar::date_fract.
    let mut i = usize::from(timer_game_common::calendar_date_fract());
    // SAFETY, for the pool reads: the live descriptor, read afresh at each step.
    while i < unsafe { pool.pool_size() } {
        let id = vehicle_base::pool_id(i);
        if let Some(v) = unsafe { vehicle_base::get(&pool, id) } {
            on_new_calendar_day(s, v);
        }
        i += DAY_TICKS as usize;
    }
}

/// `RunEconomyVehicleDayProc`: increases the day counter for all vehicles and calls 1-day and
/// 32-day handlers. Each tick, it processes vehicles with
/// "`index % DAY_TICKS == TimerGameEconomy::date_fract`", so each day, all vehicles are
/// processes in `DAY_TICKS` steps.
#[allow(unsafe_code)]
#[allow(
    clippy::verbose_bit_mask,
    reason = "RunEconomyVehicleDayProc's (v->day_counter & 0x1F) == 0"
)]
fn run_economy_vehicle_day_proc(s: &SchedulerServices) {
    if session::game_mode() != GameMode::GM_NORMAL {
        return;
    }

    let pool = s.pool();
    let vs = s.vehicle();
    // Run the economy day proc for every DAY_TICKS vehicle starting at
    // TimerGameEconomy::date_fract.
    let mut i = usize::from(timer_game_common::economy_date_fract());
    // SAFETY, for the pool reads: the live descriptor, read afresh at each step.
    while i < unsafe { pool.pool_size() } {
        let id = vehicle_base::pool_id(i);
        if let Some(v) = unsafe { vehicle_base::get(&pool, id) } {
            // Call the 32-day callback if needed
            if (v.day_counter() & 0x1F) == 0 && v.has_engine_type() {
                let callback = newgrf_vehicle::get_vehicle_callback(
                    vs.newgrf(),
                    CallbackID::CBID_VEHICLE_32DAY_CALLBACK,
                    0,
                    0,
                    v.engine_type(),
                    Some(v),
                    crate::newgrf_spritegroup::RegisterSpan::EMPTY,
                );
                if callback != CALLBACK_FAILED {
                    if has_bit(callback, 0) {
                        newgrf_vehicle::trigger_vehicle_randomisation(
                            vs.newgrf(),
                            v,
                            crate::vehicle_type::VehicleRandomTrigger::Callback32,
                        ); // Trigger vehicle trigger 10
                    }

                    // After a vehicle trigger, the graphics and properties of the vehicle could
                    // change.
                    // Note: MarkDirty also invalidates the palette, which is the meaning of bit 1.
                    // So, nothing special there.
                    if callback != 0 {
                        vehicle_base::mark_dirty(v.first(), s);
                    }

                    if callback & !3 != 0 {
                        let engine = v.get_engine(vs);
                        vs.unknown_callback_result(
                            engine,
                            CallbackID::CBID_VEHICLE_32DAY_CALLBACK,
                            callback,
                        );
                    }
                }
            }

            // This is called once per day for each vehicle, but not in the first tick of the day
            on_new_economy_day(s, v);
        }
        i += DAY_TICKS as usize;
    }
}

/// `for (Station *st : Station::Iterate()) LoadUnloadStation(st);`. No world/owner borrow
/// spans any station loading service.
#[allow(unsafe_code)]
fn load_stations(tables: &Tables) {
    // SAFETY: The caller's live scheduler table.
    let shared = unsafe { &*tables.scheduler }.shared();
    // The station pass.
    for st in Station::iterate(shared) {
        // SAFETY: The live station and the caller's live tables.
        unsafe {
            station_service::load_station(
                st,
                tables.station,
                tables.loading,
                tables.visits,
                tables.refit_cost,
                tables.refit_temporary,
            );
        };
    }
}

/// The cargo ageing of a transport vehicle that survived its `Tick`.
#[allow(unsafe_code)]
fn age_cargo(v: VehicleRef) {
    if v.cached_cargo_age_period() != 0 {
        let counter = v.cargo_age_counter().min(v.cached_cargo_age_period());
        v.set_cargo_age_counter(counter);
        let counter = counter.wrapping_sub(1);
        v.set_cargo_age_counter(counter);
        if counter == 0 {
            let cargo = v.cargo();
            // SAFETY: The surviving vehicle's live list.
            unsafe { cargo_storage::VehicleCargoList::age_cargo(cargo) };
            v.set_cargo_age_counter(v.cached_cargo_age_period());
        }
    }
}

/// The loop body of [`call_vehicle_ticks`] after `v->Tick()` returned true: its
/// `switch (v->type)`.
fn after_tick(vs: &VehicleServices, v: VehicleRef) {
    let kind = v.r#type();
    match kind {
        VehicleType::VEH_TRAIN
        | VehicleType::VEH_ROAD
        | VehicleType::VEH_AIRCRAFT
        | VehicleType::VEH_SHIP => {}
        _ => return,
    }
    let front = v.first();

    age_cargo(v);

    // Do not play any sound when crashed
    if front.vehstatus().test(VehState::Crashed) {
        return;
    }

    // Do not play any sound when in depot or tunnel
    if v.vehstatus().test(VehState::Hidden) {
        return;
    }

    // Do not play any sound when stopped
    if front.vehstatus().test(VehState::Stopped)
        && (front.r#type() != VehicleType::VEH_TRAIN || front.cur_speed() == 0)
    {
        return;
    }

    // Update motion counter for animation purposes.
    v.set_motion_counter(
        v.motion_counter()
            .wrapping_add(u32::from(front.cur_speed())),
    );

    // Check vehicle type specifics
    // The switch's read of `v->type` serves the `From` casts' type assertions and
    // `IsFrontEngine`'s ground test: nothing between them writes, calls or draws.
    let kind = v.r#type();
    match kind {
        VehicleType::VEH_TRAIN => {
            // `Train::From(v)`.
            train::Handle::assert_from(|| kind);
            if !ground_vehicle::is_engine(v.subtype()) {
                return;
            }
        }
        VehicleType::VEH_ROAD => {
            // `RoadVehicle::From(v)`.
            native_assert!(kind == VehicleType::VEH_ROAD);
            if !vehicle_base::is_front_engine(vehicle_base::is_ground_vehicle(kind), v.subtype()) {
                return;
            }
        }
        VehicleType::VEH_AIRCRAFT => {
            // `Aircraft::From(v)`.
            native_assert!(kind == VehicleType::VEH_AIRCRAFT);
            if !aircraft::is_normal_aircraft(v.subtype()) {
                return;
            }
        }
        _ => {}
    }

    // Play a running sound if the motion counter passes 256 (Do we not skip sounds?)
    if gb(v.motion_counter(), 0, 8) < u32::from(front.cur_speed()) {
        play_vehicle_sound(vs, v, SoundEvent::VSE_RUNNING, false);
    }

    // Play an alternating running sound every 16 ticks
    if gb_u8(v.tick_counter(), 0, 4) == 0 {
        // Play running sound when speed > 0 and not braking
        let running = (front.cur_speed() > 0)
            && !front.vehstatus().any(
                VehStates::from_element(VehState::Stopped)
                    .with(VehStates::from_element(VehState::TrainSlowing)),
            );
        let event = if running {
            SoundEvent::VSE_RUNNING_16
        } else {
            SoundEvent::VSE_STOPPED_16
        };
        play_vehicle_sound(vs, v, event, false);
    }
}

/// `CallVehicleTicks` up to its autoreplace loop, which `fleet::pending::drain` ports.
#[allow(unsafe_code)]
fn call_vehicle_ticks(tables: &Tables) {
    // SAFETY: The caller's live scheduler table.
    let s = unsafe { &*tables.scheduler };
    // SAFETY: Serial game thread; no pending entry is borrowed.
    unsafe { fleet::pending::clear() };

    run_economy_vehicle_day_proc(s);

    {
        let mut storage = MaybeUninit::uninit();
        // SAFETY: `CallVehicleTicks` runs in the game loop, serialized by the game-state
        // mutex; the guard drops at the end of this block, as do the resets below.
        let _framerate =
            unsafe { PerformanceMeasurer::new(&mut storage, PerformanceElement::PFE_GL_ECONOMY) };
        load_stations(tables);
    }
    // SAFETY: As the measurer's.
    unsafe {
        PerformanceAccumulator::reset(PerformanceElement::PFE_GL_TRAINS);
        PerformanceAccumulator::reset(PerformanceElement::PFE_GL_ROADVEHS);
        PerformanceAccumulator::reset(PerformanceElement::PFE_GL_SHIPS);
        PerformanceAccumulator::reset(PerformanceElement::PFE_GL_AIRCRAFT);
    }

    let vs = s.vehicle();
    let pool = s.pool();
    // `Vehicle::Iterate()`: each step rereads the pool's extent and slot, so a vehicle that
    // `Tick` allocates ahead of the walk, past the old extent included, is visited this tick.
    let mut index = 0;
    // SAFETY, for the pool reads: the live descriptor, read afresh at each step.
    // One slot load per step serves the iterator's validity test and its `*it`: nothing
    // between them writes, calls or draws.
    while let Some((id, shell, v)) = unsafe { vehicle_base::next_vehicle(&pool, index) } {
        index = id.index() + 1;
        // `v->index`, which the pool stores each vehicle at, so the walk's `id`; only the two
        // assertions read it. `v` is the slot's record and `shell` its native shell, the
        // iterator's `Vehicle::Get(index)`.
        let vehicle_index = id;

        // Vehicle could be deleted in this tick
        if !tick(tables, s, v) {
            // `Vehicle::Get` also asserts `vehicle_index < first_unused`, where
            // `TypedPool::shell` returns null instead. That assertion holds: the walk yielded
            // the index below `first_unused`, `FreeItem` never lowers it, and `CleanPool` does
            // not run during this entry.
            native_assert!(unsafe { pool.shell(vehicle_index) }.is_null());
            continue;
        }

        // `Tick` can delete or allocate vehicles, so the slot is read again.
        native_assert!(unsafe { pool.shell(vehicle_index) } == shell);

        after_tick(vs, v);
    }

    // SAFETY: No pool or record borrow survives into the fleet commands.
    unsafe {
        fleet::pending::drain(&*tables.transaction, &*tables.group);
    };
}

/// The session's calendar-day entry: `RunVehicleCalendarDayProc`.
/// # Safety
/// `tables` and the tables it links are live for this call.
#[expect(unsafe_code, reason = "reads the caller's live tables")]
pub(crate) unsafe fn calendar_day(tables: *const Tables) {
    // SAFETY: The caller's live tables.
    let s = unsafe { &*(*tables).scheduler };
    run_vehicle_calendar_day_proc(s);
}
/// The session's tick entry: `CallVehicleTicks`.
/// # Safety
/// As [`calendar_day`].
#[expect(unsafe_code, reason = "reads the caller's live tables")]
pub(crate) unsafe fn ticks(tables: *const Tables) {
    // SAFETY: The caller's live tables.
    let tables = unsafe { &*tables };
    call_vehicle_ticks(tables);
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleSchedulerTables" ["scheduler"] => Tables {
        group,
        loading,
        refit_cost,
        refit_temporary,
        road_slot,
        scheduler,
        station,
        transaction,
        visits,
    };
}

#[cfg(test)]
mod tests;
