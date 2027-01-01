/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `vehicle_base.h`: the vehicle state and subtype vocabulary, the movement
//! distances, the shared `VehicleRecord` with `Vehicle::SetNext`, and the
//! `Vehicle` members read through `VehicleRef`. The native build asserts the
//! values it shares: the `GroundVehicleSubtypeFlags` bits in `services.cpp`, the `VehStates`
//! masks in `vehicle_services.cpp` and the two movement distances in `rail_cmd.cpp`.
//!
//! A record lives from its shell's construction until after the base destructor, and so do the
//! states it points at: the consist, the order members and the members of its own type, which
//! [`VehicleRecord::new`] allocates and [`VehicleRecord::delete`] frees. Nothing replaces those
//! pointers in between.
//! Both languages access its fields in place under the game-state mutex. Every
//! record pointer and `VehicleRef` used here is live and serialized for its
//! access, and Rust holds no reference to a record across a callback.
#![allow(unsafe_code)]

use crate::aircraft::AircraftState;
use crate::base_consist::{VehicleFlag, VehicleFlags};
use crate::base_station_base::{self, Station};
use crate::bitmath_func::has_bit;
use crate::cargo_storage::VehicleCargoList;
use crate::cargo_type::CargoType;
use crate::company_type::{CompanyID, Owner};
use crate::direction_type::Direction;
use crate::disaster::DisasterState;
use crate::economy_type::ExpensesType;
use crate::effect::EffectState;
use crate::engine_type::EngineID;
use crate::geometry_type::Rect;
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::sprites::draw_sprite;
use crate::gfx_type::{PalSpriteID, PaletteID, SpriteID, SpriteType};
use crate::ground_vehicle::GroundState;
use crate::group_type::GroupID;
use crate::industrytype::NativeVec;
use crate::raw_field::{read_field, record_accessors, write_field};
use crate::services::ByteSpan;
use crate::services_assert::{native_assert, native_check};
use crate::ship_control::ShipState;
use crate::sprite::SpriteBounds;
use crate::spritecache::get_sprite;
use crate::station_type::StationID;
use crate::texteff::TextEffectID;
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::{CalendarDate, CalendarYear};
use crate::timer_game_economy::EconomyDate;
use crate::train_state::TrainState;
use crate::vehicle_type::{EngineImageType, VehicleID, VehicleRandomTriggers, VehicleType};

/// Logical length of the tile in any `DiagDirection` used in vehicle movement.
pub const TILE_AXIAL_DISTANCE: u32 = 192;
/// Logical length of the tile corner crossing in any non-diagonal direction used
/// in vehicle movement.
pub const TILE_CORNER_DISTANCE: u32 = 128;

/// Vehicle state bit positions in `Vehicle::vehstatus`, from `vehicle_base.h`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehState(u8);

impl VehState {
    /// Vehicle is not visible.
    pub const Hidden: Self = Self(0);
    /// Vehicle is stopped by the player.
    pub const Stopped: Self = Self(1);
    /// Vehicle is not clickable by the user (shadow vehicles).
    pub const Unclickable: Self = Self(2);
    /// Use default vehicle palette. See `DoDrawVehicle`.
    pub const DefaultPalette: Self = Self(3);
    /// Train is slowing down.
    pub const TrainSlowing: Self = Self(4);
    /// Vehicle is a shadow vehicle.
    pub const Shadow: Self = Self(5);
    /// Aircraft is broken down.
    pub const AircraftBroken: Self = Self(6);
    /// Vehicle is crashed.
    pub const Crashed: Self = Self(7);
}

/// Native `EnumBitSet<VehState, uint8_t>`, retaining every stored bit.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehStates(u8);
crate::strong_typedef_type::impl_base!(VehStates, u8);
crate::base_bitset_type::impl_enum_bitset!(
    VehStates, VehState, u8;
    from_element, with, without, test, set, reset, flip, any
);

/// Bit numbers indicating which `NewGRFCache` values are valid.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NewGRFCacheValidValues(u8);
crate::enum_type::impl_underlying!(NewGRFCacheValidValues, u8; to_underlying);

impl NewGRFCacheValidValues {
    /// Set if the `NewGRF` var 40 currently stored is valid.
    pub const NCVV_POSITION_CONSIST_LENGTH: Self = Self(0);
    /// Set if the `NewGRF` var 41 currently stored is valid.
    pub const NCVV_POSITION_SAME_ID_LENGTH: Self = Self(1);
    /// Set if the `NewGRF` var 42 currently stored is valid.
    pub const NCVV_CONSIST_CARGO_INFORMATION: Self = Self(2);
    /// Set if the `NewGRF` var 43 currently stored is valid.
    pub const NCVV_COMPANY_INFORMATION: Self = Self(3);
    /// Set if the `NewGRF` var 4D currently stored is valid.
    pub const NCVV_POSITION_IN_VEHICLE: Self = Self(4);
    /// End of the bits.
    pub const NCVV_END: Self = Self(5);
}

/// Models for spawning visual effects.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VisualEffectSpawnModel(u8);
crate::enum_type::impl_underlying!(VisualEffectSpawnModel, u8);

impl VisualEffectSpawnModel {
    /// No visual effect.
    pub const VESM_NONE: Self = Self(0);
    /// Steam model.
    pub const VESM_STEAM: Self = Self(1);
    /// Diesel model.
    pub const VESM_DIESEL: Self = Self(2);
    /// Electric model.
    pub const VESM_ELECTRIC: Self = Self(3);
    /// End of the models.
    pub const VESM_END: Self = Self(4);
}

/// Ground vehicle subtype bit positions. Defined here because common helpers
/// need them; use the subtype access functions rather than accessing flags directly.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroundVehicleSubtypeFlags(u8);
crate::enum_type::impl_underlying!(GroundVehicleSubtypeFlags, u8; to_underlying);

impl GroundVehicleSubtypeFlags {
    /// Leading engine of a consist.
    pub const GVSF_FRONT: Self = Self(0);
    /// Articulated part of an engine.
    pub const GVSF_ARTICULATED_PART: Self = Self(1);
    /// Wagon (not used for road vehicles).
    pub const GVSF_WAGON: Self = Self(2);
    /// Engine that can be front engine, but might be placed behind another engine
    /// (not used for road vehicles).
    pub const GVSF_ENGINE: Self = Self(3);
    /// First in a wagon chain (in depot) (not used for road vehicles).
    pub const GVSF_FREE_WAGON: Self = Self(4);
    /// Engine is multiheaded (not used for road vehicles).
    pub const GVSF_MULTIHEADED: Self = Self(5);
}

crate::abi::layouts! {
    fn abi_layout;
    "VehicleSpriteSeq" ["scheduler"] => VehicleSpriteSeq { seq, count };
}

/// Virtual `Vehicle::FindClosestDepot`: find the closest depot for this vehicle and tell us
/// the location, `DestinationID` and whether we should reverse; dispatched on the vehicle's
/// type to each override, with the base class's not-found result for the other types.
pub(crate) fn find_closest_depot(
    v: crate::vehicle::VehicleRef,
    c: &crate::vehicle::scheduler::SchedulerServices,
) -> ClosestDepot {
    match v.r#type() {
        VehicleType::VEH_TRAIN => crate::train::find_closest_depot(v, c.train(), c.shared()),
        VehicleType::VEH_ROAD => crate::road::find_closest_depot(v, c.road()),
        VehicleType::VEH_SHIP => {
            crate::ship_control::find_closest_depot_of(v, c.vehicle(), c.shared())
        }
        VehicleType::VEH_AIRCRAFT => {
            // `Aircraft::FindClosestDepot`.
            let (station, mut st) =
                crate::aircraft::find_closest_depot(c.aircraft(), crate::aircraft::Vehicle::of(v));
            if station == StationID::Invalid {
                ClosestDepot::default()
            } else {
                if st.is_null() {
                    st = Station::get(crate::newgrf_airport::runtime().shared(), station);
                }
                ClosestDepot::new(
                    base_station_base::xy(st),
                    crate::order_type::DestinationID::from_base(station.base()),
                    false,
                )
            }
        }
        _ => ClosestDepot::default(),
    }
}

/// Virtual `Vehicle::GetOrderStationLocation`: determine the location for the station where the
/// vehicle goes to next. Things done for example are allocating slots in a road stop or exact
/// location of the platform is determined for ships. `station` is the station to make the next
/// location of the vehicle. Returns the location (tile) to aim for; dispatched on the vehicle's
/// type to each override, with the base class's `INVALID_TILE` for the other types.
pub(crate) fn get_order_station_location(
    v: crate::vehicle::VehicleRef,
    station: StationID,
    c: &crate::vehicle::scheduler::SchedulerServices,
) -> TileIndex {
    match v.r#type() {
        VehicleType::VEH_TRAIN => crate::train_reservation::get_order_station_location(
            &crate::train_reservation::Game::new(c.train(), c.shared()),
            crate::train::Handle::from_vehicle(v),
            station,
        ),
        VehicleType::VEH_ROAD => crate::road::get_order_station_location(v, station),
        VehicleType::VEH_SHIP => crate::ship_control::get_order_station_location(
            crate::ship_control::Ship::of(v),
            station,
        ),
        VehicleType::VEH_AIRCRAFT => crate::aircraft::get_order_station_location(
            c.aircraft(),
            crate::aircraft::Vehicle::of(v),
        ),
        _ => TileIndex::INVALID_TILE,
    }
}

/// Virtual `Vehicle::MarkDirty`: marks the vehicles to be redrawn and updates cached variables.
///
/// This method marks the area of the vehicle on the screen as dirty.
/// It can be use to repaint the vehicle.
///
/// Dispatched on the vehicle's type to each override, with the base class's empty body for the
/// other types.
pub(crate) fn mark_dirty(
    v: crate::vehicle::VehicleRef,
    c: &crate::vehicle::scheduler::SchedulerServices,
) {
    match v.r#type() {
        VehicleType::VEH_TRAIN => {
            crate::train::mark_dirty(c.train(), c.shared(), crate::train::Handle::from_vehicle(v));
        }
        VehicleType::VEH_ROAD => crate::road::mark_dirty(v, c.train().physics),
        VehicleType::VEH_SHIP => crate::ship_control::mark_dirty(v, c.vehicle(), c.shared()),
        VehicleType::VEH_AIRCRAFT => {
            crate::aircraft::mark_dirty(c.aircraft(), crate::aircraft::Vehicle::of(v));
        }
        _ => {}
    }
}

/// Virtual `Vehicle::SetDestTile`: set the destination of this vehicle, dispatched on the
/// vehicle's type to the road vehicle's and ship's overrides; the other types take the base
/// class's store.
pub(crate) fn set_dest_tile(v: crate::vehicle::VehicleRef, tile: TileIndex) {
    match v.r#type() {
        VehicleType::VEH_ROAD => crate::road::set_dest_tile_of(v, tile),
        VehicleType::VEH_SHIP => {
            crate::ship_control::set_dest_tile(crate::ship_control::Ship::of(v), tile);
        }
        _ => v.set_dest_tile(tile),
    }
}

/// Structure to return information about the closest depot location,
/// and whether it could be found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClosestDepot {
    pub(crate) location: TileIndex,
    /// The `DestinationID` as used for orders.
    pub(crate) destination: crate::order_type::DestinationID,
    pub(crate) reverse: bool,
    pub(crate) found: bool,
}
impl Default for ClosestDepot {
    /// `ClosestDepot()`: not found.
    fn default() -> Self {
        Self {
            location: TileIndex::INVALID_TILE,
            destination: crate::order_type::DestinationID::from_base(0),
            reverse: false,
            found: false,
        }
    }
}
impl ClosestDepot {
    /// `ClosestDepot(location, destination, reverse)`: found.
    pub(crate) fn new(
        location: TileIndex,
        destination: crate::order_type::DestinationID,
        reverse: bool,
    ) -> Self {
        Self {
            location,
            destination,
            reverse,
            found: true,
        }
    }
}

/// `Vehicle::IsFrontEngine` over a `subtype`; `ground` is `IsGroundVehicle()`.
pub(crate) fn is_front_engine(ground: bool, subtype: u8) -> bool {
    ground && has_bit(subtype, GroundVehicleSubtypeFlags::GVSF_FRONT.0)
}
/// `Vehicle::IsArticulatedPart` over a `subtype`; `ground` is `IsGroundVehicle()`.
pub(crate) fn is_articulated_part(ground: bool, subtype: u8) -> bool {
    ground && has_bit(subtype, GroundVehicleSubtypeFlags::GVSF_ARTICULATED_PART.0)
}

/// Virtual `Vehicle::IsChainInDepot`: check whether the whole vehicle chain is in the depot;
/// dispatched on the vehicle's type to `GroundVehicle::IsChainInDepot`, `Ship::IsInDepot` and
/// `Aircraft::IsInDepot`, with the base class's `IsInDepot()` false for the other types.
/// `physics` is the ground vehicle table.
pub(crate) fn is_chain_in_depot(
    v: crate::vehicle::VehicleRef,
    physics: &crate::ground_vehicle::Services,
) -> bool {
    match v.r#type() {
        VehicleType::VEH_TRAIN | VehicleType::VEH_ROAD => {
            crate::ground_vehicle::is_chain_in_depot(physics, v)
        }
        VehicleType::VEH_SHIP => crate::ship_control::Ship::of(v).is_in_depot(),
        VehicleType::VEH_AIRCRAFT => crate::aircraft::is_in_depot(v),
        _ => false,
    }
}

/// Virtual `Vehicle::IsInDepot`: check whether the vehicle is in the depot.
///
/// Dispatched on the vehicle's type to `Train::IsInDepot`, `RoadVehicle::IsInDepot`,
/// `Ship::IsInDepot` and `Aircraft::IsInDepot`, with the base class's false for the other types.
#[must_use]
pub fn is_in_depot(v: crate::vehicle::VehicleRef) -> bool {
    match v.r#type() {
        VehicleType::VEH_TRAIN | VehicleType::VEH_ROAD => crate::ground_vehicle::is_in_depot(v),
        VehicleType::VEH_SHIP => crate::ship_control::Ship::of(v).is_in_depot(),
        VehicleType::VEH_AIRCRAFT => crate::aircraft::is_in_depot(v),
        _ => false,
    }
}

