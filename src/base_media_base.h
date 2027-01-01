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
	/** The version of this base set. */
	std::span<const uint32_t> Version() const { return this->base.version; }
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
	static uint FindSets() { return openttd_rust_base_media_find_sets(to_underlying(KIND)); }

	/** Set the set to be used, or the best one for \c nullptr; true if it could be loaded. */
	static bool SetSet(const Tbase_set *set) { return openttd_rust_base_media_set_set(to_underlying(KIND), set == nullptr ? nullptr : &set->base) != 0; }
	/** Set the set with the given name to be used, or the best one for an empty name; true if it could be loaded. */
	static bool SetSetByName(std::string_view name) { return openttd_rust_base_media_set_set_by_name(to_underlying(KIND), RustByteSpan(name)) != 0; }

	/** Count the number of available sets. */
	static int GetNumSets() { return openttd_rust_base_media_get_num_sets(to_underlying(KIND)); }
	/** Get the index of the currently active set. */
	static int GetIndexOfUsedSet() { return openttd_rust_base_media_get_index_of_used_set(to_underlying(KIND)); }
	/** Get the set at the specified index. */
	static const Tbase_set *GetSet(int index) { return FromRecord(openttd_rust_base_media_get_set(to_underlying(KIND), index)); }
	/** Return the used set. */
	static const Tbase_set *GetUsedSet() { return FromRecord(openttd_rust_base_media_get_used_set(to_underlying(KIND))); }
};

#endif /* BASE_MEDIA_BASE_H */
