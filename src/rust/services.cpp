/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services.cpp Direct shared-world leaves for Rust game owners. */
#include "../stdafx.h"
#include "command_post_ffi.h"
#include "town_services.h"
#include "services_ffi.h"
#include "environment_table.h"
#include "shared_services_table.h"
#include "pbs_ffi.h"
#include "movement_ffi.h"
#include "services_bridge.h"
#include "services_viewport.h"
#include "station_command_ffi.h"
#include "station_catchment_ffi.h"
#include "road_command_ffi.h"
#include "road_stop_ffi.h"
#include "presentation_services.h"
#include "services_assert.h"
#include "tile_animation_services.h"
#include "vehicle_services.h"
#include "services_water.h"
#include "town_ffi.h"
#include "services_map.h"
#include "company_services.h"
#include "company_adapter.h"
#include "company_identity_ffi.h"
#include "../object_base.h"
#include "../strings_func.h"
#include "../table/strings.h"
#include "../newgrf/newgrf_internal.h"
#include "newgrf_spritegroup_ffi.h"
#include "../aircraft.h"
#include "../airport.h"
#include "../engine_type.h"
#include "../industry_map.h"
#include "../industry.h"
#include "../bridge_map.h"
#include "services_rail.h"
#include "rail_yapf_ffi.h"
#include "services_newgrf.h"
#include "../newgrf_canal.h"
#include "../rail.h"
#include "../road.h"
#include "spec_services.hpp"
#include "services_road.h"
#include "../road_map.h"
#include "../station_map.h"
#include "../tunnelbridge_map.h"
#include "../water_map.h"
#include "../landscape.h"
#include "../viewport_func.h"
#include "../core/random_func.hpp"
#include "../depot_map.h"
#include "../bridge.h"
#include "../currency.h"
#include "../language.h"
#include "../road_func.h"
#include "../road_internal.h"
#include "../spriteloader/sprite_file_type.hpp"
#include "../pbs.h"
#include "../train.h"
#include "../linkgraph/linkgraph_type.h"
#include "../linkgraph/linkgraphjob.h"
#include "services_linkgraph.h"
#include "../company_base.h"
#include "../network/network_base.h"
#include "../company_func.h"
#include "../command_type.h"
#include "../landscape_cmd.h"
#include "../vehicle_func.h"
#include "../tunnelbridge.h"
#include "../town.h"
#include "../timer/timer_game_calendar.h"
#include "../slope_func.h"
#include "tile_type_access.hpp"
#include "clock_ffi.h"
#include "newgrf_storage_ffi.h"
#include "signal_ffi.h"
#include "services_cargo.h"
#include "engine_services.h"
#include "../newgrf.h"
#include "../newgrf_airport.h"
#include "../newgrf_airporttiles.h"
#include "../newgrf_roadstop.h"
#include "../newgrf_station.h"
#include "environment_services.h"
#include "type_availability_ffi.h"
#include "services_station.h"
#include "services_landscape.h"
#include "ground_ffi.h"
#include "../clear_map.h"
#include "../tree_map.h"
#include "../timer/timer_game_economy.h"
#include "../economy_func.h"
#include "orders_ffi.h"
#include "../safeguards.h"

/* The native API exposes its existing frame; all scope selection is Rust-owned. */
ScopeResolver *ResolverObject::GetScope(VarSpriteGroupScope scope, uint8_t relative) { return RustResolverBaseScope(this, scope, relative); }

OpenTTDIndustryBuilder *RustIndustryBuilderState() noexcept { return _industry_builder.owner.get(); }

extern "C" uint64_t openttd_orders_tick_counter() noexcept
{
	return TimerGameTick::counter;
}

const OpenTTDEnvironmentServices &GetRustEnvironmentServices() noexcept
{
	static const OpenTTDEnvironmentServices services{.editor = OpenTTDEditor, .freeform_edges = OpenTTDFreeformEdges};
	return services;
}
const OpenTTDWaterRestorationServices &GetRustWaterRestorationServices() noexcept
{
	static const OpenTTDWaterRestorationServices services{
		.make_river = RustMakeRiver,
	};
	return services;
}

static SnowLine *CreateSnowLine() noexcept { return new SnowLine(); }
static void DestroySnowLine(SnowLine *record) noexcept { delete record; }

constinit const OpenTTDMapStatics _rust_map_statics = OpenTTDNativeTileTypeAccess::Statics();

