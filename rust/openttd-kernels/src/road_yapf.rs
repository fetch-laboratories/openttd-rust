/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The road pathfinding (`pathfinder/yapf/yapf_road.cpp`), over YAPF's main
//! loop (`yapf_base.rs`), tile origin (`yapf_common.rs`) and node list
//! (`nodelist.rs`). The road vehicle controller keeps the only persistent path.
//!
//! Each entry is a synchronous call under the game-state mutex. A search loads
//! the map descriptor once, at entry: no service it calls loads, resets or
//! yields the map, or reenters the search or the road vehicle owner.
#![allow(unsafe_code)]
use crate::base_station_base::{BaseStation, Station};
use crate::bitmath_func::{find_first_bit, kill_first_bit_u16};
use crate::direction_func::reverse_diag_dir;
use crate::direction_type::DiagDirection;
use crate::follow_track::{CFollowTrackT, RoadContext, get_speed_limit_with_road};
use crate::map_func::World;
use crate::nodelist::{NodeList, Scratch};
use crate::order_type::OrderType;
use crate::pathfinder_func::{calc_closest_station_tile, get_trackdir_bits_for_road};
use crate::pathfinder_type::{
    FindDepotData, YAPF_ROADVEH_PATH_CACHE_DESTINATION_LIMIT, YAPF_ROADVEH_PATH_CACHE_SEGMENTS,
    YAPF_TILE_CORNER_LENGTH, YAPF_TILE_LENGTH,
};
use crate::rail_type::RailTypes;
use crate::road::{PathElement, State};
use crate::road_type::RoadTramType;
use crate::services::Services;
use crate::services_assert::{native_assert, native_check};
use crate::station_map::{get_station_type, is_road_waypoint};
use crate::station_type::{StationID, StationType};
use crate::tile_type::{TILE_SIZE, TileIndex, TileType};
use crate::tilearea::TileArea;
use crate::track_func::{
    diag_dir_to_diag_trackdir, diagdir_reaches_trackdirs, has_trackdir, is_diagonal_trackdir,
    track_status_to_trackdir_bits, trackdir_to_exitdir, trackdir_to_trackdir_bits,
};
use crate::track_type::{Trackdir, TrackdirBits};
use crate::transport_type::TransportType;
use crate::vehicle::VehicleRef;
use crate::yapf_base::{CYapfBaseT, Yapf};
use crate::yapf_common::{octile_distance_cost, set_origin};
use crate::yapf_node::{CYapfNodeKeyExitDir, TrackNode, YapfNode};
use std::cell::OnceCell;

/// What the search reads from the vehicle and `_settings_game.pf.yapf`, filled
/// by [`road_input`] or by a test.
#[derive(Clone, Copy)]
pub(crate) struct Input {
    pub tile: u32,
    pub dest_tile: u32,
    pub max_nodes: i32,
    pub slope: i32,
    pub crossing: i32,
    pub stop: i32,
    pub occupied: i32,
    pub bay: i32,
    pub curve: i32,
    pub bus: u8,
    pub articulated: u8,
    pub trackdir: u8,
}
/// `CYapfRoadNode`: yapf node for road vehicles.
#[derive(Clone, Copy)]
struct CYapfRoadNode {
    key: CYapfNodeKeyExitDir,
    parent: Option<usize>,
    cost: i32,
    estimate: i32,
    is_choice: bool,
    segment_last_tile: TileIndex,
    segment_last_td: Trackdir,
    /// `PfDetectDestinationTile` at the segment end, where `PfCalcCost` has
    /// already observed it. The map cannot change during the search, so the
    /// memo equals a repeated observation.
    destination: Option<bool>,
}
impl TrackNode for CYapfRoadNode {
    /// `CYapfRoadNode::Set`.
    #[inline]
    fn set(parent: Option<(usize, &Self)>, tile: TileIndex, td: Trackdir, is_choice: bool) -> Self {
        Self {
            key: CYapfNodeKeyExitDir::set(tile, td),
            parent: parent.map(|(item, _)| item),
            cost: 0,
            estimate: 0,
            is_choice,
            segment_last_tile: tile,
            segment_last_td: td,
            destination: None,
        }
    }
    #[inline]
    fn set_cost(&mut self, value: i32) {
        self.cost = value;
    }
}

impl YapfNode for CYapfRoadNode {
    type Key = CYapfNodeKeyExitDir;
    #[inline]
    fn key(&self) -> CYapfNodeKeyExitDir {
        self.key
    }
    #[inline]
    fn parent(&self) -> Option<usize> {
        self.parent
    }
    #[inline]
    fn cost(&self) -> i32 {
        self.cost
    }
    #[inline]
    fn estimate(&self) -> i32 {
        self.estimate
    }
    #[inline]
    fn scratch() -> Option<&'static Scratch<Self>> {
        Some(&SCRATCH)
    }
}
/// The road node list's retained scratch; an active search owns what it took.
static SCRATCH: Scratch<CYapfRoadNode> = Scratch::new(None);

/// `CYapfRoad` and `CYapfRoadAnyDepot` in one type: `depot` stands for the
/// `CYapfRoadAnyDepot` instantiation, whose destination is any road depot.
struct CYapfRoad<'a> {
    s: &'a Services,
    world: World<'a>,
    vehicle: VehicleRef,
    settings: Input,
    depot: bool,
    // `CYapfCostRoadT`.
    max_cost: i32,
    // `CYapfDestinationTileRoadT`.
    dest_tile: TileIndex,
    dest_trackdirs: TrackdirBits,
    dest_station: StationID,
    station_type: StationType,
    non_artic: bool,
    // `CYapfBaseT`.
    base: CYapfBaseT<CYapfRoadNode>,
    // The vehicle's road kind, a follower initialised for it, its road context,
    // and its `(GetDisplayMaxSpeed(), current_order.GetMaxSpeed())`: values no
    // search callback can change, read once instead of once per tile step.
    tram: OnceCell<RoadTramType>,
    follower: OnceCell<CFollowTrackT>,
    road: OnceCell<RoadContext>,
    speeds: OnceCell<(i32, u16)>,
}
impl<'a> CYapfRoad<'a> {
    fn new(
        s: &'a Services,
        vehicle: VehicleRef,
        settings: Input,
        depot: bool,
        nodes: NodeList<CYapfRoadNode>,
    ) -> Self {
        Self {
            s,
            world: World::new(s),
            vehicle,
            settings,
            depot,
            max_cost: 0,
            dest_tile: TileIndex::INVALID_TILE,
            dest_trackdirs: TrackdirBits::TRACKDIR_BIT_NONE,
            dest_station: StationID::Invalid,
            station_type: StationType::from_underlying(0),
            non_artic: false,
            base: CYapfBaseT::new(nodes, settings.max_nodes),
            tram: OnceCell::new(),
            follower: OnceCell::new(),
            road: OnceCell::new(),
            speeds: OnceCell::new(),
        }
    }
    /// A search over the retained scratch. The caller holds the game-state
    /// mutex for the complete search.
    fn reused(s: &'a Services, vehicle: VehicleRef, settings: Input, depot: bool) -> Self {
        Self::new(s, vehicle, settings, depot, NodeList::retained())
    }

    /// `GetRoadTramType(v->roadtype)`.
    #[inline]
    fn road_tram_type(&self) -> RoadTramType {
        *self
            .tram
            .get_or_init(|| crate::road::get_road_tram_type(self.vehicle.roadtype()))
    }
    /// `TrackFollower F(Yapf().GetVehicle())`.
    #[inline]
    fn track_follower(&self) -> CFollowTrackT {
        *self.follower.get_or_init(|| {
            CFollowTrackT::vehicle(
                TransportType::TRANSPORT_ROAD,
                Some(self.vehicle),
                RailTypes::INVALID_RAILTYPES,
                true,
            )
        })
    }
    #[inline]
    fn road_context(&self) -> &RoadContext {
        self.road.get_or_init(|| RoadContext {
            road_tram_type: self.road_tram_type(),
            compatible: self.vehicle.compatible_roadtypes(),
        })
    }

    // `CYapfCostRoadT`.

