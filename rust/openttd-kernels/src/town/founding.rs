/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Complete town founding, placement and generation; owners are never borrowed
//! across native callbacks. Cancellation returns to its native exception frame.
use super::record::get_cached_name;
use super::{
    Engine, Leaves, TOWN_GROWTH_DESERT, TOWN_GROWTH_WINTER, TOWN_POOL, Town, TownFlags, names,
    town_ticks_to_game_ticks, update_town_radius,
};
use crate::cargotype::TownAcceptanceEffect;
use crate::clear_map::ClearGround;
use crate::command::PostedCommand;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::price;
use crate::company_func::{current_company, set_current_company};
use crate::company_type::{CompanyID, CompanyMask, MAX_COMPANIES};
use crate::economy_type::{ExpensesType, Price};
use crate::endian_buffer::command_args;
use crate::landscape_type::LandscapeType;
use crate::openttd::GameMode;
use crate::overflowsafe_type::mul_i64;
use crate::services::Cost;
use crate::services::{ByteSpan, CommandCost, CommandCostServices, Services};
use crate::settings_type::settings_game;
use crate::settings_type::settings_newgame;
use crate::tile_type::{TileIndex, TileType};
use crate::timer_game_tick::TOWN_GROWTH_TICKS;
use crate::town_type::{MAX_LENGTH_TOWN_NAME_CHARS, RATING_INITIAL, TownExpandMode, TownID};
use crate::tree_map::TreeGround;
use crate::witness as w;
use std::cell::OnceCell;
use std::ffi::c_void;

macro_rules! observed {
    ($call:expr) => {
        crate::witness::counted!(TOWN_SERVICES, TOWN_BYTES, $call)
    };
}
pub(super) use observed;

