/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `subsidy.cpp`: route searches, expiry and delivery awards over the pool of
//! [`crate::subsidy_base`], under its contract. Script events enqueue without entering a VM.
//! Source arithmetic keeps its narrowing and wrapping.
#![allow(
    unsafe_code,
    missing_docs,
    clippy::missing_safety_doc,
    clippy::cast_possible_truncation,
    clippy::comparison_chain,
    clippy::if_not_else
)]
use crate::base_station_base::{BaseStation, Station};
use crate::cargo_type::{CargoArray, CargoType, CargoTypes, is_valid_cargo_type};
use crate::cargotype::{TownProductionEffect, cargo_spec_get};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::{CompanyID, Owner};
use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::industry::INDUSTRY_POOL;
use crate::industry_type::IndustryID;
use crate::linkgraph_type::DistributionType;
use crate::news_func::{AddNewsItemArgs, add_news_item};
use crate::news_type::{NewsFlags, NewsStyle, NewsType};
use crate::script_event_types::ScriptEvent;
use crate::script_object::PackCommand;
use crate::services_assert::native_assert;
use crate::source_type::{Source, SourceType};
use crate::station_type::StationID;
use crate::strings_func::{get_encoded_string, get_string};
use crate::strings_type::StringParameterData::{self, Integer};
use crate::strings_type::{EncodedString, StringID};
use crate::subsidy_type::{PartOfSubsidy, PartsOfSubsidy};
use crate::table::strings::{
    STR_COMPANY_NAME, STR_NEWS_OFFER_OF_SUBSIDY_EXPIRED, STR_NEWS_SERVICE_SUBSIDY_AWARDED_HALF,
    STR_NEWS_SERVICE_SUBSIDY_OFFERED, STR_NEWS_SUBSIDY_WITHDRAWN_SERVICE,
};
use crate::tile_type::TileIndex;
use crate::tile_type::TileType;
use crate::town::Town;
use crate::town::record::TOWN_POOL;
use crate::town_type::TownID;
use crate::{industry, services::Services as Shared, town};
use crate::{
    subsidy_base::{
        SUBSIDY_CARGO_MIN_POPULATION, SUBSIDY_MAX_DISTANCE, SUBSIDY_MAX_PCT_TRANSPORTED,
        SUBSIDY_OFFER_MONTHS, SUBSIDY_PAX_MIN_POPULATION, SUBSIDY_POOL, SUBSIDY_TOWN_CARGO_RADIUS,
        Subsidy,
    },
    timer_game_calendar::CalendarTime,
};
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Cargo {
    pub data: *mut u32,
}
#[repr(C)]
pub struct Services {
    pub shared: *const crate::services::Services,
    pub town: *const crate::town::Leaves,
    pub industry: *const crate::industry::Services,
    pub duration: extern "C" fn() -> u16,
    /// `_settings_game.difficulty.subsidy_multiplier`.
    pub multiplier: extern "C" fn() -> u8,
    pub manual_pax: extern "C" fn() -> bool,
    pub any_manual: extern "C" fn() -> bool,
    pub dirty: extern "C" fn(),
}
/// `Industry::Get(index)->part_of_subsidy`.
fn industry_part_of_subsidy(index: IndustryID) -> PartsOfSubsidy {
    // SAFETY: A live industry; one field-sized read.
    unsafe { (*INDUSTRY_POOL.get(index)).part_of_subsidy }
}
/// `Town::Get(index)->cache.part_of_subsidy`.
#[expect(unsafe_code, reason = "one field-sized load of the live town")]
fn town_part_of_subsidy(index: TownID) -> PartsOfSubsidy {
    // SAFETY: A live town; one field-sized read.
    unsafe { (*TOWN_POOL.get(index)).cache.part_of_subsidy }
}
impl Services {
    /// `_settings_game.linkgraph.GetDistributionType(cargo_type) == DT_MANUAL`.
    fn manual(&self, cargo_type: CargoType) -> bool {
        self.shared().settings().distribution_type(cargo_type) == DistributionType::DT_MANUAL
    }
    /// `cs->name, src.GetFormat(), src.id, dst.GetFormat(), dst.id`, the route parameters of
    /// every subsidy headline.
    fn route_parameters(
        cargo_type: CargoType,
        src: Source,
        dst: Source,
    ) -> [StringParameterData<'static>; 5] {
        [
            Integer(u64::from(cargo_spec_get(cargo_type).name().base())),
            Integer(u64::from(src.get_format().base())),
            Integer(u64::from(src.id.base())),
            Integer(u64::from(dst.get_format().base())),
            Integer(u64::from(dst.id.base())),
        ]
    }
    /// `AddNewsItem(headline, NewsType::Subsidies, NewsStyle::Normal, {},
    /// src.GetNewsReference(), dst.GetNewsReference())`.
    fn add_news_item(headline: &EncodedString, src: Source, dst: Source) {
        add_news_item(&AddNewsItemArgs {
            ref1: src.get_news_reference().record(),
            ref2: dst.get_news_reference().record(),
            ..AddNewsItemArgs::new(
                headline,
                NewsType::Subsidies,
                NewsStyle::Normal,
                NewsFlags::default(),
            )
        });
    }
    pub(crate) fn shared(&self) -> &Shared {
        unsafe { &*self.shared }
    }
    fn industry(&self) -> &industry::Services {
        unsafe { &*self.industry }
    }
    /// The `Town::xy` or `Industry::location.tile` of a source, as `CheckSubsidyDistance`
    /// reads it.
    fn source_tile(source: Source) -> TileIndex {
        // SAFETY: The live town or industry the source names; one field-sized load.
        unsafe {
            if source.r#type == SourceType::Town {
                town::position(TOWN_POOL.get(source.to_town_id()))
            } else {
                industry::location_tile(INDUSTRY_POOL.get(source.to_industry_id()))
            }
        }
    }
    /// Sets a flag indicating that given town/industry is part of subsidised route.
    fn set_part_of_subsidy_flag(source: Source, flag: PartOfSubsidy) {
        match source.r#type {
            SourceType::Industry => {
                let i = INDUSTRY_POOL.get(source.to_industry_id());
                // SAFETY: A live industry; one field-sized load and store.
                unsafe {
                    (*i).part_of_subsidy = (*i)
                        .part_of_subsidy
                        .with(PartsOfSubsidy::from_element(flag));
                }
            }
            SourceType::Town => {
                let t = TOWN_POOL.get(source.to_town_id());
                // SAFETY: A live town; one field-sized load and store.
                unsafe {
                    (*t).cache.part_of_subsidy = (*t)
                        .cache
                        .part_of_subsidy
                        .with(PartsOfSubsidy::from_element(flag));
                }
            }
            _ => crate::services_assert::not_reached(),
        }
    }
    /// `i->part_of_subsidy.Test(flag)` or `t->cache.part_of_subsidy.Test(flag)` of `source`.
    fn has_part_of_subsidy_flag(source: Source, flag: PartOfSubsidy) -> bool {
        match source.r#type {
            SourceType::Industry => industry_part_of_subsidy(source.to_industry_id()).test(flag),
            SourceType::Town => town_part_of_subsidy(source.to_town_id()).test(flag),
            _ => crate::services_assert::not_reached(),
        }
    }
    /// The `DistanceManhattan(tile_src, tile_dst) <= SUBSIDY_MAX_DISTANCE` test.
    fn within_subsidy_distance(&self, tile_src: TileIndex, tile_dst: TileIndex) -> bool {
        let map = self.shared().map();
        map.distance_manhattan(tile_src, tile_dst) <= SUBSIDY_MAX_DISTANCE
    }
    /// Checks if the source and destination of a subsidy are inside the distance limit.
    fn check_subsidy_distance(&self, src: Source, dst: Source) -> bool {
        self.within_subsidy_distance(Self::source_tile(src), Self::source_tile(dst))
    }
    /// Perform a full rebuild of the subsidies cache.
    fn rebuild_subsidised_source_and_destination_cache() {
        for t in TOWN_POOL.iter() {
            // SAFETY: A live town; one field-sized store.
            unsafe { (*t).cache.part_of_subsidy = PartsOfSubsidy::EMPTY };
        }
        for i in INDUSTRY_POOL.iter() {
            // SAFETY: A live industry; one field-sized store.
            unsafe { (*i).part_of_subsidy = PartsOfSubsidy::EMPTY };
        }
        for s in SUBSIDY_POOL.iter() {
            // SAFETY: A live subsidy; field-sized reads.
            let (src, dst) = unsafe { ((*s).src, (*s).dst) };
            Self::set_part_of_subsidy_flag(src, PartOfSubsidy::Source);
            Self::set_part_of_subsidy_flag(dst, PartOfSubsidy::Destination);
        }
    }
    /// Check whether a specific subsidy already exists.
    fn check_subsidy_duplicate(cargo: CargoType, src: Source, dst: Source) -> bool {
        SUBSIDY_POOL.iter().any(|s| {
            // SAFETY: A live subsidy; the borrow ends with the comparison.
            let s = unsafe { &*s };
            s.cargo_type == cargo && s.src == src && s.dst == dst
        })
    }
    /// Creates a subsidy with the given parameters.
    fn create_subsidy(&self, cargo_type: CargoType, src: Source, dst: Source) {
        let s = SUBSIDY_POOL.allocate(self.shared(), |index| Subsidy {
            cargo_type,
            remaining: SUBSIDY_OFFER_MONTHS,
            src,
            dst,
            ..Subsidy::new(index)
        });
        // SAFETY: The new subsidy; one field-sized read.
        let id = unsafe { (*s).index };
        let headline = get_encoded_string(STR_NEWS_SERVICE_SUBSIDY_OFFERED, &{
            let [name, src_format, src_id, dst_format, dst_id] =
                Self::route_parameters(cargo_type, src, dst);
            let duration = Integer(u64::from((self.duration)()));
            [name, src_format, src_id, dst_format, dst_id, duration]
        });
        Self::add_news_item(&headline, src, dst);
        Self::set_part_of_subsidy_flag(src, PartOfSubsidy::Source);
        Self::set_part_of_subsidy_flag(dst, PartOfSubsidy::Destination);
        crate::ai::broadcast_new_event(&ScriptEvent::subsidy_offer(id), CompanyID::Invalid);
        crate::game::new_event(&ScriptEvent::subsidy_offer(id));
        (self.dirty)();
        crate::witness::hit(crate::witness::SUBSIDY_CREATE);
    }
    /// Marks subsidy as awarded, creates news and AI event
    #[allow(
        clippy::cast_sign_loss,
        reason = "the int months are stored into the uint16_t remaining"
    )]
    fn award_to(&self, s: *mut Subsidy, company: CompanyID) {
        // This private callee is reached after the original IsAwarded test.
        // SAFETY: A live subsidy; one field-sized store.
        unsafe { (*s).awarded = company };
        let remaining = i32::from((self.duration)()) * CalendarTime::MONTHS_IN_YEAR;
        // SAFETY: As above.
        unsafe { (*s).remaining = remaining as u16 };
        let company_name = get_string(STR_COMPANY_NAME, [Integer(u64::from(company.base()))]);

        /* Add a news item */
        // SAFETY: The live subsidy; field-sized reads.
        let (id, cargo_type, src, dst) =
            unsafe { ((*s).index, (*s).cargo_type, (*s).src, (*s).dst) };
        let [name, src_format, src_id, dst_format, dst_id] =
            Self::route_parameters(cargo_type, src, dst);
        let duration = Integer(u64::from((self.duration)()));
        let parameters = [
            StringParameterData::String(&company_name),
            name,
            src_format,
            src_id,
            dst_format,
            dst_id,
            duration,
        ];
        let headline = get_encoded_string(
            StringID::from_base(
                STR_NEWS_SERVICE_SUBSIDY_AWARDED_HALF
                    .base()
                    .wrapping_add(u32::from((self.multiplier)())),
            ),
            &parameters,
        );
        Self::add_news_item(&headline, src, dst);
        crate::ai::broadcast_new_event(&ScriptEvent::subsidy_awarded(id), CompanyID::Invalid);
        crate::game::new_event(&ScriptEvent::subsidy_awarded(id));
        (self.dirty)();
        crate::witness::hit(crate::witness::SUBSIDY_AWARD);
    }
    /// Tries to create a passenger subsidy between two towns.
    fn find_subsidy_passenger_route(&self) -> bool {
        if !SUBSIDY_POOL.can_allocate(1) {
            return false;
        }
        // Pick a random TPE_PASSENGER type
        let passengers =
            crate::cargo_registry::town_production_cargoes(TownProductionEffect::TPE_PASSENGERS);
        let r = self.shared().random_range(passengers.len() as u32);
        let cargo_type = passengers.get(r as usize).index();
        let src = town::spatial::get_random_town(unsafe { &*self.shared });
        // SAFETY: A random town is live, as the original reads it unchecked; field reads.
        if unsafe {
            town::population(src) < SUBSIDY_PAX_MIN_POPULATION
                || town::get_percent_transported(src, cargo_type) > SUBSIDY_MAX_PCT_TRANSPORTED
        } {
            return false;
        }
        let dst = town::spatial::get_random_town(unsafe { &*self.shared });
        // SAFETY: As for `src`.
        if unsafe { town::population(dst) < SUBSIDY_PAX_MIN_POPULATION } || src == dst {
            return false;
        }
        let a = Source::town(town::index(src));
        let b = Source::town(town::index(dst));
        // SAFETY: The live town picked above; one field-sized read.
        let from = unsafe { town::position(src) };
        // SAFETY: The live town picked above; one field-sized read.
        let to = unsafe { town::position(dst) };
        if !self.within_subsidy_distance(from, to)
            || Self::check_subsidy_duplicate(cargo_type, a, b)
        {
            return false;
        }
        self.create_subsidy(cargo_type, a, b);
        true
    }
    /// Adds the produced (`AddProducedCargo`) or accepted (`AddAcceptedCargo`) cargo of the
    /// houses in `TileArea(xy, 1, 1).Expand(SUBSIDY_TOWN_CARGO_RADIUS)` to a fresh
    /// `CargoArray`.
    fn scan(&self, scratch: Cargo, t: *const Town, accepted: bool) {
        for c in 0..usize::from(CargoType::NUM_CARGO.base()) {
            // SAFETY: Native outer frame owns one actual CargoArray and exposes its
            // own data() address. Only immediate scalar accesses cross that view.
            unsafe {
                scratch.data.add(c).write(0);
            }
        }
        let shared = self.shared();
        // SAFETY: The town record's contract: a live town; one field-sized read.
        let xy = unsafe { town::position(t) };
        let world = crate::map_func::World::new(shared);
        let map = world.dimensions;
        let mut area = crate::tilearea::TileArea {
            tile: xy,
            w: 1,
            h: 1,
        };
        area.expand(SUBSIDY_TOWN_CARGO_RADIUS, map, world.size_y());
        for tile in area.tiles(map) {
            if !world.is_tile_type(tile, TileType::MP_HOUSE) {
                continue;
            }
            // SAFETY: The loop's house tile, the outer frame's array and the live tables.
            unsafe {
                if accepted {
                    let mut always = CargoTypes::from_base(0);
                    town::house::add_accepted_cargo_of_house(
                        self.town,
                        self.shared,
                        tile,
                        world.get_house_type(tile),
                        town::record::get_by_tile(&world, tile),
                        &mut *scratch.data.cast::<CargoArray>(),
                        &mut always,
                    );
                } else {
                    town::house::add_produced_cargo_town(
                        self.town,
                        self.shared,
                        tile,
                        &mut *scratch.data.cast::<CargoArray>(),
                    );
                }
            }
        }
    }

    /// Tries to create a cargo subsidy with a town as source.
    fn find_subsidy_town_cargo_route(&self, scratch: Cargo) -> bool {
        if !SUBSIDY_POOL.can_allocate(1) {
            return false;
        }
        // Select a random town.
        let src = town::spatial::get_random_town(unsafe { &*self.shared });
        // SAFETY: A random town is live, as the original reads it unchecked; one field-sized
        // read.
        if unsafe { town::population(src) < SUBSIDY_CARGO_MIN_POPULATION } {
            return false;
        }
        // Calculate the produced cargo of houses around town center.
        self.scan(scratch, src, false);
        // Passenger subsidies are not handled here.
        let passengers =
            crate::cargo_registry::town_production_cargoes(TownProductionEffect::TPE_PASSENGERS);
        for index in 0..passengers.len() {
            let cargo = passengers.get(index).index();
            unsafe {
                scratch.data.add(usize::from(cargo.base())).write(0);
            }
        }
        let count = unsafe { crate::cargo_type::cargo_array_count(scratch.data) };
        // No cargo produced at all?
        if count == 0 {
            return false;
        }
        // Choose a random cargo that is produced in the town.
        let mut cargo_number = self.shared().random_range(count);
        let mut cargo_type = CargoType::from_base(0);
        while cargo_type < CargoType::NUM_CARGO {
            if unsafe { scratch.data.add(usize::from(cargo_type.base())).read() > 0 } {
                if cargo_number == 0 {
                    break;
                }
                cargo_number -= 1;
            }
            cargo_type = CargoType::from_base(cargo_type.base() + 1);
        }
        // Avoid using invalid NewGRF cargoes.
        if !cargo_spec_get(cargo_type).is_valid() || !self.manual(cargo_type) {
            return false;
        }
        // Quit if the percentage transported is large enough.
        // SAFETY: The live town picked above; the call reads its rows only.
        if unsafe { town::get_percent_transported(src, cargo_type) > SUBSIDY_MAX_PCT_TRANSPORTED } {
            return false;
        }
        self.find_subsidy_cargo_destination(scratch, cargo_type, Source::town(town::index(src)))
    }
    /// Tries to create a cargo subsidy with an industry as source.
    fn find_subsidy_industry_cargo_route(&self, scratch: Cargo) -> bool {
        if !SUBSIDY_POOL.can_allocate(1) {
            return false;
        }
        // Select a random industry.
        let Some(src_ind) = industry::random_industry(self.industry()) else {
            return false;
        };
        // Randomize cargo type
        // SAFETY: A live industry under the game-state mutex; the callee keeps no reference to
        // it.
        let num_cargos = unsafe { industry::subsidy_produced_count(src_ind) };
        if num_cargos == 0 {
            return false; // industry produces nothing
        }
        let cargo_num = self.shared().random_range(num_cargos);
        // SAFETY: A live industry under the game-state mutex; the callee keeps no reference to
        // it.
        let slot = unsafe { industry::subsidy_produced_slot(src_ind, cargo_num) };
        let world = crate::map_func::World::new(self.shared());
        native_assert!(world.assertions() => slot.is_some()); // indicates loop didn't end as intended

        // Past a returning assertion the original reads past the end; stop natively.
        let Some(slot) = slot else {
            crate::services_assert::not_reached()
        };
        // SAFETY: A live industry under the game-state mutex; the callee keeps no reference to
        // it.
        let (cargo_type, trans, total) = unsafe { industry::subsidy_produced(src_ind, slot) };
        // Quit if no production in this industry
        // or if the pct transported is already large enough
        // or if the cargo is automatically distributed
        if total == 0
            || trans > SUBSIDY_MAX_PCT_TRANSPORTED
            || !is_valid_cargo_type(cargo_type)
            || !self.manual(cargo_type)
        {
            return false;
        }
        self.find_subsidy_cargo_destination(
            scratch,
            cargo_type,
            Source::industry(industry::industry_index(src_ind)),
        )
    }
    /// Tries to find a suitable destination for the given source and cargo.
    fn find_subsidy_cargo_destination(
        &self,
        scratch: Cargo,
        cargo_type: CargoType,
        src: Source,
    ) -> bool {
        // Choose a random destination.
        let dst = if crate::random_func::chance16_i(1, 2, self.shared().random()) {
            // Select a random town.
            let dst_town = town::spatial::get_random_town(unsafe { &*self.shared });
            // Calculate cargo acceptance of houses around town center.
            self.scan(scratch, dst_town, true);
            // Check if the town can accept this cargo.
            if unsafe { scratch.data.add(usize::from(cargo_type.base())).read() < 8 } {
                return false;
            }
            Source::town(town::index(dst_town))
        } else {
            // Select a random industry.
            let Some(dst_ind) = industry::random_industry(self.industry()) else {
                return false;
            };
            // The industry must accept the cargo
            // SAFETY: A live industry under the game-state mutex; the callee keeps no reference
            // to it.
            if !unsafe { industry::subsidy_accepts(dst_ind, cargo_type) } {
                return false;
            }
            Source::industry(industry::industry_index(dst_ind))
        };
        // Check that the source and the destination are not the same.
        if src == dst {
            return false;
        }
        // Check distance between source and destination.
        if !self.check_subsidy_distance(src, dst) {
            return false;
        }
        // Avoid duplicate subsidies.
        if Self::check_subsidy_duplicate(cargo_type, src, dst) {
            return false;
        }
        self.create_subsidy(cargo_type, src, dst);
        true
    }
}

