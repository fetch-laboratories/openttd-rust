/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Class that handles story page related functions (`script/api/script_story_page.cpp`).
//!
//! Story pages, their elements and goals stay in their native pools, read through the
//! objectives table ([`Objectives`]) under its contract. A wrapper that takes a text keeps a
//! native holder for it and hands its input to the body, which encodes it at the original's
//! point; a fatal error of the encoder reaches `ScriptObject::DoPlanned`, which throws it once
//! no Rust frame is on the stack.

use crate::gfx_type::Colours;
use crate::goal_type::GoalID;
use crate::objectives::{
    CmdCreateStoryPage, CmdCreateStoryPageElement, CmdRemoveStoryPage, CmdRemoveStoryPageElement,
    CmdSetStoryPageDate, CmdSetStoryPageTitle, CmdShowStoryPage, CmdUpdateStoryPageElement,
    Services as Objectives, load,
};
use crate::palette_func::is_valid_colours;
use crate::script_company::{self, CompanyID};
use crate::script_date::Date;
use crate::script_error::{
    enforce_deity_mode, enforce_precondition, enforce_precondition_encoded_text,
};
use crate::script_goal::is_valid_goal;
use crate::script_host::{self, Services};
use crate::script_object::{CommandPlan, FatalError};
use crate::script_text::{self, TextInput};
use crate::script_vehicle::VehicleType;
use crate::story_base::{self, StoryPageButtonData};
use crate::story_type::{StoryPageElementID, StoryPageID};
use crate::strings_type::EncodedString;
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::CalendarDate;

/// `ScriptStoryPage::StoryPageButtonFormatting`: formatting data for a button.
type StoryPageButtonFormatting = u32;

/// `ScriptStoryPage::StoryPageButtonFlags`: formatting and layout flags for story page
/// buttons.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoryPageButtonFlags(u8);
impl StoryPageButtonFlags {
    /// Button is placed to the left of the following paragraph.
    pub const SPBF_FLOAT_LEFT: Self =
        Self(story_base::StoryPageButtonFlags::SPBF_FLOAT_LEFT.to_underlying());
    /// Button is placed to the right of the following paragraph.
    pub const SPBF_FLOAT_RIGHT: Self =
        Self(story_base::StoryPageButtonFlags::SPBF_FLOAT_RIGHT.to_underlying());
}

/// `ScriptStoryPage::StoryPageButtonCursor`: mouse cursors usable by story page buttons.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoryPageButtonCursor(u8);

/// `ScriptStoryPage::StoryPageButtonColour`: colour codes usable for story page button
/// elements.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoryPageButtonColour(u8);

/// The failure value of the `Make*ButtonReference` functions.
const UINT32_MAX: StoryPageButtonFormatting = u32::MAX;

/// `ScriptStoryPage::IsValidStoryPageButtonColour`: check whether this is a valid story page
/// button colour.
fn is_valid_story_page_button_colour(colour: StoryPageButtonColour) -> bool {
    is_valid_colours(Colours::from_underlying(colour.0))
}

/// `ScriptStoryPage::IsValidStoryPageButtonFlags`: check whether this is a valid story page
/// button flag combination.
pub(crate) fn is_valid_story_page_button_flags(flags: StoryPageButtonFlags) -> bool {
    /* Don't allow float left and right together */
    if (flags.0 & StoryPageButtonFlags::SPBF_FLOAT_LEFT.0) != 0
        && (flags.0 & StoryPageButtonFlags::SPBF_FLOAT_RIGHT.0) != 0
    {
        return false;
    }
    /* Don't allow undefined flags */
    if flags.0
        & !(StoryPageButtonFlags::SPBF_FLOAT_LEFT.0 | StoryPageButtonFlags::SPBF_FLOAT_RIGHT.0)
        != 0
    {
        return false;
    }
    true
}

