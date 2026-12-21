/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The airport and airport tile specs a fixture reads and edits, in both roles. The original's
 * are C++ records with std containers behind AirportSpec::Get, GetWithoutOverride and the
 * member functions; the candidate's are Rust records (newgrf_airport.rs) in Rust statics behind
 * newgrf_airport.h's and newgrf_airporttiles.h's inline accessors, whose vectors Rust allocates
 * and frees. Both roles get those accessors' names, FixtureAirportSpecAt and
 * FixtureAirportTileSpecAt for the writable slot, and FixtureSavedSpec, a deep copy of a spec
 * that a console writes back after its edits. Field reads and writes stay in place.
 */
#ifndef AIRPORT_SPEC_FIXTURE_HPP
#define AIRPORT_SPEC_FIXTURE_HPP
#include "newgrf_airport.h"
#include "newgrf_airporttiles.h"
#ifdef WITH_RUST
extern "C" {
void openttd_test_airport_spec_copy(AirportSpec *, const AirportSpec *);
void openttd_test_airport_spec_drop(AirportSpec *);
void openttd_test_airport_tile_spec_copy(AirportTileSpec *, const AirportTileSpec *);
void openttd_test_airport_tile_spec_drop(AirportTileSpec *);
}
/** `AirportSpec::GetWithoutOverride(type)`: the slot of `type`, writable. */
inline AirportSpec *FixtureAirportSpecAt(uint8_t type) { return &_airport_specs[type]; }
/** `const_cast<AirportTileSpec *>(AirportTileSpec::Get(gfx))`: the slot of `gfx`, writable. */
inline AirportTileSpec *FixtureAirportTileSpecAt(StationGfx gfx) { return &_airport_tile_specs[gfx]; }
inline void FixtureCopySpec(AirportSpec &target, const AirportSpec &source) { openttd_test_airport_spec_copy(&target, &source); }
inline void FixtureDropSpec(AirportSpec &spec) { openttd_test_airport_spec_drop(&spec); }
inline void FixtureCopySpec(AirportTileSpec &target, const AirportTileSpec &source) { openttd_test_airport_tile_spec_copy(&target, &source); }
inline void FixtureDropSpec(AirportTileSpec &spec) { openttd_test_airport_tile_spec_drop(&spec); }
/** `Spec saved = spec; ... spec = std::move(saved)`: a deep copy, which a byte copy of a Rust record is not. */
template <typename Spec>
struct FixtureSavedSpec {
	Spec copy{};
	explicit FixtureSavedSpec(const Spec &spec) { FixtureCopySpec(this->copy, spec); }
	~FixtureSavedSpec() { FixtureDropSpec(this->copy); }
	FixtureSavedSpec(const FixtureSavedSpec &) = delete;
	FixtureSavedSpec &operator=(const FixtureSavedSpec &) = delete;
	const Spec &operator*() const { return this->copy; }
	const Spec *operator->() const { return &this->copy; }
	void RestoreTo(Spec &spec) { FixtureCopySpec(spec, this->copy); }
};
#else
inline const AirportSpec *GetAirportSpec(uint8_t type) { return AirportSpec::Get(type); }
inline bool IsAirportSpecAvailable(const AirportSpec *spec) { return spec->IsAvailable(); }
inline bool IsAirportSpecWithinMapBounds(const AirportSpec *spec, uint8_t table, TileIndex tile) { return spec->IsWithinMapBounds(table, tile); }
inline uint8_t GetAirportSpecIndex(const AirportSpec *spec) { return spec->GetIndex(); }
inline const AirportTileSpec *GetAirportTileSpec(StationGfx gfx) { return AirportTileSpec::Get(gfx); }
inline const AirportTileSpec *GetAirportTileSpecByTile(TileIndex tile) { return AirportTileSpec::GetByTile(tile); }
inline AirportSpec *FixtureAirportSpecAt(uint8_t type) { return AirportSpec::GetWithoutOverride(type); }
inline AirportTileSpec *FixtureAirportTileSpecAt(StationGfx gfx) { return const_cast<AirportTileSpec *>(AirportTileSpec::Get(gfx)); }
template <typename Spec>
struct FixtureSavedSpec {
	Spec copy;
	explicit FixtureSavedSpec(const Spec &spec) : copy(spec) {}
	const Spec &operator*() const { return this->copy; }
	const Spec *operator->() const { return &this->copy; }
	void RestoreTo(Spec &spec) { spec = std::move(this->copy); }
};
#endif
#endif /* AIRPORT_SPEC_FIXTURE_HPP */
