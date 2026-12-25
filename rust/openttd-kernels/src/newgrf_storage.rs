/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Functionality related to the temporary and persistent storage arrays for `NewGRFs`
//! (`newgrf_storage.h`, `newgrf_storage.cpp`).
//!
//! A [`PersistentStorageArray`] is owned by its C++ shell, a `PersistentStorage` or
//! an old 16-entry `PersistentStorageArray`, and lives from the shell's construction to its
//! destruction. It holds `grfid`, `feature`, `tile` and `storage`, which C++ reads in
//! place, so Rust reaches an array only through a raw pointer, with
//! field-sized loads and stores. The mode flags and the set of changed arrays are
//! game state, touched only under the game-state mutex. These statics have no
//! destructor, so they outlive native global storage and pool destruction.

use crate::debug::debug;
use crate::game_state::GameState;
use crate::newgrf::GrfSpecFeature;
use crate::pool::{PoolDescriptor, PoolId, TypedPool};
use crate::services_assert;
use crate::services_assert::native_assert;
use crate::tile_type::TileIndex;
use std::collections::BTreeMap;
use std::ffi::c_void;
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

crate::abi::service_table! {
    fn abi_service_table;
    /// The C++ storage pool's operations.
    "OpenTTDStorageServices" ["newgrf_storage"] => pub struct Services {
        /// `PersistentStorage::CanAllocateItem()`, 0 or 1.
        pub can_allocate_item: extern "C" fn() -> u8,
        /// `delete storage`, a live item of the pool.
        pub delete_storage: extern "C" fn(*mut PersistentStorage),
        /// `new PersistentStorage(grfid, feature, tile)`: the new storage's record.
        pub new_storage: extern "C" fn(u32, u8, u32) -> *mut PersistentStorageRecord,
        /// `new (PersistentStorageID(index)) PersistentStorage(0, GSF_INVALID, TileIndex{})`:
        /// the new storage's record. The index is in range and its slot free.
        pub new_storage_at: extern "C" fn(u32) -> *mut PersistentStorageRecord,
        /// `&_persistent_storage_pool.descriptor`: the pool's descriptor, Rust's own record.
        pub pool: *const *const PoolDescriptor,
    }
}

/// The C++ `PersistentStorage`, the pool item that owns a 256-entry array. C++ makes and deletes
/// it; Rust reads its `record`.
#[repr(C)]
pub struct PersistentStorage {
    index: PersistentStorageID,
    record: *mut PersistentStorageArray<256>,
}

crate::abi::layouts! {
    fn abi_layout;
    "PersistentStorage" ["newgrf_storage"] => PersistentStorage { index, record };
}

crate::abi::shared_records! {
    fn abi_record;
    /// Base class for all persistent `NewGRF` storage arrays: what every array holds whatever
    /// its size, which [`PersistentStorageArray`] starts with.
    "OpenTTDPersistentStorageBase" ["newgrf_storage"] => pub struct ArrayBase {
        /// The C++ object that owns this array: a pooled `PersistentStorage`, or an old
        /// 16-entry `PersistentStorageArray`. It has no original: the original's array is
        /// that object.
        pub shell: *mut c_void,
        /// GRFID associated to this persistent storage. A value of zero means "default".
        pub grfid: u32,
        /// NOSAVE: Used to identify in the owner of the array in debug output.
        pub feature: GrfSpecFeature => "uint8_t",
        /// NOSAVE: Used to identify in the owner of the array in debug output.
        pub tile: TileIndex => "uint32_t",
    }
    /// The part of a `PersistentStorage`'s array C++ reads in place: its base and `storage`.
    /// `prev_storage` follows it and is Rust's alone.
    "OpenTTDPersistentStorage" ["newgrf_storage"] => pub struct PersistentStorageRecord {
        /// The base members.
        pub base: ArrayBase,
        /// Memory for the storage array.
        pub storage: [i32; 256],
    }
}

