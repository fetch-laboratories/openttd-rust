/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_object.cpp Handling of object NewGRFs. */

#include "stdafx.h"
#include "company_base.h"
#include "company_func.h"
#include "debug.h"
#include "genworld.h"
#include "newgrf_badge.h"
#include "newgrf_object.h"
#include "newgrf_sound.h"
#include "object_base.h"
#include "object_map.h"
#include "timer/timer_game_calendar.h"
#include "tile_cmd.h"
#include "town.h"
#include "water.h"
#include "newgrf_animation_base.h"
#include "rust/services_object.h"

#include "table/strings.h"

#include "newgrf_class_func.h"

#include "rust/object_ffi.h"
#include "rust/object_resolver_table.h"
#include "abi-record-object.h"
#include "rust/services_newgrf.h"
#include "rust/tile_animation_services.h"
#include "rust/services_map.h"
#include "rust/environment_services.h"

#include "safeguards.h"

/** The override manager for our objects. */
ObjectOverrideManager _object_mngr(NEW_OBJECT_OFFSET, NUM_OBJECTS, INVALID_OBJECT_TYPE);

/**
 * Get the specification associated with a tile (ObjectSpec::GetByTile).
 * @param tile The tile to fetch the data for.
 * @return The specification.
 */
const ObjectSpec *GetObjectSpecByTile(TileIndex tile)
{
	return GetObjectSpec(GetObjectType(tile));
}

/**
 * Check whether the object might be available at some point in this game with the current game mode (ObjectSpec::IsEverAvailable).
 * @param spec The object.
 * @return true if it might be available.
 */
bool IsObjectSpecEverAvailable(const ObjectSpec *spec)
{
	return openttd_rust_object_ever_available(&GetRustObjectServices(), spec);
}

/**
 * Check whether the object was available at some point in the past or present in this game with the current game mode (ObjectSpec::WasEverAvailable).
 * @param spec The object.
 * @return true if it was ever or is available.
 */
bool WasObjectSpecEverAvailable(const ObjectSpec *spec)
{
	return openttd_rust_object_was_available(&GetRustObjectServices(), spec);
}

/**
 * Check whether the object is available at this time (ObjectSpec::IsAvailable).
 * @param spec The object.
 * @return true if it is available.
 */
bool IsObjectSpecAvailable(const ObjectSpec *spec)
{
	return openttd_rust_object_available(&GetRustObjectServices(), spec);
}

/* Instantiate ObjectClass. */
template class NewGRFClass<ObjectSpec, ObjectClassID, OBJECT_CLASS_MAX>;

/* virtual */ uint32_t ObjectScopeResolver::GetRandomBits() const
{
	return openttd_rust_object_random_bits(&this->context);
}


/** Used by the resolver to get values for feature 0F deterministic spritegroups. */
/* virtual */ uint32_t ObjectScopeResolver::GetVariable(uint8_t variable, [[maybe_unused]] uint32_t parameter, bool &available) const
{
	return openttd_rust_object_variable(this->ro.CommonState(), &this->context, variable, parameter, &available);
}

/**
 * Constructor of the object resolver.
 * @param obj Object being resolved.
 * @param tile %Tile of the object.
 * @param view View of the object.
 * @param callback Callback ID.
 * @param param1 First parameter (var 10) of the callback.
 * @param param2 Second parameter (var 18) of the callback.
 */
ObjectResolverObject::ObjectResolverObject(const ObjectSpec *spec, Object *obj, TileIndex tile, uint8_t view,
		CallbackID callback, uint32_t param1, uint32_t param2)
	: ResolverObject(spec->grf_prop.grffile, callback, param1, param2), object_scope(*this, obj, spec, tile, view)
{
	openttd_rust_object_resolver_object(this->CommonState(), spec, obj);
}

GrfSpecFeature ObjectResolverObject::GetFeature() const
{
	return GSF_OBJECTS;
}

uint32_t ObjectResolverObject::GetDebugID() const
{
	return openttd_rust_object_debug_id(&this->object_scope.context);
}

/**
 * Perform a callback for an object.
 * @param callback The callback to perform.
 * @param param1   The first parameter to pass to the NewGRF.
 * @param param2   The second parameter to pass to the NewGRF.
 * @param spec     The specification of the object / the entry point.
 * @param o        The object to call the callback for.
 * @param tile     The tile the callback is called for.
 * @param view     The view of the object (only used when o == nullptr).
 * @param[out] regs100 Additional result values from registers 100+
 * @return The result of the callback.
 */
uint16_t GetObjectCallback(CallbackID callback, uint32_t param1, uint32_t param2, const ObjectSpec *spec, Object *o, TileIndex tile, std::span<int32_t> regs100, uint8_t view)
{
	const OpenTTDObjectResolverArgs args{spec, o, tile.base(), view, callback, param1, param2};
	return openttd_rust_object_callback(&args, regs100.data(), regs100.size());
}

/**
 * Draw an group of sprites on the map.
 * @param ti    Information about the tile to draw on.
 * @param dts   The sprite layout to draw.
 * @param spec  Object spec to draw.
 */
