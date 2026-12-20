/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base classes for YAPF (`pathfinder/yapf/yapf_base.hpp`).
//!
//! `CYapfBaseT`'s state is [`CYapfBaseT`], and its methods are the provided
//! methods of [`Yapf`], which each search implements once over its derived
//! `Pf*` callbacks, as the original's `Types::Tpf` supplies them. Calls are
//! static, so each search compiles its own loop, as each template
//! instantiation does.
use crate::bitmath_func::{find_first_bit, kill_first_bit_u16};
use crate::dbg_helpers::DumpTarget;
use crate::debug::debug;
use crate::follow_track::CFollowTrackT;
use crate::nodelist::NodeList;
use crate::services_assert::{native_assert, not_reached};
use crate::track_type::{Trackdir, TrackdirBits};
use crate::yapf_node::{DumpNode, TrackNode, YapfNode};

/// `CYapfBaseT`: the state of the base of all YAPF pathfinders.
pub(crate) struct CYapfBaseT<N: YapfNode> {
    /// Node list multi-container.
    pub(crate) nodes: NodeList<N>,
    /// Pointer to the destination node found at last round.
    pub(crate) best_dest_node: Option<usize>,
    /// Here should be node closest to the destination if path not found.
    pub(crate) best_intermediate_node: Option<usize>,
    /// Maximum number of nodes we are allowed to visit before we give up.
    pub(crate) max_search_nodes: i32,
    /// Stats - how many node's costs were calculated.
    pub(crate) stats_cost_calcs: i32,
    /// Stats - how many node's costs were reused from cache.
    pub(crate) stats_cache_hits: i32,
    /// This is there for debugging purposes (hope it doesn't hurt).
    pub(crate) num_steps: i32,
}

impl<N: YapfNode> CYapfBaseT<N> {
    /// `CYapfBaseT()`, over `nodes` and `PfGetSettings().max_search_nodes`,
    /// which the derived search reads.
    pub(crate) fn new(nodes: NodeList<N>, max_search_nodes: i32) -> Self {
        Self {
            nodes,
            best_dest_node: None,
            best_intermediate_node: None,
            max_search_nodes,
            stats_cost_calcs: 0,
            stats_cache_hits: 0,
            num_steps: 0,
        }
    }
}

impl<N: YapfNode> CYapfBaseT<N> {
    /// `DumpBase`. The base holds one node list, so its identity is constant.
    pub(crate) fn dump_base<C: ?Sized>(&self, dmp: &mut DumpTarget, ctx: &C)
    where
        N: DumpNode<C>,
    {
        dmp.write_struct_t::<NodeList<N>>("nodes", Some(0), |dmp| self.nodes.dump(dmp, ctx));
        dmp.write_value("num_steps", self.num_steps);
    }
}

/// `CYapfBaseT`'s methods, over the derived search's `Pf*` callbacks.
pub(crate) trait Yapf {
    /// `NodeList::Item`.
    type Node: YapfNode;
    /// `Types::TrackFollower`.
    type TrackFollower;
    /// The witness hit when the search stops at its node limit.
    const NODE_LIMIT_WITNESS: Option<usize> = None;
    /// The witness hit when a new node replaces an open node.
    const OPEN_UPDATE_WITNESS: Option<usize> = None;

    /// The base's state.
    fn base(&self) -> &CYapfBaseT<Self::Node>;
    /// The base's state, mutable.
    fn base_mut(&mut self) -> &mut CYapfBaseT<Self::Node>;
    /// `PfDetectDestination`.
    fn pf_detect_destination(&self, n: &Self::Node) -> bool;
    /// `PfFollowNode`.
    fn pf_follow_node(&mut self, old_node: usize);
    /// `PfCalcCost`.
    fn pf_calc_cost(&mut self, n: &mut Self::Node, follower: &Self::TrackFollower) -> bool;
    /// `PfCalcEstimate`.
    fn pf_calc_estimate(&self, n: &mut Self::Node) -> bool;
    /// `PfNodeCacheFetch`: `CYapfSegmentCostCacheNoneT`'s, which caches
    /// nothing, unless the search has a segment cost cache.
    #[inline]
    fn pf_node_cache_fetch(&mut self, n: &mut Self::Node) -> bool {
        let _ = n;
        false
    }
    /// `TransportTypeChar`.
    fn transport_type_char(&self) -> char;
    /// `vehicle->unitnumber`, or 0 for a search no vehicle drives.
    fn unit_number(&self) -> u16;

