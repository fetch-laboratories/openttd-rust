/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared test-only service tables.
//!
//! Plain data only: each table is a `const` struct literal, so a test copies it and sets
//! the live entries it needs explicitly. No builders, macros, traits, defaults or behaviour.
//! An entry holds one of four kinds of value:
//! - a callback is the `unreachable{N}` stub of its arity, which only panics, except
//!   `COMMANDS.command_name`, which returns a fixed name;
//! - a table reference names the matching table of this file or its module's `TEST_TABLE`,
//!   so `&'static` chains are valid;
//! - a nested table literal follows the same rules;
//! - a scalar or pointer is zero, `false` or null. A test that reads one should set it;
//!   `train_reservation`'s rollback test still inherits `PBS.assertions`.
//!
//! Ten modules define their own `TEST_TABLE`. Nine keep it beside their tables' private
//! fields: `crate::engine_capabilities`, `crate::town::resolver`, `crate::cargo_registry`,
//! `crate::newgrf_loading`, `crate::newgrf_vehicle`, `crate::newgrf`,
//! `crate::linkgraph_schedule`, `crate::newgrf_spritegroup` and `crate::engine_loading`.
//! The tenth is `crate::station_lifecycle::TEST_TABLE`.

use std::ptr;

/// The stub for unused callbacks of 0 arguments; any call is a test error.
pub(crate) extern "C" fn unreachable0<R>() -> R {
    unreachable!("unexpected 0-argument service call")
}

/// The stub for unused callbacks of 1 argument; any call is a test error.
pub(crate) extern "C" fn unreachable1<A, R>(_: A) -> R {
    unreachable!("unexpected 1-argument service call")
}

/// The stub for unused callbacks of 2 arguments; any call is a test error.
pub(crate) extern "C" fn unreachable2<A, B, R>(_: A, _: B) -> R {
    unreachable!("unexpected 2-argument service call")
}

/// The stub for unused callbacks of 3 arguments; any call is a test error.
pub(crate) extern "C" fn unreachable3<A, B, C, R>(_: A, _: B, _: C) -> R {
    unreachable!("unexpected 3-argument service call")
}

/// The stub for unused callbacks of 4 arguments; any call is a test error.
pub(crate) extern "C" fn unreachable4<A, B, C, D, R>(_: A, _: B, _: C, _: D) -> R {
    unreachable!("unexpected 4-argument service call")
}

/// The stub for unused callbacks of 5 arguments; any call is a test error.
pub(crate) extern "C" fn unreachable5<A, B, C, D, E, R>(_: A, _: B, _: C, _: D, _: E) -> R {
    unreachable!("unexpected 5-argument service call")
}

/// The stub for unused callbacks of 6 arguments; any call is a test error.
pub(crate) extern "C" fn unreachable6<A, B, C, D, E, F, R>(
    _: A,
    _: B,
    _: C,
    _: D,
    _: E,
    _: F,
) -> R {
    unreachable!("unexpected 6-argument service call")
}

/// The stub for unused callbacks of 7 arguments; any call is a test error.
pub(crate) extern "C" fn unreachable7<A, B, C, D, E, F, G, R>(
    _: A,
    _: B,
    _: C,
    _: D,
    _: E,
    _: F,
    _: G,
) -> R {
    unreachable!("unexpected 7-argument service call")
}

/// The stub for unused callbacks of 9 arguments; any call is a test error.
pub(crate) extern "C" fn unreachable9<A, B, C, D, E, F, G, H, I, R>(
    _: A,
    _: B,
    _: C,
    _: D,
    _: E,
    _: F,
    _: G,
    _: H,
    _: I,
) -> R {
    unreachable!("unexpected 9-argument service call")
}

/// `crate::road_cmd::RoadCommandServices` with every callback unreachable.
pub(crate) const ROAD_COMMANDS: crate::road_cmd::RoadCommandServices =
    crate::road_cmd::RoadCommandServices {
        physics: &GROUND_VEHICLE,
        rail_commands: ptr::null(),
        town: ptr::null(),
        authority: ptr::null(),
        town_valid: unreachable1,
        set_town: unreachable2,
        extra_dynamite: unreachable0,
        make_depot: unreachable5,
        depot_exit: unreachable2,
    };

/// `crate::ground_vehicle::Services` with every callback unreachable.
pub(crate) const GROUND_VEHICLE: crate::ground_vehicle::Services =
    crate::ground_vehicle::Services {
        vehicle: &VEHICLE,
        road: &ROAD_LEAVES,
        assertions: false,
        capabilities: &crate::engine_capabilities::TEST_TABLE,
        cargo_weight: unreachable2,
        train_cargo_weight: unreachable2,
        rail_type: unreachable1,
        steepness: unreachable1,
        viewport: unreachable3,
        base_crash: unreachable2,
    };

/// `crate::vehicle::VehicleServices` with every callback unreachable.
pub(crate) const VEHICLE: crate::vehicle::VehicleServices = crate::vehicle::VehicleServices {
    base_viewport: unreachable1,
    can_allocate: unreachable1,
    destroy: unreachable1,
    engine: unreachable1,
    first_sprite: unreachable1,
    length_changed: unreachable1,
    maintenance: ptr::null(),
    newgrf: unreachable0,
    orders: unreachable0,
    pathfinding_result: unreachable2,
    play_leave_station_sound: unreachable1,
    play_sound: unreachable2,
    play_vehicle_sound: unreachable2,
    profit: unreachable1,
    profit_last_year: unreachable1,
    record_from_shell: unreachable1,
    set_cargo_subtype: unreachable2,
    set_cargo_type: unreachable2,
    set_colourmap: unreachable2,
    set_max_age: unreachable2,
    show_newgrf_vehicle_error: unreachable5,
    start_stop_dirty: unreachable1,
    update_delta: unreachable1,
    visits: unreachable0,
    write_breakdowns: unreachable2,
    write_calendar_service: unreachable2,
    write_economy_service: unreachable2,
    write_first_sprite: unreachable2,
    write_profit: unreachable2,
    write_reliability: unreachable2,
    write_sprite_seq: unreachable2,
    write_spritenum: unreachable2,
};

/// `crate::road::Leaves` with every callback unreachable.
pub(crate) const ROAD_LEAVES: crate::road::Leaves = crate::road::Leaves {
    build_road_context: unreachable1,
    ground: ptr::null(),
    shared: ptr::null(),
    vehicle: ptr::null(),
};

/// `crate::train::Leaves` naming the shared tables.
pub(crate) const TRAIN_LEAVES: crate::train::Leaves = crate::train::Leaves {
    capabilities: &crate::engine_capabilities::TEST_TABLE,
    physics: &GROUND_VEHICLE,
    vehicle: &VEHICLE,
};

/// `crate::ship_control::Leaves` with every callback unreachable.
pub(crate) const SHIP_LEAVES: crate::ship_control::Leaves = crate::ship_control::Leaves {
    next_depot: unreachable2,
    update_viewport: unreachable3,
    vehicle: &VEHICLE,
};

