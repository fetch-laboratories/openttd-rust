/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file window.cpp Windowing system, widgets and events */

#include "stdafx.h"
#include "company_func.h"
#include "gfx_func.h"
#include "viewport_func.h"
#include "progress.h"
#include "blitter/factory.hpp"
#include "zoom_func.h"
#include "vehicle_base.h"
#include "window_func.h"
#include "tilehighlight_func.h"
#include "network/network.h"
#include "querystring_gui.h"
#include "strings_func.h"
#include "settings_type.h"
#include "newgrf_debug.h"
#include "hotkeys.h"
#include "game/game.hpp"
#include "video/video_driver.hpp"
#include "framerate_type.h"
#include "network/network_func.h"
#include "sound_func.h"
#include "timer/timer.h"
#include "timer/timer_window.h"

#include "table/strings.h"

#include "rust/service_table_check.hpp"
#include "rust/string_sink_ffi.h"
#include "rust/widget_table.h"

#include "safeguards.h"

/** Values for _settings_client.gui.auto_scrolling */
enum ViewportAutoscrolling : uint8_t {
	VA_DISABLED,                  //!< Do not autoscroll when mouse is at edge of viewport.
	VA_MAIN_VIEWPORT_FULLSCREEN,  //!< Scroll main viewport at edge when using fullscreen.
	VA_MAIN_VIEWPORT,             //!< Scroll main viewport at edge.
	VA_EVERY_VIEWPORT,            //!< Scroll all viewports at their edges.
};

static Point _drag_delta; ///< delta between mouse cursor and upper left corner of dragged window


/** Window description constructor. */
WindowDesc::WindowDesc(WindowPosition def_pos, std::string_view ini_key, int16_t def_width_trad, int16_t def_height_trad,
			WindowClass window_class, WindowClass parent_class, WindowDefaultFlags flags,
			const std::span<const NWidgetPart> nwid_parts, HotkeyList *hotkeys,
			const std::source_location location) :
	OpenTTDWindowDesc{{}, def_pos, flags, window_class, parent_class, def_width_trad, def_height_trad, RustByteSpan(ini_key), nwid_parts.data(), nwid_parts.size(), hotkeys},
	source_location(location)
{
	openttd_rust_window_desc_register(this);
}

/**
 * Get the current input text buffer.
 * @return The currently focused input text buffer or nullptr if no input focused.
 */
/* virtual */ const Textbuf *Window::GetFocusedTextbuf() const
{
	if (this->nested_focus != nullptr && this->nested_focus->type == WWT_EDITBOX) {
		return &this->GetQueryString(this->nested_focus->GetIndex())->text;
	}

	return nullptr;
}

/**
 * Get the current caret position if an edit box has the focus.
 * @return Top-left location of the caret, relative to the window.
 */
/* virtual */ Point Window::GetCaretPosition() const
{
	if (this->nested_focus != nullptr && this->nested_focus->type == WWT_EDITBOX && !this->querystrings.empty()) {
		return this->GetQueryString(this->nested_focus->GetIndex())->GetCaretPosition(this, this->nested_focus->GetIndex());
	}

	Point pt = {0, 0};
	return pt;
}

/**
 * Get the bounding rectangle for a text range if an edit box has the focus.
 * @param from Start of the string range.
 * @param to End of the string range.
 * @return Rectangle encompassing the string range, relative to the window.
 */
/* virtual */ Rect Window::GetTextBoundingRect(size_t from, size_t to) const
{
	if (this->nested_focus != nullptr && this->nested_focus->type == WWT_EDITBOX) {
		return this->GetQueryString(this->nested_focus->GetIndex())->GetBoundingRect(this, this->nested_focus->GetIndex(), from, to);
	}

	Rect r = {0, 0, 0, 0};
	return r;
}

/**
 * Get the character that is rendered at a position by the focused edit box.
 * @param pt The position to test.
 * @return Index of the character position or -1 if no character is at the position.
 */
/* virtual */ ptrdiff_t Window::GetTextCharacterAtPosition(const Point &pt) const
{
	if (this->nested_focus != nullptr && this->nested_focus->type == WWT_EDITBOX) {
		return this->GetQueryString(this->nested_focus->GetIndex())->GetCharAtPosition(this, this->nested_focus->GetIndex(), pt);
	}

	return -1;
}

/**
 * Check if a console is focused.
 * @return returns true if the focused window is a console, else false
 */
bool FocusedWindowIsConsole()
{
	return _focused_window && _focused_window->window_class == WC_CONSOLE;
}

std::string Window::GetWidgetString([[maybe_unused]] WidgetID widget, StringID stringid) const
{
	if (stringid == STR_NULL) return {};
	return GetString(stringid);
}

/**
 * Do all things to make a button look clicked and mark it to be
 * unclicked in a few ticks.
 * @param widget the widget to "click"
 */
void Window::HandleButtonClick(WidgetID widget)
{
	/* Button click for this widget may already have been handled. */
	if (this->IsWidgetLowered(widget) && this->timeout_timer == TIMEOUT_DURATION) return;

	this->LowerWidget(widget);
	this->SetTimeout();
	this->SetWidgetDirty(widget);
	SndClickBeep();
}

static void StartWindowDrag(Window *w);
static void StartWindowSizing(Window *w, bool to_left);

/**
 * Dispatch left mouse-button (possibly double) click in window.
 * @param w Window to dispatch event in
 * @param x X coordinate of the click
 * @param y Y coordinate of the click
 * @param click_count Number of fast consecutive clicks at same position
 */
static void DispatchLeftClickEvent(Window *w, int x, int y, int click_count)
{
	NWidgetCore *nw = w->nested_root->GetWidgetFromPos(x, y);
	WidgetType widget_type = (nw != nullptr) ? nw->type : WWT_EMPTY;

	/* Allow dropdown close flag detection to work. */
	if (nw != nullptr) nw->disp_flags.Reset(NWidgetDisplayFlag::DropdownClosed);

	bool focused_widget_changed = false;

	/* If clicked on a window that previously did not have focus */
	if (_focused_window != w) {
		/* Don't switch focus to an unfocusable window, or if the 'X' (close button) was clicked. */
		if (!w->window_desc->flags.Test(WindowDefaultFlag::NoFocus) && widget_type != WWT_CLOSEBOX) {
			focused_widget_changed = true;
			SetFocusedWindow(w);
		} else if (_focused_window != nullptr && _focused_window->window_class == WC_DROPDOWN_MENU) {
			/* The previously focused window was a dropdown menu, but the user clicked on another window that
			 * isn't focusable. Close the dropdown menu anyway. */
			SetFocusedWindow(nullptr);
		}
	}

	if (nw == nullptr) return; // exit if clicked outside of widgets

	/* don't allow any interaction if the button has been disabled */
	if (nw->IsDisabled()) return;

	WidgetID widget_index = nw->GetIndex(); ///< Index of the widget

	/* Clicked on a widget that is not disabled.
	 * So unless the clicked widget is the caption bar, change focus to this widget.
	 * Exception: In the OSK we always want the editbox to stay focused. */
	if (widget_index >= 0 && widget_type != WWT_CAPTION && w->window_class != WC_OSK) {
		/* focused_widget_changed is 'now' only true if the window this widget
		 * is in gained focus. In that case it must remain true, also if the
		 * local widget focus did not change. As such it's the logical-or of
		 * both changed states.
		 *
		 * If this is not preserved, then the OSK window would be opened when
		 * a user has the edit box focused and then click on another window and
		 * then back again on the edit box (to type some text).
		 */
		focused_widget_changed |= w->SetFocusedWidget(widget_index);
	}

	/* Dropdown window of this widget was closed so don't process click this time. */
	if (nw->disp_flags.Test(NWidgetDisplayFlag::DropdownClosed)) return;

	if ((widget_type & ~WWB_PUSHBUTTON) < WWT_LAST && (widget_type & WWB_PUSHBUTTON)) w->HandleButtonClick(widget_index);

	Point pt = { x, y };

	switch (widget_type) {
		case NWID_VSCROLLBAR:
		case NWID_HSCROLLBAR:
			ScrollbarClickHandler(w, nw, x, y);
			break;

		case WWT_EDITBOX: {
			QueryString *query = w->GetQueryString(widget_index);
			if (query != nullptr) query->ClickEditBox(w, pt, widget_index, click_count, focused_widget_changed);
			break;
		}

		case WWT_CLOSEBOX: // 'X'
			w->Close();
			return;

		case WWT_CAPTION: // 'Title bar'
			StartWindowDrag(w);
			return;

		case WWT_RESIZEBOX:
			/* When the resize widget is on the left size of the window
			 * we assume that that button is used to resize to the left. */
			StartWindowSizing(w, nw->pos_x < (w->width / 2));
			nw->SetDirty(w);
			return;

		case WWT_DEFSIZEBOX: {
			if (_ctrl_pressed) {
				if (click_count > 1) {
					w->window_desc->preferences.pref_width = 0;
					w->window_desc->preferences.pref_height = 0;
				} else {
					w->window_desc->preferences.pref_width = w->width;
					w->window_desc->preferences.pref_height = w->height;
				}
			} else {
				int16_t def_width = std::max<int16_t>(std::min<int16_t>(openttd_rust_window_desc_get_default_width(w->window_desc), _screen.width), w->nested_root->smallest_x);
				int16_t def_height = std::max<int16_t>(std::min<int16_t>(openttd_rust_window_desc_get_default_height(w->window_desc), _screen.height - 50), w->nested_root->smallest_y);

				int dx = (w->resize.step_width  == 0) ? 0 : def_width  - w->width;
				int dy = (w->resize.step_height == 0) ? 0 : def_height - w->height;
				/* dx and dy has to go by step.. calculate it.
				 * The cast to int is necessary else dx/dy are implicitly cast to unsigned int, which won't work. */
				if (w->resize.step_width  > 1) dx -= dx % (int)w->resize.step_width;
				if (w->resize.step_height > 1) dy -= dy % (int)w->resize.step_height;
				ResizeWindow(w, dx, dy, false);
			}

			nw->SetLowered(true);
			nw->SetDirty(w);
			w->SetTimeout();
			break;
		}

		case WWT_DEBUGBOX:
			w->ShowNewGRFInspectWindow();
			break;

		case WWT_SHADEBOX:
			nw->SetDirty(w);
			w->SetShaded(!w->IsShaded());
			return;

		case WWT_STICKYBOX:
			w->flags.Flip(WindowFlag::Sticky);
			nw->SetDirty(w);
			if (_ctrl_pressed) w->window_desc->preferences.pref_sticky = w->flags.Test(WindowFlag::Sticky);
			return;

		default:
			break;
	}

	/* Widget has no index, so the window is not interested in it. */
	if (widget_index < 0) return;

	/* Check if the widget is highlighted; if so, disable highlight and dispatch an event to the GameScript */
	if (w->IsWidgetHighlighted(widget_index)) {
		w->SetWidgetHighlight(widget_index, TC_INVALID);
		Game::NewEvent(new ScriptEventWindowWidgetClick((ScriptWindow::WindowClass)w->window_class, w->window_number, widget_index));
	}

	w->OnClick(pt, widget_index, click_count);
}

