/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_tilelist.cpp Implementation of ScriptTileList and friends. */

#include "../../stdafx.h"
#include "script_tilelist.hpp"

#include "../../safeguards.h"

bool ScriptTileList::SaveObject(HSQUIRRELVM vm)
{
	sq_pushstring(vm, "TileList");
	if (!ScriptList::SaveObject(vm)) return false;
	sq_remove(vm, -2);
	return true;
}

ScriptObject *ScriptTileList::CloneObject()
{
	ScriptTileList *clone = new ScriptTileList();
	clone->CopyList(this);
	return clone;
}
