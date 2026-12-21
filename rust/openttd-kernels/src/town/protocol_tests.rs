/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The retired `src/tests/town_protocol.hpp` fixture (#736 W, #819 D1): `CmdExpandTown`'s
//! execution, the house tile loop's rebuild, `CmdPlaceHouse`, the skipped lift tick and bound
//! growth, replayed in the fixture's order over its services. Each check is one of the fixture's
//! own; every input state comes from the fixture's earlier steps.
#![deny(unsafe_code)]

use super::house::{HouseEntry, HouseLoopTile};
use super::*;
use crate::road_type::RoadTypes;
use crate::services::{CommandCost, CommandCostStorage};
use crate::test_kit::leak;
use crate::test_tables::{
    ANIMATION, CATCHMENT, CLEAR_GROUND, COMMAND_COSTS, COMMANDS, LANDSCAPE, LANDSCAPE_TILES,
    MOVEMENT, SHARED, TOWN_LEAVES,
};
use crate::town_type::TownHandle;
use crate::window_func::testing::Effect;
use std::cell::{Cell, RefCell};
use std::ptr;

/// The fixture's `TownProtocolWorld`: observable counters and settings.
#[derive(Default)]
struct World {
    population: u32,
    draws: u32,
    company: u32,
    owner_reads: u32,
    map_reads: u32,
    square_clears: u32,
    house_callback: bool,
    clear_fails: bool,
    placing: bool,
    house_class: u16,
    roads: u32,
    clears: u32,
    animations: u32,
    landscape_clears: u32,
    house_count: u32,
    writes: Vec<[u32; 4]>,
    /// The tiles `make_house` made houses, with their previous type bytes.
    houses_made: Vec<(u32, u8, u16)>,
    presentation: Vec<Presentation>,
}
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static WORLD: RefCell<World> = RefCell::new(World::default());
    static OWNER: Cell<*mut State> = const { Cell::new(ptr::null_mut()) };
    /// `_settings_client.gui.population_in_label`.
    static LABEL: Cell<bool> = const { Cell::new(true) };
}
fn with<R>(f: impl FnOnce(&mut World) -> R) -> R {
    WORLD.with(|world| f(&mut world.borrow_mut()))
}
fn owner() -> *mut State {
    OWNER.get()
}

extern "C" fn map_log_x() -> u32 {
    with(|w| w.map_reads += 1);
    6
}
extern "C" fn no() -> bool {
    false
}
extern "C" fn zero_byte() -> u8 {
    0
}
/// The fixture's five house specs, of which the first `house_count` are enabled: every
/// zone and climate, not overridden, probability 1, years 0 to 5000; house 2 a 1x1 house of no class and no population, as
/// house 0 is a 1x1 house, and the others 2x2 houses of the fixture's class with
/// population 10. Each answers callback 0x17's bit 3, and its bit 0 where the fixture
/// says; all have a default sprite group and no file.
fn fixture_specs() -> Vec<HouseSpec> {
    let (count, class, callback) = with(|w| (w.house_count, w.house_class, w.house_callback));
    (0..5_u16)
        .map(|house| {
            let mut spec = HouseSpec::EMPTY;
            spec.building_availability = HouseZones::from_base(0xFFFF);
            spec.grf_prop.override_id = INVALID_HOUSE_ID;
            spec.class_id = if house == 2 { 0 } else { class };
            spec.probability = 1;
            spec.enabled = u32::from(house) < count;
            spec.min_year = crate::timer_game_calendar::CalendarYear::from_base(0);
            spec.max_year = crate::timer_game_calendar::CalendarYear::from_base(5000);
            spec.population = if house == 2 { 0 } else { 10 };
            spec.building_flags =
                BuildingFlags::from_base(if house == 0 || house == 2 { 1 } else { 16 });
            spec.callback_mask = crate::newgrf_callbacks::HouseCallbackMasks::from_base(
                (1 << 3) | u16::from(callback),
            );
            spec.grf_prop.set_sprite_group(
                crate::newgrf_commons::StandardSpriteGroup::Default,
                ptr::NonNull::<u8>::dangling().as_ptr().cast(),
            );
            spec
        })
        .collect()
}
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    /// The installed specs of the running checks.
    static SPECS: RefCell<Option<crate::house::fixture::Specs>> = const { RefCell::new(None) };
}
/// Install the fixture's specs again after a change of its house fields.
fn sync_specs() {
    SPECS.with(|specs| {
        let mut specs = specs.borrow_mut();
        if specs.take().is_some() {
            *specs = Some(crate::house::fixture::Specs::install(fixture_specs()));
        }
    });
}
extern "C" fn road_info(_: u8) -> RoadChoice {
    RoadChoice {
        introduction_date: crate::timer_game_calendar::CalendarDate::from_base(0),
        max_speed: 0,
        town_build: false,
    }
}
extern "C" fn town_owner_by_id(_: u32) -> *mut State {
    with(|w| w.owner_reads += 1);
    owner()
}
extern "C" fn dirty(_: u32) {}
extern "C" fn terraform_price() -> i64 {
    0
}
extern "C" fn set_road_town(_: u32, _: u32) {}
extern "C" fn exchange_company(company: u32) -> u32 {
    with(|w| std::mem::replace(&mut w.company, company))
}
/// Run `f` on a view of this thread's installed fixture map.
fn with_map<R>(f: impl FnOnce(&crate::map_func::World<'_>) -> R) -> R {
    let shared = Services {
        map: crate::map_func::fixture::statics(),
        ..crate::test_tables::SHARED
    };
    f(&crate::map_func::World::new(&shared))
}
/// `MakeHouseTile`: recorded, and the tile becomes a house in the fixture's map through
/// `SetTileType`, which the house resolver's tile assertion reads, with the house ID in
/// `m8` as `SetHouseType` stores it, which `GetHouseType` reads.
#[expect(
    clippy::cast_possible_truncation,
    reason = "MakeHouseTile takes the house as a HouseID"
)]
extern "C" fn make_house(tile: u32, town: u32, house: u32, construction: u32) {
    with(|w| w.writes.push([tile, town, house, construction]));
    let tile = TileIndex::from_base(tile);
    let previous = with_map(|map| {
        let previous = map.types.kind(tile).expect("a tile of the fixture map");
        let m8 = map.types.m8(tile).expect("a tile of the fixture map");
        crate::tile_map::set_tile_type(map, tile, TileType::MP_HOUSE, || false);
        map.set_house_type(tile, house as u16);
        (previous, m8)
    });
    with(|w| w.houses_made.push((tile.base(), previous.0, previous.1)));
}
/// Give the tiles `make_house` made houses their previous type bytes again, in reverse, so
/// that the next check starts on the map the fixture's checks were written for.
fn unmake_houses() {
    let made = with(|w| std::mem::take(&mut w.houses_made));
    with_map(|map| {
        for (tile, previous, m8) in made.into_iter().rev() {
            let _ = map.types.set_kind(TileIndex::from_base(tile), previous);
            let _ = map.types.set_m8(TileIndex::from_base(tile), m8);
        }
    });
}
#[expect(
    unsafe_code,
    reason = "reads population from the fixture's live owner pointer"
)]
extern "C" fn update_virt(town: *mut TownHandle) {
    // SAFETY: The fixture's live owner; no other borrow spans this leaf.
    let population = unsafe { (*owner()).simulation.population };
    with(|w| w.population = population);
    with(|w| w.presentation.push(Presentation::UpdateVirtCoord(town)));
}
/// The fixture town's native shell, which `Town::Get` returns for every ID.
fn town_shell() -> *mut TownHandle {
    ptr::without_provenance_mut(0x7A0)
}
/// A native presentation call or a square clear, in the order the code under test made
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Presentation {
    Window(crate::window_func::testing::Effect),
    UpdateVirtCoord(*mut TownHandle),
    ClearSquare(u32),
}
fn window_call(effect: &crate::window_func::testing::Effect) {
    with(|w| w.presentation.push(Presentation::Window(*effect)));
}
extern "C" fn next_town(_: u32) -> u32 {
    u32::MAX
}
extern "C" fn no_bridge(_: u32, _: u32, _: u32, _: u32, _: u32) -> bool {
    false
}
extern "C" fn no_tunnel(_: u32, _: u32, _: u32) -> bool {
    false
}
extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
    with(|w| w.draws += 1);
    0xABCD_EF01
}
/// The fixture's road command: count it; a test succeeds and an execution fails.
fn build_road(
    _: *const crate::road_cmd::CommandContext,
    flags: DoCommandFlags,
    _: TileIndex,
    _: RoadBits,
    _: RoadType,
    _: TownID,
) -> bool {
    with(|w| w.roads += 1);
    !flags.test(DoCommandFlag::Execute)
}
#[expect(
    unsafe_code,
    reason = "reads the fixture cost bool from the raw CommandCost pointer"
)]
extern "C" fn success(out: *const CommandCost) -> bool {
    // SAFETY: Every fixture cost is one bool.
    unsafe { *out.cast::<bool>() }
}

