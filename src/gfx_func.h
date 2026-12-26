/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file gfx_func.h Functions related to the gfx engine. */

/**
 * @defgroup dirty Dirty
 *
 * Handles the repaint of some part of the screen.
 *
 * Some places in the code are called functions which makes something "dirty".
 * This has nothing to do with making a Tile or Window darker or less visible.
 * This term comes from memory caching and is used to define an object must
 * be repaint. If some data of an object (like a Tile, Window, Vehicle, whatever)
 * are changed which are so extensive the object must be repaint its marked
 * as "dirty". The video driver repaint this object instead of the whole screen
 * (this is btw. also possible if needed). This is used to avoid a
 * flickering of the screen by the video driver constantly repainting it.
 *
 * This whole mechanism is controlled by an rectangle defined in #_invalid_rect. This
 * rectangle defines the area on the screen which must be repaint. If a new object
 * needs to be repainted this rectangle is extended to 'catch' the object on the
 * screen. At some point (which is normally uninteresting for patch writers) this
 * rectangle is send to the video drivers method
 * VideoDriver::MakeDirty and it is truncated back to an empty rectangle. At some
 * later point (which is uninteresting, too) the video driver
 * repaints all these saved rectangle instead of the whole screen and drop the
 * rectangle information. Then a new round begins by marking objects "dirty".
 *
 * @see VideoDriver::MakeDirty
 * @see _invalid_rect
 * @see _screen
 */


#ifndef GFX_FUNC_H
#define GFX_FUNC_H

#include "gfx_type.h"
#include "rust/fontcache_ffi.h"
#include "rust/gfx_ffi.h"
#include "rust/string_services.h"
#include "strings_func.h"
#include "strings_type.h"
#include "string_type.h"

void GameLoop();

void CreateConsole();

extern std::vector<Dimension> _resolutions;
extern "C" Dimension _cur_resolution; ///< The current resolution: Rust's static (driver.rs).
extern "C" Palette _cur_palette; ///< Current palette

void HandleToolbarHotkey(int hotkey);
void HandleKeypress(uint keycode, char32_t key);
void HandleTextInput(std::string_view str, bool marked = false,
		std::optional<size_t> caret = std::nullopt,
		std::optional<size_t> insert_location = std::nullopt, std::optional<size_t> replacement_end = std::nullopt);
void HandleCtrlChanged();
void HandleMouseEvents();
void UpdateWindows();
inline void ChangeGameSpeed(bool enable_fast_forward) { openttd_rust_change_game_speed(enable_fast_forward); }

inline void DrawMouseCursor() { openttd_rust_draw_mouse_cursor(); }
inline void ScreenSizeChanged() { openttd_rust_screen_size_changed(); }
void GameSizeChanged();
/** Resolve GUI zoom level, if auto-suggestion is requested. */
inline void UpdateGUIZoom() { openttd_rust_update_gui_zoom(); }

/**
 * Resolve GUI zoom level and adjust GUI to new zoom, if auto-suggestion is requested.
 * @param automatic Set if the change is occurring due to OS DPI scaling being changed.
 * @returns true when the zoom level has changed, caller must call ReInitAllWindows(true)
 * after resizing the application's window/buffer.
 */
inline bool AdjustGUIZoom(bool automatic) { return openttd_rust_adjust_gui_zoom(automatic) != 0; }
inline void UndrawMouseCursor() { openttd_rust_undraw_mouse_cursor(); }

/**
 * Repaints a specific rectangle of the screen.
 *
 * @param left,top,right,bottom The area of the screen that needs repainting
 * @pre The rectangle should have been previously marked dirty with \c AddDirtyBlock.
 * @see AddDirtyBlock
 * @see DrawDirtyBlocks
 * @ingroup dirty
 */
inline void RedrawScreenRect(int left, int top, int right, int bottom) { openttd_rust_redraw_screen_rect(left, top, right, bottom); }
inline void GfxScroll(int left, int top, int width, int height, int xo, int yo) { openttd_rust_gfx_scroll(left, top, width, height, xo, yo); }

