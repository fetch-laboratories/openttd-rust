/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions for building file lists for the save/load dialogs (`fios.h`, `fios.cpp`).
//!
//! The native table is bound for the process before `main`, because the command line asks what
//! kind of file it names. Everything runs at startup or under the game-state mutex.
//!
//! A C++ `FileList` holds a [`FiosItems`], which only the entries here change; the console and the
//! save/load window read its items in place, and the window keeps pointers to them while it sorts.

use crate::byte_strings::native_str_equals_ignore_case;
use crate::container_func::include;
use crate::fileio_func::scan::{FileScanner, Scan, directory_entries};
use crate::fileio_func::{
    PATHSEPCHAR, fio_find_directory, fio_fopen_file, fio_get_directory, valid_searchpaths,
};
use crate::fileio_type::{
    AbstractFileType, DetailedFileType, FiosType, SaveLoadOperation, Subdirectory,
};
use crate::game_state::{GameState, ServiceSlot, ffi_slice_mut};
use crate::industrytype::NativeVec;
use crate::landscape_type::LandscapeType;
use crate::md5::{MD5Hash, md5_of_file};
use crate::newgrf_config::{GRFConfigList, GRFListCompatibility, clear_grf_config_list};
use crate::news_func::Sink;
use crate::openttd::GameMode;
use crate::saveload::oldloader::get_old_save_game_name;
use crate::services::ByteSpan;
use crate::services_assert::{native_assert, not_reached};
use crate::session::game_mode;
use crate::stdio::{FileHandle, fs2ottd, ottd2fs};
use crate::string_func::str_natural_compare;
use crate::string_validation::str_make_valid;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::table::strings::{
    STR_JUST_RAW_STRING, STR_SAVELOAD_DIRECTORY, STR_SAVELOAD_PARENT_DIRECTORY,
};
use crate::tar_type::with_tar_filelist;
use crate::tcp_content_type::ContentInfo;
use crate::timer_game_calendar::{CalendarDate, CalendarTime, CalendarYear};
use openttd_core::string_consumer::StringConsumer;
use std::cell::OnceCell;
use std::ffi::c_void;
use std::fs::Metadata;
use std::ops::ControlFlow;
use std::sync::OnceLock;

mod system;

use system::{fios_get_drives, fios_is_hidden_file, fios_is_root};

crate::abi::service_table! {
    fn abi_service_table;
    /// What the build chose.
    "OpenTTDFiosServices" ["fios"] => pub struct Services {
        /// `PERSONAL_DIR`: the name of the personal directory.
        pub personal_dir: ByteSpan = ByteSpan::EMPTY,
        /// One when the build defines `WITH_PNG`.
        pub with_png: u8,
    }
}

crate::abi::shared_records! {
    fn abi_record;
    /// Deals with finding savegames
    #[derive(Debug, Default)]
    "FiosItem" ["fios"] => pub struct FiosItem {
        /// What the item is.
        pub r#type: FiosType => "FiosType",
        /// Milliseconds since the epoch of [`last_write_time`], 0 for an unknown time.
        pub mtime: i64,
        /// The encoded title.
        pub title: NativeVec<u8> => "RustEncodedText",
        /// The full path of a file, or the name of a directory or drive.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
    }
    /// A savegame name automatically numbered.
    #[derive(Debug)]
    "OpenTTDFiosNumberedSaveName" ["fios"] => pub struct FiosNumberedSaveName {
        /// What each name starts with.
        pub prefix: NativeVec<u8> => "RustVector<uint8_t>",
        /// The number of the last name, or -1.
        pub number: i32,
    }
    /// `LoadCheckData`: container for loading in mode `SL_LOAD_CHECK`.
    #[derive(Debug)]
    "OpenTTDLoadCheckData" ["load_check_data"] => pub struct LoadCheckData {
        /// True if the savegame could be checked by `SL_LOAD_CHECK`. (Old savegames are not
        /// checkable.)
        pub checkable: bool,
        /// Error message from loading. `INVALID_STRING_ID` if no error.
        pub error: StringID => "StringID",
        /// Data to pass to string parameters when displaying `error`.
        pub error_msg: NativeVec<u8> => "RustText",
        /// The width of the map.
        pub map_size_x: u32,
        /// The height of the map.
        pub map_size_y: u32,
        /// The calendar date.
        pub current_date: CalendarDate => "TimerGameCalendar::Date",
        /// Landscape type.
        pub landscape: LandscapeType => "LandscapeType",
        /// Starting date.
        pub starting_year: CalendarYear => "TimerGameCalendar::Year",
        /// `NewGrf` configuration from save.
        pub grfconfig: GRFConfigList => "GRFConfigList",
        /// Summary state of `NewGrfs`, whether missing files or only compatible found.
        pub grf_compatibility: GRFListCompatibility => "GRFListCompatibility",
    }
}

/// `_load_check_data`: data loaded from save during `SL_LOAD_CHECK`.
#[unsafe(export_name = "_load_check_data")]
#[expect(unsafe_code, reason = "a static C++ uses by its symbol")]
static LOAD_CHECK_DATA: GameState<LoadCheckData> = GameState::new(LoadCheckData {
    checkable: false,
    error: StringID::from_base(0),
    error_msg: NativeVec::new(),
    map_size_x: 0,
    map_size_y: 0,
    current_date: CalendarDate::from_base(0),
    landscape: LandscapeType::Temperate,
    starting_year: CalendarYear::from_base(0),
    grfconfig: NativeVec::new(),
    grf_compatibility: GRFListCompatibility::GLC_NOT_FOUND,
});

/// `_load_check_data`, for one access.
#[expect(unsafe_code, reason = "a borrow of the serialized global")]
pub(crate) fn load_check_data<R>(f: impl FnOnce(&mut LoadCheckData) -> R) -> R {
    // SAFETY: The module's contract; the borrow is local to `f`, which calls nothing that
    // reaches the global.
    f(unsafe { &mut *LOAD_CHECK_DATA.get() })
}

