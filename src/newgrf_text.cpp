/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/**
 * @file newgrf_text.cpp
 * Implementation of  Action 04 "universal holder" structure and functions.
 * This file implements a linked-lists of strings,
 * holding everything that the newgrf action 04 will send over to OpenTTD.
 * One of the biggest problems is that Dynamic lang Array uses ISO codes
 * as way to identifying current user lang, while newgrf uses bit shift codes
 * not related to ISO.  So equivalence functionality had to be set.
 */

#include "stdafx.h"

#include "rust/newgrf_text_ffi.h"
#include "rust/strings_ffi.h"
#include "newgrf.h"
#include "newgrf_storage.h"
#include "newgrf_text.h"
#include "newgrf_cargo.h"
#include "string_func.h"
#include "timer/timer_game_calendar.h"
#include "debug.h"

#include "table/strings.h"
#include "table/control_codes.h"

#include "safeguards.h"

static_assert(SCC_BIGFONT == 0xE006 && SCC_BLACK == 0xE052 && SCC_BLUE == 0xE042 && SCC_BROWN == 0xE04D && SCC_BUS == 0xE2B6);
static_assert(SCC_CHECKMARK == 0xE2AC && SCC_CITY == 0xE29C && SCC_CREAM == 0xE04C && SCC_CROSS == 0xE2AD && SCC_DKBLUE == 0xE051);
static_assert(SCC_DKGREEN == 0xE04B && SCC_DOWN_ARROW == 0xE2AA && SCC_GENDER_INDEX == 0xE03E && SCC_GENDER_LIST == 0xE03D && SCC_GOLD == 0xE044);
static_assert(SCC_GRAY == 0xE050 && SCC_GREEN == 0xE049 && SCC_LORRY == 0xE2B5 && SCC_LTBLUE == 0xE04F && SCC_LTBROWN == 0xE047);
static_assert(SCC_NEWGRF_DISCARD_WORD == 0xE072 && SCC_NEWGRF_PRINT_BYTE_HEX == 0xE063 && SCC_NEWGRF_PRINT_DWORD_DATE_LONG == 0xE067 && SCC_NEWGRF_PRINT_DWORD_FORCE == 0xE070 && SCC_NEWGRF_PRINT_DWORD_HEX == 0xE065);
static_assert(SCC_NEWGRF_PRINT_DWORD_SIGNED == 0xE056 && SCC_NEWGRF_PRINT_QWORD_CURRENCY == 0xE062 && SCC_NEWGRF_PRINT_QWORD_HEX == 0xE066 && SCC_NEWGRF_PRINT_WORD_DATE_LONG == 0xE05C && SCC_NEWGRF_PRINT_WORD_HEX == 0xE064);
static_assert(SCC_NEWGRF_PRINT_WORD_STATION_NAME == 0xE061 && SCC_NEWGRF_PRINT_WORD_STRING_ID == 0xE05B && SCC_NEWGRF_PRINT_WORD_VOLUME_LONG == 0xE05F && SCC_NEWGRF_PRINT_WORD_WEIGHT_LONG == 0xE060 && SCC_NEWGRF_PUSH_WORD == 0xE071);
static_assert(SCC_NEWGRF_ROTATE_TOP_4_WORDS == 0xE073 && SCC_NEWGRF_STRINL == 0xE074 && SCC_ORANGE == 0xE048 && SCC_PLANE == 0xE2B7 && SCC_PLURAL_LIST == 0xE03C);
static_assert(SCC_POP_COLOUR == 0xE055 && SCC_PURPLE == 0xE046 && SCC_PUSH_COLOUR == 0xE054 && SCC_RED == 0xE045 && SCC_RIGHT_ARROW == 0xE2AF);
static_assert(SCC_SET_CASE == 0xE040 && SCC_SHIP == 0xE2B8 && SCC_SILVER == 0xE043 && SCC_SMALL_DOWN_ARROW == 0xE2BD && SCC_SMALL_UP_ARROW == 0xE2BC);
static_assert(SCC_SUPERSCRIPT_M1 == 0xE2B9 && SCC_SWITCH_CASE == 0xE041 && SCC_TINYFONT == 0xE005 && SCC_TOWN == 0xE29B && SCC_TRAIN == 0xE2B4);
static_assert(SCC_UP_ARROW == 0xE2A0 && SCC_WHITE == 0xE04E && SCC_YELLOW == 0xE04A);

static_assert(TEXT_TAB_NEWGRF_START == 64 && TAB_SIZE_BITS == 11 && TAB_SIZE_NEWGRF == 524288);

std::string TranslateTTDPatchCodes(uint32_t grfid, uint8_t language_id, bool allow_newlines, std::string_view str, StringControlCode byte80)
{
	std::string result;
	openttd_rust_grf_text_translate(grfid, language_id, allow_newlines, reinterpret_cast<const uint8_t *>(str.data()), str.size(), byte80, &result, [](void *output, const uint8_t *data, size_t size) noexcept { static_cast<std::string *>(output)->assign(reinterpret_cast<const char *>(data), size); });
	return result;
}

/**
 * Returns the index for this stringid associated with its grfID
 */
StringID GetGRFStringID(uint32_t grfid, GRFStringID stringid)
{
	return openttd_rust_grf_text_id(grfid, stringid.base());
}


/**
 * Equivalence Setter function between game and newgrf langID.
 * This function will adjust _currentLangID as to what is the LangID
 * of the current language set by the user.
 * This function is called after the user changed language,
 * from strings.cpp:ReadLanguagePack
 * @param language_id iso code of current selection
 */
void SetCurrentGrfLangID(uint8_t language_id)
{
	openttd_rust_grf_text_set_language(language_id);
}

bool CheckGrfLangID(uint8_t lang_id, uint8_t grf_version)
{
	return openttd_rust_grf_text_check_language(lang_id, grf_version);
}

/**
 * Format a GRF string using the text ref stack for parameters.
 * @param grffile GRFFile of string.
 * @param grfstringid GRFStringID of string.
 * @param textstack Text parameter stack.
 * @returns Formatted string.
 */
std::string GetGRFStringWithTextStack(const struct GRFFile *grffile, GRFStringID grfstringid, std::span<const int32_t> textstack)
{
	std::string result;
	openttd_rust_get_grf_string_with_text_stack(grffile, grfstringid.base(), textstack.data(), textstack.size(), &result);
	return result;
}
