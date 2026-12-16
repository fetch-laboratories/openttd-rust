/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Action2 partial reads, publication and the callback interner (#736 W).
//!
//! Moved from `Action2PartialRead` of `tools/simulation/newgrf-loading-console.cpp` and the
//! Catch2 interner case of `src/tests/newgrf_loading.cpp`. The inputs and literal
//! expectations are that fixture's, which passed on the unchanged original's
//! `NewSpriteGroup` (the reference role runs the fixture). The real Rust parser drives
//! recording leaves in place of the native pool, through the loader table's route to Action
//! 2's table and the sprite-group table, so these tests prove its decisions and stores, not
//! the pool or `SpriteGroup` internals. The file-loaded graph and resolver consumers stay
//! native; `install_test_labels` and `stub_test_label_file` stand in for the cargo table and
//! the file's cargo list.
use super::*;
use crate::cargo_type::CargoType;
use crate::newgrf_config::{GRFConfig, GRFError, GRFStatus};
use crate::newgrf_loading::TEST_TABLE as LOADING_TEST_TABLE;
use crate::newgrf_spritegroup::{
    DeterministicSpriteGroupAdjust, TestProductionGroup, construction_table,
};
use crate::strings_type::StringID;
use crate::test_tables::{SHARED, unreachable1, unreachable2};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU8, Ordering};

/// A test's `DeterministicSpriteGroup`: the members Action 2 builds, each in its own cell, so
/// that a leaf's borrow of one leaves the address of another valid, as the members of the C++
/// group are.
struct Deterministic {
    adjusts: RefCell<Vec<DeterministicSpriteGroupAdjust>>,
    ranges: RefCell<Vec<DeterministicSpriteGroupRange>>,
    default_result: RefCell<DeterministicSpriteGroupResult>,
}
/// A test's `TileLayoutSpriteGroup`, which is its own `dts`.
struct LayoutNode {
    sequence: u32,
    /// `ground.sprite` and `ground.pal`.
    ground: [u32; 2],
    consistent_max_offset: u32,
}
/// A group of the test's pool. Its address is its cell's (`RefCell::as_ptr`), through which
/// Action 2 writes the members while no Rust borrow of the cell is live; every Rust access is
/// a checked borrow.
#[derive(Clone)]
enum Node {
    Callback(Rc<RefCell<u16>>),
    Deterministic(Rc<Deterministic>),
    Layout(Rc<RefCell<LayoutNode>>),
    Production(Rc<RefCell<TestProductionGroup>>),
}
impl Node {
    fn address(&self) -> *const SpriteGroup {
        match self {
            Node::Callback(node) => node.as_ptr().cast_const().cast(),
            Node::Deterministic(node) => Rc::as_ptr(node).cast(),
            Node::Layout(node) => node.as_ptr().cast_const().cast(),
            Node::Production(node) => node.as_ptr().cast_const().cast(),
        }
    }
}
struct World {
    nodes: Vec<Node>,
    errors: Vec<u32>,
    error_data: Vec<Vec<u8>>,
    statuses: Vec<u8>,
}
static WORLD: GameState<RefCell<World>> = GameState::new(RefCell::new(World {
    nodes: Vec::new(),
    errors: Vec::new(),
    error_data: Vec::new(),
    statuses: Vec::new(),
}));
static VERSION: AtomicU8 = AtomicU8::new(8);

