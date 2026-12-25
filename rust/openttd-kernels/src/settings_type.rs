/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared settings records from `settings_type.h`.
//! Canonical native allocations survive settings assignment. Raw field accesses are serialized by
//! the game-state mutex and end before callbacks; values are reloaded at each source observation.
//! Each `SettingAddresses` address names that canonical setting for the process.
use crate::cargo_type::CargoType;
use crate::cargotype::{CargoClass, CargoClasses, cargo_spec_get};
use crate::landscape_type::LandscapeType;
use crate::linkgraph_type::DistributionType;
use crate::timer_game_calendar::CalendarYear;
use crate::town_type::{TownCargoGenMode, TownFounding, TownLayout};
use crate::zoom_type::ZoomLevel;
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
        pub terraform_per_64k_frames: u32,
        pub terraform_frame_burst: u16,
        pub clear_per_64k_frames: u32,
        pub clear_frame_burst: u16,
        pub tree_per_64k_frames: u32,
        pub tree_frame_burst: u16,
        pub build_object_per_64k_frames: u32,
        pub build_object_frame_burst: u16,
    }
    /// Process-lifetime addresses of canonical settings, shared by simulation owners.
    "OpenTTDSettingAddresses" ["setting_addresses"] => pub struct SettingAddresses {
        pub ai_developer_tools: *const bool,
        pub ai_disable_veh_aircraft: *const bool,
        pub ai_disable_veh_roadveh: *const bool,
        pub ai_disable_veh_ship: *const bool,
        pub ai_disable_veh_train: *const bool,
        pub ai_in_multiplayer: *const bool,
        pub allow_town_level_crossings: *const bool,
        pub allow_town_roads: *const bool,
        pub ambient: *const bool,
        pub amount_of_rivers: *const u8,
        pub autoslope: *const bool,
        pub build_on_slopes: *const bool,
        pub bytes_per_frame: *const u16,
        pub bytes_per_frame_burst: *const u16,
        pub command_pause_level: *const u8,
        pub commands_per_frame: *const u16,
        pub commands_per_frame_server: *const u16,
        pub competitor_speed: *const u8,
        pub competitors_interval: *const u16,
        pub construction_cost: *const u8,
        pub currency: *const u8,
        pub custom_industry_number: *const u16,
        pub custom_sea_level: *const u8,
        pub custom_terrain_type: *const u8,
        pub desert_coverage: *const u8,
        pub developer: *const u8,
        pub disable_elrails: *const bool,
        pub disaster_sound: *const bool,
        pub disasters: *const bool,
        pub dist_local_authority: *const u8,
        pub dynamic_engines: *const bool,
        pub economy: *const bool,
        pub economy_type: *const u8,
        pub ending_year: *const i32,
        pub extend_vehicle_life: *const u8,
        pub extra_tree_placement: *const u8,
        pub feeder_payment_share: *const u8,
        pub forbid_90_deg: *const bool,
        pub found_town: *const u8,
        pub frame_freq: *const u8,
        pub freeform_edges: *const bool,
        pub freight_trains: *const u8,
        pub generation_seed: *const u32,
        pub give_money: *const bool,
        pub gradual_loading: *const bool,
        pub heightmap_height: *const u8,
        pub heightmap_rotation: *const u8,
        pub improved_load: *const bool,
        pub industry_cargo_scale: *const u16,
        pub industry_density: *const u8,
        pub industry_platform: *const u8,
        pub infinite_money: *const bool,
        pub inflation: *const bool,
        pub infrastructure_maintenance: *const bool,
        pub initial_interest: *const u8,
        pub land_generator: *const u8,
        pub landscape: *const u8,
        pub last_newgrf_count: *const u32,
        pub larger_towns: *const u8,
        pub limits: *const ConstructionLimits,
        pub line_reverse_mode: *const bool,
        pub linkgraph: *const LinkGraphSettings,
        pub loading_indicators: *const u8,
        pub lost_vehicle_warn: *const bool,
        pub map_height_limit: *const u8,
        pub map_x: *const u8,
        pub map_y: *const u8,
        pub max_aircraft: *const u16,
        pub max_bridge_height: *const u8,
        pub max_bridge_length: *const u16,
        pub max_clients: *const u8,
        pub max_commands_in_queue: *const u16,
        pub max_companies: *const u8,
        pub max_download_time: *const u16,
        pub max_init_time: *const u16,
        pub max_join_time: *const u16,
        pub max_lag_time: *const u16,
        pub max_loan: *const u32,
        pub max_no_competitors: *const u8,
        pub max_password_time: *const u16,
        pub max_roadveh: *const u16,
        pub max_search_nodes: *const u32,
        pub max_ships: *const u16,
        pub max_train_length: *const u8,
        pub max_trains: *const u16,
        pub max_tunnel_length: *const u16,
        pub maximum_go_to_depot_penalty: *const u32,
        pub min_active_clients: *const u8,
        pub min_river_length: *const u8,
        pub minutes_per_calendar_year: *const u16,
        pub modified_catchment: *const bool,
        pub multiple_industry_per_town: *const bool,
        pub never_expire_airports: *const bool,
        pub never_expire_vehicles: *const bool,
        pub new_nonstop: *const bool,
        pub new_year: *const bool,
        pub newgame_currency: *const u8,
        pub newgrf_default_palette: *const u8,
        pub no_servicing_if_no_breakdowns: *const bool,
        pub number_towns: *const u8,
        pub oil_refinery_limit: *const u8,
        /// `_old_diff_level`: old difficulty level from old savegames.
        pub old_diff_level: *const u8,
        /// `_old_units`: old units from old savegames.
        pub old_units: *const u8,
        pub old_vehicle_warn: *const bool,
        pub order_review_system: *const u8,
        pub participate_survey: *const u8,
        pub path_backoff_interval: *const u8,
        pub pause_on_join: *const bool,
        pub pause_on_newgame: *const bool,
        pub plane_crashes: *const u8,
        pub plane_speed: *const u8,
        pub population_in_label: *const bool,
        pub quantity_sea_lakes: *const u8,
        pub rail_crossing_penalty: *const u32,
        pub rail_curve45_penalty: *const u32,
        pub rail_curve90_penalty: *const u32,
        pub rail_depot_reverse_penalty: *const u32,
        pub rail_doubleslip_penalty: *const u32,
        pub rail_firstred_exit_penalty: *const u32,
        pub rail_firstred_penalty: *const u32,
        pub rail_firstred_twoway_eol: *const bool,
        pub rail_lastred_exit_penalty: *const u32,
        pub rail_lastred_penalty: *const u32,
        pub rail_longer_platform_penalty: *const u32,
        pub rail_longer_platform_per_tile_penalty: *const u32,
        pub rail_look_ahead_max_signals: *const u32,
        pub rail_look_ahead_signal_p0: *const i32,
        pub rail_look_ahead_signal_p1: *const i32,
        pub rail_look_ahead_signal_p2: *const i32,
        pub rail_pbs_cross_penalty: *const u32,
        pub rail_pbs_signal_back_penalty: *const u32,
        pub rail_pbs_station_penalty: *const u32,
        pub rail_shorter_platform_penalty: *const u32,
        pub rail_shorter_platform_per_tile_penalty: *const u32,
        pub rail_slope_penalty: *const u32,
        pub rail_station_penalty: *const u32,
        pub raw_industry_construction: *const u8,
        pub recalc_interval: *const u16,
        pub reload_cfg: *const bool,
        pub reserve_paths: *const bool,
        pub reverse_at_signals: *const bool,
        pub river_route_random: *const u8,
        pub road_crossing_penalty: *const u32,
        pub road_curve_penalty: *const u32,
        pub road_side: *const u8,
        pub road_slope_penalty: *const u32,
        pub road_stop_bay_occupied_penalty: *const u32,
        pub road_stop_occupied_penalty: *const u32,
        pub road_stop_penalty: *const u32,
        pub roadveh_acceleration_model: *const u8,
        pub roadveh_queue: *const bool,
        pub roadveh_slope_steepness: *const u8,
        pub script_max_opcode_till_suspend: *const u32,
        pub se_flat_world_height: *const u8,
        pub selectgoods: *const bool,
        pub server_admin_port: *const u16,
        pub server_game_type: *const u8,
        pub server_port: *const u16,
        pub service_at_helipad: *const bool,
        pub sg_full_load_any: *const bool,
        pub sg_new_nonstop: *const bool,
        pub ship_curve45_penalty: *const u32,
        pub ship_curve90_penalty: *const u32,
        pub show_date_in_logs: *const bool,
        pub show_finances: *const bool,
        pub smoke_amount: *const u8,
        pub snow_coverage: *const u8,
        pub snow_line_height: *const u8,
        pub starting_colour: *const u8,
        pub starting_colour_secondary: *const u8,
        pub starting_year: *const i32,
        pub station_noise_level: *const bool,
        pub station_serve_neutral: *const bool,
        pub subsidy_multiplier: *const u8,
        pub sync_freq: *const u16,
        pub terrain_type: *const u8,
        pub tgen_smoothness: *const u8,
        pub timekeeping_units: *const u8,
        pub town_cargo_scale: *const u16,
        pub town_cargogen_mode: *const u8,
        pub town_council_tolerance: *const u8,
        pub town_growth_rate: *const u8,
        pub town_layout: *const u8,
        pub town_name: *const u8,
        /// The four elements, indexed by `town_council_tolerance`.
        pub town_noise_population: *const u16,
        pub train_acceleration_model: *const u8,
        pub train_signal_side: *const u8,
        pub train_slope_steepness: *const u8,
        pub tree_placer: *const u8,
        pub units_force: *const u8,
        pub units_height: *const u8,
        pub units_power: *const u8,
        pub units_velocity: *const u8,
        pub units_velocity_nautical: *const u8,
        pub units_volume: *const u8,
        pub units_weight: *const u8,
        pub variety: *const u8,
        pub vehicle_breakdowns: *const u8,
        pub vehicle_costs: *const u8,
        pub vehicle_income_warn: *const bool,
        pub wagon_speed_limits: *const bool,
        pub wait_for_pbs_path: *const u8,
        pub wait_oneway_signal: *const u8,
        pub wait_twoway_signal: *const u8,
        pub water_borders: *const u8,
        pub zoom_max: *const i8,
        pub zoom_min: *const i8,
    }
    /// `LinkGraphSettings`: settings related to link graph calculations, copied into each job.
    #[derive(Clone, Copy)]
    "OpenTTDLinkGraphJobSettings" ["station_service"] => pub struct LinkGraphSettings {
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

#[expect(
    unsafe_code,
    reason = "field-sized loads of the settings, which C++ also reaches"
)]
impl LinkGraphSettings {
    /// `LinkGraphSettings::GetDistributionType`, over the classes of the cargo as the caller
    /// observed them: `IsCargoInClass` tests the cargo's classes.
    pub(crate) fn get_distribution_type(&self, classes: CargoClasses) -> DistributionType {
        // SAFETY: The reference is a live record.
        unsafe { Self::distribution_type_at(self, classes) }
    }

