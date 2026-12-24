/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Class that handles all industry related functions (`script/api/script_industry.cpp`), except
//! `ScriptIndustry::GetName`, which returns its native string to the VM.
//!
//! Contract: the script API runs under the game-state mutex, and the industries are read in
//! place in their pool. No reference to an industry is live across a call that can reach one:
//! the refusal callback receives the pointer.

use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::company_type::Owner;
use crate::history_type::LAST_MONTH;
use crate::industry::commands::{
    CmdIndustrySetExclusivity, CmdIndustrySetFlags, CmdIndustrySetProduction, CmdIndustrySetText,
};
use crate::industry::resolver::industry_temporarily_refuses_cargo;
use crate::industry::{
    self, INDUSTRY_POOL, Industry, IndustryControlFlags, PRODLEVEL_MAXIMUM, PRODLEVEL_MINIMUM,
    ProducedHistory, industry_services,
};
use crate::industry_type::{IndustryID, IndustryType};
use crate::industrytype::{self, IndustryBehaviour, get_industry_spec};
use crate::math::to_percent8;
use crate::script_cargo::is_valid_cargo;
use crate::script_company::{self, CompanyID};
use crate::script_date::Date;
use crate::script_error::{enforce_deity_mode, enforce_precondition};
use crate::script_host::{self, Services};
use crate::script_map::{distance_manhattan, distance_square};
use crate::script_object::{CommandPlan, FatalError};
use crate::script_text::{self, TextInput};
use crate::tile_type::{TileIndex, TileType};

/// `ScriptIndustry::CargoAcceptState`: ways for an industry to accept a cargo.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CargoAcceptState(i32);
impl CargoAcceptState {
    /// The `CargoType` is not accepted by this industry.
    pub const CAS_NOT_ACCEPTED: Self = Self(0);
    /// The industry currently accepts this `CargoType`.
    pub const CAS_ACCEPTED: Self = Self(1);
    /// The industry temporarily refuses to accept this `CargoType` but may do so again in the
    /// future.
    pub const CAS_TEMP_REFUSED: Self = Self(2);
}

/// What `read` reads of the industry, or `None` when the index is not valid. `read` calls
/// nothing that can reach an industry, so the borrow is the only one.
#[expect(unsafe_code, reason = "a short borrow of the live industry")]
fn read_industry<T>(industry_id: IndustryID, read: impl FnOnce(&Industry) -> T) -> Option<T> {
    // SAFETY: The module's contract: a live industry, borrowed only for `read`.
    INDUSTRY_POOL
        .get_if_valid(industry_id)
        .map(|i| unsafe { read(&*i) })
}

/// `ScriptIndustry::GetIndustryCount`: gets the number of industries.
#[expect(
    clippy::cast_possible_wrap,
    reason = "ScriptIndustry::GetIndustryCount returns the pool's size_t as SQInteger"
)]
pub(crate) fn get_industry_count() -> i64 {
    INDUSTRY_POOL.num_items() as i64
}

/// `ScriptIndustry::IsValidIndustry`: checks whether the given industry index is valid.
pub(crate) fn is_valid_industry(industry_id: IndustryID) -> bool {
    INDUSTRY_POOL.get_if_valid(industry_id).is_some()
}

/// `ScriptIndustry::GetIndustryID`: get the `IndustryID` of a tile, if there is an industry.
pub(crate) fn get_industry_id(s: &Services, tile: TileIndex) -> IndustryID {
    let world = script_host::world(s);
    if !world.is_valid_tile(tile) || !world.is_tile_type(tile, TileType::MP_INDUSTRY) {
        return IndustryID::Invalid;
    }
    world.get_industry_index(tile)
}

/// `ScriptIndustry::GetConstructionDate`: get the economy-date the industry was constructed.
pub(crate) fn get_construction_date(industry_id: IndustryID) -> Date {
    read_industry(industry_id, |i| {
        Date::from_underlying(i.construction_date.base())
    })
    .unwrap_or(Date::DATE_INVALID)
}