static void DrawTileLayout(const TileInfo *ti, const DrawTileSpriteSpan &dts, const ObjectSpec *spec)
{
	PaletteID palette = (spec->flags.Test(ObjectFlag::Uses2CC) ? SPR_2CCMAP_BASE : PALETTE_RECOLOUR_START) + Object::GetByTile(ti->tile)->colour;

	SpriteID image = dts.ground.sprite;
	PaletteID pal = dts.ground.pal;

	if (GB(image, 0, SPRITE_WIDTH) != 0) {
		/* If the ground sprite is the default flat water sprite, draw also canal/river borders
		 * Do not do this if the tile's WaterClass is 'land'. */
		if ((image == SPR_FLAT_WATER_TILE || spec->flags.Test(ObjectFlag::DrawWater)) && IsTileOnWater(ti->tile)) {
			DrawWaterClassGround(ti);
		} else {
			DrawGroundSprite(image, GroundSpritePaletteTransform(image, pal, palette));
		}
	}

	DrawNewGRFTileSeq(ti, &dts, TO_STRUCTURES, 0, palette);
}

/**
 * Draw an object on the map.
 * @param ti   Information about the tile to draw on.
 * @param spec Object spec to draw.
 */
void DrawNewObjectTile(TileInfo *ti, const ObjectSpec *spec)
{
	Object *o = Object::GetByTile(ti->tile);
	ObjectResolverObject object(spec, o, ti->tile);

	const auto *group = object.Resolve<TileLayoutSpriteGroup>();
	if (group == nullptr) return;

	auto processor = ProcessRegisters(*group, object, nullptr);
	auto dts = processor.GetLayout();
	DrawTileLayout(ti, dts, spec);
}

/**
 * Draw representation of an object (tile) for GUI purposes.
 * @param x    Position x of image.
 * @param y    Position y of image.
 * @param spec Object spec to draw.
 * @param view The object's view.
 */
void DrawNewObjectTileInGUI(int x, int y, const ObjectSpec *spec, uint8_t view)
{
	ObjectResolverObject object(spec, nullptr, INVALID_TILE, view);
	const auto *group = object.Resolve<TileLayoutSpriteGroup>();
	if (group == nullptr) return;

	auto processor = ProcessRegisters(*group, object, nullptr);
	auto dts = processor.GetLayout();

	PaletteID palette;
	if (Company::IsValidID(_local_company)) {
		/* Get the colours of our company! */
		if (spec->flags.Test(ObjectFlag::Uses2CC)) {
			const Livery &l = Company::Get(_local_company)->Record().livery[0];
			palette = SPR_2CCMAP_BASE + l.colour1 + l.colour2 * 16;
		} else {
			palette = GetCompanyPalette(_local_company);
		}
	} else {
		/* There's no company, so just take the base palette. */
		palette = spec->flags.Test(ObjectFlag::Uses2CC) ? SPR_2CCMAP_BASE : PALETTE_RECOLOUR_START;
	}

	SpriteID image = dts.ground.sprite;
	PaletteID pal = dts.ground.pal;

	if (GB(image, 0, SPRITE_WIDTH) != 0) {
		DrawSprite(image, GroundSpritePaletteTransform(image, pal, palette), x, y);
	}

	DrawNewGRFTileSeqInGUI(x, y, &dts, 0, palette);
}


/**
 * Handle the animation of the object tile.
 * @param tile The tile to animate.
 */
void AnimateNewObjectTile(TileIndex tile)
{
	openttd_rust_animate_object(tile.base());
}


/**
 * Trigger the update of animation on a single tile.
 * @param o       The object that got triggered.
 * @param tile    The location of the triggered tile.
 * @param trigger The trigger that is triggered.
 * @param spec    The spec associated with the object.
 */
bool TriggerObjectTileAnimation(Object *o, TileIndex tile, ObjectAnimationTrigger trigger, const ObjectSpec *spec)
{
	return openttd_rust_object_trigger_tile(&GetRustObjectServices(), o, tile.base(), trigger, spec);
}

/**
 * Trigger the update of animation on a whole object.
 * @param o       The object that got triggered.
 * @param trigger The trigger that is triggered.
 * @param spec    The spec associated with the object.
 */
bool TriggerObjectAnimation(Object *o, ObjectAnimationTrigger trigger, const ObjectSpec *spec)
{
	return openttd_rust_object_trigger(&GetRustObjectServices(), o, trigger, spec);
}

const OpenTTDObjectResolverServices &GetObjectResolverServices() noexcept
{
	static const OpenTTDObjectResolverServices services{
		.existing_town = [](ResolverObject *r) noexcept -> ScopeResolver * { auto &town = static_cast<ObjectResolverObject *>(r)->town_scope; return town.has_value() ? &*town : nullptr; },
		.make_town = [](ResolverObject *r, Town *t, bool readonly) noexcept -> ScopeResolver * { return &static_cast<ObjectResolverObject *>(r)->town_scope.emplace(*r, t, readonly); },
	};
	return services;
}