    /// [`Self::get_distribution_type`] of the settings at `this`, by one field-sized load.
    ///
    /// # Safety
    /// `this` is a live record.
    unsafe fn distribution_type_at(this: *const Self, classes: CargoClasses) -> DistributionType {
        // SAFETY: The caller's contract.
        unsafe {
            if classes.any(CargoClasses::from_element(CargoClass::Passengers)) {
                return (*this).distribution_pax;
            }
            if classes.any(CargoClasses::from_element(CargoClass::Mail)) {
                return (*this).distribution_mail;
            }
            if classes.any(CargoClasses::from_element(CargoClass::Armoured)) {
                return (*this).distribution_armoured;
            }
            (*this).distribution_default
        }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "LinkGraphSettings" ["station_service"] => LinkGraphSettings {
        recalc_time, recalc_interval, distribution_pax, distribution_mail,
        distribution_armoured, distribution_default, accuracy, demand_size,
        demand_distance, short_path_saturation,
    };
}

#[allow(
    unsafe_code,
    reason = "Field-sized loads and stores through the process-lifetime setting addresses"
)]
impl SettingAddresses {
    /// `_settings_game.vehicle.roadveh_acceleration_model`; one field-sized load.
    pub(crate) fn roadveh_acceleration_model(&self) -> crate::vehicle_type::AccelerationModel {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        crate::vehicle_type::AccelerationModel::from_underlying(unsafe {
            self.roadveh_acceleration_model.read()
        })
    }
    /// `_settings_game.economy.minutes_per_calendar_year`; one field-sized load.
    pub(crate) fn minutes_per_calendar_year(&self) -> u16 {
        // SAFETY: The catalog names the canonical setting for the process.
        unsafe { self.minutes_per_calendar_year.read() }
    }
    /// `_settings_game.economy.minutes_per_calendar_year = minutes`; one field-sized store, as
    /// `set_snow_line_height`.
    pub(crate) fn set_minutes_per_calendar_year(&self, minutes: u16) {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex; no reference to the setting is live.
        unsafe { self.minutes_per_calendar_year.cast_mut().write(minutes) }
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
    /// `_settings_game.economy.station_noise_level`; one field-sized load.
    pub(crate) fn station_noise_level(&self) -> bool {
        // SAFETY: The catalog names the canonical setting for the process.
        unsafe { self.station_noise_level.read() }
    }

    /// `_settings_client.sound.ambient`; one field-sized load.
    pub(crate) fn ambient(&self) -> bool {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        unsafe { self.ambient.read() }
    }
    /// `_settings_game.vehicle.road_side`; one field-sized load.
    pub(crate) fn road_side(&self) -> u8 {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        unsafe { self.road_side.read() }
    }
    /// `_settings_game.game_creation.landscape`; one field-sized load.
    pub(crate) fn landscape(&self) -> LandscapeType {
        // SAFETY: As `road_side`.
        LandscapeType::from_underlying(unsafe { self.landscape.read() })
    }
    /// `_settings_game.difficulty.disasters`; one field-sized load.
    pub(crate) fn disasters(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.disasters.read() }
    }
    /// `_settings_game.order.no_servicing_if_no_breakdowns`; one field-sized load.
    pub(crate) fn no_servicing_if_no_breakdowns(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.no_servicing_if_no_breakdowns.read() }
    }
    /// `_settings_game.order.gradual_loading`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "a field-sized load through the setting's address"
    )]
    pub(crate) fn gradual_loading(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.gradual_loading.read() }
    }
    /// `_settings_game.order.improved_load`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "a field-sized load through the setting's address"
    )]
    pub(crate) fn improved_load(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.improved_load.read() }
    }
    /// `_settings_game.vehicle.freight_trains`; one field-sized load.
    pub(crate) fn freight_trains(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.freight_trains.read() }
    }
    /// `_settings_game.linkgraph.GetDistributionType(cargo)`; one field-sized load of the
    /// cargo's classes and one of the setting they select.
    pub(crate) fn distribution_type(&self, cargo: CargoType) -> DistributionType {
        // SAFETY: As `road_side`.
        unsafe {
            LinkGraphSettings::distribution_type_at(self.linkgraph, cargo_spec_get(cargo).classes())
        }
    }
    /// `_settings_client.gui.loading_indicators`; one field-sized load.
    pub(crate) fn loading_indicators(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.loading_indicators.read() }
    }
    /// `_settings_client.gui.lost_vehicle_warn`; one field-sized load.
    pub(crate) fn lost_vehicle_warn(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.lost_vehicle_warn.read() }
    }
    /// `_settings_client.gui.vehicle_income_warn`; one field-sized load.
    pub(crate) fn vehicle_income_warn(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.vehicle_income_warn.read() }
    }
    /// `_settings_client.gui.newgrf_default_palette`; one field-sized load.
    pub(crate) fn newgrf_default_palette(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.newgrf_default_palette.read() }
    }
    /// `_settings_client.gui.new_nonstop`: ttdpatch compatible nonstop handling. One field-sized load.
    pub(crate) fn new_nonstop(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.new_nonstop.read() }
    }
    /// `_settings_client.gui.sg_full_load_any`: new full load calculation, any cargo must be full read from pre v93 savegames. One field-sized load.
    pub(crate) fn sg_full_load_any(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.sg_full_load_any.read() }
    }
    /// `_settings_client.gui.sg_new_nonstop`: ttdpatch compatible nonstop handling read from pre v93 savegames. One field-sized load.
    pub(crate) fn sg_new_nonstop(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.sg_new_nonstop.read() }
    }
    /// `_settings_client.gui.old_vehicle_warn`; one field-sized load.
    pub(crate) fn old_vehicle_warn(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.old_vehicle_warn.read() }
    }
    /// `_settings_game.vehicle.smoke_amount`; one field-sized load.
    pub(crate) fn smoke_amount(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.smoke_amount.read() }
    }
    /// `_settings_game.difficulty.vehicle_breakdowns`; one field-sized load.
    pub(crate) fn vehicle_breakdowns(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.vehicle_breakdowns.read() }
    }
    /// `_settings_game.economy.feeder_payment_share`; one field-sized load.
    pub(crate) fn feeder_payment_share(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.feeder_payment_share.read() }
    }
    /// `_settings_game.vehicle.dynamic_engines`; one field-sized load.
    pub(crate) fn dynamic_engines(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.dynamic_engines.read() }
    }
    /// `_settings_game.vehicle.disable_elrails`; one field-sized load.
    pub(crate) fn disable_elrails(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.disable_elrails.read() }
    }
    /// `_settings_game.construction.map_height_limit`; one field-sized load.
    pub(crate) fn map_height_limit(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.map_height_limit.read() }
    }
    /// `_settings_game.construction.map_height_limit = height`; one field-sized store, as
    /// `set_snow_line_height`.
    pub(crate) fn set_map_height_limit(&self, height: u8) {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex; no reference to the setting is live.
        unsafe { self.map_height_limit.cast_mut().write(height) }
    }
    /// `_settings_game.game_creation.custom_sea_level`; one field-sized load.
    pub(crate) fn custom_sea_level(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.custom_sea_level.read() }
    }
    /// `_settings_game.game_creation.custom_terrain_type`; one field-sized load.
    pub(crate) fn custom_terrain_type(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.custom_terrain_type.read() }
    }
    /// `_settings_game.construction.max_bridge_height`; one field-sized load.
    pub(crate) fn max_bridge_height(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.max_bridge_height.read() }
    }
    /// `_settings_game.construction.max_bridge_length`; one field-sized load.
    pub(crate) fn max_bridge_length(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.max_bridge_length.read() }
    }
    /// `_settings_game.construction.max_tunnel_length`; one field-sized load.
    pub(crate) fn max_tunnel_length(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.max_tunnel_length.read() }
    }
    /// `_settings_game.construction.freeform_edges`; one field-sized load.
    pub(crate) fn freeform_edges(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.freeform_edges.read() }
    }
    /// `_settings_game.ai.ai_disable_veh_train`; one field-sized load.
    pub(crate) fn ai_disable_veh_train(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.ai_disable_veh_train.read() }
    }
    /// `_settings_game.ai.ai_disable_veh_roadveh`; one field-sized load.
    pub(crate) fn ai_disable_veh_roadveh(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.ai_disable_veh_roadveh.read() }
    }
    /// `_settings_game.ai.ai_disable_veh_ship`; one field-sized load.
    pub(crate) fn ai_disable_veh_ship(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.ai_disable_veh_ship.read() }
    }
    /// `_settings_client.gui.ai_developer_tools`; one field-sized load.
    pub(crate) fn ai_developer_tools(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.ai_developer_tools.read() }
    }
    /// `_settings_game.ai.ai_disable_veh_aircraft`; one field-sized load.
    pub(crate) fn ai_disable_veh_aircraft(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.ai_disable_veh_aircraft.read() }
    }
    /// `_settings_game.vehicle.max_trains`; one field-sized load.
    pub(crate) fn max_trains(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.max_trains.read() }
    }
    /// `_settings_game.vehicle.max_roadveh`; one field-sized load.
    pub(crate) fn max_roadveh(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.max_roadveh.read() }
    }
    /// `_settings_game.vehicle.max_ships`; one field-sized load.
    pub(crate) fn max_ships(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.max_ships.read() }
    }
    /// `_settings_game.vehicle.max_aircraft`; one field-sized load.
    pub(crate) fn max_aircraft(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.max_aircraft.read() }
    }
    /// `_settings_game.vehicle.never_expire_vehicles`; one field-sized load.
    pub(crate) fn never_expire_vehicles(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.never_expire_vehicles.read() }
    }
    /// `_settings_game.game_creation.starting_year`; one field-sized load.
    pub(crate) fn starting_year(&self) -> crate::timer_game_calendar::CalendarYear {
        // SAFETY: As `road_side`.
        crate::timer_game_calendar::CalendarYear::from_base(unsafe { self.starting_year.read() })
    }
    /// `_settings_game.game_creation.generation_seed`; one field-sized load.
    pub(crate) fn generation_seed(&self) -> u32 {
        // SAFETY: As `road_side`.
        unsafe { self.generation_seed.read() }
    }
    /// `_settings_game.game_creation.generation_seed = seed`; one field-sized store, as
    /// `set_snow_line_height`.
    pub(crate) fn set_generation_seed(&self, seed: u32) {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex; no reference to the setting is live.
        unsafe { self.generation_seed.cast_mut().write(seed) }
    }
    /// `_settings_game.game_creation.map_x`; one field-sized load.
    pub(crate) fn map_x(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.map_x.read() }
    }
    /// `_settings_game.game_creation.map_y`; one field-sized load.
    pub(crate) fn map_y(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.map_y.read() }
    }
    /// `_settings_client.gui.pause_on_newgame`; one field-sized load.
    pub(crate) fn pause_on_newgame(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.pause_on_newgame.read() }
    }
    /// `_settings_client.gui.starting_colour`; one field-sized load.
    pub(crate) fn starting_colour(&self) -> crate::gfx_type::Colours {
        // SAFETY: As `road_side`.
        crate::gfx_type::Colours::from_underlying(unsafe { self.starting_colour.read() })
    }
    /// `_settings_client.gui.starting_colour_secondary`; one field-sized load.
    pub(crate) fn starting_colour_secondary(&self) -> crate::gfx_type::Colours {
        // SAFETY: As `road_side`.
        crate::gfx_type::Colours::from_underlying(unsafe { self.starting_colour_secondary.read() })
    }
    /// `_settings_client.network.reload_cfg`; one field-sized load.
    pub(crate) fn reload_cfg(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.reload_cfg.read() }
    }
    /// `_settings_client.network.participate_survey`; one field-sized load.
    pub(crate) fn participate_survey(&self) -> ParticipateSurvey {
        // SAFETY: As `road_side`.
        ParticipateSurvey(unsafe { self.participate_survey.read() })
    }
    /// `_settings_client.network.bytes_per_frame`: how many bytes may, over a long period, be received per frame? One field-sized load.
    pub(crate) fn bytes_per_frame(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.bytes_per_frame.read() }
    }
    /// `_settings_client.network.bytes_per_frame_burst`: how many bytes may, over a short period, be received? One field-sized load.
    pub(crate) fn bytes_per_frame_burst(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.bytes_per_frame_burst.read() }
    }
    /// `_settings_client.network.commands_per_frame`: how many commands may be sent each `frame_freq` frames? One field-sized load.
    pub(crate) fn commands_per_frame(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.commands_per_frame.read() }
    }
    /// `_settings_client.network.commands_per_frame_server`: how many commands may be sent each `frame_freq` frames? (server-originating commands) One field-sized load.
    pub(crate) fn commands_per_frame_server(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.commands_per_frame_server.read() }
    }
    /// `_settings_client.network.frame_freq`: how often do we send commands to the clients One field-sized load.
    pub(crate) fn frame_freq(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.frame_freq.read() }
    }
    /// `_settings_client.network.max_clients`: maximum amount of clients One field-sized load.
    pub(crate) fn max_clients(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.max_clients.read() }
    }
    /// `_settings_client.network.max_commands_in_queue`: how many commands may there be in the incoming queue before dropping the connection? One field-sized load.
    pub(crate) fn max_commands_in_queue(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.max_commands_in_queue.read() }
    }
    /// `_settings_client.network.max_download_time`: maximum amount of time, in game ticks, a client may take to download the map One field-sized load.
    pub(crate) fn max_download_time(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.max_download_time.read() }
    }
    /// `_settings_client.network.max_init_time`: maximum amount of time, in game ticks, a client may take to initiate joining One field-sized load.
    pub(crate) fn max_init_time(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.max_init_time.read() }
    }
    /// `_settings_client.network.max_join_time`: maximum amount of time, in game ticks, a client may take to sync up during joining One field-sized load.
    pub(crate) fn max_join_time(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.max_join_time.read() }
    }
    /// `_settings_client.network.max_lag_time`: maximum amount of time, in game ticks, a client may be lagging behind the server One field-sized load.
    pub(crate) fn max_lag_time(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.max_lag_time.read() }
    }
    /// `_settings_client.network.max_password_time`: maximum amount of time, in game ticks, a client may take to enter the password One field-sized load.
    pub(crate) fn max_password_time(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.max_password_time.read() }
    }
    /// `_settings_client.network.min_active_clients`: minimum amount of active clients to unpause the game One field-sized load.
    pub(crate) fn min_active_clients(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.min_active_clients.read() }
    }
    /// `_settings_client.network.pause_on_join`: pause the game when people join One field-sized load.
    pub(crate) fn pause_on_join(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.pause_on_join.read() }
    }
    /// `_settings_client.network.server_admin_port`: port the server listens on for the admin network One field-sized load.
    pub(crate) fn server_admin_port(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.server_admin_port.read() }
    }
    /// `_settings_client.network.server_game_type`: Server type: local / public / invite-only. One field-sized load.
    pub(crate) fn server_game_type(&self) -> crate::network_type::ServerGameType {
        // SAFETY: As `road_side`.
        crate::network_type::ServerGameType::from_underlying(unsafe {
            self.server_game_type.read()
        })
    }
    /// `_settings_client.network.server_port`: port the server listens on One field-sized load.
    pub(crate) fn server_port(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.server_port.read() }
    }
    /// `_settings_client.network.sync_freq`: how often do we check whether we are still in-sync One field-sized load.
    pub(crate) fn sync_freq(&self) -> u16 {
        // SAFETY: As `road_side`.
        unsafe { self.sync_freq.read() }
    }
    /// `_settings_game.ai.ai_in_multiplayer`: so we allow AIs in multiplayer. One field-sized
    /// load.
    pub(crate) fn ai_in_multiplayer(&self) -> bool {
        // SAFETY: As `road_side`.
        unsafe { self.ai_in_multiplayer.read() }
    }
    /// `_settings_game.script.script_max_opcode_till_suspend`: max opcode calls till scripts
    /// will suspend. One field-sized load.
    pub(crate) fn script_max_opcode_till_suspend(&self) -> u32 {
        // SAFETY: As `road_side`.
        unsafe { self.script_max_opcode_till_suspend.read() }
    }
    /// `_settings_game.difficulty.competitor_speed`: the speed at which the AI builds. One
    /// field-sized load.
    pub(crate) fn competitor_speed(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.competitor_speed.read() }
    }
    /// `_settings_client.network.max_companies`: maximum amount of companies. One field-sized
    /// load.
    pub(crate) fn max_companies(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.max_companies.read() }
    }
    /// `_settings_game.difficulty.quantity_sea_lakes`; one field-sized load.
    pub(crate) fn quantity_sea_lakes(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.quantity_sea_lakes.read() }
    }
    /// `_settings_game.game_creation.snow_line_height`; one field-sized load.
    pub(crate) fn snow_line_height(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.snow_line_height.read() }
    }
    /// `_settings_game.difficulty.terrain_type`; one field-sized load.
    pub(crate) fn terrain_type(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.terrain_type.read() }
    }
    /// `_settings_game.game_creation.tgen_smoothness`; one field-sized load.
    pub(crate) fn tgen_smoothness(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.tgen_smoothness.read() }
    }
    /// `_settings_game.game_creation.variety`; one field-sized load.
    pub(crate) fn variety(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.variety.read() }
    }
    /// `_settings_game.game_creation.amount_of_rivers`; one field-sized load.
    pub(crate) fn amount_of_rivers(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.amount_of_rivers.read() }
    }
    /// `_settings_game.game_creation.desert_coverage`; one field-sized load.
    pub(crate) fn desert_coverage(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.desert_coverage.read() }
    }
    /// `_settings_game.game_creation.se_flat_world_height`; one field-sized load.
    pub(crate) fn se_flat_world_height(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.se_flat_world_height.read() }
    }
    /// `_settings_game.game_creation.heightmap_height`; one field-sized load.
    pub(crate) fn heightmap_height(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.heightmap_height.read() }
    }
    /// `_settings_game.game_creation.heightmap_rotation`; one field-sized load.
    pub(crate) fn heightmap_rotation(&self) -> crate::heightmap::HeightmapRotation {
        // SAFETY: As `road_side`.
        crate::heightmap::HeightmapRotation::from_underlying(unsafe {
            self.heightmap_rotation.read()
        })
    }
    /// `_settings_game.game_creation.land_generator`; one field-sized load.
    pub(crate) fn land_generator(&self) -> crate::genworld::LandscapeGenerator {
        // SAFETY: As `road_side`.
        crate::genworld::LandscapeGenerator::from_underlying(unsafe { self.land_generator.read() })
    }
    /// `_settings_game.pf.yapf.max_search_nodes`; one field-sized load.
    pub(crate) fn max_search_nodes(&self) -> u32 {
        // SAFETY: As `road_side`.
        unsafe { self.max_search_nodes.read() }
    }
    /// `_settings_game.game_creation.min_river_length`; one field-sized load.
    pub(crate) fn min_river_length(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.min_river_length.read() }
    }
    /// `_settings_game.game_creation.river_route_random`; one field-sized load.
    pub(crate) fn river_route_random(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.river_route_random.read() }
    }
    /// `_settings_game.game_creation.snow_coverage`; one field-sized load.
    pub(crate) fn snow_coverage(&self) -> u8 {
        // SAFETY: As `road_side`.
        unsafe { self.snow_coverage.read() }
    }
    /// `_settings_game.game_creation.tree_placer`; one field-sized load.
    pub(crate) fn tree_placer(&self) -> TreePlacer {
        // SAFETY: As `road_side`.
        TreePlacer(unsafe { self.tree_placer.read() })
    }
    /// `_settings_game.game_creation.snow_line_height = height`; one field-sized store.
    /// `_settings_game` is a mutable C++ object: the catalog holds its fields' addresses
    /// as `const` for the readers, and this writer stores through the same address.
    pub(crate) fn set_snow_line_height(&self, height: u8) {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex; no reference to the setting is live.
        unsafe { self.snow_line_height.cast_mut().write(height) }
    }
    /// `_settings_game.construction.freeform_edges = value`; one field-sized store, as
    /// `set_snow_line_height`.
    pub(crate) fn set_freeform_edges(&self, value: bool) {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex; no reference to the setting is live.
        unsafe { self.freeform_edges.cast_mut().write(value) }
    }
    /// `_settings_game.game_creation.water_borders`; one field-sized load.
    pub(crate) fn water_borders(&self) -> crate::landscape_type::BorderFlags {
        // SAFETY: As `road_side`.
        crate::landscape_type::BorderFlags::from_base(unsafe { self.water_borders.read() })
    }
}

