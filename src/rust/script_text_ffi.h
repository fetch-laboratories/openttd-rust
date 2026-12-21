/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file script_text_ffi.h The Rust owner of a ScriptText's string and parameters, and the text input of a script API wrapper. */
#ifndef RUST_SCRIPT_TEXT_FFI_H
#define RUST_SCRIPT_TEXT_FFI_H
#include "call_ffi.h"
#include "byte_span_ffi.h"
class ScriptObject;
/** The Rust owner of a ScriptText (script_text.rs). */
struct ScriptTextOwner;
#include "abi-record-script_text.h"
extern "C" {
ScriptTextOwner *OPENTTD_RUST_CALL openttd_rust_script_text_new(uint32_t string);
void OPENTTD_RUST_CALL openttd_rust_script_text_free(ScriptTextOwner *owner);
void OPENTTD_RUST_CALL openttd_rust_script_text_grow(ScriptTextOwner *owner, int32_t parameter);
void OPENTTD_RUST_CALL openttd_rust_script_text_set_null(ScriptTextOwner *owner, int32_t parameter);
void OPENTTD_RUST_CALL openttd_rust_script_text_set_integer(ScriptTextOwner *owner, int32_t parameter, int64_t value);
void OPENTTD_RUST_CALL openttd_rust_script_text_set_string(ScriptTextOwner *owner, int32_t parameter, OpenTTDByteSpan view);
void OPENTTD_RUST_CALL openttd_rust_script_text_set_text(ScriptTextOwner *owner, int32_t parameter, ScriptObject *value, const ScriptTextOwner *value_owner);
size_t OPENTTD_RUST_CALL openttd_rust_script_text_param_count(const ScriptTextOwner *owner);
void OPENTTD_RUST_CALL openttd_rust_script_text_set_pad_parameter_count(int32_t count);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_text_get_encoded_text(const ScriptTextOwner *owner, void (*sink)(void *target, const uint8_t *bytes, size_t length) noexcept, void *target);
}
#endif /* RUST_SCRIPT_TEXT_FFI_H */
