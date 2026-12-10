/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The rail and road type availability table: the C++ the availability bodies of `rail.cpp`
//! and `road.cpp` read (`rail.rs`, `road/availability.rs`) and the engine and company code
//! that keeps a company's available types (`engine.rs`, `engine_loading.rs`), with the
//! engine test both `GetCompanyRailTypes` and `GetCompanyRoadTypes` write.
//!
//! The table is C++'s process-lifetime `GetRustTypeAvailabilityServices()`. The companies
//! the slots take live in C++'s company pool, and the `RoadTypeInfo` records `road_info`
//! returns in `_roadtypes`; both are read only by the call that resolved them, under the
//! game-state mutex, and no read of either lasts across a call.
use crate::company_type::{CompanyID, OpenTTDCompany};
use crate::rail_type::RailTypes;
use crate::road::{RoadTypeFlags, RoadTypeInfo};
use crate::road_type::{RoadType, RoadTypeLabel, RoadTypes};
use crate::services::Services as Shared;
use crate::timer_game_calendar::{CalendarDate, CalendarTime};
use crate::timer_game_common::calendar_date;
use crate::vehicle::EngineRef;

/// The availability table.
#[repr(C)]
pub struct Services {
    /// `Company::avail_railtypes` of a live company.
    pub avail_railtypes: extern "C" fn(*mut OpenTTDCompany) -> RailTypes,
    /// `Company::avail_roadtypes` of a live company.
    pub avail_roadtypes: extern "C" fn(*mut OpenTTDCompany) -> RoadTypes,
    /// The engine table: the engine pool's lookups and `Engine::Iterate`.
    pub capabilities: *const crate::engine_capabilities::Services,
    /// The environment table, for `_game_mode == GM_EDITOR`.
    pub environment: *const crate::services::EnvironmentServices,
    /// The company identity table, for `Company::Get` and `Company::GetIfValid`.
    pub identity: *const crate::company_identity::Services,
    /// `RoadTypeInfo::badges`.
    pub road_badges: extern "C" fn(*const RoadTypeInfo) -> crate::newgrf_specs::BadgeSpan,
    /// `RoadTypeInfo::cost_multiplier`.
    pub road_cost_multiplier: extern "C" fn(*const RoadTypeInfo) -> u16,
    /// `RoadTypeInfo::flags`.
    pub road_flags: extern "C" fn(*const RoadTypeInfo) -> RoadTypeFlags,
    /// `GetRoadTypeInfo`, with its assertion.
    pub road_info: extern "C" fn(RoadType) -> *const RoadTypeInfo,
    /// `RoadTypeInfo::introduces_roadtypes`.
    pub road_introduces_roadtypes: extern "C" fn(*const RoadTypeInfo) -> RoadTypes,
    /// `RoadTypeInfo::introduction_date`.
    pub road_introduction_date: extern "C" fn(*const RoadTypeInfo) -> CalendarDate,
    /// `RoadTypeInfo::introduction_required_roadtypes`.
    pub road_introduction_required_roadtypes: extern "C" fn(*const RoadTypeInfo) -> RoadTypes,
    /// `RoadTypeInfo::label`.
    pub road_label: extern "C" fn(*const RoadTypeInfo) -> RoadTypeLabel,
    /// `RoadTypeInfo::maintenance_multiplier`.
    pub road_maintenance_multiplier: extern "C" fn(*const RoadTypeInfo) -> u16,
    /// `RoadTypeInfo::powered_roadtypes`.
    pub road_powered_roadtypes: extern "C" fn(*const RoadTypeInfo) -> RoadTypes,
    /// The shared table.
    pub shared: *const Shared,
}

/// The availability table the shared table names.
#[allow(
    unsafe_code,
    reason = "the process-lifetime table the shared table names"
)]
pub fn services(shared: &Shared) -> &Services {
    // SAFETY: The shared table's `type_availability` returns the process-lifetime table.
    unsafe { &*(shared.type_availability)() }
}

#[allow(unsafe_code, reason = "borrows of the process-lifetime tables")]
impl Services {
    /// The environment table.
    pub(crate) fn environment(&self) -> &crate::services::EnvironmentServices {
        // SAFETY: C++ fills the field with the process-lifetime environment table.
        unsafe { &*self.environment }
    }

    /// The engine table.
    pub(crate) fn capabilities(&self) -> &crate::engine_capabilities::Services {
        // SAFETY: C++ fills the field with the process-lifetime engine table.
        unsafe { &*self.capabilities }
    }

    /// The company identity table.
    pub(crate) fn identity(&self) -> &crate::company_identity::Services {
        // SAFETY: C++ fills the field with the process-lifetime company identity table.
        unsafe { &*self.identity }
    }
}

/// `e->company_avail.Test(company) || TimerGameCalendar::date >= e->intro_date +
/// CalendarTime::DAYS_IN_YEAR`, the engine test of `GetCompanyRailTypes` and
/// `GetCompanyRoadTypes`.
pub(crate) fn company_available(e: EngineRef, company: CompanyID) -> bool {
    e.company_avail().test(company)
        || calendar_date() >= e.intro_date() + CalendarTime::DAYS_IN_YEAR
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDTypeAvailabilityServices" ["engine"] => Services {
        avail_railtypes,
        avail_roadtypes,
        capabilities,
        environment,
        identity,
        road_badges,
        road_cost_multiplier,
        road_flags,
        road_info,
        road_introduces_roadtypes,
        road_introduction_date,
        road_introduction_required_roadtypes,
        road_label,
        road_maintenance_multiplier,
        road_powered_roadtypes,
        shared,
    };
}
