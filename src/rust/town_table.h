/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file town_table.h The town service tables C++ fills for Rust; only the C++ that fills or calls them includes this header. */
#ifndef RUST_TOWN_TABLE_H
#define RUST_TOWN_TABLE_H
#include "service_defaults.hpp"
#include "environment_table.h"
#include "town_ffi.h"
struct OpenTTDTownAuthorityServices {
	uint16_t (*town_index)(const OpenTTDTownHandle *) noexcept OPENTTD_SERVICE_DEFAULT(town_index);
};
struct OpenTTDTownLeaves {
	const OpenTTDSharedServices *shared;
	uint32_t (*map_log_x)() noexcept OPENTTD_SERVICE_DEFAULT(map_log_x);
	OpenTTDEnvironmentServices environment;
	uint8_t (*climate)() noexcept OPENTTD_SERVICE_DEFAULT(climate);
	OpenTTDTownRoadChoice (*road_info)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(road_info);
	void (*dirty_authority)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(dirty_authority);
	void (*dirty_town)(uint32_t town) noexcept OPENTTD_SERVICE_DEFAULT(dirty_town);
	int64_t (*terraform_price)() noexcept OPENTTD_SERVICE_DEFAULT(terraform_price);
	void (*set_road_town)(uint32_t tile, uint32_t town) noexcept OPENTTD_SERVICE_DEFAULT(set_road_town);
	uint32_t (*exchange_company)(uint32_t company) noexcept OPENTTD_SERVICE_DEFAULT(exchange_company);
	void (*make_house)(uint32_t tile, uint32_t town, uint32_t house, uint32_t construction) noexcept OPENTTD_SERVICE_DEFAULT(make_house);

	void (*update_virt)(Town *) noexcept OPENTTD_SERVICE_DEFAULT(update_virt);
	bool (*build_bridge)(uint32_t tile, uint32_t end, uint32_t bridge, uint32_t road_type, uint32_t execute) noexcept OPENTTD_SERVICE_DEFAULT(build_bridge);
	bool (*build_tunnel)(uint32_t tile, uint32_t road_type, uint32_t execute) noexcept OPENTTD_SERVICE_DEFAULT(build_tunnel);
	const OpenTTDHouseServices *houses;
};
#endif /* RUST_TOWN_TABLE_H */
