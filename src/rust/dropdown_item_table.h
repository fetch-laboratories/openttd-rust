/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file dropdown_item_table.h The table C++ fills for the items of drop-down lists that C++ windows build (`dropdown_type.rs`); only dropdown.cpp includes this header. */
#ifndef RUST_DROPDOWN_ITEM_TABLE_H
#define RUST_DROPDOWN_ITEM_TABLE_H
#include "../core/geometry_type.hpp"
struct OpenTTDDropDownListItem;
#include "abi-table-dropdown_item.h"
extern "C" void openttd_rust_drop_down_item_bind(const OpenTTDDropDownItemServices *services);
#endif /* RUST_DROPDOWN_ITEM_TABLE_H */