/// The fixture's `TownProtocolCost`: one success flag, value-initialised to false.
#[expect(
    unsafe_code,
    reason = "implements unsafe CommandCostServices::construct and initializes the fixture cost bool"
)]
unsafe extern "C" fn construct(storage: *mut CommandCostStorage) -> *mut CommandCost {
    let cost = storage.cast::<bool>();
    // SAFETY: The storage is the command's own aligned stack capacity.
    unsafe { cost.write(false) };
    cost.cast()
}
#[expect(
    unsafe_code,
    reason = "implements the unsafe CommandCostServices::destroy callback signature"
)]
unsafe extern "C" fn destroy(_: *mut CommandCost) {}
fn flag(cost: *const CommandCost) -> *mut bool {
    cost.cast::<bool>().cast_mut()
}
#[expect(
    unsafe_code,
    reason = "writes the fixture cost bool through the raw CommandCost pointer"
)]
extern "C" fn expense_money(cost: *mut CommandCost, _: u8, _: i64) {
    // SAFETY: A live fixture cost.
    unsafe { *flag(cost) = true };
}
#[expect(
    unsafe_code,
    reason = "combines two fixture cost bools through raw CommandCost pointers"
)]
extern "C" fn add(cost: *mut CommandCost, other: *mut CommandCost) {
    // SAFETY: Two live fixture costs.
    unsafe { *flag(cost) &= *flag(other) };
}
extern "C" fn money(_: *const CommandCost) -> i64 {
    0
}
#[expect(
    unsafe_code,
    reason = "writes the fixture cost bool through the raw CommandCost pointer"
)]
extern "C" fn zero(cost: *mut CommandCost) {
    // SAFETY: A live fixture cost.
    unsafe { *flag(cost) = true };
}
#[expect(
    unsafe_code,
    reason = "writes the fixture cost bool through the raw CommandCost pointer"
)]
extern "C" fn error(cost: *mut CommandCost, _: u32) {
    // SAFETY: A live fixture cost.
    unsafe { *flag(cost) = false };
}
/// The landscape command's scratch result, which `CmdLandscapeClear` constructs for its
/// tile procedure; `ClearTile_Clear`'s first operation is the next cost write, to it.
#[expect(
    unsafe_code,
    reason = "implements unsafe CommandCostServices::construct and delegates to construct"
)]
unsafe extern "C" fn landscape_construct(storage: *mut CommandCostStorage) -> *mut CommandCost {
    NEXT_IS_HANDLER_RESULT.set(true);
    // SAFETY: As `construct`.
    unsafe { construct(storage) }
}
/// `CommandCost(EXPENSES_CONSTRUCTION)`: the command's own cost succeeds; the tile
/// procedure's result, `ClearTile_Clear`'s, takes the fixture's outcome.
#[expect(
    unsafe_code,
    reason = "writes the fixture cost bool through the raw CommandCost pointer"
)]
extern "C" fn landscape_expense_money(cost: *mut CommandCost, _: u8, _: i64) {
    let ok = !NEXT_IS_HANDLER_RESULT.take() || with(|w| !w.clear_fails);
    // SAFETY: A live fixture cost.
    unsafe { *flag(cost) = ok };
}
/// `DoClearSquare`'s redraw, in an executed `ClearTile_Clear` only.
extern "C" fn landscape_mark_dirty(_: u32) {
    CLEARED_SQUARE.set(true);
}
/// The landscape command's one `cost.AddCost(clear_tile_proc(...))` per clear: count each
/// clear (a placement's tests apart, which clear no square) and apply its result.
extern "C" fn landscape_add(cost: *mut CommandCost, other: *mut CommandCost) {
    with(|w| {
        let cleared_square = CLEARED_SQUARE.take();
        if w.placing && !cleared_square {
            w.landscape_clears += 1;
        } else {
            w.clears += 1;
        }
    });
    add(cost, other);
}
extern "C" fn town_index(_: *const TownHandle) -> u16 {
    0
}

