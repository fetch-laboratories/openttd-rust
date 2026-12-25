/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cargotype.cpp Implementation of cargoes. */

#include "stdafx.h"
#include "cargotype.h"
#include "core/geometry_func.hpp"
#include "newgrf_cargo.h"
#include "string_func.h"
#include "strings_func.h"
#include "settings_type.h"

#include "table/sprites.h"
#include "table/strings.h"

#include "rust/cargo_registry_ffi.h"
#include "rust/strings_ffi.h"

#include "safeguards.h"

CargoSpec (&CargoSpec::array)[NUM_CARGO] = *reinterpret_cast<CargoSpec (*)[NUM_CARGO]>(openttd_rust_cargo_specs());
RustVector<const CargoSpec *> (&CargoSpec::town_production_cargoes)[NUM_TPE] = openttd_rust_cargo_spec_lists()->town_production_cargoes;
CargoTypes &_cargo_mask = *openttd_rust_cargo_mask();
CargoTypes &_standard_cargo_mask = *openttd_rust_standard_cargo_mask();

/**
 * Set up the default cargo types for the given landscape type.
 * @param l Landscape
 */
void SetupCargoForClimate(LandscapeType l)
{
	openttd_rust_cargo_setup(&GetRustSharedServices(), to_underlying(l));
}

/**
 * Build cargo label map.
 * This is called multiple times during NewGRF initialization as cargos are defined, so that TranslateRefitMask() and
 * GetCargoTranslation(), also used during initialization, get the correct information.
 */
void BuildCargoLabelMap()
{
	openttd_rust_cargo_labels_rebuild();
}

/**
 * Test if a cargo is a default cargo type.
 * @param cargo_type Cargo type.
 * @returns true iff the cargo type is a default cargo type.
 */
bool IsDefaultCargo(CargoType cargo_type)
{
	return openttd_rust_cargo_is_default(cargo_type);
}

/**
 * Get dimensions of largest cargo icon.
 * @return Dimensions of largest cargo icon.
 */
Dimension GetLargestCargoIconSize()
{
	Dimension size = {0, 0};
	for (const CargoSpec *cs : _sorted_cargo_specs) {
		size = maxdim(size, GetSpriteSize(cs->GetCargoIcon()));
	}
	return size;
}

/**
 * Get sprite for showing cargo of this type.
 * @return Sprite number to use.
 */
SpriteID CargoSpec::GetCargoIcon() const
{
	SpriteID sprite = this->sprite;
	if (sprite == 0xFFFF) {
		/* A value of 0xFFFF indicates we should draw a custom icon */
		sprite = GetCustomCargoSprite(this);
	}

	if (sprite == 0) sprite = SPR_CARGO_GOODS;

	return sprite;
}

std::span<uint8_t, NUM_CARGO> _sorted_cargo_types{openttd_rust_cargo_reverse(), NUM_CARGO};
RustVector<const CargoSpec *> &_sorted_cargo_specs = openttd_rust_cargo_spec_lists()->sorted_cargo_specs;
std::span<const CargoSpec *> &_sorted_standard_cargo_specs = openttd_rust_cargo_spec_lists()->sorted_standard_cargo_specs; ///< Standard cargo specifications sorted alphabetically by name.

/** Initialize the list of sorted cargo specifications. */
void InitializeSortedCargoSpecs()
{
	openttd_rust_cargo_sort(&GetRustSharedServices());
}

uint64_t CargoSpec::WeightOfNUnitsInTrain(uint32_t n) const
{
	if (this->is_freight) n *= _settings_game.vehicle.freight_trains;
	return this->WeightOfNUnits(n);
}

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
