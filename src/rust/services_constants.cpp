/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services_constants.cpp Compile-time assertions checking C++ enum and constant values mirrored in Rust. */
#include "../stdafx.h"
#include "../aircraft.h"
#include "../airport.h"
#include "../base_station_base.h"
#include "../cargo_type.h"
#include "../command_type.h"
#include "../company_type.h"
#include "../currency.h"
#include "../direction_type.h"
#include "../economy_type.h"
#include "../effectvehicle_func.h"
#include "../engine_type.h"
#include "../gfx_func.h"
#include "../language.h"
#include "../linkgraph/linkgraph.h"
#include "../linkgraph/linkgraph_type.h"
#include "../newgrf.h"
#include "../newgrf_callbacks.h"
#include "../newgrf_commons.h"
#include "../newgrf_debug.h"
#include "../object_type.h"
#include "../order_type.h"
#include "../palette_func.h"
#include "../rail.h"
#include "../rail_map.h"
#include "../road.h"
#include "../road_map.h"
#include "../settings_type.h"
#include "../signs_type.h"
#include "../slope_type.h"
#include "../source_type.h"
#include "../station_map.h"
#include "../station_type.h"
#include "../strings_type.h"
#include "../tile_type.h"
#include "../timer/timer_game_calendar.h"
#include "../timer/timer_game_economy.h"
#include "../town_type.h"
#include "../train.h"
#include "../vehicle_base.h"
#include "../vehiclelist.h"
#include "../widgets/vehicle_widget.h"
#include "../table/sprites.h"
#include "../viewport_func.h"
#include "../window_gui.h"
/* The prices of clearing land in economy_type.rs. */
static_assert(PR_CLEAR_GRASS == 22 && PR_CLEAR_ROUGH == 23 && PR_CLEAR_ROCKS == 24 && PR_CLEAR_FIELDS == 25);
/* The values and layouts of widget_type.rs, window_gui.rs, window_type.rs and gfx_type.rs for widgets and windows. */
static_assert(WWT_EMPTY == 0 && WWT_PANEL == 1 && WWT_INSET == 2 && WWT_IMGBTN == 3 && WWT_IMGBTN_2 == 4 && WWT_ARROWBTN == 5 && WWT_TEXTBTN == 6 && WWT_TEXTBTN_2 == 7 && WWT_BOOLBTN == 8 && WWT_IMGTEXTBTN == 9 && WWT_LABEL == 10 && WWT_TEXT == 11);
static_assert(WWT_MATRIX == 12 && WWT_FRAME == 13 && WWT_CAPTION == 14 && WWT_DEBUGBOX == 15 && WWT_SHADEBOX == 16 && WWT_DEFSIZEBOX == 17 && WWT_STICKYBOX == 18 && WWT_RESIZEBOX == 19 && WWT_CLOSEBOX == 20 && WWT_DROPDOWN == 21 && WWT_EDITBOX == 22);
static_assert(WWT_LAST == 23 && NWID_HORIZONTAL == 24 && NWID_HORIZONTAL_LTR == 25 && NWID_VERTICAL == 26 && NWID_MATRIX == 27 && NWID_SPACER == 28 && NWID_SELECTION == 29 && NWID_LAYER == 30 && NWID_VIEWPORT == 31 && NWID_BUTTON_DROPDOWN == 32 && NWID_HSCROLLBAR == 33 && NWID_VSCROLLBAR == 34 && WWT_MASK == 0x7F && WWB_PUSHBUTTON == 1 << 7);
static_assert(WPT_ATTRIBUTE_BEGIN == 36 && WPT_RESIZE == 37 && WPT_MINSIZE == 38 && WPT_MINTEXTLINES == 39 && WPT_FILL == 40 && WPT_DATATIP == 41 && WPT_PADDING == 42 && WPT_PIPSPACE == 43 && WPT_PIPRATIO == 44);
static_assert(WPT_TEXTSTYLE == 45 && WPT_ALIGNMENT == 46 && WPT_SCROLLBAR == 47 && WPT_ASPECT == 48 && WPT_TOOLBARSIZE == 49 && WPT_ATTRIBUTE_END == 50 && WPT_FUNCTION == 51 && WPT_ENDCONTAINER == 52 && WPT_FUNCTION_RUST == 53);
static_assert(NWidgetDisplayFlag::Lowered == 0 && NWidgetDisplayFlag::Disabled == 1 && NWidgetDisplayFlag::NoTransparency == 2 && NWidgetDisplayFlag::ShadeGrey == 3 && NWidgetDisplayFlag::ShadeDimmed == 4 && NWidgetDisplayFlag::DropdownActive == 5 && NWidgetDisplayFlag::ScrollbarUp == 6 && NWidgetDisplayFlag::ScrollbarDown == 7 && NWidgetDisplayFlag::Highlight == 8 && NWidgetDisplayFlag::DropdownClosed == 9);
static_assert(AWV_DECREASE == 0 && AWV_INCREASE == 1 && AWV_LEFT == 2 && AWV_RIGHT == 3 && SBS_OFF == 0 && SBS_DOWN == 1 && TC_FROMSTRING == 0 && SPR_COMPANY_ICON == 747);
static_assert(to_underlying(FrameFlag::Transparent) == 0 && to_underlying(FrameFlag::BorderOnly) == 1 && to_underlying(FrameFlag::Lowered) == 2 && to_underlying(FrameFlag::Darkened) == 3);
static_assert(to_underlying(WindowFlag::Timeout) == 0 && to_underlying(WindowFlag::Dragging) == 1 && to_underlying(WindowFlag::DisableVpScroll) == 5 && TIMEOUT_DURATION == 7);
static_assert(to_underlying(WindowFlag::SizingRight) == 2 && to_underlying(WindowFlag::SizingLeft) == 3 && to_underlying(WindowFlag::Sticky) == 4 && to_underlying(WindowFlag::WhiteBorder) == 6 && to_underlying(WindowFlag::Highlighted) == 7);
static_assert(WDP_MANUAL == 0 && WDP_AUTO == 1 && WDP_CENTER == 2 && WDP_ALIGN_TOOLBAR == 3 && to_underlying(WindowDefaultFlag::Construction) == 0 && to_underlying(WindowDefaultFlag::NoClose) == 3 && to_underlying(WindowFlag::Centred) == 8);
static_assert(to_underlying(WindowDefaultFlag::Modal) == 1 && to_underlying(WindowDefaultFlag::NoFocus) == 2);
static_assert(SHADE_DARKER == 1 && SHADE_DARK == 2 && SHADE_NORMAL == 3 && SHADE_LIGHT == 4 && SHADE_LIGHTER == 5 && SHADE_LIGHTEST == 6);
static_assert(WC_ERRMSG == 9 && WC_QUERY_STRING == 11 && WC_CONFIRM_POPUP_QUERY == 12 && WC_DROPDOWN_MENU == 16 && WC_OSK == 17 && WC_GRF_PARAMETERS == 20 && WC_TEXTFILE == 21 && WC_NEWS_WINDOW == 31 && WC_MESSAGE_HISTORY == 35 && WC_GENERATE_LANDSCAPE == 65 && WC_NETWORK_WINDOW == 67 && WC_NETWORK_ASK_RELAY == 70);
static_assert(WC_SCEN_LAND_GEN == 64 && WC_BUY_COMPANY == 87 && WC_CUSTOM_CURRENCY == 92 && WC_CONSOLE == 95 && WC_BOOTSTRAP == 96 && WC_HIGHSCORE == 97 && WC_ENDSCREEN == 98 && WC_SAVE_PRESET == 103);
static_assert(to_underlying(NWidgetClass::Base) == 0 && to_underlying(NWidgetClass::Container) == 1 && to_underlying(NWidgetClass::Stacked) == 2 && to_underlying(NWidgetClass::Layer) == 3 && to_underlying(NWidgetClass::Horizontal) == 4 && to_underlying(NWidgetClass::HorizontalLTR) == 5 && to_underlying(NWidgetClass::Vertical) == 6 && to_underlying(NWidgetClass::Matrix) == 7 && to_underlying(NWidgetClass::Spacer) == 8 && to_underlying(NWidgetClass::Background) == 9 && to_underlying(NWidgetClass::Viewport) == 10 && to_underlying(NWidgetClass::Scrollbar) == 11 && to_underlying(NWidgetClass::Leaf) == 12);
static_assert(ST_SMALLEST == 0 && ST_RESIZE == 1 && to_underlying(AspectFlag::ResizeX) == 0 && to_underlying(AspectFlag::ResizeY) == 1);
static_assert(NWidContainerFlag::EqualSize == 0 && NWidContainerFlag::BigFirst == 1 && RWV_SHOW_BEVEL == 0);
static_assert(SZSP_VERTICAL == INT32_MAX / 2 && SZSP_HORIZONTAL == SZSP_VERTICAL + 1 && SZSP_BEGIN == SZSP_VERTICAL && INVALID_WIDGET == -1);
static_assert(Scrollbar::npos == INT32_MAX);
static_assert(WKC_SHIFT == 0x8000 && WKC_CTRL == 0x4000 && WKC_ALT == 0x2000 && WKC_META == 0x1000 && WKC_GLOBAL_HOTKEY == 0x0800 && WKC_ESC == 1 && WKC_BACKSPACE == 2 && WKC_INSERT == 3 && WKC_DELETE == 4 && WKC_PAGEUP == 5 && WKC_PAGEDOWN == 6 && WKC_END == 7 && WKC_HOME == 8);
static_assert(WKC_LEFT == 9 && WKC_UP == 10 && WKC_DOWN == 12 && WKC_RETURN == 13 && WKC_SPACE == 32 && WKC_F1 == 33 && WKC_F2 == 34 && WKC_F3 == 35 && WKC_F4 == 36 && WKC_F5 == 37 && WKC_F6 == 38 && WKC_F7 == 39 && WKC_F8 == 40);
static_assert(WKC_F9 == 41 && WKC_F10 == 42 && WKC_F11 == 43 && WKC_F12 == 44 && WKC_BACKQUOTE == 45 && WKC_PAUSE == 46 && WKC_NUM_DIV == 138 && WKC_NUM_MUL == 139 && WKC_NUM_MINUS == 140 && WKC_NUM_PLUS == 141 && WKC_NUM_ENTER == 142 && WKC_NUM_DECIMAL == 143 && WKC_SLASH == 144);
static_assert(WKC_SEMICOLON == 145 && WKC_EQUALS == 146 && WKC_L_BRACKET == 147 && WKC_BACKSLASH == 148 && WKC_R_BRACKET == 149 && WKC_SINGLEQUOTE == 150 && WKC_COMMA == 151 && WKC_PERIOD == 152 && WKC_MINUS == 153);
static_assert(ES_HANDLED == 0 && ES_NOT_HANDLED == 1 && WC_NONE == 0 && SA_CENTER == (SA_HOR_CENTER | SA_VERT_CENTER));
static_assert(SPR_WINDOW_RESIZE_RIGHT == SPR_OPENTTD_BASE + 44 && SPR_ARROW_DOWN == SPR_OPENTTD_BASE + 45 && SPR_ARROW_UP == SPR_OPENTTD_BASE + 46 && SPR_ARROW_LEFT == SPR_OPENTTD_BASE + 47 && SPR_ARROW_RIGHT == SPR_OPENTTD_BASE + 48);
static_assert(SPR_PIN_UP == SPR_OPENTTD_BASE + 51 && SPR_PIN_DOWN == SPR_OPENTTD_BASE + 52 && SPR_WINDOW_RESIZE_LEFT == SPR_OPENTTD_BASE + 149 && SPR_WINDOW_SHADE == SPR_OPENTTD_BASE + 151 && SPR_WINDOW_UNSHADE == SPR_OPENTTD_BASE + 152);
static_assert(SPR_WINDOW_DEBUG == SPR_OPENTTD_BASE + 153 && SPR_IMG_DELETE_LEFT == SPR_OPENTTD_BASE + 166 && SPR_IMG_DELETE_RIGHT == SPR_OPENTTD_BASE + 167 && SPR_WINDOW_DEFSIZE == SPR_OPENTTD_BASE + 168 && SPR_CLOSEBOX == 143);
static_assert(SPR_EXCLUSIVE_TRANSPORT == SPR_OPENTTD_BASE + 159 && SPR_TOWN_RATING_NA == SPR_OPENTTD_BASE + 162 && SPR_TOWN_RATING_APPALLING == SPR_OPENTTD_BASE + 163 && SPR_TOWN_RATING_MEDIOCRE == SPR_OPENTTD_BASE + 164 && SPR_TOWN_RATING_GOOD == SPR_OPENTTD_BASE + 165);
/** Whether the range of classes that a cast to \a Base accepts holds \a NWID exactly when \a NWID derives from it. */
template <class Base, class NWID>
static constexpr bool CLASS_RANGE_AGREES = std::is_base_of_v<Base, NWID> == (NWID::FIRST_CLASS >= Base::FIRST_CLASS && NWID::LAST_CLASS <= Base::LAST_CLASS);
template <class NWID>
static constexpr bool CLASS_RANGES_AGREE = CLASS_RANGE_AGREES<NWidgetBase, NWID> && CLASS_RANGE_AGREES<NWidgetContainer, NWID> && CLASS_RANGE_AGREES<NWidgetStacked, NWID>
	&& CLASS_RANGE_AGREES<NWidgetLayer, NWID> && CLASS_RANGE_AGREES<NWidgetPIPContainer, NWID> && CLASS_RANGE_AGREES<NWidgetHorizontal, NWID> && CLASS_RANGE_AGREES<NWidgetHorizontalLTR, NWID>
	&& CLASS_RANGE_AGREES<NWidgetVertical, NWID> && CLASS_RANGE_AGREES<NWidgetMatrix, NWID> && CLASS_RANGE_AGREES<NWidgetResizeBase, NWID> && CLASS_RANGE_AGREES<NWidgetSpacer, NWID>
	&& CLASS_RANGE_AGREES<NWidgetCore, NWID> && CLASS_RANGE_AGREES<NWidgetBackground, NWID> && CLASS_RANGE_AGREES<NWidgetViewport, NWID> && CLASS_RANGE_AGREES<NWidgetScrollbar, NWID> && CLASS_RANGE_AGREES<NWidgetLeaf, NWID>;
