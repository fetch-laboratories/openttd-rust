/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `story_base.h`: story page base class, with the `StoryPageButtonData::Validate*` and `Set*`
//! bodies and `StoryPage::~StoryPage` of `story.cpp`. The items of the two pools are the
//! [`StoryPageElement`] and [`StoryPage`] records themselves; no C++ shell exists, and the
//! generated declarations are C++'s types of those names, which C++ reads in place through a
//! view of each pool. The two sort counters are Rust's.
//!
//! Contract: every access runs with the game-state mutex held. A [`StoryPageRef`] or [`StoryPageElementRef`] is live from the
//! lookup or allocation that returns it until its deletion, and each access is one field-sized
//! load or store, or a text's assignment, that leaves no reference.
#![deny(unsafe_code)]

use crate::bitmath_func::{gb, sb};
use crate::company_type::CompanyID;
use crate::game_state::GameState;
use crate::gfx_type::Colours;
use crate::industrytype::NativeVec;
use crate::owned_bytes;
use crate::pool::{PoolCore, PoolId, PoolRecord, RecordPool};
use crate::raw_field::{read_field, write_field};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::story_type::{StoryPageElementID, StoryPageID};
use crate::timer_game_calendar::CalendarDate;
use crate::vehicle_type::VehicleType;

/// Each story page element is one of these types.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StoryPageElementType(u8);
crate::enum_type::impl_underlying!(StoryPageElementType, u8);
impl StoryPageElementType {
    /// A text element.
    pub const SPET_TEXT: Self = Self(0);
    /// An element that references a tile along with a one-line text.
    pub const SPET_LOCATION: Self = Self(1);
    /// An element that references a goal.
    pub const SPET_GOAL: Self = Self(2);
    /// A push button that triggers an immediate event.
    pub const SPET_BUTTON_PUSH: Self = Self(3);
    /// A button that allows the player to select a tile, and triggers an event with the tile.
    pub const SPET_BUTTON_TILE: Self = Self(4);
    /// A button that allows the player to select a vehicle, and triggers an event with the
    /// vehicle.
    pub const SPET_BUTTON_VEHICLE: Self = Self(5);
}

/// Flags available for buttons
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StoryPageButtonFlags(u8);
crate::enum_type::impl_underlying!(StoryPageButtonFlags, u8);
impl StoryPageButtonFlags {
    /// `SPBF_FLOAT_LEFT`.
    pub const SPBF_FLOAT_LEFT: Self = Self(1 << 0);
    /// `SPBF_FLOAT_RIGHT`.
    pub const SPBF_FLOAT_RIGHT: Self = Self(1 << 1);
}

/// Mouse cursors usable by story page buttons.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StoryPageButtonCursor(u8);
crate::enum_type::impl_underlying!(StoryPageButtonCursor, u8);
impl StoryPageButtonCursor {
    /// `SPBC_END`.
    pub const SPBC_END: Self = Self(55);
}

/// `IsValidStoryPageButtonCursor`: checks if a `StoryPageButtonCursor` value is valid.
pub(crate) fn is_valid_story_page_button_cursor(cursor: StoryPageButtonCursor) -> bool {
    cursor < StoryPageButtonCursor::SPBC_END
}

/// Helper to construct packed "id" values for button-type `StoryPageElement`
#[derive(Clone, Copy)]
pub struct StoryPageButtonData {
    /// `referenced_id`.
    pub referenced_id: u32,
}
impl StoryPageButtonData {
    /// `StoryPageButtonData::SetColour`: set the button background colour.
    pub(crate) fn set_colour(&mut self, button_colour: Colours) {
        native_assert!(button_colour < Colours::COLOUR_END);
        sb(
            &mut self.referenced_id,
            0,
            8,
            u32::from(button_colour.to_underlying()),
        );
    }

    /// `StoryPageButtonData::SetFlags`.
    pub(crate) fn set_flags(&mut self, flags: StoryPageButtonFlags) {
        sb(
            &mut self.referenced_id,
            24,
            8,
            u32::from(flags.to_underlying()),
        );
    }

    /// `StoryPageButtonData::SetCursor`: set the mouse cursor used while waiting for input
    /// for the button.
    pub(crate) fn set_cursor(&mut self, cursor: StoryPageButtonCursor) {
        native_assert!(cursor < StoryPageButtonCursor::SPBC_END);
        sb(
            &mut self.referenced_id,
            8,
            8,
            u32::from(cursor.to_underlying()),
        );
    }

