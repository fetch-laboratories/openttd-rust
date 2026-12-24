/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Class that handles all order related functions (`script/api/script_order.cpp`): the order
//! queries, the order rules, and the preconditions and arguments of the command wrappers.
//!
//! A script counts only the manual orders of a vehicle ([`OrderPosition`]); the game's index
//! counts the implicit ones too. Each entry resolves its vehicle once, through
//! [`get_primary_vehicle`]: the original's repeated `IsValidVehicleOrder` calls have no write
//! between them, and the first of them sets the only error they can set. The functions that
//! take a [`VehicleRef`] are the parts of the originals behind that check. A record a lookup
//! returns is live, and the caller holds the game-state mutex.

use crate::base_station_base::{self, BaseStation, Station, Waypoint};
use crate::bitmath_func::{gb, has_at_most_one_bit};
use crate::cargo_type::CargoType;
use crate::depot_base::DepotRef;
use crate::depot_type::DepotID;
use crate::map_func::World;
use crate::order_type::{
    CloneOptions, DestinationID, ModifyOrderFlags, OrderConditionComparator,
    OrderConditionVariable, OrderDepotAction, OrderDepotActionFlag, OrderDepotActionFlags,
    OrderDepotTypeFlag, OrderDepotTypeFlags, OrderLoadType, OrderNonStopFlag, OrderNonStopFlags,
    OrderStopLocation, OrderType, OrderUnloadType, VehicleOrderID,
};
use crate::orders::{
    CmdCloneOrder, CmdDeleteOrder, CmdInsertOrder, CmdModifyOrder, CmdMoveOrder, CmdOrderRefit,
    CmdSkipToOrder, Order, OrderListRef, OrderView,
};
use crate::road_map::RoadTileType;
use crate::script_cargo::is_valid_cargo;
use crate::script_error::{enforce_company_mode_valid, enforce_precondition};
use crate::script_host::{self, Services};
use crate::script_map::{distance_manhattan, distance_square};
use crate::script_object::CommandPlan;
use crate::script_tile::is_station_tile;
use crate::script_vehicle::{VehicleType, get_primary_vehicle};
use crate::services_assert::native_assert;
use crate::station_base::{
    Airport, AirportHangars, airport_has_hangar, get_primary_road_stop, tile_belongs_to_airport,
    tile_belongs_to_rail_station_in,
};
use crate::station_type::RoadStopType;
use crate::tile_type::{TileIndex, TileType};
use crate::vehicle::VehicleRef;
use crate::vehicle_type::{VehicleID, VehicleType as GameVehicleType};

/// `ScriptOrder::ScriptOrderFlags`: flags that can be used to modify the behaviour of orders.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptOrderFlags(u32);
impl ScriptOrderFlags {
    /// Just go to the station/depot, stop unload if possible and load if needed.
    pub const OF_NONE: Self = Self(0);
    /// Do not stop at the stations that are passed when going to the destination. Only for
    /// trains and road vehicles.
    pub const OF_NON_STOP_INTERMEDIATE: Self = Self(1 << 0);
    /// Do not stop at the destination station. Only for trains and road vehicles.
    pub const OF_NON_STOP_DESTINATION: Self = Self(1 << 1);
    /// Always unload the vehicle; only for stations.
    pub const OF_UNLOAD: Self = Self(1 << 2);
    /// Transfer instead of deliver the goods; only for stations.
    pub const OF_TRANSFER: Self = Self(1 << 3);
    /// Never unload the vehicle; only for stations.
    pub const OF_NO_UNLOAD: Self = Self(1 << 4);
    /// Wait till the vehicle is fully loaded; only for stations.
    pub const OF_FULL_LOAD: Self = Self(2 << 5);
    /// Wait till at least one cargo of the vehicle is fully loaded; only for stations.
    pub const OF_FULL_LOAD_ANY: Self = Self(3 << 5);
    /// Do not load any cargo; only for stations.
    pub const OF_NO_LOAD: Self = Self(1 << 7);
    /// Service the vehicle when needed, otherwise skip this order; only for depots.
    pub const OF_SERVICE_IF_NEEDED: Self = Self(1 << 2);
    /// Stop in the depot instead of only go there for servicing; only for depots.
    pub const OF_STOP_IN_DEPOT: Self = Self(1 << 3);
    /// Go to nearest depot.
    pub const OF_GOTO_NEAREST_DEPOT: Self = Self(1 << 8);
    /// All flags related to non-stop settings.
    pub const OF_NON_STOP_FLAGS: Self =
        Self(Self::OF_NON_STOP_INTERMEDIATE.0 | Self::OF_NON_STOP_DESTINATION.0);
    /// All flags related to unloading.
    pub const OF_UNLOAD_FLAGS: Self =
        Self(Self::OF_TRANSFER.0 | Self::OF_UNLOAD.0 | Self::OF_NO_UNLOAD.0);
    /// All flags related to loading.
    pub const OF_LOAD_FLAGS: Self =
        Self(Self::OF_FULL_LOAD.0 | Self::OF_FULL_LOAD_ANY.0 | Self::OF_NO_LOAD.0);
    /// All flags related to depots.
    pub const OF_DEPOT_FLAGS: Self = Self(
        Self::OF_SERVICE_IF_NEEDED.0 | Self::OF_STOP_IN_DEPOT.0 | Self::OF_GOTO_NEAREST_DEPOT.0,
    );
    /// For marking invalid order flags.
    pub const OF_INVALID: Self = Self(0xFFFF);
}
crate::base_bitset_type::impl_bitset_ops!(ScriptOrderFlags);

/// `GB(order_flags, start, count)`, at most the eight bits of a game order's flag set.
#[expect(
    clippy::cast_possible_truncation,
    reason = "ScriptOrder::InsertOrder's static_casts of two and three bits"
)]
const fn gb_flags(order_flags: ScriptOrderFlags, start: u8, count: u8) -> u8 {
    gb(order_flags.0, start, count) as u8
}

/// `ScriptOrder::OrderPosition`: different constants related to the order position; any other
/// value is the index of a manual order.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct OrderPosition(i32);
impl OrderPosition {
    /// Constant that gets resolved to the current order.
    pub const ORDER_CURRENT: Self = Self(0xFF);
    /// An invalid order.
    pub const ORDER_INVALID: Self = Self(-1);
}

/// `ScriptOrder::StopLocation`: where to stop trains in a station that's longer than the
/// train.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct StopLocation(i32);
impl StopLocation {
    /// Stop the train as soon as it's completely in the station.
    pub const STOPLOCATION_NEAR: Self = Self::of(OrderStopLocation::NearEnd);
    /// Stop the train at the far end of the station.
    pub const STOPLOCATION_FAR: Self = Self::of(OrderStopLocation::FarEnd);
    /// An invalid stop location.
    pub const STOPLOCATION_INVALID: Self = Self(-1);

    const fn of(stop_location: OrderStopLocation) -> Self {
        Self(stop_location.to_underlying() as i32)
    }
}

/// `ScriptOrder::OrderCondition`: all conditions a conditional order can depend on.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct OrderCondition(i32);
impl OrderCondition {
    /// Skip based on the amount of load, value is in tons.
    pub const OC_LOAD_PERCENTAGE: Self = Self::of(OrderConditionVariable::LoadPercentage);
    /// Skip based on the reliability, value is percent (0..100).
    pub const OC_RELIABILITY: Self = Self::of(OrderConditionVariable::Reliability);
    /// Skip based on the maximum reliability. Value in percent.
    pub const OC_MAX_RELIABILITY: Self = Self::of(OrderConditionVariable::MaxReliability);
    /// Skip based on the maximum speed.
    pub const OC_MAX_SPEED: Self = Self::of(OrderConditionVariable::MaxSpeed);
    /// Skip based on the age, value is in calendar-years.
    pub const OC_AGE: Self = Self::of(OrderConditionVariable::Age);
    /// Skip when the vehicle requires service, no value.
    pub const OC_REQUIRES_SERVICE: Self = Self::of(OrderConditionVariable::RequiresService);
    /// Always skip, no compare function, no value.
    pub const OC_UNCONDITIONALLY: Self = Self::of(OrderConditionVariable::Unconditionally);
    /// Skip based on the remaining lifetime in calendar-years.
    pub const OC_REMAINING_LIFETIME: Self = Self::of(OrderConditionVariable::RemainingLifetime);
    /// An invalid condition, do not use.
    pub const OC_INVALID: Self = Self(-1);

    const fn of(variable: OrderConditionVariable) -> Self {
        Self(variable.to_underlying() as i32)
    }
}

