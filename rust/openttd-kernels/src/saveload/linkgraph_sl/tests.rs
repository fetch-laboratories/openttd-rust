/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of `linkgraph_sl.rs`: `LGRP`, `LGRJ` and `LGRS` decoded through the codec from byte
//! streams laid out by the original's descriptors, and `AfterLoadLinkGraphs`' conversion of
//! old saves.
//!
//! The fixture is a graph pool and a job pool whose shells are the integers `index + 1`, each
//! with a record from the production constructor, and the schedule table over them; the
//! schedule's queues are the production statics, which each test that reaches them holds
//! under `town::tests::GLOBAL_LOCK` and empties again.

use super::super::chunks::RustChunkHandler;
use super::super::test_codec::{
    CH_ARRAY, CH_TABLE, FILE_I32, FILE_STRUCT, FILE_U8, FILE_U16, FILE_U32, FILE_U64, Loaded,
    TestCodec, array, field, gamma,
};
use super::super::{OpenTTDSaveLoadServices, SaveLoadAction, SaveLoadVersion};
use super::{LGRJ, LGRP, LGRS, after_load_link_graphs};
use crate::linkgraph::job::{LinkGraphJob, NativeJob};
use crate::linkgraph::live::{self, BaseEdge, LinkGraph, NativeGraph};
use crate::linkgraph_schedule::{self, Services};
use crate::linkgraph_type::{DistributionType, LinkGraphID, LinkGraphJobID, NodeID};
use crate::pool::PoolDescriptor;
use crate::saveload::descriptor::Table;
use crate::settings_type::LinkGraphSettings;
use crate::station_type::StationID;
use crate::test_kit::TestPool;
use crate::tile_type::TileIndex;
use std::cell::{Cell, RefCell};
use std::ptr;

type GraphPool = TestPool<LinkGraphID, LinkGraph, NativeGraph>;
type JobPool = TestPool<LinkGraphJobID, LinkGraphJob, NativeJob>;

/// The file type of a reference list: a `uint32_t` with a length field.
const FILE_REFLIST: u8 = FILE_U32 | 0x10;
const INVALID: u16 = NodeID::INVALID_NODE.base();

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static GRAPHS: RefCell<Option<GraphPool>> = const { RefCell::new(None) };
    static JOBS: RefCell<Option<JobPool>> = const { RefCell::new(None) };
    /// The allocations the loaders made.
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    /// The snapshot node locations each started job saw when its thread started.
    static STARTED: RefCell<Vec<Vec<u32>>> = const { RefCell::new(Vec::new()) };
}

/// The settings every fixture job copies.
const SETTINGS: LinkGraphSettings = LinkGraphSettings {
    recalc_time: 60,
    recalc_interval: 4,
    distribution_pax: DistributionType::DT_ASYMMETRIC,
    distribution_mail: DistributionType::DT_ASYMMETRIC,
    distribution_armoured: DistributionType::DT_ASYMMETRIC,
    distribution_default: DistributionType::DT_ASYMMETRIC,
    accuracy: 2,
    demand_size: 100,
    demand_distance: 100,
    short_path_saturation: 80,
};

/// `new (LinkGraphID(index)) LinkGraph()`: a production record at `index`, whose shell is
/// the integer `index + 1`, with the index the shell constructor writes.
#[expect(unsafe_code, reason = "names the fresh record's shell")]
extern "C" fn allocate_at(index: u16) -> *mut LinkGraph {
    ALLOCATIONS.set(ALLOCATIONS.get() + 1);
    let record = live::openttd_rust_live_graph_new_empty();
    let shell = ptr::without_provenance_mut::<NativeGraph>(usize::from(index) + 1);
    // SAFETY: The fresh record, which nothing else reaches yet.
    unsafe {
        (*record).shell = shell;
        (*record).index = LinkGraphID::from_base(index);
    }
    GRAPHS.with_borrow_mut(|pool| {
        pool.as_mut()
            .expect("fixture graphs")
            .insert(usize::from(index), shell, record);
    });
    record
}