/// `&_load_check_data.grfconfig`, for the functions of `NewGRF` lists.
#[expect(unsafe_code, reason = "the address of the serialized global's member")]
pub(crate) fn load_check_grfconfig() -> *mut GRFConfigList {
    // SAFETY: The static is live; this takes a member's address only.
    unsafe { &raw mut (*LOAD_CHECK_DATA.get()).grfconfig }
}

/// `LoadCheckData::Clear`: reset read data.
pub(crate) fn clear_load_check_data() {
    load_check_data(|data| {
        data.checkable = false;
        data.error = StringID::INVALID_STRING_ID;
        data.error_msg = NativeVec::new();

        data.map_size_x = 256; // Default for old savegames which do not store mapsize.
        data.map_size_y = 256;
        data.current_date = CalendarTime::MIN_DATE;
        data.landscape = LandscapeType::Temperate;
        data.starting_year = CalendarYear::from_base(0);
    });

    crate::saveload::company_sl::load_check_companies_clear();

    clear_grf_config_list(load_check_grfconfig());
}

/// [`clear_load_check_data`] for its C++ callers.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_load_check_data_clear() {
    clear_load_check_data();
}

/// The items of a `FileList`: list of file information.
pub type FiosItems = NativeVec<FiosItem>;

/// Native `SortingBits`, a `DECLARE_ENUM_AS_BIT_SET`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortingBits(u8);
impl SortingBits {
    /// `SORT_ASCENDING`.
    pub const SORT_ASCENDING: Self = Self(0);
    /// `SORT_DESCENDING`.
    pub const SORT_DESCENDING: Self = Self(1);
    /// `SORT_BY_DATE`.
    pub const SORT_BY_DATE: Self = Self(0);
    /// `SORT_BY_NAME`.
    pub const SORT_BY_NAME: Self = Self(2);

    /// `(order & other) != 0`.
    const fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}
crate::base_bitset_type::impl_bitset_ops!(SortingBits; union);

static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
fn services() -> &'static Services {
    // SAFETY: The module's contract: bound before `main`, for the process.
    unsafe { SERVICES.table() }
}

/// `_savegame_sort_order`, which the save/load window reads and writes.
#[unsafe(export_name = "_savegame_sort_order")]
#[expect(unsafe_code, reason = "a static C++ uses by its symbol")]
static SAVEGAME_SORT_ORDER: GameState<SortingBits> =
    GameState::new(SortingBits::SORT_BY_DATE.union(SortingBits::SORT_DESCENDING));

/// `_savegame_sort_order`.
#[expect(unsafe_code, reason = "one read of the static")]
fn savegame_sort_order() -> SortingBits {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { *SAVEGAME_SORT_ORDER.get() }
}

/// A browser of one kind of file, by the place of its path in [`FiosPaths::paths`].
#[repr(usize)]
#[derive(Clone, Copy)]
enum Browser {
    /// `fios_save_path`.
    Savegame,
    /// `fios_scn_path`.
    Scenario,
    /// `fios_hmap_path`.
    Heightmap,
    /// `fios_town_data_path`.
    TownData,
}

/// `_fios_path` and the paths it can point at.
struct FiosPaths {
    /// The path of each browser, found when its first list is built.
    paths: [Option<Vec<u8>>; 4],
    /// The browser of the last list; `None` while `_fios_path` is null.
    current: Option<Browser>,
}

static FIOS_PATHS: GameState<FiosPaths> = GameState::new(FiosPaths {
    paths: [const { None }; 4],
    current: None,
});

/// Use `_fios_path`, `None` for null; `edit` reaches no other code of this module.
#[expect(unsafe_code, reason = "a borrow of the module's static")]
fn with_fios_path<R>(edit: impl FnOnce(Option<&mut Vec<u8>>) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends with `edit`.
    let fios = unsafe { &mut *FIOS_PATHS.get() };
    edit(
        fios.current
            .and_then(|browser| fios.paths[browser as usize].as_mut()),
    )
}

/// `*_fios_path`, which the original dereferences.
fn edit_fios_path<R>(edit: impl FnOnce(&mut Vec<u8>) -> R) -> R {
    with_fios_path(|path| edit(path.expect("a list was built before")))
}

/// Make `_fios_path` the path of `browser`, which starts at the directory of `subdir`.
#[expect(unsafe_code, reason = "borrows of the module's static")]
fn select_fios_path(browser: Browser, subdir: Subdirectory) {
    let index = browser as usize;
    // SAFETY: The module's contract; the borrow ends with the test.
    if unsafe { (&*FIOS_PATHS.get()).paths[index].is_none() } {
        let path = fio_find_directory(subdir);
        // SAFETY: As above; the borrow ends with the store.
        unsafe { (&mut *FIOS_PATHS.get()).paths[index] = Some(path) };
    }
    // SAFETY: As above.
    unsafe { (&mut *FIOS_PATHS.get()).current = Some(browser) };
}

/// `GetDecodedString` of an item's title.
pub(crate) fn decoded(title: &NativeVec<u8>) -> Vec<u8> {
    EncodedString::from_encoded(title.as_slice().to_vec()).get_decoded_string()
}

/// `GetEncodedString(id, text)`, as an item holds it.
fn encoded(id: StringID, text: &[u8]) -> NativeVec<u8> {
    let title = get_encoded_string(id, &[StringParameterData::String(text)]);
    NativeVec::from_vec(title.as_bytes().to_vec())
}

