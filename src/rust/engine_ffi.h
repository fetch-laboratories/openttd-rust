struct OpenTTDEngineCapabilitiesServices;
struct OpenTTDCompanyFinanceServices;
/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file engine_ffi.h Engine lifecycle's synchronous typed boundary. */
#ifndef RUST_ENGINE_FFI_H
#define RUST_ENGINE_FFI_H
#include "service_defaults.hpp"
#include "services_ffi.h"
#include "engine_lifecycle.hpp"
#include "../engine_type.h"
#include "../vehicle_type.h"
struct OpenTTDEngine;
struct OpenTTDCompanyServices;
struct OpenTTDEngineCapabilitiesServices;
struct OpenTTDTypeAvailabilityServices;
struct OpenTTDCommandCost;
/** The tables and the unported GUI callees the engine bodies use. Every callback is
 * noexcept; script events only enqueue, no VM executes. No owner borrow survives any
 * callback. */
#include "abi-table-engine.h"
const OpenTTDEngineServices &EngineServices() noexcept;
#endif /* RUST_ENGINE_FFI_H */
