/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/**
 * @file fios.cpp
 * This file contains functions for building file lists for the save/load dialogs.
 */

#include "stdafx.h"
#include "fileio_func.h"
#include "fios.h"
#include "openttd.h"
#include "screenshot.h"
#include "settings_type.h"
#include "rust/fileio_ffi.h"
#include "rust/service_table_check.hpp"
#include "rust/string_services.h"
#include "abi-table-fios.h"
#include "abi-visit-OpenTTDFiosServices.hpp"
#include <filesystem>

#include "safeguards.h"

/* OS-specific functions are taken from their respective files (win32/unix .c) */
extern bool FiosIsRoot(const std::string &path);
extern bool FiosIsHiddenFile(const std::filesystem::path &path);
extern void FiosGetDrives(FileList &file_list);

/* fileio_type.rs and fios.rs number these. */
static_assert(FT_NONE == 0 && FT_SAVEGAME == 1 && FT_SCENARIO == 2 && FT_HEIGHTMAP == 3 && FT_TOWN_DATA == 4 && FT_INVALID == 7);
static_assert(DFT_OLD_GAME_FILE == 0 && DFT_GAME_FILE == 1 && DFT_HEIGHTMAP_BMP == 2 && DFT_HEIGHTMAP_PNG == 3 && DFT_TOWN_DATA_JSON == 4);
static_assert(DFT_FIOS_DRIVE == 5 && DFT_FIOS_PARENT == 6 && DFT_FIOS_DIR == 7 && DFT_FIOS_DIRECT == 8 && DFT_INVALID == 255);
static_assert(SLO_LOAD == 1 && SLO_SAVE == 2);
static_assert(SORT_ASCENDING == 0 && SORT_DESCENDING == 1 && SORT_BY_DATE == 0 && SORT_BY_NAME == 2);

static const OpenTTDFiosServices _rust_fios_services{
	.fios_get_drives = [](void *file_list) noexcept { FiosGetDrives(*static_cast<FileList *>(static_cast<RustVector<FiosItem> *>(file_list))); },
	.fios_is_hidden_file = [](OpenTTDByteSpan path) noexcept -> uint8_t { return FiosIsHiddenFile(OTTD2FS(RustByteSpanView(path))); },
	.fios_is_root = [](OpenTTDByteSpan path) noexcept -> uint8_t { return FiosIsRoot(std::string{RustByteSpanView(path)}); },
	.personal_dir = RustByteSpan(PERSONAL_DIR),
#ifdef WITH_PNG
	.with_png = 1,
#else
	.with_png = 0,
#endif /* WITH_PNG */
};
/* Bound before main, as -g and -q ask for the type of a file while the command line is read. */
[[maybe_unused]] static const bool _rust_fios_bound = (openttd_rust_fios_bind(&_rust_fios_services), true);
bool CheckAbi_fios() { return AbiServicesComplete(_rust_fios_services); }

/**
 * Construct a file list with the given kind of files, for the stated purpose.
 * @param abstract_filetype Kind of files to collect.
 * @param fop Purpose of the collection, either #SLO_LOAD or #SLO_SAVE.
 * @param show_dirs Whether to show directories.
 */
void FileList::BuildFileList(AbstractFileType abstract_filetype, SaveLoadOperation fop, bool show_dirs)
{
	openttd_rust_file_list_build(this, abstract_filetype, fop, show_dirs);
}

/**
 * Find file information of a file by its name from the file list.
 * @param file The filename to return information about. Can be the actual name
 *             or a numbered entry into the filename list.
 * @return The information on the file, or \c nullptr if the file is not available.
 */
const FiosItem *FileList::FindItem(std::string_view file)
{
	return openttd_rust_file_list_find_item(this, RustByteSpan(file));
}

/**
 * Get the current path/working directory.
 */
std::string FiosGetCurrentPath()
{
	return std::string{RustByteSpanView(openttd_rust_fios_get_current_path())};
}

/**
 * Browse to a new path based on the type and the name of an item, starting at the current path.
 * @param detailed What to do.
 * @param name The name of the item.
 * @return \c true when the path got changed.
 */
bool FiosBrowseTo(DetailedFileType detailed, std::string_view name)
{
	return openttd_rust_fios_browse_to(detailed, RustByteSpan(name)) != 0;
}

/**
 * Browse to a new path based on the passed \a item, starting at the current path.
 * @param *item Item telling us what to do.
 * @return \c true when the path got changed.
 */
bool FiosBrowseTo(const FiosItem *item)
{
	return FiosBrowseTo(item->type.detailed, RustBytesView(item->name));
}

/**
 * Make a save game or scenario filename from a name.
 * @param name Name of the file.
 * @return The completed filename.
 */
