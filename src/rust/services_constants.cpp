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
#include "../language.h"
#include "../linkgraph/linkgraph.h"
#include "../linkgraph/linkgraph_type.h"
#include "../newgrf.h"
#include "../newgrf_callbacks.h"
#include "../newgrf_commons.h"
#include "../newgrf_sound.h"
#include "../object_type.h"
#include "../order_type.h"
#include "../rail.h"
#include "../rail_map.h"
#include "../road.h"
#include "../road_map.h"
#include "../settings_type.h"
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
#include "../viewport_func.h"
#include "../safeguards.h"

static_assert(VE_OFFSET_START == 0);
static_assert(VE_OFFSET_CENTRE == 8);
static_assert(VE_TYPE_START == 4);
static_assert(VE_TYPE_DEFAULT == 0);
static_assert(VE_TYPE_STEAM == 1);
static_assert(VE_TYPE_DIESEL == 2);
static_assert(VE_TYPE_ELECTRIC == 3);
static_assert(VE_DISABLE_EFFECT == 6);
static_assert(VE_ADVANCED_EFFECT == 6);
static_assert(VE_DISABLE_WAGON_POWER == 7);
static_assert(VE_DEFAULT == 255);
static_assert(EC_STEAM == 0);
static_assert(EC_MONORAIL == 3);
static_assert(DIRDIFF_90RIGHT == 2);
static_assert(CBID_VEHICLE_VISUAL_EFFECT == 16);
static_assert(VSE_VISUAL_EFFECT == 6);

