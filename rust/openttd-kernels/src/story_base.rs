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
use crate::palette_func::is_valid_colours;
use crate::pool::{PoolCore, RecordPool, pool_record};
use crate::raw_field::{read_field, record_accessors, write_field};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::story_type::{StoryPageElementID, StoryPageID};
use crate::strings_type::EncodedStr;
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

/// One of the flags available for buttons, by its bit in [`StoryPageButtonFlags`].
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StoryPageButtonFlag(u8);
impl StoryPageButtonFlag {
    /// `SPBF_FLOAT_LEFT`.
    pub const SPBF_FLOAT_LEFT: Self = Self(0);
    /// `SPBF_FLOAT_RIGHT`.
    pub const SPBF_FLOAT_RIGHT: Self = Self(1);
}

/// Flags available for buttons
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StoryPageButtonFlags(u8);
crate::enum_type::impl_underlying!(StoryPageButtonFlags, u8);
crate::base_bitset_type::impl_enum_bitset!(StoryPageButtonFlags, StoryPageButtonFlag, u8; from_element, test);
impl StoryPageButtonFlags {
    /// `SPBF_FLOAT_LEFT`.
    pub const SPBF_FLOAT_LEFT: Self = Self::from_element(StoryPageButtonFlag::SPBF_FLOAT_LEFT);
    /// `SPBF_FLOAT_RIGHT`.
    pub const SPBF_FLOAT_RIGHT: Self = Self::from_element(StoryPageButtonFlag::SPBF_FLOAT_RIGHT);
}