/// `crate::services::Services` with every callback unreachable.
pub(crate) const SHARED: crate::services::Services = crate::services::Services {
    // The entry's context and random draw.
    context: ptr::null_mut(),
    random: unreachable1,
    // Tables of other owners.
    command_post: unreachable0,
    company_identity: unreachable0,
    map: ptr::null(),
    movement: ptr::null(),
    newgrf_specs: ptr::null(),
    pbs_services: unreachable1,
    road_commands: unreachable0,
    road_stops: unreachable0,
    settings: ptr::null(),
    snow_line_support: crate::snow_line::Support {
        destroy: unreachable1,
    },
    station_catchment: unreachable0,
    station_commands: unreachable0,
    type_availability: unreachable0,
    water_services: unreachable0,
    // Companies.
    company_human: unreachable1,
    company_valid: unreachable1,
    current_company: unreachable0,
    local_company: unreachable0,
    next_company: unreachable1,
    set_local_company_id: unreachable1,
    // Game state and settings, read as values.
    autoslope: unreachable0,
    build_on_slopes: unreachable0,
    cargo_name: unreachable1,
    disaster_sound: unreachable0,
    forbid_90_deg: unreachable0,
    no_jetcrash: unreachable0,
    plane_crashes: unreachable0,
    plane_speed: unreachable0,
    recession: unreachable0,
    service_at_helipad: unreachable0,
    station_serve_neutral: unreachable0,
    tick_counter: unreachable0,
    // Map reads and writes.
    apply_foundation: unreachable2,
    bridge_speed: unreachable1,
    clear_bridge_middle: unreachable1,
    clear_ground: unreachable1,
    depot_index: unreachable1,
    industry_gfx: unreachable1,
    make_shore: unreachable1,
    make_snow: unreachable2,
    map_max_x: unreachable0,
    map_max_y: unreachable0,
    set_fence: unreachable3,
    set_tile_owner: unreachable2,
    set_tropic_zone: unreachable2,
    tile_max_z: unreachable1,
    tile_owner: unreachable1,
    tile_slope: unreachable1,
    tile_type: unreachable1,
    tile_valid: unreachable1,
    tile_z: unreachable1,
    town_index: unreachable1,
    tree_ground: unreachable1,
    tropic_zone: unreachable1,
    // Rail types.
    rail_type_acceleration_type: unreachable1,
    rail_type_badges: unreachable1,
    rail_type_compatible_railtypes: unreachable1,
    rail_type_cost_multiplier: unreachable1,
    rail_type_curve_speed: unreachable1,
    rail_type_flags: unreachable1,
    rail_type_info: unreachable1,
    rail_type_introduces_railtypes: unreachable1,
    rail_type_introduction_date: unreachable1,
    rail_type_introduction_required_railtypes: unreachable1,
    rail_type_label: unreachable1,
    rail_type_max_speed: unreachable1,
    rail_type_powered_railtypes: unreachable1,
    // Road.
    crossing_reserved: unreachable1,
    may_have_road: unreachable1,
    road_bits: unreachable3,
    road_powered: unreachable2,
    set_crossing_reserved: unreachable2,
    set_road_bits: unreachable3,
    set_road_directions: unreachable2,
    set_road_owner: unreachable3,
    set_road_type: unreachable3,
    // Stations and waypoints.
    base_station: unreachable1,
    bay_stop_direction: unreachable1,
    drive_through_axis: unreachable1,
    for_each_station: unreachable2,
    is_bay_stop: unreachable1,
    is_drive_through_stop: unreachable1,
    station_had_vehicle_of_type_field: unreachable1,
    station_index: unreachable1,
    station_type: unreachable1,
    waypoint_is_single_tile: unreachable1,
    // Towns.
    house_spec_get: unreachable1,
    town_by_id: unreachable1,
    town_count: unreachable0,
    town_next_id: unreachable1,
    town_owner: unreachable1,
    town_owner_by_id: unreachable1,
    // Vehicles.
    vehicle_next: unreachable1,
    // NewGRF files and callbacks.
    add_string_for_mapping: unreachable2,
    badge_set_grf_file: unreachable2,
    badge_set_local_id: unreachable2,
    badge_set_name: unreachable2,
    badge_set_sprite_group: unreachable3,
    copyable_badges: unreachable4,
    error_unknown_callback_result: unreachable3,
    get_badge: unreachable1,
    get_badge_variable_result: unreachable4,
    get_company_info: unreachable2,
    get_error_message_from_location_callback_result: unreachable6,
    grf_boolean_callback: unreachable3,
    grf_cargo_map: unreachable2,
    grf_file_airportspec_clear: unreachable1,
    grf_file_airportspec_get: unreachable2,
    grf_file_airportspec_make_unique: unreachable3,
    grf_file_airportspec_resize: unreachable2,
    grf_file_airportspec_shrink_to_fit: unreachable1,
    grf_file_airportspec_size: unreachable1,
    grf_file_airtspec_clear: unreachable1,
    grf_file_airtspec_get: unreachable2,
    grf_file_airtspec_make_unique: unreachable3,
    grf_file_airtspec_resize: unreachable2,
    grf_file_airtspec_shrink_to_fit: unreachable1,
    grf_file_airtspec_size: unreachable1,
    grf_file_at_or_null: unreachable1,
    grf_file_badge_list: unreachable2,
    grf_file_badge_list_size: unreachable1,
    grf_file_badge_map_find: unreachable3,
    grf_file_cargo_list: unreachable1,
    grf_file_cargo_list_assign: unreachable2,
    grf_file_cargo_list_is_fallback: unreachable1,
    grf_file_cargo_list_resize: unreachable3,
    grf_file_cargo_map_fill: unreachable2,
    grf_file_grf_features_set: unreachable2,
    grf_file_housespec_clear: unreachable1,
    grf_file_housespec_get: unreachable2,
    grf_file_housespec_make_unique: unreachable3,
    grf_file_housespec_resize: unreachable2,
    grf_file_housespec_shrink_to_fit: unreachable1,
    grf_file_housespec_size: unreachable1,
    grf_file_id: unreachable1,
    grf_file_name: unreachable1,
    grf_file_objectspec_get: unreachable2,
    grf_file_objectspec_size: unreachable1,
    grf_file_param_resize: unreachable2,
    grf_file_param_size: unreachable1,
    grf_file_railtype_list: unreachable1,
    grf_file_railtype_map: unreachable1,
    grf_file_roadstops_get: unreachable2,
    grf_file_roadstops_make_unique: unreachable2,
    grf_file_roadstops_resize: unreachable2,
    grf_file_roadstops_size: unreachable1,
    grf_file_roadtype_list: unreachable1,
    grf_file_roadtype_map: unreachable1,
    grf_file_set_cargo_list: unreachable3,
    grf_file_set_cargo_list_is_fallback: unreachable2,
    grf_file_set_cargo_map: unreachable3,
    grf_file_set_grf_version: unreachable2,
    grf_file_set_grfid: unreachable2,
    grf_file_set_param: unreachable3,
    grf_file_set_traininfo_vehicle_pitch: unreachable2,
    grf_file_set_traininfo_vehicle_width: unreachable2,
    grf_file_stations_get: unreachable2,
    grf_file_stations_make_unique: unreachable2,
    grf_file_stations_resize: unreachable2,
    grf_file_stations_size: unreachable1,
    grf_file_traininfo_vehicle_pitch: unreachable1,
    grf_file_traininfo_vehicle_width: unreachable1,
    grf_file_tramtype_list: unreachable1,
    grf_file_tramtype_map: unreachable1,
    grf_file_version: unreachable1,
    grf_parameter: unreachable2,
    grf_price_shift: unreachable2,
    nearby_tile_information: unreachable2,
    terrain_type: unreachable1,
    water_feature: unreachable1,
    water_feature_set_grffile: unreachable2,
    water_feature_set_group: unreachable2,
    // Native library operations.
    kdtree_partition: unreachable2,
    network_client_info: unreachable1,
    string_data: unreachable2,
    utf8_length: unreachable2,
    // Presentation: sound, dirty marks and cost animation.
    cost_animation: unreachable4,
    mark_dirty: unreachable1,
    mark_dirty_height: unreachable2,
    play_sound: unreachable2,
    play_tile_sound: unreachable3,
    screen_dirty: unreachable0,
    // Fatal and diagnostic paths.
    bad_variant_access: unreachable0,
    fatal_error: unreachable2,
    not_reached: unreachable0,
    yapf_rail_dump_state: unreachable2,
};

/// `crate::rail_cmd::RailCommandServices` with every callback unreachable.
pub(crate) const RAIL_COMMANDS: crate::rail_cmd::RailCommandServices =
    crate::rail_cmd::RailCommandServices {
        shared: ptr::null(),
        rail: ptr::null(),
        cost: ptr::null(),
        command: ptr::null(),
        signal: ptr::null(),
        train: ptr::null(),
        crossing_with_competitor: unreachable0,
        make_crossing: unreachable9,
        make_road: unreachable2,
        depot_available: unreachable0,
        new_depot: unreachable1,
        depot_name: unreachable1,
        delete_depot: unreachable1,
    };

/// `crate::services::CommandCostServices` with every callback unreachable.
pub(crate) const COMMAND_COSTS: crate::services::CommandCostServices =
    crate::services::CommandCostServices {
        construct: unreachable1,
        destroy: unreachable1,
        zero: unreachable1,
        error: unreachable2,
        expense_money: unreachable3,
        error_extra: unreachable3,
        error_param: unreachable3,
        add: unreachable2,
        move_cost: unreachable2,
        amount: unreachable2,
        success: unreachable1,
        error_message: unreachable1,
        money: unreachable1,
        expense: unreachable1,
        make_error: unreachable2,
        encode_owned_by: unreachable3,
        error_owner: unreachable2,
        set_encoded_message: unreachable2,
    };

/// `crate::town::Leaves` with every callback unreachable.
pub(crate) const TOWN_LEAVES: crate::town::Leaves = crate::town::Leaves {
    shared: &SHARED,
    map_log_x: unreachable0,
    environment: crate::services::EnvironmentServices {
        editor: unreachable0,
        freeform_edges: unreachable0,
    },
    climate: unreachable0,
    road_flags: unreachable1,
    house_availability: unreachable1,
    house_placement: unreachable1,
    house_population: unreachable1,
    house_flags: unreachable1,
    house_extra_flags: unreachable1,
    house_callbacks: unreachable1,
    road_info: unreachable1,
    resolve_owner: unreachable1,
    dirty_authority: unreachable1,
    dirty_town: unreachable1,
    terraform_price: unreachable0,
    set_road_town: unreachable2,
    exchange_company: unreachable1,
    house_class: unreachable1,
    make_house: unreachable4,
    update_virt: unreachable1,
    house_count: unreachable0,
    build_bridge: unreachable5,
    build_tunnel: unreachable3,
    assert_clear_house: unreachable1,
    houses: ptr::null(),
};

/// `crate::town::house::HouseServices` with every callback unreachable.
pub(crate) const HOUSES: crate::town::house::HouseServices = crate::town::house::HouseServices {
    cost: ptr::null(),
    commands: ptr::null(),
    authority: ptr::null(),
    entry: unreachable1,
    extra_flags: unreachable1,
    loop_tile: unreachable1,
    house_type: unreachable1,
    completed: unreachable1,
    protected: unreachable1,
    lift: unreachable1,
    construction: unreachable1,
    cache: unreachable1,
    age: unreachable1,
    processing: unreachable1,
    clean_type: unreachable1,
    town: unreachable1,
    loop_spec: unreachable1,
    animation_spec: unreachable1,
    new_spec: unreachable1,
    production: unreachable1,
    sprite_groups: unreachable1,
    removal: unreachable1,
    acceptance: unreachable1,
    watched: unreachable1,
    inc_construction: unreachable1,
    reset_age: unreachable1,
    set_age: unreachable2,
    set_lift_destination: unreachable2,
    set_lift_position: unreachable2,
    halt_lift: unreachable1,
    dec_processing: unreachable1,
    set_processing: unreachable2,
    set_random_bits: unreachable2,
    set_random_triggers: unreachable2,
    set_type: unreachable2,
    cargo_file: unreachable1,
    convert_8bit: unreachable3,
    scale_cargo: unreachable1,
    cargogen_mode: unreachable0,
    place_houses: unreachable0,
};

