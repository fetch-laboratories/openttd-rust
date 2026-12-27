/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `DeterminePaths` of `fileio.cpp`: the base paths, the search paths and the folders the game
//! makes. It runs at startup, alone.

use super::{
    PATHSEPCHAR, PERSONAL_DIR, VALID_SEARCHPATHS, do_scan_working_directory, fio_create_directory,
    fio_find_full_path, fio_get_directory, searchpath, set_searchpath, valid_searchpaths,
    with_pathsep, with_searchpath,
};
use crate::debug::{Bytes, debug};
use crate::fileio_type::{Searchpath, Subdirectory};
use crate::hotkeys::set_hotkeys_file;
use crate::industrytype::NativeVec;
use crate::services::ByteSpan;
use crate::settings::config::{CONFIG_FILE, FAVS_FILE, PRIVATE_FILE, SECRETS_FILE, file_name};
use crate::window::desc::set_windows_file;

crate::abi::shared_records! {
    fn abi_record;
    /// What the build gives `DeterminePaths`.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDPathSetup" ["path_setup"] => pub struct PathSetup {
        /// `PERSONAL_DIR`; null where the build has no `WITH_PERSONAL_DIR`.
        pub personal: ByteSpan => "OpenTTDByteSpan",
        /// `SHARED_DIR`; null where the build has no `WITH_SHARED_DIR`.
        pub shared: ByteSpan => "OpenTTDByteSpan",
        /// `GLOBAL_DATA_DIR`; null where the build does not define it.
        pub global_data: ByteSpan => "OpenTTDByteSpan",
    }
}

/// [`PathSetup`] with its paths borrowed.
struct Setup<'a> {
    personal_dir: Option<&'a [u8]>,
    /// The original's Windows body asks the system for the folder instead.
    #[cfg(unix)]
    shared_dir: Option<&'a [u8]>,
    /// No Windows path uses it.
    #[cfg(unix)]
    global_data_dir: Option<&'a [u8]>,
    /// `_config_file` at entry.
    config_file: Vec<u8>,
}

/// `IsValidSearchPath`: whether the given search path is a valid search path.
fn is_valid_search_path(sp: Searchpath) -> bool {
    !with_searchpath(sp, <[u8]>::is_empty)
}

/// `FillValidSearchPaths`.
#[expect(unsafe_code, reason = "a store to the static of the valid paths")]
fn fill_valid_search_paths(only_local_path: bool) {
    let mut valid = Vec::new();
    let mut seen: Vec<Vec<u8>> = Vec::new();

    for sp in Searchpath::all() {
        if sp == Searchpath::SP_WORKING_DIR && !do_scan_working_directory() {
            continue;
        }

        if only_local_path
            && !matches!(
                sp,
                // Can be influence by "-c" option.
                Searchpath::SP_WORKING_DIR
                // Most likely contains all the language files.
                | Searchpath::SP_BINARY_DIR
                // Otherwise we cannot download in-game content.
                | Searchpath::SP_AUTODOWNLOAD_DIR
            )
        {
            continue;
        }

        if is_valid_search_path(sp) {
            let path = searchpath(sp);
            if seen.contains(&path) {
                continue;
            }
            seen.push(path);
            valid.push(sp);
        }
    }

    // The working-directory is special, as it is controlled by _do_scan_working_directory. Only
    // add the search path if it isn't already in the set. To preserve the same order as the
    // enum, insert it in the front.
    let working_dir = Searchpath::SP_WORKING_DIR;
    if is_valid_search_path(working_dir) && !seen.contains(&searchpath(working_dir)) {
        valid.insert(0, working_dir);
    }

    // SAFETY: The module's contract: nothing else uses the static during startup.
    unsafe { *VALID_SEARCHPATHS.get() = NativeVec::from_vec(valid) };
}