std::string FiosMakeSavegameName(std::string_view name)
{
	std::string filename;
	openttd_rust_fios_make_savegame_name(RustByteSpan(name), RustStringAppend, &filename);
	return filename;
}

/**
 * Construct a filename for a height map.
 * @param name Filename.
 * @return The completed filename.
 */
std::string FiosMakeHeightmapName(std::string_view name)
{
	std::string filename;
	openttd_rust_fios_make_heightmap_name(RustByteSpan(name), RustByteSpan(GetCurrentScreenshotExtension()), RustStringAppend, &filename);
	return filename;
}

/** The type and the title of a file, as one of Rust's callbacks finds them. */
static std::tuple<FiosType, std::string> TypeAndTitle(decltype(openttd_rust_fios_get_savegame_list_callback) *callback, SaveLoadOperation fop, std::string_view file, std::string_view ext)
{
	std::tuple<FiosType, std::string> result{FIOS_TYPE_INVALID, {}};
	callback(fop, RustByteSpan(file), RustByteSpan(ext), &std::get<0>(result), RustStringAppend, &std::get<1>(result));
	return result;
}

/**
 * Tells if a file is a savegame or not.
 * @param fop Purpose of collecting the list.
 * @param file Name of the file to check.
 * @param ext A pointer to the extension identifier inside file
 * @return a FIOS_TYPE_* type of the found file, FIOS_TYPE_INVALID if not a savegame, and the title of the file (if any).
 */
std::tuple<FiosType, std::string> FiosGetSavegameListCallback(SaveLoadOperation fop, std::string_view file, std::string_view ext)
{
	return TypeAndTitle(openttd_rust_fios_get_savegame_list_callback, fop, file, ext);
}

/**
 * Tells if a file is a scenario or not.
 * @param fop Purpose of collecting the list.
 * @param file Name of the file to check.
 * @param ext A pointer to the extension identifier inside file
 * @return a FIOS_TYPE_* type of the found file, FIOS_TYPE_INVALID if not a scenario and the title of the file (if any).
 */
std::tuple<FiosType, std::string> FiosGetScenarioListCallback(SaveLoadOperation fop, std::string_view file, std::string_view ext)
{
	return TypeAndTitle(openttd_rust_fios_get_scenario_list_callback, fop, file, ext);
}

/** Tells if a file is a heightmap or not, as #FiosGetSavegameListCallback does for savegames. */
std::tuple<FiosType, std::string> FiosGetHeightmapListCallback(SaveLoadOperation fop, std::string_view file, std::string_view ext)
{
	return TypeAndTitle(openttd_rust_fios_get_heightmap_list_callback, fop, file, ext);
}

/**
 * Get the directory for screenshots.
 * @return path to screenshots
 */
std::string_view FiosGetScreenshotDir()
{
	OpenTTDByteSpan path = openttd_rust_fios_get_screenshot_dir();
	return {reinterpret_cast<const char *>(path.data), path.size};
}

/**
 * Find a given scenario based on its unique ID.
 * @param ci The content info to compare it to.
 * @param md5sum Whether to look at the md5sum or the id.
 * @return The filename of the file, else \c std::nullopt.
 */
std::optional<std::string_view> FindScenario(const ContentInfo &ci, bool md5sum)
{
	OpenTTDByteSpan filename = openttd_rust_find_scenario(ci, md5sum);
	if (filename.data == nullptr) return std::nullopt;
	return RustByteSpanView(filename);
}

/**
 * Force a (re)scan of the scenarios.
 */
void ScanScenarios()
{
	openttd_rust_scan_scenarios();
}

/**
 * Constructs FiosNumberedSaveName. Initial number is the most recent save, or -1 if not found.
 * @param prefix The prefix to use to generate a filename.
 */
FiosNumberedSaveName::FiosNumberedSaveName(const std::string &prefix) : OpenTTDFiosNumberedSaveName{}
{
	openttd_rust_fios_numbered_save_name_init(this, RustByteSpan(prefix));
}

/**
 * Generate a savegame name and number according to _settings_client.gui.max_num_autosaves.
 * @return A filename in format "<prefix><number>.sav".
 */
std::string FiosNumberedSaveName::Filename()
{
	std::string filename;
	openttd_rust_fios_numbered_save_name_filename(this, _settings_client.gui.max_num_autosaves, RustStringAppend, &filename);
	return filename;
}

/**
 * Generate an extension for a savegame name.
 * @return An extension in format "-<prefix>.sav".
 */
std::string FiosNumberedSaveName::Extension()
{
	std::string extension;
	openttd_rust_fios_numbered_save_name_extension(this, RustStringAppend, &extension);
	return extension;
}
