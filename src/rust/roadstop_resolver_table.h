/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file roadstop_resolver_table.h The road stop table C++ fills for `newgrf_roadstop.rs`. */
#ifndef RUST_ROADSTOP_RESOLVER_TABLE_H
#define RUST_ROADSTOP_RESOLVER_TABLE_H
#include "services_ffi.h"
#include "roadstop_resolver_ffi.h"
struct Town;
struct OpenTTDRoadStopResolverServices {
	TownScopeResolver *(*existing_town)(ResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(existing_town);
	bool (*is_custom_road_stop_spec_index)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(is_custom_road_stop_spec_index);
	TownScopeResolver *(*make_town)(ResolverObject *, Town *, bool) noexcept OPENTTD_SERVICE_DEFAULT(make_town);
	const OpenTTDSharedServices *shared;
};
const OpenTTDRoadStopResolverServices &GetRoadStopResolverServices() noexcept;
extern "C" const OpenTTDRoadStopResolverServices *openttd_rust_roadstop_resolver_exchange(const OpenTTDRoadStopResolverServices *);
#endif
