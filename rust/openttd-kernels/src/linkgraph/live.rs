/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `linkgraph.h` and `linkgraph.cpp`: declaration and definition of the link graph classes
//! used for cargo distribution, and the link-graph parts of `station_cmd.cpp`'s bodies.
//!
//! Safety contract: an entry is called with the game-state mutex held and a live graph that it
//! alone mutates; a pointer it receives names a live graph, a live station or a live edge of a
//! live graph. A job's graph is a private copy that only its worker reads between spawn and
//! join. No graph borrow spans a station call, and C++ reads the records in place only between
//! these synchronous calls, never across one.

use crate::cargo_type::CargoType;
use crate::debug::debug;
use crate::linkgraph_type::{EdgeUpdateMode, EdgeUpdateModes, LinkGraphID, NodeID};
use crate::services_assert::native_assert;
use crate::station::BaseStation;
use crate::station_type::StationID;
use crate::tile_type::TileIndex;
use crate::timer_game_common::economy_date;
use crate::timer_game_economy::{EconomyDate, EconomyTime};
use crate::{industrytype::NativeVec, witness};

/// Opaque live native `LinkGraph` shell; never dereferenced by Rust.
#[repr(C)]
pub struct NativeGraph {
    _private: [u8; 0],
}

crate::abi::shared_records! {
    fn abi_record;
    /// An edge in the link graph. Corresponds to a link between two stations.
    #[derive(Clone, Copy)]
    "OpenTTDLiveEdge" ["station_service"] => pub struct BaseEdge {
        /// Capacity of the link.
        pub capacity: u32,
        /// Usage of the link.
        pub usage: u32,
        /// Sum of the travel times of the link, in ticks.
        pub travel_time_sum: u64,
        /// When the unrestricted part of the link was last updated.
        pub last_unrestricted_update: EconomyDate => "TimerGameEconomy::Date",
        /// When the restricted part of the link was last updated.
        pub last_restricted_update: EconomyDate => "TimerGameEconomy::Date",
        /// Destination of the edge.
        pub dest_node: NodeID,
    }
    /// Node of the link graph. contains all relevant information from the associated
    /// station. It's copied so that the link graph job can work on its own data set
    /// in a separate thread.
    "OpenTTDLiveNode" ["station_service"] => pub struct BaseNode {
        /// Supply at the station.
        pub supply: u32,
        /// Acceptance at the station.
        pub demand: u32,
        /// Station ID.
        pub station: StationID,
        /// Location of the station referred to by the node.
        pub xy: TileIndex,
        /// When the supply was last updated.
        pub last_update: EconomyDate => "int32_t",
        /// Sorted list of outgoing edges from this node.
        pub edges: NativeVec<BaseEdge> => "RustVector<OpenTTDLiveEdge>",
    }
    /// A connected component of a link graph. Contains a complete set of stations
    /// connected by links as nodes and edges.
    "OpenTTDLiveGraph" ["station_service"] => pub struct LinkGraph {
        /// The native shell, which holds the pool identity; a job's copy has none.
        pub shell: *mut NativeGraph => "LinkGraph *",
        /// `index`: the graph's pool index, which the shell writes where it binds the record;
        /// a job's copy keeps the index of the graph it copied.
        pub index: LinkGraphID,
        /// Cargo of this component's link graph.
        pub cargo: CargoType,
        /// Last time the capacities and supplies were compressed.
        pub last_compression: EconomyDate => "int32_t",
        /// Nodes in the component.
        pub nodes: NativeVec<BaseNode> => "RustVector<OpenTTDLiveNode>",
    }
}

impl BaseEdge {
    /// `BaseEdge::BaseEdge`: create an edge.
    pub(crate) fn new(dest_node: NodeID) -> Self {
        Self {
            capacity: 0,
            usage: 0,
            travel_time_sum: 0,
            last_unrestricted_update: EconomyTime::INVALID_DATE,
            last_restricted_update: EconomyTime::INVALID_DATE,
            dest_node,
        }
    }

