/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file orders_ffi.h Canonical order, shared-list and timetable owners. */
#ifndef RUST_ORDERS_FFI_H
#define RUST_ORDERS_FFI_H
#include "byte_span_ffi.h"

/** Opaque live native entity, distinct from Rust-owned boundary state. */
struct OrderList;
struct Vehicle;
#include <cstddef>
#include <cstdint>
#include <new>
struct OpenTTDOrderListRecord;
/**
 * The vehicle's link to its order list: the record of a live list, or null. Rust reads the
 * record; C++ reaches the shell inline from it. While a save loads it holds the reference
 * number until the pointers are fixed. The member functions are defined in order_base.h.
 */
struct OrderListLink {
	OpenTTDOrderListRecord *record;
	inline operator OrderList *() const noexcept;
	inline OrderListLink &operator=(OrderList *list) noexcept;
	inline OrderList *operator->() const noexcept;
};
struct OpenTTDOrder;
/**
 * The storage of a vehicle's current order. The game constructs its Order here, which
 * Vehicle::GetCurrentOrder names; Get names the members it shares with Rust. A byte array
 * provides storage for either, so the state around it keeps its lifetime.
 */
struct OrderStorage {
	alignas(uint16_t) std::byte bytes[12]{};
	inline OpenTTDOrder &Get() noexcept;
};
#include "abi-record-order.h"
static_assert(sizeof(OrderStorage) == sizeof(OpenTTDOrder) && alignof(OrderStorage) == alignof(OpenTTDOrder));
inline OpenTTDOrder &OrderStorage::Get() noexcept { return *std::launder(reinterpret_cast<OpenTTDOrder *>(this->bytes)); }
#include "abi-record-order_list.h"
struct OldOrderSaveLoadItem;
struct OpenTTDOrdersClosest { uint32_t tile; uint16_t destination; uint8_t reverse, found; };
struct OpenTTDOrdersLeaves;
struct OpenTTDVehicle;
extern "C" {
void openttd_rust_order_free(void *);
void openttd_rust_order_station(void *, uint16_t);
void openttd_rust_order_depot(void *, uint16_t, uint8_t, uint8_t, uint8_t, uint8_t);
void openttd_rust_order_waypoint(void *, uint16_t);
void openttd_rust_order_loading(void *, uint8_t);
void openttd_rust_order_dummy(void *);
void openttd_rust_order_conditional(void *, uint8_t);
void openttd_rust_order_implicit(void *, uint16_t);
void openttd_rust_order_refit(void *, uint8_t);
uint8_t openttd_rust_order_equals(const void *, const void *);
void openttd_rust_order_assign(void *, const void *);
uint32_t openttd_rust_order_location(const void *, OpenTTDVehicle *, uint8_t, const OpenTTDOrdersLeaves *);
uint32_t openttd_rust_order_distance(uint8_t, uint8_t, OpenTTDVehicle *, int32_t, const OpenTTDOrdersLeaves *);
void openttd_rust_list_init(OpenTTDOrderListRecord *, OpenTTDVehicle *);
void openttd_rust_list_free(OpenTTDOrderListRecord *, uint8_t, const OpenTTDOrdersLeaves *);
void openttd_rust_list_stopping(OpenTTDOrderListRecord *, void *, OpenTTDVehicle *, uint8_t, uint32_t, const OpenTTDOrdersLeaves *);
void openttd_rust_list_insert(OpenTTDOrderListRecord *, const void *, uint8_t, const OpenTTDOrdersLeaves *);
uint8_t openttd_rust_list_complete(OpenTTDOrderListRecord *);
void openttd_rust_add_shared(OpenTTDVehicle *, OpenTTDVehicle *, const OpenTTDOrdersLeaves *);
void openttd_rust_delete_implicit(OpenTTDVehicle *, const OpenTTDOrdersLeaves *);
uint8_t openttd_rust_wait_unbunching(OpenTTDVehicle *, const OpenTTDOrdersLeaves *);
void openttd_rust_leave_unbunching(OpenTTDVehicle *, const OpenTTDOrdersLeaves *);
void openttd_rust_increment_implicit(OpenTTDVehicle *, const OpenTTDOrdersLeaves *);
void openttd_rust_increment_real(OpenTTDVehicle *, const OpenTTDOrdersLeaves *);
void openttd_rust_update_real(OpenTTDVehicle *);
void openttd_rust_insert_order(OpenTTDVehicle *, const void *, uint8_t, const OpenTTDOrdersLeaves *);
void openttd_rust_delete_vehicle_orders(OpenTTDVehicle *, uint8_t, uint8_t, const OpenTTDOrdersLeaves *);
uint8_t openttd_rust_process_orders(OpenTTDVehicle *, const OpenTTDOrdersLeaves *);
void openttd_rust_remove_destination(uint8_t, uint16_t, uint8_t, const OpenTTDOrdersLeaves *);
void openttd_rust_command_insert(uint16_t, uint32_t, uint8_t, const void *, void *, const OpenTTDOrdersLeaves *);
void openttd_rust_command_delete(uint16_t, uint32_t, uint8_t, void *, const OpenTTDOrdersLeaves *);
void openttd_rust_command_skip(uint16_t, uint32_t, uint8_t, void *, const OpenTTDOrdersLeaves *);
void openttd_rust_command_move(uint16_t, uint32_t, uint8_t, uint8_t, void *, const OpenTTDOrdersLeaves *);
void openttd_rust_command_modify(uint16_t, uint32_t, uint8_t, uint8_t, uint16_t, void *, const OpenTTDOrdersLeaves *);
void openttd_rust_command_clone(uint16_t, uint8_t, uint32_t, uint32_t, void *, const OpenTTDOrdersLeaves *);
void openttd_rust_command_refit(uint16_t, uint32_t, uint8_t, uint8_t, void *, const OpenTTDOrdersLeaves *);
void openttd_rust_command_clear_backup(uint16_t, uint32_t, uint32_t, void *, const OpenTTDOrdersLeaves *);
void openttd_rust_timetable_change(uint16_t, uint32_t, uint8_t, uint8_t, uint16_t, void *, const OpenTTDOrdersLeaves *);
void openttd_rust_timetable_bulk(uint16_t, uint32_t, uint8_t, uint16_t, void *, const OpenTTDOrdersLeaves *);
void openttd_rust_timetable_on_time(uint16_t, uint32_t, uint8_t, void *, const OpenTTDOrdersLeaves *);
void openttd_rust_timetable_start(uint16_t, uint32_t, uint8_t, uint64_t, void *, const OpenTTDOrdersLeaves *);
void openttd_rust_timetable_autofill(uint16_t, uint32_t, uint8_t, uint8_t, void *, const OpenTTDOrdersLeaves *);
struct RustPoolCore *openttd_rust_order_backup_pool();
void openttd_rust_backup_create(OpenTTDVehicle *, uint32_t, const OpenTTDOrdersLeaves *);
void openttd_rust_backup_restore(OpenTTDVehicle *, uint32_t, const OpenTTDOrdersLeaves *);
void openttd_rust_backup_clear_user(uint32_t, uint32_t);
void openttd_rust_backup_reset(uint32_t, const OpenTTDOrdersLeaves *);
void openttd_rust_backup_tile_clear(uint32_t, uint8_t, const OpenTTDOrdersLeaves *);
void openttd_rust_backup_vehicle_clear(OpenTTDVehicle *);
uint64_t openttd_rust_orders_start_tick(int32_t, const OpenTTDOrdersLeaves *);
int32_t openttd_rust_orders_start_date(uint64_t, const OpenTTDOrdersLeaves *);
void openttd_rust_consist_copy(OpenTTDConsistState *, const OpenTTDConsistState *);
void openttd_rust_consist_reset(OpenTTDConsistState *);
OpenTTDOrderListRecord *openttd_rust_order_list_new();
void openttd_rust_order_list_delete(OpenTTDOrderListRecord *);
void openttd_rust_order_vector_insert(OpenTTDOrderVector *, size_t, const void *);
void openttd_rust_order_vector_assign(OpenTTDOrderVector *, const void *, size_t);
OldOrderSaveLoadItem *openttd_rust_old_order_get(size_t);
void openttd_rust_old_orders_clear();
void openttd_rust_unpack_old_order(uint16_t, OpenTTDOrder *);
}
const OpenTTDOrdersLeaves &GetRustOrdersLeaves();
#endif /* RUST_ORDERS_FFI_H */
