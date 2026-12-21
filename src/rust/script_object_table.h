/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file script_object_table.h The native reference count of a ScriptObject, which Rust calls through a table bound once for the process. */
#ifndef RUST_SCRIPT_OBJECT_TABLE_H
#define RUST_SCRIPT_OBJECT_TABLE_H
#include "call_ffi.h"
class ScriptObject;
#include "abi-table-script_object.h"
extern "C" void OPENTTD_RUST_CALL openttd_rust_script_object_bind(const OpenTTDScriptObjectServices *services);
#endif /* RUST_SCRIPT_OBJECT_TABLE_H */
