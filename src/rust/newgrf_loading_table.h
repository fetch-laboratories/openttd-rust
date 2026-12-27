/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_loading_table.h The loader's table: the loader leaves Rust's loader calls; only the C++ that fills or calls it includes this header. */
#ifndef RUST_NEWGRF_LOADING_TABLE_H
#define RUST_NEWGRF_LOADING_TABLE_H
#include "newgrf_loading_ffi.h"
#include "../gfx_type.h"
struct OpenTTDObjectServices;
struct OpenTTDHouseResolverServices;
struct OpenTTDStationDefinitionServices;
struct OpenTTDEngineLoadingServices;
struct OpenTTDGenericServices;
struct OpenTTDEngineServices;
struct OpenTTDCompanyFinanceServices;
#include "abi-table-newgrf_loading.h"

#endif
