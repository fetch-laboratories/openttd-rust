/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file pbs_ffi.h Synchronous PBS owner; native map storage remains canonical. */
#ifndef OPENTTD_RUST_PBS_FFI_H
#define OPENTTD_RUST_PBS_FFI_H
#include "services_ffi.h"
#include "train_ffi.h"
struct OpenTTDPbsServices {
	const OpenTTDSharedServices *shared;
	const OpenTTDTrainServices *train;
	bool (*show_reservation)() noexcept OPENTTD_SERVICE_DEFAULT(show_reservation);
	bool assertions;
	bool (*rail90)(uint8_t, uint8_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(rail90);
};
const OpenTTDPbsServices &GetPbsServices() noexcept;
extern "C" {
uint8_t openttd_rust_pbs_reserved(const OpenTTDPbsServices *, uint32_t);
}
#endif
