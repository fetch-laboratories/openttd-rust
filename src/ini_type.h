/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file ini_type.h Types related to reading/writing '*.ini' files. */

#ifndef INI_TYPE_H
#define INI_TYPE_H

#include "debug.h"
#include "fileio_func.h"
#include "rust/string_services.h"
#include "rust/ini_ffi.h"


/** The items of a group or the groups of a file, in their order, as references to \a T. */
template <typename T, typename Record>
class IniRange {
	const RustVector<Record *> &records; ///< The records, each of which stays in its place while others are added.

public:
	/** Position in the range. */
	struct Iterator {
		Record *const *position; ///< The pointer to the current record.

		T &operator*() const { return static_cast<T &>(**this->position); }
		Iterator &operator++() { ++this->position; return *this; }
		bool operator==(const Iterator &) const = default;
	};

	explicit IniRange(const RustVector<Record *> &records) : records(records) {}

	Iterator begin() const { return {this->records.items}; }
	Iterator end() const { return {this->records.items + this->records.count}; }
	bool empty() const { return this->records.empty(); }
	T &front() const { return *this->begin(); }
};

/** A single "line" in an ini file. Rust makes and owns it. */
struct IniItem : OpenTTDIniItem {
	IniItem() = delete;
	IniItem(const IniItem &) = delete;
	void operator=(const IniItem &) = delete;

	/** The name of this item. */
	std::string_view Name() const { return RustBytesView(this->name); }
	/** The value of this item, valid until it is set. */
	std::optional<std::string_view> Value() const { return this->has_value ? std::make_optional(RustBytesView(this->value)) : std::nullopt; }
	/** Replace the current value with another value. */
	void SetValue(std::string_view value) { openttd_rust_ini_item_set_value(this, RustByteSpan(value)); }
};

/** A group within an ini file. Rust makes and owns it. */
struct IniGroup : OpenTTDIniGroup {
	IniGroup() = delete;
	IniGroup(const IniGroup &) = delete;
	void operator=(const IniGroup &) = delete;

	/** The name of the group. */
	std::string_view Name() const { return RustBytesView(this->name); }
	/** All items in the group. */
	IniRange<const IniItem, OpenTTDIniItem> Items() const { return IniRange<const IniItem, OpenTTDIniItem>(this->items); }

	/** Get the item with the given name, or \c nullptr if not found. */
	const IniItem *GetItem(std::string_view name) const { return static_cast<const IniItem *>(openttd_rust_ini_group_get_item(*this, RustByteSpan(name))); }
	/** Get the item with the given name, and if it doesn't exist create a new item. */
	IniItem &GetOrCreateItem(std::string_view name) { return static_cast<IniItem &>(*openttd_rust_ini_group_get_or_create_item(*this, RustByteSpan(name))); }
	/** Create an item with the given name. This does not reuse an existing item of the same name. */
	IniItem &CreateItem(std::string_view name) { return static_cast<IniItem &>(*openttd_rust_ini_group_create_item(*this, RustByteSpan(name))); }
	/** Clear all items in the group. */
	void Clear() { openttd_rust_ini_group_clear(*this); }
};

/* Rust reaches an item and a group by the address of the base. */
static_assert(sizeof(IniItem) == sizeof(OpenTTDIniItem) && sizeof(IniGroup) == sizeof(OpenTTDIniGroup));

/** Ini file that supports both loading and saving: the record of Rust, with its functions. */
struct IniFile : OpenTTDIniLoadFile {
	/** Create a new ini file without groups. */
	IniFile() { openttd_rust_ini_load_file_construct(this); }
	IniFile(const IniFile &) = delete;
	void operator=(const IniFile &) = delete;
	~IniFile() { openttd_rust_ini_load_file_destroy(this); }

	/** Get the group with the given name, or \c nullptr if not found. */
	const IniGroup *GetGroup(std::string_view name) const { return static_cast<const IniGroup *>(openttd_rust_ini_load_file_get_group(*this, RustByteSpan(name))); }
	/** Get the group with the given name, and if it doesn't exist create a new group. */
	IniGroup &GetOrCreateGroup(std::string_view name) { return static_cast<IniGroup &>(*openttd_rust_ini_load_file_get_or_create_group(*this, RustByteSpan(name))); }
	/** Load the data from the disk into this file, which nothing has been loaded into yet. */
	void LoadFromDisk(std::string_view filename, Subdirectory subdir) { openttd_rust_ini_load_file_load_from_disk(*this, RustByteSpan(filename), subdir); }
	/** Save the data to the disk. Returns whether saving succeeded. */
	bool SaveToDisk(std::string_view filename) { return openttd_rust_ini_file_save_to_disk(*this, RustByteSpan(filename)) != 0; }
};

/* Rust passes a file of its own by the address of the base. */
static_assert(sizeof(IniFile) == sizeof(OpenTTDIniLoadFile));

#endif /* INI_TYPE_H */
