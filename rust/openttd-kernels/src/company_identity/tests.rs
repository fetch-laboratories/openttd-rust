/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The identity bodies' calls in order, over recording company records and the recording
//! window, news and event services. Companies are handles carrying their index; every
//! observed call pushes one line to the thread's trace, so an order across services is one
//! trace. Expectations follow `company_cmd.cpp`.
use super::*;
use crate::company_func::set_current_company;
use crate::news_func::testing::Effect as News;
use crate::news_func::testing::{Param, encoded};
use crate::services::CommandCost;
use crate::test_tables::{COMMANDS, COMPANY_IDENTITY, SHARED};
use crate::town::record::fixture::TestTowns;
use crate::vehicle_base::VehicleRecord;
use crate::window_func::testing::Effect as Window;
use std::cell::{Cell, RefCell};

/// One company's native members.
struct Record {
    colour: Colours,
    is_ai: bool,
    last_build_coordinate: TileIndex,
    livery: [Livery; LiveryScheme::LS_END.to_underlying() as usize],
    name: Vec<u8>,
    name_1: StringID,
    name_2: u32,
    president_name: Vec<u8>,
    president_name_1: StringID,
    president_name_2: u32,
}
impl Record {
    fn new(colour: Colours) -> Self {
        Self {
            colour,
            is_ai: false,
            last_build_coordinate: TileIndex::from_base(0),
            livery: [Livery::default(); LiveryScheme::LS_END.to_underlying() as usize],
            name: Vec::new(),
            name_1: STR_SV_UNNAMED,
            name_2: 0,
            president_name: Vec::new(),
            president_name_1: StringID::from_base(0),
            president_name_2: 0,
        }
    }
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static TRACE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The vehicle whose colour map the fixture's pool walk resets.
    static COLOURED: Cell<Option<crate::vehicle::VehicleRef>> = const { Cell::new(None) };
    static VEHICLES: RefCell<Vec<VehicleRef>> = const { RefCell::new(Vec::new()) };
    static VEHICLE_POOL: RefCell<crate::test_kit::TestVehicles> =
        RefCell::new(crate::test_kit::TestVehicles::new());
}

fn trace(line: impl Into<String>) {
    TRACE.with(|t| t.borrow_mut().push(line.into()));
}
/// Company `id`'s record.
fn record(id: u8) -> CompanyRef {
    CompanyRef::get(CompanyID::from_base(id))
}
/// The bytes of a record's name span.
fn bytes(span: ByteSpan) -> Vec<u8> {
    // SAFETY: The span of a live record's name, copied at once.
    unsafe { span.bytes() }.to_vec()
}
fn text(bytes: &[u8]) -> std::string::String {
    std::string::String::from_utf8_lossy(bytes).into_owned()
}
use crate::gfx_func::testing::{take_whole_screen_dirty, watch_screen};
use crate::test_kit::leak;

/// The colour map the fixture's vehicle holds until `ResetVehicleColourMap`.
const COLOURED_MAP: crate::gfx_type::PaletteID = 0x305;
/// Whether `ResetVehicleColourMap` ran on the fixture's vehicle.
#[expect(unsafe_code, reason = "reads the fixture's live vehicle record")]
fn colour_map_was_reset() -> bool {
    let vehicle = COLOURED.get().expect("the fixture's vehicle");
    // SAFETY: The fixture's vehicle lives for the test process.
    unsafe { (*vehicle.0.as_ptr()).colourmap == crate::sprites::PAL_NONE }
}
/// The fixture's `CommandCost`: success and the error message.
#[derive(Clone, Copy)]
struct FixtureCost {
    ok: bool,
    message: u32,
}
fn fixture_cost(cost: *const CommandCost) -> *mut FixtureCost {
    cost.cast::<FixtureCost>().cast_mut()
}
unsafe extern "C" fn construct(
    storage: *mut crate::services::CommandCostStorage,
) -> *mut CommandCost {
    let cost = storage.cast::<FixtureCost>();
    // SAFETY: The storage is the command's own aligned stack capacity.
    unsafe {
        cost.write(FixtureCost {
            ok: true,
            message: 0,
        });
    }
    cost.cast()
}
unsafe extern "C" fn destroy(_: *mut CommandCost) {}
extern "C" fn zero(cost: *mut CommandCost) {
    // SAFETY: A live fixture cost.
    unsafe { (*fixture_cost(cost)).ok = true };
}
extern "C" fn error(cost: *mut CommandCost, message: u32) {
    // SAFETY: A live fixture cost.
    unsafe {
        *fixture_cost(cost) = FixtureCost { ok: false, message };
    }
}
extern "C" fn success(cost: *const CommandCost) -> bool {
    // SAFETY: A live fixture cost.
    unsafe { (*fixture_cost(cost)).ok }
}
extern "C" fn money(_: *const CommandCost) -> i64 {
    0
}

