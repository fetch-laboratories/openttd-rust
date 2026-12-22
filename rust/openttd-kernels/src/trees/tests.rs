/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Unit tests of the tree handling bodies (`tree_cmd.cpp`).
#![deny(unsafe_code)]

use super::*;
use crate::map_func::BaseTileLayout;
use crate::table::strings::STR_ERROR_CLEARING_LIMIT_REACHED;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Event {
    Draw,
    Progress,
    Total(u32),
    Write(&'static str, u32),
    Dirty(u32),
    Zone(u32, u8),
    Sound(u16),
    Assert,
    Error(u32),
    Expense(u8, i64),
    Authority(u32),
}

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static BASE: Cell<*mut BaseTileLayout> = const { Cell::new(std::ptr::null_mut()) };
    static LOG: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static RANDOM: Cell<u32> = const { Cell::new(0) };
    /// Draws served before `RANDOM`, in order; the last one writes `DRAWN` to stderr.
    static DRAWS: RefCell<std::collections::VecDeque<u32>> =
        const { RefCell::new(std::collections::VecDeque::new()) };
    static PROGRESS: Cell<usize> = const { Cell::new(0) };
    static ABORT_AT: Cell<usize> = const { Cell::new(0) };
    static PLANTED_GROUND: Cell<Option<u8>> = const { Cell::new(None) };
    /// The finance table's company pool: company 0 while a test gives it finances.
    static FINANCE_POOL: Cell<*mut crate::test_kit::TestCompanies> = const { Cell::new(std::ptr::null_mut()) };
    /// The shared table's company pool: company 0 while a test makes it valid.
    static VALID_POOL: Cell<*mut crate::test_kit::TestCompanies> = const { Cell::new(std::ptr::null_mut()) };
    static CLIMATE: Cell<u8> = const { Cell::new(0) };
    static PLACER: Cell<u8> = const { Cell::new(1) };
    static EXTRA: Cell<u8> = const { Cell::new(2) };
    static FREEFORM: Cell<bool> = const { Cell::new(true) };
    static HEIGHT_LIMIT: Cell<u8> = const { Cell::new(15) };
    static AUTHORITY: Cell<u8> = const { Cell::new(20) };
    static SNOW_LINE: Cell<u8> = const { Cell::new(4) };
    static TOWN: Cell<*mut crate::town::State> = const { Cell::new(std::ptr::null_mut()) };
    static COMMANDS: Cell<*const CommandServices> = const { Cell::new(std::ptr::null()) };
}
fn log(event: Event) {
    LOG.with_borrow_mut(|l| l.push(event));
}
pub(crate) fn events() -> Vec<Event> {
    LOG.with_borrow_mut(std::mem::take)
}

/// A 64x64 (or larger) map of real tile bytes. The tree and clear writer mocks store
/// the fields `tree_map.h` and `clear_map.h` store.
pub(crate) struct TestMap {
    _map: crate::map_func::fixture::TestMap,
}
impl Drop for TestMap {
    fn drop(&mut self) {
        BASE.set(std::ptr::null_mut());
    }
}
pub(crate) fn install(log_x: u32, kind: TileType, assertions: bool) -> TestMap {
    let mut map = crate::map_func::fixture::TestMap::with_assertions(log_x, log_x, assertions);
    map.fill_tile_type(kind);
    BASE.set(map.base_mut_ptr());
    LOG.with_borrow_mut(Vec::clear);
    PROGRESS.set(0);
    ABORT_AT.set(0);
    RANDOM.set(0);
    PLANTED_GROUND.set(None);
    TestMap { _map: map }
}
#[expect(
    unsafe_code,
    reason = "offsets and mutably dereferences the installed test map base pointer"
)]
fn edit(tile: TileIndex, f: impl FnOnce(&mut BaseTileLayout)) {
    // SAFETY: The installed test map; no other reference to the tile is live.
    f(unsafe { &mut *BASE.get().add(tile.base() as usize) });
}
#[expect(
    unsafe_code,
    reason = "offsets and dereferences the installed test map base pointer"
)]
fn byte(tile: TileIndex, f: impl FnOnce(&BaseTileLayout) -> u8) -> u8 {
    // SAFETY: As `edit`.
    f(unsafe { &*BASE.get().add(tile.base() as usize) })
}
fn set_type(b: &mut BaseTileLayout, kind: TileType) {
    b.kind = (kind.to_underlying() << 4) | (b.kind & 0x0f);
}
fn clear(tile: TileIndex, ground: ClearGround, density: u8) {
    edit(tile, |b| {
        set_type(b, TileType::MP_CLEAR);
        b.m5 = (ground.to_underlying() << 2) | density;
        b.m3 = 0;
    });
}
pub(crate) fn tree(
    tile: TileIndex,
    r#type: TreeType,
    count: u8,
    growth: TreeGrowthStage,
    ground: TreeGround,
) {
    edit(tile, |b| {
        set_type(b, TileType::MP_TREES);
        b.m3 = r#type.to_underlying();
        b.m2 = (u16::from(ground.to_underlying()) << 6) | (3 << 4);
        b.m5 = ((count - 1) << 6) | growth.to_underlying();
    });
}
fn tree_ground(tile: TileIndex) -> TreeGround {
    TreeGround::from_underlying(byte(tile, |b| u8::try_from((b.m2 >> 6) & 7).unwrap()))
}
pub(crate) fn growth(tile: TileIndex) -> TreeGrowthStage {
    TreeGrowthStage::from_underlying(byte(tile, |b| b.m5 & 7))
}