/// `std::sort` of the items by `FiosItem::operator<` with `_savegame_sort_order` at `order`. The
/// items change places within their memory.
fn sort_items(items: &mut [FiosItem], order: SortingBits) {
    // Each title is decoded at most once; decoding it again gives the same text.
    let titles = vec![OnceCell::new(); items.len()];
    let title = |index: usize| titles[index].get_or_init(|| decoded(&items[index].title));
    // For ascending order: returns true if da < db. Vice versa for descending order.
    let less = |&da: &usize, &db: &usize| {
        let (this, other) = (items[da].mtime, items[db].mtime);
        let r = if !order.has(SortingBits::SORT_BY_NAME) && this != other {
            this.cmp(&other)
        } else {
            str_natural_compare(title(da), title(db), false).cmp(&0)
        };
        if order.has(SortingBits::SORT_DESCENDING) {
            r.is_gt()
        } else {
            r.is_lt()
        }
    };
    let mut sorted: Vec<usize> = (0..items.len()).collect();
    crate::std_sort::sort(&mut sorted, less);

    let mut old: Vec<_> = items.iter_mut().map(std::mem::take).collect();
    for (item, index) in items.iter_mut().zip(sorted) {
        *item = std::mem::take(&mut old[index]);
    }
}

/// `FileList::BuildFileList`: construct a file list with the given kind of files, for the stated
/// purpose. `abstract_filetype` is the kind of files to collect, `fop` the purpose of the
/// collection, either `SLO_LOAD` or `SLO_SAVE`, and `show_dirs` whether to show directories.
pub(crate) fn build_file_list(
    file_list: &mut FiosItems,
    abstract_filetype: AbstractFileType,
    fop: SaveLoadOperation,
    show_dirs: bool,
) {
    file_list.clear();

    native_assert!(fop == SaveLoadOperation::SLO_LOAD || fop == SaveLoadOperation::SLO_SAVE);
    match abstract_filetype {
        AbstractFileType::FT_NONE => {}
        AbstractFileType::FT_SAVEGAME => fios_get_savegame_list(fop, show_dirs, file_list),
        AbstractFileType::FT_SCENARIO => fios_get_scenario_list(fop, show_dirs, file_list),
        AbstractFileType::FT_HEIGHTMAP => fios_get_heightmap_list(fop, show_dirs, file_list),
        AbstractFileType::FT_TOWN_DATA => fios_get_town_data_list(fop, show_dirs, file_list),
        _ => not_reached(),
    }
}

/// `FileList::FindItem`: find file information of a file by its name from the file list. `file`
/// can be the actual name or a numbered entry into the filename list. Returns the information on
/// the file, or `None` if the file is not available.
pub(crate) fn find_item<'a>(file_list: &'a [FiosItem], file: &[u8]) -> Option<&'a FiosItem> {
    let named = |file: &[u8]| {
        file_list
            .iter()
            .find(|item| file == item.name.as_slice() || file == decoded(&item.title))
    };
    if let Some(item) = named(file) {
        return Some(item);
    }

    // If no name matches, try to parse it as number
    let mut consumer = StringConsumer::new(file);
    let number = consumer.try_read_integer_base::<i32>(10);
    if let Some(number) = number
        && !consumer.any_bytes_left()
        && let Some(item) = usize::try_from(number)
            .ok()
            .and_then(|index| file_list.get(index))
    {
        return Some(item);
    }

    // As a last effort assume it is an OpenTTD savegame and
    // that the ".sav" part was not given.
    named(&[file, b".sav"].concat())
}

/// `FiosBrowseTo`: browse to a new path based on the type and the name of an item, starting at
/// `_fios_path`. Returns `true` when the path got changed.
pub(crate) fn fios_browse_to(detailed: DetailedFileType, name: &[u8]) -> bool {
    let is_separator = |&c: &u8| c == PATHSEPCHAR;
    match detailed {
        DetailedFileType::DFT_FIOS_DRIVE => {
            if cfg!(windows) {
                let drive = &name[..name.len().min(1)];
                edit_fios_path(|path| *path = [drive, b":", &[PATHSEPCHAR]].concat());
            }
        }

        DetailedFileType::DFT_INVALID => {}

        DetailedFileType::DFT_FIOS_PARENT => edit_fios_path(|path| {
            if let Some(s @ 1..) = path.iter().rposition(is_separator) {
                path.truncate(s); // Remove last path separator character, so we can go up one level.
            }

            if let Some(s) = path.iter().rposition(is_separator) {
                path.truncate(s + 1); // go up a directory
            }
        }),

        DetailedFileType::DFT_FIOS_DIR => edit_fios_path(|path| {
            path.extend_from_slice(name);
            path.push(PATHSEPCHAR);
        }),

        DetailedFileType::DFT_FIOS_DIRECT => edit_fios_path(|path| *path = name.to_vec()),

        _ => return false,
    }

    true
}

/// `FiosGetCurrentPath`: get the current path/working directory.
pub(crate) fn fios_get_current_path() -> Vec<u8> {
    edit_fios_path(|path| path.clone())
}

/// `FiosMakeFilename`: construct a filename from its components: the directory `path`, may be
/// `None`, the filename `name` and the filename extension `ext` (use `""` for no extension).
/// Returns the completed filename.
fn fios_make_filename(path: Option<&[u8]>, name: &[u8], mut ext: &[u8]) -> Vec<u8> {
    let path = path.unwrap_or_default();
    // Remove trailing path separator, if present
    let base_path = path.strip_suffix(&[PATHSEPCHAR]).unwrap_or(path);

    // Don't append the extension if it is already there
    let period = name.iter().rposition(|&c| c == b'.');
    if period.is_some_and(|period| native_str_equals_ignore_case(&name[period..], ext)) {
        ext = b"";
    }

    [base_path, &[PATHSEPCHAR], name, ext].concat()
}

/// `FiosMakeSavegameName`: make a save game or scenario filename from a name.
fn fios_make_savegame_name(name: &[u8]) -> Vec<u8> {
    let extension: &[u8] = if game_mode() == GameMode::GM_EDITOR {
        b".scn"
    } else {
        b".sav"
    };

    with_fios_path(|path| fios_make_filename(path.map(|path| &**path), name, extension))
}

