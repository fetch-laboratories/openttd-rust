/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file settings_ffi.h The settings, their descriptors and the configuration files, owned by Rust (settings.rs). */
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
void openttd_rust_save_to_config();
}
#endif /* RUST_SETTINGS_FFI_H */