    /// `BaseEdge::TravelTime`: get edge's average travel time, in ticks.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "TravelTime returns the uint64_t quotient as uint32_t"
    )]
    pub(crate) fn travel_time(&self) -> u32 {
        (self.travel_time_sum / u64::from(self.capacity)) as u32
    }

    /// `BaseEdge::LastUpdate`: get the date of the last update to any part of the edge's
    /// capacity.
    pub(crate) fn last_update(&self) -> EconomyDate {
        self.last_unrestricted_update
            .max(self.last_restricted_update)
    }

    /// `BaseEdge::Update`: update an edge. If mode contains `UM_REFRESH` refresh the edge to have
    /// at least the given capacity and usage, otherwise add the capacity, usage and travel time.
    /// In any case set the respective update timestamp(s), according to the given mode.
    pub(crate) fn update(
        &mut self,
        capacity: u32,
        usage: u32,
        travel_time: u32,
        modes: EdgeUpdateModes,
    ) {
        native_assert!(self.capacity > 0);
        native_assert!(capacity >= usage);

        if modes.test(EdgeUpdateMode::Increase) {
            if self.travel_time_sum == 0 {
                self.travel_time_sum = u64::from(self.capacity.wrapping_add(capacity))
                    .wrapping_mul(u64::from(travel_time));
            } else if travel_time == 0 {
                self.travel_time_sum = self.travel_time_sum.wrapping_add(
                    (self.travel_time_sum / u64::from(self.capacity))
                        .wrapping_mul(u64::from(capacity)),
                );
            } else {
                self.travel_time_sum = self
                    .travel_time_sum
                    .wrapping_add(u64::from(travel_time) * u64::from(capacity));
            }
            self.capacity = self.capacity.wrapping_add(capacity);
            self.usage = self.usage.wrapping_add(usage);
        } else if modes.test(EdgeUpdateMode::Refresh) {
            if self.travel_time_sum == 0 {
                self.capacity = self.capacity.max(capacity);
                self.travel_time_sum = u64::from(travel_time) * u64::from(self.capacity);
            } else if capacity > self.capacity {
                self.travel_time_sum = (self.travel_time_sum / u64::from(self.capacity))
                    .wrapping_mul(u64::from(capacity));
                self.capacity = capacity;
            }
            self.usage = self.usage.max(usage);
        }
        if modes.test(EdgeUpdateMode::Unrestricted) {
            self.last_unrestricted_update = economy_date();
        }
        if modes.test(EdgeUpdateMode::Restricted) {
            self.last_restricted_update = economy_date();
        }
    }

    /// `BaseEdge::Restrict`.
    pub(crate) fn restrict(&mut self) {
        witness::hit(witness::LINKGRAPH_RESTRICT);
        self.last_unrestricted_update = EconomyTime::INVALID_DATE;
    }

    /// `BaseEdge::Release`.
    pub(crate) fn release(&mut self) {
        witness::hit(witness::LINKGRAPH_RELEASE);
        self.last_restricted_update = EconomyTime::INVALID_DATE;
    }

    /// `BaseEdge::operator <(NodeID rhs)`: comparison operator based on `dest_node`.
    fn lt_node(&self, rhs: NodeID) -> bool {
        self.dest_node < rhs
    }

    /// `operator <(NodeID lhs, const BaseEdge &rhs)`: comparison operator based on `dest_node`.
    fn node_lt(lhs: NodeID, rhs: &Self) -> bool {
        lhs < rhs.dest_node
    }
}

impl Clone for BaseNode {
    fn clone(&self) -> Self {
        Self {
            supply: self.supply,
            demand: self.demand,
            station: self.station,
            xy: self.xy,
            last_update: self.last_update,
            edges: self.edges.clone(),
        }
    }
    /// The copy assignment of `RemoveNode`, which reuses the target's edge storage.
    fn clone_from(&mut self, source: &Self) {
        self.supply = source.supply;
        self.demand = source.demand;
        self.station = source.station;
        self.xy = source.xy;
        self.last_update = source.last_update;
        self.edges.clone_from(&source.edges);
    }
}

impl BaseNode {
    /// `BaseNode::BaseNode`: create a node or clear it.
    pub(crate) fn new(xy: TileIndex, st: StationID, demand: u32) -> Self {
        Self {
            xy,
            supply: 0,
            demand,
            station: st,
            last_update: EconomyTime::INVALID_DATE,
            edges: NativeVec::new(),
        }
    }

    /// `BaseNode::UpdateSupply`: update the node's supply and set `last_update` to the current
    /// date.
    pub(crate) fn update_supply(&mut self, supply: u32) {
        self.supply = self.supply.wrapping_add(supply);
        self.last_update = economy_date();
    }

    /// `BaseNode::UpdateLocation`: update the node's location on the map.
    pub(crate) fn update_location(&mut self, xy: TileIndex) {
        self.xy = xy;
    }

    /// `BaseNode::SetDemand`: set the node's demand.
    pub(crate) fn set_demand(&mut self, demand: u32) {
        self.demand = demand;
    }

    /// `BaseNode::AddEdge`: fill an edge with values from a link. Set the restricted or
    /// unrestricted update timestamp according to the given update mode.
    pub(crate) fn add_edge(
        &mut self,
        to: NodeID,
        capacity: u32,
        usage: u32,
        travel_time: u32,
        modes: EdgeUpdateModes,
    ) {
        native_assert!(!self.has_edge_to(to));

        let index = self
            .edges
            .partition_point(|edge| !BaseEdge::node_lt(to, edge));
        let mut edge = BaseEdge::new(to);
        edge.capacity = capacity;
        edge.usage = usage;
        edge.travel_time_sum = u64::from(travel_time) * u64::from(capacity);
        if modes.test(EdgeUpdateMode::Unrestricted) {
            edge.last_unrestricted_update = economy_date();
        }
        if modes.test(EdgeUpdateMode::Restricted) {
            edge.last_restricted_update = economy_date();
        }
        self.edges.insert(index, edge);
    }

