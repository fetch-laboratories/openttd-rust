/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! One branch-witness facility for every port: named relaxed counters behind a
//! single enable flag. A hit is a Rust atomic load (and add when enabled); it
//! never crosses into C++. `src/rust/witness.cpp` enables it from
//! `OPENTTD_WITNESS` and writes `$HOME/branch-witnesses.json` at exit.
#![allow(unsafe_code)]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

// Component blocks are alphabetical. Local indices and names live together;
// adding a block never requires editing another component or an array length.
macro_rules! witness_blocks {
    ($($component:ident { $($counter:ident = $local:literal => $name:literal,)+ })+) => {
        const BLOCKS: &[&[&str]] = &[$(&[$($name),+]),+];
        #[derive(Clone, Copy)]
        #[allow(non_camel_case_types)]
        enum Block { $($component),+ }
        $( $(
            #[doc = concat!("`", $name, "`")]
            pub const $counter: usize = block_base(Block::$component) + $local;
        )+ )+
        /// Counter names in the same order as the component blocks.
        pub const NAMES: &[&str] = &[$($($name),+),+];
        const _: () = { $($(assert!($counter < NAMES.len());)+)+ };
        #[cfg(test)]
        const INDICES: &[usize] = &[$($($counter),+),+];
    };
}

const fn block_base(block: Block) -> usize {
    let mut base = 0;
    let mut index = 0;
    while index < block as usize {
        base += BLOCKS[index].len();
        index += 1;
    }
    base
}

