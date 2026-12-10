/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file landscape_generation_frame.hpp Call-local generation resources. */
#ifndef RUST_LANDSCAPE_GENERATION_FRAME_HPP
#define RUST_LANDSCAPE_GENERATION_FRAME_HPP
#include "landscape_generation_ffi.h"
#include "ground_ffi.h"
#include "road_command_services.h"
#include "heightmap_services.hpp"
#include <exception>
#include <optional>
OpenTTDLandscapeLoopServices RustLandscapeLoopServices(const OpenTTDRoadCommandContext *) noexcept;
struct RustGenerationLoop {
	RustRoadCommandContext road;
	OpenTTDLandscapeLoopServices services{RustLandscapeLoopServices(&road.view)};
	OpenTTDGenerationLoop view{GetRustTreeLoopSettings(), &services};
};
static_assert(sizeof(RustGenerationLoop) <= sizeof(OpenTTDGenerationLoopStorage));
static_assert(alignof(RustGenerationLoop) <= alignof(OpenTTDGenerationLoopStorage));
struct OpenTTDGenerationFrame {
	std::exception_ptr cancellation;
};

struct OpenTTDLandscapeGenerationCall {
	OpenTTDGenerationFrame frame;
	RustHeightmapInput heightmap;
};
#endif /* RUST_LANDSCAPE_GENERATION_FRAME_HPP */