/// `ScriptIndustry::SetText`: set the custom text of an industry, shown in the GUI.
pub(crate) fn set_text(
    industry_id: IndustryID,
    text: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(is_valid_industry(industry_id)) {
        return Ok(false);
    }

    let text = script_text::encode_optional(text)?;
    plan.write(&CmdIndustrySetText {
        ind_id: industry_id,
        text: text.as_bytes(),
    });
    Ok(true)
}

/// `ScriptIndustry::IsCargoAccepted`: see whether an industry currently accepts a certain cargo.
#[expect(unsafe_code, reason = "resolves the callback of the live industry")]
pub(crate) fn is_cargo_accepted(
    industry_id: IndustryID,
    cargo_type: CargoType,
) -> CargoAcceptState {
    let Some(i) = INDUSTRY_POOL.get_if_valid(industry_id) else {
        return CargoAcceptState::CAS_NOT_ACCEPTED;
    };
    if !is_valid_cargo(cargo_type) {
        return CargoAcceptState::CAS_NOT_ACCEPTED;
    }

    // SAFETY: The module's contract: a live industry; no reference to it spans the callback.
    unsafe {
        if industry::get_cargo_accepted(i, cargo_type).is_none() {
            return CargoAcceptState::CAS_NOT_ACCEPTED;
        }
        if industry_temporarily_refuses_cargo(i, cargo_type, industry_services().resolver()) {
            return CargoAcceptState::CAS_TEMP_REFUSED;
        }
    }

    CargoAcceptState::CAS_ACCEPTED
}

/// `ScriptIndustry::GetStockpiledCargo`: get the amount of cargo stockpiled for processing.
#[expect(unsafe_code, reason = "looks the cargo up in the live industry")]
pub(crate) fn get_stockpiled_cargo(industry_id: IndustryID, cargo_type: CargoType) -> i64 {
    if !is_valid_industry(industry_id) {
        return -1;
    }
    if !is_valid_cargo(cargo_type) {
        return -1;
    }

    read_industry(industry_id, |i| {
        // SAFETY: The module's contract: a live industry, which nothing changes during the read.
        unsafe { industry::get_cargo_accepted(i, cargo_type) }
            .map(|it| i64::from(i.accepted.as_slice()[it].waiting))
    })
    .flatten()
    .unwrap_or(-1)
}

/// The last month's production of a cargo, or `None` for an invalid industry or cargo and for
/// a cargo the industry does not produce.
#[expect(unsafe_code, reason = "looks the cargo up in the live industry")]
fn last_month(industry_id: IndustryID, cargo_type: CargoType) -> Option<ProducedHistory> {
    if !is_valid_industry(industry_id) {
        return None;
    }
    if !is_valid_cargo(cargo_type) {
        return None;
    }

    read_industry(industry_id, |i| {
        // SAFETY: The module's contract: a live industry, which nothing changes during the read.
        unsafe { industry::get_cargo_produced(i, cargo_type) }
            .map(|it| i.produced.as_slice()[it].history[usize::from(LAST_MONTH)])
    })
    .flatten()
}

/// `ScriptIndustry::GetLastMonthProduction`: get the total last economy-month's production of
/// the given cargo at an industry.
pub(crate) fn get_last_month_production(industry_id: IndustryID, cargo_type: CargoType) -> i64 {
    last_month(industry_id, cargo_type).map_or(-1, |history| i64::from(history.production))
}

/// `ScriptIndustry::GetLastMonthTransported`: get the total amount of cargo transported from an
/// industry last economy-month.
pub(crate) fn get_last_month_transported(industry_id: IndustryID, cargo_type: CargoType) -> i64 {
    last_month(industry_id, cargo_type).map_or(-1, |history| i64::from(history.transported))
}

