/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The link graph handlers a job's worker runs: `demands.cpp`, `mcf.cpp` and `flowmapper.cpp`,
//! over the job's annotations ([`job::Job`]).

pub(crate) mod job;
pub(crate) mod live;
pub(crate) mod overlay;
pub(crate) mod refresh;

use crate::cargotype::{CargoClass, CargoClasses};
use crate::linkgraph_type::{DistributionType, NodeID};
use crate::map_func::Map;
use crate::services_assert::native_assert;
use crate::station_type::StationID;
use crate::timer_game_calendar::CalendarTime;
use crate::timer_game_tick::DAY_TICKS;
use job::{Job, NodeAnnotation, Path, PathRef, Paths};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The map whose dimensions the worker observed at its entry.
fn map(job: &Job) -> Map {
    Map::from_log_x((job.map_max_x + 1).ilog2())
}

/// `typedef std::queue<NodeID> NodeList`.
type NodeList = VecDeque<NodeID>;

/// `Scaler`: scale various things according to symmetric/asymmetric distribution.
struct Scaler;

impl Scaler {
    /// `Scaler::SetDemands`: set the demands between two nodes using the given base demand. In
    /// asymmetric mode this only sets demand in the "forward" direction.
    fn set_demands(job: &mut Job, from_id: NodeID, to_id: NodeID, demand_forw: u32) {
        job.node(from_id).deliver_supply(to_id, demand_forw);
    }
}

/// The scaler a `DemandCalculator::CalcDemand` instantiation takes.
trait Tscaler {
    /// `AddNode`: count a node's supply into the sum of supplies.
    fn add_node(&mut self, node: &NodeAnnotation);
    /// `SetDemandPerNode`: calculate the mean demand per node using the sum of supplies.
    fn set_demand_per_node(&mut self, num_demands: u32);
    /// `EffectiveSupply`: get the effective supply of one node towards another one.
    fn effective_supply(&self, from: &NodeAnnotation, to: &NodeAnnotation) -> u32;
    /// `HasDemandLeft`: check if there is any acceptance left for this node.
    fn has_demand_left(&self, to: &NodeAnnotation) -> bool;
    /// `SetDemands`: set the demands between two nodes using the given base demand.
    fn set_demands(&self, job: &mut Job, from_id: NodeID, to_id: NodeID, demand_forw: u32);
}

/// `SymmetricScaler`: scaler for symmetric distribution.
struct SymmetricScaler {
    /// Size modifier. Determines how much demands increase with the supply of the remote
    /// station.
    mod_size: u32,
    /// Sum of all supplies in the component.
    supply_sum: u32,
    /// Mean demand associated with each node.
    demand_per_node: u32,
}

impl SymmetricScaler {
    /// `SymmetricScaler::SymmetricScaler`: `mod_size` is the size modifier to be used.
    /// Determines how much demands increase with the supply of the remote station.
    fn new(mod_size: u32) -> Self {
        Self {
            mod_size,
            supply_sum: 0,
            demand_per_node: 0,
        }
    }
}

impl Tscaler for SymmetricScaler {
    fn add_node(&mut self, node: &NodeAnnotation) {
        self.supply_sum = self.supply_sum.wrapping_add(node.base.supply);
    }

    fn set_demand_per_node(&mut self, num_demands: u32) {
        self.demand_per_node = (self.supply_sum / num_demands).max(1);
    }

    /// In symmetric distribution the supply of the other node is weighed in.
    fn effective_supply(&self, from: &NodeAnnotation, to: &NodeAnnotation) -> u32 {
        (from
            .base
            .supply
            .wrapping_mul(1.max(to.base.supply))
            .wrapping_mul(self.mod_size)
            / 100
            / self.demand_per_node)
            .max(1)
    }

    /// In symmetric distribution nodes only accept anything if they also supply something. So
    /// if `undelivered_supply == 0` at the node there isn't any demand left either.
    fn has_demand_left(&self, to: &NodeAnnotation) -> bool {
        (to.base.supply == 0 || to.undelivered_supply > 0) && to.base.demand > 0
    }

    /// `SymmetricScaler::SetDemands`: in symmetric mode this sets demands in both directions.
    fn set_demands(&self, job: &mut Job, from_id: NodeID, to_id: NodeID, mut demand_forw: u32) {
        if job.node(from_id).base.demand > 0 {
            let mut demand_back = demand_forw.wrapping_mul(self.mod_size) / 100;
            let undelivered = job.node(to_id).undelivered_supply;
            if demand_back > undelivered {
                demand_back = undelivered;
                demand_forw = 1.max(demand_back.wrapping_mul(100) / self.mod_size);
            }
            Scaler::set_demands(job, to_id, from_id, demand_back);
        }

        Scaler::set_demands(job, from_id, to_id, demand_forw);
    }
}

/// `AsymmetricScaler`: a scaler for asymmetric distribution.
struct AsymmetricScaler;