static_assert(CLASS_RANGES_AGREE<NWidgetStacked> && CLASS_RANGES_AGREE<NWidgetLayer> && CLASS_RANGES_AGREE<NWidgetHorizontal> && CLASS_RANGES_AGREE<NWidgetHorizontalLTR> && CLASS_RANGES_AGREE<NWidgetVertical> && CLASS_RANGES_AGREE<NWidgetMatrix>);
static_assert(CLASS_RANGES_AGREE<NWidgetSpacer> && CLASS_RANGES_AGREE<NWidgetBackground> && CLASS_RANGES_AGREE<NWidgetViewport> && CLASS_RANGES_AGREE<NWidgetScrollbar> && CLASS_RANGES_AGREE<NWidgetLeaf>);
/* The record of a window is a base without padding at its end, behind the vtable pointer of Window. */
static_assert(sizeof(OpenTTDWindow) == offsetof(OpenTTDWindow, unused) + sizeof(OpenTTDWindow::unused) && sizeof(OpenTTDWindow::unused) < alignof(OpenTTDWindow));

#ifdef WITH_FREETYPE
#include <ft2build.h>
#include FT_FREETYPE_H
#include FT_TRUETYPE_TABLES_H
#endif /* WITH_FREETYPE */
#ifdef WITH_FONTCONFIG
#include <fontconfig/fontconfig.h>
#endif /* WITH_FONTCONFIG */
#ifdef WITH_HARFBUZZ
#include <hb.h>
#endif /* WITH_HARFBUZZ */
#ifdef WITH_ALLEGRO
#include <allegro.h>
#endif /* WITH_ALLEGRO */
#ifdef WITH_SDL2
#include <SDL.h>
#endif /* WITH_SDL2 */
#ifdef WITH_ICU_I18N
#include <unicode/ubidi.h>
#include <unicode/ubrk.h>
#include <unicode/uscript.h>
#endif /* WITH_ICU_I18N */
#if defined(_WIN32) && !defined(DEDICATED)
#include <objbase.h>
#include <mmsystem.h>
#include <dmksctrl.h>
#include <dmusicc.h>
#endif /* defined(_WIN32) && !defined(DEDICATED) */
#include "../table/sprites.h"
#include "../safeguards.h"

