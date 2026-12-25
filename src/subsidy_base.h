/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file subsidy_base.h %Subsidy base class. */

#ifndef SUBSIDY_BASE_H
#define SUBSIDY_BASE_H

#include "cargo_type.h"
#include "company_type.h"
#include "source_type.h"
#include "subsidy_type.h"
#include "rust/pool.hpp"
#include "rust/subsidy_ffi.h"
#include "abi-record-subsidy_base.h"
/* Subsidy, a subsidy offered or awarded, is defined in Rust (subsidy_base.rs). */

/** The pool with all subsidies: Rust's, read in place. */
inline const RustPoolView<Subsidy, SubsidyID> _subsidy_pool{openttd_rust_subsidy_pool()};

/**
 * Tests whether this subsidy has been awarded to someone
 * @param s The subsidy.
 * @return is this subsidy awarded?
 */
inline bool IsAwarded(const Subsidy *s) { return s->awarded != CompanyID::Invalid(); }

#endif /* SUBSIDY_BASE_H */
