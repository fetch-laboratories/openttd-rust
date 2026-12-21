/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Rail YAPF pathfinding (`pathfinder/yapf/yapf_rail.cpp`) and supporting components.
//!
//! Includes cost calculation (`yapf_costrail.hpp`, `yapf_costbase.hpp`), destinations
//! (`yapf_destrail.hpp`), segment cost cache (`yapf_costcache.hpp`), node
//! (`yapf_node_rail.hpp`) and the desync dump (`DumpState`), over the two-way
//! origin (`yapf_common.rs`), main loop (`yapf_base.rs`) and node list
//! (`nodelist.rs`). Lookup maps are never iterated.
//!
//! Each entry is a synchronous call under the game-state mutex. A search loads
//! the map descriptor once, at entry: no service it calls loads, resets or
//! yields the map. The station triggers of a path reservation run `NewGRF`
//! callbacks, which cannot reach the search; still, no reference into the node
//! storage, the segment storage or the global caches is live across any
//! service call: callers copy what they need before the call and re-read after
//! it.
#![allow(unsafe_code)]
use crate::bitmath_func::{find_first_bit, kill_first_bit, kill_first_bit_u16};
use crate::cargo_type::CargoType;
use crate::dbg_helpers::DumpTarget;
use crate::debug::debug;
use crate::direction_func::reverse_diag_dir;
use crate::direction_type::DiagDirection;
use crate::follow_track::{CFollowTrackT, ErrorCode, get_speed_limit};
use crate::game_state::GameState;
use crate::map_func::World;
use crate::node_hash::NodeMap;
use crate::nodelist::NodeList;
use crate::order_type::{OrderDepotActionFlag, OrderType};
use crate::pathfinder_func::calc_closest_station_tile;
use crate::pathfinder_type::{
    FindDepotData, YAPF_INFINITE_PENALTY, YAPF_TILE_CORNER_LENGTH, YAPF_TILE_LENGTH,
};
use crate::pbs::{PBSTileInfo, Pbs};
use crate::rail_map::is_pbs_signal;
use crate::rail_type::{RailType, RailTypes};
use crate::services::{ByteSpan, Services};
use crate::services_assert::native_assert;
use crate::settings_type::SettingAddresses;
use crate::signal_type::{SignalState, SignalType};
use crate::station_type::StationAnimationTrigger;
use crate::station_type::StationRandomTrigger;
use crate::station_type::{StationID, StationType};
use crate::tile_type::{TILE_SIZE, TileIndex, TileType};
use crate::track_func::{
    diagdir_reaches_tracks, find_first_trackdir, has_trackdir, is_diagonal_trackdir,
    is_valid_trackdir, next_trackdir, remove_first_trackdir, reverse_trackdir,
    track_overlaps_tracks, track_status_to_trackdir_bits, trackdir_crosses_trackdirs,
    trackdir_to_exitdir, trackdir_to_track,
};
use crate::track_type::{Track, TrackBits, Trackdir, TrackdirBits};
use crate::transport_type::TransportType;
use crate::witness;
use crate::yapf_base::{CYapfBaseT, Yapf};
use crate::yapf_common::{octile_distance_cost, set_origin_two_way};
use crate::yapf_costbase::st_slope_cost;
use crate::yapf_node::{CYapfNodeKeyTrackDir, DumpNode, TrackNode, YapfNode, dump_node_base};
use crate::yapf_type::{
    ESRF_ABORT_PF_MASK, ESRF_CACHED_MASK, ESRF_POSSIBLE_TARGET, EndSegmentReason, EndSegmentReasons,
};

/// `CYapfRailSegmentKey`: key for cached segment cost for rail YAPF.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CYapfRailSegmentKey(u32);
impl CYapfRailSegmentKey {
    /// `CYapfRailSegmentKey(const CYapfNodeKeyTrackDir &)`.
    #[inline]
    fn new(node_key: CYapfNodeKeyTrackDir) -> Self {
        Self((node_key.0.tile.base() << 4) | u32::from(node_key.0.td.to_underlying()))
    }
}

impl CYapfRailSegmentKey {
    /// `GetTile`.
    #[inline]
    fn get_tile(self) -> TileIndex {
        TileIndex::from_base(self.0 >> 4)
    }
    /// `GetTrackdir`.
    #[inline]
    fn get_trackdir(self) -> Trackdir {
        Trackdir::from_underlying((self.0 & 0x0F) as u8)
    }
    /// `Dump`.
    fn dump(self, dmp: &mut DumpTarget) {
        dmp.write_tile("tile", self.get_tile());
        dmp.write_enum_t("td", self.get_trackdir());
    }
}

/// `CYapfRailSegment`: cached segment cost for rail YAPF.
#[derive(Clone, Copy)]
struct CYapfRailSegment {
    key: CYapfRailSegmentKey,
    last_tile: TileIndex,
    last_td: Trackdir,
    cost: i32,
    last_signal_tile: TileIndex,
    last_signal_td: Trackdir,
    end_segment_reason: EndSegmentReasons,
}
impl CYapfRailSegment {
    /// `CYapfRailSegment(const CYapfRailSegmentKey &key)`.
    #[inline]
    fn new(key: CYapfRailSegmentKey) -> Self {
        Self {
            key,
            last_tile: TileIndex::INVALID_TILE,
            last_td: Trackdir::INVALID_TRACKDIR,
            cost: -1,
            last_signal_tile: TileIndex::INVALID_TILE,
            last_signal_td: Trackdir::INVALID_TRACKDIR,
            end_segment_reason: EndSegmentReasons::default(),
        }
    }
}

impl CYapfRailSegment {
    /// `Dump`; `identity` is the segment's, which stands for its key's address.
    fn dump(&self, dmp: &mut DumpTarget, identity: usize) {
        dmp.write_struct_t::<CYapfRailSegmentKey>("key", Some(identity), |dmp| {
            self.key.dump(dmp);
        });
        dmp.write_tile("last_tile", self.last_tile);
        dmp.write_enum_t("last_td", self.last_td);
        dmp.write_value("cost", self.cost);
        dmp.write_tile("last_signal_tile", self.last_signal_tile);
        dmp.write_enum_t("last_signal_td", self.last_signal_td);
        dmp.write_enum_t("end_segment_reason", self.end_segment_reason);
    }
}

/// A node's `CYapfRailSegment *segment`: an index into the search's
/// `local_cache` or into its instantiation's global cache `heap`. Both only
/// grow while a search lives, so a reference stays valid as the original's
/// pointer into a `std::deque` does.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CachedDataRef {
    global: bool,
    index: u32,
}
impl CachedDataRef {
    /// `segment = nullptr`, which `Set` leaves until the cache fetch connects it.
    const NULL: Self = Self {
        global: false,
        index: u32::MAX,
    };
    /// The segment's identity in a dump, in place of its address: `None` for
    /// `nullptr`.
    #[inline]
    fn identity(self) -> Option<usize> {
        (self != Self::NULL).then(|| ((self.index as usize) << 1) | usize::from(self.global))
    }
}

/// `CYapfRailNode::flags_u`: the `inherited_flags` word whose first three
/// bytes are `flags_s.target_seen`, `choice_seen` and `last_signal_was_red`.
#[repr(transparent)]
#[derive(Clone, Copy, Default)]
struct CYapfRailNodeFlags(u32);
impl CYapfRailNodeFlags {
    const TARGET_SEEN: u32 = 1;
    const CHOICE_SEEN: u32 = 1 << 8;
    const LAST_SIGNAL_WAS_RED: u32 = 1 << 16;
    #[inline]
    fn get(self, flag: u32) -> bool {
        self.0 & flag != 0
    }
    #[inline]
    fn set(&mut self, flag: u32, value: bool) {
        if value {
            self.0 |= flag;
        } else {
            self.0 &= !flag;
        }
    }
}

