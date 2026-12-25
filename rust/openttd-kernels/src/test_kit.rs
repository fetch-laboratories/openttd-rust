/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared safe test utilities: RAII thread-local guards and in-memory `CommandCostServices`.
//!
//! Prefer these helpers over per-file `CommandCostServices` mocks and hand-rolled `Drop` guards
//! when writing new unit tests. For in-memory tile maps, see [`crate::map_func::fixture::TestMap`].
//! For address-stable, drop-safe in-memory pools, see [`TestPool`].

#![forbid(unsafe_code)]

use crate::company_type::Owner;
use crate::economy_type::ExpensesType;
pub(crate) use crate::pool::fixture::TestPool;
use crate::services::{ByteSpan, CommandCost, CommandCostServices, CommandCostStorage, Cost};
use crate::strings_type::StringID;
use crate::tile_type::TileIndex;
use std::cell::{Cell, RefCell};
use std::sync::{LockResult, Mutex, MutexGuard, PoisonError};
use std::thread::LocalKey;

/// Temporarily replaces a thread-local `Cell<T>` value and restores the prior value on drop,
/// including when a test unwinds.
pub(crate) struct ScopedTls<T: Copy + 'static> {
    key: &'static LocalKey<Cell<T>>,
    previous: T,
}

impl<T: Copy + 'static> ScopedTls<T> {
    /// Replace `key`'s value with `value` until the returned guard is dropped.
    #[must_use]
    pub(crate) fn set(key: &'static LocalKey<Cell<T>>, value: T) -> Self {
        Self {
            key,
            previous: key.replace(value),
        }
    }
}

impl<T: Copy + 'static> Drop for ScopedTls<T> {
    fn drop(&mut self) {
        self.key.set(self.previous);
    }
}

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    /// How many [`FixtureLock`]s this thread holds.
    static FIXTURE_LOCKS: Cell<usize> = const { Cell::new(0) };
}

/// The type of `town::tests::GLOBAL_LOCK`, which a test takes before any [`FixtureLock`]. Two
/// tests that take the two in opposite orders can each hold the lock the other waits for, and
/// hang the run; so the wrong order fails here every time, whether or not such a test runs.
pub(crate) struct OuterLock(Mutex<()>);

impl OuterLock {
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(()))
    }

    #[track_caller]
    pub(crate) fn lock(&self) -> LockResult<MutexGuard<'_, ()>> {
        assert_eq!(
            FIXTURE_LOCKS.get(),
            0,
            "lock order: take GLOBAL_LOCK before the fixture locks this test holds"
        );
        self.0.lock()
    }
}

/// A shared fixture's lock, which a test that needs both takes after `GLOBAL_LOCK`
/// ([`OuterLock`]). The order among fixture locks is not checked.
pub(crate) struct FixtureLock(Mutex<()>);

/// A held [`FixtureLock`].
#[must_use = "the lock is held only while the guard lives"]
pub(crate) struct FixtureGuard {
    _guard: MutexGuard<'static, ()>,
}

impl FixtureLock {
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(()))
    }

    /// Take the lock, also after a test failed while it held it.
    pub(crate) fn lock(&'static self) -> FixtureGuard {
        let guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        FIXTURE_LOCKS.set(FIXTURE_LOCKS.get() + 1);
        FixtureGuard { _guard: guard }
    }
}

impl Drop for FixtureGuard {
    fn drop(&mut self) {
        FIXTURE_LOCKS.set(FIXTURE_LOCKS.get() - 1);
    }
}

/// Snapshot of an in-memory fake `CommandCost` manipulated through [`FAKE_COMMAND_COSTS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RecordedCost {
    /// Whether the command failed (distinguishes `CMD_ERROR` with `INVALID_STRING_ID` from success).
    pub(crate) failed: bool,
    /// Accumulated cost amount.
    pub(crate) cost: i64,
    /// Expense category (`ExpensesType::INVALID_EXPENSES` when unset).
    pub(crate) expense: ExpensesType,
    /// Primary error string (`INVALID_STRING_ID` when unset or `CMD_ERROR`).
    pub(crate) error: StringID,
    /// Extra error string (`INVALID_STRING_ID` when unset).
    pub(crate) extra_error: StringID,
    /// Optional numeric parameter attached by `error_param`.
    pub(crate) error_param: Option<u64>,
    /// Optional owner attached by `error_owner` or `encode_owned_by`.
    pub(crate) error_owner: Option<Owner>,
    /// Optional tile attached by `encode_owned_by`.
    pub(crate) error_tile: Option<TileIndex>,
    /// Whether `set_encoded_message` was called (with its byte count).
    pub(crate) encoded_message_len: Option<usize>,
}

impl Default for RecordedCost {
    fn default() -> Self {
        Self {
            failed: false,
            cost: 0,
            expense: ExpensesType::INVALID_EXPENSES,
            error: StringID::INVALID_STRING_ID,
            extra_error: StringID::INVALID_STRING_ID,
            error_param: None,
            error_owner: None,
            error_tile: None,
            encoded_message_len: None,
        }
    }
}