/// Record each window and news call in the trace as it is made.
fn window(effect: &Window) {
    trace(match *effect {
        Window::InvalidateWindowData(cls, number, data, gui_scope) => format!(
            "InvalidateWindowData {} {} {data} {gui_scope}",
            cls.to_underlying(),
            number.base()
        ),
        Window::InvalidateWindowClassesData(cls, data, gui_scope) => {
            format!(
                "InvalidateWindowClassesData {} {data} {gui_scope}",
                cls.to_underlying()
            )
        }
        ref effect => panic!("unexpected window call {effect:?}"),
    });
}
fn news(effect: &News) {
    trace(match effect {
        News::ScriptEventNewText(event, name) => format!(
            "Event {} {} {}",
            event.r#type.to_underlying(),
            event.company,
            text(name)
        ),
        News::News { .. } => "AddNewsItem".to_owned(),
        effect => panic!("unexpected news call {effect:?}"),
    });
}

/// The identity table over `companies`, with `current` the current company.
fn services(
    companies: Vec<Record>,
    current: u8,
) -> (crate::test_kit::TestCompanies, &'static Services) {
    crate::language::testing::install_strings(&[
        crate::language::testing::numbers(STR_COMPANY_NAME, 1),
        crate::language::testing::numbers(STR_PRESIDENT_NAME, 1),
        crate::language::testing::numbers(crate::table::strings::STR_PRESIDENT_NAME_MANAGER, 1),
    ]);
    crate::news_func::testing::take();
    crate::window_func::testing::take();
    crate::news_func::testing::observe(Some(news));
    crate::window_func::testing::observe(Some(window));
    let mut pool = crate::test_kit::TestCompanies::new();
    for (index, r) in companies.into_iter().enumerate() {
        pool.add(CompanyID::from_base(u8::try_from(index).unwrap()), |c| {
            c.colour = r.colour;
            c.is_ai = r.is_ai;
            c.last_build_coordinate = r.last_build_coordinate;
            c.livery = r.livery;
            c.name = crate::industrytype::NativeVec::from_vec(r.name);
            c.name_1 = r.name_1;
            c.name_2 = r.name_2;
            c.president_name = crate::industrytype::NativeVec::from_vec(r.president_name);
            c.president_name_1 = r.president_name_1;
            c.president_name_2 = r.president_name_2;
        });
    }
    TRACE.with(|t| t.borrow_mut().clear());
    set_current_company(CompanyID::from_base(current));
    let mut shared = SHARED;
    watch_screen();
    shared.vehicle_pool = VEHICLE_POOL.with_borrow(crate::test_kit::TestVehicles::slot);
    shared.map = crate::map_func::fixture::statics();
    shared.station_commands = station_commands;
    let shared = leak(shared);
    let mut costs = crate::test_tables::COMMAND_COSTS;
    costs.construct = construct;
    costs.destroy = destroy;
    costs.zero = zero;
    costs.error = error;
    costs.success = success;
    costs.money = money;
    let mut commands = COMMANDS;
    commands.shared = shared;
    commands.cost = leak(costs);
    commands.company = company_table;
    let commands = leak(commands);
    STATION_COMMANDS.set(leak(crate::station_cmd::CommandServicesTable {
        command: commands,
        ..crate::test_tables::STATION_COMMANDS
    }));
    let (fleet, vehicle) = crate::test_tables::groups_over_one_vehicle(COLOURED_MAP);
    COLOURED.set(Some(vehicle));
    let mut groups = crate::fleet::GroupServices { ..*fleet };
    groups.shared = shared;
    let mut s = COMPANY_IDENTITY;
    s.shared = shared;
    s.commands = commands;
    s.groups = leak(groups);
    s.capabilities = capabilities(shared);
    s.objects = object_services;
    let s = leak(s);
    IDENTITY.set(s);
    (pool, s)
}
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The fixture's station command table, which names its command table.
    static STATION_COMMANDS: Cell<*const crate::station_cmd::CommandServicesTable> =
        const { Cell::new(std::ptr::null()) };
    /// The fixture's identity table, which its company table names.
    static IDENTITY: Cell<*const Services> = const { Cell::new(std::ptr::null()) };
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    STATION_COMMANDS.get()
}
/// The company table the group bodies reach through the command table: its identity table.
extern "C" fn company_table() -> *const crate::company::Services {
    // SAFETY: `services` leaks the identity table before any body runs.
    let identity = unsafe { &*IDENTITY.get() };
    leak(crate::company::Services {
        identity,
        ..crate::test_tables::COMPANY
    })
}
fn take_trace() -> Vec<std::string::String> {
    TRACE.with(|t| std::mem::take(&mut *t.borrow_mut()))
}
/// End the recorders' observation; return the recorded news effects.
fn finish() -> Vec<News> {
    crate::news_func::testing::observe(None);
    crate::window_func::testing::observe(None);
    crate::window_func::testing::take();
    crate::news_func::testing::take()
}

