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

/** SpriteAllocator that allocates memory via a unique_ptr array. */
class UniquePtrSpriteAllocator : public SpriteAllocator {
public:
	std::unique_ptr<std::byte[]> data;
	size_t size;
protected:
	void *AllocatePtr(size_t size) override
	{
		this->data = std::make_unique<std::byte[]>(size);
		this->size = size;
		return this->data.get();
	}
};

/**
 * Reads a sprite (from disk or sprite cache).
 * If the sprite is not available or of wrong type, a fallback sprite is returned.
 * @param sprite Sprite to read.
 * @param type Expected sprite type.
 * @param allocator Allocator function to use. Set to nullptr to use the usual sprite cache.
 * @param encoder Sprite encoder to use. Set to nullptr to use the currently active blitter.
 * @return Sprite raw data
 */
inline void *GetRawSprite(SpriteID sprite, SpriteType type, SpriteAllocator *allocator = nullptr, SpriteEncoder *encoder = nullptr)
{
	if (allocator == nullptr) return openttd_rust_get_raw_sprite(sprite, to_underlying(type), nullptr, nullptr);

	OpenTTDSpriteAllocator rust_allocator = RustSpriteAllocator(*allocator);
	if (encoder == nullptr) return openttd_rust_get_raw_sprite(sprite, to_underlying(type), &rust_allocator, nullptr);

	const OpenTTDSpriteEncoder rust_encoder{
		.context = encoder,
		.encode = [](void *context, uint8_t type, const void *sprite, OpenTTDSpriteAllocator *allocator) noexcept -> void * {
			return static_cast<SpriteEncoder *>(context)->Encode(static_cast<SpriteType>(type), *static_cast<const SpriteLoader::SpriteCollection *>(sprite), *static_cast<SpriteAllocator *>(allocator->context));
		},
		.sprite_alignment = encoder->GetSpriteAlignment(),
		.is_32bpp_supported = encoder->Is32BppSupported(),
	};
	return openttd_rust_get_raw_sprite(sprite, to_underlying(type), &rust_allocator, &rust_encoder);
}

/** Check if the given Sprite ID exists. */
inline bool SpriteExists(SpriteID sprite) { return openttd_rust_sprite_exists(sprite) != 0; }

/** Get the sprite type of a given sprite. */
inline SpriteType GetSpriteType(SpriteID sprite) { return static_cast<SpriteType>(openttd_rust_get_sprite_type(sprite)); }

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

inline const uint8_t *GetNonSprite(SpriteID sprite, SpriteType type)
{
	assert(type == SpriteType::Recolour);
	return (uint8_t*)GetRawSprite(sprite, type);
}

/** Remove all encoded sprites from the sprite cache without discarding sprite location information. */
inline void GfxClearSpriteCache() { openttd_rust_gfx_clear_sprite_cache(); }

/** Remove all encoded font sprites from the sprite cache without discarding sprite location information. */
inline void GfxClearFontSpriteCache() { openttd_rust_gfx_clear_font_sprite_cache(); }

/**
 * Get the list of cached SpriteFiles.
 * @return Read-only list of cache SpriteFiles.
 */
inline std::span<SpriteFile *const> GetCachedSpriteFiles()
{
	size_t count;
	SpriteFile *const *files = openttd_rust_get_cached_sprite_files(&count);
	return {files, count};
}

#endif /* SPRITECACHE_H */
