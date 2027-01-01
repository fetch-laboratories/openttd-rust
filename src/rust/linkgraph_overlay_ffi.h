/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file linkgraph_overlay_ffi.h Temporary C ABI facade for `src/smallmap_gui.cpp` (`linkgraph/overlay.rs`). Retired in #1516 PR 3. */
#ifndef RUST_LINKGRAPH_OVERLAY_FFI_H
#define RUST_LINKGRAPH_OVERLAY_FFI_H

#include <cstddef>
#include <cstdint>

struct DrawPixelInfo;
struct OpenTTDLinkGraphOverlay;
struct OpenTTDWindow;

extern "C" {
OpenTTDLinkGraphOverlay *openttd_rust_link_graph_overlay_new(int32_t widget_id, uint64_t cargo_mask, uint16_t company_mask, uint32_t scale);
void openttd_rust_link_graph_overlay_delete(OpenTTDLinkGraphOverlay *overlay);
void openttd_rust_link_graph_overlay_draw(const OpenTTDLinkGraphOverlay *overlay, OpenTTDWindow *w, const DrawPixelInfo *dpi);
void openttd_rust_link_graph_overlay_set_dirty(const OpenTTDLinkGraphOverlay *overlay);
void openttd_rust_link_graph_overlay_set_cargo_mask(const OpenTTDLinkGraphOverlay *overlay, OpenTTDWindow *w, uint64_t cargo_mask);
void openttd_rust_link_graph_overlay_set_company_mask(const OpenTTDLinkGraphOverlay *overlay, OpenTTDWindow *w, uint16_t company_mask);
uint16_t openttd_rust_link_graph_overlay_get_company_mask(const OpenTTDLinkGraphOverlay *overlay);
uint8_t openttd_rust_link_graph_overlay_colour(uint8_t scheme, size_t index);
}

#endif /* RUST_LINKGRAPH_OVERLAY_FFI_H */