    /// `FindPath`: main pathfinder routine:
    ///   - set startup node(s)
    ///   - main loop that stops if:
    ///      - the destination was found
    ///      - or the open list is empty (no route to destination).
    ///      - or the maximum amount of loops reached - `max_search_nodes` (default = 10000)
    ///
    /// Returns true if the path was found.
    fn find_path(&mut self) -> bool {
        loop {
            let base = self.base_mut();
            base.num_steps = base.num_steps.wrapping_add(1);
            let Some(best_open_node) = base.nodes.get_best_open_node() else {
                break;
            };

            if self.pf_detect_destination(&self.base().nodes.items[best_open_node]) {
                self.base_mut().best_dest_node = Some(best_open_node);
                break;
            }

            self.pf_follow_node(best_open_node);
            let base = self.base_mut();
            if base.max_search_nodes != 0 && base.nodes.closed_count() >= base.max_search_nodes {
                if let Some(witness) = Self::NODE_LIMIT_WITNESS {
                    crate::witness::hit(witness);
                }
                break;
            }

            let key = base.nodes.items[best_open_node].key();
            base.nodes.pop_open_node(&key);
            base.nodes.insert_closed_node(best_open_node);
        }

        let base = self.base();
        let destination_found = base.best_dest_node.is_some();

        debug!(
            yapf,
            3,
            "[YAPF{}]{}{:4} - {} rounds - {} open - {} closed - CHR {:4.1}% - C {} D {}",
            self.transport_type_char(),
            if destination_found { '-' } else { '!' },
            self.unit_number(),
            base.num_steps,
            base.nodes.open_count(),
            base.nodes.closed_count(),
            cache_hit_ratio(base.stats_cache_hits, base.stats_cost_calcs),
            base.best_dest_node
                .map_or(-1, |i| base.nodes.items[i].cost()),
            base.best_dest_node.map_or(-1, |i| {
                let n = &base.nodes.items[i];
                n.estimate().wrapping_sub(n.cost())
            })
        );

        destination_found
    }

    /// `GetBestNode`: if path was found return the best node that has reached
    /// the destination. Otherwise return the best visited node (which was
    /// nearest to the destination).
    #[inline]
    fn get_best_node(&self) -> Option<usize> {
        let base = self.base();
        base.best_dest_node.or(base.best_intermediate_node)
    }

    /// `AddStartupNode`: add new node (created by `CreateNewNode` and filled
    /// with data) into open list. The node is stored in the list's new node
    /// once, after the cache fetch, as the original fills it in place.
    fn add_startup_node(&mut self, mut n: Self::Node) {
        native_assert!(n.parent().is_none());
        native_assert!(self.base().num_steps == 0);

        self.pf_node_cache_fetch(&mut n);
        let nodes = &mut self.base_mut().nodes;
        let item = nodes.create_new_node(n);
        /* insert the new node only if it is not there */
        if nodes.find_open_node(&n.key()).is_none() {
            nodes.insert_open_node(item);
        }
    }

    /// `AddMultipleNodes`: add multiple nodes - direct children of the given node.
    #[inline]
    fn add_multiple_nodes(&mut self, parent: usize, tf: &CFollowTrackT)
    where
        Self: Yapf<TrackFollower = CFollowTrackT>,
        Self::Node: TrackNode,
    {
        let is_choice =
            TrackdirBits::from_underlying(kill_first_bit_u16(tf.new_td_bits.to_underlying()))
                != TrackdirBits::TRACKDIR_BIT_NONE;
        let mut rtds = tf.new_td_bits;
        while rtds != TrackdirBits::TRACKDIR_BIT_NONE {
            let td = Trackdir::from_underlying(find_first_bit(u64::from(rtds.to_underlying())));
            let n = Self::Node::set(
                Some((parent, &self.base().nodes.items[parent])),
                tf.new_tile,
                td,
                is_choice,
            );
            self.add_new_node(n, tf);
            rtds = TrackdirBits::from_underlying(kill_first_bit_u16(rtds.to_underlying()));
        }
    }