/// `ScriptOrder::CompareFunction`: comparators for conditional orders.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CompareFunction(i32);
impl CompareFunction {
    /// Skip if both values are equal.
    pub const CF_EQUALS: Self = Self::of(OrderConditionComparator::Equal);
    /// Skip if the value is more or equal to the limit.
    pub const CF_MORE_EQUALS: Self = Self::of(OrderConditionComparator::MoreThanOrEqual);
    /// Skip if the variable is true.
    pub const CF_IS_TRUE: Self = Self::of(OrderConditionComparator::IsTrue);
    /// Skip if the variable is false.
    pub const CF_IS_FALSE: Self = Self::of(OrderConditionComparator::IsFalse);
    /// Invalid compare function, do not use.
    pub const CF_INVALID: Self = Self(-1);

    const fn of(comparator: OrderConditionComparator) -> Self {
        Self(comparator.to_underlying() as i32)
    }
}

/// `GetOrderTypeByTile`: gets the order type given a tile; `OT_END` when there is no order.
pub(crate) fn get_order_type_by_tile(w: &World<'_>, t: TileIndex) -> OrderType {
    if !w.is_valid_tile(t) {
        return OrderType::OT_END;
    }

    match w.kind(t) {
        TileType::MP_STATION => {
            if w.is_buoy(t) || w.is_rail_waypoint(t) || w.is_road_waypoint(t) {
                return OrderType::OT_GOTO_WAYPOINT;
            }
            if crate::station_map::is_hangar_in(w, t, crate::newgrf_airport::runtime()) {
                return OrderType::OT_GOTO_DEPOT;
            }
            return OrderType::OT_GOTO_STATION;
        }

        TileType::MP_WATER if w.is_ship_depot(t) => return OrderType::OT_GOTO_DEPOT,
        TileType::MP_ROAD if w.get_road_tile_type(t) == RoadTileType::Depot => {
            return OrderType::OT_GOTO_DEPOT;
        }
        TileType::MP_RAILWAY if w.is_rail_depot(t) => return OrderType::OT_GOTO_DEPOT,
        _ => {}
    }

    OrderType::OT_END
}

/// `ScriptOrder::AreOrderFlagsValid`: checks whether the given combination of flags is valid
/// for the given destination.
pub(crate) fn are_order_flags_valid(
    w: &World<'_>,
    destination: TileIndex,
    order_flags: ScriptOrderFlags,
) -> bool {
    let flags = order_flags.0;
    let ot = if flags & ScriptOrderFlags::OF_GOTO_NEAREST_DEPOT.0 != 0 {
        OrderType::OT_GOTO_DEPOT
    } else {
        get_order_type_by_tile(w, destination)
    };
    match ot {
        OrderType::OT_GOTO_STATION => {
            (flags
                & !(ScriptOrderFlags::OF_NON_STOP_FLAGS.0
                    | ScriptOrderFlags::OF_UNLOAD_FLAGS.0
                    | ScriptOrderFlags::OF_LOAD_FLAGS.0))
                == 0
                /* Test the different mutual exclusive flags. */
                && has_at_most_one_bit(u64::from(
                    flags
                        & (ScriptOrderFlags::OF_TRANSFER.0
                            | ScriptOrderFlags::OF_UNLOAD.0
                            | ScriptOrderFlags::OF_NO_UNLOAD.0),
                ))
                && has_at_most_one_bit(u64::from(
                    flags & (ScriptOrderFlags::OF_NO_UNLOAD.0 | ScriptOrderFlags::OF_NO_LOAD.0),
                ))
                && has_at_most_one_bit(u64::from(
                    flags & (ScriptOrderFlags::OF_FULL_LOAD.0 | ScriptOrderFlags::OF_NO_LOAD.0),
                ))
                /* "Full load any" is "Full load" plus a bit. On its own that bit is invalid. */
                && ((flags & ScriptOrderFlags::OF_FULL_LOAD_ANY.0)
                    != (ScriptOrderFlags::OF_FULL_LOAD_ANY.0 & !ScriptOrderFlags::OF_FULL_LOAD.0))
        }

        OrderType::OT_GOTO_DEPOT => {
            (flags & !(ScriptOrderFlags::OF_NON_STOP_FLAGS.0 | ScriptOrderFlags::OF_DEPOT_FLAGS.0))
                == 0
                && ((flags & ScriptOrderFlags::OF_SERVICE_IF_NEEDED.0) == 0
                    || (flags & ScriptOrderFlags::OF_STOP_IN_DEPOT.0) == 0)
        }

        OrderType::OT_GOTO_WAYPOINT => (flags & !ScriptOrderFlags::OF_NON_STOP_FLAGS.0) == 0,
        _ => false,
    }
}

/// `ScriptOrder::IsValidConditionalOrder`: checks whether the given combination of condition
/// and compare function is valid.
pub(crate) fn is_valid_conditional_order(
    condition: OrderCondition,
    compare: CompareFunction,
) -> bool {
    match condition {
        OrderCondition::OC_LOAD_PERCENTAGE
        | OrderCondition::OC_RELIABILITY
        | OrderCondition::OC_MAX_RELIABILITY
        | OrderCondition::OC_MAX_SPEED
        | OrderCondition::OC_AGE
        | OrderCondition::OC_REMAINING_LIFETIME => {
            compare >= CompareFunction::CF_EQUALS && compare <= CompareFunction::CF_MORE_EQUALS
        }

        OrderCondition::OC_REQUIRES_SERVICE => {
            compare == CompareFunction::CF_IS_TRUE || compare == CompareFunction::CF_IS_FALSE
        }

        OrderCondition::OC_UNCONDITIONALLY => true,

        _ => false,
    }
}

/// `v->GetNumManualOrders()` as the `int` the original's comparisons promote it to.
fn num_manual_orders(v: VehicleRef) -> i32 {
    i32::from(crate::orders::num_manual_orders(crate::orders::order_list(v)).base())
}

/// `v->Orders()` in place.
fn orders(v: VehicleRef) -> impl Iterator<Item = OrderView<'static>> {
    let list = crate::orders::orders(v);
    (0..list.map_or(0, OrderListRef::len))
        .filter_map(move |index| list.map(|list| list.order(index).view()))
}

/// `ScriptOrder::IsValidVehicleOrder` of the primary vehicle `v`.
fn is_valid_order_position(v: VehicleRef, order_position: OrderPosition) -> bool {
    order_position.0 >= 0
        && (order_position.0 < num_manual_orders(v)
            || order_position == OrderPosition::ORDER_CURRENT)
}

/// `ScriptOrder::IsValidVehicleOrder`: the vehicle when the order is valid, for the queries
/// that read it.
fn get_vehicle_with_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> Option<VehicleRef> {
    get_primary_vehicle(s, vehicle_id).filter(|&v| is_valid_order_position(v, order_position))
}

/// `ScriptOrder::IsValidVehicleOrder`: checks whether the given order id is valid for the
/// given vehicle.
pub(crate) fn is_valid_vehicle_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> bool {
    get_vehicle_with_order(s, vehicle_id, order_position).is_some()
}

/// The index in `v->Orders()` of the manual order at `order_position`, or the number of orders
/// past the last one: `std::ranges::next` over the orders that are not implicit, bounded by
/// their end.
fn manual_order_index(v: VehicleRef, order_position: OrderPosition) -> usize {
    // A negative position fails the callers' assertion; the original then steps back from the
    // first order, which is outside its domain.
    let position =
        usize::try_from(order_position.0).expect("the order position is below the orders' start");
    let mut manual = 0;
    for (index, order) in orders(v).enumerate() {
        if order.is_type(OrderType::OT_IMPLICIT) {
            continue;
        }
        if manual == position {
            return index;
        }
        manual += 1;
    }
    crate::orders::orders(v).map_or(0, OrderListRef::len)
}

/// `ResolveOrder`: get the current order the vehicle is executing. If the current order is in
/// the order list, return the order from the orderlist. If the current order was a manual
/// order, return the current order.
fn resolve_order(v: VehicleRef, mut order_position: OrderPosition) -> Option<OrderView<'static>> {
    if order_position == OrderPosition::ORDER_CURRENT {
        let order = v.current_order();
        if order.get_type() == OrderType::OT_GOTO_DEPOT
            && !order
                .get_depot_order_type()
                .test(OrderDepotTypeFlag::PartOfOrders)
        {
            return Some(order);
        }
        order_position = resolve_position(v, order_position);
        if order_position == OrderPosition::ORDER_INVALID {
            return None;
        }
    }

    orders(v).nth(manual_order_index(v, order_position))
}

