/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file saveload_table.h The native leaves the Rust codec reaches; saveload.cpp fills them. */

#ifndef RUST_SAVELOAD_TABLE_H
#define RUST_SAVELOAD_TABLE_H

#include <stdbool.h>
#include <stddef.h>
#include "saveload_ffi.h"
#include "rust_vector.h"

struct OpenTTDDateAddresses;
struct OpenTTDOrdersLeaves;
struct OpenTTDScheduleServices;

/** Rust fills a sub-table: build(context, &vector) with a std::vector<SaveLoad>. */
typedef OpenTTDRustSaveLoadStatus OpenTTDSaveLoadSubTableBuild(void *context, void *saveloads);

/** Native leaves; filter, handler and append frames catch exceptions, keep them and return false. */
struct OpenTTDSaveLoadServices {
	const OpenTTDSharedServices *shared; ///< not_reached is the native NOT_REACHED.
	bool (*read)(void *filter, uint8_t *buf, size_t len, size_t *read);
	bool (*write)(void *filter, const uint8_t *buf, size_t len);
	bool (*finish)(void *filter);
	/* Pool references: index returns obj->index; get returns T::Get(index) if T::IsValidID(index), else null. */
	const struct OpenTTDOrdersLeaves *orders; ///< The orders table, whose pool resolves REF_ORDERLIST and whose leaf saves it, and whose scheduler's vehicle pool resolves REF_VEHICLE.
	void *(*persistent_storage_get)(size_t index);
	uint32_t (*persistent_storage_index)(const void *obj);
	const struct OpenTTDScheduleServices *schedule; ///< The link graph schedule table, whose pools resolve REF_LINK_GRAPH and REF_LINK_GRAPH_JOB and whose leaves the link graph chunks call.
	bool (*string_resize)(void *ptr, size_t length, uint8_t **data);
	bool (*replay_encoded)(const uint8_t *input, size_t length, const OpenTTDRustEncodedView *view, const OpenTTDRustEncodedDiagnostic *diagnostics); ///< The native diagnostic logs and assertions of an encoded fix of input.
	bool (*string_length_check)(size_t length); ///< std::string::resize(length)'s length_error when length exceeds max_size().
	bool (*vector_length_check)(size_t element_size, size_t length); ///< std::vector<T>::reserve(length)'s length_error, for the integer T of element_size bytes.

	/* Chunk frames: each calls the ChunkHandler virtual. */
	bool (*chunk_fix_pointers)(const struct ChunkHandler *ch);
	bool (*chunk_load)(const struct ChunkHandler *ch);
	bool (*chunk_load_check)(const struct ChunkHandler *ch, size_t len);
	bool (*chunk_save)(const struct ChunkHandler *ch);

	/* The descriptor tables' strides and name offsets. */
	size_t compat_name;
	size_t compat_stride;
	const struct OpenTTDDateAddresses *date_addresses; ///< The DATE chunk's globals C++ still stores, in misc_sl_table.h.
	size_t descriptor_name;
	size_t descriptor_stride;
	RustVector<struct GRFConfig *> *load_check_grfconfig; ///< &_load_check_data.grfconfig, the preview's NewGRF list.
	uint32_t *load_check_map_size_x; ///< &_load_check_data.map_size_x, the preview's map size.
	uint32_t *load_check_map_size_y; ///< &_load_check_data.map_size_y.
	struct ScriptUnwind *native_exception; ///< &_sl_native_exception, where a script's Save frame keeps its exception.

	/* SaveLoadHandler frames on sld->handler. */
	bool (*handler_compat_description)(const struct OpenTTDSaveLoadDescriptor *sld, OpenTTDSaveLoadCompatTable *table);
	bool (*handler_description)(const struct OpenTTDSaveLoadDescriptor *sld, OpenTTDSaveLoadTable *table);
	bool (*handler_fix_pointers)(const struct OpenTTDSaveLoadDescriptor *sld, void *object);
	bool (*handler_load)(const struct OpenTTDSaveLoadDescriptor *sld, void *object);
	bool (*handler_load_check)(const struct OpenTTDSaveLoadDescriptor *sld, void *object);
	void (*handler_load_description)(const struct OpenTTDSaveLoadDescriptor *sld, OpenTTDSaveLoadTable *table); ///< GetLoadDescription(), which asserts that one is stored.
	bool (*handler_save)(const struct OpenTTDSaveLoadDescriptor *sld, void *object);

	/* A table header's result, a std::vector<SaveLoad>: appends are frames. */
	bool (*header_append)(void *saveloads, const struct OpenTTDSaveLoadDescriptor *sld);
	bool (*header_append_null)(void *saveloads, VarType conv, uint16_t length, SaveLoadVersion version_from, SaveLoadVersion version_to);
	bool (*header_append_unknown)(void *saveloads, void *key, SaveLoadType cmd, VarType conv, uint8_t skip_handler);
	void (*header_items)(void *saveloads, OpenTTDSaveLoadTable *table);
	/** A local empty vector that build(context, &vector) fills; moved into sld->handler->load_description when it returns OK. */
	OpenTTDRustSaveLoadStatus (*header_sub_table)(const struct OpenTTDSaveLoadDescriptor *sld, OpenTTDSaveLoadSubTableBuild *build, void *context);
};

#endif /* RUST_SAVELOAD_TABLE_H */