static uint32_t SharedRandom(void *) noexcept { return Random(); }
const OpenTTDStationService *OpenTTDStationActivityOwner(const OpenTTDStation *station) noexcept
{
	return RustStationServiceOwner(StationOf(station));
}

Town *OpenTTDTownShellByID(uint32_t id) noexcept
{
	return Town::Get(TownID(id));
}

void OpenTTDAssertTownGenerationContext() noexcept { assert(_game_mode == GM_EDITOR || _generating_world); }

static int32_t SharedTileZ(uint32_t tile) noexcept { return RustTileZ(TileIndex{tile}); }
static uint8_t SharedTileSlope(uint32_t tile) noexcept { return GetTileSlope(TileIndex{tile}); }
static void Shared_set_road_bits(uint32_t tile, uint8_t bits, uint8_t rtt) noexcept { SetRoadBits(TileIndex{tile}, static_cast<RoadBits>(bits), static_cast<RoadTramType>(rtt)); }
static void Shared_set_road_directions(uint32_t tile, uint8_t drd) noexcept { SetDisallowedRoadDirections(TileIndex{tile}, static_cast<DisallowedRoadDirections>(drd)); }
static bool Shared_road_powered(uint8_t from, uint8_t to) noexcept { return HasPowerOnRoad(static_cast<RoadType>(from), static_cast<RoadType>(to)); }
static void SharedSetTropicZone(uint32_t tile, uint8_t zone) noexcept { SetTropicZone(TileIndex{tile}, static_cast<TropicZone>(zone)); }

static uint16_t MapSvcDepotIndex(uint32_t tile) noexcept { return GetDepotIndex(TileIndex(tile)).base(); }
static uint16_t MapSvcBridgeSpeed(uint32_t tile) noexcept { return RustBridgeSpecSpeed(RustBridgeType(tile)); }

static uint8_t SharedNextCompany(uint8_t from) noexcept
{
	/* The canonical iterator's UINT32_MAX sentinel narrows to this ABI's UINT8_MAX. */
	return static_cast<uint8_t>(RustNextCompanyID(from));
}

static OpenTTDTownState *SharedTownOwner(const OpenTTDTownHandle *town) noexcept
{
	return reinterpret_cast<const Town *>(town)->growth_owner.get();
}

OpenTTDTownState *OpenTTDTownOwnerByID(uint32_t id) noexcept
{
	return SharedTownOwner(reinterpret_cast<const OpenTTDTownHandle *>(OpenTTDTownShellByID(id)));
}

OpenTTDTownRef OpenTTDTownResolveByID(uint32_t id) noexcept
{
	Town *t = OpenTTDTownShellByID(id);
	return {.shell = t, .state = SharedTownOwner(reinterpret_cast<const OpenTTDTownHandle *>(t)), .id = static_cast<uint16_t>(id)};
}

static bool Shared_tile_valid(uint32_t tile) noexcept { return IsValidTile(TileIndex{tile}); }
static int32_t Shared_tile_max_z(uint32_t tile) noexcept { return OpenTTDTileMaxZ(TileIndex{tile}); }
static uint16_t Shared_town_index(uint32_t tile) noexcept { return GetTownIndex(TileIndex{tile}).base(); }
static uint8_t Shared_road_bits(uint32_t tile, uint8_t type, bool straight) noexcept { return GetAnyRoadBits(TileIndex{tile}, static_cast<RoadTramType>(type), straight); }
static uint32_t SharedMapMaxX() noexcept { return Map::MaxX(); }
static uint32_t SharedMapMaxY() noexcept { return Map::MaxY(); }

static size_t SharedTownCount() noexcept { return Town::GetNumItems(); }
static bool SharedRecession() noexcept { return EconomyIsInRecession(); }
static void SharedForEachStation(void *context, void (*visit)(void *, const OpenTTDStation *, OpenTTDStationService *, uint16_t)) noexcept
{
	for (Station *st : Station::Iterate()) {
		visit(context, RustStation(st), RustStationServiceOwner(st), RustBaseStationID(st));
	}
}

