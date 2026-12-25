/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `LinkGraph::Merge`, `RemoveNode`, `Compress`, `ShiftDates`, `Scale` and `Monthly`, and
//! `BaseEdge::Update` at the limits of its integers. The expected numbers are the lines that the
//! reference game printed for the `linkgraph` case of `tools/simulation/stations.py`, on economy
//! date 714207.
#![deny(unsafe_code)]
use super::{BaseEdge, LinkGraph, Services};
use crate::base_station_base::{BaseStation, set_xy};
use crate::cargo_type::CargoType;
use crate::linkgraph_type::{EdgeUpdateMode, EdgeUpdateModes, LinkGraphID, NodeID};
use crate::station_base::{goods_link_graph, goods_node};
use crate::station_type::StationID;
use crate::test_kit::TestStations;
use crate::tile_type::TileIndex;
use crate::timer_game_common::{economy_date, set_economy_date};
use crate::timer_game_economy::{EconomyDate, EconomyTime};
use std::cell::Cell;
use std::sync::{MutexGuard, PoisonError};

/// The economy date of the reference's save, while this lives.
struct Date {
    saved: EconomyDate,
    _lock: MutexGuard<'static, ()>,
}
impl Date {
    const TODAY: EconomyDate = EconomyDate::from_base(714_207);
    fn set() -> Self {
        let lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let saved = economy_date();
        set_economy_date(Self::TODAY);
        Self { saved, _lock: lock }
    }
}
impl Drop for Date {
    fn drop(&mut self) {
        set_economy_date(self.saved);
    }
}

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static DELETED: Cell<*mut LinkGraph> = const { Cell::new(std::ptr::null_mut()) };
}
extern "C" fn delete_graph(graph: *mut LinkGraph) {
    assert!(DELETED.replace(graph).is_null(), "one graph is deleted");
}

const CARGO: CargoType = CargoType::from_base(0);
const fn node(n: u16) -> NodeID {
    NodeID::from_base(n)
}
fn modes(modes: &[EdgeUpdateMode]) -> EdgeUpdateModes {
    modes
        .iter()
        .fold(EdgeUpdateModes::from_base(0), |set, &mode| {
            set.with(EdgeUpdateModes::from_element(mode))
        })
}

/// Merging appends the other graph's nodes: their stations name the graph and their new nodes,
/// their edges move with them, dateless, and a node takes the acceptance its station has now. The
/// other graph is deleted. Removing a node in the middle puts the last one in its place, with the
/// edges to it; removing the last changes no other node.
#[test]
#[expect(unsafe_code, reason = "merges and edits the test's leaked graphs")]
fn merge_and_removal_keep_nodes_edges_and_stations_together() {
    let _date = Date::set();
    let mut stations = TestStations::new();
    let st: [*mut BaseStation; 4] = std::array::from_fn(|n| {
        let n = u16::try_from(n).expect("four stations");
        stations.add(StationID::from_base(n), |st| {
            set_xy(st, TileIndex::from_base(100 + u32::from(n)));
        })
    });
    let shared = crate::services::Services {
        station_pool: stations.slot(),
        ..crate::test_tables::SHARED
    };
    let services = Services {
        shared: &raw const shared,
        delete_graph,
        ..crate::test_tables::LINK_GRAPHS
    };
    let [first, second]: [*mut LinkGraph; 2] = [5, 6].map(|index| {
        Box::into_raw(Box::new(LinkGraph {
            index: LinkGraphID::from_base(index),
            ..LinkGraph::new(CARGO)
        }))
    });
    crate::station_service::fixture::accept(st[2], CARGO, true);
    // SAFETY: The test's own graphs and stations; each borrow ends with its statement.
    unsafe {
        for (n, graph) in [first, first, second, second].into_iter().enumerate() {
            super::join(graph, st[n]);
        }
        assert_eq!((&*second).nodes[0].demand, 1);
        (&mut *first).nodes[0].add_edge(
            node(1),
            65535,
            5,
            120,
            modes(&[EdgeUpdateMode::Increase, EdgeUpdateMode::Restricted]),
        );
        (&mut *second).nodes[0].update_edge(
            node(1),
            65536,
            4,
            17,
            modes(&[EdgeUpdateMode::Unrestricted]),
        );
        (&mut *second).nodes[0].update_supply(11);
        crate::station_service::fixture::accept(st[2], CARGO, false);

        LinkGraph::merge(first, second, &services);
        assert_eq!(DELETED.get(), second);
        assert_eq!((*first).size(), node(4));
        assert_eq!(
            st.map(|st| (goods_link_graph(st, CARGO), goods_node(st, CARGO))),
            [0, 1, 2, 3].map(|n| ((*first).index, node(n)))
        );
        let merged = &(&*first).nodes[2];
        assert_eq!((merged.demand, merged.supply), (0, 11));
        assert_eq!(merged.last_update, EconomyTime::INVALID_DATE);
        let edge = merged.edge(node(3)).expect("the merged edge");
        assert_eq!(
            (edge.capacity, edge.usage, edge.travel_time_sum),
            (65536, 4, 1_114_112)
        );
        assert_eq!(edge.last_update(), EconomyTime::INVALID_DATE);

        LinkGraph::remove_node(first, node(1), &services);
        assert_eq!((*first).size(), node(3));
        assert_eq!(goods_node(st[3], CARGO), node(1));
        assert_eq!((&*first).nodes[1].station, StationID::from_base(3));
        assert!((&*first).nodes[0].edges.is_empty());
        let edges = &(&*first).nodes[2].edges;
        assert_eq!((edges.len(), edges[0].dest_node), (1, node(1)));

        LinkGraph::remove_node(first, node(2), &services);
        assert_eq!((*first).size(), node(2));
        assert_eq!(goods_node(st[0], CARGO), node(0));
        assert_eq!((&*first).nodes[1].station, StationID::from_base(3));
    }
}

