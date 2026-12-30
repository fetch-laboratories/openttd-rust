/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
#pragma once
#include "sprite.h"
#include "tile_cmd.h"
/* TileInfo derives Coord3D, DrawTileSeqStruct derives SpriteBounds and DrawTileSpriteSpan derives DrawTileSprites, which has
 * a virtual table, so offsetof is conditionally supported; every offset is checked under each ABI. */
static void SpriteLayouts()
{
#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Winvalid-offsetof"
#endif
#include "abi-layout-sprite.inc"
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
	/* A std::span has no named members: the Rust layout of DrawTileSpriteSpan (sprite.rs) reads its
	 * first word as the data pointer and its second as the length, which this standard library must hold. */
	static const DrawTileSeqStruct sequence[3]{};
	const DrawTileSpriteSpan span{PalSpriteID{}, std::span<const DrawTileSeqStruct>(sequence, 3)};
	static_assert(sizeof(span.seq) == 2 * sizeof(uintptr_t));
	uintptr_t words[2];
	std::memcpy(words, &span.seq, sizeof(words));
	CHECK(words[0] == reinterpret_cast<uintptr_t>(span.seq.data()));
	CHECK(words[1] == span.seq.size());
}
ABI_PROBE(SpriteLayouts);