/** Stateless STL permutation primitive; storage and tree control flow belong to Rust. */
static size_t RustKdtreePartition(OpenTTDKdtreeKey *keys, size_t count) noexcept
{
	auto *end = keys + count;
	auto *mid = keys + count / 2;
	std::nth_element(keys, mid, end, [](const OpenTTDKdtreeKey &a, const OpenTTDKdtreeKey &b) { return a.coordinate < b.coordinate; });
	auto split = mid->coordinate;
	return std::partition(keys, end, [=](const OpenTTDKdtreeKey &k) { return k.coordinate < split; }) - keys;
}

/** `FatalError` of a message Rust formatted. */
static void RustFatalError(const uint8_t *message, size_t size) noexcept { FatalErrorI(std::string(reinterpret_cast<const char *>(message), size)); }

/** `std::get` of an alternative the variant does not hold, which throws `std::bad_variant_access` with the standard library's own reason. Nothing catches it, so the game terminates. */
static void RustBadVariantAccess() noexcept
{
	std::variant<std::monostate, int> variant;
	static_cast<void>(std::get<int>(variant));
}

/** `&st->had_vehicle_of_type` of a resolved station, as its base byte's address. */
static uint8_t *StationHadVehicleOfTypeField(Station *st) noexcept { return reinterpret_cast<uint8_t *>(&st->had_vehicle_of_type); }

