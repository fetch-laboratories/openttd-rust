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

static const OpenTTDAircraftLeaves _aircraft_leaves{
	.mass = &GetVehicleMassServices(),
	.shared = &GetRustSharedServices(),
	.vehicle = &GetRustVehicleServices(),
	.viewport = Aircraft_viewport,
};
const OpenTTDAircraftLeaves &GetRustAircraftLeaves() noexcept { return _aircraft_leaves; }