/// `Vehicle::IsStoppedInDepot`: check whether the vehicle is in the depot *and* stopped.
/// `physics` is the ground vehicle table [`is_chain_in_depot`] takes.
#[must_use]
pub fn is_stopped_in_depot(
    v: crate::vehicle::VehicleRef,
    physics: &crate::ground_vehicle::Services,
) -> bool {
    // `this == this->First()` compares the raw link, which a broken chain leaves null.
    native_assert!(v.first_link() == Some(v));
    /* Free wagons have no VehState::Stopped state */
    if v.is_primary_vehicle() && !v.vehstatus().test(VehState::Stopped) {
        return false;
    }
    is_chain_in_depot(v, physics)
}

/// Virtual `Vehicle::GetDisplaySpeed`: gets the speed in km-ish/h that can be sent into string
/// parameters for string processing.
///
/// Dispatched on the vehicle's type to `Train`, `RoadVehicle`, `Ship` and `Aircraft`, with the
/// base class's 0 for the other types.
#[must_use]
pub fn get_display_speed(v: crate::vehicle::VehicleRef) -> i32 {
    match v.r#type() {
        VehicleType::VEH_TRAIN => i32::from(v.gcache().last_speed()),
        VehicleType::VEH_ROAD => i32::from(v.gcache().last_speed()) / 2,
        VehicleType::VEH_SHIP => i32::from(v.cur_speed()) / 2,
        VehicleType::VEH_AIRCRAFT => i32::from(v.cur_speed()),
        _ => 0,
    }
}

/// Virtual `Vehicle::GetRunningCost`: gets the running cost of a vehicle; dispatched on the
/// vehicle's type to `Train`, `RoadVehicle`, `Ship` and `Aircraft`, with the base class's 0 for
/// the other types. `s` names the controllers' tables.
pub(crate) fn get_running_cost(
    v: crate::vehicle::VehicleRef,
    s: &crate::vehicle::scheduler::SchedulerServices,
) -> i64 {
    match v.r#type() {
        VehicleType::VEH_TRAIN => crate::train::get_running_cost(v, s.train(), s.shared()),
        VehicleType::VEH_ROAD => crate::road::get_running_cost(v, s.road()),
        VehicleType::VEH_SHIP => crate::ship_control::get_running_cost(s.vehicle(), v),
        VehicleType::VEH_AIRCRAFT => crate::aircraft::get_running_cost(s.vehicle(), v),
        _ => 0,
    }
}

/// `Vehicle::IsGroundVehicle`: is this a ground vehicle (train or road vehicle)?
pub(crate) fn is_ground_vehicle(kind: VehicleType) -> bool {
    kind == VehicleType::VEH_TRAIN || kind == VehicleType::VEH_ROAD
}

/// `VehicleSpriteSeq`: sprite sequence for a vehicle part. Only the first `count` entries are in
/// use; the others keep what they last held.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct VehicleSpriteSeq {
    /// The sprites, of which the first `count` are in use.
    pub seq: [PalSpriteID; 8],
    /// The number of sprites.
    pub count: u32,
}
impl PartialEq for VehicleSpriteSeq {
    /// `VehicleSpriteSeq::operator==`, which compares the entries in use.
    fn eq(&self, other: &Self) -> bool {
        self.seq[..self.count as usize] == other.seq[..other.count as usize]
    }
}
impl Eq for VehicleSpriteSeq {}
impl VehicleSpriteSeq {
    /// `VehicleSpriteSeq{}`.
    pub(crate) const EMPTY: Self = Self {
        seq: [PalSpriteID { sprite: 0, pal: 0 }; 8],
        count: 0,
    };
    /// `VehicleSpriteSeq::IsValid`: check whether the sequence contains any sprites.
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.count != 0
    }
    /// `VehicleSpriteSeq::Clear`: clear all information.
    pub(crate) const fn clear(&mut self) {
        self.count = 0;
    }
    /// `seq[count] = {sprite, pal}; count++`, of a sequence with a free entry.
    pub(crate) fn push(&mut self, sprite: SpriteID, pal: PaletteID) {
        self.seq[self.count as usize] = PalSpriteID { sprite, pal };
        self.count += 1;
    }
    /// `VehicleSpriteSeq::Set`: assign a single sprite to the sequence.
    pub fn set(&mut self, sprite: SpriteID) {
        self.count = 1;
        self.seq[0].sprite = sprite;
        self.seq[0].pal = 0;
    }
    /// `VehicleSpriteSeq::GetBounds`: determine shared bounds of all sprites.
    #[expect(unsafe_code, reason = "reads the header of a loaded sprite")]
    #[must_use]
    pub fn get_bounds(&self) -> Rect {
        let mut bounds = Rect::default();
        for (i, image) in self.seq[..self.count as usize].iter().enumerate() {
            // SAFETY: The sprite cache returned the sprite just now, and the borrow makes no call
            // to it.
            let spr = unsafe { &*get_sprite(image.sprite, SpriteType::Normal) };
            let (left, top) = (i32::from(spr.x_offs), i32::from(spr.y_offs));
            let right = i32::from(spr.width) + left - 1;
            let bottom = i32::from(spr.height) + top - 1;
            bounds = if i == 0 {
                Rect {
                    left,
                    top,
                    right,
                    bottom,
                }
            } else {
                Rect {
                    left: bounds.left.min(left),
                    top: bounds.top.min(top),
                    right: bounds.right.max(right),
                    bottom: bounds.bottom.max(bottom),
                }
            };
        }
        bounds
    }
    /// `VehicleSpriteSeq::Draw`: draw the sprite sequence at `x` and `y`. `default_pal` is the
    /// vehicle palette, and `force_pal` whether to ignore individual palettes, and draw everything
    /// with `default_pal`.
    pub fn draw(&self, x: i32, y: i32, default_pal: PaletteID, force_pal: bool) {
        for image in &self.seq[..self.count as usize] {
            let pal = if force_pal || image.pal == 0 {
                default_pal
            } else {
                image.pal
            };
            draw_sprite(image.sprite, pal, x, y, None, gui_zoom());
        }
    }
}

/// Virtual `Vehicle::UpdateDeltaXY`: updates the x and y offsets and the size of the sprite used
/// for this vehicle; dispatched on the vehicle's type to each override, with the base class's
/// empty body for the other types. `vs` gives a train its engine.
pub(crate) fn update_delta_xy(vs: &crate::vehicle::VehicleServices, v: crate::vehicle::VehicleRef) {
    #[cfg(test)]
    crate::vehicle::viewport::testing::observe(
        crate::vehicle::viewport::testing::Entry::UpdateDeltaXY,
        v,
    );
    match v.r#type() {
        VehicleType::VEH_TRAIN => crate::train::update_delta_xy(vs, v),
        VehicleType::VEH_ROAD => crate::road::update_delta_xy(v),
        VehicleType::VEH_SHIP => crate::ship_control::update_delta_xy(v),
        VehicleType::VEH_AIRCRAFT => crate::aircraft::update_delta_xy(v),
        VehicleType::VEH_EFFECT => crate::effect::update_delta_xy(v),
        VehicleType::VEH_DISASTER => crate::disaster::update_delta_xy(v),
        _ => {}
    }
}
/// `Vehicle::GetImage`: gets the sprite to show for the given direction. `direction` is the
/// direction the vehicle is facing, `image_type` the visualisation context and `result` the
/// vehicle sprite sequence. The virtual of each vehicle type; that of the others clears the
/// sequence.
pub(crate) fn get_image(
    s: &crate::newgrf_vehicle::Services,
    v: crate::vehicle::VehicleRef,
    direction: Direction,
    image_type: EngineImageType,
    result: &mut VehicleSpriteSeq,
) {
    match v.r#type() {
        VehicleType::VEH_TRAIN => crate::train::get_image(s, v, direction, image_type, result),
        VehicleType::VEH_ROAD => crate::road::get_image(s, v, direction, image_type, result),
        VehicleType::VEH_SHIP => {
            crate::ship_control::get_image(s, v, direction, image_type, result);
        }
        VehicleType::VEH_AIRCRAFT => {
            crate::aircraft::get_image(s, v, direction, image_type, result);
        }
        _ => result.clear(),
    }
}

/// `v->GetImage(v->GetDirection(), EIT_ON_MAP, &v->sprite_cache.sprite_seq)`.
/// No borrow of the record lives through the lookup, whose callbacks reach it.
pub(crate) fn update_image(s: &crate::newgrf_vehicle::Services, v: crate::vehicle::VehicleRef) {
    let mut seq = VehicleSpriteSeq::EMPTY;
    get_image(s, v, v.direction(), EngineImageType::EIT_ON_MAP, &mut seq);
    v.store_sprite_seq(seq);
}

/// Opaque native `Vehicle` shell: pool identity, virtual operations and unmoved fields.
#[repr(C)]
pub struct OpenTTDVehicleShell {
    _private: [u8; 0],
}

/// `VehiclePool`, `Pool<Vehicle, VehicleID, 512>`, read in place through its descriptor.
/// A slot's shell and record agree wherever Rust reads the pool: `BaseVehicle`'s
/// constructor binds the record and its destructor retires it, both inside the C++ call
/// that creates or deletes the vehicle.
pub(crate) type Pool = crate::pool::TypedPool<VehicleID, VehicleRecord, OpenTTDVehicleShell>;

/// The ID of a pool index below `first_unused`. The pool never raises `first_unused` past
/// `Pool::MAX_SIZE`, `VehicleID::End()` (0xFF000), so the index fits `VehicleID`'s `uint32_t`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "an index below `first_unused` is at most `Pool::MAX_SIZE`, which fits `uint32_t`"
)]
pub(crate) const fn pool_id(index: usize) -> VehicleID {
    VehicleID::from_base(index as u32)
}
/// `Vehicle::Get(index)` for an index below `GetPoolSize()`: the slot's record, or `None` for
/// a free slot.
///
/// # Safety
/// `pool`'s descriptor is live, and nothing mutates the pool during this call.
pub(crate) unsafe fn get(pool: &Pool, index: VehicleID) -> Option<crate::vehicle::VehicleRef> {
    // SAFETY: The caller's live descriptor.
    std::ptr::NonNull::new(unsafe { pool.record(index) }).map(crate::vehicle::VehicleRef)
}
/// `Vehicle::Get(index)`: `Pool::Get`'s `assert(index < first_unused)`, then the slot's
/// record, which a free slot leaves null.
pub(crate) fn get_asserted(pool: &Pool, index: VehicleID) -> Option<crate::vehicle::VehicleRef> {
    // SAFETY: The scheduler's process-lifetime pool descriptor; nothing mutates the pool here.
    std::ptr::NonNull::new(unsafe { pool.get(index) }).map(crate::vehicle::VehicleRef)
}
/// `Vehicle::GetIfValid(index)`: the vehicle at `index`, or `None` for an index at or past
/// `GetPoolSize()` or a free slot.
pub(crate) fn get_if_valid(pool: Pool, index: VehicleID) -> Option<crate::vehicle::VehicleRef> {
    // SAFETY: The scheduler's process-lifetime pool descriptor; nothing mutates the pool here.
    unsafe {
        if (index.base() as usize) < pool.pool_size() {
            get(&pool, index)
        } else {
            None
        }
    }
}
/// `Vehicle::Iterate()`'s `PoolIterator::ValidateIndex` from `index` and its `*it`: the first
/// valid vehicle at or after it, as its ID, its shell (`Vehicle::Get(index)`) and its record,
/// rereading the pool's extent at each slot, or `None` where the iterator reaches its end
/// sentinel `Pool::MAX_SIZE`.
///
/// # Safety
/// As [`get`].
pub(crate) unsafe fn next_vehicle(
    pool: &Pool,
    index: usize,
) -> Option<(
    VehicleID,
    *mut OpenTTDVehicleShell,
    crate::vehicle::VehicleRef,
)> {
    // SAFETY: The caller's live descriptor.
    let (index, shell, record) = unsafe { pool.next_item(index) }?;
    // A slot with a shell holds its record (`Pool`).
    Some((
        pool_id(index),
        shell,
        crate::vehicle::VehicleRef::of(record),
    ))
}

/// The vehicle pool of the shared table, read in place.
#[expect(unsafe_code, reason = "the shared table's process-lifetime descriptor")]
pub(crate) fn pool(shared: &crate::services::Services) -> Pool {
    // SAFETY: The table binds the address of the pool's process-lifetime descriptor.
    unsafe { Pool::from_descriptor(*shared.vehicle_pool) }
}

/// `Vehicle::CanAllocateItem(count)`: whether `count` more vehicles fit, recording the
/// assertion credit in the descriptor as `RustPool::CanAllocate` does.
#[expect(unsafe_code, reason = "updates the live pool descriptor's credit")]
pub(crate) fn can_allocate_item(shared: &crate::services::Services, count: usize) -> bool {
    // SAFETY: The process-lifetime descriptor, mutated only under the game-state mutex.
    unsafe { pool(shared).can_allocate(count) }
}

/// `Vehicle::Iterate()`. The next vehicle is looked up when the caller asks for it, from the
/// index after the visited one, as the pool's iterator steps, so the body may delete the
/// vehicle it visits.
#[expect(unsafe_code, reason = "iterates the live pool descriptor")]
pub(crate) fn vehicles(
    shared: &crate::services::Services,
) -> impl Iterator<Item = crate::vehicle::VehicleRef> {
    // SAFETY: The process-lifetime descriptor; each step's reads end before the body runs.
    unsafe { pool(shared).iter() }.map(|(_, _, record)| crate::vehicle::VehicleRef::of(record))
}

/// `T::Iterate()` for the vehicle type `kind`, or `Vehicle::Iterate()` for `None`, over the
/// shared vehicle walk.
pub(crate) fn vehicles_of(
    shared: &crate::services::Services,
    kind: Option<VehicleType>,
) -> impl Iterator<Item = crate::vehicle::VehicleRef> + '_ {
    vehicles(shared).filter(move |v| kind.is_none_or(|kind| v.r#type() == kind))
}

/// `ResetVehicleColourMap`: reset the cached colour map of every vehicle, in pool order.
#[expect(
    unsafe_code,
    reason = "walks the live vehicle pool under the module contract"
)]
pub(crate) fn reset_vehicle_colour_map(pool: &Pool) {
    let mut index = 0;
    // SAFETY: The live vehicle pool; the loop body neither allocates nor frees a vehicle.
    while let Some((id, _, v)) = unsafe { next_vehicle(pool, index) } {
        index = crate::pool::PoolId::index(id) + 1;
        v.set_colourmap(crate::sprites::PAL_NONE);
    }
}

