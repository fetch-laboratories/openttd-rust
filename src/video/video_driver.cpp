/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file video_driver.cpp Common code between video driver implementations. */

#include "../stdafx.h"
#include "../core/random_func.hpp"
#include "../network/network.h"
#include "../blitter/factory.hpp"
#include "../debug.h"
#include "../driver.h"
#include "../fontcache.h"
#include "../gfx_func.h"
#include "../progress.h"
#include "../rev.h"
#include "../thread.h"
#include "../window_func.h"
#include "../rust/service_table_check.hpp"
#include "../rust/session_native.hpp"
#include "../rust/string_services.h"
#include "../rust/video_driver_table.h"
#include "video_driver.hpp"
#include "abi-visit-OpenTTDVideoDriverServices.hpp"

#include "../safeguards.h"

void NativeVideoDriver::GameLoop()
{
	this->next_game_tick += this->GetGameInterval();

	/* Avoid next_game_tick getting behind more and more if it cannot keep up. */
	auto now = std::chrono::steady_clock::now();
	if (this->next_game_tick < now - ALLOWED_DRIFT * this->GetGameInterval()) this->next_game_tick = now;

	{
		std::lock_guard<std::mutex> lock(this->game_state_mutex);

		::GameLoop();
	}
}

void NativeVideoDriver::GameThread()
{
	while (!_exit_game) {
		this->GameLoop();

		auto now = std::chrono::steady_clock::now();
		if (this->next_game_tick > now) {
			std::this_thread::sleep_for(this->next_game_tick - now);
		} else {
			/* Ensure we yield this thread if drawings wants to take a lock on
			 * the game state. This is mainly because most OSes have an
			 * optimization that if you unlock/lock a mutex in the same thread
			 * quickly, it will never context switch even if there is another
			 * thread waiting to take the lock on the same mutex. */
			std::lock_guard<std::mutex> lock(this->game_thread_wait_mutex);
		}
	}
}

/**
 * Pause the game-loop for a bit, releasing the game-state lock. This allows,
 * if the draw-tick requested this, the drawing to happen.
 */
void NativeVideoDriver::GameLoopPause()
{
	/* If we are not called from the game-thread, ignore this request. */
	if (std::this_thread::get_id() != this->game_thread.get_id()) return;

	this->game_state_mutex.unlock();

	{
		/* See GameThread() for more details on this lock. */
		std::lock_guard<std::mutex> lock(this->game_thread_wait_mutex);
	}

	this->game_state_mutex.lock();
}

/* static */ void NativeVideoDriver::GameThreadThunk(NativeVideoDriver *drv)
{
	drv->GameThread();
}

void NativeVideoDriver::StartGameThread()
{
	if (this->is_game_threaded) {
		this->is_game_threaded = StartNewThread(&this->game_thread, "ottd:game", &NativeVideoDriver::GameThreadThunk, this);
	}

	Debug(driver, 1, "using {}thread for game-loop", this->is_game_threaded ? "" : "no ");
}

void NativeVideoDriver::StopGameThread()
{
	if (!this->is_game_threaded) return;

	this->game_thread.join();
}

void NativeVideoDriver::Tick()
{
	if (!this->is_game_threaded && std::chrono::steady_clock::now() >= this->next_game_tick) {
		this->GameLoop();

		/* For things like dedicated server, don't run a separate draw-tick. */
		if (!this->HasGUI()) {
			::InputLoop();
			::UpdateWindows();
			this->next_draw_tick = this->next_game_tick;
		}
	}

	auto now = std::chrono::steady_clock::now();
	if (this->HasGUI() && now >= this->next_draw_tick) {
		this->next_draw_tick += this->GetDrawInterval();
		/* Avoid next_draw_tick getting behind more and more if it cannot keep up. */
		if (this->next_draw_tick < now - ALLOWED_DRIFT * this->GetDrawInterval()) this->next_draw_tick = now;

		/* Locking video buffer can block (especially with vsync enabled), do it before taking game state lock. */
		this->LockVideoBuffer();

		{
			/* Tell the game-thread to stop so we can have a go. */
			std::lock_guard<std::mutex> lock_wait(this->game_thread_wait_mutex);
			std::lock_guard<std::mutex> lock_state(this->game_state_mutex);

			/* Keep the interactive randomizer a bit more random by requesting
			 * new values when-ever we can. */
			InteractiveRandom();

			this->DrainCommandQueue();

			while (this->PollEvent()) {}
			this->InputLoop();

			/* Check if the fast-forward button is still pressed. */
			if (fast_forward_key_pressed && !_networking && _game_mode != GM_MENU) {
				ChangeGameSpeed(true);
				this->fast_forward_via_key = true;
			} else if (this->fast_forward_via_key) {
				ChangeGameSpeed(false);
				this->fast_forward_via_key = false;
			}

			::InputLoop();

			/* Prevent drawing when switching mode, as windows can be removed when they should still appear. */
			if (_game_mode == GM_BOOTSTRAP || _switch_mode == SM_NONE || HasModalProgress()) {
				::UpdateWindows();
			}

			this->PopulateSystemSprites();
		}

		this->CheckPaletteAnim();
		this->Paint();

		this->UnlockVideoBuffer();

		/* Wait till the first successful drawing tick before marking the driver as operational. */
		static bool first_draw_tick = true;
		if (first_draw_tick) {
			first_draw_tick = false;
			DriverFactoryBase::MarkVideoDriverOperational();
		}
	}
}

