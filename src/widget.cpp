/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file widget.cpp Handling of the default/simple widgets. */

#include "stdafx.h"
#include "core/backup_type.hpp"
#include "company_func.h"
#include "settings_gui.h"
#include "strings_type.h"
#include "window_gui.h"
#include "viewport_func.h"
#include "zoom_func.h"
#include "strings_func.h"
#include "transparency.h"
#include "core/geometry_func.hpp"
#include "settings_type.h"
#include "querystring_gui.h"

#include "table/sprites.h"
#include "table/strings.h"

#include "rust/service_table_check.hpp"
#include "rust/widget_table.h"

#include "safeguards.h"

extern Dimension GetToolbarMaximalImageSize();

static std::string GetStringForWidget(const Window *w, const NWidgetCore *nwid, bool secondary = false)
{
	StringID stringid = nwid->GetString();
	if (nwid->GetIndex() < 0) {
		if (stringid == STR_NULL) return {};

		return GetString(stringid + (secondary ? 1 : 0));
	}

	return w->GetWidgetString(nwid->GetIndex(), stringid + (secondary ? 1 : 0));
}

/**
 * Calculate x and y coordinates for an aligned object within a window.
 * @param r     Rectangle of the widget to be drawn in.
 * @param d     Dimension of the object to be drawn.
 * @param align Alignment of the object.
 * @return A point containing the position at which to draw.
 */
static inline Point GetAlignedPosition(const Rect &r, const Dimension &d, StringAlignment align)
{
	Point p;
	/* In case we have a RTL language we swap the alignment. */
	if (!(align & SA_FORCE) && _current_text_dir == TD_RTL && (align & SA_HOR_MASK) != SA_HOR_CENTER) align ^= SA_RIGHT;
	switch (align & SA_HOR_MASK) {
		case SA_LEFT:       p.x = r.left; break;
		case SA_HOR_CENTER: p.x = CentreBounds(r.left, r.right, d.width); break;
		case SA_RIGHT:      p.x = r.right + 1 - d.width; break;
		default: NOT_REACHED();
	}
	switch (align & SA_VERT_MASK) {
		case SA_TOP:         p.y = r.top; break;
		case SA_VERT_CENTER: p.y = CentreBounds(r.top, r.bottom, d.height); break;
		case SA_BOTTOM:      p.y = r.bottom + 1 - d.height; break;
		default: NOT_REACHED();
	}
	return p;
}

/**
 * Compute the vertical position of the draggable part of scrollbar
 * @param sb Scrollbar list data
 * @param mi Minimum coordinate of the scroll bar.
 * @param ma Maximum coordinate of the scroll bar.
 * @param horizontal Whether the scrollbar is horizontal or not
 * @return A pair, with first containing the minimum coordinate of the draggable part, and
 *                      second containing the maximum coordinate of the draggable part
 */
static std::pair<int, int> HandleScrollbarHittest(const Scrollbar *sb, int mi, int ma, bool horizontal)
{
	/* Base for reversion */
	int rev_base = mi + ma;
	int button_size = horizontal ? NWidgetScrollbar::GetHorizontalDimension().width : NWidgetScrollbar::GetVerticalDimension().height;

	mi += button_size; // now points to just after the up/left-button
	ma -= button_size; // now points to just before the down/right-button

	int count = sb->GetCount();
	int cap = sb->GetCapacity();

	if (count > cap) {
		int height = ma + 1 - mi;
		int slider_height = std::max(button_size, cap * height / count);
		height -= slider_height;

		mi += height * sb->GetPosition() / (count - cap);
		ma = mi + slider_height - 1;
	}

	/* Reverse coordinates for RTL. */
	if (horizontal && _current_text_dir == TD_RTL) return {rev_base - ma, rev_base - mi};

	return {mi, ma};
}

/**
 * Compute new position of the scrollbar after a click and updates the window flags.
 * @param w Window on which a scroll was performed.
 * @param sb Scrollbar
 * @param x The X coordinate of the mouse click.
 * @param y The Y coordinate of the mouse click.
 * @param mi Minimum coordinate of the scroll bar.
 * @param ma Maximum coordinate of the scroll bar.
 */
static void ScrollbarClickPositioning(Window *w, NWidgetScrollbar *sb, int x, int y, int mi, int ma)
{
	int pos;
	int button_size;
	bool rtl = false;
	bool changed = false;

	if (sb->type == NWID_HSCROLLBAR) {
		pos = x;
		rtl = _current_text_dir == TD_RTL;
		button_size = NWidgetScrollbar::GetHorizontalDimension().width;
	} else {
		pos = y;
		button_size = NWidgetScrollbar::GetVerticalDimension().height;
	}
	if (pos < mi + button_size) {
		/* Pressing the upper button? */
		sb->disp_flags.Set(NWidgetDisplayFlag::ScrollbarUp);
		if (_scroller_click_timeout <= 1) {
			_scroller_click_timeout = 3;
			changed = sb->UpdatePosition(rtl ? 1 : -1);
		}
		w->mouse_capture_widget = sb->GetIndex();
	} else if (pos >= ma - button_size) {
		/* Pressing the lower button? */
		sb->disp_flags.Set(NWidgetDisplayFlag::ScrollbarDown);

		if (_scroller_click_timeout <= 1) {
			_scroller_click_timeout = 3;
			changed = sb->UpdatePosition(rtl ? -1 : 1);
		}
		w->mouse_capture_widget = sb->GetIndex();
	} else {
		auto [start, end] = HandleScrollbarHittest(sb, mi, ma, sb->type == NWID_HSCROLLBAR);

		if (pos < start) {
			changed = sb->UpdatePosition(rtl ? 1 : -1, Scrollbar::SS_BIG);
		} else if (pos > end) {
			changed = sb->UpdatePosition(rtl ? -1 : 1, Scrollbar::SS_BIG);
		} else {
			_scrollbar_start_pos = start - mi - button_size;
			_scrollbar_size = ma - mi - button_size * 2 - (end - start);
			w->mouse_capture_widget = sb->GetIndex();
			_cursorpos_drag_start = _cursor.pos;
		}
	}

	if (changed) {
		/* Position changed so refresh the window */
		w->OnScrollbarScroll(sb->GetIndex());
		w->SetDirty();
	} else {
		/* No change so only refresh this scrollbar */
		sb->SetDirty(w);
	}
}

/**
 * Special handling for the scrollbar widget type.
 * Handles the special scrolling buttons and other scrolling.
 * @param w Window on which a scroll was performed.
 * @param nw Pointer to the scrollbar widget.
 * @param x The X coordinate of the mouse click.
 * @param y The Y coordinate of the mouse click.
 */
void ScrollbarClickHandler(Window *w, NWidgetCore *nw, int x, int y)
{
	int mi, ma;

	if (nw->type == NWID_HSCROLLBAR) {
		mi = nw->pos_x;
		ma = nw->pos_x + nw->current_x;
	} else {
		mi = nw->pos_y;
		ma = nw->pos_y + nw->current_y;
	}
	NWidgetScrollbar *scrollbar = NWidgetCast<NWidgetScrollbar>(nw);
	assert(scrollbar != nullptr);
	ScrollbarClickPositioning(w, scrollbar, x, y, mi, ma);
}

/**
 * Draw frame rectangle.
 * @param left   Left edge of the frame
 * @param top    Top edge of the frame
 * @param right  Right edge of the frame
 * @param bottom Bottom edge of the frame
 * @param colour Colour table to use. @see Colours
 * @param flags  Flags controlling how to draw the frame. @see FrameFlags
 */
void DrawFrameRect(int left, int top, int right, int bottom, Colours colour, FrameFlags flags)
{
	if (flags.Test(FrameFlag::Transparent)) {
		GfxFillRect(left, top, right, bottom, PALETTE_TO_TRANSPARENT, FILLRECT_RECOLOUR);
	} else {
		assert(colour < COLOUR_END);

		const PixelColour dark         = GetColourGradient(colour, SHADE_DARK);
		const PixelColour medium_dark  = GetColourGradient(colour, SHADE_LIGHT);
		const PixelColour medium_light = GetColourGradient(colour, SHADE_LIGHTER);
		const PixelColour light        = GetColourGradient(colour, SHADE_LIGHTEST);
		PixelColour interior;

		Rect outer = {left, top, right, bottom};                   // Outside rectangle
		Rect inner = outer.Shrink(WidgetDimensions::scaled.bevel); // Inside rectangle

		if (flags.Test(FrameFlag::Lowered)) {
			GfxFillRect(outer.left,      outer.top,        inner.left - 1,  outer.bottom, dark);   // Left
			GfxFillRect(inner.left,      outer.top,        outer.right,     inner.top - 1, dark);  // Top
			GfxFillRect(inner.right + 1, inner.top,        outer.right,     inner.bottom,  light); // Right
			GfxFillRect(inner.left,      inner.bottom + 1, outer.right,     outer.bottom, light);  // Bottom
			interior = (flags.Test(FrameFlag::Darkened) ? medium_dark : medium_light);
		} else {
			GfxFillRect(outer.left,      outer.top,        inner.left - 1, inner.bottom,  light); // Left
			GfxFillRect(inner.left,      outer.top,        inner.right,    inner.top - 1, light); // Top
			GfxFillRect(inner.right + 1, outer.top,        outer.right,    inner.bottom,  dark);  // Right
			GfxFillRect(outer.left,      inner.bottom + 1, outer.right,    outer.bottom, dark);   // Bottom
			interior = medium_dark;
		}
		if (!flags.Test(FrameFlag::BorderOnly)) {
			GfxFillRect(inner.left,  inner.top, inner.right, inner.bottom, interior); // Inner
		}
	}
}

