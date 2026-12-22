/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file roadstop_base.h Base class for roadstops. */

#ifndef ROADSTOP_BASE_H
#define ROADSTOP_BASE_H

#include "station_type.h"
#include "tile_type.h"
#include "core/enum_type.hpp"
#include "core/pool_type.hpp"
#include "vehicle_type.h"
#include "rust/road_stop_ffi.h"

/** The bits of a road stop's status. */
enum class RoadStopStatusFlag : uint8_t {
	Bay0Free  = 0, ///< Non-zero when bay 0 is free
	Bay1Free  = 1, ///< Non-zero when bay 1 is free
	BaseEntry = 6, ///< Non-zero when the entries on this road stop are the primary, i.e. the ones to delete
	EntryBusy = 7, ///< Non-zero when roadstop entry is busy
};
using RoadStopStatusFlags = EnumBitSet<RoadStopStatusFlag, uint8_t>;

#include "abi-record-roadstop_base.h"
/* RoadStop, a Stop for a Road Vehicle, is defined in Rust (roadstop_base.rs). */

bool CanAllocateRoadStop();
RoadStop *NewRoadStop(TileIndex tile);

#endif /* ROADSTOP_BASE_H */