    /// `BaseNode::UpdateEdge`: creates an edge if none exists yet or updates an existing edge.
    /// `HasEdgeTo` and `GetEdge` share one search: nothing lies between them.
    pub(crate) fn update_edge(
        &mut self,
        to: NodeID,
        capacity: u32,
        usage: u32,
        travel_time: u32,
        modes: EdgeUpdateModes,
    ) {
        native_assert!(capacity > 0);
        native_assert!(usage <= capacity);
        let index = self.get_edge(to);
        if self
            .edges
            .get(index)
            .is_some_and(|edge| edge.dest_node == to)
        {
            self.edges[index].update(capacity, usage, travel_time, modes);
        } else {
            self.add_edge(to, capacity, usage, travel_time, modes);
        }
    }

    /// `BaseNode::RemoveEdge`: remove an outgoing edge from this node.
    pub(crate) fn remove_edge(&mut self, to: NodeID) {
        let first = self.get_edge(to);
        let last = self
            .edges
            .partition_point(|edge| !BaseEdge::node_lt(to, edge));
        self.edges.edit(|edges| {
            edges.drain(first..last);
        });
    }

    /// `BaseNode::HasEdgeTo`: check if an edge to a destination is present.
    pub(crate) fn has_edge_to(&self, dest: NodeID) -> bool {
        self.edges
            .get(self.get_edge(dest))
            .is_some_and(|edge| edge.dest_node == dest)
    }

    /// `HasEdgeTo(dest)` and, where it holds, `operator[](dest)`, as the original's callers
    /// pair them: one search finds the edge both name. `operator[]`'s assertion is made where
    /// the original indexes the edge.
    pub(crate) fn edge(&self, dest: NodeID) -> Option<&BaseEdge> {
        let edge = self
            .edges
            .get(self.get_edge(dest))
            .filter(|edge| edge.dest_node == dest);
        if edge.is_some() {
            native_assert!(edge.is_some());
        }
        edge
    }

    /// `BaseNode::GetEdge`: the position of the first edge not before `dest`.
    fn get_edge(&self, dest: NodeID) -> usize {
        self.edges.partition_point(|edge| edge.lt_node(dest))
    }
}

impl Clone for LinkGraph {
    /// The job's copy of the graph; its shell stays with the original. Copying the link graph
    /// also copies its index member, on purpose.
    fn clone(&self) -> Self {
        Self {
            shell: std::ptr::null_mut(),
            index: self.index,
            cargo: self.cargo,
            last_compression: self.last_compression,
            nodes: self.nodes.clone(),
        }
    }
}

impl LinkGraph {
    /// Minimum effective distance for timeout calculation.
    pub(crate) const MIN_TIMEOUT_DISTANCE: u32 = 32;

    /// Number of days before deleting links served only by vehicles stopped in depot.
    pub(crate) const STALE_LINK_DEPOT_TIMEOUT: EconomyDate = EconomyDate::from_base(1024);

    /// Minimum number of days between subsequent compressions of a LG.
    pub(crate) const COMPRESSION_INTERVAL: EconomyDate = EconomyDate::from_base(256);

    /// `LinkGraph::Scale`: scale a value from a link graph of age `orig_age` for usage in one of
    /// age `target_age`. Make sure that the value stays > 0 if it was > 0 before.
    pub(crate) fn scale(val: u32, target_age: EconomyDate, orig_age: EconomyDate) -> u32 {
        if val > 0 {
            1.max(
                val.wrapping_mul(target_age.base().cast_unsigned())
                    / orig_age.base().cast_unsigned(),
            )
        } else {
            0
        }
    }

    /// `LinkGraph::Cargo`: get the cargo type this component's link graph refers to.
    pub(crate) const fn cargo(&self) -> CargoType {
        self.cargo
    }

    /// `LinkGraph()`: bare constructor, only for save/load.
    pub(crate) fn new_empty() -> Self {
        Self {
            shell: std::ptr::null_mut(),
            index: LinkGraphID::Invalid,
            cargo: CargoType::INVALID_CARGO,
            last_compression: EconomyDate::from_base(0),
            nodes: NativeVec::new(),
        }
    }

    /// `LinkGraph(CargoType cargo)`: real constructor.
    pub(crate) fn new(cargo: CargoType) -> Self {
        Self {
            shell: std::ptr::null_mut(),
            index: LinkGraphID::Invalid,
            cargo,
            last_compression: economy_date(),
            nodes: NativeVec::new(),
        }
    }

    /// `LinkGraph::Init`: resize the component and fill it with empty nodes and edges. Used when
    /// loading from save games. The component is expected to be empty before.
    pub(crate) fn init(&mut self, size: u32) {
        native_assert!(self.size() == NodeID::from_base(0));
        self.nodes.resize_with(size as usize, || {
            BaseNode::new(TileIndex::INVALID_TILE, StationID::Invalid, 0)
        });
    }

    /// `LinkGraph::ShiftDates`: shift all dates by given interval.
    /// This is useful if the date has been modified with the cheat menu.
    /// `interval` is the number of days to be added or subtracted.
    pub(crate) fn shift_dates(&mut self, interval: EconomyDate) {
        self.last_compression += interval;
        for node1 in 0..self.size().base() {
            let source = &mut self.nodes[usize::from(node1)];
            if source.last_update != EconomyTime::INVALID_DATE {
                source.last_update += interval;
            }
            for edge in &mut self.nodes[usize::from(node1)].edges {
                if edge.last_unrestricted_update != EconomyTime::INVALID_DATE {
                    edge.last_unrestricted_update += interval;
                }
                if edge.last_restricted_update != EconomyTime::INVALID_DATE {
                    edge.last_restricted_update += interval;
                }
            }
        }
    }

