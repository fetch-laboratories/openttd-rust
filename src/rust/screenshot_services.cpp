/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file screenshot_services.cpp What the screenshots of Rust (`screenshot.rs`) call in C++. */
#include "../stdafx.h"
#include "../fios.h"
#include "../saveload/saveload.h"
#include "../screenshot_gui.h"
#include "../smallmap_gui.h"
#include "../strings_type.h"
#include "../textbuf_gui.h"
#include "../tile_map.h"
#include "../video/video_driver.hpp"
#include "screenshot_ffi.h"
#include "screenshot_table.h"
#include "service_table_check.hpp"
#include "string_services.h"
#include "../safeguards.h"

/** Callback on the confirmation window for huge screenshots. */
static void ScreenshotConfirmationCallback(Window *, bool confirmed)
{
	openttd_rust_screenshot_confirmation(confirmed ? 1 : 0);
}

static std::optional<VideoDriver::VideoBufferLocker> _video_buffer_lock; ///< The lock of a crash's screenshot.

static const OpenTTDScreenshotServices _rust_screenshot_services{
	.file_to_saveload_name = []() noexcept { return RustByteSpan(_file_to_saveload.name); },
	.generate_default_save_name = [](void *name) noexcept { RustBytesAssign(*static_cast<RustVector<uint8_t> *>(name), GenerateDefaultSaveName()); },
	.lock_video_buffer = []() noexcept { _video_buffer_lock.emplace(); },
	.queue_screenshot = [](uint8_t t, OpenTTDByteSpan name, uint32_t width, uint32_t height) noexcept {
		/* Capture by value to not break scope. */
		std::string copy{RustByteSpanView(name)};
		VideoDriver::GetInstance()->QueueOnMainThread([=] { openttd_rust_real_make_screenshot(t, RustByteSpan(copy), width, height); });
	},
	.set_screenshot_window_visibility = [](uint8_t hide) noexcept { SetScreenshotWindowVisibility(hide != 0); },
	.show_query = [](OpenTTDByteSpan caption, OpenTTDByteSpan message) noexcept {
		ShowQuery(EncodedString{std::string{RustByteSpanView(caption)}}, EncodedString{std::string{RustByteSpanView(message)}}, nullptr, ScreenshotConfirmationCallback);
	},
	.small_map_owner_pixels = [](uint32_t index) noexcept -> uint32_t {
		TileIndex tile{index};
		return GetSmallMapOwnerPixels(tile, GetTileType(tile), IncludeHeightmap::Never);
	},
	.unlock_video_buffer = []() noexcept { _video_buffer_lock.reset(); },
};
[[maybe_unused]] static const bool _rust_screenshot_bound = (openttd_rust_screenshot_bind(&_rust_screenshot_services), true);
#include "abi-visit-OpenTTDScreenshotServices.hpp"
bool CheckAbi_screenshot() { return AbiServicesComplete(_rust_screenshot_services); }
