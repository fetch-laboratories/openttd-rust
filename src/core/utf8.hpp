/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/**
 * @file utf8.hpp Handling of UTF-8 encoded data.
 */

#ifndef UTF8_HPP
#define UTF8_HPP

#include "bitmath_func.hpp"
#include "../rust/utf8_ffi.h"

[[nodiscard]] std::pair<char[4], size_t> EncodeUtf8(char32_t c);
/** Decode ASCII without crossing the boundary; Rust handles the complete codec. */
[[nodiscard]] inline std::pair<size_t, char32_t> DecodeUtf8(std::string_view buf)
{
	if (!buf.empty()) {
		auto byte = static_cast<uint8_t>(buf[0]);
		if (byte < 0x80) return {1, byte};
	}
	auto decoded = openttd_rust_decode_utf8(reinterpret_cast<const uint8_t *>(buf.data()), buf.size());
	return {decoded.length, static_cast<char32_t>(decoded.codepoint)};
}

#endif /* UTF8_HPP */