/// House 2 is an unpopulated, completed old 1x1 house; its rebuild reaches
/// `TryBuildTownHouse`.
extern "C" fn house_entry(_: u32) -> HouseEntry {
    HouseEntry {
        town: house_town(0),
        house: 2,
    }
}
extern "C" fn house_town(_: u32) -> TownRef {
    with(|w| w.owner_reads += 1);
    TownRef {
        shell: ptr::null_mut(),
        state: owner(),
        id: TownID::from_base(0),
    }
}
extern "C" fn loop_tile(_: u32) -> HouseLoopTile {
    HouseLoopTile {
        age: 255,
        completed: true,
        lift_has_destination: false,
    }
}
extern "C" fn completed(_: u32) -> bool {
    true
}
extern "C" fn cargogen_mode() -> u8 {
    0
}
extern "C" fn place_houses() -> u8 {
    2
}

/// The callback reenters the town owner through the direct resolver entry; the original
/// fixture's mutation and success are preserved.
/// Every house group: counts an animation trigger callback, marks the owner for any
/// other, and answers no callback result.
#[expect(
    unsafe_code,
    reason = "reads the resolver callback ID and updates growth flags on the fixture owner"
)]
extern "C" fn evaluate(
    _: *const crate::newgrf_spritegroup::SpriteGroup,
    ro: *mut crate::newgrf_spritegroup::ResolverObject,
) -> crate::newgrf_spritegroup::ResultValue {
    // SAFETY: The record being resolved.
    let callback = unsafe { (*ro).callback };
    if [
        crate::newgrf_callbacks::CallbackID::CBID_HOUSE_ANIMATION_TRIGGER_CONSTRUCTION_STAGE_CHANGED,
        crate::newgrf_callbacks::CallbackID::CBID_HOUSE_ANIMATION_TRIGGER_TILE_LOOP,
        crate::newgrf_callbacks::CallbackID::CBID_HOUSE_ANIMATION_TRIGGER_WATCHED_CARGO_ACCEPTED,
    ]
    .contains(&callback)
    {
        with(|w| w.animations += 1);
    } else {
        // SAFETY: The fixture's live owner; no other borrow spans this callback.
        unsafe { (*owner()).growth.flags = 0x88 };
    }
    crate::newgrf_spritegroup::ResolverResult::Monostate.into()
}
/// The sprite-group table of the fixture's house groups.
extern "C" fn common() -> *const crate::newgrf_spritegroup::Services {
    static COMMON: std::sync::atomic::AtomicPtr<crate::newgrf_spritegroup::Services> =
        std::sync::atomic::AtomicPtr::new(ptr::null_mut());
    let table = COMMON.load(std::sync::atomic::Ordering::Acquire);
    if !table.is_null() {
        return table;
    }
    let table = ptr::from_ref(leak(crate::newgrf_spritegroup::native_table(evaluate))).cast_mut();
    COMMON.store(table, std::sync::atomic::Ordering::Release);
    table
}

