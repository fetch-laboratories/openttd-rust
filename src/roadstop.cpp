/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file roadstop.cpp Implementation of the roadstop base class. */

#include "stdafx.h"
#include "roadveh.h"
#include "core/container_func.hpp"
#include "roadstop_base.h"
#include "station_base.h"
#include "vehicle_func.h"
#include "rust/pool.hpp"
#include "rust/services_road.h"
#include "rust/services_station.h"
#include "rust/vehicle_services.h"

#include "safeguards.h"

/** The road stop pool's place in PoolBase's registration, for PoolBase::Clean. */
static RustRecordPoolBase _roadstop_pool_base(PoolType::Normal, openttd_rust_road_stop_pool());

/** Whether another road stop fits in the pool (RoadStop::CanAllocateItem). */
bool CanAllocateRoadStop() { return openttd_rust_pool_can_allocate(openttd_rust_road_stop_pool(), 1) != 0; }
/** A new road stop at @a tile, with both bays free. */
RoadStop *NewRoadStop(TileIndex tile) { return openttd_rust_road_stop_new(&GetRustSharedServices(), tile.base()); }


static constinit const OpenTTDRoadStopServices _rust_road_stop_services{
	.primary = [](uint32_t tile, RoadStopType type) noexcept { return Station::GetByTile(TileIndex{tile})->GetPrimaryRoadStop(type); },
	.head = [](OpenTTDBaseStation *handle, bool truck) noexcept { const Station *st = Station::From(handle->shell); return truck ? st->truck_stops : st->bus_stops; },
	.is_bus = RustVehicleRead<bool, RustRoadIsBus>,
};

const OpenTTDRoadStopServices &GetRustRoadStopServices() noexcept
{
	return _rust_road_stop_services;
}

#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDRoadStopServices.hpp"
bool CheckAbi_roadstop() { return AbiServicesComplete(GetRustRoadStopServices()); }
