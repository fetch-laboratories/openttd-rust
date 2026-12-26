/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The console commands that list, load, save and remove files (`console_cmds.cpp`).
//!
//! The file lists are game state: the game-state mutex serializes them. A borrow of one ends
//! before its command prints, and what it calls meanwhile reaches no list.

use super::help;
use crate::byte_strings::native_str_equals_ignore_case;
use crate::console::services;
use crate::console_func::iconsole_print;
use crate::console_type::{CC_DEFAULT, CC_ERROR, CC_HELP, CC_INFO};
use crate::debug::{Bytes, format};
use crate::fileio_func::{file_exists, fio_get_directory, fio_remove, valid_searchpaths};
use crate::fileio_type::{AbstractFileType, DetailedFileType, SaveLoadOperation, Subdirectory};
use crate::fios::{
    FiosItem, FiosItems, build_file_list, decoded, find_item, fios_browse_to, fios_get_current_path,
};
use crate::game_state::GameState;
use crate::openttd::SwitchMode;
use crate::saveload::SaveOrLoadResult;
use crate::services::ByteSpan;
use crate::session::set_switch_mode;
use std::collections::BTreeSet;

/// `ConsoleFileList`: file list storage for the console, for caching the last `ls` command.
struct ConsoleFileList {
    /// `FileList`: the files.
    file_list: FiosItems,
    /// The abstract file type to list.
    abstract_filetype: AbstractFileType,
    /// Whether to show directories in the file list.
    show_dirs: bool,
    /// If set, the file list is valid.
    file_list_valid: bool,
}

impl ConsoleFileList {
    /// A list that is not valid.
    const fn new(abstract_filetype: AbstractFileType, show_dirs: bool) -> GameState<Self> {
        GameState::new(Self {
            file_list: FiosItems::new(),
            abstract_filetype,
            show_dirs,
            file_list_valid: false,
        })
    }

    /// `InvalidateFileList`: declare the file storage cache as being invalid, also clears all
    /// stored files.
    fn invalidate_file_list(&mut self) {
        self.file_list.clear();
        self.file_list_valid = false;
    }

    /// `ValidateFileList`: (re-)validate the file storage cache. Only makes a change if the
    /// storage was invalid, or if `force_reload`.
    fn validate_file_list(&mut self, force_reload: bool) {
        if force_reload || !self.file_list_valid {
            build_file_list(
                &mut self.file_list,
                self.abstract_filetype,
                SaveLoadOperation::SLO_LOAD,
                self.show_dirs,
            );
            self.file_list_valid = true;
        }
    }
}

/// `_console_file_list_savegame`: file storage cache for savegames.
static CONSOLE_FILE_LIST_SAVEGAME: GameState<ConsoleFileList> =
    ConsoleFileList::new(AbstractFileType::FT_SAVEGAME, true);
/// `_console_file_list_scenario`: file storage cache for scenarios.
static CONSOLE_FILE_LIST_SCENARIO: GameState<ConsoleFileList> =
    ConsoleFileList::new(AbstractFileType::FT_SCENARIO, false);
/// `_console_file_list_heightmap`: file storage cache for heightmaps.
static CONSOLE_FILE_LIST_HEIGHTMAP: GameState<ConsoleFileList> =
    ConsoleFileList::new(AbstractFileType::FT_HEIGHTMAP, false);

/// Use a list in place; `access` prints nothing.
#[expect(unsafe_code, reason = "a borrow of the serialized list")]
fn with_list<R>(
    list: &GameState<ConsoleFileList>,
    access: impl FnOnce(&mut ConsoleFileList) -> R,
) -> R {
    // SAFETY: The module's contract; the borrow ends with `access`.
    access(unsafe { &mut *list.get() })
}

/// `SaveOrLoad(filename, SLO_SAVE, DFT_GAME_FILE, sb)`: whether it returns `SL_OK`.
pub(super) fn save_game_file(filename: &[u8], sb: Subdirectory) -> bool {
    let result = (services().save_or_load)(ByteSpan::of(filename), sb.to_underlying());
    result == SaveOrLoadResult::SL_OK.to_underlying()
}

/// `ConSave`: save the map to a file, the filename to save the map to. Returns true when help was
/// displayed or the file attempted to be saved.
pub(super) fn con_save(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Save the current game. Usage: 'save <filename>'."]);
    }

    let &[_, name] = argv else {
        return false;
    };

    let filename = format(format_args!("{}.sav", Bytes(name)));
    iconsole_print(CC_DEFAULT, b"Saving map...");

    if save_game_file(&filename, Subdirectory::SAVE_DIR) {
        iconsole_print!(CC_INFO, "Map successfully saved to '{}'.", Bytes(&filename));
    } else {
        iconsole_print(CC_ERROR, b"Saving map failed.");
    }
    true
}