impl RecordedCost {
    /// Whether the command succeeded.
    #[must_use]
    pub(crate) const fn succeeded(self) -> bool {
        !self.failed
    }
}

#[cfg(test)]
thread_local! {
    static COST_SLOTS: RefCell<Vec<Option<RecordedCost>>> = const { RefCell::new(Vec::new()) };
}

fn alloc_slot(initial: RecordedCost) -> *mut CommandCost {
    COST_SLOTS.with_borrow_mut(|slots| {
        let index = if let Some(free) = slots.iter().position(Option::is_none) {
            slots[free] = Some(initial);
            free
        } else {
            slots.push(Some(initial));
            slots.len() - 1
        };
        std::ptr::without_provenance_mut(index + 1)
    })
}

fn free_slot(ptr: *mut CommandCost) {
    let index = ptr
        .addr()
        .checked_sub(1)
        .expect("fake CommandCost pointer must be non-null");
    COST_SLOTS.with_borrow_mut(|slots| {
        slots[index] = None;
    });
}

fn with_slot<R>(ptr: *const CommandCost, body: impl FnOnce(&RecordedCost) -> R) -> R {
    let index = ptr
        .addr()
        .checked_sub(1)
        .expect("fake CommandCost pointer must be non-null");
    COST_SLOTS.with_borrow(|slots| {
        let slot = slots[index]
            .as_ref()
            .expect("fake CommandCost slot must be live");
        body(slot)
    })
}

fn with_slot_mut<R>(ptr: *mut CommandCost, body: impl FnOnce(&mut RecordedCost) -> R) -> R {
    let index = ptr
        .addr()
        .checked_sub(1)
        .expect("fake CommandCost pointer must be non-null");
    COST_SLOTS.with_borrow_mut(|slots| {
        let slot = slots[index]
            .as_mut()
            .expect("fake CommandCost slot must be live");
        body(slot)
    })
}

/// An empty directory of one test, deleted with its contents when dropped.
pub(crate) struct TestDir(std::path::PathBuf);

