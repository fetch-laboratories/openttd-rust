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
use std::sync::atomic::{AtomicU8, Ordering};

/// A test's `DeterministicSpriteGroup`: the members Action 2 builds, each in its own
/// allocation, so that a leaf's borrow of one leaves the addresses of the others valid, as the
/// members of the C++ group are.
struct Deterministic {
    adjusts: *mut Vec<DeterministicSpriteGroupAdjust>,
    ranges: *mut Vec<DeterministicSpriteGroupRange>,
    default_result: *mut DeterministicSpriteGroupResult,
}
impl Drop for Deterministic {
    fn drop(&mut self) {
        free(self.adjusts);
        free(self.ranges);
        free(self.default_result);
    }
}
/// A test's `TileLayoutSpriteGroup`, which is its own `dts`.
struct LayoutNode {
    sequence: u32,
    /// `ground.sprite` and `ground.pal`.
    ground: [u32; 2],
    consistent_max_offset: u32,
}
/// A group of the test's pool, owned through the raw pointer its allocation returned, which is
/// the group's address and from which every leaf's pointer derives.
enum Node {
    Callback(*mut u16),
    Deterministic(*mut Deterministic),
    Layout(*mut LayoutNode),
    Production(*mut TestProductionGroup),
}
impl Node {
    fn address(&self) -> *const SpriteGroup {
        match *self {
            Node::Callback(node) => node.cast_const().cast(),
            Node::Deterministic(node) => node.cast_const().cast(),
            Node::Layout(node) => node.cast_const().cast(),
            Node::Production(node) => node.cast_const().cast(),
        }
    }
}
impl Drop for Node {
    fn drop(&mut self) {
        match *self {
            Node::Callback(node) => free(node),
            Node::Deterministic(node) => free(node),
            Node::Layout(node) => free(node),
            Node::Production(node) => free(node),
        }
    }
}
/// A new allocation of the pool, owned by its raw pointer.
fn alloc<T>(value: T) -> *mut T {
    Box::into_raw(Box::new(value))
}
/// Free an allocation [`alloc`] made.
#[allow(unsafe_code, reason = "the pool's own allocations")]
fn free<T>(allocation: *mut T) {
    // SAFETY: `allocation` came from `alloc` and is freed once, by its owner's drop.
    drop(unsafe { Box::from_raw(allocation) });
}
/// Run `f` on the value of an allocation [`alloc`] made, which `f` cannot keep borrowed.
#[allow(unsafe_code, reason = "the pool's own allocations")]
fn with<T, R>(allocation: *mut T, f: impl FnOnce(&mut T) -> R) -> R {
    // SAFETY: Each test holds GLOBAL_LOCK; every pointer passed here is a live pool
    // allocation (owned by a `Node` or `Deterministic` until the pool is cleared), and the
    // borrow ends with `f`, before any other access to the allocation.
    f(unsafe { &mut *allocation })
}
struct World {
    nodes: Vec<Node>,
    errors: Vec<u32>,
    error_data: Vec<Vec<u8>>,
    statuses: Vec<u8>,
}
static WORLD: GameState<World> = GameState::new(World {
    nodes: Vec::new(),
    errors: Vec::new(),
    error_data: Vec::new(),
    statuses: Vec::new(),
});
static VERSION: AtomicU8 = AtomicU8::new(8);