/// The test's pool, borrowed through its `RefCell`, which refuses a second live borrow.
#[allow(unsafe_code, reason = "the test's serialized pool")]
fn world() -> std::cell::RefMut<'static, World> {
    // SAFETY: Each test holds GLOBAL_LOCK; every access goes through the `RefCell`.
    unsafe { &*WORLD.get() }.borrow_mut()
}
/// The group of pool index `index`.
fn handle(index: usize) -> *const SpriteGroup {
    world().nodes[index].address()
}
/// The pool index of `group`.
fn index(group: *const SpriteGroup) -> usize {
    world()
        .nodes
        .iter()
        .position(|node| node.address() == group)
        .expect("group is in the pool")
}
fn push(node: Node) -> *const SpriteGroup {
    let group = node.address();
    world().nodes.push(node);
    group
}
/// The pool node of `group`.
fn node_of(group: *const SpriteGroup) -> Node {
    let index = index(group);
    world().nodes[index].clone()
}
fn deterministic_of(group: *const SpriteGroup) -> Rc<Deterministic> {
    let Node::Deterministic(node) = node_of(group) else {
        panic!("group is not deterministic")
    };
    node
}
fn layout_of(group: *const SpriteGroup) -> Rc<RefCell<LayoutNode>> {
    let Node::Layout(node) = node_of(group) else {
        panic!("group is not a layout")
    };
    node
}
fn callback_of(group: *const SpriteGroup) -> u16 {
    let Node::Callback(value) = node_of(group) else {
        panic!("group is not a callback result")
    };
    *value.borrow()
}
fn production_of(group: *const SpriteGroup) -> Rc<RefCell<TestProductionGroup>> {
    let Node::Production(node) = node_of(group) else {
        panic!("group is not a production")
    };
    node
}

extern "C" fn callback_result_sprite_group_new(value: u16) -> *const SpriteGroup {
    push(Node::Callback(Rc::new(RefCell::new(value))))
}
extern "C" fn index_of(group: *const SpriteGroup) -> u32 {
    u32::try_from(index(group)).unwrap()
}
extern "C" fn get(index: u32) -> *const SpriteGroup {
    handle(index as usize)
}
extern "C" fn set_nfo_line(_: *const SpriteGroup, _: u32) {}
extern "C" fn set_byte(_: *const SpriteGroup, _: u8) {}
extern "C" fn deterministic_sprite_group_new() -> *const SpriteGroup {
    push(Node::Deterministic(Rc::new(Deterministic {
        adjusts: RefCell::new(Vec::new()),
        ranges: RefCell::new(Vec::new()),
        default_result: RefCell::new(DeterministicSpriteGroupResult {
            calculated_result: false,
            group: ptr::null(),
        }),
    })))
}
extern "C" fn deterministic_adjusts_emplace_back(
    group: *const SpriteGroup,
) -> *mut DeterministicSpriteGroupAdjust {
    let group = deterministic_of(group);
    let mut adjusts = group.adjusts.borrow_mut();
    {
        adjusts.push(DeterministicSpriteGroupAdjust {
            operation: DeterministicSpriteGroupAdjustOperation::DSGA_OP_ADD,
            r#type: DeterministicSpriteGroupAdjustType::DSGA_TYPE_NONE,
            variable: 0,
            parameter: 0,
            shift_num: 0,
            and_mask: 0,
            add_val: 0,
            divmod_val: 0,
            subroutine: ptr::null(),
        });
        ptr::from_mut(adjusts.last_mut().unwrap())
    }
}
extern "C" fn deterministic_ranges_emplace_back(
    group: *const SpriteGroup,
) -> *mut DeterministicSpriteGroupRange {
    let group = deterministic_of(group);
    let mut ranges = group.ranges.borrow_mut();
    {
        ranges.push(DeterministicSpriteGroupRange {
            result: DeterministicSpriteGroupResult {
                calculated_result: false,
                group: ptr::null(),
            },
            low: 0,
            high: 0,
        });
        ptr::from_mut(ranges.last_mut().unwrap())
    }
}
extern "C" fn deterministic_set_error_group(_: *const SpriteGroup, _: *const SpriteGroup) {}
extern "C" fn tile_layout_sprite_group_new() -> *const SpriteGroup {
    push(Node::Layout(Rc::new(RefCell::new(LayoutNode {
        sequence: 0,
        ground: [0; 2],
        consistent_max_offset: 0,
    }))))
}
extern "C" fn dts(group: *const SpriteGroup) -> *mut NewGRFSpriteLayout {
    layout_of(group).as_ptr().cast()
}
/// Each layout is its group, a test's `LayoutNode`.
extern "C" fn allocate(layout: *mut NewGRFSpriteLayout, count: u32) {
    layout_of(layout.cast()).borrow_mut().sequence = count;
}
extern "C" fn layout_storage(layout: *mut NewGRFSpriteLayout) -> LayoutStorage {
    // The members' addresses derive from the cell's pointer, not from a borrow.
    let layout = layout_of(layout.cast()).as_ptr();
    LayoutStorage {
        ground: layout
            .wrapping_byte_add(std::mem::offset_of!(LayoutNode, ground))
            .cast(),
        consistent_max_offset: layout
            .wrapping_byte_add(std::mem::offset_of!(LayoutNode, consistent_max_offset))
            .cast(),
    }
}
/// Each image is a layout's `ground`, two words.
extern "C" fn pal_sprite_storage(image: *mut PalSpriteID) -> PalSpriteStorage {
    let image = image.cast::<u32>();
    PalSpriteStorage {
        sprite: image,
        pal: image.wrapping_add(1),
    }
}
extern "C" fn industry_production_sprite_group_new() -> *const SpriteGroup {
    push(Node::Production(Rc::new(RefCell::new(
        TestProductionGroup {
            version: 0,
            num_input: 0,
            subtract_input: [0; crate::industry_type::INDUSTRY_NUM_INPUTS],
            cargo_input: [CargoType::from_base(0); crate::industry_type::INDUSTRY_NUM_INPUTS],
            num_output: 0,
            add_output: [0; crate::industry_type::INDUSTRY_NUM_OUTPUTS],
            cargo_output: [CargoType::from_base(0); crate::industry_type::INDUSTRY_NUM_OUTPUTS],
            again: 0,
        },
    ))))
}

