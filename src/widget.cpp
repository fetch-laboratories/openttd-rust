/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file widget.cpp The widget classes in window files, for Rust (`widget.rs`), and what widgets need of windows and viewports that are still C++. */

#include "stdafx.h"
#include "window_gui.h"
#include "viewport_func.h"
#include "zoom_func.h"
#include "querystring_gui.h"

#include "rust/service_table_check.hpp"
#include "rust/widget_table.h"

#include "safeguards.h"

extern Dimension GetToolbarMaximalImageSize();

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
	.draw_edit_box = [](const OpenTTDWindow *record, int32_t widget) noexcept {
		const Window *w = static_cast<const Window *>(record);
		const QueryString *query = w->GetQueryString(widget);
		if (query != nullptr) query->DrawEditBox(w, widget);
	},
	.get_toolbar_maximal_image_size = [](Dimension *size) noexcept { *size = GetToolbarMaximalImageSize(); },
	.make_function_widget = [](const NWidgetPart *part) noexcept -> OpenTTDNWidget * { return part->u.func_ptr().release(); },
};
/* Bound before main, as the other tables are. */
[[maybe_unused]] static const bool _rust_window_system_bound = (openttd_rust_window_system_bind(&_rust_window_system_services), true);
#include "abi-visit-OpenTTDCustomWidget.hpp"
#include "abi-visit-OpenTTDWindowSystemServices.hpp"
bool CheckAbi_widget() { return AbiServicesComplete(_rust_window_system_services) && AbiServicesComplete(NWidgetCustom<NWidgetBase>::table); }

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
