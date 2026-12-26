/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file command_func.h Functions related to commands. */

#ifndef COMMAND_FUNC_H
#define COMMAND_FUNC_H

#include "command_type.h"
#include "network/network_type.h"
#include "company_type.h"
#include "company_func.h"
#include "core/backup_type.hpp"
#include "misc/endian_buffer.hpp"
#include "rust/command_services_ffi.h"
#include <exception>

/**
 * Define a default return value for a failed command.
 *
 * This variable contains a CommandCost object with is declared as "failed".
 * Other functions just need to return this error if there is an error,
 * which doesn't need to specific by a StringID.
 */
static const CommandCost CMD_ERROR = CommandCost(INVALID_STRING_ID);

void NetworkSendCommand(Commands cmd, StringID err_message, CommandCallback *callback, CompanyID company, const CommandDataBuffer &cmd_data);
uint8_t GetNetworkCallbackIndex(CommandCallback *callback);

bool IsValidCommand(Commands cmd);
CommandFlags GetCommandFlags(Commands cmd);
uint8_t GetCommandType(Commands cmd) noexcept;
std::string_view GetCommandName(Commands cmd);

template <Commands Tcmd>
constexpr CommandFlags GetCommandFlags()
{
	return CommandTraits<Tcmd>::flags;
}

/**
 * Extracts the DC flags needed for DoCommand from the flags returned by GetCommandFlags
 * @param cmd_flags Flags from GetCommandFlags
 * @return flags for DoCommand
 */
static constexpr inline DoCommandFlags CommandFlagsToDCFlags(CommandFlags cmd_flags)
{
	DoCommandFlags flags = {};
	if (cmd_flags.Test(CommandFlag::NoWater)) flags.Set(DoCommandFlag::NoWater);
	if (cmd_flags.Test(CommandFlag::Auto)) flags.Set(DoCommandFlag::Auto);
	if (cmd_flags.Test(CommandFlag::AllTiles)) flags.Set(DoCommandFlag::AllTiles);
	return flags;
}

/** Helper class to keep track of command nesting level; Rust holds the depth. */
struct RecursiveCommandCounter {
	RecursiveCommandCounter() noexcept : top_level(openttd_rust_command_enter() != 0) {}
	~RecursiveCommandCounter() noexcept { openttd_rust_command_leave(); }

	/** Are we in the top-level command execution? */
	bool IsTopLevel() const { return this->top_level; }
private:
	bool top_level;
};

#if defined(__GNUC__) && !defined(__clang__)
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
#	define SILENCE_GCC_FUNCTION_POINTER_CAST
#endif

template <Commands TCmd, typename T, bool THasTile> struct CommandHelper;

/** The packed arguments of a command without a string, in place. */
class FixedCommandArguments {
public:
	using value_type = uint8_t;
	void push_back(uint8_t byte) { this->bytes[this->count++] = byte; }
	const uint8_t *data() const { return this->bytes.data(); }
	size_t size() const { return this->count; }
private:
	std::array<uint8_t, 32> bytes; ///< Every command's arguments without a string fit: 17 bytes at most.
	size_t count = 0;
};
/** The storage of a command's packed arguments: a vector only where a string, which the original copies too, has no size limit. */
template <typename Ttuple> struct CommandArgumentsHelper;
template <typename... Targs>
struct CommandArgumentsHelper<std::tuple<Targs...>> {
	using Buffer = std::conditional_t<((std::is_same_v<Targs, std::string> || std::is_same_v<Targs, EncodedString>) || ...), CommandDataBuffer, FixedCommandArguments>;
};
/** Pack the arguments of a command. */
template <Commands Tcmd, typename Ttuple>
inline auto PackCommandArguments(const Ttuple &args)
{
	using Buffer = typename CommandArgumentsHelper<typename CommandTraits<Tcmd>::Args>::Buffer;
	Buffer buffer;
	EndianBufferWriter<Buffer> writer{buffer};
	writer << args;
	return buffer;
}

