/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file signal_ffi.h Rail signal-block owner boundary (ABI 820-859). */
#ifndef RUST_SIGNAL_FFI_H
#define RUST_SIGNAL_FFI_H
#include "service_defaults.hpp"
#include "services_ffi.h"

/* Signal work sets have process lifetime. The game-state mutex serializes all
 * entries, including calls from main and game threads. Each native service is
 * synchronous and noexcept. Rust releases every state borrow before a callback;
 * map, occupancy and dirtying cannot unwind ordinary-play exceptions. */
struct OpenTTDSignalServices {
	bool assertions;
};

struct OpenTTDSignalContext {
	const OpenTTDSharedServices *shared;
	const OpenTTDSignalServices *native;
};
OpenTTDSignalContext GetRustSignalContext() noexcept;
const OpenTTDSignalServices &GetRustSignalServices() noexcept;

extern "C" {
void openttd_rust_signal_flush(const OpenTTDSharedServices *, const OpenTTDSignalServices *);
}
#endif /* RUST_SIGNAL_FFI_H */