/// `DeterministicSpriteGroup::adjusts` of a test group.
#[allow(
    unsafe_code,
    reason = "the size output of the sprite-group table's leaf"
)]
extern "C" fn adjusts(
    group: *const SpriteGroup,
    size: *mut usize,
) -> *const DeterministicSpriteGroupAdjust {
    let group = deterministic_of(group);
    let adjusts = group.adjusts.borrow();
    let (len, data) = (adjusts.len(), adjusts.as_ptr());
    // SAFETY: The caller passes a writable size.
    unsafe { size.write(len) };
    data
}
/// `&DeterministicSpriteGroup::default_result` of a test group.
extern "C" fn default_result(group: *const SpriteGroup) -> *const DeterministicSpriteGroupResult {
    deterministic_of(group).default_result.as_ptr()
}
/// The sprite-group table over the test's groups, through the shared table.
const COMMON: newgrf_spritegroup::Services = construction_table(adjusts, default_result);
extern "C" fn common() -> *const newgrf_spritegroup::Services {
    &COMMON
}

const SERVICES: Services = Services {
    allocate,
    allocate_registers: unreachable1,
    callback_result_sprite_group_new,
    deterministic_adjusts_emplace_back,
    deterministic_ranges_emplace_back,
    deterministic_set_error_group,
    deterministic_set_size: set_byte,
    deterministic_set_var_scope: set_byte,
    deterministic_sprite_group_new,
    dts,
    get,
    index: index_of,
    industry_production_sprite_group_new,
    is_parent_sprite: unreachable1,
    layout_storage,
    pal_sprite_storage,
    randomized_groups_push_back: unreachable2,
    randomized_groups_reserve: unreachable2,
    randomized_set_cmp_mode: unreachable2,
    randomized_set_count: unreachable2,
    randomized_set_lowest_randbit: unreachable2,
    randomized_set_triggers: unreachable2,
    randomized_set_var_scope: unreachable2,
    randomized_sprite_group_new: crate::test_tables::unreachable0,
    real_loaded_push_back: unreachable2,
    real_loaded_reserve: unreachable2,
    real_loading_push_back: unreachable2,
    real_loading_reserve: unreachable2,
    real_sprite_group_new: crate::test_tables::unreachable0,
    registers: unreachable2,
    registers_empty: unreachable1,
    result_sprite_group_new: unreachable2,
    seq: unreachable2,
    sequence_storage: unreachable1,
    set_nfo_line,
    tile_layout_sprite_group_new,
};