/// `ScriptOrderPositionToRealOrderPosition`: convert an [`OrderPosition`] (which is the manual
/// order index) to an order index as expected by the `OpenTTD` commands.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "ScriptOrderPositionToRealOrderPosition's static_cast<int>(std::distance(...))"
)]
fn script_order_position_to_real_order_position(
    v: VehicleRef,
    order_position: OrderPosition,
) -> i32 {
    if order_position.0 == num_manual_orders(v) {
        return i32::from(crate::orders::get_num_orders(v).base());
    }

    native_assert!(is_valid_order_position(v, order_position));

    manual_order_index(v, order_position) as i32
}

/// `RealOrderPositionToScriptOrderPosition`: convert an order index from `OpenTTD` to an
/// [`OrderPosition`] (which is the manual order index).
fn real_order_position_to_script_order_position(
    v: VehicleRef,
    order_position: VehicleOrderID,
) -> OrderPosition {
    let mut position = i32::from(order_position.base());
    for order in orders(v).take(usize::from(order_position.base())) {
        if order.is_type(OrderType::OT_IMPLICIT) {
            position -= 1;
        }
    }
    OrderPosition(position)
}

/// `ScriptOrder::ResolveOrderPosition` of the primary vehicle `v`.
fn resolve_position(v: VehicleRef, order_position: OrderPosition) -> OrderPosition {
    let num_manual_orders = num_manual_orders(v);
    if num_manual_orders == 0 {
        return OrderPosition::ORDER_INVALID;
    }

    if order_position == OrderPosition::ORDER_CURRENT {
        let order_pos = real_order_position_to_script_order_position(v, v.cur_real_order_index());
        native_assert!(order_pos.0 < num_manual_orders);
        return order_pos;
    }
    if order_position.0 >= 0 && order_position.0 < num_manual_orders {
        order_position
    } else {
        OrderPosition::ORDER_INVALID
    }
}

/// `ScriptOrder::ResolveOrderPosition`: resolves the given order index to the correct index for
/// the given vehicle. If the order index was `ORDER_CURRENT` it will be resolved to the index
/// of the current order as shown in the order list.
pub(crate) fn resolve_order_position(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> OrderPosition {
    resolve_position_of(get_primary_vehicle(s, vehicle_id), order_position)
}

/// Whether the valid order at `order_position` of `v` has the given type, as `IsGotoStationOrder`,
/// `IsGotoDepotOrder` and `IsGotoWaypointOrder` test it.
fn is_goto_order(v: VehicleRef, order_position: OrderPosition, r#type: OrderType) -> bool {
    resolve_order(v, order_position).is_some_and(|order| order.get_type() == r#type)
}

/// `ScriptOrder::IsGotoStationOrder`: checks whether the given order is a goto-station order.
pub(crate) fn is_goto_station_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> bool {
    get_vehicle_with_order(s, vehicle_id, order_position)
        .is_some_and(|v| is_goto_order(v, order_position, OrderType::OT_GOTO_STATION))
}

/// `ScriptOrder::IsGotoDepotOrder`: checks whether the given order is a goto-depot order.
pub(crate) fn is_goto_depot_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> bool {
    get_vehicle_with_order(s, vehicle_id, order_position)
        .is_some_and(|v| is_goto_order(v, order_position, OrderType::OT_GOTO_DEPOT))
}

/// `ScriptOrder::IsGotoWaypointOrder`: checks whether the given order is a goto-waypoint order.
pub(crate) fn is_goto_waypoint_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> bool {
    get_vehicle_with_order(s, vehicle_id, order_position)
        .is_some_and(|v| is_goto_order(v, order_position, OrderType::OT_GOTO_WAYPOINT))
}

/// The order at the valid position `order_position`, which is not `ORDER_CURRENT`.
fn listed_order(v: VehicleRef, order_position: OrderPosition) -> OrderView<'static> {
    let order = resolve_order(v, order_position);
    native_assert!(order.is_some());
    order.expect("a valid position names a manual order")
}

/// `order_position != ORDER_CURRENT && IsConditionalOrder(vehicle_id, order_position)` for the
/// valid position `order_position` of `v`: the order when both hold.
fn conditional_order(v: VehicleRef, order_position: OrderPosition) -> Option<OrderView<'static>> {
    if order_position == OrderPosition::ORDER_CURRENT {
        return None;
    }
    Some(listed_order(v, order_position))
        .filter(|order| order.get_type() == OrderType::OT_CONDITIONAL)
}

/// `ScriptOrder::IsConditionalOrder`: checks whether the given order is a conditional order.
pub(crate) fn is_conditional_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> bool {
    if order_position == OrderPosition::ORDER_CURRENT {
        return false;
    }
    get_conditional_order(s, vehicle_id, order_position).is_some()
}

/// `ScriptOrder::IsVoidOrder`: checks whether the given order is a void order. A void order is
/// an order that used to be a goto station, depot or waypoint order but its destination got
/// removed.
pub(crate) fn is_void_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> bool {
    if order_position == OrderPosition::ORDER_CURRENT {
        return false;
    }
    get_vehicle_with_order(s, vehicle_id, order_position)
        .is_some_and(|v| listed_order(v, order_position).get_type() == OrderType::OT_DUMMY)
}

/// `ScriptOrder::IsRefitOrder`: checks whether the given order has a valid refit cargo.
pub(crate) fn is_refit_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> bool {
    get_vehicle_with_order(s, vehicle_id, order_position)
        .and_then(|v| resolve_order(v, order_position))
        .is_some_and(OrderView::is_refit)
}

/// `ScriptOrder::IsCurrentOrderPartOfOrderList`: checks whether the current order is part of
/// the orderlist.
pub(crate) fn is_current_order_part_of_order_list(s: &Services, vehicle_id: VehicleID) -> bool {
    let Some(v) = get_primary_vehicle(s, vehicle_id) else {
        return false;
    };
    if num_manual_orders(v) == 0 {
        return false;
    }

    let order = v.current_order();
    if order.get_type() != OrderType::OT_GOTO_DEPOT {
        return true;
    }
    order
        .get_depot_order_type()
        .test(OrderDepotTypeFlag::PartOfOrders)
}

/// `ScriptOrder::GetOrderCount`: returns the number of orders for the given vehicle.
pub(crate) fn get_order_count(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_primary_vehicle(s, vehicle_id).map_or(-1, |v| i64::from(num_manual_orders(v)))
}

/// `Station::Get(station_id)`'s tile that an order to the station names: the first tile of the
/// first of its rail, ship, bus, lorry and airport parts.
#[expect(unsafe_code, reason = "copies the live station's ship station area")]
fn station_destination(world: &World<'_>, st: *mut BaseStation) -> TileIndex {
    let map = world.dimensions;
    let index = base_station_base::index(st);
    let train_station = base_station_base::train_station(st);
    // SAFETY: The live station's area, copied whole.
    let ship_station = unsafe { *base_station_base::ship_station(st) };
    let bus_stops = get_primary_road_stop(st, RoadStopType::Bus);
    let truck_stops = get_primary_road_stop(st, RoadStopType::Truck);
    let tile = if train_station.tile != TileIndex::INVALID_TILE {
        train_station
            .tiles(map)
            .find(|&t| tile_belongs_to_rail_station_in(world, false, index, t))
    } else if ship_station.tile != TileIndex::INVALID_TILE {
        ship_station.tiles(map).find(|&t| {
            world.is_tile_type(t, TileType::MP_STATION)
                && (world.is_dock(t) || world.is_oil_rig(t))
                && world.get_station_index(t) == index
        })
    } else if !bus_stops.is_null() {
        Some(crate::road_stop::xy(bus_stops))
    } else if !truck_stops.is_null() {
        Some(crate::road_stop::xy(truck_stops))
    } else {
        let airport = Airport::area(st);
        // The area of a station without an airport has no northern tile, so no tiles.
        airport.tiles(map).find(|&tile| {
            tile_belongs_to_airport(world, index, tile)
                && !crate::station_map::is_hangar_in(world, tile, crate::newgrf_airport::runtime())
        })
    };
    tile.unwrap_or(TileIndex::INVALID_TILE)
}

/// `Waypoint::Get(station_id)`'s tile that an order to the waypoint names: its first rail tile
/// or its first road tile.
#[expect(unsafe_code, reason = "copies the live waypoint's road waypoint area")]
fn waypoint_destination(world: &World<'_>, wp: *mut BaseStation) -> TileIndex {
    let map = world.dimensions;
    let index = base_station_base::index(wp);
    let train_station = base_station_base::train_station(wp);
    // SAFETY: The live waypoint's area, copied whole.
    let road_waypoint_area = unsafe { *base_station_base::road_waypoint_area(wp) };
    let tile = if train_station.tile != TileIndex::INVALID_TILE {
        train_station
            .tiles(map)
            .find(|&t| tile_belongs_to_rail_station_in(world, true, index, t))
    } else if road_waypoint_area.tile != TileIndex::INVALID_TILE {
        road_waypoint_area
            .tiles(map)
            .find(|&t| world.is_road_waypoint_tile(t) && world.get_station_index(t) == index)
    } else {
        None
    };
    /* If the waypoint has no rail or road waypoint tiles, it must have a buoy */
    tile.unwrap_or_else(|| base_station_base::xy(wp))
}

