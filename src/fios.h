/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file fios.h Declarations for savegames operations */

#ifndef FIOS_H
#define FIOS_H

#include "landscape_type.h"
#include "gfx_type.h"
#include "newgrf_config.h"
#include "network/core/tcp_content_type.h"
#include "rust/fios_ffi.h"
#include "timer/timer_game_calendar.h"
#include "rust/owned_bytes.h"
#include "abi-record-load_check_data.h"

extern "C" void openttd_rust_load_check_data_clear();


/** Special values for save-load window for the data parameter of #InvalidateWindowData. */
enum SaveLoadInvalidateWindowData : uint8_t {
	SLIWD_RESCAN_FILES,          ///< Rescan all files (when changed directory, ...)
	SLIWD_SELECTION_CHANGES,     ///< File selection has changed (user click, ...)
	SLIWD_FILTER_CHANGES,        ///< The filename filter has changed (via the editbox)
};

/**
 * Container for loading in mode SL_LOAD_CHECK; Rust's record (fios.rs).
 */
struct LoadCheckData : OpenTTDLoadCheckData {
	/**
	 * Check whether loading the game resulted in errors.
	 * @return true if errors were encountered.
	 */
	bool HasErrors()
	{
		return this->checkable && this->error != INVALID_STRING_ID;
	}

	/**
	 * Check whether the game uses any NewGrfs.
	 * @return true if NewGrfs are used.
	 */
	bool HasNewGrfs()
	{
		return this->checkable && this->error == INVALID_STRING_ID && !this->grfconfig.empty();
	}

	/** Reset read data. */
	void Clear() { openttd_rust_load_check_data_clear(); }
};

extern "C" LoadCheckData _load_check_data; ///< Data loaded from save during SL_LOAD_CHECK.

/** List of file information, whose items Rust owns (`fios.rs`). */
class FileList : public RustVector<FiosItem> {
public:
	FileList() : RustVector<FiosItem>{nullptr, 0, 0} {}
	FileList(const FileList &) = delete;
	FileList &operator=(const FileList &) = delete;
	~FileList() { this->clear(); }

	void clear() { openttd_rust_file_list_clear(this); }
	void BuildFileList(AbstractFileType abstract_filetype, SaveLoadOperation fop, bool show_dirs);
};

enum SortingBits : uint8_t {
	SORT_ASCENDING  = 0,
	SORT_DESCENDING = 1,
	SORT_BY_DATE    = 0,
	SORT_BY_NAME    = 2
};
DECLARE_ENUM_AS_BIT_SET(SortingBits)

/* Variables to display file lists */
extern "C" SortingBits _savegame_sort_order;

void ShowSaveLoadDialog(AbstractFileType abstract_filetype, SaveLoadOperation fop);

bool FiosBrowseTo(const FiosItem *item);
bool FiosBrowseTo(DetailedFileType detailed, std::string_view name);

std::string FiosGetCurrentPath();
std::optional<uint64_t> FiosGetDiskFreeSpace(const std::string &path);
std::string FiosMakeHeightmapName(std::string_view name);
std::string FiosMakeSavegameName(std::string_view name);

std::tuple<FiosType, std::string> FiosGetSavegameListCallback(SaveLoadOperation fop, std::string_view file, std::string_view ext);
std::tuple<FiosType, std::string> FiosGetScenarioListCallback(SaveLoadOperation fop, std::string_view file, std::string_view ext);
std::tuple<FiosType, std::string> FiosGetHeightmapListCallback(SaveLoadOperation fop, std::string_view file, std::string_view ext);

void ScanScenarios();
std::optional<std::string_view> FindScenario(const ContentInfo &ci, bool md5sum);

/**
 * A savegame name automatically numbered.
 */
struct FiosNumberedSaveName : private OpenTTDFiosNumberedSaveName {
	FiosNumberedSaveName(const std::string &prefix);
	FiosNumberedSaveName(const FiosNumberedSaveName &) = delete;
	FiosNumberedSaveName &operator=(const FiosNumberedSaveName &) = delete;
	~FiosNumberedSaveName() { openttd_rust_fios_numbered_save_name_free(this); }
	friend void DoAutoOrNetsave(FiosNumberedSaveName &counter);
};

#endif /* FIOS_H */
