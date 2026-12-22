/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `signs_base.h`: base class for signs, with `Sign::~Sign` of `signs.cpp`. The sign pool's
//! items are the [`Sign`] records themselves; no C++ shell exists, and the generated
//! declaration is C++'s `Sign`, which C++ reads in place through a view of the pool. C++'s
//! drawing (phase 5) alone writes `sign`, through `TrackedViewportSign`'s own methods.
//!
//! Contract: every access runs with the game-state mutex held. A [`SignRef`] is live from the
//! lookup or allocation that returns it until its deletion, and each access is one field-sized
//! load or store, or the name's assignment, that leaves no reference.
#![deny(unsafe_code)]

use crate::company_type::Owner;
use crate::industrytype::NativeVec;
use crate::owned_bytes;
use crate::pool::{PoolCore, PoolId, PoolRecord, RecordPool};
use crate::raw_field::{read_field, write_field};
use crate::services::ByteSpan;
use crate::signs_type::SignID;
use crate::viewport_type::TrackedViewportSign;

crate::abi::shared_records! {
    fn abi_record;
    /// `Sign`: a sign on the map.
    #[expect(
        clippy::struct_field_names,
        reason = "`Sign::sign` keeps the original member's name, which C++ reads"
    )]
    "Sign" ["signs_base"] => pub struct Sign {
        /// `PoolItem::index`: the sign's slot.
        pub index: SignID => "SignID",
        /// Text of the sign.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Location of the drawn sign, which only C++ writes.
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
            sign: TrackedViewportSign {
                center: 0,
                top: 0,
                width_normal: 0,
                width_small: 0,
                kdtree_valid: false,
            },
            x: 0,
            y: 0,
            z: 0,
            owner: Owner::INVALID_OWNER,
        }
    }
}

impl PoolRecord for Sign {
    type Index = SignID;
    const NAME: &'static str = "Sign";
    const MAX_SIZE: usize = SignID::End.base() as usize;
    const GROWTH_STEP: usize = 16;

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
    )]
    fn id(index: usize) -> SignID {
        SignID::from_base(index as u16)
    }

    #[expect(unsafe_code, reason = "the address of the pool item's field")]
    fn index_address(item: *mut Self) -> *mut SignID {
        // SAFETY: The pool passes the address of an item; no reference is formed.
        unsafe { &raw mut (*item).index }
    }
}

impl PoolId for SignID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

/// `_sign_pool`: the pool with all signs.
pub(crate) static SIGN_POOL: RecordPool<Sign> = RecordPool::new();

/// `_sign_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_sign_pool() -> *mut PoolCore {
    SIGN_POOL.core()
}

/// `new (index) Sign()`, for the old savegame loader, whose indices are below the pool's
/// limit and used once in a cleaned pool.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_sign_new(index: SignID) -> *mut Sign {
    SIGN_POOL
        .allocate_at(index, Sign::new)
        .expect("the old loader's index is a free slot below the pool's limit")
}

/// `delete si`, for the old savegame loader and the intro game.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_sign_delete(si: *mut Sign, s: &crate::signs_cmd::Services) {
    SignRef(si).delete(s);
}

/// `Sign::Iterate()`: every sign in ascending index order. A body may delete the sign it
/// visits.
pub(crate) fn iterate_signs() -> impl Iterator<Item = SignRef> {
    SIGN_POOL.iter().map(SignRef)
}

/// A live [`Sign`], read and written in place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct SignRef(pub(crate) *mut Sign);

impl SignRef {
    /// `Sign::Get(index)`.
    pub(crate) fn get(index: SignID) -> Self {
        Self(SIGN_POOL.get(index))
    }

    /// `Sign::GetIfValid(index)`.
    pub(crate) fn get_if_valid(index: SignID) -> Option<Self> {
        SIGN_POOL.get_if_valid(index).map(Self)
    }

    /// `delete this`: destroy the sign, which is dead afterwards. Cleaning the pool calls no
    /// window.
    pub(crate) fn delete(self, s: &crate::signs_cmd::Services) {
        (s.delete_rename_sign_window)(self.index());
        self.free();
    }
}

#[expect(unsafe_code, reason = "field-sized access to a live sign")]
impl SignRef {
    /// `index`.
    pub(crate) fn index(self) -> SignID {
        read_field!(self.0, index)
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
    /// `sign.kdtree_valid`.
    pub(crate) fn kdtree_valid(self) -> bool {
        read_field!(self.0, sign.kdtree_valid)
    }
    /// `x`.
    pub(crate) fn x(self) -> i32 {
        read_field!(self.0, x)
    }
    /// `x = value`.
    pub(crate) fn set_x(self, value: i32) {
        write_field!(self.0, x, value);
    }
    /// `y`.
    pub(crate) fn y(self) -> i32 {
        read_field!(self.0, y)
    }
    /// `y = value`.
    pub(crate) fn set_y(self, value: i32) {
        write_field!(self.0, y, value);
    }
    /// `z = value`.
    pub(crate) fn set_z(self, value: i32) {
        write_field!(self.0, z, value);
    }
    /// `owner`.
    pub(crate) fn owner(self) -> Owner {
        read_field!(self.0, owner)
    }
    /// `owner = value`.
    pub(crate) fn set_owner(self, value: Owner) {
        write_field!(self.0, owner, value);
    }
    /// `PoolItem::operator delete`, after the destructor's body.
    fn free(self) {
        // SAFETY: The module's contract: a live item of the pool, not read after.
        unsafe { SIGN_POOL.delete(self.0) };
    }
}

/// The production pool in a test, which holds the lock of the process-wide state.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{SIGN_POOL, Sign, SignRef};
    use crate::pool::RecordPool;
    use crate::signs_type::SignID;

    /// The tested pool's signs, which are deleted when this is dropped.
    pub(crate) struct TestSigns(&'static RecordPool<Sign>);

    impl TestSigns {
        /// The production pool, which holds no sign.
        pub(crate) fn new() -> Self {
            assert_eq!(SIGN_POOL.num_items(), 0);
            Self(&SIGN_POOL)
        }

        /// A new sign in slot `index`, changed by `edit`.
        pub(crate) fn add_at(&self, index: u16, edit: impl FnOnce(&mut Sign)) -> SignRef {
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

    impl Drop for TestSigns {
        fn drop(&mut self) {
            self.0.clean();
        }
    }
}
