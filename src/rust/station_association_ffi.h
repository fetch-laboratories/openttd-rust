/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_association_ffi.h Rail definition associations in canonical native station shells. */
#ifndef RUST_STATION_ASSOCIATION_FFI_H
#define RUST_STATION_ASSOCIATION_FFI_H
#include "service_defaults.hpp"
#include "station_ffi.h"
#include "newgrf_class_ffi.h"
struct OpenTTDBaseStation;
struct OpenTTDSharedServices;
struct OpenTTDStationResolverServices;
struct OpenTTDStationSpecVacancy { const StationSpec *spec; uint32_t grfid; };
struct OpenTTDStationAssociationServices {
	void (*rail_triggers)(OpenTTDBaseStation *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(rail_triggers);
	const OpenTTDStationResolverServices *resolver;
	const OpenTTDSharedServices *shared;
	size_t (*count)(const OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(count);
	OpenTTDStationSpecVacancy (*vacancy)(const OpenTTDBaseStation *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(vacancy);
	const StationSpec *(*spec)(const OpenTTDBaseStation *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(spec);
	void (*resize)(OpenTTDBaseStation *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(resize);
	void (*clear)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(clear);
	void (*set_slot)(OpenTTDBaseStation *, uint8_t, const StationSpec *, uint32_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_slot);
	void (*rebind)(OpenTTDBaseStation *, size_t, const StationSpec *) noexcept OPENTTD_SERVICE_DEFAULT(rebind);
	void (*set_cached)(OpenTTDBaseStation *, uint16_t, uint64_t) noexcept OPENTTD_SERVICE_DEFAULT(set_cached);
	void (*set_cached_cargo)(OpenTTDBaseStation *, uint64_t) noexcept OPENTTD_SERVICE_DEFAULT(set_cached_cargo);
};
const OpenTTDStationAssociationServices &GetStationAssociationServices() noexcept;
extern "C" {
OpenTTDStationSpecIndex openttd_rust_station_spec_allocate(const OpenTTDStationAssociationServices *, const StationSpec *, OpenTTDBaseStation *);
void openttd_rust_station_spec_assign(const OpenTTDStationAssociationServices *, const StationSpec *, OpenTTDBaseStation *, uint8_t);
void openttd_rust_station_spec_cache(const OpenTTDStationAssociationServices *, OpenTTDBaseStation *);
void openttd_rust_station_spec_rebind(const OpenTTDStationAssociationServices *, OpenTTDBaseStation *);
}
#endif