void DrawSpriteIgnorePadding(SpriteID img, PaletteID pal, const Rect &r, StringAlignment align)
{
	Point offset;
	Dimension d = GetSpriteSize(img, &offset);
	d.width  -= offset.x;
	d.height -= offset.y;

	Point p = GetAlignedPosition(r, d, align);
	DrawSprite(img, pal, p.x - offset.x, p.y - offset.y);
}

/**
 * Draw an image button.
 * @param r       Rectangle of the button.
 * @param type    Widget type (#WWT_IMGBTN or #WWT_IMGBTN_2).
 * @param colour  Colour of the button.
 * @param clicked Button is clicked.
 * @param img     Sprite to draw.
 * @param align   Alignment of the sprite.
 */
static inline void DrawImageButtons(const Rect &r, WidgetType type, Colours colour, bool clicked, SpriteID img, StringAlignment align)
{
	assert(img != 0);
	DrawFrameRect(r, colour, clicked ? FrameFlag::Lowered : FrameFlags{});

	if ((type & WWT_MASK) == WWT_IMGBTN_2 && clicked) img++; // Show different image when clicked for #WWT_IMGBTN_2.
	DrawSpriteIgnorePadding(img, PAL_NONE, r, align);
}

/**
 * Draw a button with image and rext.
 * @param r       Rectangle of the button.
 * @param colour  Colour of the button.
 * @param clicked Button is clicked.
 * @param img     Image caption.
 * @param text_colour Colour of the text.
 * @param text    Text caption.
 * @param align   Alignment of the caption.
 * @param fs      Font size of the text.
 */
static inline void DrawImageTextButtons(const Rect &r, Colours colour, bool clicked, SpriteID img, TextColour text_colour, const std::string &text, StringAlignment align, FontSize fs)
{
	DrawFrameRect(r, colour, clicked ? FrameFlag::Lowered : FrameFlags{});

	bool rtl = _current_text_dir == TD_RTL;
	int image_width = img != 0 ? std::max<int>(GetSquareScaledSpriteSize(img).width, r.Shrink(WidgetDimensions::scaled.framerect).Height()) : 0;
	Rect r_img = r.Shrink(WidgetDimensions::scaled.framerect).WithWidth(image_width, rtl);
	Rect r_text = r.Shrink(WidgetDimensions::scaled.framerect).Indent(image_width + WidgetDimensions::scaled.hsep_wide, rtl);

	if (img != 0) {
		DrawSpriteIgnorePadding(img, PAL_NONE, r_img, SA_HOR_CENTER | (align & SA_VERT_MASK));
	}

	if (!text.empty()) {
		Dimension d = GetStringBoundingBox(text, fs);
		Point p = GetAlignedPosition(r_text, d, align);
		DrawString(r_text.left, r_text.right, p.y, text, text_colour, align, false, fs);
	}
}

/**
 * Draw the label-part of a widget.
 * @param r       Rectangle of the label background.
 * @param colour  Colour of the text.
 * @param str     Text to draw.
 * @param align   Alignment of the text.
 * @param fs      Font size of the text.
 */
static inline void DrawLabel(const Rect &r, TextColour colour, std::string_view str, StringAlignment align, FontSize fs)
{
	if (str.empty()) return;

	Dimension d = GetStringBoundingBox(str, fs);
	Point p = GetAlignedPosition(r, d, align);
	DrawString(r.left, r.right, p.y, str, colour, align, false, fs);
}

/**
 * Draw text.
 * @param r      Rectangle of the background.
 * @param colour Colour of the text.
 * @param str    Text to draw.
 * @param align  Alignment of the text.
 * @param fs     Font size of the text.
 */
static inline void DrawText(const Rect &r, TextColour colour, std::string_view str, StringAlignment align, FontSize fs)
{
	if (str.empty()) return;

	Dimension d = GetStringBoundingBox(str, fs);
	Point p = GetAlignedPosition(r, d, align);
	DrawString(r.left, r.right, p.y, str, colour, align, false, fs);
}

/**
 * Draw an inset widget.
 * @param r           Rectangle of the background.
 * @param colour      Colour of the inset.
 * @param text_colour Colour of the text.
 * @param str         Text to draw.
 * @param align       Alignment of the text.
 * @param fs          Font size of the text.
 */
static inline void DrawInset(const Rect &r, Colours colour, TextColour text_colour, std::string_view str, StringAlignment align, FontSize fs)
{
	DrawFrameRect(r, colour, {FrameFlag::Lowered, FrameFlag::Darkened});
	if (!str.empty()) DrawString(r.Shrink(WidgetDimensions::scaled.inset), str, text_colour, align, false, fs);
}

/**
 * Draw a matrix widget.
 * @param r       Rectangle of the matrix background.
 * @param colour  Colour of the background.
 * @param clicked Matrix is rendered lowered.
 * @param num_columns The number of columns in the matrix.
 * @param num_rows The number of rows in the matrix.
 * @param resize_x Matrix resize unit size.
 * @param resize_y Matrix resize unit size.
 */
static inline void DrawMatrix(const Rect &r, Colours colour, bool clicked, uint32_t num_columns, uint32_t num_rows, uint resize_x, uint resize_y)
{
	DrawFrameRect(r, colour, clicked ? FrameFlag::Lowered : FrameFlags{});

	int column_width; // Width of a single column in the matrix.
	if (num_columns == 0) {
		column_width = resize_x;
		num_columns = r.Width() / column_width;
	} else {
		column_width = r.Width() / num_columns;
	}

	int row_height; // Height of a single row in the matrix.
	if (num_rows == 0) {
		row_height = resize_y;
		num_rows = r.Height() / row_height;
	} else {
		row_height = r.Height() / num_rows;
	}

	PixelColour col = GetColourGradient(colour, SHADE_LIGHTER);

	int x = r.left;
	for (int ctr = num_columns; ctr > 1; ctr--) {
		x += column_width;
		GfxFillRect(x, r.top + WidgetDimensions::scaled.bevel.top, x + WidgetDimensions::scaled.bevel.left - 1, r.bottom - WidgetDimensions::scaled.bevel.bottom, col);
	}

	x = r.top;
	for (int ctr = num_rows; ctr > 1; ctr--) {
		x += row_height;
		GfxFillRect(r.left + WidgetDimensions::scaled.bevel.left, x, r.right - WidgetDimensions::scaled.bevel.right, x + WidgetDimensions::scaled.bevel.top - 1, col);
	}

	col = GetColourGradient(colour, SHADE_NORMAL);

	x = r.left - 1;
	for (int ctr = num_columns; ctr > 1; ctr--) {
		x += column_width;
		GfxFillRect(x - WidgetDimensions::scaled.bevel.right + 1, r.top + WidgetDimensions::scaled.bevel.top, x, r.bottom - WidgetDimensions::scaled.bevel.bottom, col);
	}

	x = r.top - 1;
	for (int ctr = num_rows; ctr > 1; ctr--) {
		x += row_height;
		GfxFillRect(r.left + WidgetDimensions::scaled.bevel.left, x - WidgetDimensions::scaled.bevel.bottom + 1, r.right - WidgetDimensions::scaled.bevel.right, x, col);
	}
}

/**
 * Draw a vertical scrollbar.
 * @param r            Rectangle of the scrollbar widget.
 * @param colour       Colour of the scrollbar widget.
 * @param up_clicked   Up-arrow is clicked.
 * @param bar_dragged  Bar is dragged.
 * @param down_clicked Down-arrow is clicked.
 * @param scrollbar    Scrollbar size, offset, and capacity information.
 */
static inline void DrawVerticalScrollbar(const Rect &r, Colours colour, bool up_clicked, bool bar_dragged, bool down_clicked, const Scrollbar *scrollbar)
{
	int height = NWidgetScrollbar::GetVerticalDimension().height;

	/* draw up/down buttons */
	DrawImageButtons(r.WithHeight(height, false),  NWID_VSCROLLBAR, colour, up_clicked,   SPR_ARROW_UP,   SA_CENTER);
	DrawImageButtons(r.WithHeight(height, true),   NWID_VSCROLLBAR, colour, down_clicked, SPR_ARROW_DOWN, SA_CENTER);

	PixelColour c1 = GetColourGradient(colour, SHADE_DARK);
	PixelColour c2 = GetColourGradient(colour, SHADE_LIGHTEST);

	/* draw "shaded" background */
	Rect bg = r.Shrink(0, height);
	GfxFillRect(bg, c2);
	GfxFillRect(bg, c1, FILLRECT_CHECKER);

	/* track positions. These fractions are based on original 1x dimensions, but scale better. */
	int left  = r.left + r.Width() * 3 / 11; /*  left track is positioned 3/11ths from the left */
	int right = r.left + r.Width() * 8 / 11; /* right track is positioned 8/11ths from the left */
	const uint8_t bl = WidgetDimensions::scaled.bevel.left;
	const uint8_t br = WidgetDimensions::scaled.bevel.right;

	/* draw shaded lines */
	GfxFillRect(bg.WithX(left - bl,  left       - 1), c1);
	GfxFillRect(bg.WithX(left,       left + br  - 1), c2);
	GfxFillRect(bg.WithX(right - bl, right      - 1), c1);
	GfxFillRect(bg.WithX(right,      right + br - 1), c2);

	auto [top, bottom] = HandleScrollbarHittest(scrollbar, r.top, r.bottom, false);
	DrawFrameRect(r.left, top, r.right, bottom, colour, bar_dragged ? FrameFlag::Lowered : FrameFlags{});
}