witness_blocks! {
    aircraft {
        AIRCRAFT_TICKS = 0 => "aircraft.ticks",
        AIRCRAFT_SERVICES = 1 => "aircraft.services",
        AIRCRAFT_ENTRIES = 2 => "aircraft.entries",
        AIRCRAFT_STATIONS = 3 => "aircraft.station_resolutions",
        AIRCRAFT_BYTES = 4 => "aircraft.observation_bytes",
        AIRCRAFT_DISASTER_ENTRIES = 5 => "aircraft.disaster_entries",
    }
    common_action2 {
        ACTION2_BINARY = 0 => "common_action2.binary",
        ACTION2_ERROR = 1 => "common_action2.error",
        ACTION2_INDIRECT = 2 => "common_action2.indirect",
        ACTION2_LINEAR = 3 => "common_action2.linear",
        ACTION2_PROCEDURE = 4 => "common_action2.procedure",
        ACTION2_RESEED = 5 => "common_action2.reseed",
        ACTION2_STORAGE = 6 => "common_action2.storage",
    }
    engine {
        ENGINE_SYNC = 0 => "engine.sync",
        ENGINE_RETIRE = 1 => "engine.retire",
        ENGINE_NEVER_EXPIRE = 2 => "engine.never_expire",
        ENGINE_CUTOFF = 3 => "engine.cutoff",
    }
    generation {
        GENERATION_INITIALIZE = 0 => "generation.initialize",
        GENERATION_FIX_SLOPES = 1 => "generation.fix_slopes",
        GENERATION_WATERING = 2 => "generation.watering",
        GENERATION_ORIGINAL = 3 => "generation.original",
        GENERATION_TGP = 4 => "generation.tgp",
        GENERATION_FLAT = 5 => "generation.flat",
        GENERATION_LOAD_FAILURE = 6 => "generation.load_failure",
        GENERATION_DESERT = 7 => "generation.desert",
        GENERATION_RAINFOREST = 8 => "generation.rainforest",
        GENERATION_SNOW = 9 => "generation.snow",
        GENERATION_COVERAGE_EDGE = 10 => "generation.coverage_edge",
        GENERATION_TEMPLATE_NE = 11 => "generation.template_ne",
        GENERATION_TEMPLATE_SE = 12 => "generation.template_se",
        GENERATION_TEMPLATE_SW = 13 => "generation.template_sw",
        GENERATION_TEMPLATE_NW = 14 => "generation.template_nw",
        GENERATION_LONG_ATTEMPT = 15 => "generation.long_attempt",
        GENERATION_SHORT_ATTEMPT = 16 => "generation.short_attempt",
        GENERATION_FLOW_RECURSE = 17 => "generation.flow_recurse",
        GENERATION_SEA_EDGE = 18 => "generation.sea_edge",
        GENERATION_SEA_CUTOFF = 19 => "generation.sea_cutoff",
        GENERATION_SEA_FLATTEN = 20 => "generation.sea_flatten",
        GENERATION_LAKE = 21 => "generation.lake",
        GENERATION_WETLAND = 22 => "generation.wetland",
        GENERATION_WETLAND_TREES = 23 => "generation.wetland_trees",
        GENERATION_YAPF_FOUND = 24 => "generation.yapf_found",
        GENERATION_YAPF_LIMIT = 25 => "generation.yapf_limit",
        GENERATION_YAPF_OPEN_UPDATE = 26 => "generation.yapf_open_update",
        GENERATION_WIDEN = 27 => "generation.widen",
        GENERATION_WIDEN_TERRAFORM = 28 => "generation.widen_terraform",
        GENERATION_WIDEN_SLOPE = 29 => "generation.widen_slope",
        GENERATION_HEIGHTMAP_CCW = 30 => "generation.heightmap_ccw",
        GENERATION_HEIGHTMAP_CW = 31 => "generation.heightmap_cw",
    }
    ground {
        GROUND_RAIL_POWER = 0 => "ground.rail_power",
        GROUND_RAIL_WEIGHT = 1 => "ground.rail_weight",
        GROUND_ACCELERATE = 2 => "ground.accelerate",
        GROUND_BRAKE = 3 => "ground.brake",
        GROUND_DEPOT = 4 => "ground.depot",
        GROUND_CRASH = 5 => "ground.crash",
        GROUND_SPEED = 6 => "ground.speed",
    }
    house {
        HOUSE = 0 => "house.stage",
        HOUSE_COMPLETE = 1 => "house.complete",
        HOUSE_LIFT_START = 2 => "house.lift_start",
        HOUSE_LIFT_STOP = 3 => "house.lift_stop",
        HOUSE_BINOMIAL = 4 => "house.binomial",
        HOUSE_REBUILD = 5 => "house.rebuild",
        HOUSE_REPLACE = 6 => "house.replace",
        HOUSE_CLEAR_AUTO = 7 => "house.clear_auto",
        HOUSE_CLEAR_REFUSED = 8 => "house.clear_refused",
        HOUSE_CLEAR_EXECUTE = 9 => "house.clear_execute",
        HOUSE_AUTOSLOPE = 10 => "house.autoslope",
        HOUSE_PLACE = 11 => "house.place",
        HOUSE_PLACE_ERROR = 12 => "house.place_error",
        HOUSE_PROTECTED = 13 => "house.protected",
    }
    industry_resolver {
        INDUSTRY_RESOLVER_VARIABLE = 0 => "industry_resolver.variable",
        INDUSTRY_RESOLVER_TILE_VARIABLE = 1 => "industry_resolver.tile_variable",
        INDUSTRY_RESOLVER_COUNT = 2 => "industry_resolver.count",
        INDUSTRY_RESOLVER_FILTERED_COUNT = 3 => "industry_resolver.filtered_count",
        INDUSTRY_RESOLVER_LOCATION = 4 => "industry_resolver.location",
        INDUSTRY_RESOLVER_ROOT = 5 => "industry_resolver.root",
        INDUSTRY_RESOLVER_TILE_ROOT = 6 => "industry_resolver.tile_root",
        INDUSTRY_RESOLVER_TOWN = 7 => "industry_resolver.town",
        INDUSTRY_RESOLVER_PROBABILITY = 8 => "industry_resolver.probability",
        INDUSTRY_RESOLVER_REFUSAL = 9 => "industry_resolver.refusal",
    }
    landscape {
        LANDSCAPE = 0 => "landscape.snow_start",
        LANDSCAPE_SNOW_CHANGE = 1 => "landscape.snow_change",
        LANDSCAPE_SNOW_CLEAR = 2 => "landscape.snow_clear",
        LANDSCAPE_FIELD_FENCE = 3 => "landscape.field_fence",
        LANDSCAPE_FIELD_CYCLE = 4 => "landscape.field_cycle",
        LANDSCAPE_FIELD_ORPHAN = 5 => "landscape.field_orphan",
        LANDSCAPE_RAIL_GROUND = 6 => "landscape.rail_ground",
        LANDSCAPE_ROADSIDE = 7 => "landscape.roadside",
        LANDSCAPE_ROAD_WORK_START = 8 => "landscape.road_work_start",
        LANDSCAPE_ROAD_WORK_END = 9 => "landscape.road_work_end",
        LANDSCAPE_ROAD_REMOVE = 10 => "landscape.road_remove",
        LANDSCAPE_DRY_COAST = 11 => "landscape.dry_coast",
        LANDSCAPE_DRY_RAIL = 12 => "landscape.dry_rail",
        LANDSCAPE_DRY_TREE = 13 => "landscape.dry_tree",
        LANDSCAPE_HALF_RAIL_REMOVE = 14 => "landscape.half_rail_remove",
        LANDSCAPE_HALF_RAIL = 15 => "landscape.half_rail",
    }
    landscape_cmd {
        LANDSCAPE_CMD_RECURSIVE = 0 => "landscape_cmd.recursive",
        LANDSCAPE_CMD_TWO_PASS = 1 => "landscape_cmd.two_pass",
        LANDSCAPE_CMD_INDIRECT = 2 => "landscape_cmd.indirect",
        LANDSCAPE_CMD_PARTIAL = 3 => "landscape_cmd.partial",
    }
    linkgraph {
        LINKGRAPH_RESTRICT = 0 => "linkgraph.restrict",
    }
    movement {
        MOVE_PIXEL_Z = 0 => "movement.pixel_z",
        MOVE_TRACK_RAIL = 1 => "movement.track_rail",
        MOVE_COAST = 2 => "movement.coast",
        MOVE_LOCK = 3 => "movement.lock",
        MOVE_SHIP_DEPOT = 4 => "movement.ship_depot",
        MOVE_TRAIN_DEPOT_ENTER_0 = 5 => "movement.train_depot_enter_0",
        MOVE_TRAIN_DEPOT_ENTER_1 = 6 => "movement.train_depot_enter_1",
        MOVE_TRAIN_DEPOT_ENTER_2 = 7 => "movement.train_depot_enter_2",
        MOVE_TRAIN_DEPOT_LEAVE_0 = 8 => "movement.train_depot_leave_0",
        MOVE_TRAIN_DEPOT_LEAVE_1 = 9 => "movement.train_depot_leave_1",
        MOVE_TRAIN_DEPOT_LEAVE_2 = 10 => "movement.train_depot_leave_2",
        MOVE_ROAD_DEPOT_ENTER_0 = 11 => "movement.road_depot_enter_0",
        MOVE_ROAD_DEPOT_ENTER_1 = 12 => "movement.road_depot_enter_1",
        MOVE_ROAD_DEPOT_ENTER_2 = 13 => "movement.road_depot_enter_2",
        MOVE_ROAD_DEPOT_ENTER_3 = 14 => "movement.road_depot_enter_3",
        MOVE_STATION_STOP = 15 => "movement.station_stop",
        MOVE_STATION_SLOW = 16 => "movement.station_slow",
        MOVE_TRAIN_TUNNEL_ENTER = 17 => "movement.train_tunnel_enter",
        MOVE_TRAIN_TUNNEL_EXIT = 18 => "movement.train_tunnel_exit",
        MOVE_TRAIN_TUNNEL_SOUND = 19 => "movement.train_tunnel_sound",
        MOVE_ROAD_BRIDGE_ENTER = 20 => "movement.road_bridge_enter",
        MOVE_ROAD_BRIDGE_EXIT = 21 => "movement.road_bridge_exit",
        MOVE_BRIDGE_UP = 22 => "movement.bridge_up",
        MOVE_BRIDGE_DOWN = 23 => "movement.bridge_down",
        MOVE_TRAIN_TUNNEL_ENTER_0 = 24 => "movement.train_tunnel_enter_0",
        MOVE_TRAIN_TUNNEL_ENTER_1 = 25 => "movement.train_tunnel_enter_1",
        MOVE_TRAIN_TUNNEL_ENTER_2 = 26 => "movement.train_tunnel_enter_2",
        MOVE_TRAIN_TUNNEL_ENTER_3 = 27 => "movement.train_tunnel_enter_3",
        MOVE_TRAIN_TUNNEL_EXIT_0 = 28 => "movement.train_tunnel_exit_0",
        MOVE_TRAIN_TUNNEL_EXIT_1 = 29 => "movement.train_tunnel_exit_1",
        MOVE_TRAIN_TUNNEL_EXIT_2 = 30 => "movement.train_tunnel_exit_2",
        MOVE_TRAIN_TUNNEL_EXIT_3 = 31 => "movement.train_tunnel_exit_3",
        MOVE_RAIL_ENTER = 32 => "movement.rail_enter",
        MOVE_RAIL_ENTER_INDEXED = 33 => "movement.rail_enter_indexed",
        MOVE_RAIL_ENTER_ON_TILE = 34 => "movement.rail_enter_on_tile",
    }
    object {
        OBJECT_BUILD = 0 => "object.build",
        OBJECT_CLEAR = 1 => "object.clear",
        OBJECT_HQ_GROW = 2 => "object.hq_grow",
        OBJECT_HQ_RELOCATE = 3 => "object.hq_relocate",
        OBJECT_AREA = 4 => "object.area",
        OBJECT_AUTOSLOPE = 5 => "object.autoslope",
        OBJECT_OWNER = 6 => "object.owner",
        OBJECT_COLOURS = 7 => "object.colours",
        OBJECT_CARGO = 8 => "object.cargo",
        OBJECT_HQ_PASS = 9 => "object.hq_pass",
        OBJECT_HQ_MAIL = 10 => "object.hq_mail",
        OBJECT_LIGHTHOUSE = 11 => "object.lighthouse",
        OBJECT_TRANSMITTER = 12 => "object.transmitter",
        OBJECT_GENERATE = 13 => "object.generate",
        OBJECT_SLOPE_CALLBACK = 14 => "object.slope_callback",
        OBJECT_BUILD_ABOVE = 15 => "object.build_above",
    }
    occupancy {
        OCCUPANCY_INSERT = 0 => "occupancy.insert",
        OCCUPANCY_SAME = 1 => "occupancy.same_bucket",
        OCCUPANCY_REMOVE = 2 => "occupancy.remove",
        OCCUPANCY_RESET = 3 => "occupancy.reset",
        OCCUPANCY_NEAR = 4 => "occupancy.near",
    }
    rail {
        RAIL_CHOOSE = 0 => "rail.choose",
        RAIL_REVERSE = 1 => "rail.reverse",
        RAIL_DEPOT = 2 => "rail.depot",
        RAIL_SAFE = 3 => "rail.safe",
        RAIL_CACHED = 4 => "rail.cached",
        RAIL_UNCACHED = 5 => "rail.uncached",
        RAIL_PARTIAL_PATHS = 6 => "rail.partial_paths",
        RAIL_BOUNDED_DEPOT = 7 => "rail.bounded_depot",
        RAIL_FOUND = 8 => "rail.found",
        RAIL_ALLOW90 = 9 => "rail.allow90",
        RAIL_FORBID90 = 10 => "rail.forbid90",
        RAIL_CACHE_FLUSHES = 11 => "rail.cache_flushes",
        RAIL_RESERVE_ATTEMPTS = 12 => "rail.reserve_attempts",
        RAIL_TARGET_BUSY = 13 => "rail.target_busy",
        RAIL_RESERVE_SUCCESS = 14 => "rail.reserve_success",
        RAIL_ROLLBACK = 15 => "rail.rollback",
        RAIL_INVALIDATIONS = 16 => "rail.invalidations",
        RAIL_REVERSE_CHOSEN = 17 => "rail.reverse_chosen",
        RAIL_DEPOT_FOUND = 18 => "rail.depot_found",
        RAIL_SAFE_FOUND = 19 => "rail.safe_found",
        RAIL_LIMIT_STOPS = 20 => "rail.limit_stops",
        RAIL_SIGNALS_RED = 21 => "rail.signals_red",
        RAIL_SIGNALS_RESTORED = 22 => "rail.signals_restored",
    }
    road {
        ROAD_TICKS = 0 => "road.ticks",
        ROAD_SERVICES = 1 => "road.services",
        ROAD_VISITORS = 2 => "road.visitors",
        ROAD_ENTRIES = 3 => "road.entries",
    }
    settings {
        SETTINGS_CONSISTS = 0 => "settings.consists",
        SETTINGS_SERVICE_DEFAULTS = 1 => "settings.service_defaults",
        SETTINGS_SERVICE_VEHICLE = 2 => "settings.service_vehicle",
        SETTINGS_SERVICE_TYPE = 3 => "settings.service_type",
        SETTINGS_TRAIN_ACCELERATION = 4 => "settings.train_acceleration",
        SETTINGS_ROAD_ACCELERATION = 5 => "settings.road_acceleration",
        SETTINGS_SLOPE = 6 => "settings.slope",
        SETTINGS_NOISE = 7 => "settings.noise",
        SETTINGS_ROAD_SIDE_REFUSED = 8 => "settings.road_side_refused",
        SETTINGS_EDGES_VOID = 9 => "settings.edges_void",
        SETTINGS_EDGES_WATER = 10 => "settings.edges_water",
        SETTINGS_DYNAMIC_REFUSED = 11 => "settings.dynamic_refused",
        SETTINGS_HEIGHT_REFUSED = 12 => "settings.height_refused",
        SETTINGS_CATCHMENT = 13 => "settings.catchment",
        SETTINGS_TIMEKEEPING_EDITOR = 14 => "settings.timekeeping_editor",
        SETTINGS_MINUTES_CLAMPED = 15 => "settings.minutes_clamped",
        SETTINGS_COMMAND_REFUSED = 16 => "settings.command_refused",
        SETTINGS_COMMAND = 17 => "settings.command",
        SETTINGS_COMPANY_COMMAND = 18 => "settings.company_command",
    }
    ship_yapf {
        SHIP_YAPF_REGION_NODES = 0 => "ship_yapf.region_nodes",
        SHIP_YAPF_TRACK_NODES = 1 => "ship_yapf.track_nodes",
        SHIP_YAPF_RETRIES = 2 => "ship_yapf.retries",
        SHIP_YAPF_TRACK_LIMITS = 3 => "ship_yapf.track_limits",
        SHIP_YAPF_LOST = 4 => "ship_yapf.lost",
        SHIP_YAPF_RANDOM_DRAWS = 5 => "ship_yapf.random_draws",
        SHIP_YAPF_REGION_LIMITS = 6 => "ship_yapf.region_limits",
    }
    station {
        STATION_STALE_RESTRICT = 0 => "station.stale_restrict",
    }
    town {
        TOWN_PLACEMENT = 0 => "town.placement",
        TOWN_GROWTH = 1 => "town.growth",
        TOWN_GENERATED = 2 => "town.generated",
        TOWN_COAST = 3 => "town.coast",
        TOWN_MANUAL = 4 => "town.manual",
        TOWN_DEITY = 5 => "town.deity",
        TOWN_EDITOR = 6 => "town.editor",
        TOWN_DUPLICATE = 7 => "town.duplicate",
        TOWN_RETRY = 8 => "town.retry",
        TOWN_RENAME = 9 => "town.rename",
        TOWN_NAME_DUPLICATE = 10 => "town.name_duplicate",
        TOWN_GRID = 11 => "town.grid",
        TOWN_NAME_SET = 12 => "town.name_set",
        TOWN_NO_CITIES = 13 => "town.no_cities",
    }
    town_command {
        TOWN_COMMAND_ACTION = 0 => "town_command.action",
        TOWN_COMMAND_DELETE = 1 => "town_command.delete",
        TOWN_COMMAND_DELETE_BRIDGE = 2 => "town_command.delete_bridge",
        TOWN_COMMAND_DELETE_OILRIG = 3 => "town_command.delete_oilrig",
        TOWN_COMMAND_DESTRUCT = 4 => "town_command.destruct",
        TOWN_COMMAND_OBJECT_DETACH = 5 => "town_command.object_detach",
        TOWN_COMMAND_OBJECT_REHOME = 6 => "town_command.object_rehome",
        TOWN_COMMAND_STATUE = 7 => "town_command.statue",
    }
    train {
        TRAIN_TICK_FIRST = 0 => "train.tick_first",
        TRAIN_TICK_SECOND = 1 => "train.tick_second",
        TRAIN_REVERSAL = 2 => "train.reversal",
        TRAIN_DEPOT_START = 3 => "train.depot_start",
        TRAIN_RED_ONEWAY = 4 => "train.red_oneway",
        TRAIN_STUCK_RETRY = 5 => "train.stuck_retry",
        TRAIN_STUCK_REVERSE = 6 => "train.stuck_reverse",
        TRAIN_CROSS_BAR = 7 => "train.cross_bar",
        TRAIN_CROSS_UNBAR = 8 => "train.cross_unbar",
        TRAIN_COLLISION = 9 => "train.collision",
        TRAIN_CRASH_DELETE = 10 => "train.crash_delete",
        TRAIN_FIRST_TILE_RAIL = 11 => "train.first_tile_rail",
        TRAIN_WORMHOLE_EXIT = 12 => "train.wormhole_exit",
        TRAIN_CONTROLLER_EXTENSION = 13 => "train.controller_extension",
        TRAIN_EXTENSION_FAIL = 14 => "train.extension_fail",
        TRAIN_EXTENSION_ROLLBACK = 15 => "train.extension_rollback",
        TRAIN_FREE_PATH = 16 => "train.free_path",
        TRAIN_CHOOSE_TRACK = 17 => "train.choose_track",
        TRAIN_ORDER_LOOKAHEAD = 18 => "train.order_lookahead",
        TRAIN_ORDER_RESTORE = 19 => "train.order_restore",
    }
    vehicle_transactions {
        VT_CLONE_JOIN_SELL = 0 => "vehicle_transactions.clone_join_sell",
        VT_RAIL_DUAL_HEADS = 1 => "vehicle_transactions.rail_dual_heads",
        VT_RAIL_FRONT_TRASHED = 2 => "vehicle_transactions.rail_front_trashed",
        VT_RAIL_HEAD_TRANSFER = 3 => "vehicle_transactions.rail_head_transfer",
        VT_RAIL_MOVE_RESTORE = 4 => "vehicle_transactions.rail_move_restore",
        VT_RAIL_MULTIHEAD = 5 => "vehicle_transactions.rail_multihead",
        VT_RAIL_NEW_FRONT = 6 => "vehicle_transactions.rail_new_front",
        VT_RAIL_NORMALIZE = 7 => "vehicle_transactions.rail_normalize",
        VT_RAIL_SELL_RESTORE = 8 => "vehicle_transactions.rail_sell_restore",
        VT_RAIL_SELL_TRANSFER = 9 => "vehicle_transactions.rail_sell_transfer",
        VT_RAIL_WAGON_JOIN = 10 => "vehicle_transactions.rail_wagon_join",
    }
    vehicle_visits {
        VISITS_AIRCRAFT_MAIL = 0 => "vehicle_visits.aircraft_mail",
        VISITS_AUTOREFIT = 1 => "vehicle_visits.autorefit",
        VISITS_BEGIN_LOADING = 2 => "vehicle_visits.begin_loading",
        VISITS_CONDITIONAL_BRANCH = 3 => "vehicle_visits.conditional_branch",
        VISITS_DEPOT = 4 => "vehicle_visits.depot",
        VISITS_DEPOT_HALT = 5 => "vehicle_visits.depot_halt",
        VISITS_DEPOT_REFIT = 6 => "vehicle_visits.depot_refit",
        VISITS_FULL_LOAD_INCREASE = 7 => "vehicle_visits.full_load_increase",
        VISITS_GRAPH_JOIN = 8 => "vehicle_visits.graph_join",
        VISITS_GRAPH_MERGE_FIRST = 9 => "vehicle_visits.graph_merge_first",
        VISITS_GRAPH_MERGE_SECOND = 10 => "vehicle_visits.graph_merge_second",
        VISITS_GRAPH_NEW = 11 => "vehicle_visits.graph_new",
        VISITS_LEAVE_EMPTY = 12 => "vehicle_visits.leave_empty",
        VISITS_LEAVE_LOADED = 13 => "vehicle_visits.leave_loaded",
        VISITS_LOADING_DEPART = 14 => "vehicle_visits.loading_depart",
        VISITS_MERGE_BLOCKED = 15 => "vehicle_visits.merge_blocked",
        VISITS_REFIT = 16 => "vehicle_visits.refit",
        VISITS_RESERVATION = 17 => "vehicle_visits.reservation",
        VISITS_RESET_REFIT = 18 => "vehicle_visits.reset_refit",
    }
    water_cmd {
        WATER_CMD_OWNER = 0 => "water_cmd.owner",
    }
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static COUNTS: [AtomicU64; NAMES.len()] = [const { AtomicU64::new(0) }; NAMES.len()];

/// Whether counters are on; lets a site skip work that only feeds counters.
#[inline]
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Add `amount` to counter `index` when witnesses are enabled.
#[inline]
pub fn add(index: usize, amount: u64) {
    if ENABLED.load(Ordering::Relaxed) {
        COUNTS[index].fetch_add(amount, Ordering::Relaxed);
    }
}

/// Count one hit of branch `index`.
#[inline]
pub fn hit(index: usize) {
    add(index, 1);
}

/// Count one crossing before evaluating `$call`.
macro_rules! counted {
    (before $calls:ident, $call:expr) => {{
        $crate::witness::hit($crate::witness::$calls);
        $call
    }};
}
pub(crate) use counted;

/// Turn every counter on; called once at static initialization.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_witness_enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

/// Name of counter `index` (UTF-8, not NUL-terminated, static lifetime) and its
/// length; null past the last counter.
///
/// # Safety
/// `length` is a writable `usize` for this call only.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_witness_name(index: usize, length: *mut usize) -> *const u8 {
    NAMES.get(index).map_or(std::ptr::null(), |name| {
        // SAFETY: Caller supplies a writable output for this call.
        unsafe { length.write(name.len()) };
        name.as_ptr()
    })
}