extern "C" fn yes_tile(_: u32) -> bool {
    true
}
extern "C" fn human(_: u8) -> bool {
    true
}
extern "C" fn no_town_shell(_: u32) -> *mut TownHandle {
    town_shell()
}
extern "C" fn no_road_bits(_: u32, _: u8, _: bool) -> u8 {
    0
}
extern "C" fn flat(_: u32) -> u8 {
    0
}
extern "C" fn sea_level(_: u32) -> i32 {
    0
}
extern "C" fn untouched(_: u32) {}
extern "C" fn map_max() -> u32 {
    63
}
extern "C" fn no_towns() -> usize {
    0
}
extern "C" fn one_town() -> usize {
    1
}
extern "C" fn first_town(from: u32) -> u32 {
    if from == 0 { 0 } else { u32::MAX }
}
extern "C" fn no_next_town(_: u32) -> u32 {
    u32::MAX
}
extern "C" fn town_owner(_: *const TownHandle) -> *mut State {
    with(|w| w.owner_reads += 1);
    owner()
}
/// `town_owner` for the house resolver of an animation callback, which the fixture's read
/// counts, written for the entries under test, leave out.
extern "C" fn resolver_town_owner(_: *const TownHandle) -> *mut State {
    owner()
}
extern "C" fn no_stations() -> usize {
    0
}
extern "C" fn second_tick() -> u64 {
    1
}
extern "C" fn road_at_centre(tile: u32, _: u8, _: bool) -> u8 {
    u8::from(tile == 2080)
}

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static LANDSCAPE_TABLE: Cell<*const crate::landscape_cmd::LandscapeServices> =
        const { Cell::new(ptr::null()) };
    static SHARED_TABLE: Cell<*const Services> = const { Cell::new(ptr::null()) };
    /// Whether the clear being recorded executed `DoClearSquare`.
    static CLEARED_SQUARE: Cell<bool> = const { Cell::new(false) };
    /// Whether the next cost write is to the landscape command's new scratch result.
    static NEXT_IS_HANDLER_RESULT: Cell<bool> = const { Cell::new(false) };
    static CATCHMENT_TABLE: Cell<*const crate::station::CatchmentServices> =
        const { Cell::new(ptr::null()) };
    static WATER_TABLE: Cell<*const crate::water::WaterServices> = const { Cell::new(ptr::null()) };
    static REGIONS: Cell<*mut crate::water_regions::Regions> = const { Cell::new(ptr::null_mut()) };
}
/// The synthetic map has no docking tiles and no water neighbours.
extern "C" fn make_clear(tile: u32, _: crate::clear_map::ClearGround, _: u32) {
    with(|w| w.square_clears += 1);
    with(|w| w.presentation.push(Presentation::ClearSquare(tile)));
}
extern "C" fn water_services() -> *const crate::water::WaterServices {
    WATER_TABLE.get()
}
extern "C" fn water_regions() -> *mut crate::water_regions::Regions {
    REGIONS.get()
}
extern "C" fn station_catchment() -> *const crate::station::CatchmentServices {
    CATCHMENT_TABLE.get()
}
extern "C" fn landscape_commands() -> *const crate::landscape_cmd::LandscapeServices {
    LANDSCAPE_TABLE.get()
}

/// The fixture's 64x64 map: flat, empty clear ground, installed for this thread from
/// mutable pointers, since the fixture writes its centre road into it. Its readers
/// assert where `assertions` is set.
fn fixture_map(
    assertions: bool,
) -> (
    Vec<crate::map_func::BaseTileLayout>,
    Vec<crate::map_func::ExtendedTileLayout>,
) {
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
    let mut extended: Vec<_> = (0..4096)
        .map(|_| crate::map_func::ExtendedTileLayout {
            m6: 0,
            m7: 0,
            m8: 0,
        })
        .collect();
    crate::map_func::fixture::set(
        crate::map_func::TileTypeAllocation {
            base: base.as_mut_ptr().cast_const(),
            extended: extended.as_mut_ptr().cast_const(),
            count: 4096,
            assertions,
        },
        6,
    );

    (base, extended)
}

/// The fixture's town: 5 house IDs, 2 classes, centred on tile 2080 with radii of 100.
fn fixture_owner() -> *mut State {
    let mut owner = Box::new(State::default());
    owner.id_counts = vec![0; 5];
    owner.class_counts = vec![0; 2];
    owner.simulation.xy = 2080;
    owner.simulation.radius = [100; 5];
    let owner = Box::into_raw(owner);
    OWNER.set(owner);
    WORLD.with(|w| {
        *w.borrow_mut() = World {
            company: 7,
            house_count: 1,
            ..World::default()
        }
    });

    owner
}

/// The fixture's water services: no docking or water neighbours; square clears counted.
fn install_water(regions: *mut crate::water_regions::Regions) {
    REGIONS.set(regions);
    let mut clear_ground = CLEAR_GROUND;
    clear_ground.make_clear = make_clear;
    let mut water = crate::water::fixture();
    water.clear = leak(clear_ground);
    water.water_regions = water_regions;
    WATER_TABLE.set(leak(water));
}

/// `OpenTTDFixtureSharedServices` with the fixture's overrides: flat, empty ground without
/// roads, depots, bridges or stations, and no town yet.
fn fixture_services() -> *mut Services {
    let mut services = crate::services::fixture(ptr::null_mut(), random);
    services.company_human = human;
    // Town roads and level crossings are disabled; growth uses the normal rate.
    services.settings = leak(crate::settings_type::SettingAddresses {
        allow_town_roads: leak(false),
        build_on_slopes: leak(false),
        town_growth_rate: leak(2),
        allow_town_level_crossings: leak(false),
        population_in_label: LABEL.with(Cell::as_ptr),
        ..crate::settings_type::SettingAddresses::NULL
    });
    services.town_by_id = no_town_shell;

    services.road_bits = no_road_bits;
    services.tile_slope = flat;
    let mut movement_world = SHARED;
    movement_world.map = crate::map_func::fixture::statics();
    let mut movement = MOVEMENT;
    movement.shared = leak(movement_world);
    services.movement = leak(movement);
    services.tile_max_z = sea_level;
    services.tile_z = sea_level;
    services.mark_dirty = untouched;
    services.water_services = water_services;
    services.type_availability = road_types;
    services.station_catchment = station_catchment;
    services.map = crate::map_func::fixture::statics();
    services.map_max_x = map_max;
    services.map_max_y = map_max;
    services.town_count = no_towns;
    services.town_next_id = next_town;
    services.tile_valid = yes_tile;
    services.town_owner_by_id = town_owner_by_id;
    let services = Box::into_raw(Box::new(services));
    SHARED_TABLE.set(services);
    // No stations exist, so placed houses find no nearby station.
    let mut catchment = CATCHMENT;
    catchment.shared = services;
    catchment.station_count = no_stations;
    CATCHMENT_TABLE.set(leak(catchment));

    services
}

