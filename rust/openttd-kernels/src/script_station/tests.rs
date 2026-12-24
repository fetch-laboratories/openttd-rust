/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ScriptStation` where no scenario shows it: a cargo sum past 65,535, which no save has, and
//! the packed arguments of the station commands. Expectations are `script_station.cpp`'s and
//! `station_cmd.h`'s and `waypoint_cmd.h`'s.

use super::*;
use crate::cargo_storage::tests::{append_to, packets, station_cargo};
use crate::cargotype::CargoSpec;
use crate::script_host::test_support::with_active_host;
use crate::script_object::test_support::{COMPANY, Fixture};
use crate::script_object::{packed, planned};
use crate::station_cmd::waypoint::CmdRenameWaypoint;
use crate::station_cmd::{CmdBuildAirport, CmdRenameStation};
use crate::test_kit::{TestStations, leak};

/// The cargo of the waiting packets.
pub(crate) const CARGO: CargoType = CargoType::from_base(0);

pub(crate) const fn id(station_id: u16) -> StationID {
    StationID::from_base(station_id)
}

/// Run `body` as [`COMPANY`] over its stations 0 to 3. At station 0, 70,000 units from station 1
/// wait for station 2 in two packets, and 5 units from station 3 for any station.
#[expect(unsafe_code, reason = "fills and frees the fixture's goods entry")]
pub(crate) fn with_waiting_cargo(body: impl FnOnce(&script_host::Services)) {
    let _packets = packets();
    let fixture = Fixture::new();
    let _registry = crate::cargo_registry::TestCargoRegistry::new().spec(
        CARGO.base(),
        CargoSpec {
            bitnum: 0,
            ..CargoSpec::DEFAULT
        },
    );
    let mut stations = TestStations::new();
    let st = stations.add(id(0), |st| base_station_base::set_owner(st, COMPANY));
    for other in 1..4 {
        stations.add(id(other), |st| base_station_base::set_owner(st, COMPANY));
    }
    let shared = leak(Services {
        station_pool: leak(stations).slot(),
        ..*fixture.shared
    });
    let s = script_host::Services {
        command: leak(crate::services::CommandServices {
            shared,
            ..crate::test_tables::COMMANDS
        }),
    };

    let goods = base_station_base::goods(st, CARGO);
    let list = GoodsEntry::get_or_create_cargo(goods).cast();
    // SAFETY: The live entry's list and live packets, which it takes over; `clear_data` deletes
    // both after their last use.
    unsafe {
        append_to(list, station_cargo(40_000, 1, 0), 2);
        append_to(list, station_cargo(30_000, 1, 0), 2);
        append_to(list, station_cargo(5, 3, 0), STATION_INVALID.base());
        with_active_host(COMPANY, || body(&s));
        GoodsEntry::clear_data(goods);
    }
}

/// `CountCargoWaiting` adds packets up in a `uint16_t`, which wraps, and returns the full
/// `TotalCount` only without an origin and a next hop. An invalid origin or next hop is
/// refused unless it is `STATION_INVALID`.
#[test]
fn waiting_cargo_wraps_with_an_origin_or_a_next_hop() {
    with_waiting_cargo(|s| {
        let waiting = |from: Option<u16>, via: Option<u16>| {
            count_cargo_waiting(s.command.shared, id(0), from.map(id), via.map(id), CARGO)
        };
        let invalid = Some(STATION_INVALID.base());
        for (from, via, expected) in [
            (None, None, 70_005),
            (Some(1), None, 4_464),
            (None, Some(2), 4_464),
            (Some(1), Some(2), 4_464),
            (Some(3), None, 5),
            (None, invalid, 5),
            (Some(3), Some(2), 0),
            (invalid, None, 0),
            (Some(9), None, -1),
            (None, Some(9), -1),
        ] {
            assert_eq!(waiting(from, via), expected, "{from:?} {via:?}");
        }
        assert_eq!(
            count_cargo_waiting(s.command.shared, id(0), None, None, CargoType::from_base(1)),
            -1
        );
        assert_eq!(
            count_cargo_waiting(s.command.shared, id(1), None, None, CARGO),
            0
        );
    });
}

/// `CountCargoPlanned` takes the flow of the origin, via the next hop, or the sums over either:
/// two origins that share a next hop tell the four forms, and the two stations, apart.
#[test]
#[expect(unsafe_code, reason = "fills the live entry's flows")]
fn planned_cargo_is_the_flow_of_its_origin_and_next_hop() {
    with_waiting_cargo(|s| {
        let shared = s.command.shared;
        let goods = base_station_base::goods(Station::get(shared, id(0)), CARGO);
        // SAFETY: The live entry's flows; the borrow ends before the queries.
        let flows = unsafe { &mut *GoodsEntry::get_or_create_flows(goods) };
        flows.add_flow(id(1), id(2), 10);
        flows.add_flow(id(1), id(3), 20);
        flows.add_flow(id(3), id(2), 5);

        for (from, via, expected) in [
            (None, None, 35),
            (Some(1), None, 30),
            (None, Some(2), 15),
            (Some(1), Some(2), 10),
            (Some(3), Some(2), 5),
            (Some(2), Some(1), 0),
            (Some(STATION_INVALID.base()), None, 0),
            (Some(9), None, -1),
            (None, Some(9), -1),
        ] {
            assert_eq!(
                count_cargo_planned(shared, id(0), from.map(id), via.map(id), CARGO),
                expected,
                "{from:?} {via:?}"
            );
        }
        assert_eq!(count_cargo_planned(shared, id(1), None, None, CARGO), 0);
    });
}

/// Each command's arguments pack in the order of its `CMD_*` parameters and in the size its plan
/// counts on; a station name of 31 characters does not fit in place and is planned whole.
#[test]
fn the_station_commands_pack_their_parameters_in_order() {
    assert_eq!(
        packed(&CmdOpenCloseAirport {
            station_id: id(0x0102)
        }),
        [2, 1]
    );
    assert_eq!(
        packed(&CmdBuildAirport {
            tile: TileIndex::from_base(0x0001_0203),
            airport_type: 4,
            layout: 5,
            station_to_join: id(0x0607),
            allow_adjacent: true,
        }),
        [3, 2, 1, 0, 4, 5, 7, 6, 1]
    );
    let text = [b's'; 31].as_slice();
    let expected = [&[2, 1], text, &[0]].concat();
    assert_eq!(
        planned(&CmdRenameStation {
            station_id: id(0x0102),
            text,
        }),
        expected
    );
    assert_eq!(
        planned(&CmdRenameWaypoint {
            waypoint_id: id(0x0102),
            text,
        }),
        expected
    );
}