/// `FiosMakeHeightmapName`: construct a filename for a height map. `extension` is
/// `GetCurrentScreenshotExtension()`.
fn fios_make_heightmap_name(name: &[u8], extension: &[u8]) -> Vec<u8> {
    let extension = [b".", extension].concat();
    with_fios_path(|path| fios_make_filename(path.map(|path| &**path), name, &extension))
}

/// What a `FiosGetTypeAndNameProc` finds: the type of the file, `FIOS_TYPE_INVALID` when it is not
/// of the kind, and the title of the file (if any).
type TypeAndName = (FiosType, Vec<u8>);

/// What the callbacks return for a file of another kind.
const INVALID: TypeAndName = (FiosType::FIOS_TYPE_INVALID, Vec::new());

/// `FiosFileScanner`: scanner to scan for a particular type of FIOS file.
struct FiosFileScanner<'a, P> {
    /// The kind of file we are looking for.
    fop: SaveLoadOperation,
    /// Callback to check whether the file may be added
    callback_proc: P,
    /// Destination of the found files.
    file_list: &'a mut FiosItems,
}

impl<P> FileScanner for FiosFileScanner<'_, P>
where
    P: Fn(SaveLoadOperation, &[u8], &[u8]) -> TypeAndName,
{
    /// Try to add a fios item set with the given filename, the full path to the file to read.
    /// Returns true if the file is added.
    fn add_file(
        &mut self,
        _subdir: Subdirectory,
        filename: &[u8],
        _basepath_length: usize,
        _tar_filename: &[u8],
    ) -> ControlFlow<(), bool> {
        let Some(sep) = filename.iter().rposition(|&c| c == b'.') else {
            return ControlFlow::Continue(false);
        };
        let ext = &filename[sep..];

        let (r#type, title) = (self.callback_proc)(self.fop, filename, ext);
        if r#type == FiosType::FIOS_TYPE_INVALID {
            return ControlFlow::Continue(false);
        }

        if self
            .file_list
            .iter()
            .any(|fios| filename == fios.name.as_slice())
        {
            return ControlFlow::Continue(false);
        }

        let mtime = std::fs::metadata(ottd2fs(filename))
            .ok()
            .and_then(|metadata| last_write_time(&metadata))
            .unwrap_or(0);

        // If the file doesn't have a title, use its filename
        let title = if title.is_empty() {
            let ps = filename.iter().rposition(|&c| c == PATHSEPCHAR);
            &filename[ps.map_or(0, |ps| ps + 1)..]
        } else {
            &title
        };

        self.file_list.push(FiosItem {
            r#type,
            mtime,
            title: encoded(STR_JUST_RAW_STRING, &str_make_valid(title)),
            name: NativeVec::from_vec(filename.to_vec()),
        });
        ControlFlow::Continue(true)
    }
}

/// `std::filesystem::last_write_time`, in whole milliseconds since the epoch of the C++ library's
/// `file_clock`, as `duration_cast` truncates them. The epoch decides whether 0, an unknown time,
/// is older or newer than the time of a file. `None` for a time that library cannot hold.
///
/// The epoch of libstdc++ is 2174-01-01 UTC, so a time is negative.
#[cfg(unix)]
fn last_write_time(metadata: &Metadata) -> Option<i64> {
    use std::os::unix::fs::MetadataExt;
    /// The epoch in seconds since 1970.
    const EPOCH: i64 = 6_437_664_000;
    const NANOSECONDS: i64 = 1_000_000_000;

    if metadata.mtime() > i64::MAX / NANOSECONDS {
        return None;
    }
    let nanoseconds = (metadata.mtime() - EPOCH)
        .wrapping_mul(NANOSECONDS)
        .wrapping_add(metadata.mtime_nsec());
    Some(nanoseconds / 1_000_000)
}

/// As above; the epoch of Microsoft's library is that of the file system, 1601-01-01 UTC.
#[cfg(windows)]
fn last_write_time(metadata: &Metadata) -> Option<i64> {
    use std::os::windows::fs::MetadataExt;
    // The time is in units of 100 ns.
    let time = i64::try_from(metadata.last_write_time()).ok()?;
    Some(time / 10_000)
}

/// `FiosGetFileList`: fill the list of the files in a directory, according to some arbitrary rule.
/// `fop` is the purpose of collecting the list, `show_dirs` whether to list directories,
/// `callback_proc` the function that is called where you need to do the filtering, `subdir` the
/// directory from where to start (global) searching and `file_list` the destination of the found
/// files.
fn fios_get_file_list(
    fop: SaveLoadOperation,
    show_dirs: bool,
    callback_proc: impl Fn(SaveLoadOperation, &[u8], &[u8]) -> TypeAndName,
    subdir: Subdirectory,
    file_list: &mut FiosItems,
) {
    let mut sort_start = 0;

    file_list.clear();

    native_assert!(with_fios_path(|path| path.is_some()));
    let fios_path = edit_fios_path(|path| path.clone());

    if show_dirs {
        // A parent directory link exists if we are not in the root directory
        if !fios_is_root(&fios_path) {
            file_list.push(FiosItem {
                r#type: FiosType::FIOS_TYPE_PARENT,
                mtime: 0,
                title: encoded(STR_SAVELOAD_PARENT_DIRECTORY, b".."),
                name: NativeVec::from_vec(b"..".to_vec()),
            });
            sort_start = file_list.len();
        }

        // Show subdirectories
        directory_entries(
            &ottd2fs(&fios_path),
            |_| {},
            |path, file_type| {
                if !file_type.is_dir() {
                    return Ok(());
                }
                let name = fs2ottd(path.file_name().unwrap_or_default());
                if fios_is_hidden_file(path)
                    && !ByteSpan::of(&name).same_bytes(services().personal_dir)
                {
                    return Ok(());
                }

                file_list.push(FiosItem {
                    r#type: FiosType::FIOS_TYPE_DIR,
                    mtime: 0,
                    title: encoded(STR_SAVELOAD_DIRECTORY, &[&*name, &[PATHSEPCHAR]].concat()),
                    name: NativeVec::from_vec(name),
                });
                Ok(())
            },
        )
        .unwrap_or_else(|end| end.terminate());

        // Sort the subdirs always by name, ascending
        sort_items(
            &mut file_list[sort_start..],
            SortingBits::SORT_BY_NAME | SortingBits::SORT_ASCENDING,
        );
    }

    // This is where to start sorting for the filenames
    sort_start = file_list.len();

    // Show files
    let mut scanner = FiosFileScanner {
        fop,
        callback_proc,
        file_list,
    };
    let mut scan = Scan {
        scanner: &mut scanner,
        extension: b"",
    };
    if subdir == Subdirectory::NO_DIRECTORY {
        scan.scan_directory(&fios_path, false)
    } else {
        scan.scan(subdir, true, true)
    }
    .unwrap_or_else(|end| end.terminate());

    sort_items(&mut file_list[sort_start..], savegame_sort_order());

    // Show drives
    fios_get_drives(file_list);
}