/** Run an entry with an exception slot, and raise again what a script raised in it. Only CMD_COMPANY_CTRL starts scripts. */
template <Commands Tcmd, typename F>
inline void RunCommandEntry(F &&entry)
{
	if constexpr (Tcmd == CMD_COMPANY_CTRL) {
		std::exception_ptr unwind;
		entry(reinterpret_cast<ScriptUnwind *>(&unwind));
		if (unwind) std::rethrow_exception(unwind);
	} else {
		entry(nullptr);
	}
}

/**
 * Templated wrapper that exposes the command parameter arguments
 * for the various Command::Do/Post calls.
 * @tparam Tcmd The command-id to execute.
 * @tparam Tret Return type of the command.
 * @tparam Targs The command parameter types.
 */
template <Commands Tcmd, typename Tret, typename... Targs>
struct CommandHelper<Tcmd, Tret(*)(DoCommandFlags, Targs...), true> {
private:
	/** Extract the \c CommandCost from a command proc result. */
	static inline CommandCost &ExtractCommandCost(Tret &ret)
	{
		if constexpr (std::is_same_v<Tret, CommandCost>) {
			return ret;
		} else {
			return std::get<0>(ret);
		}
	}

	/** The native result of a command proc result, for the Rust lifecycle steps. */
	static inline OpenTTDCommandCost *Cost(Tret &ret)
	{
		return reinterpret_cast<OpenTTDCommandCost *>(&ExtractCommandCost(ret));
	}

	/** Read what a command returns after its \c CommandCost. */
	template <size_t... Tindices>
	static inline void ReadResults(EndianBufferReader &reader, Tret &ret, std::index_sequence<Tindices...>)
	{
		((reader >> std::get<Tindices + 1>(ret)), ...);
	}

	/** Make a command proc result from a \c CommandCost. */
	static inline Tret MakeResult(const CommandCost &cost)
	{
		Tret ret{};
		ExtractCommandCost(ret) = cost;
		return ret;
	}

public:
	/**
	 * This function executes a given command with the parameters from the #CommandProc parameter list.
	 * Depending on the flags parameter it executes or tests a command.
	 *
	 * @note This function is to be called from the StateGameLoop or from within the execution of a Command.
	 * This function must not be called from the context of a "player" (real person, AI, game script).
	 * Use ::Post for commands directly triggered by "players".
	 *
	 * @param flags Flags for the command and how to execute the command
	 * @param args Parameters for the command
	 * @see CommandProc
	 * @return the cost
	 */
	static Tret Do(DoCommandFlags flags, Targs... args)
	{
		const auto &services = GetRustCommandServices();
		if constexpr (std::is_same_v<TileIndex, std::tuple_element_t<0, std::tuple<Targs...>>>) {
			/* Do not even think about executing out-of-bounds tile-commands. */
			TileIndex tile = std::get<0>(std::make_tuple(args...));
			if (openttd_rust_command_tile_rejected(&services, tile.base(), flags.Test(DoCommandFlag::AllTiles)) != 0) return MakeResult(CMD_ERROR);
		}

		RecursiveCommandCounter counter{};

		/* Only execute the test call if it's toplevel, or we're not execing. */
		if (openttd_rust_command_do_test(&services, counter.IsTopLevel(), flags.base()) != 0) {
			Tret res = CommandTraits<Tcmd>::proc(DoCommandFlags{flags}.Reset(DoCommandFlag::Execute), args...);
			if (openttd_rust_command_do_tested(&services, Cost(res), flags.base(), counter.IsTopLevel()) == 0) return res; // Can modify res.
		}

		/* Execute the command here. All cost-relevant functions set the expenses type
		 * themselves to the cost object at some point. */
		Tret res = CommandTraits<Tcmd>::proc(flags, args...);
		openttd_rust_command_do_executed(&services, Cost(res), flags.base(), counter.IsTopLevel());

		return res;
	}

