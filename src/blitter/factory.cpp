/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file factory.cpp The registry of all blitters, which is in Rust. */

#include "../stdafx.h"
#include "factory.hpp"
#include <array>
#include <atomic>
#include <mutex>
#include <optional>

#include "../safeguards.h"

/** Return the C++ wrapper for a Rust blitter kind, constructing it lazily and thread-safely on first use. */
static Blitter *GetBlitter(OpenTTDBlitterKind kind)
{
	if (kind == OpenTTDBlitterKind::Invalid) return nullptr;

	static constexpr size_t BLITTER_COUNT = to_underlying(OpenTTDBlitterKind::Count);
	static std::array<std::atomic<Blitter *>, BLITTER_COUNT> cache{};
	static std::array<std::optional<Blitter>, BLITTER_COUNT> storage{};
	static std::mutex mutex;

	const size_t index = to_underlying(kind);
	if (Blitter *b = cache[index].load(std::memory_order_acquire); b != nullptr) return b;

	std::lock_guard<std::mutex> lock(mutex);
	if (!storage[index].has_value()) {
		storage[index].emplace(kind);
		cache[index].store(&*storage[index], std::memory_order_release);
	}
	return &*storage[index];
}

/* static */ Blitter *BlitterFactory::GetCurrentBlitter()
{
	return GetBlitter(openttd_rust_blitter_current());
}