/// `GetFileTitle`: get the title of a file, which (if exists) is stored in a file named the same as
/// the data file but with '.title' added to it. `file` is the filename to get the title for and
/// `subdir` the sub directory to search in.
fn get_file_title(file: &[u8], subdir: Subdirectory) -> Vec<u8> {
    let filename = [file, b".title"].concat();
    let Some(mut f) = fio_fopen_file(&filename, b"r", subdir, None) else {
        return Vec::new();
    };

    let mut title = [0; 80];
    let read = f.read(&mut title);

    native_assert!(read <= title.len());
    str_make_valid(&title[..read])
}

/// `FiosGetSavegameListCallback`: callback for [`fios_get_file_list`]. It tells if a file is a
/// savegame or not. `fop` is the purpose of collecting the list, `file` the name of the file to
/// check and `ext` the extension inside `file`.
fn fios_get_savegame_list_callback(fop: SaveLoadOperation, file: &[u8], ext: &[u8]) -> TypeAndName {
    // Show savegame files
    // .SAV OpenTTD saved game
    // .SS1 Transport Tycoon Deluxe preset game
    // .SV1 Transport Tycoon Deluxe (Patch) saved game
    // .SV2 Transport Tycoon Deluxe (Patch) saved 2-player game

    if native_str_equals_ignore_case(ext, b".sav") {
        let title = get_file_title(file, Subdirectory::SAVE_DIR);
        return (FiosType::FIOS_TYPE_FILE, title);
    }

    if fop == SaveLoadOperation::SLO_LOAD
        && (native_str_equals_ignore_case(ext, b".ss1")
            || native_str_equals_ignore_case(ext, b".sv1")
            || native_str_equals_ignore_case(ext, b".sv2"))
    {
        return (FiosType::FIOS_TYPE_OLDFILE, get_old_save_game_name(file));
    }

    INVALID
}

/// `FiosGetSavegameList`: get a list of savegames.
fn fios_get_savegame_list(fop: SaveLoadOperation, show_dirs: bool, file_list: &mut FiosItems) {
    select_fios_path(Browser::Savegame, Subdirectory::SAVE_DIR);

    let callback = fios_get_savegame_list_callback;
    fios_get_file_list(
        fop,
        show_dirs,
        callback,
        Subdirectory::NO_DIRECTORY,
        file_list,
    );
}

/// `FiosGetScenarioListCallback`: as [`fios_get_savegame_list_callback`], for scenarios.
fn fios_get_scenario_list_callback(fop: SaveLoadOperation, file: &[u8], ext: &[u8]) -> TypeAndName {
    // Show scenario files
    // .SCN OpenTTD style scenario file
    // .SV0 Transport Tycoon Deluxe (Patch) scenario
    // .SS0 Transport Tycoon Deluxe preset scenario
    if native_str_equals_ignore_case(ext, b".scn") {
        let title = get_file_title(file, Subdirectory::SCENARIO_DIR);
        return (FiosType::FIOS_TYPE_SCENARIO, title);
    }

    if fop == SaveLoadOperation::SLO_LOAD
        && (native_str_equals_ignore_case(ext, b".sv0")
            || native_str_equals_ignore_case(ext, b".ss0"))
    {
        let name = get_old_save_game_name(file);
        return (FiosType::FIOS_TYPE_OLD_SCENARIO, name);
    }

    INVALID
}

/// `subdir` when `_fios_path` is the first directory of it, else `NO_DIRECTORY`.
fn subdir_at_base_path(subdir: Subdirectory) -> Subdirectory {
    let base_path = fio_find_directory(subdir);
    if edit_fios_path(|path| base_path == *path) {
        subdir
    } else {
        Subdirectory::NO_DIRECTORY
    }
}

/// `FiosGetScenarioList`: get a list of scenarios.
fn fios_get_scenario_list(fop: SaveLoadOperation, show_dirs: bool, file_list: &mut FiosItems) {
    // Copy the default path on first run or on 'New Game'
    select_fios_path(Browser::Scenario, Subdirectory::SCENARIO_DIR);

    let subdir = if fop == SaveLoadOperation::SLO_LOAD {
        subdir_at_base_path(Subdirectory::SCENARIO_DIR)
    } else {
        Subdirectory::NO_DIRECTORY
    };
    let callback = fios_get_scenario_list_callback;
    fios_get_file_list(fop, show_dirs, callback, subdir, file_list);
}

