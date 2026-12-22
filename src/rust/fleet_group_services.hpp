/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

#include "fleet_table.h"
#include "vehicle_services.h"
#include "vehicle_transaction_ffi.h"

/* The group table: the EngineRenew pool operations and Vehicle::IsEngineCountable, a native predicate
 * over the vehicle record's type and subtype. All wrappers are noexcept. */
static void FleetGroup_renew_delete(EngineRenew *shell) noexcept { delete shell; }
static FleetRenewFields *FleetGroup_renew_new() noexcept { return &(new EngineRenew())->Record(); }
static FleetRenewFields *FleetGroup_renew_new_at(uint16_t index) noexcept { return &(new (EngineRenewID(index)) EngineRenew())->Record(); }
static bool FleetGroup_is_engine_countable(OpenTTDVehicle *v) noexcept { return VehicleOf(v)->IsEngineCountable(); }
const OpenTTDFleetGroupServices &FleetGroupServices()
{
	static const OpenTTDFleetGroupServices services{
		.selection = []() noexcept { return &GetRustVehicleSelectionServices(); },
		.shared = &GetRustSharedServices(),
		.vehicles = &GetRustVehicleServices(),
		.renew_delete = FleetGroup_renew_delete,
		.renew_new = FleetGroup_renew_new,
		.renew_new_at = FleetGroup_renew_new_at,
		.renew_pool = &_enginerenew_pool.descriptor,
		.is_engine_countable = FleetGroup_is_engine_countable,
	};
	return services;
}
