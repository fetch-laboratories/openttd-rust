/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `cachecheck.cpp`: check caches.
//!
//! Every section keeps the cached values, rebuilds them from the 'base' data and compares. The
//! records are live pool items under the game-state mutex, as in the state loop that calls this.
//! A rebuild writes them through their owners, so each value is copied before it, and no
//! reference to a record spans one. No rebuild allocates or frees a pool item.

use crate::base_station_base::{self, BaseStation, Station};
use crate::cargo_storage::{StationCargoList, VehicleCargoList};
use crate::cargo_type::CargoType;
use crate::company::CompanyRef;
use crate::debug::debug;
use crate::ground_vehicle::GroundCache;
use crate::industry::{INDUSTRY_POOL, Industry};
use crate::map_func::World;
use crate::newgrf_spritegroup::SpriteGroup;
use crate::services::Services;
use crate::services_assert::native_assert;
use crate::session::Session;
use crate::station::{IndustryList, StationList};
use crate::station_base::GoodsEntry;
use crate::subsidy_type::PartsOfSubsidy;
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;
use crate::town::{Leaves, TOWN_POOL, Town};
use crate::train::{CCF_TRACK, Handle};
use crate::vehicle::VehicleRef;
use crate::vehicle::scheduler::SchedulerServices;
use crate::vehicle_base::{NewGRFCache, VehState, vehicles};
use crate::vehicle_type::VehicleType;
use crate::viewport_type::TrackedViewportSign;
use std::collections::BTreeMap;

/// `CheckCaches`: check the validity of some of the caches. Especially in the sense of desyncs
/// between the cached value and what the value would be when calculated from the 'base' data.
#[expect(unsafe_code, reason = "the process-lifetime tables C++ binds")]
pub(crate) fn check_caches(session: &Session<'_>) {
    // Return here so it is easy to add checks that are run always to aid testing of caches.
    if crate::debug::level(|l| l.desync) <= 1 {
        return;
    }

    let s = session.services();
    let shared = s.shared();
    // SAFETY: The session's table of the towns and, with the tables of a calendar day, the
    // scheduler's live for the process.
    let (towns, scheduler) = unsafe { (&*s.town, &*(s.vehicle_calendar_tables)().scheduler) };

    check_town_caches(towns, shared);
    check_infrastructure(shared);

    // Strict checking of the road stop cache entries
    crate::road_stop::check_caches(shared);

    check_vehicle_caches(scheduler, shared);
    check_vehicle_cargo(shared);
    check_stations(shared);
}

/// The members of `TownCache`, by value: the live one owns its building counts through pointers.
#[derive(PartialEq, Eq)]
struct TownCacheCopy {
    /// `num_houses`.
    num_houses: u32,
    /// `population`.
    population: u32,
    /// `sign`.
    sign: TrackedViewportSign,
    /// `part_of_subsidy`.
    part_of_subsidy: PartsOfSubsidy,
    /// `squared_town_zone_radius`.
    squared_town_zone_radius: [u32; crate::house::NUM_HOUSE_ZONES as usize],
    /// `building_counts.id_count`.
    id_count: Vec<u16>,
    /// `building_counts.class_count`.
    class_count: Vec<u16>,
}
impl TownCacheCopy {
    /// A copy of `t->cache`.
    #[expect(unsafe_code, reason = "copies a live town's cache")]
    fn of(t: *mut Town) -> Self {
        // SAFETY: The module's contract; the borrow ends with the copy.
        let cache = unsafe { &(*t).cache };
        Self {
            num_houses: cache.num_houses,
            population: cache.population,
            sign: cache.sign,
            part_of_subsidy: cache.part_of_subsidy,
            squared_town_zone_radius: cache.squared_town_zone_radius,
            id_count: cache.building_counts.id_count.as_slice().to_vec(),
            class_count: cache.building_counts.class_count.as_slice().to_vec(),
        }
    }
}

/// `t->index`.
#[expect(unsafe_code, reason = "a load from a live town")]
fn town_index(t: *mut Town) -> u16 {
    // SAFETY: The module's contract; one load.
    unsafe { (*t).index }.base()
}