/// `FiosGetHeightmapListCallback`: as [`fios_get_savegame_list_callback`], for heightmaps.
fn fios_get_heightmap_list_callback(
    _fop: SaveLoadOperation,
    file: &[u8],
    ext: &[u8],
) -> TypeAndName {
    // Show heightmap files
    // .PNG PNG Based heightmap files
    // .BMP BMP Based heightmap files

    let r#type = if services().with_png != 0 && native_str_equals_ignore_case(ext, b".png") {
        FiosType::FIOS_TYPE_PNG
    } else if native_str_equals_ignore_case(ext, b".bmp") {
        FiosType::FIOS_TYPE_BMP
    } else {
        return INVALID;
    };

    let tar_filename = with_tar_filelist(Subdirectory::SCENARIO_DIR, |list| {
        list.get(file).map(|entry| entry.tar_filename.clone())
    });
    if let Some(tar_filename) = tar_filename {
        // If the file is in a tar and that tar is not in a heightmap
        // directory we are for sure not supposed to see it.
        // Examples of this are pngs part of documentation within
        // collections of NewGRFs or 32 bpp graphics replacement PNGs.
        let matches = valid_searchpaths().any(|sp| {
            let buf = fio_get_directory(sp, Subdirectory::HEIGHTMAP_DIR);
            tar_filename.starts_with(&buf)
        });

        if !matches {
            return INVALID;
        }
    }

    (r#type, get_file_title(file, Subdirectory::HEIGHTMAP_DIR))
}

/// `FiosGetHeightmapList`: get a list of heightmaps.
fn fios_get_heightmap_list(fop: SaveLoadOperation, show_dirs: bool, file_list: &mut FiosItems) {
    select_fios_path(Browser::Heightmap, Subdirectory::HEIGHTMAP_DIR);

    let subdir = subdir_at_base_path(Subdirectory::HEIGHTMAP_DIR);
    let callback = fios_get_heightmap_list_callback;
    fios_get_file_list(fop, show_dirs, callback, subdir, file_list);
}

/// `FiosGetTownDataListCallback`: as [`fios_get_savegame_list_callback`], for town data in a JSON
/// file.
fn fios_get_town_data_list_callback(
    fop: SaveLoadOperation,
    file: &[u8],
    ext: &[u8],
) -> TypeAndName {
    if fop == SaveLoadOperation::SLO_LOAD && native_str_equals_ignore_case(ext, b".json") {
        let title = get_file_title(file, Subdirectory::SAVE_DIR);
        return (FiosType::FIOS_TYPE_JSON, title);
    }

    INVALID
}

/// `FiosGetTownDataList`: get a list of town data files.
fn fios_get_town_data_list(fop: SaveLoadOperation, show_dirs: bool, file_list: &mut FiosItems) {
    select_fios_path(Browser::TownData, Subdirectory::HEIGHTMAP_DIR);

    let subdir = subdir_at_base_path(Subdirectory::HEIGHTMAP_DIR);
    let callback = fios_get_town_data_list_callback;
    fios_get_file_list(fop, show_dirs, callback, subdir, file_list);
}

/// `ScenarioIdentifier`: basic data to distinguish a scenario. Used in the server list window
#[derive(Clone)]
struct ScenarioIdentifier {
    /// ID for the scenario (generated by content).
    scenid: u32,
    /// MD5 checksum of file.
    md5sum: MD5Hash,
    /// filename of the file.
    filename: Vec<u8>,
}

impl PartialEq for ScenarioIdentifier {
    fn eq(&self, other: &Self) -> bool {
        self.scenid == other.scenid && self.md5sum == other.md5sum
    }
}

/// `ScenarioScanner`: scanner to find the unique IDs of scenarios
struct ScenarioScanner {
    /// The scenarios found, of this scan and the ones before it.
    scenarios: Vec<ScenarioIdentifier>,
    /// Whether we've already scanned
    scanned: bool,
}

/// `_scanner`: scanner for scenarios
static SCANNER: GameState<ScenarioScanner> = GameState::new(ScenarioScanner {
    scenarios: Vec::new(),
    scanned: false,
});

/// `fscanf(f, "%u", &value)`: `None` unless it stores one value. The conversion skips white space,
/// takes a sign and reads 64 bits, all of them set for a larger number of either sign; the
/// original's variable keeps the low 32.
#[expect(
    clippy::cast_possible_truncation,
    reason = "fscanf stores the low 32 bits of the number"
)]
fn scan_unsigned(f: &mut FileHandle) -> Option<u32> {
    let mut next = || {
        let mut c = [0];
        (f.read(&mut c) == 1).then_some(c[0])
    };

    let mut c = next();
    while c.is_some_and(|c| matches!(c, b' ' | b'\t'..=b'\r')) {
        c = next();
    }
    let negative = c == Some(b'-');
    if negative || c == Some(b'+') {
        c = next();
    }

    let mut number: Option<u64> = None;
    let mut overflow = false;
    while let Some(digit) = c.filter(u8::is_ascii_digit) {
        let larger = number
            .unwrap_or(0)
            .checked_mul(10)
            .and_then(|number| number.checked_add(u64::from(digit - b'0')));
        overflow |= larger.is_none();
        number = larger.or(Some(u64::MAX));
        c = next();
    }
    number.map(|number| match (overflow, negative) {
        (true, _) => u32::MAX,
        (false, true) => number.wrapping_neg() as u32,
        (false, false) => number as u32,
    })
}

