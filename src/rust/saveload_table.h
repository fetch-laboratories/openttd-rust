/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file saveload_table.h The native leaves and containers the Rust codec reaches; saveload.cpp fills them. */

#ifndef RUST_SAVELOAD_TABLE_H
#define RUST_SAVELOAD_TABLE_H

#include <stdbool.h>
#include <stddef.h>
#include "saveload_ffi.h"
#include "rust_vector.h"

/** Rust walks a list: walk(context, &it) with a std::list<void *>::iterator. */
typedef OpenTTDRustSaveLoadStatus OpenTTDSaveLoadListWalk(void *context, void *cursor);

/** std::list<void *>; emplace_back is a frame that returns false when it threw. */
struct OpenTTDSaveLoadList {
	void (*clear)(void *list);
	bool (*emplace_back)(void *list, void **item);
	void *(*first)(void *list, void *cursor); ///< it = begin() on the iterator at cursor: the first element, or null.
	void *(*next)(void *list, void *cursor); ///< Advance the iterator at cursor: the next element, or null at the end.
	size_t (*size)(const void *list);
	OpenTTDRustSaveLoadStatus (*walk)(OpenTTDSaveLoadListWalk *walk, void *context); ///< walk(context, &it) with an iterator local to the call.
};

/** std::vector<T> for one element type; emplace_back and reserve are frames that return false when they threw. */
struct OpenTTDSaveLoadVector {
	void (*clear)(void *vector);
	void *(*data)(void *vector);
	size_t element_size; ///< sizeof(T).
	bool (*emplace_back)(void *vector, void **item);
	bool (*reserve)(void *vector, size_t length);
	size_t (*size)(const void *vector);
};

struct OpenTTDDateAddresses;
struct OpenTTDOrdersLeaves;
struct OpenTTDScheduleServices;

/** Rust fills a sub-table: build(context, &vector) with a std::vector<SaveLoad>. */
typedef OpenTTDRustSaveLoadStatus OpenTTDSaveLoadSubTableBuild(void *context, void *saveloads);

/** The instantiations of SlStorageHelper. */
struct OpenTTDSaveLoadContainers {
	OpenTTDSaveLoadList ref_list; ///< std::list<void *>.
	OpenTTDSaveLoadVector ref_vector; ///< std::vector<void *>.
	OpenTTDSaveLoadVector vector_i16;
	OpenTTDSaveLoadVector vector_i32;
	OpenTTDSaveLoadVector vector_i64;
	OpenTTDSaveLoadVector vector_i8;
	OpenTTDSaveLoadVector vector_string; ///< std::vector<std::string>.
	OpenTTDSaveLoadVector vector_u16;
	OpenTTDSaveLoadVector vector_u32;
	OpenTTDSaveLoadVector vector_u64;
	OpenTTDSaveLoadVector vector_u8;
};

/** Native leaves; filter, handler and append frames catch exceptions, keep them and return false. */
struct OpenTTDSaveLoadServices {
	const OpenTTDSharedServices *shared; ///< not_reached is the native NOT_REACHED.
	bool (*read)(void *filter, uint8_t *buf, size_t len, size_t *read);
	bool (*write)(void *filter, const uint8_t *buf, size_t len);
	bool (*finish)(void *filter);
	/* Pool references: index returns obj->index; get returns T::Get(index) if T::IsValidID(index), else null. */
	void *(*cargo_packet_get)(size_t index);
	uint32_t (*cargo_packet_index)(const void *obj);
	void *(*engine_renew_get)(size_t index);
	uint32_t (*engine_renew_index)(const void *obj);
	const struct OpenTTDOrdersLeaves *orders; ///< The orders table, whose pool resolves REF_ORDERLIST and whose leaf saves it.
	void *(*persistent_storage_get)(size_t index);
	uint32_t (*persistent_storage_index)(const void *obj);
	void *(*road_stop_get)(size_t index);
	uint32_t (*road_stop_index)(const void *obj);
	const struct OpenTTDScheduleServices *schedule; ///< The link graph schedule table, whose pools resolve REF_LINK_GRAPH and REF_LINK_GRAPH_JOB and whose leaves the link graph chunks call.
	void *(*station_get)(size_t index);
	uint32_t (*station_index)(const void *obj);
	void *(*town_get)(size_t index);
	uint32_t (*town_index)(const void *obj);
	void *(*vehicle_get)(size_t index);
	uint32_t (*vehicle_index)(const void *obj);
	void *(*vehicle_record_get)(size_t index);
	bool (*string_resize)(void *ptr, size_t length, uint8_t **data);
	bool (*replay_encoded)(const uint8_t *input, size_t length, const OpenTTDRustEncodedView *view, const OpenTTDRustEncodedDiagnostic *diagnostics); ///< The native diagnostic logs and assertions of an encoded fix of input.
	bool (*string_length_check)(size_t length); ///< std::string::resize(length)'s length_error when length exceeds max_size().
	bool (*vector_length_check)(size_t element_size, size_t length); ///< std::vector<T>::reserve(length)'s length_error, for the integer T of element_size bytes.

	/* Chunk frames: each calls the ChunkHandler virtual. */
	bool (*chunk_fix_pointers)(const struct ChunkHandler *ch);
	bool (*chunk_load)(const struct ChunkHandler *ch);
	bool (*chunk_load_check)(const struct ChunkHandler *ch, size_t len);
	bool (*chunk_save)(const struct ChunkHandler *ch);

	/* The containers SlStorageHelper reaches, and the descriptor tables' strides and name offsets. */
	size_t compat_name;
	size_t compat_stride;
	const struct OpenTTDSaveLoadContainers *containers;
	const struct OpenTTDDateAddresses *date_addresses; ///< The DATE chunk's globals C++ still stores, in misc_sl_table.h.
	size_t descriptor_name;
	size_t descriptor_stride;
	RustVector<struct GRFConfig *> *load_check_grfconfig; ///< &_load_check_data.grfconfig, the preview's NewGRF list.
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
