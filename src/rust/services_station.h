/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services_station.h Canonical station fields and opaque handles for Rust ports. */
#ifndef RUST_SERVICES_STATION_H
#define RUST_SERVICES_STATION_H
#include "../airport.h"
#include "../station_base.h"
#include "../roadveh.h"
#include "../station_func.h"
#include "../industry.h"
#include "services_industry.h"
#include "../waypoint_base.h"
#include "../station_kdtree.h"
#include "../town.h"
#include "../window_func.h"
#include "../widgets/station_widget.h"
#include "../newgrf_debug.h"
#include "../newgrf_station.h"
#include "../newgrf_storage.h"
#include "../newgrf_roadstop.h"
#include "../newgrf_airporttiles.h"
#include "station_activity_ffi.h"
#include "vehicle_services.h"
#include "services_ffi.h"
#include "services_newgrf.h"
#include "environment_services.h"
#include "../base_station_base.h"
#include "../station_map.h"
#include "../pbs.h"
#include "roadstop_resolver_ffi.h"
#include "station_association_ffi.h"

/* Shared canonical road-stop association/container leaves. No element address
 * survives a call; evaluation may mutate storage but cannot reset these shells. */
inline size_t RustStationSpecCount(const OpenTTDBaseStation *st) noexcept { return st->shell->speclist.size(); }
inline const StationSpec *RustStationSlotSpec(const OpenTTDBaseStation *st, size_t index) noexcept { return st->shell->speclist[index].spec; }
inline uint32_t RustStationSlotGRFID(const OpenTTDBaseStation *st, size_t index) noexcept { return st->shell->speclist[index].grfid; }
inline uint16_t RustStationSlotLocalID(const OpenTTDBaseStation *st, size_t index) noexcept { return st->shell->speclist[index].localidx; }
inline OpenTTDStationSpecVacancy RustStationSlotVacancy(const OpenTTDBaseStation *st, size_t index) noexcept { return {RustStationSlotSpec(st, index), RustStationSlotGRFID(st, index)}; }
inline void RustStationSpecResize(OpenTTDBaseStation *st, size_t size) noexcept { st->shell->speclist.resize(size); }
inline void RustStationSpecClear(OpenTTDBaseStation *st) noexcept { st->shell->speclist.clear(); }
inline void RustStationRebindSpec(OpenTTDBaseStation *st, size_t index, const StationSpec *spec) noexcept { st->shell->speclist[index].spec = spec; }
inline void RustStationSetSpecSlot(OpenTTDBaseStation *st, uint8_t index, const StationSpec *spec, uint32_t grfid, uint16_t local_id) noexcept { RustStationRebindSpec(st, index, spec); auto &slot = st->shell->speclist[index]; slot.grfid = grfid; slot.localidx = local_id; }
inline uint32_t RustCustomStationIndex(uint32_t tile) noexcept { return GetCustomStationSpecIndex(TileIndex{tile}); }
inline void RustStationSetCachedTriggers(OpenTTDBaseStation *st, uint16_t animation, CargoTypes cargo) noexcept { st->shell->cached_anim_triggers = StationAnimationTriggers(animation); st->shell->cached_cargo_triggers = cargo; }
inline void RustStationSetCachedCargoTriggers(OpenTTDBaseStation *st, CargoTypes cargo) noexcept { st->shell->cached_cargo_triggers = cargo; }
inline uint8_t RustRoadStopRandomBits(const OpenTTDBaseStation *st, uint32_t tile) noexcept { return st->shell->GetRoadStopRandomBits(TileIndex(tile)); }
inline void RustRoadStopSetRandomBits(OpenTTDBaseStation *st, uint32_t tile, uint8_t bits) noexcept { st->shell->SetRoadStopRandomBits(TileIndex(tile), bits); }
inline uint8_t RustRoadStopAnimationFrame(OpenTTDBaseStation *st, uint32_t tile) noexcept { return st->shell->GetRoadStopAnimationFrame(TileIndex(tile)); }
inline size_t RustRoadStopSpecCount(const OpenTTDBaseStation *st) noexcept { return st->shell->roadstop_speclist.size(); }
inline const RoadStopSpec *RustRoadStopSlotSpec(const OpenTTDBaseStation *st, size_t index) noexcept { return st->shell->roadstop_speclist[index].spec; }
inline uint32_t RustRoadStopSlotGRFID(const OpenTTDBaseStation *st, size_t index) noexcept { return st->shell->roadstop_speclist[index].grfid; }
inline void RustRoadStopSpecResize(OpenTTDBaseStation *st, size_t size) noexcept { st->shell->roadstop_speclist.resize(size); }
inline void RustRoadStopSpecClear(OpenTTDBaseStation *st) noexcept { st->shell->roadstop_speclist.clear(); }
inline void RustRoadStopRebindSpec(OpenTTDBaseStation *st, size_t index, const RoadStopSpec *spec) noexcept { st->shell->roadstop_speclist[index].spec = spec; }
inline void RustRoadStopSetSpecSlot(OpenTTDBaseStation *st, size_t index, const RoadStopSpec *spec, uint32_t grfid, uint16_t local_id) noexcept { RustRoadStopRebindSpec(st, index, spec); auto &slot = st->shell->roadstop_speclist[index]; slot.grfid = grfid; slot.localidx = local_id; }
inline uint16_t RustRoadStopSlotLocalID(const OpenTTDBaseStation *st, size_t index) noexcept { return st->shell->roadstop_speclist[index].localidx; }
inline uint16_t RustRoadStopCachedAnimTriggers(const OpenTTDBaseStation *st) noexcept { return st->shell->cached_roadstop_anim_triggers.base(); }
inline void RustRoadStopSetCachedAnimTriggers(OpenTTDBaseStation *st, uint16_t triggers) noexcept { st->shell->cached_roadstop_anim_triggers = StationAnimationTriggers(triggers); }
inline CargoTypes RustRoadStopCachedCargoTriggers(const OpenTTDBaseStation *st) noexcept { return st->shell->cached_roadstop_cargo_triggers; }
inline void RustRoadStopSetCachedCargoTriggers(OpenTTDBaseStation *st, CargoTypes triggers) noexcept { st->shell->cached_roadstop_cargo_triggers = triggers; }
inline bool RustCustomRoadStopSpecIndex(uint32_t tile) noexcept { return IsCustomRoadStopSpecIndex(TileIndex(tile)); }
inline uint32_t RustCustomRoadStopIndex(uint32_t tile) noexcept { return GetCustomRoadStopSpecIndex(TileIndex(tile)); }