impl FileScanner for ScenarioScanner {
    fn add_file(
        &mut self,
        _subdir: Subdirectory,
        filename: &[u8],
        _basepath_length: usize,
        _tar_filename: &[u8],
    ) -> ControlFlow<(), bool> {
        let scenario_dir = Subdirectory::SCENARIO_DIR;
        let Some(scenid) = fio_fopen_file(filename, b"r", scenario_dir, None)
            .and_then(|mut f| scan_unsigned(&mut f))
        else {
            return ControlFlow::Continue(false);
        };

        // open the scenario file, but first get the name.
        // This is safe as we check on extension which
        // must always exist.
        let name = filename
            .iter()
            .rposition(|&c| c == b'.')
            .map_or(filename, |period| &filename[..period]);
        let mut size = 0;
        let Some(mut f) = fio_fopen_file(name, b"rb", scenario_dir, Some(&mut size)) else {
            return ControlFlow::Continue(false);
        };

        // calculate md5sum
        let id = ScenarioIdentifier {
            scenid,
            md5sum: md5_of_file(&mut f, size),
            filename: filename.to_vec(),
        };

        include(&mut self.scenarios, &id);
        ControlFlow::Continue(true)
    }
}

/// `ScenarioScanner::Scan`: scan, but only if it's needed. `rescan` is whether to force scanning
/// even when it's not necessary.
#[expect(unsafe_code, reason = "a borrow of the module's static")]
fn scan_scenarios(rescan: bool) {
    // SAFETY: The module's contract; the scan reaches files, the lists of the tars and the debug
    // output, none of which reads the scenarios.
    let scanner = unsafe { &mut *SCANNER.get() };
    if scanner.scanned && !rescan {
        return;
    }

    Scan {
        scanner,
        extension: b".id",
    }
    .scan(Subdirectory::SCENARIO_DIR, true, true)
    .unwrap_or_else(|end| end.terminate());
    // SAFETY: As above.
    unsafe { (&mut *SCANNER.get()).scanned = true };
}

/// `FindScenario`: find a given scenario based on its unique ID. `ci` is the content info to
/// compare it to and `md5sum` whether to look at the md5sum or the id. Returns the filename of the
/// file, which the scanner keeps for the process, else `None`.
#[expect(unsafe_code, reason = "a borrow of the module's static")]
fn find_scenario(ci: &ContentInfo, md5sum: bool) -> Option<ByteSpan> {
    scan_scenarios(false);

    // SAFETY: The module's contract; the borrow ends with the search.
    let scenarios = unsafe { &(&*SCANNER.get()).scenarios };
    scenarios
        .iter()
        .find(|id| {
            if md5sum {
                id.md5sum == ci.md5sum
            } else {
                id.scenid == ci.unique_id
            }
        })
        .map(|id| ByteSpan::of(&id.filename))
}

/// `HasScenario`: check whether we've got a given scenario based on its unique ID, as
/// [`find_scenario`] finds it.
pub(crate) fn has_scenario(ci: &ContentInfo, md5sum: bool) -> bool {
    find_scenario(ci, md5sum).is_some()
}

impl FiosNumberedSaveName {
    /// Constructs `FiosNumberedSaveName`. Initial number is the most recent save, or -1 if not
    /// found. `prefix` is the prefix to use to generate a filename.
    fn new(prefix: &[u8]) -> Self {
        static AUTOSAVE_PATH: OnceLock<Vec<u8>> = OnceLock::new();

        let autosave_path =
            AUTOSAVE_PATH.get_or_init(|| fio_find_directory(Subdirectory::AUTOSAVE_DIR));
        Self::in_directory(autosave_path, prefix)
    }

    /// [`FiosNumberedSaveName::new`] once `_autosave_path` is found.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the low 32 bits hold std::from_chars's int"
    )]
    fn in_directory(autosave_path: &[u8], prefix: &[u8]) -> Self {
        // Prefix to check in the callback.
        let full_prefix = [autosave_path, prefix].concat();

        // Callback for FiosFileScanner.
        let proc = |_: SaveLoadOperation, file: &[u8], ext: &[u8]| {
            if native_str_equals_ignore_case(ext, b".sav") && file.starts_with(&full_prefix) {
                (FiosType::FIOS_TYPE_FILE, Vec::new())
            } else {
                INVALID
            }
        };

        // Get the save list.
        let mut list = FiosItems::new();
        let mut scanner = FiosFileScanner {
            fop: SaveLoadOperation::SLO_SAVE,
            callback_proc: proc,
            file_list: &mut list,
        };
        Scan {
            scanner: &mut scanner,
            extension: b".sav",
        }
        .scan_directory(autosave_path, false)
        .unwrap_or_else(|end| end.terminate());

        // Find the number for the most recent save, if any.
        sort_items(
            &mut list,
            SortingBits::SORT_BY_DATE | SortingBits::SORT_DESCENDING,
        );
        let number = list.first().and_then(|newest| {
            let name = decoded(&newest.title);
            let digits = name.get(prefix.len()..).unwrap_or_default();
            let result = openttd_core::integer::parse(digits, 10, 32, true, false);
            (result.length != 0).then_some(result.value_bits as u32)
        });

        Self {
            prefix: NativeVec::from_vec(prefix.to_vec()),
            number: number.map_or(-1, u32::cast_signed),
        }
    }

    /// `Filename`: generate a savegame name and number according to
    /// `_settings_client.gui.max_num_autosaves`. Returns a filename in format
    /// `"<prefix><number>.sav"`.
    pub(crate) fn filename(&mut self, max_num_autosaves: u8) -> Vec<u8> {
        self.number = self.number.wrapping_add(1);
        if self.number >= i32::from(max_num_autosaves) {
            self.number = 0;
        }
        [&*self.prefix, self.number.to_string().as_bytes(), b".sav"].concat()
    }

    /// `Extension`: generate an extension for a savegame name. Returns an extension in format
    /// `"-<prefix>.sav"`.
    pub(crate) fn extension(&self) -> Vec<u8> {
        [b"-", &*self.prefix, b".sav"].concat()
    }
}

/* Exports for the C++ facades of fios.h. */

/// Bind the native table during static initialization.
///
/// # Safety
/// `services` lives for the process.
#[expect(
    unsafe_code,
    reason = "the binding export and its process-lifetime pointer contract"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_fios_bind(services: *const Services) {
    // The caller's contract: the table lives for the process.
    SERVICES.exchange(services);
}