/// `CYapfRailNode`: Yapf Node for rail YAPF. The intrusive hash link belongs
/// to the native hash table, and `is_choice` is unobserved.
#[derive(Clone, Copy)]
struct CYapfRailNode {
    key: CYapfNodeKeyTrackDir,
    parent: Option<usize>,
    cost: i32,
    estimate: i32,
    segment: CachedDataRef,
    num_signals_passed: u16,
    flags_u: CYapfRailNodeFlags,
    last_red_signal_type: SignalType,
    last_signal_type: SignalType,
}
impl TrackNode for CYapfRailNode {
    /// `CYapfRailNode::Set`, with the parent's index and value.
    #[inline]
    fn set(parent: Option<(usize, &Self)>, tile: TileIndex, td: Trackdir, is_choice: bool) -> Self {
        let mut n = match parent {
            None => Self {
                key: CYapfNodeKeyTrackDir::set(tile, td),
                parent: None,
                cost: 0,
                estimate: 0,
                segment: CachedDataRef::NULL,
                num_signals_passed: 0,
                flags_u: CYapfRailNodeFlags(0),
                last_red_signal_type: SignalType::SIGTYPE_BLOCK,
                /* We use PBS as initial signal type because if we are in
                 * a PBS section and need to route, i.e. we're at a safe
                 * waiting point of a station, we need to account for the
                 * reservation costs. If we are in a normal block then we
                 * should be alone in there and as such the reservation
                 * costs should be 0 anyway. If there would be another
                 * train in the block, i.e. passing signals at danger
                 * then avoiding that train with help of the reservation
                 * costs is not a bad thing, actually it would probably
                 * be a good thing to do. */
                last_signal_type: SignalType::SIGTYPE_PBS,
            },
            Some((index, parent)) => Self {
                key: CYapfNodeKeyTrackDir::set(tile, td),
                parent: Some(index),
                cost: 0,
                estimate: 0,
                segment: CachedDataRef::NULL,
                num_signals_passed: parent.num_signals_passed,
                flags_u: parent.flags_u,
                last_red_signal_type: parent.last_red_signal_type,
                last_signal_type: parent.last_signal_type,
            },
        };
        n.flags_u.set(
            CYapfRailNodeFlags::CHOICE_SEEN,
            n.flags_u.get(CYapfRailNodeFlags::CHOICE_SEEN) | is_choice,
        );
        n
    }
    #[inline]
    fn set_cost(&mut self, value: i32) {
        self.cost = value;
    }
}
/// The context is the search's `*segment` reader.
impl<C: Fn(CachedDataRef) -> CYapfRailSegment + ?Sized> DumpNode<C> for CYapfRailNode {
    /// `Dump`.
    fn dump(&self, item: usize, dmp: &mut DumpTarget, items: &[Self], ctx: &C) {
        dump_node_base(self, item, dmp, items, ctx);
        // `WriteStructT` tests the pointer before it reads the segment.
        let identity = self.segment.identity();
        dmp.write_struct_t::<CYapfRailSegment>("segment", identity, |dmp| {
            ctx(self.segment).dump(dmp, identity.unwrap_or_default());
        });
        dmp.write_value("num_signals_passed", self.num_signals_passed);
        let yes_no = |flag| if self.flags_u.get(flag) { "Yes" } else { "No" };
        dmp.write_value("target_seen", yes_no(CYapfRailNodeFlags::TARGET_SEEN));
        dmp.write_value("choice_seen", yes_no(CYapfRailNodeFlags::CHOICE_SEEN));
        dmp.write_value(
            "last_signal_was_red",
            yes_no(CYapfRailNodeFlags::LAST_SIGNAL_WAS_RED),
        );
        dmp.write_enum_t("last_red_signal_type", self.last_red_signal_type);
    }
}
impl YapfNode for CYapfRailNode {
    type Key = CYapfNodeKeyTrackDir;
    #[inline]
    fn key(&self) -> CYapfNodeKeyTrackDir {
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
}

/// `CSegmentCostCacheT<CYapfRailSegment>`: hash-map and storage (heap) of
/// segments. Nodes reference the segment that contains cached (or non-cached)
/// segment cost information. Segment key is always the same (tile and trackdir)
/// and represents the beginning of the segment.
struct CSegmentCostCacheT {
    map: NodeMap<CYapfRailSegmentKey, usize>,
    heap: Vec<CYapfRailSegment>,
}
impl CSegmentCostCacheT {
    const fn new() -> Self {
        Self {
            map: NodeMap::with_hasher(std::hash::BuildHasherDefault::new()),
            heap: Vec::new(),
        }
    }
    /// `Flush`: flush (clear) the cache.
    #[inline]
    fn flush(&mut self) {
        self.map.clear();
        self.heap.clear();
    }
    /// `Get`: the segment of `key`, created when the map lacks it.
    #[inline]
    fn get(&mut self, key: CYapfRailSegmentKey, found: &mut bool) -> usize {
        if let Some(&item) = self.map.get(&key) {
            *found = true;
            item
        } else {
            *found = false;
            let item = self.heap.len();
            self.heap.push(CYapfRailSegment::new(key));
            self.map.insert(key, item);
            item
        }
    }
}

/// One instantiation's `stGetGlobalCache` statics: `last_rail_change_counter`
/// and the cache `C`.
struct GlobalCache {
    last_rail_change_counter: i32,
    c: CSegmentCostCacheT,
}

/// `CSegmentCostCacheBase::s_rail_change_counter`: if any track changes, this
/// counter is incremented - that will invalidate segment cost cache.
static S_RAIL_CHANGE_COUNTER: GameState<i32> = GameState::new(0);

/// The six instantiations' global caches, indexed by [`Types::GLOBAL_CACHE`].
static GLOBAL_CACHES: GameState<[GlobalCache; 6]> = GameState::new(
    [const {
        GlobalCache {
            last_rail_change_counter: 0,
            c: CSegmentCostCacheT::new(),
        }
    }; 6],
);

/// `CYapfRail_TypesT`: what distinguishes the six rail pathfinder
/// instantiations, chosen at compile time as the original's templates are.
trait Types: Sized {
    /// `TrackFollower::Allow90degTurns()`.
    const ALLOW_90DEG_TURNS: bool;
    /// `TrackFollower::DoTrackMasking()`, true for `CFollowTrackFreeRail`,
    /// which only the safe tile search (`CYapfFollowAnySafeTileRailT`) uses.
    const DO_TRACK_MASKING: bool;
    /// The instantiation's `stGetGlobalCache` statics in [`GLOBAL_CACHES`].
    const GLOBAL_CACHE: usize;
    /// `PfDestination`.
    type PfDestination: PfDestination<Self>;
}

/// `CYapfRail`: `CFollowTrackRail`, `CYapfDestinationTileOrStationRailT`, `CYapfFollowRailT`.
struct CYapfRail;
impl Types for CYapfRail {
    const ALLOW_90DEG_TURNS: bool = true;
    const DO_TRACK_MASKING: bool = false;
    const GLOBAL_CACHE: usize = 0;
    type PfDestination = CYapfDestinationTileOrStationRailT;
}
/// `CYapfRailNo90`: `CFollowTrackRailNo90`, `CYapfDestinationTileOrStationRailT`, `CYapfFollowRailT`.
struct CYapfRailNo90;
impl Types for CYapfRailNo90 {
    const ALLOW_90DEG_TURNS: bool = false;
    const DO_TRACK_MASKING: bool = false;
    const GLOBAL_CACHE: usize = 1;
    type PfDestination = CYapfDestinationTileOrStationRailT;
}
/// `CYapfAnyDepotRail`: `CFollowTrackRail`, `CYapfDestinationAnyDepotRailT`, `CYapfFollowAnyDepotRailT`.
struct CYapfAnyDepotRail;
impl Types for CYapfAnyDepotRail {
    const ALLOW_90DEG_TURNS: bool = true;
    const DO_TRACK_MASKING: bool = false;
    const GLOBAL_CACHE: usize = 2;
    type PfDestination = CYapfDestinationAnyDepotRailT;
}
/// `CYapfAnyDepotRailNo90`: `CFollowTrackRailNo90`, `CYapfDestinationAnyDepotRailT`, `CYapfFollowAnyDepotRailT`.
struct CYapfAnyDepotRailNo90;
impl Types for CYapfAnyDepotRailNo90 {
    const ALLOW_90DEG_TURNS: bool = false;
    const DO_TRACK_MASKING: bool = false;
    const GLOBAL_CACHE: usize = 3;
    type PfDestination = CYapfDestinationAnyDepotRailT;
}
/// `CYapfAnySafeTileRail`: `CFollowTrackFreeRail`, `CYapfDestinationAnySafeTileRailT`, `CYapfFollowAnySafeTileRailT`.
struct CYapfAnySafeTileRail;
impl Types for CYapfAnySafeTileRail {
    const ALLOW_90DEG_TURNS: bool = true;
    const DO_TRACK_MASKING: bool = true;
    const GLOBAL_CACHE: usize = 4;
    type PfDestination = CYapfDestinationAnySafeTileRailT;
}
/// `CYapfAnySafeTileRailNo90`: `CFollowTrackFreeRailNo90`, `CYapfDestinationAnySafeTileRailT`, `CYapfFollowAnySafeTileRailT`.
struct CYapfAnySafeTileRailNo90;
impl Types for CYapfAnySafeTileRailNo90 {
    const ALLOW_90DEG_TURNS: bool = false;
    const DO_TRACK_MASKING: bool = true;
    const GLOBAL_CACHE: usize = 5;
    type PfDestination = CYapfDestinationAnySafeTileRailT;
}

/// The destination provider of an instantiation (`yapf_destrail.hpp`).
trait PfDestination<T: Types>: Sized {
    /// The provider before `SetDestination`.
    fn new() -> Self;
    /// `SetDestination(v, override_rail_type)`.
    fn set_destination(pf: &mut CYapfRailT<'_, T>, override_rail_type: bool);
    /// `PfDetectDestination(TileIndex, Trackdir)`: called by YAPF to detect if
    /// node ends in the desired destination.
    fn pf_detect_destination_tile(pf: &CYapfRailT<'_, T>, tile: TileIndex, td: Trackdir) -> bool;
    /// `PfCalcEstimate`: called by YAPF to calculate cost estimate. Calculates
    /// distance to the destination adds it to the actual cost from origin and
    /// stores the sum to the `Node::estimate`.
    fn pf_calc_estimate(pf: &CYapfRailT<'_, T>, n: &mut CYapfRailNode) -> bool;
}

/// `CYapfDestinationAnyDepotRailT`.
struct CYapfDestinationAnyDepotRailT;
impl<T: Types> PfDestination<T> for CYapfDestinationAnyDepotRailT {
    fn new() -> Self {
        Self
    }
    fn set_destination(pf: &mut CYapfRailT<'_, T>, override_rail_type: bool) {
        pf.set_destination_base(override_rail_type);
    }
    #[inline]
    fn pf_detect_destination_tile(pf: &CYapfRailT<'_, T>, tile: TileIndex, _: Trackdir) -> bool {
        pf.world.is_rail_depot_tile(tile)
    }
    #[inline]
    fn pf_calc_estimate(_: &CYapfRailT<'_, T>, n: &mut CYapfRailNode) -> bool {
        n.estimate = n.cost;
        true
    }
}

/// `CYapfDestinationAnySafeTileRailT`.
struct CYapfDestinationAnySafeTileRailT;
impl<T: Types> PfDestination<T> for CYapfDestinationAnySafeTileRailT {
    fn new() -> Self {
        Self
    }
    fn set_destination(pf: &mut CYapfRailT<'_, T>, override_rail_type: bool) {
        pf.set_destination_base(override_rail_type);
    }
    #[inline]
    fn pf_detect_destination_tile(pf: &CYapfRailT<'_, T>, tile: TileIndex, td: Trackdir) -> bool {
        pf.pbs
            .is_safe_waiting_position(pf.v, tile, td, true, !T::ALLOW_90DEG_TURNS)
            && pf
                .pbs
                .is_waiting_position_free(pf.v, tile, td, !T::ALLOW_90DEG_TURNS)
    }
    #[inline]
    fn pf_calc_estimate(_: &CYapfRailT<'_, T>, n: &mut CYapfRailNode) -> bool {
        n.estimate = n.cost;
        true
    }
}

/// `CYapfDestinationTileOrStationRailT`.
struct CYapfDestinationTileOrStationRailT {
    dest_tile: TileIndex,
    dest_trackdirs: TrackdirBits,
    dest_station_id: StationID,
    any_depot: bool,
}
impl<T: Types<PfDestination = Self>> PfDestination<T> for CYapfDestinationTileOrStationRailT {
    fn new() -> Self {
        Self {
            dest_tile: TileIndex::INVALID_TILE,
            dest_trackdirs: TrackdirBits::TRACKDIR_BIT_NONE,
            dest_station_id: StationID::Invalid,
            any_depot: false,
        }
    }
    /// `SetDestination(const Train *v)`; the override is the base's default `false`.
    fn set_destination(pf: &mut CYapfRailT<'_, T>, override_rail_type: bool) {
        let v = pf.v.vehicle();
        pf.dest.any_depot = false;
        let order = v.current_order();
        let order_type = order.get_type();
        if order_type == OrderType::OT_GOTO_WAYPOINT || order_type == OrderType::OT_GOTO_STATION {
            if order_type == OrderType::OT_GOTO_WAYPOINT
                && !(pf.s.waypoint_is_single_tile)(order.get_destination().to_station_id().base())
            {
                /* In case of 'complex' waypoints we need to do a look
                 * ahead. This look ahead messes a bit about, which
                 * means that it 'corrupts' the cache. To prevent this
                 * we disable caching when we're looking for a complex
                 * waypoint. */
                pf.disable_cache(true);
            }
            pf.dest.dest_tile = calc_closest_station_tile(
                pf.s,
                // SAFETY: The shared table returns the static station command table.
                unsafe { &*(pf.s.station_commands)() },
                &pf.world,
                order.get_destination().to_station_id(),
                v.tile(),
                if v.current_order().get_type() == OrderType::OT_GOTO_STATION {
                    StationType::Rail
                } else {
                    StationType::RailWaypoint
                },
            );
            pf.dest.dest_station_id = order.get_destination().to_station_id();
            pf.dest.dest_trackdirs = TrackdirBits::INVALID_TRACKDIR_BIT;
        } else {
            if order_type == OrderType::OT_GOTO_DEPOT
                && order
                    .get_depot_action_type()
                    .test(OrderDepotActionFlag::NearestDepot)
            {
                pf.dest.any_depot = true;
            }
            pf.dest.dest_tile = v.dest_tile();
            pf.dest.dest_station_id = StationID::Invalid;
            pf.dest.dest_trackdirs =
                track_status_to_trackdir_bits(crate::movement::get_tile_track_status(
                    pf.s,
                    v.dest_tile(),
                    TransportType::TRANSPORT_RAIL,
                    0,
                    DiagDirection::INVALID_DIAGDIR,
                ));
        }
        pf.set_destination_base(override_rail_type);
    }
    #[inline]
    fn pf_detect_destination_tile(pf: &CYapfRailT<'_, T>, tile: TileIndex, td: Trackdir) -> bool {
        if pf.dest.dest_station_id != StationID::Invalid {
            return pf.world.has_station_tile_rail(tile)
                && (pf.world.get_station_index(tile) == pf.dest.dest_station_id)
                && (pf.world.get_rail_station_track(tile) == trackdir_to_track(td));
        }

        if pf.dest.any_depot {
            return pf.world.is_rail_depot_tile(tile);
        }

        (tile == pf.dest.dest_tile) && has_trackdir(pf.dest.dest_trackdirs, td)
    }
    #[inline]
    fn pf_calc_estimate(pf: &CYapfRailT<'_, T>, n: &mut CYapfRailNode) -> bool {
        if pf.pf_detect_destination(n) {
            n.estimate = n.cost;
            return true;
        }

        n.estimate = n.cost.wrapping_add(octile_distance_cost(
            pf.world.dimensions,
            pf.get_last_tile(n),
            pf.get_last_trackdir(n),
            pf.dest.dest_tile,
        ));
        native_assert!(pf.world.assertions() => n.parent
                .is_some_and(|parent| n.estimate >= pf.base.nodes.items[parent].estimate));
        true
    }
}

/// `TILE`: structure used inside `PfCalcCost()` to keep basic tile information.
#[derive(Clone, Copy)]
struct TileInfo {
    tile: TileIndex,
    td: Trackdir,
    tile_type: TileType,
    rail_type: RailType,
}
impl TileInfo {
    /// `TILE()`.
    fn invalid() -> Self {
        Self {
            tile: TileIndex::INVALID_TILE,
            td: Trackdir::INVALID_TRACKDIR,
            tile_type: TileType::MP_VOID,
            rail_type: RailType::INVALID_RAILTYPE,
        }
    }
    /// `TILE(tile, td)`, with `GetTileRailType`.
    #[inline]
    fn new(world: &World<'_>, tile: TileIndex, td: Trackdir) -> Self {
        Self {
            tile,
            td,
            tile_type: world.kind(tile),
            rail_type: world.get_tile_rail_type(tile),
        }
    }
}

/// `MAX_SEGMENT_COST`.
const MAX_SEGMENT_COST: i32 = 10000;

/// One rail pathfinder: `CYapfT` over `CYapfBaseT`, `CYapfCostRailT`,
/// `CYapfSegmentCostCacheGlobalT`, `CYapfOriginTileTwoWayT`, the
/// instantiation's destination, its follow class and `CYapfReserveTrack`
/// (whose fields the depot search leaves unused), with `CYapfRailBase`.
struct CYapfRailT<'a, T: Types> {
    s: &'a Services,
    world: World<'a>,
    pbs: Pbs<'a>,
    /// `GetVehicle()`, which `FindPath` sets; nothing reads it before.
    v: crate::train::Handle,

    /// `CYapfBaseT`, over `NodeList<CYapfRailNode, 8, 10>`, which each
    /// search allocates as the original does.
    base: CYapfBaseT<CYapfRailNode>,

    // `CYapfCostRailT`.
    /// Maximum cost doesn't work with caching enabled (FS#2900).
    max_cost: i32,
    disable_cache: bool,
    sig_look_ahead_costs: Vec<i32>,
    treat_first_red_two_way_signal_as_eol: bool,
    stopped_on_first_two_way_signal: bool,

    // `CYapfSegmentCostCacheGlobalT`; the global cache is
    // `GLOBAL_CACHES[T::GLOBAL_CACHE]`.
    local_cache: Vec<CYapfRailSegment>,

    // `CYapfDestinationRailBase` and the instantiation's destination.
    compatible_railtypes: RailTypes,
    dest: T::PfDestination,

    // `CYapfReserveTrack`.
    /// The reservation target tile.
    res_dest_tile: TileIndex,
    /// The reservation target trackdir.
    res_dest_td: Trackdir,
    /// The reservation target node, which `SetReservationTarget` sets before any read.
    res_dest_node: usize,
    /// The tile where the reservation failed.
    res_fail_tile: TileIndex,
    /// The trackdir where the reservation failed.
    res_fail_td: Trackdir,
    /// Tile our reservation will originate from.
    origin_tile: TileIndex,
    /// List of signals turned red during a path reservation.
    signals_set_to_red: Vec<(TileIndex, Trackdir)>,
}

impl<'a, T: Types> CYapfRailT<'a, T> {
    /// `Tpf pf`: the constructors of `CYapfBaseT`, `CYapfCostRailT` and
    /// `CYapfSegmentCostCacheGlobalT`, in that order.
    fn new(s: &'a Services, v: crate::train::Handle) -> Self {
        let settings = s.settings();
        // SAFETY: The settings catalog holds canonical process-lifetime addresses.
        let (max_search_nodes, p0, p1, p2, max_signals) = unsafe {
            (
                settings.max_search_nodes(),
                settings.rail_look_ahead_signal_p0.read(),
                settings.rail_look_ahead_signal_p1.read(),
                settings.rail_look_ahead_signal_p2.read(),
                settings.rail_look_ahead_max_signals.read(),
            )
        };
        /* pre-compute look-ahead penalties into array */
        let mut sig_look_ahead_costs = Vec::with_capacity(max_signals as usize);
        for i in 0..max_signals {
            // `p0 + i * (p1 + i * p2)` promotes the int constants to the unsigned `i`.
            sig_look_ahead_costs.push(
                p0.cast_unsigned()
                    .wrapping_add(
                        i.wrapping_mul(
                            p1.cast_unsigned()
                                .wrapping_add(i.wrapping_mul(p2.cast_unsigned())),
                        ),
                    )
                    .cast_signed(),
            );
        }
        st_get_global_cache::<T>();
        Self {
            s,
            world: World::new(s),
            pbs: Pbs::acquire(s),
            v,
            base: CYapfBaseT::new(NodeList::new(), max_search_nodes.cast_signed()),
            max_cost: 0,
            disable_cache: false,
            sig_look_ahead_costs,
            treat_first_red_two_way_signal_as_eol: false,
            stopped_on_first_two_way_signal: false,
            local_cache: Vec::new(),
            compatible_railtypes: RailTypes::EMPTY,
            dest: T::PfDestination::new(),
            res_dest_tile: TileIndex::INVALID_TILE,
            res_dest_td: Trackdir::INVALID_TRACKDIR,
            res_dest_node: 0,
            res_fail_tile: TileIndex::INVALID_TILE,
            res_fail_td: Trackdir::INVALID_TRACKDIR,
            origin_tile: TileIndex::INVALID_TILE,
            signals_set_to_red: Vec::new(),
        }
    }

    /// `PfGetSettings().<field>`, loaded at its observation point.
    #[inline]
    fn setting<V: Copy>(&self, field: fn(&SettingAddresses) -> *const V) -> V {
        // SAFETY: The settings catalog holds canonical process-lifetime addresses.
        unsafe { field(self.s.settings()).read() }
    }
    /// A `PfGetSettings()` penalty, added into the original's `int` cost.
    #[inline]
    fn penalty(&self, field: fn(&SettingAddresses) -> *const u32) -> i32 {
        self.setting(field).cast_signed()
    }

    // Segment storage.

    /// `*n.segment`, read.
    #[inline]
    fn segment(&self, r: CachedDataRef) -> CYapfRailSegment {
        if r.global {
            // SAFETY: Serialized under the game-state mutex; the read ends here.
            unsafe { (&(*GLOBAL_CACHES.get()))[T::GLOBAL_CACHE].c.heap[r.index as usize] }
        } else {
            self.local_cache[r.index as usize]
        }
    }
    /// `*n.segment`, written.
    #[inline]
    fn set_segment(&mut self, r: CachedDataRef, value: CYapfRailSegment) {
        if r.global {
            // SAFETY: Serialized under the game-state mutex; the write ends here.
            unsafe {
                (&mut (*GLOBAL_CACHES.get()))[T::GLOBAL_CACHE].c.heap[r.index as usize] = value;
            }
        } else {
            self.local_cache[r.index as usize] = value;
        }
    }
    /// `CYapfRailNode::GetLastTile`.
    #[inline]
    fn get_last_tile(&self, n: &CYapfRailNode) -> TileIndex {
        native_assert!(self.world.assertions() => n.segment != CachedDataRef::NULL);
        self.segment(n.segment).last_tile
    }
    /// `CYapfRailNode::GetLastTrackdir`.
    #[inline]
    fn get_last_trackdir(&self, n: &CYapfRailNode) -> Trackdir {
        native_assert!(self.world.assertions() => n.segment != CachedDataRef::NULL);
        self.segment(n.segment).last_td
    }
    /// `CYapfRailNode::SetLastTileTrackdir`.
    #[inline]
    fn set_last_tile_trackdir(&mut self, n: &CYapfRailNode, tile: TileIndex, td: Trackdir) {
        native_assert!(self.world.assertions() => n.segment != CachedDataRef::NULL);
        let mut segment = self.segment(n.segment);
        segment.last_tile = tile;
        segment.last_td = td;
        self.set_segment(n.segment, segment);
    }

    // `CYapfSegmentCostCacheGlobalT`.

    // `CYapfCostRailT`.

    /// `SetTreatFirstRedTwoWaySignalAsEOL`: sets whether the first two-way
    /// signal should be treated as a dead end.
    fn set_treat_first_red_two_way_signal_as_eol(&mut self, enabled: bool) {
        self.treat_first_red_two_way_signal_as_eol = enabled;
    }
    /// `TreatFirstRedTwoWaySignalAsEOL`: returns whether the first two-way
    /// signal should be treated as a dead end.
    #[inline]
    fn treat_first_red_two_way_signal_as_eol(&self) -> bool {
        self.setting(|s| s.rail_firstred_twoway_eol) && self.treat_first_red_two_way_signal_as_eol
    }
    /// `SlopeCost`.
    #[inline]
    fn slope_cost(&self, tile: TileIndex, td: Trackdir) -> i32 {
        if !st_slope_cost(&self.world, tile, td) {
            return 0;
        }
        self.penalty(|s| s.rail_slope_penalty)
    }
    /// `CurveCost`.
    #[inline]
    fn curve_cost(&self, td1: Trackdir, td2: Trackdir) -> i32 {
        native_assert!(self.world.assertions() => is_valid_trackdir(td1));
        native_assert!(self.world.assertions() => is_valid_trackdir(td2));
        let mut cost = 0_i32;
        if T::ALLOW_90DEG_TURNS && has_trackdir(trackdir_crosses_trackdirs(td1), td2) {
            /* 90-deg curve penalty */
            cost = cost.wrapping_add(self.penalty(|s| s.rail_curve90_penalty));
        } else if td2 != next_trackdir(td1) {
            /* 45-deg curve penalty */
            cost = cost.wrapping_add(self.penalty(|s| s.rail_curve45_penalty));
        }
        cost
    }
    /// `SwitchCost`.
    #[inline]
    fn switch_cost(&self, tile1: TileIndex, tile2: TileIndex, exitdir: DiagDirection) -> i32 {
        if self.world.is_plain_rail_tile(tile1) && self.world.is_plain_rail_tile(tile2) {
            let t1 = TrackBits::from_underlying(kill_first_bit(
                (self.world.get_track_bits(tile1)
                    & diagdir_reaches_tracks(reverse_diag_dir(exitdir)))
                .to_underlying(),
            )) != TrackBits::TRACK_BIT_NONE;
            let t2 = TrackBits::from_underlying(kill_first_bit(
                (self.world.get_track_bits(tile2) & diagdir_reaches_tracks(exitdir))
                    .to_underlying(),
            )) != TrackBits::TRACK_BIT_NONE;
            if t1 && t2 {
                return self.penalty(|s| s.rail_doubleslip_penalty);
            }
        }
        0
    }
    /// `OneTileCost`: return one tile cost (base cost + level crossing penalty).
    #[inline]
    fn one_tile_cost(&self, tile: TileIndex, trackdir: Trackdir) -> i32 {
        let mut cost = 0_i32;
        /* set base cost */
        if is_diagonal_trackdir(trackdir) {
            cost = cost.wrapping_add(YAPF_TILE_LENGTH);
            if self.world.kind(tile) == TileType::MP_ROAD {
                /* Increase the cost for level crossings */
                if self.world.is_level_crossing(tile) {
                    cost = cost.wrapping_add(self.penalty(|s| s.rail_crossing_penalty));
                }
            }
        } else {
            /* non-diagonal trackdir */
            cost = YAPF_TILE_CORNER_LENGTH;
        }
        cost
    }
    /// `IsAnyStationTileReserved`: check for a reserved station platform.
    #[inline]
    fn is_any_station_tile_reserved(
        &self,
        mut tile: TileIndex,
        trackdir: Trackdir,
        mut skipped: i32,
    ) -> bool {
        let diff = self
            .world
            .dimensions
            .tile_offs_by_diag_dir(trackdir_to_exitdir(reverse_trackdir(trackdir)));
        while skipped >= 0 {
            if self.world.has_station_reservation(tile) {
                return true;
            }
            skipped -= 1;
            tile += diff;
        }
        false
    }
    /// `ReservationCost`: the cost for reserved tiles, including skipped ones.
    #[inline]
    fn reservation_cost(
        &self,
        n: &CYapfRailNode,
        tile: TileIndex,
        trackdir: Trackdir,
        skipped: i32,
    ) -> i32 {
        if usize::from(n.num_signals_passed) >= self.sig_look_ahead_costs.len() / 2 {
            return 0;
        }
        if !is_pbs_signal(n.last_signal_type) {
            return 0;
        }

        if self.world.is_rail_station_tile(tile)
            && self.is_any_station_tile_reserved(tile, trackdir, skipped)
        {
            return self
                .penalty(|s| s.rail_pbs_station_penalty)
                .wrapping_mul(skipped.wrapping_add(1));
        } else if track_overlaps_tracks(
            self.pbs.get_reserved_trackbits(tile),
            trackdir_to_track(trackdir),
        ) {
            let mut cost = self.penalty(|s| s.rail_pbs_cross_penalty);
            if !is_diagonal_trackdir(trackdir) {
                cost = cost.wrapping_mul(YAPF_TILE_CORNER_LENGTH) / YAPF_TILE_LENGTH;
            }
            return cost.wrapping_mul(skipped.wrapping_add(1));
        }
        0
    }
    /// `SignalCost`.
    #[allow(
        clippy::if_not_else,
        reason = "the original tests the green signal state first"
    )]
    fn signal_cost(&mut self, n: &mut CYapfRailNode, tile: TileIndex, trackdir: Trackdir) -> i32 {
        let mut cost = 0_i32;
        /* if there is one-way signal in the opposite direction, then it is not our way */
        if self.world.kind(tile) == TileType::MP_RAILWAY {
            let has_signal_against = self
                .world
                .has_signal_on_trackdir(tile, reverse_trackdir(trackdir));
            let has_signal_along = self.world.has_signal_on_trackdir(tile, trackdir);
            if has_signal_against
                && !has_signal_along
                && self
                    .world
                    .is_oneway_signal(tile, trackdir_to_track(trackdir))
            {
                /* one-way signal in opposite direction */
                let mut segment = self.segment(n.segment);
                segment.end_segment_reason.set(EndSegmentReason::DeadEnd);
                self.set_segment(n.segment, segment);
            } else {
                if has_signal_along {
                    let sig_state = self.world.get_signal_state_by_trackdir(tile, trackdir);
                    let sig_type = self
                        .world
                        .get_signal_type(tile, trackdir_to_track(trackdir));

                    n.last_signal_type = sig_type;

                    /* cache the look-ahead polynomial constant only if we didn't pass more signals than the look-ahead limit is */
                    let look_ahead_cost = self
                        .sig_look_ahead_costs
                        .get(usize::from(n.num_signals_passed))
                        .copied()
                        .unwrap_or(0);
                    if sig_state != SignalState::SIGNAL_STATE_RED {
                        /* green signal */
                        n.flags_u
                            .set(CYapfRailNodeFlags::LAST_SIGNAL_WAS_RED, false);
                        /* negative look-ahead red-signal penalties would cause problems later, so use them as positive penalties for green signal */
                        if look_ahead_cost < 0 {
                            /* add its negation to the cost */
                            cost = cost.wrapping_sub(look_ahead_cost);
                        }
                    } else {
                        /* we have a red signal in our direction
                         * was it first signal which is two-way? */
                        if !is_pbs_signal(sig_type)
                            && self.treat_first_red_two_way_signal_as_eol()
                            && n.flags_u.get(CYapfRailNodeFlags::CHOICE_SEEN)
                            && has_signal_against
                            && n.num_signals_passed == 0
                        {
                            /* yes, the first signal is two-way red signal => DEAD END. Prune this branch... */
                            self.prune_intermediate_node_branch(n);
                            let mut segment = self.segment(n.segment);
                            segment.end_segment_reason.set(EndSegmentReason::DeadEnd);
                            self.set_segment(n.segment, segment);
                            self.stopped_on_first_two_way_signal = true;
                            return -1;
                        }
                        n.last_red_signal_type = sig_type;
                        n.flags_u.set(CYapfRailNodeFlags::LAST_SIGNAL_WAS_RED, true);

                        /* look-ahead signal penalty */
                        if !is_pbs_signal(sig_type) && look_ahead_cost > 0 {
                            /* add the look ahead penalty only if it is positive */
                            cost = cost.wrapping_add(look_ahead_cost);
                        }

                        /* special signal penalties */
                        if n.num_signals_passed == 0 {
                            match sig_type {
                                SignalType::SIGTYPE_COMBO | SignalType::SIGTYPE_EXIT => {
                                    // first signal is red pre-signal-exit
                                    cost = cost.wrapping_add(
                                        self.penalty(|s| s.rail_firstred_exit_penalty),
                                    );
                                }
                                SignalType::SIGTYPE_BLOCK | SignalType::SIGTYPE_ENTRY => {
                                    cost = cost
                                        .wrapping_add(self.penalty(|s| s.rail_firstred_penalty));
                                }
                                _ => {}
                            }
                        }
                    }

                    n.num_signals_passed = n.num_signals_passed.wrapping_add(1);
                    let mut segment = self.segment(n.segment);
                    segment.last_signal_tile = tile;
                    segment.last_signal_td = trackdir;
                    self.set_segment(n.segment, segment);
                }

                if has_signal_against
                    && crate::rail_map::is_pbs_signal(
                        self.world
                            .get_signal_type(tile, trackdir_to_track(trackdir)),
                    )
                {
                    cost = cost.wrapping_add(
                        if u32::from(n.num_signals_passed)
                            < self.setting(|s| s.rail_look_ahead_max_signals)
                        {
                            self.penalty(|s| s.rail_pbs_signal_back_penalty)
                        } else {
                            0
                        },
                    );
                }
            }
        }
        cost
    }
    /// `PlatformLengthPenalty`.
    #[inline]
    fn platform_length_penalty(&self, platform_length: i32) -> i32 {
        let mut cost = 0_i32;
        native_assert!(self.world.assertions() => !self.v.record.is_null());
        let v = self.v.vehicle();
        native_assert!(self.world.assertions() => v.r#type() == crate::vehicle_type::VehicleType::VEH_TRAIN);
        let cached_total_length = v.gcache().cached_total_length();
        native_assert!(self.world.assertions() => cached_total_length != 0);
        let missing_platform_length = u32::from(cached_total_length)
            .div_ceil(TILE_SIZE)
            .cast_signed()
            .wrapping_sub(platform_length);
        if missing_platform_length < 0 {
            /* apply penalty for longer platform than needed */
            cost = cost.wrapping_add(
                self.penalty(|s| s.rail_longer_platform_penalty)
                    .wrapping_add(
                        self.penalty(|s| s.rail_longer_platform_per_tile_penalty)
                            .wrapping_mul(missing_platform_length.wrapping_neg()),
                    ),
            );
        } else if missing_platform_length > 0 {
            /* apply penalty for shorter platform than needed */
            cost = cost.wrapping_add(
                self.penalty(|s| s.rail_shorter_platform_penalty)
                    .wrapping_add(
                        self.penalty(|s| s.rail_shorter_platform_per_tile_penalty)
                            .wrapping_mul(missing_platform_length),
                    ),
            );
        }
        cost
    }
    /// `SetMaxCost`.
    fn set_max_cost(&mut self, max_cost: i32) {
        self.max_cost = max_cost;
    }
    /// `CanUseGlobalCache`.
    #[inline]
    fn can_use_global_cache(&self, n: &CYapfRailNode) -> bool {
        !self.disable_cache
            && n.parent.is_some_and(|parent| {
                usize::from(self.base.nodes.items[parent].num_signals_passed)
                    >= self.sig_look_ahead_costs.len()
            })
    }
    /// `ConnectNodeToCachedData`.
    #[inline]
    fn connect_node_to_cached_data(&mut self, n: &mut CYapfRailNode, ci: CachedDataRef) {
        n.segment = ci;
        let mut segment = self.segment(ci);
        if segment.cost < 0 {
            segment.last_tile = n.key.0.tile;
            segment.last_td = n.key.0.td;
            self.set_segment(ci, segment);
        }
    }
    /// The witnesses of a finished `FindPath`, whose result is
    /// `destination_found`.
    fn witness_search(&self, destination_found: bool) {
        if witness::enabled() {
            witness::hit(if self.disable_cache {
                witness::RAIL_UNCACHED
            } else {
                witness::RAIL_CACHED
            });
            witness::add(
                witness::RAIL_PARTIAL_PATHS,
                u64::from(!destination_found && self.base.best_intermediate_node.is_some()),
            );
            witness::add(witness::RAIL_BOUNDED_DEPOT, u64::from(self.max_cost != 0));
            witness::add(witness::RAIL_FOUND, u64::from(destination_found));
            witness::hit(if T::ALLOW_90DEG_TURNS {
                witness::RAIL_ALLOW90
            } else {
                witness::RAIL_FORBID90
            });
        }
    }
    /// `DisableCache`.
    fn disable_cache(&mut self, disable: bool) {
        self.disable_cache = disable;
    }

    // `CYapfDestinationRailBase` and the destination providers.

    /// `CYapfDestinationRailBase::SetDestination`.
    fn set_destination_base(&mut self, override_rail_type: bool) {
        self.compatible_railtypes = self.v.compatible_railtypes();
        if override_rail_type {
            self.compatible_railtypes =
                self.compatible_railtypes
                    .with(crate::rail::get_all_compatible_rail_types(
                        self.s,
                        self.v.railtypes(),
                    ));
        }
    }

    // The follow classes.

    // `CYapfRailBase`.

    /// `PruneIntermediateNodeBranch`: in some cases an intermediate node branch
    /// should be pruned. The most prominent case is when a red EOL signal is
    /// encountered, but there was a segment change (e.g. a rail type change)
    /// before that. If the branch would not be pruned, the rail type change
    /// location would remain the best intermediate node, and thus the vehicle
    /// would still go towards the red EOL signal. `n` is the node under
    /// evaluation, whose segment and parent its storage slot shares.
    fn prune_intermediate_node_branch(&mut self, n: &CYapfRailNode) {
        let mut intermediate_on_branch = false;
        // `n` is the new node, which is not yet in the open list: no
        // intermediate node can be it.
        let mut current = Some(*n);
        let mut current_index: Option<usize> = None;
        while let Some(node) = current {
            if self
                .segment(node.segment)
                .end_segment_reason
                .test(EndSegmentReason::ChoiceFollows)
            {
                break;
            }
            if current_index.is_some() && current_index == self.base.best_intermediate_node {
                intermediate_on_branch = true;
            }
            current_index = node.parent;
            current = node.parent.map(|p| self.base.nodes.items[p]);
        }
        if intermediate_on_branch {
            self.base.best_intermediate_node = current_index;
        }
    }

    // `CYapfReserveTrack`.

    /// `FindSafePositionProc`.
    fn find_safe_position_proc(&mut self, tile: TileIndex, td: Trackdir) -> bool {
        if self
            .pbs
            .is_safe_waiting_position(self.v, tile, td, true, !T::ALLOW_90DEG_TURNS)
        {
            self.res_dest_tile = tile;
            self.res_dest_td = td;
            return false; // Stop iterating segment
        }
        true
    }
    /// `ReserveRailStationPlatform`: reserve a railway platform. `tile`
    /// contains the failed tile on abort.
    fn reserve_rail_station_platform(&mut self, tile: &mut TileIndex, dir: DiagDirection) -> bool {
        let start = *tile;
        let diff = self.world.dimensions.tile_offs_by_diag_dir(dir);

        loop {
            if self.world.has_station_reservation(*tile) {
                return false;
            }
            self.world.set_rail_station_reservation(*tile, true);
            (self.s.mark_dirty)(tile.base());
            *tile = self.world.dimensions.tile_add(*tile, diff);
            if !(self.world.is_compatible_train_station_tile(*tile, start)
                && *tile != self.origin_tile)
            {
                break;
            }
        }

        let st = (self.pbs.0.station)(start.base());
        crate::newgrf_station::trigger_station_randomisation(
            st,
            start,
            StationRandomTrigger::PathReservation,
            CargoType::INVALID_CARGO,
        );
        crate::newgrf_station::trigger_station_animation(
            st,
            start,
            StationAnimationTrigger::PathReservation,
            CargoType::INVALID_CARGO,
        );

        true
    }
    /// `ReserveSingleTrack`: try to reserve a single track/platform.
    fn reserve_single_track(&mut self, mut tile: TileIndex, td: Trackdir) -> bool {
        let rev_td = reverse_trackdir(td);
        if self.world.is_rail_station_tile(tile) {
            if !self.reserve_rail_station_platform(&mut tile, trackdir_to_exitdir(rev_td)) {
                /* Platform could not be reserved, undo. */
                self.res_fail_tile = tile;
                self.res_fail_td = td;
            }
        } else {
            if !self
                .pbs
                .try_reserve_rail_track(tile, trackdir_to_track(td), true)
            {
                /* Tile couldn't be reserved, undo. */
                self.res_fail_tile = tile;
                self.res_fail_td = td;
                return false;
            }

            /* Green path signal opposing the path? Turn to red. */
            if (self.pbs.0.has_pbs)(tile.base(), rev_td.to_underlying())
                && self.world.get_signal_state_by_trackdir(tile, rev_td)
                    == SignalState::SIGNAL_STATE_GREEN
            {
                self.signals_set_to_red.push((tile, rev_td));
                self.set_signal_state_by_trackdir(tile, rev_td, SignalState::SIGNAL_STATE_RED);
                (self.s.mark_dirty)(tile.base());
                witness::hit(witness::RAIL_SIGNALS_RED);
            }

            if self.world.is_rail_waypoint_tile(tile) {
                let st = (self.pbs.0.station)(tile.base());
                crate::newgrf_station::trigger_station_randomisation(
                    st,
                    tile,
                    StationRandomTrigger::PathReservation,
                    CargoType::INVALID_CARGO,
                );
                crate::newgrf_station::trigger_station_animation(
                    st,
                    tile,
                    StationAnimationTrigger::PathReservation,
                    CargoType::INVALID_CARGO,
                );
            }
        }

        tile != self.res_dest_tile || td != self.res_dest_td
    }
    /// `UnreserveSingleTrack`: unreserve a single track/platform. Stops when
    /// the previous failure is reached.
    fn unreserve_single_track(&mut self, mut tile: TileIndex, td: Trackdir) -> bool {
        if self.world.is_rail_station_tile(tile) {
            let start = tile;
            let diff = self
                .world
                .dimensions
                .tile_offs_by_diag_dir(trackdir_to_exitdir(reverse_trackdir(td)));
            while (tile != self.res_fail_tile || td != self.res_fail_td)
                && self.world.is_compatible_train_station_tile(tile, start)
            {
                self.world.set_rail_station_reservation(tile, false);
                tile = self.world.dimensions.tile_add(tile, diff);
            }
        } else if tile != self.res_fail_tile || td != self.res_fail_td {
            self.pbs.unreserve_rail_track(tile, trackdir_to_track(td));
        }
        (tile != self.res_dest_tile || td != self.res_dest_td)
            && (tile != self.res_fail_tile || td != self.res_fail_td)
    }
    /// `SetSignalStateByTrackdir`.
    fn set_signal_state_by_trackdir(&self, tile: TileIndex, td: Trackdir, state: SignalState) {
        // SAFETY: The PBS table names the process-lifetime rail map table.
        let rail = unsafe { &*self.pbs.0.rail };
        (rail.set_signal_state)(tile.base(), td.to_underlying(), state.to_underlying());
    }
    /// `SetReservationTarget`: set the target to where the reservation should be extended.
    #[inline]
    fn set_reservation_target(&mut self, node: usize, tile: TileIndex, td: Trackdir) {
        self.res_dest_node = node;
        self.res_dest_tile = tile;
        self.res_dest_td = td;
    }
    /// `FindSafePositionOnNode`: check the node for a possible reservation target.
    #[inline]
    fn find_safe_position_on_node(&mut self, node: usize) {
        let parent = self.base.nodes.items[node].parent;
        native_assert!(self.world.assertions() => parent.is_some());

        /* We will never pass more than two signals, no need to check for a safe tile. */
        if parent.is_some_and(|p| self.base.nodes.items[p].num_signals_passed >= 2) {
            return;
        }

        if !self.iterate_tiles(node, Self::find_safe_position_proc) {
            self.res_dest_node = node;
        }
    }
    /// `TryReservePath`: try to reserve the path till the reservation target.
    fn try_reserve_path(
        &mut self,
        mut target: Option<&mut PBSTileInfo>,
        origin: TileIndex,
    ) -> bool {
        self.res_fail_tile = TileIndex::INVALID_TILE;
        self.origin_tile = origin;

        if let Some(target) = target.as_deref_mut() {
            target.tile = self.res_dest_tile;
            target.trackdir = self.res_dest_td;
            target.okay = false;
        }

        witness::hit(witness::RAIL_RESERVE_ATTEMPTS);
        /* Don't bother if the target is reserved. */
        if !self
            .pbs
            .is_waiting_position_free(self.v, self.res_dest_tile, self.res_dest_td, false)
        {
            witness::hit(witness::RAIL_TARGET_BUSY);
            return false;
        }

        self.signals_set_to_red.clear();
        let mut node = self.res_dest_node;
        while let Some(parent) = self.base.nodes.items[node].parent {
            self.iterate_tiles(node, Self::reserve_single_track);
            if self.res_fail_tile != TileIndex::INVALID_TILE {
                /* Reservation failed, undo. */
                let mut fail_node = self.res_dest_node;
                let stop_tile = self.res_fail_tile;
                loop {
                    /* If this is the node that failed, stop at the failed tile. */
                    self.res_fail_tile = if fail_node == node {
                        stop_tile
                    } else {
                        TileIndex::INVALID_TILE
                    };
                    self.iterate_tiles(fail_node, Self::unreserve_single_track);
                    if fail_node == node {
                        break;
                    }
                    let Some(next) = self.base.nodes.items[fail_node].parent else {
                        break;
                    };
                    fail_node = next;
                }

                /* Re-instate green path signals we turned to red. */
                for &(sig_tile, td) in &self.signals_set_to_red {
                    self.set_signal_state_by_trackdir(
                        sig_tile,
                        td,
                        SignalState::SIGNAL_STATE_GREEN,
                    );
                    witness::hit(witness::RAIL_SIGNALS_RESTORED);
                }

                witness::hit(witness::RAIL_ROLLBACK);
                return false;
            }
            node = parent;
        }

        if let Some(target) = target {
            target.okay = true;
        }

        if self.can_use_global_cache(&self.base.nodes.items[self.res_dest_node]) {
            yapf_notify_track_layout_change(TileIndex::INVALID_TILE, Track::INVALID_TRACK);
        }

        witness::hit(witness::RAIL_RESERVE_SUCCESS);
        true
    }
    /// `CYapfRailNode::IterateTiles`, with the reservation's member function.
    fn iterate_tiles(
        &mut self,
        node: usize,
        func: fn(&mut Self, TileIndex, Trackdir) -> bool,
    ) -> bool {
        let mut follower = CFollowTrackT::vehicle(
            TransportType::TRANSPORT_RAIL,
            Some(self.v.vehicle()),
            self.compatible_railtypes,
            T::ALLOW_90DEG_TURNS,
        );
        let n = self.base.nodes.items[node];
        let mut cur = n.key.0.tile;
        let mut cur_td = n.key.0.td;

        while cur != self.get_last_tile(&n) || cur_td != self.get_last_trackdir(&n) {
            if !func(self, cur, cur_td) {
                return false;
            }

            if !follower.follow(self.s, cur, cur_td) {
                break;
            }
            cur = follower.new_tile;
            native_assert!(self.world.assertions() => TrackdirBits::from_underlying(kill_first_bit_u16(
                    follower.new_td_bits.to_underlying(),
                )) == TrackdirBits::TRACKDIR_BIT_NONE);
            cur_td = find_first_trackdir(follower.new_td_bits);
        }

        func(self, cur, cur_td)
    }
}

impl<T: Types> Yapf for CYapfRailT<'_, T> {
    type Node = CYapfRailNode;
    type TrackFollower = CFollowTrackT;
    const NODE_LIMIT_WITNESS: Option<usize> = Some(witness::RAIL_LIMIT_STOPS);

