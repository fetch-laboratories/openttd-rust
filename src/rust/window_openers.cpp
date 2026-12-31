/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file window_openers.cpp The functions of C++ windows that Rust calls (`window_openers.rs`). Each entry goes with its window. */
#include "../stdafx.h"
#include "../ai/ai_gui.hpp"
#include "../autoreplace_gui.h"
#include "../cheat_func.h"
#include "../company_gui.h"
#include "../depot_func.h"
#include "../error.h"
#include "../fios.h"
#include "../game/game_gui.hpp"
#include "../gui.h"
#include "../group_gui.h"
#include "../help_gui.h"
#include "../highscore.h"
#include "../house.h"
#include "../industry_type.h"
#include "../league_gui.h"
#include "../linkgraph/linkgraph_gui.h"
#include "../network/network_func.h"
#include "../network/network_gui.h"
#include "../newgrf_config.h"
#include "../newgrf_debug.h"
#include "../news_func.h"
#include "../news_gui.h"
#include "../openttd.h"
#include "../querystring_gui.h"
#include "../road_gui.h"
#include "../screenshot_gui.h"
#include "../script/script_gui.h"
#include "../smallmap_gui.h"
#include "../station_func.h"
#include "../station_gui.h"
#include "../strings_type.h"
#include "../terraform_gui.h"
#include "../textbuf_gui.h"
#include "../tilehighlight_func.h"
#include "../town.h"
#include "../transparency_gui.h"
#include "../vehicle_base.h"
#include "../vehicle_gui.h"
#include "../viewport_func.h"
#include "../waypoint_base.h"
#include "../waypoint_func.h"
#include "../window_func.h"
#include "../window_gui.h"
#include "service_table_check.hpp"
#include "session_ffi.h"
#include "window_openers_table.h"
#include "../safeguards.h"

void ShowIndustryViewWindow(IndustryID industry); // It has no header.

/* The resets of windows by a new game, which have no header. */
void InitializeAirportGui();
void InitializeDockGui();
void InitializeMusic();
void InitializeRoadGui();

/** Call a command of `station_gui.rs`, whose captures are given. */
using RustStationPickerCall = uint8_t(const StationPickerCaptures *captures, bool test, uint16_t to_join) noexcept;

/** The function that a window of Rust passes, with its captures by value, as a lambda has them. */
static StationPickerCmdProc RustStationPickerCmdProc(const StationPickerCaptures &captures, RustStationPickerCall *call)
{
	return [captures, call](bool test, StationID to_join) -> bool { return call(&captures, test, to_join.base()) != 0; };
}