    /// `StoryPageButtonData::SetVehicleType`: set the type of vehicles that are accepted by
    /// the button.
    pub(crate) fn set_vehicle_type(&mut self, vehtype: VehicleType) {
        native_assert!(
            vehtype == VehicleType::VEH_INVALID || vehtype < VehicleType::VEH_COMPANY_END
        );
        sb(
            &mut self.referenced_id,
            16,
            8,
            u32::from(vehtype.to_underlying()),
        );
    }

    /// Verify that the data stored a valid Colour value
    #[must_use]
    pub fn validate_colour(self) -> bool {
        gb(self.referenced_id, 0, 8) < u32::from(Colours::COLOUR_END.to_underlying())
    }

    /// `ValidateFlags`.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "`uint8_t flags = GB(this->referenced_id, 24, 8)` in `StoryPageButtonData::ValidateFlags`"
    )]
    #[must_use]
    pub fn validate_flags(self) -> bool {
        let flags = gb(self.referenced_id, 24, 8) as u8;
        /* Don't allow float left and right together */
        if (flags & StoryPageButtonFlags::SPBF_FLOAT_LEFT.0) != 0
            && (flags & StoryPageButtonFlags::SPBF_FLOAT_RIGHT.0) != 0
        {
            return false;
        }
        /* Don't allow undefined flags */
        if flags
            & !(StoryPageButtonFlags::SPBF_FLOAT_LEFT.0 | StoryPageButtonFlags::SPBF_FLOAT_RIGHT.0)
            != 0
        {
            return false;
        }
        true
    }

    /// Verify that the data stores a valid `StoryPageButtonCursor` value
    #[must_use]
    pub fn validate_cursor(self) -> bool {
        gb(self.referenced_id, 8, 8) < u32::from(StoryPageButtonCursor::SPBC_END.0)
    }

    /// Verity that the data stored a valid `VehicleType` value
    #[allow(
        clippy::cast_possible_truncation,
        reason = "`uint8_t vehtype = GB(this->referenced_id, 16, 8)` in `StoryPageButtonData::ValidateVehicleType`"
    )]
    #[must_use]
    pub fn validate_vehicle_type(self) -> bool {
        let vehtype = gb(self.referenced_id, 16, 8) as u8;
        vehtype == VehicleType::VEH_INVALID.to_underlying()
            || vehtype < VehicleType::VEH_COMPANY_END.to_underlying()
    }
}

crate::abi::shared_records! {
    fn abi_record;
    /// Struct about story page elements.
    /// Each `StoryPage` is composed of one or more page elements that provide
    /// page content. Each element only contain one type of content.
    "StoryPageElement" ["story_base"] => pub struct StoryPageElement {
        /// `PoolItem::index`: the element's slot.
        pub index: StoryPageElementID => "StoryPageElementID",
        /// A number that increases for every created story page element. Used for sorting. The
        /// id of a story page element is the pool index.
        pub sort_value: u32,
        /// Id of the page which the page element belongs to
        pub page: StoryPageID => "StoryPageID",
        /// Type of page element
        pub r#type: StoryPageElementType => "StoryPageElementType",
        /// Id of referenced object (location, goal etc.)
        pub referenced_id: u32,
        /// Static content text of page element
        pub text: NativeVec<u8> => "RustEncodedText",
    }
    /// Struct about stories, current and completed
    "StoryPage" ["story_base"] => pub struct StoryPage {
        /// `PoolItem::index`: the page's slot.
        pub index: StoryPageID => "StoryPageID",
        /// A number that increases for every created story page. Used for sorting. The id of a
        /// story page is the pool index.
        pub sort_value: u32,
        /// Date when the page was created.
        pub date: CalendarDate => "TimerGameCalendar::Date",
        /// `StoryPage` is for a specific company; `CompanyID::Invalid()` if it is global
        pub company: CompanyID => "CompanyID",
        /// Title of story page
        pub title: NativeVec<u8> => "RustEncodedText",
    }
    /// The two sort counters.
    "OpenTTDStoryState" ["story_base"] => pub struct StoryState {
        /// `_story_page_next_sort_value`.
        pub page_next_sort: u32,
        /// `_story_page_element_next_sort_value`.
        pub element_next_sort: u32,
    }
}

