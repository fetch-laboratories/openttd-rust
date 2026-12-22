/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file goal_base.h %Goal base class. */

#ifndef GOAL_BASE_H
#define GOAL_BASE_H

#include "company_type.h"
#include "goal_type.h"
#include "rust/objectives_ffi.h"
#include "rust/owned_bytes.h"
#include "rust/pool.hpp"
#include "abi-record-goal_base.h"
/* Goal, a goal with its text and progress, is defined in Rust (goal_base.rs). */

/** The pool with all goals: Rust's, read in place. */
inline const RustPoolView<Goal, GoalID> _goal_pool{openttd_rust_goal_pool()};

#endif /* GOAL_BASE_H */
