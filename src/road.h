/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file road.h Road specific functions. */

#ifndef ROAD_H
#define ROAD_H

#include "rust/road_cost_ffi.h"

#include "road_type.h"
#include "gfx_type.h"
#include "strings_type.h"
#include "timer/timer_game_calendar.h"
#include "core/enum_type.hpp"
#include "newgrf.h"
#include "newgrf_badge_type.h"
#include "economy_func.h"

/** Roadtype flag bit numbers. */
enum class RoadTypeFlag : uint8_t {
	Catenary        = 0, ///< Bit number for adding catenary
	NoLevelCrossing = 1, ///< Bit number for disabling level crossing
	NoHouses        = 2, ///< Bit number for setting this roadtype as not house friendly
	Hidden          = 3, ///< Bit number for hidden from construction.
	TownBuild       = 4, ///< Bit number for allowing towns to build this roadtype.
};
using RoadTypeFlags = EnumBitSet<RoadTypeFlag, uint8_t>;

struct SpriteGroup;

/** Sprite groups for a roadtype. */
enum RoadTypeSpriteGroup : uint8_t {
	ROTSG_CURSORS,        ///< Optional: Cursor and toolbar icon images
	ROTSG_OVERLAY,        ///< Optional: Images for overlaying track
	ROTSG_GROUND,         ///< Required: Main group of ground images
	ROTSG_TUNNEL,         ///< Optional: Ground images for tunnels
	ROTSG_CATENARY_FRONT, ///< Optional: Catenary front
	ROTSG_CATENARY_BACK,  ///< Optional: Catenary back
	ROTSG_BRIDGE,         ///< Required: Bridge surface images
	ROTSG_reserved2,      ///<           Placeholder, if we need specific level crossing sprites.
	ROTSG_DEPOT,          ///< Optional: Depot images
	ROTSG_reserved3,      ///<           Placeholder, if we add road fences (for highways).
	ROTSG_ROADSTOP,       ///< Required: Bay stop surface
	ROTSG_ONEWAY,         ///< Optional: One-way indicator images
	ROTSG_END,
};

#include "rust/rust_vector.h"
#include "abi-record-road_type_info.h"

/** The members are the Rust record's (OpenTTDRoadTypeInfo, road.rs); this adds no data. */
class RoadTypeInfo : public OpenTTDRoadTypeInfo {
public:
	inline bool UsesOverlay() const
	{
		return this->group[ROTSG_GROUND] != nullptr;
	}

	RoadType Index() const;
};
static_assert(sizeof(RoadTypeInfo) == sizeof(OpenTTDRoadTypeInfo) && alignof(RoadTypeInfo) == alignof(OpenTTDRoadTypeInfo));

extern RoadTypeInfo (&_roadtypes)[ROADTYPE_END];

/**
 * Get the mask for road types of the given RoadTramType.
 * @param rtt RoadTramType.
 * @return Mask of road types for RoadTramType.
 */
inline RoadTypes GetMaskForRoadTramType(RoadTramType rtt)
{
	extern RoadTypes &_roadtypes_road;
	extern RoadTypes &_roadtypes_tram;
	return rtt == RTT_ROAD ? _roadtypes_road : _roadtypes_tram;
}

inline bool RoadTypeIsRoad(RoadType roadtype)
{
	return GetMaskForRoadTramType(RTT_ROAD).Test(roadtype);
}

inline bool RoadTypeIsTram(RoadType roadtype)
{
	return GetMaskForRoadTramType(RTT_TRAM).Test(roadtype);
}

inline RoadTramType GetRoadTramType(RoadType roadtype)
{
	return RoadTypeIsTram(roadtype) ? RTT_TRAM : RTT_ROAD;
}

/**
 * Returns a pointer to the Roadtype information for a given roadtype
 * @param roadtype the road type which the information is requested for
 * @return The pointer to the RoadTypeInfo
 */
inline const RoadTypeInfo *GetRoadTypeInfo(RoadType roadtype)
{
	assert(roadtype < ROADTYPE_END);
	return &_roadtypes[roadtype];
}

/**
 * Checks if an engine of the given RoadType got power on a tile with a given
 * RoadType. This would normally just be an equality check, but for electrified
 * roads (which also support non-electric vehicles).
 * @param  enginetype The RoadType of the engine we are considering.
 * @param  tiletype   The RoadType of the tile we are considering.
 * @return Whether the engine got power on this tile.
 */
inline bool HasPowerOnRoad(RoadType enginetype, RoadType tiletype)
{
	return GetRoadTypeInfo(enginetype)->powered_roadtypes.Test(tiletype);
}

/**
 * Returns the cost of building the specified roadtype.
 * @param roadtype The roadtype being built.
 * @return The cost multiplier.
 */
inline Money RoadBuildCost(RoadType roadtype)
{
	return openttd_rust_road_build_cost(roadtype);
}

void ResolveRoadTypeGUISprites(RoadTypeInfo *rti);
RoadType GetRoadTypeByLabel(RoadTypeLabel label, bool allow_alternate_labels = true);

extern RustVector<RoadType> &_sorted_roadtypes;
extern RoadTypes &_roadtypes_hidden_mask;

#endif /* ROAD_H */