/// Mouse cursors usable by story page buttons.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StoryPageButtonCursor(u8);
crate::enum_type::impl_underlying!(StoryPageButtonCursor, u8);
impl StoryPageButtonCursor {
    /// `SPBC_MOUSE`.
    pub const SPBC_MOUSE: Self = Self(0);
    /// `SPBC_ZZZ`.
    pub const SPBC_ZZZ: Self = Self(1);
    /// `SPBC_BUOY`.
    pub const SPBC_BUOY: Self = Self(2);
    /// `SPBC_QUERY`.
    pub const SPBC_QUERY: Self = Self(3);
    /// `SPBC_HQ`.
    pub const SPBC_HQ: Self = Self(4);
    /// `SPBC_SHIP_DEPOT`.
    pub const SPBC_SHIP_DEPOT: Self = Self(5);
    /// `SPBC_SIGN`.
    pub const SPBC_SIGN: Self = Self(6);
    /// `SPBC_TREE`.
    pub const SPBC_TREE: Self = Self(7);
    /// `SPBC_BUY_LAND`.
    pub const SPBC_BUY_LAND: Self = Self(8);
    /// `SPBC_LEVEL_LAND`.
    pub const SPBC_LEVEL_LAND: Self = Self(9);
    /// `SPBC_TOWN`.
    pub const SPBC_TOWN: Self = Self(10);
    /// `SPBC_INDUSTRY`.
    pub const SPBC_INDUSTRY: Self = Self(11);
    /// `SPBC_ROCKY_AREA`.
    pub const SPBC_ROCKY_AREA: Self = Self(12);
    /// `SPBC_DESERT`.
    pub const SPBC_DESERT: Self = Self(13);
    /// `SPBC_TRANSMITTER`.
    pub const SPBC_TRANSMITTER: Self = Self(14);
    /// `SPBC_AIRPORT`.
    pub const SPBC_AIRPORT: Self = Self(15);
    /// `SPBC_DOCK`.
    pub const SPBC_DOCK: Self = Self(16);
    /// `SPBC_CANAL`.
    pub const SPBC_CANAL: Self = Self(17);
    /// `SPBC_LOCK`.
    pub const SPBC_LOCK: Self = Self(18);
    /// `SPBC_RIVER`.
    pub const SPBC_RIVER: Self = Self(19);
    /// `SPBC_AQUEDUCT`.
    pub const SPBC_AQUEDUCT: Self = Self(20);
    /// `SPBC_BRIDGE`.
    pub const SPBC_BRIDGE: Self = Self(21);
    /// `SPBC_RAIL_STATION`.
    pub const SPBC_RAIL_STATION: Self = Self(22);
    /// `SPBC_TUNNEL_RAIL`.
    pub const SPBC_TUNNEL_RAIL: Self = Self(23);
    /// `SPBC_TUNNEL_ELRAIL`.
    pub const SPBC_TUNNEL_ELRAIL: Self = Self(24);
    /// `SPBC_TUNNEL_MONO`.
    pub const SPBC_TUNNEL_MONO: Self = Self(25);
    /// `SPBC_TUNNEL_MAGLEV`.
    pub const SPBC_TUNNEL_MAGLEV: Self = Self(26);
    /// `SPBC_AUTORAIL`.
    pub const SPBC_AUTORAIL: Self = Self(27);
    /// `SPBC_AUTOELRAIL`.
    pub const SPBC_AUTOELRAIL: Self = Self(28);
    /// `SPBC_AUTOMONO`.
    pub const SPBC_AUTOMONO: Self = Self(29);
    /// `SPBC_AUTOMAGLEV`.
    pub const SPBC_AUTOMAGLEV: Self = Self(30);
    /// `SPBC_WAYPOINT`.
    pub const SPBC_WAYPOINT: Self = Self(31);
    /// `SPBC_RAIL_DEPOT`.
    pub const SPBC_RAIL_DEPOT: Self = Self(32);
    /// `SPBC_ELRAIL_DEPOT`.
    pub const SPBC_ELRAIL_DEPOT: Self = Self(33);
    /// `SPBC_MONO_DEPOT`.
    pub const SPBC_MONO_DEPOT: Self = Self(34);
    /// `SPBC_MAGLEV_DEPOT`.
    pub const SPBC_MAGLEV_DEPOT: Self = Self(35);
    /// `SPBC_CONVERT_RAIL`.
    pub const SPBC_CONVERT_RAIL: Self = Self(36);
    /// `SPBC_CONVERT_ELRAIL`.
    pub const SPBC_CONVERT_ELRAIL: Self = Self(37);
    /// `SPBC_CONVERT_MONO`.
    pub const SPBC_CONVERT_MONO: Self = Self(38);
    /// `SPBC_CONVERT_MAGLEV`.
    pub const SPBC_CONVERT_MAGLEV: Self = Self(39);
    /// `SPBC_AUTOROAD`.
    pub const SPBC_AUTOROAD: Self = Self(40);
    /// `SPBC_AUTOTRAM`.
    pub const SPBC_AUTOTRAM: Self = Self(41);
    /// `SPBC_ROAD_DEPOT`.
    pub const SPBC_ROAD_DEPOT: Self = Self(42);
    /// `SPBC_BUS_STATION`.
    pub const SPBC_BUS_STATION: Self = Self(43);
    /// `SPBC_TRUCK_STATION`.
    pub const SPBC_TRUCK_STATION: Self = Self(44);
    /// `SPBC_ROAD_TUNNEL`.
    pub const SPBC_ROAD_TUNNEL: Self = Self(45);
    /// `SPBC_CLONE_TRAIN`.
    pub const SPBC_CLONE_TRAIN: Self = Self(46);
    /// `SPBC_CLONE_ROADVEH`.
    pub const SPBC_CLONE_ROADVEH: Self = Self(47);
    /// `SPBC_CLONE_SHIP`.
    pub const SPBC_CLONE_SHIP: Self = Self(48);
    /// `SPBC_CLONE_AIRPLANE`.
    pub const SPBC_CLONE_AIRPLANE: Self = Self(49);
    /// `SPBC_DEMOLISH`.
    pub const SPBC_DEMOLISH: Self = Self(50);
    /// `SPBC_LOWERLAND`.
    pub const SPBC_LOWERLAND: Self = Self(51);
    /// `SPBC_RAISELAND`.
    pub const SPBC_RAISELAND: Self = Self(52);
    /// `SPBC_PICKSTATION`.
    pub const SPBC_PICKSTATION: Self = Self(53);
    /// `SPBC_BUILDSIGNALS`.
    pub const SPBC_BUILDSIGNALS: Self = Self(54);
    /// `SPBC_END`.
    pub const SPBC_END: Self = Self(55);
    /// `INVALID_SPBC`.
    pub const INVALID_SPBC: Self = Self(0xFF);
}

/// `IsValidStoryPageButtonCursor`: checks if a `StoryPageButtonCursor` value is valid.
pub(crate) fn is_valid_story_page_button_cursor(cursor: StoryPageButtonCursor) -> bool {
    cursor < StoryPageButtonCursor::SPBC_END
}

