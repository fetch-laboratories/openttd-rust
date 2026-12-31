/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file viewport_services.cpp What the viewport of Rust (`viewport.rs`) calls in C++, and its faces that need complete types. */
#include "../stdafx.h"
#include "../landscape.h"
#include "../linkgraph/linkgraph_gui.h"
#include "../station_base.h"
#include "../vehicle_base.h"
#include "../vehicle_func.h"
#include "../vehicle_gui.h"
#include "../viewport_func.h"
#include "../waypoint_base.h"
#include "../window_gui.h"
#include "service_table_check.hpp"
#include "viewport_table.h"
#include "../safeguards.h"

/** The record of a station or waypoint that is highlighted; null stays null. */
static const OpenTTDBaseStation *RecordOrNull(const BaseStation *st) { return st == nullptr ? nullptr : &st->Record(); }

/* The faces of `viewport/highlight.rs` and `viewport/movement.rs` that take a station or waypoint. */
void SetViewportCatchmentStation(const Station *st, bool sel) { openttd_rust_set_viewport_catchment_station(RecordOrNull(st), sel); }
void SetViewportStationRect(const Station *st, bool sel) { openttd_rust_set_viewport_station_rect(RecordOrNull(st), sel); }
void SetViewportCatchmentWaypoint(const Waypoint *wp, bool sel) { openttd_rust_set_viewport_catchment_waypoint(RecordOrNull(wp), sel); }
void SetViewportWaypointRect(const Waypoint *wp, bool sel) { openttd_rust_set_viewport_waypoint_rect(RecordOrNull(wp), sel); }

Point GetViewportStationMiddle(const Viewport &vp, const Station *st)
{
	Point pt;
	openttd_rust_get_viewport_station_middle(&vp, &st->Record(), &pt);
	return pt;
}

/** Draw the overlay of a window's viewport again, as the view shows another place. */
static void RebuildViewportOverlay(Window *w)
{
	if (w->viewport->overlay != nullptr &&
			w->viewport->overlay->GetCompanyMask().Any() &&
			w->viewport->overlay->GetCargoMask() != 0) {
		w->viewport->overlay->SetDirty();
		w->SetDirty();
	}
}

static const OpenTTDViewportServices _rust_viewport_services{
	.draw_overlay = [](const ViewportRecord *record, DrawPixelInfo *dpi) noexcept {
		const Viewport &vp = static_cast<const Viewport &>(*record);
		if (vp.overlay != nullptr && vp.overlay->GetCargoMask() != 0 && vp.overlay->GetCompanyMask().Any()) vp.overlay->Draw(dpi);
	},
	.new_viewport_overlay = [](OpenTTDWindow *w, int32_t widget, uint32_t scale) noexcept {
		Window *window = static_cast<Window *>(w);
		window->viewport->overlay = std::make_shared<LinkGraphOverlay>(window, widget, 0, CompanyMask{}, scale);
	},
	.rebuild_viewport_overlay = [](OpenTTDWindow *w) noexcept { RebuildViewportOverlay(static_cast<Window *>(w)); },
	.show_viewport_overlay_tooltip = [](OpenTTDWindow *w, Point pt, uint8_t close_cond) noexcept -> uint8_t { return static_cast<Window *>(w)->viewport->overlay->ShowTooltip(pt, static_cast<TooltipCloseCondition>(close_cond)) ? 1 : 0; },
};
[[maybe_unused]] static const bool _rust_viewport_bound = (openttd_rust_viewport_bind(&_rust_viewport_services), true);
#include "abi-visit-OpenTTDViewportServices.hpp"
bool CheckAbi_viewport() { return AbiServicesComplete(_rust_viewport_services); }
