/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file fileio.cpp Standard In/Out file operations */

#include "stdafx.h"
#include "error_func.h"
#include "fileio_func.h"
#include "random_access_file_type.h"
#include "rust/fileio_ffi.h"
#include <filesystem>
#include <system_error>

#include "safeguards.h"

extern std::string _config_file;
extern std::string _highscore_file;
extern std::string _hotkeys_file;
extern std::string _windows_file;
extern std::string _private_file;
extern std::string _secrets_file;
extern std::string _favs_file;
extern std::string _log_file;

/* fileio_type.rs and fileio_func.rs number these. */
static_assert(BASE_DIR == 0 && SAVE_DIR == 1 && AUTOSAVE_DIR == 2 && SCENARIO_DIR == 3 && HEIGHTMAP_DIR == 4 && OLD_GM_DIR == 5 && OLD_DATA_DIR == 6 && BASESET_DIR == 7 && NEWGRF_DIR == 8);
static_assert(LANG_DIR == 9 && AI_DIR == 10 && AI_LIBRARY_DIR == 11 && GAME_DIR == 12 && GAME_LIBRARY_DIR == 13 && SCREENSHOT_DIR == 14 && SOCIAL_INTEGRATION_DIR == 15 && DOCS_DIR == 16 && NUM_SUBDIRS == 17 && NO_DIRECTORY == 18);
static_assert(SP_WORKING_DIR == 0 && SP_PERSONAL_DIR_XDG == 1 && SP_PERSONAL_DIR == 2 && SP_SHARED_DIR == 3 && SP_BINARY_DIR == 4 && SP_INSTALLATION_DIR == 5);
static_assert(SP_APPLICATION_BUNDLE_DIR == 6 && SP_AUTODOWNLOAD_DIR == 7 && SP_AUTODOWNLOAD_PERSONAL_DIR == 8 && SP_AUTODOWNLOAD_PERSONAL_DIR_XDG == 9 && NUM_SEARCHPATHS == 10);
static_assert(to_underlying(TarScanner::Mode::Baseset) == 0 && to_underlying(TarScanner::Mode::NewGRF) == 1 && to_underlying(TarScanner::Mode::AI) == 2 && to_underlying(TarScanner::Mode::Scenario) == 3 && to_underlying(TarScanner::Mode::Game) == 4);
/* stdio.rs defines these. */
static_assert(SEEK_SET == 0 && SEEK_CUR == 1 && SEEK_END == 2);

/** A borrowed view of bytes from Rust. */
static std::string_view FileView(OpenTTDByteSpan span)
{
	return {reinterpret_cast<const char *>(span.data), span.size};
}

/** #OpenTTDPathSink that stores a path in a std::string. */
static void OPENTTD_RUST_CALL AssignPath(void *target, const uint8_t *bytes, size_t length) noexcept
{
	static_cast<std::string *>(target)->assign(reinterpret_cast<const char *>(bytes), length);
}

/**
 * Check whether the given file exists
 * @param filename the file to try for existence.
 * @param subdir the subdirectory to look in
 * @return true if and only if the file can be opened
 */
bool FioCheckFileExists(std::string_view filename, Subdirectory subdir)
{
	return openttd_rust_fio_check_file_exists(RustByteSpan(filename), subdir) != 0;
}

/**
 * Test whether the given filename exists.
 * @param filename the file to test.
 * @return true if and only if the file exists.
 */
bool FileExists(std::string_view filename)
{
	return openttd_rust_file_exists(RustByteSpan(filename)) != 0;
}

/**
 * Find a path to the filename in one of the search directories.
 * @param subdir Subdirectory to try.
 * @param filename Filename to look for.
 * @return String containing the path if the path was found, else an empty string.
 */
std::string FioFindFullPath(Subdirectory subdir, std::string_view filename)
{
	std::string path;
	openttd_rust_fio_find_full_path(subdir, RustByteSpan(filename), AssignPath, &path);
	return path;
}