/// `ScriptIndustry::GetLastMonthTransportedPercentage`: get the percentage of cargo transported
/// from an industry last economy-month.
pub(crate) fn get_last_month_transported_percentage(
    industry_id: IndustryID,
    cargo_type: CargoType,
) -> i64 {
    last_month(industry_id, cargo_type).map_or(-1, |history| {
        i64::from(to_percent8(u32::from(history.pct_transported())))
    })
}

/// `ScriptIndustry::GetLocation`: gets the location of the industry.
pub(crate) fn get_location(industry_id: IndustryID) -> TileIndex {
    read_industry(industry_id, |i| i.location.tile).unwrap_or(TileIndex::INVALID_TILE)
}

/// `ScriptIndustry::GetAmountOfStationsAround`: get the number of stations around an industry.
#[expect(
    clippy::cast_possible_wrap,
    reason = "ScriptIndustry::GetAmountOfStationsAround returns the list's size_t as SQInteger"
)]
pub(crate) fn get_amount_of_stations_around(industry_id: IndustryID) -> i64 {
    read_industry(industry_id, |ind| ind.stations_near.entries().len() as i64).unwrap_or(-1)
}

/// `ScriptIndustry::GetDistanceManhattanToTile`: get the manhattan distance from the tile to the
/// `ScriptIndustry::GetLocation()` of the industry.
pub(crate) fn get_distance_manhattan_to_tile(
    s: &Services,
    industry_id: IndustryID,
    tile: TileIndex,
) -> i64 {
    if !is_valid_industry(industry_id) {
        return -1;
    }

    distance_manhattan(&script_host::world(s), tile, get_location(industry_id))
}

/// `ScriptIndustry::GetDistanceSquareToTile`: get the square distance from the tile to the
/// `ScriptIndustry::GetLocation()` of the industry.
pub(crate) fn get_distance_square_to_tile(
    s: &Services,
    industry_id: IndustryID,
    tile: TileIndex,
) -> i64 {
    if !is_valid_industry(industry_id) {
        return -1;
    }

    distance_square(&script_host::world(s), tile, get_location(industry_id))
}

