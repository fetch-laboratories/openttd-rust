/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_house.cpp Implementation of NewGRF houses. */

#include "stdafx.h"
#include "debug.h"
#include "landscape.h"
#include "newgrf_badge.h"
#include "newgrf_house.h"
#include "newgrf_spritegroup.h"
#include "newgrf_town.h"
#include "company_func.h"
#include "company_base.h"
#include "town.h"
#include "genworld.h"
#include "newgrf_cargo.h"
#include "station_base.h"
#include "viewport_func.h"
#include "rust/house_ffi.h"
#include "rust/house_resolver_table.h"
#include "rust/services_newgrf.h"
#include "rust/town_command_ffi.h"
#include "rust/environment_services.h"

#include "safeguards.h"

const OpenTTDHouseResolverServices &GetHouseResolverServices() noexcept
{
	static const OpenTTDHouseResolverServices services{
		.shared = &GetRustSharedServices(),
		.towns = &GetRustTownServices(),
	};
	return services;
}
