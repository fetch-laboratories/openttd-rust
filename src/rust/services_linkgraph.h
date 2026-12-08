/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services_linkgraph.h Canonical native graph allocation and station membership leaves. */
#ifndef RUST_SERVICES_LINKGRAPH_H
#define RUST_SERVICES_LINKGRAPH_H
#include "../linkgraph/linkgraph.h"
#include "../linkgraph/linkgraphschedule.h"
#include "../station_base.h"
#include "../debug.h"
#include "../linkgraph/linkgraphjob.h"
#include "station_service_ffi.h"
#include "linkgraph_table.h"

inline uint16_t RustLinkGraphIndex(const OpenTTDLiveGraph *record) noexcept { return record->shell->index.base(); }
inline OpenTTDLiveGraph *RustLinkGraphGet(uint16_t id) noexcept { return LinkGraph::Get(LinkGraphID(id))->RustState(); }
inline uint16_t RustStationLinkGraphIndex(OpenTTDBaseStation *st, uint8_t cargo) noexcept { return Station::From(st)->goods[cargo].link_graph.base(); }
inline void RustStationSetLinkGraph(OpenTTDBaseStation *st, uint8_t cargo, uint16_t id) noexcept { static_cast<Station *>(st)->goods[cargo].link_graph = LinkGraphID(id); }
inline uint16_t RustStationLinkGraphNode(OpenTTDBaseStation *st, uint8_t cargo) noexcept { return static_cast<Station *>(st)->goods[cargo].node; }
inline void RustStationSetLinkGraphNode(OpenTTDBaseStation *st, uint8_t cargo, uint16_t node) noexcept { static_cast<Station *>(st)->goods[cargo].node = node; }
inline bool RustLinkGraphAvailable() noexcept { return LinkGraph::CanAllocateItem(); }
inline OpenTTDLiveGraph *RustLinkGraphAllocate(uint8_t cargo) noexcept
{
	return (new LinkGraph(cargo))->RustState();
}
#endif /* RUST_SERVICES_LINKGRAPH_H */
