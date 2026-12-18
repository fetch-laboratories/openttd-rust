/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query a company's infrastructure (`script_infrastructure.cpp`): piece counts
//! and monthly maintenance costs.
//!
//! The counts stay in the native `Company::infrastructure`, resolved once per entry and read
//! with field-sized loads. Every entry holds the game-state mutex, and nothing between the
//! resolution and the last read writes the counts or frees the company.

use crate::company_base::CompanyInfrastructure;
use crate::rail_type::RailType as GameRailType;
use crate::raw_field::read_field;
use crate::road_type::RoadType as GameRoadType;
use crate::script_company::{self, CompanyID};
use crate::script_host::Services;
use crate::script_rail::{self, RailType};
use crate::script_road::{self, RoadType};

/// `ScriptInfrastructure::Infrastructure`: infrastructure categories.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Infrastructure(u32);
impl Infrastructure {
    /// Rail infrastructure.
    pub const INFRASTRUCTURE_RAIL: Self = Self(0);
    /// Signal infrastructure.
    pub const INFRASTRUCTURE_SIGNALS: Self = Self(1);
    /// Road infrastructure.
    pub const INFRASTRUCTURE_ROAD: Self = Self(2);
    /// Canal infrastructure.
    pub const INFRASTRUCTURE_CANAL: Self = Self(3);
    /// Station infrastructure.
    pub const INFRASTRUCTURE_STATION: Self = Self(4);
    /// Airport infrastructure.
    pub const INFRASTRUCTURE_AIRPORT: Self = Self(5);
}

/// `ScriptCompany::ResolveCompanyID` then `&::Company::Get(FromScriptCompanyID(company))->
/// infrastructure`, or `None` for `COMPANY_INVALID`.
fn resolve(
    shared: &crate::services::Services,
    company: CompanyID,
) -> Option<*mut CompanyInfrastructure> {
    let company = script_company::resolve_company_id(shared, company);
    if company == CompanyID::COMPANY_INVALID {
        return None;
    }
    Some(CompanyInfrastructure::get(
        shared,
        script_company::from_script_company_id(company),
    ))
}

/// `infrastructure.rail[railtype]`, indexed by the script `RailType`'s integer as the
/// original indexes it, after its `(::RailType)railtype < RAILTYPE_END` check.
#[expect(unsafe_code, reason = "a field-sized load of the live native counts")]
#[expect(clippy::cast_sign_loss, reason = "the original's int subscript")]
fn rail_count(infrastructure: *const CompanyInfrastructure, railtype: RailType) -> u32 {
    // SAFETY: The module's contract; the subscript is the original's.
    unsafe {
        std::ptr::addr_of!((*infrastructure).rail)
            .cast::<u32>()
            .wrapping_add(script_rail::rail_type_index(railtype) as usize)
            .read()
    }
}

/// `infrastructure.road[roadtype]`, indexed by the script `RoadType`'s integer as the
/// original indexes it, after its `(::RoadType)roadtype < ROADTYPE_END` check.
#[expect(unsafe_code, reason = "a field-sized load of the live native counts")]
#[expect(clippy::cast_sign_loss, reason = "the original's int subscript")]
fn road_count(infrastructure: *const CompanyInfrastructure, roadtype: RoadType) -> u32 {
    // SAFETY: The module's contract; the subscript is the original's.
    unsafe {
        std::ptr::addr_of!((*infrastructure).road)
            .cast::<u32>()
            .wrapping_add(script_road::road_type_index(roadtype) as usize)
            .read()
    }
}

/// `_settings_game.economy.infrastructure_maintenance`.
#[expect(
    unsafe_code,
    reason = "the settings catalog's address of a live setting"
)]
fn infrastructure_maintenance(shared: &crate::services::Services) -> bool {
    // SAFETY: The catalog's address of a live setting.
    unsafe { shared.settings().infrastructure_maintenance.read() }
}

/// `ScriptInfrastructure::GetRailPieceCount`: return the number of rail pieces of a specific
/// railtype for a company.
pub(crate) fn get_rail_piece_count(
    shared: &crate::services::Services,
    company: CompanyID,
    railtype: RailType,
) -> i64 {
    let company = script_company::resolve_company_id(shared, company);
    if company == CompanyID::COMPANY_INVALID
        || script_rail::game_rail_type(railtype) >= GameRailType::RAILTYPE_END
    {
        return 0;
    }

    let infrastructure =
        CompanyInfrastructure::get(shared, script_company::from_script_company_id(company));
    i64::from(rail_count(infrastructure, railtype))
}