extern "C" fn random(_: *mut c_void) -> u32 {
    log(Event::Draw);
    DRAWS
        .with_borrow_mut(|draws| {
            let draw = draws.pop_front()?;
            if draws.is_empty() {
                eprintln!("{DRAWN}");
            }
            Some(draw)
        })
        .unwrap_or_else(|| RANDOM.get())
}
/// What `random` writes when it serves the last queued draw.
const DRAWN: &str = "trees test: last queued draw served";
extern "C" fn dirty(tile: u32) {
    log(Event::Dirty(tile));
}
extern "C" fn set_zone(tile: u32, zone: u8) {
    log(Event::Zone(tile, zone));
}
extern "C" fn make_shore(tile: u32) {
    log(Event::Write("shore", tile));
}
extern "C" fn make_snow(tile: u32, _: u32) {
    log(Event::Write("snow", tile));
}
extern "C" fn sound(_: u32, id: u16) {
    log(Event::Sound(id));
}
extern "C" fn record_assert(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    log(Event::Assert);
}
extern "C" fn tick_counter() -> u64 {
    0
}
extern "C" fn max_xy() -> u32 {
    63
}
extern "C" fn current_company() -> u8 {
    0
}
/// `f` of this thread's leaked pool in `key`, made empty on first use.
#[expect(unsafe_code, reason = "reborrows the thread's leaked pool")]
fn with_pool<R>(
    key: &'static std::thread::LocalKey<Cell<*mut crate::test_kit::TestCompanies>>,
    f: impl FnOnce(&mut crate::test_kit::TestCompanies) -> R,
) -> R {
    if key.get().is_null() {
        key.set(crate::test_kit::TestCompanies::new().leak());
    }
    // SAFETY: The thread's leaked pool, borrowed for this call only.
    f(unsafe { &mut *key.get() })
}
/// Make company 0 valid in the shared table's pool, or not.
fn set_company_valid(valid: bool) {
    with_pool(&VALID_POOL, |pool| {
        if valid {
            pool.add(CompanyID::from_base(0), |_| {});
        } else {
            pool.remove(CompanyID::from_base(0));
        }
    });
}
extern "C" fn company_identity() -> *const crate::company_identity::Services {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static IDENTITY: &'static crate::company_identity::Services =
            with_pool(&VALID_POOL, |pool| pool.identity(&crate::test_tables::COMPANY_IDENTITY));
    }
    IDENTITY.with(|i| *i)
}
extern "C" fn clear_square(tile: u32, _: crate::clear_map::ClearGround, _: u32) {
    log(Event::Write("clear_square", tile));
}
extern "C" fn water_services() -> *const crate::water::WaterServices {
    #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
    thread_local! { static WATER: crate::water::WaterServices = {
        let mut water = crate::water::fixture();
        water.clear = Box::leak(Box::new(crate::ground::ClearServices {
            make_clear: clear_square,
            ..crate::test_tables::CLEAR_GROUND
        }));
        water
    }; }
    WATER.with(std::ptr::from_ref)
}
extern "C" fn town_count() -> usize {
    usize::from(!TOWN.get().is_null())
}
extern "C" fn town_next_id(from: u32) -> u32 {
    if from == 0 && !TOWN.get().is_null() {
        0
    } else {
        u32::MAX
    }
}
extern "C" fn town_owner_by_id(_: u32) -> *mut crate::town::State {
    TOWN.get()
}
extern "C" fn town_by_id(_: u32) -> *mut TownHandle {
    std::ptr::without_provenance_mut(0x40)
}
extern "C" fn town_owner(_: *const TownHandle) -> *mut crate::town::State {
    TOWN.get()
}
extern "C" fn town_index(_: *const TownHandle) -> u16 {
    0
}
extern "C" fn dirty_authority(town: u32) {
    log(Event::Authority(town));
}

fn settings() -> &'static crate::settings_type::SettingAddresses {
    Box::leak(Box::new(crate::settings_type::SettingAddresses {
        landscape: CLIMATE.with(Cell::as_ptr).cast_const(),
        tree_placer: PLACER.with(Cell::as_ptr).cast_const(),
        extra_tree_placement: EXTRA.with(Cell::as_ptr).cast_const(),
        freeform_edges: FREEFORM.with(Cell::as_ptr).cast_const(),
        map_height_limit: HEIGHT_LIMIT.with(Cell::as_ptr).cast_const(),
        dist_local_authority: AUTHORITY.with(Cell::as_ptr).cast_const(),
        snow_line_height: SNOW_LINE.with(Cell::as_ptr).cast_const(),
        ..crate::settings_type::SettingAddresses::NULL
    }))
}
pub(crate) fn shared() -> &'static Services {
    let fixture = crate::services::fixture(std::ptr::null_mut(), random);
    Box::leak(Box::new(Services {
        settings: settings(),
        movement: Box::leak(Box::new(crate::movement::MovementServices {
            ..crate::test_tables::MOVEMENT
        })),
        mark_dirty: dirty,
        set_tropic_zone: set_zone,
        make_shore,
        make_snow,
        play_sound: sound,
        water_services,
        tick_counter,
        map_max_x: max_xy,
        map_max_y: max_xy,
        current_company,
        company_identity,
        town_count,
        town_next_id,
        town_owner_by_id,
        town_by_id,
        town_owner,
        ..fixture
    }))
}