/// Class for persistent storage of data.
/// On `ClearChanges` that data is either reverted or saved.
#[repr(C)]
pub struct PersistentStorageArray<const SIZE: usize> {
    base: ArrayBase,
    /// Memory for the storage array
    storage: [i32; SIZE],
    /// Temporary memory to store previous state so it can be reverted, e.g. for command tests.
    prev_storage: Option<Box<[i32; SIZE]>>,
}
// C++ reads a 256-entry array through its declared prefix.
const _: () = assert!(
    std::mem::offset_of!(PersistentStorageArray<256>, base)
        == std::mem::offset_of!(PersistentStorageRecord, base)
        && std::mem::offset_of!(PersistentStorageArray<256>, storage)
            == std::mem::offset_of!(PersistentStorageRecord, storage)
        && std::mem::size_of::<PersistentStorageRecord>()
            <= std::mem::size_of::<PersistentStorageArray<256>>()
);

/// A changed array in `_changed_storage_arrays`, with its `ClearChanges`.
#[derive(Clone, Copy)]
struct ChangedArray {
    array: *mut ArrayBase,
    clear_changes: unsafe fn(*mut ArrayBase),
}

/// `BasePersistentStorageArray::gameloop`.
static GAMELOOP: GameState<bool> = GameState::new(false);
/// `BasePersistentStorageArray::command`.
static COMMAND: GameState<bool> = GameState::new(false);
/// `BasePersistentStorageArray::testmode`.
static TESTMODE: GameState<bool> = GameState::new(false);
/// The changed storage arrays, ordered by their shells' addresses as the original's
/// set of pointers is.
static CHANGED_STORAGE_ARRAYS: GameState<BTreeMap<usize, ChangedArray>> =
    GameState::new(BTreeMap::new());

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
#[allow(
    unsafe_code,
    reason = "an insert into the changed set under the game-state mutex"
)]
fn add_changed_persistent_storage(storage: ChangedArray) {
    // SAFETY: game state, under the mutex; the borrow ends with the insert.
    unsafe {
        let shell = (*storage.array).shell as usize;
        (*CHANGED_STORAGE_ARRAYS.get()).insert(shell, storage);
    }
}

#[allow(
    unsafe_code,
    reason = "field-sized loads and stores of arrays the C++ shell aliases"
)]
impl<const SIZE: usize> PersistentStorageArray<SIZE> {
    /// The array a shell constructs, with its base members.
    fn new(shell: *mut c_void, grfid: u32, feature: GrfSpecFeature, tile: TileIndex) -> Self {
        Self {
            base: ArrayBase {
                shell,
                grfid,
                feature,
                tile,
            },
            storage: [0; SIZE],
            prev_storage: None,
        }
    }

    /// Stores some value at a given position.
    /// If there is no backup of the data that backup is made and then
    /// we write the data.
    ///
    /// # Safety
    /// `this` is a live array.
    unsafe fn store_value(this: *mut Self, pos: u32, value: i32) {
        /* Out of the scope of the array */
        if pos as usize >= SIZE {
            return;
        }

        /* The value hasn't changed, so we pretend nothing happened.
         * Saves a few cycles and such and it's pretty easy to check. */
        // SAFETY: the caller's contract; `pos` is in range.
        if unsafe { (*this).storage[pos as usize] } == value {
            return;
        }

        /* We do not have made a backup; lets do so */
        if are_changes_persistent() {
            // SAFETY: the caller's contract.
            native_assert!(unsafe { (*this).prev_storage.is_none() });
        } else if unsafe { (*this).prev_storage.is_none() } {
            // SAFETY: the caller's contract; the copy ends before the store.
            unsafe { (*this).prev_storage = Some(Box::new((*this).storage)) };

            /* We only need to register ourselves when we made the backup
             * as that is the only time something will have changed */
            add_changed_persistent_storage(ChangedArray {
                array: this.cast(),
                clear_changes: Self::clear_changes_of,
            });
        }

        // SAFETY: the caller's contract; `pos` is in range.
        unsafe { (*this).storage[pos as usize] = value };
    }

    /// Gets the value from a given position.
    /// @return the data from that position
    ///
    /// # Safety
    /// `this` is a live array.
    unsafe fn get_value(this: *const Self, pos: u32) -> i32 {
        /* Out of the scope of the array */
        if pos as usize >= SIZE {
            return 0;
        }

        // SAFETY: the caller's contract; `pos` is in range.
        unsafe { (*this).storage[pos as usize] }
    }