    /// `LinkGraph::Compress`.
    pub(crate) fn compress(&mut self) {
        witness::hit(witness::LINKGRAPH_COMPRESS);
        self.last_compression =
            EconomyDate::from_base((economy_date() + self.last_compression).base() / 2);
        for node1 in 0..self.size().base() {
            let node = &mut self.nodes[usize::from(node1)];
            node.supply /= 2;
            for edge in &mut node.edges {
                if edge.capacity > 0 {
                    let new_capacity = 1.max(edge.capacity / 2);
                    if edge.capacity < (1 << 16) {
                        edge.travel_time_sum =
                            edge.travel_time_sum.wrapping_mul(u64::from(new_capacity))
                                / u64::from(edge.capacity);
                    } else if edge.travel_time_sum != 0 {
                        edge.travel_time_sum = 1.max(edge.travel_time_sum / 2);
                    }
                    edge.capacity = new_capacity;
                    edge.usage /= 2;
                }
            }
        }
    }

    /// `LinkGraph::Merge`: merge a link graph with another one; `other` is merged into `graph`
    /// and deleted.
    ///
    /// # Safety
    /// `graph` and `other` are distinct live graphs of the pool.
    #[expect(unsafe_code, reason = "the module's contract over two live graphs")]
    pub(crate) unsafe fn merge(graph: *mut Self, other: *mut Self, services: &Services) {
        witness::hit(witness::LINKGRAPH_MERGE);
        // SAFETY: The module's contract; each borrow ends before the next station call.
        let (age, other_age, first, cargo) = unsafe {
            (
                economy_date() - (*graph).last_compression + 1,
                economy_date() - (*other).last_compression + 1,
                (*graph).size(),
                (*graph).cargo,
            )
        };
        // SAFETY: As above.
        let index = unsafe { (*graph).index };
        // SAFETY: As above.
        for node1 in 0..unsafe { (*other).size().base() } {
            // SAFETY: As above.
            let station = unsafe { (&*other).nodes[usize::from(node1)].station };
            let st = (services.shared().base_station)(station.base());
            // SAFETY: As above.
            let new_node = unsafe { Self::add_node(graph, st, services) };
            // SAFETY: As above; no station call lies inside this borrow.
            unsafe {
                (&mut *graph).nodes[usize::from(new_node.base())].supply =
                    Self::scale((&*other).nodes[usize::from(node1)].supply, age, other_age);
            }
            (services.set_link_graph)(st, cargo.base(), index.base());
            (services.set_node)(st, cargo.base(), new_node.base());

            // SAFETY: As above; the two graphs are distinct.
            let (from, to) = unsafe {
                (
                    &(&*other).nodes[usize::from(node1)],
                    &mut (&mut *graph).nodes[usize::from(new_node.base())],
                )
            };
            for e in &from.edges {
                to.edges.push(BaseEdge::new(NodeID::from_base(
                    first.base().wrapping_add(e.dest_node.base()),
                )));
                let new_edge = to.edges.last_mut().expect("edge was just pushed");
                new_edge.capacity = Self::scale(e.capacity, age, other_age);
                new_edge.usage = Self::scale(e.usage, age, other_age);
                // Scale takes uint, so the uint64_t travel time sum narrows before scaling.
                #[allow(
                    clippy::cast_possible_truncation,
                    reason = "Scale's uint parameter narrows the uint64_t travel_time_sum"
                )]
                let travel_time_sum = e.travel_time_sum as u32;
                new_edge.travel_time_sum = u64::from(Self::scale(travel_time_sum, age, other_age));
            }
        }
        (services.delete_graph)(other);
    }

    /// `LinkGraph::RemoveNode`: remove a node from the link graph by overwriting it with the
    /// last node.
    ///
    /// # Safety
    /// `graph` is a live graph of the pool.
    #[allow(unsafe_code, reason = "the module's contract over a live graph")]
    pub(crate) unsafe fn remove_node(graph: *mut Self, id: NodeID, services: &Services) {
        // SAFETY: The module's contract; the borrow ends before the station call.
        let (last_node, last_station, cargo) = unsafe {
            let g = &*graph;
            native_assert!(id < g.size());
            let last_node = NodeID::from_base(g.size().base().wrapping_sub(1));
            (
                last_node,
                g.nodes[usize::from(last_node.base())].station,
                g.cargo,
            )
        };
        let st = (services.shared().base_station)(last_station.base());
        (services.set_node)(st, cargo.base(), id.base());
        witness::hit(if id == last_node {
            witness::LINKGRAPH_REMOVE_LAST
        } else {
            witness::LINKGRAPH_REMOVE_NONLAST
        });
        // SAFETY: As above; no call lies inside this borrow.
        let nodes = unsafe { &mut (*graph).nodes };
        /* Erase node by swapping with the last element. Node index is referenced
         * directly from station goods entries so the order and position must remain. */
        if id != last_node {
            let (before, after) = nodes.split_at_mut(usize::from(last_node.base()));
            before[usize::from(id.base())].clone_from(&after[0]);
        }
        nodes.pop();
        for n in nodes.iter_mut() {
            /* Find iterator position where an edge to id would be. */
            let first = n.get_edge(id);
            let last = n.edges.partition_point(|edge| !BaseEdge::node_lt(id, edge));
            /* Remove potential node (erasing an empty range is safe). */
            n.edges.edit(|edges| {
                edges.drain(first..last);
            });
            let insert = first;
            /* As the edge list is sorted, a potential edge to last_node will always be the last edge. */
            if n.edges
                .last()
                .is_some_and(|edge| edge.dest_node == last_node)
            {
                /* Change dest ID and move into the spot of the deleted edge. */
                n.edges
                    .last_mut()
                    .expect("last edge exists from check above")
                    .dest_node = id;
                let edge = *n.edges.last().expect("last edge exists from check above");
                n.edges.insert(insert, edge);
                n.edges.pop();
            }
        }
    }

    /// `LinkGraph::AddNode`: add a node for the station `st` to the component, with the
    /// station's location, ID and acceptance of the graph's cargo. Returns the new node's ID.
    ///
    /// # Safety
    /// `graph` is a live graph and `st` a live station.
    #[allow(unsafe_code, reason = "the module's contract over a live graph")]
    pub(crate) unsafe fn add_node(
        graph: *mut Self,
        st: *mut BaseStation,
        services: &Services,
    ) -> NodeID {
        // SAFETY: The module's contract; one field-sized read.
        let cargo = unsafe { (*graph).cargo };
        let xy = crate::base_station_base::xy(st);
        let index = crate::base_station_base::index(services, st);
        let owner = (services.station().owner)(st);
        // SAFETY: The live station's owner; one field-sized read of its goods entry.
        let acceptance = unsafe {
            crate::station_service::CargoFields::status(crate::station_service::goods(owner, cargo))
        }
        .test(crate::station_base::goods_entry::State::Acceptance);

        // SAFETY: The module's contract; no call lies inside this borrow.
        let graph = unsafe { &mut *graph };
        let new_node = graph.size();
        graph
            .nodes
            .push(BaseNode::new(xy, index, u32::from(acceptance)));
        new_node
    }

    /// `LinkGraph::Size`: get the current size of the component.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Size casts the vector's size to NodeID"
    )]
    pub(crate) fn size(&self) -> NodeID {
        NodeID::from_base(self.nodes.len() as u16)
    }

    /// `LinkGraph::LastCompression`: get date of last compression.
    pub(crate) fn last_compression(&self) -> EconomyDate {
        self.last_compression
    }

    /// `LinkGraph::Monthly`: scale a value to its monthly equivalent, based on last compression.
    pub(crate) fn monthly(&self, base: u32) -> u32 {
        base.wrapping_mul(30)
            / (economy_date() - self.last_compression + 1)
                .base()
                .cast_unsigned()
    }
}