extern "C" fn trig(value: f32) -> f32 {
    value
}
#[expect(
    clippy::cast_possible_truncation,
    reason = "MakeTree's uint count and density in bitfields"
)]
extern "C" fn make_tree(tile: u32, r#type: u8, count: u32, growth: u8, ground: u8, density: u32) {
    log(Event::Write("make_tree", tile));
    let ground = PLANTED_GROUND.get().unwrap_or(ground);
    edit(TileIndex::from_base(tile), |b| {
        set_type(b, TileType::MP_TREES);
        b.m2 = (u16::from(ground) << 6) | ((density as u16) << 4);
        b.m3 = r#type;
        b.m5 = ((count as u8) << 6) | growth;
    });
}
#[expect(
    clippy::cast_possible_truncation,
    reason = "SetTreeGroundDensity's uint density in m2"
)]
extern "C" fn set_ground_density(tile: u32, ground: u8, density: u32) {
    log(Event::Write("ground", tile));
    edit(TileIndex::from_base(tile), |b| {
        b.m2 = (b.m2 & !0x1f0) | (u16::from(ground) << 6) | ((density as u16) << 4);
    });
}
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "AddTreeCount's m5() += c << 6 of an int"
)]
extern "C" fn add_count(tile: u32, c: i32) {
    log(Event::Write("count", tile));
    edit(TileIndex::from_base(tile), |b| {
        b.m5 = b.m5.wrapping_add(((c as u8) & 3) << 6);
    });
}
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "AddTreeGrowth's m5() += a of an int"
)]
extern "C" fn add_growth(tile: u32, a: i32) {
    log(Event::Write("add_growth", tile));
    edit(TileIndex::from_base(tile), |b| {
        b.m5 = (b.m5 & !7) | (b.m5.wrapping_add(a as u8) & 7);
    });
}
extern "C" fn set_growth(tile: u32, g: u8) {
    log(Event::Write("set_growth", tile));
    edit(TileIndex::from_base(tile), |b| b.m5 = (b.m5 & !7) | g);
}
#[expect(
    clippy::cast_possible_truncation,
    reason = "MakeClear's uint density in m5"
)]
extern "C" fn make_clear(tile: u32, g: u8, density: u32) {
    log(Event::Write("clear", tile));
    clear(
        TileIndex::from_base(tile),
        ClearGround::from_underlying(g),
        density as u8,
    );
}
extern "C" fn progress() -> bool {
    log(Event::Progress);
    PROGRESS.set(PROGRESS.get() + 1);
    PROGRESS.get() == ABORT_AT.get()
}
extern "C" fn progress_total(total: u32) -> bool {
    log(Event::Total(total));
    PROGRESS.set(PROGRESS.get() + 1);
    PROGRESS.get() == ABORT_AT.get()
}
pub(crate) fn services() -> &'static TreeServices {
    Box::leak(Box::new(TreeServices {
        add_count,
        add_growth,
        authority: Box::leak(Box::new(crate::town::AuthorityServices { town_index })),
        cos: trig,
        make_clear,
        make_tree,
        progress,
        progress_total,
        set_ground_density,
        set_growth,
        sin: trig,
        town: Box::leak(Box::new(crate::town::Leaves {
            dirty_authority,
            ..crate::test_tables::TOWN_LEAVES
        })),
    }))
}
pub(crate) fn trees() -> Trees<'static> {
    Trees {
        t: services(),
        s: shared(),
    }
}

extern "C" fn error(_: *mut CommandCost, message: u32) {
    log(Event::Error(message));
}
extern "C" fn expense_money(_: *mut CommandCost, expense: u8, money: i64) {
    log(Event::Expense(expense, money));
}
fn commands(s: &'static Services) -> &'static CommandServices {
    Box::leak(Box::new(CommandServices {
        finance: Box::leak(Box::new(crate::company::FinanceServices {
            pool: with_pool(&FINANCE_POOL, |pool| pool.slot()),
            ..crate::test_tables::FINANCE
        })),
        cost: Box::leak(Box::new(crate::services::CommandCostServices {
            error,
            expense_money,
            ..crate::test_tables::COMMAND_COSTS
        })),
        shared: s,
        ..crate::test_tables::COMMANDS
    }))
}
/// Run `CmdPlantTree` from `start_tile` to `tile`.
fn plant(
    c: &Trees<'static>,
    flags: DoCommandFlags,
    tile: TileIndex,
    start_tile: TileIndex,
    tree_to_plant: TreeType,
    diagonal: bool,
) {
    let commands = commands(c.s);
    let args = PlantTreeArgs {
        tile: tile.base(),
        start_tile: start_tile.base(),
        tree_to_plant: tree_to_plant.to_underlying(),
        diagonal,
    };
    cmd_plant_tree(
        c,
        commands,
        flags,
        &args,
        Cost(std::ptr::null_mut(), commands.cost),
    );
}
/// Set `_price[PR_BUILD_TREES]` and `_price[PR_CLEAR_TREES]` for the guarded test.
fn set_prices(build: i64, clear: i64) {
    crate::company::testing::set_price(crate::economy_type::Price::PR_BUILD_TREES, build);
    crate::company::testing::set_price(crate::economy_type::Price::PR_CLEAR_TREES, clear);
}
/// Set `_game_mode`, returning the previous mode.
fn set_mode(mode: GameMode) -> GameMode {
    let previous = crate::session::game_mode();
    crate::session::set_game_mode(mode);
    previous
}
/// Company 0's finances in the finance table's pool, with the limits, until the guard drops.
fn finances(tree_limit: u32, clear_limit: u32) -> CompanyFinances {
    let c = with_pool(&FINANCE_POOL, |pool| {
        pool.add(CompanyID::from_base(0), |c| {
            c.finances.tree_limit = tree_limit;
            c.finances.clear_limit = clear_limit;
        })
    });
    CompanyFinances(c)
}
/// Company 0, present in the finance table's pool while this lives.
struct CompanyFinances(crate::company::CompanyRef);
impl CompanyFinances {
    /// The company's tree limit.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    fn tree_limit(&self) -> u32 {
        // SAFETY: The leaked record.
        unsafe { (*self.0.finances()).tree_limit }
    }
}
impl Drop for CompanyFinances {
    fn drop(&mut self) {
        with_pool(&FINANCE_POOL, |pool| pool.remove(CompanyID::from_base(0)));
    }
}
pub(crate) fn loop_settings(climate: LandscapeType, extra: ExtraTreePlacement) -> LoopSettings {
    LoopSettings {
        size_x: 64,
        climate,
        extra,
        ambient: true,
        ambient_callback: false,
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "reads and writes the process-wide tree counter pointer under the global test lock"
)]
fn counter_full_byte_and_scale_domain() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let counter = openttd_rust_tree_counter();
    // SAFETY: The process-wide counter, serialized by the global test lock.
    let saved = unsafe { counter.read() };
    // 64x64 scales by 1 and 512x512 by 4.
    for (log_x, scale) in [(6, 1_u32), (9, 4)] {
        let _map = install(log_x, TileType::MP_CLEAR, true);
        let w = World::new(shared());
        for old in 0..=u8::MAX {
            // SAFETY: As above.
            unsafe { counter.write(old) };
            let wrapped = decrement_tree_counter(&w);
            // SAFETY: As above.
            let next = unsafe { counter.read() };
            assert_eq!(u32::from(next), (u32::from(old).wrapping_sub(scale)) & 255);
            assert_eq!(wrapped, u32::from(old) < scale);
        }
    }
    initialize_trees();
    // SAFETY: As above.
    assert_eq!(unsafe { counter.read() }, 0);

    // The game thread and the GUI thread share one counter: spawn and join serialize each
    // access as the native game-state mutex does. Thread-local storage would fail each step.
    // SAFETY: As above.
    unsafe { counter.write(37) };
    let (address, seen) = std::thread::spawn(|| {
        let counter = openttd_rust_tree_counter();
        // SAFETY: As above; the parent does not access the counter until this join.
        let seen = unsafe { counter.read() };
        let _map = install(6, TileType::MP_CLEAR, true);
        assert!(!decrement_tree_counter(&World::new(shared())));
        (counter as usize, seen)
    })
    .join()
    .unwrap();
    assert_eq!((address, seen), (counter as usize, 37));
    // SAFETY: As above.
    assert_eq!(unsafe { counter.read() }, 36);
    std::thread::spawn(initialize_trees).join().unwrap();
    // SAFETY: As above.
    assert_eq!(unsafe { counter.read() }, 0);
    // SAFETY: As above.
    unsafe { counter.write(saved) };
}

