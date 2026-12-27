/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The parts of a command a fixture runs without `Command<cmd>::Do`, in both roles: the
 * procedure alone, and the nesting level. The candidate has both only in Rust (command.rs).
 */
#ifndef COMMAND_FIXTURE_HPP
#define COMMAND_FIXTURE_HPP
#ifndef COMMAND_FUNC_H // A native test, which has no include path to src/, includes it first.
#include "command_func.h"
#endif
#ifdef WITH_RUST
extern "C" {
uint8_t openttd_test_command_enter();
void openttd_test_command_leave();
void openttd_test_command_proc(uint8_t cmd, OpenTTDByteSpan args, uint16_t flags, OpenTTDCommandCost *out, OpenTTDCommandResults *results);
}
/** The original's helper class to keep track of command nesting level. */
struct RecursiveCommandCounter {
	RecursiveCommandCounter() noexcept : top_level(openttd_test_command_enter() != 0) {}
	~RecursiveCommandCounter() noexcept { openttd_test_command_leave(); }
	bool IsTopLevel() const { return this->top_level; }
private:
	bool top_level;
};
#endif
template <Commands Tcmd, typename T> struct CommandProcHelper;
/** `CommandTraits<Tcmd>::proc`, with none of the steps of `Do` around it. */
template <Commands Tcmd, typename Tret, typename... Targs>
struct CommandProcHelper<Tcmd, Tret(*)(DoCommandFlags, Targs...)> {
	static Tret Run(DoCommandFlags flags, Targs... args)
	{
#ifdef WITH_RUST
		const auto packed = PackCommandArguments<Tcmd>(std::tuple<const Targs &...>(args...));
		OpenTTDCommandResults results{};
		Tret ret{};
		if constexpr (std::is_same_v<Tret, CommandCost>) {
			openttd_test_command_proc(Tcmd, {packed.data(), packed.size()}, flags.base(), reinterpret_cast<OpenTTDCommandCost *>(&ret), &results);
		} else {
			openttd_test_command_proc(Tcmd, {packed.data(), packed.size()}, flags.base(), reinterpret_cast<OpenTTDCommandCost *>(&std::get<0>(ret)), &results);
			EndianBufferReader reader{std::span<const uint8_t>(results.data, results.size)};
			std::apply([&reader](auto &, auto &...values) { ((reader >> values), ...); }, ret);
		}
		return ret;
#else
		return CommandTraits<Tcmd>::proc(flags, args...);
#endif
	}
};
template <Commands Tcmd> using CommandProc = CommandProcHelper<Tcmd, typename CommandTraits<Tcmd>::ProcType>;
#endif /* COMMAND_FIXTURE_HPP */