/// `ScriptOrder::GetOrderDestination` of the valid position `order_position` of `v`.
#[expect(unsafe_code, reason = "borrows the live airport's spec")]
fn order_destination(world: &World<'_>, v: VehicleRef, order_position: OrderPosition) -> TileIndex {
    let Some(order) = resolve_order(v, order_position) else {
        return TileIndex::INVALID_TILE;
    };
    let shared = world.shared;
    match order.get_type() {
        OrderType::OT_GOTO_DEPOT => {
            /* We don't know where the nearest depot is... (yet) */
            if order
                .get_depot_action_type()
                .test(OrderDepotActionFlag::NearestDepot)
            {
                return TileIndex::INVALID_TILE;
            }

            if v.r#type() != GameVehicleType::VEH_AIRCRAFT {
                return DepotRef::get(order.get_destination().to_depot_id()).xy();
            }
            /* Aircraft's hangars are referenced by StationID, not DepotID */
            let st = Station::get(shared, order.get_destination().to_station_id());
            let runtime = crate::newgrf_airport::runtime();
            if !airport_has_hangar(st, runtime) {
                return TileIndex::INVALID_TILE;
            }
            let (airport, spec) = AirportHangars::of_station(st, runtime);
            // SAFETY: The live station's airport spec, which nothing changes during the call.
            airport.get_hangar_tile(0, unsafe { &*spec })
        }

        OrderType::OT_GOTO_STATION => station_destination(
            world,
            Station::get(shared, order.get_destination().to_station_id()),
        ),

        OrderType::OT_GOTO_WAYPOINT => waypoint_destination(
            world,
            Waypoint::get(shared, order.get_destination().to_station_id()),
        ),

        _ => TileIndex::INVALID_TILE,
    }
}

/// `ScriptOrder::GetOrderDestination`: gets the destination of the given order in the given
/// vehicle.
pub(crate) fn get_order_destination(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> TileIndex {
    get_vehicle_with_order(s, vehicle_id, order_position).map_or(TileIndex::INVALID_TILE, |v| {
        order_destination(&script_host::world(s), v, order_position)
    })
}

/// `ScriptOrder::GetOrderFlags` of the valid position `order_position` of `v`.
fn order_flags_at(v: VehicleRef, order_position: OrderPosition) -> ScriptOrderFlags {
    let Some(order) = resolve_order(v, order_position).filter(|order| {
        !matches!(
            order.get_type(),
            OrderType::OT_CONDITIONAL | OrderType::OT_DUMMY
        )
    }) else {
        return ScriptOrderFlags::OF_INVALID;
    };

    let mut order_flags = ScriptOrderFlags::OF_NONE;
    order_flags |= ScriptOrderFlags(u32::from(order.get_non_stop_type().base()));
    match order.get_type() {
        OrderType::OT_GOTO_DEPOT => {
            if order
                .get_depot_order_type()
                .test(OrderDepotTypeFlag::Service)
            {
                order_flags |= ScriptOrderFlags::OF_SERVICE_IF_NEEDED;
            }
            let action = order.get_depot_action_type();
            if action.test(OrderDepotActionFlag::Halt) {
                order_flags |= ScriptOrderFlags::OF_STOP_IN_DEPOT;
            }
            if action.test(OrderDepotActionFlag::NearestDepot) {
                order_flags |= ScriptOrderFlags::OF_GOTO_NEAREST_DEPOT;
            }
        }

        OrderType::OT_GOTO_STATION => {
            order_flags |= ScriptOrderFlags(u32::from(order.load_type().to_underlying()) << 5);
            order_flags |= ScriptOrderFlags(u32::from(order.unload_type().to_underlying()) << 2);
        }

        _ => {}
    }

    order_flags
}

/// `ScriptOrder::GetOrderFlags`: gets the `ScriptOrderFlags` of the given order for the given
/// vehicle.
pub(crate) fn get_order_flags(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> ScriptOrderFlags {
    get_vehicle_with_order(s, vehicle_id, order_position)
        .map_or(ScriptOrderFlags::OF_INVALID, |v| {
            order_flags_at(v, order_position)
        })
}

/// The vehicle and its order at `order_position` when that is a valid conditional order, for
/// the getters of its parts.
fn get_conditional_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> Option<(VehicleRef, OrderView<'static>)> {
    let v = get_vehicle_with_order(s, vehicle_id, order_position)?;
    Some((v, conditional_order(v, order_position)?))
}

/// `ScriptOrder::GetOrderJumpTo`: gets the `OrderPosition` to jump to if the check succeeds of
/// the given order for the given vehicle.
pub(crate) fn get_order_jump_to(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> OrderPosition {
    get_conditional_order(s, vehicle_id, order_position).map_or(
        OrderPosition::ORDER_INVALID,
        |(v, order)| {
            real_order_position_to_script_order_position(v, order.condition_skip_to_order())
        },
    )
}

/// `ScriptOrder::GetOrderCondition` of a conditional order.
fn condition_of(order: OrderView<'_>) -> OrderCondition {
    OrderCondition::of(order.condition_variable())
}

/// `ScriptOrder::GetOrderCondition`: gets the `OrderCondition` of the given order for the given
/// vehicle.
pub(crate) fn get_order_condition(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> OrderCondition {
    get_conditional_order(s, vehicle_id, order_position)
        .map_or(OrderCondition::OC_INVALID, |(_, order)| condition_of(order))
}

/// `ScriptOrder::GetOrderCompareFunction`: gets the `CompareFunction` of the given order for
/// the given vehicle.
pub(crate) fn get_order_compare_function(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> CompareFunction {
    get_conditional_order(s, vehicle_id, order_position)
        .map_or(CompareFunction::CF_INVALID, |(_, order)| {
            CompareFunction::of(order.condition_comparator())
        })
}

/// `ScriptOrder::GetOrderCompareValue`: gets the value to compare against of the given order
/// for the given vehicle.
pub(crate) fn get_order_compare_value(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> i64 {
    get_conditional_order(s, vehicle_id, order_position).map_or(-1, |(_, order)| {
        let value = i64::from(order.condition_value());
        if order.condition_variable() == OrderConditionVariable::MaxSpeed {
            value * 16 / 10
        } else {
            value
        }
    })
}

/// `ScriptOrder::GetStopLocation`: gets the stoplocation of the given order for the given
/// train.
pub(crate) fn get_stop_location(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> StopLocation {
    get_vehicle_with_order(s, vehicle_id, order_position)
        .filter(|v| v.r#type() == GameVehicleType::VEH_TRAIN)
        .and_then(|v| resolve_order(v, order_position))
        .filter(|order| order.get_type() == OrderType::OT_GOTO_STATION)
        .map_or(StopLocation::STOPLOCATION_INVALID, |order| {
            StopLocation::of(order.stop_location())
        })
}

/// `ScriptOrder::GetOrderRefit`: gets the refit cargo type of the given order for the given
/// vehicle.
pub(crate) fn get_order_refit(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> CargoType {
    let Some(v) = get_vehicle_with_order(s, vehicle_id, order_position) else {
        return CargoType::CARGO_NO_REFIT;
    };
    if order_position != OrderPosition::ORDER_CURRENT
        && !is_goto_order(v, order_position, OrderType::OT_GOTO_STATION)
        && !is_goto_order(v, order_position, OrderType::OT_GOTO_DEPOT)
    {
        return CargoType::CARGO_NO_REFIT;
    }

    // The original dereferences the order unchecked: a vehicle without orders whose current
    // order is no depot order of its own ends the game at `ORDER_CURRENT`.
    let order = resolve_order(v, order_position).expect("GetOrderRefit reads an order");
    if order.is_refit() {
        order.refit_cargo()
    } else {
        CargoType::CARGO_NO_REFIT
    }
}

/// `EnforceCompanyModeValid(false)`, then `EnforcePrecondition(false,
/// ScriptVehicle::IsPrimaryVehicle(vehicle_id))`: the vehicle when both hold.
fn enforce_primary_vehicle(s: &Services, vehicle_id: VehicleID) -> Option<VehicleRef> {
    if !enforce_company_mode_valid(s.command.shared) {
        return None;
    }
    let v = get_primary_vehicle(s, vehicle_id);
    enforce_precondition(v.is_some());
    v
}

/// `EnforceCompanyModeValid(false)`, then `EnforcePrecondition(false,
/// IsValidVehicleOrder(vehicle_id, order_position))` of the resolved primary vehicle `v`: the
/// vehicle when both hold.
fn enforce_order_of(
    s: &Services,
    v: Option<VehicleRef>,
    order_position: OrderPosition,
) -> Option<VehicleRef> {
    if !enforce_company_mode_valid(s.command.shared) {
        return None;
    }
    let v = v.filter(|&v| is_valid_order_position(v, order_position));
    enforce_precondition(v.is_some());
    v
}

/// [`enforce_order_of`] of the vehicle `vehicle_id`. The lookup can set only the error the
/// company check sets, so it may come first.
fn enforce_vehicle_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> Option<VehicleRef> {
    enforce_order_of(s, get_primary_vehicle(s, vehicle_id), order_position)
}

/// `ScriptOrder::ResolveOrderPosition` of a vehicle the entry looked up: `ORDER_INVALID`
/// without one.
fn resolve_position_of(v: Option<VehicleRef>, order_position: OrderPosition) -> OrderPosition {
    v.map_or(OrderPosition::ORDER_INVALID, |v| {
        resolve_position(v, order_position)
    })
}

/// [`enforce_vehicle_order`], then `EnforcePrecondition(false, order_position != ORDER_CURRENT
/// && IsConditionalOrder(vehicle_id, order_position))`: the vehicle and order when all hold.
fn enforce_conditional_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> Option<(VehicleRef, OrderView<'static>)> {
    let v = enforce_vehicle_order(s, vehicle_id, order_position)?;
    let order = conditional_order(v, order_position);
    enforce_precondition(order.is_some());
    Some((v, order?))
}

/// An `int` order index given to a command's `VehicleOrderID` parameter.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the implicit conversion of Command<Tcmd>::Do's int argument"
)]
fn to_vehicle_order_id(order_pos: i32) -> VehicleOrderID {
    VehicleOrderID::from_base(order_pos as u8)
}

/// [`script_order_position_to_real_order_position`] as a command's `VehicleOrderID` argument.
fn real_order_id(v: VehicleRef, order_position: OrderPosition) -> VehicleOrderID {
    to_vehicle_order_id(script_order_position_to_real_order_position(
        v,
        order_position,
    ))
}

/// Plan `ScriptObject::Command<CMD_MODIFY_ORDER>::Do(0, vehicle_id, order_pos, mof, data)` for
/// the order at `order_position`.
fn plan_modify_order(
    v: VehicleRef,
    order_position: OrderPosition,
    mof: ModifyOrderFlags,
    data: u16,
    plan: &mut CommandPlan,
) {
    plan.write(&modify_order(v, order_position, mof, data));
}

/// The arguments of a `CMD_MODIFY_ORDER` for the order at `order_position`.
fn modify_order(
    v: VehicleRef,
    order_position: OrderPosition,
    mof: ModifyOrderFlags,
    data: u16,
) -> CmdModifyOrder {
    CmdModifyOrder {
        veh: v.index(),
        sel_ord: real_order_id(v, order_position),
        mof,
        data,
    }
}

/// `ScriptOrder::SetOrderJumpTo`: sets the `OrderPosition` to jump to if the check succeeds of
/// the given order for the given vehicle.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the implicit conversion of Command<CMD_MODIFY_ORDER>::Do's int argument"
)]
pub(crate) fn set_order_jump_to(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    jump_to: OrderPosition,
    plan: &mut CommandPlan,
) -> bool {
    let Some((v, _)) = enforce_conditional_order(s, vehicle_id, order_position) else {
        return false;
    };
    if !enforce_precondition(
        is_valid_order_position(v, jump_to) && jump_to != OrderPosition::ORDER_CURRENT,
    ) {
        return false;
    }

    let jump_pos = script_order_position_to_real_order_position(v, jump_to) as u16;
    plan_modify_order(
        v,
        order_position,
        ModifyOrderFlags::MOF_COND_DESTINATION,
        jump_pos,
        plan,
    );
    true
}

/// `ScriptOrder::SetOrderCondition`: sets the `OrderCondition` of the given order for the given
/// vehicle.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the implicit conversion of Command<CMD_MODIFY_ORDER>::Do's enum argument"
)]
pub(crate) fn set_order_condition(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    condition: OrderCondition,
    plan: &mut CommandPlan,
) -> bool {
    let Some((v, _)) = enforce_conditional_order(s, vehicle_id, order_position) else {
        return false;
    };
    // The bound is `OC_REMAINING_LIFETIME`, below `OC_MAX_RELIABILITY`, which it refuses.
    if !enforce_precondition(
        condition >= OrderCondition::OC_LOAD_PERCENTAGE
            && condition <= OrderCondition::OC_REMAINING_LIFETIME,
    ) {
        return false;
    }

    plan_modify_order(
        v,
        order_position,
        ModifyOrderFlags::MOF_COND_VARIABLE,
        condition.0 as u16,
        plan,
    );
    true
}

/// `ScriptOrder::SetOrderCompareFunction`: sets the `CompareFunction` of the given order for
/// the given vehicle.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the implicit conversion of Command<CMD_MODIFY_ORDER>::Do's enum argument"
)]
pub(crate) fn set_order_compare_function(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    compare: CompareFunction,
    plan: &mut CommandPlan,
) -> bool {
    let Some((v, _)) = enforce_conditional_order(s, vehicle_id, order_position) else {
        return false;
    };
    if !enforce_precondition(
        compare >= CompareFunction::CF_EQUALS && compare <= CompareFunction::CF_IS_FALSE,
    ) {
        return false;
    }

    plan_modify_order(
        v,
        order_position,
        ModifyOrderFlags::MOF_COND_COMPARATOR,
        compare.0 as u16,
        plan,
    );
    true
}

/// `ScriptOrder::SetOrderCompareValue`: sets the value to compare against of the given order
/// for the given vehicle.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the implicit conversion of Command<CMD_MODIFY_ORDER>::Do's SQInteger argument"
)]
pub(crate) fn set_order_compare_value(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    mut value: i64,
    plan: &mut CommandPlan,
) -> bool {
    let Some((v, order)) = enforce_conditional_order(s, vehicle_id, order_position) else {
        return false;
    };
    if !enforce_precondition((0..2048).contains(&value)) {
        return false;
    }
    if condition_of(order) == OrderCondition::OC_MAX_SPEED {
        value = value * 10 / 16;
    }

    plan_modify_order(
        v,
        order_position,
        ModifyOrderFlags::MOF_COND_VALUE,
        value as u16,
        plan,
    );
    true
}

