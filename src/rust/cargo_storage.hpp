/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cargo_storage.hpp Cargo services and the native facade of the cargo lists. */
#include "services_ffi.h"
static OpenTTDCargoFlowMap *CargoFlowMap(const GoodsEntry *ge) noexcept
{
	return ge->HasData() ? ge->GetData().flows.RustState() : nullptr;
}
static const OpenTTDCargoStorageServices _cargo_storage_services = {
	.flow_map = CargoFlowMap,
	.payment = &GetRustCargoServices(),
	.shared = &_rust_shared_services,
};

/** Whether @a count more cargo packets fit in the pool (CargoPacket::CanAllocateItem). */
bool CanAllocateCargoPacket(size_t count) { return openttd_rust_pool_can_allocate(openttd_rust_cargo_packet_pool(), count) != 0; }
/** A new cargo packet of the pool, as loading an old save makes one. */
CargoPacket *NewCargoPacket(uint16_t count, uint16_t periods_in_transit, StationID first_station, TileIndex source_xy, Money feeder_share)
{
	return openttd_rust_cargo_packet_new(&_rust_shared_services, count, periods_in_transit, first_station.base(), source_xy.base(), feeder_share.base());
}

template <class Tinst, class Tcont>
CargoList<Tinst, Tcont>::CargoList() : state(openttd_rust_cargo_list_new(std::is_same_v<Tinst, VehicleCargoList>)) {}
template <class Tinst, class Tcont>
CargoList<Tinst, Tcont>::~CargoList() { openttd_rust_cargo_list_destroy(this->state); }
template <class Tinst, class Tcont>
void CargoList<Tinst, Tcont>::OnCleanPool() { openttd_rust_cargo_list_clear(this->state); }
template <class Tinst, class Tcont>
OpenTTDCargoListFields CargoList<Tinst, Tcont>::Export() const { OpenTTDCargoListFields f; openttd_rust_cargo_list_export(this->state, &f); return f; }
template <class Tinst, class Tcont>
void CargoList<Tinst, Tcont>::ImportMeta(const OpenTTDCargoListFields &fields) { openttd_rust_cargo_list_import(this->state, &fields); }
template <class Tinst, class Tcont>
std::unique_ptr<const Tcont> CargoList<Tinst, Tcont>::Packets() const
{
	auto result = std::make_unique<Tcont>();
	openttd_rust_cargo_list_snapshot(this->state, result.get(), [](void *context, uint16_t key, CargoPacket *cp) noexcept {
		if constexpr (std::is_same_v<Tinst, VehicleCargoList>) static_cast<Tcont *>(context)->push_back(cp);
		else {
			auto &packets = (*static_cast<Tcont *>(context))[StationID(key)];
			if (cp != nullptr) packets.push_back(cp);
		}
	});
	return result;
}
template <class Tinst, class Tcont>
void CargoList<Tinst, Tcont>::ImportPackets(const Tcont &packets)
{
	openttd_rust_cargo_list_clear(this->state);
	if constexpr (std::is_same_v<Tinst, VehicleCargoList>) {
		for (CargoPacket *cp : packets) openttd_rust_cargo_list_insert(this->state, 0, cp);
	} else {
		for (auto &pair : packets) {
			openttd_rust_cargo_list_insert(this->state, pair.first.base(), nullptr);
			for (CargoPacket *cp : pair.second) openttd_rust_cargo_list_insert(this->state, pair.first.base(), cp);
		}
	}
}
template <class Tinst, class Tcont>
void CargoList<Tinst, Tcont>::InvalidateCache() { openttd_rust_cargo_list_rebuild(this->state); }

StationID VehicleCargoList::GetFirstStation() const { return StationID(openttd_rust_cargo_list_first(this->state)); }
StationID StationCargoList::GetFirstStation() const { return StationID(openttd_rust_cargo_list_first(this->state)); }
void VehicleCargoList::Append(CargoPacket *cp, MoveToAction action) { openttd_rust_vehicle_cargo_list_append(this->state, cp, action); }
void StationCargoList::Append(CargoPacket *cp, StationID next) { openttd_rust_station_cargo_list_append(this->state, cp, next.base()); }
uint VehicleCargoList::Truncate(uint amount) { return openttd_rust_vehicle_cargo_list_truncate(this->state, amount); }
uint StationCargoList::Truncate(uint amount) { return openttd_rust_station_cargo_list_truncate(this->state, &_cargo_storage_services, amount); }

template class CargoList<VehicleCargoList, CargoPacketList>;
template class CargoList<StationCargoList, StationCargoPacketMap>;

const OpenTTDCargoStorageServices *CargoStorageServices() { return &_cargo_storage_services; }