/// `new (LinkGraphJobID(index)) LinkGraphJob()`, as [`allocate_at`].
#[expect(unsafe_code, reason = "names the fresh record's shell")]
extern "C" fn new_job_at(index: u16) -> *mut LinkGraphJob {
    ALLOCATIONS.set(ALLOCATIONS.get() + 1);
    let settings = SETTINGS;
    // SAFETY: The settings are readable.
    let record = unsafe {
        crate::linkgraph::job::openttd_rust_linkgraph_job_new(ptr::null(), &raw const settings)
    };
    insert_job(index, record);
    record
}

/// Publish `record` as the job at `index`, whose shell is the integer `index + 1`.
#[expect(unsafe_code, reason = "names the record's shell")]
fn insert_job(index: u16, record: *mut LinkGraphJob) {
    let shell = ptr::without_provenance_mut::<NativeJob>(usize::from(index) + 1);
    // SAFETY: A fixture record, which nothing else reaches.
    unsafe {
        (*record).shell = shell;
        (*record).index = LinkGraphJobID::from_base(index);
    }
    JOBS.with_borrow_mut(|pool| {
        pool.as_mut()
            .expect("fixture jobs")
            .insert(usize::from(index), shell, record);
    });
}

/// The native settings rows: none, so that a job's description is its own three members.
#[expect(unsafe_code, reason = "writes the caller's table")]
extern "C" fn no_settings(table: *mut Table) {
    // SAFETY: The caller's writable table.
    unsafe {
        table.write(Table {
            data: ptr::null(),
            count: 0,
        });
    }
}

/// A started job's thread: record the job's snapshot node locations and report the start.
#[expect(unsafe_code, reason = "reads the started job's snapshot")]
extern "C" fn start_thread(job: *mut LinkGraphJob) -> bool {
    // SAFETY: A live fixture job and its snapshot, which nothing else borrows.
    let xys = unsafe { (*(*job).graph).nodes.iter().map(|n| n.xy.base()).collect() };
    STARTED.with_borrow_mut(|started| started.push(xys));
    true
}

/// The pools of one test and the schedule table over them; dropping it frees the records.
struct Pools {
    graphs: Box<live::Services>,
    jobs: Box<*const PoolDescriptor>,
    schedule: Box<Services>,
}

impl Pools {
    #[expect(unsafe_code, reason = "names the pools' descriptors")]
    fn new() -> Self {
        let graph_pool = GraphPool::new(usize::from(LinkGraphID::End.base()));
        let job_pool = JobPool::new(usize::from(LinkGraphJobID::End.base()));
        let graphs = Box::new(live::Services {
            pool: graph_pool.descriptor_slot(),
            allocate_at,
            ..crate::test_tables::LINK_GRAPHS
        });
        // SAFETY: The pool's descriptor slot, which lives as long as the pool.
        let jobs = Box::new(unsafe { *job_pool.descriptor_slot() });
        GRAPHS.set(Some(graph_pool));
        JOBS.set(Some(job_pool));
        ALLOCATIONS.set(0);
        STARTED.take();
        let schedule = Box::new(linkgraph_schedule::test_table(
            &raw const *graphs,
            &raw const *jobs,
            no_settings,
            new_job_at,
            start_thread,
        ));
        Self {
            graphs,
            jobs,
            schedule,
        }
    }

    /// The codec's services with this schedule table.
    fn services(&self, codec: &TestCodec) -> OpenTTDSaveLoadServices {
        OpenTTDSaveLoadServices {
            schedule: &raw const *self.schedule,
            ..codec.services()
        }
    }
}

impl Drop for Pools {
    #[expect(unsafe_code, reason = "frees the fixture's records")]
    fn drop(&mut self) {
        let _ = (&self.graphs, &self.jobs);
        let graphs = GRAPHS.take().expect("fixture graphs");
        for index in 0..graphs.slots_len() {
            let record = graphs.slot(index).record;
            if !record.is_null() {
                // SAFETY: The fixture's own record, which nothing reaches any more.
                unsafe { live::openttd_rust_live_graph_delete(record.cast()) };
            }
        }
        let jobs = JOBS.take().expect("fixture jobs");
        for index in 0..jobs.slots_len() {
            let record = jobs.slot(index).record;
            if !record.is_null() {
                // SAFETY: As above.
                unsafe { crate::linkgraph::job::openttd_rust_linkgraph_job_delete(record.cast()) };
            }
        }
    }
}