/**
 * Draw a horizontal scrollbar.
 * @param r             Rectangle of the scrollbar widget.
 * @param colour        Colour of the scrollbar widget.
 * @param left_clicked  Left-arrow is clicked.
 * @param bar_dragged   Bar is dragged.
 * @param right_clicked Right-arrow is clicked.
 * @param scrollbar     Scrollbar size, offset, and capacity information.
 */
static inline void DrawHorizontalScrollbar(const Rect &r, Colours colour, bool left_clicked, bool bar_dragged, bool right_clicked, const Scrollbar *scrollbar)
{
	int width = NWidgetScrollbar::GetHorizontalDimension().width;

	DrawImageButtons(r.WithWidth(width, false), NWID_HSCROLLBAR, colour, left_clicked,  SPR_ARROW_LEFT,  SA_CENTER);
	DrawImageButtons(r.WithWidth(width, true),  NWID_HSCROLLBAR, colour, right_clicked, SPR_ARROW_RIGHT, SA_CENTER);

	PixelColour c1 = GetColourGradient(colour, SHADE_DARK);
	PixelColour c2 = GetColourGradient(colour, SHADE_LIGHTEST);

	/* draw "shaded" background */
	Rect bg = r.Shrink(width, 0);
	GfxFillRect(bg, c2);
	GfxFillRect(bg, c1, FILLRECT_CHECKER);

	/* track positions. These fractions are based on original 1x dimensions, but scale better. */
	int top    = r.top + r.Height() * 3 / 11; /*    top track is positioned 3/11ths from the top */
	int bottom = r.top + r.Height() * 8 / 11; /* bottom track is positioned 8/11ths from the top */
	const uint8_t bt = WidgetDimensions::scaled.bevel.top;
	const uint8_t bb = WidgetDimensions::scaled.bevel.bottom;

	/* draw shaded lines */
	GfxFillRect(bg.WithY(top - bt,    top         - 1), c1);
	GfxFillRect(bg.WithY(top,         top + bb    - 1), c2);
	GfxFillRect(bg.WithY(bottom - bt, bottom      - 1), c1);
	GfxFillRect(bg.WithY(bottom,      bottom + bb - 1), c2);

	/* draw actual scrollbar */
	auto [left, right] = HandleScrollbarHittest(scrollbar, r.left, r.right, true);
	DrawFrameRect(left, r.top, right, r.bottom, colour, bar_dragged ? FrameFlag::Lowered : FrameFlags{});
}

/**
 * Draw a frame widget.
 * @param r           Rectangle of the frame.
 * @param colour      Colour of the frame.
 * @param text_colour Colour of the text.
 * @param str         Text of the frame.
 * @param align       Alignment of the text in the frame.
 * @param fs          Font size of the text.
 */
static inline void DrawFrame(const Rect &r, Colours colour, TextColour text_colour, std::string_view str, StringAlignment align, FontSize fs)
{
	int x2 = r.left; // by default the left side is the left side of the widget

	if (!str.empty()) x2 = DrawString(r.left + WidgetDimensions::scaled.frametext.left, r.right - WidgetDimensions::scaled.frametext.right, r.top, str, text_colour, align, false, fs);

	PixelColour c1 = GetColourGradient(colour, SHADE_DARK);
	PixelColour c2 = GetColourGradient(colour, SHADE_LIGHTEST);

	/* If the frame has text, adjust the top bar to fit half-way through */
	Rect inner = r.Shrink(ScaleGUITrad(1));
	if (!str.empty()) inner.top = r.top + GetCharacterHeight(FS_NORMAL) / 2;

	Rect outer  = inner.Expand(WidgetDimensions::scaled.bevel);
	Rect inside = inner.Shrink(WidgetDimensions::scaled.bevel);

	if (_current_text_dir == TD_LTR) {
		/* Line from upper left corner to start of text */
		GfxFillRect(outer.left, outer.top, r.left + WidgetDimensions::scaled.frametext.left - WidgetDimensions::scaled.bevel.left - 1, inner.top  - 1, c1);
		GfxFillRect(inner.left, inner.top, r.left + WidgetDimensions::scaled.frametext.left - WidgetDimensions::scaled.bevel.left - 1, inside.top - 1, c2);

		/* Line from end of text to upper right corner */
		GfxFillRect(x2 + WidgetDimensions::scaled.bevel.right, outer.top, inner.right,  inner.top  - 1, c1);
		GfxFillRect(x2 + WidgetDimensions::scaled.bevel.right, inner.top, inside.right, inside.top - 1, c2);
	} else {
		/* Line from upper left corner to start of text */
		GfxFillRect(outer.left, outer.top, x2 - WidgetDimensions::scaled.bevel.left - 1, inner.top  - 1, c1);
		GfxFillRect(inner.left, inner.top, x2 - WidgetDimensions::scaled.bevel.left - 1, inside.top - 1, c2);

		/* Line from end of text to upper right corner */
		GfxFillRect(r.right - WidgetDimensions::scaled.frametext.right + WidgetDimensions::scaled.bevel.right, outer.top, inner.right,  inner.top  - 1, c1);
		GfxFillRect(r.right - WidgetDimensions::scaled.frametext.right + WidgetDimensions::scaled.bevel.right, inner.top, inside.right, inside.top - 1, c2);
	}

	/* Line from upper left corner to bottom left corner */
	GfxFillRect(outer.left, inner.top,  inner.left  - 1, inner.bottom,  c1);
	GfxFillRect(inner.left, inside.top, inside.left - 1, inside.bottom, c2);

	/* Line from upper right corner to bottom right corner */
	GfxFillRect(inside.right + 1, inner.top, inner.right, inside.bottom, c1);
	GfxFillRect(inner.right  + 1, outer.top, outer.right, inner.bottom,  c2);

	/* Line from bottom left corner to bottom right corner */
	GfxFillRect(inner.left, inside.bottom + 1, inner.right, inner.bottom, c1);
	GfxFillRect(outer.left, inner.bottom  + 1, outer.right, outer.bottom, c2);
}

/**
 * Draw a shade box.
 * @param r       Rectangle of the box.
 * @param colour  Colour of the shade box.
 * @param clicked Box is lowered.
 */
static inline void DrawShadeBox(const Rect &r, Colours colour, bool clicked)
{
	DrawImageButtons(r, WWT_SHADEBOX, colour, clicked, clicked ? SPR_WINDOW_SHADE: SPR_WINDOW_UNSHADE, SA_CENTER);
}

/**
 * Draw a sticky box.
 * @param r       Rectangle of the box.
 * @param colour  Colour of the sticky box.
 * @param clicked Box is lowered.
 */
static inline void DrawStickyBox(const Rect &r, Colours colour, bool clicked)
{
	DrawImageButtons(r, WWT_STICKYBOX, colour, clicked, clicked ? SPR_PIN_UP : SPR_PIN_DOWN, SA_CENTER);
}

/**
 * Draw a defsize box.
 * @param r       Rectangle of the box.
 * @param colour  Colour of the defsize box.
 * @param clicked Box is lowered.
 */
static inline void DrawDefSizeBox(const Rect &r, Colours colour, bool clicked)
{
	DrawImageButtons(r, WWT_DEFSIZEBOX, colour, clicked, SPR_WINDOW_DEFSIZE, SA_CENTER);
}

/**
 * Draw a NewGRF debug box.
 * @param r       Rectangle of the box.
 * @param colour  Colour of the debug box.
 * @param clicked Box is lowered.
 */
static inline void DrawDebugBox(const Rect &r, Colours colour, bool clicked)
{
	DrawImageButtons(r, WWT_DEBUGBOX, colour, clicked, SPR_WINDOW_DEBUG, SA_CENTER);
}

/**
 * Draw a resize box.
 * @param r       Rectangle of the box.
 * @param colour  Colour of the resize box.
 * @param at_left Resize box is at left-side of the window,
 * @param clicked Box is lowered.
 * @param bevel   Draw bevel iff set.
 */
static inline void DrawResizeBox(const Rect &r, Colours colour, bool at_left, bool clicked, bool bevel)
{
	if (bevel) {
		DrawFrameRect(r, colour, clicked ? FrameFlag::Lowered : FrameFlags{});
	} else if (clicked) {
		GfxFillRect(r.Shrink(WidgetDimensions::scaled.bevel), GetColourGradient(colour, SHADE_LIGHTER));
	}
	DrawSpriteIgnorePadding(at_left ? SPR_WINDOW_RESIZE_LEFT : SPR_WINDOW_RESIZE_RIGHT, PAL_NONE, r.Shrink(ScaleGUITrad(2)), at_left ? (SA_LEFT | SA_BOTTOM | SA_FORCE) : (SA_RIGHT | SA_BOTTOM | SA_FORCE));
}

/**
 * Draw a close box.
 * @param r      Rectangle of the box.`
 * @param colour Colour of the close box.
 */
