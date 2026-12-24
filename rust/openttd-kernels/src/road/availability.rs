/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `road.h` classification and the `road.cpp` road type introduction and construction
//! availability.
#![allow(unsafe_code)]
use crate::company_type::{CompanyID, Owner};
use crate::road::{RoadTypeFlag, get_road_type_info};
use crate::road_type::{RoadTramType, RoadType, RoadTypes};
use crate::services::Services as Shared;
use crate::services_assert::native_check;
use crate::timer_game_calendar::CalendarDate;
use crate::timer_game_calendar::CalendarTime;
use crate::type_availability::{Services, company_available, services};
use crate::type_registry::{roadtypes_hidden_mask, roadtypes_road, roadtypes_tram};
use crate::vehicle_type::VehicleType;

/// `GetMaskForRoadTramType`.
#[must_use]
pub fn get_mask_for_road_tram_type(rtt: RoadTramType) -> RoadTypes {
    if rtt == RoadTramType::RTT_TRAM {
        roadtypes_tram()
    } else {
        roadtypes_road()
    }
}
/// `HasRoadTypeAvail`: finds out, whether given company has a given `RoadType` available for
/// construction.
pub fn has_road_type_avail(s: &Services, company: CompanyID, roadtype: RoadType) -> bool {
    if company == Owner::OWNER_DEITY
        || company == Owner::OWNER_TOWN
        || (s.environment().editor)()
        || crate::genworld::generating()
    {
        let rti = get_road_type_info(s, roadtype);
        if rti.label().base() == 0 {
            return false;
        }

        /* Not yet introduced at this date. */
        let introduction_date = rti.introduction_date();
        if crate::timer_game_calendar::is_introduction_date(introduction_date)
            && introduction_date > crate::timer_game_common::calendar_date()
        {
            return false;
        }

        /*
         * Do not allow building hidden road types, except when a town may build it.
         * The GS under deity mode, as well as anybody in the editor builds roads that are
         * owned by towns. So if a town may build it, it should be buildable by them too.
         */
        let flags = rti.flags();
        !flags.test(RoadTypeFlag::Hidden) || flags.test(RoadTypeFlag::TownBuild)
    } else {
        let Some(c) = crate::company::CompanyRef::get_if_valid(s.identity(), company) else {
            return false;
        };
        let avail = c.avail_roadtypes().reset(roadtypes_hidden_mask());
        avail.test(roadtype)
    }
}
/// `HasAnyRoadTypesAvail`: test if any buildable `RoadType` is available for a company.
pub fn has_any_road_types_avail(s: &Services, company: CompanyID, rtt: RoadTramType) -> bool {
    let avail = crate::company::CompanyRef::get(s.identity(), company)
        .avail_roadtypes()
        .reset(roadtypes_hidden_mask());
    avail.any(get_mask_for_road_tram_type(rtt))
}
/// `ValParamRoadType`: validate functions for rail building; true if the current company may
/// build the road.
pub fn val_param_road_type(shared: &Shared, roadtype: RoadType) -> bool {
    roadtype < RoadType::ROADTYPE_END
        && has_road_type_avail(
            services(shared),
            CompanyID::from_base((shared.current_company)()),
            roadtype,
        )
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_val_road_type(shared: &Shared, rt: u8) -> u8 {
    u8::from(val_param_road_type(shared, RoadType::from_underlying(rt)))
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_add_date_road_types(s: &Services, current: u64, date: i32) -> u64 {
    add_date_introduced_road_types(
        s,
        RoadTypes::from_base(current),
        CalendarDate::from_base(date),
    )
    .base()
}
/// `AddDateIntroducedRoadTypes`: add the road types that are to be introduced at the given
/// date to `current`, the currently available roadtypes.
pub fn add_date_introduced_road_types(
    s: &Services,
    mut current: RoadTypes,
    date: CalendarDate,
) -> RoadTypes {
    loop {
        let mut rts = current;
        for rt in RoadType::range(RoadType::ROADTYPE_BEGIN, RoadType::ROADTYPE_END) {
            let rti = get_road_type_info(s, rt);
            /* Unused road type. */
            if rti.label().base() == 0 {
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

            /* Have we introduced all required roadtypes? */
            let required = rti.introduction_required_roadtypes();
            if !rts.all(required) {
                continue;
            }

            rts = rts.with(rti.introduces_roadtypes());
        }

        /* When we added roadtypes we need to run this method again; the added
         * roadtypes might enable more rail types to become introduced. */
        if rts == current {
            return rts;
        }
        current = rts;
    }
}
/// The `Engine::IterateType(VEH_ROAD)` loop of `GetCompanyRoadTypes` and `GetRoadTypes`, in
/// ascending engine IDs. With a company it also keeps the engine availability gate of
/// `GetCompanyRoadTypes`.
fn engine_road_types(s: &Services, company: Option<CompanyID>, introduces: bool) -> RoadTypes {
    let mut rts = RoadTypes::EMPTY;
    for engine in crate::engine_capabilities::iterate_type(s.capabilities(), VehicleType::VEH_ROAD)
    {
        // SAFETY: The availability table points at the process-lifetime shared table.
        let shared = unsafe { &*s.shared };
        let climate = shared.settings().landscape();
        if !engine.info().climates().test(climate) {
            continue;
        }
        if let Some(company) = company
            && !company_available(engine, company)
        {
            continue;
        }
        let roadtype = engine.road_veh_info().roadtype();
        native_check!(roadtype < RoadType::ROADTYPE_END);
        rts = rts.with(if introduces {
            get_road_type_info(s, roadtype).introduces_roadtypes()
        } else {
            RoadTypes::from_element(roadtype)
        });
    }
    rts
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_company_road_types(
    s: &Services,
    company: u8,
    introduces: bool,
) -> u64 {
    get_company_road_types(s, CompanyID::from_base(company), introduces).base()
}
/// `GetCompanyRoadTypes`: get the road types the given company can build. If `introduces`,
/// include road types introduced by other road types.
pub fn get_company_road_types(s: &Services, company: CompanyID, introduces: bool) -> RoadTypes {
    let rts = engine_road_types(s, Some(company), introduces);
    if introduces {
        return add_date_introduced_road_types(s, rts, crate::timer_game_common::calendar_date());
    }
    rts
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_types(s: &Services, introduces: bool) -> u64 {
    get_road_types(s, introduces).base()
}
/// `GetRoadTypes`: get list of road types, regardless of company availability. If
/// `introduces`, include road types introduced by other road types.
pub fn get_road_types(s: &Services, introduces: bool) -> RoadTypes {
    let rts = engine_road_types(s, None, introduces);
    if introduces {
        return add_date_introduced_road_types(s, rts, CalendarTime::MAX_DATE);
    }
    rts
}

/// `RoadTypeIsRoad` reads the canonical classification mask.
#[must_use]
pub fn road_type_is_road(roadtype: RoadType) -> bool {
    get_mask_for_road_tram_type(RoadTramType::RTT_ROAD).test(roadtype)
}
/// `RoadTypeIsTram` reads the canonical classification mask.
#[must_use]
pub fn road_type_is_tram(roadtype: RoadType) -> bool {
    get_mask_for_road_tram_type(RoadTramType::RTT_TRAM).test(roadtype)
}
/// `GetRoadTramType`.
#[must_use]
pub fn get_road_tram_type(roadtype: RoadType) -> RoadTramType {
    if road_type_is_tram(roadtype) {
        RoadTramType::RTT_TRAM
    } else {
        RoadTramType::RTT_ROAD
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Lifecycle;
    use crate::engine_type::EngineID;
    use crate::road_type::RoadTypeLabel;
    use crate::test_kit::{TestEngines, leak};
    use std::cell::{Cell, RefCell};

    /// One fixture road type's members.
    #[derive(Clone, Copy, Default)]
    struct Info {
        label: u32,
        date: i32,
        required: u64,
        introduces: u64,
        flags: u8,
    }
    thread_local! {
        static TYPES: RefCell<[Info; 64]> = const {
            RefCell::new([Info { label: 0, date: 0, required: 0, introduces: 0, flags: 0 }; 64])
        };
        static EDITOR: Cell<bool> = const { Cell::new(false) };
    }
    /// The record of the type that the handle holds as its address.
    fn read(rti: *const crate::road::RoadTypeInfo) -> Info {
        TYPES.with_borrow(|types| types[rti.addr()])
    }
    extern "C" fn road_info(rt: RoadType) -> *const crate::road::RoadTypeInfo {
        std::ptr::without_provenance(usize::from(rt.to_underlying()))
    }
    extern "C" fn label(rti: *const crate::road::RoadTypeInfo) -> RoadTypeLabel {
        RoadTypeLabel::from_base(read(rti).label)
    }
    extern "C" fn date(rti: *const crate::road::RoadTypeInfo) -> CalendarDate {
        CalendarDate::from_base(read(rti).date)
    }
    extern "C" fn required(rti: *const crate::road::RoadTypeInfo) -> RoadTypes {
        RoadTypes::from_base(read(rti).required)
    }
    extern "C" fn introduces(rti: *const crate::road::RoadTypeInfo) -> RoadTypes {
        RoadTypes::from_base(read(rti).introduces)
    }
    extern "C" fn flags(rti: *const crate::road::RoadTypeInfo) -> crate::road::RoadTypeFlags {
        crate::road::RoadTypeFlags::from_base(read(rti).flags)
    }
    extern "C" fn editor() -> bool {
        EDITOR.get()
    }

    /// The availability table over the fixture types, `engines` and `companies`, in the
    /// temperate climate.
    fn tables(
        types: &[(u8, Info)],
        engines: &TestEngines,
        companies: &'static crate::test_kit::TestCompanies,
    ) -> &'static Services {
        TYPES.set([Info::default(); 64]);
        for &(rt, info) in types {
            TYPES.with_borrow_mut(|t| t[usize::from(rt)] = info);
        }
        let settings = leak(crate::settings_type::SettingAddresses {
            landscape: leak(0),
            ..crate::settings_type::SettingAddresses::NULL
        });
        leak(Services {
            capabilities: leak(crate::engine_capabilities::Services {
                pool: engines.slot(),
                ..crate::engine_capabilities::TEST_TABLE
            }),
            environment: leak(crate::services::EnvironmentServices {
                editor,
                freeform_edges: editor,
            }),
            identity: companies.identity(&crate::test_tables::COMPANY_IDENTITY),
            road_flags: flags,
            road_info,
            road_introduces_roadtypes: introduces,
            road_introduction_date: date,
            road_introduction_required_roadtypes: required,
            road_label: label,
            shared: leak(Shared {
                settings,
                ..crate::test_tables::SHARED
            }),
            ..crate::test_tables::TYPE_AVAILABILITY
        })
    }
    fn set(bits: &[u8]) -> RoadTypes {
        RoadTypes::from_base(bits.iter().fold(0, |mask, &bit| mask | 1 << bit))
    }
    /// A type of its own label that introduces itself on `date` after the types `required`.
    fn dated(rt: u8, date: i32, needs: &[u8]) -> (u8, Info) {
        let info = Info {
            label: 0x5452_0000 + u32::from(rt),
            date,
            required: set(needs).base(),
            introduces: 1 << rt,
            ..Info::default()
        };
        (rt, info)
    }

    /// `AddDateIntroducedRoadTypes` to its fixed point: a chain that ends at the last type,
    /// each before the type it needs; the types of date 0 and of the day itself, but not of
    /// the next day, of no date, of the largest date, without a label, or that need a missing
    /// type; and a pair that need each other only once one of them is there.
    #[test]
    fn date_introduction_runs_to_its_fixed_point() {
        const TODAY: i32 = 1000;
        const LAST: u8 = RoadType::ROADTYPE_END.to_underlying() - 1;
        let mut types = vec![
            dated(50, CalendarTime::INVALID_DATE.base(), &[0]),
            dated(51, 0, &[0]),
            dated(52, CalendarTime::MAX_DATE.base(), &[0]),
            dated(53, TODAY + 1, &[0]),
            dated(54, TODAY, &[0]),
            dated(55, TODAY, &[56]),
            dated(56, TODAY, &[55]),
            dated(57, TODAY, &[49]),
            dated(LAST, TODAY, &[0]),
        ];
        types[4].1.label = 0;
        for rt in 58..LAST {
            types.push(dated(rt, TODAY, &[rt + 1]));
        }
        let companies = crate::test_kit::TestCompanies::new().leak();
        let s = tables(&types, &TestEngines::new(), companies);
        let add = |current: &[u8], day| {
            add_date_introduced_road_types(s, set(current), CalendarDate::from_base(day))
        };
        let chain = set(&(58..=LAST).collect::<Vec<_>>());
        assert_eq!(add(&[0], TODAY), chain.with(set(&[0, 51])));
        assert_eq!(add(&[0], TODAY - 1), set(&[0, 51]));
        assert_eq!(add(&[0], TODAY + 1), chain.with(set(&[0, 51, 53])));
        assert_eq!(add(&[55], TODAY), set(&[55, 56]));
        assert_eq!(add(&[], TODAY), RoadTypes::EMPTY);
    }

    /// `GetCompanyRoadTypes` and `GetRoadTypes`: an engine counts in its climates, for the
    /// company that previews it and, a year after its introduction, for every company; the
    /// owners past the company mask never have a preview. With `introduces` the engine's type
    /// adds what it introduces, by today for a company and by the last date without one.
    #[test]
    fn a_company_has_the_types_of_its_engines() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let today = crate::timer_game_common::calendar_date();
        let engine = |roadtype: u8, climates: u8, company_avail: u16, age: i32| {
            let mut record = Lifecycle::default();
            record.r#type = VehicleType::VEH_ROAD;
            record.vehicle_info_type = VehicleType::VEH_ROAD;
            record.company_avail = company_avail;
            record.intro_date = today.base() - age;
            record.info.climates = climates;
            record.vehicle_info = crate::engine::records::VehicleInfo {
                road: crate::engine::records::RoadVehicleInfo {
                    roadtype,
                    ..crate::engine::records::RoadVehicleInfo::default()
                },
            };
            record
        };
        let mut engines = TestEngines::new();
        for (id, record) in (0_u16..).zip([
            engine(10, 1, 1 << 3, 364),
            engine(11, 1, 0, 365),
            engine(12, 1 << 1, u16::MAX, 1000),
        ]) {
            engines.add(EngineID::from_base(id), record);
        }
        let mut types = vec![
            dated(20, today.base(), &[10]),
            dated(21, today.base() + 1, &[11]),
        ];
        for rt in 10..=12 {
            types.push((
                rt,
                Info {
                    introduces: 1 << rt,
                    ..Info::default()
                },
            ));
        }
        let companies = crate::test_kit::TestCompanies::new().leak();
        let s = tables(&types, &engines, companies);
        let company = |id| get_company_road_types(s, CompanyID::from_base(id), false);
        assert_eq!(company(3), set(&[10, 11]));
        for id in [0, 2, 4, 14, 16, 17, 19, 32, 35, 48, 63] {
            assert_eq!(company(id), set(&[11]), "{id}");
        }
        assert_eq!(get_road_types(s, false), set(&[10, 11]));

        let introduced = |id| get_company_road_types(s, CompanyID::from_base(id), true);
        assert_eq!(introduced(3), set(&[10, 11, 20]));
        assert_eq!(introduced(0), set(&[11]));
        assert_eq!(get_road_types(s, true), set(&[10, 11, 20, 21]));
    }

    /// `HasRoadTypeAvail`: a company, and no missing one, builds what its mask holds and is
    /// not hidden. A town, a deity, and everyone in the editor or during world generation
    /// build any labelled type that has no date or whose date has come, a hidden one only
    /// where a town may build it. `HasAnyRoadTypesAvail` keeps roads and trams apart.
    #[test]
    #[expect(unsafe_code, reason = "stores to the process-wide hidden mask")]
    fn hidden_types_are_built_for_towns_alone() {
        if crate::services_assert::isolate_test_record(
            "road::availability::tests::hidden_types_are_built_for_towns_alone",
        ) {
            return;
        }
        let today = crate::timer_game_common::calendar_date().base();
        let flagged = |rt, flags: &[RoadTypeFlag]| {
            let (rt, mut info) = dated(rt, today, &[]);
            for &flag in flags {
                info.flags |= crate::road::RoadTypeFlags::from_element(flag).base();
            }
            (rt, info)
        };
        let mut types = [
            dated(50, CalendarTime::INVALID_DATE.base(), &[]),
            dated(51, today, &[]),
            dated(52, today + 1, &[]),
            dated(53, today, &[]),
            flagged(58, &[RoadTypeFlag::Hidden]),
            flagged(59, &[RoadTypeFlag::Hidden, RoadTypeFlag::TownBuild]),
        ];
        types[3].1.label = 0;
        let companies = crate::test_kit::TestCompanies::new().leak();
        let c = companies.add(CompanyID::from_base(0), |_| {});
        let s = tables(&types, &TestEngines::new(), companies);
        // SAFETY: The isolated child's own mask.
        unsafe { crate::type_registry::openttd_rust_road_hidden_mask().write(1 << 58 | 1 << 59) };
        let has = |owner| {
            [50, 51, 52, 53, 58, 59]
                .into_iter()
                .filter(|&rt| has_road_type_avail(s, owner, RoadType::from_underlying(rt)))
                .collect::<Vec<u8>>()
        };
        let company = CompanyID::from_base(0);
        c.set_avail_roadtypes(set(&[51, 58, 59]));
        assert_eq!(has(company), [51]);
        assert_eq!(has(CompanyID::from_base(1)), Vec::<u8>::new());
        let for_towns = [50, 51, 59];
        assert_eq!(has(Owner::OWNER_TOWN), for_towns);
        assert_eq!(has(Owner::OWNER_DEITY), for_towns);
        EDITOR.set(true);
        assert_eq!(has(company), for_towns);
        EDITOR.set(false);
        crate::genworld::set_generating(true);
        assert_eq!(has(company), for_towns);
        crate::genworld::set_generating(false);

        crate::type_registry::exchange_roadtypes_road(set(&[51, 58]));
        crate::type_registry::exchange_roadtypes_tram(set(&[50, 59]));
        for (avail, road, tram) in [
            (set(&[51]), true, false),
            (set(&[50]), false, true),
            (set(&[50, 51]), true, true),
            (set(&[58, 59]), false, false),
        ] {
            c.set_avail_roadtypes(avail);
            let any = |rtt| has_any_road_types_avail(s, company, rtt);
            assert_eq!(any(RoadTramType::RTT_ROAD), road);
            assert_eq!(any(RoadTramType::RTT_TRAM), tram);
        }
        assert_eq!(crate::services_assert::failure_count(), 0);
    }
}
