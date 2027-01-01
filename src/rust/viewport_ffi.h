/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file viewport_ffi.h Viewports: drawing and moving them, marking them dirty, and the tools that select tiles in them, which Rust owns (`viewport.rs`). */
#ifndef RUST_VIEWPORT_FFI_H
#define RUST_VIEWPORT_FFI_H
#include <cstdint>
#include "call_ffi.h"
struct OpenTTDWindow;

extern "C" {
extern bool _draw_bounding_boxes;

void OPENTTD_RUST_CALL openttd_rust_rebuild_viewport_kdtree();

/** Reset the cursor and mouse mode handling back to default (normal cursor, only clicking in windows). */
void OPENTTD_RUST_CALL openttd_rust_reset_object_to_place();
/** The scrolls return whether the destination of the viewport was changed. A Z of -1 is the height of the map there. */
uint8_t OPENTTD_RUST_CALL openttd_rust_scroll_main_window_to_tile(uint32_t tile, bool instant);
/** Change the cursor and mouse click/drag handling to a mode for performing special operations like tile area selection, object placement, etc. */
void OPENTTD_RUST_CALL openttd_rust_set_object_to_place(uint32_t icon, uint32_t pal, uint16_t mode, uint16_t window_class, int32_t window_num);
void OPENTTD_RUST_CALL openttd_rust_set_object_to_place_wnd(uint32_t icon, uint32_t pal, uint16_t mode, OpenTTDWindow *w);
/** Show a new Extra Viewport window. */
void OPENTTD_RUST_CALL openttd_rust_show_extra_viewport_window(uint32_t tile);
}
#endif /* RUST_VIEWPORT_FFI_H */
