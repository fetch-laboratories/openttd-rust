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
use crate::pool::{PoolCore, RecordPool, pool_record};
use crate::raw_field::record_accessors;
use crate::source_type::Source;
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
    pub(crate) fn new(index: SubsidyID) -> Self {
        Self {
            index,
            cargo_type: CargoType::INVALID_CARGO,
            remaining: 0,
            awarded: CompanyID::Invalid,
            src: Source::default(),
            dst: Source::default(),
        }
    }

    /// Shared predicate of `Subsidy::IsAwarded`: tests whether `awarded` names a company.
    pub(crate) fn is_awarded_company(awarded: CompanyID) -> bool {
        awarded != CompanyID::Invalid
    }

    /// `Subsidy::IsAwarded`: tests whether this subsidy has been awarded to someone.
    pub(crate) fn is_awarded(&self) -> bool {
        Self::is_awarded_company(self.awarded)
    }
}

pool_record!(Subsidy, SubsidyID(u16), "Subsidy", 1);

/// `_subsidy_pool`: pool for the subsidies.
pub(crate) static SUBSIDY_POOL: RecordPool<Subsidy> = RecordPool::new();

/// `_subsidy_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_subsidy_pool() -> *mut PoolCore {
    SUBSIDY_POOL.core()
}

/// `Subsidy::Iterate()`: every subsidy in ascending index order.
pub fn iterate_subsidies() -> impl Iterator<Item = SubsidyRef> {
    SUBSIDY_POOL.iter().map(SubsidyRef)
}

/// A live [`Subsidy`], read in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubsidyRef(pub(crate) *mut Subsidy);

impl SubsidyRef {
    record_accessors! {
        self => self.0;
        /// Cargo type involved in this subsidy, `INVALID_CARGO` for invalid subsidy.
        @public get cargo_type: CargoType;
        /// Remaining months when this subsidy is valid.
        @public get remaining: u16;
        /// Subsidy is awarded to this company; `CompanyID::Invalid` if not awarded.
        @public get awarded: CompanyID;
        /// Source of subsidised path.
        @public get src: Source;
        /// Destination of subsidised path.
        @public get dst: Source;
    }

    /// `Subsidy::IsAwarded`: tests whether this subsidy has been awarded to someone.
    #[must_use]
    pub fn is_awarded(self) -> bool {
        Subsidy::is_awarded_company(self.awarded())
    }
}

#[cfg(test)]
pub(crate) mod fixture {
    use super::{SUBSIDY_POOL, Subsidy, SubsidyID};
    use crate::pool::RecordPool;

    /// The production pool's subsidies, which are cleaned when this is dropped.
    pub(crate) struct TestSubsidies(&'static RecordPool<Subsidy>);

    impl TestSubsidies {
        /// The production pool, which holds no subsidy.
        pub(crate) fn new() -> Self {
            assert_eq!(SUBSIDY_POOL.num_items(), 0);
            Self(&SUBSIDY_POOL)
        }

        /// A new subsidy in slot `index`, changed by `edit`.
        pub(crate) fn add_at(&self, index: u16, edit: impl FnOnce(&mut Subsidy)) -> *mut Subsidy {
            self.0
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
            self.0.clean();
        }
    }
}