/// `GetRoadTypeInfo(rt)`: one stand-in road type, whose flags are empty.
extern "C" fn road_type_info(_: crate::road_type::RoadType) -> *const crate::road::RoadTypeInfo {
    std::ptr::NonNull::dangling().as_ptr()
}
extern "C" fn no_road_type_flags(
    _: *const crate::road::RoadTypeInfo,
) -> crate::road::RoadTypeFlags {
    crate::road::RoadTypeFlags::from_base(0)
}
extern "C" fn road_types() -> *const crate::type_availability::Services {
    leak(crate::type_availability::Services {
        road_info: road_type_info,
        road_flags: no_road_type_flags,
        ..crate::test_tables::TYPE_AVAILABILITY
    })
}

/// The fixture's leaves, with the house services the rebuild and `CmdPlaceHouse` reach.
#[expect(
    unsafe_code,
    reason = "copies the setup Services record through its raw pointer"
)]
fn fixture_leaves(services: *const Services) -> &'static Leaves {
    let mut costs = COMMAND_COSTS;
    costs.construct = construct;
    costs.destroy = destroy;
    costs.expense_money = expense_money;
    costs.add = add;
    costs.money = money;
    costs.zero = zero;
    costs.error = error;
    costs.success = success;
    let costs = leak(costs);
    let mut owners = crate::tile_owner::Services::TEST_TABLE;
    owners.shared = services;
    let mut tiles = LANDSCAPE_TILES;
    tiles.owners = leak(owners);
    // SAFETY: Read once, before any later override; the copy keeps the setup's services.
    let mut landscape_world = unsafe { services.read() };
    landscape_world.mark_dirty = landscape_mark_dirty;
    let landscape_world = leak(landscape_world);
    // `Do` reads the map through the command table's shared table, as the landscape owner
    // reads it through its own: both are the one native shared table.
    let mut commands = COMMANDS;
    commands.landscape_commands = landscape_commands;
    commands.shared = landscape_world;
    let commands = leak(commands);
    let mut landscape = LANDSCAPE;
    landscape.shared = landscape_world;
    landscape.costs = leak(crate::services::CommandCostServices {
        construct: landscape_construct,
        expense_money: landscape_expense_money,
        add: landscape_add,
        ..*costs
    });
    landscape.commands = commands;
    landscape.tile_procs = leak(tiles);
    LANDSCAPE_TABLE.set(leak(landscape));
    crate::window_func::testing::take();
    crate::window_func::testing::observe(Some(window_call));
    let mut houses = crate::town::house::HouseServices::TEST_TABLE;
    houses.cost = costs;
    houses.commands = commands;
    houses.authority = leak(AuthorityServices { town_index });
    houses.entry = house_entry;
    houses.loop_tile = loop_tile;
    houses.completed = completed;
    houses.town = house_town;
    houses.cargogen_mode = cargogen_mode;
    houses.place_houses = place_houses;
    let mut leaves = TOWN_LEAVES;
    leaves.shared = services;
    leaves.map_log_x = map_log_x;
    leaves.environment.editor = no;
    leaves.environment.freeform_edges = no;
    leaves.climate = zero_byte;
    leaves.road_info = road_info;
    leaves.dirty_authority = dirty;
    leaves.dirty_town = dirty;
    leaves.terraform_price = terraform_price;
    leaves.set_road_town = set_road_town;
    leaves.exchange_company = exchange_company;
    leaves.make_house = make_house;
    leaves.update_virt = update_virt;
    leaves.build_bridge = no_bridge;
    leaves.build_tunnel = no_tunnel;
    leaves.houses = leak(houses);
    leak(leaves)
}

/// The fixture's resolver and animation tables, installed like the native scopes; returns the
/// previous tables.
#[expect(
    unsafe_code,
    reason = "updates sprite_groups and copies the fixture Services record through its raw pointer"
)]
fn install_callbacks(
    services: *mut Services,
    leaves: *const Leaves,
) -> (
    *const resolver::ResolverServices,
    *const crate::animated_tile::Services,
) {
    let mut callbacks = resolver::TEST_TABLE;
    callbacks.shared = services;
    callbacks.towns = leaves;
    if !services.is_null() {
        // SAFETY: The test's own services; no table reads them during this write.
        unsafe {
            (*services).sprite_groups = common;
        }
    }
    if !services.is_null() {
        // SAFETY: The test's own services, complete before this copy; the resolver reads
        // no member the checks later replace but `town_owner`, which the copy sets.
        callbacks.shared = ptr::from_ref(leak(Services {
            town_owner: resolver_town_owner,
            ..unsafe { services.read() }
        }))
        .cast_mut();
    }
    let mut animation = ANIMATION;
    animation.shared = services;
    // Both tables are leaked, so they outlive their installation.
    (
        resolver::exchange(leak(callbacks)),
        crate::animated_tile::exchange(leak(animation)),
    )
}

/// Holds the tables `install_callbacks` replaced and restores them when dropped, so
/// neither registry names a fixture table, whose shared table holds the test thread's
/// map statics, once the test ends by return or by panic.
struct RestoreCallbacks(
    *const resolver::ResolverServices,
    *const crate::animated_tile::Services,
);
impl Drop for RestoreCallbacks {
    fn drop(&mut self) {
        // The tables `install_callbacks` replaced, installed again.
        resolver::exchange(self.0);
        crate::animated_tile::exchange(self.1);
    }
}