/// `crate::pbs::PbsServices` with every callback unreachable.
pub(crate) const PBS: crate::pbs::PbsServices = crate::pbs::PbsServices {
    shared: ptr::null(),
    rail: ptr::null(),
    train: ptr::null(),
    depot_bits: unreachable1,
    crossing_bits: unreachable1,
    station_bits: unreachable1,
    set_depot: unreachable2,
    set_station: unreachable2,
    set_wormhole: unreachable2,
    try_track: unreachable2,
    unreserve_track: unreachable2,
    show_reservation: unreachable0,
    station: unreachable1,
    read_train_on_res: unreachable1,
    write_train_on_res: unreachable2,
    assertions: false,
    handle: unreachable1,
    rail90: unreachable3,
    blocking: unreachable2,
    has_pbs: unreachable2,
    index: unreachable1,
};

/// `crate::services::CommandServices` with every callback unreachable but `command_name`.
pub(crate) const COMMANDS: crate::services::CommandServices = crate::services::CommandServices {
    command_flags: unreachable1,
    command_name,
    command_type: unreachable1,
    command_valid: unreachable1,
    finance: &FINANCE,
    infrastructure_dirty: unreachable1,
    landscape_commands: unreachable0,
    company: unreachable0,
    shared: &SHARED,
    cost: &COMMAND_COSTS,
    rail_map: &RAIL_MAP,
    signals: &SIGNALS,
    shift_pressed: unreachable0,
    error_message: unreachable4,
    estimate: unreachable3,
};

/// `GetCommandName` of every command: a fixed name. The debug table is process-wide, so any
/// test that reaches `Execute` may write the desync log line, which reads the name.
pub(crate) extern "C" fn command_name(_: u8) -> crate::services::ByteSpan {
    const NAME: &[u8] = b"CmdFixture";
    crate::services::ByteSpan {
        data: NAME.as_ptr(),
        size: NAME.len(),
    }
}

/// `crate::company::FinanceServices` with every callback unreachable.
pub(crate) const FINANCE: crate::company::FinanceServices = crate::company::FinanceServices {
    current_company: unreachable0,
    set_current_company: unreachable1,
    networking: unreachable0,
    company_finances: unreachable1,
    company_get_finances: unreachable1,
    invalidate_company_windows: unreachable1,
};

/// `crate::services::RailMapServices` with every callback unreachable.
pub(crate) const RAIL_MAP: crate::services::RailMapServices = crate::services::RailMapServices {
    ground: ptr::null(),
    set_signal_state: unreachable3,
    set_rail_type: unreachable2,
    set_track_bits: unreachable2,
    set_present_signals: unreachable2,
    set_signal_states: unreachable2,
    set_has_signals: unreachable2,
    set_signal_type: unreachable3,
    signal_variant: unreachable2,
    set_signal_variant: unreachable3,
    cycle_signal_side: unreachable2,
    rail_reservation: unreachable1,
    set_track_reservation: unreachable2,
    depot_reserved: unreachable1,
    set_depot_exit: unreachable2,
    make_rail_normal: unreachable4,
    make_rail_depot: unreachable5,
};

/// `crate::signal::SignalServices` with every callback unreachable.
pub(crate) const SIGNALS: crate::signal::SignalServices = crate::signal::SignalServices {
    assertions: false,
    assert_condition: unreachable1,
};

/// `crate::landscape_cmd::LandscapeServices` with every callback unreachable.
pub(crate) const LANDSCAPE: crate::landscape_cmd::LandscapeServices =
    crate::landscape_cmd::LandscapeServices {
        commands: ptr::null(),
        costs: ptr::null(),
        mark_dirty_height: unreachable2,
        shared: ptr::null(),
        tile_procs: ptr::null(),
    };

/// `crate::landscape_cmd::TileServices` with every table null.
pub(crate) const LANDSCAPE_TILES: crate::landscape_cmd::TileServices =
    crate::landscape_cmd::TileServices {
        industry_costs: ptr::null(),
        industry_generation: ptr::null(),
        industry_policy: ptr::null(),
        owners: ptr::null(),
        trees: ptr::null(),
    };

/// `crate::tile_owner::Services` with every callback unreachable.
pub(crate) const TILE_OWNERS: crate::tile_owner::Services = crate::tile_owner::Services {
    clear: unreachable3,
    house: unreachable3,
    industry: ptr::null(),
    objects: ptr::null(),
    rail: ptr::null(),
    shared: ptr::null(),
    station: ptr::null(),
    trees: unreachable3,
    tunnel_bridge: ptr::null(),
    void: unreachable3,
    water: ptr::null(),
};
/// `crate::ground::ClearServices` with every callback unreachable.
pub(crate) const CLEAR_GROUND: crate::ground::ClearServices = crate::ground::ClearServices {
    set_counter: unreachable2,
    clear_snow: unreachable1,
    make_clear: unreachable3,
    set_field: unreachable2,
};

/// `crate::station::CatchmentServices` with every callback unreachable.
pub(crate) const CATCHMENT: crate::station::CatchmentServices = crate::station::CatchmentServices {
    shared: ptr::null(),
    airport: ptr::null(),
    industry_tile: ptr::null(),
    object: ptr::null(),
    town: ptr::null(),
    station: ptr::null(),
    visits: ptr::null(),
    station_count: unreachable0,
    station_if_valid: unreachable1,
    next_station: unreachable1,
    owner: unreachable1,
    station_owner: unreachable1,
    id: unreachable1,
    associated_industry: unreachable1,
    radius_facilities: unreachable1,
    modified_catchment: unreachable0,
    spread: unreachable0,
    industry_by_id: unreachable1,
    industry_id: unreachable1,
    industry_owner: unreachable1,
    industry_neutral: unreachable1,
    next_industry: unreachable1,
};

/// `crate::newgrf_roadstop::Services` with every callback unreachable.
pub(crate) const ROAD_STOPS: crate::newgrf_roadstop::Services = crate::newgrf_roadstop::Services {
    animation_triggers: unreachable1,
    build_cost_multiplier: unreachable1,
    cached_roadstop_anim_triggers: unreachable1,
    cached_roadstop_cargo_triggers: unreachable1,
    cargo_triggers: unreachable1,
    clear_cost_multiplier: unreachable1,
    custom_roadstop_tile_data_size: unreachable1,
    custom_roadstop_tile_data_tile: unreachable2,
    existing_town: unreachable1,
    flags: unreachable1,
    get_road_stop_animation_frame: unreachable2,
    get_road_stop_random_bits: unreachable2,
    grf_prop: unreachable1,
    is_custom_road_stop_spec_index: unreachable1,
    make_town: unreachable3,
    roadstop_speclist_clear: unreachable1,
    roadstop_speclist_grfid: unreachable2,
    roadstop_speclist_localidx: unreachable2,
    roadstop_speclist_resize: unreachable2,
    roadstop_speclist_size: unreachable1,
    roadstop_speclist_spec: unreachable2,
    set_cached_roadstop_anim_triggers: unreachable2,
    set_cached_roadstop_cargo_triggers: unreachable2,
    set_road_stop_animation_frame: unreachable3,
    set_road_stop_random_bits: unreachable3,
    set_roadstop_speclist: unreachable5,
    set_roadstop_speclist_spec: unreachable3,
    shared: ptr::null(),
};

/// `crate::objects::ObjectServices` with every callback unreachable.
pub(crate) const OBJECTS: crate::objects::ObjectServices = crate::objects::ObjectServices {
    animation_triggers: unreachable1,
    authority: ptr::null(),
    build_cost_multiplier: unreachable1,
    build_date: unreachable1,
    can_allocate_item: unreachable0,
    cargo: ptr::null(),
    clear_cost_multiplier: unreachable1,
    climate: unreachable1,
    colour: unreachable1,
    command: ptr::null(),
    company: ptr::null(),
    cost: ptr::null(),
    delete_object: unreachable1,
    end_of_life_date: unreachable1,
    flags: unreachable1,
    generate_amount: unreachable1,
    get_by_tile: unreachable1,
    get_company_recolour_offset: unreachable2,
    get_object_index: unreachable1,
    get_object_random_bits: unreachable1,
    get_object_type: unreachable1,
    height: unreachable1,
    index: unreachable1,
    introduction_date: unreachable1,
    location: unreachable1,
    make_object: unreachable5,
    new_object: unreachable5,
    next: unreachable1,
    resolver: ptr::null(),
    restoration: ptr::null(),
    shared: ptr::null(),
    size: unreachable1,
    slope_error: unreachable4,
    spec_get: unreachable1,
    spec_get_by_tile: unreachable1,
    specs_count: unreachable0,
    town: unreachable1,
    towns: ptr::null(),
    r#type: unreachable1,
    view: unreachable1,
    views: unreachable1,
};

/// `crate::industry::tile::TileServices` with every callback unreachable.
pub(crate) const INDUSTRY_TILES: crate::industry::tile::TileServices =
    crate::industry::tile::TileServices {
        shared: ptr::null(),
        set_gfx: unreachable2,
        animation_loop: unreachable1,
        set_animation_loop: unreachable2,
        construction_counter: unreachable1,
        construction_stage: unreachable1,
        completed: unreachable1,
        set_completed: unreachable1,
        reset_construction: unreachable1,
        industry: unreachable1,
        industry_index: unreachable1,
        toffee_offset: unreachable1,
        transport: unreachable1,
        build_oilrig: unreachable1,
        pixel_max_z: unreachable1,
        resolver: unreachable0,
    };

