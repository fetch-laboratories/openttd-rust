/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `settings_type.h`: the settings records and their storage.
//!
//! [`settings_game`], [`settings_newgame`] and [`settings_client`] are the process-wide objects
//! `_settings_game`, `_settings_newgame` and `_settings_client`. C++ declares them and reads and
//! writes their members in place, so every
//! member either language can write is a [`Cell`], which has the layout of its content; only the
//! nested records are plain. One read is one field-sized load at the point where the original
//! reads the setting.
//!
//! **Contract.** The game-state mutex serializes every access. No reference to a cell's content
//! outlives the statement that takes it. A link graph worker reads its job's copy. One read is
//! outside the mutex, as in the original: a debug line printed off the game thread loads
//! `gui.show_date_in_logs`.
use crate::cargo_type::CargoType;
use crate::cargotype::{CargoClass, CargoClasses, cargo_spec_get};
use crate::command_type::CommandPauseLevel;
use crate::economy_type::EconomyType;
use crate::game_state::GameState;
use crate::genworld::LandscapeGenerator;
use crate::gfx_type::Colours;
use crate::heightmap::HeightmapRotation;
use crate::industrytype::NativeVec;
use crate::landscape_type::{BorderFlags, LandscapeType};
use crate::linkgraph_type::DistributionType;
use crate::network_type::{NetworkAuthorizedKeys, ServerGameType};
use crate::order_type::OrderStopLocation;
use crate::signal_type::SignalType;
use crate::timer_game_calendar::CalendarYear;
use crate::timetable::TimetableMode;
use crate::town_type::{TownCargoGenMode, TownFounding, TownLayout};
use crate::trees::ExtraTreePlacement;
use crate::vehicle_type::AccelerationModel;
use crate::zoom_type::ZoomLevel;
use std::cell::Cell;

/// Native `SettingsProfile : uint8_t`: settings profiles and highscore tables. Every underlying
/// byte remains valid.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsProfile(u8);
crate::enum_type::impl_underlying!(SettingsProfile, u8; to_underlying);
impl SettingsProfile {
    /// Easy difficulty.
    pub const SP_EASY: Self = Self(0);
    /// No profile, special "custom" highscore.
    pub const SP_CUSTOM: Self = Self(3);
    /// End of saved highscore tables.
    pub const SP_SAVED_HIGHSCORE_END: Self = Self(4);
    /// Special "multiplayer" highscore. Not saved, always specific to the current game.
    pub const SP_MULTIPLAYER: Self = Self::SP_SAVED_HIGHSCORE_END;
    /// End of highscore tables.
    pub const SP_HIGHSCORE_END: Self = Self(5);
}

