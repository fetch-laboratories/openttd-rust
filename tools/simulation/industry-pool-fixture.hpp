/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file industry-pool-fixture.hpp Industries, subsidies and towns under one name in both games: the original's pool items, or the candidate's Rust records. */
#ifndef INDUSTRY_POOL_FIXTURE_HPP
#define INDUSTRY_POOL_FIXTURE_HPP

#include "industry.h"
#include "subsidy_base.h"
#include "town.h"

#ifdef WITH_RUST
#include "rust/services_ffi.h"
#include "rust/town_founding_ffi.h"
#include "rust/town_command_ffi.h"
extern "C" {
Industry *openttd_test_industry_new(const OpenTTDSharedServices *shared, uint32_t tile);
void openttd_test_industry_default(Industry *industry);
void openttd_test_industry_drop(Industry *industry);
void openttd_test_industry_add_produced(Industry *industry, uint8_t cargo);
void openttd_test_industry_register(uint8_t type, uint16_t id);
void openttd_test_industry_unregister(uint8_t type, uint16_t id);
uint32_t *openttd_test_industry_daily_counter();
Subsidy *openttd_test_subsidy_new(const OpenTTDSharedServices *shared, uint8_t cargo_type, Source src, Source dst, uint16_t remaining);
Town *openttd_test_town_new(const OpenTTDSharedServices *shared, uint32_t tile);
TownSuppliedCargo *openttd_test_town_supplied_entry(Town *town, uint8_t cargo);
}
/** The pool of industries. */
inline const auto &Industries() { return _industry_pool; }
/** `new Industry()`. */
inline Industry *FixtureNewIndustry() { return openttd_test_industry_new(&GetRustSharedServices(), INVALID_TILE.base()); }
/** `delete i`. */
inline void FixtureDeleteIndustry(Industry *i) { openttd_rust_industry_delete(i); }
/** `Industry::industries[type].insert(id)`. */
inline void FixtureRegisterIndustry(IndustryType type, IndustryID id) { openttd_test_industry_register(type, id.base()); }
/** `Industry::industries[type].erase(id)`. */
inline void FixtureUnregisterIndustry(IndustryType type, IndustryID id) { openttd_test_industry_unregister(type, id.base()); }
/** Add a produced slot of @a cargo with nothing else set. */
inline void FixtureAddProduced(Industry *i, CargoType cargo) { openttd_test_industry_add_produced(i, cargo); }
/** `i->stations_near`. */
inline RustStationList<Station> FixtureStationsNear(const Industry *i) { return RustStationList<Station>(&i->stations_near); }
/** The pool of subsidies. */
inline const auto &Subsidies() { return _subsidy_pool; }
/** `Subsidy::CanAllocateItem()`. */
inline bool FixtureCanAllocateSubsidy() { return openttd_rust_pool_can_allocate(openttd_rust_subsidy_pool(), 1) != 0; }
/** `new Subsidy(cargo_type, src, dst, remaining)`. */
inline Subsidy *FixtureNewSubsidy(CargoType cargo_type, Source src, Source dst, uint16_t remaining) { return openttd_test_subsidy_new(&GetRustSharedServices(), cargo_type, src, dst, remaining); }
/** `delete s`. */
inline void FixtureDeleteSubsidy(Subsidy *s) { openttd_rust_subsidy_delete(s); }
/** The pool of towns. */
inline const auto &Towns() { return _town_pool; }
/** `new Town(tile)`. */
inline Town *FixtureNewTown(TileIndex tile = INVALID_TILE) { return openttd_test_town_new(&GetRustSharedServices(), tile.base()); }
/** `delete t`. */
inline void FixtureDeleteTown(Town *t) { openttd_rust_town_delete(t, &GetRustTownCommandServices()); }
/** `t->GetOrCreateCargoSupplied(cargo)`. */
inline TownSuppliedCargo &FixtureSupplied(Town *t, CargoType cargo) { return *openttd_test_town_supplied_entry(t, cargo); }
/** `t->stations_near`. */
inline RustStationList<Station> FixtureStationsNear(const Town *t) { return RustStationList<Station>(&t->stations_near); }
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
struct FixtureSubsidyPool {
	static auto Iterate() { return Subsidy::Iterate(); }
	static Subsidy *Get(size_t index) { return Subsidy::Get(index); }
	static bool IsValidID(size_t index) { return Subsidy::IsValidID(index); }
	static size_t GetNumItems() { return Subsidy::GetNumItems(); }
};
inline FixtureSubsidyPool Subsidies() { return {}; }
inline bool FixtureCanAllocateSubsidy() { return Subsidy::CanAllocateItem(); }
inline Subsidy *FixtureNewSubsidy(CargoType cargo_type, Source src, Source dst, uint16_t remaining) { return new Subsidy(cargo_type, src, dst, remaining); }
inline void FixtureDeleteSubsidy(Subsidy *s) { delete s; }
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
inline Town *FixtureNewTown(TileIndex tile = INVALID_TILE)
{
	if (!Town::CanAllocateItem()) std::abort();
	return new Town(tile);
}
inline void FixtureDeleteTown(Town *t) { delete t; }
inline auto &FixtureSupplied(Town *t, CargoType cargo) { return t->GetOrCreateCargoSupplied(cargo); }
inline const auto &FixtureStationsNear(const Town *t) { return t->stations_near; }
inline Town *GetTownByTile(TileIndex tile) { return Town::GetByTile(tile); }
inline std::string_view GetTownCachedName(const Town *t) { return t->GetCachedName(); }
inline uint16_t MaxTownNoise(const Town *t) { return t->MaxTownNoise(); }
inline void UpdateTownVirtCoord(Town *t) { t->UpdateVirtCoord(); }
#endif

#endif /* INDUSTRY_POOL_FIXTURE_HPP */