/// `crate::aircraft::Leaves` with every callback unreachable.
pub(crate) const AIRCRAFT_LEAVES: crate::aircraft::Leaves = crate::aircraft::Leaves {
    airport_blocks: unreachable1,
    airport_delta_z: unreachable1,
    airport_elements: unreachable1,
    airport_entry: unreachable2,
    airport_flags: unreachable1,
    airport_height: unreachable1,
    airport_tile: unreachable1,
    airport_type: unreachable1,
    airport_width: unreachable1,
    copy_sprite: unreachable2,
    fta_blocks: unreachable1,
    fta_heading: unreachable1,
    fta_next: unreachable1,
    fta_next_position: unreachable1,
    fta_position: unreachable1,
    hangar_exit: unreachable3,
    helipads: unreachable1,
    landing_rating: unreachable2,
    mass: ptr::null(),
    moving: unreachable2,
    next_aircraft: unreachable1,
    node: unreachable2,
    rotation: unreachable1,
    rotor_image: unreachable1,
    rotor_image_if_changed: unreachable1,
    service_interval: unreachable1,
    service_order: unreachable2,
    shared: ptr::null(),
    station: unreachable1,
    station_owner: unreachable1,
    subtract_cost: unreachable2,
    terminal_count: unreachable2,
    truncate_cargo: unreachable1,
    update_rotor_image: unreachable1,
    vehicle: ptr::null(),
    vehicle_crash: unreachable2,
    viewport: unreachable1,
};

/// `crate::movement::MovementServices` with every callback unreachable.
pub(crate) const MOVEMENT: crate::movement::MovementServices = crate::movement::MovementServices {
    shared: ptr::null(),
    orders: ptr::null(),
    train: ptr::null(),
    vehicle: ptr::null(),
    tunnel_bridge: ptr::null(),
    road_compatible: unreachable1,
    road_type_speed: unreachable1,
    road_kind: unreachable1,
    resolve: unreachable1,
    depot_invalidate: unreachable1,
    native_assert: unreachable1,
    objects: ptr::null(),
    town: ptr::null(),
    industry_tiles: ptr::null(),
};

/// `crate::animated_tile::Services` with every table null.
pub(crate) const ANIMATION: crate::animated_tile::Services = crate::animated_tile::Services {
    construction: ptr::null(),
    industries: ptr::null(),
    industry_tiles: ptr::null(),
    shared: ptr::null(),
    town: ptr::null(),
};

/// `crate::vehicle::scheduler::SchedulerServices` with every pointer null.
pub(crate) const SCHEDULER: crate::vehicle::scheduler::SchedulerServices =
    crate::vehicle::scheduler::SchedulerServices {
        aircraft: ptr::null(),
        disaster: ptr::null(),
        pool: ptr::null(),
        road: ptr::null(),
        shared: ptr::null(),
        ship: ptr::null(),
        train: ptr::null(),
        vehicle: ptr::null(),
    };

/// `crate::fleet::transactions::Services` with every callback unreachable.
pub(crate) const FLEET_TRANSACTIONS: crate::fleet::transactions::Services =
    crate::fleet::transactions::Services {
        build: unreachable0,
        capabilities: &crate::engine_capabilities::TEST_TABLE,
        commands: ptr::null(),
        vehicles: &VEHICLE,
        change_vehicle_news: unreachable2,
        change_vehicle_view_window: unreachable2,
        change_vehicle_viewports: unreachable2,
        copy_vehicle_config_and_statistics: unreachable2,
        get_best_fitting_sub_type: unreachable3,
        invalidate_autoreplace_window: unreachable2,
    };

/// `crate::fleet::GroupServices` with every callback unreachable.
pub(crate) const FLEET_GROUPS: crate::fleet::GroupServices = crate::fleet::GroupServices {
    selection: unreachable0,
    shared: ptr::null(),
    vehicles: &VEHICLE,
    group_can_allocate: unreachable0,
    group_delete: unreachable1,
    group_get: unreachable1,
    group_get_if_valid: unreachable1,
    group_new: unreachable2,
    next_group: unreachable1,
    group_statistics_get: unreachable3,
    next_renew: unreachable1,
    renew_can_allocate: unreachable0,
    renew_delete: unreachable1,
    renew_new: unreachable0,
    renew_state: unreachable1,
    group_id: unreachable1,
    is_engine_countable: unreachable1,
    set_group_id: unreachable2,
};

/// `crate::vehicle::maintenance::Services` with every callback unreachable.
pub(crate) const MAINTENANCE: crate::vehicle::maintenance::Services =
    crate::vehicle::maintenance::Services {
        clock: ptr::null(),
        company: ptr::null(),
        economy_age: unreachable1,
        group: ptr::null(),
        mark_dirty: unreachable1,
        set_age: unreachable2,
        set_breakdown_chance: unreachable2,
        set_breakdown_delay: unreachable2,
        set_economy_age: unreachable2,
        set_reliability_spd_dec: unreachable2,
        set_value: unreachable2,
        shared: ptr::null(),
        transaction: ptr::null(),
    };

/// `crate::company_manager_face::Services` with every callback unreachable.
pub(crate) const FACES: crate::company_manager_face::Services =
    crate::company_manager_face::Services {
        at: unreachable2,
        bits: unreachable1,
        count: unreachable0,
        data: unreachable1,
        length: unreachable1,
        offset: unreachable1,
        set_style: unreachable2,
        set_style_label: unreachable2,
        spec: unreachable1,
        style: unreachable1,
        r#type: unreachable1,
        valid_values: unreachable1,
        vars: unreachable1,
    };

/// `crate::town::AuthorityServices` with every callback unreachable.
pub(crate) const TOWN_AUTHORITY: crate::town::AuthorityServices = crate::town::AuthorityServices {
    bulldozer: unreachable0,
    town_index: unreachable1,
};

/// `crate::company_identity::Services` with every callback unreachable.
pub(crate) const COMPANY_IDENTITY: crate::company_identity::Services =
    crate::company_identity::Services {
        authority: &TOWN_AUTHORITY,
        capabilities: &crate::engine_capabilities::TEST_TABLE,
        commands: &COMMANDS,
        faces: &FACES,
        groups: &FLEET_GROUPS,
        randomizer: ptr::null_mut(),
        shared: &SHARED,
        admin_update: unreachable1,
        build_owner_legend: unreachable0,
        colour: unreachable1,
        company: unreachable1,
        company_if_valid: unreachable1,
        engine_renew: unreachable1,
        engine_renew_money: unreachable1,
        engine_renew_months: unreachable1,
        face: unreachable1,
        finances: unreachable1,
        index: unreachable1,
        infrastructure: unreachable1,
        is_ai: unreachable1,
        is_freight: unreachable1,
        last_build_coordinate: unreachable1,
        livery: unreachable1,
        name: unreachable1,
        name_1: unreachable1,
        name_2: unreachable1,
        next_company: unreachable1,
        objects: unreachable0,
        president_name: unreachable1,
        president_name_1: unreachable1,
        president_name_2: unreachable1,
        renew_keep_length: unreachable1,
        renewal_head: unreachable1,
        reset_colourmap: unreachable0,
        set_colour: unreachable2,
        set_last_build_coordinate: unreachable2,
        set_name: unreachable2,
        set_name_1: unreachable2,
        set_name_2: unreachable2,
        set_president_name: unreachable2,
        set_president_name_1: unreachable2,
        set_president_name_2: unreachable2,
        vehicle_defaults: unreachable1,
    };

/// `crate::company::Services` with every callback unreachable.
pub(crate) const COMPANY: crate::company::Services = crate::company::Services {
    cost: &COMMAND_COSTS,
    finance: &FINANCE,
    identity: &COMPANY_IDENTITY,
    shared: &SHARED,
    engines: unreachable0,
    objectives: unreachable0,
    settings: unreachable0,
    signs: unreachable0,
    station_lifecycle: unreachable0,
    subsidies: unreachable0,
    ai_can_start_new: unreachable0,
    ai_stop: unreachable1,
    allocate_company: unreachable2,
    allow_list_add: unreachable2,
    allow_list_remove: unreachable2,
    can_allocate_company: unreachable0,
    canal_maintenance_cost: unreachable1,
    cargo_initial_payment: unreachable1,
    cargo_set_current_payment: unreachable2,
    change_window_owner: unreachable2,
    close_company_windows: unreachable1,
    close_construction_windows: unreachable0,
    company_admin_remove: unreachable2,
    company_count: unreachable0,
    delete_company: unreachable1,
    delete_goal: unreachable1,
    delete_story_page: unreachable1,
    draw_string_company_colour: unreachable1,
    group_all: unreachable2,
    group_default: unreachable2,
    location_of_hq: unreachable1,
    network_admin_company_new: unreachable1,
    network_clients_to_spectators: unreachable1,
    network_server: unreachable0,
    new_competitor_timeout_has_fired: unreachable0,
    new_competitor_timeout_reset: unreachable1,
    next_goal: unreachable1,
    next_sign: unreachable1,
    next_story_page: unreachable1,
    next_waypoint: unreachable1,
    parse_company_manager_face: unreachable1,
    price_base_category: unreachable1,
    price_base_start_price: unreachable1,
    rail_maintenance_cost: unreachable3,
    release_free_group: unreachable2,
    script_random_next: unreachable1,
    send_company_manager_face: unreachable1,
    set_avail_railtypes: unreachable2,
    set_avail_roadtypes: unreachable2,
    set_default_company_settings: unreachable1,
    set_inaugurated_year: unreachable2,
    set_inaugurated_year_calendar: unreachable2,
    set_unitnumber: unreachable2,
    show_buy_company_dialog: unreachable2,
    show_company_finances: unreachable1,
    signal_maintenance_cost: unreachable1,
    snd_play_fx: unreachable1,
    station_maintenance_cost: unreachable1,
    sync_company_settings: unreachable0,
    use_free_group: unreachable1,
    use_free_unit: unreachable2,
};

