/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file graph_gui.h Graph GUI functions. */

#ifndef GRAPH_GUI_H
#define GRAPH_GUI_H

#include "window_type.h"
#include "rust/call_ffi.h"

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_show_industry_production_graph(int32_t window_number);
void OPENTTD_RUST_CALL openttd_rust_show_town_cargo_graph(int32_t window_number);
}

inline void ShowIndustryProductionGraph(WindowNumber window_number) { openttd_rust_show_industry_production_graph(window_number); }
inline void ShowTownCargoGraph(WindowNumber window_number) { openttd_rust_show_town_cargo_graph(window_number); }

#endif /* GRAPH_GUI_H */