/// `ScriptStoryPage::IsValidStoryPageButtonCursor`: check whether this is a valid story page
/// button cursor.
fn is_valid_story_page_button_cursor(cursor: StoryPageButtonCursor) -> bool {
    story_base::is_valid_story_page_button_cursor(
        story_base::StoryPageButtonCursor::from_underlying(cursor.0),
    )
}

/// `(::VehicleType)vehtype`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "MakeVehicleButtonReference's (::VehicleType)vehtype"
)]
fn game_vehicle_type(vehtype: VehicleType) -> crate::vehicle_type::VehicleType {
    crate::vehicle_type::VehicleType::from_underlying(vehtype.to_underlying() as u8)
}

/// A button's data with its colour and flags set, as each `Make*ButtonReference` sets them
/// first; the caller validates the finished record.
fn colour_and_flags(
    colour: StoryPageButtonColour,
    flags: StoryPageButtonFlags,
) -> StoryPageButtonData {
    let mut data = StoryPageButtonData { referenced_id: 0 };
    data.set_colour(Colours::from_underlying(colour.0));
    data.set_flags(story_base::StoryPageButtonFlags::from_underlying(flags.0));
    data
}

/// `ScriptStoryPage::MakePushButtonReference`: create a reference value for a push button
/// element.
pub(crate) fn make_push_button_reference(
    colour: StoryPageButtonColour,
    flags: StoryPageButtonFlags,
) -> StoryPageButtonFormatting {
    if !enforce_precondition(is_valid_story_page_button_colour(colour)) {
        return UINT32_MAX;
    }
    if !enforce_precondition(is_valid_story_page_button_flags(flags)) {
        return UINT32_MAX;
    }

    let data = colour_and_flags(colour, flags);
    if !data.validate_colour() {
        return UINT32_MAX;
    }
    if !data.validate_flags() {
        return UINT32_MAX;
    }
    data.referenced_id
}

/// `ScriptStoryPage::MakeTileButtonReference`: create a reference value for a tile selection
/// button element.
pub(crate) fn make_tile_button_reference(
    colour: StoryPageButtonColour,
    flags: StoryPageButtonFlags,
    cursor: StoryPageButtonCursor,
) -> StoryPageButtonFormatting {
    if !enforce_precondition(is_valid_story_page_button_colour(colour)) {
        return UINT32_MAX;
    }
    if !enforce_precondition(is_valid_story_page_button_flags(flags)) {
        return UINT32_MAX;
    }
    if !enforce_precondition(is_valid_story_page_button_cursor(cursor)) {
        return UINT32_MAX;
    }

    let mut data = colour_and_flags(colour, flags);
    data.set_cursor(story_base::StoryPageButtonCursor::from_underlying(cursor.0));
    if !data.validate_colour() {
        return UINT32_MAX;
    }
    if !data.validate_flags() {
        return UINT32_MAX;
    }
    if !data.validate_cursor() {
        return UINT32_MAX;
    }
    data.referenced_id
}

/// `ScriptStoryPage::MakeVehicleButtonReference`: create a reference value for a vehicle
/// selection button element.
pub(crate) fn make_vehicle_button_reference(
    colour: StoryPageButtonColour,
    flags: StoryPageButtonFlags,
    cursor: StoryPageButtonCursor,
    vehtype: VehicleType,
) -> StoryPageButtonFormatting {
    if !enforce_precondition(is_valid_story_page_button_colour(colour)) {
        return UINT32_MAX;
    }
    if !enforce_precondition(is_valid_story_page_button_flags(flags)) {
        return UINT32_MAX;
    }
    if !enforce_precondition(is_valid_story_page_button_cursor(cursor)) {
        return UINT32_MAX;
    }
    if !enforce_precondition(
        vehtype == VehicleType::VT_INVALID
            || vehtype == VehicleType::VT_RAIL
            || vehtype == VehicleType::VT_ROAD
            || vehtype == VehicleType::VT_WATER
            || vehtype == VehicleType::VT_AIR,
    ) {
        return UINT32_MAX;
    }

    let mut data = colour_and_flags(colour, flags);
    data.set_cursor(story_base::StoryPageButtonCursor::from_underlying(cursor.0));
    data.set_vehicle_type(game_vehicle_type(vehtype));
    if !data.validate_colour() {
        return UINT32_MAX;
    }
    if !data.validate_flags() {
        return UINT32_MAX;
    }
    if !data.validate_cursor() {
        return UINT32_MAX;
    }
    if !data.validate_vehicle_type() {
        return UINT32_MAX;
    }
    data.referenced_id
}

