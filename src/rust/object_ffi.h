/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file object_ffi.h The object service table and object pool handle. */
#ifndef RUST_OBJECT_FFI_H
#define RUST_OBJECT_FFI_H
#include "services_ffi.h"
#include "command_services_ffi.h"
#include "company_ffi.h"
#include "town_ffi.h"
struct RustPoolCore;
struct OpenTTDObjectServices {
	const OpenTTDCommandServices *command;
	const OpenTTDCompanyServices *company;
	const OpenTTDCommandCostServices *cost;
	const OpenTTDSharedServices *shared;
	const OpenTTDTownLeaves *towns;
};
const OpenTTDObjectServices &GetRustObjectServices() noexcept;
extern "C" {
RustPoolCore *openttd_rust_object_pool();
}
#endif /* RUST_OBJECT_FFI_H */
