/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file random_access_file_ffi.h The bodies of `RandomAccessFile` (`random_access_file_type.rs`). */
#ifndef RUST_RANDOM_ACCESS_FILE_FFI_H
#define RUST_RANDOM_ACCESS_FILE_FFI_H
#include "../fileio_type.h"
#include "byte_span_ffi.h"
#include "owned_bytes.h"
/** The number of bytes to allocate for the buffer. */
static constexpr size_t RANDOM_ACCESS_BUFFER_SIZE = 512;
#include "abi-record-random_access_file.h"
extern "C" {
void openttd_rust_random_access_file_close(OpenTTDRandomAccessFile *file);
}
#endif /* RUST_RANDOM_ACCESS_FILE_FFI_H */
