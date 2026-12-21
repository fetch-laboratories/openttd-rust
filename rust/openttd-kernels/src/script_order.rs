/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Class that handles all order related functions (`script/api/script_order.cpp`): the order
//! type of a destination tile and the two order rules. The rest of the order API stays
//! native; its insertion path calls [`get_order_type_by_tile`] through its export.

use crate::bitmath_func::has_at_most_one_bit;
use crate::map_func::World;
use crate::order_type::{OrderConditionComparator, OrderConditionVariable, OrderType};
use crate::road_map::RoadTileType;
use crate::script_host::{self, Services};
use crate::tile_type::{TileIndex, TileType};

/// `ScriptOrder::ScriptOrderFlags`: flags that can be used to modify the behaviour of orders.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptOrderFlags(u32);
impl ScriptOrderFlags {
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
}

/// `ScriptOrder::OrderCondition`: all conditions a conditional order can depend on.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

        TileType::MP_WATER => {
            if w.is_ship_depot(t) {
                return OrderType::OT_GOTO_DEPOT;
            }
        }
        TileType::MP_ROAD => {
            if w.get_road_tile_type(t) == RoadTileType::Depot {
                return OrderType::OT_GOTO_DEPOT;
            }
        }
        TileType::MP_RAILWAY => {
            if w.is_rail_depot(t) {
                return OrderType::OT_GOTO_DEPOT;
            }
        }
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

/// `GetOrderTypeByTile`, for the native insertion path.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_order_get_order_type_by_tile(
    s: &Services,
    t: TileIndex,
) -> OrderType {
    get_order_type_by_tile(&script_host::world(s), t)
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

#[cfg(test)]
mod tests;
