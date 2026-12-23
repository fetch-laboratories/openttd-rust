/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `subsidy_base.h`: subsidy base class. The subsidy pool's items are the [`Subsidy`] records
//! themselves; no C++ shell exists, and the generated declaration is C++'s `Subsidy`, which C++
//! reads in place through a view of the pool.
//!
//! The original declares each constant `uint`. Each Rust width is the width of the value it
//! initialises or is compared with, so every use keeps the original's result.
//!
//! Contract: every access runs with the game-state mutex held. A subsidy is live from the lookup
//! or allocation that returns it until its deletion. News, events and deletion can revisit the
//! pool, so no reference to a record spans one.
#![deny(unsafe_code)]

use crate::cargo_type::CargoType;
use crate::company_type::CompanyID;
use crate::pool::{PoolCore, PoolId, PoolRecord, RecordPool};
use crate::source_type::{Source, SourceID, SourceType};
use crate::subsidy_type::SubsidyID;

/// Duration of subsidy offer
pub const SUBSIDY_OFFER_MONTHS: u16 = 12;
/// Min. population of towns for subsidised pax route
pub const SUBSIDY_PAX_MIN_POPULATION: u32 = 400;
/// Min. population of destination town for cargo route
pub const SUBSIDY_CARGO_MIN_POPULATION: u32 = 900;
/// Subsidy will be created only for towns/industries with less % transported
pub const SUBSIDY_MAX_PCT_TRANSPORTED: u8 = 42;
/// Max. length of subsidised route (`DistanceManhattan`)
pub const SUBSIDY_MAX_DISTANCE: u32 = 70;
/// Extent of a tile area around town center when scanning for town cargo acceptance and
/// production (6 ~= min catchment + min station / 2)
pub const SUBSIDY_TOWN_CARGO_RADIUS: i32 = 6;

crate::abi::shared_records! {
    fn abi_record;
    /// Struct about subsidies, offered and awarded
    #[derive(Clone, Copy)]
    "Subsidy" ["subsidy_base"] => pub struct Subsidy {
        /// `PoolItem::index`: the subsidy's slot.
        pub index: SubsidyID => "SubsidyID",
        /// Cargo type involved in this subsidy, `INVALID_CARGO` for invalid subsidy
        pub cargo_type: CargoType,
        /// Remaining months when this subsidy is valid
        pub remaining: u16,
        /// Subsidy is awarded to this company; `CompanyID::Invalid()` if it's not awarded to anyone
        pub awarded: CompanyID => "CompanyID",
        /// Source of subsidised path
        pub src: Source => "Source",
        /// Destination of subsidised path
        pub dst: Source => "Source",
    }
}

impl Subsidy {
    /// `Subsidy()`: the members' defaults, in slot `index`.
    pub(crate) const fn new(index: SubsidyID) -> Self {
        const SOURCE: Source = Source {
            id: SourceID::from_base(0),
            r#type: SourceType::Industry,
        };
        Self {
            index,
            cargo_type: CargoType::INVALID_CARGO,
            remaining: 0,
            awarded: CompanyID::Invalid,
            src: SOURCE,
            dst: SOURCE,
        }
    }

    /// `Subsidy::IsAwarded`: tests whether this subsidy has been awarded to someone.
    pub(crate) fn is_awarded(&self) -> bool {
        self.awarded != CompanyID::Invalid
    }
}

impl PoolRecord for Subsidy {
    type Index = SubsidyID;
    const NAME: &'static str = "Subsidy";
    const MAX_SIZE: usize = SubsidyID::End.base() as usize;
    const GROWTH_STEP: usize = 1;

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
    )]
    fn id(index: usize) -> SubsidyID {
        SubsidyID::from_base(index as u16)
    }

    #[expect(unsafe_code, reason = "the address of the pool item's field")]
    fn index_address(item: *mut Self) -> *mut SubsidyID {
        // SAFETY: The pool passes the address of an item; no reference is formed.
        unsafe { &raw mut (*item).index }
    }
}

impl PoolId for SubsidyID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

/// `_subsidy_pool`: pool for the subsidies.
pub(crate) static SUBSIDY_POOL: RecordPool<Subsidy> = RecordPool::new();

/// `_subsidy_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_subsidy_pool() -> *mut PoolCore {
    SUBSIDY_POOL.core()
}

/// `delete s`, for the conversion of old subsidies in `AfterLoadGame`.
///
/// # Safety
/// `s` is a live item of the pool, not read after, and no reference to it is held.
#[expect(unsafe_code, reason = "an export that destroys a pool item")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_subsidy_delete(s: *mut Subsidy) {
    // SAFETY: The caller's contract.
    unsafe { SUBSIDY_POOL.delete(s) };
}

#[cfg(test)]
pub(crate) mod fixture {
    use super::{SUBSIDY_POOL, Subsidy, SubsidyID};

    /// The production pool's subsidies, which are cleaned when this is dropped. Its user holds
    /// `GLOBAL_LOCK`.
    pub(crate) struct TestSubsidies(());

    impl TestSubsidies {
        /// The production pool, which holds no subsidy.
        pub(crate) fn new() -> Self {
            assert_eq!(SUBSIDY_POOL.num_items(), 0);
            Self(())
        }

        /// A new subsidy in slot `index`, changed by `edit`.
        #[expect(clippy::unused_self, reason = "the pool is cleaned when `self` drops")]
        pub(crate) fn add_at(&self, index: u16, edit: impl FnOnce(&mut Subsidy)) -> *mut Subsidy {
            SUBSIDY_POOL
                .allocate_at(SubsidyID::from_base(index), |index| {
                    let mut s = Subsidy::new(index);
                    edit(&mut s);
                    s
                })
                .unwrap()
        }
    }

    impl Drop for TestSubsidies {
        fn drop(&mut self) {
            SUBSIDY_POOL.clean();
        }
    }
}
