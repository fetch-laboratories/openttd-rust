/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Class that handles all town related functions (`script/api/script_town.cpp`), except
//! `ScriptTown::GetName`, which returns its native string to the VM.
//!
//! Contract: the script API runs under the game-state mutex, and the towns are read in place in
//! their pool. No reference to a town is live across a call that can reach one. A wrapper that
//! takes a text keeps a native holder for it and hands its input to the body, which encodes it
//! at the original's point.

use crate::base_station_base::{self, Station};
use crate::cargo_type::CargoType;
use crate::cargotype::TownAcceptanceEffect;
use crate::history_type::LAST_MONTH;
use crate::house::HouseZone;
use crate::math::{clamp, round_div_su, to_percent8};
use crate::script_cargo::{TownEffect, is_valid_cargo, is_valid_town_effect};
use crate::script_company::{self, CompanyID};
use crate::script_companymode;
use crate::script_error::{
    enforce_company_mode_valid, enforce_deity_mode, enforce_deity_or_company_mode_valid,
    enforce_precondition, enforce_precondition_custom_error,
};
use crate::script_host::{self, Services};
use crate::script_map::{distance_manhattan, distance_square};
use crate::script_object::{self, CommandPlan, FatalError};
use crate::script_text::{self, TextInput};
use crate::script_types::ScriptErrorType;
use crate::services::ByteSpan;
use crate::signs_cmd::utf8_string_length;
use crate::snow_line::get_snow_line;
use crate::station_base::Airport;
use crate::station_type::StationFacility;
use crate::tile_map::{get_tropic_zone, tile_height_in};
use crate::tile_type::{TileIndex, TropicZone};
use crate::timer_game_tick::{DAY_TICKS, TOWN_GROWTH_TICKS};
use crate::town::commands::{
    CmdDoTownAction, CmdExpandTown, CmdTownCargoGoal, CmdTownGrowthRate, CmdTownRating,
    CmdTownSetText, CommandServices, get_mask_of_town_actions,
};
use crate::town::founding::{CmdFoundTown, CmdRenameTown};
use crate::town::names::generate_town_name;
use crate::town::record::{TOWN_POOL, Town};
use crate::town::{
    MAX_TOWN_GROWTH_TICKS, SuppliedHistory, TOWN_GROWTH_DESERT, TOWN_GROWTH_RATE_NONE,
    TOWN_GROWTH_WINTER, find_supplied, get_percent_transported, max_town_noise,
};
use crate::town_type::{
    MAX_LENGTH_TOWN_NAME_CHARS, RATING_APPALLING, RATING_EXCELLENT, RATING_GOOD, RATING_MAXIMUM,
    RATING_MEDIOCRE, RATING_MINIMUM, RATING_POOR, RATING_VERYGOOD, RATING_VERYPOOR, TownExpandMode,
    TownExpandModes, TownFounding, TownID, TownLayout,
};
use crate::townname_type::TownNameParams;

/// `ScriptTown::TownAction`: actions that one can perform on a town. Its values are those of
/// `town.rs`'s `TownAction`, and a script may pass any integer.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownAction(i32);
crate::enum_type::impl_underlying!(TownAction, i32; to_underlying);

/// `ScriptTown::TownRating`: different ratings one could have in a town.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownRating(i32);
crate::enum_type::impl_underlying!(TownRating, i32; to_underlying);
impl TownRating {
    /// The company got no rating in the town.
    pub const TOWN_RATING_NONE: Self = Self(0);
    /// The company got an appalling rating in the town .
    pub const TOWN_RATING_APPALLING: Self = Self(1);
    /// The company got an very poor rating in the town.
    pub const TOWN_RATING_VERY_POOR: Self = Self(2);
    /// The company got an poor rating in the town.
    pub const TOWN_RATING_POOR: Self = Self(3);
    /// The company got an mediocre rating in the town.
    pub const TOWN_RATING_MEDIOCRE: Self = Self(4);
    /// The company got an good rating in the town.
    pub const TOWN_RATING_GOOD: Self = Self(5);
    /// The company got an very good rating in the town.
    pub const TOWN_RATING_VERY_GOOD: Self = Self(6);
    /// The company got an excellent rating in the town.
    pub const TOWN_RATING_EXCELLENT: Self = Self(7);
    /// The company got an outstanding rating in the town.
    pub const TOWN_RATING_OUTSTANDING: Self = Self(8);
    /// The town rating for invalid towns/companies.
    pub const TOWN_RATING_INVALID: Self = Self(-1);
}

/// `ScriptTown::RoadLayout`: possible layouts for the roads in a town. The values are those of
/// `TownLayout`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RoadLayout(i32);
crate::enum_type::impl_underlying!(RoadLayout, i32);
impl RoadLayout {
    /// Original algorithm (min. 1 distance between roads).
    pub const ROAD_LAYOUT_ORIGINAL: Self = Self::of(TownLayout::TL_ORIGINAL);
    /// Random road layout
    pub const ROAD_LAYOUT_RANDOM: Self = Self::of(TownLayout::TL_RANDOM);
    /// The layout for invalid towns.
    pub const ROAD_LAYOUT_INVALID: Self = Self(-1);

    /// The script's value of a game layout.
    const fn of(layout: TownLayout) -> Self {
        Self(layout.to_underlying() as i32)
    }
}

