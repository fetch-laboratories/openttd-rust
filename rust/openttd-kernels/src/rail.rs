/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `rail.cpp` and the `rail.h` helpers over the rail type table.
//!
//! `RailTypeInfo` stays a C++ class in `_railtypes` until its storage port. Rust resolves
//! a rail type once with [`get_rail_type_info`] and reads the members it needs through the
//! returned [`RailTypeInfoRef`]. A `RailTypeInfoRef` is valid for the call that resolved it.
use crate::bitmath_func::SetBitIterator;
use crate::company_type::CompanyID;
use crate::economy_type::Price;
use crate::engine_type::RailVehicleTypes;
use crate::engine_type::VehicleAccelerationModel;
use crate::map_func::World;
use crate::rail_type::{RailType, RailTypeLabel, RailTypes};
use crate::services::Services as Shared;
use crate::tile_type::{TileIndex, TileType};
use crate::timer_game_calendar::CalendarDate;
use crate::timer_game_calendar::CalendarTime;
use crate::transport_type::TransportType;
use crate::type_availability::{Services, company_available, services};
use crate::type_registry::railtypes_hidden_mask;
use crate::vehicle_type::VehicleType;

/// Native `RailTypeInfo`, opaque: Rust holds a `GetRailTypeInfo` result only through a
/// [`RailTypeInfoRef`].
#[repr(C)]
pub struct RailTypeInfo {
    _private: [u8; 0],
}

/// A resolved `const RailTypeInfo *` with the shared table whose readers it calls.
#[derive(Clone, Copy)]
pub(crate) struct RailTypeInfoRef<'a> {
    shared: &'a Shared,
    rti: *const RailTypeInfo,
}

/// `GetRailTypeInfo`: returns the rail type information for a given rail type, through the
/// native helper and its `assert(railtype < RAILTYPE_END)`.
#[inline]
pub(crate) fn get_rail_type_info(shared: &Shared, railtype: RailType) -> RailTypeInfoRef<'_> {
    RailTypeInfoRef {
        shared,
        rti: (shared.rail_type_info)(railtype),
    }
}

impl<'a> RailTypeInfoRef<'a> {
    /// The handle of `&_railtypes[rt]`, for the bodies that index the array without
    /// `GetRailTypeInfo`'s assertion: `rti` is what the type registry's `spec` returned.
    #[inline]
    pub(crate) fn of(shared: &'a Shared, rti: *const RailTypeInfo) -> Self {
        Self { shared, rti }
    }
}

impl RailTypeInfoRef<'_> {
    /// `RailTypeInfo::acceleration_type`: acceleration type of this rail type.
    #[inline]
    pub(crate) fn acceleration_type(self) -> VehicleAccelerationModel {
        VehicleAccelerationModel::from_underlying((self.shared.rail_type_acceleration_type)(
            self.rti,
        ))
    }
    /// `RailTypeInfo::badges`.
    #[inline]
    pub(crate) fn badges(self) -> crate::newgrf_specs::BadgeSpan {
        (self.shared.rail_type_badges)(self.rti)
    }
    /// `RailTypeInfo::compatible_railtypes`: bit mask of rail type numbers that are
    /// compatible with this rail type.
    #[inline]
    pub(crate) fn compatible_railtypes(self) -> RailTypes {
        RailTypes::from_base((self.shared.rail_type_compatible_railtypes)(self.rti))
    }
    /// `RailTypeInfo::cost_multiplier`: cost multiplier for building this rail type.
    #[inline]
    pub(crate) fn cost_multiplier(self) -> u16 {
        (self.shared.rail_type_cost_multiplier)(self.rti)
    }
    /// `RailTypeInfo::curve_speed`: multiplier for curve maximum speed advantage.
    #[inline]
    pub(crate) fn curve_speed(self) -> u8 {
        (self.shared.rail_type_curve_speed)(self.rti)
    }
    /// `RailTypeInfo::maintenance_multiplier`: cost multiplier for maintenance of this rail
    /// type.
    #[inline]
    pub(crate) fn maintenance_multiplier(self) -> u16 {
        (self.shared.rail_type_maintenance_multiplier)(self.rti)
    }
    /// `RailTypeInfo::flags`: bit mask of rail type flags.
    #[inline]
    pub(crate) fn flags(self) -> RailTypeFlags {
        RailTypeFlags((self.shared.rail_type_flags)(self.rti))
    }
    /// `RailTypeInfo::introduces_railtypes`: bitmask of which other rail types are
    /// introduced when this rail type is introduced.
    #[inline]
    pub(crate) fn introduces_railtypes(self) -> RailTypes {
        RailTypes::from_base((self.shared.rail_type_introduces_railtypes)(self.rti))
    }
    /// `RailTypeInfo::introduction_date`: introduction date. When `INVALID_DATE` or a
    /// vehicle using this rail type gets introduced earlier, the vehicle's introduction
    /// date will be used instead for this rail type.
    #[inline]
    pub(crate) fn introduction_date(self) -> CalendarDate {
        CalendarDate::from_base((self.shared.rail_type_introduction_date)(self.rti))
    }
    /// `RailTypeInfo::introduction_required_railtypes`: bitmask of rail types that are
    /// required for this rail type to be introduced at a given `introduction_date`.
    #[inline]
    pub(crate) fn introduction_required_railtypes(self) -> RailTypes {
        RailTypes::from_base((self.shared.rail_type_introduction_required_railtypes)(
            self.rti,
        ))
    }
    /// `RailTypeInfo::label`: unique 32 bit rail type identifier.
    #[inline]
    pub(crate) fn label(self) -> RailTypeLabel {
        RailTypeLabel::from_base((self.shared.rail_type_label)(self.rti))
    }
    /// `RailTypeInfo::max_speed`: maximum speed for vehicles travelling on this rail type.
    #[inline]
    pub(crate) fn max_speed(self) -> u16 {
        (self.shared.rail_type_max_speed)(self.rti)
    }
    /// `RailTypeInfo::powered_railtypes`: bit mask of rail type numbers that are powered
    /// on this rail type.
    #[inline]
    pub(crate) fn powered_railtypes(self) -> RailTypes {
        RailTypes::from_base((self.shared.rail_type_powered_railtypes)(self.rti))
    }
}