/// Run `command` as `CommandHelper::Do` runs it at the top level, executing.
fn run(s: &Services, command: impl Fn(Cost<'_>, DoCommandFlags)) -> FixtureCost {
    // SAFETY: The result lives on this stack for the synchronous command.
    unsafe {
        crate::command::with_cost(s.commands.cost, |out| {
            crate::command::command_do(
                s.commands,
                out,
                crate::tile_type::TileIndex::from_base(0),
                crate::command_type::DoCommandFlags::from_element(DoCommandFlag::Execute),
                |flags| command(out, flags),
            );
            *fixture_cost(out.0)
        })
    }
}

/// `CmdRenamePresident` for a company with `name_1 == STR_SV_UNNAMED` and no name: the
/// president store, the nested `CMD_RENAME_COMPANY` of the text and " Transport" with its
/// own effects, then the company window classes, the screen and the rendered `STR_PRESIDENT_NAME` in both renamed events.
#[test]
fn rename_president_renames_an_unnamed_company() {
    let mut other = Record::new(Colours::COLOUR_RED);
    other.president_name = b"Bob".to_vec();
    let (_pool, s) = services(vec![Record::new(Colours::COLOUR_BLUE), other], 0);
    let result = run(s, |out, flags| {
        cmd_rename_president(s, out, flags, CmdRenamePresident { text: b"Alice" });
    });
    assert!(result.ok);
    let company = STR_COMPANY_NAME.base();
    let president = STR_PRESIDENT_NAME.base();
    assert!(take_whole_screen_dirty());
    assert_eq!(
        take_trace(),
        [
            format!("Event 33 0 S{company}:0"),
            format!("Event 33 0 S{company}:0"),
            format!(
                "InvalidateWindowClassesData {} 1 false",
                WindowClass::WC_COMPANY.to_underlying()
            ),
            format!("Event 34 0 S{president}:0"),
            format!("Event 34 0 S{president}:0"),
        ]
    );
    assert_eq!(bytes(record(0).president_name()), b"Alice");
    assert_eq!(bytes(record(0).name()), b"Alice Transport");
    finish();
}

/// An empty text resets the president's name and starts no nested rename; a taken name
/// fails with `STR_ERROR_NAME_MUST_BE_UNIQUE` before any effect.
#[test]
fn rename_president_resets_and_refuses_a_taken_name() {
    let mut other = Record::new(Colours::COLOUR_RED);
    other.president_name = b"Bob".to_vec();
    let (_pool, s) = services(vec![Record::new(Colours::COLOUR_BLUE), other], 0);
    let result = run(s, |out, flags| {
        cmd_rename_president(s, out, flags, CmdRenamePresident { text: b"" });
    });
    assert!(result.ok);
    let president = STR_PRESIDENT_NAME.base();
    assert!(take_whole_screen_dirty());
    assert_eq!(
        take_trace(),
        [
            format!(
                "InvalidateWindowClassesData {} 1 false",
                WindowClass::WC_COMPANY.to_underlying()
            ),
            format!("Event 34 0 S{president}:0"),
            format!("Event 34 0 S{president}:0"),
        ]
    );
    let result = run(s, |out, flags| {
        cmd_rename_president(s, out, flags, CmdRenamePresident { text: b"Bob" });
    });
    assert!(!result.ok);
    assert_eq!(result.message, STR_ERROR_NAME_MUST_BE_UNIQUE.base());
    assert!(!take_whole_screen_dirty());
    assert_eq!(take_trace(), Vec::<std::string::String>::new());
    finish();
}

/// The vehicles' cache bits, in index order.
fn cache_bits() -> String {
    VEHICLES.with(|v| {
        v.borrow()
            .iter()
            // SAFETY: The fixture's live records; each read copies one field.
            .map(|v| unsafe { (*v.grf_cache()).cache_valid }.to_string())
            .collect::<Vec<_>>()
            .join(" ")
    })
}
fn newgrf() -> *const crate::newgrf_vehicle::Services {
    leak(crate::newgrf_vehicle::TEST_TABLE)
}
fn capabilities(
    shared: &'static crate::services::Services,
) -> &'static crate::engine_capabilities::Services {
    let mut vehicles = crate::test_tables::VEHICLE;
    vehicles.newgrf = newgrf();
    let mut capabilities = crate::engine_capabilities::test_table_with_shared(shared);
    capabilities.vehicles = leak(vehicles);
    leak(capabilities)
}
extern "C" fn object_services() -> *const crate::objects::ObjectServices {
    let mut objects = crate::test_tables::OBJECTS;
    let mut shared = SHARED;
    shared.map = crate::map_func::fixture::statics();
    objects.shared = leak(shared);
    leak(objects)
}
/// Every `NewGRFCache` variable valid: `(1 << NCVV_END) - 1`.
const ALL_VALID: u8 =
    (1 << crate::vehicle_base::NewGRFCacheValidValues::NCVV_END.to_underlying()) - 1;
