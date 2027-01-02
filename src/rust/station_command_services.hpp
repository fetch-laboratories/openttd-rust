/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_command_services.hpp Native leaves for station construction. */
#ifndef RUST_STATION_COMMAND_SERVICES_HPP
#define RUST_STATION_COMMAND_SERVICES_HPP
#include "services_rail.h"
#include "company_services.h"
#include "station_command_table.h"

const OpenTTDStationCommandServices &GetRustStationCommandServices() noexcept
{
	static const OpenTTDStationCommandServices services{
		.aircraft = &GetRustAircraftLeaves(),
		.airport_runtime = &GetAirportResolverServices(),
		.command = &GetRustCommandServices(),
		.cost = &GetRustCommandCostServices(),
		.links = &_rust_station_links,
		.rail = &GetRustRailCommandServices(),
		.shared = &GetRustSharedServices(),
		.train = &GetTrainServices(),
		.vehicle = &GetRustVehicleServices(),
	};
	return services;
}
#endif /* RUST_STATION_COMMAND_SERVICES_HPP */