impl TestDir {
    /// Create the directory, with a name no other test or process has.
    pub(crate) fn new() -> Self {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("openttd-rust-test-{}-{count}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).expect("a new directory");
        Self(path)
    }

    /// The directory.
    pub(crate) fn path(&self) -> &std::path::Path {
        &self.0
    }

    /// `name` in the directory, as the game's encoding writes it.
    pub(crate) fn name(&self, name: &str) -> Vec<u8> {
        crate::stdio::fs2ottd(self.0.join(name).as_os_str())
    }

    /// Write `contents` to the file `name`, creating its directories, and return its name.
    pub(crate) fn write(&self, name: &str, contents: &[u8]) -> Vec<u8> {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("the directories");
        std::fs::write(path, contents).expect("the file");
        self.name(name)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        // A directory that stays behind fails no test.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Leak `value` into `'static` storage for test fixtures that install borrowed service tables.
#[must_use]
pub(crate) fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

extern "C" fn fake_construct(_: *mut CommandCostStorage) -> *mut CommandCost {
    alloc_slot(RecordedCost::default())
}

extern "C" fn fake_destroy(ptr: *mut CommandCost) {
    free_slot(ptr);
}

extern "C" fn fake_zero(ptr: *mut CommandCost) {
    with_slot_mut(ptr, |s| {
        *s = RecordedCost {
            failed: false,
            ..RecordedCost::default()
        };
    });
}

extern "C" fn fake_error(ptr: *mut CommandCost, msg: u32) {
    with_slot_mut(ptr, |s| {
        *s = RecordedCost {
            failed: true,
            error: StringID::from_base(msg),
            ..RecordedCost::default()
        };
    });
}

extern "C" fn fake_error_extra(ptr: *mut CommandCost, msg: u32, extra: u32) {
    with_slot_mut(ptr, |s| {
        *s = RecordedCost {
            failed: true,
            error: StringID::from_base(msg),
            extra_error: StringID::from_base(extra),
            ..RecordedCost::default()
        };
    });
}

extern "C" fn fake_error_param(ptr: *mut CommandCost, msg: u32, param: u64) {
    with_slot_mut(ptr, |s| {
        *s = RecordedCost {
            failed: true,
            error: StringID::from_base(msg),
            error_param: Some(param),
            ..RecordedCost::default()
        };
    });
}

extern "C" fn fake_error_owner(ptr: *mut CommandCost, owner: Owner) {
    with_slot_mut(ptr, |s| s.error_owner = Some(owner));
}

extern "C" fn fake_encode_owned_by(ptr: *mut CommandCost, owner: Owner, tile: TileIndex) {
    with_slot_mut(ptr, |s| {
        s.error_owner = Some(owner);
        s.error_tile = Some(tile);
    });
}

extern "C" fn fake_make_error(ptr: *mut CommandCost, msg: u32) {
    let message = StringID::from_base(msg);
    assert_ne!(
        message,
        StringID::INVALID_STRING_ID,
        "MakeError requires a valid StringID (src/command_type.h:138)"
    );
    with_slot_mut(ptr, |s| {
        s.failed = true;
        s.error = message;
        s.extra_error = StringID::INVALID_STRING_ID;
    });
}

extern "C" fn fake_expense_money(ptr: *mut CommandCost, expense: u8, cost: i64) {
    with_slot_mut(ptr, |s| {
        *s = RecordedCost {
            failed: false,
            cost,
            expense: ExpensesType::from_underlying(expense),
            ..RecordedCost::default()
        };
    });
}

extern "C" fn fake_amount(ptr: *mut CommandCost, amount: i64) {
    with_slot_mut(ptr, |s| s.cost = s.cost.saturating_add(amount));
}

extern "C" fn fake_add(dst: *mut CommandCost, src: *mut CommandCost) {
    let incoming = with_slot(src.cast_const(), |s| *s);
    let mut moved_encoded = false;
    with_slot_mut(dst, |s| {
        s.cost = s.cost.saturating_add(incoming.cost);
        if !s.failed && incoming.failed {
            s.failed = true;
            s.error = incoming.error;
            s.encoded_message_len = incoming.encoded_message_len;
            moved_encoded = true;
        }
    });
    if moved_encoded {
        with_slot_mut(src, |s| s.encoded_message_len = None);
    }
}

extern "C" fn fake_move_cost(dst: *mut CommandCost, src: *mut CommandCost) {
    let incoming = with_slot(src.cast_const(), |s| *s);
    with_slot_mut(dst, |s| *s = incoming);
}

extern "C" fn fake_success(ptr: *const CommandCost) -> bool {
    with_slot(ptr, |s| s.succeeded())
}

extern "C" fn fake_error_message(ptr: *const CommandCost) -> u32 {
    with_slot(ptr, |s| s.error.base())
}

extern "C" fn fake_money(ptr: *const CommandCost) -> i64 {
    with_slot(ptr, |s| s.cost)
}

extern "C" fn fake_expense(ptr: *const CommandCost) -> ExpensesType {
    with_slot(ptr, |s| s.expense)
}

extern "C" fn fake_set_encoded_message(ptr: *mut CommandCost, msg: ByteSpan) {
    with_slot_mut(ptr, |s| s.encoded_message_len = Some(msg.size));
}

/// Complete, pure-Rust in-memory `CommandCostServices` for unit tests.
///
/// Pair with [`FakeCost`] to inspect costs, expenses, and errors without hand-writing a
/// per-file `CommandCostServices` mock.
pub(crate) const FAKE_COMMAND_COSTS: CommandCostServices = CommandCostServices {
    add: fake_add,
    amount: fake_amount,
    construct: fake_construct,
    destroy: fake_destroy,
    encode_owned_by: fake_encode_owned_by,
    error: fake_error,
    error_extra: fake_error_extra,
    error_message: fake_error_message,
    error_owner: fake_error_owner,
    error_param: fake_error_param,
    expense: fake_expense,
    expense_money: fake_expense_money,
    make_error: fake_make_error,
    money: fake_money,
    move_cost: fake_move_cost,
    set_encoded_message: fake_set_encoded_message,
    success: fake_success,
    zero: fake_zero,
};

/// RAII handle for an in-memory `CommandCost` backed by [`FAKE_COMMAND_COSTS`].
pub(crate) struct FakeCost {
    ptr: *mut CommandCost,
}

impl FakeCost {
    /// Allocate a zeroed successful cost slot.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            ptr: alloc_slot(RecordedCost::default()),
        }
    }

    /// Raw opaque pointer accepted by [`FAKE_COMMAND_COSTS`] callbacks.
    #[must_use]
    pub(crate) const fn as_ptr(&self) -> *mut CommandCost {
        self.ptr
    }

    /// Borrow as a [`Cost`] bound to [`FAKE_COMMAND_COSTS`].
    #[must_use]
    pub(crate) const fn cost(&self) -> Cost<'static> {
        Cost(self.ptr, &FAKE_COMMAND_COSTS)
    }

    /// Current recorded state.
    #[must_use]
    pub(crate) fn state(&self) -> RecordedCost {
        with_slot(self.ptr.cast_const(), |s| *s)
    }
}

impl Drop for FakeCost {
    fn drop(&mut self) {
        free_slot(self.ptr);
    }
}

#[cfg(test)]
mod tests {
    use super::{FAKE_COMMAND_COSTS, FakeCost, FixtureLock, OuterLock, ScopedTls};
    use crate::company_type::Owner;
    use crate::economy_type::ExpensesType;
    use crate::services::ByteSpan;
    use crate::strings_type::StringID;
    use crate::test_tables::{
        const_default0, const_default1, const_false0, const_false1, const_true0, const_true1,
        noop0, noop1, noop2, noop3,
    };
    use crate::tile_type::TileIndex;
    use std::cell::Cell;

