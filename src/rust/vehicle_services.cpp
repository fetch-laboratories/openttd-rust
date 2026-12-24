/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file vehicle_services.cpp Shared typed vehicle and map services for Rust ports. */
#include "../stdafx.h"
#include "vehicle_ffi.h"
#include "vehicle_services_table.h"
#include "vehicle_scheduler_table.h"
#include "vehicle_services.h"
#include "orders_ffi.h"
#include "station_service_ffi.h"
#include "vehicle_visits_ffi.h"
#include "command_cost_ffi.h"
#include "tile_animation_services.h"
#include "engine_services.h"
#include "services_newgrf.h"
#include "../vehicle_func.h"
#include "../order_func.h"
#include "../newgrf_engine.h"
#include "../newgrf_text.h"
#include "../engine_base.h"
#include "../newgrf_sound.h"
#include "../newgrf_callbacks.h"
#include "../sound_func.h"
#include "../effectvehicle_func.h"
#include "../economy_type.h"
#include "../station_map.h"
#include "../depot_map.h"
#include "../rail_map.h"
#include "../tunnelbridge_map.h"
#include "../bridge.h"
#include "../tile_cmd.h"
#include "../track_type.h"
#include "../window_func.h"
#include "../sound_type.h"
#include "../aircraft.h"
#include "../disaster_vehicle.h"
#include "../roadveh.h"
#include "../ship.h"
#include "../train.h"
#include "../station_base.h"
#include "vehicle_maintenance_ffi.h"
#include "clock_ffi.h"
#include "aircraft_ffi.h"
#include "disaster_ffi.h"
#include "road_ffi.h"
#include "ship_control_ffi.h"
#include "train_ffi.h"
#include "fleet_ffi.h"
#include "services_ffi.h"
#include "company_identity_ffi.h"
#include "company_services.h"
#include "environment_services.h"
#include "../company_base.h"
#include "../company_func.h"
#include "../effectvehicle_base.h"
#include "../disaster_vehicle.h"
#include "../depot_func.h"
#include "../group_gui.h"
#include "../vehicle_gui.h"
#include "../table/strings.h"

OpenTTDAircraftVehicle RustAircraftVehicle(Vehicle *v) noexcept
{
	if (v == nullptr) return {nullptr, nullptr};
	return {RustVehicle(v), v->Record().aircraft};
}


#include "../safeguards.h"




/* Values the Rust vehicle ports name. */
static_assert(MP_ROAD == 2 && MP_STATION == 5 && MP_TUNNELBRIDGE == 9);
static_assert(OT_GOTO_STATION == 1 && OT_GOTO_DEPOT == 2 && OT_LOADING == 3 && OT_LEAVESTATION == 4);
static_assert(VehStates{VehState::Hidden}.base() == 1 && VehStates{VehState::Stopped}.base() == 2 && VehStates{VehState::AircraftBroken}.base() == 64 && VehStates{VehState::Crashed}.base() == 128);
static_assert(VehicleEnterTileStates{VehicleEnterTileState::EnteredWormhole}.base() == 2 && VehicleEnterTileStates{VehicleEnterTileState::CannotEnter}.base() == 4);
static_assert(AM_REALISTIC == 1 && INVALID_TRACKDIR == 0xFF && INVALID_PRICE == 0xFF && CALLBACK_FAILED == 0xFFFF && VEHICLE_LENGTH == 8);
static_assert(EngineID::Invalid().base() == 0xFFFF);
static_assert(CalendarTime::DAYS_IN_YEAR == 365 && CalendarTime::DAYS_IN_LEAP_YEAR == 366 && Ticks::DAY_TICKS == 74);
static_assert(SND_19_DEPARTURE_OLD_RV_1 == 23 && SND_1A_DEPARTURE_OLD_RV_2 == 24);
static_assert(PROP_AIRCRAFT_SPEED == 0x0C && CBID_VEHICLE_LENGTH == 0x11 && CBID_VEHICLE_32DAY_CALLBACK == 0x32);
static_assert(VSE_START == 1 && VSE_BREAKDOWN == 3 && VSE_RUNNING == 4 && VSE_TOUCHDOWN == 5 && VSE_RUNNING_16 == 7 && VSE_STOPPED_16 == 8);
static_assert(HVOT_BUS == 4 && HVOT_TRUCK == 8);

static void OPENTTD_RUST_CALL VehicleSvcBaseViewport(OpenTTDVehicle *v) noexcept { VehicleOf(v)->Vehicle::UpdateViewport(true); }
static const OpenTTDOrdersLeaves *VehicleOrders() noexcept { return &GetRustOrdersLeaves(); }


static void OPENTTD_RUST_CALL VehicleSvcLengthChanged(OpenTTDVehicle *v) noexcept { VehicleLengthChanged(VehicleOf(v)); }
static bool OPENTTD_RUST_CALL VehicleSvcPlayVehicleSound(OpenTTDVehicle *v, VehicleSoundEvent event) noexcept { return PlayVehicleSound(VehicleOf(v), event); }
static void OPENTTD_RUST_CALL VehicleSvcPlaySound(OpenTTDVehicle *v, uint16_t sound) noexcept { SndPlayVehicleFx(static_cast<SoundID>(sound), VehicleOf(v)); }
/** `new T()` for the class of a vehicle type; `VEH_INVALID` is the temporary of `CountArticulatedParts`. */
static OpenTTDVehicle *VehicleSvcNew(VehicleType type) noexcept
{
	switch (type) {
		case VEH_TRAIN: return (new Train())->record;
		case VEH_ROAD: return (new RoadVehicle())->record;
		case VEH_SHIP: return (new Ship())->record;
		case VEH_AIRCRAFT: return (new Aircraft())->record;
		case VEH_EFFECT: return (new EffectVehicle())->record;
		case VEH_DISASTER: return (new DisasterVehicle())->record;
		case VEH_INVALID: return (new Vehicle())->record;
		default: NOT_REACHED();
	}
}







