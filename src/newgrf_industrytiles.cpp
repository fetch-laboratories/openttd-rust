/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_industrytiles.cpp NewGRF handling of industry tiles. */

#include "stdafx.h"
#include "debug.h"
#include "landscape.h"
#include "newgrf_badge.h"
#include "newgrf_industrytiles.h"
#include "newgrf_sound.h"
#include "industry.h"
#include "town.h"
#include "command_func.h"
#include "water.h"
#include "newgrf_animation_base.h"
#include "rust/animation_ffi.h"
#include "rust/services_industry.h"
#include "rust/services_newgrf.h"

#include "table/strings.h"

#include "rust/industry_resolver_ffi.h"
#include "safeguards.h"


/* virtual */ uint32_t IndustryTileScopeResolver::GetVariable(uint8_t variable, [[maybe_unused]] uint32_t parameter, bool &available) const
{
	return openttd_rust_industry_tile_variable(&this->context, this->ro.CommonState(), variable, parameter, &available, &GetIndustryResolverServices());
}

/* virtual */ uint32_t IndustryTileScopeResolver::GetRandomBits() const
{
	return openttd_rust_industry_tile_random(&this->context, &GetIndustryResolverServices());
}

/* virtual */ uint32_t IndustryTileScopeResolver::GetRandomTriggers() const
{
	return openttd_rust_industry_tile_triggers(&this->context, &GetIndustryResolverServices());
}

/**
 * Constructor of the industry tiles scope resolver.
 * @param gfx Graphics of the industry.
 * @param tile %Tile of the industry.
 * @param indus %Industry owning the tile.
 * @param callback Callback ID.
 * @param callback_param1 First parameter (var 10) of the callback.
 * @param callback_param2 Second parameter (var 18) of the callback.
 */
IndustryTileResolverObject::IndustryTileResolverObject(IndustryGfx gfx, TileIndex tile, Industry *indus,
			CallbackID callback, uint32_t callback_param1, uint32_t callback_param2)
	: SpecializedResolverObject<IndustryRandomTriggers>(openttd_rust_industry_tile_grffile(gfx), callback, callback_param1, callback_param2),
	indtile_scope(*this, indus, tile),
	ind_scope(*this, tile, indus, indus->type),
	gfx(gfx)
{
	openttd_rust_industry_tile_root(this->CommonState(), indus, gfx, &GetIndustryResolverServices());
}

GrfSpecFeature IndustryTileResolverObject::GetFeature() const
{
	return GSF_INDUSTRYTILES;
}

uint32_t IndustryTileResolverObject::GetDebugID() const
{
	return GetIndustryTileSpec(gfx)->grf_prop.local_id;
}

static void IndustryDrawTileLayout(const TileInfo *ti, const DrawTileSpriteSpan &dts, Colours rnd_colour, uint8_t stage)
{
	SpriteID image = dts.ground.sprite;
	PaletteID pal = dts.ground.pal;

	if (HasBit(image, SPRITE_MODIFIER_CUSTOM_SPRITE)) image += stage;
	if (HasBit(pal, SPRITE_MODIFIER_CUSTOM_SPRITE)) pal += stage;

	if (GB(image, 0, SPRITE_WIDTH) != 0) {
		/* If the ground sprite is the default flat water sprite, draw also canal/river borders
		 * Do not do this if the tile's WaterClass is 'land'. */
		if (image == SPR_FLAT_WATER_TILE && IsTileOnWater(ti->tile)) {
			DrawWaterClassGround(ti);
		} else {
			DrawGroundSprite(image, GroundSpritePaletteTransform(image, pal, GetColourPalette(rnd_colour)));
		}
	}

	DrawNewGRFTileSeq(ti, &dts, TO_INDUSTRIES, stage, GetColourPalette(rnd_colour));
}

uint16_t GetIndustryTileCallback(CallbackID callback, uint32_t param1, uint32_t param2, IndustryGfx gfx_id, Industry *industry, TileIndex tile, std::span<int32_t> regs100)
{
	const OpenTTDIndustryTileResolverArgs args{gfx_id, tile.base(), industry, callback, param1, param2};
	return openttd_rust_industry_tile_callback(&args, regs100.data(), regs100.size(), &GetIndustryResolverServices());
}

