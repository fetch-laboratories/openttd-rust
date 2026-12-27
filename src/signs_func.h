/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file signs_func.h Functions related to signs. */

#ifndef SIGNS_FUNC_H
#define SIGNS_FUNC_H

#include "signs_type.h"
#include "tile_type.h"
#include "rust/call_ffi.h"

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_show_rename_sign_window(uint16_t si);
void OPENTTD_RUST_CALL openttd_rust_place_proc_sign(uint32_t tile);
}

/* signs_cmd.rs */
inline void PlaceProc_Sign(TileIndex tile) { openttd_rust_place_proc_sign(tile.base()); }

/* signs_gui.rs */
inline void ShowRenameSignWindow(SignID si) { openttd_rust_show_rename_sign_window(si.base()); }

#endif /* SIGNS_FUNC_H */