crate::abi::shared_records! {
    fn abi_record;
    /// Canonical construction-rate settings, embedded in `ConstructionSettings`.
    "OpenTTDConstructionLimits" ["settings"] => pub struct ConstructionLimits {
        /// How many tile heights may, over a long period, be terraformed per 65536 frames?
        pub terraform_per_64k_frames: Cell<u32>,
        /// How many tile heights may, over a short period, be terraformed?
        pub terraform_frame_burst: Cell<u16>,
        /// How many tiles may, over a long period, be cleared per 65536 frames?
        pub clear_per_64k_frames: Cell<u32>,
        /// How many tiles may, over a short period, be cleared?
        pub clear_frame_burst: Cell<u16>,
        /// How many trees may, over a long period, be planted per 65536 frames?
        pub tree_per_64k_frames: Cell<u32>,
        /// How many trees may, over a short period, be planted?
        pub tree_frame_burst: Cell<u16>,
        /// How many tiles may, over a long period, be purchased or have objects built on them
        /// per 65536 frames?
        pub build_object_per_64k_frames: Cell<u32>,
        /// How many tiles may, over a short period, be purchased or have objects built on them?
        pub build_object_frame_burst: Cell<u16>,
    }
    /// Settings related to the difficulty of the game.
    "DifficultySettings" ["settings"] => pub struct DifficultySettings {
        /// Unused value, used to load old savegames.
        pub competitor_start_time: Cell<u8>,
        /// Unused value, used to load old savegames.
        pub competitor_intelligence: Cell<u8>,
        /// The number of competitors (AIs).
        pub max_no_competitors: Cell<u8>,
        /// The interval (in minutes) between adding competitors.
        pub competitors_interval: Cell<u16>,
        /// The amount of towns.
        pub number_towns: Cell<u8>,
        /// The industry density. @see [`IndustryDensity`].
        pub industry_density: Cell<IndustryDensity>,
        /// The maximum initial loan.
        pub max_loan: Cell<u32>,
        /// Amount of interest (to pay over the loan).
        pub initial_interest: Cell<u8>,
        /// Amount of money spent on vehicle running cost.
        pub vehicle_costs: Cell<u8>,
        /// The speed at which the AI builds.
        pub competitor_speed: Cell<u8>,
        /// Likelihood of vehicles breaking down.
        pub vehicle_breakdowns: Cell<u8>,
        /// Payment multiplier for subsidized deliveries.
        pub subsidy_multiplier: Cell<u8>,
        /// Duration of subsidies.
        pub subsidy_duration: Cell<u16>,
        /// How expensive is building.
        pub construction_cost: Cell<u8>,
        /// The mountainousness of the landscape.
        pub terrain_type: Cell<u8>,
        /// The amount of seas/lakes.
        pub quantity_sea_lakes: Cell<u8>,
        /// How volatile is the economy.
        pub economy: Cell<bool>,
        /// Reversing at stations or not.
        pub line_reverse_mode: Cell<bool>,
        /// Are disasters enabled.
        pub disasters: Cell<bool>,
        /// Minimum required town ratings to be allowed to demolish stuff.
        pub town_council_tolerance: Cell<u8>,
        /// Whether spending money despite negative balance is allowed.
        pub infinite_money: Cell<bool>,
    }
    /// Settings related to the creation of games.
    "GameCreationSettings" ["settings"] => pub struct GameCreationSettings {
        /// Noise seed for world generation.
        pub generation_seed: Cell<u32>,
        /// Starting date.
        pub starting_year: Cell<CalendarYear> => "TimerGameCalendar::Year",
        /// Scoring end date.
        pub ending_year: Cell<CalendarYear> => "TimerGameCalendar::Year",
        /// X size of map.
        pub map_x: Cell<u8>,
        /// Y size of map.
        pub map_y: Cell<u8>,
        /// The landscape generator.
        pub land_generator: Cell<LandscapeGenerator>,
        /// Distance oil refineries allowed from map edge.
        pub oil_refinery_limit: Cell<u8>,
        /// The configured snow line height (deduced from `snow_coverage`).
        pub snow_line_height: Cell<u8>,
        /// The amount of snow coverage on the map.
        pub snow_coverage: Cell<u8>,
        /// The amount of desert coverage on the map.
        pub desert_coverage: Cell<u8>,
        /// Highest mountain for heightmap (towards what it scales).
        pub heightmap_height: Cell<u8>,
        /// How rough is the terrain from 0-3.
        pub tgen_smoothness: Cell<u8>,
        /// The tree placer algorithm.
        pub tree_placer: Cell<TreePlacer>,
        /// Rotation director for the heightmap.
        pub heightmap_rotation: Cell<HeightmapRotation>,
        /// Land height a flat world gets in SE.
        pub se_flat_world_height: Cell<u8>,
        /// The town name generator used for town names.
        pub town_name: Cell<u8>,
        /// The landscape we're currently in.
        pub landscape: Cell<LandscapeType> => "LandscapeType",
        /// Bitset of the borders that are water.
        pub water_borders: Cell<BorderFlags> => "BorderFlags",
        /// Presets for map border options.
        pub water_border_presets: Cell<u8> => "BorderFlagPresets",
        /// Manually entered number of towns.
        pub custom_town_number: Cell<u16>,
        /// Manually entered number of industries.
        pub custom_industry_number: Cell<u16>,
        /// Variety level applied to TGP.
        pub variety: Cell<u8>,
        /// Manually entered height for TGP to aim for.
        pub custom_terrain_type: Cell<u8>,
        /// Manually entered percentage of water in the map.
        pub custom_sea_level: Cell<u8>,
        /// The minimum river length.
        pub min_river_length: Cell<u8>,
        /// The amount of randomicity for the route finding.
        pub river_route_random: Cell<u8>,
        /// The amount of rivers.
        pub amount_of_rivers: Cell<u8>,
    }
    /// Settings related to construction in-game.
    "ConstructionSettings" ["settings"] => pub struct ConstructionSettings {
        /// The maximum allowed heightlevel.
        pub map_height_limit: Cell<u8>,
        /// Allow building on slopes.
        pub build_on_slopes: Cell<bool>,
        /// Allow terraforming under things.
        pub autoslope: Cell<bool>,
        /// Maximum length of bridges.
        pub max_bridge_length: Cell<u16>,
        /// Maximum height of bridges.
        pub max_bridge_height: Cell<u8>,
        /// Maximum length of tunnels.
        pub max_tunnel_length: Cell<u16>,
        /// Show signals on left / driving / right side.
        pub train_signal_side: Cell<u8>,
        /// Extra dynamite.
        pub extra_dynamite: Cell<bool>,
        /// Allow building of drive-through road stops on town owned roads.
        pub road_stop_on_town_road: Cell<bool>,
        /// Allow building of drive-through road stops on roads owned by competitors.
        pub road_stop_on_competitor_road: Cell<bool>,
        /// Allow building of level crossings with competitor roads or rails.
        pub crossing_with_competitor: Cell<bool>,
        /// Type of (raw) industry construction (none, "normal", prospecting).
        pub raw_industry_construction: Cell<u8>,
        /// The amount of flat land around an industry.
        pub industry_platform: Cell<u8>,
        /// Allow terraforming the tiles at the map edges.
        pub freeform_edges: Cell<bool>,
        /// (dis)allow building extra trees in-game.
        pub extra_tree_placement: Cell<ExtraTreePlacement>,
        /// Level/amount of commands that can't be executed while paused.
        pub command_pause_level: Cell<CommandPauseLevel> => "CommandPauseLevel",
        /// The limits on construction by companies.
        pub limits: ConstructionLimits,
    }
    /// Settings related to the AI.
    #[expect(
        clippy::struct_field_names,
        reason = "the original's member names, which the C++ declaration and the setting tables use"
    )]
    "AISettings" ["settings"] => pub struct AISettings {
        /// So we allow AIs in multiplayer.
        pub ai_in_multiplayer: Cell<bool>,
        /// Disable types for AI.
        pub ai_disable_veh_train: Cell<bool>,
        /// Disable types for AI.
        pub ai_disable_veh_roadveh: Cell<bool>,
        /// Disable types for AI.
        pub ai_disable_veh_aircraft: Cell<bool>,
        /// Disable types for AI.
        pub ai_disable_veh_ship: Cell<bool>,
    }
    /// Settings related to scripts.
    "ScriptSettings" ["settings"] => pub struct ScriptSettings {
        /// Max opcode calls till scripts will suspend.
        pub script_max_opcode_till_suspend: Cell<u32>,
        /// Limit on memory a single script instance may have allocated.
        pub script_max_memory_megabytes: Cell<u32>,
    }
    /// Settings related to the yet another pathfinder.
    "YAPFSettings" ["settings"] => pub struct YAPFSettings {
        /// Stop path-finding when this number of nodes visited.
        pub max_search_nodes: Cell<u32>,
        /// What is the maximum penalty that may be endured for going to a depot.
        pub maximum_go_to_depot_penalty: Cell<u32>,
        /// Penalty for up-hill slope.
        pub road_slope_penalty: Cell<u32>,
        /// Penalty for curves.
        pub road_curve_penalty: Cell<u32>,
        /// Penalty for level crossing.
        pub road_crossing_penalty: Cell<u32>,
        /// Penalty for going through a drive-through road stop.
        pub road_stop_penalty: Cell<u32>,
        /// Penalty multiplied by the fill percentage of a drive-through road stop.
        pub road_stop_occupied_penalty: Cell<u32>,
        /// Penalty multiplied by the fill percentage of a road bay.
        pub road_stop_bay_occupied_penalty: Cell<u32>,
        /// Treat first red two-way signal as dead end.
        pub rail_firstred_twoway_eol: Cell<bool>,
        /// Penalty for first red signal.
        pub rail_firstred_penalty: Cell<u32>,
        /// Penalty for first red exit signal.
        pub rail_firstred_exit_penalty: Cell<u32>,
        /// Penalty for last red signal.
        pub rail_lastred_penalty: Cell<u32>,
        /// Penalty for last red exit signal.
        pub rail_lastred_exit_penalty: Cell<u32>,
        /// Penalty for non-target station tile.
        pub rail_station_penalty: Cell<u32>,
        /// Penalty for up-hill slope.
        pub rail_slope_penalty: Cell<u32>,
        /// Penalty for curve.
        pub rail_curve45_penalty: Cell<u32>,
        /// Penalty for 90-deg curve.
        pub rail_curve90_penalty: Cell<u32>,
        /// Penalty for reversing in the depot.
        pub rail_depot_reverse_penalty: Cell<u32>,
        /// Penalty for level crossing.
        pub rail_crossing_penalty: Cell<u32>,
        /// Max. number of signals taken into consideration in look-ahead load balancer.
        pub rail_look_ahead_max_signals: Cell<u32>,
        /// Constant in polynomial penalty function.
        pub rail_look_ahead_signal_p0: Cell<i32>,
        /// Constant in polynomial penalty function.
        pub rail_look_ahead_signal_p1: Cell<i32>,
        /// Constant in polynomial penalty function.
        pub rail_look_ahead_signal_p2: Cell<i32>,
        /// Penalty for crossing a reserved tile.
        pub rail_pbs_cross_penalty: Cell<u32>,
        /// Penalty for crossing a reserved station tile.
        pub rail_pbs_station_penalty: Cell<u32>,
        /// Penalty for passing a pbs signal from the backside.
        pub rail_pbs_signal_back_penalty: Cell<u32>,
        /// Penalty for passing a double slip switch.
        pub rail_doubleslip_penalty: Cell<u32>,
        /// Penalty for longer station platform than train.
        pub rail_longer_platform_penalty: Cell<u32>,
        /// Penalty for longer station platform than train (per tile).
        pub rail_longer_platform_per_tile_penalty: Cell<u32>,
        /// Penalty for shorter station platform than train.
        pub rail_shorter_platform_penalty: Cell<u32>,
        /// Penalty for shorter station platform than train (per tile).
        pub rail_shorter_platform_per_tile_penalty: Cell<u32>,
        /// Penalty for 45-deg curve for ships.
        pub ship_curve45_penalty: Cell<u32>,
        /// Penalty for 90-deg curve for ships.
        pub ship_curve90_penalty: Cell<u32>,
    }
    /// Settings related to all pathfinders.
    "PathfinderSettings" ["settings"] => pub struct PathfinderSettings {
        /// Buggy road vehicle queueing.
        pub roadveh_queue: Cell<bool>,
        /// Forbid trains to make 90 deg turns.
        pub forbid_90_deg: Cell<bool>,
        /// Whether to reverse at signals at all.
        pub reverse_at_signals: Cell<bool>,
        /// Waitingtime in days before a oneway signal.
        pub wait_oneway_signal: Cell<u8>,
        /// Waitingtime in days before a twoway signal.
        pub wait_twoway_signal: Cell<u8>,
        /// Always reserve paths regardless of signal type.
        pub reserve_paths: Cell<bool>,
        /// How long to wait for a path reservation.
        pub wait_for_pbs_path: Cell<u8>,
        /// Ticks between checks for a free path.
        pub path_backoff_interval: Cell<u8>,
        /// Pathfinder settings for the yet another pathfinder.
        pub yapf: YAPFSettings,
    }
    /// Settings related to orders.
    "OrderSettings" ["settings"] => pub struct OrderSettings {
        /// Improved loading algorithm.
        pub improved_load: Cell<bool>,
        /// Load vehicles gradually.
        pub gradual_loading: Cell<bool>,
        /// Only send the goods to station if a train has been there.
        pub selectgoods: Cell<bool>,
        /// Don't send vehicles to depot when breakdowns are disabled.
        pub no_servicing_if_no_breakdowns: Cell<bool>,
        /// Service helicopters at helipads automatically (no need to send to depot).
        pub serviceathelipad: Cell<bool>,
        /// Make trains longer than the station load more slowly.
        pub station_length_loading_penalty: Cell<bool>,
    }
    /// Settings related to vehicles.
    "VehicleSettings" ["settings"] => pub struct VehicleSettings {
        /// Maximum length for trains.
        pub max_train_length: Cell<u8>,
        /// Amount of smoke/sparks locomotives produce.
        pub smoke_amount: Cell<u8>,
        /// Realistic acceleration for trains.
        pub train_acceleration_model: Cell<AccelerationModel>,
        /// Realistic acceleration for road vehicles.
        pub roadveh_acceleration_model: Cell<AccelerationModel>,
        /// Steepness of hills for trains when using realistic acceleration.
        pub train_slope_steepness: Cell<u8>,
        /// Steepness of hills for road vehicles when using realistic acceleration.
        pub roadveh_slope_steepness: Cell<u8>,
        /// Enable wagon speed limits.
        pub wagon_speed_limits: Cell<bool>,
        /// When true, the elrails are disabled.
        pub disable_elrails: Cell<bool>,
        /// Max trains in game per company.
        pub max_trains: Cell<u16> => "UnitID",
        /// Max trucks in game per company.
        pub max_roadveh: Cell<u16> => "UnitID",
        /// Max planes in game per company.
        pub max_aircraft: Cell<u16> => "UnitID",
        /// Max ships in game per company.
        pub max_ships: Cell<u16> => "UnitID",
        /// Divisor for speed of aircraft.
        pub plane_speed: Cell<u8>,
        /// Value to multiply the weight of cargo by.
        pub freight_trains: Cell<u8>,
        /// Enable dynamic allocation of engine data.
        pub dynamic_engines: Cell<bool>,
        /// Never expire vehicles.
        pub never_expire_vehicles: Cell<bool>,
        /// Extend vehicle life by this many years.
        pub extend_vehicle_life: Cell<u8>,
        /// The side of the road vehicles drive on.
        pub road_side: Cell<u8>,
        /// Number of plane crashes, 0 = none, 1 = reduced, 2 = normal.
        pub plane_crashes: Cell<u8>,
    }
    /// Settings related to the economy.
    "EconomySettings" ["settings"] => pub struct EconomySettings {
        /// Disable inflation.
        pub inflation: Cell<bool>,
        /// Enable bribing the local authority.
        pub bribe: Cell<bool>,
        /// Economy type (original/smooth/frozen).
        pub r#type: Cell<EconomyType> => "EconomyType",
        /// Percentage of leg payment to virtually pay in feeder systems.
        pub feeder_payment_share: Cell<u8>,
        /// Distance for town local authority, default 20.
        pub dist_local_authority: Cell<u8>,
        /// Allow buying exclusive rights.
        pub exclusive_rights: Cell<bool>,
        /// Allow funding new buildings.
        pub fund_buildings: Cell<bool>,
        /// Allow funding local road reconstruction.
        pub fund_roads: Cell<bool>,
        /// Allow giving other companies money.
        pub give_money: Cell<bool>,
        /// Roadworks remove unnecessary `RoadBits`.
        pub mod_road_rebuild: Cell<bool>,
        /// Allow many industries of the same type per town.
        pub multiple_industry_per_town: Cell<bool>,
        /// Town growth rate.
        pub town_growth_rate: Cell<u8>,
        /// The number of cities to build. These start off larger and grow twice as fast.
        pub larger_towns: Cell<u8>,
        /// Multiplier for the initial size of the cities compared to towns.
        pub initial_city_size: Cell<u8>,
        /// Select town layout, @see [`TownLayout`].
        pub town_layout: Cell<TownLayout> => "TownLayout",
        /// Algorithm for generating cargo from houses, @see [`TownCargoGenMode`].
        pub town_cargogen_mode: Cell<TownCargoGenMode> => "TownCargoGenMode",
        /// Towns are allowed to build roads (always allowed when generating world / in SE).
        pub allow_town_roads: Cell<bool>,
        /// Town founding.
        pub found_town: Cell<TownFounding> => "TownFounding",
        /// Players are allowed to place town houses.
        pub place_houses: Cell<PlaceHouses> => "PlaceHouses",
        /// Build new airports when the town noise level is still within accepted limits.
        pub station_noise_level: Cell<bool>,
        /// Population to base decision on noise evaluation (@see `town_council_tolerance`).
        pub town_noise_population: [Cell<u16>; 4],
        /// Towns are allowed to build level crossings.
        pub allow_town_level_crossings: Cell<bool>,
        /// Enable monthly maintenance fee for owner infrastructure.
        pub infrastructure_maintenance: Cell<bool>,
        /// Time units to use for the game economy, either calendar or wallclock.
        pub timekeeping_units: Cell<TimekeepingUnits> => "TimekeepingUnits",
        /// Minutes per calendar year. Special value 0 means that calendar time is frozen.
        pub minutes_per_calendar_year: Cell<u16>,
        /// Scale cargo production of towns by this percentage.
        pub town_cargo_scale: Cell<u16>,
        /// Scale cargo production of industries by this percentage.
        pub industry_cargo_scale: Cell<u16>,
    }
    /// Settings related to stations.
    "StationSettings" ["settings"] => pub struct StationSettings {
        /// Different-size catchment areas.
        pub modified_catchment: Cell<bool>,
        /// Company stations can serve industries with attached neutral stations.
        pub serve_neutral_industries: Cell<bool>,
        /// Allow to join non-adjacent stations.
        pub distant_join_stations: Cell<bool>,
        /// Never expire airports.
        pub never_expire_airports: Cell<bool>,
        /// Amount a station may spread.
        pub station_spread: Cell<u8>,
    }
    /// Settings related to currency/unit systems.
    "LocaleSettings" ["settings"] => pub struct LocaleSettings {
        /// Currency we currently use.
        pub currency: Cell<u8>,
        /// Unit system for velocity of trains and road vehicles.
        pub units_velocity: Cell<u8>,
        /// Unit system for velocity of ships and aircraft.
        pub units_velocity_nautical: Cell<u8>,
        /// Unit system for power.
        pub units_power: Cell<u8>,
        /// Unit system for weight.
        pub units_weight: Cell<u8>,
        /// Unit system for volume.
        pub units_volume: Cell<u8>,
        /// Unit system for force.
        pub units_force: Cell<u8>,
        /// Unit system for height.
        pub units_height: Cell<u8>,
        /// Thousand separator for non-currencies.
        pub digit_group_separator: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// Thousand separator for currencies.
        pub digit_group_separator_currency: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// Decimal separator.
        pub digit_decimal_separator: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
    }
    /// All settings together for the game.
    "GameSettings" ["settings"] => pub struct GameSettings {
        /// Settings related to the difficulty.
        pub difficulty: DifficultySettings,
        /// Settings used during the creation of a game (map).
        pub game_creation: GameCreationSettings,
        /// Construction of things in-game.
        pub construction: ConstructionSettings,
        /// What may the AI do?
        pub ai: AISettings,
        /// Settings for scripts.
        pub script: ScriptSettings,
        /// Settings for all pathfinders.
        pub pf: PathfinderSettings,
        /// Settings related to orders.
        pub order: OrderSettings,
        /// Options for vehicles.
        pub vehicle: VehicleSettings,
        /// Settings to change the economy.
        pub economy: EconomySettings,
        /// Settings for link graph calculations.
        pub linkgraph: Cell<LinkGraphSettings>,
        /// Settings related to station management.
        pub station: StationSettings,
        /// Settings related to used currency/unit system in the current game.
        pub locale: LocaleSettings,
    }
    /// Settings related to the GUI and other stuff that is not saved in the savegame.
    "GUISettings" ["settings"] => pub struct GUISettings {
        /// New full load calculation, any cargo must be full read from pre v93 savegames.
        pub sg_full_load_any: Cell<bool>,
        /// If a vehicle can't find its destination, show a warning.
        pub lost_vehicle_warn: Cell<bool>,
        /// Perform order reviews on vehicles.
        pub order_review_system: Cell<u8>,
        /// If a vehicle isn't generating income, show a warning.
        pub vehicle_income_warn: Cell<bool>,
        /// If a vehicle is getting old, show a warning.
        pub old_vehicle_warn: Cell<bool>,
        /// Show finances at end of year.
        pub show_finances: Cell<bool>,
        /// `TTDPatch` compatible nonstop handling read from pre v93 savegames.
        pub sg_new_nonstop: Cell<bool>,
        /// `TTDPatch` compatible nonstop handling.
        pub new_nonstop: Cell<bool>,
        /// What is the default stop location of trains?
        pub stop_location: Cell<OrderStopLocation> => "OrderStopLocation",
        /// Scroll when moving mouse to the edge (see `ViewportAutoscrolling`).
        pub auto_scrolling: Cell<u8>,
        /// Duration of error message.
        pub errmsg_duration: Cell<u8>,
        /// Time required to activate a hover event, in milliseconds.
        pub hover_delay_ms: Cell<u16>,
        /// Display terraform toolbar when displaying rail, road, water and airport toolbars.
        pub link_terraform_toolbar: Cell<bool>,
        /// Colour used for land and heightmap at the smallmap.
        pub smallmap_land_colour: Cell<u8>,
        /// Linkgraph overlay colours.
        pub linkgraph_colours: Cell<u8>,
        /// Viewport scroll mode.
        pub scroll_mode: Cell<u8>,
        /// Smooth scroll viewports.
        pub smooth_scroll: Cell<bool>,
        /// Show a permanent tooltip when dragging tools.
        pub measure_tooltip: Cell<bool>,
        /// Options for displaying company liveries, 0=none, 1=self, 2=all.
        pub liveries: Cell<u8>,
        /// Choose the chat message target with `<ENTER>`, true=all clients, false=your team.
        pub prefer_teamchat: Cell<bool>,
        /// Use the "advanced" vehicle list.
        pub advanced_vehicle_list: Cell<u8>,
        /// Show loading indicators.
        pub loading_indicators: Cell<u8>,
        /// The default rail type for the rail GUI.
        pub default_rail_type: Cell<u8>,
        /// Position of toolbars, 0=left, 1=center, 2=right.
        pub toolbar_pos: Cell<u8>,
        /// Position of statusbar, 0=left, 1=center, 2=right.
        pub statusbar_pos: Cell<u8>,
        /// Windows snap at each other if closer than this.
        pub window_snap_radius: Cell<u8>,
        /// Soft limit of maximum number of non-stickied non-vital windows (0 = no limit).
        pub window_soft_limit: Cell<u8>,
        /// Minimum zoom out level.
        pub zoom_min: Cell<ZoomLevel> => "ZoomLevel",
        /// Maximum zoom out level.
        pub zoom_max: Cell<ZoomLevel> => "ZoomLevel",
        /// Maximum zoom level at which higher-resolution alternative sprites will be used (if
        /// available) instead of scaling a lower resolution sprite.
        pub sprite_zoom_min: Cell<ZoomLevel> => "ZoomLevel",
        /// How often should we do autosaves?
        pub autosave_interval: Cell<u32>,
        /// Should we do threaded saves?
        pub threaded_saves: Cell<bool>,
        /// Name the autosave in a different way.
        pub keep_all_autosave: Cell<bool>,
        /// Save an autosave when you quit the game, but do not ask "Do you really want to quit?".
        pub autosave_on_exit: Cell<bool>,
        /// Save an autosave when you get disconnected from a network game with an error?
        pub autosave_on_network_disconnect: Cell<bool>,
        /// Should the default savegame/screenshot name use long dates (31th Dec 2008), short dates
        /// (31-12-2008) or ISO dates (2008-12-31).
        pub date_format_in_default_names: Cell<u8>,
        /// Controls how many autosavegames are made before the game starts to overwrite (names them
        /// 0 to `max_num_autosaves` - 1).
        pub max_num_autosaves: Cell<u8>,
        /// Show the population of a town in its label?
        pub population_in_label: Cell<bool>,
        /// Should we emulate right mouse clicking?
        pub right_mouse_btn_emulation: Cell<u8>,
        /// Scrolling using the scroll wheel?
        pub scrollwheel_scrolling: Cell<u8>,
        /// How much 'wheel' per incoming event from the OS?
        pub scrollwheel_multiplier: Cell<u8>,
        /// Show arrivals and departures in vehicle timetables.
        pub timetable_arrival_departure: Cell<bool>,
        /// Close window with right click.
        pub right_click_wnd_close: Cell<u8> => "RightClickClose",
        /// Should toolbar dropdown buttons autoselect when releasing the mouse button.
        pub toolbar_dropdown_autoselect: Cell<bool>,
        /// Whether to start new games paused or not.
        pub pause_on_newgame: Cell<bool>,
        /// Select which signal types are shown in the signal GUI.
        pub signal_gui_mode: Cell<u8> => "SignalGUISettings",
        /// Which signal types to cycle with the build signal tool.
        pub cycle_signal_types: Cell<u8> => "SignalCycleSettings",
        /// The default signal type, which is set automatically by the last signal used. Not
        /// available in Settings.
        pub default_signal_type: Cell<SignalType> => "SignalType",
        /// When does newspaper become coloured?
        pub coloured_news_year: Cell<CalendarYear> => "TimerGameCalendar::Year",
        /// Time units for timetables: days, seconds, or ticks.
        pub timetable_mode: Cell<TimetableMode> => "TimetableMode",
        /// Allow quick access to 'goto button' in vehicle orders window.
        pub quick_goto: Cell<bool>,
        /// Automatically switch to euro in 2002.
        pub auto_euro: Cell<bool>,
        /// Many signals density.
        pub drag_signals_density: Cell<u8>,
        /// Keep fixed distance between signals when dragging.
        pub drag_signals_fixed_distance: Cell<bool>,
        /// Build semaphore signals automatically before this year.
        pub semaphore_build_before: Cell<CalendarYear> => "TimerGameCalendar::Year",
        /// How much longer than the news message "age" should we keep the message in the history.
        pub news_message_timeout: Cell<u8>,
        /// Highlight reserved tracks.
        pub show_track_reservation: Cell<bool>,
        /// The number of platforms to default on for rail stations.
        pub station_numtracks: Cell<u8>,
        /// The platform length, in tiles, for rail stations.
        pub station_platlength: Cell<u8>,
        /// Whether drag and drop is enabled for stations.
        pub station_dragdrop: Cell<bool>,
        /// Whether to highlight coverage area.
        pub station_show_coverage: Cell<bool>,
        /// Keep the building tools active after usage.
        pub persistent_buildingtools: Cell<bool>,
        /// Layout of expenses window.
        pub expenses_layout: Cell<bool>,
        /// The numbers of `NewGRF`s we found during the last scan.
        pub last_newgrf_count: Cell<u32>,
        /// The number of missing strings before showing the warning.
        pub missing_strings_threshold: Cell<u8>,
        /// The thickness of the lines in the various graph guis.
        pub graph_line_thickness: Cell<u8>,
        /// Mouse gesture to trigger the OSK.
        pub osk_activation: Cell<u8>,
        /// Default colour scheme for the company to start a new game with.
        pub starting_colour: Cell<Colours> => "Colours",
        /// Default secondary colour scheme for the company to start a new game with.
        pub starting_colour_secondary: Cell<Colours> => "Colours",
        /// Show the name of the `NewGRF` in the build vehicle window.
        pub show_newgrf_name: Cell<bool>,
        /// Show the cargoes the vehicles can carry in the list windows.
        pub show_cargo_in_vehicle_lists: Cell<bool>,
        /// Automatically remove signals when in the way during rail construction.
        pub auto_remove_signals: Cell<bool>,
        /// How often we refresh the screen (time between draw-ticks).
        pub refresh_rate: Cell<u16>,
        /// Game speed to use when fast-forward is enabled.
        pub fast_forward_speed_limit: Cell<u16>,
        /// The minimum amount of time items should be in the console backlog before they will be
        /// removed in ~3 seconds granularity.
        pub console_backlog_timeout: Cell<u16>,
        /// The minimum amount of items in the console backlog before items will be removed.
        pub console_backlog_length: Cell<u16>,
        /// The order of grouping cargo entries in the station gui.
        pub station_gui_group_order: Cell<u8>,
        /// Sort cargo entries in the station gui by station name or amount.
        pub station_gui_sort_by: Cell<u8>,
        /// The sort order of entries in the station gui - ascending or descending.
        pub station_gui_sort_order: Cell<u8>,
        /// Width of the chat box in percent.
        pub network_chat_box_width_pct: Cell<u16>,
        /// Height of the chat box in lines.
        pub network_chat_box_height: Cell<u8>,
        /// Timeout of chat messages in seconds.
        pub network_chat_timeout: Cell<u16>,
        /// Print non-fatal warnings in console (>= 1), copy debug output to console (== 2).
        pub developer: Cell<u8>,
        /// Whether to show dates in console logs.
        pub show_date_in_logs: Cell<bool>,
        /// Activate `NewGRF` developer tools and allow modifying `NewGRF`s in an existing game.
        pub newgrf_developer_tools: Cell<bool>,
        /// Activate AI/GS developer tools.
        pub ai_developer_tools: Cell<bool>,
        /// Activate scenario developer: allow modifying `NewGRF`s in an existing game.
        pub scenario_developer: Cell<bool>,
        /// Selected restriction mode in adv. settings GUI. @see `RestrictionMode`.
        pub settings_restriction_mode: Cell<u8>,
        /// Whether to show old versions in the `NewGRF` list.
        pub newgrf_show_old_versions: Cell<bool>,
        /// Default palette to use for `NewGRF`s without action 14 palette information.
        pub newgrf_default_palette: Cell<u8>,
        /// Bevels are scaled with GUI scale.
        pub scale_bevels: Cell<bool>,
    }
    /// Settings related to sound effects.
    "SoundSettings" ["settings"] => pub struct SoundSettings {
        /// Play a ticker sound when a news item is published.
        pub news_ticker: Cell<bool>,
        /// Play sound effects associated to certain news types.
        pub news_full: Cell<bool>,
        /// Play sound on new year, summarising the performance during the last year.
        pub new_year: Cell<bool>,
        /// Play sound effect on successful constructions or other actions.
        pub confirm: Cell<bool>,
        /// Beep on a random selection of buttons.
        pub click_beep: Cell<bool>,
        /// Play disaster and accident sounds.
        pub disaster: Cell<bool>,
        /// Play vehicle sound effects.
        pub vehicle: Cell<bool>,
        /// Play ambient, industry and town sounds.
        pub ambient: Cell<bool>,
    }
    /// Settings related to music.
    "MusicSettings" ["settings"] => pub struct MusicSettings {
        /// The playlist (number) to play.
        pub playlist: Cell<u8>,
        /// The requested music volume.
        pub music_vol: Cell<u8>,
        /// The requested effects volume.
        pub effect_vol: Cell<u8>,
        /// The order of the first custom playlist.
        pub custom_1: [Cell<u8>; 33],
        /// The order of the second custom playlist.
        pub custom_2: [Cell<u8>; 33],
        /// Whether music is playing.
        pub playing: Cell<bool>,
        /// Whether to shuffle the music.
        pub shuffle: Cell<bool>,
    }
    /// Settings related to news.
    "NewsSettings" ["settings"] => pub struct NewsSettings {
        /// `NewsDisplay` of vehicles arriving at new stations of current player.
        pub arrival_player: Cell<u8>,
        /// `NewsDisplay` of vehicles arriving at new stations of other players.
        pub arrival_other: Cell<u8>,
        /// `NewsDisplay` of accidents that occur.
        pub accident: Cell<u8>,
        /// `NewsDisplay` if a vehicle from another company is involved in an accident.
        pub accident_other: Cell<u8>,
        /// `NewsDisplay` of general company information.
        pub company_info: Cell<u8>,
        /// `NewsDisplay` on new industry constructions.
        pub open: Cell<u8>,
        /// `NewsDisplay` about closing industries.
        pub close: Cell<u8>,
        /// `NewsDisplay` on economical changes.
        pub economy: Cell<u8>,
        /// `NewsDisplay` of production changes of industries affecting current player.
        pub production_player: Cell<u8>,
        /// `NewsDisplay` of production changes of industries affecting competitors.
        pub production_other: Cell<u8>,
        /// `NewsDisplay` of production changes of industries affecting no one.
        pub production_nobody: Cell<u8>,
        /// `NewsDisplay` on advice affecting the player's vehicles.
        pub advice: Cell<u8>,
        /// `NewsDisplay` of new vehicles becoming available.
        pub new_vehicles: Cell<u8>,
        /// `NewsDisplay` on changes affecting the acceptance of cargo at stations.
        pub acceptance: Cell<u8>,
        /// `NewsDisplay` of changes on subsidies.
        pub subsidies: Cell<u8>,
        /// `NewsDisplay` of other topics.
        pub general: Cell<u8>,
    }
    /// All settings related to the network.
    "NetworkSettings" ["settings"] => pub struct NetworkSettings {
        /// How often do we check whether we are still in-sync.
        pub sync_freq: Cell<u16>,
        /// How often do we send commands to the clients.
        pub frame_freq: Cell<u8>,
        /// How many commands may be sent each `frame_freq` frames?
        pub commands_per_frame: Cell<u16>,
        /// How many commands may be sent each `frame_freq` frames? (server-originating commands).
        pub commands_per_frame_server: Cell<u16>,
        /// How many commands may there be in the incoming queue before dropping the connection?
        pub max_commands_in_queue: Cell<u16>,
        /// How many bytes may, over a long period, be received per frame?
        pub bytes_per_frame: Cell<u16>,
        /// How many bytes may, over a short period, be received?
        pub bytes_per_frame_burst: Cell<u16>,
        /// Maximum amount of time, in game ticks, a client may take to initiate joining.
        pub max_init_time: Cell<u16>,
        /// Maximum amount of time, in game ticks, a client may take to sync up during joining.
        pub max_join_time: Cell<u16>,
        /// Maximum amount of time, in game ticks, a client may take to download the map.
        pub max_download_time: Cell<u16>,
        /// Maximum amount of time, in game ticks, a client may take to enter the password.
        pub max_password_time: Cell<u16>,
        /// Maximum amount of time, in game ticks, a client may be lagging behind the server.
        pub max_lag_time: Cell<u16>,
        /// Pause the game when people join.
        pub pause_on_join: Cell<bool>,
        /// Port the server listens on.
        pub server_port: Cell<u16>,
        /// Port the server listens on for the admin network.
        pub server_admin_port: Cell<u16>,
        /// Allow private chat for the server to be distributed to the admin network.
        pub server_admin_chat: Cell<bool>,
        /// Server type: local / public / invite-only.
        pub server_game_type: Cell<ServerGameType> => "ServerGameType",
        /// Invite code to use when registering as server.
        pub server_invite_code: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// Secret to proof we got this invite code from the Game Coordinator.
        pub server_invite_code_secret: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// Name of the server.
        pub server_name: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// Password for joining this server.
        pub server_password: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// Public keys of clients that are authorized to connect to the game.
        pub server_authorized_keys: Cell<NetworkAuthorizedKeys> => "NetworkAuthorizedKeys",
        /// Password for rconsole (server side).
        pub rcon_password: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// Public keys of clients that are authorized to use the rconsole (server side).
        pub rcon_authorized_keys: Cell<NetworkAuthorizedKeys> => "NetworkAuthorizedKeys",
        /// Whether to allow logging in as admin using the insecure old JOIN packet.
        pub allow_insecure_admin_login: Cell<bool>,
        /// Password for the admin network.
        pub admin_password: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// Public keys of clients that are authorized to use the admin network.
        pub admin_authorized_keys: Cell<NetworkAuthorizedKeys> => "NetworkAuthorizedKeys",
        /// Name of the player (as client).
        pub client_name: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// The secret key of the client for authorized key logins.
        pub client_secret_key: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// The public key of the client for authorized key logins.
        pub client_public_key: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// Default for the "Add server" query.
        pub connect_to_ip: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// Automatically remove companies that are not in use.
        pub autoclean_companies: Cell<bool>,
        /// Remove companies after this many months.
        pub autoclean_protected: Cell<u8>,
        /// Remove companies with no vehicles after this many months.
        pub autoclean_novehicles: Cell<u8>,
        /// Maximum amount of companies.
        pub max_companies: Cell<u8>,
        /// Maximum amount of clients.
        pub max_clients: Cell<u8>,
        /// Year the server restarts.
        pub restart_game_year: Cell<CalendarYear> => "TimerGameCalendar::Year",
        /// Number of hours to run the server before automatic restart.
        pub restart_hours: Cell<u16>,
        /// Minimum amount of active clients to unpause the game.
        pub min_active_clients: Cell<u8>,
        /// Reload the config file before restarting.
        pub reload_cfg: Cell<bool>,
        /// Last joined server.
        pub last_joined: Cell<NativeVec<u8>> => "RustVector<uint8_t>",
        /// Use relay service?
        pub use_relay_service: Cell<u8> => "UseRelayService",
        /// Participate in the automated survey.
        pub participate_survey: Cell<ParticipateSurvey> => "ParticipateSurvey",
    }
    /// Default settings for vehicles.
    #[derive(Clone, Copy, Debug, Default)]
    #[expect(
        clippy::struct_field_names,
        reason = "the original's member names, which the C++ declaration and the setting tables use"
    )]
    "VehicleDefaultSettings" ["settings"] => pub struct VehicleDefaultSettings {
        /// Service intervals are in percents.
        pub servint_ispercent: bool,
        /// Service interval for trains.
        pub servint_trains: u16,
        /// Service interval for road vehicles.
        pub servint_roadveh: u16,
        /// Service interval for aircraft.
        pub servint_aircraft: u16,
        /// Service interval for ships.
        pub servint_ships: u16,
    }
    /// Settings that can be set per company: a member of the company record and of the client's
    /// settings.
    #[derive(Clone, Copy, Debug, Default)]
    "CompanySettings" ["settings"] => pub struct CompanySettings {
        /// Is autorenew enabled.
        pub engine_renew: bool,
        /// Months before/after the maximum vehicle age a vehicle should be renewed.
        pub engine_renew_months: i16,
        /// Minimum amount of money before autorenew is used.
        pub engine_renew_money: u32,
        /// Sell some wagons if after autoreplace the train is longer than before.
        pub renew_keep_length: bool,
        /// Default settings for vehicles.
        pub vehicle: VehicleDefaultSettings,
    }
    /// All settings that are only important for the local client.
    "ClientSettings" ["settings"] => pub struct ClientSettings {
        /// Settings related to the GUI.
        pub gui: GUISettings,
        /// Settings related to the network.
        pub network: NetworkSettings,
        /// Default values for per-company settings.
        pub company: Cell<CompanySettings>,
        /// Sound effect settings.
        pub sound: SoundSettings,
        /// Settings related to music/sound.
        pub music: MusicSettings,
        /// News display settings.
        pub news_display: NewsSettings,
    }
    /// `LinkGraphSettings`: settings related to link graph calculations, copied into each job.
    #[derive(Clone, Copy)]
    "OpenTTDLinkGraphJobSettings" ["linkgraph_settings"] => pub struct LinkGraphSettings {
        /// Time (in days) for recalculating each link graph component.
        pub recalc_time: u16,
        /// Time (in days) between subsequent checks for link graphs to be calculated.
        pub recalc_interval: u16,
        /// Distribution type for passengers.
        pub distribution_pax: DistributionType,
        /// Distribution type for mail.
        pub distribution_mail: DistributionType,
        /// Distribution type for armoured cargo class.
        pub distribution_armoured: DistributionType,
        /// Distribution type for all other goods.
        pub distribution_default: DistributionType,
        /// Accuracy when calculating things on the link graph. low accuracy => low running time.
        pub accuracy: u8,
        /// Influence of supply ("station size") on the demand function.
        pub demand_size: u8,
        /// Influence of distance between stations on the demand function.
        pub demand_distance: u8,
        /// Percentage up to which short paths are saturated before saturating most capacious
        /// paths.
        pub short_path_saturation: u8,
    }
}

