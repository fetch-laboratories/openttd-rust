/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */
//! `aircraft.h` and `aircraft_cmd.cpp`: aircraft and airport movement, over the
//! Rust-owned aircraft state and airport block mask.
//!
//! Every entry runs synchronously over live handles. Raw field accesses end before each
//! `noexcept` callback, and no Rust borrow of an owner survives a callback, including
//! reentry and `PreDestructor` deletion. Station and `AirportFTAClass` records stay in
//! C++ and are read through one typed leaf per field.
#![allow(unsafe_code)]

use crate::airport::{
    AirportBlock, AirportBlocks, AirportFTAClassFlag, AirportFTAClassFlags, AirportMovementStates,
    AirportMovingData, AirportMovingDataFlag, AirportTypes, MAX_TERMINALS,
};
use crate::base_station_base;
use crate::bitmath_func::{clr_bit8, gb, has_bit, set_bit8};
use crate::company_type::Owner;
use crate::direction_func::{
    change_diag_dir, change_dir, diag_dir_difference, dir_difference, dir_to_diag_dir,
};
use crate::direction_type::{DiagDirection, DirDiff, Direction};
use crate::effectvehicle_func::EffectVehicleType;
use crate::engine_type::AircraftSubTypeBits;
use crate::framerate_type::{PerformanceAccumulator, PerformanceElement};
use crate::map_func::Map;
use crate::newgrf_properties::PropertyID;
use crate::newgrf_sound::VehicleSoundEvent;
use crate::news_func::{
    add_tile_news_item, add_vehicle_advice_news_item, add_vehicle_news_item, delete_vehicle_news,
};
use crate::news_type::{AdviceType, NewsType};
use crate::order_type::{
    OrderDepotActionFlag, OrderDepotActionFlags, OrderDepotTypeFlag, OrderDepotTypeFlags,
    OrderNonStopFlag, OrderNonStopFlags, OrderType,
};
use crate::script_event_types::{CrashReason, ScriptEvent};
use crate::services::Services;
use crate::sound_type::{ORIGINAL_SAMPLE_COUNT, SoundFx, SoundID};
use crate::station::Station;
use crate::station_type::StationHadVehicleOfType;
use crate::station_type::{AirportAnimationTrigger, StationID};
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{
    STR_NEWS_AIRCRAFT_CRASH, STR_NEWS_AIRCRAFT_DEST_TOO_FAR, STR_NEWS_FIRST_AIRCRAFT_ARRIVAL,
    STR_NEWS_PLANE_CRASH_OUT_OF_FUEL,
};
use crate::tile_type::{TILE_HEIGHT, TILE_SIZE, TileIndex};
use crate::vehicle::maintenance;
use crate::vehicle::{VehicleRef, VehicleServices};
use crate::vehicle_base::VehState;
use crate::vehicle_base::VehicleRecord;
use crate::vehicle_type::{DepotCommandFlag, DepotCommandFlags, VehicleID, VehicleType};
use crate::window_func::{invalidate_window_data, set_window_classes_dirty, set_window_dirty};
use crate::window_type::{WindowClass, WindowNumber};
use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::ptr::NonNull;

#[cfg(test)]
mod tests;

/// Base values for flight levels above ground level for 'normal' flight and holding patterns.
/// Due to speed and direction, the actual flight level may be higher.
/// `AIRCRAFT_MIN_FLYING_ALTITUDE`: Minimum flying altitude above tile.
pub(crate) const AIRCRAFT_MIN_FLYING_ALTITUDE: i32 = 120;
/// `AIRCRAFT_MAX_FLYING_ALTITUDE`: Maximum flying altitude above tile.
pub(crate) const AIRCRAFT_MAX_FLYING_ALTITUDE: i32 = 360;
/// `PLANE_HOLD_MAX_FLYING_ALTITUDE`: holding flying altitude above tile of planes.
pub(crate) const PLANE_HOLD_MAX_FLYING_ALTITUDE: i32 = 150;
/// `HELICOPTER_HOLD_MAX_FLYING_ALTITUDE`: holding flying altitude above tile of helicopters.
pub(crate) const HELICOPTER_HOLD_MAX_FLYING_ALTITUDE: i32 = 184;

/// Native `AircraftSubType`: an aircraft can be one of those types.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AircraftSubType(pub u8);
crate::enum_type::impl_underlying!(AircraftSubType, u8);
impl AircraftSubType {
    /// an helicopter
    pub const AIR_HELICOPTER: Self = Self(0);
    /// an airplane
    pub const AIR_AIRCRAFT: Self = Self(2);
    /// shadow of the aircraft
    pub const AIR_SHADOW: Self = Self(4);
}
/// `AIR_SHADOW`.
pub(crate) const AIR_SHADOW: u8 = AircraftSubType::AIR_SHADOW.0;

/// Native `AirVehicleFlags`: flags for air vehicles; shared with disaster vehicles.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AirVehicleFlags(pub u8);
crate::enum_type::impl_underlying!(AirVehicleFlags, u8);
impl AirVehicleFlags {
    /// Next destination is too far away.
    pub const VAF_DEST_TOO_FAR: Self = Self(0);

    /* The next two flags are to prevent stair climbing of the aircraft. The idea is that the aircraft
     * will ascend or descend multiple flight levels at a time instead of following the contours of the
     * landscape at a fixed altitude. This only has effect when there are more than 15 height levels. */
    /// The vehicle is currently lowering its altitude because it hit the upper bound.
    pub const VAF_IN_MAX_HEIGHT_CORRECTION: Self = Self(1);
    /// The vehicle is currently raising its altitude because it hit the lower bound.
    pub const VAF_IN_MIN_HEIGHT_CORRECTION: Self = Self(2);

    /// The helicopter is descending directly at its destination (helipad or in front of hangar)
    pub const VAF_HELI_DIRECT_DESCENT: Self = Self(3);
}

/// `ROTOR_Z_OFFSET`: Z Offset between helicopter- and rotorsprite.
pub(crate) const ROTOR_Z_OFFSET: i32 = 5;

/// Native `HelicopterRotorStates`: Helicopter rotor animation states
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct HelicopterRotorStates(u8);
impl HelicopterRotorStates {
    const HRS_ROTOR_STOPPED: Self = Self(0);
    const HRS_ROTOR_MOVING_1: Self = Self(1);
    const HRS_ROTOR_MOVING_3: Self = Self(3);
}

/* Special velocities for aircraft */
/// `SPEED_LIMIT_TAXI`: Maximum speed of an aircraft while taxiing
const SPEED_LIMIT_TAXI: u16 = 50;
/// `SPEED_LIMIT_APPROACH`: Maximum speed of an aircraft on finals
const SPEED_LIMIT_APPROACH: u16 = 230;
/// `SPEED_LIMIT_BROKEN`: Maximum speed of an aircraft that is broken
const SPEED_LIMIT_BROKEN: u16 = 320;
/// `SPEED_LIMIT_HOLD`: Maximum speed of an aircraft that flies the holding pattern
const SPEED_LIMIT_HOLD: u16 = 425;
/// `SPEED_LIMIT_NONE`: No environmental speed limit. Speed limit is type dependent
const SPEED_LIMIT_NONE: u16 = u16::MAX;

/// Native `MovementTerminalMapping`: combination of aircraft state for going to a certain
/// terminal and the airport flag for that terminal block.
struct MovementTerminalMapping {
    /// Aircraft movement state when going to this terminal.
    state: AirportMovementStates,
    /// Bitmask in the airport flags that need to be free for this terminal.
    blocks: AirportBlock,
}

/// `_airport_terminal_mapping`: A list of all valid terminals and their associated blocks.
const AIRPORT_TERMINAL_MAPPING: [MovementTerminalMapping; 11] = [
    MovementTerminalMapping {
        state: AirportMovementStates::TERM1,
        blocks: AirportBlock::TERM1,
    },
    MovementTerminalMapping {
        state: AirportMovementStates::TERM2,
        blocks: AirportBlock::TERM2,
    },
    MovementTerminalMapping {
        state: AirportMovementStates::TERM3,
        blocks: AirportBlock::TERM3,
    },
    MovementTerminalMapping {
        state: AirportMovementStates::TERM4,
        blocks: AirportBlock::TERM4,
    },
    MovementTerminalMapping {
        state: AirportMovementStates::TERM5,
        blocks: AirportBlock::TERM5,
    },
    MovementTerminalMapping {
        state: AirportMovementStates::TERM6,
        blocks: AirportBlock::TERM6,
    },
    MovementTerminalMapping {
        state: AirportMovementStates::TERM7,
        blocks: AirportBlock::TERM7,
    },
    MovementTerminalMapping {
        state: AirportMovementStates::TERM8,
        blocks: AirportBlock::TERM8,
    },
    MovementTerminalMapping {
        state: AirportMovementStates::HELIPAD1,
        blocks: AirportBlock::HELIPAD1,
    },
    MovementTerminalMapping {
        state: AirportMovementStates::HELIPAD2,
        blocks: AirportBlock::HELIPAD2,
    },
    MovementTerminalMapping {
        state: AirportMovementStates::HELIPAD3,
        blocks: AirportBlock::HELIPAD3,
    },
];

/// The Rust-owned fields of `Aircraft`, at their original widths. `cache_padding` keeps the
/// layout of `AircraftCache` before the scalar fields.
#[repr(C)]
pub struct AircraftState {
    pub cached_max_range_sqr: u32,
    pub cached_max_range: u16,
    pub cache_padding: u16,
    pub crashed_counter: u16,
    pub targetairport: u16,
    pub pos: u8,
    pub previous_pos: u8,
    pub state: u8,
    pub last_direction: u8,
    pub number_consecutive_turns: u8,
    pub turn_counter: u8,
    pub flags: u8,
}

/// A live aircraft handle: its vehicle record, its aircraft state (null for a disaster
/// vehicle in the flight helpers) and, for a front aircraft, its `VehicleID`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Vehicle {
    pub handle: *mut VehicleRecord,
    pub state: *mut AircraftState,
    pub id: u32,
}

