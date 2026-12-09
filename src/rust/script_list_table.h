/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file script_list_table.h The VM leaves C++ fills for `script_list_control.rs`; only the C++ that fills or calls it includes this header. */
#ifndef RUST_SCRIPT_LIST_TABLE_H
#define RUST_SCRIPT_LIST_TABLE_H
#include <stdint.h>
#include "service_defaults.hpp"

struct SQVM;

/** The Squirrel calls of ScriptList::_get and _nexti; see `script_list_control.rs` `Services`. */
struct OpenTTDScriptListServices {
	int64_t (*getinteger)(struct SQVM *, int64_t, int64_t *) noexcept OPENTTD_SERVICE_DEFAULT(getinteger);
	uint32_t (*gettype)(struct SQVM *, int64_t) noexcept OPENTTD_SERVICE_DEFAULT(gettype);
	void (*pushinteger)(struct SQVM *, int64_t) noexcept OPENTTD_SERVICE_DEFAULT(pushinteger);
	void (*pushnull)(struct SQVM *) noexcept OPENTTD_SERVICE_DEFAULT(pushnull);
};
#endif /* RUST_SCRIPT_LIST_TABLE_H */