/// The live graph at `index`.
fn graph(index: usize) -> *mut LinkGraph {
    GRAPHS.with_borrow(|pool| {
        pool.as_ref()
            .expect("fixture graphs")
            .slot(index)
            .record
            .cast()
    })
}

/// The live job at `index`.
fn job(index: usize) -> *mut LinkGraphJob {
    JOBS.with_borrow(|pool| {
        pool.as_ref()
            .expect("fixture jobs")
            .slot(index)
            .record
            .cast()
    })
}

/// The live graph indices.
fn graph_indices() -> Vec<usize> {
    GRAPHS.with_borrow(|pool| {
        let pool = pool.as_ref().expect("fixture graphs");
        (0..pool.slots_len())
            .filter(|&index| !pool.slot(index).shell.is_null())
            .collect()
    })
}

/// One edge as the tests compare it: destination, capacity, usage, travel time sum and the
/// two update dates.
type Edge = (u16, u32, u32, u64, i32, i32);

fn edge_of(edge: &BaseEdge) -> Edge {
    (
        edge.dest_node.base(),
        edge.capacity,
        edge.usage,
        edge.travel_time_sum,
        edge.last_unrestricted_update.base(),
        edge.last_restricted_update.base(),
    )
}

/// Each node's station, supply and edges of the graph at `index`.
#[expect(unsafe_code, reason = "reads a fixture graph")]
fn nodes(index: usize) -> Vec<(u16, u32, Vec<Edge>)> {
    // SAFETY: A live fixture graph, which nothing else borrows.
    let graph = unsafe { &*graph(index) };
    graph
        .nodes
        .iter()
        .map(|node| {
            (
                node.station.base(),
                node.supply,
                node.edges.iter().map(edge_of).collect(),
            )
        })
        .collect()
}

fn be16(v: u16) -> Vec<u8> {
    v.to_be_bytes().to_vec()
}
fn be32(v: u32) -> Vec<u8> {
    v.to_be_bytes().to_vec()
}

/// The three-node graph every edge format describes: node 0's edges to nodes 2 and 1, stored
/// in that order of its chain, node 1 without edges, node 2's edge to node 0.
const EDGES: [(u16, u16, u32, u32, i32, i32); 3] = [
    (0, 2, 20, 4, 200, 201),
    (0, 1, 10, 3, 100, 101),
    (2, 0, 5, 1, 50, 51),
];

/// The graph's nodes as each format loads them, with node 0's edges sorted by destination.
fn expected_nodes() -> Vec<(u16, u32, Vec<Edge>)> {
    vec![
        (
            30,
            7,
            vec![(1, 10, 3, 0, 100, 101), (2, 20, 4, 0, 200, 201)],
        ),
        (31, 8, vec![]),
        (32, 9, vec![(0, 5, 1, 0, 50, 51)]),
    ]
}

/// A node's scalars before its edges: `xy` from `SLV_191`, supply, demand, station and last
/// update.
fn node_scalars(version: u16, node: u16) -> Vec<u8> {
    let mut bytes = Vec::new();
    if version >= 191 {
        bytes.extend(be32(1000 + u32::from(node)));
    }
    bytes.extend(be32(7 + u32::from(node)));
    bytes.extend(be32(0));
    bytes.extend(be16(30 + node));
    bytes.extend(be32(0));
    bytes
}

/// An edge of the matrix formats: the null bytes before `SLV_191`, capacity, usage, the two
/// update dates and `next_edge`.
fn matrix_edge(version: u16, edge: Option<(u32, u32, i32, i32)>, next: u16) -> Vec<u8> {
    let (capacity, usage, unrestricted, restricted) = edge.unwrap_or((0, 0, 0, 0));
    let mut bytes = Vec::new();
    if version < 191 {
        bytes.extend([0xEE; 4]);
    }
    bytes.extend(be32(capacity));
    bytes.extend(be32(usage));
    bytes.extend(be32(unrestricted.cast_unsigned()));
    bytes.extend(be32(restricted.cast_unsigned()));
    bytes.extend(be16(next));
    bytes
}