crate::abi::shared_records! {
    fn abi_record;
    /// Cached often queried (`NewGRF`) values.
    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    "NewGRFCache" ["vehicle"] => pub struct NewGRFCache {
        /* Values calculated when they are requested for the first time after invalidating the NewGRF cache. */
        /// Cache for `NewGRF` var 40.
        pub position_consist_length: u32,
        /// Cache for `NewGRF` var 41.
        pub position_same_id_length: u32,
        /// Cache for `NewGRF` var 42. (Note: The cargotype is untranslated in the cache because the
        /// accessing GRF is yet unknown.)
        pub consist_cargo_information: u32,
        /// Cache for `NewGRF` var 43.
        pub company_information: u32,
        /// Cache for `NewGRF` var 4D.
        pub position_in_vehicle: u32,
        /// Bitset that indicates which cache values are valid.
        pub cache_valid: u8,
    }
    /// Common movement and consist fields of one native shell, read and written
    /// in place by both languages. Widths and defaults are the original members'.
    "OpenTTDVehicle" ["vehicle"] => pub struct VehicleRecord {
        /// Owning native shell; stable while the record lives.
        pub shell: *mut OpenTTDVehicleShell,
        /// `Vehicle::next`: pointer to the next vehicle in the chain.
        pub next: *mut VehicleRecord,
        /// The members of the vehicle's own type, allocated with the record: `ground` for a
        /// train or road vehicle, the others for their type; null for every other type.
        pub ground: *mut crate::ground_vehicle::GroundState,
        pub train: *mut crate::train_state::TrainState,
        pub road: *mut crate::road::OpenTTDRoadState,
        pub aircraft: *mut crate::aircraft::AircraftState,
        pub ship: *mut crate::ship_control::ShipState => "struct OpenTTDShipState *",
        pub disaster: *mut crate::disaster::DisasterState,
        pub effect: *mut crate::effect::EffectState,
        /// `BaseConsist`'s members and the vehicle's order members, allocated with the record.
        pub consist: *mut crate::orders::Consist,
        pub orders: *mut crate::orders::VehicleOrders,
        /// NOSAVE `Vehicle::previous`: pointer to the previous vehicle in the chain.
        pub previous: *mut VehicleRecord,
        /// NOSAVE `Vehicle::first`: pointer to the first vehicle in the chain.
        pub first: *mut VehicleRecord,
        /// NOSAVE: Next vehicle in the tile location hash.
        pub hash_tile_next: *mut VehicleRecord,
        /// NOSAVE: Previous vehicle in the tile location hash.
        pub hash_tile_prev: *mut *mut VehicleRecord,
        /// NOSAVE: Cache of the current hash chain.
        pub hash_tile_current: *mut *mut VehicleRecord,
        /// NOSAVE: Next vehicle in the visual location hash.
        pub hash_viewport_next: *mut VehicleRecord,
        /// NOSAVE: Previous vehicle in the visual location hash: the bucket or the
        /// `hash_viewport_next` that names this vehicle.
        pub hash_viewport_prev: *mut *mut VehicleRecord,
        /// `Vehicle::profit_this_year`: profit this year << 8, low 8 bits are fract.
        pub profit_this_year: i64,
        /// `Vehicle::profit_last_year`: profit last year << 8, low 8 bits are fract.
        pub profit_last_year: i64,
        /// `Vehicle::value`: value of the vehicle.
        pub value: i64,
        /// `Vehicle::last_loading_tick`: last `TimerGameTick::counter` tick that the vehicle
        /// has stopped at a station and could possibly leave with any cargo loaded.
        pub last_loading_tick: u64,
        /// `Vehicle::cargo`: the cargo this vehicle is carrying, allocated with the record.
        pub cargo: *mut VehicleCargoList => "struct OpenTTDCargoList *",
        /// `Vehicle::cargo_payment`: the cargo payment we're currently in.
        pub cargo_payment: *mut crate::cargo_payment::CargoPayment => "struct CargoPayment *",
        /// The pool item's `index`, which the shell's constructor stores.
        pub index: VehicleID => "uint32_t",
        /// Current tile index.
        pub tile: TileIndex,
        /// Heading for this tile. For airports and train stations this tile does
        /// not necessarily belong to the destination station, but it can be used
        /// for heuristic purposes to estimate the distance.
        pub dest_tile: TileIndex,
        /// Counter to occasionally play a vehicle sound.
        pub motion_counter: u32,
        /// x coordinate.
        pub x_pos: i32,
        /// y coordinate.
        pub y_pos: i32,
        /// z coordinate.
        pub z_pos: i32,
        /// `Vehicle::build_year`: year the vehicle has been built.
        pub build_year: CalendarYear => "int32_t",
        /// `Vehicle::age`: age in calendar days.
        pub age: CalendarDate => "int32_t",
        /// `Vehicle::economy_age`: age in economy days.
        pub economy_age: EconomyDate => "int32_t",
        /// `Vehicle::max_age`: maximum age.
        pub max_age: CalendarDate => "int32_t",
        /// `Vehicle::date_of_last_service`: last economy date the vehicle had a service at a
        /// depot.
        pub date_of_last_service: EconomyDate => "int32_t",
        /// `Vehicle::date_of_last_service_newgrf`: last calendar date the vehicle had a
        /// service at a depot, unchanged by the date cheat to protect against unsafe `NewGRF`
        /// behavior.
        pub date_of_last_service_newgrf: CalendarDate => "int32_t",
        /// NOSAVE `Vehicle::colourmap`: cached colour mapping.
        pub colourmap: crate::gfx_type::PaletteID,
        /// NOSAVE `Vehicle::grf_cache`: cache of often used calculated `NewGRF` values.
        pub grf_cache: NewGRFCache,
        /// The type of engine used for this vehicle.
        pub engine_type: EngineID,
        /// Current speed.
        pub cur_speed: u16,
        /// Total capacity.
        pub cargo_cap: u16,
        /// Capacity left over from before last refit.
        pub refit_cap: u16,
        /// Ticks till cargo is aged next.
        pub cargo_age_counter: u16,
        /// The last station we stopped at.
        pub last_station_visited: StationID,
        /// `VehicleCache::cached_max_speed`: maximum speed of the consist (minimum
        /// of the max speed of all vehicles in the consist).
        pub cached_max_speed: u16,
        /// `VehicleCache::cached_cargo_age_period`: number of ticks before carried
        /// cargo is aged.
        pub cached_cargo_age_period: u16,
        /// `Vehicle::reliability`: reliability.
        pub reliability: u16,
        /// `Vehicle::reliability_spd_dec`: reliability decrease speed.
        pub reliability_spd_dec: u16,
        /// `Vehicle::unitnumber`: unit number, for display purposes only.
        pub unitnumber: u16,
        /// `Vehicle::random_bits`: bits used for randomized variational spritegroups.
        pub random_bits: u16,
        /// `Vehicle::last_loading_station`: last station the vehicle has stopped at and could
        /// possibly leave from with any cargo loaded.
        pub last_loading_station: StationID,
        /// `Vehicle::load_unload_ticks`: ticks to wait before starting next cycle.
        pub load_unload_ticks: u16,
        /// `Vehicle::group_id`: index of group pool array item.
        pub group_id: GroupID,
        /// `Vehicle::fill_percent_te_id`: a text-effect id to a loading indicator object.
        pub fill_percent_te_id: TextEffectID,
        /// `BaseVehicle::type`: type of vehicle.
        pub r#type: VehicleType,
        /// Subtype (filled with values from `AircraftSubType`, `DisasterSubType`,
        /// `EffectVehicleType` or `GroundVehicleSubtypeFlags`).
        pub subtype: u8,
        /// Which company owns the vehicle?
        pub owner: CompanyID,
        /// Facing.
        pub direction: Direction,
        /// `Vehicle::sprite_cache.last_direction`: last direction we obtained sprites for.
        pub sprite_cache_last_direction: Direction,
        /// Status.
        pub vehstatus: VehStates,
        /// Fractional speed.
        pub subspeed: u8,
        /// Used by train and aircraft.
        pub acceleration: u8,
        /// The percentage (if divided by 256) this vehicle already crossed the tile unit.
        pub progress: u8,
        /// Increased by one for each tick.
        pub tick_counter: u8,
        /// Number of ticks this vehicle was not stopped this day.
        pub running_ticks: u8,
        /// Increased by one for each day.
        pub day_counter: u8,
        /// Counter for managing breakdown events; see `Vehicle::HandleBreakdown`.
        pub breakdown_ctr: u8,
        /// `Vehicle::breakdown_delay`: counter for managing breakdown length.
        pub breakdown_delay: u8,
        /// `Vehicle::breakdowns_since_last_service`: counter for the amount of breakdowns.
        pub breakdowns_since_last_service: u8,
        /// `Vehicle::breakdown_chance`: current chance of breakdowns.
        pub breakdown_chance: u8,
        /// `Vehicle::spritenum`: currently displayed sprite index; 0xfd == custom sprite,
        /// 0xfe == custom second head sprite, 0xff == reserved for another custom sprite.
        pub spritenum: u8,
        /// `Vehicle::waiting_random_triggers`: triggers to be yet matched before rerandomizing
        /// the random bits.
        pub waiting_random_triggers: VehicleRandomTriggers,
        /// `Vehicle::cargo_type`: type of cargo this vehicle is carrying.
        pub cargo_type: CargoType,
        /// `Vehicle::cargo_subtype`: used for livery refits (`NewGRF` variations).
        pub cargo_subtype: u8,
        /// NOSAVE `Vehicle::trip_occupancy`: occupancy of vehicle of the current trip (updated
        /// after leaving a station).
        pub trip_occupancy: i8,
        /// `VehicleCache::cached_vis_effect`: visual effect to show (see `VisualEffect`).
        pub cached_vis_effect: u8,
        /// NOSAVE `Vehicle::coord`: graphical bounding box of the vehicle, i.e. what to redraw on
        /// moves. A new vehicle has `INVALID_COORD` in `left`: it is nowhere.
        pub coord: Rect => "Rect",
        /// NOSAVE `Vehicle::sprite_cache.old_coord`: co-ordinates from the last valid bounding
        /// box, with `INVALID_COORD` in `left` before the first.
        pub old_coord: Rect => "Rect",
        /// NOSAVE `Vehicle::bounds`: bounding box of vehicle.
        pub bounds: SpriteBounds => "SpriteBounds",
        /// NOSAVE `Vehicle::sprite_cache.revalidate_before_draw`: we need to do a `GetImage()` and
        /// check bounds before drawing this sprite.
        pub revalidate_before_draw: bool,
        /// NOSAVE `Vehicle::sprite_cache.is_viewport_candidate`: this vehicle can potentially be
        /// drawn on a viewport.
        pub is_viewport_candidate: bool,
        /// `Vehicle::name`: name of vehicle.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// NOSAVE `Vehicle::sprite_cache.sprite_seq`: vehicle appearance.
        pub sprite_seq: VehicleSpriteSeq => "VehicleSpriteSeq",
    }
}

/// `INVALID_COORD`: sentinel for an invalid coordinate.
pub(crate) const INVALID_COORD: i32 = 0x7fff_ffff;

/// The bounding box of a vehicle that was never placed.
const NOWHERE: Rect = Rect {
    left: INVALID_COORD,
    top: 0,
    right: 0,
    bottom: 0,
};

/// A new state for a record to own, or null when its vehicle type has none.
fn state<T>(present: bool, new: impl FnOnce() -> T) -> *mut T {
    if present {
        Box::into_raw(Box::new(new()))
    } else {
        std::ptr::null_mut()
    }
}

/// The sprite sequence a vehicle of type `kind` is made with. `SpecializedVehicle`'s
/// constructor, which the base type alone does not run, sets the count.
fn new_sprite_seq(kind: VehicleType) -> VehicleSpriteSeq {
    VehicleSpriteSeq {
        seq: [PalSpriteID::default(); 8],
        count: u32::from(kind != VehicleType::VEH_INVALID),
    }
}

impl VehicleRecord {
    /// Allocate `shell`'s record with the original member and constructor defaults, with its
    /// cargo list, its consist, its order members and the state of the type `kind`; `first`
    /// points to the record itself. The shell's constructor stores `index`. The record owns each state it points at until [`Self::delete`].
    #[expect(unsafe_code, reason = "writes a field of the record it allocated")]
    pub(crate) fn new(shell: *mut OpenTTDVehicleShell, kind: VehicleType) -> *mut Self {
        let record = Box::into_raw(Box::new(Self {
            shell,
            next: std::ptr::null_mut(),
            ground: state(is_ground_vehicle(kind), GroundState::new),
            train: state(kind == VehicleType::VEH_TRAIN, TrainState::default),
            // `OpenTTDRoadState` is the first field of the `#[repr(C)]` road state.
            road: state(kind == VehicleType::VEH_ROAD, crate::road::State::default).cast(),
            aircraft: state(kind == VehicleType::VEH_AIRCRAFT, AircraftState::new),
            ship: state(kind == VehicleType::VEH_SHIP, ShipState::new),
            disaster: state(kind == VehicleType::VEH_DISASTER, DisasterState::new),
            effect: state(kind == VehicleType::VEH_EFFECT, EffectState::default),
            consist: state(true, crate::orders::Consist::new),
            orders: state(true, crate::orders::VehicleOrders::new),
            previous: std::ptr::null_mut(),
            first: std::ptr::null_mut(),
            hash_tile_next: std::ptr::null_mut(),
            hash_tile_prev: std::ptr::null_mut(),
            hash_tile_current: std::ptr::null_mut(),
            hash_viewport_next: std::ptr::null_mut(),
            hash_viewport_prev: std::ptr::null_mut(),
            profit_this_year: 0,
            profit_last_year: 0,
            value: 0,
            last_loading_tick: 0,
            cargo: VehicleCargoList::new(),
            cargo_payment: std::ptr::null_mut(),
            index: VehicleID::Invalid,
            tile: TileIndex::INVALID_TILE,
            dest_tile: TileIndex::INVALID_TILE,
            motion_counter: 0,
            x_pos: 0,
            y_pos: 0,
            z_pos: 0,
            build_year: CalendarYear::from_base(0),
            age: CalendarDate::from_base(0),
            economy_age: EconomyDate::from_base(0),
            max_age: CalendarDate::from_base(0),
            date_of_last_service: EconomyDate::from_base(0),
            date_of_last_service_newgrf: CalendarDate::from_base(0),
            colourmap: crate::sprites::PAL_NONE,
            grf_cache: NewGRFCache::default(),
            engine_type: EngineID::Invalid,
            cur_speed: 0,
            cargo_cap: 0,
            refit_cap: 0,
            cargo_age_counter: 1,
            last_station_visited: StationID::Invalid,
            cached_max_speed: 0,
            cached_cargo_age_period: 0,
            reliability: 0,
            reliability_spd_dec: 0,
            unitnumber: 0,
            random_bits: 0,
            last_loading_station: StationID::Invalid,
            load_unload_ticks: 0,
            group_id: GroupID::DEFAULT_GROUP,
            fill_percent_te_id: crate::texteff::INVALID_TE_ID,
            r#type: kind,
            subtype: 0,
            owner: Owner::INVALID_OWNER,
            direction: Direction::INVALID_DIR,
            sprite_cache_last_direction: Direction::INVALID_DIR,
            vehstatus: VehStates(0),
            subspeed: 0,
            acceleration: 0,
            progress: 0,
            tick_counter: 0,
            running_ticks: 0,
            day_counter: 0,
            breakdown_ctr: 0,
            breakdown_delay: 0,
            breakdowns_since_last_service: 0,
            breakdown_chance: 0,
            spritenum: 0,
            waiting_random_triggers: VehicleRandomTriggers::EMPTY,
            cargo_type: CargoType::from_base(0),
            cargo_subtype: 0,
            trip_occupancy: 0,
            cached_vis_effect: 0,
            coord: NOWHERE,
            old_coord: NOWHERE,
            bounds: SpriteBounds::default(),
            revalidate_before_draw: false,
            is_viewport_candidate: false,
            name: NativeVec::from_vec(Vec::new()),
            sprite_seq: new_sprite_seq(kind),
        }));
        write_field!(record, first, record);
        record
    }