    #[inline]
    fn base(&self) -> &CYapfBaseT<CYapfRailNode> {
        &self.base
    }
    #[inline]
    fn base_mut(&mut self) -> &mut CYapfBaseT<CYapfRailNode> {
        &mut self.base
    }
    /// `PfDetectDestination(Node &)`: called by YAPF to detect if node ends in
    /// the desired destination.
    #[inline]
    fn pf_detect_destination(&self, n: &CYapfRailNode) -> bool {
        T::PfDestination::pf_detect_destination_tile(
            self,
            self.get_last_tile(n),
            self.get_last_trackdir(n),
        )
    }
    /// `PfFollowNode`: called by YAPF to move from the given node to the next
    /// tile. For each reachable trackdir on the new tile creates new node,
    /// initializes it and adds it to the open list by calling `AddNewNode`.
    #[inline]
    fn pf_follow_node(&mut self, old_node: usize) {
        let old = self.base.nodes.items[old_node];
        if T::DO_TRACK_MASKING {
            // `CYapfFollowAnySafeTileRailT`.
            let mut follower = CFollowTrackT::vehicle(
                TransportType::TRANSPORT_RAIL,
                Some(self.v.vehicle()),
                self.compatible_railtypes,
                T::ALLOW_90DEG_TURNS,
            );
            if follower.follow(
                self.s,
                self.get_last_tile(&old),
                self.get_last_trackdir(&old),
            ) && follower.mask_reserved_tracks(self.pbs)
            {
                self.add_multiple_nodes(old_node, &follower);
            }
        } else {
            // `CYapfFollowRailT` and `CYapfFollowAnyDepotRailT`.
            let mut follower = CFollowTrackT::vehicle(
                TransportType::TRANSPORT_RAIL,
                Some(self.v.vehicle()),
                RailTypes::INVALID_RAILTYPES,
                T::ALLOW_90DEG_TURNS,
            );
            if follower.follow(
                self.s,
                self.get_last_tile(&old),
                self.get_last_trackdir(&old),
            ) {
                self.add_multiple_nodes(old_node, &follower);
            }
        }
    }
    /// `PfCalcCost`: called by YAPF to calculate the cost from the origin to
    /// the given node. Calculates only the cost of given node, adds it to the
    /// parent node cost and stores the result into `Node::cost` member.
    #[allow(
        clippy::too_many_lines,
        reason = "the original's PfCalcCost is one loop over the segment's tiles"
    )]
    fn pf_calc_cost(&mut self, n: &mut CYapfRailNode, follower: &CFollowTrackT) -> bool {
        native_assert!(self.world.assertions() => !n.flags_u.get(CYapfRailNodeFlags::TARGET_SEEN));
        native_assert!(self.world.assertions() => follower.new_tile == n.key.0.tile);
        native_assert!(self.world.assertions() => has_trackdir(follower.new_td_bits, n.key.0.td));

        /* Does the node have some parent node? */
        let has_parent = n.parent.is_some();

        /* Do we already have a cached segment? */
        let segment = n.segment;
        let is_cached_segment = self.segment(segment).cost >= 0;

        let parent_cost = n.parent.map_or(0, |p| self.base.nodes.items[p].cost);

        /* Each node cost contains 2 or 3 main components:
         *  1. Transition cost - cost of the move from previous node (tile):
         *    - curve cost (or zero for straight move)
         *  2. Tile cost:
         *    - base tile cost
         *      - YAPF_TILE_LENGTH for diagonal tiles
         *      - YAPF_TILE_CORNER_LENGTH for non-diagonal tiles
         *    - tile penalties
         *      - tile slope penalty (upward slopes)
         *      - red signal penalty
         *      - level crossing penalty
         *      - speed-limit penalty (bridges)
         *      - station platform penalty
         *      - penalty for reversing in the depot
         *      - etc.
         *  3. Extra cost (applies to the last node only)
         *    - last red signal penalty
         *    - penalty for too long or too short platform on the destination station
         */
        let mut transition_cost;
        let mut extra_cost = 0_i32;

        /* Segment: one or more tiles connected by contiguous tracks of the same type.
         * Each segment cost includes 'Tile cost' for all its tiles (including the first
         * and last), and the 'Transition cost' between its tiles. The first transition
         * cost of segment entry (move from the 'parent' node) is not included!
         */
        let mut segment_entry_cost = 0_i32;
        let mut segment_cost = 0_i32;

        let v = self.v.vehicle();

        /* start at n.key.tile / n.key.td and walk to the end of segment */
        let mut cur = TileInfo::new(&self.world, n.key.0.tile, n.key.0.td);

        /* the previous tile will be needed for transition cost calculations */
        let mut prev = match n.parent {
            None => TileInfo::invalid(),
            Some(p) => {
                let parent = self.base.nodes.items[p];
                TileInfo::new(
                    &self.world,
                    self.get_last_tile(&parent),
                    self.get_last_trackdir(&parent),
                )
            }
        };

        let mut end_segment_reason: EndSegmentReasons;

        let mut follower_local = CFollowTrackT::vehicle(
            TransportType::TRANSPORT_RAIL,
            Some(v),
            self.compatible_railtypes,
            T::ALLOW_90DEG_TURNS,
        );
        // `follower` points at the caller's follower until the first move.
        let mut follower_is_local = false;

        // `goto no_entry_cost`.
        let mut no_entry_cost = false;
        if !has_parent {
            /* We will jump to the middle of the cost calculator assuming that segment cache is not used. */
            native_assert!(self.world.assertions() => !is_cached_segment);
            /* Skip the first transition cost calculation. */
            no_entry_cost = true;
        }

        loop {
            if !no_entry_cost {
                /* Transition cost (cost of the move from previous tile) */
                transition_cost = self.curve_cost(prev.td, cur.td);
                transition_cost = transition_cost.wrapping_add(self.switch_cost(
                    prev.tile,
                    cur.tile,
                    trackdir_to_exitdir(prev.td),
                ));

                /* First transition cost counts against segment entry cost, other transitions
                 * inside segment will come to segment cost (and will be cached) */
                if segment_cost == 0 {
                    /* We just entered the loop. First transition cost goes to segment entry cost)*/
                    segment_entry_cost = transition_cost;

                    /* It is the right time now to look if we can reuse the cached segment cost. */
                    if is_cached_segment {
                        let cached = self.segment(segment);
                        /* Yes, we already know the segment cost. */
                        segment_cost = cached.cost;
                        /* We know also the reason why the segment ends. */
                        end_segment_reason = cached.end_segment_reason;
                        /* We will need also some information about the last signal (if it was red). */
                        if cached.last_signal_tile != TileIndex::INVALID_TILE {
                            native_assert!(self.world.assertions() => self.world.has_signal_on_trackdir(
                                cached.last_signal_tile,
                                cached.last_signal_td,
                            ));
                            let sig_state = self.world.get_signal_state_by_trackdir(
                                cached.last_signal_tile,
                                cached.last_signal_td,
                            );
                            let is_red = sig_state == SignalState::SIGNAL_STATE_RED;
                            n.flags_u
                                .set(CYapfRailNodeFlags::LAST_SIGNAL_WAS_RED, is_red);
                            if is_red {
                                n.last_red_signal_type = self.world.get_signal_type(
                                    cached.last_signal_tile,
                                    trackdir_to_track(cached.last_signal_td),
                                );
                            }
                        }
                        /* No further calculation needed. */
                        cur = TileInfo::new(
                            &self.world,
                            self.get_last_tile(n),
                            self.get_last_trackdir(n),
                        );
                        break;
                    }
                } else {
                    /* Other than first transition cost count as the regular segment cost. */
                    segment_cost = segment_cost.wrapping_add(transition_cost);
                }
            }

            // no_entry_cost: jump here at the beginning if the node has no parent (it is the first node)
            no_entry_cost = false;
            let (tiles_skipped, is_station) = if follower_is_local {
                (follower_local.tiles_skipped, follower_local.is_station)
            } else {
                (follower.tiles_skipped, follower.is_station)
            };

            /* All other tile costs will be calculated here. */
            segment_cost = segment_cost.wrapping_add(self.one_tile_cost(cur.tile, cur.td));

            /* If we skipped some tunnel/bridge/station tiles, add their base cost */
            segment_cost = segment_cost.wrapping_add(YAPF_TILE_LENGTH.wrapping_mul(tiles_skipped));

            /* Slope cost. */
            segment_cost = segment_cost.wrapping_add(self.slope_cost(cur.tile, cur.td));

            /* Signal cost (routine can modify segment data). */
            segment_cost = segment_cost.wrapping_add(self.signal_cost(n, cur.tile, cur.td));

            /* Reserved tiles. */
            segment_cost = segment_cost.wrapping_add(self.reservation_cost(
                n,
                cur.tile,
                cur.td,
                tiles_skipped,
            ));

            end_segment_reason = self.segment(segment).end_segment_reason;

            /* Tests for 'potential target' reasons to close the segment. */
            if cur.tile == prev.tile {
                /* Penalty for reversing in a depot. */
                native_assert!(self.world.assertions() => self.world.is_rail_depot(cur.tile));
                segment_cost =
                    segment_cost.wrapping_add(self.penalty(|s| s.rail_depot_reverse_penalty));
            } else if self.world.is_rail_depot_tile(cur.tile) {
                /* We will end in this pass (depot is possible target) */
                end_segment_reason.set(EndSegmentReason::Depot);
            } else if cur.tile_type == TileType::MP_STATION && self.world.is_rail_waypoint(cur.tile)
            {
                let order = v.current_order();
                if order.get_type() == OrderType::OT_GOTO_WAYPOINT
                    && self.world.get_station_index(cur.tile)
                        == order.get_destination().to_station_id()
                    && !(self.s.waypoint_is_single_tile)(
                        order.get_destination().to_station_id().base(),
                    )
                {
                    /* This waypoint is our destination; maybe this isn't an unreserved
                     * one, so check that and if so see that as the last signal being
                     * red. This way waypoints near stations should work better. */
                    let mut ft = CFollowTrackT::vehicle(
                        TransportType::TRANSPORT_RAIL,
                        Some(self.v.vehicle()),
                        RailTypes::INVALID_RAILTYPES,
                        true,
                    );
                    let mut t = cur.tile;
                    let mut td = cur.td;
                    /* Arbitrary maximum tiles to follow to avoid infinite loops. */
                    let mut max_tiles = 20_u32;
                    while ft.follow(self.s, t, td) {
                        native_assert!(self.world.assertions() => t != ft.new_tile);
                        t = ft.new_tile;
                        max_tiles = max_tiles.wrapping_sub(1);
                        if t == cur.tile || max_tiles == 0 {
                            /* We looped back on ourself or found another loop, bail out. */
                            td = Trackdir::INVALID_TRACKDIR;
                            break;
                        }
                        if TrackdirBits::from_underlying(kill_first_bit_u16(
                            ft.new_td_bits.to_underlying(),
                        )) != TrackdirBits::TRACKDIR_BIT_NONE
                        {
                            /* We encountered a junction; it's going to be too complex to
                             * handle this perfectly, so just bail out. There is no simple
                             * free path, so try the other possibilities. */
                            td = Trackdir::INVALID_TRACKDIR;
                            break;
                        }
                        td = remove_first_trackdir(&mut ft.new_td_bits);
                        /* If this is a safe waiting position we're done searching for it */
                        if self.pbs.is_safe_waiting_position(
                            self.v,
                            t,
                            td,
                            true,
                            self.s.settings().forbid_90_deg(),
                        ) {
                            break;
                        }
                    }

                    /* In the case this platform is (possibly) occupied we add penalty so the
                     * other platforms of this waypoint are evaluated as well, i.e. we assume
                     * that there is a red signal in the waypoint when it's occupied. */
                    if td == Trackdir::INVALID_TRACKDIR
                        || !self.pbs.is_safe_waiting_position(
                            self.v,
                            t,
                            td,
                            true,
                            self.s.settings().forbid_90_deg(),
                        )
                        || !self.pbs.is_waiting_position_free(
                            self.v,
                            t,
                            td,
                            self.s.settings().forbid_90_deg(),
                        )
                    {
                        extra_cost =
                            extra_cost.wrapping_add(self.penalty(|s| s.rail_lastred_penalty));
                    }
                }
                /* Waypoint is also a good reason to finish. */
                end_segment_reason.set(EndSegmentReason::Waypoint);
            } else if is_station {
                /* Station penalties. */
                let platform_length = tiles_skipped.cast_unsigned().wrapping_add(1);
                /* We don't know yet if the station is our target or not. Act like
                 * if it is pass-through station (not our destination). */
                segment_cost = segment_cost.wrapping_add(
                    self.setting(|s| s.rail_station_penalty)
                        .wrapping_mul(platform_length)
                        .cast_signed(),
                );
                /* We will end in this pass (station is possible target) */
                end_segment_reason.set(EndSegmentReason::Station);
            } else if T::DO_TRACK_MASKING && cur.tile_type == TileType::MP_RAILWAY {
                /* Searching for a safe tile? */
                if self.world.has_signal_on_trackdir(cur.tile, cur.td)
                    && !crate::rail_map::is_pbs_signal(
                        self.world
                            .get_signal_type(cur.tile, trackdir_to_track(cur.td)),
                    )
                {
                    end_segment_reason.set(EndSegmentReason::SafeTile);
                }
            }

            /* Apply min/max speed penalties only when inside the look-ahead radius. Otherwise
             * it would cause desync in MP. */
            if usize::from(n.num_signals_passed) < self.sig_look_ahead_costs.len() {
                let mut min_speed = 0_i32;
                let speed_follower = if follower_is_local {
                    &follower_local
                } else {
                    follower
                };
                let max_speed = get_speed_limit(
                    self.s,
                    speed_follower.mode,
                    speed_follower.veh,
                    speed_follower.old_tile,
                    Some(&mut min_speed),
                );
                let max_veh_speed = v
                    .get_display_max_speed()
                    .min(i32::from(v.current_order().max_speed()));
                if max_speed < max_veh_speed {
                    extra_cost = extra_cost.wrapping_add(
                        YAPF_TILE_LENGTH
                            .wrapping_mul(max_veh_speed.wrapping_sub(max_speed))
                            .wrapping_mul(4_i32.wrapping_add(tiles_skipped))
                            / max_veh_speed,
                    );
                }
                if min_speed > max_veh_speed {
                    extra_cost = extra_cost.wrapping_add(
                        YAPF_TILE_LENGTH.wrapping_mul(min_speed.wrapping_sub(max_veh_speed)),
                    );
                }
            }

            /* Finish if we already exceeded the maximum path cost (i.e. when
             * searching for the nearest depot). */
            if self.max_cost > 0
                && parent_cost
                    .wrapping_add(segment_entry_cost)
                    .wrapping_add(segment_cost)
                    > self.max_cost
            {
                end_segment_reason.set(EndSegmentReason::PathTooLong);
            }

            /* Move to the next tile/trackdir. */
            follower_is_local = true;
            follower_local = CFollowTrackT::vehicle(
                TransportType::TRANSPORT_RAIL,
                Some(v),
                self.compatible_railtypes,
                T::ALLOW_90DEG_TURNS,
            );

            if !follower_local.follow(self.s, cur.tile, cur.td) {
                native_assert!(self.world.assertions() => follower_local.err != ErrorCode::EC_NONE);
                /* Can't move to the next tile (EOL?). */
                if follower_local.err == ErrorCode::EC_RAIL_ROAD_TYPE {
                    end_segment_reason.set(EndSegmentReason::RailType);
                } else {
                    end_segment_reason.set(EndSegmentReason::DeadEnd);
                }

                if T::DO_TRACK_MASKING
                    && !(self.pbs.0.blocking)(cur.tile.base(), cur.td.to_underlying())
                {
                    end_segment_reason.set(EndSegmentReason::SafeTile);
                }
                break;
            }

            /* Check if the next tile is not a choice. */
            if TrackdirBits::from_underlying(kill_first_bit_u16(
                follower_local.new_td_bits.to_underlying(),
            )) != TrackdirBits::TRACKDIR_BIT_NONE
            {
                /* More than one segment will follow. Close this one. */
                end_segment_reason.set(EndSegmentReason::ChoiceFollows);
                break;
            }

            /* Gather the next tile/trackdir/tile_type/rail_type. */
            let next = TileInfo::new(
                &self.world,
                follower_local.new_tile,
                Trackdir::from_underlying(find_first_bit(u64::from(
                    follower_local.new_td_bits.to_underlying(),
                ))),
            );

            if T::DO_TRACK_MASKING && self.world.kind(next.tile) == TileType::MP_RAILWAY {
                if self.world.has_signal_on_trackdir(next.tile, next.td)
                    && crate::rail_map::is_pbs_signal(
                        self.world
                            .get_signal_type(next.tile, trackdir_to_track(next.td)),
                    )
                {
                    /* Possible safe tile. */
                    end_segment_reason.set(EndSegmentReason::SafeTile);
                } else if self
                    .world
                    .has_signal_on_trackdir(next.tile, reverse_trackdir(next.td))
                    && self
                        .world
                        .get_signal_type(next.tile, trackdir_to_track(next.td))
                        == SignalType::SIGTYPE_PBS_ONEWAY
                {
                    /* Possible safe tile, but not so good as it's the back of a signal... */
                    end_segment_reason.set_all(EndSegmentReasons::of(&[
                        EndSegmentReason::SafeTile,
                        EndSegmentReason::DeadEnd,
                    ]));
                    extra_cost =
                        extra_cost.wrapping_add(self.penalty(|s| s.rail_lastred_exit_penalty));
                }
            }

            /* Check the next tile for the rail type. */
            if next.rail_type != cur.rail_type {
                /* Segment must consist from the same rail_type tiles. */
                end_segment_reason.set(EndSegmentReason::RailType);
                break;
            }

            /* Avoid infinite looping. */
            if next.tile == n.key.0.tile && next.td == n.key.0.td {
                end_segment_reason.set(EndSegmentReason::InfiniteLoop);
                break;
            }

            if segment_cost > MAX_SEGMENT_COST {
                /* Potentially in the infinite loop (or only very long segment?). We should
                 * not force it to finish prematurely unless we are on a regular tile. */
                if self.world.kind(follower_local.new_tile) == TileType::MP_RAILWAY {
                    end_segment_reason.set(EndSegmentReason::SegmentTooLong);
                    break;
                }
            }

            /* Any other reason bit set? */
            if end_segment_reason.any() {
                break;
            }

            /* For the next loop set new prev and cur tile info. */
            prev = cur;
            cur = next;
        }

        /* Don't consider path any further it if exceeded max_cost. */
        if end_segment_reason.test(EndSegmentReason::PathTooLong) {
            return false;
        }

        let mut target_seen = false;
        if end_segment_reason.any_of(ESRF_POSSIBLE_TARGET) {
            /* Depot, station or waypoint. */
            if T::PfDestination::pf_detect_destination_tile(self, cur.tile, cur.td) {
                /* Destination found. */
                target_seen = true;
            }
        }

        /* Update the segment if needed. */
        if !is_cached_segment {
            /* Write back the segment information so it can be reused the next time. */
            let mut written = self.segment(segment);
            written.cost = segment_cost;
            written.end_segment_reason = end_segment_reason & ESRF_CACHED_MASK;
            self.set_segment(segment, written);
            /* Save end of segment back to the node. */
            self.set_last_tile_trackdir(n, cur.tile, cur.td);
        }

        /* Do we have an excuse why not to continue pathfinding in this direction? */
        if !target_seen && end_segment_reason.any_of(ESRF_ABORT_PF_MASK) {
            /* Reason to not continue. Stop this PF branch. */
            return false;
        }

        /* Special costs for the case we have reached our target. */
        if target_seen {
            n.flags_u.set(CYapfRailNodeFlags::TARGET_SEEN, true);
            /* Last-red and last-red-exit penalties. */
            if n.flags_u.get(CYapfRailNodeFlags::LAST_SIGNAL_WAS_RED) {
                if n.last_red_signal_type == SignalType::SIGTYPE_EXIT {
                    /* last signal was red pre-signal-exit */
                    extra_cost =
                        extra_cost.wrapping_add(self.penalty(|s| s.rail_lastred_exit_penalty));
                } else if !is_pbs_signal(n.last_red_signal_type) {
                    /* Last signal was red, but not exit or path signal. */
                    extra_cost = extra_cost.wrapping_add(self.penalty(|s| s.rail_lastred_penalty));
                }
            }

            /* Station platform-length penalty. */
            if end_segment_reason.test(EndSegmentReason::Station) {
                let last_tile = self.get_last_tile(n);
                let st = crate::base_station_base::get_by_tile(self.s, last_tile);
                native_assert!(self.world.assertions() => !st.is_null());
                let platform_length = crate::station::base_station_get_platform_length(
                    &self.world,
                    st,
                    last_tile,
                    reverse_diag_dir(trackdir_to_exitdir(self.get_last_trackdir(n))),
                );
                /* Reduce the extra cost caused by passing-station penalty (each station receives it in the segment cost). */
                extra_cost = extra_cost.wrapping_sub(
                    self.setting(|s| s.rail_station_penalty)
                        .wrapping_mul(platform_length)
                        .cast_signed(),
                );
                /* Add penalty for the inappropriate platform length. */
                extra_cost = extra_cost
                    .wrapping_add(self.platform_length_penalty(platform_length.cast_signed()));
            }
        }

        /* total node cost */
        n.cost = parent_cost
            .wrapping_add(segment_entry_cost)
            .wrapping_add(segment_cost)
            .wrapping_add(extra_cost);

        true
    }
    /// `PfCalcEstimate`, the destination's.
    #[inline]
    fn pf_calc_estimate(&self, n: &mut CYapfRailNode) -> bool {
        T::PfDestination::pf_calc_estimate(self, n)
    }
    /// `PfNodeCacheFetch`: called by YAPF to attach cached or local segment
    /// cost data to the given node. Returns true if globally cached data were
    /// used or false if local data was used.
    #[inline]
    fn pf_node_cache_fetch(&mut self, n: &mut CYapfRailNode) -> bool {
        let key = CYapfRailSegmentKey::new(n.key);

        if !self.can_use_global_cache(n) {
            let item = self.local_cache.len();
            self.local_cache.push(CYapfRailSegment::new(key));
            self.connect_node_to_cached_data(
                n,
                CachedDataRef {
                    global: false,
                    index: index_u32(item),
                },
            );
            return false;
        }

        let mut found = false;
        // SAFETY: Serialized under the game-state mutex; the borrow ends here.
        let item = unsafe {
            (*GLOBAL_CACHES.get())[T::GLOBAL_CACHE]
                .c
                .get(key, &mut found)
        };
        self.connect_node_to_cached_data(
            n,
            CachedDataRef {
                global: true,
                index: index_u32(item),
            },
        );
        found
    }
    /// `TransportTypeChar`.
    #[inline]
    fn transport_type_char(&self) -> char {
        't'
    }
    fn unit_number(&self) -> u16 {
        self.v
            .vehicle()
            .unitnumber(crate::movement::table(self.s).vehicle().newgrf())
    }
}