/// `ScriptInfrastructure::GetRoadPieceCount`: return the number of road pieces of a specific
/// roadtype for a company.
pub(crate) fn get_road_piece_count(
    shared: &crate::services::Services,
    company: CompanyID,
    roadtype: RoadType,
) -> i64 {
    let company = script_company::resolve_company_id(shared, company);
    if company == CompanyID::COMPANY_INVALID
        || script_road::game_road_type(roadtype) >= GameRoadType::ROADTYPE_END
    {
        return 0;
    }

    let infrastructure =
        CompanyInfrastructure::get(shared, script_company::from_script_company_id(company));
    i64::from(road_count(infrastructure, roadtype))
}

/// `ScriptInfrastructure::GetInfrastructurePieceCount`: return the number of pieces of an
/// infrastructure category for a company.
#[expect(unsafe_code, reason = "the live company's counts")]
pub(crate) fn get_infrastructure_piece_count(
    shared: &crate::services::Services,
    company: CompanyID,
    infra_type: Infrastructure,
) -> i64 {
    let Some(c) = resolve(shared, company) else {
        return 0;
    };
    match infra_type {
        Infrastructure::INFRASTRUCTURE_RAIL => {
            // SAFETY: The module's contract.
            i64::from(unsafe { CompanyInfrastructure::get_rail_total(c) })
        }

        Infrastructure::INFRASTRUCTURE_SIGNALS => i64::from(read_field!(c, signal)),

        // SAFETY: The module's contract; the two `uint32_t` totals add before widening.
        Infrastructure::INFRASTRUCTURE_ROAD => i64::from(unsafe {
            CompanyInfrastructure::get_road_total(c)
                .wrapping_add(CompanyInfrastructure::get_tram_total(c))
        }),

        Infrastructure::INFRASTRUCTURE_CANAL => i64::from(read_field!(c, water)),

        Infrastructure::INFRASTRUCTURE_STATION => i64::from(read_field!(c, station)),

        Infrastructure::INFRASTRUCTURE_AIRPORT => i64::from(read_field!(c, airport)),

        _ => 0,
    }
}

/// `ScriptInfrastructure::GetMonthlyRailCosts`: return the monthly maintenance costs of a
/// specific rail type for a company.
#[expect(unsafe_code, reason = "the live company's counts")]
pub(crate) fn get_monthly_rail_costs(
    shared: &crate::services::Services,
    company: CompanyID,
    railtype: RailType,
) -> i64 {
    let company = script_company::resolve_company_id(shared, company);
    if company == CompanyID::COMPANY_INVALID
        || script_rail::game_rail_type(railtype) >= GameRailType::RAILTYPE_END
        || !infrastructure_maintenance(shared)
    {
        return 0;
    }

    let c = CompanyInfrastructure::get(shared, script_company::from_script_company_id(company));
    crate::rail::rail_maintenance_cost(
        shared,
        script_rail::game_rail_type(railtype),
        rail_count(c, railtype),
        // SAFETY: The module's contract.
        unsafe { CompanyInfrastructure::get_rail_total(c) },
    )
}

/// `ScriptInfrastructure::GetMonthlyRoadCosts`: return the monthly maintenance costs of a
/// specific road type for a company.
#[expect(unsafe_code, reason = "the live company's counts")]
pub(crate) fn get_monthly_road_costs(
    shared: &crate::services::Services,
    company: CompanyID,
    roadtype: RoadType,
) -> i64 {
    let company = script_company::resolve_company_id(shared, company);
    if company == CompanyID::COMPANY_INVALID
        || script_road::game_road_type(roadtype) >= GameRoadType::ROADTYPE_END
        || !infrastructure_maintenance(shared)
    {
        return 0;
    }

    let c = CompanyInfrastructure::get(shared, script_company::from_script_company_id(company));
    let rt = script_road::game_road_type(roadtype);
    crate::road_func::road_maintenance_cost(
        shared,
        rt,
        road_count(c, roadtype),
        // SAFETY: The module's contract.
        unsafe {
            if crate::road::availability::road_type_is_road(rt) {
                CompanyInfrastructure::get_road_total(c)
            } else {
                CompanyInfrastructure::get_tram_total(c)
            }
        },
    )
}

