/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Class that handles story page related functions (`script/api/script_story_page.cpp`): the
//! button references and the button flag validation.

use crate::gfx_type::Colours;
use crate::palette_func::is_valid_colours;
use crate::script_error::enforce_precondition;
use crate::script_vehicle::VehicleType;
use crate::story_base::{self, StoryPageButtonData};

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
