/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Class that handles all town related functions (`script/api/script_town.cpp`): the validity
//! query the news wrapper uses.

use crate::script_host::Services;
use crate::town_type::TownID;

/// `ScriptTown::IsValidTown`: checks whether the given town index is valid.
#[expect(
    unsafe_code,
    reason = "the road command table the shared table returns"
)]
pub(crate) fn is_valid_town(s: &Services, town_id: TownID) -> bool {
    // SAFETY: The shared table names the process-lifetime road command table.
    let road = unsafe { &*(s.command.shared.road_commands)() };
    (road.town_valid)(town_id.base())
}