static inline void DrawCloseBox(const Rect &r, Colours colour)
{
	if (colour != COLOUR_WHITE) DrawFrameRect(r, colour, {});
	Point offset;
	Dimension d = GetSpriteSize(SPR_CLOSEBOX, &offset);
	d.width  -= offset.x;
	d.height -= offset.y;
	int s = ScaleSpriteTrad(1); /* Offset to account for shadow of SPR_CLOSEBOX */
	DrawSprite(SPR_CLOSEBOX, (colour != COLOUR_WHITE ? TC_BLACK : TC_SILVER) | (1U << PALETTE_TEXT_RECOLOUR), CentreBounds(r.left, r.right, d.width - s) - offset.x, CentreBounds(r.top, r.bottom, d.height - s) - offset.y);
}

/**
 * Draw a caption bar.
 * @param r           Rectangle of the bar.
 * @param colour      Colour of the window.
 * @param owner       'Owner' of the window.
 * @param text_colour Colour of the text.
 * @param str         Text to draw in the bar.
 * @param align       Alignment of the text.
 * @param fs          Font size of the text.
 */
void DrawCaption(const Rect &r, Colours colour, Owner owner, TextColour text_colour, std::string_view str, StringAlignment align, FontSize fs)
{
	bool company_owned = owner < MAX_COMPANIES;

	DrawFrameRect(r, colour, FrameFlag::BorderOnly);
	Rect ir = r.Shrink(WidgetDimensions::scaled.bevel);
	DrawFrameRect(ir, colour, company_owned ? FrameFlags{FrameFlag::Lowered, FrameFlag::Darkened, FrameFlag::BorderOnly} : FrameFlags{FrameFlag::Lowered, FrameFlag::Darkened});

	if (company_owned) {
		GfxFillRect(ir.Shrink(WidgetDimensions::scaled.bevel), GetColourGradient(_company_colours[owner], SHADE_NORMAL));
	}

	if (str.empty()) return;

	Dimension d = GetStringBoundingBox(str);
	Point p = GetAlignedPosition(r, d, align);
	DrawString(r.left + WidgetDimensions::scaled.captiontext.left, r.right - WidgetDimensions::scaled.captiontext.left, p.y, str, text_colour, align, false, fs);
}

/**
 * Draw a button with a dropdown (#WWT_DROPDOWN and #NWID_BUTTON_DROPDOWN).
 * @param r                Rectangle containing the widget.
 * @param colour           Background colour of the widget.
 * @param clicked_button   The button-part is clicked.
 * @param clicked_dropdown The drop-down part is clicked.
 * @param str              Text of the button.
 * @param align            Alignment of the text within the dropdown.
 *
 * @note Magic constants are also used in #NWidgetLeaf::ButtonHit.
 */
static inline void DrawButtonDropdown(const Rect &r, Colours colour, bool clicked_button, bool clicked_dropdown, std::string_view str, StringAlignment align)
{
	bool rtl = _current_text_dir == TD_RTL;

	Rect text = r.Indent(NWidgetLeaf::dropdown_dimension.width, !rtl);
	DrawFrameRect(text, colour, clicked_button ? FrameFlag::Lowered : FrameFlags{});
	if (!str.empty()) {
		text = text.CentreToHeight(GetCharacterHeight(FS_NORMAL)).Shrink(WidgetDimensions::scaled.dropdowntext, RectPadding::zero);
		DrawString(text, str, TC_BLACK, align);
	}

	Rect button = r.WithWidth(NWidgetLeaf::dropdown_dimension.width, !rtl);
	DrawImageButtons(button, WWT_DROPDOWN, colour, clicked_dropdown, SPR_ARROW_DOWN, SA_CENTER);
}

/**
 * Paint all widgets of a window.
 */
void Window::DrawWidgets() const
{
	this->nested_root->Draw(this);

	if (this->flags.Test(WindowFlag::WhiteBorder)) {
		DrawFrameRect(0, 0, this->width - 1, this->height - 1, COLOUR_WHITE, FrameFlag::BorderOnly);
	}

	if (this->flags.Test(WindowFlag::Highlighted)) {
		extern bool _window_highlight_colour;
		for (const auto &pair : this->widget_lookup) {
			const NWidgetBase *widget = pair.second;
			if (!widget->IsHighlighted()) continue;

			Rect outer = widget->GetCurrentRect();
			Rect inner = outer.Shrink(WidgetDimensions::scaled.bevel).Expand(1);

			PixelColour colour = _string_colourmap[_window_highlight_colour ? widget->GetHighlightColour() : TC_WHITE];

			GfxFillRect(outer.left,     outer.top,    inner.left,      inner.bottom, colour);
			GfxFillRect(inner.left + 1, outer.top,    inner.right - 1, inner.top,    colour);
			GfxFillRect(inner.right,    outer.top,    outer.right,     inner.bottom, colour);
			GfxFillRect(outer.left + 1, inner.bottom, outer.right - 1, outer.bottom, colour);
		}
	}
}

/**
 * Draw a sort button's up or down arrow symbol.
 * @param widget Sort button widget
 * @param state State of sort button
 */
void Window::DrawSortButtonState(WidgetID widget, SortButtonState state) const
{
	if (state == SBS_OFF) return;

	assert(!this->widget_lookup.empty());
	Rect r = this->GetWidget<NWidgetBase>(widget)->GetCurrentRect();

	/* Sort button uses the same sprites as vertical scrollbar */
	Dimension dim = NWidgetScrollbar::GetVerticalDimension();

	DrawSpriteIgnorePadding(state == SBS_DOWN ? SPR_ARROW_DOWN : SPR_ARROW_UP, PAL_NONE, r.WithWidth(dim.width, _current_text_dir == TD_LTR), SA_CENTER);
}

/**
 * Get width of up/down arrow of sort button state.
 * @return Width of space required by sort button arrow.
 */
int Window::SortButtonWidth()
{
	return NWidgetScrollbar::GetVerticalDimension().width + 1;
}

bool _draw_widget_outlines;

static void DrawOutline(const Window *, const NWidgetBase *wid)
{
	if (!_draw_widget_outlines || wid->current_x == 0 || wid->current_y == 0) return;

	DrawRectOutline(wid->GetCurrentRect(), PC_WHITE, 1, 4);
}

/**
 * @fn void NWidgetBase::Draw(const Window *w)
 * Draw the widgets of the tree.
 * The function calls #Window::DrawWidget for each widget with a non-negative index, after the widget itself is painted.
 * @param w Window that owns the tree.
 */
void NWidgetBase::Draw(const Window *w)
{
	if (this->custom != nullptr) {
		this->custom->draw(this, w);
	} else {
		this->DrawClass(w);
	}
}

/**
 * Draw the widget as its own class does, below any class of a window file.
 * @param w Window that owns the tree.
 */
void NWidgetBase::DrawClass(const Window *w)
{
	switch (this->widget_class) {
		case NWidgetClass::Container:
		case NWidgetClass::Horizontal:
		case NWidgetClass::HorizontalLTR:
		case NWidgetClass::Vertical: static_cast<NWidgetContainer *>(this)->DrawSelf(w); break;
		case NWidgetClass::Stacked: static_cast<NWidgetStacked *>(this)->DrawSelf(w); break;
		case NWidgetClass::Layer: static_cast<NWidgetLayer *>(this)->DrawSelf(w); break;
		case NWidgetClass::Matrix: static_cast<NWidgetMatrix *>(this)->DrawSelf(w); break;
		case NWidgetClass::Spacer: static_cast<NWidgetSpacer *>(this)->DrawSelf(w); break;
		case NWidgetClass::Background: static_cast<NWidgetBackground *>(this)->DrawSelf(w); break;
		case NWidgetClass::Viewport: static_cast<NWidgetViewport *>(this)->DrawSelf(w); break;
		case NWidgetClass::Scrollbar: static_cast<NWidgetScrollbar *>(this)->DrawSelf(w); break;
		case NWidgetClass::Leaf: static_cast<NWidgetLeaf *>(this)->DrawSelf(w); break;
		default: NOT_REACHED(); // Pure virtual: the class of the window file draws all of it.
	}
}

void NWidgetContainer::DrawSelf(const Window *w)
{
	for (const auto &child_wid : this->children) {
		child_wid->Draw(w);
	}

	DrawOutline(w, this);
}

void NWidgetStacked::DrawSelf(const Window *w)
{
	if (this->shown_plane >= SZSP_BEGIN) return;

	assert(static_cast<size_t>(this->shown_plane) < this->children.size());
	this->children[shown_plane]->Draw(w);
	DrawOutline(w, this);
}

void NWidgetLayer::DrawSelf(const Window *w)
{
	/* Draw in reverse order, as layers are arranged top-down. */
	for (auto it = std::rbegin(this->children); it != std::rend(this->children); ++it) {
		(*it)->Draw(w);
	}

	DrawOutline(w, this);
}

void NWidgetSpacer::DrawSelf(const Window *w)
{
	/* Spacer widget is never normally visible. */

	if (_draw_widget_outlines && this->current_x != 0 && this->current_y != 0) {
		/* Spacers indicate a potential design issue, so get extra highlighting. */
		GfxFillRect(this->GetCurrentRect(), PC_WHITE, FILLRECT_CHECKER);

		DrawOutline(w, this);
	}
}

