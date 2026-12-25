/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Store, rollback and array-ownership policy of the persistent arrays (#736 W), and the
//! temporary registers' key wrap.
//!
//! Expectations are read from `PersistentStorageArray::StoreValue`, `ClearChanges`,
//! `BasePersistentStorageArray::SwitchMode` and `TemporaryStorageArray` of the pinned
//! original.
use self::fixture::TestStorages;
use super::*;

/// The discard messages `SwitchMode` wrote since the last call.
fn discarded() -> Vec<String> {
    crate::debug::tests::take()
        .into_iter()
        .map(|(category, level, message)| {
            assert_eq!((category.as_str(), level), ("desync", 2));
            String::from_utf8(message).unwrap()
        })
        .collect()
}
fn message(storage: PersistentStorageRef) -> String {
    format!(
        "warning: discarding persistent storage changes: Feature {}, GrfID {:08X}, Tile {}",
        storage.feature().to_underlying(),
        storage.grfid().swap_bytes(),
        storage.tile().base()
    )
}

/// `PersistentStorageArray<int32_t, 256>` across the six mode switches: changes outside the game
/// loop and command scope, and inside test mode, are backed up once, registered once and rolled
/// back at the next switch, which writes one `Debug(desync, 2)` line for each changed storage in
/// its address order; changes inside the game loop or a command stay. A save-time `ClearChanges`
/// rolls back but leaves the storage registered. A failed `SwitchMode` precondition is asserted
/// through the native policy and the switch goes on.
#[test]
fn store_rollback_and_ownership_policy() {
    crate::services_assert::isolate_test!(isolate_test_record);
    discarded();
    let storages = TestStorages::new();
    let mut both = [
        storages.add(0x1234_5678, GrfSpecFeature::GSF_INDUSTRIES, 7),
        storages.add(0, GrfSpecFeature::GSF_INVALID, u32::MAX),
    ];
    both.sort_by_key(|storage| storage.as_ptr());
    let [first, second] = both;
    let (store, get) = (
        |pos, value| first.store_value(pos, value),
        |pos| first.get_value(pos),
    );
    switch_mode(PersistentStorageMode::PSM_LEAVE_GAMELOOP, true);
    assert_eq!(discarded(), [] as [String; 0]);

    // Outside the game loop: temporary. Out-of-range and unchanged values store nothing.
    store(256, 99);
    store(0, 0);
    switch_mode(PersistentStorageMode::PSM_LEAVE_GAMELOOP, true);
    assert_eq!(discarded(), [] as [String; 0]);
    store(15, -8);
    store(15, -9);
    second.store_value(15, 4);
    assert_eq!(
        (get(15), get(256), get(u32::MAX), second.get_value(15)),
        (-9, 0, 0, 4)
    );
    switch_mode(PersistentStorageMode::PSM_ENTER_GAMELOOP, false);
    assert_eq!(discarded(), [message(first), message(second)]);
    assert_eq!((get(15), second.get_value(15)), (0, 0));

    // Inside the game loop and a command: persistent, with nothing registered.
    store(255, i32::MIN);
    switch_mode(PersistentStorageMode::PSM_ENTER_COMMAND, false);
    store(1, i32::MAX);
    switch_mode(PersistentStorageMode::PSM_LEAVE_COMMAND, false);
    assert_eq!(discarded(), [] as [String; 0]);
    // Test mode: temporary again, and rolled back on leaving it.
    switch_mode(PersistentStorageMode::PSM_ENTER_TESTMODE, false);
    store(255, 7);
    store(255, 8);
    assert_eq!(get(255), 8);
    switch_mode(PersistentStorageMode::PSM_LEAVE_TESTMODE, false);
    assert_eq!(discarded(), [message(first)]);
    assert_eq!((get(255), get(1)), (i32::MIN, i32::MAX));
    switch_mode(PersistentStorageMode::PSM_LEAVE_GAMELOOP, false);

    // The saver's `ClearChanges` rolls back and keeps the array in the set.
    store(1, -3);
    first.clear_changes();
    assert_eq!(get(1), i32::MAX);
    switch_mode(PersistentStorageMode::PSM_LEAVE_GAMELOOP, true);
    assert_eq!(discarded(), [message(first)]);
    assert_eq!(get(1), i32::MAX);

    // A loader's direct write is not registered, and a later store rolls back to it.
    first.set_first_values([-7]);
    switch_mode(PersistentStorageMode::PSM_LEAVE_GAMELOOP, true);
    assert_eq!((get(0), discarded()), (-7, vec![]));
    store(0, 4);
    assert_eq!(get(0), 4);
    switch_mode(PersistentStorageMode::PSM_LEAVE_GAMELOOP, true);
    assert_eq!((get(0), discarded()), (-7, vec![message(first)]));

    assert_eq!(crate::services_assert::failure_count(), 0);

    // `assert(ignore_prev_mode || command)` fails outside a command; the flag is still written.
    switch_mode(PersistentStorageMode::PSM_LEAVE_COMMAND, false);
    assert_eq!(crate::services_assert::failure_count(), 1);
    switch_mode(PersistentStorageMode::PSM_ENTER_COMMAND, false);
    store(2, 3);
    switch_mode(PersistentStorageMode::PSM_LEAVE_COMMAND, false);
    assert_eq!(discarded(), [] as [String; 0]);
    assert_eq!((get(2), crate::services_assert::failure_count()), (3, 1));
}

/// `~BasePersistentStorageArray` takes a changed storage out of the set, where it is deleted and
/// where the pool is cleaned: the next switch writes no line and visits none. The next storage
/// takes the freed slot, and deleting null does nothing.
#[test]
fn a_destroyed_storage_leaves_the_set_of_changed_ones() {
    let storages = TestStorages::new();
    switch_mode(PersistentStorageMode::PSM_LEAVE_GAMELOOP, true);
    discarded();
    let add = |grfid| storages.add(grfid, GrfSpecFeature::GSF_AIRPORTS, 1);
    let (deleted, kept) = (add(1), add(2));
    deleted.store_value(0, 1);
    kept.store_value(0, 1);
    delete_storage(deleted.as_ptr());
    delete_storage(std::ptr::null_mut());
    let expected = message(kept);
    switch_mode(PersistentStorageMode::PSM_LEAVE_GAMELOOP, true);
    assert_eq!(discarded(), [expected]);

    add(3).store_value(0, 1);
    let members = [
        (3, GrfSpecFeature::GSF_AIRPORTS, 1),
        (2, GrfSpecFeature::GSF_AIRPORTS, 1),
    ];
    assert_eq!(storages.members(), members);
    kept.store_value(0, 1);
    STORAGE_POOL.clean();
    switch_mode(PersistentStorageMode::PSM_LEAVE_GAMELOOP, true);
    assert_eq!(discarded(), [] as [String; 0]);
}

/// `TemporaryStorageArray`: a value reads back until the next `ClearChanges`, and after
/// 65,535 of them, when the key wraps to zero and every slot is reset, a value stored
/// before reads zero; one stored after reads back. A position past the array reads zero.
#[test]
fn temporary_storage_key_wraps() {
    let mut temporary = TemporaryStorageArray::<0x110>::new();
    temporary.store_value(0x10F, -123);
    assert_eq!(temporary.get_value(0x10F), -123);
    for _ in 0..65535 {
        temporary.clear_changes();
    }
    assert_eq!(temporary.get_value(0x10F), 0);
    temporary.store_value(0x10F, 456);
    assert_eq!(temporary.get_value(0x10F), 456);
    // The slot's old key is 1, which the key reaches again after the wrap: a stale
    // slot that the wrap did not reset would read back here.
    temporary.store_value(3, 9);
    for _ in 0..65535 {
        temporary.clear_changes();
    }
    temporary.store_value(0x110, 1);
    assert_eq!((temporary.get_value(3), temporary.get_value(0x110)), (0, 0));
    temporary.clear_changes();
    assert_eq!(temporary.get_value(0x10F), 0);
}

/// The production pool in a test.
pub(crate) mod fixture {
    use super::{PersistentStorage, PersistentStorageRef, STORAGE_POOL};
    use crate::newgrf::GrfSpecFeature;
    use crate::pool::RecordPool;
    use crate::tile_type::TileIndex;

    /// The production pool's storages, which are deleted when this is dropped.
    pub(crate) struct TestStorages(&'static RecordPool<PersistentStorage>);

    impl TestStorages {
        /// The production pool, which holds no storage.
        pub(crate) fn new() -> Self {
            assert_eq!(STORAGE_POOL.num_items(), 0);
            Self(&STORAGE_POOL)
        }

        /// A new storage in the lowest free slot.
        #[expect(unsafe_code, reason = "the new storage")]
        pub(crate) fn add(
            &self,
            grfid: u32,
            feature: GrfSpecFeature,
            tile: u32,
        ) -> PersistentStorageRef {
            assert!(self.0.can_allocate(1));
            let storage = self.0.allocate(&crate::test_tables::SHARED, |index| {
                PersistentStorage::new(index, grfid, feature, TileIndex::from_base(tile))
            });
            // SAFETY: The allocation's live item.
            unsafe { PersistentStorageRef::of_live(storage) }
        }

        /// The `grfid`, `feature` and `tile` of each storage, in slot order.
        #[expect(unsafe_code, reason = "reads the pool's live storages")]
        pub(crate) fn members(&self) -> Vec<(u32, GrfSpecFeature, u32)> {
            self.0
                .iter()
                .map(|storage| {
                    // SAFETY: A live item, which nothing changes for the reads.
                    let storage = unsafe { PersistentStorageRef::of_live(storage) };
                    (storage.grfid(), storage.feature(), storage.tile().base())
                })
                .collect()
        }
    }

    impl Drop for TestStorages {
        fn drop(&mut self) {
            self.0.clean();
        }
    }
}
