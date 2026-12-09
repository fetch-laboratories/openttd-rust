/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file linkgraph_schedule_table.h The link graph schedule table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_LINKGRAPH_SCHEDULE_TABLE_H
#define RUST_LINKGRAPH_SCHEDULE_TABLE_H
#include "linkgraph_schedule_ffi.h"

struct OpenTTDLiveGraphServices;
struct OpenTTDSharedServices;
struct OpenTTDVehicleServices;
struct RustPoolCore;
/** What the scheduler reaches of C++. Leaves are noexcept; panics abort. */
struct OpenTTDScheduleServices {
	void (OPENTTD_RUST_CALL *destroy_job)(OpenTTDLinkGraphJobRecord *) noexcept;
	const OpenTTDLiveGraphServices *graphs;
	/* Canonical member address: load at game entry, after construction and before teardown. */
	RustPoolCore *const *job_pool;
	OpenTTDLinkGraphJobRecord *(OPENTTD_RUST_CALL *new_job)(const OpenTTDLiveGraph *) noexcept;
	const OpenTTDSharedServices *shared;
	bool (OPENTTD_RUST_CALL *start_thread)(OpenTTDLinkGraphJobRecord *) noexcept;
	const OpenTTDVehicleServices *vehicle;
};
#endif /* RUST_LINKGRAPH_SCHEDULE_TABLE_H */