impl StoryPageElement {
    /// `StoryPageElement()`: the members' defaults, in slot `index`.
    pub(crate) const fn new(index: StoryPageElementID) -> Self {
        Self {
            index,
            sort_value: 0,
            page: StoryPageID::Begin,
            r#type: StoryPageElementType::SPET_TEXT,
            referenced_id: 0,
            text: NativeVec::new(),
        }
    }
}

impl StoryPage {
    /// `StoryPage()`: the members' defaults, in slot `index`.
    pub(crate) const fn new(index: StoryPageID) -> Self {
        Self {
            index,
            sort_value: 0,
            date: CalendarDate::from_base(0),
            company: CompanyID::Invalid,
            title: NativeVec::new(),
        }
    }
}

impl PoolRecord for StoryPageElement {
    type Index = StoryPageElementID;
    const NAME: &'static str = "StoryPageElement";
    const MAX_SIZE: usize = StoryPageElementID::End.base() as usize;
    const GROWTH_STEP: usize = 64;

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
    )]
    fn id(index: usize) -> StoryPageElementID {
        StoryPageElementID::from_base(index as u16)
    }

    #[expect(unsafe_code, reason = "the address of the pool item's field")]
    fn index_address(item: *mut Self) -> *mut StoryPageElementID {
        // SAFETY: The pool passes the address of an item; no reference is formed.
        unsafe { &raw mut (*item).index }
    }
}

impl PoolId for StoryPageElementID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

impl PoolRecord for StoryPage {
    type Index = StoryPageID;
    const NAME: &'static str = "StoryPage";
    const MAX_SIZE: usize = StoryPageID::End.base() as usize;
    const GROWTH_STEP: usize = 64;

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
    )]
    fn id(index: usize) -> StoryPageID {
        StoryPageID::from_base(index as u16)
    }

    #[expect(unsafe_code, reason = "the address of the pool item's field")]
    fn index_address(item: *mut Self) -> *mut StoryPageID {
        // SAFETY: The pool passes the address of an item; no reference is formed.
        unsafe { &raw mut (*item).index }
    }
}

impl PoolId for StoryPageID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

/// `_story_page_element_pool`: the pool with all story page elements.
pub(crate) static STORY_PAGE_ELEMENT_POOL: RecordPool<StoryPageElement> = RecordPool::new();

/// `_story_page_element_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_story_page_element_pool() -> *mut PoolCore {
    STORY_PAGE_ELEMENT_POOL.core()
}

/// `_story_page_pool`: the pool with all story pages.
pub(crate) static STORY_PAGE_POOL: RecordPool<StoryPage> = RecordPool::new();

/// `_story_page_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_story_page_pool() -> *mut PoolCore {
    STORY_PAGE_POOL.core()
}

/// `_story_page_next_sort_value` and `_story_page_element_next_sort_value`.
static STORY: GameState<StoryState> = GameState::new(StoryState {
    page_next_sort: 0,
    element_next_sort: 0,
});

/// The two sort counters, for the simulation console that reads and sets them.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_story_storage() -> *mut StoryState {
    STORY.get()
}

/// `_story_page_next_sort_value`.
#[expect(unsafe_code, reason = "a field-sized load of the counters")]
pub(crate) fn story_page_next_sort_value() -> u32 {
    read_field!(STORY.get(), page_next_sort)
}

/// `_story_page_next_sort_value = value`.
#[expect(unsafe_code, reason = "a field-sized store to the counters")]
pub(crate) fn set_story_page_next_sort_value(value: u32) {
    write_field!(STORY.get(), page_next_sort, value);
}

/// `_story_page_element_next_sort_value`.
#[expect(unsafe_code, reason = "a field-sized load of the counters")]
pub(crate) fn story_page_element_next_sort_value() -> u32 {
    read_field!(STORY.get(), element_next_sort)
}

/// `_story_page_element_next_sort_value = value`.
#[expect(unsafe_code, reason = "a field-sized store to the counters")]
pub(crate) fn set_story_page_element_next_sort_value(value: u32) {
    write_field!(STORY.get(), element_next_sort, value);
}

/// `StoryPageElement::Iterate()`: every element in ascending index order. A body may delete the
/// element it visits.
pub(crate) fn iterate_story_page_elements() -> impl Iterator<Item = StoryPageElementRef> {
    STORY_PAGE_ELEMENT_POOL.iter().map(StoryPageElementRef)
}