/// The original's `DetermineBasePaths` for Unix, and what only it uses.
#[cfg(unix)]
mod unix {
    use super::super::{DO_SCAN_WORKING_DIRECTORY, PATHSEPCHAR, searchpath, set_searchpath};
    use super::{Searchpath, Setup, debug};
    use crate::error_func::terminate;
    use crate::fileio_func::{append_path_separator, error_message};
    use crate::stdio::{fs2ottd, ottd2fs};
    use crate::string_func::get_env;
    use std::ffi::CStr;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Component, Path};

    /// `PERSONAL_DIR` below the XDG directories, which hold it without its leading dot; `None`
    /// where the build has no `USE_XDG`.
    fn xdg_personal_dir<'a>(setup: &Setup<'a>) -> Option<&'a [u8]> {
        if cfg!(target_os = "macos") {
            return None;
        }
        let personal_dir = setup.personal_dir?;
        Some(personal_dir.strip_prefix(b".").unwrap_or(personal_dir))
    }

    /// The configuration folder from XDG; empty when there is no home directory, and `None`
    /// where the build has no `USE_XDG`.
    pub(super) fn config_home(setup: &Setup) -> Option<Vec<u8>> {
        let personal_dir = xdg_personal_dir(setup)?;
        let homedir = get_home_dir();
        let mut config_home = if let Some(xdg_config_home) = get_env("XDG_CONFIG_HOME") {
            [&xdg_config_home, &b"/"[..], personal_dir].concat()
        } else if !homedir.is_empty() {
            // Defaults to ~/.config
            [&homedir, &b"/.config/"[..], personal_dir].concat()
        } else {
            Vec::new()
        };
        append_path_separator(&mut config_home);
        Some(config_home)
    }

    /// `GetHomeDir`: gets the home directory of the user. May return an empty string in the
    /// unlikely scenario that the home directory cannot be found.
    #[expect(unsafe_code, reason = "reads the C library's password entry")]
    fn get_home_dir() -> Vec<u8> {
        if let Some(home_env) = get_env("HOME") {
            return home_env;
        }

        // SAFETY: Startup runs alone, so nothing replaces the library's static entry before the
        // copy below ends.
        let pw = unsafe { libc::getpwuid(libc::getuid()) };
        if pw.is_null() {
            return Vec::new();
        }
        // SAFETY: As above; the entry's directory is a C string.
        unsafe { CStr::from_ptr((*pw).pw_dir) }.to_bytes().to_vec()
    }

    /// `getcwd` into a buffer of `MAX_PATH` bytes; empty when it fails.
    #[expect(unsafe_code, reason = "the C library fills the buffer")]
    fn getcwd() -> Vec<u8> {
        let mut cwd = [0_u8; libc::PATH_MAX as usize];
        // SAFETY: The buffer is writable for its size.
        if unsafe { libc::getcwd(cwd.as_mut_ptr().cast(), cwd.len()) }.is_null() {
            return Vec::new();
        }
        let end = cwd.iter().position(|&c| c == 0);
        cwd[..end.unwrap_or(cwd.len())].to_vec()
    }

    /// `ChangeWorkingDirectoryToExecutable`: changes the working directory to the path of the
    /// given executable.
    fn change_working_directory_to_executable(exe: &[u8]) -> bool {
        let Some(pos) = exe.iter().rposition(|&c| c == PATHSEPCHAR) else {
            return false;
        };

        if std::env::set_current_dir(ottd2fs(&exe[..pos])).is_err() {
            debug!(misc, 0, "Directory with the binary does not exist?");
            return false;
        }

        true
    }

    /// `DoScanWorkingDirectory`: whether we should scan the working directory. It should not be
    /// scanned if it's the root or the home directory as in both cases a big data directory can
    /// cause huge amounts of unrelated files scanned. Furthermore there are nearly no use cases
    /// for the home/root directory to have `OpenTTD` directories.
    fn may_scan_working_directory(setup: &Setup) -> bool {
        let working_dir = searchpath(Searchpath::SP_WORKING_DIR);
        // No working directory, so nothing to do.
        if working_dir.is_empty() {
            return false;
        }

        // Working directory is root, so do nothing.
        if working_dir == [PATHSEPCHAR] {
            return false;
        }

        // No personal/home directory, so the working directory won't be that.
        let personal_dir = searchpath(Searchpath::SP_PERSONAL_DIR);
        if personal_dir.is_empty() {
            return true;
        }

        let mut tmp = working_dir;
        tmp.extend_from_slice(setup.personal_dir.unwrap_or_default());
        append_path_separator(&mut tmp);

        personal_dir != tmp
    }

    /// Store `tmp`, with a separator at its end, as the search path `personal`, and the
    /// directory for downloads in it as `autodownload`.
    fn set_personal_dirs(mut tmp: Vec<u8>, personal: Searchpath, autodownload: Searchpath) {
        append_path_separator(&mut tmp);
        set_searchpath(personal, tmp.clone());

        tmp.extend_from_slice(b"content_download");
        append_path_separator(&mut tmp);
        set_searchpath(autodownload, tmp);
    }

    /// `DetermineBasePaths`: determine the base (personal dir and game data dir) paths. `exe` is
    /// the path to the executable.
    #[expect(unsafe_code, reason = "a store to the working directory's static")]
    pub(super) fn determine_base_paths(exe: &[u8], setup: &Setup) {
        let homedir = get_home_dir();
        if let Some(personal_dir) = xdg_personal_dir(setup) {
            let personal = Searchpath::SP_PERSONAL_DIR_XDG;
            let autodownload = Searchpath::SP_AUTODOWNLOAD_PERSONAL_DIR_XDG;
            if let Some(xdg_data_home) = get_env("XDG_DATA_HOME") {
                let tmp = [&xdg_data_home, &b"/"[..], personal_dir].concat();
                set_personal_dirs(tmp, personal, autodownload);
            } else if !homedir.is_empty() {
                let tmp = [&homedir, &b"/.local/share/"[..], personal_dir].concat();
                set_personal_dirs(tmp, personal, autodownload);
            } else {
                set_searchpath(personal, Vec::new());
                set_searchpath(autodownload, Vec::new());
            }
        }

        let personal = Searchpath::SP_PERSONAL_DIR;
        let autodownload = Searchpath::SP_AUTODOWNLOAD_PERSONAL_DIR;
        match setup.personal_dir {
            None => set_searchpath(personal, Vec::new()),
            Some(personal_dir) if !homedir.is_empty() => {
                let tmp = [&homedir, &b"/"[..], personal_dir].concat();
                set_personal_dirs(tmp, personal, autodownload);
            }
            Some(_) => {
                set_searchpath(personal, Vec::new());
                set_searchpath(autodownload, Vec::new());
            }
        }

        let mut tmp = setup.shared_dir.unwrap_or_default().to_vec();
        append_path_separator(&mut tmp);
        set_searchpath(Searchpath::SP_SHARED_DIR, tmp);

        let cwd = getcwd();

        if setup.config_file.is_empty() {
            // Get the path to working directory of OpenTTD.
            let mut tmp = cwd.clone();
            append_path_separator(&mut tmp);
            set_searchpath(Searchpath::SP_WORKING_DIR, tmp);

            let scan = may_scan_working_directory(setup);
            // SAFETY: The module's contract: nothing else uses the static during startup.
            unsafe { *DO_SCAN_WORKING_DIRECTORY.get() = scan };
        } else {
            // Use the folder of the config file as working directory.
            let mut tmp = if setup.config_file.contains(&PATHSEPCHAR) {
                canonical_parent(&setup.config_file)
            } else {
                // _config_file is not in a folder, so use current directory.
                cwd.clone()
            };
            append_path_separator(&mut tmp);
            set_searchpath(Searchpath::SP_WORKING_DIR, tmp);
        }

        // Change the working directory to that one of the executable
        let mut tmp = Vec::new();
        if change_working_directory_to_executable(exe) {
            tmp = getcwd();
            append_path_separator(&mut tmp);
        }
        set_searchpath(Searchpath::SP_BINARY_DIR, tmp);

        // Go back to the current working directory.
        if !cwd.is_empty() && std::env::set_current_dir(ottd2fs(&cwd)).is_err() {
            debug!(misc, 0, "Failed to return to working directory!");
        }

        let mut tmp = setup.global_data_dir.unwrap_or_default().to_vec();
        append_path_separator(&mut tmp);
        set_searchpath(Searchpath::SP_INSTALLATION_DIR, tmp);
        set_searchpath(Searchpath::SP_APPLICATION_BUNDLE_DIR, Vec::new());
    }

    /// `weakly_canonical(name).parent_path()`. An error other than a missing file ends the
    /// program, as the exception that nothing catches does.
    fn canonical_parent(name: &[u8]) -> Vec<u8> {
        let path = ottd2fs(name);
        weakly_canonical_parent(&path).unwrap_or_else(|error| {
            terminate(&format!(
                "filesystem error: status: {} [{}]",
                error_message(&error),
                path.display()
            ))
        })
    }

    /// `exists(status(path))`, with the error `status` raises.
    fn exists(path: &Path) -> std::io::Result<bool> {
        match std::fs::metadata(path) {
            Ok(_) => Ok(true),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    /// `weakly_canonical(path).parent_path()`: the leading part of the path that exists is
    /// resolved by the system, and `.` and `..` in the rest by their text. A path of which
    /// nothing exists stays relative.
    pub(super) fn weakly_canonical_parent(path: &Path) -> std::io::Result<Vec<u8>> {
        if exists(path)? {
            let canonical = std::fs::canonicalize(path)?;
            let parent = canonical.parent().unwrap_or(&canonical);
            return Ok(fs2ottd(parent.as_os_str()));
        }

        // Find the leading elements that exist.
        let text = path.as_os_str().as_bytes();
        let mut elements: Vec<&[u8]> = Vec::new();
        if text.starts_with(b"/") {
            elements.push(b"/");
        }
        elements.extend(
            text.split(|&c| c == b'/')
                .filter(|element| !element.is_empty()),
        );
        if text.ends_with(b"/") && elements.last() != Some(&&b"/"[..]) {
            elements.push(b"");
        }
        let mut result = std::path::PathBuf::new();
        let mut missing = elements.as_slice();
        while let [element, rest @ ..] = missing {
            let tmp = result.join(std::ffi::OsStr::from_bytes(element));
            if !exists(&tmp)? {
                break;
            }
            result = tmp;
            missing = rest;
        }
        if !result.as_os_str().is_empty() {
            result = std::fs::canonicalize(&result)?;
        }

        // Append the elements that do not exist, and normalize by text.
        let absolute = result.has_root();
        let mut names: Vec<Vec<u8>> = result
            .components()
            .filter_map(|component| match component {
                Component::Normal(name) => Some(name.as_bytes().to_vec()),
                _ => None,
            })
            .collect();
        // Whether the normal form ends in a separator, after which there is no name.
        let mut trailing = false;
        for &element in missing {
            trailing = match element {
                b"" | b"." => true,
                b".." => match names.last() {
                    Some(name) if name != b".." => {
                        names.pop();
                        true
                    }
                    None if absolute => true,
                    _ => {
                        names.push(b"..".to_vec());
                        false
                    }
                },
                name => {
                    names.push(name.to_vec());
                    false
                }
            };
        }
        if names.last().is_some_and(|name| name == b"..") {
            trailing = false;
        }

        // The parent of the normal form.
        if !trailing {
            names.pop();
        }
        let mut parent = if absolute { vec![b'/'] } else { Vec::new() };
        parent.extend(names.join(&b'/'));
        Ok(parent)
    }
}

/// The original's `DetermineBasePaths` for Windows, and what only it uses.
#[cfg(windows)]
mod windows {
    use super::super::{PATHSEPCHAR, append_path_separator, set_searchpath};
    use super::{Searchpath, Setup};
    use crate::win32::{convert_from_fs, convert_to_fs, debug_last_error, from_wide, until_nul};
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::MAX_PATH;
    use windows_sys::Win32::Storage::FileSystem::GetFullPathNameW;
    use windows_sys::Win32::System::Environment::GetCurrentDirectoryW;
    use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
    use windows_sys::Win32::UI::Shell::{
        CSIDL_COMMON_DOCUMENTS, CSIDL_PERSONAL, SHGFP_TYPE_CURRENT, SHGetFolderPathW,
    };

    /// `wchar_t[MAX_PATH]`.
    type PathBuffer = [u16; MAX_PATH as usize];
    /// An empty buffer.
    const EMPTY: PathBuffer = [0; _];

    /// `SHGetFolderPath(folder)` with `personal_dir` in it, which ends in a separator.
    #[expect(unsafe_code, reason = "a system call over a local buffer")]
    fn folder_path(folder: u32, personal_dir: &[u8]) -> Option<Vec<u8>> {
        let mut path = EMPTY;
        // SAFETY: The buffer has the length that the call expects.
        let result = unsafe {
            SHGetFolderPathW(
                null_mut(),
                folder.cast_signed(),
                null_mut(),
                SHGFP_TYPE_CURRENT.cast_unsigned(),
                path.as_mut_ptr(),
            )
        };
        if result < 0 {
            return None;
        }
        let mut tmp = from_wide(until_nul(&path));
        append_path_separator(&mut tmp);
        tmp.extend_from_slice(personal_dir);
        append_path_separator(&mut tmp);
        Some(tmp)
    }

    /// `getcwd` into a buffer of `MAX_PATH` bytes; empty when the folder does not fit.
    #[expect(unsafe_code, reason = "a system call over a local buffer")]
    fn getcwd() -> Vec<u8> {
        let mut path = EMPTY;
        // SAFETY: The buffer is longer than the length given.
        unsafe { GetCurrentDirectoryW(MAX_PATH - 1, path.as_mut_ptr()) };
        let mut cwd = [0; MAX_PATH as usize];
        convert_from_fs(until_nul(&path), &mut cwd).to_vec()
    }

    /// The folder of the file `name`, with its separator, or nothing when the system refuses the
    /// name. One that is longer than a buffer is empty for the system.
    #[expect(unsafe_code, reason = "a system call over local buffers")]
    fn folder_of(name: &[u8]) -> Vec<u8> {
        let mut path = EMPTY;
        let mut full = EMPTY;
        convert_to_fs(name, &mut path);
        // SAFETY: The name is terminated, and the result has the length given.
        let length =
            unsafe { GetFullPathNameW(path.as_ptr(), MAX_PATH, full.as_mut_ptr(), null_mut()) };
        if length == 0 {
            debug_last_error("GetFullPathName");
            return Vec::new();
        }
        let mut tmp = from_wide(until_nul(&full));
        if let Some(pos) = tmp.iter().rposition(|&c| c == PATHSEPCHAR) {
            tmp.truncate(pos + 1);
        }
        tmp
    }

    /// `DetermineBasePaths`: determine the base (personal dir and game data dir) paths. `exe` is
    /// the path to the executable.
    #[expect(unsafe_code, reason = "a system call over a local buffer")]
    pub(super) fn determine_base_paths(exe: &[u8], setup: &Setup) {
        let personal = setup
            .personal_dir
            .and_then(|personal_dir| folder_path(CSIDL_PERSONAL, personal_dir));
        if let Some(mut tmp) = personal {
            set_searchpath(Searchpath::SP_PERSONAL_DIR, tmp.clone());

            tmp.extend_from_slice(b"content_download");
            append_path_separator(&mut tmp);
            set_searchpath(Searchpath::SP_AUTODOWNLOAD_PERSONAL_DIR, tmp);
        } else {
            set_searchpath(Searchpath::SP_PERSONAL_DIR, Vec::new());
        }

        let shared = setup
            .personal_dir
            .and_then(|personal_dir| folder_path(CSIDL_COMMON_DOCUMENTS, personal_dir));
        set_searchpath(Searchpath::SP_SHARED_DIR, shared.unwrap_or_default());

        let working_dir = if setup.config_file.is_empty() {
            let mut cwd = getcwd();
            append_path_separator(&mut cwd);
            cwd
        } else {
            // Use the folder of the config file as working directory.
            folder_of(&setup.config_file)
        };
        set_searchpath(Searchpath::SP_WORKING_DIR, working_dir);

        let mut path = EMPTY;
        // SAFETY: The buffer has the length given, and a null means this program.
        let length = unsafe { GetModuleFileNameW(null_mut(), path.as_mut_ptr(), MAX_PATH) };
        let binary_dir = if length == 0 {
            debug_last_error("GetModuleFileName");
            Vec::new()
        } else {
            folder_of(exe)
        };
        set_searchpath(Searchpath::SP_BINARY_DIR, binary_dir);

        set_searchpath(Searchpath::SP_INSTALLATION_DIR, Vec::new());
        set_searchpath(Searchpath::SP_APPLICATION_BUNDLE_DIR, Vec::new());
    }
}

/// Name the configuration files in `config_dir`, which ends in a separator unless it is empty;
/// `_config_file` only where it has no name yet.
#[expect(unsafe_code, reason = "stores to the configuration files' statics")]
fn set_config_files(config_dir: &[u8], without_config_file: bool) {
    for (file, name) in [
        (&CONFIG_FILE, &b"openttd.cfg"[..]),
        (&PRIVATE_FILE, b"private.cfg"),
        (&SECRETS_FILE, b"secrets.cfg"),
        (&FAVS_FILE, b"favs.cfg"),
    ] {
        if without_config_file || !std::ptr::eq(file, &raw const CONFIG_FILE) {
            // SAFETY: The module's contract: nothing else uses the static during startup.
            unsafe { *file.get() = NativeVec::from_vec([config_dir, name].concat()) };
        }
    }
    set_hotkeys_file([config_dir, b"hotkeys.cfg"].concat());
    set_windows_file([config_dir, b"windows.cfg"].concat());
}

/// `DeterminePaths`: acquire the base paths (personal dir and game data dir), fill all other
/// paths (save dir, autosave dir etc) and make the save and scenario directories. `exe` is the
/// path from the current path to the executable, and `only_local_path` whether we shouldn't
/// fill searchpaths with global folders.
#[expect(unsafe_code, reason = "a store to the personal directory's static")]
fn determine_paths(exe: &[u8], only_local_path: bool, setup: &Setup) {
    #[cfg(windows)]
    windows::determine_base_paths(exe, setup);
    #[cfg(unix)]
    unix::determine_base_paths(exe, setup);
    fill_valid_search_paths(only_local_path);

    #[cfg(unix)]
    let config_home = unix::config_home(setup);
    #[cfg(windows)]
    let config_home: Option<Vec<u8>> = None;

    for sp in valid_searchpaths() {
        if sp == Searchpath::SP_WORKING_DIR && !do_scan_working_directory() {
            continue;
        }
        debug!(misc, 3, "{} added as search path", Bytes(&searchpath(sp)));
    }

    let config_dir = if setup.config_file.is_empty() {
        let mut personal_dir = fio_find_full_path(Subdirectory::BASE_DIR, b"openttd.cfg");
        if !personal_dir.is_empty() {
            if let Some(end) = personal_dir.iter().rposition(|&c| c == PATHSEPCHAR) {
                personal_dir.truncate(end + 1);
            }
            personal_dir
        } else if let Some(config_home) = &config_home {
            // No previous configuration file found. Use the configuration folder from XDG.
            config_home.clone()
        } else {
            [
                Searchpath::SP_PERSONAL_DIR,
                Searchpath::SP_BINARY_DIR,
                Searchpath::SP_WORKING_DIR,
                Searchpath::SP_SHARED_DIR,
                Searchpath::SP_INSTALLATION_DIR,
            ]
            .into_iter()
            .find(|&sp| is_valid_search_path(sp))
            .map_or(Vec::new(), searchpath)
        }
    } else {
        searchpath(Searchpath::SP_WORKING_DIR)
    };

    debug!(misc, 1, "{} found as config directory", Bytes(&config_dir));

    set_config_files(&config_dir, setup.config_file.is_empty());
    crate::highscore::set_highscore_file([&*config_dir, b"hs.dat"].concat());

    let personal_dir = if config_home.as_ref() == Some(&config_dir) {
        // We are using the XDG configuration home for the config file, then store the rest in
        // the XDG data home folder.
        let personal_dir = searchpath(Searchpath::SP_PERSONAL_DIR_XDG);
        if only_local_path {
            // In case of XDG and we only want local paths and we detected that the user either
            // manually indicated the XDG path or didn't use "-c" option, we change the
            // working-dir to the XDG personal-dir, as this is most likely what the user is
            // expecting.
            set_searchpath(Searchpath::SP_WORKING_DIR, personal_dir.clone());
        }
        personal_dir
    } else {
        config_dir.clone()
    };
    // SAFETY: The module's contract: nothing else uses the static during startup.
    unsafe { *PERSONAL_DIR.get() = NativeVec::from_vec(personal_dir.clone()) };

    // Make the necessary folders
    fio_create_directory(&config_dir);
    if setup.personal_dir.is_some() {
        fio_create_directory(&personal_dir);
    }

    debug!(
        misc,
        1,
        "{} found as personal directory",
        Bytes(&personal_dir)
    );

    for default_subdir in [
        Subdirectory::SAVE_DIR,
        Subdirectory::AUTOSAVE_DIR,
        Subdirectory::SCENARIO_DIR,
        Subdirectory::HEIGHTMAP_DIR,
        Subdirectory::BASESET_DIR,
        Subdirectory::NEWGRF_DIR,
        Subdirectory::AI_DIR,
        Subdirectory::AI_LIBRARY_DIR,
        Subdirectory::GAME_DIR,
        Subdirectory::GAME_LIBRARY_DIR,
        Subdirectory::SCREENSHOT_DIR,
        Subdirectory::SOCIAL_INTEGRATION_DIR,
    ] {
        let mut directory = personal_dir.clone();
        directory.extend(with_pathsep(super::SUBDIRS[default_subdir.index()]));
        fio_create_directory(&directory);
    }

    // If we have network we make a directory for the autodownloading of content
    let mut autodownload_dir = personal_dir;
    autodownload_dir.extend(with_pathsep("content_download/"));
    set_searchpath(Searchpath::SP_AUTODOWNLOAD_DIR, autodownload_dir.clone());
    debug!(misc, 3, "{} added as search path", Bytes(&autodownload_dir));
    fio_create_directory(&autodownload_dir);
    fill_valid_search_paths(only_local_path);

    // Create the directory for each of the types of content
    for subdir in [
        Subdirectory::SCENARIO_DIR,
        Subdirectory::HEIGHTMAP_DIR,
        Subdirectory::BASESET_DIR,
        Subdirectory::NEWGRF_DIR,
        Subdirectory::AI_DIR,
        Subdirectory::AI_LIBRARY_DIR,
        Subdirectory::GAME_DIR,
        Subdirectory::GAME_LIBRARY_DIR,
        Subdirectory::SOCIAL_INTEGRATION_DIR,
    ] {
        fio_create_directory(&fio_get_directory(Searchpath::SP_AUTODOWNLOAD_DIR, subdir));
    }
}

/// `DeterminePaths`: acquire the base paths (personal dir and game data dir), fill all other paths
/// (save dir, autosave dir etc) and make the save and scenario directories. `exe` is the path from
/// the current path to the executable, `only_local_path` whether we shouldn't fill searchpaths with
/// global folders, and `setup` what the build gives, whose paths live for the process.
#[expect(unsafe_code, reason = "the build's own strings")]
pub(crate) fn determine_paths_of_build(exe: &[u8], only_local_path: bool, setup: &PathSetup) {
    let optional = |path: ByteSpan| {
        // SAFETY: C++ names its string constants.
        (!path.data.is_null()).then(|| unsafe { path.bytes() })
    };
    let setup = Setup {
        personal_dir: optional(setup.personal),
        #[cfg(unix)]
        shared_dir: optional(setup.shared),
        #[cfg(unix)]
        global_data_dir: optional(setup.global_data),
        config_file: file_name(&CONFIG_FILE),
    };
    determine_paths(exe, only_local_path, &setup);

    #[cfg(unix)]
    crate::dedicated::set_log_file([super::personal_dir(), b"openttd.log"].concat());
}

#[cfg(test)]
mod tests;
