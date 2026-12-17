/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file saveload_ffi.h Rust-owned save/load codec state, buffers and length encoding. */

#ifndef RUST_SAVELOAD_FFI_H
#define RUST_SAVELOAD_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "services_ffi.h"
#include "encoded_ffi.h"
#include "saveload_descriptor_ffi.h"

enum ChunkType : uint8_t;
struct ChunkHandler;
struct OpenTTDSaveLoadContainers;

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

/** One registered chunk handler, flattened once from ChunkHandlers(). */
typedef struct OpenTTDSaveLoadChunk {
	uint32_t id; ///< ChunkHandler::id.
	ChunkType type; ///< ChunkHandler::type.
	const struct ChunkHandler *handler;
} OpenTTDSaveLoadChunk;

/** Native leaves; filter, handler and append frames catch exceptions, keep them and return false. */
typedef struct OpenTTDSaveLoadServices {
	const OpenTTDSharedServices *shared; ///< not_reached is the native NOT_REACHED.
	bool (*read)(void *filter, uint8_t *buf, size_t len, size_t *read);
	bool (*write)(void *filter, const uint8_t *buf, size_t len);
	bool (*finish)(void *filter);
	uint32_t (*remap_old_string)(uint32_t id);
	bool (*copy_from_old_name)(void *ptr, uint32_t id);
	/* Pool references: index returns obj->index; get returns T::Get(index) if T::IsValidID(index), else null. */
	void *(*cargo_packet_get)(size_t index);
	uint32_t (*cargo_packet_index)(const void *obj);
	void *(*engine_renew_get)(size_t index);
	uint32_t (*engine_renew_index)(const void *obj);
	void *(*link_graph_get)(size_t index);
	uint32_t (*link_graph_index)(const void *obj);
	void *(*link_graph_job_get)(size_t index);
	uint32_t (*link_graph_job_index)(const void *obj);
	void *(*order_list_get)(size_t index);
	uint32_t (*order_list_index)(const void *obj);
	void *(*persistent_storage_get)(size_t index);
	uint32_t (*persistent_storage_index)(const void *obj);
	void *(*road_stop_get)(size_t index);
	uint32_t (*road_stop_index)(const void *obj);
	void *(*station_get)(size_t index);
	uint32_t (*station_index)(const void *obj);
	void *(*town_get)(size_t index);
	uint32_t (*town_index)(const void *obj);
	void *(*vehicle_get)(size_t index);
	uint32_t (*vehicle_index)(const void *obj);
	void *(*vehicle_record_get)(size_t index);
	bool (*string_resize)(void *ptr, size_t length, uint8_t **data);
	bool (*apply_encoded)(void *ptr, const OpenTTDRustEncodedView *view, const OpenTTDRustEncodedDiagnostic *diagnostics);
	bool (*autolength)(const void *proc, int32_t arg);

	/* Chunk frames: each calls the ChunkHandler virtual. */
	bool (*chunk_fix_pointers)(const struct ChunkHandler *ch);
	bool (*chunk_load)(const struct ChunkHandler *ch);
	bool (*chunk_load_check)(const struct ChunkHandler *ch, size_t len);
	bool (*chunk_save)(const struct ChunkHandler *ch);

	/* The containers SlStorageHelper reaches, and the descriptor tables' strides and name offsets. */
	size_t compat_name;
	size_t compat_stride;
	const struct OpenTTDSaveLoadContainers *containers;
	size_t descriptor_name;
	size_t descriptor_stride;

	/* SaveLoadHandler frames on sld->handler. */
	bool (*handler_compat_description)(const struct OpenTTDSaveLoadDescriptor *sld, OpenTTDSaveLoadCompatTable *table);
	bool (*handler_description)(const struct OpenTTDSaveLoadDescriptor *sld, OpenTTDSaveLoadTable *table);
	bool (*handler_fix_pointers)(const struct OpenTTDSaveLoadDescriptor *sld, void *object);
	bool (*handler_load)(const struct OpenTTDSaveLoadDescriptor *sld, void *object);
	bool (*handler_load_check)(const struct OpenTTDSaveLoadDescriptor *sld, void *object);
	bool (*handler_save)(const struct OpenTTDSaveLoadDescriptor *sld, void *object);

	/* A table header's result, a std::vector<SaveLoad>: appends are frames. */
	bool (*header_append)(void *saveloads, const struct OpenTTDSaveLoadDescriptor *sld);
	bool (*header_append_null)(void *saveloads, VarType conv, uint16_t length, SaveLoadVersion version_from, SaveLoadVersion version_to);
	bool (*header_append_unknown)(void *saveloads, void *key, SaveLoadType cmd, VarType conv, uint8_t skip_handler);
	void (*header_free)(void *saveloads);
	void (*header_items)(void *saveloads, OpenTTDSaveLoadTable *table);
	bool (*header_new)(void **saveloads);
	void (*header_store)(const struct OpenTTDSaveLoadDescriptor *sld, void *saveloads);
} OpenTTDSaveLoadServices;

