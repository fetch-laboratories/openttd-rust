/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file yapf_rail.cpp The rail pathfinding. */

#include "../../stdafx.h"

#include "yapf.h"
#include "../../fileio_type.h"

#include "../../safeguards.h"

#include "../../rust/rail_yapf_ffi.h"

void YapfRailDumpState(OpenTTDByteSpan dmp1, OpenTTDByteSpan dmp2) noexcept
{
	auto f1 = FileHandle::Open("yapf1.txt"sv, "wt");
	auto f2 = FileHandle::Open("yapf2.txt"sv, "wt");
	assert(f1.has_value());
	assert(f2.has_value());
	fwrite(dmp1.data, 1, dmp1.size, *f1);
	fwrite(dmp2.data, 1, dmp2.size, *f2);
}

void YapfNotifyTrackLayoutChange(TileIndex tile, Track track)
{
	openttd_rust_rail_invalidate(tile.base(), track);
}
