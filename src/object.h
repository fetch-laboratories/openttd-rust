/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file object.h Functions related to objects. */

#ifndef OBJECT_H
#define OBJECT_H

#include "tile_type.h"
#include "company_type.h"
#include "object_type.h"
#include "rust/call_ffi.h"

void UpdateCompanyHQ(TileIndex tile, uint score);
void UpdateObjectColours(const Company *c);

void BuildObject(ObjectType type, TileIndex tile, CompanyID owner = OWNER_NONE, struct Town *town = nullptr, uint8_t view = 0);

/** The window that places objects is Rust (openttd-gui, object_gui.rs). */
extern "C" void OPENTTD_RUST_CALL openttd_rust_show_build_object_picker();
/** Show our object picker. */
inline void ShowBuildObjectPicker() { openttd_rust_show_build_object_picker(); }

#endif /* OBJECT_H */
