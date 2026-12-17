/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `game_scanner.cpp`: the Game Script scanners' lookups over their registries. The registries'
//! contract is `script_scanner`'s.

use crate::script_info::Info;
use crate::script_scanner::{Registry, with_version};

/// `GameScannerInfo::GetScriptName`: the name.
pub(crate) fn info_script_name(name: &[u8]) -> Vec<u8> {
    name.to_vec()
}

/// `GameScannerLibrary::GetScriptName`: `category.instance_name`.
pub(crate) fn library_script_name(category: &[u8], instance_name: &[u8]) -> Vec<u8> {
    let mut name = category.to_vec();
    name.push(b'.');
    name.extend_from_slice(instance_name);
    name
}

/// `GameScannerInfo::FindInfo`: check if we have a game by name and version available in
/// our list. `version` -1 asks for the latest; `force_exact_match` only matches
/// `name.version`, never the latest.
#[allow(unsafe_code, reason = "reads the records the registry owns")]
pub(crate) fn find_info(
    registry: &Registry,
    name: &[u8],
    version: i32,
    force_exact_match: bool,
) -> *mut Info {
    if registry.info_list.is_empty() {
        return std::ptr::null_mut();
    }
    if name.is_empty() {
        return std::ptr::null_mut();
    }

    if version == -1 {
        /* We want to load the latest version of this Game script; so find it */
        return registry.find_unique(name);
    }

    if force_exact_match {
        /* Try to find a direct 'name.version' match */
        return registry.find_exact(&with_version(name, version));
    }

    let mut info = std::ptr::null_mut();
    let mut highest_version = -1;

    /* See if there is a compatible Game script which goes by that name, with the highest
     *  version which allows loading the requested version */
    for item in &registry.info_list {
        let i = item.info;
        // SAFETY (with the reads below): Each entry points at a live record the registry
        // owns; each borrow is one field's.
        let i_version = unsafe { (*i).version };
        if crate::byte_strings::native_str_equals_ignore_case(name, unsafe { (*i).name.as_slice() })
            && crate::game_info::can_load_from_version(
                unsafe { (*i).min_loadable_version },
                i_version,
                version,
            )
            && (highest_version == -1 || i_version > highest_version)
        {
            highest_version = i_version;
            info = i;
        }
    }

    info
}

/// `GameScannerLibrary::FindLibrary`: find a library in the pool.
pub(crate) fn find_library(registry: &Registry, library: &[u8], version: i32) -> *mut Info {
    /* Internally we store libraries as 'library.version' */
    let library_name = with_version(library, version);

    /* Check if the library + version exists */
    registry.find_exact(&library_name)
}