/// Check the town caches.
fn check_town_caches(towns: &Leaves, shared: &Services) {
    let old_town_caches: Vec<_> = TOWN_POOL.iter().map(TownCacheCopy::of).collect();

    crate::town::house::rebuild_town_caches(towns, shared);
    crate::subsidy::Services::rebuild_subsidised_source_and_destination_cache();

    for (old, t) in old_town_caches.iter().zip(TOWN_POOL.iter()) {
        if *old != TownCacheCopy::of(t) {
            debug!(
                desync,
                2,
                "warning: town cache mismatch: town {}",
                town_index(t)
            );
        }
    }
}

/// Check company infrastructure cache.
#[expect(unsafe_code, reason = "copies and compares the live companies' counts")]
fn check_infrastructure(shared: &Services) {
    let old_infrastructure: Vec<_> = CompanyRef::iterate(shared)
        // SAFETY: The module's contract; the borrow ends with the copy.
        .map(|c| unsafe { (*c.infrastructure()).clone() })
        .collect();

    crate::saveload::company_sl::after_load_company_stats(shared);

    for (old, c) in old_infrastructure.iter().zip(CompanyRef::iterate(shared)) {
        // SAFETY: The module's contract; the borrow ends with the comparison.
        if *old != unsafe { &*c.infrastructure() }.clone() {
            debug!(
                desync,
                2,
                "warning: infrastructure cache mismatch: company {}",
                c.index().base()
            );
        }
    }
}

/// `TrainCache`: variables that are cached to improve performance and such.
#[derive(PartialEq, Eq)]
struct TrainCache {
    /// `cached_override`.
    cached_override: *const SpriteGroup,
    /// `cached_tilt`.
    cached_tilt: bool,
    /// `user_def_data`.
    user_def_data: u8,
    /// `cached_curve_speed_mod`.
    cached_curve_speed_mod: i16,
    /// `cached_max_curve_speed`.
    cached_max_curve_speed: u16,
}

/// The caches of one part of a vehicle.
struct PartCaches {
    /// `grf_cache`.
    grf: NewGRFCache,
    /// `vcache`: `cached_max_speed`, `cached_cargo_age_period` and `cached_vis_effect`.
    vehicle: (u16, u16, u8),
    /// `gcache` of a train or a road vehicle.
    ground: Option<GroundCache>,
    /// `tcache` of a train.
    train: Option<TrainCache>,
}
impl PartCaches {
    /// Copies of the caches of `u`.
    #[expect(unsafe_code, reason = "copies the caches of a live vehicle")]
    fn of(u: VehicleRef) -> Self {
        let record = u.0.as_ptr();
        // SAFETY: The module's contract; one copy.
        let grf = unsafe { (*record).grf_cache };
        let vehicle = (
            u.cached_max_speed(),
            u.cached_cargo_age_period(),
            u.cached_vis_effect(),
        );
        let ground = u
            .is_ground_vehicle()
            // SAFETY: As above: a ground vehicle's record has its ground state.
            .then(|| unsafe { (*(*record).ground).cache });
        let train = (u.r#type() == VehicleType::VEH_TRAIN).then(|| {
            let t = Handle::from_vehicle(u);
            TrainCache {
                cached_override: t.cached_override(),
                cached_tilt: t.cached_tilt(),
                user_def_data: t.user_def_data(),
                cached_curve_speed_mod: t.cached_curve_speed_mod(),
                cached_max_curve_speed: t.cached_max_curve_speed(),
            }
        });
        Self {
            grf,
            vehicle,
            ground,
            train,
        }
    }
}

/// `for (const Vehicle *u = v; u != nullptr; u = u->Next())`.
fn parts(v: VehicleRef) -> impl Iterator<Item = VehicleRef> {
    std::iter::successors(Some(v), |u| u.next())
}