/// One accessor pair for each field of `AircraftState`.
macro_rules! aircraft_fields {
    ($($(#[$doc:meta])* $field:ident, $set:ident: $ty:ty => $wrap:expr, $raw:expr;)*) => {
        impl Vehicle {
            $(
                $(#[$doc])*
                pub(crate) fn $field(self) -> $ty {
                    let raw = crate::raw_field::read_field!(self.state, $field);
                    $wrap(raw)
                }
                pub(crate) fn $set(self, value: $ty) {
                    crate::raw_field::write_field!(self.state, $field, $raw(value));
                }
            )*
        }
    };
}
aircraft_fields! {
    /// `pos`: next desired position of the aircraft.
    pos, set_pos: u8 => std::convert::identity, std::convert::identity;
    /// `previous_pos`: previous desired position of the aircraft.
    previous_pos, set_previous_pos: u8 => std::convert::identity, std::convert::identity;
    /// `state`: state of the airport, see `AirportMovementStates`.
    state, set_state: u8 => std::convert::identity, std::convert::identity;
    /// `targetairport`: airport to go to next.
    targetairport, set_targetairport: StationID => StationID::from_base, |s: StationID| s.base();
    /// `last_direction`.
    last_direction, set_last_direction: Direction => Direction::from_underlying, |d: Direction| d.to_underlying();
    /// `number_consecutive_turns`: protection to prevent the aircraft of making a lot of
    /// turns in order to reach a specific point.
    number_consecutive_turns, set_number_consecutive_turns: u8 => std::convert::identity, std::convert::identity;
    /// `turn_counter`: ticks between each turn to prevent > 45 degree turns.
    turn_counter, set_turn_counter: u8 => std::convert::identity, std::convert::identity;
    /// `flags`: aircraft flags, see `AirVehicleFlags`.
    flags, set_flags: u8 => std::convert::identity, std::convert::identity;
    /// `crashed_counter`: timer for handling crash animations.
    crashed_counter, set_crashed_counter: u16 => std::convert::identity, std::convert::identity;
    /// `acache.cached_max_range`: cached maximum range.
    cached_max_range, set_cached_max_range: u16 => std::convert::identity, std::convert::identity;
    /// `acache.cached_max_range_sqr`: cached squared maximum range.
    cached_max_range_sqr, set_cached_max_range_sqr: u32 => std::convert::identity, std::convert::identity;
}
impl Vehicle {
    /// `RustAircraftVehicle(v)` over the live aircraft record `v` at pool index `id`: the
    /// record, its aircraft state and its `VehicleID`.
    pub(crate) fn of(v: VehicleRef, id: VehicleID) -> Self {
        Self {
            handle: v.0.as_ptr(),
            state: v.aircraft_state(),
            id: id.base(),
        }
    }
    /// `Aircraft::From(v)`: the handle of a vehicle that is an aircraft, at pool index `id`,
    /// with `Aircraft::From`'s type assertion.
    pub(crate) fn from_vehicle(v: VehicleRef, id: VehicleID) -> Self {
        crate::services_assert::assert_with(|| v.vehicle_type() == VehicleType::VEH_AIRCRAFT);
        Self::of(v, id)
    }
    fn base(self) -> VehicleRef {
        // SAFETY: Every entry receives a live, non-null vehicle record.
        VehicleRef(unsafe { NonNull::new_unchecked(self.handle) })
    }
    /// `v->index`.
    fn index(self) -> VehicleID {
        VehicleID::from_base(self.id)
    }
    /// The aircraft that starts an iteration before the pool's first.
    fn invalid() -> Self {
        Self {
            handle: std::ptr::null_mut(),
            state: std::ptr::null_mut(),
            id: VehicleID::INVALID.base(),
        }
    }
}

/// `v->Next()`, which the original dereferences without a test: the shadow of every
/// aircraft, and the rotor of a helicopter's shadow.
fn next_part(v: VehicleRef) -> VehicleRef {
    // SAFETY: The original unconditionally dereferences the live shadow and rotor.
    unsafe { v.next_unchecked() }
}
/// `v->vehstatus.Test(state)`.
fn vehstatus_test(v: VehicleRef, state: VehState) -> bool {
    v.vehstatus().test(state)
}
/// `v->vehstatus.Set(state)` or `Reset(state)`.
fn vehstatus_assign(v: VehicleRef, state: VehState, on: bool) {
    let status = v.vehstatus();
    v.set_vehstatus(if on {
        status.set(state)
    } else {
        status.reset(state)
    });
}
/// `Aircraft::state` of a rotor, which stores its `HelicopterRotorStates` there.
fn rotor_state(u: VehicleRef) -> HelicopterRotorStates {
    HelicopterRotorStates(crate::raw_field::read_field!(u.aircraft_state(), state))
}
fn set_rotor_state(u: VehicleRef, state: HelicopterRotorStates) {
    crate::raw_field::write_field!(u.aircraft_state(), state, state.0);
}

/// The C++ leaves of the aircraft controller: shared operations and the fields of the
/// station and `AirportFTAClass` records, which C++ stores.
#[repr(C)]
pub struct Leaves {
    /// `&st->airport.blocks`, the Rust allocation the station holds.
    pub airport_blocks: unsafe extern "C" fn(*const Station) -> *mut AirportBlocks,
    /// `AirportFTAClass::delta_z`.
    pub airport_delta_z: unsafe extern "C" fn(*const c_void) -> u8,
    /// `AirportFTAClass::nofelements`.
    pub airport_elements: unsafe extern "C" fn(*const c_void) -> u8,
    /// `AirportFTAClass::entry_points[dir]`.
    pub airport_entry: unsafe extern "C" fn(*const c_void, u8) -> u8,
    /// `AirportFTAClass::flags`.
    pub airport_flags: unsafe extern "C" fn(*const c_void) -> u8,
    /// `st->airport.h`.
    pub airport_height: unsafe extern "C" fn(*const Station) -> u8,
    /// `st->airport.tile`.
    pub airport_tile: unsafe extern "C" fn(*const Station) -> u32,
    /// `st->airport.type`.
    pub airport_type: unsafe extern "C" fn(*const Station) -> u8,
    /// `st->airport.w`.
    pub airport_width: unsafe extern "C" fn(*const Station) -> u8,
    /// `u->sprite_cache.sprite_seq.CopyWithoutPalette(v->sprite_cache.sprite_seq)`.
    pub copy_sprite: unsafe extern "C" fn(VehicleRef, VehicleRef),
    /// `AirportFTA::blocks`.
    pub fta_blocks: unsafe extern "C" fn(*const c_void) -> AirportBlocks,
    /// `AirportFTA::heading`.
    pub fta_heading: unsafe extern "C" fn(*const c_void) -> u8,
    /// `AirportFTA::next`, or null.
    pub fta_next: unsafe extern "C" fn(*const c_void) -> *const c_void,
    /// `AirportFTA::next_position`.
    pub fta_next_position: unsafe extern "C" fn(*const c_void) -> u8,
    /// `AirportFTA::position`.
    pub fta_position: unsafe extern "C" fn(*const c_void) -> u8,
    /// `Airport::GetHangarExitDirection(tile)`.
    pub hangar_exit:
        unsafe extern "C" fn(*const Station, u32, *const crate::station_cmd::AirportSpec) -> u8,
    /// `AirportFTAClass::num_helipads`.
    pub helipads: unsafe extern "C" fn(*const c_void) -> u8,
    /// The depot command's services, for `CMD_SEND_VEHICLE_TO_DEPOT`.
    pub mass: *const crate::vehicle_transactions::mass::Services,
    /// `AirportFTAClass::MovingData(position)`, with its assertion.
    pub moving: unsafe extern "C" fn(*const c_void, u8) -> AirportMovingData,
    /// The next aircraft of the pool after a `VehicleID`.
    pub next_aircraft: unsafe extern "C" fn(u32) -> Vehicle,
    /// `&apc->layout[position]`.
    pub node: unsafe extern "C" fn(*const c_void, u8) -> *const c_void,
    /// `st->airport.rotation`.
    pub rotation: unsafe extern "C" fn(*const Station) -> u8,
    /// `GetRotorImage` into the rotor's sprite.
    pub rotor_image: unsafe extern "C" fn(Vehicle),
    /// `GetRotorImage`; true when the rotor's sprite is unchanged.
    pub rotor_image_if_changed: unsafe extern "C" fn(Vehicle) -> bool,
    pub shared: *const Services,
    /// `Station::GetIfValid`.
    pub station: unsafe extern "C" fn(u16) -> *const Station,
    /// `st->owner`.
    pub station_owner: unsafe extern "C" fn(*const Station) -> u8,
    /// `AirportFTAClass::terminals[index]`.
    pub terminal_count: unsafe extern "C" fn(*const c_void, u32) -> u8,
    /// `v->cargo.Truncate()`.
    pub truncate_cargo: unsafe extern "C" fn(VehicleRef),
    /// `GetRotorImage` into a new rotor sprite.
    pub update_rotor_image: unsafe extern "C" fn(Vehicle),
    pub vehicle: *const VehicleServices,
    /// `Vehicle::Crash(flooded)`.
    pub vehicle_crash: unsafe extern "C" fn(Vehicle, bool) -> u32,
    /// `v->UpdateViewport(true, false)`.
    pub viewport: unsafe extern "C" fn(Vehicle),
}

impl Leaves {
    /// `st->airport.tile` of a live station.
    pub(crate) fn airport_tile(&self, st: *const Station) -> TileIndex {
        // SAFETY: The caller's live station; the leaf reads one field.
        TileIndex::from_base(unsafe { (self.airport_tile)(st) })
    }
    /// `AirportFTAClass::delta_z` of a live airport state machine.
    pub(crate) fn airport_delta_z(&self, apc: *const c_void) -> u8 {
        // SAFETY: The caller's live airport state machine; the leaf reads one field.
        unsafe { (self.airport_delta_z)(apc) }
    }
    /// `AirportFTAClass::flags` of a live airport state machine.
    pub(crate) fn airport_flags(&self, apc: *const c_void) -> crate::airport::AirportFTAClassFlags {
        // SAFETY: As `airport_delta_z`.
        crate::airport::AirportFTAClassFlags::from_base(unsafe { (self.airport_flags)(apc) })
    }
    /// `st->airport.type` of a live station.
    pub(crate) fn airport_type(&self, st: *const Station) -> AirportTypes {
        // SAFETY: As `airport_tile`.
        AirportTypes::from_underlying(unsafe { (self.airport_type)(st) })
    }
    /// `&st->airport.blocks` of a live station, which lives as long as the station.
    pub(crate) fn airport_blocks(&self, st: *const Station) -> *mut AirportBlocks {
        // SAFETY: As `airport_tile`.
        unsafe { (self.airport_blocks)(st) }
    }
    /// `st->airport.blocks.Set(set)`, in place.
    ///
    /// # Safety
    /// `st` is a handle the installed `airport_blocks` leaf accepts, and the mask that leaf
    /// returns is initialized, writable and live through the update, which accesses it
    /// serially. In the game `st` is a live station with an airport and the mask its
    /// `airport.blocks`; the native ABI probe passes its opaque handle and its own mask.
    pub(crate) unsafe fn airport_blocks_set(&self, st: *const Station, set: AirportBlocks) {
        // SAFETY: As this function's contract; the leaf returns that station's field.
        unsafe { set_airport_blocks(self.airport_blocks(st), set) };
    }
    /// `st->airport.blocks.Reset(reset)`, in place.
    ///
    /// # Safety
    /// As [`Self::airport_blocks_set`].
    pub(crate) unsafe fn airport_blocks_reset(&self, st: *const Station, reset: AirportBlocks) {
        // SAFETY: As this function's contract.
        unsafe { reset_airport_blocks(self.airport_blocks(st), reset) };
    }
}

/// `blocks.Set(set)` on the `airport.blocks` that `blocks` addresses.
///
/// # Safety
/// `blocks` is an initialized, writable mask, live through the call and accessed serially:
/// the one `Leaves::airport_blocks` returned.
unsafe fn set_airport_blocks(blocks: *mut AirportBlocks, set: AirportBlocks) {
    // SAFETY: As this function's contract: one field-sized load and store.
    unsafe {
        let mut mask = blocks.read();
        mask.set(set);
        blocks.write(mask);
    }
}
/// `blocks.Reset(reset)` on the `airport.blocks` that `blocks` addresses.
///
/// # Safety
/// As [`set_airport_blocks`].
unsafe fn reset_airport_blocks(blocks: *mut AirportBlocks, reset: AirportBlocks) {
    // SAFETY: As this function's contract: one field-sized load and store.
    unsafe {
        let mut mask = blocks.read();
        mask.reset(reset);
        blocks.write(mask);
    }
}

/// The tables and entry-local map descriptor the helpers share.
struct World<'a, const COUNTED: bool> {
    leaves: &'a Leaves,
    vs: &'a VehicleServices,
    ss: &'a Services,
    movement: crate::movement::CachedTable<'a>,
    map: crate::map_func::World<'a>,
}

impl<const COUNTED: bool> World<'_, COUNTED> {
    // SAFETY: Immutable tables outlive this synchronous entry.
    unsafe fn new(leaves: *const Leaves) -> Self {
        let leaves = unsafe { &*leaves };
        let ss = unsafe { &*leaves.shared };
        Self {
            leaves,
            vs: unsafe { &*leaves.vehicle },
            ss,
            movement: crate::movement::CachedTable::new(ss),
            map: crate::map_func::World::new(ss),
        }
    }

    /// Count one outgoing call and the size of its result. The only production enable
    /// call is `WitnessWriter`'s process-start constructor.
    #[inline]
    fn call<T>(call: impl FnOnce() -> T) -> T {
        let result = call();
        if COUNTED {
            crate::witness::hit(crate::witness::AIRCRAFT_SERVICES);
            crate::witness::add(
                crate::witness::AIRCRAFT_BYTES,
                std::mem::size_of::<T>() as u64,
            );
        }
        result
    }
    /// Count one outgoing call that resolves a station.
    #[inline]
    fn station_call<T>(call: impl FnOnce() -> T) -> T {
        let result = Self::call(call);
        if COUNTED {
            crate::witness::hit(crate::witness::AIRCRAFT_STATIONS);
        }
        result
    }
    /// The native assertion.
    #[inline]
    fn check(&self, condition: bool) {
        self.map.check(condition);
    }
    fn dims(&self) -> Map {
        self.map.dimensions
    }
    /// `Map::MaxX() * TILE_SIZE` and `Map::MaxY() * TILE_SIZE`, as the `int` arguments of
    /// `Clamp`.
    fn map_max_xy(&self) -> (i32, i32) {
        (
            self.dims().max_x().wrapping_mul(TILE_SIZE).cast_signed(),
            Map::max_y(self.map.size_y())
                .wrapping_mul(TILE_SIZE)
                .cast_signed(),
        )
    }
    fn clamp(&self, a: i32, min: i32, max: i32) -> i32 {
        crate::math::clamp(a, min, max, |c| self.check(c))
    }
    /// `TileVirtXY(x, y)` of `int` coordinates.
    fn tile_virt_xy(&self, x: i32, y: i32) -> TileIndex {
        self.dims()
            .tile_virt_xy(x.cast_unsigned(), y.cast_unsigned())
    }
    fn get_slope_pixel_z(&self, x: i32, y: i32) -> i32 {
        self.movement.get().get_slope_pixel_z(x, y, false)
    }

    /* Station fields. */
    /// `Station::GetIfValid(id)`.
    fn station_get_if_valid(&self, id: StationID) -> *const Station {
        Self::station_call(|| unsafe { (self.leaves.station)(id.base()) })
    }
    /// `Station::Get(id)`, with its pool assertion.
    fn station_get(id: StationID) -> *const Station {
        Self::station_call(|| {
            crate::station_base::station_get(id, crate::newgrf_airport::runtime()).cast_const()
        })
    }
    fn airport_tile(&self, st: *const Station) -> TileIndex {
        Self::call(|| self.leaves.airport_tile(st))
    }
    fn airport_rotation(&self, st: *const Station) -> Direction {
        Direction::from_underlying(Self::call(|| unsafe { (self.leaves.rotation)(st) }))
    }
    fn airport_type(&self, st: *const Station) -> AirportTypes {
        Self::call(|| self.leaves.airport_type(st))
    }
    fn airport_w(&self, st: *const Station) -> u8 {
        Self::call(|| unsafe { (self.leaves.airport_width)(st) })
    }
    fn airport_h(&self, st: *const Station) -> u8 {
        Self::call(|| unsafe { (self.leaves.airport_height)(st) })
    }
    fn station_owner(&self, st: *const Station) -> Owner {
        crate::company_type::CompanyID::from_base(Self::call(|| unsafe {
            (self.leaves.station_owner)(st)
        }))
    }
    /// `st->airport.blocks`, read in place.
    fn airport_blocks(&self, st: *const Station) -> AirportBlocks {
        let blocks = Self::call(|| self.leaves.airport_blocks(st));
        // SAFETY: One field-sized load of the live mask, ending before any callback.
        unsafe { blocks.read() }
    }
    /// `st->airport.blocks.Set(set)` in place.
    ///
    /// # Safety
    /// As [`Leaves::airport_blocks_set`].
    unsafe fn airport_blocks_set(&self, st: *const Station, set: AirportBlocks) {
        let blocks = Self::call(|| self.leaves.airport_blocks(st));
        // SAFETY: As this function's contract; the leaf returns that station's field.
        unsafe { set_airport_blocks(blocks, set) };
    }
    /// `st->airport.blocks.Reset(reset)` in place.
    ///
    /// # Safety
    /// As [`Leaves::airport_blocks_set`].
    unsafe fn airport_blocks_reset(&self, st: *const Station, reset: AirportBlocks) {
        let blocks = Self::call(|| self.leaves.airport_blocks(st));
        // SAFETY: As this function's contract.
        unsafe { reset_airport_blocks(blocks, reset) };
    }
    /// `st->airport.GetSpec()`.
    fn airport_spec(st: *const Station) -> *const crate::station_cmd::AirportSpec {
        Self::call(|| {
            crate::station_base::station_airport_get_spec(
                st.cast_mut().cast(),
                crate::newgrf_airport::runtime(),
            )
        })
    }
    /// `st->airport.GetFTA()`.
    fn airport_get_fta(st: *const Station) -> *const c_void {
        Self::call(|| {
            crate::station_base::station_airport_get_fta(
                st.cast_mut().cast(),
                crate::newgrf_airport::runtime(),
            )
        })
    }
    /// `st->airport.HasHangar()`.
    fn airport_has_hangar(st: *const Station) -> bool {
        Self::call(|| {
            crate::station_base::airport_has_hangar(st.cast(), crate::newgrf_airport::runtime())
        })
    }
    /// `st->facilities.Test(StationFacility::Airport)`.
    fn station_has_airport(st: *const Station) -> bool {
        let runtime = crate::newgrf_airport::runtime();
        let facilities = Self::call(|| runtime.commands().facilities(st.cast()));
        facilities.test(crate::station_type::StationFacility::Airport)
    }
    /// `CanVehicleUseStation(v, st)`.
    fn can_vehicle_use_station(v: Vehicle, st: *const Station) -> bool {
        crate::vehicle_func::can_vehicle_use_station(
            v.base(),
            st.cast(),
            crate::newgrf_airport::runtime(),
        )
    }

    /* AirportFTAClass fields. */
    fn nofelements(&self, apc: *const c_void) -> u8 {
        Self::call(|| unsafe { (self.leaves.airport_elements)(apc) })
    }
    fn num_helipads(&self, apc: *const c_void) -> u8 {
        Self::call(|| unsafe { (self.leaves.helipads)(apc) })
    }
    /// `AirportFTAClass::flags`.
    fn fta_flags(&self, apc: *const c_void) -> AirportFTAClassFlags {
        Self::call(|| self.leaves.airport_flags(apc))
    }
    fn delta_z(&self, apc: *const c_void) -> u8 {
        Self::call(|| self.leaves.airport_delta_z(apc))
    }
    fn terminals(&self, apc: *const c_void, index: u32) -> u8 {
        Self::call(|| unsafe { (self.leaves.terminal_count)(apc, index) })
    }
    fn entry_points(&self, apc: *const c_void, dir: DiagDirection) -> u8 {
        Self::call(|| unsafe { (self.leaves.airport_entry)(apc, dir.to_underlying()) })
    }
    fn moving_data(&self, apc: *const c_void, position: u8) -> AirportMovingData {
        Self::call(|| unsafe { (self.leaves.moving)(apc, position) })
    }
    /// `&apc->layout[position]`.
    fn layout(&self, apc: *const c_void, position: u8) -> *const c_void {
        Self::call(|| unsafe { (self.leaves.node)(apc, position) })
    }

    /* AirportFTA fields. */
    fn next(&self, node: *const c_void) -> *const c_void {
        Self::call(|| unsafe { (self.leaves.fta_next)(node) })
    }
    fn blocks(&self, node: *const c_void) -> AirportBlocks {
        Self::call(|| unsafe { (self.leaves.fta_blocks)(node) })
    }
    fn position(&self, node: *const c_void) -> u8 {
        Self::call(|| unsafe { (self.leaves.fta_position)(node) })
    }
    fn next_position(&self, node: *const c_void) -> u8 {
        Self::call(|| unsafe { (self.leaves.fta_next_position)(node) })
    }
    fn heading(&self, node: *const c_void) -> u8 {
        Self::call(|| unsafe { (self.leaves.fta_heading)(node) })
    }

    /* Vehicle services. */
    /// `v->current_order.GetType()`.
    fn order_type(v: Vehicle) -> OrderType {
        v.base().current_order().kind()
    }
    /// `v->current_order.IsType(order_type)`.
    fn current_order_is_type(v: Vehicle, order_type: OrderType) -> bool {
        v.base().current_order().is_type(order_type)
    }
    /// `v->current_order.GetDestination().ToStationID()`.
    fn order_destination(v: Vehicle) -> StationID {
        v.base().current_order().destination().to_station_id()
    }
    fn plane_speed(&self) -> u8 {
        Self::call(|| (self.ss.plane_speed)())
    }
    /// `v->NeedsAutomaticServicing()`.
    fn needs_automatic_servicing(&self, v: Vehicle) -> bool {
        maintenance::needs_automatic_servicing(v.base(), self.vs)
    }
    /// `VehicleServiceInDepot(v)`.
    fn service_in_depot(&self, v: Vehicle) {
        maintenance::vehicle_service_in_depot(v.base(), self.vs);
    }
    /// `SetWindowWidgetDirty(WC_VEHICLE_VIEW, v->index, WID_VV_START_STOP)`.
    fn set_start_stop_dirty(v: Vehicle) {
        crate::window_func::set_window_widget_dirty(
            crate::window_type::WindowClass::WC_VEHICLE_VIEW,
            crate::window_type::WindowNumber::from(v.index()),
            crate::widgets::vehicle_widget::VehicleViewWidgets::WID_VV_START_STOP.to_underlying(),
        );
    }
    /// `PlayVehicleSound(v, event)`.
    fn vehicle_sound(&self, v: Vehicle, event: crate::newgrf_sound::VehicleSoundEvent) -> bool {
        Self::call(|| (self.vs.play_vehicle_sound)(v.base(), event))
    }
    /// `AircraftVehInfo(v->engine_type)->sfx`.
    fn engine_sfx(&self, v: Vehicle) -> SoundID {
        SoundID::from_base(
            Self::call(|| (self.vs.engine)(v.base()))
                .aircraft_veh_info()
                .sfx()
                .base(),
        )
    }
    /// `AircraftVehInfo(v->engine_type)->subtype`.
    fn engine_subtype(&self, v: Vehicle) -> u8 {
        Self::call(|| (self.vs.engine)(v.base()))
            .aircraft_veh_info()
            .subtype()
    }
    /// `GetVehicleProperty(v, property, fallback)`.
    fn get_vehicle_property(&self, v: VehicleRef, property: PropertyID, fallback: i32) -> i32 {
        crate::newgrf_vehicle::get_vehicle_property(self.vs.newgrf(), v, property, fallback, false)
    }
    /// `GetNewVehiclePos(v)`.
    fn new_vehicle_pos(&self, v: Vehicle) -> crate::vehicle_func::GetNewVehiclePosResult {
        crate::vehicle::get_new_vehicle_pos(v.base(), self.dims())
    }
    /// `GetDirectionTowards(v, x, y)`.
    fn get_direction_towards(&self, v: Vehicle, x: i32, y: i32) -> Direction {
        crate::vehicle::get_direction_towards(v.base(), x, y, |c| self.check(c))
    }
    fn random(&self) -> u32 {
        Self::call(|| self.ss.random())
    }
    /// `CreateEffectVehicleRel(v, x, y, z, type)`.
    fn create_effect_vehicle_rel(v: Vehicle, x: i32, y: i32, z: i32, kind: EffectVehicleType) {
        let _ = crate::effect::create_effect_vehicle_rel(v.base(), x, y, z, kind);
    }
    /// `v->UpdatePosition()` and `v->UpdateViewport(true, false)`.
    fn update_position_and_full_viewport(&self, v: Vehicle) {
        crate::vehicle::occupancy::update_position(v.base(), self.dims());
        Self::call(|| unsafe { (self.leaves.viewport)(v) });
    }
    /// `u->UpdatePositionAndViewport()`.
    fn update_position_and_viewport(&self, u: VehicleRef) {
        Self::call(|| self.vs.update_position_and_viewport(u, || self.dims()));
    }
    /// `v->UpdateDeltaXY()`.
    fn update_delta_xy(&self, v: Vehicle) {
        Self::call(|| (self.vs.update_delta)(v.base()));
    }

    /// `Command<CMD_SEND_VEHICLE_TO_DEPOT>::Do(DoCommandFlag::Execute, v->index, depot_cmd, {})`
    /// under `Backup<CompanyID> cur_company(_current_company, v->owner)`; true when the
    /// command failed.
    fn send_to_depot(&self, v: Vehicle, depot_cmd: DepotCommandFlags) -> bool {
        // SAFETY: The table names the static depot command services.
        let mass = unsafe { &*self.leaves.mass };
        let base = mass.common.base;
        let finance = base.commands.finance;
        let old = Self::call(|| (base.commands.shared.current_company)());
        Self::call(|| (finance.set_current_company)(v.base().owner().base()));
        // SAFETY: Both native results live on this stack for the synchronous command.
        let failed = unsafe {
            crate::command::with_cost(base.cost, |out| {
                crate::command::with_cost(base.cost, |item| {
                    crate::command::command_do(
                        base.commands,
                        out,
                        crate::tile_type::TileIndex::from_base(0),
                        crate::command_type::DoCommandFlags::from_element(
                            crate::command_type::DoCommandFlag::Execute,
                        ),
                        |flags| {
                            crate::vehicle_transactions::mass::cmd_send_vehicle_to_depot(
                                mass,
                                out.0,
                                item.0,
                                flags,
                                crate::vehicle_transactions::mass::CmdSendVehicleToDepot {
                                    veh_id: v.index(),
                                    depot_cmd,
                                    vli: crate::vehiclelist::VehicleListIdentifier::default(),
                                },
                            );
                        },
                    );
                    !(base.cost.success)(out.0)
                })
            })
        };
        Self::call(|| (finance.set_current_company)(old));
        failed
    }

    /// Original `FindNearestHangar`: find the nearest hangar to v.
    /// `StationID::Invalid()` is returned, if the company does not have any suitable
    /// airports (like helipads only)
    #[allow(
        clippy::similar_names,
        reason = "FindNearestHangar's last_dest, next_dest, last_dist and next_dist"
    )]
    fn find_nearest_hangar(&self, v: Vehicle) -> StationID {
        let b = v.base();
        let mut best: u32 = 0;
        let mut index = StationID::INVALID;
        let vtile = self.map.tile_virt_xy_clamped_to_map(b.x_pos(), b.y_pos());
        let avi = Self::call(|| (self.vs.engine)(b));
        let max_range = v.cached_max_range_sqr();

        /* Determine destinations where it's coming from and where it's heading to */
        let mut last_dest: *const Station = std::ptr::null();
        let mut next_dest: *const Station = std::ptr::null();
        if max_range != 0 {
            if Self::current_order_is_type(v, OrderType::OT_GOTO_STATION)
                || (Self::current_order_is_type(v, OrderType::OT_GOTO_DEPOT)
                    && !b
                        .current_order()
                        .depot_action_flags()
                        .test(OrderDepotActionFlag::NearestDepot))
            {
                last_dest = self.station_get_if_valid(b.last_station_visited());
                next_dest = self.station_get_if_valid(Self::order_destination(v));
            } else {
                last_dest = self.get_target_airport_if_valid(v);
                let mut next_station = None;
                crate::orders::get_next_stopping_station(
                    b,
                    &mut |station| {
                        next_station = Some(station);
                    },
                    self.vs.orders(),
                );
                if let Some(station) = next_station {
                    next_dest = self.station_get_if_valid(station);
                }
            }
        }

        let owner = b.owner();
        self.ss.for_each_station(|st, _, station_index| {
            if self.station_owner(st) != owner
                || !Self::station_has_airport(st)
                || !Self::airport_has_hangar(st)
            {
                return;
            }

            let afc = Self::airport_get_fta(st);

            /* don't crash the plane if we know it can't land at the airport */
            if self.fta_flags(afc).test(AirportFTAClassFlag::SHORT_STRIP)
                && avi.aircraft_veh_info().subtype() & AircraftSubTypeBits::AIR_FAST.to_underlying()
                    != 0
                && !Self::call(|| (self.ss.no_jetcrash)())
            {
                return;
            }

            /* the plane won't land at any helicopter station */
            if !self.fta_flags(afc).test(AirportFTAClassFlag::AIRPLANES)
                && avi.aircraft_veh_info().subtype() & AircraftSubTypeBits::AIR_CTOL.to_underlying()
                    != 0
            {
                return;
            }

            /* Check if our last and next destinations can be reached from the depot airport. */
            if max_range != 0 {
                let last_dist =
                    if !last_dest.is_null() && self.airport_tile(last_dest) != TileIndex::INVALID {
                        self.dims()
                            .distance_square(self.airport_tile(st), self.airport_tile(last_dest))
                    } else {
                        0
                    };
                let next_dist =
                    if !next_dest.is_null() && self.airport_tile(next_dest) != TileIndex::INVALID {
                        self.dims()
                            .distance_square(self.airport_tile(st), self.airport_tile(next_dest))
                    } else {
                        0
                    };
                if last_dist > max_range || next_dist > max_range {
                    return;
                }
            }

            /* v->tile can't be used here, when aircraft is flying v->tile is set to 0 */
            let distance = self.dims().distance_square(vtile, self.airport_tile(st));
            if distance < best || index == StationID::INVALID {
                best = distance;
                index = StationID::from_base(station_index);
            }
        });
        index
    }

    /// Original `Aircraft::FindClosestDepot`: the station of the closest hangar, which the
    /// shim turns into a `ClosestDepot`.
    /// `Aircraft::FindClosestDepot`'s station: its ID, and the station when the target
    /// airport was already resolved; null when the hangar search found the ID, for the
    /// caller's `Station::Get`.
    fn find_closest_depot(&self, v: Vehicle) -> (StationID, *const Station) {
        let st = self.get_target_airport_if_valid(v);
        /* If the station is not a valid airport or if it has no hangars */
        if st.is_null() || !Self::can_vehicle_use_station(v, st) || !Self::airport_has_hangar(st) {
            /* the aircraft has to search for a hangar on its own */
            return (self.find_nearest_hangar(v), std::ptr::null());
        }
        (v.targetairport(), st)
    }

    /// Original `CheckIfAircraftNeedsService`.
    fn check_if_aircraft_needs_service(&self, v: Vehicle) {
        // SAFETY: `company_identity` returns the process-lifetime company identity table.
        let identity = unsafe { &*Self::call(|| (self.ss.company_identity)()) };
        let company = Self::call(|| (identity.company)(v.base().owner()));
        let defaults = Self::call(|| (identity.vehicle_defaults)(company));
        if crate::raw_field::read_field!(defaults, servint_aircraft) == 0
            || !self.needs_automatic_servicing(v)
        {
            return;
        }
        if is_in_depot(v.base()) {
            self.service_in_depot(v);
            return;
        }

        /* When we're parsing conditional orders and the like
         * we don't want to consider going to a depot too. */
        if !Self::current_order_is_type(v, OrderType::OT_GOTO_DEPOT)
            && !Self::current_order_is_type(v, OrderType::OT_GOTO_STATION)
        {
            return;
        }

        let destination = Self::order_destination(v);
        let st = Self::station_get(destination);

        self.check(!st.is_null());

        /* only goto depot if the target airport has a depot */
        if Self::airport_has_hangar(st) && Self::can_vehicle_use_station(v, st) {
            let index = Self::call(|| crate::newgrf_airport::runtime().station_index(st.cast()));
            crate::orders::current_order(v.base()).make_go_to_depot(
                crate::order_type::DestinationID::from(index),
                OrderDepotTypeFlags::from_element(OrderDepotTypeFlag::Service),
                OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate),
                OrderDepotActionFlags::EMPTY,
                crate::cargo_type::CargoType::CARGO_NO_REFIT,
            );
            Self::set_start_stop_dirty(v);
        } else if Self::current_order_is_type(v, OrderType::OT_GOTO_DEPOT) {
            crate::orders::make_dummy(v.base());
            Self::set_start_stop_dirty(v);
        }
    }

    /// Original `Aircraft::OnNewCalendarDay`: calendar day handler.
    fn on_new_calendar_day(&self, v: Vehicle) {
        if !is_normal_aircraft(v.base().subtype()) {
            return;
        }
        maintenance::age_vehicle(v.base(), self.vs);
    }

    /// Original `Aircraft::OnNewEconomyDay`: economy day handler.
    #[allow(
        clippy::verbose_bit_mask,
        reason = "OnNewEconomyDay's (++day_counter & 7) == 0"
    )]
    fn on_new_economy_day(&self, v: Vehicle) {
        let b = v.base();
        if !is_normal_aircraft(b.subtype()) {
            return;
        }
        maintenance::economy_age_vehicle(b, self.vs);

        let day_counter = b.day_counter().wrapping_add(1);
        b.set_day_counter(day_counter);
        if day_counter & 7 == 0 {
            maintenance::decrease_vehicle_value(b, self.vs);
        }

        crate::orders::check_orders(b, self.vs.orders());

        maintenance::check_vehicle_breakdown(b, self.vs);
        self.check_if_aircraft_needs_service(v);

        if b.running_ticks() == 0 {
            return;
        }

        let running_cost = Self::call(|| get_running_cost(self.vs, b));
        /* Money's OverflowSafeInt multiplication saturates; the division does not. */
        let cost = running_cost.saturating_mul(i64::from(b.running_ticks()))
            / i64::from(
                crate::timer_game_calendar::CalendarTime::DAYS_IN_YEAR
                    * crate::timer_game_tick::DAY_TICKS,
            );

        let profit = Self::call(|| (self.vs.profit)(b));
        Self::call(|| (self.vs.write_profit)(b, profit.saturating_sub(cost)));
        b.set_running_ticks(0);

        // SAFETY: Base maintenance names the shared static command and company tables.
        let company = unsafe { &*((*(*(*self.vs.maintenance).transaction).commands).company)() };
        Self::call(|| {
            crate::company::subtract_money_from_company_fract(
                company.finance,
                b.owner(),
                cost,
                crate::economy_type::ExpensesType::EXPENSES_AIRCRAFT_RUN,
            );
        });

        Self::call(|| {
            set_window_dirty(
                WindowClass::WC_VEHICLE_DETAILS,
                WindowNumber::from(v.index()),
            );
        });
        Self::call(|| set_window_classes_dirty(WindowClass::WC_AIRCRAFT_LIST));
    }

    /// Original `HelicopterTickHandler`.
    fn helicopter_tick_handler(&self, v: Vehicle) {
        let u = next_part(next_part(v.base()));

        if vehstatus_test(u, VehState::Hidden) {
            return;
        }

        /* if true, helicopter rotors do not rotate. This should only be the case if a helicopter is
         * loading/unloading at a terminal or stopped */
        if Self::current_order_is_type(v, OrderType::OT_LOADING)
            || vehstatus_test(v.base(), VehState::Stopped)
        {
            if u.cur_speed() != 0 {
                u.set_cur_speed(u.cur_speed().wrapping_add(1));
                if u.cur_speed() >= 0x80
                    && rotor_state(u) == HelicopterRotorStates::HRS_ROTOR_MOVING_3
                {
                    u.set_cur_speed(0);
                }
            }
        } else {
            if u.cur_speed() == 0 {
                u.set_cur_speed(0x70);
            }
            if u.cur_speed() >= 0x50 {
                u.set_cur_speed(u.cur_speed() - 1);
            }
        }

        let tick = u.tick_counter().wrapping_add(1);
        u.set_tick_counter(tick);
        let tick = i32::from(tick);
        let spd = i32::from(u.cur_speed() >> 4);

        if spd == 0 {
            set_rotor_state(u, HelicopterRotorStates::HRS_ROTOR_STOPPED);
            if Self::call(|| unsafe { (self.leaves.rotor_image_if_changed)(v) }) {
                return;
            }
        } else if tick >= spd {
            u.set_tick_counter(0);
            set_rotor_state(u, HelicopterRotorStates(rotor_state(u).0.wrapping_add(1)));
            if rotor_state(u) > HelicopterRotorStates::HRS_ROTOR_MOVING_3 {
                set_rotor_state(u, HelicopterRotorStates::HRS_ROTOR_MOVING_1);
            }
            Self::call(|| unsafe { (self.leaves.update_rotor_image)(v) });
        } else {
            return;
        }

        self.update_position_and_viewport(u);
    }

    /// Original `SetAircraftPosition`: set aircraft position.
    #[allow(
        clippy::many_single_char_names,
        reason = "SetAircraftPosition's v, u, x, y and z"
    )]
    fn set_aircraft_position(&self, v: Vehicle, x: i32, y: i32, z: i32) {
        let b = v.base();
        b.set_coordinates(x, y, z);

        self.update_position_and_full_viewport(v);
        if b.subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying() {
            Self::call(|| unsafe { (self.leaves.rotor_image)(v) });
        }

        let u = next_part(b);

        let (max_x, max_y) = self.map_max_xy();
        let safe_x = self.clamp(x, 0, max_x);
        let mut safe_y = self.clamp(y.wrapping_sub(1), 0, max_y);
        u.set_x_pos(x);
        u.set_y_pos(
            y.wrapping_sub(
                b.z_pos()
                    .wrapping_sub(self.get_slope_pixel_z(safe_x, safe_y))
                    >> 3,
            ),
        );

        safe_y = self.clamp(u.y_pos(), 0, max_y);
        u.set_z_pos(self.get_slope_pixel_z(safe_x, safe_y));
        Self::call(|| unsafe { (self.leaves.copy_sprite)(u, b) }); // the shadow is never coloured

        self.update_position_and_viewport(u);

        if let Some(u) = u.next() {
            u.set_x_pos(x);
            u.set_y_pos(y);
            u.set_z_pos(z.wrapping_add(ROTOR_Z_OFFSET));

            self.update_position_and_viewport(u);
        }
    }

    /// Original `HandleAircraftEnterHangar`: handle Aircraft specific tasks when an Aircraft
    /// enters a hangar.
    fn handle_aircraft_enter_hangar(&self, v: Vehicle) {
        let b = v.base();
        b.set_subspeed(0);
        b.set_progress(0);

        let u = next_part(b);
        vehstatus_assign(u, VehState::Hidden, true);
        if let Some(u) = u.next() {
            vehstatus_assign(u, VehState::Hidden, true);
            u.set_cur_speed(0);
        }

        self.set_aircraft_position(v, b.x_pos(), b.y_pos(), b.z_pos());
    }

    /// Original `PlayAircraftSound`.
    fn play_aircraft_sound(&self, v: Vehicle) {
        if !self.vehicle_sound(v, VehicleSoundEvent::VSE_START) {
            let sfx = self.engine_sfx(v);
            Self::call(|| self.vs.snd_play_vehicle_fx(sfx, v.base()));
        }
    }

    /// Original `UpdateAircraftCache`: update cached values of an aircraft.
    /// Currently caches callback 36 max speed.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "UpdateAircraftCache stores its uint results in the uint16_t cached_max_speed, cached_cargo_age_period and cached_max_range"
    )]
    fn update_aircraft_cache(&self, v: Vehicle, update_range: bool) {
        let b = v.base();
        let mut max_speed = self
            .get_vehicle_property(b, PropertyID::PROP_AIRCRAFT_SPEED, 0)
            .cast_unsigned();
        if max_speed != 0 {
            /* Convert from original units to km-ish/h */
            max_speed = max_speed.wrapping_mul(128) / 10;

            b.set_cached_max_speed(max_speed as u16);
        } else {
            /* Use the default max speed of the vehicle. */
            b.set_cached_max_speed(
                Self::call(|| (self.vs.engine)(b))
                    .aircraft_veh_info()
                    .max_speed(),
            );
        }

        /* Update cargo aging period. */
        let cargo_age = Self::call(|| (self.vs.engine)(b)).info().cargo_age_period();
        b.set_cached_cargo_age_period(self.get_vehicle_property(
            b,
            PropertyID::PROP_AIRCRAFT_CARGO_AGE_PERIOD,
            i32::from(cargo_age),
        ) as u16);
        let u = next_part(b); // Shadow for mail
        let cargo_age = Self::call(|| (self.vs.engine)(u)).info().cargo_age_period();
        u.set_cached_cargo_age_period(self.get_vehicle_property(
            u,
            PropertyID::PROP_AIRCRAFT_CARGO_AGE_PERIOD,
            i32::from(cargo_age),
        ) as u16);

        /* Update aircraft range. */
        if update_range {
            let max_range = Self::call(|| (self.vs.engine)(b))
                .aircraft_veh_info()
                .max_range();
            v.set_cached_max_range(self.get_vehicle_property(
                b,
                PropertyID::PROP_AIRCRAFT_RANGE,
                i32::from(max_range),
            ) as u16);
            /* Squared it now so we don't have to do it later all the time. */
            let range = u32::from(v.cached_max_range());
            v.set_cached_max_range_sqr(range.wrapping_mul(range));
        }
    }

    /// Original `UpdateAircraftSpeed`: sets the new speed for an aircraft. Returns the
    /// number of position updates needed within the tick.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "UpdateAircraftSpeed's (uint8_t)spd, its uint16_t cur_speed store and its (uint8_t) progress store"
    )]
    fn update_aircraft_speed(&self, v: Vehicle, mut speed_limit: u32, mut hard_limit: bool) -> i32 {
        let b = v.base();
        /*
         * 'acceleration' has the unit 3/8 mph/tick. This function is called twice per tick.
         * So the speed amount we need to accelerate is:
         *     acceleration * 3 / 16 mph = acceleration * 3 / 16 * 16 / 10 km-ish/h
         *                               = acceleration * 3 / 10 * 256 * (km-ish/h / 256)
         *                               ~ acceleration * 77 (km-ish/h / 256)
         */
        let mut spd = u32::from(b.acceleration()).wrapping_mul(77);
        let plane_speed = self.plane_speed();

        /* Adjust speed limits by plane speed factor to prevent taxiing
         * and take-off speeds being too low. */
        speed_limit = speed_limit.wrapping_mul(u32::from(plane_speed));

        /* adjust speed for broken vehicles */
        if vehstatus_test(b, VehState::AircraftBroken) {
            if u32::from(SPEED_LIMIT_BROKEN) < speed_limit {
                hard_limit = false;
            }
            speed_limit = speed_limit.min(u32::from(SPEED_LIMIT_BROKEN));
        }

        if u32::from(b.cached_max_speed()) < speed_limit {
            if u32::from(b.cur_speed()) < speed_limit {
                hard_limit = false;
            }
            speed_limit = u32::from(b.cached_max_speed());
        }

        let t = b.subspeed();
        b.set_subspeed(t.wrapping_add(spd as u8));

        /* Aircraft's current speed is used twice so that very fast planes are
         * forced to slow down rapidly in the short distance needed. The magic
         * value 16384 was determined to give similar results to the old speed/48
         * method at slower speeds. This also results in less reduction at slow
         * speeds to that aircraft do not get to taxi speed straight after
         * touchdown. */
        let cur_speed = i32::from(b.cur_speed());
        if !hard_limit && cur_speed.cast_unsigned() > speed_limit {
            speed_limit = cur_speed
                .wrapping_sub(
                    1.max((cur_speed.wrapping_mul(cur_speed) / 16384) / i32::from(plane_speed)),
                )
                .cast_unsigned();
        }

        spd =
            (u32::from(b.cur_speed()) + (spd >> 8) + u32::from(b.subspeed() < t)).min(speed_limit);

        /* updates statusbar only if speed have changed to save CPU time */
        if spd != u32::from(b.cur_speed()) {
            b.set_cur_speed(spd as u16);
            Self::set_start_stop_dirty(v);
        }

        /* Adjust distance moved by plane speed setting */
        if plane_speed > 1 {
            spd /= u32::from(plane_speed);
        }

        /* Convert direction-independent speed into direction-dependent speed. (old movement method) */
        spd = b.get_old_advance_speed(spd);

        spd = spd.wrapping_add(u32::from(b.progress()));
        b.set_progress(spd as u8);
        (spd >> 8).cast_signed()
    }

    /// Original `GetTileHeightBelowAircraft`: get the tile height below the aircraft.
    /// This function is needed because aircraft can leave the mapborders.
    fn get_tile_height_below_aircraft(&self, v: VehicleRef) -> i32 {
        let (max_x, max_y) = self.map_max_xy();
        let safe_x = self.clamp(v.x_pos(), 0, max_x);
        let safe_y = self.clamp(v.y_pos(), 0, max_y);
        crate::tile_map::tile_height_in(&self.map, self.tile_virt_xy(safe_x, safe_y))
            .wrapping_mul(TILE_HEIGHT)
            .cast_signed()
    }

    /// Original `GetAircraftFlightLevelBounds`: get the 'flight level' bounds, in pixels
    /// from `z_pos` 0 for a particular vehicle for normal flight situation.
    /// When the maximum is reached the vehicle should consider descending.
    /// When the minimum is reached the vehicle should consider ascending.
    fn get_aircraft_flight_level_bounds(
        &self,
        v: VehicleRef,
        min_level: Option<&mut i32>,
        max_level: Option<&mut i32>,
    ) {
        let mut base_altitude = self.get_tile_height_below_aircraft(v);
        if v.vehicle_type() == VehicleType::VEH_AIRCRAFT
            && v.subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying()
        {
            base_altitude += HELICOPTER_HOLD_MAX_FLYING_ALTITUDE - PLANE_HOLD_MAX_FLYING_ALTITUDE;
        }

        /* Make sure eastbound and westbound planes do not "crash" into each
         * other by providing them with vertical separation
         */
        match v.direction() {
            Direction::DIR_N | Direction::DIR_NE | Direction::DIR_E | Direction::DIR_SE => {
                base_altitude += 10;
            }
            _ => {}
        }

        /* Make faster planes fly higher so that they can overtake slower ones */
        base_altitude += (20 * (i32::from(v.cached_max_speed()) / 200) - 90).min(0);

        if let Some(min_level) = min_level {
            *min_level = base_altitude + AIRCRAFT_MIN_FLYING_ALTITUDE;
        }
        if let Some(max_level) = max_level {
            *max_level = base_altitude + AIRCRAFT_MAX_FLYING_ALTITUDE;
        }
    }

    /// Original `GetAircraftHoldMaxAltitude`: gets the maximum 'flight level' for the
    /// holding pattern of the aircraft, in pixels `z_pos` 0, depending on terrain below.
    fn get_aircraft_hold_max_altitude(&self, v: VehicleRef) -> i32 {
        let tile_height = self.get_tile_height_below_aircraft(v);

        tile_height
            + if v.subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying() {
                HELICOPTER_HOLD_MAX_FLYING_ALTITUDE
            } else {
                PLANE_HOLD_MAX_FLYING_ALTITUDE
            }
    }

    /// Original `GetAircraftFlightLevel<T>`, over the flags of an aircraft or a disaster
    /// vehicle.
    #[allow(
        clippy::manual_midpoint,
        reason = "GetAircraftFlightLevel's int (aircraft_min_altitude + aircraft_max_altitude) / 2"
    )]
    fn get_aircraft_flight_level(&self, v: VehicleRef, flags: *mut u8, takeoff: bool) -> i32 {
        /* Aircraft is in flight. We want to enforce it being somewhere
         * between the minimum and the maximum allowed altitude. */
        let mut aircraft_min_altitude = 0;
        let mut aircraft_max_altitude = 0;
        self.get_aircraft_flight_level_bounds(
            v,
            Some(&mut aircraft_min_altitude),
            Some(&mut aircraft_max_altitude),
        );
        let aircraft_middle_altitude = (aircraft_min_altitude + aircraft_max_altitude) / 2;

        /* If those assumptions would be violated, aircraft would behave fairly strange. */
        self.check(aircraft_min_altitude < aircraft_middle_altitude);
        self.check(aircraft_middle_altitude < aircraft_max_altitude);

        // SAFETY: The flags belong to the live aircraft or disaster owner; no callback
        // runs between this load and the store below.
        let mut f = unsafe { flags.read() };
        let mut z = v.z_pos();
        if z < aircraft_min_altitude
            || (has_bit(f, AirVehicleFlags::VAF_IN_MIN_HEIGHT_CORRECTION.0)
                && z < aircraft_middle_altitude)
        {
            /* Ascend. And don't fly into that mountain right ahead.
             * And avoid our aircraft become a stairclimber, so if we start
             * correcting altitude, then we stop correction not too early. */
            set_bit8(&mut f, AirVehicleFlags::VAF_IN_MIN_HEIGHT_CORRECTION.0);
            z += if takeoff { 2 } else { 1 };
        } else if !takeoff
            && (z > aircraft_max_altitude
                || (has_bit(f, AirVehicleFlags::VAF_IN_MAX_HEIGHT_CORRECTION.0)
                    && z > aircraft_middle_altitude))
        {
            /* Descend lower. You are an aircraft, not an space ship.
             * And again, don't stop correcting altitude too early. */
            set_bit8(&mut f, AirVehicleFlags::VAF_IN_MAX_HEIGHT_CORRECTION.0);
            z -= 1;
        } else if has_bit(f, AirVehicleFlags::VAF_IN_MIN_HEIGHT_CORRECTION.0)
            && z >= aircraft_middle_altitude
        {
            /* Now, we have corrected altitude enough. */
            clr_bit8(&mut f, AirVehicleFlags::VAF_IN_MIN_HEIGHT_CORRECTION.0);
        } else if has_bit(f, AirVehicleFlags::VAF_IN_MAX_HEIGHT_CORRECTION.0)
            && z <= aircraft_middle_altitude
        {
            /* Now, we have corrected altitude enough. */
            clr_bit8(&mut f, AirVehicleFlags::VAF_IN_MAX_HEIGHT_CORRECTION.0);
        }
        // SAFETY: As above.
        unsafe { flags.write(f) };

        z
    }
    /// `GetAircraftFlightLevel(v, takeoff)` of an aircraft.
    fn aircraft_flight_level(&self, v: Vehicle, takeoff: bool) -> i32 {
        // SAFETY: Computing a raw field address creates no reference.
        self.get_aircraft_flight_level(v.base(), unsafe { &raw mut (*v.state).flags }, takeoff)
    }

    /// Original `AircraftGetEntryPoint`: find the entry point to an airport depending on
    /// direction which the airport is being approached from. Each airport can have up to
    /// four entry points for its approach system so that approaching aircraft do not fly
    /// through each other or are forced to do 180 degree turns during the approach. The
    /// arrivals are grouped into four sectors dependent on the `DiagDirection` from which
    /// the airport is approached.
    fn aircraft_get_entry_point(&self, v: Vehicle, apc: *const c_void, rotation: Direction) -> u8 {
        /* assert(v != nullptr) holds by the type of v. */
        self.check(!apc.is_null());

        /* In the case the station doesn't exit anymore, set target tile 0.
         * It doesn't hurt much, aircraft will go to next order, nearest hangar
         * or it will simply crash in next tick */
        let mut tile = TileIndex::from_base(0);

        let st = self.station_get_if_valid(v.targetairport());
        if !st.is_null() {
            /* Make sure we don't go to INVALID_TILE if the airport has been removed. */
            let airport_tile = self.airport_tile(st);
            tile = if airport_tile == TileIndex::INVALID {
                Self::call(|| base_station_base::xy(st.cast()))
            } else {
                airport_tile
            };
        }

        let b = v.base();
        let delta_x = b.x_pos().wrapping_sub(
            self.dims()
                .tile_x(tile)
                .wrapping_mul(TILE_SIZE)
                .cast_signed(),
        );
        let delta_y = b.y_pos().wrapping_sub(
            self.dims()
                .tile_y(tile)
                .wrapping_mul(TILE_SIZE)
                .cast_signed(),
        );

        let mut dir = if delta_y.wrapping_abs() < delta_x.wrapping_abs() {
            /* We are northeast or southwest of the airport */
            if delta_x < 0 {
                DiagDirection::DIAGDIR_NE
            } else {
                DiagDirection::DIAGDIR_SW
            }
        } else {
            /* We are northwest or southeast of the airport */
            if delta_y < 0 {
                DiagDirection::DIAGDIR_NW
            } else {
                DiagDirection::DIAGDIR_SE
            }
        };
        let check = |c| self.check(c);
        dir = change_diag_dir(
            dir,
            diag_dir_difference(
                DiagDirection::DIAGDIR_NE,
                dir_to_diag_dir(rotation, check),
                check,
            ),
            check,
        );
        self.entry_points(apc, dir)
    }

    /// Original `AircraftController`: controls the movement of an aircraft. This function
    /// actually moves the vehicle on the map and takes care of minor things like sound
    /// playback. Returns whether the position requested by the State Machine has been
    /// reached.
    #[allow(
        clippy::too_many_lines,
        reason = "the one original AircraftController body"
    )]
    #[allow(
        clippy::many_single_char_names,
        reason = "AircraftController's v, u, x, y, z and t"
    )]
    #[allow(clippy::if_not_else, reason = "AircraftController's branch order")]
    fn aircraft_controller(&self, v: Vehicle) -> bool {
        let b = v.base();
        /* nullptr if station is invalid */
        let st = self.station_get_if_valid(v.targetairport());
        /* INVALID_TILE if there is no station */
        let mut tile = TileIndex::INVALID;
        let mut rotation = Direction::DIR_N;
        let mut size_x: u32 = 1;
        let mut size_y: u32 = 1;
        /* st->airport.tile, read once for both of the original's tests below. */
        let mut airport_tile = TileIndex::INVALID;
        if !st.is_null() {
            airport_tile = self.airport_tile(st);
            if airport_tile != TileIndex::INVALID {
                tile = airport_tile;
                rotation = self.airport_rotation(st);
                size_x = u32::from(self.airport_w(st));
                size_y = u32::from(self.airport_h(st));
            } else {
                tile = Self::call(|| base_station_base::xy(st.cast()));
            }
        }
        /* DUMMY if there is no station or no airport */
        let afc = if tile == TileIndex::INVALID {
            crate::airport::get_airport(
                crate::airport::AirportTypes::AT_DUMMY.to_underlying(),
                crate::newgrf_airport::runtime(),
            )
        } else {
            Self::airport_get_fta(st)
        };

        /* prevent going to INVALID_TILE if airport is deleted. */
        if st.is_null() || airport_tile == TileIndex::INVALID {
            /* Jump into our "holding pattern" state machine if possible */
            if v.pos() >= self.nofelements(afc) {
                let pos = self.aircraft_get_entry_point(v, afc, Direction::DIR_N);
                v.set_previous_pos(pos);
                v.set_pos(pos);
            } else if v.targetairport() != Self::order_destination(v) {
                /* If not possible, just get out of here fast */
                v.set_state(AirportMovementStates::FLYING.to_underlying());
                self.update_aircraft_cache(v, false);
                self.aircraft_next_airport_pos_and_order(v);
                /* get aircraft back on running altitude */
                let z = self.aircraft_flight_level(v, false);
                self.set_aircraft_position(v, b.x_pos(), b.y_pos(), z);
                return false;
            }
        }

        /*  get airport moving data */
        let amd = crate::airport::rotate_airport_moving_data(
            self.moving_data(afc, v.pos()),
            rotation,
            size_x,
            size_y,
            |c| self.check(c),
        );

        let x = self
            .dims()
            .tile_x(tile)
            .wrapping_mul(TILE_SIZE)
            .cast_signed();
        let y = self
            .dims()
            .tile_y(tile)
            .wrapping_mul(TILE_SIZE)
            .cast_signed();

        /* Helicopter raise */
        if amd.flags.test(AirportMovingDataFlag::HELI_RAISE) {
            let u = next_part(next_part(b));

            /* Make sure the rotors don't rotate too fast */
            if u.cur_speed() > 32 {
                b.set_cur_speed(0);
                u.set_cur_speed(u.cur_speed() - 1);
                if u.cur_speed() == 32 && !self.vehicle_sound(v, VehicleSoundEvent::VSE_START) {
                    let mut sfx = self.engine_sfx(v);
                    /* For compatibility with old NewGRF we ignore the sfx property, unless a NewGRF-defined sound is used.
                     * The baseset has only one helicopter sound, so this only limits using plane or cow sounds. */
                    if u32::from(sfx.base()) < ORIGINAL_SAMPLE_COUNT {
                        sfx = SoundID::from(SoundFx::SND_18_TAKEOFF_HELICOPTER);
                    }
                    Self::call(|| self.vs.snd_play_vehicle_fx(sfx, v.base()));
                }
            } else {
                u.set_cur_speed(32);
                let count = self.update_aircraft_speed(v, u32::from(SPEED_LIMIT_NONE), true);
                if count > 0 {
                    b.set_tile(TileIndex::from_base(0));

                    let mut z_dest = 0;
                    self.get_aircraft_flight_level_bounds(b, Some(&mut z_dest), None);

                    /* Reached altitude? */
                    if b.z_pos() >= z_dest {
                        b.set_cur_speed(0);
                        return true;
                    }
                    self.set_aircraft_position(
                        v,
                        b.x_pos(),
                        b.y_pos(),
                        (b.z_pos() + count).min(z_dest),
                    );
                }
            }
            return false;
        }

        /* Helicopter landing. */
        if amd.flags.test(AirportMovingDataFlag::HELI_LOWER) {
            let mut flags = v.flags();
            set_bit8(&mut flags, AirVehicleFlags::VAF_HELI_DIRECT_DESCENT.0);
            v.set_flags(flags);

            if st.is_null() {
                v.set_state(AirportMovementStates::FLYING.to_underlying());
                self.update_aircraft_cache(v, false);
                self.aircraft_next_airport_pos_and_order(v);
                return false;
            }

            /* Vehicle is now at the airport.
             * Helicopter has arrived at the target landing pad, so the current position is also where it should land.
             * Except for Oilrigs which are special due to being a 1x1 station, and helicopters land outside it. */
            let (mut x, mut y) = (x, y);
            if self.airport_type(st) != AirportTypes::AT_OILRIG {
                x = b.x_pos();
                y = b.y_pos();
                tile = self.tile_virt_xy(x, y);
            }
            b.set_tile(tile);

            /* Find altitude of landing position. */
            let z = self.get_slope_pixel_z(x, y) + 1 + i32::from(self.delta_z(afc));

            if z == b.z_pos() {
                let u = next_part(next_part(b));

                /*  Increase speed of rotors. When speed is 80, we've landed. */
                if u.cur_speed() >= 80 {
                    let mut flags = v.flags();
                    clr_bit8(&mut flags, AirVehicleFlags::VAF_HELI_DIRECT_DESCENT.0);
                    v.set_flags(flags);
                    return true;
                }
                u.set_cur_speed(u.cur_speed().wrapping_add(4));
            } else {
                let count = self.update_aircraft_speed(v, u32::from(SPEED_LIMIT_NONE), true);
                if count > 0 {
                    if b.z_pos() > z {
                        self.set_aircraft_position(
                            v,
                            b.x_pos(),
                            b.y_pos(),
                            (b.z_pos() - count).max(z),
                        );
                    } else {
                        self.set_aircraft_position(
                            v,
                            b.x_pos(),
                            b.y_pos(),
                            (b.z_pos() + count).min(z),
                        );
                    }
                }
            }
            return false;
        }

        /* Get distance from destination pos to current pos. */
        let dist = ((x + i32::from(amd.x) - b.x_pos()).abs()
            + (y + i32::from(amd.y) - b.y_pos()).abs())
        .cast_unsigned();

        /* Need exact position? */
        if !amd.flags.test(AirportMovingDataFlag::EXACT_POSITION)
            && dist
                <= if amd.flags.test(AirportMovingDataFlag::SLOW_TURN) {
                    8
                } else {
                    4
                }
        {
            return true;
        }

        let check = |c| self.check(c);

        /* At final pos? */
        if dist == 0 {
            /* Change direction smoothly to final direction. */
            let dirdiff = dir_difference(amd.direction, b.direction(), check);
            /* if distance is 0, and plane points in right direction, no point in calling
             * UpdateAircraftSpeed(). So do it only afterwards */
            if dirdiff == DirDiff::DIRDIFF_SAME {
                b.set_cur_speed(0);
                return true;
            }

            if self.update_aircraft_speed(v, u32::from(SPEED_LIMIT_TAXI), true) == 0 {
                return false;
            }

            b.set_direction(change_dir(
                b.direction(),
                if dirdiff > DirDiff::DIRDIFF_REVERSE {
                    DirDiff::DIRDIFF_45LEFT
                } else {
                    DirDiff::DIRDIFF_45RIGHT
                },
                check,
            ));
            b.set_cur_speed(b.cur_speed() >> 1);

            self.set_aircraft_position(v, b.x_pos(), b.y_pos(), b.z_pos());
            return false;
        }

        if amd.flags.test(AirportMovingDataFlag::BRAKE)
            && i32::from(b.cur_speed())
                > i32::from(SPEED_LIMIT_TAXI) * i32::from(self.plane_speed())
        {
            self.maybe_crash_airplane(v);
            if vehstatus_test(b, VehState::Crashed) {
                return false;
            }
        }

        let mut speed_limit = u32::from(SPEED_LIMIT_TAXI);
        let mut hard_limit = true;

        if amd.flags.test(AirportMovingDataFlag::NO_SPEED_CLAMP) {
            speed_limit = u32::from(SPEED_LIMIT_NONE);
        }
        if amd.flags.test(AirportMovingDataFlag::HOLD) {
            speed_limit = u32::from(SPEED_LIMIT_HOLD);
            hard_limit = false;
        }
        if amd.flags.test(AirportMovingDataFlag::LAND) {
            speed_limit = u32::from(SPEED_LIMIT_APPROACH);
            hard_limit = false;
        }
        if amd.flags.test(AirportMovingDataFlag::BRAKE) {
            speed_limit = u32::from(SPEED_LIMIT_TAXI);
            hard_limit = false;
        }

        let mut count = self.update_aircraft_speed(v, speed_limit, hard_limit);
        if count == 0 {
            return false;
        }

        /* If the plane will be a few subpixels away from the destination after
         * this movement loop, start nudging it towards the exact position for
         * the whole loop. Otherwise, heavily depending on the speed of the plane,
         * it is possible we totally overshoot the target, causing the plane to
         * make a loop, and trying again, and again, and again .. */
        let nudge_towards_target = count.cast_unsigned().wrapping_add(3) > dist;

        if v.turn_counter() != 0 {
            v.set_turn_counter(v.turn_counter() - 1);
        }

        loop {
            'body: {
                let gp_x;
                let gp_y;
                let gp_new_tile;

                if nudge_towards_target || amd.flags.test(AirportMovingDataFlag::LAND) {
                    /* move vehicle one pixel towards target */
                    let target_x = x + i32::from(amd.x);
                    let target_y = y + i32::from(amd.y);
                    gp_x = if b.x_pos() != target_x {
                        b.x_pos() + if target_x > b.x_pos() { 1 } else { -1 }
                    } else {
                        b.x_pos()
                    };
                    gp_y = if b.y_pos() != target_y {
                        b.y_pos() + if target_y > b.y_pos() { 1 } else { -1 }
                    } else {
                        b.y_pos()
                    };

                    /* Oilrigs must keep v->tile as st->airport.tile, since the landing pad is in a non-airport tile */
                    gp_new_tile = if self.airport_type(st) == AirportTypes::AT_OILRIG {
                        self.airport_tile(st)
                    } else {
                        self.tile_virt_xy(gp_x, gp_y)
                    };
                } else {
                    /* Turn. Do it slowly if in the air. */
                    let newdir =
                        self.get_direction_towards(v, x + i32::from(amd.x), y + i32::from(amd.y));
                    if newdir != b.direction() {
                        if amd.flags.test(AirportMovingDataFlag::SLOW_TURN)
                            && v.number_consecutive_turns() < 8
                            && b.subtype() == AircraftSubType::AIR_AIRCRAFT.to_underlying()
                        {
                            if v.turn_counter() == 0 || newdir == v.last_direction() {
                                if newdir == v.last_direction() {
                                    v.set_number_consecutive_turns(0);
                                } else {
                                    v.set_number_consecutive_turns(
                                        v.number_consecutive_turns().wrapping_add(1),
                                    );
                                }
                                v.set_turn_counter(2_u8.wrapping_mul(self.plane_speed()));
                                v.set_last_direction(b.direction());
                                b.set_direction(newdir);
                            }

                            /* Move vehicle. */
                            let gp = self.new_vehicle_pos(v);
                            gp_x = gp.x;
                            gp_y = gp.y;
                            gp_new_tile = gp.new_tile;
                        } else {
                            b.set_cur_speed(b.cur_speed() >> 1);
                            b.set_direction(newdir);

                            /* When leaving a terminal an aircraft often goes to a position
                             * directly in front of it. If it would move while turning it
                             * would need an two extra turns to end up at the correct position.
                             * To make it easier just disallow all moving while turning as
                             * long as an aircraft is on the ground. */
                            gp_x = b.x_pos();
                            gp_y = b.y_pos();
                            gp_new_tile = b.tile();
                        }
                    } else {
                        v.set_number_consecutive_turns(0);
                        /* Move vehicle. */
                        let gp = self.new_vehicle_pos(v);
                        gp_x = gp.x;
                        gp_y = gp.y;
                        gp_new_tile = gp.new_tile;
                    }
                }

                b.set_tile(gp_new_tile);
                /* If vehicle is in the air, use tile coordinate 0. */
                if amd.flags.any(&[
                    AirportMovingDataFlag::TAKEOFF,
                    AirportMovingDataFlag::SLOW_TURN,
                    AirportMovingDataFlag::LAND,
                ]) {
                    b.set_tile(TileIndex::from_base(0));
                }

                /* Adjust Z for land or takeoff? */
                let mut z = b.z_pos();

                if amd.flags.test(AirportMovingDataFlag::TAKEOFF) {
                    z = self.aircraft_flight_level(v, true);
                } else if amd.flags.test(AirportMovingDataFlag::HOLD) {
                    /* Let the plane drop from normal flight altitude to holding pattern altitude */
                    if z > self.get_aircraft_hold_max_altitude(b) {
                        z -= 1;
                    }
                } else if amd.flags.all(&[
                    AirportMovingDataFlag::SLOW_TURN,
                    AirportMovingDataFlag::NO_SPEED_CLAMP,
                ]) {
                    z = self.aircraft_flight_level(v, false);
                }

                /* NewGRF airports (like a rotated intercontinental from OpenGFX+Airports) can be non-rectangular
                 * and their primary (north-most) tile does not have to be part of the airport.
                 * As such, the height of the primary tile can be different from the rest of the airport.
                 * Given we are landing/breaking, and as such are not a helicopter, we know that there has to be a hangar.
                 * We also know that the airport itself has to be completely flat (otherwise it is not a valid airport).
                 * Therefore, use the height of this hangar to calculate our z-value. */
                let mut airport_z = b.z_pos();
                if amd
                    .flags
                    .any(&[AirportMovingDataFlag::LAND, AirportMovingDataFlag::BRAKE])
                    && !st.is_null()
                {
                    /* HasHangar() runs only where the native build asserts. */
                    self.map.assert_with(|| Self::airport_has_hangar(st));
                    let runtime = crate::newgrf_airport::runtime();
                    let hangar_tile = TileIndex::from_base(Self::call(|| {
                        (runtime.hangar_tile)(st.cast(), 0, Self::airport_spec(st))
                    }));
                    airport_z = self.map.tile_max_pixel_z(hangar_tile) + 1; // To avoid clashing with the shadow
                }

                if amd.flags.test(AirportMovingDataFlag::LAND) {
                    if self.airport_blocks(st).test(AirportBlock::ZEPPELINER) {
                        /* Zeppeliner blocked the runway, abort landing */
                        v.set_state(AirportMovementStates::FLYING.to_underlying());
                        self.update_aircraft_cache(v, false);
                        let z = self.aircraft_flight_level(v, false);
                        self.set_aircraft_position(v, gp_x, gp_y, z);
                        v.set_pos(v.previous_pos());
                        break 'body;
                    }

                    if self.airport_tile(st) == TileIndex::INVALID {
                        /* Airport has been removed, abort the landing procedure */
                        v.set_state(AirportMovementStates::FLYING.to_underlying());
                        self.update_aircraft_cache(v, false);
                        self.aircraft_next_airport_pos_and_order(v);
                        /* get aircraft back on running altitude */
                        let z = self.aircraft_flight_level(v, false);
                        self.set_aircraft_position(v, gp_x, gp_y, z);
                        break 'body;
                    }

                    /* We're not flying below our destination, right? */
                    self.check(airport_z <= z);
                    let t = 1_u32.max(dist.wrapping_sub(4)).cast_signed();
                    let delta = z - airport_z;

                    /* Only start lowering when we're sufficiently close for a 1:1 glide */
                    if delta >= t {
                        z = z
                            .cast_unsigned()
                            .wrapping_sub(crate::math::ceil_div(
                                (z - airport_z).cast_unsigned(),
                                t.cast_unsigned(),
                            ))
                            .cast_signed();
                    }
                    if z < airport_z {
                        z = airport_z;
                    }
                }

                /* We've landed. Decrease speed when we're reaching end of runway. */
                if amd.flags.test(AirportMovingDataFlag::BRAKE) {
                    if z > airport_z {
                        z -= 1;
                    } else if z < airport_z {
                        z += 1;
                    }
                }

                self.set_aircraft_position(v, gp_x, gp_y, z);
            }
            count -= 1;
            if count == 0 {
                break;
            }
        }
        false
    }

    /// Original `HandleCrashedAircraft`: handle crashed aircraft `v`.
    fn handle_crashed_aircraft(&self, v: Vehicle) -> bool {
        let b = v.base();
        v.set_crashed_counter(v.crashed_counter().wrapping_add(3));

        let st = self.get_target_airport_if_valid(v);

        /* make aircraft crash down to the ground */
        if v.crashed_counter() < 500 && st.is_null() && v.crashed_counter().is_multiple_of(3) {
            let (max_x, max_y) = self.map_max_xy();
            let z = self.get_slope_pixel_z(
                self.clamp(b.x_pos(), 0, max_x),
                self.clamp(b.y_pos(), 0, max_y),
            );
            b.set_z_pos(b.z_pos() - 1);
            if b.z_pos() <= z {
                v.set_crashed_counter(500);
                b.set_z_pos(z + 1);
            } else {
                v.set_crashed_counter(0);
            }
            self.set_aircraft_position(v, b.x_pos(), b.y_pos(), b.z_pos());
        }

        if v.crashed_counter() < 650 {
            let mut r = 0;
            if crate::random_func::chance16r(self.ss, 1, 32, &mut r) {
                const DELTA: [DirDiff; 4] = [
                    DirDiff::DIRDIFF_45LEFT,
                    DirDiff::DIRDIFF_SAME,
                    DirDiff::DIRDIFF_SAME,
                    DirDiff::DIRDIFF_45RIGHT,
                ];

                b.set_direction(change_dir(
                    b.direction(),
                    DELTA[gb(r, 16, 2) as usize],
                    |c| {
                        self.check(c);
                    },
                ));
                self.set_aircraft_position(v, b.x_pos(), b.y_pos(), b.z_pos());
                r = self.random();
                Self::create_effect_vehicle_rel(
                    v,
                    gb(r, 0, 4).wrapping_sub(4).cast_signed(),
                    gb(r, 4, 4).wrapping_sub(4).cast_signed(),
                    gb(r, 8, 4).cast_signed(),
                    EffectVehicleType::EV_EXPLOSION_SMALL,
                );
            }
        } else if v.crashed_counter() >= 10000 {
            /*  remove rubble of crashed airplane */

            /* clear runway-in on all airports, set by crashing plane
             * small airports use AIRPORT_BUSY, city airports use AirportBlock::RunwayInOut, etc.
             * but they all share the same number */
            if !st.is_null() {
                // The three resets of the one mask are its reset of their union.
                // SAFETY: The crashed aircraft's non-null target airport handle (a live station,
                // or the probe's), whose mask nothing else touches during the update.
                unsafe {
                    self.airport_blocks_reset(
                        st,
                        *AirportBlocks::from_element(AirportBlock::RUNWAY_IN)
                            .set(AirportBlocks::from_element(AirportBlock::RUNWAY_IN_OUT)) // commuter airport
                            .set(AirportBlocks::from_element(AirportBlock::RUNWAY_IN2)), // intercontinental
                    );
                }
            }

            Self::call(|| (self.vs.destroy)(b));

            return false;
        }

        true
    }

    /// Original `HandleAircraftSmoke`: handle smoke of broken aircraft. `mode` is whether
    /// this is the non-first call for this vehicle in this tick.
    #[allow(
        clippy::verbose_bit_mask,
        reason = "HandleAircraftSmoke's (tick_counter & 0x0F) == 0"
    )]
    fn handle_aircraft_smoke(v: Vehicle, mode: bool) {
        const SMOKE_POS: [(i8, i8); 8] = [
            (5, 5),
            (6, 0),
            (5, -5),
            (0, -6),
            (-5, -5),
            (-6, 0),
            (-5, 5),
            (0, 6),
        ];

        let b = v.base();
        if !vehstatus_test(b, VehState::AircraftBroken) {
            return;
        }

        /* Stop smoking when landed */
        if b.cur_speed() < 10 {
            vehstatus_assign(b, VehState::AircraftBroken, false);
            b.set_breakdown_ctr(0);
            return;
        }

        /* Spawn effect et most once per Tick, i.e. !mode */
        if !mode && b.tick_counter() & 0x0F == 0 {
            let (x, y) = SMOKE_POS[usize::from(b.direction().to_underlying())];
            Self::create_effect_vehicle_rel(
                v,
                i32::from(x),
                i32::from(y),
                2,
                EffectVehicleType::EV_BREAKDOWN_SMOKE_AIRCRAFT,
            );
        }
    }

    /// Original `HandleMissingAircraftOrders`.
    fn handle_missing_aircraft_orders(&self, v: Vehicle) {
        /*
         * We do not have an order. This can be divided into two cases:
         * 1) we are heading to an invalid station. In this case we must
         *    find another airport to go to. If there is nowhere to go,
         *    we will destroy the aircraft as it otherwise will enter
         *    the holding pattern for the first airport, which can cause
         *    the plane to go into an undefined state when building an
         *    airport with the same StationID.
         * 2) we are (still) heading to a (still) valid airport, then we
         *    can continue going there. This can happen when you are
         *    changing the aircraft's orders while in-flight or in for
         *    example a depot. However, when we have a current order to
         *    go to a depot, we have to keep that order so the aircraft
         *    actually stops.
         */
        let st = self.get_target_airport_if_valid(v);
        if st.is_null() {
            /* DepotCommandFlag{} is the flag DepotCommandFlag::Service. */
            let failed = self.send_to_depot(
                v,
                DepotCommandFlags::from_element(DepotCommandFlag::Service),
            );

            if failed {
                self.crash_airplane(v);
            }
        } else if !Self::current_order_is_type(v, OrderType::OT_GOTO_DEPOT) {
            crate::orders::free(v.base());
        }
    }

    /// Original `Aircraft::GetOrderStationLocation`.
    fn get_order_station_location(&self, v: Vehicle) {
        /* Orders are changed in flight, ensure going to the right station. */
        if v.state() == AirportMovementStates::FLYING.to_underlying() {
            self.aircraft_next_airport_pos_and_order(v);
        }

        /* Aircraft do not use dest-tile */
    }

    /// Original `Aircraft::Crash`.
    fn crash(&self, v: Vehicle, flooded: bool) -> u32 {
        let victims =
            Self::call(|| unsafe { (self.leaves.vehicle_crash)(v, flooded) }).wrapping_add(2); // pilots
        v.set_crashed_counter(if flooded { 9000 } else { 0 }); // max 10000, disappear pretty fast when flooded

        victims
    }

    /// Original `CrashAirplane`: bring the aircraft in a crashed state, create the
    /// explosion animation, and create a news item about the crash.
    fn crash_airplane(&self, v: Vehicle) {
        let b = v.base();
        Self::create_effect_vehicle_rel(v, 4, 4, 8, EffectVehicleType::EV_EXPLOSION_LARGE);

        let victims = self.crash(v, false);

        Self::call(|| unsafe { (self.leaves.truncate_cargo)(b) });
        Self::call(|| unsafe { (self.leaves.truncate_cargo)(next_part(b)) });
        let st = self.get_target_airport_if_valid(v);
        let vt = self.map.tile_virt_xy_clamped_to_map(b.x_pos(), b.y_pos());

        let station = if st.is_null() {
            StationID::INVALID
        } else {
            v.targetairport()
        };
        let headline = if st.is_null() {
            get_encoded_string(
                STR_NEWS_PLANE_CRASH_OUT_OF_FUEL,
                &[Integer(u64::from(victims))],
            )
        } else {
            get_encoded_string(
                STR_NEWS_AIRCRAFT_CRASH,
                &[
                    Integer(u64::from(victims)),
                    Integer(u64::from(station.base())),
                ],
            )
        };

        let owner = b.owner();
        let crash_reason = if st.is_null() {
            CrashReason::CRASH_AIRCRAFT_NO_AIRPORT
        } else {
            CrashReason::CRASH_PLANE_LANDING
        };
        let event = || ScriptEvent::vehicle_crashed(v.index(), vt, crash_reason, victims, owner);
        Self::call(|| crate::ai::new_event(owner, &event()));
        Self::call(|| crate::game::new_event(&event()));

        let mut newstype = NewsType::Accident;
        if owner != Self::call(|| (self.ss.local_company)()) {
            newstype = NewsType::AccidentOther;
        }

        Self::call(|| add_tile_news_item(&headline, newstype, vt, station));

        crate::station::spatial::modify_station_rating_around(self.ss, vt, b.owner(), -160, 30);
        if Self::call(|| (self.ss.disaster_sound)()) {
            Self::call(|| {
                self.vs
                    .snd_play_vehicle_fx(SoundID::from(SoundFx::SND_12_EXPLOSION), v.base());
            });
        }
    }

    /// Original `MaybeCrashAirplane`: decide whether aircraft `v` should crash.
    fn maybe_crash_airplane(&self, v: Vehicle) {
        let st = Self::station_get(v.targetairport());

        let prob: u32 = if self
            .fta_flags(Self::airport_get_fta(st))
            .test(AirportFTAClassFlag::SHORT_STRIP)
            && self.engine_subtype(v) & AircraftSubTypeBits::AIR_FAST.to_underlying() != 0
            && !Self::call(|| (self.ss.no_jetcrash)())
        {
            3276
        } else {
            let plane_crashes = Self::call(|| (self.ss.plane_crashes)());
            if plane_crashes == 0 {
                return;
            }
            0x4000_u32.wrapping_shl(u32::from(plane_crashes)) / 1500
        };

        if gb(self.random(), 0, 22) > prob {
            return;
        }

        /* Crash the airplane. Remove all goods stored at the station. */
        let base = st.cast_mut().cast::<crate::station::BaseStation>();
        let owner = Self::call(|| (crate::newgrf_station::stations(self.ss).owner)(base));
        let resolver = crate::newgrf_station::services();
        for cargo in 0..crate::cargo_type::CargoType::NUM_CARGO.base() {
            let cargo = crate::cargo_type::CargoType::from_base(cargo);
            // SAFETY: The live station's goods entry, written with no call between.
            let ge = unsafe { crate::station_service::goods(owner, cargo) };
            crate::raw_field::write_field!(ge, rating, 1);
            let list = Self::call(|| (resolver.cargo_owner)(base, cargo.base()));
            if !list.is_null() {
                // SAFETY: The goods entry's live list and the immutable storage table.
                unsafe {
                    crate::cargo_storage::StationCargoList::truncate(
                        list.cast_mut(),
                        &*resolver.cargo,
                        u32::MAX,
                        None,
                    );
                }
            }
        }

        self.crash_airplane(v);
    }

    /// Original `AircraftEntersTerminal`: aircraft arrives at a terminal. If it is the
    /// first aircraft, throw a party. Start loading cargo.
    fn aircraft_enters_terminal(&self, v: Vehicle) {
        if Self::current_order_is_type(v, OrderType::OT_GOTO_DEPOT) {
            return;
        }

        let st = v.targetairport();
        let station = Self::station_get(st).cast_mut();
        v.base().set_last_station_visited(st);

        let had_vehicle_of_type =
            Self::call(|| (self.ss.station_had_vehicle_of_type_field)(station));
        /* Check if station was ever visited before */
        // SAFETY: The field of the live station `Station::Get` resolved, read and written
        // with no call between that could delete it.
        if StationHadVehicleOfType::from_underlying(unsafe { *had_vehicle_of_type })
            & StationHadVehicleOfType::HVOT_AIRCRAFT
            == StationHadVehicleOfType::HVOT_NONE
        {
            unsafe {
                *had_vehicle_of_type =
                    (StationHadVehicleOfType::from_underlying(*had_vehicle_of_type)
                        | StationHadVehicleOfType::HVOT_AIRCRAFT)
                        .to_underlying();
            };
            /* show newsitem of celebrating citizens */
            let owner = v.base().owner();
            let local = owner == Self::call(|| (self.ss.local_company)());
            Self::call(|| {
                add_vehicle_news_item(
                    &get_encoded_string(
                        STR_NEWS_FIRST_AIRCRAFT_ARRIVAL,
                        &[Integer(u64::from(st.base()))],
                    ),
                    if local {
                        NewsType::ArrivalCompany
                    } else {
                        NewsType::ArrivalOther
                    },
                    v.index(),
                    st,
                );
            });
            Self::call(|| {
                crate::ai::new_event(owner, &ScriptEvent::station_first_vehicle(st, v.index()));
            });
            Self::call(|| {
                crate::game::new_event(&ScriptEvent::station_first_vehicle(st, v.index()));
            });
        }

        crate::vehicle::visits::begin_loading(v.base(), self.vs.visits());
    }

    /// Original `AircraftLandAirplane`: aircraft touched down at the landing strip.
    fn aircraft_land_airplane(&self, v: Vehicle) {
        let st = Self::station_get(v.targetairport());

        let b = v.base();
        let vt = self.tile_virt_xy(b.x_pos(), b.y_pos());

        self.update_delta_xy(v);

        crate::newgrf_airport::trigger_airport_tile_animation(
            st.cast_mut().cast(),
            vt,
            AirportAnimationTrigger::AirplaneTouchdown,
        );

        if !self.vehicle_sound(v, VehicleSoundEvent::VSE_TOUCHDOWN) {
            Self::call(|| {
                self.vs
                    .snd_play_vehicle_fx(SoundID::from(SoundFx::SND_17_SKID_PLANE), v.base());
            });
        }
    }

    /// Original `AircraftNextAirportPos_and_Order`: set the right pos when heading to
    /// other airports after takeoff.
    fn aircraft_next_airport_pos_and_order(&self, v: Vehicle) {
        if Self::current_order_is_type(v, OrderType::OT_GOTO_STATION)
            || Self::current_order_is_type(v, OrderType::OT_GOTO_DEPOT)
        {
            v.set_targetairport(Self::order_destination(v));
        }

        let st = self.get_target_airport_if_valid(v);
        let apc = if st.is_null() {
            crate::airport::get_airport(
                crate::airport::AirportTypes::AT_DUMMY.to_underlying(),
                crate::newgrf_airport::runtime(),
            )
        } else {
            Self::airport_get_fta(st)
        };
        let rotation = if st.is_null() {
            Direction::DIR_N
        } else {
            self.airport_rotation(st)
        };
        let pos = self.aircraft_get_entry_point(v, apc, rotation);
        v.set_previous_pos(pos);
        v.set_pos(pos);
    }

    /// Original `AircraftLeaveHangar`: aircraft is about to leave the hangar. This is
    /// called in `AfterLoadGame` for old savegames, so it relies on no data being valid,
    /// especially not on the vehicle being on the ground inside a depot.
    fn aircraft_leave_hangar(&self, v: Vehicle, exit_dir: Direction) {
        let b = v.base();
        b.set_cur_speed(0);
        b.set_subspeed(0);
        b.set_progress(0);
        b.set_direction(exit_dir);
        vehstatus_assign(b, VehState::Hidden, false);
        {
            let u = next_part(b);
            vehstatus_assign(u, VehState::Hidden, false);

            /* Rotor blades */
            if let Some(u) = u.next() {
                vehstatus_assign(u, VehState::Hidden, false);
                u.set_cur_speed(80);
            }
        }

        self.service_in_depot(v);
        crate::orders::leave_unbunching_depot(b, self.vs.orders());
        self.set_aircraft_position(v, b.x_pos(), b.y_pos(), b.z_pos());
        Self::call(|| {
            invalidate_window_data(
                WindowClass::WC_VEHICLE_DEPOT,
                WindowNumber::from(b.tile()),
                0,
                false,
            );
        });
        Self::call(|| set_window_classes_dirty(WindowClass::WC_AIRCRAFT_LIST));
    }

    /* AIRCRAFT MOVEMENT SCHEME */

    /// Original `AircraftEventHandler_EnterTerminal`.
    fn aircraft_event_handler_enter_terminal(&self, v: Vehicle, apc: *const c_void) {
        self.aircraft_enters_terminal(v);
        v.set_state(self.heading(self.layout(apc, v.pos())));
    }

    /// Original `AircraftEventHandler_EnterHangar`: aircraft arrived in an airport hangar.
    fn aircraft_event_handler_enter_hangar(&self, v: Vehicle, apc: *const c_void) {
        Self::call(|| self.vs.enter_depot(v.base()));
        v.set_state(self.heading(self.layout(apc, v.pos())));
    }

    /// Original `AircraftEventHandler_InHangar`: handle aircraft movement/decision making
    /// in an airport hangar.
    fn aircraft_event_handler_in_hangar(&self, v: Vehicle, apc: *const c_void) {
        /* if we just arrived, execute EnterHangar first */
        if v.previous_pos() != v.pos() {
            self.aircraft_event_handler_enter_hangar(v, apc);
            return;
        }

        /* if we were sent to the depot, stay there */
        if Self::current_order_is_type(v, OrderType::OT_GOTO_DEPOT)
            && vehstatus_test(v.base(), VehState::Stopped)
        {
            crate::orders::free(v.base());
            return;
        }

        /* Check if we should wait here for unbunching. */
        if crate::vehicle::is_waiting_for_unbunching(v.base(), self.vs.orders(), || {
            is_in_depot(v.base())
        }) {
            return;
        }

        if !Self::current_order_is_type(v, OrderType::OT_GOTO_STATION)
            && !Self::current_order_is_type(v, OrderType::OT_GOTO_DEPOT)
        {
            return;
        }

        /* We are leaving a hangar, but have to go to the exact same one; re-enter */
        if Self::current_order_is_type(v, OrderType::OT_GOTO_DEPOT)
            && Self::order_destination(v) == v.targetairport()
        {
            Self::call(|| self.vs.enter_depot(v.base()));
            return;
        }

        /* if the block of the next position is busy, stay put */
        if self.airport_has_block(v, self.layout(apc, v.pos()), apc) {
            return;
        }

        /* We are already at the target airport, we need to find a terminal */
        if Self::order_destination(v) == v.targetairport() {
            /* FindFreeTerminal:
             * 1. Find a free terminal, 2. Occupy it, 3. Set the vehicle's state to that terminal */
            if v.base().subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying() {
                if !self.airport_find_free_helipad(v, apc) {
                    return; // helicopter
                }
            } else if !self.airport_find_free_terminal(v, apc) {
                return; // airplane
            }
        } else {
            // Else prepare for launch.
            /* airplane goto state takeoff, helicopter to helitakeoff */
            v.set_state(
                if v.base().subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying() {
                    AirportMovementStates::HELITAKEOFF.to_underlying()
                } else {
                    AirportMovementStates::TAKEOFF.to_underlying()
                },
            );
        }
        let tile = v.base().tile();
        let st = Self::station_get(self.map.get_station_index(tile));
        let exit_dir = Direction::from_underlying(Self::station_call(|| unsafe {
            (self.leaves.hangar_exit)(st, tile.base(), Self::airport_spec(st))
        }));
        self.aircraft_leave_hangar(v, exit_dir);
        self.airport_move(v, apc);
    }

    /// Original `AircraftEventHandler_AtTerminal`: at one of the Airport's Terminals.
    fn aircraft_event_handler_at_terminal(&self, v: Vehicle, apc: *const c_void) {
        /* if we just arrived, execute EnterTerminal first */
        if v.previous_pos() != v.pos() {
            self.aircraft_event_handler_enter_terminal(v, apc);
            /* on an airport with helipads, a helicopter will always land there
             * and get serviced at the same time - setting */
            if Self::call(|| (self.ss.service_at_helipad)())
                && v.base().subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying()
                && self.num_helipads(apc) > 0
            {
                let b = v.base();
                /* an excerpt of ServiceAircraft, without the invisibility stuff */
                Self::call(|| {
                    b.set_date_of_last_service(self.vs, crate::timer_game_common::economy_date());
                });
                Self::call(|| {
                    b.set_date_of_last_service_newgrf(
                        self.vs,
                        crate::timer_game_common::calendar_date(),
                    );
                });
                Self::call(|| b.set_breakdowns_since_last_service(self.vs, 0));
                let reliability = Self::call(|| (self.vs.engine)(b)).reliability();
                Self::call(|| b.set_reliability(self.vs, reliability));
                Self::call(|| {
                    set_window_dirty(
                        WindowClass::WC_VEHICLE_DETAILS,
                        WindowNumber::from(v.index()),
                    );
                });
            }
            return;
        }

        if Self::current_order_is_type(v, OrderType::OT_NOTHING) {
            return;
        }

        /* if the block of the next position is busy, stay put */
        if self.airport_has_block(v, self.layout(apc, v.pos()), apc) {
            return;
        }

        /* airport-road is free. We either have to go to another airport, or to the hangar
         * ---> start moving */

        let mut go_to_hangar = false;
        match Self::order_type(v) {
            OrderType::OT_GOTO_STATION => {} // ready to fly to another airport
            OrderType::OT_GOTO_DEPOT => {
                // visit hangar for servicing, sale, etc.
                go_to_hangar = Self::order_destination(v) == v.targetairport();
            }
            OrderType::OT_CONDITIONAL => {
                /* In case of a conditional order we just have to wait a tick
                 * longer, so the conditional order can actually be processed;
                 * we should not clear the order as that makes us go nowhere. */
                return;
            }
            _ => {
                // orders have been deleted (no orders), goto depot and don't bother us
                crate::orders::free(v.base());
                go_to_hangar = true;
            }
        }

        if go_to_hangar && Self::airport_has_hangar(Self::station_get(v.targetairport())) {
            v.set_state(AirportMovementStates::HANGAR.to_underlying());
        } else {
            /* airplane goto state takeoff, helicopter to helitakeoff */
            v.set_state(
                if v.base().subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying() {
                    AirportMovementStates::HELITAKEOFF.to_underlying()
                } else {
                    AirportMovementStates::TAKEOFF.to_underlying()
                },
            );
        }
        self.airport_move(v, apc);
    }

    /// Original `AircraftEventHandler_General`.
    fn aircraft_event_handler_general(&self) -> ! {
        crate::error_func::fatal_error(
            self.ss,
            "OK, you shouldn't be here, check your Airport Scheme!",
        )
    }

    /// Original `AircraftEventHandler_TakeOff`.
    fn aircraft_event_handler_take_off(&self, v: Vehicle) {
        self.play_aircraft_sound(v); // play takeoffsound for airplanes
        v.set_state(AirportMovementStates::STARTTAKEOFF.to_underlying());
    }

    /// Original `AircraftEventHandler_StartTakeOff`.
    fn aircraft_event_handler_start_take_off(&self, v: Vehicle) {
        v.set_state(AirportMovementStates::ENDTAKEOFF.to_underlying());
        self.update_delta_xy(v);
    }

    /// Original `AircraftEventHandler_EndTakeOff`.
    fn aircraft_event_handler_end_take_off(&self, v: Vehicle) {
        v.set_state(AirportMovementStates::FLYING.to_underlying());
        /* get the next position to go to, differs per airport */
        self.aircraft_next_airport_pos_and_order(v);
    }

    /// Original `AircraftEventHandler_HeliTakeOff`.
    fn aircraft_event_handler_heli_take_off(&self, v: Vehicle) {
        v.set_state(AirportMovementStates::FLYING.to_underlying());
        self.update_delta_xy(v);

        /* get the next position to go to, differs per airport */
        self.aircraft_next_airport_pos_and_order(v);

        /* Send the helicopter to a hangar if needed for replacement */
        if self.needs_automatic_servicing(v) {
            self.send_to_depot(
                v,
                DepotCommandFlags::from_element(DepotCommandFlag::Service),
            );
        }
    }

    /// Original `AircraftEventHandler_Flying`.
    fn aircraft_event_handler_flying(&self, v: Vehicle, apc: *const c_void) {
        let st = Self::station_get(v.targetairport());

        /* Runway busy, not allowed to use this airstation or closed, circle. */
        let owner = self.station_owner(st);
        if Self::can_vehicle_use_station(v, st)
            && (owner == Owner::NONE || owner == v.base().owner())
            && !self.airport_blocks(st).test(AirportBlock::AIRPORT_CLOSED)
        {
            /* {32,FLYING,AirportBlock::Nothing,37}, {32,LANDING,N,33}, {32,HELILANDING,N,41},
             * if it is an airplane, look for LANDING, for helicopter HELILANDING
             * it is possible to choose from multiple landing runways, so loop until a free one is found */
            let landingtype =
                if v.base().subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying() {
                    AirportMovementStates::HELILANDING.to_underlying()
                } else {
                    AirportMovementStates::LANDING.to_underlying()
                };
            let mut current = self.next(self.layout(apc, v.pos()));
            while !current.is_null() {
                if self.heading(current) == landingtype {
                    /* save speed before, since if AirportHasBlock is false, it resets them to 0
                     * we don't want that for plane in air
                     * hack for speed thingy */
                    let tcur_speed = v.base().cur_speed();
                    let tsubspeed = v.base().subspeed();
                    if !self.airport_has_block(v, current, apc) {
                        v.set_state(landingtype); // LANDING / HELILANDING
                        if v.state() == AirportMovementStates::HELILANDING.to_underlying() {
                            let mut flags = v.flags();
                            set_bit8(&mut flags, AirVehicleFlags::VAF_HELI_DIRECT_DESCENT.0);
                            v.set_flags(flags);
                        }
                        /* it's a bit dirty, but I need to set position to next position, otherwise
                         * if there are multiple runways, plane won't know which one it took (because
                         * they all have heading LANDING). And also occupy that block! */
                        v.set_pos(self.next_position(current));
                        let blocks = self.blocks(self.layout(apc, v.pos()));
                        // SAFETY: `st` is the handle the controller resolved for its
                        // airport (a live station, or the probe's handle), whose mask
                        // nothing else touches during the update.
                        unsafe { self.airport_blocks_set(st, blocks) };
                        return;
                    }
                    v.base().set_cur_speed(tcur_speed);
                    v.base().set_subspeed(tsubspeed);
                }
                current = self.next(current);
            }
        }
        v.set_state(AirportMovementStates::FLYING.to_underlying());
        v.set_pos(self.next_position(self.layout(apc, v.pos())));
    }

    /// Original `AircraftEventHandler_Landing`.
    fn aircraft_event_handler_landing(&self, v: Vehicle) {
        v.set_state(AirportMovementStates::ENDLANDING.to_underlying());
        self.aircraft_land_airplane(v); // maybe crash airplane

        /* check if the aircraft needs to be replaced or renewed and send it to a hangar if needed */
        if self.needs_automatic_servicing(v) {
            self.send_to_depot(
                v,
                DepotCommandFlags::from_element(DepotCommandFlag::Service),
            );
        }
    }

    /// Original `AircraftEventHandler_HeliLanding`.
    fn aircraft_event_handler_heli_landing(&self, v: Vehicle) {
        v.set_state(AirportMovementStates::HELIENDLANDING.to_underlying());
        self.update_delta_xy(v);
    }

    /// Original `AircraftEventHandler_EndLanding`.
    fn aircraft_event_handler_end_landing(&self, v: Vehicle, apc: *const c_void) {
        /* next block busy, don't do a thing, just wait */
        if self.airport_has_block(v, self.layout(apc, v.pos()), apc) {
            return;
        }

        /* if going to terminal (OT_GOTO_STATION) choose one
         * 1. in case all terminals are busy AirportFindFreeTerminal() returns false or
         * 2. not going for terminal (but depot, no order),
         * --> get out of the way to the hangar. */
        if Self::current_order_is_type(v, OrderType::OT_GOTO_STATION)
            && self.airport_find_free_terminal(v, apc)
        {
            return;
        }
        v.set_state(AirportMovementStates::HANGAR.to_underlying());
    }

    /// Original `AircraftEventHandler_HeliEndLanding`.
    fn aircraft_event_handler_heli_end_landing(&self, v: Vehicle, apc: *const c_void) {
        /*  next block busy, don't do a thing, just wait */
        if self.airport_has_block(v, self.layout(apc, v.pos()), apc) {
            return;
        }

        /* if going to helipad (OT_GOTO_STATION) choose one. If airport doesn't have helipads, choose terminal
         * 1. in case all terminals/helipads are busy (AirportFindFreeHelipad() returns false) or
         * 2. not going for terminal (but depot, no order),
         * --> get out of the way to the hangar IF there are terminals on the airport.
         * --> else TAKEOFF
         * the reason behind this is that if an airport has a terminal, it also has a hangar. Airplanes
         * must go to a hangar. */
        if Self::current_order_is_type(v, OrderType::OT_GOTO_STATION)
            && self.airport_find_free_helipad(v, apc)
        {
            return;
        }
        v.set_state(
            if Self::airport_has_hangar(Self::station_get(v.targetairport())) {
                AirportMovementStates::HANGAR.to_underlying()
            } else {
                AirportMovementStates::HELITAKEOFF.to_underlying()
            },
        );
    }

    /// `_aircraft_state_handlers[v->state](v, apc)`: the handler function for each target
    /// of the aircraft.
    fn aircraft_state_handler(&self, v: Vehicle, apc: *const c_void) {
        match AirportMovementStates::from_underlying(v.state()) {
            AirportMovementStates::HANGAR => self.aircraft_event_handler_in_hangar(v, apc),
            AirportMovementStates::TERM1
            | AirportMovementStates::TERM2
            | AirportMovementStates::TERM3
            | AirportMovementStates::TERM4
            | AirportMovementStates::TERM5
            | AirportMovementStates::TERM6
            | AirportMovementStates::HELIPAD1
            | AirportMovementStates::HELIPAD2
            | AirportMovementStates::TERM7
            | AirportMovementStates::TERM8
            | AirportMovementStates::HELIPAD3 => self.aircraft_event_handler_at_terminal(v, apc),
            AirportMovementStates::TAKEOFF => self.aircraft_event_handler_take_off(v),
            AirportMovementStates::STARTTAKEOFF => self.aircraft_event_handler_start_take_off(v),
            AirportMovementStates::ENDTAKEOFF => self.aircraft_event_handler_end_take_off(v),
            AirportMovementStates::HELITAKEOFF => self.aircraft_event_handler_heli_take_off(v),
            AirportMovementStates::FLYING => self.aircraft_event_handler_flying(v, apc),
            AirportMovementStates::LANDING => self.aircraft_event_handler_landing(v),
            AirportMovementStates::ENDLANDING => self.aircraft_event_handler_end_landing(v, apc),
            AirportMovementStates::HELILANDING => self.aircraft_event_handler_heli_landing(v),
            AirportMovementStates::HELIENDLANDING => {
                self.aircraft_event_handler_heli_end_landing(v, apc);
            }
            /* TO_ALL, the table's first entry. */
            _ => self.aircraft_event_handler_general(),
        }
    }

    /// Original `AirportClearBlock`.
    fn airport_clear_block(&self, v: Vehicle, apc: *const c_void) {
        let previous_blocks = self.blocks(self.layout(apc, v.previous_pos()));
        /* we have left the previous block, and entered the new one. Free the previous block */
        if previous_blocks != self.blocks(self.layout(apc, v.pos())) {
            let st = Self::station_get(v.targetairport());

            if self.airport_blocks(st).test(AirportBlock::ZEPPELINER)
                && previous_blocks == AirportBlocks::from_element(AirportBlock::RUNWAY_IN)
            {
                return;
            }

            // SAFETY: `st` is the handle the controller resolved for its airport (a live
            // station, or the probe's handle), whose mask nothing else touches during the
            // update.
            unsafe { self.airport_blocks_reset(st, previous_blocks) };
        }
    }

    /// Original `AirportGoToNextPosition`.
    fn airport_go_to_next_position(&self, v: Vehicle) {
        /* if aircraft is not in position, wait until it is */
        if !self.aircraft_controller(v) {
            return;
        }

        let apc = Self::airport_get_fta(Self::station_get(v.targetairport()));

        self.airport_clear_block(v, apc);
        self.airport_move(v, apc); // move aircraft to next position
    }

    /// Original `AirportMove`: gets pos from vehicle and next orders.
    fn airport_move(&self, v: Vehicle, apc: *const c_void) -> bool {
        /* error handling */
        let nofelements = self.nofelements(apc);
        if v.pos() >= nofelements {
            crate::debug::debug!(
                misc,
                0,
                "[Ap] position {} is not valid for current airport. Max position is {}",
                v.pos(),
                i32::from(nofelements) - 1
            );
            self.check(v.pos() < nofelements);
        }

        let mut current = self.layout(apc, v.pos());
        /* we have arrived in an important state (eg terminal, hangar, etc.) */
        if self.heading(current) == v.state() {
            let prev_pos = v.pos(); // location could be changed in state, so save it before-hand
            let prev_state = v.state();
            self.aircraft_state_handler(v, apc);
            if v.state() != AirportMovementStates::FLYING.to_underlying() {
                v.set_previous_pos(prev_pos);
            }
            if v.state() != prev_state || v.pos() != prev_pos {
                self.update_aircraft_cache(v, false);
            }
            return true;
        }

        v.set_previous_pos(v.pos()); // save previous location

        /* there is only one choice to move to */
        if self.next(current).is_null() {
            if self.airport_set_blocks(v, current, apc) {
                v.set_pos(self.next_position(current));
                self.update_aircraft_cache(v, false);
            } // move to next position
            return false;
        }

        /* there are more choices to choose from, choose the one that
         * matches our heading */
        loop {
            let heading = self.heading(current);
            if v.state() == heading || heading == AirportMovementStates::TO_ALL.to_underlying() {
                if self.airport_set_blocks(v, current, apc) {
                    v.set_pos(self.next_position(current));
                    self.update_aircraft_cache(v, false);
                } // move to next position
                return false;
            }
            current = self.next(current);
            if current.is_null() {
                break;
            }
        }

        crate::debug::debug!(
            misc,
            0,
            "[Ap] cannot move further on Airport! (pos {} state {}) for vehicle {}",
            v.pos(),
            v.state(),
            v.index().base()
        );
        crate::services_assert::not_reached()
    }

    /// Original `AirportHasBlock`: returns true if the road ahead is busy, eg. you must
    /// wait before proceeding.
    fn airport_has_block(
        &self,
        v: Vehicle,
        current_pos: *const c_void,
        apc: *const c_void,
    ) -> bool {
        let reference = self.layout(apc, v.pos());
        let next = self.layout(apc, self.next_position(current_pos));

        /* same block, then of course we can move */
        let next_blocks = self.blocks(next);
        if self.blocks(self.layout(apc, self.position(current_pos))) != next_blocks {
            let st = Self::station_get(v.targetairport());
            let mut blocks = next_blocks;

            /* check additional possible extra blocks */
            if current_pos != reference {
                let current_blocks = self.blocks(current_pos);
                if current_blocks != AirportBlocks::from_element(AirportBlock::NOTHING) {
                    blocks.set(current_blocks);
                }
            }

            if self.airport_blocks(st).any(blocks) {
                v.base().set_cur_speed(0);
                v.base().set_subspeed(0);
                return true;
            }
        }
        false
    }

    /// Original `AirportSetBlocks`: "reserve" a block for the plane. Returns true on
    /// success. Eg, next block was free and we have occupied it.
    fn airport_set_blocks(
        &self,
        v: Vehicle,
        current_pos: *const c_void,
        apc: *const c_void,
    ) -> bool {
        let next = self.layout(apc, self.next_position(current_pos));
        let reference = self.layout(apc, v.pos());

        /* if the next position is in another block, check it and wait until it is free */
        let next_blocks = self.blocks(next);
        if !self
            .blocks(self.layout(apc, self.position(current_pos)))
            .all(next_blocks)
        {
            let mut blocks = next_blocks;
            /* search for all all elements in the list with the same state, and blocks != N
             * this means more blocks should be checked/set */
            let mut current = current_pos;
            if current == reference {
                current = self.next(current);
            }
            let current_pos_heading = self.heading(current_pos);
            while !current.is_null() {
                if self.heading(current) == current_pos_heading {
                    let current_blocks = self.blocks(current);
                    if current_blocks.is_any() {
                        blocks.set(current_blocks);
                        break;
                    }
                }
                current = self.next(current);
            }

            /* if the block to be checked is in the next position, then exclude that from
             * checking, because it has been set by the airplane before */
            if self.blocks(current_pos) == next_blocks {
                blocks.flip(next_blocks);
            }

            let st = Self::station_get(v.targetairport());
            if self.airport_blocks(st).any(blocks) {
                v.base().set_cur_speed(0);
                v.base().set_subspeed(0);
                return false;
            }

            if next_blocks != AirportBlocks::from_element(AirportBlock::NOTHING) {
                // SAFETY: `st` is the handle the controller resolved for its airport (a live
                // station, or the probe's handle), whose mask nothing else touches during the
                // update.
                unsafe { self.airport_blocks_set(st, blocks) }; // occupy next block
            }
        }
        true
    }

    /// Original `FreeTerminal`: find a free terminal or helipad, and if available, assign
    /// it. `i` is the first terminal to examine and `last_terminal` the terminal number to
    /// stop examining. Returns whether a terminal or helipad has been found and assigned.
    fn free_terminal(&self, v: Vehicle, mut i: u8, last_terminal: u8) -> bool {
        self.check(usize::from(last_terminal) <= AIRPORT_TERMINAL_MAPPING.len());
        let st = Self::station_get(v.targetairport());
        while i < last_terminal {
            let mapping = &AIRPORT_TERMINAL_MAPPING[usize::from(i)];
            let blocks = AirportBlocks::from_element(mapping.blocks);
            if !self.airport_blocks(st).any(blocks) {
                /* TERMINAL# HELIPAD# */
                v.set_state(mapping.state.to_underlying()); // start moving to that terminal/helipad
                // SAFETY: `st` is the handle the controller resolved for its airport (a live
                // station, or the probe's handle), whose mask nothing else touches during the
                // update.
                unsafe { self.airport_blocks_set(st, blocks) }; // occupy terminal/helipad
                return true;
            }
            i += 1;
        }
        false
    }

    /// Original `GetNumTerminals`: get the number of terminals at the airport.
    fn get_num_terminals(&self, apc: *const c_void) -> u32 {
        let mut num: u32 = 0;

        let mut i = u32::from(self.terminals(apc, 0));
        while i > 0 {
            num = num.wrapping_add(u32::from(self.terminals(apc, i)));
            i -= 1;
        }

        num
    }

    /// Original `AirportFindFreeTerminal`: find a free terminal, and assign it if
    /// available. Returns whether a free terminal was found and assigned.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "FreeTerminal's uint8_t parameters take the uint group bounds"
    )]
    fn airport_find_free_terminal(&self, v: Vehicle, apc: *const c_void) -> bool {
        /* example of more terminalgroups
         * {0,HANGAR,AirportBlock::Nothing,1}, {0,TERMGROUP,AirportBlock::TermGroup1,0}, {0,TERMGROUP,TERM_GROUP2_ENTER_block,1}, {0,0,N,1},
         * Heading TERMGROUP denotes a group. We see 2 groups here:
         * 1. group 0 -- AirportBlock::TermGroup1 (check block)
         * 2. group 1 -- TERM_GROUP2_ENTER_block (check block)
         * First in line is checked first, group 0. If the block (AirportBlock::TermGroup1) is free, it
         * looks at the corresponding terminals of that group. If no free ones are found, other
         * possible groups are checked (in this case group 1, since that is after group 0). If that
         * fails, then attempt fails and plane waits
         */
        if self.terminals(apc, 0) > 1 {
            let st = Self::station_get(v.targetairport());
            let mut temp = self.next(self.layout(apc, v.pos()));

            while !temp.is_null() {
                if self.heading(temp) == AirportMovementStates::TERMGROUP.to_underlying() {
                    if !self.airport_blocks(st).any(self.blocks(temp)) {
                        /* read which group do we want to go to?
                         * (the first free group) */
                        let target_group = u32::from(self.next_position(temp)) + 1;

                        /* at what terminal does the group start?
                         * that means, sum up all terminals of
                         * groups with lower number */
                        let mut group_start: u32 = 0;
                        for i in 1..target_group {
                            group_start += u32::from(self.terminals(apc, i));
                        }

                        let group_end = group_start + u32::from(self.terminals(apc, target_group));
                        if self.free_terminal(v, group_start as u8, group_end as u8) {
                            return true;
                        }
                    }
                } else {
                    /* once the heading isn't 255, we've exhausted the possible blocks.
                     * So we cannot move */
                    return false;
                }
                temp = self.next(temp);
            }
        }

        /* if there is only 1 terminalgroup, all terminals are checked (starting from 0 to max) */
        self.free_terminal(v, 0, self.get_num_terminals(apc) as u8)
    }

    /// Original `AirportFindFreeHelipad`: find a free helipad, and assign it if available.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "FreeTerminal's uint8_t parameters take the uint group bounds"
    )]
    fn airport_find_free_helipad(&self, v: Vehicle, apc: *const c_void) -> bool {
        /* if an airport doesn't have helipads, use terminals */
        let num_helipads = self.num_helipads(apc);
        if num_helipads == 0 {
            return self.airport_find_free_terminal(v, apc);
        }

        /* only 1 helicoptergroup, check all helipads
         * The blocks for helipads start after the last terminal (MAX_TERMINALS) */
        self.free_terminal(
            v,
            MAX_TERMINALS as u8,
            u32::from(num_helipads).wrapping_add(MAX_TERMINALS) as u8,
        )
    }

    /// Original `AircraftHandleDestTooFar`: handle the 'dest too far' flag and the
    /// corresponding news message for aircraft.
    fn aircraft_handle_dest_too_far(&self, v: Vehicle, too_far: bool) {
        let mut flags = v.flags();
        if too_far {
            if !has_bit(flags, AirVehicleFlags::VAF_DEST_TOO_FAR.0) {
                set_bit8(&mut flags, AirVehicleFlags::VAF_DEST_TOO_FAR.0);
                v.set_flags(flags);
                Self::set_start_stop_dirty(v);
                let owner = v.base().owner();
                Self::call(|| {
                    crate::ai::new_event(owner, &ScriptEvent::aircraft_dest_too_far(v.index()));
                });
                if owner == Self::call(|| (self.ss.local_company)()) {
                    /* Post a news message. */
                    Self::call(|| {
                        add_vehicle_advice_news_item(
                            AdviceType::AircraftDestinationTooFar,
                            &get_encoded_string(
                                STR_NEWS_AIRCRAFT_DEST_TOO_FAR,
                                &[Integer(u64::from(v.index().base()))],
                            ),
                            v.index(),
                        );
                    });
                }
            }
            return;
        }

        if has_bit(flags, AirVehicleFlags::VAF_DEST_TOO_FAR.0) {
            /* Not too far anymore, clear flag and message. */
            clr_bit8(&mut flags, AirVehicleFlags::VAF_DEST_TOO_FAR.0);
            v.set_flags(flags);
            Self::set_start_stop_dirty(v);
            Self::call(|| delete_vehicle_news(v.index(), AdviceType::AircraftDestinationTooFar));
        }
    }

    /// Original `AircraftEventHandler`.
    fn aircraft_event_handler(&self, v: Vehicle, r#loop: u32) -> bool {
        let b = v.base();
        if vehstatus_test(b, VehState::Crashed) {
            return self.handle_crashed_aircraft(v);
        }

        if vehstatus_test(b, VehState::Stopped) {
            return true;
        }

        maintenance::handle_breakdown(b, self.vs);

        Self::handle_aircraft_smoke(v, r#loop != 0);
        let orders = Self::call(|| self.vs.orders());
        crate::orders::process_orders(b, orders);
        self.vs.handle_loading(b, r#loop != 0);

        if Self::current_order_is_type(v, OrderType::OT_LOADING)
            || Self::current_order_is_type(v, OrderType::OT_LEAVESTATION)
        {
            return true;
        }

        if v.state() >= AirportMovementStates::ENDTAKEOFF.to_underlying()
            && v.state() <= AirportMovementStates::HELIENDLANDING.to_underlying()
        {
            /* If we are flying, unconditionally clear the 'dest too far' state. */
            self.aircraft_handle_dest_too_far(v, false);
        } else if v.cached_max_range_sqr() != 0 {
            /* Check the distance to the next destination. This code works because the target
             * airport is only updated after take off and not on the ground. */
            let cur_st = self.station_get_if_valid(v.targetairport());
            let next_st = if Self::current_order_is_type(v, OrderType::OT_GOTO_STATION)
                || Self::current_order_is_type(v, OrderType::OT_GOTO_DEPOT)
            {
                self.station_get_if_valid(Self::order_destination(v))
            } else {
                std::ptr::null()
            };

            if !cur_st.is_null()
                && self.airport_tile(cur_st) != TileIndex::INVALID
                && !next_st.is_null()
                && self.airport_tile(next_st) != TileIndex::INVALID
            {
                let dist = self
                    .dims()
                    .distance_square(self.airport_tile(cur_st), self.airport_tile(next_st));
                self.aircraft_handle_dest_too_far(v, dist > v.cached_max_range_sqr());
            }
        }

        if !has_bit(v.flags(), AirVehicleFlags::VAF_DEST_TOO_FAR.0) {
            self.airport_go_to_next_position(v);
        }

        true
    }

    /// Original `Aircraft::Tick`.
    fn tick(&self, v: Vehicle) -> bool {
        let b = v.base();
        if !is_normal_aircraft(b.subtype()) {
            return true;
        }

        crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
        crate::witness::hit(crate::witness::AIRCRAFT_TICKS);

        let mut storage = MaybeUninit::uninit();
        // SAFETY: The scheduler's `Tick` runs in the game loop, serialized by the game-state
        // mutex; the guard drops when this body returns, after an `AircraftEventHandler` that
        // deleted the aircraft, and holds no reference to it.
        let _framerate = unsafe {
            PerformanceAccumulator::new(&mut storage, PerformanceElement::PFE_GL_AIRCRAFT)
        };

        b.set_tick_counter(b.tick_counter().wrapping_add(1));

        if !vehstatus_test(b, VehState::Stopped) {
            b.set_running_ticks(b.running_ticks().wrapping_add(1));
        }

        if b.subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying() {
            self.helicopter_tick_handler(v);
        }

        b.set_current_order_time(b.current_order_time().wrapping_add(1));

        for i in 0..2 {
            /* stop if the aircraft was deleted */
            if !self.aircraft_event_handler(v, i) {
                return false;
            }
        }

        true
    }

    /// Original `GetTargetAirportIfValid`: returns aircraft's target station if
    /// `v->target_airport` is a valid station with airport, null if invalid.
    fn get_target_airport_if_valid(&self, v: Vehicle) -> *const Station {
        target_airport_if_valid(
            || self.check(v.base().vehicle_type() == VehicleType::VEH_AIRCRAFT),
            || self.station_get_if_valid(v.targetairport()),
            |st| self.airport_tile(st),
        )
    }

    /// Original `UpdateAirplanesOnNewStation`: updates the status of the Aircraft heading
    /// or in the station.
    fn update_airplanes_on_new_station(&self, index: StationID) {
        let st = Self::station_get(index);
        /* only 1 station is updated per function call, so it is enough to get entry_point once */
        let ap = Self::airport_get_fta(st);
        let rotation = if self.airport_tile(st) == TileIndex::INVALID {
            Direction::DIR_N
        } else {
            self.airport_rotation(st)
        };

        let mut v = Vehicle::invalid();
        loop {
            v = Self::call(|| unsafe { (self.leaves.next_aircraft)(v.id) });
            if v.handle.is_null() {
                break;
            }
            if !is_normal_aircraft(v.base().subtype()) || v.targetairport() != index {
                continue;
            }
            self.check(v.state() == AirportMovementStates::FLYING.to_underlying());

            /* The aircraft is heading to a hangar, but the new station doesn't have one,
             * or the aircraft can't land on the new station. Cancel current order. */
            if Self::current_order_is_type(v, OrderType::OT_GOTO_DEPOT)
                && !v
                    .base()
                    .current_order()
                    .depot_type()
                    .test(OrderDepotTypeFlag::PartOfOrders)
                && Self::order_destination(v) == index
                && (!Self::airport_has_hangar(st) || !Self::can_vehicle_use_station(v, st))
            {
                crate::orders::make_dummy(v.base());
                Self::set_start_stop_dirty(v);
            }
            let pos = self.aircraft_get_entry_point(v, ap, rotation);
            v.set_previous_pos(pos);
            v.set_pos(pos);
            self.update_aircraft_cache(v, false);
        }

        /* Heliports don't have a hangar. Invalidate all go to hangar orders from all aircraft. */
        if !Self::airport_has_hangar(st) {
            crate::orders::remove_order_from_all_vehicles(
                OrderType::OT_GOTO_DEPOT,
                crate::order_type::DestinationID::from_base(index.base()),
                true,
                self.vs.orders(),
            );
        }
    }

    /// `Station::~Station`'s loop: normal aircraft targeting the station lose their target.
    fn station_removed(&self, index: StationID) {
        let mut a = Vehicle::invalid();
        loop {
            a = Self::call(|| unsafe { (self.leaves.next_aircraft)(a.id) });
            if a.handle.is_null() {
                break;
            }
            if !is_normal_aircraft(a.base().subtype()) {
                continue;
            }
            if a.targetairport() == index {
                a.set_targetairport(StationID::INVALID);
            }
        }
    }

    /// `Vehicle::PreDestructor`'s aircraft branch: release the blocks of the previous and
    /// current position at a valid target airport.
    fn release_aircraft_airport_blocks(&self, a: Vehicle) {
        let st = self.get_target_airport_if_valid(a);
        if !st.is_null() {
            let layout = Self::airport_get_fta(st);
            let mut blocks = self.blocks(self.layout(layout, a.previous_pos()));
            blocks.set(self.blocks(self.layout(layout, a.pos())));
            // SAFETY: `st` is the handle the controller resolved for its airport (a live
            // station, or the probe's handle), whose mask nothing else touches during the
            // update.
            unsafe { self.airport_blocks_reset(st, blocks) };
        }
    }
}

/// `Aircraft::IsInDepot`, which is also an aircraft's `Vehicle::IsChainInDepot`.
pub(crate) fn is_in_depot(v: VehicleRef) -> bool {
    crate::services_assert::assert_with(|| is_primary_vehicle(v.subtype()));
    vehstatus_test(v, VehState::Hidden)
        && crate::station_map::is_hangar_tile(v.tile(), crate::newgrf_airport::runtime())
}

/// `Aircraft::IsPrimaryVehicle`.
pub(crate) const fn is_primary_vehicle(subtype: u8) -> bool {
    is_normal_aircraft(subtype)
}

/// `Aircraft::IsNormalAircraft`: check if the aircraft type is a normal flying device;
/// eg not a rotor or a shadow. Returns true if the aircraft is a helicopter/airplane and
/// false if it is a shadow or a rotor.
pub(crate) const fn is_normal_aircraft(subtype: u8) -> bool {
    /* To be fully correct the commented out functionality is the proper one,
     * but since value can only be 0 or 2, it is sufficient to only check <= 2
     * return (this->subtype == AIR_HELICOPTER) || (this->subtype == AIR_AIRCRAFT); */
    subtype <= AircraftSubType::AIR_AIRCRAFT.to_underlying()
}

/// `GetTargetAirportIfValid` of the live aircraft `v`, for callers outside the controller:
/// returns the aircraft's target station if `v->targetairport` is a valid station with an
/// airport, null if invalid. The controller's method counts each leaf call for its witness.
#[allow(
    unsafe_code,
    reason = "a field-sized load of the live aircraft's state and its leaves"
)]
pub(crate) fn get_target_airport_if_valid(leaves: &Leaves, v: VehicleRef) -> *const Station {
    target_airport_if_valid(
        || crate::services_assert::assert_with(|| v.vehicle_type() == VehicleType::VEH_AIRCRAFT),
        || {
            // SAFETY: A live aircraft's state; one field-sized load.
            let targetairport = unsafe { (*v.aircraft_state()).targetairport };
            // SAFETY: `Station::GetIfValid` takes any ID.
            unsafe { (leaves.station)(targetairport) }
        },
        |st| leaves.airport_tile(st),
    )
}

