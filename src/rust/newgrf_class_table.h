/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_class_table.h The class leaves C++ fills for `newgrf_class.rs`; only the C++ that fills or calls it includes this header. */
#ifndef RUST_NEWGRF_CLASS_TABLE_H
#define RUST_NEWGRF_CLASS_TABLE_H
#include <stdint.h>
#include "service_defaults.hpp"

struct OpenTTDObjectServices;
struct OpenTTDSharedServices;

/** A spec's class members and the tables a class instantiation reads; see `newgrf_class.rs` `Services`. */
template <typename T> struct OpenTTDGRFClassServices {
	uint16_t (*class_index)(const T *) noexcept OPENTTD_SERVICE_DEFAULT(class_index);
	uint16_t (*index)(const T *) noexcept OPENTTD_SERVICE_DEFAULT(index);
	void (*set_index)(T *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_index);
	const OpenTTDObjectServices *object;
	const OpenTTDSharedServices *shared;
};
#endif /* RUST_NEWGRF_CLASS_TABLE_H */