    /// `SlopeCost`.
    #[inline]
    fn slope_cost(&self, tile: TileIndex, next_tile: TileIndex) -> i32 {
        let movement = crate::movement::table(self.s);
        let map = self.world.dimensions;

        /* height of the center of the current tile */
        let x1 = (map.tile_x(tile) * TILE_SIZE).cast_signed();
        let y1 = (map.tile_y(tile) * TILE_SIZE).cast_signed();
        let z1 = movement.get_slope_pixel_z(
            x1 + (TILE_SIZE / 2).cast_signed(),
            y1 + (TILE_SIZE / 2).cast_signed(),
            true,
        );

        /* height of the center of the next tile */
        let x2 = (map.tile_x(next_tile) * TILE_SIZE).cast_signed();
        let y2 = (map.tile_y(next_tile) * TILE_SIZE).cast_signed();
        let z2 = movement.get_slope_pixel_z(
            x2 + (TILE_SIZE / 2).cast_signed(),
            y2 + (TILE_SIZE / 2).cast_signed(),
            true,
        );

        if z2 - z1 > 1 {
            /* Slope up */
            return self.settings.slope;
        }
        0
    }
    /// `OneTileCost`: return one tile cost.
    #[inline]
    fn one_tile_cost(&self, tile: TileIndex, trackdir: Trackdir) -> i32 {
        let mut cost: i32 = 0;
        /* set base cost */
        if is_diagonal_trackdir(trackdir) {
            cost = cost.wrapping_add(YAPF_TILE_LENGTH);
            match self.world.kind(tile) {
                TileType::MP_ROAD => {
                    /* Increase the cost for level crossings */
                    if self.world.is_level_crossing(tile) {
                        cost = cost.wrapping_add(self.settings.crossing);
                    }
                }

                TileType::MP_STATION => {
                    if self.world.asserted(move |m| is_road_waypoint(m, tile)) {
                        return cost;
                    }

                    let rs = crate::road_stop::at(self.s, tile);
                    if self.world.is_drive_through_stop_tile(tile) {
                        /* Increase the cost for drive-through road stops */
                        cost = cost.wrapping_add(self.settings.stop);
                        let dir = trackdir_to_exitdir(trackdir);
                        let offset = self.world.dimensions.tile_offs_by_diag_dir(dir);
                        if !crate::road_stop::is_drive_through_road_stop_continuation(
                            self.s,
                            tile,
                            tile - offset,
                        ) {
                            /* When we're the first road stop in a 'queue' of them we increase
                             * cost based on the fill percentage of the whole queue. */
                            let entry = crate::road_stop::entry_read(rs, dir);
                            cost = cost.wrapping_add(
                                (u32::from(entry.occupied)
                                    .wrapping_mul(self.settings.occupied.cast_unsigned())
                                    / u32::from(entry.length))
                                .cast_signed(),
                            );
                        }
                    } else {
                        /* Increase cost for filled road stops */
                        let busy_bays = u32::from(!crate::road_stop::is_free_bay(rs, 0))
                            + u32::from(!crate::road_stop::is_free_bay(rs, 1));
                        cost = cost.wrapping_add(
                            (self.settings.bay.cast_unsigned().wrapping_mul(busy_bays) / 2)
                                .cast_signed(),
                        );
                    }
                }

                _ => {}
            }
        } else {
            /* non-diagonal trackdir */
            cost = YAPF_TILE_CORNER_LENGTH.wrapping_add(self.settings.curve);
        }
        cost
    }

    // `CYapfDestinationTileRoadT` and `CYapfDestinationAnyDepotRoadT`.

    /// `SetDestination`.
    fn set_destination(&mut self) {
        let order = self.vehicle.current_order();
        if order.is_type(OrderType::OT_GOTO_STATION) {
            self.dest_station = order.get_destination().to_station_id();
            self.station_type = if self.settings.bus != 0 {
                StationType::Bus
            } else {
                StationType::Truck
            };
            self.dest_tile = calc_closest_station_tile(
                self.s,
                self.station_commands(),
                &self.world,
                self.dest_station,
                self.vehicle.tile(),
                self.station_type,
            );
            self.non_artic = self.settings.articulated == 0;
            self.dest_trackdirs = TrackdirBits::INVALID_TRACKDIR_BIT;
        } else if order.is_type(OrderType::OT_GOTO_WAYPOINT) {
            self.dest_station = order.get_destination().to_station_id();
            self.station_type = StationType::RoadWaypoint;
            self.dest_tile = calc_closest_station_tile(
                self.s,
                self.station_commands(),
                &self.world,
                self.dest_station,
                self.vehicle.tile(),
                self.station_type,
            );
            self.non_artic = self.settings.articulated == 0;
            self.dest_trackdirs = TrackdirBits::INVALID_TRACKDIR_BIT;
        } else {
            self.dest_station = StationID::Invalid;
            self.dest_tile = TileIndex::from_base(self.settings.dest_tile);
            self.dest_trackdirs = track_status_to_trackdir_bits(
                crate::movement::table(self.s).get_tile_track_status_in_world(
                    &self.world,
                    self.dest_tile,
                    TransportType::TRANSPORT_ROAD,
                    u32::from(self.road_tram_type().to_underlying()),
                    DiagDirection::INVALID_DIAGDIR,
                ),
            );
        }
    }
    fn station_commands(&self) -> &'a crate::station_cmd::CommandServicesTable {
        // SAFETY: The shared table returns the static station command table.
        unsafe { &*(self.s.station_commands)() }
    }
    /// `GetDestinationStation`.
    fn get_destination_station(&self) -> *mut BaseStation {
        if self.dest_station == StationID::Invalid {
            return std::ptr::null_mut();
        }
        Station::get_if_valid(self.s, self.dest_station)
    }
    /// `PfDetectDestinationTile`.
    #[inline]
    fn pf_detect_destination_tile(&self, tile: TileIndex, trackdir: Trackdir) -> bool {
        if self.depot {
            return self.world.is_road_depot_tile(tile);
        }

        if self.dest_station != StationID::Invalid {
            return self.world.kind(tile) == TileType::MP_STATION
                && self.world.get_station_index(tile) == self.dest_station
                && (self.station_type == self.world.asserted(move |m| get_station_type(m, tile)))
                && (self.non_artic || self.world.is_drive_through_stop_tile(tile));
        }

        tile == self.dest_tile && has_trackdir(self.dest_trackdirs, trackdir)
    }

    // `CYapfFollowRoadT`.

    /// `ChooseRoadTrack`.
    ///
    /// # Safety
    /// `path_cache` is the vehicle's live road owner, which no service reenters.
    unsafe fn choose_road_track(
        &mut self,
        tile: TileIndex,
        enterdir: DiagDirection,
        path_found: &mut bool,
        path_cache: *mut State,
    ) -> Trackdir {
        /* Handle special case - when next tile is destination tile.
         * However, when going to a station the (initial) destination
         * tile might not be a station, but a junction, in which case
         * this method forces the vehicle to jump in circles. */
        if tile == TileIndex::from_base(self.settings.dest_tile)
            && !self
                .vehicle
                .current_order()
                .is_type(OrderType::OT_GOTO_STATION)
        {
            /* choose diagonal trackdir reachable from enterdir */
            return diag_dir_to_diag_trackdir(enterdir);
        }
        /* our source tile will be the next vehicle tile (should be the given one) */
        let src_tile = tile;
        /* get available trackdirs on the start tile */
        let mut src_trackdirs =
            get_trackdir_bits_for_road(crate::movement::table(self.s), tile, self.road_tram_type());
        /* select reachable trackdirs only */
        src_trackdirs &= diagdir_reaches_trackdirs(enterdir);

        /* set origin and destination nodes */
        set_origin(self, src_tile, src_trackdirs);
        self.set_destination();

        /* find the best path */
        *path_found = self.find_path();

        /* if path not found - return INVALID_TRACKDIR */
        let mut next_trackdir = Trackdir::INVALID_TRACKDIR;
        if let Some(mut node) = self.get_best_node() {
            let mut steps: u32 = 0;
            let mut n = node;
            while let Some(parent) = self.base.nodes.items[n].parent {
                steps += 1;
                n = parent;
            }

            /* path was found or at least suggested
             * walk through the path back to its origin */
            while let Some(parent) = self.base.nodes.items[node].parent {
                steps -= 1;
                let item = self.base.nodes.items[node];
                if item.is_choice && steps < YAPF_ROADVEH_PATH_CACHE_SEGMENTS.cast_unsigned() {
                    // SAFETY: No service runs during this short exclusive cache access.
                    unsafe {
                        (*path_cache).path.push(PathElement {
                            trackdir: item.key.td.to_underlying(),
                            tile: item.key.tile.base(),
                        });
                    }
                }
                node = parent;
            }
            /* return trackdir from the best origin node (one of start nodes) */
            let best_next_node = self.base.nodes.items[node];
            native_check!(best_next_node.key.tile == tile);
            next_trackdir = best_next_node.key.td;

            /* Check if target is a station, and cached path leads to within YAPF_ROADVEH_PATH_CACHE_DESTINATION_LIMIT
             * tiles of the dest tile */
            let st = self.get_destination_station();
            if !st.is_null() {
                let stop = crate::road_stop::primary_for_vehicle(self.s, st, self.vehicle);
                if !stop.is_null()
                    && (self
                        .world
                        .is_drive_through_stop_tile(crate::road_stop::xy(stop))
                        || !crate::road_stop::next_for_vehicle(self.s, stop, self.vehicle)
                            .is_null())
                {
                    /* Destination station has at least 2 usable road stops, or first is a drive-through stop,
                     * trim end of path cache within a number of tiles of road stop tile area */
                    let station_type = if crate::road_stop::is_bus(self.s, self.vehicle) {
                        StationType::Bus
                    } else {
                        StationType::Truck
                    };
                    let mut non_cached_area: TileArea =
                        Station::get_tile_area(st, station_type, self.station_commands());
                    non_cached_area.expand(
                        YAPF_ROADVEH_PATH_CACHE_DESTINATION_LIMIT,
                        self.world.dimensions,
                        self.world.size_y(),
                    );

                    /* Find the first tile not contained by the non-cacheable area, and remove from the cache. */
                    // SAFETY: The shared queries have returned; no callback overlaps the borrow.
                    let path = unsafe { &mut (*path_cache).path };
                    let it = path
                        .iter()
                        .position(|pc| {
                            !non_cached_area
                                .contains(TileIndex::from_base(pc.tile), self.world.dimensions)
                        })
                        .unwrap_or(path.len());
                    path.drain(..it);
                }
            }
        }
        next_trackdir
    }
    /// `FindNearestDepot`: find the best depot for a road vehicle.
    fn find_nearest_depot(
        &mut self,
        tile: TileIndex,
        td: Trackdir,
        max_distance: i32,
    ) -> FindDepotData {
        /* Set origin. */
        set_origin(self, tile, trackdir_to_trackdir_bits(td));
        self.max_cost = max_distance;

        /* Find the best path and return if no depot is found. */
        if !self.find_path() {
            return FindDepotData::default();
        }

        /* Return the cost of the best path and its depot. A found path has a best node. */
        self.get_best_node()
            .map_or_else(FindDepotData::default, |n| {
                let n = &self.base.nodes.items[n];
                FindDepotData::new(n.segment_last_tile, n.cost.cast_unsigned(), false)
            })
    }
}