/// Helper to construct packed "id" values for button-type `StoryPageElement`
#[derive(Clone, Copy, Debug)]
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

    /// The byte of the packed data that begins at a bit.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the getters of StoryPageButtonData cast GB(this->referenced_id, begin, 8) to enums of uint8_t (story.cpp)"
    )]
    fn packed(self, begin: u8) -> u8 {
        gb(self.referenced_id, begin, 8) as u8
    }

    /// `StoryPageButtonData::GetColour`: get the button background colour.
    #[must_use]
    pub fn get_colour(self) -> Colours {
        let colour = Colours::from_underlying(self.packed(0));
        if !is_valid_colours(colour) {
            return Colours::INVALID_COLOUR;
        }
        colour
    }

    /// `StoryPageButtonData::GetFlags`.
    #[must_use]
    pub fn get_flags(self) -> StoryPageButtonFlags {
        StoryPageButtonFlags(self.packed(24))
    }

    /// `StoryPageButtonData::GetCursor`: get the mouse cursor used while waiting for input for
    /// the button.
    #[must_use]
    pub fn get_cursor(self) -> StoryPageButtonCursor {
        let cursor = StoryPageButtonCursor(self.packed(8));
        if !is_valid_story_page_button_cursor(cursor) {
            return StoryPageButtonCursor::INVALID_SPBC;
        }
        cursor
    }

    /// `StoryPageButtonData::GetVehicleType`: get the type of vehicles that are accepted by the
    /// button.
    #[must_use]
    pub fn get_vehicle_type(self) -> VehicleType {
        VehicleType::from_underlying(self.packed(16))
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

pool_record!(
    StoryPageElement,
    StoryPageElementID(u16),
    "StoryPageElement",
    64
);

pool_record!(StoryPage, StoryPageID(u16), "StoryPage", 64);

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
pub fn iterate_story_page_elements() -> impl Iterator<Item = StoryPageElementRef> {
    STORY_PAGE_ELEMENT_POOL.iter().map(StoryPageElementRef)
}

/// `_story_page_pool.GetNumItems()`: how many story pages there are.
#[must_use]
pub fn num_story_pages() -> usize {
    STORY_PAGE_POOL.num_items()
}

/// `StoryPage::Iterate()`: every page in ascending index order. A body may delete the page it
/// visits.
pub fn iterate_story_pages() -> impl Iterator<Item = StoryPageRef> {
    STORY_PAGE_POOL.iter().map(StoryPageRef)
}

/// A live [`StoryPageElement`], read and written in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoryPageElementRef(pub(crate) *mut StoryPageElement);

impl StoryPageElementRef {
    /// `StoryPageElement::GetIfValid(index)`.
    #[must_use]
    pub fn get_if_valid(index: StoryPageElementID) -> Option<Self> {
        STORY_PAGE_ELEMENT_POOL.get_if_valid(index).map(Self)
    }
}

impl StoryPageElementRef {
    record_accessors! {
        self => self.0;
        /// The element's slot.
        @public get index: StoryPageElementID;
        /// A number that increases for every created story page element. Used for sorting.
        @public get sort_value: u32;
        /// Id of the page which the page element belongs to.
        @public get page: StoryPageID;
        /// Type of page element.
        @public get r#type: StoryPageElementType;
        /// Id of referenced object (location, goal etc.).
        @public both referenced_id, set_referenced_id: u32;
    }
}

#[expect(
    unsafe_code,
    reason = "field-sized access to a live story page element"
)]
impl StoryPageElementRef {
    /// `text.GetDecodedString()`.
    #[must_use]
    pub fn text(self) -> Vec<u8> {
        // SAFETY: The module's contract: the record is live. Decoding a text deletes and changes
        // no element, and the borrow ends with it.
        EncodedStr(unsafe { &(*self.0).text }.as_slice()).get_decoded_string()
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoryPageRef(pub(crate) *mut StoryPage);

impl StoryPageRef {
    /// `StoryPage::GetIfValid(index)` of a `uint32_t` index, which the pool tests in full: one
    /// past the ID's width is past the pool.
    #[must_use]
    pub fn get_if_valid(index: u32) -> Option<Self> {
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

impl StoryPageRef {
    record_accessors! {
        self => self.0;
        /// The page's slot.
        @public get index: StoryPageID;
        /// A number that increases for every created story page. Used for sorting.
        @public get sort_value: u32;
        /// Date when the page was created.
        @public both date, set_date: CalendarDate;
        /// `StoryPage` is for a specific company; `CompanyID::Invalid()` if it is global.
        @public get company: CompanyID;
    }
}

#[expect(unsafe_code, reason = "field-sized access to a live story page")]
impl StoryPageRef {
    /// `title.empty()`.
    #[must_use]
    pub fn is_title_empty(self) -> bool {
        // SAFETY: The module's contract: the record is live; the borrow makes no call.
        unsafe { &(*self.0).title }.as_slice().is_empty()
    }
    /// `title.GetDecodedString()`, or none if `title.empty()`.
    #[must_use]
    pub fn title(self) -> Option<Vec<u8>> {
        // SAFETY: The module's contract: the record is live. Decoding a text deletes and changes
        // no page, and the borrow ends with it.
        let title = unsafe { &(*self.0).title }.as_slice();
        (!title.is_empty()).then(|| EncodedStr(title).get_decoded_string())
    }
    /// `title = value`, whose bytes may be the text's own.
    pub(crate) fn set_title(self, value: ByteSpan) {
        // SAFETY: The live record's text; the command's span is readable for the call.
        unsafe { owned_bytes::assign(&raw mut (*self.0).title, value) };
    }
}
