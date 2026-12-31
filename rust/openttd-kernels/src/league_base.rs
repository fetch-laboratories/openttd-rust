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
use crate::pool::{PoolCore, RecordPool, pool_record};
use crate::raw_field::{read_field, record_accessors};
use crate::services::ByteSpan;
use crate::strings_type::{EncodedStr, EncodedString};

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

pool_record!(
    LeagueTableElement,
    LeagueTableElementID(u16),
    "LeagueTableElement",
    64
);

pool_record!(LeagueTable, LeagueTableID(u8), "LeagueTable", 4);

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

/// `_league_table_pool.GetNumItems()`: how many league tables there are.
#[must_use]
pub fn get_num_league_tables() -> usize {
    LEAGUE_TABLE_POOL.num_items()
}

/// A live [`LeagueTable`] that a walk of the pool has reached, for the windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeagueTableRef(*mut LeagueTable);

impl LeagueTableRef {
    /// `lt->index`.
    #[must_use]
    pub fn index(self) -> LeagueTableID {
        league_table_index(self.0)
    }

    /// `LeagueTable::GetIfValid(index)`.
    #[must_use]
    pub fn get_if_valid(index: LeagueTableID) -> Option<Self> {
        LEAGUE_TABLE_POOL.get_if_valid(index).map(Self)
    }

    /// `lt->title`: a copy, still encoded, for a window that decodes it each time it shows it.
    #[expect(unsafe_code, reason = "copies one member of a live record")]
    #[must_use]
    pub fn encoded_title(self) -> EncodedString {
        // SAFETY: The pool's contract: the record is live.
        EncodedString::from_native(unsafe { &(*self.0).title }.as_slice())
    }

    /// `lt->header.GetDecodedString()`, or none if `lt->header.empty()`.
    #[expect(unsafe_code, reason = "borrows one member of a live record")]
    #[must_use]
    pub fn header(self) -> Option<Vec<u8>> {
        // SAFETY: As in `title`.
        decoded_unless_empty(unsafe { &(*self.0).header }.as_slice())
    }

    /// `lt->footer.GetDecodedString()`, or none if `lt->footer.empty()`.
    #[expect(unsafe_code, reason = "borrows one member of a live record")]
    #[must_use]
    pub fn footer(self) -> Option<Vec<u8>> {
        // SAFETY: As in `title`.
        decoded_unless_empty(unsafe { &(*self.0).footer }.as_slice())
    }

    /// `lt->title.GetDecodedString()`.
    #[expect(unsafe_code, reason = "borrows one member of a live record")]
    #[must_use]
    pub fn title(self) -> Vec<u8> {
        // SAFETY: The pool's contract: the record is live. Decoding a text deletes and changes no
        // table, and the borrow ends with it.
        EncodedStr(unsafe { &(*self.0).title }.as_slice()).get_decoded_string()
    }
}

/// The decoded text, or none if the encoded one is empty.
fn decoded_unless_empty(text: &[u8]) -> Option<Vec<u8>> {
    (!text.is_empty()).then(|| EncodedStr(text).get_decoded_string())
}

/// `_league_table_pool.Iterate()`: each league table.
pub fn iterate_league_tables() -> impl Iterator<Item = LeagueTableRef> {
    LEAGUE_TABLE_POOL.iter().map(LeagueTableRef)
}

/// The league table with a number, if `_league_table_pool.IsValidID(index)`. A number that no
/// `LeagueTableID` has is none of the pool's.
#[must_use]
pub fn league_table_with_number(index: i32) -> Option<LeagueTableID> {
    let index = LeagueTableID::from_base(u8::try_from(index).ok()?);
    LEAGUE_TABLE_POOL.get_if_valid(index).map(|_| index)
}

/// `LeagueTableElement::Iterate()`: every element in ascending index order.
pub fn iterate_league_table_elements() -> impl Iterator<Item = LeagueTableElementRef> {
    LEAGUE_TABLE_ELEMENT_POOL.iter().map(LeagueTableElementRef)
}

/// A live [`LeagueTableElement`], read and written in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeagueTableElementRef(pub(crate) *mut LeagueTableElement);

impl LeagueTableElementRef {
    /// `LeagueTableElement::GetIfValid(index)`.
    #[must_use]
    pub fn get_if_valid(index: LeagueTableElementID) -> Option<Self> {
        LEAGUE_TABLE_ELEMENT_POOL.get_if_valid(index).map(Self)
    }
}

impl LeagueTableElementRef {
    record_accessors! {
        self => self.0;
        /// The element's slot.
        @public get index: LeagueTableElementID;
        /// Id of the table which this element belongs to.
        @public get table: LeagueTableID;
        /// Value that determines ordering of elements in the table (higher=better).
        @public both rating, set_rating: i64;
        /// Company Id to show the colour blob for or `CompanyID::Invalid()`.
        @public both company, set_company: CompanyID;
        /// What opens when element is clicked.
        @public both link, set_link: Link;
    }
}

#[expect(
    unsafe_code,
    reason = "field-sized access to a live league table element"
)]
impl LeagueTableElementRef {
    /// `text.GetDecodedString()`.
    #[must_use]
    pub fn text(self) -> Vec<u8> {
        // SAFETY: The module's contract: the record is live. Decoding a text deletes and changes
        // no element, and the borrow ends with it.
        EncodedStr(unsafe { &(*self.0).text }.as_slice()).get_decoded_string()
    }
    /// `score.GetDecodedString()`.
    #[must_use]
    pub fn score(self) -> Vec<u8> {
        // SAFETY: As in `text`.
        EncodedStr(unsafe { &(*self.0).score }.as_slice()).get_decoded_string()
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