/* Leaves over the members the C++ shells keep, reached once through the record's shell. */
/** Read existing cargo data only; a missing GoodsEntryData stays unallocated. */
inline const OpenTTDCargoList *RustStationExistingCargoOwner(OpenTTDBaseStation *st, uint8_t cargo) noexcept { const auto &goods = Station::From(st->shell)->goods[cargo]; return goods.HasData() ? goods.GetData().cargo.RustOwner() : nullptr; }

inline uint16_t RustAirportMovingFlags(const AirportMovingData *moving) noexcept { return moving->flags.base(); }

inline uint16_t RustStationCachedAnimTriggers(OpenTTDBaseStation *st) noexcept { return st->shell->cached_anim_triggers.base(); }
inline size_t RustRoadStopTileDataCount(OpenTTDBaseStation *s) noexcept { return s->shell->custom_roadstop_tile_data.size(); }
inline uint32_t RustRoadStopDataTile(OpenTTDBaseStation *s, size_t i) noexcept { return s->shell->custom_roadstop_tile_data[i].tile.base(); }
inline const StationSpec *RustAnimationRailSpec(uint32_t tile) noexcept { return GetStationSpec(TileIndex{tile}); }
/** `&st->goods[cargo].GetOrCreateData().cargo`'s Rust owner. */
inline OpenTTDCargoList *RustStationCargoOwner(OpenTTDBaseStation *st, uint8_t cargo) noexcept { return Station::From(st->shell)->goods[cargo].GetOrCreateData().cargo.RustOwner(); }
inline uint8_t RustAirportLayoutHeading(const AirportFTAClass *airport, uint32_t index) noexcept { return airport->layout[index].heading; }
inline uint8_t RustAirportFlags(const AirportFTAClass *airport) noexcept { return airport->flags.base(); }
inline uint8_t OpenTTDAirportFlags(const void *airport) noexcept { return RustAirportFlags(static_cast<const AirportFTAClass *>(airport)); }
inline void RustStationCloseInspect(uint32_t tile) noexcept { RustCloseNewGRFInspect(GSF_STATIONS, tile); }
inline void RustRoadStopCloseInspect(uint32_t tile) noexcept { RustCloseNewGRFInspect(GSF_ROADSTOPS, tile); }
inline void RustStationMarkTilesDirty(OpenTTDBaseStation *st, bool cargo) noexcept { Station::From(st->shell)->MarkTilesDirty(cargo); }
inline OrthogonalTileArea *RustStationStopArea(OpenTTDBaseStation *st, bool truck) noexcept { return truck ? &Station::From(st->shell)->truck_station : &Station::From(st->shell)->bus_station; }
inline OrthogonalTileArea *RustStationAirport(OpenTTDBaseStation *st) noexcept { return &Station::From(st->shell)->airport; }
inline OrthogonalTileArea *RustStationShipArea(OpenTTDBaseStation *st) noexcept { return &Station::From(st->shell)->ship_station; }
inline OrthogonalTileArea *RustStationDockingArea(OpenTTDBaseStation *st) noexcept { return &Station::From(st->shell)->docking_station; }
inline OrthogonalTileArea *RustWaypointRoadArea(OpenTTDBaseStation *st) noexcept { return &Waypoint::From(st->shell)->road_waypoint_area; }
inline uint32_t RustStationAirportTile(const OpenTTDBaseStation *s) noexcept { return Station::From(s->shell)->airport.tile.base(); }
inline OpenTTDPersistentStorage *RustStationAirportPSA(const OpenTTDBaseStation *s) noexcept { const PersistentStorage *psa = Station::From(s->shell)->airport.psa; return psa == nullptr ? nullptr : psa->record; }
inline void RustStationSetAirportPSA(OpenTTDBaseStation *s, PersistentStorage *psa) noexcept { Station::From(s->shell)->airport.psa = psa; }
inline uint8_t RustStationAirportLayout(const OpenTTDBaseStation *st) noexcept { return Station::From(st->shell)->airport.layout; }
inline uint8_t RustStationAirportType(const OpenTTDBaseStation *s) noexcept { return Station::From(s->shell)->airport.type; }
inline Direction RustStationAirportRotation(const OpenTTDBaseStation *s) noexcept { return Station::From(s->shell)->airport.rotation; }
inline void RustStationRailTriggers(OpenTTDBaseStation *st, uint16_t triggers) noexcept { st->shell->cached_anim_triggers.Set(StationAnimationTriggers{triggers}); }
inline void RustStationDeleteAirportStorage(OpenTTDBaseStation *st) noexcept { delete Station::From(st->shell)->airport.psa; }
inline Industry *RustStationAssociatedIndustry(OpenTTDBaseStation *st) noexcept { return Station::From(st->shell)->industry; }
inline void RustStationClearName(OpenTTDBaseStation *st) noexcept { st->shell->name.clear(); }
inline void RustStationClearCachedName(OpenTTDBaseStation *st) noexcept { st->shell->cached_name.clear(); }
inline void RustStationSetName(OpenTTDBaseStation *st, const uint8_t *text, size_t length) noexcept { st->shell->name.assign(reinterpret_cast<const char *>(text), length); }
inline void RustWaypointSetRoad(OpenTTDBaseStation *st) noexcept { SetBit(Waypoint::From(st->shell)->waypoint_flags, WPF_ROAD); }
inline void RustWaypointDefaultName(OpenTTDBaseStation *st) noexcept { MakeDefaultName(Waypoint::From(st->shell)); }
inline void RustMakeBuoy(uint32_t tile, uint16_t id, WaterClass water) noexcept { MakeBuoy(TileIndex{tile}, StationID(id), water); }
inline void RustMakeRailWaypoint(uint32_t tile, uint8_t owner, uint16_t id, uint8_t axis, uint8_t gfx, RailType rt) noexcept { MakeRailWaypoint(TileIndex{tile}, Owner(owner), StationID(id), static_cast<Axis>(axis), gfx, rt); }
inline bool RustStationRoadWaypoint(OpenTTDBaseStation *st) noexcept { return HasBit(Waypoint::From(st->shell)->waypoint_flags, WPF_ROAD); }
inline void RustStationClearAirport(OpenTTDBaseStation *st) noexcept { Station::From(st->shell)->airport.Clear(); }
inline uint32_t Aircraft_airport_tile(const OpenTTDBaseStation *s) noexcept
{
	return RustStationAirportTile(s);
}

