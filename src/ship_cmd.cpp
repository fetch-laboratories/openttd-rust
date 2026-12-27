/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file ship_cmd.cpp Handling of ships. */

#include "stdafx.h"
#include "ship.h"
#include "landscape.h"
#include "timetable.h"
#include "news_func.h"
#include "company_func.h"
#include "depot_base.h"
#include "station_base.h"
#include "newgrf_engine.h"
#include "strings_func.h"
#include "window_func.h"
#include "timer/timer_game_calendar.h"
#include "timer/timer_game_economy.h"
#include "vehicle_func.h"
#include "ai/ai.hpp"
#include "game/game.hpp"
#include "engine_base.h"
#include "company_base.h"
#include "tunnelbridge_map.h"
#include "zoom_func.h"
#include "industry.h"
#include "industry_map.h"
#include "ship_cmd.h"

#include "table/strings.h"

#include <unordered_set>

#include "rust/orders_ffi.h"
#include "rust/services_ffi.h"
#include "rust/vehicle_services.h"
#include "safeguards.h"

static void GetShipIcon(EngineID engine, EngineImageType image_type, VehicleSpriteSeq *result)
{
	openttd_rust_ship_icon(&GetRustVehicleResolverServices(), engine.base(), image_type, result);
}

void DrawShipEngine(int left, int right, int preferred_x, int y, EngineID engine, PaletteID pal, EngineImageType image_type)
{
	VehicleSpriteSeq seq;
	GetShipIcon(engine, image_type, &seq);

	Rect rect;
	seq.GetBounds(&rect);
	preferred_x = Clamp(preferred_x,
			left - UnScaleGUI(rect.left),
			right - UnScaleGUI(rect.right));

	seq.Draw(preferred_x, y, pal, pal == PALETTE_CRASH);
}

/**
 * Get the size of the sprite of a ship sprite heading west (used for lists).
 * @param engine The engine to get the sprite from.
 * @param[out] width The width of the sprite.
 * @param[out] height The height of the sprite.
 * @param[out] xoffs Number of pixels to shift the sprite to the right.
 * @param[out] yoffs Number of pixels to shift the sprite downwards.
 * @param image_type Context the sprite is used in.
 */
void GetShipSpriteSize(EngineID engine, uint &width, uint &height, int &xoffs, int &yoffs, EngineImageType image_type)
{
	VehicleSpriteSeq seq;
	GetShipIcon(engine, image_type, &seq);

	Rect rect;
	seq.GetBounds(&rect);

	width  = UnScaleGUI(rect.Width());
	height = UnScaleGUI(rect.Height());
	xoffs  = UnScaleGUI(rect.left);
	yoffs  = UnScaleGUI(rect.top);
}

void Ship::UpdateDeltaXY()
{
	static constexpr SpriteBounds ship_bounds[DIR_END] = {
		{{ -3,  -3, 0}, { 6,  6, 6}, {}}, // N
		{{-16,  -3, 0}, {32,  6, 6}, {}}, // NE
		{{ -3,  -3, 0}, { 6,  6, 6}, {}}, // E
		{{ -3, -16, 0}, { 6, 32, 6}, {}}, // SE
		{{ -3,  -3, 0}, { 6,  6, 6}, {}}, // S
		{{-16,  -3, 0}, {32,  6, 6}, {}}, // SW
		{{ -3,  -3, 0}, { 6,  6, 6}, {}}, // W
		{{ -3, -16, 0}, { 6, 32, 6}, {}}, // NW
	};

	this->bounds = ship_bounds[this->GetRotation()];

	if (this->GetDirection() != this->GetRotation()) {
		/* If we are rotating, then it is possible the ship was moved to its next position. In that
		 * case, because we are still showing the old direction, the ship will appear to glitch sideways
		 * slightly. We can work around this by applying an additional offset to make the ship appear
		 * where it was before it moved. */
		this->bounds.origin.x -= this->Record().x_pos - this->GetRotationX();
		this->bounds.origin.y -= this->Record().y_pos - this->GetRotationY();
	}
}


void Ship::SetDestTile(TileIndex tile)
{
	openttd_rust_ship_destination(RustVehicle(this), tile.base());
}



#include "rust/ship_control_services.h"

#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDShipLeaves.hpp"
bool CheckAbi_ship_cmd() { return AbiServicesComplete(GetRustShipServices()); }