// The exports serve C++: the shell's constructors, destructor and loader, and the facade
// methods a kept native fixture calls. Each builds the typed values and calls the member.

/// `LinkGraph()`, the record behind the save/load shell.
#[allow(unsafe_code, reason = "the export's unmangled name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_live_graph_new_empty() -> *mut LinkGraph {
    Box::into_raw(Box::new(LinkGraph::new_empty()))
}
/// `LinkGraph(CargoType cargo)`, the record behind a new shell.
#[allow(unsafe_code, reason = "the export's unmangled name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_live_graph_new(cargo: CargoType) -> *mut LinkGraph {
    Box::into_raw(Box::new(LinkGraph::new(cargo)))
}
/// The shell's destructor releases its record.
///
/// # Safety
/// `graph` came from one of the two constructors and has no other owner.
#[allow(unsafe_code, reason = "releasing the shell's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_graph_delete(graph: *mut LinkGraph) {
    // SAFETY: This function's contract.
    drop(unsafe { Box::from_raw(graph) });
}
/// `LinkGraph::Init`.
///
/// # Safety
/// The module's contract.
#[allow(unsafe_code, reason = "the module's contract over a live graph")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_graph_init(graph: *mut LinkGraph, size: u32) {
    // SAFETY: This function's contract.
    unsafe { &mut *graph }.init(size);
}
/// `LinkGraph::ShiftDates`, for the `stations` scenario's graph probe.
///
/// # Safety
/// The module's contract.
#[allow(unsafe_code, reason = "the module's contract over a live graph")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_graph_shift(graph: *mut LinkGraph, interval: i32) {
    // SAFETY: This function's contract.
    unsafe { &mut *graph }.shift_dates(EconomyDate::from_base(interval));
}
/// `LinkGraph::Compress`, for the `stations` scenario's graph probe.
///
/// # Safety
/// The module's contract.
#[allow(unsafe_code, reason = "the module's contract over a live graph")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_graph_compress(graph: *mut LinkGraph) {
    // SAFETY: This function's contract.
    unsafe { &mut *graph }.compress();
}
/// `LinkGraph::Scale`, for the `stations` scenario's graph probe.
#[allow(unsafe_code, reason = "the export's unmangled name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_live_graph_scale(val: u32, target_age: i32, orig_age: i32) -> u32 {
    LinkGraph::scale(
        val,
        EconomyDate::from_base(target_age),
        EconomyDate::from_base(orig_age),
    )
}
/// `LinkGraph::Monthly`.
///
/// # Safety
/// The module's contract.
#[allow(unsafe_code, reason = "the module's contract over a live graph")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_graph_monthly(
    graph: *const LinkGraph,
    base: u32,
) -> u32 {
    // SAFETY: This function's contract.
    unsafe { &*graph }.monthly(base)
}
/// `BaseNode::UpdateSupply`, for the `stations` scenario's graph probe.
///
/// # Safety
/// The module's contract; `id` names a node of `graph`.
#[allow(unsafe_code, reason = "the module's contract over a live graph")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_node_update_supply(
    graph: *mut LinkGraph,
    id: u16,
    supply: u32,
) {
    // SAFETY: This function's contract.
    unsafe { &mut *graph }.nodes[usize::from(id)].update_supply(supply);
}
/// `BaseNode::UpdateEdge`, for the `stations` scenario's graph probe.
///
/// # Safety
/// The module's contract; `id` names a node of `graph`.
#[allow(unsafe_code, reason = "the module's contract over a live graph")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_node_update_edge(
    graph: *mut LinkGraph,
    id: u16,
    to: u16,
    capacity: u32,
    usage: u32,
    travel_time: u32,
    modes: u8,
) {
    // SAFETY: This function's contract.
    unsafe { &mut *graph }.nodes[usize::from(id)].update_edge(
        NodeID::from_base(to),
        capacity,
        usage,
        travel_time,
        EdgeUpdateModes::from_base(modes),
    );
}
/// `BaseNode::AddEdge`, for the `stations` scenario's graph probe.
///
/// # Safety
/// The module's contract; `id` names a node of `graph`.
#[allow(unsafe_code, reason = "the module's contract over a live graph")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_node_add_edge(
    graph: *mut LinkGraph,
    id: u16,
    to: u16,
    capacity: u32,
    usage: u32,
    travel_time: u32,
    modes: u8,
) {
    // SAFETY: This function's contract.
    unsafe { &mut *graph }.nodes[usize::from(id)].add_edge(
        NodeID::from_base(to),
        capacity,
        usage,
        travel_time,
        EdgeUpdateModes::from_base(modes),
    );
}
/// The loader's `edges.emplace_back()` of a node: a new edge with no destination yet.
///
/// # Safety
/// The module's contract; `id` names a node of `graph`. The edge is borrowed until the next
/// call that changes that node's edges.
#[allow(unsafe_code, reason = "the module's contract over a live graph")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_node_append_edge(
    graph: *mut LinkGraph,
    id: u16,
) -> *mut BaseEdge {
    // SAFETY: This function's contract.
    let edges = &mut unsafe { &mut *graph }.nodes[usize::from(id)].edges;
    edges.push(BaseEdge::new(NodeID::INVALID_NODE));
    edges.last_mut().expect("edge was just pushed")
}
/// `BaseEdge::BaseEdge`, for an edge C++ holds.
///
/// # Safety
/// `edge` is writable storage for one edge.
#[allow(unsafe_code, reason = "constructing an edge in C++ storage")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_edge_init(edge: *mut BaseEdge, dest_node: u16) {
    // SAFETY: This function's contract.
    unsafe {
        edge.write(BaseEdge::new(NodeID::from_base(dest_node)));
    }
}
/// `LinkGraph::Merge`, for the `stations` scenario's graph probe.
///
/// # Safety
/// The contract of [`LinkGraph::merge`].
#[allow(unsafe_code, reason = "the module's contract over two live graphs")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_graph_merge(
    graph: *mut LinkGraph,
    other: *mut LinkGraph,
    services: *const Services,
) {
    // SAFETY: This function's contract; the table lives for the process.
    unsafe { LinkGraph::merge(graph, other, &*services) }
}
/// `LinkGraph::RemoveNode`, for the `stations` scenario's graph probe.
///
/// # Safety
/// The contract of [`LinkGraph::remove_node`].
#[allow(unsafe_code, reason = "the module's contract over a live graph")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_graph_remove(
    graph: *mut LinkGraph,
    id: u16,
    services: *const Services,
) {
    // SAFETY: This function's contract; the table lives for the process.
    unsafe { LinkGraph::remove_node(graph, NodeID::from_base(id), &*services) }
}
/// `LinkGraph::AddNode`, for the `stations` scenario's graph probe.
///
/// # Safety
/// The contract of [`LinkGraph::add_node`].
#[allow(unsafe_code, reason = "the module's contract over a live graph")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_live_graph_add_station(
    graph: *mut LinkGraph,
    st: *const BaseStation,
    services: *const Services,
) -> u16 {
    // SAFETY: This function's contract; the table lives for the process.
    unsafe { LinkGraph::add_node(graph, st.cast_mut(), &*services) }.base()
}