    #[test]
    fn the_outer_lock_is_free_to_take_before_and_after_a_fixture_lock() {
        static FIXTURE: FixtureLock = FixtureLock::new();
        let outer = OuterLock::new();
        let held = outer.lock().unwrap();
        let fixtures = (FIXTURE.lock(), crate::newgrf_spritegroup::temp_store_lock());
        drop(held);
        drop(fixtures);
        drop(outer.lock().unwrap());
    }

    #[test]
    #[should_panic(expected = "lock order: take GLOBAL_LOCK before the fixture locks")]
    fn the_outer_lock_under_a_fixture_lock_fails_at_once() {
        let _fixture = crate::newgrf_spritegroup::temp_store_lock();
        let _outer = crate::town::tests::GLOBAL_LOCK.lock();
    }

    #[test]
    fn scoped_tls_restores_on_normal_drop_and_unwind() {
        thread_local! {
            static VALUE: Cell<u32> = const { Cell::new(7) };
        }
        let guard = ScopedTls::set(&VALUE, 42);
        assert_eq!(VALUE.get(), 42);
        drop(guard);
        assert_eq!(VALUE.get(), 7);
        let unwind = std::panic::catch_unwind(|| {
            let _guard = ScopedTls::set(&VALUE, 99);
            assert_eq!(VALUE.get(), 99);
            panic!("intentional unwind");
        });
        assert!(unwind.is_err());
        assert_eq!(VALUE.get(), 7);
    }

    #[test]
    fn fake_command_costs_tracks_amounts_errors_and_lifetimes() {
        let a = FakeCost::new();
        let b = FakeCost::new();
        a.cost()
            .expense_money(ExpensesType::EXPENSES_CONSTRUCTION, 150);
        a.cost().add_cost(25);
        assert!(a.cost().succeeded());
        assert_eq!(a.cost().get_cost(), 175);
        assert_eq!(a.state().expense, ExpensesType::EXPENSES_CONSTRUCTION);

        b.cost().set(50);
        a.cost().add_cost_from(b.cost());
        assert_eq!(a.cost().get_cost(), 225);

        b.cost()
            .error_extra(StringID::from_base(11), StringID::from_base(22));
        assert!(b.cost().failed());
        assert_eq!(b.cost().get_error_message(), StringID::from_base(11));
        assert_eq!(b.state().extra_error, StringID::from_base(22));

        // Adding a failing cost propagates the first error while keeping cost and expense.
        a.cost().add_cost_from(b.cost());
        assert_eq!(a.cost().get_error_message(), StringID::from_base(11));
        b.cost().make_error(StringID::from_base(33));
        a.cost().add_cost_from(b.cost());
        assert_eq!(a.cost().get_error_message(), StringID::from_base(11));

        // Parameter, owner, encoded message, move, construct/destroy, and zero callbacks.
        (FAKE_COMMAND_COSTS.error_param)(b.as_ptr(), 44, 999);
        (FAKE_COMMAND_COSTS.error_owner)(b.as_ptr(), Owner::from_base(3));
        (FAKE_COMMAND_COSTS.encode_owned_by)(
            b.as_ptr(),
            Owner::from_base(4),
            TileIndex::from_base(9),
        );
        (FAKE_COMMAND_COSTS.set_encoded_message)(b.as_ptr(), ByteSpan::of(b"msg"));
        a.cost().take(b.cost());
        assert_eq!(a.state().error_param, Some(999));
        assert_eq!(a.state().error_owner, Some(Owner::from_base(4)));
        assert_eq!(a.state().error_tile, Some(TileIndex::from_base(9)));
        assert_eq!(a.state().encoded_message_len, Some(3));
        assert_eq!(
            (FAKE_COMMAND_COSTS.expense)(a.as_ptr()),
            ExpensesType::INVALID_EXPENSES
        );

        a.cost().zero();
        assert!(a.cost().succeeded());
        assert_eq!(a.cost().get_error_message(), StringID::INVALID_STRING_ID);

        let raw = super::fake_construct(std::ptr::null_mut());
        (FAKE_COMMAND_COSTS.amount)(raw, 10);
        assert_eq!((FAKE_COMMAND_COSTS.money)(raw), 10);
        super::fake_destroy(raw);
    }

    #[test]
    fn common_test_table_stubs_return_expected_defaults() {
        noop0();
        noop1(1_u8);
        noop2(1_u8, 2_u8);
        noop3(1_u8, 2_u8, 3_u8);
        assert!(!const_false0());
        assert!(!const_false1(0_u32));
        assert!(const_true0());
        assert!(const_true1(0_u32));
        assert_eq!(const_default0::<u32>(), 0);
        assert_eq!(const_default1::<u8, u64>(1), 0);
    }

    fn fixture_tile_kind(tile: TileIndex) -> crate::tile_type::TileType {
        let shared = crate::services::Services {
            map: crate::map_func::fixture::statics(),
            ..crate::test_tables::SHARED
        };
        crate::map_func::World::new(&shared).kind(tile)
    }

