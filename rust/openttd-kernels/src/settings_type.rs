/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `settings_type.h`: the settings records and the game settings' storage.
//!
//! [`settings_game`] and [`settings_newgame`] are the process-wide objects `_settings_game` and
//! `_settings_newgame`. C++ declares both and reads and writes their members in place, so every
//! member either language can write is a [`Cell`], which has the layout of its content; only the
//! nested records are plain. One read is one field-sized load at the point where the original
//! reads the setting.
//!
//! **Contract.** The game-state mutex serializes every access. No reference to a cell's content
//! outlives the statement that takes it. A link graph worker reads its job's copy.
//!
//! `_settings_client` is C++ storage until #1321's PR 1b: [`SettingAddresses`] holds the
//! process-lifetime addresses of the client settings that Rust reads.
use crate::cargo_type::CargoType;
use crate::cargotype::{CargoClass, CargoClasses, cargo_spec_get};
use crate::command_type::CommandPauseLevel;
use crate::economy_type::EconomyType;
use crate::game_state::GameState;
use crate::genworld::LandscapeGenerator;
use crate::heightmap::HeightmapRotation;
use crate::industrytype::NativeVec;
use crate::landscape_type::{BorderFlags, LandscapeType};
use crate::linkgraph_type::DistributionType;
use crate::timer_game_calendar::CalendarYear;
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
    /// No profile, special "custom" highscore.
    pub const SP_CUSTOM: Self = Self(3);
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
    /// Process-lifetime addresses of canonical settings, shared by simulation owners.
    "OpenTTDSettingAddresses" ["setting_addresses"] => pub struct SettingAddresses {
        pub ai_developer_tools: *const bool,
        pub ambient: *const bool,
        pub bytes_per_frame: *const u16,
        pub bytes_per_frame_burst: *const u16,
        pub commands_per_frame: *const u16,
        pub commands_per_frame_server: *const u16,
        pub developer: *const u8,
        pub disaster_sound: *const bool,
        pub frame_freq: *const u8,
        pub last_newgrf_count: *const u32,
        pub loading_indicators: *const u8,
        pub lost_vehicle_warn: *const bool,
        pub max_clients: *const u8,
        pub max_commands_in_queue: *const u16,
        pub max_companies: *const u8,
        pub max_download_time: *const u16,
        pub max_init_time: *const u16,
        pub max_join_time: *const u16,
        pub max_lag_time: *const u16,
        pub max_password_time: *const u16,
        pub min_active_clients: *const u8,
        pub new_nonstop: *const bool,
        pub new_year: *const bool,
        pub newgrf_default_palette: *const u8,
        pub old_vehicle_warn: *const bool,
        pub order_review_system: *const u8,
        pub participate_survey: *const u8,
        pub pause_on_join: *const bool,
        pub pause_on_newgame: *const bool,
        pub population_in_label: *const bool,
        pub reload_cfg: *const bool,
        pub server_admin_port: *const u16,
        pub server_game_type: *const u8,
        pub server_port: *const u16,
        pub sg_full_load_any: *const bool,
        pub sg_new_nonstop: *const bool,
        pub show_date_in_logs: *const bool,
        pub show_finances: *const bool,
        pub sprite_zoom_min: *const i8,
        pub starting_colour: *const u8,
        pub starting_colour_secondary: *const u8,
        pub sync_freq: *const u16,
        pub vehicle_income_warn: *const bool,
        pub vehicle_sound: *const bool,
        pub zoom_max: *const i8,
        pub zoom_min: *const i8,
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
/// Old units from old savegames.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_old_units")]
static OLD_UNITS: GameState<Cell<u8>> = GameState::new(Cell::new(0));
/// Old difficulty level from old savegames.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_old_diff_level")]
static OLD_DIFF_LEVEL: GameState<Cell<u8>> = GameState::new(Cell::new(0));

/// `_settings_game`.
#[expect(unsafe_code, reason = "borrows the process-wide settings")]
pub(crate) fn settings_game() -> &'static GameSettings {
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
    const fn zeroed() -> Self {
        // SAFETY: Zero is a value of every scalar member, and a vector of no elements and no
        // capacity never uses its address.
        unsafe { std::mem::MaybeUninit::zeroed().assume_init() }
    }

    /// `linkgraph.GetDistributionType(cargo)`.
    pub(crate) fn distribution_type(&self, cargo: CargoType) -> DistributionType {
        self.linkgraph
            .get()
            .get_distribution_type(cargo_spec_get(cargo).classes())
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

/// Free the strings of a `GameSettings` that C++ holds in a local variable.
#[expect(unsafe_code, reason = "an export for the C++ facade")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_settings_free_strings(settings: &GameSettings) {
    settings.locale.digit_group_separator.take();
    settings.locale.digit_group_separator_currency.take();
    settings.locale.digit_decimal_separator.take();
}

#[allow(
    unsafe_code,
    reason = "Field-sized loads and stores through the process-lifetime setting addresses"
)]
impl SettingAddresses {
    /// `_settings_client.gui.sprite_zoom_min`: maximum zoom level at which higher-resolution
    /// alternative sprites will be used (if available) instead of scaling a lower resolution sprite.
    /// One field-sized load.
    pub(crate) fn sprite_zoom_min(&self) -> ZoomLevel {
        // SAFETY: The catalog names the canonical setting for the process.
        ZoomLevel::from_underlying(unsafe { self.sprite_zoom_min.read() })
    }
    /// `_settings_client.gui.zoom_max`; one field-sized load.
    pub(crate) fn zoom_max(&self) -> ZoomLevel {
        // SAFETY: The catalog names the canonical setting for the process.
        ZoomLevel::from_underlying(unsafe { self.zoom_max.read() })
    }
    /// `_settings_client.gui.zoom_min`; one field-sized load.
    pub(crate) fn zoom_min(&self) -> ZoomLevel {
        // SAFETY: The catalog names the canonical setting for the process.
        ZoomLevel::from_underlying(unsafe { self.zoom_min.read() })
    }

