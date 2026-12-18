/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file script_info_ffi.h The Rust script info records, scanner registries and configurations (`script_info.rs`, `script_scanner.rs`, `script_config.rs`, `ai_config.rs`, `game_config.rs`). */
#ifndef RUST_SCRIPT_INFO_FFI_H
#define RUST_SCRIPT_INFO_FFI_H
#include "call_ffi.h"
#include "byte_span_ffi.h"
#include "rust_vector.h"
#include "owned_bytes.h"
#include "abi-record-script_info.h"

struct OpenTTDContentInfo;
struct OpenTTDScriptScannerServices;
struct OpenTTDSharedServices;
struct OpenTTDScriptData;
class ScriptConfig;
class AIConfig;
class GameConfig;

/** The subclass of a ScriptInfo shell, which is also the kind of scripts a scanner registers (`ScriptInfoKind` in `script_info.rs`). */
enum class ScriptInfoKind : uint8_t { AIInfo = 0, GameInfo = 1, AILibrary = 2, GameLibrary = 3 };

/** How the reset of a settings slot after a rescan left it (`ScriptConfigReset` in `script_config.rs`). */
enum class ScriptConfigReset : uint8_t { NoScript = 0, Found = 1, Lost = 2 };

extern "C" {
OpenTTDScriptInfo *OPENTTD_RUST_CALL openttd_rust_script_info_new(ScriptInfo *shell, uint8_t kind);
void OPENTTD_RUST_CALL openttd_rust_script_info_free(OpenTTDScriptInfo *info);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_info_add_setting(OpenTTDScriptInfo *info, OpenTTDByteSpan name, OpenTTDByteSpan description, const OpenTTDScriptSettingProperties *properties);
size_t OPENTTD_RUST_CALL openttd_rust_script_info_labels_begin(const OpenTTDScriptInfo *info, OpenTTDByteSpan name);
void OPENTTD_RUST_CALL openttd_rust_script_info_label_insert(OpenTTDScriptInfo *info, size_t index, int32_t value, OpenTTDByteSpan text);
void OPENTTD_RUST_CALL openttd_rust_script_info_labels_finish(OpenTTDScriptInfo *info, size_t index);

OpenTTDScriptScanner *OPENTTD_RUST_CALL openttd_rust_script_scanner_new(uint8_t kind);
void OPENTTD_RUST_CALL openttd_rust_script_scanner_free(OpenTTDScriptScanner *registry);
void OPENTTD_RUST_CALL openttd_rust_script_scanner_reset(OpenTTDScriptScanner *registry, const OpenTTDScriptScannerServices &services);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_scanner_register_script(OpenTTDScriptScanner *registry, const OpenTTDScriptScannerServices &services, OpenTTDScriptInfo *info);
void OPENTTD_RUST_CALL openttd_rust_script_scanner_set_dummy_ai(OpenTTDScriptScanner *registry, const OpenTTDScriptScannerServices &services, ScriptInfo *info);
void OPENTTD_RUST_CALL openttd_rust_script_scanner_get_console_list(const OpenTTDScriptScanner *registry, void *output, bool newest_only);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_scanner_has_script(const OpenTTDScriptScanner *registry, const OpenTTDScriptScannerServices &services, const OpenTTDContentInfo *ci, bool md5sum, uint8_t dir);
const OpenTTDScriptInfo *OPENTTD_RUST_CALL openttd_rust_script_scanner_find_main_script(const OpenTTDScriptScanner *registry, const OpenTTDScriptScannerServices &services, const OpenTTDContentInfo *ci, bool md5sum, uint8_t dir);
ScriptInfo *OPENTTD_RUST_CALL openttd_rust_script_scanner_find_library(const OpenTTDScriptScanner *registry, OpenTTDByteSpan library, int32_t version);
ScriptInfo *OPENTTD_RUST_CALL openttd_rust_script_scanner_select_random_ai(const OpenTTDScriptScanner *registry);

void OPENTTD_RUST_CALL openttd_rust_script_config_change(ScriptConfig *config, OpenTTDByteSpan name, bool has_name, int32_t version, bool force_exact_match);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_config_reset_info(ScriptConfig *config, bool force_exact_match);
void OPENTTD_RUST_CALL openttd_rust_script_config_anchor_unchangeable_settings(ScriptConfig *config);
int32_t OPENTTD_RUST_CALL openttd_rust_script_config_get_setting(const ScriptConfig *config, OpenTTDByteSpan name);
void OPENTTD_RUST_CALL openttd_rust_script_config_set_setting(ScriptConfig *config, OpenTTDByteSpan name, int32_t value);
void OPENTTD_RUST_CALL openttd_rust_script_config_reset_editable_settings(ScriptConfig *config, const OpenTTDSharedServices &s, bool yet_to_start);
void OPENTTD_RUST_CALL openttd_rust_script_config_string_to_settings(ScriptConfig *config, OpenTTDByteSpan value);
void OPENTTD_RUST_CALL openttd_rust_script_config_settings_to_string(const ScriptConfig *config, void *output);
void OPENTTD_RUST_CALL openttd_rust_script_config_set_to_load_data(ScriptConfig *config, OpenTTDScriptData *data, void (OPENTTD_RUST_CALL *delete_data)(OpenTTDScriptData *) noexcept);

OpenTTDScriptConfig *OPENTTD_RUST_CALL openttd_rust_ai_config_get(uint8_t company, uint8_t source);
OpenTTDScriptConfig *OPENTTD_RUST_CALL openttd_rust_ai_config_running(uint8_t company);
OpenTTDScriptConfig *OPENTTD_RUST_CALL openttd_rust_ai_config_start(uint8_t company);
void OPENTTD_RUST_CALL openttd_rust_ai_config_release(uint8_t company);
OpenTTDScriptConfig *OPENTTD_RUST_CALL openttd_rust_ai_config_load_running(uint8_t company);
void OPENTTD_RUST_CALL openttd_rust_ai_config_swap(uint8_t a, uint8_t b);
void OPENTTD_RUST_CALL openttd_rust_ai_config_reset_settings(uint8_t company);
void OPENTTD_RUST_CALL openttd_rust_ai_config_reset_all();

OpenTTDScriptConfig *OPENTTD_RUST_CALL openttd_rust_game_config_get(uint8_t source);
ScriptConfigReset OPENTTD_RUST_CALL openttd_rust_game_config_reset_settings(uint8_t source, ScriptInfo **found);
void OPENTTD_RUST_CALL openttd_rust_game_config_reset_all();
}

/** A byte span over a view, for the duration of a call. */
inline OpenTTDByteSpan ScriptInfoSpan(std::string_view text) { return {reinterpret_cast<const uint8_t *>(text.data()), text.size()}; }

#endif /* RUST_SCRIPT_INFO_FFI_H */
