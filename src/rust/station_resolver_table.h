/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_resolver_table.h The station resolver service table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_STATION_RESOLVER_TABLE_H
#define RUST_STATION_RESOLVER_TABLE_H
#include "service_defaults.hpp"
#include "station_resolver_ffi.h"
struct OpenTTDStationResolverServices {
	int32_t (*build_date)(BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(build_date);
	uint16_t (*cached_anim_triggers)(BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(cached_anim_triggers);
	uint64_t (*cached_cargo_triggers)(BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(cached_cargo_triggers);
	const OpenTTDCargoStorageServices *cargo;
	const OpenTTDCargoList *(*cargo_owner)(BaseStation *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(cargo_owner);
	TownScopeResolver *(*existing_town)(ResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(existing_town);
	uint8_t (*get_station_tile_random_bits)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_station_tile_random_bits);
	TownScopeResolver *(*make_town)(ResolverObject *, Town *, bool) noexcept OPENTTD_SERVICE_DEFAULT(make_town);
	uint16_t (*random_bits)(BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(random_bits);
	void (*set_random_bits)(BaseStation *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_random_bits);
	void (*set_waiting_random_triggers)(BaseStation *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_waiting_random_triggers);
	const OpenTTDSharedServices *shared;
	uint32_t (*speclist_grfid)(const BaseStation *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(speclist_grfid);
	uint16_t (*speclist_localidx)(const BaseStation *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(speclist_localidx);
	uint8_t (*waiting_random_triggers)(BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(waiting_random_triggers);
};
#endif /* RUST_STATION_RESOLVER_TABLE_H */