/// A cache index as the 32-bit word segment references carry; storage never
/// holds 2^32 items.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the original's deque positions; a search never stores 2^32 items"
)]
fn index_u32(index: usize) -> u32 {
    index as u32
}

/// `stGetGlobalCache`: delete the cache sometimes...
fn st_get_global_cache<T: Types>() {
    // SAFETY: Serialized under the game-state mutex; the borrows end here.
    unsafe {
        let counter = *S_RAIL_CHANGE_COUNTER.get();
        let cache = &mut (*GLOBAL_CACHES.get())[T::GLOBAL_CACHE];
        if cache.last_rail_change_counter != counter {
            cache.last_rail_change_counter = counter;
            cache.c.flush();
            witness::hit(witness::RAIL_CACHE_FLUSHES);
        }
    }
}

/// `DumpState`: both searches' `DumpBase`, whose texts the native service
/// writes into `yapf1.txt` and `yapf2.txt`.
fn dump_state<T: Types>(pf1: &CYapfRailT<'_, T>, pf2: &CYapfRailT<'_, T>) {
    let mut dmp1 = DumpTarget::new(pf1.world.dimensions);
    let mut dmp2 = DumpTarget::new(pf2.world.dimensions);
    pf1.base.dump_base(&mut dmp1, &|r| pf1.segment(r));
    pf2.base.dump_base(&mut dmp2, &|r| pf2.segment(r));
    // SAFETY: Both texts live for the synchronous call, which retains neither.
    unsafe {
        (pf1.s.yapf_rail_dump_state)(
            ByteSpan::of(dmp1.out.as_bytes()),
            ByteSpan::of(dmp2.out.as_bytes()),
        );
    }
}

