/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The ship pathfinding (`pathfinder/yapf/yapf_ship.cpp`) and its water region
//! search (`yapf_ship_regions.cpp`), over YAPF's main loop (`yapf_base.rs`),
//! tile origin (`yapf_common.rs`) and node list (`nodelist.rs`); and the
//! ship's path cache, which the C++ `Ship` shell holds through `ShipPathCache`.
//!
//! Each entry is a synchronous call under the game-state mutex. A search loads
//! the map descriptor and resolves the water region owner once, at entry, and
//! forms `&mut Regions` only for the length of each `water_regions` call. No
//! service a search calls loads, resets or yields the map, replaces the region
//! owner, or reenters the search, the path cache or the ship controller.
//!
//! The path-cache contract of the exports: each cache pointer comes from
//! `openttd_rust_ship_state_path` of a live ship owner and is exclusive for the
//! call; an index is below the cache's size.
use crate::bitmath_func::has_bit;
use crate::direction_func::{diag_dir_difference, reverse_diag_dir};
use crate::direction_type::{DiagDirDiff, DiagDirection, Direction};
use crate::engine_type::apply_water_class_speed_frac;
use crate::follow_track::CFollowTrackT;
use crate::map_func::World;
use crate::nodelist::{NodeList, Scratch};
use crate::order_type::OrderType;
use crate::pathfinder_func::calc_closest_station_tile;
use crate::pathfinder_type::{YAPF_TILE_CORNER_LENGTH, YAPF_TILE_LENGTH};
use crate::rail_type::RailTypes;
use crate::services::Services;
use crate::services_assert::native_assert;
use crate::ship_control::{Ship, get_effective_water_class, is_ship_destination_tile};
use crate::station_type::{StationID, StationType};
use crate::tile_type::{TILE_HEIGHT, TileIndex, TileType};
use crate::track_func::{
    diagdir_reaches_trackdirs, find_first_trackdir, has_trackdir, is_diagonal_trackdir,
    is_valid_trackdir, next_trackdir, remove_first_trackdir, reverse_trackdir,
    track_status_to_trackdir_bits, trackdir_crosses_trackdirs, trackdir_to_track,
    trackdir_to_trackdir_bits, vehicle_exit_dir,
};
use crate::track_type::{Track, TrackBits, Trackdir, TrackdirBits};
use crate::transport_type::TransportType;
use crate::vehicle::VehicleRef;
use crate::vehicle_type::VehicleType;
use crate::water_map::{LockPart, WaterClass};
use crate::water_regions::{
    INVALID_WATER_REGION_PATCH, Regions, WATER_REGION_NUMBER_OF_TILES, WaterRegionPatchDesc,
    WaterVisit, calculate_water_region_patch_hash, get_water_region_center_tile,
    get_water_region_info, get_water_region_patch_info, visit_water_region_patch_neighbours,
};
use crate::yapf_base::{CYapfBaseT, Yapf};
use crate::yapf_common::{octile_distance_cost, set_origin};
use crate::yapf_node::{CYapfNodeKeyExitDir, Node, NodeKey};
use std::hash::{Hash, Hasher};

const NUMBER_OR_WATER_REGIONS_LOOKAHEAD: i32 = 4;
/// 4 possible exit dirs per tile.
const MAX_SHIP_PF_NODES: i32 =
    (NUMBER_OR_WATER_REGIONS_LOOKAHEAD + 1) * WATER_REGION_NUMBER_OF_TILES * 4;

/// The length of the (aimless) path assigned when a ship is lost.
const SHIP_LOST_PATH_LENGTH: i32 = 8;

const DIRECT_NEIGHBOUR_COST: i32 = 100;
const NODES_PER_REGION: i32 = 4;
const MAX_NUMBER_OF_NODES: i32 = 65536;

/// `ShipPathCache`: the trackdirs a ship follows before it searches again, last
/// first. The original's `ShipPathElement` holds only its trackdir.
#[derive(Default)]
pub struct ShipPathCache(Vec<Trackdir>);
impl ShipPathCache {
    /// `empty`.
    pub(crate) fn empty(&self) -> bool {
        self.0.is_empty()
    }
    /// `back`, under the original's nonempty precondition.
    pub(crate) fn back(&self) -> Trackdir {
        self.0[self.0.len() - 1]
    }
    /// `pop_back`.
    pub(crate) fn pop_back(&mut self) {
        self.0.pop();
    }
    /// `clear`.
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

/// What a search reads from the ship, its engine and `_settings_game.pf.yapf`,
/// filled once per entry by [`ship_input`] or by a test. Nothing a search
/// does can change them. The search reads the ship's current order itself, where
/// the original does.
#[derive(Clone, Copy)]
pub(crate) struct Input {
    pub tile: u32,
    pub dest_tile: u32,
    pub direction: u8,
    pub max_speed: u16,
    pub ocean_speed_frac: u8,
    pub canal_speed_frac: u8,
    pub ship_curve45_penalty: u32,
    pub ship_curve90_penalty: u32,
    pub unit_number: u16,
}

/// What `ShipInput` reads, in the order the original first reads it: the ship's
/// tile and destination, its direction, its engine's speed and speed fractions,
/// the two curve penalties and its unit number.
#[allow(
    unsafe_code,
    reason = "reads the settings catalog's process-lifetime addresses"
)]
fn ship_input(s: &Services, v: VehicleRef) -> Input {
    let tile = v.tile().base();
    let dest_tile = v.dest_tile().base();
    let direction = v.direction().to_underlying();
    let svi = (crate::movement::table(s).vehicle().engine)(v).ship_veh_info();
    let settings = s.settings();
    // SAFETY: The settings catalog holds canonical process-lifetime addresses.
    let (ship_curve45_penalty, ship_curve90_penalty) = unsafe {
        (
            settings.ship_curve45_penalty.read(),
            settings.ship_curve90_penalty.read(),
        )
    };
    Input {
        tile,
        dest_tile,
        direction,
        max_speed: svi.max_speed(),
        ocean_speed_frac: svi.ocean_speed_frac(),
        canal_speed_frac: svi.canal_speed_frac(),
        ship_curve45_penalty,
        ship_curve90_penalty,
        unit_number: v.unitnumber(crate::movement::table(s).vehicle().newgrf()),
    }
}

/// `const Ship *v` as a search reads it, with the entry's shared table, map
/// descriptor and water region owner.
pub(crate) struct Vehicle<'a> {
    s: &'a Services,
    world: World<'a>,
    regions: *mut Regions,
    /// The ship, whose current order the search reads.
    v: VehicleRef,
    input: Input,
    state: TrackBits,
    trackdir: Trackdir,
}
impl<'a> Vehicle<'a> {
    #[allow(
        unsafe_code,
        reason = "resolves the water region owner through the shared service table"
    )]
    pub(crate) fn new(
        s: &'a Services,
        v: VehicleRef,
        input: Input,
        state: TrackBits,
        trackdir: Trackdir,
    ) -> Self {
        // SAFETY: The shared table returns the static water table, whose service
        // returns the current map's region owner.
        let regions = unsafe { ((*(s.water_services)()).water_regions)() };
        Self {
            s,
            world: World::new(s),
            regions,
            v,
            input,
            state,
            trackdir,
        }
    }
    /// `GetWaterRegionPatchInfo`.
    #[inline]
    #[allow(
        unsafe_code,
        reason = "borrows the water region owner for one call, as the module contract"
    )]
    fn get_water_region_patch_info(&self, tile: TileIndex) -> WaterRegionPatchDesc {
        // SAFETY: As the module contract.
        get_water_region_patch_info(unsafe { &mut *self.regions }, &self.world, self.s, tile)
    }
}

/// `CYapfShipNode`: yapf node for ships.
type CYapfShipNode = Node<CYapfNodeKeyExitDir>;

/// The ship node list's retained scratch; an active search owns what it took.
static SHIP_NODES: Scratch<CYapfShipNode> = Scratch::new(None);
impl NodeKey for CYapfNodeKeyExitDir {
    #[inline]
    fn scratch() -> Option<&'static Scratch<CYapfShipNode>> {
        Some(&SHIP_NODES)
    }
}

/// `CYapfShip`: the ship search, with the state of its
/// `CYapfDestinationTileWaterT` and `CYapfFollowShipT` modules.
struct CYapfShip<'v> {
    base: CYapfBaseT<CYapfShipNode>,
    /// The vehicle that we are trying to drive.
    vehicle: &'v Vehicle<'v>,
    // `CYapfDestinationTileWaterT`.
    dest_tile: TileIndex,
    dest_trackdirs: TrackdirBits,
    dest_station: StationID,
    has_intermediate_dest: bool,
    intermediate_dest_tile: TileIndex,
    intermediate_dest_region_patch: WaterRegionPatchDesc,
    // `CYapfFollowShipT`.
    /// The high level path whose regions the search may enter; empty for no
    /// restriction. The original copies each entry's region.
    water_region_corridor: &'v [WaterRegionPatchDesc],
}
impl<'v> CYapfShip<'v> {
    fn new(v: &'v Vehicle<'v>, max_nodes: i32) -> Self {
        Self {
            base: CYapfBaseT::new(NodeList::retained(), max_nodes),
            vehicle: v,
            dest_tile: TileIndex::INVALID_TILE,
            dest_trackdirs: TrackdirBits::TRACKDIR_BIT_NONE,
            dest_station: StationID::Invalid,
            has_intermediate_dest: false,
            intermediate_dest_tile: TileIndex::INVALID_TILE,
            intermediate_dest_region_patch: WaterRegionPatchDesc {
                x: 0,
                y: 0,
                label: INVALID_WATER_REGION_PATCH,
            },
            water_region_corridor: &[],
        }
    }
    #[inline]
    fn v(&self) -> &'v Vehicle<'v> {
        self.vehicle
    }

