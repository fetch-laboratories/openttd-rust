/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file fileio_ffi.h File access, search paths, tar lists and scans, which Rust owns (`fileio_func.rs`). Paths are UTF-8 bytes; no entry keeps a span. */
#ifndef RUST_FILEIO_FFI_H
#define RUST_FILEIO_FFI_H
#include <cstdio>
#include "../fileio_type.h"
#include "byte_span_ffi.h"
#include "call_ffi.h"
/** Receives the bytes of a path during the call that produced it. */
using OpenTTDPathSink = void (OPENTTD_RUST_CALL *)(void *target, const uint8_t *bytes, size_t length) noexcept;
/** Receives the step (0: an entry's status, 1: the next entry), the error code and the path of the error that ended a scan. */
using OpenTTDScanFailed = void (OPENTTD_RUST_CALL *)(void *target, uint8_t step, int32_t code, OpenTTDByteSpan path) noexcept;
/** Receives one file of a scan: its sub directory, name, base path length and tar; 0 or 1 is AddFile's result, and 2 stops the scan. */
using OpenTTDScanAddFile = uint8_t (OPENTTD_RUST_CALL *)(void *target, Subdirectory subdir, OpenTTDByteSpan filename, size_t basepath_length, OpenTTDByteSpan tar_filename) noexcept;
/** Receives one path. */
using OpenTTDPathCallback = void (OPENTTD_RUST_CALL *)(OpenTTDByteSpan path) noexcept;
/** Returns writable memory of the asked length. */
using OpenTTDAllocate = uint8_t *(OPENTTD_RUST_CALL *)(void *target, size_t length) noexcept;
/* These records name the callbacks above. */
#include "abi-record-file_scanner.h"
#include "abi-record-path_setup.h"
extern "C" {
void openttd_rust_determine_paths(OpenTTDByteSpan exe, bool only_local_path, const OpenTTDPathSetup &setup);
uint8_t openttd_rust_extract_tar(OpenTTDByteSpan tar_filename, Subdirectory subdir);
uint8_t openttd_rust_file_exists(OpenTTDByteSpan filename);
FILE *openttd_rust_file_open(OpenTTDByteSpan filename, OpenTTDByteSpan mode);
uint32_t openttd_rust_file_scanner_scan(const OpenTTDFileScanner &scanner, OpenTTDByteSpan extension, Subdirectory sd, bool tars, bool recursive);
uint32_t openttd_rust_file_scanner_scan_directory(const OpenTTDFileScanner &scanner, OpenTTDByteSpan extension, OpenTTDByteSpan directory, bool recursive);
uint8_t openttd_rust_fio_check_file_exists(OpenTTDByteSpan filename, Subdirectory subdir);
void openttd_rust_fio_create_directory(OpenTTDByteSpan name);
void openttd_rust_fio_find_directory(Subdirectory subdir, OpenTTDPathSink sink, void *target);
void openttd_rust_fio_find_full_path(Subdirectory subdir, OpenTTDByteSpan filename, OpenTTDPathSink sink, void *target);
FILE *openttd_rust_fio_fopen_file(OpenTTDByteSpan filename, OpenTTDByteSpan mode, Subdirectory subdir, size_t *filesize);
void openttd_rust_fio_get_directory(Searchpath sp, Subdirectory subdir, OpenTTDPathSink sink, void *target);
uint8_t openttd_rust_fio_remove(OpenTTDByteSpan filename);
OpenTTDByteSpan openttd_rust_fios_get_screenshot_dir();
uint8_t openttd_rust_read_file_to_mem(OpenTTDByteSpan filename, size_t *length, size_t maxsize, OpenTTDAllocate allocate, void *target);
void openttd_rust_sanitize_filename(uint8_t *filename, size_t size);
void openttd_rust_set_searchpath(Searchpath sp, OpenTTDByteSpan path);
uint8_t openttd_rust_tar_files(Subdirectory subdir, OpenTTDByteSpan tar_filename, OpenTTDPathSink visit, void *target);
uint8_t openttd_rust_tar_of_file(Subdirectory subdir, OpenTTDByteSpan name, OpenTTDPathSink sink, void *target);
uint8_t openttd_rust_tar_scanner_add_file(Subdirectory sd, OpenTTDByteSpan filename);
uint32_t openttd_rust_tar_scanner_do_scan(uint8_t modes, OpenTTDScanFailed failed, void *target);
}
/** The bytes of a path or an extension. */
inline OpenTTDByteSpan FileSpan(std::string_view text) { return {reinterpret_cast<const uint8_t *>(text.data()), text.size()}; }

/** What a scan raised, kept in the frame of the facade that started it, because no exception crosses Rust. */
struct ScanException {
	std::exception_ptr exception;

	/** #OpenTTDScanFailed: raise the original's `filesystem_error` in the facade. */
	static void OPENTTD_RUST_CALL Failed(void *target, uint8_t step, int32_t code, OpenTTDByteSpan path) noexcept;
	/** Raise what the scan raised, for its caller to handle. */
	void Rethrow() const { if (this->exception != nullptr) std::rethrow_exception(this->exception); }
};
#endif /* RUST_FILEIO_FFI_H */
