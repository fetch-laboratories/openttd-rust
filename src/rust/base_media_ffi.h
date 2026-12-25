/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file base_media_ffi.h The base sets and their lists (`base_media_func.rs`), the config of a graphics set (`base_media_graphics.rs`) and the CAT files of DOS music (`music.rs`). */
#ifndef RUST_BASE_MEDIA_FFI_H
#define RUST_BASE_MEDIA_FFI_H
#include "../3rdparty/md5/md5.h"
#include "byte_span_ffi.h"
#include "call_ffi.h"
#include "owned_bytes.h"
#include "string_sink_ffi.h"
#include "abi-record-base_media.h"
struct GRFConfig;
struct OpenTTDContentInfo;
struct OpenTTDGraphicsSet;
/** Which kind of base set a call is about. */
enum class OpenTTDBaseSetKind : uint8_t {
	Graphics,
	Music,
	Sounds,
};
extern "C" {
uint32_t openttd_rust_base_media_find_sets(OpenTTDBaseSetKind kind);
int32_t openttd_rust_base_media_get_index_of_used_set(OpenTTDBaseSetKind kind);
int32_t openttd_rust_base_media_get_num_sets(OpenTTDBaseSetKind kind);
/** The record at the start of the kind's set, which is never freed; so for the used set, which may be null. */
const OpenTTDBaseSet *openttd_rust_base_media_get_set(OpenTTDBaseSetKind kind, int32_t index);
void openttd_rust_base_media_get_sets_list(OpenTTDBaseSetKind kind, OpenTTDRustStringSink sink, void *target);
const OpenTTDBaseSet *openttd_rust_base_media_get_used_set(OpenTTDBaseSetKind kind);
uint8_t openttd_rust_base_media_set_set(OpenTTDBaseSetKind kind, const OpenTTDBaseSet *set);
uint8_t openttd_rust_base_media_set_set_by_name(OpenTTDBaseSetKind kind, OpenTTDByteSpan name);
uint8_t openttd_rust_base_media_set_set_by_shortname(OpenTTDBaseSetKind kind, uint32_t shortname);
/** The name of the first file, or null data where no available set matches. */
OpenTTDByteSpan openttd_rust_base_media_try_get_file(OpenTTDBaseSetKind kind, const OpenTTDContentInfo &ci);
OpenTTDByteSpan openttd_rust_base_set_get_description(const OpenTTDBaseSet &set, OpenTTDByteSpan isocode);
uint8_t openttd_rust_get_music_cat_entry_data(OpenTTDByteSpan filename, size_t entrynum, OpenTTDRustStringSink sink, void *target);
GRFConfig *openttd_rust_graphics_set_extra_config(const OpenTTDGraphicsSet *set);
uint8_t openttd_rust_graphics_set_is_configurable(const OpenTTDGraphicsSet *set);
}
#endif /* RUST_BASE_MEDIA_FFI_H */