	/**
	 * Shortcut for the long Post when not using a callback.
	 * @param err_message Message prefix to show on error
	 * @param args Parameters for the command
	 */
	static inline bool Post(StringID err_message, Targs... args) { return Post<CommandCallback>(err_message, nullptr, std::forward<Targs>(args)...); }
	/**
	 * Shortcut for the long Post when not using an error message.
	 * @param callback A callback function to call after the command is finished
	 * @param args Parameters for the command
	 */
	template <typename Tcallback>
	static inline bool Post(Tcallback *callback, Targs... args) { return Post((StringID)0, callback, std::forward<Targs>(args)...); }
	/**
	 * Shortcut for the long Post when not using a callback or an error message.
	 * @param args Parameters for the command
	 */
	static inline bool Post(Targs... args) { return Post<CommandCallback>((StringID)0, nullptr, std::forward<Targs>(args)...); }

	/**
	 * Top-level network safe command execution for the current company.
	 * Must not be called recursively. The callback is called when the
	 * command succeeded or failed.
	 *
	 * @param err_message Message prefix to show on error
	 * @param callback A callback function to call after the command is finished
	 * @param args Parameters for the command
	 * @return \c true if the command succeeded, else \c false.
	 */
	template <typename Tcallback>
	static bool Post(StringID err_message, Tcallback *callback, Targs... args)
	{
		return InternalPost(err_message, callback, TileIndex{}, std::forward_as_tuple(args...));
	}

	/**
	 * Prepare a command to be send over the network
	 * @param cmd The command to execute (a CMD_* value)
	 * @param err_message Message prefix to show on error
	 * @param company The company that wants to send the command
	 * @param args Parameters for the command
	 */
	static void SendNet(StringID err_message, CompanyID company, Targs... args)
	{
		auto args_tuple = std::forward_as_tuple(args...);

		::NetworkSendCommand(Tcmd, err_message, nullptr, company, EndianBufferWriter<CommandDataBuffer>::FromValue(args_tuple));
	}

	/**
	 * Top-level network safe command execution without safety checks.
	 * @param err_message Message prefix to show on error
	 * @param callback A callback function to call after the command is finished
	 * @param my_cmd indicator if the command is from a company or server (to display error messages for a user)
	 * @param estimate_only whether to give only the estimate or also execute the command
	 * @param location Tile location for user feedback.
	 * @param args Parameters for the command
	 * @return the command cost of this function.
	 */
	template <typename Tcallback>
	static Tret Unsafe(StringID err_message, Tcallback *callback, [[maybe_unused]] bool my_cmd, bool estimate_only, TileIndex location, std::tuple<Targs...> args)
	{
		const auto packed = PackCommandArguments<Tcmd>(args);
		const OpenTTDCommandPosting posting = Posting(packed, err_message, callback, location);
		OpenTTDCommandResults results{}; // Rust writes through a reference, which needs initialized bytes.
		Tret ret{};
		OpenTTDCommandCost *cost = Cost(ret);
		RunCommandEntry<Tcmd>([&](ScriptUnwind *unwind) { openttd_rust_command_unsafe(&posting, estimate_only, cost, &results, unwind); });
		if constexpr (!std::is_same_v<Tret, CommandCost>) {
			EndianBufferReader reader{std::span<const uint8_t>(results.data, results.size)};
			ReadResults(reader, ret, std::make_index_sequence<std::tuple_size_v<Tret> - 1>{});
		}
		return ret;
	}

protected:
	/** What Rust posts: the command with its packed arguments, which the record borrows. */
	template <typename Tpacked, typename Tcallback>
	static OpenTTDCommandPosting Posting(const Tpacked &packed, StringID err_message, Tcallback *callback, TileIndex location)
	{
		return {
			.args = {packed.data(), packed.size()},
			.err_message = err_message,
			.location = location.base(),
			.cmd = Tcmd,
			.callback = ::GetNetworkCallbackIndex(reinterpret_cast<CommandCallback *>(reinterpret_cast<void(*)()>(callback))),
		};
	}

