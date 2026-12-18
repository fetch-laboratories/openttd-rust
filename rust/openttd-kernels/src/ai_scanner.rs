/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ai_scanner.cpp`: the AI scanners' lookups over their registries. The registries'
//! contract is `script_scanner`'s.

use crate::company_type::Owner;
use crate::debug::debug;
use crate::openttd::GameMode;
use crate::script_info::Info;
use crate::script_scanner::{Registry, Services, with_version};
use crate::services_assert::native_assert;

/// `AIScannerInfo::GetScriptName`: the name.
pub(crate) fn info_script_name(name: &[u8]) -> Vec<u8> {
    name.to_vec()
}

/// `AIScannerLibrary::GetScriptName`: `category.instance_name`.
pub(crate) fn library_script_name(category: &[u8], instance_name: &[u8]) -> Vec<u8> {
    let mut name = category.to_vec();
    name.push(b'.');
    name.extend_from_slice(instance_name);
    name
}

/// `AIScannerInfo::SetDummyAI`: store the new dummy AI, then destroy the one it replaces,
/// as the `unique_ptr` assignment does. Null destroys the dummy, as `~AIScannerInfo` does.
///
/// # Safety
/// `registry` is the AI info scanner's live registry and `info` the record of a shell no
/// registry holds, or null.
#[allow(unsafe_code, reason = "stores to the shell's registry")]
pub(crate) unsafe fn set_dummy_ai(registry: *mut Registry, s: &Services, info: *mut Info) {
    // SAFETY: The caller's contract; the borrow ends with the store, before the leaf.
    let old = unsafe { std::mem::replace(&mut (*registry).info_dummy, info) };
    if !old.is_null() {
        // SAFETY: The replaced dummy's record lives until its shell's deletion.
        (s.info_delete)(unsafe { (*old).shell });
    }
}

/// `AIScannerInfo::SelectRandomAI` of the AI info scanner: select a random AI from the
/// unique list; the record of the AI, or of the dummy.
#[allow(unsafe_code, reason = "reads the records the registry owns")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "`uint num_random_ais = std::ranges::distance(random_ais)` (ai_scanner.cpp)"
)]
pub(crate) fn select_random_ai(registry: &Registry) -> *mut Info {
    if crate::session::game_mode() == GameMode::GM_MENU {
        debug!(
            script,
            0, "The intro game should not use AI, loading 'dummy' AI."
        );
        return registry.info_dummy;
    }

    /* Filter for AIs suitable as Random AI. */
    let random_ais = || {
        registry
            .info_single_list
            .iter()
            // SAFETY: Each entry points at a live record the registry owns.
            .filter(|item| unsafe { (*item.info).use_as_random })
    };

    let num_random_ais = random_ais().count() as u32;
    if num_random_ais == 0 {
        debug!(script, 0, "No suitable AI found, loading 'dummy' AI.");
        return registry.info_dummy;
    }

    /* Pick a random AI */
    let pos = crate::script_object::random_next(Owner::OWNER_NONE, num_random_ais);
    let it = random_ais().nth(pos as usize);
    native_assert!(it.is_some());

    it.map_or(std::ptr::null_mut(), |item| item.info)
}

/// `AIScannerInfo::FindInfo`: check if we have an AI by name and version available in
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
        /* We want to load the latest version of this AI; so find it */
        return registry.find_unique(name);
    }

    if force_exact_match {
        /* Try to find a direct 'name.version' match */
        return registry.find_exact(&with_version(name, version));
    }

    let mut info = std::ptr::null_mut();
    let mut highest_version = -1;

    /* See if there is a compatible AI which goes by that name, with the highest
     *  version which allows loading the requested version */
    for item in &registry.info_list {
        let i = item.info;
        // SAFETY (with the reads below): Each entry points at a live record the registry
        // owns; each borrow is one field's.
        let i_version = unsafe { (*i).version };
        if crate::byte_strings::native_str_equals_ignore_case(name, unsafe { (*i).name.as_slice() })
            && crate::ai_info::can_load_from_version(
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

/// `AIScannerLibrary::FindLibrary`: find a library in the pool.
pub(crate) fn find_library(registry: &Registry, library: &[u8], version: i32) -> *mut Info {
    /* Internally we store libraries as 'library.version' */
    let library_name = with_version(library, version);

    /* Check if the library + version exists */
    registry.find_exact(&library_name)
}
