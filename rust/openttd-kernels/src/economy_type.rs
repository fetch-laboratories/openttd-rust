/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `economy_type.h` `Price` indices. `services.cpp` asserts every value.

/// `TUNNELBRIDGE_TRACKBIT_FACTOR`: multiplier for how many regular track bits a
/// tunnel/bridge counts.
pub const TUNNELBRIDGE_TRACKBIT_FACTOR: u32 = 4;
/// `LEVELCROSSING_TRACKBIT_FACTOR`: multiplier for how many regular track bits a level
/// crossing counts.
pub const LEVELCROSSING_TRACKBIT_FACTOR: u32 = 2;
/// `ROAD_STOP_TRACKBIT_FACTOR`.
pub const ROAD_STOP_TRACKBIT_FACTOR: u32 = 2;
/// `ROAD_DEPOT_TRACKBIT_FACTOR`: multiplier for how many regular track bits a road depot
/// counts.
pub const ROAD_DEPOT_TRACKBIT_FACTOR: u32 = 2;
/// `LOCK_DEPOT_TILE_FACTOR`: multiplier for how many regular tiles a lock counts.
pub const LOCK_DEPOT_TILE_FACTOR: u32 = 2;

/// Native `EconomyType`: type of the game economy.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EconomyType(u8);
crate::enum_type::impl_underlying!(EconomyType, u8; from_underlying);

impl EconomyType {
    /// Native `ET_BEGIN`.
    pub const ET_BEGIN: Self = Self(0);
    /// Native `ET_ORIGINAL`.
    pub const ET_ORIGINAL: Self = Self(0);
    /// Native `ET_SMOOTH`.
    pub const ET_SMOOTH: Self = Self(1);
    /// Native `ET_FROZEN`.
    pub const ET_FROZEN: Self = Self(2);
    /// Native `ET_END`.
    pub const ET_END: Self = Self(3);
}

/// Native `ExpensesType : uint8_t` carrier.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExpensesType(u8);
crate::enum_type::impl_underlying!(ExpensesType, u8);

/// Native `Price`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Price(u8);
crate::enum_type::impl_underlying!(Price, u8);
crate::enum_type::impl_increment!(Price, u8; range);

