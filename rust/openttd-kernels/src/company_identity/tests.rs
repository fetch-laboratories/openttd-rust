/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The identity bodies' calls in order, over recording company records and the recording
//! window, news and event services. Companies are handles carrying their index; every
//! observed call pushes one line to the thread's trace, so an order across services is one
//! trace. Expectations follow `company_cmd.cpp`.
use super::*;
use crate::news_func::testing::Effect as News;
use crate::news_func::testing::{Param, encoded};
use crate::test_tables::{COMMANDS, COMPANY_IDENTITY, FINANCE, SHARED};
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
    /// The fixture's companies.
    static COMPANIES: Cell<*mut crate::test_kit::TestCompanies> = const { Cell::new(std::ptr::null_mut()) };
    static TRACE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static CURRENT: Cell<u8> = const { Cell::new(0) };
    static DRAWS: Cell<u32> = const { Cell::new(0) };
    /// The vehicle whose colour map the fixture's pool walk resets.
    static COLOURED: Cell<Option<crate::vehicle::VehicleRef>> = const { Cell::new(None) };
    static VEHICLES: RefCell<Vec<VehicleRef>> = const { RefCell::new(Vec::new()) };
}

fn trace(line: impl Into<String>) {
    TRACE.with(|t| t.borrow_mut().push(line.into()));
}
fn handle(id: usize) -> *mut OpenTTDCompany {
    std::ptr::without_provenance_mut(id + 1)
}
fn id(c: *const OpenTTDCompany) -> usize {
    c.addr() - 1
}
/// Company `id`'s record.
fn record(id: u8) -> CompanyRef {
    // SAFETY: The thread's leaked companies.
    let companies = unsafe { &*COMPANIES.get() };
    CompanyRef(companies.record(CompanyID::from_base(id)))
}
/// The bytes of a record's name span.
fn bytes(span: ByteSpan) -> Vec<u8> {
    // SAFETY: The span of a live record's name, copied at once.
    unsafe { span.bytes() }.to_vec()
}
fn text(bytes: &[u8]) -> std::string::String {
    std::string::String::from_utf8_lossy(bytes).into_owned()
}
use crate::test_kit::leak;

extern "C" fn admin_update(c: *mut OpenTTDCompany) {
    trace(format!("admin {}", id(c)));
}
extern "C" fn build_owner_legend() {
    trace("BuildOwnerLegend");
}
/// The colour map the fixture's vehicle holds until `ResetVehicleColourMap`.
const COLOURED_MAP: crate::gfx_type::PaletteID = 0x305;
#[expect(unsafe_code, reason = "reads the fixture's live vehicle record")]
extern "C" fn screen_dirty() {
    // A reset since the last screen redraw is traced before it, and the colour map seeded
    // again: `ResetVehicleColourMap` directly precedes `MarkWholeScreenDirty`.
    if let Some(vehicle) = COLOURED.get() {
        // SAFETY: The fixture's vehicle lives for the test process.
        if unsafe { (*vehicle.0.as_ptr()).colourmap } == crate::sprites::PAL_NONE {
            trace("ResetVehicleColourMap");
            vehicle.set_colourmap(COLOURED_MAP);
        }
    }
    trace("MarkWholeScreenDirty");
}
extern "C" fn current_company() -> u8 {
    CURRENT.get()
}
extern "C" fn utf8_length(_: *const u8, size: usize) -> usize {
    size
}
extern "C" fn draw(_: *mut std::ffi::c_void) -> u32 {
    let draw = DRAWS.get();
    DRAWS.set(draw + 1);
    draw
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
        News::GetString(string, params) => format!("GetString {string} {params:?}"),
        News::ScriptEventNewText(event, name) => format!(
            "Event {} {} {}",
            event.r#type.to_underlying(),
            event.company,
            text(name)
        ),
        News::CompanyNewsInformation(title, company, other) => {
            // A handle's company; a null `other` is the invalid company.
            let id = |c: *const OpenTTDCompany| {
                if c.is_null() {
                    usize::from(CompanyID::Invalid.base())
                } else {
                    c.addr() - 1
                }
            };
            format!(
                "CompanyNewsInformation {title} {} {}",
                id(*company),
                id(*other)
            )
        }
        News::News { .. } => "AddNewsItem".to_owned(),
        effect => panic!("unexpected news call {effect:?}"),
    });
}