    #[test]
    fn test_map_exposes_extended_fields_and_restores_prior_fixture_on_drop() {
        let tile = TileIndex::from_base(0);
        let mut outer = crate::map_func::fixture::TestMap::new(1, 1);
        outer.set_tile_type(tile, crate::tile_type::TileType::MP_WATER);
        outer.set_m8(tile, 0x1234);
        assert_eq!(
            outer.with_world(|w| w.kind(tile)),
            crate::tile_type::TileType::MP_WATER
        );
        let mut inner = crate::map_func::fixture::TestMap::new(1, 1);
        inner.set_tile_type(tile, crate::tile_type::TileType::MP_ROAD);
        // `outer.with_world` stays bound to `outer`'s storage even while `inner` is installed,
        // whereas the thread-local fixture switches to `inner`.
        outer.with_world(|outer_world| {
            assert_eq!(outer_world.kind(tile), crate::tile_type::TileType::MP_WATER);
            assert_eq!(
                inner.with_world(|w| w.kind(tile)),
                crate::tile_type::TileType::MP_ROAD
            );
            assert_eq!(fixture_tile_kind(tile), crate::tile_type::TileType::MP_ROAD);
            drop(inner);
            // `outer_world` remains valid across `drop(inner)`, and the thread-local fixture
            // restores `outer`.
            assert_eq!(outer_world.kind(tile), crate::tile_type::TileType::MP_WATER);
            assert_eq!(outer_world.types.m8(tile), Some(0x1234));
            assert_eq!(
                fixture_tile_kind(tile),
                crate::tile_type::TileType::MP_WATER
            );
        });
    }

    #[test]
    fn test_map_out_of_order_drop_keeps_inner_and_restores_surviving_fixture() {
        let tile = TileIndex::from_base(0);
        let mut root = crate::map_func::fixture::TestMap::new(1, 1);
        root.set_tile_type(tile, crate::tile_type::TileType::MP_WATER);
        let mut outer = crate::map_func::fixture::TestMap::new(1, 1);
        outer.set_tile_type(tile, crate::tile_type::TileType::MP_TREES);
        let mut inner = crate::map_func::fixture::TestMap::new(1, 1);
        inner.set_tile_type(tile, crate::tile_type::TileType::MP_ROAD);
        // Dropping `outer` while `inner` is still live leaves `inner` installed and unlinks
        // `outer` so dropping `inner` restores `root` rather than dangling pointers.
        drop(outer);
        assert_eq!(fixture_tile_kind(tile), crate::tile_type::TileType::MP_ROAD);
        assert_eq!(
            inner.with_world(|w| w.kind(tile)),
            crate::tile_type::TileType::MP_ROAD
        );
        drop(inner);
        assert_eq!(
            fixture_tile_kind(tile),
            crate::tile_type::TileType::MP_WATER
        );
        assert_eq!(
            root.with_world(|w| w.kind(tile)),
            crate::tile_type::TileType::MP_WATER
        );
    }

    #[test]
    fn test_map_copied_services_and_dimensions_stay_valid_after_drop() {
        let tile = TileIndex::from_base(0);
        let prior = crate::map_func::fixture::TestMap::new(1, 1);
        let mut captured_shared = crate::test_tables::SHARED;
        let mut map = crate::map_func::fixture::TestMap::new(2, 3).with_shared(|s| {
            captured_shared = *s;
        });
        map.set_tile_type(tile, crate::tile_type::TileType::MP_WATER);
        let shared_copy = *map.shared();
        let retained_world = crate::map_func::World::new(&shared_copy);
        let dims = map.with_world(|w| {
            assert_eq!(w.size_y(), 8);
            w.dimensions
        });
        drop(map);
        // A `World` captured before drop keeps reading valid process-lifetime tile slices,
        // copied `Services` stay bound to thread-lifetime `fixture::statics()` (restored to
        // `prior`), and `_DEBUG` `TileAdd` reads `dims.log_y` from static storage.
        assert_eq!(
            retained_world.kind(tile),
            crate::tile_type::TileType::MP_WATER
        );
        assert_eq!(captured_shared.map().log_x, 1);
        assert_eq!(shared_copy.map().log_x, 1);
        assert_eq!(dims.log_x, 2);
        assert_eq!(
            crate::map_func::with_native_debug(true, || {
                dims.tile_add_xy(TileIndex::from_base(1), 1, 2)
            }),
            TileIndex::from_base(10)
        );
        assert_eq!(
            crate::map_func::World::new(&shared_copy).kind(tile),
            crate::tile_type::TileType::MP_CLEAR
        );
        drop(prior);
    }

    #[test]
    fn leak_returns_static_reference() {
        let value: &'static String = super::leak(String::from("fixture"));
        assert_eq!(value.as_str(), "fixture");
    }