/// `StoryPage::Iterate()`: every page in ascending index order. A body may delete the page it
/// visits.
pub(crate) fn iterate_story_pages() -> impl Iterator<Item = StoryPageRef> {
    STORY_PAGE_POOL.iter().map(StoryPageRef)
}

/// A live [`StoryPageElement`], read and written in place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct StoryPageElementRef(pub(crate) *mut StoryPageElement);

impl StoryPageElementRef {
    /// `StoryPageElement::GetIfValid(index)`.
    pub(crate) fn get_if_valid(index: StoryPageElementID) -> Option<Self> {
        STORY_PAGE_ELEMENT_POOL.get_if_valid(index).map(Self)
    }
}

#[expect(
    unsafe_code,
    reason = "field-sized access to a live story page element"
)]
impl StoryPageElementRef {
    /// `index`.
    pub(crate) fn index(self) -> StoryPageElementID {
        read_field!(self.0, index)
    }
    /// `sort_value`.
    pub(crate) fn sort_value(self) -> u32 {
        read_field!(self.0, sort_value)
    }
    /// `page`.
    pub(crate) fn page(self) -> StoryPageID {
        read_field!(self.0, page)
    }
    /// `type`.
    pub(crate) fn r#type(self) -> StoryPageElementType {
        read_field!(self.0, r#type)
    }
    /// `referenced_id = value`.
    pub(crate) fn set_referenced_id(self, value: u32) {
        write_field!(self.0, referenced_id, value);
    }
    /// `text = value`, whose bytes may be the text's own.
    pub(crate) fn set_text(self, value: ByteSpan) {
        // SAFETY: The live record's text; the command's span is readable for the call.
        unsafe { owned_bytes::assign(&raw mut (*self.0).text, value) };
    }
    /// `delete this`: the record is dead afterwards.
    pub(crate) fn delete(self) {
        // SAFETY: The module's contract: a live item of the pool, not read after.
        unsafe { STORY_PAGE_ELEMENT_POOL.delete(self.0) };
    }
}

/// A live [`StoryPage`], read and written in place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct StoryPageRef(pub(crate) *mut StoryPage);

impl StoryPageRef {
    /// `StoryPage::GetIfValid(index)` of a `uint32_t` index, which the pool tests in full: one
    /// past the ID's width is past the pool.
    pub(crate) fn get_if_valid(index: u32) -> Option<Self> {
        let index = StoryPageID::from_base(u16::try_from(index).ok()?);
        STORY_PAGE_POOL.get_if_valid(index).map(Self)
    }

    /// `StoryPage::Get(index)`.
    pub(crate) fn get(index: StoryPageID) -> Self {
        Self(STORY_PAGE_POOL.get(index))
    }

    /// `delete this`: `~StoryPage`, which deletes the page's elements, then the page itself,
    /// which is dead afterwards. Cleaning the pool does not come here, as the original's
    /// destructor returns early then.
    #[expect(unsafe_code, reason = "deletes a live story page")]
    pub(crate) fn delete(self) {
        let page = self.index();
        for pe in iterate_story_page_elements() {
            if pe.page() == page {
                pe.delete();
            }
        }
        // SAFETY: The module's contract: a live item of the pool, not read after.
        unsafe { STORY_PAGE_POOL.delete(self.0) };
    }
}

#[expect(unsafe_code, reason = "field-sized access to a live story page")]
impl StoryPageRef {
    /// `index`.
    pub(crate) fn index(self) -> StoryPageID {
        read_field!(self.0, index)
    }
    /// `sort_value`.
    pub(crate) fn sort_value(self) -> u32 {
        read_field!(self.0, sort_value)
    }
    /// `date`.
    pub(crate) fn date(self) -> CalendarDate {
        read_field!(self.0, date)
    }
    /// `date = value`.
    pub(crate) fn set_date(self, value: CalendarDate) {
        write_field!(self.0, date, value);
    }
    /// `company`.
    pub(crate) fn company(self) -> CompanyID {
        read_field!(self.0, company)
    }
    /// `title = value`, whose bytes may be the text's own.
    pub(crate) fn set_title(self, value: ByteSpan) {
        // SAFETY: The live record's text; the command's span is readable for the call.
        unsafe { owned_bytes::assign(&raw mut (*self.0).title, value) };
    }
}