/// `ScriptInfrastructure::GetMonthlyInfrastructureCosts`: return the monthly maintenance
/// costs of an infrastructure category for a company. The sums are `Money`'s saturating
/// additions.
#[expect(
    unsafe_code,
    reason = "the live company's counts and the station tables"
)]
pub(crate) fn get_monthly_infrastructure_costs(
    shared: &crate::services::Services,
    company: CompanyID,
    infra_type: Infrastructure,
) -> i64 {
    let company = script_company::resolve_company_id(shared, company);
    if company == CompanyID::COMPANY_INVALID || !infrastructure_maintenance(shared) {
        return 0;
    }

    let index = script_company::from_script_company_id(company);
    let c = CompanyInfrastructure::get(shared, index);
    match infra_type {
        Infrastructure::INFRASTRUCTURE_RAIL => {
            let mut cost = 0_i64;
            // SAFETY: The module's contract.
            let rail_total = unsafe { CompanyInfrastructure::get_rail_total(c) };
            for rt in GameRailType::range(GameRailType::RAILTYPE_BEGIN, GameRailType::RAILTYPE_END)
            {
                cost = cost.saturating_add(crate::rail::rail_maintenance_cost(
                    shared,
                    rt,
                    read_field!(c, rail[usize::from(rt.to_underlying())]),
                    rail_total,
                ));
            }
            cost
        }

        Infrastructure::INFRASTRUCTURE_SIGNALS => {
            crate::rail::signal_maintenance_cost(read_field!(c, signal))
        }

        Infrastructure::INFRASTRUCTURE_ROAD => {
            let mut cost = 0_i64;
            // SAFETY: The module's contract.
            let road_total = unsafe { CompanyInfrastructure::get_road_total(c) };
            // SAFETY: As above.
            let tram_total = unsafe { CompanyInfrastructure::get_tram_total(c) };
            for rt in GameRoadType::range(GameRoadType::ROADTYPE_BEGIN, GameRoadType::ROADTYPE_END)
            {
                cost = cost.saturating_add(crate::road_func::road_maintenance_cost(
                    shared,
                    rt,
                    read_field!(c, road[usize::from(rt.to_underlying())]),
                    if crate::road::availability::road_type_is_road(rt) {
                        road_total
                    } else {
                        tram_total
                    },
                ));
            }
            cost
        }

        Infrastructure::INFRASTRUCTURE_CANAL => {
            crate::water::canal_maintenance_cost(read_field!(c, water))
        }

        Infrastructure::INFRASTRUCTURE_STATION => {
            crate::station_func::station_maintenance_cost(read_field!(c, station))
        }

        Infrastructure::INFRASTRUCTURE_AIRPORT => {
            // SAFETY: The station command table and the lifecycle table it names live for
            // the process.
            let lifecycle = unsafe { &*(*(shared.station_commands)()).lifecycle };
            crate::station_lifecycle::airport_maintenance_cost(lifecycle, index)
        }

        _ => 0,
    }
}

// The exports below are the native `ScriptInfrastructure` facade's shims. The script company,
// rail and road types and the infrastructure category cross as their `int` and `enum`
// integers.

/// `ScriptInfrastructure::GetRailPieceCount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_infrastructure_rail_piece_count(
    s: &Services,
    company: CompanyID,
    railtype: RailType,
) -> i64 {
    get_rail_piece_count(s.command.shared, company, railtype)
}

/// `ScriptInfrastructure::GetRoadPieceCount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_infrastructure_road_piece_count(
    s: &Services,
    company: CompanyID,
    roadtype: RoadType,
) -> i64 {
    get_road_piece_count(s.command.shared, company, roadtype)
}

/// `ScriptInfrastructure::GetInfrastructurePieceCount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_infrastructure_piece_count(
    s: &Services,
    company: CompanyID,
    infra_type: Infrastructure,
) -> i64 {
    get_infrastructure_piece_count(s.command.shared, company, infra_type)
}

/// `ScriptInfrastructure::GetMonthlyRailCosts`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_infrastructure_monthly_rail_costs(
    s: &Services,
    company: CompanyID,
    railtype: RailType,
) -> i64 {
    get_monthly_rail_costs(s.command.shared, company, railtype)
}

/// `ScriptInfrastructure::GetMonthlyRoadCosts`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_infrastructure_monthly_road_costs(
    s: &Services,
    company: CompanyID,
    roadtype: RoadType,
) -> i64 {
    get_monthly_road_costs(s.command.shared, company, roadtype)
}

/// `ScriptInfrastructure::GetMonthlyInfrastructureCosts`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_infrastructure_monthly_costs(
    s: &Services,
    company: CompanyID,
    infra_type: Infrastructure,
) -> i64 {
    get_monthly_infrastructure_costs(s.command.shared, company, infra_type)
}