    #[test]
    fn fake_cost_distinguishes_zero_from_cmd_error() {
        let zero = FakeCost::new();
        zero.cost().zero();
        assert!(zero.cost().succeeded());
        assert!(zero.state().succeeded());
        assert_eq!(zero.state().error, StringID::INVALID_STRING_ID);

        let failed = FakeCost::new();
        (FAKE_COMMAND_COSTS.error)(failed.as_ptr(), StringID::INVALID_STRING_ID.base());
        assert!(failed.cost().failed());
        assert!(!failed.state().succeeded());
        assert_eq!(failed.state().error, StringID::INVALID_STRING_ID);

        let marked = FakeCost::new();
        marked
            .cost()
            .error_extra(StringID::from_base(11), StringID::from_base(22));
        assert_eq!(marked.state().extra_error, StringID::from_base(22));
        marked.cost().make_error(StringID::from_base(33));
        assert!(marked.cost().failed());
        assert!(!marked.state().succeeded());
        assert_eq!(marked.state().error, StringID::from_base(33));
        assert_eq!(marked.state().extra_error, StringID::INVALID_STRING_ID);
    }

    #[test]
    fn fake_add_matches_native_field_propagation() {
        // An initially unset destination expense stays unset even when incoming carries one.
        let unset_dst = FakeCost::new();
        let with_expense = FakeCost::new();
        with_expense
            .cost()
            .expense_money(ExpensesType::EXPENSES_CONSTRUCTION, 40);
        unset_dst.cost().add_cost_from(with_expense.cost());
        assert_eq!(unset_dst.state().cost, 40);
        assert_eq!(unset_dst.state().expense, ExpensesType::INVALID_EXPENSES);
        assert!(unset_dst.state().succeeded());

        // Adding a failing annotated cost adds money and transfers only failed, error, and moved
        // encoded_message_len — leaving expense, extra_error, error_owner, and error_tile in place.
        let dst = FakeCost::new();
        dst.cost()
            .expense_money(ExpensesType::EXPENSES_CONSTRUCTION, 150);

        let cmd_err = FakeCost::new();
        (FAKE_COMMAND_COSTS.error_extra)(
            cmd_err.as_ptr(),
            StringID::INVALID_STRING_ID.base(),
            StringID::from_base(55).base(),
        );
        (FAKE_COMMAND_COSTS.encode_owned_by)(
            cmd_err.as_ptr(),
            Owner::from_base(2),
            TileIndex::from_base(7),
        );
        (FAKE_COMMAND_COSTS.set_encoded_message)(cmd_err.as_ptr(), ByteSpan::of(b"owned"));
        cmd_err.cost().add_cost(25);

        dst.cost().add_cost_from(cmd_err.cost());
        let after_first = dst.state();
        assert_eq!(after_first.cost, 175);
        assert_eq!(after_first.expense, ExpensesType::EXPENSES_CONSTRUCTION);
        assert!(after_first.failed);
        assert!(!after_first.succeeded());
        assert_eq!(after_first.error, StringID::INVALID_STRING_ID);
        assert_eq!(after_first.extra_error, StringID::INVALID_STRING_ID);
        assert_eq!(after_first.error_owner, None);
        assert_eq!(after_first.error_tile, None);
        assert_eq!(after_first.encoded_message_len, Some(5));
        assert_eq!(cmd_err.state().encoded_message_len, None);
        assert_eq!(cmd_err.state().extra_error, StringID::from_base(55));
        assert_eq!(cmd_err.state().error_owner, Some(Owner::from_base(2)));

        // A second failing addition adds its amount but preserves the first failure and encoded
        // message without moving the second failure's encoded message.
        let second_err = FakeCost::new();
        second_err.cost().error(StringID::from_base(77));
        (FAKE_COMMAND_COSTS.set_encoded_message)(second_err.as_ptr(), ByteSpan::of(b"later"));
        second_err.cost().add_cost(50);
        dst.cost().add_cost_from(second_err.cost());
        let after_second = dst.state();
        assert_eq!(after_second.cost, 225);
        assert_eq!(after_second.expense, ExpensesType::EXPENSES_CONSTRUCTION);
        assert!(after_second.failed);
        assert_eq!(after_second.error, StringID::INVALID_STRING_ID);
        assert_eq!(after_second.encoded_message_len, Some(5));
        assert_eq!(second_err.state().encoded_message_len, Some(5));
    }
}

/// Companies for a test, in a `TestPool` at their IDs: each a default record (the original's
/// member initialisers) with its `index` and a distinct dangling shell handle, `index + 1`,
/// the handle `news_func::testing::company` names. Tables reach it through [`Self::slot`].
pub(crate) struct TestCompanies {
    pool: TestPool<
        crate::company_type::CompanyID,
        crate::company_base::Company,
        crate::company_type::OpenTTDCompany,
    >,
}

impl TestCompanies {
    /// An empty company pool, with the original's maximum.
    pub(crate) fn new() -> Self {
        Self {
            pool: TestPool::new(usize::from(crate::company_type::MAX_COMPANIES)),
        }
    }

    /// An empty company pool, with the original's maximum, that records the allocation
    /// credit as an asserting build does.
    pub(crate) fn with_assertions() -> Self {
        Self {
            pool: TestPool::with_assertions(usize::from(crate::company_type::MAX_COMPANIES), true),
        }
    }

