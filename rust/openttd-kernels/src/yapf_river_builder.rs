/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Pathfinder for river building (`pathfinder/yapf/yapf_river_builder.cpp`), over
//! YAPF's main loop (`yapf_base.rs`) and node list (`nodelist.rs`).
//!
//! A search runs inside a landscape generation call, under `landscape_generation.rs`'s
//! entry contract, and makes no progress call: one map view serves the whole search.
use crate::direction_type::DiagDirection;
use crate::landscape_generation::{World, river_flows_down};
use crate::nodelist::NodeList;
use crate::services_assert::{native_assert, not_reached};
use crate::tile_type::TileIndex;
use crate::track_type::Trackdir;
use crate::witness as w;
use crate::yapf_base::{CYapfBaseT, Yapf};
use crate::yapf_node::CYapfNodeKeyTrackDir;

/// `YapfRiverBuilderNode`: river builder pathfinder node.
type YapfRiverBuilderNode = crate::yapf_node::Node<CYapfNodeKeyTrackDir>;

/// `YapfRiverBuilder`: river builder pathfinder implementation. Each search
/// builds its own `RiverBuilderNodeList`, as the original's `pf` is a local; a
/// river search is not on a per-tick path.
struct YapfRiverBuilder<'a, 'w> {
    /// The generation call.
    world: &'a World<'w>,
    /// The search's map view.
    view: crate::map_func::World<'w>,
    base: CYapfBaseT<YapfRiverBuilderNode>,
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
            base: CYapfBaseT::new(
                NodeList::new(),
                world.s.settings().max_search_nodes() as i32,
            ),
            end_tile,
        };

        let node = YapfRiverBuilderNode::set(
            None,
            CYapfNodeKeyTrackDir::set(start_tile, Trackdir::INVALID_TRACKDIR),
        );
        pf.add_startup_node(node);
        pf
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
            let tile = pf.base.nodes.items[n].get_tile();
            if !pf.view.is_water_tile(tile) {
                crate::water_cmd::make_river_and_modify_desert_zone_around(
                    world.water_commands(),
                    tile,
                );
            }
            node = pf.base.nodes.items[n].parent;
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
                node = pf.base.nodes.items[n].parent;
                let center_tile = pf.base.nodes.items[n].get_tile();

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

impl Yapf for YapfRiverBuilder<'_, '_> {
    type Node = YapfRiverBuilderNode;
    /// No follower: `PfFollowNode` steps to each neighbouring tile itself.
    type TrackFollower = ();
    const NODE_LIMIT_WITNESS: Option<usize> = Some(w::GENERATION_YAPF_LIMIT);
    const OPEN_UPDATE_WITNESS: Option<usize> = Some(w::GENERATION_YAPF_OPEN_UPDATE);

    #[inline]
    fn base(&self) -> &CYapfBaseT<YapfRiverBuilderNode> {
        &self.base
    }
    #[inline]
    fn base_mut(&mut self) -> &mut CYapfBaseT<YapfRiverBuilderNode> {
        &mut self.base
    }
    /// `PfDetectDestination`.
    fn pf_detect_destination(&self, n: &YapfRiverBuilderNode) -> bool {
        n.get_tile() == self.end_tile
    }
    /// `PfCalcCost`.
    fn pf_calc_cost(&mut self, n: &mut YapfRiverBuilderNode, (): &()) -> bool {
        let Some(parent) = n.parent else {
            not_reached()
        };
        // `parent->cost + 1 + RandomRange(…)` is unsigned arithmetic stored in the int.
        n.cost = (self.base.nodes.items[parent].cost + 1)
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
        native_assert!(n.estimate >= self.base.nodes.items[parent].estimate);
        true
    }
    /// `PfFollowNode`.
    fn pf_follow_node(&mut self, old_node: usize) {
        let old_tile = self.base.nodes.items[old_node].get_tile();
        for d in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
            let t = old_tile + self.view.dimensions.tile_offs_by_diag_dir(d);
            if self.view.is_valid_tile(t) && river_flows_down(&self.view, old_tile, t) {
                let node = YapfRiverBuilderNode::set(
                    Some(old_node),
                    CYapfNodeKeyTrackDir::set(t, Trackdir::INVALID_TRACKDIR),
                );
                self.add_new_node(node, &());
            }
        }
    }
    /// `TransportTypeChar`.
    fn transport_type_char(&self) -> char {
        '~'
    }
    /// No vehicle drives a river search.
    fn unit_number(&self) -> u16 {
        0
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