static const OpenTTDWindowOpeners _rust_window_openers{
	.ask_exit_to_game_menu = []() noexcept { AskExitToGameMenu(); },
	.check_redraw_rail_waypoint_coverage = [](const OpenTTDWindow *w) noexcept { CheckRedrawRailWaypointCoverage(static_cast<const Window *>(w)); },
	.check_redraw_station_coverage = [](const OpenTTDWindow *w) noexcept { CheckRedrawStationCoverage(static_cast<const Window *>(w)); },
	.do_zoom_in_out_window = [](uint8_t how, OpenTTDWindow *w) noexcept -> uint8_t { return DoZoomInOutWindow(static_cast<ZoomStateChange>(how), static_cast<Window *>(w)); },
	.draw_station_coverage_area_text = [](const Rect *r, uint8_t sct, int32_t rad, bool supplies) noexcept -> int32_t { return DrawStationCoverageAreaText(*r, static_cast<StationCoverageType>(sct), rad, supplies); },
	.get_vehicle_image_cell_size = [](uint8_t type, uint8_t image_type, VehicleCellSize *size) noexcept { *size = GetVehicleImageCellSize(static_cast<VehicleType>(type), static_cast<EngineImageType>(image_type)); },
	.gui_place_proc_drag_xy = [](uint8_t proc, uint32_t start_tile, uint32_t end_tile) noexcept { GUIPlaceProcDragXY(static_cast<ViewportDragDropSelectionProcess>(proc), TileIndex{start_tile}, TileIndex{end_tile}); },
	.gui_show_tooltips = [](OpenTTDWindow *parent, OpenTTDByteSpan text, uint8_t close_tooltip) noexcept {
		GuiShowTooltips(static_cast<Window *>(parent), RustEncodedString(text), static_cast<TooltipCloseCondition>(close_tooltip));
	},
	.init_depot_window_block_sizes = []() noexcept { InitDepotWindowBlockSizes(); },
	.init_news_item_structs = []() noexcept { InitNewsItemStructs(); },
	.initialize_airport_gui = []() noexcept { InitializeAirportGui(); },
	.initialize_dock_gui = []() noexcept { InitializeDockGui(); },
	.initialize_music = []() noexcept { InitializeMusic(); },
	.initialize_road_gui = []() noexcept { InitializeRoadGui(); },
	.initialize_script_gui = []() noexcept { InitializeScriptGui(); },
	.is_osk_opened_for = [](const OpenTTDWindow *w, int32_t button) noexcept -> uint8_t { return IsOSKOpenedFor(static_cast<const Window *>(w), button) ? 1 : 0; },
	.network_init_chat_message = []() noexcept { NetworkInitChatMessage(); },
	.network_reinit_chat_box_size = []() noexcept { NetworkReInitChatBoxSize(); },
	.show_about_window = []() noexcept { ShowAboutWindow(); },
	.show_ai_config_window = []() noexcept { ShowAIConfigWindow(); },
	.show_build_air_toolbar = []() noexcept { ShowBuildAirToolbar(); },
	.show_build_bridge_window = [](uint32_t start, uint32_t end, uint8_t transport_type, uint8_t bridge_type) noexcept { ShowBuildBridgeWindow(TileIndex{start}, TileIndex{end}, static_cast<TransportType>(transport_type), bridge_type); },
	.show_build_docks_scen_toolbar = []() noexcept { ShowBuildDocksScenToolbar(); },
	.show_build_docks_toolbar = []() noexcept { ShowBuildDocksToolbar(); },
	.show_build_industry_window = []() noexcept { ShowBuildIndustryWindow(); },
	.show_build_road_scen_toolbar = [](uint8_t roadtype) noexcept { ShowBuildRoadScenToolbar(static_cast<RoadType>(roadtype)); },
	.show_build_road_toolbar = [](uint8_t roadtype) noexcept { ShowBuildRoadToolbar(static_cast<RoadType>(roadtype)); },
	.show_build_trees_toolbar = []() noexcept { ShowBuildTreesToolbar(); },
	.show_build_vehicle_window = [](uint32_t tile, uint8_t type) noexcept { ShowBuildVehicleWindow(TileIndex{tile}, static_cast<VehicleType>(type)); },
	.show_cheat_window = []() noexcept { ShowCheatWindow(); },
	.show_client_list = []() noexcept { ShowClientList(); },
	.show_company = [](uint8_t company) noexcept { ShowCompany(CompanyID{company}); },
	.show_company_finances = [](uint8_t company) noexcept { ShowCompanyFinances(CompanyID{company}); },
	.show_company_group = [](uint8_t company, uint8_t vehicle_type) noexcept { ShowCompanyGroup(CompanyID{company}, static_cast<VehicleType>(vehicle_type)); },
	.show_company_group_for_vehicle = [](OpenTTDVehicle *v) noexcept { ShowCompanyGroupForVehicle(Vehicle::FromRecord(v)); },
	.show_company_stations = [](uint8_t company) noexcept { ShowCompanyStations(CompanyID{company}); },
	.show_depot_window = [](uint32_t tile, uint8_t type) noexcept { ShowDepotWindow(TileIndex{tile}, static_cast<VehicleType>(type)); },
	.show_editor_terraform_toolbar = []() noexcept { ShowEditorTerraformToolbar(); },
	.show_first_error = []() noexcept { ShowFirstError(); },
	.show_found_town_window = []() noexcept { ShowFoundTownWindow(); },
	.show_game_options = []() noexcept { ShowGameOptions(); },
	.show_goals_list = [](uint8_t company) noexcept { ShowGoalsList(CompanyID{company}); },
	.show_gs_config_window = []() noexcept { ShowGSConfigWindow(); },
	.show_help_window = []() noexcept { ShowHelpWindow(); },
	.show_highscore_table = []() noexcept { ShowHighscoreTable(); },
	.show_industry_cargoes_window = []() noexcept { ShowIndustryCargoesWindow(); },
	.show_industry_directory = []() noexcept { ShowIndustryDirectory(); },
	.show_industry_view_window = [](uint16_t industry) noexcept { ShowIndustryViewWindow(IndustryID{industry}); },
	.show_land_info = [](uint32_t tile) noexcept { ShowLandInfo(TileIndex{tile}); },
	.show_last_news_message = []() noexcept { ShowLastNewsMessage(); },
	.show_link_graph_legend = []() noexcept { ShowLinkGraphLegend(); },
	.show_message_history = []() noexcept { ShowMessageHistory(); },
	.show_music_window = []() noexcept { ShowMusicWindow(); },
	.show_network_ask_relay = [](OpenTTDByteSpan server, OpenTTDByteSpan relay, OpenTTDByteSpan token) noexcept { ShowNetworkAskRelay(RustByteSpanView(server), std::string{RustByteSpanView(relay)}, std::string{RustByteSpanView(token)}); },
	.show_newgrf_settings = [](bool editable, bool show_params, bool exec_changes) noexcept { ShowNewGRFSettings(editable, show_params, exec_changes, _grfconfig); },
	.show_on_screen_keyboard = [](OpenTTDWindow *parent, int32_t button) noexcept { ShowOnScreenKeyboard(static_cast<Window *>(parent), button); },
	.show_orders_window = [](OpenTTDVehicle *v) noexcept { ShowOrdersWindow(Vehicle::FromRecord(v)); },
	.show_performance_league_table = []() noexcept { ShowPerformanceLeagueTable(); },
	.show_query_string = [](OpenTTDByteSpan str, uint32_t caption, uint32_t maxsize, OpenTTDWindow *parent, uint8_t afilter, uint8_t flags) noexcept {
		ShowQueryString(RustByteSpanView(str), StringID{caption}, maxsize, static_cast<Window *>(parent), static_cast<CharSetFilter>(afilter), QueryStringFlags{flags});
	},
	.show_replace_group_vehicle_window = [](uint16_t group, uint8_t vehicle_type) noexcept { ShowReplaceGroupVehicleWindow(GroupID{group}, static_cast<VehicleType>(vehicle_type)); },
	.show_save_load_dialog = [](uint8_t abstract_filetype, uint8_t fop) noexcept { ShowSaveLoadDialog(static_cast<AbstractFileType>(abstract_filetype), static_cast<SaveLoadOperation>(fop)); },
	.show_screenshot_window = []() noexcept { ShowScreenshotWindow(); },
	.show_script_debug_window = [](uint8_t show_company, bool new_window) noexcept { ShowScriptDebugWindow(CompanyID{show_company}, new_window); },
	.show_script_league_table = [](uint8_t table) noexcept { ShowScriptLeagueTable(LeagueTableID{table}); },
	.show_select_rail_waypoint_if_needed = [](uint32_t tile, uint16_t w, uint16_t h, const StationPickerCaptures *captures, RustStationPickerCall *call) noexcept {
		ShowSelectRailWaypointIfNeeded(TileArea(TileIndex{tile}, w, h), RustStationPickerCmdProc(*captures, call));
	},
	.show_select_station_if_needed = [](uint32_t tile, uint16_t w, uint16_t h, const StationPickerCaptures *captures, RustStationPickerCall *call) noexcept {
		ShowSelectStationIfNeeded(TileArea(TileIndex{tile}, w, h), RustStationPickerCmdProc(*captures, call));
	},
	.show_small_map = []() noexcept { ShowSmallMap(); },
	.show_sprite_aligner_window = []() noexcept { ShowSpriteAlignerWindow(); },
	.show_station_view_window = [](uint16_t station) noexcept { ShowStationViewWindow(StationID{station}); },
	.show_story_book = [](uint8_t company, uint16_t page_id, bool centered) noexcept { ShowStoryBook(CompanyID{company}, StoryPageID{page_id}, centered); },
	.show_subsidies_list = []() noexcept { ShowSubsidiesList(); },
	.show_terraform_toolbar = [](OpenTTDWindow *link) noexcept { ShowTerraformToolbar(static_cast<Window *>(link)); },
	.show_town_directory = []() noexcept { ShowTownDirectory(); },
	.show_town_view_window = [](uint16_t town) noexcept { ShowTownViewWindow(TownID{town}); },
	.show_transparency_toolbar = []() noexcept { ShowTransparencyToolbar(); },
	.show_vehicle_view_window = [](OpenTTDVehicle *v) noexcept { ShowVehicleViewWindow(Vehicle::FromRecord(v)); },
	.show_waypoint_window = [](uint16_t wp) noexcept { ShowWaypointWindow(Waypoint::Get(StationID{wp})); },
	.small_map_center_on_current_pos = []() noexcept { CenterSmallMapOnCurrentPos(); },
	.start_stop_vehicle = [](OpenTTDVehicle *v, bool texteffect) noexcept { StartStopVehicle(Vehicle::FromRecord(v), texteffect); },
	.unshow_critical_error = []() noexcept { UnshowCriticalError(); },
};
[[maybe_unused]] static const bool _rust_window_openers_bound = (openttd_rust_window_openers_bind(&_rust_window_openers), true);
#include "abi-visit-OpenTTDWindowOpeners.hpp"
bool CheckAbi_window_openers() { return AbiServicesComplete(_rust_window_openers); }