use crate::error::{WarningLevel, show_error_message};
use crate::news_func::add_tile_news_item;
use crate::news_type::NewsType;
use crate::random_func;
use crate::script_event_types::ScriptEvent;
use crate::services_assert::native_assert;
use crate::station_type::StationID;
use crate::strings_func::{get_encoded_string, get_string};
use crate::strings_type::EncodedString;
use crate::strings_type::StringParameterData::{self, Integer};
use crate::table::strings::{
    STR_COMPANY_NAME, STR_ERROR_COULD_NOT_CREATE_TOWN, STR_ERROR_NAME_MUST_BE_UNIQUE,
    STR_ERROR_NO_SPACE_FOR_TOWN, STR_ERROR_SITE_UNSUITABLE, STR_ERROR_TOO_CLOSE_TO_ANOTHER_TOWN,
    STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP_SUB, STR_ERROR_TOO_MANY_TOWNS, STR_NEWS_NEW_TOWN,
    STR_NEWS_NEW_TOWN_UNSPONSORED,
};
pub use crate::tile_type::TileIndex as Tile;
use crate::town::TownDirectoryInvalidateWindowData;
pub use crate::town_type::{TownFounding, TownLayout, TownSize};
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};
#[repr(C)]
pub struct Frame {
    _private: [u8; 0],
}
crate::abi::service_table! {
    fn abi_service_table;
    /// The tables and native operations that founding a town uses.
    "OpenTTDTownFoundingServices" ["town_founding"] => pub struct FoundingServices {
        /// The command table.
        pub command: *const crate::services::CommandServices,
        /// The town command table, which names this one: a getter, for the deletion of a town
        /// that does not grow.
        pub commands: extern "C" fn() -> *const super::commands::CommandServices,
        /// The command cost table.
        pub cost: *const CommandCostServices,
        /// `InvalidateWindowData(WC_TOWN_DIRECTORY, 0, TDIWD_FORCE_REBUILD)`.
        pub directory_rebuild: extern "C" fn(),
        /// The town table.
        pub growth: *const Leaves,
        /// `IncreaseGeneratingWorldProgress(GWP_TOWN)`; false when it cancels.
        pub increase_progress: extern "C" fn(*mut c_void) -> bool,
        /// `SetGeneratingWorldProgress(GWP_TOWN, total)`; false when it cancels.
        pub set_progress: extern "C" fn(*mut c_void, u32) -> bool,
        /// The shared table.
        pub shared: *const Services,
        /// `UpdateAllStationVirtCoords()`.
        pub update_station_coords: extern "C" fn(),
    }
}
/// Arguments of `town_cmd.cpp::DoCreateTown` after the town itself.
#[derive(Clone, Copy)]
struct DoCreateTown {
    /// Where to put it.
    tile: TileIndex,
    /// The town name.
    townnameparts: u32,
    /// The preset size of the town.
    size: TownSize,
    /// Should we create a city?
    city: bool,
    /// The (road) layout of the town.
    layout: TownLayout,
    /// Whether the town was placed manually.
    manual: bool,
}
struct Founding<'a> {
    road: *const crate::road_cmd::CommandContext,
    s: &'a FoundingServices,
    shared: &'a Services,
    leaves: &'a Leaves,
    cost: &'a CommandCostServices,
    map: OnceCell<crate::map_func::Map>,
}
impl<'a> Founding<'a> {
    unsafe fn new(s: &'a FoundingServices) -> Self {
        // SAFETY: Native immutable tables remain live throughout this invocation.
        let (shared, leaves, cost) = unsafe { (&*s.shared, &*s.growth, &*s.cost) };
        Self {
            road: std::ptr::null(),
            s,
            shared,
            leaves,
            cost,
            map: OnceCell::new(),
        }
    }
    fn map(&self) -> crate::map_func::Map {
        *self.map.get_or_init(|| self.shared.map())
    }
    fn engine(&self, town: *mut Town) -> Engine<'a> {
        let map = OnceCell::new();
        let _ = map.set(self.map());
        Engine {
            road: self.road,
            build_road: super::build_road,
            leaves: self.leaves,
            services: self.shared,
            map,
            world: OnceCell::new(),
            owner: town,
        }
    }
    /// The spiral over `tile`, on the entry's map view `world`.
    fn spiral(
        &self,
        world: &crate::map_func::World<'_>,
        tile: TileIndex,
        diameter: u32,
    ) -> crate::spiral::SpiralState {
        crate::spiral::square(
            self.map().tile_x(tile),
            self.map().tile_y(tile),
            diameter,
            self.map().size_x(),
            world.size_y(),
        )
    }
    /// Towns must all share a grid so their road networks mesh when they interpenetrate.
    /// Tell whether the tile is properly aligned (`town_cmd.cpp::IsTileAlignedToGrid`).
    fn is_tile_aligned_to_grid(&self, tile: TileIndex, layout: TownLayout) -> bool {
        let x = self.map().tile_x(tile);
        let y = self.map().tile_y(tile);
        match layout {
            TownLayout::TL_2X2_GRID => x.is_multiple_of(3) && y.is_multiple_of(3),
            TownLayout::TL_3X3_GRID => x.is_multiple_of(4) && y.is_multiple_of(4),
            _ => true,
        }
    }
    /// Towns must all share a grid so their road networks mesh when they interpenetrate.
    /// Return the tile aligned to the layout's grid (`town_cmd.cpp::AlignTileToGrid`).
    fn align_tile_to_grid(&self, tile: TileIndex, layout: TownLayout) -> TileIndex {
        let x = self.map().tile_x(tile);
        let y = self.map().tile_y(tile);
        match layout {
            TownLayout::TL_2X2_GRID => self.map().tile_xy(x - x % 3, y - y % 3),
            TownLayout::TL_3X3_GRID => self.map().tile_xy(x & !3, y & !3),
            _ => tile,
        }
    }
    /// Check whether a town can be placed on the tile (`town_cmd.cpp::TownCanBePlacedHere`).
    /// `check_surrounding` also requires surrounding tiles to be free.
    /// Return no error if allowed, otherwise the native placement error.
    fn town_can_be_placed_here(
        &self,
        tile: TileIndex,
        check_surrounding: bool,
    ) -> Option<crate::strings_type::StringID> {
        let world = crate::map_func::World::new(self.shared);
        w::hit(w::TOWN_PLACEMENT);
        // Check if too close to the edge of map.
        if self.map().distance_from_edge(tile, world.size_y()) < 12 {
            return Some(STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP_SUB);
        }
        // Check distance to all other towns.
        if observed!(super::spatial::is_close_to_town(self.shared, tile, 20)) {
            return Some(STR_ERROR_TOO_CLOSE_TO_ANOTHER_TOWN);
        }
        // Can only build on clear flat areas, possibly with trees.
        let tile_type = world.kind(tile);
        if (tile_type != TileType::MP_CLEAR && tile_type != TileType::MP_TREES)
            || !observed!(world.tile_flat(tile))
        {
            return Some(STR_ERROR_SITE_UNSUITABLE);
        }
        // We might want to make sure the town has enough room.
        if check_surrounding {
            const SEARCH_DIAMETER: u32 = 5; // Center tile of town + 2 tile radius.
            // Half of the tiles in the search must be valid for the town to build upon.
            const VALID_TILE_GOAL: u32 = (SEARCH_DIAMETER * SEARCH_DIAMETER) / 2;
            let mut counter = 0;
            let town_height = world.tile_z(tile);
            let mut spiral = self.spiral(&world, tile, SEARCH_DIAMETER);
            while !spiral.is_end() {
                if counter == VALID_TILE_GOAL {
                    break;
                }
                let at = self.map().tile_xy(spiral.x, spiral.y);
                let valid = match world.kind(at) {
                    // Don't allow rough tiles, as they are likely wetlands.
                    TileType::MP_CLEAR => {
                        world.asserted(move |m| crate::clear_map::get_clear_ground(m, at))
                            != ClearGround::CLEAR_ROUGH
                    }
                    // Don't allow rough trees, as they are likely wetlands.
                    TileType::MP_TREES => {
                        world.asserted(move |m| crate::tree_map::get_tree_ground(m, at))
                            != TreeGround::TREE_GROUND_ROUGH
                    }
                    _ => false,
                };
                if valid
                    && world.tile_max_z(at) <= town_height.wrapping_add(1)
                    && world.tile_z(at) >= town_height.wrapping_sub(1)
                {
                    counter += 1;
                }
                spiral = spiral.advance(self.map().size_x(), world.size_y());
            }
            if counter < VALID_TILE_GOAL {
                return Some(STR_ERROR_SITE_UNSUITABLE);
            }
        }
        None
    }
    /// Find a good coastal town spot from a presumed water tile.
    /// Avoid building too close to the edge, which inhibits city growth, with a
    /// search within a search within a search. O(n*m^2), where n is how far to
    /// search for land and m is how far inland to look for a flat spot.
    /// `town_cmd.cpp::FindNearestGoodCoastalTownSpot`.
    fn find_nearest_good_coastal_town_spot(
        &self,
        tile: TileIndex,
        layout: TownLayout,
    ) -> TileIndex {
        let world = crate::map_func::World::new(self.shared);
        w::hit(w::TOWN_COAST);
        let mut coast = self.spiral(&world, tile, 40);
        while !coast.is_end() {
            let at = self.map().tile_xy(coast.x, coast.y);
            // Find nearest land tile.
            if world.is_tile_type(at, TileType::MP_CLEAR) {
                let mut furthest = TileIndex::INVALID_TILE;
                let mut max_dist = 0;
                let mut test = self.spiral(&world, at, 10);
                while !test.is_end() {
                    let tile = self.map().tile_xy(test.x, test.y);
                    if world.is_tile_type(tile, TileType::MP_CLEAR)
                        && observed!(world.tile_flat(tile))
                        && self.is_tile_aligned_to_grid(tile, layout)
                        && self.town_can_be_placed_here(tile, true).is_none()
                    {
                        let dist = observed!(world.get_closest_water_distance(tile, true));
                        if dist > max_dist {
                            furthest = tile;
                            max_dist = dist;
                        }
                    }
                    test = test.advance(self.map().size_x(), world.size_y());
                }
                return furthest;
            }
            coast = coast.advance(self.map().size_x(), world.size_y());
        }
        // If we get here just give up.
        TileIndex::INVALID_TILE
    }
    /// Actually create a town (`town_cmd.cpp::DoCreateTown`); `town` is the town.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the int remainder of t->index % TOWN_GROWTH_TICKS is stored into grow_counter"
    )]
    unsafe fn do_create_town(&self, town: *mut Town, args: &DoCreateTown) {
        w::hit(w::TOWN_GENERATED);
        if args.manual {
            w::hit(w::TOWN_MANUAL);
        }
        if args.layout == TownLayout::TL_2X2_GRID || args.layout == TownLayout::TL_3X3_GRID {
            w::hit(w::TOWN_GRID);
        }
        let previous = super::generating_exchange(true);
        // SAFETY: Immediate canonical field writes; no borrow spans callbacks.
        unsafe {
            (*town).xy = args.tile;
            (*town).cache.num_houses = 0;
            (*town).time_until_rebuild = 10;
            update_town_radius(town);
            (*town).flags = TownFlags::EMPTY;
            (*town).cache.population = 0;
        }
        // SAFETY: Fresh canonical owner; no count view exists yet.
        unsafe {
            super::resolver::initialize_building_counts(town, crate::house::house_specs().len());
        };
        // Spread growth across ticks so even if there are many
        // similar towns they're unlikely to grow all in one tick.
        // SAFETY: The town just allocated; field writes, with no callback between.
        unsafe {
            (*town).grow_counter =
                (i32::from(super::index(town).base()) % TOWN_GROWTH_TICKS) as u16;
            (*town).growth_rate = town_ticks_to_game_ticks(250);
        }
        // `Town::new` initialized `show_zone` to false.
        super::spatial::insert(self.shared, super::index(town));
        // Set the default cargo requirement for town growth.
        match settings_game().game_creation.landscape.get() {
            LandscapeType::Arctic => {
                if crate::cargo_registry::find_first_cargo_with_town_acceptance_effect(
                    TownAcceptanceEffect::TAE_FOOD,
                )
                .is_some()
                {
                    // SAFETY: The town just allocated; field writes, with no callback between.
                    unsafe {
                        (*town).goal[usize::from(TownAcceptanceEffect::TAE_FOOD.to_underlying())] =
                            TOWN_GROWTH_WINTER;
                    }
                }
            }
            LandscapeType::Tropic => {
                if crate::cargo_registry::find_first_cargo_with_town_acceptance_effect(
                    TownAcceptanceEffect::TAE_FOOD,
                )
                .is_some()
                {
                    // SAFETY: The town just allocated; field writes, with no callback between.
                    unsafe {
                        (*town).goal[usize::from(TownAcceptanceEffect::TAE_FOOD.to_underlying())] =
                            TOWN_GROWTH_DESERT;
                    }
                }
                if crate::cargo_registry::find_first_cargo_with_town_acceptance_effect(
                    TownAcceptanceEffect::TAE_WATER,
                )
                .is_some()
                {
                    // SAFETY: The town just allocated; field writes, with no callback between.
                    unsafe {
                        (*town).goal
                            [usize::from(TownAcceptanceEffect::TAE_WATER.to_underlying())] =
                            TOWN_GROWTH_DESERT;
                    }
                }
            }
            _ => {}
        }
        // SAFETY: The town just allocated; field writes, with no callback between.
        unsafe {
            (*town).fund_buildings_months = 0;
            (*town).ratings = [RATING_INITIAL as i16; MAX_COMPANIES as usize];
            (*town).have_ratings = CompanyMask::EMPTY;
            (*town).exclusivity = CompanyID::Invalid;
            (*town).exclusive_counter = 0;
            (*town).statues = CompanyMask::EMPTY;
        }
        // SAFETY: The game-state mutex serializes the `NewGRF` town-name list.
        let parameters = unsafe {
            crate::townname_type::TownNameParams::new(settings_game().game_creation.town_name.get())
        };
        // SAFETY: The town just allocated; field writes, with no callback between.
        unsafe {
            (*town).townnamegrfid = parameters.grfid;
            (*town).townnametype = parameters.r#type;
            (*town).townnameparts = args.townnameparts;
            initialize_layout(town, args.layout, self.map());
            (*town).larger_town = args.city;
        }
        let mut x = i32::from(args.size.to_underlying())
            .wrapping_mul(16)
            .wrapping_add(3);
        if args.size == TownSize::TSZ_RANDOM {
            x = (random_func::random() & 15).wrapping_add(8) as i32;
        }
        // Don't create huge cities when founding town in-game.
        if args.city && (!args.manual || crate::session::game_mode() == GameMode::GM_EDITOR) {
            x = x.wrapping_mul(i32::from(settings_game().economy.initial_city_size.get()));
        }
        let engine = self.engine(town);
        engine.set_num_houses(engine.num_houses().wrapping_add(x as u32));
        // SAFETY: The live town under construction; no reference to it is held.
        unsafe {
            update_town_radius(town);
        }
        let mut i = x.wrapping_mul(4);
        loop {
            w::hit(w::TOWN_GROWTH);
            engine.grow_town(
                super::index(town),
                TownExpandMode::Buildings | TownExpandMode::Roads,
            );
            i = i.wrapping_sub(1);
            if i == 0 {
                break;
            }
        }
        // SAFETY: The table's contract: an immutable process-lifetime table.
        observed!((unsafe { &*self.s.growth }.update_virt)(town));
        observed!((self.s.directory_rebuild)());
        engine.set_num_houses(engine.num_houses().wrapping_sub(x as u32));
        // SAFETY: The live town under construction; no reference to it is held.
        unsafe {
            update_town_radius(town);
        }
        engine.update_town_growth_rate(super::index(town));
        super::policy::update_town_max_pass(town);
        // SAFETY: The shared table's getter returns the process-lifetime station command table.
        unsafe {
            crate::station_cmd::update_airports_noise((self.shared.station_commands)());
        }
        super::generating_exchange(previous);
    }
    /// `Command<CMD_DELETE_TOWN>::Do(DoCommandFlag::Execute, t->index)`, which has to succeed.
    #[expect(
        unsafe_code,
        reason = "the process-lifetime tables and the call-local result"
    )]
    fn delete_random_town(&self, town_id: TownID, world: &crate::map_func::World<'_>) {
        // SAFETY: The tables live for the process; `with_cost` constructs and destroys the
        // native result around the synchronous command.
        unsafe {
            let commands = &*(self.s.commands)();
            crate::command::with_cost(self.cost, |rc| {
                crate::command::command_do(
                    &*self.s.command,
                    rc,
                    TileIndex::from_base(0),
                    DoCommandFlags::from_element(DoCommandFlag::Execute),
                    |flags| {
                        super::commands::cmd_delete_town(
                            commands,
                            rc.0,
                            flags,
                            super::commands::CmdDeleteTown { town_id },
                        );
                    },
                );
                native_assert!(world.assertions() => rc.succeeded());
            });
        }
    }
    /// Create a random town somewhere in the world (`town_cmd.cpp::CreateRandomTown`).
    unsafe fn create_random_town(
        &self,
        mut attempts: u32,
        townnameparts: u32,
        size: TownSize,
        city: bool,
        layout: TownLayout,
    ) -> Option<*mut Town> {
        let world = crate::map_func::World::new(self.shared);
        // These are the preconditions for CMD_DELETE_TOWN
        native_assert!(
            world.assertions() => crate::session::game_mode() == GameMode::GM_EDITOR
                || crate::genworld::generating()
        );
        if !TOWN_POOL.can_allocate(1) {
            return None;
        }
        loop {
            // Generate a tile index not too close from the edge
            let random = random_func::random();
            let mut tile = self
                .align_tile_to_grid(self.map().random_tile_seed(world.size_y(), random), layout);
            // If we tried to place the town on water, find a suitable land tile nearby.
            // Otherwise, evaluate the land tile.
            let valid = if world.is_tile_type(tile, TileType::MP_WATER) {
                tile = self.find_nearest_good_coastal_town_spot(tile, layout);
                tile != TileIndex::INVALID_TILE
            } else {
                self.town_can_be_placed_here(tile, true).is_none()
            };
            if valid {
                // Allocate a town struct
                let town = TOWN_POOL.allocate(self.shared, |index| Town::new(index, tile));
                unsafe {
                    self.do_create_town(
                        town,
                        &DoCreateTown {
                            tile,
                            townnameparts,
                            size,
                            city,
                            layout,
                            manual: false,
                        },
                    );
                }
                // if the population is still 0 at the point, then the
                // placement is so bad it couldn't grow at all
                // SAFETY: The live town created above; one field-sized read.
                if unsafe { super::population(town) } > 0 {
                    return Some(town);
                }
                w::hit(w::TOWN_ZERO_GROWTH);
                let cur_company = current_company();
                set_current_company(CompanyID::OWNER_TOWN);
                self.delete_random_town(super::index(town), &world);
                set_current_company(cur_company);
                // We already know that we can allocate a single town when
                // entering this function. However, we create and delete
                // a town which "resets" the allocation checks. As such we
                // need to check again when assertions are enabled.
                native_assert!(world.assertions() => TOWN_POOL.can_allocate(1));
            }
            w::hit(w::TOWN_RETRY);
            attempts = attempts.wrapping_sub(1);
            if attempts == 0 {
                break;
            }
        }
        None
    }
    /// Calculate the map-size-scaled town density, or return the custom newgame count.
    fn get_default_towns_for_map_size(&self) -> u32 {
        const NUM_INITIAL_TOWNS: [u32; 4] = [5, 11, 23, 46]; // Very low, low, normal, high.
        let number_towns = observed!(settings_game().difficulty.number_towns.get());
        if u32::from(number_towns) == super::CUSTOM_TOWN_NUMBER_DIFFICULTY {
            return u32::from(settings_newgame().game_creation.custom_town_number.get());
        }
        // SAFETY: The setting's domain is the array's; the original indexes it unchecked.
        let value = unsafe { *NUM_INITIAL_TOWNS.get_unchecked(usize::from(number_towns)) };
        let size_y = crate::map_func::World::new(self.shared).size_y();
        observed!(self.map().scale_by_size(size_y, value))
    }
    unsafe fn generate_town_name(
        &self,
        scratch: *mut crate::townname_type::TownNames,
        result: *mut u32,
    ) -> bool {
        // SAFETY: The game-state mutex serializes the `NewGRF` town-name list.
        let parameters = unsafe {
            crate::townname_type::TownNameParams::new(settings_game().game_creation.town_name.get())
        };
        // SAFETY: The caller's contract; the live scratch and result.
        unsafe {
            names::generate_town_name(
                self.shared,
                crate::random_func::random_stream(),
                result,
                &raw const parameters,
                scratch,
            )
        }
    }
}
/// Assign the town layout (`town_cmd.cpp::Town::InitializeLayout`).
/// `layout` is the desired layout. If `TL_RANDOM`, pick one based on `TileHash`.
unsafe fn initialize_layout(state: *mut Town, layout: TownLayout, map: crate::map_func::Map) {
    let result = if layout == TownLayout::TL_RANDOM {
        let xy = unsafe { super::position(state) };
        let hash = crate::tile_map::tile_hash(map.tile_x(xy), map.tile_y(xy));
        TownLayout::from_underlying(
            (hash % u32::from(TownLayout::NUM_TLS.to_underlying() - 1)) as u8,
        )
    } else {
        layout
    };
    // SAFETY: The caller's live town; one field write.
    unsafe {
        (*state).layout = result;
    }
}
/// `town_cmd.cpp::GetDefaultTownsForMapSize`.
/// # Safety
/// The immutable native tables and their pointed-to services remain live for this synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_default_number(s: *const FoundingServices) -> u32 {
    unsafe { Founding::new(&*s) }.get_default_towns_for_map_size()
}
/// Found a town (`town_cmd.cpp::CmdFoundTown`), and return its ID.
/// # Safety
/// `extra_money` is initialized.
/// Tables, native stack frames, command cost and input bytes remain live for this call. Owners are supplied by the pool and no borrow crosses a callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_found(
    s: *const FoundingServices,
    road: *const crate::road_cmd::CommandContext,
    extra_money: &mut i64,
    result: *mut CommandCost,
    tile: Tile,
    size: TownSize,
    city: bool,
    layout: TownLayout,
    random_location: bool,
    townnameparts: u32,
    text: ByteSpan,
    flags: u16,
) -> TownID {
    let context = FoundTownContext { s, road };
    let cmd = CmdFoundTown {
        tile,
        size,
        city,
        layout,
        random_location,
        townnameparts,
        text,
    };
    let (money, town) =
        unsafe { cmd_found_town(context, result, DoCommandFlags::from_base(flags), cmd) };
    *extra_money = money;
    town
}
/// The tables and the road context of one `CmdFoundTown` invocation.
#[derive(Clone, Copy)]
pub(crate) struct FoundTownContext {
    pub s: *const FoundingServices,
    pub road: *const crate::road_cmd::CommandContext,
}
/// Gameplay arguments of `town_cmd.cpp::CmdFoundTown`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdFoundTown<T = ByteSpan> {
    pub tile: TileIndex,
    pub size: TownSize,
    pub city: bool,
    pub layout: TownLayout,
    pub random_location: bool,
    pub townnameparts: u32,
    pub text: T,
}
command_args!(CMD_FOUND_TOWN: for<'a> CmdFoundTown<&'a [u8]> {
    tile, size, city, layout, random_location, townnameparts, text,
} -> (i64, TownID));

