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
#include "../core/geometry_type.hpp"
#include "call_ffi.h"
struct DrawTileSeqStruct;
struct OpenTTDBaseStation;
struct OpenTTDWindow;
class RoadTypeInfo;
struct SpriteBounds;
struct SubSprite;
struct TileInfo;
struct Town;
struct ViewportRecord;

extern "C" {
extern bool _draw_bounding_boxes;
extern bool _draw_dirty_blocks;

extern const OpenTTDBaseStation *_viewport_highlight_station; ///< Currently selected station for coverage area highlight
extern const OpenTTDBaseStation *_viewport_highlight_waypoint; ///< Currently selected waypoint for coverage area highlight
extern const Town *_viewport_highlight_town; ///< Currently selected town for coverage area highlight

void OPENTTD_RUST_CALL openttd_rust_add_child_sprite(uint32_t image, uint32_t pal, int32_t x, int32_t y, bool transparent);
void OPENTTD_RUST_CALL openttd_rust_add_sortable_sprite(uint32_t image, uint32_t pal, const Coord3D<int32_t> *world, const SpriteBounds *bounds, bool transparent, const SubSprite *sub);
/** The viewport of a window that closes, or null: it is marked dirty no more. */
void OPENTTD_RUST_CALL openttd_rust_draw_common_tile_seq(const Coord3D<int32_t> *ti, const std::span<const DrawTileSeqStruct> *seq, uint8_t to, int32_t orig_offset, uint32_t newgrf_offset, uint32_t default_palette, bool child_offset_is_unsigned);
void OPENTTD_RUST_CALL openttd_rust_draw_common_tile_seq_in_gui(int32_t x, int32_t y, const std::span<const DrawTileSeqStruct> *seq, int32_t orig_offset, uint32_t newgrf_offset, uint32_t default_palette, bool child_offset_is_unsigned);
void OPENTTD_RUST_CALL openttd_rust_draw_ground_sprite_at(uint32_t image, uint32_t pal, const Coord3D<int32_t> *offset, const SubSprite *sub, int32_t extra_offs_x, int32_t extra_offs_y);
/** Draw the bridge above a tile, for the C++ tile procedures (`tunnelbridge_cmd/draw.rs`). */
void OPENTTD_RUST_CALL openttd_rust_draw_bridge_middle(const TileInfo *ti, uint8_t blocked_pillars);
/** Draw the wires and pylons of electrified rail, for the C++ tile procedures (`elrail/draw.rs`). */
void OPENTTD_RUST_CALL openttd_rust_draw_rail_catenary(const TileInfo *ti);
/** Draw parts of a road, for the C++ tile procedures (`road_cmd/draw.rs`). A road type is null for none. */
void OPENTTD_RUST_CALL openttd_rust_draw_road_catenary(const TileInfo *ti);
void OPENTTD_RUST_CALL openttd_rust_draw_road_ground_sprites(const TileInfo *ti, uint8_t road, uint8_t tram, const RoadTypeInfo *road_rti, const RoadTypeInfo *tram_rti, uint8_t roadside, bool snow_or_desert);
void OPENTTD_RUST_CALL openttd_rust_draw_road_overlays(const TileInfo *ti, uint32_t pal, const RoadTypeInfo *road_rti, const RoadTypeInfo *tram_rti, uint32_t road_offset, uint32_t tram_offset, bool draw_underlay);
void OPENTTD_RUST_CALL openttd_rust_end_sprite_combine();
void OPENTTD_RUST_CALL openttd_rust_mark_tile_dirty(uint32_t tile);
void OPENTTD_RUST_CALL openttd_rust_offset_ground_sprite(int32_t x, int32_t y);
void OPENTTD_RUST_CALL openttd_rust_rebuild_viewport_kdtree();
void OPENTTD_RUST_CALL openttd_rust_start_sprite_combine();
/** Update the position of the signs of all stations, waypoints, signs and towns, and that of the text effects. */
void OPENTTD_RUST_CALL openttd_rust_update_all_virt_coords();

/** Cancel viewport vehicle following, and raise follow location widget if needed. */
void OPENTTD_RUST_CALL openttd_rust_viewport_cancel_follow(ViewportRecord *vp, uint16_t window_class);
/** The place on the map under the cursor, or (-1, -1) for none. */
void OPENTTD_RUST_CALL openttd_rust_get_tile_below_cursor(Point *pt);
void OPENTTD_RUST_CALL openttd_rust_get_viewport_station_middle(const ViewportRecord *vp, const OpenTTDBaseStation *st, Point *pt);
/** Press or release the button of a window that places something: whether it is pressed now. */
uint8_t OPENTTD_RUST_CALL openttd_rust_handle_place_push_button(OpenTTDWindow *w, int32_t widget, uint32_t cursor, uint16_t mode);
/** Update the status of the zoom-buttons according to the zoom-level of the viewport. */
void OPENTTD_RUST_CALL openttd_rust_handle_zoom_message(OpenTTDWindow *w, const ViewportRecord *vp, int32_t widget_zoom_in, int32_t widget_zoom_out);
uint8_t OPENTTD_RUST_CALL openttd_rust_is_pt_in_viewport(const ViewportRecord *vp, int32_t x, int32_t y);
/** Reset the cursor and mouse mode handling back to default (normal cursor, only clicking in windows). */
void OPENTTD_RUST_CALL openttd_rust_reset_object_to_place();
/** The scrolls return whether the destination of the viewport was changed. A Z of -1 is the height of the map there. */
uint8_t OPENTTD_RUST_CALL openttd_rust_scroll_main_window_to(int32_t x, int32_t y, int32_t z, bool instant);
uint8_t OPENTTD_RUST_CALL openttd_rust_scroll_main_window_to_tile(uint32_t tile, bool instant);
uint8_t OPENTTD_RUST_CALL openttd_rust_scroll_window_to(int32_t x, int32_t y, int32_t z, OpenTTDWindow *w, bool instant);
uint8_t OPENTTD_RUST_CALL openttd_rust_scroll_window_to_tile(uint32_t tile, OpenTTDWindow *w, bool instant);
/** Change the cursor and mouse click/drag handling to a mode for performing special operations like tile area selection, object placement, etc. */
void OPENTTD_RUST_CALL openttd_rust_set_object_to_place(uint32_t icon, uint32_t pal, uint16_t mode, uint16_t window_class, int32_t window_num);
void OPENTTD_RUST_CALL openttd_rust_set_object_to_place_wnd(uint32_t icon, uint32_t pal, uint16_t mode, OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_set_red_error_square(uint32_t tile);
void OPENTTD_RUST_CALL openttd_rust_set_selection_red(bool red);
void OPENTTD_RUST_CALL openttd_rust_set_tile_select_big_size(int32_t ox, int32_t oy, int32_t sx, int32_t sy);
void OPENTTD_RUST_CALL openttd_rust_set_tile_select_size(int32_t w, int32_t h);
/** Select or deselect a record, or null, for the highlight of its coverage or its rectangle. */
void OPENTTD_RUST_CALL openttd_rust_set_viewport_catchment_station(const OpenTTDBaseStation *st, bool sel);
void OPENTTD_RUST_CALL openttd_rust_set_viewport_catchment_town(const Town *t, bool sel);
void OPENTTD_RUST_CALL openttd_rust_set_viewport_catchment_waypoint(const OpenTTDBaseStation *st, bool sel);
void OPENTTD_RUST_CALL openttd_rust_set_viewport_station_rect(const OpenTTDBaseStation *st, bool sel);
void OPENTTD_RUST_CALL openttd_rust_set_viewport_waypoint_rect(const OpenTTDBaseStation *st, bool sel);
/** Show a new Extra Viewport window. */
void OPENTTD_RUST_CALL openttd_rust_show_extra_viewport_window(uint32_t tile);
/** Show a new Extra Viewport window. Center it on the tile under the cursor, if the cursor is inside a viewport. */
void OPENTTD_RUST_CALL openttd_rust_show_extra_viewport_window_for_tile_under_cursor();
void OPENTTD_RUST_CALL openttd_rust_update_tile_selection();
void OPENTTD_RUST_CALL openttd_rust_update_viewport_position(OpenTTDWindow *w, uint32_t delta_ms);
void OPENTTD_RUST_CALL openttd_rust_vp_select_tiles_with_method(int32_t x, int32_t y, uint8_t method);
void OPENTTD_RUST_CALL openttd_rust_vp_set_place_sizing_limit(int32_t limit);
void OPENTTD_RUST_CALL openttd_rust_vp_set_presize_range(uint32_t from, uint32_t to);
void OPENTTD_RUST_CALL openttd_rust_vp_start_dragging(uint8_t process);
void OPENTTD_RUST_CALL openttd_rust_vp_start_place_sizing(uint32_t tile, uint8_t method, uint8_t process);
/** Zoom the viewport of a window in or out, and keep what is below the mouse in its place. */
void OPENTTD_RUST_CALL openttd_rust_zoom_in_or_out_to_cursor_window(bool in, OpenTTDWindow *w);
}
#endif /* RUST_VIEWPORT_FFI_H */