/// `RailTypeFlag`: enum holding the rail type flags. Rust reads `Catenary`, `NoLevelCrossing`
/// and `Hidden` only.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RailTypeFlag(u8);
crate::enum_type::impl_underlying!(RailTypeFlag, u8; #[cfg(test)] to_underlying);

#[allow(non_upper_case_globals, reason = "rail.h's RailTypeFlag enumerators")]
impl RailTypeFlag {
    /// Bit number for drawing a catenary.
    pub const Catenary: Self = Self(0);
    /// Bit number for disallowing level crossings.
    pub const NoLevelCrossing: Self = Self(1);
    /// Bit number for hiding from selection.
    pub const Hidden: Self = Self(2);
}

/// `RailTypeFlags`: the set of [`RailTypeFlag`]s.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RailTypeFlags(u8);
crate::strong_typedef_type::impl_base!(RailTypeFlags, u8; from_base);

impl RailTypeFlags {
    /// `BaseBitSet::Test`.
    #[must_use]
    pub const fn test(self, flag: RailTypeFlag) -> bool {
        crate::base_bitset_type::test(self.0 as u64, flag.0)
    }
}

/// `RailTypeSpriteGroup`: sprite groups for a rail type.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RailTypeSpriteGroup(u8);
crate::enum_type::impl_underlying!(RailTypeSpriteGroup, u8; to_underlying);

#[allow(dead_code, reason = "rail.h's whole enum; Rust reads RTSG_END only")]
impl RailTypeSpriteGroup {
    /// Cursor and toolbar icon images
    pub const RTSG_CURSORS: Self = Self(0);
    /// Images for overlaying track
    pub const RTSG_OVERLAY: Self = Self(1);
    /// Main group of ground images
    pub const RTSG_GROUND: Self = Self(2);
    /// Main group of ground images for snow or desert
    pub const RTSG_TUNNEL: Self = Self(3);
    /// Catenary wires
    pub const RTSG_WIRES: Self = Self(4);
    /// Catenary pylons
    pub const RTSG_PYLONS: Self = Self(5);
    /// Bridge surface images
    pub const RTSG_BRIDGE: Self = Self(6);
    /// Level crossing overlay images
    pub const RTSG_CROSSING: Self = Self(7);
    /// Depot images
    pub const RTSG_DEPOT: Self = Self(8);
    /// Fence images
    pub const RTSG_FENCES: Self = Self(9);
    /// Tunnel portal overlay
    pub const RTSG_TUNNEL_PORTAL: Self = Self(10);
    /// Signal images
    pub const RTSG_SIGNALS: Self = Self(11);
    /// Complete ground images
    pub const RTSG_GROUND_COMPLETE: Self = Self(12);
    /// End marker
    pub const RTSG_END: Self = Self(13);
}

/// `GetAllCompatibleRailTypes`: returns all compatible rail types for a set of rail types.
pub(crate) fn get_all_compatible_rail_types(shared: &Shared, railtypes: RailTypes) -> RailTypes {
    let mut compatible = RailTypes::EMPTY;
    for rt in SetBitIterator::new(railtypes.base()).map(RailType::from_underlying) {
        compatible = compatible.with(get_rail_type_info(shared, rt).compatible_railtypes());
    }
    compatible
}

/// `GetAllPoweredRailTypes`: returns all powered rail types for a set of rail types.
pub(crate) fn get_all_powered_rail_types(shared: &Shared, railtypes: RailTypes) -> RailTypes {
    let mut powered = RailTypes::EMPTY;
    for rt in SetBitIterator::new(railtypes.base()).map(RailType::from_underlying) {
        powered = powered.with(get_rail_type_info(shared, rt).powered_railtypes());
    }
    powered
}

/// `GetAllIntroducesRailTypes`: returns all introduced rail types for a set of rail types.
pub(crate) fn get_all_introduces_rail_types(shared: &Shared, railtypes: RailTypes) -> RailTypes {
    let mut introduces = RailTypes::EMPTY;
    for rt in SetBitIterator::new(railtypes.base()).map(RailType::from_underlying) {
        introduces = introduces.with(get_rail_type_info(shared, rt).introduces_railtypes());
    }
    introduces
}

/// `IsCompatibleRail(RailType, RailType)`: checks if an engine of the given `RailType` can
/// drive on a tile with a given `RailType`. This would normally just be an equality check,
/// but for electric rails (which also support non-electric engines).
pub(crate) fn is_compatible_rail(
    shared: &Shared,
    enginetype: RailType,
    tiletype: RailType,
) -> bool {
    get_rail_type_info(shared, enginetype)
        .compatible_railtypes()
        .test(tiletype)
}

/// `IsCompatibleRail(RailTypes, RailType)`: checks if an engine of the given `RailTypes`
/// can drive on a tile with a given `RailType`.
pub(crate) fn is_compatible_rail_types(
    shared: &Shared,
    enginetype: RailTypes,
    tiletype: RailType,
) -> bool {
    get_all_compatible_rail_types(shared, enginetype).test(tiletype)
}

/// `HasPowerOnRail(RailType, RailType)`: checks if an engine of the given `RailType` got
/// power on a tile with a given `RailType`. This would normally just be an equality check,
/// but for electric rails (which also support non-electric engines).
pub(crate) fn has_power_on_rail(shared: &Shared, enginetype: RailType, tiletype: RailType) -> bool {
    get_rail_type_info(shared, enginetype)
        .powered_railtypes()
        .test(tiletype)
}

/// `HasPowerOnRail(RailTypes, RailType)`: checks if an engine of the given `RailTypes` got
/// power on a tile with a given `RailType`.
pub(crate) fn has_power_on_rail_types(
    shared: &Shared,
    enginetype: RailTypes,
    tiletype: RailType,
) -> bool {
    get_all_powered_rail_types(shared, enginetype).test(tiletype)
}

/// `RailNoLevelCrossings`: test if a rail type disallows building level crossings.
pub(crate) fn rail_no_level_crossings(shared: &Shared, rt: RailType) -> bool {
    get_rail_type_info(shared, rt)
        .flags()
        .test(RailTypeFlag::NoLevelCrossing)
}

/// `RailBuildCost`: returns the cost of building the specified railtype.
pub(crate) fn rail_build_cost(shared: &Shared, railtype: RailType) -> i64 {
    crate::services_assert::assert_with(|| railtype < RailType::RAILTYPE_END);
    crate::company::price(Price::PR_BUILD_RAIL).saturating_mul(i64::from(
        get_rail_type_info(shared, railtype).cost_multiplier(),
    )) >> 3
}

/// `RailClearCost`: returns the 'cost' of clearing the specified railtype.
pub(crate) fn rail_clear_cost(shared: &Shared, railtype: RailType) -> i64 {
    /* Clearing rail in fact earns money, but if the build cost is set
     * very low then a loophole exists where money can be made.
     * In this case we limit the removal earnings to 3/4s of the build
     * cost.
     */
    crate::services_assert::assert_with(|| railtype < RailType::RAILTYPE_END);
    std::cmp::max(
        crate::company::price(Price::PR_CLEAR_RAIL),
        rail_build_cost(shared, railtype)
            .saturating_neg()
            .saturating_mul(3)
            / 4,
    )
}

/// `RailConvertCost`: calculates the cost of rail conversion from `from` to `to`, per
/// `TrackBit`.
pub(crate) fn rail_convert_cost(shared: &Shared, from: RailType, to: RailType) -> i64 {
    /* Get the costs for removing and building anew
     * A conversion can never be more costly */
    let rebuildcost = rail_build_cost(shared, to).saturating_add(rail_clear_cost(shared, from));

    /* Conversion between somewhat compatible railtypes:
     * Pay 1/8 of the target rail cost (labour costs) and additionally any difference in the
     * build costs, if the target type is more expensive (material upgrade costs).
     * Upgrade can never be more expensive than re-building. */
    if has_power_on_rail(shared, from, to) || has_power_on_rail(shared, to, from) {
        let upgradecost = (rail_build_cost(shared, to) / 8).saturating_add(std::cmp::max(
            0,
            rail_build_cost(shared, to).saturating_sub(rail_build_cost(shared, from)),
        ));
        return std::cmp::min(upgradecost, rebuildcost);
    }

    /* make the price the same as remove + build new type for rail types
     * which are not compatible in any way */
    rebuildcost
}

impl World<'_> {
    /// `GetTileRailType`: return the rail type of tile, or `INVALID_RAILTYPE` if this is no
    /// rail tile.
    pub(crate) fn get_tile_rail_type(&self, tile: TileIndex) -> RailType {
        match self.kind(tile) {
            TileType::MP_RAILWAY => return self.get_rail_type(tile),
            /* rail/road crossing */
            TileType::MP_ROAD if self.is_level_crossing(tile) => return self.get_rail_type(tile),
            TileType::MP_STATION if self.has_station_rail(tile) => {
                return self.get_rail_type(tile);
            }
            TileType::MP_TUNNELBRIDGE
                if self.get_tunnel_bridge_transport_type(tile) == TransportType::TRANSPORT_RAIL =>
            {
                return self.get_rail_type(tile);
            }
            _ => {}
        }
        RailType::INVALID_RAILTYPE
    }
}