impl Tscaler for AsymmetricScaler {
    /// Nothing to do here.
    fn add_node(&mut self, _: &NodeAnnotation) {}

    /// Nothing to do here.
    fn set_demand_per_node(&mut self, _: u32) {}

    fn effective_supply(&self, from: &NodeAnnotation, _: &NodeAnnotation) -> u32 {
        from.base.supply
    }

    /// In asymmetric distribution nodes always accept as long as their demand > 0.
    fn has_demand_left(&self, to: &NodeAnnotation) -> bool {
        to.base.demand > 0
    }

    fn set_demands(&self, job: &mut Job, from_id: NodeID, to_id: NodeID, demand_forw: u32) {
        Scaler::set_demands(job, from_id, to_id, demand_forw);
    }
}

/// `DemandCalculator`: calculate the demands. This class has a state, but is recreated for each
/// call to of `DemandHandler::Run`.
pub(crate) struct DemandCalculator {
    /// Base distance for scaling purposes.
    base_distance: i32,
    /// Distance modifier, determines how much demands decrease with distance.
    mod_dist: i32,
    /// Accuracy of the calculation.
    accuracy: i32,
}

impl DemandCalculator {
    /// `DemandCalculator::CalcDemand`: do the actual demand calculation, called from
    /// constructor.
    fn calc_demand<S: Tscaler>(&self, job: &mut Job, mut scaler: S) {
        /// `divisor_scale`.
        const DIVISOR_SCALE: i32 = 16;

        let mut supplies = NodeList::new();
        let mut demands = NodeList::new();
        let mut num_supplies = 0_u32;
        let mut num_demands = 0_u32;

        for node in (0..job.size().base()).map(NodeID::from_base) {
            scaler.add_node(job.node(node));
            if job.node(node).base.supply > 0 {
                supplies.push_back(node);
                num_supplies += 1;
            }
            if job.node(node).base.demand > 0 {
                demands.push_back(node);
                num_demands += 1;
            }
        }

        if num_supplies == 0 || num_demands == 0 {
            return;
        }

        /* Mean acceptance attributed to each node. If the distribution is
         * symmetric this is relative to remote supply, otherwise it is
         * relative to remote demand. */
        scaler.set_demand_per_node(num_demands);
        let mut chance = 0_u32;

        while !supplies.is_empty() && !demands.is_empty() {
            let from_id = supplies.pop_front().expect("supplies non-empty");

            let mut i = 0;
            while i < num_demands {
                native_assert!(!demands.is_empty());
                let to_id = demands.pop_front().expect("demands non-empty");
                if from_id == to_id {
                    /* Only one node with supply and demand left */
                    if demands.is_empty() && supplies.is_empty() {
                        return;
                    }

                    demands.push_back(to_id);
                    i += 1;
                    continue;
                }

                let supply = scaler
                    .effective_supply(
                        &job.nodes[usize::from(from_id.base())],
                        &job.nodes[usize::from(to_id.base())],
                    )
                    .cast_signed();
                native_assert!(supply > 0);

                let mut scaled_distance = self.base_distance;
                if self.mod_dist > 0 {
                    let distance = map(job)
                        .distance_max_plus_manhattan(
                            job.nodes[usize::from(from_id.base())].base.xy,
                            job.nodes[usize::from(to_id.base())].base.xy,
                        )
                        .cast_signed();
                    /* Scale distance around base_distance by (mod_dist * (100 / 1024)).
                     * mod_dist may be > 1024, so clamp result to be non-negative */
                    scaled_distance = 0.max(
                        self.base_distance.wrapping_add(
                            distance
                                .wrapping_sub(self.base_distance)
                                .wrapping_mul(self.mod_dist)
                                / 1024,
                        ),
                    );
                }

                /* Scale the accuracy by distance around accuracy / 2 */
                let divisor = DIVISOR_SCALE.wrapping_add(
                    self.accuracy
                        .wrapping_mul(scaled_distance)
                        .wrapping_mul(DIVISOR_SCALE)
                        / self.base_distance.wrapping_mul(2),
                );
                native_assert!(divisor >= DIVISOR_SCALE);

                let mut demand_forw = 0_u32;
                if divisor <= supply.wrapping_mul(DIVISOR_SCALE) {
                    /* At first only distribute demand if
                     * effective supply / accuracy divisor >= 1
                     * Others are too small or too far away to be considered. */
                    demand_forw = (supply.wrapping_mul(DIVISOR_SCALE) / divisor).cast_unsigned();
                } else {
                    chance = chance.wrapping_add(1);
                    if chance
                        > self
                            .accuracy
                            .cast_unsigned()
                            .wrapping_mul(num_demands)
                            .wrapping_mul(num_supplies)
                    {
                        /* After some trying, if there is still supply left, distribute
                         * demand also to other nodes. */
                        demand_forw = 1;
                    }
                }

                demand_forw = demand_forw.min(job.node(from_id).undelivered_supply);

                scaler.set_demands(job, from_id, to_id, demand_forw);

                if scaler.has_demand_left(job.node(to_id)) {
                    demands.push_back(to_id);
                } else {
                    num_demands -= 1;
                }

                if job.node(from_id).undelivered_supply == 0 {
                    break;
                }
                i += 1;
            }

            if job.node(from_id).undelivered_supply != 0 {
                supplies.push_back(from_id);
            } else {
                num_supplies -= 1;
            }
        }
    }

