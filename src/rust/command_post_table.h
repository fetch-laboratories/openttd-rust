/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file command_post_table.h The tables of the commands' procedures, bound once for the process. */
#ifndef RUST_COMMAND_POST_TABLE_H
#define RUST_COMMAND_POST_TABLE_H
#include "service_defaults.hpp"
struct OpenTTDCommandServices;
struct OpenTTDDepotServices;
struct OpenTTDNetworkCommandServices;
struct OpenTTDSessionServices;
struct OpenTTDSignServices;
struct OpenTTDVehicleCloneServices;
#include "abi-table-command_post.h"
const OpenTTDCommandPostServices &GetRustCommandPostServices() noexcept;
/** `&GetRustCommandServices()`, as the table's getter. */
const OpenTTDCommandServices *RustCommandServices() noexcept;
extern "C" void openttd_rust_command_post_bind(const OpenTTDCommandPostServices *services);
#endif /* RUST_COMMAND_POST_TABLE_H */
