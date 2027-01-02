/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The bodies of `engine.cpp` whose effects no scenario compares: windows, news, AI events and
//! GUI state are not in a scenario's state. Each test runs a body over fixture tables and
//! records the window, news, script event and GUI calls in one ordered list.
use super::*;
use crate::landscape_type::{LandscapeType, LandscapeTypes};
use crate::news_func::testing::{Effect as News, Param, encoded};
use crate::rail_type::RailType;
use crate::road_type::RoadTypes;
use crate::script_event::ScriptEventType;
use crate::settings_type::GameSettings;
use crate::test_kit::TestVehicles;
use crate::window::installed::{RustWindows, install};
use crate::window_func::testing::Effect as Window;
use std::cell::{Cell, RefCell};
use std::ptr;

/// One observable call, in the order the body made it.
#[derive(Clone, Debug, PartialEq)]
enum Call {
    Window(Window),
    News(News),
    ShowEnginePreviewWindow(EngineID),
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    static ENGINES: RefCell<crate::test_kit::TestEngines> =
        RefCell::new(crate::test_kit::TestEngines::new());
    static VEHICLES: RefCell<TestVehicles> = RefCell::new(TestVehicles::new());
    static VEHICLE_TABLE: Cell<*const crate::vehicle::VehicleServices> =
        const { Cell::new(ptr::null()) };
    static LOCAL: Cell<CompanyID> = const { Cell::new(CompanyID::from_base(0)) };
}