/// `ScriptStoryPage::IsValidStoryPageButtonFlags`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_is_valid_story_page_button_flags(
    flags: StoryPageButtonFlags,
) -> u8 {
    u8::from(is_valid_story_page_button_flags(flags))
}

/// `ScriptStoryPage::MakePushButtonReference`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_make_push_button_reference(
    colour: StoryPageButtonColour,
    flags: StoryPageButtonFlags,
) -> StoryPageButtonFormatting {
    make_push_button_reference(colour, flags)
}

/// `ScriptStoryPage::MakeTileButtonReference`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_make_tile_button_reference(
    colour: StoryPageButtonColour,
    flags: StoryPageButtonFlags,
    cursor: StoryPageButtonCursor,
) -> StoryPageButtonFormatting {
    make_tile_button_reference(colour, flags, cursor)
}

/// `ScriptStoryPage::MakeVehicleButtonReference`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_make_vehicle_button_reference(
    colour: StoryPageButtonColour,
    flags: StoryPageButtonFlags,
    cursor: StoryPageButtonCursor,
    vehtype: VehicleType,
) -> StoryPageButtonFormatting {
    make_vehicle_button_reference(colour, flags, cursor, vehtype)
}

/// `ScriptStoryPage::StoryPageElementType`: story page element types; part of the in-game
/// `StoryPageElementType` values.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoryPageElementType(u8);
impl StoryPageElementType {
    /// An element that displays a block of text.
    pub const SPET_TEXT: Self = Self(story_base::StoryPageElementType::SPET_TEXT.to_underlying());
    /// An element that displays a single line of text along with a button to view the
    /// referenced location.
    pub const SPET_LOCATION: Self =
        Self(story_base::StoryPageElementType::SPET_LOCATION.to_underlying());
    /// An element that displays a goal.
    pub const SPET_GOAL: Self = Self(story_base::StoryPageElementType::SPET_GOAL.to_underlying());
    /// A push button that triggers an immediate event.
    pub const SPET_BUTTON_PUSH: Self =
        Self(story_base::StoryPageElementType::SPET_BUTTON_PUSH.to_underlying());
    /// A button that allows the player to select a tile, and triggers an event with the tile.
    pub const SPET_BUTTON_TILE: Self =
        Self(story_base::StoryPageElementType::SPET_BUTTON_TILE.to_underlying());
    /// A button that allows the player to select a vehicle, and triggers an event with the
    /// vehicle.
    pub const SPET_BUTTON_VEHICLE: Self =
        Self(story_base::StoryPageElementType::SPET_BUTTON_VEHICLE.to_underlying());

    /// `static_cast<::StoryPageElementType>(type)`.
    fn element_type(self) -> story_base::StoryPageElementType {
        story_base::StoryPageElementType::from_underlying(self.0)
    }
}

/// `StoryPageElementTypeRequiresText`.
fn story_page_element_type_requires_text(r#type: story_base::StoryPageElementType) -> bool {
    r#type == story_base::StoryPageElementType::SPET_TEXT
        || r#type == story_base::StoryPageElementType::SPET_LOCATION
        || r#type == story_base::StoryPageElementType::SPET_BUTTON_PUSH
        || r#type == story_base::StoryPageElementType::SPET_BUTTON_TILE
        || r#type == story_base::StoryPageElementType::SPET_BUTTON_VEHICLE
}

/// `(::TileIndex)reference` and `refid = reference` of a script integer.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptStoryPage's (::TileIndex)reference and uint32_t refid = reference"
)]
const fn u32_of(reference: i64) -> u32 {
    reference as u32
}