inline uint8_t Aircraft_rotation(const OpenTTDBaseStation *s) noexcept
{
	return RustStationAirportRotation(s);
}

inline uint8_t Aircraft_airport_width(const OpenTTDBaseStation *s) noexcept { return Station::From(s->shell)->airport.w; }
inline uint8_t Aircraft_airport_height(const OpenTTDBaseStation *s) noexcept { return Station::From(s->shell)->airport.h; }

inline uint8_t Aircraft_airport_type(const OpenTTDBaseStation *s) noexcept
{
	return RustStationAirportType(s);
}

inline uint8_t RustAirportDeltaZ(const AirportFTAClass *airport) noexcept { return airport->delta_z; }

/* The existing aircraft table retains its opaque pointers and return widths. */
inline uint8_t OpenTTDAirportDeltaZ(const void *airport) noexcept { return RustAirportDeltaZ(static_cast<const AirportFTAClass *>(airport)); }
inline uint8_t RustStationTileRandomBits(uint32_t tile) noexcept { return GetStationTileRandomBits(TileIndex{tile}); }
inline uint16_t RustStationRandomBits(OpenTTDBaseStation *st) noexcept { return st->shell->random_bits; }
inline uint8_t RustStationWaitingTriggers(OpenTTDBaseStation *st) noexcept { return st->shell->waiting_random_triggers.base(); }
inline void RustStationSetWaitingTriggers(OpenTTDBaseStation *station, uint8_t triggers) noexcept { station->shell->waiting_random_triggers = StationRandomTriggers(triggers); }
inline void RustStationSetRandomBits(OpenTTDBaseStation *station, uint16_t bits) noexcept { station->shell->random_bits = bits; }
inline uint64_t RustStationCachedCargoTriggers(OpenTTDBaseStation *station) noexcept { return station->shell->cached_cargo_triggers; }
inline bool RustStationSignValid(OpenTTDBaseStation *st) noexcept { return st->shell->sign.kdtree_valid; }
inline void RustStationListClassesInvalidate() noexcept { InvalidateWindowClassesData(WC_STATION_LIST, 0); }
inline uint8_t RustStationIndustryType(OpenTTDBaseStation *st) noexcept { return Station::From(st->shell)->indtype; }
inline void RustStationSetIndustryType(OpenTTDBaseStation *st, uint8_t type) noexcept { Station::From(st->shell)->indtype = type; }
inline const GoodsEntry *RustStationGoodsEntry(OpenTTDBaseStation *st, uint8_t cargo) noexcept { return &Station::From(st->shell)->goods[cargo]; }
#endif /* RUST_SERVICES_STATION_H */