/// The edge of `EDGES` from `from` to `to`, if any.
fn data(from: u16, to: u16) -> Option<(u32, u32, i32, i32)> {
    EDGES
        .iter()
        .find(|e| e.0 == from && e.1 == to)
        .map(|e| (e.2, e.3, e.4, e.5))
}

/// The chain of `from`: the next matrix entry after each one, the node itself first.
fn chain(from: u16) -> Vec<u16> {
    let mut chain = vec![from];
    chain.extend(EDGES.iter().filter(|e| e.0 == from).map(|e| e.1));
    chain
}

/// `next_edge` of the matrix entry `to` in the chain of `from`.
fn next_of(from: u16, to: u16) -> u16 {
    let chain = chain(from);
    chain
        .iter()
        .position(|&c| c == to)
        .and_then(|p| chain.get(p + 1).copied())
        .unwrap_or(INVALID)
}

/// The `LGRP` row of graph 0 in a matrix format of `version`: the full matrix before
/// `SLV_191`, the sparse one after, with list lengths from `SLV_SAVELOAD_LIST_LENGTH`.
fn matrix_row(version: u16) -> Vec<u8> {
    let lengths = version >= 293;
    let mut row = be32(0);
    if !lengths {
        row.extend(be16(3)); // num_nodes
    }
    row.push(0); // cargo
    if lengths {
        row.extend(gamma(3));
    }
    for from in 0..3u16 {
        row.extend(node_scalars(version, from));
        if version < 191 {
            for to in 0..3u16 {
                row.extend(matrix_edge(version, data(from, to), next_of(from, to)));
            }
        } else {
            let chain = chain(from);
            if lengths {
                row.extend(gamma(chain.len()));
            }
            for &to in &chain {
                row.extend(matrix_edge(version, data(from, to), next_of(from, to)));
            }
        }
    }
    row
}

/// The `LGRP` table header of the current version, with the sub-headers of the node and edge
/// structs.
fn lgrp_header() -> Vec<u8> {
    [
        field(FILE_I32, b"last_compression"),
        field(FILE_U8, b"cargo"),
        field(FILE_STRUCT, b"nodes"),
        vec![0],
        field(FILE_U32, b"xy"),
        field(FILE_U32, b"supply"),
        field(FILE_U32, b"demand"),
        field(FILE_U16, b"station"),
        field(FILE_I32, b"last_update"),
        field(FILE_STRUCT, b"edges"),
        vec![0],
        field(FILE_U32, b"capacity"),
        field(FILE_U32, b"usage"),
        field(FILE_U64, b"travel_time_sum"),
        field(FILE_I32, b"last_unrestricted_update"),
        field(FILE_I32, b"last_restricted_update"),
        field(FILE_U16, b"dest_node"),
        vec![0],
    ]
    .concat()
}

/// The `LGRP` row of graph 0 in the current version: each node's edges as a list, sorted.
fn list_row() -> Vec<u8> {
    let mut row = [be32(0), vec![0], gamma(3)].concat();
    for from in 0..3u16 {
        row.extend(node_scalars(SaveLoadVersion::SAVEGAME_VERSION.0, from));
        let mut edges: Vec<_> = EDGES.iter().filter(|e| e.0 == from).collect();
        edges.sort_by_key(|e| e.1);
        row.extend(gamma(edges.len()));
        for e in edges {
            row.extend(be32(e.2));
            row.extend(be32(e.3));
            row.extend([0; 8]);
            row.extend(be32(e.4.cast_unsigned()));
            row.extend(be32(e.5.cast_unsigned()));
            row.extend(be16(e.1));
        }
    }
    row
}

