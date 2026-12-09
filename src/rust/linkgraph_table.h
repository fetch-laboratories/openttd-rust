/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file linkgraph_table.h The link graph table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_LINKGRAPH_TABLE_H
#define RUST_LINKGRAPH_TABLE_H
#include "linkgraph_ffi.h"

struct OpenTTDSharedServices;
/** Native leaves over the graph pool and the station goods entries' membership fields. */
struct OpenTTDLiveGraphServices {
	/* Canonical member address: load at game entry, after construction and before teardown. */
	const RustPoolDescriptor *const *pool;
	uint16_t (*station_id)(const OpenTTDBaseStation *) noexcept;
	uint16_t (*index)(const OpenTTDLiveGraph *) noexcept;
	void (*delete_graph)(OpenTTDLiveGraph *) noexcept;
	uint16_t (*graph_id)(OpenTTDBaseStation *, uint8_t) noexcept;
	uint16_t (*node)(OpenTTDBaseStation *, uint8_t) noexcept;
	void (*set_link_graph)(OpenTTDBaseStation *, uint8_t, uint16_t) noexcept;
	void (*set_node)(OpenTTDBaseStation *, uint8_t, uint16_t) noexcept;
	bool (*available)() noexcept;
	OpenTTDLiveGraph *(*allocate)(uint8_t) noexcept;
	const OpenTTDSharedServices *shared; ///< Shared table, immutable for the process.
};
#endif /* RUST_LINKGRAPH_TABLE_H */