    /// Release a record and each state it holds, after its shell's base destructor.
    ///
    /// # Safety
    /// `record` comes from `VehicleRecord::new`, holds the states made with it and is released
    /// once.
    #[expect(unsafe_code, reason = "frees the record and the states it owns")]
    pub(crate) unsafe fn delete(record: *mut Self) {
        /// # Safety
        /// `state` is null or the live box [`VehicleRecord::new`] made, which nothing uses again.
        unsafe fn free<T>(state: *mut T) {
            if !state.is_null() {
                // SAFETY: As this function's contract.
                drop(unsafe { Box::from_raw(state) });
            }
        }
        // SAFETY: The owning shell transfers the allocation, and with it each state, exactly
        // once.
        unsafe {
            let record = Box::from_raw(record);
            free(record.ground);
            free(record.train);
            free(record.road.cast::<crate::road::State>());
            free(record.aircraft);
            free(record.ship);
            free(record.disaster);
            free(record.effect);
            free(record.consist);
            free(record.orders);
            // `~VehicleCargoList`, which also deletes the packets still in the list.
            VehicleCargoList::destroy(record.cargo);
        }
    }
}

/// `VehicleRecord::new` for the native shell constructor.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vehicle_record_new(
    shell: *mut OpenTTDVehicleShell,
    kind: VehicleType,
) -> *mut VehicleRecord {
    VehicleRecord::new(shell, kind)
}

/// `VehicleRecord::delete` for the native shell destructor.
///
/// # Safety
/// `record` comes from `openttd_rust_vehicle_record_new` and is released once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_record_delete(record: *mut VehicleRecord) {
    // SAFETY: The caller transfers the allocation exactly once.
    unsafe { VehicleRecord::delete(record) }
}

/// `Vehicle::ShiftDates` for the native facade.
///
/// # Safety
/// `v` is a live record.
#[expect(
    unsafe_code,
    reason = "the native export over the caller's live record"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_shift_dates(v: *mut VehicleRecord, interval: i32) {
    crate::vehicle::VehicleRef::of(v).shift_dates(EconomyDate::from_base(interval));
}

/// `Vehicle::SetNext` for the native facade.
///
/// # Safety
/// As `set_next`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_set_next(
    this: *mut VehicleRecord,
    next: *mut VehicleRecord,
) {
    // SAFETY: The caller keeps `set_next`'s contract.
    unsafe { set_next(this, next) };
}

/// `Vehicle::SetNext`: set the next vehicle of this vehicle; a null `next`
/// removes the next vehicle.
///
/// # Safety
/// `this` and non-null `next` are live records, and every record reachable
/// through their links is live.
pub(crate) unsafe fn set_next(this: *mut VehicleRecord, next: *mut VehicleRecord) {
    native_check!(this != next);

    let old = read_field!(this, next);
    if !old.is_null() {
        // We had an old next vehicle. Update the first and previous pointers.
        let mut v = old;
        while !v.is_null() {
            write_field!(v, first, old);
            v = record_of(crate::vehicle::VehicleRef::of(v).next());
        }
        write_field!(old, previous, std::ptr::null_mut());
    }

    write_field!(this, next, next);

    if !next.is_null() {
        // A new next vehicle. Update the first and previous pointers.
        let predecessor = read_field!(next, previous);
        if !predecessor.is_null() {
            write_field!(predecessor, next, std::ptr::null_mut());
        }
        write_field!(next, previous, this);
        let mut v = next;
        while !v.is_null() {
            write_field!(v, first, read_field!(this, first));
            v = record_of(crate::vehicle::VehicleRef::of(v).next());
        }
    }
}

/// A nullable record pointer from an optional handle, as the original's `Vehicle *`.
fn record_of(v: Option<crate::vehicle::VehicleRef>) -> *mut VehicleRecord {
    v.map_or(std::ptr::null_mut(), |v| v.0.as_ptr())
}

/// `Vehicle::orders`: the record of the order list named by the live record's canonical order
/// state, or null, read at the caller's observation point.
pub(crate) fn orders(v: *mut crate::vehicle_base::VehicleRecord) -> *mut crate::orders::OrderList {
    let state = crate::raw_field::read_field!(v, orders);
    crate::raw_field::read_field!(state, orders)
}

