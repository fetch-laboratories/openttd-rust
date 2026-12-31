/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Types related to highlighting tiles (`tilehighlight_type.h`).

use crate::geometry_type::Point;
use crate::tile_type::TileIndex;
use crate::window_type::{WindowClass, WindowNumber};

/// `HighLightStyle`: highlighting draw styles.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HighLightStyle(u16);
crate::enum_type::impl_underlying!(HighLightStyle, u16; to_underlying, from_underlying);

impl HighLightStyle {
    /// default
    pub const HT_NONE: Self = Self(0x000);
    /// rectangle (stations, depots, ...)
    pub const HT_RECT: Self = Self(0x010);
    /// point (lower land, raise land, level land, ...)
    pub const HT_POINT: Self = Self(0x020);
    /// special mode used for highlighting while dragging (and for tunnels/docks)
    pub const HT_SPECIAL: Self = Self(0x030);
    /// dragging items in the depot windows
    pub const HT_DRAG: Self = Self(0x040);
    /// used for autorail highlighting (longer stretches), lower bits: direction
    pub const HT_LINE: Self = Self(0x008);
    /// autorail (one piece), lower bits: direction
    pub const HT_RAIL: Self = Self(0x080);
    /// vehicle is accepted as target as well (bitmask)
    pub const HT_VEHICLE: Self = Self(0x100);
    /// Also allow 'diagonal rectangles'. Only usable in combination with [`Self::HT_RECT`] or
    /// [`Self::HT_POINT`].
    pub const HT_DIAGONAL: Self = Self(0x200);
    /// Mask for the tile drag-type modes.
    pub const HT_DRAG_MASK: Self = Self(0x0F8);

    // lower bits (used with HT_LINE and HT_RAIL):
    // (see ASCII art in table/autorail.rs for a visual interpretation)
    /// X direction
    pub const HT_DIR_X: Self = Self(0);
    /// Y direction
    pub const HT_DIR_Y: Self = Self(1);
    /// horizontal upper
    pub const HT_DIR_HU: Self = Self(2);
    /// horizontal lower
    pub const HT_DIR_HL: Self = Self(3);
    /// vertical left
    pub const HT_DIR_VL: Self = Self(4);
    /// vertical right
    pub const HT_DIR_VR: Self = Self(5);
    /// end marker
    pub const HT_DIR_END: Self = Self(6);
    /// masks the drag-direction
    pub const HT_DIR_MASK: Self = Self(0x7);

    /// Whether a flag of `flags` is set.
    pub(crate) const fn any(self, flags: Self) -> bool {
        self.0 & flags.0 != 0
    }

    /// These flags and those of `flags`.
    #[must_use]
    pub const fn with(self, flags: Self) -> Self {
        Self(self.0 | flags.0)
    }

    /// These flags but for those of `flags`.
    pub(crate) const fn without(self, flags: Self) -> Self {
        Self(self.0 & !flags.0)
    }
}

impl std::ops::BitAnd for HighLightStyle {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

/// `ViewportPlaceMethod`: viewport place method (type of highlighted area and placed objects).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewportPlaceMethod(u8);
crate::enum_type::impl_underlying!(ViewportPlaceMethod, u8; to_underlying, from_underlying);
impl ViewportPlaceMethod {
    /// drag in X or Y direction
    pub const VPM_X_OR_Y: Self = Self(0);
    /// drag only in X axis
    pub const VPM_FIX_X: Self = Self(1);
    /// drag only in Y axis
    pub const VPM_FIX_Y: Self = Self(2);
    /// area of land in X and Y directions
    pub const VPM_X_AND_Y: Self = Self(3);
    /// area of land of limited size
    pub const VPM_X_AND_Y_LIMITED: Self = Self(4);
    /// drag only in horizontal direction
    pub const VPM_FIX_HORIZONTAL: Self = Self(5);
    /// drag only in vertical direction
    pub const VPM_FIX_VERTICAL: Self = Self(6);
    /// Drag only in X axis with limited size
    pub const VPM_X_LIMITED: Self = Self(7);
    /// Drag only in Y axis with limited size
    pub const VPM_Y_LIMITED: Self = Self(8);
    /// all rail directions
    pub const VPM_RAILDIRS: Self = Self(0x40);
    /// similar to `VPM_RAILDIRS`, but with different cursor
    pub const VPM_SIGNALDIRS: Self = Self(0x80);

    /// Whether a flag of `flags` is set.
    pub(crate) const fn any(self, flags: Self) -> bool {
        self.0 & flags.0 != 0
    }

    /// This method and the flags of `flags`.
    #[must_use]
    pub const fn with(self, flags: Self) -> Self {
        Self(self.0 | flags.0)
    }

