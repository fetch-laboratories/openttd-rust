/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cheat_type.h Types related to cheating. */

#ifndef CHEAT_TYPE_H
#define CHEAT_TYPE_H

#include "abi-record-cheat.h"

/* Cheat and Cheats are defined in Rust (cheat_type.rs); _cheats lives there (cheat.rs). */
extern "C" Cheats *openttd_rust_cheats();
/** All the cheats. */
inline Cheats &GetRustCheats() noexcept { return *openttd_rust_cheats(); }
#define _cheats (GetRustCheats())

#endif /* CHEAT_TYPE_H */
