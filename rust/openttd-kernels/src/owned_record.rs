/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! A record that keeps its address, which C++ holds, while the list it is in changes. The module
//! that owns such a record states when it is read and changed.

use std::ptr::NonNull;

/// A record of its own allocation, freed when dropped: a node of the original's
/// `std::list`, or a `std::unique_ptr` whose object C++ also reaches by its address.
#[repr(transparent)]
pub struct Owned<T>(NonNull<T>);

impl<T> Owned<T> {
    pub(crate) fn new(record: T) -> Self {
        Self(NonNull::from(Box::leak(Box::new(record))))
    }

    /// The record's address, for C++ and for a change.
    pub(crate) fn as_ptr(&self) -> *mut T {
        self.0.as_ptr()
    }

    /// The record.
    #[expect(
        unsafe_code,
        reason = "a record C++ also reaches by pointer, which no Box may hold"
    )]
    pub(crate) fn get(&self) -> &T {
        // SAFETY: The pointer owns its record; the owning module's contract excludes a change now.
        unsafe { self.0.as_ref() }
    }

    /// The record, to change it.
    #[expect(
        unsafe_code,
        reason = "a record C++ also reaches by pointer, which no Box may hold"
    )]
    pub(crate) fn get_mut(&mut self) -> &mut T {
        // SAFETY: As `get`; the exclusive borrow of the owner excludes every other one.
        unsafe { self.0.as_mut() }
    }
}

impl<T> Drop for Owned<T> {
    #[expect(unsafe_code, reason = "frees the record this owns")]
    fn drop(&mut self) {
        // SAFETY: `new` took the record from a box, and only this drop frees it.
        drop(unsafe { Box::from_raw(self.as_ptr()) });
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Owned<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.get().fmt(f)
    }
}