/// `ConSaveConfig`: explicitly save the configuration. Returns true.
pub(super) fn con_save_config(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Saves the configuration for new games to the configuration file, typically 'openttd.cfg'.",
            "It does not save the configuration of the current game to the configuration file.",
        ]);
    }

    crate::settings::config::save_to_config();
    iconsole_print(CC_DEFAULT, b"Saved config.");
    true
}

/// What `ConLoad`, `ConLoadScenario` and `ConLoadHeightmap` do with their argument `file`: find
/// it in `list`, and if it is what the list is of, which the messages call `kind`, make it the
/// file that the main loop loads by `mode`.
fn load(argv: &[&[u8]], list: &GameState<ConsoleFileList>, mode: SwitchMode, kind: &str) -> bool {
    let &[_, file] = argv else {
        return false;
    };

    let found = with_list(list, |list| {
        list.validate_file_list(false);
        let item = find_item(&list.file_list, file)?;
        let loads = item.r#type.r#abstract == list.abstract_filetype;
        if loads {
            set_switch_mode(mode);
            (services().set_file_to_saveload)(item);
        }
        Some(loads)
    });
    match found {
        Some(true) => {}
        Some(false) => iconsole_print!(CC_ERROR, "'{}' is not a {}.", Bytes(file), kind),
        None => iconsole_print!(CC_ERROR, "'{}' cannot be found.", Bytes(file)),
    }

    true
}

/// `ConLoad`.
pub(super) fn con_load(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Load a game by name or index. Usage: 'load <file | number>'."]);
    }

    let list = &CONSOLE_FILE_LIST_SAVEGAME;
    load(argv, list, SwitchMode::SM_LOAD_GAME, "savegame")
}

/// `ConLoadScenario`.
pub(super) fn con_load_scenario(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Load a scenario by name or index. Usage: 'load_scenario <file | number>'.",
        ]);
    }

    let list = &CONSOLE_FILE_LIST_SCENARIO;
    load(argv, list, SwitchMode::SM_LOAD_GAME, "scenario")
}

/// `ConLoadHeightmap`.
pub(super) fn con_load_heightmap(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Load a heightmap by name or index. Usage: 'load_heightmap <file | number>'.",
        ]);
    }

    let list = &CONSOLE_FILE_LIST_HEIGHTMAP;
    load(argv, list, SwitchMode::SM_START_HEIGHTMAP, "heightmap")
}

/// `ConRemove`.
pub(super) fn con_remove(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Remove a savegame by name or index. Usage: 'rm <file | number>'."]);
    }

    let &[_, file] = argv else {
        return false;
    };

    /* The name of the item, if it is a savegame. */
    let found = with_list(&CONSOLE_FILE_LIST_SAVEGAME, |list| {
        list.validate_file_list(false);
        find_item(&list.file_list, file).map(|item| {
            (item.r#type.r#abstract == AbstractFileType::FT_SAVEGAME).then(|| item.name.to_vec())
        })
    });
    match found {
        Some(Some(name)) => {
            if !fio_remove(&name) {
                iconsole_print!(CC_ERROR, "Failed to delete '{}'.", Bytes(&name));
            }
        }
        Some(None) => iconsole_print!(CC_ERROR, "'{}' is not a savegame.", Bytes(file)),
        None => iconsole_print!(CC_ERROR, "'{}' could not be found.", Bytes(file)),
    }

    with_list(
        &CONSOLE_FILE_LIST_SAVEGAME,
        ConsoleFileList::invalidate_file_list,
    );
    true
}

/// Reload `list` and print each of its items by its number.
fn print_list(list: &GameState<ConsoleFileList>) {
    with_list(list, |list| list.validate_file_list(true));
    let title = |i: usize| {
        with_list(list, |list| {
            list.file_list
                .get(i)
                .map(|item: &FiosItem| decoded(&item.title))
        })
    };
    let mut i = 0;
    while let Some(title) = title(i) {
        iconsole_print!(CC_DEFAULT, "{}) {}", i, Bytes(&title));
        i += 1;
    }
}

/// `ConListFiles`: list all the files in the current dir via console.
pub(super) fn con_list_files(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "List all loadable savegames and directories in the current dir via console. Usage: 'ls | dir'.",
        ]);
    }

    print_list(&CONSOLE_FILE_LIST_SAVEGAME);
    true
}

/// `ConListScenarios`: list all the scenarios.
pub(super) fn con_list_scenarios(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["List all loadable scenarios. Usage: 'list_scenarios'."]);
    }

    print_list(&CONSOLE_FILE_LIST_SCENARIO);
    true
}

/// `ConListHeightmaps`: list all the heightmaps.
pub(super) fn con_list_heightmaps(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["List all loadable heightmaps. Usage: 'list_heightmaps'."]);
    }

    print_list(&CONSOLE_FILE_LIST_HEIGHTMAP);
    true
}