/**
 * Dispatch right mouse-button click in window.
 * @param w Window to dispatch event in
 * @param x X coordinate of the click
 * @param y Y coordinate of the click
 */
static void DispatchRightClickEvent(Window *w, int x, int y)
{
	NWidgetCore *wid = w->nested_root->GetWidgetFromPos(x, y);
	if (wid == nullptr) return;

	Point pt = { x, y };

	/* No widget to handle, or the window is not interested in it. */
	if (wid->GetIndex() >= 0) {
		if (w->OnRightClick(pt, wid->GetIndex())) return;
	}

	/* Right-click close is enabled and there is a closebox. */
	if (_settings_client.gui.right_click_wnd_close == RCC_YES && !w->window_desc->flags.Test(WindowDefaultFlag::NoClose)) {
		w->Close();
	} else if (_settings_client.gui.right_click_wnd_close == RCC_YES_EXCEPT_STICKY && !w->flags.Test(WindowFlag::Sticky) && !w->window_desc->flags.Test(WindowDefaultFlag::NoClose)) {
		/* Right-click close is enabled, but excluding sticky windows. */
		w->Close();
	} else if (_settings_client.gui.hover_delay_ms == 0 && !w->OnTooltip(pt, wid->GetIndex(), TCC_RIGHT_CLICK) && wid->GetToolTip() != STR_NULL) {
		GuiShowTooltips(w, GetEncodedString(wid->GetToolTip()), TCC_RIGHT_CLICK);
	}
}

/**
 * Dispatch hover of the mouse over a window.
 * @param w Window to dispatch event in.
 * @param x X coordinate of the click.
 * @param y Y coordinate of the click.
 */
static void DispatchHoverEvent(Window *w, int x, int y)
{
	NWidgetCore *wid = w->nested_root->GetWidgetFromPos(x, y);

	/* No widget to handle */
	if (wid == nullptr) return;

	Point pt = { x, y };

	/* Show the tooltip if there is any */
	if (!w->OnTooltip(pt, wid->GetIndex(), TCC_HOVER) && wid->GetToolTip() != STR_NULL) {
		GuiShowTooltips(w, GetEncodedString(wid->GetToolTip()), TCC_HOVER);
		return;
	}

	/* Widget has no index, so the window is not interested in it. */
	if (wid->GetIndex() < 0) return;

	w->OnHover(pt, wid->GetIndex());
}

/**
 * Dispatch the mousewheel-action to the window.
 * The window will scroll any compatible scrollbars if the mouse is pointed over the bar or its contents
 * @param w Window
 * @param nwid the widget where the scrollwheel was used
 * @param wheel scroll up or down
 */
static void DispatchMouseWheelEvent(Window *w, NWidgetCore *nwid, int wheel)
{
	if (nwid == nullptr) return;

	/* Using wheel on caption/shade-box shades or unshades the window. */
	if (nwid->type == WWT_CAPTION || nwid->type == WWT_SHADEBOX) {
		w->SetShaded(wheel < 0);
		return;
	}

	/* Wheeling a vertical scrollbar. */
	if (nwid->type == NWID_VSCROLLBAR) {
		NWidgetScrollbar *sb = static_cast<NWidgetScrollbar *>(nwid);
		if (sb->GetCount() > sb->GetCapacity()) {
			if (sb->UpdatePosition(wheel)) {
				w->OnScrollbarScroll(nwid->GetIndex());
				w->SetDirty();
			}
		}
		return;
	}

	/* Scroll the widget attached to the scrollbar. */
	Scrollbar *sb = (nwid->GetScrollbarIndex() >= 0 ? w->GetScrollbar(nwid->GetScrollbarIndex()) : nullptr);
	if (sb != nullptr && sb->GetCount() > sb->GetCapacity()) {
		if (sb->UpdatePosition(wheel)) {
			w->OnScrollbarScroll(nwid->GetScrollbarIndex());
			w->SetDirty();
		}
	}
}

/**
 * Remove window and all its child windows from the window stack.
 */
Window::~Window()
{
	/* Deletion is allowed only in Window::DeleteClosedWindows(). */
	openttd_rust_window_destroy(this);
	delete this->viewport;
}

/**
 * On clicking on a window, make it the frontmost window of all windows with an equal
 * or lower z-priority. The window is marked dirty for a repaint
 * @param w window that is put into the relative foreground
 * @param dirty whether to mark the window dirty
 */
static inline void BringWindowToFront(Window *w, bool dirty = true) { openttd_rust_bring_window_to_front(w, dirty); }

/* The entries of the handler table of every C++ window: each makes one virtual call. */

static void CloseWindow(OpenTTDWindow *w, int32_t data) noexcept
{
	static_cast<Window *>(w)->Close(data);
}

static void DrawWindowWidget(const OpenTTDWindow *w, const Rect *r, int32_t widget) noexcept
{
	static_cast<const Window *>(w)->DrawWidget(*r, widget);
}

static void GetWindowWidgetString(const OpenTTDWindow *w, int32_t widget, uint32_t stringid, OpenTTDRustStringSink sink, void *target) noexcept
{
	const std::string text = static_cast<const Window *>(w)->GetWidgetString(widget, StringID{stringid});
	sink(target, reinterpret_cast<const uint8_t *>(text.data()), text.size());
}

static uint8_t IsWindowNewGRFInspectable(const OpenTTDWindow *w) noexcept
{
	return static_cast<const Window *>(w)->IsNewGRFInspectable();
}

static void ShowWindowNewGRFInspectWindow(const OpenTTDWindow *w) noexcept
{
	static_cast<const Window *>(w)->ShowNewGRFInspectWindow();
}

static void UpdateWindowWidgetSize(OpenTTDWindow *w, int32_t widget, OpenTTDWidgetSize *size) noexcept
{
	static_cast<Window *>(w)->UpdateWidgetSize(widget, size->size, size->padding, size->fill, size->resize);
}

static void WindowOnClick(OpenTTDWindow *w, Point pt, int32_t widget, int32_t click_count) noexcept
{
	static_cast<Window *>(w)->OnClick(pt, widget, click_count);
}

static uint8_t WindowOnCTRLStateChange(OpenTTDWindow *w) noexcept
{
	return static_cast<Window *>(w)->OnCTRLStateChange();
}

static void WindowOnDragDrop(OpenTTDWindow *w, Point pt, int32_t widget) noexcept
{
	static_cast<Window *>(w)->OnDragDrop(pt, widget);
}

static void WindowOnDropdownClose(OpenTTDWindow *w, Point pt, int32_t widget, int32_t index, int32_t click_result, uint8_t instant_close) noexcept
{
	static_cast<Window *>(w)->OnDropdownClose(pt, widget, index, click_result, instant_close != 0);
}

