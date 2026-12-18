/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cargo_registry_table.h The native leaves of the Rust cargo registry, for the files that fill them. */
#ifndef RUST_CARGO_REGISTRY_TABLE_H
#define RUST_CARGO_REGISTRY_TABLE_H
#include "cargo_registry_ffi.h"
struct OpenTTDCargoRegistryServices {
	const OpenTTDSharedServices *shared;

	CargoSpec *(*spec)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(spec);
	void (*copy_default_cargo)(CargoSpec *, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(copy_default_cargo);
	void (*fill_default)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(fill_default);

	uint8_t (*bitnum)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(bitnum);
	uint8_t (*callback_mask)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(callback_mask);
	uint16_t (*classes)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(classes);
	int64_t (*current_payment)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(current_payment);
	const GRFFile *(*grffile)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(grffile);
	const SpriteGroup *(*group)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(group);
	uint8_t (*index)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(index);
	int32_t (*initial_payment)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(initial_payment);
	uint32_t (*label)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(label);
	uint16_t (*multiplier)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(multiplier);
	uint8_t (*town_acceptance_effect)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(town_acceptance_effect);
	uint8_t (*town_production_effect)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(town_production_effect);
	uint16_t (*town_production_multiplier)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(town_production_multiplier);
	const uint8_t *(*transit_periods)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(transit_periods);
	uint8_t (*weight)(const CargoSpec *) noexcept OPENTTD_SERVICE_DEFAULT(weight);

	void (*set_abbrev)(CargoSpec *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_abbrev);
	void (*set_bitnum)(CargoSpec *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_bitnum);
	void (*set_callback_mask)(CargoSpec *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_callback_mask);
	void (*set_classes)(CargoSpec *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_classes);
	void (*set_current_payment)(CargoSpec *, int64_t) noexcept OPENTTD_SERVICE_DEFAULT(set_current_payment);
	void (*set_grffile)(CargoSpec *, const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(set_grffile);
	void (*set_group)(CargoSpec *, const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(set_group);
	void (*set_initial_payment)(CargoSpec *, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_initial_payment);
	void (*set_is_freight)(CargoSpec *, bool) noexcept OPENTTD_SERVICE_DEFAULT(set_is_freight);
	void (*set_label)(CargoSpec *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_label);
	void (*set_legend_colour)(CargoSpec *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_legend_colour);
	void (*set_multiplier)(CargoSpec *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_multiplier);
	void (*set_name)(CargoSpec *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_name);
	void (*set_name_single)(CargoSpec *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_name_single);
	void (*set_quantifier)(CargoSpec *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_quantifier);
	void (*set_rating_colour)(CargoSpec *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_rating_colour);
	void (*set_sprite)(CargoSpec *, SpriteID) noexcept OPENTTD_SERVICE_DEFAULT(set_sprite);
	void (*set_town_acceptance_effect)(CargoSpec *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_town_acceptance_effect);
	void (*set_town_production_effect)(CargoSpec *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_town_production_effect);
	void (*set_town_production_multiplier)(CargoSpec *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_town_production_multiplier);
	void (*set_transit_periods)(CargoSpec *, size_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_transit_periods);
	void (*set_units_volume)(CargoSpec *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_units_volume);
	void (*set_weight)(CargoSpec *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_weight);

	void (*set_sorted_cargo_specs)(const CargoSpec **, size_t) noexcept OPENTTD_SERVICE_DEFAULT(set_sorted_cargo_specs);
	void (*set_sorted_standard_cargo_specs)(const CargoSpec **, size_t) noexcept OPENTTD_SERVICE_DEFAULT(set_sorted_standard_cargo_specs);
	void (*set_town_production_cargoes)(uint8_t, const CargoSpec **, size_t) noexcept OPENTTD_SERVICE_DEFAULT(set_town_production_cargoes);
	void (*sort)(const CargoSpec **, size_t) noexcept OPENTTD_SERVICE_DEFAULT(sort);

	uint8_t (*num_sprites)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(num_sprites);
	uint32_t (*sprite)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(sprite);
};
#endif /* RUST_CARGO_REGISTRY_TABLE_H */
