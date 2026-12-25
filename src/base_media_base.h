/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file base_media_base.h Generic functions for replacing base data (graphics, sounds). */

#ifndef BASE_MEDIA_BASE_H
#define BASE_MEDIA_BASE_H

#include "fileio_func.h"
#include "textfile_type.h"
#include "textfile_gui.h"
#include "rust/base_media_ffi.h"
#include "rust/string_services.h"

/**
 * Information about a single base set. Rust makes and owns it, and never frees it.
 * @tparam Record The set's record, which starts with what every kind of set has.
 */
template <class Record>
struct BaseSet : Record {
	BaseSet() = delete;
	BaseSet(const BaseSet &) = delete;
	void operator=(const BaseSet &) = delete;

	/** The name of the base set. */
	std::string_view Name() const { return RustBytesView(this->base.name); }
	/** URL for information about the base set. */
	std::string_view Url() const { return RustBytesView(this->base.url); }
	/** The version of this base set. */
	std::span<const uint32_t> Version() const { return this->base.version; }

	/**
	 * Get the number of invalid files.
	 * @note a missing file is invalid too!
	 * @return the number
	 */
	int GetNumInvalid() const { return static_cast<int>(this->base.files.size() - this->base.valid_files); }

	/**
	 * Get the description for the given ISO code.
	 * It falls back to the first two characters of the ISO code in case
	 * no match could be made with the full ISO code. If even then the
	 * matching fails the default is returned.
	 * @param isocode the isocode to search for
	 * @return the description
	 */
	std::string_view GetDescription(std::string_view isocode) const { return RustByteSpanView(openttd_rust_base_set_get_description(this->base, RustByteSpan(isocode))); }

	/**
	 * Search a textfile file next to this base media.
	 * @param type The type of the textfile to search for.
	 * @return The filename for the textfile.
	 */
	std::optional<std::string> GetTextfile(TextfileType type) const
	{
		for (const auto &file : this->base.files) {
			auto textfile = ::GetTextfile(type, BASESET_DIR, RustBytesView(file.filename));
			if (textfile.has_value()) {
				return textfile;
			}
		}
		return std::nullopt;
	}
};

/**
 * Base for all base media (graphics, sounds)
 * @tparam Tbase_set the real set we're going to be
 * @tparam KIND the kind of that set
 */
template <class Tbase_set, OpenTTDBaseSetKind KIND>
class BaseMedia {
	/** The set that starts with the given record. */
	static const Tbase_set *FromRecord(const OpenTTDBaseSet *set)
	{
		static_assert(std::is_standard_layout_v<Tbase_set> && offsetof(Tbase_set, base) == 0);
		return reinterpret_cast<const Tbase_set *>(set);
	}

public:
	/** Do the scan for files. */
	static uint FindSets() { return openttd_rust_base_media_find_sets(KIND); }

	/** Set the set to be used, or the best one for \c nullptr; true if it could be loaded. */
	static bool SetSet(const Tbase_set *set) { return openttd_rust_base_media_set_set(KIND, set == nullptr ? nullptr : &set->base) != 0; }
	/** Set the set with the given name to be used, or the best one for an empty name; true if it could be loaded. */
	static bool SetSetByName(std::string_view name) { return openttd_rust_base_media_set_set_by_name(KIND, RustByteSpan(name)) != 0; }
	/** Set the set with the given short name to be used, or the best one for 0; true if it could be loaded. */
	static bool SetSetByShortname(uint32_t shortname) { return openttd_rust_base_media_set_set_by_shortname(KIND, shortname) != 0; }

	/** Returns a list with the sets. */
	static void GetSetsList(std::back_insert_iterator<std::string> &output_iterator)
	{
		openttd_rust_base_media_get_sets_list(KIND, [](void *target, const uint8_t *bytes, size_t length) noexcept {
			std::copy_n(reinterpret_cast<const char *>(bytes), length, *static_cast<std::back_insert_iterator<std::string> *>(target));
		}, &output_iterator);
	}

	/** Count the number of available sets. */
	static int GetNumSets() { return openttd_rust_base_media_get_num_sets(KIND); }
	/** Get the index of the currently active set. */
	static int GetIndexOfUsedSet() { return openttd_rust_base_media_get_index_of_used_set(KIND); }
	/** Get the set at the specified index. */
	static const Tbase_set *GetSet(int index) { return FromRecord(openttd_rust_base_media_get_set(KIND, index)); }
	/** Return the used set. */
	static const Tbase_set *GetUsedSet() { return FromRecord(openttd_rust_base_media_get_used_set(KIND)); }

	/**
	 * Check whether there's an available base set matching some information, its checksum included.
	 * @param ci The content info to compare it to.
	 * @return The filename of the first file of the base set, or \c std::nullopt if there is no match.
	 */
	static std::optional<std::string_view> TryGetBaseSetFile(const OpenTTDContentInfo &ci)
	{
		OpenTTDByteSpan file = openttd_rust_base_media_try_get_file(KIND, ci);
		if (file.data == nullptr) return std::nullopt;
		return RustByteSpanView(file);
	}
};

#endif /* BASE_MEDIA_BASE_H */
