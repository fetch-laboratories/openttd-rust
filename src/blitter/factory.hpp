/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file factory.hpp Factory to 'query' all available blitters. */

#ifndef BLITTER_FACTORY_HPP
#define BLITTER_FACTORY_HPP

#include "base.hpp"
#include "../debug.h"
#include "../string_func.h"
#include "../rust/owned_bytes.h"


/**
 * The registry of all blitters, which is in Rust, and the active blitter.
 */
class BlitterFactory {
private:
	/**
	 * Get the currently active blitter.
	 * @return The currently active blitter.
	 */
	static std::unique_ptr<Blitter> &GetActiveBlitter()
	{
		static std::unique_ptr<Blitter> s_blitter = nullptr;
		return s_blitter;
	}

public:
	static Blitter *SelectBlitter(std::string_view name);

	/**
	 * Get the current active blitter (always set by calling SelectBlitter).
	 */
	static Blitter *GetCurrentBlitter()
	{
		return GetActiveBlitter().get();
	}

	static void GetBlittersInfo(std::back_insert_iterator<std::string> &output_iterator);
};

extern "C" RustVector<uint8_t> _ini_blitter; ///< The blitter as stored in the configuration file: Rust's static (driver.rs).
extern bool _blitter_autodetected;

#endif /* BLITTER_FACTORY_HPP */
