/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file settings_table_ffi.h Simulation setting callbacks and setting commands owned by Rust. */
#ifndef RUST_SETTINGS_TABLE_FFI_H
#define RUST_SETTINGS_TABLE_FFI_H
#include "byte_span_ffi.h"
#include "services_ffi.h"
#include "service_defaults.hpp"

struct OpenTTDClockServices;
struct OpenTTDCompanyServices;
struct OpenTTDEngineLoadingServices;
struct OpenTTDScheduleServices;
struct OpenTTDVehicleTransactionServices;
struct VehicleDefaultSettings;
struct CompanySettings;
struct SettingDesc;
struct OpenTTDCommandCost;
enum TimekeepingUnits : uint8_t;
struct OpenTTDSettingRange { int32_t min; uint32_t max; };
struct OpenTTDSettingServices {
	const OpenTTDClockServices *clock;
	const OpenTTDCompanyServices *company;
	const OpenTTDEngineLoadingServices *engines;
	const OpenTTDScheduleServices *schedule;
	const OpenTTDSharedServices *shared;
	const OpenTTDVehicleTransactionServices *transactions;

	VehicleDefaultSettings *client_vehicle_defaults;
	uint16_t *newgame_minutes_per_calendar_year;
	TimekeepingUnits *newgame_timekeeping_units;

	void (*change_company_setting)(const SettingDesc *, CompanySettings *, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(change_company_setting);
	void (*change_game_setting)(const SettingDesc *, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(change_game_setting);
	const SettingDesc *(*company_setting)(OpenTTDByteSpan) noexcept OPENTTD_SERVICE_DEFAULT(company_setting);
	const SettingDesc *(*setting)(OpenTTDByteSpan) noexcept OPENTTD_SERVICE_DEFAULT(setting);
	bool (*setting_current)(const SettingDesc *) noexcept OPENTTD_SERVICE_DEFAULT(setting_current);
	bool (*setting_editable)(const SettingDesc *) noexcept OPENTTD_SERVICE_DEFAULT(setting_editable);
	bool (*setting_int)(const SettingDesc *) noexcept OPENTTD_SERVICE_DEFAULT(setting_int);
};
const OpenTTDSettingServices &GetRustSettingServices() noexcept;
extern "C" {
void openttd_rust_settings_update_consists(const OpenTTDSettingServices *);
void openttd_rust_settings_update_all_service_interval(const OpenTTDSettingServices *, int32_t);
uint8_t openttd_rust_settings_can_update_service_interval_abi(const OpenTTDSettingServices *, int32_t);
extern "C++" inline bool openttd_rust_settings_can_update_service_interval(const OpenTTDSettingServices *a0, int32_t a1) { return openttd_rust_settings_can_update_service_interval_abi(a0, a1) != 0; }
void openttd_rust_settings_update_service_interval(const OpenTTDSettingServices *, uint8_t, int32_t);
int32_t openttd_rust_settings_default_service_interval(const OpenTTDSettingServices *, int32_t, uint8_t);
OpenTTDSettingRange openttd_rust_settings_service_interval_range(const OpenTTDSettingServices *);
void openttd_rust_settings_train_acceleration_model_changed(const OpenTTDSettingServices *);
void openttd_rust_settings_train_slope_steepness_changed(const OpenTTDSettingServices *);
void openttd_rust_settings_road_acceleration_model_changed(const OpenTTDSettingServices *);
void openttd_rust_settings_road_slope_steepness_changed(const OpenTTDSettingServices *);
void openttd_rust_settings_difficulty_noise_change(const OpenTTDSettingServices *);
uint8_t openttd_rust_settings_check_road_side_abi(const OpenTTDSettingServices *);
extern "C++" inline bool openttd_rust_settings_check_road_side(const OpenTTDSettingServices *a0) { return openttd_rust_settings_check_road_side_abi(a0) != 0; }
uint8_t openttd_rust_settings_check_freeform_edges_abi(const OpenTTDSettingServices *, int32_t);
extern "C++" inline bool openttd_rust_settings_check_freeform_edges(const OpenTTDSettingServices *a0, int32_t a1) { return openttd_rust_settings_check_freeform_edges_abi(a0, a1) != 0; }
void openttd_rust_settings_update_freeform_edges(const OpenTTDSettingServices *, int32_t);
uint8_t openttd_rust_settings_check_dynamic_engines_abi(const OpenTTDSettingServices *);
extern "C++" inline bool openttd_rust_settings_check_dynamic_engines(const OpenTTDSettingServices *a0) { return openttd_rust_settings_check_dynamic_engines_abi(a0) != 0; }
uint8_t openttd_rust_settings_check_max_height_level_abi(const OpenTTDSettingServices *, int32_t);
extern "C++" inline bool openttd_rust_settings_check_max_height_level(const OpenTTDSettingServices *a0, int32_t a1) { return openttd_rust_settings_check_max_height_level_abi(a0, a1) != 0; }
void openttd_rust_settings_station_catchment_changed(const OpenTTDSettingServices *);
void openttd_rust_settings_change_timekeeping_units(const OpenTTDSettingServices *);
void openttd_rust_settings_change_minutes_per_year(const OpenTTDSettingServices *, int32_t);
OpenTTDSettingRange openttd_rust_settings_minutes_per_year_range(const OpenTTDSettingServices *);
uint8_t openttd_rust_settings_can_change_timetable_mode_abi(const OpenTTDSettingServices *);
extern "C++" inline bool openttd_rust_settings_can_change_timetable_mode(const OpenTTDSettingServices *a0) { return openttd_rust_settings_can_change_timetable_mode_abi(a0) != 0; }
void openttd_rust_cmd_change_setting(const OpenTTDSettingServices *, OpenTTDCommandCost *, uint16_t, OpenTTDByteSpan, int32_t);
void openttd_rust_cmd_change_company_setting(const OpenTTDSettingServices *, OpenTTDCommandCost *, uint16_t, OpenTTDByteSpan, int32_t);
}
#endif /* RUST_SETTINGS_TABLE_FFI_H */
