/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file viewport_func.h Functions related to (drawing on) viewports. */

#ifndef VIEWPORT_FUNC_H
#define VIEWPORT_FUNC_H

#include "gfx_type.h"
#include "sprite.h"
#include "viewport_type.h"
#include "window_type.h"
#include "tile_map.h"
#include "station_type.h"
#include "vehicle_type.h"
#include "rust/viewport_ffi.h"

static const int TILE_HEIGHT_STEP = 50; ///< One Z unit tile height difference is displayed as 50m.

inline void SetSelectionRed(bool b) { openttd_rust_set_selection_red(b); }

void InitializeWindowViewport(Window *w, int x, int y, int width, int height, std::variant<TileIndex, VehicleID> focus, ZoomLevel zoom);

inline Point GetTileBelowCursor()
{
	Point pt;
	openttd_rust_get_tile_below_cursor(&pt);
	return pt;
}

/**
 * Mark all viewports that display an area as dirty (in need of repaint).
 * @param left   Left   edge of area to repaint. (viewport coordinates, that is wrt. #ZoomLevel::Min)
 * @param top    Top    edge of area to repaint. (viewport coordinates, that is wrt. #ZoomLevel::Min)
 * @param right  Right  edge of area to repaint. (viewport coordinates, that is wrt. #ZoomLevel::Min)
 * @param bottom Bottom edge of area to repaint. (viewport coordinates, that is wrt. #ZoomLevel::Min)
 * @return true if at least one viewport has a dirty block
 * @ingroup dirty
 */
inline bool MarkAllViewportsDirty(int left, int top, int right, int bottom) { return openttd_rust_mark_all_viewports_dirty(left, top, right, bottom) != 0; }

bool DoZoomInOutWindow(ZoomStateChange how, Window *w);
void ZoomInOrOutToCursorWindow(bool in, Window * w);
inline void ConstrainAllViewportsZoom() { openttd_rust_constrain_all_viewports_zoom(); }
void FixTitleGameZoom(int zoom_adjust = 0);

/**
 * Zoom a viewport as far as possible in the given direction.
 * @param how Zooming direction.
 * @param w   Window owning the viewport.
 * @pre \a how should not be #ZOOM_NONE.
 */
inline void MaxZoomInOut(ZoomStateChange how, Window *w)
{
	while (DoZoomInOutWindow(how, w)) {};
}

/* The faces of `viewport/sprites.rs`, which describes them. */

inline void OffsetGroundSprite(int x, int y) { openttd_rust_offset_ground_sprite(x, y); }

inline void DrawGroundSpriteAt(SpriteID image, PaletteID pal, int32_t x, int32_t y, int z, const SubSprite *sub = nullptr, int extra_offs_x = 0, int extra_offs_y = 0)
{
	const Coord3D<int32_t> offset(x, y, z);
	openttd_rust_draw_ground_sprite_at(image, pal, &offset, sub, extra_offs_x, extra_offs_y);
}

inline void DrawGroundSprite(SpriteID image, PaletteID pal, const SubSprite *sub = nullptr, int extra_offs_x = 0, int extra_offs_y = 0)
{
	DrawGroundSpriteAt(image, pal, 0, 0, 0, sub, extra_offs_x, extra_offs_y);
}

inline void AddSortableSpriteToDraw(SpriteID image, PaletteID pal, const Coord3D<int32_t> &world, const SpriteBounds &bounds, bool transparent = false, const SubSprite *sub = nullptr)
{
	openttd_rust_add_sortable_sprite(image, pal, &world, &bounds, transparent, sub);
}

inline void AddSortableSpriteToDraw(SpriteID image, PaletteID pal, int x, int y, int z, const SpriteBounds &bounds, bool transparent = false, const SubSprite *sub = nullptr)
{
	AddSortableSpriteToDraw(image, pal, Coord3D<int32_t>(x, y, z), bounds, transparent, sub);
}

inline void AddChildSpriteScreen(SpriteID image, PaletteID pal, int x, int y, bool transparent = false) { openttd_rust_add_child_sprite(image, pal, x, y, transparent); }

inline void StartSpriteCombine() { openttd_rust_start_sprite_combine(); }
inline void EndSpriteCombine() { openttd_rust_end_sprite_combine(); }

std::string *ViewportAddString(const DrawPixelInfo *dpi, const ViewportSign *sign, ViewportStringFlags flags, Colours colour);

inline bool HandleViewportClicked(const Viewport &vp, int x, int y) { return openttd_rust_handle_viewport_clicked(&vp, x, y) != 0; }

/**
 * Set a tile to display a red error square.
 * @param tile Tile that should show the red error square.
 */
inline void SetRedErrorSquare(TileIndex tile) { openttd_rust_set_red_error_square(tile.base()); }

/**
 * Highlight \a w by \a h tiles at the cursor.
 * @param w Width of the highlighted tiles rectangle.
 * @param h Height of the highlighted tiles rectangle.
 */
inline void SetTileSelectSize(int w, int h) { openttd_rust_set_tile_select_size(w, h); }

inline void SetTileSelectBigSize(int ox, int oy, int sx, int sy) { openttd_rust_set_tile_select_big_size(ox, oy, sx, sy); }

inline void ViewportDoDraw(const Viewport &vp, int left, int top, int right, int bottom) { openttd_rust_viewport_do_draw(&vp, left, top, right, bottom); }

inline bool ScrollMainWindowToTile(TileIndex tile, bool instant = false) { return openttd_rust_scroll_main_window_to_tile(tile.base(), instant) != 0; }
inline bool ScrollMainWindowTo(int x, int y, int z = -1, bool instant = false) { return openttd_rust_scroll_main_window_to(x, y, z, instant) != 0; }

void UpdateAllVirtCoords();
void ClearAllCachedNames();

extern "C" Point _tile_fract_coords;

/**
 * Mark a tile given by its index dirty for repaint.
 * @param tile The tile to mark dirty.
 * @ingroup dirty
 */
inline void MarkTileDirtyByTile(TileIndex tile) { openttd_rust_mark_tile_dirty(tile.base()); }

struct Station;
struct Waypoint;
struct Town;

Point GetViewportStationMiddle(const Viewport &vp, const Station *st);
void SetViewportCatchmentStation(const Station *st, bool sel);
void SetViewportStationRect(const Station *st, bool sel);
void SetViewportCatchmentWaypoint(const Waypoint *wp, bool sel);
void SetViewportWaypointRect(const Waypoint *wp, bool sel);
inline void SetViewportCatchmentTown(const Town *t, bool sel) { openttd_rust_set_viewport_catchment_town(t, sel); }

template <class T>
void SetViewportCatchmentSpecializedStation(const T *st, bool sel);

template <>
inline void SetViewportCatchmentSpecializedStation(const Station *st, bool sel)
{
	SetViewportCatchmentStation(st, sel);
}

template <>
inline void SetViewportCatchmentSpecializedStation(const Waypoint *st, bool sel)
{
	SetViewportCatchmentWaypoint(st, sel);
}

#endif /* VIEWPORT_FUNC_H */