    /// `ClearChanges`: discard temporary changes.
    ///
    /// # Safety
    /// `this` is a live array.
    unsafe fn clear_changes(this: *mut Self) {
        // SAFETY: the caller's contract.
        unsafe {
            if let Some(prev_storage) = (*this).prev_storage.take() {
                (*this).storage = *prev_storage;
            }
        }
    }

    /// [`Self::clear_changes`] of the array a changed-set entry names.
    unsafe fn clear_changes_of(array: *mut ArrayBase) {
        // SAFETY: the entry was made by `store_value` of a live array of this size,
        // which its destructor erases before it frees the array.
        unsafe { Self::clear_changes(array.cast()) }
    }

    /// `~BasePersistentStorageArray`: remove references to use, then free the array.
    ///
    /// # Safety
    /// `this` came from `Box::into_raw` and is not used again.
    unsafe fn delete(this: *mut Self) {
        // SAFETY: the caller's contract; game state, under the mutex.
        unsafe {
            let shell = (*this).base.shell as usize;
            (*CHANGED_STORAGE_ARRAYS.get()).remove(&shell);
            drop(Box::from_raw(this));
        }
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
    while let Some((_, it)) = unsafe { (*CHANGED_STORAGE_ARRAYS.get()).pop_first() } {
        // SAFETY: each entry names a live array, which its destructor erases; the
        // loads end before the debug line.
        let (feature, grfid, tile) =
            unsafe { ((*it.array).feature, (*it.array).grfid, (*it.array).tile) };
        debug!(
            desync,
            2,
            "warning: discarding persistent storage changes: Feature {}, GrfID {:08X}, Tile {}",
            feature.to_underlying(),
            grfid.swap_bytes(),
            tile.base()
        );
        // SAFETY: as above.
        unsafe { (it.clear_changes)(it.array) };
    }
}

/// A `PersistentStorage`, as its array. A leaf that reads a storage member returns the
/// array; one that stores a storage takes the shell, which the handle reads from it.
#[derive(Clone, Copy)]
pub(crate) struct PersistentStorageRef(NonNull<PersistentStorageArray<256>>);
impl PersistentStorageRef {
    /// The number of values. `SLV_161`'s loops run to `sizeof(storage)`, its size in bytes, and
    /// `GetValue` returns 0 for every position from this one on.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the length of `PersistentStorageArray<int32_t, 256>`"
    )]
    pub(crate) const SIZE: u32 =
        (std::mem::size_of::<[i32; 256]>() / std::mem::size_of::<i32>()) as u32;

    /// The storage of an array a leaf returns, or `None` for a null member.
    ///
    /// # Safety
    /// A non-null `array` is a live storage's array, which stays live while the
    /// handle is used.
    #[expect(unsafe_code, reason = "a field load or leaf call of a live storage")]
    pub(crate) unsafe fn of(array: *mut PersistentStorageArray<256>) -> Option<Self> {
        NonNull::new(array).map(Self)
    }

    /// The storage a `PersistentStorage *` member names, or `None` for a null member.
    ///
    /// # Safety
    /// A non-null `shell` is a live pool item, which stays live while the handle is used.
    #[expect(unsafe_code, reason = "a field load of a live storage")]
    pub(crate) unsafe fn of_shell(shell: *const PersistentStorage) -> Option<Self> {
        if shell.is_null() {
            return None;
        }
        // SAFETY: the caller's contract; one field-sized load.
        unsafe { Self::of((*shell).record) }
    }

    /// The storage of an array the original dereferences without a test, such as an
    /// element of a town's `psa_list`.
    ///
    /// # Safety
    /// `array` is a live storage's array, which stays live while the handle is used.
    #[expect(unsafe_code, reason = "a field load or leaf call of a live storage")]
    pub(crate) unsafe fn of_live(array: *mut PersistentStorageArray<256>) -> Self {
        // SAFETY: the caller's contract: a live array is not null.
        Self(unsafe { NonNull::new_unchecked(array) })
    }

    /// `new PersistentStorage(grfid, feature, tile)`.
    #[expect(unsafe_code, reason = "a field load or leaf call of a live storage")]
    pub(crate) fn new(
        services: &Services,
        grfid: u32,
        feature: GrfSpecFeature,
        tile: TileIndex,
    ) -> Self {
        // SAFETY: `new PersistentStorage` returns its live array.
        unsafe {
            Self::of_live(
                (services.new_storage)(grfid, feature.to_underlying(), tile.base()).cast(),
            )
        }
    }

    /// `PersistentStorage::CanAllocateItem()`.
    pub(crate) fn can_allocate_item(services: &Services) -> bool {
        (services.can_allocate_item)() != 0
    }

    /// The C++ `PersistentStorage`.
    #[expect(unsafe_code, reason = "a field load or leaf call of a live storage")]
    pub(crate) fn shell(self) -> *mut PersistentStorage {
        // SAFETY: the handle's contract.
        unsafe { (*self.0.as_ptr()).base.shell.cast() }
    }

    /// `grfid`.
    #[expect(unsafe_code, reason = "a field load or leaf call of a live storage")]
    pub(crate) fn grfid(self) -> u32 {
        // SAFETY: the handle's contract.
        unsafe { (*self.0.as_ptr()).base.grfid }
    }

    /// `grfid = value`.
    #[expect(unsafe_code, reason = "a store to a live storage")]
    pub(crate) fn set_grfid(self, value: u32) {
        // SAFETY: the handle's contract.
        unsafe { (*self.0.as_ptr()).base.grfid = value };
    }

    /// `feature = value` and `tile = value`: the owner of the storage.
    #[expect(unsafe_code, reason = "stores to a live storage")]
    pub(crate) fn set_owner(self, feature: GrfSpecFeature, tile: TileIndex) {
        // SAFETY: the handle's contract.
        unsafe {
            (*self.0.as_ptr()).base.feature = feature;
            (*self.0.as_ptr()).base.tile = tile;
        }
    }

    /// `StoreValue(pos, value)`.
    #[expect(unsafe_code, reason = "a field load or leaf call of a live storage")]
    pub(crate) fn store_value(self, pos: u32, value: i32) {
        // SAFETY: the handle's contract.
        unsafe { PersistentStorageArray::store_value(self.0.as_ptr(), pos, value) }
    }

    /// `GetValue(pos)`.
    #[expect(unsafe_code, reason = "a field load or leaf call of a live storage")]
    pub(crate) fn get_value(self, pos: u32) -> i32 {
        // SAFETY: the handle's contract.
        unsafe { PersistentStorageArray::get_value(self.0.as_ptr(), pos) }
    }

    /// `storage[0..values.size()] = values`, past `StoreValue`'s change tracking.
    #[expect(unsafe_code, reason = "a store to a live storage")]
    pub(crate) fn set_first_values<const N: usize>(self, values: [i32; N]) {
        // SAFETY: the handle's contract; the borrow ends here.
        unsafe { (&mut (*self.0.as_ptr()).storage)[..N].copy_from_slice(&values) };
    }

    /// `ClearChanges()`.
    #[expect(unsafe_code, reason = "a field load or leaf call of a live storage")]
    pub(crate) fn clear_changes(self) {
        // SAFETY: the handle's contract.
        unsafe { PersistentStorageArray::clear_changes(self.0.as_ptr()) }
    }

    /// `&storage`, which the saver reads and writes in place.
    pub(crate) fn record(self) -> *mut PersistentStorageArray<256> {
        self.0.as_ptr()
    }
}