#[allow(unsafe_code, reason = "the recorded error data's live bytes")]
extern "C" fn set_data(_: *mut GRFError, data: *const u8, length: usize) {
    // SAFETY: The caller passes `length` readable bytes.
    let text = unsafe { std::slice::from_raw_parts(data, length) };
    world().error_data.push(text.to_vec());
}
extern "C" fn set_status(_: *mut GRFConfig, status: GRFStatus) {
    world().statuses.push(status.to_underlying());
}
extern "C" fn errors_find(_: *mut GRFConfig, _: u32) -> *mut GRFError {
    ptr::null_mut()
}
extern "C" fn errors_emplace_back(
    _: *mut GRFConfig,
    _: StringID,
    _: u32,
    message: StringID,
) -> *mut GRFError {
    world().errors.push(message.base());
    std::ptr::dangling_mut()
}
extern "C" fn set_param_value(_: *mut GRFError, _: usize, _: u32) {}
extern "C" fn grf_file_version(_: *const std::ffi::c_void) -> u8 {
    VERSION.load(Ordering::SeqCst)
}

/// The loader table and the tables its route to Action 2 reaches, with the current file a
/// stand-in that only stubs receive.
struct Fixture {
    shared: crate::services::Services,
    global: crate::newgrf::Services,
    engine: crate::engine_loading::Services,
    loading: LoadingServices,
    file: Box<u8>,
    /// The action `parse` runs: Action 2's `NewSpriteGroup`, or another action a test names.
    action: fn(&LoadingServices, &mut ByteReader) -> Result<(), OTTDByteReaderSignal>,
}
impl Fixture {
    #[allow(
        unsafe_code,
        reason = "sets the loader's state in place before any parse"
    )]
    fn new() -> Box<Self> {
        let mut shared = SHARED;
        crate::cargo_registry::stub_test_label_file(&mut shared);
        shared.grf_file_version = grf_file_version;
        shared.sprite_groups = common;
        let mut f = Box::new(Self {
            shared,
            global: crate::newgrf::TEST_TABLE,
            engine: crate::engine_loading::TEST_TABLE,
            loading: LOADING_TEST_TABLE,
            file: Box::new(0),
            action: new_sprite_group,
        });
        f.global.shared = &raw const f.shared;
        f.engine.shared = &raw const f.shared;
        f.loading.action2 = &SERVICES;
        f.loading.engine = &raw const f.engine;
        f.loading.global = &raw const f.global;
        f.loading.set_status = set_status;
        f.loading.errors_find = errors_find;
        f.loading.errors_emplace_back = errors_emplace_back;
        f.loading.set_param_value = set_param_value;
        f.loading.set_data = set_data;
        world().nodes.clear();
        world().errors.clear();
        world().error_data.clear();
        world().statuses.clear();
        VERSION.store(8, Ordering::SeqCst);
        // SAFETY: The test holds GLOBAL_LOCK; the borrow ends before any parse.
        unsafe {
            let state = &mut *cur_gps();
            state.grffile = (&raw mut *f.file).cast();
            state.nfo_line = 485;
            state.skip_sprites = 0;
            state.spritegroups.fill(ptr::null());
        }
        reset_callbacks(false);
        f
    }
    #[allow(unsafe_code, reason = "the reader over the test's bytes")]
    fn parse(&self, bytes: &[u8]) -> (bool, usize) {
        // SAFETY: `bytes` outlives the reader and is not written.
        let mut reader = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
        let done = (self.action)(&self.loading, &mut reader).is_ok();
        (done, reader.remaining())
    }
}
impl Drop for Fixture {
    #[allow(
        unsafe_code,
        reason = "resets the loader's state in place after the parses"
    )]
    fn drop(&mut self) {
        reset_callbacks(true);
        // SAFETY: As in `new`; no parse runs.
        unsafe {
            let state = &mut *cur_gps();
            state.grffile = ptr::null_mut();
            state.nfo_line = 0;
            state.skip_sprites = 0;
            state.spritegroups.fill(ptr::null());
        }
        world().nodes.clear();
    }
}
#[allow(
    unsafe_code,
    reason = "reads the loader's state in place between parses"
)]
fn slot(id: usize) -> *const SpriteGroup {
    // SAFETY: The test holds GLOBAL_LOCK, and no parse runs during the read.
    unsafe { (*cur_gps()).spritegroups[id] }
}
#[allow(
    unsafe_code,
    reason = "reads the loader's state in place between parses"
)]
fn skip_sprites() -> i32 {
    // SAFETY: As `slot`.
    unsafe { (*cur_gps()).skip_sprites }
}
#[allow(
    unsafe_code,
    reason = "writes the loader's state in place between parses"
)]
fn clear_skip_sprites() {
    // SAFETY: As `slot`.
    unsafe { (*cur_gps()).skip_sprites = 0 };
}
fn count() -> usize {
    world().nodes.len()
}