/**
 * Get the size of a sprite.
 * @param sprid Sprite to examine.
 * @param[out] offset Optionally returns the sprite position offset.
 * @param zoom The zoom level applicable to the sprite.
 * @return Sprite size in pixels.
 * @note The size assumes (0, 0) as top-left coordinate and ignores any part of the sprite drawn at the left or above that position.
 */
inline Dimension GetSpriteSize(SpriteID sprid, Point *offset = nullptr, ZoomLevel zoom = _gui_zoom)
{
	Dimension size;
	openttd_rust_get_sprite_size(sprid, offset, to_underlying(zoom), &size);
	return size;
}

/**
 * Scale sprite size for GUI.
 * Offset is ignored.
 */
inline Dimension GetScaledSpriteSize(SpriteID sprid)
{
	Dimension size;
	openttd_rust_get_scaled_sprite_size(sprid, &size);
	return size;
}

/**
 * Scale sprite size for GUI, as a square.
 * Offset is ignored.
 * @param sprid The sprite to get the size from.
 * @return The square scaled dimension of the sprite.
 */
inline Dimension GetSquareScaledSpriteSize(SpriteID sprid)
{
	Dimension size;
	openttd_rust_get_square_scaled_sprite_size(sprid, &size);
	return size;
}

/**
 * Draw a sprite in a viewport.
 * @param img  Image number to draw
 * @param pal  Palette to use.
 * @param x    Left coordinate of image in viewport, scaled by zoom
 * @param y    Top coordinate of image in viewport, scaled by zoom
 * @param sub  If available, draw only specified part of the sprite
 */
inline void DrawSpriteViewport(SpriteID img, PaletteID pal, int x, int y, const SubSprite *sub = nullptr) { openttd_rust_draw_sprite_viewport(img, pal, x, y, sub); }

/**
 * Draw a sprite, not in a viewport
 * @param img  Image number to draw
 * @param pal  Palette to use.
 * @param x    Left coordinate of image in pixels
 * @param y    Top coordinate of image in pixels
 * @param sub  If available, draw only specified part of the sprite
 * @param zoom Zoom level of sprite
 */
inline void DrawSprite(SpriteID img, PaletteID pal, int x, int y, const SubSprite *sub = nullptr, ZoomLevel zoom = _gui_zoom) { openttd_rust_draw_sprite(img, pal, x, y, sub, to_underlying(zoom)); }
void DrawSpriteIgnorePadding(SpriteID img, PaletteID pal, const Rect &r, StringAlignment align); /* widget.cpp */

/**
 * Draws a sprite to a new RGBA buffer (see Colour union) instead of drawing to the screen.
 *
 * @param spriteId The sprite to draw.
 * @param zoom The zoom level at which to draw the sprites.
 * @return Pixel buffer, or nullptr if an 8bpp blitter is being used.
 */
inline std::unique_ptr<uint32_t[]> DrawSpriteToRgbaBuffer(SpriteID spriteId, ZoomLevel zoom = _gui_zoom)
{
	std::unique_ptr<uint32_t[]> result;
	openttd_rust_draw_sprite_to_rgba_buffer(spriteId, to_underlying(zoom), [](void *target, size_t count) noexcept {
		auto &buffer = *static_cast<std::unique_ptr<uint32_t[]> *>(target);
		buffer = std::make_unique<uint32_t[]>(count);
		return buffer.get();
	}, &result);
	return result;
}


/**
 * Draw string, possibly truncated to make it fit in its allocated space
 *
 * @param left   The left most position to draw on.
 * @param right  The right most position to draw on.
 * @param top    The top most position to draw on.
 * @param str    String to draw.
 * @param colour Colour used for drawing the string, for details see _string_colourmap in
 *               table/palettes.h or docs/ottd-colourtext-palette.png or the enum TextColour in gfx_type.h
 * @param align  The alignment of the string when drawing left-to-right. In the
 *               case a right-to-left language is chosen this is inverted so it
 *               will be drawn in the right direction.
 * @param underline Whether to underline what has been drawn or not.
 * @param fontsize The size of the initial characters.
 * @return In case of left or center alignment the right most pixel we have drawn to.
 *         In case of right alignment the left most pixel we have drawn to.
 */