    /// Add company `id`, its default record changed by `edit`; returns it.
    pub(crate) fn add(
        &mut self,
        id: crate::company_type::CompanyID,
        edit: impl FnOnce(&mut crate::company_base::Company),
    ) -> crate::company::CompanyRef {
        let shell = Self::shell(id);
        let record = Box::leak(Box::new(crate::company_base::Company {
            shell,
            index: id,
            ..Default::default()
        }));
        edit(record);
        let record: *mut crate::company_base::Company = record;
        self.pool.insert(usize::from(id.base()), shell, record);
        crate::company::CompanyRef(record)
    }

    /// Put company `c`, deleted earlier, back at its index.
    pub(crate) fn restore(&mut self, c: crate::company::CompanyRef) {
        let id = c.index();
        self.pool
            .insert(usize::from(id.base()), Self::shell(id), c.record());
    }

    /// The record at `id`, held or deleted.
    pub(crate) fn record(
        &self,
        id: crate::company_type::CompanyID,
    ) -> *mut crate::company_base::Company {
        self.pool.slot(usize::from(id.base())).record.cast()
    }

    /// Delete company `id` from the pool; its record stays readable.
    pub(crate) fn remove(&mut self, id: crate::company_type::CompanyID) {
        self.pool.remove(usize::from(id.base()));
    }

    /// The dangling shell handle of company `id`.
    pub(crate) fn shell(
        id: crate::company_type::CompanyID,
    ) -> *mut crate::company_type::OpenTTDCompany {
        std::ptr::without_provenance_mut(usize::from(id.base()) + 1)
    }

    /// The pool's descriptor slot, as a table's `pool` member holds it.
    pub(crate) fn slot(&self) -> *const *const crate::pool::PoolDescriptor {
        self.pool.descriptor_slot()
    }

    /// The pool's mutable descriptor, for a test of the allocation credit.
    pub(crate) fn descriptor(&self) -> *mut crate::pool::PoolDescriptor {
        self.pool.descriptor_mut()
    }

    /// `base` with its `pool` reaching these companies, leaked as the tables are.
    pub(crate) fn identity(
        &self,
        base: &crate::company_identity::Services,
    ) -> &'static crate::company_identity::Services {
        leak(crate::company_identity::Services {
            pool: self.slot(),
            ..*base
        })
    }

    /// Keep the companies for the rest of the test, as the tables that reach them are kept.
    pub(crate) fn leak(self) -> &'static mut Self {
        Box::leak(Box::new(self))
    }
}

/// Stations and waypoints for a test, in a `TestPool` at their IDs: each a leaked default record
/// (the original's member initialisers) with its `index` and a distinct dangling shell handle,
/// `index + 1`. Tables reach the pool through [`Self::slot`].
pub(crate) struct TestStations {
    pool: TestPool<
        crate::station_type::StationID,
        crate::base_station_base::BaseStation,
        crate::station_type::BaseStationShell,
    >,
}

impl TestStations {
    /// An empty station pool, with the original's maximum.
    pub(crate) fn new() -> Self {
        Self {
            pool: TestPool::new(usize::from(crate::station_type::StationID::End.base())),
        }
    }

    /// Add station `id`, its default record changed by `edit`; returns it.
    pub(crate) fn add(
        &mut self,
        id: crate::station_type::StationID,
        edit: impl FnOnce(*mut crate::base_station_base::BaseStation),
    ) -> *mut crate::base_station_base::BaseStation {
        let index = usize::from(id.base());
        let shell = std::ptr::without_provenance_mut(index + 1);
        let record = Box::into_raw(Box::new(crate::base_station_base::BaseStation::fixture(
            shell, id,
        )));
        edit(record);
        self.pool.insert(index, shell, record);
        record
    }

    /// The pool's descriptor slot, as a table's `station_pool` holds it.
    pub(crate) fn slot(&self) -> *const *const crate::pool::PoolDescriptor {
        self.pool.descriptor_slot()
    }

    /// [`Self::one`] with a sign at `xy`, owned by `owner`, and a rating of 200 for cargo 0.
    pub(crate) fn rated(
        id: crate::station_type::StationID,
        xy: TileIndex,
        owner: Owner,
    ) -> (
        *const *const crate::pool::PoolDescriptor,
        *mut crate::base_station_base::BaseStation,
    ) {
        Self::one(id, |st| {
            crate::base_station_base::set_xy(st, xy);
            crate::base_station_base::set_owner(st, owner);
            crate::station_service::fixture::rate(st, 200);
        })
    }

    /// The descriptor slot of a leaked pool holding station `id` alone, and its record.
    pub(crate) fn one(
        id: crate::station_type::StationID,
        edit: impl FnOnce(*mut crate::base_station_base::BaseStation),
    ) -> (
        *const *const crate::pool::PoolDescriptor,
        *mut crate::base_station_base::BaseStation,
    ) {
        let stations = Box::leak(Box::new(Self::new()));
        let record = stations.add(id, edit);
        (stations.slot(), record)
    }
}

