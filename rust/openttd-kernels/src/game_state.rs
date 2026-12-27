/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Process-wide Rust state for C++ globals and statics. GUI input and single-player commands
//! run on the main thread and the game loop on `ottd:game`; the native game-state mutex
//! serializes both, and startup runs before the game thread starts.

#![allow(unsafe_code)]

use std::cell::UnsafeCell;

/// Transparent, so that a state exported as data starts at its symbol's address.
#[repr(transparent)]
#[derive(Debug)]
pub struct GameState<T>(UnsafeCell<T>);
// SAFETY: Every access holds the native game-state mutex or runs at startup, so accesses
// never overlap and the mutex orders them across threads; each borrow ends before a
// callback that can reenter its owner.
unsafe impl<T> Sync for GameState<T> {}
impl<T> GameState<T> {
    /// A global with its first value.
    #[must_use]
    pub const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }
    /// The address of the value.
    #[must_use]
    pub const fn get(&self) -> *mut T {
        self.0.get()
    }
    pub(crate) const fn get_mut(&mut self) -> &mut T {
        self.0.get_mut()
    }
    /// Take the value out to use it without a borrow, and leave the empty one. The original
    /// keeps the storage of some lists in a static; [`Self::put`] gives it back.
    #[expect(unsafe_code, reason = "the one access of the static")]
    pub fn take(&self) -> T
    where
        T: Default,
    {
        // SAFETY: Serialized access, as for every value here; the borrow ends in this function.
        std::mem::take(unsafe { &mut *self.get() })
    }
    /// Store what [`Self::take`] took.
    #[expect(unsafe_code, reason = "the one access of the static")]
    pub fn put(&self, value: T) {
        // SAFETY: Serialized access, as for every value here; the borrow ends in this function.
        unsafe { *self.get() = value };
    }
}

/// Canonical global slot for an immutable native service table that outlives every call
/// through it.
pub(crate) type ServiceSlot<T> = GameState<*const T>;

/// Registry of an immutable native service table that outlives every call through it.
impl<T> GameState<*const T> {
    /// An initially unbound service-table slot.
    pub(crate) const fn null() -> Self {
        Self::new(std::ptr::null())
    }
    /// Install `table` and return its predecessor, which is only reinstalled, never read.
    pub(crate) fn exchange(&self, table: *const T) -> *const T {
        // SAFETY: Serialized access to the slot itself; no borrow of either table.
        unsafe { std::ptr::replace(self.get(), table) }
    }
    /// # Safety
    /// A table is installed and outlives the returned borrow.
    pub(crate) unsafe fn table<'a>(&self) -> &'a T {
        // SAFETY: The caller's installation contract; the slot read is serialized.
        unsafe { &**self.get() }
    }
}

/// Temporarily installs a service table in a [`ServiceSlot`] for the duration of a test
/// and restores its predecessor on drop (even when a test unwinds).
#[cfg(test)]
pub(crate) struct ServiceGuard<T: 'static> {
    slot: &'static ServiceSlot<T>,
    previous: *const T,
}

#[cfg(test)]
impl<T: 'static> ServiceSlot<T> {
    /// Install `table` until the returned guard is dropped.
    pub(crate) fn guard(&'static self, table: *const T) -> ServiceGuard<T> {
        ServiceGuard {
            slot: self,
            previous: self.exchange(table),
        }
    }
}

#[cfg(test)]
impl<T: 'static> Drop for ServiceGuard<T> {
    fn drop(&mut self) {
        self.slot.exchange(self.previous);
    }
}

/// Borrow an FFI slice, accepting a null pointer when `len == 0`.
///
/// # Safety
/// When `len > 0`, `data` must be non-null, properly aligned for `T`, valid for reads of
/// `len` initialized `T` values within one allocation for lifetime `'a`, with total byte
/// length at most `isize::MAX`.
pub(crate) unsafe fn ffi_slice<'a, T>(data: *const T, len: usize) -> &'a [T] {
    if len == 0 {
        &[]
    } else {
        // SAFETY: Caller upholds the non-empty FFI slice contract above.
        unsafe { std::slice::from_raw_parts(data, len) }
    }
}

/// Borrow a mutable FFI slice, accepting a null pointer when `len == 0`.
///
/// # Safety
/// When `len > 0`, `data` must be non-null, properly aligned for `T`, exclusively
/// accessible for reads and writes of `len` initialized `T` values within one allocation
/// for lifetime `'a`, with total byte length at most `isize::MAX`.
pub(crate) unsafe fn ffi_slice_mut<'a, T>(data: *mut T, len: usize) -> &'a mut [T] {
    if len == 0 {
        &mut []
    } else {
        // SAFETY: Caller upholds the non-empty mutable FFI slice contract above.
        unsafe { std::slice::from_raw_parts_mut(data, len) }
    }
}

#[cfg(test)]
mod tests {
    use super::{ServiceSlot, ffi_slice, ffi_slice_mut};

    #[test]
    fn service_guard_restores_previous_table_on_drop() {
        static SLOT: ServiceSlot<u32> = ServiceSlot::null();
        let first = 11_u32;
        let second = 22_u32;
        assert!(SLOT.exchange(&raw const first).is_null());
        let guard = SLOT.guard(&raw const second);
        // SAFETY: `second` is live while `guard` is held.
        let value = unsafe { *SLOT.table() };
        assert_eq!(value, 22);
        drop(guard);
        // SAFETY: `first` is restored and live.
        let restored = unsafe { *SLOT.table() };
        assert_eq!(restored, 11);
        SLOT.exchange(std::ptr::null());
    }

    #[test]
    fn ffi_slice_helpers_accept_null_when_empty() {
        // SAFETY: Empty spans accept null pointers without dereferencing them.
        let empty = unsafe { ffi_slice::<u8>(std::ptr::null(), 0) };
        assert_eq!(empty, &[]);
        // SAFETY: Empty mutable spans accept null pointers without dereferencing them.
        let empty_mut = unsafe { ffi_slice_mut::<u8>(std::ptr::null_mut(), 0) };
        assert_eq!(empty_mut, &mut []);
        let mut data = [1_u16, 2, 3];
        // SAFETY: `data` is valid for reads of 3 elements.
        let shared = unsafe { ffi_slice(data.as_ptr(), data.len()) };
        assert_eq!(shared, &[1, 2, 3]);
        // SAFETY: `data` is exclusively accessible for 3 elements.
        let slice = unsafe { ffi_slice_mut(data.as_mut_ptr(), data.len()) };
        slice[1] = 9;
        assert_eq!(data, [1, 9, 3]);
    }
}
