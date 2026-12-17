/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file script_scanner_table.h The native leaves of the Rust script registry (`script_scanner.rs` `Services`); only `script_scanner.cpp` includes this header. */
#ifndef RUST_SCRIPT_SCANNER_TABLE_H
#define RUST_SCRIPT_SCANNER_TABLE_H
#include <stdint.h>
#include "byte_span_ffi.h"
#include "service_defaults.hpp"
#include "../3rdparty/md5/md5.h"

class ScriptInfo;
struct OpenTTDSharedServices;

struct OpenTTDScriptScannerServices {
	const OpenTTDSharedServices *shared;

	void (*info_delete)(ScriptInfo *) noexcept OPENTTD_SERVICE_DEFAULT(info_delete);
	void (*script_checksum)(uint8_t, OpenTTDByteSpan, OpenTTDByteSpan, uint8_t (*)[MD5_HASH_BYTES]) noexcept OPENTTD_SERVICE_DEFAULT(script_checksum);
};
#endif /* RUST_SCRIPT_SCANNER_TABLE_H */