#[test]
fn tile_add_wrap_reads_freeform_edges() {
    let _map = install(6, TileType::MP_CLEAR, true);
    let w = World::new(shared());
    assert_eq!(
        tile_add_wrap(&w, TileIndex::from_base(65), -1, 0),
        TileIndex::INVALID_TILE
    );
    assert_eq!(
        tile_add_wrap(&w, TileIndex::from_base(65), 1, 1),
        TileIndex::from_base(130)
    );
    assert_eq!(
        tile_add_wrap(&w, TileIndex::from_base(65), 62, 0),
        TileIndex::INVALID_TILE
    );
    FREEFORM.set(false);
    assert_eq!(
        tile_add_wrap(&w, TileIndex::from_base(65), -1, 0),
        TileIndex::from_base(64)
    );
    FREEFORM.set(true);
}

#[test]
fn tree_tables_match_the_original() {
    // table/tree_land.h
    assert_eq!(TREE_BASE_BY_LANDSCAPE, [0, 12, 20, 32]);
    assert_eq!(TREE_COUNT_BY_LANDSCAPE, [12, 8, 12, 9]);
    // tree_map.h
    assert_eq!(
        [
            TREE_COUNT_TEMPERATE,
            TREE_COUNT_SUB_ARCTIC,
            TREE_COUNT_RAINFOREST,
            TREE_COUNT_SUB_TROPICAL,
            TREE_COUNT_TOYLAND
        ],
        [12, 8, 7, 4, 9]
    );
    // town_type.h
    assert_eq!(
        [
            crate::town_type::RATING_TREE_DOWN_STEP,
            crate::town_type::RATING_TREE_MINIMUM,
            crate::town_type::RATING_TREE_UP_STEP,
            crate::town_type::RATING_TREE_MAXIMUM
        ],
        [-35, -1000, 7, 220]
    );
    // IsInsideBS over each landscape's window.
    assert!(is_inside_bs(20, 20, 12) && is_inside_bs(31, 20, 12));
    assert!(!is_inside_bs(19, 20, 12) && !is_inside_bs(32, 20, 12));
}

// Headless semantic scenarios cannot click Abort during map generation. The
// aborting progress call is the last service: no draw, read or write follows it.
#[test]
fn generation_abort_returns_at_the_progress_call() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let saved = set_mode(GameMode::from_underlying(1));
    let _map = install(6, TileType::MP_TREES, true);
    ABORT_AT.set(1);
    assert!(place_trees_randomly(&trees()));
    assert_eq!(events(), [Event::Draw, Event::Progress]);

    PROGRESS.set(0);
    assert!(generate_trees(&trees()));
    assert_eq!(events(), [Event::Draw, Event::Total(6 * 63 + 2 * 1000)]);

    PROGRESS.set(0);
    ABORT_AT.set(2);
    assert!(generate_trees(&trees()));
    let mut expected = vec![Event::Draw, Event::Total(6 * 63 + 2 * 1000)];
    expected.extend([Event::Draw; 5]); // Centre and four phases.
    expected.push(Event::Progress);
    assert_eq!(events(), expected);

    // Tree tiles are unsuitable: each attempt draws and reports progress only.
    PROGRESS.set(0);
    ABORT_AT.set(3);
    assert!(place_trees_randomly(&trees()));
    assert_eq!(events(), [Event::Draw, Event::Progress].repeat(3));
    set_mode(saved);
}

