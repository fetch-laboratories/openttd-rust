/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file linkgraph.h Declaration of link graph classes used for cargo distribution. */

#ifndef LINKGRAPH_H
#define LINKGRAPH_H

#include "../rust/pool.hpp"
#include "../timer/timer_game_economy.h"
#include "linkgraph_type.h"
#include "../rust/linkgraph_ffi.h"

struct LinkGraph;

/** The pool of link graphs: Rust's (`linkgraph::live::LINKGRAPH_POOL`), read in place. */
inline const RustPoolView<LinkGraph, LinkGraphID> _link_graph_pool{openttd_rust_linkgraph_pool()};

/**
 * A connected component of a link graph. The members are the Rust record's
 * (`OpenTTDLiveGraph` in `linkgraph::live::LINKGRAPH_POOL`); this adds no data.
 */
struct LinkGraph : OpenTTDLiveGraph {
	LinkGraph() = delete;
	LinkGraph(const LinkGraph &) = delete;
	LinkGraph &operator=(const LinkGraph &) = delete;
	LinkGraph(LinkGraph &&) = delete;
	LinkGraph &operator=(LinkGraph &&) = delete;

	/**
	 * Get date of last compression.
	 * @return Date of last compression.
	 */
	inline TimerGameEconomy::Date LastCompression() const { return TimerGameEconomy::Date{this->last_compression}; }

	static inline RustPoolView<LinkGraph, LinkGraphID>::IterateWrapper Iterate(size_t from = 0) { return _link_graph_pool.Iterate(from); }
};

static_assert(sizeof(LinkGraph) == sizeof(OpenTTDLiveGraph) && alignof(LinkGraph) == alignof(OpenTTDLiveGraph));

#endif /* LINKGRAPH_H */
