/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file engine.cpp Base for all engine handling. */

#include "stdafx.h"
#include "core/container_func.hpp"
#include "company_func.h"
#include "command_func.h"
#include "aircraft.h"
#include "newgrf.h"
#include "newgrf_engine.h"
#include "strings_func.h"
#include "core/random_func.hpp"
#include "window_func.h"
#include "string_func.h"
#include "ai/ai.hpp"
#include "core/pool_func.hpp"
#include "engine_func.h"
#include "engine_base.h"
#include "company_base.h"
#include "vehicle_func.h"
#include "articulated_vehicles.h"
#include "error.h"
#include "engine_base.h"
#include "timer/timer.h"
#include "timer/timer_game_tick.h"
#include "timer/timer_game_calendar.h"

#include "table/strings.h"

#include "rust/engine_adapter.hpp"
#include "rust/engine_capabilities_services.hpp"

#include "rust/engine_loading_ffi.h"
#include "rust/command_cost_services.h"

#include "rust/clock_ffi.h"

#include "safeguards.h"

EnginePool _engine_pool("Engine");


Engine::Engine(VehicleType type, uint16_t local_id) : record(_engine_pool, this->index.base(), this, openttd_rust_engine_new())
{
	this->record->index = this->index;
	openttd_rust_engine_construct(this->record.get(), type, local_id);
}

#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDEngineServices.hpp"
#include "abi-visit-OpenTTDEngineLoadingServices.hpp"
#include "abi-visit-OpenTTDTypeAvailabilityServices.hpp"
bool CheckAbi_engine() { return AbiServicesComplete(GetRustEngineLoadingServices()) && AbiServicesComplete(EngineServices()) && AbiServicesComplete(GetRustTypeAvailabilityServices()); }
