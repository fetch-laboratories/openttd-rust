/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file game_text_table.h The game strings' names and parameters, which Rust reads through a table bound once for the process. */
#ifndef RUST_GAME_TEXT_TABLE_H
#define RUST_GAME_TEXT_TABLE_H
#include "call_ffi.h"
#include "abi-table-game_text.h"
extern "C" void OPENTTD_RUST_CALL openttd_rust_game_text_bind(const OpenTTDGameTextServices *services);
#endif /* RUST_GAME_TEXT_TABLE_H */
