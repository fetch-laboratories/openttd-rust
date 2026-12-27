/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file saveload_ffi.h The save/load entries of Rust (`saveload.rs` and `saveload/control.rs`) for C++. */

#ifndef RUST_SAVELOAD_FFI_H
#define RUST_SAVELOAD_FFI_H

#include <stddef.h>
#include <stdint.h>
#include "../fileio_type.h"
#include "byte_span_ffi.h"
#include "owned_bytes.h"
#include "rust_vector.h"
#include "string_sink_ffi.h"
#include "abi-record-file_to_saveload.h"

struct FiosItem;
struct OpenTTDFiosNumberedSaveName;
/** The tables that the codec reaches, defined in the generated table header; afterload.cpp fills it. */
struct OpenTTDSaveLoadServices;

extern "C" {

void openttd_rust_do_auto_or_netsave(OpenTTDFiosNumberedSaveName *counter);
void openttd_rust_do_exit_save();
void openttd_rust_file_to_saveload_set(OpenTTDFileToSaveLoad *file, const FiosItem *item);
void openttd_rust_file_to_saveload_set_mode(OpenTTDFileToSaveLoad *file, AbstractFileType abstract, DetailedFileType detailed, SaveLoadOperation fop);
void openttd_rust_generate_default_save_name(OpenTTDRustStringSink sink, void *target);
uint8_t openttd_rust_save_or_load(OpenTTDByteSpan filename, SaveLoadOperation fop, DetailedFileType dft, Subdirectory sb, bool threaded);
void openttd_rust_saveload_bind(const OpenTTDSaveLoadServices *services);
/** What SlError does for a corrupt savegame; the caller then throws. */
void openttd_rust_saveload_error_corrupt(OpenTTDByteSpan msg);
int64_t openttd_rust_saveload_read_value(const void *ptr, uint32_t conv);
void openttd_rust_saveload_write_value(void *ptr, uint32_t conv, int64_t val);
void openttd_rust_wait_till_saved();

/* The data of ScriptInstance::Save. */
void openttd_rust_script_instance_save_byte(const OpenTTDSaveLoadServices *services, uint8_t script_sl_byte);
void openttd_rust_script_instance_save_empty(const OpenTTDSaveLoadServices *services);
void openttd_rust_script_instance_save_integer(const OpenTTDSaveLoadServices *services, int64_t value);
void openttd_rust_script_instance_save_string(const OpenTTDSaveLoadServices *services, const uint8_t *data, size_t length);

}

#endif /* RUST_SAVELOAD_FFI_H */