impl LinkGraphSettings {
    /// `LinkGraphSettings::GetDistributionType`, over the classes of the cargo as the caller
    /// observed them: `IsCargoInClass` tests the cargo's classes.
    pub(crate) fn get_distribution_type(self, classes: CargoClasses) -> DistributionType {
        if classes.any(CargoClasses::from_element(CargoClass::Passengers)) {
            return self.distribution_pax;
        }
        if classes.any(CargoClasses::from_element(CargoClass::Mail)) {
            return self.distribution_mail;
        }
        if classes.any(CargoClasses::from_element(CargoClass::Armoured)) {
            return self.distribution_armoured;
        }
        self.distribution_default
    }
}

/// The current settings for this game: `_settings_game`, which C++ also reads and writes.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_settings_game")]
static SETTINGS_GAME: GameState<GameSettings> = GameState::new(GameSettings::zeroed());
/// The settings values that are used for new games and/or modified in config file:
/// `_settings_newgame`.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_settings_newgame")]
static SETTINGS_NEWGAME: GameState<GameSettings> = GameState::new(GameSettings::zeroed());
/// The current settings for this game: `_settings_client`, which C++ also reads and writes.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_settings_client")]
pub(crate) static SETTINGS_CLIENT: GameState<ClientSettings> =
    GameState::new(ClientSettings::zeroed());