/// `HasRailTypeAvail`: finds out if a company has a certain buildable rail type available.
pub(crate) fn has_rail_type_avail(s: &Services, company: CompanyID, railtype: RailType) -> bool {
    !railtypes_hidden_mask().test(railtype)
        && (s.avail_railtypes)((s.identity().company)(company)).test(railtype)
}

/// `HasAnyRailTypesAvail`: test if any buildable rail type is available for a company.
pub(crate) fn has_any_rail_types_avail(s: &Services, company: CompanyID) -> bool {
    let mut avail = (s.avail_railtypes)((s.identity().company)(company));
    avail = avail.reset(railtypes_hidden_mask());
    avail.any()
}

/// `ValParamRailType`: validate functions for rail building.
pub(crate) fn val_param_rail_type(shared: &Shared, rail: RailType) -> bool {
    rail < RailType::RAILTYPE_END
        && has_rail_type_avail(
            services(shared),
            CompanyID::from_base((shared.current_company)()),
            rail,
        )
}

/// The shared table the availability table names.
#[allow(unsafe_code)]
fn shared_of(s: &Services) -> &Shared {
    // SAFETY: The availability table names the process-lifetime shared table.
    unsafe { &*s.shared }
}

/// `Engine::IterateType(VEH_TRAIN)`: each train engine in ascending ID order.
fn train_engines(s: &Services) -> impl Iterator<Item = crate::vehicle::EngineRef> + '_ {
    crate::engine_capabilities::iterate_type(s.capabilities(), VehicleType::VEH_TRAIN)
}