/// The identity table over `companies`, with `current` the current company.
fn services(companies: Vec<Record>, current: u8) -> &'static Services {
    crate::news_func::testing::take();
    crate::window_func::testing::take();
    crate::news_func::testing::observe(Some(news));
    crate::window_func::testing::observe(Some(window));
    let pool = crate::test_kit::TestCompanies::new().leak();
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
    COMPANIES.set(pool);
    TRACE.with(|t| t.borrow_mut().clear());
    CURRENT.set(current);
    DRAWS.set(0);
    let mut shared = SHARED;
    shared.current_company = current_company;
    shared.screen_dirty = screen_dirty;
    shared.utf8_length = utf8_length;
    shared.random = draw;
    shared.vehicle_next = vehicle_next;
    shared.map = crate::map_func::fixture::statics();
    shared.town_index = map_town_index;
    shared.town_by_id = town_by_id;
    shared.town_owner = town_owner;
    shared.station_commands = station_commands;
    let shared = leak(shared);
    let mut costs = crate::test_tables::COMMAND_COSTS;
    costs.construct = construct;
    costs.destroy = destroy;
    costs.zero = zero;
    costs.error = error;
    costs.success = success;
    costs.money = money;
    let mut finance = FINANCE;
    finance.pool = crate::test_kit::no_company_pool();
    let mut commands = COMMANDS;
    commands.shared = shared;
    commands.cost = leak(costs);
    commands.finance = leak(finance);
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
    s.authority = leak(crate::town::AuthorityServices {
        town_index: authority_town_index,
    });
    s.admin_update = admin_update;
    s.build_owner_legend = build_owner_legend;
    s.objects = object_services;
    s.pool = pool.slot();
    let s = leak(s);
    IDENTITY.set(s);
    s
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
/// own effects, then the company window classes, the screen, the admin update and the
/// rendered `STR_PRESIDENT_NAME` in both renamed events.
#[test]
fn rename_president_renames_an_unnamed_company() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let mut other = Record::new(Colours::COLOUR_RED);
    other.president_name = b"Bob".to_vec();
    let s = services(vec![Record::new(Colours::COLOUR_BLUE), other], 0);
    let result = run(s, |out, flags| {
        cmd_rename_president(s, out, flags, CmdRenamePresident { text: b"Alice" });
    });
    assert!(result.ok);
    let company = STR_COMPANY_NAME.base();
    let president = STR_PRESIDENT_NAME.base();
    assert_eq!(
        take_trace(),
        [
            "MarkWholeScreenDirty".to_owned(),
            "admin 0".to_owned(),
            format!("GetString {company} [0]"),
            format!("Event 33 0 S{company}:0"),
            format!("Event 33 0 S{company}:0"),
            format!(
                "InvalidateWindowClassesData {} 1 false",
                WindowClass::WC_COMPANY.to_underlying()
            ),
            "MarkWholeScreenDirty".to_owned(),
            "admin 0".to_owned(),
            format!("GetString {president} [0]"),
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
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let mut other = Record::new(Colours::COLOUR_RED);
    other.president_name = b"Bob".to_vec();
    let s = services(vec![Record::new(Colours::COLOUR_BLUE), other], 0);
    let result = run(s, |out, flags| {
        cmd_rename_president(s, out, flags, CmdRenamePresident { text: b"" });
    });
    assert!(result.ok);
    let president = STR_PRESIDENT_NAME.base();
    assert_eq!(
        take_trace(),
        [
            format!(
                "InvalidateWindowClassesData {} 1 false",
                WindowClass::WC_COMPANY.to_underlying()
            ),
            "MarkWholeScreenDirty".to_owned(),
            "admin 0".to_owned(),
            format!("GetString {president} [0]"),
            format!("Event 34 0 S{president}:0"),
            format!("Event 34 0 S{president}:0"),
        ]
    );
    let result = run(s, |out, flags| {
        cmd_rename_president(s, out, flags, CmdRenamePresident { text: b"Bob" });
    });
    assert!(!result.ok);
    assert_eq!(result.message, STR_ERROR_NAME_MUST_BE_UNIQUE.base());
    assert_eq!(take_trace(), Vec::<std::string::String>::new());
    finish();
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static CACHES: RefCell<Vec<crate::newgrf_vehicle::NewGRFCache>> = const { RefCell::new(Vec::new()) };
    /// Whether each step of the vehicle iteration traces the caches' bits.
    static TRACE_ITERATION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// The vehicles' cache bits, in index order.
fn cache_bits() -> String {
    CACHES.with(|c| {
        c.borrow()
            .iter()
            .map(|cache| cache.valid().to_string())
            .collect::<Vec<_>>()
            .join(" ")
    })
}
extern "C" fn vehicle_next(from: u32) -> Option<VehicleRef> {
    if TRACE_ITERATION.get() {
        let colours: Vec<u8> = crate::object_base::iterate_objects()
            .map(crate::object_base::ObjectRef::colour)
            .collect();
        trace(format!(
            "Vehicle {from} caches {} objects {colours:?}",
            cache_bits()
        ));
    }
    VEHICLES.with(|v| v.borrow().get(from as usize).copied())
}
unsafe extern "C" fn vehicle_id(v: *mut VehicleRecord) -> u32 {
    VEHICLES.with(|list| {
        u32::try_from(
            list.borrow()
                .iter()
                .position(|r| r.0.as_ptr() == v)
                .unwrap(),
        )
        .unwrap()
    })
}
extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
    let mut resolver = crate::newgrf_vehicle::TEST_TABLE;
    resolver.index = vehicle_id;
    leak(resolver)
}
fn capabilities(
    shared: &'static crate::services::Services,
) -> &'static crate::engine_capabilities::Services {
    let mut vehicles = crate::test_tables::VEHICLE;
    vehicles.newgrf = newgrf;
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
        .map(|&owner| {
            let record = crate::vehicle_base::VehicleRecord::new(
                std::ptr::null_mut(),
                crate::vehicle_type::VehicleType::VEH_TRAIN,
            );
            // SAFETY: The fixture's own new record.
            unsafe { (*record).owner = owner };
            VehicleRef(std::ptr::NonNull::new(record.cast()).unwrap())
        })
        .collect();
    CACHES.with(|c| {
        *c.borrow_mut() = (0..owners.len())
            .map(|_| crate::newgrf_vehicle::NewGRFCache::with_valid(ALL_VALID))
            .collect();
        // Each record addresses its cache, as the shell's `grf_cache` member does.
        for (i, record) in records.iter().enumerate() {
            // SAFETY: The fixture's own new record; the cache vector is not resized again.
            unsafe { (*record.0.as_ptr()).grf_cache = c.borrow_mut().as_mut_ptr().add(i) };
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
/// cache, the admin update, `ResetVehicleColourMap`, the screen, the six graph windows with
/// number and data 0, `BuildOwnerLegend` and `WC_SMALLMAP` with data 1, in the original's
/// order; then only the current company's vehicles lose their cache, before the objects.
#[test]
fn set_company_colour_invalidates_in_order() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let s = services(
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
    // SAFETY: The process-wide colour cache, serialized by the lock and restored below.
    let earlier = unsafe { saved.read() };
    TRACE_ITERATION.set(true);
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
    TRACE_ITERATION.set(false);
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
    assert_eq!(
        take_trace(),
        [
            "admin 1".to_owned(),
            "ResetVehicleColourMap".to_owned(),
            "MarkWholeScreenDirty".to_owned(),
            graph(WindowClass::WC_INCOME_GRAPH),
            graph(WindowClass::WC_OPERATING_PROFIT),
            graph(WindowClass::WC_DELIVERED_CARGO),
            graph(WindowClass::WC_PERFORMANCE_HISTORY),
            graph(WindowClass::WC_COMPANY_VALUE),
            graph(WindowClass::WC_LINKGRAPH_LEGEND),
            "BuildOwnerLegend".to_owned(),
            format!(
                "InvalidateWindowData {} 0 1 false",
                WindowClass::WC_SMALLMAP.to_underlying()
            ),
            // The iteration visits the vehicles in index order, each cache still valid until
            // its own vehicle of the current company is visited.
            format!("Vehicle 0 caches {ALL_VALID} {ALL_VALID} {ALL_VALID} objects [238, 238]"),
            format!("Vehicle 1 caches {ALL_VALID} {ALL_VALID} {ALL_VALID} objects [238, 238]"),
            format!("Vehicle 2 caches {ALL_VALID} 0 {ALL_VALID} objects [238, 238]"),
            format!("Vehicle 3 caches {ALL_VALID} 0 0 objects [238, 238]"),
        ]
    );
    // Only then do the company's own objects take its colour.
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
    assert_eq!(take_trace(), Vec::<std::string::String>::new());
    finish();
}

extern "C" fn map_town_index(tile: u32) -> u16 {
    assert_eq!(tile, 5);
    3
}
extern "C" fn town_by_id(id: u32) -> *mut crate::town_type::TownHandle {
    assert_eq!(id, 3);
    std::ptr::without_provenance_mut(64)
}
extern "C" fn town_owner(t: *const crate::town_type::TownHandle) -> *mut crate::town::State {
    assert_eq!(t.addr(), 64);
    TOWN.get()
}
extern "C" fn authority_town_index(t: *const crate::town_type::TownHandle) -> u16 {
    assert_eq!(t.addr(), 64);
    3
}
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static TOWN: Cell<*mut crate::town::State> = const { Cell::new(std::ptr::null_mut()) };
}
/// A 64x64 map whose tile 5 is a house of town 3, named by the town name generator 7.
fn house_map() -> Vec<crate::map_func::BaseTileLayout> {
    let mut base: Vec<_> = (0..4096)
        .map(|_| crate::map_func::BaseTileLayout {
            kind: 0,
            height: 0,
            m2: 0,
            m1: 0,
            m3: 0,
            m4: 0,
            m5: 0,
        })
        .collect();
    base[5].kind = crate::tile_type::TileType::MP_HOUSE.to_underlying() << 4;
    crate::map_func::fixture::set(
        crate::map_func::TileTypeAllocation {
            base: base.as_ptr(),
            extended: std::ptr::null(),
            count: 4096,
            assertions: true,
        },
        6,
    );
    let mut town = Box::new(crate::town::State::default());
    town.simulation.townnametype = u16::try_from(SPECSTR_TOWNNAME_START.base() + 7).unwrap();
    town.simulation.townnameparts = 0x55;
    TOWN.set(Box::into_raw(town));
    base
}

/// `GenerateCompanyName` names an AI company after its closest town and launches its news:
/// `NewsType::CompanyInfo`, `NewsStyle::Company`, no flags, a tile reference to the last build
/// coordinate and the company's `CompanyNewsInformation` with a headline of the company name
/// and the town. A human company gets no news.
#[test]
fn generate_company_name_launches_an_ai_company() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let _map = house_map();
    for ai in [true, false] {
        let mut company = Record::new(Colours::COLOUR_BLUE);
        company.is_ai = ai;
        company.last_build_coordinate = TileIndex::from_base(5);
        let s = services(vec![company], 0);
        generate_company_name(s, record(0));
        let str = SPECSTR_COMPANY_NAME_START.base() + 7;
        let mut expected = vec![
            format!("GetString {str} [85]"),
            "MarkWholeScreenDirty".to_owned(),
            format!("Event 33 0 S{str}:85"),
            format!("Event 33 0 S{str}:85"),
        ];
        if ai {
            expected.extend([
                format!(
                    "CompanyNewsInformation {} 0 {}",
                    STR_NEWS_COMPANY_LAUNCH_TITLE.base(),
                    CompanyID::Invalid.base()
                ),
                "AddNewsItem".to_owned(),
            ]);
        }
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
        let name = crate::news_func::testing::company_news_name(handle(0));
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
    // SAFETY: Allocated by `house_map`.
    drop(unsafe { Box::from_raw(TOWN.replace(std::ptr::null_mut())) });
}

extern "C" fn no_spec(_: u32) -> *const crate::company_manager_face::FaceSpec {
    std::ptr::null()
}
extern "C" fn stored(_: *mut CompanyManagerFace, _: u32) {
    panic!("the style is stored after the assertion");
}

/// `SetCompanyManagerFaceStyle` asserts its spec before it stores the style: a null spec
/// ends at the native assertion, not at the label store.
#[test]
fn set_company_manager_face_style_asserts_its_spec() {
    if crate::services_assert::isolate_test_exit(
        "company_identity::tests::set_company_manager_face_style_asserts_its_spec",
    ) {
        return;
    }
    let mut faces = crate::test_tables::FACES;
    faces.spec = no_spec;
    faces.set_style = stored;
    set_company_manager_face_style(&faces, std::ptr::null_mut(), 4);
}

// Cargo 3 is passengers and cargo 4 is goods; each spec pointer is its cargo plus one, which
// no stub reads through.
extern "C" fn livery_cargo_spec(cargo: u8) -> *const crate::cargotype::CargoSpec {
    std::ptr::without_provenance(usize::from(cargo) + 1)
}
extern "C" fn livery_cargo_classes(cs: *const crate::cargotype::CargoSpec) -> u16 {
    use crate::cargotype::{CargoClass, CargoClasses};
    match cs.addr() - 1 {
        3 => CargoClasses::from_element(CargoClass::Passengers).base(),
        _ => CargoClasses::from_element(CargoClass::PieceGoods).base(),
    }
}

/// `GetEngineLiveryScheme` chooses the passenger or freight livery of a ship, bus and tram by
/// `IsCargoInClass(cargo_type, CargoClass::Passengers)` on the engine's default cargo, which
/// it reads through the cargo registry's `classes` member; `GetEngineLivery` gives that
/// scheme's livery once the company's default livery is in use, and the default one before.
#[test]
fn engine_livery_scheme_reads_the_cargo_classes_through_the_registry() {
    use crate::engine_type::{EngineMiscFlag, EngineMiscFlags};
    use crate::vehicle_type::VehicleType;
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let mut registry = crate::cargo_registry::TEST_TABLE;
    registry.spec = livery_cargo_spec;
    registry.classes = livery_cargo_classes;
    crate::cargo_registry::install_test_table(registry);
    let mut caps = crate::engine_capabilities::test_table_with_shared(&SHARED);
    let mut vehicles = crate::test_tables::VEHICLE;
    vehicles.newgrf = newgrf;
    caps.vehicles = leak(vehicles);
    let engine = crate::engine::openttd_rust_engine_new();
    caps.pool = crate::test_kit::TestEngines::one(EngineID::from_base(0), engine);
    let mut s = COMPANY_IDENTITY;
    s.capabilities = leak(caps);
    let mut companies = crate::test_kit::TestCompanies::new();
    let c = companies.add(CompanyID::from_base(0), |_| {});
    s.pool = companies.slot();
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
    crate::cargo_registry::clear_test_labels();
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
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let mut companies = crate::test_kit::TestCompanies::new();
    let c = companies.add(CompanyID::from_base(0), |_| {});
    let s = companies.identity(&Services {
        shared: leak(Shared {
            local_company,
            ..SHARED
        }),
        ..COMPANY_IDENTITY
    });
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
    assert_eq!(livery(child.index(), LIT_ALL), top.livery());
    assert_eq!(livery(own.index(), LIT_ALL), own.livery());
    assert_eq!(livery(plain_child.index(), LIT_ALL), default);
    assert_eq!(livery(GroupID::DEFAULT_GROUP, LIT_ALL), default);
    assert_eq!(livery(child.index(), LIT_COMPANY), default);
    // SAFETY: The test's own record, not read after.
    unsafe { VehicleRecord::delete(record) };
}
