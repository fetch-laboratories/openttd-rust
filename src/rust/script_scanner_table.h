/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file script_scanner_table.h The native leaves of the Rust script registry and the script cores (`script_scanner.rs` `Services`); only `script_scanner.cpp` includes this header. */
#ifndef RUST_SCRIPT_SCANNER_TABLE_H
#define RUST_SCRIPT_SCANNER_TABLE_H
#include <stdint.h>
#include "byte_span_ffi.h"
#include "service_defaults.hpp"
#include "../3rdparty/md5/md5.h"

class ScriptInfo;
class ScriptScanner;
struct OpenTTDSharedServices;
struct ScriptUnwind;

struct OpenTTDScriptScannerServices {
	const OpenTTDSharedServices *shared;

	bool (*ai_scanner_info_new)(ScriptUnwind *, ScriptScanner **) noexcept OPENTTD_SERVICE_DEFAULT(ai_scanner_info_new);
	bool (*ai_scanner_library_new)(ScriptUnwind *, ScriptScanner **) noexcept OPENTTD_SERVICE_DEFAULT(ai_scanner_library_new);
	bool (*game_scanner_info_new)(ScriptUnwind *, ScriptScanner **) noexcept OPENTTD_SERVICE_DEFAULT(game_scanner_info_new);
	bool (*game_scanner_library_new)(ScriptUnwind *, ScriptScanner **) noexcept OPENTTD_SERVICE_DEFAULT(game_scanner_library_new);
	void (*info_delete)(ScriptInfo *) noexcept OPENTTD_SERVICE_DEFAULT(info_delete);
	bool (*rescan_dir)(ScriptUnwind *, ScriptScanner *) noexcept OPENTTD_SERVICE_DEFAULT(rescan_dir);
	void (*scanner_delete)(ScriptScanner *) noexcept OPENTTD_SERVICE_DEFAULT(scanner_delete);
	void (*script_checksum)(uint8_t, OpenTTDByteSpan, OpenTTDByteSpan, uint8_t (*)[MD5_HASH_BYTES]) noexcept OPENTTD_SERVICE_DEFAULT(script_checksum);
	void (*tar_scan)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(tar_scan);
};
#endif /* RUST_SCRIPT_SCANNER_TABLE_H */
