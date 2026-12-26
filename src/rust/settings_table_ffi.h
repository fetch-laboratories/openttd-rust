/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file settings_table_ffi.h The table of the setting callbacks and the setting commands owned by Rust (settings_table.rs). */
#ifndef RUST_SETTINGS_TABLE_FFI_H
#define RUST_SETTINGS_TABLE_FFI_H
#include "byte_span_ffi.h"
#include "rust_vector.h"
#include "services_ffi.h"
#include "service_defaults.hpp"

struct OpenTTDClockServices;
struct OpenTTDCompanyServices;
struct OpenTTDEngineLoadingServices;
struct OpenTTDNetworkLifecycleServices;
struct OpenTTDScheduleServices;
struct OpenTTDSessionServices;
struct OpenTTDVehicleTransactionServices;
struct OpenTTDCommandCost;
#include "abi-table-settings_services.h"
const OpenTTDSettingServices &GetRustSettingServices() noexcept;
extern "C" {
void openttd_rust_settings_bind(const OpenTTDSettingServices *);
void openttd_rust_cmd_change_setting(OpenTTDCommandCost *, uint16_t, OpenTTDByteSpan, int32_t);
void openttd_rust_cmd_change_company_setting(OpenTTDCommandCost *, uint16_t, OpenTTDByteSpan, int32_t);
}
#endif /* RUST_SETTINGS_TABLE_FFI_H */
