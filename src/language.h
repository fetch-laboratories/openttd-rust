/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file language.h Information about languages and their files. */

#ifndef LANGUAGE_H
#define LANGUAGE_H

#include "strings_type.h"
#include "rust/owned_bytes.h"
#include <filesystem>

static const uint8_t CASE_GENDER_LEN = 16; ///< The (maximum) length of a case/gender string.
static const uint8_t MAX_NUM_GENDERS =  8; ///< Maximum number of supported genders.
static const uint8_t MAX_NUM_CASES   = 16; ///< Maximum number of supported cases.

/** Header of a language file. */
struct LanguagePackHeader {
	static const uint32_t IDENT = 0x474E414C; ///< Identifier for OpenTTD language files, big endian for "LANG"

	uint32_t ident = 0; ///< 32-bits identifier
	uint32_t version = 0; ///< 32-bits of auto generated version info which is basically a hash of strings.h
	char name[32] = ""; ///< the international name of this language
	char own_name[32] = ""; ///< the localized name of this language
	char isocode[16] = ""; ///< the ISO code for the language (not country code)
	uint16_t offsets[TEXT_TAB_END] = {}; ///< the offsets

	/** Thousand separator used for anything not currencies */
	char digit_group_separator[8] = ",";
	/** Thousand separator used for currencies */
	char digit_group_separator_currency[8] = ",";
	/** Decimal separator */
	char digit_decimal_separator[8] = ".";
	uint16_t missing = 0; ///< number of missing strings.
	uint8_t plural_form = 0; ///< plural form index
	uint8_t text_dir = 0; ///< default direction of the text
	/**
	 * Windows language ID:
	 * Windows cannot and will not convert isocodes to something it can use to
	 * determine whether a font can be used for the language or not. As a result
	 * of that we need to pass the language id via strgen to OpenTTD to tell
	 * what language it is in "Windows". The ID is the 'locale identifier' on:
	 *   http://msdn.microsoft.com/en-us/library/ms776294.aspx
	 */
	uint16_t winlangid = 0; ///< windows language id
	uint8_t newgrflangid = 0; ///< newgrf language id
	uint8_t num_genders = 0; ///< the number of genders of this language
	uint8_t num_cases = 0; ///< the number of cases of this language
	uint8_t pad[3] = {}; ///< pad header to be a multiple of 4

	char genders[MAX_NUM_GENDERS][CASE_GENDER_LEN] = {}; ///< the genders used by this translation
	char cases[MAX_NUM_CASES][CASE_GENDER_LEN] = {}; ///< the cases used by this translation

	bool IsReasonablyFinished() const;

	/**
	 * Get the index for the given gender.
	 * @param gender_str The string representation of the gender.
	 * @return The index of the gender, or MAX_NUM_GENDERS when the gender is unknown.
	 */
	uint8_t GetGenderIndex(std::string_view gender_str) const
	{
		auto it = std::ranges::find(this->genders, gender_str);
		return static_cast<uint8_t>(std::distance(std::begin(this->genders), it));
	}

	/**
	 * Get the index for the given case.
	 * @param case_str The string representation of the case.
	 * @return The index of the case, or MAX_NUM_CASES when the case is unknown.
	 */
	uint8_t GetCaseIndex(std::string_view case_str) const
	{
		auto it = std::ranges::find(this->cases, case_str);
		return static_cast<uint8_t>(std::distance(std::begin(this->cases), it));
	}
};
/** Make sure the size is right. */
static_assert(sizeof(LanguagePackHeader) % 4 == 0);

/* Rust owns the records (`language.rs`), which hold the header above. */
#include "abi-record-language.h"

/* Rust owns the list and the current language; they are read in place. Not const, or the compiler could keep a value over a change of language. */
extern "C" {
extern RustVector<LanguageMetadata> _languages; ///< The actual list of language meta data.
extern const LanguageMetadata *_current_language; ///< The currently loaded language.
}

/** The path of the file a language was read from. */
inline std::filesystem::path GetLanguageFile(const LanguageMetadata &lang) { return OTTD2FS(RustBytesView(lang.file)); }

bool ReadLanguagePack(const LanguageMetadata *lang);
const LanguageMetadata *GetLanguage(uint8_t newgrflangid);

#endif /* LANGUAGE_H */