impl PostedCommand for CmdFoundTown<&[u8]> {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let cmd = CmdFoundTown {
            tile: self.tile,
            size: self.size,
            city: self.city,
            layout: self.layout,
            random_location: self.random_location,
            townnameparts: self.townnameparts,
            text: ByteSpan::of(self.text),
        };
        crate::road_cmd::with_context(out.1, |road| {
            let context = FoundTownContext {
                s: crate::command_post::town_founding(),
                road,
            };
            // SAFETY: The module's contract: live results and process-lifetime tables.
            unsafe { cmd_found_town(context, out.0, flags, cmd) }
        })
    }
}

/// `CmdFoundTown`: create a new town. Returns the missing money, and the ID of the new town,
/// `TownID::Invalid` where the command makes none.
/// # Safety
/// Live tables, road context, result storage and text bytes for the call.
pub(crate) unsafe fn cmd_found_town(
    context: FoundTownContext,
    result: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdFoundTown,
) -> (i64, TownID) {
    // Multidimensional arrays have to have defined length of non-first dimension.
    const price_mult: [[i32; TownSize::TSZ_RANDOM.to_underlying() as usize + 1]; 2] =
        [[15, 25, 40, 25], [20, 35, 55, 35]];
    let FoundTownContext { s, road } = context;
    let CmdFoundTown {
        tile,
        size,
        city,
        layout,
        random_location,
        townnameparts,
        text,
    } = cmd;
    let execute = flags.test(DoCommandFlag::Execute);
    let mut f = unsafe { Founding::new(&*s) };
    f.road = road;
    w::hit(w::TOWN_ENTRIES);
    // SAFETY: The game-state mutex serializes the `NewGRF` town-name list.
    let par = unsafe {
        crate::townname_type::TownNameParams::new(settings_game().game_creation.town_name.get())
    };
    observed!(crate::command_func::cmd_error(crate::services::Cost(
        result, f.cost
    )));
    if size >= TownSize::TSZ_END || layout >= TownLayout::NUM_TLS {
        w::hit(w::TOWN_INVALID);
        return (0, TownID::Invalid);
    }
    let editor = crate::session::game_mode() == GameMode::GM_EDITOR;
    let company = current_company();
    if editor {
        w::hit(w::TOWN_EDITOR);
    }
    if company == CompanyID::OWNER_DEITY {
        w::hit(w::TOWN_DEITY);
    }
    // Some things are allowed only in the scenario editor and for game scripts.
    if !editor && company != CompanyID::OWNER_DEITY {
        let setting = settings_game().economy.found_town.get();
        if setting == TownFounding::TF_FORBIDDEN || size == TownSize::TSZ_LARGE || random_location {
            return (0, TownID::Invalid);
        }
        if setting != TownFounding::TF_CUSTOM_LAYOUT
            && layout != settings_game().economy.town_layout.get()
        {
            return (0, TownID::Invalid);
        }
    } else if company == CompanyID::OWNER_DEITY && random_location {
        // Random parameter is not allowed for Game Scripts.
        return (0, TownID::Invalid);
    }
    if text.size == 0 {
        // If supplied name is empty, townnameparts has to generate unique automatic name.
        // SAFETY: `par` lives for the call; no scratch set is given.
        if !unsafe {
            names::verify_town_name(
                f.shared,
                townnameparts,
                &raw const par,
                std::ptr::null_mut(),
            )
        } {
            w::hit(w::TOWN_DUPLICATE);
            observed!((f.cost.error)(result, STR_ERROR_NAME_MUST_BE_UNIQUE.base()));
            return (0, TownID::Invalid);
        }
    } else {
        // If name is not empty, it has to be unique custom name.
        if observed!((f.shared.utf8_length)(text.data, text.size))
            >= MAX_LENGTH_TOWN_NAME_CHARS as usize
        {
            return (0, TownID::Invalid);
        }
        // SAFETY: The caller's text lives for the call.
        if !unsafe { names::is_unique_town_name(text) } {
            w::hit(w::TOWN_DUPLICATE);
            observed!((f.cost.error)(result, STR_ERROR_NAME_MUST_BE_UNIQUE.base()));
            return (0, TownID::Invalid);
        }
    }
    // Allocate town struct.
    if !TOWN_POOL.can_allocate(1) {
        observed!((f.cost.error)(result, STR_ERROR_TOO_MANY_TOWNS.base()));
        return (0, TownID::Invalid);
    }
    if !random_location {
        if let Some(error) = f.town_can_be_placed_here(tile, false) {
            observed!((f.cost.error)(result, error.base()));
            return (0, TownID::Invalid);
        }
    }
    let mut cost = price(Price::PR_BUILD_TOWN);
    mul_i64(
        &mut cost,
        price_mult[usize::from(city)][usize::from(size.to_underlying())],
    );
    observed!((f.cost.expense_money)(
        result,
        ExpensesType::EXPENSES_OTHER.to_underlying(),
        cost
    ));
    // Create the town.
    if execute {
        if observed!((f.cost.money)(result)) > {
            let command = unsafe { &*f.s.command };
            crate::company::get_available_money_for_command(command.finance)
        } {
            w::hit(w::TOWN_MONEY);
            let extra_money = observed!((f.cost.money)(result));
            observed!((f.cost.expense_money)(
                result,
                ExpensesType::EXPENSES_OTHER.to_underlying(),
                0
            ));
            return (extra_money, TownID::Invalid);
        }
        let previous = crate::genworld::generating();
        crate::genworld::set_generating(true);
        unsafe {
            crate::road_cmd::update_nearest_town_for_road_tiles(&*(*road).services, true);
        }
        let town = if random_location {
            unsafe { f.create_random_town(20, townnameparts, size, city, layout) }
        } else {
            let town = TOWN_POOL.allocate(f.shared, |index| Town::new(index, tile));
            unsafe {
                f.do_create_town(
                    town,
                    &DoCreateTown {
                        tile,
                        townnameparts,
                        size,
                        city,
                        layout,
                        manual: true,
                    },
                );
            }
            Some(town)
        };
        unsafe {
            crate::road_cmd::update_nearest_town_for_road_tiles(&*(*road).services, false);
        }
        crate::genworld::set_generating(previous);
        let Some(town) = town else {
            observed!((f.cost.error)(result, STR_ERROR_NO_SPACE_FOR_TOWN.base()));
            return (0, TownID::Invalid);
        };
        let new_town = super::index(town);
        if text.size != 0 {
            // SAFETY: The live town created above and the caller's text.
            unsafe {
                names::set_town_name(town, text);
            }
            // SAFETY: The table's contract: an immutable process-lifetime table.
            observed!((unsafe { &*f.s.growth }.update_virt)(town));
        }
        if crate::session::game_mode() != GameMode::GM_EDITOR {
            // 't' can't be nullptr since 'random' is false outside scenedit
            let world = crate::map_func::World::new(f.shared);
            native_assert!(world.assertions() => !random_location);

            let current = current_company();
            found_town_news(current, new_town, tile);
        }
        return (0, new_town);
    }
    (0, TownID::Invalid)
}
/// `CmdFoundTown`'s news item and script events for `town`, founded at `tile` by `current`.
fn found_town_news(current: CompanyID, town: TownID, tile: Tile) {
    if current == CompanyID::OWNER_DEITY {
        observed!(add_tile_news_item(
            &get_encoded_string(
                STR_NEWS_NEW_TOWN_UNSPONSORED,
                &[Integer(u64::from(town.base()))],
            ),
            NewsType::IndustryOpen,
            tile,
            StationID::Invalid,
        ));
    } else {
        let company_name = observed!(get_string(
            STR_COMPANY_NAME,
            [Integer(u64::from(current.base()))],
        ));
        observed!(add_tile_news_item(
            &get_encoded_string(
                STR_NEWS_NEW_TOWN,
                &[
                    StringParameterData::String(&company_name),
                    Integer(u64::from(town.base())),
                ],
            ),
            NewsType::IndustryOpen,
            tile,
            StationID::Invalid,
        ));
    }
    observed!(crate::ai::broadcast_new_event(
        &ScriptEvent::town_founded(town),
        CompanyID::Invalid,
    ));
    observed!(crate::game::new_event(&ScriptEvent::town_founded(town)));
}
/// # Safety
/// As `generate_towns`; `result` is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_generate_abi(
    s: *const FoundingServices,
    road: *const crate::road_cmd::CommandContext,
    frame: *mut Frame,
    layout: TownLayout,
    has_number: bool,
    number: u32,
    result: *mut bool,
) -> u8 {
    let context = FoundTownContext { s, road };
    let number = has_number.then_some(number);
    u8::from(unsafe { generate_towns(context, frame, layout, number, &mut *result) })
}
/// Generate towns for the Scenario Editor Random Towns button or world generation.
/// `number == None` uses the game settings (`town_cmd.cpp::GenerateTowns`).
/// # Safety
/// Tables and native stack frames remain live; Only named progress services report cancellation; scratch drops before native rethrow.
pub(crate) unsafe fn generate_towns(
    context: FoundTownContext,
    frame: *mut Frame,
    layout: TownLayout,
    number: Option<u32>,
    result: &mut bool,
) -> bool {
    let FoundTownContext { s, road } = context;
    let mut f = unsafe { Founding::new(&*s) };
    f.road = road;
    let mut current_number = 0_u32;
    let mut total = if let Some(number) = number {
        number
    } else if u32::from(observed!(settings_game().difficulty.number_towns.get()))
        == super::CUSTOM_TOWN_NUMBER_DIFFICULTY
    {
        f.get_default_towns_for_map_size()
    } else {
        let towns = f
            .get_default_towns_for_map_size()
            .wrapping_add(random_func::random() & 7);
        observed!(crate::map_func::World::new(f.shared).scale_by_land_proportion(towns))
    };
    total = crate::math::clamp(total, 1, u32::from(TownID::End.base()));
    let mut townnameparts = 0;
    let mut town_names = crate::townname_type::TownNames::new();
    w::hit(w::TOWN_ENTRIES);
    if !observed!((f.s.set_progress)(frame.cast(), total)) {
        w::hit(w::TOWN_CANCELLED);
        return false;
    }
    // Pre-populate the name list with the names of towns already on the map.
    for town in TOWN_POOL.iter() {
        // SAFETY: A live town, and the view of its name, copied before anything changes it.
        town_names.insert(unsafe { get_cached_name(town).bytes() }.to_vec());
    }
    // Randomised offset for city status. This means with e.g. 1-in-4 towns being cities, a map with 10 towns
    // may have 2 or 3 cities, instead of always 3.
    let larger_towns = settings_game().economy.larger_towns.get();
    let city_random_offset = if larger_towns == 0 {
        w::hit(w::TOWN_NO_CITIES);
        0
    } else {
        random_func::random() % u32::from(larger_towns)
    };
    // First attempt will be made at creating the suggested number of towns.
    // Note that this is really a suggested value, not a required one.
    // We would not like the system to lock up just because the user wanted 100 cities on a 64*64 map, would we?
    loop {
        let larger_towns = settings_game().economy.larger_towns.get();
        let city = larger_towns != 0
            && city_random_offset.wrapping_add(current_number) % u32::from(larger_towns) == 0;
        if !observed!((f.s.increase_progress)(frame.cast())) {
            w::hit(w::TOWN_CANCELLED);
            return false;
        }
        // Get a unique name for the town.
        // SAFETY: The local scratch set and result live for the call.
        if unsafe { f.generate_town_name(&raw mut town_names, &raw mut townnameparts) }
            // try 20 times to create a random-sized town for the first loop.
            && unsafe {
                f.create_random_town(20, townnameparts, TownSize::TSZ_RANDOM, city, layout)
            }
            .is_some()
        {
            // If creation was successful, raise a flag.
            current_number = current_number.wrapping_add(1);
        }
        total = total.wrapping_sub(1);
        if total == 0 {
            break;
        }
    }
    town_names.clear();
    // Build the town k-d tree again to make sure it's well balanced
    observed!(crate::town::spatial::rebuild_town_kdtree(f.shared));
    if current_number != 0 {
        *result = true;
        return true;
    }
    // If current_number is still zero at this point, it means that not a single town has been created.
    // So give it a last try, but now more aggressive
    w::hit(w::TOWN_FALLBACK);
    // SAFETY: The local result lives for the call; no scratch set is given.
    let success = unsafe { f.generate_town_name(std::ptr::null_mut(), &raw mut townnameparts) }
        // SAFETY: The entry's live tables and road context.
        && unsafe {
            f.create_random_town(
                10000,
                townnameparts,
                TownSize::TSZ_RANDOM,
                settings_game().economy.larger_towns.get() != 0,
                layout,
            )
        }
        .is_some();
    // If there are no towns at all and we are generating new game, bail out
    if !success && TOWN_POOL.num_items() == 0 && crate::session::game_mode() != GameMode::GM_EDITOR
    {
        show_error_message(
            &get_encoded_string(STR_ERROR_COULD_NOT_CREATE_TOWN, &[]),
            &EncodedString::default(),
            WarningLevel::WL_CRITICAL,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    }
    // we are still without a town? we failed, simply
    *result = success;
    true
}
/// Rename a town (server-only; `town_cmd.cpp::CmdRenameTown`).
/// # Safety
/// Tables, command cost and input bytes remain live under the game mutex. Pool resolution supplies the sole owner; mutation ends before native callbacks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_rename(
    s: *const FoundingServices,
    result: *mut CommandCost,
    town_id: TownID,
    text: ByteSpan,
    flags: u16,
) {
    let cmd = CmdRenameTown { town_id, text };
    unsafe { cmd_rename_town(&*s, result, DoCommandFlags::from_base(flags), cmd) };
}
/// Gameplay arguments of `town_cmd.cpp::CmdRenameTown`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdRenameTown<T = ByteSpan> {
    pub town_id: TownID,
    pub text: T,
}
command_args!(CMD_RENAME_TOWN: for<'a> CmdRenameTown<&'a [u8]> { town_id, text });

