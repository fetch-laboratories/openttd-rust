/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file window_openers.cpp The functions of C++ windows that Rust calls (`window_openers.rs`). Each entry goes with its window. */
#include "../stdafx.h"
#include "../ai/ai_gui.hpp"
#include "../game/game_gui.hpp"
#include "../gui.h"
#include "../house.h"
#include "../industry_type.h"
#include "../newgrf_config.h"
#include "../openttd.h"
#include "../script/script_gui.h"
#include "../station_func.h"
#include "../strings_type.h"
#include "../vehicle_base.h"
#include "../viewport_func.h"
#include "../window_func.h"
#include "../window_gui.h"
#include "service_table_check.hpp"
#include "window_openers_table.h"
#include "../safeguards.h"

static const OpenTTDWindowOpeners _rust_window_openers{
	.initialize_script_gui = []() noexcept { InitializeScriptGui(); },
	.show_ai_config_window = []() noexcept { ShowAIConfigWindow(); },
	.show_gs_config_window = []() noexcept { ShowGSConfigWindow(); },
	.show_script_debug_window = [](uint8_t show_company, bool new_window) noexcept { ShowScriptDebugWindow(CompanyID{show_company}, new_window); },
};
[[maybe_unused]] static const bool _rust_window_openers_bound = (openttd_rust_window_openers_bind(&_rust_window_openers), true);
#include "abi-visit-OpenTTDWindowOpeners.hpp"
bool CheckAbi_window_openers() { return AbiServicesComplete(_rust_window_openers); }