/// Whether the specification of the industry's type has a behaviour; false for an invalid
/// industry.
fn has_behaviour(industry_id: IndustryID, behaviour: IndustryBehaviour) -> bool {
    read_industry(industry_id, |i| i.r#type)
        .is_some_and(|kind| industrytype::behaviour(get_industry_spec(kind)).test(behaviour))
}

/// `ScriptIndustry::IsBuiltOnWater`: is this industry built on water.
pub(crate) fn is_built_on_water(industry_id: IndustryID) -> bool {
    has_behaviour(industry_id, IndustryBehaviour::BuiltOnWater)
}

/// `ScriptIndustry::HasHeliport`: does this industry have a heliport?
pub(crate) fn has_heliport(industry_id: IndustryID) -> bool {
    has_behaviour(industry_id, IndustryBehaviour::AIAirShipRoutes)
}

/// The first oil rig station tile of the industry's area, the loop that `GetHeliportLocation`
/// and `GetDockLocation` share; `INVALID_TILE` when it has none.
fn oil_rig_tile(s: &Services, industry_id: IndustryID) -> TileIndex {
    let Some(location) = read_industry(industry_id, |ind| ind.location) else {
        return TileIndex::INVALID_TILE;
    };
    let world = script_host::world(s);
    location
        .tiles(world.dimensions)
        .find(|&tile_cur| {
            world.is_tile_type(tile_cur, TileType::MP_STATION) && world.is_oil_rig(tile_cur)
        })
        .unwrap_or(TileIndex::INVALID_TILE)
}

/// `ScriptIndustry::GetHeliportLocation`: gets the location of the industry's heliport.
pub(crate) fn get_heliport_location(s: &Services, industry_id: IndustryID) -> TileIndex {
    if !is_valid_industry(industry_id) {
        return TileIndex::INVALID_TILE;
    }
    if !has_heliport(industry_id) {
        return TileIndex::INVALID_TILE;
    }

    oil_rig_tile(s, industry_id)
}

/// `ScriptIndustry::HasDock`: does this industry have a dock?
pub(crate) fn has_dock(industry_id: IndustryID) -> bool {
    has_behaviour(industry_id, IndustryBehaviour::AIAirShipRoutes)
}

/// `ScriptIndustry::GetDockLocation`: gets the location of the industry's dock.
pub(crate) fn get_dock_location(s: &Services, industry_id: IndustryID) -> TileIndex {
    if !is_valid_industry(industry_id) {
        return TileIndex::INVALID_TILE;
    }
    if !has_dock(industry_id) {
        return TileIndex::INVALID_TILE;
    }

    oil_rig_tile(s, industry_id)
}

/// `ScriptIndustry::GetIndustryType`: get the `IndustryType` of the industry.
pub(crate) fn get_industry_type(industry_id: IndustryID) -> IndustryType {
    read_industry(industry_id, |i| i.r#type).unwrap_or(IndustryType::IT_INVALID)
}

/// `ScriptIndustry::GetLastProductionYear`: get the last economy-year this industry had any
/// production output.
pub(crate) fn get_last_production_year(industry_id: IndustryID) -> i64 {
    read_industry(industry_id, |i| i64::from(i.last_prod_year.base())).unwrap_or(0)
}

/// `ScriptIndustry::GetCargoLastAcceptedDate`: get the last economy-date this industry accepted
/// any cargo delivery.
#[expect(unsafe_code, reason = "looks the cargo up in the live industry")]
pub(crate) fn get_cargo_last_accepted_date(industry_id: IndustryID, cargo_type: CargoType) -> Date {
    read_industry(industry_id, |i| {
        // SAFETY: The module's contract: a live industry, which nothing changes during the read.
        // The original dereferences the end of an empty list, for which `get_accepted` gives
        // the shared empty slot.
        unsafe {
            let it = if is_valid_cargo_type(cargo_type) {
                industry::get_cargo_accepted(i, cargo_type)?
            } else {
                let accepted = i.accepted.as_slice().iter().enumerate();
                let latest = accepted.max_by_key(|(_, a)| a.last_accepted);
                latest.map_or(0, |(it, _)| it)
            };
            let last_accepted = (*industry::get_accepted(i, it)).last_accepted;
            Some(Date::from_underlying(last_accepted.base()))
        }
    })
    .flatten()
    .unwrap_or(Date::DATE_INVALID)
}

/// `ScriptIndustry::GetControlFlags`: get the current control flags for an industry.
pub(crate) fn get_control_flags(industry_id: IndustryID) -> i64 {
    read_industry(industry_id, |i| i64::from(i.ctlflags.base())).unwrap_or(0)
}

/// `ScriptIndustry::SetControlFlags`: change the control flags for an industry. An invalid
/// industry sets no error.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptIndustry::SetControlFlags's ::IndustryControlFlags(control_flags) takes a uint8_t"
)]
pub(crate) fn set_control_flags(
    industry_id: IndustryID,
    control_flags: i64,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !is_valid_industry(industry_id) {
        return false;
    }

    /* The bit set's constructor masks the flags to the defined ones. */
    plan.write(&CmdIndustrySetFlags {
        ind_id: industry_id,
        ctlflags: IndustryControlFlags::from_base(control_flags as u8 & IndustryControlFlags::MASK),
    });
    true
}

/// The script's company of an exclusivity field, `COMPANY_INVALID` unless it names a company.
fn exclusive_company(s: &Services, company_id: Owner) -> CompanyID {
    if !crate::company_base::is_valid_id(s.command.shared, company_id) {
        return CompanyID::COMPANY_INVALID;
    }

    script_company::to_script_company_id(company_id)
}

