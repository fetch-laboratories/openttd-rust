/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The encoded texts of a pool record as the codec's strings. The codec reads and writes a
//! `Vec<u8>`, while a record holds each `EncodedString` as a `NativeVec<u8>` that C++ also
//! reads, so a record's texts pass through these vectors, one row at a time.
#![deny(unsafe_code)]

use super::descriptor::SaveLoad;
use super::object::sl_object;
use super::{OpenTTDSaveLoadServices, Status};
use crate::industrytype::NativeVec;
use std::cell::UnsafeCell;
use std::marker::PhantomData;

/// The `N` texts of the row of `T` being saved or loaded, which the row's table addresses.
pub(super) struct StagedTexts<T, const N: usize> {
    offsets: [usize; N],
    texts: [UnsafeCell<Vec<u8>>; N],
    marker: PhantomData<fn(*mut T)>,
}

impl<T, const N: usize> StagedTexts<T, N> {
    /// Empty texts for the `NativeVec<u8>` members at `offsets` of `T`.
    pub(super) const fn new(offsets: [usize; N]) -> Self {
        Self {
            offsets,
            texts: [const { UnsafeCell::new(Vec::new()) }; N],
            marker: PhantomData,
        }
    }

    /// The address of each text, for the table.
    pub(super) fn addresses(&self) -> [*mut Vec<u8>; N] {
        std::array::from_fn(|i| self.texts[i].get())
    }

    /// `SlObject(item, slt)` of a row being saved: its texts are the live `item`'s.
    #[expect(unsafe_code, reason = "copies the live record's texts")]
    pub(super) fn save(
        &self,
        services: &OpenTTDSaveLoadServices,
        item: *mut T,
        slt: &[SaveLoad],
    ) -> Status {
        for (offset, text) in self.offsets.iter().zip(&self.texts) {
            // SAFETY: A live pool item's `NativeVec<u8>` member; both borrows end here.
            unsafe {
                let member = item.byte_add(*offset).cast::<NativeVec<u8>>();
                let text = &mut *text.get();
                text.clear();
                text.extend_from_slice(&*member);
            }
        }
        sl_object(services, item.cast(), slt)
    }

    /// `SlObject(item, slt)` of a row being loaded: its texts go to the live `item`, also
    /// when the row fails, and one the table lacks stays empty.
    #[expect(unsafe_code, reason = "stores the live record's texts")]
    pub(super) fn load(
        &self,
        services: &OpenTTDSaveLoadServices,
        item: *mut T,
        slt: &[SaveLoad],
    ) -> Status {
        let status = sl_object(services, item.cast(), slt);
        for (offset, text) in self.offsets.iter().zip(&self.texts) {
            // SAFETY: A live pool item's `NativeVec<u8>` member, and the text the codec has
            // finished with, which is left empty for the next row.
            unsafe {
                let member = item.byte_add(*offset).cast::<NativeVec<u8>>();
                *member = NativeVec::from_vec(std::mem::take(&mut *text.get()));
            }
        }
        status
    }
}