inline int DrawString(int left, int right, int top, std::string_view str, TextColour colour = TC_FROMSTRING, StringAlignment align = SA_LEFT, bool underline = false, FontSize fontsize = FS_NORMAL)
{
	const TextStyle style{colour, align, underline, fontsize};
	return openttd_rust_draw_string(left, right, top, RustByteSpan(str), &style);
}

/**
 * Draw string, possibly truncated to make it fit in its allocated space
 *
 * @param left   The left most position to draw on.
 * @param right  The right most position to draw on.
 * @param top    The top most position to draw on.
 * @param str    String to draw.
 * @param colour Colour used for drawing the string, for details see _string_colourmap in
 *               table/palettes.h or docs/ottd-colourtext-palette.png or the enum TextColour in gfx_type.h
 * @param align  The alignment of the string when drawing left-to-right. In the
 *               case a right-to-left language is chosen this is inverted so it
 *               will be drawn in the right direction.
 * @param underline Whether to underline what has been drawn or not.
 * @param fontsize The size of the initial characters.
 * @return In case of left or center alignment the right most pixel we have drawn to.
 *         In case of right alignment the left most pixel we have drawn to.
 */
inline int DrawString(int left, int right, int top, StringID str, TextColour colour = TC_FROMSTRING, StringAlignment align = SA_LEFT, bool underline = false, FontSize fontsize = FS_NORMAL)
{
	return DrawString(left, right, top, GetString(str), colour, align, underline, fontsize);
}

/**
 * Draw string, possibly over multiple lines.
 *
 * @param left   The left most position to draw on.
 * @param right  The right most position to draw on.
 * @param top    The top most position to draw on.
 * @param bottom The bottom most position to draw on.
 * @param str    String to draw.
 * @param colour Colour used for drawing the string, for details see _string_colourmap in
 *               table/palettes.h or docs/ottd-colourtext-palette.png or the enum TextColour in gfx_type.h
 * @param align  The horizontal and vertical alignment of the string.
 * @param underline Whether to underline all strings
 * @param fontsize The size of the initial characters.
 *
 * @return If \a align is #SA_BOTTOM, the top to where we have written, else the bottom to where we have written.
 */
inline int DrawStringMultiLine(int left, int right, int top, int bottom, std::string_view str, TextColour colour = TC_FROMSTRING, StringAlignment align = (SA_TOP | SA_LEFT), bool underline = false, FontSize fontsize = FS_NORMAL)
{
	const Rect r{left, top, right, bottom};
	const TextStyle style{colour, align, underline, fontsize};
	return openttd_rust_draw_string_multi_line(&r, RustByteSpan(str), &style);
}

/**
 * Draw string, possibly over multiple lines.
 *
 * @param left   The left most position to draw on.
 * @param right  The right most position to draw on.
 * @param top    The top most position to draw on.
 * @param bottom The bottom most position to draw on.
 * @param str    String to draw.
 * @param colour Colour used for drawing the string, for details see _string_colourmap in
 *               table/palettes.h or docs/ottd-colourtext-palette.png or the enum TextColour in gfx_type.h
 * @param align  The horizontal and vertical alignment of the string.
 * @param underline Whether to underline all strings
 * @param fontsize The size of the initial characters.
 *
 * @return If \a align is #SA_BOTTOM, the top to where we have written, else the bottom to where we have written.
 */
inline int DrawStringMultiLine(int left, int right, int top, int bottom, StringID str, TextColour colour = TC_FROMSTRING, StringAlignment align = (SA_TOP | SA_LEFT), bool underline = false, FontSize fontsize = FS_NORMAL)
{
	return DrawStringMultiLine(left, right, top, bottom, GetString(str), colour, align, underline, fontsize);
}

/**
 * Draw a multiline string, possibly over multiple lines, if the region is within the current display clipping area.
 * @note With clipping, it is not possible to determine how tall the rendered text will be, as it's not layouted.
 *       Regular DrawStringMultiLine must be used if the height needs to be known.
 *
 * @param left   The left most position to draw on.
 * @param right  The right most position to draw on.
 * @param top    The top most position to draw on.
 * @param bottom The bottom most position to draw on.
 * @param str    String to draw.
 * @param colour Colour used for drawing the string, for details see _string_colourmap in
 *               table/palettes.h or docs/ottd-colourtext-palette.png or the enum TextColour in gfx_type.h
 * @param align  The horizontal and vertical alignment of the string.
 * @param underline Whether to underline all strings
 * @param fontsize The size of the initial characters.
 *
 * @return true iff the string was drawn.
 */