/// Fixture vehicles with the given owners, each with a fully valid `NewGRF` cache.
fn vehicles(owners: &[CompanyID]) {
    let records: Vec<VehicleRef> = owners
        .iter()
        .enumerate()
        .map(|(index, &owner)| {
            let record = crate::vehicle_base::VehicleRecord::new(
                std::ptr::null_mut(),
                crate::vehicle_type::VehicleType::VEH_TRAIN,
            );
            // SAFETY: The fixture's own new record.
            unsafe {
                (*record).index = crate::vehicle_base::pool_id(index);
                (*record).owner = owner;
                (*record).grf_cache.cache_valid = ALL_VALID;
            }
            VehicleRef(std::ptr::NonNull::new(record.cast()).unwrap())
        })
        .collect();
    VEHICLE_POOL.with_borrow_mut(|pool| {
        pool.clear();
        for &v in &records {
            pool.put(v);
        }
    });
    VEHICLES.with(|v| *v.borrow_mut() = records);
}

/// A map with owned land of companies 0 and 1, which are objects 0 and 1 of colour 0xEE.
fn owned_land() -> (
    crate::map_func::fixture::TestMap,
    crate::object_base::fixture::TestObjects,
) {
    let mut map = crate::map_func::fixture::TestMap::new(6, 6);
    let objects = crate::object_base::fixture::TestObjects::new();
    for index in [0_u8, 1] {
        let tile = crate::tile_type::TileIndex::from_base(65 + u32::from(index));
        map.set_tile_type(tile, crate::tile_type::TileType::MP_OBJECT);
        map.set_m2(tile, u16::from(index));
        map.with_world(|w| w.set_tile_owner(tile, CompanyID::from_base(index)));
        objects.add(|o| {
            o.r#type = crate::object_type::ObjectType::OBJECT_OWNED_LAND;
            o.location = crate::tilearea::TileArea::new(tile, 1, 1);
            o.colour = 0xEE;
        });
    }
    (map, objects)
}

