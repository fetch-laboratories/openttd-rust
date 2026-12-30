/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file error-messages-fixture.hpp The error messages of a call, in both games. */
#ifndef ERROR_MESSAGES_FIXTURE_HPP
#define ERROR_MESSAGES_FIXTURE_HPP
#include "console_func.h"
#include <cstdio>
#include <fstream>
#include <string>

/**
 * Print the error messages that a call shows, commands' excepted. ShowErrorMessage prints each to the console, whose command `script` copies its lines to a file.
 * @param prefix What to print before each message.
 * @param call What to observe.
 * @return The number of messages.
 */
template <typename Tcall>
static size_t PrintErrorMessagesOf(std::string_view prefix, Tcall &&call)
{
	const std::string path = std::string(std::getenv("HOME")) + "/error-messages.txt";
	std::remove(path.c_str());
	IConsoleCmdExec("script \"" + path + "\"");
	call();
	IConsoleCmdExec("script");
	size_t count = 0;
	std::ifstream file(path);
	for (std::string line; std::getline(file, line); ) {
		if (line.starts_with("Console log output ")) continue;
		fmt::print(stderr, "{} {}\n", prefix, line);
		++count;
	}
	return count;
}
#endif /* ERROR_MESSAGES_FIXTURE_HPP */
