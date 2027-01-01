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
 * Completely randomise a company manager face, including style.
 * @note randomizer should passed be appropriate for server-side or client-side usage.
 * @param cmf The CompanyManagerFace to randomise.
 * @param randomizer The randomizer to use.
 */
inline void RandomiseCompanyManagerFace(CompanyManagerFace &cmf, Randomizer &randomizer)
{
	openttd_rust_face_random(&cmf, &randomizer);
}

inline void DrawCompanyManagerFace(const CompanyManagerFace &cmf, Colours colour, const Rect &r)
{
	openttd_rust_draw_company_manager_face(&cmf, colour, &r);
}

#endif /* COMPANY_MANAGER_FACE_H */
