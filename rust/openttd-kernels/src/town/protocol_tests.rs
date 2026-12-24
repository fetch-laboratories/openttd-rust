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

use super::record::fixture::TestTowns;
use super::*;
use crate::road_type::RoadTypes;
use crate::services::{CommandCost, CommandCostStorage};
use crate::test_kit::leak;
use crate::test_tables::{
    ANIMATION, CATCHMENT, COMMAND_COSTS, COMMANDS, LANDSCAPE, LANDSCAPE_TILES, MOVEMENT, SHARED,
    TOWN_LEAVES, const_default0, const_default1, const_false0,
};
use crate::window_func::testing::Effect;
use std::cell::{Cell, RefCell};
use std::ptr;

/// The fixture's `TownProtocolWorld`: observable counters and settings.
#[derive(Default)]
struct World {
    population: u32,
    draws: u32,
    company: u32,
    square_clears: u32,
    /// The tiles marked dirty.
    dirty: u32,
    /// The house that has a lift.
    lift_house: Option<u16>,
    house_callback: bool,
    clear_fails: bool,
    placing: bool,
    house_class: u16,
    roads: u32,
    clears: u32,
    animations: u32,
    landscape_clears: u32,
    house_count: u32,
    /// The owner's houses and zone radii at the last clear.
    seen: (u32, [u32; 5]),
    /// The houses made, as (tile, house), each seen at the redraw that follows it.
    writes: Vec<(u32, u32)>,
    presentation: Vec<Presentation>,
}
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static WORLD: RefCell<World> = RefCell::new(World::default());
    static OWNER: Cell<*mut Town> = const { Cell::new(ptr::null_mut()) };
    static GROUPS: Cell<*const crate::newgrf_spritegroup::Services> =
        const { Cell::new(ptr::null()) };
    /// `_settings_client.gui.population_in_label`.
    static LABEL: Cell<bool> = const { Cell::new(true) };
}
fn with<R>(f: impl FnOnce(&mut World) -> R) -> R {
    WORLD.with(|world| f(&mut world.borrow_mut()))
}
fn owner() -> *mut Town {
    OWNER.get()
}

