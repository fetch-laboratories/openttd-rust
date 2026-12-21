/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_service_table.h The station service tables C++ fills for Rust; only the C++ that fills or calls them includes this header. */
#ifndef RUST_STATION_SERVICE_TABLE_H
#define RUST_STATION_SERVICE_TABLE_H
#include "service_defaults.hpp"
#include "environment_table.h"
#include "station_service_ffi.h"
struct OpenTTDStationServices {
	Station *(*as_station)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(as_station);
	const OpenTTDLiveGraphServices *graphs;
	OpenTTDLoadingStation (*station)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(station);
	uint8_t (*station_owner)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(station_owner);
	OpenTTDStationExclusivity (*station_exclusivity)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(station_exclusivity);
	OpenTTDBaseStation * (*get)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(get);
	OpenTTDStationService * (*owner)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(owner);
	size_t (*pool_size)() noexcept OPENTTD_SERVICE_DEFAULT(pool_size);
	OpenTTDEnvironmentServices environment;
	uint8_t (*facilities)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(facilities);
	bool (*is_station)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(is_station);
	bool (*town_statue)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(town_statue);
	bool (*packet_available)() noexcept OPENTTD_SERVICE_DEFAULT(packet_available);
	void (*rating_redraw)(OpenTTDBaseStation *, bool) noexcept OPENTTD_SERVICE_DEFAULT(rating_redraw);
	void (*delete_station)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(delete_station);

	void (*append_packet)(OpenTTDBaseStation *, uint8_t, uint32_t, OpenTTDCargoSource) noexcept OPENTTD_SERVICE_DEFAULT(append_packet);
	void (*station_list_invalidation)(OpenTTDBaseStation *, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(station_list_invalidation);

	void (*mark_tiles)(OpenTTDBaseStation *, bool) noexcept OPENTTD_SERVICE_DEFAULT(mark_tiles);
	const OpenTTDCargoRegistryServices *cargo_registry;
	const OpenTTDSharedServices *shared;
};

struct GoodsEntry;
struct OpenTTDStationResolverServices;
struct OpenTTDVehicleResolverServices;
struct OpenTTDStationLinks {
	const OpenTTDLiveGraphServices *graphs;
	bool (*automatic_distribution)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(automatic_distribution);
	OpenTTDOrderList * (*order_list)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(order_list);
	size_t (*order_pool_size)() noexcept OPENTTD_SERVICE_DEFAULT(order_pool_size);
	const GoodsEntry *(*goods_entry)(BaseStation *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(goods_entry);
	OpenTTDCargoList *(*get_or_create_data_cargo)(OpenTTDStation *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(get_or_create_data_cargo);
	const OpenTTDStationResolverServices *station_resolver;
	const OpenTTDVehicleResolverServices *vehicle_resolver;
};
#endif /* RUST_STATION_SERVICE_TABLE_H */