static_assert(CBID_VEHICLE_VISUAL_EFFECT == 16);

static_assert(TILE_HEIGHT == 8 && TILE_SIZE == 16 && TILE_PIXELS == 32 && MAX_BUILDING_PIXELS == 200);
static_assert(SPR_SELECT_TILE == 752 && SPR_DOT == 774 && SPR_HALFTILE_SELECTION_FLAT == SPR_OPENTTD_BASE && SPR_HALFTILE_SELECTION_DOWN == SPR_OPENTTD_BASE + 4 && SPR_HALFTILE_SELECTION_UP == SPR_OPENTTD_BASE + 8);
static_assert(PALETTE_TILE_RED_PULSATING == 771 && PALETTE_SEL_TILE_RED == 772 && PALETTE_SEL_TILE_BLUE == 773 && SPRITE_MASK == MAX_SPRITES - 1);

static_assert(S8BPP_NONE == 0 && S8BPP_HARDWARE == 2);
static_assert(TC_INVALID == 0xFF && TC_IS_PALETTE_COLOUR == 0x100 && TC_NO_SHADE == 0x200 && TC_FORCED == 0x400);
static_assert(FILLRECT_CHECKER == 1 && FILLRECT_RECOLOUR == 2);
static_assert(SA_LEFT == 0 && SA_HOR_CENTER == 1 && SA_RIGHT == 2 && SA_HOR_MASK == 3 && SA_TOP == 0 && SA_VERT_CENTER == 4 && SA_BOTTOM == 8 && SA_VERT_MASK == 12 && SA_FORCE == 16);
static_assert(SPM_NONE == 0 && SPM_WAIT_CLICK == 1 && SPM_REDRAW == 2);
static_assert(MIN_INTERFACE_SCALE == 100 && MAX_INTERFACE_SCALE == 500);
static_assert(SPR_CURSOR_MOUSE == 0 && SPR_CURSOR_ZZZ == 1);
static_assert(PALETTE_CRASH == 804 && PALETTE_ALL_BLACK == SPR_PALETTE_BASE && PALETTE_TEXT_RECOLOUR == 31 && PALETTE_WIDTH == 24);
static_assert(PC_WHITE.p == 15);
/* Values of the shared Rust header modules (tile_type.rs, slope_func.rs and the like). */
static_assert(MP_CLEAR == 0 && MP_RAILWAY == 1 && MP_ROAD == 2 && MP_HOUSE == 3 && MP_TREES == 4 && MP_STATION == 5 && MP_WATER == 6 && MP_VOID == 7 && MP_INDUSTRY == 8 && MP_TUNNELBRIDGE == 9 && MP_OBJECT == 10);
static_assert(INVALID_TILE.base() == UINT32_MAX && TILE_HEIGHT_STEP == 50 && CALLBACK_FAILED == 0xFFFF && INVALID_STRING_ID == 0xFFFF && SPECSTR_TOWNNAME_START == 0x20C0 && BUILTIN_TOWNNAME_GENERATOR_COUNT == 21 && SPECSTR_COMPANY_NAME_START == 0x70EA && SPECSTR_ANDCO_NAME == 0x70E6 && SPECSTR_PRESIDENT_NAME == 0x70E7 && MAX_LANG == 0x7F);
static_assert(CURRENCY_GBP == 0 && CURRENCY_USD == 1 && CURRENCY_EUR == 2 && CURRENCY_JPY == 3 && CURRENCY_ATS == 4 && CURRENCY_BEF == 5 && CURRENCY_CHF == 6 && CURRENCY_DEM == 8 && CURRENCY_DKK == 9 && CURRENCY_ESP == 10 && CURRENCY_FIM == 11 && CURRENCY_FRF == 12 && CURRENCY_GRD == 13 && CURRENCY_HUF == 14 && CURRENCY_ITL == 16 && CURRENCY_NLG == 17 && CURRENCY_PLN == 19 && CURRENCY_RUR == 21 && CURRENCY_SEK == 23 && CURRENCY_END == 46);
static_assert(MAX_NUM_GENDERS == 8 && MAX_NUM_CASES == 16);
static_assert(SLOPE_FLAT == 0 && SLOPE_W == 1 && SLOPE_S == 2 && SLOPE_E == 4 && SLOPE_N == 8 && SLOPE_STEEP == 0x10 && SLOPE_HALFTILE == 0x20 && SLOPE_HALFTILE_MASK == 0xE0);
static_assert(DIR_END == 8 && AXIS_Y == 1 && DIAGDIR_BEGIN == 0 && DIAGDIR_END == 4 && DIAGDIR_NE == 0 && DIAGDIR_SE == 1 && DIAGDIR_SW == 2 && DIAGDIR_NW == 3 && INVALID_DIAGDIR == 0xFF);
static_assert(DIR_N == 0 && DIR_NE == 1 && DIR_E == 2 && DIR_SE == 3 && DIR_S == 4 && DIR_SW == 5 && DIR_W == 6 && DIR_NW == 7);
static_assert(OWNER_TOWN.base() == 0x0F && OWNER_NONE.base() == 0x10 && OWNER_WATER.base() == 0x11 && OWNER_DEITY.base() == 0x12 && INVALID_OWNER.base() == 0xFF);
static_assert(to_underlying(DoCommandFlag::Execute) == 0 && to_underlying(DoCommandFlag::Auto) == 1 && to_underlying(DoCommandFlag::QueryCost) == 2 && to_underlying(DoCommandFlag::NoWater) == 3);
static_assert(to_underlying(DoCommandFlag::NoTestTownRating) == 4 && to_underlying(DoCommandFlag::Bankrupt) == 5 && to_underlying(DoCommandFlag::NoModifyTownRating) == 9 && to_underlying(DoCommandFlag::ForceClearTile) == 10);
static_assert(std::is_same_v<DoCommandFlags::BaseType, uint16_t>);
static_assert(INVALID_RAILTYPES.base() == UINT64_MAX && INVALID_RAILTYPE == 255);
static_assert(GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET == 4);
static_assert(NEW_STATION.base() == 0xFFFD && StationID::Invalid().base() == 0xFFFF);
static_assert(to_underlying(StationType::RailWaypoint) == 7 && to_underlying(StationType::RoadWaypoint) == 8 && to_underlying(StationType::Buoy) == 6);
static_assert(StationFacilities(StationFacility::Train).base() == 1 && StationFacilities(StationFacility::TruckStop).base() == 2 && StationFacilities(StationFacility::BusStop).base() == 4 && StationFacilities(StationFacility::Dock).base() == 16);
static_assert(MAX_LENGTH_STATION_NAME_CHARS == 32 && MAX_LENGTH_SIGN_NAME_CHARS == 32 && StationRect::ADD_TEST == 0 && StationRect::ADD_TRY == 1 && StationRect::ADD_FORCE == 2);
static_assert(CA_BUS == 3 && CA_TRUCK == 3 && CA_TRAIN == 4 && CA_DOCK == 5 && CA_UNMODIFIED == 4);
static_assert(to_underlying(RailTileType::Normal) == 0 && TRACK_BIT_X == 1 && TRACK_BIT_Y == 2 && AXIS_END == 2);
static_assert(ROAD_X == 10 && ROAD_Y == 5);
static_assert(AXIS_X == 0 && AXIS_Y == 1 && INVALID_AXIS == 0xFF);
static_assert(PR_TERRAFORM == 21 && PR_CLEAR_CANAL == 61 && PR_CLEAR_TREES == 26);
static_assert(to_underlying(DoCommandFlag::AutoReplace) == 6 && to_underlying(DoCommandFlag::NoCargoCapacityCheck) == 7);
static_assert(to_underlying(DoCommandFlag::AllTiles) == 8 && CMD_COMPANY_CTRL == 90 && CMD_END == 145 && std::is_same_v<CommandFlags::BaseType, uint16_t>);
static_assert(to_underlying(CommandFlag::Server) == 0 && to_underlying(CommandFlag::Spectator) == 1 && to_underlying(CommandFlag::NoTest) == 5 && to_underlying(CommandFlag::Deity) == 8 && to_underlying(CommandFlag::NoEst) == 10);
static_assert(to_underlying(CommandType::ServerSetting) == 7 && to_underlying(CommandType::End) == 9);
static_assert(to_underlying(CommandPauseLevel::NoActions) == 0 && to_underlying(CommandPauseLevel::NoConstruction) == 1 && to_underlying(CommandPauseLevel::NoLandscaping) == 2 && to_underlying(CommandPauseLevel::AllActions) == 3);
static_assert(AIR_HELICOPTER == 0 && AIR_AIRCRAFT == 2 && AIR_CTOL == 1 && HANGAR == 1);
static_assert(AIR_HELI == 0 && EC_DIESEL == 1 && EC_ELECTRIC == 2 && EC_MAGLEV == 4);
static_assert(RAILVEH_SINGLEHEAD == 0 && RAILVEH_MULTIHEAD == 1 && RAILVEH_WAGON == 2);
static_assert(RAILTYPE_LABEL_RAIL == 0x5241494c && RAILTYPE_LABEL_ELECTRIC == 0x454c524c && RAILTYPE_LABEL_MONO == 0x4d4f4e4f && RAILTYPE_LABEL_MAGLEV == 0x4d474c56);
static_assert(to_underlying(EngineMiscFlag::Uses2CC) == 1);
static_assert(OT_NOTHING == 0 && OT_GOTO_STATION == 1 && OT_GOTO_DEPOT == 2 && OT_LOADING == 3 && OT_LEAVESTATION == 4 && OT_DUMMY == 5 && OT_GOTO_WAYPOINT == 6 && OT_CONDITIONAL == 7 && OT_IMPLICIT == 8 && CO_SHARE == 0 && CO_COPY == 1 && CO_UNSHARE == 2);
static_assert(INVALID_VEH_ORDER_ID == 0xFF && to_underlying(OrderLoadType::NoLoad) == 4 && to_underlying(OrderUnloadType::Unload) == 1 && to_underlying(OrderUnloadType::Transfer) == 2 && to_underlying(OrderUnloadType::NoUnload) == 4);
static_assert(to_underlying(StationType::Truck) == 2 && to_underlying(StationType::Bus) == 3);
static_assert(to_underlying(StationType::Rail) == 0 && to_underlying(StationType::Airport) == 1 && to_underlying(StationType::Oilrig) == 4 && to_underlying(StationType::Dock) == 5);
static_assert(CARGO_NO_REFIT == 0xFE && static_cast<uint8_t>(OrderDepotTypeFlag::Service) == 0 && static_cast<uint8_t>(OrderNonStopFlag::NoIntermediate) == 0);
static_assert(CARGO_AUTO_REFIT == 0xFD && StationID::Invalid().base() == 0xFFFF);
static_assert(EconomyTime::INVALID_DATE.base() == -1 && INVALID_NODE == UINT16_MAX && LinkGraphID::Invalid().base() == UINT16_MAX);
static_assert(EdgeUpdateModes{EdgeUpdateMode::Increase}.base() == 1 && EdgeUpdateModes{EdgeUpdateMode::Refresh}.base() == 2 && EdgeUpdateModes{EdgeUpdateMode::Restricted}.base() == 4 && EdgeUpdateModes{EdgeUpdateMode::Unrestricted}.base() == 8);
static_assert(VL_STANDARD == 0 && VL_SHARED_ORDERS == 1 && VL_STATION_LIST == 2 && VL_DEPOT_LIST == 3 && VL_GROUP_LIST == 4);
static_assert(GVSF_FRONT == 0 && GVSF_ARTICULATED_PART == 1 && GVSF_WAGON == 2 && GVSF_ENGINE == 3 && GVSF_FREE_WAGON == 4 && GVSF_MULTIHEADED == 5);
static_assert(PR_BUILD_SIGNALS == 3 && PR_BUILD_DEPOT_TRAIN == 5 && PR_CLEAR_ROUGH == 23 && PR_CLEAR_SIGNALS == 28 && PR_CLEAR_DEPOT_TRAIN == 30 && PR_CLEAR_WATER == 34 && PR_TOWN_ACTION == 56 && PR_BUILD_FOUNDATION == 57);
static_assert(to_underlying(SourceType::Town) == 1 && to_underlying(SourceType::Headquarters) == 2);
static_assert(AT_OILRIG == 9 && OBJECT_STATUE == 2 && EXPENSES_CONSTRUCTION == 0 && EXPENSES_OTHER == 12 && COMPANY_SPECTATOR.base() == 0xFF && MP_INDUSTRY == 8 && MP_OBJECT == 10);
static_assert(RATING_MINIMUM == -1000 && RATING_MAXIMUM == 1000);

