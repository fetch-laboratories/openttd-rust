/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_association_ffi.h Rail definition associations in a station's record. */
#ifndef RUST_STATION_ASSOCIATION_FFI_H
#define RUST_STATION_ASSOCIATION_FFI_H
#include "service_defaults.hpp"
#include "station_ffi.h"
#include "newgrf_class_ffi.h"
struct OpenTTDBaseStation;
extern "C" {
OpenTTDStationSpecIndex openttd_rust_station_spec_allocate(const StationSpec *, OpenTTDBaseStation *);
void openttd_rust_station_spec_assign(const StationSpec *, OpenTTDBaseStation *, uint8_t);
void openttd_rust_station_spec_cache(OpenTTDBaseStation *);
void openttd_rust_station_spec_rebind(OpenTTDBaseStation *);
}
#endif
