/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Story page element types and button data from `story_base.h`, with the four
//! `StoryPageButtonData::Validate*` and `Set*` bodies of `story.cpp`. The native `Validate*`
//! members forward to the exports below; the setters, with their assertions, are Rust's only.
use crate::bitmath_func::{gb, sb};
use crate::gfx_type::Colours;
use crate::services_assert::native_assert;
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

/// `StoryPageButtonData::ValidateColour` of `referenced_id`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_story_button_validate_colour_abi(referenced_id: u32) -> u8 {
    u8::from(StoryPageButtonData { referenced_id }.validate_colour())
}

/// `StoryPageButtonData::ValidateFlags` of `referenced_id`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_story_button_validate_flags_abi(referenced_id: u32) -> u8 {
    u8::from(StoryPageButtonData { referenced_id }.validate_flags())
}

/// `StoryPageButtonData::ValidateCursor` of `referenced_id`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_story_button_validate_cursor_abi(referenced_id: u32) -> u8 {
    u8::from(StoryPageButtonData { referenced_id }.validate_cursor())
}

/// `StoryPageButtonData::ValidateVehicleType` of `referenced_id`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_story_button_validate_vehicle_type_abi(referenced_id: u32) -> u8 {
    u8::from(StoryPageButtonData { referenced_id }.validate_vehicle_type())
}
