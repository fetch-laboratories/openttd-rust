/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_industrytiles.cpp NewGRF handling of industry tiles. */

#include "stdafx.h"
#include "debug.h"
#include "newgrf_badge.h"
#include "newgrf_industrytiles.h"
#include "industry.h"
#include "town.h"
#include "command_func.h"
#include "rust/services_newgrf.h"

#include "table/strings.h"

#include "rust/industry_resolver_ffi.h"
#include "safeguards.h"


/* virtual */ uint32_t IndustryTileScopeResolver::GetVariable(uint8_t variable, [[maybe_unused]] uint32_t parameter, bool &available) const
{
	return openttd_rust_industry_tile_variable(&this->context, this->ro.CommonState(), variable, parameter, &available, &GetIndustryResolverServices());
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
	openttd_rust_industry_tile_root(this->CommonState(), indus, gfx);
}

GrfSpecFeature IndustryTileResolverObject::GetFeature() const
{
	return GSF_INDUSTRYTILES;
}

uint32_t IndustryTileResolverObject::GetDebugID() const
{
	return GetIndustryTileSpec(gfx)->grf_prop.local_id;
}

uint16_t GetIndustryTileCallback(CallbackID callback, uint32_t param1, uint32_t param2, IndustryGfx gfx_id, Industry *industry, TileIndex tile, std::span<int32_t> regs100)
{
	const OpenTTDIndustryTileResolverArgs args{gfx_id, tile.base(), industry, callback, param1, param2};
	return openttd_rust_industry_tile_callback(&args, regs100.data(), regs100.size(), &GetIndustryResolverServices());
}

IndustryTileScopeResolver::IndustryTileScopeResolver(ResolverObject &ro, Industry *industry, TileIndex tile)
	: ScopeResolver(ro)
{
	openttd_rust_industry_tile_scope_new(&this->context, industry, tile.base());
}
ScopeResolver *IndustryTileResolverObject::GetScope(VarSpriteGroupScope scope, uint8_t)
{
	return openttd_rust_industry_tile_scope(&this->indtile_scope, &this->ind_scope, &this->default_scope, scope);
}