static_assert(AIR_SHADOW == 4);

constinit const OpenTTDVehicleServices _rust_vehicle_services{
	.base_viewport = VehicleSvcBaseViewport,
	.can_allocate = RustVehicleCanAllocate,
	.delete_depot_highlight = [](OpenTTDVehicle *v) noexcept { DeleteDepotHighlightOfVehicle(VehicleOf(v)); },
	.delete_group_highlight = [](OpenTTDVehicle *v) noexcept { DeleteGroupHighlightOfVehicle(VehicleOf(v)); },
	.destroy = RustVehicleDestroy,
	.engine_pool = &_engine_pool.descriptor,
	.get_image = [](OpenTTDVehicle *v) noexcept { VehicleOf(v)->GetImage(VehicleOf(v)->GetDirection(), EIT_ON_MAP, &v->sprite_seq); },
	.length_changed = VehicleSvcLengthChanged,
	.load_viewport = [](OpenTTDVehicle *v) noexcept { Vehicle *u = VehicleOf(v); u->coord.left = INVALID_COORD; u->sprite_cache.old_coord.left = INVALID_COORD; u->UpdateViewport(false); },
	.maintenance = &_rust_vehicle_maintenance_services,
	.mark_all_viewports_dirty = [](OpenTTDVehicle *v) noexcept { VehicleOf(v)->MarkAllViewportsDirty(); },
	.new_vehicle = VehicleSvcNew,
	.newgrf = []() noexcept { return &GetRustVehicleResolverServices(); },
	.orders = VehicleOrders,
	.play_leave_station_sound = RustVehiclePlayLeaveSound,
	.play_sound = VehicleSvcPlaySound,
	.play_vehicle_sound = VehicleSvcPlayVehicleSound,
	.remove_from_viewport_hash = RustVehicleRemoveFromViewportHash,
	.show_newgrf_vehicle_error = [](uint16_t engine, uint32_t part1, uint32_t part2, GRFBug bug, bool critical) noexcept { RustVehicleShowNewGRFError(EngineID(engine), StringID(part1), StringID(part2), bug, critical); },
	.stop_global_follow = [](OpenTTDVehicle *v) noexcept { StopGlobalFollowVehicle(VehicleOf(v)); },
	.update_delta = RustVehicleUpdateDelta<OpenTTDVehicle *>,
	.visits = RustVehicleVisits,
};

const OpenTTDVehicleServices &GetRustVehicleServices() noexcept
{
	return _rust_vehicle_services;
}

const OpenTTDGroundServices _rust_ground_services{
	.physics = &GetRustGroundPhysicsServices(),
};


/**
 * Allocate a vehicle at a given index, for the loaders in Rust, which have raised the pool's errors.
 * @param type The type of the vehicle.
 * @param index The free index.
 * @return The record of the new vehicle.
 */
static OpenTTDVehicle *OPENTTD_RUST_CALL NewVehicleAt(uint8_t type, uint32_t index) noexcept
{
	switch (type) {
		case VEH_TRAIN:    return (new (VehicleID(index)) Train())->record;
		case VEH_ROAD:     return (new (VehicleID(index)) RoadVehicle())->record;
		case VEH_SHIP:     return (new (VehicleID(index)) Ship())->record;
		case VEH_AIRCRAFT: return (new (VehicleID(index)) Aircraft())->record;
		case VEH_EFFECT:   return (new (VehicleID(index)) EffectVehicle())->record;
		case VEH_DISASTER: return (new (VehicleID(index)) DisasterVehicle())->record;
		default: NOT_REACHED();
	}
}

const OpenTTDVehicleSchedulerServices &GetRustVehicleSchedulerServices() noexcept
{
	static const OpenTTDVehicleSchedulerServices services{
		.aircraft = &GetRustAircraftLeaves(),
		.disaster = &DisasterServices(),
		.new_vehicle_at = NewVehicleAt,
		.pool = &_vehicle_pool.descriptor,
		.road = &GetRustRoadLeaves(),
		.shared = &GetRustSharedServices(),
		.ship = &GetRustShipServices(),
		.train = &GetTrainServices(),
		.vehicle = &_rust_vehicle_services,
	};
	return services;
}

static_assert(to_underlying(EngineMiscFlag::NoBreakdownSmoke) == 6);
static_assert(to_underlying(LandscapeType::Toyland) == 3);
static_assert(EconomyTime::DAYS_IN_ECONOMY_MONTH == 30 && CalendarTime::DAYS_IN_LEAP_YEAR == 366);
static_assert(SND_0F_BREAKDOWN_ROADVEHICLE == 13 && SND_10_BREAKDOWN_TRAIN_SHIP == 14 && SND_35_BREAKDOWN_ROADVEHICLE_TOYLAND == 53 && SND_3A_BREAKDOWN_TRAIN_SHIP_TOYLAND == 58);
const OpenTTDVehicleMaintenanceServices _rust_vehicle_maintenance_services{
	.clock = &GetRustClockServices(),
	.company = &GetRustCompanyIdentityServices(),
	.group = &FleetGroupServices(),
	.shared = &GetRustSharedServices(),
	.transaction = &FleetTransactionServices(),
};


#include "service_table_check.hpp"
#include "abi-visit-OpenTTDVehicleServices.hpp"
bool CheckAbi_vehicle_services() { return AbiServicesComplete(GetRustVehicleServices()); }