/* Action 3's handlers pass these bounds and keys to the slots below as integers. */
static_assert(CF_END == 9 && RTSG_END == 13 && ROTSG_END == 12 && GSF_DEFAULT == 22);
static_assert(GSF_ORIGINAL_STRINGS == 0x48 && static_cast<uint8_t>(StandardSpriteGroup::Default) == 0 && static_cast<uint8_t>(StandardSpriteGroup::Purchase) == 1);

static_assert(EV_BULLDOZER == 8);
static_assert(EV_END == 12);
static_assert(to_underlying(VehicleCallbackMask::VisualEffect) == 0);
static_assert(CalendarTime::MAX_DATE.base() == 1826212865 && CalendarTime::DAYS_IN_YEAR == 365);
static_assert(RAILTYPE_END == 64 && ROADTYPE_END == 63);
static_assert(GSF_AIRPORTS == 0x0D && GSF_TRAMTYPES == 0x13);
static_assert(MAX_CATCHMENT == 10 && CalendarTime::MAX_YEAR.base() == 5000000);

/* The styles, methods and modes of placing, and its cursors. */
static_assert(HT_SPECIAL == 0x030 && HT_DRAG == 0x040 && HT_VEHICLE == 0x100 && HT_DIAGONAL == 0x200);
static_assert(VPM_X_OR_Y == 0 && VPM_FIX_X == 1 && VPM_FIX_Y == 2 && VPM_X_AND_Y == 3 && VPM_X_AND_Y_LIMITED == 4 && VPM_FIX_HORIZONTAL == 5 && VPM_FIX_VERTICAL == 6 && VPM_X_LIMITED == 7 && VPM_Y_LIMITED == 8 && VPM_RAILDIRS == 0x40 && VPM_SIGNALDIRS == 0x80);
static_assert(ZOOM_IN == 0 && ZOOM_OUT == 1 && ZOOM_NONE == 2 && TCC_RIGHT_CLICK == 0 && TCC_HOVER == 1 && TCC_EXIT_VIEWPORT == 3);
static_assert(VSM_VIEWPORT_RMB_FIXED == 0 && VSM_MAP_RMB_FIXED == 1 && VSM_MAP_RMB == 2 && VSM_MAP_LMB == 3 && SWS_ZOOM_MAP == 0 && SWS_SCROLL_MAP == 1 && SWS_OFF == 2 && RCC_NO == 0 && RCC_YES == 1 && RCC_YES_EXCEPT_STICKY == 2);
static_assert(WSM_NONE == 0 && WSM_DRAGDROP == 1 && WSM_SIZING == 2 && WSM_PRESIZE == 3 && WSM_DRAGGING == 4);
static_assert(WC_MAIN_WINDOW == 0 && WC_TOOLTIPS == 10 && WC_INVALID == 0xFFFF && WID_VV_LOCATION == 4);
static_assert(SPR_CURSOR_DEMOLISH_FIRST == 704 && SPR_CURSOR_DEMOLISH_1 == 705 && SPR_CURSOR_DEMOLISH_2 == 706 && SPR_CURSOR_DEMOLISH_LAST == 707);
static_assert(SPR_CURSOR_LOWERLAND_FIRST == 699 && SPR_CURSOR_LOWERLAND_1 == 700 && SPR_CURSOR_LOWERLAND_LAST == 701 && SPR_CURSOR_RAISELAND_FIRST == 696 && SPR_CURSOR_RAISELAND_1 == 697 && SPR_CURSOR_RAISELAND_LAST == 698);
static_assert(SPR_CURSOR_PICKSTATION_FIRST == 716 && SPR_CURSOR_PICKSTATION_1 == 717 && SPR_CURSOR_PICKSTATION_LAST == 718 && SPR_CURSOR_BUILDSIGNALS_FIRST == 1292 && SPR_CURSOR_BUILDSIGNALS_LAST == 1293 && ANIMCURSOR_FLAG == 1U << 31);