#[test]
fn quiet_temperate_tile_calls_no_service() {
    let _map = install(6, TileType::MP_CLEAR, true);
    tree(
        TileIndex::from_base(0),
        TreeType::from_underlying(0),
        1,
        TreeGrowthStage::Grown,
        TreeGround::TREE_GROUND_GRASS,
    );
    let c = trees();
    let s = loop_settings(LandscapeType::Temperate, ExtraTreePlacement::ETP_SPREAD_ALL);
    tile_loop_trees(&c, &World::new(c.s).types, TileIndex::from_base(0), &s, 0);
    assert_eq!(events(), []);
}

#[test]
fn growth_bitpattern_seven_takes_the_default_arm() {
    let _map = install(6, TileType::MP_CLEAR, true);
    tree(
        TileIndex::from_base(2),
        TreeType::from_underlying(0),
        1,
        TreeGrowthStage::from_underlying(7),
        TreeGround::TREE_GROUND_GRASS,
    );
    let c = trees();
    let s = loop_settings(LandscapeType::Temperate, ExtraTreePlacement::ETP_NO_SPREAD);
    // Tile 2: cycle 31.
    tile_loop_trees(
        &c,
        &World::new(c.s).types,
        TileIndex::from_base(2),
        &s,
        2304,
    );
    assert_eq!(events(), [Event::Write("add_growth", 2), Event::Dirty(2)]);
    assert_eq!(growth(TileIndex::from_base(2)), TreeGrowthStage::Growing1);
}

#[test]
fn arctic_loop_uses_configured_snow_line() {
    let _map = install(6, TileType::MP_CLEAR, true);
    for tile in 0..4096 {
        edit(TileIndex::from_base(tile), |b| b.height = 8);
    }
    tree(
        TileIndex::from_base(65),
        TreeType::from_underlying(12),
        1,
        TreeGrowthStage::Growing1,
        TreeGround::TREE_GROUND_SNOW_DESERT,
    );
    RANDOM.set(0x8000_0000);
    let c = trees();
    let s = loop_settings(LandscapeType::Arctic, ExtraTreePlacement::ETP_SPREAD_ALL);
    // Height 8 above snow line 4 is full density: the snow sound is the only effect.
    tile_loop_trees(&c, &World::new(c.s).types, TileIndex::from_base(65), &s, 0);
    assert_eq!(
        events(),
        [
            Event::Draw,
            Event::Sound(u16::from(SoundFx::SND_39_ARCTIC_SNOW_2.to_underlying()))
        ]
    );
    // Below the snow line, snow turns back into grass.
    SNOW_LINE.set(10);
    tile_loop_trees(&c, &World::new(c.s).types, TileIndex::from_base(65), &s, 0);
    assert_eq!(events(), [Event::Write("ground", 65), Event::Dirty(65)]);
    assert_eq!(
        tree_ground(TileIndex::from_base(65)),
        TreeGround::TREE_GROUND_GRASS
    );
    SNOW_LINE.set(4);
}

// Script APIs cannot request explicit tree types, diagonal rectangles, or editor
// planting. These tests cover those source branches; end-to-end command evidence is
// the simulation harness.
#[test]
fn explicit_editor_planting_and_diagonal_iterator_request() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let saved = set_mode(GameMode::GM_EDITOR);
    set_prices(15, 0);
    let _map = install(6, TileType::MP_VOID, true);
    clear(TileIndex::from_base(1), ClearGround::CLEAR_GRASS, 3);
    clear(TileIndex::from_base(2), ClearGround::CLEAR_GRASS, 3);
    CLIMATE.set(LandscapeType::Tropic.to_underlying());
    // The diagonal from corner 2 to corner 1 starts at 2; the orthogonal area would
    // start at 1.
    plant(
        &trees(),
        DoCommandFlags::from_element(DoCommandFlag::Execute),
        TileIndex::from_base(2),
        TileIndex::from_base(1),
        TreeType::from_underlying(20),
        true,
    );
    let rainforest = TropicZone::TROPICZONE_RAINFOREST.to_underlying();
    assert_eq!(
        events(),
        [
            Event::Write("make_tree", 2),
            Event::Dirty(2),
            Event::Zone(2, rainforest),
            Event::Write("make_tree", 1),
            Event::Dirty(1),
            Event::Zone(1, rainforest),
            Event::Expense(ExpensesType::EXPENSES_OTHER.to_underlying(), 30),
        ]
    );
    // Full grown trees in the scenario editor.
    assert_eq!(growth(TileIndex::from_base(1)), TreeGrowthStage::Grown);
    CLIMATE.set(0);
    set_mode(saved);
}

#[test]
fn explicit_tree_type_checks_and_wrong_tropical_zone() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let saved = set_mode(GameMode::from_underlying(1));
    let _map = install(6, TileType::MP_VOID, true);
    clear(TileIndex::from_base(1), ClearGround::CLEAR_GRASS, 3);
    // Rainforest is outside the temperate range.
    plant(
        &trees(),
        DoCommandFlags::from_base(0),
        TileIndex::from_base(1),
        TileIndex::from_base(1),
        TreeType::from_underlying(20),
        false,
    );
    // Start tile outside the map.
    plant(
        &trees(),
        DoCommandFlags::from_base(0),
        TileIndex::from_base(2),
        TileIndex::from_base(4096),
        TreeType::from_underlying(255),
        false,
    );
    CLIMATE.set(LandscapeType::Tropic.to_underlying());
    plant(
        &trees(),
        DoCommandFlags::from_base(0),
        TileIndex::from_base(1),
        TileIndex::from_base(1),
        TreeType::from_underlying(20),
        false,
    );
    assert_eq!(
        events(),
        [
            Event::Error(StringID::INVALID_STRING_ID.base()),
            Event::Error(StringID::INVALID_STRING_ID.base()),
            Event::Error(STR_ERROR_TREE_WRONG_TERRAIN_FOR_TREE_TYPE.base()),
        ]
    );
    CLIMATE.set(0);
    set_mode(saved);
}