    /// `DemandCalculator::DemandCalculator`: create the `DemandCalculator` and immediately do
    /// the calculation.
    pub(crate) fn new(job: &mut Job) -> Self {
        let m = map(job);
        let base_distance = crate::math::int_sqrt(
            m.distance_max_plus_manhattan(m.tile_xy(0, 0), m.tile_xy(job.map_max_x, job.map_max_y)),
        )
        .cast_signed();
        let settings = job.settings();

        let mut this = Self {
            base_distance,
            accuracy: i32::from(settings.accuracy),
            mod_dist: i32::from(settings.demand_distance),
        };
        // The members the switch reads, before the calculation borrows the job.
        let distribution_type = settings.get_distribution_type(job.cargo_classes);
        let demand_size = settings.demand_size;
        if this.mod_dist > 100 {
            /* Increase effect of mod_dist > 100.
             * Quadratic:
             *   100 --> 100
             *   150 --> 308
             *   200 --> 933
             *   255 --> 2102
             */
            let over100 = this.mod_dist - 100;
            this.mod_dist = 100 + ((over100 * over100) / 12);
        }

        match distribution_type {
            DistributionType::DT_SYMMETRIC => {
                this.calc_demand(job, SymmetricScaler::new(u32::from(demand_size)));
            }
            DistributionType::DT_ASYMMETRIC => {
                this.calc_demand(job, AsymmetricScaler);
            }
            _ => { /* Nothing to do. */ }
        }
        this
    }
}

/// `typedef std::vector<Path *> PathVector`.
type PathVector = Vec<Option<PathRef>>;

/// The annotation a `MultiCommodityFlow::Dijkstra` instantiation rates paths by.
trait Tannotation {
    /// The value `GetAnnotation` returns, with the node ID, in the order of the annotation's
    /// `Comparator`: the set's first element is the best.
    type Key: Ord + Copy;

    /// `UpdateAnnotation`: update the cached annotation value.
    fn update_annotation(path: &mut Path);

    /// `GetAnnotation` with the node: the key the comparator orders `path` by.
    fn key(path: &Path) -> Self::Key;

    /// `IsBetter`: determines if an extension to the given path with the given parameters is
    /// better than this path. `free_cap` is the capacity of the new edge to be added to `base`
    /// and `dist` the distance of the new edge. True if base + the new edge would be better than
    /// the path associated with this annotation.
    fn is_better(this: &Path, base: &Path, cap: u32, free_cap: i32, dist: u32) -> bool;
}

/// `DistanceAnnotation`: distance-based annotation for use in the Dijkstra algorithm. This is
/// close to the original meaning of "annotation" in this context. Paths are rated according to
/// the sum of distances of their edges.
struct DistanceAnnotation;

impl Tannotation for DistanceAnnotation {
    /// `DistanceAnnotation::Comparator` orders by `!Greater<uint>`: the distance, then the node,
    /// both ascending.
    type Key = (u32, NodeID);

    fn update_annotation(_: &mut Path) {}

    fn key(path: &Path) -> Self::Key {
        (path.distance, path.get_node())
    }

    fn is_better(this: &Path, base: &Path, _: u32, free_cap: i32, dist: u32) -> bool {
        /* If any of the paths is disconnected, the other one is better. If both
         * are disconnected, this path is better.*/
        if base.distance == u32::MAX {
            return false;
        } else if this.distance == u32::MAX {
            return true;
        }

        if free_cap > 0 && base.free_capacity > 0 {
            /* If both paths have capacity left, compare their distances.
             * If the other path has capacity left and this one hasn't, the
             * other one's better (thus, return true). */
            if this.free_capacity > 0 {
                base.distance.wrapping_add(dist) < this.distance
            } else {
                true
            }
        } else {
            /* If the other path doesn't have capacity left, but this one has,
             * the other one is worse (thus, return false).
             * If both paths are out of capacity, do the regular distance
             * comparison. */
            if this.free_capacity > 0 {
                false
            } else {
                base.distance.wrapping_add(dist) < this.distance
            }
        }
    }
}

/// `CapacityAnnotation`: capacity-based annotation for use in the Dijkstra algorithm. This
/// annotation rates paths according to the maximum capacity of their edges. The Dijkstra
/// algorithm still gives meaningful results like this as the capacity of a path can only
/// decrease or stay the same if you add more edges.
struct CapacityAnnotation;

