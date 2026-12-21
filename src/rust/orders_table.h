/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file orders_table.h The orders leaf service table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_ORDERS_TABLE_H
#define RUST_ORDERS_TABLE_H
#include "orders_ffi.h"
#include "service_defaults.hpp"
/* Immutable typed service table, borrowed synchronously without copying.
 * Services terminate on escaping exceptions; Rust borrows end before callbacks. */
struct BaseStation;
struct OpenTTDDepotServices;
struct OpenTTDStationCommandServices;
struct OpenTTDVehicleSchedulerServices;
struct OpenTTDVehicleServices;
struct OpenTTDVehicleTransactionServices;
struct OpenTTDOrdersLeaves {
	/* Pool operations and the owners of C++ shells, until the order pools move (#906). */
	void *(*allocate_list)() noexcept OPENTTD_SERVICE_DEFAULT(allocate_list);
	OpenTTDOrderBackupState *(*backup)(void *) noexcept OPENTTD_SERVICE_DEFAULT(backup);
	uint8_t (*backup_can_allocate_item)() noexcept OPENTTD_SERVICE_DEFAULT(backup_can_allocate_item);
	OpenTTDConsistState *(*backup_consist)(void *) noexcept OPENTTD_SERVICE_DEFAULT(backup_consist);
	OpenTTDOrderVector *(*backup_vector)(void *) noexcept OPENTTD_SERVICE_DEFAULT(backup_vector);
	void *(*create_backup)(void *v, uint32_t user) noexcept OPENTTD_SERVICE_DEFAULT(create_backup);
	void (*delete_backup)(void *) noexcept OPENTTD_SERVICE_DEFAULT(delete_backup);
	void (*delete_list)(void *) noexcept OPENTTD_SERVICE_DEFAULT(delete_list);
	OpenTTDOrderListState *(*list)(void *) noexcept OPENTTD_SERVICE_DEFAULT(list);
	uint8_t (*list_can_allocate_item)() noexcept OPENTTD_SERVICE_DEFAULT(list_can_allocate_item);
	void *(*next_backup)(uint32_t *cursor) noexcept OPENTTD_SERVICE_DEFAULT(next_backup);
	OpenTTDOrderVector *(*vector)(void *) noexcept OPENTTD_SERVICE_DEFAULT(vector);
	/* Members still stored in C++ shells: one reader or writer each. */
	void (*backup_clear_name)(void *backup) noexcept OPENTTD_SERVICE_DEFAULT(backup_clear_name);
	OpenTTDByteSpan (*backup_name)(const void *backup) noexcept OPENTTD_SERVICE_DEFAULT(backup_name);
	uint16_t (*backup_service_interval)(const void *backup) noexcept OPENTTD_SERVICE_DEFAULT(backup_service_interval);
	void (*backup_set_name)(void *backup, const void *v) noexcept OPENTTD_SERVICE_DEFAULT(backup_set_name);
	void (*backup_set_service_interval)(void *backup, uint16_t interval) noexcept OPENTTD_SERVICE_DEFAULT(backup_set_service_interval);
	void (*vehicle_set_name)(void *v, const void *backup) noexcept OPENTTD_SERVICE_DEFAULT(vehicle_set_name);
	/* Lookups still stored in C++ pools (#634, #638). */
	BaseStation *(*base_station_get_if_valid)(uint16_t index) noexcept OPENTTD_SERVICE_DEFAULT(base_station_get_if_valid);
	BaseStation *(*waypoint_get_if_valid)(uint16_t index) noexcept OPENTTD_SERVICE_DEFAULT(waypoint_get_if_valid);
	/* Unported bodies. */
	void (*debug_check_sanity)(void *list) noexcept OPENTTD_SERVICE_DEFAULT(debug_check_sanity);
	uint32_t (*get_vehicle_cannot_use_station_reason)(void *v, const BaseStation *st) noexcept OPENTTD_SERVICE_DEFAULT(get_vehicle_cannot_use_station_reason);
	void (*invalidate_vehicle_order)(void *v, int32_t data) noexcept OPENTTD_SERVICE_DEFAULT(invalidate_vehicle_order);
	/* Commands and the C++ vector the export of GetNextStoppingStation fills. */
	void (*append_station)(void *next_station, uint16_t station) noexcept OPENTTD_SERVICE_DEFAULT(append_station);
	void (*clear_order_backup_unsafe)(uint32_t tile, uint32_t user) noexcept OPENTTD_SERVICE_DEFAULT(clear_order_backup_unsafe);
	/* Tables. */
	const OpenTTDVehicleServices *base;
	const OpenTTDDepotServices *depots;
	const OpenTTDVehicleSchedulerServices *scheduler;
	const OpenTTDStationCommandServices *station_commands;
	const OpenTTDVehicleTransactionServices *vehicle_transactions;
};
#endif /* RUST_ORDERS_TABLE_H */
