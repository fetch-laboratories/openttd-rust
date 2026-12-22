/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `league_base.h`: league table base class. The items of the two pools are the
//! [`LeagueTable`] and [`LeagueTableElement`] records themselves; no C++ shell exists, and the
//! generated declarations are C++'s types of those names, which C++ reads in place through a
//! view of each pool.
//!
//! Contract: every access runs with the game-state mutex held. A [`LeagueTableElementRef`] is live from the
//! lookup or allocation that returns it until its deletion, and each access is one field-sized
//! load or store, or a text's assignment, that leaves no reference.
#![deny(unsafe_code)]

use crate::company_type::CompanyID;
use crate::industrytype::NativeVec;
use crate::league_type::{LeagueTableElementID, LeagueTableID, Link, LinkType};
use crate::owned_bytes;
use crate::pool::{PoolCore, PoolId, PoolRecord, RecordPool};
use crate::raw_field::{read_field, write_field};
use crate::services::ByteSpan;

crate::abi::shared_records! {
    fn abi_record;
    /// Struct about league table elements.
    /// Each `LeagueTable` is composed of one or more elements. Elements are sorted by their
    /// rating (higher=better).
    "LeagueTableElement" ["league_base"] => pub struct LeagueTableElement {
        /// `PoolItem::index`: the element's slot.
        pub index: LeagueTableElementID => "LeagueTableElementID",
        /// Id of the table which this element belongs to
        pub table: LeagueTableID => "LeagueTableID",
        /// Value that determines ordering of elements in the table (higher=better)
        pub rating: i64,
        /// Company Id to show the colour blob for or `CompanyID::Invalid()`
        pub company: CompanyID => "CompanyID",
        /// Text of the element
        pub text: NativeVec<u8> => "RustEncodedText",
        /// String representation of the score associated with the element
        pub score: NativeVec<u8> => "RustEncodedText",
        /// What opens when element is clicked
        pub link: Link => "Link",
    }
    /// Struct about custom league tables
    "LeagueTable" ["league_base"] => pub struct LeagueTable {
        /// `PoolItem::index`: the table's slot.
        pub index: LeagueTableID => "LeagueTableID",
        /// Title of the table
        pub title: NativeVec<u8> => "RustEncodedText",
        /// Text to show above the table
        pub header: NativeVec<u8> => "RustEncodedText",
        /// Text to show below the table
        pub footer: NativeVec<u8> => "RustEncodedText",
    }
}

impl LeagueTableElement {
    /// `LeagueTableElement()`: the members' defaults, in slot `index`.
    pub(crate) const fn new(index: LeagueTableElementID) -> Self {
        Self {
            index,
            table: LeagueTableID::Invalid,
            rating: 0,
            company: CompanyID::Invalid,
            text: NativeVec::new(),
            score: NativeVec::new(),
            link: Link {
                r#type: LinkType::LT_NONE,
                target: 0,
            },
        }
    }
}

impl LeagueTable {
    /// `LeagueTable()`: the members' defaults, in slot `index`.
    pub(crate) const fn new(index: LeagueTableID) -> Self {
        Self {
            index,
            title: NativeVec::new(),
            header: NativeVec::new(),
            footer: NativeVec::new(),
        }
    }
}

impl PoolRecord for LeagueTableElement {
    type Index = LeagueTableElementID;
    const NAME: &'static str = "LeagueTableElement";
    const MAX_SIZE: usize = LeagueTableElementID::End.base() as usize;
    const GROWTH_STEP: usize = 64;

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
    )]
    fn id(index: usize) -> LeagueTableElementID {
        LeagueTableElementID::from_base(index as u16)
    }

    #[expect(unsafe_code, reason = "the address of the pool item's field")]
    fn index_address(item: *mut Self) -> *mut LeagueTableElementID {
        // SAFETY: The pool passes the address of an item; no reference is formed.
        unsafe { &raw mut (*item).index }
    }
}

impl PoolId for LeagueTableElementID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

impl PoolRecord for LeagueTable {
    type Index = LeagueTableID;
    const NAME: &'static str = "LeagueTable";
    const MAX_SIZE: usize = LeagueTableID::End.base() as usize;
    const GROWTH_STEP: usize = 4;

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
    )]
    fn id(index: usize) -> LeagueTableID {
        LeagueTableID::from_base(index as u8)
    }

    #[expect(unsafe_code, reason = "the address of the pool item's field")]
    fn index_address(item: *mut Self) -> *mut LeagueTableID {
        // SAFETY: The pool passes the address of an item; no reference is formed.
        unsafe { &raw mut (*item).index }
    }
}

impl PoolId for LeagueTableID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

/// `_league_table_element_pool`: the pool with all league table elements.
pub(crate) static LEAGUE_TABLE_ELEMENT_POOL: RecordPool<LeagueTableElement> = RecordPool::new();

/// `_league_table_element_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_league_table_element_pool() -> *mut PoolCore {
    LEAGUE_TABLE_ELEMENT_POOL.core()
}

/// `_league_table_pool`: the pool with all league tables.
pub(crate) static LEAGUE_TABLE_POOL: RecordPool<LeagueTable> = RecordPool::new();

/// `_league_table_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_league_table_pool() -> *mut PoolCore {
    LEAGUE_TABLE_POOL.core()
}

/// A live [`LeagueTableElement`], read and written in place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct LeagueTableElementRef(pub(crate) *mut LeagueTableElement);

impl LeagueTableElementRef {
    /// `LeagueTableElement::GetIfValid(index)`.
    pub(crate) fn get_if_valid(index: LeagueTableElementID) -> Option<Self> {
        LEAGUE_TABLE_ELEMENT_POOL.get_if_valid(index).map(Self)
    }
}

#[expect(
    unsafe_code,
    reason = "field-sized access to a live league table element"
)]
impl LeagueTableElementRef {
    /// `index`.
    pub(crate) fn index(self) -> LeagueTableElementID {
        read_field!(self.0, index)
    }
    /// `table`.
    pub(crate) fn table(self) -> LeagueTableID {
        read_field!(self.0, table)
    }
    /// `rating = value`.
    pub(crate) fn set_rating(self, value: i64) {
        write_field!(self.0, rating, value);
    }
    /// `company = value`.
    pub(crate) fn set_company(self, value: CompanyID) {
        write_field!(self.0, company, value);
    }
    /// `text = value`, whose bytes may be the text's own.
    pub(crate) fn set_text(self, value: ByteSpan) {
        // SAFETY: The live record's text; the command's span is readable for the call.
        unsafe { owned_bytes::assign(&raw mut (*self.0).text, value) };
    }
    /// `score = value`, whose bytes may be the text's own.
    pub(crate) fn set_score(self, value: ByteSpan) {
        // SAFETY: The live record's text; the command's span is readable for the call.
        unsafe { owned_bytes::assign(&raw mut (*self.0).score, value) };
    }
    /// `link = value`.
    pub(crate) fn set_link(self, value: Link) {
        write_field!(self.0, link, value);
    }
    /// `delete this`: the record is dead afterwards.
    pub(crate) fn delete(self) {
        // SAFETY: The module's contract: a live item of the pool, not read after.
        unsafe { LEAGUE_TABLE_ELEMENT_POOL.delete(self.0) };
    }
}

/// The `index` of a live [`LeagueTable`].
#[expect(unsafe_code, reason = "a field-sized load of a live league table")]
pub(crate) fn league_table_index(lt: *mut LeagueTable) -> LeagueTableID {
    read_field!(lt, index)
}
