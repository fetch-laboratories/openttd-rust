/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Pathfinder for river building (`pathfinder/yapf/yapf_river_builder.cpp`), with the
//! parts of `CYapfBaseT` (`yapf_base.hpp`) and `NodeList` (`nodelist.hpp`) it uses.
//!
//! A search runs inside a landscape generation call, under `landscape_generation.rs`'s
//! entry contract, and makes no progress call: one map view serves the whole search.
//! This is the fourth copy of YAPF's base, beside `ship_yapf.rs`'s, `road_yapf.rs`'s and
//! `rail_yapf.rs`'s, which #971 merges into one.
use crate::binaryheap::BinaryHeap;
use crate::direction_type::DiagDirection;
use crate::landscape_generation::{World, river_flows_down};
use crate::node_hash::NodeMap;
use crate::services_assert::{assert_with, native_check, not_reached};
use crate::tile_type::TileIndex;
use crate::track_type::Trackdir;
use crate::witness as w;
use crate::yapf_node::CYapfNodeKeyTrackDir;

/// `YapfRiverBuilderNode`: river builder pathfinder node.
type YapfRiverBuilderNode = crate::yapf_node::Node<CYapfNodeKeyTrackDir>;

/// `RiverBuilderNodeList`: the node storage, the hash tables of open and closed nodes, and
/// the open nodes' priority queue. Each search builds its own, as the original's `pf` is a
/// local; a river search is not on a per-tick path. The intrusive hash links of the
/// original's items are the maps' own, so `HashTableSlot::Attach`'s
/// `assert(new_item.GetHashNext() == nullptr)` has no counterpart.
struct NodeList {
    /// Storage of the nodes.
    items: Vec<YapfRiverBuilderNode>,
    /// Hash table of pointers to open nodes.
    open_nodes: NodeMap<CYapfNodeKeyTrackDir, usize>,
    /// Hash table of pointers to closed nodes.
    closed_nodes: NodeMap<CYapfNodeKeyTrackDir, usize>,
    /// Priority queue of pointers to open nodes.
    open_queue: BinaryHeap,
}
impl NodeList {
    /// `NodeList()`: the open queue starts with room for 2,048 nodes.
    fn new() -> Self {
        Self {
            items: Vec::new(),
            open_nodes: NodeMap::default(),
            closed_nodes: NodeMap::default(),
            open_queue: BinaryHeap::new(2048),
        }
    }
    /// `OpenCount`: return number of open nodes.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "HashTable::Count returns the original's int item count"
    )]
    fn open_count(&self) -> i32 {
        self.open_nodes.len() as i32
    }
    /// `ClosedCount`: return number of closed nodes.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "HashTable::Count returns the original's int item count"
    )]
    fn closed_count(&self) -> i32 {
        self.closed_nodes.len() as i32
    }
    /// `InsertOpenNode`: insert given item as open node (into `open_nodes` and
    /// `open_queue`).
    fn insert_open_node(&mut self, item: usize) {
        let key = self.items[item].get_key();
        assert_with(|| !self.closed_nodes.contains_key(&key));
        // `HashTable::Push`'s `assert(slot.Find(new_item.GetKey()) == nullptr)`.
        assert_with(|| !self.open_nodes.contains_key(&key));
        self.open_nodes.insert(key, item);
        let items = &self.items;
        self.open_queue
            .include(item, |a, b| items[a].less(&items[b]));
    }
    /// `GetBestOpenNode`: return the best open node.
    fn get_best_open_node(&self) -> Option<usize> {
        self.open_queue.first()
    }
    /// `FindOpenNode`: return the open node specified by a key or `None` if not found.
    fn find_open_node(&self, key: CYapfNodeKeyTrackDir) -> Option<usize> {
        self.open_nodes.get(&key).copied()
    }
    /// `PopOpenNode`: remove and return the open node specified by a key.
    fn pop_open_node(&mut self, key: CYapfNodeKeyTrackDir) -> usize {
        let item = self.open_nodes.remove(&key);
        // `HashTable::Pop`'s `assert(item != nullptr)`.
        assert_with(|| item.is_some());
        let Some(item) = item else { not_reached() };
        let items = &self.items;
        self.open_queue
            .remove(item, |a, b| items[a].less(&items[b]));
        item
    }
    /// `InsertClosedNode`: close node.
    fn insert_closed_node(&mut self, item: usize) {
        let key = self.items[item].get_key();
        assert_with(|| !self.open_nodes.contains_key(&key));
        // `HashTable::Push`'s `assert(slot.Find(new_item.GetKey()) == nullptr)`.
        assert_with(|| !self.closed_nodes.contains_key(&key));
        self.closed_nodes.insert(key, item);
    }
    /// `FindClosedNode`: return the closed node specified by a key or `None` if not found.
    fn find_closed_node(&self, key: CYapfNodeKeyTrackDir) -> Option<usize> {
        self.closed_nodes.get(&key).copied()
    }
}