void NWidgetMatrix::DrawSelf(const Window *w)
{
	/* Fill the background. */
	GfxFillRect(this->GetCurrentRect(), GetColourGradient(this->colour, SHADE_LIGHT));

	/* Set up a clipping area for the previews. */
	bool rtl = _current_text_dir == TD_RTL;
	DrawPixelInfo tmp_dpi;
	if (!FillDrawPixelInfo(&tmp_dpi, this->pos_x + (rtl ? this->pip.pip_post : this->pip.pip_pre), this->pos_y + this->pip.pip_pre, this->current_x - this->pip.pip_pre - this->pip.pip_post, this->current_y - this->pip.pip_pre - this->pip.pip_post)) return;

	{
		AutoRestoreBackup dpi_backup(_cur_dpi, &tmp_dpi);

		/* Get the appropriate offsets so we can draw the right widgets. */
		NWidgetCore *child = NWidgetCast<NWidgetCore>(this->children.front());
		assert(child != nullptr);
		OpenTTDNWidgetScrollOffsets offsets;
		openttd_rust_nwidget_matrix_get_scroll_offsets(this, &offsets);
		const auto [start_x, start_y, base_offs_x, base_offs_y] = offsets;

		int offs_y = base_offs_y;
		for (int y = start_y; y < start_y + this->matrix.widgets_y + 1; y++, offs_y += this->matrix.widget_h) {
			/* Are we within bounds? */
			if (offs_y + child->smallest_y <= 0) continue;
			if (offs_y >= (int)this->current_y) break;

			/* We've passed our amount of widgets. */
			if (y * this->matrix.widgets_x >= this->matrix.count) break;

			int offs_x = base_offs_x;
			for (int x = start_x; x < start_x + this->matrix.widgets_x + 1; x++, offs_x += rtl ? -this->matrix.widget_w : this->matrix.widget_w) {
				/* Are we within bounds? */
				if (offs_x + child->smallest_x <= 0) continue;
				if (offs_x >= (int)this->current_x) continue;

				/* Do we have this many widgets? */
				this->matrix.current_element = y * this->matrix.widgets_x + x;
				if (this->matrix.current_element >= this->matrix.count) break;

				child->AssignSizePosition(ST_RESIZE, offs_x, offs_y, child->smallest_x, child->smallest_y, rtl);
				child->SetLowered(this->matrix.clicked == this->matrix.current_element);
				child->Draw(w);
			}
		}
	}

	DrawOutline(w, this);
}

void NWidgetBackground::DrawSelf(const Window *w)
{
	if (this->current_x == 0 || this->current_y == 0) return;

	Rect r = this->GetCurrentRect();

	const DrawPixelInfo *dpi = _cur_dpi;
	if (dpi->left > r.right || dpi->left + dpi->width <= r.left || dpi->top > r.bottom || dpi->top + dpi->height <= r.top) return;

	switch (this->type) {
		case WWT_PANEL:
			DrawFrameRect(r, this->colour, this->IsLowered() ? FrameFlag::Lowered : FrameFlags{});
			break;

		case WWT_FRAME:
			DrawFrame(r, this->colour, this->text_colour, GetStringForWidget(w, this), this->align, this->text_size);
			break;

		case WWT_INSET:
			DrawInset(r, this->colour, this->text_colour, GetStringForWidget(w, this), this->align, this->text_size);
			break;

		default:
			NOT_REACHED();
	}

	if (this->index >= 0) w->DrawWidget(r, this->index);
	if (!this->children.empty()) this->children.front()->Draw(w);

	if (this->IsDisabled()) {
		GfxFillRect(r.Shrink(WidgetDimensions::scaled.bevel), GetColourGradient(this->colour, SHADE_DARKER), FILLRECT_CHECKER);
	}

	DrawOutline(w, this);
}

void NWidgetViewport::DrawSelf(const Window *w)
{
	if (this->current_x == 0 || this->current_y == 0) return;

	if (this->disp_flags.Test(NWidgetDisplayFlag::NoTransparency)) {
		TransparencyOptionBits to_backup = _transparency_opt;
		_transparency_opt &= (1 << TO_SIGNS) | (1 << TO_TEXT); // Disable all transparency, except textual stuff
		w->DrawViewport();
		_transparency_opt = to_backup;
	} else {
		w->DrawViewport();
	}

	/* Optionally shade the viewport. */
	if (this->disp_flags.Any({NWidgetDisplayFlag::ShadeGrey, NWidgetDisplayFlag::ShadeDimmed})) {
		GfxFillRect(this->GetCurrentRect(), this->disp_flags.Test(NWidgetDisplayFlag::ShadeDimmed) ? PALETTE_TO_TRANSPARENT : PALETTE_NEWSPAPER, FILLRECT_RECOLOUR);
	}

	DrawOutline(w, this);
}

/**
 * Initialize the viewport of the window.
 * @param w            Window owning the viewport.
 * @param focus        Either the tile index or vehicle ID to focus.
 * @param zoom         Zoom level.
 */
void NWidgetViewport::InitializeViewport(Window *w, std::variant<TileIndex, VehicleID> focus, ZoomLevel zoom)
{
	InitializeWindowViewport(w, this->pos_x, this->pos_y, this->current_x, this->current_y, focus, zoom);
}

/**
 * Update the position and size of the viewport (after eg a resize).
 * @param w Window owning the viewport.
 */
void NWidgetViewport::UpdateViewportCoordinates(Window *w)
{
	if (w->viewport == nullptr) return;

	Viewport &vp = *w->viewport;
	vp.left = w->left + this->pos_x;
	vp.top  = w->top + this->pos_y;
	vp.width  = this->current_x;
	vp.height = this->current_y;

	vp.virtual_width  = ScaleByZoom(vp.width, vp.zoom);
	vp.virtual_height = ScaleByZoom(vp.height, vp.zoom);
}

void NWidgetScrollbar::DrawSelf(const Window *w)
{
	if (this->current_x == 0 || this->current_y == 0) return;

	Rect r = this->GetCurrentRect();

	const DrawPixelInfo *dpi = _cur_dpi;
	if (dpi->left > r.right || dpi->left + dpi->width <= r.left || dpi->top > r.bottom || dpi->top + dpi->height <= r.top) return;

	bool up_lowered = this->disp_flags.Test(NWidgetDisplayFlag::ScrollbarUp);
	bool down_lowered = this->disp_flags.Test(NWidgetDisplayFlag::ScrollbarDown);
	bool middle_lowered = !this->disp_flags.Any({NWidgetDisplayFlag::ScrollbarUp, NWidgetDisplayFlag::ScrollbarDown}) && w->mouse_capture_widget == this->index;

	if (this->type == NWID_HSCROLLBAR) {
		DrawHorizontalScrollbar(r, this->colour, up_lowered, middle_lowered, down_lowered, this);
	} else {
		DrawVerticalScrollbar(r, this->colour, up_lowered, middle_lowered, down_lowered, this);
	}

	if (this->IsDisabled()) {
		GfxFillRect(r.Shrink(WidgetDimensions::scaled.bevel), GetColourGradient(this->colour, SHADE_DARKER), FILLRECT_CHECKER);
	}

	DrawOutline(w, this);
}

/**
 * Nested leaf widget.
 * @param tp     Type of leaf widget.
 * @param colour Colour of the leaf widget.
 * @param index  Index of the widget.
 * @param data   Data of the widget.
 * @param tip    Tooltip of the widget.
 */
NWidgetLeaf::NWidgetLeaf(WidgetType tp, Colours colour, WidgetID index, const WidgetData &data, StringID tip)
{
	if (colour != INVALID_COLOUR) {
		if (tp == WWT_EMPTY) [[unlikely]] throw std::runtime_error("WWT_EMPTY should not have a colour");
		if (tp == WWT_TEXT) [[unlikely]] throw std::runtime_error("WWT_TEXT should not have a colour");
		if (tp == WWT_LABEL) [[unlikely]] throw std::runtime_error("WWT_LABEL should not have a colour");
	}
	openttd_rust_nwidget_init_leaf(this, tp, colour, index, &data, tip);
}

