/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file ini_ffi.h The records of an ini file, their changes, the reader and the writer (`ini_type.rs`, `ini.rs`). No entry keeps a span. */
#ifndef RUST_INI_FFI_H
#define RUST_INI_FFI_H
#include "../fileio_type.h"
#include "owned_bytes.h"
/** Types of groups */
enum IniGroupType : uint8_t {
	IGT_VARIABLES = 0, ///< Values of the form "landscape = hilly".
	IGT_LIST      = 1, ///< A list of values, separated by \n and terminated by the next group block.
	IGT_SEQUENCE  = 2, ///< A list of uninterpreted lines, terminated by the next group block.
};
#include "abi-record-ini.h"
extern "C" {
uint8_t openttd_rust_ini_file_save_to_disk(const OpenTTDIniLoadFile &ini, OpenTTDByteSpan filename);
void openttd_rust_ini_group_clear(OpenTTDIniGroup &group);
OpenTTDIniItem *openttd_rust_ini_group_create_item(OpenTTDIniGroup &group, OpenTTDByteSpan name);
/** Null where no item has the name; so for the group of openttd_rust_ini_load_file_get_group. */
OpenTTDIniItem *openttd_rust_ini_group_get_item(const OpenTTDIniGroup &group, OpenTTDByteSpan name);
OpenTTDIniItem *openttd_rust_ini_group_get_or_create_item(OpenTTDIniGroup &group, OpenTTDByteSpan name);
void openttd_rust_ini_item_set_value(OpenTTDIniItem *item, OpenTTDByteSpan value);
/** Fills the uninitialized `ini`. */
void openttd_rust_ini_load_file_construct(OpenTTDIniLoadFile *ini);
void openttd_rust_ini_load_file_destroy(OpenTTDIniLoadFile *ini);
OpenTTDIniGroup *openttd_rust_ini_load_file_get_group(const OpenTTDIniLoadFile &ini, OpenTTDByteSpan name);
OpenTTDIniGroup *openttd_rust_ini_load_file_get_or_create_group(OpenTTDIniLoadFile &ini, OpenTTDByteSpan name);
void openttd_rust_ini_load_file_load_from_disk(OpenTTDIniLoadFile &ini, OpenTTDByteSpan filename, Subdirectory subdir);
}
#endif /* RUST_INI_FFI_H */