    /// `AddNewNode`: called by `Tderived::PfFollowNode()` for each child node.
    /// Nodes are evaluated here and added into open list. The node is
    /// evaluated in a local and stored in the list's new node once the cost
    /// and estimate callbacks return, so the items hold what the original's
    /// do whenever anything reads them.
    fn add_new_node(&mut self, mut n: Self::Node, follower: &Self::TrackFollower) {
        native_assert!(n.parent().is_some());

        /* evaluate the node */
        let cached = self.pf_node_cache_fetch(&mut n);
        let base = self.base_mut();
        if cached {
            base.stats_cache_hits = base.stats_cache_hits.wrapping_add(1);
        } else {
            base.stats_cost_calcs = base.stats_cost_calcs.wrapping_add(1);
        }

        let mut valid = self.pf_calc_cost(&mut n, follower);

        if valid {
            valid = self.pf_calc_estimate(&mut n);
        }

        let base = self.base_mut();
        let item = base.nodes.create_new_node(n);

        /* have the cost or estimate callbacks marked this node as invalid? */
        if !valid {
            return;
        }

        /* The new node can be set as the best intermediate node only once we're
         * certain it will be finalized by being inserted into the open list. */
        let set_intermediate = base.max_search_nodes > 0
            && base.best_intermediate_node.is_none_or(|i| {
                let best = &base.nodes.items[i];
                best.estimate().wrapping_sub(best.cost()) > n.estimate().wrapping_sub(n.cost())
            });

        /* check new node against open list */
        let key = n.key();
        if let Some(open_node) = base.nodes.find_open_node(&key) {
            /* another node exists with the same key in the open list
             * is it better than new one? */
            if n.estimate() < base.nodes.items[open_node].estimate() {
                if let Some(witness) = Self::OPEN_UPDATE_WITNESS {
                    crate::witness::hit(witness);
                }
                /* update the old node by value from new one */
                base.nodes.pop_open_node(&key);
                base.nodes.items[open_node] = n;
                /* add the updated old node back to open list */
                base.nodes.insert_open_node(open_node);
                if set_intermediate {
                    base.best_intermediate_node = Some(open_node);
                }
            }
            return;
        }

        /* check new node against closed list */
        if let Some(closed_node) = base.nodes.find_closed_node(&key) {
            /* another node exists with the same key in the closed list
             * is it better than new one? */
            let node_est = n.estimate();
            let closed_est = base.nodes.items[closed_node].estimate();
            if node_est < closed_est {
                /* If this assert occurs, you have probably problem in
                 * your Tderived::PfCalcCost() or Tderived::PfCalcEstimate().
                 * The problem could be:
                 *  - PfCalcEstimate() gives too large numbers
                 *  - PfCalcCost() gives too small numbers
                 *  - You have used negative cost penalty in some cases (cost bonus) */
                not_reached();
            }
            return;
        }
        /* the new node is really new
         * add it to the open list */
        base.nodes.insert_open_node(item);
        if set_intermediate {
            base.best_intermediate_node = Some(item);
        }
    }
}

/// `FindPath`'s cache hit ratio: `(float)stats_cache_hits /
/// (float)(stats_cache_hits + stats_cost_calcs) * 100.0f`, or 0 without hits.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's (float) casts of the int statistics"
)]
fn cache_hit_ratio(stats_cache_hits: i32, stats_cost_calcs: i32) -> f32 {
    if stats_cache_hits == 0 {
        0.0_f32
    } else {
        // An `int` converts to `float` with one rounding, as through `f64` here.
        f64::from(stats_cache_hits) as f32
            / f64::from(stats_cache_hits.wrapping_add(stats_cost_calcs)) as f32
            * 100.0_f32
    }
}

#[cfg(test)]
mod tests {
    use super::{CYapfBaseT, Yapf};
    use crate::dbg_helpers::DumpTarget;
    use crate::map_func::Map;
    use crate::nodelist::NodeList;
    use crate::yapf_node::{DumpKey, Node, NodeKey};
    use std::hash::{Hash, Hasher};

    /// `ShipYapfLimitReference`'s key: the node's place on the chain.
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Key(u32);
    impl Hash for Key {
        fn hash<H: Hasher>(&self, state: &mut H) {
            state.write_u32(self.0);
        }
    }
    impl NodeKey for Key {}
    impl DumpKey for Key {
        fn dump(&self, dmp: &mut DumpTarget) {
            dmp.write_value("index", self.0);
        }
    }