fn push(call: Call) {
    CALLS.with(|c| c.borrow_mut().push(call));
}
fn on_window(effect: &Window) {
    push(Call::Window(*effect));
}
fn on_news(effect: &News) {
    push(Call::News(effect.clone()));
}
/// This thread's calls since the last take.
fn calls() -> Vec<Call> {
    CALLS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

/// The fixture engine `id`.
fn engine(id: EngineID) -> EngineRef {
    ENGINES.with_borrow(|e| crate::engine_capabilities::get(e, id))
}
/// A fresh enabled engine record of `type` in the temperate climate.
fn record(r#type: VehicleType) -> Lifecycle {
    let mut e = Lifecycle::default();
    e.r#type = r#type;
    e.vehicle_info_type = r#type;
    e.info.climates = LandscapeTypes::from_element(LandscapeType::Temperate).base();
    e.info.string_id = 0;
    // The original's tables start every engine with no parent variant.
    e.info.variant_id = EngineID::Invalid;
    e
}

extern "C" fn local_company() -> u8 {
    LOCAL.get().base()
}
fn vehicle_resolver() -> *const crate::newgrf_vehicle::Services {
    const TABLE: crate::newgrf_vehicle::Services = crate::newgrf_vehicle::TEST_TABLE;
    &raw const *Box::leak(Box::new(TABLE))
}
/// The calls of `AddRemoveEngineFromAutoreplaceAndBuildWindows(type)`.
fn refresh(r#type: VehicleType) -> [Call; 2] {
    let replaced = WindowClass::WC_REPLACE_VEHICLE;
    let build = WindowClass::WC_BUILD_VEHICLE;
    [
        Window::InvalidateWindowData(replaced, WindowNumber::from(r#type), 0, false),
        Window::InvalidateWindowClassesData(build, 0, false),
    ]
    .map(Call::Window)
}
fn show_preview(engine: EngineID) {
    push(Call::ShowEnginePreviewWindow(engine));
}
/// The category of the fixture's road vehicles.
const CATEGORY: StringID = StringID::from_base(0x1234);
static WINDOWS: RustWindows = RustWindows {
    show_engine_preview_window: show_preview,
    ..crate::news_func::testing::WINDOWS
};
/// `shared`'s vehicle table, over the fixture's engines.
extern "C" fn vehicle_table() -> *const crate::vehicle::VehicleServices {
    VEHICLE_TABLE.get()
}

/// The engine table over `engines`, the fixture's settings in the temperate climate,
/// `companies` companies and no vehicles; the window and news recorders observed in order.
fn fixture(
    engines: Vec<Lifecycle>,
    companies: u32,
) -> (
    crate::test_kit::TestCompanies,
    &'static Services,
    &'static GameSettings,
) {
    // Before the news recorder installs its own: the first windows count.
    install(&WINDOWS);
    crate::window_func::testing::take();
    crate::news_func::testing::take();
    crate::window_func::testing::observe(Some(on_window));
    crate::news_func::testing::observe(Some(on_news));
    calls();
    // Each type introduces itself, and none has a label.
    for rt in RailType::range(RailType::RAILTYPE_BEGIN, RailType::RAILTYPE_END) {
        crate::type_registry::railtypes(rt).set_introduces_railtypes(RailTypes::from_element(rt));
    }
    for rt in RoadType::range(RoadType::ROADTYPE_BEGIN, RoadType::ROADTYPE_END) {
        crate::type_registry::roadtypes(rt).set_introduces_roadtypes(RoadTypes::from_element(rt));
    }
    let engine_pool = ENGINES.with_borrow_mut(|pool| {
        pool.clear();
        for (id, engine) in (0_u16..).zip(engines) {
            pool.add(EngineID::from_base(id), engine);
        }
        pool.slot()
    });
    // The fixture's companies, each with the original's member initialisers.
    let mut pool = crate::test_kit::TestCompanies::new();
    for id in 0..companies {
        pool.add(CompanyID::from_base(u8::try_from(id).unwrap()), |_| {});
    }
    VEHICLES.with_borrow_mut(TestVehicles::clear);
    crate::company_func::set_current_company(CompanyID::OWNER_DEITY);
    LOCAL.set(CompanyID::from_base(0));
    let settings = settings_game();
    settings
        .game_creation
        .landscape
        .set(LandscapeType::Temperate);
    settings.vehicle.max_trains.set(500);
    settings.vehicle.max_roadveh.set(500);
    settings.vehicle.max_ships.set(300);
    settings.vehicle.max_aircraft.set(200);
    settings.vehicle.never_expire_vehicles.set(false);
    settings.ai.ai_disable_veh_train.set(false);
    settings.ai.ai_disable_veh_roadveh.set(false);
    settings.ai.ai_disable_veh_ship.set(false);
    settings.ai.ai_disable_veh_aircraft.set(false);
    let shared: &'static crate::services::Services =
        Box::leak(Box::new(crate::services::Services {
            local_company,
            vehicle_pool: VEHICLES.with_borrow(TestVehicles::slot),
            company_identity: crate::test_kit::company_identity,
            ..crate::test_tables::SHARED
        }));
    let vehicles = Box::leak(Box::new(crate::vehicle::VehicleServices {
        newgrf: vehicle_resolver(),
        engine_pool,
        ..crate::test_tables::VEHICLE
    }));
    VEHICLE_TABLE.set(vehicles);
    crate::services_assert::bind_test_services(
        &crate::services::Services {
            vehicles: vehicle_table,
            ..crate::test_tables::SHARED
        },
        true,
    );
    set_new_engine(RoadType::ROADTYPE_BEGIN, CATEGORY);
    let mut capabilities = crate::engine_capabilities::TEST_TABLE;
    capabilities.vehicles = vehicles;
    capabilities.pool = engine_pool;
    capabilities.shared = shared;
    let capabilities = Box::leak(Box::new(capabilities));
    let identity = Box::leak(Box::new(crate::company_identity::Services {
        capabilities,
        shared,
        ..crate::test_tables::COMPANY_IDENTITY
    }));
    crate::test_kit::set_company_identity(identity);
    let types = Box::leak(Box::new(crate::type_availability::Services {
        capabilities,
        shared,
    }));
    let company = Box::leak(Box::new(crate::company::Services {
        identity,
        shared,
        ..crate::test_tables::COMPANY
    }));
    let s = Box::leak(Box::new(Services {
        capabilities,
        company,
        shared,
        types,
    }));
    (pool, s, settings)
}

/// `_roadtypes[rt].strings.new_engine = name`.
#[expect(unsafe_code, reason = "a store to a road type of this process")]
fn set_new_engine(rt: RoadType, name: StringID) {
    // SAFETY: An element of the table, which nothing borrows.
    unsafe {
        crate::type_registry::roadtypes(rt)
            .strings_new_engine()
            .write(name);
    }
}

/// The fixture's recorders stop observing.
fn finish() {
    crate::window_func::testing::observe(None);
    crate::news_func::testing::observe(None);
}

/// A road vehicle engine of road type 0.
fn road() -> Lifecycle {
    record(VehicleType::VEH_ROAD)
}
/// A train engine; a wagon if `wagon`.
fn train(wagon: bool) -> Lifecycle {
    let mut e = record(VehicleType::VEH_TRAIN);
    e.vehicle_info = records::VehicleInfo {
        rail: records::RailVehicleInfo {
            railtypes: RailTypes::from_element(RailType::RAILTYPE_RAIL).base(),
            railveh_type: if wagon {
                RailVehicleTypes::RAILVEH_WAGON.to_underlying()
            } else {
                RailVehicleTypes::RAILVEH_SINGLEHEAD.to_underlying()
            },
            capacity: 1,
            ..records::RailVehicleInfo::default()
        },
    };
    e
}

/// `NewVehicleAvailable` makes the engine available to all, then for a road vehicle refreshes
/// the build windows, broadcasts the AI event, adds the news item, invalidates the road
/// toolbar and closes the preview window last. A wagon stops after the refresh; `NoNews`
/// drops the news item and a type disabled for every company drops both.
#[test]
fn new_vehicle_available_orders_its_windows_event_and_news() {
    let (companies, s, _) = fixture(vec![train(true), train(true), road()], 0);
    let e = engine(EngineID::from_base(2));
    new_vehicle_available(s, e);
    assert_eq!(e.flags(), EngineFlags::from_element(EngineFlag::Available));
    assert!(e.company_avail().all());
    let id = EngineID::from_base(2);
    let preview_news = pack_engine_name_d_param(id, EngineNameContext::PreviewNews, 0);
    let [replaced, build] = refresh(VehicleType::VEH_ROAD);
    let event = Call::News(News::ScriptEventNew(ScriptEvent {
        engine: 2,
        ..ScriptEvent::of(ScriptEventType::ET_ENGINE_AVAILABLE)
    }));
    let toolbar = Call::Window(Window::InvalidateWindowData(
        WindowClass::WC_BUILD_TOOLBAR,
        WindowNumber::from_base(i32::from(TransportType::TRANSPORT_ROAD.to_underlying())),
        0,
        false,
    ));
    let close = Call::Window(Window::CloseWindowById(
        WindowClass::WC_ENGINE_PREVIEW,
        WindowNumber::from_base(2),
        true,
        0,
    ));
    assert_eq!(
        calls(),
        [
            replaced.clone(),
            build.clone(),
            event.clone(),
            Call::News(News::News {
                headline: encoded(
                    STR_NEWS_NEW_VEHICLE_NOW_AVAILABLE_WITH_TYPE.base(),
                    &[Param::N(u64::from(CATEGORY.base())), Param::N(preview_news)]
                ),
                r#type: NewsType::NewVehicles,
                style: NewsStyle::Vehicle,
                flags: NewsFlags::default(),
                ref1: NewsReference::Engine(id),
                ref2: NewsReference::None,
                data: None,
                advice_type: crate::news_type::AdviceType::Invalid,
            }),
            toolbar.clone(),
            close.clone(),
        ]
    );
    assert_eq!(preview_news, 0x21_0000_0002);

    // No news item for an engine without news, but the event.
    e.set_flags(EngineFlags::EMPTY);
    set_extra_flag(e, ExtraEngineFlag::NoNews);
    new_vehicle_available(s, e);
    assert_eq!(
        calls(),
        [
            replaced.clone(),
            build.clone(),
            event,
            toolbar.clone(),
            close.clone()
        ]
    );

    // Neither for a road vehicle no company may build, though it has news.
    drop(companies);
    let (companies, s, settings) = fixture(vec![train(true), train(true), road()], 0);
    let e = engine(EngineID::from_base(2));
    settings.vehicle.max_roadveh.set(0);
    new_vehicle_available(s, e);
    assert_eq!(calls(), [replaced, build, toolbar, close]);

    // A wagon becomes available but introduces nothing.
    drop(companies);
    let (_companies, s, _) = fixture(vec![train(true)], 0);
    let e = engine(EngineID::from_base(0));
    new_vehicle_available(s, e);
    assert_eq!(e.flags(), EngineFlags::from_element(EngineFlag::Available));
    assert!(e.company_avail().all());
    assert_eq!(calls(), refresh(VehicleType::VEH_TRAIN));
    finish();
}

/// `e->info.extra_flags.Set(flag)` on a fixture record.
#[allow(unsafe_code, reason = "a store to the fixture's own record")]
fn set_extra_flag(e: EngineRef, flag: ExtraEngineFlag) {
    // SAFETY: The fixture's live record, with no view of it open.
    unsafe {
        (*e.as_ptr().cast_mut()).info.extra_flags |=
            crate::engine_type::ExtraEngineFlags::from_element(flag).base();
    }
}

/// `CheckEngines` warns with the earliest introduction date of the enabled engines that are
/// no wagon, says nothing once one of them is available, and reports none at all for no such
/// engine.
#[test]
#[allow(unsafe_code, reason = "stores to the fixture's own records")]
fn check_engines_reports_the_earliest_introduction_or_none() {
    let mut late = road();
    late.info.base_intro = 300;
    let mut wagon = train(true);
    wagon.info.base_intro = 10;
    let mut early = road();
    early.info.base_intro = 200;
    let mut invalid = road();
    invalid.info.base_intro = 5;
    invalid.info.string_id = STR_NEWGRF_INVALID_ENGINE.base();
    let (_companies, s, _) = fixture(vec![late, wagon, early, invalid], 0);
    let warning = |summary: StringID, detailed: Vec<u8>| {
        Call::News(News::ShowErrorMessage {
            summary_msg: encoded(summary.base(), &[]),
            detailed_msg: detailed,
            wl: WarningLevel::WL_WARNING.to_underlying(),
            x: 0,
            y: 0,
            extra_msg: Vec::new(),
            company: CompanyID::Invalid.base(),
        })
    };
    check_engines(s);
    assert_eq!(
        calls(),
        [warning(
            STR_ERROR_NO_VEHICLES_AVAILABLE_YET,
            encoded(
                STR_ERROR_NO_VEHICLES_AVAILABLE_YET_EXPLANATION.base(),
                &[Param::N(200)]
            )
        )]
    );

    // An available engine ends the check.
    let e = engine(EngineID::from_base(2));
    e.set_flags(EngineFlags::from_element(EngineFlag::Available));
    e.set_company_avail(*CompanyMask::default().set(CompanyID::from_base(3)));
    check_engines(s);
    assert_eq!(calls(), []);

    // With no enabled engine but the wagon, nothing is available at all.
    for index in [EngineID::from_base(0), EngineID::from_base(2)] {
        // SAFETY: The fixture's live record, with no view of it open.
        unsafe {
            (*engine(index).as_ptr().cast_mut()).info.climates = LandscapeTypes::EMPTY.base();
        }
    }
    check_engines(s);
    assert_eq!(
        calls(),
        [warning(
            STR_ERROR_NO_VEHICLES_AVAILABLE_AT_ALL,
            encoded(
                STR_ERROR_NO_VEHICLES_AVAILABLE_AT_ALL_EXPLANATION.base(),
                &[]
            )
        )]
    );
    finish();
}

/// The daily preview offer goes to the company using similar vehicles; its AI event goes only
/// where the type is not disabled for AIs, and the preview window opens only for the local
/// company. A running offer counts down and closes its window when it runs out.
#[test]
#[allow(
    unsafe_code,
    reason = "the fixture's company finances and vehicle record"
)]
fn calendar_engines_daily_offers_by_the_ai_setting_and_the_local_company() {
    set_year_engine_aging_stops_value(CalendarYear::from_base(i32::MAX));
    // Engine 1 is offered to company 1, the only company running trains.
    let (_companies, s, settings) = fixture(vec![train(true), train(false)], 2);
    LOCAL.set(CompanyID::from_base(1));
    let finances = crate::company::CompanyRef::get(CompanyID::from_base(1)).finances();
    write_field!(finances, block_preview, 0);
    write_field!(finances, old_economy[0].performance_history, 10);
    let v = crate::vehicle_base::VehicleRecord::new(ptr::null_mut(), VehicleType::VEH_TRAIN);
    // SAFETY: The fresh record.
    unsafe {
        (*v).owner = CompanyID::from_base(1);
        (*v).engine_type = EngineID::from_base(0);
        (*v).index = crate::vehicle_type::VehicleID::from_base(0);
    }
    VEHICLES.with_borrow_mut(|vs| vs.put(VehicleRef::of(v)));
    let e = engine(EngineID::from_base(1));
    let offer = || {
        e.set_flags(EngineFlags::from_element(EngineFlag::ExclusivePreview));
        e.set_preview_company(CompanyID::Invalid);
        e.set_preview_asked(CompanyMask::default());
        calendar_engines_daily(s);
        assert_eq!(e.preview_company(), CompanyID::from_base(1));
        assert_eq!(e.preview_wait(), 20);
        assert_eq!(
            e.preview_asked(),
            *CompanyMask::default().set(CompanyID::from_base(1))
        );
        calls()
    };
    let event = Call::News(News::ScriptEventNew(ScriptEvent {
        engine: 1,
        ..ScriptEvent::of(ScriptEventType::ET_ENGINE_PREVIEW)
    }));
    let window = Call::ShowEnginePreviewWindow(EngineID::from_base(1));

    assert_eq!(offer(), [event.clone(), window.clone()]);
    settings.ai.ai_disable_veh_train.set(true);
    assert_eq!(offer(), [window]);
    LOCAL.set(CompanyID::from_base(0));
    assert_eq!(offer(), []);
    settings.ai.ai_disable_veh_train.set(false);
    assert_eq!(offer(), [event]);

    // The offer runs out.
    e.set_preview_wait(1);
    calendar_engines_daily(s);
    assert_eq!(e.preview_company(), CompanyID::Invalid);
    assert_eq!(
        calls(),
        [Call::Window(Window::CloseWindowById(
            WindowClass::WC_ENGINE_PREVIEW,
            WindowNumber::from_base(1),
            true,
            0
        ))]
    );
    finish();
}

/// `ClearLastVariant` resets the last display variant of the engines of the removed engine's
/// type that name it, and keeps that of an engine of another type and of one naming another
/// engine.
#[test]
fn clear_last_variant_resets_only_same_type_engines_naming_the_engine() {
    let (_companies, s, _) = fixture(vec![train(false), train(false), road(), train(false)], 0);
    engine(EngineID::from_base(1)).set_display_last_variant(EngineID::from_base(0));
    engine(EngineID::from_base(2)).set_display_last_variant(EngineID::from_base(0));
    engine(EngineID::from_base(3)).set_display_last_variant(EngineID::from_base(2));
    clear_last_variant(s, EngineID::from_base(0), VehicleType::VEH_TRAIN);
    assert_eq!(
        engine(EngineID::from_base(1)).display_last_variant(),
        EngineID::Invalid
    );
    assert_eq!(
        engine(EngineID::from_base(2)).display_last_variant(),
        EngineID::from_base(0)
    );
    assert_eq!(
        engine(EngineID::from_base(3)).display_last_variant(),
        EngineID::from_base(2)
    );
    finish();
}

/// `Engine::IsVariantHidden` walks the parents and tests the last display variant of each,
/// not the parent itself; a spectator sees nothing hidden.
#[test]
fn is_variant_hidden_tests_each_parents_display_variant() {
    // Engine 2's parent is 1, whose parent is 0; engine 1 last displayed engine 3.
    let mut child = train(false);
    child.info.variant_id = EngineID::from_base(1);
    let mut parent = train(false);
    parent.info.variant_id = EngineID::from_base(0);
    let (_companies, s, _) = fixture(vec![train(false), parent, child, train(false)], 0);
    engine(EngineID::from_base(1)).set_display_last_variant(EngineID::from_base(3));
    let c = CompanyID::from_base(1);
    let hide = |id: EngineID, hidden: bool| {
        engine(id).set_company_hidden(*CompanyMask::default().set_to(c, hidden));
    };

    // The display variant of the parent is hidden, the parent is not.
    hide(EngineID::from_base(3), true);
    assert!(is_variant_hidden(
        s.capabilities,
        engine(EngineID::from_base(2)),
        c
    ));
    assert!(!is_variant_hidden(
        s.capabilities,
        engine(EngineID::from_base(2)),
        CompanyID::from_base(2)
    ));

    // The parent is hidden, its display variant is not.
    hide(EngineID::from_base(3), false);
    hide(EngineID::from_base(1), true);
    assert!(!is_variant_hidden(
        s.capabilities,
        engine(EngineID::from_base(2)),
        c
    ));

    // The root parent is its own display variant.
    hide(EngineID::from_base(0), true);
    assert!(is_variant_hidden(
        s.capabilities,
        engine(EngineID::from_base(2)),
        c
    ));

    // A spectator sees nothing hidden, even an engine hidden for every company.
    engine(EngineID::from_base(2)).set_company_hidden(CompanyMask::from_base(CompanyMask::MASK));
    assert!(!is_variant_hidden(
        s.capabilities,
        engine(EngineID::from_base(2)),
        CompanyID::COMPANY_SPECTATOR
    ));
    assert!(is_variant_hidden(
        s.capabilities,
        engine(EngineID::from_base(2)),
        c
    ));
    finish();
}

/// `Engine::IsEnabled`: an engine with the invalid name is disabled in its own
/// climate; any other is enabled in its climates.
#[test]
fn is_enabled_tests_the_name_and_the_climate() {
    let mut e = road();
    e.info.string_id = STR_NEWGRF_INVALID_ENGINE.base();
    assert!(!is_enabled(EngineRef::of(&raw const e)));
    let (_companies, _, settings) = fixture(vec![road()], 0);
    finish();
    let e = engine(EngineID::from_base(0));
    assert!(is_enabled(e));
    settings.game_creation.landscape.set(LandscapeType::Arctic);
    assert!(!is_enabled(e));
}

/// `CmdEngineCtrl` by the deity gives a company the types of the engine it allows, and takes
/// them back with the engine; a test run changes nothing, nor does another company's engine.
/// A year after its introduction `CalendarEnginesMonthlyLoop` gives each engine and its types
/// to every company.
#[test]
fn a_company_s_types_follow_its_engines() {
    set_year_engine_aging_stops_value(CalendarYear::from_base(i32::MAX));
    let mut rail = train(false);
    rail.vehicle_info.rail.railtypes = 1 << 5;
    let mut road = road();
    road.vehicle_info = records::VehicleInfo {
        road: records::RoadVehicleInfo {
            roadtype: 7,
            capacity: 1,
            ..records::RoadVehicleInfo::default()
        },
    };
    let today = calendar_date();
    rail.intro_date = (today + 365).base();
    road.intro_date = rail.intro_date;
    let (_companies, s, _) = fixture(vec![rail, road], 2);
    let types = |id| {
        let c = CompanyRef::get(CompanyID::from_base(id));
        (c.avail_railtypes().base(), c.avail_roadtypes().base())
    };
    let control = |engine, allow, flags| {
        let mut cost = crate::command_type::CommandCost::new();
        cmd_engine_ctrl(
            s,
            &mut cost,
            flags,
            CmdEngineCtrl {
                engine_id: EngineID::from_base(engine),
                company_id: CompanyID::from_base(1),
                allow,
            },
        );
        assert!(cost.succeeded());
    };
    let execute = DoCommandFlags::from_element(DoCommandFlag::Execute);
    for engine in [0, 1] {
        control(engine, true, DoCommandFlags::EMPTY);
    }
    assert_eq!(types(1), (0, 0));
    control(0, true, execute);
    assert_eq!(types(1), (1 << 5, 0));
    control(1, true, execute);
    assert_eq!(types(1), (1 << 5, 1 << 7));
    control(0, false, execute);
    assert_eq!(types(1), (0, 1 << 7));
    control(1, false, execute);
    assert_eq!((types(0), types(1)), ((0, 0), (0, 0)));

    calendar_engines_monthly_loop(s);
    assert_eq!(types(1), (0, 0));
    for id in [0, 1] {
        engine(EngineID::from_base(id)).set_intro_date(today - 365);
    }
    calendar_engines_monthly_loop(s);
    for id in [0, 1] {
        assert!(engine(EngineID::from_base(id)).company_avail().all());
        assert_eq!(types(u8::try_from(id).unwrap()), (1 << 5, 1 << 7));
    }
    finish();
}

/// `StartupOneEngine`'s phase-2 duration (`src/engine.cpp:780`) keeps the full `Calendar::Year`
/// domain beyond byte-sized `NewGRF` inputs (year 511 -> `511 * 12 - 96 = 6036 > 5000`) and
/// clamps negative results to 0.
#[test]
fn phase_2_duration_preserves_calendar_year_domain() {
    assert_eq!(phase_2_duration(0, CalendarYear::from_base(511)), 6036);
    assert_eq!(
        phase_2_duration(0xF << 5, CalendarYear::from_base(511)),
        6051
    );
    assert_eq!(phase_2_duration(0, CalendarYear::from_base(0)), 0);
    assert_eq!(phase_2_duration(0, CalendarYear::from_base(7)), 0);
    assert_eq!(phase_2_duration(0x5 << 5, CalendarYear::from_base(8)), 5);
}
