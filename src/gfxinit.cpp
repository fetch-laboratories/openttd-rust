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
#include "gfx_func.h"
#include "network/network.h"
#include "network/network_func.h"
#include "viewport_func.h"
#include "window_func.h"
#include "window_gui.h"
#include "zoom_type.h"
#include "rust/gfxinit_table.h"
#include "rust/newgrf_loading_ffi.h"
#include "rust/service_table_check.hpp"

#include "safeguards.h"

static_assert(S8BPP_NONE == 0 && sizeof(_support8bpp) == sizeof(Support8bpp));

static const OpenTTDGfxInitServices _rust_gfxinit_services{
	.grf = []() noexcept { return &GetRustGrfLoadingServices(); },
	.undraw_chat_message = []() noexcept { if (_networking) NetworkUndrawChatMessage(); },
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
