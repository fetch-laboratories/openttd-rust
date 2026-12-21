/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Action2 partial reads, publication and the callback interner (#736 W).
//!
//! Moved from `Action2PartialRead` of `tools/simulation/newgrf-loading-console.cpp` and the
//! Catch2 interner case of `src/tests/newgrf_loading.cpp`. The inputs and literal
//! expectations are that fixture's, which passed on the unchanged original's
//! `NewSpriteGroup` (the reference role runs the fixture). The real Rust parser builds its
//! groups in the real sprite-group pool, which each test cleans before and after its parses,
//! so a group's pool index is its order of allocation. The file-loaded graph and resolver
//! consumers stay native; `install_test_labels` stands in for the cargo table, and the
//! fixture's file is a real record.
use super::*;
use crate::cargo_type::CargoType;
use crate::newgrf_config::{GRFConfig, GRFStatus};
use crate::newgrf_loading::TEST_TABLE as LOADING_TEST_TABLE;
use crate::test_tables::SHARED;
use std::cell::RefCell;

/// The group of pool index `index`.
fn handle(index: usize) -> *const SpriteGroup {
    newgrf_spritegroup::get(SpriteGroupID::from_base(u32::try_from(index).unwrap()))
}
/// The record of kind `T` that `group` starts, after checking its kind.
#[expect(unsafe_code, reason = "a borrow of a live pooled group between parses")]
fn record<'a, T: SpriteGroupRecord>(group: *const SpriteGroup) -> &'a T {
    assert!(!group.is_null());
    // SAFETY: The test holds GLOBAL_LOCK and no parse runs while the borrow lives; the group
    // is live until the fixture cleans the pool, and its kind is `T`'s.
    unsafe {
        assert_eq!((*group).kind, T::KIND);
        &*group.cast::<T>()
    }
}
fn deterministic_of<'a>(group: *const SpriteGroup) -> &'a DeterministicSpriteGroup {
    record(group)
}
fn layout_of<'a>(group: *const SpriteGroup) -> &'a TileLayoutSpriteGroup {
    record(group)
}
fn callback_of(group: *const SpriteGroup) -> u16 {
    record::<CallbackResultSpriteGroup>(group).result
}
fn production_of<'a>(group: *const SpriteGroup) -> &'a IndustryProductionSpriteGroup {
    record(group)
}
/// The sprite-group table the shared table names; Action 2 reaches none of it.
extern "C" fn common() -> *const newgrf_spritegroup::Services {
    &newgrf_spritegroup::TEST_TABLE
}

/// The loader table and the tables its route to Action 2 reaches, with the current file a
/// stand-in that only stubs receive.
struct Fixture {
    shared: crate::services::Services,
    global: crate::newgrf::Services,
    engine: crate::engine_loading::Services,
    loading: LoadingServices,
    file: Box<crate::newgrf::GRFFile>,
    /// The current file's config, whose status and errors the loader writes in place.
    config: Box<GRFConfig>,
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
        shared.sprite_groups = common;
        let mut f = Box::new(Self {
            shared,
            global: crate::newgrf::TEST_TABLE,
            engine: crate::engine_loading::TEST_TABLE,
            loading: LOADING_TEST_TABLE,
            file: Box::new(crate::cargo_registry::test_label_file(&[])),
            config: Box::new(GRFConfig::new(crate::industrytype::NativeVec::new())),
            action: new_sprite_group,
        });
        f.global.shared = &raw const f.shared;
        f.engine.shared = &raw const f.shared;
        f.loading.engine = &raw const f.engine;
        f.loading.global = &raw const f.global;
        newgrf_spritegroup::clean_pool();
        // SAFETY: The test holds GLOBAL_LOCK; the borrow ends before any parse.
        unsafe {
            let state = &mut *cur_gps();
            state.grffile = &raw mut *f.file;
            state.grfconfig = &raw mut *f.config;
            state.nfo_line = 485;
            state.skip_sprites = 0;
            state.spritegroups.fill(ptr::null());
        }
        reset_callbacks(false);
        f
    }
    /// Parse one action. The config starts each parse with no errors and an unknown status,
    /// so that what the parse wrote is all there is to observe.
    #[allow(
        unsafe_code,
        reason = "the reader over the test's bytes and the loader's current config"
    )]
    fn parse(&self, bytes: &[u8]) -> (bool, usize) {
        // SAFETY: The test holds GLOBAL_LOCK; the config is the fixture's, and no borrow of it
        // spans the parse.
        let config = unsafe { (*cur_gps()).grfconfig };
        // SAFETY: As above.
        unsafe { (*config).errors.clear() };
        // SAFETY: As above.
        unsafe { (*config).status = GRFStatus::GCS_UNKNOWN };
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
            state.grfconfig = ptr::null_mut();
            state.nfo_line = 0;
            state.skip_sprites = 0;
            state.spritegroups.fill(ptr::null());
        }
        newgrf_spritegroup::clean_pool();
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
#[expect(unsafe_code, reason = "reads the live pool between parses")]
fn count() -> usize {
    // SAFETY: As `slot`.
    unsafe { newgrf_spritegroup::sprite_groups().num_items() }
}

