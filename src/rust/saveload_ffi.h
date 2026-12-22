/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file saveload_ffi.h Rust-owned save/load codec state, buffers and length encoding. */

#ifndef RUST_SAVELOAD_FFI_H
#define RUST_SAVELOAD_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "services_ffi.h"
#include "encoded_ffi.h"
#include "rust_vector.h"
#include "saveload_descriptor_ffi.h"

enum ChunkType : uint8_t;
struct ChunkHandler;

#ifdef __cplusplus
extern "C" {
#endif

/** Status of a codec entry that can fail. */
typedef uint8_t OpenTTDRustSaveLoadStatus;
enum {
	OPENTTD_RUST_SL_OK = 0,
	OPENTTD_RUST_SL_CORRUPT = 1, ///< Corrupt savegame; see openttd_rust_saveload_error_message.
	OPENTTD_RUST_SL_NATIVE = 2, ///< A native frame caught an exception and keeps it.
};

/** Codec state shared in place; native code reads and writes it under the codec's serialization. */
typedef struct OpenTTDRustSaveLoadCodec {
	uint8_t *read_cursor; ///< ReadBuffer::bufp.
	uint8_t *read_end; ///< ReadBuffer::bufe.
	uint8_t *write_cursor; ///< MemoryDumper::buf.
	uint8_t *write_end; ///< MemoryDumper::bufe.
	size_t obj_len;
	size_t next_offs; ///< _next_offs.
	int32_t array_index;
	int32_t last_array_index;
	uint16_t *version; ///< &_sl_version; SlNullPointers writes it.
	const uint8_t *minor_version; ///< &_sl_minor_version.
	uint8_t action; ///< SaveLoadAction.
	uint8_t need_length; ///< NeedLength.
	uint8_t block_mode; ///< ChunkType.
	bool expect_table_header;
} OpenTTDRustSaveLoadCodec;

/** A SaveLoadTable: the span of a native SaveLoad array. */
typedef struct OpenTTDSaveLoadTable {
	const struct OpenTTDSaveLoadDescriptor *data;
	size_t count;
} OpenTTDSaveLoadTable;

/** A SaveLoadCompatTable: the span of a native SaveLoadCompat array. */
typedef struct OpenTTDSaveLoadCompatTable {
	const struct OpenTTDSaveLoadCompatDescriptor *data;
	size_t count;
} OpenTTDSaveLoadCompatTable;

/** One native chunk handler, flattened once from ChunkHandlers(). */
typedef struct OpenTTDSaveLoadChunk {
	uint32_t id; ///< ChunkHandler::id.
	ChunkType type; ///< ChunkHandler::type.
	bool load_check; ///< ChunkHandler::load_check.
	const struct ChunkHandler *handler;
} OpenTTDSaveLoadChunk;

/** Native leaves the codec calls, defined in saveload_table.h. */
typedef struct OpenTTDSaveLoadServices OpenTTDSaveLoadServices;

OpenTTDRustSaveLoadCodec *openttd_rust_saveload_codec(void);
const uint8_t *openttd_rust_saveload_error_message(size_t *length);

void openttd_rust_saveload_reader_open(void *filter);
void openttd_rust_saveload_reader_close(void);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_fill(const OpenTTDSaveLoadServices *services);

void openttd_rust_saveload_dumper_open(void);
void openttd_rust_saveload_dumper_close(void);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_flush(const OpenTTDSaveLoadServices *services, void *writer);

OpenTTDRustSaveLoadStatus openttd_rust_saveload_iterate_array(const OpenTTDSaveLoadServices *services, int32_t *index);
void openttd_rust_saveload_set_length(const OpenTTDSaveLoadServices *services, size_t length);

int64_t openttd_rust_saveload_read_value(const OpenTTDSaveLoadServices *services, const void *ptr, uint32_t conv);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_write_value(const OpenTTDSaveLoadServices *services, void *ptr, uint32_t conv, int64_t val);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_copy(const OpenTTDSaveLoadServices *services, void *object, size_t length, uint32_t conv);
void openttd_rust_saveload_set_struct_list_length(const OpenTTDSaveLoadServices *services, size_t length);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_get_struct_list_length(const OpenTTDSaveLoadServices *services, size_t limit, size_t *length);
void openttd_rust_saveload_set_array_index(uint32_t index);

OpenTTDRustSaveLoadStatus openttd_rust_saveload_object(const OpenTTDSaveLoadServices *services, void *object, const struct OpenTTDSaveLoadDescriptor *data, size_t count);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_table_header(const OpenTTDSaveLoadServices *services, const struct OpenTTDSaveLoadDescriptor *data, size_t count, void *saveloads, void *key);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_compat_table_header(const OpenTTDSaveLoadServices *services, const struct OpenTTDSaveLoadDescriptor *data, size_t count, const struct OpenTTDSaveLoadCompatDescriptor *compat, size_t compat_count, void *saveloads, void *key);

OpenTTDRustSaveLoadStatus openttd_rust_saveload_save_chunks(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunks, size_t count);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_load_chunks(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunks, size_t count);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_load_check_chunks(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunks, size_t count);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_fix_pointers(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunks, size_t count);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_null_pointers(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunks, size_t count);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_load_chunk(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunks, size_t count, uint32_t id);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_save_chunk(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunks, size_t count, uint32_t id);
uint32_t openttd_rust_saveload_chunk_entry(size_t index, uint8_t *native);

/* ScriptInstance::SaveEmpty, for SlScriptSaveEmpty. */
OpenTTDRustSaveLoadStatus openttd_rust_script_instance_save_empty(const OpenTTDSaveLoadServices *services);

void openttd_rust_old_names_initialize(void);
void openttd_rust_old_names_reset(void);
uint32_t openttd_rust_old_string_remap(uint32_t s);
void openttd_rust_old_name_assign(uint32_t id, RustVector<uint8_t> *name);
void openttd_rust_old_name_copy(uint32_t id, void *result, void (*assign)(void *result, const uint8_t *data, size_t length));

#ifdef __cplusplus
}
#endif

#endif /* RUST_SAVELOAD_FFI_H */
