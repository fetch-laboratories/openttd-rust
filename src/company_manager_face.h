/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file company_manager_face.h Functionality related to the company manager's face */

#ifndef COMPANY_MANAGER_FACE_H
#define COMPANY_MANAGER_FACE_H

#include "core/random_func.hpp"
#include "strings_type.h"
#include "company_type.h"
#include "gfx_type.h"
#include "rust/company_face_ffi.h"
#include "abi-record-company_manager_face.h"

enum class FaceVarType : uint8_t {
	Sprite,
	Palette,
	Toggle,
};

#include "abi-record-company_face.h"

extern "C" OpenTTDFaceVars OPENTTD_RUST_CALL openttd_rust_face_vars(uint32_t); // Its result type is complete here.

using FaceVars = std::span<const FaceVar>;

/**
 * Gets the company manager's face bits.
 * @param var The face variable.
 * @param cmf The face to extract the bits from.
 * @return the requested bits
 */
inline uint GetFaceVarBits(const FaceVar &var, const CompanyManagerFace &cmf)
{
	return openttd_rust_face_get_bits(&var, &cmf);
}

/**
 * Increase/Decrease the company manager's face variable by the given amount.
 * The value wraps around to stay in the valid range.
 * @param var The face variable.
 * @param cmf The face to write the bits to.
 * @param amount the amount to change the value
 */
inline void ChangeFaceVarBits(const FaceVar &var, CompanyManagerFace &cmf, int8_t amount)
{
	openttd_rust_face_change_bits(&var, &cmf, amount);
}

/**
 * Gets the sprite to draw.
 * @param var The face variable.
 * @param cmf The face to extract the data from
 * @pre var.type == FaceVarType::Sprite.
 * @return sprite to draw
 */
inline SpriteID GetFaceVarSprite(const FaceVar &var, const CompanyManagerFace &cmf)
{
	assert(var.type == FaceVarType::Sprite);
	return var.data.first_sprite + GetFaceVarBits(var, cmf);
}

/**
 * Get the number of company manager face styles.
 * @return Number of face styles.
 */
inline uint GetNumCompanyManagerFaceStyles()
{
	return openttd_rust_face_count();
}

/**
 * Get the face variables for a face style.
 * @param style Face style to get variables for.
 * @return Variables for the face style.
 */
inline FaceVars GetCompanyManagerFaceVars(uint style)
{
	const OpenTTDFaceVars vars = openttd_rust_face_vars(style);
	return {vars.data, vars.size};
}

/**
 * Get a bitmask of currently active face variables.
 * Face variables can be inactive due to toggles in the face variables.
 * @param cmf The company manager face.
 * @param vars The face variables of the face.
 * @return Currently active face variables for the face.
 */
inline uint64_t GetActiveFaceVars(const CompanyManagerFace &cmf, FaceVars vars)
{
	return openttd_rust_face_active(&cmf, {vars.data(), vars.size()});
}

/**
 * Scales all company manager's face bits to the correct scope
 *
 * @param cmf the company manager's face to write the bits to
 */
inline void ScaleAllCompanyManagerFaceBits(CompanyManagerFace &cmf, FaceVars vars)
{
	openttd_rust_face_scale(&cmf, {vars.data(), vars.size()});
}

/**
 * Make a random new face without changing the face style.
 * @param cmf The company manager's face to write the bits to
 * @param vars The face variables.
 * @param randomizer The source of random to use for creating the manager face
 */
inline void RandomiseCompanyManagerFaceBits(CompanyManagerFace &cmf, FaceVars vars, Randomizer &randomizer)
{
	openttd_rust_face_random_bits(&cmf, {vars.data(), vars.size()}, &randomizer);
}

/**
 * Set a company face style.
 * Changes both the style index and the label.
 * @param cmf The CompanyManagerFace to change.
 * @param style The style to set.
 */
inline void SetCompanyManagerFaceStyle(CompanyManagerFace &cmf, uint style)
{
	openttd_rust_face_style(&cmf, style);
}

/**
 * Completely randomise a company manager face, including style.
 * @note randomizer should passed be appropriate for server-side or client-side usage.
 * @param cmf The CompanyManagerFace to randomise.
 * @param randomizer The randomizer to use.
 */
inline void RandomiseCompanyManagerFace(CompanyManagerFace &cmf, Randomizer &randomizer)
{
	openttd_rust_face_random(&cmf, &randomizer);
}

std::string FormatCompanyManagerFaceCode(const CompanyManagerFace &cmf);
std::optional<CompanyManagerFace> ParseCompanyManagerFaceCode(std::string_view str);

void DrawCompanyManagerFace(const CompanyManagerFace &cmf, Colours colour, const Rect &r);

#endif /* COMPANY_MANAGER_FACE_H */
