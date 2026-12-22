/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
/** @file engine-pool.hpp An engine pool descriptor over a native probe's own engine records. */
#ifndef ENGINE_POOL_HPP
#define ENGINE_POOL_HPP
#include "rust/engine_lifecycle.hpp"
#include "rust/pool_ffi.h"
#include <cstdlib>

/** At most ten engines, each at its ID, as the capability and vehicle tables' pool members read them. */
struct FixtureEnginePool {
	RustPoolSlot slots[10]{};
	RustPoolDescriptor pool{};
	const RustPoolDescriptor *address = &this->pool;

	FixtureEnginePool()
	{
		this->pool.slots = {this->slots, 10, 0};
		this->pool.max_size = EngineID::End().base();
	}
	FixtureEnginePool(const FixtureEnginePool &) = delete;
	FixtureEnginePool &operator=(const FixtureEnginePool &) = delete;

	/** Place record at id, or empty the slot for a null one. */
	void Put(uint16_t id, OpenTTDEngine *record)
	{
		if (id >= 10) std::abort();
		if (record != nullptr) {
			record->index = EngineID(id);
			if (this->pool.first_unused <= id) this->pool.first_unused = id + 1;
		}
		this->slots[id] = {record, record};
	}
};
#endif /* ENGINE_POOL_HPP */