impl Price {
    /// Native `PR_BEGIN`.
    pub const PR_BEGIN: Self = Self(0);
    /// Native `PR_STATION_VALUE`.
    pub const PR_STATION_VALUE: Self = Self(0);
    /// Native `PR_BUILD_RAIL`.
    pub const PR_BUILD_RAIL: Self = Self(1);
    /// Native `PR_BUILD_ROAD`.
    pub const PR_BUILD_ROAD: Self = Self(2);
    /// Native `PR_BUILD_SIGNALS`.
    pub const PR_BUILD_SIGNALS: Self = Self(3);
    /// Native `PR_BUILD_BRIDGE`.
    pub const PR_BUILD_BRIDGE: Self = Self(4);
    /// Native `PR_BUILD_DEPOT_TRAIN`.
    pub const PR_BUILD_DEPOT_TRAIN: Self = Self(5);
    /// Native `PR_BUILD_DEPOT_ROAD`.
    pub const PR_BUILD_DEPOT_ROAD: Self = Self(6);
    /// Native `PR_BUILD_DEPOT_SHIP`.
    pub const PR_BUILD_DEPOT_SHIP: Self = Self(7);
    /// Native `PR_BUILD_TUNNEL`.
    pub const PR_BUILD_TUNNEL: Self = Self(8);
    /// Native `PR_BUILD_STATION_RAIL`.
    pub const PR_BUILD_STATION_RAIL: Self = Self(9);
    /// Native `PR_BUILD_STATION_RAIL_LENGTH`.
    pub const PR_BUILD_STATION_RAIL_LENGTH: Self = Self(10);
    /// Native `PR_BUILD_STATION_AIRPORT`.
    pub const PR_BUILD_STATION_AIRPORT: Self = Self(11);
    /// Native `PR_BUILD_STATION_BUS`.
    pub const PR_BUILD_STATION_BUS: Self = Self(12);
    /// Native `PR_BUILD_STATION_TRUCK`.
    pub const PR_BUILD_STATION_TRUCK: Self = Self(13);
    /// Native `PR_BUILD_STATION_DOCK`.
    pub const PR_BUILD_STATION_DOCK: Self = Self(14);
    /// Native `PR_BUILD_VEHICLE_TRAIN`.
    pub const PR_BUILD_VEHICLE_TRAIN: Self = Self(15);
    /// Native `PR_BUILD_VEHICLE_WAGON`.
    pub const PR_BUILD_VEHICLE_WAGON: Self = Self(16);
    /// Native `PR_BUILD_VEHICLE_AIRCRAFT`.
    pub const PR_BUILD_VEHICLE_AIRCRAFT: Self = Self(17);
    /// Native `PR_BUILD_VEHICLE_ROAD`.
    pub const PR_BUILD_VEHICLE_ROAD: Self = Self(18);
    /// Native `PR_BUILD_VEHICLE_SHIP`.
    pub const PR_BUILD_VEHICLE_SHIP: Self = Self(19);
    /// Native `PR_BUILD_TREES`.
    pub const PR_BUILD_TREES: Self = Self(20);
    /// Native `PR_TERRAFORM`.
    pub const PR_TERRAFORM: Self = Self(21);
    /// Native `PR_CLEAR_GRASS`.
    pub const PR_CLEAR_GRASS: Self = Self(22);
    /// Native `PR_CLEAR_ROUGH`.
    pub const PR_CLEAR_ROUGH: Self = Self(23);
    /// Native `PR_CLEAR_ROCKS`.
    pub const PR_CLEAR_ROCKS: Self = Self(24);
    /// Native `PR_CLEAR_FIELDS`.
    pub const PR_CLEAR_FIELDS: Self = Self(25);
    /// Native `PR_CLEAR_TREES`.
    pub const PR_CLEAR_TREES: Self = Self(26);
    /// Native `PR_CLEAR_RAIL`.
    pub const PR_CLEAR_RAIL: Self = Self(27);
    /// Native `PR_CLEAR_SIGNALS`.
    pub const PR_CLEAR_SIGNALS: Self = Self(28);
    /// Native `PR_CLEAR_BRIDGE`.
    pub const PR_CLEAR_BRIDGE: Self = Self(29);
    /// Native `PR_CLEAR_DEPOT_TRAIN`.
    pub const PR_CLEAR_DEPOT_TRAIN: Self = Self(30);
    /// Native `PR_CLEAR_DEPOT_ROAD`.
    pub const PR_CLEAR_DEPOT_ROAD: Self = Self(31);
    /// Native `PR_CLEAR_DEPOT_SHIP`.
    pub const PR_CLEAR_DEPOT_SHIP: Self = Self(32);
    /// Native `PR_CLEAR_TUNNEL`.
    pub const PR_CLEAR_TUNNEL: Self = Self(33);
    /// Native `PR_CLEAR_WATER`.
    pub const PR_CLEAR_WATER: Self = Self(34);
    /// Native `PR_CLEAR_STATION_RAIL`.
    pub const PR_CLEAR_STATION_RAIL: Self = Self(35);
    /// Native `PR_CLEAR_STATION_AIRPORT`.
    pub const PR_CLEAR_STATION_AIRPORT: Self = Self(36);
    /// Native `PR_CLEAR_STATION_BUS`.
    pub const PR_CLEAR_STATION_BUS: Self = Self(37);
    /// Native `PR_CLEAR_STATION_TRUCK`.
    pub const PR_CLEAR_STATION_TRUCK: Self = Self(38);
    /// Native `PR_CLEAR_STATION_DOCK`.
    pub const PR_CLEAR_STATION_DOCK: Self = Self(39);
    /// Native `PR_CLEAR_HOUSE`.
    pub const PR_CLEAR_HOUSE: Self = Self(40);
    /// Native `PR_CLEAR_ROAD`.
    pub const PR_CLEAR_ROAD: Self = Self(41);
    /// Native `PR_RUNNING_TRAIN_STEAM`.
    pub const PR_RUNNING_TRAIN_STEAM: Self = Self(42);
    /// Native `PR_RUNNING_TRAIN_DIESEL`.
    pub const PR_RUNNING_TRAIN_DIESEL: Self = Self(43);
    /// Native `PR_RUNNING_TRAIN_ELECTRIC`.
    pub const PR_RUNNING_TRAIN_ELECTRIC: Self = Self(44);
    /// Native `PR_RUNNING_AIRCRAFT`.
    pub const PR_RUNNING_AIRCRAFT: Self = Self(45);
    /// Native `PR_RUNNING_ROADVEH`.
    pub const PR_RUNNING_ROADVEH: Self = Self(46);
    /// Native `PR_RUNNING_SHIP`.
    pub const PR_RUNNING_SHIP: Self = Self(47);
    /// Native `PR_BUILD_INDUSTRY`.
    pub const PR_BUILD_INDUSTRY: Self = Self(48);
    /// Native `PR_CLEAR_INDUSTRY`.
    pub const PR_CLEAR_INDUSTRY: Self = Self(49);
    /// Native `PR_BUILD_OBJECT`.
    pub const PR_BUILD_OBJECT: Self = Self(50);
    /// Native `PR_CLEAR_OBJECT`.
    pub const PR_CLEAR_OBJECT: Self = Self(51);
    /// Native `PR_BUILD_WAYPOINT_RAIL`.
    pub const PR_BUILD_WAYPOINT_RAIL: Self = Self(52);
    /// Native `PR_CLEAR_WAYPOINT_RAIL`.
    pub const PR_CLEAR_WAYPOINT_RAIL: Self = Self(53);
    /// Native `PR_BUILD_WAYPOINT_BUOY`.
    pub const PR_BUILD_WAYPOINT_BUOY: Self = Self(54);
    /// Native `PR_CLEAR_WAYPOINT_BUOY`.
    pub const PR_CLEAR_WAYPOINT_BUOY: Self = Self(55);
    /// Native `PR_TOWN_ACTION`.
    pub const PR_TOWN_ACTION: Self = Self(56);
    /// Native `PR_BUILD_FOUNDATION`.
    pub const PR_BUILD_FOUNDATION: Self = Self(57);
    /// Native `PR_BUILD_INDUSTRY_RAW`.
    pub const PR_BUILD_INDUSTRY_RAW: Self = Self(58);
    /// Native `PR_BUILD_TOWN`.
    pub const PR_BUILD_TOWN: Self = Self(59);
    /// Native `PR_BUILD_CANAL`.
    pub const PR_BUILD_CANAL: Self = Self(60);
    /// Native `PR_CLEAR_CANAL`.
    pub const PR_CLEAR_CANAL: Self = Self(61);
    /// Native `PR_BUILD_AQUEDUCT`.
    pub const PR_BUILD_AQUEDUCT: Self = Self(62);
    /// Native `PR_CLEAR_AQUEDUCT`.
    pub const PR_CLEAR_AQUEDUCT: Self = Self(63);
    /// Native `PR_BUILD_LOCK`.
    pub const PR_BUILD_LOCK: Self = Self(64);
    /// Native `PR_CLEAR_LOCK`.
    pub const PR_CLEAR_LOCK: Self = Self(65);
    /// Native `PR_INFRASTRUCTURE_RAIL`.
    pub const PR_INFRASTRUCTURE_RAIL: Self = Self(66);
    /// Native `PR_INFRASTRUCTURE_ROAD`.
    pub const PR_INFRASTRUCTURE_ROAD: Self = Self(67);
    /// Native `PR_INFRASTRUCTURE_WATER`.
    pub const PR_INFRASTRUCTURE_WATER: Self = Self(68);
    /// Native `PR_INFRASTRUCTURE_STATION`.
    pub const PR_INFRASTRUCTURE_STATION: Self = Self(69);
    /// Native `PR_INFRASTRUCTURE_AIRPORT`.
    pub const PR_INFRASTRUCTURE_AIRPORT: Self = Self(70);
    /// Native `PR_END`.
    pub const PR_END: Self = Self(71);
    /// Native `INVALID_PRICE`.
    pub const INVALID_PRICE: Self = Self(255);
}