#[test]
fn non_coast_water_reports_water_before_bridge_and_zone() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let saved = set_mode(GameMode::from_underlying(1));
    let _map = install(6, TileType::MP_VOID, true);
    // Plain water under a bridge, in the desert, for a rainforest tree.
    edit(TileIndex::from_base(1), |b| {
        b.kind = (TileType::MP_WATER.to_underlying() << 4)
            | 0x04
            | TropicZone::TROPICZONE_DESERT.to_underlying();
    });
    CLIMATE.set(LandscapeType::Tropic.to_underlying());
    plant(
        &trees(),
        DoCommandFlags::from_base(0),
        TileIndex::from_base(1),
        TileIndex::from_base(1),
        TreeType::from_underlying(20),
        false,
    );
    assert_eq!(
        events(),
        [Event::Error(STR_ERROR_CAN_T_BUILD_ON_WATER.base())]
    );
    CLIMATE.set(0);
    set_mode(saved);
}

#[test]
fn exhausted_limit_checks_zero_and_negative_separately() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let saved = set_mode(GameMode::from_underlying(1));
    let _map = install(6, TileType::MP_VOID, true);
    let company = finances(1 << 16, 0);
    clear(TileIndex::from_base(1), ClearGround::CLEAR_GRASS, 3);
    tree(
        TileIndex::from_base(2),
        TreeType::from_underlying(0),
        4,
        TreeGrowthStage::Grown,
        TreeGround::TREE_GROUND_GRASS,
    );
    clear(TileIndex::from_base(3), ClearGround::CLEAR_GRASS, 3);
    tree(
        TileIndex::from_base(4),
        TreeType::from_underlying(0),
        4,
        TreeGrowthStage::Grown,
        TreeGround::TREE_GROUND_GRASS,
    );
    // A limit of zero is reached but not exceeded: tile 2 is still visited.
    plant(
        &trees(),
        DoCommandFlags::from_base(0),
        TileIndex::from_base(2),
        TileIndex::from_base(1),
        TreeType::from_underlying(255),
        false,
    );
    assert_eq!(events(), [Event::Error(STR_ERROR_TREE_ALREADY_HERE.base())]);
    // A negative limit stops before tile 4.
    plant(
        &trees(),
        DoCommandFlags::from_base(0),
        TileIndex::from_base(4),
        TileIndex::from_base(1),
        TreeType::from_underlying(255),
        false,
    );
    assert_eq!(
        events(),
        [Event::Error(STR_ERROR_TREE_PLANT_LIMIT_REACHED.base())]
    );
    drop(company);
    set_mode(saved);
}

#[test]
fn tree_limit_is_debited_per_planted_tile_under_execute() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let saved = set_mode(GameMode::from_underlying(1));
    set_prices(15, 0);
    let _map = install(6, TileType::MP_VOID, true);
    for tile in 1..=3 {
        clear(TileIndex::from_base(tile), ClearGround::CLEAR_GRASS, 3);
    }
    // `--limit < 1` leaves a limit of 3 room for two plantings.
    let company = finances(3 << 16, 0);
    plant(
        &trees(),
        DoCommandFlags::from_base(0),
        TileIndex::from_base(3),
        TileIndex::from_base(1),
        TreeType::from_underlying(0),
        false,
    );
    assert_eq!(
        events(),
        [Event::Expense(
            ExpensesType::EXPENSES_OTHER.to_underlying(),
            30
        )]
    );
    assert_eq!(company.tree_limit(), 3 << 16);
    plant(
        &trees(),
        DoCommandFlags::from_element(DoCommandFlag::Execute),
        TileIndex::from_base(3),
        TileIndex::from_base(1),
        TreeType::from_underlying(0),
        false,
    );
    assert_eq!(
        events(),
        [
            Event::Write("make_tree", 1),
            Event::Dirty(1),
            Event::Write("make_tree", 2),
            Event::Dirty(2),
            Event::Expense(ExpensesType::EXPENSES_OTHER.to_underlying(), 30),
        ]
    );
    assert_eq!(company.tree_limit(), 1 << 16);
    plant(
        &trees(),
        DoCommandFlags::from_element(DoCommandFlag::Execute),
        TileIndex::from_base(3),
        TileIndex::from_base(3),
        TreeType::from_underlying(0),
        false,
    );
    assert_eq!(
        events(),
        [Event::Error(STR_ERROR_TREE_PLANT_LIMIT_REACHED.base())]
    );
    drop(company);
    set_mode(saved);
}