/// Check the `NewGRF`, vehicle, ground vehicle and train caches of each chain.
#[expect(unsafe_code, reason = "the update of a live vehicle over live tables")]
fn check_vehicle_caches(scheduler: &SchedulerServices, shared: &Services) {
    let newgrf = scheduler.vehicle().newgrf();

    for v in vehicles(shared) {
        if v != v.first() || v.vehstatus().test(VehState::Crashed) || !v.is_primary_vehicle() {
            continue;
        }

        let old: Vec<_> = parts(v)
            .map(|u| {
                crate::newgrf_vehicle::fill_newgrf_vehicle_cache(newgrf, u);
                PartCaches::of(u)
            })
            .collect();

        match v.r#type() {
            VehicleType::VEH_TRAIN => crate::train::consist_changed(
                scheduler.train(),
                shared,
                Handle::from_vehicle(v),
                CCF_TRACK,
            ),
            // SAFETY: The live front of a road vehicle, and process-lifetime tables.
            VehicleType::VEH_ROAD => unsafe {
                crate::road::road_veh_update_cache(scheduler.road(), v, false);
            },
            VehicleType::VEH_AIRCRAFT => crate::aircraft::update_cache(
                scheduler.aircraft(),
                crate::aircraft::Vehicle::from_vehicle(v),
                false,
            ),
            VehicleType::VEH_SHIP => crate::ship_control::update_cache(
                &crate::ship_control::Tables::new(scheduler.ship(), shared),
                crate::ship_control::Ship::from_vehicle(v),
            ),
            _ => {}
        }

        for (length, (old, u)) in old.iter().zip(parts(v)).enumerate() {
            crate::newgrf_vehicle::fill_newgrf_vehicle_cache(newgrf, u);
            compare_part(v, length, old, &PartCaches::of(u));
        }
    }
}

/// Report each cache of the wagon `length` of `v` that the update changed.
fn compare_part(v: VehicleRef, length: usize, old: &PartCaches, new: &PartCaches) {
    let kind = v.r#type().to_underlying();
    let index = v.index().base();
    let owner = v.owner().base();
    let unit_number = v.unitnumber();
    if old.grf != new.grf {
        debug!(
            desync,
            2,
            "warning: newgrf cache mismatch: type {kind}, vehicle {index}, company {owner}, unit number {unit_number}, wagon {length}"
        );
    }
    if old.vehicle != new.vehicle {
        debug!(
            desync,
            2,
            "warning: vehicle cache mismatch: type {kind}, vehicle {index}, company {owner}, unit number {unit_number}, wagon {length}"
        );
    }
    if old.ground != new.ground {
        let vehicle = if new.train.is_some() {
            "train"
        } else {
            "road vehicle"
        };
        debug!(
            desync,
            2,
            "warning: {vehicle} ground vehicle cache mismatch: vehicle {index}, company {owner}, unit number {unit_number}, wagon {length}"
        );
    }
    if old.train != new.train {
        debug!(
            desync,
            2,
            "warning: train cache mismatch: vehicle {index}, company {owner}, unit number {unit_number}, wagon {length}"
        );
    }
}

/// Check the caches of the vehicles' cargo.
#[expect(unsafe_code, reason = "rebuilds the live vehicles' cargo caches")]
fn check_vehicle_cargo(shared: &Services) {
    // Check whether the caches are still valid
    for v in vehicles(shared) {
        let cargo = v.cargo();
        // SAFETY: The module's contract: the live vehicle's list; each borrow ends with its call.
        unsafe {
            let a = (*cargo).periods_in_transit();
            let b = (*cargo).total_count();
            let c = (*cargo).get_feeder_share();
            VehicleCargoList::invalidate_cache(cargo);
            native_assert!(a == (*cargo).periods_in_transit());
            native_assert!(b == (*cargo).total_count());
            native_assert!(c == (*cargo).get_feeder_share());
        }
    }
}

/// The stations of a `StationList`, by address, in its order.
#[expect(unsafe_code, reason = "copies a list of a live town or industry")]
fn copy_stations(list: *const StationList) -> Vec<*mut BaseStation> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    let entries = unsafe { (*list).entries() };
    entries.iter().map(|entry| entry.station).collect()
}

/// `t->stations_near`.
fn town_stations_near(t: *mut Town) -> Vec<*mut BaseStation> {
    copy_stations(crate::town::stations_near(t))
}

/// `ind->index`.
#[expect(unsafe_code, reason = "a load from a live industry")]
fn industry_index(ind: *mut Industry) -> u16 {
    // SAFETY: The module's contract; one load.
    unsafe { (*ind).index }.base()
}

/// `ind->stations_near`.
fn industry_stations_near(ind: *mut Industry) -> Vec<*mut BaseStation> {
    copy_stations(crate::industry::stations_near(ind))
}

