/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file error.h Functions related to errors. */

#ifndef ERROR_H
#define ERROR_H

#include "strings_type.h"
#include "company_type.h"
#include "command_type.h"
#include "core/geometry_type.hpp"
#include "rust/call_ffi.h"
#include "rust/command_cost_services.h"
#include "rust/string_services.h"

#include <chrono>

/** Message severity/type */
enum WarningLevel : uint8_t {
	WL_INFO,     ///< Used for DoCommand-like (and some non-fatal AI GUI) errors/information
	WL_WARNING,  ///< Other information
	WL_ERROR,    ///< Errors (eg. saving/loading failed)
	WL_CRITICAL, ///< Critical errors, the MessageBox is shown in all cases
};

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_clear_error_messages();
uint8_t OPENTTD_RUST_CALL openttd_rust_hide_active_error_message();
void OPENTTD_RUST_CALL openttd_rust_show_command_error(OpenTTDByteSpan summary_msg, int32_t x, int32_t y, OpenTTDCommandCost *cc);
void OPENTTD_RUST_CALL openttd_rust_show_error_message(OpenTTDByteSpan summary_msg, OpenTTDByteSpan detailed_msg, uint8_t wl, int32_t x, int32_t y, OpenTTDByteSpan extra_msg, uint8_t company);
}

/* The faces of `error.rs` and `error_gui.rs`. */
inline void ShowErrorMessage(EncodedString &&summary_msg, int x, int y, CommandCost &cc) { openttd_rust_show_command_error(RustByteSpan(RustEncodedBytes(summary_msg)), x, y, RustCommandCost(&cc)); }
inline void ShowErrorMessage(EncodedString &&summary_msg, EncodedString &&detailed_msg, WarningLevel wl, int x = 0, int y = 0, EncodedString &&extra_msg = {}, CompanyID company = CompanyID::Invalid())
{
	openttd_rust_show_error_message(RustByteSpan(RustEncodedBytes(summary_msg)), RustByteSpan(RustEncodedBytes(detailed_msg)), wl, x, y, RustByteSpan(RustEncodedBytes(extra_msg)), company.base());
}
inline bool HideActiveErrorMessage() { return openttd_rust_hide_active_error_message() != 0; }
inline void ClearErrorMessages() { openttd_rust_clear_error_messages(); }

#endif /* ERROR_H */
