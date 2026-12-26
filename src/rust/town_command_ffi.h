/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file town_command_ffi.h Town command and destruction services. */
#ifndef RUST_TOWN_COMMAND_FFI_H
#define RUST_TOWN_COMMAND_FFI_H
#include "town_founding_ffi.h"
#include "cargo_storage_ffi.h"
#include "../object_type.h"
struct OpenTTDBaseStation;
#include "abi-table-town_command.h"
/** All entries are synchronous/noexcept. Towns are borrowed only until deletion;
 * no borrow crosses commands, storage destruction, news or event enqueue.
 * Save/load decoding stays native and commits partially decoded encoded text. */
const OpenTTDTownCommandServices &GetRustTownCommandServices() noexcept;
extern "C" {
uint8_t openttd_rust_town_action_cost(uint8_t);
uint8_t openttd_rust_town_action_mask(const OpenTTDTownCommandServices *, uint8_t, const Town *);
}
#endif /* RUST_TOWN_COMMAND_FFI_H */