void NWidgetLeaf::DrawSelf(const Window *w)
{
	if (this->current_x == 0 || this->current_y == 0) return;

	/* Setup a clipping rectangle... for WWT_EMPTY or WWT_TEXT, an extra scaled pixel is allowed in case text shadow encroaches. */
	int extra = (this->type == WWT_EMPTY || this->type == WWT_TEXT) ? ScaleGUITrad(1) : 0;
	DrawPixelInfo new_dpi;
	if (!FillDrawPixelInfo(&new_dpi, this->pos_x, this->pos_y, this->current_x + extra, this->current_y + extra)) return;
	/* ...but keep coordinates relative to the window. */
	new_dpi.left += this->pos_x;
	new_dpi.top += this->pos_y;

	AutoRestoreBackup dpi_backup(_cur_dpi, &new_dpi);

	Rect r = this->GetCurrentRect();

	bool clicked = this->IsLowered();
	switch (this->type) {
		case WWT_EMPTY:
			/* WWT_EMPTY used as a spacer indicates a potential design issue. */
			if (this->index == -1 && _draw_widget_outlines) {
				GfxFillRect(r, PC_BLACK, FILLRECT_CHECKER);
			}
			break;

		case WWT_PUSHBTN:
			DrawFrameRect(r, this->colour, clicked ? FrameFlag::Lowered : FrameFlags{});
			break;

		case WWT_BOOLBTN: {
			Point pt = GetAlignedPosition(r, Dimension(SETTING_BUTTON_WIDTH, SETTING_BUTTON_HEIGHT), this->align);
			Colours button_colour = this->widget_data.alternate_colour;
			if (button_colour == INVALID_COLOUR) button_colour = this->colour;
			DrawBoolButton(pt.x, pt.y, button_colour, this->colour, clicked, !this->IsDisabled());
			break;
		}

		case WWT_IMGBTN:
		case WWT_PUSHIMGBTN:
		case WWT_IMGBTN_2:
			DrawImageButtons(r, this->type, this->colour, clicked, this->widget_data.sprite, this->align);
			break;

		case WWT_TEXTBTN:
		case WWT_PUSHTXTBTN:
		case WWT_TEXTBTN_2:
			DrawFrameRect(r, this->colour, clicked ? FrameFlag::Lowered : FrameFlags{});
			DrawLabel(r, this->text_colour, GetStringForWidget(w, this, (type & WWT_MASK) == WWT_TEXTBTN_2 && clicked), this->align, this->text_size);
			break;

		case WWT_IMGTEXTBTN:
		case WWT_PUSHIMGTEXTBTN:
			DrawImageTextButtons(r, this->colour, clicked, this->widget_data.sprite, this->text_colour, GetStringForWidget(w, this), this->align, this->text_size);
			break;

		case WWT_ARROWBTN:
		case WWT_PUSHARROWBTN: {
			SpriteID sprite;
			switch (this->widget_data.arrow_widget_type) {
				case AWV_DECREASE: sprite = _current_text_dir != TD_RTL ? SPR_ARROW_LEFT : SPR_ARROW_RIGHT; break;
				case AWV_INCREASE: sprite = _current_text_dir == TD_RTL ? SPR_ARROW_LEFT : SPR_ARROW_RIGHT; break;
				case AWV_LEFT:     sprite = SPR_ARROW_LEFT;  break;
				case AWV_RIGHT:    sprite = SPR_ARROW_RIGHT; break;
				default: NOT_REACHED();
			}
			DrawImageButtons(r, WWT_PUSHIMGBTN, this->colour, clicked, sprite, this->align);
			break;
		}

		case WWT_LABEL:
			DrawLabel(r, this->text_colour, GetStringForWidget(w, this), this->align, this->text_size);
			break;

		case WWT_TEXT:
			DrawText(r, this->text_colour, GetStringForWidget(w, this), this->align, this->text_size);
			break;

		case WWT_MATRIX:
			DrawMatrix(r, this->colour, clicked, this->widget_data.matrix.width, this->widget_data.matrix.height, this->resize_x, this->resize_y);
			break;

		case WWT_EDITBOX: {
			const QueryString *query = w->GetQueryString(this->index);
			if (query != nullptr) query->DrawEditBox(w, this->index);
			break;
		}

		case WWT_CAPTION:
			DrawCaption(r, this->colour, w->owner, this->text_colour, GetStringForWidget(w, this), this->align, this->text_size);
			break;

		case WWT_SHADEBOX:
			DrawShadeBox(r, this->colour, w->IsShaded());
			break;

		case WWT_DEBUGBOX:
			DrawDebugBox(r, this->colour, clicked);
			break;

		case WWT_STICKYBOX:
			DrawStickyBox(r, this->colour, w->flags.Test(WindowFlag::Sticky));
			break;

		case WWT_DEFSIZEBOX:
			DrawDefSizeBox(r, this->colour, clicked);
			break;

		case WWT_RESIZEBOX:
			DrawResizeBox(r, this->colour, this->pos_x < (w->width / 2), w->flags.Test(WindowFlag::SizingLeft) || w->flags.Test(WindowFlag::SizingRight), this->widget_data.resize_widget_type == RWV_SHOW_BEVEL);
			break;

		case WWT_CLOSEBOX:
			DrawCloseBox(r, this->colour);
			break;

		case WWT_DROPDOWN:
			DrawButtonDropdown(r, this->colour, false, clicked, GetStringForWidget(w, this), this->align);
			break;

		case NWID_BUTTON_DROPDOWN:
		case NWID_PUSHBUTTON_DROPDOWN:
			DrawButtonDropdown(r, this->colour, clicked, this->disp_flags.Test(NWidgetDisplayFlag::DropdownActive), GetStringForWidget(w, this), this->align);
			break;

		default:
			NOT_REACHED();
	}
	if (this->index >= 0) w->DrawWidget(r, this->index);

	if (this->IsDisabled() && this->type != WWT_BOOLBTN) {
		/* WWT_BOOLBTN is excluded as it draws its own disabled state. */
		GfxFillRect(r.Shrink(WidgetDimensions::scaled.bevel), GetColourGradient(this->colour, SHADE_DARKER), FILLRECT_CHECKER);
	}

	DrawOutline(w, this);
}

/* == The table of the widget classes in window files == */

template <class Base>
static NWidgetCustom<Base> *ToCustomWidget(OpenTTDNWidget *nwid)
{
	return static_cast<NWidgetCustom<Base> *>(nwid);
}

template <class Base>
static void AssignCustomSizePosition(OpenTTDNWidget *nwid, uint8_t sizing, int32_t x, int32_t y, uint32_t given_width, uint32_t given_height, uint8_t rtl) noexcept
{
	ToCustomWidget<Base>(nwid)->AssignSizePosition(static_cast<SizingType>(sizing), x, y, given_width, given_height, rtl != 0);
}

template <class Base>
static void DestroyCustomWidget(OpenTTDNWidget *nwid) noexcept
{
	delete ToCustomWidget<Base>(nwid);
}

template <class Base>
static void DrawCustomWidget(OpenTTDNWidget *nwid, const OpenTTDWindow *w) noexcept
{
	ToCustomWidget<Base>(nwid)->Draw(static_cast<const Window *>(w));
}

template <class Base>
static void FillCustomWidgetLookup(OpenTTDNWidget *nwid, WidgetLookup *widget_lookup) noexcept
{
	ToCustomWidget<Base>(nwid)->FillWidgetLookup(*widget_lookup);
}

template <class Base>
static OpenTTDNWidget *GetCustomWidgetFromPos(OpenTTDNWidget *nwid, int32_t x, int32_t y) noexcept
{
	return ToCustomWidget<Base>(nwid)->GetWidgetFromPos(x, y);
}

template <class Base>
static void SetupCustomSmallestSize(OpenTTDNWidget *nwid, OpenTTDWindow *w) noexcept
{
	ToCustomWidget<Base>(nwid)->SetupSmallestSize(static_cast<Window *>(w));
}

template <class Base>
const OpenTTDCustomWidget NWidgetCustom<Base>::table{
	.assign_size_position = AssignCustomSizePosition<Base>,
	.destroy = DestroyCustomWidget<Base>,
	.draw = DrawCustomWidget<Base>,
	.fill_widget_lookup = FillCustomWidgetLookup<Base>,
	.get_widget_from_pos = GetCustomWidgetFromPos<Base>,
	.setup_smallest_size = SetupCustomSmallestSize<Base>,
};

template <class Base>
void NWidgetCustom<Base>::SetupSmallestSize(Window *w)
{
	openttd_rust_nwidget_base_setup_smallest_size(this, w);
}

template <class Base>
void NWidgetCustom<Base>::AssignSizePosition(SizingType sizing, int x, int y, uint given_width, uint given_height, bool rtl)
{
	openttd_rust_nwidget_base_assign_size_position(this, sizing, x, y, given_width, given_height, rtl);
}

template <class Base>
void NWidgetCustom<Base>::FillWidgetLookup(WidgetLookup &widget_lookup)
{
	openttd_rust_nwidget_base_fill_widget_lookup(this, &widget_lookup);
}

template <class Base>
NWidgetCore *NWidgetCustom<Base>::GetWidgetFromPos(int x, int y)
{
	return static_cast<NWidgetCore *>(openttd_rust_nwidget_base_get_widget_from_pos(this, x, y));
}

template <class Base>
void NWidgetCustom<Base>::Draw(const Window *w)
{
	this->DrawClass(w);
}

template class NWidgetCustom<NWidgetBase>;
template class NWidgetCustom<NWidgetContainer>;
template class NWidgetCustom<NWidgetVertical>;
template class NWidgetCustom<NWidgetLeaf>;

static const OpenTTDWindowSystemServices _rust_window_system_services{
	.get_toolbar_maximal_image_size = [](Dimension *size) noexcept { *size = GetToolbarMaximalImageSize(); },
};
/* Bound before main, as the other tables are. */
[[maybe_unused]] static const bool _rust_window_system_bound = (openttd_rust_window_system_bind(&_rust_window_system_services), true);
#include "abi-visit-OpenTTDCustomWidget.hpp"
#include "abi-visit-OpenTTDWindowSystemServices.hpp"
bool CheckAbi_widget() { return AbiServicesComplete(_rust_window_system_services) && AbiServicesComplete(NWidgetCustom<NWidgetBase>::table); }

/* == Conversion code from NWidgetPart array to NWidgetBase* tree == */

/**
 * Test if (an NWidgetPart) WidgetType is an attribute widget part type.
 * @param tp WidgetType to test.
 * @return True iff WidgetType is an attribute widget.
 */
static bool IsAttributeWidgetPartType(WidgetType tp)
{
	return tp > WPT_ATTRIBUTE_BEGIN && tp < WPT_ATTRIBUTE_END;
}

/**
 * Apply an attribute NWidgetPart to an NWidget.
 * @param nwid Attribute NWidgetPart
 * @param dest NWidget to apply attribute to.
 * @pre NWidgetPart must be an attribute NWidgetPart.
 */