/// A test that panics after `install_callbacks` leaves the registries' previous tables.
#[test]
fn a_panic_after_install_callbacks_restores_the_registries() {
    const AFTER_INSTALL: &str = "a failed check after install_callbacks";
    let _guard = super::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let installed = || {
        // Serialized by the lock; each table is put back as it was read.
        let r = resolver::exchange(ptr::null());
        resolver::exchange(r);
        let a = crate::animated_tile::exchange(ptr::null());
        crate::animated_tile::exchange(a);
        (r, a)
    };
    // Seed distinct live predecessors, so restoring differs from clearing; the outer
    // guard puts the process's own tables back after the seeds.
    let seeds: (
        *const resolver::ResolverServices,
        *const crate::animated_tile::Services,
    ) = (leak(resolver::TEST_TABLE), leak(ANIMATION));
    // Both seeds are leaked, so they outlive their installation.
    let _outer = RestoreCallbacks(
        resolver::exchange(seeds.0),
        crate::animated_tile::exchange(seeds.1),
    );
    assert_eq!(installed(), seeds);
    let during = std::cell::Cell::new((ptr::null(), ptr::null()));
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let (r, a) = install_callbacks(ptr::null_mut(), ptr::null());
        let _restore = RestoreCallbacks(r, a);
        during.set(installed());
        std::panic::panic_any(AFTER_INSTALL);
    }));
    let (r, a) = during.get();
    assert!(
        !r.is_null() && r != seeds.0,
        "install_callbacks replaced the resolver"
    );
    assert!(
        !a.is_null() && a != seeds.1,
        "install_callbacks replaced the animation"
    );
    let payload = unwound.expect_err("the test body unwinds");
    assert_eq!(payload.downcast_ref::<&str>(), Some(&AFTER_INSTALL));
    let (r, a) = installed();
    assert_eq!(r, seeds.0, "the resolver registry is restored");
    assert_eq!(a, seeds.1, "the animation registry is restored");
}

/// The fixture's checks after each expansion (`town_protocol.hpp` lines 301, 303 and 308).
#[expect(
    unsafe_code,
    reason = "restores simulation radii on the fixture's live owner pointer"
)]
fn check_expansions(owner: *mut State, expand: impl Fn(u8)) {
    let counts = || with(|w| (w.roads, w.draws, w.company));

    // town_protocol.hpp:301: buildings only.
    expand(1);
    assert_eq!(counts(), (0, 0, 7), "buildings: roads, draws, company");
    // town_protocol.hpp:303: roads; the first road's execute failure still succeeds.
    expand(2);
    assert_eq!(counts(), (1, 1, 7), "roads: roads, draws, company");
    // town_protocol.hpp:308: expansion updates radii; restore the isolated setup. A failing
    // clear makes each of the 25 growth attempts clear 13 tiles, with no further draw.
    // SAFETY: The fixture's live owner; no borrow spans this write.
    unsafe { (*owner).simulation.radius = [100; 5] };
    with(|w| {
        w.clears = 0;
        w.clear_fails = true;
    });
    expand(2);
    assert_eq!(
        with(|w| (w.clears, w.company, w.draws)),
        (25 * 13, 7, 1),
        "failing clears: clears, company, draws"
    );
    with(|w| w.clear_fails = false);
}

/// A growing town rebuilds the expired house: one draw, clear, then `TryBuildTownHouse`
/// (`town_protocol.hpp` lines 311 to 327).
#[expect(
    unsafe_code,
    reason = "reads and mutates the fixture owner and invokes house::tile_loop with raw pointers"
)]
fn check_rebuilds(owner: *mut State, leaves: &Leaves, services: *const Services) {
    with(|w| w.presentation.clear());
    LABEL.set(false);
    let rebuild = move || {
        // SAFETY: The fixture's live owner; no borrow spans these writes.
        unsafe {
            (*owner).simulation.time_until_rebuild = 1;
            (*owner).simulation.num_houses += 1;
            (*owner).growth.flags |= 1;
        }
        with(|w| (w.owner_reads, w.map_reads) = (0, 0));
        // SAFETY: Live fixture tables and owner.
        unsafe { house::tile_loop(leaves, services, TileIndex::from_base(2080)) };
        assert_eq!(
            with(|w| (w.owner_reads, w.map_reads)),
            (1, 1),
            "rebuild: reads"
        );
    };
    with(|w| w.house_callback = true);
    sync_specs();
    // SAFETY: The fixture's live owner; no borrow spans this write.
    unsafe { (&mut (*owner).id_counts)[0] = u16::MAX };
    rebuild();
    assert_eq!(
        with(|w| (w.writes.len(), w.draws, w.company)),
        (0, 2, 7),
        "full house id: writes, draws, company"
    );
    assert_eq!(
        // SAFETY: The fixture's live owner; no borrow spans this read.
        unsafe { (*owner).simulation.time_until_rebuild },
        0xCD + 192
    );
    // SAFETY: As above.
    unsafe {
        (&mut (*owner).id_counts)[0] = 0;
        (&mut (*owner).class_counts)[1] = u16::MAX;
    }
    with(|w| w.house_class = 1);
    sync_specs();
    rebuild();
    assert_eq!(
        with(|w| (w.writes.len(), w.draws)),
        (0, 3),
        "full class: writes, draws"
    );
    // SAFETY: As above.
    unsafe { (&mut (*owner).class_counts)[1] = 0 };
    with(|w| w.house_class = 0);
    sync_specs();
    rebuild();
    // SAFETY: As above.
    let (houses, flags) = unsafe { ((*owner).simulation.num_houses, (*owner).growth.flags) };
    assert_eq!(
        (houses, with(|w| (w.writes.len(), w.animations)), flags),
        (1, (1, 1), 0x88),
        "rebuilt: houses, (writes, animations), growth flags"
    );
    // Three house removals and the rebuilt house's clear of the cleared ground.
    assert_eq!(with(|w| w.square_clears), 4, "rebuilds: square clears");
    // Each rebuild clears the old house: `ChangePopulation` without `population_in_label`,
    // then `DoClearTownHouseHelper`'s square clear and inspect window deletion.
    let removal = [
        Presentation::Window(Effect::InvalidateWindowData(
            WindowClass::WC_TOWN_VIEW,
            WindowNumber::from_base(0),
            0,
            false,
        )),
        Presentation::Window(Effect::InvalidateWindowData(
            WindowClass::WC_TOWN_DIRECTORY,
            WindowNumber::from_base(0),
            1,
            false,
        )),
        Presentation::ClearSquare(2080),
        Presentation::Window(Effect::DeleteNewGRFInspectWindow(
            crate::newgrf::GrfSpecFeature::GSF_HOUSES,
            2080,
        )),
    ];
    assert_eq!(
        with(|w| std::mem::take(&mut w.presentation)),
        [
            &removal[..],
            &removal[..],
            &removal[..],
            // The rebuilt house's executed `CMD_LANDSCAPE_CLEAR` of the cleared ground:
            // `ClearTile_Clear`'s `DoClearSquare`.
            &[Presentation::ClearSquare(2080)][..],
        ]
        .concat(),
        "rebuilds: removal presentation"
    );
}