/// `ScriptTown::TownSize`: possible town construction sizes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownSize(i32);
crate::enum_type::impl_underlying!(TownSize, i32; to_underlying);
impl TownSize {
    /// Small town.
    pub const TOWN_SIZE_SMALL: Self = Self::of(crate::town_type::TownSize::TSZ_SMALL);
    /// Medium town.
    pub const TOWN_SIZE_MEDIUM: Self = Self::of(crate::town_type::TownSize::TSZ_MEDIUM);
    /// Large town.
    pub const TOWN_SIZE_LARGE: Self = Self::of(crate::town_type::TownSize::TSZ_LARGE);

    /// The script's value of a game town size.
    const fn of(size: crate::town_type::TownSize) -> Self {
        Self(size.to_underlying() as i32)
    }
}

/// `ScriptTown::TownGrowth`: special values for `SetGrowthRate`, compared at a script integer's
/// width.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownGrowth(i64);
crate::enum_type::impl_underlying!(TownGrowth, i64);
impl TownGrowth {
    /// Town does not grow at all.
    pub const TOWN_GROWTH_NONE: Self = Self(0xFFFF);
    /// Use default town growth algorithm instead of custom growth rate.
    pub const TOWN_GROWTH_NORMAL: Self = Self(0x10000);
}

/// What `read` reads of the town, or `None` when the index is not valid. `read` calls nothing
/// that can reach a town, so the borrow is the only one.
#[expect(unsafe_code, reason = "a short borrow of the live town")]
fn read_town<T>(town_id: TownID, read: impl FnOnce(&Town) -> T) -> Option<T> {
    // SAFETY: The module's contract: a live town, borrowed only for `read`.
    TOWN_POOL
        .get_if_valid(town_id)
        .map(|t| unsafe { read(&*t) })
}

/// `ScriptTown::GetTownCount`: gets the number of towns.
#[expect(
    clippy::cast_possible_wrap,
    reason = "ScriptTown::GetTownCount returns the pool's size_t as SQInteger"
)]
pub(crate) fn get_town_count() -> i64 {
    TOWN_POOL.num_items() as i64
}

/// `ScriptTown::IsValidTown`: checks whether the given town index is valid.
pub(crate) fn is_valid_town(town_id: TownID) -> bool {
    TOWN_POOL.get_if_valid(town_id).is_some()
}

/// `name->GetDecodedText()` and its length check, shared by `SetName` and `FoundTown`: the
/// decoded text, empty when no name is given, or `None` when the check refused it.
fn decoded_name(s: &Services, name: &TextInput) -> Result<Option<Vec<u8>>, FatalError> {
    if name.is_null() {
        return Ok(Some(Vec::new()));
    }
    let text = script_text::encode(name)?.get_decoded_string();
    if !enforce_precondition_custom_error(
        utf8_string_length(s.command.shared, ByteSpan::of(&text))
            < MAX_LENGTH_TOWN_NAME_CHARS as usize,
        ScriptErrorType::ERR_PRECONDITION_STRING_TOO_LONG,
    ) {
        return Ok(None);
    }
    Ok(Some(text))
}

/// `ScriptTown::SetName`: rename a town.
pub(crate) fn set_name(
    s: &Services,
    town_id: TownID,
    name: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(is_valid_town(town_id)) {
        return Ok(false);
    }
    let Some(text) = decoded_name(s, name)? else {
        return Ok(false);
    };

    plan.write(&CmdRenameTown {
        town_id,
        text: text.as_slice(),
    });
    Ok(true)
}

/// `ScriptTown::SetText`: set the custom text of a town, shown in the GUI.
pub(crate) fn set_text(
    town_id: TownID,
    text: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(is_valid_town(town_id)) {
        return Ok(false);
    }

    let text = script_text::encode_optional(text)?;
    plan.write(&CmdTownSetText {
        town_id,
        text: text.as_bytes(),
    });
    Ok(true)
}

/// `ScriptTown::GetPopulation`: gets the number of inhabitants in the town.
pub(crate) fn get_population(town_id: TownID) -> i64 {
    read_town(town_id, |t| i64::from(t.cache.population)).unwrap_or(-1)
}

/// `ScriptTown::GetHouseCount`: gets the number of houses in the town.
pub(crate) fn get_house_count(town_id: TownID) -> i64 {
    read_town(town_id, |t| i64::from(t.cache.num_houses)).unwrap_or(-1)
}

/// `ScriptTown::GetLocation`: gets the location of the town.
pub(crate) fn get_location(town_id: TownID) -> TileIndex {
    read_town(town_id, |t| t.xy).unwrap_or(TileIndex::INVALID_TILE)
}

/// The last month's supply of a cargo, all zero when the town supplies none of it, as
/// `GetLastMonthProduction` and `GetLastMonthSupplied` find it; `None` for an invalid town or
/// cargo.
#[expect(unsafe_code, reason = "looks the cargo up in the live town")]
fn last_month(town_id: TownID, cargo_type: CargoType) -> Option<SuppliedHistory> {
    if !is_valid_town(town_id) {
        return None;
    }
    if !is_valid_cargo(cargo_type) {
        return None;
    }

    read_town(town_id, |t| {
        // SAFETY: The module's contract: a live town, which nothing changes during the read.
        let it = unsafe { find_supplied(t, cargo_type) };
        t.supplied
            .as_slice()
            .get(it)
            .map_or_else(SuppliedHistory::default, |it| {
                it.history[usize::from(LAST_MONTH)]
            })
    })
}