impl ExpensesType {
    /// Construction costs.
    pub const EXPENSES_CONSTRUCTION: Self = Self(0);
    /// New vehicles.
    pub const EXPENSES_NEW_VEHICLES: Self = Self(1);
    /// Running costs trains.
    pub const EXPENSES_TRAIN_RUN: Self = Self(2);
    /// Running costs road vehicles.
    pub const EXPENSES_ROADVEH_RUN: Self = Self(3);
    /// Running costs aircraft.
    pub const EXPENSES_AIRCRAFT_RUN: Self = Self(4);
    /// Running costs ships.
    pub const EXPENSES_SHIP_RUN: Self = Self(5);
    /// Property costs.
    pub const EXPENSES_PROPERTY: Self = Self(6);
    /// Revenue from trains.
    pub const EXPENSES_TRAIN_REVENUE: Self = Self(7);
    /// Revenue from road vehicles.
    pub const EXPENSES_ROADVEH_REVENUE: Self = Self(8);
    /// Revenue from aircraft.
    pub const EXPENSES_AIRCRAFT_REVENUE: Self = Self(9);
    /// Revenue from ships.
    pub const EXPENSES_SHIP_REVENUE: Self = Self(10);
    /// Interest payments over the loan.
    pub const EXPENSES_LOAN_INTEREST: Self = Self(11);
    /// Other expenses.
    pub const EXPENSES_OTHER: Self = Self(12);
    /// Number of expense types.
    pub const EXPENSES_END: Self = Self(13);
    /// Invalid expense type.
    pub const INVALID_EXPENSES: Self = Self(255);
}