static void WindowOnDropdownSelect(OpenTTDWindow *w, int32_t widget, int32_t index, int32_t click_result) noexcept
{
	static_cast<Window *>(w)->OnDropdownSelect(widget, index, click_result);
}

static void WindowOnEditboxChanged(OpenTTDWindow *w, int32_t widget) noexcept
{
	static_cast<Window *>(w)->OnEditboxChanged(widget);
}

static void WindowOnFocus(OpenTTDWindow *w) noexcept
{
	static_cast<Window *>(w)->OnFocus();
}

static void WindowOnFocusLost(OpenTTDWindow *w, uint8_t closing) noexcept
{
	static_cast<Window *>(w)->OnFocusLost(closing != 0);
}

static void WindowOnGameTick(OpenTTDWindow *w) noexcept
{
	static_cast<Window *>(w)->OnGameTick();
}

static uint8_t WindowOnHotkey(OpenTTDWindow *w, int32_t hotkey) noexcept
{
	return static_cast<Window *>(w)->OnHotkey(hotkey);
}

static void WindowOnInit(OpenTTDWindow *w) noexcept
{
	static_cast<Window *>(w)->OnInit();
}

static void WindowOnInitialPosition(OpenTTDWindow *w, int16_t sm_width, int16_t sm_height, int32_t window_number, int32_t *x, int32_t *y) noexcept
{
	const Point pt = static_cast<Window *>(w)->OnInitialPosition(sm_width, sm_height, window_number);
	*x = pt.x;
	*y = pt.y;
}

static void WindowOnInvalidateData(OpenTTDWindow *w, int32_t data, uint8_t gui_scope) noexcept
{
	static_cast<Window *>(w)->OnInvalidateData(data, gui_scope != 0);
}

static uint8_t WindowOnKeyPress(OpenTTDWindow *w, uint32_t key, uint16_t keycode) noexcept
{
	return static_cast<Window *>(w)->OnKeyPress(static_cast<char32_t>(key), keycode);
}

static void WindowOnMouseDrag(OpenTTDWindow *w, Point pt, int32_t widget) noexcept
{
	static_cast<Window *>(w)->OnMouseDrag(pt, widget);
}

static void WindowOnMouseLoop(OpenTTDWindow *w) noexcept
{
	static_cast<Window *>(w)->OnMouseLoop();
}

static void WindowOnMouseOver(OpenTTDWindow *w, Point pt, int32_t widget) noexcept
{
	static_cast<Window *>(w)->OnMouseOver(pt, widget);
}

static void WindowOnMouseWheel(OpenTTDWindow *w, int32_t wheel, int32_t widget) noexcept
{
	static_cast<Window *>(w)->OnMouseWheel(wheel, widget);
}

static void WindowOnPaint(OpenTTDWindow *w) noexcept
{
	static_cast<Window *>(w)->OnPaint();
}

static void WindowOnPlaceDrag(OpenTTDWindow *w, uint8_t select_method, uint8_t select_proc, Point pt) noexcept
{
	static_cast<Window *>(w)->OnPlaceDrag(static_cast<ViewportPlaceMethod>(select_method), static_cast<ViewportDragDropSelectionProcess>(select_proc), pt);
}

static void WindowOnPlaceMouseUp(OpenTTDWindow *w, uint8_t select_method, uint8_t select_proc, Point pt, uint32_t start_tile, uint32_t end_tile) noexcept
{
	static_cast<Window *>(w)->OnPlaceMouseUp(static_cast<ViewportPlaceMethod>(select_method), static_cast<ViewportDragDropSelectionProcess>(select_proc), pt, TileIndex{start_tile}, TileIndex{end_tile});
}

static void WindowOnPlaceObject(OpenTTDWindow *w, Point pt, uint32_t tile) noexcept
{
	static_cast<Window *>(w)->OnPlaceObject(pt, TileIndex{tile});
}

static void WindowOnPlaceObjectAbort(OpenTTDWindow *w) noexcept
{
	static_cast<Window *>(w)->OnPlaceObjectAbort();
}

static void WindowOnPlacePresize(OpenTTDWindow *w, Point pt, uint32_t tile) noexcept
{
	static_cast<Window *>(w)->OnPlacePresize(pt, TileIndex{tile});
}

static void WindowOnQueryTextFinished(OpenTTDWindow *w, const OpenTTDByteSpan *str) noexcept
{
	std::optional<std::string> text;
	if (str != nullptr) text.emplace(reinterpret_cast<const char *>(str->data), str->size);
	static_cast<Window *>(w)->OnQueryTextFinished(std::move(text));
}

static void WindowOnRealtimeTick(OpenTTDWindow *w, uint32_t delta_ms) noexcept
{
	static_cast<Window *>(w)->OnRealtimeTick(delta_ms);
}

static void WindowOnResize(OpenTTDWindow *w) noexcept
{
	static_cast<Window *>(w)->OnResize();
}

static uint8_t WindowOnRightClick(OpenTTDWindow *w, Point pt, int32_t widget) noexcept
{
	return static_cast<Window *>(w)->OnRightClick(pt, widget) ? 1 : 0;
}

static void WindowOnScroll(OpenTTDWindow *w, Point delta) noexcept
{
	static_cast<Window *>(w)->OnScroll(delta);
}

static void WindowOnScrollbarScroll(OpenTTDWindow *w, int32_t widget) noexcept
{
	static_cast<Window *>(w)->OnScrollbarScroll(widget);
}

static void WindowOnTimeout(OpenTTDWindow *w) noexcept
{
	static_cast<Window *>(w)->OnTimeout();
}

static uint8_t WindowOnTooltip(OpenTTDWindow *w, Point pt, int32_t widget, uint8_t close_cond) noexcept
{
	return static_cast<Window *>(w)->OnTooltip(pt, widget, static_cast<TooltipCloseCondition>(close_cond)) ? 1 : 0;
}

static uint8_t WindowOnVehicleSelect(OpenTTDWindow *w, uint32_t vehicle) noexcept
{
	return static_cast<Window *>(w)->OnVehicleSelect(Vehicle::Get(VehicleID{vehicle})) ? 1 : 0;
}

static uint8_t WindowOnVehiclesSelect(OpenTTDWindow *w, const uint32_t *vehicles, size_t count) noexcept
{
	VehicleList list;
	for (size_t i = 0; i < count; i++) list.push_back(Vehicle::Get(VehicleID{vehicles[i]}));
	return static_cast<Window *>(w)->OnVehicleSelect(list.begin(), list.end()) ? 1 : 0;
}

/* static */ const OpenTTDWindowHandler Window::handler_table{
	.close = CloseWindow,
	.destroy = [](OpenTTDWindow *w) noexcept { delete static_cast<Window *>(w); },
	.draw_widget = DrawWindowWidget,
	.find_window_placement_and_resize = [](OpenTTDWindow *w, int32_t def_width, int32_t def_height, uint8_t allow_resize) noexcept { static_cast<Window *>(w)->FindWindowPlacementAndResize(def_width, def_height, allow_resize != 0); },
	.get_widget_string = GetWindowWidgetString,
	.is_newgrf_inspectable = IsWindowNewGRFInspectable,
	.on_click = WindowOnClick,
	.on_ctrl_state_change = WindowOnCTRLStateChange,
	.on_drag_drop = WindowOnDragDrop,
	.on_dropdown_close = WindowOnDropdownClose,
	.on_dropdown_select = WindowOnDropdownSelect,
	.on_editbox_changed = WindowOnEditboxChanged,
	.on_focus = WindowOnFocus,
	.on_focus_lost = WindowOnFocusLost,
	.on_game_tick = WindowOnGameTick,
	.on_hotkey = WindowOnHotkey,
	.on_init = WindowOnInit,
	.on_initial_position = WindowOnInitialPosition,
	.on_invalidate_data = WindowOnInvalidateData,
	.on_key_press = WindowOnKeyPress,
	.on_mouse_drag = WindowOnMouseDrag,
	.on_mouse_loop = WindowOnMouseLoop,
	.on_mouse_over = WindowOnMouseOver,
	.on_mouse_wheel = WindowOnMouseWheel,
	.on_paint = WindowOnPaint,
	.on_place_drag = WindowOnPlaceDrag,
	.on_place_mouse_up = WindowOnPlaceMouseUp,
	.on_place_object = WindowOnPlaceObject,
	.on_place_object_abort = WindowOnPlaceObjectAbort,
	.on_place_presize = WindowOnPlacePresize,
	.on_query_text_finished = WindowOnQueryTextFinished,
	.on_realtime_tick = WindowOnRealtimeTick,
	.on_resize = WindowOnResize,
	.on_right_click = WindowOnRightClick,
	.on_scroll = WindowOnScroll,
	.on_scrollbar_scroll = WindowOnScrollbarScroll,
	.on_timeout = WindowOnTimeout,
	.on_tooltip = WindowOnTooltip,
	.on_vehicle_select = WindowOnVehicleSelect,
	.on_vehicles_select = WindowOnVehiclesSelect,
	.show_newgrf_inspect_window = ShowWindowNewGRFInspectWindow,
	.update_widget_size = UpdateWindowWidgetSize,
};
#include "abi-visit-OpenTTDWindowHandler.hpp"