std::string FioGetDirectory(Searchpath sp, Subdirectory subdir)
{
	std::string path;
	openttd_rust_fio_get_directory(sp, subdir, AssignPath, &path);
	return path;
}

std::string FioFindDirectory(Subdirectory subdir)
{
	std::string path;
	openttd_rust_fio_find_directory(subdir, AssignPath, &path);
	return path;
}

/**
 * Opens a OpenTTD file somewhere in a personal or global directory.
 * @param filename Name of the file to open.
 * @param subdir Subdirectory to open.
 * @return File handle of the opened file, or \c nullptr if the file is not available.
 */
std::optional<FileHandle> FioFOpenFile(std::string_view filename, std::string_view mode, Subdirectory subdir, size_t *filesize)
{
	return FileHandle::Adopt(openttd_rust_fio_fopen_file(RustByteSpan(filename), RustByteSpan(mode), subdir, filesize));
}

/**
 * Create a directory with the given name
 * If the parent directory does not exist, it will try to create that as well.
 * @param name the new name of the directory
 */
void FioCreateDirectory(const std::string &name)
{
	openttd_rust_fio_create_directory(RustByteSpan(name));
}

/**
 * Remove a file.
 * @param filename Filename to remove.
 * @return true iff the file was removed.
 */
bool FioRemove(const std::string &filename)
{
	return openttd_rust_fio_remove(RustByteSpan(filename)) != 0;
}

/**
 * Appends, if necessary, the path separator character to the end of the string.
 * It does not add the path separator to zero-sized strings.
 * @param buf  string to append the separator to
 * @return true iff the operation succeeded
 */
void AppendPathSeparator(std::string &buf)
{
	if (buf.empty()) return;

	if (buf.back() != PATHSEPCHAR) buf.push_back(PATHSEPCHAR);
}

/* static */ void OPENTTD_RUST_CALL ScanException::Failed(void *target, uint8_t step, int32_t code, OpenTTDByteSpan path) noexcept
{
	std::error_code error_code(code, std::system_category());
	auto &exception = static_cast<ScanException *>(target)->exception;
	if (step == 0) {
		exception = std::make_exception_ptr(std::filesystem::filesystem_error("status", OTTD2FS(FileView(path)), error_code));
	} else {
		exception = std::make_exception_ptr(std::filesystem::filesystem_error("directory iterator cannot advance", error_code));
	}
}

/* static */ uint TarScanner::DoScan(TarScanner::Modes modes)
{
	ScanException raised;
	uint num = openttd_rust_tar_scanner_do_scan(modes.base(), ScanException::Failed, &raised);
	raised.Rethrow();
	return num;
}

/**
 * Add a single file to the scanned files of a tar, circumventing the scanning code.
 * @param sd       The sub directory the file is in.
 * @param filename The name of the file to add.
 * @return True if the additions went correctly.
 */
/* static */ bool TarScanner::AddFile(Subdirectory sd, const std::string &filename)
{
	return openttd_rust_tar_scanner_add_file(sd, RustByteSpan(filename)) != 0;
}

/**
 * Get the files in a tar.
 * @param subdir The sub directory the tar was scanned for.
 * @param tar_filename The name of the tar.
 * @return The names of the files in the order of the list, or std::nullopt when the tar is not known.
 */
std::optional<std::vector<std::string>> GetTarFiles(Subdirectory subdir, std::string_view tar_filename)
{
	std::vector<std::string> files;
	auto visit = [](void *target, const uint8_t *bytes, size_t length) noexcept {
		static_cast<std::vector<std::string> *>(target)->emplace_back(reinterpret_cast<const char *>(bytes), length);
	};
	if (openttd_rust_tar_files(subdir, RustByteSpan(tar_filename), visit, &files) == 0) return std::nullopt;
	return files;
}

/**
 * Get the tar that holds a file.
 * @param subdir The sub directory the tar was scanned for.
 * @param name The name of the file, as the scan gives it.
 * @return The name of the tar, or std::nullopt when the file is not in a tar.
 */