/// `CmdSetCompanyColour` of the default scheme's primary colour: the company colour and its
/// cache, `ResetVehicleColourMap`, the screen, the six graph windows with
/// number and data 0, `BuildOwnerLegend` and `WC_SMALLMAP` with data 1, in the original's
/// order; and only the current company's vehicles lose their cache.
#[test]
fn set_company_colour_invalidates_in_order() {
    let (_pool, s) = services(
        vec![
            Record::new(Colours::COLOUR_BLUE),
            Record::new(Colours::COLOUR_RED),
        ],
        1,
    );
    vehicles(&[
        CompanyID::from_base(0),
        CompanyID::from_base(1),
        CompanyID::from_base(1),
    ]);
    let _objects = owned_land();
    let saved = crate::company_identity::openttd_rust_company_colours().wrapping_add(1);
    // SAFETY: The process-wide colour cache, which the process's one test reaches; restored below.
    let earlier = unsafe { saved.read() };
    let result = run(s, |out, flags| {
        cmd_set_company_colour(
            s,
            out,
            flags,
            CmdSetCompanyColour {
                scheme: LiveryScheme::LS_DEFAULT,
                primary: true,
                colour: Colours::COLOUR_GREEN,
            },
        );
    });
    assert!(result.ok);
    // SAFETY: As above.
    assert_eq!(
        unsafe { saved.read() },
        Colours::COLOUR_GREEN.to_underlying()
    );
    // SAFETY: As above.
    unsafe { saved.write(earlier) };
    let graph =
        |cls: WindowClass| format!("InvalidateWindowData {} 0 0 false", cls.to_underlying());
    assert!(colour_map_was_reset());
    assert!(take_whole_screen_dirty());
    assert_eq!(
        take_trace(),
        [
            graph(WindowClass::WC_INCOME_GRAPH),
            graph(WindowClass::WC_OPERATING_PROFIT),
            graph(WindowClass::WC_DELIVERED_CARGO),
            graph(WindowClass::WC_PERFORMANCE_HISTORY),
            graph(WindowClass::WC_COMPANY_VALUE),
            graph(WindowClass::WC_LINKGRAPH_LEGEND),
            format!(
                "InvalidateWindowData {} 0 1 false",
                WindowClass::WC_SMALLMAP.to_underlying()
            ),
        ]
    );
    let light =
        |c| crate::palette::get_colour_gradient(c, crate::palette_func::ColourShade::SHADE_LIGHT);
    assert_eq!(
        crate::smallmap_gui::owner_legend_entries(),
        [
            (CompanyID::from_base(0), light(Colours::COLOUR_BLUE)),
            (CompanyID::from_base(1), light(Colours::COLOUR_GREEN)),
        ]
    );
    // Only the current company's vehicles lose their caches, and its objects take its colour.
    assert_eq!(cache_bits(), format!("{ALL_VALID} 0 0"));
    assert_eq!(
        crate::object_base::iterate_objects()
            .map(crate::object_base::ObjectRef::colour)
            .collect::<Vec<_>>(),
        [0xEE, Colours::COLOUR_GREEN.to_underlying()]
    );
    // The default scheme's primary colour; the colour of a scheme without its own follows.
    let c = record(1);
    assert_eq!(c.colour(), Colours::COLOUR_GREEN);
    assert_eq!(
        read_field!(c.livery(LiveryScheme::LS_DEFAULT), colour1),
        Colours::COLOUR_GREEN
    );
    assert_eq!(
        read_field!(c.livery(LiveryScheme::from_underlying(5)), colour1),
        Colours::COLOUR_GREEN
    );
    assert_eq!(
        read_field!(c.livery(LiveryScheme::LS_DEFAULT), in_use),
        LiveryFlags::EMPTY
    );
    // Another company's colour is refused before any effect.
    let result = run(s, |out, flags| {
        cmd_set_company_colour(
            s,
            out,
            flags,
            CmdSetCompanyColour {
                scheme: LiveryScheme::LS_DEFAULT,
                primary: true,
                colour: Colours::COLOUR_BLUE,
            },
        );
    });
    assert!(!result.ok);
    assert!(!take_whole_screen_dirty());
    assert_eq!(take_trace(), Vec::<std::string::String>::new());
    finish();
}

/// A 64x64 map whose tile 5 is a house of town 3, named by the town name generator 7.
fn house_map() -> TestTowns {
    crate::map_func::fixture::install(6, 4096, 4096, true, |base, _| {
        base[5].r#type = crate::tile_type::TileType::MP_HOUSE.to_underlying() << 4;
        base[5].m2 = 3;
    });
    let towns = TestTowns::new();
    towns.add_at(3, |t| {
        t.townnametype = u16::try_from(SPECSTR_TOWNNAME_START.base() + 7).unwrap();
        t.townnameparts = 0x55;
    });
    towns
}

