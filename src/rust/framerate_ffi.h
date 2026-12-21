/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file framerate_ffi.h Native performance measurements that Rust makes, bound once for the process. */
#ifndef RUST_FRAMERATE_FFI_H
#define RUST_FRAMERATE_FFI_H
#include <cstddef>
#include <cstdint>

/* A native measurer or accumulator is placement-constructed here, on its Rust caller's stack; Rust never interprets the bytes. */
struct alignas(8) OpenTTDPerformanceMeasurer { std::byte storage[16]; };
struct alignas(8) OpenTTDPerformanceAccumulator { std::byte storage[16]; };
#include "abi-table-framerate.h"
const OpenTTDFramerateServices &GetRustFramerateServices() noexcept;
extern "C" const OpenTTDFramerateServices *openttd_rust_framerate_bind(const OpenTTDFramerateServices *services);
#endif /* RUST_FRAMERATE_FFI_H */
