/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file saveload_table.h The native containers SlStorageHelper reaches; saveload.cpp fills them for the Rust codec. */

#ifndef RUST_SAVELOAD_TABLE_H
#define RUST_SAVELOAD_TABLE_H

#include <stdbool.h>
#include <stddef.h>

/** std::list<void *>; emplace_back is a frame that returns false when it threw. */
struct OpenTTDSaveLoadList {
	void (*clear)(void *list);
	bool (*emplace_back)(void *list, void **item);
	void *(*next)(void *list, void **cursor); ///< The element after the iterator in *cursor (the first for null), which *cursor then holds; null at the end.
	size_t (*size)(const void *list);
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

#endif /* RUST_SAVELOAD_TABLE_H */
