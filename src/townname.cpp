/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file townname.cpp %Town name generators. */

#include "stdafx.h"
#include "townname_type.h"
#include "town.h"
#include "core/random_func.hpp"
#include "genworld.h"
#include "gfx_layout.h"

#include "rust/strings_ffi.h"
#include "rust/town_name_ffi.h"
#include "rust/presentation_services.h"
#include "rust/services_ffi.h"

#include "safeguards.h"


/**
 * Initializes this struct from town data
 * @param t town for which we will be printing name later
 */
TownNameParams::TownNameParams(const Town *t)
{
	openttd_rust_town_name_params_for_town(this, t);
}


/**
 * Get the town name for the given parameters and parts.
 * @param par Town name parameters.
 * @param townnameparts 'Encoded' town name.
 * @return The town name.
 */
std::string GetTownName(const TownNameParams *par, uint32_t townnameparts)
{
	std::string result;
	openttd_rust_get_town_name_with_params(par, townnameparts, &result);
	return result;
}

/**
 * Get the name of the given town.
 * @param t The town to get the name for.
 * @return The town name.
 */
std::string GetTownName(const Town *t)
{
	std::string result;
	openttd_rust_get_town_name(t, &result);
	return result;
}


TownNames::TownNames() : owner(openttd_rust_town_names_new()) {}
TownNames::~TownNames() { openttd_rust_town_names_destroy(this->owner); }
void TownNames::clear() { openttd_rust_town_names_clear(this->owner); }
void TownNames::insert(std::string_view name) { openttd_rust_town_names_insert(this->owner, {reinterpret_cast<const uint8_t *>(name.data()), name.size()}); }
/**
 * Verifies the town name is valid and unique.
 * @param r random bits
 * @param par town name parameters
 * @param town_names if a name is generated, check its uniqueness with the set
 * @return true iff name is valid and unique
 */
bool VerifyTownName(uint32_t r, const TownNameParams *par, TownNames *town_names)
{
	return openttd_rust_town_verify_name(&GetRustSharedServices(), r, par, town_names == nullptr ? nullptr : town_names->owner);
}


/**
 * Generates valid town name.
 * @param randomizer the source of random data for generating the name
 * @param townnameparts if a name is generated, it's stored there
 * @param town_names if a name is generated, check its uniqueness with the set
 * @return true iff a name was generated
 */
bool GenerateTownName(Randomizer &randomizer, uint32_t *townnameparts, TownNames *town_names)
{
	TownNameParams par(_settings_game.game_creation.town_name);
	return openttd_rust_town_generate_name(&GetRustSharedServices(), &randomizer, townnameparts, &par, town_names == nullptr ? nullptr : town_names->owner);
}