/// Typed native leaves over the graph pool and the station goods entries' membership fields,
/// which C++ stores.
#[repr(C)]
pub struct Services {
    /// The live graph pool's descriptor.
    pub pool: *const *const crate::pool::PoolDescriptor,
    /// `st->index`.
    pub station_id: extern "C" fn(*const BaseStation) -> u16,
    /// `delete lg`.
    pub delete_graph: extern "C" fn(*mut LinkGraph),
    /// `st->goods[cargo].link_graph`.
    pub graph_id: extern "C" fn(*mut BaseStation, u8) -> u16,
    /// `st->goods[cargo].node`.
    pub node: extern "C" fn(*mut BaseStation, u8) -> u16,
    /// `st->goods[cargo].link_graph = id`.
    pub set_link_graph: extern "C" fn(*mut BaseStation, u8, u16),
    /// `st->goods[cargo].node = node`.
    pub set_node: extern "C" fn(*mut BaseStation, u8, u16),
    /// `new LinkGraph(cargo)`.
    pub allocate: extern "C" fn(u8) -> *mut LinkGraph,
    /// `new (LinkGraphID(index)) LinkGraph()`, for the loader, which has checked the index
    /// against the pool's end and its slot first.
    pub allocate_at: extern "C" fn(u16) -> *mut LinkGraph,
    /// The shared table, for `Station::Get` and the station tables.
    pub shared: *const crate::services::Services,
}
/// Typed view of the single shared pool; private snapshots are never in its slots.
pub(crate) type Pool = crate::pool::TypedPool<LinkGraphID, LinkGraph, NativeGraph>;
impl Services {
    /// The live graph pool, read in place.
    #[allow(unsafe_code, reason = "the binding's stable native descriptor member")]
    pub(crate) fn pool(&self) -> Pool {
        // SAFETY: The binding points at the actual stable native descriptor member, not a copy.
        unsafe { Pool::from_descriptor(*self.pool) }
    }
    /// `LinkGraph::GetIfValid(id)`'s record, or null.
    #[allow(unsafe_code, reason = "the binding's stable native descriptor member")]
    pub(crate) fn get(&self, id: LinkGraphID) -> *mut LinkGraph {
        // SAFETY: As above.
        unsafe { self.pool().record(id) }
    }
    /// The shared table.
    #[allow(unsafe_code, reason = "the process-lifetime shared table")]
    pub(crate) fn shared(&self) -> &crate::services::Services {
        // SAFETY: The table binds the process-lifetime shared table.
        unsafe { &*self.shared }
    }
    /// The station table, which resolves a station's owner.
    #[allow(unsafe_code, reason = "the process-lifetime station tables")]
    fn station(&self) -> &crate::station_service::World {
        // SAFETY: The shared table's catchment and station tables live for the process.
        unsafe { &*(*(self.shared().station_catchment)()).station }
    }
}

