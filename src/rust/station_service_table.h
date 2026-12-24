/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_service_table.h The station service tables C++ fills for Rust; only the C++ that fills or calls them includes this header. */
#ifndef RUST_STATION_SERVICE_TABLE_H
#define RUST_STATION_SERVICE_TABLE_H
#include "service_defaults.hpp"
#include "environment_table.h"
#include "station_service_ffi.h"
struct OpenTTDStationServices {
	const OpenTTDLiveGraphServices *graphs;
	OpenTTDEnvironmentServices environment;
	void (*delete_station)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(delete_station);


	const OpenTTDSharedServices *shared;
};

struct OpenTTDStationResolverServices;
struct OpenTTDVehicleResolverServices;
struct OpenTTDStationLinks {
	const OpenTTDLiveGraphServices *graphs;
	const OpenTTDStationResolverServices *station_resolver;
	const OpenTTDVehicleResolverServices *vehicle_resolver;
};
#endif /* RUST_STATION_SERVICE_TABLE_H */