/// The `_debug_desync_level >= 2` double run of the `st*` functions.
fn desync_level() -> i32 {
    crate::debug::level(|d| d.desync)
}

/// `"T"` or `"F"`.
fn tf(value: bool) -> &'static str {
    if value { "T" } else { "F" }
}

// `CYapfFollowRailT`.
impl<'a, T: Types<PfDestination = CYapfDestinationTileOrStationRailT>> CYapfRailT<'a, T> {
    /// `stChooseRailTrack`. `ChooseRailTrack` ignores its tile, entry direction
    /// and tracks, so neither function takes them.
    fn st_choose_rail_track(
        s: &'a Services,
        v: crate::train::Handle,
        path_found: &mut bool,
        reserve_track: bool,
        target: Option<&mut PBSTileInfo>,
        dest: Option<&mut TileIndex>,
    ) -> Trackdir {
        /* create pathfinder instance */
        let mut pf1 = Self::new(s, v);
        let result1;

        if desync_level() < 2 {
            result1 = pf1.choose_rail_track(path_found, reserve_track, target, dest);
        } else {
            result1 = pf1.choose_rail_track(path_found, false, None, None);
            let mut pf2 = Self::new(s, v);
            pf2.disable_cache(true);
            let result2 = pf2.choose_rail_track(path_found, reserve_track, target, dest);
            if result1 != result2 {
                debug!(
                    desync,
                    2,
                    "warning: ChooseRailTrack cache mismatch: {} vs {}",
                    result1.to_underlying(),
                    result2.to_underlying()
                );
                dump_state(&pf1, &pf2);
            }
        }

        result1
    }
    /// `ChooseRailTrack`.
    fn choose_rail_track(
        &mut self,
        path_found: &mut bool,
        reserve_track: bool,
        mut target: Option<&mut PBSTileInfo>,
        dest: Option<&mut TileIndex>,
    ) -> Trackdir {
        if let Some(target) = target.as_deref_mut() {
            target.tile = TileIndex::INVALID_TILE;
        }
        let mut dest = dest;
        if let Some(dest) = dest.as_deref_mut() {
            *dest = TileIndex::INVALID_TILE;
        }

        /* set origin and destination nodes */
        let origin = self
            .pbs
            .follow_train_reservation(self.v, None::<&mut crate::train::Handle>);
        set_origin_two_way(
            self,
            origin.tile,
            origin.trackdir,
            TileIndex::INVALID_TILE,
            Trackdir::INVALID_TRACKDIR,
            1,
        );
        self.set_treat_first_red_two_way_signal_as_eol(true);
        CYapfDestinationTileOrStationRailT::set_destination(self, false);

        /* find the best path */
        *path_found = self.find_path();
        self.witness_search(*path_found);
        witness::hit(witness::RAIL_CHOOSE);

        /* if path not found - return INVALID_TRACKDIR */
        let mut next_trackdir = Trackdir::INVALID_TRACKDIR;
        if let Some(best) = self.get_best_node() {
            /* reserve till end of path */
            let best_node = self.base.nodes.items[best];
            self.set_reservation_target(
                best,
                self.get_last_tile(&best_node),
                self.get_last_trackdir(&best_node),
            );

            /* path was found or at least suggested
             * walk through the path back to the origin */
            let mut node = best;
            let mut prev = None;
            while let Some(parent) = self.base.nodes.items[node].parent {
                let child = node;
                prev = Some(child);
                node = parent;

                self.find_safe_position_on_node(child);
            }

            /* If the best PF node has no parent, then there is no (valid) best next trackdir to return.
             * This occurs when the PF is called while the train is already at its destination. */
            let Some(prev) = prev else {
                return Trackdir::INVALID_TRACKDIR;
            };

            /* return trackdir from the best origin node (one of start nodes) */
            next_trackdir = self.base.nodes.items[prev].key.0.td;

            if reserve_track && *path_found {
                if let Some(dest) = dest {
                    *dest = self.get_last_tile(&best_node);
                }
                let origin_node = self.base.nodes.items[node];
                self.try_reserve_path(target, self.get_last_tile(&origin_node));
            }
        }

        /* Treat the path as found if stopped on the first two way signal(s). */
        *path_found |= self.stopped_on_first_two_way_signal;
        next_trackdir
    }
    /// `stCheckReverseTrain`.
    fn st_check_reverse_train(
        s: &'a Services,
        v: crate::train::Handle,
        t1: TileIndex,
        td1: Trackdir,
        t2: TileIndex,
        td2: Trackdir,
        reverse_penalty: i32,
    ) -> bool {
        let mut pf1 = Self::new(s, v);
        let result1 = pf1.check_reverse_train(t1, td1, t2, td2, reverse_penalty);

        if desync_level() >= 2 {
            let mut pf2 = Self::new(s, v);
            pf2.disable_cache(true);
            let result2 = pf2.check_reverse_train(t1, td1, t2, td2, reverse_penalty);
            if result1 != result2 {
                debug!(
                    desync,
                    2,
                    "warning: CheckReverseTrain cache mismatch: {} vs {}",
                    tf(result1),
                    tf(result2)
                );
                dump_state(&pf1, &pf2);
            }
        }

        result1
    }
    /// `CheckReverseTrain`.
    fn check_reverse_train(
        &mut self,
        t1: TileIndex,
        td1: Trackdir,
        t2: TileIndex,
        td2: Trackdir,
        reverse_penalty: i32,
    ) -> bool {
        /* create pathfinder instance
         * set origin and destination nodes */
        set_origin_two_way(self, t1, td1, t2, td2, reverse_penalty);
        self.set_treat_first_red_two_way_signal_as_eol(false);
        CYapfDestinationTileOrStationRailT::set_destination(self, false);

        /* find the best path */
        let found = self.find_path();
        self.witness_search(found);
        witness::hit(witness::RAIL_REVERSE);
        if !found {
            return false;
        }

        /* path was found
         * walk through the path back to the origin */
        let Some(mut node) = self.get_best_node() else {
            return false;
        };
        while let Some(parent) = self.base.nodes.items[node].parent {
            node = parent;
        }

        /* check if it was reversed origin */
        self.base.nodes.items[node].cost != 0
    }
}

/// The two origins `FindNearestDepotTwoWay` hands to `SetOrigin`: the front of
/// the train and its reversed back. An argument struct, not an original type.
#[derive(Clone, Copy)]
struct TwoWayOrigin {
    /// `t1`: the tile of the forward origin.
    t1: TileIndex,
    /// `td1`: the trackdir of the forward origin.
    td1: Trackdir,
    /// `t2`: the tile of the reversed origin.
    t2: TileIndex,
    /// `td2`: the trackdir of the reversed origin.
    td2: Trackdir,
}

// `CYapfFollowAnyDepotRailT`.
impl<'a, T: Types<PfDestination = CYapfDestinationAnyDepotRailT>> CYapfRailT<'a, T> {
    /// `stFindNearestDepotTwoWay`.
    fn st_find_nearest_depot_two_way(
        s: &'a Services,
        v: crate::train::Handle,
        origin: TwoWayOrigin,
        max_penalty: i32,
        reverse_penalty: i32,
    ) -> FindDepotData {
        let mut pf1 = Self::new(s, v);
        /*
         * With caching enabled it simply cannot get a reliable result when you
         * have limited the distance a train may travel. This means that the
         * cached result does not match uncached result in all cases and that
         * causes desyncs. So disable caching when finding for a depot that is
         * nearby. This only happens with automatic servicing of vehicles,
         * so it will only impact performance when you do not manually set
         * depot orders and you do not disable automatic servicing.
         */
        if max_penalty != 0 {
            pf1.disable_cache(true);
        }
        let result1 = pf1.find_nearest_depot_two_way(origin, max_penalty, reverse_penalty);

        if desync_level() >= 2 {
            let mut pf2 = Self::new(s, v);
            pf2.disable_cache(true);
            let result2 = pf2.find_nearest_depot_two_way(origin, max_penalty, reverse_penalty);
            if result1.tile != result2.tile || (result1.reverse != result2.reverse) {
                debug!(
                    desync,
                    2,
                    "warning: FindNearestDepotTwoWay cache mismatch: {} vs {}",
                    tf(result1.tile != TileIndex::INVALID_TILE),
                    tf(result2.tile != TileIndex::INVALID_TILE)
                );
                dump_state(&pf1, &pf2);
            }
        }

        result1
    }
    /// `FindNearestDepotTwoWay`.
    fn find_nearest_depot_two_way(
        &mut self,
        origin: TwoWayOrigin,
        max_penalty: i32,
        reverse_penalty: i32,
    ) -> FindDepotData {
        let TwoWayOrigin { t1, td1, t2, td2 } = origin;
        /* set origin and destination nodes */
        set_origin_two_way(self, t1, td1, t2, td2, reverse_penalty);
        self.set_treat_first_red_two_way_signal_as_eol(true);
        CYapfDestinationAnyDepotRailT::set_destination(self, false);
        self.set_max_cost(max_penalty);

        /* find the best path */
        let found = self.find_path();
        self.witness_search(found);
        witness::hit(witness::RAIL_DEPOT);
        if !found {
            return FindDepotData::default();
        }

        /* Some path found. */
        let Some(n) = self.get_best_node() else {
            return FindDepotData::default();
        };

        /* walk through the path back to the origin */
        let mut node = n;
        while let Some(parent) = self.base.nodes.items[node].parent {
            node = parent;
        }

        /* if the origin node is our front vehicle tile/Trackdir then we didn't reverse
         * but we can also look at the cost (== 0 -> not reversed, == reverse_penalty -> reversed) */
        let best = self.base.nodes.items[n];
        FindDepotData::new(
            self.get_last_tile(&best),
            best.cost.cast_unsigned(),
            self.base.nodes.items[node].cost != 0,
        )
    }
}

// `CYapfFollowAnySafeTileRailT`.
impl<'a, T: Types<PfDestination = CYapfDestinationAnySafeTileRailT>> CYapfRailT<'a, T> {
    /// `stFindNearestSafeTile`.
    fn st_find_nearest_safe_tile(
        s: &'a Services,
        v: crate::train::Handle,
        t1: TileIndex,
        td: Trackdir,
        override_railtype: bool,
    ) -> bool {
        /* Create pathfinder instance */
        let mut pf1 = Self::new(s, v);
        let result1;
        if desync_level() < 2 {
            result1 = pf1.find_nearest_safe_tile(t1, td, override_railtype, false);
        } else {
            let result2 = pf1.find_nearest_safe_tile(t1, td, override_railtype, true);
            let mut pf2 = Self::new(s, v);
            pf2.disable_cache(true);
            result1 = pf2.find_nearest_safe_tile(t1, td, override_railtype, false);
            if result1 != result2 {
                debug!(
                    desync,
                    2,
                    "warning: FindSafeTile cache mismatch: {} vs {}",
                    tf(result2),
                    tf(result1)
                );
                dump_state(&pf1, &pf2);
            }
        }

        result1
    }
    /// `FindNearestSafeTile`.
    fn find_nearest_safe_tile(
        &mut self,
        t1: TileIndex,
        td: Trackdir,
        override_railtype: bool,
        dont_reserve: bool,
    ) -> bool {
        /* Set origin and destination. */
        set_origin_two_way(
            self,
            t1,
            td,
            TileIndex::INVALID_TILE,
            Trackdir::INVALID_TRACKDIR,
            0,
        );
        self.set_treat_first_red_two_way_signal_as_eol(true);
        CYapfDestinationAnySafeTileRailT::set_destination(self, override_railtype);

        let found = self.find_path();
        self.witness_search(found);
        witness::hit(witness::RAIL_SAFE);
        if !found {
            return false;
        }

        /* Found a destination, set as reservation target. */
        let Some(mut node) = self.get_best_node() else {
            return false;
        };
        let best = self.base.nodes.items[node];
        self.set_reservation_target(
            node,
            self.get_last_tile(&best),
            self.get_last_trackdir(&best),
        );

        /* Walk through the path back to the origin. */
        while let Some(parent) = self.base.nodes.items[node].parent {
            let prev = node;
            node = parent;

            self.find_safe_position_on_node(prev);
        }

        let origin = self.base.nodes.items[node];
        dont_reserve || self.try_reserve_path(None, self.get_last_tile(&origin))
    }
}

/// `YapfTrainChooseTrack`'s parameters after the train, in the original's order, without
/// `tile` and `enterdir`, which the original does not read.
pub(crate) struct ChooseTrackArgs<'a> {
    /// Available tracks on the tile.
    pub(crate) tracks: TrackBits,
    /// Set to true if the pathfinder found a path.
    pub(crate) path_found: &'a mut bool,
    /// Whether to reserve the path the pathfinder finds.
    pub(crate) reserve_track: bool,
    /// The end of the reserved path, written where the original writes it.
    pub(crate) target: Option<&'a mut PBSTileInfo>,
    /// The final destination tile, written where the original writes it.
    pub(crate) dest: Option<&'a mut TileIndex>,
}

/// `YapfTrainChooseTrack`: finds the best path for given train using YAPF.
pub(crate) fn yapf_train_choose_track(
    s: &Services,
    v: crate::train::Handle,
    args: ChooseTrackArgs<'_>,
) -> Track {
    let ChooseTrackArgs {
        tracks,
        path_found,
        reserve_track,
        target,
        dest,
    } = args;
    let td_ret = if s.settings().forbid_90_deg() {
        CYapfRailT::<CYapfRailNo90>::st_choose_rail_track(
            s,
            v,
            path_found,
            reserve_track,
            target,
            dest,
        )
    } else {
        CYapfRailT::<CYapfRail>::st_choose_rail_track(s, v, path_found, reserve_track, target, dest)
    };

    if td_ret == Trackdir::INVALID_TRACKDIR {
        crate::track_func::find_first_track(tracks)
    } else {
        trackdir_to_track(td_ret)
    }
}

/// `YapfTrainCheckReverse`: returns true if it is better to reverse the train
/// before leaving station.
pub(crate) fn yapf_train_check_reverse(s: &Services, v: crate::train::Handle) -> bool {
    let pbs = Pbs::acquire(s);
    // SAFETY: The PBS table names the process-lifetime train table.
    let leaves = unsafe { &*pbs.0.train };
    let map = s.map();
    let last_veh = v.last();

    /* get trackdirs of both ends */
    let td = crate::train::get_vehicle_trackdir(leaves, s, v);
    let td_rev = reverse_trackdir(crate::train::get_vehicle_trackdir(leaves, s, last_veh));

    /* tiles where front and back are */
    let mut tile = v.vehicle().tile();
    let mut tile_rev = last_veh.vehicle().tile();

    let mut reverse_penalty = 0_i32;

    if v.track() == TrackBits::TRACK_BIT_WORMHOLE {
        /* front in tunnel / on bridge */
        let dir_into_wormhole = World::new(s).get_tunnel_bridge_direction(tile);

        if trackdir_to_exitdir(td) == dir_into_wormhole {
            tile = World::new(s).get_other_tunnel_bridge_end(tile);
        }
        /* Now 'tile' is the tunnel entry/bridge ramp the train will reach when driving forward */

        /* Current position of the train in the wormhole */
        let cur_tile = virt_tile(map, v);

        /* Add distance to drive in the wormhole as penalty for the forward path, i.e. bonus for the reverse path
         * Note: Negative penalties are ok for the start tile. */
        reverse_penalty = reverse_penalty.wrapping_sub(
            map.distance_manhattan(cur_tile, tile)
                .wrapping_mul(YAPF_TILE_LENGTH.cast_unsigned())
                .cast_signed(),
        );
    }

    if last_veh.track() == TrackBits::TRACK_BIT_WORMHOLE {
        /* back in tunnel / on bridge */
        let dir_into_wormhole = World::new(s).get_tunnel_bridge_direction(tile_rev);

        if trackdir_to_exitdir(td_rev) == dir_into_wormhole {
            tile_rev = World::new(s).get_other_tunnel_bridge_end(tile_rev);
        }
        /* Now 'tile_rev' is the tunnel entry/bridge ramp the train will reach when reversing */

        /* Current position of the last wagon in the wormhole */
        let cur_tile = virt_tile(map, last_veh);

        /* Add distance to drive in the wormhole as penalty for the revere path. */
        reverse_penalty = reverse_penalty.wrapping_add(
            map.distance_manhattan(cur_tile, tile_rev)
                .wrapping_mul(YAPF_TILE_LENGTH.cast_unsigned())
                .cast_signed(),
        );
    }

    /* slightly hackish: If the pathfinders finds a path, the cost of the first node is tested to distinguish between forward- and reverse-path. */
    if reverse_penalty == 0 {
        reverse_penalty = 1;
    }

    let reverse = if s.settings().forbid_90_deg() {
        CYapfRailT::<CYapfRailNo90>::st_check_reverse_train(
            s,
            v,
            tile,
            td,
            tile_rev,
            td_rev,
            reverse_penalty,
        )
    } else {
        CYapfRailT::<CYapfRail>::st_check_reverse_train(
            s,
            v,
            tile,
            td,
            tile_rev,
            td_rev,
            reverse_penalty,
        )
    };

    if reverse {
        witness::hit(witness::RAIL_REVERSE_CHOSEN);
    }
    reverse
}