impl Tannotation for CapacityAnnotation {
    /// `CapacityAnnotation::Comparator` orders by `Greater<int>`: the capacity ratio
    /// `UpdateAnnotation` caches, then the node, both descending.
    type Key = (std::cmp::Reverse<i32>, std::cmp::Reverse<NodeID>);

    fn update_annotation(path: &mut Path) {
        path.cached_annotation = path.get_capacity_ratio();
    }

    fn key(path: &Path) -> Self::Key {
        (
            std::cmp::Reverse(path.cached_annotation),
            std::cmp::Reverse(path.get_node()),
        )
    }

    fn is_better(this: &Path, base: &Path, cap: u32, free_cap: i32, dist: u32) -> bool {
        let min_cap =
            Path::get_capacity_ratio_of(base.free_capacity.min(free_cap), base.capacity.min(cap));
        let this_cap = this.get_capacity_ratio();
        if min_cap == this_cap {
            /* If the capacities are the same and the other path isn't disconnected
             * choose the shorter path. */
            if base.distance == u32::MAX {
                false
            } else {
                base.distance.wrapping_add(dist) < this.distance
            }
        } else {
            min_cap > this_cap
        }
    }
}

/// The edge iterator a `MultiCommodityFlow::Dijkstra` instantiation takes, for each borrow of
/// the job's nodes.
trait Tedge {
    /// The iterator over nodes borrowed for `'a`.
    type Iterator<'a>: TedgeIterator<'a>;
}

/// An edge iterator over the job's nodes.
trait TedgeIterator<'a> {
    /// The iterator's constructor.
    fn new(nodes: &'a [NodeAnnotation<'a>]) -> Self;
    /// `SetNode`: setup the node to start iterating at.
    fn set_node(&mut self, source: NodeID, node: NodeID);
    /// `Next`: the next node an edge leads to, or `INVALID_NODE`.
    fn next(&mut self) -> NodeID;
}

/// `GraphEdgeIterator`: iterator class for getting the edges of a node in the order of its edge
/// annotations.
struct GraphEdgeIterator<'a> {
    /// Job being executed.
    nodes: &'a [NodeAnnotation<'a>],
    /// Iterator pointing to current edge.
    i: std::slice::Iter<'a, job::EdgeAnnotation<'a>>,
}

impl Tedge for GraphEdgeIterator<'_> {
    type Iterator<'a> = GraphEdgeIterator<'a>;
}

impl<'a> TedgeIterator<'a> for GraphEdgeIterator<'a> {
    fn new(nodes: &'a [NodeAnnotation<'a>]) -> Self {
        Self {
            nodes,
            i: [].iter(),
        }
    }

    fn set_node(&mut self, _: NodeID, node: NodeID) {
        self.i = self.nodes[usize::from(node.base())].edges.iter();
    }

    /// Retrieve the ID of the node the next edge points to.
    fn next(&mut self) -> NodeID {
        self.i
            .next()
            .map_or(NodeID::INVALID_NODE, |edge| edge.base.dest_node)
    }
}

/// `FlowEdgeIterator`: iterator class for getting edges from a `FlowStatMap`.
struct FlowEdgeIterator<'a> {
    /// Link graph job we're working with.
    nodes: &'a [NodeAnnotation<'a>],
    /// Lookup table for getting `NodeID`s from `StationID`s.
    station_to_node: Vec<NodeID>,
    /// Current iterator in the shares map; `None` is `FlowStat::empty_sharesmap`'s.
    it: Option<std::collections::btree_map::Values<'a, u32, StationID>>,
}

impl Tedge for FlowEdgeIterator<'_> {
    type Iterator<'a> = FlowEdgeIterator<'a>;
}

impl<'a> TedgeIterator<'a> for FlowEdgeIterator<'a> {
    fn new(nodes: &'a [NodeAnnotation<'a>]) -> Self {
        let mut station_to_node = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            let st = usize::from(node.base.station.base());
            if st >= station_to_node.len() {
                station_to_node.resize(st + 1, NodeID::from_base(0));
            }
            #[allow(clippy::cast_possible_truncation, reason = "the loop's NodeID counter")]
            {
                station_to_node[st] = NodeID::from_base(i as u16);
            }
        }
        Self {
            nodes,
            station_to_node,
            it: None,
        }
    }

    /// `source` is the root of the current path tree, `node` the current node to be checked
    /// for outgoing flows.
    fn set_node(&mut self, source: NodeID, node: NodeID) {
        let flows = &self.nodes[usize::from(node.base())].flows;
        self.it = flows
            .find(self.nodes[usize::from(source.base())].base.station)
            .map(|flow| flow.get_shares().values());
    }

    /// Get the next node for which a flow exists.
    fn next(&mut self) -> NodeID {
        self.it
            .as_mut()
            .and_then(Iterator::next)
            .map_or(NodeID::INVALID_NODE, |via| {
                self.station_to_node[usize::from(via.base())]
            })
    }
}