/// `ScriptTown::GetLastMonthProduction`: get the total last economy-month's production of the
/// given cargo at a town.
pub(crate) fn get_last_month_production(town_id: TownID, cargo_type: CargoType) -> i64 {
    last_month(town_id, cargo_type).map_or(-1, |history| i64::from(history.production))
}

/// `ScriptTown::GetLastMonthSupplied`: get the total amount of cargo supplied from a town last
/// economy-month.
pub(crate) fn get_last_month_supplied(town_id: TownID, cargo_type: CargoType) -> i64 {
    last_month(town_id, cargo_type).map_or(-1, |history| i64::from(history.transported))
}

/// `ScriptTown::GetLastMonthTransportedPercentage`: get the percentage of transported
/// production of the given cargo at a town last economy-month.
#[expect(unsafe_code, reason = "reads the live town")]
pub(crate) fn get_last_month_transported_percentage(town_id: TownID, cargo_type: CargoType) -> i64 {
    let Some(t) = TOWN_POOL.get_if_valid(town_id) else {
        return -1;
    };
    if !is_valid_cargo(cargo_type) {
        return -1;
    }

    // SAFETY: The module's contract: a live town.
    let transported = unsafe { get_percent_transported(t, cargo_type) };
    i64::from(to_percent8(u32::from(transported)))
}

/// The game's town effect of a valid script one, as `(::TownAcceptanceEffect)towneffect_id`
/// converts it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptTown's (::TownAcceptanceEffect)towneffect_id"
)]
const fn acceptance_effect(towneffect_id: TownEffect) -> TownAcceptanceEffect {
    TownAcceptanceEffect::from_underlying(towneffect_id.to_underlying() as u8)
}

/// `ScriptTown::GetLastMonthReceived`: get the total amount of cargo effects received by a town
/// last economy-month.
pub(crate) fn get_last_month_received(town_id: TownID, towneffect_id: TownEffect) -> i64 {
    if !is_valid_town(town_id) {
        return -1;
    }
    if !is_valid_town_effect(towneffect_id) {
        return -1;
    }

    let effect = usize::from(acceptance_effect(towneffect_id).to_underlying());
    read_town(town_id, |t| i64::from(t.received[effect].old_act)).unwrap_or(-1)
}

/// `ScriptTown::SetCargoGoal`: set the goal of a cargo for this town.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptTown::SetCargoGoal passes the clamped SQInteger as uint32_t"
)]
pub(crate) fn set_cargo_goal(
    town_id: TownID,
    towneffect_id: TownEffect,
    goal: i64,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_town(town_id)) {
        return false;
    }
    if !enforce_precondition(is_valid_town_effect(towneffect_id)) {
        return false;
    }

    let goal = clamp(goal, 0, i64::from(u32::MAX));

    plan.write(&CmdTownCargoGoal {
        town_id,
        tae: acceptance_effect(towneffect_id),
        goal: goal as u32,
    });
    true
}

/// `ScriptTown::GetCargoGoal`: get the amount of cargo that needs to be delivered (per
/// `TownEffect`) for a town to grow.
pub(crate) fn get_cargo_goal(s: &Services, town_id: TownID, towneffect_id: TownEffect) -> i64 {
    if !is_valid_town(town_id) {
        return -1;
    }
    if !is_valid_town_effect(towneffect_id) {
        return -1;
    }

    let effect = usize::from(acceptance_effect(towneffect_id).to_underlying());
    let Some((goal, xy, population)) =
        read_town(town_id, |t| (t.goal[effect], t.xy, t.cache.population))
    else {
        return -1;
    };
    let world = script_host::world(s);

    match goal {
        TOWN_GROWTH_WINTER => i64::from(
            tile_height_in(&world, xy) >= u32::from(get_snow_line(s.command.shared))
                && population > 90,
        ),
        TOWN_GROWTH_DESERT => i64::from(
            world.asserted(move |m| get_tropic_zone(m, xy)) == TropicZone::TROPICZONE_DESERT
                && population > 60,
        ),
        goal => i64::from(goal),
    }
}

/// `ScriptTown::SetGrowthRate`: set the amount of days between town growth.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptTown::SetGrowthRate stores the SQInteger in a uint16_t"
)]
pub(crate) fn set_growth_rate(
    town_id: TownID,
    days_between_town_growth: i64,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_town(town_id)) {
        return false;
    }
    let growth_rate = match TownGrowth::from_underlying(days_between_town_growth) {
        TownGrowth::TOWN_GROWTH_NORMAL => 0,
        TownGrowth::TOWN_GROWTH_NONE => TOWN_GROWTH_RATE_NONE,
        _ => {
            let ticks = days_between_town_growth.wrapping_mul(i64::from(DAY_TICKS));
            if !enforce_precondition(
                ticks / i64::from(TOWN_GROWTH_TICKS) <= i64::from(MAX_TOWN_GROWTH_TICKS),
            ) {
                return false;
            }
            /* Don't use growth_rate 0 as it means GROWTH_NORMAL */
            (ticks.max(2) - 1) as u16
        }
    };

    plan.write(&CmdTownGrowthRate {
        town_id,
        growth_rate,
    });
    true
}

