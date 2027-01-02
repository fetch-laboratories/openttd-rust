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

	static inline bool IsValidID(auto index) { return _link_graph_pool.IsValidID(GetRawIndex(index)); }
	static inline LinkGraph *Get(auto index) { return _link_graph_pool.Get(GetRawIndex(index)); }
	static inline LinkGraph *GetIfValid(auto index) { return _link_graph_pool.GetIfValid(GetRawIndex(index)); }
	static inline size_t GetPoolSize() { return _link_graph_pool.GetPoolSize(); }
	static inline size_t GetNumItems() { return _link_graph_pool.GetNumItems(); }
	static inline RustPoolView<LinkGraph, LinkGraphID>::IterateWrapper Iterate(size_t from = 0) { return _link_graph_pool.Iterate(from); }

private:
	static constexpr size_t GetRawIndex(size_t index) { return index; }
	template <typename T> requires std::is_base_of_v<PoolIDBase, T>
	static constexpr size_t GetRawIndex(const T &index) { return index.base(); }
};

static_assert(sizeof(LinkGraph) == sizeof(OpenTTDLiveGraph) && alignof(LinkGraph) == alignof(OpenTTDLiveGraph));

#endif /* LINKGRAPH_H */
