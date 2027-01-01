/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file smallmap_gui.h Thin C++ facade over Rust smallmap GUI functions (`smallmap_gui.rs`). */

#ifndef SMALLMAP_GUI_H
#define SMALLMAP_GUI_H

#include "rust/call_ffi.h"

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_build_industries_legend();
void OPENTTD_RUST_CALL openttd_rust_show_small_map();
}

inline void BuildIndustriesLegend() { openttd_rust_build_industries_legend(); }
inline void ShowSmallMap() { openttd_rust_show_small_map(); }

#endif /* SMALLMAP_GUI_H */