/// Old vehicle settings, which were game settings before, and are company settings now. (Needed
/// for savegame conversion)
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_old_vds")]
pub(crate) static OLD_VDS: GameState<Cell<VehicleDefaultSettings>> =
    GameState::new(Cell::new(VehicleDefaultSettings {
        servint_ispercent: false,
        servint_trains: 0,
        servint_roadveh: 0,
        servint_aircraft: 0,
        servint_ships: 0,
    }));
/// Old units from old savegames.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_old_units")]
pub(crate) static OLD_UNITS: GameState<Cell<u8>> = GameState::new(Cell::new(0));
/// Old difficulty level from old savegames.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_old_diff_level")]
pub(crate) static OLD_DIFF_LEVEL: GameState<Cell<u8>> = GameState::new(Cell::new(0));

/// `_settings_game`.
#[expect(unsafe_code, reason = "borrows the process-wide settings")]
#[must_use]
pub fn settings_game() -> &'static GameSettings {
    // SAFETY: The module's contract: every member is in a `Cell`, so a shared reference permits
    // the writes of both languages.
    unsafe { &*SETTINGS_GAME.get() }
}
/// `_settings_newgame`.
#[expect(unsafe_code, reason = "borrows the process-wide settings")]
pub(crate) fn settings_newgame() -> &'static GameSettings {
    // SAFETY: As `settings_game`.
    unsafe { &*SETTINGS_NEWGAME.get() }
}
/// `_settings_client`.
#[expect(unsafe_code, reason = "borrows the process-wide settings")]
pub fn settings_client() -> &'static ClientSettings {
    // SAFETY: As `settings_game`.
    unsafe { &*SETTINGS_CLIENT.get() }
}
/// `_old_vds`.
#[expect(unsafe_code, reason = "borrows the process-wide value")]
pub(crate) fn old_vds() -> &'static Cell<VehicleDefaultSettings> {
    // SAFETY: As `settings_game`.
    unsafe { &*OLD_VDS.get() }
}
/// `_old_diff_level`.
#[expect(unsafe_code, reason = "borrows the process-wide value")]
pub(crate) fn old_diff_level() -> &'static Cell<u8> {
    // SAFETY: As `settings_game`.
    unsafe { &*OLD_DIFF_LEVEL.get() }
}
/// `_old_units`.
#[expect(unsafe_code, reason = "borrows the process-wide value")]
pub(crate) fn old_units() -> &'static Cell<u8> {
    // SAFETY: As `settings_game`.
    unsafe { &*OLD_UNITS.get() }
}

