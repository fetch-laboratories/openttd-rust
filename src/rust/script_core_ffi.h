/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file script_core_ffi.h The Rust AI and Game cores (`ai.rs`, `game.rs`), which C++ reads in place, and their entries. */
#ifndef RUST_SCRIPT_CORE_FFI_H
#define RUST_SCRIPT_CORE_FFI_H
#include <exception>
#include "call_ffi.h"
#include "../company_type.h"
#include "abi-record-script_core.h"

class ScriptEvent;
/** The exception slot of the frame that calls a core entry: a `std::exception_ptr`. */
struct ScriptUnwind;

extern "C" {
OpenTTDAICore *OPENTTD_RUST_CALL openttd_rust_ai_core();
uint8_t OPENTTD_RUST_CALL openttd_rust_ai_can_start_new();
void OPENTTD_RUST_CALL openttd_rust_ai_start_new(ScriptUnwind *unwind, uint8_t company);
void OPENTTD_RUST_CALL openttd_rust_ai_pause(uint8_t company);
void OPENTTD_RUST_CALL openttd_rust_ai_unpause(uint8_t company);
uint8_t OPENTTD_RUST_CALL openttd_rust_ai_is_paused(uint8_t company);
void OPENTTD_RUST_CALL openttd_rust_ai_initialize(ScriptUnwind *unwind);
void OPENTTD_RUST_CALL openttd_rust_ai_uninitialize(ScriptUnwind *unwind, bool keep_config);
void OPENTTD_RUST_CALL openttd_rust_ai_rescan(ScriptUnwind *unwind);
void OPENTTD_RUST_CALL openttd_rust_ai_new_event(uint8_t company, ScriptEvent *event);
void OPENTTD_RUST_CALL openttd_rust_ai_save(ScriptUnwind *unwind, uint8_t company);
void OPENTTD_RUST_CALL openttd_rust_ai_release(uint8_t company);
void OPENTTD_RUST_CALL openttd_rust_ai_instance_release(uint8_t company);

OpenTTDGameCore *OPENTTD_RUST_CALL openttd_rust_game_core();
void OPENTTD_RUST_CALL openttd_rust_game_initialize(ScriptUnwind *unwind);
void OPENTTD_RUST_CALL openttd_rust_game_start_new(ScriptUnwind *unwind);
void OPENTTD_RUST_CALL openttd_rust_game_uninitialize(ScriptUnwind *unwind, bool keep_config);
void OPENTTD_RUST_CALL openttd_rust_game_pause();
void OPENTTD_RUST_CALL openttd_rust_game_unpause();
uint8_t OPENTTD_RUST_CALL openttd_rust_game_is_paused();
void OPENTTD_RUST_CALL openttd_rust_game_new_event(ScriptEvent *event);
void OPENTTD_RUST_CALL openttd_rust_game_rescan(ScriptUnwind *unwind);
void OPENTTD_RUST_CALL openttd_rust_game_save(ScriptUnwind *unwind);
void OPENTTD_RUST_CALL openttd_rust_game_reset_instance();
}

/** The AI core, read in place. */
inline OpenTTDAICore &RustAICore()
{
	static OpenTTDAICore &core = *openttd_rust_ai_core();
	return core;
}

/** The Game Script core, read in place. */
inline OpenTTDGameCore &RustGameCore()
{
	static OpenTTDGameCore &core = *openttd_rust_game_core();
	return core;
}

/**
 * Run a core entry that can raise through a script frame, with this frame's exception slot,
 * and rethrow what the frame raised once Rust has returned.
 * @param entry The entry, called with the slot.
 */
template <typename F>
inline void RustScriptFrame(F &&entry)
{
	std::exception_ptr unwind;
	entry(reinterpret_cast<ScriptUnwind *>(&unwind));
	if (unwind) std::rethrow_exception(unwind);
}
#endif /* RUST_SCRIPT_CORE_FFI_H */
