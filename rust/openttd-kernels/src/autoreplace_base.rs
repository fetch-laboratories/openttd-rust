/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `autoreplace_base.h`: the engine renewal pool's ID and statics.
//!
//! The pool's slots hold each renewal's native shell and its record, `fleet::Renew`, which the
//! shell binds for its life. The group table names the pool's process-lifetime descriptor; the
//! game-state mutex serializes every entry.

use crate::fleet::{EngineRenewRef, GroupServices, OpenTTDEngineRenew, Renew};
use crate::pool::{PoolId, TypedPool};

/// `EngineRenewID`: `PoolID<uint16_t, struct EngineRenewIDTag, 64000, 0xFFFF>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EngineRenewID(u16);
crate::strong_typedef_type::impl_base!(EngineRenewID, u16);
#[expect(
    non_upper_case_globals,
    reason = "`PoolID::End` and `Invalid` (autoreplace_base.h)"
)]
impl EngineRenewID {
    /// `PoolID::End()`.
    pub const End: Self = Self(64000);
    /// `PoolID::Invalid()`.
    pub const Invalid: Self = Self(0xFFFF);
}

impl PoolId for EngineRenewID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

/// Typed view of the renewal pool: its slots hold each renewal's shell and record.
pub(crate) type Pool = TypedPool<EngineRenewID, Renew, OpenTTDEngineRenew>;

/// `_enginerenew_pool`, read in place.
#[expect(unsafe_code, reason = "the table's stable native descriptor member")]
pub(crate) fn pool(w: &GroupServices) -> Pool {
    // SAFETY: The table binds the address of the pool's process-lifetime descriptor.
    unsafe { Pool::from_descriptor(*w.renew_pool) }
}

/// `EngineRenew::IsValidID(index)`.
#[expect(unsafe_code, reason = "reads the live pool descriptor")]
pub(crate) fn is_valid_id(w: &GroupServices, index: EngineRenewID) -> bool {
    // SAFETY: The process-lifetime descriptor, under the module's contract.
    unsafe { pool(w).is_valid_id(index) }
}

/// `EngineRenew::CanAllocateItem()`: whether one more renewal fits, recording the assertion
/// credit in the descriptor as `RustPool::CanAllocate` does.
#[expect(unsafe_code, reason = "updates the live pool descriptor's credit")]
pub(crate) fn can_allocate_item(w: &GroupServices) -> bool {
    // SAFETY: The process-lifetime descriptor, mutated only under the game-state mutex.
    unsafe { pool(w).can_allocate(1) }
}

/// `EngineRenew::Iterate()`: each renewal in ascending ID order. Each step rereads the pool's
/// extent and slots after the previous item's body returned, so a renewal the body deletes is
/// not visited again.
#[expect(unsafe_code, reason = "iterates the live pool descriptor")]
pub(crate) fn iterate(w: &GroupServices) -> impl Iterator<Item = EngineRenewRef> + use<> {
    // SAFETY: The process-lifetime descriptor; each step's reads end before the body runs.
    unsafe { pool(w).iter() }.filter_map(|(_, _, er)| EngineRenewRef::of(er))
}