impl GameSettings {
    /// The value-initialized settings: zeroes, and strings without storage.
    #[expect(unsafe_code, reason = "a zeroed record of integers and empty strings")]
    pub(crate) const fn zeroed() -> Self {
        // SAFETY: Zero is a value of every scalar member, and a vector of no elements and no
        // capacity never uses its address.
        unsafe { std::mem::MaybeUninit::zeroed().assume_init() }
    }

    /// `linkgraph.GetDistributionType(cargo)`.
    #[must_use]
    pub fn distribution_type(&self, cargo: CargoType) -> DistributionType {
        self.linkgraph
            .get()
            .get_distribution_type(cargo_spec_get(cargo).classes())
    }
}

impl ClientSettings {
    /// The value-initialized settings: zeroes, and strings and lists without storage.
    #[expect(unsafe_code, reason = "a zeroed record of integers and empty vectors")]
    const fn zeroed() -> Self {
        // SAFETY: As `GameSettings::zeroed`.
        unsafe { std::mem::MaybeUninit::zeroed().assume_init() }
    }

    /// `&company.vehicle`, for field-sized accesses.
    #[expect(unsafe_code, reason = "projects a member of the record in the cell")]
    pub(crate) const fn vehicle_defaults(&self) -> *mut VehicleDefaultSettings {
        // SAFETY: The cell's live record; no reference to it is made.
        unsafe { &raw mut (*self.company.as_ptr()).vehicle }
    }
}

