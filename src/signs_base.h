/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file signs_base.h Base class for signs. */

#ifndef SIGNS_BASE_H
#define SIGNS_BASE_H

#include "signs_type.h"
#include "viewport_type.h"
#include "company_type.h"
#include "rust/owned_bytes.h"
#include "rust/pool.hpp"
#include "rust/signs_ffi.h"
#include "abi-record-signs_base.h"
/* Sign, a sign on the map, is defined in Rust (signs_base.rs). */

/** The pool with all signs: Rust's, read in place. */
inline const RustPoolView<Sign, SignID> _sign_pool{openttd_rust_sign_pool()};

/* For the old savegame loader and the intro game. */
inline Sign *NewSign(SignID index) { return openttd_rust_sign_new(index.base()); }
void DeleteSign(Sign *si);

#endif /* SIGNS_BASE_H */
