/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file settings_ffi.h The settings, their descriptors and their part of the configuration files, owned by Rust (settings.rs). */
#ifndef RUST_SETTINGS_FFI_H
#define RUST_SETTINGS_FFI_H
#include "byte_span_ffi.h"
#include "call_ffi.h"
#include "../strings_type.h"
#include "abi-record-setting_value_params.h"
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
/* The tables' part of settings.cpp's configuration files. The three files may be one when loading. */
void openttd_rust_load_setting_tables(const OpenTTDIniLoadFile &generic_ini, const OpenTTDIniLoadFile &private_ini, const OpenTTDIniLoadFile &secrets_ini, uint8_t only_startup);
void openttd_rust_save_setting_tables(OpenTTDIniLoadFile &generic_ini, OpenTTDIniLoadFile &private_ini, OpenTTDIniLoadFile &secrets_ini);
/** Remove the settings of the private and the secrets file. */
void openttd_rust_remove_private_setting_entries(OpenTTDIniLoadFile &generic_ini);
void openttd_rust_load_old_gameopt_settings(const OpenTTDIniLoadFile &generic_ini);
/** Pass the summary and the detailed message of each error since the last call to schedule. */
void openttd_rust_take_setting_errors(void (OPENTTD_RUST_CALL *schedule)(OpenTTDByteSpan, OpenTTDByteSpan) noexcept);
/** Zero for a text that is no Boolean too. */
uint8_t openttd_rust_parse_bool_setting(OpenTTDByteSpan str);
/** UINT32_MAX for a text that is none of many and no number. */
uint32_t openttd_rust_parse_one_of_many_setting(OpenTTDByteSpan str, const OpenTTDByteSpan *many, size_t count);
}
#endif /* RUST_SETTINGS_FFI_H */