/// `GenerateCompanyName` names an AI company after its closest town and launches its news:
/// `NewsType::CompanyInfo`, `NewsStyle::Company`, no flags, a tile reference to the last build
/// coordinate and the company's `CompanyNewsInformation` with a headline of the company name
/// and the town. A human company gets no news.
#[test]
#[expect(
    unsafe_code,
    reason = "installs and frees a fixture AI host for the AI company"
)]
fn generate_company_name_launches_an_ai_company() {
    let _map = house_map();
    for ai in [true, false] {
        let mut company = Record::new(Colours::COLOUR_BLUE);
        company.is_ai = ai;
        company.last_build_coordinate = TileIndex::from_base(5);
        let (_pool, s) = services(vec![company], 0);
        let host = if ai {
            let host = crate::script_host::openttd_rust_script_host_new(std::ptr::null_mut());
            // SAFETY: Single-threaded isolated test; cleared before `_pool` drops.
            unsafe { (*crate::ai::openttd_rust_ai_core()).companies[0].instance = host };
            host
        } else {
            std::ptr::null_mut()
        };
        generate_company_name(s, record(0));
        if !host.is_null() {
            // SAFETY: Cleared and freed once before `_pool` drops and cleans the pool.
            unsafe {
                (*crate::ai::openttd_rust_ai_core()).companies[0].instance = std::ptr::null_mut();
                crate::script_host::openttd_rust_script_host_free(host);
            }
        }
        let str = SPECSTR_COMPANY_NAME_START.base() + 7;
        let mut expected = vec![
            // The Dutch generator's name for the town's parts.
            "Event 33 0 Drogestad Transport".to_owned(),
            "Event 33 0 Drogestad Transport".to_owned(),
        ];
        if ai {
            expected.push("AddNewsItem".to_owned());
        }
        assert!(take_whole_screen_dirty());
        assert_eq!(take_trace(), expected, "ai {ai}");
        assert_eq!(
            (record(0).name_1().base(), record(0).name_2()),
            (str, 85),
            "ai {ai}"
        );
        let effects = finish();
        let news: Vec<_> = effects
            .into_iter()
            .filter(|e| matches!(e, News::News { .. }))
            .collect();
        let name = crate::news_func::testing::formatted(STR_COMPANY_NAME.base(), &[0]);
        let expected: Vec<News> = if ai {
            vec![News::News {
                headline: encoded(
                    STR_NEWS_COMPANY_LAUNCH_DESCRIPTION.base(),
                    &[Param::S(&name), Param::N(3)],
                ),
                r#type: NewsType::CompanyInfo,
                style: NewsStyle::Company,
                flags: NewsFlags::default(),
                ref1: NewsReference::Tile(TileIndex::from_base(5)),
                ref2: NewsReference::None,
                data: Some(name.clone()),
                advice_type: crate::news_type::AdviceType::Invalid,
            }]
        } else {
            Vec::new()
        };
        assert_eq!(news, expected, "ai {ai}");
    }
}

