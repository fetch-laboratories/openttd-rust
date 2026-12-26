/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file strings.cpp Handling of translated strings. */

#include "stdafx.h"
#include "fileio_func.h"
#include "error.h"
#include "error_func.h"
#include "strings_func.h"
#include "language.h"
#include "string_func.h"
#include "smallmap_gui.h"
#include "window_func.h"
#include "debug.h"
#include "network/network_content_gui.h"
#include "gfx_layout.h"
#include "core/string_builder.hpp"
#include "core/utf8.hpp"
#include "cargotype.h"
#include "industrytype.h"
#include "industry.h"

#include "table/strings.h"
#include "table/control_codes.h"
#include "3rdparty/fmt/std.h"

#include "rust/encoded_adapter.hpp"
#include "rust/game_text_ffi.h"

#include "rust/language_ffi.h"
#include "rust/owned_bytes.h"
#include "rust/string_services.h"
#include "rust/strings_ffi.h"
#include "safeguards.h"

extern "C" RustVector<uint8_t> _config_language_file; ///< The file (name) stored in the configuration: Rust's static (strings.rs).

/**
 * Encode a string with no parameters into an encoded string.
 * @param str The StringID to format.
 * @returns The encoded string.
 */
EncodedString GetEncodedString(StringID str)
{
	return GetEncodedStringWithArgs(str, {});
}

/**
 * Encode a string with its parameters into an encoded string.
 * The encoded string can be stored and decoded later without requiring parameters to be stored separately.
 * @param str The StringID to format.
 * @param params The parameters of the string.
 * @returns The encoded string.
 */
EncodedString GetEncodedStringWithArgs(StringID str, std::span<const StringParameter> params)
{
	std::vector<OpenTTDRustEncodedParameter> descriptors;
	descriptors.reserve(params.size());
	for (const auto &parameter : params) descriptors.push_back(RustEncodedParameter(parameter));
	auto result = OwnRustEncoded(openttd_rust_encoded_serialize(str, descriptors.data(), descriptors.size(), RUST_ENCODED_STRING_ASSERTIONS));
	return EncodedString{CopyRustEncoded(result)};
}

/**
 * Replace a parameter of this EncodedString.
 * @note If the string cannot be decoded for some reason, an empty EncodedString will be returned instead.
 * @param param Index of parameter to replace.
 * @param data New data for parameter.
 * @returns a new EncodedString with the parameter replaced.
 */
EncodedString EncodedString::ReplaceParam(size_t param, StringParameter &&data) const
{
	auto result = OwnRustEncoded(openttd_rust_encoded_replace(reinterpret_cast<const uint8_t *>(this->string.data()), this->string.size(),
		param, RustEncodedParameter(data), RUST_ENCODED_NUMERIC_ASSERTIONS, RUST_ENCODED_STRING_ASSERTIONS));
	return EncodedString{CopyRustEncoded(result, this->string)};
}

/**
 * Decode the bytes of an encoded string.
 * @param encoded The encoded bytes.
 * @returns Decoded raw string.
 */
std::string DecodeEncodedBytes(std::string_view encoded)
{
	return GetString(STR_JUST_RAW_STRING, encoded);
}

/**
 * Decode the encoded string.
 * @returns Decoded raw string.
 */
std::string EncodedString::GetDecodedString() const
{
	return DecodeEncodedBytes(this->string);
}

extern "C" LoadedLanguagePack _langpack; ///< The loaded language pack, which Rust owns.

/**
 * Get the list separator string for the current language.
 * @returns string containing list separator to use.
 */
std::string_view GetListSeparator()
{
	return RustBytesView(_langpack.list_separator);
}

/**
 * Get the ellipsis string for the current language.
 * @returns string containing ellipsis to use.
 */
std::string_view GetEllipsis()
{
	return RustBytesView(_langpack.ellipsis);
}

std::string_view GetStringPtr(StringID string)
{
	return RustByteSpanView(openttd_rust_get_string_ptr(string));
}

/**
 * Resolve the given StringID into a std::string with formatting but no parameters.
 * @param string The unique identifier of the translatable string.
 * @return The std::string of the translated string.
 */
std::string GetString(StringID string)
{
	return GetStringWithArgs(string, {});
}

/**
 * Resolve the given StringID and append in place into an existing std::string with formatting but no parameters.
 * @param result The std::string to place the translated string.
 * @param string The unique identifier of the translatable string.
 */
void AppendStringInPlace(std::string &result, StringID string)
{
	AppendStringWithArgsInPlace(result, string, {});
}

/**
 * Get a parsed string with most special stringcodes replaced by the string parameters, and append it in place.
 * Each parameter gets the type that the string gives it.
 * @param result The std::string to place the parsed string.
 * @param string The ID of the string to parse.
 * @param params Arguments for the string.
 */
void AppendStringWithArgsInPlace(std::string &result, StringID string, std::span<StringParameter> params)
{
	/* No string takes more parameters than this today, so a call allocates nothing for them. */
	alignas(uint64_t) std::array<OpenTTDRustEncodedParameter, 20> buffer;
	std::vector<OpenTTDRustEncodedParameter> more;
	if (params.size() > buffer.size()) more.resize(params.size());
	OpenTTDRustEncodedParameter *descriptors = more.empty() ? buffer.data() : more.data();

	std::ranges::transform(params, descriptors, RustEncodedParameter);
	openttd_rust_get_string_with_args(string, descriptors, params.size(), &result);
	for (size_t i = 0; i < params.size(); i++) params[i].type = descriptors[i].type;
}

/**
 * Get a parsed string with most special stringcodes replaced by the string parameters.
 * @param string The ID of the string to parse.
 * @param args   Arguments for the string.
 * @return The parsed string.
 */
