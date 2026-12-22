/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
/** @file engine-pool.hpp Engine and station pool descriptors over a native probe's own records. */
#ifndef ENGINE_POOL_HPP
#define ENGINE_POOL_HPP
#include "rust/engine_lifecycle.hpp"
#include "rust/pool_ffi.h"
#include "rust/station_service_ffi.h"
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

/** The station pool of a native probe's one station, at its ID, as the shared table's pool member reads it. */
struct FixtureStationPool {
	RustPoolSlot slots[64]{};
	RustPoolDescriptor pool{};
	const RustPoolDescriptor *address = &this->pool;

	FixtureStationPool()
	{
		this->pool.slots = {this->slots, 64, 0};
		this->pool.max_size = 64000;
	}
	FixtureStationPool(const FixtureStationPool &) = delete;
	FixtureStationPool &operator=(const FixtureStationPool &) = delete;

	/** Place record at id, or empty the slot for a null one. */
	void Put(uint16_t id, OpenTTDBaseStation *record)
	{
		if (id >= 64) std::abort();
		if (this->pool.first_unused <= id) this->pool.first_unused = id + 1;
		this->slots[id] = {record, record};
	}
};
#endif /* ENGINE_POOL_HPP */