/// `GetEngineLiveryScheme` chooses the passenger or freight livery of a ship, bus and tram by
/// `IsCargoInClass(cargo_type, CargoClass::Passengers)` on the engine's default cargo, which
/// it reads in `CargoSpec::array`; `GetEngineLivery` gives that
/// scheme's livery once the company's default livery is in use, and the default one before.
#[test]
fn engine_livery_scheme_reads_the_cargo_classes() {
    use crate::cargotype::{CargoClass, CargoClasses, CargoSpec};
    use crate::engine_type::{EngineMiscFlag, EngineMiscFlags};
    use crate::vehicle_type::VehicleType;
    let spec = |class| CargoSpec {
        classes: CargoClasses::from_element(class),
        ..CargoSpec::DEFAULT
    };
    let _registry = crate::cargo_registry::TestCargoRegistry::new()
        .spec(3, spec(CargoClass::Passengers))
        .spec(4, spec(CargoClass::PieceGoods));
    let mut caps = crate::engine_capabilities::test_table_with_shared(&SHARED);
    let mut vehicles = crate::test_tables::VEHICLE;
    vehicles.newgrf = newgrf();
    caps.vehicles = leak(vehicles);
    let engine = crate::engine::openttd_rust_engine_new();
    caps.pool = crate::test_kit::TestEngines::one(EngineID::from_base(0), engine);
    let mut s = COMPANY_IDENTITY;
    s.capabilities = leak(caps);
    let mut companies = crate::test_kit::TestCompanies::new();
    let c = companies.add(CompanyID::from_base(0), |_| {});
    let mut schemes = Vec::new();
    for (kind, misc) in [
        (VehicleType::VEH_SHIP, 0),
        (VehicleType::VEH_ROAD, 0),
        (
            VehicleType::VEH_ROAD,
            EngineMiscFlags::from_element(EngineMiscFlag::RoadIsTram).base(),
        ),
    ] {
        for cargo in [3, 4] {
            // SAFETY: The fresh engine; the test owns it.
            unsafe {
                (*engine).r#type = kind;
                (*engine).info.misc_flags = misc;
                (*engine).info.cargo_type = cargo;
            }
            schemes.push(get_engine_livery_scheme(
                &s,
                EngineID::from_base(0),
                EngineID::Invalid,
                None,
            ));
        }
    }
    // The last engine, a freight tram, in the purchase list.
    let livery = || {
        let (id, company) = (EngineID::from_base(0), CompanyID::from_base(0));
        get_engine_livery(&s, id, company, EngineID::Invalid, None, LIT_ALL)
    };
    let default = c.livery(LiveryScheme::LS_DEFAULT);
    assert_eq!(livery(), default);
    let in_use = LiveryFlags::from_element(LiveryFlag::Primary);
    write_field!(default, in_use, in_use);
    assert_eq!(livery(), c.livery(LiveryScheme::LS_FREIGHT_TRAM));
    assert_eq!(
        schemes,
        [
            LiveryScheme::LS_PASSENGER_SHIP,
            LiveryScheme::LS_FREIGHT_SHIP,
            LiveryScheme::LS_BUS,
            LiveryScheme::LS_TRUCK,
            LiveryScheme::LS_PASSENGER_TRAM,
            LiveryScheme::LS_FREIGHT_TRAM,
        ]
    );
}

/// `GetEngineLivery` of a vehicle: the first livery in use up its group's parents, else the
/// company's; no group is read for another company's vehicle under `LIT_COMPANY`. The
/// company's default livery is not in use, so no engine is.
#[test]
fn engine_livery_walks_the_groups_parents() {
    use crate::group::fixture::TestGroups;
    use crate::vehicle_type::VehicleType;
    extern "C" fn local_company() -> u8 {
        1
    }
    let mut companies = crate::test_kit::TestCompanies::new();
    let c = companies.add(CompanyID::from_base(0), |_| {});
    let s = &Services {
        shared: leak(Shared {
            local_company,
            ..SHARED
        }),
        ..COMPANY_IDENTITY
    };
    let groups = TestGroups::new();
    let coloured = Livery {
        in_use: LiveryFlags::from_element(LiveryFlag::Secondary),
        ..Livery::default()
    };
    let top = groups.add(|g| g.livery = coloured);
    let plain_top = groups.add(|_| {});
    let child = groups.add(|g| g.parent = top.index());
    let own = groups.add(|g| {
        g.parent = top.index();
        g.livery = coloured;
    });
    let plain_child = groups.add(|g| g.parent = plain_top.index());
    let record = VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_SHIP);
    let v = VehicleRef::of(record);
    let livery = |group, setting| {
        v.set_group_id(group);
        get_engine_livery(
            s,
            EngineID::from_base(0),
            CompanyID::from_base(0),
            EngineID::Invalid,
            Some(v),
            setting,
        )
    };
    let default = c.livery(LiveryScheme::LS_DEFAULT);
    assert_eq!(livery(child.index(), LIT_ALL), top.livery_ptr());
    assert_eq!(livery(own.index(), LIT_ALL), own.livery_ptr());
    assert_eq!(livery(plain_child.index(), LIT_ALL), default);
    assert_eq!(livery(GroupID::DEFAULT_GROUP, LIT_ALL), default);
    assert_eq!(livery(child.index(), LIT_COMPANY), default);
    // SAFETY: The test's own record, not read after.
    unsafe { VehicleRecord::delete(record) };
}

