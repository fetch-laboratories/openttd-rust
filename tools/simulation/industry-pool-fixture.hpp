/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file industry-pool-fixture.hpp Industries under one name in both games: the original's pool items, or the candidate's Rust records. */
#ifndef INDUSTRY_POOL_FIXTURE_HPP
#define INDUSTRY_POOL_FIXTURE_HPP

#include "industry.h"

#ifdef WITH_RUST
extern "C" {
Industry *openttd_test_industry_new_at(uint16_t index, uint32_t tile);
void openttd_test_industry_default(Industry *industry);
void openttd_test_industry_drop(Industry *industry);
void openttd_test_industry_add_produced(Industry *industry, uint8_t cargo);
}
/** The pool of industries. */
inline const auto &Industries() { return _industry_pool; }
/** `new Industry()`, in the lowest free slot as the pool's own allocation. */
inline Industry *FixtureNewIndustry()
{
	uint16_t index = 0;
	while (_industry_pool.IsValidID(index)) ++index;
	return openttd_test_industry_new_at(index, INVALID_TILE.base());
}
/** `delete i`. */
inline void FixtureDeleteIndustry(Industry *i) { openttd_rust_industry_delete(i); }
/** `Industry::industries[type].insert(id)`. */
inline void FixtureRegisterIndustry(IndustryType type, IndustryID id) { openttd_rust_industry_registry_insert(_industry_builder.owner.get(), type, id.base()); }
/** `Industry::industries[type].erase(id)`. */
inline void FixtureUnregisterIndustry(IndustryType type, IndustryID id) { openttd_rust_industry_registry_erase(_industry_builder.owner.get(), type, id.base()); }
/** Add a produced slot of @a cargo with nothing else set. */
inline void FixtureAddProduced(Industry *i, CargoType cargo) { openttd_test_industry_add_produced(i, cargo); }
/** `i->stations_near`. */
inline RustStationList<Station> FixtureStationsNear(const Industry *i) { return RustStationList<Station>(&i->stations_near); }
/** An industry outside the pool. */
struct FixtureIndustry : Industry {
	FixtureIndustry() { openttd_test_industry_default(this); }
	~FixtureIndustry() { openttd_test_industry_drop(this); }
	FixtureIndustry(const FixtureIndustry &) = delete;
	FixtureIndustry &operator=(const FixtureIndustry &) = delete;
};
#else
struct FixtureIndustryPool {
	static auto Iterate() { return Industry::Iterate(); }
	static Industry *Get(size_t index) { return Industry::Get(index); }
	static bool IsValidID(size_t index) { return Industry::IsValidID(index); }
	static size_t GetNumItems() { return Industry::GetNumItems(); }
};
inline FixtureIndustryPool Industries() { return {}; }
inline Industry *FixtureNewIndustry()
{
	if (!Industry::CanAllocateItem()) std::abort();
	return new Industry();
}
inline void FixtureDeleteIndustry(Industry *i) { delete i; }
inline void FixtureRegisterIndustry(IndustryType type, IndustryID id) { Industry::industries[type].insert(id); }
inline void FixtureUnregisterIndustry(IndustryType type, IndustryID id) { Industry::industries[type].erase(id); }
inline void FixtureAddProduced(Industry *i, CargoType cargo) { i->produced.emplace_back().cargo = cargo; }
inline const auto &FixtureStationsNear(const Industry *i) { return i->stations_near; }
using FixtureIndustry = Industry;
inline Industry *GetIndustryByTile(TileIndex tile) { return Industry::GetByTile(tile); }
inline uint16_t GetIndustryTypeCount(IndustryType type) { return Industry::GetIndustryTypeCount(type); }
#endif

#endif /* INDUSTRY_POOL_FIXTURE_HPP */
