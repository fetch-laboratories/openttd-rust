/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file roadstop.cpp Implementation of the roadstop base class. */

#include "stdafx.h"
#include "roadstop_base.h"
#include "rust/pool.hpp"
#include "rust/services_ffi.h"

#include "safeguards.h"

/** The road stop pool's place in PoolBase's registration, for PoolBase::Clean. */
static RustRecordPoolBase _roadstop_pool_base(PoolType::Normal, openttd_rust_road_stop_pool());

/** Whether another road stop fits in the pool (RoadStop::CanAllocateItem). */
bool CanAllocateRoadStop() { return openttd_rust_pool_can_allocate(openttd_rust_road_stop_pool(), 1) != 0; }
/** A new road stop at @a tile, with both bays free. */
RoadStop *NewRoadStop(TileIndex tile) { return openttd_rust_road_stop_new(&GetRustSharedServices(), tile.base()); }