inline bool DrawStringMultiLineWithClipping(int left, int right, int top, int bottom, std::string_view str, TextColour colour = TC_FROMSTRING, StringAlignment align = (SA_TOP | SA_LEFT), bool underline = false, FontSize fontsize = FS_NORMAL)
{
	const Rect r{left, top, right, bottom};
	const TextStyle style{colour, align, underline, fontsize};
	return openttd_rust_draw_string_multi_line_with_clipping(&r, RustByteSpan(str), &style) != 0;
}

/**
 * Draw single character horizontally centered around (x,y)
 * @param c           Character (glyph) to draw
 * @param r           Rectangle to draw character within
 * @param colour      Colour to use, for details see _string_colourmap or
 *                    docs/ottd-colourtext-palette.png or the enum TextColour in gfx_type.h
 */
inline void DrawCharCentered(char32_t c, const Rect &r, TextColour colour) { openttd_rust_draw_char_centered(c, &r, colour); }

/**
 * The member of a fill's colour that its mode reads.
 * @param colour A 8 bit palette index (FILLRECT_OPAQUE and FILLRECT_CHECKER) or a recolour spritenumber (FILLRECT_RECOLOUR).
 * @param mode The mode.
 * @return The number of the colour or sprite.
 */
inline uint32_t GetFillColour(const std::variant<PixelColour, PaletteID> &colour, FillRectMode mode)
{
	return mode == FILLRECT_RECOLOUR ? std::get<PaletteID>(colour) : std::get<PixelColour>(colour).p;
}

/**
 * Applies a certain FillRectMode-operation to a rectangle [left, right] x [top, bottom] on the screen.
 *
 * @pre dpi->zoom == ZoomLevel::Min, right >= left, bottom >= top
 * @param left Minimum X (inclusive)
 * @param top Minimum Y (inclusive)
 * @param right Maximum X (inclusive)
 * @param bottom Maximum Y (inclusive)
 * @param colour A 8 bit palette index (FILLRECT_OPAQUE and FILLRECT_CHECKER) or a recolour spritenumber (FILLRECT_RECOLOUR)
 * @param mode
 *         FILLRECT_OPAQUE:   Fill the rectangle with the specified colour
 *         FILLRECT_CHECKER:  Like FILLRECT_OPAQUE, but only draw every second pixel (used to grey out things)
 *         FILLRECT_RECOLOUR:  Apply a recolour sprite to every pixel in the rectangle currently on screen
 */
inline void GfxFillRect(int left, int top, int right, int bottom, const std::variant<PixelColour, PaletteID> &colour, FillRectMode mode = FILLRECT_OPAQUE) { openttd_rust_gfx_fill_rect(left, top, right, bottom, GetFillColour(colour, mode), mode); }

/**
 * Fill a polygon with colour.
 * The odd-even winding rule is used, i.e. self-intersecting polygons will have holes in them.
 * Left and top edges are inclusive, right and bottom edges are exclusive.
 * @note For rectangles the GfxFillRect function will be faster.
 * @pre dpi->zoom == ZoomLevel::Min
 * @param shape List of points on the polygon.
 * @param colour An 8 bit palette index (FILLRECT_OPAQUE and FILLRECT_CHECKER) or a recolour spritenumber (FILLRECT_RECOLOUR).
 * @param mode
 *         FILLRECT_OPAQUE:   Fill the polygon with the specified colour.
 *         FILLRECT_CHECKER:  Fill every other pixel with the specified colour, in a checkerboard pattern.
 *         FILLRECT_RECOLOUR: Apply a recolour sprite to every pixel in the polygon.
 */
inline void GfxFillPolygon(std::span<const Point> shape, const std::variant<PixelColour, PaletteID> &colour, FillRectMode mode = FILLRECT_OPAQUE) { openttd_rust_gfx_fill_polygon(shape.data(), shape.size(), GetFillColour(colour, mode), mode); }
inline void GfxDrawLine(int left, int top, int right, int bottom, PixelColour colour, int width = 1, int dash = 0) { openttd_rust_gfx_draw_line(left, top, right, bottom, colour.p, width, dash); }

