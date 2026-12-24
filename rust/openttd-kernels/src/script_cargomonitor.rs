/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Code to monitor cargo pickup and deliveries by companies (`script_cargomonitor.cpp`).
//!
//! A query that fails its checks leaves the monitors alone and sets no error. The caller holds
//! the game-state mutex, which serializes the two monitor maps.

use crate::cargo_type::CargoType;
use crate::cargomonitor::{
    CargoMonitorID, clear_cargo_delivery_monitoring, clear_cargo_pickup_monitoring,
    encode_cargo_industry_monitor, encode_cargo_town_monitor,
};
use crate::company_type::{MAX_COMPANIES, Owner};
use crate::industry_type::IndustryID;
use crate::script_cargo::is_valid_cargo;
use crate::script_company::{CompanyID, from_script_company_id, resolve_company_id};
use crate::script_host::Services;
use crate::town_type::TownID;

/// The company of a monitor after the checks every query makes first, or `None` where the
/// company or the cargo is not valid.
fn monitored_company(
    s: &Services,
    company: CompanyID,
    cargo: CargoType,
) -> Option<crate::company_type::CompanyID> {
    let cid = from_script_company_id(resolve_company_id(s.command.shared, company));
    (cid < MAX_COMPANIES && is_valid_cargo(cargo)).then_some(cid)
}

/// The monitor of a town, or `None` where a check failed.
fn town_monitor(
    s: &Services,
    company: CompanyID,
    cargo: CargoType,
    town_id: TownID,
) -> Option<CargoMonitorID> {
    let cid = monitored_company(s, company, cargo)?;
    crate::town::is_valid_id(u32::from(town_id.base()))
        .then(|| encode_cargo_town_monitor(cid, cargo, town_id))
}

/// The monitor of an industry, or `None` where a check failed.
fn industry_monitor(
    s: &Services,
    company: CompanyID,
    cargo: CargoType,
    industry_id: IndustryID,
) -> Option<CargoMonitorID> {
    let cid = monitored_company(s, company, cargo)?;
    crate::industry::is_valid_id(u32::from(industry_id.base()))
        .then(|| encode_cargo_industry_monitor(cid, cargo, industry_id))
}

/// `ScriptCargoMonitor::GetTownDeliveryAmount`: get the amount of cargo delivered to a town by a company
/// since the last query, and update the monitoring state.
pub(crate) fn get_town_delivery_amount(
    s: &Services,
    company: CompanyID,
    cargo: CargoType,
    town_id: TownID,
    keep_monitoring: bool,
) -> i64 {
    town_monitor(s, company, cargo, town_id).map_or(-1, |monitor| {
        i64::from(crate::cargomonitor::get_delivery_amount(
            monitor,
            keep_monitoring,
        ))
    })
}

/// `ScriptCargoMonitor::GetTownPickupAmount`: get the amount of cargo picked up (and delivered) from a town by a company
/// since the last query, and update the monitoring state.
pub(crate) fn get_town_pickup_amount(
    s: &Services,
    company: CompanyID,
    cargo: CargoType,
    town_id: TownID,
    keep_monitoring: bool,
) -> i64 {
    town_monitor(s, company, cargo, town_id).map_or(-1, |monitor| {
        i64::from(crate::cargomonitor::get_pickup_amount(
            monitor,
            keep_monitoring,
        ))
    })
}

/// `ScriptCargoMonitor::GetIndustryDeliveryAmount`: get the amount of cargo delivered to an industry by a company
/// since the last query, and update the monitoring state.
pub(crate) fn get_industry_delivery_amount(
    s: &Services,
    company: CompanyID,
    cargo: CargoType,
    industry_id: IndustryID,
    keep_monitoring: bool,
) -> i64 {
    industry_monitor(s, company, cargo, industry_id).map_or(-1, |monitor| {
        i64::from(crate::cargomonitor::get_delivery_amount(
            monitor,
            keep_monitoring,
        ))
    })
}

/// `ScriptCargoMonitor::GetIndustryPickupAmount`: get the amount of cargo picked up (and delivered) from an industry by a company
/// since the last query, and update the monitoring state.
pub(crate) fn get_industry_pickup_amount(
    s: &Services,
    company: CompanyID,
    cargo: CargoType,
    industry_id: IndustryID,
    keep_monitoring: bool,
) -> i64 {
    industry_monitor(s, company, cargo, industry_id).map_or(-1, |monitor| {
        i64::from(crate::cargomonitor::get_pickup_amount(
            monitor,
            keep_monitoring,
        ))
    })
}

/// `ScriptCargoMonitor::StopAllMonitoring`: stop monitoring everything.
pub(crate) fn stop_all_monitoring() {
    clear_cargo_pickup_monitoring(Owner::INVALID_OWNER);
    clear_cargo_delivery_monitoring(Owner::INVALID_OWNER);
}

/// `ScriptCargoMonitor::GetTownDeliveryAmount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_monitor_town_delivery_amount(
    s: &Services,
    company: CompanyID,
    cargo_type: u8,
    town_id: u16,
    keep_monitoring: bool,
) -> i64 {
    get_town_delivery_amount(
        s,
        company,
        CargoType::from_base(cargo_type),
        TownID::from_base(town_id),
        keep_monitoring,
    )
}

/// `ScriptCargoMonitor::GetTownPickupAmount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_monitor_town_pickup_amount(
    s: &Services,
    company: CompanyID,
    cargo_type: u8,
    town_id: u16,
    keep_monitoring: bool,
) -> i64 {
    get_town_pickup_amount(
        s,
        company,
        CargoType::from_base(cargo_type),
        TownID::from_base(town_id),
        keep_monitoring,
    )
}

/// `ScriptCargoMonitor::GetIndustryDeliveryAmount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_monitor_industry_delivery_amount(
    s: &Services,
    company: CompanyID,
    cargo_type: u8,
    industry_id: u16,
    keep_monitoring: bool,
) -> i64 {
    get_industry_delivery_amount(
        s,
        company,
        CargoType::from_base(cargo_type),
        IndustryID::from_base(industry_id),
        keep_monitoring,
    )
}

/// `ScriptCargoMonitor::GetIndustryPickupAmount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_monitor_industry_pickup_amount(
    s: &Services,
    company: CompanyID,
    cargo_type: u8,
    industry_id: u16,
    keep_monitoring: bool,
) -> i64 {
    get_industry_pickup_amount(
        s,
        company,
        CargoType::from_base(cargo_type),
        IndustryID::from_base(industry_id),
        keep_monitoring,
    )
}

/// `ScriptCargoMonitor::StopAllMonitoring`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_monitor_stop_all() {
    stop_all_monitoring();
}
