/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_command.cpp Command handling over network connections. */

#include "../stdafx.h"
#include "network_base.h"
#include "../command_func.h"
#include "../rust/network_frame_ffi.h"
#include "../airport_cmd.h"
#include "../dock_cmd.h"
#include "../rail_cmd.h"
#include "../road_cmd.h"
#include "../script/script_cmd.h"
#include "../rust/company_adapter.h"
#include "../rust/command_services.h"
#include "../rust/network_command_table.h"

#include "../safeguards.h"

/* Only names for #GetNetworkCallbackIndex: kept for console adapters (#1777). */
void CcBuildRoadTunnel(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcBuildRailTunnel(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcRoadDepot(Commands, const CommandCost &, TileIndex, RoadType, DiagDirection) { NOT_REACHED(); }
void CcRailDepot(Commands, const CommandCost &, TileIndex, RailType, DiagDirection) { NOT_REACHED(); }
void CcPlaySound_CONSTRUCTION_OTHER(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcPlaySound_CONSTRUCTION_RAIL(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcStation(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcRoadStop(Commands, const CommandCost &, TileIndex, uint8_t, uint8_t, RoadStopType, bool, DiagDirection, RoadType, RoadStopClassID, uint16_t, StationID, bool) { NOT_REACHED(); }
void CcBuildAirport(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcBuildDocks(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcPlaySound_CONSTRUCTION_WATER(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }

/** Typed list of all possible callbacks. */
static constexpr auto _callback_tuple = std::make_tuple(
	(CommandCallback *)nullptr, // Make sure this is actually a pointer-to-function.
	(CommandCallback *)nullptr,
	&CcBuildAirport,
	(CommandCallback *)nullptr,
	&CcPlaySound_CONSTRUCTION_WATER,
	&CcBuildDocks,
	(CommandCallback *)nullptr,
	&CcBuildRoadTunnel,
	&CcBuildRailTunnel,
	(CommandCallback *)nullptr,
	&CcRoadDepot,
	&CcRailDepot,
	(CommandCallback *)nullptr,
	(CommandCallback *)nullptr,
	&CcPlaySound_CONSTRUCTION_OTHER,
	&CcPlaySound_CONSTRUCTION_RAIL,
	&CcStation,
	(CommandCallback *)nullptr,
	&CcAI,
	(CommandCallback *)nullptr,
	(CommandCallback *)nullptr,
	(CommandCallback *)nullptr,
	&CcRoadStop,
	(CommandCallback *)nullptr,
	&CcGame,
	(CommandCallback *)nullptr,
	(CommandCallback *)nullptr,
	(CommandCallback *)nullptr
);

#ifdef SILENCE_GCC_FUNCTION_POINTER_CAST
/*
 * We cast specialized function pointers to a generic one, but don't use the
 * converted value to call the function, which is safe, except that GCC
 * helpfully thinks it is not.
 *
 * "Any pointer to function can be converted to a pointer to a different function type.
 * Calling the function through a pointer to a different function type is undefined,
 * but converting such pointer back to pointer to the original function type yields
 * the pointer to the original function." */
#	pragma GCC diagnostic push
#	pragma GCC diagnostic ignored "-Wcast-function-type"
#endif

/* Helpers to generate the callback table from the callback list. */

inline constexpr size_t _callback_tuple_size = std::tuple_size_v<decltype(_callback_tuple)>;

template <size_t... i>
inline auto MakeCallbackTable(std::index_sequence<i...>) noexcept
{
	return std::array<CommandCallback *, sizeof...(i)>{{ reinterpret_cast<CommandCallback *>(reinterpret_cast<void(*)()>(std::get<i>(_callback_tuple)))... }}; // MingW64 fails linking when casting a pointer to its own type. To work around, cast it to some other type first.
}

/** Type-erased table of callbacks. */
static const auto _callback_table = MakeCallbackTable(std::make_index_sequence<_callback_tuple_size>{});

/**
 * The index of a callback in the callback table, which goes over the network.
 * @param callback The callback, which must be registered here to be used when Posting commands.
 * @return The index.
 */
uint8_t GetNetworkCallbackIndex(CommandCallback *callback)
{
	auto it = std::ranges::find(_callback_table, callback);
	assert(it != _callback_table.end());
	return it == _callback_table.end() ? 0 : static_cast<uint8_t>(it - _callback_table.begin());
}

/**
 * Call the native CommandCallbackData callback at index Tcb when it matches index.
 * @tparam Tcb Index into _callback_tuple, used for both the match and the lookup.
 * @param index Runtime callback index from Rust.
 * @param cmd The command that was executed.
 * @param result The result of the executed command.
 * @param args The packed arguments of the command.
 * @param results The packed results of the command.
 * @return True if index matched Tcb and the callback ran.
 */
template <size_t Tcb>
static bool TryDataCallback(uint8_t index, Commands cmd, const CommandCost &result, OpenTTDByteSpan args, OpenTTDByteSpan results)
{
	if (index != Tcb) return false;
	std::span<const uint8_t> args_span{args.data, args.size};
	std::span<const uint8_t> results_span{results.data, results.size};
	std::get<Tcb>(_callback_tuple)(cmd, result, CommandDataBuffer(args_span.begin(), args_span.end()), CommandDataBuffer(results_span.begin(), results_span.end()));
	return true;
}

static constexpr size_t CC_AI_INDEX = 18;
static constexpr size_t CC_GAME_INDEX = 24;
static_assert(_callback_tuple_size == 28); // network_command.rs CALLBACKS
static_assert(std::get<CC_AI_INDEX>(_callback_tuple) == &CcAI);
static_assert(std::get<CC_GAME_INDEX>(_callback_tuple) == &CcGame);

#ifdef SILENCE_GCC_FUNCTION_POINTER_CAST
#	pragma GCC diagnostic pop
#endif

static_assert(CMD_COMPANY_ALLOW_LIST_CTRL == 91);
static_assert(to_underlying(CommandFlag::Offline) == 2);
const OpenTTDNetworkCommandServices &GetRustNetworkCommandServices() noexcept
{
	static const OpenTTDNetworkCommandServices services{
		.company = &GetRustCompanyServices(),
		.native_callback = [](uint8_t index, uint8_t cmd, const OpenTTDCommandCost *result, OpenTTDByteSpan args, OpenTTDByteSpan results) noexcept {
			const CommandCost cost = CommandCost::ScalarsOnly(*result);
			if (!TryDataCallback<CC_AI_INDEX>(index, static_cast<Commands>(cmd), cost, args, results) &&
					!TryDataCallback<CC_GAME_INDEX>(index, static_cast<Commands>(cmd), cost, args, results)) {
				NOT_REACHED();
			}
		},
		.network = []() noexcept { return &GetRustNetworkFrameServices(); },
	};
	return services;
}

#include "../rust/service_table_check.hpp"
#include "abi-visit-OpenTTDNetworkCommandServices.hpp"
bool CheckAbi_network_command()
{
	return AbiServicesComplete(GetRustNetworkCommandServices());
}
