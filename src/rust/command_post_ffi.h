/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file command_post_ffi.h The tables of the commands Rust posts. */
#ifndef RUST_COMMAND_POST_FFI_H
#define RUST_COMMAND_POST_FFI_H
#include "command_services_ffi.h"
#include "network_command_ffi.h"
struct OpenTTDSessionServices;
struct OpenTTDCommandPostServices {
	const OpenTTDCommandServices &(*command)() noexcept OPENTTD_SERVICE_DEFAULT(command);
	const OpenTTDNetworkCommandServices &(*network)() noexcept OPENTTD_SERVICE_DEFAULT(network);
	const OpenTTDSessionServices &(*session)() noexcept OPENTTD_SERVICE_DEFAULT(session);
};
const OpenTTDCommandPostServices &GetRustCommandPostServices() noexcept;
#endif
