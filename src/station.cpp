/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station.cpp Implementation of the station base class. */

#include "stdafx.h"
#include "core/pool_func.hpp"
#include "station_base.h"

#include "rust/pool.hpp"
#include "rust/industry_ffi.h"
#include "rust/station_catchment_table.h"
#include "rust/object_resolver_ffi.h"
#include "rust/town_ffi.h"
#include "rust/vehicle_visits_ffi.h"

#include "safeguards.h"

/** The station pool's place in PoolBase's registration, for PoolBase::Clean. */
static RustRecordPoolBase _station_pool_base(PoolType::Normal, openttd_rust_station_pool());

const OpenTTDStationCatchmentServices &GetRustStationCatchmentServices() noexcept
{
	static const OpenTTDStationCatchmentServices services = {
		.industry_tile = &GetIndustryTileServices(),
		.object = &GetRustObjectServices(),
		.shared = &GetRustSharedServices(),
		.town = &GetRustTownServices(),
		.visits = &GetRustVehicleVisits(),
	};
	return services;
}