/// `TileVirtXY(v->x_pos, v->y_pos)`.
#[allow(
    clippy::cast_sign_loss,
    reason = "TileVirtXY takes the int x_pos and y_pos as its uint parameters"
)]
fn virt_tile(map: crate::map_func::Map, v: crate::train::Handle) -> TileIndex {
    map.tile_virt_xy(v.vehicle().x_pos() as u32, v.vehicle().y_pos() as u32)
}

/// `YapfTrainFindNearestDepot`: used when user sends train to the nearest
/// depot or if train needs servicing using YAPF.
pub(crate) fn yapf_train_find_nearest_depot(
    s: &Services,
    v: crate::train::Handle,
    max_penalty: i32,
) -> FindDepotData {
    let pbs = Pbs::acquire(s);
    // SAFETY: The PBS table names the process-lifetime train table.
    let leaves = unsafe { &*pbs.0.train };
    let last_veh = v.last();

    let origin = pbs.follow_train_reservation(v, None::<&mut crate::train::Handle>);
    let last_tile = last_veh.vehicle().tile();
    let td_rev = reverse_trackdir(crate::train::get_vehicle_trackdir(leaves, s, last_veh));

    let two_way = TwoWayOrigin {
        t1: origin.tile,
        td1: origin.trackdir,
        t2: last_tile,
        td2: td_rev,
    };
    let result = if s.settings().forbid_90_deg() {
        CYapfRailT::<CYapfAnyDepotRailNo90>::st_find_nearest_depot_two_way(
            s,
            v,
            two_way,
            max_penalty,
            YAPF_INFINITE_PENALTY,
        )
    } else {
        CYapfRailT::<CYapfAnyDepotRail>::st_find_nearest_depot_two_way(
            s,
            v,
            two_way,
            max_penalty,
            YAPF_INFINITE_PENALTY,
        )
    };
    if result.tile != TileIndex::INVALID_TILE {
        witness::hit(witness::RAIL_DEPOT_FOUND);
    }
    result
}

/// `YapfTrainFindNearestSafeTile`: try to extend the reserved path of a train
/// to the nearest safe tile using YAPF.
pub(crate) fn yapf_train_find_nearest_safe_tile(
    s: &Services,
    v: crate::train::Handle,
    tile: TileIndex,
    td: Trackdir,
    override_railtype: bool,
) -> bool {
    let found = if s.settings().forbid_90_deg() {
        CYapfRailT::<CYapfAnySafeTileRailNo90>::st_find_nearest_safe_tile(
            s,
            v,
            tile,
            td,
            override_railtype,
        )
    } else {
        CYapfRailT::<CYapfAnySafeTileRail>::st_find_nearest_safe_tile(
            s,
            v,
            tile,
            td,
            override_railtype,
        )
    };
    if found {
        witness::hit(witness::RAIL_SAFE_FOUND);
    }
    found
}

/// `YapfNotifyTrackLayoutChange`: use this function to notify YAPF that track
/// layout (or signal configuration) has change.
pub(crate) fn yapf_notify_track_layout_change(_tile: TileIndex, _track: Track) {
    // `CSegmentCostCacheBase::NotifyTrackLayoutChange`.
    // SAFETY: Serialized under the game-state mutex; the write ends here.
    unsafe {
        let counter = S_RAIL_CHANGE_COUNTER.get();
        *counter = (*counter).wrapping_add(1);
    }
    witness::hit(witness::RAIL_INVALIDATIONS);
}

/// The native track layout notification's [`yapf_notify_track_layout_change`].
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_rail_invalidate(tile: u32, track: u8) {
    yapf_notify_track_layout_change(TileIndex::from_base(tile), Track::from_underlying(track));
}