/// `CmdPlaceHouse` executes a completed, protected 2x2 house through `BuildTownHouse`
/// (`town_protocol.hpp` lines 328 to 346).
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "rebinds fixture services, calls placement exports, and reads the fixture owner"
)]
fn check_placement(owner: *mut State, leaves: &Leaves, services: *mut Services) {
    with(|w| w.presentation.clear());
    LABEL.set(true);
    with(|w| {
        w.placing = true;
        w.writes.clear();
        w.house_callback = false;
        w.clears = 0;
        w.animations = 0;
        w.house_count = 5;
    });
    sync_specs();
    let mut cost = false;
    // SAFETY: The test's own services; no table reads them during these writes.
    unsafe {
        (*services).town_count = one_town;
        (*services).town_next_id = first_town;
        (*services).town_owner_by_id = town_owner_by_id;
        spatial::openttd_rust_town_rebuild_index(services);
        (*services).town_owner = town_owner;
    }
    with(|w| (w.owner_reads, w.map_reads) = (0, 0));
    // SAFETY: Live fixture tables, owner and cost.
    unsafe {
        house::openttd_rust_house_place(
            leaves,
            services,
            (&raw mut cost).cast(),
            1,
            2080,
            1,
            true,
            false,
        );
    }
    // One owner read for the placed house's town, and four by `ClosestTownFromTile`'s
    // nearest-town search over the one town's position: `Town::Get(id)` through the one
    // binding of `OpenTTDTownOwnerByID`, which the fixture counts.
    assert_eq!(
        with(|w| (w.owner_reads, w.map_reads)),
        (5, 1),
        "placement: reads"
    );
    assert_eq!(
        (cost, with(|w| (w.landscape_clears, w.clears, w.animations))),
        (true, (4, 4, 4)),
        "placement: success, (landscape clears, clears, animations)"
    );
    let writes = with(|w| w.writes.iter().map(|w| (w[0], w[2])).collect::<Vec<_>>());
    assert_eq!(
        writes,
        [(2080, 1), (2144, 2), (2081, 3), (2145, 4)],
        "placement: (tile, house) writes"
    );
    // SAFETY: The fixture's live owner; no borrow spans these reads.
    let (houses, ids) = unsafe { ((*owner).simulation.num_houses, (*owner).id_counts.clone()) };
    assert_eq!(
        (with(|w| w.population), houses),
        (10, 2),
        "placement: population, houses"
    );
    // `ChangePopulation`'s presentation, with `population_in_label` set, then each
    // `ClearMakeHouseTile`'s executed `CMD_LANDSCAPE_CLEAR`: `ClearTile_Clear`'s
    // `DoClearSquare`.
    assert_eq!(
        with(|w| std::mem::take(&mut w.presentation)),
        [
            Presentation::Window(Effect::InvalidateWindowData(
                WindowClass::WC_TOWN_VIEW,
                WindowNumber::from_base(0),
                0,
                false
            )),
            Presentation::UpdateVirtCoord(town_shell()),
            Presentation::Window(Effect::InvalidateWindowData(
                WindowClass::WC_TOWN_DIRECTORY,
                WindowNumber::from_base(0),
                1,
                false
            )),
            Presentation::ClearSquare(2080),
            Presentation::ClearSquare(2144),
            Presentation::ClearSquare(2081),
            Presentation::ClearSquare(2145),
        ],
        "placement: ChangePopulation presentation"
    );
    assert_eq!(ids, [1; 5], "placement: house id counts");
}

/// A skipped builtin lift tick observes neither owner nor map (`town_protocol.hpp` lines 347
/// to 352); the lift observation stays unreachable, so an eager read fails.
#[expect(
    unsafe_code,
    reason = "sets tick_counter on fixture services and calls house::animate with raw pointers"
)]
fn check_skipped_lift(leaves: &Leaves, services: *mut Services) {
    // SAFETY: The test's own services; no table reads them during this write.
    unsafe { (*services).tick_counter = second_tick };
    with(|w| (w.owner_reads, w.map_reads) = (0, 0));
    // `AnimateTile_Town` reads `GetHouseType` of a house tile: the fixture's centre becomes
    // house 2 in the map for the call, as `MakeHouseTile` leaves it, and then clear again.
    let tile = TileIndex::from_base(2080);
    let made = with_map(|map| {
        let made = (map.types.kind(tile), map.types.m8(tile));
        crate::tile_map::set_tile_type(map, tile, TileType::MP_HOUSE, || false);
        map.set_house_type(tile, 2);
        made
    });
    // SAFETY: Live fixture tables and owner.
    unsafe { house::animate(leaves, services, tile) };
    with_map(|map| {
        let _ = map
            .types
            .set_kind(tile, made.0.expect("a tile of the fixture map"));
        let _ = map
            .types
            .set_m8(tile, made.1.expect("a tile of the fixture map"));
    });
    assert_eq!(
        with(|w| (w.owner_reads, w.map_reads)),
        (0, 0),
        "skipped lift: reads"
    );
}

