/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file linkgraph_schedule_table.h The link graph schedule table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_LINKGRAPH_SCHEDULE_TABLE_H
#define RUST_LINKGRAPH_SCHEDULE_TABLE_H
#include "linkgraph_schedule_ffi.h"
#include "service_defaults.hpp"

struct OpenTTDCargoRegistryServices;
struct OpenTTDLiveGraphServices;
struct OpenTTDSharedServices;
struct RustPoolCore;
/** What the scheduler reaches of C++. Leaves are noexcept; panics abort. */
struct OpenTTDScheduleServices {
	const OpenTTDCargoRegistryServices *cargo;
	void (OPENTTD_RUST_CALL *destroy_job)(OpenTTDLinkGraphJobRecord *) noexcept OPENTTD_SERVICE_DEFAULT(destroy_job);
	const OpenTTDLiveGraphServices *graphs;
	/* Canonical member address: load at game entry, after construction and before teardown. */
	RustPoolCore *const *job_pool;
	OpenTTDLinkGraphJobRecord *(OPENTTD_RUST_CALL *new_job)(const OpenTTDLiveGraph *) noexcept OPENTTD_SERVICE_DEFAULT(new_job);
	const OpenTTDSharedServices *shared;
	bool (OPENTTD_RUST_CALL *start_thread)(OpenTTDLinkGraphJobRecord *) noexcept OPENTTD_SERVICE_DEFAULT(start_thread);
};
#endif /* RUST_LINKGRAPH_SCHEDULE_TABLE_H */