/// `ScriptTown::GetGrowthRate`: get the amount of days between town growth.
pub(crate) fn get_growth_rate(town_id: TownID) -> i64 {
    let Some(growth_rate) = read_town(town_id, |t| t.growth_rate) else {
        return -1;
    };

    if growth_rate == TOWN_GROWTH_RATE_NONE {
        return TownGrowth::TOWN_GROWTH_NONE.to_underlying();
    }

    i64::from(round_div_su(
        i32::from(growth_rate) + 1,
        DAY_TICKS.cast_unsigned(),
    ))
}

/// `ScriptTown::GetDistanceManhattanToTile`: get the manhattan distance from the tile to the
/// `ScriptTown::GetLocation()` of the town.
pub(crate) fn get_distance_manhattan_to_tile(
    s: &Services,
    town_id: TownID,
    tile: TileIndex,
) -> i64 {
    distance_manhattan(&script_host::world(s), tile, get_location(town_id))
}

/// `ScriptTown::GetDistanceSquareToTile`: get the square distance from the tile to the
/// `ScriptTown::GetLocation()` of the town.
pub(crate) fn get_distance_square_to_tile(s: &Services, town_id: TownID, tile: TileIndex) -> i64 {
    distance_square(&script_host::world(s), tile, get_location(town_id))
}

/// `ScriptTown::IsWithinTownInfluence`: find out if this tile is within the rating influence of
/// a town.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptTown::IsWithinTownInfluence's (uint32_t)GetDistanceSquareToTile"
)]
pub(crate) fn is_within_town_influence(s: &Services, town_id: TownID, tile: TileIndex) -> bool {
    let edge = usize::from(HouseZone::TownEdge.to_underlying());
    let Some(radius) = read_town(town_id, |t| t.cache.squared_town_zone_radius[edge]) else {
        return false;
    };

    get_distance_square_to_tile(s, town_id, tile) as u32 <= radius
}

/// `ScriptTown::HasStatue`: find out if this town has a statue for the current company.
pub(crate) fn has_statue(s: &Services, town_id: TownID) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }

    read_town(town_id, |t| t.statues.test(script_host::get_company())).unwrap_or(false)
}

/// `ScriptTown::IsCity`: find out if the town is a city.
pub(crate) fn is_city(town_id: TownID) -> bool {
    read_town(town_id, |t| t.larger_town).unwrap_or(false)
}

/// `ScriptTown::GetRoadReworkDuration`: find out how long the town is undergoing road
/// reconstructions.
pub(crate) fn get_road_rework_duration(town_id: TownID) -> i64 {
    read_town(town_id, |t| i64::from(t.road_build_months)).unwrap_or(-1)
}

/// `ScriptTown::GetFundBuildingsDuration`: find out how long new buildings are still being
/// funded in a town.
pub(crate) fn get_fund_buildings_duration(town_id: TownID) -> i64 {
    read_town(town_id, |t| i64::from(t.fund_buildings_months)).unwrap_or(-1)
}

/// `ScriptTown::GetExclusiveRightsCompany`: find out which company currently has the exclusive
/// rights of this town.
pub(crate) fn get_exclusive_rights_company(s: &Services, town_id: TownID) -> CompanyID {
    if !enforce_company_mode_valid(s.command.shared) {
        return CompanyID::COMPANY_INVALID;
    }

    read_town(town_id, |t| {
        script_company::to_script_company_id(t.exclusivity)
    })
    .unwrap_or(CompanyID::COMPANY_INVALID)
}

/// `ScriptTown::GetExclusiveRightsDuration`: find out how long the town is under influence of
/// the exclusive rights.
pub(crate) fn get_exclusive_rights_duration(town_id: TownID) -> i64 {
    read_town(town_id, |t| i64::from(t.exclusive_counter)).unwrap_or(-1)
}

/// The game's town action, as `::TownAction(town_action)` converts it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptTown's ::TownAction(town_action)"
)]
const fn game_town_action(town_action: TownAction) -> crate::town::TownAction {
    crate::town::TownAction::from_underlying(town_action.to_underlying() as u8)
}

/// `ScriptTown::IsActionAvailable`: find out if an action can currently be performed on the
/// town.
#[expect(unsafe_code, reason = "reads the live town through the command tables")]
pub(crate) fn is_action_available(
    s: &Services,
    commands: &CommandServices,
    town_id: TownID,
    town_action: TownAction,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    let Some(t) = TOWN_POOL.get_if_valid(town_id) else {
        return false;
    };

    // SAFETY: The module's contract: a live town, and the process-lifetime command tables.
    unsafe { get_mask_of_town_actions(commands, script_host::get_company(), t) }
        .test(game_town_action(town_action))
}

/// `ScriptTown::PerformTownAction`: perform a town action on this town.
pub(crate) fn perform_town_action(
    s: &Services,
    commands: &CommandServices,
    town_id: TownID,
    town_action: TownAction,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_valid_town(town_id)) {
        return false;
    }
    if !enforce_precondition(is_action_available(s, commands, town_id, town_action)) {
        return false;
    }

    plan.write(&CmdDoTownAction {
        town_id,
        action: game_town_action(town_action),
    });
    true
}

