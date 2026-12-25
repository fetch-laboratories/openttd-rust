/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Functionality related to the temporary and persistent storage arrays for `NewGRFs`
//! (`newgrf_storage.h`, `newgrf_storage.cpp`).
//!
//! The persistent storage pool's items are the [`PersistentStorage`] records themselves; no C++
//! shell exists, and the generated declaration is C++'s `PersistentStorage`, whose members the
//! `NewGRF` debug window reads in place. A storage lives from its allocation to its deletion or
//! the pool's cleaning, and Rust reaches it only through a raw pointer, with field-sized loads
//! and stores. The mode flags and the set of changed storages are game state, touched only under
//! the game-state mutex. These statics have no destructor.

use crate::debug::debug;
use crate::game_state::GameState;
use crate::newgrf::GrfSpecFeature;
use crate::pool::{PoolCore, RecordPool, pool_record};
use crate::raw_field::record_accessors;
use crate::services::Services;
use crate::services_assert;
use crate::services_assert::native_assert;
use crate::tile_type::TileIndex;
use std::collections::BTreeSet;
use std::ptr::NonNull;

/// Mode switches to the behaviour of persistent storage array.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PersistentStorageMode(u8);
impl PersistentStorageMode {
    /// Enter the gameloop, changes will be permanent.
    pub const PSM_ENTER_GAMELOOP: Self = Self(0);
    /// Leave the gameloop, changes will be temporary.
    pub const PSM_LEAVE_GAMELOOP: Self = Self(1);
    /// Enter command scope, changes will be permanent.
    pub const PSM_ENTER_COMMAND: Self = Self(2);
    /// Leave command scope, revert to previous mode.
    pub const PSM_LEAVE_COMMAND: Self = Self(3);
    /// Enter command test mode, changes will be temporary.
    pub const PSM_ENTER_TESTMODE: Self = Self(4);
    /// Leave command test mode, revert to previous mode.
    pub const PSM_LEAVE_TESTMODE: Self = Self(5);
}

crate::abi::shared_records! {
    fn abi_record;
    /// Class for pooled persistent storage of data, with the members of its bases
    /// `PersistentStorageArray<int32_t, 256>` and `BasePersistentStorageArray`.
    /// On `ClearChanges` that data is either reverted or saved.
    "PersistentStorage" ["newgrf_storage"] => pub struct PersistentStorage {
        /// `PoolItem::index`: the storage's slot.
        pub index: PersistentStorageID => "PersistentStorageID",
        /// GRFID associated to this persistent storage. A value of zero means "default".
        pub grfid: u32,
        /// NOSAVE: Used to identify in the owner of the array in debug output.
        pub feature: GrfSpecFeature => "GrfSpecFeature",
        /// NOSAVE: Used to identify in the owner of the array in debug output.
        pub tile: TileIndex => "TileIndex",
        /// Memory for the storage array
        pub storage: [i32; 256] => "std::array<int32_t, 256>",
        /// Temporary memory to store previous state so it can be reverted, e.g. for command tests.
        pub prev_storage: Option<Box<[i32; 256]>> => "void *",
    }
}

pool_record!(
    PersistentStorage,
    PersistentStorageID(u32),
    "PersistentStorage",
    1
);

/// `_persistent_storage_pool`.
pub(crate) static STORAGE_POOL: RecordPool<PersistentStorage> = RecordPool::new();

/// `_persistent_storage_pool`, for its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_persistent_storage_pool() -> *mut PoolCore {
    STORAGE_POOL.core()
}

/// `BasePersistentStorageArray::gameloop`.
static GAMELOOP: GameState<bool> = GameState::new(false);
/// `BasePersistentStorageArray::command`.
static COMMAND: GameState<bool> = GameState::new(false);
/// `BasePersistentStorageArray::testmode`.
static TESTMODE: GameState<bool> = GameState::new(false);
/// `_changed_storage_arrays`: the changed storage arrays, ordered by address as the original's
/// set of pointers is.
static CHANGED_STORAGE_ARRAYS: GameState<BTreeSet<*mut PersistentStorage>> =
    GameState::new(BTreeSet::new());

/// Check whether currently changes to the storage shall be persistent or
/// temporary till the next call to `ClearChanges()`.
#[allow(
    unsafe_code,
    reason = "loads of the mode flags under the game-state mutex"
)]
fn are_changes_persistent() -> bool {
    // SAFETY: game state, under the mutex; no borrow is kept.
    unsafe { (*GAMELOOP.get() || *COMMAND.get()) && !*TESTMODE.get() }
}

