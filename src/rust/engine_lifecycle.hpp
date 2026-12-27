/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file engine_lifecycle.hpp Canonical engine lifecycle storage. */
#ifndef RUST_ENGINE_LIFECYCLE_HPP
#define RUST_ENGINE_LIFECYCLE_HPP
#include "byte_span_ffi.h"
#include "../company_type.h"
#include "../engine_type.h"
#include "../vehicle_type.h"
#include "../newgrf_badge_type.h"
#include "../core/enum_type.hpp"

/* engine_base.h's display flags, declared before the generated record that stores them. */
/** Flags used client-side in the purchase/autorenew engine list. */
enum class EngineDisplayFlag : uint8_t {
	HasVariants, ///< Set if engine has variants.
	IsFolded, ///< Set if display of variants should be folded (hidden).
	Shaded, ///< Set if engine should be masked.
};

using EngineDisplayFlags = EnumBitSet<EngineDisplayFlag, uint8_t>;

struct SpriteGroup;
struct GRFFile;
#include <utility>
#include "rust_vector.h"
#include "abi-record-grf_props.h"
#include "abi-record-engine.h"
using OpenTTDEngineLifecycle = OpenTTDEngine;
extern "C" {
uint32_t openttd_rust_aircraft_type_text(const OpenTTDEngineLifecycle *);
OpenTTDEngineLifecycle *openttd_rust_engine_new();
void openttd_rust_engine_construct(OpenTTDEngineLifecycle *, VehicleType, uint16_t);
uint32_t openttd_rust_aircraft_type_text(const OpenTTDEngineLifecycle *);
void openttd_rust_engine_destroy(OpenTTDEngineLifecycle *);
}
#endif /* RUST_ENGINE_LIFECYCLE_HPP */
