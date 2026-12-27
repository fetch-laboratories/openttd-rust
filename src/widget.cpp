/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file widget.cpp The widget classes in window files, for Rust (`widget.rs`), and what widgets need of windows that are still C++. */

#include "stdafx.h"
#include "window_gui.h"
#include "framerate_type.h"
#include "network/network.h"
#include "querystring_gui.h"
#include "video/video_driver.hpp"

#include "rust/service_table_check.hpp"
#include "rust/widget_table.h"

#include "safeguards.h"

extern Dimension GetToolbarMaximalImageSize();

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
	openttd_rust_nwidget_base_draw(this, w);
}

template class NWidgetCustom<NWidgetBase>;
template class NWidgetCustom<NWidgetContainer>;
template class NWidgetCustom<NWidgetVertical>;
template class NWidgetCustom<NWidgetLeaf>;

static const OpenTTDWindowSystemServices _rust_window_system_services{
	.click_edit_box = [](OpenTTDWindow *record, Point pt, int32_t widget, int32_t click_count, bool focus_changed) noexcept {
		Window *w = static_cast<Window *>(record);
		QueryString *query = w->GetQueryString(widget);
		if (query != nullptr) query->ClickEditBox(w, pt, widget, click_count, focus_changed);
	},
	.delete_query_string = [](OpenTTDQueryString *query) noexcept { delete static_cast<QueryString *>(query); },
	.draw_edit_box = [](const OpenTTDWindow *record, int32_t widget) noexcept {
		const Window *w = static_cast<const Window *>(record);
		const QueryString *query = w->GetQueryString(widget);
		if (query != nullptr) query->DrawEditBox(w, widget);
	},
	.edit_box_gained_focus = []() noexcept { VideoDriver::GetInstance()->EditBoxGainedFocus(); },
	.edit_box_lost_focus = []() noexcept { VideoDriver::GetInstance()->EditBoxLostFocus(); },
	.get_toolbar_maximal_image_size = [](Dimension *size) noexcept { *size = GetToolbarMaximalImageSize(); },
	.handle_edit_box = [](OpenTTDWindow *w, int32_t widget, void *query) noexcept { static_cast<QueryString *>(query)->HandleEditBox(static_cast<Window *>(w), widget); },
	.handle_edit_box_key = [](OpenTTDWindow *w, int32_t widget, uint32_t key, uint16_t keycode) noexcept -> uint8_t { return static_cast<Window *>(w)->HandleEditBoxKey(widget, static_cast<char32_t>(key), keycode); },
	.make_function_widget = [](const NWidgetPart *part) noexcept -> OpenTTDNWidget * { return part->u.func_ptr().release(); },
	.network_draw_chat_message = []() noexcept { NetworkDrawChatMessage(); },
	.new_query_string = [](uint16_t size, uint16_t chars) noexcept -> OpenTTDQueryString * { return new QueryString(size, chars); },
	.process_pending_performance_measurements = []() noexcept { ProcessPendingPerformanceMeasurements(); },
	.query_string_assign = [](OpenTTDQueryString *query, OpenTTDByteSpan text) noexcept { static_cast<QueryString *>(query)->text.Assign(RustByteSpanView(text)); },
	.query_string_delete_all = [](OpenTTDQueryString *query) noexcept { static_cast<QueryString *>(query)->text.DeleteAll(); },
	.query_string_text = [](const OpenTTDQueryString *query, OpenTTDByteSpan *text) noexcept { *text = RustByteSpan(static_cast<const QueryString *>(query)->text.GetText()); },
	.update_text_size = [](void *query) noexcept { static_cast<QueryString *>(query)->text.UpdateSize(); },
};
/* Bound before main, as the other tables are. */
[[maybe_unused]] static const bool _rust_window_system_bound = (openttd_rust_window_system_bind(&_rust_window_system_services), true);
#include "abi-visit-OpenTTDCustomWidget.hpp"
#include "abi-visit-OpenTTDWindowSystemServices.hpp"
/** Whether a QueryString has the address of its record, as Rust relies on. */
static bool IsQueryStringAtItsRecord()
{
	alignas(QueryString) static uint8_t place[sizeof(QueryString)];
	return static_cast<void *>(static_cast<OpenTTDQueryString *>(reinterpret_cast<QueryString *>(place))) == place;
}
bool CheckAbi_widget() { return AbiServicesComplete(_rust_window_system_services) && AbiServicesComplete(NWidgetCustom<NWidgetBase>::table) && IsQueryStringAtItsRecord(); }