/// `ConChangeDirectory`: change the dir via console.
pub(super) fn con_change_directory(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Change the dir via console. Usage: 'cd <directory | number>'."]);
    }

    let &[_, file] = argv else {
        return false;
    };

    /* Whether the item is a directory, which is then the current one. */
    let found = with_list(&CONSOLE_FILE_LIST_SAVEGAME, |list| {
        list.validate_file_list(true);
        let item = find_item(&list.file_list, file)?;
        let directory = matches!(
            item.r#type.detailed,
            DetailedFileType::DFT_FIOS_DIR
                | DetailedFileType::DFT_FIOS_DRIVE
                | DetailedFileType::DFT_FIOS_PARENT
        );
        if directory {
            fios_browse_to(item.r#type.detailed, &item.name);
        }
        Some(directory)
    });
    match found {
        Some(true) => {}
        Some(false) => iconsole_print!(CC_ERROR, "{}: Not a directory.", Bytes(file)),
        None => iconsole_print!(CC_ERROR, "{}: No such file or directory.", Bytes(file)),
    }

    with_list(
        &CONSOLE_FILE_LIST_SAVEGAME,
        ConsoleFileList::invalidate_file_list,
    );
    true
}

/// `ConPrintWorkingDirectory`.
pub(super) fn con_print_working_directory(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Print out the current working directory. Usage: 'pwd'."]);
    }

    /* XXX - Workaround for broken file handling */
    with_list(&CONSOLE_FILE_LIST_SAVEGAME, |list| {
        list.validate_file_list(true);
        list.invalidate_file_list();
    });

    iconsole_print(CC_DEFAULT, &fios_get_current_path());
    true
}

/// `SubdirNameMap`: a directory that `list_dirs` knows.
struct SubdirNameMap {
    /// Index of subdirectory type
    subdir: Subdirectory,
    /// UI name for the directory
    name: &'static str,
    /// Whether only the default (first existing) directory for this is interesting
    default_only: bool,
}

impl SubdirNameMap {
    /// `{ subdir, name, default_only }`.
    const fn new(subdir: Subdirectory, name: &'static str, default_only: bool) -> Self {
        Self {
            subdir,
            name,
            default_only,
        }
    }
}

/// `subdir_name_map`.
const SUBDIR_NAME_MAP: [SubdirNameMap; 12] = [
    /* Game data directories */
    SubdirNameMap::new(Subdirectory::BASESET_DIR, "baseset", false),
    SubdirNameMap::new(Subdirectory::NEWGRF_DIR, "newgrf", false),
    SubdirNameMap::new(Subdirectory::AI_DIR, "ai", false),
    SubdirNameMap::new(Subdirectory::AI_LIBRARY_DIR, "ailib", false),
    SubdirNameMap::new(Subdirectory::GAME_DIR, "gs", false),
    SubdirNameMap::new(Subdirectory::GAME_LIBRARY_DIR, "gslib", false),
    SubdirNameMap::new(Subdirectory::SCENARIO_DIR, "scenario", false),
    SubdirNameMap::new(Subdirectory::HEIGHTMAP_DIR, "heightmap", false),
    /* Default save locations for user data */
    SubdirNameMap::new(Subdirectory::SAVE_DIR, "save", true),
    SubdirNameMap::new(Subdirectory::AUTOSAVE_DIR, "autosave", true),
    SubdirNameMap::new(Subdirectory::SCREENSHOT_DIR, "screenshot", true),
    SubdirNameMap::new(
        Subdirectory::SOCIAL_INTEGRATION_DIR,
        "social_integration",
        true,
    ),
];

/// `ConListDirs`.
pub(super) fn con_list_dirs(argv: &[&[u8]]) -> bool {
    let &[_, category] = argv else {
        help(&[
            "List all search paths or default directories for various categories.",
            "Usage: list_dirs <category>",
        ]);
        let cats = SUBDIR_NAME_MAP.map(|sdn| sdn.name).join(", ");
        iconsole_print!(CC_HELP, "Valid categories: {}", cats);
        return true;
    };

    let named = |sdn: &&SubdirNameMap| native_str_equals_ignore_case(category, sdn.name.as_bytes());
    let Some(sdn) = SUBDIR_NAME_MAP.iter().find(named) else {
        iconsole_print!(CC_ERROR, "Invalid category name: {}", Bytes(category));
        return false;
    };

    let mut seen_dirs = BTreeSet::new();
    let mut found = false;
    for sp in valid_searchpaths() {
        /* Get the directory */
        let path = fio_get_directory(sp, sdn.subdir);
        /* Check it hasn't already been listed */
        if !seen_dirs.insert(path.clone()) {
            continue;
        }
        /* Check if exists and mark found */
        let exists = file_exists(&path);
        found |= exists;
        /* Print */
        if !sdn.default_only || exists {
            iconsole_print!(
                if exists { CC_DEFAULT } else { CC_INFO },
                "{} {}",
                Bytes(&path),
                if exists { "[ok]" } else { "[not found]" }
            );
            if sdn.default_only {
                break;
            }
        }
    }
    if !found {
        iconsole_print!(
            CC_ERROR,
            "No directories exist for category {}",
            Bytes(category)
        );
    }
    true
}