std::optional<std::string> GetTarOfFile(Subdirectory subdir, std::string_view name)
{
	std::string tar_filename;
	if (openttd_rust_tar_of_file(subdir, RustByteSpan(name), AssignPath, &tar_filename) == 0) return std::nullopt;
	return tar_filename;
}

/**
 * Extract the tar with the given filename in the directory
 * where the tar resides.
 * @param tar_filename the name of the tar to extract.
 * @param subdir The sub directory the tar is in.
 * @return false on failure.
 */
bool ExtractTar(const std::string &tar_filename, Subdirectory subdir)
{
	return openttd_rust_extract_tar(RustByteSpan(tar_filename), subdir) != 0;
}

#if defined(_WIN32)
/**
 * Determine the base (personal dir and game data dir) paths
 * @param exe the path from the current path to the executable
 * @note defined in win32.cpp
 */
extern void DetermineBasePaths(std::string_view exe);
#endif /* defined(_WIN32) */

/**
 * Acquire the base paths (personal dir and game data dir),
 * fill all other paths (save dir, autosave dir etc) and
 * make the save and scenario directories.
 * @param exe the path from the current path to the executable
 * @param only_local_path Whether we shouldn't fill searchpaths with global folders.
 */
void DeterminePaths(std::string_view exe, bool only_local_path)
{
	const std::string config_file = _config_file;
	const OpenTTDPathSetup setup{
#if defined(WITH_PERSONAL_DIR)
		.personal_dir = RustByteSpan(PERSONAL_DIR),
#else
		.personal_dir = {},
#endif
#if defined(WITH_SHARED_DIR)
		.shared_dir = RustByteSpan(SHARED_DIR),
#else
		.shared_dir = {},
#endif
#if defined(GLOBAL_DATA_DIR)
		.global_data_dir = RustByteSpan(GLOBAL_DATA_DIR),
#else
		.global_data_dir = {},
#endif
		.config_file = RustByteSpan(config_file),
#if defined(_WIN32)
		.determine_base_paths = [](OpenTTDByteSpan path) noexcept { DetermineBasePaths(FileView(path)); },
#else
		.determine_base_paths = [](OpenTTDByteSpan) noexcept {}, // Rust has the body.
#endif
		.set_config_dir = [](OpenTTDByteSpan span) noexcept {
			std::string config_dir{FileView(span)};
			if (_config_file.empty()) _config_file = config_dir + "openttd.cfg";
			_highscore_file = config_dir + "hs.dat";
			_hotkeys_file = config_dir + "hotkeys.cfg";
			_windows_file = config_dir + "windows.cfg";
			_private_file = config_dir + "private.cfg";
			_secrets_file = config_dir + "secrets.cfg";
			_favs_file = config_dir + "favs.cfg";
		},
	};
	openttd_rust_determine_paths(RustByteSpan(exe), only_local_path, setup);

	_log_file = fmt::format("{}openttd.log", RustBytesView(_personal_dir));
}

/**
 * Sanitizes a filename, i.e. removes all illegal characters from it.
 * @param filename the filename
 */
void SanitizeFilename(std::string &filename)
{
	openttd_rust_sanitize_filename(reinterpret_cast<uint8_t *>(filename.data()), filename.size());
}

/**
 * Load a file into memory.
 * @param filename Name of the file to load.
 * @param[out] lenp Length of loaded data.
 * @param maxsize Maximum size to load.
 * @return Pointer to new memory containing the loaded data, or \c nullptr if loading failed.
 * @note If \a maxsize less than the length of the file, loading fails.
 */
std::unique_ptr<char[]> ReadFileToMem(const std::string &filename, size_t &lenp, size_t maxsize)
{
	std::unique_ptr<char[]> mem;
	auto allocate = [](void *target, size_t len) noexcept {
		auto &mem = *static_cast<std::unique_ptr<char[]> *>(target);
		mem = std::make_unique<char[]>(len + 1); // Zeroed, so the data ends in a NUL.
		return reinterpret_cast<uint8_t *>(mem.get());
	};
	if (openttd_rust_read_file_to_mem(RustByteSpan(filename), &lenp, maxsize, allocate, &mem) == 0) return nullptr;
	return mem;
}