/// `ScriptOrder::SetStopLocation`: sets the stoplocation of the given order for the given
/// train.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the implicit conversion of Command<CMD_MODIFY_ORDER>::Do's enum argument"
)]
pub(crate) fn set_stop_location(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    stop_location: StopLocation,
    plan: &mut CommandPlan,
) -> bool {
    let Some(v) = enforce_vehicle_order(s, vehicle_id, order_position) else {
        return false;
    };
    if !enforce_precondition(v.r#type() == GameVehicleType::VEH_TRAIN) {
        return false;
    }
    if !enforce_precondition(is_goto_order(v, order_position, OrderType::OT_GOTO_STATION)) {
        return false;
    }
    if !enforce_precondition(
        stop_location >= StopLocation::STOPLOCATION_NEAR
            && stop_location <= StopLocation::STOPLOCATION_FAR,
    ) {
        return false;
    }

    let order_position = resolve_position(v, order_position);

    plan_modify_order(
        v,
        order_position,
        ModifyOrderFlags::MOF_STOP_LOCATION,
        stop_location.0 as u16,
        plan,
    );
    true
}

/// `ScriptOrder::SetOrderRefit`: sets the refit cargo type of the given order for the given
/// vehicle.
pub(crate) fn set_order_refit(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    refit_cargo: CargoType,
    plan: &mut CommandPlan,
) -> bool {
    let Some(v) = enforce_vehicle_order(s, vehicle_id, order_position) else {
        return false;
    };
    if !enforce_precondition(
        is_goto_order(v, order_position, OrderType::OT_GOTO_STATION)
            || (is_goto_order(v, order_position, OrderType::OT_GOTO_DEPOT)
                && refit_cargo != CargoType::CARGO_AUTO_REFIT),
    ) {
        return false;
    }
    if !enforce_precondition(
        is_valid_cargo(refit_cargo)
            || refit_cargo == CargoType::CARGO_AUTO_REFIT
            || refit_cargo == CargoType::CARGO_NO_REFIT,
    ) {
        return false;
    }

    plan.write(&CmdOrderRefit {
        veh: vehicle_id,
        order_number: real_order_id(v, resolve_position(v, order_position)),
        cargo: refit_cargo,
    });
    true
}

