/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file factory.cpp The registry of all blitters, and the construction of those that are C++ classes. */

#include "../stdafx.h"
#include "../gfx_func.h"
#include "../settings_type.h"
#include "../spritecache.h"
#include "../video/video_driver.hpp"
#include "factory.hpp"
#ifndef DEDICATED
#	ifdef WITH_SSE
/* The SSE headers take their instruction level from the first one included, which 32bpp_anim_sse4.cpp makes this one. */
#		include "32bpp_anim_sse4.hpp"
#	endif /* WITH_SSE */
#	include "32bpp_anim.hpp"
#	ifdef WITH_OPENGL
#		include "40bpp_anim.hpp"
#	endif /* WITH_OPENGL */
#endif /* DEDICATED */
#include "../rust/blitter_adapter.hpp"
#include "../rust/blitter_table.h"
#include "../rust/service_table_check.hpp"

#include "../safeguards.h"

/** The state outside the blitters that Rust reads, and what this build has. */
static const OpenTTDBlitterServices _rust_blitter_services{
	.get_non_sprite = [](uint32_t sprite, uint8_t type) noexcept { return GetNonSprite(sprite, static_cast<SpriteType>(type)); },
	.has_anim_buffer = []() noexcept -> uint8_t { return VideoDriver::GetInstance() == nullptr || VideoDriver::GetInstance()->HasAnimBuffer(); },
	.screen = &_screen,
	.settings = &_rust_setting_addresses,
#ifdef WITH_COCOA
	.with_cocoa = true,
#else
	.with_cocoa = false,
#endif
#ifdef DEDICATED
	.with_dedicated = true,
#else
	.with_dedicated = false,
#endif
#ifdef WITH_OPENGL
	.with_opengl = true,
#else
	.with_opengl = false,
#endif
#ifdef WITH_SSE
	.with_sse = true,
#else
	.with_sse = false,
#endif
};
/* Bound before main, as -h lists the blitters while the command line is read. */
[[maybe_unused]] static const bool _rust_blitter_bound = (openttd_rust_blitter_bind(&_rust_blitter_services), true);
#include "abi-visit-OpenTTDBlitterServices.hpp"
bool CheckAbi_blitter() { return AbiServicesComplete(_rust_blitter_services); }

/** A blitter's name as the Rust registry's span. */
static OpenTTDByteSpan BlitterName(std::string_view name) { return {reinterpret_cast<const uint8_t *>(name.data()), name.size()}; }

/**
 * Create an instance of a blitter.
 * @param kind The blitter, which the registry found in this build.
 * @return The blitter.
 */
static std::unique_ptr<Blitter> CreateBlitter(OpenTTDBlitterKind kind)
{
	switch (kind) {
#ifndef DEDICATED
		case OpenTTDBlitterKind::Bpp32Anim: return std::make_unique<Blitter_32bppAnim>();
		case OpenTTDBlitterKind::Bpp32Optimized: return std::make_unique<Blitter_32bppOptimized>();
		case OpenTTDBlitterKind::Bpp32Simple: return std::make_unique<Blitter_32bppSimple>();
#	ifdef WITH_SSE
		case OpenTTDBlitterKind::Bpp32Sse2: return std::make_unique<Blitter_32bppSSE2>();
		case OpenTTDBlitterKind::Bpp32Sse2Anim: return std::make_unique<Blitter_32bppSSE2_Anim>();
		case OpenTTDBlitterKind::Bpp32Sse4: return std::make_unique<Blitter_32bppSSE4>();
		case OpenTTDBlitterKind::Bpp32Sse4Anim: return std::unique_ptr<Blitter>(static_cast<Blitter_32bppSSE2_Anim *>(new Blitter_32bppSSE4_Anim()));
		case OpenTTDBlitterKind::Bpp32Ssse3: return std::make_unique<Blitter_32bppSSSE3>();
#	endif /* WITH_SSE */
#	ifdef WITH_OPENGL
		case OpenTTDBlitterKind::Bpp40Anim: return std::make_unique<Blitter_40bppAnim>();
#	endif /* WITH_OPENGL */
#endif /* DEDICATED */
		default: return std::make_unique<RustBlitter>(kind);
	}
}

/**
 * Find the requested blitter and return its class.
 * @param name the blitter to select.
 * @post Sets the blitter so GetCurrentBlitter() returns it too.
 */
/* static */ Blitter *BlitterFactory::SelectBlitter(std::string_view name)
{
	OpenTTDBlitterKind kind = openttd_rust_blitter_select(BlitterName(name));
	if (kind == OpenTTDBlitterKind::Invalid) return nullptr;

	GetActiveBlitter() = CreateBlitter(kind);

	Debug(driver, 1, "Successfully {} blitter '{}'", name.empty() ? "probed" : "loaded", GetCurrentBlitter()->GetName());
	return GetCurrentBlitter();
}

/**
 * Is there a usable blitter with the given name?
 * @param name the blitter to select.
 * @return True iff SelectBlitter() would find it.
 */
/* static */ bool BlitterFactory::GetBlitterFactory(std::string_view name)
{
	return openttd_rust_blitter_find(BlitterName(name)) != OpenTTDBlitterKind::Invalid;
}

/**
 * Fill a buffer with information about the blitters.
 * @param output_iterator The buffer to fill.
 */
/* static */ void BlitterFactory::GetBlittersInfo(std::back_insert_iterator<std::string> &output_iterator)
{
	std::string info;
	openttd_rust_blitters_info(&info);
	fmt::format_to(output_iterator, "{}", info);
}
