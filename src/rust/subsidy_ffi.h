/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file subsidy_ffi.h The subsidy pool and entries of Rust, and the leaves they call: these terminate on environmental failures and never run a VM. */
#ifndef RUST_SUBSIDY_FFI_H
#define RUST_SUBSIDY_FFI_H
#ifndef OPENTTD_SUBSIDY_FIXTURE_TYPES
#include "../source_type.h"
#include "../subsidy_type.h"
#include "../cargo_type.h"
#endif
#include "service_defaults.hpp"
#include "town_ffi.h"
struct OpenTTDIndustry;
struct Industry;
struct OpenTTDIndustryServices;
/** The contiguous scalar data of a native stack CargoArray. */
struct OpenTTDSubsidyCargo { uint32_t *data; };
struct OpenTTDSubsidyServices;
extern "C" {
struct RustPoolCore *openttd_rust_subsidy_pool();
}
#endif /* RUST_SUBSIDY_FFI_H */
