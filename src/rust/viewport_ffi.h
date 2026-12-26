/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file viewport_ffi.h Drawing viewports, adding their sprites and marking them dirty, which Rust owns (`viewport.rs`). */
#ifndef RUST_VIEWPORT_FFI_H
#define RUST_VIEWPORT_FFI_H
#include <cstdint>
#include "../core/geometry_type.hpp"
#include "call_ffi.h"
struct DrawTileSeqStruct;
struct OpenTTDBaseStation;
struct SpriteBounds;
struct SubSprite;
struct Town;
struct ViewportRecord;

/** Whose sign openttd_rust_viewport_sign_at found. */
enum class ViewportSignType : uint8_t {
	None,
	Station,
	Waypoint,
	Town,
	Sign,
};

extern "C" {
extern bool _draw_bounding_boxes;
extern bool _draw_dirty_blocks;

extern const OpenTTDBaseStation *_viewport_highlight_station; ///< Currently selected station for coverage area highlight
extern const OpenTTDBaseStation *_viewport_highlight_station_rect; ///< Currently selected station for rectangle highlight
extern const OpenTTDBaseStation *_viewport_highlight_waypoint; ///< Currently selected waypoint for coverage area highlight
extern const OpenTTDBaseStation *_viewport_highlight_waypoint_rect; ///< Currently selected waypoint for rectangle highlight
extern const Town *_viewport_highlight_town; ///< Currently selected town for coverage area highlight

void OPENTTD_RUST_CALL openttd_rust_add_child_sprite(uint32_t image, uint32_t pal, int32_t x, int32_t y, bool transparent);
void OPENTTD_RUST_CALL openttd_rust_add_sortable_sprite(uint32_t image, uint32_t pal, const Coord3D<int32_t> *world, const SpriteBounds *bounds, bool transparent, const SubSprite *sub);
/** The viewport of a window that closes, or null: it is marked dirty no more. */
void OPENTTD_RUST_CALL openttd_rust_close_viewport(const ViewportRecord *vp);
void OPENTTD_RUST_CALL openttd_rust_draw_common_tile_seq(const Coord3D<int32_t> *ti, const std::span<const DrawTileSeqStruct> *seq, uint8_t to, int32_t orig_offset, uint32_t newgrf_offset, uint32_t default_palette, bool child_offset_is_unsigned);
void OPENTTD_RUST_CALL openttd_rust_draw_common_tile_seq_in_gui(int32_t x, int32_t y, const std::span<const DrawTileSeqStruct> *seq, int32_t orig_offset, uint32_t newgrf_offset, uint32_t default_palette, bool child_offset_is_unsigned);
void OPENTTD_RUST_CALL openttd_rust_draw_ground_sprite_at(uint32_t image, uint32_t pal, const Coord3D<int32_t> *offset, const SubSprite *sub, int32_t extra_offs_x, int32_t extra_offs_y);
void OPENTTD_RUST_CALL openttd_rust_draw_window_viewport(const ViewportRecord *vp, int32_t x, int32_t y);
void OPENTTD_RUST_CALL openttd_rust_end_sprite_combine();
/** Fill a viewport that has its place and size, and is otherwise zero; it is marked dirty from then on. */
void OPENTTD_RUST_CALL openttd_rust_initialize_viewport(ViewportRecord *vp, bool follows_vehicle, uint32_t focus, int8_t zoom);
uint8_t OPENTTD_RUST_CALL openttd_rust_mark_all_viewports_dirty(int32_t left, int32_t top, int32_t right, int32_t bottom);
void OPENTTD_RUST_CALL openttd_rust_mark_tile_dirty(uint32_t tile);
void OPENTTD_RUST_CALL openttd_rust_offset_ground_sprite(int32_t x, int32_t y);
void OPENTTD_RUST_CALL openttd_rust_rebuild_viewport_kdtree();
void OPENTTD_RUST_CALL openttd_rust_start_sprite_combine();
/** Update the position of the signs of all stations, waypoints, signs and towns, and that of the text effects. */
void OPENTTD_RUST_CALL openttd_rust_update_all_virt_coords();
void OPENTTD_RUST_CALL openttd_rust_viewport_do_draw(const ViewportRecord *vp, int32_t left, int32_t top, int32_t right, int32_t bottom);
/** The ViewportSignType of the sign at a place on the screen, whose ID is stored. */
uint8_t OPENTTD_RUST_CALL openttd_rust_viewport_sign_at(const ViewportRecord *vp, int32_t x, int32_t y, uint16_t *id);
}
#endif /* RUST_VIEWPORT_FFI_H */
