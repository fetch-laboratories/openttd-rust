/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cargotype.cpp Implementation of cargoes. */

#include "stdafx.h"
#include "cargotype.h"
#include "newgrf_cargo.h"
#include "string_func.h"
#include "strings_func.h"
#include "settings_type.h"

#include "table/strings.h"

#include "rust/cargo_registry_ffi.h"
#include "rust/strings_ffi.h"

#include "safeguards.h"

CargoSpec (&CargoSpec::array)[NUM_CARGO] = *reinterpret_cast<CargoSpec (*)[NUM_CARGO]>(openttd_rust_cargo_specs());
CargoTypes &_cargo_mask = *openttd_rust_cargo_mask();

RustVector<const CargoSpec *> &_sorted_cargo_specs = openttd_rust_cargo_spec_lists()->sorted_cargo_specs;

/**
 * Build comma-separated cargo acceptance string.
 * @param acceptance CargoArray filled with accepted cargo.
 * @param label Label to prefix cargo acceptance list.
 * @return String of accepted cargo, or nullopt if no cargo is accepted.
 */
std::optional<std::string> BuildCargoAcceptanceString(const CargoArray &acceptance, StringID label)
{
	std::string result;
	if (openttd_rust_build_cargo_acceptance_string(acceptance, label, &result) == 0) return std::nullopt;
	return result;
}
