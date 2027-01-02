/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_object.h Functions related to NewGRF objects. */

#ifndef NEWGRF_OBJECT_H
#define NEWGRF_OBJECT_H

#include "newgrf_callbacks.h"
#include "newgrf_spritegroup.h"
#include "newgrf_town.h"
#include "economy_func.h"
#include "timer/timer_game_calendar.h"
#include "object_type.h"
#include "newgrf_animation_type.h"
#include "newgrf_badge_type.h"
#include "newgrf_class.h"
#include "newgrf_commons.h"

/** Various object behaviours. */
enum class ObjectFlag : uint8_t {
	OnlyInScenedit   =  0, ///< Object can only be constructed in the scenario editor.
	CannotRemove     =  1, ///< Object can not be removed.
	Autoremove       =  2, ///< Object get automatically removed (like "owned land").
	BuiltOnWater     =  3, ///< Object can be built on water (not required).
	ClearIncome      =  4, ///< When object is cleared a positive income is generated instead of a cost.
	HasNoFoundation  =  5, ///< Do not display foundations when on a slope.
	Animation        =  6, ///< Object has animated tiles.
	OnlyInGame       =  7, ///< Object can only be built in game.
	Uses2CC          =  8, ///< Object wants 2CC colour mapping.
	NotOnLand        =  9, ///< Object can not be on land, implicitly sets #ObjectFlag::BuiltOnWater.
	DrawWater        = 10, ///< Object wants to be drawn on water.
	AllowUnderBridge = 11, ///< Object can built under a bridge.
	AnimRandomBits   = 12, ///< Object wants random bits in "next animation frame" callback.
	ScaleByWater     = 13, ///< Object count is roughly scaled by water amount at edges.
};
using ObjectFlags = EnumBitSet<ObjectFlag, uint16_t>;

static const uint8_t OBJECT_SIZE_1X1 = 0x11; ///< The value of a NewGRF's size property when the object is 1x1 tiles: low nibble for X, high nibble for Y.

/** Class IDs for objects. */
enum ObjectClassID : uint16_t {
	OBJECT_CLASS_BEGIN = 0, ///< The lowest valid value
	OBJECT_CLASS_MAX = UINT16_MAX, ///< Maximum number of classes.
	INVALID_OBJECT_CLASS = UINT16_MAX, ///< Class for the less fortunate.
};
/** Allow incrementing of ObjectClassID variables */
DECLARE_INCREMENT_DECREMENT_OPERATORS(ObjectClassID)

#include "rust/rust_vector.h"
#include "abi-record-object_spec.h"
/* ObjectSpec, an object that isn't use for transport, industries or houses, is defined in Rust
 * (newgrf_object.rs); its member functions of the original are the functions below. */

/** Every object spec, and ObjectSpec::Get's empty one: Rust's, read in place. */
extern "C" const OpenTTDObjectSpecs *openttd_rust_object_specs();

/**
 * Get the specification associated with a specific ObjectType (ObjectSpec::Get).
 * @param index The object type to fetch.
 * @return The specification.
 */
inline const ObjectSpec *GetObjectSpec(ObjectType index)
{
	/* Empty object if index is out of range -- this might happen if NewGRFs are changed. */
	const OpenTTDObjectSpecs *storage = openttd_rust_object_specs();
	assert(index < NUM_OBJECTS);
	if (index >= storage->specs.size()) return &storage->empty;
	return &storage->specs.begin()[index];
}

/** Class containing information relating to object classes. */
using ObjectClass = NewGRFClass<ObjectSpec, ObjectClassID, OBJECT_CLASS_MAX>;

#endif /* NEWGRF_OBJECT_H */