    /// This method but for the flags of `flags`.
    pub(crate) const fn without(self, flags: Self) -> Self {
        Self(self.0 & !flags.0)
    }
}

/// `ViewportDragDropSelectionProcess`: drag and drop selection process, or, what to do with an
/// area of land when you've selected it.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewportDragDropSelectionProcess(u8);
crate::enum_type::impl_underlying!(ViewportDragDropSelectionProcess, u8; to_underlying, from_underlying);
impl ViewportDragDropSelectionProcess {
    /// Clear area.
    pub const DDSP_DEMOLISH_AREA: Self = Self(0);
    /// Raise / level area.
    pub const DDSP_RAISE_AND_LEVEL_AREA: Self = Self(1);
    /// Lower / level area.
    pub const DDSP_LOWER_AND_LEVEL_AREA: Self = Self(2);
    /// Level area.
    pub const DDSP_LEVEL_AREA: Self = Self(3);
    /// Fill area with desert.
    pub const DDSP_CREATE_DESERT: Self = Self(4);
    /// Fill area with rocks.
    pub const DDSP_CREATE_ROCKS: Self = Self(5);
    /// Create a canal.
    pub const DDSP_CREATE_WATER: Self = Self(6);
    /// Create rivers.
    pub const DDSP_CREATE_RIVER: Self = Self(7);
    /// Plant trees.
    pub const DDSP_PLANT_TREES: Self = Self(8);
    /// Bridge placement.
    pub const DDSP_BUILD_BRIDGE: Self = Self(9);
    /// Build an object.
    pub const DDSP_BUILD_OBJECT: Self = Self(10);
    /// Rail placement.
    pub const DDSP_PLACE_RAIL: Self = Self(11);
    /// Signal placement.
    pub const DDSP_BUILD_SIGNALS: Self = Self(12);
    /// Station placement.
    pub const DDSP_BUILD_STATION: Self = Self(13);
    /// Station removal.
    pub const DDSP_REMOVE_STATION: Self = Self(14);
    /// Rail conversion.
    pub const DDSP_CONVERT_RAIL: Self = Self(15);
    /// Road placement (X axis).
    pub const DDSP_PLACE_ROAD_X_DIR: Self = Self(16);
    /// Road placement (Y axis).
    pub const DDSP_PLACE_ROAD_Y_DIR: Self = Self(17);
    /// Road placement (auto).
    pub const DDSP_PLACE_AUTOROAD: Self = Self(18);
    /// Road stop placement (waypoint).
    pub const DDSP_BUILD_ROAD_WAYPOINT: Self = Self(19);
    /// Road stop placement (buses).
    pub const DDSP_BUILD_BUSSTOP: Self = Self(20);
    /// Road stop placement (trucks).
    pub const DDSP_BUILD_TRUCKSTOP: Self = Self(21);
    /// Road stop removal (waypoint).
    pub const DDSP_REMOVE_ROAD_WAYPOINT: Self = Self(22);
    /// Road stop removal (buses).
    pub const DDSP_REMOVE_BUSSTOP: Self = Self(23);
    /// Road stop removal (trucks).
    pub const DDSP_REMOVE_TRUCKSTOP: Self = Self(24);
    /// Road conversion.
    pub const DDSP_CONVERT_ROAD: Self = Self(25);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `TileHighlightData`: metadata about the current highlighting.
    #[derive(Debug)]
    "TileHighlightRecord" ["tilehighlight"] => pub struct TileHighlightData {
        /// Location, in tile "units", of the northern tile of the selected area.
        pub pos: Point => "Point",
        /// Size, in tile "units", of the white/red selection area.
        pub size: Point => "Point",
        /// Offset, in tile "units", for the blue coverage area from the selected area's northern
        /// tile.
        pub offs: Point => "Point",
        /// Size, in tile "units", of the blue coverage area excluding the side of the selected
        /// area.
        pub outersize: Point => "Point",
        /// Whether the dragged area is a 45 degrees rotated rectangle.
        pub diagonal: bool,

        /// Freeze highlight in place.
        pub freeze: bool,

        /// New value for `pos`; used to determine whether to redraw the selection.
        pub new_pos: Point => "Point",
        /// New value for `size`; used to determine whether to redraw the selection.
        pub new_size: Point => "Point",
        /// New value for `outersize`; used to determine whether to redraw the selection.
        pub new_outersize: Point => "Point",
        /// Whether the build station window needs to redraw due to the changed selection.
        pub dirty: u8,

        /// The location where the dragging started.
        pub selstart: Point => "Point",
        /// The location where the drag currently ends.
        pub selend: Point => "Point",
        /// Whether the selection is limited in length, and what the maximum length is.
        pub sizelimit: u8,

        /// Lower bits 0-3 are reserved for detailed highlight information.
        pub drawstyle: HighLightStyle => "HighLightStyle",
        /// Queued, but not yet drawn style.
        pub next_drawstyle: HighLightStyle => "HighLightStyle",

        /// Method which is used to place the selection.
        pub place_mode: HighLightStyle => "HighLightStyle",
        /// The `WindowClass` of the window that is responsible for the selection mode.
        pub window_class: WindowClass => "WindowClass",
        /// The `WindowNumber` of the window that is responsible for the selection mode.
        pub window_number: WindowNumber => "WindowNumber",

        /// Whether to give a tile a red selection.
        pub make_square_red: bool,
        /// The tile that has to get a red selection.
        pub redsq: TileIndex => "TileIndex",

        /// The method which governs how tiles are selected.
        pub select_method: ViewportPlaceMethod => "ViewportPlaceMethod",
        /// The procedure that has to be called when the selection is done.
        pub select_proc: ViewportDragDropSelectionProcess => "ViewportDragDropSelectionProcess",
    }
}

impl TileHighlightData {
    /// The zero-initialized object that C++ declares.
    pub(crate) const fn new() -> Self {
        const ZERO: Point = Point { x: 0, y: 0 };
        Self {
            pos: ZERO,
            size: ZERO,
            offs: ZERO,
            outersize: ZERO,
            diagonal: false,
            freeze: false,
            new_pos: ZERO,
            new_size: ZERO,
            new_outersize: ZERO,
            dirty: 0,
            selstart: ZERO,
            selend: ZERO,
            sizelimit: 0,
            drawstyle: HighLightStyle::HT_NONE,
            next_drawstyle: HighLightStyle::HT_NONE,
            place_mode: HighLightStyle::HT_NONE,
            window_class: WindowClass::from_underlying(0),
            window_number: WindowNumber::from_base(0),
            make_square_red: false,
            redsq: TileIndex::from_base(0),
            select_method: ViewportPlaceMethod::from_underlying(0),
            select_proc: ViewportDragDropSelectionProcess::from_underlying(0),
        }
    }
}