/// D1 observation 4 (`town_protocol.hpp` lines 353 to 361): ordinary growth binds its town
/// before walking the road; construction triggers reuse that context rather than resolve the
/// owner again.
#[expect(
    unsafe_code,
    reason = "sets road_bits and borrows the fixture Services record through its raw pointer"
)]
fn check_bound_growth(services: *mut Services, expand: impl Fn(u8)) {
    // SAFETY: The test's own services; no table reads them during these writes.
    unsafe {
        (*services).road_bits = road_at_centre;
    }
    // The centre road of road type 0 the services report is also in the map the in-place
    // road readers see: `MP_ROAD`, `RoadTileType::Normal` and road type 0 in m4.
    // SAFETY: As above.
    let world = crate::map_func::World::new(unsafe { &*services });
    let _ = world.types.set_kind(
        TileIndex::from_base(2080),
        crate::tile_type::TileType::MP_ROAD.to_underlying() << 4,
    );
    let _ = world.types.set_m4(TileIndex::from_base(2080), 0);
    with(|w| {
        w.writes.clear();
        w.animations = 0;
        w.house_count = 1;
        (w.owner_reads, w.map_reads) = (0, 0);
    });
    sync_specs();
    expand(1);
    assert_eq!(
        with(|w| (w.writes.len(), w.animations, w.owner_reads, w.map_reads)),
        (1, 1, 1, 1),
        "bound growth: writes, animations, owner reads, map reads"
    );
}

#[test]
fn protocol_matches_fixture_checks() {
    protocol_checks(true);
}

/// A build without assertions runs the same protocol to the same state: in particular
/// `ClearMakeHouseTile` executes its `CMD_LANDSCAPE_CLEAR` before, not inside, the
/// assertion of its success, so `check_placement` still sees the four clears.
#[test]
fn protocol_matches_fixture_checks_without_assertions() {
    if crate::services_assert::isolate_test_check(
        "town::protocol_tests::protocol_matches_fixture_checks_without_assertions",
        evaluated_and_failed,
    ) {
        return;
    }
    protocol_checks(false);
}

/// The failure entry of a build without assertions, where none may be evaluated.
extern "C" fn evaluated_and_failed(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    panic!("an assertion was evaluated and failed");
}

/// The fixture's protocol checks in order, each from the state the previous left, with the
/// map and, where `assertions` is unset, the process-wide policy asserting as it says.
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "saves and restores BUILDING_COUNTS, rebinds fixture services, and frees fixture allocations"
)]
fn protocol_checks(assertions: bool) {
    let _temp_store = crate::newgrf_spritegroup::temp_store_lock();
    let _guard = super::tests::GLOBAL_LOCK.lock().unwrap();
    // Commands the protocol reaches run nested, without the top-level money steps.
    crate::command::openttd_rust_command_enter();
    // Process-wide registry scalar serialized by the lock.
    let saved_mask = crate::type_registry::exchange_roadtypes_road(RoadTypes::EMPTY);
    let saved_year = crate::timer_game_common::calendar_year();
    let saved_date = crate::timer_game_common::calendar_date();
    crate::timer_game_common::set_calendar_year(
        crate::timer_game_calendar::CalendarYear::from_base(1950),
    );
    crate::timer_game_common::set_calendar_date(
        crate::timer_game_calendar::CalendarDate::from_base(0),
    );
    // Preserve the process-wide game counters around the isolated fixture.
    // SAFETY: Serialized by the lock; no view of the counters is live.
    let saved_counts = unsafe {
        let counts = &mut *BUILDING_COUNTS.get();
        let saved = (counts.ids.clone(), counts.classes.clone());
        counts.ids.resize(saved.0.len().max(5), 0);
        counts.classes.resize(saved.1.len().max(2), 0);
        saved
    };
    // The tile arrays stay allocated until the test ends.
    let _map = fixture_map(assertions);
    if !assertions {
        crate::services_assert::bind_test_table(crate::test_tables::SHARED.not_reached, false);
    }
    let owner = fixture_owner();
    SPECS.with(|specs| {
        *specs.borrow_mut() = Some(crate::house::fixture::Specs::install(fixture_specs()));
    });
    let regions = Box::into_raw(Box::new(crate::water_regions::Regions::new(64, 64)));
    install_water(regions);
    let services = fixture_services();
    let leaves = fixture_leaves(services);
    let (resolver, animation) = install_callbacks(services, leaves);
    let restore = RestoreCallbacks(resolver, animation);
    let expand = |modes: u8| {
        let mut engine = engine(leaves, services);
        engine.build_road = build_road;
        let t = TownID::from_base(0);
        engine
            .bind(t)
            .expand_town(t, 1, TownExpandModes::from_base(modes));
    };

    check_expansions(owner, expand);
    unmake_houses();
    check_rebuilds(owner, leaves, services);
    unmake_houses();
    check_placement(owner, leaves, services);
    unmake_houses();
    check_skipped_lift(leaves, services);
    unmake_houses();
    check_bound_growth(services, expand);
    unmake_houses();

    drop(restore);
    SPECS.with(|specs| specs.borrow_mut().take());
    // SAFETY: Serialized by the lock; the fixture's tables are restored or unused hereafter.
    unsafe {
        let counts = &mut *BUILDING_COUNTS.get();
        (counts.ids, counts.classes) = saved_counts;
        (*services).town_count = no_towns;
        (*services).town_next_id = no_next_town;
        spatial::openttd_rust_town_rebuild_index(services);
        drop(Box::from_raw(regions));
    }
    crate::type_registry::exchange_roadtypes_road(saved_mask);
    crate::timer_game_common::set_calendar_year(saved_year);
    crate::timer_game_common::set_calendar_date(saved_date);
    crate::command::openttd_rust_command_leave();
    OWNER.set(ptr::null_mut());
    // SAFETY: Created by `fixture_owner`; no table or index refers to it any more.
    drop(unsafe { Box::from_raw(owner) });
}
