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
#include "string_func.h"
#include "company_func.h"
#include "order_backup.h"
#include "group_cmd.h"

#include "table/strings.h"

#include "rust/fleet_group_services.hpp"

#include "safeguards.h"

static RustRecordPoolBase _enginerenew_pool_base(PoolType::Normal, openttd_rust_engine_renew_pool());
static RustRecordPoolBase _group_pool_base(PoolType::Normal, openttd_rust_group_pool());

#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDFleetGroupServices.hpp"
bool CheckAbi_group_cmd() { return AbiServicesComplete(FleetGroupServices()); }