#[test]
fn failed_nested_clear_is_the_result_and_debits_nothing() {
    extern "C" fn landscape() -> *const crate::landscape_cmd::LandscapeServices {
        #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
        thread_local! { static LANDSCAPE: crate::landscape_cmd::LandscapeServices =
            crate::landscape_cmd::LandscapeServices {
                shared: shared(),
                costs: Box::leak(Box::new(crate::services::CommandCostServices {
                    error,
                    expense_money,
                    success,
                    ..crate::test_tables::COMMAND_COSTS
                })),
                commands: COMMANDS.get(),
                ..crate::test_tables::LANDSCAPE
            };
        }
        LANDSCAPE.with(std::ptr::from_ref)
    }
    extern "C" fn success(_: *const CommandCost) -> bool {
        !LOG.with_borrow(|l| l.iter().any(|e| matches!(e, Event::Error(_))))
    }
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let saved = set_mode(GameMode::from_underlying(1));
    let _map = install(6, TileType::MP_VOID, true);
    clear(TileIndex::from_base(1), ClearGround::CLEAR_FIELDS, 3);
    // The tree limit allows planting; the clear limit fails the nested clear.
    let company = finances(5 << 16, 0);
    let c = trees();
    let commands: &'static CommandServices = Box::leak(Box::new(CommandServices {
        landscape_commands: landscape,
        cost: Box::leak(Box::new(crate::services::CommandCostServices {
            error,
            expense_money,
            success,
            ..crate::test_tables::COMMAND_COSTS
        })),
        ..*commands(c.s)
    }));
    COMMANDS.set(commands);
    let args = PlantTreeArgs {
        tile: 1,
        start_tile: 1,
        tree_to_plant: 255,
        diagonal: false,
    };
    cmd_plant_tree(
        &c,
        commands,
        DoCommandFlags::from_element(DoCommandFlag::Execute),
        &args,
        Cost(std::ptr::null_mut(), commands.cost),
    );
    // The clear's own cost reset, then its error: nothing follows it.
    assert_eq!(
        events(),
        [
            Event::Expense(
                crate::economy_type::ExpensesType::EXPENSES_CONSTRUCTION.to_underlying(),
                0
            ),
            Event::Error(STR_ERROR_CLEARING_LIMIT_REACHED.base())
        ]
    );
    assert_eq!(company.tree_limit(), 5 << 16);
    drop(company);
    set_mode(saved);
}

#[test]
fn town_rating_steps_and_limits_of_planting_and_clearing() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let saved = set_mode(GameMode::from_underlying(1));
    set_prices(15, 4);
    let _map = install(6, TileType::MP_VOID, true);
    let mut town = Box::new(crate::town::State::default());
    town.simulation.xy = 65;
    TOWN.set(&raw mut *town);
    set_company_valid(true);
    let c = trees();
    crate::town::spatial::rebuild_town_kdtree(c.s);
    clear(TileIndex::from_base(66), ClearGround::CLEAR_GRASS, 3);
    // RATING_TREE_UP_STEP, up to RATING_TREE_MAXIMUM.
    town.simulation.ratings[0] = 210;
    plant(
        &c,
        DoCommandFlags::from_base(0),
        TileIndex::from_base(66),
        TileIndex::from_base(66),
        TreeType::from_underlying(255),
        false,
    );
    assert_eq!(town.simulation.ratings[0], 217);
    plant(
        &c,
        DoCommandFlags::from_base(0),
        TileIndex::from_base(66),
        TileIndex::from_base(66),
        TreeType::from_underlying(255),
        false,
    );
    assert_eq!(town.simulation.ratings[0], 220);
    // RATING_TREE_DOWN_STEP, down to RATING_TREE_MINIMUM.
    tree(
        TileIndex::from_base(67),
        TreeType::from_underlying(20),
        2,
        TreeGrowthStage::Grown,
        TreeGround::TREE_GROUND_GRASS,
    );
    town.simulation.ratings[0] = -960;
    // Two rainforest trees cost four times each.
    assert_eq!(
        clear_tile_trees(&c, TileIndex::from_base(67), DoCommandFlags::from_base(0)),
        2 * 4 * 4
    );
    assert_eq!(town.simulation.ratings[0], -995);
    clear_tile_trees(&c, TileIndex::from_base(67), DoCommandFlags::from_base(0));
    assert_eq!(town.simulation.ratings[0], -1000);
    let log = events();
    assert_eq!(log.iter().filter(|e| **e == Event::Authority(0)).count(), 4);
    TOWN.set(std::ptr::null_mut());
    set_company_valid(false);
    crate::town::spatial::rebuild_town_kdtree(c.s);
    set_mode(saved);
}

#[test]
fn money_extremes_keep_original_saturation_order() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let saved = set_mode(GameMode::from_underlying(1));
    let _map = install(6, TileType::MP_VOID, true);
    for price in [i64::MIN, i64::MAX] {
        set_prices(price, price);
        for tile in 1..=3 {
            tree(
                TileIndex::from_base(tile),
                TreeType::from_underlying(20),
                1,
                TreeGrowthStage::Grown,
                TreeGround::TREE_GROUND_GRASS,
            );
        }
        plant(
            &trees(),
            DoCommandFlags::from_base(0),
            TileIndex::from_base(3),
            TileIndex::from_base(1),
            TreeType::from_underlying(255),
            false,
        );
        assert_eq!(
            events(),
            [Event::Expense(
                ExpensesType::EXPENSES_OTHER.to_underlying(),
                price
            )]
        );
        tree(
            TileIndex::from_base(1),
            TreeType::from_underlying(20),
            4,
            TreeGrowthStage::Grown,
            TreeGround::TREE_GROUND_GRASS,
        );
        let cost = clear_tile_trees(
            &trees(),
            TileIndex::from_base(1),
            DoCommandFlags::from_element(DoCommandFlag::Execute),
        );
        assert_eq!(cost, price);
        assert_eq!(events(), [Event::Write("clear_square", 1), Event::Dirty(1)]);
    }
    set_mode(saved);
}