/// Engines for a test, in a `TestPool` at their IDs, each with a distinct dangling shell
/// handle. Tables reach the pool through [`Self::slot`].
pub(crate) struct TestEngines {
    pool: TestPool<
        crate::engine_type::EngineID,
        crate::engine::Lifecycle,
        crate::engine_type::NativeEngine,
    >,
}

impl TestEngines {
    /// An empty engine pool, with the original's maximum.
    pub(crate) fn new() -> Self {
        Self {
            pool: TestPool::new(usize::from(crate::engine_type::EngineID::End.base())),
        }
    }

    /// Add `record` as engine `id`, leaked; returns it.
    pub(crate) fn add(
        &mut self,
        id: crate::engine_type::EngineID,
        mut record: crate::engine::Lifecycle,
    ) -> crate::vehicle::EngineRef {
        record.index = id;
        let record = Box::into_raw(Box::new(record));
        self.put(id, record);
        crate::vehicle::EngineRef::of(record)
    }

    /// Place the test's own `record`, whose `index` the test sets, at `id`.
    pub(crate) fn put(
        &mut self,
        id: crate::engine_type::EngineID,
        record: *mut crate::engine::Lifecycle,
    ) {
        let index = usize::from(id.base());
        self.pool
            .insert(index, std::ptr::without_provenance_mut(index + 1), record);
    }

    /// The pool's descriptor slot, as a table's pool member holds it.
    pub(crate) fn slot(&self) -> *const *const crate::pool::PoolDescriptor {
        self.pool.descriptor_slot()
    }

    /// Remove every engine; their records stay readable.
    pub(crate) fn clear(&mut self) {
        self.pool.clear();
    }

    /// The descriptor slot of a leaked pool holding the test's own `record` alone, at `id`.
    pub(crate) fn one(
        id: crate::engine_type::EngineID,
        record: *mut crate::engine::Lifecycle,
    ) -> *const *const crate::pool::PoolDescriptor {
        let engines = Box::leak(Box::new(Self::new()));
        engines.put(id, record);
        engines.slot()
    }
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The identity table [`company_identity`] returns on this thread.
    static IDENTITY: Cell<*const crate::company_identity::Services> = const { Cell::new(std::ptr::null()) };
}

/// A shared table's `company_identity`: the table [`install_company_identity`] set on this
/// thread.
pub(crate) extern "C" fn company_identity() -> *const crate::company_identity::Services {
    IDENTITY.get()
}

/// Make [`company_identity`] return `identity` on this thread until the guard drops.
pub(crate) fn install_company_identity(
    identity: &'static crate::company_identity::Services,
) -> ScopedTls<*const crate::company_identity::Services> {
    ScopedTls::set(&IDENTITY, identity)
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The identity table of this thread's empty company pool.
    static NO_COMPANIES: &'static crate::company_identity::Services =
        TestCompanies::new().leak().identity(&crate::test_tables::COMPANY_IDENTITY);
}

/// A shared table's `company_identity` for a test without companies: an empty pool.
pub(crate) extern "C" fn no_companies() -> *const crate::company_identity::Services {
    NO_COMPANIES.with(|identity| *identity)
}

/// A table's `pool` over an empty company pool, for a test without companies.
pub(crate) fn no_company_pool() -> *const *const crate::pool::PoolDescriptor {
    NO_COMPANIES.with(|identity| identity.pool)
}

/// Make [`company_identity`] return `identity` on this thread for the rest of the test.
pub(crate) fn set_company_identity(identity: &'static crate::company_identity::Services) {
    IDENTITY.set(identity);
}

/// Companies `ids` with the original's member initialisers, reached through
/// [`company_identity`] on this thread for the rest of the test.
pub(crate) fn valid_companies(ids: &[u8]) -> &'static mut TestCompanies {
    let companies = TestCompanies::new().leak();
    for &id in ids {
        companies.add(crate::company_type::CompanyID::from_base(id), |_| {});
    }
    set_company_identity(companies.identity(&crate::test_tables::COMPANY_IDENTITY));
    companies
}

/// The classification masks that name `ROADTYPE_ROAD` the only road and `ROADTYPE_TRAM` the
/// only tram, until this drops. The masks are process-wide: the caller holds
/// `town::tests::GLOBAL_LOCK` for as long.
pub(crate) struct RoadTypeMasks(crate::road_type::RoadTypes, crate::road_type::RoadTypes);
impl RoadTypeMasks {
    pub(crate) fn install() -> Self {
        use crate::road_type::{RoadType, RoadTypes};
        use crate::type_registry::{exchange_roadtypes_road, exchange_roadtypes_tram};
        Self(
            exchange_roadtypes_road(RoadTypes::from_element(RoadType::ROADTYPE_ROAD)),
            exchange_roadtypes_tram(RoadTypes::from_element(RoadType::ROADTYPE_TRAM)),
        )
    }
}
impl Drop for RoadTypeMasks {
    fn drop(&mut self) {
        crate::type_registry::exchange_roadtypes_road(self.0);
        crate::type_registry::exchange_roadtypes_tram(self.1);
    }
}
