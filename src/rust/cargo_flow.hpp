/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cargo_flow.hpp Native facade over a Rust flow map, for its C++ reader. */
#ifndef RUST_CARGO_FLOW_HPP
#define RUST_CARGO_FLOW_HPP
#include "cargo_flow_ffi.h"

/** A view of the flows a goods entry's data holds. */
class FlowStatMap {
	OpenTTDCargoFlowMap *state;
public:
	explicit FlowStatMap(OpenTTDCargoFlowMap *state) : state(state) {}
	FlowStatMap(const FlowStatMap &other) = delete;
	FlowStatMap &operator=(const FlowStatMap &other) = delete;
	uint GetFlowVia(StationID via) const { return openttd_rust_flow_map_get_flow_via(this->state, via.base()); }
};
#endif /* RUST_CARGO_FLOW_HPP */