/// `ScriptTown::ExpandTown`: expand the town.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptTown::ExpandTown passes the clamped SQInteger as uint32_t"
)]
pub(crate) fn expand_town(town_id: TownID, houses: i64, plan: &mut CommandPlan) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_town(town_id)) {
        return false;
    }
    if !enforce_precondition(houses > 0) {
        return false;
    }

    let houses = houses.min(i64::from(u32::MAX));

    plan.write(&CmdExpandTown {
        town_id,
        grow_amount: houses as u32,
        modes: TownExpandModes::from_element(TownExpandMode::Buildings)
            .with(TownExpandModes::from_element(TownExpandMode::Roads)),
    });
    true
}

/// The parameters of `ScriptTown::FoundTown`, in its order.
pub(crate) struct FoundTown<'a> {
    /// The location of the new town.
    pub(crate) tile: TileIndex,
    /// The town size of the new town.
    pub(crate) size: TownSize,
    /// True if the new town should be a city.
    pub(crate) city: bool,
    /// The town layout of the new town.
    pub(crate) layout: RoadLayout,
    /// The name of the new town. Null to generate one.
    pub(crate) name: &'a TextInput,
}

/// `GenerateTownName(ScriptObject::GetRandomizer(), &townnameparts)`: the parts of a valid and
/// unique name drawn from the script's own randomizer, or `None` when none was found.
#[expect(
    unsafe_code,
    reason = "draws from the script's process-wide randomizer over the town pool"
)]
fn generate_name_parts(s: &Services) -> Option<u32> {
    let shared = s.command.shared;
    let mut townnameparts = 0;
    // SAFETY: The module's contract serializes the `NewGRF` town-name list, the town pool and
    // the script's randomizer, from which nothing else draws; the parameters and the result
    // live for the call, and no name set is given.
    unsafe {
        let par = TownNameParams::new(shared.settings().town_name());
        generate_town_name(
            shared,
            script_object::get_randomizer(script_host::get_root_company()),
            &raw mut townnameparts,
            &raw const par,
            std::ptr::null_mut(),
        )
    }
    .then_some(townnameparts)
}

/// `ScriptTown::FoundTown`: found a new town.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptTown::FoundTown's (::TownSize)size and (::TownLayout)layout"
)]
pub(crate) fn found_town(
    s: &Services,
    args: &FoundTown<'_>,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    let &FoundTown {
        tile,
        size,
        city,
        mut layout,
        name,
    } = args;
    let settings = s.command.shared.settings();

    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return Ok(false);
    }
    if !enforce_precondition(
        script_companymode::is_deity() || settings.found_town() != TownFounding::TF_FORBIDDEN,
    ) {
        return Ok(false);
    }
    if !enforce_precondition(script_host::world(s).is_valid_tile(tile)) {
        return Ok(false);
    }
    if !enforce_precondition(
        size == TownSize::TOWN_SIZE_SMALL
            || size == TownSize::TOWN_SIZE_MEDIUM
            || size == TownSize::TOWN_SIZE_LARGE,
    ) {
        return Ok(false);
    }
    if !enforce_precondition(script_companymode::is_deity() || size != TownSize::TOWN_SIZE_LARGE) {
        return Ok(false);
    }
    if script_companymode::is_deity() || settings.found_town() == TownFounding::TF_CUSTOM_LAYOUT {
        if !enforce_precondition(
            layout >= RoadLayout::ROAD_LAYOUT_ORIGINAL && layout <= RoadLayout::ROAD_LAYOUT_RANDOM,
        ) {
            return Ok(false);
        }
    } else {
        /* The layout parameter is ignored for AIs when custom layouts is disabled. */
        layout = RoadLayout::of(settings.town_layout());
    }

    let Some(text) = decoded_name(s, name)? else {
        return Ok(false);
    };
    let Some(townnameparts) = generate_name_parts(s) else {
        script_host::set_last_error(ScriptErrorType::ERR_NAME_IS_NOT_UNIQUE);
        return Ok(false);
    };

    plan.write(&CmdFoundTown {
        tile,
        size: crate::town_type::TownSize::from_underlying(size.to_underlying() as u8),
        city,
        layout: TownLayout::from_underlying(layout.to_underlying() as u8),
        random_location: false,
        townnameparts,
        text: text.as_slice(),
    });
    Ok(true)
}

/// `ScriptTown::GetRating`: get the rating of a company within a town.
pub(crate) fn get_rating(s: &Services, town_id: TownID, company_id: CompanyID) -> TownRating {
    if !is_valid_town(town_id) {
        return TownRating::TOWN_RATING_INVALID;
    }
    let company = script_company::resolve_company_id(s.command.shared, company_id);
    if company == CompanyID::COMPANY_INVALID {
        return TownRating::TOWN_RATING_INVALID;
    }

    let c = script_company::from_script_company_id(company);
    let Some((have_rating, rating)) = read_town(town_id, |t| {
        (
            t.have_ratings.test(c),
            i32::from(t.ratings[usize::from(c.base())]),
        )
    }) else {
        return TownRating::TOWN_RATING_INVALID;
    };
    if !have_rating {
        TownRating::TOWN_RATING_NONE
    } else if rating <= RATING_APPALLING {
        TownRating::TOWN_RATING_APPALLING
    } else if rating <= RATING_VERYPOOR {
        TownRating::TOWN_RATING_VERY_POOR
    } else if rating <= RATING_POOR {
        TownRating::TOWN_RATING_POOR
    } else if rating <= RATING_MEDIOCRE {
        TownRating::TOWN_RATING_MEDIOCRE
    } else if rating <= RATING_GOOD {
        TownRating::TOWN_RATING_GOOD
    } else if rating <= RATING_VERYGOOD {
        TownRating::TOWN_RATING_VERY_GOOD
    } else if rating <= RATING_EXCELLENT {
        TownRating::TOWN_RATING_EXCELLENT
    } else {
        TownRating::TOWN_RATING_OUTSTANDING
    }
}