impl NetworkSettings {
    /// `AdminAuthenticationConfigured`.
    #[expect(
        unsafe_code,
        reason = "tests the lengths of two vectors in their cells"
    )]
    pub(crate) fn admin_authentication_configured(&self) -> bool {
        // SAFETY: The module's contract: each borrow ends with its test.
        unsafe {
            !(*self.admin_password.as_ptr()).is_empty()
                || !(*self.admin_authorized_keys.as_ptr()).is_empty()
        }
    }
}

/// `_settings_game = _settings_newgame`: copy the settings of the new game to the running game,
/// each string into the running game's own storage.
#[expect(unsafe_code, reason = "copies whole records of integers, and strings")]
pub(crate) fn publish_newgame_settings() {
    /// Copy a record without strings.
    ///
    /// # Safety
    /// `to` is a live record of another object than `from`, and no reference to it is live.
    unsafe fn copy<T>(to: *mut T, from: &T) {
        const { assert!(!std::mem::needs_drop::<T>()) };
        // SAFETY: The caller's contract.
        unsafe { to.copy_from_nonoverlapping(from, 1) };
    }
    let GameSettings {
        difficulty,
        game_creation,
        construction,
        ai,
        script,
        pf,
        order,
        vehicle,
        economy,
        linkgraph,
        station,
        locale: from,
    } = settings_newgame();
    let to = SETTINGS_GAME.get();
    // SAFETY: The static lives for the process, and is reached through its own address: a pointer
    // from a shared reference may write the cells, but not the padding between them.
    unsafe {
        copy(&raw mut (*to).difficulty, difficulty);
        copy(&raw mut (*to).game_creation, game_creation);
        copy(&raw mut (*to).construction, construction);
        copy(&raw mut (*to).ai, ai);
        copy(&raw mut (*to).script, script);
        copy(&raw mut (*to).pf, pf);
        copy(&raw mut (*to).order, order);
        copy(&raw mut (*to).vehicle, vehicle);
        copy(&raw mut (*to).economy, economy);
        copy(&raw mut (*to).linkgraph, linkgraph);
        copy(&raw mut (*to).station, station);
    }
    let LocaleSettings {
        currency,
        units_velocity,
        units_velocity_nautical,
        units_power,
        units_weight,
        units_volume,
        units_force,
        units_height,
        digit_group_separator,
        digit_group_separator_currency,
        digit_decimal_separator,
    } = &settings_game().locale;
    currency.set(from.currency.get());
    units_velocity.set(from.units_velocity.get());
    units_velocity_nautical.set(from.units_velocity_nautical.get());
    units_power.set(from.units_power.get());
    units_weight.set(from.units_weight.get());
    units_volume.set(from.units_volume.get());
    units_force.set(from.units_force.get());
    units_height.set(from.units_height.get());
    for (to, from) in [
        (digit_group_separator, &from.digit_group_separator),
        (
            digit_group_separator_currency,
            &from.digit_group_separator_currency,
        ),
        (digit_decimal_separator, &from.digit_decimal_separator),
    ] {
        // SAFETY: Two live strings of different objects, each owning its storage.
        unsafe {
            let (text, size) = NativeVec::raw_parts(from.as_ptr());
            NativeVec::assign(to.as_ptr(), text, size);
        }
    }
}

