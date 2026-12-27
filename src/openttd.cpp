/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file openttd.cpp The C++ side of starting, running and ending OpenTTD, which Rust does (openttd.rs, session.rs). */

#include "stdafx.h"

#include "music/music_driver.hpp"
#include "video/video_driver.hpp"
#include "error_func.h"
#include "fileio_func.h"
#include "gui.h"
#include "newgrf.h"
#include "news_func.h"
#include "rail_gui.h"
#include "road_gui.h"
#include "strings_func.h"
#include "vehicle_func.h"
#include "viewport_func.h"
#include "gfx_func.h"
#include "elrail_func.h"
#include "linkgraph/linkgraphschedule.h"
#include "network/network.h"
#include "network/network_func.h"
#include "network/network_gui.h"
#include "network/network_survey.h"

#include "rust/session_native.hpp"
#include "rust/startup_table.h"

#include "safeguards.h"

void MusicLoop();
bool HandleBootstrap();

extern void OSOpenBrowser(const std::string &url);
extern void ShowOSErrorBox(std::string_view buf, bool system);

/**
 * Error handling for fatal user errors.
 * @param str the string to print.
 * @note Does NEVER return.
 */
void UserErrorI(const std::string &str)
{
	openttd_rust_user_error(RustByteSpan(str));
}

/**
 * Error handling for fatal non-user errors.
 * @param str the string to print.
 * @note Does NEVER return.
 */
void FatalErrorI(const std::string &str)
{
	openttd_rust_fatal_error(RustByteSpan(str));
}

void MakeNewgameSettingsLive()
{
	openttd_rust_session_settings();
}

void OpenBrowser(const std::string &url)
{
	openttd_rust_open_browser(RustByteSpan(url));
}

/**
 * Main entry point for this lovely game.
 * @param arguments The command line arguments passed to the application.
 * @return 0 when there is no error.
 */
int openttd_main(std::span<std::string_view> arguments)
{
	std::vector<OpenTTDByteSpan> spans;
	for (std::string_view argument : arguments) spans.push_back(RustByteSpan(argument));

	OpenTTDSessionFrame frame;
	int result = openttd_rust_main(&GetRustSessionServices(), &frame, spans.data(), spans.size());
	frame.Rethrow();
	return result;
}

void HandleExitGameRequest()
{
	openttd_rust_handle_exit_game_request();
}

void SwitchToMode(SwitchMode new_mode)
{
	OpenTTDSessionFrame frame;
	openttd_rust_session_switch(&GetRustSessionServices(), &frame, new_mode);
	frame.Rethrow();
}

/**
 * Reset the interval of the autosave.
 *
 * If reset is not set, this does not set the elapsed time on the timer,
 * so if the interval is smaller, it might result in an autosave being done
 * immediately.
 *
 * @param reset Whether to reset the timer back to zero, or to continue.
 */
void ChangeAutosaveFrequency(bool reset)
{
	openttd_rust_change_autosave_frequency(reset);
}

/**
 * Request a new NewGRF scan. This will be executed on the next game-tick.
 * This is mostly needed to ensure NewGRF scans (which are blocking) are
 * done in the game-thread, and not in the draw-thread (which most often
 * triggers this request).
 * @param callback Optional callback to call when NewGRF scan is completed.
 * @return True when the NewGRF scan was actually requested, false when the scan was already running.
 */
bool RequestNewGRFScan(NewGRFScanCallback *callback)
{
	return openttd_rust_session_scan(callback);
}

void GameLoop()
{
	OpenTTDSessionFrame frame;
	openttd_rust_session_game_loop(&GetRustSessionServices(), &frame);
	frame.Rethrow();
}

static const OpenTTDStartupServices _rust_startup_services{
#if defined(ALLOW_INVALID_SIGNATURE)
	.allow_invalid_signature = true,
#else
	.allow_invalid_signature = false,
#endif
	.ask_exit_game = []() noexcept { AskExitGame(); },
	.claim_mouse_pointer = []() noexcept { VideoDriver::GetInstance()->ClaimMousePointer(); },
	.clean_pools = [](uint8_t pt) noexcept { PoolBase::Clean(PoolTypes{pt}); },
#if defined(_WIN32)
	.create_console = []() noexcept { CreateConsole(); },
#else
	.create_console = []() noexcept {}, // Only Windows has a console to create.
#endif
	.determine_paths = [](OpenTTDByteSpan exe, bool only_local_path) noexcept { DeterminePaths(RustByteSpanView(exe), only_local_path); },
	.handle_bootstrap = []() noexcept -> uint8_t { return HandleBootstrap(); },
	.initialize_gui = []() noexcept { InitializeGUI(); },
	.initialize_language_packs = []() noexcept { InitializeLanguagePacks(); },
	.main_loop = []() noexcept { VideoDriver::GetInstance()->MainLoop(); },
	.music_set_volume = [](uint8_t vol) noexcept { MusicDriver::GetInstance()->SetVolume(vol); },
	.network_client_connect_game = [](OpenTTDByteSpan connection_string, OpenTTDByteSpan join_server_password) noexcept { NetworkClientConnectGame(RustByteSpanView(connection_string), COMPANY_NEW_COMPANY, std::string{RustByteSpanView(join_server_password)}); },
	.os_open_browser = [](OpenTTDByteSpan url) noexcept { OSOpenBrowser(std::string{RustByteSpanView(url)}); },
	.reset_vehicle_viewport_hash = []() noexcept { ResetVehicleViewportHash(); },
	.show_os_error_box = [](OpenTTDByteSpan buf, bool system) noexcept { ShowOSErrorBox(RustByteSpanView(buf), system); },
	.transmit_survey = []() noexcept { _survey.Transmit(NetworkSurveyHandler::Reason::EXIT, true); },
	.video_has_gui = []() noexcept -> uint8_t { return VideoDriver::GetInstance()->HasGUI(); },
};
[[maybe_unused]] static const bool _rust_startup_bound = (openttd_rust_startup_bind(&_rust_startup_services), true);
#include "abi-visit-OpenTTDStartupServices.hpp"

#include "rust/session_services.inc"
bool CheckAbi_startup() { return AbiServicesComplete(_rust_startup_services); }
