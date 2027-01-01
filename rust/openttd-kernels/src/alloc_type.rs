/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Helper types related to the allocation of memory (`core/alloc_type.hpp`).
#![deny(unsafe_code)]

/// `ReusableBuffer`: a reusable buffer that can be used for places that temporary allocate
/// a bit of memory and do that very often, or for places where static memory is allocated
/// that might need to be reallocated sometimes.
///
/// Every time [`allocate`](Self::allocate) is called previous results become invalid.
pub(crate) struct ReusableBuffer<T> {
    buffer: Vec<T>,
}

impl<T> ReusableBuffer<T> {
    /// Create an empty reusable buffer.
    pub(crate) const fn new() -> Self {
        Self { buffer: Vec::new() }
    }

    /// `GetBuffer`: get the currently allocated buffer.
    pub(crate) const fn as_ptr(&self) -> *const T {
        self.buffer.as_ptr()
    }
}

impl<T: Clone + Default> ReusableBuffer<T> {
    /// `Allocate`: get buffer of at least `count` elements of `T`. The underlying buffer might
    /// be bigger and never shrinks.
    pub(crate) fn allocate(&mut self, count: usize) -> &mut [T] {
        if self.buffer.len() < count {
            self.buffer.resize(count, T::default());
        }
        &mut self.buffer[..count]
    }
}