OpenTTDRustSaveLoadCodec *openttd_rust_saveload_codec(void);
const uint8_t *openttd_rust_saveload_error_message(size_t *length);

void openttd_rust_saveload_reader_open(void *filter);
void openttd_rust_saveload_reader_close(void);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_fill(const OpenTTDSaveLoadServices *services);

void openttd_rust_saveload_dumper_open(void);
void openttd_rust_saveload_dumper_close(void);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_flush(const OpenTTDSaveLoadServices *services, void *writer);

OpenTTDRustSaveLoadStatus openttd_rust_saveload_iterate_array(const OpenTTDSaveLoadServices *services, int32_t *index);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_skip_array(const OpenTTDSaveLoadServices *services);
void openttd_rust_saveload_set_length(const OpenTTDSaveLoadServices *services, size_t length);

int64_t openttd_rust_saveload_read_value(const OpenTTDSaveLoadServices *services, const void *ptr, uint32_t conv);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_write_value(const OpenTTDSaveLoadServices *services, void *ptr, uint32_t conv, int64_t val);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_copy(const OpenTTDSaveLoadServices *services, void *object, size_t length, uint32_t conv);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_read_string(const OpenTTDSaveLoadServices *services, void *ptr, size_t length);
void openttd_rust_saveload_set_struct_list_length(const OpenTTDSaveLoadServices *services, size_t length);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_get_struct_list_length(const OpenTTDSaveLoadServices *services, size_t limit, size_t *length);
void openttd_rust_saveload_set_array_index(uint32_t index);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_autolength(const OpenTTDSaveLoadServices *services, const void *proc, int32_t arg);

OpenTTDRustSaveLoadStatus openttd_rust_saveload_object(const OpenTTDSaveLoadServices *services, void *object, const struct OpenTTDSaveLoadDescriptor *data, size_t count);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_table_header(const OpenTTDSaveLoadServices *services, const struct OpenTTDSaveLoadDescriptor *data, size_t count, void *saveloads, void *key);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_compat_table_header(const OpenTTDSaveLoadServices *services, const struct OpenTTDSaveLoadDescriptor *data, size_t count, const struct OpenTTDSaveLoadCompatDescriptor *compat, size_t compat_count, void *saveloads, void *key);

OpenTTDRustSaveLoadStatus openttd_rust_saveload_save_chunks(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunks, size_t count);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_load_chunks(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunks, size_t count);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_load_check_chunks(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunks, size_t count);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_fix_pointers(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunks, size_t count);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_null_pointers(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunks, size_t count);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_load_chunk(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunk);
OpenTTDRustSaveLoadStatus openttd_rust_saveload_save_chunk(const OpenTTDSaveLoadServices *services, const OpenTTDSaveLoadChunk *chunk);

#ifdef __cplusplus
}
#endif

#endif /* RUST_SAVELOAD_FFI_H */
