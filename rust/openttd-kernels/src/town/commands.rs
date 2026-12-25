/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Town commands, authority actions and ordered deletion. Post-destruction code never
//! resolves an ID.
use super::founding::FoundingServices;
use super::{Engine, TOWN_POOL, Town, TownAction, TownActions, TownID, engine};
use crate::base_station_base::{self, Station, Waypoint};
use crate::command::PostedCommand;
use crate::command_type::{Commands as CommandID, DoCommandFlag, DoCommandFlags};
use crate::company_type::{CompanyID, Owner};
use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::error::{WarningLevel, show_error_message};
use crate::map_func::Map;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_debug::delete_newgrf_inspect_window;
use crate::news_func::{AddNewsItemArgs, add_news_item};
use crate::news_type::{CompanyNewsInformation, NewsFlags, NewsReference, NewsStyle, NewsType};
use crate::objects::ObjectServices;
use crate::script_event_types::ScriptEvent;
use crate::script_object::PackCommand;
use crate::services::{ByteSpan, CommandCost, CommandCostServices, Cost, Services};
use crate::services_assert::native_check;
use crate::slope_func::is_steep_slope;
use crate::station_type::StationFacility;
use crate::strings_func::{get_encoded_string, get_string};
use crate::strings_type::EncodedString;
use crate::strings_type::StringParameterData::{self, Integer};
use crate::table::strings::{
    STR_COMPANY_NAME, STR_ERROR_BRIBE_FAILED, STR_ERROR_STATUE_NO_SUITABLE_PLACE,
    STR_ERROR_TOO_MANY_OBJECTS, STR_NEWS_EXCLUSIVE_RIGHTS_DESCRIPTION_MINUTES,
    STR_NEWS_EXCLUSIVE_RIGHTS_DESCRIPTION_MONTHS, STR_NEWS_EXCLUSIVE_RIGHTS_TITLE,
    STR_NEWS_ROAD_REBUILDING_MINUTES, STR_NEWS_ROAD_REBUILDING_MONTHS,
};
use crate::tile_type::{TileIndex, TileType};
use crate::town_type::{
    RATING_BRIBE_DOWN_TO, RATING_BRIBE_MAXIMUM, RATING_BRIBE_UP_STEP, RATING_MAXIMUM,
    RATING_MINIMUM,
};
use crate::window_func::{close_window_by_id, invalidate_window_data, set_window_classes_dirty};
use crate::window_type::{WindowClass, WindowNumber};
use crate::witness as w;
use std::cell::OnceCell;
#[repr(C)]
pub struct CommandServices {
    pub founding: *const FoundingServices,
    pub objects: *const ObjectServices,
    pub subsidies: *const crate::subsidy::Services,
    pub fund_roads: extern "C" fn() -> bool,
    pub fund_buildings: extern "C" fn() -> bool,
    pub exclusive_rights: extern "C" fn() -> bool,
    pub bribe: extern "C" fn() -> bool,
    pub invalidate_view: extern "C" fn(u16),
    pub clock: *const crate::timer_game_common::ClockServices,
    pub local_company: extern "C" fn() -> bool,
    pub remove_town_sign: extern "C" fn(*mut Town),
    pub assertions: bool,
}
/// `TownActionRoadRebuild`'s news and script events for `current`'s road works in `town`;
/// `minutes` is `TimerGameEconomy::UsingWallclockUnits()`.
fn town_action_road_rebuild_news(minutes: bool, current: CompanyID, town: TownID) {
    let company_name = get_string(STR_COMPANY_NAME, [Integer(u64::from(current.base()))]);

    let headline = get_encoded_string(
        if minutes {
            STR_NEWS_ROAD_REBUILDING_MINUTES
        } else {
            STR_NEWS_ROAD_REBUILDING_MONTHS
        },
        &[
            Integer(u64::from(town.base())),
            StringParameterData::String(&company_name),
        ],
    );
    add_news_item(&AddNewsItemArgs {
        ref1: NewsReference::Town(town).record(),
        ..AddNewsItemArgs::new(
            &headline,
            NewsType::General,
            NewsStyle::Normal,
            NewsFlags::default(),
        )
    });
    crate::ai::broadcast_new_event(
        &ScriptEvent::road_reconstruction(current, town),
        CompanyID::Invalid,
    );
    crate::game::new_event(&ScriptEvent::road_reconstruction(current, town));
}
/// `TownActionBuyRights`' news message and script events for `current`'s rights in `town`;
/// `c` is `Company::Get(_current_company)` and `minutes` is
/// `TimerGameEconomy::UsingWallclockUnits()`.
fn town_action_buy_rights_news(
    minutes: bool,
    c: crate::company::CompanyRef,
    current: CompanyID,
    town: TownID,
) {
    let cni = CompanyNewsInformation::new(STR_NEWS_EXCLUSIVE_RIGHTS_TITLE, c, None);
    let company_name = cni.company_name();
    let message = get_encoded_string(
        if minutes {
            STR_NEWS_EXCLUSIVE_RIGHTS_DESCRIPTION_MINUTES
        } else {
            STR_NEWS_EXCLUSIVE_RIGHTS_DESCRIPTION_MONTHS
        },
        &[
            Integer(u64::from(town.base())),
            StringParameterData::String(&company_name),
        ],
    );
    add_news_item(&AddNewsItemArgs {
        ref1: NewsReference::Town(town).record(),
        data: cni.into_data(),
        ..AddNewsItemArgs::new(
            &message,
            NewsType::General,
            NewsStyle::Company,
            NewsFlags::default(),
        )
    });
    crate::ai::broadcast_new_event(
        &ScriptEvent::exclusive_transport_rights(current, town),
        CompanyID::Invalid,
    );
    crate::game::new_event(&ScriptEvent::exclusive_transport_rights(current, town));
}
struct Commands<'a> {
    s: &'a CommandServices,
    f: &'a FoundingServices,
    shared: &'a Services,
    cost: &'a CommandCostServices,
    map: OnceCell<Map>,
    world: OnceCell<crate::map_func::World<'a>>,
}
impl<'a> Commands<'a> {
    /// `TimerGameEconomy::UsingWallclockUnits()`.
    fn using_wallclock_units(&self) -> bool {
        // SAFETY: The clock table is immutable for the process lifetime.
        (unsafe { &*self.s.clock }.using_wallclock_units)(false)
    }
    unsafe fn new(s: &'a CommandServices) -> Self {
        // SAFETY: Immutable tables live for the complete synchronous call.
        let f = unsafe { &*s.founding };
        Self {
            s,
            f,
            shared: unsafe { &*f.shared },
            cost: unsafe { &*f.cost },
            map: OnceCell::new(),
            world: OnceCell::new(),
        }
    }
    fn objects(&self) -> &ObjectServices {
        // SAFETY: Canonical immutable object services outlive the synchronous call.
        unsafe { &*self.s.objects }
    }
    /// `Town::GetIfValid(id)`, or null.
    fn resolve(id: TownID) -> *mut Town {
        TOWN_POOL.get_if_valid(id).unwrap_or(std::ptr::null_mut())
    }
    fn current_company(&self) -> CompanyID {
        CompanyID::from_base((self.shared.current_company)())
    }
    fn tile_type(&self, tile: TileIndex) -> TileType {
        crate::map_func::World::new(self.shared).kind(tile)
    }
    fn map(&self) -> Map {
        *self.map.get_or_init(|| self.shared.map())
    }
    fn town_owned_road(&self, tile: TileIndex) -> bool {
        self.world().has_town_owned_road(tile)
    }
    /// The map, whose descriptor the command reads once.
    fn world(&self) -> &crate::map_func::World<'_> {
        self.world
            .get_or_init(|| crate::map_func::World::new(self.shared))
    }
    fn size_y(&self) -> u32 {
        self.world().size_y()
    }
    fn map_size(&self) -> u32 {
        self.shared.map_size()
    }
    fn growth(&self, town: *mut Town) -> Engine<'a> {
        let mut e = engine(self.f.growth, self.f.shared);
        e.owner = town;
        e
    }
    fn error(&self, out: *mut CommandCost) {
        crate::command_func::cmd_error(crate::services::Cost(out, self.cost));
    }
    fn deity(&self, out: *mut CommandCost, id: TownID) -> Option<*mut Town> {
        if self.current_company() != CompanyID::OWNER_DEITY {
            self.error(out);
            return None;
        }
        let t = Self::resolve(id);
        if t.is_null() {
            self.error(out);
            None
        } else {
            Some(t)
        }
    }
    /// `Command<CMD_LANDSCAPE_CLEAR>::Do(flags, tile)`, returning whether it succeeded.
    fn clear(&self, out: *mut CommandCost, tile: TileIndex, flags: DoCommandFlags) -> bool {
        // SAFETY: Native command table and caller-owned result remain live.
        crate::landscape_cmd::clear_command(unsafe { &*self.f.command }, out, tile, flags);
        (self.cost.success)(out)
    }
    /// Clear the land as `OWNER_NONE`, restoring the current company afterwards; with empty
    /// flags this is `CheckClearTile`, checking whether the land can be cleared.
    fn check_clear_tile(
        &self,
        out: *mut CommandCost,
        tile: TileIndex,
        flags: DoCommandFlags,
    ) -> bool {
        // SAFETY: Immutable table; original Backup scope restores after the command.
        let command = unsafe { &*self.f.command };
        let old = (command.shared.current_company)();
        (command.finance.set_current_company)(Owner::OWNER_NONE.base());
        let okay = self.clear(out, tile, flags);
        (command.finance.set_current_company)(old);
        okay
    }
    /// Get a list of available town authority actions (`GetMaskOfTownActions`).
    /// Return the bitmasked value of enabled actions.
    fn get_mask_of_town_actions(&self, cid: CompanyID, t: *mut Town) -> TownActions {
        let mut buttons = TownActions::EMPTY;
        // Spectators and unwanted have no options.
        if cid != CompanyID::COMPANY_SPECTATOR
            // SAFETY: The town record's contract: a live town; one field-sized read.
            && !((self.s.bribe)() && unsafe { (*t).unwanted[usize::from(cid.base())] } != 0)
        {
            // Actions worth more than this are not able to be performed.
            // SAFETY: Canonical resolver returns a live owner or null as GetAvailableMoney permits.
            let c = unsafe { &*self.f.command };
            let avail = crate::company::get_available_money(c.shared, c.finance, cid);
            // Check the action bits for validity and if they are valid add them.
            for cur in TownAction::range(TownAction::AdvertiseSmall, TownAction::End) {
                // Is the company prohibited from bribing?
                if cur == TownAction::Bribe {
                    // Company can't bribe if setting is disabled.
                    if !(self.s.bribe)() {
                        continue;
                    }
                    // Company can bribe if another company has exclusive transport rights,
                    // or its standing with the town is less than outstanding.
                    // SAFETY: The town record's contract: a live town; one field-sized read.
                    if i32::from(unsafe { (*t).ratings[usize::from(cid.base())] })
                        >= RATING_BRIBE_MAXIMUM
                    {
                        // SAFETY: The town record's contract: a live town; one field-sized
                        // read.
                        if unsafe { (*t).exclusivity } == self.current_company() {
                            continue;
                        }
                        // SAFETY: The town record's contract: a live town; one field-sized
                        // read.
                        if unsafe { (*t).exclusive_counter } == 0 {
                            continue;
                        }
                    }
                }
                // Is the company not able to buy exclusive rights?
                if cur == TownAction::BuyRights
                    // SAFETY: The town record's contract: a live town; one field-sized read.
                    && (!(self.s.exclusive_rights)() || unsafe { (*t).exclusive_counter } != 0)
                {
                    continue;
                }
                // Is the company not able to fund buildings?
                if cur == TownAction::FundBuildings && !(self.s.fund_buildings)() {
                    continue;
                }
                // Is the company not able to fund local road reconstruction?
                if cur == TownAction::RoadRebuild && !(self.s.fund_roads)() {
                    continue;
                }
                // Is the company not able to build a statue?
                // SAFETY: The town record's contract: a live town; one field-sized read.
                if cur == TownAction::BuildStatue && unsafe { (*t).statues }.test(cid) {
                    continue;
                }
                let cost = i64::from(get_town_action_cost(cur)).saturating_mul(
                    crate::company::price(crate::economy_type::Price::PR_TOWN_ACTION),
                ) >> 8;
                if avail >= cost {
                    buttons.set(cur);
                }
            }
        }
        buttons
    }
    /// Perform a 9x9 tiles circular search from the center of the town in order to find a
    /// free tile to place a statue (`TownActionBuildStatue`). `flags` decide whether the
    /// statue must be built. Return false after writing the error.
    fn town_action_build_statue(
        &self,
        t: *mut Town,
        out: *mut CommandCost,
        flags: DoCommandFlags,
    ) -> bool {
        // Number of tiles in the center of the city, where we try to protect houses.
        const STATUE_NUMBER_INNER_TILES: u32 = 25;
        if !crate::object_base::OBJECT_POOL.can_allocate(1) {
            (self.cost.error)(out, STR_ERROR_TOO_MANY_OBJECTS.base());
            return false;
        }
        // SAFETY: The town record's contract: a live town; one field-sized read.
        let center = unsafe { super::position(t) };
        let mut spiral = crate::spiral::square(
            self.map().tile_x(center),
            self.map().tile_y(center),
            9,
            self.map().size_x(),
            self.size_y(),
        );
        // Best position found so far.
        let mut best_position = TileIndex::INVALID_TILE;
        // Number of tiles tried.
        let mut tile_count = 0;
        while !spiral.is_end() {
            let tile = self.map().tile_xy(spiral.x, spiral.y);
            spiral = spiral.advance(self.map().size_x(), self.size_y());
            tile_count += 1;
            // Statues can be build on slopes, just like houses. Only the steep slopes is a no go.
            if is_steep_slope(crate::slope_type::Slope::from_underlying(
                crate::map_func::World::new(self.shared)
                    .tile_slope(tile)
                    .to_underlying(),
            )) {
                continue;
            }
            // Don't build statues under bridges.
            if crate::map_func::World::new(self.shared).is_bridge_above(tile) {
                continue;
            }
            // A clear-able open space is always preferred.
            if matches!(
                self.tile_type(tile),
                TileType::MP_CLEAR | TileType::MP_TREES
            ) && self.check_clear_tile(out, tile, DoCommandFlags::EMPTY)
            {
                best_position = tile;
                break;
            }
            let house = self.tile_type(tile) == TileType::MP_HOUSE;
            // Searching inside the inner circle.
            if tile_count <= STATUE_NUMBER_INNER_TILES {
                // Save first house in inner circle.
                if house
                    && best_position == TileIndex::INVALID_TILE
                    && self.check_clear_tile(out, tile, DoCommandFlags::EMPTY)
                {
                    best_position = tile;
                }
                // If we have reached the end of the inner circle, and have a saved house,
                // terminate the search.
                if tile_count == STATUE_NUMBER_INNER_TILES
                    && best_position != TileIndex::INVALID_TILE
                {
                    break;
                }
            }
            // Searching outside the circle, just pick the first possible spot.
            if !house || !self.check_clear_tile(out, tile, DoCommandFlags::EMPTY) {
                continue;
            }
            best_position = tile;
            break;
        }
        if best_position == TileIndex::INVALID_TILE {
            (self.cost.error)(out, STR_ERROR_STATUE_NO_SUITABLE_PLACE.base());
            return false;
        }
        if flags.test(DoCommandFlag::Execute) {
            self.check_clear_tile(
                out,
                best_position,
                DoCommandFlags::from_element(DoCommandFlag::Execute),
            );
            let company = (self.shared.current_company)();
            // No town-state borrow spans the object's callbacks.
            crate::objects::build_object(
                self.objects(),
                crate::object_type::ObjectType::OBJECT_STATUE,
                best_position,
                crate::company_type::CompanyID::from_base(company),
                t,
                0,
            );
            // Once found and built, "inform" the Town.
            let company = self.current_company();
            // SAFETY: The town record's contract: a live town; field writes, with no callback
            // between.
            unsafe {
                let mut statues = (*t).statues;
                statues.set(company);
                (*t).statues = statues;
            }
            (self.shared.mark_dirty)(best_position.base());
            w::hit(w::TOWN_COMMAND_STATUE);
        }
        true
    }
    /// Perform the "bribe" town action (`TownActionBribe`) when executing.
    fn town_action_bribe(&self, t: *mut Town) {
        let company = CompanyID::from_base((self.shared.current_company)());
        if crate::random_func::chance16_i(1, 14, self.shared.random()) {
            // Set as unwanted for 6 months.
            // SAFETY: The town record's contract: a live town; field writes, with no callback
            // between.
            unsafe {
                (*t).unwanted[usize::from(company.base())] = 6;
            }
            // Set all close by station ratings to 0.
            for st in Station::iterate(self.shared) {
                if base_station_base::town(st) == t && base_station_base::owner(st) == company {
                    // SAFETY: The live station, whose record holds all 64 cargo slots.
                    unsafe { crate::station_service::clear_ratings(st) };
                }
            }
            // Only show error message to the executing player. All errors are handled
            // command.c but this is special, because it can only 'fail' on a
            // DoCommandFlag::Execute.
            if (self.s.local_company)() {
                show_error_message(
                    &get_encoded_string(STR_ERROR_BRIBE_FAILED, &[]),
                    &EncodedString::default(),
                    WarningLevel::WL_INFO,
                    0,
                    0,
                    &EncodedString::default(),
                    CompanyID::Invalid,
                );
            }
            // Decrease by a lot! ChangeTownRating is only for stuff in demolishing.
            // Bribe failure should be independent of any cheat settings.
            // SAFETY: The town record's contract: a live town; one field-sized read.
            if i32::from(unsafe { (*t).ratings[usize::from(company.base())] })
                > RATING_BRIBE_DOWN_TO
            {
                // SAFETY: The town record's contract: a live town; field writes, with no
                // callback between.
                unsafe {
                    (*t).ratings[usize::from(company.base())] = RATING_BRIBE_DOWN_TO as i16;
                }
                crate::window_func::set_window_dirty(
                    WindowClass::WC_TOWN_AUTHORITY,
                    WindowNumber::from(super::index(t)),
                );
            }
            w::hit(w::TOWN_COMMAND_BRIBE_FAILED);
        } else {
            // SAFETY: The town owner is live; the rating owner keeps its scratch and cheat semantics.
            unsafe {
                super::change_town_rating(
                    &*self.f.shared,
                    t,
                    super::RatingChange {
                        company,
                        add: RATING_BRIBE_UP_STEP,
                        maximum: RATING_BRIBE_MAXIMUM,
                        flags: DoCommandFlags::from_element(DoCommandFlag::Execute),
                        bulldozer: crate::cheat::magic_bulldozer(),
                    },
                );
            }
            // SAFETY: The town record's contract: a live town; one field-sized read.
            if unsafe { (*t).exclusivity } != company
                // SAFETY: The town record's contract: a live town; one field-sized read.
                && unsafe { (*t).exclusivity } != CompanyID::Invalid
            {
                // SAFETY: The town record's contract: a live town; field writes, with no
                // callback between.
                unsafe {
                    (*t).exclusivity = CompanyID::Invalid;
                    (*t).exclusive_counter = 0;
                }
                w::hit(w::TOWN_COMMAND_RIGHTS_CANCEL);
            }
            w::hit(w::TOWN_COMMAND_BRIBE_SUCCESS);
        }
    }
    /// Check if a town 'owns' a bridge (`TestTownOwnsBridge`).
    /// Bridges do not directly have an owner, so we check the tiles adjacent to the bridge
    /// ends. If either adjacent tile belongs to the town then it will be assumed that the
    /// town built the bridge.
    fn test_town_owns_bridge(&self, tile: TileIndex, t: *mut Town) -> bool {
        if !crate::tile_map::is_tile_owner(
            self.shared,
            tile,
            crate::company_type::Owner::OWNER_TOWN,
        ) {
            return false;
        }
        let adjacent = tile
            + self
                .map()
                .tile_offs_by_diag_dir(crate::direction_func::reverse_diag_dir(
                    crate::map_func::World::new(self.shared).get_tunnel_bridge_direction(tile),
                ));
        let owns = |at: TileIndex| {
            self.tile_type(at) == TileType::MP_ROAD
                && crate::tile_map::is_tile_owner(
                    self.shared,
                    at,
                    crate::company_type::Owner::OWNER_TOWN,
                )
                && self.world().get_town_index(at) == super::index(t)
        };
        if owns(adjacent) {
            return true;
        }
        // Or other adjacent road.
        let end = crate::map_func::World::new(self.shared).get_other_tunnel_bridge_end(tile);
        // The other end's direction is added to this tile, not to the other end.
        owns(
            tile + self
                .map()
                .tile_offs_by_diag_dir(crate::direction_func::reverse_diag_dir(
                    crate::map_func::World::new(self.shared).get_tunnel_bridge_direction(end),
                )),
        )
    }
    /// Delete a town (`CmdDeleteTown`, scenario editor or worldgen only).
    fn delete_town(&self, out: *mut CommandCost, flags: DoCommandFlags, t: *mut Town) {
        // Stations refer to towns.
        for st in Station::iterate(self.shared) {
            if base_station_base::town(st) == t {
                // Non-oil rig stations are always a problem.
                if !base_station_base::facilities(st).test(StationFacility::Airport)
                    || crate::station_base::Airport::r#type(st)
                        != crate::airport::AirportTypes::AT_OILRIG.to_underlying()
                {
                    self.error(out);
                    return;
                }
                w::hit(w::TOWN_COMMAND_DELETE_OILRIG);
                // We can only automatically delete oil rigs *if* there's no vehicle on them.
                if !self.clear(out, crate::station_base::Airport::tile(st), flags) {
                    return;
                }
            }
        }
        // Waypoints refer to towns.
        for wp in Waypoint::iterate(self.shared) {
            if base_station_base::town(wp) == t {
                self.error(out);
                return;
            }
        }
        // Depots refer to towns.
        for d in crate::depot_base::iterate_depots() {
            if d.town() == t {
                self.error(out);
                return;
            }
        }
        // Check all tiles for town ownership. First check for bridge tiles, as these do not
        // directly have an owner so we need to check adjacent tiles. This won't work
        // correctly in the same loop if the adjacent tile was already deleted earlier in
        // the loop.
        for current_tile in crate::map_func::Map::iterate(self.map_size()) {
            if self.tile_type(current_tile) == TileType::MP_TUNNELBRIDGE
                && self.test_town_owns_bridge(current_tile, t)
            {
                if !self.clear(out, current_tile, flags) {
                    return;
                }
                w::hit(w::TOWN_COMMAND_DELETE_BRIDGE);
            }
        }
        // Check all remaining tiles for town ownership.
        for current_tile in crate::map_func::Map::iterate(self.map_size()) {
            let try_clear = match self.tile_type(current_tile) {
                TileType::MP_ROAD => {
                    self.town_owned_road(current_tile)
                        && self.world().get_town_index(current_tile) == super::index(t)
                }
                TileType::MP_HOUSE => self.world().get_town_index(current_tile) == super::index(t),
                TileType::MP_INDUSTRY => {
                    crate::industry::town(crate::industry::get_by_tile(
                        &self.world().types,
                        current_tile,
                    )) == t
                }
                TileType::MP_OBJECT => {
                    if TOWN_POOL.num_items() == 1 {
                        // No towns will be left, remove it!
                        true
                    } else {
                        let object =
                            crate::object_base::ObjectRef::get_by_tile(self.world(), current_tile);
                        if object.town() == t {
                            if object.r#type() == crate::object_type::ObjectType::OBJECT_STATUE {
                                // Statue... always remove.
                                true
                            } else {
                                // Tell to find a new town.
                                if flags.test(DoCommandFlag::Execute) {
                                    object.set_town(std::ptr::null_mut());
                                    w::hit(w::TOWN_COMMAND_OBJECT_DETACH);
                                }
                                false
                            }
                        } else {
                            false
                        }
                    }
                }
                _ => false,
            };
            if try_clear && !self.clear(out, current_tile, flags) {
                return;
            }
        }
        // The town destructor will delete the other things related to the town.
        if flags.test(DoCommandFlag::Execute) {
            super::spatial::remove(self.shared, super::index(t));
            (self.s.remove_town_sign)(t);
            // SAFETY: The live town, which nothing reads after.
            unsafe { super::record::delete_town(t, self.s) };
            w::hit(w::TOWN_COMMAND_DELETE);
        }
        (self.cost.zero)(out);
    }
}
/// Get cost factors for a `TownAction` (`GetTownActionCost`).
fn get_town_action_cost(action: TownAction) -> u8 {
    // Factor in the cost of each town action.
    const TOWN_ACTION_COSTS: [u8; TownAction::End.to_underlying() as usize] =
        [2, 4, 9, 35, 48, 53, 117, 175];
    TOWN_ACTION_COSTS[usize::from(action.to_underlying())]
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_action_cost(action: u8) -> u8 {
    get_town_action_cost(TownAction::from_underlying(action))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_action_mask(
    s: &CommandServices,
    cid: u8,
    t: *mut Town,
) -> u8 {
    // SAFETY: This function's contract.
    unsafe { get_mask_of_town_actions(s, CompanyID::from_base(cid), t) }.base()
}
/// `GetMaskOfTownActions` over the town command table.
/// # Safety
/// Live command tables for the call; `t` is a live town.
#[expect(unsafe_code, reason = "the caller's command tables")]
pub(crate) unsafe fn get_mask_of_town_actions(
    s: &CommandServices,
    cid: CompanyID,
    t: *mut Town,
) -> TownActions {
    // SAFETY: The caller's contract.
    unsafe { Commands::new(s) }.get_mask_of_town_actions(cid, t)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_cargo_goal(
    s: &CommandServices,
    out: *mut CommandCost,
    flags: u16,
    id: u16,
    effect: u8,
    goal: u32,
) {
    let cmd = CmdTownCargoGoal {
        town_id: TownID::from_base(id),
        tae: crate::cargotype::TownAcceptanceEffect::from_underlying(effect),
        goal,
    };
    unsafe { cmd_town_cargo_goal(s, out, DoCommandFlags::from_base(flags), cmd) };
}
/// Gameplay arguments of `town_cmd.cpp::CmdTownCargoGoal`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdTownCargoGoal {
    pub town_id: TownID,
    pub tae: crate::cargotype::TownAcceptanceEffect,
    pub goal: u32,
}
impl PackCommand for CmdTownCargoGoal {
    const PACKED_SIZE: usize = 7;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u16(self.town_id.base())
            .write_u8(self.tae.to_underlying())
            .write_u32(self.goal);
    }
}
/// `CmdTownCargoGoal`: change the cargo goal of a town.
/// # Safety
/// Live command tables and native result storage for the call.
pub(crate) unsafe fn cmd_town_cargo_goal(
    s: &CommandServices,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdTownCargoGoal,
) {
    use crate::cargotype::TownAcceptanceEffect;
    let CmdTownCargoGoal {
        town_id,
        tae: effect,
        goal,
    } = cmd;
    let c = unsafe { Commands::new(s) };
    if c.current_company() != CompanyID::OWNER_DEITY {
        c.error(out);
        return;
    }
    if effect < TownAcceptanceEffect::TAE_BEGIN || effect >= TownAcceptanceEffect::TAE_END {
        c.error(out);
        return;
    }
    let t = Commands::resolve(town_id);
    // Validate if there is a cargo which is the requested TownEffect.
    if t.is_null()
        || crate::cargo_registry::find_first_cargo_with_town_acceptance_effect(effect).is_none()
    {
        c.error(out);
        return;
    }
    if flags.test(DoCommandFlag::Execute) {
        // SAFETY: The town record's contract: a live town; field writes, with no callback
        // between.
        unsafe {
            (*t).goal[usize::from(effect.to_underlying())] = goal;
        }
        c.growth(t).update_town_growth(town_id);
        (s.invalidate_view)(town_id.base());
        w::hit(w::TOWN_COMMAND_GOAL);
    }
    (c.cost.zero)(out);
}
/// `t->text = text`: set the town's custom text.
/// # Safety
/// Live, exclusively mutable owner; readable input bytes.
pub(crate) unsafe fn set_town_text(t: *mut Town, text: ByteSpan) {
    // SAFETY: The caller's contract.
    unsafe { crate::industrytype::NativeVec::assign(&raw mut (*t).text, text.data, text.size) };
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_text_command(
    s: &CommandServices,
    out: *mut CommandCost,
    flags: u16,
    id: u16,
    text: ByteSpan,
) {
    let cmd = CmdTownSetText {
        town_id: TownID::from_base(id),
        text,
    };
    unsafe { cmd_town_set_text(s, out, DoCommandFlags::from_base(flags), cmd) };
}
/// Gameplay arguments of `town_cmd.cpp::CmdTownSetText`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdTownSetText<T = ByteSpan> {
    pub town_id: TownID,
    pub text: T,
}
impl PackCommand for CmdTownSetText<&[u8]> {
    const PACKED_SIZE: usize = 3;
    const HAS_STRINGS: bool = true;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u16(self.town_id.base()).write_string(self.text);
    }
}
/// `CmdTownSetText`: set a custom text in the town window.
/// # Safety
/// Live command tables, native result storage and text bytes for the call.
pub(crate) unsafe fn cmd_town_set_text(
    s: &CommandServices,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdTownSetText,
) {
    let CmdTownSetText { town_id, text } = cmd;
    let c = unsafe { Commands::new(s) };
    let Some(t) = c.deity(out, town_id) else {
        return;
    };
    if flags.test(DoCommandFlag::Execute) {
        // SAFETY: The live town and the caller's text for the call.
        unsafe {
            set_town_text(t, text);
        }
        (s.invalidate_view)(town_id.base());
        w::hit(w::TOWN_COMMAND_TEXT);
    }
    (c.cost.zero)(out);
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_growth_command(
    s: &CommandServices,
    out: *mut CommandCost,
    flags: u16,
    id: u16,
    rate: u16,
) {
    let cmd = CmdTownGrowthRate {
        town_id: TownID::from_base(id),
        growth_rate: rate,
    };
    unsafe { cmd_town_growth_rate(s, out, DoCommandFlags::from_base(flags), cmd) };
}
/// Gameplay arguments of `town_cmd.cpp::CmdTownGrowthRate`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdTownGrowthRate {
    pub town_id: TownID,
    pub growth_rate: u16,
}
impl PackCommand for CmdTownGrowthRate {
    const PACKED_SIZE: usize = 4;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u16(self.town_id.base()).write_u16(self.growth_rate);
    }
}
/// `CmdTownGrowthRate`: change the growth rate of the town.
/// # Safety
/// Live command tables and native result storage for the call.
pub(crate) unsafe fn cmd_town_growth_rate(
    s: &CommandServices,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdTownGrowthRate,
) {
    let CmdTownGrowthRate {
        town_id,
        growth_rate: rate,
    } = cmd;
    let c = unsafe { Commands::new(s) };
    let Some(t) = c.deity(out, town_id) else {
        return;
    };
    if flags.test(DoCommandFlag::Execute) {
        c.growth(t).town_growth_rate(town_id, rate);
        (s.invalidate_view)(town_id.base());
        w::hit(w::TOWN_COMMAND_RATE);
    }
    (c.cost.zero)(out);
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_rating_command(
    s: &CommandServices,
    out: *mut CommandCost,
    flags: u16,
    id: u16,
    company: u8,
    rating: i16,
) {
    let cmd = CmdTownRating {
        town_id: TownID::from_base(id),
        company_id: CompanyID::from_base(company),
        rating,
    };
    unsafe { cmd_town_rating(s, out, DoCommandFlags::from_base(flags), cmd) };
}
/// Gameplay arguments of `town_cmd.cpp::CmdTownRating`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdTownRating {
    pub town_id: TownID,
    pub company_id: CompanyID,
    pub rating: i16,
}
impl PackCommand for CmdTownRating {
    const PACKED_SIZE: usize = 5;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u16(self.town_id.base())
            .write_u8(self.company_id.base())
            .write_u16(self.rating.cast_unsigned());
    }
}
/// `CmdTownRating`: change the rating of a company in a town.
/// # Safety
/// Live command tables and native result storage for the call.
pub(crate) unsafe fn cmd_town_rating(
    s: &CommandServices,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdTownRating,
) {
    let CmdTownRating {
        town_id,
        company_id,
        rating,
    } = cmd;

    let c = unsafe { Commands::new(s) };
    let Some(t) = c.deity(out, town_id) else {
        return;
    };
    if !crate::company_base::is_valid_id(c.shared, company_id) {
        c.error(out);
        return;
    }
    let rating = crate::math::clamp(i32::from(rating), RATING_MINIMUM, RATING_MAXIMUM) as i16;
    if flags.test(DoCommandFlag::Execute) {
        // SAFETY: The town record's contract: a live town; field writes, with no callback
        // between.
        unsafe {
            (*t).ratings[usize::from(company_id.base())] = rating;
        }
        invalidate_window_data(
            WindowClass::WC_TOWN_AUTHORITY,
            WindowNumber::from(town_id),
            0,
            false,
        );
        w::hit(w::TOWN_COMMAND_RATING);
    }
    (c.cost.zero)(out);
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_expand_command(
    s: &CommandServices,
    road: *const crate::road_cmd::CommandContext,
    out: *mut CommandCost,
    flags: u16,
    id: u16,
    amount: u32,
    modes: u8,
) {
    let cmd = CmdExpandTown {
        town_id: TownID::from_base(id),
        grow_amount: amount,
        modes: crate::town_type::TownExpandModes::from_base(modes),
    };
    unsafe { cmd_expand_town(s, road, out, DoCommandFlags::from_base(flags), cmd) };
}
/// Gameplay arguments of `town_cmd.cpp::CmdExpandTown`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdExpandTown {
    pub town_id: TownID,
    pub grow_amount: u32,
    pub modes: crate::town_type::TownExpandModes,
}
impl PackCommand for CmdExpandTown {
    const PACKED_SIZE: usize = 7;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u16(self.town_id.base())
            .write_u32(self.grow_amount)
            .write_u8(self.modes.base());
    }
}
/// The tables of one posted `CmdExpandTown`, live for the call.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ExpandTownContext {
    /// The town command table.
    pub(crate) s: *const CommandServices,
    /// The road context the town's roads are built with.
    pub(crate) road: *const crate::road_cmd::CommandContext,
}
/// `Command<CMD_EXPAND_TOWN>::Post`.
impl PostedCommand for CmdExpandTown {
    type Context = ExpandTownContext;
    const CMD: CommandID = CommandID::CMD_EXPAND_TOWN;
    #[expect(unsafe_code, reason = "runs the command over its live tables")]
    fn proc(&self, context: &Self::Context, out: Cost<'_>, flags: DoCommandFlags) {
        // SAFETY: The context's contract, and `out` is the post's live result.
        unsafe { cmd_expand_town(&*context.s, context.road, out.0, flags, *self) };
    }
    fn pack(&self) -> Vec<u8> {
        EndianBufferWriter::from_value(|w| PackCommand::pack(self, w))
    }
}
/// `CmdExpandTown`: expand a town (scenario editor only).
/// # Safety
/// Live command tables, road context and native result storage for the call.
pub(crate) unsafe fn cmd_expand_town(
    s: &CommandServices,
    road: *const crate::road_cmd::CommandContext,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdExpandTown,
) {
    let CmdExpandTown {
        town_id,
        grow_amount: amount,
        modes,
    } = cmd;
    let c = unsafe { Commands::new(s) };
    if (!(unsafe { &*c.f.growth }.environment.editor)()
        && c.current_company() != CompanyID::OWNER_DEITY)
        || modes.none()
    {
        c.error(out);
        return;
    }
    let t = Commands::resolve(town_id);
    if t.is_null() {
        c.error(out);
        return;
    }
    if flags.test(DoCommandFlag::Execute) {
        let mut e = c.growth(t);
        e.road = road;
        e.expand_town(town_id, amount, modes);
        w::hit(w::TOWN_COMMAND_EXPAND);
    }
    (c.cost.zero)(out);
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_delete_command(
    s: &CommandServices,
    out: *mut CommandCost,
    flags: u16,
    id: u16,
) {
    let cmd = CmdDeleteTown {
        town_id: TownID::from_base(id),
    };
    unsafe { cmd_delete_town(s, out, DoCommandFlags::from_base(flags), cmd) };
}
/// Gameplay arguments of `town_cmd.cpp::CmdDeleteTown`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdDeleteTown {
    pub town_id: TownID,
}
/// `CmdDeleteTown`: delete a town (scenario editor or worldgen only).
/// # Safety
/// Live command tables and native result storage for the call.
pub(crate) unsafe fn cmd_delete_town(
    s: &CommandServices,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdDeleteTown,
) {
    let c = unsafe { Commands::new(s) };
    let growth = unsafe { &*c.f.growth };
    if !(growth.environment.editor)() && !crate::genworld::generating() {
        c.error(out);
        return;
    }
    let t = Commands::resolve(cmd.town_id);
    if t.is_null() {
        c.error(out);
        return;
    }
    c.delete_town(out, flags, t);
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_action(
    s: &CommandServices,
    out: *mut CommandCost,
    flags: u16,
    id: u16,
    action: u8,
) {
    let cmd = CmdDoTownAction {
        town_id: TownID::from_base(id),
        action: TownAction::from_underlying(action),
    };
    unsafe { cmd_do_town_action(s, out, DoCommandFlags::from_base(flags), cmd) };
}
/// Gameplay arguments of `town_cmd.cpp::CmdDoTownAction`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdDoTownAction {
    pub town_id: TownID,
    pub action: TownAction,
}
impl PackCommand for CmdDoTownAction {
    const PACKED_SIZE: usize = 3;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u16(self.town_id.base())
            .write_u8(self.action.to_underlying());
    }
}
/// Do a town action (`CmdDoTownAction`). This performs an action such as advertising,
/// building a statue, funding buildings, but also bribing the town-council.
/// # Safety
/// Live command tables and native result storage for the call.
pub(crate) unsafe fn cmd_do_town_action(
    s: &CommandServices,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdDoTownAction,
) {
    let CmdDoTownAction { town_id, action } = cmd;
    let c = unsafe { Commands::new(s) };
    let t = Commands::resolve(town_id);
    if t.is_null()
        || action.to_underlying() >= TownAction::End.to_underlying()
        || !c
            .get_mask_of_town_actions(c.current_company(), t)
            .test(action)
    {
        c.error(out);
        return;
    }
    let price = crate::company::price(crate::economy_type::Price::PR_TOWN_ACTION)
        .saturating_mul(i64::from(get_town_action_cost(action)))
        >> 8;
    if !c.town_action(t, out, flags, action) {
        return;
    }
    if flags.test(DoCommandFlag::Execute) {
        crate::window_func::set_window_dirty(
            WindowClass::WC_TOWN_AUTHORITY,
            WindowNumber::from(town_id),
        );
        w::hit(w::TOWN_COMMAND_ACTION);
    }
    (c.cost.expense_money)(
        out,
        crate::economy_type::ExpensesType::EXPENSES_OTHER.to_underlying(),
        price,
    );
}
impl Commands<'_> {
    /// Original `_town_action_proc` dispatch; return false after writing an error.
    fn town_action(
        &self,
        t: *mut Town,
        out: *mut CommandCost,
        flags: DoCommandFlags,
        action: TownAction,
    ) -> bool {
        let execute = flags.test(DoCommandFlag::Execute);
        match action {
            // Perform the "small/medium/large advertising campaign" town action
            // (`TownActionAdvertiseSmall`, `...Medium`, `...Large`).
            TownAction::AdvertiseSmall
            | TownAction::AdvertiseMedium
            | TownAction::AdvertiseLarge => {
                if execute {
                    crate::station::spatial::modify_station_rating_around(
                        self.shared,
                        // SAFETY: The town record's contract: a live town; one field-sized
                        // read.
                        unsafe { super::position(t) },
                        self.current_company(),
                        [0x40, 0x70, 0xA0][usize::from(action.to_underlying())],
                        [10, 15, 20][usize::from(action.to_underlying())],
                    );
                }
            }
            // Perform the "local road reconstruction" town action (`TownActionRoadRebuild`).
            TownAction::RoadRebuild => {
                // Check if the company is allowed to fund new roads.
                if !(self.s.fund_roads)() {
                    self.error(out);
                    return false;
                }
                if execute {
                    // SAFETY: The town record's contract: a live town; field writes, with no
                    // callback between.
                    unsafe {
                        (*t).road_build_months = 6;
                    }

                    town_action_road_rebuild_news(
                        self.using_wallclock_units(),
                        CompanyID::from_base((self.shared.current_company)()),
                        super::index(t),
                    );
                }
            }
            TownAction::BuildStatue => {
                if !self.town_action_build_statue(t, out, flags) {
                    return false;
                }
            }
            // Perform the "fund new buildings" town action (`TownActionFundBuildings`).
            TownAction::FundBuildings => {
                // Check if it's allowed to buy the rights.
                if !(self.s.fund_buildings)() {
                    self.error(out);
                    return false;
                }
                if execute {
                    self.growth(t).town_action_fund_buildings(super::index(t));
                    crate::window_func::set_window_dirty(
                        WindowClass::WC_TOWN_VIEW,
                        WindowNumber::from(super::index(t)),
                    );
                }
            }
            // Perform the "buy exclusive transport rights" town action (`TownActionBuyRights`).
            TownAction::BuyRights => {
                // Check if it's allowed to buy the rights.
                // SAFETY: The town record's contract: a live town; one field-sized read.
                if !(self.s.exclusive_rights)() || unsafe { (*t).exclusivity } != CompanyID::Invalid
                {
                    self.error(out);
                    return false;
                }
                if execute {
                    // SAFETY: The town record's contract: a live town; field writes, with no
                    // callback between.
                    unsafe {
                        (*t).exclusive_counter = 12;
                        (*t).exclusivity = self.current_company();
                    }
                    crate::station::spatial::modify_station_rating_around(
                        self.shared,
                        // SAFETY: The town record's contract: a live town; one field-sized
                        // read.
                        unsafe { super::position(t) },
                        self.current_company(),
                        130,
                        17,
                    );
                    set_window_classes_dirty(WindowClass::WC_STATION_VIEW);
                    /* Spawn news message */
                    let current = CompanyID::from_base((self.shared.current_company)());
                    // SAFETY: The process-lifetime command and company tables.
                    let company = unsafe { &*((*self.f.command).company)() };
                    town_action_buy_rights_news(
                        self.using_wallclock_units(),
                        crate::company::CompanyRef::get(company, current),
                        current,
                        super::index(t),
                    );
                }
            }
            // `TownAction::Bribe`, the last entry of `_town_action_proc`; the bounds check
            // above leaves no other value.
            _ => {
                if execute {
                    self.town_action_bribe(t);
                }
            }
        }
        true
    }
}
/// `Town::~Town`: clean up a town and everything that refers to it. Cleaning the
/// pool does not run it.
/// # Safety
/// `t` is the live town being destroyed; the command tables are live.
pub(super) unsafe fn town_destruct(s: &CommandServices, t: *mut Town) {
    let c = unsafe { Commands::new(s) };
    /* Delete town authority window
     * and remove from list of sorted towns */
    close_window_by_id(
        WindowClass::WC_TOWN_VIEW,
        WindowNumber::from(super::index(t)),
        true,
        0,
    );
    close_window_by_id(
        WindowClass::WC_TOWN_CARGO_GRAPH,
        WindowNumber::from(super::index(t)),
        true,
        0,
    );
    if s.assertions {
        // Check no industry is related to us.
        for i in crate::industry::INDUSTRY_POOL.iter() {
            native_check!(crate::industry::town(i) != t);
        }
        // ... and no object is related to us.
        for o in crate::object_base::iterate_objects() {
            native_check!(o.town() != t);
        }
        // Check no tile is related to us.
        for tile in crate::map_func::Map::iterate(c.map_size()) {
            match c.tile_type(tile) {
                TileType::MP_HOUSE => {
                    native_check!(c.world().get_town_index(tile) != super::index(t));
                }
                TileType::MP_ROAD => native_check!(
                    !c.town_owned_road(tile) || c.world().get_town_index(tile) != super::index(t)
                ),
                TileType::MP_TUNNELBRIDGE => {
                    native_check!(!c.test_town_owns_bridge(tile, t));
                }
                _ => {}
            }
        }
    }
    // Clear the persistent storage list.
    // SAFETY: The live town; each load ends before the storage's deletion, and the table's
    // storages are process-lifetime tables.
    unsafe {
        let delete_storage = (*c.shared).sprite_groups().storage().delete_storage;
        let (list, count) = crate::industrytype::NativeVec::raw_parts(&raw const (*t).psa_list);
        for index in 0..count {
            delete_storage(*list.add(index));
        }
        (*t).psa_list.clear();
    }
    // SAFETY: The canonical subsidy owner table outlives the synchronous call.
    unsafe { &*s.subsidies }.delete_with(crate::source_type::Source::town(super::index(t)));
    delete_newgrf_inspect_window(
        GrfSpecFeature::GSF_FAKE_TOWNS,
        u32::from(super::index(t).base()),
    );
    crate::cargo_storage::CargoPacket::invalidate_all_from_source(
        crate::source_type::Source::town(super::index(t)),
    );
    (unsafe { &*(*s.founding).shared }.screen_dirty)();
    w::hit(w::TOWN_COMMAND_DESTRUCT);
}
/// `Town::PostDestructor`: invalidate the caches that refer to the removed town.
/// # Safety
/// The command tables are live; the town has left the pool.
pub(super) unsafe fn town_post_destructor(s: &CommandServices) {
    // Invalidating the nearest town cache has to be done after removing the item from the pool.
    let c = unsafe { Commands::new(s) };
    (c.f.directory_rebuild)();
    // SAFETY: Road owner tables live for this call, and no town borrow exists after pool removal.
    unsafe {
        crate::road_cmd::update_nearest_town_for_road_tiles(&*(c.shared.road_commands)(), false);
    }
    // Give objects a new home!
    for o in crate::object_base::iterate_objects() {
        if o.town().is_null() {
            let closest = crate::town::spatial::calc_closest_town_from_tile(
                c.shared,
                o.location_tile(),
                u32::MAX,
            );
            o.set_town(closest.cast_mut());
            w::hit(w::TOWN_COMMAND_OBJECT_REHOME);
        }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDTownCommandServices" ["probe"] => crate::town::commands::CommandServices {
        founding,
        objects,
        subsidies,
        fund_roads,
        fund_buildings,
        exclusive_rights,
        bribe,
        invalidate_view,
        clock,
        local_company,
        remove_town_sign,
        assertions,
    };
}

