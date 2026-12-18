/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_tile.cpp Implementation of ScriptTile. */

#include "../../stdafx.h"
#include "script_tile.hpp"
#include "script_town.hpp"
#include "../../landscape_cmd.h"
#include "../../terraform_cmd.h"
#include "../../tree_cmd.h"

#include "../../safeguards.h"

/* static */ SQInteger ScriptTile::GetCargoAcceptance(TileIndex tile, CargoType cargo_type, SQInteger width, SQInteger height, SQInteger radius)
{
	return openttd_rust_script_tile_cargo_acceptance(&GetRustScriptHostServices(), tile.base(), cargo_type, width, height, radius);
}

/* static */ SQInteger ScriptTile::GetCargoProduction(TileIndex tile, CargoType cargo_type, SQInteger width, SQInteger height, SQInteger radius)
{
	return openttd_rust_script_tile_cargo_production(&GetRustScriptHostServices(), tile.base(), cargo_type, width, height, radius);
}

/* static */ bool ScriptTile::RaiseTile(TileIndex tile, Slope slope)
{
	return ScriptObject::DoPlanned<CMD_TERRAFORM_LAND>(nullptr, &openttd_rust_script_tile_raise_tile, tile.base(), static_cast<uint32_t>(slope));
}

/* static */ bool ScriptTile::LowerTile(TileIndex tile, Slope slope)
{
	return ScriptObject::DoPlanned<CMD_TERRAFORM_LAND>(nullptr, &openttd_rust_script_tile_lower_tile, tile.base(), static_cast<uint32_t>(slope));
}

/* static */ bool ScriptTile::LevelTiles(TileIndex start_tile, TileIndex end_tile)
{
	return ScriptObject::DoPlanned<CMD_LEVEL_LAND>(nullptr, &openttd_rust_script_tile_level_tiles, start_tile.base(), end_tile.base());
}

/* static */ bool ScriptTile::DemolishTile(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_LANDSCAPE_CLEAR>(nullptr, &openttd_rust_script_tile_demolish_tile, tile.base());
}

/* static */ bool ScriptTile::PlantTree(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_PLANT_TREE>(nullptr, &openttd_rust_script_tile_plant_tree, tile.base());
}

/* static */ bool ScriptTile::PlantTreeRectangle(TileIndex tile, SQInteger width, SQInteger height)
{
	return ScriptObject::DoPlanned<CMD_PLANT_TREE>(nullptr, &openttd_rust_script_tile_plant_tree_rectangle, tile.base(), width, height);
}

/* static */ bool ScriptTile::IsWithinTownInfluence(TileIndex tile, TownID town_id)
{
	return ScriptTown::IsWithinTownInfluence(town_id, tile);
}

/* static */ TownID ScriptTile::GetTownAuthority(TileIndex tile)
{
	return TownID{openttd_rust_script_tile_town_authority(&GetRustScriptHostServices(), tile.base())};
}

/* static */ TownID ScriptTile::GetClosestTown(TileIndex tile)
{
	return TownID{openttd_rust_script_tile_closest_town(&GetRustScriptHostServices(), tile.base())};
}