/// Load `LGRP` of `bytes` into fresh pools at `version`: the load and the pools.
fn load_lgrp(version: u16, bytes: &[u8]) -> (Loaded, Pools) {
    let codec = TestCodec::new(SaveLoadVersion(version));
    let pools = Pools::new();
    let loaded = TestCodec::load_with(&pools.services(&codec), &LGRP, bytes);
    (loaded, pools)
}

/// The full matrix before `SLV_191`, the sparse matrix with and without list lengths, and the
/// current list load the same nodes, with each node's edges sorted by destination; the
/// current form saves back to the bytes it was read from.
#[test]
fn edge_formats_load_the_same_sorted_edges() {
    for version in [190, 200, 293] {
        let (loaded, pools) = load_lgrp(version, &array(CH_ARRAY, None, &[&matrix_row(version)]));
        assert_eq!(loaded.status, Ok(()), "version {version}");
        assert_eq!(loaded.unread, 0, "version {version}");
        assert_eq!(nodes(0), expected_nodes(), "version {version}");
        drop(pools);
    }

    let version = SaveLoadVersion::SAVEGAME_VERSION;
    let chunk = array(CH_TABLE, Some(&lgrp_header()), &[&list_row()]);
    let codec = TestCodec::new(version);
    let pools = Pools::new();
    let services = pools.services(&codec);
    let loaded = TestCodec::load_with(&services, &LGRP, &chunk);
    assert_eq!(loaded.status, Ok(()));
    assert_eq!(nodes(0), expected_nodes());
    let (status, saved) = TestCodec::save_with(&services, &LGRP);
    assert_eq!(status, Ok(()));
    assert_eq!(saved[4..], chunk);
}

/// The sparse matrix refuses a chain longer than its stored length or reaching a node past
/// the graph with "Link graph structure overflow", and one shorter than its stored length
/// with "Corrupted link graph".
#[test]
fn sparse_matrix_refuses_corrupt_chains() {
    let version = 293;
    // Node 0 of a one-node graph, with the chain entries `entries` and the stored length
    // `length`.
    let row = |length: usize, entries: &[u16]| {
        let mut row = [be32(0), vec![0], gamma(1)].concat();
        row.extend(node_scalars(version, 0));
        row.extend(gamma(length));
        for &next in entries {
            row.extend(matrix_edge(version, None, next));
        }
        row
    };
    for (length, entries, message) in [
        // The node's own entry leads on to itself: the second read finds no length left.
        (1, &[0, INVALID][..], &b"Link graph structure overflow"[..]),
        // The chain reaches node 7 of a one-node graph.
        (2, &[7, INVALID][..], &b"Link graph structure overflow"[..]),
        (3, &[INVALID][..], &b"Corrupted link graph"[..]),
    ] {
        let (loaded, pools) = load_lgrp(version, &array(CH_ARRAY, None, &[&row(length, entries)]));
        assert!(loaded.status.is_err(), "{entries:?}");
        assert_eq!(loaded.error, message, "{entries:?}");
        drop(pools);
    }
}

/// `prefix`, a table chunk's type and header element, then the element `row` at `index`
/// after empty elements for the indices before it, and the end of the array.
fn row_at(prefix: &[u8], index: usize, row: &[u8]) -> Vec<u8> {
    let mut chunk = prefix.to_vec();
    chunk.extend(std::iter::repeat_n(1u8, index));
    chunk.extend(gamma(row.len() + 1));
    chunk.extend(row);
    chunk.push(0);
    chunk
}