constinit const OpenTTDSharedServices _rust_shared_services{
	/* The entry's context and random draw. */
	.context = nullptr,
	.random = SharedRandom,
	/* Tables of other owners. */
	.command_post = GetRustCommandPostServices,
	.company_identity = []() noexcept { return &GetRustCompanyIdentityServices(); },
	.map = &_rust_map_statics,
	.movement = &_rust_movement_services,
	.newgrf_specs = &_rust_newgrf_specs,
	.pbs_services = [](const OpenTTDSharedServices *) noexcept { return &GetPbsServices(); },
	.road_commands = []() noexcept { return &GetRustRoadCommandServices(); },
	.road_stops = []() noexcept { return &GetRustRoadStopServices(); },
	.settings = &_rust_setting_addresses,
	.snow_line_support = { .create = CreateSnowLine, .destroy = DestroySnowLine },
	.station_catchment = []() noexcept { return &GetRustStationCatchmentServices(); },
	.station_commands = []() noexcept { return &GetRustStationCommandServices(); },
	.type_availability = []() noexcept { return &GetRustTypeAvailabilityServices(); },
	.water_services = []() noexcept { return &GetRustWaterGroundServices(); },
	/* Companies. */
	.company_human = OpenTTDCompanyIsValidHuman,
	.company_valid = OpenTTDCompanyIsValid,
	.current_company = RustCurrentCompanyID,
	.local_company = RustLocalCompanyID,
	.next_company = SharedNextCompany,
	.set_local_company_id = [](uint8_t company) noexcept { _local_company = CompanyID(company); },
	/* Game state and settings, read as values. */
	.cargo_name = RustCargoName,
	.recession = SharedRecession,
	.tick_counter = openttd_orders_tick_counter,
	/* Map reads and writes. */
	.apply_foundation = RustApplyFoundation,
	.bridge_speed = MapSvcBridgeSpeed,
	.clear_bridge_middle = RustClearBridgeMiddle,
	.depot_index = MapSvcDepotIndex,
	.industry_gfx = [](uint32_t tile) noexcept -> uint16_t { return GetIndustryGfx(TileIndex(tile)); },
	.make_shore = OpenTTDMakeShore,
	.make_snow = RustMakeSnow,
	.map_max_x = SharedMapMaxX,
	.map_max_y = SharedMapMaxY,
	.set_tropic_zone = SharedSetTropicZone,
	.tile_max_z = Shared_tile_max_z,
	.tile_slope = SharedTileSlope,
	.tile_valid = Shared_tile_valid,
	.tile_z = SharedTileZ,
	.town_index = Shared_town_index,
	/* Rail types. */
	.rail_type_acceleration_type = [](const RailTypeInfo *rti) noexcept { return to_underlying(rti->acceleration_type); },
	.rail_type_badges = [](const RailTypeInfo *rti) noexcept { return RustSpecBadgeView(rti); },
	.rail_type_compatible_railtypes = [](const RailTypeInfo *rti) noexcept { return rti->compatible_railtypes.base(); },
	.rail_type_cost_multiplier = [](const RailTypeInfo *rti) noexcept { return rti->cost_multiplier; },
	.rail_type_curve_speed = [](const RailTypeInfo *rti) noexcept { return rti->curve_speed; },
	.rail_type_flags = [](const RailTypeInfo *rti) noexcept { return rti->flags.base(); },
	.rail_type_info = [](RailType rt) noexcept { return GetRailTypeInfo(rt); },
	.rail_type_introduces_railtypes = [](const RailTypeInfo *rti) noexcept { return rti->introduces_railtypes.base(); },
	.rail_type_introduction_date = [](const RailTypeInfo *rti) noexcept { return rti->introduction_date.base(); },
	.rail_type_introduction_required_railtypes = [](const RailTypeInfo *rti) noexcept { return rti->introduction_required_railtypes.base(); },
	.rail_type_label = [](const RailTypeInfo *rti) noexcept { return rti->label; },
	.rail_type_maintenance_multiplier = [](const RailTypeInfo *rti) noexcept { return rti->maintenance_multiplier; },
	.rail_type_max_speed = [](const RailTypeInfo *rti) noexcept { return rti->max_speed; },
	.rail_type_powered_railtypes = [](const RailTypeInfo *rti) noexcept { return rti->powered_railtypes.base(); },
	/* Road. */
	.road_bits = Shared_road_bits,
	.road_powered = Shared_road_powered,
	.set_road_bits = Shared_set_road_bits,
	.set_road_directions = Shared_set_road_directions,
	/* Stations and waypoints. */
	.base_station = [](uint16_t station) noexcept { return BaseStation::Get(StationID(station)); },
	.for_each_station = SharedForEachStation,
	.station_had_vehicle_of_type_field = StationHadVehicleOfTypeField,
	.waypoint_is_single_tile = RustWaypointSingleTile,
	/* Towns. */
	.town_by_id = [](uint32_t id) noexcept { return reinterpret_cast<OpenTTDTownHandle *>(OpenTTDTownShellByID(id)); },
	.town_count = SharedTownCount,
	.town_next_id = OpenTTDNextTownID,
	.town_owner = SharedTownOwner,
	.town_owner_by_id = OpenTTDTownOwnerByID,
	/* Vehicles. */
	.vehicle_next = RustNextVehicle,
	/* NewGRF files and callbacks. */
	.airport_spec_delete = [](AirportSpec *spec) noexcept { delete spec; },
	.airport_spec_new = [](const AirportSpec *source) noexcept { return new AirportSpec(*source); },
	.airport_tile_spec_delete = [](AirportTileSpec *spec) noexcept { delete spec; },
	.airport_tile_spec_new = [](const AirportTileSpec *source) noexcept { return new AirportTileSpec(*source); },
	.allocate_sound = [](uint32_t num) noexcept { return AllocateSound(num); },
	.badge_list_assign = [](std::vector<BadgeID> *badges, const BadgeID *ids, size_t count) noexcept { /* An empty Rust list hands over a dangling pointer: form no range from it. */ if (count == 0) { badges->clear(); } else { badges->assign(ids, ids + count); } },
	.badge_list_push_back = [](std::vector<BadgeID> *badges, uint32_t index) noexcept { badges->push_back(BadgeID{index}); },
	.bridge_spec_ctrl_flags = [](const BridgeSpec *bridge) noexcept { return bridge->ctrl_flags.base(); },
	.bridge_spec_get = [](uint32_t id) noexcept { return &_bridge[id]; },
	.bridge_spec_material = [](BridgeSpec *bridge) noexcept { return &bridge->material; },
	.bridge_spec_set_avail_year = [](BridgeSpec *bridge, int32_t avail_year) noexcept { bridge->avail_year = TimerGameCalendar::Year{avail_year}; },
	.bridge_spec_set_ctrl_flags = [](BridgeSpec *bridge, uint8_t ctrl_flags) noexcept { bridge->ctrl_flags = BridgeSpec::ControlFlags{ctrl_flags}; },
	.bridge_spec_set_flags = [](BridgeSpec *bridge, uint8_t flags) noexcept { bridge->flags = flags; },
	.bridge_spec_set_max_length = [](BridgeSpec *bridge, uint16_t max_length) noexcept { bridge->max_length = max_length; },
	.bridge_spec_set_min_length = [](BridgeSpec *bridge, uint8_t min_length) noexcept { bridge->min_length = min_length; },
	.bridge_spec_set_pillar_flags = [](BridgeSpec *bridge, size_t piece, Axis axis, uint8_t flags) noexcept { bridge->pillar_flags[piece][axis] = BridgePillarFlags{flags}; },
	.bridge_spec_set_price = [](BridgeSpec *bridge, uint16_t price) noexcept { bridge->price = price; },
	.bridge_spec_set_speed = [](BridgeSpec *bridge, uint16_t speed) noexcept { bridge->speed = speed; },
	.bridge_spec_sprite_table_empty = [](const BridgeSpec *bridge, size_t piece) noexcept { return bridge->sprite_table[piece].empty(); },
	.bridge_spec_sprite_table_entry = [](BridgeSpec *bridge, size_t piece, size_t sprite) noexcept { return &bridge->sprite_table[piece][sprite]; },
	.bridge_spec_sprite_table_piece_resize = [](BridgeSpec *bridge, size_t piece, size_t size) noexcept { bridge->sprite_table[piece].resize(size); },
	.bridge_spec_sprite_table_resize = [](BridgeSpec *bridge, size_t size) noexcept { bridge->sprite_table.resize(size); },
	.bridge_spec_sprite_table_size = [](const BridgeSpec *bridge) noexcept { return bridge->sprite_table.size(); },
	.bridge_spec_transport_name = [](BridgeSpec *bridge, size_t index) noexcept { return &bridge->transport_name[index]; },
	.currency_spec_code_clear = [](size_t index) noexcept { _currency_specs[index].code.clear(); },
	.currency_spec_set_name = [](size_t index, StringID name) noexcept { _currency_specs[index].name = name; },
	.currency_spec_set_prefix = [](size_t index, const uint8_t *data, size_t size) noexcept { _currency_specs[index].prefix.assign(reinterpret_cast<const char *>(data), size); },
	.currency_spec_set_rate = [](size_t index, uint16_t rate) noexcept { _currency_specs[index].rate = rate; },
	.currency_spec_set_separator = [](size_t index, const uint8_t *data, size_t size) noexcept { _currency_specs[index].separator.assign(reinterpret_cast<const char *>(data), size); },
	.currency_spec_set_suffix = [](size_t index, const uint8_t *data, size_t size) noexcept { _currency_specs[index].suffix.assign(reinterpret_cast<const char *>(data), size); },
	.currency_spec_set_symbol_pos = [](size_t index, uint8_t symbol_pos) noexcept { _currency_specs[index].symbol_pos = symbol_pos; },
	.currency_spec_set_to_euro = [](size_t index, int32_t to_euro) noexcept { _currency_specs[index].to_euro = TimerGameCalendar::Year{to_euro}; },
	.get_company_info = RustCompanyInfo,
	.get_error_message_from_location_callback_result = [](OpenTTDCommandCost *out, uint16_t cb_res, const int32_t *textstack, size_t textstack_len, const GRFFile *grffile, StringID default_error) noexcept { *reinterpret_cast<CommandCost *>(out) = GetErrorMessageFromLocationCallbackResult(cb_res, {textstack, textstack_len}, grffile, default_error); },
	.get_language = [](uint8_t newgrflangid) noexcept { return GetLanguage(newgrflangid); },
	.get_num_sounds = []() noexcept { return GetNumSounds(); },
	.get_sound = [](uint16_t sound_id) noexcept { return GetSound(sound_id); },
	.language_metadata_get_case_index = [](const LanguageMetadata *lang, const uint8_t *data, size_t size) noexcept { return lang->GetCaseIndex({reinterpret_cast<const char *>(data), size}); },
	.language_metadata_get_gender_index = [](const LanguageMetadata *lang, const uint8_t *data, size_t size) noexcept { return lang->GetGenderIndex({reinterpret_cast<const char *>(data), size}); },
	.object_spec_delete = [](ObjectSpec *spec) noexcept { delete spec; },
	.object_spec_new = []() noexcept { return new ObjectSpec(); },
	.object_spec_set_callback_mask = [](ObjectSpec *spec, uint8_t callback_mask) noexcept { spec->callback_mask = ObjectCallbackMasks{callback_mask}; },
	.object_spec_set_class_index = [](ObjectSpec *spec, uint16_t class_index) noexcept { spec->class_index = static_cast<ObjectClassID>(class_index); },
	.sound_entry_assign = [](SoundEntry *base, size_t index, const SoundEntry *source) noexcept { base[index] = *source; },
	.sound_entry_set_file = [](SoundEntry *base, size_t index, SpriteFile *file) noexcept { base[index].file = file; },
	.sound_entry_set_file_offset = [](SoundEntry *base, size_t index, size_t file_offset) noexcept { base[index].file_offset = file_offset; },
	.sound_entry_set_grf_container_ver = [](SoundEntry *base, size_t index, uint8_t grf_container_ver) noexcept { base[index].grf_container_ver = grf_container_ver; },
	.sound_entry_set_priority = [](SoundEntry *base, size_t index, uint8_t priority) noexcept { base[index].priority = priority; },
	.sound_entry_set_source = [](SoundEntry *base, size_t index, SoundSource source) noexcept { base[index].source = source; },
	.sound_entry_set_volume = [](SoundEntry *base, size_t index, uint8_t volume) noexcept { base[index].volume = volume; },
	.sprite_groups = []() noexcept { return &GetRustSpriteGroupServices(); },
	/* Native library operations. */
	.kdtree_partition = RustKdtreePartition,
	.network_client_info = [](uint32_t id) noexcept { return NetworkClientInfo::GetByClientID(ClientID(id)); },
	.string_data = [](const void *ptr, size_t *length) noexcept {
		const std::string &str = *static_cast<const std::string *>(ptr);
		*length = str.size();
		return reinterpret_cast<const uint8_t *>(str.data());
	},
	.utf8_length = RustUtf8Length,
	/* Presentation: sound, dirty marks and cost animation. */
	.cost_animation = RustCostOrIncomeAnimation,
	.mark_dirty = RustMarkTileDirty,
	.mark_dirty_height = RustMarkTileDirtyHeight,
	.play_sound = RustPlayTileSound,
	.play_tile_sound = RustGRFPlayTileSound,
	.screen_dirty = RustScreenDirty,
	/* Fatal and diagnostic paths. */
	.bad_variant_access = RustBadVariantAccess,
	.fatal_error = RustFatalError,
	.not_reached = RustNotReached,
	.yapf_rail_dump_state = YapfRailDumpState,
};

