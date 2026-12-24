/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `CargoCollector` and the cargo lists where no save shows them: amounts that wrap, zero
//! amounts, a key whose run returns, both filters, restricted shares and an absent origin.
//! Expectations are the pinned `CargoCollector`'s in `script_stationlist.cpp`.

use super::*;
use crate::cargo_flow::{FlowStat, FlowStatMap};
use crate::script_station::tests::{CARGO, id, with_waiting_cargo};

const SELECTORS: [CargoSelector; 4] = [
    CargoSelector::CS_BY_FROM,
    CargoSelector::CS_VIA_BY_FROM,
    CargoSelector::CS_BY_VIA,
    CargoSelector::CS_FROM_BY_VIA,
];
/// The next hop of cargo for any station.
const ANY: u16 = StationID::Invalid.base();

/// The list's items among the stations the tests use, with their values.
fn items(list: &List) -> Vec<(u16, i64)> {
    (0..50)
        .chain([ANY])
        .filter(|&key| list.has_item(i64::from(key)))
        .map(|key| (key, list.get_value(i64::from(key))))
        .collect()
}

/// A run's amount wraps as `uint`, a run that ends at zero adds no item, a key's later run and
/// an item already there add up, and a filtered packet does not end the pending run.
#[test]
fn runs_wrap_and_add_to_their_key() {
    for (selector, expected) in SELECTORS.into_iter().zip([
        vec![(1, 8), (2, 9), (7, 16), (8, 3), (ANY, 10)],
        vec![(1, 8), (2, 9), (7, 16)],
        vec![(1, 8), (2, 9), (7, 16), (8, 3), (ANY, 10)],
        vec![(1, 8), (2, 9), (7, 16)],
    ]) {
        let mut list = List::default();
        for (key, value) in [(1, 8), (2, 9), (7, 2)] {
            list.add_item(key, value);
        }
        let mut collector = CargoCollector::new(&mut list, selector, id(7));
        for (from, via, amount) in [
            (7, 7, u32::MAX),
            (7, 7, 2),
            (8, 8, 3),
            (7, 7, 2),
            (1, 7, 0),
            (ANY, ANY, 10),
            (7, 7, 11),
        ] {
            collector.update(id(from), id(via), amount);
        }
        drop(collector);
        assert_eq!(items(&list), expected, "{selector:?}");
    }
}

/// The planned list of `flows` for each selector, restricted to `other`.
fn planned_lists(flows: &FlowStatMap, other: u16) -> [Vec<(u16, i64)>; 4] {
    SELECTORS.map(|selector| {
        let mut list = List::default();
        collect_flows(flows, selector, id(other), &mut list);
        items(&list)
    })
}

/// Each share is its cumulative key less the one before it, over restricted and filtered shares
/// too, and starts again at zero for the next origin. An origin without a flow lists nothing.
#[test]
fn planned_shares_start_again_at_each_origin() {
    let mut flows = FlowStatMap::default();
    let mut first = FlowStat::new(id(7), 5, false);
    first.append_share(id(8), 9, false);
    first.append_share(id(7), 4, true);
    let mut second = FlowStat::new(id(7), 3, true);
    second.append_share(id(ANY), 2, true);
    assert!(flows.emplace(id(7), first));
    assert!(flows.emplace(id(8), second));
    let by_from = vec![(7, 18), (8, 5)];
    let by_via = vec![(7, 12), (8, 9), (ANY, 2)];

    assert_eq!(
        planned_lists(&flows, 7),
        [
            by_from.clone(),
            vec![(7, 9), (8, 3)],
            by_via.clone(),
            vec![(7, 9), (8, 9)],
        ]
    );
    assert_eq!(planned_lists(&flows, 40), [by_from, vec![], by_via, vec![]]);

    // One next hop's run crosses origins: 4294967295 and 1 wrap to a run of zero.
    let mut flows = FlowStatMap::default();
    assert!(flows.emplace(id(10), FlowStat::new(id(4), u32::MAX, false)));
    assert!(flows.emplace(id(11), FlowStat::new(id(4), 1, false)));
    assert_eq!(planned_lists(&flows, 4)[2], vec![], "by next hop");
}

/// A waiting list adds packets up in `uint`, where the count of the same packets wraps.
#[test]
fn waiting_lists_sum_past_the_packet_count() {
    with_waiting_cargo(|s| {
        for (selector, other, expected) in [
            (CargoSelector::CS_BY_FROM, ANY, vec![(1, 70_000), (3, 5)]),
            (CargoSelector::CS_VIA_BY_FROM, 2, vec![(1, 70_000)]),
            (CargoSelector::CS_BY_VIA, ANY, vec![(2, 70_000), (ANY, 5)]),
            (CargoSelector::CS_FROM_BY_VIA, 3, vec![(ANY, 5)]),
        ] {
            let mut list = List::default();
            script_station_list_cargo_waiting(s, selector, id(0), CARGO, id(other), &mut list);
            assert_eq!(items(&list), expected, "{selector:?}");
        }
    });
}
