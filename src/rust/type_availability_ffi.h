/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file type_availability_ffi.h Paired introduction and construction availability. */
#ifndef RUST_TYPE_AVAILABILITY_FFI_H
#define RUST_TYPE_AVAILABILITY_FFI_H
#include "engine_ffi.h"
#include "../rail_type.h"
#include "../road_type.h"
#include "abi-record-probe.h"
struct Company;
/* These leaves neither reset pools nor yield. Engine lifecycle scalar reads end before every callback.
 * Panics and environmental exceptions abort; ordinary play has no throwing leaf. */
#include "abi-table-type_availability.h"
const OpenTTDTypeAvailabilityServices &GetRustTypeAvailabilityServices() noexcept;
#endif