/// `GetTargetAirportIfValid`'s one body over its leaves: `assert(v->type == VEH_AIRCRAFT)`,
/// `Station::GetIfValid(v->targetairport)` and the station's airport tile.
fn target_airport_if_valid(
    assert_aircraft: impl FnOnce(),
    station_get_if_valid: impl FnOnce() -> *const Station,
    airport_tile: impl FnOnce(*const Station) -> TileIndex,
) -> *const Station {
    assert_aircraft();

    let st = station_get_if_valid();
    if st.is_null() {
        return std::ptr::null();
    }

    if airport_tile(st) == TileIndex::INVALID {
        std::ptr::null()
    } else {
        st
    }
}

/// `Aircraft::GetSpeedOldUnits` applied to `cached_max_speed`, at `int` width.
pub(crate) fn speed_old_units(speed: u32) -> u32 {
    (speed.cast_signed().wrapping_mul(10) / 128).cast_unsigned()
}

/// Allocate the canonical private state once for every ordinary/indexed aircraft shell.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_aircraft_state_new() -> *mut AircraftState {
    Box::into_raw(Box::new(AircraftState {
        cached_max_range_sqr: 0,
        cached_max_range: 0,
        cache_padding: 0,
        crashed_counter: 0,
        targetairport: StationID::INVALID.base(),
        pos: 0,
        previous_pos: 0,
        state: 0,
        last_direction: Direction::INVALID_DIR.to_underlying(),
        number_consecutive_turns: 0,
        turn_counter: 0,
        flags: 0,
    }))
}
/// Destroy the sole owner after the C++ shell's `PreDestructor` and scalar aliases end.
/// # Safety
/// The allocation is live, uniquely owned, and no scalar access remains active.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_state_destroy(state: *mut AircraftState) {
    unsafe {
        drop(Box::from_raw(state));
    }
}
/// Allocate the station airport's canonical mask, independently of service ownership.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_blocks_new() -> *mut AirportBlocks {
    Box::into_raw(Box::new(AirportBlocks::from_base(0)))
}
/// Release exactly once after the enclosing station stops using the scalar.
/// # Safety
/// Pointer is the live sole airport allocation with no active scalar access.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_blocks_destroy(blocks: *mut AirportBlocks) {
    unsafe {
        drop(Box::from_raw(blocks));
    }
}