static_assert(TILE_HEIGHT == 8 && TILE_SIZE == 16);
/* Values of the shared Rust header modules (tile_type.rs, slope_func.rs and the like). */
static_assert(PR_CLEAR_HOUSE == 40);
static_assert(MP_CLEAR == 0 && MP_RAILWAY == 1 && MP_ROAD == 2 && MP_HOUSE == 3 && MP_TREES == 4 && MP_STATION == 5 && MP_WATER == 6 && MP_VOID == 7 && MP_INDUSTRY == 8 && MP_TUNNELBRIDGE == 9 && MP_OBJECT == 10);
static_assert(INVALID_TILE.base() == UINT32_MAX && TILE_HEIGHT_STEP == 50 && CALLBACK_FAILED == 0xFFFF && INVALID_STRING_ID == 0xFFFF && SPECSTR_TOWNNAME_START == 0x20C0 && BUILTIN_TOWNNAME_GENERATOR_COUNT == 21 && SPECSTR_COMPANY_NAME_START == 0x70EA && SPECSTR_ANDCO_NAME == 0x70E6 && SPECSTR_PRESIDENT_NAME == 0x70E7 && MAX_LANG == 0x7F);
static_assert(CURRENCY_GBP == 0 && CURRENCY_USD == 1 && CURRENCY_EUR == 2 && CURRENCY_JPY == 3 && CURRENCY_ATS == 4 && CURRENCY_BEF == 5 && CURRENCY_CHF == 6 && CURRENCY_DEM == 8 && CURRENCY_DKK == 9 && CURRENCY_ESP == 10 && CURRENCY_FIM == 11 && CURRENCY_FRF == 12 && CURRENCY_GRD == 13 && CURRENCY_HUF == 14 && CURRENCY_ITL == 16 && CURRENCY_NLG == 17 && CURRENCY_PLN == 19 && CURRENCY_RUR == 21 && CURRENCY_SEK == 23 && CURRENCY_END == 46);
static_assert(MAX_NUM_GENDERS == 8 && MAX_NUM_CASES == 16);
static_assert(SLOPE_FLAT == 0 && SLOPE_W == 1 && SLOPE_S == 2 && SLOPE_E == 4 && SLOPE_N == 8 && SLOPE_STEEP == 0x10 && SLOPE_HALFTILE == 0x20 && SLOPE_HALFTILE_MASK == 0xE0);
static_assert(DIR_END == 8 && AXIS_Y == 1 && DIAGDIR_BEGIN == 0 && DIAGDIR_END == 4 && DIAGDIR_NE == 0 && DIAGDIR_SE == 1 && DIAGDIR_SW == 2 && DIAGDIR_NW == 3 && INVALID_DIAGDIR == 0xFF);
static_assert(DIR_N == 0 && DIR_NE == 1 && DIR_E == 2 && DIR_SE == 3 && DIR_S == 4 && DIR_SW == 5 && DIR_W == 6 && DIR_NW == 7);
static_assert(DIAGDIRDIFF_SAME == 0 && DIAGDIRDIFF_90RIGHT == 1 && DIAGDIRDIFF_REVERSE == 2 && DIAGDIRDIFF_90LEFT == 3 && DIAGDIRDIFF_END == 4);
static_assert(OWNER_TOWN.base() == 0x0F && OWNER_NONE.base() == 0x10 && OWNER_WATER.base() == 0x11 && OWNER_DEITY.base() == 0x12 && INVALID_OWNER.base() == 0xFF);
static_assert(to_underlying(DoCommandFlag::Execute) == 0 && to_underlying(DoCommandFlag::Auto) == 1 && to_underlying(DoCommandFlag::QueryCost) == 2 && to_underlying(DoCommandFlag::NoWater) == 3);
static_assert(to_underlying(DoCommandFlag::NoTestTownRating) == 4 && to_underlying(DoCommandFlag::Bankrupt) == 5 && to_underlying(DoCommandFlag::NoModifyTownRating) == 9 && to_underlying(DoCommandFlag::ForceClearTile) == 10);
static_assert(std::is_same_v<DoCommandFlags::BaseType, uint16_t>);
static_assert(INVALID_RAILTYPES.base() == UINT64_MAX && INVALID_RAILTYPE == 255);
static_assert(GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET == 4);
static_assert(NEW_STATION.base() == 0xFFFD && StationID::Invalid().base() == 0xFFFF);
static_assert(to_underlying(StationType::RailWaypoint) == 7 && to_underlying(StationType::RoadWaypoint) == 8 && to_underlying(StationType::Buoy) == 6);
static_assert(StationFacilities(StationFacility::Train).base() == 1 && StationFacilities(StationFacility::TruckStop).base() == 2 && StationFacilities(StationFacility::BusStop).base() == 4 && StationFacilities(StationFacility::Dock).base() == 16);
static_assert(MAX_LENGTH_STATION_NAME_CHARS == 32 && StationRect::ADD_TEST == 0 && StationRect::ADD_TRY == 1 && StationRect::ADD_FORCE == 2);
static_assert(CA_NONE == 0 && CA_BUS == 3 && CA_TRUCK == 3 && CA_TRAIN == 4 && CA_DOCK == 5 && CA_UNMODIFIED == 4);
static_assert(PR_BUILD_STATION_TRUCK == 13 && PR_BUILD_WAYPOINT_RAIL == 52 && PR_BUILD_WAYPOINT_BUOY == 54 && PR_CLEAR_WAYPOINT_BUOY == 55 && ROAD_STOP_TRACKBIT_FACTOR == 2);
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
static_assert(LinkGraph::MIN_TIMEOUT_DISTANCE == 32 && LinkGraph::STALE_LINK_DEPOT_TIMEOUT.base() == 1024 && LinkGraph::COMPRESSION_INTERVAL.base() == 256);
static_assert(EconomyTime::INVALID_DATE.base() == -1 && INVALID_NODE == UINT16_MAX && LinkGraphID::Invalid().base() == UINT16_MAX);
static_assert(EdgeUpdateModes{EdgeUpdateMode::Increase}.base() == 1 && EdgeUpdateModes{EdgeUpdateMode::Refresh}.base() == 2 && EdgeUpdateModes{EdgeUpdateMode::Restricted}.base() == 4 && EdgeUpdateModes{EdgeUpdateMode::Unrestricted}.base() == 8);
static_assert(VL_STANDARD == 0 && VL_SHARED_ORDERS == 1 && VL_STATION_LIST == 2 && VL_DEPOT_LIST == 3 && VL_GROUP_LIST == 4);
static_assert(GVSF_FRONT == 0 && GVSF_ARTICULATED_PART == 1 && GVSF_WAGON == 2 && GVSF_ENGINE == 3 && GVSF_FREE_WAGON == 4 && GVSF_MULTIHEADED == 5);
static_assert(CCF_ARRANGE.base() == 3);
static_assert(PR_BUILD_SIGNALS == 3 && PR_BUILD_DEPOT_TRAIN == 5 && PR_CLEAR_ROUGH == 23 && PR_CLEAR_SIGNALS == 28 && PR_CLEAR_DEPOT_TRAIN == 30 && PR_CLEAR_WATER == 34 && PR_TOWN_ACTION == 56 && PR_BUILD_FOUNDATION == 57);
static_assert(to_underlying(SourceType::Town) == 1 && to_underlying(SourceType::Headquarters) == 2);
static_assert(AT_OILRIG == 9 && OBJECT_STATUE == 2 && EXPENSES_CONSTRUCTION == 0 && EXPENSES_OTHER == 12 && COMPANY_SPECTATOR.base() == 0xFF && MP_INDUSTRY == 8 && MP_OBJECT == 10);
static_assert(RATING_MINIMUM == -1000 && RATING_MAXIMUM == 1000 && RATING_BRIBE_UP_STEP == 200 && RATING_BRIBE_MAXIMUM == 800 && RATING_BRIBE_DOWN_TO == -50);