/// `ScriptTown::GetDetailedRating`: get the accurate rating of a company within a town.
pub(crate) fn get_detailed_rating(s: &Services, town_id: TownID, company_id: CompanyID) -> i64 {
    let invalid = i64::from(TownRating::TOWN_RATING_INVALID.to_underlying());
    if !is_valid_town(town_id) {
        return invalid;
    }
    let company = script_company::resolve_company_id(s.command.shared, company_id);
    if company == CompanyID::COMPANY_INVALID {
        return invalid;
    }

    let c = usize::from(script_company::from_script_company_id(company).base());
    read_town(town_id, |t| i64::from(t.ratings[c])).unwrap_or(invalid)
}

/// `ScriptTown::ChangeRating`: change the rating of a company within a town. False without an
/// error when nothing changes.
#[expect(
    clippy::cast_possible_truncation,
    reason = "ScriptTown::ChangeRating narrows the sum to Clamp's int and the rating to an int16_t"
)]
pub(crate) fn change_rating(
    s: &Services,
    town_id: TownID,
    company: CompanyID,
    delta: i64,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_town(town_id)) {
        return false;
    }
    let company = script_company::resolve_company_id(s.command.shared, company);
    if !enforce_precondition(company != CompanyID::COMPANY_INVALID) {
        return false;
    }

    let c = script_company::from_script_company_id(company);
    let Some(rating) = read_town(town_id, |t| t.ratings[usize::from(c.base())]) else {
        return false;
    };
    /* `Clamp` of an SQInteger and two ints is its `int` overload, which narrows the sum. */
    let new_rating = clamp(
        i64::from(rating).wrapping_add(delta) as i32,
        RATING_MINIMUM,
        RATING_MAXIMUM,
    ) as i16;
    if new_rating == rating {
        return false;
    }

    plan.write(&CmdTownRating {
        town_id,
        company_id: c,
        rating: new_rating,
    });
    true
}

/// `ScriptTown::GetAllowedNoise`: get the maximum level of noise that still can be added by
/// airports before the town start to refuse building a new airport.
#[expect(unsafe_code, reason = "reads the live town's noise")]
pub(crate) fn get_allowed_noise(s: &Services, town_id: TownID) -> i64 {
    let shared = s.command.shared;
    let Some(t) = TOWN_POOL.get_if_valid(town_id) else {
        return -1;
    };

    if shared.settings().station_noise_level() {
        // SAFETY: The module's contract: a live town; field-sized loads.
        let (maximum, reached) = unsafe { (max_town_noise(shared, t), (*t).noise_reached) };
        return i64::from(maximum) - i64::from(reached);
    }

    let mut num = 0;
    for st in Station::iterate(shared) {
        if std::ptr::eq(base_station_base::town(st), t)
            && base_station_base::facilities(st).test(StationFacility::Airport)
            && Airport::r#type(st) != crate::airport::AirportTypes::AT_OILRIG.to_underlying()
        {
            num += 1;
        }
    }
    (2 - num).max(0)
}

/// `ScriptTown::GetRoadLayout`: get the road layout for a town.
pub(crate) fn get_road_layout(town_id: TownID) -> RoadLayout {
    read_town(town_id, |t| RoadLayout::of(t.layout)).unwrap_or(RoadLayout::ROAD_LAYOUT_INVALID)
}

/// `ScriptTown::GetTownCount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_town_count() -> i64 {
    get_town_count()
}

/// `ScriptTown::IsValidTown`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_is_valid_town(town_id: TownID) -> u8 {
    u8::from(is_valid_town(town_id))
}

/// `ScriptTown::SetName`.
///
/// # Safety
/// `name` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_town_set_name(
    plan: &mut CommandPlan,
    s: &Services,
    town_id: TownID,
    name: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let result = set_name(s, town_id, unsafe { &*name }, plan);
    plan.status(result).base()
}

/// `ScriptTown::SetText`.
///
/// # Safety
/// `text` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_town_set_text(
    plan: &mut CommandPlan,
    _s: &Services,
    town_id: TownID,
    text: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let result = set_text(town_id, unsafe { &*text }, plan);
    plan.status(result).base()
}

/// `ScriptTown::GetPopulation`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_population(town_id: TownID) -> i64 {
    get_population(town_id)
}

/// `ScriptTown::GetHouseCount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_house_count(town_id: TownID) -> i64 {
    get_house_count(town_id)
}

/// `ScriptTown::GetLocation`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_location(town_id: TownID) -> TileIndex {
    get_location(town_id)
}