impl Yapf for CYapfRoad<'_> {
    type Node = CYapfRoadNode;
    type TrackFollower = CFollowTrackT;

    #[inline]
    fn base(&self) -> &CYapfBaseT<CYapfRoadNode> {
        &self.base
    }
    #[inline]
    fn base_mut(&mut self) -> &mut CYapfBaseT<CYapfRoadNode> {
        &mut self.base
    }
    /// `PfDetectDestination`: called by YAPF to detect if node ends in the
    /// desired destination.
    #[inline]
    fn pf_detect_destination(&self, n: &CYapfRoadNode) -> bool {
        n.destination.unwrap_or_else(|| {
            self.pf_detect_destination_tile(n.segment_last_tile, n.segment_last_td)
        })
    }
    /// `PfCalcCost`: called by YAPF to calculate the cost from the origin to
    /// the given node. Calculates only the cost of given node, adds it to the
    /// parent node cost and stores the result into `Node::cost` member.
    #[inline]
    fn pf_calc_cost(&mut self, n: &mut CYapfRoadNode, _: &CFollowTrackT) -> bool {
        let mut segment_cost: i32 = 0;
        let mut tiles: u32 = 0;
        /* start at n.key.tile / n.key.td and walk to the end of segment */
        let mut tile = n.key.tile;
        let mut trackdir = n.key.td;
        let parent_cost = n
            .parent
            .map_or(0, |parent| self.base.nodes.items[parent].cost);

        loop {
            /* base tile cost depending on distance between edges */
            segment_cost = segment_cost.wrapping_add(self.one_tile_cost(tile, trackdir));

            /* we have reached the vehicle's destination - segment should end here to avoid target skipping */
            let destination = self.pf_detect_destination_tile(tile, trackdir);
            n.destination = Some(destination);
            if destination {
                break;
            }

            /* Finish if we already exceeded the maximum path cost (i.e. when
             * searching for the nearest depot). */
            if self.max_cost > 0 && parent_cost.wrapping_add(segment_cost) > self.max_cost {
                return false;
            }

            /* stop if we have just entered the depot */
            if self.world.is_road_depot_tile(tile)
                && trackdir
                    == diag_dir_to_diag_trackdir(reverse_diag_dir(
                        self.world.get_road_depot_direction(tile),
                    ))
            {
                /* next time we will reverse and leave the depot */
                break;
            }

            /* if there are no reachable trackdirs on new tile, we have end of road */
            let mut f = self.track_follower();
            if !f.follow_with_road(self.s, tile, trackdir, Some(self.road_context())) {
                break;
            }

            /* if there are more trackdirs available & reachable, we are at the end of segment */
            if TrackdirBits::from_underlying(kill_first_bit_u16(f.new_td_bits.to_underlying()))
                != TrackdirBits::TRACKDIR_BIT_NONE
            {
                break;
            }

            let new_td =
                Trackdir::from_underlying(find_first_bit(u64::from(f.new_td_bits.to_underlying())));

            /* stop if RV is on simple loop with no junctions */
            if f.new_tile == n.key.tile && new_td == n.key.td {
                return false;
            }

            /* if we skipped some tunnel tiles, add their cost */
            segment_cost =
                segment_cost.wrapping_add(f.tiles_skipped.wrapping_mul(YAPF_TILE_LENGTH));
            tiles = tiles.wrapping_add(f.tiles_skipped.wrapping_add(1).cast_unsigned());

            /* add hilly terrain penalty */
            segment_cost = segment_cost.wrapping_add(self.slope_cost(tile, f.new_tile));

            /* add min/max speed penalties */
            let min_speed: i32 = 0;
            let (display_max_speed, order_max_speed) = *self.speeds.get_or_init(|| {
                (
                    <crate::ground_vehicle::RoadVehicle as crate::ground_vehicle::GroundVehicleType>::get_display_max_speed(
                        self.vehicle,
                    ),
                    self.vehicle.current_order().max_speed(),
                )
            });
            let max_veh_speed = display_max_speed.min(i32::from(order_max_speed) * 2);
            let max_speed = get_speed_limit_with_road(
                self.s,
                TransportType::TRANSPORT_ROAD,
                Some(self.vehicle),
                f.old_tile,
                Some(self.road_tram_type()),
            );
            if max_speed < max_veh_speed {
                segment_cost = segment_cost.wrapping_add(
                    YAPF_TILE_LENGTH
                        .wrapping_mul(max_veh_speed.wrapping_sub(max_speed))
                        .wrapping_mul(4_i32.wrapping_add(f.tiles_skipped))
                        / max_veh_speed,
                );
            }
            if min_speed > max_veh_speed {
                segment_cost = segment_cost
                    .wrapping_add(YAPF_TILE_LENGTH.wrapping_mul(min_speed - max_veh_speed));
            }

            /* move to the next tile */
            n.destination = None;
            tile = f.new_tile;
            trackdir = new_td;
            if tiles > crate::map_type::MAX_MAP_SIZE {
                break;
            }
        }

        /* save end of segment back to the node */
        n.segment_last_tile = tile;
        n.segment_last_td = trackdir;

        /* save also tile cost */
        n.cost = parent_cost.wrapping_add(segment_cost);
        true
    }
    /// `PfCalcEstimate`: called by YAPF to calculate cost estimate. Calculates
    /// distance to the destination adds it to the actual cost from origin and
    /// stores the sum to the `Node::estimate`.
    #[inline]
    fn pf_calc_estimate(&self, n: &mut CYapfRoadNode) -> bool {
        if self.depot || self.pf_detect_destination(n) {
            n.estimate = n.cost;
            return true;
        }

        n.estimate = n.cost.wrapping_add(octile_distance_cost(
            self.world.dimensions,
            n.segment_last_tile,
            n.segment_last_td,
            self.dest_tile,
        ));
        native_assert!(self.world.assertions() => n.parent
                .is_some_and(|parent| n.estimate >= self.base.nodes.items[parent].estimate));
        true
    }
    /// `PfFollowNode`: called by YAPF to move from the given node to the next
    /// tile. For each reachable trackdir on the new tile creates new node,
    /// initializes it and adds it to the open list by calling `AddNewNode`.
    #[inline]
    fn pf_follow_node(&mut self, old_node: usize) {
        let n = self.base.nodes.items[old_node];
        let mut f = self.track_follower();
        if f.follow_with_road(
            self.s,
            n.segment_last_tile,
            n.segment_last_td,
            Some(self.road_context()),
        ) {
            self.add_multiple_nodes(old_node, &f);
        }
    }
    /// `TransportTypeChar`.
    fn transport_type_char(&self) -> char {
        'r'
    }
    fn unit_number(&self) -> u16 {
        self.vehicle.unitnumber()
    }
}