/**
 * Draws the projection of a parallelepiped.
 * This can be used to draw boxes in world coordinates.
 *
 * @param x   Screen X-coordinate of top front corner.
 * @param y   Screen Y-coordinate of top front corner.
 * @param dx1 Screen X-length of first edge.
 * @param dy1 Screen Y-length of first edge.
 * @param dx2 Screen X-length of second edge.
 * @param dy2 Screen Y-length of second edge.
 * @param dx3 Screen X-length of third edge.
 * @param dy3 Screen Y-length of third edge.
 */
inline void DrawBox(int x, int y, int dx1, int dy1, int dx2, int dy2, int dx3, int dy3)
{
	const Point edges[] = {{dx1, dy1}, {dx2, dy2}, {dx3, dy3}};
	openttd_rust_draw_box(x, y, edges);
}

/**
 * Draw the outline of a Rect
 * @param r Rect to draw.
 * @param colour Colour of the outline.
 * @param width Width of the outline.
 * @param dash Length of dashes for dashed lines. 0 means solid lines.
 */
inline void DrawRectOutline(const Rect &r, PixelColour colour, int width = 1, int dash = 0) { openttd_rust_draw_rect_outline(&r, colour.p, width, dash); }

/* Versions of DrawString/DrawStringMultiLine that accept a Rect instead of separate left, right, top and bottom parameters. */
inline int DrawString(const Rect &r, std::string_view str, TextColour colour = TC_FROMSTRING, StringAlignment align = SA_LEFT, bool underline = false, FontSize fontsize = FS_NORMAL)
{
	return DrawString(r.left, r.right, r.top, str, colour, align, underline, fontsize);
}

inline int DrawString(const Rect &r, StringID str, TextColour colour = TC_FROMSTRING, StringAlignment align = SA_LEFT, bool underline = false, FontSize fontsize = FS_NORMAL)
{
	return DrawString(r.left, r.right, r.top, str, colour, align, underline, fontsize);
}

inline int DrawStringMultiLine(const Rect &r, std::string_view str, TextColour colour = TC_FROMSTRING, StringAlignment align = (SA_TOP | SA_LEFT), bool underline = false, FontSize fontsize = FS_NORMAL)
{
	return DrawStringMultiLine(r.left, r.right, r.top, r.bottom, str, colour, align, underline, fontsize);
}

inline int DrawStringMultiLine(const Rect &r, StringID str, TextColour colour = TC_FROMSTRING, StringAlignment align = (SA_TOP | SA_LEFT), bool underline = false, FontSize fontsize = FS_NORMAL)
{
	return DrawStringMultiLine(r.left, r.right, r.top, r.bottom, str, colour, align, underline, fontsize);
}

inline bool DrawStringMultiLineWithClipping(const Rect &r, std::string_view str, TextColour colour = TC_FROMSTRING, StringAlignment align = (SA_TOP | SA_LEFT), bool underline = false, FontSize fontsize = FS_NORMAL)
{
	return DrawStringMultiLineWithClipping(r.left, r.right, r.top, r.bottom, str, colour, align, underline, fontsize);
}

inline void GfxFillRect(const Rect &r, const std::variant<PixelColour, PaletteID> &colour, FillRectMode mode = FILLRECT_OPAQUE)
{
	GfxFillRect(r.left, r.top, r.right, r.bottom, colour, mode);
}


/**
 * Return the string dimension in pixels. The height and width are returned
 * in a single Dimension value. TINYFONT, BIGFONT modifiers are only
 * supported as the first character of the string. The returned dimensions
 * are therefore a rough estimation correct for all the current strings
 * but not every possible combination
 * @param str string to calculate pixel-width
 * @param start_fontsize Fontsize to start the text with
 * @return string width and height in pixels
 */
inline Dimension GetStringBoundingBox(std::string_view str, FontSize start_fontsize = FS_NORMAL)
{
	Dimension size;
	openttd_rust_get_string_bounding_box(RustByteSpan(str), start_fontsize, &size);
	return size;
}

