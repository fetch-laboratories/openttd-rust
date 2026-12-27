/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file tile_cmd.h Generic 'commands' that can be performed on all tiles. */

#ifndef TILE_CMD_H
#define TILE_CMD_H

#include "core/geometry_type.hpp"
#include "command_type.h"
#include "company_type.h"
#include "strings_type.h"
#include "vehicle_type.h"
#include "cargo_type.h"
#include "track_type.h"
#include "tile_map.h"
#include "timer/timer_game_calendar.h"
#include "rust/byte_span_ffi.h"
#include "abi-record-tile_desc.h"

enum class VehicleEnterTileState : uint8_t {
	EnteredStation, ///< The vehicle entered a station
	EnteredWormhole, ///< The vehicle either entered a bridge, tunnel or depot tile (this includes the last tile of the bridge/tunnel)
	CannotEnter, ///< The vehicle cannot enter the tile
};

using VehicleEnterTileStates = EnumBitSet<VehicleEnterTileState, uint8_t>;

/** Tile information, used while rendering the tile */
struct TileInfo : Coord3D<int> {
	Slope tileh;    ///< Slope of the tile
	TileIndex tile; ///< Tile index
};

/** Tile description for the 'land area information' tool, Rust's record (`tile_cmd.rs`). */
struct TileDesc : OpenTTDTileDesc {
	TileDesc() : OpenTTDTileDesc{} { this->build_date = CalendarTime::INVALID_DATE; }
};

/**
 * Tile callback function signature for drawing a tile and its contents to the screen
 * @param ti Information about the tile to draw
 */
typedef void DrawTileProc(TileInfo *ti);

/**
 * Set of callback functions for performing tile operations of a given tile type.
 * @see TileType
 */
struct TileTypeProcs {
	DrawTileProc *draw_tile_proc; ///< Called to render the tile and its contents to the screen
};

extern const TileTypeProcs * const _tile_type_procs[16];

TrackStatus GetTileTrackStatus(TileIndex tile, TransportType mode, uint sub_mode, DiagDirection side = INVALID_DIAGDIR);
VehicleEnterTileStates VehicleEnterTile(Vehicle *v, TileIndex tile, int x, int y);
void ChangeTileOwner(TileIndex tile, Owner old_owner, Owner new_owner);

/* The faces of `tile_cmd.rs`: the first two for the land information window, the last for console fixtures. */
extern "C" void openttd_rust_get_tile_desc(uint32_t tile, OpenTTDTileDesc *td);
extern "C" void openttd_rust_add_accepted_cargo(uint32_t tile, uint32_t *acceptance, uint64_t *always_accepted);
extern "C" void openttd_rust_add_produced_cargo(uint32_t tile, uint32_t *produced);
inline void GetTileDesc(TileIndex tile, TileDesc &td) { openttd_rust_get_tile_desc(tile.base(), &td); }
inline void AddAcceptedCargo(TileIndex tile, CargoArray &acceptance, CargoTypes *always_accepted) { openttd_rust_add_accepted_cargo(tile.base(), acceptance.data(), always_accepted); }
inline void AddProducedCargo(TileIndex tile, CargoArray &produced) { openttd_rust_add_produced_cargo(tile.base(), produced.data()); }

/**
 * Test if a tile may be animated.
 * @param tile Tile to test.
 * @returns True iff the type of the tile has a handler for tile animation.
 */
extern "C" uint8_t openttd_rust_may_animate_abi(uint32_t);
extern "C++" inline bool openttd_rust_may_animate(uint32_t a0) { return openttd_rust_may_animate_abi(a0) != 0; }
inline bool MayAnimateTile(TileIndex tile) { return openttd_rust_may_animate(tile.base()); }

#endif /* TILE_CMD_H */