    /// `ShipYapfLimitReference::Search`: node i follows to i + 1 at cost 100 a
    /// node, up to a cost cap when one is set.
    struct Chain {
        base: CYapfBaseT<Node<Key>>,
        follows: u32,
        goal: u32,
        max_cost: i32,
    }
    impl Chain {
        fn new(limit: i32, goal: u32, max_cost: i32) -> Self {
            let mut search = Self {
                base: CYapfBaseT::new(NodeList::new(), limit),
                follows: 0,
                goal,
                max_cost,
            };
            search.add_startup_node(Node::set(None, Key(0)));
            search
        }
    }
    impl Yapf for Chain {
        type Node = Node<Key>;
        type TrackFollower = ();
        fn base(&self) -> &CYapfBaseT<Node<Key>> {
            &self.base
        }
        fn base_mut(&mut self) -> &mut CYapfBaseT<Node<Key>> {
            &mut self.base
        }
        fn pf_detect_destination(&self, n: &Node<Key>) -> bool {
            n.key.0 == self.goal
        }
        fn pf_follow_node(&mut self, old_node: usize) {
            self.follows += 1;
            let index = self.base.nodes.items[old_node].key.0;
            self.add_new_node(Node::set(Some(old_node), Key(index + 1)), &());
        }
        fn pf_calc_cost(&mut self, n: &mut Node<Key>, (): &()) -> bool {
            n.cost = self.base.nodes.items[n.parent.unwrap()].cost + 100;
            self.max_cost == 0 || n.cost <= self.max_cost
        }
        fn pf_calc_estimate(&self, n: &mut Node<Key>) -> bool {
            n.estimate = n.cost;
            true
        }
        fn transport_type_char(&self) -> char {
            'w'
        }
        fn unit_number(&self) -> u16 {
            0
        }
    }
    fn index(n: Option<usize>, chain: &Chain) -> i64 {
        n.map_or(-1, |i| i64::from(chain.base.nodes.items[i].key.0))
    }

    /// The shared loop against the original's over `ShipYapfLimitReference`'s
    /// chain: the follow comes before the limit check, the destination check
    /// before the follow, and a node the cost callback rejects stays in the
    /// list's new node, which only a dump observes.
    #[test]
    fn find_path_follows_the_original_loop_and_leaves_a_rejected_node_in_the_new_node() {
        let oracle = crate::oracle::parse(include_str!("yapf_base/oracle.txt"));
        let runs = [
            (5120, 6000, 0),
            (256, 258, 0),
            (65536, 65538, 0),
            (5120, 5120, 0),
            (0, 6000, 400),
        ];
        let mut slot = String::new();
        crate::oracle::check(
            &oracle,
            "chain",
            runs.map(|(limit, goal, max_cost)| {
                let mut chain = Chain::new(limit, goal, max_cost);
                let found = chain.find_path();
                let best = chain.get_best_node();
                let row = format!(
                    "{} {} {} {} {} {} {} {} {}",
                    u8::from(found),
                    chain.follows,
                    chain.base.num_steps,
                    chain.base.nodes.open_count(),
                    chain.base.nodes.closed_count(),
                    index(chain.base.nodes.get_best_open_node(), &chain),
                    index(best, &chain),
                    best.map_or(-1, |i| chain.base.nodes.items[i].cost),
                    chain.base.stats_cost_calcs,
                );
                if max_cost != 0 {
                    let mut dmp = DumpTarget::new(Map::from_log_x(6));
                    chain.base.dump_base(&mut dmp, &());
                    slot = dmp.out;
                }
                (
                    format!("limit {limit} goal {goal} max_cost {max_cost}"),
                    row,
                )
            }),
        );
        // The original's text is its rows, each ending in a line feed.
        let section = &oracle["slot"];
        let mut expected = String::new();
        for i in 0..section.len() {
            expected.push_str(section.case(i).unwrap());
            expected.push('\n');
        }
        if slot.as_bytes() != expected.as_bytes() {
            crate::oracle::check(
                &oracle,
                "slot",
                slot.split('\n')
                    .enumerate()
                    .map(|(i, line)| (format!("line {i}"), line.to_owned())),
            );
            panic!("slot: the dump's bytes differ from the original's");
        }
    }
}