void ApplyNWidgetPartAttribute(const NWidgetPart &nwid, NWidgetBase *dest)
{
	switch (nwid.type) {
		case WPT_RESIZE: {
			NWidgetResizeBase *nwrb = NWidgetCast<NWidgetResizeBase>(dest);
			if (nwrb == nullptr) [[unlikely]] throw std::runtime_error("WPT_RESIZE requires NWidgetResizeBase");
			assert(nwid.u.xy.x >= 0 && nwid.u.xy.y >= 0);
			nwrb->SetResize(nwid.u.xy.x, nwid.u.xy.y);
			break;
		}

		case WPT_MINSIZE: {
			NWidgetResizeBase *nwrb = NWidgetCast<NWidgetResizeBase>(dest);
			if (nwrb == nullptr) [[unlikely]] throw std::runtime_error("WPT_MINSIZE requires NWidgetResizeBase");
			assert(nwid.u.xy.x >= 0 && nwid.u.xy.y >= 0);
			nwrb->SetMinimalSize(nwid.u.xy.x, nwid.u.xy.y);
			break;
		}

		case WPT_MINTEXTLINES: {
			NWidgetResizeBase *nwrb = NWidgetCast<NWidgetResizeBase>(dest);
			if (nwrb == nullptr) [[unlikely]] throw std::runtime_error("WPT_MINTEXTLINES requires NWidgetResizeBase");
			assert(nwid.u.text_lines.size >= FS_BEGIN && nwid.u.text_lines.size < FS_END);
			nwrb->SetMinimalTextLines(nwid.u.text_lines.lines, nwid.u.text_lines.spacing, nwid.u.text_lines.size);
			break;
		}

		case WPT_TOOLBARSIZE: {
			NWidgetResizeBase *nwrb = NWidgetCast<NWidgetResizeBase>(dest);
			if (nwrb == nullptr) [[unlikely]] throw std::runtime_error("WPT_TOOLBARSIZE requires NWidgetResizeBase");
			assert(nwid.u.xy.x >= 0);
			nwrb->SetToolbarMinimalSize(nwid.u.xy.x);
			break;
		}

		case WPT_TEXTSTYLE: {
			NWidgetCore *nwc = NWidgetCast<NWidgetCore>(dest);
			if (nwc == nullptr) [[unlikely]] throw std::runtime_error("WPT_TEXTSTYLE requires NWidgetCore");
			nwc->SetTextStyle(nwid.u.text_style.colour, nwid.u.text_style.size);
			break;
		}

		case WPT_ALIGNMENT: {
			NWidgetCore *nwc = NWidgetCast<NWidgetCore>(dest);
			if (nwc == nullptr) [[unlikely]] throw std::runtime_error("WPT_ALIGNMENT requires NWidgetCore");
			nwc->SetAlignment(nwid.u.align.align);
			break;
		}

		case WPT_FILL: {
			NWidgetResizeBase *nwrb = NWidgetCast<NWidgetResizeBase>(dest);
			if (nwrb == nullptr) [[unlikely]] throw std::runtime_error("WPT_FILL requires NWidgetResizeBase");
			nwrb->SetFill(nwid.u.xy.x, nwid.u.xy.y);
			break;
		}

		case WPT_DATATIP: {
			NWidgetCore *nwc = NWidgetCast<NWidgetCore>(dest);
			if (nwc == nullptr) [[unlikely]] throw std::runtime_error("WPT_DATATIP requires NWidgetCore");
			nwc->widget_data = nwid.u.data_tip.data;
			nwc->SetToolTip(nwid.u.data_tip.tooltip);
			break;
		}

		case WPT_PADDING:
			if (dest == nullptr) [[unlikely]] throw std::runtime_error("WPT_PADDING requires NWidgetBase");
			dest->SetPadding(nwid.u.padding);
			break;

		case WPT_PIPSPACE: {
			NWidgetPIPContainer *nwc = NWidgetCast<NWidgetPIPContainer>(dest);
			if (nwc != nullptr) nwc->SetPIP(nwid.u.pip.pre, nwid.u.pip.inter, nwid.u.pip.post);

			NWidgetBackground *nwb = NWidgetCast<NWidgetBackground>(dest);
			if (nwb != nullptr) nwb->SetPIP(nwid.u.pip.pre, nwid.u.pip.inter, nwid.u.pip.post);

			if (nwc == nullptr && nwb == nullptr) [[unlikely]] throw std::runtime_error("WPT_PIPSPACE requires NWidgetPIPContainer or NWidgetBackground");
			break;
		}

		case WPT_PIPRATIO: {
			NWidgetPIPContainer *nwc = NWidgetCast<NWidgetPIPContainer>(dest);
			if (nwc != nullptr) nwc->SetPIPRatio(nwid.u.pip.pre, nwid.u.pip.inter, nwid.u.pip.post);

			NWidgetBackground *nwb = NWidgetCast<NWidgetBackground>(dest);
			if (nwb != nullptr) nwb->SetPIPRatio(nwid.u.pip.pre, nwid.u.pip.inter, nwid.u.pip.post);

			if (nwc == nullptr && nwb == nullptr) [[unlikely]] throw std::runtime_error("WPT_PIPRATIO requires NWidgetPIPContainer or NWidgetBackground");
			break;
		}

		case WPT_SCROLLBAR: {
			NWidgetCore *nwc = NWidgetCast<NWidgetCore>(dest);
			if (nwc == nullptr) [[unlikely]] throw std::runtime_error("WPT_SCROLLBAR requires NWidgetCore");
			nwc->scrollbar_index = nwid.u.widget.index;
			break;
		}

		case WPT_ASPECT: {
			if (dest == nullptr) [[unlikely]] throw std::runtime_error("WPT_ASPECT requires NWidgetBase");
			dest->aspect_ratio = nwid.u.aspect.ratio;
			dest->aspect_flags = nwid.u.aspect.flags;
			break;
		}

		default:
			NOT_REACHED();
	}
}

/**
 * Make NWidget from an NWidgetPart.
 * @param nwid NWidgetPart.
 * @pre NWidgetPart must not be an attribute NWidgetPart nor WPT_ENDCONTAINER.
 * @return Pointer to created NWidget.
 */
static std::unique_ptr<NWidgetBase> MakeNWidget(const NWidgetPart &nwid)
{
	assert(!IsAttributeWidgetPartType(nwid.type));
	assert(nwid.type != WPT_ENDCONTAINER);

	switch (nwid.type) {
		case NWID_SPACER: return std::make_unique<NWidgetSpacer>(0, 0);

		case WWT_PANEL: [[fallthrough]];
		case WWT_INSET: [[fallthrough]];
		case WWT_FRAME: return std::make_unique<NWidgetBackground>(nwid.type, nwid.u.widget.colour, nwid.u.widget.index);

		case NWID_HORIZONTAL: return std::make_unique<NWidgetHorizontal>(nwid.u.container.flags, nwid.u.container.index);
		case NWID_HORIZONTAL_LTR: return std::make_unique<NWidgetHorizontalLTR>(nwid.u.container.flags, nwid.u.container.index);
		case NWID_VERTICAL: return std::make_unique<NWidgetVertical>(nwid.u.container.flags, nwid.u.container.index);
		case NWID_SELECTION: return std::make_unique<NWidgetStacked>(nwid.u.widget.index);
		case NWID_MATRIX: return std::make_unique<NWidgetMatrix>(nwid.u.widget.colour, nwid.u.widget.index);
		case NWID_VIEWPORT: return std::make_unique<NWidgetViewport>(nwid.u.widget.index);
		case NWID_LAYER: return std::make_unique<NWidgetLayer>(nwid.u.widget.index);

		case NWID_HSCROLLBAR: [[fallthrough]];
		case NWID_VSCROLLBAR: return std::make_unique<NWidgetScrollbar>(nwid.type, nwid.u.widget.colour, nwid.u.widget.index);

		case WPT_FUNCTION: return nwid.u.func_ptr();

		default:
			assert((nwid.type & WWT_MASK) < WWT_LAST || (nwid.type & WWT_MASK) == NWID_BUTTON_DROPDOWN);
			return std::make_unique<NWidgetLeaf>(nwid.type, nwid.u.widget.colour, nwid.u.widget.index, WidgetData{}, STR_NULL);
	}
}

/**
 * Construct a single nested widget in \a *dest from its parts.
 *
 * Construct a NWidgetBase object from a #NWidget function, and apply all
 * attributes that follow it, until encountering a #EndContainer, another
 * #NWidget, or the end of the parts array.
 *
 * @param nwid_begin Iterator to beginning of nested widget parts.
 * @param nwid_end Iterator to ending of nested widget parts.
 * @param[out] dest Address of pointer to use for returning the composed widget.
 * @param[out] fill_dest Fill the composed widget with child widgets.
 * @return Iterator to remaining nested widget parts.
 */
static std::span<const NWidgetPart>::iterator MakeNWidget(std::span<const NWidgetPart>::iterator nwid_begin, std::span<const NWidgetPart>::iterator nwid_end, std::unique_ptr<NWidgetBase> &dest, bool &fill_dest)
{
	dest = nullptr;

	if (IsAttributeWidgetPartType(nwid_begin->type)) [[unlikely]] throw std::runtime_error("Expected non-attribute NWidgetPart type");
	if (nwid_begin->type == WPT_ENDCONTAINER) return nwid_begin;

	fill_dest = IsContainerWidgetType(nwid_begin->type);
	dest = MakeNWidget(*nwid_begin);
	if (dest == nullptr) return nwid_begin;

	++nwid_begin;

	/* Once a widget is created, we're now looking for attributes. */
	while (nwid_begin != nwid_end && IsAttributeWidgetPartType(nwid_begin->type)) {
		ApplyNWidgetPartAttribute(*nwid_begin, dest.get());
		++nwid_begin;
	}

	return nwid_begin;
}

