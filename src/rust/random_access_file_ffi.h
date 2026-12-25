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
uint8_t openttd_rust_random_access_file_at_end(const OpenTTDRandomAccessFile &file);
void openttd_rust_random_access_file_close(OpenTTDRandomAccessFile *file);
size_t openttd_rust_random_access_file_get_pos(const OpenTTDRandomAccessFile &file);
/** Fills the uninitialized `file` and returns 0, or leaves it alone: 1 when the file cannot be opened, 2 when it cannot be read. */
uint8_t openttd_rust_random_access_file_open(OpenTTDRandomAccessFile *file, OpenTTDByteSpan filename, Subdirectory subdir);
void openttd_rust_random_access_file_read_block(OpenTTDRandomAccessFile &file, uint8_t *ptr, size_t size);
uint8_t openttd_rust_random_access_file_read_byte(OpenTTDRandomAccessFile &file);
uint32_t openttd_rust_random_access_file_read_dword(OpenTTDRandomAccessFile &file);
uint16_t openttd_rust_random_access_file_read_word(OpenTTDRandomAccessFile &file);
void openttd_rust_random_access_file_seek_to(OpenTTDRandomAccessFile &file, size_t pos, int mode);
void openttd_rust_random_access_file_skip_bytes(OpenTTDRandomAccessFile &file, size_t n);
}
#endif /* RUST_RANDOM_ACCESS_FILE_FFI_H */