/// The tables a town's deletion reads.
#[cfg(test)]
pub(super) mod fixture {
    use super::{CommandServices, FoundingServices, Services};
    use crate::test_kit::leak;
    use crate::test_tables::{self as tables, unreachable0, unreachable1, unreachable2};
    use std::cell::Cell;
    use std::ptr;

    thread_local! {
        static ROAD: Cell<*const crate::road_cmd::RoadCommandServices> =
            const { Cell::new(ptr::null()) };
        static GROUPS: Cell<*const crate::newgrf_spritegroup::Services> =
            const { Cell::new(ptr::null()) };
    }
    /// The sprite-group table of the last [`deletion_commands`], over its storage table.
    pub(in crate::town) extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services
    {
        GROUPS.get()
    }
    /// The road command table of the last [`deletion_commands`].
    pub(in crate::town) extern "C" fn road_commands() -> *const crate::road_cmd::RoadCommandServices
    {
        ROAD.get()
    }

    /// The town command table over the map of `shared`, with `PostDestructor`'s first call and
    /// `delete` of a storage.
    /// Every table is leaked.
    pub(in crate::town) fn deletion_commands(
        shared: &Services,
        directory_rebuild: extern "C" fn(),
        delete_storage: extern "C" fn(*mut crate::newgrf_storage::PersistentStorage),
    ) -> &'static CommandServices {
        GROUPS.set(leak(crate::newgrf_spritegroup::TEST_TABLE.with_storage(
            leak(crate::newgrf_storage::Services {
                delete_storage,
                ..crate::newgrf_storage::Services::TEST_TABLE
            }),
        )));
        let shared = leak(Services {
            road_commands,
            screen_dirty: tables::noop0,
            sprite_groups,
            ..*shared
        });
        let growth = leak(tables::TOWN_LEAVES);
        let cost = leak(tables::COMMAND_COSTS);
        let rail = leak(crate::rail_cmd::RailCommandServices {
            shared,
            cost,
            command: leak(tables::COMMANDS),
            train: leak(tables::TRAIN_LEAVES),
            crossing_with_competitor: unreachable0,
        });
        ROAD.set(leak(crate::road_cmd::RoadCommandServices {
            rail_commands: rail,
            ..crate::road_cmd::RoadCommandServices::TEST_TABLE
        }));
        let founding = leak(FoundingServices {
            shared,
            growth,
            cost,
            initial_city_size: unreachable0,
            custom_number: unreachable0,
            directory_rebuild,
            assert_random_context: unreachable0,
            initialize_cost: unreachable2,
            command: ptr::null(),
            commands: unreachable0,
            money_deficit: unreachable2,
            exchange_generating: unreachable1,
            update_station_coords: unreachable0,
            set_progress: unreachable2,
            increase_progress: unreachable1,
            random: ptr::null_mut(),
        });
        leak(CommandServices {
            founding,
            objects: ptr::null(),
            subsidies: leak(tables::SUBSIDY),
            fund_roads: unreachable0,
            fund_buildings: unreachable0,
            exclusive_rights: unreachable0,
            bribe: unreachable0,
            invalidate_view: unreachable1,
            clock: ptr::null(),
            local_company: unreachable0,
            remove_town_sign: unreachable1,
            assertions: true,
        })
    }
}