/** Check the handler table, and the addresses that Rust takes for others: that of the record in a window (NativeWindow in window_gui.rs) and that of the record in a viewport. */
bool CheckAbi_window()
{
	alignas(Window) static std::byte place[sizeof(Window)];
	const OpenTTDWindow *record = reinterpret_cast<const Window *>(place);
	const ViewportData viewport{};
	const ViewportRecord *viewport_record = &viewport;
	return AbiServicesComplete(Window::handler_table) &&
			reinterpret_cast<const std::byte *>(record) == place + sizeof(void *) &&
			static_cast<const void *>(viewport_record) == static_cast<const void *>(&viewport);
}

/**
 * Initialize viewport of the window for use.
 * @param w Window to use/display the viewport in
 * @param x Offset of left edge of viewport with respect to left edge window \a w
 * @param y Offset of top edge of viewport with respect to top edge window \a w
 * @param width Width of the viewport
 * @param height Height of the viewport
 * @param focus Either the tile index or vehicle ID to focus.
 * @param zoom Zoomlevel to display
 */
void InitializeWindowViewport(Window *w, int x, int y,
	int width, int height, std::variant<TileIndex, VehicleID> focus, ZoomLevel zoom)
{
	assert(w->viewport == nullptr);

	auto vp = std::make_unique<ViewportData>();

	vp->left = x + w->left;
	vp->top = y + w->top;
	vp->width = width;
	vp->height = height;

	const bool follows_vehicle = std::holds_alternative<VehicleID>(focus);
	const uint32_t target = follows_vehicle ? std::get<VehicleID>(focus).base() : std::get<TileIndex>(focus).base();
	openttd_rust_initialize_viewport(vp.get(), follows_vehicle, target, to_underlying(zoom));

	w->viewport = vp.release();
}

/**
 * Empty constructor, initialization has been moved to #InitNested() called from the constructor of the derived class.
 * @param desc The description of the window.
 */
Window::Window(OpenTTDWindowDesc &desc)
{
	openttd_rust_window_init(this, &Window::handler_table, &desc);
}

static void DecreaseWindowCounters()
{
	if (_scroller_click_timeout != 0) _scroller_click_timeout--;

	for (Window *w : Window::Iterate()) {
		if (_scroller_click_timeout == 0) {
			/* Unclick scrollbar buttons if they are pressed. */
			for (auto &pair : w->widget_lookup) {
				NWidgetBase *nwid = pair.second;
				if (nwid->type == NWID_HSCROLLBAR || nwid->type == NWID_VSCROLLBAR) {
					NWidgetScrollbar *sb = static_cast<NWidgetScrollbar*>(nwid);
					if (sb->disp_flags.Any({NWidgetDisplayFlag::ScrollbarUp, NWidgetDisplayFlag::ScrollbarDown})) {
						sb->disp_flags.Reset({NWidgetDisplayFlag::ScrollbarUp, NWidgetDisplayFlag::ScrollbarDown});
						w->mouse_capture_widget = INVALID_WIDGET;
						sb->SetDirty(w);
					}
				}
			}
		}

		/* Handle editboxes */
		for (auto &pair : w->querystrings) {
			pair.second->HandleEditBox(w, pair.first);
		}

		w->OnMouseLoop();
	}

	for (Window *w : Window::Iterate()) {
		if (w->flags.Test(WindowFlag::Timeout) && --w->timeout_timer == 0) {
			w->flags.Reset(WindowFlag::Timeout);

			w->OnTimeout();
			w->RaiseButtons(true);
		}
	}
}

static void HandlePlacePresize()
{
	if (_special_mouse_mode != WSM_PRESIZE) return;

	Window *w = _thd.GetCallbackWnd();
	if (w == nullptr) return;

	Point pt = GetTileBelowCursor();
	if (pt.x == -1) {
		_thd.selend.x = -1;
		return;
	}

	w->OnPlacePresize(pt, TileVirtXY(pt.x, pt.y));
}

/**
 * Handle dragging and dropping in mouse dragging mode (#WSM_DRAGDROP).
 * @return State of handling the event.
 */
static EventState HandleMouseDragDrop()
{
	if (_special_mouse_mode != WSM_DRAGDROP) return ES_NOT_HANDLED;

	if (_left_button_down && _cursor.delta.x == 0 && _cursor.delta.y == 0) return ES_HANDLED; // Dragging, but the mouse did not move.

	Window *w = _thd.GetCallbackWnd();
	if (w != nullptr) {
		/* Send an event in client coordinates. */
		Point pt;
		pt.x = _cursor.pos.x - w->left;
		pt.y = _cursor.pos.y - w->top;
		if (_left_button_down) {
			w->OnMouseDrag(pt, GetWidgetFromPos(w, pt.x, pt.y));
		} else {
			w->OnDragDrop(pt, GetWidgetFromPos(w, pt.x, pt.y));
		}
	}

	if (!_left_button_down) ResetObjectToPlace(); // Button released, finished dragging.
	return ES_HANDLED;
}

/** Report position of the mouse to the underlying window. */
static void HandleMouseOver()
{
	Window *w = FindWindowFromPt(_cursor.pos.x, _cursor.pos.y);

	/* We changed window, put an OnMouseOver event to the last window */
	if (_mouseover_last_w != nullptr && _mouseover_last_w != w) {
		/* Reset mouse-over coordinates of previous window */
		Point pt = { -1, -1 };
		_mouseover_last_w->OnMouseOver(pt, 0);
	}

	/* _mouseover_last_w will get reset when the window is deleted, see DeleteWindow() */
	_mouseover_last_w = w;

	if (w != nullptr) {
		/* send an event in client coordinates. */
		Point pt = { _cursor.pos.x - w->left, _cursor.pos.y - w->top };
		const NWidgetCore *widget = w->nested_root->GetWidgetFromPos(pt.x, pt.y);
		if (widget != nullptr) w->OnMouseOver(pt, widget->GetIndex());
	}
}

static bool _dragging_window; ///< A window is being dragged or resized.

/**
 * Handle dragging/resizing of a window.
 * @return State of handling the event.
 */