static_assert(PR_BUILD_INDUSTRY == 48 && PR_CLEAR_INDUSTRY == 49 && PR_BUILD_INDUSTRY_RAW == 58);

#ifdef WITH_FREETYPE
/* The library's values and records of freetype.rs. */
static_assert(FT_Err_Ok == 0 && FT_Err_Cannot_Open_Resource == 0x01 && FT_Err_Invalid_CharMap_Handle == 0x26);
static_assert(FT_ENCODING_UNICODE == 0x756E6963 && ft_sfnt_head == 0 && FT_PIXEL_MODE_GRAY == 2);
static_assert(FT_RENDER_MODE_NORMAL == 0 && FT_RENDER_MODE_MONO == 2 && FT_LOAD_TARGET_NORMAL == 0 && FT_LOAD_TARGET_MONO == 0x20000);
#	if defined(__linux__) && defined(__LP64__)
static_assert(sizeof(FT_Bitmap_Size) == 32 && offsetof(FT_Bitmap_Size, height) == 0);
static_assert(offsetof(FT_CharMapRec, platform_id) == 12 && offsetof(FT_CharMapRec, encoding_id) == 14);
static_assert(offsetof(FT_Bitmap, rows) == 0 && offsetof(FT_Bitmap, width) == 4 && offsetof(FT_Bitmap, pitch) == 8 && offsetof(FT_Bitmap, buffer) == 16 && offsetof(FT_Bitmap, pixel_mode) == 26);
static_assert(offsetof(FT_GlyphSlotRec, advance) == 128 && offsetof(FT_GlyphSlotRec, bitmap) == 152 && offsetof(FT_GlyphSlotRec, bitmap_left) == 192 && offsetof(FT_GlyphSlotRec, bitmap_top) == 196);
static_assert(offsetof(FT_SizeRec, metrics) + offsetof(FT_Size_Metrics, ascender) == 48 && offsetof(FT_SizeRec, metrics) + offsetof(FT_Size_Metrics, descender) == 56);
static_assert(offsetof(FT_FaceRec, family_name) == 40 && offsetof(FT_FaceRec, style_name) == 48 && offsetof(FT_FaceRec, num_fixed_sizes) == 56 && offsetof(FT_FaceRec, available_sizes) == 64);
static_assert(offsetof(FT_FaceRec, num_charmaps) == 72 && offsetof(FT_FaceRec, charmaps) == 80 && offsetof(FT_FaceRec, glyph) == 152 && offsetof(FT_FaceRec, size) == 160);
static_assert(offsetof(TT_Header, Lowest_Rec_PPEM) == 82);
#	endif
#endif /* WITH_FREETYPE */