/// `crate::packet::Services` with every callback unreachable.
pub(crate) const PACKET: crate::packet::Services = crate::packet::Services {
    has_quit: unreachable1,
    mac_size: unreachable1,
    mark_closed: unreachable1,
    receive_handler: unreachable1,
    send_handler: unreachable1,
    stream: unreachable1,
};

/// `crate::network_client::Services` with every callback unreachable.
pub(crate) const NETWORK_CLIENT: crate::network_client::Services =
    crate::network_client::Services {
        auth: unreachable1,
        auth_create: unreachable1,
        check_grf: unreachable2,
        client_name: unreachable0,
        delete_info: unreachable1,
        emergency_save: unreachable0,
        enable_encryption: unreachable3,
        enter_multiplayer: unreachable0,
        join_bytes: ptr::null_mut(),
        join_bytes_total: ptr::null_mut(),
        join_company: ptr::null(),
        join_status: ptr::null_mut(),
        join_waiting: ptr::null_mut(),
        map_append_data: unreachable2,
        map_create: unreachable1,
        map_exists: unreachable1,
        map_load_prepare: unreachable2,
        map_release: unreachable1,
        own_client_id: ptr::null_mut(),
        reconnect: ptr::null_mut(),
        revision: unreachable0,
        show_client_list: unreachable0,
        show_join_window: unreachable0,
        show_server_error: unreachable2,
        wait_for_quit_packets: unreachable0,
    };

/// `crate::network_connection::Services` with every callback unreachable.
pub(crate) const NETWORK_CONNECTION: crate::network_connection::Services =
    crate::network_connection::Services {
        admin_error: unreachable2,
        admin_joined: unreachable1,
        admin_quit: unreachable1,
        allocate_info: unreachable3,
        auth: unreachable1,
        auth_create: unreachable1,
        client_id: unreachable1,
        client_name: unreachable1,
        client_playas: unreachable1,
        client_public_key: unreachable1,
        clients_connected: ptr::null_mut(),
        clients_on: ptr::null_mut(),
        company_allows_client: unreachable2,
        enable_encryption: unreachable4,
        get_client_ip: unreachable1,
        grf: &crate::newgrf_loading::TEST_TABLE,
        info: unreachable1,
        join_date: unreachable1,
        map_begin: unreachable1,
        map_create: unreachable1,
        map_destroy: unreachable1,
        map_end: unreachable1,
        map_enqueue: unreachable1,
        map_front: unreachable1,
        max_clients: unreachable0,
        max_companies: unreachable0,
        min_active_clients: unreachable0,
        newgrf_version: unreachable0,
        pause_on_join: unreachable0,
        revision_compatible: unreachable1,
        send_client_info: unreachable2,
        send_config: unreachable1,
        send_game_info: unreachable1,
        unique_name: unreachable1,
        valid_name: unreachable1,
    };

/// `crate::settings_table::Services` with every callback unreachable.
pub(crate) const SETTINGS: crate::settings_table::Services = crate::settings_table::Services {
    clock: &CLOCK,
    company: &COMPANY,
    engines: &crate::engine_loading::TEST_TABLE,
    schedule: &crate::linkgraph_schedule::TEST_TABLE,
    shared: &SHARED,
    transactions: &VEHICLE_TRANSACTION,

    client_vehicle_defaults: ptr::null_mut(),
    newgame_minutes_per_calendar_year: ptr::null_mut(),
    newgame_timekeeping_units: ptr::null_mut(),

    change_company_setting: unreachable3,
    change_game_setting: unreachable2,
    company_setting: unreachable1,
    setting: unreachable1,
    setting_current: unreachable1,
    setting_editable: unreachable1,
    setting_int: unreachable1,
};

/// `crate::timer_game_common::ClockServices` with every callback unreachable.
pub(crate) const CLOCK: crate::timer_game_common::ClockServices =
    crate::timer_game_common::ClockServices {
        graphs: ptr::null(),
        scheduler: ptr::null(),
        shared: ptr::null(),
        using_wallclock_units: unreachable1,
        vehicle_shift_dates: unreachable2,
    };

/// `crate::network_dispatch::Services` with every callback unreachable.
pub(crate) const NETWORK_DISPATCH: crate::network_dispatch::Services =
    crate::network_dispatch::Services {
        client_chat: unreachable3,
        client_id: unreachable1,
        client_move: unreachable3,
        client_rcon: unreachable3,
        client_set_name: unreachable3,
        map_load_args: unreachable1,
        packet_end: unreachable1,
        server_banned: unreachable3,
        server_chat: unreachable3,
        server_client_info: unreachable3,
        server_config_update: unreachable3,
        server_error: unreachable3,
        server_external_chat: unreachable3,
        server_full: unreachable3,
        server_game_info: unreachable3,
        server_move: unreachable3,
        server_rcon: unreachable3,
        text_begin: unreachable1,
    };

/// `crate::network_lifecycle::Services` with every callback unreachable.
pub(crate) const NETWORK_LIFECYCLE: crate::network_lifecycle::Services =
    crate::network_lifecycle::Services {
        admin_auth_configured: unreachable0,
        admin_port: unreachable0,
        admins_close: unreachable0,
        admins_newgame: unreachable0,
        admins_shutdown: unreachable0,
        admins_welcome: unreachable0,
        allocate_server_info: unreachable0,
        auth_client_key: unreachable0,
        check_names: unreachable0,
        close_admin_listeners: unreachable0,
        close_client_listeners: unreachable0,
        connect_text_begin: unreachable2,
        connect_text_end: unreachable1,
        coordinator_close_client: unreachable0,
        coordinator_close_server: unreachable0,
        coordinator_register: unreachable0,
        create_client_connecter: unreachable0,
        fill_game_info: unreachable0,
        initialize_pools: unreachable1,
        join_connection: unreachable0,
        kill_connecters: unreachable0,
        last_joined: unreachable0,
        listen_admins: unreachable1,
        listen_clients: unreachable1,
        on_dedicated: unreachable1,
        on_server: unreachable1,
        parse_connection: unreachable3,
        pre_dedicated: unreachable1,
        pre_server: unreachable1,
        remember_joined_server: unreachable1,
        reset_restart_time: unreachable0,
        server_game_type: unreachable0,
        server_port: unreachable0,
        set_info_company: unreachable2,
        set_join_info: unreachable3,
        set_network_server: unreachable1,
        set_networking: unreachable1,
        set_server_info_key: unreachable1,
        udp_initialize: unreachable0,
        udp_listen: unreachable0,
        update_client_info: unreachable1,
        update_game_info: unreachable0,
        validate_client_name: unreachable0,
    };

/// `crate::network_tcp::Services` with every callback unreachable.
pub(crate) const NETWORK_TCP: crate::network_tcp::Services = crate::network_tcp::Services {
    base_socket: unreachable1,
    can_send_receive: unreachable1,
    error_begin: unreachable1,
    error_end: unreachable1,
    error_reset: unreachable1,
    error_text: unreachable1,
    error_would_block: unreachable1,
    now: unreachable0,
    packet: &PACKET,
    packet_delete_shell: unreachable1,
    packet_enqueue: unreachable2,
    packet_record: unreachable1,
    receive_bytes: unreachable3,
    receive_create: unreachable2,
    receive_packet: unreachable1,
    receive_take: unreachable1,
    send_bytes: unreachable3,
    send_front: unreachable1,
    send_pop: unreachable1,
    valid: unreachable1,
    writable: unreachable1,
};

/// `crate::command_post::Services` with every callback unreachable.
pub(crate) const COMMAND_POST: crate::command_post::Services = crate::command_post::Services {
    command: unreachable0,
    network: unreachable0,
    session: unreachable0,
};

/// `crate::network_command::Services` with every callback unreachable.
pub(crate) const NETWORK_COMMAND: crate::network_command::Services =
    crate::network_command::Services {
        admin_log: unreachable2,
        allow_list_key: unreachable2,
        callback: unreachable1,
        callback_count: 0,
        commands_per_frame: unreachable0,
        commands_per_frame_server: unreachable0,
        company: &COMPANY,
        control_action: unreachable1,
        execute: unreachable2,
        execute_past: unreachable0,
        has_unpack: unreachable2,
        info_key_equals: unreachable2,
        max_commands_in_queue: unreachable0,
        network: unreachable0,
        next_client: unreachable2,
        next_info: unreachable1,
        replace_client_id: unreachable3,
        sanitize_strings: unreachable2,
    };

/// `crate::network_frame::Services` with every callback unreachable.
pub(crate) const NETWORK_FRAME: crate::network_frame::Services = crate::network_frame::Services {
    admins_receive: unreachable1,
    admins_send: unreachable1,
    auth_owner: unreachable1,
    bytes_per_frame: unreachable0,
    bytes_per_frame_burst: unreachable0,
    client: &NETWORK_CLIENT,
    client_game: unreachable0,
    command: &NETWORK_COMMAND,
    connection: &NETWORK_CONNECTION,
    dispatch: &NETWORK_DISPATCH,
    frame_freq: unreachable0,
    interactive_random_range: unreachable1,
    lifecycle: &NETWORK_LIFECYCLE,
    max_download_time: unreachable0,
    max_init_time: unreachable0,
    max_join_time: unreachable0,
    max_lag_time: unreachable0,
    max_password_time: unreachable0,
    on_server_connect: unreachable1,
    packet: &PACKET,
    query_close: unreachable2,
    random: ptr::null(),
    replay_commands: unreachable0,
    server_accept: unreachable2,
    server_accept_next: unreachable1,
    server_poll: unreachable1,
    server_poll_client: unreachable2,
    server_poll_end: unreachable1,
    socket_delete: unreachable1,
    sync_freq: unreachable0,
    sync_log: unreachable0,
    tcp: &NETWORK_TCP,
    text_append: unreachable3,
    text_reset: unreachable1,
};