/// `ScriptTown::GetLastMonthProduction`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_last_month_production(
    town_id: TownID,
    cargo_type: CargoType,
) -> i64 {
    get_last_month_production(town_id, cargo_type)
}

/// `ScriptTown::GetLastMonthSupplied`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_last_month_supplied(
    town_id: TownID,
    cargo_type: CargoType,
) -> i64 {
    get_last_month_supplied(town_id, cargo_type)
}

/// `ScriptTown::GetLastMonthTransportedPercentage`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_last_month_transported_percentage(
    town_id: TownID,
    cargo_type: CargoType,
) -> i64 {
    get_last_month_transported_percentage(town_id, cargo_type)
}

/// `ScriptTown::GetLastMonthReceived`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_last_month_received(
    town_id: TownID,
    towneffect_id: TownEffect,
) -> i64 {
    get_last_month_received(town_id, towneffect_id)
}

/// `ScriptTown::SetCargoGoal`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_set_cargo_goal(
    plan: &mut CommandPlan,
    _s: &Services,
    town_id: TownID,
    towneffect_id: TownEffect,
    goal: i64,
) -> u8 {
    u8::from(set_cargo_goal(town_id, towneffect_id, goal, plan))
}

/// `ScriptTown::GetCargoGoal`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_cargo_goal(
    s: &Services,
    town_id: TownID,
    towneffect_id: TownEffect,
) -> i64 {
    get_cargo_goal(s, town_id, towneffect_id)
}

/// `ScriptTown::SetGrowthRate`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_set_growth_rate(
    plan: &mut CommandPlan,
    _s: &Services,
    town_id: TownID,
    days_between_town_growth: i64,
) -> u8 {
    u8::from(set_growth_rate(town_id, days_between_town_growth, plan))
}

/// `ScriptTown::GetGrowthRate`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_growth_rate(town_id: TownID) -> i64 {
    get_growth_rate(town_id)
}

/// `ScriptTown::GetDistanceManhattanToTile`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_distance_manhattan_to_tile(
    s: &Services,
    town_id: TownID,
    tile: TileIndex,
) -> i64 {
    get_distance_manhattan_to_tile(s, town_id, tile)
}

/// `ScriptTown::GetDistanceSquareToTile`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_distance_square_to_tile(
    s: &Services,
    town_id: TownID,
    tile: TileIndex,
) -> i64 {
    get_distance_square_to_tile(s, town_id, tile)
}

/// `ScriptTown::IsWithinTownInfluence`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_is_within_town_influence(
    s: &Services,
    town_id: TownID,
    tile: TileIndex,
) -> u8 {
    u8::from(is_within_town_influence(s, town_id, tile))
}

/// `ScriptTown::HasStatue`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_has_statue(s: &Services, town_id: TownID) -> u8 {
    u8::from(has_statue(s, town_id))
}

/// `ScriptTown::IsCity`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_is_city(town_id: TownID) -> u8 {
    u8::from(is_city(town_id))
}

/// `ScriptTown::GetRoadReworkDuration`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_road_rework_duration(town_id: TownID) -> i64 {
    get_road_rework_duration(town_id)
}

/// `ScriptTown::GetFundBuildingsDuration`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_fund_buildings_duration(town_id: TownID) -> i64 {
    get_fund_buildings_duration(town_id)
}

/// `ScriptTown::GetExclusiveRightsCompany`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_exclusive_rights_company(
    s: &Services,
    town_id: TownID,
) -> CompanyID {
    get_exclusive_rights_company(s, town_id)
}

/// `ScriptTown::GetExclusiveRightsDuration`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_exclusive_rights_duration(town_id: TownID) -> i64 {
    get_exclusive_rights_duration(town_id)
}

/// `ScriptTown::IsActionAvailable`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_is_action_available(
    s: &Services,
    commands: &CommandServices,
    town_id: TownID,
    town_action: TownAction,
) -> u8 {
    u8::from(is_action_available(s, commands, town_id, town_action))
}

/// `ScriptTown::PerformTownAction`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_perform_town_action(
    plan: &mut CommandPlan,
    s: &Services,
    commands: &CommandServices,
    town_id: TownID,
    town_action: TownAction,
) -> u8 {
    u8::from(perform_town_action(s, commands, town_id, town_action, plan))
}

/// `ScriptTown::ExpandTown`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_expand_town(
    plan: &mut CommandPlan,
    _s: &Services,
    town_id: TownID,
    houses: i64,
) -> u8 {
    u8::from(expand_town(town_id, houses, plan))
}

/// `ScriptTown::FoundTown`.
///
/// # Safety
/// `name` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_town_found_town(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    size: TownSize,
    city: bool,
    layout: RoadLayout,
    name: *const TextInput,
) -> u8 {
    let args = FoundTown {
        tile,
        size,
        city,
        layout,
        // SAFETY: This function's contract.
        name: unsafe { &*name },
    };
    let result = found_town(s, &args, plan);
    plan.status(result).base()
}

/// `ScriptTown::GetRating`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_rating(
    s: &Services,
    town_id: TownID,
    company_id: CompanyID,
) -> TownRating {
    get_rating(s, town_id, company_id)
}

/// `ScriptTown::GetDetailedRating`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_detailed_rating(
    s: &Services,
    town_id: TownID,
    company_id: CompanyID,
) -> i64 {
    get_detailed_rating(s, town_id, company_id)
}

