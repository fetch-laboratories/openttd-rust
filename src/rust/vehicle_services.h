/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file vehicle_services.h Game-side handle conversion and GroundVehicle services for Rust ports. */
#ifndef RUST_VEHICLE_SERVICES_H
#define RUST_VEHICLE_SERVICES_H
#include "vehicle_ffi.h"
#include "services_viewport.h"
#include "byte_span_ffi.h"
#include "../ground_vehicle.hpp"
#include "../engine_base.h"
#include "../vehicle_func.h"
#include "../newgrf.h"
#include "../newgrf_engine.h"
#include "../newgrf_commons.h"
#include "services_newgrf.h"
#include "../window_func.h"
#include "../texteff.hpp"

struct OpenTTDAircraftState;

/** The Rust handle of a live vehicle; null stays null. */
inline OpenTTDVehicle *RustVehicle(const Vehicle *v) noexcept { return v == nullptr ? nullptr : v->record; }
/** The vehicle behind a Rust handle. */
inline Vehicle *VehicleOf(OpenTTDVehicle *v) noexcept { return Vehicle::FromRecord(v); }
inline const Vehicle *VehicleOf(const OpenTTDVehicle *v) noexcept { return Vehicle::FromRecord(v); }

inline void RustVehicleInvalidateDepotTile(TileIndex tile) noexcept { InvalidateWindowData(WC_VEHICLE_DEPOT, tile); }
inline void RustVehicleInvalidateDepot(const Vehicle *v) noexcept { RustVehicleInvalidateDepotTile(v->GetTile()); }
template <class T> inline void RustVehicleUpdateViewport(T *v, bool update_delta, bool force) noexcept { v->UpdateViewport(update_delta, force); }
template <typename Handle> inline void RustVehicleUpdateDelta(Handle handle) noexcept
{
	Vehicle *v;
	if constexpr (std::is_same_v<Handle, OpenTTDVehicle *>) { v = VehicleOf(handle); }
	else if constexpr (std::is_pointer_v<Handle>) { v = reinterpret_cast<Vehicle *>(handle); }
	else if constexpr (requires { handle.handle; }) { v = VehicleOf(handle.handle); }
	else { v = VehicleOf(handle.record); }
	v->UpdateDeltaXY();
}
/** The deletion's last operations over the shell, beside the viewport hash in vehicle.cpp. */
void RustVehicleDestroy(OpenTTDVehicle *v) noexcept;
void RustVehicleRemoveFromViewportHash(OpenTTDVehicle *record) noexcept;
inline void RustVehiclePlayLeaveSound(OpenTTDVehicle *v) noexcept { VehicleOf(v)->PlayLeaveStationSound(); }
inline void RustVehicleHideFilling(OpenTTDVehicle *v) noexcept { HideFillingPercent(&v->fill_percent_te_id); }
inline bool RustVehicleCanAllocate(size_t count) noexcept { return Vehicle::CanAllocateItem(count); }
inline void RustVehicleShowNewGRFError(EngineID engine, StringID first, StringID second, GRFBug bug, bool critical) noexcept { ShowNewGrfVehicleError(engine, first, second, bug, critical); }

/** Shared ascending vehicle pool traversal for lifecycle and fleet ports. */
inline OpenTTDVehicle *RustNextVehicle(uint32_t from) noexcept
{
	for (Vehicle *v : Vehicle::Iterate(from)) return RustVehicle(v);
	return nullptr;
}

/** Shared native field definitions, also used by bundled observations. */
inline const OpenTTDEngine *RustEngine(const Engine *e) noexcept { return e == nullptr ? nullptr : &e->Record(); }
inline const Engine *EngineOf(const OpenTTDEngine *e) noexcept { return e == nullptr ? nullptr : e->shell; }


#endif /* RUST_VEHICLE_SERVICES_H */