	/**
	 * Post the command in Rust, which owns every step of it.
	 * @param err_message Message prefix to show on error
	 * @param callback A callback function to call after the command is finished
	 * @param location Tile location for user feedback, for a command that has none in its arguments.
	 * @param args Parameters for the command
	 * @return \c true if the command succeeded, else \c false.
	 */
	template <typename Tcallback>
	static bool InternalPost(StringID err_message, Tcallback *callback, TileIndex location, std::tuple<const Targs &...> args)
	{
		const auto packed = PackCommandArguments<Tcmd>(args);
		const OpenTTDCommandPosting posting = Posting(packed, err_message, callback, location);
		bool succeeded = false;
		RunCommandEntry<Tcmd>([&](ScriptUnwind *unwind) { succeeded = openttd_rust_command_post(&posting, unwind) != 0; });
		return succeeded;
	}
};

/**
 * Overload for #CommandHelper that exposes additional \c Post variants
 * for commands that don't take a TileIndex themselves.
 * @tparam Tcmd The command-id to execute.
 * @tparam Tret Return type of the command.
 * @tparam Targs The command parameter types.
 */
template <Commands Tcmd, typename Tret, typename... Targs>
struct CommandHelper<Tcmd, Tret(*)(DoCommandFlags, Targs...), false> : CommandHelper<Tcmd, Tret(*)(DoCommandFlags, Targs...), true>
{
	/* Do not allow Post without explicit location. */
	static inline bool Post(StringID err_message, Targs... args) = delete;
	template <typename Tcallback>
	static inline bool Post(Tcallback *callback, Targs... args) = delete;
	static inline bool Post(Targs... args) = delete;
	template <typename Tcallback>
	static bool Post(StringID err_message, Tcallback *callback, Targs... args) = delete;

	/**
	 * Shortcut for Post when not using a callback.
	 * @param err_message Message prefix to show on error
	 * @param location Tile location for user feedback.
	 * @param args Parameters for the command
	 */
	static inline bool Post(StringID err_message, TileIndex location, Targs... args) { return Post<CommandCallback>(err_message, nullptr, location, std::forward<Targs>(args)...); }
	/**
	 * Shortcut for Post when not using an error message.
	 * @param callback A callback function to call after the command is finished
	 * @param location Tile location for user feedback.
	 * @param args Parameters for the command
	 */
	template <typename Tcallback>
	static inline bool Post(Tcallback *callback, TileIndex location, Targs... args) { return Post((StringID)0, callback, location, std::forward<Targs>(args)...); }
	/**
	 * Shortcut for Post when not using a callback or an error message.
	 * @param location Tile location for user feedback.
	 * @param args Parameters for the command*
	 */
	static inline bool Post(TileIndex location, Targs... args) { return Post<CommandCallback>((StringID)0, nullptr, location, std::forward<Targs>(args)...); }

	/**
	 * Post variant that takes a TileIndex (for error window location and text effects) for
	 * commands that don't take a TileIndex by themselves.
	 * @param err_message Message prefix to show on error
	 * @param callback A callback function to call after the command is finished
	 * @param args Parameters for the command
	 * @return \c true if the command succeeded, else \c false.
	 */
	template <typename Tcallback>
	static inline bool Post(StringID err_message, Tcallback *callback, TileIndex location, Targs... args)
	{
		return CommandHelper<Tcmd, Tret(*)(DoCommandFlags, Targs...), true>::InternalPost(err_message, callback, location, std::forward_as_tuple(args...));
	}
};

#ifdef SILENCE_GCC_FUNCTION_POINTER_CAST
#	pragma GCC diagnostic pop
#endif

template <Commands Tcmd>
using Command = CommandHelper<Tcmd, typename CommandTraits<Tcmd>::ProcType, !GetCommandFlags<Tcmd>().Test(CommandFlag::Location)>;

/**
 * Run the procedure of a command whose body is Rust's and has no export of its own.
 * @param flags Flags for the command and how to execute the command
 * @param args Parameters for the command
 * @return The cost of the command or an error.
 */
template <Commands Tcmd>
CommandCost RustCommandProc(DoCommandFlags flags, const typename CommandTraits<Tcmd>::Args &args)
{
	const auto packed = PackCommandArguments<Tcmd>(args);
	CommandCost result;
	openttd_rust_command_proc(Tcmd, {packed.data(), packed.size()}, flags.base(), reinterpret_cast<OpenTTDCommandCost *>(&result));
	return result;
}

#endif /* COMMAND_FUNC_H */