#[cfg(test)]
mod news_tests {
    use super::{CompanyID, TownID, town_action_buy_rights_news, town_action_road_rebuild_news};
    use crate::news_func::testing::{
        Effect, Param, company, company_news_name, encoded, formatted, take,
    };
    use crate::news_type::{AdviceType, NewsFlags, NewsReference, NewsStyle, NewsType};
    use crate::script_event_types::ScriptEvent;
    use crate::table::strings::{
        STR_COMPANY_NAME, STR_NEWS_EXCLUSIVE_RIGHTS_DESCRIPTION_MINUTES,
        STR_NEWS_EXCLUSIVE_RIGHTS_DESCRIPTION_MONTHS, STR_NEWS_EXCLUSIVE_RIGHTS_TITLE,
        STR_NEWS_ROAD_REBUILDING_MINUTES, STR_NEWS_ROAD_REBUILDING_MONTHS,
    };

    fn news(headline: Vec<u8>, style: NewsStyle, data: Option<Vec<u8>>) -> Effect {
        Effect::News {
            headline,
            r#type: NewsType::General,
            style,
            flags: NewsFlags::default(),
            ref1: NewsReference::Town(TownID::from_base(7)),
            ref2: NewsReference::None,
            data,
            advice_type: AdviceType::Invalid,
        }
    }