/// `ScriptIndustry::GetExclusiveSupplier`: find out which company currently has the exclusive
/// rights to deliver cargo to the industry.
pub(crate) fn get_exclusive_supplier(s: &Services, industry_id: IndustryID) -> CompanyID {
    read_industry(industry_id, |i| i.exclusive_supplier)
        .map_or(CompanyID::COMPANY_INVALID, |id| exclusive_company(s, id))
}

/// `ScriptIndustry::GetExclusiveConsumer`: find out which company currently has the exclusive
/// rights to take cargo from the industry.
pub(crate) fn get_exclusive_consumer(s: &Services, industry_id: IndustryID) -> CompanyID {
    read_industry(industry_id, |i| i.exclusive_consumer)
        .map_or(CompanyID::COMPANY_INVALID, |id| exclusive_company(s, id))
}

/// `SetExclusiveSupplier` and, with `consumer`, `SetExclusiveConsumer`: their checks and command,
/// which differ in that argument alone.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptIndustry::SetExclusiveSupplier's (::Owner)company"
)]
fn set_exclusivity(
    s: &Services,
    industry_id: IndustryID,
    company_id: CompanyID,
    consumer: bool,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_industry(industry_id)) {
        return false;
    }

    let company = script_company::resolve_company_id(s.command.shared, company_id);
    let owner = if company == CompanyID::COMPANY_INVALID {
        Owner::INVALID_OWNER
    } else {
        Owner::from_base(company.to_underlying() as u8)
    };
    plan.write(&CmdIndustrySetExclusivity {
        ind_id: industry_id,
        company_id: owner,
        consumer,
    });
    true
}

/// `ScriptIndustry::SetExclusiveSupplier`: sets or resets the company that has exclusive right to
/// deliver cargo to the industry.
pub(crate) fn set_exclusive_supplier(
    s: &Services,
    industry_id: IndustryID,
    company_id: CompanyID,
    plan: &mut CommandPlan,
) -> bool {
    set_exclusivity(s, industry_id, company_id, false, plan)
}

/// `ScriptIndustry::SetExclusiveConsumer`: sets or resets the company that has exclusive right to
/// take cargo from the industry.
pub(crate) fn set_exclusive_consumer(
    s: &Services,
    industry_id: IndustryID,
    company_id: CompanyID,
    plan: &mut CommandPlan,
) -> bool {
    set_exclusivity(s, industry_id, company_id, true, plan)
}

/// `ScriptIndustry::GetProductionLevel`: gets the current production level of an industry.
pub(crate) fn get_production_level(industry_id: IndustryID) -> i64 {
    read_industry(industry_id, |i| i64::from(i.prod_level)).unwrap_or(0)
}

/// `ScriptIndustry::SetProductionLevel`: sets the current production level of an industry.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptIndustry::SetProductionLevel passes the checked SQInteger as uint8_t"
)]
pub(crate) fn set_production_level(
    industry_id: IndustryID,
    prod_level: i64,
    show_news: bool,
    custom_news: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(is_valid_industry(industry_id)) {
        return Ok(false);
    }
    if !enforce_precondition(
        prod_level >= i64::from(PRODLEVEL_MINIMUM) && prod_level <= i64::from(PRODLEVEL_MAXIMUM),
    ) {
        return Ok(false);
    }

    let custom_news = script_text::encode_optional(custom_news)?;
    plan.write(&CmdIndustrySetProduction {
        ind_id: industry_id,
        prod_level: prod_level as u8,
        show_news,
        custom_news: custom_news.as_bytes(),
    });
    Ok(true)
}

/// `ScriptIndustry::GetIndustryCount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_industry_count() -> i64 {
    get_industry_count()
}

/// `ScriptIndustry::IsValidIndustry`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_is_valid_industry(industry_id: IndustryID) -> u8 {
    u8::from(is_valid_industry(industry_id))
}

/// `ScriptIndustry::GetIndustryID`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_industry_id(
    s: &Services,
    tile: TileIndex,
) -> IndustryID {
    get_industry_id(s, tile)
}

