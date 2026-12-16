/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The bodies of `engine.cpp` whose effects no scenario compares: windows, news, AI events and
//! GUI state are not in a scenario's state. Each test runs a body over fixture tables and
//! records the window, news, script event and GUI calls in one ordered list.
use super::*;
use crate::company::Finances;
use crate::landscape_type::{LandscapeType, LandscapeTypes};
use crate::news_func::testing::{Effect as News, Param, encoded};
use crate::rail_type::RailType;
use crate::road_type::RoadTypeLabel;
use crate::script_event::ScriptEventType;
use crate::window_func::testing::Effect as Window;
use std::cell::{Cell, RefCell};
use std::ptr;

/// One observable call, in the order the body made it.
#[derive(Clone, Debug, PartialEq)]
enum Call {
    Window(Window),
    News(News),
    AddRemoveEngineFromAutoreplaceAndBuildWindows(VehicleType),
    ShowEnginePreviewWindow(EngineID),
    GetEngineCategoryName(EngineID),
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    static ENGINES: RefCell<Vec<*mut Lifecycle>> = const { RefCell::new(Vec::new()) };
    static COMPANIES: Cell<u32> = const { Cell::new(0) };
    static VEHICLES: RefCell<Vec<VehicleRef>> = const { RefCell::new(Vec::new()) };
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

/// The settings the bodies read, each a cell the catalog points at.
struct Settings {
    climate: Cell<u8>,
    max_trains: Cell<u16>,
    max_roadveh: Cell<u16>,
    max_ships: Cell<u16>,
    max_aircraft: Cell<u16>,
    ai_disable_veh_train: Cell<bool>,
    ai_disable_veh_roadveh: Cell<bool>,
    ai_disable_veh_ship: Cell<bool>,
    ai_disable_veh_aircraft: Cell<bool>,
    never_expire_vehicles: Cell<bool>,
}

/// The fixture engine `id`.
fn engine(id: EngineID) -> EngineRef {
    EngineRef::of(ENGINES.with(|e| e.borrow()[usize::from(id.base())]))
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

extern "C" fn engine_by_id(id: u16) -> *const Lifecycle {
    ENGINES.with(|e| {
        e.borrow()
            .get(usize::from(id))
            .map_or(ptr::null(), |&e| e.cast_const())
    })
}
extern "C" fn engine_id(record: *const Lifecycle) -> u16 {
    ENGINES.with(|e| {
        let index = e.borrow().iter().position(|&r| ptr::eq(r, record)).unwrap();
        u16::try_from(index).unwrap()
    })
}
extern "C" fn engine_next(from: u32) -> *const Lifecycle {
    engine_by_id(u16::try_from(from).unwrap_or(u16::MAX))
}
extern "C" fn local_company() -> u8 {
    LOCAL.get().base()
}
extern "C" fn vehicle_next(from: u32) -> Option<VehicleRef> {
    VEHICLES.with(|v| v.borrow().get(from as usize).copied())
}
extern "C" fn vehicle_id(v: *mut crate::vehicle_base::VehicleRecord) -> u32 {
    VEHICLES.with(|vs| {
        let index = vs
            .borrow()
            .iter()
            .position(|r| ptr::eq(r.0.as_ptr(), v))
            .unwrap();
        u32::try_from(index).unwrap()
    })
}
extern "C" fn vehicle_cargo(_: *mut crate::vehicle_base::VehicleRecord) -> u8 {
    0
}
extern "C" fn vehicle_engine(_: VehicleRef) -> EngineRef {
    engine(EngineID::from_base(0))
}
extern "C" fn vehicle_resolver() -> *const crate::newgrf_vehicle::Services {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static TABLE: &'static crate::newgrf_vehicle::Services = {
            let mut table = crate::newgrf_vehicle::TEST_TABLE;
            table.index = vehicle_id;
            table.cargo_type = vehicle_cargo;
            Box::leak(Box::new(table))
        };
    }
    TABLE.with(|t| ptr::from_ref(*t))
}
extern "C" fn no_rail_type_info(_: RailType) -> *const crate::rail::RailTypeInfo {
    ptr::null()
}
extern "C" fn no_rail_label(_: *const crate::rail::RailTypeInfo) -> u32 {
    0
}
extern "C" fn no_road_info(_: RoadType) -> *const crate::road::RoadTypeInfo {
    ptr::null()
}
extern "C" fn no_road_label(_: *const crate::road::RoadTypeInfo) -> RoadTypeLabel {
    RoadTypeLabel::from_base(0)
}
extern "C" fn next_company(from: u32) -> *mut OpenTTDCompany {
    if from < COMPANIES.get() {
        crate::news_func::testing::company(u8::try_from(from).unwrap())
    } else {
        ptr::null_mut()
    }
}
extern "C" fn company_index(c: *mut OpenTTDCompany) -> CompanyID {
    CompanyID::from_base(u8::try_from(c.addr() - 1).unwrap())
}
/// Each fixture company's zeroed finance record, allocated on first use and kept for the
/// test thread.
#[allow(unsafe_code, reason = "the fixture's zeroed finance records")]
extern "C" fn company_finances(c: *mut OpenTTDCompany) -> *mut Finances {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static FINANCES: RefCell<Vec<*mut Finances>> = const { RefCell::new(Vec::new()) };
    }
    let index = usize::from(company_index(c).base());
    FINANCES.with(|f| {
        let mut f = f.borrow_mut();
        while f.len() <= index {
            // SAFETY: `Finances` holds only integers and integer records.
            let finances: Box<Finances> = Box::new(unsafe { std::mem::zeroed() });
            f.push(Box::into_raw(finances));
        }
        f[index]
    })
}
extern "C" fn company_get(id: CompanyID) -> *mut OpenTTDCompany {
    crate::news_func::testing::company(id.base())
}
extern "C" fn rail_types(_: *mut OpenTTDCompany) -> RailTypes {
    RailTypes::EMPTY
}
extern "C" fn road_types(_: *mut OpenTTDCompany) -> crate::road_type::RoadTypes {
    crate::road_type::RoadTypes::EMPTY
}
extern "C" fn set_rail_types(_: *mut OpenTTDCompany, _: RailTypes) {}
extern "C" fn set_road_types(_: *mut OpenTTDCompany, _: crate::road_type::RoadTypes) {}
extern "C" fn add_remove(r#type: VehicleType) {
    push(Call::AddRemoveEngineFromAutoreplaceAndBuildWindows(r#type));
}
extern "C" fn show_preview(engine: EngineID) {
    push(Call::ShowEnginePreviewWindow(engine));
}
/// The fixture's engine category name.
const CATEGORY: StringID = StringID::from_base(0x1234);
extern "C" fn category_name(engine: EngineID) -> StringID {
    push(Call::GetEngineCategoryName(engine));
    CATEGORY
}

/// The engine table over `engines`, the fixture's settings in the temperate climate,
/// `companies` companies and no vehicles; the window and news recorders observed in order.
fn fixture(engines: Vec<Lifecycle>, companies: u32) -> (&'static Services, &'static Settings) {
    crate::window_func::testing::take();
    crate::news_func::testing::take();
    crate::window_func::testing::observe(Some(on_window));
    crate::news_func::testing::observe(Some(on_news));
    calls();
    ENGINES.with(|e| {
        *e.borrow_mut() = engines
            .into_iter()
            .map(|r| Box::into_raw(Box::new(r)))
            .collect();
    });
    COMPANIES.set(companies);
    VEHICLES.with(|v| v.borrow_mut().clear());
    LOCAL.set(CompanyID::from_base(0));
    let values: &'static Settings = Box::leak(Box::new(Settings {
        climate: Cell::new(LandscapeType::Temperate.to_underlying()),
        max_trains: Cell::new(500),
        max_roadveh: Cell::new(500),
        max_ships: Cell::new(300),
        max_aircraft: Cell::new(200),
        ai_disable_veh_train: Cell::new(false),
        ai_disable_veh_roadveh: Cell::new(false),
        ai_disable_veh_ship: Cell::new(false),
        ai_disable_veh_aircraft: Cell::new(false),
        never_expire_vehicles: Cell::new(false),
    }));
    let settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
        landscape: values.climate.as_ptr(),
        max_trains: values.max_trains.as_ptr(),
        max_roadveh: values.max_roadveh.as_ptr(),
        max_ships: values.max_ships.as_ptr(),
        max_aircraft: values.max_aircraft.as_ptr(),
        ai_disable_veh_train: values.ai_disable_veh_train.as_ptr(),
        ai_disable_veh_roadveh: values.ai_disable_veh_roadveh.as_ptr(),
        ai_disable_veh_ship: values.ai_disable_veh_ship.as_ptr(),
        ai_disable_veh_aircraft: values.ai_disable_veh_aircraft.as_ptr(),
        never_expire_vehicles: values.never_expire_vehicles.as_ptr(),
        ..crate::settings_type::SettingAddresses::NULL
    }));
    let shared: &'static crate::services::Services =
        Box::leak(Box::new(crate::services::Services {
            settings,
            local_company,
            vehicle_next,
            rail_type_info: no_rail_type_info,
            rail_type_label: no_rail_label,
            ..crate::test_tables::SHARED
        }));
    let vehicles = Box::leak(Box::new(crate::vehicle::VehicleServices {
        newgrf: vehicle_resolver,
        engine: vehicle_engine,
        ..crate::test_tables::VEHICLE
    }));
    let mut capabilities = crate::engine_capabilities::TEST_TABLE;
    capabilities.vehicles = vehicles;
    capabilities.engine = engine_by_id;
    capabilities.engine_if_valid = engine_by_id;
    capabilities.id = engine_id;
    capabilities.next = engine_next;
    capabilities.shared = shared;
    let capabilities = Box::leak(Box::new(capabilities));
    let identity = Box::leak(Box::new(crate::company_identity::Services {
        capabilities,
        shared,
        company: company_get,
        finances: company_finances,
        index: company_index,
        next_company,
        ..crate::test_tables::COMPANY_IDENTITY
    }));
    let types = Box::leak(Box::new(crate::type_availability::Services {
        avail_railtypes: rail_types,
        avail_roadtypes: road_types,
        capabilities,
        identity,
        road_info: no_road_info,
        road_label: no_road_label,
        shared,
        ..crate::test_tables::TYPE_AVAILABILITY
    }));
    let company = Box::leak(Box::new(crate::company::Services {
        identity,
        shared,
        set_avail_railtypes: set_rail_types,
        set_avail_roadtypes: set_road_types,
        ..crate::test_tables::COMPANY
    }));
    let s = Box::leak(Box::new(Services {
        add_remove_engine_from_autoreplace_and_build_windows: add_remove,
        capabilities,
        company,
        get_engine_category_name: category_name,
        shared,
        show_engine_preview_window: show_preview,
        types,
        ..crate::test_tables::ENGINE
    }));
    (s, values)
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
    let (s, _) = fixture(vec![train(true), train(true), road()], 0);
    let e = engine(EngineID::from_base(2));
    new_vehicle_available(s, e);
    assert_eq!(e.flags(), EngineFlags::from_element(EngineFlag::Available));
    assert!(e.company_avail().all());
    let id = EngineID::from_base(2);
    let preview_news = pack_engine_name_d_param(id, EngineNameContext::PreviewNews, 0);
    let refresh = Call::AddRemoveEngineFromAutoreplaceAndBuildWindows(VehicleType::VEH_ROAD);
    let event = Call::News(News::AiBroadcastNewEvent(
        ScriptEvent {
            engine: 2,
            ..ScriptEvent::of(ScriptEventType::ET_ENGINE_AVAILABLE)
        },
        CompanyID::Invalid.base(),
    ));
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
            refresh.clone(),
            event.clone(),
            Call::GetEngineCategoryName(id),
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
        [refresh.clone(), event, toolbar.clone(), close.clone()]
    );

    // Neither for a road vehicle no company may build, though it has news.
    let (s, settings) = fixture(vec![train(true), train(true), road()], 0);
    let e = engine(EngineID::from_base(2));
    settings.max_roadveh.set(0);
    new_vehicle_available(s, e);
    assert_eq!(calls(), [refresh, toolbar, close]);

    // A wagon becomes available but introduces nothing.
    let (s, _) = fixture(vec![train(true)], 0);
    let e = engine(EngineID::from_base(0));
    new_vehicle_available(s, e);
    assert_eq!(e.flags(), EngineFlags::from_element(EngineFlag::Available));
    assert!(e.company_avail().all());
    assert_eq!(
        calls(),
        [Call::AddRemoveEngineFromAutoreplaceAndBuildWindows(
            VehicleType::VEH_TRAIN
        )]
    );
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
    let (s, _) = fixture(vec![late, wagon, early, invalid], 0);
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
    let (s, settings) = fixture(vec![train(true), train(false)], 2);
    LOCAL.set(CompanyID::from_base(1));
    let finances = company_finances(company_get(CompanyID::from_base(1)));
    write_field!(finances, block_preview, 0);
    write_field!(finances, old_economy[0].performance_history, 10);
    let v = crate::vehicle_base::VehicleRecord::new(ptr::null_mut(), VehicleType::VEH_TRAIN);
    // SAFETY: The fresh record.
    unsafe {
        (*v).owner = CompanyID::from_base(1);
    }
    VEHICLES.with(|vs| vs.borrow_mut().push(VehicleRef::of(v)));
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
    let event = Call::News(News::AiNewEvent(
        1,
        ScriptEvent {
            engine: 1,
            ..ScriptEvent::of(ScriptEventType::ET_ENGINE_PREVIEW)
        },
    ));
    let window = Call::ShowEnginePreviewWindow(EngineID::from_base(1));

    assert_eq!(offer(), [event.clone(), window.clone()]);
    settings.ai_disable_veh_train.set(true);
    assert_eq!(offer(), [window]);
    LOCAL.set(CompanyID::from_base(0));
    assert_eq!(offer(), []);
    settings.ai_disable_veh_train.set(false);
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
    let (s, _) = fixture(vec![train(false), train(false), road(), train(false)], 0);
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
    let (s, _) = fixture(vec![train(false), parent, child, train(false)], 0);
    engine(EngineID::from_base(1)).set_display_last_variant(EngineID::from_base(3));
    let c = CompanyID::from_base(1);
    let hide = |id: EngineID, hidden: bool| {
        engine(id).set_company_hidden(*CompanyMask::default().set_to(c, hidden));
    };

    // The display variant of the parent is hidden, the parent is not.
    hide(EngineID::from_base(3), true);
    assert!(is_variant_hidden(s, engine(EngineID::from_base(2)), c));
    assert!(!is_variant_hidden(
        s,
        engine(EngineID::from_base(2)),
        CompanyID::from_base(2)
    ));

    // The parent is hidden, its display variant is not.
    hide(EngineID::from_base(3), false);
    hide(EngineID::from_base(1), true);
    assert!(!is_variant_hidden(s, engine(EngineID::from_base(2)), c));

    // The root parent is its own display variant.
    hide(EngineID::from_base(0), true);
    assert!(is_variant_hidden(s, engine(EngineID::from_base(2)), c));

    // A spectator sees nothing hidden, even an engine hidden for every company.
    engine(EngineID::from_base(2)).set_company_hidden(CompanyMask::from_base(CompanyMask::MASK));
    assert!(!is_variant_hidden(
        s,
        engine(EngineID::from_base(2)),
        CompanyID::COMPANY_SPECTATOR
    ));
    assert!(is_variant_hidden(s, engine(EngineID::from_base(2)), c));
    finish();
}