/// Add the changed storage array to the list of changed arrays.
/// This is done so we only have to revert/save the changed
/// arrays, which saves quite a few clears, etc. after callbacks.
#[expect(
    unsafe_code,
    reason = "an insert into the changed set under the game-state mutex"
)]
fn add_changed_persistent_storage(storage: *mut PersistentStorage) {
    // SAFETY: game state, under the mutex; the borrow ends with the insert.
    unsafe { (*CHANGED_STORAGE_ARRAYS.get()).insert(storage) };
}

impl PersistentStorage {
    /// `PersistentStorage(new_grfid, feature, tile)`, in slot `index`.
    pub(crate) const fn new(
        index: PersistentStorageID,
        grfid: u32,
        feature: GrfSpecFeature,
        tile: TileIndex,
    ) -> Self {
        Self {
            index,
            grfid,
            feature,
            tile,
            storage: [0; 256],
            prev_storage: None,
        }
    }
}

/// `~BasePersistentStorageArray`: remove references to use. It runs where the pool is cleaned,
/// too.
impl Drop for PersistentStorage {
    #[expect(
        unsafe_code,
        reason = "a removal from the changed set under the game-state mutex"
    )]
    fn drop(&mut self) {
        // SAFETY: game state, under the mutex; the borrow ends with the removal.
        unsafe { (*CHANGED_STORAGE_ARRAYS.get()).remove(&std::ptr::from_mut(self)) };
    }
}

/// `delete storage`, a live item of the pool, or null, which deletes nothing.
#[expect(unsafe_code, reason = "destroys a pool item")]
pub(crate) fn delete_storage(storage: *mut PersistentStorage) {
    if !storage.is_null() {
        // SAFETY: A live item of the pool, which its owner drops with this call.
        unsafe { STORAGE_POOL.delete(storage) };
    }
}

/// `BasePersistentStorageArray::SwitchMode`: clear temporary changes made since the
/// last call to `SwitchMode`, and set whether subsequent changes shall be persistent or
/// temporary.
///
/// `mode` is the mode switch affecting temporary/persistent changes, and
/// `ignore_prev_mode` disables some sanity checks for exceptional call circumstances.
#[allow(
    unsafe_code,
    reason = "loads and stores of the mode flags and the changed set"
)]
pub fn switch_mode(mode: PersistentStorageMode, ignore_prev_mode: bool) {
    // SAFETY (each block): game state, under the mutex; each load or store ends at once.
    let gameloop = || unsafe { *GAMELOOP.get() };
    let command = || unsafe { *COMMAND.get() };
    let testmode = || unsafe { *TESTMODE.get() };
    match mode {
        PersistentStorageMode::PSM_ENTER_GAMELOOP => {
            native_assert!(ignore_prev_mode || !gameloop());
            native_assert!(!command() && !testmode());
            unsafe { *GAMELOOP.get() = true };
        }

        PersistentStorageMode::PSM_LEAVE_GAMELOOP => {
            native_assert!(ignore_prev_mode || gameloop());
            native_assert!(!command() && !testmode());
            unsafe { *GAMELOOP.get() = false };
        }

        PersistentStorageMode::PSM_ENTER_COMMAND => {
            native_assert!((ignore_prev_mode || !command()) && !testmode());
            unsafe { *COMMAND.get() = true };
        }

        PersistentStorageMode::PSM_LEAVE_COMMAND => {
            native_assert!(ignore_prev_mode || command());
            unsafe { *COMMAND.get() = false };
        }

        PersistentStorageMode::PSM_ENTER_TESTMODE => {
            native_assert!(!command() && (ignore_prev_mode || !testmode()));
            unsafe { *TESTMODE.get() = true };
        }

        PersistentStorageMode::PSM_LEAVE_TESTMODE => {
            native_assert!(ignore_prev_mode || testmode());
            unsafe { *TESTMODE.get() = false };
        }

        _ => services_assert::not_reached(),
    }

    /* Discard all temporary changes */
    // Each entry leaves the set as it is visited, in the set's order, which leaves the
    // set empty as the original's `clear()` after the loop does: neither `ClearChanges`
    // nor `Debug` touches the set.
    // SAFETY: game state, under the mutex; each borrow ends with its removal.
    while let Some(it) = unsafe { (*CHANGED_STORAGE_ARRAYS.get()).pop_first() } {
        // SAFETY: each entry names a live storage, which its destructor erases.
        let it = unsafe { PersistentStorageRef::of_live(it) };
        debug!(
            desync,
            2,
            "warning: discarding persistent storage changes: Feature {}, GrfID {:08X}, Tile {}",
            it.feature().to_underlying(),
            it.grfid().swap_bytes(),
            it.tile().base()
        );
        it.clear_changes();
    }
}