/// `LGRP` and `LGRJ` refuse an index at the pool's end and an index in use with the pools'
/// messages, before they allocate.
#[test]
fn indexed_allocation_refuses_the_pools_errors_before_allocating() {
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);

    // The chunk type and header element of each chunk: the graph's as the original's
    // descriptors lay it out, the job's as its description saves it with no settings rows.
    let mut graph_prefix = array(CH_TABLE, Some(&lgrp_header()), &[]);
    graph_prefix.pop();
    let pools = Pools::new();
    let (status, saved) = TestCodec::save_with(&pools.services(&codec), &LGRJ);
    assert_eq!(status, Ok(()));
    let job_prefix = saved[4..saved.len() - 1].to_vec();
    drop(pools);

    for (handler, prefix, name) in [
        (
            &LGRP as &'static dyn RustChunkHandler,
            graph_prefix,
            "LinkGraph",
        ),
        (&LGRJ, job_prefix, "LinkGraphJob"),
    ] {
        let pools = Pools::new();
        let loaded = TestCodec::load_with(
            &pools.services(&codec),
            handler,
            &row_at(&prefix, 0xFFFF, &list_row()),
        );
        assert!(loaded.status.is_err());
        assert_eq!(
            loaded.error,
            format!("{name} index 65535 out of range (65535)").into_bytes()
        );
        assert_eq!(ALLOCATIONS.get(), 0, "{name}");
        drop(pools);

        let pools = Pools::new();
        if name == "LinkGraph" {
            allocate_at(3);
        } else {
            new_job_at(3);
        }
        let loaded = TestCodec::load_with(
            &pools.services(&codec),
            handler,
            &row_at(&prefix, 3, &list_row()),
        );
        assert!(loaded.status.is_err());
        assert_eq!(
            loaded.error,
            format!("{name} index 3 already in use").into_bytes()
        );
        assert_eq!(ALLOCATIONS.get(), 1, "{name}");
        drop(pools);
    }
}

/// The schedule's two queues: each graph's and job's address as a number.
#[expect(unsafe_code, reason = "reads the schedule's queues")]
fn queues() -> (Vec<usize>, Vec<usize>) {
    // SAFETY: The test holds `GLOBAL_LOCK`, which serializes the queues.
    let state = unsafe { &*linkgraph_schedule::instance() };
    (
        state.schedule.iter().map(|&g| g.addr()).collect(),
        state.running.iter().map(|&j| j.addr()).collect(),
    )
}

/// Set the schedule's two queues to the raw values `schedule` and `running`.
#[expect(unsafe_code, reason = "writes the schedule's queues")]
fn set_queues(schedule: &[usize], running: &[usize]) {
    // SAFETY: As `queues`.
    let state = unsafe { &mut *linkgraph_schedule::instance() };
    state.schedule = schedule
        .iter()
        .map(|&g| ptr::without_provenance_mut(g))
        .collect();
    state.running = running
        .iter()
        .map(|&j| ptr::without_provenance_mut(j))
        .collect();
}

/// `ChunkHandler::FixPointers` of `LGRS` with `action`, `SLA_PTRS` or `SLA_NULL`.
fn fix_pointers(services: &OpenTTDSaveLoadServices, action: SaveLoadAction) -> Loaded {
    TestCodec::read_with(services, action, &[], |services| {
        LGRS.fix_pointers(services)
    })
}

/// `LGRS` reads its queues in place: a load that fails in `running` leaves `schedule` as read
/// and `running` as far as it got; the null-pointers pass then empties both. Pointer fixing
/// resolves the read indices to the pools' records and refuses an index no record holds.
#[test]
fn lgrs_works_on_the_queues_in_place() {
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let pools = Pools::new();
    let services = pools.services(&codec);
    let header = [
        field(FILE_REFLIST, b"schedule"),
        field(FILE_REFLIST, b"running"),
        vec![0],
    ]
    .concat();
    let row = [
        gamma(2),
        be32(2),
        be32(1),
        gamma(2),
        be32(1),
        // The second job's reference ends after two of its four bytes.
        vec![0, 0],
    ]
    .concat();
    // The element claims the two missing bytes, and the input ends inside it.
    let mut chunk = array(CH_TABLE, Some(&header), &[]);
    chunk.pop();
    chunk.extend(gamma(row.len() + 2 + 1));
    chunk.extend(&row);
    set_queues(&[], &[]);
    let loaded = TestCodec::load_with(&services, &LGRS, &chunk);
    assert!(loaded.status.is_err());
    assert_eq!(queues(), (vec![2, 1], vec![1, 0]));
    // `SlNullPointers` after the failed load.
    assert_eq!(
        fix_pointers(&services, SaveLoadAction::SLA_NULL).status,
        Ok(())
    );
    assert_eq!(queues(), (vec![], vec![]));

    allocate_at(0);
    allocate_at(1);
    new_job_at(0);
    set_queues(&[2, 1], &[1]);
    assert_eq!(
        fix_pointers(&services, SaveLoadAction::SLA_PTRS).status,
        Ok(())
    );
    assert_eq!(
        queues(),
        (vec![graph(1).addr(), graph(0).addr()], vec![job(0).addr()])
    );

    for (schedule, running, message) in [
        (&[3][..], &[][..], &b"Referencing invalid LinkGraph"[..]),
        (&[][..], &[2][..], &b"Referencing invalid LinkGraphJob"[..]),
    ] {
        set_queues(schedule, running);
        let fixed = fix_pointers(&services, SaveLoadAction::SLA_PTRS);
        assert!(fixed.status.is_err());
        assert_eq!(fixed.error, message);
    }
    set_queues(&[], &[]);
    assert_eq!(graph_indices(), [0, 1]);
}

