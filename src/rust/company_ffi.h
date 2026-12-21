/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */
/** @file company_ffi.h Company finances, economy and lifecycle, owned by Rust (`company.rs`). */
#ifndef RUST_COMPANY_FFI_H
#define RUST_COMPANY_FFI_H
#include "byte_span_ffi.h"
#include <cstddef>
#include <cstdint>
#include "services_ffi.h"
#include "call_ffi.h"
#include "abi-record-company.h"
struct BaseStation;
struct Company;
struct CompanyFinances;
struct GRFFile;
struct Goal;
struct OpenTTDCommandCost;
struct OpenTTDCommandCostServices;
struct OpenTTDCompanyIdentityServices;
struct OpenTTDEngineServices;
struct OpenTTDObjectivesServices;
struct OpenTTDSettingServices;
struct OpenTTDSignServices;
struct OpenTTDStationLifecycleServices;
struct OpenTTDSubsidyServices;
struct OpenTTDTileOwnerContext;
struct OpenTTDVehicle;
struct StoryPage;
struct ScriptUnwind;

/* Company IDs, owners, vehicle types, price bases and expenses cross as uint8_t;
 * tiles as uint32_t; Money as int64_t. Layouts are checked by the generated ABI probes. */

struct OpenTTDCompanyFinanceServices;
struct OpenTTDCompanyServices;

/* All entry points run serially on the game thread with borrowed static tables.
 * Rust owns the finance allocations; C++ starts the field objects in that raw
 * storage and keeps stable field addresses for existing readers and save
 * adapters. Rust accesses only raw fields, never across a service that may
 * invalidate them. Save/load errors run entirely outside Rust. Rust panics abort. */
extern "C" {
CompanyFinances *OPENTTD_RUST_CALL openttd_rust_company_state_create();
void OPENTTD_RUST_CALL openttd_rust_company_state_destroy(CompanyFinances *);
void OPENTTD_RUST_CALL openttd_rust_company_initialize(CompanyFinances *, uint32_t, uint32_t, uint32_t, uint32_t);
void *OPENTTD_RUST_CALL openttd_rust_economy_state();
int64_t *OPENTTD_RUST_CALL openttd_rust_economy_prices();
int64_t *OPENTTD_RUST_CALL openttd_rust_company_scores();
uint32_t *OPENTTD_RUST_CALL openttd_rust_company_tick();
int64_t OPENTTD_RUST_CALL openttd_rust_company_max_loan(const CompanyFinances *);
void openttd_rust_company_set_local(const OpenTTDCompanyServices *, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_company_available_money(const OpenTTDCompanyServices *, uint8_t);
void openttd_rust_company_check_ownership(const OpenTTDCompanyServices *, OpenTTDCommandCost *, uint8_t, uint32_t);
void openttd_rust_company_check_tile_ownership(const OpenTTDCompanyServices *, OpenTTDCommandCost *, uint32_t);
Company *OPENTTD_RUST_CALL openttd_rust_company_startup(const OpenTTDCompanyServices *, ScriptUnwind *, bool, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_company_competitor_timeout_abi(const OpenTTDCompanyServices *);
extern "C++" inline bool OPENTTD_RUST_CALL openttd_rust_company_competitor_timeout(const OpenTTDCompanyServices *a0) { return openttd_rust_company_competitor_timeout_abi(a0) != 0; }
void OPENTTD_RUST_CALL openttd_rust_company_control(const OpenTTDCompanyServices *, const OpenTTDTileOwnerContext *, OpenTTDCommandCost *, ScriptUnwind *, uint16_t, const OpenTTDCmdCompanyCtrl *);
void openttd_rust_company_allow_list(const OpenTTDCompanyServices *, OpenTTDCommandCost *, uint16_t, uint8_t, OpenTTDByteSpan);
int32_t openttd_rust_company_service_interval(const OpenTTDCompanyServices *, const Company *, uint8_t);
void OPENTTD_RUST_CALL openttd_rust_company_give_money(const OpenTTDCompanyServices *, OpenTTDCommandCost *, uint16_t, int64_t, uint8_t);
uint8_t openttd_rust_company_first_playable(const OpenTTDCompanyServices *);
int64_t OPENTTD_RUST_CALL openttd_rust_company_value(const OpenTTDCompanyServices *, const Company *, bool);
int64_t OPENTTD_RUST_CALL openttd_rust_company_hostile_takeover_value(const OpenTTDCompanyServices *, const Company *);
int32_t OPENTTD_RUST_CALL openttd_rust_company_update_rating(const OpenTTDCompanyServices *, Company *, bool);
void OPENTTD_RUST_CALL openttd_rust_company_change_ownership(const OpenTTDCompanyServices *, const OpenTTDTileOwnerContext *, uint8_t, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_economy_add_inflation_abi(bool);
extern "C++" inline bool OPENTTD_RUST_CALL openttd_rust_economy_add_inflation(bool a0) { return openttd_rust_economy_add_inflation_abi(a0) != 0; }
void OPENTTD_RUST_CALL openttd_rust_economy_recompute_prices(const OpenTTDCompanyServices *);
void OPENTTD_RUST_CALL openttd_rust_economy_initialize();
int64_t OPENTTD_RUST_CALL openttd_rust_economy_get_price(const OpenTTDSharedServices *, uint8_t, uint32_t, const GRFFile *, int32_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_economy_scale_by_inverse_cargo_scale(const OpenTTDSharedServices *, uint32_t, bool);
void OPENTTD_RUST_CALL openttd_rust_company_buy(const OpenTTDCompanyServices *, const OpenTTDTileOwnerContext *, OpenTTDCommandCost *, uint16_t, uint8_t, bool);
void OPENTTD_RUST_CALL openttd_rust_company_increase_loan(const OpenTTDCompanyServices *, OpenTTDCommandCost *, uint16_t, uint8_t, int64_t);
void OPENTTD_RUST_CALL openttd_rust_company_decrease_loan(const OpenTTDCompanyServices *, OpenTTDCommandCost *, uint16_t, uint8_t, int64_t);
void OPENTTD_RUST_CALL openttd_rust_company_set_max_loan(const OpenTTDCompanyServices *, OpenTTDCommandCost *, uint16_t, uint8_t, int64_t);
void OPENTTD_RUST_CALL openttd_rust_company_change_bank_balance(const OpenTTDCompanyServices *, OpenTTDCommandCost *, uint16_t, uint32_t, int64_t, uint8_t, uint8_t);
}
#endif /* RUST_COMPANY_FFI_H */