// Witness enablement is fixed by the process-start writer. Select once per
// synchronous entry; both variants use the same World and service bodies.
macro_rules! with_world {
    ($leaves:expr, |$world:ident| $body:block) => {{
        if crate::witness::enabled() {
            // SAFETY: The entry supplies live immutable tables for this call.
            let $world = unsafe { World::<true>::new($leaves) };
            $body
        } else {
            // SAFETY: Same tables and lifetime as the counted specialization.
            let $world = unsafe { World::<false>::new($leaves) };
            $body
        }
    }};
}

/// `Aircraft::GetRunningCost`: the aircraft's yearly running cost.
#[expect(
    clippy::cast_sign_loss,
    reason = "`GetVehicleProperty`'s `int` result stored in `uint cost_factor`"
)]
pub(crate) fn get_running_cost(vs: &VehicleServices, v: VehicleRef) -> i64 {
    let r = vs.newgrf();
    let e = (vs.engine)(v);
    let cost_factor = crate::newgrf_vehicle::get_vehicle_property(
        r,
        v,
        PropertyID::PROP_AIRCRAFT_RUNNING_COST_FACTOR,
        i32::from(e.aircraft_veh_info().running_cost()),
        false,
    ) as u32;
    crate::economy_func::get_price(
        r.shared,
        crate::economy_type::Price::PR_RUNNING_AIRCRAFT,
        cost_factor,
        e.get_grf(r.shared),
        0,
    )
}