/// `AddDateIntroducedRailTypes`: add the rail types that are to be introduced at the given
/// date.
pub(crate) fn add_date_introduced_rail_types(
    s: &Services,
    current: RailTypes,
    date: CalendarDate,
) -> RailTypes {
    let shared = shared_of(s);
    let mut rts = current;

    for rt in RailType::range(RailType::RAILTYPE_BEGIN, RailType::RAILTYPE_END) {
        let rti = get_rail_type_info(shared, rt);
        /* Unused rail type. */
        if rti.label() == RailTypeLabel::from_base(0) {
            continue;
        }

        /* Not date introduced. */
        let introduction_date = rti.introduction_date();
        if !crate::timer_game_calendar::is_introduction_date(introduction_date) {
            continue;
        }

        /* Not yet introduced at this date. */
        if introduction_date > date {
            continue;
        }

        /* Have we introduced all required railtypes? */
        let required = rti.introduction_required_railtypes();
        if !rts.all(required) {
            continue;
        }

        rts = rts.with(rti.introduces_railtypes());
    }

    /* When we added railtypes we need to run this method again; the added
     * railtypes might enable more rail types to become introduced. */
    if rts == current {
        rts
    } else {
        add_date_introduced_rail_types(s, rts, date)
    }
}

/// The `RailVehicleInfo::railtypes` of a train engine the caller's gates admitted, or its
/// introduced rail types, after the original's `assert(rvi->railtypes.Any())`.
fn engine_rail_types(s: &Services, railtypes: RailTypes, introduces: bool) -> RailTypes {
    crate::services_assert::assert_with(|| railtypes.any());
    if introduces {
        get_all_introduces_rail_types(shared_of(s), railtypes)
    } else {
        railtypes
    }
}

/// `GetCompanyRailTypes`: get the rail types the given company can build.
pub(crate) fn get_company_rail_types(
    s: &Services,
    company: CompanyID,
    introduces: bool,
) -> RailTypes {
    let mut rts = RailTypes::EMPTY;
    for engine in train_engines(s) {
        if engine
            .info()
            .climates()
            .test(shared_of(s).settings().landscape())
            && company_available(engine, company)
            && engine.rail_veh_info().railveh_type() != RailVehicleTypes::RAILVEH_WAGON
        {
            rts = rts.with(engine_rail_types(
                s,
                engine.rail_veh_info().railtypes(),
                introduces,
            ));
        }
    }

    if introduces {
        return add_date_introduced_rail_types(s, rts, crate::timer_game_common::calendar_date());
    }
    rts
}

/// `GetRailTypes`: get list of rail types, regardless of company availability.
pub(crate) fn get_rail_types(s: &Services, introduces: bool) -> RailTypes {
    let mut rts = RailTypes::EMPTY;
    for engine in train_engines(s) {
        if !engine
            .info()
            .climates()
            .test(shared_of(s).settings().landscape())
        {
            continue;
        }

        if engine.rail_veh_info().railveh_type() != RailVehicleTypes::RAILVEH_WAGON {
            rts = rts.with(engine_rail_types(
                s,
                engine.rail_veh_info().railtypes(),
                introduces,
            ));
        }
    }

    if introduces {
        return add_date_introduced_rail_types(s, rts, CalendarTime::MAX_DATE);
    }
    rts
}

/* Shims for `src/rail.cpp`'s facades. */

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_has_rail_type(s: &Services, company: u8, rt: u8) -> u8 {
    u8::from(has_rail_type_avail(
        s,
        CompanyID::from_base(company),
        RailType::from_underlying(rt),
    ))
}
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_has_any_rail_types_abi(s: &Services, company: u8) -> u8 {
    u8::from(has_any_rail_types_avail(s, CompanyID::from_base(company)))
}
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_val_rail_type(shared: &Shared, rt: u8) -> u8 {
    u8::from(val_param_rail_type(shared, RailType::from_underlying(rt)))
}
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_add_date_rail_types(s: &Services, current: u64, date: i32) -> u64 {
    add_date_introduced_rail_types(
        s,
        RailTypes::from_base(current),
        CalendarDate::from_base(date),
    )
    .base()
}
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_company_rail_types(
    s: &Services,
    company: u8,
    introduces: bool,
) -> u64 {
    get_company_rail_types(s, CompanyID::from_base(company), introduces).base()
}
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_rail_types(s: &Services, introduces: bool) -> u64 {
    get_rail_types(s, introduces).base()
}

