/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cachecheck.cpp Check caches. */

#include "stdafx.h"
#include "aircraft.h"
#include "company_base.h"
#include "debug.h"
#include "industry.h"
#include "roadstop_base.h"
#include "roadveh.h"
#include "ship.h"
#include "station_base.h"
#include "station_map.h"
#include "subsidy_func.h"
#include "town.h"
#include "town_cache_snapshot.h"
#include "train.h"
#include "vehicle_base.h"
#include "rust/afterload_ffi.h"
#include "rust/house_ffi.h"

#include "safeguards.h"

/**
 * Check the validity of some of the caches.
 * Especially in the sense of desyncs between
 * the cached value and what the value would
 * be when calculated from the 'base' data.
 */
void CheckCaches()
{
	/* Return here so it is easy to add checks that are run
	 * always to aid testing of caches. */
	if (_debug_desync_level <= 1) return;

	/* Check the town caches. */
	std::vector<TownCacheSnapshot> old_town_caches;
	for (const Town *t : _town_pool.Iterate()) {
		old_town_caches.emplace_back(t->cache);
	}

	openttd_rust_house_rebuild_caches(&GetRustTownServices(), &GetRustSharedServices());
	RebuildSubsidisedSourceAndDestinationCache();

	uint i = 0;
	for (Town *t : _town_pool.Iterate()) {
		if (old_town_caches[i] != TownCacheSnapshot(t->cache)) {
			Debug(desync, 2, "warning: town cache mismatch: town {}", t->index);
		}
		i++;
	}

	/* Check company infrastructure cache. */
	std::vector<CompanyInfrastructure> old_infrastructure;
	for (const Company *c : Company::Iterate()) old_infrastructure.push_back(c->Record().infrastructure);

	openttd_rust_after_load_company_stats(&GetRustSharedServices());

	i = 0;
	for (const Company *c : Company::Iterate()) {
		if (old_infrastructure[i] != c->Record().infrastructure) {
			Debug(desync, 2, "warning: infrastructure cache mismatch: company {}", c->index);
		}
		i++;
	}

	/* Strict checking of the road stop cache entries */
	openttd_rust_road_stop_check_caches(&GetRustSharedServices());

	std::vector<NewGRFCache> grf_cache;
	/* VehicleCache values: the record's cached max speed and cargo-age period, then the visual effect. */
	using VehicleCacheValues = std::tuple<uint16_t, uint16_t, uint8_t>;
	auto vehicle_cache = [](const Vehicle *u) { return VehicleCacheValues{u->Record().cached_max_speed, u->Record().cached_cargo_age_period, u->Record().cached_vis_effect}; };
	std::vector<VehicleCacheValues> veh_cache;
	std::vector<GroundVehicleCache> gro_cache;
	std::vector<TrainCache> tra_cache;

	for (Vehicle *v : Vehicle::Iterate()) {
		if (v != v->First() || v->GetVehStatus().Test(VehState::Crashed) || !v->IsPrimaryVehicle()) continue;

		for (const Vehicle *u = v; u != nullptr; u = u->Next()) {
			FillNewGRFVehicleCache(u);
			grf_cache.emplace_back(u->Record().grf_cache);
			veh_cache.emplace_back(vehicle_cache(u));
			switch (u->GetType()) {
				case VEH_TRAIN:
					gro_cache.emplace_back(Train::From(u)->Record().ground->cache);
					tra_cache.emplace_back(Train::From(u)->CopyTrainCache());
					break;
				case VEH_ROAD:
					gro_cache.emplace_back(RoadVehicle::From(u)->Record().ground->cache);
					break;
				default:
					break;
			}
		}

		switch (v->GetType()) {
			case VEH_TRAIN:    Train::From(v)->ConsistChanged(CCF_TRACK); break;
			case VEH_ROAD:     RoadVehUpdateCache(RoadVehicle::From(v)); break;
			case VEH_AIRCRAFT: UpdateAircraftCache(Aircraft::From(v));   break;
			case VEH_SHIP:     Ship::From(v)->UpdateCache();             break;
			default: break;
		}

		uint length = 0;
		for (const Vehicle *u = v; u != nullptr; u = u->Next()) {
			FillNewGRFVehicleCache(u);
			if (grf_cache[length] != u->Record().grf_cache) {
				Debug(desync, 2, "warning: newgrf cache mismatch: type {}, vehicle {}, company {}, unit number {}, wagon {}", v->GetType(), v->index, v->GetOwner(), v->Record().unitnumber, length);
			}
			if (veh_cache[length] != vehicle_cache(u)) {
				Debug(desync, 2, "warning: vehicle cache mismatch: type {}, vehicle {}, company {}, unit number {}, wagon {}", v->GetType(), v->index, v->GetOwner(), v->Record().unitnumber, length);
			}
			switch (u->GetType()) {
				case VEH_TRAIN:
					if (openttd_rust_ground_cache_equal(&gro_cache[length], &Train::From(u)->Record().ground->cache) == 0) {
						Debug(desync, 2, "warning: train ground vehicle cache mismatch: vehicle {}, company {}, unit number {}, wagon {}", v->index, v->GetOwner(), v->Record().unitnumber, length);
					}
					if (tra_cache[length] != Train::From(u)->CopyTrainCache()) {
						Debug(desync, 2, "warning: train cache mismatch: vehicle {}, company {}, unit number {}, wagon {}", v->index, v->GetOwner(), v->Record().unitnumber, length);
					}
					break;
				case VEH_ROAD:
					if (openttd_rust_ground_cache_equal(&gro_cache[length], &RoadVehicle::From(u)->Record().ground->cache) == 0) {
						Debug(desync, 2, "warning: road vehicle ground vehicle cache mismatch: vehicle {}, company {}, unit number {}, wagon {}", v->index, v->GetOwner(), v->Record().unitnumber, length);
					}
					break;
				default:
					break;
			}
			length++;
		}

		grf_cache.clear();
		veh_cache.clear();
		gro_cache.clear();
		tra_cache.clear();
	}

	/* Check whether the caches are still valid */
	for (Vehicle *v : Vehicle::Iterate()) {
		[[maybe_unused]] const auto a = v->GetCargo().PeriodsInTransit();
		[[maybe_unused]] const auto b = v->GetCargo().TotalCount();
		[[maybe_unused]] const auto c = v->GetCargo().GetFeederShare();
		v->GetCargo().InvalidateCache();
		assert(a == v->GetCargo().PeriodsInTransit());
		assert(b == v->GetCargo().TotalCount());
		assert(c == v->GetCargo().GetFeederShare());
	}

	/* Backup stations_near: independent copies of the Rust-owned sets. */
	using StationsNear = std::vector<const Station *>;
	using IndustriesNear = std::vector<std::pair<uint32_t, const Industry *>>;
	auto copy_stations = [](const RustStationList<Station> &list) { return StationsNear(list.begin(), list.end()); };
	auto copy_industries = [](const RustIndustryList &list) {
		IndustriesNear copy;
		for (const OpenTTDIndustryListEntry &entry : list) copy.emplace_back(entry.distance, entry.industry);
		return copy;
	};
	std::vector<StationsNear> old_town_stations_near;
	for (Town *t : _town_pool.Iterate()) old_town_stations_near.push_back(copy_stations(RustStationList<Station>(&t->stations_near)));

	std::vector<StationsNear> old_industry_stations_near;
	for (Industry *ind : _industry_pool.Iterate()) old_industry_stations_near.push_back(copy_stations(RustStationList<Station>(&ind->stations_near)));

	std::vector<IndustriesNear> old_station_industries_near;
	for (Station *st : Station::Iterate()) old_station_industries_near.push_back(copy_industries(GetStationIndustriesNear(st)));

	for (Station *st : Station::Iterate()) {
		for (const OpenTTDGoodsEntry &ge : st->Record().goods) {
			if (!HasData(ge)) continue;

			StationCargoList cargo_list = GetCargo(ge);
			[[maybe_unused]] const auto a = cargo_list.PeriodsInTransit();
			[[maybe_unused]] const auto b = cargo_list.TotalCount();
			cargo_list.InvalidateCache();
			assert(a == cargo_list.PeriodsInTransit());
			assert(b == cargo_list.TotalCount());
		}

		/* Check docking tiles */
		TileArea ta;
		std::map<TileIndex, bool> docking_tiles;
		for (TileIndex tile : st->Record().docking_station) {
			ta.Add(tile);
			docking_tiles[tile] = IsDockingTile(tile);
		}
		UpdateStationDockingTiles(st);
		if (ta.tile != st->Record().docking_station.tile || ta.w != st->Record().docking_station.w || ta.h != st->Record().docking_station.h) {
			Debug(desync, 2, "warning: station docking mismatch: station {}, company {}", st->index, st->Record().owner);
		}
		for (TileIndex tile : ta) {
			if (docking_tiles[tile] != IsDockingTile(tile)) {
				Debug(desync, 2, "warning: docking tile mismatch: tile {}", tile);
			}
		}
	}

	Station::RecomputeCatchmentForAll();

	/* Check industries_near */
	i = 0;
	for (Station *st : Station::Iterate()) {
		if (copy_industries(GetStationIndustriesNear(st)) != old_station_industries_near[i]) {
			Debug(desync, 2, "warning: station industries near mismatch: station {}", st->index);
		}
		i++;
	}

	/* Check stations_near */
	i = 0;
	for (Town *t : _town_pool.Iterate()) {
		if (copy_stations(RustStationList<Station>(&t->stations_near)) != old_town_stations_near[i]) {
			Debug(desync, 2, "warning: town stations near mismatch: town {}", t->index);
		}
		i++;
	}
	i = 0;
	for (Industry *ind : _industry_pool.Iterate()) {
		if (copy_stations(RustStationList<Station>(&ind->stations_near)) != old_industry_stations_near[i]) {
			Debug(desync, 2, "warning: industry stations near mismatch: industry {}", ind->index);
		}
		i++;
	}
}