#ifdef WITH_FONTCONFIG
/* The library's values and records of fontconfig.rs. */
static_assert(std::string_view(FC_FAMILY) == "family" && std::string_view(FC_STYLE) == "style" && std::string_view(FC_SLANT) == "slant" && std::string_view(FC_WEIGHT) == "weight");
static_assert(std::string_view(FC_SPACING) == "spacing" && std::string_view(FC_FILE) == "file" && std::string_view(FC_INDEX) == "index");
static_assert(FC_WEIGHT_NORMAL == 80 && FC_WEIGHT_MEDIUM == 100 && FC_DUAL == 90 && FC_MONO == 100);
static_assert(FcResultMatch == 0 && FcMatchPattern == 0 && std::is_same_v<FcBool, int>);
#	if defined(__linux__) && defined(__LP64__)
static_assert(offsetof(FcFontSet, nfont) == 0 && offsetof(FcFontSet, fonts) == 8);
#	endif
#endif /* WITH_FONTCONFIG */

#ifdef WITH_SDL2
/* The library's values and records of sdl2.rs. */
static_assert(SDL_INIT_AUDIO == 0x10 && SDL_INIT_VIDEO == 0x20 && SDL_INIT_EVERYTHING == 0xF231 && AUDIO_S16SYS == (std::endian::native == std::endian::little ? 0x8010 : 0x9010) && SDL_AUDIO_ALLOW_FREQUENCY_CHANGE == 1);
static_assert(SDL_FALSE == 0 && SDL_TRUE == 1 && SDL_WINDOW_FULLSCREEN == 0x1 && SDL_WINDOW_OPENGL == 0x2 && SDL_WINDOW_SHOWN == 0x4 && SDL_WINDOW_RESIZABLE == 0x20 && SDL_WINDOWPOS_UNDEFINED == 0x1FFF0000);
static_assert(SDL_QUIT == 0x100 && SDL_WINDOWEVENT == 0x200 && SDL_KEYDOWN == 0x300 && SDL_TEXTINPUT == 0x303 && SDL_MOUSEMOTION == 0x400 && SDL_MOUSEBUTTONDOWN == 0x401 && SDL_MOUSEBUTTONUP == 0x402 && SDL_MOUSEWHEEL == 0x403);
static_assert(SDL_WINDOWEVENT_EXPOSED == 3 && SDL_WINDOWEVENT_SIZE_CHANGED == 6 && SDL_WINDOWEVENT_ENTER == 10 && SDL_WINDOWEVENT_LEAVE == 11 && SDL_GETEVENT == 2 && SDL_BUTTON_LEFT == 1 && SDL_BUTTON_RIGHT == 3);
static_assert(KMOD_SHIFT == 0x0003 && KMOD_CTRL == 0x00C0 && KMOD_ALT == 0x0300 && KMOD_GUI == 0x0C00);
static_assert(SDL_SCANCODE_TAB == 43 && SDL_SCANCODE_GRAVE == 53 && SDL_SCANCODE_RIGHT == 79 && SDL_SCANCODE_LEFT == 80 && SDL_SCANCODE_DOWN == 81 && SDL_SCANCODE_UP == 82);
static_assert(SDLK_RETURN == 0x0D && SDLK_ESCAPE == 0x1B && SDLK_BACKSPACE == 0x08 && SDLK_TAB == 0x09 && SDLK_SPACE == 0x20 && SDLK_QUOTE == 0x27 && SDLK_COMMA == 0x2C && SDLK_MINUS == 0x2D && SDLK_PERIOD == 0x2E && SDLK_SLASH == 0x2F);
static_assert(SDLK_0 == 0x30 && SDLK_9 == 0x39 && SDLK_SEMICOLON == 0x3B && SDLK_EQUALS == 0x3D && SDLK_LEFTBRACKET == 0x5B && SDLK_BACKSLASH == 0x5C && SDLK_RIGHTBRACKET == 0x5D && SDLK_a == 0x61 && SDLK_f == 0x66 && SDLK_z == 0x7A && SDLK_DELETE == 0x7F);
static_assert(SDLK_F1 == 0x4000003A && SDLK_F12 == 0x40000045 && SDLK_PAUSE == 0x40000048 && SDLK_INSERT == 0x40000049 && SDLK_HOME == 0x4000004A && SDLK_PAGEUP == 0x4000004B && SDLK_END == 0x4000004D && SDLK_PAGEDOWN == 0x4000004E && SDLK_RIGHT == 0x4000004F && SDLK_LEFT == 0x40000050 && SDLK_DOWN == 0x40000051 && SDLK_UP == 0x40000052);
static_assert(SDLK_KP_DIVIDE == 0x40000054 && SDLK_KP_MULTIPLY == 0x40000055 && SDLK_KP_MINUS == 0x40000056 && SDLK_KP_PLUS == 0x40000057 && SDLK_KP_ENTER == 0x40000058 && SDLK_KP_1 == 0x40000059 && SDLK_KP_2 == 0x4000005A && SDLK_KP_3 == 0x4000005B && SDLK_KP_4 == 0x4000005C && SDLK_KP_5 == 0x4000005D && SDLK_KP_6 == 0x4000005E && SDLK_KP_7 == 0x4000005F && SDLK_KP_8 == 0x40000060 && SDLK_KP_9 == 0x40000061 && SDLK_KP_0 == 0x40000062 && SDLK_KP_PERIOD == 0x40000063);
static_assert(SDL_GL_RED_SIZE == 0 && SDL_GL_GREEN_SIZE == 1 && SDL_GL_BLUE_SIZE == 2 && SDL_GL_DEPTH_SIZE == 6 && SDL_GL_ACCELERATED_VISUAL == 15 && SDL_GL_CONTEXT_FLAGS == 20 && SDL_GL_CONTEXT_PROFILE_MASK == 21 && SDL_GL_CONTEXT_PROFILE_CORE == 0x1 && SDL_GL_CONTEXT_DEBUG_FLAG == 0x1);
#	ifdef SDL_HINT_APP_NAME
static_assert(std::string_view(SDL_HINT_APP_NAME) == "SDL_APP_NAME");
#	endif
#	ifdef SDL_HINT_MOUSE_AUTO_CAPTURE
static_assert(std::string_view(SDL_HINT_MOUSE_AUTO_CAPTURE) == "SDL_MOUSE_AUTO_CAPTURE");
#	endif
static_assert(sizeof(SDL_Color) == 4 && alignof(SDL_Color) == 1 && offsetof(SDL_Color, r) == 0 && offsetof(SDL_Color, g) == 1 && offsetof(SDL_Color, b) == 2 && offsetof(SDL_Color, a) == 3);
static_assert(sizeof(SDL_Rect) == 16 && alignof(SDL_Rect) == 4 && offsetof(SDL_Rect, x) == 0 && offsetof(SDL_Rect, y) == 4 && offsetof(SDL_Rect, w) == 8 && offsetof(SDL_Rect, h) == 12);
static_assert(sizeof(SDL_Event) == 56 && alignof(SDL_Event) == alignof(void *));
static_assert(offsetof(SDL_WindowEvent, event) == 12 && offsetof(SDL_WindowEvent, data1) == 16 && offsetof(SDL_WindowEvent, data2) == 20);
static_assert(offsetof(SDL_KeyboardEvent, repeat) == 13 && offsetof(SDL_KeyboardEvent, keysym) == 16);
static_assert(offsetof(SDL_Keysym, scancode) == 0 && offsetof(SDL_Keysym, sym) == 4 && offsetof(SDL_Keysym, mod) == 8);
static_assert(offsetof(SDL_TextInputEvent, text) == 12 && sizeof(SDL_TextInputEvent::text) == 32);
static_assert(offsetof(SDL_MouseMotionEvent, x) == 20 && offsetof(SDL_MouseMotionEvent, y) == 24);
static_assert(offsetof(SDL_MouseButtonEvent, button) == 16);
static_assert(offsetof(SDL_MouseWheelEvent, x) == 16 && offsetof(SDL_MouseWheelEvent, y) == 20);
#	if SDL_VERSION_ATLEAST(2, 18, 0)
static_assert(offsetof(SDL_MouseWheelEvent, preciseX) == 28 && offsetof(SDL_MouseWheelEvent, preciseY) == 32);
#	endif
#	if UINTPTR_MAX == UINT64_MAX
static_assert(sizeof(SDL_AudioSpec) == 32 && alignof(SDL_AudioSpec) == 8 && offsetof(SDL_AudioSpec, freq) == 0 && offsetof(SDL_AudioSpec, format) == 4 && offsetof(SDL_AudioSpec, channels) == 6 && offsetof(SDL_AudioSpec, samples) == 8);
static_assert(offsetof(SDL_AudioSpec, size) == 12 && offsetof(SDL_AudioSpec, callback) == 16 && offsetof(SDL_AudioSpec, userdata) == 24);
static_assert(sizeof(SDL_DisplayMode) == 24 && alignof(SDL_DisplayMode) == 8 && offsetof(SDL_DisplayMode, format) == 0 && offsetof(SDL_DisplayMode, w) == 4 && offsetof(SDL_DisplayMode, h) == 8 && offsetof(SDL_DisplayMode, refresh_rate) == 12 && offsetof(SDL_DisplayMode, driverdata) == 16);
static_assert(offsetof(SDL_Surface, format) == 8 && offsetof(SDL_Surface, w) == 16 && offsetof(SDL_Surface, h) == 20 && offsetof(SDL_Surface, pitch) == 24 && offsetof(SDL_Surface, pixels) == 32);
#	elif UINTPTR_MAX == UINT32_MAX
static_assert(sizeof(SDL_AudioSpec) == 24 && alignof(SDL_AudioSpec) == 4 && offsetof(SDL_AudioSpec, freq) == 0 && offsetof(SDL_AudioSpec, format) == 4 && offsetof(SDL_AudioSpec, channels) == 6 && offsetof(SDL_AudioSpec, samples) == 8);
static_assert(offsetof(SDL_AudioSpec, size) == 12 && offsetof(SDL_AudioSpec, callback) == 16 && offsetof(SDL_AudioSpec, userdata) == 20);
static_assert(sizeof(SDL_DisplayMode) == 20 && alignof(SDL_DisplayMode) == 4 && offsetof(SDL_DisplayMode, format) == 0 && offsetof(SDL_DisplayMode, w) == 4 && offsetof(SDL_DisplayMode, h) == 8 && offsetof(SDL_DisplayMode, refresh_rate) == 12 && offsetof(SDL_DisplayMode, driverdata) == 16);
static_assert(offsetof(SDL_Surface, format) == 4 && offsetof(SDL_Surface, w) == 8 && offsetof(SDL_Surface, h) == 12 && offsetof(SDL_Surface, pitch) == 16 && offsetof(SDL_Surface, pixels) == 20);
#	endif
#endif /* WITH_SDL2 */

