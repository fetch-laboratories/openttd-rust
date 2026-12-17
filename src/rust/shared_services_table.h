/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file shared_services_table.h The shared, random and rail-map service tables C++ fills for Rust; only the C++ that fills or calls them includes this header. */
#ifndef RUST_SHARED_SERVICES_TABLE_H
#define RUST_SHARED_SERVICES_TABLE_H
#include "services_ffi.h"
#include "abi-record-setting_addresses.h"
#include "../strings_type.h"
#include "../direction_type.h"
#include "../gfx_type.h"

struct OpenTTDSettingAddresses;
struct Livery;
enum class LandscapeType : uint8_t;
enum RailType : uint8_t;
enum RoadType : uint8_t;
/** A `std::span<const RailTypeLabel>`: a `GRFFile::railtype_list`, live until its owner changes. */
struct OpenTTDRailTypeLabels { const uint32_t *data; size_t size; };
/** A `std::span<const RoadTypeLabel>`: a `GRFFile::roadtype_list` or `tramtype_list`, live until its owner changes. */
struct OpenTTDRoadTypeLabels { const uint32_t *data; size_t size; };
/** A `GRFFile::railtype_map` (`std::array<RailType, RAILTYPE_END>`), read and written in place. */
struct OpenTTDRailTypeMap { RailType *data; size_t size; };
/** A `GRFFile::roadtype_map` or `tramtype_map` (`std::array<RoadType, ROADTYPE_END>`), read and written in place. */
struct OpenTTDRoadTypeMap { RoadType *data; size_t size; };
enum GrfSpecFeature : uint8_t;
enum class StationType : uint8_t;
struct BaseStation;
struct OpenTTDCommandCost;
struct RoadStopSpec;
struct AirportSpec;
class Badge;
struct ObjectSpec;
struct SpriteGroup;
struct OpenTTDSpriteGroupServices;
struct WaterFeature;
struct SoundEntry;
class SpriteFile;
enum class SoundSource : uint8_t;
struct AirportTileSpec;
struct HouseSpec;
struct StationSpec;
struct OpenTTDStationService;
struct OpenTTDNewGRFSpecs;
struct ResolverObject;
struct NetworkClientInfo;
enum class RoadStopType : uint8_t;
struct OpenTTDStationCommandServices;
struct OpenTTDStationCatchmentServices;
struct OpenTTDRoadStopServices;
struct OpenTTDRoadCommandServices;
enum class RoadTileType : uint8_t;

/* Immutable table of world services; context may be null in the game, while test fixtures supply
 * their own world. Map predicates take a TileIndex value and return the original accessor's
 * underlying type (TileType, TropicZone and Slope are uint8_t, GetTileZ is int). Train reservation
 * services can reenter the Rust train owners. Random debug logging names this wrapper's location.
 * mark_dirty is MarkTileDirtyByTile and industry_gfx GetIndustryGfx. */