/// [`get_running_cost`] for `Aircraft::GetRunningCost`.
#[allow(unsafe_code)] // Export attribute only.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_aircraft_running_cost(vs: &VehicleServices, v: VehicleRef) -> i64 {
    get_running_cost(vs, v)
}

/// `UpdateAircraftCache`, for Rust callers.
/// # Safety
/// `leaves` is the live immutable table and `v` a live aircraft.
pub(crate) unsafe fn update_aircraft_cache(leaves: *const Leaves, v: Vehicle, update_range: bool) {
    crate::witness::hit(crate::witness::AIRCRAFT_CACHE_ENTRIES);
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.update_aircraft_cache(v, update_range);
    });
}
/// `HandleAircraftEnterHangar`, for Rust callers.
/// # Safety
/// As `update_aircraft_cache`.
pub(crate) unsafe fn handle_aircraft_enter_hangar(leaves: &Leaves, v: Vehicle) {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.handle_aircraft_enter_hangar(v);
    });
}
/// `UpdateAirplanesOnNewStation`, for Rust callers.
/// # Safety
/// `leaves` is the live immutable table and `st` a live station.
pub(crate) unsafe fn update_airplanes_on_new_station(leaves: *const Leaves, st: StationID) {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.update_airplanes_on_new_station(st);
    });
}
/// `Station::~Station`'s aircraft loop, for Rust callers.
/// # Safety
/// `leaves` is the live immutable table.
pub(crate) unsafe fn invalidate_target(leaves: *const Leaves, station: StationID) {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.station_removed(station);
    });
}
/// `AircraftEventHandler`, for the native test entry.
/// # Safety
/// As `update_aircraft_cache`.
#[cfg(feature = "native-test-support")]
pub(crate) unsafe fn event(leaves: *const Leaves, id: Vehicle, pass: bool) -> bool {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.aircraft_event_handler(id, u32::from(pass))
    })
}

