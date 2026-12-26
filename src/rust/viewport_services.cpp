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
	.add_vehicles = [](DrawPixelInfo *dpi) noexcept { ViewportAddVehicles(dpi); },
	.check_click_on_vehicle = [](const ViewportRecord *vp, int32_t x, int32_t y) noexcept -> OpenTTDVehicle * {
		Vehicle *v = CheckClickOnVehicle(static_cast<const Viewport &>(*vp), x, y);
		return v == nullptr ? nullptr : &v->Record();
	},
	.click_tile = [](uint32_t tile) noexcept -> uint8_t { return ClickTile(TileIndex{tile}); },
	.draw_frame_rect = [](int32_t left, int32_t top, int32_t right, int32_t bottom, uint8_t colour, uint8_t flags) noexcept { DrawFrameRect(left, top, right, bottom, static_cast<Colours>(colour), FrameFlags{flags}); },
	.draw_overlay = [](const ViewportRecord *record, DrawPixelInfo *dpi) noexcept {
		const Viewport &vp = static_cast<const Viewport &>(*record);
		if (vp.overlay != nullptr && vp.overlay->GetCargoMask() != 0 && vp.overlay->GetCompanyMask().Any()) vp.overlay->Draw(dpi);
	},
	.draw_tile = [](uint8_t tile_type, TileInfo *ti) noexcept { _tile_type_procs[tile_type]->draw_tile_proc(ti); },
	.rebuild_viewport_overlay = [](OpenTTDWindow *w) noexcept { RebuildViewportOverlay(static_cast<Window *>(w)); },
};
[[maybe_unused]] static const bool _rust_viewport_bound = (openttd_rust_viewport_bind(&_rust_viewport_services), true);
#include "abi-visit-OpenTTDViewportServices.hpp"
bool CheckAbi_viewport() { return AbiServicesComplete(_rust_viewport_services); }
