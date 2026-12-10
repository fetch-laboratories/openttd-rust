/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file shared_services_table.h The shared, random and rail-map service tables C++ fills for Rust; only the C++ that fills or calls them includes this header. */
#ifndef RUST_SHARED_SERVICES_TABLE_H
#define RUST_SHARED_SERVICES_TABLE_H
#include "services_ffi.h"
#include "abi-record-setting_addresses.h"
#include "../strings_type.h"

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
struct WaterFeature;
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
enum ClearGround : uint8_t;
enum TreeGround : uint8_t;
enum Foundation : uint8_t;
enum DiagDirection : uint8_t;
struct OpenTTDTownHandle; // Opaque native Town shell; never dereferenced in Rust.
struct OpenTTDTownState;
struct OpenTTDVehicle;
struct Train; // Native Train shell; never dereferenced in Rust.
enum RoadType : uint8_t;
enum RoadBits : uint8_t;
enum Trackdir : uint8_t;
struct OpenTTDWaterGroundServices;
enum RoadTramType : bool;
struct OpenTTDClearSquareServices {

	bool (*generating_world)() noexcept OPENTTD_SERVICE_DEFAULT(generating_world);
};
struct OpenTTDTypeAvailabilityServices;
struct OpenTTDPbsServices;
struct OpenTTDMovementServices;
struct GRFFile;
struct OpenTTDCommandPostServices;
struct CompanyInfrastructure;
class RailTypeInfo;
struct OpenTTDSharedServices {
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
	uint16_t (*rail_type_max_speed)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_max_speed);
	uint64_t (*rail_type_powered_railtypes)(const RailTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(rail_type_powered_railtypes);
	const OpenTTDCommandPostServices &(*command_post)() noexcept OPENTTD_SERVICE_DEFAULT(command_post);
	const OpenTTDMovementServices *movement = nullptr;
	void (*set_tile_owner)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_tile_owner);
	bool (*autoslope)() noexcept OPENTTD_SERVICE_DEFAULT(autoslope);
	uint8_t (*bay_stop_direction)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(bay_stop_direction);
	uint16_t (*bridge_speed)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(bridge_speed);
	bool (*build_on_slopes)() noexcept OPENTTD_SERVICE_DEFAULT(build_on_slopes);
	uint32_t (*cargo_name)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(cargo_name);
	OpenTTDClearSquareServices clear_square_services;
	bool (*company_human)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(company_human);
	CompanyInfrastructure *(*company_infrastructure)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(company_infrastructure);
	bool (*company_valid)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(company_valid);
	void *context;
	void (*cost_animation)(int32_t, int32_t, int32_t, int64_t) noexcept OPENTTD_SERVICE_DEFAULT(cost_animation);
	uint8_t (*current_company)() noexcept OPENTTD_SERVICE_DEFAULT(current_company);
	uint16_t (*depot_index)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(depot_index);
	bool (*disaster_sound)() noexcept OPENTTD_SERVICE_DEFAULT(disaster_sound);
	uint8_t (*drive_through_axis)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(drive_through_axis);
	bool (*forbid_90_deg)() noexcept OPENTTD_SERVICE_DEFAULT(forbid_90_deg);
	const HouseSpec *(*house_spec_get)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(house_spec_get);
	uint16_t (*industry_gfx)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(industry_gfx);
	bool (*is_bay_stop)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(is_bay_stop);
	bool (*is_drive_through_stop)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(is_drive_through_stop);
	uint8_t (*local_company)() noexcept OPENTTD_SERVICE_DEFAULT(local_company);
	void (*set_local_company_id)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_local_company_id);
	const OpenTTDMapStatics *map = nullptr;
	const OpenTTDSettingAddresses *settings = nullptr;
	uint32_t (*map_max_x)() noexcept OPENTTD_SERVICE_DEFAULT(map_max_x);
	uint32_t (*map_max_y)() noexcept OPENTTD_SERVICE_DEFAULT(map_max_y);
	void (*mark_dirty)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(mark_dirty);
	void (*mark_dirty_height)(uint32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(mark_dirty_height);
	uint8_t (*next_company)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(next_company);
	bool (*no_jetcrash)() noexcept OPENTTD_SERVICE_DEFAULT(no_jetcrash);
	uint8_t (*plane_crashes)() noexcept OPENTTD_SERVICE_DEFAULT(plane_crashes);
	uint8_t (*plane_speed)() noexcept OPENTTD_SERVICE_DEFAULT(plane_speed);
	uint32_t (*random)(void *) noexcept OPENTTD_SERVICE_DEFAULT(random);
	uint8_t (*road_bits)(uint32_t, uint8_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(road_bits);
	bool (*crossing_reserved)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(crossing_reserved);
	void (*set_crossing_reserved)(uint32_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(set_crossing_reserved);
	bool (*may_have_road)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(may_have_road);
	void (*set_road_bits)(uint32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_road_bits);
	void (*set_road_type)(uint32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_road_type);
	void (*set_road_owner)(uint32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_road_owner);
	void (*set_road_directions)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_road_directions);
	bool (*road_powered)(uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(road_powered);
	const OpenTTDTypeAvailabilityServices *(*type_availability)() noexcept OPENTTD_SERVICE_DEFAULT(type_availability);
	const OpenTTDPbsServices *(*pbs_services)(const OpenTTDSharedServices *) noexcept OPENTTD_SERVICE_DEFAULT(pbs_services);
	bool (*service_at_helipad)() noexcept OPENTTD_SERVICE_DEFAULT(service_at_helipad);
	void (*clear_bridge_middle)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(clear_bridge_middle);
	void (*set_tropic_zone)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_tropic_zone);
	OpenTTDSnowLineSupport snow_line_support;
	uint16_t (*station_index)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(station_index);
	uint8_t (*station_had_vehicle_of_type)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(station_had_vehicle_of_type);
	void (*station_add_vehicle_of_type)(uint16_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(station_add_vehicle_of_type);
	uint8_t *(*station_had_vehicle_of_type_field)(Station *) noexcept OPENTTD_SERVICE_DEFAULT(station_had_vehicle_of_type_field);
	uint32_t (*station_xy)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(station_xy);
	BaseStation *(*base_station)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(base_station);
	uint32_t (*base_station_xy)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(base_station_xy);
	uint8_t (*station_facilities)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(station_facilities);
	bool (*waypoint_is_single_tile)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(waypoint_is_single_tile);
	const OpenTTDRoadCommandServices *(*road_commands)() noexcept OPENTTD_SERVICE_DEFAULT(road_commands);
	size_t (*kdtree_partition)(OpenTTDKdtreeKey *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(kdtree_partition);
	const OpenTTDStationCommandServices *(*station_commands)() noexcept OPENTTD_SERVICE_DEFAULT(station_commands);
	const OpenTTDStationCatchmentServices *(*station_catchment)() noexcept OPENTTD_SERVICE_DEFAULT(station_catchment);
	bool (*station_serve_neutral)() noexcept OPENTTD_SERVICE_DEFAULT(station_serve_neutral);
	StationType (*station_type)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(station_type);

	uint32_t (*town_next_id)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(town_next_id);
	OpenTTDTownHandle *(*town_by_id)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(town_by_id);
	OpenTTDTownState *(*town_owner_by_id)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(town_owner_by_id);
	size_t (*utf8_length)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(utf8_length);
	OpenTTDVehicle *(*vehicle_next)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(vehicle_next);
	int32_t (*tile_max_z)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tile_max_z);
	uint8_t (*tile_owner)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tile_owner);
	uint8_t (*tile_slope)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tile_slope);
	uint8_t (*tile_type)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tile_type);
	bool (*tile_valid)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tile_valid);
	int32_t (*tile_z)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tile_z);
	uint16_t (*town_index)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(town_index);
	OpenTTDTownState *(*town_owner)(const OpenTTDTownHandle *) noexcept OPENTTD_SERVICE_DEFAULT(town_owner);
	Trackdir (*train_trackdir)(const Train *) noexcept OPENTTD_SERVICE_DEFAULT(train_trackdir);
	uint8_t (*tropic_zone)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tropic_zone);
	void (*update_level_crossing)(uint32_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(update_level_crossing);
	bool (*recession)() noexcept OPENTTD_SERVICE_DEFAULT(recession);
	uint64_t (*tick_counter)() noexcept OPENTTD_SERVICE_DEFAULT(tick_counter);
	size_t (*town_count)() noexcept OPENTTD_SERVICE_DEFAULT(town_count);

	OpenTTDFoundationSlope (*apply_foundation)(Foundation, Slope) noexcept OPENTTD_SERVICE_DEFAULT(apply_foundation);
	ClearGround (*clear_ground)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(clear_ground);
	void (*make_shore)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(make_shore);
	void (*make_snow)(uint32_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(make_snow);
	void (*play_sound)(uint32_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(play_sound);
	void (*play_tile_sound)(const GRFFile *, uint16_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(play_tile_sound);
	void (*set_fence)(uint32_t, DiagDirection, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_fence);
	TreeGround (*tree_ground)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tree_ground);
	const OpenTTDWaterGroundServices *(*water_services)() noexcept OPENTTD_SERVICE_DEFAULT(water_services); ///< Immutable table; getter avoids recursive static initialization.
	void (*for_each_station)(void *, void (*)(void *, const OpenTTDStation *, OpenTTDStationService *, uint16_t)) noexcept OPENTTD_SERVICE_DEFAULT(for_each_station); ///< Live Station::Iterate(); resolves the next slot after each visit, including reentry.
	const OpenTTDRoadStopServices *(*road_stops)() noexcept OPENTTD_SERVICE_DEFAULT(road_stops);
	uint32_t (*nearby_tile)(uint8_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(nearby_tile);
	uint32_t (*nearby_tile_information)(uint32_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(nearby_tile_information);
	void (*get_error_message_from_location_callback_result)(OpenTTDCommandCost *, uint16_t, const int32_t *, size_t, const GRFFile *, StringID) noexcept OPENTTD_SERVICE_DEFAULT(get_error_message_from_location_callback_result);
	NetworkClientInfo *(*network_client_info)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(network_client_info);
	void (*screen_dirty)() noexcept OPENTTD_SERVICE_DEFAULT(screen_dirty);
	const uint8_t *(*string_data)(const void *, size_t *) noexcept OPENTTD_SERVICE_DEFAULT(string_data);
	uint32_t (*terrain_type)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(terrain_type);

	void (*badge_set_grf_file)(Badge *, const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(badge_set_grf_file);
	void (*badge_set_local_id)(Badge *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(badge_set_local_id);
	void (*badge_set_name)(Badge *, StringID) noexcept OPENTTD_SERVICE_DEFAULT(badge_set_name);
	void (*badge_set_sprite_group)(Badge *, uint8_t, const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(badge_set_sprite_group);
	size_t (*copyable_badges)(OpenTTDBadgeSpan, OpenTTDBadgeSpan, GrfSpecFeature, BadgeID *) noexcept OPENTTD_SERVICE_DEFAULT(copyable_badges);
	Badge *(*get_badge)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_badge);
	uint32_t (*grf_file_badge_list)(const GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_badge_list);
	size_t (*grf_file_badge_list_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_badge_list_size);
	bool (*grf_file_badge_map_find)(const GRFFile *, uint16_t, uint32_t *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_badge_map_find);
	uint8_t (*grf_file_version)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_version);
	OpenTTDCargoLabels (*grf_file_cargo_list)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_cargo_list);
	void (*grf_file_cargo_list_assign)(GRFFile *, OpenTTDCargoLabels) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_cargo_list_assign);
	bool (*grf_file_cargo_list_is_fallback)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_cargo_list_is_fallback);
	void (*grf_file_cargo_list_resize)(GRFFile *, size_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_cargo_list_resize);
	void (*grf_file_cargo_map_fill)(GRFFile *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_cargo_map_fill);
	void (*grf_file_set_cargo_list)(GRFFile *, uint32_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_cargo_list);
	void (*grf_file_set_cargo_list_is_fallback)(GRFFile *, bool) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_cargo_list_is_fallback);
	void (*grf_file_set_cargo_map)(GRFFile *, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_cargo_map);
	void (*add_string_for_mapping)(uint32_t, StringID *) noexcept OPENTTD_SERVICE_DEFAULT(add_string_for_mapping);
	OpenTTDRailTypeLabels (*grf_file_railtype_list)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_railtype_list);
	OpenTTDRailTypeMap (*grf_file_railtype_map)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_railtype_map);
	OpenTTDRoadTypeLabels (*grf_file_roadtype_list)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_roadtype_list);
	OpenTTDRoadTypeMap (*grf_file_roadtype_map)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_roadtype_map);
	OpenTTDRoadTypeLabels (*grf_file_tramtype_list)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_tramtype_list);
	OpenTTDRoadTypeMap (*grf_file_tramtype_map)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_tramtype_map);
	int32_t (*grf_price_shift)(const GRFFile *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_price_shift);
	uint8_t (*grf_cargo_map)(const GRFFile *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_cargo_map);
	bool (*grf_boolean_callback)(const GRFFile *, uint16_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_boolean_callback);
	void (*error_unknown_callback_result)(uint32_t, uint16_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(error_unknown_callback_result);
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
	void (*grf_file_grf_features_set)(GRFFile *, GrfSpecFeature) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_grf_features_set);
	void (*grf_file_housespec_clear)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_housespec_clear);
	HouseSpec *(*grf_file_housespec_get)(const GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_housespec_get);
	HouseSpec *(*grf_file_housespec_make_unique)(GRFFile *, size_t, const HouseSpec *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_housespec_make_unique);
	void (*grf_file_housespec_resize)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_housespec_resize);
	void (*grf_file_housespec_shrink_to_fit)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_housespec_shrink_to_fit);
	size_t (*grf_file_housespec_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_housespec_size);
	uint32_t (*grf_file_id)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_id);
	OpenTTDByteSpan (*grf_file_name)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_name);
	void (*grf_file_param_resize)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_param_resize);
	size_t (*grf_file_param_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_param_size);
	void (*grf_file_set_grf_version)(GRFFile *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_grf_version);
	void (*grf_file_set_grfid)(GRFFile *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_grfid);
	void (*grf_file_set_param)(GRFFile *, size_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_param);
	void (*grf_file_set_traininfo_vehicle_pitch)(GRFFile *, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_traininfo_vehicle_pitch);
	void (*grf_file_set_traininfo_vehicle_width)(GRFFile *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_set_traininfo_vehicle_width);
	int32_t (*grf_file_traininfo_vehicle_pitch)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_traininfo_vehicle_pitch);
	uint32_t (*grf_file_traininfo_vehicle_width)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_traininfo_vehicle_width);
	ObjectSpec *(*grf_file_objectspec_get)(const GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_objectspec_get);
	size_t (*grf_file_objectspec_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_objectspec_size);
	RoadStopSpec *(*grf_file_roadstops_get)(const GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_roadstops_get);
	RoadStopSpec *(*grf_file_roadstops_make_unique)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_roadstops_make_unique);
	void (*grf_file_roadstops_resize)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_roadstops_resize);
	size_t (*grf_file_roadstops_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_roadstops_size);
	StationSpec *(*grf_file_stations_get)(const GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_stations_get);
	StationSpec *(*grf_file_stations_make_unique)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_stations_make_unique);
	void (*grf_file_stations_resize)(GRFFile *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_stations_resize);
	size_t (*grf_file_stations_size)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(grf_file_stations_size);
	uint32_t (*grf_parameter)(const GRFFile *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(grf_parameter);
	const OpenTTDNewGRFSpecs *newgrf_specs = nullptr;
	uint32_t (*get_badge_variable_result)(const GRFFile *, const BadgeID *, size_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_badge_variable_result);
	uint32_t (*get_company_info)(uint8_t, const Livery *) noexcept OPENTTD_SERVICE_DEFAULT(get_company_info);
	void (*yapf_rail_dump_state)(const uint32_t *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(yapf_rail_dump_state);
	void (*bad_variant_access)() noexcept OPENTTD_SERVICE_DEFAULT(bad_variant_access);
	void (*not_reached)() noexcept OPENTTD_SERVICE_DEFAULT(not_reached);
	void (*fatal_error)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(fatal_error);
	WaterFeature *(*water_feature)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(water_feature);
	void (*water_feature_set_grffile)(WaterFeature *, const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(water_feature_set_grffile);
	void (*water_feature_set_group)(WaterFeature *, const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(water_feature_set_group);
};
/** Shared save/reseed/restore of BOTH original RNG streams. */
struct OpenTTDRandomSeeds { uint32_t random[2], interactive[2]; };
struct OpenTTDRandomServices {
	OpenTTDRandomSeeds (*save)() noexcept OPENTTD_SERVICE_DEFAULT(save);
	void (*restore)(OpenTTDRandomSeeds) noexcept OPENTTD_SERVICE_DEFAULT(restore);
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
	const OpenTTDRailServices *ground;
	void (*set_signal_state)(uint32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_signal_state);
	/* Rail command, depot and level-crossing leaves (rail_cmd.rs). */
	RailType (*invalid_rail_type)() noexcept OPENTTD_SERVICE_DEFAULT(invalid_rail_type);
	void (*set_rail_type)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_rail_type);
	void (*set_track_bits)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_track_bits);
	void (*set_present_signals)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_present_signals);
	void (*set_signal_states)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_signal_states);
	void (*set_has_signals)(uint32_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(set_has_signals);
	void (*set_signal_type)(uint32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_signal_type);
	SignalVariant (*signal_variant)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(signal_variant);
	void (*set_signal_variant)(uint32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_signal_variant);
	void (*cycle_signal_side)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(cycle_signal_side);
	TrackBits (*rail_reservation)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(rail_reservation);
	void (*set_track_reservation)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_track_reservation);
	bool (*depot_reserved)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(depot_reserved);
	void (*set_depot_exit)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_depot_exit);
	void (*make_rail_normal)(uint32_t, uint8_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(make_rail_normal);
	void (*make_rail_depot)(uint32_t, uint8_t, uint16_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(make_rail_depot);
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
		.clear_square_services = {},
		.context = context,
		.current_company = []() noexcept -> uint8_t { return UINT8_MAX; },
		.industry_gfx = OpenTTDAbortService<uint16_t (*)(uint32_t) noexcept>::Call,
		.settings = &settings,
		.next_company = [](uint8_t) noexcept -> uint8_t { return UINT8_MAX; },
		.random = random,
		.snow_line_support = {},
		.recession = OpenTTDFixtureMapService<bool>,
		.tick_counter = OpenTTDFixtureMapService<uint64_t>,
		.town_count = OpenTTDFixtureMapService<size_t>,
	};
}
#endif /* RUST_SHARED_SERVICES_TABLE_H */