    // `CYapfDestinationTileWaterT`.

    /// `SetDestination`.
    #[allow(unsafe_code, reason = "borrows the static station command table")]
    fn set_destination(&mut self) {
        let v = self.v();
        if v.v.current_order().is_type(OrderType::OT_GOTO_STATION) {
            self.dest_station = v.v.current_order().get_destination().to_station_id();
            // SAFETY: The shared table returns the static station command table.
            let commands = unsafe { &*(v.s.station_commands)() };
            self.dest_tile = calc_closest_station_tile(
                v.s,
                commands,
                &v.world,
                self.dest_station,
                TileIndex::from_base(v.input.tile),
                StationType::Dock,
            );
            self.dest_trackdirs = TrackdirBits::INVALID_TRACKDIR_BIT;
        } else {
            self.dest_station = StationID::Invalid;
            self.dest_tile = TileIndex::from_base(v.input.dest_tile);
            self.dest_trackdirs = track_status_to_trackdir_bits(
                crate::movement::table(v.s).get_tile_track_status_in_world(
                    &v.world,
                    TileIndex::from_base(v.input.dest_tile),
                    TransportType::TRANSPORT_WATER,
                    0,
                    DiagDirection::INVALID_DIAGDIR,
                ),
            );
        }
    }
    /// `SetIntermediateDestination`.
    fn set_intermediate_destination(&mut self, water_region_patch: WaterRegionPatchDesc) {
        crate::witness::hit(crate::witness::SHIP_YAPF_INTERMEDIATE);
        self.has_intermediate_dest = true;
        self.intermediate_dest_tile =
            get_water_region_center_tile(self.v().world.dimensions, water_region_patch.into());
        self.intermediate_dest_region_patch = water_region_patch;
    }
    /// `PfDetectDestinationTile`.
    #[inline]
    fn pf_detect_destination_tile(&self, tile: TileIndex, trackdir: Trackdir) -> bool {
        let v = self.v();
        if self.has_intermediate_dest {
            /* GetWaterRegionInfo is much faster than GetWaterRegionPatchInfo so we try that first. */
            if get_water_region_info(v.world.dimensions, tile)
                != self.intermediate_dest_region_patch
            {
                return false;
            }
            return v.get_water_region_patch_info(tile) == self.intermediate_dest_region_patch;
        }

        if self.dest_station != StationID::Invalid {
            return v.world.is_docking_tile(tile)
                && is_ship_destination_tile(&v.world, tile, self.dest_station);
        }

        tile == self.dest_tile
            && (self.dest_trackdirs & trackdir_to_trackdir_bits(trackdir))
                != TrackdirBits::TRACKDIR_BIT_NONE
    }

    // `CYapfFollowShipT`.

    /// `RestrictSearch`: restricts the search by creating corridor or water
    /// regions through which the ship is allowed to travel.
    fn restrict_search(&mut self, path: &'v [WaterRegionPatchDesc]) {
        crate::witness::hit(crate::witness::SHIP_YAPF_RETRIES);
        self.water_region_corridor = path;
    }

    // `CYapfCostShipT`.

    /// `CurveCost`.
    #[inline]
    fn curve_cost(&self, td1: Trackdir, td2: Trackdir) -> i32 {
        let v = self.v();
        native_assert!(is_valid_trackdir(td1));
        native_assert!(is_valid_trackdir(td2));

        if has_trackdir(trackdir_crosses_trackdirs(td1), td2) {
            /* 90-deg curve penalty. */
            return v.input.ship_curve90_penalty.cast_signed();
        } else if td2 != next_trackdir(td1) {
            /* 45-deg curve penalty. */
            return v.input.ship_curve45_penalty.cast_signed();
        }
        0
    }
}

/// `IsPreferredShipDirection`: whether the provided direction is a preferred
/// direction for a given tile. This is used to separate ships travelling in
/// opposite directions.
#[inline]
fn is_preferred_ship_direction(map: crate::map_func::Map, tile: TileIndex, td: Trackdir) -> bool {
    let odd_x = map.tile_x(tile) & 1 != 0;
    let odd_y = map.tile_y(tile) & 1 != 0;
    if td == Trackdir::TRACKDIR_X_NE {
        return odd_y;
    }
    if td == Trackdir::TRACKDIR_X_SW {
        return !odd_y;
    }
    if td == Trackdir::TRACKDIR_Y_NW {
        return odd_x;
    }
    if td == Trackdir::TRACKDIR_Y_SE {
        return !odd_x;
    }
    (odd_x ^ odd_y)
        ^ has_bit(
            (TrackdirBits::TRACKDIR_BIT_RIGHT_N
                | TrackdirBits::TRACKDIR_BIT_LEFT_S
                | TrackdirBits::TRACKDIR_BIT_UPPER_W
                | TrackdirBits::TRACKDIR_BIT_LOWER_E)
                .to_underlying(),
            td.to_underlying(),
        )
}

impl Yapf for CYapfShip<'_> {
    type Node = CYapfShipNode;
    type TrackFollower = CFollowTrackT;
    const NODE_LIMIT_WITNESS: Option<usize> = Some(crate::witness::SHIP_YAPF_TRACK_LIMITS);

    #[inline]
    fn base(&self) -> &CYapfBaseT<CYapfShipNode> {
        &self.base
    }
    #[inline]
    fn base_mut(&mut self) -> &mut CYapfBaseT<CYapfShipNode> {
        &mut self.base
    }
    /// `PfDetectDestination`: called by YAPF to detect if node ends in the
    /// desired destination.
    #[inline]
    fn pf_detect_destination(&self, n: &CYapfShipNode) -> bool {
        self.pf_detect_destination_tile(n.key.tile, n.key.td)
    }
    /// `PfFollowNode`: called by YAPF to move from the given node to the next
    /// tile. For each reachable trackdir on the new tile creates new node,
    /// initializes it and adds it to the open list by calling `AddNewNode`.
    #[inline]
    fn pf_follow_node(&mut self, old_node: usize) {
        crate::witness::hit(crate::witness::SHIP_YAPF_TRACK_NODES);
        let v = self.v();
        let old = self.base.nodes.items[old_node];
        // `CFollowTrackWater` reads nothing from its vehicle, so it follows without one.
        let mut follower = CFollowTrackT::vehicle(
            TransportType::TRANSPORT_WATER,
            None,
            RailTypes::INVALID_RAILTYPES,
            true,
        );
        if follower.follow(v.s, old.key.tile, old.key.td)
            && (self.water_region_corridor.is_empty() || {
                let region = get_water_region_info(v.world.dimensions, follower.new_tile);
                self.water_region_corridor.iter().any(|p| region == *p)
            })
        {
            self.add_multiple_nodes(old_node, &follower);
        }
    }
    /// `PfCalcCost`: called by YAPF to calculate the cost from the origin to
    /// the given node. Calculates only the cost of given node, adds it to the
    /// parent node cost and stores the result into `Node::cost` member.
    #[inline]
    fn pf_calc_cost(&mut self, n: &mut CYapfShipNode, follower: &CFollowTrackT) -> bool {
        let v = self.v();
        let world = &v.world;
        // `AddNewNode` has asserted the parent, which the original dereferences.
        let Some(parent) = n.parent else {
            crate::services_assert::not_reached()
        };
        let parent = self.base.nodes.items[parent];
        let tile = n.key.tile;
        let td = n.key.td;

        /* Base tile cost depending on distance. */
        let mut c = if is_diagonal_trackdir(td) {
            YAPF_TILE_LENGTH
        } else {
            YAPF_TILE_CORNER_LENGTH
        };
        /* Additional penalty for curves. */
        c = c.wrapping_add(self.curve_cost(parent.key.td, td));

        if world.is_docking_tile(tile) {
            /* Check docking tile for occupancy. */
            let mut count: u32 = 0;
            crate::vehicle_func::vehicles_on_tile(v.s.map(), tile, |other| {
                /* Ignore other vehicles (aircraft) and ships inside depot. */
                if other.r#type() == VehicleType::VEH_SHIP
                    && !other
                        .vehstatus()
                        .test(crate::vehicle_base::VehState::Hidden)
                {
                    count += 1;
                }
            });
            c = c.wrapping_add_unsigned(
                count
                    .wrapping_mul(3)
                    .wrapping_mul(YAPF_TILE_LENGTH.cast_unsigned()),
            );
        }

        /* Encourage separation between ships traveling in different directions. */
        if !is_preferred_ship_direction(world.dimensions, tile, td) {
            c = c.wrapping_add(YAPF_TILE_LENGTH);
        }

        /* Skipped tile cost for aqueducts. */
        c = c.wrapping_add(YAPF_TILE_LENGTH.wrapping_mul(follower.tiles_skipped));

        /* Ocean/canal speed penalty. */
        let speed_frac = if get_effective_water_class(world, tile) == WaterClass::Sea {
            v.input.ocean_speed_frac
        } else {
            v.input.canal_speed_frac
        };
        if speed_frac > 0 {
            let speed_frac = i32::from(speed_frac);
            c = c.wrapping_add(
                YAPF_TILE_LENGTH
                    .wrapping_mul(1_i32.wrapping_add(follower.tiles_skipped))
                    .wrapping_mul(speed_frac)
                    / (256 - speed_frac),
            );
        }

        /* Lock penalty. */
        if v.world.is_tile_type(tile, TileType::MP_WATER)
            && v.world.is_lock(tile)
            && v.world.get_lock_part(tile) == LockPart::Middle
        {
            let canal_speed = apply_water_class_speed_frac(
                u32::from(v.input.max_speed),
                false,
                v.input.ocean_speed_frac,
                v.input.canal_speed_frac,
            );
            /* Cost is proportional to the vehicle's speed as the vehicle stops in the lock. */
            c = c.wrapping_add_unsigned(
                TILE_HEIGHT
                    .wrapping_mul(YAPF_TILE_LENGTH.cast_unsigned())
                    .wrapping_mul(canal_speed)
                    / 128,
            );
        }

        /* Apply it. */
        n.cost = parent.cost.wrapping_add(c);
        true
    }
    /// `PfCalcEstimate`: called by YAPF to calculate cost estimate. Calculates
    /// distance to the destination adds it to the actual cost from origin and
    /// stores the sum to the `Node::estimate`.
    #[inline]
    fn pf_calc_estimate(&self, n: &mut CYapfShipNode) -> bool {
        let v = self.v();
        let destination_tile = if self.has_intermediate_dest {
            self.intermediate_dest_tile
        } else {
            self.dest_tile
        };

        if self.pf_detect_destination(n) {
            n.estimate = n.cost;
            return true;
        }

        n.estimate = n.cost.wrapping_add(octile_distance_cost(
            v.world.dimensions,
            n.key.tile,
            n.key.td,
            destination_tile,
        ));
        native_assert!(v.world.assertions() => n.parent
                .is_some_and(|parent| n.estimate >= self.base.nodes.items[parent].estimate));
        true
    }
    /// `TransportTypeChar`: return debug report character to identify the
    /// transportation type.
    #[inline]
    fn transport_type_char(&self) -> char {
        'w'
    }
    #[inline]
    fn unit_number(&self) -> u16 {
        self.vehicle.input.unit_number
    }
}