#[test]
fn classify_engine_livery_scheme_covers_rail_and_wagon_schemes() {
    use crate::engine_type::EngineClass as E;

    let wagon = |is_freight, parent| EngineLiveryInput::TrainWagon { is_freight, parent };
    let engine = |engclass, is_mu| EngineLiveryInput::TrainEngine { engclass, is_mu };
    for (input, expected) in [
        (wagon(true, None), LiveryScheme::LS_FREIGHT_WAGON),
        (
            wagon(true, Some((E::EC_MAGLEV, false))),
            LiveryScheme::LS_FREIGHT_WAGON,
        ),
        (wagon(false, None), LiveryScheme::LS_PASSENGER_WAGON_STEAM),
        (
            wagon(false, Some((E::EC_STEAM, false))),
            LiveryScheme::LS_PASSENGER_WAGON_STEAM,
        ),
        (
            wagon(false, Some((E::EC_DIESEL, false))),
            LiveryScheme::LS_PASSENGER_WAGON_DIESEL,
        ),
        (
            wagon(false, Some((E::EC_DIESEL, true))),
            LiveryScheme::LS_DMU,
        ),
        (
            wagon(false, Some((E::EC_ELECTRIC, false))),
            LiveryScheme::LS_PASSENGER_WAGON_ELECTRIC,
        ),
        (
            wagon(false, Some((E::EC_ELECTRIC, true))),
            LiveryScheme::LS_EMU,
        ),
        (
            wagon(false, Some((E::EC_MONORAIL, false))),
            LiveryScheme::LS_PASSENGER_WAGON_MONORAIL,
        ),
        (
            wagon(false, Some((E::EC_MAGLEV, false))),
            LiveryScheme::LS_PASSENGER_WAGON_MAGLEV,
        ),
        (engine(E::EC_STEAM, false), LiveryScheme::LS_STEAM),
        (engine(E::EC_DIESEL, false), LiveryScheme::LS_DIESEL),
        (engine(E::EC_DIESEL, true), LiveryScheme::LS_DMU),
        (engine(E::EC_ELECTRIC, false), LiveryScheme::LS_ELECTRIC),
        (engine(E::EC_ELECTRIC, true), LiveryScheme::LS_EMU),
        (engine(E::EC_MONORAIL, false), LiveryScheme::LS_MONORAIL),
        (engine(E::EC_MAGLEV, false), LiveryScheme::LS_MAGLEV),
    ] {
        assert_eq!(classify_engine_livery_scheme(input), expected, "{input:?}");
    }
}

#[test]
fn classify_engine_livery_scheme_covers_road_ship_and_aircraft_schemes() {
    use crate::engine_type::AircraftSubTypeBits;

    let fast_ctol = AircraftSubTypeBits::from_underlying(
        AircraftSubTypeBits::AIR_CTOL.to_underlying()
            | AircraftSubTypeBits::AIR_FAST.to_underlying(),
    );
    for (input, expected) in [
        (
            EngineLiveryInput::Road {
                is_tram: false,
                is_passengers: true,
            },
            LiveryScheme::LS_BUS,
        ),
        (
            EngineLiveryInput::Road {
                is_tram: false,
                is_passengers: false,
            },
            LiveryScheme::LS_TRUCK,
        ),
        (
            EngineLiveryInput::Road {
                is_tram: true,
                is_passengers: true,
            },
            LiveryScheme::LS_PASSENGER_TRAM,
        ),
        (
            EngineLiveryInput::Road {
                is_tram: true,
                is_passengers: false,
            },
            LiveryScheme::LS_FREIGHT_TRAM,
        ),
        (
            EngineLiveryInput::Ship {
                is_passengers: true,
            },
            LiveryScheme::LS_PASSENGER_SHIP,
        ),
        (
            EngineLiveryInput::Ship {
                is_passengers: false,
            },
            LiveryScheme::LS_FREIGHT_SHIP,
        ),
        (
            EngineLiveryInput::Aircraft {
                subtype: AircraftSubTypeBits::AIR_HELI,
            },
            LiveryScheme::LS_HELICOPTER,
        ),
        (
            EngineLiveryInput::Aircraft {
                subtype: AircraftSubTypeBits::AIR_CTOL,
            },
            LiveryScheme::LS_SMALL_PLANE,
        ),
        (
            EngineLiveryInput::Aircraft { subtype: fast_ctol },
            LiveryScheme::LS_LARGE_PLANE,
        ),
    ] {
        assert_eq!(classify_engine_livery_scheme(input), expected, "{input:?}");
    }
}