/// `crate::objectives::Services` with every callback unreachable.
pub(crate) const OBJECTIVES: crate::objectives::Services = crate::objectives::Services {
    company: &COMPANY,
    road_commands: &ROAD_COMMANDS,
    scheduler: &SCHEDULER,
    shared: &SHARED,
    element: unreachable1,
    element_allocate: unreachable3,
    element_can_allocate: unreachable0,
    element_count: unreachable0,
    element_destroy: unreachable1,
    element_next: unreachable1,
    element_page: unreachable1,
    element_referenced_id: unreachable1,
    element_text: unreachable1,
    element_type: unreachable1,
    entry: unreachable1,
    entry_allocate: unreachable6,
    entry_can_allocate: unreachable0,
    entry_company: unreachable1,
    entry_destroy: unreachable1,
    entry_link: unreachable1,
    entry_rating: unreachable1,
    entry_score: unreachable1,
    entry_table: unreachable1,
    entry_text: unreachable1,
    goal: unreachable1,
    goal_allocate: unreachable4,
    goal_can_allocate: unreachable0,
    goal_company: unreachable1,
    goal_completed: unreachable1,
    goal_count: unreachable0,
    goal_dst: unreachable1,
    goal_progress: unreachable1,
    goal_text: unreachable1,
    goal_type: unreachable1,
    industry_valid: unreachable1,
    page: unreachable1,
    page_allocate: unreachable4,
    page_can_allocate: unreachable0,
    page_company: unreachable1,
    page_count: unreachable0,
    page_date: unreachable1,
    page_get: unreachable1,
    page_title: unreachable1,
    question_show: unreachable4,
    story_show: unreachable2,
    table_allocate: unreachable3,
    table_can_allocate: unreachable0,
    text_assign: unreachable2,
    text_empty: unreachable1,
};

/// `crate::cargo_payment::Services` with every callback unreachable.
pub(crate) const CARGO: crate::cargo_payment::Services = crate::cargo_payment::Services {
    detach_payment: unreachable1,
    feeder_animation: unreachable5,
    finance: ptr::null(),
    registry: ptr::null(),
    resolver: ptr::null(),
    shared: ptr::null(),
    station_town: unreachable1,
    stations: ptr::null(),
    subsidies: unreachable0,
    vehicles: ptr::null(),
};

/// `crate::cargo_storage::Services` with every callback unreachable.
pub(crate) const CARGO_STORAGE: crate::cargo_storage::Services = crate::cargo_storage::Services {
    can_allocate: unreachable0,
    create: unreachable1,
    destroy: unreachable1,
    flow_map: unreachable1,
    packet: unreachable1,
    packet_next: unreachable1,
    payment: ptr::null(),
    payment_state: unreachable1,
    shared: ptr::null(),
};

/// `crate::signs_cmd::Services` with every callback unreachable.
pub(crate) const SIGN_COMMANDS: crate::signs_cmd::Services = crate::signs_cmd::Services {
    costs: &COMMAND_COSTS,
    shared: &SHARED,
    can_allocate: unreachable0,
    delete_sign: unreachable1,
    kdtree_remove: unreachable1,
    kdtree_valid: unreachable1,
    mark_dirty: unreachable1,
    new_sign: unreachable5,
    owner: unreachable1,
    set_name: unreachable2,
    sign: unreachable1,
    update_virt_coord: unreachable1,
    x: unreachable1,
    y: unreachable1,
    z: unreachable1,
};

/// `crate::session::Services` with every callback unreachable.
pub(crate) const SESSION: crate::session::Services = crate::session::Services {
    clock: ptr::null(),
    company: ptr::null(),
    engines: ptr::null(),
    industry_builder: ptr::null_mut(),
    links: ptr::null(),
    network: ptr::null(),
    schedule: ptr::null(),
    shared: ptr::null(),
    station: ptr::null(),
    town: ptr::null(),
    trees: ptr::null(),
    visits: ptr::null(),
    world: unreachable0,

    cursor_fix_at: ptr::null_mut(),
    display_opt: ptr::null(),
    file_to_saveload_abstract: ptr::null(),
    is_network_server: ptr::null_mut(),
    newgame_starting_year: ptr::null_mut(),

    ask_survey: unreachable0,
    autosave_frequency: unreachable1,
    check_caches: unreachable0,
    check_glyphs: unreachable0,
    fallback_sound_warning: unreachable0,
    fix_title_zoom: unreachable0,
    generate_id: unreachable0,
    get_save_load_error_message: unreachable2,
    get_save_load_error_type: unreachable2,
    has_gui: unreachable0,
    joining_social: unreachable0,
    kill_ai: unreachable0,
    leave_survey: unreachable0,
    load_arguments: unreachable1,
    load_config: unreachable0,
    music: unreachable0,
    network_available: unreachable0,
    network_background: unreachable0,
    news: unreachable0,
    palette: unreachable0,
    pause_change: unreachable2,
    pause_query: unreachable2,
    process_async_save: unreachable0,
    publish_old_settings: unreachable0,
    publish_settings: unreachable0,
    rail_gui: unreachable0,
    remote_messages: unreachable0,
    reset_ai_config: unreachable1,
    reset_file_mode: unreachable0,
    reset_game_config: unreachable0,
    reset_grf: unreachable1,
    reset_session_stats: unreachable0,
    road_gui: unreachable0,
    scripts_enabled: unreachable0,
    set_company_settings: unreachable0,
    set_sound_ini_set: unreachable0,
    settings_elrail: unreachable1,
    social_callbacks: unreachable0,
    social_mode: unreachable1,
    sound: unreachable0,
    sprite_lru: unreachable0,
    vehicle_calendar_tables: unreachable0,
    window_tick: unreachable0,

    ai_script: unreachable1,
    company_begin: unreachable1,
    company_restore: unreachable1,
    console_exception: unreachable1,
    console_script: unreachable1,
    desync_save: unreachable1,
    failed: unreachable1,
    game_script: unreachable1,
    heightmap_screenshot: unreachable1,
    intro_load: unreachable1,
    load: unreachable2,
    network_actions: unreachable1,
    post_ai: unreachable1,
    real_time: unreachable1,
    road_begin: unreachable1,
    road_end: unreachable1,
    save: unreachable1,
    scan: unreachable2,
    state_frame_begin: unreachable1,
    state_frame_end: unreachable2,
    tick_timer: unreachable1,
    vehicle_end: unreachable1,
    vehicle_tick_begin: unreachable1,
    world_frame_begin: unreachable1,
    world_frame_end: unreachable3,
    world_setup_begin: unreachable1,
    world_setup_end: unreachable1,
};

/// `crate::genworld::WorldServices` with every callback unreachable.
pub(crate) const WORLD: crate::genworld::WorldServices = crate::genworld::WorldServices {
    disasters: ptr::null(),
    engines: ptr::null(),
    industry: ptr::null(),
    industry_generation: ptr::null(),
    landscape: ptr::null(),
    objects: ptr::null(),
    town: ptr::null(),
    advance_tick: unreachable0,
    busy: unreachable1,
    close_windows: unreachable0,
    count_land: unreachable0,
    dedicated: unreachable0,
    exit_game: unreachable0,
    hide_windows: unreachable0,
    interactive_random: unreachable0,
    modal: unreachable0,
    place_cursor: unreachable0,
    prepare_progress: unreachable0,
    random_seed: unreachable1,
    randomizers: unreachable0,
    reset_object: unreachable0,
    reset_windows: unreachable0,
    script_exists: unreachable0,
    script_sleeping: unreachable0,
    scroll: unreachable1,
    set_exit: unreachable0,
    set_modal: unreachable1,
    setup_windows: unreachable0,
    show_error: unreachable0,
    show_grf_error: unreachable0,
    show_progress: unreachable0,
    show_windows: unreachable0,
    startup_companies: unreachable0,
    string_widths: unreachable0,
    unshow_error: unreachable0,
    callback: unreachable2,
    company_valid: unreachable1,
    exception_kind: unreachable1,
    increase_progress: unreachable2,
    industry_begin: unreachable1,
    industry_end: unreachable1,
    initialize: unreachable4,
    landscape_begin: unreachable1,
    landscape_end: unreachable1,
    load_sprites: unreachable1,
    object_begin: unreachable1,
    object_end: unreachable1,
    restore_company: unreachable1,
    save: unreachable1,
    script_loop: unreachable1,
    script_start: unreachable1,
    session_end: unreachable1,
    session_frame: unreachable1,
    set_progress: unreachable3,
    town_begin: unreachable1,
    town_end: unreachable1,
    trash_company: unreachable1,
    tree_end: unreachable1,
};