/// `MultiCommodityFlow`: multi-commodity flow calculating base class.
struct MultiCommodityFlow {
    /// Maximum saturation for edges.
    max_saturation: u32,
}

impl MultiCommodityFlow {
    /// `MultiCommodityFlow::MultiCommodityFlow`.
    fn new(job: &Job) -> Self {
        Self {
            max_saturation: u32::from(job.settings().short_path_saturation),
        }
    }

    /// `MultiCommodityFlow::Dijkstra`: a slightly modified Dijkstra algorithm. Grades the paths
    /// not necessarily by distance, but by the value `A` computes. It uses the `max_saturation`
    /// setting to artificially decrease capacities. `source_node` is the node where the
    /// algorithm starts and `paths` the container for the paths to be calculated.
    fn dijkstra<A: Tannotation, I: Tedge>(
        &self,
        job: &mut Job,
        source_node: NodeID,
        paths: &mut PathVector,
    ) {
        let express = job
            .cargo_classes
            .any(CargoClasses::from_element(CargoClass::Passengers))
            || job
                .cargo_classes
                .any(CargoClasses::from_element(CargoClass::Mail))
            || job
                .cargo_classes
                .any(CargoClasses::from_element(CargoClass::Express));
        let m = map(job);
        let size = job.size().base();
        let mut annos = BTreeSet::new();
        paths.resize(usize::from(size), None);
        for node in (0..size).map(NodeID::from_base) {
            let anno = job.paths.alloc(Path::new(node, node == source_node));
            A::update_annotation(&mut job.paths[anno]);
            annos.insert((A::key(&job.paths[anno]), anno));
            paths[usize::from(node.base())] = Some(anno);
        }
        let (nodes, all_paths) = (&job.nodes, &mut job.paths);
        let mut iter = I::Iterator::new(nodes);
        while let Some((_, source)) = annos.pop_first() {
            let from = all_paths[source].get_node();
            iter.set_node(source_node, from);
            let mut to = iter.next();
            while to != NodeID::INVALID_NODE {
                if to == from {
                    // Not a real edge but a consumption sign.
                    to = iter.next();
                    continue;
                }
                let edge = nodes[usize::from(from.base())].edge(to);
                let mut capacity = edge.base.capacity;
                if self.max_saturation != u32::MAX {
                    capacity = capacity.wrapping_mul(self.max_saturation);
                    capacity /= 100;
                    if capacity == 0 {
                        capacity = 1;
                    }
                }
                /* Prioritize the fastest route for passengers, mail and express cargo,
                 * and the shortest route for other classes of cargo.
                 * In-between stops are punished with a 1 tile or 1 day penalty. */
                let distance = m
                    .distance_max_plus_manhattan(
                        nodes[usize::from(from.base())].base.xy,
                        nodes[usize::from(to.base())].base.xy,
                    )
                    .wrapping_add(1);
                /* Compute a default travel time from the distance and an average speed of 1 tile/day. */
                let time = if edge.base.travel_time() != 0 {
                    edge.base
                        .travel_time()
                        .wrapping_add(DAY_TICKS.cast_unsigned())
                } else {
                    distance.wrapping_mul(DAY_TICKS.cast_unsigned())
                };
                let distance_anno = if express { time } else { distance };

                let dest = paths[usize::from(to.base())]
                    .expect("dijkstra allocates a path entry for every node");
                let free_cap = capacity.wrapping_sub(edge.flow()).cast_signed();
                if A::is_better(
                    &all_paths[dest],
                    &all_paths[source],
                    capacity,
                    free_cap,
                    distance_anno,
                ) {
                    annos.remove(&(A::key(&all_paths[dest]), dest));
                    all_paths.fork(dest, source, capacity, free_cap, distance_anno);
                    A::update_annotation(&mut all_paths[dest]);
                    annos.insert((A::key(&all_paths[dest]), dest));
                }
                to = iter.next();
            }
        }
    }

    /// `MultiCommodityFlow::CleanupPaths`: clean up paths that lead nowhere and the root path.
    /// `source_id` is the ID of the root node.
    fn cleanup_paths(job: &mut Job, source_id: NodeID, paths: &mut PathVector) {
        let source = paths[usize::from(source_id.base())].take();
        for i in 0..paths.len() {
            let Some(mut path) = paths[i] else {
                continue;
            };
            if job.paths[path].get_parent() == source {
                job.paths.detach(path);
            }
            loop {
                if Some(path) == source || job.paths[path].get_flow() != 0 {
                    break;
                }
                let parent = job.paths[path].get_parent();
                job.paths.detach(path);
                if job.paths[path].get_num_children() == 0 {
                    paths[usize::from(job.paths[path].get_node().base())] = None;
                    job.paths.delete(path);
                }
                let Some(next) = parent else {
                    break;
                };
                path = next;
            }
        }
        if let Some(source) = source {
            job.paths.delete(source);
        }
        paths.clear();
    }

