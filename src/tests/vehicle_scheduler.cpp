/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file vehicle_scheduler.cpp The native vehicle shells, their pool records and the native tile iterator. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../roadveh.h"
#include "../vehicle_func.h"
#include "../openttd.h"
#include "../map_func.h"
#include "../tile_map.h"
#include "../landscape.h"
#include "../rust/vehicle_services.h"
#include "../rust/vehicle_maintenance_ffi.h"
#include "../newgrf_sound.h"
#include "abi_layout.hpp"
#include "../rust/fleet_table.h"
#include "../../tools/simulation/session-fixture.hpp"
#include "../rust/company_adapter.h"
#include "../rust/company_identity_ffi.h"
#include "../rust/session_ffi.h"
#include "../rust/orders_table.h"
#include "../rust/vehicle_services_table.h"
#include "../safeguards.h"

/* Observe actual C++ owner-member teardown, which the raw Rust pool fixture cannot reach. */
struct PoolRecordLifetimeVehicle final : Vehicle {
	PoolRecordLifetimeVehicle() : Vehicle(VEH_EFFECT)
	{
		const auto &slot = _vehicle_pool.descriptor->slots[this->index.base()];
		CHECK(slot.shell == this);
		CHECK(slot.record == this->record);
	}
	~PoolRecordLifetimeVehicle() override
	{
		const auto &slot = _vehicle_pool.descriptor->slots[this->index.base()];
		CHECK(slot.shell == this);
		CHECK(slot.record == this->record);
	}
	static void operator delete(void *memory, size_t size)
	{
		auto *shell = static_cast<PoolRecordLifetimeVehicle *>(memory);
		{
			const auto &slot = _vehicle_pool.descriptor->slots[shell->index.base()];
			CHECK(slot.shell == memory);
			CHECK(slot.record == nullptr); // BaseVehicle retired its owner before sized delete.
		}
		VehiclePool::PoolItem<&_vehicle_pool>::operator delete(memory, size);
	}
};
TEST_CASE("Vehicle pool - native owner record publication and retirement")
{
	struct Restore { ~Restore() { _vehicle_pool.CleanPool(); } } restore;
	_vehicle_pool.CleanPool();
	REQUIRE(Vehicle::CanAllocateItem());
	auto *shell = new PoolRecordLifetimeVehicle();
	const auto id = shell->index;
	CHECK(_vehicle_pool.descriptor->items == 1);
	/* An unrelated shell/record cannot attach to this live ID or retire its owner. */
	OpenTTDVehicle unrelated{};
	_vehicle_pool.BindRecord(id.base(), nullptr, &unrelated);
	_vehicle_pool.RetireRecord(id.base(), nullptr, shell->record);
	CHECK(_vehicle_pool.descriptor->slots[id.base()].record == shell->record);
	openttd_rust_vehicle_delete(shell->record, &GetRustVehicleServices());
	CHECK(_vehicle_pool.descriptor->slots[id.base()].shell == nullptr);
	CHECK(_vehicle_pool.descriptor->slots[id.base()].record == nullptr);
	CHECK(_vehicle_pool.descriptor->items == 0);
	REQUIRE(Vehicle::CanAllocateItem());
	new PoolRecordLifetimeVehicle();
	CHECK(Vehicle::IsValidID(id)); // The original lowest free ID is reused.
	_vehicle_pool.CleanPool(); // Native typed deletion observes the same owner order.
	CHECK(_vehicle_pool.descriptor->first_unused == 0);
	CHECK(_vehicle_pool.descriptor->slots.empty());
}

TEST_CASE("Vehicle records - distinct native shells and inline scalar aliases")
{
	REQUIRE(Vehicle::CanAllocateItem());
	auto *v = new Vehicle(VEH_ROAD);
	auto *record = RustVehicle(v);
	CHECK(static_cast<void *>(record) != static_cast<void *>(v));
	CHECK(record == &v->Record());
	CHECK(VehicleOf(record) == v);
	CHECK(RustVehicle(nullptr) == nullptr);
	CHECK(VehicleOf(static_cast<OpenTTDVehicle *>(nullptr)) == nullptr);
	record->x_pos = -31; record->y_pos = 49; record->z_pos = 77;
	record->cur_speed = 123; record->direction = DIR_SW;
	CHECK(v->Record().x_pos == -31);
	CHECK(v->Record().y_pos == 49);
	CHECK(v->Record().z_pos == 77);
	CHECK(v->Record().cur_speed == 123);
	CHECK(v->GetDirection() == DIR_SW);
	v->SetDirection(DIR_NE);
	CHECK(record->direction == DIR_NE);
	/* A road vehicle's deletion updates its company, which this base shell has none of. */
	v->SetType(VEH_EFFECT);
	openttd_rust_vehicle_delete(v->record, &GetRustVehicleServices());
}
/* The native VehiclesOnTile iterator copies its cursor, and the ground check reads the real map
 * height. Retires with the native iterator and the native map height. */
TEST_CASE("Vehicle occupancy - native tile links and copied cursors")
{
	Map::Allocate(64, 64);
	REQUIRE(Vehicle::CanAllocateItem(2));
	auto *a = new Vehicle(VEH_ROAD), *b = new Vehicle(VEH_ROAD);
	a->SetTile(TileXY(1, 1));
	b->SetTile(TileXY(1, 1));
	for (auto t : {TileXY(1, 1), TileXY(2, 1), TileXY(1, 2), TileXY(2, 2)}) SetTileHeight(t, 1);
	a->Record().z_pos = b->Record().z_pos = 8;
	a->UpdatePosition(); b->UpdatePosition();
	/* The ground check reads the real map height. */
	REQUIRE(GetTileMaxPixelZ(a->GetTile()) == 8);
	CHECK(EnsureNoVehicleOnGround(a->GetTile()).Failed());
	a->Record().z_pos = b->Record().z_pos = 9;
	CHECK(EnsureNoVehicleOnGround(a->GetTile()).Succeeded());
	auto it = VehiclesOnTile(a->GetTile()).begin(), copy = it;
	CHECK(*it == b);
	openttd_rust_occupancy_update(nullptr, RustVehicle(b), true);
	++it; ++copy;
	CHECK(*it == a); CHECK(it == copy);
	ResetVehicleHash();
	/* As above: these base shells have no company. */
	for (Vehicle *v : {b, a}) { v->SetType(VEH_EFFECT); openttd_rust_vehicle_delete(v->record, &GetRustVehicleServices()); }
}