/// `ScriptIndustry::GetConstructionDate`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_construction_date(
    industry_id: IndustryID,
) -> Date {
    get_construction_date(industry_id)
}

/// `ScriptIndustry::SetText`.
///
/// # Safety
/// `text` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_industry_set_text(
    plan: &mut CommandPlan,
    _s: &Services,
    industry_id: IndustryID,
    text: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let result = set_text(industry_id, unsafe { &*text }, plan);
    plan.status(result).base()
}

/// `ScriptIndustry::IsCargoAccepted`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_is_cargo_accepted(
    industry_id: IndustryID,
    cargo_type: CargoType,
) -> CargoAcceptState {
    is_cargo_accepted(industry_id, cargo_type)
}

/// `ScriptIndustry::GetStockpiledCargo`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_stockpiled_cargo(
    industry_id: IndustryID,
    cargo_type: CargoType,
) -> i64 {
    get_stockpiled_cargo(industry_id, cargo_type)
}

/// `ScriptIndustry::GetLastMonthProduction`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_last_month_production(
    industry_id: IndustryID,
    cargo_type: CargoType,
) -> i64 {
    get_last_month_production(industry_id, cargo_type)
}

/// `ScriptIndustry::GetLastMonthTransported`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_last_month_transported(
    industry_id: IndustryID,
    cargo_type: CargoType,
) -> i64 {
    get_last_month_transported(industry_id, cargo_type)
}

/// `ScriptIndustry::GetLastMonthTransportedPercentage`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_last_month_transported_percentage(
    industry_id: IndustryID,
    cargo_type: CargoType,
) -> i64 {
    get_last_month_transported_percentage(industry_id, cargo_type)
}

/// `ScriptIndustry::GetLocation`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_location(industry_id: IndustryID) -> TileIndex {
    get_location(industry_id)
}

/// `ScriptIndustry::GetAmountOfStationsAround`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_amount_of_stations_around(
    industry_id: IndustryID,
) -> i64 {
    get_amount_of_stations_around(industry_id)
}

/// `ScriptIndustry::GetDistanceManhattanToTile`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_distance_manhattan_to_tile(
    s: &Services,
    industry_id: IndustryID,
    tile: TileIndex,
) -> i64 {
    get_distance_manhattan_to_tile(s, industry_id, tile)
}

/// `ScriptIndustry::GetDistanceSquareToTile`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_distance_square_to_tile(
    s: &Services,
    industry_id: IndustryID,
    tile: TileIndex,
) -> i64 {
    get_distance_square_to_tile(s, industry_id, tile)
}

/// `ScriptIndustry::IsBuiltOnWater`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_is_built_on_water(industry_id: IndustryID) -> u8 {
    u8::from(is_built_on_water(industry_id))
}

/// `ScriptIndustry::HasHeliport`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_has_heliport(industry_id: IndustryID) -> u8 {
    u8::from(has_heliport(industry_id))
}

/// `ScriptIndustry::GetHeliportLocation`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_heliport_location(
    s: &Services,
    industry_id: IndustryID,
) -> TileIndex {
    get_heliport_location(s, industry_id)
}

/// `ScriptIndustry::HasDock`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_has_dock(industry_id: IndustryID) -> u8 {
    u8::from(has_dock(industry_id))
}

/// `ScriptIndustry::GetDockLocation`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_dock_location(
    s: &Services,
    industry_id: IndustryID,
) -> TileIndex {
    get_dock_location(s, industry_id)
}

/// `ScriptIndustry::GetIndustryType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_industry_type(
    industry_id: IndustryID,
) -> IndustryType {
    get_industry_type(industry_id)
}

/// `ScriptIndustry::GetLastProductionYear`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_last_production_year(
    industry_id: IndustryID,
) -> i64 {
    get_last_production_year(industry_id)
}