#[cfg(test)]
mod tests {
    use super::{
        CYapfAnyDepotRail, CYapfAnySafeTileRail, CYapfAnySafeTileRailNo90, CYapfNodeKeyTrackDir,
        CYapfRail, CYapfRailNo90, CYapfRailNode, CYapfRailNodeFlags, CYapfRailSegment,
        CYapfRailSegmentKey, CYapfRailT, CachedDataRef, EndSegmentReason, GLOBAL_CACHES,
        PfDestination, S_RAIL_CHANGE_COUNTER, Types, yapf_notify_track_layout_change,
    };
    use crate::follow_track::CFollowTrackT;
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation};
    use crate::pbs::PbsServices;
    use crate::rail_type::RailTypes;
    use crate::services::{ByteSpan, Services};
    use crate::settings_type::SettingAddresses;
    use crate::signal_type::SignalType;
    use crate::test_tables::{unreachable0, unreachable1, unreachable2};
    use crate::tile_type::{TileIndex, TileType};
    use crate::track_type::{Track, TrackBits, Trackdir, TrackdirBits};
    use crate::transport_type::TransportType;
    use crate::witness;
    use crate::yapf_base::Yapf;
    use crate::yapf_node::TrackNode;
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::{Mutex, PoisonError};

    /// Serializes the tests that reach the process-wide caches and counter.
    static STATICS: Mutex<()> = Mutex::new(());

    thread_local! {
        static PBS: Cell<*const PbsServices> = const { Cell::new(ptr::null()) };
    }
    extern "C" fn unexpected_random(_: *mut c_void) -> u32 {
        unreachable!()
    }
    extern "C" fn pbs_services(_: *const Services) -> *const PbsServices {
        PBS.get()
    }
    extern "C" fn reserved_x(_: u32) -> TrackBits {
        TrackBits::TRACK_BIT_X
    }

    /// One distinct value per setting the search reads, so that two swapped
    /// settings change a cost, which the play scenarios cannot show at
    /// default settings.
    struct Values {
        max_search_nodes: u32,
        crossing: u32,
        curve45: u32,
        curve90: u32,
        depot_reverse: u32,
        doubleslip: u32,
        firstred_exit: u32,
        firstred: u32,
        twoway_eol: bool,
        lastred_exit: u32,
        lastred: u32,
        longer: u32,
        longer_tile: u32,
        max_signals: u32,
        p0: i32,
        p1: i32,
        p2: i32,
        pbs_cross: u32,
        pbs_back: u32,
        pbs_station: u32,
        shorter: u32,
        shorter_tile: u32,
        uphill: u32,
        passing: u32,
    }
    static VALUES: Values = Values {
        max_search_nodes: 777,
        crossing: 3,
        curve45: 5,
        curve90: 7,
        depot_reverse: 11,
        doubleslip: 13,
        firstred_exit: 17,
        firstred: 19,
        twoway_eol: true,
        lastred_exit: 23,
        lastred: 29,
        longer: 31,
        longer_tile: 37,
        max_signals: 4,
        p0: 41,
        p1: 43,
        p2: 47,
        pbs_cross: 53,
        pbs_back: 59,
        pbs_station: 61,
        shorter: 67,
        shorter_tile: 71,
        uphill: 73,
        passing: 79,
    };
    fn catalog() -> SettingAddresses {
        let v = &VALUES;
        SettingAddresses {
            max_search_nodes: &raw const v.max_search_nodes,
            rail_crossing_penalty: &raw const v.crossing,
            rail_curve45_penalty: &raw const v.curve45,
            rail_curve90_penalty: &raw const v.curve90,
            rail_depot_reverse_penalty: &raw const v.depot_reverse,
            rail_doubleslip_penalty: &raw const v.doubleslip,
            rail_firstred_exit_penalty: &raw const v.firstred_exit,
            rail_firstred_penalty: &raw const v.firstred,
            rail_firstred_twoway_eol: &raw const v.twoway_eol,
            rail_lastred_exit_penalty: &raw const v.lastred_exit,
            rail_lastred_penalty: &raw const v.lastred,
            rail_longer_platform_penalty: &raw const v.longer,
            rail_longer_platform_per_tile_penalty: &raw const v.longer_tile,
            rail_look_ahead_max_signals: &raw const v.max_signals,
            rail_look_ahead_signal_p0: &raw const v.p0,
            rail_look_ahead_signal_p1: &raw const v.p1,
            rail_look_ahead_signal_p2: &raw const v.p2,
            rail_pbs_cross_penalty: &raw const v.pbs_cross,
            rail_pbs_signal_back_penalty: &raw const v.pbs_back,
            rail_pbs_station_penalty: &raw const v.pbs_station,
            rail_shorter_platform_penalty: &raw const v.shorter,
            rail_shorter_platform_per_tile_penalty: &raw const v.shorter_tile,
            rail_slope_penalty: &raw const v.uphill,
            rail_station_penalty: &raw const v.passing,
            ..SettingAddresses::NULL
        }
    }

    const SIZE: usize = 64 * 64;
    /// A 64 by 64 map of `MP_CLEAR` tiles that the test writes before its
    /// searches, a train whose ground cache holds a 40-unit length, and
    /// recorded native assertions. Everything lives for the test process.
    struct Fixture {
        s: &'static Services,
        base: *mut BaseTileLayout,
        extended: *mut ExtendedTileLayout,
        v: crate::train::Handle,
    }
    fn fixture() -> Fixture {
        let base: &'static mut [BaseTileLayout] = Box::leak(
            (0..SIZE)
                .map(|_| BaseTileLayout {
                    kind: 0,
                    height: 0,
                    m2: 0,
                    m1: 0,
                    m3: 0,
                    m4: 0,
                    m5: 0,
                })
                .collect(),
        );
        let extended: &'static mut [ExtendedTileLayout] = Box::leak(
            (0..SIZE)
                .map(|_| ExtendedTileLayout {
                    m6: 0,
                    m7: 0,
                    m8: 0,
                })
                .collect(),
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
            ..crate::test_tables::MOVEMENT
        }));
        let rail = Box::leak(Box::new(crate::services::RailMapServices {
            rail_reservation: reserved_x,
            ..crate::test_tables::RAIL_MAP
        }));
        let s: &'static Services = Box::leak(Box::new(Services {
            movement,
            settings: Box::leak(Box::new(catalog())),
            pbs_services,
            ..crate::services::fixture(ptr::null_mut(), unexpected_random)
        }));
        movement.shared = s;
        PBS.set(Box::leak(Box::new(PbsServices {
            shared: s,
            rail,
            train: ptr::null(),
            depot_bits: unreachable1,
            try_track: unreachable2,
            unreserve_track: unreachable2,
            show_reservation: unreachable0,
            station: unreachable1,
            read_train_on_res: unreachable1,
            write_train_on_res: unreachable2,
            assertions: true,
            handle: unreachable1,
            rail90: crate::test_tables::unreachable3,
            blocking: unreachable2,
            has_pbs: unreachable2,
            index: unreachable1,
        })));
        let record = crate::vehicle_base::VehicleRecord::new(
            ptr::null_mut(),
            crate::vehicle_type::VehicleType::VEH_TRAIN,
        );
        let mut ground = crate::ground_vehicle::GroundState::default();
        ground.cache.cached_total_length = 40;
        // SAFETY: The record is live and owned by this test process.
        unsafe { (*record).ground = Box::leak(Box::new(ground)) };
        Fixture {
            s,
            base: base.as_mut_ptr(),
            extended: extended.as_mut_ptr(),
            v: crate::train::Handle::from_record(record),
        }
    }
    impl Fixture {
        /// Write tile `t`'s type and `m5`; the other fields keep their values.
        fn tile(&self, t: u32, kind: TileType, m5: u8) -> *mut BaseTileLayout {
            // SAFETY: `t` is on the fixture's map, which only this test writes.
            unsafe {
                let tile = self.base.add(t as usize);
                (*tile).kind = kind.to_underlying() << 4;
                (*tile).m5 = m5;
                tile
            }
        }
    }
    /// A node on `tile` and `td` over its own local segment ending there.
    fn node<T: Types>(pf: &mut CYapfRailT<'_, T>, tile: TileIndex, td: Trackdir) -> CYapfRailNode {
        let mut n = CYapfRailNode::set(None, tile, td, false);
        let mut segment = CYapfRailSegment::new(CYapfRailSegmentKey::new(n.key));
        segment.last_tile = tile;
        segment.last_td = td;
        n.segment = CachedDataRef {
            global: false,
            index: super::index_u32(pf.local_cache.len()),
        };
        pf.local_cache.push(segment);
        n
    }

    #[test]
    fn cost_settings_reach_the_cost_the_original_adds_them_to() {
        let _statics = STATICS.lock().unwrap_or_else(PoisonError::into_inner);
        let f = fixture();
        let mut pf = CYapfRailT::<CYapfRail>::new(f.s, f.v);
        let v = &VALUES;

        assert_eq!(pf.base.max_search_nodes, 777);
        // `p0 + i * (p1 + i * p2)` for each of the four look-ahead signals.
        assert_eq!(pf.sig_look_ahead_costs, [41, 131, 315, 593]);

        // `CurveCost`: a 90-degree turn, a 45-degree turn, straight on; the
        // no-90 search charges its 90-degree turn as 45 degrees.
        let (x_ne, y_se) = (Trackdir::TRACKDIR_X_NE, Trackdir::TRACKDIR_Y_SE);
        assert_eq!(pf.curve_cost(x_ne, y_se), v.curve90.cast_signed());
        assert_eq!(
            pf.curve_cost(x_ne, Trackdir::TRACKDIR_LOWER_E),
            v.curve45.cast_signed()
        );
        assert_eq!(pf.curve_cost(x_ne, x_ne), 0);
        let no90 = CYapfRailT::<CYapfRailNo90>::new(f.s, f.v);
        assert_eq!(no90.curve_cost(x_ne, y_se), v.curve45.cast_signed());

        // `SwitchCost`: two plain rail tiles whose tracks branch on both sides.
        f.tile(
            100,
            TileType::MP_RAILWAY,
            TrackBits::TRACK_BIT_ALL.to_underlying(),
        );
        f.tile(
            99,
            TileType::MP_RAILWAY,
            TrackBits::TRACK_BIT_ALL.to_underlying(),
        );
        assert_eq!(
            pf.switch_cost(
                TileIndex::from_base(100),
                TileIndex::from_base(99),
                crate::direction_type::DiagDirection::DIAGDIR_NE
            ),
            v.doubleslip.cast_signed()
        );

        // `OneTileCost`: a level crossing on a diagonal trackdir, and a corner.
        f.tile(
            200,
            TileType::MP_ROAD,
            crate::road_map::RoadTileType::Crossing.to_underlying() << 6,
        );
        assert_eq!(
            pf.one_tile_cost(TileIndex::from_base(200), x_ne),
            100 + v.crossing.cast_signed()
        );
        assert_eq!(
            pf.one_tile_cost(TileIndex::from_base(200), Trackdir::TRACKDIR_LOWER_E),
            71
        );

        // `SlopeCost`: raised north and east corners make SLOPE_NE, uphill for X_NE only.
        // SAFETY: Tiles 650 and 714 are on the fixture's map.
        unsafe {
            (*f.base.add(650)).height = 1;
            (*f.base.add(714)).height = 1;
        }
        assert_eq!(
            pf.slope_cost(TileIndex::from_base(650), x_ne),
            v.uphill.cast_signed()
        );
        assert_eq!(
            pf.slope_cost(TileIndex::from_base(650), Trackdir::TRACKDIR_X_SW),
            0
        );

        // `ReservationCost`: a reserved X track, crossed diagonally and by a
        // corner, then a reserved rail station tile.
        f.tile(
            300,
            TileType::MP_RAILWAY,
            TrackBits::TRACK_BIT_X.to_underlying(),
        );
        let n = node(&mut pf, TileIndex::from_base(300), x_ne);
        assert_eq!(
            pf.reservation_cost(&n, TileIndex::from_base(300), x_ne, 2),
            3 * v.pbs_cross.cast_signed()
        );
        assert_eq!(
            pf.reservation_cost(&n, TileIndex::from_base(300), Trackdir::TRACKDIR_LOWER_E, 0),
            v.pbs_cross.cast_signed() * 71 / 100
        );
        f.tile(400, TileType::MP_STATION, 0);
        // SAFETY: Tile 400 is on the fixture's map: a rail station (type 0) with its reservation bit.
        unsafe { (*f.extended.add(400)).m6 = 1 << 2 };
        assert_eq!(
            pf.reservation_cost(&n, TileIndex::from_base(400), x_ne, 1),
            2 * v.pbs_station.cast_signed()
        );

        assert_eq!(crate::services_assert::failure_count(), 0);
    }

    #[test]
    fn signal_and_platform_settings_reach_the_cost_the_original_adds_them_to() {
        let _statics = STATICS.lock().unwrap_or_else(PoisonError::into_inner);
        let f = fixture();
        let mut pf = CYapfRailT::<CYapfRail>::new(f.s, f.v);
        let v = &VALUES;
        let x_ne = Trackdir::TRACKDIR_X_NE;

        // `SignalCost`: a red block, then a red exit signal ahead, each the
        // first signal, with the first look-ahead cost; a path signal behind.
        let signal = |m2: u16, present: u8| {
            let tile = f.tile(
                500,
                TileType::MP_RAILWAY,
                (1 << 6) | TrackBits::TRACK_BIT_X.to_underlying(),
            );
            // SAFETY: Tile 500 is on the fixture's map.
            unsafe {
                (*tile).m2 = m2;
                (*tile).m3 = present << 4;
                (*tile).m4 = 0;
            }
        };
        signal(SignalType::SIGTYPE_BLOCK.to_underlying().into(), 0x8);
        let mut n = node(&mut pf, TileIndex::from_base(500), x_ne);
        assert_eq!(
            pf.signal_cost(&mut n, TileIndex::from_base(500), x_ne),
            v.p0 + v.firstred.cast_signed()
        );
        signal(SignalType::SIGTYPE_EXIT.to_underlying().into(), 0x8);
        let mut n = node(&mut pf, TileIndex::from_base(500), x_ne);
        assert_eq!(
            pf.signal_cost(&mut n, TileIndex::from_base(500), x_ne),
            v.p0 + v.firstred_exit.cast_signed()
        );
        signal(SignalType::SIGTYPE_PBS.to_underlying().into(), 0x4);
        let mut n = node(&mut pf, TileIndex::from_base(500), x_ne);
        assert_eq!(
            pf.signal_cost(&mut n, TileIndex::from_base(500), x_ne),
            v.pbs_back.cast_signed()
        );
        // A red two-way block signal as the first signal after a choice ends
        // the branch when `rail_firstred_twoway_eol` is set.
        signal(SignalType::SIGTYPE_BLOCK.to_underlying().into(), 0xC);
        pf.set_treat_first_red_two_way_signal_as_eol(true);
        let mut n = node(&mut pf, TileIndex::from_base(500), x_ne);
        n.flags_u.set(super::CYapfRailNodeFlags::CHOICE_SEEN, true);
        assert_eq!(pf.signal_cost(&mut n, TileIndex::from_base(500), x_ne), -1);
        assert!(pf.stopped_on_first_two_way_signal);
        assert!(
            pf.segment(n.segment)
                .end_segment_reason
                .test(EndSegmentReason::DeadEnd)
        );

        // `PlatformLengthPenalty`: the 40-unit train needs three tiles.
        assert_eq!(
            pf.platform_length_penalty(5),
            (v.longer + 2 * v.longer_tile).cast_signed()
        );
        assert_eq!(
            pf.platform_length_penalty(1),
            (v.shorter + 2 * v.shorter_tile).cast_signed()
        );
        assert_eq!(pf.platform_length_penalty(3), 0);
        assert_eq!(crate::services_assert::failure_count(), 0);
    }

    #[test]
    fn child_estimate_below_its_parent_records_the_estimate_assertion() {
        if crate::services_assert::isolate_test_record(
            "rail_yapf::tests::child_estimate_below_its_parent_records_the_estimate_assertion",
        ) {
            return;
        }
        let _statics = STATICS.lock().unwrap_or_else(PoisonError::into_inner);
        let f = fixture();
        let mut pf = CYapfRailT::<CYapfRail>::new(f.s, f.v);
        pf.dest.dest_tile = TileIndex::from_base(40 + 40 * 64);
        let mut parent = node(
            &mut pf,
            TileIndex::from_base(10 + 10 * 64),
            Trackdir::TRACKDIR_X_NE,
        );
        parent.estimate = 10_000;
        pf.base.nodes.items.push(parent);
        let mut child = node(
            &mut pf,
            TileIndex::from_base(9 + 10 * 64),
            Trackdir::TRACKDIR_X_NE,
        );
        child.parent = Some(0);
        child.cost = 100;
        assert!(<CYapfRail as Types>::PfDestination::pf_calc_estimate(
            &pf, &mut child
        ));
        assert_eq!(crate::services_assert::failure_count(), 1);

        // An estimate at or above the parent's passes.
        pf.base.nodes.items[0].estimate = child.estimate;
        assert!(<CYapfRail as Types>::PfDestination::pf_calc_estimate(
            &pf, &mut child
        ));
        assert_eq!(crate::services_assert::failure_count(), 1);
    }

    #[test]
    fn invalid_trackdir_into_curve_cost_records_its_assertion() {
        if crate::services_assert::isolate_test_record(
            "rail_yapf::tests::invalid_trackdir_into_curve_cost_records_its_assertion",
        ) {
            return;
        }
        let _statics = STATICS.lock().unwrap_or_else(PoisonError::into_inner);
        let f = fixture();
        // The no-90 search, so that `HasTrackdir` adds no assertion of its own.
        let pf = CYapfRailT::<CYapfRailNo90>::new(f.s, f.v);
        let reversing = Trackdir::from_underlying(6);
        assert_eq!(
            pf.curve_cost(Trackdir::TRACKDIR_X_NE, reversing),
            VALUES.curve45.cast_signed()
        );
        assert_eq!(crate::services_assert::failure_count(), 1);
    }

    #[test]
    fn counter_advance_flushes_only_the_next_constructed_cache() {
        // The caches and the counter are process-wide statics that the game
        // thread serializes: each step runs on its own thread, one after the
        // other, with the fixture installed on that thread, so per-thread
        // storage would fail the assertions below.
        let _statics = STATICS.lock().unwrap_or_else(PoisonError::into_inner);
        let key = CYapfRailSegmentKey::new(CYapfNodeKeyTrackDir::set(
            TileIndex::from_base(5),
            Trackdir::TRACKDIR_X_NE,
        ));
        std::thread::spawn(move || {
            let f = fixture();
            let mut found = false;
            drop(CYapfRailT::<CYapfRail>::new(f.s, f.v));
            drop(CYapfRailT::<CYapfAnyDepotRail>::new(f.s, f.v));
            // SAFETY: STATICS serializes the process-wide caches for this test,
            // and the main thread waits for this one.
            unsafe {
                let caches = &mut *GLOBAL_CACHES.get();
                caches[<CYapfRail as Types>::GLOBAL_CACHE]
                    .c
                    .get(key, &mut found);
                caches[<CYapfAnyDepotRail as Types>::GLOBAL_CACHE]
                    .c
                    .get(key, &mut found);
            }
        })
        .join()
        .unwrap();

        // The segments another thread cached are this thread's, and a search
        // constructed here before any change keeps them.
        let f = fixture();
        let mut earlier = CYapfRailT::<CYapfRail>::new(f.s, f.v);
        // SAFETY: STATICS serializes the process-wide caches for this test.
        unsafe {
            let caches = &*GLOBAL_CACHES.get();
            assert_eq!(caches[<CYapfRail as Types>::GLOBAL_CACHE].c.heap.len(), 1);
            assert_eq!(
                caches[<CYapfAnyDepotRail as Types>::GLOBAL_CACHE]
                    .c
                    .heap
                    .len(),
                1
            );
        }

        // A search keeps its local segment through the change and the next
        // search's construction.
        let mut n = node(
            &mut earlier,
            TileIndex::from_base(6),
            Trackdir::TRACKDIR_X_NE,
        );
        n.cost = 1;
        let mut segment = earlier.segment(n.segment);
        segment.cost = 123;
        earlier.set_segment(n.segment, segment);

        // The change is notified on another thread.
        // SAFETY: STATICS serializes the counter for this test.
        let before = unsafe { *S_RAIL_CHANGE_COUNTER.get() };
        std::thread::spawn(|| {
            let _f = fixture();
            yapf_notify_track_layout_change(TileIndex::INVALID_TILE, Track::INVALID_TRACK);
        })
        .join()
        .unwrap();
        // SAFETY: STATICS serializes the counter for this test.
        assert_ne!(unsafe { *S_RAIL_CHANGE_COUNTER.get() }, before);

        let _later = CYapfRailT::<CYapfRail>::new(f.s, f.v);
        // SAFETY: STATICS serializes the process-wide caches for this test.
        unsafe {
            let caches = &*GLOBAL_CACHES.get();
            assert!(caches[<CYapfRail as Types>::GLOBAL_CACHE].c.heap.is_empty());
            assert_eq!(
                caches[<CYapfAnyDepotRail as Types>::GLOBAL_CACHE]
                    .c
                    .heap
                    .len(),
                1
            );
            assert_eq!(
                caches[<CYapfRail as Types>::GLOBAL_CACHE].last_rail_change_counter,
                *S_RAIL_CHANGE_COUNTER.get()
            );
        }
        assert_eq!(earlier.segment(n.segment).cost, 123);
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
        const NAME: &str = "rail_yapf::tests::closed_node_bettered_by_a_new_node_takes_the_native_unreachable_path";
        const CHILD: &str = "OPENTTD_RAIL_YAPF_NOT_REACHED_CHILD";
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
        let f = fixture();
        let s: &'static Services = Box::leak(Box::new(Services {
            not_reached,
            ..*f.s
        }));
        // SAFETY: The fixture's map statics belong to this thread, which runs every
        // assertion in the child.
        unsafe { crate::services_assert::bind_test_policy(no_assertion, s) };
        let mut pf = CYapfRailT::<CYapfAnyDepotRail>::new(s, f.v);
        // No look-ahead signals, so that the new node takes its global segment.
        pf.sig_look_ahead_costs.clear();
        let destination = TileIndex::from_base(10 + 10 * 64);
        // The origin, one tile behind, and a closed node on the destination.
        let origin = node(
            &mut pf,
            TileIndex::from_base(11 + 10 * 64),
            Trackdir::TRACKDIR_X_NE,
        );
        pf.base.nodes.items.push(origin);
        let mut closed = node(&mut pf, destination, Trackdir::TRACKDIR_X_NE);
        closed.estimate = 1000;
        pf.base.nodes.items.push(closed);
        pf.base.nodes.insert_closed_node(1);
        // A global segment for the destination's key, already costed at 0 and
        // ending at a choice: the new node's cost and estimate are 0.
        let mut found = false;
        // SAFETY: The child process runs this test alone.
        unsafe {
            let cache = &mut (*GLOBAL_CACHES.get())[<CYapfAnyDepotRail as Types>::GLOBAL_CACHE].c;
            let item = cache.get(
                CYapfRailSegmentKey::new(CYapfNodeKeyTrackDir::set(
                    destination,
                    Trackdir::TRACKDIR_X_NE,
                )),
                &mut found,
            );
            cache.heap[item].cost = 0;
            cache.heap[item].last_tile = destination;
            cache.heap[item].last_td = Trackdir::TRACKDIR_X_NE;
            cache.heap[item]
                .end_segment_reason
                .set(EndSegmentReason::ChoiceFollows);
        }
        let parent = pf.base.nodes.items[0];
        let n = CYapfRailNode::set(
            Some((0, &parent)),
            destination,
            Trackdir::TRACKDIR_X_NE,
            false,
        );
        let mut follower = CFollowTrackT::new(
            TransportType::TRANSPORT_RAIL,
            None,
            crate::company_type::CompanyID::from_base(0),
            RailTypes::EMPTY,
            true,
        );
        follower.new_tile = destination;
        follower.new_td_bits = TrackdirBits::TRACKDIR_BIT_X_NE;
        pf.add_new_node(n, &follower);
    }

    thread_local! {
        static DUMPS: std::cell::RefCell<Vec<(String, String)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    unsafe extern "C" fn record_dumps(dmp1: ByteSpan, dmp2: ByteSpan) {
        // SAFETY: The dump's texts live for the call.
        let text = |span: ByteSpan| String::from_utf8(unsafe { span.bytes() }.to_vec()).unwrap();
        DUMPS.with_borrow_mut(|dumps| dumps.push((text(dmp1), text(dmp2))));
    }
    /// A segment keyed by `tile` and `td`, ending on `last_tile` and `last_td`.
    fn segment(
        (tile, td): (TileIndex, Trackdir),
        (last_tile, last_td): (TileIndex, Trackdir),
        cost: i32,
        reasons: u16,
    ) -> CYapfRailSegment {
        let mut segment = CYapfRailSegment::new(CYapfRailSegmentKey::new(
            CYapfNodeKeyTrackDir::set(tile, td),
        ));
        segment.last_tile = last_tile;
        segment.last_td = last_td;
        segment.cost = cost;
        segment.end_segment_reason = crate::yapf_type::EndSegmentReasons::from_base(reasons);
        segment
    }
    /// A node set on `tile` and `td` below `parent`, with its costs and segment.
    fn rail_node<T: Types>(
        pf: &CYapfRailT<'_, T>,
        (tile, td): (TileIndex, Trackdir),
        parent: Option<usize>,
        (cost, estimate): (i32, i32),
        segment: CachedDataRef,
    ) -> CYapfRailNode {
        let parent = parent.map(|p| (p, pf.base.nodes.items[p]));
        let mut n =
            CYapfRailNode::set(parent.as_ref().map(|(p, node)| (*p, node)), tile, td, false);
        n.cost = cost;
        n.estimate = estimate;
        n.segment = segment;
        n
    }

    /// `DumpState` writes both searches' `DumpBase` in one call to the file
    /// service, as the original's `DumpTarget` and node, segment and key
    /// `Dump`s write them: a root, a child of a known parent, a node whose
    /// parent has a higher index, two nodes on one segment, a global and a
    /// local segment, a segment whose key is not its node's, a node with no
    /// segment, an invalid tile and trackdir, and the new node a rejected
    /// child left. It observes the text and the service's arguments; no
    /// scenario reaches the cache mismatch that calls it, nor are the files
    /// written here.
    #[test]
    fn dump_state_writes_the_original_dump_of_both_searches_in_one_call() {
        type T = CYapfAnySafeTileRailNo90;
        fn at(tile: u32, td: u8) -> (TileIndex, Trackdir) {
            (TileIndex::from_base(tile), Trackdir::from_underlying(td))
        }
        // Other tests read and write the global caches and the change counter.
        let _statics = STATICS.lock().unwrap_or_else(PoisonError::into_inner);
        let f = fixture();
        let s: &'static Services = Box::leak(Box::new(Services {
            yapf_rail_dump_state: record_dumps,
            ..*f.s
        }));
        let mut pf1 = CYapfRailT::<T>::new(s, f.v);
        let mut pf2 = CYapfRailT::<T>::new(s, f.v);
        let local = |index| CachedDataRef {
            global: false,
            index,
        };
        pf1.local_cache
            .push(segment(at(100, 0), at(99, 0), 100, 0x0010));
        let mut l1 = segment(at(165, 1), at(229, 1), 300, 0x4081);
        l1.last_signal_tile = TileIndex::from_base(229);
        l1.last_signal_td = Trackdir::TRACKDIR_Y_SE;
        pf1.local_cache.push(l1);
        // SAFETY: The statics lock serializes this test with the others that
        // reach the global caches.
        let g0 = unsafe {
            let heap = &mut (*GLOBAL_CACHES.get())[T::GLOBAL_CACHE].c.heap;
            heap.push(segment(at(200, 8), at(198, 8), 200, 0x0000));
            CachedDataRef {
                global: true,
                index: super::index_u32(heap.len() - 1),
            }
        };
        let root = rail_node(&pf1, at(100, 0), None, (0, 500), local(0));
        pf1.base.nodes.items.push(root);
        let mut child = rail_node(&pf1, at(99, 0), Some(0), (100, 450), g0);
        child.num_signals_passed = 2;
        child.last_signal_type = SignalType::SIGTYPE_PBS_ONEWAY;
        pf1.base.nodes.items.push(child);
        let late_child = rail_node(&pf1, at(98, 8), None, (0, 0), g0);
        pf1.base.nodes.items.push(late_child);
        let bare = rail_node(
            &pf1,
            (TileIndex::INVALID_TILE, Trackdir::INVALID_TRACKDIR),
            Some(1),
            (150, 460),
            CachedDataRef::NULL,
        );
        pf1.base.nodes.items.push(bare);
        let mut flagged = rail_node(&pf1, at(165, 1), Some(0), (300, 410), local(1));
        flagged.flags_u = CYapfRailNodeFlags(
            CYapfRailNodeFlags::TARGET_SEEN
                | CYapfRailNodeFlags::CHOICE_SEEN
                | CYapfRailNodeFlags::LAST_SIGNAL_WAS_RED,
        );
        flagged.last_red_signal_type = SignalType::SIGTYPE_EXIT;
        pf1.base.nodes.items.push(flagged);
        let late_child = &mut pf1.base.nodes.items[2];
        late_child.parent = Some(4);
        late_child.cost = 400;
        late_child.estimate = 420;
        let rejected = rail_node(&pf1, at(166, 13), Some(2), (480, 520), local(1));
        pf1.base.nodes.items.push(rejected);
        pf1.base.num_steps = 7;

        pf2.local_cache
            .push(segment(at(100, 0), at(99, 0), 100, 0x0010));
        let root = rail_node(&pf2, at(100, 0), None, (0, 0), local(0));
        pf2.base.nodes.items.push(root);
        pf2.base.num_steps = 1;

        DUMPS.with_borrow_mut(Vec::clear);
        super::dump_state(&pf1, &pf2);
        let dumps = DUMPS.take();
        assert_eq!(dumps.len(), 1);
        let oracle = crate::oracle::parse(include_str!("yapf_base/oracle.txt"));
        for (name, text) in [("dump1", &dumps[0].0), ("dump2", &dumps[0].1)] {
            // The original's text is its rows, each ending in a line feed.
            let section = &oracle[name];
            let mut expected = String::new();
            for i in 0..section.len() {
                expected.push_str(section.case(i).unwrap());
                expected.push('\n');
            }
            if text.as_bytes() != expected.as_bytes() {
                crate::oracle::check(
                    &oracle,
                    name,
                    text.split('\n')
                        .enumerate()
                        .map(|(i, line)| (format!("line {i}"), line.to_owned())),
                );
                panic!("{name}: the dump's bytes differ from the original's");
            }
        }
    }

    /// What one probe search runs over: the native `RailYapfProbe::Run`'s
    /// arguments and its namespace's switches.
    #[derive(Clone, Copy)]
    struct Probe {
        /// Tiles from the start to the destination, south-west along the line.
        goal: u32,
        limit: u32,
        curve: u32,
        /// Look-ahead off, so that the search may use the global cache.
        cache: bool,
        reserve: bool,
        /// 3 runs `FindNearestSafeTile` from the start, else `ChooseRailTrack`.
        kind: u8,
        layout: Layout,
    }
    /// The native namespace's three map switches, each used alone.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Layout {
        /// Plain rail with every track.
        Plain,
        /// `hill`: start - 2 rises to the north-east.
        Hill,
        /// `rollback`: green path signals against the path, and a failed try.
        Rollback,
        /// `follow_fail`: start - 1 has no track.
        FollowFail,
    }
    impl Probe {
        const fn new(goal: u32, limit: u32) -> Self {
            Self {
                goal,
                limit,
                curve: 29,
                cache: false,
                reserve: false,
                kind: 0,
                layout: Layout::Plain,
            }
        }
    }
    /// One probe search's entry result, `FindPath` statistics and the witness
    /// count differences around it.
    struct Search {
        found: bool,
        td: Trackdir,
        num_steps: i32,
        open: i32,
        closed: i32,
        cache_hits: i32,
        cost_calcs: i32,
        cost: Option<i32>,
        flushes: u64,
        limits: u64,
        red: u64,
        restored: u64,
    }

    /// The probe's 128 by 128 map; the train starts on (32, 32).
    const PROBE_LOG: u32 = 7;
    const PROBE_START: u32 = 32 + 32 * 128;
    const TRACK_BIT_ALL: u8 = 0x3f;

    thread_local! {
        static PROBE_TILES: Cell<*mut BaseTileLayout> = const { Cell::new(ptr::null_mut()) };
        static PROBE_ROLLBACK: Cell<bool> = const { Cell::new(false) };
        /// The probe's observation points: `r` for a reservation read and `s`
        /// for a rail type speed limit read.
        static PROBE_READS: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
        /// `(start - tile) << 12 | td << 4 | op` for each reservation or signal
        /// write: op 1 try, 2 unreserve, 5 red, 6 green.
        static PROBE_WRITES: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    fn probe_write(tile: u32, td: u8, op: u32) -> bool {
        let tile = PROBE_START - tile;
        PROBE_WRITES.with_borrow_mut(|w| w.push((tile << 12) | (u32::from(td) << 4) | op));
        !(PROBE_ROLLBACK.get() && tile == 1 && op == 1)
    }
    extern "C" fn probe_reservation(_: u32) -> TrackBits {
        PROBE_READS.with_borrow_mut(|r| r.push('r'));
        TrackBits::TRACK_BIT_NONE
    }
    extern "C" fn probe_speed(_: *const crate::rail::RailTypeInfo) -> u16 {
        PROBE_READS.with_borrow_mut(|r| r.push('s'));
        0
    }
    extern "C" fn probe_try_track(tile: u32, track: u8) -> bool {
        probe_write(tile, track, 1)
    }
    extern "C" fn probe_unreserve(tile: u32, track: u8) {
        probe_write(tile, track, 2);
    }
    extern "C" fn probe_signal(tile: u32, td: u8, value: u8) {
        probe_write(tile, td, if value != 0 { 6 } else { 5 });
    }
    extern "C" fn probe_not_blocking(_: u32, _: u8) -> bool {
        false
    }
    /// `HasPbsSignalOnTrackdir` over the probe's tile fields.
    extern "C" fn probe_has_pbs(tile: u32, td: u8) -> bool {
        // SAFETY: The probing test keeps its map live for the search.
        let t = unsafe { &*PROBE_TILES.get().add(tile as usize) };
        if t.kind >> 4 != TileType::MP_RAILWAY.to_underlying() || t.m5 >> 6 != 1 {
            return false;
        }
        let td = Trackdir::from_underlying(td);
        if (t.m3 >> 4) & crate::signal_func::signal_along_trackdir(td) == 0 {
            return false;
        }
        let track = crate::track_func::trackdir_to_track(td);
        let shift = if track == Track::TRACK_LOWER || track == Track::TRACK_RIGHT {
            4
        } else {
            0
        };
        crate::rail_map::is_pbs_signal(SignalType::from_underlying(
            u8::try_from((t.m2 >> shift) & 7).unwrap(),
        ))
    }
    extern "C" fn probe_handle(_: *const crate::services::Train) -> crate::train::Handle {
        unreachable!("the probe's searches name their train")
    }
    extern "C" fn probe_rail90(_: u8, _: u8, def: bool) -> bool {
        def
    }
    extern "C" fn no_show() -> bool {
        false
    }
    extern "C" fn no_mark(_: u32) {}
    /// The rail type is the stand-in record's address; each is compatible with itself.
    extern "C" fn probe_rail_type_info(
        rail_type: crate::rail_type::RailType,
    ) -> *const crate::rail::RailTypeInfo {
        ptr::without_provenance(usize::from(rail_type.to_underlying()))
    }
    extern "C" fn probe_compatible(info: *const crate::rail::RailTypeInfo) -> u64 {
        1 << info.addr()
    }

    /// The probe's map, bound to this thread until dropped: inner tiles plain
    /// rail with every track, then the layout's change.
    fn probe_map(p: Probe) -> crate::map_func::fixture::TestMap {
        let mut map = crate::map_func::fixture::TestMap::new(PROBE_LOG, PROBE_LOG);
        for y in 1..127 {
            for x in 1..127 {
                let t = TileIndex::from_base(x + y * 128);
                map.set_tile_type(t, TileType::MP_RAILWAY);
                map.set_m5(t, TRACK_BIT_ALL);
            }
        }
        if p.layout == Layout::FollowFail {
            map.set_m5(TileIndex::from_base(PROBE_START - 1), 0);
        }
        // Raising the north and east corners of start - 2 gives it SLOPE_NE,
        // uphill for TRACKDIR_X_NE.
        if p.layout == Layout::Hill {
            map.set_height(TileIndex::from_base(PROBE_START - 2), 1);
            map.set_height(TileIndex::from_base(PROBE_START - 2 + 128), 1);
        }
        // Green path signals face the reversed trackdir TRACKDIR_X_SW on the
        // path's tiles.
        if p.layout == Layout::Rollback {
            let along = crate::signal_func::signal_along_trackdir(Trackdir::TRACKDIR_X_SW);
            for t in [PROBE_START - 1, PROBE_START - 2, PROBE_START - 3] {
                let t = TileIndex::from_base(t);
                map.set_m5(t, (1 << 6) | TRACK_BIT_ALL);
                map.set_m3(t, along << 4);
                map.set_m4(t, along << 4);
                map.set_m2(t, u16::from(SignalType::SIGTYPE_PBS.to_underlying()));
            }
        }
        PROBE_TILES.set(map.base_mut_ptr());
        map
    }
    /// The probe's settings catalog and recording service tables, leaked.
    fn probe_services(p: Probe) -> &'static Services {
        let values: &'static (u32, u32, u32, u32, u32, i32, bool) = Box::leak(Box::new((
            p.limit,
            p.curve,
            50,
            u32::from(!p.cache),
            0,
            0,
            false,
        )));
        let zero = &raw const values.4;
        let settings = SettingAddresses {
            forbid_90_deg: &raw const values.6,
            max_search_nodes: &raw const values.0,
            rail_crossing_penalty: zero,
            rail_curve45_penalty: &raw const values.1,
            rail_curve90_penalty: zero,
            rail_depot_reverse_penalty: zero,
            rail_doubleslip_penalty: zero,
            rail_firstred_exit_penalty: zero,
            rail_firstred_penalty: zero,
            rail_firstred_twoway_eol: &raw const values.6,
            rail_lastred_exit_penalty: zero,
            rail_lastred_penalty: zero,
            rail_longer_platform_penalty: zero,
            rail_longer_platform_per_tile_penalty: zero,
            rail_look_ahead_max_signals: &raw const values.3,
            rail_look_ahead_signal_p0: &raw const values.5,
            rail_look_ahead_signal_p1: &raw const values.5,
            rail_look_ahead_signal_p2: &raw const values.5,
            rail_pbs_cross_penalty: zero,
            rail_pbs_signal_back_penalty: zero,
            rail_pbs_station_penalty: zero,
            rail_shorter_platform_penalty: zero,
            rail_shorter_platform_per_tile_penalty: zero,
            rail_slope_penalty: &raw const values.2,
            rail_station_penalty: zero,
            ..SettingAddresses::NULL
        };
        let movement = Box::leak(Box::new(crate::movement::MovementServices {
            ..crate::test_tables::MOVEMENT
        }));
        let rail = Box::leak(Box::new(crate::services::RailMapServices {
            rail_reservation: probe_reservation,
            set_signal_state: probe_signal,
            ..crate::test_tables::RAIL_MAP
        }));
        let s: &'static Services = Box::leak(Box::new(Services {
            movement,
            settings: Box::leak(Box::new(settings)),
            pbs_services,
            mark_dirty: no_mark,
            rail_type_info: probe_rail_type_info,
            rail_type_compatible_railtypes: probe_compatible,
            rail_type_max_speed: probe_speed,
            ..crate::services::fixture(ptr::null_mut(), unexpected_random)
        }));
        movement.shared = s;
        PBS.set(Box::leak(Box::new(PbsServices {
            shared: s,
            rail,
            train: &crate::test_tables::TRAIN_LEAVES,
            try_track: probe_try_track,
            unreserve_track: probe_unreserve,
            show_reservation: no_show,
            handle: probe_handle,
            rail90: probe_rail90,
            blocking: probe_not_blocking,
            has_pbs: probe_has_pbs,
            ..crate::test_tables::PBS
        })));
        s
    }
    /// The probe's train on the start tile, leaked.
    #[expect(unsafe_code, reason = "fills the fresh record the test leaks")]
    fn probe_train(p: Probe) -> crate::train::Handle {
        let record = crate::vehicle_base::VehicleRecord::new(
            ptr::null_mut(),
            crate::vehicle_type::VehicleType::VEH_TRAIN,
        );
        let state = Box::leak(Box::new(crate::train_state::State {
            track: TrackBits::TRACK_BIT_X,
            compatible_railtypes: RailTypes::from_base(1),
            railtypes: RailTypes::from_base(1),
            ..Default::default()
        }));
        let orders = Box::leak(Box::new(crate::orders::VehicleOrders {
            current_order: std::mem::MaybeUninit::new(crate::orders::Order {
                max_speed: 100,
                ..crate::orders::Order::default()
            }),
            orders: ptr::null_mut(),
            next_shared: ptr::null_mut(),
            previous_shared: ptr::null_mut(),
        }));
        // SAFETY: The fresh record is exclusive to this test, which leaks it.
        unsafe {
            (*record).owner = crate::company_type::CompanyID::from_base(0);
            (*record).tile = TileIndex::from_base(PROBE_START);
            (*record).ground = Box::leak(Box::default());
            (*record).x_pos = 32 * 16;
            (*record).y_pos = 32 * 16;
            (*record).dest_tile = TileIndex::from_base(PROBE_START - p.goal);
            (*record).cached_max_speed = 100;
            (*record).orders = orders;
            (*record).train = state;
            (*record).vehstatus =
                crate::vehicle_base::VehStates::from_element(crate::vehicle_base::VehState::Hidden);
            // TRACK_X runs as TRACKDIR_X_NE.
            (*record).direction = crate::direction_type::Direction::DIR_NE;
        }
        crate::train::Handle::from_record(record)
    }

    /// The native `RailYapfProbe::Run`: a 128 by 128 map whose inner tiles are
    /// plain rail with every track, a train on the start tile facing north-east
    /// on `TRACK_X` bound for `goal` tiles south-west, and the settings
    /// catalog's four values with every other penalty zero. The test holds
    /// [`STATICS`]; the witness counts are the differences around the search.
    fn probe(p: Probe) -> Search {
        fn statistics<T: Types>(pf: &CYapfRailT<'_, T>, found: bool, td: Trackdir) -> Search {
            Search {
                found,
                td,
                num_steps: pf.base.num_steps,
                open: pf.base.nodes.open_count(),
                closed: pf.base.nodes.closed_count(),
                cache_hits: pf.base.stats_cache_hits,
                cost_calcs: pf.base.stats_cost_calcs,
                cost: pf.base.best_dest_node.map(|n| pf.base.nodes.items[n].cost),
                flushes: 0,
                limits: 0,
                red: 0,
                restored: 0,
            }
        }
        const COUNTED: [usize; 4] = [
            witness::RAIL_CACHE_FLUSHES,
            witness::RAIL_LIMIT_STOPS,
            witness::RAIL_SIGNALS_RED,
            witness::RAIL_SIGNALS_RESTORED,
        ];
        PROBE_READS.with_borrow_mut(String::clear);
        PROBE_WRITES.with_borrow_mut(Vec::clear);
        PROBE_ROLLBACK.set(p.layout == Layout::Rollback);
        let map = probe_map(p);
        let s = probe_services(p);
        let v = probe_train(p);

        witness::openttd_rust_witness_enable();
        let before = COUNTED.map(|i| witness::openttd_rust_witness_count(i));
        // Each search is one pathfinder instance as `st*` builds it below the
        // desync level.
        let mut search = if p.kind == 3 {
            let mut pf = CYapfRailT::<CYapfAnySafeTileRail>::new(s, v);
            let found = pf.find_nearest_safe_tile(
                TileIndex::from_base(PROBE_START),
                Trackdir::TRACKDIR_X_NE,
                false,
                false,
            );
            statistics(&pf, found, Trackdir::INVALID_TRACKDIR)
        } else {
            let mut pf = CYapfRailT::<CYapfRail>::new(s, v);
            let mut path_found = false;
            let td = pf.choose_rail_track(&mut path_found, p.reserve, None, None);
            statistics(&pf, path_found, td)
        };
        let after = COUNTED.map(|i| witness::openttd_rust_witness_count(i));
        [search.flushes, search.limits, search.red, search.restored] =
            std::array::from_fn(|i| after[i] - before[i]);
        drop(map);
        search
    }

    /// The probe's search after `yapf_notify_track_layout_change`, as the native
    /// cases' `openttd_rust_rail_invalidate(INVALID_TILE, INVALID_TRACK)`.
    fn invalidate() {
        yapf_notify_track_layout_change(TileIndex::INVALID_TILE, Track::INVALID_TRACK);
    }

    /// The common base and heap at finite limits against the unchanged
    /// `CYapfBaseT`. Loaded games clamp `max_search_nodes` to 500; the rail
    /// corpus closes at most ten nodes. Forced choices isolate one-tile
    /// segments and equal priorities. Each row is what the unchanged
    /// `CYapfBaseT` gave over the native fixture's follower, the same costs and
    /// estimates, at merge 227 (`a503eead70`): goal, limit, found, the first
    /// trackdir, `num_steps`, `OpenCount`, `ClosedCount`, `stats_cost_calcs`
    /// and the best node's cost when found.
    #[test]
    fn finite_limit_and_heap_ordering_match_the_unchanged_base() {
        struct Row {
            goal: u32,
            limit: u32,
            found: bool,
            td: u8,
            num_steps: i32,
            open: i32,
            closed: i32,
            cost_calcs: i32,
            cost: i32,
        }
        const fn row(r: (u32, u32, u8, u8, i32, i32, i32, i32, i32)) -> Row {
            Row {
                goal: r.0,
                limit: r.1,
                found: r.2 != 0,
                td: r.3,
                num_steps: r.4,
                open: r.5,
                closed: r.6,
                cost_calcs: r.7,
                cost: r.8,
            }
        }
        const ROWS: [Row; 12] = [
            row((2, 0, 1, 0, 5, 9, 4, 12, 200)),
            row((2, 1, 0, 0, 2, 6, 1, 6, 0)),
            row((2, 2, 0, 0, 3, 8, 2, 9, 0)),
            row((2, 7, 1, 0, 5, 9, 4, 12, 200)),
            row((5, 0, 1, 0, 14, 27, 13, 39, 500)),
            row((5, 1, 0, 0, 2, 6, 1, 6, 0)),
            row((5, 2, 0, 0, 3, 8, 2, 9, 0)),
            row((5, 7, 0, 0, 8, 18, 7, 24, 0)),
            row((9, 0, 1, 0, 26, 51, 25, 75, 900)),
            row((9, 1, 0, 0, 2, 6, 1, 6, 0)),
            row((9, 2, 0, 0, 3, 8, 2, 9, 0)),
            row((9, 7, 0, 0, 8, 18, 7, 24, 0)),
        ];
        let _statics = STATICS.lock().unwrap_or_else(PoisonError::into_inner);
        for row in &ROWS {
            let r = probe(Probe::new(row.goal, row.limit));
            let at = format!("goal {} limit {}", row.goal, row.limit);
            assert_eq!(r.found, row.found, "{at}");
            assert_eq!(r.td.to_underlying(), row.td, "{at}");
            assert_eq!(r.num_steps, row.num_steps, "{at}");
            assert_eq!(r.open, row.open, "{at}");
            assert_eq!(r.closed, row.closed, "{at}");
            assert_eq!(r.cost_calcs, row.cost_calcs, "{at}");
            assert_eq!(r.limits, u64::from(!row.found && row.limit != 0), "{at}");
            if row.found {
                assert_eq!(r.cost, Some(row.cost), "{at}");
            }
        }
    }

    /// A tile mutation notified through the live counter discards the global
    /// cache's costs from before it: a second search over the same bank and
    /// settings finds only cache hits, and after the map gains an uphill tile
    /// and the notification, the next search flushes once and pays the hill.
    #[test]
    fn live_global_cache_invalidation_after_a_tile_mutation() {
        let _statics = STATICS.lock().unwrap_or_else(PoisonError::into_inner);
        let cached = Probe {
            curve: 100,
            cache: true,
            ..Probe::new(3, 0)
        };
        // Other modules' tests notify layout changes through the same counter
        // without this lock; repeat the warm pair until none falls between it.
        let warm = (0..8)
            .find_map(|_| {
                invalidate();
                assert!(probe(cached).found);
                // SAFETY: STATICS serializes this module's readers of the counter.
                let counter = unsafe { *S_RAIL_CHANGE_COUNTER.get() };
                let warm = probe(cached);
                // SAFETY: As above.
                (counter == unsafe { *S_RAIL_CHANGE_COUNTER.get() }).then_some(warm)
            })
            .expect("a warm pair without another test's notification");
        assert!(warm.found);
        assert!(warm.cache_hits > 0);
        assert_eq!(warm.cost_calcs, 0);
        // Same bank and settings, but the map now holds an uphill tile.
        invalidate();
        let hill = probe(Probe {
            layout: Layout::Hill,
            ..cached
        });
        assert!(hill.found);
        assert_eq!(hill.flushes, 1);
        assert!(hill.cost_calcs > 0);
        assert_eq!(hill.cost, Some(350));
        invalidate();
    }

    /// Rollback restores the opposing green path signals it set red, in
    /// insertion order. The real rail corpus reaches rollback but no opposing
    /// green PBS signal; the scalar graph exposes the ordered red, unreserve and
    /// green writes.
    #[test]
    fn opposing_pbs_signals_are_restored_in_insertion_order_on_rollback() {
        let _statics = STATICS.lock().unwrap_or_else(PoisonError::into_inner);
        invalidate();
        let r = probe(Probe {
            curve: 100,
            cache: true,
            reserve: true,
            layout: Layout::Rollback,
            ..Probe::new(3, 0)
        });
        assert!(r.found);
        assert_eq!(
            PROBE_WRITES.take(),
            [
                0x3001, 0x3085, 0x2001, 0x2085, 0x1001, 0x3002, 0x2002, 0x3086, 0x2086
            ]
        );
        assert_eq!(r.red, 2);
        assert_eq!(r.restored, 2);
        invalidate();
    }

    /// `Follow`, then the optional masking, then the speed limits: the order of
    /// the reservation (`r`) and speed limit (`s`) reads of `ChooseRailTrack`
    /// and of `FindNearestSafeTile`, with and without a failed follow.
    #[test]
    fn follow_then_optional_masking_then_speed_limits() {
        let _statics = STATICS.lock().unwrap_or_else(PoisonError::into_inner);
        for fail in [false, true] {
            for kind in [0, 3] {
                invalidate();
                // The native case kept the goal of the case before it, 3.
                let r = probe(Probe {
                    kind,
                    layout: if fail {
                        Layout::FollowFail
                    } else {
                        Layout::Plain
                    },
                    ..Probe::new(3, 1)
                });
                // After FindPath, SetReservationTarget's safe-position probes
                // read neither a reservation nor a speed limit in these cases,
                // and no reservation is made: every read is the search's.
                let reads = PROBE_READS.take();
                let at = format!("kind {kind} fail {fail} reads {reads}");
                if kind == 3 && fail {
                    // With the concrete missing track, the original safe-tile
                    // search accepts its free line-end origin before calling
                    // PfFollowNode.
                    assert!(r.found, "{at}");
                    assert!(!reads.contains('s'), "{at}");
                    continue;
                }
                // ChooseRailTrack obtains its origin through FollowTrainReservation.
                let mut expected = String::from(if kind == 0 { "r" } else { "" });
                // With fail, one failed search-node follow adds no child
                // segment, so no PfCalcCost reads a speed limit.
                if !fail {
                    // max_nodes=1 expands two search nodes, each with three
                    // reachable child trackdirs. Only the safe tile search's
                    // PfFollowNode masks reserved tracks; each child's
                    // PfCalcCost reads the speed limit of the tile it was
                    // followed from once, inside the look-ahead radius, and its
                    // segment ends at the next choice without another read.
                    for _ in 0..2 {
                        if kind == 3 {
                            expected.push('r');
                        }
                        expected.push_str("sss");
                    }
                }
                assert_eq!(reads, expected, "{at}");
            }
        }
        invalidate();
    }
}
