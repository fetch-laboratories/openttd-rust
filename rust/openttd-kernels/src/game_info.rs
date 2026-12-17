/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `game_info.cpp`: the version check of `GameInfo`, over its record.

/// `GameInfo::CanLoadFromVersion`: check if we can start this script from savegame data
/// of `version`, given the record's `min_loadable_version` and version.
#[must_use]
pub(crate) fn can_load_from_version(
    min_loadable_version: i32,
    info_version: i32,
    version: i32,
) -> bool {
    if version == -1 {
        return true;
    }
    version >= min_loadable_version && version <= info_version
}