/// `ScriptIndustry::GetCargoLastAcceptedDate`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_cargo_last_accepted_date(
    industry_id: IndustryID,
    cargo_type: CargoType,
) -> Date {
    get_cargo_last_accepted_date(industry_id, cargo_type)
}

/// `ScriptIndustry::GetControlFlags`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_control_flags(industry_id: IndustryID) -> i64 {
    get_control_flags(industry_id)
}

/// `ScriptIndustry::SetControlFlags`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_set_control_flags(
    plan: &mut CommandPlan,
    _s: &Services,
    industry_id: IndustryID,
    control_flags: i64,
) -> u8 {
    u8::from(set_control_flags(industry_id, control_flags, plan))
}

/// `ScriptIndustry::GetExclusiveSupplier`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_exclusive_supplier(
    s: &Services,
    industry_id: IndustryID,
) -> CompanyID {
    get_exclusive_supplier(s, industry_id)
}

/// `ScriptIndustry::SetExclusiveSupplier`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_set_exclusive_supplier(
    plan: &mut CommandPlan,
    s: &Services,
    industry_id: IndustryID,
    company_id: CompanyID,
) -> u8 {
    u8::from(set_exclusive_supplier(s, industry_id, company_id, plan))
}

/// `ScriptIndustry::GetExclusiveConsumer`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_exclusive_consumer(
    s: &Services,
    industry_id: IndustryID,
) -> CompanyID {
    get_exclusive_consumer(s, industry_id)
}

/// `ScriptIndustry::SetExclusiveConsumer`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_set_exclusive_consumer(
    plan: &mut CommandPlan,
    s: &Services,
    industry_id: IndustryID,
    company_id: CompanyID,
) -> u8 {
    u8::from(set_exclusive_consumer(s, industry_id, company_id, plan))
}

/// `ScriptIndustry::GetProductionLevel`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industry_get_production_level(
    industry_id: IndustryID,
) -> i64 {
    get_production_level(industry_id)
}

/// `ScriptIndustry::SetProductionLevel`.
///
/// # Safety
/// `custom_news` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_industry_set_production_level(
    plan: &mut CommandPlan,
    _s: &Services,
    industry_id: IndustryID,
    prod_level: i64,
    show_news: bool,
    custom_news: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let result = set_production_level(
        industry_id,
        prod_level,
        show_news,
        unsafe { &*custom_news },
        plan,
    );
    plan.status(result).base()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::industry::transaction::CmdBuildIndustry;
    use crate::script_object::{packed, planned};

    /// The industry commands' arguments in the order of `industry_cmd.h`.
    #[test]
    fn industry_commands_pack_in_command_order() {
        let ind_id = IndustryID::from_base(0x0201);
        assert_eq!(
            packed(&CmdIndustrySetFlags {
                ind_id,
                ctlflags: IndustryControlFlags::from_base(0x0B),
            }),
            [1, 2, 0x0B]
        );
        assert_eq!(
            packed(&CmdIndustrySetExclusivity {
                ind_id,
                company_id: Owner::from_base(7),
                consumer: true,
            }),
            [1, 2, 7, 1]
        );
        assert_eq!(
            planned(&CmdIndustrySetText {
                ind_id,
                text: b"ab" as &[u8],
            }),
            *b"\x01\x02ab\0"
        );
        assert_eq!(
            planned(&CmdIndustrySetProduction {
                ind_id,
                prod_level: 16,
                show_news: true,
                custom_news: b"c" as &[u8],
            }),
            *b"\x01\x02\x10\x01c\0"
        );
        assert_eq!(
            packed(&CmdBuildIndustry {
                tile: TileIndex::from_base(0x0403_0201),
                it: IndustryType::from_base(5),
                first_layout: 0x0908_0706,
                fund: true,
                seed: 0x0D0C_0B0A,
            }),
            [1, 2, 3, 4, 5, 6, 7, 8, 9, 1, 10, 11, 12, 13]
        );
    }
}
