/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_resolver_table.h The station resolver service table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_STATION_RESOLVER_TABLE_H
#define RUST_STATION_RESOLVER_TABLE_H
#include "service_defaults.hpp"
#include "station_resolver_ffi.h"
struct OpenTTDStationResolverServices {
	const OpenTTDCargoStorageServices *cargo;
	TownScopeResolver *(*existing_town)(ResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(existing_town);
	TownScopeResolver *(*make_town)(ResolverObject *, Town *, bool) noexcept OPENTTD_SERVICE_DEFAULT(make_town);
	const OpenTTDSharedServices *shared;
};
#endif /* RUST_STATION_RESOLVER_TABLE_H */
