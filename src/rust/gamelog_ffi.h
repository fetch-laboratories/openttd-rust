/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file gamelog_ffi.h The gamelog, whose state Rust owns (gamelog.rs), for the class in gamelog.h. */
#ifndef RUST_GAMELOG_FFI_H
#define RUST_GAMELOG_FFI_H
#include "byte_span_ffi.h"
#include "call_ffi.h"
#include <stdint.h>
struct OpenTTDSharedServices;

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_gamelog_emergency(const OpenTTDSharedServices *services);
/** The result lives until the log or the config next changes. */
const GRFIdentifier *OPENTTD_RUST_CALL openttd_rust_gamelog_get_overridden_identifier(const GRFConfig *c);
void OPENTTD_RUST_CALL openttd_rust_gamelog_grf_update(const OpenTTDSharedServices *services, const GRFConfigList *oldc, const GRFConfigList *newc);
void OPENTTD_RUST_CALL openttd_rust_gamelog_info(uint32_t *last_ottd_rev, uint8_t *ever_modified, bool *removed_newgrfs);
void OPENTTD_RUST_CALL openttd_rust_gamelog_print_console();
void OPENTTD_RUST_CALL openttd_rust_gamelog_reset();
void OPENTTD_RUST_CALL openttd_rust_gamelog_setting(const OpenTTDSharedServices *services, OpenTTDByteSpan name, int32_t oldval, int32_t newval);
void OPENTTD_RUST_CALL openttd_rust_gamelog_start_action(GamelogActionType at);
void OPENTTD_RUST_CALL openttd_rust_gamelog_start_new_game(const OpenTTDSharedServices *services);
void OPENTTD_RUST_CALL openttd_rust_gamelog_stop_action();
void OPENTTD_RUST_CALL openttd_rust_gamelog_stop_any_action();
uint8_t OPENTTD_RUST_CALL openttd_rust_gamelog_test_emergency();
}
#endif /* RUST_GAMELOG_FFI_H */
