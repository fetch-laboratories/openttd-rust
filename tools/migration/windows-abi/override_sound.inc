/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
#pragma once
#include "newgrf_sound.h"
#include "spriteloader/sprite_file_type.hpp"
/* The managers' std::spans are checked word by word in sprite.inc. A std::shared_ptr is two
 * pointers, and Action 11 stores a SpriteFile's address as its RandomAccessFile's. */
static_assert(sizeof(std::shared_ptr<std::vector<std::byte>>) == 2 * sizeof(void *));
static void OverrideSoundLayouts()
{
#include "abi-layout-override_manager.inc"
#include "abi-layout-sound_entry.inc"
	alignas(SpriteFile) static std::byte storage[sizeof(SpriteFile)];
	auto *file = reinterpret_cast<SpriteFile *>(storage);
	CHECK(static_cast<void *>(static_cast<RandomAccessFile *>(file)) == storage);
}
ABI_PROBE(OverrideSoundLayouts);
