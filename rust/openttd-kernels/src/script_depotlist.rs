/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List all the depots (you own) (`script_depotlist.cpp`), as `script_stationlist.rs`.

use crate::base_station_base::{self, Station};
use crate::newgrf_airport;
use crate::script_companymode;
use crate::script_error::enforce_deity_or_company_mode_valid;
use crate::script_host::{self, Services};
use crate::script_list::List;
use crate::script_tile::TransportType;
use crate::station_base::AirportHangars;
use crate::tile_type::TileType;

/// `ScriptDepotList::ScriptDepotList`: create a list of the locations of the depots (and
/// hangars) of which you are the owner.
#[expect(unsafe_code, reason = "borrows a station's airport spec")]
pub(crate) fn script_depot_list(s: &Services, transport_type: TransportType, list: &mut List) {
    let shared = s.command.shared;
    if !enforce_deity_or_company_mode_valid(shared) {
        return;
    }
    let is_deity = script_companymode::is_deity();
    let owner = script_host::get_company();
    let tile_type = match transport_type {
        TransportType::TRANSPORT_ROAD => TileType::MP_ROAD,
        TransportType::TRANSPORT_RAIL => TileType::MP_RAILWAY,
        TransportType::TRANSPORT_WATER => TileType::MP_WATER,

        TransportType::TRANSPORT_AIR => {
            // Hangars are not seen as real depots by the depot code.
            for st in Station::iterate(shared) {
                if is_deity || base_station_base::owner(st) == owner {
                    let (airport, spec) = AirportHangars::of_station(st, newgrf_airport::runtime());
                    // SAFETY: A live spec, which changes only while GRFs load.
                    let spec = unsafe { &*spec };
                    for i in 0..AirportHangars::get_num_hangars(spec) {
                        list.add_item(i64::from(airport.get_hangar_tile(i, spec).base()), 0);
                    }
                }
            }
            return;
        }

        _ => return,
    };

    // Handle 'standard' depots.
    let w = script_host::world(s);
    for depot in crate::depot_base::iterate_depots() {
        let xy = depot.xy();
        if (is_deity || w.owner(xy) == owner) && w.is_tile_type(xy, tile_type) {
            list.add_item(i64::from(xy.base()), 0);
        }
    }
}

/// [`script_depot_list`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_depot_list(
    s: &Services,
    list: *mut List,
    transport_type: TransportType,
) {
    // SAFETY: The caller's contract.
    script_depot_list(s, transport_type, unsafe { &mut *list });
}
