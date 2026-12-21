/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_lifecycle_ffi.h Station naming, tile evolution and destructor operations. */
#ifndef RUST_STATION_LIFECYCLE_FFI_H
#define RUST_STATION_LIFECYCLE_FFI_H
#include "station_ffi.h"
#include "services_ffi.h"
#include "station_catchment_ffi.h"
#include "vehicle_visits_ffi.h"
#include "aircraft_ffi.h"
struct OpenTTDStationCommandServices;
struct AirportSpec;
struct OpenTTDOrdersLeaves;
#include "abi-table-station_lifecycle.h"
const OpenTTDStationLifecycleServices &GetRustStationLifecycleServices() noexcept;
inline const OpenTTDStationLifecycleServices *RustStationLifecycleServices() noexcept { return &GetRustStationLifecycleServices(); }
extern "C" {
void openttd_rust_station_destruct(const OpenTTDStationLifecycleServices *, BaseStation *);
int64_t openttd_rust_station_airport_maintenance(const OpenTTDStationLifecycleServices *, uint8_t);
}
#endif /* RUST_STATION_LIFECYCLE_FFI_H */