/// `GetRandomTrackdir`: returns a random trackdir out of a set of trackdirs.
fn get_random_trackdir(v: &Vehicle<'_>, mut trackdirs: TrackdirBits) -> Trackdir {
    crate::witness::hit(crate::witness::SHIP_YAPF_RANDOM_DRAWS);
    // RandomRange consumes one complete shared word, including for a zero maximum.
    let strip_amount = v.s.random_range(trackdirs.to_underlying().count_ones());
    for _ in 0..strip_amount {
        remove_first_trackdir(&mut trackdirs);
    }
    find_first_trackdir(trackdirs)
}

/// `GetRandomFollowUpTileTrackdir`: returns a random tile/trackdir that can be
/// reached from the current tile/trackdir, or tile/`INVALID_TRACK` if none is
/// available.
fn get_random_follow_up_tile_trackdir(
    v: &Vehicle<'_>,
    tile: TileIndex,
    dir: Trackdir,
) -> (TileIndex, Trackdir) {
    // `CFollowTrackWater` reads nothing from its vehicle, so it follows without one.
    let mut follower = CFollowTrackT::vehicle(
        TransportType::TRANSPORT_WATER,
        None,
        RailTypes::INVALID_RAILTYPES,
        true,
    );
    if follower.follow(v.s, tile, dir) {
        let mut dirs = follower.new_td_bits;
        let dirs_without_90_degree = dirs & !trackdir_crosses_trackdirs(dir);
        if dirs_without_90_degree != TrackdirBits::TRACKDIR_BIT_NONE {
            dirs = dirs_without_90_degree;
        }
        return (follower.new_tile, get_random_trackdir(v, dirs));
    }
    (follower.new_tile, Trackdir::INVALID_TRACKDIR)
}

/// `CreateRandomPath`: creates a random path, avoids 90 degree turns.
fn create_random_path(
    v: &Vehicle<'_>,
    path_cache: &mut ShipPathCache,
    path_length: i32,
) -> Trackdir {
    let mut tile_dir = (TileIndex::from_base(v.input.tile), v.trackdir);
    for _ in 0..path_length {
        tile_dir = get_random_follow_up_tile_trackdir(v, tile_dir.0, tile_dir.1);
        if tile_dir.1 == Trackdir::INVALID_TRACKDIR {
            break;
        }
        path_cache.0.push(tile_dir.1);
    }

    if path_cache.0.is_empty() {
        return Trackdir::INVALID_TRACKDIR;
    }

    /* Reverse the path so we can take from the end. */
    path_cache.0.reverse();

    let result = path_cache.back();
    path_cache.0.pop();
    result
}

/// `ChooseShipTrack`.
pub(crate) fn choose_ship_track(
    v: &Vehicle<'_>,
    tile: TileIndex,
    forward_dirs: TrackdirBits,
    reverse_dirs: TrackdirBits,
    path_found: &mut bool,
    path_cache: &mut ShipPathCache,
    best_origin_dir: &mut Trackdir,
) -> Trackdir {
    let high_level_path = find_water_region_path(v, tile, NUMBER_OR_WATER_REGIONS_LOOKAHEAD + 1);
    if high_level_path.is_empty() {
        *path_found = false;
        crate::witness::hit(crate::witness::SHIP_YAPF_LOST);
        /* Make the ship move around aimlessly. This prevents repeated pathfinder calls and clearly indicates that the ship is lost. */
        return create_random_path(v, path_cache, SHIP_LOST_PATH_LENGTH);
    }

    /* Try one time without restricting the search area, which generally results in better and more natural looking paths.
     * However the pathfinder can hit the node limit in certain situations such as long aqueducts or maze-like terrain.
     * If that happens we run the pathfinder again, but restricted only to the regions provided by the region pathfinder. */
    for attempt in 0..2 {
        let mut pf = CYapfShip::new(v, MAX_SHIP_PF_NODES);

        /* Set origin and destination nodes */
        set_origin(
            &mut pf,
            TileIndex::from_base(v.input.tile),
            forward_dirs | reverse_dirs,
        );
        pf.set_destination();
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_possible_wrap,
            reason = "the original's static_cast<int> of the path's size"
        )]
        // The original's `>= NUMBER_OR_WATER_REGIONS_LOOKAHEAD + 1`.
        let is_intermediate_destination =
            high_level_path.len() as i32 > NUMBER_OR_WATER_REGIONS_LOOKAHEAD;
        if is_intermediate_destination {
            pf.set_intermediate_destination(high_level_path[high_level_path.len() - 1]);
        }

        /* Restrict the search area to prevent the low level pathfinder from expanding too many nodes. This can happen
         * when the terrain is very "maze-like" or when the high level path "teleports" via a very long aqueduct. */
        if attempt > 0 {
            pf.restrict_search(&high_level_path);
        }

        /* Find best path. */
        *path_found = pf.find_path();
        let node = pf.get_best_node();
        if attempt == 0 && !*path_found {
            continue; // Try again with restricted search area.
        }

        /* Make the ship move around aimlessly. This prevents repeated pathfinder calls and clearly indicates that the ship is lost. */
        if !*path_found {
            crate::witness::hit(crate::witness::SHIP_YAPF_LOST);
            return create_random_path(v, path_cache, SHIP_LOST_PATH_LENGTH);
        }
        let mut node = node.expect("a found path has its destination node");
        let items = &pf.base.nodes.items;
        if pf.dest_station != StationID::Invalid
            && !is_intermediate_destination
            && items[node].key.tile != pf.dest_tile
        {
            crate::witness::hit(crate::witness::SHIP_YAPF_ALTERNATE_DOCKING);
        }

        /* Return only the path within the current water region if an intermediate destination was returned. If not, cache the entire path
         * to the final destination tile. The low-level pathfinder might actually prefer a different docking tile in a nearby region. Without
         * caching the full path the ship can get stuck in a loop. */
        let end_water_patch = v.get_water_region_patch_info(items[node].key.tile);
        native_assert!(v.world.assertions() => v.get_water_region_patch_info(tile) == high_level_path[0]);
        let start_water_patch = high_level_path[0];
        while let Some(parent) = items[node].parent {
            let node_water_patch = v.get_water_region_patch_info(items[node].key.tile);

            let node_water_patch_on_high_level_path = high_level_path.contains(&node_water_patch);
            let add_full_path = !is_intermediate_destination && node_water_patch != end_water_patch;

            /* The cached path must always lead to a region patch that's on the high level path.
             * This is what can happen when that's not the case https://github.com/OpenTTD/OpenTTD/issues/12176. */
            if add_full_path
                || !node_water_patch_on_high_level_path
                || node_water_patch == start_water_patch
            {
                path_cache.0.push(items[node].key.td);
            } else {
                crate::witness::hit(crate::witness::SHIP_YAPF_CACHE_TRUNCATIONS);
                path_cache.0.clear();
            }
            node = parent;
        }
        native_assert!(items[node].key.tile == TileIndex::from_base(v.input.tile));

        /* Return INVALID_TRACKDIR to trigger a ship reversal if that is the best option. */
        *best_origin_dir = items[node].key.td;
        if (trackdir_to_trackdir_bits(*best_origin_dir) & forward_dirs)
            == TrackdirBits::TRACKDIR_BIT_NONE
        {
            crate::witness::hit(crate::witness::SHIP_YAPF_REVERSE_ORIGINS);
            path_cache.0.clear();
            return Trackdir::INVALID_TRACKDIR;
        }

        /* A empty path means we are already at the destination. The pathfinder shouldn't have been called at all.
         * Return a random reachable trackdir to hopefully nudge the ship out of this strange situation. */
        if path_cache.0.is_empty() {
            return create_random_path(v, path_cache, 1);
        }

        /* Take out the last trackdir as the result. */
        let result = path_cache.back();
        path_cache.0.pop();

        /* Clear path cache when in final water region patch. This is to allow ships to spread over different docking tiles dynamically. */
        if start_water_patch == end_water_patch {
            crate::witness::hit(crate::witness::SHIP_YAPF_FINAL_REGION_CLEARS);
            path_cache.0.clear();
        }

        return result;
    }

    crate::services_assert::not_reached()
}

