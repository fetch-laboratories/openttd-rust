/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file afterload_table.h The table of AfterLoadGame and ReloadNewGRFData that C++ fills for Rust; only afterload.cpp includes this header. */
#ifndef RUST_AFTERLOAD_TABLE_H
#define RUST_AFTERLOAD_TABLE_H
#include "service_defaults.hpp"
#include "../newgrf_config.h"
#include "../saveload/saveload.h"
#include "../settings_type.h"
struct OpenTTDDateAddresses;
struct OpenTTDRoadCommandServices;
struct OpenTTDSessionServices;
struct OpenTTDVehicleServices;
#include "abi-table-afterload.h"
#endif /* RUST_AFTERLOAD_TABLE_H */