/// What `RoadInput` reads, in its order: the vehicle's tile and destination,
/// the seven `pf.yapf` settings, the current order, `IsBus()`,
/// `HasArticulatedPart()`, then the vehicle's trackdir. `GetVehicleTrackdir`
/// belongs to the road vehicle controller, so the caller supplies it.
fn road_input(s: &Services, v: VehicleRef, trackdir: Trackdir) -> Input {
    let settings = s.settings();
    let tile = v.tile().base();
    let dest_tile = v.dest_tile().base();
    // SAFETY: The settings catalog holds canonical process-lifetime addresses.
    let (max_nodes, slope, crossing, stop, occupied, bay, curve) = unsafe {
        (
            settings.max_search_nodes(),
            settings.road_slope_penalty.read(),
            settings.road_crossing_penalty.read(),
            settings.road_stop_penalty.read(),
            settings.road_stop_occupied_penalty.read(),
            settings.road_stop_bay_occupied_penalty.read(),
            settings.road_curve_penalty.read(),
        )
    };
    Input {
        tile,
        dest_tile,
        max_nodes: max_nodes.cast_signed(),
        slope: slope.cast_signed(),
        crossing: crossing.cast_signed(),
        stop: stop.cast_signed(),
        occupied: occupied.cast_signed(),
        bay: bay.cast_signed(),
        curve: curve.cast_signed(),
        bus: u8::from(crate::road_stop::is_bus(s, v)),
        articulated: u8::from(v.has_articulated_part()),
        trackdir: trackdir.to_underlying(),
    }
}

/// `YapfRoadVehicleChooseTrack`: finds the best path for given road vehicle
/// using YAPF.
///
/// # Safety
/// The caller holds the game-state mutex; `v` is the live road vehicle whose
/// road owner `state` is, and no service reenters either.
pub(crate) unsafe fn yapf_road_vehicle_choose_track(
    s: &Services,
    v: VehicleRef,
    state: *mut State,
    tile: TileIndex,
    enterdir: DiagDirection,
    trackdirs: TrackdirBits,
    path_found: &mut bool,
) -> Trackdir {
    // The track search does not read the vehicle's trackdir.
    let input = road_input(s, v, Trackdir::INVALID_TRACKDIR);
    let mut pf = CYapfRoad::reused(s, v, input, false);
    // SAFETY: As this function's contract.
    unsafe { choose_track(&mut pf, state, tile, enterdir, trackdirs, path_found) }
}

/// The body of `YapfRoadVehicleChooseTrack` over a search built for the vehicle.
///
/// # Safety
/// As [`yapf_road_vehicle_choose_track`].
unsafe fn choose_track(
    pf: &mut CYapfRoad<'_>,
    state: *mut State,
    tile: TileIndex,
    enterdir: DiagDirection,
    trackdirs: TrackdirBits,
    path_found: &mut bool,
) -> Trackdir {
    // SAFETY: As this function's contract.
    let td_ret = unsafe { pf.choose_road_track(tile, enterdir, path_found, state) };

    if td_ret == Trackdir::INVALID_TRACKDIR {
        Trackdir::from_underlying(find_first_bit(u64::from(trackdirs.to_underlying())))
    } else {
        td_ret
    }
}

/// `YapfRoadVehicleFindNearestDepot`: used when user sends road vehicle to the
/// nearest depot or if road vehicle needs servicing using YAPF. `trackdir` is
/// the vehicle's `GetVehicleTrackdir()`.
///
/// # Safety
/// The caller holds the game-state mutex; `v` is a live road vehicle and no
/// service reenters it.
pub(crate) unsafe fn yapf_road_vehicle_find_nearest_depot(
    s: &Services,
    v: VehicleRef,
    trackdir: Trackdir,
    max_distance: i32,
) -> FindDepotData {
    let input = road_input(s, v, trackdir);
    let mut pf = CYapfRoad::reused(s, v, input, true);
    find_nearest_depot(&mut pf, max_distance)
}

/// The body of `YapfRoadVehicleFindNearestDepot` from the vehicle's tile and
/// trackdir in `Input`.
fn find_nearest_depot(pf: &mut CYapfRoad<'_>, max_distance: i32) -> FindDepotData {
    let tile = TileIndex::from_base(pf.settings.tile);
    let trackdir = Trackdir::from_underlying(pf.settings.trackdir);

    if !has_trackdir(
        get_trackdir_bits_for_road(crate::movement::table(pf.s), tile, pf.road_tram_type()),
        trackdir,
    ) {
        return FindDepotData::default();
    }

    pf.find_nearest_depot(tile, trackdir, max_distance)
}

