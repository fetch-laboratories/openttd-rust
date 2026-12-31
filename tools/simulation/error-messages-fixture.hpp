/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file error-messages-fixture.hpp The error messages of a call, in both games. Its adapter wraps what error_messages() of console_adapter.py names, in the original alone, and links the candidate's test support. */
#ifndef ERROR_MESSAGES_FIXTURE_HPP
#define ERROR_MESSAGES_FIXTURE_HPP
#include "error.h"

static std::string_view _error_messages_prefix; ///< What to print before each message; empty outside PrintErrorMessagesOf.
static size_t _error_messages_count; ///< The number of messages.

static void PrintErrorMessage(uint8_t level, std::string_view summary, std::string_view detail)
{
	if (_error_messages_prefix.empty()) return;
	++_error_messages_count;
	fmt::print(stderr, "{} {} {} / {}\n", _error_messages_prefix, level, summary, detail);
}

#ifdef WITH_RUST
extern "C" void openttd_test_observe_error_messages(void (*)(uint8_t level, OpenTTDByteSpan summary, OpenTTDByteSpan detail) noexcept) noexcept;
#else
extern "C" void __real__Z16ShowErrorMessageO13EncodedStringS0_12WarningLeveliiS0_6PoolIDIh12CompanyIDTagLh15ELh255EE(EncodedString &&, EncodedString &&, WarningLevel, int, int, EncodedString &&, CompanyID);
extern "C" void __wrap__Z16ShowErrorMessageO13EncodedStringS0_12WarningLeveliiS0_6PoolIDIh12CompanyIDTagLh15ELh255EE(EncodedString &&summary, EncodedString &&detail, WarningLevel level, int x, int y, EncodedString &&extra, CompanyID company)
{
	PrintErrorMessage(level, summary.GetDecodedString(), detail.empty() ? std::string{} : detail.GetDecodedString());
	__real__Z16ShowErrorMessageO13EncodedStringS0_12WarningLeveliiS0_6PoolIDIh12CompanyIDTagLh15ELh255EE(std::move(summary), std::move(detail), level, x, y, std::move(extra), company);
}
#endif

/**
 * Print the error messages that a call shows.
 * @param prefix What to print before the level, the summary and the detail of each message.
 * @param call What to observe.
 * @return The number of messages.
 */
template <typename Tcall>
static size_t PrintErrorMessagesOf(std::string_view prefix, Tcall &&call)
{
#ifdef WITH_RUST
	openttd_test_observe_error_messages([](uint8_t level, OpenTTDByteSpan summary, OpenTTDByteSpan detail) noexcept { PrintErrorMessage(level, RustByteSpanView(summary), RustByteSpanView(detail)); });
#endif
	_error_messages_prefix = prefix;
	_error_messages_count = 0;
	call();
	_error_messages_prefix = {};
	return _error_messages_count;
}
#endif /* ERROR_MESSAGES_FIXTURE_HPP */