impl Services {
    /// `_economy_subsidies_monthly`: perform the economy monthly update of open subsidies, and
    /// try to create a new one.
    pub(crate) fn monthly(&self, scratch: Cargo) {
        let mut modified = false;
        for s in SUBSIDY_POOL.iter() {
            // SAFETY: A live subsidy; the borrow ends before the calls below.
            let (id, cargo_type, src, dst, awarded) = unsafe {
                let s = &mut *s;
                s.remaining = s.remaining.wrapping_sub(1);
                if s.remaining != 0 {
                    continue;
                }
                (
                    s.index,
                    s.cargo_type,
                    s.src,
                    s.dst,
                    s.is_awarded().then_some(s.awarded),
                )
            };
            if let Some(awarded) = awarded {
                if awarded == CompanyID::from_base((self.shared().local_company)()) {
                    let headline = get_encoded_string(
                        STR_NEWS_SUBSIDY_WITHDRAWN_SERVICE,
                        &Self::route_parameters(cargo_type, src, dst),
                    );
                    Self::add_news_item(&headline, src, dst);
                }
                crate::ai::broadcast_new_event(
                    &ScriptEvent::subsidy_expired(id),
                    CompanyID::Invalid,
                );
                crate::game::new_event(&ScriptEvent::subsidy_expired(id));
            } else {
                let headline = get_encoded_string(
                    STR_NEWS_OFFER_OF_SUBSIDY_EXPIRED,
                    &Self::route_parameters(cargo_type, src, dst),
                );
                Self::add_news_item(&headline, src, dst);
                crate::ai::broadcast_new_event(
                    &ScriptEvent::subsidy_offer_expired(id),
                    CompanyID::Invalid,
                );
                crate::game::new_event(&ScriptEvent::subsidy_offer_expired(id));
            }
            // SAFETY: The live subsidy the walk visits, not read after.
            unsafe { SUBSIDY_POOL.delete(s) };
            modified = true;
            crate::witness::hit(crate::witness::SUBSIDY_EXPIRE);
        }
        if modified {
            Self::rebuild_subsidised_source_and_destination_cache();
        } else if (self.duration)() == 0 {
            // If subsidy duration is set to 0, subsidies are disabled, so bail out.
            return;
        } else if !(self.any_manual)() {
            // Return early if there are no manually distributed cargoes and if we
            // don't need to invalidate the subsidies window.
            return;
        }
        let random_chance = self.shared().random_range(16);
        // The original's `do { ... } while (!found && n--)` with `n = 1000` makes up to
        // 1001 attempts.
        if (random_chance < 2 && (self.manual_pax)()) || random_chance == 2 || random_chance == 3 {
            for _ in 0..=1000 {
                let found = if random_chance < 2 {
                    // There is a 1/8 chance each month of generating a passenger subsidy.
                    self.find_subsidy_passenger_route()
                } else if random_chance == 2 {
                    // Cargo subsidies with a town as a source have a 1/16 chance.
                    self.find_subsidy_town_cargo_route(scratch)
                } else {
                    // Cargo subsidies with an industry as a source have a 1/16 chance.
                    self.find_subsidy_industry_cargo_route(scratch)
                };
                if found {
                    modified = true;
                    break;
                }
            }
        }
        if modified {
            (self.dirty)();
        }
    }
    /// Original `DeleteSubsidyWith`: delete the subsidies associated with a given cargo source
    /// type and id.
    pub(crate) fn delete_with(&self, source: Source) {
        let mut dirty = false;
        for s in SUBSIDY_POOL.iter() {
            // SAFETY: A live subsidy, not read after its deletion.
            unsafe {
                if (*s).src == source || (*s).dst == source {
                    SUBSIDY_POOL.delete(s);
                    dirty = true;
                }
            }
        }
        if dirty {
            (self.dirty)();
            Self::rebuild_subsidised_source_and_destination_cache();
        }
    }
    /// The subsidy part of `ChangeOwnershipOfCompanyItems` (`economy.cpp`).
    pub(crate) fn transfer(old_owner: Owner, new_owner: Owner) {
        for s in SUBSIDY_POOL.iter() {
            // SAFETY: A live subsidy, not read after its deletion.
            unsafe {
                if (*s).awarded != old_owner {
                    continue;
                }
                if new_owner == Owner::INVALID_OWNER {
                    SUBSIDY_POOL.delete(s);
                } else {
                    (*s).awarded = new_owner;
                }
            }
        }
        if new_owner == Owner::INVALID_OWNER {
            Self::rebuild_subsidised_source_and_destination_cache();
        }
    }
    /// Tests whether given delivery is subsidised and possibly awards the subsidy to delivering
    /// company. `st` resolves the delivering station's owner after the source test: the station
    /// a Rust caller holds, or the lookup of the C++ entry's `StationID`.
    pub(crate) fn check_subsidised(
        &self,
        cargo_type: CargoType,
        company: CompanyID,
        src: Source,
        st: impl FnOnce() -> *mut BaseStation,
    ) -> bool {
        // If the source isn't subsidised, don't continue
        if !src.is_valid()
            || src.r#type > SourceType::Town
            || !Self::has_part_of_subsidy_flag(src, PartOfSubsidy::Source)
        {
            return false;
        }
        // The original lazily creates a vector only after the first applicable
        // town destination. A fixed membership set preserves first-discovery
        // semantics without allocating on the cargo-delivery hot path.
        let catchment = crate::station::Ctx::from_shared(self.shared());
        let station_state = st();
        // One bit per `TownID` value.
        let mut towns_near = [0_u64; (u16::MAX as usize + 1) / u64::BITS as usize];
        let town_word = |town: TownID| usize::from(town.base()) / u64::BITS as usize;
        let town_bit = |town: TownID| 1_u64 << (u32::from(town.base()) % u64::BITS);
        // Remember all towns near this station (at least one house in its catchment radius)
        // which are destination of subsidised path. Do that only if needed
        // SAFETY: The live station owner; immediate read.
        if !unsafe { crate::station::rect_is_empty(station_state) } {
            // Don't create the cache if there is no applicable subsidy with town as destination
            let needed = SUBSIDY_POOL.iter().any(|s| {
                // SAFETY: A live subsidy; the borrow ends with the comparison.
                let s = unsafe { &*s };
                s.dst.r#type == SourceType::Town
                    && s.cargo_type == cargo_type
                    && s.src == src
                    && (!s.is_awarded() || s.awarded == company)
            });
            if needed {
                let shared = self.shared();
                let world = crate::map_func::World::new(shared);
                // SAFETY: The live station owner; the visits read only the map and caches.
                unsafe {
                    crate::station::for_each_catchment_tile(station_state, &catchment, |tile| {
                        if !world.is_tile_type(tile, TileType::MP_HOUSE) {
                            return;
                        }
                        let town = TownID::from_base((shared.town_index)(tile.base()));
                        if town_part_of_subsidy(town).test(PartOfSubsidy::Destination) {
                            towns_near[town_word(town)] |= town_bit(town);
                        }
                    });
                }
            }
        }
        let mut subsidised = false;
        // Check if there's a (new) subsidy that applies. There can be more subsidies triggered by this delivery!
        // Think about the case that subsidies are A->B and A->C and station has both B and C in its catchment area
        for s in SUBSIDY_POOL.iter() {
            // SAFETY: A live subsidy; the borrow ends before the calls below.
            let dst = unsafe {
                let s = &*s;
                if s.cargo_type != cargo_type
                    || s.src != src
                    || (s.is_awarded() && s.awarded != company)
                {
                    continue;
                }
                s.dst
            };
            match dst.r#type {
                SourceType::Industry => {
                    // SAFETY: The live station owner; each entry is copied before the award.
                    unsafe {
                        crate::station::for_each_industry_near(station_state, |near| {
                            if dst.to_industry_id() == near.id {
                                native_assert!(
                                    industry_part_of_subsidy(dst.to_industry_id())
                                        .test(PartOfSubsidy::Destination)
                                );
                                subsidised = true;
                                if !(*s).is_awarded() {
                                    self.award_to(s, company);
                                }
                            }
                            true
                        });
                    }
                }
                SourceType::Town => {
                    let town = dst.to_town_id();
                    if towns_near[town_word(town)] & town_bit(town) != 0 {
                        native_assert!(town_part_of_subsidy(town).test(PartOfSubsidy::Destination));
                        subsidised = true;
                        // SAFETY: The live subsidy; one field-sized read.
                        if unsafe { !(*s).is_awarded() } {
                            self.award_to(s, company);
                        }
                    }
                }
                _ => crate::services_assert::not_reached(),
            }
        }
        subsidised
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_subsidy_rebuild() {
    Services::rebuild_subsidised_source_and_destination_cache();
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_subsidy_delete_with(s: *const Services, source: Source) {
    unsafe { &*s }.delete_with(source);
}
/// `CmdCreateSubsidy`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdCreateSubsidy {
    /// `CargoType` of subsidy.
    pub(crate) cargo_type: CargoType,
    /// Source.
    pub(crate) src: Source,
    /// Destination.
    pub(crate) dst: Source,
}
impl PackCommand for CmdCreateSubsidy {
    const PACKED_SIZE: usize = 7;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u8(self.cargo_type.base());
        for source in [self.src, self.dst] {
            w.write_u16(source.id.base())
                .write_u8(source.r#type.to_underlying());
        }
    }
}
impl Services {
    /// `CmdCreateSubsidy`: create a new subsidy. Returns false for `CMD_ERROR`.
    pub(crate) fn cmd_create_subsidy(&self, flags: DoCommandFlags, args: CmdCreateSubsidy) -> bool {
        let CmdCreateSubsidy {
            cargo_type,
            src,
            dst,
        } = args;
        if !SUBSIDY_POOL.can_allocate(1) {
            return false;
        }
        if CompanyID::from_base((self.shared().current_company)()) != Owner::OWNER_DEITY {
            return false;
        }
        if cargo_type >= CargoType::NUM_CARGO || !cargo_spec_get(cargo_type).is_valid() {
            return false;
        }
        let valid_source = |source: Source| match source.r#type {
            SourceType::Town => TOWN_POOL.get_if_valid(source.to_town_id()).is_some(),
            SourceType::Industry => INDUSTRY_POOL
                .get_if_valid(source.to_industry_id())
                .is_some(),
            _ => false,
        };
        if !valid_source(src) || !valid_source(dst) {
            return false;
        }
        if flags.test(DoCommandFlag::Execute) {
            self.create_subsidy(cargo_type, src, dst);
        }
        true
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_subsidy_command_abi(
    s: *const Services,
    flags: u16,
    cargo: u8,
    src: Source,
    dst: Source,
) -> u8 {
    u8::from(unsafe { &*s }.cmd_create_subsidy(
        DoCommandFlags::from_base(flags),
        CmdCreateSubsidy {
            cargo_type: CargoType::from_base(cargo),
            src,
            dst,
        },
    ))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_subsidy_check_abi(
    s: *const Services,
    cargo: u8,
    company: u8,
    src: Source,
    station: u16,
) -> u8 {
    let s = unsafe { &*s };
    u8::from(s.check_subsidised(
        CargoType::from_base(cargo),
        CompanyID::from_base(company),
        src,
        || Station::get(s.shared(), StationID::from_base(station)),
    ))
}

crate::abi::layouts! {
    fn abi_layout;
    "Source" ["probe"] => crate::source_type::Source { id, r#type => type, };
    "OpenTTDSubsidyCargo" ["probe"] => Cargo { data, };
    "OpenTTDSubsidyServices" ["probe"] => Services {
        shared,
        town,
        industry,
        duration,
        multiplier,
        manual_pax,
        any_manual,
        dirty,
    };
}

#[cfg(test)]
mod tests {
    use super::{SUBSIDY_POOL, Services, Source, Subsidy};
    use crate::cargo_registry::TestCargoRegistry;
    use crate::cargo_type::CargoType;
    use crate::cargotype::CargoSpec;
    use crate::company_type::CompanyID;
    use crate::news_func::testing::{Effect, Param, encoded, formatted, take};
    use crate::news_type::{AdviceType, NewsFlags, NewsReference, NewsStyle, NewsType};
    use crate::script_event_types::ScriptEvent;
    use crate::strings_type::StringID;
    use crate::subsidy_base::fixture::TestSubsidies;
    use crate::subsidy_type::SubsidyID;
    use crate::table::strings::{
        STR_COMPANY_NAME, STR_INDUSTRY_NAME, STR_NEWS_SERVICE_SUBSIDY_AWARDED_HALF,
        STR_NEWS_SERVICE_SUBSIDY_OFFERED, STR_TOWN_NAME,
    };
    use crate::test_tables::unreachable0;
    use std::ptr;

    /// `CargoSpec::Get(cargo)->name` is `0x300 + cargo` for the cargoes the tests name.
    fn cargo_names(cargoes: &[u8]) -> TestCargoRegistry {
        cargoes
            .iter()
            .fold(TestCargoRegistry::new(), |registry, &cargo| {
                registry.spec(
                    cargo,
                    CargoSpec {
                        name: StringID::from_base(0x300 + u32::from(cargo)),
                        ..CargoSpec::DEFAULT
                    },
                )
            })
    }
    extern "C" fn nothing() {}
    extern "C" fn duration() -> u16 {
        2
    }
    extern "C" fn multiplier() -> u8 {
        3
    }
    fn services() -> Services {
        let shared = Box::leak(Box::new(crate::test_tables::SHARED));
        Services {
            shared,
            town: ptr::null(),
            industry: ptr::null(),
            duration,
            multiplier,
            manual_pax: unreachable0,
            any_manual: unreachable0,
            dirty: nothing,
        }
    }
    fn subsidy_news(headline: Vec<u8>) -> Effect {
        Effect::News {
            headline,
            r#type: NewsType::Subsidies,
            style: NewsStyle::Normal,
            flags: NewsFlags::default(),
            ref1: NewsReference::Industry(crate::industry_type::IndustryID::from_base(8)),
            ref2: NewsReference::Town(crate::town_type::TownID::from_base(9)),
            data: None,
            advice_type: AdviceType::Invalid,
        }
    }
    /// `CreateSubsidy`: `STR_NEWS_SERVICE_SUBSIDY_OFFERED` with the cargo name, both sources'
    /// formats and IDs and the subsidy duration, then the offer events.
    #[test]
    fn create_subsidy_offers_the_original_news_and_events() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let industries = crate::industry::record::fixture::TestIndustries::new();
        let src = industries.add_at(8, |_| ());
        let towns = crate::town::record::fixture::TestTowns::new();
        let dst = towns.add_at(9, |_| ());
        // The offer takes the lowest free slot.
        let subsidies = TestSubsidies::new();
        for taken in [0, 2] {
            subsidies.add_at(taken, |_| ());
        }
        let s = services();
        let _names = cargo_names(&[4]);
        take();
        assert!(SUBSIDY_POOL.can_allocate(1));
        s.create_subsidy(
            CargoType::from_base(4),
            Source::industry(crate::industry_type::IndustryID::from_base(8)),
            Source::town(crate::town_type::TownID::from_base(9)),
        );
        assert_eq!(
            // SAFETY: The live industry; one field-sized read.
            unsafe { (*src).part_of_subsidy },
            super::PartsOfSubsidy::from_element(super::PartOfSubsidy::Source)
        );
        assert_eq!(
            // SAFETY: The live town; one field-sized read.
            unsafe { (*dst).cache.part_of_subsidy },
            super::PartsOfSubsidy::from_element(super::PartOfSubsidy::Destination)
        );
        let id = SubsidyID::from_base(1);
        // SAFETY: The live offer, which nothing changes for the comparison.
        let made = unsafe { &*SUBSIDY_POOL.get(id) };
        assert!(
            made.index == id
                && made.cargo_type == CargoType::from_base(4)
                && made.remaining == 12
                && !made.is_awarded()
                && made.src == Source::industry(crate::industry_type::IndustryID::from_base(8))
                && made.dst == Source::town(crate::town_type::TownID::from_base(9))
        );
        let offer = ScriptEvent::subsidy_offer(id);
        assert_eq!(
            take(),
            [
                subsidy_news(encoded(
                    STR_NEWS_SERVICE_SUBSIDY_OFFERED.base(),
                    &[
                        Param::N(0x304),
                        Param::N(STR_INDUSTRY_NAME.base().into()),
                        Param::N(8),
                        Param::N(STR_TOWN_NAME.base().into()),
                        Param::N(9),
                        Param::N(2)
                    ]
                )),
                Effect::ScriptEventNew(offer),
                Effect::ScriptEventNew(offer),
            ]
        );
    }

    /// `Subsidy::AwardTo`: the company name, then
    /// `STR_NEWS_SERVICE_SUBSIDY_AWARDED_HALF + subsidy_multiplier` with it before the route
    /// parameters and the duration, then the award events.
    #[test]
    fn award_to_announces_the_original_news_and_events() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let s = services();
        let _names = cargo_names(&[5]);
        let id = SubsidyID::from_base(42);
        let subsidies = TestSubsidies::new();
        let subsidy: *mut Subsidy = subsidies.add_at(id.base(), |s| {
            s.cargo_type = CargoType::from_base(5);
            s.src = Source::industry(crate::industry_type::IndustryID::from_base(8));
            s.dst = Source::town(crate::town_type::TownID::from_base(9));
        });
        take();
        s.award_to(subsidy, CompanyID::from_base(2));
        let name = formatted(STR_COMPANY_NAME.base(), &[2]);
        let awarded = ScriptEvent::subsidy_awarded(id);
        assert_eq!(
            take(),
            [
                Effect::GetString(STR_COMPANY_NAME.base(), vec![2]),
                subsidy_news(encoded(
                    STR_NEWS_SERVICE_SUBSIDY_AWARDED_HALF.base() + 3,
                    &[
                        Param::S(&name),
                        Param::N(0x305),
                        Param::N(STR_INDUSTRY_NAME.base().into()),
                        Param::N(8),
                        Param::N(STR_TOWN_NAME.base().into()),
                        Param::N(9),
                        Param::N(2),
                    ]
                )),
                Effect::ScriptEventNew(awarded),
                Effect::ScriptEventNew(awarded),
            ]
        );
        assert_eq!(
            // SAFETY: The live subsidy; field-sized reads.
            unsafe { ((*subsidy).awarded, (*subsidy).remaining) },
            (CompanyID::from_base(2), 24)
        );
    }

    /// The offer reaches the actual queues: one event for every AI company in turn, none for
    /// the company that is not an AI or the free slot, and a second event for the Game Script,
    /// with the current company restored after each delivery.
    #[test]
    #[expect(unsafe_code, reason = "pops the test hosts' queues")]
    fn the_offer_reaches_each_ai_queue_and_the_game_script() {
        let _fixture = crate::ai::tests::Fixture::new();
        let industries = crate::industry::record::fixture::TestIndustries::new();
        industries.add_at(8, |_| ());
        let towns = crate::town::record::fixture::TestTowns::new();
        towns.add_at(9, |_| ());
        let _subsidies = TestSubsidies::new();
        let _registry = TestCargoRegistry::new();
        let ais = [
            crate::ai::tests::company(0, true),
            crate::ai::tests::company(2, true),
        ];
        let human = crate::ai::tests::company(1, false);
        assert!(
            human.is_null(),
            "no instance for a company that is not an AI"
        );
        let game = crate::game::tests::running();
        assert!(SUBSIDY_POOL.can_allocate(1));
        services().create_subsidy(
            CargoType::from_base(4),
            Source::industry(crate::industry_type::IndustryID::from_base(8)),
            Source::town(crate::town_type::TownID::from_base(9)),
        );
        let offer = ScriptEvent::subsidy_offer(SubsidyID::from_base(0));
        let created: Vec<usize> = take()
            .iter()
            .enumerate()
            .filter(|(_, e)| **e == Effect::ScriptEventNew(offer))
            .map(|(n, _)| n)
            .collect();
        assert_eq!(
            created.len(),
            2,
            "the AI broadcast's event, then the Game Script's"
        );
        // SAFETY: The test hosts are live until the fixture drops.
        let pop = |host| unsafe { crate::script_host::openttd_rust_script_event_pop(host) };
        // The recording factory returns `16 * (n + 1) + 16` for the effect at index `n`.
        let address = |n: usize| (n + 1) * 16 + 16;
        for host in ais {
            assert_eq!(
                pop(host).addr(),
                address(created[0]),
                "every AI gets the broadcast"
            );
            assert!(pop(host).is_null());
        }
        assert_eq!(
            pop(game).addr(),
            address(created[1]),
            "the Game Script's own event"
        );
        assert!(pop(game).is_null());
        assert_eq!(crate::ai::tests::CURRENT.get(), 0x10);
        crate::game::reset_instance();
    }
}