/* Rust's native_assert! follows this game's assert policy at build time (cargo feature native-assert). */
#if (!defined(NDEBUG) || defined(WITH_ASSERT)) != defined(OPENTTD_RUST_NATIVE_ASSERT)
#	error "The Rust archive's native-assert feature must match this game's assert policy"
#endif

/* Game entries also bind the canonical fatal slot; tool-only links keep assertion binding. */
[[maybe_unused]] static const bool _rust_invariants_bound = (openttd_rust_assert_bind(RustAssertFailed, &_rust_shared_services), true);

const OpenTTDSharedServices &GetRustSharedServices() noexcept
{
	return _rust_shared_services;
}
static OpenTTDRandomSeeds SharedSaveRandomSeeds() noexcept
{
	SavedRandomSeeds seeds;
	SaveRandomSeeds(&seeds);
	return {.random = {seeds.random.state[0], seeds.random.state[1]}, .interactive = {seeds.interactive_random.state[0], seeds.interactive_random.state[1]}};
}
static void SharedRestoreRandomSeeds(OpenTTDRandomSeeds seeds) noexcept
{
	RestoreRandomSeeds({{seeds.random[0], seeds.random[1]}, {seeds.interactive[0], seeds.interactive[1]}});
}
static void SharedSetRandomSeed(uint32_t seed) noexcept { SetRandomSeed(seed); }
const OpenTTDRandomServices &GetRustRandomServices() noexcept
{
	static const OpenTTDRandomServices services{.restore = SharedRestoreRandomSeeds, .save = SharedSaveRandomSeeds, .set_seed = SharedSetRandomSeed};
	return services;
}