    /// `TownActionRoadRebuild`: the company name, then the minutes or months headline with
    /// the town and the name, a general news item for the town, and the AI and game events.
    #[test]
    fn road_rebuild_follows_the_original() {
        take();
        for (minutes, id) in [
            (true, STR_NEWS_ROAD_REBUILDING_MINUTES.base()),
            (false, STR_NEWS_ROAD_REBUILDING_MONTHS.base()),
        ] {
            town_action_road_rebuild_news(minutes, CompanyID::from_base(2), TownID::from_base(7));
            let name = formatted(STR_COMPANY_NAME.base(), &[2]);
            let event =
                ScriptEvent::road_reconstruction(CompanyID::from_base(2), TownID::from_base(7));
            assert_eq!(
                take(),
                [
                    Effect::GetString(STR_COMPANY_NAME.base(), vec![2]),
                    news(
                        encoded(id, &[Param::N(7), Param::S(&name)]),
                        NewsStyle::Normal,
                        None
                    ),
                    Effect::ScriptEventNew(event),
                    Effect::ScriptEventNew(event),
                ]
            );
        }
    }

    /// `TownActionBuyRights`: the `CompanyNewsInformation` of the current company with the
    /// rights title, the minutes or months headline with the town and its stored company
    /// name, a company-style news item that owns the data, and the AI and game events.
    #[test]
    fn buy_rights_follows_the_original() {
        take();
        for (minutes, id) in [
            (true, STR_NEWS_EXCLUSIVE_RIGHTS_DESCRIPTION_MINUTES.base()),
            (false, STR_NEWS_EXCLUSIVE_RIGHTS_DESCRIPTION_MONTHS.base()),
        ] {
            // Company 3's record, whose shell is the news recorder's handle `company(3)`.
            let c = crate::test_kit::TestCompanies::new()
                .leak()
                .add(CompanyID::from_base(3), |_| {});
            town_action_buy_rights_news(minutes, c, CompanyID::from_base(3), TownID::from_base(7));
            let name = company_news_name(company(3));
            let event = ScriptEvent::exclusive_transport_rights(
                CompanyID::from_base(3),
                TownID::from_base(7),
            );
            assert_eq!(
                take(),
                [
                    Effect::CompanyNewsInformation(
                        STR_NEWS_EXCLUSIVE_RIGHTS_TITLE.base(),
                        company(3),
                        std::ptr::null()
                    ),
                    news(
                        encoded(id, &[Param::N(7), Param::S(&name)]),
                        NewsStyle::Company,
                        Some(name.clone())
                    ),
                    Effect::ScriptEventNew(event),
                    Effect::ScriptEventNew(event),
                ]
            );
        }
    }
}