/// Possible values for the `place_houses` setting (`settings_type.h`), retaining every underlying byte.
/// `PH_ALLOWED` (1) has no Rust reader.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceHouses(u8);
crate::enum_type::impl_underlying!(PlaceHouses, u8; from_underlying, to_underlying);
impl PlaceHouses {
    /// Placing houses is forbidden.
    pub const PH_FORBIDDEN: Self = Self(0);
    /// Placing houses is allowed; they are placed fully constructed.
    pub const PH_ALLOWED_CONSTRUCTED: Self = Self(2);
}

/// Possible options for the Borders pulldown in the Genworld GUI (`BorderFlagPresets`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BorderFlagPresets(u8);
crate::enum_type::impl_underlying!(BorderFlagPresets, u8; to_underlying);
impl BorderFlagPresets {
    /// Random borders.
    pub const BFP_RANDOM: Self = Self(0);
    /// Water on every border.
    pub const BFP_INFINITE_WATER: Self = Self(2);
}

/// Possible values for the `use_relay_service` setting (`UseRelayService`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseRelayService(u8);
crate::enum_type::impl_underlying!(UseRelayService, u8);
impl UseRelayService {
    /// Never use the relay service.
    pub const URS_NEVER: Self = Self(0);
    /// Ask before the relay service is used.
    pub const URS_ASK: Self = Self(1);
    /// Use the relay service.
    pub const URS_ALLOW: Self = Self(2);
}

