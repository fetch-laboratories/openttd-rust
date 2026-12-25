/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file fios_ffi.h The file lists of the save/load dialogs, which Rust builds, sorts and searches (`fios.rs`). No entry keeps a span. */
#ifndef RUST_FIOS_FFI_H
#define RUST_FIOS_FFI_H
#include "../fileio_type.h"
#include "byte_span_ffi.h"
#include "owned_bytes.h"
#include "string_sink_ffi.h"
#include "abi-record-fios.h"
struct OpenTTDContentInfo;
struct OpenTTDFiosServices;
extern "C" {
void openttd_rust_file_list_add_drive(RustVector<FiosItem> *file_list, OpenTTDByteSpan name);
void openttd_rust_file_list_build(RustVector<FiosItem> *file_list, AbstractFileType abstract_filetype, SaveLoadOperation fop, bool show_dirs);
void openttd_rust_file_list_clear(RustVector<FiosItem> *file_list);
const FiosItem *openttd_rust_file_list_find_item(const RustVector<FiosItem> *file_list, OpenTTDByteSpan file);
/** The filename, which lives for the process, or null data where no scenario matches. */
OpenTTDByteSpan openttd_rust_find_scenario(const OpenTTDContentInfo &ci, bool md5sum);
void openttd_rust_fios_bind(const OpenTTDFiosServices *services);
uint8_t openttd_rust_fios_browse_to(DetailedFileType detailed, OpenTTDByteSpan name);
/** The path, which lives until it next changes. */
OpenTTDByteSpan openttd_rust_fios_get_current_path();
void openttd_rust_fios_get_heightmap_list_callback(SaveLoadOperation fop, OpenTTDByteSpan file, OpenTTDByteSpan ext, FiosType *type, OpenTTDRustStringSink sink, void *title);
void openttd_rust_fios_get_savegame_list_callback(SaveLoadOperation fop, OpenTTDByteSpan file, OpenTTDByteSpan ext, FiosType *type, OpenTTDRustStringSink sink, void *title);
void openttd_rust_fios_get_scenario_list_callback(SaveLoadOperation fop, OpenTTDByteSpan file, OpenTTDByteSpan ext, FiosType *type, OpenTTDRustStringSink sink, void *title);
void openttd_rust_fios_make_heightmap_name(OpenTTDByteSpan name, OpenTTDByteSpan extension, OpenTTDRustStringSink sink, void *target);
void openttd_rust_fios_make_savegame_name(OpenTTDByteSpan name, OpenTTDRustStringSink sink, void *target);
void openttd_rust_fios_numbered_save_name_extension(const OpenTTDFiosNumberedSaveName *save_name, OpenTTDRustStringSink sink, void *target);
void openttd_rust_fios_numbered_save_name_filename(OpenTTDFiosNumberedSaveName *save_name, uint8_t max_num_autosaves, OpenTTDRustStringSink sink, void *target);
void openttd_rust_fios_numbered_save_name_free(OpenTTDFiosNumberedSaveName *save_name);
void openttd_rust_fios_numbered_save_name_init(OpenTTDFiosNumberedSaveName *save_name, OpenTTDByteSpan prefix);
void openttd_rust_fios_sort(FiosItem *items, size_t count);
void openttd_rust_scan_scenarios();
}
#endif /* RUST_FIOS_FFI_H */