/// `ScriptTown::ChangeRating`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_change_rating(
    plan: &mut CommandPlan,
    s: &Services,
    town_id: TownID,
    company: CompanyID,
    delta: i64,
) -> u8 {
    u8::from(change_rating(s, town_id, company, delta, plan))
}

/// `ScriptTown::GetAllowedNoise`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_allowed_noise(s: &Services, town_id: TownID) -> i64 {
    get_allowed_noise(s, town_id)
}

/// `ScriptTown::GetRoadLayout`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_town_get_road_layout(town_id: TownID) -> RoadLayout {
    get_road_layout(town_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::airport::AirportTypes;
    use crate::base_station_base::{BaseStation, set_facilities, set_town};
    use crate::script_object::{packed, planned};
    use crate::settings_type::SettingAddresses;
    use crate::station_type::{StationFacilities, StationID};
    use crate::test_kit::{TestStations, leak};
    use crate::town::record::fixture::TestTowns;

    /// `GetAllowedNoise` with the noise setting off allows two airports less those of this
    /// town, but never fewer than none: another town's airport, this town's oil rig and its
    /// station without an airport do not count.
    #[test]
    fn allowed_noise_counts_the_airports_of_this_town_alone() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let towns = TestTowns::new();
        let here = towns.add_at(3, |_| {});
        let other = towns.add_at(5, |_| {});
        let airport = AirportTypes::AT_SMALL.to_underlying();
        let mut stations = TestStations::new();
        let mut add = |id, town: *const Town, facility, kind| {
            stations.add(StationID::from_base(id), |st: *mut BaseStation| {
                set_town(st, town);
                set_facilities(st, StationFacilities::from_element(facility));
                Airport::set_type(st, kind);
            });
        };
        add(0, other, StationFacility::Airport, airport);
        add(
            1,
            here,
            StationFacility::Airport,
            AirportTypes::AT_OILRIG.to_underlying(),
        );
        add(2, here, StationFacility::Train, airport);
        let slot = {
            let settings = leak(SettingAddresses {
                station_noise_level: leak(false),
                ..SettingAddresses::NULL
            });
            move |station_pool| {
                leak(crate::services::Services {
                    settings,
                    station_pool,
                    ..crate::test_tables::SHARED
                })
            }
        };
        let id = TownID::from_base(3);
        for (added, allowed) in [(None, 2), (Some(3), 1), (Some(4), 0), (Some(5), 0)] {
            if let Some(station) = added {
                stations.add(StationID::from_base(station), |st| {
                    set_town(st, here);
                    set_facilities(
                        st,
                        StationFacilities::from_element(StationFacility::Airport),
                    );
                    Airport::set_type(st, airport);
                });
            }
            let command = leak(crate::services::CommandServices {
                shared: slot(stations.slot()),
                ..crate::test_tables::COMMANDS
            });
            assert_eq!(get_allowed_noise(&Services { command }, id), allowed);
        }
        let command = leak(crate::test_tables::COMMANDS);
        assert_eq!(
            get_allowed_noise(&Services { command }, TownID::from_base(4)),
            -1
        );
    }

    /// The town commands' arguments in the order of `town_cmd.h`.
    #[test]
    fn town_commands_pack_in_command_order() {
        let town_id = TownID::from_base(0x0201);
        assert_eq!(
            planned(&CmdRenameTown {
                town_id,
                text: b"ab" as &[u8],
            }),
            *b"\x01\x02ab\0"
        );
        assert_eq!(
            planned(&CmdTownSetText {
                town_id,
                text: b"" as &[u8],
            }),
            [1, 2, 0]
        );
        assert_eq!(
            packed(&CmdTownCargoGoal {
                town_id,
                tae: TownAcceptanceEffect::TAE_FOOD,
                goal: 0x0605_0403,
            }),
            [1, 2, 5, 3, 4, 5, 6]
        );
        assert_eq!(
            packed(&CmdTownGrowthRate {
                town_id,
                growth_rate: 0x0403,
            }),
            [1, 2, 3, 4]
        );
        assert_eq!(
            packed(&CmdTownRating {
                town_id,
                company_id: crate::company_type::CompanyID::from_base(7),
                rating: -2,
            }),
            [1, 2, 7, 0xFE, 0xFF]
        );
        assert_eq!(
            packed(&CmdDoTownAction {
                town_id,
                action: crate::town::TownAction::Bribe,
            }),
            [1, 2, 7]
        );
        assert_eq!(
            packed(&CmdExpandTown {
                town_id,
                grow_amount: 0x0605_0403,
                modes: TownExpandModes::from_element(TownExpandMode::Roads),
            }),
            [1, 2, 3, 4, 5, 6, 2]
        );
        assert_eq!(
            planned(&CmdFoundTown {
                tile: TileIndex::from_base(0x0403_0201),
                size: crate::town_type::TownSize::TSZ_LARGE,
                city: true,
                layout: TownLayout::TL_3X3_GRID,
                random_location: false,
                townnameparts: 0x0807_0605,
                text: b"c" as &[u8],
            }),
            *b"\x01\x02\x03\x04\x02\x01\x03\0\x05\x06\x07\x08c\0"
        );
    }
}
