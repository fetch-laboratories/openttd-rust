/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file script_info_ffi.h The Rust script info records and scanner registries (`script_info.rs`, `script_scanner.rs`). */
#ifndef RUST_SCRIPT_INFO_FFI_H
#define RUST_SCRIPT_INFO_FFI_H
#include "call_ffi.h"
#include "byte_span_ffi.h"
#include "rust_vector.h"
#include "owned_bytes.h"
#include "abi-record-script_info.h"

struct OpenTTDContentInfo;
struct OpenTTDScriptScannerServices;

/** The subclass of a ScriptInfo shell, which is also the kind of scripts a scanner registers (`ScriptInfoKind` in `script_info.rs`). */
enum class ScriptInfoKind : uint8_t {
	AIInfo = 0,
	GameInfo = 1,
	AILibrary = 2,
	GameLibrary = 3,
};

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
ScriptInfo *OPENTTD_RUST_CALL openttd_rust_script_scanner_find_info(const OpenTTDScriptScanner *registry, OpenTTDByteSpan name, int32_t version, bool force_exact_match);
ScriptInfo *OPENTTD_RUST_CALL openttd_rust_script_scanner_find_library(const OpenTTDScriptScanner *registry, OpenTTDByteSpan library, int32_t version);
ScriptInfo *OPENTTD_RUST_CALL openttd_rust_script_scanner_select_random_ai(const OpenTTDScriptScanner *registry);
}

/** A byte span over a view, for the duration of a call. */
inline OpenTTDByteSpan ScriptInfoSpan(std::string_view text) { return {reinterpret_cast<const uint8_t *>(text.data()), text.size()}; }

#endif /* RUST_SCRIPT_INFO_FFI_H */