#[test]
fn partial_reads_publication_and_interner() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let f = Fixture::new();

    // First publication of a deterministic group with one callback range.
    assert!(
        f.parse(&[1, 200, 0x81, 0x0C, 0, 255, 1, 3, 128, 0, 255, 255, 127])
            .0
    );
    let published = slot(200);
    assert_eq!(deterministic_of(published).ranges.borrow().len(), 1);
    let first_callback = deterministic_of(published).ranges.borrow()[0].result.group;
    assert_eq!(callback_of(first_callback), 3);

    // A truncated group allocates its node and interned callback, yet never publishes.
    let before = count();
    let (done, left) = f.parse(&[1, 200, 0x81, 0x0C, 0, 255, 1, 4, 128]);
    assert!(!done);
    assert_eq!(left, 0);
    assert_eq!(slot(200), published);
    assert_eq!(count(), before + 2);
    let partial = handle(before);
    let partial = deterministic_of(partial);
    assert_eq!(partial.adjusts.borrow().len(), 1);
    assert_eq!(partial.adjusts.borrow()[0].and_mask, 255);
    assert!(partial.ranges.borrow().is_empty());
    assert_eq!(callback_of(handle(before + 1)), 4);

    // A repeated callback result is interned, within one load.
    let before = count();
    assert!(
        f.parse(&[1, 201, 0x81, 0x0C, 0, 255, 1, 3, 128, 0, 255, 255, 127])
            .0
    );
    assert_eq!(
        deterministic_of(slot(201)).ranges.borrow()[0].result.group,
        first_callback
    );
    assert_eq!(count(), before + 1);

    // The final reset forgets the interned results.
    reset_callbacks(true);
    let before = count();
    assert!(
        f.parse(&[1, 202, 0x81, 0x0C, 0, 255, 1, 3, 128, 0, 255, 255, 127])
            .0
    );
    assert_eq!(count(), before + 2);

    // An unsupported production version publishes null over the old slot.
    assert!(f.parse(&[10, 200, 3]).0);
    assert!(slot(200).is_null());

    // Before GRF version 8 the callback high byte FF is masked off; afterwards only bit 15.
    VERSION.store(7, Ordering::SeqCst);
    assert!(
        f.parse(&[1, 203, 0x81, 0x0C, 0, 255, 1, 3, 255, 0, 255, 255, 127])
            .0
    );
    assert_eq!(
        callback_of(deterministic_of(slot(203)).ranges.borrow()[0].result.group),
        3
    );
    VERSION.store(8, Ordering::SeqCst);
    assert!(
        f.parse(&[1, 204, 0x81, 0x0C, 0, 255, 1, 3, 255, 0, 255, 255, 127])
            .0
    );
    assert_eq!(
        callback_of(deterministic_of(slot(204)).ranges.borrow()[0].result.group),
        0x7F03
    );

    // A layout truncated inside its ground sprite stays allocated and unpublished.
    let before = count();
    let (done, left) = f.parse(&[9, 205, 1, 1, 0, 0]);
    assert!(!done);
    assert_eq!(left, 1);
    assert_eq!(count(), before + 1);
    let layout = layout_of(handle(before));
    assert_eq!(layout.borrow().sequence, 1);
    assert_eq!(layout.borrow().ground, [1, 0]);
    assert!(slot(205).is_null());

    // Too many production inputs disables the file with the original's error data.
    assert!(f.parse(&[10, 206, 2, 17]).0);
    assert_eq!(
        world().error_data.last().unwrap(),
        b"too many inputs (max 16)"
    );
    assert_eq!(
        world().errors.last(),
        Some(&STR_NEWGRF_ERROR_INDPROD_CALLBACK.base())
    );
    assert_eq!(
        world().statuses.last(),
        Some(&GRFStatus::GCS_DISABLED.to_underlying())
    );
    assert!(slot(206).is_null());
    assert_eq!(skip_sprites(), -1);

    // A ground sprite with an invalid flag disables the file as an invalid layout.
    clear_skip_sprites();
    assert!(f.parse(&[9, 209, 0x41, 1, 0, 0, 0, 16, 0]).0);
    assert_eq!(
        world().errors.last(),
        Some(&STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT.base())
    );
    assert_eq!(
        world().statuses.last(),
        Some(&GRFStatus::GCS_DISABLED.to_underlying())
    );
    assert!(slot(209).is_null());
}