/// `ScriptOrder::AppendOrder`: appends an order to the end of the vehicle's order list.
pub(crate) fn append_order(
    s: &Services,
    vehicle_id: VehicleID,
    destination: TileIndex,
    order_flags: ScriptOrderFlags,
    plan: &mut CommandPlan,
) -> bool {
    let Some(v) = enforce_primary_vehicle(s, vehicle_id) else {
        return false;
    };
    let world = script_host::world(s);
    if !enforce_precondition(are_order_flags_valid(&world, destination, order_flags)) {
        return false;
    }

    // `InsertOrder`'s own checks repeat these, and the end of the list is a valid position.
    plan_insert_order(
        &world,
        v,
        OrderPosition(num_manual_orders(v)),
        destination,
        order_flags,
        plan,
    )
}

/// `ScriptOrder::AppendConditionalOrder`: appends a conditional order to the end of the
/// vehicle's order list.
pub(crate) fn append_conditional_order(
    s: &Services,
    vehicle_id: VehicleID,
    jump_to: OrderPosition,
    plan: &mut CommandPlan,
) -> bool {
    let Some(v) = enforce_primary_vehicle(s, vehicle_id) else {
        return false;
    };
    if !enforce_precondition(is_valid_order_position(v, jump_to)) {
        return false;
    }

    // `InsertConditionalOrder`'s other checks repeat these.
    plan_insert_conditional_order(v, OrderPosition(num_manual_orders(v)), jump_to, plan)
}

/// The checks `InsertOrder` and `InsertConditionalOrder` begin with: the vehicle and the
/// position to insert at, which `ORDER_CURRENT` resolves to before the company check.
fn enforce_insertion(
    s: &Services,
    vehicle_id: VehicleID,
    mut order_position: OrderPosition,
) -> Option<(VehicleRef, OrderPosition)> {
    let v = get_primary_vehicle(s, vehicle_id);
    /* IsValidVehicleOrder is not good enough because it does not allow appending. */
    if order_position == OrderPosition::ORDER_CURRENT {
        order_position = resolve_position_of(v, order_position);
    }

    if !enforce_company_mode_valid(s.command.shared) {
        return None;
    }
    enforce_precondition(v.is_some());
    let v = v?;
    enforce_precondition(order_position.0 >= 0 && order_position.0 <= num_manual_orders(v))
        .then_some((v, order_position))
}

/// Fill in `order` as the `OT_GOTO_DEPOT` order [`insert_order`] adds; false when the tile's
/// depot is not one the vehicle can use.
fn make_go_to_depot(
    world: &World<'_>,
    v: VehicleRef,
    destination: TileIndex,
    order_flags: ScriptOrderFlags,
    order: &mut Order,
) -> bool {
    let mut depot_order_type = OrderDepotTypeFlags::from_element(OrderDepotTypeFlag::PartOfOrders);
    if (order_flags & ScriptOrderFlags::OF_SERVICE_IF_NEEDED) != ScriptOrderFlags::OF_NONE {
        depot_order_type = depot_order_type.set(OrderDepotTypeFlag::Service);
    }

    let mut action = OrderDepotActionFlags::EMPTY;
    if (order_flags & ScriptOrderFlags::OF_STOP_IN_DEPOT) != ScriptOrderFlags::OF_NONE {
        action = action.set(OrderDepotActionFlag::Halt);
    }
    if (order_flags & ScriptOrderFlags::OF_GOTO_NEAREST_DEPOT) != ScriptOrderFlags::OF_NONE {
        action = action.set(OrderDepotActionFlag::NearestDepot);
    }

    let mut non_stop_type = OrderNonStopFlags::EMPTY;
    if (order_flags & ScriptOrderFlags::OF_NON_STOP_INTERMEDIATE) != ScriptOrderFlags::OF_NONE {
        non_stop_type = OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate);
    }
    let destination =
        if (order_flags & ScriptOrderFlags::OF_GOTO_NEAREST_DEPOT) == ScriptOrderFlags::OF_NONE {
            /* Check explicitly if the order is to a station (for aircraft) or
             * to a depot (other vehicle types). */
            let is_station = world.is_tile_type(destination, TileType::MP_STATION);
            if v.r#type() == GameVehicleType::VEH_AIRCRAFT {
                if !is_station {
                    return false;
                }
                DestinationID::from(world.get_station_index(destination))
            } else {
                if is_station {
                    return false;
                }
                DestinationID::from_base((world.shared.depot_index)(destination.base()))
            }
        } else {
            DestinationID::from(DepotID::Invalid)
        };
    order.edit().make_go_to_depot(
        destination,
        depot_order_type,
        non_stop_type,
        action,
        CargoType::CARGO_NO_REFIT,
    );
    true
}

/// `ScriptOrder::InsertOrder`: inserts an order before the given `order_position` into the
/// vehicle's order list.
pub(crate) fn insert_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    destination: TileIndex,
    order_flags: ScriptOrderFlags,
    plan: &mut CommandPlan,
) -> bool {
    let Some((v, order_position)) = enforce_insertion(s, vehicle_id, order_position) else {
        return false;
    };
    let world = script_host::world(s);
    if !enforce_precondition(are_order_flags_valid(&world, destination, order_flags)) {
        return false;
    }

    plan_insert_order(&world, v, order_position, destination, order_flags, plan)
}

/// `ScriptOrder::InsertOrder` past its preconditions: build the order and plan its insertion.
fn plan_insert_order(
    world: &World<'_>,
    v: VehicleRef,
    order_position: OrderPosition,
    destination: TileIndex,
    order_flags: ScriptOrderFlags,
    plan: &mut CommandPlan,
) -> bool {
    let mut order = Order::default();
    let ot = if (order_flags & ScriptOrderFlags::OF_GOTO_NEAREST_DEPOT) == ScriptOrderFlags::OF_NONE
    {
        get_order_type_by_tile(world, destination)
    } else {
        OrderType::OT_GOTO_DEPOT
    };
    match ot {
        OrderType::OT_GOTO_DEPOT => {
            if !make_go_to_depot(world, v, destination, order_flags, &mut order) {
                return false;
            }
        }

        OrderType::OT_GOTO_STATION => {
            let order = order.edit();
            order.make_go_to_station(world.get_station_index(destination));
            order.set_load_type(OrderLoadType::from_underlying(gb_flags(order_flags, 5, 3)));
            order.set_unload_type(OrderUnloadType::from_underlying(gb_flags(
                order_flags,
                2,
                3,
            )));
            order.set_stop_location(OrderStopLocation::FarEnd);
        }

        OrderType::OT_GOTO_WAYPOINT => {
            order
                .edit()
                .make_go_to_waypoint(world.get_station_index(destination));
        }

        _ => return false,
    }

    order
        .edit()
        .set_non_stop_type(OrderNonStopFlags::from_base(gb_flags(order_flags, 0, 2)));

    plan.write(&CmdInsertOrder {
        veh: v.index(),
        sel_ord: real_order_id(v, order_position),
        new_order: order.view(),
    });
    true
}

/// `ScriptOrder::InsertConditionalOrder`: inserts a conditional order before the given
/// `order_position` into the vehicle's order list.
pub(crate) fn insert_conditional_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    jump_to: OrderPosition,
    plan: &mut CommandPlan,
) -> bool {
    let Some((v, order_position)) = enforce_insertion(s, vehicle_id, order_position) else {
        return false;
    };

    plan_insert_conditional_order(v, order_position, jump_to, plan)
}

/// `ScriptOrder::InsertConditionalOrder` from its check of `jump_to` on.
fn plan_insert_conditional_order(
    v: VehicleRef,
    order_position: OrderPosition,
    jump_to: OrderPosition,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_precondition(
        is_valid_order_position(v, jump_to) && jump_to != OrderPosition::ORDER_CURRENT,
    ) {
        return false;
    }

    let mut order = Order::default();
    order.edit().make_conditional(real_order_id(v, jump_to));

    plan.write(&CmdInsertOrder {
        veh: v.index(),
        sel_ord: real_order_id(v, order_position),
        new_order: order.view(),
    });
    true
}

/// `ScriptOrder::RemoveOrder`: removes an order from the vehicle's order list.
pub(crate) fn remove_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    plan: &mut CommandPlan,
) -> bool {
    let v = get_primary_vehicle(s, vehicle_id);
    let order_position = resolve_position_of(v, order_position);

    let Some(v) = enforce_order_of(s, v, order_position) else {
        return false;
    };

    plan.write(&CmdDeleteOrder {
        veh_id: vehicle_id,
        sel_ord: real_order_id(v, order_position),
    });
    true
}