/// `RailMaintenanceCost`: calculates the maintenance cost of a number of track bits of
/// `railtype`, with `total_num` track bits of all rail types.
///
/// Each factor reaches `Money`'s `operator*=(const int)`, so `num` and `1 + IntSqrt(total_num)`
/// pass through `int` before the saturating multiplication.
#[allow(
    clippy::cast_possible_wrap,
    reason = "OverflowSafeInt::operator*(uint)'s conversion of its factor to operator*=(const int)"
)]
pub(crate) fn rail_maintenance_cost(
    shared: &Shared,
    railtype: RailType,
    num: u32,
    total_num: u32,
) -> i64 {
    crate::services_assert::assert_with(|| railtype < RailType::RAILTYPE_END);
    // 4 bits fraction for the multiplier and 7 bits scaling.
    crate::company::price(Price::PR_INFRASTRUCTURE_RAIL)
        .saturating_mul(i64::from(
            get_rail_type_info(shared, railtype).maintenance_multiplier(),
        ))
        .saturating_mul(i64::from(num as i32))
        .saturating_mul(i64::from((1 + crate::math::int_sqrt(total_num)) as i32))
        >> 11
}

/// `SignalMaintenanceCost`: calculates the maintenance cost of a number of signals.
///
/// As `rail_maintenance_cost`, `num` and `1 + IntSqrt(num)` pass through `int`.
#[allow(
    clippy::cast_possible_wrap,
    reason = "OverflowSafeInt::operator*(uint)'s conversion of its factor to operator*=(const int)"
)]
pub(crate) fn signal_maintenance_cost(num: u32) -> i64 {
    // 1 bit fraction for the multiplier and 7 bits scaling.
    crate::company::price(Price::PR_INFRASTRUCTURE_RAIL)
        .saturating_mul(15)
        .saturating_mul(i64::from(num as i32))
        .saturating_mul(i64::from((1 + crate::math::int_sqrt(num)) as i32))
        >> 8
}

#[cfg(test)]
mod maintenance_tests {
    use super::{RailTypeInfo, rail_maintenance_cost, signal_maintenance_cost};
    use crate::company::price;
    use crate::company::testing::set_price;
    use crate::economy_type::Price;
    use crate::rail_type::RailType;
    use std::cell::Cell;

    /// The one stand-in `RailTypeInfo`, whose maintenance multiplier `MULTIPLIER` holds.
    static INFO: u8 = 0;
    thread_local! {
        static MULTIPLIER: Cell<u16> = const { Cell::new(0) };
    }
    extern "C" fn rail_type_info(rt: RailType) -> *const RailTypeInfo {
        assert_eq!(rt, RailType::RAILTYPE_MONO);
        (&raw const INFO).cast()
    }
    extern "C" fn maintenance_multiplier(rti: *const RailTypeInfo) -> u16 {
        assert_eq!(rti, (&raw const INFO).cast());
        MULTIPLIER.with(Cell::get)
    }

