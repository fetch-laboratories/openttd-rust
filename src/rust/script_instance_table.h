/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file script_instance_table.h The native frames of the script instances that the Rust AI and Game cores call (`script_instance.rs` `Services`); only `script_instance.cpp` includes this header. */
#ifndef RUST_SCRIPT_INSTANCE_TABLE_H
#define RUST_SCRIPT_INSTANCE_TABLE_H
#include "abi-table-script_instance.h"

extern "C" void openttd_rust_script_instance_bind(const OpenTTDScriptInstanceServices *services);
/** The production table, which `script_instance.cpp` binds at startup. */
const OpenTTDScriptInstanceServices &GetRustScriptInstanceServices() noexcept;
#endif /* RUST_SCRIPT_INSTANCE_TABLE_H */
