/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ship_cmd.cpp`: handling of ships, with the `Ship` members of `ship.h` whose state Rust
//! owns: `state`, `rotation`, the rotation coordinates and the cached `path`.
//!
//! Each entry receives a live ship record, whose `ship` link names the ship state it
//! holds. Both stay live and serialized by the game-state mutex for the synchronous call.
//! Every field is read and written in place at the original's observation point, and no
//! reference into the record or the owner lives across a service.
#![allow(clippy::verbose_bit_mask, clippy::if_not_else)]

use crate::base_station_base::{self, BaseStation, Station};
use crate::cargo_type::is_valid_cargo_type;
use crate::command_type::DoCommandFlag;
use crate::company_func::current_company;
use crate::depot_base::{DepotRef, iterate_depots};
use crate::direction_func::{
    change_dir, diag_dir_to_dir, dir_difference, dir_to_diag_dir, is_valid_diag_direction,
    reverse_dir,
};
use crate::direction_type::{DiagDirection, DirDiff, Direction};
use crate::economy_type::ExpensesType;
use crate::engine_gui::{EnginePicture, EngineSpriteSize};
use crate::engine_type::EngineID;
use crate::framerate_type::{PerformanceAccumulator, PerformanceElement};
use crate::game_state::GameState;
use crate::gfx_type::SpriteID;
use crate::map_func::{Map, World};
use crate::movement::CachedTable;
use crate::newgrf_properties::PropertyID;
use crate::newgrf_vehicle::get_vehicle_property;
use crate::newgrf_vehicle::{get_custom_vehicle_icon, get_custom_vehicle_sprite};
use crate::news_func::add_vehicle_news_item;
use crate::news_type::NewsType;
use crate::order_type::{
    DestinationID, OrderDepotActionFlags, OrderDepotTypeFlag, OrderDepotTypeFlags,
    OrderNonStopFlag, OrderNonStopFlags, OrderType,
};
use crate::random_func;
use crate::raw_field::{read_field, write_field};
use crate::script_event_types::ScriptEvent;
use crate::services::Services;
use crate::services_assert::native_assert;
use crate::settings_type::settings_game;
use crate::ship_yapf::ShipPathCache;
use crate::slope_func::get_inclined_slope_direction;
use crate::sprite::SpriteBounds;
use crate::station_type::{StationFacility, StationHadVehicleOfType, StationID};
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::STR_NEWS_FIRST_SHIP_ARRIVAL;
use crate::tile_cmd::VehicleEnterTileState;
use crate::tile_type::{TILE_HEIGHT, TILE_SIZE, TileIndex, TileType};
use crate::track_func::{
    axis_to_track_bits, diag_dir_to_diag_trackdir, diagdir_reaches_tracks, find_first_track,
    is_diagonal_track, track_bits_to_track, track_direction_to_trackdir,
    track_status_to_track_bits, track_to_opposite_track, track_to_track_bits,
    trackdir_bits_to_track_bits, trackdir_to_exitdir, trackdir_to_track, trackdir_to_trackdir_bits,
    vehicle_exit_dir,
};
use crate::track_type::{Track, TrackBits, Trackdir};
use crate::transport_type::TransportType;
use crate::vehicle::viewport::{update_place_on_viewport, update_viewport};
use crate::vehicle::{VehicleRef, VehicleServices, maintenance};
use crate::vehicle_base::VehicleSpriteSeq;
use crate::vehicle_base::{ClosestDepot, VehState, VehStates};
use crate::vehicle_func::is_custom_vehicle_sprite_num;
use crate::vehicle_type::EngineImageType;
use crate::vehicle_type::VehicleType;
use crate::water_map::{LockPart, WaterClass};
use crate::water_regions::{
    WATER_REGION_EDGE_LENGTH, WaterRegionPatchDesc, WaterVisit, calculate_water_region_patch_hash,
    get_water_region_patch_info, visit_water_region_patch_neighbours,
};
use crate::window_func::{invalidate_window_data, set_window_classes_dirty, set_window_dirty};
use crate::window_type::{WindowClass, WindowNumber};
use std::collections::{HashSet, VecDeque};
use std::mem::MaybeUninit;
use std::ptr::NonNull;

/// Max distance in tiles (as the crow flies) to search for depots when user clicks "go to depot".
const MAX_SHIP_DEPOT_SEARCH_DISTANCE: u32 = 80;

crate::abi::shared_records! {
    fn abi_record;
    /// The scalar members of `Ship`. This is the first member of the stable allocation; the
    /// path stays Rust-private.
    "OpenTTDShipState" ["ship_state"] => pub struct ShipFields {
        /// The "track" the ship is following.
        pub state: TrackBits,
        /// Visible direction.
        pub rotation: Direction,
        /// NOSAVE: X Position before rotation.
        pub rotation_x_pos: i16,
        /// NOSAVE: Y Position before rotation.
        pub rotation_y_pos: i16,
    }
}

/// The members `Ship` adds to `Vehicle`: its scalar members and its cached path.
#[repr(C)]
pub struct ShipState {
    fields: ShipFields,
    /// Cached path.
    pub(crate) path: ShipPathCache,
}
impl ShipState {
    /// `Ship()`: the members' defaults.
    pub(crate) fn new() -> Self {
        Self {
            fields: ShipFields {
                state: TrackBits::TRACK_BIT_NONE,
                rotation: Direction::INVALID_DIR,
                rotation_x_pos: 0,
                rotation_y_pos: 0,
            },
            path: ShipPathCache::default(),
        }
    }
}
/// A ship: its live record and the live ship owner its record names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ship {
    pub(crate) v: VehicleRef,
    s: NonNull<ShipState>,
}
impl Ship {
    /// The ship whose record is `v`, a live ship's, as a `Ship` member's `this` is.
    #[allow(unsafe_code)]
    pub(crate) fn of(v: VehicleRef) -> Self {
        // SAFETY: Every ship's record holds its ship state.
        Self {
            v,
            s: unsafe { NonNull::new_unchecked(v.ship()) },
        }
    }
    /// `Ship::From(v)`: the ship `v` is, with `Ship::From`'s type assertion.
    pub(crate) fn from_vehicle(v: VehicleRef) -> Self {
        native_assert!(v.r#type() == VehicleType::VEH_SHIP);
        Self::of(v)
    }
    /// `Ship::state`.
    #[allow(unsafe_code)]
    pub(crate) fn state(self) -> TrackBits {
        read_field!(self.s.as_ptr(), fields.state)
    }
    /// Store `Ship::state`.
    #[allow(unsafe_code)]
    pub(crate) fn set_state(self, state: TrackBits) {
        write_field!(self.s.as_ptr(), fields.state, state);
    }
    /// `Ship::rotation`.
    #[allow(unsafe_code)]
    pub(crate) fn rotation(self) -> Direction {
        read_field!(self.s.as_ptr(), fields.rotation)
    }
    /// `Ship::rotation_x_pos`.
    #[expect(unsafe_code, reason = "a field-sized load of the live owner")]
    fn rotation_x_pos(self) -> i16 {
        read_field!(self.s.as_ptr(), fields.rotation_x_pos)
    }
    /// `Ship::rotation_y_pos`.
    #[expect(unsafe_code, reason = "a field-sized load of the live owner")]
    fn rotation_y_pos(self) -> i16 {
        read_field!(self.s.as_ptr(), fields.rotation_y_pos)
    }
    #[allow(unsafe_code)]
    pub(crate) fn set_rotation(self, rotation: Direction) {
        write_field!(self.s.as_ptr(), fields.rotation, rotation);
    }
    #[allow(unsafe_code)]
    pub(crate) fn set_rotation_x_pos(self, rotation_x_pos: i16) {
        write_field!(self.s.as_ptr(), fields.rotation_x_pos, rotation_x_pos);
    }
    #[allow(unsafe_code)]
    pub(crate) fn set_rotation_y_pos(self, rotation_y_pos: i16) {
        write_field!(self.s.as_ptr(), fields.rotation_y_pos, rotation_y_pos);
    }
    /// `f` over `Ship::path`, which `f` holds the only reference to for its call: it calls
    /// no service that reaches the controller or a ship's owner.
    #[allow(unsafe_code)]
    fn with_path<R>(self, f: impl FnOnce(&mut ShipPathCache) -> R) -> R {
        // SAFETY: A live owner on the game thread, which no other reference names during `f`.
        f(unsafe { &mut (*self.s.as_ptr()).path })
    }
    /// `path.empty()`.
    fn path_empty(self) -> bool {
        self.with_path(|path| path.empty())
    }
    /// `path.back()`, under the original's nonempty precondition.
    fn path_back(self) -> Trackdir {
        self.with_path(|path| path.back())
    }
    /// `path.pop_back()`.
    fn path_pop_back(self) {
        self.with_path(ShipPathCache::pop_back);
    }
    /// `path.clear()`.
    fn path_clear(self) {
        self.with_path(ShipPathCache::clear);
    }
    /// `Ship::IsInDepot`, which is also a ship's `Vehicle::IsChainInDepot`.
    pub(crate) fn is_in_depot(self) -> bool {
        self.state() == TrackBits::TRACK_BIT_DEPOT
    }
}

/// The tables one ship entry runs in, and its map descriptor.
pub(crate) struct Tables<'a> {
    vs: &'a VehicleServices,
    ss: &'a Services,
    movement: CachedTable<'a>,
}
impl<'a> Tables<'a> {
    /// The tables of an entry. Orders, loading, sound, `NewGRF`, movement, window, news,
    /// script, depot and viewport callbacks cannot load or reset the map or yield the
    /// game-state mutex, so the descriptor holds for the entry; nested entries build their
    /// own.
    #[allow(unsafe_code)]
    pub(crate) fn new(vs: &'a VehicleServices, ss: &'a Services) -> Self {
        Self {
            vs,
            ss,
            // SAFETY: As this function's contract.
            movement: unsafe { CachedTable::audited(ss) },
        }
    }
    /// The entry's map descriptor, loaded at its first use.
    fn world(&self) -> &World<'a> {
        self.movement.world()
    }
    fn map(&self) -> Map {
        self.world().dimensions
    }
    /// `v->UpdatePosition()`.
    fn update_position(&self, v: VehicleRef) {
        crate::vehicle::occupancy::update_position(v, self.map());
    }
    /// `VehicleEnterTile(v, tile, x, y)`.
    #[allow(unsafe_code)]
    fn vehicle_enter_tile(
        &self,
        v: VehicleRef,
        tile: TileIndex,
        x: i32,
        y: i32,
    ) -> crate::tile_cmd::VehicleEnterTileStates {
        // SAFETY: The same live serialized shell as the original callback; no owner borrow
        // spans it.
        unsafe { self.movement.get().vehicle_enter_tile(v, tile, x, y) }
    }
    /// `TrackStatusToTrackBits(GetTileTrackStatus(tile, TRANSPORT_WATER, 0, side))`.
    fn water_track_bits(&self, tile: TileIndex, side: DiagDirection) -> TrackBits {
        track_status_to_track_bits(self.movement.get().get_tile_track_status_in_world(
            self.world(),
            tile,
            TransportType::TRANSPORT_WATER,
            0,
            side,
        ))
    }
    /// The company table, through base maintenance.
    #[allow(unsafe_code)]
    fn company(&self) -> &crate::company::Services {
        // SAFETY: Base maintenance names the shared static command and company tables.
        unsafe { &*((*(*(*self.vs.maintenance).transaction).commands).company)() }
    }
}

/// `GetEffectiveWaterClass`: determine the effective `WaterClass` for a ship travelling on
/// a tile.
#[inline]
pub(crate) fn get_effective_water_class(world: &World<'_>, tile: TileIndex) -> WaterClass {
    if world.has_tile_water_class(tile) {
        return world.get_water_class(tile);
    }
    if world.kind(tile) == TileType::MP_TUNNELBRIDGE {
        native_assert!(world.assertions() => world.get_tunnel_bridge_transport_type(tile) == TransportType::TRANSPORT_WATER);
        return WaterClass::Canal;
    }
    if world.kind(tile) == TileType::MP_RAILWAY {
        native_assert!(world.assertions() => world.get_rail_ground_type(tile) == crate::rail_map::RailGroundType::HalfTileWater);
        return WaterClass::Sea;
    }
    crate::services_assert::not_reached()
}

/// `visited_patch_hashes` and `patches_to_search`, the original's two function statics of
/// `FindClosestShipDepot`.
#[derive(Default)]
struct DepotSearch {
    visited_patch_hashes: HashSet<i32>,
    patches_to_search: VecDeque<WaterRegionPatchDesc>,
}
static DEPOT_SEARCH: GameState<Option<DepotSearch>> = GameState::new(None);
impl DepotSearch {
    /// The statics, out of their slot for one search. The caller holds the game-state mutex.
    #[allow(unsafe_code)]
    fn take() -> Self {
        // SAFETY: Native entries serialize access; the slot borrow ends here.
        unsafe { (*DEPOT_SEARCH.get()).take().unwrap_or_default() }
    }
    /// Return the statics to their slot, keeping their capacity.
    #[allow(unsafe_code)]
    fn put_back(self) {
        // SAFETY: As `take`.
        unsafe { *DEPOT_SEARCH.get() = Some(self) };
    }
}

/// `FindClosestShipDepot`.
#[allow(unsafe_code)]
fn find_closest_ship_depot(t: &Tables<'_>, v: VehicleRef, max_distance: u32) -> Option<DepotRef> {
    crate::witness::hit(crate::witness::SHIP_DEPOT_SEARCH);
    let world = t.world();
    let map = world.dimensions;
    // `int max_region_distance = (max_distance / WATER_REGION_EDGE_LENGTH) + 1`, in `uint`.
    let max_region_distance = (max_distance / WATER_REGION_EDGE_LENGTH.cast_unsigned())
        .wrapping_add(1)
        .cast_signed();
    // SAFETY: The shared table returns the static water table, whose service returns the
    // current map's region owner. `&mut` is formed only for each `water_regions` call.
    let regions = unsafe { &*(t.ss.water_services)() }.regions();
    let mut search = DepotSearch::take();
    search.visited_patch_hashes.clear();
    search.patches_to_search.clear();

    /* Step 1: find a set of reachable Water Region Patches using BFS. */
    // SAFETY: As `regions`.
    let start_patch = get_water_region_patch_info(unsafe { &mut *regions }, world, t.ss, v.tile());
    search.patches_to_search.push_back(start_patch);
    search
        .visited_patch_hashes
        .insert(calculate_water_region_patch_hash(map, start_patch));

    while let Some(current_node) = search.patches_to_search.pop_front() {
        /* Remove first patch from the queue and make it the current patch. */

        /* Add neighbours of the current patch to the search queue. */
        let mut visit = WaterVisit::new();
        // SAFETY: As `regions`.
        while let Some(water_region_patch) = visit_water_region_patch_neighbours(
            unsafe { &mut *regions },
            world,
            t.ss,
            &mut visit,
            current_node,
        ) {
            /* Note that we check the max distance per axis, not the total distance. */
            if (water_region_patch.x - start_patch.x).abs() > max_region_distance
                || (water_region_patch.y - start_patch.y).abs() > max_region_distance
            {
                continue;
            }

            let hash = calculate_water_region_patch_hash(map, water_region_patch);
            if !search.visited_patch_hashes.contains(&hash) {
                search.visited_patch_hashes.insert(hash);
                search.patches_to_search.push_back(water_region_patch);
            }
        }
    }

    /* Step 2: Find the closest depot within the reachable Water Region Patches. */
    let mut best_depot = None;
    let mut best_dist_sq = u32::MAX;
    for depot in iterate_depots() {
        let tile = depot.xy();
        if world.is_ship_depot_tile(tile) && world.is_tile_owner(tile, v.owner()) {
            let dist_sq = map.distance_square(tile, v.tile());
            if dist_sq < best_dist_sq
                && dist_sq <= max_distance.wrapping_mul(max_distance)
                && search
                    .visited_patch_hashes
                    .contains(&calculate_water_region_patch_hash(
                        map,
                        // SAFETY: As `regions`.
                        get_water_region_patch_info(unsafe { &mut *regions }, world, t.ss, tile),
                    ))
            {
                best_dist_sq = dist_sq;
                best_depot = Some(depot);
            }
        }
    }
    search.put_back();

    best_depot
}

/// `CheckIfShipNeedsService`.
#[allow(unsafe_code)]
fn check_if_ship_needs_service(t: &Tables<'_>, v: Ship) {
    let company = t.company();
    let defaults =
        crate::company::CompanyRef::get(company.identity, v.v.owner()).vehicle_defaults();
    if read_field!(defaults, servint_ships) == 0
        || !maintenance::needs_automatic_servicing(v.v, t.vs)
    {
        return;
    }
    if v.is_in_depot() {
        maintenance::vehicle_service_in_depot(v.v, t.vs);
        return;
    }

    let max_distance = settings_game().pf.yapf.maximum_go_to_depot_penalty.get()
        / crate::pathfinder_type::YAPF_TILE_LENGTH.cast_unsigned();

    let Some(depot) = find_closest_ship_depot(t, v.v, max_distance) else {
        if v.v.current_order().is_type(OrderType::OT_GOTO_DEPOT) {
            crate::orders::make_dummy(v.v);
            crate::vehicle_gui::set_start_stop_dirty(v.v);
        }
        return;
    };
    crate::witness::hit(crate::witness::SHIP_AUTO_SERVICE);

    crate::orders::current_order(v.v).make_go_to_depot(
        DestinationID::from_base(depot.index().base()),
        OrderDepotTypeFlags::from_element(OrderDepotTypeFlag::Service),
        OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate),
        OrderDepotActionFlags::EMPTY,
        crate::cargo_type::CargoType::CARGO_NO_REFIT,
    );
    set_dest_tile(v, depot.xy());
    crate::vehicle_gui::set_start_stop_dirty(v.v);
}

/// `Ship::UpdateCache`: update the caches of this ship.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "UpdateCache's uint raw_speed and the uint16_t cache members of GetVehicleProperty's int"
)]
pub(crate) fn update_cache(t: &Tables<'_>, v: Ship) {
    let svi = v.v.get_engine(t.vs).ship_veh_info();

    /* Get speed fraction for the current water type. Aqueducts are always canals. */
    let is_ocean = get_effective_water_class(t.world(), v.v.tile()) == WaterClass::Sea;
    let raw_speed = get_vehicle_property(
        t.vs.newgrf(),
        v.v,
        PropertyID::PROP_SHIP_SPEED,
        i32::from(svi.max_speed()),
        false,
    ) as u32;
    v.v.set_cached_max_speed(crate::engine_type::apply_water_class_speed_frac(
        raw_speed,
        is_ocean,
        svi.ocean_speed_frac(),
        svi.canal_speed_frac(),
    ) as u16);

    /* Update cargo aging period. */
    v.v.set_cached_cargo_age_period(get_vehicle_property(
        t.vs.newgrf(),
        v.v,
        PropertyID::PROP_SHIP_CARGO_AGE_PERIOD,
        i32::from(v.v.get_engine(t.vs).info().cargo_age_period()),
        false,
    ) as u16);

    crate::vehicle_effect::update_visual_effect(t.vs, t.ss, v.v, true);
}

/// `Ship::OnNewCalendarDay`: calendar day handler.
pub(crate) fn on_new_calendar_day(v: VehicleRef, vs: &VehicleServices) {
    maintenance::age_vehicle(v, vs);
}

/// `Ship::Tick`, for the scheduler's dispatch over a live ship and the kept export.
pub(crate) fn scheduler_tick(v: VehicleRef, vs: &VehicleServices, shared: &Services) -> bool {
    tick(&Tables::new(vs, shared), Ship::of(v))
}

/// `Ship::OnNewEconomyDay`: economy day handler.
pub(crate) fn on_new_economy_day(v: VehicleRef, vs: &VehicleServices, shared: &Services) {
    let t = Tables::new(vs, shared);
    let v = Ship::of(v);
    crate::witness::hit(crate::witness::SHIP_ECONOMY_DAY);
    maintenance::economy_age_vehicle(v.v, t.vs);

    v.v.set_day_counter(v.v.day_counter().wrapping_add(1));
    if (v.v.day_counter() & 7) == 0 {
        maintenance::decrease_vehicle_value(v.v);
    }

    maintenance::check_vehicle_breakdown(v.v);
    check_if_ship_needs_service(&t, v);

    crate::orders::check_orders(v.v, t.vs.orders());

    if v.v.running_ticks() == 0 {
        return;
    }

    let cost = get_running_cost(t.vs, v.v).saturating_mul(i64::from(v.v.running_ticks()))
        / i64::from(
            crate::timer_game_calendar::CalendarTime::DAYS_IN_YEAR
                * crate::timer_game_tick::DAY_TICKS,
        );

    v.v.set_profit_this_year(v.v.profit_this_year().saturating_sub(cost));
    v.v.set_running_ticks(0);

    crate::company::subtract_money_from_company_fract(
        t.company().finance,
        v.v.owner(),
        cost,
        ExpensesType::EXPENSES_SHIP_RUN,
    );

    set_window_dirty(
        WindowClass::WC_VEHICLE_DETAILS,
        WindowNumber::from(v.v.index()),
    );
    /* we need this for the profit */
    set_window_classes_dirty(WindowClass::WC_SHIPS_LIST);
}

/// `Ship::GetVehicleTrackdir`.
pub(crate) fn get_vehicle_trackdir(world: &World<'_>, v: Ship) -> Trackdir {
    if v.v.vehstatus().test(VehState::Crashed) {
        return Trackdir::INVALID_TRACKDIR;
    }

    if v.is_in_depot() {
        /* We'll assume the ship is facing outwards */
        return diag_dir_to_diag_trackdir(world.get_ship_depot_direction(v.v.tile()));
    }

    if v.state() == TrackBits::TRACK_BIT_WORMHOLE {
        /* ship on aqueduct, so just use its direction and assume a diagonal track */
        return diag_dir_to_diag_trackdir(dir_to_diag_dir(v.v.direction()));
    }

    track_direction_to_trackdir(find_first_track(v.state()), v.v.direction())
}

/// `Ship::MarkDirty` on a live ship record, for the dispatch of the virtual.
pub(crate) fn mark_dirty(v: VehicleRef, vs: &VehicleServices, shared: &Services) {
    let t = Tables::new(vs, shared);
    v.set_colourmap(crate::sprites::PAL_NONE);
    update_viewport(vs, v, true, false);
    update_cache(&t, Ship::of(v));
}

/// `Ship::GetOrderStationLocation`.
pub(crate) fn get_order_station_location(
    vs: &VehicleServices,
    v: Ship,
    station: StationID,
) -> TileIndex {
    if station == v.v.last_station_visited() {
        v.v.set_last_station_visited(StationID::Invalid);
    }

    let runtime = crate::newgrf_airport::runtime();
    let st = Station::get(runtime.shared(), station);
    if crate::vehicle_func::can_vehicle_use_station(v.v, st, runtime) {
        base_station_base::xy(st)
    } else {
        crate::orders::increment_real_order_index(v.v, vs.orders());
        TileIndex::from_base(0)
    }
}

/// `CheckReverseShip`.
fn check_reverse_ship(t: &Tables<'_>, v: Ship, trackdir: Option<&mut Trackdir>) -> bool {
    /* Ask pathfinder for best direction */
    crate::ship_yapf::yapf_ship_check_reverse(t.ss, v, trackdir)
}

/// `CheckShipStayInDepot`: checks whether a ship should stay in the depot. True if the ship
/// should stay in the depot, false if it has to leave.
fn check_ship_stay_in_depot(t: &Tables<'_>, v: Ship) -> bool {
    let world = t.world();
    if !v.is_in_depot() {
        return false;
    }

    /* Check if we should wait here for unbunching. */
    if crate::vehicle::is_waiting_for_unbunching(v.v, || v.is_in_depot()) {
        return true;
    }

    /* We are leaving a depot, but have to go to the exact same one; re-enter */
    if v.v.current_order().is_type(OrderType::OT_GOTO_DEPOT)
        && world.is_ship_depot_tile(v.v.tile())
        && DestinationID::from_base(world.get_depot_index(v.v.tile()).base())
            == v.v.current_order().get_destination()
    {
        crate::vehicle::visits::enter_depot(v.v, t.vs.visits());
        return true;
    }

    /* Don't leave depot if no destination set */
    if v.v.dest_tile() == TileIndex::from_base(0) {
        return true;
    }

    /* Don't leave depot if another vehicle is already entering/leaving */
    /* This helps avoid CPU load if many ships are set to start at the same time */
    if crate::vehicle_func::has_vehicle_on_tile(t.map(), v.v.tile(), |u| {
        u.r#type() == VehicleType::VEH_SHIP && u.cur_speed() != 0
    }) {
        return true;
    }

    native_assert!(world.assertions() => get_vehicle_trackdir(world, v) == Trackdir::TRACKDIR_X_NE
            || get_vehicle_trackdir(world, v) == Trackdir::TRACKDIR_Y_NW);
    v.v.set_direction(diag_dir_to_dir(trackdir_to_exitdir(get_vehicle_trackdir(
        world, v,
    ))));
    if check_reverse_ship(t, v, None) {
        v.v.set_direction(reverse_dir(v.v.direction()));
    }
    crate::witness::hit(crate::witness::SHIP_DEPOT_LEAVE);

    v.set_state(axis_to_track_bits(world.get_ship_depot_axis(v.v.tile())));
    v.set_rotation(v.v.direction());
    v.v.set_hidden(false);
    v.v.set_cur_speed(0);
    update_viewport(t.vs, v.v, true, true);
    set_window_dirty(
        WindowClass::WC_VEHICLE_DEPOT,
        WindowNumber::from(v.v.tile()),
    );

    maintenance::vehicle_service_in_depot(v.v, t.vs);
    crate::orders::leave_unbunching_depot(v.v);
    crate::sound::play_leave_station_sound(t.vs, v.v, false);
    invalidate_window_data(
        WindowClass::WC_VEHICLE_DEPOT,
        WindowNumber::from(v.v.tile()),
        0,
        false,
    );
    set_window_classes_dirty(WindowClass::WC_SHIPS_LIST);

    false
}

/// `ShipAccelerate`: accelerates the ship towards its target speed. Returns the number of
/// steps to move the ship.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ShipAccelerate's uint speed stored to cur_speed, and static_cast<uint8_t>(remainder)"
)]
fn ship_accelerate(t: &Tables<'_>, v: VehicleRef) -> u32 {
    let mut speed: u32;
    speed = (u32::from(v.cur_speed()) + u32::from(v.acceleration()))
        .min(u32::from(v.cached_max_speed()));
    speed = speed.min(u32::from(v.current_order().max_speed()) * 2);

    /* updates statusbar only if speed have changed to save CPU time */
    if speed != u32::from(v.cur_speed()) {
        v.set_cur_speed(speed as u16);
        crate::vehicle_gui::set_start_stop_dirty(v);
    }

    let advance_speed = VehicleRef::get_advance_speed(speed);
    let number_of_steps =
        advance_speed.wrapping_add(u32::from(v.progress())) / v.get_advance_distance();
    let remainder = advance_speed.wrapping_add(u32::from(v.progress())) % v.get_advance_distance();
    native_assert!(t.world().assertions() => u8::try_from(remainder).is_ok());
    v.set_progress(remainder as u8);
    number_of_steps
}

/// `ShipArrivesAt`: ship arrives at a dock. If it is the first time, send out a news item.
fn ship_arrives_at(t: &Tables<'_>, v: VehicleRef, st: *mut BaseStation) {
    let index = base_station_base::index(st);
    /* Check if station was ever visited before */
    if base_station_base::had_vehicle_of_type(st) & StationHadVehicleOfType::HVOT_SHIP
        == StationHadVehicleOfType::HVOT_NONE
    {
        base_station_base::set_had_vehicle_of_type(
            st,
            base_station_base::had_vehicle_of_type(st) | StationHadVehicleOfType::HVOT_SHIP,
        );

        add_vehicle_news_item(
            &get_encoded_string(
                STR_NEWS_FIRST_SHIP_ARRIVAL,
                &[Integer(u64::from(index.base()))],
            ),
            if v.owner() == (t.ss.local_company)() {
                NewsType::ArrivalCompany
            } else {
                NewsType::ArrivalOther
            },
            v.index(),
            index,
        );
        crate::ai::new_event(
            v.owner(),
            &ScriptEvent::station_first_vehicle(index, v.index()),
        );
        crate::game::new_event(&ScriptEvent::station_first_vehicle(index, v.index()));
    }
}

/// `ChooseShipTrack`: runs the pathfinder to choose a track to continue along on `tile`,
/// the tile the ship is about to enter, from the available track choices `tracks`. Returns
/// the track to choose, or `INVALID_TRACK` when to reverse.
fn choose_ship_track(t: &Tables<'_>, v: Ship, tile: TileIndex, tracks: TrackBits) -> Track {
    let mut path_found = true;
    let mut track;

    if v.v.dest_tile() == TileIndex::from_base(0) {
        /* No destination, don't invoke pathfinder. */
        track = track_bits_to_track(v.state());
        if !is_diagonal_track(track) {
            track = track_to_opposite_track(track);
        }
        if !crate::bitmath_func::has_bit(tracks.to_underlying(), track.to_underlying()) {
            track = find_first_track(tracks);
        }
        path_found = false;
    } else {
        /* Attempt to follow cached path. */
        if !v.path_empty() {
            crate::witness::hit(crate::witness::SHIP_PATH_CACHE);
            track = trackdir_to_track(v.path_back());

            if crate::bitmath_func::has_bit(tracks.to_underlying(), track.to_underlying()) {
                v.path_pop_back();
                /* HandlePathfindResult() is not called here because this is not a new pathfinder result. */
                return track;
            }

            /* Cached path is invalid so continue with pathfinder. */
            v.path_clear();
        }

        track = v.with_path(|path| {
            crate::ship_yapf::yapf_ship_choose_track(t.ss, v, tile, &mut path_found, path)
        });
    }

    crate::vehicle::lifecycle::handle_pathfinding_result(v.v, path_found, t.vs);
    track
}

/// `GetAvailShipTracks`: get the available water tracks on `tile`, the tile about to enter,
/// for a ship entering it in direction `dir`.
#[inline]
fn get_avail_ship_tracks(t: &Tables<'_>, tile: TileIndex, dir: DiagDirection) -> TrackBits {
    t.water_track_bits(tile, DiagDirection::INVALID_DIAGDIR) & diagdir_reaches_tracks(dir)
}

/// `ShipSubcoordData`: ship sub-coordinate data for moving into a new tile via a `Diagdir`
/// onto a `Track`.
#[derive(Clone, Copy)]
struct ShipSubcoordData {
    /// New X sub-coordinate on the new tile.
    x_subcoord: u8,
    /// New Y sub-coordinate on the new tile.
    y_subcoord: u8,
    /// New Direction to move in on the new track.
    dir: Direction,
}
const fn subcoord(x_subcoord: u8, y_subcoord: u8, dir: Direction) -> ShipSubcoordData {
    ShipSubcoordData {
        x_subcoord,
        y_subcoord,
        dir,
    }
}
/// Ship sub-coordinate data for moving into a new tile via a `Diagdir` onto a `Track`.
/// Array indexes are `Diagdir`, `Track`.
/// There will always be three possible tracks going into an adjacent tile via a `Diagdir`,
/// so each `Diagdir` sub-array will have three valid and three invalid structures per `Track`.
#[rustfmt::skip]
const SHIP_SUBCOORD: [[ShipSubcoordData; Track::TRACK_END.to_underlying() as usize];
    DiagDirection::DIAGDIR_END.to_underlying() as usize] = {
    use Direction as D;
    [
        /* DIAGDIR_NE */
        [
            subcoord(15,  8, D::DIR_NE),      // TRACK_X
            subcoord( 0,  0, D::INVALID_DIR), // TRACK_Y
            subcoord( 0,  0, D::INVALID_DIR), // TRACK_UPPER
            subcoord(15,  8, D::DIR_E),       // TRACK_LOWER
            subcoord(15,  7, D::DIR_N),       // TRACK_LEFT
            subcoord( 0,  0, D::INVALID_DIR), // TRACK_RIGHT
        ],
        /* DIAGDIR_SE */
        [
            subcoord( 0,  0, D::INVALID_DIR), // TRACK_X
            subcoord( 8,  0, D::DIR_SE),      // TRACK_Y
            subcoord( 7,  0, D::DIR_E),       // TRACK_UPPER
            subcoord( 0,  0, D::INVALID_DIR), // TRACK_LOWER
            subcoord( 8,  0, D::DIR_S),       // TRACK_LEFT
            subcoord( 0,  0, D::INVALID_DIR), // TRACK_RIGHT
        ],
        /* DIAGDIR_SW */
        [
            subcoord( 0,  8, D::DIR_SW),      // TRACK_X
            subcoord( 0,  0, D::INVALID_DIR), // TRACK_Y
            subcoord( 0,  7, D::DIR_W),       // TRACK_UPPER
            subcoord( 0,  0, D::INVALID_DIR), // TRACK_LOWER
            subcoord( 0,  0, D::INVALID_DIR), // TRACK_LEFT
            subcoord( 0,  8, D::DIR_S),       // TRACK_RIGHT
        ],
        /* DIAGDIR_NW */
        [
            subcoord( 0,  0, D::INVALID_DIR), // TRACK_X
            subcoord( 8, 15, D::DIR_NW),      // TRACK_Y
            subcoord( 0,  0, D::INVALID_DIR), // TRACK_UPPER
            subcoord( 8, 15, D::DIR_W),       // TRACK_LOWER
            subcoord( 0,  0, D::INVALID_DIR), // TRACK_LEFT
            subcoord( 7, 15, D::DIR_N),       // TRACK_RIGHT
        ],
    ]
};

/// `ShipTestUpDownOnLock`: test if a ship is in the centre of a lock and should move up or
/// down. Returns 0 if ship is not moving in lock, or -1 to move down, 1 to move up.
#[allow(
    clippy::cast_possible_wrap,
    reason = "ShipTestUpDownOnLock's (int)TILE_HEIGHT"
)]
fn ship_test_up_down_on_lock(t: &Tables<'_>, v: VehicleRef) -> i32 {
    let world = t.world();
    /* Suitable tile? */
    if !world.is_tile_type(v.tile(), TileType::MP_WATER)
        || !world.is_lock(v.tile())
        || world.get_lock_part(v.tile()) != LockPart::Middle
    {
        return 0;
    }

    /* Must be at the centre of the lock */
    if (v.x_pos() & 0xF) != 8 || (v.y_pos() & 0xF) != 8 {
        return 0;
    }

    let diagdir = get_inclined_slope_direction(world.tile_slope(v.tile()));
    native_assert!(world.assertions() => is_valid_diag_direction(diagdir));

    if dir_to_diag_dir(v.direction()) == diagdir {
        /* Move up */
        i32::from(v.z_pos() < world.tile_max_z(v.tile()) * TILE_HEIGHT as i32)
    } else {
        /* Move down */
        -i32::from(v.z_pos() > world.tile_z(v.tile()) * TILE_HEIGHT as i32)
    }
}

/// `ShipMoveUpDownOnLock`: test and move a ship up or down in a lock. Returns true iff the
/// ship is moving up or down in a lock.
fn ship_move_up_down_on_lock(t: &Tables<'_>, v: Ship) -> bool {
    /* Moving up/down through lock */
    let dz = ship_test_up_down_on_lock(t, v.v);
    if dz == 0 {
        return false;
    }
    if dz > 0 {
        crate::witness::hit(crate::witness::SHIP_LOCK_UP);
    } else {
        crate::witness::hit(crate::witness::SHIP_LOCK_DOWN);
    }

    if v.v.cur_speed() != 0 {
        v.v.set_cur_speed(0);
        crate::vehicle_gui::set_start_stop_dirty(v.v);
    }

    if (v.v.tick_counter() & 7) == 0 {
        v.v.set_z_pos(v.v.z_pos().wrapping_add(dz));
        t.update_position(v.v);
        update_viewport(t.vs, v.v, true, true);
    }

    true
}

/// `IsShipDestinationTile`: test if `tile`, a docking tile, is a docking tile for `station`.
/// True iff the docking tile is next to the station.
pub(crate) fn is_ship_destination_tile(
    world: &World<'_>,
    tile: TileIndex,
    station: StationID,
) -> bool {
    native_assert!(world.assertions() => world.is_docking_tile(tile));
    /* Check each tile adjacent to docking tile. */
    for d in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
        let t = tile + world.dimensions.tile_offs_by_diag_dir(d);
        if !world.is_valid_tile(t) {
            continue;
        }
        if world.is_dock_tile(t)
            && world.get_station_index(t) == station
            && world.is_dock_water_part(t)
        {
            return true;
        }
        if world.kind(t) == TileType::MP_INDUSTRY {
            let neutral_station =
                crate::industry::neutral_station(crate::industry::get_by_tile(&world.types, t));
            if !neutral_station.is_null() && base_station_base::index(neutral_station) == station {
                return true;
            }
        }
        if world.kind(t) == TileType::MP_STATION
            && world.is_oil_rig(t)
            && world.get_station_index(t) == station
        {
            return true;
        }
    }
    false
}

/// `ReverseShipIntoTrackdir`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the int16_t rotation_x_pos and rotation_y_pos of the int positions"
)]
fn reverse_ship_into_trackdir(t: &Tables<'_>, v: Ship, trackdir: Trackdir) {
    use Direction as D;
    const TRACKDIR_TO_DIRECTION: [Direction; 16] = [
        D::DIR_NE,
        D::DIR_SE,
        D::DIR_E,
        D::DIR_E,
        D::DIR_S,
        D::DIR_S,
        D::INVALID_DIR,
        D::INVALID_DIR,
        D::DIR_SW,
        D::DIR_NW,
        D::DIR_W,
        D::DIR_W,
        D::DIR_N,
        D::DIR_N,
        D::INVALID_DIR,
        D::INVALID_DIR,
    ];
    crate::witness::hit(crate::witness::SHIP_REVERSE);

    v.v.set_direction(TRACKDIR_TO_DIRECTION[usize::from(trackdir.to_underlying())]);
    native_assert!(t.world().assertions() => v.v.direction() != Direction::INVALID_DIR);
    v.set_state(trackdir_bits_to_track_bits(trackdir_to_trackdir_bits(
        trackdir,
    )));

    /* Remember our current location to avoid movement glitch */
    v.set_rotation_x_pos(v.v.x_pos() as i16);
    v.set_rotation_y_pos(v.v.y_pos() as i16);
    v.v.set_cur_speed(0);
    v.path_clear();

    t.update_position(v.v);
    update_viewport(t.vs, v.v, true, true);
}

/// `ReverseShip`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the int16_t rotation_x_pos and rotation_y_pos of the int positions"
)]
fn reverse_ship(t: &Tables<'_>, v: Ship) {
    crate::witness::hit(crate::witness::SHIP_REVERSE);
    v.v.set_direction(reverse_dir(v.v.direction()));

    /* Remember our current location to avoid movement glitch */
    v.set_rotation_x_pos(v.v.x_pos() as i16);
    v.set_rotation_y_pos(v.v.y_pos() as i16);
    v.v.set_cur_speed(0);
    v.path_clear();

    t.update_position(v.v);
    update_viewport(t.vs, v.v, true, true);
}

/// `Ship::GetCurrentMaxSpeed`.
pub(crate) fn get_current_max_speed(v: VehicleRef) -> i32 {
    i32::from(v.cached_max_speed()).min(i32::from(v.current_order().max_speed()) * 2)
}

/// `ShipController`.
#[allow(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    reason = "the original's one body; the int16_t rotation_x_pos and rotation_y_pos of the int positions"
)]
#[allow(unsafe_code)]
fn ship_controller(t: &Tables<'_>, v: Ship) {
    v.v.set_tick_counter(v.v.tick_counter().wrapping_add(1));
    v.v.set_current_order_time(v.v.current_order_time().wrapping_add(1));

    if maintenance::handle_breakdown(v.v, t.vs) {
        return;
    }

    if v.v.vehstatus().test(VehState::Stopped) {
        return;
    }

    if crate::orders::process_orders(v.v, t.vs.orders()) && check_reverse_ship(t, v, None) {
        return reverse_ship(t, v);
    }

    t.vs.handle_loading(v.v, false);

    if v.v.current_order().is_type(OrderType::OT_LOADING) {
        return;
    }

    if check_ship_stay_in_depot(t, v) {
        return;
    }

    crate::vehicle_effect::show_visual_effect(t.vs, t.ss, v.v, || get_current_max_speed(v.v));

    /* Rotating on spot */
    if v.v.direction() != v.rotation() {
        crate::witness::hit(crate::witness::SHIP_ROTATE);
        if (v.v.tick_counter() & 7) == 0 {
            let diff = dir_difference(v.v.direction(), v.rotation());
            v.set_rotation(change_dir(
                v.rotation(),
                if diff > DirDiff::DIRDIFF_REVERSE {
                    DirDiff::DIRDIFF_45LEFT
                } else {
                    DirDiff::DIRDIFF_45RIGHT
                },
            ));
            /* Invalidate the sprite cache direction to force recalculation of viewport */
            v.v.set_sprite_cache_last_direction(Direction::INVALID_DIR);
            update_viewport(t.vs, v.v, true, true);
        }
        return;
    }

    if ship_move_up_down_on_lock(t, v) {
        return;
    }

    let number_of_steps = ship_accelerate(t, v.v);
    for _ in 0..number_of_steps {
        if ship_move_up_down_on_lock(t, v) {
            return;
        }

        let mut gp = crate::vehicle::get_new_vehicle_pos(v.v, t.map());
        if v.state() != TrackBits::TRACK_BIT_WORMHOLE {
            /* Not on a bridge */
            if gp.old_tile == gp.new_tile {
                /* Staying in tile */
                if v.is_in_depot() {
                    gp.x = v.v.x_pos();
                    gp.y = v.v.y_pos();
                } else {
                    /* Not inside depot */
                    let vets = t.vehicle_enter_tile(v.v, gp.new_tile, gp.x, gp.y);
                    if vets.test(VehicleEnterTileState::CannotEnter) {
                        return reverse_ship(t, v);
                    }

                    /* A leave station order only needs one tick to get processed, so we can
                     * always skip ahead. */
                    if v.v.current_order().is_type(OrderType::OT_LEAVESTATION) {
                        crate::orders::free(v.v);
                        crate::vehicle_gui::set_start_stop_dirty(v.v);
                        /* Test if continuing forward would lead to a dead-end, moving into the dock. */
                        let exitdir = vehicle_exit_dir(v.v.direction(), v.state());
                        let tile = t.map().tile_add_by_diag_dir(v.v.tile(), exitdir);
                        if t.water_track_bits(tile, exitdir) == TrackBits::TRACK_BIT_NONE {
                            return reverse_ship(t, v);
                        }
                    } else if v.v.dest_tile() != TileIndex::from_base(0) {
                        /* We have a target, let's see if we reached it... */
                        if v.v.current_order().is_type(OrderType::OT_GOTO_WAYPOINT)
                            && t.map().distance_manhattan(v.v.dest_tile(), gp.new_tile) <= 3
                        {
                            /* We got within 3 tiles of our target buoy, so let's skip to our
                             * next order */
                            crate::witness::hit(crate::witness::SHIP_BUOY);
                            crate::orders::update_vehicle_timetable(v.v, true);
                            crate::orders::increment_real_order_index(v.v, t.vs.orders());
                            crate::orders::make_dummy(v.v);
                        } else if v.v.current_order().is_type(OrderType::OT_GOTO_DEPOT)
                            && v.v.dest_tile() == gp.new_tile
                        {
                            /* Depot orders really need to reach the tile */
                            if (gp.x & 0xF) == 8 && (gp.y & 0xF) == 8 {
                                crate::witness::hit(crate::witness::SHIP_DEPOT_ENTER);
                                crate::vehicle::visits::enter_depot(v.v, t.vs.visits());
                                return;
                            }
                        } else if v.v.current_order().is_type(OrderType::OT_GOTO_STATION)
                            && t.world().is_docking_tile(gp.new_tile)
                        {
                            /* Process station in the orderlist. */
                            let st = Station::get(
                                t.ss,
                                v.v.current_order().get_destination().to_station_id(),
                            );
                            let index = base_station_base::index(st);
                            // SAFETY: The live station's docking area, read in place.
                            let docking_station =
                                unsafe { *base_station_base::docking_station(st) };
                            if docking_station.contains(gp.new_tile, t.map())
                                && is_ship_destination_tile(t.world(), gp.new_tile, index)
                            {
                                v.v.set_last_station_visited(index);
                                if base_station_base::facilities(st).test(StationFacility::Dock) {
                                    // ugly, ugly workaround for problem with ships able to drop off cargo at wrong stations
                                    crate::witness::hit(crate::witness::SHIP_LOADING);
                                    ship_arrives_at(t, v.v, st);
                                    crate::vehicle::visits::begin_loading(v.v, t.vs.visits());
                                } else {
                                    // leave stations without docks right away
                                    crate::orders::make_leave_station(v.v);
                                    crate::orders::increment_real_order_index(v.v, t.vs.orders());
                                }
                            }
                        }
                    }
                }
            } else {
                /* New tile */
                if !t.world().is_valid_tile(gp.new_tile) {
                    return reverse_ship(t, v);
                }

                let diagdir = t.map().diagdir_between_tiles(gp.old_tile, gp.new_tile);
                native_assert!(t.world().assertions() => diagdir != DiagDirection::INVALID_DIAGDIR);
                let tracks = get_avail_ship_tracks(t, gp.new_tile, diagdir);
                if tracks == TrackBits::TRACK_BIT_NONE {
                    let mut trackdir = Trackdir::INVALID_TRACKDIR;
                    check_reverse_ship(t, v, Some(&mut trackdir));
                    if trackdir == Trackdir::INVALID_TRACKDIR {
                        return reverse_ship(t, v);
                    }
                    return reverse_ship_into_trackdir(t, v, trackdir);
                }

                /* Choose a direction, and continue if we find one */
                let track = choose_ship_track(t, v, gp.new_tile, tracks);
                if track == Track::INVALID_TRACK {
                    return reverse_ship(t, v);
                }

                let b = SHIP_SUBCOORD[usize::from(diagdir.to_underlying())]
                    [usize::from(track.to_underlying())];

                gp.x = (gp.x & !0xF) | i32::from(b.x_subcoord);
                gp.y = (gp.y & !0xF) | i32::from(b.y_subcoord);

                /* Call the landscape function and tell it that the vehicle entered the tile */
                let vets = t.vehicle_enter_tile(v.v, gp.new_tile, gp.x, gp.y);
                if vets.test(VehicleEnterTileState::CannotEnter) {
                    return reverse_ship(t, v);
                }

                if !vets.test(VehicleEnterTileState::EnteredWormhole) {
                    v.v.set_tile(gp.new_tile);
                    v.set_state(track_to_track_bits(track));

                    /* Update ship cache when the water class changes. Aqueducts are always canals. */
                    if get_effective_water_class(t.world(), gp.old_tile)
                        != get_effective_water_class(t.world(), gp.new_tile)
                    {
                        crate::witness::hit(crate::witness::SHIP_WATER_CHANGE);
                        update_cache(t, v);
                    }
                }

                let new_direction = b.dir;
                let diff = dir_difference(new_direction, v.v.direction());
                match diff {
                    DirDiff::DIRDIFF_SAME | DirDiff::DIRDIFF_45RIGHT | DirDiff::DIRDIFF_45LEFT => {
                        /* Continue at speed */
                        v.v.set_direction(new_direction);
                        v.set_rotation(new_direction);
                    }

                    _ => {
                        /* Stop for rotation */
                        v.v.set_cur_speed(0);
                        v.v.set_direction(new_direction);
                        /* Remember our current location to avoid movement glitch */
                        v.set_rotation_x_pos(v.v.x_pos() as i16);
                        v.set_rotation_y_pos(v.v.y_pos() as i16);
                    }
                }
            }
        } else {
            /* On a bridge */
            crate::witness::hit(crate::witness::SHIP_AQUEDUCT);
            if !t
                .world()
                .is_tile_type(gp.new_tile, TileType::MP_TUNNELBRIDGE)
                || !t
                    .vehicle_enter_tile(v.v, gp.new_tile, gp.x, gp.y)
                    .test(VehicleEnterTileState::EnteredWormhole)
            {
                v.v.set_x_pos(gp.x);
                v.v.set_y_pos(gp.y);
                t.update_position(v.v);
                if !v.v.vehstatus().test(VehState::Hidden) {
                    update_place_on_viewport(v.v, true);
                }
                continue;
            }

            /* Ship is back on the bridge head, we need to consume its path
             * cache entry here as we didn't have to choose a ship track. */
            if !v.path_empty() {
                v.path_pop_back();
            }
        }

        /* update image of ship, as well as delta XY */
        v.v.set_x_pos(gp.x);
        v.v.set_y_pos(gp.y);

        t.update_position(v.v);
        update_viewport(t.vs, v.v, true, true);
    }
}

/// `Ship::Tick`.
#[allow(unsafe_code)]
pub(crate) fn tick(t: &Tables<'_>, v: Ship) -> bool {
    let mut storage = MaybeUninit::uninit();
    // SAFETY: The scheduler's `Tick` runs in the game loop, serialized by the game-state
    // mutex; the guard drops when this body returns.
    let _framerate =
        unsafe { PerformanceAccumulator::new(&mut storage, PerformanceElement::PFE_GL_SHIPS) };

    if !v.v.vehstatus().test(VehState::Stopped) {
        v.v.set_running_ticks(v.v.running_ticks().wrapping_add(1));
    }

    ship_controller(t, v);

    true
}

/// `Ship::SetDestTile`.
pub(crate) fn set_dest_tile(v: Ship, tile: TileIndex) {
    if tile == v.v.dest_tile() {
        return;
    }
    v.path_clear();
    v.v.set_dest_tile(tile);
}

/// Arguments of `CmdBuildShip`.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildShip {
    pub tile: TileIndex,
    pub e: *const crate::engine::Lifecycle,
}

/// `CmdBuildShip`: build a ship at the depot `tile`; returns the new ship, or null when
/// only testing.
///
/// # Safety
/// Live native cost and engine; the new shell stays live, and no owner access spans a
/// callback.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "CmdBuildShip's int x and y of TileX and TileY, Random()'s uint16_t random_bits and DetermineCapacity's uint stored to cargo_cap"
)]
#[allow(unsafe_code)]
pub(crate) unsafe fn cmd_build_ship(
    s: &crate::vehicle_transactions::build::Services,
    out: *mut crate::services::CommandCost,
    flags: crate::command_type::DoCommandFlags,
    cmd: CmdBuildShip,
) -> Option<VehicleRef> {
    let CmdBuildShip { tile, e } = cmd;
    let refit = s.refit;
    let base = refit.common.base;
    let mut built = None;
    let tile = World::new(base.shared).get_ship_depot_north_tile(tile);
    if flags.test(DoCommandFlag::Execute) {
        let engine = crate::vehicle::EngineRef::of(e);
        let svi = engine.ship_veh_info();

        let v = Ship::of((refit.common.vehicles.new_vehicle)(VehicleType::VEH_SHIP));
        built = Some(v.v);
        let tables = Tables::new(refit.common.vehicles, base.shared);
        crate::witness::hit(crate::witness::SHIP_BUILD);

        let company = current_company();
        v.v.set_owner(company);
        v.v.set_tile(tile);
        let x = (tables.map().tile_x(tile) * TILE_SIZE + TILE_SIZE / 2) as i32;
        let y = (tables.map().tile_y(tile) * TILE_SIZE + TILE_SIZE / 2) as i32;
        v.v.set_x_pos(x);
        v.v.set_y_pos(y);
        v.v.set_z_pos(crate::movement::get_slope_pixel_z(base.shared, x, y, false));

        v.v.set_direction(diag_dir_to_dir(
            tables.world().get_ship_depot_direction(tile),
        ));

        /* UpdateDeltaXY() requires rotation to be initialised as well. */
        v.set_rotation(v.v.direction());
        update_delta_xy(v.v);

        v.v.set_vehstatus(
            VehStates::from_element(VehState::Hidden)
                .with(VehStates::from_element(VehState::Stopped))
                .with(VehStates::from_element(VehState::DefaultPalette)),
        );

        v.v.set_spritenum(svi.image_index());
        v.v.set_cargo_type(engine.get_default_cargo_type());
        native_assert!(is_valid_cargo_type(v.v.cargo_type()));
        v.v.set_cargo_cap(svi.capacity());
        v.v.set_refit_cap(0);

        v.v.set_last_station_visited(StationID::Invalid);
        v.v.set_last_loading_station(StationID::Invalid);
        v.v.set_engine_type(engine.index());

        v.v.set_reliability(engine.reliability());
        v.v.set_reliability_spd_dec(engine.reliability_spd_dec());
        v.v.set_max_age(crate::engine_capabilities::get_life_length_in_days(engine));

        v.set_state(TrackBits::TRACK_BIT_DEPOT);

        let identity = tables.company().identity;
        let defaults = crate::company::CompanyRef::get(identity, company).vehicle_defaults();
        v.v.set_service_interval(read_field!(defaults, servint_ships));
        v.v.set_date_of_last_service(crate::timer_game_common::economy_date());
        v.v.set_date_of_last_service_newgrf(crate::timer_game_common::calendar_date());
        v.v.set_build_year(crate::timer_game_common::calendar_year());
        v.v.set_sprite_seq(crate::sprites::SPR_IMG_QUERY);
        v.v.set_random_bits(random_func::random() as u16);

        v.v.set_acceleration(svi.acceleration());
        update_cache(&tables, v);

        if engine
            .flags()
            .test(crate::engine_type::EngineFlag::ExclusivePreview)
        {
            v.v.set_vehicle_flag(crate::base_consist::VehicleFlag::BuiltAsPrototype, true);
        }
        v.v.set_service_interval_is_percent(base.interval_is_percent(company));

        crate::newgrf_vehicle::invalidate_newgrf_cache_of_chain(v.v);

        v.v.set_cargo_cap(crate::engine_capabilities::determine_capacity(
            refit.capabilities,
            engine,
            Some(v.v),
            None,
        ) as u16);

        crate::newgrf_vehicle::invalidate_newgrf_cache_of_chain(v.v);

        tables.update_position(v.v);
    }

    (base.cost.zero)(out);
    built
}

/// `Ship::FindClosestDepot` on a live ship record, for the Rust dispatch of the virtual.
pub(crate) fn find_closest_depot_of(
    v: VehicleRef,
    vs: &VehicleServices,
    shared: &Services,
) -> ClosestDepot {
    let t = Tables::new(vs, shared);
    find_closest_depot(&t, Ship::of(v))
}
/// `Ship::FindClosestDepot`.
pub(crate) fn find_closest_depot(t: &Tables<'_>, v: Ship) -> ClosestDepot {
    let Some(depot) = find_closest_ship_depot(t, v.v, MAX_SHIP_DEPOT_SEARCH_DISTANCE) else {
        return ClosestDepot::default();
    };

    ClosestDepot::new(
        depot.xy(),
        DestinationID::from_base(depot.index().base()),
        false,
    )
}

// The C++ shell's entries. SAFETY for each: the caller holds the game-state mutex and passes
// a live ship record and the immutable process-lifetime tables.

/// `_ship_sprites`.
const SHIP_SPRITES: [u16; 4] = [0x0E5D, 0x0E55, 0x0E65, 0x0E6D];

/// `IsValidImageIndex<VEH_SHIP>`.
pub(crate) fn is_valid_image_index(image_index: u8) -> bool {
    usize::from(image_index) < SHIP_SPRITES.len()
}

/// `GetShipIcon`: the sprites of the engine `engine` facing west, in the visualisation context
/// `image_type`.
fn get_ship_icon(
    s: &crate::newgrf_vehicle::Services,
    engine: EngineID,
    image_type: EngineImageType,
    result: &mut VehicleSpriteSeq,
) {
    let e = crate::engine_capabilities::get(s.capabilities, engine);
    let mut spritenum = e.ship_veh_info().image_index();

    if is_custom_vehicle_sprite_num(spritenum) {
        get_custom_vehicle_icon(s, engine, Direction::DIR_W, image_type, result);
        if result.is_valid() {
            return;
        }

        spritenum = e.original_image_index();
    }

    native_assert!(is_valid_image_index(spritenum));
    result.set(
        SpriteID::from(Direction::DIR_W.to_underlying())
            + SpriteID::from(SHIP_SPRITES[usize::from(spritenum)]),
    );
}

/// `Ship::GetImage`: get the sprite to display the ship. `direction` is the direction of view,
/// but for the map, where the ship's rotation is shown, and `image_type` the visualisation
/// context.
pub(crate) fn get_image(
    s: &crate::newgrf_vehicle::Services,
    v: VehicleRef,
    mut direction: Direction,
    image_type: EngineImageType,
    result: &mut VehicleSpriteSeq,
) {
    let mut spritenum = v.spritenum();

    if image_type == EngineImageType::EIT_ON_MAP {
        direction = Ship::of(v).rotation();
    }

    if is_custom_vehicle_sprite_num(spritenum) {
        get_custom_vehicle_sprite(s, v, direction, image_type, result);
        if result.is_valid() {
            return;
        }

        spritenum = v.get_engine(s.capabilities).original_image_index();
    }

    native_assert!(is_valid_image_index(spritenum));
    result.set(
        SpriteID::from(SHIP_SPRITES[usize::from(spritenum)])
            + SpriteID::from(direction.to_underlying()),
    );
}

/// `DrawShipEngine`: draw a ship engine.
pub(crate) fn draw_ship_engine(s: &crate::newgrf_vehicle::Services, picture: &EnginePicture) {
    let mut seq = VehicleSpriteSeq::EMPTY;
    get_ship_icon(s, picture.engine, picture.image_type, &mut seq);
    picture.draw_within(&seq, picture.y);
}

/// `GetShipSpriteSize`: get the size of the sprite of a ship sprite heading west (used for lists).
pub(crate) fn get_ship_sprite_size(
    s: &crate::newgrf_vehicle::Services,
    engine: EngineID,
    image_type: EngineImageType,
) -> EngineSpriteSize {
    let mut seq = VehicleSpriteSeq::EMPTY;
    get_ship_icon(s, engine, image_type, &mut seq);
    EngineSpriteSize::of(seq.get_bounds())
}

/// `Ship::UpdateDeltaXY`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's stores of an int difference to the int8_t members of a SpriteBounds"
)]
pub(crate) fn update_delta_xy(v: VehicleRef) {
    static SHIP_BOUNDS: [SpriteBounds; 8] = [
        SpriteBounds::new([-3, -3, 0], [6, 6, 6]),   // N
        SpriteBounds::new([-16, -3, 0], [32, 6, 6]), // NE
        SpriteBounds::new([-3, -3, 0], [6, 6, 6]),   // E
        SpriteBounds::new([-3, -16, 0], [6, 32, 6]), // SE
        SpriteBounds::new([-3, -3, 0], [6, 6, 6]),   // S
        SpriteBounds::new([-16, -3, 0], [32, 6, 6]), // SW
        SpriteBounds::new([-3, -3, 0], [6, 6, 6]),   // W
        SpriteBounds::new([-3, -16, 0], [6, 32, 6]), // NW
    ];

    let ship = Ship::of(v);
    let mut bounds = SHIP_BOUNDS[usize::from(ship.rotation().to_underlying())];

    if v.direction() != ship.rotation() {
        /* If we are rotating, then it is possible the ship was moved to its next position. In that
         * case, because we are still showing the old direction, the ship will appear to glitch sideways
         * slightly. We can work around this by applying an additional offset to make the ship appear
         * where it was before it moved. */
        let moved_x = v.x_pos().wrapping_sub(ship.rotation_x_pos().into());
        let moved_y = v.y_pos().wrapping_sub(ship.rotation_y_pos().into());
        bounds.origin.x = i32::from(bounds.origin.x).wrapping_sub(moved_x) as i8;
        bounds.origin.y = i32::from(bounds.origin.y).wrapping_sub(moved_y) as i8;
    }
    v.set_bounds(bounds);
}

/// `Ship::GetRunningCost`: the ship's yearly running cost.
#[expect(
    clippy::cast_sign_loss,
    reason = "`GetVehicleProperty`'s `int` result stored in `uint cost_factor`"
)]
pub(crate) fn get_running_cost(vs: &VehicleServices, v: VehicleRef) -> i64 {
    let r = vs.newgrf();
    let e = v.get_engine(vs);
    let cost_factor = get_vehicle_property(
        r,
        v,
        PropertyID::PROP_SHIP_RUNNING_COST_FACTOR,
        i32::from(e.ship_veh_info().running_cost()),
        false,
    ) as u32;
    crate::economy_func::get_price(
        r.shared,
        crate::economy_type::Price::PR_RUNNING_SHIP,
        cost_factor,
        e.get_grf(r.shared),
        0,
    )
}

/// `Ship::SetDestTile`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_ship_destination(v: VehicleRef, tile: u32) {
    set_dest_tile(Ship::of(v), TileIndex::from_base(tile));
}

#[cfg(test)]
mod tests;