/// `LinkGraph::GetIfValid(st->goods[cargo].link_graph)`.
pub(crate) fn station_graph(
    st: *mut BaseStation,
    cargo: CargoType,
    services: &Services,
) -> *mut LinkGraph {
    services.get(LinkGraphID::from_base((services.graph_id)(
        st,
        cargo.base(),
    )))
}

/// `ge.link_graph = lg->index; ge.node = lg->AddNode(st);` of `IncreaseStats` and
/// `UpdateStationWaiting`, the two stores in the original's order.
///
/// # Safety
/// `graph` is a live graph and `st` a live station.
#[expect(unsafe_code, reason = "the module's contract over a live graph")]
pub(crate) unsafe fn join(graph: *mut LinkGraph, st: *mut BaseStation, services: &Services) {
    // SAFETY: The module's contract; field-sized reads.
    let (cargo, index) = unsafe { ((*graph).cargo, (*graph).index) };
    (services.set_link_graph)(st, cargo.base(), index.base());
    // SAFETY: This function's contract.
    let node = unsafe { LinkGraph::add_node(graph, st, services) };
    (services.set_node)(st, cargo.base(), node.base());
}

/// `UpdateStationAcceptance`'s `SetDemand` call: `(*LinkGraph::Get(ge.link_graph))[ge.node]`
/// takes the acceptance of a station in a link graph.
///
/// # Safety
/// `st` is a live station.
#[allow(unsafe_code, reason = "the module's contract over a live graph")]
pub(crate) unsafe fn station_demand(
    st: *mut BaseStation,
    cargo: CargoType,
    demand: u32,
    services: &Services,
) {
    let lg = station_graph(st, cargo, services);
    if !lg.is_null() {
        let node = (services.node)(st, cargo.base());
        // SAFETY: The station's live graph; no call lies inside this borrow.
        unsafe { &mut *lg }.nodes[usize::from(node)].set_demand(demand);
    }
}