    /// `_settings_client.sound.vehicle`; one field-sized load.
    pub(crate) fn vehicle_sound(&self) -> bool {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        unsafe { self.vehicle_sound.read() }
    }
    /// `_settings_client.gui.developer`; one field-sized load.
    pub(crate) fn developer(&self) -> u8 {
        // SAFETY: As `ambient`.
        unsafe { self.developer.read() }
    }
    /// `_settings_client.gui.show_date_in_logs`; one field-sized load.
    pub(crate) fn show_date_in_logs(&self) -> bool {
        // SAFETY: As `ambient`.
        unsafe { self.show_date_in_logs.read() }
    }
    /// `_settings_client.gui.last_newgrf_count = value`; one field-sized store.
    pub(crate) fn set_last_newgrf_count(&self, value: u32) {
        // SAFETY: As `ambient`; the setting is a mutable C++ object.
        unsafe { self.last_newgrf_count.cast_mut().write(value) };
    }
    /// `_settings_client.sound.ambient`; one field-sized load.
    pub(crate) fn ambient(&self) -> bool {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        unsafe { self.ambient.read() }
    }
    /// `_settings_client.gui.loading_indicators`; one field-sized load.
    pub(crate) fn loading_indicators(&self) -> u8 {
        // SAFETY: As `ambient`.
        unsafe { self.loading_indicators.read() }
    }
    /// `_settings_client.gui.lost_vehicle_warn`; one field-sized load.
    pub(crate) fn lost_vehicle_warn(&self) -> bool {
        // SAFETY: As `ambient`.
        unsafe { self.lost_vehicle_warn.read() }
    }
    /// `_settings_client.gui.vehicle_income_warn`; one field-sized load.
    pub(crate) fn vehicle_income_warn(&self) -> bool {
        // SAFETY: As `ambient`.
        unsafe { self.vehicle_income_warn.read() }
    }
    /// `_settings_client.gui.newgrf_default_palette`; one field-sized load.
    pub(crate) fn newgrf_default_palette(&self) -> u8 {
        // SAFETY: As `ambient`.
        unsafe { self.newgrf_default_palette.read() }
    }
    /// `_settings_client.gui.new_nonstop`: ttdpatch compatible nonstop handling. One field-sized load.
    pub(crate) fn new_nonstop(&self) -> bool {
        // SAFETY: As `ambient`.
        unsafe { self.new_nonstop.read() }
    }
    /// `_settings_client.gui.sg_full_load_any`: new full load calculation, any cargo must be full read from pre v93 savegames. One field-sized load.
    pub(crate) fn sg_full_load_any(&self) -> bool {
        // SAFETY: As `ambient`.
        unsafe { self.sg_full_load_any.read() }
    }
    /// `_settings_client.gui.sg_new_nonstop`: ttdpatch compatible nonstop handling read from pre v93 savegames. One field-sized load.
    pub(crate) fn sg_new_nonstop(&self) -> bool {
        // SAFETY: As `ambient`.
        unsafe { self.sg_new_nonstop.read() }
    }
    /// `_settings_client.gui.old_vehicle_warn`; one field-sized load.
    pub(crate) fn old_vehicle_warn(&self) -> bool {
        // SAFETY: As `ambient`.
        unsafe { self.old_vehicle_warn.read() }
    }
    /// `_settings_client.gui.ai_developer_tools`; one field-sized load.
    pub(crate) fn ai_developer_tools(&self) -> bool {
        // SAFETY: As `ambient`.
        unsafe { self.ai_developer_tools.read() }
    }
    /// `_settings_client.gui.pause_on_newgame`; one field-sized load.
    pub(crate) fn pause_on_newgame(&self) -> bool {
        // SAFETY: As `ambient`.
        unsafe { self.pause_on_newgame.read() }
    }
    /// `_settings_client.gui.starting_colour`; one field-sized load.
    pub(crate) fn starting_colour(&self) -> crate::gfx_type::Colours {
        // SAFETY: As `ambient`.
        crate::gfx_type::Colours::from_underlying(unsafe { self.starting_colour.read() })
    }
    /// `_settings_client.gui.starting_colour_secondary`; one field-sized load.
    pub(crate) fn starting_colour_secondary(&self) -> crate::gfx_type::Colours {
        // SAFETY: As `ambient`.
        crate::gfx_type::Colours::from_underlying(unsafe { self.starting_colour_secondary.read() })
    }
    /// `_settings_client.network.reload_cfg`; one field-sized load.
    pub(crate) fn reload_cfg(&self) -> bool {
        // SAFETY: As `ambient`.
        unsafe { self.reload_cfg.read() }
    }
    /// `_settings_client.network.participate_survey`; one field-sized load.
    pub(crate) fn participate_survey(&self) -> ParticipateSurvey {
        // SAFETY: As `ambient`.
        ParticipateSurvey(unsafe { self.participate_survey.read() })
    }
    /// `_settings_client.network.bytes_per_frame`: how many bytes may, over a long period, be received per frame? One field-sized load.
    pub(crate) fn bytes_per_frame(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.bytes_per_frame.read() }
    }
    /// `_settings_client.network.bytes_per_frame_burst`: how many bytes may, over a short period, be received? One field-sized load.
    pub(crate) fn bytes_per_frame_burst(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.bytes_per_frame_burst.read() }
    }
    /// `_settings_client.network.commands_per_frame`: how many commands may be sent each `frame_freq` frames? One field-sized load.
    pub(crate) fn commands_per_frame(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.commands_per_frame.read() }
    }
    /// `_settings_client.network.commands_per_frame_server`: how many commands may be sent each `frame_freq` frames? (server-originating commands) One field-sized load.
    pub(crate) fn commands_per_frame_server(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.commands_per_frame_server.read() }
    }
    /// `_settings_client.network.frame_freq`: how often do we send commands to the clients One field-sized load.
    pub(crate) fn frame_freq(&self) -> u8 {
        // SAFETY: As `ambient`.
        unsafe { self.frame_freq.read() }
    }
    /// `_settings_client.network.max_clients`: maximum amount of clients One field-sized load.
    pub(crate) fn max_clients(&self) -> u8 {
        // SAFETY: As `ambient`.
        unsafe { self.max_clients.read() }
    }
    /// `_settings_client.network.max_commands_in_queue`: how many commands may there be in the incoming queue before dropping the connection? One field-sized load.
    pub(crate) fn max_commands_in_queue(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.max_commands_in_queue.read() }
    }
    /// `_settings_client.network.max_download_time`: maximum amount of time, in game ticks, a client may take to download the map One field-sized load.
    pub(crate) fn max_download_time(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.max_download_time.read() }
    }
    /// `_settings_client.network.max_init_time`: maximum amount of time, in game ticks, a client may take to initiate joining One field-sized load.
    pub(crate) fn max_init_time(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.max_init_time.read() }
    }
    /// `_settings_client.network.max_join_time`: maximum amount of time, in game ticks, a client may take to sync up during joining One field-sized load.
    pub(crate) fn max_join_time(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.max_join_time.read() }
    }
    /// `_settings_client.network.max_lag_time`: maximum amount of time, in game ticks, a client may be lagging behind the server One field-sized load.
    pub(crate) fn max_lag_time(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.max_lag_time.read() }
    }
    /// `_settings_client.network.max_password_time`: maximum amount of time, in game ticks, a client may take to enter the password One field-sized load.
    pub(crate) fn max_password_time(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.max_password_time.read() }
    }
    /// `_settings_client.network.min_active_clients`: minimum amount of active clients to unpause the game One field-sized load.
    pub(crate) fn min_active_clients(&self) -> u8 {
        // SAFETY: As `ambient`.
        unsafe { self.min_active_clients.read() }
    }
    /// `_settings_client.network.pause_on_join`: pause the game when people join One field-sized load.
    pub(crate) fn pause_on_join(&self) -> bool {
        // SAFETY: As `ambient`.
        unsafe { self.pause_on_join.read() }
    }
    /// `_settings_client.network.server_admin_port`: port the server listens on for the admin network One field-sized load.
    pub(crate) fn server_admin_port(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.server_admin_port.read() }
    }
    /// `_settings_client.network.server_game_type`: Server type: local / public / invite-only. One field-sized load.
    pub(crate) fn server_game_type(&self) -> crate::network_type::ServerGameType {
        // SAFETY: As `ambient`.
        crate::network_type::ServerGameType::from_underlying(unsafe {
            self.server_game_type.read()
        })
    }
    /// `_settings_client.network.server_port`: port the server listens on One field-sized load.
    pub(crate) fn server_port(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.server_port.read() }
    }
    /// `_settings_client.network.sync_freq`: how often do we check whether we are still in-sync One field-sized load.
    pub(crate) fn sync_freq(&self) -> u16 {
        // SAFETY: As `ambient`.
        unsafe { self.sync_freq.read() }
    }
    /// `_settings_client.network.max_companies`: maximum amount of companies. One field-sized
    /// load.
    pub(crate) fn max_companies(&self) -> u8 {
        // SAFETY: As `ambient`.
        unsafe { self.max_companies.read() }
    }
}

