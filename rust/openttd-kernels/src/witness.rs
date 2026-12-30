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
        MOVE_ROAD_STOP_ADMIT = 17 => "movement.road_stop_admit",
        MOVE_ROAD_STOP_REFUSE = 18 => "movement.road_stop_refuse",
        MOVE_TRAIN_TUNNEL_ENTER = 19 => "movement.train_tunnel_enter",
        MOVE_TRAIN_TUNNEL_EXIT = 20 => "movement.train_tunnel_exit",
        MOVE_TRAIN_TUNNEL_SOUND = 21 => "movement.train_tunnel_sound",
        MOVE_ROAD_BRIDGE_ENTER = 22 => "movement.road_bridge_enter",
        MOVE_ROAD_BRIDGE_EXIT = 23 => "movement.road_bridge_exit",
        MOVE_BRIDGE_UP = 24 => "movement.bridge_up",
        MOVE_BRIDGE_DOWN = 25 => "movement.bridge_down",
        MOVE_TRAIN_TUNNEL_ENTER_0 = 26 => "movement.train_tunnel_enter_0",
        MOVE_TRAIN_TUNNEL_ENTER_1 = 27 => "movement.train_tunnel_enter_1",
        MOVE_TRAIN_TUNNEL_ENTER_2 = 28 => "movement.train_tunnel_enter_2",
        MOVE_TRAIN_TUNNEL_ENTER_3 = 29 => "movement.train_tunnel_enter_3",
        MOVE_TRAIN_TUNNEL_EXIT_0 = 30 => "movement.train_tunnel_exit_0",
        MOVE_TRAIN_TUNNEL_EXIT_1 = 31 => "movement.train_tunnel_exit_1",
        MOVE_TRAIN_TUNNEL_EXIT_2 = 32 => "movement.train_tunnel_exit_2",
        MOVE_TRAIN_TUNNEL_EXIT_3 = 33 => "movement.train_tunnel_exit_3",
        MOVE_RAIL_ENTER = 34 => "movement.rail_enter",
        MOVE_RAIL_ENTER_INDEXED = 35 => "movement.rail_enter_indexed",
        MOVE_RAIL_ENTER_ON_TILE = 36 => "movement.rail_enter_on_tile",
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
    rail_cmd {
        RAIL_CMD_BUILD_RAIL = 0 => "rail_cmd.build_rail",
        RAIL_CMD_BUILD_NOT_PLAIN = 1 => "rail_cmd.build_not_plain",
        RAIL_CMD_BUILD_REMOVE_SIGNALS = 2 => "rail_cmd.build_remove_signals",
        RAIL_CMD_BUILD_CONVERT = 3 => "rail_cmd.build_convert",
        RAIL_CMD_BUILD_CROSSING = 4 => "rail_cmd.build_crossing",
        RAIL_CMD_BUILD_CLEAR = 5 => "rail_cmd.build_clear",
        RAIL_CMD_REMOVE_RAIL = 6 => "rail_cmd.remove_rail",
        RAIL_CMD_REMOVE_CROSSING = 7 => "rail_cmd.remove_crossing",
        RAIL_CMD_REMOVE_SIGNAL_CHARGE = 8 => "rail_cmd.remove_signal_charge",
        RAIL_CMD_REMOVE_DIAGONAL_CROSSING = 9 => "rail_cmd.remove_diagonal_crossing",
        RAIL_CMD_DRAG_BUILD = 10 => "rail_cmd.drag_build",
        RAIL_CMD_DRAG_REMOVE = 11 => "rail_cmd.drag_remove",
        RAIL_CMD_DRAG_OBSTACLE = 12 => "rail_cmd.drag_obstacle",
        RAIL_CMD_DEPOT_BUILD = 13 => "rail_cmd.depot_build",
        RAIL_CMD_DEPOT_ROTATE = 14 => "rail_cmd.depot_rotate",
        RAIL_CMD_SIGNAL_BUILD = 15 => "rail_cmd.signal_build",
        RAIL_CMD_SIGNAL_CONVERT = 16 => "rail_cmd.signal_convert",
        RAIL_CMD_SIGNAL_VARIANT = 17 => "rail_cmd.signal_variant",
        RAIL_CMD_SIGNAL_CYCLE_TYPE = 18 => "rail_cmd.signal_cycle_type",
        RAIL_CMD_SIGNAL_CYCLE_SIDE = 19 => "rail_cmd.signal_cycle_side",
        RAIL_CMD_SIGNAL_COPY = 20 => "rail_cmd.signal_copy",
        RAIL_CMD_SIGNAL_PBS_STATE = 21 => "rail_cmd.signal_pbs_state",
        RAIL_CMD_SIGNAL_RESERVE = 22 => "rail_cmd.signal_reserve",
        RAIL_CMD_SIGNAL_DRAG = 23 => "rail_cmd.signal_drag",
        RAIL_CMD_SIGNAL_DRAG_REMOVE = 24 => "rail_cmd.signal_drag_remove",
        RAIL_CMD_SIGNAL_MINIMISE = 25 => "rail_cmd.signal_minimise",
        RAIL_CMD_SIGNAL_AUTOFILL = 26 => "rail_cmd.signal_autofill",
        RAIL_CMD_SIGNAL_WORMHOLE = 27 => "rail_cmd.signal_wormhole",
        RAIL_CMD_SIGNAL_REMOVE = 28 => "rail_cmd.signal_remove",
        RAIL_CMD_CONVERT_RAIL = 29 => "rail_cmd.convert_rail",
        RAIL_CMD_CONVERT_DEPOT = 30 => "rail_cmd.convert_depot",
        RAIL_CMD_CONVERT_WORMHOLE = 31 => "rail_cmd.convert_wormhole",
        RAIL_CMD_CONVERT_STATION_CROSSING = 32 => "rail_cmd.convert_station_crossing",
        RAIL_CMD_CONVERT_REROUTE = 33 => "rail_cmd.convert_reroute",
        RAIL_CMD_CLEAR_RAIL = 34 => "rail_cmd.clear_rail",
        RAIL_CMD_CLEAR_DEPOT = 35 => "rail_cmd.clear_depot",
        RAIL_CMD_OWNER_TRANSFER = 36 => "rail_cmd.owner_transfer",
        RAIL_CMD_OWNER_CLEAR = 37 => "rail_cmd.owner_clear",
        RAIL_CMD_TERRAFORM_CORNER = 38 => "rail_cmd.terraform_corner",
        RAIL_CMD_TERRAFORM_DEPOT = 39 => "rail_cmd.terraform_depot",
        RAIL_CMD_BUILD_ABOVE_CLEAR = 40 => "rail_cmd.build_above_clear",
    }
    road {
        ROAD_TICKS = 0 => "road.ticks",
        ROAD_SERVICES = 1 => "road.services",
        ROAD_VISITORS = 2 => "road.visitors",
        ROAD_ENTRIES = 3 => "road.entries",
        ROAD_TRAM_BUILD = 4 => "road.tram_build",
        ROAD_TRAM_REFUSED = 5 => "road.tram_refused",
    }
    road_commands {
        ROAD_COMMANDS_TOWN_REMOVE = 0 => "road_commands.town_remove",
        ROAD_COMMANDS_REMOVE = 1 => "road_commands.remove",
        ROAD_COMMANDS_REMOVE_WORMHOLE = 2 => "road_commands.remove_wormhole",
        ROAD_COMMANDS_REMOVE_STOP = 3 => "road_commands.remove_stop",
        ROAD_COMMANDS_REMOVE_CROSSING = 4 => "road_commands.remove_crossing",
        ROAD_COMMANDS_SLOPE = 5 => "road_commands.slope",
        ROAD_COMMANDS_BUILD = 6 => "road_commands.build",
        ROAD_COMMANDS_ONEWAY = 7 => "road_commands.oneway",
        ROAD_COMMANDS_BUILD_CROSSING = 8 => "road_commands.build_crossing",
        ROAD_COMMANDS_BUILD_CLEAR = 9 => "road_commands.build_clear",
        ROAD_COMMANDS_BUILD_WORMHOLE = 10 => "road_commands.build_wormhole",
        ROAD_COMMANDS_BUILD_STOP = 11 => "road_commands.build_stop",
        ROAD_COMMANDS_BUILD_LONG = 12 => "road_commands.build_long",
        ROAD_COMMANDS_DRAG_OBSTACLE = 13 => "road_commands.drag_obstacle",
        ROAD_COMMANDS_REMOVE_LONG = 14 => "road_commands.remove_long",
        ROAD_COMMANDS_REMOVE_MONEY = 15 => "road_commands.remove_money",
        ROAD_COMMANDS_DEPOT_BUILD = 16 => "road_commands.depot_build",
        ROAD_COMMANDS_DEPOT_ROTATE = 17 => "road_commands.depot_rotate",
        ROAD_COMMANDS_DEPOT_REMOVE = 18 => "road_commands.depot_remove",
        ROAD_COMMANDS_CLEAR = 19 => "road_commands.clear",
        ROAD_COMMANDS_OWNER = 20 => "road_commands.owner",
        ROAD_COMMANDS_TERRAFORM = 21 => "road_commands.terraform",
        ROAD_COMMANDS_AUTOSLOPE = 22 => "road_commands.autoslope",
        ROAD_COMMANDS_CONVERT = 23 => "road_commands.convert",
        ROAD_COMMANDS_CONVERT_TILE = 24 => "road_commands.convert_tile",
        ROAD_COMMANDS_CONVERT_WORMHOLE = 25 => "road_commands.convert_wormhole",
        ROAD_COMMANDS_BUILD_ABOVE = 26 => "road_commands.build_above",
        ROAD_COMMANDS_FLOOD_WORKS = 27 => "road_commands.flood_works",
        ROAD_COMMANDS_NON_ROAD = 28 => "road_commands.non_road",
    }
    road_stop {
        ROAD_STOP_AFTER_LOAD = 0 => "road_stop.after_load",
        ROAD_STOP_CLEAR_HEAD = 1 => "road_stop.clear_head",
        ROAD_STOP_CLEAR_LAST = 2 => "road_stop.clear_last",
        ROAD_STOP_CLEAR_SPLIT = 3 => "road_stop.clear_split",
        ROAD_STOP_CLEAR_TAIL = 4 => "road_stop.clear_tail",
        ROAD_STOP_ENTER_BAY0 = 5 => "road_stop.enter_bay0",
        ROAD_STOP_ENTER_BAY1 = 6 => "road_stop.enter_bay1",
        ROAD_STOP_ENTER_DRIVE = 7 => "road_stop.enter_drive",
        ROAD_STOP_ENTER_REFUSED = 8 => "road_stop.enter_refused",
        ROAD_STOP_INTEGRITY = 9 => "road_stop.integrity",
        ROAD_STOP_LEAVE_BAY = 10 => "road_stop.leave_bay",
        ROAD_STOP_LEAVE_DRIVE = 11 => "road_stop.leave_drive",
        ROAD_STOP_MAKE_ALONE = 12 => "road_stop.make_alone",
        ROAD_STOP_MAKE_JOIN = 13 => "road_stop.make_join",
        ROAD_STOP_MAKE_MERGE = 14 => "road_stop.make_merge",
        ROAD_STOP_MAKE_PARENT = 15 => "road_stop.make_parent",
        ROAD_STOP_REBUILD = 16 => "road_stop.rebuild",
        ROAD_STOP_REBUILD_VEHICLE = 17 => "road_stop.rebuild_vehicle",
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
    signal {
        SIGNAL_UPDATES = 0 => "signal.updates",
        SIGNAL_TILES = 1 => "signal.tiles",
        SIGNAL_TRAIN = 2 => "signal.train",
        SIGNAL_DEPOT = 3 => "signal.depot",
        SIGNAL_SPLIT = 4 => "signal.split",
        SIGNAL_PBS = 5 => "signal.pbs",
        SIGNAL_MULTI_ENTER = 6 => "signal.multi_enter",
        SIGNAL_EXIT = 7 => "signal.exit",
        SIGNAL_GREEN_EXIT = 8 => "signal.green_exit",
        SIGNAL_STATION = 9 => "signal.station",
        SIGNAL_CROSSING = 10 => "signal.crossing",
        SIGNAL_WORMHOLE = 11 => "signal.wormhole",
        SIGNAL_RESERVED_SKIP = 12 => "signal.reserved_skip",
        SIGNAL_COMBO = 13 => "signal.combo",
        SIGNAL_PROPAGATE = 14 => "signal.propagate",
        SIGNAL_CHANGED = 15 => "signal.changed",
        SIGNAL_ENTRIES = 16 => "signal.entries",
        SIGNAL_OCCUPANCY_ACCESSORS = 17 => "signal.occupancy_accessors",
    }
    station {
        STATION_STALE_RESTRICT = 0 => "station.stale_restrict",
    }
    station_command {
        STATION_CMD_BUILD_RAIL = 0 => "station_command.build_rail",
        STATION_CMD_BUILD_ROAD = 1 => "station_command.build_road",
        STATION_CMD_BUILD_AIRPORT = 2 => "station_command.build_airport",
        STATION_CMD_REMOVE_AIRPORT = 3 => "station_command.remove_airport",
        STATION_CMD_BUILD_DOCK = 4 => "station_command.build_dock",
        STATION_CMD_REMOVE_DOCK = 5 => "station_command.remove_dock",
        STATION_CMD_BUILD_OILRIG = 6 => "station_command.build_oilrig",
        STATION_CMD_DELETE_OILRIG = 7 => "station_command.delete_oilrig",
        STATION_CMD_CHECK_DOCKING = 8 => "station_command.check_docking",
        STATION_CMD_RENAME = 9 => "station_command.rename",
        STATION_CMD_MOVE_NAME = 10 => "station_command.move_name",
        STATION_CMD_CHANGE_OWNER = 11 => "station_command.change_owner",
        STATION_CMD_CLEAR = 12 => "station_command.clear",
        STATION_CMD_TERRAFORM = 13 => "station_command.terraform",
        STATION_CMD_REMOVE_ROAD_TILE = 14 => "station_command.remove_road_tile",
        STATION_CMD_REMOVE_RAIL_AREA = 15 => "station_command.remove_rail_area",
        STATION_CMD_JOIN = 16 => "station_command.join",
        STATION_CMD_REUSE = 17 => "station_command.reuse",
        STATION_CMD_PARTIAL_RAIL = 18 => "station_command.partial_rail",
        STATION_CMD_BUILD_ABOVE = 19 => "station_command.build_above",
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
    tunnelbridge {
        TB_BUILD_BRIDGE = 0 => "tunnelbridge.build_bridge",
        TB_BUILD_TUNNEL = 1 => "tunnelbridge.build_tunnel",
        TB_REPLACE_BRIDGE = 2 => "tunnelbridge.replace_bridge",
        TB_NEW_BRIDGE = 3 => "tunnelbridge.new_bridge",
        TB_TUNNEL_TERRAFORM = 4 => "tunnelbridge.tunnel_terraform",
        TB_CLEAR_TUNNEL = 5 => "tunnelbridge.clear_tunnel",
        TB_CLEAR_BRIDGE = 6 => "tunnelbridge.clear_bridge",
        TB_OCCUPIED = 7 => "tunnelbridge.occupied",
        TB_OWNER = 8 => "tunnelbridge.change_owner",
        TB_AUTOSLOPE = 9 => "tunnelbridge.autoslope",
        TB_BUILD_ABOVE = 10 => "tunnelbridge.build_above",
        TB_DEITY = 11 => "tunnelbridge.deity",
        TB_TOWN_RATING = 12 => "tunnelbridge.town_rating",
        TB_AI_QUERY = 13 => "tunnelbridge.ai_query",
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
        WATER_CMD_RESTORE = 0 => "water_cmd.restore",
        WATER_CMD_DEPOT = 1 => "water_cmd.depot",
        WATER_CMD_REMOVE_DEPOT = 2 => "water_cmd.remove_depot",
        WATER_CMD_FORCE = 3 => "water_cmd.force",
        WATER_CMD_LOCK = 4 => "water_cmd.lock",
        WATER_CMD_REMOVE_LOCK = 5 => "water_cmd.remove_lock",
        WATER_CMD_CANAL = 6 => "water_cmd.canal",
        WATER_CMD_SKIP = 7 => "water_cmd.skip",
        WATER_CMD_CLEAR = 8 => "water_cmd.clear",
        WATER_CMD_OWNER = 9 => "water_cmd.owner",
        WATER_CMD_DESERT = 10 => "water_cmd.desert",
    }
    waypoint_command {
        WAYPOINT_AXIS_RAIL = 0 => "waypoint_command.axis_rail",
        WAYPOINT_AXIS_ROAD = 1 => "waypoint_command.axis_road",
        WAYPOINT_BUILD_RAIL = 2 => "waypoint_command.build_rail",
        WAYPOINT_BUILD_ROAD = 3 => "waypoint_command.build_road",
        WAYPOINT_BUILD_BUOY = 4 => "waypoint_command.build_buoy",
        WAYPOINT_REMOVE_BUOY = 5 => "waypoint_command.remove_buoy",
        WAYPOINT_BANKRUPT = 6 => "waypoint_command.bankrupt",
        WAYPOINT_REUSE = 7 => "waypoint_command.reuse",
        WAYPOINT_TIE = 8 => "waypoint_command.tie",
        WAYPOINT_RENAME = 9 => "waypoint_command.rename",
        WAYPOINT_MOVE_NAME = 10 => "waypoint_command.move_name",
        WAYPOINT_VALIDATE = 11 => "waypoint_command.validate",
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
