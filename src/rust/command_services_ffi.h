/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file command_services_ffi.h Direct ordinary command leaves with native result storage. */
#ifndef RUST_COMMAND_SERVICES_FFI_H
#define RUST_COMMAND_SERVICES_FFI_H
#include "service_defaults.hpp"
#include "command_cost_ffi.h"
#include "byte_span_ffi.h"
#include "abi-record-command.h"
struct OpenTTDCompanyFinanceServices;
struct OpenTTDCompanyServices;
struct OpenTTDLandscapeCommandServices;
struct OpenTTDRailMapServices;
struct OpenTTDSharedServices;
struct OpenTTDSignalServices;
struct OpenTTDCommandServices {
	uint16_t (*command_flags)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(command_flags);
	OpenTTDByteSpan (*command_name)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(command_name);
	uint8_t (*command_type)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(command_type);
	bool (*command_valid)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(command_valid);
	const OpenTTDCompanyServices *(*company)() noexcept OPENTTD_SERVICE_DEFAULT(company);
	const OpenTTDCommandCostServices *cost;
	void (*error_message)(OpenTTDByteSpan, int32_t, int32_t, const OpenTTDCommandCost *) noexcept OPENTTD_SERVICE_DEFAULT(error_message);
	void (*estimate)(int64_t, int32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(estimate);
	const OpenTTDCompanyFinanceServices *finance;
	void (*infrastructure_dirty)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(infrastructure_dirty);
	const OpenTTDLandscapeCommandServices *(*landscape_commands)() noexcept OPENTTD_SERVICE_DEFAULT(landscape_commands);
	const OpenTTDRailMapServices *rail_map;
	const OpenTTDSharedServices *shared;
	bool (*shift_pressed)() noexcept OPENTTD_SERVICE_DEFAULT(shift_pressed);
	const OpenTTDSignalServices *signals;
};
const OpenTTDCommandServices &GetRustCommandServices() noexcept;
/* Predicates return 0 or 1 as uint8_t; see command.rs. */
extern "C" {
uint8_t openttd_rust_command_enter();
void openttd_rust_command_leave();
uint8_t openttd_rust_command_tile_rejected(const OpenTTDCommandServices *, uint32_t, bool);
uint8_t openttd_rust_command_do_test(const OpenTTDCommandServices *, bool, uint16_t);
uint8_t openttd_rust_command_do_tested(const OpenTTDCommandServices *, OpenTTDCommandCost *, uint16_t, bool);
void openttd_rust_command_do_executed(const OpenTTDCommandServices *, OpenTTDCommandCost *, uint16_t, bool);
uint8_t openttd_rust_command_prepare(const OpenTTDCommandServices *, OpenTTDCommandExecution *);
OpenTTDCommandValidation openttd_rust_command_tested(const OpenTTDCommandServices *, const OpenTTDCommandExecution *, OpenTTDCommandCost *, bool, bool);
void openttd_rust_command_restore(const OpenTTDCommandServices *, OpenTTDCommandExecution *);
void openttd_rust_command_finish(const OpenTTDCommandServices *, OpenTTDCommandExecution *, const OpenTTDCommandCost *, OpenTTDCommandCost *, int64_t);
OpenTTDCommandAdmission openttd_rust_command_admit(const OpenTTDCommandServices *, uint8_t, uint16_t, uint32_t, uint32_t, bool);
void openttd_rust_command_posted(const OpenTTDCommandServices *, const OpenTTDCommandCost *, uint32_t, bool, bool, uint32_t, bool);
void openttd_rust_command_log_execution(const OpenTTDCommandServices *, uint8_t, uint32_t, OpenTTDByteSpan, bool);
}
#endif /* RUST_COMMAND_SERVICES_FFI_H */
