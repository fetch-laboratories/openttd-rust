/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file win32.cpp What C++ still calls of the MS Windows system calls, which are in Rust (`win32.rs`). */

#include "../../stdafx.h"
#include "../../gfx_func.h"
#include "../../rust/os_ffi.h"
#include "../../rust/string_services.h"
#include "../../textbuf_gui.h"
#include <windows.h>
#include "win32.h"

#include "../../safeguards.h"

bool MyShowCursor(bool show, bool toggle)
{
	return openttd_rust_my_show_cursor(show, toggle) != 0;
}

void CreateConsole()
{
	openttd_rust_create_console();
}

std::optional<std::string> GetClipboardContents()
{
	std::string result;
	if (openttd_rust_get_clipboard_contents(RustStringAppend, &result) == 0) return std::nullopt;
	return result;
}

/**
 * Convert to OpenTTD's encoding from a wide string.
 * OpenTTD internal encoding is UTF8.
 * @param name valid string that will be converted (local, or wide)
 * @return converted string; if failed string is of zero-length
 * @see the current code-page comes from video\win32_v.cpp, event-notification
 * WM_INPUTLANGCHANGE
 */
std::string FS2OTTD(std::wstring_view name)
{
	int name_len = (name.length() >= INT_MAX) ? INT_MAX : static_cast<int>(name.length());
	int len = WideCharToMultiByte(CP_UTF8, 0, name.data(), name_len, nullptr, 0, nullptr, nullptr);
	if (len <= 0) return std::string();
	std::string utf8_buf(len, '\0'); // len includes terminating null
	WideCharToMultiByte(CP_UTF8, 0, name.data(), name_len, utf8_buf.data(), len, nullptr, nullptr);
	return utf8_buf;
}

/**
 * Convert from OpenTTD's encoding to a wide string.
 * OpenTTD internal encoding is UTF8.
 * @param name valid string that will be converted (UTF8)
 * @param console_cp convert to the console encoding instead of the normal system encoding.
 * @return converted string; if failed string is of zero-length
 */
std::wstring OTTD2FS(std::string_view name)
{
	int name_len = (name.length() >= INT_MAX) ? INT_MAX : static_cast<int>(name.length());
	int len = MultiByteToWideChar(CP_UTF8, 0, name.data(), name_len, nullptr, 0);
	if (len <= 0) return std::wstring();
	std::wstring system_buf(len, L'\0'); // len includes terminating null
	MultiByteToWideChar(CP_UTF8, 0, name.data(), name_len, system_buf.data(), len);
	return system_buf;
}


/**
 * Convert to OpenTTD's encoding from that of the environment in
 * UNICODE. OpenTTD encoding is UTF8, local is wide.
 * @param src wide string that will be converted
 * @param dst_buf span of valid char buffer that will receive the converted string
 * @return pointer to dst_buf. If conversion fails the string is of zero-length
 */
std::string_view convert_from_fs(const std::wstring_view src, std::span<char> dst_buf)
{
	/* Convert UTF-16 string to UTF-8. */
	int len = WideCharToMultiByte(CP_UTF8, 0, src.data(), static_cast<int>(src.size()), dst_buf.data(), static_cast<int>(dst_buf.size() - 1U), nullptr, nullptr);
	dst_buf[len] = '\0';

	return std::string_view(dst_buf.data(), len);
}