/// Current count of counter `index`, which must be below the name count.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_witness_count(index: usize) -> u64 {
    COUNTS[index].load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_do_not_overlap() {
        // Every local index is consecutive inside its block; all blocks together
        // cover the dense counter array exactly once, with no overlaps or holes.
        assert_eq!(INDICES, (0..NAMES.len()).collect::<Vec<_>>());
        let prefixes: Vec<_> = BLOCKS
            .iter()
            .map(|block| block[0].split_once('.').unwrap().0)
            .collect();
        assert!(prefixes.windows(2).all(|pair| pair[0] < pair[1]));
        for (block, prefix) in BLOCKS.iter().zip(prefixes) {
            assert!(
                block
                    .iter()
                    .all(|name| name.split_once('.').unwrap().0 == prefix)
            );
        }
    }

    #[test]
    fn names_are_unique_and_exported() {
        let unique: std::collections::BTreeSet<_> = NAMES.iter().collect();
        assert_eq!(unique.len(), NAMES.len());
        for (index, name) in NAMES.iter().enumerate() {
            let mut length = 0;
            let pointer = unsafe { openttd_rust_witness_name(index, &raw mut length) };
            assert_eq!(length, name.len());
            // SAFETY: The export supplies static readable bytes of this length.
            assert_eq!(
                unsafe { std::slice::from_raw_parts(pointer, length) },
                name.as_bytes()
            );
        }
        let mut length = 0;
        assert!(unsafe { openttd_rust_witness_name(NAMES.len(), &raw mut length) }.is_null());
    }
}