/// `static_cast<::GoalID>(reference)`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptStoryPage's static_cast<::GoalID>(reference)"
)]
const fn goal_id(reference: i64) -> GoalID {
    GoalID::from_base(reference as u16)
}

/// `Goal::Get(reference)`'s `size_t` index.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Goal::Get(reference)'s conversion of the SQInteger to size_t"
)]
const fn goal_index(reference: i64) -> usize {
    reference as usize
}

/// `ScriptStoryPage::IsValidStoryPage`: check whether this is a valid story page ID.
pub(crate) fn is_valid_story_page(o: &Objectives, story_page_id: StoryPageID) -> bool {
    !(o.page)(u32::from(story_page_id.base())).is_null()
}

/// `ScriptStoryPage::IsValidStoryPageElement`: check whether this is a valid story page
/// element ID.
pub(crate) fn is_valid_story_page_element(
    o: &Objectives,
    story_page_element_id: StoryPageElementID,
) -> bool {
    !(o.element)(story_page_element_id).is_null()
}

/// `ScriptStoryPage::IsValidStoryPageElementType`: check whether this is a valid story page
/// element type.
pub(crate) fn is_valid_story_page_element_type(r#type: StoryPageElementType) -> bool {
    r#type == StoryPageElementType::SPET_TEXT
        || r#type == StoryPageElementType::SPET_LOCATION
        || r#type == StoryPageElementType::SPET_GOAL
        || r#type == StoryPageElementType::SPET_BUTTON_PUSH
        || r#type == StoryPageElementType::SPET_BUTTON_TILE
        || r#type == StoryPageElementType::SPET_BUTTON_VEHICLE
}

/// `ScriptStoryPage::New`: create a new story page.
pub(crate) fn new(
    s: &Services,
    company: CompanyID,
    title: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(
        company == CompanyID::COMPANY_INVALID
            || script_company::resolve_company_id(s.command.shared, company)
                != CompanyID::COMPANY_INVALID,
    ) {
        return Ok(false);
    }

    let c = script_company::from_script_company_id(company);

    let text = script_text::encode_optional(title)?;
    plan.write_with_callback(&CmdCreateStoryPage {
        company: c,
        text: text.as_bytes(),
    });
    Ok(true)
}

/// The arguments of `ScriptStoryPage::NewElement`, in the original's order.
pub(crate) struct NewElement<'a> {
    /// The story page which the element belongs to.
    pub(crate) story_page_id: StoryPageID,
    /// Which page element type to create.
    pub(crate) r#type: StoryPageElementType,
    /// A reference value to the object that is referred to by some page element types.
    pub(crate) reference: i64,
    /// The body text of page elements that allow custom text.
    pub(crate) text: &'a TextInput,
}

/// The checks `NewElement` and `UpdateElement` share after their element type: the text if
/// the type requires one, the location, the goal and the goal's company on a global page.
/// `page_company` reads the page's company where the original reads it.
fn check_element_content(
    o: &Objectives,
    s: &Services,
    r#type: story_base::StoryPageElementType,
    reference: i64,
    text: &TextInput,
    page_company: impl FnOnce() -> crate::company_type::CompanyID,
) -> Result<Option<EncodedString>, FatalError> {
    let mut encoded_text = EncodedString::default();
    if story_page_element_type_requires_text(r#type) {
        if !enforce_precondition(!text.is_null()) {
            return Ok(None);
        }
        encoded_text = script_text::encode(text)?;
        if !enforce_precondition_encoded_text(encoded_text.as_bytes()) {
            return Ok(None);
        }
    }
    if !enforce_precondition(
        r#type != story_base::StoryPageElementType::SPET_LOCATION
            || script_host::world(s).is_valid_tile(TileIndex::from_base(u32_of(reference))),
    ) {
        return Ok(None);
    }
    if !enforce_precondition(
        r#type != story_base::StoryPageElementType::SPET_GOAL
            || is_valid_goal(o, goal_id(reference)),
    ) {
        return Ok(None);
    }
    if !enforce_precondition(
        r#type != story_base::StoryPageElementType::SPET_GOAL
            || !(page_company() == crate::company_type::CompanyID::Invalid
                && load((o.goal_company)((o.goal_get)(goal_index(reference))))
                    != crate::company_type::CompanyID::Invalid),
    ) {
        return Ok(None);
    }
    Ok(Some(encoded_text))
}