/// The persistent storage pool, read in place.
pub(crate) type Pool =
    TypedPool<PersistentStorageID, PersistentStorageArray<256>, PersistentStorage>;
impl Services {
    /// The live storage pool.
    #[expect(unsafe_code, reason = "the binding's stable native descriptor member")]
    pub(crate) fn pool(&self) -> Pool {
        // SAFETY: The binding points at the actual stable native descriptor member, which
        // lives from before the first entry to after the last.
        unsafe { Pool::from_descriptor(*self.pool) }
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

/// The array of a constructed `PersistentStorageArray<int32_t, 16>` shell, whose base
/// members keep their defaults.
#[expect(unsafe_code, reason = "export; the shell's constructor")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_storage16_new(
    shell: *mut c_void,
) -> *mut PersistentStorageArray<16> {
    Box::into_raw(Box::new(PersistentStorageArray::new(
        shell,
        0,
        GrfSpecFeature::GSF_INVALID,
        TileIndex::INVALID_TILE,
    )))
}
/// `~PersistentStorageArray`.
///
/// # Safety
/// The shell's array, which it does not use again.
#[allow(unsafe_code, reason = "export; the shell's destructor")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_storage16_delete(array: *mut PersistentStorageArray<16>) {
    // SAFETY: the caller's contract.
    unsafe { PersistentStorageArray::delete(array) }
}
/// The shell's `storage` reference.
///
/// # Safety
/// A live array.
#[allow(unsafe_code, reason = "export; the address of a live array's storage")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_storage16_data(
    array: *mut PersistentStorageArray<16>,
) -> *mut i32 {
    // SAFETY: the caller's contract.
    unsafe { (&raw mut (*array).storage).cast() }
}
/// `StoreValue`.
///
/// # Safety
/// A live array.
#[allow(unsafe_code, reason = "export; the shell's StoreValue")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_storage16_store(
    array: *mut PersistentStorageArray<16>,
    pos: u32,
    value: i32,
) {
    // SAFETY: the caller's contract.
    unsafe { PersistentStorageArray::store_value(array, pos, value) }
}
/// `GetValue`.
///
/// # Safety
/// A live array.
#[allow(unsafe_code, reason = "export; the shell's GetValue")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_storage16_get(
    array: *const PersistentStorageArray<16>,
    pos: u32,
) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { PersistentStorageArray::get_value(array, pos) }
}
/// The record of a `PersistentStorage(grfid, feature, tile)` under construction.
#[expect(unsafe_code, reason = "export; the shell's constructor")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_storage256_new(
    shell: *mut PersistentStorage,
    grfid: u32,
    feature: u8,
    tile: u32,
) -> *mut PersistentStorageArray<256> {
    Box::into_raw(Box::new(PersistentStorageArray::new(
        shell.cast(),
        grfid,
        GrfSpecFeature::from_underlying(feature),
        TileIndex::from_base(tile),
    )))
}
/// `~PersistentStorageArray`.
///
/// # Safety
/// The shell's array, which it does not use again.
#[allow(unsafe_code, reason = "export; the shell's destructor")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_storage256_delete(array: *mut PersistentStorageArray<256>) {
    // SAFETY: the caller's contract.
    unsafe { PersistentStorageArray::delete(array) }
}
/// `StoreValue`.
///
/// # Safety
/// A live array.
#[allow(unsafe_code, reason = "export; the shell's StoreValue")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_storage256_store(
    array: *mut PersistentStorageArray<256>,
    pos: u32,
    value: i32,
) {
    // SAFETY: the caller's contract.
    unsafe { PersistentStorageArray::store_value(array, pos, value) }
}
/// `GetValue`.
///
/// # Safety
/// A live array.
#[allow(unsafe_code, reason = "export; the shell's GetValue")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_storage256_get(
    array: *const PersistentStorageArray<256>,
    pos: u32,
) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { PersistentStorageArray::get_value(array, pos) }
}
/// `BasePersistentStorageArray::SwitchMode`.
#[allow(unsafe_code, reason = "export; the C++ SwitchMode")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_storage_switch_mode(mode: u8, ignore_prev_mode: bool) {
    switch_mode(PersistentStorageMode(mode), ignore_prev_mode);
}

#[cfg(test)]
pub(crate) mod evidence_tests;

/// `new PersistentStorage(grfid, feature, tile)` for tests, outside any pool.
#[cfg(test)]
#[expect(unsafe_code, reason = "writes the new shell")]
pub(crate) extern "C" fn test_storage(
    grfid: u32,
    feature: u8,
    tile: u32,
) -> *mut PersistentStorageRecord {
    let shell = Box::into_raw(Box::new(PersistentStorage {
        index: PersistentStorageID::from_base(0),
        record: std::ptr::null_mut(),
    }));
    let record = openttd_rust_storage256_new(shell, grfid, feature, tile);
    // SAFETY: The new shell, reached by nothing else.
    unsafe {
        (*shell).record = record;
    }
    record.cast()
}

/// Native `PersistentStorageID`, retaining every underlying `u32` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PersistentStorageID(u32);

#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (newgrf_storage.h)"
)]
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

impl PoolId for PersistentStorageID {
    fn index(self) -> usize {
        self.0 as usize
    }
}
