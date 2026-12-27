/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file window_openers.cpp The functions of C++ windows that Rust calls (`window_openers.rs`). Each entry goes with its window. */
#include "../stdafx.h"
#include "../company_gui.h"
#include "../console_func.h"
#include "../console_gui.h"
#include "../depot_func.h"
#include "../dropdown_func.h"
#include "../error.h"
#include "../industry_type.h"
#include "../network/network_func.h"
#include "../newgrf_badge_gui.h"
#include "../news_func.h"
#include "../script/script_gui.h"
#include "../smallmap_gui.h"
#include "../station_func.h"
#include "../strings_type.h"
#include "../textbuf_gui.h"
#include "../town.h"
#include "../vehicle_base.h"
#include "../vehicle_gui.h"
#include "../viewport_func.h"
#include "../waypoint_base.h"
#include "../waypoint_func.h"
#include "../window_gui.h"
#include "service_table_check.hpp"
#include "session_ffi.h"
#include "window_openers_table.h"
#include "../safeguards.h"

void ShowIndustryViewWindow(IndustryID industry); // It has no header.

/* The resets of windows by a new game, which have no header. */
void InitializeAirportGui();
void InitializeDockGui();
void InitializeGraphGui();
void InitializeMusic();
void InitializeObjectGui();
void InitializeRailGui();
void InitializeRoadGui();

static const OpenTTDWindowOpeners _rust_window_openers{
	.do_zoom_in_out_window = [](uint8_t how, OpenTTDWindow *w) noexcept -> uint8_t { return DoZoomInOutWindow(static_cast<ZoomStateChange>(how), static_cast<Window *>(w)); },
	.draw_badge_column = [](const Rect *r, int32_t column_group, const void *gui_classes, OpenTTDBadgeSpan badges, uint8_t feature, int32_t introduction_date, uint32_t remap) noexcept {
		DrawBadgeColumn(*r, column_group, *static_cast<const GUIBadgeClasses *>(gui_classes), std::span(badges.data, badges.len), static_cast<GrfSpecFeature>(feature), TimerGameCalendar::Date{introduction_date}, remap);
	},
	.draw_badge_name_list = [](const Rect *r, OpenTTDBadgeSpan badges, uint8_t feature) noexcept -> int32_t { return DrawBadgeNameList(*r, std::span(badges.data, badges.len), static_cast<GrfSpecFeature>(feature)); },
	.get_vehicle_image_cell_size = [](uint8_t type, uint8_t image_type, VehicleCellSize *size) noexcept { *size = GetVehicleImageCellSize(static_cast<VehicleType>(type), static_cast<EngineImageType>(image_type)); },
	.gui_show_tooltips = [](OpenTTDWindow *parent, OpenTTDByteSpan text, uint8_t close_tooltip) noexcept {
		GuiShowTooltips(static_cast<Window *>(parent), RustEncodedString(text), static_cast<TooltipCloseCondition>(close_tooltip));
	},
	.iconsole_close = []() noexcept { IConsoleClose(); },
	.iconsole_resize = [](OpenTTDWindow *w) noexcept { IConsoleResize(static_cast<Window *>(w)); },
	.init_depot_window_block_sizes = []() noexcept { InitDepotWindowBlockSizes(); },
	.init_news_item_structs = []() noexcept { InitNewsItemStructs(); },
	.initialize_airport_gui = []() noexcept { InitializeAirportGui(); },
	.initialize_dock_gui = []() noexcept { InitializeDockGui(); },
	.initialize_graph_gui = []() noexcept { InitializeGraphGui(); },
	.initialize_music = []() noexcept { InitializeMusic(); },
	.initialize_object_gui = []() noexcept { InitializeObjectGui(); },
	.initialize_rail_gui = []() noexcept { InitializeRailGui(); },
	.initialize_road_gui = []() noexcept { InitializeRoadGui(); },
	.initialize_script_gui = []() noexcept { InitializeScriptGui(); },
	.network_init_chat_message = []() noexcept { NetworkInitChatMessage(); },
	.network_reinit_chat_box_size = []() noexcept { NetworkReInitChatBoxSize(); },
	.show_company = [](uint8_t company) noexcept { ShowCompany(CompanyID{company}); },
	.show_depot_window = [](uint32_t tile, uint8_t type) noexcept { ShowDepotWindow(TileIndex{tile}, static_cast<VehicleType>(type)); },
	.show_drop_down_menu = [](OpenTTDWindow *w, const uint32_t *strings, size_t count, int32_t selected, int32_t button, uint32_t disabled_mask, uint32_t hidden_mask, uint32_t width) noexcept {
		ShowDropDownMenu(static_cast<Window *>(w), std::span<const StringID>(strings, count), selected, button, disabled_mask, hidden_mask, width);
	},
	.show_first_error = []() noexcept { ShowFirstError(); },
	.show_industry_view_window = [](uint16_t industry) noexcept { ShowIndustryViewWindow(IndustryID{industry}); },
	.show_query_string = [](OpenTTDByteSpan str, uint32_t caption, uint32_t maxsize, OpenTTDWindow *parent, uint8_t afilter, uint8_t flags) noexcept {
		ShowQueryString(RustByteSpanView(str), StringID{caption}, maxsize, static_cast<Window *>(parent), static_cast<CharSetFilter>(afilter), QueryStringFlags{flags});
	},
	.show_station_view_window = [](uint16_t station) noexcept { ShowStationViewWindow(StationID{station}); },
	.show_town_view_window = [](uint16_t town) noexcept { ShowTownViewWindow(TownID{town}); },
	.show_vehicle_view_window = [](OpenTTDVehicle *v) noexcept { ShowVehicleViewWindow(Vehicle::FromRecord(v)); },
	.show_waypoint_window = [](uint16_t wp) noexcept { ShowWaypointWindow(Waypoint::Get(StationID{wp})); },
	.small_map_center_on_current_pos = []() noexcept { CenterSmallMapOnCurrentPos(); },
	.start_stop_vehicle = [](OpenTTDVehicle *v, bool texteffect) noexcept { StartStopVehicle(Vehicle::FromRecord(v), texteffect); },
	.unshow_critical_error = []() noexcept { UnshowCriticalError(); },
	.vehicle_clicked = [](OpenTTDVehicle *v) noexcept -> uint8_t { return VehicleClicked(Vehicle::FromRecord(v)); },
};
[[maybe_unused]] static const bool _rust_window_openers_bound = (openttd_rust_window_openers_bind(&_rust_window_openers), true);
#include "abi-visit-OpenTTDWindowOpeners.hpp"
bool CheckAbi_window_openers() { return AbiServicesComplete(_rust_window_openers); }