/// `FileList::BuildFileList`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_file_list_build(
    file_list: &mut FiosItems,
    abstract_filetype: AbstractFileType,
    fop: SaveLoadOperation,
    show_dirs: bool,
) {
    build_file_list(file_list, abstract_filetype, fop, show_dirs);
}

/// `FileList::clear`, and its destructor.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_file_list_clear(file_list: &mut FiosItems) {
    *file_list = FiosItems::new();
}

/// `FiosGetDiskFreeSpace`: whether the system says how many bytes are free, which then are in
/// `free_space`.
///
/// # Safety
/// `path` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_fios_get_disk_free_space(
    path: ByteSpan,
    free_space: &mut u64,
) -> u8 {
    // SAFETY: This function's contract.
    let found = system::fios_get_disk_free_space(unsafe { path.bytes() });
    *free_space = found.unwrap_or_default();
    found.is_some().into()
}

/// `std::sort` of `count` items of a list, in the order of `_savegame_sort_order`.
///
/// # Safety
/// `items` names `count` live items of a list that nothing else uses during the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live items")]
pub unsafe extern "C" fn openttd_rust_fios_sort(items: *mut FiosItem, count: usize) {
    // SAFETY: This function's contract.
    sort_items(
        unsafe { ffi_slice_mut(items, count) },
        savegame_sort_order(),
    );
}

/// `FiosBrowseTo` for the type and the name of an item.
///
/// # Safety
/// `name` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_fios_browse_to(
    detailed: DetailedFileType,
    name: ByteSpan,
) -> u8 {
    // SAFETY: This function's contract.
    u8::from(fios_browse_to(detailed, unsafe { name.bytes() }))
}

/// `FiosGetCurrentPath`: get the current path/working directory. The bytes live until the next
/// change of the path.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_fios_get_current_path() -> ByteSpan {
    edit_fios_path(|path| ByteSpan::of(path))
}

/// `FiosMakeSavegameName`.
///
/// # Safety
/// `name` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_fios_make_savegame_name(
    name: ByteSpan,
    sink: Sink,
    target: *mut c_void,
) {
    // SAFETY: This function's contract.
    let filename = fios_make_savegame_name(unsafe { name.bytes() });
    sink(target, filename.as_ptr(), filename.len());
}

/// `FiosMakeHeightmapName` with `GetCurrentScreenshotExtension()`.
///
/// # Safety
/// `name` and `extension` view live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_fios_make_heightmap_name(
    name: ByteSpan,
    extension: ByteSpan,
    sink: Sink,
    target: *mut c_void,
) {
    // SAFETY: This function's contract.
    let filename = unsafe { fios_make_heightmap_name(name.bytes(), extension.bytes()) };
    sink(target, filename.as_ptr(), filename.len());
}

/// Declare the export of a callback: the type goes to `type` and the title to `sink`.
macro_rules! callback_export {
    ($name:ident, $callback:ident) => {
        #[doc = concat!("[`", stringify!($callback), "`]: the type goes to `type`, the title to `sink`.")]
        ///
        /// # Safety
        /// `file` and `ext` view live bytes.
        #[unsafe(no_mangle)]
        #[expect(unsafe_code, reason = "export over the caller's live bytes")]
        pub unsafe extern "C" fn $name(
            fop: SaveLoadOperation,
            file: ByteSpan,
            ext: ByteSpan,
            r#type: &mut FiosType,
            sink: Sink,
            target: *mut c_void,
        ) {
            // SAFETY: This function's contract.
            let (found, title) = unsafe { $callback(fop, file.bytes(), ext.bytes()) };
            *r#type = found;
            sink(target, title.as_ptr(), title.len());
        }
    };
}
callback_export!(
    openttd_rust_fios_get_savegame_list_callback,
    fios_get_savegame_list_callback
);
callback_export!(
    openttd_rust_fios_get_scenario_list_callback,
    fios_get_scenario_list_callback
);
callback_export!(
    openttd_rust_fios_get_heightmap_list_callback,
    fios_get_heightmap_list_callback
);

/// `ScanScenarios`: force a (re)scan of the scenarios.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_scan_scenarios() {
    scan_scenarios(true);
}

/// `FindScenario`: the filename, which lives for the process, or a null span for `std::nullopt`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_find_scenario(ci: &ContentInfo, md5sum: bool) -> ByteSpan {
    find_scenario(ci, md5sum).unwrap_or(ByteSpan::EMPTY)
}

/// [`FiosNumberedSaveName::new`], for the record the constructor fills.
///
/// # Safety
/// `prefix` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_fios_numbered_save_name_init(
    save_name: &mut FiosNumberedSaveName,
    prefix: ByteSpan,
) {
    // SAFETY: This function's contract.
    *save_name = FiosNumberedSaveName::new(unsafe { prefix.bytes() });
}

/// The destructor of a `FiosNumberedSaveName`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_fios_numbered_save_name_free(save_name: &mut FiosNumberedSaveName) {
    save_name.prefix = NativeVec::new();
}

/// [`FiosNumberedSaveName::filename`].
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_fios_numbered_save_name_filename(
    save_name: &mut FiosNumberedSaveName,
    max_num_autosaves: u8,
    sink: Sink,
    target: *mut c_void,
) {
    let filename = save_name.filename(max_num_autosaves);
    sink(target, filename.as_ptr(), filename.len());
}

/// [`FiosNumberedSaveName::extension`].
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_fios_numbered_save_name_extension(
    save_name: &FiosNumberedSaveName,
    sink: Sink,
    target: *mut c_void,
) {
    let extension = save_name.extension();
    sink(target, extension.as_ptr(), extension.len());
}

#[cfg(test)]
mod tests;