/// `YapfRiverBuilder`: river builder pathfinder implementation, with the state of its
/// `CYapfBaseT`. Its `CYapfSegmentCostCacheNoneT` keeps no segments and counts no cache
/// hits, so the search keeps no cost-calculation statistics.
struct YapfRiverBuilder<'a, 'w> {
    /// The generation call.
    world: &'a World<'w>,
    /// The search's map view.
    view: crate::map_func::World<'w>,
    /// Node list multi-container.
    nodes: NodeList,
    /// The destination node found at last round.
    best_dest_node: Option<usize>,
    /// Here should be node closest to the destination if path not found.
    best_intermediate_node: Option<usize>,
    /// Maximum number of nodes we are allowed to visit before we give up.
    max_search_nodes: i32,
    /// This is there for debugging purposes (hope it doesn't hurt).
    num_steps: i32,
    /// End tile of the river.
    end_tile: TileIndex,
}
impl<'a, 'w> YapfRiverBuilder<'a, 'w> {
    /// `YapfRiverBuilder(start_tile, end_tile)`, after `CYapfBaseT()`.
    #[allow(
        clippy::cast_possible_wrap,
        reason = "`int max_search_nodes` takes the uint32_t setting"
    )]
    fn new(world: &'a World<'w>, start_tile: TileIndex, end_tile: TileIndex) -> Self {
        let mut pf = Self {
            world,
            view: crate::map_func::World::new(world.s),
            nodes: NodeList::new(),
            best_dest_node: None,
            best_intermediate_node: None,
            max_search_nodes: world.s.settings().max_search_nodes() as i32,
            num_steps: 0,
            end_tile,
        };

        let node = YapfRiverBuilderNode::set(
            None,
            CYapfNodeKeyTrackDir::set(start_tile, Trackdir::INVALID_TRACKDIR),
        );
        pf.add_startup_node(node);
        pf
    }

    /// `PfNodeCacheFetch` of `CYapfSegmentCostCacheNoneT`: no segment cost data is
    /// cached, so the node keeps its local data.
    fn pf_node_cache_fetch(_n: &mut YapfRiverBuilderNode) -> bool {
        false
    }

    /// `PfDetectDestination`.
    fn pf_detect_destination(&self, n: &YapfRiverBuilderNode) -> bool {
        n.get_tile() == self.end_tile
    }

    /// `PfCalcCost`.
    fn pf_calc_cost(&self, n: &mut YapfRiverBuilderNode) -> bool {
        let Some(parent) = n.parent else {
            not_reached()
        };
        // `parent->cost + 1 + RandomRange(…)` is unsigned arithmetic stored in the int.
        n.cost = (self.nodes.items[parent].cost + 1)
            .cast_unsigned()
            .wrapping_add(
                self.world
                    .s
                    .random_range(u32::from(self.world.s.settings().river_route_random())),
            )
            .cast_signed();
        true
    }

    /// `PfCalcEstimate`.
    fn pf_calc_estimate(&self, n: &mut YapfRiverBuilderNode) -> bool {
        let Some(parent) = n.parent else {
            not_reached()
        };
        n.estimate = n
            .cost
            .cast_unsigned()
            .wrapping_add(
                self.view
                    .dimensions
                    .distance_manhattan(self.end_tile, n.get_tile()),
            )
            .cast_signed();
        assert_with(|| n.estimate >= self.nodes.items[parent].estimate);
        true
    }

    /// `PfFollowNode`.
    fn pf_follow_node(&mut self, old_node: usize) {
        let old_tile = self.nodes.items[old_node].get_tile();
        for d in DiagDirection::DIAGDIR_BEGIN.0..DiagDirection::DIAGDIR_END.0 {
            let t = old_tile
                + self
                    .view
                    .dimensions
                    .tile_offs_by_diag_dir(DiagDirection(d), native_check);
            if self.view.is_valid_tile(t) && river_flows_down(&self.view, old_tile, t) {
                let node = YapfRiverBuilderNode::set(
                    Some(old_node),
                    CYapfNodeKeyTrackDir::set(t, Trackdir::INVALID_TRACKDIR),
                );
                self.add_new_node(node);
            }
        }
    }

    /// `TransportTypeChar`.
    fn transport_type_char(&self) -> char {
        let _ = self;
        '~'
    }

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
            self.num_steps = self.num_steps.wrapping_add(1);
            let Some(best_open_node) = self.nodes.get_best_open_node() else {
                break;
            };

            if self.pf_detect_destination(&self.nodes.items[best_open_node]) {
                self.best_dest_node = Some(best_open_node);
                break;
            }

            self.pf_follow_node(best_open_node);
            if self.max_search_nodes != 0 && self.nodes.closed_count() >= self.max_search_nodes {
                w::hit(w::GENERATION_YAPF_LIMIT);
                break;
            }

            let key = self.nodes.items[best_open_node].get_key();
            self.nodes.pop_open_node(key);
            self.nodes.insert_closed_node(best_open_node);
        }

        let destination_found = self.best_dest_node.is_some();

        crate::debug::debug!(
            yapf,
            3,
            "[YAPF{}]{}{:4} - {} rounds - {} open - {} closed - CHR {:4.1}% - C {} D {}",
            self.transport_type_char(),
            if destination_found { '-' } else { '!' },
            // No vehicle drives a river search.
            0,
            self.num_steps,
            self.nodes.open_count(),
            self.nodes.closed_count(),
            // No cache hits: `stats_cache_hits == 0`.
            0.0_f32,
            self.best_dest_node.map_or(-1, |i| self.nodes.items[i].cost),
            self.best_dest_node.map_or(-1, |i| {
                let n = &self.nodes.items[i];
                n.estimate.wrapping_sub(n.cost)
            })
        );

        destination_found
    }

    /// `GetBestNode`: if path was found return the best node that has reached the
    /// destination. Otherwise return the best visited node (which was nearest to the
    /// destination).
    fn get_best_node(&self) -> Option<usize> {
        self.best_dest_node.or(self.best_intermediate_node)
    }

    /// `AddStartupNode`: add new node (created by `CreateNewNode` and filled with data)
    /// into open list.
    fn add_startup_node(&mut self, mut n: YapfRiverBuilderNode) {
        assert_with(|| n.parent.is_none());
        assert_with(|| self.num_steps == 0);

        Self::pf_node_cache_fetch(&mut n);
        /* insert the new node only if it is not there */
        if self.nodes.find_open_node(n.get_key()).is_none() {
            let item = self.nodes.items.len();
            self.nodes.items.push(n);
            self.nodes.insert_open_node(item);
        }
    }

    /// `AddNewNode`: called by `PfFollowNode` for each child node. Nodes are evaluated
    /// here and added into open list. The cost and estimate come before either duplicate
    /// check, so a rejected node still draws its `RandomRange`.
    fn add_new_node(&mut self, mut n: YapfRiverBuilderNode) {
        assert_with(|| n.parent.is_some());

        /* evaluate the node */
        Self::pf_node_cache_fetch(&mut n);

        let mut valid = self.pf_calc_cost(&mut n);

        if valid {
            valid = self.pf_calc_estimate(&mut n);
        }

        /* have the cost or estimate callbacks marked this node as invalid? */
        if !valid {
            return;
        }

        /* The new node can be set as the best intermediate node only once we're
         * certain it will be finalized by being inserted into the open list. */
        let set_intermediate = self.max_search_nodes > 0
            && self.best_intermediate_node.is_none_or(|i| {
                let best = &self.nodes.items[i];
                best.estimate.wrapping_sub(best.cost) > n.estimate.wrapping_sub(n.cost)
            });

        /* check new node against open list */
        if let Some(open_node) = self.nodes.find_open_node(n.get_key()) {
            /* another node exists with the same key in the open list
             * is it better than new one? */
            if n.estimate < self.nodes.items[open_node].estimate {
                w::hit(w::GENERATION_YAPF_OPEN_UPDATE);
                /* update the old node by value from new one */
                self.nodes.pop_open_node(n.get_key());
                self.nodes.items[open_node] = n;
                /* add the updated old node back to open list */
                self.nodes.insert_open_node(open_node);
                if set_intermediate {
                    self.best_intermediate_node = Some(open_node);
                }
            }
            return;
        }

        /* check new node against closed list */
        if let Some(closed_node) = self.nodes.find_closed_node(n.get_key()) {
            /* another node exists with the same key in the closed list
             * is it better than new one? */
            let node_est = n.estimate;
            let closed_est = self.nodes.items[closed_node].estimate;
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
        let item = self.nodes.items.len();
        self.nodes.items.push(n);
        self.nodes.insert_open_node(item);
        if set_intermediate {
            self.best_intermediate_node = Some(item);
        }
    }

    /// `BuildRiver`.
    fn build_river(
        world: &World<'_>,
        start_tile: TileIndex,
        end_tile: TileIndex,
        spring_tile: TileIndex,
        main_river: bool,
    ) {
        let mut pf = YapfRiverBuilder::new(world, start_tile, end_tile);
        if !pf.find_path() {
            return; // No path found
        }
        w::hit(w::GENERATION_YAPF_FOUND);

        /* First, build the river without worrying about its width. */
        let mut node = pf.get_best_node();
        while let Some(n) = node {
            let tile = pf.nodes.items[n].get_tile();
            if !pf.view.is_water_tile(tile) {
                crate::water_cmd::make_river_and_modify_desert_zone_around(
                    world.water_commands(),
                    tile,
                );
            }
            node = pf.nodes.items[n].parent;
        }

        /* If the river is a main river, go back along the path to widen it.
         * Don't make wide rivers if we're using the original landscape generator.
         */
        let settings = world.s.settings();
        if settings.land_generator() != crate::genworld::LandscapeGenerator::LG_ORIGINAL
            && main_river
        {
            let long_river_length = u32::from(settings.min_river_length()) * 4;

            let mut node = pf.get_best_node();
            while let Some(n) = node {
                node = pf.nodes.items[n].parent;
                let center_tile = pf.nodes.items[n].get_tile();

                /* Check if we should widen river depending on how far we are away from the source. */
                let current_river_length = pf
                    .view
                    .dimensions
                    .distance_manhattan(spring_tile, center_tile);
                let diameter = 3_u32.min((current_river_length / (long_river_length / 3)) + 1);
                if diameter <= 1 {
                    continue;
                }

                for tile in crate::spiral::spiral_tile_sequence(&pf.view, center_tile, diameter) {
                    world.river_make_wider(tile, center_tile);
                }
            }
        }
    }
}

/// `YapfBuildRiver`: builds a river from `start_tile` to `end_tile`. `spring_tile` is the
/// tile in which the spring of the river is located; `main_river` whether it is a main
/// river. Main rivers can get wider than one tile.
pub(crate) fn yapf_build_river(
    world: &World<'_>,
    start_tile: TileIndex,
    end_tile: TileIndex,
    spring_tile: TileIndex,
    main_river: bool,
) {
    YapfRiverBuilder::build_river(world, start_tile, end_tile, spring_tile, main_river);
}