#ifdef WITH_ALLEGRO
/* The library's values, variables, and layouts of allegro.rs, allegro_s.rs, and allegro_v.rs. */
static_assert(SYSTEM_AUTODETECT == 0 && DIGI_AUTODETECT == -1 && DIGI_NONE == 0 && MIDI_AUTODETECT == -1);
static_assert(ALLEGRO_ERROR_SIZE == 256 && std::is_same_v<decltype(allegro_error), char[]> && std::is_same_v<decltype(digi_card), int>);
static_assert(GFX_AUTODETECT_FULLSCREEN == 1 && GFX_AUTODETECT_WINDOWED == 2);
static_assert(MOUSE_CURSOR_NONE == 0 && MOUSE_CURSOR_ARROW == 2);
static_assert(KB_SHIFT_FLAG == 0x0001 && KB_CTRL_FLAG == 0x0002 && KB_ALT_FLAG == 0x0004 && KEY_MAX == 127);
static_assert(KEY_A == 1 && KEY_F == 6 && KEY_Z == 26 && KEY_0 == 27 && KEY_9 == 36 && KEY_0_PAD == 37 && KEY_9_PAD == 46);
static_assert(KEY_F1 == 47 && KEY_F12 == 58 && KEY_ESC == 59 && KEY_TILDE == 60 && KEY_MINUS == 61 && KEY_EQUALS == 62);
static_assert(KEY_BACKSPACE == 63 && KEY_TAB == 64 && KEY_OPENBRACE == 65 && KEY_CLOSEBRACE == 66 && KEY_ENTER == 67);
static_assert(KEY_QUOTE == 69 && KEY_BACKSLASH == 70 && KEY_COMMA == 72 && KEY_STOP == 73 && KEY_SLASH == 74 && KEY_SPACE == 75);
static_assert(KEY_INSERT == 76 && KEY_DEL == 77 && KEY_HOME == 78 && KEY_END == 79 && KEY_PGUP == 80 && KEY_PGDN == 81);
static_assert(KEY_LEFT == 82 && KEY_RIGHT == 83 && KEY_UP == 84 && KEY_DOWN == 85 && KEY_SLASH_PAD == 86 && KEY_ASTERISK == 87);
static_assert(KEY_MINUS_PAD == 88 && KEY_PLUS_PAD == 89 && KEY_DEL_PAD == 90 && KEY_ENTER_PAD == 91 && KEY_PAUSE == 93 && KEY_SEMICOLON == 105);
static_assert(std::is_same_v<decltype(mouse_x), volatile int> && std::is_same_v<decltype(mouse_y), volatile int>);
static_assert(std::is_same_v<decltype(mouse_z), volatile int> && std::is_same_v<decltype(mouse_b), volatile int>);
static_assert(std::is_same_v<decltype(key_shifts), volatile int> && std::is_same_v<decltype(screen), BITMAP *> && std::is_same_v<decltype(gfx_driver), GFX_DRIVER *>);
static_assert(sizeof(RGB) == 4 && offsetof(RGB, r) == 0 && offsetof(RGB, g) == 1 && offsetof(RGB, b) == 2 && offsetof(RGB, filler) == 3);
static_assert(offsetof(GFX_DRIVER, id) == 0);
static_assert(sizeof(GFX_MODE) == 12 && offsetof(GFX_MODE, width) == 0 && offsetof(GFX_MODE, height) == 4 && offsetof(GFX_MODE, bpp) == 8);
static_assert(offsetof(BITMAP, w) == 0 && offsetof(BITMAP, h) == 4 && offsetof(BITMAP, cl) == 12 && offsetof(BITMAP, cr) == 16 && offsetof(BITMAP, ct) == 20 && offsetof(BITMAP, cb) == 24);
#	if UINTPTR_MAX == UINT64_MAX
static_assert(sizeof(GFX_MODE_LIST) == 16 && offsetof(GFX_MODE_LIST, mode) == 8 && offsetof(BITMAP, line) == 96);
#	elif UINTPTR_MAX == UINT32_MAX
static_assert(sizeof(GFX_MODE_LIST) == 8 && offsetof(GFX_MODE_LIST, mode) == 4 && offsetof(BITMAP, line) == 64);
#	endif
#endif /* WITH_ALLEGRO */

