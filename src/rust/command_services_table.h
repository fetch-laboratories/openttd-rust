/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file command_services_table.h The table of the ordinary direct commands that C++ fills for Rust (`services.rs`); only the C++ that fills or calls it includes this header. */
#ifndef RUST_COMMAND_SERVICES_TABLE_H
#define RUST_COMMAND_SERVICES_TABLE_H
#include "command_services_ffi.h"
#include "service_defaults.hpp"
struct OpenTTDCompanyFinanceServices;
struct OpenTTDCompanyServices;
struct OpenTTDLandscapeCommandServices;
struct OpenTTDSharedServices;
#include "abi-table-command_services.h"
#endif /* RUST_COMMAND_SERVICES_TABLE_H */
