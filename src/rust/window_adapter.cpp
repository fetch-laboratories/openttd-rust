/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file window_adapter.cpp The windows that are still C++, for Rust (`window.rs`): the handler table that makes their virtual calls, and what only C++ can make and free. */

#include "../stdafx.h"
#include "../hotkeys.h"
#include "../strings_func.h"
#include "../tilehighlight_type.h"
#include "../vehicle_base.h"
#include "../viewport_type.h"
#include "../window_gui.h"
#include "../table/strings.h"
#include "service_table_check.hpp"
#include "string_sink_ffi.h"
#include "widget_table.h"

#include "../safeguards.h"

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

std::string Window::GetWidgetString([[maybe_unused]] WidgetID widget, StringID stringid) const
{
	if (stringid == STR_NULL) return {};
	return GetString(stringid);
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
	if (str != nullptr) text.emplace(RustByteSpanView(*str));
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