/// The fixture's five house specs, of which the first `house_count` are enabled: every
/// zone and climate, not overridden, probability 1, years 0 to 5000; house 2 a 1x1 house of no class and no population, as
/// house 0 is a 1x1 house, and the others 2x2 houses of the fixture's class with
/// population 10. Each answers callback 0x17's bit 3, and its bit 0 where the fixture
/// says; all have a default sprite group and no file.
fn fixture_specs() -> Vec<HouseSpec> {
    let (count, class, callback, lift) =
        with(|w| (w.house_count, w.house_class, w.house_callback, w.lift_house));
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
            if lift == Some(house) {
                spec.building_flags = spec.building_flags.with(BuildingFlags::from_element(
                    crate::house::BuildingFlag::IsAnimated,
                ));
            }
            spec.callback_mask = crate::newgrf_callbacks::HouseCallbackMasks::from_base(
                (1 << 3) | u16::from(callback),
            );
            spec.grf_prop.set_sprite_group(
                crate::newgrf_commons::StandardSpriteGroup::Default,
                crate::newgrf_spritegroup::native_group(),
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
/// Give every tile of the fixture's map back its flat, empty clear ground, so that the next
/// check starts on the map the fixture's checks were written for.
fn reset_map() {
    with_map(|map| {
        let m = &map.types;
        for tile in crate::map_func::Map::iterate(m.count()) {
            let _ = (
                m.set_kind(tile, TileType::MP_CLEAR.to_underlying() << 4),
                m.set_m1(tile, 0),
                m.set_m2(tile, 0),
                m.set_m3(tile, 0),
                m.set_m4(tile, 0),
            );
            let _ = (
                m.set_m5(tile, 0),
                m.set_m6(tile, 0),
                m.set_m7(tile, 0),
                m.set_m8(tile, 0),
            );
        }
    });
}
/// Make the fixture's centre a completed house 2 of town 0, 255 years old.
fn make_old_house() {
    with_map(|map| {
        let tile = TileIndex::from_base(2080);
        crate::tile_map::set_tile_type(map, tile, TileType::MP_HOUSE, || false);
        map.set_town_index(tile, TownID::from_base(0));
        map.set_house_type(tile, 2);
        map.set_house_completed(tile, true);
        let _ = map.types.set_m5(tile, 255);
    });
}
/// `MarkTileDirtyByTile`. The two writers whose tile it redraws at once, with no other call in
/// between, are recorded from the map: `ClearMakeHouseTile`'s `MakeHouseTile` and
/// `DoClearSquare`'s `MakeClear`. The synthetic map has no docking tiles and no water
/// neighbours.
extern "C" fn mark_dirty(tile: u32) {
    with(|w| w.dirty += 1);
    let index = TileIndex::from_base(tile);
    let (kind, house) = with_map(|map| {
        let kind = map.kind(index);
        let house = (kind == TileType::MP_HOUSE).then(|| {
            assert_eq!(map.get_town_index(index), TownID::from_base(0));
            u32::from(map.get_clean_house_type(index))
        });
        (kind, house)
    });
    with(|w| {
        if let Some(house) = house {
            w.writes.push((tile, house));
        }
        if kind == TileType::MP_CLEAR {
            w.square_clears += 1;
            w.presentation.push(Presentation::ClearSquare(tile));
        }
    });
}
#[expect(
    unsafe_code,
    reason = "reads population from the fixture's live owner pointer"
)]
extern "C" fn update_virt(town: *mut Town) {
    // SAFETY: The fixture's live owner; no other borrow spans this leaf.
    let population = unsafe { (*owner()).cache.population };
    with(|w| w.population = population);
    with(|w| w.presentation.push(Presentation::UpdateVirtCoord(town)));
}
/// A native presentation call or a square clear, in the order the code under test made
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Presentation {
    Window(crate::window_func::testing::Effect),
    UpdateVirtCoord(*mut Town),
    ClearSquare(u32),
}
fn window_call(effect: &crate::window_func::testing::Effect) {
    with(|w| w.presentation.push(Presentation::Window(*effect)));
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
extern "C" fn landscape_mark_dirty(tile: u32) {
    CLEARED_SQUARE.set(true);
    mark_dirty(tile);
}
/// The landscape command's one `cost.AddCost(clear_tile_proc(...))` per clear: count each
/// clear (a placement's tests apart, which clear no square) and apply its result.
#[expect(unsafe_code, reason = "reads the fixture's live owner")]
extern "C" fn landscape_add(cost: *mut CommandCost, other: *mut CommandCost) {
    // SAFETY: The fixture's live owner; two field-sized reads.
    let seen = unsafe {
        let cache = &raw const (*owner()).cache;
        ((*cache).num_houses, (*cache).squared_town_zone_radius)
    };
    with(|w| {
        let cleared_square = CLEARED_SQUARE.take();
        if w.placing && !cleared_square {
            w.landscape_clears += 1;
        } else {
            w.clears += 1;
        }
        w.seen = seen;
    });
    add(cost, other);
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
        unsafe { (*owner()).flags = TownFlags::from_base(0x88) };
    }
    crate::newgrf_spritegroup::ResolverResult::Monostate.into()
}
/// The sprite-group table of the last [`install_callbacks`].
extern "C" fn common() -> *const crate::newgrf_spritegroup::Services {
    GROUPS.get()
}

