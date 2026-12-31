/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file league_base.h %LeagueTable base class. */

#ifndef LEAGUE_BASE_H
#define LEAGUE_BASE_H

#include "company_type.h"
#include "league_type.h"
#include "rust/objectives_ffi.h"
#include "rust/owned_bytes.h"
#include "rust/pool.hpp"
#include "abi-record-league_base.h"
/* LeagueTable and LeagueTableElement, a custom league table and one of its rows, are defined in Rust (league_base.rs). */

/** The pool with the elements of all league tables: Rust's, read in place. */
inline const RustPoolView<LeagueTableElement, LeagueTableElementID> _league_table_element_pool{openttd_rust_league_table_element_pool()};

#endif /* LEAGUE_BASE_H */