/// `CheckShipReverse`: check whether a ship should reverse to reach its
/// destination. Called when leaving depot. `trackdir` receives the best of all
/// possible reversed trackdirs. Returns true if the reverse direction is better.
pub(crate) fn check_ship_reverse(v: &Vehicle<'_>, trackdir: Option<&mut Trackdir>) -> bool {
    let mut path_found = false;
    let mut dummy_cache = ShipPathCache::default();
    let mut best_origin_dir = Trackdir::INVALID_TRACKDIR;

    let Some(trackdir) = trackdir else {
        crate::witness::hit(crate::witness::SHIP_YAPF_REVERSE_CALLS);
        /* The normal case, typically called when ships leave a dock. */
        let reverse_dir = reverse_trackdir(v.trackdir);
        let forward_dirs = trackdir_to_trackdir_bits(v.trackdir);
        let reverse_dirs = trackdir_to_trackdir_bits(reverse_dir);
        choose_ship_track(
            v,
            TileIndex::from_base(v.input.tile),
            forward_dirs,
            reverse_dirs,
            &mut path_found,
            &mut dummy_cache,
            &mut best_origin_dir,
        );
        let reverse = path_found && best_origin_dir == reverse_dir;
        if reverse {
            crate::witness::hit(crate::witness::SHIP_YAPF_REVERSE_CHOSEN);
        }
        return reverse;
    };

    crate::witness::hit(crate::witness::SHIP_YAPF_BLOCKED_CALLS);
    /* This gets called when a ship suddenly can't move forward, e.g. due to terraforming. */
    let entry = reverse_diag_dir(vehicle_exit_dir(
        Direction::from_underlying(v.input.direction),
        v.state,
    ));
    let reverse_dirs = diagdir_reaches_trackdirs(entry)
        & track_status_to_trackdir_bits(
            crate::movement::table(v.s).get_tile_track_status_in_world(
                &v.world,
                TileIndex::from_base(v.input.tile),
                TransportType::TRANSPORT_WATER,
                0,
                entry,
            ),
        );
    choose_ship_track(
        v,
        TileIndex::from_base(v.input.tile),
        TrackdirBits::TRACKDIR_BIT_NONE,
        reverse_dirs,
        &mut path_found,
        &mut dummy_cache,
        &mut best_origin_dir,
    );
    *trackdir = if path_found && best_origin_dir != Trackdir::INVALID_TRACKDIR {
        best_origin_dir
    } else {
        crate::witness::hit(crate::witness::SHIP_YAPF_BLOCKED_FALLBACKS);
        get_random_trackdir(v, reverse_dirs)
    };
    true
}

/// `YapfShipChooseTrack`: ship controller helper - path finder invoker.
pub(crate) fn yapf_ship_choose_track(
    s: &Services,
    v: Ship,
    tile: TileIndex,
    path_found: &mut bool,
    path_cache: &mut ShipPathCache,
) -> Track {
    crate::witness::hit(crate::witness::SHIP_YAPF_CHOOSE_CALLS);
    let v = search_vehicle(s, v);
    let mut best_origin_dir = Trackdir::INVALID_TRACKDIR;
    let origin_dirs = trackdir_to_trackdir_bits(v.trackdir);
    let td_ret = choose_ship_track(
        &v,
        tile,
        origin_dirs,
        TrackdirBits::TRACKDIR_BIT_NONE,
        path_found,
        path_cache,
        &mut best_origin_dir,
    );
    // The original's `(td_ret != INVALID_TRACKDIR) ? TrackdirToTrack(td_ret) : INVALID_TRACK`.
    if td_ret == Trackdir::INVALID_TRACKDIR {
        Track::INVALID_TRACK
    } else {
        trackdir_to_track(td_ret)
    }
}

/// `YapfShipCheckReverse`.
pub(crate) fn yapf_ship_check_reverse(
    s: &Services,
    v: Ship,
    trackdir: Option<&mut Trackdir>,
) -> bool {
    let v = search_vehicle(s, v);
    check_ship_reverse(&v, trackdir)
}

/// The search's view of the ship `v`: what [`ship_input`] reads, `v->state` and
/// `v->GetVehicleTrackdir()`.
fn search_vehicle(s: &Services, v: Ship) -> Vehicle<'_> {
    let trackdir = crate::ship_control::get_vehicle_trackdir(&World::new(s), v);
    Vehicle::new(s, v.v, ship_input(s, v.v), v.state(), trackdir)
}

/// `WaterRegionPatchKey`: yapf node key that represents a single patch of
/// interconnected water within a water region. It compares and hashes by
/// `CalcHash`, which `Set` computes once: `Map::SizeX()` cannot change during
/// a search.
#[derive(Clone, Copy)]
struct WaterRegionPatchKey {
    water_region_patch: WaterRegionPatchDesc,
    hash: i32,
}
impl WaterRegionPatchKey {
    /// `Set`.
    #[inline]
    fn set(map: crate::map_func::Map, water_region_patch: WaterRegionPatchDesc) -> Self {
        Self {
            water_region_patch,
            hash: calculate_water_region_patch_hash(map, water_region_patch),
        }
    }
}
/// `operator==`: compares `CalcHash`.
impl PartialEq for WaterRegionPatchKey {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash
    }
}
impl Eq for WaterRegionPatchKey {}
impl Hash for WaterRegionPatchKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_i32(self.hash);
    }
}

/// The water region node list's retained scratch; an active search owns what
/// it took.
static WATER_REGION_NODES: Scratch<WaterRegionNode> = Scratch::new(None);
impl NodeKey for WaterRegionPatchKey {
    #[inline]
    fn scratch() -> Option<&'static Scratch<WaterRegionNode>> {
        Some(&WATER_REGION_NODES)
    }
}

/// `ManhattanDistance`.
#[inline]
fn manhattan_distance(a: &WaterRegionPatchKey, b: &WaterRegionPatchKey) -> u32 {
    ((a.water_region_patch.x - b.water_region_patch.x).abs()
        + (a.water_region_patch.y - b.water_region_patch.y).abs())
    .wrapping_mul(DIRECT_NEIGHBOUR_COST)
    .cast_unsigned()
}

/// `WaterRegionNode`: yapf node for water regions.
type WaterRegionNode = Node<WaterRegionPatchKey>;