#[test]
fn planting_an_unsuitable_tile_asserts_once_where_the_build_asserts() {
    if crate::services_assert::isolate_test_check(
        "trees::tests::planting_an_unsuitable_tile_asserts_once_where_the_build_asserts",
        record_assert,
    ) {
        return;
    }
    for assertions in [true, false] {
        let _map = install(6, TileType::MP_VOID, assertions);
        clear(TileIndex::from_base(1), ClearGround::CLEAR_FIELDS, 2);
        let c = trees();
        let w = World::new(c.s);
        plant_trees_on_tile(
            &c,
            &w,
            TileIndex::from_base(1),
            TreeType::from_underlying(0),
            0,
            TreeGrowthStage::Growing1,
        );
        let mut expected = vec![Event::Write("make_tree", 1)];
        if assertions {
            expected.insert(0, Event::Assert);
        }
        assert_eq!(events(), expected);
        // Fields are neither grass nor rough: snow-or-desert ground keeps the density.
        assert_eq!(
            tree_ground(TileIndex::from_base(1)),
            TreeGround::TREE_GROUND_SNOW_DESERT
        );
    }
}

/// Run `body` in a child test process whose `NOT_REACHED` exits with status 73, and
/// check that it does.
#[expect(
    unsafe_code,
    reason = "binds the isolated child's assertion test policy to the leaked shared services"
)]
fn takes_native_unreachable(name: &str, body: fn()) {
    const CHILD: &str = "OPENTTD_TREES_UNREACHABLE_CHILD";
    extern "C" fn exit_not_reached(_: *const u8, _: usize, _: u32) {
        std::process::exit(73);
    }
    if std::env::var(CHILD).ok().as_deref() == Some(name) {
        let shared: &'static Services = Box::leak(Box::new(Services {
            not_reached: exit_not_reached,
            ..*shared()
        }));
        // SAFETY: The fixture's map statics belong to this thread, which runs every
        // assertion in the child.
        unsafe { crate::services_assert::bind_test_policy(record_assert, shared) };
        body();
        std::process::exit(0);
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name])
        .env(CHILD, name)
        .env(crate::services_assert::ISOLATED_CHILD, "1")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(73), "{name}");
}

#[test]
fn planting_a_tile_of_another_type_is_not_reached() {
    takes_native_unreachable(
        "trees::tests::planting_a_tile_of_another_type_is_not_reached",
        || {
            let _map = install(6, TileType::MP_TREES, true);
            let c = trees();
            let w = World::new(c.s);
            plant_trees_on_tile(
                &c,
                &w,
                TileIndex::from_base(1),
                TreeType::from_underlying(0),
                0,
                TreeGrowthStage::Growing1,
            );
        },
    );
}

#[test]
fn an_unknown_tree_placer_is_not_reached() {
    takes_native_unreachable(
        "trees::tests::an_unknown_tree_placer_is_not_reached",
        || {
            let _map = install(6, TileType::MP_TREES, true);
            PLACER.set(3);
            generate_trees(&trees());
        },
    );
}

#[test]
fn place_tree_rerandomizes_from_the_ground_read_back() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let saved = set_mode(GameMode::from_underlying(1));
    let _map = install(6, TileType::MP_VOID, true);
    let c = trees();
    // Seed 0 plants temperate type 0; bit 28 chooses rough ground.
    let r = 1 << 28;
    clear(TileIndex::from_base(1), ClearGround::CLEAR_GRASS, 3);
    place_tree(&c, &World::new(c.s), TileIndex::from_base(1), r, false);
    assert_eq!(
        events(),
        [
            Event::Write("make_tree", 1),
            Event::Dirty(1),
            Event::Write("ground", 1)
        ]
    );
    assert_eq!(
        tree_ground(TileIndex::from_base(1)),
        TreeGround::TREE_GROUND_ROUGH
    );
    // A grass tile whose planted ground reads back as shore keeps it.
    clear(TileIndex::from_base(1), ClearGround::CLEAR_GRASS, 3);
    PLANTED_GROUND.set(Some(TreeGround::TREE_GROUND_SHORE.to_underlying()));
    place_tree(&c, &World::new(c.s), TileIndex::from_base(1), r, false);
    assert_eq!(events(), [Event::Write("make_tree", 1), Event::Dirty(1)]);
    set_mode(saved);
}

/// `TileLoop_Trees` on the 64 by 64 map's playable northern edge: a grown tree at (1, 0)
/// spreads (the first draw's low bits are 2) to the north-west (the second draw is 7),
/// which offsets its tile by -64 to 4294967233. `CanPlantTreesOnTile` reads that tile's
/// type, whose range assertion fails through the shared table's native assertion before
/// the read: the child ends there, after the direction draw.
#[test]
fn edge_tree_spread_off_the_map_fails_the_tile_type_assertion() {
    if crate::services_assert::isolate_test_exit_after(
        "trees::tests::edge_tree_spread_off_the_map_fails_the_tile_type_assertion",
        DRAWN,
    ) {
        return;
    }
    let _map = install(6, TileType::MP_CLEAR, true);
    tree(
        TileIndex::from_base(1),
        TreeType::from_underlying(0),
        1,
        TreeGrowthStage::Grown,
        TreeGround::TREE_GROUND_GRASS,
    );
    DRAWS.with_borrow_mut(|draws| draws.extend([2, 7]));
    let shared = shared();
    let c = Trees {
        t: services(),
        s: Box::leak(Box::new(Services {
            movement: Box::leak(Box::new(crate::movement::MovementServices {
                ..crate::test_tables::MOVEMENT
            })),
            ..*shared
        })),
    };
    let s = loop_settings(LandscapeType::Temperate, ExtraTreePlacement::ETP_SPREAD_ALL);
    // (11 * 1 + 9 * 0 + 4) % 16 is 15: this cycle updates the tree.
    tile_loop_trees(
        &c,
        &World::new(c.s).types,
        TileIndex::from_base(1),
        &s,
        4 << 8,
    );
    unreachable!("tile 4294967233 is off the map");
}
