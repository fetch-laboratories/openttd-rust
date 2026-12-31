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
use crate::pool::{PoolCore, RecordPool, pool_record};
use crate::raw_field::record_accessors;
use crate::services::ByteSpan;
use crate::strings_type::EncodedStr;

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

pool_record!(Goal, GoalID(u16), "Goal", 64);

/// `_goal_pool`: the pool with all goals.
pub(crate) static GOAL_POOL: RecordPool<Goal> = RecordPool::new();

/// `_goal_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_goal_pool() -> *mut PoolCore {
    GOAL_POOL.core()
}

/// `_goal_pool.GetNumItems()`: how many goals there are.
#[must_use]
pub fn num_goals() -> usize {
    GOAL_POOL.num_items()
}

/// `Goal::Iterate()`: every goal in ascending index order. A body may delete the goal it visits.
pub fn iterate_goals() -> impl Iterator<Item = GoalRef> {
    GOAL_POOL.iter().map(GoalRef)
}

/// A live [`Goal`], read and written in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoalRef(pub(crate) *mut Goal);

impl GoalRef {
    /// `Goal::GetIfValid(index)`.
    pub(crate) fn get_if_valid(index: GoalID) -> Option<Self> {
        GOAL_POOL.get_if_valid(index).map(Self)
    }

    /// `Goal::Get(index)` of a `size_t` index, which the pool's assertion tests in full.
    pub(crate) fn get(index: usize) -> Self {
        Self(GOAL_POOL.get_at(index))
    }

    /// `Goal::Get(index)` of the goal that an element of a story page names, which is none if the
    /// goal was deleted since. The pool's assertion on its extent holds as in the original.
    #[must_use]
    pub fn get_nullable(index: GoalID) -> Option<Self> {
        let goal = GOAL_POOL.get_at(index.base().into());
        (!goal.is_null()).then_some(Self(goal))
    }
}

impl GoalRef {
    record_accessors! {
        self => self.0;
        get index: GoalID;
        /// Goal is for a specific company; `CompanyID::Invalid()` if it is global.
        @public get company: CompanyID;
        /// Type of the goal.
        @public both r#type, set_type: GoalType;
        /// Index of type.
        @public both dst, set_dst: GoalTypeID;
        /// Is the goal completed or not?
        @public both completed, set_completed: bool;
    }
}

#[expect(unsafe_code, reason = "field-sized access to a live goal")]
impl GoalRef {
    /// `text.GetDecodedString()`.
    #[must_use]
    pub fn text(self) -> Vec<u8> {
        // SAFETY: The module's contract: the record is live. Decoding a text deletes and changes
        // no goal, and the borrow ends with it.
        EncodedStr(unsafe { &(*self.0).text }.as_slice()).get_decoded_string()
    }
    /// `progress.GetDecodedString()`, or none if `progress.empty()`.
    #[must_use]
    pub fn progress(self) -> Option<Vec<u8>> {
        // SAFETY: As in `text`.
        let progress = unsafe { &(*self.0).progress }.as_slice();
        (!progress.is_empty()).then(|| EncodedStr(progress).get_decoded_string())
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
    /// `delete this`: the record is dead afterwards.
    pub(crate) fn delete(self) {
        // SAFETY: The module's contract: a live item of the pool, not read after.
        unsafe { GOAL_POOL.delete(self.0) };
    }
}
