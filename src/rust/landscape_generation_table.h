/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file landscape_generation_table.h The tables and leaves of landscape generation C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_LANDSCAPE_GENERATION_TABLE_H
#define RUST_LANDSCAPE_GENERATION_TABLE_H
#include "landscape_generation_ffi.h"
/* Native map storage remains canonical. The immutable tables outlive each call;
 * leaves do not yield or retain pointers. No raw-map descriptor is authorized. */
#include "abi-table-landscape_generation.h"
#endif /* RUST_LANDSCAPE_GENERATION_TABLE_H */