/// `st->industries_near`: the distance and the address of each, in its order.
#[expect(unsafe_code, reason = "copies the list of a live station")]
fn station_industries_near(st: *mut BaseStation) -> Vec<(u32, *mut Industry)> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    let list: &IndustryList = unsafe { (*crate::station::catchment(st)).industries_near() };
    let entries = list.entries().iter();
    entries
        .map(|entry| (entry.distance, entry.industry))
        .collect()
}

/// Check the cargo caches and docking tiles of the stations, then which stations, towns and
/// industries are near each other.
fn check_stations(shared: &Services) {
    // Backup stations_near
    let old_town_stations_near: Vec<_> = TOWN_POOL.iter().map(town_stations_near).collect();
    let old_industry_stations_near: Vec<_> =
        INDUSTRY_POOL.iter().map(industry_stations_near).collect();
    let old_station_industries_near: Vec<_> = Station::iterate(shared)
        .map(station_industries_near)
        .collect();

    for st in Station::iterate(shared) {
        check_station_cargo(st);
        check_docking_tiles(shared, st);
    }

    crate::station::recompute_catchment_for_all(&crate::station::Ctx::from_shared(shared));

    // Check industries_near
    for (old, st) in old_station_industries_near
        .iter()
        .zip(Station::iterate(shared))
    {
        if station_industries_near(st) != *old {
            debug!(
                desync,
                2,
                "warning: station industries near mismatch: station {}",
                base_station_base::index(st).base()
            );
        }
    }

    // Check stations_near
    for (old, t) in old_town_stations_near.iter().zip(TOWN_POOL.iter()) {
        if town_stations_near(t) != *old {
            debug!(
                desync,
                2,
                "warning: town stations near mismatch: town {}",
                town_index(t)
            );
        }
    }
    for (old, ind) in old_industry_stations_near.iter().zip(INDUSTRY_POOL.iter()) {
        if industry_stations_near(ind) != *old {
            debug!(
                desync,
                2,
                "warning: industry stations near mismatch: industry {}",
                industry_index(ind)
            );
        }
    }
}

/// Check the caches of the station's cargo.
#[expect(unsafe_code, reason = "rebuilds the live station's cargo caches")]
fn check_station_cargo(st: *mut BaseStation) {
    for cargo in 0..CargoType::NUM_CARGO.base() {
        let ge = base_station_base::goods(st, CargoType::from_base(cargo));
        if !GoodsEntry::has_data(ge) {
            continue;
        }

        let cargo_list = GoodsEntry::cargo(ge);
        // SAFETY: The module's contract: the live entry's list; each borrow ends with its call.
        unsafe {
            let a = (*cargo_list).periods_in_transit();
            let b = (*cargo_list).total_count();
            StationCargoList::invalidate_cache(cargo_list);
            native_assert!(a == (*cargo_list).periods_in_transit());
            native_assert!(b == (*cargo_list).total_count());
        }
    }
}

/// Check docking tiles.
#[expect(
    unsafe_code,
    reason = "copies the docking area of a live station and names a process-lifetime table"
)]
fn check_docking_tiles(shared: &Services, st: *mut BaseStation) {
    let world = World::new(shared);
    let map = world.dimensions;
    // SAFETY: The module's contract; one copy.
    let docking_station = || unsafe { base_station_base::docking_station(st).read() };
    // SAFETY: The shared table's station command table lives for the process.
    let commands = unsafe { &*(shared.station_commands)() };

    let mut ta = TileArea::new(TileIndex::INVALID_TILE, 0, 0);
    let mut docking_tiles = BTreeMap::new();
    for tile in docking_station().tiles(map) {
        ta.add(tile, map);
        docking_tiles.insert(tile, world.is_docking_tile(tile));
    }
    crate::station_cmd::update_station_docking_tiles(commands, st);
    let updated = docking_station();
    if ta.tile != updated.tile || ta.w != updated.w || ta.h != updated.h {
        debug!(
            desync,
            2,
            "warning: station docking mismatch: station {}, company {}",
            base_station_base::index(st).base(),
            base_station_base::owner(st).base()
        );
    }
    for tile in ta.tiles(map) {
        // `docking_tiles[tile]` of the original's map is false for a tile it lacks.
        let was = docking_tiles.get(&tile).copied().unwrap_or_default();
        if was != world.is_docking_tile(tile) {
            debug!(
                desync,
                2,
                "warning: docking tile mismatch: tile {}",
                tile.base()
            );
        }
    }
}

#[cfg(test)]
mod tests;