const OpenTTDRailMapServices &GetRustRailMapServices() noexcept
{
	static const OpenTTDRailMapServices services{
		.cycle_signal_side = RustCycleSignalSide,
		.depot_reserved = RustDepotReserved,
		.ground = &GetRustRailGroundServices(),
		.make_rail_depot = RustMakeRailDepot,
		.make_rail_normal = RustMakeRailNormal,
		.rail_reservation = RustRailReservation,
		.set_depot_exit = RustSetDepotExit,
		.set_has_signals = RustSetHasSignals,
		.set_present_signals = RustSetPresentSignals,
		.set_signal_state = RustRailSetSignalState,
		.set_signal_type = RustSetSignalType,
		.set_track_bits = RustSetTrackBits,
		.signal_variant = RustSignalVariant,
	};
	return services;
}

#include "service_table_check.hpp"
#include "abi-visit-OpenTTDRandomServices.hpp"
#include "abi-visit-OpenTTDRailMapServices.hpp"
#include "abi-visit-OpenTTDSharedServices.hpp"
#include "abi-visit-OpenTTDSnowLineSupport.hpp"
#include "abi-visit-OpenTTDPbsServices.hpp"
#include "abi-visit-OpenTTDLiveGraphServices.hpp"
#include "abi-visit-OpenTTDEnvironmentServices.hpp"
#include "abi-visit-OpenTTDWaterRestorationServices.hpp"
#include "abi-visit-OpenTTDAirportSpecServices.hpp"
#include "abi-visit-OpenTTDAirportTileSpecServices.hpp"
#include "abi-visit-OpenTTDObjectSpecServices.hpp"
#include "abi-visit-OpenTTDAirportTileSpecAnimated.hpp"
#include "abi-visit-OpenTTDObjectSpecAnimated.hpp"
#include "abi-visit-OpenTTDAirportTileSpecAnimation.hpp"
#include "abi-visit-OpenTTDObjectSpecAnimation.hpp"
#include "abi-visit-OpenTTDAirportSpecStandard.hpp"
#include "abi-visit-OpenTTDAirportTileSpecStandard.hpp"
#include "abi-visit-OpenTTDObjectSpecStandard.hpp"
#include "abi-visit-OpenTTDAirportSpecSubstitute.hpp"
#include "abi-visit-OpenTTDAirportTileSpecSubstitute.hpp"
/* Each capability table Rust reaches is present and complete. */
static bool NewGRFSpecsComplete()
{
	const OpenTTDNewGRFSpecs &s = _rust_newgrf_specs;
	auto complete = [](const auto *table) { return table != nullptr && AbiServicesComplete(*table); };
	return complete(s.airport) && complete(s.airport->standard) && complete(s.airport->substitute) &&
		complete(s.airport_tile) && complete(s.airport_tile->animated) && complete(s.airport_tile->animation) && complete(s.airport_tile->standard) && complete(s.airport_tile->substitute) &&
		complete(s.object) && complete(s.object->animated) && complete(s.object->animation) && complete(s.object->standard);
}
extern bool CheckAbi_command_services();
bool CheckAbi_services()
{
	return AbiServicesComplete(GetPbsServices()) && AbiServicesComplete(GetRustLiveGraphServices()) &&
		AbiServicesComplete(GetRustEnvironmentServices()) &&
		AbiServicesComplete(GetRustRandomServices()) &&
		AbiServicesComplete(GetRustRailMapServices()) &&
		AbiServicesComplete(GetRustSharedServices()) &&
		AbiServicesComplete(GetRustSharedServices().snow_line_support) &&
		AbiServicesComplete(GetRustWaterRestorationServices()) &&
		CheckAbi_command_services() &&
		GetRustSharedServices().newgrf_specs == &_rust_newgrf_specs && NewGRFSpecsComplete();
}

static void LiveGraphDelete(OpenTTDLiveGraph *graph) noexcept { delete graph->shell; }

const OpenTTDLiveGraphServices &GetRustLiveGraphServices() noexcept
{
	static const OpenTTDLiveGraphServices services{
		.pool = &_link_graph_pool.descriptor,
		.station_id = RustBaseStationID<const BaseStation>,
		.index = RustLinkGraphIndex,
		.delete_graph = LiveGraphDelete,
		.graph_id = RustStationLinkGraphIndex,
		.node = RustStationLinkGraphNode,
		.set_link_graph = RustStationSetLinkGraph,
		.set_node = RustStationSetLinkGraphNode,
		.available = RustLinkGraphAvailable,
		.allocate = RustLinkGraphAllocate,
		.shared = &GetRustSharedServices(),
	};
	return services;
}

/* Map::Allocate, for the old loader's LoadOldMapPart1 (oldloader_table.h): false when it threw, which the reader carries to LoadOldSaveGame's catch. */
bool OPENTTD_RUST_CALL RustMapAllocate(uint32_t size_x, uint32_t size_y) noexcept
{
	try {
		Map::Allocate(size_x, size_y);
		return true;
	} catch (...) {
		return false;
	}
}