/// A live [`PersistentStorage`], read and written in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PersistentStorageRef(NonNull<PersistentStorage>);

impl PersistentStorageRef {
    record_accessors! {
        self => self.0.as_ptr();
        both feature, set_feature: GrfSpecFeature;
        both grfid, set_grfid: u32;
        both tile, set_tile: TileIndex;
    }
}

impl PersistentStorageRef {
    /// The number of values. `SLV_161`'s loops run to `sizeof(storage)`, its size in bytes, and
    /// `GetValue` returns 0 for every position from this one on.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the length of `PersistentStorageArray<int32_t, 256>`"
    )]
    pub(crate) const SIZE: u32 =
        (std::mem::size_of::<[i32; 256]>() / std::mem::size_of::<i32>()) as u32;

    /// The storage a `PersistentStorage *` member names, or `None` for a null member.
    ///
    /// # Safety
    /// A non-null `storage` is live while the handle is used.
    #[expect(unsafe_code, reason = "the caller's live storage")]
    pub(crate) unsafe fn of(storage: *mut PersistentStorage) -> Option<Self> {
        NonNull::new(storage).map(Self)
    }

    /// The storage the original dereferences without a test, such as an element of a town's
    /// `psa_list`.
    ///
    /// # Safety
    /// `storage` is live while the handle is used.
    #[expect(unsafe_code, reason = "the caller's live storage")]
    pub(crate) unsafe fn of_live(storage: *mut PersistentStorage) -> Self {
        // SAFETY: the caller's contract: a live storage is not null.
        Self(unsafe { NonNull::new_unchecked(storage) })
    }

    /// `new PersistentStorage(grfid, feature, tile)`, after the
    /// `assert(PersistentStorage::CanAllocateItem())` that precedes each one.
    #[expect(unsafe_code, reason = "the new storage")]
    pub(crate) fn new(
        shared: &Services,
        grfid: u32,
        feature: GrfSpecFeature,
        tile: TileIndex,
    ) -> Self {
        native_assert!(STORAGE_POOL.can_allocate(1));
        // SAFETY: The allocation returns its live item.
        unsafe {
            Self::of_live(STORAGE_POOL.allocate(shared, |index| {
                PersistentStorage::new(index, grfid, feature, tile)
            }))
        }
    }

    /// The storage's record, which its owner's member holds and the saver reads and writes in
    /// place.
    pub(crate) fn as_ptr(self) -> *mut PersistentStorage {
        self.0.as_ptr()
    }

    /// `StoreValue`: stores some value at a given position.
    /// If there is no backup of the data that backup is made and then
    /// we write the data.
    #[expect(
        unsafe_code,
        reason = "field-sized loads and stores of the live storage"
    )]
    pub(crate) fn store_value(self, pos: u32, value: i32) {
        /* Out of the scope of the array */
        if pos >= Self::SIZE {
            return;
        }

        /* The value hasn't changed, so we pretend nothing happened.
         * Saves a few cycles and such and it's pretty easy to check. */
        if self.get_value(pos) == value {
            return;
        }

        let this = self.0.as_ptr();
        // SAFETY: the handle's contract; the load ends here.
        let has_backup = || unsafe { (*this).prev_storage.is_some() };
        /* We do not have made a backup; lets do so */
        if are_changes_persistent() {
            native_assert!(!has_backup());
        } else if !has_backup() {
            // SAFETY: the handle's contract; the copy and the store end here.
            unsafe { (*this).prev_storage = Some(Box::new((*this).storage)) };

            /* We only need to register ourselves when we made the backup
             * as that is the only time something will have changed */
            add_changed_persistent_storage(this);
        }

        // SAFETY: the handle's contract; `pos` is in range.
        unsafe { (*this).storage[pos as usize] = value };
    }

    /// `GetValue`: gets the value from a given position.
    #[expect(unsafe_code, reason = "a field-sized load of the live storage")]
    pub(crate) fn get_value(self, pos: u32) -> i32 {
        /* Out of the scope of the array */
        if pos >= Self::SIZE {
            return 0;
        }

        // SAFETY: the handle's contract; `pos` is in range.
        unsafe { (*self.0.as_ptr()).storage[pos as usize] }
    }

    /// `storage[0..values.size()] = values`, past `StoreValue`'s change tracking.
    #[expect(unsafe_code, reason = "a store to a live storage")]
    pub(crate) fn set_first_values<const N: usize>(self, values: [i32; N]) {
        // SAFETY: the handle's contract; the borrow ends here.
        unsafe { (&mut (*self.0.as_ptr()).storage)[..N].copy_from_slice(&values) };
    }

    /// `ClearChanges`: discard temporary changes.
    #[expect(unsafe_code, reason = "field access of the live storage")]
    pub(crate) fn clear_changes(self) {
        let this = self.0.as_ptr();
        // SAFETY: the handle's contract; each borrow ends with its statement.
        unsafe {
            if let Some(prev_storage) = (*this).prev_storage.take() {
                (*this).storage = *prev_storage;
            }
        }
    }
}

