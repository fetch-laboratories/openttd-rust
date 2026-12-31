/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */


/** @file textfile_gui.h GUI functions related to textfiles. The window is Rust (openttd-gui, textfile_gui.rs). */

#ifndef TEXTFILE_GUI_H
#define TEXTFILE_GUI_H

#include "strings_type.h"
#include "textfile_type.h"
#include "rust/byte_span_ffi.h"
#include "rust/call_ffi.h"

struct ContentInfo;
struct GRFConfig;
struct OpenTTDBaseSet;
struct OpenTTDWindow;

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_show_base_set_textfile_window(OpenTTDWindow *parent, uint8_t file_type, const OpenTTDBaseSet &baseset, uint32_t content_type);
void OPENTTD_RUST_CALL openttd_rust_show_content_textfile_window(OpenTTDWindow *parent, uint8_t file_type, const ContentInfo *ci);
void OPENTTD_RUST_CALL openttd_rust_show_newgrf_textfile_window(OpenTTDWindow *parent, uint8_t file_type, const GRFConfig *c);
void OPENTTD_RUST_CALL openttd_rust_show_script_textfile_window(OpenTTDWindow *parent, uint8_t file_type, uint8_t slot);
/** Show the text of the survey in the window that openttd_rust_survey_result_textfile_open made. */
void OPENTTD_RUST_CALL openttd_rust_survey_result_textfile_load(OpenTTDWindow *w, OpenTTDByteSpan result);
/** Close the survey's window that the parent has, and open one without a text. */
OpenTTDWindow *OPENTTD_RUST_CALL openttd_rust_survey_result_textfile_open(OpenTTDWindow *parent);
}

#endif /* TEXTFILE_GUI_H */
