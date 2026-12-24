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
use crate::company_type::CompanyID;
use crate::road::{RoadTypeFlags, RoadTypeInfo};
use crate::road_type::{RoadType, RoadTypeLabel, RoadTypes};
use crate::services::Services as Shared;
use crate::timer_game_calendar::{CalendarDate, CalendarTime};
use crate::timer_game_common::calendar_date;
use crate::vehicle::EngineRef;

/// The availability table.
#[repr(C)]
pub struct Services {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rail::{has_rail_type_avail, val_param_rail_type};
    use crate::rail_type::{RailType, RailTypes};
    use crate::road::availability::{has_road_type_avail, val_param_road_type};
    use crate::test_kit::leak;

    extern "C" fn failed(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        panic!("a native assertion failed");
    }
    extern "C" fn not_in_editor() -> bool {
        false
    }
    extern "C" fn company_zero() -> u8 {
        0
    }
    extern "C" fn table() -> *const Services {
        TABLE.get()
    }
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: std::cell::Cell<*const Services> =
            const { std::cell::Cell::new(std::ptr::null()) };
    }

    /// `HasRailTypeAvail`, `HasRoadTypeAvail` and their `ValParam` forms: a type is available
    /// when the company's mask holds it and it is not hidden, and a type at or past the end is
    /// refused before any table is read; a company whose only rail type is hidden has none. The masks and the hidden bit are those the retired
    /// native case used.
    #[test]
    #[expect(unsafe_code, reason = "stores to the process-wide hidden masks")]
    fn a_type_is_available_when_the_company_has_it_and_it_is_not_hidden() {
        // The hidden masks are process-wide, so the test runs in its own process.
        if crate::services_assert::isolate_test_check(
            "type_availability::tests::a_type_is_available_when_the_company_has_it_and_it_is_not_hidden",
            failed,
        ) {
            return;
        }
        let companies = crate::test_kit::TestCompanies::new().leak();
        let c = companies.add(CompanyID::from_base(0), |_| {});
        let s: &'static Services = leak(Services {
            environment: leak(crate::services::EnvironmentServices {
                editor: not_in_editor,
                freeform_edges: not_in_editor,
            }),
            identity: companies.identity(&crate::test_tables::COMPANY_IDENTITY),
            ..crate::test_tables::TYPE_AVAILABILITY
        });
        TABLE.set(s);
        let shared = leak(Shared {
            current_company: company_zero,
            type_availability: table,
            ..crate::test_tables::SHARED
        });
        for hidden in [0_u64, 1 << 61] {
            // SAFETY: The isolated child's own masks.
            unsafe {
                crate::type_registry::openttd_rust_road_hidden_mask().write(hidden);
                crate::type_registry::openttd_rust_rail_hidden_mask().write(hidden);
            }
            for mask in [0_u64, 1, 1 << 61, 1 << 60 | 1 << 61, u64::MAX] {
                c.set_avail_railtypes(RailTypes::from_base(mask));
                c.set_avail_roadtypes(RoadTypes::from_base(mask));
                let company = CompanyID::from_base(0);
                let expected = |bit: u8| mask & !hidden & 1 << bit != 0;
                let any = crate::rail::has_any_rail_types_avail(s, company);
                assert_eq!(any, mask & !hidden != 0, "{mask:x} {hidden:x}");
                for bit in 0..RailType::RAILTYPE_END.to_underlying() {
                    let rail = RailType::from_underlying(bit);
                    let result = (
                        has_rail_type_avail(s, company, rail),
                        val_param_rail_type(shared, rail),
                    );
                    assert_eq!(result, (expected(bit), expected(bit)), "{mask:x} {bit}");
                }
                for bit in 0..RoadType::ROADTYPE_END.to_underlying() {
                    let road = RoadType::from_underlying(bit);
                    let result = (
                        has_road_type_avail(s, company, road),
                        val_param_road_type(shared, road),
                    );
                    assert_eq!(result, (expected(bit), expected(bit)), "{mask:x} {bit}");
                }
            }
        }
        let table = &crate::test_tables::SHARED;
        for past in [0, 1, u8::MAX - RailType::RAILTYPE_END.to_underlying()] {
            let rail = RailType::RAILTYPE_END.to_underlying() + past;
            assert!(!val_param_rail_type(table, RailType::from_underlying(rail)));
        }
        for past in [0, 1, u8::MAX - RoadType::ROADTYPE_END.to_underlying()] {
            let road = RoadType::ROADTYPE_END.to_underlying() + past;
            assert!(!val_param_road_type(table, RoadType::from_underlying(road)));
        }
    }
}
