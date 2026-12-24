/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Class that handles all town related functions (`script/api/script_town.cpp`): the validity
//! query the news wrapper uses.

use crate::town::record::TOWN_POOL;
use crate::town_type::TownID;

/// `ScriptTown::IsValidTown`: checks whether the given town index is valid.
pub(crate) fn is_valid_town(town_id: TownID) -> bool {
    TOWN_POOL.get_if_valid(town_id).is_some()
}