    /// `MultiCommodityFlow::PushFlow`: push flow along a path and update the
    /// `unsatisfied_demand` of the associated edge. `node` is the node where the path starts,
    /// `to` the node where the path ends and `path` the end of the path the flow should be
    /// pushed on. If `max_saturation` < `UINT_MAX` only push flow up to the given saturation,
    /// otherwise the path can be "overloaded".
    fn push_flow(
        job: &mut Job,
        node: NodeID,
        to: NodeID,
        path: PathRef,
        accuracy: u32,
        max_saturation: u32,
    ) -> u32 {
        native_assert!(job.node(node).unsatisfied_demand_to(to) > 0);
        let mut flow = crate::math::clamp(
            (job.node(node).demand_to(to) / accuracy).cast_signed(),
            1,
            job.node(node).unsatisfied_demand_to(to).cast_signed(),
        )
        .cast_unsigned();
        flow = Path::add_flow(path, flow, job, max_saturation);
        job.node(node).satisfy_demand_to(to, flow);
        flow
    }
}

/// `MCF1stPass`: first pass of the MCF calculation. Saturates shortest paths first, creates new
/// paths if needed, eliminates cycles. This calculation is of exponential complexity in the
/// number of nodes but the constant factors are sufficiently small to make it usable for most
/// real-life link graph components. You can deal with performance problems that might occur
/// here in multiple ways:
/// - The overall accuracy is used here to determine how much flow is assigned in each loop. The
///   lower the accuracy, the more flow is assigned, the less loops it takes to assign all flow.
/// - The `short_path_saturation` setting determines when this pass stops. The lower you set it,
///   the less flow will be assigned in this pass, the less time it will take.
/// - You can increase the recalculation interval to allow for longer running times without
///   creating lags.
pub(crate) struct MCF1stPass {
    base: MultiCommodityFlow,
}

impl MCF1stPass {
    /// `MCF1stPass::FindCycleFlow`: find the flow along a cycle including `cycle_begin` in
    /// `path`, the set of paths that form the cycle.
    fn find_cycle_flow(job: &Job, path: &PathVector, mut cycle_begin: PathRef) -> u32 {
        let mut flow = u32::MAX;
        let cycle_end = cycle_begin;
        loop {
            flow = flow.min(job.paths[cycle_begin].get_flow());
            cycle_begin = path[usize::from(job.paths[cycle_begin].get_node().base())]
                .expect("every node on a cycle has a path entry");
            if cycle_begin == cycle_end {
                break;
            }
        }
        flow
    }

    /// `MCF1stPass::EliminateCycle`: eliminate a cycle of the given flow in the given set of
    /// paths.
    fn eliminate_cycle(job: &mut Job, path: &PathVector, mut cycle_begin: PathRef, flow: u32) {
        let cycle_end = cycle_begin;
        loop {
            let prev = job.paths[cycle_begin].get_node();
            job.paths[cycle_begin].reduce_flow(flow);
            if job.paths[cycle_begin].get_flow() == 0 {
                let parent = job.paths[cycle_begin]
                    .get_parent()
                    .expect("non-root path in cycle has a parent");
                let parent_node = job.paths[parent].get_node();
                let node_paths = &mut job.node(parent_node).paths;
                if let Some(i) = node_paths.iter().position(|&p| p == cycle_begin) {
                    node_paths.remove(i);
                    node_paths.push_back(cycle_begin);
                }
            }
            cycle_begin =
                path[usize::from(prev.base())].expect("every node on a cycle has a path entry");
            let to = job.paths[cycle_begin].get_node();
            let edge = job.node(prev).edge_position(to);
            job.node(prev).edges[edge].remove_flow(flow);
            if cycle_begin == cycle_end {
                break;
            }
        }
    }