bool DrawNewIndustryTile(TileInfo *ti, Industry *i, IndustryGfx gfx, const IndustryTileSpec *inds)
{
	if (ti->tileh != SLOPE_FLAT) {
		bool draw_old_one = true;
		if (inds->callback_mask.Test(IndustryTileCallbackMask::DrawFoundations)) {
			/* Called to determine the type (if any) of foundation to draw for industry tile */
			uint32_t callback_res = GetIndustryTileCallback(CBID_INDTILE_DRAW_FOUNDATIONS, 0, 0, gfx, i, ti->tile);
			if (callback_res != CALLBACK_FAILED) draw_old_one = ConvertBooleanCallback(inds->grf_prop.grffile, CBID_INDTILE_DRAW_FOUNDATIONS, callback_res);
		}

		if (draw_old_one) DrawFoundation(ti, FOUNDATION_LEVELED);
	}

	IndustryTileResolverObject object(gfx, ti->tile, i);

	const auto *group = object.Resolve<TileLayoutSpriteGroup>();
	if (group == nullptr) return false;

	/* Limit the building stage to the number of stages supplied. */
	uint8_t stage = GetIndustryConstructionStage(ti->tile);
	auto processor = group->ProcessRegisters(object, &stage);
	auto dts = processor.GetLayout();
	IndustryDrawTileLayout(ti, dts, i->random_colour, stage);
	return true;
}

/** The entry and random-animation reads of AnimateNewIndustryTile. */
const OpenTTDIndustryAnimation &GetIndustryAnimationBinding() noexcept
{
	static const OpenTTDIndustryAnimation binding{
		.entry = [](uint32_t t) noexcept -> OpenTTDIndustryAnimationEntry { const auto *s = GetIndustryTileSpec(GetIndustryGfx(TileIndex{t})); if (s == nullptr) return {nullptr, nullptr}; return {s, RustIndustryByTile(t)}; },
		.random_animation = [](const IndustryTileSpec *s) noexcept { return s->special_flags.Test(IndustryTileSpecialFlag::NextFrameRandomBits); },
	};
	return binding;
}

void AnimateNewIndustryTile(TileIndex tile)
{
	openttd_rust_animate_industry(tile.base());
}


bool TriggerIndustryTileAnimation_ConstructionStageChanged(TileIndex tile, bool first_call)
{
	return openttd_rust_industry_animate_tile(tile.base(), to_underlying(IndustryAnimationTrigger::ConstructionStageChanged), first_call ? 0x100 : 0, &GetIndustryRustServices(), &GetIndustryLifecycleRustServices());
}

bool TriggerIndustryTileAnimation(TileIndex tile, IndustryAnimationTrigger iat)
{
	assert(iat != IndustryAnimationTrigger::ConstructionStageChanged);
	return openttd_rust_industry_animate_tile(tile.base(), to_underlying(iat), 0, &GetIndustryRustServices(), &GetIndustryLifecycleRustServices());
}

bool TriggerIndustryAnimation(const Industry *ind, IndustryAnimationTrigger iat)
{
	return openttd_rust_industry_animate(ind->production_owner.get(), ind->index.base(), to_underlying(iat), Map::SizeX(), &GetIndustryRustServices(), &GetIndustryLifecycleRustServices());
}


/**
 * Trigger a random trigger for a single industry tile.
 * @param tile Industry tile to trigger.
 * @param trigger Trigger to trigger.
 */
void TriggerIndustryTileRandomisation(TileIndex tile, IndustryRandomTrigger trigger)
{
	Industry *ind = Industry::GetByTile(tile);
	openttd_rust_industry_randomise_tile(tile.base(), to_underlying(trigger), ind, ind->production_owner.get(), &GetIndustryRustServices(), &GetIndustryLifecycleRustServices());
}

/**
 * Trigger a random trigger for all industry tiles.
 * @param ind Industry to trigger.
 * @param trigger Trigger to trigger.
 */
void TriggerIndustryRandomisation(Industry *ind, IndustryRandomTrigger trigger)
{
	openttd_rust_industry_randomise(ind, ind->production_owner.get(), ind->index.base(), to_underlying(trigger), Map::SizeX(), &GetIndustryRustServices(), &GetIndustryLifecycleRustServices());
}


OpenTTDIndustryRandomisationSpec IndustryRandomisationSpec(uint32_t index) noexcept
{
	TileIndex tile(index);
	assert(IsValidTile(tile) && IsTileType(tile, MP_INDUSTRY));
	IndustryGfx gfx = GetIndustryGfx(tile);
	return {gfx, RustSpecHasSpriteGroups(GetIndustryTileSpec(gfx))};
}
OpenTTDIndustryAnimationSpec IndustryAnimationSpec(uint32_t tile) noexcept
{
	const IndustryTileSpec *spec = GetIndustryTileSpec(GetIndustryGfx(TileIndex(tile)));
	return {spec, spec->animation.triggers.base()};
}

IndustryTileScopeResolver::IndustryTileScopeResolver(ResolverObject &ro, Industry *industry, TileIndex tile)
	: ScopeResolver(ro)
{
	openttd_rust_industry_tile_scope_new(&this->context, industry, tile.base(), &GetIndustryResolverServices());
}
ScopeResolver *IndustryTileResolverObject::GetScope(VarSpriteGroupScope scope, uint8_t)
{
	return openttd_rust_industry_tile_scope(&this->indtile_scope, &this->ind_scope, &this->default_scope, scope);
}