static EventState HandleWindowDragging()
{
	/* Get out immediately if no window is being dragged at all. */
	if (!_dragging_window) return ES_NOT_HANDLED;

	/* If button still down, but cursor hasn't moved, there is nothing to do. */
	if (_left_button_down && _cursor.delta.x == 0 && _cursor.delta.y == 0) return ES_HANDLED;

	/* Otherwise find the window... */
	for (Window *w : Window::Iterate()) {
		if (w->flags.Test(WindowFlag::Dragging)) {
			/* Stop the dragging if the left mouse button was released */
			if (!_left_button_down) {
				w->flags.Reset(WindowFlag::Dragging);
				break;
			}

			w->SetDirty();

			int x = _cursor.pos.x + _drag_delta.x;
			int y = _cursor.pos.y + _drag_delta.y;
			int nx = x;
			int ny = y;

			if (_settings_client.gui.window_snap_radius != 0) {
				int hsnap = ScaleGUITrad(_settings_client.gui.window_snap_radius);
				int vsnap = ScaleGUITrad(_settings_client.gui.window_snap_radius);
				int delta;

				for (const Window *v : Window::Iterate()) {
					if (v == w) continue; // Don't snap at yourself

					if (y + w->height > v->top && y < v->top + v->height) {
						/* Your left border <-> other right border */
						delta = abs(v->left + v->width - x);
						if (delta <= hsnap) {
							nx = v->left + v->width;
							hsnap = delta;
						}

						/* Your right border <-> other left border */
						delta = abs(v->left - x - w->width);
						if (delta <= hsnap) {
							nx = v->left - w->width;
							hsnap = delta;
						}
					}

					if (w->top + w->height >= v->top && w->top <= v->top + v->height) {
						/* Your left border <-> other left border */
						delta = abs(v->left - x);
						if (delta <= hsnap) {
							nx = v->left;
							hsnap = delta;
						}

						/* Your right border <-> other right border */
						delta = abs(v->left + v->width - x - w->width);
						if (delta <= hsnap) {
							nx = v->left + v->width - w->width;
							hsnap = delta;
						}
					}

					if (x + w->width > v->left && x < v->left + v->width) {
						/* Your top border <-> other bottom border */
						delta = abs(v->top + v->height - y);
						if (delta <= vsnap) {
							ny = v->top + v->height;
							vsnap = delta;
						}

						/* Your bottom border <-> other top border */
						delta = abs(v->top - y - w->height);
						if (delta <= vsnap) {
							ny = v->top - w->height;
							vsnap = delta;
						}
					}

					if (w->left + w->width >= v->left && w->left <= v->left + v->width) {
						/* Your top border <-> other top border */
						delta = abs(v->top - y);
						if (delta <= vsnap) {
							ny = v->top;
							vsnap = delta;
						}

						/* Your bottom border <-> other bottom border */
						delta = abs(v->top + v->height - y - w->height);
						if (delta <= vsnap) {
							ny = v->top + v->height - w->height;
							vsnap = delta;
						}
					}
				}
			}

			openttd_rust_ensure_visible_caption(w, nx, ny);

			w->SetDirty();
			return ES_HANDLED;
		} else if (w->flags.Test(WindowFlag::SizingLeft) || w->flags.Test(WindowFlag::SizingRight)) {
			/* Stop the sizing if the left mouse button was released */
			if (!_left_button_down) {
				w->flags.Reset(WindowFlag::SizingLeft);
				w->flags.Reset(WindowFlag::SizingRight);
				w->SetDirty();
				break;
			}

			/* Compute difference in pixels between cursor position and reference point in the window.
			 * If resizing the left edge of the window, moving to the left makes the window bigger not smaller.
			 */
			int x, y = _cursor.pos.y - _drag_delta.y;
			if (w->flags.Test(WindowFlag::SizingLeft)) {
				x = _drag_delta.x - _cursor.pos.x;
			} else {
				x = _cursor.pos.x - _drag_delta.x;
			}

			/* resize.step_width and/or resize.step_height may be 0, which means no resize is possible. */
			if (w->resize.step_width  == 0) x = 0;
			if (w->resize.step_height == 0) y = 0;

			/* Check the resize button won't go past the bottom of the screen */
			if (w->top + w->height + y > _screen.height) {
				y = _screen.height - w->height - w->top;
			}

			/* X and Y has to go by step.. calculate it.
			 * The cast to int is necessary else x/y are implicitly cast to
			 * unsigned int, which won't work. */
			if (w->resize.step_width  > 1) x -= x % (int)w->resize.step_width;
			if (w->resize.step_height > 1) y -= y % (int)w->resize.step_height;

			/* Check that we don't go below the minimum set size */
			if ((int)w->width + x < (int)w->nested_root->smallest_x) {
				x = w->nested_root->smallest_x - w->width;
			}
			if ((int)w->height + y < (int)w->nested_root->smallest_y) {
				y = w->nested_root->smallest_y - w->height;
			}

			/* Window already on size */
			if (x == 0 && y == 0) return ES_HANDLED;

			/* Now find the new cursor pos.. this is NOT _cursor, because we move in steps. */
			_drag_delta.y += y;
			if (w->flags.Test(WindowFlag::SizingLeft) && x != 0) {
				_drag_delta.x -= x; // x > 0 -> window gets longer -> left-edge moves to left -> subtract x to get new position.
				w->SetDirty();
				w->left -= x;  // If dragging left edge, move left window edge in opposite direction by the same amount.
				/* ResizeWindow() below ensures marking new position as dirty. */
			} else {
				_drag_delta.x += x;
			}

			/* ResizeWindow sets both pre- and after-size to dirty for redrawing */
			ResizeWindow(w, x, y);
			return ES_HANDLED;
		}
	}

	_dragging_window = false;
	return ES_HANDLED;
}

/**
 * Start window dragging
 * @param w Window to start dragging
 */
static void StartWindowDrag(Window *w)
{
	w->flags.Set(WindowFlag::Dragging);
	w->flags.Reset(WindowFlag::Centred);
	_dragging_window = true;

	_drag_delta.x = w->left - _cursor.pos.x;
	_drag_delta.y = w->top  - _cursor.pos.y;

	BringWindowToFront(w);
}

/**
 * Start resizing a window.
 * @param w       Window to start resizing.
 * @param to_left Whether to drag towards the left or not
 */
static void StartWindowSizing(Window *w, bool to_left)
{
	w->flags.Set(to_left ? WindowFlag::SizingLeft : WindowFlag::SizingRight);
	w->flags.Reset(WindowFlag::Centred);
	_dragging_window = true;

	_drag_delta.x = _cursor.pos.x;
	_drag_delta.y = _cursor.pos.y;

	BringWindowToFront(w);
}

/**
 * Handle scrollbar scrolling with the mouse.
 * @param w window with active scrollbar.
 */
static void HandleScrollbarScrolling(Window *w)
{
	int i;
	NWidgetScrollbar *sb = w->GetWidget<NWidgetScrollbar>(w->mouse_capture_widget);
	bool rtl = false;

	if (sb->type == NWID_HSCROLLBAR) {
		i = _cursor.pos.x - _cursorpos_drag_start.x;
		rtl = _current_text_dir == TD_RTL;
	} else {
		i = _cursor.pos.y - _cursorpos_drag_start.y;
	}

	if (sb->disp_flags.Any({NWidgetDisplayFlag::ScrollbarUp, NWidgetDisplayFlag::ScrollbarDown})) {
		if (_scroller_click_timeout == 1) {
			_scroller_click_timeout = 3;
			if (sb->UpdatePosition(rtl == sb->disp_flags.Test(NWidgetDisplayFlag::ScrollbarUp) ? 1 : -1)) {
				w->OnScrollbarScroll(w->mouse_capture_widget);
				w->SetDirty();
			}
		}
		return;
	}

	/* Find the item we want to move to. SetPosition will make sure it's inside bounds. */
	int range = sb->GetCount() - sb->GetCapacity();
	if (range <= 0) return;

	int pos = RoundDivSU((i + _scrollbar_start_pos) * range, std::max(1, _scrollbar_size));
	if (rtl) pos = range - pos;
	if (sb->SetPosition(pos)) {
		w->OnScrollbarScroll(w->mouse_capture_widget);
		w->SetDirty();
	}
}

/**
 * Handle active widget (mouse dragging on widget) with the mouse.
 * @return State of handling the event.
 */
static EventState HandleActiveWidget()
{
	for (Window *w : Window::Iterate()) {
		if (w->mouse_capture_widget >= 0) {
			/* Abort if no button is clicked any more. */
			if (!_left_button_down) {
				w->SetWidgetDirty(w->mouse_capture_widget);
				w->mouse_capture_widget = INVALID_WIDGET;
				return ES_HANDLED;
			}

			/* Handle scrollbar internally, or dispatch click event */
			WidgetType type = w->GetWidget<NWidgetBase>(w->mouse_capture_widget)->type;
			if (type == NWID_VSCROLLBAR || type == NWID_HSCROLLBAR) {
				HandleScrollbarScrolling(w);
			} else {
				/* If cursor hasn't moved, there is nothing to do. */
				if (_cursor.delta.x == 0 && _cursor.delta.y == 0) return ES_HANDLED;

				Point pt = { _cursor.pos.x - w->left, _cursor.pos.y - w->top };
				w->OnClick(pt, w->mouse_capture_widget, 0);
			}
			return ES_HANDLED;
		}
	}

	return ES_NOT_HANDLED;
}

/**
 * Handle viewport scrolling with the mouse.
 * @return State of handling the event.
 */
static EventState HandleViewportScroll()
{
	bool scrollwheel_scrolling = _settings_client.gui.scrollwheel_scrolling == SWS_SCROLL_MAP && _cursor.wheel_moved;

	if (!_scrolling_viewport) return ES_NOT_HANDLED;

	/* When we don't have a last scroll window we are starting to scroll.
	 * When the last scroll window and this are not the same we went
	 * outside of the window and should not left-mouse scroll anymore. */
	if (_last_scroll_window == nullptr) _last_scroll_window = FindWindowFromPt(_cursor.pos.x, _cursor.pos.y);

	if (_last_scroll_window == nullptr || !((_settings_client.gui.scroll_mode != VSM_MAP_LMB && _right_button_down) || scrollwheel_scrolling || (_settings_client.gui.scroll_mode == VSM_MAP_LMB && _left_button_down))) {
		_cursor.fix_at = false;
		_scrolling_viewport = false;
		_last_scroll_window = nullptr;
		return ES_NOT_HANDLED;
	}

	if (_last_scroll_window == GetMainWindow() && _last_scroll_window->viewport->follow_vehicle != VehicleID::Invalid()) {
		/* If the main window is following a vehicle, then first let go of it! */
		const Vehicle *veh = Vehicle::Get(_last_scroll_window->viewport->follow_vehicle);
		ScrollMainWindowTo(veh->Record().x_pos, veh->Record().y_pos, veh->Record().z_pos, true); // This also resets follow_vehicle
		return ES_NOT_HANDLED;
	}

	Point delta;
	if (scrollwheel_scrolling) {
		/* We are using scrollwheels for scrolling */
		/* Use the integer part for movement */
		delta.x = static_cast<int>(_cursor.h_wheel);
		delta.y = static_cast<int>(_cursor.v_wheel);
		/* Keep the fractional part so that subtle movement is accumulated */
		float temp;
		_cursor.v_wheel = std::modf(_cursor.v_wheel, &temp);
		_cursor.h_wheel = std::modf(_cursor.h_wheel, &temp);
	} else {
		if (_settings_client.gui.scroll_mode != VSM_VIEWPORT_RMB_FIXED) {
			delta.x = -_cursor.delta.x;
			delta.y = -_cursor.delta.y;
		} else {
			delta.x = _cursor.delta.x;
			delta.y = _cursor.delta.y;
		}
	}

	/* Create a scroll-event and send it to the window */
	if (delta.x != 0 || delta.y != 0) _last_scroll_window->OnScroll(delta);

	_cursor.delta.x = 0;
	_cursor.delta.y = 0;
	_cursor.wheel_moved = false;
	return ES_HANDLED;
}