/// `YapfShipRegions`: water region based YAPF implementation for ships.
struct YapfShipRegions<'v> {
    base: CYapfBaseT<WaterRegionNode>,
    /// The vehicle that we are trying to drive.
    vehicle: &'v Vehicle<'v>,
    dest: WaterRegionPatchKey,
}
impl<'v> YapfShipRegions<'v> {
    fn new(v: &'v Vehicle<'v>, max_nodes: i32) -> Self {
        Self {
            base: CYapfBaseT::new(NodeList::retained(), max_nodes),
            vehicle: v,
            dest: WaterRegionPatchKey {
                water_region_patch: WaterRegionPatchDesc {
                    x: 0,
                    y: 0,
                    label: INVALID_WATER_REGION_PATCH,
                },
                hash: 0,
            },
        }
    }
    /// `WaterRegionNode::GetDiagDirFromParent`.
    #[inline]
    fn get_diag_dir_from_parent(&self, n: &WaterRegionNode) -> DiagDirection {
        let Some(parent) = n.parent else {
            return DiagDirection::INVALID_DIAGDIR;
        };
        let parent = &self.base.nodes.items[parent];
        let dx = n.key.water_region_patch.x - parent.key.water_region_patch.x;
        let dy = n.key.water_region_patch.y - parent.key.water_region_patch.y;
        if dx > 0 && dy == 0 {
            return DiagDirection::DIAGDIR_SW;
        }
        if dx < 0 && dy == 0 {
            return DiagDirection::DIAGDIR_NE;
        }
        if dx == 0 && dy > 0 {
            return DiagDirection::DIAGDIR_SE;
        }
        if dx == 0 && dy < 0 {
            return DiagDirection::DIAGDIR_NW;
        }
        DiagDirection::INVALID_DIAGDIR
    }
    /// `AddOrigin`.
    fn add_origin(&mut self, water_region_patch: WaterRegionPatchDesc) {
        if water_region_patch.label == INVALID_WATER_REGION_PATCH {
            return;
        }
        if !self.has_origin(water_region_patch) {
            let key = WaterRegionPatchKey::set(self.vehicle.world.dimensions, water_region_patch);
            self.add_startup_node(WaterRegionNode::set(None, key));
        }
    }
    /// `HasOrigin`. The original keeps `origin_keys`, the keys `AddOrigin` has
    /// added; until the search runs the open list holds exactly those keys.
    fn has_origin(&self, water_region_patch: WaterRegionPatchDesc) -> bool {
        let key = WaterRegionPatchKey::set(self.vehicle.world.dimensions, water_region_patch);
        self.base.nodes.find_open_node(&key).is_some()
    }
    /// `SetDestination`.
    fn set_destination(&mut self, water_region_patch: WaterRegionPatchDesc) {
        self.dest = WaterRegionPatchKey::set(self.vehicle.world.dimensions, water_region_patch);
    }
}
impl Yapf for YapfShipRegions<'_> {
    type Node = WaterRegionNode;
    /// We don't need a follower but YAPF requires one.
    type TrackFollower = ();
    const NODE_LIMIT_WITNESS: Option<usize> = Some(crate::witness::SHIP_YAPF_REGION_LIMITS);

    #[inline]
    fn base(&self) -> &CYapfBaseT<WaterRegionNode> {
        &self.base
    }
    #[inline]
    fn base_mut(&mut self) -> &mut CYapfBaseT<WaterRegionNode> {
        &mut self.base
    }
    /// `PfFollowNode`: each neighbour of the visit becomes a new node.
    #[inline]
    #[allow(
        unsafe_code,
        reason = "borrows the water region owner for one call, as the module contract"
    )]
    fn pf_follow_node(&mut self, old_node: usize) {
        crate::witness::hit(crate::witness::SHIP_YAPF_REGION_NODES);
        let v = self.vehicle;
        let mut visit = WaterVisit::new();
        loop {
            // The visit reads the followed node's patch as it is now, as the
            // original's const reference does.
            let water_region_patch = self.base.nodes.items[old_node].key.water_region_patch;
            // SAFETY: As the module contract.
            let Some(next) = visit_water_region_patch_neighbours(
                unsafe { &mut *v.regions },
                &v.world,
                v.s,
                &mut visit,
                water_region_patch,
            ) else {
                break;
            };
            let key = WaterRegionPatchKey::set(v.world.dimensions, next);
            self.add_new_node(WaterRegionNode::set(Some(old_node), key), &());
        }
    }
    /// `PfDetectDestination`.
    #[inline]
    fn pf_detect_destination(&self, n: &WaterRegionNode) -> bool {
        n.key == self.dest
    }
    /// `PfCalcCost`.
    #[inline]
    fn pf_calc_cost(&mut self, n: &mut WaterRegionNode, (): &()) -> bool {
        // `AddNewNode` has asserted the parent, which the original dereferences.
        let Some(parent) = n.parent else {
            crate::services_assert::not_reached()
        };
        let parent = &self.base.nodes.items[parent];
        n.cost = parent
            .cost
            .wrapping_add_unsigned(manhattan_distance(&n.key, &parent.key));

        /* Incentivise zigzagging by adding a slight penalty when the search continues in the same direction. */
        if parent.parent.is_some() {
            let dir_diff = diag_dir_difference(
                self.get_diag_dir_from_parent(parent),
                self.get_diag_dir_from_parent(n),
            );
            if dir_diff != DiagDirDiff::DIAGDIRDIFF_90LEFT
                && dir_diff != DiagDirDiff::DIAGDIRDIFF_90RIGHT
            {
                n.cost = n.cost.wrapping_add(1);
            }
        }

        true
    }
    /// `PfCalcEstimate`.
    #[inline]
    fn pf_calc_estimate(&self, n: &mut WaterRegionNode) -> bool {
        if self.pf_detect_destination(n) {
            n.estimate = n.cost;
            return true;
        }

        n.estimate = n
            .cost
            .wrapping_add_unsigned(manhattan_distance(&n.key, &self.dest));

        true
    }
    #[inline]
    fn transport_type_char(&self) -> char {
        '^'
    }
    #[inline]
    fn unit_number(&self) -> u16 {
        self.vehicle.input.unit_number
    }
}

/// `FindWaterRegionPath`: finds a path at the water region level. Note that
/// the starting region is always included if the path was found. Returns a
/// path of water region patches, or an empty vector if no path was found.
#[allow(unsafe_code, reason = "borrows the static station command table")]
pub(crate) fn find_water_region_path(
    v: &Vehicle<'_>,
    start_tile: TileIndex,
    max_returned_path_length: i32,
) -> Vec<WaterRegionPatchDesc> {
    let start_water_region_patch = v.get_water_region_patch_info(start_tile);

    /* We reserve 4 nodes (patches) per water region. The vast majority of water regions have 1 or 2 regions so this should be a pretty
     * safe limit. We cap the limit at 65536 which is at a region size of 16x16 is equivalent to one node per region for a 4096x4096 map. */
    let node_limit = (v
        .world
        .types
        .count()
        .wrapping_mul(NODES_PER_REGION.cast_unsigned())
        .cast_signed()
        / WATER_REGION_NUMBER_OF_TILES)
        .min(MAX_NUMBER_OF_NODES);
    let mut pf = YapfShipRegions::new(v, node_limit);
    pf.set_destination(start_water_region_patch);

    if v.v.current_order().is_type(OrderType::OT_GOTO_STATION) {
        let station_id = v.v.current_order().get_destination().to_station_id();
        let station = (v.s.base_station)(station_id.base());
        // SAFETY: The shared table returns the static station command table.
        let commands = unsafe { &*(v.s.station_commands)() };
        for tile in (commands.tile_area)(station, StationType::Dock.to_underlying())
            .tiles(v.world.dimensions)
        {
            if v.world.is_docking_tile(tile) && is_ship_destination_tile(&v.world, tile, station_id)
            {
                pf.add_origin(v.get_water_region_patch_info(tile));
            }
        }
    } else {
        let tile = TileIndex::from_base(v.input.dest_tile);
        pf.add_origin(v.get_water_region_patch_info(tile));
    }

    /* If origin and destination are the same we simply return that water patch. */
    let mut path = vec![start_water_region_patch];
    path.reserve(usize::try_from(max_returned_path_length).unwrap_or(0));
    if pf.has_origin(start_water_region_patch) {
        return path;
    }

    /* Find best path. */
    if !pf.find_path() {
        return Vec::new(); // Path not found.
    }

    let items = &pf.base.nodes.items;
    let mut node = pf.get_best_node();
    for _ in 0..max_returned_path_length - 1 {
        if let Some(n) = node {
            node = items[n].parent;
            if let Some(parent) = node {
                path.push(items[parent].key.water_region_patch);
            }
        }
    }

    native_assert!(!path.is_empty());
    path
}

/// `ShipPathCache::size` for C++.
///
/// # Safety
/// `p` meets the module's path-cache contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its path cache")]
pub unsafe extern "C" fn openttd_rust_ship_path_size(p: *const ShipPathCache) -> usize {
    // SAFETY: The path-cache contract of this function.
    unsafe { &*p }.0.len()
}
/// `ShipPathCache::at` for C++.
///
/// # Safety
/// `p` meets the module's path-cache contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its path cache")]
pub unsafe extern "C" fn openttd_rust_ship_path_get(p: *const ShipPathCache, index: usize) -> u8 {
    // SAFETY: The path-cache contract of this function.
    unsafe { &*p }.0[index].to_underlying()
}
/// `ShipPathCache::set` for C++.
///
/// # Safety
/// `p` meets the module's path-cache contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its path cache")]
pub unsafe extern "C" fn openttd_rust_ship_path_set(p: *mut ShipPathCache, index: usize, td: u8) {
    // SAFETY: The path-cache contract of this function.
    unsafe { &mut *p }.0[index] = Trackdir::from_underlying(td);
}
/// `ShipPathCache::push_back` for C++.
///
/// # Safety
/// `p` meets the module's path-cache contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its path cache")]
pub unsafe extern "C" fn openttd_rust_ship_path_push(p: *mut ShipPathCache, td: u8) {
    // SAFETY: The path-cache contract of this function.
    unsafe { &mut *p }.0.push(Trackdir::from_underlying(td));
}
#[cfg(test)]
mod tests {
    use super::{CYapfShip, CYapfShipNode, Input, ShipPathCache, Vehicle, Yapf, ship_input};
    use crate::direction_type::Direction;
    use crate::map_func::TileTypeAllocation;
    use crate::services::Services;
    use crate::tile_type::TileIndex;
    use crate::tile_type::TileType;
    use crate::track_type::TrackdirBits;
    use crate::track_type::{TrackBits, Trackdir};
    use crate::vehicle::VehicleRef;
    use crate::witness;
    use crate::yapf_node::CYapfNodeKeyExitDir;
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::ptr::{self, NonNull};

    extern "C" fn unexpected_random(_: *mut c_void) -> u32 {
        unreachable!()
    }

    thread_local! {
        static WATER: crate::water::WaterServices = crate::water::fixture();
    }
    extern "C" fn water_services() -> *const crate::water::WaterServices {
        WATER.with(ptr::from_ref)
    }