/**
 * Get bounding box of a string.
 * Has the same restrictions as #GetStringBoundingBox(std::string_view str, FontSize start_fontsize).
 * @param strid String to examine.
 * @return Width and height of the bounding box for the string in pixels.
 */
inline Dimension GetStringBoundingBox(StringID strid, FontSize start_fontsize = FS_NORMAL)
{
	return GetStringBoundingBox(GetString(strid), start_fontsize);
}

/**
 * Get maximum width of a list of strings.
 * @param list List of strings.
 * @param fontsize Font size to use.
 * @return Width of longest string within the list.
 */
inline uint GetStringListWidth(std::span<const StringID> list, FontSize fontsize = FS_NORMAL)
{
	return openttd_rust_get_string_list_width(list.data(), list.size(), fontsize);
}

/**
 * Get maximum dimension of a list of strings.
 * @param list List of strings, terminated by INVALID_STRING_ID.
 * @param fontsize Font size to use.
 * @return Dimension of highest and longest string within the list.
 */
inline Dimension GetStringListBoundingBox(std::span<const StringID> list, FontSize fontsize = FS_NORMAL)
{
	Dimension size;
	openttd_rust_get_string_list_bounding_box(list.data(), list.size(), fontsize, &size);
	return size;
}

/**
 * Calculates height of string (in pixels). The string is changed to a multiline string if needed.
 * @param str string to check
 * @param maxw maximum string width
 * @return height of pixels of string when it is drawn
 */
inline int GetStringHeight(std::string_view str, int maxw, FontSize fontsize = FS_NORMAL)
{
	return openttd_rust_get_string_height(RustByteSpan(str), maxw, fontsize);
}

/**
 * Calculates height of string (in pixels). The string is changed to a multiline string if needed.
 * @param str string to check
 * @param maxw maximum string width
 * @return height of pixels of string when it is drawn
 */
inline int GetStringHeight(StringID str, int maxw)
{
	return GetStringHeight(GetString(str), maxw);
}

/**
 * Calculates number of lines of string. The string is changed to a multiline string if needed.
 * @param str string to check
 * @param maxw maximum string width
 * @return number of lines of string when it is drawn
 */
inline int GetStringLineCount(std::string_view str, int maxw)
{
	return openttd_rust_get_string_line_count(RustByteSpan(str), maxw);
}

/**
 * Calculate string bounding box for multi-line strings.
 * @param str        String to check.
 * @param suggestion Suggested bounding box.
 * @return Bounding box for the multi-line string, may be bigger than \a suggestion.
 */
inline Dimension GetStringMultiLineBoundingBox(StringID str, const Dimension &suggestion)
{
	return {suggestion.width, static_cast<uint>(GetStringHeight(str, suggestion.width))};
}

/**
 * Calculate string bounding box for multi-line strings.
 * @param str        String to check.
 * @param suggestion Suggested bounding box.
 * @return Bounding box for the multi-line string, may be bigger than \a suggestion.
 */
inline Dimension GetStringMultiLineBoundingBox(std::string_view str, const Dimension &suggestion, FontSize fontsize = FS_NORMAL)
{
	return {suggestion.width, static_cast<uint>(GetStringHeight(str, suggestion.width, fontsize))};
}
/** Clear the fonts of the specified sizes, and measure their often used characters anew. */
inline void LoadStringWidthTable(FontSizes fontsizes = FONTSIZES_REQUIRED) { openttd_rust_load_string_width_table(fontsizes.base()); }

/**
 * Repaints the rectangle blocks which are marked as 'dirty'.
 *
 * @see AddDirtyBlock
 *
 * @ingroup dirty
 */
inline void DrawDirtyBlocks() { openttd_rust_draw_dirty_blocks(); }

/**
 * Extend the internal _invalid_rect rectangle to contain the rectangle
 * defined by the given parameters. Note the point (0,0) is top left.
 *
 * @param left The left edge of the rectangle
 * @param top The top edge of the rectangle
 * @param right The right edge of the rectangle
 * @param bottom The bottom edge of the rectangle
 * @see DrawDirtyBlocks
 * @ingroup dirty
 */