#[test]
fn production_duplicate_and_invalid_cargo() {
    static LABELS: [u32; 1] = [0x4C49_414D];
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    crate::cargo_registry::install_test_labels(&LABELS, &[0]);
    let f = Fixture::new();

    // A repeated input cargo disables the file; the group is never published.
    assert!(f.parse(&[10, 207, 2, 2, 0, 9, 0]).0);
    assert_eq!(world().error_data.last().unwrap(), b"duplicate input cargo");
    assert_eq!(
        world().errors.last(),
        Some(&STR_NEWGRF_ERROR_INDPROD_CALLBACK.base())
    );
    assert_eq!(
        world().statuses.last(),
        Some(&GRFStatus::GCS_DISABLED.to_underlying())
    );
    assert!(slot(207).is_null());
    assert_eq!(skip_sprites(), -1);

    // A cargo outside the file's list marks the group's version invalid and publishes it.
    clear_skip_sprites();
    assert!(f.parse(&[10, 208, 2, 1, 255, 9, 0, 0]).0);
    let invalid = production_of(slot(208));
    assert_eq!(invalid.borrow().version, 255);
    assert_eq!(invalid.borrow().cargo_input[0], CargoType::INVALID_CARGO);
    assert_eq!(invalid.borrow().subtract_input[0], 9);
    assert_eq!(skip_sprites(), 0);

    crate::cargo_registry::clear_test_labels();
}

#[test]
#[allow(unsafe_code, reason = "the fixture lent to the serialized thread")]
fn callback_interner_crosses_serialized_threads() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let f = Fixture::new();
    let address = (&raw const *f).expose_provenance();
    let parse = |id: u8| {
        std::thread::spawn(move || {
            // SAFETY: `f` outlives the join below, and this thread is the only one using it.
            let f = unsafe { &*std::ptr::with_exposed_provenance::<Fixture>(address) };
            f.parse(&[1, id, 0x81, 0x0C, 0, 255, 1, 55, 128, 0, 255, 255, 127])
                .0
        })
        .join()
        .unwrap()
    };
    assert!(parse(251));
    let first = deterministic_of(slot(251)).ranges.borrow()[0].result.group;
    let before = count();
    assert!(parse(252));
    let second = deterministic_of(slot(252)).ranges.borrow()[0].result.group;
    assert_eq!(first, second);
    assert_eq!(count(), before + 1);
}