/// `ScriptOrder::SkipToOrder`: make a vehicle execute `next_order` next.
pub(crate) fn skip_to_order(
    s: &Services,
    vehicle_id: VehicleID,
    next_order: OrderPosition,
    plan: &mut CommandPlan,
) -> bool {
    let v = get_primary_vehicle(s, vehicle_id);
    let next_order = resolve_position_of(v, next_order);

    let Some(v) = enforce_order_of(s, v, next_order) else {
        return false;
    };

    plan.write(&CmdSkipToOrder {
        veh_id: vehicle_id,
        sel_ord: real_order_id(v, next_order),
    });
    true
}

/// What one round of `ScriptOrder::_SetOrderFlags` comes to; the native loop acts on it.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetOrderFlagsRound(u8);
impl SetOrderFlagsRound {
    /// `return false`: the retries ran out or a precondition failed.
    pub const REFUSED: Self = Self(0);
    /// A `CMD_MODIFY_ORDER` is planned, whose callback runs the next round.
    pub const MODIFY_ORDER: Self = Self(1);
    /// `return true`: the order has the flags.
    pub const DONE: Self = Self(2);
}

/// The first change that brings the order of the type `r#type` with the flags `current` nearer
/// to `order_flags`, as a `CMD_MODIFY_ORDER` takes it; `None` when nothing is left to change.
fn next_flag_change(
    r#type: OrderType,
    current: ScriptOrderFlags,
    order_flags: ScriptOrderFlags,
) -> Option<(ModifyOrderFlags, u8)> {
    let differ = |flags| (current & flags) != (order_flags & flags);

    if differ(ScriptOrderFlags::OF_NON_STOP_FLAGS) {
        return Some((ModifyOrderFlags::MOF_NON_STOP, gb_flags(order_flags, 0, 2)));
    }

    match r#type {
        OrderType::OT_GOTO_DEPOT if differ(ScriptOrderFlags::OF_DEPOT_FLAGS) => {
            let mut data = OrderDepotAction::AlwaysGo;
            if (order_flags & ScriptOrderFlags::OF_SERVICE_IF_NEEDED) != ScriptOrderFlags::OF_NONE {
                data = OrderDepotAction::Service;
            }
            if (order_flags & ScriptOrderFlags::OF_STOP_IN_DEPOT) != ScriptOrderFlags::OF_NONE {
                data = OrderDepotAction::Stop;
            }
            Some((ModifyOrderFlags::MOF_DEPOT_ACTION, data.to_underlying()))
        }

        OrderType::OT_GOTO_STATION if differ(ScriptOrderFlags::OF_UNLOAD_FLAGS) => {
            Some((ModifyOrderFlags::MOF_UNLOAD, gb_flags(order_flags, 2, 3)))
        }
        OrderType::OT_GOTO_STATION if differ(ScriptOrderFlags::OF_LOAD_FLAGS) => {
            Some((ModifyOrderFlags::MOF_LOAD, gb_flags(order_flags, 5, 3)))
        }

        _ => None,
    }
}

/// One round of `ScriptOrder::_SetOrderFlags`, which `SetOrderFlags` needs several commands
/// for: each reduces the difference between the wanted and the current order, and its callback
/// runs the next round once it has completed.
pub(crate) fn set_order_flags_round(s: &Services, plan: &mut CommandPlan) -> SetOrderFlagsRound {
    /* Make sure we don't go into an infinite loop */
    let retry = script_host::get_callback_variable(3) - 1;
    if retry < 0 {
        crate::debug::debug!(
            script,
            0,
            "Possible infinite loop in SetOrderFlags() detected"
        );
        return SetOrderFlagsRound::REFUSED;
    }
    script_host::set_callback_variable(3, retry);

    let vehicle_id = VehicleID::from_base(script_host::get_callback_variable(0).cast_unsigned());
    let order_position = OrderPosition(script_host::get_callback_variable(1));
    let order_flags = ScriptOrderFlags(script_host::get_callback_variable(2).cast_unsigned());

    let v = get_primary_vehicle(s, vehicle_id);
    let order_position = resolve_position_of(v, order_position);

    let Some(v) = enforce_order_of(s, v, order_position) else {
        return SetOrderFlagsRound::REFUSED;
    };
    let world = script_host::world(s);
    if !enforce_precondition(are_order_flags_valid(
        &world,
        order_destination(&world, v, order_position),
        order_flags,
    )) {
        return SetOrderFlagsRound::REFUSED;
    }

    let order = resolve_order(v, order_position).expect("a valid position names a manual order");
    let current = order_flags_at(v, order_position);

    if !enforce_precondition(
        (order_flags & ScriptOrderFlags::OF_GOTO_NEAREST_DEPOT)
            == (current & ScriptOrderFlags::OF_GOTO_NEAREST_DEPOT),
    ) {
        return SetOrderFlagsRound::REFUSED;
    }

    if let Some((mof, data)) = next_flag_change(order.get_type(), current, order_flags) {
        plan.write_with_callback(&modify_order(v, order_position, mof, u16::from(data)));
        return SetOrderFlagsRound::MODIFY_ORDER;
    }

    native_assert!(order_flags_at(v, order_position) == order_flags);

    SetOrderFlagsRound::DONE
}

/// `ScriptOrder::SetOrderFlags` before its first round: changes the order flags of the given
/// order.
pub(crate) fn set_order_flags(
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    order_flags: ScriptOrderFlags,
) {
    script_host::set_callback_variable(0, vehicle_id.base().cast_signed());
    script_host::set_callback_variable(1, order_position.0);
    script_host::set_callback_variable(2, order_flags.0.cast_signed());
    /* In case another client(s) change orders at the same time we could
     * end in an infinite loop. This stops that from happening ever. */
    script_host::set_callback_variable(3, 8);
}

/// `ScriptOrder::MoveOrder`: moves an order inside the orderlist.
pub(crate) fn move_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position_move: OrderPosition,
    order_position_target: OrderPosition,
    plan: &mut CommandPlan,
) -> bool {
    let v = get_primary_vehicle(s, vehicle_id);
    let order_position_move = resolve_position_of(v, order_position_move);
    let order_position_target = resolve_position_of(v, order_position_target);

    let Some(v) = enforce_order_of(s, v, order_position_move) else {
        return false;
    };
    if !enforce_precondition(is_valid_order_position(v, order_position_target)) {
        return false;
    }
    if !enforce_precondition(order_position_move != order_position_target) {
        return false;
    }

    plan.write(&CmdMoveOrder {
        veh: vehicle_id,
        moving_order: real_order_id(v, order_position_move),
        target_order: real_order_id(v, order_position_target),
    });
    true
}

/// `ScriptOrder::CopyOrders` with `CO_COPY` and `ScriptOrder::ShareOrders` with `CO_SHARE`:
/// copies or shares the orders from another vehicle.
fn clone_orders(
    s: &Services,
    action: CloneOptions,
    vehicle_id: VehicleID,
    main_vehicle_id: VehicleID,
    plan: &mut CommandPlan,
) -> bool {
    if enforce_primary_vehicle(s, vehicle_id).is_none() {
        return false;
    }
    if !enforce_precondition(get_primary_vehicle(s, main_vehicle_id).is_some()) {
        return false;
    }

    plan.write(&CmdCloneOrder {
        action,
        veh_dst: vehicle_id,
        veh_src: main_vehicle_id,
    });
    true
}

/// `ScriptOrder::UnshareOrders`: removes the given vehicle from a shared orders list. After
/// unsharing orders, the orders list of the vehicle is empty.
pub(crate) fn unshare_orders(s: &Services, vehicle_id: VehicleID, plan: &mut CommandPlan) -> bool {
    if enforce_primary_vehicle(s, vehicle_id).is_none() {
        return false;
    }

    plan.write(&CmdCloneOrder {
        action: CloneOptions::CO_UNSHARE,
        veh_dst: vehicle_id,
        veh_src: VehicleID::Invalid,
    });
    true
}

/// `ScriptOrder::GetOrderDistance`: get the distance between two points for a vehicle type.
/// Use this function to compute the distance between two tiles wrt. a vehicle type.
pub(crate) fn get_order_distance(
    world: &World<'_>,
    vehicle_type: VehicleType,
    origin_tile: TileIndex,
    dest_tile: TileIndex,
) -> i64 {
    if vehicle_type != VehicleType::VT_AIR {
        return distance_manhattan(world, origin_tile, dest_tile);
    }

    // The tile of the airport of the station at `tile`, or else `tile`.
    let airport_tile = |tile| {
        if !is_station_tile(world, tile) {
            return tile;
        }
        let station = Station::get_by_tile(world, tile);
        if station.is_null() {
            return tile;
        }
        let airport = Airport::tile(station);
        if airport == TileIndex::INVALID_TILE {
            tile
        } else {
            airport
        }
    };
    let origin_tile = airport_tile(origin_tile);
    let dest_tile = airport_tile(dest_tile);

    distance_square(world, origin_tile, dest_tile)
}

