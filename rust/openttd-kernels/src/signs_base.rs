/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `signs_base.h`: base class for signs, with `Sign::~Sign` of `signs.cpp`.
//!
//! The sign pool's items are the [`Sign`] records themselves; no C++ shell exists, and the
//! generated declaration is C++'s `Sign`, which C++ reads in place through a view of the pool.
//!
//! Contract: every access runs with the game-state mutex held. A [`SignRef`] is live from the
//! lookup or allocation that returns it until its deletion, and each access is one field-sized
//! load or store, or the name's assignment, that leaves no reference.
#![deny(unsafe_code)]

use crate::company_type::Owner;
use crate::industrytype::NativeVec;
use crate::owned_bytes;
use crate::pool::{PoolCore, RecordPool, pool_record};
use crate::raw_field::record_accessors;
use crate::services::ByteSpan;
use crate::signs_type::SignID;
use crate::viewport_type::TrackedViewportSign;
use crate::window::installed::delete_rename_sign_window;

crate::abi::shared_records! {
    fn abi_record;
    /// `Sign`: a sign on the map.
    "Sign" ["signs_base"] => pub struct Sign {
        /// `PoolItem::index`: the sign's slot.
        pub index: SignID => "SignID",
        /// Text of the sign.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Location of the drawn sign
        pub sign: TrackedViewportSign => "TrackedViewportSign",
        /// World X coordinate.
        pub x: i32,
        /// World Y coordinate.
        pub y: i32,
        /// World Z coordinate.
        pub z: i32,
        /// placed by this company. Anyone can delete them though. `OWNER_NONE` for gray signs
        /// from old games.
        pub owner: Owner => "Owner",
    }
}

impl Sign {
    /// `Sign()`: the members' defaults, in slot `index`.
    pub(crate) const fn new(index: SignID) -> Self {
        Self {
            index,
            name: NativeVec::new(),
            sign: TrackedViewportSign::new(),
            x: 0,
            y: 0,
            z: 0,
            owner: Owner::INVALID_OWNER,
        }
    }
}

pool_record!(Sign, SignID(u16), "Sign", 16);

/// `_sign_pool`: the pool with all signs.
pub static SIGN_POOL: RecordPool<Sign> = RecordPool::new();

/// `_sign_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_sign_pool() -> *mut PoolCore {
    SIGN_POOL.core()
}

/// `delete si`, for the intro game.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_sign_delete(si: *mut Sign) {
    SignRef(si).delete();
}

/// `Sign::Iterate()`: every sign in ascending index order. A body may delete the sign it
/// visits.
pub fn iterate_signs() -> impl Iterator<Item = SignRef> {
    SIGN_POOL.iter().map(SignRef)
}

/// A live [`Sign`], read and written in place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SignRef(pub(crate) *mut Sign);

impl SignRef {
    /// `Sign::Get(index)`.
    pub fn get(index: SignID) -> Self {
        Self(SIGN_POOL.get(index))
    }

    /// `Sign::GetIfValid(index)`.
    pub fn get_if_valid(index: SignID) -> Option<Self> {
        SIGN_POOL.get_if_valid(index).map(Self)
    }

    /// `delete this`: destroy the sign, which is dead afterwards. Cleaning the pool closes
    /// no window.
    pub fn delete(self) {
        delete_rename_sign_window(self.index());
        self.free();
    }
}

impl SignRef {
    record_accessors! {
        self => self.0;
        /// The sign's slot.
        @public get index: SignID;
        /// Where the sign stands.
        @public both x, set_x: i32;
        /// Where the sign stands.
        @public both y, set_y: i32;
        /// Where the sign stands.
        @public both z, set_z: i32;
        /// The company that placed it, or another owner.
        @public both owner, set_owner: Owner;
        both sign, set_sign: TrackedViewportSign;
    }
}

#[expect(unsafe_code, reason = "field-sized access to a live sign")]
impl SignRef {
    /// `name`, until it is assigned or the sign deleted.
    #[must_use]
    pub fn name(self) -> ByteSpan {
        // SAFETY: The live record's name; the borrow ends with the call.
        ByteSpan::of(unsafe { (*self.0).name.as_slice() })
    }
    /// `name = value`, whose bytes may be the name's own.
    pub(crate) fn set_name(self, value: ByteSpan) {
        // SAFETY: The live record's name; the command's span is readable for the call.
        unsafe { owned_bytes::assign(&raw mut (*self.0).name, value) };
    }
    /// `name = std::move(value)`.
    pub(crate) fn take_name(self, value: Vec<u8>) {
        // SAFETY: The live record's name, whose old bytes the assignment frees.
        unsafe { (*self.0).name = NativeVec::from_vec(value) };
    }
    /// `PoolItem::operator delete`, after the destructor's body.
    fn free(self) {
        // SAFETY: The module's contract: a live item of the pool, not read after.
        unsafe { SIGN_POOL.delete(self.0) };
    }
}

/// The production pool in a test.
#[cfg(any(test, feature = "test-kit"))]
pub mod fixture {
    use super::{SIGN_POOL, Sign, SignRef};
    use crate::pool::RecordPool;
    use crate::signs_type::SignID;

    /// The tested pool's signs, which are deleted when this is dropped.
    #[derive(Debug)]
    pub struct TestSigns(&'static RecordPool<Sign>);

    impl TestSigns {
        /// The production pool, which holds no sign.
        ///
        /// # Panics
        /// It holds one.
        #[must_use]
        pub fn new() -> Self {
            assert_eq!(SIGN_POOL.num_items(), 0);
            Self(&SIGN_POOL)
        }

        /// A new sign in slot `index`, changed by `edit`.
        ///
        /// # Panics
        /// The slot is taken.
        pub fn add_at(&self, index: u16, edit: impl FnOnce(&mut Sign)) -> SignRef {
            SignRef(
                self.0
                    .allocate_at(SignID::from_base(index), |index| {
                        let mut si = Sign::new(index);
                        edit(&mut si);
                        si
                    })
                    .expect("a free slot"),
            )
        }
    }

    impl Default for TestSigns {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Drop for TestSigns {
        fn drop(&mut self) {
            self.0.clean();
        }
    }
}