/// The `refid` and `reftile` of an element of `type`.
fn element_reference(r#type: story_base::StoryPageElementType, reference: i64) -> (u32, TileIndex) {
    let mut refid = 0;
    let mut reftile = TileIndex::from_base(0);
    match r#type {
        story_base::StoryPageElementType::SPET_LOCATION => {
            reftile = TileIndex::from_base(u32_of(reference));
        }
        story_base::StoryPageElementType::SPET_GOAL
        | story_base::StoryPageElementType::SPET_BUTTON_PUSH
        | story_base::StoryPageElementType::SPET_BUTTON_TILE
        | story_base::StoryPageElementType::SPET_BUTTON_VEHICLE => {
            refid = u32_of(reference);
        }
        story_base::StoryPageElementType::SPET_TEXT => {}
        _ => crate::services_assert::not_reached(),
    }
    (refid, reftile)
}

/// `ScriptStoryPage::NewElement`: create a new story page element.
pub(crate) fn new_element(
    s: &Services,
    args: &NewElement<'_>,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    let o = script_host::objectives(s);
    let r#type = args.r#type;
    let btype = r#type.element_type();

    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(is_valid_story_page(o, args.story_page_id)) {
        return Ok(false);
    }
    if !enforce_precondition(is_valid_story_page_element_type(r#type)) {
        return Ok(false);
    }
    let Some(encoded_text) = check_element_content(o, s, btype, args.reference, args.text, || {
        load((o.page_company)((o.page_get)(args.story_page_id)))
    })?
    else {
        return Ok(false);
    };

    let (refid, reftile) = element_reference(btype, args.reference);

    plan.write_with_callback(&CmdCreateStoryPageElement {
        tile: reftile,
        page_id: args.story_page_id,
        r#type: btype,
        reference: refid,
        text: encoded_text.as_bytes(),
    });
    Ok(true)
}

/// `ScriptStoryPage::UpdateElement`: update the content of a page element.
pub(crate) fn update_element(
    s: &Services,
    story_page_element_id: StoryPageElementID,
    reference: i64,
    text: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    let o = script_host::objectives(s);
    if !enforce_deity_mode() {
        return Ok(false);
    }
    let pe = (o.element)(story_page_element_id);
    if !enforce_precondition(!pe.is_null()) {
        return Ok(false);
    }

    let p = (o.page_get)(load((o.element_page)(pe)));
    let r#type = load((o.element_type)(pe));

    let Some(encoded_text) =
        check_element_content(o, s, r#type, reference, text, || load((o.page_company)(p)))?
    else {
        return Ok(false);
    };

    let (refid, reftile) = element_reference(r#type, reference);

    plan.write(&CmdUpdateStoryPageElement {
        tile: reftile,
        page_element_id: story_page_element_id,
        reference: refid,
        text: encoded_text.as_bytes(),
    });
    Ok(true)
}

/// `ScriptStoryPage::GetPageSortValue`: get story page sort value. Each page has a sort
/// value that is internally assigned and used to sort the story pages in the story page
/// list.
pub(crate) fn get_page_sort_value(s: &Services, story_page_id: StoryPageID) -> i64 {
    let o = script_host::objectives(s);
    if !enforce_precondition(is_valid_story_page(o, story_page_id)) {
        return i64::from(false);
    }

    i64::from(load((o.page_sort_value)((o.page_get)(story_page_id))))
}

/// `ScriptStoryPage::GetPageElementSortValue`: get story page element sort value. Each page
/// element has a sort value that is internally assigned and used to sort the page elements
/// within a page of the story book.
pub(crate) fn get_page_element_sort_value(
    s: &Services,
    story_page_element_id: StoryPageElementID,
) -> i64 {
    let o = script_host::objectives(s);
    let pe = (o.element)(story_page_element_id);
    if !enforce_precondition(!pe.is_null()) {
        return i64::from(false);
    }

    i64::from(load((o.element_sort_value)(pe)))
}

/// `ScriptStoryPage::SetTitle`: update title of a story page.
pub(crate) fn set_title(
    s: &Services,
    story_page_id: StoryPageID,
    title: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_precondition(is_valid_story_page(
        script_host::objectives(s),
        story_page_id,
    )) {
        return Ok(false);
    }
    if !enforce_deity_mode() {
        return Ok(false);
    }

    let text = script_text::encode_optional(title)?;
    plan.write(&CmdSetStoryPageTitle {
        page_id: story_page_id,
        text: text.as_bytes(),
    });
    Ok(true)
}

/// `ScriptStoryPage::GetCompany`: get the company which the story page belongs to.
pub(crate) fn get_company(s: &Services, story_page_id: StoryPageID) -> CompanyID {
    let o = script_host::objectives(s);
    if !enforce_precondition(is_valid_story_page(o, story_page_id)) {
        return CompanyID::COMPANY_INVALID;
    }

    script_company::to_script_company_id(load((o.page_company)((o.page_get)(story_page_id))))
}

/// `ScriptStoryPage::GetDate`: get the page date which is displayed at the top of each page.
pub(crate) fn get_date(s: &Services, story_page_id: StoryPageID) -> Date {
    let o = script_host::objectives(s);
    if !enforce_precondition(is_valid_story_page(o, story_page_id)) {
        return Date::DATE_INVALID;
    }
    if !enforce_deity_mode() {
        return Date::DATE_INVALID;
    }

    Date::from_underlying(load((o.page_date)((o.page_get)(story_page_id))).base())
}

/// `ScriptStoryPage::SetDate`: update date of a story page.
pub(crate) fn set_date(
    s: &Services,
    story_page_id: StoryPageID,
    date: Date,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_precondition(is_valid_story_page(
        script_host::objectives(s),
        story_page_id,
    )) {
        return false;
    }
    if !enforce_deity_mode() {
        return false;
    }

    plan.write(&CmdSetStoryPageDate {
        page_id: story_page_id,
        date: CalendarDate::from_base(date.to_underlying()),
    });
    true
}

/// `ScriptStoryPage::Show`: opens the Story Book if not already open and selects the given
/// page.
pub(crate) fn show(s: &Services, story_page_id: StoryPageID, plan: &mut CommandPlan) -> bool {
    if !enforce_precondition(is_valid_story_page(
        script_host::objectives(s),
        story_page_id,
    )) {
        return false;
    }
    if !enforce_deity_mode() {
        return false;
    }

    plan.write(&CmdShowStoryPage {
        page_id: story_page_id,
    });
    true
}

/// `ScriptStoryPage::Remove`: remove a story page and all the page elements on it.
pub(crate) fn remove(s: &Services, story_page_id: StoryPageID, plan: &mut CommandPlan) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_story_page(
        script_host::objectives(s),
        story_page_id,
    )) {
        return false;
    }

    plan.write(&CmdRemoveStoryPage {
        page_id: story_page_id,
    });
    true
}

/// `ScriptStoryPage::RemoveElement`: removes a story page element.
pub(crate) fn remove_element(
    s: &Services,
    story_page_element_id: StoryPageElementID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_story_page_element(
        script_host::objectives(s),
        story_page_element_id,
    )) {
        return false;
    }

    plan.write(&CmdRemoveStoryPageElement {
        page_element_id: story_page_element_id,
    });
    true
}