/// Native `CargoPaymentID`, retaining every underlying `u32` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CargoPaymentID(u32);
crate::strong_typedef_type::impl_base!(CargoPaymentID, u32);

impl crate::pool::PoolId for CargoPaymentID {
    fn index(self) -> usize {
        self.base() as usize
    }
}

#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (economy_type.h)"
)]
impl CargoPaymentID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(1_044_480);
    /// Native `PoolID::Invalid()`.
    pub const Invalid: Self = Self(1_048_575);
}

impl Price {
    /// Index into native price arrays.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// `ScoreID`: score categories in the detailed performance rating.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ScoreID(u8);
crate::enum_type::impl_underlying!(ScoreID, u8; to_underlying);
crate::enum_type::impl_increment!(ScoreID, u8; range);
impl ScoreID {
    /// Native `SCORE_BEGIN`.
    pub const SCORE_BEGIN: Self = Self(0);
    /// Native `SCORE_VEHICLES`.
    pub const SCORE_VEHICLES: Self = Self(0);
    /// Native `SCORE_STATIONS`.
    pub const SCORE_STATIONS: Self = Self(1);
    /// Native `SCORE_MIN_PROFIT`.
    pub const SCORE_MIN_PROFIT: Self = Self(2);
    /// Native `SCORE_MIN_INCOME`.
    pub const SCORE_MIN_INCOME: Self = Self(3);
    /// Native `SCORE_MAX_INCOME`.
    pub const SCORE_MAX_INCOME: Self = Self(4);
    /// Native `SCORE_DELIVERED`.
    pub const SCORE_DELIVERED: Self = Self(5);
    /// Native `SCORE_CARGO`.
    pub const SCORE_CARGO: Self = Self(6);
    /// Native `SCORE_MONEY`.
    pub const SCORE_MONEY: Self = Self(7);
    /// Native `SCORE_LOAN`.
    pub const SCORE_LOAN: Self = Self(8);
    /// This must always be the last entry.
    pub const SCORE_TOTAL: Self = Self(9);
    /// How many scores are there.
    pub const SCORE_END: Self = Self(10);
}

/// The max score that can be in the performance history.
/// The scores together of `score_info` is allowed to be more!
pub const SCORE_MAX: i32 = 1000;

/// `ScoreInfo`: how the score is computed for a single score id.
#[derive(Clone, Copy, Debug)]
pub struct ScoreInfo {
    /// How much you need to get the perfect score.
    pub needed: i32,
    /// How much score it will give.
    pub score: i32,
}

/// `PriceCategory`: categories of a price bases.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PriceCategory(u8);
impl PriceCategory {
    /// Not affected by difficulty settings.
    pub const PCAT_NONE: Self = Self(0);
    /// Price is affected by "vehicle running cost" difficulty setting.
    pub const PCAT_RUNNING: Self = Self(1);
    /// Price is affected by "construction cost" difficulty setting.
    pub const PCAT_CONSTRUCTION: Self = Self(2);
}

/// The "steps" in loan size, in British Pounds!
pub const LOAN_INTERVAL: i32 = 10000;
/// The size of loan for a new company, in British Pounds!
pub const INITIAL_LOAN: i64 = 100_000;
/// The max amount possible to configure for a max loan of a company.
pub const MAX_LOAN_LIMIT: i64 = 2_000_000_000;

/// Maximum inflation (including fractional part) without causing overflows in `int64_t` price
/// computations.
///
/// This allows for 32 bit base prices (21 are currently needed).
/// Considering the sign bit and 16 fractional bits, there are 15 bits left.
/// 170 years of 4% inflation result in a inflation of about 822, so 10 bits are actually enough.
/// Note that `NewGRF` multipliers share the 16 fractional bits.
/// See `MAX_PRICE_MODIFIER`.
pub const MAX_INFLATION: u64 = (1_u64 << (63 - 32)) - 1;

/// Maximum `NewGRF` price modifiers.
/// Increasing base prices by factor 65536 should be enough.
/// See `MAX_INFLATION`.
pub const MIN_PRICE_MODIFIER: i32 = -8;
/// See `MIN_PRICE_MODIFIER`.
pub const MAX_PRICE_MODIFIER: i32 = 16;
/// `INVALID_PRICE_MODIFIER`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`static const int INVALID_PRICE_MODIFIER = MIN_PRICE_MODIFIER - 1` (economy_type.h), stored and compared as the `int8_t` of `PriceMultipliers`"
)]
pub const INVALID_PRICE_MODIFIER: i8 = (MIN_PRICE_MODIFIER - 1) as i8;
