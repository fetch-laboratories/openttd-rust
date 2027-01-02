/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file industry-pool-fixture.hpp Industries, subsidies and towns under one name in both games: the original's pool items, or the candidate's Rust records. */
#ifndef INDUSTRY_POOL_FIXTURE_HPP
#define INDUSTRY_POOL_FIXTURE_HPP

#include "industry.h"
#include "subsidy_base.h"
#include "town.h"

#ifdef WITH_RUST
#include "rust/services_ffi.h"
extern "C" {
Industry *openttd_test_industry_new(uint32_t tile);
void openttd_test_industry_default(Industry *industry);
void openttd_test_industry_drop(Industry *industry);
void openttd_test_industry_register(uint8_t type, uint16_t id);
void openttd_test_industry_unregister(uint8_t type, uint16_t id);
}
/** The pool of industries. */
inline const auto &Industries() { return _industry_pool; }
/** `new Industry()`. */
inline Industry *FixtureNewIndustry() { return openttd_test_industry_new(INVALID_TILE.base()); }
/** `delete i`. */
inline void FixtureDeleteIndustry(Industry *i) { openttd_rust_industry_delete(i); }
/** `Industry::industries[type].insert(id)`. */
inline void FixtureRegisterIndustry(IndustryType type, IndustryID id) { openttd_test_industry_register(type, id.base()); }
/** `Industry::industries[type].erase(id)`. */
inline void FixtureUnregisterIndustry(IndustryType type, IndustryID id) { openttd_test_industry_unregister(type, id.base()); }
/** `i->stations_near`. */
inline RustStationList<Station> FixtureStationsNear(const Industry *i) { return RustStationList<Station>(&i->stations_near); }
/** The pool of subsidies. */
inline const auto &Subsidies() { return _subsidy_pool; }
/** The pool of towns. */
inline const auto &Towns() { return _town_pool; }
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
inline const auto &FixtureStationsNear(const Industry *i) { return i->stations_near; }
using FixtureIndustry = Industry;
struct FixtureSubsidyPool {
	static auto Iterate() { return Subsidy::Iterate(); }
	static Subsidy *Get(size_t index) { return Subsidy::Get(index); }
	static bool IsValidID(size_t index) { return Subsidy::IsValidID(index); }
	static size_t GetNumItems() { return Subsidy::GetNumItems(); }
};
inline FixtureSubsidyPool Subsidies() { return {}; }
inline bool IsAwarded(const Subsidy *s) { return s->IsAwarded(); }
inline Industry *GetIndustryByTile(TileIndex tile) { return Industry::GetByTile(tile); }
inline uint16_t GetIndustryTypeCount(IndustryType type) { return Industry::GetIndustryTypeCount(type); }
struct FixtureTownPool {
	static auto Iterate() { return Town::Iterate(); }
	static Town *Get(size_t index) { return Town::Get(index); }
	static Town *GetIfValid(size_t index) { return Town::GetIfValid(index); }
	static bool IsValidID(size_t index) { return Town::IsValidID(index); }
	static size_t GetNumItems() { return Town::GetNumItems(); }
};
inline FixtureTownPool Towns() { return {}; }
inline uint16_t MaxTownNoise(const Town *t) { return t->MaxTownNoise(); }
#endif

#endif /* INDUSTRY_POOL_FIXTURE_HPP */