impl PostedCommand for CmdRenameTown<&[u8]> {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let cmd = CmdRenameTown {
            town_id: self.town_id,
            text: ByteSpan::of(self.text),
        };
        // SAFETY: The module's contract: live results and process-lifetime tables.
        unsafe { cmd_rename_town(crate::command_post::town_founding(), out.0, flags, cmd) };
    }
}

/// `CmdRenameTown`: rename a town (server-only).
/// # Safety
/// Live tables, result storage and text bytes for the call.
pub(crate) unsafe fn cmd_rename_town(
    s: &FoundingServices,
    result: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdRenameTown,
) {
    let CmdRenameTown { town_id, text } = cmd;
    let execute = flags.test(DoCommandFlag::Execute);
    let f = unsafe { Founding::new(s) };
    w::hit(w::TOWN_ENTRIES);
    w::hit(w::TOWN_RENAME);
    let town = TOWN_POOL.get_if_valid(town_id);
    observed!(crate::command_func::cmd_error(crate::services::Cost(
        result, f.cost
    )));
    let Some(town) = town else {
        return;
    };
    if text.size != 0 {
        if observed!((f.shared.utf8_length)(text.data, text.size))
            >= MAX_LENGTH_TOWN_NAME_CHARS as usize
        {
            return;
        }
        // SAFETY: The caller's text lives for the call.
        if !unsafe { names::is_unique_town_name(text) } {
            w::hit(w::TOWN_DUPLICATE);
            observed!((f.cost.error)(result, STR_ERROR_NAME_MUST_BE_UNIQUE.base()));
            return;
        }
    }
    if execute {
        // SAFETY: The live town, to which no reference is held.
        unsafe {
            (*town).cached_name.clear();
            names::set_town_name(town, text);
        }
        // SAFETY: The table's contract: an immutable process-lifetime table.
        observed!((unsafe { &*f.s.growth }.update_virt)(town));
        observed!(invalidate_window_data(
            WindowClass::WC_TOWN_DIRECTORY,
            WindowNumber::from_base(0),
            TownDirectoryInvalidateWindowData::TDIWD_FORCE_RESORT.to_underlying(),
            false
        ));
        observed!(crate::base_station_base::clear_all_station_cached_names(
            f.shared
        ));
        observed!(crate::industry::clear_all_industry_cached_names());
        observed!((f.s.update_station_coords)());
    }
    observed!((f.cost.zero)(result));
}