/* The exports below share one contract.
 * # Safety
 * `leaves` is the live immutable table and the handle a live aircraft (or, for the
 * flight helpers, a live disaster vehicle with null state). Raw scalar accesses end
 * before noexcept callbacks; no borrow survives reentry. */

/// `Aircraft::Tick`, for the scheduler's dispatch over every aircraft part. A shadow or rotor
/// returns before it counts an entry.
pub(crate) fn tick(leaves: &Leaves, id: Vehicle) -> bool {
    with_world!(leaves, |w| { w.tick(id) })
}
/// `Aircraft::Tick` for the kept native fixture `tools/migration/windows-abi/aircraft.inc`; it
/// leaves with that fixture.
/// # Safety
/// See the shared export contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_tick_abi(leaves: *const Leaves, id: Vehicle) -> u8 {
    // SAFETY: As the shared export contract.
    u8::from(tick(unsafe { &*leaves }, id))
}
/// `Aircraft::OnNewCalendarDay`, for the scheduler's dispatch over a live aircraft.
pub(crate) fn on_new_calendar_day(leaves: &Leaves, id: Vehicle) {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.on_new_calendar_day(id);
    });
}
/// `Aircraft::OnNewEconomyDay`, for the scheduler's dispatch over a live aircraft.
pub(crate) fn on_new_economy_day(leaves: &Leaves, id: Vehicle) {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.on_new_economy_day(id);
    });
}
/// `SetAircraftPosition`.
/// # Safety
/// See the shared export contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_position(
    leaves: *const Leaves,
    id: Vehicle,
    x: i32,
    y: i32,
    z: i32,
) {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.set_aircraft_position(id, x, y, z);
    });
}
/// `UpdateAircraftCache`.
/// # Safety
/// See the shared export contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_cache(
    leaves: *const Leaves,
    id: Vehicle,
    range: bool,
) {
    unsafe { update_aircraft_cache(leaves, id, range) };
}
/// `GetAircraftFlightLevelBounds(v, min_level, max_level)`, for Rust callers: an aircraft,
/// or a disaster vehicle, whose record has no aircraft link.
pub(crate) fn get_aircraft_flight_level_bounds(
    leaves: &Leaves,
    v: VehicleRef,
    min_level: Option<&mut i32>,
    max_level: Option<&mut i32>,
) {
    if v.aircraft_state().is_null() {
        crate::witness::hit(crate::witness::AIRCRAFT_DISASTER_ENTRIES);
    }
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.get_aircraft_flight_level_bounds(v, min_level, max_level);
    });
}
/// `GetAircraftFlightLevel(v, takeoff)`, for Rust callers, over the vehicle's `flags`: an
/// aircraft's, or a disaster vehicle's, whose record has no aircraft link.
///
/// # Safety
/// `flags` addresses a live, initialized and writable flags byte that nothing else reads or
/// writes during the call. In the game it is the `flags` member of `v`'s aircraft or disaster
/// owner; the native ABI probe supplies a byte of its own.
pub(crate) unsafe fn get_aircraft_flight_level(
    leaves: &Leaves,
    v: VehicleRef,
    flags: *mut u8,
    takeoff: bool,
) -> i32 {
    if v.aircraft_state().is_null() {
        crate::witness::hit(crate::witness::AIRCRAFT_DISASTER_ENTRIES);
    }
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.get_aircraft_flight_level(v, flags, takeoff)
    })
}
/// `GetAircraftFlightLevelBounds`, for C++ callers.
/// # Safety
/// See the shared export contract; each non-null bound is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_flight_bounds(
    leaves: *const Leaves,
    id: Vehicle,
    min: *mut i32,
    max: *mut i32,
) {
    // SAFETY: The caller supplies the live table and null or writable bounds.
    unsafe {
        get_aircraft_flight_level_bounds(&*leaves, id.base(), min.as_mut(), max.as_mut());
    }
}
/// `GetAircraftFlightLevel`, for C++ callers.
/// # Safety
/// See the shared export contract; `flags` is as [`get_aircraft_flight_level`] requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_flight_level(
    leaves: *const Leaves,
    id: Vehicle,
    flags: *mut u8,
    takeoff: bool,
) -> i32 {
    // SAFETY: The caller supplies the live table and a flags byte as the callee requires.
    unsafe { get_aircraft_flight_level(&*leaves, id.base(), flags, takeoff) }
}
/// `HandleMissingAircraftOrders`: handle the missing orders of an aircraft, for the Rust
/// callers.
pub(crate) fn handle_missing_aircraft_orders(leaves: &Leaves, id: Vehicle) {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    let leaves: *const Leaves = leaves;
    with_world!(leaves, |w| {
        w.handle_missing_aircraft_orders(id);
    });
}
/// `Aircraft::Crash`.
/// # Safety
/// See the shared export contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_crash(
    leaves: *const Leaves,
    id: Vehicle,
    flooded: bool,
) -> u32 {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| { w.crash(id, flooded) })
}
/// `Aircraft::Crash(flooded)`, for Rust callers.
pub(crate) fn crash(leaves: &Leaves, id: Vehicle, flooded: bool) -> u32 {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    let leaves: *const Leaves = leaves;
    with_world!(leaves, |w| { w.crash(id, flooded) })
}
/// `AircraftNextAirportPos_and_Order`.
/// # Safety
/// See the shared export contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_next_airport(leaves: *const Leaves, id: Vehicle) {
    // SAFETY: As this function's contract.
    aircraft_next_airport_pos_and_order(unsafe { &*leaves }, id);
}
/// `AircraftNextAirportPos_and_Order`, for the Rust callers.
pub(crate) fn aircraft_next_airport_pos_and_order(leaves: &Leaves, id: Vehicle) {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    let leaves: *const Leaves = leaves;
    with_world!(leaves, |w| {
        w.aircraft_next_airport_pos_and_order(id);
    });
}
/// `AircraftLeaveHangar`.
/// # Safety
/// See the shared export contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_leave_hangar(
    leaves: *const Leaves,
    id: Vehicle,
    direction: u8,
) {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.aircraft_leave_hangar(id, Direction::from_underlying(direction));
    });
}
/// `Aircraft::GetOrderStationLocation`.
/// # Safety
/// See the shared export contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_order_location(leaves: *const Leaves, id: Vehicle) {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.get_order_station_location(id);
    });
}
/// `Aircraft::FindClosestDepot`'s station.
/// # Safety
/// See the shared export contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_closest_depot(
    leaves: *const Leaves,
    id: Vehicle,
) -> u16 {
    // SAFETY: As this function's contract.
    find_closest_depot(unsafe { &*leaves }, id).0.base()
}
/// `Aircraft::FindClosestDepot`'s station, for the Rust dispatch of the virtual: its ID,
/// and the station when the target airport was already resolved.
pub(crate) fn find_closest_depot(leaves: &Leaves, id: Vehicle) -> (StationID, *const Station) {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    let leaves: *const Leaves = leaves;
    with_world!(leaves, |w| { w.find_closest_depot(id) })
}
/// `Vehicle::PreDestructor`'s aircraft block release.
/// # Safety
/// See the shared export contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_release_blocks(leaves: *const Leaves, id: Vehicle) {
    crate::witness::hit(crate::witness::AIRCRAFT_ENTRIES);
    with_world!(leaves, |w| {
        w.release_aircraft_airport_blocks(id);
    });
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDAircraftLeaves" ["probe"] => Leaves {
        airport_blocks,
        airport_delta_z,
        airport_elements,
        airport_entry,
        airport_flags,
        airport_height,
        airport_tile,
        airport_type,
        airport_width,
        copy_sprite,
        fta_blocks,
        fta_heading,
        fta_next,
        fta_next_position,
        fta_position,
        hangar_exit,
        helipads,
        mass,
        moving,
        next_aircraft,
        node,
        rotation,
        rotor_image,
        rotor_image_if_changed,
        shared,
        station,
        station_owner,
        terminal_count,
        truncate_cargo,
        update_rotor_image,
        vehicle,
        vehicle_crash,
        viewport,
    };
    "OpenTTDAircraftMoving" ["probe"] => AirportMovingData {
        x,
        y,
        flags,
        direction,
    };
    "OpenTTDAircraftState" ["probe"] => AircraftState {
        cached_max_range_sqr,
        cached_max_range,
        cache_padding,
        crashed_counter,
        targetairport,
        pos,
        previous_pos,
        state,
        last_direction,
        number_consecutive_turns,
        turn_counter,
        flags,
    };
    "OpenTTDAircraftVehicle" ["probe"] => Vehicle {
        handle,
        state,
        id,
    };
}
