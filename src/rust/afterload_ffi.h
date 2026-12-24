/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file afterload_ffi.h The Rust bodies of AfterLoadGame's map, station, town, subsidy, industry, object, cargo payment, engine, company, group, order and vehicle conversions, which AfterLoadGame calls behind each one's version gate (the company-face, group-number and order-backup ones test their own). */
#ifndef RUST_AFTERLOAD_FFI_H
#define RUST_AFTERLOAD_FFI_H
#include "services_ffi.h"
#include "town_ffi.h"
struct CompanySettings;
struct OpenTTDEngineCapabilitiesServices;
struct OpenTTDIndustryServices;
struct OpenTTDOrdersLeaves;
struct OpenTTDRoadCommandSlot;
struct OpenTTDTileOwnerContext;
struct OpenTTDVehicleServices;
struct VehicleDefaultSettings;
/** What openttd_rust_move_waypoints_to_base_stations returns; the caller raises an error, which leaves the old waypoints for openttd_rust_reset_old_waypoints. */
enum : uint8_t {
	OPENTTD_RUST_MOVE_WAYPOINTS_DONE = 0, ///< Every old waypoint is a waypoint of the station pool.
	OPENTTD_RUST_MOVE_WAYPOINTS_TOO_MANY = 1, ///< The original's SlError(STR_ERROR_TOO_MANY_STATIONS_LOADING).
	OPENTTD_RUST_MOVE_WAYPOINTS_INVALID_TILE = 2, ///< The original's SlErrorCorrupt("Waypoint with invalid tile").
};
/* A conversion that reached SlErrorCorrupt returns its message, null otherwise; the caller raises it. */
extern "C" {
void openttd_rust_after_load_stations(const OpenTTDSharedServices *);
void openttd_rust_move_buoys_to_waypoints(const OpenTTDOrdersLeaves *);
/* AfterLoadCompanyStats, which the cache check calls too. */
void openttd_rust_after_load_company_stats(const OpenTTDSharedServices *);
void openttd_rust_afterload_airport_animation_frame(const OpenTTDSharedServices *);
void openttd_rust_afterload_airport_rotation(const OpenTTDSharedServices *);
void openttd_rust_afterload_airport_sizes(const OpenTTDSharedServices *);
void openttd_rust_afterload_airport_storages(const OpenTTDSharedServices *);
void openttd_rust_afterload_animation_frame_to_m7(const OpenTTDSharedServices *);
void openttd_rust_afterload_blocked_station_reservations(const OpenTTDSharedServices *);
void openttd_rust_afterload_buoy_tile_owners(const OpenTTDSharedServices *);
const char *openttd_rust_afterload_canal_water_class(const OpenTTDSharedServices *);
void openttd_rust_afterload_canal_owner(const OpenTTDSharedServices *);
void openttd_rust_afterload_clean_loading_queues(const OpenTTDSharedServices *);
void openttd_rust_afterload_count_objects();
void openttd_rust_afterload_company_available_types(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_bankrupt_asked(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_calendar_years(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_faces(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_headquarters(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_inaugurated_years(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_landscaping_limits(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_liveries(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_livery_resets(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_max_loans(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_months_of_bankruptcy(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_names(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_renew_keep_length(const OpenTTDSharedServices *);
/* The client's company settings, or null for a dedicated server. */
void openttd_rust_afterload_company_renewal(const OpenTTDSharedServices *, const CompanySettings *);
void openttd_rust_afterload_company_tree_limits(const OpenTTDSharedServices *);
void openttd_rust_afterload_company_vehicle_defaults(const OpenTTDSharedServices *, const VehicleDefaultSettings *);
void openttd_rust_afterload_convert_town_owner(const OpenTTDSharedServices *);
void openttd_rust_afterload_engine_company_avail(const OpenTTDEngineCapabilitiesServices *);
void openttd_rust_afterload_engine_flags(const OpenTTDEngineCapabilitiesServices *);
void openttd_rust_afterload_engine_intro_dates(const OpenTTDEngineCapabilitiesServices *);
void openttd_rust_afterload_farm_fields(const OpenTTDIndustryServices *);
void openttd_rust_afterload_field_fences(const OpenTTDSharedServices *);
void openttd_rust_afterload_fill_loading_queues(const OpenTTDSharedServices *);
void openttd_rust_afterload_goods_ratings(const OpenTTDSharedServices *);
void openttd_rust_afterload_group_numbers(const OpenTTDSharedServices *);
void openttd_rust_afterload_group_replace_flags(const OpenTTDSharedServices *);
void openttd_rust_afterload_house_animation_frame(const OpenTTDSharedServices *);
void openttd_rust_afterload_house_construction_bits(const OpenTTDSharedServices *);
void openttd_rust_afterload_fix_cargo_payments();
void openttd_rust_afterload_house_protection(const OpenTTDSharedServices *);
void openttd_rust_afterload_house_type_to_m8(const OpenTTDSharedServices *);
void openttd_rust_afterload_hq_bits(const OpenTTDSharedServices *);
void openttd_rust_afterload_industry_animation_state(const OpenTTDSharedServices *);
void openttd_rust_afterload_industry_build_data();
void openttd_rust_afterload_industry_cargo_slots();
void openttd_rust_afterload_industry_cargo_types();
void openttd_rust_afterload_industry_exclusivity();
void openttd_rust_afterload_industry_founders();
void openttd_rust_afterload_industry_last_accepted();
void openttd_rust_afterload_industry_prod_years();
void openttd_rust_afterload_industry_storages(const OpenTTDSharedServices *);
const char *openttd_rust_afterload_industry_water_class_and_house_age(const OpenTTDSharedServices *);
void openttd_rust_afterload_larger_towns(const OpenTTDSharedServices *);
void openttd_rust_afterload_make_cargo_payments(const OpenTTDSharedServices *);
uint8_t openttd_rust_afterload_make_objects(const OpenTTDSharedServices *);
void openttd_rust_afterload_dead_company_tiles(const OpenTTDTileOwnerContext *);
void openttd_rust_afterload_depot_build_dates();
void openttd_rust_afterload_depot_indices(const OpenTTDOrdersLeaves *);
void openttd_rust_afterload_depot_names(const OpenTTDSharedServices *);
void openttd_rust_afterload_multitile_docks(const OpenTTDSharedServices *);
void openttd_rust_afterload_neutral_station_industries();
void openttd_rust_afterload_no_station_tiles(const OpenTTDSharedServices *);
void openttd_rust_afterload_oil_rig_links(const OpenTTDSharedServices *);
void openttd_rust_afterload_oil_rig_type(const OpenTTDSharedServices *);
void openttd_rust_afterload_rail_station_sizes(const OpenTTDSharedServices *);
const char *openttd_rust_afterload_road_owners(const OpenTTDSharedServices *, bool, bool);
void openttd_rust_afterload_scenario_company_years(const OpenTTDSharedServices *);
void openttd_rust_afterload_station_acceptance(const OpenTTDSharedServices *);
void openttd_rust_afterload_station_build_dates(const OpenTTDSharedServices *);
void openttd_rust_afterload_station_docking_tiles(const OpenTTDSharedServices *);
void openttd_rust_afterload_station_industry_names(const OpenTTDSharedServices *);
void openttd_rust_afterload_station_last_vehicle_type(const OpenTTDSharedServices *);
void openttd_rust_afterload_station_names(const OpenTTDSharedServices *);
void openttd_rust_afterload_station_owners(const OpenTTDSharedServices *);
const char *openttd_rust_afterload_station_tiles(const OpenTTDSharedServices *);
void openttd_rust_afterload_statue_towns(const OpenTTDSharedServices *);
void openttd_rust_afterload_subsidies(const OpenTTDSharedServices *);
void openttd_rust_afterload_town_goals(const OpenTTDSharedServices *);
void openttd_rust_afterload_town_growth_ticks();
void openttd_rust_afterload_town_indices(const OpenTTDSharedServices *);
void openttd_rust_afterload_town_layouts(const OpenTTDSharedServices *);
void openttd_rust_afterload_town_max_pass(const OpenTTDTownLeaves *);
void openttd_rust_afterload_town_names(const OpenTTDSharedServices *);
void openttd_rust_afterload_town_ratings();
void openttd_rust_afterload_update_exclusive_rights();
void openttd_rust_afterload_waypoint_areas(const OpenTTDSharedServices *);
void openttd_rust_afterload_waypoint_names(const OpenTTDSharedServices *);
void openttd_rust_afterload_move_height_level(const OpenTTDSharedServices *);
void openttd_rust_afterload_non_flooding_water(const OpenTTDSharedServices *);
void openttd_rust_afterload_object_bits(const OpenTTDSharedServices *);
void openttd_rust_afterload_object_colours(const OpenTTDSharedServices *);
void openttd_rust_afterload_object_types_to_pool(const OpenTTDSharedServices *);
void openttd_rust_afterload_pbs_signal_variant(const OpenTTDSharedServices *);
void openttd_rust_afterload_rail_ground_bits(const OpenTTDSharedServices *);
void openttd_rust_afterload_rail_type_to_m8(const OpenTTDSharedServices *);
void openttd_rust_afterload_road_stop_owner(const OpenTTDSharedServices *);
void openttd_rust_afterload_road_subtypes(const OpenTTDSharedServices *);
const char *openttd_rust_afterload_road_type_bits(const OpenTTDSharedServices *, bool);
void openttd_rust_afterload_semaphore_bit(const OpenTTDSharedServices *);
void openttd_rust_afterload_ship_depot_owner(const OpenTTDSharedServices *);
void openttd_rust_afterload_sign_owners(const OpenTTDSharedServices *);
void openttd_rust_afterload_signal_states(const OpenTTDSharedServices *);
void openttd_rust_afterload_snow_and_tree_bits(const OpenTTDSharedServices *);
void openttd_rust_afterload_station_type_field_size(const OpenTTDSharedServices *);
void openttd_rust_afterload_clear_order_backups(const OpenTTDOrdersLeaves *);
void openttd_rust_afterload_order_timetabled_flags(const OpenTTDOrdersLeaves *);
void openttd_rust_afterload_station_order_stop_location(const OpenTTDOrdersLeaves *);
uint8_t openttd_rust_afterload_station_types(const OpenTTDSharedServices *);
void openttd_rust_afterload_trash_story_book();
void openttd_rust_afterload_tree_density(const OpenTTDSharedServices *);
void openttd_rust_afterload_tree_water_class(const OpenTTDSharedServices *);
void openttd_rust_afterload_update_void_tiles(const OpenTTDSharedServices *);
void openttd_rust_afterload_water_class(const OpenTTDSharedServices *);
void openttd_rust_afterload_water_owner(const OpenTTDSharedServices *);
void openttd_rust_afterload_water_tile_type(const OpenTTDSharedServices *);
/* vehicle_sl.cpp's conversions (saveload/vehicle_sl/afterload.rs) and CheckTrainsLengths (train.rs). */
void openttd_rust_check_trains_lengths(const OpenTTDVehicleServices *);
void openttd_rust_connect_multiheaded_trains(const OpenTTDVehicleServices *);
const char *openttd_rust_convert_old_multihead_to_new(const OpenTTDVehicleServices *);
const char *openttd_rust_after_load_vehicles_phase1(const OpenTTDVehicleServices *, uint8_t part_of_load);
const char *openttd_rust_after_load_vehicles_phase2(const OpenTTDVehicleServices *, uint8_t part_of_load);
void openttd_rust_fixup_train_lengths(const OpenTTDVehicleServices *);
void openttd_rust_update_old_aircraft(const OpenTTDVehicleServices *);
/* The vehicle and order statements of AfterLoadGame (afterload/vehicles.rs). */
void openttd_rust_afterload_aircraft_acceleration(const OpenTTDVehicleServices *);
void openttd_rust_afterload_aircraft_part_engines(const OpenTTDSharedServices *);
void openttd_rust_afterload_aircraft_speed(const OpenTTDVehicleServices *);
void openttd_rust_afterload_aircraft_without_airport(const OpenTTDVehicleServices *);
void openttd_rust_afterload_articulated_curves(const OpenTTDVehicleServices *, OpenTTDRoadCommandSlot *);
void openttd_rust_afterload_check_ground_vehicle_z(const OpenTTDSharedServices *);
void openttd_rust_afterload_consistent_partial_z(const OpenTTDSharedServices *);
void openttd_rust_afterload_convert_orders(const OpenTTDOrdersLeaves *, uint8_t savegame_type);
void openttd_rust_afterload_delete_trams(const OpenTTDVehicleServices *);
void openttd_rust_afterload_delete_ufos(const OpenTTDVehicleServices *);
void openttd_rust_afterload_depot_action_bits(const OpenTTDOrdersLeaves *);
void openttd_rust_afterload_drive_through_state(const OpenTTDSharedServices *);
void openttd_rust_afterload_force_proceed(const OpenTTDSharedServices *);
void openttd_rust_afterload_last_loading_tick(const OpenTTDSharedServices *);
uint8_t openttd_rust_afterload_max_train_length(const OpenTTDSharedServices *, uint8_t max_train_length);
void openttd_rust_afterload_newgrf_last_service(const OpenTTDSharedServices *);
void openttd_rust_afterload_no_refit(const OpenTTDOrdersLeaves *);
void openttd_rust_afterload_paid_for_flag(const OpenTTDSharedServices *);
void openttd_rust_afterload_pathfinder_lost_flag(const OpenTTDSharedServices *);
void openttd_rust_afterload_profit_fract(const OpenTTDSharedServices *);
uint8_t openttd_rust_afterload_rail_types(const OpenTTDVehicleServices *);
void openttd_rust_afterload_reserve_train_tracks(const OpenTTDVehicleServices *);
void openttd_rust_afterload_road_cargo_changed(const OpenTTDVehicleServices *);
void openttd_rust_afterload_road_stop_entered(const OpenTTDSharedServices *);
void openttd_rust_afterload_ship_acceleration(const OpenTTDVehicleServices *);
void openttd_rust_afterload_ships_in_locks(const OpenTTDSharedServices *);
void openttd_rust_afterload_teleport_road_vehicles(const OpenTTDVehicleServices *);
void openttd_rust_afterload_unload_transfer(const OpenTTDOrdersLeaves *);
void openttd_rust_afterload_vehicle_inclination(const OpenTTDVehicleServices *);
void openttd_rust_afterload_vehicle_years(const OpenTTDSharedServices *);
const char *openttd_rust_afterload_vehicles_on_bridges(const OpenTTDSharedServices *);
void openttd_rust_afterload_vehicles_in_tunnels(const OpenTTDSharedServices *);
void openttd_rust_afterload_wait_counters(const OpenTTDSharedServices *);
void openttd_rust_afterload_wait_for_slot(const OpenTTDSharedServices *);
uint8_t openttd_rust_move_waypoints_to_base_stations(const OpenTTDSharedServices *, const OpenTTDOrdersLeaves *);
}
#endif /* RUST_AFTERLOAD_FFI_H */