enum Foundation : uint8_t;
enum DiagDirection : uint8_t;
struct OpenTTDTownHandle; // Opaque native Town shell; never dereferenced in Rust.
struct OpenTTDTownState;
struct OpenTTDVehicle;
enum RoadType : uint8_t;
enum RoadBits : uint8_t;
enum Trackdir : uint8_t;
struct OpenTTDWaterGroundServices;
enum RoadTramType : bool;
struct OpenTTDTypeAvailabilityServices;
struct OpenTTDTranslationTables;
struct BridgeSpec;
struct HouseSpec;
struct ObjectSpec;
struct LanguageMetadata;
struct OpenTTDPbsServices;
struct OpenTTDMovementServices;
struct GRFFile;
struct OpenTTDCommandPostServices;
struct OpenTTDCompanyIdentityServices;
class RailTypeInfo;
struct OpenTTDSharedServices {
	/* The entry's context and random draw. */
	void *context;
	uint32_t (*random)(void *) noexcept OPENTTD_SERVICE_DEFAULT(random);
	/* Tables of other owners. */
	const OpenTTDCommandPostServices &(*command_post)() noexcept OPENTTD_SERVICE_DEFAULT(command_post);
	const OpenTTDCompanyIdentityServices *(*company_identity)() noexcept OPENTTD_SERVICE_DEFAULT(company_identity);
	const OpenTTDMapStatics *map = nullptr;
	const OpenTTDMovementServices *movement = nullptr;
	const OpenTTDNewGRFSpecs *newgrf_specs = nullptr;
	const OpenTTDPbsServices *(*pbs_services)(const OpenTTDSharedServices *) noexcept OPENTTD_SERVICE_DEFAULT(pbs_services);
	const OpenTTDRoadCommandServices *(*road_commands)() noexcept OPENTTD_SERVICE_DEFAULT(road_commands);
	const OpenTTDRoadStopServices *(*road_stops)() noexcept OPENTTD_SERVICE_DEFAULT(road_stops);
	const OpenTTDSettingAddresses *settings = nullptr;
	OpenTTDSnowLineSupport snow_line_support;
	const OpenTTDStationCatchmentServices *(*station_catchment)() noexcept OPENTTD_SERVICE_DEFAULT(station_catchment);
	const OpenTTDStationCommandServices *(*station_commands)() noexcept OPENTTD_SERVICE_DEFAULT(station_commands);
	const OpenTTDTranslationTables *translation_tables = nullptr;
	const OpenTTDTypeAvailabilityServices *(*type_availability)() noexcept OPENTTD_SERVICE_DEFAULT(type_availability);
	const OpenTTDWaterGroundServices *(*water_services)() noexcept OPENTTD_SERVICE_DEFAULT(water_services); ///< Immutable table; getter avoids recursive static initialization.
	/* Companies. */
	bool (*company_human)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(company_human);
	bool (*company_valid)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(company_valid);
	uint8_t (*current_company)() noexcept OPENTTD_SERVICE_DEFAULT(current_company);
	uint8_t (*local_company)() noexcept OPENTTD_SERVICE_DEFAULT(local_company);
	uint8_t (*next_company)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(next_company);
	void (*set_local_company_id)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_local_company_id);
	/* Game state and settings, read as values. */
	bool (*autoslope)() noexcept OPENTTD_SERVICE_DEFAULT(autoslope);
	bool (*build_on_slopes)() noexcept OPENTTD_SERVICE_DEFAULT(build_on_slopes);
	uint32_t (*cargo_name)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(cargo_name);
	bool (*disaster_sound)() noexcept OPENTTD_SERVICE_DEFAULT(disaster_sound);
	bool (*forbid_90_deg)() noexcept OPENTTD_SERVICE_DEFAULT(forbid_90_deg);
	bool (*no_jetcrash)() noexcept OPENTTD_SERVICE_DEFAULT(no_jetcrash);
	uint8_t (*plane_crashes)() noexcept OPENTTD_SERVICE_DEFAULT(plane_crashes);
	uint8_t (*plane_speed)() noexcept OPENTTD_SERVICE_DEFAULT(plane_speed);
	bool (*recession)() noexcept OPENTTD_SERVICE_DEFAULT(recession);
	bool (*service_at_helipad)() noexcept OPENTTD_SERVICE_DEFAULT(service_at_helipad);
	bool (*station_serve_neutral)() noexcept OPENTTD_SERVICE_DEFAULT(station_serve_neutral);
	uint64_t (*tick_counter)() noexcept OPENTTD_SERVICE_DEFAULT(tick_counter);
	/* Map reads and writes. */
	OpenTTDFoundationSlope (*apply_foundation)(Foundation, Slope) noexcept OPENTTD_SERVICE_DEFAULT(apply_foundation);
	uint16_t (*bridge_speed)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_speed);
	void (*clear_bridge_middle)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(clear_bridge_middle);
	uint16_t (*depot_index)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(depot_index);
	uint16_t (*industry_gfx)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(industry_gfx);
	void (*make_shore)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(make_shore);
	void (*make_snow)(uint32_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(make_snow);
	uint32_t (*map_max_x)() noexcept OPENTTD_SERVICE_DEFAULT(map_max_x);
	uint32_t (*map_max_y)() noexcept OPENTTD_SERVICE_DEFAULT(map_max_y);
	void (*set_fence)(uint32_t, DiagDirection, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_fence);
	void (*set_tile_owner)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_tile_owner);
	void (*set_tropic_zone)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_tropic_zone);
	int32_t (*tile_max_z)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tile_max_z);
	uint8_t (*tile_slope)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tile_slope);
	bool (*tile_valid)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tile_valid);
	int32_t (*tile_z)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tile_z);
	uint16_t (*town_index)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(town_index);
	/* Rail types. */
	uint8_t (*rail_type_acceleration_type)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_acceleration_type);
	OpenTTDBadgeSpan (*rail_type_badges)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_badges);
	uint64_t (*rail_type_compatible_railtypes)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_compatible_railtypes);
	uint16_t (*rail_type_cost_multiplier)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_cost_multiplier);
	uint8_t (*rail_type_curve_speed)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_curve_speed);
	uint8_t (*rail_type_flags)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_flags);
	const RailTypeInfo *(*rail_type_info)(RailType) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_info);
	uint64_t (*rail_type_introduces_railtypes)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_introduces_railtypes);
	int32_t (*rail_type_introduction_date)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_introduction_date);
	uint64_t (*rail_type_introduction_required_railtypes)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_introduction_required_railtypes);
	uint32_t (*rail_type_label)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_label);
	uint16_t (*rail_type_maintenance_multiplier)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_maintenance_multiplier);
	uint16_t (*rail_type_max_speed)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_max_speed);
	uint64_t (*rail_type_powered_railtypes)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_powered_railtypes);
	/* Road. */
	uint8_t (*road_bits)(uint32_t, uint8_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(road_bits);
	bool (*road_powered)(uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(road_powered);
	void (*set_crossing_reserved)(uint32_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(set_crossing_reserved);
	void (*set_road_bits)(uint32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_road_bits);
	void (*set_road_directions)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_road_directions);
	void (*set_road_owner)(uint32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_road_owner);
	void (*set_road_type)(uint32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_road_type);
	/* Stations and waypoints. */
	BaseStation *(*base_station)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(base_station);
	void (*for_each_station)(void *, void (*)(void *, const OpenTTDStation *, OpenTTDStationService *, uint16_t)) noexcept OPENTTD_SERVICE_DEFAULT(for_each_station); ///< Live Station::Iterate(); resolves the next slot after each visit, including reentry.
	uint8_t *(*station_had_vehicle_of_type_field)(Station *) noexcept OPENTTD_SERVICE_DEFAULT(station_had_vehicle_of_type_field);
	bool (*waypoint_is_single_tile)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(waypoint_is_single_tile);
	/* Towns. */
	const HouseSpec *(*house_spec_get)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(house_spec_get);
	OpenTTDTownHandle *(*town_by_id)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(town_by_id);
	size_t (*town_count)() noexcept OPENTTD_SERVICE_DEFAULT(town_count);
	uint32_t (*town_next_id)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(town_next_id);
	OpenTTDTownState *(*town_owner)(const OpenTTDTownHandle *) noexcept OPENTTD_SERVICE_DEFAULT(town_owner);
	OpenTTDTownState *(*town_owner_by_id)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(town_owner_by_id);
	/* Vehicles. */
	OpenTTDVehicle *(*vehicle_next)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(vehicle_next);
	/* NewGRF files and callbacks. */
	SoundEntry *(*allocate_sound)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(allocate_sound);
	void (*badge_list_assign)(std::vector<BadgeID> *, const BadgeID *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(badge_list_assign);
	void (*badge_set_flags)(Badge *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(badge_set_flags);
	void (*badge_set_grf_file)(Badge *, const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(badge_set_grf_file);
	void (*badge_set_local_id)(Badge *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(badge_set_local_id);
	void (*badge_set_name)(Badge *, StringID) noexcept OPENTTD_SERVICE_DEFAULT(badge_set_name);
	void (*badge_set_sprite_group)(Badge *, uint8_t, const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(badge_set_sprite_group);
	uint8_t (*bridge_spec_ctrl_flags)(const BridgeSpec *) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_ctrl_flags);
	BridgeSpec *(*bridge_spec_get)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_get);
	StringID *(*bridge_spec_material)(BridgeSpec *) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_material);
	void (*bridge_spec_set_avail_year)(BridgeSpec *, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_set_avail_year);
	void (*bridge_spec_set_ctrl_flags)(BridgeSpec *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_set_ctrl_flags);
	void (*bridge_spec_set_flags)(BridgeSpec *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_set_flags);
	void (*bridge_spec_set_max_length)(BridgeSpec *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_set_max_length);
	void (*bridge_spec_set_min_length)(BridgeSpec *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_set_min_length);
	void (*bridge_spec_set_pillar_flags)(BridgeSpec *, size_t, Axis, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_set_pillar_flags);
	void (*bridge_spec_set_price)(BridgeSpec *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_set_price);
	void (*bridge_spec_set_speed)(BridgeSpec *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_set_speed);
	bool (*bridge_spec_sprite_table_empty)(const BridgeSpec *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_sprite_table_empty);
	PalSpriteID *(*bridge_spec_sprite_table_entry)(BridgeSpec *, size_t, size_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_sprite_table_entry);
	void (*bridge_spec_sprite_table_piece_resize)(BridgeSpec *, size_t, size_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_sprite_table_piece_resize);
	void (*bridge_spec_sprite_table_resize)(BridgeSpec *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_sprite_table_resize);
	size_t (*bridge_spec_sprite_table_size)(const BridgeSpec *) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_sprite_table_size);
	StringID *(*bridge_spec_transport_name)(BridgeSpec *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_spec_transport_name);
	size_t (*copyable_badges)(OpenTTDBadgeSpan, OpenTTDBadgeSpan, GrfSpecFeature, BadgeID *) noexcept OPENTTD_SERVICE_DEFAULT(copyable_badges);
	void (*currency_spec_code_clear)(size_t) noexcept OPENTTD_SERVICE_DEFAULT(currency_spec_code_clear);
	void (*currency_spec_set_name)(size_t, StringID) noexcept OPENTTD_SERVICE_DEFAULT(currency_spec_set_name);
	void (*currency_spec_set_prefix)(size_t, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(currency_spec_set_prefix);
	void (*currency_spec_set_rate)(size_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(currency_spec_set_rate);
	void (*currency_spec_set_separator)(size_t, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(currency_spec_set_separator);
	void (*currency_spec_set_suffix)(size_t, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(currency_spec_set_suffix);
	void (*currency_spec_set_symbol_pos)(size_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(currency_spec_set_symbol_pos);
	void (*currency_spec_set_to_euro)(size_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(currency_spec_set_to_euro);
	void (*error_unknown_callback_result)(uint32_t, uint16_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(error_unknown_callback_result);
	Badge *(*get_badge)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_badge);
	uint32_t (*get_badge_variable_result)(const GRFFile *, const BadgeID *, size_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_badge_variable_result);
	uint32_t (*get_company_info)(uint8_t, const Livery *) noexcept OPENTTD_SERVICE_DEFAULT(get_company_info);
	void (*get_error_message_from_location_callback_result)(OpenTTDCommandCost *, uint16_t, const int32_t *, size_t, const GRFFile *, StringID) noexcept OPENTTD_SERVICE_DEFAULT(get_error_message_from_location_callback_result);
	const LanguageMetadata *(*get_language)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(get_language);
	uint32_t (*get_num_sounds)() noexcept OPENTTD_SERVICE_DEFAULT(get_num_sounds);
	uint32_t (*get_or_create_badge)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(get_or_create_badge);
	SoundEntry *(*get_sound)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(get_sound);
	bool (*grf_boolean_callback)(const GRFFile *, uint16_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_boolean_callback);
	uint8_t (*grf_cargo_map)(const GRFFile *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_cargo_map);
	void (*grf_file_airportspec_clear)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_airportspec_clear);
	AirportSpec *(*grf_file_airportspec_get)(const GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_airportspec_get);
	AirportSpec *(*grf_file_airportspec_make_unique)(GRFFile *, size_t, const AirportSpec *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_airportspec_make_unique);
	void (*grf_file_airportspec_resize)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_airportspec_resize);
	void (*grf_file_airportspec_shrink_to_fit)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_airportspec_shrink_to_fit);
	size_t (*grf_file_airportspec_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_airportspec_size);
	void (*grf_file_airtspec_clear)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_airtspec_clear);
	AirportTileSpec *(*grf_file_airtspec_get)(const GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_airtspec_get);
	AirportTileSpec *(*grf_file_airtspec_make_unique)(GRFFile *, size_t, const AirportTileSpec *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_airtspec_make_unique);
	void (*grf_file_airtspec_resize)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_airtspec_resize);
	void (*grf_file_airtspec_shrink_to_fit)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_airtspec_shrink_to_fit);
	size_t (*grf_file_airtspec_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_airtspec_size);
	GRFFile *(*grf_file_at_or_null)(size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_at_or_null);
	uint32_t (*grf_file_badge_list)(const GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_badge_list);
	void (*grf_file_badge_list_clear)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_badge_list_clear);
	void (*grf_file_badge_list_push_back)(GRFFile *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_badge_list_push_back);
	void (*grf_file_badge_list_reserve)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_badge_list_reserve);
	size_t (*grf_file_badge_list_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_badge_list_size);
	bool (*grf_file_badge_map_find)(const GRFFile *, uint16_t, uint32_t *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_badge_map_find);
	OpenTTDCargoLabels (*grf_file_cargo_list)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_cargo_list);
	void (*grf_file_cargo_list_assign)(GRFFile *, OpenTTDCargoLabels) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_cargo_list_assign);
	bool (*grf_file_cargo_list_is_fallback)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_cargo_list_is_fallback);
	void (*grf_file_cargo_list_resize)(GRFFile *, size_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_cargo_list_resize);
	void (*grf_file_cargo_map_fill)(GRFFile *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_cargo_map_fill);
	void (*grf_file_grf_features_set)(GRFFile *, GrfSpecFeature) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_grf_features_set);
	void (*grf_file_housespec_clear)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_housespec_clear);
	HouseSpec *(*grf_file_housespec_get)(const GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_housespec_get);
	HouseSpec *(*grf_file_housespec_make_unique)(GRFFile *, size_t, const HouseSpec *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_housespec_make_unique);
	void (*grf_file_housespec_resize)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_housespec_resize);
	void (*grf_file_housespec_shrink_to_fit)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_housespec_shrink_to_fit);
	size_t (*grf_file_housespec_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_housespec_size);
	uint32_t (*grf_file_id)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_id);
	void (*grf_file_language_map_case_map_push_back)(GRFFile *, uint8_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_language_map_case_map_push_back);
	void (*grf_file_language_map_gender_map_push_back)(GRFFile *, uint8_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_language_map_gender_map_push_back);
	void (*grf_file_language_map_set_plural_form)(GRFFile *, uint8_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_language_map_set_plural_form);
	OpenTTDByteSpan (*grf_file_name)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_name);
	uint16_t (*grf_file_num_sounds)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_num_sounds);
	ObjectSpec *(*grf_file_objectspec_get)(const GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_objectspec_get);
	ObjectSpec *(*grf_file_objectspec_make_unique)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_objectspec_make_unique);
	void (*grf_file_objectspec_resize)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_objectspec_resize);
	size_t (*grf_file_objectspec_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_objectspec_size);
	void (*grf_file_param_resize)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_param_resize);
	size_t (*grf_file_param_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_param_size);
	OpenTTDRailTypeLabels (*grf_file_railtype_list)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_railtype_list);
	OpenTTDRailTypeMap (*grf_file_railtype_map)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_railtype_map);
	RoadStopSpec *(*grf_file_roadstops_get)(const GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_roadstops_get);
	RoadStopSpec *(*grf_file_roadstops_make_unique)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_roadstops_make_unique);
	void (*grf_file_roadstops_resize)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_roadstops_resize);
	size_t (*grf_file_roadstops_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_roadstops_size);
	OpenTTDRoadTypeLabels (*grf_file_roadtype_list)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_roadtype_list);
	OpenTTDRoadTypeMap (*grf_file_roadtype_map)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_roadtype_map);
	void (*grf_file_set_badge_map)(GRFFile *, uint16_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_badge_map);
	void (*grf_file_set_canal_local_properties_callback_mask)(GRFFile *, size_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_canal_local_properties_callback_mask);
	void (*grf_file_set_canal_local_properties_flags)(GRFFile *, size_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_canal_local_properties_flags);
	void (*grf_file_set_cargo_list)(GRFFile *, uint32_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_cargo_list);
	void (*grf_file_set_cargo_list_is_fallback)(GRFFile *, bool) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_cargo_list_is_fallback);
	void (*grf_file_set_cargo_map)(GRFFile *, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_cargo_map);
	void (*grf_file_set_grf_version)(GRFFile *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_grf_version);
	void (*grf_file_set_grfid)(GRFFile *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_grfid);
	void (*grf_file_set_num_sounds)(GRFFile *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_num_sounds);
	void (*grf_file_set_param)(GRFFile *, size_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_param);
	void (*grf_file_set_price_base_multipliers)(GRFFile *, size_t, int8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_price_base_multipliers);
	void (*grf_file_set_sound_offset)(GRFFile *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_sound_offset);
	void (*grf_file_set_traininfo_vehicle_pitch)(GRFFile *, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_traininfo_vehicle_pitch);
	void (*grf_file_set_traininfo_vehicle_width)(GRFFile *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_traininfo_vehicle_width);
	uint32_t (*grf_file_sound_offset)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_sound_offset);
	StationSpec *(*grf_file_stations_get)(const GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_stations_get);
	StationSpec *(*grf_file_stations_make_unique)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_stations_make_unique);
	void (*grf_file_stations_resize)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_stations_resize);
	size_t (*grf_file_stations_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_stations_size);
	int32_t (*grf_file_traininfo_vehicle_pitch)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_traininfo_vehicle_pitch);
	uint32_t (*grf_file_traininfo_vehicle_width)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_traininfo_vehicle_width);
	OpenTTDRoadTypeLabels (*grf_file_tramtype_list)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_tramtype_list);
	OpenTTDRoadTypeMap (*grf_file_tramtype_map)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_tramtype_map);
	uint8_t (*grf_file_version)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_version);
	uint32_t (*grf_parameter)(const GRFFile *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_parameter);
	int32_t (*grf_price_shift)(const GRFFile *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_price_shift);
	StringID *(*house_spec_building_name)(HouseSpec *) noexcept OPENTTD_SERVICE_DEFAULT(house_spec_building_name);
	uint8_t (*language_metadata_get_case_index)(const LanguageMetadata *, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(language_metadata_get_case_index);
	uint8_t (*language_metadata_get_gender_index)(const LanguageMetadata *, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(language_metadata_get_gender_index);
	void (*mark_badge_seen)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(mark_badge_seen);
	uint32_t (*nearby_tile_information)(uint32_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(nearby_tile_information);
	void (*object_spec_set_callback_mask)(ObjectSpec *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(object_spec_set_callback_mask);
	void (*object_spec_set_class_index)(ObjectSpec *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(object_spec_set_class_index);
	void (*sound_entry_assign)(SoundEntry *, size_t, const SoundEntry *) noexcept OPENTTD_SERVICE_DEFAULT(sound_entry_assign);
	void (*sound_entry_set_file)(SoundEntry *, size_t, SpriteFile *) noexcept OPENTTD_SERVICE_DEFAULT(sound_entry_set_file);
	void (*sound_entry_set_file_offset)(SoundEntry *, size_t, size_t) noexcept OPENTTD_SERVICE_DEFAULT(sound_entry_set_file_offset);
	void (*sound_entry_set_grf_container_ver)(SoundEntry *, size_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(sound_entry_set_grf_container_ver);
	void (*sound_entry_set_priority)(SoundEntry *, size_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(sound_entry_set_priority);
	void (*sound_entry_set_source)(SoundEntry *, size_t, SoundSource) noexcept OPENTTD_SERVICE_DEFAULT(sound_entry_set_source);
	void (*sound_entry_set_volume)(SoundEntry *, size_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(sound_entry_set_volume);
	const OpenTTDSpriteGroupServices *(*sprite_groups)() noexcept OPENTTD_SERVICE_DEFAULT(sprite_groups);
	uint32_t (*terrain_type)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(terrain_type);
	WaterFeature *(*water_feature)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(water_feature);
	void (*water_feature_set_grffile)(WaterFeature *, const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(water_feature_set_grffile);
	void (*water_feature_set_group)(WaterFeature *, const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(water_feature_set_group);
	/* Native library operations. */
	size_t (*kdtree_partition)(OpenTTDKdtreeKey *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(kdtree_partition);
	NetworkClientInfo *(*network_client_info)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(network_client_info);
	const uint8_t *(*string_data)(const void *, size_t *) noexcept OPENTTD_SERVICE_DEFAULT(string_data);
	size_t (*utf8_length)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(utf8_length);
	/* Presentation: sound, dirty marks and cost animation. */
	void (*cost_animation)(int32_t, int32_t, int32_t, int64_t) noexcept OPENTTD_SERVICE_DEFAULT(cost_animation);
	void (*mark_dirty)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(mark_dirty);
	void (*mark_dirty_height)(uint32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(mark_dirty_height);
	void (*play_sound)(uint32_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(play_sound);
	void (*play_tile_sound)(const GRFFile *, uint16_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(play_tile_sound);
	void (*screen_dirty)() noexcept OPENTTD_SERVICE_DEFAULT(screen_dirty);
	/* Fatal and diagnostic paths. */
	void (*bad_variant_access)() noexcept OPENTTD_SERVICE_DEFAULT(bad_variant_access);
	void (*fatal_error)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(fatal_error);
	void (*not_reached)(const char *, size_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(not_reached);
	void (*yapf_rail_dump_state)(const uint32_t *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(yapf_rail_dump_state);
};
/** Shared save/reseed/restore of BOTH original RNG streams. */
struct OpenTTDRandomSeeds { uint32_t random[2], interactive[2]; };
struct OpenTTDRandomServices {
	void (*restore)(OpenTTDRandomSeeds) noexcept OPENTTD_SERVICE_DEFAULT(restore);
	OpenTTDRandomSeeds (*save)() noexcept OPENTTD_SERVICE_DEFAULT(save);
	void (*set_seed)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_seed);
};
/* Fixed-underlying native enum declarations keep standalone ABI consumers lean. */
enum DiagDirection : uint8_t;
enum TrackBits : uint8_t;
enum SignalType : uint8_t;
enum SignalState : uint8_t;
enum Axis : uint8_t;
enum TransportType : uint8_t;
enum Track : uint8_t;
enum class RailTileType : uint8_t;
enum class RailGroundType : uint8_t;
enum SignalVariant : uint8_t;

/* Canonical rail/signal map leaves. A consuming owner calls each phase only at
 * the source observation point; signal writes are immediate. No map pointer,
 * whole tile record, opcode or allocation crosses this boundary. */
struct OpenTTDRailServices;
struct OpenTTDRailMapServices {
	void (*cycle_signal_side)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(cycle_signal_side);
	bool (*depot_reserved)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(depot_reserved);
	const OpenTTDRailServices *ground;
	void (*make_rail_depot)(uint32_t, uint8_t, uint16_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(make_rail_depot);
	void (*make_rail_normal)(uint32_t, uint8_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(make_rail_normal);
	TrackBits (*rail_reservation)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(rail_reservation);
	void (*set_depot_exit)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_depot_exit);
	void (*set_has_signals)(uint32_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(set_has_signals);
	void (*set_present_signals)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_present_signals);
	void (*set_rail_type)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_rail_type);
	void (*set_signal_state)(uint32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_signal_state);
	void (*set_signal_states)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_signal_states);
	void (*set_signal_type)(uint32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_signal_type);
	void (*set_signal_variant)(uint32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_signal_variant);
	void (*set_track_bits)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_track_bits);
	void (*set_track_reservation)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_track_reservation);
	SignalVariant (*signal_variant)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(signal_variant);
};
/* Standalone fixtures without a game map: map predicates return zero and writes do nothing. */
template <typename Result, typename... Args>
Result OpenTTDFixtureMapService(Args...) noexcept
{
	if constexpr (!std::is_void_v<Result>) return Result{};
}
inline OpenTTDSharedServices OpenTTDFixtureSharedServices(void *context, uint32_t (*random)(void *) noexcept) noexcept
{
	/* The snow line's fallback height, zero as the support table's was. */
	static const uint8_t snow_line_height = 0;
	static const OpenTTDSettingAddresses settings = [] {
		OpenTTDSettingAddresses catalog{};
		catalog.snow_line_height = &snow_line_height;
		return catalog;
	}();
	return {
		.context = context,
		.random = random,
		.settings = &settings,
		.snow_line_support = {},
		.current_company = []() noexcept -> uint8_t { return UINT8_MAX; },
		.next_company = [](uint8_t) noexcept -> uint8_t { return UINT8_MAX; },
		.recession = OpenTTDFixtureMapService<bool>,
		.tick_counter = OpenTTDFixtureMapService<uint64_t>,
		.industry_gfx = OpenTTDAbortService<uint16_t (*)(uint32_t) noexcept>::Call,
		.town_count = OpenTTDFixtureMapService<size_t>,
	};
}
#endif /* RUST_SHARED_SERVICES_TABLE_H */