#[cfg(test)]
mod tests {
    use super::{CYapfRoad, CYapfRoadNode, Input, road_input};
    use crate::direction_type::DiagDirection;
    use crate::map_func::fixture::TestMap;
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation};
    use crate::nodelist::NodeList;
    use crate::order_type::OrderType;
    use crate::services::Services;
    use crate::tile_type::TileIndex;
    use crate::track_type::{Trackdir, TrackdirBits};
    use crate::vehicle::VehicleRef;
    use crate::yapf_base::Yapf;
    use crate::yapf_node::TrackNode;
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::ptr::{self, NonNull};

    extern "C" fn unexpected_random(_: *mut c_void) -> u32 {
        unreachable!()
    }

    thread_local! {
        static STATION_COMMANDS: crate::station_cmd::CommandServicesTable =
            crate::station_cmd::CommandServicesTable {
                road_waypoint_tile_area: absent_area,
                stop_area: absent_stop_area,
                ..crate::test_tables::STATION_COMMANDS
            };
        /// The pool of the stations below, their signs at tile 7 and without a tile area:
        /// station 0, which has no road stop, and a waypoint.
        static STATIONS: *const *const crate::pool::PoolDescriptor = {
            use crate::base_station_base::{add_facilities, set_xy};
            use crate::station_type::{StationFacilities, StationFacility};
            let stations = Box::leak(Box::new(crate::test_kit::TestStations::new()));
            for (id, facility) in [
                (STATION, StationFacility::BusStop),
                (WAYPOINT, StationFacility::Waypoint),
            ] {
                stations.add(id, |st| {
                    set_xy(st, TileIndex::from_base(7));
                    add_facilities(st, StationFacilities::from_element(facility));
                });
            }
            stations.slot()
        };
    }
    const STATION: crate::station_type::StationID = crate::station_type::StationID::from_base(0);
    const WAYPOINT: crate::station_type::StationID =
        crate::station_type::StationID::from_base(4321);
    extern "C" fn absent_area(
        wp: *mut crate::base_station_base::BaseStation,
    ) -> *mut crate::tilearea::TileArea {
        assert_eq!(crate::base_station_base::index(wp), WAYPOINT);
        absent_stop_area(wp, false)
    }
    extern "C" fn absent_stop_area(
        _: *mut crate::base_station_base::BaseStation,
        _: bool,
    ) -> *mut crate::tilearea::TileArea {
        Box::into_raw(Box::new(crate::tilearea::TileArea::new(
            TileIndex::INVALID_TILE,
            0,
            0,
        )))
    }
    extern "C" fn no_stop(
        _: *mut crate::base_station_base::BaseStation,
        _: bool,
    ) -> *mut crate::roadstop_base::RoadStop {
        ptr::null_mut()
    }
    extern "C" fn no_road_stops() -> *const crate::road_stop::RoadStopServices {
        const STOPS: crate::road_stop::RoadStopServices = crate::road_stop::RoadStopServices {
            primary: crate::test_tables::unreachable2,
            head: no_stop,
            is_bus: crate::test_tables::const_true1,
        };
        &STOPS
    }
    extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
        STATION_COMMANDS.with(ptr::from_ref)
    }
    /// A 64 by 64 map with an empty allocation, with recorded native
    /// assertions. The tables live for the test process.
    fn shared() -> Services {
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: ptr::null(),
                extended: ptr::null(),
                count: 0,
                assertions: true,
            },
            6,
        );
        crate::services_assert::clear_failures();
        let movement = Box::leak(Box::new(crate::movement::MovementServices {
            ..crate::test_tables::MOVEMENT
        }));
        let s = Services {
            movement,
            road_stops: no_road_stops,
            station_commands,
            station_pool: STATIONS.with(|pool| *pool),
            ..crate::services::fixture(ptr::null_mut(), unexpected_random)
        };
        movement.shared = Box::leak(Box::new(s));
        s
    }
    fn input() -> Input {
        Input {
            tile: 0,
            dest_tile: 0,
            max_nodes: 0,
            slope: 0,
            crossing: 0,
            stop: 0,
            occupied: 0,
            bay: 0,
            curve: 0,
            bus: 0,
            articulated: 0,
            trackdir: 0,
        }
    }
    /// A search for a road vehicle record that lives for the test process, with no order.
    fn search(s: &Services, input: Input) -> CYapfRoad<'_> {
        search_to(s, input, OrderType::OT_NOTHING, 0)
    }
    /// A search for a road vehicle record that lives for the test process, whose current
    /// order's stored type byte is `order_type` and its destination `dest`: a road vehicle of
    /// `ROADTYPE_ROAD`, powered on road.
    #[expect(
        unsafe_code,
        reason = "attaches the leaked order and road states to the live record"
    )]
    fn search_to(s: &Services, input: Input, order_type: OrderType, dest: u16) -> CYapfRoad<'_> {
        let record = crate::vehicle_base::VehicleRecord::new(
            ptr::null_mut(),
            crate::vehicle_type::VehicleType::VEH_ROAD,
        );
        let orders = Box::leak(Box::new(crate::orders::VehicleOrders {
            current_order: std::mem::MaybeUninit::new(crate::orders::Order {
                r#type: order_type.to_underlying(),
                flags: 0,
                dest,
                refit_cargo: 0,
                wait_time: 0,
                travel_time: 0,
                max_speed: 0,
            }),
            orders: ptr::null_mut(),
            next_shared: ptr::null_mut(),
            previous_shared: ptr::null_mut(),
        }));
        let road = Box::leak(Box::<crate::road::State>::default());
        road.fields.roadtype = crate::road_type::RoadType::ROADTYPE_ROAD;
        road.fields.compatible_roadtypes =
            crate::road_type::RoadTypes::from_element(crate::road_type::RoadType::ROADTYPE_ROAD);
        // SAFETY: The record is live and owned by the search.
        unsafe {
            (*record).orders = orders;
            (*record).road = &raw mut road.fields;
        }
        CYapfRoad::new(
            s,
            VehicleRef(NonNull::new(record).unwrap()),
            input,
            false,
            NodeList::new(),
        )
    }

    #[test]
    fn original_heap_ties_and_arbitrary_removal() {
        // Replaces the native heap probe with the same operations on the open-list heap.
        // Expected results were captured from unchanged OpenTTD 15.3
        // (14ec60f248547d4d062a1160f0fc26d742319888), misc/binaryheap.hpp,
        // using the former native fixture's CBinaryHeapT loop. Saves do not
        // expose these intermediate ties, internal/last removals and replacements.
        let s = shared();
        let mut pf = search(&s, input());
        for estimate in [100, 100, 100, 50, 100, 200, 50, 100] {
            let mut node = CYapfRoadNode::set(
                None,
                TileIndex::from_base(0),
                Trackdir::from_underlying(0),
                false,
            );
            node.estimate = estimate;
            pf.base.nodes.items.push(node);
        }
        let include = |pf: &mut CYapfRoad<'_>, item| {
            let items = &pf.base.nodes.items;
            pf.base
                .nodes
                .open_queue
                .include(item, |a, b| items[a].estimate < items[b].estimate);
        };
        let remove = |pf: &mut CYapfRoad<'_>, item| {
            let items = &pf.base.nodes.items;
            pf.base
                .nodes
                .open_queue
                .remove(item, |a, b| items[a].estimate < items[b].estimate);
        };
        let commands = [
            0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 2, 2, 2, 2, 2, 2, 2, 2, 0, 0, 2,
        ];
        let values = [
            0, 1, 2, 3, 4, 5, 6, 7, 1, 7, 1, 7, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 0,
        ];
        let expected = [
            0, 0, 0, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 6, 1, 0, 4, 2, 7, 5, 1, 1, 1,
        ];
        for ((command, value), expected) in commands.into_iter().zip(values).zip(expected) {
            let actual = match command {
                0 => {
                    include(&mut pf, value);
                    pf.base.nodes.open_queue.first().unwrap()
                }
                1 => {
                    remove(&mut pf, value);
                    pf.base.nodes.open_queue.first().unwrap()
                }
                2 => {
                    let first = pf.base.nodes.open_queue.first().unwrap();
                    remove(&mut pf, first);
                    first
                }
                _ => unreachable!(),
            };
            assert_eq!(actual, expected);
        }
    }

    thread_local! {
        static BUS: Cell<bool> = const { Cell::new(false) };
        static ROAD_STOPS: crate::road_stop::RoadStopServices = crate::road_stop::RoadStopServices {
            primary: crate::test_tables::unreachable2,
            head: crate::test_tables::unreachable2,
            is_bus,
        };
    }
    extern "C" fn is_bus(_: VehicleRef) -> bool {
        BUS.get()
    }
    extern "C" fn road_stops() -> *const crate::road_stop::RoadStopServices {
        ROAD_STOPS.with(ptr::from_ref)
    }

    #[test]
    fn road_input_reads_each_setting_and_vehicle_fact_into_its_own_field() {
        // Seven distinct settings, so a swapped pair fails, which the play
        // scenarios cannot show at default settings.
        let values = [101_u32, 102, 103, 104, 105, 106, 107];
        let settings = crate::settings_type::SettingAddresses {
            max_search_nodes: &raw const values[0],
            road_slope_penalty: &raw const values[1],
            road_crossing_penalty: &raw const values[2],
            road_stop_penalty: &raw const values[3],
            road_stop_occupied_penalty: &raw const values[4],
            road_stop_bay_occupied_penalty: &raw const values[5],
            road_curve_penalty: &raw const values[6],
            ..crate::settings_type::SettingAddresses::NULL
        };
        let s = Services {
            settings: &raw const settings,
            road_stops,
            ..shared()
        };
        let front = crate::vehicle_base::VehicleRecord::new(
            ptr::null_mut(),
            crate::vehicle_type::VehicleType::VEH_ROAD,
        );
        let part = crate::vehicle_base::VehicleRecord::new(
            ptr::null_mut(),
            crate::vehicle_type::VehicleType::VEH_ROAD,
        );
        // SAFETY: Both records are live and owned by this test.
        unsafe {
            (*front).tile = TileIndex::from_base(1111);
            (*front).dest_tile = TileIndex::from_base(2222);
            (*part).subtype = 1
                << crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_ARTICULATED_PART
                    .to_underlying();
        }
        let v = VehicleRef(NonNull::new(front).unwrap());
        for (bus, articulated, trackdir) in [
            (true, true, Trackdir::TRACKDIR_LEFT_S),
            (false, false, Trackdir::TRACKDIR_Y_NW),
        ] {
            BUS.set(bus);
            // SAFETY: Both records are live and owned by this test.
            unsafe { (*front).next = if articulated { part } else { ptr::null_mut() } };
            let input = road_input(&s, v, trackdir);
            assert_eq!(
                (input.tile, input.dest_tile),
                (1111, 2222),
                "tile and destination"
            );
            assert_eq!(
                [
                    input.max_nodes,
                    input.slope,
                    input.crossing,
                    input.stop,
                    input.occupied,
                    input.bay,
                    input.curve,
                ],
                [101, 102, 103, 104, 105, 106, 107],
                "settings in RoadInput's order"
            );
            assert_eq!(
                (input.bus, input.articulated, input.trackdir),
                (
                    u8::from(bus),
                    u8::from(articulated),
                    trackdir.to_underlying()
                )
            );
        }
        // SAFETY: The records came from `VehicleRecord::new` and are released once.
        unsafe {
            crate::vehicle_base::VehicleRecord::delete(part);
            crate::vehicle_base::VehicleRecord::delete(front);
        }
    }

    #[test]
    fn lowered_child_estimate_records_pf_calc_estimate_assertion() {
        if crate::services_assert::isolate_test_record(
            "road_yapf::tests::lowered_child_estimate_records_pf_calc_estimate_assertion",
        ) {
            return;
        }
        let s = shared();
        let mut pf = search(&s, input());
        pf.dest_tile = TileIndex::from_base(40 + 40 * 64);
        let mut parent = CYapfRoadNode::set(
            None,
            TileIndex::from_base(0),
            Trackdir::TRACKDIR_X_NE,
            false,
        );
        parent.estimate = 10_000;
        pf.base.nodes.items.push(parent);
        let mut child = CYapfRoadNode::set(
            Some((0, &parent)),
            TileIndex::from_base(39 + 40 * 64),
            Trackdir::TRACKDIR_X_SW,
            false,
        );
        child.destination = Some(false);
        child.cost = 100;
        assert!(pf.pf_calc_estimate(&mut child));
        assert_eq!(crate::services_assert::failure_count(), 1);

        // An estimate at or above the parent's passes.
        pf.base.nodes.items[0].estimate = child.estimate;
        assert!(pf.pf_calc_estimate(&mut child));
        assert_eq!(crate::services_assert::failure_count(), 1);
    }

    #[test]
    fn best_origin_node_on_another_tile_records_choose_road_track_assertion() {
        if crate::services_assert::isolate_test_record(
            "road_yapf::tests::best_origin_node_on_another_tile_records_choose_road_track_assertion",
        ) {
            return;
        }
        let s = shared();
        // A zeroed 64 by 64 map: every tile is `MP_CLEAR`.
        let base: Vec<_> = (0..4096)
            .map(|_| BaseTileLayout {
                kind: 0,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        let extended: Vec<_> = (0..4096)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: base.as_ptr(),
                extended: extended.as_ptr(),
                count: 4096,
                assertions: true,
            },
            6,
        );
        let mut pf = search_to(&s, input(), OrderType::OT_GOTO_STATION, 0);
        let mut state = crate::road::State::default();
        // A destination origin node on tile 2, where the vehicle's next tile is
        // tile 3: unreachable from SetOrigin, which places every origin on it.
        let mut origin = CYapfRoadNode::set(
            None,
            TileIndex::from_base(2),
            Trackdir::TRACKDIR_X_NE,
            false,
        );
        origin.destination = Some(true);
        pf.base.nodes.items.push(origin);
        pf.base.nodes.insert_open_node(0);
        let mut path_found = false;
        // SAFETY: The test owns the road state; no service reenters it.
        let td = unsafe {
            pf.choose_road_track(
                TileIndex::from_base(3),
                DiagDirection::DIAGDIR_NE,
                &mut path_found,
                &raw mut state,
            )
        };
        assert!(path_found);
        assert_eq!(td, Trackdir::TRACKDIR_X_NE);
        assert_eq!(crate::services_assert::failure_count(), 1);
        assert!(state.path.is_empty());
        // Leave the thread's fixture map empty, as `shared` installs it.
        shared();
    }

    /// `SetDestination` reads the live order: a waypoint order, whose stored type byte carries
    /// a flag above the type bits, selects the waypoint of its destination as a road-waypoint
    /// destination, at the tile `CalcClosestStationTile` gives for an absent area (the sign).
    #[test]
    fn a_waypoint_order_selects_its_waypoint_as_the_destination() {
        let s = shared();
        let waypoint =
            OrderType::from_underlying(OrderType::OT_GOTO_WAYPOINT.to_underlying() | 0x40);
        let mut pf = search_to(&s, input(), waypoint, 4321);
        pf.set_destination();
        assert_eq!(
            pf.dest_station,
            crate::station_type::StationID::from_base(4321)
        );
        assert_eq!(
            pf.station_type,
            crate::station_type::StationType::RoadWaypoint
        );
        assert_eq!(pf.dest_tile, TileIndex::from_base(7));
        assert_eq!(pf.dest_trackdirs, TrackdirBits::INVALID_TRACKDIR_BIT);
        assert_eq!(crate::services_assert::failure_count(), 0);
        // Leave the thread's fixture map empty, as `shared` installs it.
        shared();
    }

    const NOT_REACHED_EXIT: i32 = 86;
    extern "C" fn not_reached(_: *const u8, _: usize, _: u32) {
        std::process::exit(NOT_REACHED_EXIT);
    }
    extern "C" fn no_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {}

    #[test]
    fn closed_node_bettered_by_a_new_node_takes_the_native_unreachable_path() {
        // The native unreachable path ends the process, so the search runs in a
        // child whose `NOT_REACHED` service exits with a code the parent checks.
        const NAME: &str = "road_yapf::tests::closed_node_bettered_by_a_new_node_takes_the_native_unreachable_path";
        const CHILD: &str = "OPENTTD_ROAD_YAPF_NOT_REACHED_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", NAME])
                .env(CHILD, "1")
                .env(crate::services_assert::ISOLATED_CHILD, "1")
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(NOT_REACHED_EXIT));
            return;
        }
        let s: &'static Services = Box::leak(Box::new(Services {
            not_reached,
            ..shared()
        }));
        // SAFETY: The fixture's map statics belong to this thread, which runs every
        // assertion in the child.
        unsafe { crate::services_assert::bind_test_policy(no_assertion, s) };
        let destination = TileIndex::from_base(10 + 10 * 64);
        let mut pf = search(s, input());
        pf.dest_tile = destination;
        pf.dest_trackdirs = TrackdirBits::INVALID_TRACKDIR_BIT;
        // A closed node keyed by the destination tile and the north-east exit.
        let mut closed = CYapfRoadNode::set(None, destination, Trackdir::TRACKDIR_X_NE, false);
        closed.estimate = 1000;
        pf.base.nodes.items.push(closed);
        pf.base.nodes.insert_closed_node(0);
        // A curve with the same exit on the destination costs 71 and reads no
        // map field: its estimate betters the closed node's.
        let follower = pf.track_follower();
        pf.add_new_node(
            CYapfRoadNode::set(
                Some((0, &closed)),
                destination,
                Trackdir::TRACKDIR_UPPER_E,
                false,
            ),
            &follower,
        );
    }

    /// The native road fixture's tables over a map the test binds, with `road_type_speed` as
    /// given; the vehicle's road kind and compatible types are its road state's. The tests'
    /// searches take a fresh `NodeList` where the retired exports took the
    /// retained scratch (`CYapfRoad::reused`); `nodelist`'s tests cover that
    /// storage's reset.
    fn road_services(
        road_type_speed: extern "C" fn(crate::road_type::RoadType) -> u16,
        configure: impl FnOnce(&mut Services),
    ) -> Services {
        let mut s = shared();
        let movement = Box::leak(Box::new(crate::movement::MovementServices {
            road_type_speed,
            ..crate::test_tables::MOVEMENT
        }));
        s.movement = movement;
        configure(&mut s);
        movement.shared = Box::leak(Box::new(s));
        s
    }
    /// A road vehicle record of company 0 that lives for the test process, with no
    /// order and the native fixture's order speed limit of 40: a road vehicle of
    /// `ROADTYPE_ROAD`, powered on road.
    #[expect(unsafe_code, reason = "fills the fresh record the test leaks")]
    fn road_vehicle(cached_max_speed: u16) -> VehicleRef {
        let record = crate::vehicle_base::VehicleRecord::new(
            ptr::null_mut(),
            crate::vehicle_type::VehicleType::VEH_ROAD,
        );
        let orders = Box::leak(Box::new(crate::orders::VehicleOrders {
            current_order: std::mem::MaybeUninit::new(crate::orders::Order {
                max_speed: 40,
                ..crate::orders::Order::default()
            }),
            orders: ptr::null_mut(),
            next_shared: ptr::null_mut(),
            previous_shared: ptr::null_mut(),
        }));
        // SAFETY: The record is live and owned by the test.
        unsafe {
            (*record).orders = orders;
            (*record).owner = crate::company_type::CompanyID::from_base(0);
            (*record).cached_max_speed = cached_max_speed;
        }
        let road = Box::leak(Box::<crate::road::State>::default());
        road.fields.roadtype = crate::road_type::RoadType::ROADTYPE_ROAD;
        road.fields.compatible_roadtypes =
            crate::road_type::RoadTypes::from_element(crate::road_type::RoadType::ROADTYPE_ROAD);
        // SAFETY: As above.
        unsafe { (*record).road = &raw mut road.fields };
        VehicleRef(NonNull::new(record).unwrap())
    }
    /// The native fixture's `Tile(t, MP_ROAD, m5)`: a road tile whose other fields are zero.
    fn road_tile(map: &mut TestMap, t: u32, m5: u8) {
        let t = TileIndex::from_base(t);
        map.set_tile_type(t, crate::tile_type::TileType::MP_ROAD);
        map.set_m5(t, m5);
    }

    /// The origin masks `ChooseRoadTrack` applies, against `track_func.h`'s
    /// `DiagdirReachesTrackdirs` (`_exitdir_reaches_trackdirs`) written out here.
    /// Each case's start tile carries one road trackdir, as its road bits and
    /// one-way state leave it; its exit neighbour is a full junction and the
    /// destination tile, so a reachable origin finds the destination one step on.
    #[test]
    #[expect(unsafe_code, reason = "runs the search over the test's own road owner")]
    fn origin_masks_match_the_shared_track_constants() {
        const START: u32 = 32 + 32 * 64;
        const BITS: [u8; 6] = [10, 5, 9, 6, 3, 12];
        const EXIT_OFFSET: [i32; 4] = [-1, 64, 1, -64];
        // NE: X_NE, LOWER_E, LEFT_N; SE: Y_SE, LEFT_S, UPPER_E;
        // SW: X_SW, UPPER_W, RIGHT_S; NW: Y_NW, RIGHT_N, LOWER_W.
        const REACHES: [u16; 4] = [
            1 << 0 | 1 << 3 | 1 << 12,
            1 << 1 | 1 << 4 | 1 << 2,
            1 << 8 | 1 << 10 | 1 << 5,
            1 << 9 | 1 << 13 | 1 << 11,
        ];
        let mut state = Box::<crate::road::State>::default();
        for entry in 0..4_u8 {
            for td in (0..14_u8).filter(|td| *td != 6 && *td != 7) {
                let s = road_services(crate::test_tables::const_default1, |_| {});
                let mut map = TestMap::new(6, 6);
                road_tile(
                    &mut map,
                    START,
                    BITS[usize::from(td & 7)] | (if td > 7 { 1 } else { 2 }) << 4,
                );
                let exitdir = crate::track_func::trackdir_to_exitdir(Trackdir::from_underlying(td));
                let exit =
                    START.wrapping_add_signed(EXIT_OFFSET[usize::from(exitdir.to_underlying())]);
                road_tile(&mut map, exit, 15);
                let mut pf = CYapfRoad::new(
                    &s,
                    road_vehicle(0),
                    Input {
                        dest_tile: exit,
                        ..input()
                    },
                    false,
                    NodeList::new(),
                );
                let mut path_found = true;
                // SAFETY: The test's road owner is exclusive to the search.
                let direction = unsafe {
                    super::choose_track(
                        &mut pf,
                        &raw mut *state,
                        TileIndex::from_base(START),
                        DiagDirection::from_underlying(entry),
                        TrackdirBits::TRACKDIR_BIT_Y_NW,
                        &mut path_found,
                    )
                };
                let reachable = REACHES[usize::from(entry)] & (1 << td) != 0;
                let at = format!("entry {entry} td {td}");
                assert_eq!(
                    direction,
                    if reachable {
                        Trackdir::from_underlying(td)
                    } else {
                        Trackdir::TRACKDIR_Y_NW
                    },
                    "{at}"
                );
                assert_eq!(path_found, reachable, "{at}");
            }
        }
    }

    /// Low limits and open-key replacement in the production depot search on a
    /// concrete junction grid with the production follower. Each row is what the
    /// unchanged `CYapfBaseT` over `CRoadNodeList` gave on this grid with the same
    /// costs and a zero estimate, at merge 227 (`a503eead70`): limit, distance,
    /// max cost, found, the best node's segment end (none when absent) and cost,
    /// `num_steps`, `OpenCount`, `ClosedCount` and `stats_cost_calcs`.
    #[test]
    fn low_limit_timing_and_exit_key_replacement_match_the_unchanged_base() {
        const START: u32 = 32 + 32 * 64;
        #[rustfmt::skip]
        /// Limit, distance, max cost, found, tile, cost, `num_steps`, open, closed, calcs.
        type Row = (i32, u32, i32, bool, Option<u32>, i32, i32, i32, i32, i32);
        const ROWS: [Row; 32] = [
            (0, 2, 0, true, Some(2078), 200, 10, 19, 9, 27),
            (0, 2, 70, false, None, 0, 2, 0, 1, 3),
            (0, 2, 71, false, None, 0, 4, 0, 3, 9),
            (0, 2, 100, true, Some(2078), 200, 4, 1, 3, 9),
            (0, 10, 0, true, Some(2070), 1000, 968, 170, 967, 2901),
            (0, 10, 70, false, None, 0, 2, 0, 1, 3),
            (0, 10, 71, false, None, 0, 4, 0, 3, 9),
            (0, 10, 100, false, None, 0, 5, 0, 4, 12),
            (1, 2, 0, false, Some(2078), 200, 2, 6, 1, 6),
            (1, 2, 70, false, None, 0, 2, 0, 1, 3),
            (1, 2, 71, false, Some(2079), 71, 2, 2, 1, 6),
            (1, 2, 100, false, Some(2078), 200, 2, 3, 1, 6),
            (1, 10, 0, false, Some(2079), 100, 2, 6, 1, 6),
            (1, 10, 70, false, None, 0, 2, 0, 1, 3),
            (1, 10, 71, false, Some(2079), 71, 2, 2, 1, 6),
            (1, 10, 100, false, Some(2079), 100, 2, 3, 1, 6),
            (2, 2, 0, false, Some(2078), 200, 3, 8, 2, 9),
            (2, 2, 70, false, None, 0, 2, 0, 1, 3),
            (2, 2, 71, false, Some(2079), 71, 3, 1, 2, 9),
            (2, 2, 100, false, Some(2078), 200, 3, 2, 2, 9),
            (2, 10, 0, false, Some(2079), 100, 3, 8, 2, 9),
            (2, 10, 70, false, None, 0, 2, 0, 1, 3),
            (2, 10, 71, false, Some(2079), 71, 3, 1, 2, 9),
            (2, 10, 100, false, Some(2079), 100, 3, 2, 2, 9),
            (7, 2, 0, false, Some(2078), 200, 8, 18, 7, 24),
            (7, 2, 70, false, None, 0, 2, 0, 1, 3),
            (7, 2, 71, false, Some(2079), 71, 4, 0, 3, 9),
            (7, 2, 100, true, Some(2078), 200, 4, 1, 3, 9),
            (7, 10, 0, false, Some(2079), 100, 8, 18, 7, 24),
            (7, 10, 70, false, None, 0, 2, 0, 1, 3),
            (7, 10, 71, false, Some(2079), 71, 4, 0, 3, 9),
            (7, 10, 100, false, Some(2079), 100, 5, 0, 4, 12),
        ];
        let s = road_services(crate::test_tables::const_default1, |_| {});
        let mut map = TestMap::new(6, 6);
        for t in 0..64 * 64 {
            road_tile(&mut map, t, 15);
        }
        let v = road_vehicle(0);
        for (limit, distance, max_cost, found, tile, cost, rounds, open, closed, calcs) in ROWS {
            let at = format!("limit {limit} distance {distance} max cost {max_cost}");
            let goal = TileIndex::from_base(START - distance);
            // A road depot facing south-west.
            map.set_m5(goal, 0x82);
            let mut pf = CYapfRoad::new(
                &s,
                v,
                Input {
                    max_nodes: limit,
                    tile: START,
                    ..input()
                },
                true,
                NodeList::new(),
            );
            super::find_nearest_depot(&mut pf, max_cost);
            // A failed limited search still reports its best node.
            let best = pf.get_best_node().map(|n| pf.base.nodes.items[n]);
            assert_eq!(pf.base.best_dest_node.is_some(), found, "{at}");
            assert_eq!(best.map(|n| n.segment_last_tile.base()), tile, "{at}");
            assert_eq!(best.map_or(0, |n| n.cost), cost, "{at}");
            assert_eq!(pf.base.num_steps, rounds, "{at}");
            assert_eq!(pf.base.nodes.open_count(), open, "{at}");
            assert_eq!(pf.base.nodes.closed_count(), closed, "{at}");
            assert_eq!(pf.base.stats_cost_calcs, calcs, "{at}");
            map.set_m5(goal, 15);
        }
    }

    thread_local! {
        static ROAD_LIMITS: Cell<u32> = const { Cell::new(0) };
    }
    extern "C" fn counted_road_limit(_: crate::road_type::RoadType) -> u16 {
        ROAD_LIMITS.set(ROAD_LIMITS.get() + 1);
        40
    }
    /// `ApplyFoundationToSlope` (`landscape.cpp`) for the foundations this
    /// fixture's slopes reach: none, and an inclined one.
    extern "C" fn apply_foundation(
        f: crate::slope_type::Foundation,
        slope: crate::slope_type::Slope,
    ) -> crate::services::FoundationSlope {
        use crate::slope_type::{Corner, Foundation, Slope};
        let highest = || crate::slope_func::get_highest_slope_corner(slope, || unreachable!());
        let z = i32::from(crate::slope_func::is_steep_slope(slope));
        let slope = match f {
            Foundation::FOUNDATION_NONE => {
                return crate::services::FoundationSlope { z: 0, slope };
            }
            Foundation::FOUNDATION_INCLINED_X => {
                if matches!(highest(), Corner::CORNER_W | Corner::CORNER_S) {
                    Slope::SLOPE_SW
                } else {
                    Slope::SLOPE_NE
                }
            }
            Foundation::FOUNDATION_INCLINED_Y => {
                if matches!(highest(), Corner::CORNER_S | Corner::CORNER_E) {
                    Slope::SLOPE_SE
                } else {
                    Slope::SLOPE_NW
                }
            }
            _ => unreachable!("the fixture's slopes take no other foundation"),
        };
        crate::services::FoundationSlope { z, slope }
    }

    /// The road type limit is observed once per accepted continuation, after the
    /// transient rejection, destination, junction and cost-limit checks; the
    /// order's speed limit beside it is read in place from the vehicle record.
    #[test]
    fn accepted_traversal_is_observed_once_after_transient_exits() {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Mode {
            Rejected,
            Junction,
            Destination,
            MaxCost,
            Accepted,
            Startup,
        }
        use Mode::{Accepted, Destination, Junction, MaxCost, Rejected, Startup};
        // A one-way NE road along row 2, clear of the map edge, so that no step from
        // its tiles leaves the map: a missing next tile cannot be replaced by a
        // reversal.
        const ROW: u32 = 2 * 64 + 31;
        // ROAD_X with its one-way bits.
        const ONE_WAY_X: u8 = 0b1010 | 0x20;
        for mode in [Rejected, Junction, Destination, MaxCost, Accepted, Startup] {
            let s = road_services(counted_road_limit, |s| {
                s.apply_foundation = apply_foundation;
            });
            let mut map = TestMap::new(6, 6);
            for t in [ROW + 3, ROW + 2, ROW + 1, ROW] {
                road_tile(&mut map, t, ONE_WAY_X);
            }
            if mode == Rejected {
                map.set_tile_type(
                    TileIndex::from_base(ROW + 1),
                    crate::tile_type::TileType::MP_CLEAR,
                );
                map.set_m5(TileIndex::from_base(ROW + 1), 0);
            }
            // The goal is a depot facing south-west. In Junction mode the junction
            // takes the goal's tile, there is no depot, and the junction's exits are
            // unenterable, so that no continuation is accepted.
            if mode == Junction {
                map.set_m5(TileIndex::from_base(ROW + 1), 15);
                map.set_tile_type(
                    TileIndex::from_base(ROW),
                    crate::tile_type::TileType::MP_CLEAR,
                );
                map.set_m5(TileIndex::from_base(ROW), 0);
            } else if mode != Rejected {
                let depot = match mode {
                    Startup => ROW + 3,
                    Destination => ROW + 2,
                    _ => ROW + 1,
                };
                map.set_m5(TileIndex::from_base(depot), 0x80 | 2);
            }
            // Raising the north corner of tile ROW + 1 raises its centre above flat
            // tile ROW + 2, so the accepted step pays the uphill penalty.
            map.set_height(TileIndex::from_base(ROW + 1), 1);
            ROAD_LIMITS.set(0);
            // `RoadVehicle::GetDisplayMaxSpeed()` is 100. The fixture's order limit of
            // 40 caps the vehicle at 80, under its display speed of 100, so the
            // accepted step pays 100 * (80 - 40) * 4 / 80 = 200 for the road limit of
            // 40; an unlimited order would pay 240, for a cost of 457 instead of 417.
            let mut pf = CYapfRoad::new(
                &s,
                road_vehicle(200),
                Input {
                    tile: ROW + 3,
                    slope: 17,
                    ..input()
                },
                true,
                NodeList::new(),
            );
            super::find_nearest_depot(&mut pf, if mode == MaxCost { 99 } else { 0 });
            let found = pf.base.best_dest_node.is_some();
            let cost = pf
                .get_best_node()
                .map_or(0, |n| pf.base.nodes.items[n].cost);
            let at = format!("{mode:?}");
            if mode == Accepted {
                assert_eq!(ROAD_LIMITS.get(), 1, "{at}");
                assert!(found, "{at}");
                assert_eq!(cost, 417, "{at}");
            } else {
                assert_eq!(ROAD_LIMITS.get(), 0, "{at}");
                match mode {
                    Destination => assert_eq!((found, cost), (true, 100), "{at}"),
                    Startup => assert_eq!((found, cost), (true, 0), "{at}"),
                    Rejected | MaxCost => assert!(!found, "{at}"),
                    _ => {}
                }
            }
        }
    }
}