impl SettingAddresses {
    /// `_settings_game.construction.autoslope`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "reads the process-wide C++ setting address while serialized by the game-state mutex"
    )]
    pub(crate) fn autoslope(&self) -> bool {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        unsafe { self.autoslope.read() }
    }
    /// `_settings_game.construction.build_on_slopes`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "reads the process-wide C++ setting address while serialized by the game-state mutex"
    )]
    pub(crate) fn build_on_slopes(&self) -> bool {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        unsafe { self.build_on_slopes.read() }
    }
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
    /// `_settings_game.pf.forbid_90_deg`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "reads the process-wide C++ setting address while serialized by the game-state mutex"
    )]
    pub(crate) fn forbid_90_deg(&self) -> bool {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        unsafe { self.forbid_90_deg.read() }
    }
    /// `_settings_game.vehicle.plane_crashes`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "reads the process-wide C++ setting address while serialized by the game-state mutex"
    )]
    pub(crate) fn plane_crashes(&self) -> u8 {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        unsafe { self.plane_crashes.read() }
    }
    /// `_settings_game.vehicle.plane_speed`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "reads the process-wide C++ setting address while serialized by the game-state mutex"
    )]
    pub(crate) fn plane_speed(&self) -> u8 {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        unsafe { self.plane_speed.read() }
    }
    /// `_settings_game.order.serviceathelipad`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "reads the process-wide C++ setting address while serialized by the game-state mutex"
    )]
    pub(crate) fn service_at_helipad(&self) -> bool {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        unsafe { self.service_at_helipad.read() }
    }
    /// `_settings_game.economy.found_town`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "a field-sized load through the setting's address"
    )]
    pub(crate) fn found_town(&self) -> TownFounding {
        // SAFETY: As `autoslope`.
        TownFounding::from_underlying(unsafe { self.found_town.read() })
    }
    /// `_settings_game.economy.larger_towns`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "a field-sized load through the setting's address"
    )]
    pub(crate) fn larger_towns(&self) -> u8 {
        // SAFETY: As `autoslope`.
        unsafe { self.larger_towns.read() }
    }
    /// `_settings_game.economy.town_layout`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "a field-sized load through the setting's address"
    )]
    pub(crate) fn town_layout(&self) -> TownLayout {
        // SAFETY: As `autoslope`.
        TownLayout::from_underlying(unsafe { self.town_layout.read() })
    }
    /// `_settings_game.game_creation.town_name`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "a field-sized load through the setting's address"
    )]
    pub(crate) fn town_name(&self) -> u8 {
        // SAFETY: As `autoslope`.
        unsafe { self.town_name.read() }
    }
    /// `_settings_game.construction.raw_industry_construction`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "a field-sized load through the setting's address"
    )]
    pub(crate) fn raw_industry_construction(&self) -> u8 {
        // SAFETY: As `autoslope`.
        unsafe { self.raw_industry_construction.read() }
    }
    /// `_settings_game.station.serve_neutral_industries`; one field-sized load.
    #[expect(
        unsafe_code,
        reason = "reads the process-wide C++ setting address while serialized by the game-state mutex"
    )]
    pub(crate) fn station_serve_neutral(&self) -> bool {
        // SAFETY: The catalog addresses the process-wide setting, serialized by the
        // game-state mutex.
        unsafe { self.station_serve_neutral.read() }
    }
}