static inline bool IsVitalWindow(const Window *w)
{
	switch (w->window_class) {
		case WC_MAIN_TOOLBAR:
		case WC_STATUS_BAR:
		case WC_NEWS_WINDOW:
		case WC_SEND_NETWORK_MSG:
			return true;

		default:
			return false;
	}
}

/**
 * Check if a window can be made relative top-most window, and if so do
 * it. If a window does not obscure any other windows, it will not
 * be brought to the foreground. Also if the only obscuring windows
 * are so-called system-windows, the window will not be moved.
 * The function will return false when a child window of this window is a
 * modal-popup; function returns a false and child window gets a white border
 * @param w Window to bring relatively on-top
 * @return false if the window has an active modal child, true otherwise
 */
static bool MaybeBringWindowToFront(Window *w)
{
	bool bring_to_front = false;

	if (w->window_class == WC_MAIN_WINDOW ||
			IsVitalWindow(w) ||
			w->window_class == WC_TOOLTIPS ||
			w->window_class == WC_DROPDOWN_MENU) {
		return true;
	}

	/* Use unshaded window size rather than current size for shaded windows. */
	int w_width  = w->width;
	int w_height = w->height;
	if (w->IsShaded()) {
		w_width  = w->unshaded_size.width;
		w_height = w->unshaded_size.height;
	}

	Window::IteratorToFront it(w);
	++it;
	for (; !it.IsEnd(); ++it) {
		Window *u = *it;
		/* A modal child will prevent the activation of the parent window */
		if (u->parent == w && u->window_desc->flags.Test(WindowDefaultFlag::Modal)) {
			u->SetWhiteBorder();
			u->SetDirty();
			return false;
		}

		if (u->window_class == WC_MAIN_WINDOW ||
				IsVitalWindow(u) ||
				u->window_class == WC_TOOLTIPS ||
				u->window_class == WC_DROPDOWN_MENU) {
			continue;
		}

		/* Window sizes don't interfere, leave z-order alone */
		if (w->left + w_width <= u->left ||
				u->left + u->width <= w->left ||
				w->top  + w_height <= u->top ||
				u->top + u->height <= w->top) {
			continue;
		}

		bring_to_front = true;
	}

	if (bring_to_front) BringWindowToFront(w);
	return true;
}

/**
 * Process keypress for editbox widget.
 * @param wid Editbox widget.
 * @param key     the Unicode value of the key.
 * @param keycode the untranslated key code including shift state.
 * @return #ES_HANDLED if the key press has been handled and no other
 *         window should receive the event.
 */
EventState Window::HandleEditBoxKey(WidgetID wid, char32_t key, uint16_t keycode)
{
	QueryString *query = this->GetQueryString(wid);
	if (query == nullptr) return ES_NOT_HANDLED;

	int action = QueryString::ACTION_NOTHING;

	switch (query->text.HandleKeyPress(key, keycode)) {
		case HKPR_EDITING:
			this->SetWidgetDirty(wid);
			this->OnEditboxChanged(wid);
			break;

		case HKPR_CURSOR:
			this->SetWidgetDirty(wid);
			/* For the OSK also invalidate the parent window */
			if (this->window_class == WC_OSK) this->InvalidateData();
			break;

		case HKPR_CONFIRM:
			if (this->window_class == WC_OSK) {
				this->OnClick(Point(), WID_OSK_OK, 1);
			} else if (query->ok_button >= 0) {
				this->OnClick(Point(), query->ok_button, 1);
			} else {
				action = query->ok_button;
			}
			break;

		case HKPR_CANCEL:
			if (this->window_class == WC_OSK) {
				this->OnClick(Point(), WID_OSK_CANCEL, 1);
			} else if (query->cancel_button >= 0) {
				this->OnClick(Point(), query->cancel_button, 1);
			} else {
				action = query->cancel_button;
			}
			break;

		case HKPR_NOT_HANDLED:
			return ES_NOT_HANDLED;

		default: break;
	}

	switch (action) {
		case QueryString::ACTION_DESELECT:
			this->UnfocusFocusedWidget();
			break;

		case QueryString::ACTION_CLEAR:
			if (query->text.GetText().empty()) {
				/* If already empty, unfocus instead */
				this->UnfocusFocusedWidget();
			} else {
				query->text.DeleteAll();
				this->SetWidgetDirty(wid);
				this->OnEditboxChanged(wid);
			}
			break;

		default:
			break;
	}

	return ES_HANDLED;
}

/**
 * Handle keyboard input.
 * @param keycode Virtual keycode of the key.
 * @param key Unicode character of the key.
 */
void HandleKeypress(uint keycode, char32_t key)
{
	/* World generation is multithreaded and messes with companies.
	 * But there is no company related window open anyway, so _current_company is not used. */
	assert(HasModalProgress() || IsLocalCompany());

	/*
	 * The Unicode standard defines an area called the private use area. Code points in this
	 * area are reserved for private use and thus not portable between systems. For instance,
	 * Apple defines code points for the arrow keys in this area, but these are only printable
	 * on a system running OS X. We don't want these keys to show up in text fields and such,
	 * and thus we have to clear the unicode character when we encounter such a key.
	 */
	if (key >= 0xE000 && key <= 0xF8FF) key = 0;

	/*
	 * If both key and keycode is zero, we don't bother to process the event.
	 */
	if (key == 0 && keycode == 0) return;

	/* Check if the focused window has a focused editbox */
	if (EditBoxInGlobalFocus()) {
		/* All input will in this case go to the focused editbox */
		if (_focused_window->window_class == WC_CONSOLE) {
			if (_focused_window->OnKeyPress(key, keycode) == ES_HANDLED) return;
		} else {
			if (_focused_window->HandleEditBoxKey(_focused_window->nested_focus->GetIndex(), key, keycode) == ES_HANDLED) return;
		}
	}

	/* Call the event, start with the uppermost window, but ignore the toolbar. */
	for (Window *w : Window::IterateFromFront()) {
		if (w->window_class == WC_MAIN_TOOLBAR) continue;
		if (w->window_desc->hotkeys != nullptr) {
			int hotkey = w->window_desc->hotkeys->CheckMatch(keycode);
			if (hotkey >= 0 && w->OnHotkey(hotkey) == ES_HANDLED) return;
		}
		if (w->OnKeyPress(key, keycode) == ES_HANDLED) return;
	}

	Window *w = FindWindowById(WC_MAIN_TOOLBAR, 0);
	/* When there is no toolbar w is null, check for that */
	if (w != nullptr) {
		if (w->window_desc->hotkeys != nullptr) {
			int hotkey = w->window_desc->hotkeys->CheckMatch(keycode);
			if (hotkey >= 0 && w->OnHotkey(hotkey) == ES_HANDLED) return;
		}
		if (w->OnKeyPress(key, keycode) == ES_HANDLED) return;
	}

	HandleGlobalHotkeys(key, keycode);
}

/**
 * State of CONTROL key has changed
 */
void HandleCtrlChanged()
{
	/* Call the event, start with the uppermost window. */
	for (Window *w : Window::IterateFromFront()) {
		if (w->OnCTRLStateChange() == ES_HANDLED) return;
	}
}

/**
 * Insert a text string at the cursor position into the edit box widget.
 * @param wid Edit box widget.
 * @param str Text string to insert.
 */
/* virtual */ void Window::InsertTextString(WidgetID wid, std::string_view str, bool marked, std::optional<size_t> caret, std::optional<size_t> insert_location, std::optional<size_t> replacement_end)
{
	QueryString *query = this->GetQueryString(wid);
	if (query == nullptr) return;

	if (query->text.InsertString(str, marked, caret, insert_location, replacement_end) || marked) {
		this->SetWidgetDirty(wid);
		this->OnEditboxChanged(wid);
	}
}

/**
 * Handle text input.
 * @param str Text string to input.
 * @param marked Is the input a marked composition string from an IME?
 * @param caret Move the caret to this point in the insertion string.
 */
void HandleTextInput(std::string_view str, bool marked, std::optional<size_t> caret, std::optional<size_t> insert_location, std::optional<size_t> replacement_end)
{
	if (!EditBoxInGlobalFocus()) return;

	_focused_window->InsertTextString(_focused_window->window_class == WC_CONSOLE ? 0 : _focused_window->nested_focus->GetIndex(), str, marked, caret, insert_location, replacement_end);
}

