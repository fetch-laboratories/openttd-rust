/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file afterload_ffi.h The Rust bodies of AfterLoadGame's map, industry, object, cargo payment, engine, company, group and order conversions, which AfterLoadGame calls behind each one's version gate (the company-face, group-number and order-backup ones test their own). */
#ifndef RUST_AFTERLOAD_FFI_H
#define RUST_AFTERLOAD_FFI_H
#include "services_ffi.h"
#include "town_ffi.h"
struct OpenTTDEngineCapabilitiesServices;
struct OpenTTDIndustryServices;
struct OpenTTDOrdersLeaves;
/* A conversion that reached SlErrorCorrupt returns its message, null otherwise; the caller raises it. */
extern "C" {
/* AfterLoadCompanyStats, which the cache check calls too. */
void openttd_rust_after_load_company_stats(const OpenTTDSharedServices *);
void openttd_rust_afterload_airport_animation_frame(const OpenTTDSharedServices *);
void openttd_rust_afterload_animation_frame_to_m7(const OpenTTDSharedServices *);
const char *openttd_rust_afterload_canal_water_class(const OpenTTDSharedServices *);
void openttd_rust_afterload_canal_owner(const OpenTTDSharedServices *);
void openttd_rust_afterload_count_objects();
void openttd_rust_afterload_company_faces(const OpenTTDSharedServices *);
void openttd_rust_afterload_convert_town_owner(const OpenTTDSharedServices *);
void openttd_rust_afterload_engine_company_avail(const OpenTTDEngineCapabilitiesServices *);
void openttd_rust_afterload_engine_flags(const OpenTTDEngineCapabilitiesServices *);
void openttd_rust_afterload_engine_intro_dates(const OpenTTDEngineCapabilitiesServices *);
void openttd_rust_afterload_farm_fields(const OpenTTDIndustryServices *);
void openttd_rust_afterload_field_fences(const OpenTTDSharedServices *);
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
void openttd_rust_afterload_make_cargo_payments(const OpenTTDSharedServices *);
uint8_t openttd_rust_afterload_make_objects(const OpenTTDSharedServices *);
void openttd_rust_afterload_depot_build_dates();
void openttd_rust_afterload_depot_indices(const OpenTTDOrdersLeaves *);
void openttd_rust_afterload_depot_names(const OpenTTDSharedServices *);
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
}
#endif /* RUST_AFTERLOAD_FFI_H */