impl crate::vehicle::VehicleRef {
    /// `Vehicle::First`: get the first vehicle of this vehicle chain.
    ///
    /// # Panics
    /// The record has no first link.
    #[must_use]
    pub fn first(self) -> Self {
        // The original dereferences `this->first` unchecked; every live record has one.
        self.first_link()
            .expect("live vehicle record has a first link")
    }
    /// `Vehicle::First` as stored: the `first` link, `None` where a broken cache holds null.
    pub(crate) fn first_link(self) -> Option<Self> {
        std::ptr::NonNull::new(read_field!(self.0.as_ptr(), first)).map(Self)
    }
    /// `Vehicle::Last`: get the last vehicle of this vehicle chain.
    #[must_use]
    pub fn last(self) -> Self {
        let mut v = self;
        while let Some(next) = v.next() {
            v = next;
        }
        v
    }
    /// `Vehicle::Next`: get the next vehicle of this vehicle; articulated parts
    /// are also counted as vehicles.
    #[must_use]
    pub fn next(self) -> Option<Self> {
        std::ptr::NonNull::new(read_field!(self.0.as_ptr(), next)).map(Self)
    }
    /// `Vehicle::Next` where the original dereferences the result without a test.
    /// # Safety
    /// The caller's chain invariant guarantees that a part follows this one.
    pub(crate) unsafe fn next_unchecked(self) -> Self {
        // SAFETY: The caller guarantees the link `next` loads is non-null.
        unsafe { self.next().unwrap_unchecked() }
    }
    /// `Vehicle::Previous`: get the previous vehicle of this vehicle; articulated
    /// parts are also counted as vehicles.
    #[must_use]
    pub fn previous(self) -> Option<Self> {
        std::ptr::NonNull::new(read_field!(self.0.as_ptr(), previous)).map(Self)
    }
    /// `&hash_tile_next`, the address the successor's `hash_tile_prev` stores.
    #[inline]
    pub(crate) fn hash_tile_next_address(self) -> *mut *mut VehicleRecord {
        // SAFETY: The module's live record; the address forms no reference.
        unsafe { std::ptr::addr_of_mut!((*self.0.as_ptr()).hash_tile_next) }
    }
    /// `&hash_viewport_next`, the address the successor's `hash_viewport_prev` stores.
    #[inline]
    pub(crate) fn hash_viewport_next_address(self) -> *mut *mut VehicleRecord {
        // SAFETY: The module's live record; the address forms no reference.
        unsafe { std::ptr::addr_of_mut!((*self.0.as_ptr()).hash_viewport_next) }
    }
    /// `Vehicle::Move(n)` from a nullable record: get the vehicle at offset `n`
    /// of this vehicle chain, or null if the offset is out of bounds.
    pub(crate) fn move_by(mut v: *mut VehicleRecord, n: i32) -> *mut VehicleRecord {
        if n < 0 {
            let mut i = 0;
            while i != n && !v.is_null() {
                v = record_of(Self::of(v).previous());
                i -= 1;
            }
        } else {
            let mut i = 0;
            while i != n && !v.is_null() {
                v = record_of(Self::of(v).next());
                i += 1;
            }
        }
        v
    }
    /// `Vehicle::Move(n)`: get the vehicle at offset `n` of this vehicle chain, or `None` if the
    /// offset is out of bounds.
    #[must_use]
    pub fn move_in_chain(self, n: i32) -> Option<Self> {
        Self::of_nullable(Self::move_by(self.0.as_ptr(), n))
    }
    /// `Vehicle::IsPrimaryVehicle`: whether this is the primary vehicle in the chain. Each
    /// override reads only `subtype`: `Train` and `RoadVehicle` return `IsFrontEngine()`,
    /// `Ship` `true`, `Aircraft` `IsNormalAircraft()`, and `Vehicle` itself `false`.
    pub(crate) fn is_primary_vehicle(self) -> bool {
        match self.r#type() {
            VehicleType::VEH_TRAIN | VehicleType::VEH_ROAD => self.is_front_engine(),
            VehicleType::VEH_SHIP => true,
            VehicleType::VEH_AIRCRAFT => crate::aircraft::is_primary_vehicle(self.subtype()),
            _ => false,
        }
    }
    /// `Vehicle::IsGroundVehicle`: check if the vehicle is a ground vehicle.
    #[must_use]
    pub fn is_ground_vehicle(self) -> bool {
        is_ground_vehicle(self.r#type())
    }
    /// `Vehicle::IsFrontEngine`: is the vehicle a front engine?
    #[must_use]
    pub fn is_front_engine(self) -> bool {
        is_front_engine(self.is_ground_vehicle(), self.subtype())
    }
    /// `Vehicle::IsArticulatedPart`: is the vehicle an articulated part of an engine?
    #[must_use]
    pub fn is_articulated_part(self) -> bool {
        is_articulated_part(self.is_ground_vehicle(), self.subtype())
    }
    /// `Vehicle::HasArticulatedPart`: does the engine have an articulated part?
    #[must_use]
    pub fn has_articulated_part(self) -> bool {
        self.next().is_some_and(Self::is_articulated_part)
    }
    /// `Vehicle::GetNextArticulatedPart`: get the next part of an articulated engine.
    ///
    /// # Panics
    /// The vehicle is no articulated engine.
    #[must_use]
    pub fn get_next_articulated_part(self) -> Option<Self> {
        native_assert!(self.has_articulated_part());
        self.next()
    }
    /// `Vehicle::GetFirstEnginePart`: get the first part of an articulated engine.
    ///
    /// # Panics
    /// An articulated part has no previous vehicle.
    #[must_use]
    pub fn first_engine_part(self) -> Self {
        let mut v = self;
        while v.is_articulated_part() {
            // The original dereferences `Previous()` unchecked; an articulated part
            // always follows its engine.
            v = v.previous().expect("articulated part follows an engine");
        }
        v
    }
    /// `Vehicle::GetLastEnginePart`: get the last part of an articulated engine.
    pub(crate) fn last_engine_part(self) -> Self {
        let mut v = self;
        while v.has_articulated_part() {
            // `HasArticulatedPart()` has just found `Next()`.
            v = v
                .get_next_articulated_part()
                .expect("has_articulated_part guarantees a next part");
        }
        v
    }
    /// `Vehicle::GetNextVehicle`: get the next real (non-articulated part) vehicle
    /// in the consist.
    ///
    /// # Panics
    /// The next part, which the loop has just found, is gone.
    #[must_use]
    pub fn next_vehicle(self) -> Option<Self> {
        let mut v = self;
        while v.has_articulated_part() {
            // `HasArticulatedPart()` has just found `Next()`.
            v = v
                .get_next_articulated_part()
                .expect("has_articulated_part guarantees a next part");
        }

        // v now contains the last articulated part in the engine.
        v.next()
    }
    /// `Vehicle::GetPrevVehicle`: get the previous real (non-articulated part)
    /// vehicle in the consist.
    pub(crate) fn previous_vehicle(self) -> Option<Self> {
        let mut v = self.previous();
        while let Some(part) = v
            && part.is_articulated_part()
        {
            v = part.previous();
        }

        v
    }
    /// `Vehicle::HasEngineType`: check whether `engine_type` has any meaning.
    pub(crate) fn has_engine_type(self) -> bool {
        match self.r#type() {
            VehicleType::VEH_AIRCRAFT => crate::aircraft::is_normal_aircraft(self.subtype()),
            VehicleType::VEH_TRAIN | VehicleType::VEH_ROAD | VehicleType::VEH_SHIP => true,
            _ => false,
        }
    }
    /// `Vehicle::GetOldAdvanceSpeed`: determines the effective direction-specific vehicle
    /// movement speed.
    ///
    /// This method belongs to the old vehicle movement method:
    /// A vehicle moves a step every 256 progress units.
    /// The vehicle speed is scaled by 3/4 when moving in X or Y direction due to the longer
    /// distance.
    ///
    /// However, this method is slightly wrong in corners, as the leftover progress is not
    /// scaled correctly when changing movement direction. `GetAdvanceSpeed()` and
    /// `GetAdvanceDistance()` are better wrt. this.
    ///
    /// `speed` is the direction-independent unscaled speed; returns the speed scaled by
    /// movement direction. 256 units are required for each movement step.
    pub(crate) fn get_old_advance_speed(self, speed: u32) -> u32 {
        if self.direction().to_underlying() & 1 != 0 {
            speed
        } else {
            speed.wrapping_mul(3) / 4
        }
    }
    /// `Vehicle::GetAdvanceSpeed`: determines the effective vehicle movement speed.
    ///
    /// Together with `GetAdvanceDistance()` this function is a replacement for
    /// `GetOldAdvanceSpeed()`.
    ///
    /// A vehicle progresses independent of it's movement direction. However different amounts
    /// of "progress" are needed for moving a step in a specific direction. That way the
    /// leftover progress does not need any adaption when changing movement direction.
    ///
    /// `speed` is the direction-independent unscaled speed; returns the speed scaled to match
    /// `GetAdvanceDistance()`.
    #[inline]
    pub(crate) const fn get_advance_speed(speed: u32) -> u32 {
        speed.wrapping_mul(3) / 4
    }
    /// `Vehicle::GetAdvanceDistance`: determines the vehicle "progress" needed for moving a
    /// step.
    ///
    /// Together with `GetAdvanceSpeed()` this function is a replacement for
    /// `GetOldAdvanceSpeed()`. Returns the distance to drive for a movement step on the map.
    #[inline]
    pub(crate) fn get_advance_distance(self) -> u32 {
        if self.direction().to_underlying() & 1 != 0 {
            TILE_AXIAL_DISTANCE
        } else {
            TILE_CORNER_DISTANCE * 2
        }
    }
    /// `Vehicle::GetGroundVehicleFlags`: access the ground vehicle flags of the vehicle.
    /// The original returns `uint16_t &`: `GroundVehicleFlags` is an enum of bit
    /// numbers with no set type.
    ///
    /// Precondition: the vehicle is a `GroundVehicle`.
    pub(crate) fn get_ground_vehicle_flags(self) -> u16 {
        native_assert!(is_ground_vehicle(self.r#type()));
        read_field!(self.ground(), flags)
    }
    /// Store through `Vehicle::GetGroundVehicleFlags`.
    ///
    /// Precondition: the vehicle is a `GroundVehicle`.
    pub(crate) fn set_ground_vehicle_flags(self, value: u16) {
        native_assert!(is_ground_vehicle(self.r#type()));
        write_field!(self.ground(), flags, value);
    }
    /// `v->vehstatus.Set(VehState::Hidden)` or `.Reset(VehState::Hidden)`.
    pub(crate) fn set_hidden(self, value: bool) {
        let status = self.vehstatus();
        self.set_vehstatus(if value {
            status.set(VehState::Hidden)
        } else {
            status.reset(VehState::Hidden)
        });
    }

    /// The road vehicle owner link; the record is a live road vehicle.
    pub(crate) fn road(self) -> *mut crate::road::State {
        // `OpenTTDRoadState` is the first field of the `#[repr(C)]` road owner.
        read_field!(self.0.as_ptr(), road).cast()
    }
    /// `Vehicle::GetGroundVehicleCache`: the ground vehicle cache, with the original's
    /// `IsGroundVehicle` assertion and the selected `Train::From` or `RoadVehicle::From` one.
    #[must_use]
    pub fn get_ground_vehicle_cache(self) -> GroundCacheRef {
        native_assert!(self.is_ground_vehicle());
        if self.r#type() == VehicleType::VEH_TRAIN {
            crate::train::Handle::assert_from(|| self.r#type());
        } else {
            native_assert!(self.r#type() == VehicleType::VEH_ROAD);
        }
        self.gcache()
    }
    /// `GroundVehicle::gcache` of a live train or road vehicle, resolved once for its
    /// field loads and stores.
    pub(crate) fn gcache(self) -> GroundCacheRef {
        GroundCacheRef::of(self.ground())
    }
    /// `GroundVehicle::gcache.cached_veh_length` of a live train or road vehicle.
    pub(crate) fn cached_veh_length(self) -> u8 {
        self.gcache().cached_veh_length()
    }
    /// The aircraft owner link; the record is a live aircraft.
    pub(crate) fn aircraft_state(self) -> *mut crate::aircraft::AircraftState {
        read_field!(self.0.as_ptr(), aircraft)
    }

    /// `Vehicle::current_order`: the current order (+ status, like: loading),
    /// read in place.
    #[expect(unsafe_code, reason = "views the live record's current order")]
    #[must_use]
    pub fn current_order(self) -> crate::orders::OrderView<'static> {
        // SAFETY: The record's current order, initialised with the record.
        unsafe { crate::orders::OrderView::of(self.current_order_pointer()) }
    }
    /// `&Vehicle::current_order`, for its writers.
    #[expect(unsafe_code, reason = "addresses the live record's current order")]
    pub(crate) fn current_order_pointer(self) -> *mut crate::orders::Order {
        let orders = read_field!(self.0.as_ptr(), orders);
        // SAFETY: The record's live order members; the address forms no reference.
        unsafe { std::ptr::addr_of_mut!((*orders).current_order) }
    }
    /// `Vehicle::cur_real_order_index`: the index of the current real order
    /// (non-implicit, non-implicit-only).
    #[must_use]
    pub fn cur_real_order_index(self) -> crate::order_type::VehicleOrderID {
        crate::orders::consist(self).cur_real_order_index()
    }
    /// Virtual `Vehicle::GetDisplayMaxSpeed`: the maximum speed in km-ish/h as displayed to
    /// the player, dispatched on the vehicle's type to each override; other types take the
    /// base class's 0.
    #[must_use]
    pub fn get_display_max_speed(self) -> i32 {
        use crate::ground_vehicle::{GroundVehicleType, RoadVehicle, Train};
        match self.r#type() {
            VehicleType::VEH_TRAIN => Train::get_display_max_speed(self),
            VehicleType::VEH_ROAD => RoadVehicle::get_display_max_speed(self),
            // `Ship::GetDisplayMaxSpeed`.
            VehicleType::VEH_SHIP => i32::from(self.cached_max_speed()) / 2,
            // `Aircraft::GetDisplayMaxSpeed`.
            VehicleType::VEH_AIRCRAFT => i32::from(self.cached_max_speed()),
            _ => 0,
        }
    }
    /// Virtual `Vehicle::GetCurrentMaxSpeed`: calculates the maximum speed of the vehicle
    /// under its current conditions, dispatched on the vehicle's type to each override; other
    /// types take the base class's 0.
    pub(crate) fn get_current_max_speed(self, shared: &crate::services::Services) -> i32 {
        match self.r#type() {
            VehicleType::VEH_TRAIN => crate::train::get_current_max_speed(
                crate::movement::table(shared).train(),
                shared,
                crate::train::Handle::from_vehicle(self),
            ),
            VehicleType::VEH_ROAD => crate::road::current_max_speed(shared, self),
            VehicleType::VEH_SHIP => crate::ship_control::get_current_max_speed(self),
            // `Aircraft::GetCurrentMaxSpeed`: `GetSpeedOldUnits()`.
            VehicleType::VEH_AIRCRAFT => {
                crate::aircraft::speed_old_units(u32::from(self.cached_max_speed())).cast_signed()
            }
            _ => 0,
        }
    }
    /// `Vehicle::cur_implicit_order_index`: the index to the current implicit order.
    #[must_use]
    pub fn cur_implicit_order_index(self) -> crate::order_type::VehicleOrderID {
        crate::orders::consist(self).cur_implicit_order_index()
    }
    /// `Vehicle::lateness_counter`: how many ticks late (or early if negative) this vehicle is.
    #[must_use]
    pub fn lateness_counter(self) -> i32 {
        crate::orders::consist(self).lateness_counter()
    }
    /// `Vehicle::timetable_start`: at what tick of `TimerGameTick::counter` the vehicle should
    /// start its timetable.
    #[must_use]
    pub fn timetable_start(self) -> crate::timer_game_tick::TickCounter {
        crate::orders::consist(self).timetable_start()
    }
    /// `Vehicle::current_order_time`: how many ticks have passed since this order started.
    #[must_use]
    pub fn current_order_time(self) -> i32 {
        crate::orders::consist(self).current_order_time()
    }
    pub(crate) fn set_current_order_time(self, value: i32) {
        crate::orders::consist(self).set_current_order_time(value);
    }
    /// `Vehicle::ShiftDates`: shift all dates by given interval. This is useful if the date
    /// has been modified with the cheat menu. `interval` is the number of days to be added or
    /// subtracted.
    pub(crate) fn shift_dates(self, interval: EconomyDate) {
        self.set_date_of_last_service(std::cmp::max(
            self.date_of_last_service() + interval,
            EconomyDate::from_base(0),
        ));
        /* date_of_last_service_newgrf is not updated here as it must stay stable
         * for vehicles outside of a depot. */
    }
    /// `Vehicle::GetDisplayProfitLastYear`: gets the profit vehicle had last year. It can be
    /// sent into `SetDParam` for string processing.
    #[inline]
    #[must_use]
    pub fn get_display_profit_last_year(self) -> i64 {
        self.profit_last_year() >> 8
    }
    /// `Vehicle::GetDisplayProfitThisYear`: gets the profit vehicle had this year. It can be
    /// sent into `SetDParam` for string processing.
    #[inline]
    #[must_use]
    pub fn get_display_profit_this_year(self) -> i64 {
        self.profit_this_year() >> 8
    }
    /// `Vehicle::GetDisplayRunningCost`: gets the running cost of a vehicle that can be sent into
    /// string parameters for string processing.
    #[must_use]
    pub fn get_display_running_cost(self) -> i64 {
        let scheduler = crate::services_assert::shared().vehicles().scheduler();
        get_running_cost(self, scheduler) >> 8
    }
    /// `Vehicle::GetDisplayMaxWeight`: calculates the maximum weight of the ground vehicle when
    /// loaded, in tonnes.
    fn get_display_max_weight(self) -> u32 {
        let shared = crate::services_assert::shared();
        let physics = crate::movement::table(shared).train().physics;
        let mut max_weight = 0_u32;

        let mut u = Some(self);
        while let Some(part) = u {
            let weight = crate::ground_vehicle::get_max_weight(physics, part);
            max_weight = max_weight.wrapping_add(weight.into());
            u = part.next();
        }

        max_weight
    }
    /// `Vehicle::GetDisplayMinPowerToWeight`: calculates the minimum power-to-weight ratio using the
    /// maximum weight of the ground vehicle, in 10ths of hp(I) per tonne.
    #[must_use]
    pub fn get_display_min_power_to_weight(self) -> u32 {
        let max_weight = self.get_display_max_weight();
        if max_weight == 0 {
            return 0;
        }
        self.get_ground_vehicle_cache()
            .cached_power()
            .wrapping_mul(10)
            / max_weight
    }
    /// `Vehicle::Get(index)`, of a vehicle that is there.
    ///
    /// # Panics
    /// The slot is free.
    #[must_use]
    pub fn get(index: VehicleID) -> Self {
        let pool = pool(crate::services_assert::shared());
        get_asserted(&pool, index).expect("the vehicle is in the pool")
    }
    /// `Vehicle::GetIfValid(index)`, for an ID that may name a vehicle which is deleted by now.
    #[must_use]
    pub fn get_if_valid(index: VehicleID) -> Option<Self> {
        get_if_valid(pool(crate::services_assert::shared()), index)
    }
    /// The address of the C++ `Vehicle`, as an opaque number: lists of the original order vehicles
    /// by it.
    #[must_use]
    pub fn shell_address(self) -> usize {
        self.shell().addr()
    }
    /// `Vehicle::IsChainInDepot`: check whether the whole vehicle chain is in the depot.
    #[must_use]
    pub fn is_chain_in_depot(self) -> bool {
        let shared = crate::services_assert::shared();
        is_chain_in_depot(self, crate::movement::table(shared).train().physics)
    }
    /// `Vehicle::GetImage`: the sprites to show for the given direction.
    #[must_use]
    pub fn get_image(self, direction: Direction, image_type: EngineImageType) -> VehicleSpriteSeq {
        let resolver = crate::services_assert::shared().vehicles().newgrf();
        let mut result = VehicleSpriteSeq::EMPTY;
        get_image(resolver, self, direction, image_type, &mut result);
        result
    }
    /// `GetCustomRotorSprite`: the sprites that its `NewGRF` gives the rotor of a helicopter.
    #[must_use]
    pub fn get_custom_rotor_sprite(self, image_type: EngineImageType) -> VehicleSpriteSeq {
        let resolver = crate::services_assert::shared().vehicles().newgrf();
        let mut result = VehicleSpriteSeq::EMPTY;
        crate::newgrf_vehicle::get_custom_rotor_sprite(resolver, self, image_type, &mut result);
        result
    }
    /// `Vehicle::IsEngineCountable`: check if a vehicle is counted in `num_engines` in each
    /// company struct.
    pub(crate) fn is_engine_countable(self) -> bool {
        match self.r#type() {
            // don't count plane shadows and helicopter rotors
            VehicleType::VEH_AIRCRAFT => crate::aircraft::is_normal_aircraft(self.subtype()),
            VehicleType::VEH_TRAIN => {
                !self.is_articulated_part() // tenders and other articulated parts
                    && !crate::ground_vehicle::is_rear_dualheaded(self.subtype()) // rear parts of multiheaded engines
            }
            VehicleType::VEH_ROAD => self.is_front_engine(),
            VehicleType::VEH_SHIP => true,
            _ => false, // Only count company buildable vehicles
        }
    }
    /// `Vehicle::CopyConsistPropertiesFrom`: copy properties of other consist.
    pub(crate) fn copy_consist_properties_from(self, src: Self) {
        if self == src {
            return;
        }

        self.set_name(src.name());

        crate::orders::consist(self).copy_consist_properties_from(crate::orders::consist(src));
    }
    /// `Vehicle::ReleaseUnitNumber`: release the vehicle's unit number.
    pub(crate) fn release_unit_number(
        self,
        s: &(impl crate::company_base::CompanyPoolSource + ?Sized),
    ) {
        crate::company::CompanyRef::get(s, self.owner())
            .freeunits(self.r#type())
            .release_id(self.unitnumber());
        self.set_unitnumber(0);
    }
    /// `Vehicle::GetServiceInterval`.
    #[inline]
    #[must_use]
    pub fn get_service_interval(self) -> u16 {
        crate::orders::consist(self).service_interval()
    }
    /// `Vehicle::SetServiceInterval`.
    #[inline]
    pub(crate) fn set_service_interval(self, interval: u16) {
        crate::orders::consist(self).set_service_interval(interval);
    }
    /// `Vehicle::vehicle_flags`, read in place from the record's consist state.
    #[inline]
    #[must_use]
    pub fn vehicle_flags(self) -> VehicleFlags {
        crate::orders::consist(self).vehicle_flags()
    }
    /// `Vehicle::vehicle_flags.Set(flag, on)`: set the flag when on, reset it otherwise.
    pub(crate) fn set_vehicle_flag(self, flag: VehicleFlag, on: bool) {
        let consist = crate::orders::consist(self);
        let flags = consist.vehicle_flags();
        consist.set_vehicle_flags(if on {
            flags.set(flag)
        } else {
            flags.reset(flag)
        });
    }
    /// `Vehicle::ServiceIntervalIsCustom`.
    #[inline]
    #[must_use]
    pub fn service_interval_is_custom(self) -> bool {
        self.vehicle_flags()
            .test(VehicleFlag::ServiceIntervalIsCustom)
    }
    /// `Vehicle::ServiceIntervalIsPercent`.
    #[inline]
    #[must_use]
    pub fn service_interval_is_percent(self) -> bool {
        self.vehicle_flags()
            .test(VehicleFlag::ServiceIntervalIsPercent)
    }
    /// `Vehicle::SetServiceIntervalIsCustom`: set or clear the custom flag in place.
    #[inline]
    pub(crate) fn set_service_interval_is_custom(self, on: bool) {
        self.set_vehicle_flag(VehicleFlag::ServiceIntervalIsCustom, on);
    }
    /// `Vehicle::SetServiceIntervalIsPercent`: set or clear the percent flag in place.
    #[inline]
    pub(crate) fn set_service_interval_is_percent(self, on: bool) {
        self.set_vehicle_flag(VehicleFlag::ServiceIntervalIsPercent, on);
    }

    /// `Vehicle::GetCargoTile`: the tile cargo is loaded or unloaded on, which is the vehicle's
    /// own tile; `Aircraft::GetCargoTile` overrides it with the first part's (`First()->tile`).
    pub(crate) fn get_cargo_tile(self) -> TileIndex {
        if self.r#type() == VehicleType::VEH_AIRCRAFT {
            self.first().tile()
        } else {
            self.tile()
        }
    }
    /// `Vehicle::GetExpenseType`: the expense type of the vehicle, a running cost or, for
    /// `income`, its revenue. `Train`, `RoadVehicle`, `Ship` and `Aircraft` override it; the
    /// base, which effect and disaster vehicles use, answers `EXPENSES_OTHER`.
    pub(crate) fn get_expense_type(self, income: bool) -> ExpensesType {
        match self.r#type() {
            // `Train::GetExpenseType`.
            VehicleType::VEH_TRAIN => {
                if income {
                    ExpensesType::EXPENSES_TRAIN_REVENUE
                } else {
                    ExpensesType::EXPENSES_TRAIN_RUN
                }
            }
            // `RoadVehicle::GetExpenseType`.
            VehicleType::VEH_ROAD => {
                if income {
                    ExpensesType::EXPENSES_ROADVEH_REVENUE
                } else {
                    ExpensesType::EXPENSES_ROADVEH_RUN
                }
            }
            // `Ship::GetExpenseType`.
            VehicleType::VEH_SHIP => {
                if income {
                    ExpensesType::EXPENSES_SHIP_REVENUE
                } else {
                    ExpensesType::EXPENSES_SHIP_RUN
                }
            }
            // `Aircraft::GetExpenseType`.
            VehicleType::VEH_AIRCRAFT => {
                if income {
                    ExpensesType::EXPENSES_AIRCRAFT_REVENUE
                } else {
                    ExpensesType::EXPENSES_AIRCRAFT_RUN
                }
            }
            _ => ExpensesType::EXPENSES_OTHER,
        }
    }
    /// Store `x_pos`, then `y_pos`.
    pub(crate) fn set_xy(self, x: i32, y: i32) {
        self.set_x_pos(x);
        self.set_y_pos(y);
    }
    /// Store `x_pos`, `y_pos`, then `z_pos`.
    pub(crate) fn set_coordinates(self, x: i32, y: i32, z: i32) {
        self.set_xy(x, y);
        self.set_z_pos(z);
    }
    /// `&Vehicle::cargo_cap`, the live field a caller passes as an output that callbacks may
    /// read between its writes.
    pub(crate) fn cargo_cap_address(self) -> *mut u16 {
        // SAFETY: The record is live (the type's contract); this takes the field's address.
        unsafe { std::ptr::addr_of_mut!((*self.0.as_ptr()).cargo_cap) }
    }
}