    /// `RailMaintenanceCost` is `_price[PR_INFRASTRUCTURE_RAIL]` times `maintenance_multiplier`,
    /// `num` and `1 + IntSqrt(total_num)`, shifted right by 11, in `Money`, worked out by hand:
    /// each factor passes through `OverflowSafeInt::operator*=(const int)`, so a `num` past
    /// `INT32_MAX` multiplies as its negative `int`, and a product past `Money`'s range
    /// saturates before the shift.
    #[test]
    fn rail_maintenance_cost_follows_the_original_formula() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let s = crate::services::Services {
            rail_type_info,
            rail_type_maintenance_multiplier: maintenance_multiplier,
            ..crate::test_tables::SHARED
        };
        let saved = price(Price::PR_INFRASTRUCTURE_RAIL);
        let cost = |price: i64, multiplier: u16, num: u32, total_num: u32| {
            set_price(Price::PR_INFRASTRUCTURE_RAIL, price);
            MULTIPLIER.with(|m| m.set(multiplier));
            rail_maintenance_cost(&s, RailType::RAILTYPE_MONO, num, total_num)
        };
        // 1000 * 20 * 5 * (1 + 10) = 1,100,000; >> 11 = 537.
        assert_eq!(cost(1000, 20, 5, 100), 537);
        // `int(4,000,000,000)` is -294,967,296 and `IntSqrt(UINT32_MAX)` rounds to 65,536:
        // 3 * 1 * -294,967,296 * 65,537 = -57,993,815,033,856; >> 11 = -28,317,292,497.
        assert_eq!(cost(3, 1, 4_000_000_000, u32::MAX), -28_317_292_497);
        // Saturation at either end of `Money`, then the arithmetic shift.
        assert_eq!(cost(i64::MAX / 2, 3, 1, 0), i64::MAX >> 11);
        assert_eq!(cost(i64::MIN / 2, 3, 1, 0), i64::MIN >> 11);
        set_price(Price::PR_INFRASTRUCTURE_RAIL, saved);
    }

    /// `SignalMaintenanceCost` is `_price[PR_INFRASTRUCTURE_RAIL]` times 15, `num` and
    /// `1 + IntSqrt(num)`, shifted right by 8, in `Money`, worked out by hand as
    /// `rail_maintenance_cost_follows_the_original_formula` is.
    #[test]
    fn signal_maintenance_cost_follows_the_original_formula() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let saved = price(Price::PR_INFRASTRUCTURE_RAIL);
        let cost = |price: i64, num: u32| {
            set_price(Price::PR_INFRASTRUCTURE_RAIL, price);
            signal_maintenance_cost(num)
        };
        // 1000 * 15 * 5 * (1 + 2) = 225,000; >> 8 = 878.
        assert_eq!(cost(1000, 5), 878);
        // 3 * 15 * -294,967,296 * 63,247 = -839,510,845,655,040; >> 8 = -3,279,339,240,840.
        assert_eq!(cost(3, 4_000_000_000), -3_279_339_240_840);
        // Saturation at either end of `Money`, then the arithmetic shift.
        assert_eq!(cost(i64::MAX / 2, 3), i64::MAX >> 8);
        assert_eq!(cost(i64::MIN / 2, 3), i64::MIN >> 8);
        set_price(Price::PR_INFRASTRUCTURE_RAIL, saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Lifecycle;
    use std::cell::RefCell;

    /// One fixture rail type's members.
    #[derive(Clone, Copy, Default)]
    struct Info {
        label: u32,
        date: i32,
        required: u64,
        introduces: u64,
        compatible: u64,
        powered: u64,
        cost: u16,
        flags: u8,
    }

    thread_local! {
        static TYPES: RefCell<Vec<Info>> = RefCell::new(vec![Info::default(); 64]);
        /// Each `(rail type, member)` read, in order; member 0 is `GetRailTypeInfo`.
        static READS: RefCell<Vec<(u8, char)>> = const { RefCell::new(Vec::new()) };
        static ENGINES: RefCell<Vec<Lifecycle>> = const { RefCell::new(Vec::new()) };
    }

    /// The fixture record of the rail type the handle encodes as its address.
    fn read(rti: *const RailTypeInfo, member: char) -> Info {
        let rt = u8::try_from(rti as usize).unwrap();
        READS.with(|r| r.borrow_mut().push((rt, member)));
        TYPES.with(|t| t.borrow()[usize::from(rt)])
    }
    extern "C" fn rail_type_info(rt: RailType) -> *const RailTypeInfo {
        READS.with(|r| r.borrow_mut().push((rt.to_underlying(), 'i')));
        std::ptr::without_provenance(usize::from(rt.to_underlying()))
    }
    extern "C" fn label(rti: *const RailTypeInfo) -> u32 {
        read(rti, 'l').label
    }
    extern "C" fn date(rti: *const RailTypeInfo) -> i32 {
        read(rti, 'd').date
    }
    extern "C" fn required(rti: *const RailTypeInfo) -> u64 {
        read(rti, 'r').required
    }
    extern "C" fn introduces(rti: *const RailTypeInfo) -> u64 {
        read(rti, 'n').introduces
    }
    extern "C" fn compatible(rti: *const RailTypeInfo) -> u64 {
        read(rti, 'c').compatible
    }
    extern "C" fn powered(rti: *const RailTypeInfo) -> u64 {
        read(rti, 'p').powered
    }
    extern "C" fn cost(rti: *const RailTypeInfo) -> u16 {
        read(rti, 'm').cost
    }
    extern "C" fn flags(rti: *const RailTypeInfo) -> u8 {
        read(rti, 'f').flags
    }
    /// The fixture engines in order: the record at or after `from`.
    extern "C" fn next(from: u32) -> *const Lifecycle {
        ENGINES.with(|e| {
            e.borrow()
                .get(from as usize)
                .map_or(std::ptr::null(), |record| &raw const *record)
        })
    }
    /// The fixture engine's index: its position in the list.
    extern "C" fn id(record: *const Lifecycle) -> u16 {
        ENGINES.with(|e| {
            let engines = e.borrow();
            let index = engines
                .iter()
                .position(|r| std::ptr::eq(r, record))
                .unwrap();
            u16::try_from(index).unwrap()
        })
    }
    extern "C" fn avail_railtypes(_: *mut crate::company_type::OpenTTDCompany) -> RailTypes {
        RailTypes::from_base(u64::MAX)
    }

    /// The shared table over the fixture rail types, and an availability table over it and
    /// the fixture engines, in the temperate climate.
    fn tables(types: &[(u8, Info)]) -> &'static Services {
        static TEMPERATE: u8 = 0;
        TYPES.with(|t| {
            let mut t = t.borrow_mut();
            for &(rt, info) in types {
                t[usize::from(rt)] = info;
            }
        });
        let settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
            climate: &raw const TEMPERATE,
            ..crate::settings_type::SettingAddresses::NULL
        }));
        let shared = Box::leak(Box::new(Shared {
            settings,
            rail_type_compatible_railtypes: compatible,
            rail_type_cost_multiplier: cost,
            rail_type_flags: flags,
            rail_type_info,
            rail_type_introduces_railtypes: introduces,
            rail_type_introduction_date: date,
            rail_type_introduction_required_railtypes: required,
            rail_type_label: label,
            rail_type_powered_railtypes: powered,
            ..crate::test_tables::SHARED
        }));
        let mut capabilities = crate::engine_capabilities::TEST_TABLE;
        capabilities.next = next;
        capabilities.id = id;
        let capabilities = Box::leak(Box::new(capabilities));
        Box::leak(Box::new(Services {
            avail_railtypes,
            capabilities,
            shared,
            ..crate::test_tables::TYPE_AVAILABILITY
        }))
    }
    fn reads() -> Vec<(u8, char)> {
        READS.with(|r| std::mem::take(&mut *r.borrow_mut()))
    }
    fn set(bits: &[u8]) -> RailTypes {
        RailTypes::from_base(bits.iter().fold(0, |m, &b| m | 1 << b))
    }

    /// The `rail.h` unions over a two-type set return the union of each type's member and
    /// resolve each type once; the compatibility and power tests follow them for either
    /// overload.
    #[test]
    fn unions_resolve_each_type_once_and_the_tests_follow_them() {
        let types = [
            (
                1,
                Info {
                    compatible: 0b0011,
                    powered: 0b0100,
                    introduces: 0b1_0000,
                    ..Info::default()
                },
            ),
            (
                2,
                Info {
                    compatible: 0b1000,
                    powered: 0b0110,
                    introduces: 0b10_0000,
                    ..Info::default()
                },
            ),
        ];
        let s = tables(&types);
        let shared = shared_of(s);
        let both = set(&[1, 2]);
        reads();
        assert_eq!(
            get_all_compatible_rail_types(shared, both),
            RailTypes::from_base(0b1011)
        );
        assert_eq!(reads(), [(1, 'i'), (1, 'c'), (2, 'i'), (2, 'c')]);
        assert_eq!(
            get_all_powered_rail_types(shared, both),
            RailTypes::from_base(0b0110)
        );
        assert_eq!(reads(), [(1, 'i'), (1, 'p'), (2, 'i'), (2, 'p')]);
        assert_eq!(
            get_all_introduces_rail_types(shared, both),
            RailTypes::from_base(0b11_0000)
        );
        assert_eq!(reads(), [(1, 'i'), (1, 'n'), (2, 'i'), (2, 'n')]);

        assert!(is_compatible_rail(
            shared,
            RailType::from_underlying(1),
            RailType::from_underlying(0)
        ));
        assert!(!is_compatible_rail(
            shared,
            RailType::from_underlying(1),
            RailType::from_underlying(3)
        ));
        assert!(is_compatible_rail_types(
            shared,
            both,
            RailType::from_underlying(3)
        ));
        assert!(!is_compatible_rail_types(
            shared,
            both,
            RailType::from_underlying(2)
        ));
        assert!(!has_power_on_rail(
            shared,
            RailType::from_underlying(1),
            RailType::from_underlying(1)
        ));
        assert!(has_power_on_rail(
            shared,
            RailType::from_underlying(2),
            RailType::from_underlying(1)
        ));
        assert!(has_power_on_rail_types(
            shared,
            both,
            RailType::from_underlying(2)
        ));
        assert!(!has_power_on_rail_types(
            shared,
            both,
            RailType::from_underlying(0)
        ));
    }

    /// `rail.h`'s cost helpers: the build cost scales `PR_BUILD_RAIL` by the type's
    /// multiplier in eighths; the clear cost is `PR_CLEAR_RAIL` unless three quarters of the
    /// negated build cost is larger; conversion between types with power one way takes the
    /// cheaper of the upgrade and the rebuild, and between unrelated types the rebuild; the
    /// crossing test follows the type's flag.
    #[test]
    fn cost_helpers_follow_rail_h() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let types = [
            (
                1,
                Info {
                    powered: 0b100,
                    cost: 8,
                    flags: 1 << RailTypeFlag::NoLevelCrossing.to_underlying(),
                    ..Info::default()
                },
            ),
            (
                2,
                Info {
                    cost: 24,
                    ..Info::default()
                },
            ),
            (
                3,
                Info {
                    cost: 16,
                    ..Info::default()
                },
            ),
        ];
        let set_price = crate::economy_func::tests::set_price;
        let shared = shared_of(tables(&types));
        let build = set_price(Price::PR_BUILD_RAIL, 800);
        let clear = set_price(Price::PR_CLEAR_RAIL, -100);

        assert_eq!(rail_build_cost(shared, RailType::from_underlying(1)), 800);
        assert_eq!(rail_build_cost(shared, RailType::from_underlying(2)), 2400);
        assert_eq!(rail_clear_cost(shared, RailType::from_underlying(1)), -100);
        // Upgrade 2400 / 8 + (2400 - 800) is below the rebuild 2400 + -100.
        assert_eq!(
            rail_convert_cost(
                shared,
                RailType::from_underlying(1),
                RailType::from_underlying(2)
            ),
            1900
        );
        // No power either way: build 1600 plus clear max(-100, -1800).
        assert_eq!(
            rail_convert_cost(
                shared,
                RailType::from_underlying(2),
                RailType::from_underlying(3)
            ),
            1500
        );

        set_price(Price::PR_CLEAR_RAIL, -1000);
        assert_eq!(rail_clear_cost(shared, RailType::from_underlying(1)), -600);
        // The rebuild 2400 + -600 is now below the upgrade 1900.
        assert_eq!(
            rail_convert_cost(
                shared,
                RailType::from_underlying(1),
                RailType::from_underlying(2)
            ),
            1800
        );

        assert!(rail_no_level_crossings(
            shared,
            RailType::from_underlying(1)
        ));
        assert!(!rail_no_level_crossings(
            shared,
            RailType::from_underlying(2)
        ));

        set_price(Price::PR_BUILD_RAIL, build);
        set_price(Price::PR_CLEAR_RAIL, clear);
    }

    /// `AddDateIntroducedRailTypes` skips an unused type, one not date introduced, one not
    /// yet introduced and one whose required types are missing, reading no member after
    /// the test that fails, and runs again when a type it introduced enables another.
    #[test]
    fn date_introduction_skips_each_gate_and_runs_again() {
        let l = u32::from_be_bytes(*b"TEST");
        let types = [
            (
                0,
                Info {
                    label: 0,
                    introduces: set(&[5]).base(),
                    ..Info::default()
                },
            ),
            (
                1,
                Info {
                    label: l,
                    date: -1,
                    introduces: set(&[6]).base(),
                    ..Info::default()
                },
            ),
            (
                2,
                Info {
                    label: l,
                    date: CalendarTime::MAX_DATE.base(),
                    introduces: set(&[6]).base(),
                    ..Info::default()
                },
            ),
            (
                3,
                Info {
                    label: l,
                    date: 200,
                    introduces: set(&[7]).base(),
                    ..Info::default()
                },
            ),
            (
                4,
                Info {
                    label: l,
                    date: 50,
                    required: set(&[9]).base(),
                    introduces: set(&[8]).base(),
                    ..Info::default()
                },
            ),
            (
                5,
                Info {
                    label: l,
                    date: 100,
                    introduces: set(&[10]).base(),
                    ..Info::default()
                },
            ),
            (
                20,
                Info {
                    label: l,
                    date: 50,
                    required: set(&[21]).base(),
                    introduces: set(&[22]).base(),
                    ..Info::default()
                },
            ),
            (
                30,
                Info {
                    label: l,
                    date: 0,
                    introduces: set(&[21]).base(),
                    ..Info::default()
                },
            ),
        ];
        let s = tables(&types);
        reads();
        let rts = add_date_introduced_rail_types(s, RailTypes::EMPTY, CalendarDate::from_base(100));
        assert_eq!(rts, set(&[10, 21, 22]));
        let first: String = reads()
            .into_iter()
            .filter(|&(rt, m)| rt < 6 && m != 'i')
            .take(15)
            .fold(String::new(), |mut out, (rt, m)| {
                out.push_str(&rt.to_string());
                out.push(m);
                out.push(' ');
                out
            });
        assert_eq!(first, "0l 1l 1d 2l 2d 3l 3d 4l 4d 4r 5l 5d 5r 5n 0l ");
        // A fixed point is returned as it is.
        assert_eq!(
            add_date_introduced_rail_types(s, rts, CalendarDate::from_base(100)),
            rts
        );
    }

    /// `GetCompanyRailTypes` and `GetRailTypes` differ for an engine that fails only the
    /// company's availability gate, and both skip wagons.
    #[test]
    fn company_rail_types_gate_on_availability_and_skip_wagons() {
        let engine = |railtypes: u8, wagon: bool, company_avail: u16| {
            let mut record = Lifecycle::default();
            record.r#type = VehicleType::VEH_TRAIN;
            record.vehicle_info_type = VehicleType::VEH_TRAIN;
            record.company_avail = company_avail;
            // The calendar date is 0, before its first year of exclusivity ends.
            record.intro_date = 1000;
            record.info.climates = 1;
            record.vehicle_info = crate::engine::records::VehicleInfo {
                rail: crate::engine::records::RailVehicleInfo {
                    railtypes: set(&[railtypes]).base(),
                    railveh_type: if wagon {
                        RailVehicleTypes::RAILVEH_WAGON.to_underlying()
                    } else {
                        0
                    },
                    ..crate::engine::records::RailVehicleInfo::default()
                },
            };
            record
        };
        ENGINES.with(|e| {
            *e.borrow_mut() = vec![engine(0, false, 0), engine(2, true, 1), engine(1, false, 1)];
        });
        let types = [
            (
                0,
                Info {
                    introduces: set(&[3]).base(),
                    ..Info::default()
                },
            ),
            (
                1,
                Info {
                    introduces: set(&[4]).base(),
                    ..Info::default()
                },
            ),
        ];
        let s = tables(&types);
        assert_eq!(
            get_company_rail_types(s, CompanyID::from_base(0), false),
            set(&[1])
        );
        assert_eq!(get_rail_types(s, false), set(&[0, 1]));
        assert_eq!(
            get_company_rail_types(s, CompanyID::from_base(0), true),
            set(&[4])
        );
        assert_eq!(get_rail_types(s, true), set(&[3, 4]));
    }
}