#[cfg(test)]
impl SettingAddresses {
    /// A catalog with every address null; tests fill the fields their entry reads.
    pub(crate) const NULL: Self = Self {
        ai_developer_tools: std::ptr::null(),
        ai_disable_veh_aircraft: std::ptr::null(),
        ai_disable_veh_roadveh: std::ptr::null(),
        ai_disable_veh_ship: std::ptr::null(),
        ai_disable_veh_train: std::ptr::null(),
        ai_in_multiplayer: std::ptr::null(),
        allow_town_level_crossings: std::ptr::null(),
        allow_town_roads: std::ptr::null(),
        ambient: std::ptr::null(),
        amount_of_rivers: std::ptr::null(),
        autoslope: std::ptr::null(),
        build_on_slopes: std::ptr::null(),
        bytes_per_frame: std::ptr::null(),
        bytes_per_frame_burst: std::ptr::null(),
        command_pause_level: std::ptr::null(),
        commands_per_frame: std::ptr::null(),
        commands_per_frame_server: std::ptr::null(),
        competitor_speed: std::ptr::null(),
        competitors_interval: std::ptr::null(),
        construction_cost: std::ptr::null(),
        currency: std::ptr::null(),
        custom_industry_number: std::ptr::null(),
        custom_sea_level: std::ptr::null(),
        custom_terrain_type: std::ptr::null(),
        desert_coverage: std::ptr::null(),
        developer: std::ptr::null(),
        disable_elrails: std::ptr::null(),
        disaster_sound: std::ptr::null(),
        disasters: std::ptr::null(),
        dist_local_authority: std::ptr::null(),
        dynamic_engines: std::ptr::null(),
        economy: std::ptr::null(),
        economy_type: std::ptr::null(),
        ending_year: std::ptr::null(),
        extend_vehicle_life: std::ptr::null(),
        extra_tree_placement: std::ptr::null(),
        feeder_payment_share: std::ptr::null(),
        forbid_90_deg: std::ptr::null(),
        found_town: std::ptr::null(),
        frame_freq: std::ptr::null(),
        freeform_edges: std::ptr::null(),
        freight_trains: std::ptr::null(),
        generation_seed: std::ptr::null(),
        give_money: std::ptr::null(),
        gradual_loading: std::ptr::null(),
        heightmap_height: std::ptr::null(),
        heightmap_rotation: std::ptr::null(),
        improved_load: std::ptr::null(),
        industry_cargo_scale: std::ptr::null(),
        industry_density: std::ptr::null(),
        industry_platform: std::ptr::null(),
        infinite_money: std::ptr::null(),
        inflation: std::ptr::null(),
        infrastructure_maintenance: std::ptr::null(),
        initial_interest: std::ptr::null(),
        land_generator: std::ptr::null(),
        landscape: std::ptr::null(),
        last_newgrf_count: std::ptr::null(),
        larger_towns: std::ptr::null(),
        limits: std::ptr::null(),
        line_reverse_mode: std::ptr::null(),
        linkgraph: std::ptr::null(),
        loading_indicators: std::ptr::null(),
        lost_vehicle_warn: std::ptr::null(),
        map_height_limit: std::ptr::null(),
        map_x: std::ptr::null(),
        map_y: std::ptr::null(),
        max_aircraft: std::ptr::null(),
        max_bridge_height: std::ptr::null(),
        max_bridge_length: std::ptr::null(),
        max_clients: std::ptr::null(),
        max_commands_in_queue: std::ptr::null(),
        max_companies: std::ptr::null(),
        max_download_time: std::ptr::null(),
        max_init_time: std::ptr::null(),
        max_join_time: std::ptr::null(),
        max_lag_time: std::ptr::null(),
        max_loan: std::ptr::null(),
        max_no_competitors: std::ptr::null(),
        max_password_time: std::ptr::null(),
        max_roadveh: std::ptr::null(),
        max_search_nodes: std::ptr::null(),
        max_ships: std::ptr::null(),
        max_train_length: std::ptr::null(),
        max_trains: std::ptr::null(),
        max_tunnel_length: std::ptr::null(),
        maximum_go_to_depot_penalty: std::ptr::null(),
        min_active_clients: std::ptr::null(),
        min_river_length: std::ptr::null(),
        minutes_per_calendar_year: std::ptr::null(),
        modified_catchment: std::ptr::null(),
        multiple_industry_per_town: std::ptr::null(),
        never_expire_airports: std::ptr::null(),
        never_expire_vehicles: std::ptr::null(),
        new_nonstop: std::ptr::null(),
        new_year: std::ptr::null(),
        newgame_currency: std::ptr::null(),
        newgrf_default_palette: std::ptr::null(),
        no_servicing_if_no_breakdowns: std::ptr::null(),
        number_towns: std::ptr::null(),
        oil_refinery_limit: std::ptr::null(),
        old_diff_level: std::ptr::null(),
        old_units: std::ptr::null(),
        old_vehicle_warn: std::ptr::null(),
        order_review_system: std::ptr::null(),
        participate_survey: std::ptr::null(),
        path_backoff_interval: std::ptr::null(),
        pause_on_join: std::ptr::null(),
        pause_on_newgame: std::ptr::null(),
        plane_crashes: std::ptr::null(),
        plane_speed: std::ptr::null(),
        population_in_label: std::ptr::null(),
        quantity_sea_lakes: std::ptr::null(),
        rail_crossing_penalty: std::ptr::null(),
        rail_curve45_penalty: std::ptr::null(),
        rail_curve90_penalty: std::ptr::null(),
        rail_depot_reverse_penalty: std::ptr::null(),
        rail_doubleslip_penalty: std::ptr::null(),
        rail_firstred_exit_penalty: std::ptr::null(),
        rail_firstred_penalty: std::ptr::null(),
        rail_firstred_twoway_eol: std::ptr::null(),
        rail_lastred_exit_penalty: std::ptr::null(),
        rail_lastred_penalty: std::ptr::null(),
        rail_longer_platform_penalty: std::ptr::null(),
        rail_longer_platform_per_tile_penalty: std::ptr::null(),
        rail_look_ahead_max_signals: std::ptr::null(),
        rail_look_ahead_signal_p0: std::ptr::null(),
        rail_look_ahead_signal_p1: std::ptr::null(),
        rail_look_ahead_signal_p2: std::ptr::null(),
        rail_pbs_cross_penalty: std::ptr::null(),
        rail_pbs_signal_back_penalty: std::ptr::null(),
        rail_pbs_station_penalty: std::ptr::null(),
        rail_shorter_platform_penalty: std::ptr::null(),
        rail_shorter_platform_per_tile_penalty: std::ptr::null(),
        rail_slope_penalty: std::ptr::null(),
        rail_station_penalty: std::ptr::null(),
        raw_industry_construction: std::ptr::null(),
        recalc_interval: std::ptr::null(),
        reload_cfg: std::ptr::null(),
        reserve_paths: std::ptr::null(),
        reverse_at_signals: std::ptr::null(),
        river_route_random: std::ptr::null(),
        road_crossing_penalty: std::ptr::null(),
        road_curve_penalty: std::ptr::null(),
        road_side: std::ptr::null(),
        road_slope_penalty: std::ptr::null(),
        road_stop_bay_occupied_penalty: std::ptr::null(),
        road_stop_occupied_penalty: std::ptr::null(),
        road_stop_penalty: std::ptr::null(),
        roadveh_acceleration_model: std::ptr::null(),
        roadveh_queue: std::ptr::null(),
        roadveh_slope_steepness: std::ptr::null(),
        script_max_opcode_till_suspend: std::ptr::null(),
        se_flat_world_height: std::ptr::null(),
        selectgoods: std::ptr::null(),
        server_admin_port: std::ptr::null(),
        server_game_type: std::ptr::null(),
        server_port: std::ptr::null(),
        service_at_helipad: std::ptr::null(),
        sg_full_load_any: std::ptr::null(),
        sg_new_nonstop: std::ptr::null(),
        ship_curve45_penalty: std::ptr::null(),
        ship_curve90_penalty: std::ptr::null(),
        show_date_in_logs: std::ptr::null(),
        show_finances: std::ptr::null(),
        smoke_amount: std::ptr::null(),
        snow_coverage: std::ptr::null(),
        snow_line_height: std::ptr::null(),
        starting_colour: std::ptr::null(),
        starting_colour_secondary: std::ptr::null(),
        starting_year: std::ptr::null(),
        station_noise_level: std::ptr::null(),
        station_serve_neutral: std::ptr::null(),
        subsidy_multiplier: std::ptr::null(),
        sync_freq: std::ptr::null(),
        terrain_type: std::ptr::null(),
        tgen_smoothness: std::ptr::null(),
        timekeeping_units: std::ptr::null(),
        town_cargo_scale: std::ptr::null(),
        town_cargogen_mode: std::ptr::null(),
        town_council_tolerance: std::ptr::null(),
        town_growth_rate: std::ptr::null(),
        town_layout: std::ptr::null(),
        town_name: std::ptr::null(),
        town_noise_population: std::ptr::null(),
        train_acceleration_model: std::ptr::null(),
        train_signal_side: std::ptr::null(),
        train_slope_steepness: std::ptr::null(),
        tree_placer: std::ptr::null(),
        units_force: std::ptr::null(),
        units_height: std::ptr::null(),
        units_power: std::ptr::null(),
        units_velocity: std::ptr::null(),
        units_velocity_nautical: std::ptr::null(),
        units_volume: std::ptr::null(),
        units_weight: std::ptr::null(),
        variety: std::ptr::null(),
        vehicle_breakdowns: std::ptr::null(),
        vehicle_costs: std::ptr::null(),
        vehicle_income_warn: std::ptr::null(),
        wagon_speed_limits: std::ptr::null(),
        wait_for_pbs_path: std::ptr::null(),
        wait_oneway_signal: std::ptr::null(),
        wait_twoway_signal: std::ptr::null(),
        water_borders: std::ptr::null(),
        zoom_max: std::ptr::null(),
        zoom_min: std::ptr::null(),
    };
}