impl crate::vehicle::VehicleRef {
    // `Vehicle` members of the record, each read and stored in place.
    record_accessors! {
        self => self.0.as_ptr();
        /// `hash_tile_next`: next vehicle in the tile location hash.
        both hash_tile_next, set_hash_tile_next: *mut VehicleRecord;
        /// `hash_tile_prev`: previous vehicle in the tile location hash.
        both hash_tile_prev, set_hash_tile_prev: *mut *mut VehicleRecord;
        /// `hash_tile_current`: cache of the current hash chain.
        both hash_tile_current, set_hash_tile_current: *mut *mut VehicleRecord;
        /// The ground vehicle owner link; the record is a live train or road vehicle.
        get ground: *mut crate::ground_vehicle::GroundState;
        /// The ship owner link; the record is a live ship.
        get ship: *mut crate::ship_control::ShipState;
        /// The disaster owner link; the record is a live disaster vehicle.
        get disaster: *mut crate::disaster::State;
        /// The effect owner link; the record is a live effect vehicle.
        get effect: *mut crate::effect::State;
        both acceleration, set_acceleration: u8;
        both sprite_cache_last_direction, set_sprite_cache_last_direction: Direction;
        /// `Vehicle` itself, the C++ object of this record.
        @private get shell: *mut OpenTTDVehicleShell;
        /// `Vehicle::index`: the vehicle's index in the pool.
        @public get index: VehicleID;
        /// `Vehicle::tile`: current tile index.
        @public both tile, set_tile: TileIndex;
        both dest_tile, set_dest_tile: TileIndex;
        /// `Vehicle::motion_counter`: counter to occasionally play a vehicle sound.
        both motion_counter, set_motion_counter: u32;
        /// `Vehicle::coord`: graphical bounding box of the vehicle.
        both coord, set_coord: Rect;
        /// `Vehicle::sprite_cache.old_coord`: co-ordinates from the last valid bounding box.
        both old_coord, set_old_coord: Rect;
        /// `Vehicle::bounds`: bounding box of vehicle.
        both bounds, set_bounds: SpriteBounds;
        /// `Vehicle::sprite_cache.revalidate_before_draw`.
        both revalidate_before_draw, set_revalidate_before_draw: bool;
        /// `Vehicle::sprite_cache.is_viewport_candidate`.
        both is_viewport_candidate, set_is_viewport_candidate: bool;
        /// `hash_viewport_next`: next vehicle in the visual location hash.
        both hash_viewport_next, set_hash_viewport_next: *mut VehicleRecord;
        /// `hash_viewport_prev`: previous vehicle in the visual location hash.
        both hash_viewport_prev, set_hash_viewport_prev: *mut *mut VehicleRecord;
        /// `x_pos`: x coordinate.
        @public both x_pos, set_x_pos: i32;
        /// `y_pos`: y coordinate.
        @public both y_pos, set_y_pos: i32;
        /// `z_pos`: z coordinate.
        @public both z_pos, set_z_pos: i32;
        /// `engine_type`: the type of engine used for this vehicle.
        @public both engine_type, set_engine_type: EngineID;
        /// `Vehicle::cur_speed`: current speed.
        @public both cur_speed, set_cur_speed: u16;
        /// `cargo_cap`: total capacity.
        @public both cargo_cap, set_cargo_cap: u16;
        both refit_cap, set_refit_cap: u16;
        both last_station_visited, set_last_station_visited: StationID;
        /// `Vehicle::vcache.cached_max_speed`: maximum speed of the consist.
        @public both cached_max_speed, set_cached_max_speed: u16;
        /// `Vehicle::vcache.cached_cargo_age_period`: number of ticks before carried cargo is
        /// aged.
        both cached_cargo_age_period, set_cached_cargo_age_period: u16;
        /// `Vehicle::cargo_age_counter`: ticks till cargo is aged next.
        both cargo_age_counter, set_cargo_age_counter: u16;
        /// `&v->cargo`: the cargo this vehicle is carrying.
        get cargo: *mut VehicleCargoList;
        /// `Vehicle::type`: type of vehicle.
        @public get r#type: VehicleType;
        /// `subtype`: subtype for the type of vehicle.
        @public both subtype, set_subtype: u8;
        /// `owner`: which company owns the vehicle.
        @public both owner, set_owner: Owner;
        both direction, set_direction: Direction;
        /// `vehstatus`: status of the vehicle.
        @public both vehstatus, set_vehstatus: VehStates;
        both subspeed, set_subspeed: u8;
        both progress, set_progress: u8;
        both tick_counter, set_tick_counter: u8;
        both running_ticks, set_running_ticks: u8;
        both day_counter, set_day_counter: u8;
        /// `Vehicle::breakdown_ctr`: counter for managing breakdown events. @see `Vehicle::HandleBreakdown`
        @public both breakdown_ctr, set_breakdown_ctr: u8;
        /// `Vehicle::profit_this_year`: profit this year << 8, low 8 bits are fract.
        both profit_this_year, set_profit_this_year: i64;
        /// `Vehicle::profit_last_year`: profit last year << 8, low 8 bits are fract.
        both profit_last_year, set_profit_last_year: i64;
        /// `Vehicle::value`: value of the vehicle.
        @public both value, set_value: i64;
        /// `Vehicle::last_loading_tick`: last `TimerGameTick::counter` tick that the vehicle
        /// has stopped at a station and could possibly leave with any cargo loaded.
        both last_loading_tick, set_last_loading_tick: u64;
        /// `Vehicle::build_year`: year the vehicle has been built.
        @public both build_year, set_build_year: CalendarYear;
        /// `Vehicle::age`: age in calendar days.
        @public both age, set_age: CalendarDate;
        /// `Vehicle::economy_age`: age in economy days.
        @public both economy_age, set_economy_age: EconomyDate;
        /// `Vehicle::max_age`: maximum age.
        @public both max_age, set_max_age: CalendarDate;
        /// `Vehicle::date_of_last_service`: last economy date the vehicle had a service at a
        /// depot.
        @public both date_of_last_service, set_date_of_last_service: EconomyDate;
        /// `Vehicle::date_of_last_service_newgrf`: last calendar date the vehicle had a
        /// service at a depot, unchanged by the date cheat to protect `NewGRF` behaviour.
        both date_of_last_service_newgrf, set_date_of_last_service_newgrf: CalendarDate;
        /// `Vehicle::colourmap`: cached colour mapping.
        both colourmap, set_colourmap: crate::gfx_type::PaletteID;
        /// `Vehicle::reliability`: reliability.
        @public both reliability, set_reliability: u16;
        /// `Vehicle::reliability_spd_dec`: reliability decrease speed.
        both reliability_spd_dec, set_reliability_spd_dec: u16;
        /// `Vehicle::unitnumber`: unit number, for display purposes only.
        @public both unitnumber, set_unitnumber: u16;
        /// `Vehicle::random_bits`: bits used for randomized variational spritegroups.
        both random_bits, set_random_bits: u16;
        /// `Vehicle::last_loading_station`: last station the vehicle has stopped at and could
        /// possibly leave from with any cargo loaded.
        both last_loading_station, set_last_loading_station: StationID;
        /// `Vehicle::load_unload_ticks`: ticks to wait before starting next cycle.
        both load_unload_ticks, set_load_unload_ticks: u16;
        /// `Vehicle::group_id`: index of group pool array item.
        @public both group_id, set_group_id: GroupID;
        /// `Vehicle::cargo_payment`: the cargo payment we're currently in.
        both cargo_payment, set_cargo_payment: *mut crate::cargo_payment::CargoPayment;
        /// `Vehicle::breakdown_delay`: counter for managing breakdown length.
        both breakdown_delay, set_breakdown_delay: u8;
        /// `Vehicle::breakdowns_since_last_service`: counter for the amount of breakdowns.
        @public both breakdowns_since_last_service, set_breakdowns_since_last_service: u8;
        /// `Vehicle::breakdown_chance`: current chance of breakdowns.
        both breakdown_chance, set_breakdown_chance: u8;
        /// `Vehicle::spritenum`: currently displayed sprite index.
        both spritenum, set_spritenum: u8;
        /// `Vehicle::waiting_random_triggers`: triggers to be yet matched before
        /// rerandomizing the random bits.
        both waiting_random_triggers, set_waiting_random_triggers: VehicleRandomTriggers;
        /// `Vehicle::cargo_type`: type of cargo this vehicle is carrying.
        @public both cargo_type, set_cargo_type: CargoType;
        /// `Vehicle::cargo_subtype`: used for livery refits (`NewGRF` variations).
        @public both cargo_subtype, set_cargo_subtype: u8;
        /// `Vehicle::trip_occupancy`: occupancy of vehicle of the current trip (updated after
        /// leaving a station).
        @public both trip_occupancy, set_trip_occupancy: i8;
        /// `Vehicle::vcache.cached_vis_effect`: the visual effect to show.
        both cached_vis_effect, set_cached_vis_effect: u8;
        /// `v->sprite_cache.sprite_seq`.
        both sprite_seq, store_sprite_seq: VehicleSpriteSeq;
    }
}

