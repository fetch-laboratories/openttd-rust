/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */
/** @file aircraft_adapter.hpp Canonical pool observations and direct shared leaves. */
#include "aircraft_table.h"
#include "vehicle_services.h"
#include "engine_services.h"
#include "services_station.h"
#include "vehicle_transaction_ffi.h"
/* The Rust shared definitions these values name: airport.rs, sound_type.rs, aircraft.rs. */
static_assert(ORIGINAL_SAMPLE_COUNT == 73 && TERMGROUP == 255);
static_assert(to_underlying(AirportBlock::RunwayIn) == 8 && to_underlying(AirportBlock::RunwayInOut) == 8 && to_underlying(AirportBlock::RunwayIn2) == 29);
static_assert(to_underlying(AirportBlock::Term7) == 22 && to_underlying(AirportBlock::Term8) == 23 && to_underlying(AirportBlock::Helipad3) == 24);
static_assert(to_underlying(AirportBlock::Nothing) == 30 && to_underlying(AirportBlock::Zeppeliner) == 62 && to_underlying(AirportBlock::AirportClosed) == 63);

/* Resolve each live shell/private owner once. Disaster helpers retain null State.
 * The record contains opaque pointers only; Rust never views C++ object layout. */

static void OPENTTD_RUST_CALL Aircraft_viewport(OpenTTDAircraftVehicle vehicle) noexcept
{
	Aircraft *v = Aircraft::From(VehicleOf(vehicle.handle)); RustVehicleUpdateViewport(v, true, false);
}

static void OPENTTD_RUST_CALL Aircraft_rotor_image(OpenTTDAircraftVehicle vehicle) noexcept
{
	Aircraft *v = Aircraft::From(VehicleOf(vehicle.handle)); GetRotorImage(v, EIT_ON_MAP, &v->Next()->Next()->Record().sprite_seq);
}

static bool OPENTTD_RUST_CALL Aircraft_rotor_image_if_changed(OpenTTDAircraftVehicle vehicle) noexcept
{
	Aircraft *v = Aircraft::From(VehicleOf(vehicle.handle)); Aircraft *rotor = v->Next()->Next(); VehicleSpriteSeq seq;
	GetRotorImage(v, EIT_ON_MAP, &seq); if (rotor->Record().sprite_seq == seq) return true; rotor->Record().sprite_seq = seq; return false;
}

static void OPENTTD_RUST_CALL Aircraft_update_rotor_image(OpenTTDAircraftVehicle vehicle) noexcept
{
	Aircraft *v = Aircraft::From(VehicleOf(vehicle.handle)); Aircraft *rotor = v->Next()->Next(); VehicleSpriteSeq seq;
	GetRotorImage(v, EIT_ON_MAP, &seq); rotor->Record().sprite_seq = seq;
}

static const OpenTTDAircraftLeaves _aircraft_leaves{
	.mass = &GetVehicleMassServices(),
	.rotor_image = Aircraft_rotor_image,
	.rotor_image_if_changed = Aircraft_rotor_image_if_changed,
	.shared = &GetRustSharedServices(),
	.update_rotor_image = Aircraft_update_rotor_image,
	.vehicle = &GetRustVehicleServices(),
	.viewport = Aircraft_viewport,
};
const OpenTTDAircraftLeaves &GetRustAircraftLeaves() noexcept { return _aircraft_leaves; }

void UpdateAircraftCache(Aircraft *v, bool update_range) { openttd_rust_aircraft_cache(&_aircraft_leaves, RustAircraftVehicle(v), update_range); }