    /// `MCF1stPass::EliminateCycles(PathVector &, NodeID, NodeID)`: eliminate cycles for
    /// `origin_id` in the graph. Start searching at `next_id` and work recursively. Also
    /// "summarize" paths: add up the flows along parallel paths in one. `path` holds the paths
    /// checked in parent calls to this method. Returns if any cycles have been found and
    /// eliminated.
    fn eliminate_cycles_from(
        job: &mut Job,
        path: &mut PathVector,
        origin_id: NodeID,
        next_id: NodeID,
    ) -> bool {
        let at_next_pos = path[usize::from(next_id.base())];

        /* this node has already been searched */
        if at_next_pos == Some(Paths::INVALID_PATH) {
            return false;
        }

        let Some(at_next_pos) = at_next_pos else {
            /* Summarize paths; add up the paths with the same source and next hop
             * in one path each. */
            let mut next_hops: BTreeMap<NodeID, PathRef> = BTreeMap::new();
            let mut i = 0;
            while i < job.node(next_id).paths.len() {
                let new_child = job.node(next_id).paths[i];
                let new_flow = job.paths[new_child].get_flow();
                if new_flow == 0 {
                    break;
                }
                if job.paths[new_child].get_origin() == origin_id {
                    let node = job.paths[new_child].get_node();
                    if let Some(&child) = next_hops.get(&node) {
                        job.paths[child].add_flow_here(new_flow);
                        job.paths[new_child].reduce_flow(new_flow);

                        /* We might hit end() with with the ++ here and skip the
                         * newly push_back'ed path. That's good as the flow of that
                         * path is 0 anyway. */
                        let paths = &mut job.node(next_id).paths;
                        paths.remove(i);
                        paths.push_back(new_child);
                    } else {
                        next_hops.insert(node, new_child);
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
            let mut found = false;
            /* Search the next hops for nodes we have already visited */
            for &child in next_hops.values() {
                if job.paths[child].get_flow() > 0 {
                    /* Push one child into the path vector and search this child's
                     * children. */
                    path[usize::from(next_id.base())] = Some(child);
                    let node = job.paths[child].get_node();
                    found = Self::eliminate_cycles_from(job, path, origin_id, node) || found;
                }
            }
            /* All paths departing from this node have been searched. Mark as
             * resolved if no cycles found. If cycles were found further cycles
             * could be found in this branch, thus it has to be searched again next
             * time we spot it.
             */
            path[usize::from(next_id.base())] = if found {
                None
            } else {
                Some(Paths::INVALID_PATH)
            };
            return found;
        };

        /* This node has already been visited => we have a cycle.
         * Backtrack to find the exact flow. */
        let flow = Self::find_cycle_flow(job, path, at_next_pos);
        if flow > 0 {
            Self::eliminate_cycle(job, path, at_next_pos, flow);
            return true;
        }

        false
    }

    /// `MCF1stPass::EliminateCycles()`: eliminate all cycles in the graph. Check paths starting
    /// at each node for potential cycles. Returns if any cycles have been found and eliminated.
    fn eliminate_cycles(job: &mut Job) -> bool {
        let mut cycles_found = false;
        let size = job.size().base();
        let mut path: PathVector = vec![None; usize::from(size)];
        for node in (0..size).map(NodeID::from_base) {
            /* Starting at each node in the graph find all cycles involving this
             * node. */
            path.fill(None);
            cycles_found |= Self::eliminate_cycles_from(job, &mut path, node, node);
        }
        cycles_found
    }

    /// `MCF1stPass::MCF1stPass`: run the first pass of the MCF calculation.
    pub(crate) fn new(job: &mut Job) -> Self {
        let this = Self {
            base: MultiCommodityFlow::new(job),
        };
        let mut paths = PathVector::new();
        let size = job.size().base();
        let accuracy = u32::from(job.settings().accuracy);
        let mut finished_sources = vec![false; usize::from(size)];

        loop {
            let mut more_loops = false;
            for source in (0..size).map(NodeID::from_base) {
                if finished_sources[usize::from(source.base())] {
                    continue;
                }

                /* First saturate the shortest paths. */
                this.base
                    .dijkstra::<DistanceAnnotation, GraphEdgeIterator>(job, source, &mut paths);

                let mut source_demand_left = false;
                for dest in (0..size).map(NodeID::from_base) {
                    if job.node(source).unsatisfied_demand_to(dest) > 0 {
                        let path = paths[usize::from(dest.base())];
                        native_assert!(path.is_some());
                        let path = path.expect("dijkstra populates paths for every node");
                        /* Generally only allow paths that don't exceed the
                         * available capacity. But if no demand has been assigned
                         * yet, make an exception and allow any valid path *once*. */
                        if job.paths[path].get_free_capacity() > 0
                            && MultiCommodityFlow::push_flow(
                                job,
                                source,
                                dest,
                                path,
                                accuracy,
                                this.base.max_saturation,
                            ) > 0
                        {
                            /* If a path has been found there is a chance we can
                             * find more. */
                            more_loops =
                                more_loops || (job.node(source).unsatisfied_demand_to(dest) > 0);
                        } else if job.node(source).unsatisfied_demand_to(dest)
                            == job.node(source).demand_to(dest)
                            && job.paths[path].get_free_capacity() > i32::MIN
                        {
                            MultiCommodityFlow::push_flow(
                                job,
                                source,
                                dest,
                                path,
                                accuracy,
                                u32::MAX,
                            );
                        }
                        if job.node(source).unsatisfied_demand_to(dest) > 0 {
                            source_demand_left = true;
                        }
                    }
                }
                finished_sources[usize::from(source.base())] = !source_demand_left;
                MultiCommodityFlow::cleanup_paths(job, source, &mut paths);
            }
            if !((more_loops || Self::eliminate_cycles(job)) && !job.is_job_aborted()) {
                break;
            }
        }
        this
    }
}

/// `MCF2ndPass`: second pass of the MCF calculation. Saturates paths with most capacity left
/// first and doesn't create any paths along edges that haven't been visited in the first pass.
/// This is why it doesn't have to do any cycle detection and elimination. As cycle detection is
/// the most intense problem in the first pass this pass is cheaper. The accuracy is used here,
/// too.
pub(crate) struct MCF2ndPass {
    base: MultiCommodityFlow,
}

impl MCF2ndPass {
    /// `MCF2ndPass::MCF2ndPass`: run the second pass of the MCF calculation which assigns all
    /// remaining demands to existing paths.
    pub(crate) fn new(job: &mut Job) -> Self {
        let mut this = Self {
            base: MultiCommodityFlow::new(job),
        };
        this.base.max_saturation = u32::MAX; // disable artificial cap on saturation
        let mut paths = PathVector::new();
        let size = job.size().base();
        let accuracy = u32::from(job.settings().accuracy);
        let mut demand_left = true;
        let mut finished_sources = vec![false; usize::from(size)];
        while demand_left && !job.is_job_aborted() {
            demand_left = false;
            for source in (0..size).map(NodeID::from_base) {
                if finished_sources[usize::from(source.base())] {
                    continue;
                }

                this.base
                    .dijkstra::<CapacityAnnotation, FlowEdgeIterator>(job, source, &mut paths);

                let mut source_demand_left = false;
                for dest in (0..size).map(NodeID::from_base) {
                    let path = paths[usize::from(dest.base())]
                        .expect("dijkstra populates paths for every node");
                    if job.node(source).unsatisfied_demand_to(dest) > 0
                        && job.paths[path].get_free_capacity() > i32::MIN
                    {
                        MultiCommodityFlow::push_flow(job, source, dest, path, accuracy, u32::MAX);
                        if job.node(source).unsatisfied_demand_to(dest) > 0 {
                            demand_left = true;
                            source_demand_left = true;
                        }
                    }
                }
                finished_sources[usize::from(source.base())] = !source_demand_left;
                MultiCommodityFlow::cleanup_paths(job, source, &mut paths);
            }
        }
        this
    }
}

/// `FlowMapper`: map the path trees generated by the MCF solver into flows. The path tree is
/// useful to cache capacities and distances and allow quick disconnecting and reconnecting to
/// other paths. The flows show how much cargo from which nodes is to be routed in which
/// direction at a given node. This is what we need in the end.
pub(crate) struct FlowMapper {
    /// Whether the flow mapper should scale all flows to monthly values.
    scale: bool,
}

impl FlowMapper {
    /// `FlowMapper::FlowMapper`: create a flow mapper. `scale` is whether the flow mapper
    /// should scale all flows to monthly values. Only do that on the very last flow mapping.
    pub(crate) fn new(scale: bool) -> Self {
        Self { scale }
    }

    /// `FlowMapper::Run`: map the paths generated by the MCF solver into flows associated with
    /// nodes.
    pub(crate) fn run(&self, job: &mut Job) {
        for node_id in (0..job.size().base()).map(NodeID::from_base) {
            let prev = job.node(node_id).base.station;
            for i in 0..job.node(node_id).paths.len() {
                let id = job.node(node_id).paths[i];
                let path = job.paths[id];
                let flow = path.get_flow();
                if flow == 0 {
                    break;
                }
                let via = job.node(path.get_node()).base.station;
                let origin = job.node(path.get_origin()).base.station;
                native_assert!(prev != via && via != origin);
                /* Mark all of the flow for local consumption at "first". */
                job.node(path.get_node()).flows.add_flow(origin, via, flow);
                if prev == origin {
                    /* Prev node is origin. Simply add flow. */
                    job.node(node_id).flows.add_flow(origin, via, flow);
                } else {
                    /* Pass some of the flow marked for local consumption at "prev" on
                     * to this node. */
                    job.node(node_id).flows.pass_on_flow(origin, via, flow);
                }
            }
        }

        for node_id in (0..job.size().base()).map(NodeID::from_base) {
            /* Remove local consumption shares marked as invalid. */
            let station = job.node(node_id).base.station;
            job.node(node_id).flows.finalize_local_consumption(station);
            if self.scale {
                /* Scale by time the graph has been running without being compressed. Add 1 to avoid
                 * division by 0 if spawn date == last compression date. This matches
                 * LinkGraph::Monthly(). */
                let runtime = job.join_date()
                    - i32::from(job.settings().recalc_time) / CalendarTime::SECONDS_PER_DAY
                    - job.last_compression()
                    + 1;
                for (_, it) in job.node(node_id).flows.iter_mut() {
                    it.scale_to_monthly(runtime.base().cast_unsigned());
                }
            }
            /* Clear paths. */
            let paths = std::mem::take(&mut job.node(node_id).paths);
            for i in paths {
                job.paths.delete(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::job::Path;

    #[test]
    fn signed_capacity_numerator_is_promoted_before_division() {
        assert_eq!(Path::get_capacity_ratio_of(-1, 100), 42_949_672);
        assert_eq!(Path::get_capacity_ratio_of(i32::MIN, u32::MAX), 0);
        assert_eq!(Path::get_capacity_ratio_of(2, 0), 32);
    }
}