/**
 * Test if WidgetType is a container widget.
 * @param tp WidgetType to test.
 * @return True iff WidgetType is a container widget.
 */
bool IsContainerWidgetType(WidgetType tp)
{
	return tp == NWID_HORIZONTAL || tp == NWID_HORIZONTAL_LTR || tp == NWID_VERTICAL || tp == NWID_MATRIX
		|| tp == WWT_PANEL || tp == WWT_FRAME || tp == WWT_INSET || tp == NWID_SELECTION || tp == NWID_LAYER;
}

/**
 * Build a nested widget tree by recursively filling containers with nested widgets read from their parts.
 * @param nwid_begin Iterator to beginning of nested widget parts.
 * @param nwid_end Iterator to ending of nested widget parts.
 * @param parent Pointer or container to use for storing the child widgets (*parent == nullptr or *parent == container or background widget).
 * @return Iterator to remaining nested widget parts.
 */
static std::span<const NWidgetPart>::iterator MakeWidgetTree(std::span<const NWidgetPart>::iterator nwid_begin, std::span<const NWidgetPart>::iterator nwid_end, std::unique_ptr<NWidgetBase> &parent)
{
	/* If *parent == nullptr, only the first widget is read and returned. Otherwise, *parent must point to either
	 * a #NWidgetContainer or a #NWidgetBackground object, and parts are added as much as possible. */
	NWidgetContainer *nwid_cont = NWidgetCast<NWidgetContainer>(parent.get());
	NWidgetBackground *nwid_parent = NWidgetCast<NWidgetBackground>(parent.get());
	assert(parent == nullptr || (nwid_cont != nullptr && nwid_parent == nullptr) || (nwid_cont == nullptr && nwid_parent != nullptr));

	while (nwid_begin != nwid_end) {
		std::unique_ptr<NWidgetBase> sub_widget = nullptr;
		bool fill_sub = false;
		nwid_begin = MakeNWidget(nwid_begin, nwid_end, sub_widget, fill_sub);

		/* Break out of loop when end reached */
		if (sub_widget == nullptr) break;

		/* If sub-widget is a container, recursively fill that container. */
		if (fill_sub && IsContainerWidgetType(sub_widget->type)) {
			nwid_begin = MakeWidgetTree(nwid_begin, nwid_end, sub_widget);
		}

		/* Add sub_widget to parent container if available, otherwise return the widget to the caller. */
		if (nwid_cont != nullptr) nwid_cont->Add(std::move(sub_widget));
		if (nwid_parent != nullptr) nwid_parent->Add(std::move(sub_widget));
		if (nwid_cont == nullptr && nwid_parent == nullptr) {
			parent = std::move(sub_widget);
			return nwid_begin;
		}
	}

	if (nwid_begin == nwid_end) return nwid_begin; // Reached the end of the array of parts?

	assert(nwid_begin < nwid_end);
	assert(nwid_begin->type == WPT_ENDCONTAINER);
	return std::next(nwid_begin); // *nwid_begin is also 'used'
}

/**
 * Construct a nested widget tree from an array of parts.
 * @param nwid_parts Span of nested widget parts.
 * @param container Container to add the nested widgets to. In case it is nullptr a vertical container is used.
 * @return Root of the nested widget tree, a vertical container containing the entire GUI.
 * @ingroup NestedWidgetParts
 */
std::unique_ptr<NWidgetBase> MakeNWidgets(std::span<const NWidgetPart> nwid_parts, std::unique_ptr<NWidgetBase> &&container)
{
	if (container == nullptr) container = std::make_unique<NWidgetVertical>();
	[[maybe_unused]] auto nwid_part = MakeWidgetTree(std::begin(nwid_parts), std::end(nwid_parts), container);
#ifdef WITH_ASSERT
	if (nwid_part != std::end(nwid_parts)) [[unlikely]] throw std::runtime_error("Did not consume all NWidgetParts");
#endif
	return std::move(container);
}

/**
 * Make a nested widget tree for a window from a parts array. Besides loading, it inserts a shading selection widget
 * between the title bar and the window body if the first widget in the parts array looks like a title bar (it is a horizontal
 * container with a caption widget) and has a shade box widget.
 * @param nwid_parts Span of nested widget parts.
 * @param[out] shade_select Pointer to the inserted shade selection widget (\c nullptr if not inserted).
 * @return Root of the nested widget tree, a vertical container containing the entire GUI.
 * @ingroup NestedWidgetParts
 */
std::unique_ptr<NWidgetBase> MakeWindowNWidgetTree(std::span<const NWidgetPart> nwid_parts, NWidgetStacked **shade_select)
{
	auto nwid_begin = std::begin(nwid_parts);
	auto nwid_end = std::end(nwid_parts);

	*shade_select = nullptr;

	/* Read the first widget recursively from the array. */
	std::unique_ptr<NWidgetBase> nwid = nullptr;
	nwid_begin = MakeWidgetTree(nwid_begin, nwid_end, nwid);
	assert(nwid != nullptr);

	NWidgetHorizontal *hor_cont = NWidgetCast<NWidgetHorizontal>(nwid.get());

	auto root = std::make_unique<NWidgetVertical>();
	root->Add(std::move(nwid));
	if (nwid_begin == nwid_end) return root; // There is no body at all.

	if (hor_cont != nullptr && hor_cont->GetWidgetOfType(WWT_CAPTION) != nullptr && hor_cont->GetWidgetOfType(WWT_SHADEBOX) != nullptr) {
		/* If the first widget has a title bar and a shade box, silently add a shade selection widget in the tree. */
		auto shade_stack = std::make_unique<NWidgetStacked>(INVALID_WIDGET);
		*shade_select = shade_stack.get();
		/* Load the remaining parts into the shade stack. */
		shade_stack->Add(MakeNWidgets({nwid_begin, nwid_end}, std::make_unique<NWidgetVertical>()));
		root->Add(std::move(shade_stack));
		return root;
	}

	/* Load the remaining parts into 'root'. */
	return MakeNWidgets({nwid_begin, nwid_end}, std::move(root));
}

/**
 * Make a number of rows with button-like graphics, for enabling/disabling each company.
 * @param widget_first The first widget index to use.
 * @param widget_last The last widget index to use.
 * @param colour The colour in which to draw the button.
 * @param max_length Maximal number of company buttons in one row.
 * @param button_tooltip The tooltip-string of every button.
 * @param resizable Whether the rows are resizable.
 * @return Panel with rows of company buttons.
 */
std::unique_ptr<NWidgetBase> MakeCompanyButtonRows(WidgetID widget_first, WidgetID widget_last, Colours button_colour, int max_length, StringID button_tooltip, bool resizable)
{
	assert(max_length >= 1);
	std::unique_ptr<NWidgetVertical> vert = nullptr; // Storage for all rows.
	std::unique_ptr<NWidgetHorizontal> hor = nullptr; // Storage for buttons in one row.
	int hor_length = 0;

	Dimension sprite_size = GetSpriteSize(SPR_COMPANY_ICON, nullptr, ZoomLevel::Normal);
	sprite_size.width  += WidgetDimensions::unscaled.matrix.Horizontal();
	sprite_size.height += WidgetDimensions::unscaled.matrix.Vertical();

	for (WidgetID widnum = widget_first; widnum <= widget_last; widnum++) {
		/* Ensure there is room in 'hor' for another button. */
		if (hor_length == max_length) {
			if (vert == nullptr) vert = std::make_unique<NWidgetVertical>();
			vert->Add(std::move(hor));
			hor = nullptr;
			hor_length = 0;
		}
		if (hor == nullptr) {
			hor = std::make_unique<NWidgetHorizontal>();
			hor_length = 0;
		}

		auto panel = std::make_unique<NWidgetBackground>(WWT_PANEL, button_colour, widnum);
		panel->SetMinimalSize(sprite_size.width, sprite_size.height);
		panel->SetFill(1, 1);
		if (resizable) panel->SetResize(1, 0);
		panel->SetToolTip(button_tooltip);
		hor->Add(std::move(panel));
		hor_length++;
	}
	if (vert == nullptr) return hor; // All buttons fit in a single row.

	if (hor_length > 0 && hor_length < max_length) {
		/* Last row is partial, add a spacer at the end to force all buttons to the left. */
		auto spc = std::make_unique<NWidgetSpacer>(sprite_size.width, sprite_size.height);
		spc->SetFill(1, 1);
		if (resizable) spc->SetResize(1, 0);
		hor->Add(std::move(spc));
	}
	if (hor != nullptr) vert->Add(std::move(hor));
	return vert;
}

/**
 * Unfocuses the focused widget of the window,
 * if the focused widget is contained inside the container.
 * @param parent_window Window which contains this container.
 */
void NWidgetContainer::UnfocusWidgets(Window *parent_window)
{
	assert(parent_window != nullptr);
	if (parent_window->nested_focus != nullptr) {
		for (auto &widget : this->children) {
			if (parent_window->nested_focus == widget) {
				parent_window->UnfocusFocusedWidget();
			}
		}
	}
}