/// One field-sized load of the setting at `address`, one of [`SettingAddresses`]', as `T`.
#[expect(
    unsafe_code,
    reason = "a field-sized load through a process-lifetime setting address"
)]
fn load<S, T: Copy>(address: *const S) -> T {
    const { assert!(size_of::<S>() == size_of::<T>()) };
    // SAFETY: The catalog addresses the process-wide setting, serialized by the game-state
    // mutex; `T` has the setting's representation.
    unsafe { address.cast::<T>().read() }
}
/// One field-sized store, as [`load`]: `_settings_game` is a mutable C++ object, whose addresses
/// the catalog holds as `const` for the readers.
#[expect(
    unsafe_code,
    reason = "a field-sized store through a process-lifetime setting address"
)]
fn store<S, T: Copy>(address: *const S, value: T) {
    const { assert!(size_of::<S>() == size_of::<T>()) };
    // SAFETY: As `load`; no reference to the setting is live.
    unsafe { address.cast_mut().cast::<T>().write(value) }
}

/// The typed loads and stores of settings, by their members of [`SettingAddresses`].
macro_rules! setting_accessors {
    ($( $(#[$meta:meta])* $kind:ident $function:ident($field:ident: $type:ty) )*) => {
        impl SettingAddresses {
            $( setting_accessors!(@$kind $(#[$meta])* $function, $field, $type); )*
        }
    };
    (@load $(#[$meta:meta])* $function:ident, $field:ident, $type:ty) => {
        $(#[$meta])*
        pub(crate) fn $function(&self) -> $type {
            load(self.$field)
        }
    };
    (@store $(#[$meta:meta])* $function:ident, $field:ident, $type:ty) => {
        $(#[$meta])*
        pub(crate) fn $function(&self, value: $type) {
            store(self.$field, value);
        }
    };
}

setting_accessors! {
    /// `_settings_game.locale.currency`.
    load currency(currency: u8)
    /// `_settings_client.gui.developer`.
    load developer(developer: u8)
    /// `_settings_game.difficulty.industry_density`.
    load industry_density(industry_density: u8)
    /// `_settings_game.difficulty.max_loan`.
    load max_loan(max_loan: u32)
    /// `_settings_game.vehicle.max_train_length`.
    load max_train_length(max_train_length: u8)
    /// `_settings_game.station.modified_catchment`.
    load modified_catchment(modified_catchment: bool)
    /// `_settings_newgame.locale.currency`.
    load newgame_currency(newgame_currency: u8)
    /// `_settings_game.difficulty.number_towns`.
    load number_towns(number_towns: u8)
    /// `_old_diff_level`.
    load old_diff_level(old_diff_level: u8)
    /// `_old_units`.
    load old_units(old_units: u8)
    /// `_settings_game.vehicle.roadveh_slope_steepness`.
    load roadveh_slope_steepness(roadveh_slope_steepness: u8)
    /// `_settings_client.gui.show_date_in_logs`.
    load show_date_in_logs(show_date_in_logs: bool)
    /// `_settings_game.difficulty.subsidy_multiplier`.
    load subsidy_multiplier(subsidy_multiplier: u8)
    /// `_settings_game.economy.town_cargogen_mode`.
    load town_cargogen_mode(town_cargogen_mode: TownCargoGenMode)
    /// `_settings_game.vehicle.train_slope_steepness`.
    load train_slope_steepness(train_slope_steepness: u8)
    /// `_settings_game.locale.units_force`.
    load units_force(units_force: u8)
    /// `_settings_game.locale.units_height`.
    load units_height(units_height: u8)
    /// `_settings_game.locale.units_power`.
    load units_power(units_power: u8)
    /// `_settings_game.locale.units_velocity`.
    load units_velocity(units_velocity: u8)
    /// `_settings_game.locale.units_velocity_nautical`.
    load units_velocity_nautical(units_velocity_nautical: u8)
    /// `_settings_game.locale.units_volume`.
    load units_volume(units_volume: u8)
    /// `_settings_game.locale.units_weight`.
    load units_weight(units_weight: u8)
    /// `_settings_game.pf.wait_for_pbs_path`.
    load wait_for_pbs_path(wait_for_pbs_path: u8)
    /// `_settings_game.pf.wait_oneway_signal`.
    load wait_oneway_signal(wait_oneway_signal: u8)
    /// `_settings_game.pf.wait_twoway_signal`.
    load wait_twoway_signal(wait_twoway_signal: u8)

    /// `_settings_game.economy.allow_town_level_crossings = value`.
    store set_allow_town_level_crossings(allow_town_level_crossings: bool)
    /// `_settings_game.economy.allow_town_roads = value`.
    store set_allow_town_roads(allow_town_roads: bool)
    /// `_settings_game.difficulty.competitors_interval = value`.
    store set_competitors_interval(competitors_interval: u16)
    /// `_settings_game.locale.currency = value`.
    store set_currency(currency: u8)
    /// `_settings_game.vehicle.disable_elrails = value`.
    store set_disable_elrails(disable_elrails: bool)
    /// `_settings_game.vehicle.dynamic_engines = value`.
    store set_dynamic_engines(dynamic_engines: bool)
    /// `_settings_game.game_creation.ending_year = value`.
    store set_ending_year(ending_year: CalendarYear)
    /// `_settings_game.economy.feeder_payment_share = value`.
    store set_feeder_payment_share(feeder_payment_share: u8)
    /// `_settings_game.pf.forbid_90_deg = value`.
    store set_forbid_90_deg(forbid_90_deg: bool)
    /// `_settings_game.difficulty.industry_density = value`.
    store set_industry_density(industry_density: u8)
    /// `_settings_game.economy.infrastructure_maintenance = value`.
    store set_infrastructure_maintenance(infrastructure_maintenance: bool)
    /// `_settings_game.game_creation.landscape = value`.
    store set_landscape(landscape: LandscapeType)
    /// `_settings_client.gui.last_newgrf_count = value`.
    store set_last_newgrf_count(last_newgrf_count: u32)
    /// `_settings_game.construction.max_bridge_length = value`.
    store set_max_bridge_length(max_bridge_length: u16)
    /// `_settings_game.difficulty.max_loan = value`.
    store set_max_loan(max_loan: u32)
    /// `_settings_game.vehicle.max_train_length = value`.
    store set_max_train_length(max_train_length: u8)
    /// `_settings_game.construction.max_tunnel_length = value`.
    store set_max_tunnel_length(max_tunnel_length: u16)
    /// `_settings_game.station.modified_catchment = value`.
    store set_modified_catchment(modified_catchment: bool)
    /// `_settings_game.difficulty.number_towns = value`.
    store set_number_towns(number_towns: u8)
    /// `_settings_game.vehicle.plane_crashes = value`.
    store set_plane_crashes(plane_crashes: u8)
    /// `_settings_game.vehicle.plane_speed = value`.
    store set_plane_speed(plane_speed: u8)
    /// `_settings_game.pf.reverse_at_signals = value`.
    store set_reverse_at_signals(reverse_at_signals: bool)
    /// `_settings_game.vehicle.road_side = value`.
    store set_road_side(road_side: u8)
    /// `_settings_game.vehicle.roadveh_acceleration_model = value`.
    store set_roadveh_acceleration_model(roadveh_acceleration_model: u8)
    /// `_settings_game.vehicle.roadveh_slope_steepness = value`.
    store set_roadveh_slope_steepness(roadveh_slope_steepness: u8)
    /// `_settings_game.economy.station_noise_level = value`.
    store set_station_noise_level(station_noise_level: bool)
    /// `_settings_game.station.serve_neutral_industries = value`.
    store set_station_serve_neutral(station_serve_neutral: bool)
    /// `_settings_game.economy.timekeeping_units = value`.
    store set_timekeeping_units(timekeeping_units: TimekeepingUnits)
    /// `_settings_game.economy.town_cargogen_mode = value`.
    store set_town_cargogen_mode(town_cargogen_mode: TownCargoGenMode)
    /// `_settings_game.difficulty.town_council_tolerance = value`.
    store set_town_council_tolerance(town_council_tolerance: u8)
    /// `_settings_game.economy.town_layout = value`.
    store set_town_layout(town_layout: TownLayout)
    /// `_settings_game.game_creation.town_name = value`.
    store set_town_name(town_name: u8)
    /// `_settings_game.vehicle.train_acceleration_model = value`.
    store set_train_acceleration_model(train_acceleration_model: u8)
    /// `_settings_game.vehicle.train_slope_steepness = value`.
    store set_train_slope_steepness(train_slope_steepness: u8)
    /// `_settings_game.locale.units_force = value`.
    store set_units_force(units_force: u8)
    /// `_settings_game.locale.units_height = value`.
    store set_units_height(units_height: u8)
    /// `_settings_game.locale.units_power = value`.
    store set_units_power(units_power: u8)
    /// `_settings_game.locale.units_velocity = value`.
    store set_units_velocity(units_velocity: u8)
    /// `_settings_game.locale.units_velocity_nautical = value`.
    store set_units_velocity_nautical(units_velocity_nautical: u8)
    /// `_settings_game.locale.units_volume = value`.
    store set_units_volume(units_volume: u8)
    /// `_settings_game.locale.units_weight = value`.
    store set_units_weight(units_weight: u8)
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
