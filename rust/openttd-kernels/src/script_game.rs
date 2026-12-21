/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Class which manipulates the game (`script/api/script_game.cpp`): the multiplayer query the
//! viewport wrappers use.

use crate::script_host::{self, Services};

/// `ScriptGame::IsMultiplayer`: is this a multiplayer game?
pub(crate) fn is_multiplayer(s: &Services) -> bool {
    (script_host::company_services(s).network_server)()
}