impl SettingAddresses {
    /// `_settings_client.sound.disaster`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "reads the process-wide C++ setting address while serialized by the game-state mutex"
    )]
    pub(crate) fn disaster_sound(&self) -> bool {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        unsafe { self.disaster_sound.read() }
    }
}

#[cfg(test)]
impl SettingAddresses {
    /// A catalog with every address null; tests fill the fields their entry reads.
    pub(crate) const NULL: Self = Self {
        ai_developer_tools: std::ptr::null(),
        ambient: std::ptr::null(),
        bytes_per_frame: std::ptr::null(),
        bytes_per_frame_burst: std::ptr::null(),
        commands_per_frame: std::ptr::null(),
        commands_per_frame_server: std::ptr::null(),
        developer: std::ptr::null(),
        disaster_sound: std::ptr::null(),
        frame_freq: std::ptr::null(),
        last_newgrf_count: std::ptr::null(),
        loading_indicators: std::ptr::null(),
        lost_vehicle_warn: std::ptr::null(),
        max_clients: std::ptr::null(),
        max_commands_in_queue: std::ptr::null(),
        max_companies: std::ptr::null(),
        max_download_time: std::ptr::null(),
        max_init_time: std::ptr::null(),
        max_join_time: std::ptr::null(),
        max_lag_time: std::ptr::null(),
        max_password_time: std::ptr::null(),
        min_active_clients: std::ptr::null(),
        new_nonstop: std::ptr::null(),
        new_year: std::ptr::null(),
        newgrf_default_palette: std::ptr::null(),
        old_vehicle_warn: std::ptr::null(),
        order_review_system: std::ptr::null(),
        participate_survey: std::ptr::null(),
        pause_on_join: std::ptr::null(),
        pause_on_newgame: std::ptr::null(),
        population_in_label: std::ptr::null(),
        reload_cfg: std::ptr::null(),
        server_admin_port: std::ptr::null(),
        server_game_type: std::ptr::null(),
        server_port: std::ptr::null(),
        sg_full_load_any: std::ptr::null(),
        sg_new_nonstop: std::ptr::null(),
        show_date_in_logs: std::ptr::null(),
        show_finances: std::ptr::null(),
        sprite_zoom_min: std::ptr::null(),
        starting_colour: std::ptr::null(),
        starting_colour_secondary: std::ptr::null(),
        sync_freq: std::ptr::null(),
        vehicle_income_warn: std::ptr::null(),
        vehicle_sound: std::ptr::null(),
        zoom_max: std::ptr::null(),
        zoom_min: std::ptr::null(),
    };
}

/// Possible values for the `place_houses` setting (`settings_type.h`), retaining every underlying byte.
/// `PH_ALLOWED` (1) has no Rust reader; the settings table stays native.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceHouses(u8);
crate::enum_type::impl_underlying!(PlaceHouses, u8; from_underlying);
impl PlaceHouses {
    /// Placing houses is forbidden.
    pub const PH_FORBIDDEN: Self = Self(0);
    /// Placing houses is allowed; they are placed fully constructed.
    pub const PH_ALLOWED_CONSTRUCTED: Self = Self(2);
}

/// Native `settings_type.h::TimekeepingUnits`: possible values for the `timekeeping_units`
/// setting.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TimekeepingUnits(u8);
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
    #[allow(
        dead_code,
        reason = "Retain the canonical PS_YES setting value while ParticipateSurvey is reproduced."
    )]
    pub const PS_YES: Self = Self(2);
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