#ifdef WITH_HARFBUZZ
/* The library's values and records of harfbuzz.rs. */
static_assert(HB_DIRECTION_LTR == 4 && HB_DIRECTION_RTL == 5 && HB_BUFFER_CLUSTER_LEVEL_MONOTONE_GRAPHEMES == 0);
static_assert(sizeof(hb_direction_t) == 4 && sizeof(hb_script_t) == 4 && sizeof(hb_buffer_cluster_level_t) == 4);
static_assert(sizeof(hb_glyph_info_t) == 20 && offsetof(hb_glyph_info_t, codepoint) == 0 && offsetof(hb_glyph_info_t, cluster) == 8);
static_assert(sizeof(hb_glyph_position_t) == 20 && offsetof(hb_glyph_position_t, x_advance) == 0 && offsetof(hb_glyph_position_t, x_offset) == 8 && offsetof(hb_glyph_position_t, y_offset) == 12);
#endif /* WITH_HARFBUZZ */

#ifdef WITH_ICU_I18N
/* The library's values for the text layout, of icu.rs and scriptrun.rs. */
static_assert(UBRK_LINE == 2 && UBIDI_LTR == 0 && UBIDI_RTL == 1 && std::is_same_v<UBiDiLevel, uint8_t>);
static_assert(USCRIPT_COMMON == 0 && USCRIPT_INHERITED == 1 && sizeof(UScriptCode) == 4);
#endif /* WITH_ICU_I18N */

#if defined(_WIN32) && !defined(DEDICATED)
/* WinMM, DirectMusic, and DLS values and layouts of win32_m.rs, dmusic.rs, and dmusic/dls.rs. */
static_assert(MIDI_MAPPER == UINT32_MAX && CLSCTX_INPROC == (CLSCTX_INPROC_SERVER | CLSCTX_INPROC_HANDLER));
static_assert(DMUS_PC_OUTPUTCLASS == 1 && DMUS_PC_DLS == 0x1 && DMUS_PC_GMINHARDWARE == 0x10 && DMUS_PC_DLS2 == 0x200 && DMUS_PORTPARAMS_CHANNELGROUPS == 2 && DMUS_MAX_DESCRIPTION == 128);
static_assert(DMUS_DOWNLOADINFO_WAVE == 2 && DMUS_DOWNLOADINFO_INSTRUMENT2 == 3 && F_INSTRUMENT_DRUMS == 0x80000000U && DMUS_MIN_DATA_SIZE == 4);
static_assert(FOURCC_RIFF == mmioFOURCC('R', 'I', 'F', 'F') && FOURCC_LIST == mmioFOURCC('L', 'I', 'S', 'T') && FOURCC_DLS == mmioFOURCC('D', 'L', 'S', ' ') && FOURCC_COLH == mmioFOURCC('c', 'o', 'l', 'h') && FOURCC_LINS == mmioFOURCC('l', 'i', 'n', 's') && FOURCC_INS == mmioFOURCC('i', 'n', 's', ' ') && FOURCC_INSH == mmioFOURCC('i', 'n', 's', 'h') && FOURCC_LRGN == mmioFOURCC('l', 'r', 'g', 'n') && FOURCC_RGN == mmioFOURCC('r', 'g', 'n', ' ') && FOURCC_RGNH == mmioFOURCC('r', 'g', 'n', 'h'));
static_assert(FOURCC_LART == mmioFOURCC('l', 'a', 'r', 't') && FOURCC_ART1 == mmioFOURCC('a', 'r', 't', '1') && FOURCC_WLNK == mmioFOURCC('w', 'l', 'n', 'k') && FOURCC_WSMP == mmioFOURCC('w', 's', 'm', 'p') && FOURCC_WVPL == mmioFOURCC('w', 'v', 'p', 'l') && FOURCC_wave == mmioFOURCC('w', 'a', 'v', 'e') && FOURCC_PTBL == mmioFOURCC('p', 't', 'b', 'l'));
PACK_N(struct DMusicChunkHeader { FOURCC type; DWORD length; }, 2);
PACK_N(struct DMusicWaveDownload { DMUS_DOWNLOADINFO dlInfo; ULONG ulOffsetTable[2]; DMUS_WAVE dmWave; DMUS_WAVEDATA dmWaveData; }, 2);
static_assert(sizeof(DMusicChunkHeader) == 8 && sizeof(DMusicWaveDownload) == 64 && offsetof(DMusicWaveDownload, dmWave) == 24 && offsetof(DMusicWaveDownload, dmWaveData) == 56);
static_assert(sizeof(DLSHEADER) == 4 && sizeof(RGNHEADER) == 12 && sizeof(INSTHEADER) == 12 && sizeof(WAVELINK) == 12 && sizeof(WSMPL) == 20 && sizeof(WLOOP) == 16 && sizeof(CONNECTION) == 12 && sizeof(CONNECTIONLIST) == 8 && sizeof(POOLTABLE) == 8 && sizeof(POOLCUE) == 4 && sizeof(PCMWAVEFORMAT) == 16);
static_assert(sizeof(DMUS_DOWNLOADINFO) == 16 && sizeof(DMUS_WAVE) == 32 && offsetof(DMUS_WAVE, WaveformatEx) == 12 && sizeof(DMUS_WAVEDATA) == 8 && offsetof(DMUS_WAVEDATA, byData) == 4);
static_assert(sizeof(DMUS_INSTRUMENT) == 24 && offsetof(DMUS_INSTRUMENT, ulFirstRegionIdx) == 4 && offsetof(DMUS_INSTRUMENT, ulGlobalArtIdx) == 8);
static_assert(sizeof(DMUS_REGION) == 72 && offsetof(DMUS_REGION, ulRegionArtIdx) == 12 && offsetof(DMUS_REGION, ulNextRegionIdx) == 16 && offsetof(DMUS_REGION, WaveLink) == 24 && offsetof(DMUS_REGION, WSMP) == 36 && offsetof(DMUS_REGION, WLOOP) == 56);
static_assert(sizeof(DMUS_ARTICULATION2) == 12);
static_assert(sizeof(DMUS_PORTCAPS) == 308 && offsetof(DMUS_PORTCAPS, guidPort) == 8 && offsetof(DMUS_PORTCAPS, dwClass) == 24 && offsetof(DMUS_PORTCAPS, wszDescription) == 52);
static_assert(sizeof(DMUS_PORTPARAMS) == 36 && offsetof(DMUS_PORTPARAMS, dwChannelGroups) == 12);
static_assert(sizeof(DMUS_BUFFERDESC) == 28 && offsetof(DMUS_BUFFERDESC, guidBufferFormat) == 8 && offsetof(DMUS_BUFFERDESC, cbBuffer) == 24);
#endif /* defined(_WIN32) && !defined(DEDICATED) */