#[test]
fn partial_reads_publication_and_interner() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let mut f = Fixture::new();

    // First publication of a deterministic group with one callback range.
    assert!(
        f.parse(&[1, 200, 0x81, 0x0C, 0, 255, 1, 3, 128, 0, 255, 255, 127])
            .0
    );
    let published = slot(200);
    assert_eq!(deterministic_of(published).ranges.len(), 1);
    let first_callback = deterministic_of(published).ranges[0].result.group;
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
    assert_eq!(partial.adjusts.len(), 1);
    assert_eq!(partial.adjusts[0].and_mask, 255);
    assert!(partial.ranges.is_empty());
    assert_eq!(callback_of(handle(before + 1)), 4);

    // A repeated callback result is interned, within one load.
    let before = count();
    assert!(
        f.parse(&[1, 201, 0x81, 0x0C, 0, 255, 1, 3, 128, 0, 255, 255, 127])
            .0
    );
    assert_eq!(
        deterministic_of(slot(201)).ranges[0].result.group,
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
    f.file.grf_version = 7;
    assert!(
        f.parse(&[1, 203, 0x81, 0x0C, 0, 255, 1, 3, 255, 0, 255, 255, 127])
            .0
    );
    assert_eq!(
        callback_of(deterministic_of(slot(203)).ranges[0].result.group),
        3
    );
    f.file.grf_version = 8;
    assert!(
        f.parse(&[1, 204, 0x81, 0x0C, 0, 255, 1, 3, 255, 0, 255, 255, 127])
            .0
    );
    assert_eq!(
        callback_of(deterministic_of(slot(204)).ranges[0].result.group),
        0x7F03
    );

    // A layout truncated inside its ground sprite stays allocated and unpublished.
    let before = count();
    let (done, left) = f.parse(&[9, 205, 1, 1, 0, 0]);
    assert!(!done);
    assert_eq!(left, 1);
    assert_eq!(count(), before + 1);
    let layout = layout_of(handle(before));
    assert_eq!(layout.dts.seq.len(), 1);
    assert_eq!(
        layout.dts.ground,
        crate::gfx_type::PalSpriteID { sprite: 1, pal: 0 }
    );
    assert!(slot(205).is_null());

    // Too many production inputs disables the file with the original's error data.
    assert!(f.parse(&[10, 206, 2, 17]).0);
    assert_eq!(
        f.config.errors.last().unwrap().data.as_slice(),
        b"too many inputs (max 16)"
    );
    assert_eq!(
        f.config.errors.last().map(|error| error.message.base()),
        Some(STR_NEWGRF_ERROR_INDPROD_CALLBACK.base())
    );
    assert_eq!(
        Some(f.config.status.to_underlying()),
        Some(GRFStatus::GCS_DISABLED.to_underlying())
    );
    assert!(slot(206).is_null());
    assert_eq!(skip_sprites(), -1);

    // A ground sprite with an invalid flag disables the file as an invalid layout.
    clear_skip_sprites();
    assert!(f.parse(&[9, 209, 0x41, 1, 0, 0, 0, 16, 0]).0);
    assert_eq!(
        f.config.errors.last().map(|error| error.message.base()),
        Some(STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT.base())
    );
    assert_eq!(
        Some(f.config.status.to_underlying()),
        Some(GRFStatus::GCS_DISABLED.to_underlying())
    );
    assert!(slot(209).is_null());
}

#[test]
fn production_duplicate_and_invalid_cargo() {
    static LABELS: [u32; 1] = [0x4C49_414D];
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    crate::cargo_registry::install_test_labels(&LABELS, &[0]);
    let mut f = Fixture::new();
    *f.file = crate::cargo_registry::test_label_file(&LABELS);

    // A repeated input cargo disables the file; the group is never published.
    assert!(f.parse(&[10, 207, 2, 2, 0, 9, 0]).0);
    assert_eq!(
        f.config.errors.last().unwrap().data.as_slice(),
        b"duplicate input cargo"
    );
    assert_eq!(
        f.config.errors.last().map(|error| error.message.base()),
        Some(STR_NEWGRF_ERROR_INDPROD_CALLBACK.base())
    );
    assert_eq!(
        Some(f.config.status.to_underlying()),
        Some(GRFStatus::GCS_DISABLED.to_underlying())
    );
    assert!(slot(207).is_null());
    assert_eq!(skip_sprites(), -1);

    // A cargo outside the file's list marks the group's version invalid and publishes it.
    clear_skip_sprites();
    assert!(f.parse(&[10, 208, 2, 1, 255, 9, 0, 0]).0);
    let invalid = production_of(slot(208));
    assert_eq!(invalid.version, 255);
    assert_eq!(invalid.cargo_input[0], CargoType::INVALID_CARGO);
    assert_eq!(invalid.subtract_input[0], 9);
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
    let first = deterministic_of(slot(251)).ranges[0].result.group;
    let before = count();
    assert!(parse(252));
    let second = deterministic_of(slot(252)).ranges[0].result.group;
    assert_eq!(first, second);
    assert_eq!(count(), before + 1);
}

#[cfg(test)]
thread_local! {
    /// The native divisions `ParamSet` asked for.
    static DIVISIONS: RefCell<Vec<(&'static str, i32, i32)>> = const { RefCell::new(Vec::new()) };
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
    newgrf_spritegroup::TEST_TABLE.with_divisions(record_divide, record_remainder);
extern "C" fn division_table() -> *const newgrf_spritegroup::Services {
    &DIVISION_TABLE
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
        // The file's 16 parameters: parameter 5 the divisor, parameter 1 a marker the store
        // replaces.
        let mut param = vec![0; 16];
        param[1] = 0xDEAD_BEEF;
        param[5] = divisor;
        f.file.param = crate::industrytype::NativeVec::from_vec(param);
        DIVISIONS.with_borrow_mut(Vec::clear);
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
            f.file.param.as_slice(),
            [0, stored, 0, 0, 0, divisor, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            "oper {oper:#x} by {divisor}"
        );
    }
}
