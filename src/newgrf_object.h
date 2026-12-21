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
#include "rust/object_resolver_ffi.h"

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
/** Every object spec, and ObjectSpec::Get's empty one: Rust's, read in place. */
extern "C" const RustVector<OpenTTDObjectSpec> *openttd_rust_object_specs();
extern "C" const OpenTTDObjectSpec *openttd_rust_object_spec_empty();

/** An object that isn't use for transport, industries or houses.
 * The record is defined in Rust (newgrf_object.rs); this adds the original's members and no data.
 */
struct ObjectSpec : OpenTTDObjectSpec {
	/**
	 * Test if this object is enabled.
	 * @return True iff this object is enabled.
	 */
	bool IsEnabled() const { return this->views > 0; }

	/**
	 * Get the cost for building a structure of this type.
	 * @return The cost for building.
	 */
	Money GetBuildCost() const { return GetPrice(PR_BUILD_OBJECT, this->build_cost_multiplier, this->grf_prop.grffile, 0); }

	/**
	 * Get the cost for clearing a structure of this type.
	 * @return The cost for clearing.
	 */
	Money GetClearCost() const { return GetPrice(PR_CLEAR_OBJECT, this->clear_cost_multiplier, this->grf_prop.grffile, 0); }

	bool IsEverAvailable() const;
	bool WasEverAvailable() const;
	bool IsAvailable() const;

	/** All the object specifications. */
	static std::span<const ObjectSpec> Specs()
	{
		const auto &specs = *openttd_rust_object_specs();
		return {static_cast<const ObjectSpec *>(specs.begin()), specs.size()};
	}
	static size_t Count() { return openttd_rust_object_specs()->size(); }

	/**
	 * Get the specification associated with a specific ObjectType.
	 * @param index The object type to fetch.
	 * @return The specification.
	 */
	static const ObjectSpec *Get(ObjectType index)
	{
		/* Empty object if index is out of range -- this might happen if NewGRFs are changed. */
		const auto &specs = *openttd_rust_object_specs();
		assert(index < NUM_OBJECTS);
		if (index >= specs.size()) return static_cast<const ObjectSpec *>(openttd_rust_object_spec_empty());
		return static_cast<const ObjectSpec *>(&specs.begin()[index]);
	}
	static const ObjectSpec *GetByTile(TileIndex tile);

	/**
	 * Gets the index of this spec.
	 * @return The index.
	 */
	uint Index() const { return this - Specs().data(); }
};
static_assert(sizeof(ObjectSpec) == sizeof(OpenTTDObjectSpec));

/** Object scope resolver. */
struct ObjectScopeResolver : public ScopeResolver {
	OpenTTDObjectScope context;

	/**
	 * Constructor of an object scope resolver.
	 * @param ro Surrounding resolver.
	 * @param obj Object being resolved.
	 * @param tile %Tile of the object.
	 * @param view View of the object.
	 */
	ObjectScopeResolver(ResolverObject &ro, Object *obj, const ObjectSpec *spec, TileIndex tile, uint8_t view = 0)
		: ScopeResolver(ro)
	{
		openttd_rust_object_scope_init(&this->context, obj, spec, tile.base(), view);
	}

	uint32_t GetRandomBits() const override;
	uint32_t GetVariable(uint8_t variable, [[maybe_unused]] uint32_t parameter, bool &available) const override;
};

/** A resolver object to be used with feature 0F spritegroups. */
struct ObjectResolverObject : public ResolverObject {
	ObjectScopeResolver object_scope; ///< The object scope resolver.
	std::optional<TownScopeResolver> town_scope = std::nullopt; ///< The town scope resolver (created on the first call).

	ObjectResolverObject(const ObjectSpec *spec, Object *o, TileIndex tile, uint8_t view = 0,
			CallbackID callback = CBID_NO_CALLBACK, uint32_t param1 = 0, uint32_t param2 = 0);

	ScopeResolver *GetScope(VarSpriteGroupScope scope = VSG_SCOPE_SELF, uint8_t relative = 0) override
	{
		(void)relative;
		return openttd_rust_object_scope(&this->object_scope.context, this, &this->object_scope, &this->default_scope, scope);
	}

	GrfSpecFeature GetFeature() const override;
	uint32_t GetDebugID() const override;

};

/** Class containing information relating to object classes. */
using ObjectClass = NewGRFClass<ObjectSpec, ObjectClassID, OBJECT_CLASS_MAX>;

uint16_t GetObjectCallback(CallbackID callback, uint32_t param1, uint32_t param2, const ObjectSpec *spec, Object *o, TileIndex tile, std::span<int32_t> regs100 = {}, uint8_t view = 0);

void DrawNewObjectTile(TileInfo *ti, const ObjectSpec *spec);
void DrawNewObjectTileInGUI(int x, int y, const ObjectSpec *spec, uint8_t view);
void AnimateNewObjectTile(TileIndex tile);
bool TriggerObjectTileAnimation(Object *o, TileIndex tile, ObjectAnimationTrigger trigger, const ObjectSpec *spec);
bool TriggerObjectAnimation(Object *o, ObjectAnimationTrigger trigger, const ObjectSpec *spec);

#endif /* NEWGRF_OBJECT_H */
