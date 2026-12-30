/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file error-messages-fixture.hpp The error messages of a call, in both games. Its adapter wraps ERROR_MESSAGES of console_adapter.py. */
#ifndef ERROR_MESSAGES_FIXTURE_HPP
#define ERROR_MESSAGES_FIXTURE_HPP
#include "network/network_admin.h"
#include "core/backup_type.hpp"

static std::string_view _error_messages_prefix; ///< What to print before each message.
static size_t _error_messages_count; ///< The number of messages.

/* ShowErrorMessage prints each message to the console, in the colour of its level. */
extern "C" void __wrap__Z26NetworkServerSendAdminRcon6PoolIDIh10AdminIDTagLh16ELh255EE10TextColourSt17basic_string_viewIcSt11char_traitsIcEE(AdminID, TextColour colour, std::string_view message)
{
	++_error_messages_count;
	fmt::print(stderr, "{} {} {}\n", _error_messages_prefix, to_underlying(colour), message);
}

/**
 * Print the error messages that a call shows, commands' excepted, which the console does not get.
 * @param prefix What to print before the colour and the text of each message.
 * @param call What to observe.
 * @return The number of messages.
 */
template <typename Tcall>
static size_t PrintErrorMessagesOf(std::string_view prefix, Tcall &&call)
{
	_error_messages_prefix = prefix;
	_error_messages_count = 0;
	AutoRestoreBackup<AdminID> redirect(_redirect_console_to_admin, AdminID{0});
	call();
	return _error_messages_count;
}
#endif /* ERROR_MESSAGES_FIXTURE_HPP */
