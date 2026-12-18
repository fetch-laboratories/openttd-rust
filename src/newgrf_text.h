/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_text.h Header of Action 04 "universal holder" structure and functions */

#ifndef NEWGRF_TEXT_H
#define NEWGRF_TEXT_H

#include "newgrf_text_type.h"
#include "strings_type.h"
#include "table/control_codes.h"
#include "rust/byte_span_ffi.h"

extern "C" {
OpenTTDByteSpan openttd_rust_grf_text_list_get(const GRFTextList *list);
OpenTTDByteSpan openttd_rust_grf_text_wrapper_get(const GRFTextWrapper *text);
void openttd_rust_grf_text_wrapper_add_default(GRFTextWrapper *list, OpenTTDByteSpan text);
void openttd_rust_grf_text_wrapper_assign(GRFTextWrapper *dst, const GRFTextWrapper *src);
}

/** A text the selection found, or none for a null span. */
inline std::optional<std::string_view> GRFTextSpanView(OpenTTDByteSpan text)
{
	if (text.data == nullptr) return std::nullopt;
	return std::string_view{reinterpret_cast<const char *>(text.data), text.size};
}

/**
 * Get a C-string from a GRFText-list. If there is a translation for the
 * current language it is returned, otherwise the default translation
 * is returned. If there is neither a default nor a translation for the
 * current language nothing is returned.
 * @param text_list The GRFTextList to get the string from.
 */
inline std::optional<std::string_view> GetGRFStringFromGRFText(const GRFTextList &text_list) { return GRFTextSpanView(openttd_rust_grf_text_list_get(&text_list)); }

/**
 * Get a C-string from a GRFText-list, as the overload over the list does; nothing without a list.
 * @param text The GRFTextList to get the string from.
 */
inline std::optional<std::string_view> GetGRFStringFromGRFText(const GRFTextWrapper &text) { return GRFTextSpanView(openttd_rust_grf_text_wrapper_get(&text)); }

/**
 * Add a GRFText to a GRFText list. The text should not contain any text-codes.
 * The text will be added as a 'default language'-text.
 * @param list The list where the text should be added to.
 * @param text_to_add The text to add to the list.
 */
inline void AddGRFTextToList(GRFTextWrapper &list, std::string_view text_to_add) { openttd_rust_grf_text_wrapper_add_default(&list, {reinterpret_cast<const uint8_t *>(text_to_add.data()), text_to_add.size()}); }

/** GRFTextWrapper's copy assignment: \a dst shares \a src's list. */
inline void AssignGRFText(GRFTextWrapper &dst, const GRFTextWrapper &src) { openttd_rust_grf_text_wrapper_assign(&dst, &src); }

StringID AddGRFString(uint32_t grfid, GRFStringID stringid, uint8_t langid, bool new_scheme, bool allow_newlines, std::string_view text_to_add, StringID def_string);
StringID GetGRFStringID(uint32_t grfid, GRFStringID stringid);
std::string_view GetGRFStringPtr(StringIndexInTab stringid);
void SetCurrentGrfLangID(uint8_t language_id);
std::string TranslateTTDPatchCodes(uint32_t grfid, uint8_t language_id, bool allow_newlines, std::string_view str, StringControlCode byte80 = SCC_NEWGRF_PRINT_WORD_STRING_ID);

bool CheckGrfLangID(uint8_t lang_id, uint8_t grf_version);

std::vector<StringParameter> GetGRFStringTextStackParameters(const struct GRFFile *grffile, StringID stringid, std::span<const int32_t> textstack);
std::string GetGRFStringWithTextStack(const struct GRFFile *grffile, GRFStringID grfstringid, std::span<const int32_t> textstack);

#endif /* NEWGRF_TEXT_H */
