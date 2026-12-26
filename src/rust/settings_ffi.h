/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file settings_ffi.h The settings, their descriptors and the configuration files, owned by Rust (settings.rs). */
#ifndef RUST_SETTINGS_FFI_H
#define RUST_SETTINGS_FFI_H
#include "byte_span_ffi.h"
#include "call_ffi.h"
#include "rust_vector.h"
#include "../strings_type.h"
#include "abi-record-setting_value_params.h"
struct GRFConfig;
struct OpenTTDIniLoadFile;
struct OpenTTDSettingDesc;
struct OpenTTDWindowPreferences;
enum SettingType : uint8_t;
struct OpenTTDSettingRange { int32_t min; uint32_t max; };
extern "C" {
/* The methods of settings_internal.h. */
uint8_t openttd_rust_setting_is_editable(const OpenTTDSettingDesc &sd, uint8_t do_command);
SettingType openttd_rust_setting_get_type(const OpenTTDSettingDesc &sd);
uint32_t openttd_rust_setting_get_title(const OpenTTDSettingDesc &sd);
uint32_t openttd_rust_setting_get_help(const OpenTTDSettingDesc &sd);
OpenTTDSettingValueParams openttd_rust_setting_get_value_params(const OpenTTDSettingDesc &sd, int32_t value);
int32_t openttd_rust_setting_get_default_value(const OpenTTDSettingDesc &sd);
OpenTTDSettingRange openttd_rust_setting_get_range(const OpenTTDSettingDesc &sd);
int32_t openttd_rust_setting_read(const OpenTTDSettingDesc &sd, const void *object);
/** Null where no setting has the name. */
const OpenTTDSettingDesc *openttd_rust_setting_from_name(OpenTTDByteSpan name);
uint8_t openttd_rust_set_int_setting(const OpenTTDSettingDesc &sd, int32_t value, uint8_t force_newgame);
uint8_t openttd_rust_set_string_setting(const OpenTTDSettingDesc &sd, OpenTTDByteSpan value, uint8_t force_newgame);
/** Calls append(target, sd) for each setting with SettingFlag::Sandbox. */
void openttd_rust_sandbox_settings(void *target, void (OPENTTD_RUST_CALL *append)(void *, const OpenTTDSettingDesc *) noexcept);
/* The functions of settings_func.h. */
void openttd_rust_iconsole_set_setting(OpenTTDByteSpan name, OpenTTDByteSpan value, uint8_t force_newgame);
void openttd_rust_iconsole_get_setting(OpenTTDByteSpan name, uint8_t force_newgame);
void openttd_rust_iconsole_list_settings(OpenTTDByteSpan prefilter);
void openttd_rust_ini_load_window_settings(const OpenTTDIniLoadFile &ini, OpenTTDByteSpan grpname, OpenTTDWindowPreferences *desc);
void openttd_rust_ini_save_window_settings(OpenTTDIniLoadFile &ini, OpenTTDByteSpan grpname, OpenTTDWindowPreferences *desc);
void openttd_rust_load_from_config(uint8_t startup);
void openttd_rust_save_to_config();
/** Calls append(target, name) for each preset. */
void openttd_rust_get_grf_preset_list(void *target, void (OPENTTD_RUST_CALL *append)(void *, OpenTTDByteSpan) noexcept);
/** Replaces the configurations of the live `list`. */
void openttd_rust_load_grf_preset_from_config(OpenTTDByteSpan config_name, RustVector<GRFConfig *> *list);
void openttd_rust_save_grf_preset_to_config(OpenTTDByteSpan config_name, const RustVector<GRFConfig *> *config);
void openttd_rust_delete_grf_preset_from_config(OpenTTDByteSpan config_name);
}
#endif /* RUST_SETTINGS_FFI_H */
