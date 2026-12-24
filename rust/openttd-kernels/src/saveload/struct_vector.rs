/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `VectorSaveLoadHandler` of `saveload.h`: the struct lists that are a vector of a live record.
//! The record's vector is a `NativeVec` where C++ also reads it, else a `Vec`. A caller passes
//! the address of a live vector that nothing but the codec reaches while it is saved or loaded,
//! and no borrow of it spans a codec call.
#![deny(unsafe_code)]

use super::descriptor::SaveLoad;
use super::object::sl_object;
use super::{OpenTTDSaveLoadServices, Status, get_struct_list_length, set_struct_list_length};
use crate::industrytype::NativeVec;

/// `TContainer`: the vector of a struct list.
pub(super) trait Container {
    /// `T`.
    type Item;
    /// `reserve(count)`.
    fn reserve(&mut self, count: usize);
    /// `emplace_back(item)`.
    fn emplace_back(&mut self, item: Self::Item);
    /// The items.
    fn items(&mut self) -> &mut [Self::Item];
}

impl<T> Container for NativeVec<T> {
    type Item = T;
    fn reserve(&mut self, count: usize) {
        self.edit(|vec| Container::reserve(vec, count));
    }
    fn emplace_back(&mut self, item: T) {
        self.push(item);
    }
    fn items(&mut self) -> &mut [T] {
        self
    }
}

impl<T> Container for Vec<T> {
    type Item = T;
    /// A corrupt save can hold a length no reservation meets. The original throws there; this
    /// load fails at the first missing item.
    fn reserve(&mut self, count: usize) {
        let _ = self.try_reserve(count.saturating_sub(self.len()));
    }
    fn emplace_back(&mut self, item: T) {
        self.push(item);
    }
    fn items(&mut self) -> &mut [T] {
        self
    }
}

/// `VectorSaveLoadHandler::Save` of the live `vector`.
#[expect(unsafe_code, reason = "walks the saved record's vector in place")]
pub(super) fn save_vector<V: Container>(
    services: &OpenTTDSaveLoadServices,
    vector: *mut V,
    description: &[SaveLoad],
) -> Status {
    // SAFETY: The module's contract; the borrow ends here, and nothing changes the vector while
    // it is saved.
    let (items, length) = unsafe {
        let items = (*vector).items();
        (items.as_mut_ptr(), items.len())
    };
    set_struct_list_length(services, length);
    for i in 0..length {
        sl_object(services, items.wrapping_add(i).cast(), description)?;
    }
    Ok(())
}

/// `VectorSaveLoadHandler::Load` into the live `vector`, of at most `max_length` items, each
/// made by `make`.
pub(super) fn load_vector<V: Container>(
    services: &OpenTTDSaveLoadServices,
    vector: *mut V,
    max_length: usize,
    make: impl Fn() -> V::Item,
    description: &[SaveLoad],
) -> Status {
    let count = get_struct_list_length(services, max_length)?;
    load_items(services, vector, count, make, description)
}

/// `VectorSaveLoadHandler::Load` once `GetLength` returned `count`.
#[expect(unsafe_code, reason = "appends to the loaded record's vector")]
pub(super) fn load_items<V: Container>(
    services: &OpenTTDSaveLoadServices,
    vector: *mut V,
    count: usize,
    make: impl Fn() -> V::Item,
    description: &[SaveLoad],
) -> Status {
    // SAFETY: The module's contract; the borrow ends here.
    unsafe { (*vector).reserve(count) };
    for _ in 0..count {
        // SAFETY: The module's contract; the borrow ends before the codec loads the new item in
        // place.
        let item = unsafe {
            (*vector).emplace_back(make());
            let items = (*vector).items();
            &raw mut items[items.len() - 1]
        };
        sl_object(services, item.cast(), description)?;
    }
    Ok(())
}
