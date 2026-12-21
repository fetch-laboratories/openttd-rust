/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file cargo_flow_table.h The finished link graph job's publication table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_CARGO_FLOW_TABLE_H
#define RUST_CARGO_FLOW_TABLE_H
#include "cargo_flow_ffi.h"
#include "service_defaults.hpp"

struct GoodsEntry;
struct OpenTTDStationLinks;
struct OpenTTDStationServices;
struct RustPoolDescriptor;
/** The station tables, the job pool and the GoodsEntry members the station pool stores in C++. */
struct OpenTTDCargoFlowServices {
	void (*clear_data)(GoodsEntry *) noexcept OPENTTD_SERVICE_DEFAULT(clear_data);
	bool (*data_is_empty)(const GoodsEntry *) noexcept OPENTTD_SERVICE_DEFAULT(data_is_empty);
	OpenTTDCargoFlowMap *(*get_or_create_data_flows)(GoodsEntry *) noexcept OPENTTD_SERVICE_DEFAULT(get_or_create_data_flows);
	/* Canonical member address: load at game entry, after construction and before teardown. */
	const RustPoolDescriptor *const *job_pool;
	const OpenTTDStationLinks *links;
	const OpenTTDStationServices *stations;
};
#endif /* RUST_CARGO_FLOW_TABLE_H */