/// The fixture's stations: station 10 is a station at tile 1234, station 13 a waypoint, the
/// others are missing.
fn live_stations() -> crate::test_kit::TestStations {
    use crate::base_station_base::{add_facilities, set_xy};
    use crate::station_type::{StationFacilities, StationFacility};
    let mut stations = crate::test_kit::TestStations::new();
    stations.add(StationID::from_base(10), |st| {
        set_xy(st, TileIndex::from_base(1234));
    });
    stations.add(StationID::from_base(13), |st| {
        add_facilities(
            st,
            StationFacilities::from_element(StationFacility::Waypoint),
        );
    });
    stations
}
extern "C" fn networking() -> bool {
    true
}
extern "C" fn not_server() -> bool {
    false
}

/// Before `SLV_191`, each node of a pooled graph and of a job's snapshot whose station is
/// valid takes the station's location; a missing station or a waypoint leaves the node as it
/// was. The locations are written before the jobs are spawned.
#[test]
#[expect(unsafe_code, reason = "builds the fixture's graphs and job")]
fn old_saves_take_station_locations_before_jobs_spawn() {
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let codec = TestCodec::new(SaveLoadVersion(190));
    let pools = Pools::new();
    let set_nodes = |lg: *mut LinkGraph, stations: [u16; 3]| {
        // SAFETY: A fresh fixture graph, which nothing else borrows.
        let lg = unsafe { &mut *lg };
        lg.init(3);
        for (node, station) in lg.nodes.iter_mut().zip(stations) {
            node.station = StationID::from_base(station);
            node.xy = TileIndex::from_base(70 + u32::from(station));
        }
    };
    set_nodes(allocate_at(0), [10, 11, 13]);
    let mut snapshot = LinkGraph::new_empty();
    set_nodes(&raw mut snapshot, [12, 10, 13]);
    let record = Box::into_raw(Box::new(LinkGraphJob::new(&snapshot, SETTINGS)));
    insert_job(0, record);
    set_queues(&[], &[]);
    // SAFETY: As `queues`; the queue holds the job record itself.
    unsafe { (*linkgraph_schedule::instance()).running.push_back(record) };

    let finance: &'static _ = Box::leak(Box::new(crate::company::FinanceServices {
        networking,
        ..crate::test_tables::FINANCE
    }));
    let company = crate::company::Services {
        finance,
        network_server: not_server,
        ..crate::test_tables::COMPANY
    };
    let live = live_stations();
    let shared = crate::services::Services {
        station_pool: live.slot(),
        ..crate::test_tables::SHARED
    };
    let stations = crate::station_service::World {
        shared: &raw const shared,
        ..crate::test_tables::STATION_WORLD
    };
    after_load_link_graphs(&pools.schedule, &company, &stations);

    // SAFETY: The fixture's live graph.
    let xys: Vec<u32> = unsafe { (*graph(0)).nodes.iter().map(|n| n.xy.base()).collect() };
    assert_eq!(xys, [1234, 81, 83]);
    assert_eq!(STARTED.take(), [vec![82, 1234, 83]]);
    set_queues(&[], &[]);
    drop(pools);
    drop(codec);
}
