/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

#include "command_cost_services.h"
#include "engine_services.h"
#include "fleet_table.h"
#include "services_ffi.h"
#include "shared_services_table.h"
#include "vehicle_refit_ffi.h"
#include "vehicle_services.h"

/* The tables of the Rust autoreplace bodies and the native bodies they call that are not
 * ported. Every callback is noexcept and holds no Rust state across its call. */
static const OpenTTDFleetTransactionServices _fleet_transaction_services{
	.build = []() noexcept { return &GetRustVehicleBuildServices(); },
	.capabilities = &GetRustEngineCapabilitiesServices(),
	.commands = &GetRustCommandServices(),
	.vehicles = &GetRustVehicleServices(),
};