inline void AddDirtyBlock(int left, int top, int right, int bottom) { openttd_rust_add_dirty_block(left, top, right, bottom); }

/**
 * This function mark the whole screen as dirty. This results in repainting
 * the whole screen. Use this with care as this function will break the
 * idea about marking only parts of the screen as 'dirty'.
 * @ingroup dirty
 */
inline void MarkWholeScreenDirty() { openttd_rust_mark_whole_screen_dirty(); }

void CheckBlitter();

/**
 * Set up a clipping area for only drawing into a certain area. To do this,
 * Fill a DrawPixelInfo object with the supplied relative rectangle, backup
 * the original (calling) _cur_dpi and assign the just returned DrawPixelInfo
 * _cur_dpi. When you are done, give restore _cur_dpi's original value
 * @param *n the DrawPixelInfo that will be the clipping rectangle box allowed
 * for drawing
 * @param left,top,width,height the relative coordinates of the clipping
 * rectangle relative to the current _cur_dpi. This will most likely be the
 * offset from the calling window coordinates
 * @return return false if the requested rectangle is not possible with the
 * current dpi pointer. Only continue of the return value is true, or you'll
 * get some nasty results
 */
inline bool FillDrawPixelInfo(DrawPixelInfo *n, int left, int top, int width, int height) { return openttd_rust_fill_draw_pixel_info(n, left, top, width, height) != 0; }

inline bool FillDrawPixelInfo(DrawPixelInfo *n, const Rect &r)
{
	return FillDrawPixelInfo(n, r.left, r.top, r.Width(), r.Height());
}

/* window.cpp */
void DrawOverlappedWindowForAll(int left, int top, int right, int bottom);

/**
 * Set or unset the ZZZ cursor.
 * @param busy Whether to show the ZZZ cursor.
 */
inline void SetMouseCursorBusy(bool busy) { openttd_rust_set_mouse_cursor_busy(busy); }

/**
 * Assign a single non-animated sprite to the cursor.
 * @param sprite Sprite to draw for the cursor.
 * @param pal Palette to use for recolouring.
 * @see SetAnimatedMouseCursor
 */
inline void SetMouseCursor(CursorID sprite, PaletteID pal) { openttd_rust_set_mouse_cursor(sprite, pal); }

/**
 * Assign an animation to the cursor.
 * @param table Array of animation states, which lives for the process.
 * @see SetMouseCursor
 */
inline void SetAnimatedMouseCursor(std::span<const AnimCursor> table) { openttd_rust_set_animated_mouse_cursor(table.data(), table.size()); }
inline void CursorTick() { openttd_rust_cursor_tick(); }

/**
 * Update cursor position based on a relative change.
 *
 * @param delta_x How much change in the X position.
 * @param delta_y How much change in the Y position.
 */
inline void CursorVars::UpdateCursorPositionRelative(int delta_x, int delta_y) { openttd_rust_update_cursor_position_relative(delta_x, delta_y); }

/**
 * Update cursor position on mouse movement.
 * @param x New X position.
 * @param y New Y position.
 * @return true, if the OS cursor position should be warped back to this->pos.
 */
inline bool CursorVars::UpdateCursorPosition(int x, int y) { return openttd_rust_update_cursor_position(x, y) != 0; }

/* driver.cpp */
bool ChangeResInGame(int w, int h);
void SortResolutions();
bool ToggleFullScreen(bool fs);

/**
 * Return width of character glyph.
 * @param size  Font of the character
 * @param key   Character code glyph
 * @return Width of the character glyph
 */
inline uint8_t GetCharacterWidth(FontSize size, char32_t key) { return openttd_rust_get_character_width(size, key); }

/**
 * Return the maximum width of single digit.
 * @param size  Font of the digit
 * @return Width of the digit.
 */
inline uint8_t GetDigitWidth(FontSize size = FS_NORMAL) { return openttd_rust_get_digit_width(size); }

/**
 * Get height of a character for a given font size.
 * @param size Font size to get height of
 * @return     Height of characters in the given font (pixels)
 */
inline int GetCharacterHeight(FontSize size) { return _current_fonts[size].metrics.height; }

#endif /* GFX_FUNC_H */