/// Class for temporary storage of data.
/// On `ClearChanges` that data is always zero-ed.
pub(crate) struct TemporaryStorageArray<const SIZE: usize> {
    /// Memory for the storage array
    storage: [i32; SIZE],
    /// Storage has been assigned, if this equals `init_key`.
    init: [u16; SIZE],
    /// Magic key to `init`.
    init_key: u16,
}
impl<const SIZE: usize> TemporaryStorageArray<SIZE> {
    /// An array with nothing assigned.
    pub(crate) const fn new() -> Self {
        Self {
            storage: [0; SIZE],
            init: [0; SIZE],
            init_key: 1,
        }
    }

    /// Stores some value at a given position.
    pub(crate) fn store_value(&mut self, pos: u32, value: i32) {
        /* Out of the scope of the array */
        if pos as usize >= SIZE {
            return;
        }

        self.storage[pos as usize] = value;
        self.init[pos as usize] = self.init_key;
    }

    /// Gets the value from a given position.
    /// @return the data from that position
    pub(crate) fn get_value(&self, pos: u32) -> i32 {
        /* Out of the scope of the array */
        if pos as usize >= SIZE {
            return 0;
        }

        if self.init[pos as usize] != self.init_key {
            /* Unassigned since last call to ClearChanges */
            return 0;
        }

        self.storage[pos as usize]
    }

    /// `ClearChanges`.
    pub(crate) fn clear_changes(&mut self) {
        /* Increment init_key to invalidate all storage */
        self.init_key = self.init_key.wrapping_add(1);
        if self.init_key == 0 {
            /* When init_key wraps around, we need to reset everything */
            self.init = [0; SIZE];
            self.init_key = 1;
        }
    }
}

/// A storage outside the pool, with the members' defaults, for the native fixtures.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_storage_new() -> *mut PersistentStorage {
    Box::into_raw(Box::new(PersistentStorage::new(
        PersistentStorageID::Invalid,
        0,
        GrfSpecFeature::GSF_INVALID,
        TileIndex::INVALID_TILE,
    )))
}
/// `delete storage` of an [`openttd_rust_storage_new`], for the native fixtures.
///
/// # Safety
/// `storage` came from that function and is not used again.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_storage_delete(storage: *mut PersistentStorage) {
    // SAFETY: the caller's contract.
    drop(unsafe { Box::from_raw(storage) });
}
/// `StoreValue`, for the native fixtures.
///
/// # Safety
/// `storage` is live.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_storage_store(
    storage: *mut PersistentStorage,
    pos: u32,
    value: i32,
) {
    // SAFETY: the caller's contract.
    unsafe { PersistentStorageRef::of_live(storage) }.store_value(pos, value);
}
/// `BasePersistentStorageArray::SwitchMode`.
#[allow(unsafe_code, reason = "export; the C++ SwitchMode")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_storage_switch_mode(mode: u8, ignore_prev_mode: bool) {
    switch_mode(PersistentStorageMode(mode), ignore_prev_mode);
}

#[cfg(test)]
pub(crate) mod evidence_tests;

/// Native `PersistentStorageID`, retaining every underlying `u32` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PersistentStorageID(u32);

impl PersistentStorageID {
    /// The ID of a pool index.
    pub(crate) const fn from_base(index: u32) -> Self {
        Self(index)
    }
    /// The pool index.
    pub(crate) const fn base(self) -> u32 {
        self.0
    }
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(0xFF000);
    /// Native `PoolID::Invalid()`.
    pub const Invalid: Self = Self(0xFFFFF);
}
