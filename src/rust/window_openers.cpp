/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file window_openers.cpp The functions of C++ windows that Rust calls (`window_openers.rs`). Each entry goes with its window. */
#include "../stdafx.h"
#include "../smallmap_gui.h"
#include "../strings_type.h"
#include "../vehicle_base.h"
#include "../vehicle_gui.h"
#include "../viewport_func.h"
#include "../window_gui.h"
#include "service_table_check.hpp"
#include "session_ffi.h"
#include "window_openers_table.h"
#include "../safeguards.h"

static const OpenTTDWindowOpeners _rust_window_openers{
	.do_zoom_in_out_window = [](uint8_t how, OpenTTDWindow *w) noexcept -> uint8_t { return DoZoomInOutWindow(static_cast<ZoomStateChange>(how), static_cast<Window *>(w)); },
	.gui_show_tooltips = [](OpenTTDWindow *parent, OpenTTDByteSpan text, uint8_t close_tooltip) noexcept {
		GuiShowTooltips(static_cast<Window *>(parent), RustEncodedString(text), static_cast<TooltipCloseCondition>(close_tooltip));
	},
	.show_vehicle_view_window = [](OpenTTDVehicle *v) noexcept { ShowVehicleViewWindow(Vehicle::FromRecord(v)); },
	.small_map_center_on_current_pos = []() noexcept { CenterSmallMapOnCurrentPos(); },
	.start_stop_vehicle = [](OpenTTDVehicle *v, bool texteffect) noexcept { StartStopVehicle(Vehicle::FromRecord(v), texteffect); },
	.vehicle_clicked = [](OpenTTDVehicle *v) noexcept -> uint8_t { return VehicleClicked(Vehicle::FromRecord(v)); },
};
[[maybe_unused]] static const bool _rust_window_openers_bound = (openttd_rust_window_openers_bind(&_rust_window_openers), true);
#include "abi-visit-OpenTTDWindowOpeners.hpp"
bool CheckAbi_window_openers() { return AbiServicesComplete(_rust_window_openers); }
