/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services_rail.h Canonical inline rail-map reads for native consumers. */
#ifndef RUST_SERVICES_RAIL_H
#define RUST_SERVICES_RAIL_H
#include <type_traits>
#include "signal_ffi.h"
#include "environment_services.h"
#include "../rail_map.h"
#include "../rail.h"
#include "../road_map.h"
#include "../station_map.h"
#include "../tunnelbridge_map.h"
#include "../tunnel_map.h"
#include "../landscape.h"
#include "../water_map.h"
#include "../depot_map.h"
#include "../tunnelbridge.h"
#include "../pbs.h"
#include "../pathfinder/follow_track.hpp"

inline OpenTTDSignalContext GetRustSignalContext() noexcept
{
	return {&GetRustSharedServices(), &GetRustSignalServices()};
}

/* Rail command, depot and crossing leaves (rail_cmd.rs). */
inline void RustSetRailCostMultiplier(RailTypeInfo *info, uint16_t value) noexcept { info->cost_multiplier = value; }
inline bool RustRail90Disallowed(uint8_t a, uint8_t b, bool def) noexcept { return Rail90DegTurnDisallowed(static_cast<RailType>(a), static_cast<RailType>(b), def); }
inline bool RustShowTrackReservation() noexcept { return _settings_client.gui.show_track_reservation; }

static_assert(TRACK_END == 6);
#endif /* RUST_SERVICES_RAIL_H */