/// Compression halves an edge and keeps a capacity of 1; below 65536 the travel time scales with
/// the capacity, wrapping in 64 bits, and from there it halves. The dates then shift, but not a
/// missing one. A scaled value is narrowed to 32 bits and wraps there; it stays above 0, and 0
/// stays 0. A month's share of a graph compressed after today divides by a wrapped age.
#[test]
fn compression_and_scaling_wrap_as_the_original() {
    let _date = Date::set();
    let days = EconomyDate::from_base;
    for (capacity, new_capacity, usage, sum, travel_time, scaled) in [
        (1, 1, 0, u64::MAX - 1, u32::MAX - 1, 1_431_655_594),
        (65535, 32767, 32767, 281_479_271_743_488, 393_230, 5_614_250),
        (65536, 32768, 32767, (1 << 63) - 1, u32::MAX, 1_431_655_679),
        (
            u32::MAX,
            0x7FFF_FFFF,
            0x7FFF_FFFF,
            (1 << 63) - 1,
            2,
            1_431_655_679,
        ),
    ] {
        let mut graph = LinkGraph::new(CARGO);
        graph.init(1);
        graph.nodes[0].update_supply(u32::MAX);
        graph.nodes[0].update_supply(2);
        assert_eq!(graph.nodes[0].supply, 1);
        graph.nodes[0].edges.push(BaseEdge {
            capacity,
            usage: capacity - 1,
            travel_time_sum: u64::MAX - 1,
            last_restricted_update: Date::TODAY,
            ..BaseEdge::new(node(0))
        });
        graph.compress();
        graph.shift_dates(days(9));
        let edge = graph.nodes[0].edges[0];
        assert_eq!(
            (edge.capacity, edge.usage, edge.travel_time_sum),
            (new_capacity, usage, sum)
        );
        assert_eq!(edge.last_unrestricted_update, EconomyTime::INVALID_DATE);
        assert_eq!(edge.last_update(), days(714_216));
        assert_eq!(edge.travel_time(), travel_time);
        assert_eq!(graph.nodes[0].supply, 0);
        assert_eq!(graph.last_compression(), days(714_216));
        assert_eq!(graph.monthly(u32::MAX), 0);
        let narrowed = u32::try_from(sum & u64::from(u32::MAX)).expect("32 bits");
        assert_eq!(LinkGraph::scale(narrowed, days(257), days(3)), scaled);
    }
    assert_eq!(LinkGraph::scale(0, days(1), days(-1)), 0);
    assert_eq!(LinkGraph::scale(1, days(1), days(100)), 1);
}

/// Three updates of an edge near the 32 bit limit: the capacity and usage wrap, and the travel
/// time starts at the first time given if there was none. Restricting and releasing forget both
/// dates.
#[test]
fn edge_updates_wrap_as_the_original() {
    let _date = Date::set();
    for (start, sum, travel_time) in [(0, 1600, 100), (u64::MAX - 1, 2784, 174)] {
        let mut edge = BaseEdge {
            capacity: u32::MAX - 2,
            usage: u32::MAX - 3,
            travel_time_sum: start,
            ..BaseEdge::new(node(0))
        };
        edge.update(
            7,
            6,
            100,
            modes(&[
                EdgeUpdateMode::Increase,
                EdgeUpdateMode::Refresh,
                EdgeUpdateMode::Restricted,
            ]),
        );
        edge.update(
            11,
            3,
            0,
            modes(&[EdgeUpdateMode::Refresh, EdgeUpdateMode::Unrestricted]),
        );
        assert_eq!(
            (edge.last_restricted_update, edge.last_unrestricted_update),
            (Date::TODAY, Date::TODAY)
        );
        edge.update(5, 1, 0, modes(&[EdgeUpdateMode::Increase]));
        edge.restrict();
        assert_eq!(edge.last_update(), Date::TODAY);
        edge.release();
        assert_eq!((edge.capacity, edge.usage), (16, 4));
        assert_eq!(
            (edge.travel_time_sum, edge.travel_time()),
            (sum, travel_time)
        );
        assert_eq!(edge.last_update(), EconomyTime::INVALID_DATE);
    }
}