/// `crate::town::commands::CommandServices` with every callback unreachable.
pub(crate) const TOWN_COMMANDS: crate::town::commands::CommandServices =
    crate::town::commands::CommandServices {
        founding: ptr::null(),
        rail: ptr::null(),
        cargo: ptr::null(),
        objects: ptr::null(),
        subsidies: ptr::null(),
        fund_roads: unreachable0,
        fund_buildings: unreachable0,
        exclusive_rights: unreachable0,
        bribe: unreachable0,
        invalidate_view: unreachable1,
        clock: ptr::null(),
        next_station: unreachable1,
        station_town: unreachable1,
        station_owner: unreachable1,
        station_airport: unreachable1,
        airport_type: unreachable1,
        airport_tile: unreachable1,
        station_activity_owner: unreachable1,
        local_company: unreachable0,
        next_waypoint: unreachable1,
        next_depot: unreachable1,
        next_industry: unreachable1,
        industry_town_by_tile: unreachable1,
        remove_town_sign: unreachable1,
        delete_town: unreachable1,
        cleaning_pool: unreachable0,
        storage_count: unreachable1,
        psa_list: unreachable2,
        psa_list_push: unreachable2,
        delete_storage: unreachable2,
        clear_storage: unreachable1,
        assertions: false,
    };

/// `crate::station_cmd::CommandServicesTable` with every callback unreachable.
pub(crate) const STATION_COMMANDS: crate::station_cmd::CommandServicesTable =
    crate::station_cmd::CommandServicesTable {
        shared: ptr::null(),
        station: ptr::null(),
        rail: ptr::null(),
        cost: ptr::null(),
        command: ptr::null(),
        authority: ptr::null(),
        spread: unreachable0,
        default_bridge_info: unreachable1,
        rail_bridge_info: unreachable1,
        road_bridge_info: unreachable1,
        tile_area: unreachable2,
        rail_spec: unreachable1,
        links: ptr::null(),
        base_move_sign: unreachable2,
        waypoint_move_sign: unreachable2,
        virtual_coord: unreachable1,
        catchment_dirty: unreachable0,
        facility_widget: unreachable2,
        station_available: unreachable0,
        new_station: unreachable1,
        set_town: unreachable2,
        lifecycle: ptr::null(),
        have_rating: unreachable2,
        road_waypoint: unreachable1,
        name_equals: unreachable3,
        set_name: unreachable3,
        flip_airport_closed: unreachable1,
        distant_join: unreachable0,
        rail_association: ptr::null(),
        rail_spec_info: unreachable1,
        rail_layout: unreachable2,
        rail_boolean: unreachable3,
        rail_callback_error: unreachable3,
        set_train_area: unreachable2,
        last_train: unreachable1,
        train: ptr::null(),
        custom_rail_index: unreachable1,
        make_rail_station: unreachable6,
        close_station_inspect: unreachable1,
        set_custom_rail_index: unreachable2,
        set_random_bits: unreachable2,
        set_gfx: unreachable2,
        tile_flag_count: unreachable1,
        tile_flags: unreachable2,
        set_tile_flags: unreachable4,
        reset_facilities: unreachable2,
        orders_dirty: unreachable0,
        vehicle: ptr::null(),
        stop_on_town_road: unreachable0,
        stop_on_competitor_road: unreachable0,
        road_spec_info: unreachable1,
        stops_available: unreachable1,
        road_boolean: unreachable2,
        new_stop: unreachable1,
        set_stop_head: unreachable3,
        set_stop_next: unreachable2,
        stop_area: unreachable2,
        clear_stop_area: unreachable2,
        make_drive_stop: unreachable9,
        make_bay_stop: unreachable7,
        delete_stop: unreachable1,
        set_custom_road_index: unreachable2,
        custom_road_index: unreachable1,
        remove_stop_tile_data: unreachable2,
        close_stop_inspect: unreachable1,
        set_road_waypoint_area: unreachable2,
        road_vehicle_owner: unreachable1,
        order_station_location: unreachable2,
        aircraft: ptr::null(),
        airport_runtime: ptr::null(),
        airport_layout_count: unreachable1,
        airport_size: unreachable1,
        airport_layout: unreachable2,
        airport_layout_tile: unreachable4,
        iterator_tile: unreachable1,
        iterator_next: unreachable1,
        airport_noise: unreachable1,
        town_max_noise: unreachable1,
        station_town: unreachable1,
        airport_tile: unreachable1,
        airport_type: unreachable1,
        airport_rotation: unreachable1,
        airport_airplanes: unreachable1,
        set_airport_details: unreachable4,
        make_airport: unreachable5,
        airport_area: unreachable1,
        airport_animated: unreachable1,
        station_view_invalidate: unreachable2,
        town_view_dirty: unreachable1,
        aircraft_vehicle: unreachable1,
        hangar_count: unreachable2,
        hangar_tile: unreachable3,
        delete_airport_storage: unreachable1,
        clear_airport: unreachable1,
        clear: ptr::null(),
        restoration: ptr::null(),
        set_docking: unreachable2,
        set_ship_area: unreachable2,
        ship_station_area: unreachable1,
        docking_clear: unreachable1,
        docking_area: unreachable1,
        make_dock: unreachable5,
        neutral_for_tile: unreachable1,
        associate_industry: unreachable2,
        make_oilrig: unreachable3,
        set_station_owner: unreachable2,
        set_airport_kind_rotation: unreachable3,
        set_facilities: unreachable2,
        set_build_date: unreachable2,
        associated_industry: unreachable1,
        industry_neutral: unreachable1,
        clear_industry_neutral: unreachable1,
        industry_area: unreachable1,
        autoslope_axis: unreachable4,
        station_list_classes_invalidate: unreachable0,
        clear_cached_name: unreachable1,
        clear_name: unreachable1,
        make_buoy: unreachable3,
        make_rail_waypoint: unreachable6,
        new_waypoint: unreachable1,
        road_ground: ptr::null(),
        road_waypoint_tile_area: unreachable1,
        set_facility_bits: unreachable2,
        set_location: unreachable2,
        set_rail_station_reservation: unreachable2,
        set_road_waypoint: unreachable1,
        set_string_id: unreachable2,
        string_id: unreachable1,
        tile_flat: unreachable1,
        waypoint_available: unreachable0,
        waypoint_default_name: unreachable1,
        waypoint_layout_gfx: unreachable2,
        waypoint_layout_init: unreachable3,
        waypoint_view_invalidate: unreachable1,
    };

/// `crate::disaster::Services` with every callback unreachable.
pub(crate) const DISASTER: crate::disaster::Services = crate::disaster::Services {
    aircraft: ptr::null(),
    allocate: unreachable0,
    environment: ptr::null(),
    identity: ptr::null(),
    industry: ptr::null(),
    road: ptr::null(),
    scheduler: ptr::null(),
    shared: ptr::null(),
    vehicles: ptr::null(),
};

/// `crate::industry::Services` with every callback unreachable.
pub(crate) const INDUSTRIES: crate::industry::Services = crate::industry::Services {
    shared: ptr::null(),
    next_tick: unreachable1,
    tick_trigger: unreachable1,
    scale_cargo: unreachable1,
    environment: ptr::null(),
    farm_tile: unreachable1,
    make_field: unreachable4,
    fence_wanted: unreachable2,
    tile_completed: unreachable2,
    harvest: unreachable1,
    text: ptr::null(),
    set_dirty: unreachable1,
    destroy: unreachable1,
    create: unreachable2,
    num_items: unreachable0,
    get: unreachable1,
    resolver: ptr::null(),
    transaction: ptr::null(),
    company_none: unreachable0,
    restore_company: unreachable1,
    directory_dirty: unreachable1,
};

/// `crate::industry::resolver::ResolverServices` with every callback unreachable.
pub(crate) const INDUSTRY_RESOLVER: crate::industry::resolver::ResolverServices =
    crate::industry::resolver::ResolverServices {
        shared: ptr::null(),
        lifecycle: ptr::null(),
        tile: ptr::null(),
        get: unreachable1,
        clean_gfx: unreachable1,
        water_distance: unreachable2,
        town_tile: unreachable1,
        town_id: unreachable1,
        founder_info: unreachable1,
        psa: unreachable1,
        set_psa: unreachable2,
        unhandled: unreachable4,
        existing_town: unreachable1,
        make_town: unreachable3,
        town: unreachable1,
        callback_error: unreachable3,
        common: unreachable0,
    };

/// `crate::industry::LifecycleServices` with every callback unreachable.
pub(crate) const INDUSTRY_LIFECYCLE: crate::industry::LifecycleServices =
    crate::industry::LifecycleServices {
        neutral_station: unreachable1,
        cleanup_tile: unreachable1,
        restoration: ptr::null(),
        delete_oilrig: unreachable1,
        clear_docking: unreachable1,
        industry_field: unreachable2,
        disassociate_field: unreachable1,
        delete_storage: unreachable1,
        subsidies: unreachable0,
        invalidate_cargo: unreachable1,
        randomisation_spec: unreachable1,
        random_triggers: unreachable1,
        set_random_triggers: unreachable2,
        random_bits: unreachable1,
        set_random_bits: unreachable2,
        animation_spec: unreachable1,
    };

/// `crate::industry::ConstructionServices` with every callback unreachable.
pub(crate) const INDUSTRY_CONSTRUCTION: crate::industry::ConstructionServices =
    crate::industry::ConstructionServices {
        set_town: unreachable2,
        callback_error: unreachable3,
        clear_tile: unreachable2,
        make_industry: unreachable5,
        set_construction_counter: unreachable2,
        set_construction_stage: unreachable2,
        translated_gfx: unreachable1,
    };