#[cfg(test)]
mod news_tests {
    use super::{CompanyID, Tile, TownID, found_town_news};
    use crate::news_func::testing::{Effect, Param, encoded, formatted, take};
    use crate::news_type::{AdviceType, NewsFlag, NewsFlags, NewsReference, NewsStyle, NewsType};
    use crate::script_event_types::ScriptEvent;
    use crate::table::strings::{
        STR_COMPANY_NAME, STR_NEWS_NEW_TOWN, STR_NEWS_NEW_TOWN_UNSPONSORED,
    };

    /// `CmdFoundTown`: for `OWNER_DEITY` the unsponsored headline with the town, otherwise
    /// the company name and the sponsored headline with it and the town; an industry-open tile
    /// news item at the town's tile, then the AI and game events.
    #[test]
    fn found_town_follows_the_original() {
        let news = |headline| Effect::News {
            headline,
            r#type: NewsType::IndustryOpen,
            style: NewsStyle::Thin,
            flags: NewsFlags::new(&[NewsFlag::NoTransparency, NewsFlag::Shaded]),
            ref1: NewsReference::Tile(Tile::from_base(0x1234)),
            ref2: NewsReference::None,
            data: None,
            advice_type: AdviceType::Invalid,
        };
        let event = ScriptEvent::town_founded(TownID::from_base(9));
        crate::language::testing::install_strings(&[crate::language::testing::numbers(
            STR_COMPANY_NAME,
            1,
        )]);
        take();
        found_town_news(
            CompanyID::OWNER_DEITY,
            TownID::from_base(9),
            Tile::from_base(0x1234),
        );
        assert_eq!(
            take(),
            [
                news(encoded(
                    STR_NEWS_NEW_TOWN_UNSPONSORED.base(),
                    &[Param::N(9)]
                )),
                Effect::ScriptEventNew(event),
                Effect::ScriptEventNew(event),
            ]
        );
        found_town_news(
            CompanyID::from_base(1),
            TownID::from_base(9),
            Tile::from_base(0x1234),
        );
        let name = formatted(STR_COMPANY_NAME.base(), &[1]);
        assert_eq!(
            take(),
            [
                news(encoded(
                    STR_NEWS_NEW_TOWN.base(),
                    &[Param::S(&name), Param::N(9)]
                )),
                Effect::ScriptEventNew(event),
                Effect::ScriptEventNew(event),
            ]
        );
    }
}