    /// A 64 by 64 sea, with recorded native assertions and the fixture's water
    /// region owner. The tables live for the test process.
    fn shared(vehicles: &'static crate::vehicle::VehicleServices) -> Services {
        let base = Box::leak(
            (0..64 * 64)
                .map(|_| crate::map_func::BaseTileLayout {
                    kind: crate::tile_type::TileType::MP_WATER.to_underlying() << 4,
                    height: 0,
                    m2: 0,
                    m1: 0,
                    m3: 0,
                    m4: 0,
                    m5: 0,
                })
                .collect::<Box<[_]>>(),
        );
        let extended = Box::leak(
            (0..64 * 64)
                .map(|_| crate::map_func::ExtendedTileLayout {
                    m6: 0,
                    m7: 0,
                    m8: 0,
                })
                .collect::<Box<[_]>>(),
        );
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: base.as_ptr(),
                extended: extended.as_ptr(),
                count: 64 * 64,
                assertions: true,
            },
            6,
        );
        crate::services_assert::clear_failures();
        let movement = Box::leak(Box::new(crate::movement::MovementServices {
            vehicle: vehicles,
            ..crate::test_tables::MOVEMENT
        }));
        let s = Services {
            movement,
            water_services,
            ..crate::services::fixture(ptr::null_mut(), unexpected_random)
        };
        movement.shared = Box::leak(Box::new(s));
        s
    }
    fn input() -> Input {
        Input {
            tile: 0,
            dest_tile: 0,
            direction: 0,
            max_speed: 0,
            ocean_speed_frac: 0,
            canal_speed_frac: 0,
            ship_curve45_penalty: 0,
            ship_curve90_penalty: 0,
            unit_number: 0,
        }
    }
    /// A ship record, which the test leaks. It has no orders: no test's search reaches a
    /// read of the current order.
    fn ship() -> VehicleRef {
        let record = crate::vehicle_base::VehicleRecord::new(
            ptr::null_mut(),
            crate::vehicle_type::VehicleType::VEH_SHIP,
        );
        VehicleRef(NonNull::new(record).unwrap())
    }
    fn vehicle(s: &Services) -> Vehicle<'_> {
        Vehicle::new(
            s,
            ship(),
            input(),
            TrackBits::TRACK_BIT_NONE,
            Trackdir::TRACKDIR_X_NE,
        )
    }

    thread_local! {
        static ENGINE: Cell<*mut crate::engine::Lifecycle> = const { Cell::new(ptr::null_mut()) };
    }
    extern "C" fn engine(_: VehicleRef) -> crate::vehicle::EngineRef {
        crate::vehicle::EngineRef::of(ENGINE.get())
    }
    extern "C" fn unit(_: *mut crate::vehicle_base::VehicleRecord) -> u16 {
        4242
    }

    #[test]
    #[allow(unsafe_code, reason = "builds and releases a native vehicle record")]
    fn ship_input_reads_each_setting_and_vehicle_fact_into_its_own_field() {
        // Two distinct penalties, so a swapped pair fails, which the play
        // scenarios cannot show at default settings.
        let penalties = [201_u32, 202];
        let settings = crate::settings_type::SettingAddresses {
            ship_curve45_penalty: &raw const penalties[0],
            ship_curve90_penalty: &raw const penalties[1],
            ..crate::settings_type::SettingAddresses::NULL
        };
        let newgrf: *const crate::newgrf_vehicle::Services = Box::leak(Box::new(
            crate::newgrf_vehicle::TEST_TABLE.with_unitnumber(unit),
        ));
        thread_local! {
            static NEWGRF: Cell<*const crate::newgrf_vehicle::Services> = const { Cell::new(ptr::null()) };
        }
        NEWGRF.set(newgrf);
        extern "C" fn newgrf_services() -> *const crate::newgrf_vehicle::Services {
            NEWGRF.get()
        }
        let vehicles = Box::leak(Box::new(crate::vehicle::VehicleServices {
            engine,
            newgrf: newgrf_services,
            ..crate::test_tables::VEHICLE
        }));
        let s = Services {
            settings: &raw const settings,
            ..shared(vehicles)
        };
        let mut lifecycle = crate::engine::Lifecycle::default();
        lifecycle.vehicle_info_type = crate::vehicle_type::VehicleType::VEH_SHIP;
        lifecycle.vehicle_info.ship = crate::engine::records::ShipVehicleInfo {
            max_speed: 301,
            ocean_speed_frac: 17,
            canal_speed_frac: 23,
            ..Default::default()
        };
        ENGINE.set(&raw mut lifecycle);
        let record = crate::vehicle_base::VehicleRecord::new(
            ptr::null_mut(),
            crate::vehicle_type::VehicleType::VEH_SHIP,
        );
        // SAFETY: The record is live and owned by this test.
        unsafe {
            (*record).tile = TileIndex::from_base(1111);
            (*record).dest_tile = TileIndex::from_base(2222);
            (*record).direction = crate::direction_type::Direction::from_underlying(5);
        }
        let input = ship_input(&s, VehicleRef(NonNull::new(record).unwrap()));
        assert_eq!(
            (input.tile, input.dest_tile),
            (1111, 2222),
            "tile and destination"
        );
        assert_eq!(input.direction, 5, "direction");
        assert_eq!(
            (
                input.max_speed,
                input.ocean_speed_frac,
                input.canal_speed_frac
            ),
            (301, 17, 23),
            "the engine's speed and its ocean and canal fractions"
        );
        assert_eq!(
            (input.ship_curve45_penalty, input.ship_curve90_penalty),
            (201, 202),
            "the 45 and 90 degree curve penalties"
        );
        assert_eq!(input.unit_number, 4242, "unit number");
        ENGINE.set(ptr::null_mut());
        // SAFETY: The record came from `VehicleRecord::new` and is released once.
        unsafe { crate::vehicle_base::VehicleRecord::delete(record) };
    }

    #[test]
    fn lowered_child_estimate_records_pf_calc_estimate_assertion() {
        if crate::services_assert::isolate_test_record(
            "ship_yapf::tests::lowered_child_estimate_records_pf_calc_estimate_assertion",
        ) {
            return;
        }
        let _scratch = scratch_lock();
        let s = shared(&crate::test_tables::VEHICLE);
        let v = vehicle(&s);
        let mut pf = CYapfShip::new(&v, 0);
        pf.dest_tile = TileIndex::from_base(40 + 40 * 64);
        let mut parent = CYapfShipNode::set(
            None,
            CYapfNodeKeyExitDir::set(TileIndex::from_base(0), Trackdir::TRACKDIR_X_NE),
        );
        parent.estimate = 10_000;
        pf.base.nodes.items.push(parent);
        let mut child = CYapfShipNode::set(
            Some(0),
            CYapfNodeKeyExitDir::set(TileIndex::from_base(39 + 40 * 64), Trackdir::TRACKDIR_X_SW),
        );
        child.cost = 100;
        assert!(pf.pf_calc_estimate(&mut child));
        assert_eq!(crate::services_assert::failure_count(), 1);

        // An estimate at or above the parent's passes.
        pf.base.nodes.items[0].estimate = child.estimate;
        assert!(pf.pf_calc_estimate(&mut child));
        assert_eq!(crate::services_assert::failure_count(), 1);
    }

    #[test]
    fn invalid_trackdir_records_curve_cost_assertion() {
        if crate::services_assert::isolate_test_record(
            "ship_yapf::tests::invalid_trackdir_records_curve_cost_assertion",
        ) {
            return;
        }
        let _scratch = scratch_lock();
        let s = shared(&crate::test_tables::VEHICLE);
        let v = vehicle(&s);
        let pf = CYapfShip::new(&v, 0);
        assert_eq!(
            pf.curve_cost(Trackdir::TRACKDIR_X_NE, Trackdir::TRACKDIR_X_NE),
            0
        );
        assert_eq!(crate::services_assert::failure_count(), 0);
        // Trackdir 7 is not valid: `CurveCost` asserts the second trackdir, and
        // the `HasTrackdir` it then calls asserts it again.
        pf.curve_cost(Trackdir::TRACKDIR_X_NE, Trackdir::from_underlying(7));
        assert_eq!(crate::services_assert::failure_count(), 2);
    }

    const NOT_REACHED_EXIT: i32 = 87;
    extern "C" fn not_reached(_: *const u8, _: usize, _: u32) {
        std::process::exit(NOT_REACHED_EXIT);
    }
    extern "C" fn no_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {}

    #[test]
    #[allow(
        unsafe_code,
        reason = "binds the test assertion policy and builds a native vehicle record"
    )]
    fn closed_node_bettered_by_a_new_node_takes_the_native_unreachable_path() {
        // The native unreachable path ends the process, so the search runs in a
        // child whose `NOT_REACHED` service exits with a code the parent checks.
        const NAME: &str = "ship_yapf::tests::closed_node_bettered_by_a_new_node_takes_the_native_unreachable_path";
        const CHILD: &str = "OPENTTD_SHIP_YAPF_NOT_REACHED_CHILD";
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
            ..shared(&crate::test_tables::VEHICLE)
        }));
        // SAFETY: The fixture's map statics belong to this thread, which runs every
        // assertion in the child.
        unsafe { crate::services_assert::bind_test_policy(no_assertion, s) };
        let v = vehicle(s);
        let mut pf = CYapfShip::new(&v, 0);
        let destination = TileIndex::from_base(10 + 10 * 64);
        pf.dest_tile = destination;
        // A closed node keyed by the destination tile and the north-east exit.
        let mut closed = CYapfShipNode::set(
            None,
            CYapfNodeKeyExitDir::set(destination, Trackdir::TRACKDIR_X_NE),
        );
        closed.estimate = 100_000;
        pf.base.nodes.items.push(closed);
        pf.base.nodes.insert_closed_node(0);
        // A node with the same key, whose estimate betters the closed node's.
        let follower = crate::follow_track::CFollowTrackT::vehicle(
            crate::transport_type::TransportType::TRANSPORT_WATER,
            None,
            crate::rail_type::RailTypes::INVALID_RAILTYPES,
            true,
        );
        pf.add_new_node(
            CYapfShipNode::set(
                Some(0),
                CYapfNodeKeyExitDir::set(destination, Trackdir::TRACKDIR_X_NE),
            ),
            &follower,
        );
    }

    /// The node list scratch is process-wide: the tests that build a search
    /// take it in turn, as serialized production entries do.
    fn scratch_lock() -> std::sync::MutexGuard<'static, ()> {
        static SCRATCH: std::sync::Mutex<()> = std::sync::Mutex::new(());
        SCRATCH
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Push 64 open nodes, then close the first, as a search does.
    fn fill(nodes: &mut crate::nodelist::NodeList<CYapfShipNode>) {
        for tile in 0..64 {
            let item = nodes.create_new_node(CYapfShipNode::set(
                None,
                CYapfNodeKeyExitDir::set(TileIndex::from_base(tile), Trackdir::TRACKDIR_X_NE),
            ));
            nodes.insert_open_node(item);
        }
        let first = nodes.items[0].key;
        nodes.pop_open_node(&first);
        nodes.insert_closed_node(0);
    }

    /// The track search takes the ship node list's retained storage: a search
    /// started meanwhile gets its own, and the next search, on another game
    /// thread, takes the outer search's storage, emptied.
    #[test]
    fn the_track_search_retains_its_node_list_across_nested_searches_and_threads() {
        let _scratch = scratch_lock();
        let s = shared(&crate::test_tables::VEHICLE);
        let v = vehicle(&s);
        let mut outer = CYapfShip::new(&v, 7);
        fill(&mut outer.base.nodes);
        let retained = outer.base.nodes.capacities();
        let items = outer.base.nodes.items.as_ptr() as usize;
        let nested = CYapfShip::new(&v, 1);
        assert!(nested.base.nodes.items.is_empty());
        assert_ne!(nested.base.nodes.items.as_ptr() as usize, items);
        drop(nested);
        assert_eq!(outer.base.nodes.items.len(), 64);
        drop(outer);
        std::thread::spawn(move || {
            let s = shared(&crate::test_tables::VEHICLE);
            let v = vehicle(&s);
            let mut next = CYapfShip::new(&v, 2);
            // `fill` removes one key from the open map. A removal leaves a
            // tombstone where its slot's group is full, and the map's capacity
            // counts it until the map is cleared. A group is 8 slots wide on
            // arm64 and 16 on x86-64, so the emptied open map has the retained
            // capacity, or one more for that removal.
            let (item_capacity, open_capacity, closed_capacity, queue_capacity) =
                next.base.nodes.capacities();
            assert_eq!(
                (item_capacity, closed_capacity, queue_capacity),
                (retained.0, retained.2, retained.3)
            );
            assert!(
                open_capacity == retained.1 || open_capacity == retained.1 + 1,
                "open map capacity {open_capacity} after {}",
                retained.1
            );
            assert_eq!(next.base.nodes.items.as_ptr() as usize, items);
            assert!(next.base.nodes.items.is_empty());
            assert_eq!(next.base.nodes.get_best_open_node(), None);
            assert_eq!(next.base.nodes.open_count(), 0);
            assert_eq!(next.base.nodes.closed_count(), 0);
            assert_eq!(next.base.max_search_nodes, 2);
            // Refilling a pre-sized map can leave a different tombstone count
            // than growing from empty, so the open map capacity may differ by one.
            fill(&mut next.base.nodes);
            let (item_capacity, open_capacity, closed_capacity, queue_capacity) =
                next.base.nodes.capacities();
            assert_eq!(
                (item_capacity, closed_capacity, queue_capacity),
                (retained.0, retained.2, retained.3)
            );
            assert!(
                open_capacity.abs_diff(retained.1) <= 1,
                "refilled open map capacity {open_capacity} after {}",
                retained.1
            );
        })
        .join()
        .unwrap();
    }

    thread_local! {
        static DRAWS: Cell<u32> = const { Cell::new(0) };
        /// The probe's region owner, installed per map as the native fixture's
        /// `install` did.
        static REGIONS: Cell<*mut crate::water_regions::Regions> = const { Cell::new(ptr::null_mut()) };
        static PROBE_WATER: crate::water::WaterServices = crate::water::WaterServices {
            water_regions: probe_regions,
            ..crate::water::fixture()
        };
    }
    extern "C" fn probe_random(_: *mut c_void) -> u32 {
        DRAWS.set(DRAWS.get() + 1);
        0x9abc_def0
    }
    extern "C" fn probe_regions() -> *mut crate::water_regions::Regions {
        REGIONS.get()
    }
    extern "C" fn probe_water_services() -> *const crate::water::WaterServices {
        PROBE_WATER.with(ptr::from_ref)
    }

    /// The native ship fixture's map, shared table and region owner: a
    /// `2^log` square map whose every tile is `kind` inside the void border a
    /// map with freeform edges has on all four sides, a fresh owner, and a
    /// random draw that counts. No fixture tile is a lock.
    struct Probe {
        map: crate::map_func::fixture::TestMap,
        s: &'static Services,
        width: u32,
    }
    impl Probe {
        fn new(log: u32, kind: TileType) -> Self {
            let map = crate::map_func::fixture::TestMap::new(log, log);
            let width = 1 << log;
            let movement = Box::leak(Box::new(crate::movement::MovementServices {
                ..crate::test_tables::MOVEMENT
            }));
            let s: &'static Services = Box::leak(Box::new(Services {
                movement,
                water_services: probe_water_services,
                ..crate::services::fixture(ptr::null_mut(), probe_random)
            }));
            movement.shared = s;
            let mut probe = Self { map, s, width };
            probe.fill(kind);
            probe.install();
            DRAWS.set(0);
            probe
        }
        /// A fresh region owner for the map, as `Map::Allocate` makes; the
        /// replaced one is leaked, as a caller may still hold it.
        fn install(&mut self) {
            REGIONS.set(Box::into_raw(Box::new(crate::water_regions::Regions::new(
                self.width, self.width,
            ))));
        }
        /// `Tile(t, kind)`: the tile's type, every other field zero.
        fn tile(&mut self, t: u32, kind: TileType) {
            let t = TileIndex::from_base(t);
            self.map.set_tile_type(t, kind);
            self.map.set_m5(t, 0);
        }
        /// Every tile `kind`, inside the void border.
        fn fill(&mut self, kind: TileType) {
            let w = self.width;
            for t in 0..w * w {
                let (x, y) = (t % w, t / w);
                let border = x == 0 || y == 0 || x == w - 1 || y == w - 1;
                self.tile(t, if border { TileType::MP_VOID } else { kind });
            }
        }
        /// One-tile-wide river rows on every odd y below `rows`, from x = 1 to
        /// width - 2, each joined to the next at alternating ends.
        fn carve_river(&mut self, rows: u32) {
            let w = self.width;
            self.fill(TileType::MP_CLEAR);
            for y in (1..rows).step_by(2) {
                for x in 1..=w - 2 {
                    self.tile(x + y * w, TileType::MP_WATER);
                }
                if y < rows - 2 {
                    let x = if (y / 2) & 1 != 0 { 1 } else { w - 2 };
                    self.tile(x + (y + 1) * w, TileType::MP_WATER);
                }
            }
        }
        /// The cases' search over a ship at `tile` facing `direction` on the
        /// one track `state` as `trackdir`, bound for `dest_tile`, at speed 100
        /// with the cases' curve penalties. The ship has no order (`OT_NOTHING`).
        #[expect(
            unsafe_code,
            reason = "attaches the leaked order state to the fresh record"
        )]
        fn vehicle(
            &self,
            tile: u32,
            dest_tile: u32,
            direction: Direction,
            trackdir: Trackdir,
        ) -> Vehicle<'_> {
            let record = crate::vehicle_base::VehicleRecord::new(
                ptr::null_mut(),
                crate::vehicle_type::VehicleType::VEH_SHIP,
            );
            let orders = Box::leak(Box::new(crate::orders::VehicleOrders {
                current_order: std::mem::MaybeUninit::new(crate::orders::Order::default()),
                orders: ptr::null_mut(),
                next_shared: ptr::null_mut(),
                previous_shared: ptr::null_mut(),
            }));
            // SAFETY: The fresh record is exclusive to the test, which leaks it.
            unsafe { (*record).orders = orders };
            Vehicle::new(
                self.s,
                VehicleRef(NonNull::new(record).unwrap()),
                Input {
                    tile,
                    dest_tile,
                    direction: direction.to_underlying(),
                    max_speed: 100,
                    ocean_speed_frac: 0,
                    canal_speed_frac: 0,
                    ship_curve45_penalty: 20,
                    ship_curve90_penalty: 100,
                    unit_number: 0,
                },
                crate::track_func::track_to_track_bits(crate::track_func::trackdir_to_track(
                    trackdir,
                )),
                trackdir,
            )
        }
    }
    /// `ChooseShipTrack` from the ship's tile, forward along its trackdir only.
    fn choose(v: &Vehicle<'_>, path: &mut ShipPathCache) -> (Trackdir, bool, Trackdir) {
        let mut path_found = false;
        let mut best_origin_dir = Trackdir::INVALID_TRACKDIR;
        let td = super::choose_ship_track(
            v,
            TileIndex::from_base(v.input.tile),
            crate::track_func::trackdir_to_trackdir_bits(v.trackdir),
            TrackdirBits::TRACKDIR_BIT_NONE,
            &mut path_found,
            path,
            &mut best_origin_dir,
        );
        (td, path_found, best_origin_dir)
    }
    /// The `ship_yapf` witnesses one search hits, as the differences around it.
    /// The caller holds [`scratch_lock`], which every test running a ship search
    /// takes, so no other search counts meanwhile.
    struct Stats([u64; 7]);
    impl Stats {
        const NAMES: [usize; 7] = [
            witness::SHIP_YAPF_REGION_NODES,
            witness::SHIP_YAPF_TRACK_NODES,
            witness::SHIP_YAPF_RETRIES,
            witness::SHIP_YAPF_TRACK_LIMITS,
            witness::SHIP_YAPF_LOST,
            witness::SHIP_YAPF_RANDOM_DRAWS,
            witness::SHIP_YAPF_REGION_LIMITS,
        ];
        fn start() -> Self {
            witness::openttd_rust_witness_enable();
            Self(Self::NAMES.map(|i| witness::openttd_rust_witness_count(i)))
        }
        fn get(&self, name: usize) -> u64 {
            let i = Self::NAMES.iter().position(|&n| n == name).unwrap();
            witness::openttd_rust_witness_count(name) - self.0[i]
        }
    }

    /// The path a ship owner holds, through the exports `ship.h` calls from save
    /// and load: push, size and get, and save/load's staging write of one
    /// element by index, which changes only that element.
    #[test]
    #[expect(unsafe_code, reason = "calls the path exports on a live ship owner")]
    fn the_ship_owner_holds_its_path_through_the_save_load_exports() {
        use super::{
            openttd_rust_ship_path_get, openttd_rust_ship_path_push, openttd_rust_ship_path_set,
            openttd_rust_ship_path_size,
        };
        let state = crate::ship_control::openttd_rust_ship_state_new();
        // SAFETY: The owner is live until it is destroyed below, and the path is
        // its own, which no other reference reaches.
        unsafe {
            let path = crate::ship_control::openttd_rust_ship_state_path(state);
            openttd_rust_ship_path_push(path, 255);
            openttd_rust_ship_path_push(path, 13);
            assert_eq!(openttd_rust_ship_path_size(path), 2);
            assert_eq!(
                (
                    openttd_rust_ship_path_get(path, 0),
                    openttd_rust_ship_path_get(path, 1)
                ),
                (255, 13)
            );
            openttd_rust_ship_path_set(path, 0, 2);
            assert_eq!(openttd_rust_ship_path_size(path), 2);
            assert_eq!(
                (
                    openttd_rust_ship_path_get(path, 0),
                    openttd_rust_ship_path_get(path, 1)
                ),
                (2, 13)
            );
            crate::ship_control::openttd_rust_ship_state_destroy(state);
        }
    }

    /// The three searches on a 32 by 32 sea, a ship on (10, 20) heading
    /// south-east: the track search goes straight on without a random draw, a
    /// destination four tiles behind makes the reverse origin the better one, a
    /// blocked ship reverses into the one trackdir that leads anywhere, and the
    /// high-level path is the ship's own patch.
    #[test]
    #[expect(unsafe_code, reason = "invalidates the probe's own region owner")]
    fn sea_searches_choose_reverse_and_find_the_region_path() {
        let _scratch = scratch_lock();
        let mut p = Probe::new(5, TileType::MP_WATER);
        let tile = 10 + 32 * 20;
        let mut path = ShipPathCache::default();
        let v = p.vehicle(
            tile,
            10 + 32 * 24,
            Direction::DIR_SE,
            Trackdir::TRACKDIR_Y_SE,
        );
        let (td, path_found, best_origin_dir) = choose(&v, &mut path);
        assert!(path_found);
        assert_eq!(td, Trackdir::TRACKDIR_Y_SE);
        assert_eq!(best_origin_dir, Trackdir::TRACKDIR_Y_SE);
        assert!(path.empty());
        assert_eq!(DRAWS.get(), 0);
        // The destination four tiles behind: the reverse origin is the better one.
        let v = p.vehicle(
            tile,
            tile - 4 * 32,
            Direction::DIR_SE,
            Trackdir::TRACKDIR_Y_SE,
        );
        assert!(super::check_ship_reverse(&v, None));
        assert_eq!(DRAWS.get(), 0);
        // A blocked ship may reverse into Y_NW, LOWER_W or RIGHT_N. The water
        // beside it is land, so that only Y_NW leads anywhere, as the reverse
        // trackdir the case observes.
        for t in [tile - 1, tile + 1] {
            p.tile(t, TileType::MP_CLEAR);
            // SAFETY: The probe's owner, which no other reference reaches.
            crate::water_regions::invalidate_water_region(
                unsafe { &mut *REGIONS.get() },
                p.s,
                TileIndex::from_base(t),
            );
        }
        // Each native probe call built its ship afresh over the edited map.
        let v = p.vehicle(
            tile,
            tile - 4 * 32,
            Direction::DIR_SE,
            Trackdir::TRACKDIR_Y_SE,
        );
        let mut trackdir = Trackdir::INVALID_TRACKDIR;
        assert!(super::check_ship_reverse(&v, Some(&mut trackdir)));
        assert_eq!(trackdir, Trackdir::TRACKDIR_Y_NW);
        assert_eq!(DRAWS.get(), 0);
        let patches = super::find_water_region_path(&v, TileIndex::from_base(tile), 5);
        assert_eq!(patches.len(), 1);
        assert!(patches[0].label == crate::water_regions::WaterRegionPatchLabel::from_base(1));
    }

    /// A one-tile-wide winding river exceeds the low-level node limit, then a
    /// failed retry. The region cache is stale on purpose: each region was
    /// queried while the map was open sea and the river was carved without
    /// invalidating it, which production never does. The high-level path is
    /// then five regions straight south from the ship, the unrestricted search
    /// follows the river past the limit, and the restricted retry is shut
    /// inside a corridor that the river leaves at once. The case observes that
    /// retry's failure, which a consistent cache cannot give.
    #[test]
    #[expect(unsafe_code, reason = "warms the probe's own region owner")]
    fn a_winding_river_exceeds_the_node_limit_then_a_failed_retry() {
        // The unchanged generic search's follows on this chain at the 5120 node
        // limit, which `yapf_base`'s test of the shared loop observes against
        // the pinned original.
        const LIMIT_FOLLOWS: u64 = 5121;
        let _scratch = scratch_lock();
        let mut p = Probe::new(8, TileType::MP_WATER);
        for y in (0..256).step_by(16) {
            for x in (0..256).step_by(16) {
                let world = crate::map_func::World::new(p.s);
                // SAFETY: The probe's owner, which no other reference reaches.
                let patch = crate::water_regions::get_water_region_patch_info(
                    unsafe { &mut *REGIONS.get() },
                    &world,
                    p.s,
                    TileIndex::from_base(x + 8 + (y + 8) * 256),
                );
                assert!(patch.label == crate::water_regions::WaterRegionPatchLabel::from_base(1));
            }
        }
        p.carve_river(255);
        DRAWS.set(0);
        let v = p.vehicle(
            1 + 256,
            1 + 256 * 101,
            Direction::DIR_SW,
            Trackdir::TRACKDIR_X_SW,
        );
        let mut path = ShipPathCache::default();
        let stats = Stats::start();
        let (_, path_found, _) = choose(&v, &mut path);
        assert!(!path_found);
        assert_eq!(stats.get(witness::SHIP_YAPF_TRACK_LIMITS), 1);
        assert_eq!(stats.get(witness::SHIP_YAPF_RETRIES), 1);
        assert_eq!(stats.get(witness::SHIP_YAPF_LOST), 1);
        // The long winding route reaches the same fixed limit as the unchanged
        // generic search. The restricted retry additionally searches its start
        // patch.
        let track_nodes = stats.get(witness::SHIP_YAPF_TRACK_NODES);
        assert!(
            (LIMIT_FOLLOWS..=LIMIT_FOLLOWS + 256).contains(&track_nodes),
            "{track_nodes}"
        );
        let random_draws = stats.get(witness::SHIP_YAPF_RANDOM_DRAWS);
        assert!((1..=8).contains(&random_draws), "{random_draws}");
        assert_eq!(u64::from(DRAWS.get()), random_draws);
    }

    /// The map-derived high-level node limit: on 128 by 128 tiles the river is
    /// one chain of more than 256 region patches. The destination is at its
    /// head and the ship at its tail, with eight tiles of river ahead.
    #[test]
    fn a_region_chain_past_the_map_derived_limit_loses_the_ship() {
        let _scratch = scratch_lock();
        let mut p = Probe::new(7, TileType::MP_CLEAR);
        p.carve_river(127);
        p.install();
        DRAWS.set(0);
        let v = p.vehicle(
            118 + 128 * 125,
            1 + 128,
            Direction::DIR_SW,
            Trackdir::TRACKDIR_X_SW,
        );
        let mut path = ShipPathCache::default();
        let stats = Stats::start();
        let (_, path_found, _) = choose(&v, &mut path);
        assert!(!path_found);
        assert_eq!(stats.get(witness::SHIP_YAPF_REGION_NODES), 257);
        assert_eq!(stats.get(witness::SHIP_YAPF_REGION_LIMITS), 1);
        assert_eq!(stats.get(witness::SHIP_YAPF_TRACK_NODES), 0);
        assert_eq!(stats.get(witness::SHIP_YAPF_LOST), 1);
        assert_eq!(stats.get(witness::SHIP_YAPF_RANDOM_DRAWS), 8);
        assert_eq!(DRAWS.get(), 8);
    }
}