/// `ScriptStoryPage::IsValidStoryPage`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_is_valid_story_page(
    s: &Services,
    story_page_id: StoryPageID,
) -> u8 {
    u8::from(is_valid_story_page(
        script_host::objectives(s),
        story_page_id,
    ))
}

/// `ScriptStoryPage::IsValidStoryPageElement`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_is_valid_story_page_element(
    s: &Services,
    story_page_element_id: StoryPageElementID,
) -> u8 {
    u8::from(is_valid_story_page_element(
        script_host::objectives(s),
        story_page_element_id,
    ))
}

/// `ScriptStoryPage::IsValidStoryPageElementType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_is_valid_story_page_element_type(
    r#type: StoryPageElementType,
) -> u8 {
    u8::from(is_valid_story_page_element_type(r#type))
}

/// `ScriptStoryPage::New`.
///
/// # Safety
/// `title` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_story_page_new(
    plan: &mut CommandPlan,
    s: &Services,
    company: CompanyID,
    title: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let result = new(s, company, unsafe { &*title }, plan);
    plan.status(result).base()
}

/// `ScriptStoryPage::NewElement`.
///
/// # Safety
/// `text` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_story_page_new_element(
    plan: &mut CommandPlan,
    s: &Services,
    story_page_id: StoryPageID,
    r#type: StoryPageElementType,
    reference: i64,
    text: *const TextInput,
) -> u8 {
    let args = NewElement {
        story_page_id,
        r#type,
        reference,
        // SAFETY: This function's contract.
        text: unsafe { &*text },
    };
    let result = new_element(s, &args, plan);
    plan.status(result).base()
}