/**
 * If needed and switched on, perform auto scrolling (automatically
 * moving window contents when mouse is near edge of the window).
 */
static void HandleAutoscroll()
{
	if (_game_mode == GM_MENU || HasModalProgress()) return;
	if (_settings_client.gui.auto_scrolling == VA_DISABLED) return;
	if (_settings_client.gui.auto_scrolling == VA_MAIN_VIEWPORT_FULLSCREEN && !_fullscreen) return;

	int x = _cursor.pos.x;
	int y = _cursor.pos.y;
	Window *w = FindWindowFromPt(x, y);
	if (w == nullptr || w->flags.Test(WindowFlag::DisableVpScroll)) return;
	if (_settings_client.gui.auto_scrolling != VA_EVERY_VIEWPORT && w->window_class != WC_MAIN_WINDOW) return;

	Viewport *vp = IsPtInWindowViewport(w, x, y);
	if (vp == nullptr) return;

	x -= vp->left;
	y -= vp->top;

	/* here allows scrolling in both x and y axis */
	/* If we succeed at scrolling in any direction, stop following a vehicle. */
	static const int SCROLLSPEED = 3;
	if (x - 15 < 0) {
		w->viewport->CancelFollow(*w);
		w->viewport->dest_scrollpos_x += ScaleByZoom((x - 15) * SCROLLSPEED, vp->zoom);
	} else if (15 - (vp->width - x) > 0) {
		w->viewport->CancelFollow(*w);
		w->viewport->dest_scrollpos_x += ScaleByZoom((15 - (vp->width - x)) * SCROLLSPEED, vp->zoom);
	}
	if (y - 15 < 0) {
		w->viewport->CancelFollow(*w);
		w->viewport->dest_scrollpos_y += ScaleByZoom((y - 15) * SCROLLSPEED, vp->zoom);
	} else if (15 - (vp->height - y) > 0) {
		w->viewport->CancelFollow(*w);
		w->viewport->dest_scrollpos_y += ScaleByZoom((15 - (vp->height - y)) * SCROLLSPEED, vp->zoom);
	}
}

enum MouseClick : uint8_t {
	MC_NONE = 0,
	MC_LEFT,
	MC_RIGHT,
	MC_DOUBLE_LEFT,
	MC_HOVER,
};

static constexpr int MAX_OFFSET_DOUBLE_CLICK = 5; ///< How much the mouse is allowed to move to call it a double click
static constexpr int MAX_OFFSET_HOVER = 5; ///< Maximum mouse movement before stopping a hover event.

const std::chrono::milliseconds TIME_BETWEEN_DOUBLE_CLICK(500); ///< Time between 2 left clicks before it becoming a double click.

static void ScrollMainViewport(int x, int y)
{
	if (_game_mode != GM_MENU && _game_mode != GM_BOOTSTRAP) {
		Window *w = GetMainWindow();
		w->viewport->dest_scrollpos_x += ScaleByZoom(x, w->viewport->zoom);
		w->viewport->dest_scrollpos_y += ScaleByZoom(y, w->viewport->zoom);
	}
}

/**
 * Describes all the different arrow key combinations the game allows
 * when it is in scrolling mode.
 * The real arrow keys are bitwise numbered as
 * 1 = left
 * 2 = up
 * 4 = right
 * 8 = down
 */
static const int8_t scrollamt[16][2] = {
	{ 0,  0}, ///<  no key specified
	{-2,  0}, ///<  1 : left
	{ 0, -2}, ///<  2 : up
	{-2, -1}, ///<  3 : left  + up
	{ 2,  0}, ///<  4 : right
	{ 0,  0}, ///<  5 : left  + right = nothing
	{ 2, -1}, ///<  6 : right + up
	{ 0, -2}, ///<  7 : right + left  + up = up
	{ 0,  2}, ///<  8 : down
	{-2,  1}, ///<  9 : down  + left
	{ 0,  0}, ///< 10 : down  + up    = nothing
	{-2,  0}, ///< 11 : left  + up    +  down = left
	{ 2,  1}, ///< 12 : down  + right
	{ 0,  2}, ///< 13 : left  + right +  down = down
	{ 2,  0}, ///< 14 : right + up    +  down = right
	{ 0,  0}, ///< 15 : left  + up    +  right + down  = nothing
};

static void HandleKeyScrolling()
{
	/*
	 * Check that any of the dirkeys is pressed and that the focused window
	 * doesn't have an edit-box as focused widget.
	 */
	if (_dirkeys && !EditBoxInGlobalFocus()) {
		int factor = _shift_pressed ? 50 : 10;

		if (_game_mode != GM_MENU && _game_mode != GM_BOOTSTRAP) {
			/* Key scrolling stops following a vehicle. */
			Window *main_window = GetMainWindow();
			main_window->viewport->CancelFollow(*main_window);
		}

		ScrollMainViewport(scrollamt[_dirkeys][0] * factor, scrollamt[_dirkeys][1] * factor);
	}
}

static void MouseLoop(MouseClick click, int mousewheel)
{
	/* World generation is multithreaded and messes with companies.
	 * But there is no company related window open anyway, so _current_company is not used. */
	assert(HasModalProgress() || IsLocalCompany());

	HandlePlacePresize();
	UpdateTileSelection();

	if (openttd_rust_vp_handle_place_sizing_drag() != 0) return;
	if (HandleMouseDragDrop()      == ES_HANDLED) return;
	if (HandleWindowDragging()     == ES_HANDLED) return;
	if (HandleActiveWidget()       == ES_HANDLED) return;
	if (HandleViewportScroll()     == ES_HANDLED) return;

	HandleMouseOver();

	bool scrollwheel_scrolling = _settings_client.gui.scrollwheel_scrolling == SWS_SCROLL_MAP && _cursor.wheel_moved;
	if (click == MC_NONE && mousewheel == 0 && !scrollwheel_scrolling) return;

	int x = _cursor.pos.x;
	int y = _cursor.pos.y;
	Window *w = FindWindowFromPt(x, y);
	if (w == nullptr) return;

	if (click != MC_HOVER && !MaybeBringWindowToFront(w)) return;
	Viewport *vp = IsPtInWindowViewport(w, x, y);

	/* Don't allow any action in a viewport if either in menu or when having a modal progress window */
	if (vp != nullptr && (_game_mode == GM_MENU || HasModalProgress())) return;

	if (mousewheel != 0) {
		/* Send mousewheel event to window, unless we're scrolling a viewport or the map */
		if (!scrollwheel_scrolling || (vp == nullptr && w->window_class != WC_SMALLMAP)) {
			if (NWidgetCore *nwid = w->nested_root->GetWidgetFromPos(x - w->left, y - w->top); nwid != nullptr) {
				w->OnMouseWheel(mousewheel, nwid->GetIndex());
			}
		}

		/* Dispatch a MouseWheelEvent for widgets if it is not a viewport */
		if (vp == nullptr) DispatchMouseWheelEvent(w, w->nested_root->GetWidgetFromPos(x - w->left, y - w->top), mousewheel);
	}

	if (vp != nullptr) {
		if (scrollwheel_scrolling && !w->flags.Test(WindowFlag::DisableVpScroll)) {
			_scrolling_viewport = true;
			_cursor.fix_at = true;
			return;
		}

		switch (click) {
			case MC_DOUBLE_LEFT:
			case MC_LEFT:
				if (HandleViewportClicked(*vp, x, y)) return;
				if (!w->flags.Test(WindowFlag::DisableVpScroll) &&
						_settings_client.gui.scroll_mode == VSM_MAP_LMB) {
					_scrolling_viewport = true;
					_cursor.fix_at = false;
					return;
				}
				break;

			case MC_RIGHT:
				if (!w->flags.Test(WindowFlag::DisableVpScroll) &&
						_settings_client.gui.scroll_mode != VSM_MAP_LMB) {
					_scrolling_viewport = true;
					_cursor.fix_at = (_settings_client.gui.scroll_mode == VSM_VIEWPORT_RMB_FIXED ||
							_settings_client.gui.scroll_mode == VSM_MAP_RMB_FIXED);
					DispatchRightClickEvent(w, x - w->left, y - w->top);
					return;
				}
				break;

			default:
				break;
		}
	}

	switch (click) {
		case MC_LEFT:
		case MC_DOUBLE_LEFT:
			DispatchLeftClickEvent(w, x - w->left, y - w->top, click == MC_DOUBLE_LEFT ? 2 : 1);
			return;

		default:
			if (!scrollwheel_scrolling || w == nullptr || w->window_class != WC_SMALLMAP) break;
			/* We try to use the scrollwheel to scroll since we didn't touch any of the buttons.
			 * Simulate a right button click so we can get started. */
			[[fallthrough]];

		case MC_RIGHT:
			DispatchRightClickEvent(w, x - w->left, y - w->top);
			return;

		case MC_HOVER:
			DispatchHoverEvent(w, x - w->left, y - w->top);
			break;
	}

	/* We're not doing anything with 2D scrolling, so reset the value.  */
	_cursor.h_wheel = 0.0f;
	_cursor.v_wheel = 0.0f;
	_cursor.wheel_moved = false;
}