/** The frame of one FileScanner::Scan, which the callbacks reach. */
struct ScanFrame : ScanException {
	std::function<bool(Subdirectory, OpenTTDByteSpan, size_t, OpenTTDByteSpan)> add_file; ///< FileScanner::AddFile of the scanner.

	/** The scanner Rust calls: an exception of AddFile stops the scan and waits in the frame. */
	OpenTTDFileScanner Scanner()
	{
		return {
			.add_file = [](void *target, Subdirectory subdir, OpenTTDByteSpan filename, size_t basepath_length, OpenTTDByteSpan tar_filename) noexcept -> uint8_t {
				auto &frame = *static_cast<ScanFrame *>(target);
				try {
					return frame.add_file(subdir, filename, basepath_length, tar_filename) ? 1 : 0;
				} catch (...) {
					frame.exception = std::current_exception();
					return 2;
				}
			},
			.failed = [](void *target, uint8_t step, int32_t code, OpenTTDByteSpan path) noexcept { ScanException::Failed(static_cast<ScanException *>(static_cast<ScanFrame *>(target)), step, code, path); },
			.target = this,
		};
	}
};

/**
 * Scan for files with the given extension in the given search path.
 * @param extension the extension of files to search for.
 * @param sd        the sub directory to search in.
 * @param tars      whether to search in the tars too.
 * @param recursive whether to search recursively
 * @return the number of found files, i.e. the number of times that
 *         AddFile returned true.
 */
uint FileScanner::Scan(std::string_view extension, Subdirectory sd, bool tars, bool recursive)
{
	this->subdir = sd;

	ScanFrame frame;
	frame.add_file = [this](Subdirectory subdir, OpenTTDByteSpan filename, size_t basepath_length, OpenTTDByteSpan tar_filename) {
		this->subdir = subdir;
		return this->AddFile(std::string{FileView(filename)}, basepath_length, std::string{FileView(tar_filename)});
	};
	uint num = openttd_rust_file_scanner_scan(frame.Scanner(), RustByteSpan(extension), sd, tars, recursive);
	frame.Rethrow();
	return num;
}

/**
 * Scan for files with the given extension in the given search path.
 * @param extension the extension of files to search for.
 * @param directory the sub directory to search in.
 * @param recursive whether to search recursively
 * @return the number of found files, i.e. the number of times that
 *         AddFile returned true.
 */
uint FileScanner::Scan(std::string_view extension, const std::string &directory, bool recursive)
{
	ScanFrame frame;
	frame.add_file = [this](Subdirectory, OpenTTDByteSpan filename, size_t basepath_length, OpenTTDByteSpan tar_filename) {
		return this->AddFile(std::string{FileView(filename)}, basepath_length, std::string{FileView(tar_filename)});
	};
	uint num = openttd_rust_file_scanner_scan_directory(frame.Scanner(), RustByteSpan(extension), RustByteSpan(directory), recursive);
	frame.Rethrow();
	return num;
}

/**
 * Open an RAII file handle if possible.
 * The canonical RAII-way is for FileHandle to open the file and throw an exception on failure, but we don't want that.
 * @param filename UTF-8 encoded filename to open.
 * @param mode Mode to open file.
 * @return FileHandle, or std::nullopt on failure.
 */
std::optional<FileHandle> FileHandle::Open(const std::string &filename, std::string_view mode)
{
	return FileHandle::Adopt(openttd_rust_file_open(RustByteSpan(filename), RustByteSpan(mode)));
}

/**
 * Create the RandomAccesFile.
 * @param filename Name of the file at the disk.
 * @param subdir   The sub directory to search this file in.
 */
RandomAccessFile::RandomAccessFile(std::string_view filename, Subdirectory subdir)
{
	switch (openttd_rust_random_access_file_open(this, RustByteSpan(filename), subdir)) {
		case 1: UserError("Cannot open file '{}'", filename);
		case 2: UserError("Cannot read file '{}'", filename);
		default: break;
	}
}