#[allow(unsafe_code, reason = "the test's serialized pool")]
fn world<'a>() -> &'a mut World {
    // SAFETY: Each test holds GLOBAL_LOCK, and no borrow outlives a leaf call.
    unsafe { &mut *WORLD.get() }
}
/// `_cur_gps`, borrowed between parses only.
#[allow(unsafe_code, reason = "the loader's state, which the test serializes")]
fn gps<'a>() -> &'a mut crate::newgrf_loading::GrfProcessingState {
    // SAFETY: Each test holds GLOBAL_LOCK, and no borrow lives across a parse.
    unsafe { &mut *cur_gps() }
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
/// The member allocations of a deterministic group.
#[derive(Clone, Copy)]
struct Members {
    adjusts: *mut Vec<DeterministicSpriteGroupAdjust>,
    ranges: *mut Vec<DeterministicSpriteGroupRange>,
    default_result: *mut DeterministicSpriteGroupResult,
}
fn members_of(group: *const SpriteGroup) -> Members {
    let index = index(group);
    let Node::Deterministic(node) = world().nodes[index] else {
        panic!("group is not deterministic")
    };
    with(node, |d| Members {
        adjusts: d.adjusts,
        ranges: d.ranges,
        default_result: d.default_result,
    })
}
fn adjusts_of<R>(
    group: *const SpriteGroup,
    f: impl FnOnce(&mut Vec<DeterministicSpriteGroupAdjust>) -> R,
) -> R {
    with(members_of(group).adjusts, f)
}
fn ranges_of<R>(
    group: *const SpriteGroup,
    f: impl FnOnce(&mut Vec<DeterministicSpriteGroupRange>) -> R,
) -> R {
    with(members_of(group).ranges, f)
}
fn layout_ptr(group: *const SpriteGroup) -> *mut LayoutNode {
    let index = index(group);
    let Node::Layout(layout) = world().nodes[index] else {
        panic!("group is not a layout")
    };
    layout
}
fn callback_of(group: *const SpriteGroup) -> u16 {
    let index = index(group);
    let Node::Callback(value) = world().nodes[index] else {
        panic!("group is not a callback result")
    };
    with(value, |value| *value)
}
fn production_of<R>(group: *const SpriteGroup, f: impl FnOnce(&mut TestProductionGroup) -> R) -> R {
    let index = index(group);
    let Node::Production(production) = world().nodes[index] else {
        panic!("group is not a production")
    };
    with(production, f)
}

extern "C" fn callback_result_sprite_group_new(value: u16) -> *const SpriteGroup {
    push(Node::Callback(alloc(value)))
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
    push(Node::Deterministic(alloc(Deterministic {
        adjusts: alloc(Vec::new()),
        ranges: alloc(Vec::new()),
        default_result: alloc(DeterministicSpriteGroupResult {
            calculated_result: false,
            group: ptr::null(),
        }),
    })))
}
extern "C" fn deterministic_adjusts_emplace_back(
    group: *const SpriteGroup,
) -> *mut DeterministicSpriteGroupAdjust {
    adjusts_of(group, |adjusts| {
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
    })
}
extern "C" fn deterministic_ranges_emplace_back(
    group: *const SpriteGroup,
) -> *mut DeterministicSpriteGroupRange {
    ranges_of(group, |ranges| {
        ranges.push(DeterministicSpriteGroupRange {
            result: DeterministicSpriteGroupResult {
                calculated_result: false,
                group: ptr::null(),
            },
            low: 0,
            high: 0,
        });
        ptr::from_mut(ranges.last_mut().unwrap())
    })
}
extern "C" fn deterministic_set_error_group(_: *const SpriteGroup, _: *const SpriteGroup) {}
extern "C" fn tile_layout_sprite_group_new() -> *const SpriteGroup {
    push(Node::Layout(alloc(LayoutNode {
        sequence: 0,
        ground: [0; 2],
        consistent_max_offset: 0,
    })))
}
extern "C" fn dts(group: *const SpriteGroup) -> *mut NewGRFSpriteLayout {
    layout_ptr(group).cast()
}
/// Each layout is its group, a test's `LayoutNode`.
extern "C" fn allocate(layout: *mut NewGRFSpriteLayout, count: u32) {
    with(layout_ptr(layout.cast()), |layout| layout.sequence = count);
}
extern "C" fn layout_storage(layout: *mut NewGRFSpriteLayout) -> LayoutStorage {
    // The members' addresses derive from the allocation's own pointer, not from a borrow.
    let layout = layout_ptr(layout.cast());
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
    push(Node::Production(alloc(TestProductionGroup {
        version: 0,
        num_input: 0,
        subtract_input: [0; crate::industry_type::INDUSTRY_NUM_INPUTS],
        cargo_input: [CargoType(0); crate::industry_type::INDUSTRY_NUM_INPUTS],
        num_output: 0,
        add_output: [0; crate::industry_type::INDUSTRY_NUM_OUTPUTS],
        cargo_output: [CargoType(0); crate::industry_type::INDUSTRY_NUM_OUTPUTS],
        again: 0,
    })))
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
    let (len, data) = adjusts_of(group, |adjusts| (adjusts.len(), adjusts.as_ptr()));
    // SAFETY: The caller passes a writable size.
    unsafe { size.write(len) };
    data
}
/// `&DeterministicSpriteGroup::default_result` of a test group.
extern "C" fn default_result(group: *const SpriteGroup) -> *const DeterministicSpriteGroupResult {
    members_of(group).default_result
}
/// The sprite-group table over the test's groups.
const COMMON: newgrf_spritegroup::Services = construction_table(adjusts, default_result);
extern "C" fn common() -> *const newgrf_spritegroup::Services {
    &COMMON
}

const SERVICES: Services = Services {
    allocate,
    allocate_registers: unreachable1,
    callback_result_sprite_group_new,
    common,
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
    world().statuses.push(status.0);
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
    world().errors.push(message.0);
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
}
impl Fixture {
    fn new() -> Box<Self> {
        let mut shared = SHARED;
        crate::cargo_registry::stub_test_label_file(&mut shared);
        shared.grf_file_version = grf_file_version;
        let mut f = Box::new(Self {
            shared,
            global: crate::newgrf::TEST_TABLE,
            engine: crate::engine_loading::TEST_TABLE,
            loading: LOADING_TEST_TABLE,
            file: Box::new(0),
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
        let state = gps();
        state.grffile = (&raw mut *f.file).cast();
        state.nfo_line = 485;
        state.skip_sprites = 0;
        state.spritegroups.fill(ptr::null());
        reset_callbacks(false);
        f
    }
    #[allow(unsafe_code, reason = "the reader over the test's bytes")]
    fn parse(&self, bytes: &[u8]) -> (bool, usize) {
        // SAFETY: `bytes` outlives the reader and is not written.
        let mut reader = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
        let done = new_sprite_group(&self.loading, &mut reader).is_ok();
        (done, reader.remaining())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        reset_callbacks(true);
        let state = gps();
        state.grffile = ptr::null_mut();
        state.nfo_line = 0;
        state.skip_sprites = 0;
        state.spritegroups.fill(ptr::null());
        world().nodes.clear();
    }
}
fn slot(id: usize) -> *const SpriteGroup {
    gps().spritegroups[id]
}
fn skip_sprites() -> i32 {
    gps().skip_sprites
}
fn clear_skip_sprites() {
    gps().skip_sprites = 0;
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
    assert_eq!(ranges_of(published, |ranges| ranges.len()), 1);
    let first_callback = ranges_of(published, |ranges| ranges[0].result.group);
    assert_eq!(callback_of(first_callback), 3);

    // A truncated group allocates its node and interned callback, yet never publishes.
    let before = count();
    let (done, left) = f.parse(&[1, 200, 0x81, 0x0C, 0, 255, 1, 4, 128]);
    assert!(!done);
    assert_eq!(left, 0);
    assert_eq!(slot(200), published);
    assert_eq!(count(), before + 2);
    let partial = handle(before);
    assert_eq!(adjusts_of(partial, |adjusts| adjusts.len()), 1);
    assert_eq!(adjusts_of(partial, |adjusts| adjusts[0].and_mask), 255);
    assert!(ranges_of(partial, |ranges| ranges.is_empty()));
    assert_eq!(callback_of(handle(before + 1)), 4);

    // A repeated callback result is interned, within one load.
    let before = count();
    assert!(
        f.parse(&[1, 201, 0x81, 0x0C, 0, 255, 1, 3, 128, 0, 255, 255, 127])
            .0
    );
    assert_eq!(
        ranges_of(slot(201), |ranges| ranges[0].result.group),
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
        callback_of(ranges_of(slot(203), |ranges| ranges[0].result.group)),
        3
    );
    VERSION.store(8, Ordering::SeqCst);
    assert!(
        f.parse(&[1, 204, 0x81, 0x0C, 0, 255, 1, 3, 255, 0, 255, 255, 127])
            .0
    );
    assert_eq!(
        callback_of(ranges_of(slot(204), |ranges| ranges[0].result.group)),
        0x7F03
    );

    // A layout truncated inside its ground sprite stays allocated and unpublished.
    let before = count();
    let (done, left) = f.parse(&[9, 205, 1, 1, 0, 0]);
    assert!(!done);
    assert_eq!(left, 1);
    assert_eq!(count(), before + 1);
    let layout = layout_ptr(handle(before));
    assert_eq!(with(layout, |layout| layout.sequence), 1);
    assert_eq!(with(layout, |layout| layout.ground), [1, 0]);
    assert!(slot(205).is_null());

    // Too many production inputs disables the file with the original's error data.
    assert!(f.parse(&[10, 206, 2, 17]).0);
    assert_eq!(
        world().error_data.last().unwrap(),
        b"too many inputs (max 16)"
    );
    assert_eq!(
        world().errors.last(),
        Some(&STR_NEWGRF_ERROR_INDPROD_CALLBACK.0)
    );
    assert_eq!(world().statuses.last(), Some(&GRFStatus::GCS_DISABLED.0));
    assert!(slot(206).is_null());
    assert_eq!(skip_sprites(), -1);

    // A ground sprite with an invalid flag disables the file as an invalid layout.
    clear_skip_sprites();
    assert!(f.parse(&[9, 209, 0x41, 1, 0, 0, 0, 16, 0]).0);
    assert_eq!(
        world().errors.last(),
        Some(&STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT.0)
    );
    assert_eq!(world().statuses.last(), Some(&GRFStatus::GCS_DISABLED.0));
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
        Some(&STR_NEWGRF_ERROR_INDPROD_CALLBACK.0)
    );
    assert_eq!(world().statuses.last(), Some(&GRFStatus::GCS_DISABLED.0));
    assert!(slot(207).is_null());
    assert_eq!(skip_sprites(), -1);

    // A cargo outside the file's list marks the group's version invalid and publishes it.
    clear_skip_sprites();
    assert!(f.parse(&[10, 208, 2, 1, 255, 9, 0, 0]).0);
    let invalid = slot(208);
    assert_eq!(production_of(invalid, |p| p.version), 255);
    assert_eq!(
        production_of(invalid, |p| p.cargo_input[0]),
        CargoType::INVALID_CARGO
    );
    assert_eq!(production_of(invalid, |p| p.subtract_input[0]), 9);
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
    let first = ranges_of(slot(251), |ranges| ranges[0].result.group);
    let before = count();
    assert!(parse(252));
    let second = ranges_of(slot(252), |ranges| ranges[0].result.group);
    assert_eq!(first, second);
    assert_eq!(count(), before + 1);
}
