/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file rust_window.cpp The C++ object around a window that is Rust (`window/rust_window.rs`). It goes with the last window that is C++. */
#include "../stdafx.h"
#include "../vehicle_base.h"
#include "../window_gui.h"
#include "byte_span_ffi.h"
#include "rust_window_table.h"
#include "service_table_check.hpp"
#include "string_sink_ffi.h"
#include "widget_table.h"
#include "../safeguards.h"

/**
 * A window that is Rust, as C++ sees it: each callback calls the table of the window's type. The window system of Rust calls the table itself.
 * The functions of an edit box stay those of Window until #1508 ports it.
 */
struct RustWindow final : Window {
	RustWindow(OpenTTDWindowDesc &desc, const OpenTTDWindowHandler *handler) : Window(desc) { this->handler = handler; }

	void Close(int data = 0) override { this->handler->close(this, data); }
	void DrawWidget(const Rect &r, WidgetID widget) const override { this->handler->draw_widget(this, &r, widget); }
	void FindWindowPlacementAndResize(int def_width, int def_height, bool allow_resize) override { this->handler->find_window_placement_and_resize(this, def_width, def_height, allow_resize); }
	bool IsNewGRFInspectable() const override { return this->handler->is_newgrf_inspectable(this) != 0; }
	void OnClick(Point pt, WidgetID widget, int click_count) override { this->handler->on_click(this, pt, widget, click_count); }
	EventState OnCTRLStateChange() override { return static_cast<EventState>(this->handler->on_ctrl_state_change(this)); }
	void OnDragDrop(Point pt, WidgetID widget) override { this->handler->on_drag_drop(this, pt, widget); }
	void OnDropdownClose(Point pt, WidgetID widget, int index, int click_result, bool instant_close) override { this->handler->on_dropdown_close(this, pt, widget, index, click_result, instant_close); }
	void OnDropdownSelect(WidgetID widget, int index, int click_result) override { this->handler->on_dropdown_select(this, widget, index, click_result); }
	void OnEditboxChanged(WidgetID widget) override { this->handler->on_editbox_changed(this, widget); }
	void OnFocus() override { this->handler->on_focus(this); }
	void OnFocusLost(bool closing) override { this->handler->on_focus_lost(this, closing); }
	void OnGameTick() override { this->handler->on_game_tick(this); }
	EventState OnHotkey(int hotkey) override { return static_cast<EventState>(this->handler->on_hotkey(this, hotkey)); }
	void OnInit() override { this->handler->on_init(this); }
	void OnInvalidateData(int data = 0, bool gui_scope = true) override { this->handler->on_invalidate_data(this, data, gui_scope); }
	EventState OnKeyPress(char32_t key, uint16_t keycode) override { return static_cast<EventState>(this->handler->on_key_press(this, key, keycode)); }
	void OnMouseDrag(Point pt, WidgetID widget) override { this->handler->on_mouse_drag(this, pt, widget); }
	void OnMouseLoop() override { this->handler->on_mouse_loop(this); }
	void OnMouseOver(Point pt, WidgetID widget) override { this->handler->on_mouse_over(this, pt, widget); }
	void OnMouseWheel(int wheel, WidgetID widget) override { this->handler->on_mouse_wheel(this, wheel, widget); }
	void OnPaint() override { this->handler->on_paint(this); }
	void OnPlaceDrag(ViewportPlaceMethod select_method, ViewportDragDropSelectionProcess select_proc, Point pt) override { this->handler->on_place_drag(this, select_method, select_proc, pt); }
	void OnPlaceMouseUp(ViewportPlaceMethod select_method, ViewportDragDropSelectionProcess select_proc, Point pt, TileIndex start_tile, TileIndex end_tile) override { this->handler->on_place_mouse_up(this, select_method, select_proc, pt, start_tile.base(), end_tile.base()); }
	void OnPlaceObject(Point pt, TileIndex tile) override { this->handler->on_place_object(this, pt, tile.base()); }
	void OnPlaceObjectAbort() override { this->handler->on_place_object_abort(this); }
	void OnPlacePresize(Point pt, TileIndex tile) override { this->handler->on_place_presize(this, pt, tile.base()); }
	void OnRealtimeTick(uint delta_ms) override { this->handler->on_realtime_tick(this, delta_ms); }
	void OnResize() override { this->handler->on_resize(this); }
	bool OnRightClick(Point pt, WidgetID widget) override { return this->handler->on_right_click(this, pt, widget) != 0; }
	void OnScroll(Point delta) override { this->handler->on_scroll(this, delta); }
	void OnScrollbarScroll(WidgetID widget) override { this->handler->on_scrollbar_scroll(this, widget); }
	void OnTimeout() override { this->handler->on_timeout(this); }
	bool OnTooltip(Point pt, WidgetID widget, TooltipCloseCondition close_cond) override { return this->handler->on_tooltip(this, pt, widget, close_cond) != 0; }
	bool OnVehicleSelect(const Vehicle *v) override { return this->handler->on_vehicle_select(this, v->index.base()) != 0; }
	void ShowNewGRFInspectWindow() const override { this->handler->show_newgrf_inspect_window(this); }

	std::string GetWidgetString(WidgetID widget, StringID stringid) const override
	{
		std::string text;
		this->handler->get_widget_string(this, widget, stringid, [](void *target, const uint8_t *bytes, size_t length) noexcept {
			static_cast<std::string *>(target)->assign(reinterpret_cast<const char *>(bytes), length);
		}, &text);
		return text;
	}

	Point OnInitialPosition(int16_t sm_width, int16_t sm_height, int window_number) override
	{
		Point pt;
		this->handler->on_initial_position(this, sm_width, sm_height, window_number, &pt.x, &pt.y);
		return pt;
	}

	void OnQueryTextFinished(std::optional<std::string> str) override
	{
		if (!str.has_value()) {
			this->handler->on_query_text_finished(this, nullptr);
			return;
		}
		const OpenTTDByteSpan text = RustByteSpan(*str);
		this->handler->on_query_text_finished(this, &text);
	}

	bool OnVehicleSelect(VehicleList::const_iterator begin, VehicleList::const_iterator end) override
	{
		std::vector<uint32_t> vehicles;
		for (auto it = begin; it != end; ++it) vehicles.push_back((*it)->index.base());
		return this->handler->on_vehicles_select(this, vehicles.data(), vehicles.size()) != 0;
	}

	void UpdateWidgetSize(WidgetID widget, Dimension &size, const Dimension &padding, Dimension &fill, Dimension &resize) override
	{
		OpenTTDWidgetSize widget_size{size, padding, fill, resize};
		this->handler->update_widget_size(this, widget, &widget_size);
		size = widget_size.size;
		fill = widget_size.fill;
		resize = widget_size.resize;
	}
};

static const OpenTTDRustWindowServices _rust_window_services{
	.delete_window = [](OpenTTDWindow *w) noexcept { delete static_cast<RustWindow *>(w); },
	.new_rust_window = [](OpenTTDWindowDesc *desc, const OpenTTDWindowHandler *handler) noexcept -> OpenTTDWindow * { return new RustWindow(*desc, handler); },
	.new_viewport_data = []() noexcept -> ViewportRecord * { return new ViewportData(); },
};
/* Bound before main, as the other tables are. */
[[maybe_unused]] static const bool _rust_window_bound = (openttd_rust_rust_window_bind(&_rust_window_services), openttd_rust_gui_bind(), true);
#include "abi-visit-OpenTTDRustWindowServices.hpp"
bool CheckAbi_rust_window() { return AbiServicesComplete(_rust_window_services); }