impl crate::vehicle::VehicleRef {
    /// `&v->fill_percent_te_id`, for immediate access.
    #[expect(unsafe_code, reason = "addresses the live record's field")]
    pub(crate) fn fill_percent_te_id_address(self) -> *mut TextEffectID {
        // SAFETY: The live record's field, by address.
        unsafe { &raw mut (*self.0.as_ptr()).fill_percent_te_id }
    }
    /// `Vehicle::name`: the name's bytes, readable until the next store of the name.
    #[expect(unsafe_code, reason = "borrows the live record's name")]
    #[must_use]
    pub fn name(self) -> ByteSpan {
        // SAFETY: The live record's name; the borrow ends with the span's making.
        ByteSpan::of(unsafe { (*self.0.as_ptr()).name.as_slice() })
    }
    /// `v->name = text`; an empty `text` is `v->name.clear()`.
    #[expect(unsafe_code, reason = "assigns the live record's name")]
    pub(crate) fn set_name(self, text: ByteSpan) {
        // SAFETY: The live record's name, and the caller's readable text, which may alias it.
        unsafe { crate::owned_bytes::assign(&raw mut (*self.0.as_ptr()).name, text) };
    }
    /// `Vehicle::CopyVehicleConfigAndStatistics`: copy certain configurations and statistics of
    /// a vehicle after successful autoreplace/renew. The function shall copy everything that
    /// cannot be copied by a command (like orders / group etc), and that shall not be reset for
    /// the new vehicle. `src` is the old vehicle.
    #[expect(
        unsafe_code,
        reason = "copies between two live records' current orders"
    )]
    pub(crate) fn copy_vehicle_config_and_statistics(
        self,
        src: Self,
        s: &(impl crate::company_base::CompanyPoolSource + ?Sized),
    ) {
        self.copy_consist_properties_from(src);

        self.release_unit_number(s);
        self.set_unitnumber(src.unitnumber());

        // SAFETY: The live records' current orders, which may be one.
        unsafe { std::ptr::copy(src.current_order_pointer(), self.current_order_pointer(), 1) };
        self.set_dest_tile(src.dest_tile());

        self.set_profit_this_year(src.profit_this_year());
        self.set_profit_last_year(src.profit_last_year());

        src.set_unitnumber(0);
    }
    /// `v->sprite_cache.sprite_seq.seq[0].sprite`.
    #[expect(unsafe_code, reason = "reads the live record's field")]
    pub(crate) fn first_sprite(self) -> SpriteID {
        // SAFETY: The live record's field, read in place.
        unsafe { (*self.0.as_ptr()).sprite_seq.seq[0].sprite }
    }
    /// `v->sprite_cache.sprite_seq.seq[0].sprite = sprite`.
    #[expect(unsafe_code, reason = "stores the live record's field")]
    pub(crate) fn set_first_sprite(self, sprite: SpriteID) {
        // SAFETY: The live record's field, stored in place.
        unsafe { (*self.0.as_ptr()).sprite_seq.seq[0].sprite = sprite };
    }
    /// `v->cargo.StoredCount()`.
    #[expect(unsafe_code, reason = "reads the live record's cargo list")]
    #[must_use]
    pub fn cargo_stored_count(self) -> u32 {
        // SAFETY: The live record's list; the borrow ends with the count.
        unsafe { (*self.cargo()).stored_count() }
    }
    /// `v->cargo.GetFirstStation()`.
    #[expect(unsafe_code, reason = "reads the live record's cargo list")]
    #[must_use]
    pub fn cargo_first_station(self) -> StationID {
        // SAFETY: The live record's list, whose packets are live; the borrow ends with the read.
        unsafe { (*self.cargo()).get_first_station() }
    }
    /// `v->cargo.GetFeederShare()`.
    #[expect(unsafe_code, reason = "reads the live record's cargo list")]
    #[must_use]
    pub fn cargo_feeder_share(self) -> i64 {
        // SAFETY: The live record's list; the borrow ends with the read.
        unsafe { (*self.cargo()).get_feeder_share() }
    }
    /// `v->sprite_cache.sprite_seq.Set(sprite)`.
    #[expect(unsafe_code, reason = "stores the live record's sequence")]
    pub(crate) fn set_sprite_seq(self, sprite: SpriteID) {
        // SAFETY: The live record's sequence; the borrow ends with the store.
        unsafe { (*self.0.as_ptr()).sprite_seq.set(sprite) };
    }
    /// `v->sprite_cache.sprite_seq.CopyWithoutPalette(src->sprite_cache.sprite_seq)`: copy data
    /// from another vehicle's sprite sequence, while dropping all recolouring information.
    #[expect(unsafe_code, reason = "field-sized copies between two live records")]
    pub(crate) fn copy_sprite_seq_without_palette(self, src: Self) {
        let (v, src) = (self.0.as_ptr(), src.0.as_ptr());
        let count = read_field!(src, sprite_seq.count);
        write_field!(v, sprite_seq.count, count);
        for i in 0..count as usize {
            let sprite = read_field!(src, sprite_seq.seq[i].sprite);
            write_field!(v, sprite_seq.seq[i], PalSpriteID { sprite, pal: 0 });
        }
    }
}

/// The `GroundVehicle::gcache` of a live train or road vehicle part. Each accessor is one
/// field-sized load from the cache in place; the handle lives no longer than the part.
#[derive(Clone, Copy, Debug)]
pub struct GroundCacheRef(*mut crate::ground_vehicle::GroundCache);
impl GroundCacheRef {
    /// The cache of a live train or road vehicle's resolved ground owner.
    #[expect(unsafe_code, reason = "the address of a live ground owner's cache")]
    pub(crate) fn of(ground: *mut crate::ground_vehicle::GroundState) -> Self {
        // SAFETY: Ground shells bind a live owner before controller entries.
        Self(unsafe { std::ptr::addr_of_mut!((*ground).cache) })
    }
    record_accessors! {
        self => self.0;
        /// `gcache.cached_power`: total power of the consist (valid only for the first engine).
        @public get cached_power: u32;
        /// `gcache.cached_weight`: total weight of the consist (valid only for the first engine).
        @public get cached_weight: u32;
        /// `gcache.cached_max_te`: maximum tractive effort of consist (valid only for the first engine).
        @public get cached_max_te: u32;
        /// `gcache.cached_veh_length`: length of this vehicle in 1/8 tile units.
        @public both cached_veh_length, set_cached_veh_length: u8;
        /// `gcache.cached_total_length`: length of the whole vehicle (valid only for the first engine).
        @public both cached_total_length, set_cached_total_length: u16;
        /// `gcache.last_speed`: the last speed we did display, so we only have to redraw when this
        /// changes.
        get last_speed: u16;
        get cached_max_track_speed: u16;
        both first_engine, set_first_engine: EngineID as base;
    }
}

#[cfg(test)]
mod record_tests {
    use super::*;
    use crate::vehicle::VehicleRef;

    extern "C" fn exit_on_any_call(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        std::process::exit(87);
    }

    /// `VehicleSpriteSeq::operator==` compares the count and the entries in use, not what an
    /// earlier, longer sequence left behind them.
    #[test]
    fn sprite_sequences_compare_only_the_entries_in_use() {
        let mut fresh = VehicleSpriteSeq::EMPTY;
        fresh.push(700, 0);
        let mut reused = VehicleSpriteSeq::EMPTY;
        reused.push(1, 2);
        reused.push(3, 4);
        reused.set(700);
        assert_eq!(reused.seq[1], PalSpriteID { sprite: 3, pal: 4 });
        assert_eq!(fresh, reused);
        reused.push(701, 0);
        assert_ne!(fresh, reused);
        fresh.push(701, 1);
        assert_ne!(fresh, reused);
    }

