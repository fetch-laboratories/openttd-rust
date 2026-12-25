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
#include "gfx_layout.h"
#include "gfx_func.h"
#include "blitter/factory.hpp"
#include "network/network.h"
#include "network/network_func.h"
#include "video/video_driver.hpp"
#include "viewport_func.h"
#include "widget_type.h"
#include "window_func.h"
#include "zoom_type.h"
#include "rust/gfxinit_table.h"
#include "rust/newgrf_loading_ffi.h"
#include "rust/service_table_check.hpp"
#include "rust/string_services.h"

#include "safeguards.h"

static_assert(S8BPP_NONE == 0 && sizeof(_support8bpp) == sizeof(Support8bpp));

static const OpenTTDGfxInitServices _rust_gfxinit_services{
	.after_blitter_change = []() noexcept -> uint8_t { return VideoDriver::GetInstance()->AfterBlitterChange(); },
	.blitter_autodetected = &_blitter_autodetected,
	.clear_system_sprites = []() noexcept { VideoDriver::GetInstance()->ClearSystemSprites(); },
	.draw_overlapped_window_for_all = [](int32_t left, int32_t top, int32_t right, int32_t bottom) noexcept { DrawOverlappedWindowForAll(left, top, right, bottom); },
	.grf = []() noexcept { return &GetRustGrfLoadingServices(); },
	.has_video_driver = []() noexcept -> uint8_t { return VideoDriver::GetInstance() != nullptr; },
	.network_after_newgrf_scan = []() noexcept { NetworkAfterNewGRFScan(); },
	.queue_real_change_blitter = [](OpenTTDByteSpan repl_blitter) noexcept { VideoDriver::GetInstance()->QueueOnMainThread([repl_blitter]() { openttd_rust_real_change_blitter(repl_blitter); }); },
	.reinit_all_windows = [](uint8_t zoom_changed) noexcept { ReInitAllWindows(zoom_changed != 0); },
	.rescale_windows = [](uint8_t automatic, int32_t old_scale, int8_t old_gui_zoom) noexcept { RescaleWindows(automatic != 0, old_scale, static_cast<ZoomLevel>(old_gui_zoom)); },
	.reset_layout_cache = [](uint8_t size) noexcept { Layouter::ResetFontCache(static_cast<FontSize>(size)); },
	.select_blitter = [](OpenTTDByteSpan name) noexcept -> uint8_t { return BlitterFactory::SelectBlitter(RustByteSpanView(name)) != nullptr; },
	.setup_widget_dimensions = []() noexcept { SetupWidgetDimensions(); },
	.show_info = [](OpenTTDByteSpan message) noexcept { ShowInfoI(RustByteSpanView(message)); },
	.undraw_chat_message = []() noexcept { if (_networking) NetworkUndrawChatMessage(); },
	.update_all_virt_coords = []() noexcept { UpdateAllVirtCoords(); },
	.use_system_cursor = []() noexcept -> uint8_t { return VideoDriver::GetInstance()->UseSystemCursor(); },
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