/// The link-graph tail of `UpdateStationWaiting`: the station's graph, created and joined if
/// it has none, takes the supply.
///
/// # Safety
/// `st` is a live station.
#[expect(unsafe_code, reason = "the module's contract over a live graph")]
pub(crate) unsafe fn station_supply(
    st: *mut BaseStation,
    cargo: CargoType,
    amount: u32,
    services: &Services,
    schedule: &crate::linkgraph_schedule::Services,
) {
    let mut lg = std::ptr::null_mut();
    let id = LinkGraphID::from_base((services.graph_id)(st, cargo.base()));
    if id == LinkGraphID::Invalid {
        // SAFETY: The binding's live pool descriptor.
        if unsafe { services.pool().can_allocate(1) } {
            lg = (services.allocate)(cargo.base());
            crate::linkgraph_schedule::queue(schedule, lg);
            // SAFETY: The newly allocated live graph and the live station.
            unsafe { join(lg, st, services) };
        } else {
            debug!(misc, 0, "Can't allocate link graph");
        }
    } else {
        lg = services.get(id);
    }
    if !lg.is_null() {
        let node = (services.node)(st, cargo.base());
        // SAFETY: The station's live graph; no call lies inside this borrow.
        unsafe { &mut *lg }.nodes[usize::from(node)].update_supply(amount);
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDLiveGraphServices" ["station_service"] => Services {
        pool, station_id, delete_graph, graph_id, node, set_link_graph, set_node, allocate,
        allocate_at, shared,
    };
}

#[cfg(test)]
mod tests {
    use super::{BaseEdge, LinkGraph};
    use crate::linkgraph_type::{EdgeUpdateMode, EdgeUpdateModes, NodeID};
    use crate::services_assert::isolate_test_exit;

    /// A graph of two nodes with an edge from the first to the second of the given capacity
    /// and usage, built through the constructors.
    fn graph(capacity: u32, usage: u32) -> LinkGraph {
        let mut graph = LinkGraph::new_empty();
        graph.init(2);
        graph.nodes[0].add_edge(
            NodeID::from_base(1),
            capacity,
            usage,
            0,
            EdgeUpdateModes::from_element(EdgeUpdateMode::Unrestricted),
        );
        graph
    }

    #[test]
    fn update_edge_without_capacity_takes_the_native_assertion() {
        if isolate_test_exit(
            "linkgraph::live::tests::update_edge_without_capacity_takes_the_native_assertion",
        ) {
            return;
        }
        graph(1, 0).nodes[0].update_edge(
            NodeID::from_base(1),
            0,
            0,
            0,
            EdgeUpdateModes::from_element(EdgeUpdateMode::Increase),
        );
    }

    #[test]
    fn update_edge_with_usage_above_capacity_takes_the_native_assertion() {
        if isolate_test_exit(
            "linkgraph::live::tests::update_edge_with_usage_above_capacity_takes_the_native_assertion",
        ) {
            return;
        }
        // No edge exists yet, so only `UpdateEdge`'s own assertion stands before `AddEdge`.
        let mut graph = LinkGraph::new_empty();
        graph.init(2);
        graph.nodes[0].update_edge(
            NodeID::from_base(1),
            1,
            2,
            0,
            EdgeUpdateModes::from_element(EdgeUpdateMode::Increase),
        );
    }

    #[test]
    fn add_edge_to_an_existing_destination_takes_the_native_assertion() {
        if isolate_test_exit(
            "linkgraph::live::tests::add_edge_to_an_existing_destination_takes_the_native_assertion",
        ) {
            return;
        }
        graph(1, 0).nodes[0].add_edge(
            NodeID::from_base(1),
            1,
            0,
            0,
            EdgeUpdateModes::from_element(EdgeUpdateMode::Increase),
        );
    }

    #[test]
    #[allow(unsafe_code, reason = "removes a node of a graph the test owns")]
    fn remove_node_past_the_end_takes_the_native_assertion() {
        if isolate_test_exit(
            "linkgraph::live::tests::remove_node_past_the_end_takes_the_native_assertion",
        ) {
            return;
        }
        let mut graph = graph(1, 0);
        // The assertion comes before the first station call, so no table entry is reached.
        // SAFETY: A graph the test owns.
        unsafe {
            LinkGraph::remove_node(
                &raw mut graph,
                NodeID::from_base(2),
                &crate::test_tables::LINK_GRAPHS,
            );
        }
    }

    #[test]
    fn init_of_a_graph_with_nodes_takes_the_native_assertion() {
        if isolate_test_exit(
            "linkgraph::live::tests::init_of_a_graph_with_nodes_takes_the_native_assertion",
        ) {
            return;
        }
        graph(1, 0).init(1);
    }

    #[test]
    fn edge_update_without_capacity_takes_the_native_assertion() {
        if isolate_test_exit(
            "linkgraph::live::tests::edge_update_without_capacity_takes_the_native_assertion",
        ) {
            return;
        }
        BaseEdge::new(NodeID::from_base(1)).update(
            1,
            0,
            0,
            EdgeUpdateModes::from_element(EdgeUpdateMode::Increase),
        );
    }

    #[test]
    fn edge_update_with_usage_above_capacity_takes_the_native_assertion() {
        if isolate_test_exit(
            "linkgraph::live::tests::edge_update_with_usage_above_capacity_takes_the_native_assertion",
        ) {
            return;
        }
        graph(1, 0).nodes[0].edges[0].update(
            1,
            2,
            0,
            EdgeUpdateModes::from_element(EdgeUpdateMode::Increase),
        );
    }
}