void NativeVideoDriver::SleepTillNextTick()
{
	auto next_tick = this->next_draw_tick;
	auto now = std::chrono::steady_clock::now();

	if (!this->is_game_threaded) {
		next_tick = min(next_tick, this->next_game_tick);
	}

	if (next_tick > now) {
		std::this_thread::sleep_for(next_tick - now);
	}
}

void VideoDriver::MainLoop()
{
	OpenTTDSessionFrame frame;
	openttd_rust_video_driver_main_loop(&GetRustSessionServices(), &frame);
	frame.Rethrow();
}

/**
 * Get the caption to use for the game's title bar.
 * @return The caption.
 */
/* static */ std::string VideoDriver::GetCaption()
{
	return fmt::format("OpenTTD {}", _openttd_revision);
}

/** The video driver at the address of a Driver. */
static NativeVideoDriver &GetVideoDriver(void *driver)
{
	return *static_cast<NativeVideoDriver *>(static_cast<Driver *>(driver));
}

const OpenTTDVideoDriverServices &GetRustVideoDriverServices() noexcept
{
	static const OpenTTDVideoDriverServices services{
		.after_blitter_change = [](void *driver) noexcept -> uint8_t { return GetVideoDriver(driver).AfterBlitterChange(); },
		.change_resolution = [](void *driver, int32_t w, int32_t h) noexcept -> uint8_t { return GetVideoDriver(driver).ChangeResolution(w, h); },
		.claim_mouse_pointer = [](void *driver) noexcept -> uint8_t { return GetVideoDriver(driver).ClaimMousePointer(); },
		.edit_box_gained_focus = [](void *driver) noexcept { GetVideoDriver(driver).EditBoxGainedFocus(); },
		.edit_box_lost_focus = [](void *driver) noexcept { GetVideoDriver(driver).EditBoxLostFocus(); },
		.game_loop_pause = [](void *driver) noexcept { GetVideoDriver(driver).GameLoopPause(); },
		.get_anim_buffer = [](void *driver) noexcept -> uint8_t * { return GetVideoDriver(driver).GetAnimBuffer(); },
		.get_info_string = [](void *driver) noexcept -> OpenTTDByteSpan { return RustByteSpan(GetVideoDriver(driver).GetInfoString()); },
		.get_list_of_monitor_refresh_rates = [](void *driver, void (*push)(void *, int32_t) noexcept, void *target) noexcept {
			GetVideoDriver(driver).GetListOfMonitorRefreshRates(push, target);
		},
		.has_anim_buffer = [](void *driver) noexcept -> uint8_t { return GetVideoDriver(driver).HasAnimBuffer(); },
		.has_gui = [](void *driver) noexcept -> uint8_t { return GetVideoDriver(driver).HasGUI(); },
		.lock_video_buffer = [](void *driver) noexcept -> uint8_t { return GetVideoDriver(driver).LockVideoBuffer(); },
		.main_loop = [](void *driver) noexcept { GetVideoDriver(driver).MainLoop(); },
		.make_dirty = [](void *driver, int32_t left, int32_t top, int32_t width, int32_t height) noexcept { GetVideoDriver(driver).MakeDirty(left, top, width, height); },
		.toggle_fullscreen = [](void *driver, uint8_t fullscreen) noexcept -> uint8_t { return GetVideoDriver(driver).ToggleFullscreen(fullscreen != 0); },
		.toggle_vsync = [](void *driver, uint8_t vsync) noexcept { GetVideoDriver(driver).ToggleVsync(vsync != 0); },
		.unlock_video_buffer = [](void *driver) noexcept { GetVideoDriver(driver).UnlockVideoBuffer(); },
		.use_system_cursor = [](void *driver) noexcept -> uint8_t { return GetVideoDriver(driver).UseSystemCursor(); },
	};
	return services;
}
/* Bound before main. */
[[maybe_unused]] static const bool _rust_video_driver_bound = (openttd_rust_video_driver_bind(&GetRustVideoDriverServices()), true);
bool CheckAbi_video_driver() { return AbiServicesComplete(GetRustVideoDriverServices()); }
static_assert(alignof(NativeVideoDriver) >= 2);