/// `ScriptOrder::AreOrderFlagsValid`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_are_order_flags_valid(
    s: &Services,
    destination: TileIndex,
    order_flags: ScriptOrderFlags,
) -> u8 {
    u8::from(are_order_flags_valid(
        &script_host::world(s),
        destination,
        order_flags,
    ))
}

/// `ScriptOrder::IsValidConditionalOrder`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_is_valid_conditional_order(
    condition: OrderCondition,
    compare: CompareFunction,
) -> u8 {
    u8::from(is_valid_conditional_order(condition, compare))
}

/// `ScriptOrder::IsValidVehicleOrder`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_is_valid_vehicle_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> u8 {
    u8::from(is_valid_vehicle_order(s, vehicle_id, order_position))
}

/// `ScriptOrder::IsGotoStationOrder`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_is_goto_station_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> u8 {
    u8::from(is_goto_station_order(s, vehicle_id, order_position))
}

/// `ScriptOrder::IsGotoDepotOrder`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_is_goto_depot_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> u8 {
    u8::from(is_goto_depot_order(s, vehicle_id, order_position))
}

/// `ScriptOrder::IsGotoWaypointOrder`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_is_goto_waypoint_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> u8 {
    u8::from(is_goto_waypoint_order(s, vehicle_id, order_position))
}

/// `ScriptOrder::IsConditionalOrder`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_is_conditional_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> u8 {
    u8::from(is_conditional_order(s, vehicle_id, order_position))
}

/// `ScriptOrder::IsVoidOrder`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_is_void_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> u8 {
    u8::from(is_void_order(s, vehicle_id, order_position))
}

/// `ScriptOrder::IsRefitOrder`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_is_refit_order(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> u8 {
    u8::from(is_refit_order(s, vehicle_id, order_position))
}

/// `ScriptOrder::IsCurrentOrderPartOfOrderList`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_is_current_order_part_of_order_list(
    s: &Services,
    vehicle_id: VehicleID,
) -> u8 {
    u8::from(is_current_order_part_of_order_list(s, vehicle_id))
}

/// `ScriptOrder::ResolveOrderPosition`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_resolve_order_position(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> OrderPosition {
    resolve_order_position(s, vehicle_id, order_position)
}

/// `ScriptOrder::GetOrderCount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_get_order_count(
    s: &Services,
    vehicle_id: VehicleID,
) -> i64 {
    get_order_count(s, vehicle_id)
}

/// `ScriptOrder::GetOrderDestination`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_get_order_destination(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> TileIndex {
    get_order_destination(s, vehicle_id, order_position)
}

/// `ScriptOrder::GetOrderFlags`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_get_order_flags(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> ScriptOrderFlags {
    get_order_flags(s, vehicle_id, order_position)
}

/// `ScriptOrder::GetOrderJumpTo`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_get_order_jump_to(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> OrderPosition {
    get_order_jump_to(s, vehicle_id, order_position)
}

/// `ScriptOrder::GetOrderCondition`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_get_order_condition(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> OrderCondition {
    get_order_condition(s, vehicle_id, order_position)
}

/// `ScriptOrder::GetOrderCompareFunction`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_get_order_compare_function(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> CompareFunction {
    get_order_compare_function(s, vehicle_id, order_position)
}

/// `ScriptOrder::GetOrderCompareValue`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_get_order_compare_value(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> i64 {
    get_order_compare_value(s, vehicle_id, order_position)
}

/// `ScriptOrder::GetStopLocation`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_get_stop_location(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> StopLocation {
    get_stop_location(s, vehicle_id, order_position)
}

/// `ScriptOrder::GetOrderRefit`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_get_order_refit(
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> CargoType {
    get_order_refit(s, vehicle_id, order_position)
}

/// `ScriptOrder::SetOrderJumpTo`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_set_order_jump_to(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    jump_to: OrderPosition,
) -> u8 {
    u8::from(set_order_jump_to(
        s,
        vehicle_id,
        order_position,
        jump_to,
        plan,
    ))
}

/// `ScriptOrder::SetOrderCondition`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_set_order_condition(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    condition: OrderCondition,
) -> u8 {
    u8::from(set_order_condition(
        s,
        vehicle_id,
        order_position,
        condition,
        plan,
    ))
}

/// `ScriptOrder::SetOrderCompareFunction`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_set_order_compare_function(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    compare: CompareFunction,
) -> u8 {
    u8::from(set_order_compare_function(
        s,
        vehicle_id,
        order_position,
        compare,
        plan,
    ))
}

/// `ScriptOrder::SetOrderCompareValue`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_set_order_compare_value(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    value: i64,
) -> u8 {
    u8::from(set_order_compare_value(
        s,
        vehicle_id,
        order_position,
        value,
        plan,
    ))
}

/// `ScriptOrder::SetStopLocation`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_set_stop_location(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    stop_location: StopLocation,
) -> u8 {
    u8::from(set_stop_location(
        s,
        vehicle_id,
        order_position,
        stop_location,
        plan,
    ))
}

/// `ScriptOrder::SetOrderRefit`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_set_order_refit(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    refit_cargo: CargoType,
) -> u8 {
    u8::from(set_order_refit(
        s,
        vehicle_id,
        order_position,
        refit_cargo,
        plan,
    ))
}

/// `ScriptOrder::AppendOrder`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_append_order(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    destination: TileIndex,
    order_flags: ScriptOrderFlags,
) -> u8 {
    u8::from(append_order(s, vehicle_id, destination, order_flags, plan))
}

/// `ScriptOrder::AppendConditionalOrder`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_append_conditional_order(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    jump_to: OrderPosition,
) -> u8 {
    u8::from(append_conditional_order(s, vehicle_id, jump_to, plan))
}

/// `ScriptOrder::InsertOrder`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_insert_order(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    destination: TileIndex,
    order_flags: ScriptOrderFlags,
) -> u8 {
    u8::from(insert_order(
        s,
        vehicle_id,
        order_position,
        destination,
        order_flags,
        plan,
    ))
}

/// `ScriptOrder::InsertConditionalOrder`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_insert_conditional_order(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    jump_to: OrderPosition,
) -> u8 {
    u8::from(insert_conditional_order(
        s,
        vehicle_id,
        order_position,
        jump_to,
        plan,
    ))
}

/// `ScriptOrder::RemoveOrder`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_remove_order(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    order_position: OrderPosition,
) -> u8 {
    u8::from(remove_order(s, vehicle_id, order_position, plan))
}

/// `ScriptOrder::SkipToOrder`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_skip_to_order(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    next_order: OrderPosition,
) -> u8 {
    u8::from(skip_to_order(s, vehicle_id, next_order, plan))
}

/// `ScriptOrder::SetOrderFlags` before its first round.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_set_order_flags(
    vehicle_id: VehicleID,
    order_position: OrderPosition,
    order_flags: ScriptOrderFlags,
) {
    set_order_flags(vehicle_id, order_position, order_flags);
}

/// One round of `ScriptOrder::_SetOrderFlags`: its plan, or its result.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_set_order_flags_round(
    plan: &mut CommandPlan,
    s: &Services,
) -> SetOrderFlagsRound {
    set_order_flags_round(s, plan)
}

/// `ScriptOrder::MoveOrder`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_move_order(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    order_position_move: OrderPosition,
    order_position_target: OrderPosition,
) -> u8 {
    u8::from(move_order(
        s,
        vehicle_id,
        order_position_move,
        order_position_target,
        plan,
    ))
}

/// `ScriptOrder::CopyOrders`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_copy_orders(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    main_vehicle_id: VehicleID,
) -> u8 {
    u8::from(clone_orders(
        s,
        CloneOptions::CO_COPY,
        vehicle_id,
        main_vehicle_id,
        plan,
    ))
}

/// `ScriptOrder::ShareOrders`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_share_orders(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
    main_vehicle_id: VehicleID,
) -> u8 {
    u8::from(clone_orders(
        s,
        CloneOptions::CO_SHARE,
        vehicle_id,
        main_vehicle_id,
        plan,
    ))
}

/// `ScriptOrder::UnshareOrders`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_unshare_orders(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: VehicleID,
) -> u8 {
    u8::from(unshare_orders(s, vehicle_id, plan))
}

/// `ScriptOrder::GetOrderDistance`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_get_order_distance(
    s: &Services,
    vehicle_type: VehicleType,
    origin_tile: TileIndex,
    dest_tile: TileIndex,
) -> i64 {
    get_order_distance(&script_host::world(s), vehicle_type, origin_tile, dest_tile)
}

#[cfg(test)]
mod tests;