/// Right-click to close window actions (`RightClickClose`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RightClickClose(u8);
crate::enum_type::impl_underlying!(RightClickClose, u8; from_underlying, to_underlying);
impl RightClickClose {
    /// A right click closes no window.
    pub const RCC_NO: Self = Self(0);
    /// A right click closes every window.
    pub const RCC_YES: Self = Self(1);
    /// A right click closes every window but the sticky ones.
    pub const RCC_YES_EXCEPT_STICKY: Self = Self(2);
}

/// Settings relating to viewport/smallmap scrolling (`ViewportScrollMode`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewportScrollMode(u8);
crate::enum_type::impl_underlying!(ViewportScrollMode, u8; from_underlying, to_underlying);
impl ViewportScrollMode {
    /// Viewport moves with mouse movement on holding right mouse button, cursor position is
    /// fixed.
    pub const VSM_VIEWPORT_RMB_FIXED: Self = Self(0);
    /// Map moves with mouse movement on holding right mouse button, cursor position is fixed.
    pub const VSM_MAP_RMB_FIXED: Self = Self(1);
    /// Map moves with mouse movement on holding right mouse button, cursor moves.
    #[cfg(unix)]
    pub const VSM_MAP_RMB: Self = Self(2);
    /// Map moves with mouse movement on holding left mouse button, cursor moves.
    pub const VSM_MAP_LMB: Self = Self(3);
}

/// Settings related to scroll wheel behavior (`ScrollWheelScrollingSetting`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollWheelScrollingSetting(u8);
crate::enum_type::impl_underlying!(ScrollWheelScrollingSetting, u8; from_underlying, to_underlying);
impl ScrollWheelScrollingSetting {
    /// Scroll wheel zooms the map.
    pub const SWS_ZOOM_MAP: Self = Self(0);
    /// Scroll wheel scrolls the map.
    pub const SWS_SCROLL_MAP: Self = Self(1);
    /// Scroll wheel has no effect.
    pub const SWS_OFF: Self = Self(2);
}

/// Native `settings_type.h::TimekeepingUnits`: possible values for the `timekeeping_units`
/// setting.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TimekeepingUnits(u8);
crate::enum_type::impl_underlying!(TimekeepingUnits, u8; to_underlying);
impl TimekeepingUnits {
    /// `TKU_CALENDAR`.
    pub const TKU_CALENDAR: Self = Self(0);
    /// `TKU_WALLCLOCK`.
    pub const TKU_WALLCLOCK: Self = Self(1);
}

/// Native `settings_type.h::TreePlacer`, retaining the full underlying integer domain.
///
/// List of tree placer algorithm.
///
/// This enumeration defines all possible tree placer algorithm in the game.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TreePlacer(u8);
impl TreePlacer {
    /// No tree placer algorithm
    pub const TP_NONE: Self = Self(0);
    /// The original algorithm
    pub const TP_ORIGINAL: Self = Self(1);
    /// A 'improved' algorithm
    pub const TP_IMPROVED: Self = Self(2);
    /// The unnamed value `value`, which a damaged setting can hold.
    #[cfg(test)]
    pub(crate) const fn testing(value: u8) -> Self {
        Self(value)
    }
}

/// Native `settings_type.h::IndustryDensity`, retaining the full underlying integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryDensity(u8);
crate::enum_type::impl_underlying!(IndustryDensity, u8);
impl IndustryDensity {
    /// The game does not build industries.
    pub const ID_FUND_ONLY: Self = Self(0);
    /// Start with just the industries that must be present.
    pub const ID_MINIMAL: Self = Self(1);
    /// Very few industries at game start.
    pub const ID_VERY_LOW: Self = Self(2);
    /// Few industries at game start.
    pub const ID_LOW: Self = Self(3);
    /// Normal amount of industries at game start.
    pub const ID_NORMAL: Self = Self(4);
    /// Many industries at game start.
    pub const ID_HIGH: Self = Self(5);
    /// Custom number of industries.
    pub const ID_CUSTOM: Self = Self(6);
    /// Number of industry density settings.
    pub const ID_END: Self = Self(7);
}

/// Possible values for the `participate_survey` setting.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParticipateSurvey(u8);
crate::enum_type::impl_underlying!(ParticipateSurvey, u8; to_underlying);
impl ParticipateSurvey {
    /// Ask whether the user wants to participate.
    pub const PS_ASK: Self = Self(0);
    /// Do not participate.
    #[allow(
        dead_code,
        reason = "Retain the canonical PS_NO setting value while ParticipateSurvey is reproduced."
    )]
    pub const PS_NO: Self = Self(1);
    /// Participate in the survey.
    pub const PS_YES: Self = Self(2);
}

/// `UserIsAllowedToChangeNewGRFs`: returns true when the user has sufficient privileges to edit
/// newgrfs on a running game.
#[must_use]
pub fn user_is_allowed_to_change_newgrfs(gui: &GUISettings) -> bool {
    gui.scenario_developer.get() || gui.newgrf_developer_tools.get()
}

/// `UserIsAllowedToChangeNewGRFs`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_user_is_allowed_to_change_newgrfs(gui: &GUISettings) -> u8 {
    user_is_allowed_to_change_newgrfs(gui).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `_settings_game = _settings_newgame` copies scalars, arrays and strings, and each object
    /// keeps strings of its own: a later change of the new game's leaves the running game's.
    #[test]
    fn publishing_copies_the_new_games_settings_and_strings() {
        let (game, newgame) = (settings_game(), settings_newgame());
        let separator = |settings: &GameSettings, text: &[u8]| {
            settings
                .locale
                .digit_group_separator
                .set(NativeVec::from_vec(text.to_vec()));
        };
        let take = |settings: &GameSettings| settings.locale.digit_group_separator.take();
        newgame.economy.town_noise_population[3].set(4000);
        newgame.locale.units_height.set(2);
        separator(newgame, b"'");
        separator(game, b"old");
        publish_newgame_settings();
        assert_eq!(game.economy.town_noise_population[3].get(), 4000);
        assert_eq!(game.locale.units_height.get(), 2);
        separator(newgame, b"_");
        assert_eq!(take(game).as_slice(), b"'");
        assert_eq!(take(newgame).as_slice(), b"_");
    }
}
