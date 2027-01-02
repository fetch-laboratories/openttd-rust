/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file roadstop_resolver_table.h The road stop table C++ fills for `newgrf_roadstop.rs`. */
#ifndef RUST_ROADSTOP_RESOLVER_TABLE_H
#define RUST_ROADSTOP_RESOLVER_TABLE_H
#include "services_ffi.h"
struct OpenTTDRoadStopResolverServices {
	const OpenTTDSharedServices *shared;
};
const OpenTTDRoadStopResolverServices &GetRoadStopResolverServices() noexcept;
extern "C" const OpenTTDRoadStopResolverServices *openttd_rust_roadstop_resolver_exchange(const OpenTTDRoadStopResolverServices *);
#endif
