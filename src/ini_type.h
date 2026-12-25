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
#include "rust/ini_ffi.h"

/** The bytes of a name, a value or a comment. */
inline OpenTTDByteSpan IniSpan(std::string_view text) { return {reinterpret_cast<const uint8_t *>(text.data()), text.size()}; }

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
	void SetValue(std::string_view value) { openttd_rust_ini_item_set_value(this, IniSpan(value)); }
};

/** A group within an ini file. Rust makes and owns it. */
struct IniGroup : OpenTTDIniGroup {
	IniGroup() = delete;
	IniGroup(const IniGroup &) = delete;
	void operator=(const IniGroup &) = delete;

	/** The name of the group. */
	std::string_view Name() const { return RustBytesView(this->name); }
	/** The type of the group. */
	IniGroupType Type() const { return this->type; }
	/** All items in the group. */
	IniRange<const IniItem, OpenTTDIniItem> Items() const { return IniRange<const IniItem, OpenTTDIniItem>(this->items); }
	/** Replace the comment before the group. */
	void SetComment(std::string_view comment) { RustBytesAssign(this->comment, comment); }

	/** Get the item with the given name, or \c nullptr if not found. */
	const IniItem *GetItem(std::string_view name) const { return static_cast<const IniItem *>(openttd_rust_ini_group_get_item(*this, IniSpan(name))); }
	/** Get the item with the given name, and if it doesn't exist create a new item. */
	IniItem &GetOrCreateItem(std::string_view name) { return static_cast<IniItem &>(*openttd_rust_ini_group_get_or_create_item(*this, IniSpan(name))); }
	/** Create an item with the given name. This does not reuse an existing item of the same name. */
	IniItem &CreateItem(std::string_view name) { return static_cast<IniItem &>(*openttd_rust_ini_group_create_item(*this, IniSpan(name))); }
	/** Remove the item with the given name. */
	void RemoveItem(std::string_view name) { openttd_rust_ini_group_remove_item(*this, IniSpan(name)); }
	/** Clear all items in the group. */
	void Clear() { openttd_rust_ini_group_clear(*this); }
};

/* Rust reaches an item and a group by the address of the base. */
static_assert(sizeof(IniItem) == sizeof(OpenTTDIniItem) && sizeof(IniGroup) == sizeof(OpenTTDIniGroup));

/** Ini file that only supports loading. */
struct IniLoadFile : OpenTTDIniLoadFile {
	using IniGroupNameList = std::initializer_list<const std::string_view>;

	/**
	 * Construct a new in-memory Ini file representation.
	 * @param list_group_names A list with group names that should be loaded as lists instead of variables. @see IGT_LIST
	 * @param seq_group_names  A list with group names that should be loaded as lists of names. @see IGT_SEQUENCE
	 */
	IniLoadFile(const IniGroupNameList &list_group_names = {}, const IniGroupNameList &seq_group_names = {})
	{
		std::vector<OpenTTDByteSpan> list_names, seq_names;
		for (std::string_view name : list_group_names) list_names.push_back(IniSpan(name));
		for (std::string_view name : seq_group_names) seq_names.push_back(IniSpan(name));
		openttd_rust_ini_load_file_construct(this, list_names.data(), list_names.size(), seq_names.data(), seq_names.size());
	}
	IniLoadFile(const IniLoadFile &) = delete;
	void operator=(const IniLoadFile &) = delete;
	virtual ~IniLoadFile() { openttd_rust_ini_load_file_destroy(this); }

	/** All groups in the ini. */
	IniRange<const IniGroup, OpenTTDIniGroup> Groups() const { return IniRange<const IniGroup, OpenTTDIniGroup>(this->groups); }

	/** Get the group with the given name, or \c nullptr if not found. */
	const IniGroup *GetGroup(std::string_view name) const { return static_cast<const IniGroup *>(openttd_rust_ini_load_file_get_group(*this, IniSpan(name))); }
	/** Get the group with the given name, or \c nullptr if not found. */
	IniGroup *GetGroup(std::string_view name) { return static_cast<IniGroup *>(openttd_rust_ini_load_file_get_group(*this, IniSpan(name))); }
	/** Get the group with the given name, and if it doesn't exist create a new group. */
	IniGroup &GetOrCreateGroup(std::string_view name) { return static_cast<IniGroup &>(*openttd_rust_ini_load_file_get_or_create_group(*this, IniSpan(name))); }
	/** Remove the groups whose name starts with the given name. */
	void RemoveGroup(std::string_view name) { openttd_rust_ini_load_file_remove_group(*this, IniSpan(name)); }

	/**
	 * Load the Ini file's data from the disk.
	 * @param filename the file to load.
	 * @param subdir the sub directory to load the file from.
	 * @pre nothing has been loaded yet.
	 */
	void LoadFromDisk(std::string_view filename, Subdirectory subdir)
	{
		assert(this->groups.empty());

		size_t size;
		auto in = this->OpenFile(filename, subdir, &size);
		if (!in.has_value()) return;

		auto report = [](void *target, OpenTTDByteSpan message) noexcept {
			static_cast<IniLoadFile *>(target)->ReportFileError({reinterpret_cast<const char *>(message.data), message.size});
		};
		openttd_rust_ini_load_file_load(this, *in, size, report, this);
	}

	/**
	 * Open the INI file.
	 * @param filename Name of the INI file.
	 * @param subdir The subdir to load the file from.
	 * @param[out] size Size of the opened file.
	 * @return File handle of the opened file, or \c std::nullopt.
	 */
	virtual std::optional<FileHandle> OpenFile(std::string_view filename, Subdirectory subdir, size_t *size) = 0;

	/**
	 * Report an error about the file contents.
	 * @param message The message to show.
	 */
	virtual void ReportFileError(std::string_view message) = 0;
};

#ifndef SETTINGSGEN
/** Ini file that supports both loading and saving. */
struct IniFile : IniLoadFile {
	/**
	 * Create a new ini file with given group names.
	 * @param list_group_names A list with group names that should be loaded as lists instead of variables. @see IGT_LIST
	 */
	IniFile(const IniGroupNameList &list_group_names = {}) : IniLoadFile(list_group_names) {}

	/**
	 * Save the Ini file's data to the disk.
	 * @param filename the file to save to.
	 * @return true if saving succeeded.
	 */
	bool SaveToDisk(const std::string &filename) { return openttd_rust_ini_file_save_to_disk(*this, IniSpan(filename)) != 0; }

	std::optional<FileHandle> OpenFile(std::string_view filename, Subdirectory subdir, size_t *size) override
	{
		/* Open the text file in binary mode to prevent end-of-line translations
		 * done by ftell() and friends, as defined by K&R. */
		return FioFOpenFile(filename, "rb", subdir, size);
	}

	void ReportFileError(std::string_view message) override { ShowInfo("{}", message); }
};
#endif /* SETTINGSGEN */

#endif /* INI_TYPE_H */
