/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file group_cmd.cpp Handling of the engine groups */

#include "stdafx.h"
#include "command_func.h"
#include "train.h"
#include "vehiclelist.h"
#include "vehicle_func.h"
#include "autoreplace_base.h"
#include "autoreplace_func.h"
#include "string_func.h"
#include "company_func.h"
#include "order_backup.h"
#include "group_cmd.h"

#include "table/strings.h"

#include "rust/fleet_group_services.hpp"

#include "safeguards.h"

static RustRecordPoolBase _group_pool_base(PoolType::Normal, openttd_rust_group_pool());

/**
 * Get the number of engines with EngineID id_e in the group with GroupID
 * id_g and its sub-groups.
 * @param company The company the group belongs to
 * @param id_g The GroupID of the group used
 * @param id_e The EngineID of the engine to count
 * @return The number of engines with EngineID id_e in the group
 */
uint GetGroupNumEngines(CompanyID company, GroupID id_g, EngineID id_e)
{
	return openttd_rust_fleet_sum_engines(&FleetGroupServices(), company.base(), id_g.base(), id_e.base());
}

#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDFleetGroupServices.hpp"
bool CheckAbi_group_cmd() { return AbiServicesComplete(FleetGroupServices()); }
