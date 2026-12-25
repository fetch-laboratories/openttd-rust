/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file builder_ffi.h By-value numeric byte encoding ABI; no borrowed output. */
#ifndef RUST_BUILDER_FFI_H
#define RUST_BUILDER_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Low byte first; typed C++ methods use the first 1, 2, 4, or 8 bytes. */
typedef struct {
	uint8_t bytes[8];
} OpenTTDRustLittleEndian;

/** Pure scalar input/output: no allocation, ownership transfer, pointers, or callbacks. */
OpenTTDRustLittleEndian openttd_rust_encode_uint_le(uint64_t value);

#ifdef __cplusplus
}
#endif
#endif /* RUST_BUILDER_FFI_H */