    /// A private train chain of `subtypes`, linked in order.
    fn chain(subtypes: &[u8]) -> Vec<VehicleRef> {
        let records: Vec<_> = subtypes
            .iter()
            .map(|&subtype| {
                let record = VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_TRAIN);
                // SAFETY: Each record is privately owned through its test.
                unsafe { (*record).subtype = subtype };
                VehicleRef::of(record)
            })
            .collect();
        for pair in records.windows(2) {
            // SAFETY: Both records remain live through the test.
            unsafe { set_next(pair[0].0.as_ptr(), pair[1].0.as_ptr()) };
        }
        records
    }

    fn release(records: Vec<VehicleRef>) {
        for record in records {
            // SAFETY: No traversal follows these private records after cleanup.
            unsafe { VehicleRecord::delete(record.0.as_ptr()) };
        }
    }

    /// A new record holds the original member initialisers and `Vehicle::Vehicle`'s writes for
    /// the members the record took from the shell (`vehicle_base.h`, `vehicle.cpp`):
    /// `group_id` is `DEFAULT_GROUP`, `last_loading_station` `StationID::Invalid()`,
    /// `colourmap` `PAL_NONE` (0), `index` the invalid ID until the shell stores its own,
    /// `fill_percent_te_id` `INVALID_TE_ID`, and every other one is zero, empty or null, the
    /// consist's interval included.
    #[test]
    #[expect(unsafe_code, reason = "reads and releases the test's own record")]
    fn a_new_record_holds_the_original_defaults_of_the_moved_members() {
        let record = VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_TRAIN);
        let v = VehicleRef::of(record);
        assert_eq!(v.group_id(), GroupID::DEFAULT_GROUP);
        assert_eq!(v.last_loading_station(), StationID::Invalid);
        // SAFETY: The test's own record.
        let colourmap = unsafe { (*record).colourmap };
        assert_eq!(colourmap, 0);
        assert_eq!(
            (v.profit_this_year(), v.profit_last_year(), v.value()),
            (0, 0, 0)
        );
        assert_eq!(v.last_loading_tick(), 0);
        assert_eq!(
            (
                v.build_year().base(),
                v.age().base(),
                v.economy_age().base(),
                v.max_age().base(),
                v.date_of_last_service().base(),
                v.date_of_last_service_newgrf().base(),
            ),
            (0, 0, 0, 0, 0, 0)
        );
        assert_eq!(
            (
                v.reliability(),
                v.reliability_spd_dec(),
                v.unitnumber(),
                v.random_bits(),
                v.load_unload_ticks(),
            ),
            (0, 0, 0, 0, 0)
        );
        assert_eq!(
            (
                v.breakdown_delay(),
                v.breakdowns_since_last_service(),
                v.breakdown_chance(),
                v.spritenum(),
                v.waiting_random_triggers().base(),
                v.cargo_type().base(),
                v.cargo_subtype(),
            ),
            (0, 0, 0, 0, 0, 0, 0)
        );
        // SAFETY: The test's own record.
        let trip_occupancy = unsafe { (*record).trip_occupancy };
        assert_eq!(trip_occupancy, 0);
        assert_eq!(v.cached_vis_effect(), 0);
        assert_eq!(v.index(), VehicleID::Invalid);
        assert!(v.cargo_payment().is_null());
        // SAFETY: The record's fresh states, released with it below.
        unsafe {
            assert_eq!(*v.fill_percent_te_id_address(), 0xFFFF);
            assert_eq!(v.name().bytes(), b"");
            assert_eq!((*v.cargo()).packets().count(), 0);
            let cache = &(*record).grf_cache;
            assert_eq!(cache.cache_valid, 0);
            assert_eq!((*(*record).consist).service_interval, 0);
            let orders = &*(*record).orders;
            assert!(orders.orders.is_null());
            assert!(orders.next_shared.is_null() && orders.previous_shared.is_null());
            let order = &orders.current_order;
            assert_eq!((order.r#type, order.flags, order.dest), (0, 0, 0));
            assert_eq!(order.refit_cargo, CargoType::CARGO_NO_REFIT.base());
            assert_eq!((order.wait_time, order.travel_time), (0, 0));
            assert_eq!(order.max_speed, u16::MAX);
            VehicleRecord::delete(record);
        }
    }

    /// The vehicle types, `VEH_INVALID` included.
    const KINDS: [VehicleType; 7] = [
        VehicleType::VEH_TRAIN,
        VehicleType::VEH_ROAD,
        VehicleType::VEH_SHIP,
        VehicleType::VEH_AIRCRAFT,
        VehicleType::VEH_EFFECT,
        VehicleType::VEH_DISASTER,
        VehicleType::VEH_INVALID,
    ];
    /// The states a record points at, by member name.
    #[expect(unsafe_code, reason = "borrows the test's live record")]
    fn states(record: *const VehicleRecord) -> [(&'static str, *const u8); 10] {
        // SAFETY: The test's live record.
        let r = unsafe { &*record };
        [
            ("ground", r.ground.cast_const().cast()),
            ("train", r.train.cast_const().cast()),
            ("road", r.road.cast_const().cast()),
            ("aircraft", r.aircraft.cast_const().cast()),
            ("ship", r.ship.cast_const().cast()),
            ("disaster", r.disaster.cast_const().cast()),
            ("effect", r.effect.cast_const().cast()),
            ("consist", r.consist.cast_const().cast()),
            ("orders", r.orders.cast_const().cast()),
            ("cargo", r.cargo.cast_const().cast()),
        ]
    }

    /// A new record holds the state its type's shell class declared and no other, each with
    /// that class's member initialisers (`ground_vehicle.hpp`, `train.h`, `roadveh.h`,
    /// `aircraft.h`, `ship.h`, `disaster_vehicle.h`): those that are not zero are
    /// checked here, where no building or loading has overwritten them.
    #[test]
    #[expect(unsafe_code, reason = "reads and releases the test's own records")]
    fn a_new_record_holds_the_states_of_its_type_with_their_original_defaults() {
        for kind in KINDS {
            let record = VehicleRecord::new(std::ptr::null_mut(), kind);
            let held: Vec<_> = states(record)
                .into_iter()
                .filter_map(|(name, state)| (!state.is_null()).then_some(name))
                .collect();
            // SAFETY: The test's live record; each state belongs to the type matched.
            unsafe {
                // `SpecializedVehicle`'s constructor, which the base type does not run.
                let count = u32::from(kind != VehicleType::VEH_INVALID);
                assert_eq!((*record).sprite_seq.count, count);
                match kind {
                    VehicleType::VEH_TRAIN => {
                        assert_eq!(held, ["ground", "train", "consist", "orders", "cargo"]);
                        let ground = &*(*record).ground;
                        assert_eq!(ground.cache.first_engine, EngineID::Invalid.base());
                    }
                    VehicleType::VEH_ROAD => {
                        assert_eq!(held, ["ground", "road", "consist", "orders", "cargo"]);
                        let ground = &*(*record).ground;
                        assert_eq!(ground.cache.first_engine, EngineID::Invalid.base());
                        let road = &*(*record).road;
                        assert_eq!(road.roadtype, crate::road_type::RoadType::INVALID_ROADTYPE);
                        assert_eq!(road.disaster_vehicle, VehicleID::Invalid);
                    }
                    VehicleType::VEH_SHIP => {
                        assert_eq!(held, ["ship", "consist", "orders", "cargo"]);
                        let ship = crate::ship_control::Ship::of(VehicleRef::of(record));
                        assert_eq!(ship.rotation(), Direction::INVALID_DIR);
                    }
                    VehicleType::VEH_AIRCRAFT => {
                        assert_eq!(held, ["aircraft", "consist", "orders", "cargo"]);
                        let aircraft = &*(*record).aircraft;
                        assert_eq!(aircraft.targetairport, StationID::Invalid);
                        assert_eq!(aircraft.last_direction, Direction::INVALID_DIR);
                    }
                    VehicleType::VEH_EFFECT => {
                        assert_eq!(held, ["effect", "consist", "orders", "cargo"]);
                    }
                    VehicleType::VEH_DISASTER => {
                        assert_eq!(held, ["disaster", "consist", "orders", "cargo"]);
                        let disaster = &*(*record).disaster;
                        assert_eq!(disaster.big_ufo_destroyer_target, VehicleID::Invalid.base());
                    }
                    _ => assert_eq!(held, ["consist", "orders", "cargo"]),
                }
                VehicleRecord::delete(record);
            }
        }
    }

    /// Deleting a record frees each state it holds once: a forgotten one would only leak, which
    /// no scenario or sanitizer run reports.
    #[test]
    #[expect(unsafe_code, reason = "releases the test's own records")]
    fn a_deleted_record_frees_each_of_its_states_once() {
        for kind in KINDS {
            for watched in 0..10 {
                let record = VehicleRecord::new(std::ptr::null_mut(), kind);
                let (name, state) = states(record)[watched];
                // SAFETY: The test's own record, deleted once.
                let delete = || unsafe { VehicleRecord::delete(record) };
                if state.is_null() {
                    delete();
                } else {
                    let frees = crate::test_alloc::frees_during(state, delete);
                    assert_eq!(frees, 1, "{kind:?} {name}");
                }
            }
        }
    }

    /// Deleting a record also frees its name and deletes the packets left in its cargo list, as
    /// `~std::string` and `~CargoList` did.
    #[test]
    #[expect(unsafe_code, reason = "fills and releases the test's own record")]
    fn a_deleted_record_frees_its_name_and_the_packets_of_its_cargo() {
        let _pool = crate::cargo_storage::tests::packets();
        let record = VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_SHIP);
        let v = VehicleRef::of(record);
        v.set_name(ByteSpan::of(b"Endeavour"));
        // SAFETY: The record's own list and a fresh packet.
        unsafe {
            VehicleCargoList::append(
                v.cargo(),
                crate::cargo_storage::tests::station_cargo(3, 0, 0),
                crate::cargopacket::MoveToAction::MTA_KEEP,
            );
        };
        assert_eq!(crate::cargopacket::CARGOPACKET_POOL.num_items(), 1);
        // SAFETY: The test's own record, deleted once.
        let delete = || unsafe { VehicleRecord::delete(record) };
        assert_eq!(crate::test_alloc::frees_during(v.name().data, delete), 1);
        assert_eq!(crate::cargopacket::CARGOPACKET_POOL.num_items(), 0);
    }

    /// `Vehicle::CopyConsistPropertiesFrom` copies the name with the consist's properties, and
    /// a vehicle copied onto itself keeps both (`vehicle.cpp`, `base_consist.cpp`).
    #[test]
    #[expect(unsafe_code, reason = "reads the names of the test's own records")]
    fn copying_consist_properties_copies_the_name_and_onto_itself_changes_nothing() {
        let records = chain(&[0, 0]);
        let [new, old] = records[..] else {
            unreachable!("two records were made");
        };
        old.set_name(ByteSpan::of(b"Flying Scotsman"));
        old.set_service_interval(150);
        new.set_name(ByteSpan::of(b"Unnamed"));
        for (src, expected, interval) in [
            (new, &b"Unnamed"[..], 0),
            (old, &b"Flying Scotsman"[..], 150),
        ] {
            new.copy_consist_properties_from(src);
            // SAFETY: The live record's name.
            assert_eq!(unsafe { new.name().bytes() }, expected);
            assert_eq!(new.get_service_interval(), interval);
        }
        // SAFETY: As above.
        assert_eq!(unsafe { old.name().bytes() }, b"Flying Scotsman");
        release(records);
    }

    /// `VehicleSpriteSeq::CopyWithoutPalette` (`vehicle_base.h`): the count and the active
    /// sprites are copied, their palettes cleared, and the entries past the count left alone.
    #[test]
    #[expect(unsafe_code, reason = "reads and writes the test's own records")]
    fn copy_without_palette_clears_active_palettes_and_leaves_the_tail() {
        let records = chain(&[0, 0]);
        let [shadow, aircraft] = records[..] else {
            unreachable!("two records were made");
        };
        let sequence = |first: u32, count| VehicleSpriteSeq {
            seq: std::array::from_fn(|i| {
                let i = u32::try_from(i).unwrap();
                PalSpriteID {
                    sprite: first + i,
                    pal: first + 50 + i,
                }
            }),
            count,
        };
        // SAFETY: The test's live records.
        let copied = unsafe {
            (*aircraft.0.as_ptr()).sprite_seq = sequence(1000, 3);
            (*shadow.0.as_ptr()).sprite_seq = sequence(2000, 8);
            shadow.copy_sprite_seq_without_palette(aircraft);
            (*shadow.0.as_ptr()).sprite_seq
        };
        assert_eq!(copied.count, 3);
        let entries = copied.seq.map(|entry| (entry.sprite, entry.pal));
        assert_eq!(entries[..3], [(1000, 0), (1001, 0), (1002, 0)]);
        assert_eq!(
            entries[3..],
            [
                (2003, 2053),
                (2004, 2054),
                (2005, 2055),
                (2006, 2056),
                (2007, 2057)
            ]
        );
        release(records);
    }

    /// `Vehicle::ShiftDates` adds the interval to `date_of_last_service`, never below day 0,
    /// and leaves `date_of_last_service_newgrf` alone, for each vehicle.
    #[test]
    fn shift_dates_moves_the_economy_service_date_and_clamps_it_at_zero() {
        let records = chain(&[0, 0]);
        let [first, second] = records[..] else {
            unreachable!()
        };
        for (v, date, newgrf) in [(first, 400, 401), (second, 30, 31)] {
            v.set_date_of_last_service(EconomyDate::from_base(date));
            v.set_date_of_last_service_newgrf(CalendarDate::from_base(newgrf));
        }
        for v in [first, second] {
            v.shift_dates(EconomyDate::from_base(-366));
        }
        assert_eq!(first.date_of_last_service().base(), 34);
        assert_eq!(second.date_of_last_service().base(), 0, "clamped at zero");
        for v in [first, second] {
            v.shift_dates(EconomyDate::from_base(100));
        }
        assert_eq!(first.date_of_last_service().base(), 134);
        assert_eq!(second.date_of_last_service().base(), 100);
        assert_eq!(
            (
                first.date_of_last_service_newgrf().base(),
                second.date_of_last_service_newgrf().base()
            ),
            (401, 31),
            "the NewGRF date stays"
        );
        release(records);
    }

    /// `IsPrimaryVehicle` over each type's override: `IsFrontEngine()` for trains and road
    /// vehicles (`train.h`, `roadveh.h`), `true` for ships (`ship.h`), `IsNormalAircraft()`
    /// for aircraft (`aircraft.h`) and the base's `false` for effect and disaster vehicles.
    #[test]
    fn is_primary_vehicle_takes_each_types_override() {
        let front = 1 << GroundVehicleSubtypeFlags::GVSF_FRONT.0;
        let wagon = 1 << GroundVehicleSubtypeFlags::GVSF_WAGON.0;
        // `AIR_HELICOPTER` 0, `AIR_AIRCRAFT` 2, `AIR_SHADOW` 4 and `AIR_ROTOR` 6.
        for (kind, subtype, primary) in [
            (VehicleType::VEH_TRAIN, front, true),
            (VehicleType::VEH_TRAIN, wagon, false),
            (VehicleType::VEH_ROAD, front, true),
            (VehicleType::VEH_ROAD, 0, false),
            (VehicleType::VEH_SHIP, 0, true),
            (VehicleType::VEH_AIRCRAFT, 0, true),
            (VehicleType::VEH_AIRCRAFT, 2, true),
            (VehicleType::VEH_AIRCRAFT, 4, false),
            (VehicleType::VEH_AIRCRAFT, 6, false),
            (VehicleType::VEH_EFFECT, front, false),
            (VehicleType::VEH_DISASTER, front, false),
        ] {
            let record = VehicleRecord::new(std::ptr::null_mut(), kind);
            let v = VehicleRef::of(record);
            v.set_subtype(subtype);
            assert_eq!(
                v.is_primary_vehicle(),
                primary,
                "{kind:?} subtype {subtype}"
            );
            // SAFETY: The test's own record, deleted once.
            unsafe { VehicleRecord::delete(record) };
        }
    }

    /// `GetNextArticulatedPart` asserts `HasArticulatedPart()`. Under this test's
    /// recording policy, which returns from a failed assertion, it then returns
    /// `Next()`.
    #[test]
    fn next_articulated_part_asserts_that_one_follows() {
        crate::services_assert::isolate_test!(isolate_test_record);
        let articulated = crate::ground_vehicle::set_articulated_part(0);
        let records = chain(&[0, articulated, 0]);
        let [engine, part, wagon] = records[..] else {
            unreachable!()
        };
        assert_eq!(engine.get_next_articulated_part(), Some(part));
        assert_eq!(crate::services_assert::failure_count(), 0);
        assert_eq!(part.get_next_articulated_part(), Some(wagon));
        assert_eq!(crate::services_assert::failure_count(), 1);
        assert_eq!(wagon.get_next_articulated_part(), None);
        assert_eq!(crate::services_assert::failure_count(), 2);
        release(records);
    }

    /// `SetNext` asserts `this != next` before it links anything: linking a
    /// vehicle to itself reaches the native assertion, which here ends the process.
    #[test]
    fn set_next_asserts_against_a_self_link() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        let records = chain(&[0]);
        // SAFETY: The record stays live; the failed assertion ends the process.
        unsafe { set_next(records[0].0.as_ptr(), records[0].0.as_ptr()) };
        unreachable!("set_next returned past its failed self-link assertion");
    }

    /// Linking two distinct vehicles makes no assertion call.
    #[test]
    fn set_next_of_distinct_vehicles_makes_no_assertion_call() {
        crate::services_assert::isolate_test!(isolate_test_check, exit_on_any_call);
        let records = chain(&[0, 0]);
        assert_eq!(records[0].next(), Some(records[1]));
        release(records);
    }

    #[test]
    fn train_units_skip_articulated_parts_and_one_rear_head() {
        use crate::vehicle::VehicleRef;
        let articulated = crate::ground_vehicle::set_articulated_part(0);
        let rear = crate::ground_vehicle::set_multiheaded(0);
        let engine = crate::ground_vehicle::set_engine(0);
        let records: Vec<_> = [
            engine,
            articulated,
            rear,
            0,
            articulated,
            engine,
            rear,
            rear,
        ]
        .into_iter()
        .map(|subtype| {
            let record = VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_TRAIN);
            // SAFETY: Each record is privately owned through this test.
            unsafe { (*record).subtype = subtype };
            VehicleRef::of(record)
        })
        .collect();
        for pair in records.windows(2) {
            // SAFETY: Both records remain live through traversal and cleanup.
            unsafe { set_next(pair[0].0.as_ptr(), pair[1].0.as_ptr()) };
        }
        let expected = [
            (Some(3), None),
            (Some(3), Some(0)),
            (Some(3), Some(0)),
            (Some(5), Some(0)),
            (Some(5), Some(3)),
            (Some(7), Some(3)),
            (None, Some(5)),
            (None, Some(5)),
        ];
        for (record, (next, previous)) in records.iter().zip(expected) {
            assert_eq!(
                record.next_unit().map(|v| v.0.as_ptr()),
                next.map(|i| records[i].0.as_ptr())
            );
            assert_eq!(
                record.previous_unit().map(|v| v.0.as_ptr()),
                previous.map(|i| records[i].0.as_ptr())
            );
        }
        for record in records {
            // SAFETY: No traversal follows these private records after cleanup.
            unsafe { VehicleRecord::delete(record.0.as_ptr()) };
        }
    }

    #[test]
    fn set_next_detaches_old_suffix_and_new_predecessor() {
        let records: Vec<_> = (0..5)
            .map(|_| VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_TRAIN))
            .collect();
        let [head, old, tail, other, attached] = records[..] else {
            unreachable!()
        };
        // SAFETY: These private allocations stay live through all chain operations.
        unsafe {
            set_next(head, old);
            set_next(old, tail);
            set_next(other, attached);
            set_next(head, attached);
            assert_eq!((*head).next, attached);
            assert_eq!((*attached).previous, head);
            assert_eq!((*attached).first, head);
            assert!((*other).next.is_null());
            assert!((*old).previous.is_null());
            assert_eq!((*old).first, old);
            assert_eq!((*tail).first, old);
            assert_eq!((*tail).previous, old);

            set_next(head, tail);
            assert!((*old).next.is_null());
            assert_eq!((*tail).previous, head);
            assert_eq!((*tail).first, head);
            assert!((*attached).previous.is_null());
            assert_eq!((*attached).first, attached);

            set_next(head, std::ptr::null_mut());
            assert!((*head).next.is_null());
            assert!((*tail).previous.is_null());
            assert_eq!((*tail).first, tail);
            for record in records {
                VehicleRecord::delete(record);
            }
        }
    }

    /// `CountVehiclesInChain` counts the given vehicle and each `Next()` after it.
    #[test]
    fn count_vehicles_in_chain_counts_from_the_given_vehicle_to_the_end() {
        let records: Vec<_> = (0..4)
            .map(|_| VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_TRAIN))
            .collect();
        for pair in records.windows(2) {
            // SAFETY: The test's fresh records.
            unsafe { (*pair[0]).next = pair[1] };
        }
        for (&record, remaining) in records.iter().zip((1..=4u32).rev()) {
            assert_eq!(
                crate::vehicle_func::count_vehicles_in_chain(VehicleRef::of(record)),
                remaining
            );
        }
        for record in records {
            // SAFETY: Each record came from `openttd_rust_vehicle_record_new`.
            unsafe { VehicleRecord::delete(record) };
        }
    }
}
