/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file video_driver.hpp Minimal C++ face of the active Rust video driver. */

#ifndef VIDEO_VIDEO_DRIVER_HPP
#define VIDEO_VIDEO_DRIVER_HPP

#include "../rust/video_driver_ffi.h"

/** The active video driver, whose calls Rust (`video_driver.rs`) handles. */
class VideoDriver {
public:
	void MainLoop();

	void GameLoopPause()
	{
		openttd_rust_video_driver_game_loop_pause();
	}

	/**
	 * Get the currently active instance of the video driver.
	 */
	static VideoDriver *GetInstance()
	{
		static VideoDriver instance;
		return openttd_rust_video_driver_has_instance() != 0 ? &instance : nullptr;
	}
};

#endif /* VIDEO_VIDEO_DRIVER_HPP */