/// `crate::orders::Leaves` with every callback unreachable.
pub(crate) const ORDERS: crate::orders::Leaves = crate::orders::Leaves {
    allocate_list: unreachable0,
    backup: unreachable1,
    backup_can_allocate_item: unreachable0,
    backup_consist: unreachable1,
    backup_vector: unreachable1,
    create_backup: unreachable2,
    delete_backup: unreachable1,
    delete_list: unreachable1,
    list: unreachable1,
    list_can_allocate_item: unreachable0,
    next_backup: unreachable1,
    vector: unreachable1,
    backup_clear_name: unreachable1,
    backup_name: unreachable1,
    backup_service_interval: unreachable1,
    backup_set_name: unreachable2,
    backup_set_service_interval: unreachable2,
    vehicle_set_name: unreachable2,
    base_station_get_if_valid: unreachable1,
    waypoint_get_if_valid: unreachable1,
    debug_check_sanity: unreachable1,
    get_vehicle_cannot_use_station_reason: unreachable2,
    invalidate_vehicle_order: unreachable2,
    append_station: unreachable2,
    clear_order_backup_unsafe: unreachable2,
    base: &VEHICLE,
    depots: ptr::null(),
    scheduler: ptr::null(),
    station_commands: ptr::null(),
    vehicle_transactions: ptr::null(),
};

/// `crate::linkgraph::live::Services` with every callback unreachable.
pub(crate) const LINK_GRAPHS: crate::linkgraph::live::Services = crate::linkgraph::live::Services {
    pool: ptr::null(),
    station_id: unreachable1,
    index: unreachable1,
    delete_graph: unreachable1,
    graph_id: unreachable2,
    node: unreachable2,
    set_link_graph: unreachable3,
    set_node: unreachable3,
    available: unreachable0,
    allocate: unreachable1,
    shared: ptr::null(),
};

/// `crate::station_service::World` with every callback unreachable.
pub(crate) const STATION_WORLD: crate::station_service::World = crate::station_service::World {
    as_station: unreachable1,
    graphs: &LINK_GRAPHS,
    station: unreachable1,
    station_owner: unreachable1,
    station_exclusivity: unreachable1,
    rating_counts: unreachable2,
    get: unreachable1,
    owner: unreachable1,
    pool_size: unreachable0,
    environment: crate::services::EnvironmentServices {
        editor: unreachable0,
        freeform_edges: unreachable0,
    },
    facilities: unreachable1,
    is_station: unreachable1,
    town_statue: unreachable1,
    rating_cheat: unreachable0,
    available: unreachable2,
    cargo_valid: unreachable1,
    passenger_cargo: unreachable1,
    packet_available: unreachable0,
    rating_redraw: unreachable2,
    delete_station: unreachable1,
    append_packet: unreachable4,
    station_list_invalidation: unreachable2,
    mark_tiles: unreachable2,
    cargo_registry: ptr::null(),
    shared: ptr::null(),
};

/// `crate::station_service::Loading` with every callback unreachable.
pub(crate) const STATION_LOADING: crate::station_service::Loading =
    crate::station_service::Loading {
        control: unreachable1,
        part: unreachable1,
        wait_observation: unreachable1,
        cargo_capacity: unreachable1,
        cargo_type: unreachable1,
        unload_type: unreachable1,
        passenger_cargo: unreachable1,
        station_length_penalty: unreachable0,
        current_company: unreachable0,
        vehicle: ptr::null(),
        cargo: ptr::null(),
        set_cargo_unloading: unreachable2,
        set_loading_finished: unreachable2,
        set_stop: unreachable2,
        set_load_ticks: unreachable2,
        subtract_profit: unreachable2,
        indicator: unreachable1,
        show_indicator: unreachable3,
        set_current_company: unreachable1,
        get_payment: unreachable1,
        create_payment: unreachable1,
        delete_payment: unreachable1,
    };

/// `crate::station_service::Links` with every callback unreachable.
pub(crate) const STATION_LINKS: crate::station_service::Links = crate::station_service::Links {
    graphs: &LINK_GRAPHS,
    automatic_distribution: unreachable1,
    order_list: unreachable1,
    order_pool_size: unreachable0,
    order_count: unreachable1,
    order_destination: unreachable2,
    order_vehicle: unreachable1,
    next_shared: unreachable1,
    cargo_type: unreachable1,
    goods_entry: unreachable2,
    get_or_create_data_cargo: unreachable2,
    station_resolver: ptr::null(),
    vehicle_resolver: ptr::null(),
};

/// `crate::vehicle_transactions::TransactionServices` with every callback unreachable.
pub(crate) const VEHICLE_TRANSACTION: crate::vehicle_transactions::TransactionServices =
    crate::vehicle_transactions::TransactionServices {
        shared: &SHARED,
        commands: &COMMANDS,
        cost: &COMMAND_COSTS,
        groups: &FLEET_GROUPS,
        name: unreachable1,
        clear_name: unreachable1,
        set_name: unreachable2,
        interval_clamp: unreachable2,
        set_interval: unreachable4,
        max_name: 0,
    };

/// `crate::vehicle_transactions::CommonServices` with every callback unreachable.
pub(crate) const VEHICLE_COMMON: crate::vehicle_transactions::CommonServices =
    crate::vehicle_transactions::CommonServices {
        base: &VEHICLE_TRANSACTION,
        transactions: &FLEET_TRANSACTIONS,
        vehicles: &VEHICLE,
        orders: &ORDERS,
        aircraft_start: unreachable1,
        value: unreachable1,
        valid_cargo: unreachable1,
    };

/// `crate::vehicle_transactions::SelectionServices` with every callback unreachable.
pub(crate) const VEHICLE_SELECTION: crate::vehicle_transactions::SelectionServices =
    crate::vehicle_transactions::SelectionServices {
        groups: &FLEET_GROUPS,
        transactions: &FLEET_TRANSACTIONS,
        vehicles: &VEHICLE,
        links: &STATION_LINKS,
        shared: &SHARED,
        in_depot: unreachable1,
        list_clear: unreachable1,
        list_push: unreachable2,
    };

/// `crate::vehicle::GroundServices` for road vehicles, naming `GROUND_VEHICLE`.
pub(crate) const ROAD_GROUND: crate::vehicle::GroundServices = crate::vehicle::GroundServices {
    physics: &GROUND_VEHICLE,
};

/// `crate::vehicle_transactions::refit::Services` with every callback unreachable.
pub(crate) const REFIT: crate::vehicle_transactions::refit::Services =
    crate::vehicle_transactions::refit::Services {
        common: &VEHICLE_COMMON,
        selection: &VEHICLE_SELECTION,
        cargo: &CARGO_STORAGE,
        train: &TRAIN_LEAVES,
        road: &ROAD_LEAVES,
        aircraft: &AIRCRAFT_LEAVES,
        ship: &SHIP_LEAVES,
        road_ground: &ROAD_GROUND,
        capabilities: &crate::engine_capabilities::TEST_TABLE,
        cargo_kind: unreachable1,
        set_cargo_kind: unreachable3,
        invalidate_chain: unreachable1,
        aircraft_handle: unreachable1,
    };

/// `crate::vehicle::visits::Services` with every callback unreachable.
pub(crate) const VISITS: crate::vehicle::visits::Services = crate::vehicle::visits::Services {
    hide_filling_percent: unreachable1,
    last_loading_station: unreachable1,
    last_loading_tick: unreachable1,
    links: &STATION_LINKS,
    loading: &STATION_LOADING,
    refit: &REFIT,
    schedule: &crate::linkgraph_schedule::TEST_TABLE,
    set_last_loading_station: unreachable2,
    set_last_loading_tick: unreachable2,
    set_trip_occupancy: unreachable2,
    shared: &SHARED,
    station: &STATION_WORLD,
};

/// `crate::services::RandomServices` with every callback unreachable.
pub(crate) const RANDOM: crate::services::RandomServices = crate::services::RandomServices {
    save: unreachable0,
    restore: unreachable1,
    set_seed: unreachable1,
};

/// `crate::engine::Services` with every callback unreachable.
pub(crate) const ENGINE: crate::engine::Services = crate::engine::Services {
    add_remove_engine_from_autoreplace_and_build_windows: unreachable1,
    capabilities: &crate::engine_capabilities::TEST_TABLE,
    company: &COMPANY,
    get_engine_category_name: unreachable1,
    rng: &RANDOM,
    shared: ptr::null(),
    show_engine_preview_window: unreachable1,
    types: &TYPE_AVAILABILITY,
};

/// `crate::type_availability::Services` with every callback unreachable.
pub(crate) const TYPE_AVAILABILITY: crate::type_availability::Services =
    crate::type_availability::Services {
        avail_railtypes: unreachable1,
        avail_roadtypes: unreachable1,
        capabilities: ptr::null(),
        environment: ptr::null(),
        identity: ptr::null(),
        road_badges: unreachable1,
        road_cost_multiplier: unreachable1,
        road_flags: unreachable1,
        road_info: unreachable1,
        road_introduces_roadtypes: unreachable1,
        road_introduction_date: unreachable1,
        road_introduction_required_roadtypes: unreachable1,
        road_label: unreachable1,
        road_maintenance_multiplier: unreachable1,
        road_powered_roadtypes: unreachable1,
        shared: ptr::null(),
    };

/// `crate::subsidy::Services` with every callback unreachable.
pub(crate) const SUBSIDY: crate::subsidy::Services = crate::subsidy::Services {
    shared: ptr::null(),
    town: ptr::null(),
    industry: ptr::null(),
    industry_owner: unreachable1,
    industry_id: unreachable1,
    next_industry: unreachable1,
    has_source_flag: unreachable2,
    set_source_flag: unreachable2,
    clear_source_flags: unreachable1,
    valid_source: unreachable1,
    can_allocate: unreachable0,
    allocate: unreachable4,
    destroy: unreachable1,
    duration: unreachable0,
    multiplier: unreachable0,
    cargo_valid: unreachable1,
    manual: unreachable1,
    manual_pax: unreachable0,
    any_manual: unreachable0,
    dirty: unreachable0,
    station: unreachable1,
    assert_destination: unreachable1,
};