#[cfg(test)]
thread_local! {
    /// `ParamSet`'s source parameter 5, the native divisions it asked for, and its stores.
    static PARAM_5: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static DIVISIONS: RefCell<Vec<(&'static str, i32, i32)>> = const { RefCell::new(Vec::new()) };
    static STORES: RefCell<Vec<(usize, u32)>> = const { RefCell::new(Vec::new()) };
}
/// What the recording division slots return in place of the native trap.
const QUOTIENT: i32 = 0x5EED;
const REMAINDER: i32 = 0x5EE0;
extern "C" fn record_divide(a: i32, b: i32) -> i32 {
    DIVISIONS.with_borrow_mut(|calls| calls.push(("divide", a, b)));
    QUOTIENT
}
extern "C" fn record_remainder(a: i32, b: i32) -> i32 {
    DIVISIONS.with_borrow_mut(|calls| calls.push(("remainder", a, b)));
    REMAINDER
}
const DIVISION_TABLE: newgrf_spritegroup::Services =
    construction_table(adjusts, default_result).with_divisions(record_divide, record_remainder);
extern "C" fn division_table() -> *const newgrf_spritegroup::Services {
    &DIVISION_TABLE
}
extern "C" fn grf_parameter(_: *const std::ffi::c_void, number: u32) -> u32 {
    assert_eq!(number, 5);
    PARAM_5.get()
}
extern "C" fn param_size(_: *const crate::newgrf::GRFFile) -> usize {
    16
}
extern "C" fn set_param(_: *mut crate::newgrf::GRFFile, index: usize, value: u32) {
    STORES.with_borrow_mut(|stores| stores.push((index, value)));
}

/// Action D (`ParamSet`) stores `INT32_MIN / -1` and `INT32_MIN % -1` (operations `0x0A` and
/// `0x0C`, source 1 the data dword, source 2 the file's parameter 5) as the native division's
/// result, which the loader reaches through its shared table; a zero divisor stores source 1
/// and a divisor of 1 divides in Rust, neither reaching the native division.
#[test]
fn param_set_stores_the_native_division_of_int32_min_by_minus_one() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let mut f = Fixture::new();
    f.shared.sprite_groups = division_table;
    f.shared.grf_parameter = grf_parameter;
    f.shared.grf_file_param_size = param_size;
    f.shared.grf_file_set_param = set_param;
    f.action = crate::newgrf_loading::param_set;
    let min = i32::MIN.cast_unsigned();
    for (oper, divisor, stored, divisions) in [
        (
            0x0A,
            u32::MAX,
            QUOTIENT.cast_unsigned(),
            vec![("divide", i32::MIN, -1)],
        ),
        (
            0x0C,
            u32::MAX,
            REMAINDER.cast_unsigned(),
            vec![("remainder", i32::MIN, -1)],
        ),
        (0x0A, 0, min, vec![]),
        (0x0C, 0, min, vec![]),
        (0x0A, 1, min, vec![]),
        (0x0C, 1, 0, vec![]),
    ] {
        PARAM_5.set(divisor);
        DIVISIONS.with_borrow_mut(Vec::clear);
        STORES.with_borrow_mut(Vec::clear);
        // Target parameter 1, the operation, source 1 the data dword, source 2 parameter 5.
        let mut bytes = vec![1, oper, 0xFF, 5];
        bytes.extend_from_slice(&min.to_le_bytes());
        assert_eq!(f.parse(&bytes), (true, 0));
        assert_eq!(
            DIVISIONS.with_borrow_mut(std::mem::take),
            divisions,
            "oper {oper:#x} by {divisor}"
        );
        assert_eq!(
            STORES.with_borrow_mut(std::mem::take),
            [(1, stored)],
            "oper {oper:#x} by {divisor}"
        );
    }
}
