/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `autoreplace_base.h`: the engine renewal pool's ID, process-wide [`RecordPool`] and statics.
//!
//! No C++ shell exists: each slot of [`ENGINE_RENEW_POOL`] holds its `fleet::Renew` record
//! directly. The game-state mutex serializes every entry.

use crate::fleet::{EngineRenewRef, Renew};
use crate::pool::{PoolCore, RecordPool, pool_record};

/// `EngineRenewID`: `PoolID<uint16_t, struct EngineRenewIDTag, 64000, 0xFFFF>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EngineRenewID(u16);
crate::strong_typedef_type::impl_base!(EngineRenewID, u16);
impl EngineRenewID {
    /// `PoolID::End()`.
    pub const End: Self = Self(64000);
    /// `PoolID::Invalid()`.
    pub const Invalid: Self = Self(0xFFFF);
}

pool_record!(Renew, EngineRenewID(u16), "EngineRenew", 16);

/// `_enginerenew_pool`: the process-wide pool of engine renewal rules.
pub(crate) static ENGINE_RENEW_POOL: RecordPool<Renew> = RecordPool::new();

/// `_enginerenew_pool`, for `PoolBase::Clean` (`RustRecordPoolBase`).
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_renew_pool() -> *mut PoolCore {
    ENGINE_RENEW_POOL.core()
}

/// `EngineRenew::CanAllocateItem()`: whether one more renewal fits, recording the assertion
/// credit in the descriptor as `Pool::CanAllocate` does.
pub(crate) fn can_allocate_item() -> bool {
    ENGINE_RENEW_POOL.can_allocate(1)
}

/// `EngineRenew::Iterate()`: each renewal in ascending ID order. Each step rereads the pool's
/// extent and slots after the previous item's body returned, so a renewal the body deletes is
/// not visited again.
pub(crate) fn iterate() -> impl Iterator<Item = EngineRenewRef> {
    ENGINE_RENEW_POOL.iter().filter_map(EngineRenewRef::of)
}

/// The production renewal pool in a test.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{ENGINE_RENEW_POOL, Renew};
    use crate::fleet::EngineRenewRef;
    use crate::pool::RecordPool;

    /// The tested pool's renewals, which are deleted when this is dropped.
    pub(crate) struct TestEngineRenews(&'static RecordPool<Renew>);

    impl TestEngineRenews {
        /// The production pool, which holds no renewal.
        pub(crate) fn new() -> Self {
            assert_eq!(ENGINE_RENEW_POOL.num_items(), 0);
            Self(&ENGINE_RENEW_POOL)
        }

        /// A new renewal in the lowest free slot, changed by `edit`.
        pub(crate) fn add(&self, edit: impl FnOnce(&mut Renew)) -> EngineRenewRef {
            assert!(self.0.can_allocate(1));
            EngineRenewRef::of(self.0.allocate(|index| {
                let mut er = Renew::new(index);
                edit(&mut er);
                er
            }))
            .expect("allocated renewal is non-null")
        }

        /// Delete all renewals.
        pub(crate) fn clear(&self) {
            self.0.clean();
        }
    }

    impl Drop for TestEngineRenews {
        fn drop(&mut self) {
            self.0.clean();
        }
    }
}
