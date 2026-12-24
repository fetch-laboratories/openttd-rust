/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_company_ffi.h Rust-owned `ScriptGroup`, `ScriptCargo`, cargo list, `ScriptCargoMonitor`, `ScriptCompany`, `ScriptObjectType` and object type list bodies; see `script_group.rs`, `script_cargo.rs`, `script_cargolist.rs`, `script_cargomonitor.rs`, `script_company.rs`, `script_objecttype.rs` and `script_objecttypelist.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_COMPANY_FFI_H
#define OPENTTD_RUST_SCRIPT_COMPANY_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptList;
struct OpenTTDScriptTextInput;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_from_script(int32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_company_to_script(uint8_t);

int32_t OPENTTD_RUST_CALL openttd_rust_script_company_resolve(const OpenTTDScriptHostServices *, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_is_mine(const OpenTTDScriptHostServices *, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_set_name(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, const OpenTTDScriptTextInput *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_set_president_name(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, const OpenTTDScriptTextInput *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_set_president_gender(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_company_president_gender(const OpenTTDScriptHostServices *, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_set_loan_amount(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_company_loan_amount(const OpenTTDScriptHostServices *);
int64_t OPENTTD_RUST_CALL openttd_rust_script_company_max_loan_amount(const OpenTTDScriptHostServices *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_set_max_loan(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int32_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_reset_max_loan(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_company_bank_balance(const OpenTTDScriptHostServices *, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_change_bank_balance(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int32_t, int64_t, uint8_t, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_company_quarterly_income(const OpenTTDScriptHostServices *, int32_t, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_company_quarterly_expenses(const OpenTTDScriptHostServices *, int32_t, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_company_quarterly_cargo_delivered(const OpenTTDScriptHostServices *, int32_t, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_company_quarterly_performance_rating(const OpenTTDScriptHostServices *, int32_t, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_company_quarterly_company_value(const OpenTTDScriptHostServices *, int32_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_build_hq(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_company_hq(const OpenTTDScriptHostServices *, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_set_auto_renew_status(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, bool);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_auto_renew_status(const OpenTTDScriptHostServices *, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_set_auto_renew_months(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_company_auto_renew_months(const OpenTTDScriptHostServices *, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_set_auto_renew_money(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_company_auto_renew_money(const OpenTTDScriptHostServices *, int32_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_company_primary_livery_colour(const OpenTTDScriptHostServices *, int32_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_company_secondary_livery_colour(const OpenTTDScriptHostServices *, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_set_primary_livery_colour(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int32_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_set_secondary_livery_colour(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int32_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_company_minimum_loan_amount(const OpenTTDScriptHostServices *, int64_t *);

uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_is_valid_group(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_create(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_delete(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_group_vehicle_type(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_set_name(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, const OpenTTDScriptTextInput *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_set_parent(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, uint16_t);
uint16_t OPENTTD_RUST_CALL openttd_rust_script_group_parent(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_enable_auto_replace_protection(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, bool);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_auto_replace_protection(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_group_num_engines(const OpenTTDScriptHostServices *, uint16_t, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_group_num_vehicles(const OpenTTDScriptHostServices *, uint16_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_move_vehicle(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_enable_wagon_removal(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, bool);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_has_wagon_removal(const OpenTTDScriptHostServices *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_set_auto_replace(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, uint16_t, uint16_t);
uint16_t OPENTTD_RUST_CALL openttd_rust_script_group_engine_replacement(const OpenTTDScriptHostServices *, uint16_t, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_stop_auto_replace(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_group_profit_this_year(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_group_profit_last_year(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_group_current_usage(const OpenTTDScriptHostServices *, uint16_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_group_primary_colour(const OpenTTDScriptHostServices *, uint16_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_group_secondary_colour(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_set_primary_colour(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_group_set_secondary_colour(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, uint32_t);

uint8_t OPENTTD_RUST_CALL openttd_rust_script_cargo_is_valid_cargo(uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_cargo_has_cargo_class(uint8_t, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_cargo_is_valid_town_effect(int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_cargo_is_freight(uint8_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_cargo_town_effect(uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_cargo_income(uint8_t, int64_t, int64_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_cargo_distribution_type(const OpenTTDScriptHostServices *, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_cargo_weight(uint8_t, int64_t);

void OPENTTD_RUST_CALL openttd_rust_script_cargo_list(OpenTTDScriptList *);
void OPENTTD_RUST_CALL openttd_rust_script_cargo_list_industry_accepting(OpenTTDScriptList *, uint16_t);
void OPENTTD_RUST_CALL openttd_rust_script_cargo_list_industry_producing(OpenTTDScriptList *, uint16_t);
void OPENTTD_RUST_CALL openttd_rust_script_cargo_list_station_accepting(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint16_t);

int64_t OPENTTD_RUST_CALL openttd_rust_script_cargo_monitor_town_delivery_amount(const OpenTTDScriptHostServices *, int32_t, uint8_t, uint16_t, bool);
int64_t OPENTTD_RUST_CALL openttd_rust_script_cargo_monitor_town_pickup_amount(const OpenTTDScriptHostServices *, int32_t, uint8_t, uint16_t, bool);
int64_t OPENTTD_RUST_CALL openttd_rust_script_cargo_monitor_industry_delivery_amount(const OpenTTDScriptHostServices *, int32_t, uint8_t, uint16_t, bool);
int64_t OPENTTD_RUST_CALL openttd_rust_script_cargo_monitor_industry_pickup_amount(const OpenTTDScriptHostServices *, int32_t, uint8_t, uint16_t, bool);
void OPENTTD_RUST_CALL openttd_rust_script_cargo_monitor_stop_all(void);

uint8_t OPENTTD_RUST_CALL openttd_rust_script_object_type_is_valid(uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_object_type_views(uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_object_type_build(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int64_t, uint32_t);
uint16_t OPENTTD_RUST_CALL openttd_rust_script_object_type_resolve_newgrf_id(int64_t, int64_t);
void OPENTTD_RUST_CALL openttd_rust_script_object_type_list(OpenTTDScriptList *);
}
#endif /* OPENTTD_RUST_SCRIPT_COMPANY_FFI_H */
