/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file spritecache.h Functions to cache sprites in memory. */

#ifndef SPRITECACHE_H
#define SPRITECACHE_H

#include "gfx_type.h"
#include "spritecache_type.h"
#include "spriteloader/spriteloader.hpp"

/**
 * Reads a sprite (from disk or sprite cache).
 * If the sprite is not available or of wrong type, a fallback sprite is returned.
 * @param sprite Sprite to read.
 * @param type Expected sprite type.
 * @return Sprite raw data
 */
inline void *GetRawSprite(SpriteID sprite, SpriteType type)
{
	return openttd_rust_get_raw_sprite(sprite, to_underlying(type));
}

/** Get the SpriteFile of a given sprite. */
inline SpriteFile *GetOriginFile(SpriteID sprite) { return openttd_rust_get_origin_file(sprite); }

/** Get the GRF-local sprite id of a given sprite. */
inline uint32_t GetSpriteLocalID(SpriteID sprite) { return openttd_rust_get_sprite_local_id(sprite); }

/**
 * Get a reasonable (upper bound) estimate of the maximum
 * SpriteID used in OpenTTD; there will be no sprites with
 * a higher SpriteID, although there might be up to roughly
 * a thousand unused SpriteIDs below this number.
 * @note It's actually the number of spritecache items.
 * @return maximum SpriteID
 */
inline SpriteID GetMaxSpriteID() { return openttd_rust_get_max_sprite_id(); }

inline const Sprite *GetSprite(SpriteID sprite, SpriteType type)
{
	assert(type != SpriteType::Recolour);
	return (Sprite*)GetRawSprite(sprite, type);
}

/** Remove all encoded sprites from the sprite cache without discarding sprite location information. */
inline void GfxClearSpriteCache() { openttd_rust_gfx_clear_sprite_cache(); }

#endif /* SPRITECACHE_H */