extern "C" fn first_tick() -> u64 {
    0
}
extern "C" fn second_tick() -> u64 {
    1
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

/// The fixture's town, in slot 0: 5 house IDs, 2 classes, centred on tile 2080 with radii of
/// 100.
fn fixture_owner(towns: &TestTowns) -> *mut Town {
    let owner = towns.add_at(0, |t| {
        t.cache.building_counts.id_count.resize(5, 0);
        t.cache.building_counts.class_count.resize(2, 0);
        t.xy = TileIndex::from_base(2080);
        t.cache.squared_town_zone_radius = [100; 5];
    });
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

/// The fixture's water services: no docking or water neighbours.
fn install_water(regions: *mut crate::water_regions::Regions) {
    REGIONS.set(regions);
    let mut water = crate::water::fixture();
    water.water_regions = water_regions;
    WATER_TABLE.set(leak(water));
}

/// `OpenTTDFixtureSharedServices` with the fixture's overrides: flat, empty ground without
/// roads, depots, bridges or stations.
fn fixture_services() -> *mut Services {
    /// The game loop runs the tile loop as `OWNER_NONE`, which may delete town houses.
    extern "C" fn owner_none() -> u8 {
        crate::company_type::Owner::OWNER_NONE.base()
    }
    let mut services = crate::services::fixture(ptr::null_mut(), random);
    services.current_company = owner_none;
    // Town roads and level crossings are disabled; growth uses the normal rate.
    services.settings = leak(crate::settings_type::SettingAddresses {
        allow_town_roads: leak(false),
        build_on_slopes: leak(false),
        town_growth_rate: leak(2),
        allow_town_level_crossings: leak(false),
        population_in_label: LABEL.with(Cell::as_ptr),
        ..crate::settings_type::SettingAddresses::NULL
    });

    let mut movement_world = SHARED;
    movement_world.map = crate::map_func::fixture::statics();
    let mut movement = MOVEMENT;
    movement.shared = leak(movement_world);
    services.movement = leak(movement);
    services.mark_dirty = mark_dirty;
    services.water_services = water_services;
    services.type_availability = road_types;
    services.station_catchment = station_catchment;
    services.map = crate::map_func::fixture::statics();
    let services = Box::into_raw(Box::new(services));
    SHARED_TABLE.set(services);
    // No stations exist, so placed houses find no nearby station.
    let mut catchment = CATCHMENT;
    catchment.shared = services;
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
    costs.money = const_default1;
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
    houses.cargogen_mode = const_default0;
    houses.place_houses = place_houses;
    let mut leaves = TOWN_LEAVES;
    leaves.shared = services;
    leaves.environment.editor = const_false0;
    leaves.environment.freeform_edges = const_false0;
    leaves.climate = const_default0;
    leaves.road_info = road_info;
    leaves.terraform_price = const_default0;
    leaves.exchange_company = exchange_company;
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
        // SAFETY: The test's own services, complete before this copy.
        callbacks.shared = ptr::from_ref(leak(unsafe { services.read() })).cast_mut();
    }
    let mut animation = ANIMATION;
    animation.shared = services;
    // The tables are leaked, so they outlive their installation.
    let callbacks = leak(callbacks);
    GROUPS.set(leak(
        crate::newgrf_spritegroup::native_table(evaluate).with_house(callbacks),
    ));
    (
        resolver::exchange(callbacks),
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
fn check_expansions(owner: *mut Town, expand: impl Fn(u8)) {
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
    unsafe { (*owner).cache.squared_town_zone_radius = [100; 5] };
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

/// `CmdExpandTown` with an amount of 0, as the scenario editor's buttons send it: one draw below
/// a tenth of the houses, plus 3, counts as houses while the town takes ten times as many
/// growth steps. Each step clears 13 tiles in vain, as above. The draw 0xABCDEF01 is 2 below 4.
#[expect(unsafe_code, reason = "sets and restores the owner's cache")]
fn check_random_expansion(owner: *mut Town, expand: impl FnOnce()) {
    // SAFETY: The fixture's live owner; no borrow spans these accesses, nor those below.
    let saved = unsafe {
        let saved = (
            (*owner).cache.num_houses,
            (*owner).cache.squared_town_zone_radius,
        );
        (*owner).cache.num_houses = 40;
        saved
    };
    let draws = with(|w| {
        w.clears = 0;
        w.clear_fails = true;
        std::mem::take(&mut w.draws)
    });
    expand();
    assert_eq!(
        with(|w| (w.draws, w.clears, w.seen, w.company)),
        (1, (2 + 3) * 10 * 13, (45, [81, 0, 25, 0, 9]), 7),
        "random amount: draws, clears, houses and radii meanwhile, company"
    );
    with(|w| {
        w.clear_fails = false;
        w.draws = draws;
    });
    // SAFETY: As above.
    unsafe {
        let cache = &raw mut (*owner).cache;
        assert_eq!(
            ((*cache).num_houses, (*cache).squared_town_zone_radius),
            (40, [81, 0, 16, 0, 4])
        );
        ((*cache).num_houses, (*cache).squared_town_zone_radius) = saved;
    }
}

/// A growing town rebuilds the expired house: one draw, clear, then `TryBuildTownHouse`
/// (`town_protocol.hpp` lines 311 to 327).
#[expect(
    unsafe_code,
    reason = "reads and mutates the fixture owner and invokes house::tile_loop with raw pointers"
)]
fn check_rebuilds(owner: *mut Town, leaves: &Leaves, services: *const Services) {
    with(|w| w.presentation.clear());
    LABEL.set(false);
    let rebuild = move || {
        // House 2 is an unpopulated, completed old 1x1 house; its rebuild reaches
        // `TryBuildTownHouse`.
        make_old_house();
        // SAFETY: The fixture's live owner; no borrow spans these writes.
        unsafe {
            (*owner).time_until_rebuild = 1;
            (*owner).cache.num_houses += 1;
            (*owner).flags.set(TownFlag::IsGrowing);
        }
        // SAFETY: Live fixture tables and owner.
        unsafe { house::tile_loop(leaves, services, TileIndex::from_base(2080)) };
    };
    with(|w| w.house_callback = true);
    sync_specs();
    // SAFETY: The fixture's live owner; no borrow spans this write.
    unsafe { (&mut (*owner).cache.building_counts.id_count)[0] = u16::MAX };
    rebuild();
    assert_eq!(
        with(|w| (w.writes.len(), w.draws, w.company)),
        (0, 2, 7),
        "full house id: writes, draws, company"
    );
    assert_eq!(
        // SAFETY: The fixture's live owner; no borrow spans this read.
        unsafe { (*owner).time_until_rebuild },
        0xCD + 192
    );
    // SAFETY: As above.
    unsafe {
        (&mut (*owner).cache.building_counts.id_count)[0] = 0;
        (&mut (*owner).cache.building_counts.class_count)[1] = u16::MAX;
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
    unsafe { (&mut (*owner).cache.building_counts.class_count)[1] = 0 };
    with(|w| w.house_class = 0);
    sync_specs();
    rebuild();
    // SAFETY: As above.
    let (houses, flags) = unsafe { ((*owner).cache.num_houses, (*owner).flags) };
    assert_eq!(
        (houses, with(|w| (w.writes.len(), w.animations)), flags),
        (1, (1, 1), TownFlags::from_base(0x88)),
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
fn check_placement(owner: *mut Town, leaves: &Leaves, services: *mut Services) {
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
        spatial::openttd_rust_town_rebuild_index(services);
    }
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
    assert_eq!(
        (cost, with(|w| (w.landscape_clears, w.clears, w.animations))),
        (true, (4, 4, 4)),
        "placement: success, (landscape clears, clears, animations)"
    );
    let writes = with(|w| w.writes.clone());
    assert_eq!(
        writes,
        [(2080, 1), (2144, 2), (2081, 3), (2145, 4)],
        "placement: (tile, house) writes"
    );
    // SAFETY: The fixture's live owner; no borrow spans these reads.
    let (houses, ids) = unsafe {
        (
            (*owner).cache.num_houses,
            (*owner).cache.building_counts.id_count.clone(),
        )
    };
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
            Presentation::UpdateVirtCoord(owner),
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
    assert_eq!(ids[..], [1; 5], "placement: house id counts");
}

/// A skipped builtin lift tick draws, writes and marks nothing (`town_protocol.hpp` lines 347
/// to 352), over a house whose lift has no destination: the same call on a tick that is not
/// skipped draws one, moves the lift and marks the tile.
#[expect(
    unsafe_code,
    reason = "sets tick_counter on fixture services and calls house::animate with raw pointers"
)]
fn check_skipped_lift(leaves: &Leaves, services: *mut Services) {
    let tile = TileIndex::from_base(2080);
    with(|w| w.lift_house = Some(2));
    sync_specs();
    make_old_house();
    let lift = || with_map(|map| (map.types.m6(tile), map.types.m7(tile)));
    let animate = |tick: extern "C" fn() -> u64| {
        with(|w| w.dirty = 0);
        let draws = with(|w| w.draws);
        // SAFETY: The test's own services; no table reads them during this write.
        unsafe { (*services).tick_counter = tick };
        // SAFETY: Live fixture tables and owner.
        unsafe { house::animate(leaves, services, tile) };
        with(|w| (w.draws - draws, w.dirty))
    };
    let at_rest = lift();
    assert_eq!(animate(second_tick), (0, 0), "skipped lift: draws, dirty");
    assert_eq!(lift(), at_rest, "skipped lift: the lift's fields");
    assert_eq!(animate(first_tick), (1, 1), "lift: draws, dirty");
    assert_ne!(lift(), at_rest, "lift: the lift's fields");
    // SAFETY: As above.
    unsafe { (*services).tick_counter = second_tick };
    with(|w| w.lift_house = None);
}

/// D1 observation 4 (`town_protocol.hpp` lines 353 to 361): ordinary growth binds its town
/// before walking the road; construction triggers reuse that context.
#[expect(
    unsafe_code,
    reason = "sets road_bits and borrows the fixture Services record through its raw pointer"
)]
fn check_bound_growth(services: *mut Services, expand: impl Fn(u8)) {
    // The centre is a road of road type 0 with a north-western road bit: `MP_ROAD`,
    // `RoadTileType::Normal` and the bit in m5, and road type 0 in m4.
    // SAFETY: As above.
    let world = crate::map_func::World::new(unsafe { &*services });
    let _ = world.types.set_kind(
        TileIndex::from_base(2080),
        crate::tile_type::TileType::MP_ROAD.to_underlying() << 4,
    );
    let _ = world.types.set_m4(TileIndex::from_base(2080), 0);
    let _ = world.types.set_m5(
        TileIndex::from_base(2080),
        RoadBits::ROAD_NW.to_underlying(),
    );
    with(|w| {
        w.writes.clear();
        w.animations = 0;
        w.house_count = 1;
    });
    sync_specs();
    expand(1);
    assert_eq!(
        with(|w| (w.writes.len(), w.animations)),
        (1, 1),
        "bound growth: writes, animations"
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
    let _guard = super::tests::GLOBAL_LOCK.lock().unwrap();
    let _temp_store = crate::newgrf_spritegroup::temp_store_lock();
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
    // The fixture's 64x64 map: flat, empty clear ground, installed for this thread and
    // restored when `_map` drops; its readers assert where `assertions` is set.
    let _map = crate::map_func::fixture::TestMap::with_assertions(6, 6, assertions);
    if !assertions {
        crate::services_assert::bind_test_table(crate::test_tables::SHARED.not_reached, false);
    }
    let towns = TestTowns::new();
    let owner = fixture_owner(&towns);
    SPECS.with(|specs| {
        *specs.borrow_mut() = Some(crate::house::fixture::Specs::install(fixture_specs()));
    });
    let regions = Box::into_raw(Box::new(crate::water_regions::Regions::new(64, 64)));
    install_water(regions);
    let services = fixture_services();
    let leaves = fixture_leaves(services);
    let (resolver, animation) = install_callbacks(services, leaves);
    let restore = RestoreCallbacks(resolver, animation);
    let expand_by = |amount: u32, modes: u8| {
        let mut engine = engine(leaves, services);
        engine.build_road = build_road;
        let t = TownID::from_base(0);
        engine
            .bind(owner)
            .expand_town(t, amount, TownExpandModes::from_base(modes));
    };
    let expand = |modes: u8| expand_by(1, modes);

    check_expansions(owner, expand);
    check_random_expansion(owner, || expand_by(0, 2));
    reset_map();
    check_rebuilds(owner, leaves, services);
    reset_map();
    check_placement(owner, leaves, services);
    reset_map();
    check_skipped_lift(leaves, services);
    reset_map();
    check_bound_growth(services, expand);
    reset_map();

    drop(restore);
    SPECS.with(|specs| specs.borrow_mut().take());
    // SAFETY: Serialized by the lock; the fixture's tables are restored or unused hereafter.
    unsafe {
        let counts = &mut *BUILDING_COUNTS.get();
        (counts.ids, counts.classes) = saved_counts;
        drop(towns);
        spatial::openttd_rust_town_rebuild_index(services);
        drop(Box::from_raw(regions));
    }
    crate::type_registry::exchange_roadtypes_road(saved_mask);
    crate::timer_game_common::set_calendar_year(saved_year);
    crate::timer_game_common::set_calendar_date(saved_date);
    crate::command::openttd_rust_command_leave();
    OWNER.set(ptr::null_mut());
}

/// A house of a file, the first past the original ones: only those run `NewHouseTileLoop`.
const GRF_HOUSE: HouseID = crate::house::NEW_HOUSE_OFFSET;

/// The spec of [`GRF_HOUSE`] with `group` as its one group, a file of version 8, a
/// processing time of 5 and `mask` as its callbacks.
#[expect(unsafe_code, reason = "changes the installed spec of the house")]
fn install_house_group(
    group: *const crate::newgrf_spritegroup::SpriteGroup,
    mask: crate::newgrf_callbacks::HouseCallbackMasks,
) {
    let mut file = crate::newgrf::GRFFile::new();
    file.grf_version = 8;
    let hs = HouseSpec::get(GRF_HOUSE);
    // SAFETY: The spec the test installed, which no reference reaches.
    unsafe {
        (*hs)
            .grf_prop
            .set_sprite_group(crate::newgrf_commons::StandardSpriteGroup::Default, group);
        (*hs).grf_prop.props.grffile = Box::into_raw(Box::new(file)).cast();
        (*hs).callback_mask = mask;
        (*hs).processing_time = 5;
    }
}

/// `NewHouseTileLoop` of a single-tile house. A random group for the `TileLoop` trigger takes
/// bit 0 of the draw and leaves the other bits and the `TileLoopNorth` trigger, which waits
/// for a group that asks for it. Callback 0x21 leaves the house standing for a false answer,
/// and the loop then sets its processing time; a true answer clears it. A house with
/// processing time left counts it down and asks nothing.
#[test]
#[expect(
    unsafe_code,
    reason = "runs the tile loop over the fixture's tables and restores the building counts"
)]
fn the_house_tile_loop_reseeds_and_destroys_as_the_original() {
    use crate::newgrf_callbacks::{HouseCallbackMask, HouseCallbackMasks};
    use crate::newgrf_spritegroup::{
        CallbackResultSpriteGroup, RandomizedSpriteGroup, RandomizedSpriteGroupCompareMode,
        SpriteGroup, SpriteGroupID, VarSpriteGroupScope, native_group,
    };
    let _guard = super::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _temp_store = crate::newgrf_spritegroup::temp_store_lock();
    // SAFETY: Serialized by the lock; no view of the counters is live.
    let saved_counts = unsafe {
        let counts = &mut *BUILDING_COUNTS.get();
        let saved = (counts.ids.clone(), counts.classes.clone());
        counts
            .ids
            .resize(saved.0.len().max(usize::from(GRF_HOUSE) + 1), 0);
        counts.classes.resize(saved.1.len().max(2), 0);
        saved
    };
    let map = crate::map_func::fixture::TestMap::new(6, 6);
    let towns = TestTowns::new();
    let owner = fixture_owner(&towns);
    // The single-tile house 2 of the fixture, as a file's.
    let mut specs = fixture_specs();
    specs.resize(usize::from(GRF_HOUSE), HouseSpec::EMPTY);
    specs.push(specs[2].clone());
    let specs = crate::house::fixture::Specs::install(specs);
    let regions = Box::into_raw(Box::new(crate::water_regions::Regions::new(64, 64)));
    install_water(regions);
    let services = fixture_services();
    let leaves = fixture_leaves(services);
    let (resolver, animation) = install_callbacks(services, leaves);
    let restore = RestoreCallbacks(resolver, animation);
    let tile = TileIndex::from_base(2080);
    // SAFETY: The fixture's live owner; no borrow spans this write.
    unsafe {
        (*owner).time_until_rebuild = u16::MAX;
        (*owner).cache.num_houses = 1;
        let ids = &mut (*owner).cache.building_counts.id_count;
        ids.resize(usize::from(GRF_HOUSE) + 1, 0);
    }
    let run = |time, bits| {
        make_old_house();
        with_map(|m| {
            m.set_house_type(tile, GRF_HOUSE);
            m.set_house_processing_time(tile, time);
            m.set_house_random_bits(tile, bits);
            m.set_house_random_triggers(tile, crate::house_type::HouseRandomTriggers::from_base(0));
        });
        // SAFETY: Live fixture tables and owner.
        unsafe { house::tile_loop(leaves, services, tile) };
        with_map(|m| {
            m.is_tile_type(tile, TileType::MP_HOUSE).then(|| {
                (
                    m.get_house_processing_time(tile),
                    m.get_house_random_bits(tile),
                    m.get_house_random_triggers(tile).base(),
                )
            })
        })
    };

    let random = leak(RandomizedSpriteGroup {
        base: SpriteGroup::of::<RandomizedSpriteGroup>(SpriteGroupID::Invalid),
        var_scope: VarSpriteGroupScope::VSG_SCOPE_SELF,
        cmp_mode: RandomizedSpriteGroupCompareMode::RSG_CMP_ANY,
        triggers: 1,
        count: 0,
        lowest_randbit: 0,
        groups: crate::industrytype::NativeVec::from_vec(vec![native_group(); 2]),
    });
    install_house_group(&raw const random.base, HouseCallbackMasks::from_base(0));
    // The draw is 0xABCDEF01.
    assert_eq!(run(0, 0xFE), Some((5, 0xFF, 2)));
    assert_eq!(run(0, 0x54), Some((5, 0x55, 2)));
    assert_eq!(run(3, 0xFE), Some((2, 0xFE, 0)));

    let destruction = HouseCallbackMasks::from_element(HouseCallbackMask::Destruction);
    for (answer, left) in [(0, Some((5, 0xFE, 3))), (1, None)] {
        let group = leak(CallbackResultSpriteGroup {
            base: SpriteGroup::of::<CallbackResultSpriteGroup>(SpriteGroupID::Invalid),
            result: answer,
        });
        install_house_group(&raw const group.base, destruction);
        assert_eq!(run(0, 0xFE), left);
        assert_eq!(run(1, 0xFE), Some((0, 0xFE, 0)));
    }

    drop(restore);
    drop(specs);
    drop(map);
    // SAFETY: Serialized by the lock; the fixture's tables are restored or unused hereafter.
    unsafe {
        let counts = &mut *BUILDING_COUNTS.get();
        (counts.ids, counts.classes) = saved_counts;
        drop(towns);
        drop(Box::from_raw(regions));
    }
    OWNER.set(ptr::null_mut());
}
