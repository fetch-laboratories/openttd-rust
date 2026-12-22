/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `goal_base.h`: goal base class. The goal pool's items are the [`Goal`] records themselves;
//! no C++ shell exists, and the generated declaration is C++'s `Goal`, which C++ reads in
//! place through a view of the pool.
//!
//! Contract: every access runs with the game-state mutex held. A [`GoalRef`] is live from the
//! lookup or allocation that returns it until its deletion, and each access is one field-sized
//! load or store, or a text's assignment, that leaves no reference.
#![deny(unsafe_code)]

use crate::company_type::CompanyID;
use crate::goal_type::{GoalID, GoalType, GoalTypeID};
use crate::industrytype::NativeVec;
use crate::owned_bytes;
use crate::pool::{PoolCore, PoolId, PoolRecord, RecordPool};
use crate::raw_field::{read_field, write_field};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;

crate::abi::shared_records! {
    fn abi_record;
    /// Struct about goals, current and completed
    "Goal" ["goal_base"] => pub struct Goal {
        /// `PoolItem::index`: the goal's slot.
        pub index: GoalID => "GoalID",
        /// Goal is for a specific company; `CompanyID::Invalid()` if it is global
        pub company: CompanyID => "CompanyID",
        /// Type of the goal
        pub r#type: GoalType => "GoalType",
        /// Index of type
        pub dst: GoalTypeID,
        /// Text of the goal.
        pub text: NativeVec<u8> => "RustEncodedText",
        /// Progress text of the goal.
        pub progress: NativeVec<u8> => "RustEncodedText",
        /// Is the goal completed or not?
        pub completed: bool,
    }
}

impl Goal {
    /// `Goal()`: the members' defaults, in slot `index`.
    pub(crate) const fn new(index: GoalID) -> Self {
        Self {
            index,
            company: CompanyID::Invalid,
            r#type: GoalType::GT_NONE,
            dst: 0,
            text: NativeVec::new(),
            progress: NativeVec::new(),
            completed: false,
        }
    }
}

impl PoolRecord for Goal {
    type Index = GoalID;
    const NAME: &'static str = "Goal";
    const MAX_SIZE: usize = GoalID::End.base() as usize;
    const GROWTH_STEP: usize = 64;

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
    )]
    fn id(index: usize) -> GoalID {
        GoalID::from_base(index as u16)
    }

    #[expect(unsafe_code, reason = "the address of the pool item's field")]
    fn index_address(item: *mut Self) -> *mut GoalID {
        // SAFETY: The pool passes the address of an item; no reference is formed.
        unsafe { &raw mut (*item).index }
    }
}

impl PoolId for GoalID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

/// `_goal_pool`: the pool with all goals.
pub(crate) static GOAL_POOL: RecordPool<Goal> = RecordPool::new();

/// `_goal_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_goal_pool() -> *mut PoolCore {
    GOAL_POOL.core()
}

/// `Goal::Iterate()`: every goal in ascending index order. A body may delete the goal it visits.
pub(crate) fn iterate_goals() -> impl Iterator<Item = GoalRef> {
    GOAL_POOL.iter().map(GoalRef)
}

/// A live [`Goal`], read and written in place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct GoalRef(pub(crate) *mut Goal);

impl GoalRef {
    /// `Goal::GetIfValid(index)`.
    pub(crate) fn get_if_valid(index: GoalID) -> Option<Self> {
        GOAL_POOL.get_if_valid(index).map(Self)
    }

    /// `Goal::Get(index)` of a `size_t` index, which the pool's assertion tests in full.
    pub(crate) fn get(index: usize) -> Self {
        native_assert!(index < GOAL_POOL.pool_size());
        Self(GOAL_POOL.get(Goal::id(index)))
    }
}

#[expect(unsafe_code, reason = "field-sized access to a live goal")]
impl GoalRef {
    /// `index`.
    pub(crate) fn index(self) -> GoalID {
        read_field!(self.0, index)
    }
    /// `company`.
    pub(crate) fn company(self) -> CompanyID {
        read_field!(self.0, company)
    }
    /// `type = value`.
    pub(crate) fn set_type(self, value: GoalType) {
        write_field!(self.0, r#type, value);
    }
    /// `dst = value`.
    pub(crate) fn set_dst(self, value: GoalTypeID) {
        write_field!(self.0, dst, value);
    }
    /// `text = value`, whose bytes may be the text's own.
    pub(crate) fn set_text(self, value: ByteSpan) {
        // SAFETY: The live record's text; the command's span is readable for the call.
        unsafe { owned_bytes::assign(&raw mut (*self.0).text, value) };
    }
    /// `progress = value`, whose bytes may be the text's own.
    pub(crate) fn set_progress(self, value: ByteSpan) {
        // SAFETY: The live record's text; the command's span is readable for the call.
        unsafe { owned_bytes::assign(&raw mut (*self.0).progress, value) };
    }
    /// `completed`.
    pub(crate) fn completed(self) -> bool {
        read_field!(self.0, completed)
    }
    /// `completed = value`.
    pub(crate) fn set_completed(self, value: bool) {
        write_field!(self.0, completed, value);
    }
    /// `delete this`: the record is dead afterwards.
    pub(crate) fn delete(self) {
        // SAFETY: The module's contract: a live item of the pool, not read after.
        unsafe { GOAL_POOL.delete(self.0) };
    }
}