/* Action 3's handlers pass these bounds and keys to the slots below as integers. */
static_assert(CF_END == 9 && RTSG_END == 13 && ROTSG_END == 12 && GSF_DEFAULT == 22);
static_assert(GSF_ORIGINAL_STRINGS == 0x48 && static_cast<uint8_t>(StandardSpriteGroup::Default) == 0 && static_cast<uint8_t>(StandardSpriteGroup::Purchase) == 1);

static_assert(EV_CHIMNEY_SMOKE == 0);
static_assert(EV_STEAM_SMOKE == 1);
static_assert(EV_DIESEL_SMOKE == 2);
static_assert(EV_ELECTRIC_SPARK == 3);
static_assert(EV_CRASH_SMOKE == 4);
static_assert(EV_EXPLOSION_LARGE == 5);
static_assert(EV_BREAKDOWN_SMOKE == 6);
static_assert(EV_EXPLOSION_SMALL == 7);
static_assert(EV_BULLDOZER == 8);
static_assert(EV_BUBBLE == 9);
static_assert(EV_BREAKDOWN_SMOKE_AIRCRAFT == 10);
static_assert(EV_COPPER_MINE_SMOKE == 11);
static_assert(EV_END == 12);
static_assert(VESM_NONE == 0);
static_assert(VESM_STEAM == 1);
static_assert(VESM_DIESEL == 2);
static_assert(VESM_ELECTRIC == 3);
static_assert(VESM_END == 4);
static_assert(to_underlying(VehicleCallbackMask::VisualEffect) == 0);
static_assert(VE_OFFSET_COUNT == 4 && VE_TYPE_COUNT == 2);
static_assert(CalendarTime::MAX_DATE.base() == 1826212865 && CalendarTime::DAYS_IN_YEAR == 365);
static_assert(RAILTYPE_END == 64 && ROADTYPE_END == 63);
static_assert(NUM_AIRPORTS_PER_GRF == 128 && NUM_AIRPORTTILES_PER_GRF == 255);
static_assert(GSF_AIRPORTS == 0x0D && GSF_TRAMTYPES == 0x13);
static_assert(MAX_CATCHMENT == 10 && CalendarTime::MAX_YEAR.base() == 5000000);

static_assert(PR_BUILD_INDUSTRY == 48 && PR_CLEAR_INDUSTRY == 49 && PR_BUILD_INDUSTRY_RAW == 58);