/**
 * Handle a mouse event from the video driver
 */
void HandleMouseEvents()
{
	/* World generation is multithreaded and messes with companies.
	 * But there is no company related window open anyway, so _current_company is not used. */
	assert(HasModalProgress() || IsLocalCompany());

	static std::chrono::steady_clock::time_point double_click_time = {};
	static Point double_click_pos = {0, 0};

	/* Mouse event? */
	MouseClick click = MC_NONE;
	if (_left_button_down && !_left_button_clicked) {
		click = MC_LEFT;
		if (std::chrono::steady_clock::now() <= double_click_time + TIME_BETWEEN_DOUBLE_CLICK &&
				double_click_pos.x != 0 && abs(_cursor.pos.x - double_click_pos.x) < MAX_OFFSET_DOUBLE_CLICK  &&
				double_click_pos.y != 0 && abs(_cursor.pos.y - double_click_pos.y) < MAX_OFFSET_DOUBLE_CLICK) {
			click = MC_DOUBLE_LEFT;
		}
		double_click_time = std::chrono::steady_clock::now();
		double_click_pos = _cursor.pos;
		_left_button_clicked = true;
	} else if (_right_button_clicked) {
		_right_button_clicked = false;
		click = MC_RIGHT;
	}

	int mousewheel = 0;
	if (_cursor.wheel) {
		mousewheel = _cursor.wheel;
		_cursor.wheel = 0;
	}

	static std::chrono::steady_clock::time_point hover_time = {};
	static Point hover_pos = {0, 0};

	if (_settings_client.gui.hover_delay_ms > 0) {
		if (!_cursor.in_window || click != MC_NONE || mousewheel != 0 || _left_button_down || _right_button_down ||
				hover_pos.x == 0 || abs(_cursor.pos.x - hover_pos.x) >= MAX_OFFSET_HOVER  ||
				hover_pos.y == 0 || abs(_cursor.pos.y - hover_pos.y) >= MAX_OFFSET_HOVER) {
			hover_pos = _cursor.pos;
			hover_time = std::chrono::steady_clock::now();
			_mouse_hovering = false;
		} else if (!_mouse_hovering) {
			if (std::chrono::steady_clock::now() > hover_time + std::chrono::milliseconds(_settings_client.gui.hover_delay_ms)) {
				click = MC_HOVER;
				_mouse_hovering = true;
				hover_time = std::chrono::steady_clock::now();
			}
		}
	}

	if (click == MC_LEFT && _newgrf_debug_sprite_picker.mode == SPM_WAIT_CLICK) {
		/* Mark whole screen dirty, and wait for the next realtime tick, when drawing is finished. */
		Blitter *blitter = BlitterFactory::GetCurrentBlitter();
		_newgrf_debug_sprite_picker.clicked_pixel = blitter->MoveTo(_screen.dst_ptr, _cursor.pos.x, _cursor.pos.y);
		openttd_rust_sprite_picker_clear();
		_newgrf_debug_sprite_picker.mode = SPM_REDRAW;
		MarkWholeScreenDirty();
	} else {
		MouseLoop(click, mousewheel);
	}

	/* We have moved the mouse the required distance,
	 * no need to move it at any later time. */
	_cursor.delta.x = 0;
	_cursor.delta.y = 0;
}

/**
 * Check the soft limit of deletable (non vital, non sticky) windows.
 */
static void CheckSoftLimit()
{
	if (_settings_client.gui.window_soft_limit == 0) return;

	for (;;) {
		uint deletable_count = 0;
		Window *last_deletable = nullptr;
		for (Window *w : Window::IterateFromFront()) {
			if (w->window_class == WC_MAIN_WINDOW || IsVitalWindow(w) || w->flags.Test(WindowFlag::Sticky)) continue;

			last_deletable = w;
			deletable_count++;
		}

		/* We've not reached the soft limit yet. */
		if (deletable_count <= _settings_client.gui.window_soft_limit) break;

		assert(last_deletable != nullptr);
		last_deletable->Close();
	}
}

/**
 * Regular call from the global game loop
 */
void InputLoop()
{
	/* World generation is multithreaded and messes with companies.
	 * But there is no company related window open anyway, so _current_company is not used. */
	assert(HasModalProgress() || IsLocalCompany());

	CheckSoftLimit();

	/* Process scheduled window deletion. */
	Window::DeleteClosedWindows();

	/* HandleMouseEvents was already called for this tick */
	HandleMouseEvents();
}

static std::chrono::time_point<std::chrono::steady_clock> _realtime_tick_start;

bool CanContinueRealtimeTick()
{
	auto now = std::chrono::steady_clock::now();
	return std::chrono::duration_cast<std::chrono::milliseconds>(now - _realtime_tick_start).count() < (MILLISECONDS_PER_TICK * 3 / 4);
}

/**
 * Dispatch OnRealtimeTick event over all windows
 */
void CallWindowRealtimeTickEvent(uint delta_ms)
{
	_realtime_tick_start = std::chrono::steady_clock::now();
	for (Window *w : Window::Iterate()) {
		w->OnRealtimeTick(delta_ms);
	}
}

/** Update various of window-related information on a regular interval. */
static const IntervalTimer<TimerWindow> window_interval(std::chrono::milliseconds(30), [](auto) {
	extern int _caret_timer;
	_caret_timer += 3;
	CursorTick();

	HandleKeyScrolling();
	HandleAutoscroll();
	DecreaseWindowCounters();
});

/** Blink the window highlight colour constantly. */
static const IntervalTimer<TimerWindow> highlight_interval(TIMER_BLINK_INTERVAL, [](auto) {
	_window_highlight_colour = !_window_highlight_colour;
});

/** Slowly move text effects upwards. */
static const IntervalTimer<TimerWindow> move_all_text_effects_interval(std::chrono::milliseconds(30), [](uint count) { openttd_rust_move_all_text_effects(count); });

/** Blink all windows marked with a white border. */
static const IntervalTimer<TimerWindow> white_border_interval(std::chrono::milliseconds(30), [](auto) {
	if (_network_dedicated) return;

	for (Window *w : Window::Iterate()) {
		if (w->flags.Test(WindowFlag::WhiteBorder) && --w->white_border_timer == 0) {
			w->flags.Reset(WindowFlag::WhiteBorder);
			w->SetDirty();
		}
	}
});

/** Rust runs the timers of the windows (timer_window.rs) and relays an exception of a callback. */
template <>
bool TimerManager<TimerWindow>::Elapsed(TimerWindow::TElapsed delta)
{
	std::exception_ptr exception;
	if (openttd_rust_window_elapsed(delta.count(), &exception) == 0) std::rethrow_exception(exception);
	return true;
}

/**
 * Update the continuously changing contents of the windows, such as the viewports
 */
void UpdateWindows()
{
	static auto last_time = std::chrono::steady_clock::now();
	auto now = std::chrono::steady_clock::now();
	auto delta_ms = std::chrono::duration_cast<std::chrono::milliseconds>(now - last_time);

	if (delta_ms.count() == 0) return;

	last_time = now;

	PerformanceMeasurer framerate(PFE_DRAWING);
	PerformanceAccumulator::Reset(PFE_DRAWWORLD);

	ProcessPendingPerformanceMeasurements();

	TimerManager<TimerWindow>::Elapsed(delta_ms);
	CallWindowRealtimeTickEvent(delta_ms.count());

	/* Process invalidations before anything else. */
	openttd_rust_process_scheduled_window_events();

	/* Skip the actual drawing on dedicated servers without screen.
	 * But still empty the invalidation queues above. */
	if (_network_dedicated) return;

	DrawDirtyBlocks();

	for (Window *w : Window::Iterate()) {
		/* Update viewport only if window is not shaded. */
		if (w->viewport != nullptr && !w->IsShaded()) UpdateViewportPosition(w, delta_ms.count());
	}
	NetworkDrawChatMessage();
	/* Redraw mouse cursor in case it was hidden */
	DrawMouseCursor();

	if (_newgrf_debug_sprite_picker.mode == SPM_REDRAW) {
		/* We are done with the last draw-frame, so we know what sprites we
		 * clicked on. Reset the picker mode and invalidate the window. */
		_newgrf_debug_sprite_picker.mode = SPM_NONE;
		InvalidateWindowData(WC_SPRITE_ALIGNER, 0, 1);
	}
}

/**
 * Hide the window and all its child windows, and mark them for a later deletion.
 * Always call ResetObjectToPlace() when closing a PickerWindow.
 */
void PickerWindowBase::Close([[maybe_unused]] int data)
{
	ResetObjectToPlace();
	this->Window::Close();
}
