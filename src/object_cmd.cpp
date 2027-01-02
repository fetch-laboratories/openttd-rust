/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file object_cmd.cpp Handling of object tiles. */

#include "stdafx.h"
#include "town.h"
#include "newgrf_object.h"
#include "timer/timer_game_calendar.h"

#include "rust/command_services.h"
#include "rust/company_adapter.h"
#include "rust/environment_services.h"
#include "rust/object_ffi.h"
#include "rust/pool.hpp"
#include "rust/town_ffi.h"

#include "safeguards.h"

/** The object pool's place in PoolBase's registration, for PoolBase::Clean. */
static RustRecordPoolBase _object_pool_base(PoolType::Normal, openttd_rust_object_pool());

const OpenTTDObjectServices &GetRustObjectServices() noexcept
{
	static_assert(to_underlying(ObjectAnimationTrigger::Built) == 0 && to_underlying(ObjectAnimationTrigger::TileLoop) == 1 && to_underlying(ObjectAnimationTrigger::TileLoopNorth) == 2);
	static_assert(NUM_OBJECTS == 64000 && OBJECT_HQ == 4 && OBJECT_OWNED_LAND == 3 && OBJECT_STATUE == 2);
	static_assert(sizeof(ObjectFlags) == sizeof(uint16_t) && sizeof(ObjectCallbackMasks) == sizeof(uint8_t) && sizeof(ObjectAnimationTriggers) == sizeof(uint16_t) && sizeof(LandscapeTypes) == sizeof(uint8_t));
	static_assert(sizeof(TimerGameCalendar::Date) == sizeof(int32_t) && sizeof(ObjectID) == sizeof(uint32_t) && sizeof(ObjectType) == sizeof(uint16_t));
	static const OpenTTDObjectServices services{
		.command = &GetRustCommandServices(),
		.company = &GetRustCompanyServices(),
		.cost = &GetRustCommandCostServices(),
		.shared = &GetRustSharedServices(),
		.towns = &GetRustTownServices(),
	};
	return services;
}