std::string GetStringWithArgs(StringID string, std::span<StringParameter> args)
{
	std::string result;
	AppendStringWithArgsInPlace(result, string, args);
	return result;
}

/**
 * Convert the given (internal) speed to the display speed.
 * @param speed the speed to convert
 * @return the converted speed.
 */
uint ConvertSpeedToDisplaySpeed(uint speed, VehicleType type)
{
	return openttd_rust_convert_speed_to_display_speed(speed, type);
}

/**
 * Convert the given display speed to the (internal) speed.
 * @param speed the speed to convert
 * @return the converted speed.
 */
uint ConvertDisplaySpeedToSpeed(uint speed, VehicleType type)
{
	return openttd_rust_convert_display_speed_to_speed(speed, type);
}

/**
 * Convert the given km/h-ish speed to the display speed.
 * @param speed the speed to convert
 * @return the converted speed.
 */
uint ConvertKmhishSpeedToDisplaySpeed(uint speed, VehicleType type)
{
	return openttd_rust_convert_kmhish_speed_to_display_speed(speed, type);
}

/**
 * Convert the given display speed to the km/h-ish speed.
 * @param speed the speed to convert
 * @return the converted speed.
 */
uint ConvertDisplaySpeedToKmhishSpeed(uint speed, VehicleType type)
{
	return openttd_rust_convert_display_speed_to_kmhish_speed(speed, type);
}

/**
 * Check whether a translation is sufficiently finished to offer it to the public.
 */
bool LanguagePackHeader::IsReasonablyFinished() const
{
	return openttd_rust_language_is_reasonably_finished(*this) != 0;
}

/**
 * Read a particular language.
 * @param lang The metadata about the language.
 * @return Whether the loading went okay or not.
 */
bool ReadLanguagePack(const LanguageMetadata *lang)
{
	/* Rust reads and publishes the pack and opens the collator of the language. */
	if (openttd_rust_read_language_pack(*lang) == 0) return false;

	RustBytesAssign(_config_language_file, FS2OTTD(GetLanguageFile(*_current_language).filename().native()));

#ifdef _WIN32
	extern void Win32SetCurrentLocaleName(std::string iso_code);
	Win32SetCurrentLocaleName(_current_language->header.isocode);
#endif

#ifdef WITH_COCOA
	extern void MacOSSetCurrentLocaleName(std::string_view iso_code);
	MacOSSetCurrentLocaleName(_current_language->header.isocode);
#endif

	Layouter::Initialize();

	/* Some lists need to be sorted again after a language change. */
	openttd_rust_game_text_reconsider_language();
	InitializeSortedCargoSpecs();
	SortIndustryTypes();
	BuildIndustriesLegend();
	BuildContentTypeStringList();
	InvalidateWindowClassesData(WC_BUILD_VEHICLE);      // Build vehicle window.
	InvalidateWindowClassesData(WC_TRAINS_LIST);        // Train group window.
	InvalidateWindowClassesData(WC_ROADVEH_LIST);       // Road vehicle group window.
	InvalidateWindowClassesData(WC_SHIPS_LIST);         // Ship group window.
	InvalidateWindowClassesData(WC_AIRCRAFT_LIST);      // Aircraft group window.
	InvalidateWindowClassesData(WC_INDUSTRY_DIRECTORY); // Industry directory window.
	InvalidateWindowClassesData(WC_STATION_LIST);       // Station list window.

	return true;
}

/* Win32 implementation in win32.cpp.
 * OS X implementation in os/macosx/macos.mm. */
#if !(defined(_WIN32) || defined(__APPLE__))
/**
 * Determine the current charset based on the environment
 * First check some default values, after this one we passed ourselves
 * and if none exist return the value for $LANG
 * @param param environment variable to check conditionally if default ones are not
 *        set. Pass nullptr if you don't want additional checks.
 * @return return string containing current charset, or nullptr if not-determinable
 */
std::optional<std::string> GetCurrentLocale(const char *param)
{
	std::string locale;
	auto assign = [](void *target, const uint8_t *bytes, size_t length) noexcept { static_cast<std::string *>(target)->assign(reinterpret_cast<const char *>(bytes), length); };
	if (openttd_rust_get_current_locale(param, assign, &locale) == 0) return std::nullopt;
	return locale;
}
#else
std::optional<std::string> GetCurrentLocale(const char *param);
#endif /* !(defined(_WIN32) || defined(__APPLE__)) */

/**
 * Get the language with the given NewGRF language ID.
 * @param newgrflangid NewGRF languages ID to check.
 * @return The language's metadata, or nullptr if it is not known.
 */
const LanguageMetadata *GetLanguage(uint8_t newgrflangid)
{
	return openttd_rust_get_language(newgrflangid);
}

/**
 * Make a list of the available language packs. Put the data in
 * #_languages list.
 */
void InitializeLanguagePacks()
{
	/* Acquire the locale of the current system */
	auto locale = GetCurrentLocale("LC_MESSAGES");

	const LanguageMetadata *chosen_language = openttd_rust_choose_language(RustByteSpan(RustBytesView(_config_language_file)), locale.has_value() ? RustByteSpan(*locale) : OpenTTDByteSpan{});
	if (chosen_language == nullptr) UserError("No available language packs (invalid versions?)");

	if (!ReadLanguagePack(chosen_language)) UserError("Can't read language pack '{}'", RustBytesView(chosen_language->file));
}

/**
 * Get the ISO language code of the currently loaded language.
 * @return the ISO code.
 */
std::string_view GetCurrentLanguageIsoCode()
{
	return _langpack.header.isocode;
}
