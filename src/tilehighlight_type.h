/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file tilehighlight_type.h Types related to highlighting tiles. */

#ifndef TILEHIGHLIGHT_TYPE_H
#define TILEHIGHLIGHT_TYPE_H

#include "core/geometry_type.hpp"
#include "window_type.h"
#include "tile_type.h"
#include "viewport_type.h"

/** Highlighting draw styles */
enum HighLightStyle : uint16_t {
	HT_NONE      = 0x000, ///< default
	HT_RECT      = 0x010, ///< rectangle (stations, depots, ...)
	HT_POINT     = 0x020, ///< point (lower land, raise land, level land, ...)
	HT_SPECIAL   = 0x030, ///< special mode used for highlighting while dragging (and for tunnels/docks)
	HT_DRAG      = 0x040, ///< dragging items in the depot windows
	HT_LINE      = 0x008, ///< used for autorail highlighting (longer stretches), lower bits: direction
	HT_RAIL      = 0x080, ///< autorail (one piece), lower bits: direction
	HT_VEHICLE   = 0x100, ///< vehicle is accepted as target as well (bitmask)
	HT_DIAGONAL  = 0x200, ///< Also allow 'diagonal rectangles'. Only usable in combination with #HT_RECT or #HT_POINT.
	HT_DRAG_MASK = 0x0F8, ///< Mask for the tile drag-type modes.

	/* lower bits (used with HT_LINE and HT_RAIL):
	 * (see ASCII art in table/autorail.h for a visual interpretation) */
	HT_DIR_X  = 0,     ///< X direction
	HT_DIR_Y  = 1,     ///< Y direction
	HT_DIR_HU = 2,     ///< horizontal upper
	HT_DIR_HL = 3,     ///< horizontal lower
	HT_DIR_VL = 4,     ///< vertical left
	HT_DIR_VR = 5,     ///< vertical right
	HT_DIR_END,        ///< end marker
	HT_DIR_MASK = 0x7, ///< masks the drag-direction
};
DECLARE_ENUM_AS_BIT_SET(HighLightStyle)


#include "abi-record-tilehighlight.h"

/** Metadata about the current highlighting. */
struct TileHighlightData : TileHighlightRecord {
	void Reset();

	bool IsDraggingDiagonal();
	Window *GetCallbackWnd();
};

#endif /* TILEHIGHLIGHT_TYPE_H */
