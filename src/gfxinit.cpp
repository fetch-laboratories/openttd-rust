/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file gfxinit.cpp What the initializing of the (GRF) graphics, which is in Rust, calls in C++. */

#include "stdafx.h"
#include "debug.h"
#include "newgrf.h"
#include "fontcache.h"
#include "gfx_func.h"
#include "blitter/factory.hpp"
#include "network/network_func.h"
#include "video/video_driver.hpp"
#include "window_func.h"
#include "palette_func.h"
#include "spritecache.h"
#include "string_func.h"
#include "rust/gfxinit_table.h"
#include "rust/newgrf_loading_ffi.h"
#include "rust/service_table_check.hpp"
#include "rust/string_services.h"

#include "safeguards.h"

static_assert(S8BPP_NONE == 0 && sizeof(_support8bpp) == sizeof(Support8bpp));

static const OpenTTDGfxInitServices _rust_gfxinit_services{
	.after_blitter_change = []() noexcept -> uint8_t { return VideoDriver::GetInstance()->AfterBlitterChange(); },
	.blitter_autodetected = &_blitter_autodetected,
	.clear_font_caches = []() noexcept { FontCache::ClearFontCaches(FONTSIZES_ALL); },
	.clear_sprite_cache = []() noexcept { GfxClearSpriteCache(); },
	.clear_system_sprites = []() noexcept { VideoDriver::GetInstance()->ClearSystemSprites(); },
	.font_aa_state = []() noexcept -> uint8_t { return GetFontAAState(); },
	.grf = []() noexcept { return &GetRustGrfLoadingServices(); },
	.init_palettes = []() noexcept { GfxInitPalettes(); },
	.init_sprite_mem = []() noexcept { GfxInitSpriteMem(); },
	.init_unicode_glyph_map = []() noexcept { InitializeUnicodeGlyphMap(); },
	.network_after_newgrf_scan = []() noexcept { NetworkAfterNewGRFScan(); },
	.queue_real_change_blitter = [](OpenTTDByteSpan repl_blitter) noexcept { VideoDriver::GetInstance()->QueueOnMainThread([repl_blitter]() { openttd_rust_real_change_blitter(repl_blitter); }); },
	.reinit_all_windows = []() noexcept { ReInitAllWindows(false); },
	.select_blitter = [](OpenTTDByteSpan name) noexcept -> uint8_t { return BlitterFactory::SelectBlitter(RustByteSpanView(name)) != nullptr; },
	.show_info = [](OpenTTDByteSpan message) noexcept { ShowInfoI(RustByteSpanView(message)); },
	.sprite_count_for_file = [](OpenTTDByteSpan filename, SpriteID begin, SpriteID end) noexcept -> uint32_t { return GetSpriteCountForFile(std::string{RustByteSpanView(filename)}, begin, end); },
	.str_natural_compare = [](OpenTTDByteSpan s1, OpenTTDByteSpan s2) noexcept { return StrNaturalCompare(RustByteSpanView(s1), RustByteSpanView(s2)); },
	.support8bpp = &_support8bpp,
	.update_cursor_size = []() noexcept { UpdateCursorSize(); },
};
/* Bound before main, as -h lists the base sets while the command line is read. */
[[maybe_unused]] static const bool _rust_gfxinit_bound = (openttd_rust_gfxinit_bind(&_rust_gfxinit_services), true);
#include "abi-visit-OpenTTDGfxInitServices.hpp"
bool CheckAbi_gfxinit() { return AbiServicesComplete(_rust_gfxinit_services); }

/** Check whether we still use the right blitter, or use another (better) one. */
void CheckBlitter()
{
	openttd_rust_check_blitter();
}