/// `ScriptStoryPage::UpdateElement`.
///
/// # Safety
/// `text` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_story_page_update_element(
    plan: &mut CommandPlan,
    s: &Services,
    story_page_element_id: StoryPageElementID,
    reference: i64,
    text: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let text = unsafe { &*text };
    let result = update_element(s, story_page_element_id, reference, text, plan);
    plan.status(result).base()
}

/// `ScriptStoryPage::GetPageSortValue`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_get_page_sort_value(
    s: &Services,
    story_page_id: StoryPageID,
) -> i64 {
    get_page_sort_value(s, story_page_id)
}

/// `ScriptStoryPage::GetPageElementSortValue`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_get_page_element_sort_value(
    s: &Services,
    story_page_element_id: StoryPageElementID,
) -> i64 {
    get_page_element_sort_value(s, story_page_element_id)
}

/// `ScriptStoryPage::SetTitle`.
///
/// # Safety
/// `title` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_story_page_set_title(
    plan: &mut CommandPlan,
    s: &Services,
    story_page_id: StoryPageID,
    title: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let result = set_title(s, story_page_id, unsafe { &*title }, plan);
    plan.status(result).base()
}

/// `ScriptStoryPage::GetCompany`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_get_company(
    s: &Services,
    story_page_id: StoryPageID,
) -> CompanyID {
    get_company(s, story_page_id)
}

/// `ScriptStoryPage::GetDate`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_get_date(
    s: &Services,
    story_page_id: StoryPageID,
) -> Date {
    get_date(s, story_page_id)
}

/// `ScriptStoryPage::SetDate`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_set_date(
    plan: &mut CommandPlan,
    s: &Services,
    story_page_id: StoryPageID,
    date: Date,
) -> u8 {
    u8::from(set_date(s, story_page_id, date, plan))
}

/// `ScriptStoryPage::Show`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_show(
    plan: &mut CommandPlan,
    s: &Services,
    story_page_id: StoryPageID,
) -> u8 {
    u8::from(show(s, story_page_id, plan))
}

/// `ScriptStoryPage::Remove`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_remove(
    plan: &mut CommandPlan,
    s: &Services,
    story_page_id: StoryPageID,
) -> u8 {
    u8::from(remove(s, story_page_id, plan))
}

/// `ScriptStoryPage::RemoveElement`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_story_page_remove_element(
    plan: &mut CommandPlan,
    s: &Services,
    story_page_element_id: StoryPageElementID,
) -> u8 {
    u8::from(remove_element(s, story_page_element_id, plan))
}
