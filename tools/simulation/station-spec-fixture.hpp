/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * Station and road-stop spec sprite-group lookup in both roles. The original's are
 * C++ records with std containers; the candidate's are Rust records (newgrf_station.rs,
 * newgrf_roadstop.rs) whose sprite-group bindings are sorted RustVectors.
 */
#ifndef STATION_SPEC_FIXTURE_HPP
#define STATION_SPEC_FIXTURE_HPP
#include "newgrf_station.h"
#include "newgrf_roadstop.h"
#include <algorithm>
#include "sprite-group-fixture.hpp"
#ifdef WITH_RUST
/** `spec.grf_prop.GetSpriteGroup(cargo)`: the group of `cargo` in the sorted vector, or null. */
template <typename Spec> inline const SpriteGroup *FixtureGetSpriteGroup(const Spec &spec, CargoType cargo)
{
	auto it = std::ranges::lower_bound(spec.grf_prop.spritegroups, cargo, std::less{}, &OpenTTDEngineCargoBinding::cargo);
	if (it == std::end(spec.grf_prop.spritegroups) || it->cargo != cargo) return nullptr;
	return it->group;
}
#else
template <typename Spec> inline const SpriteGroup *FixtureGetSpriteGroup(const Spec &spec, CargoType cargo) { return spec.grf_prop.GetSpriteGroup(cargo); }
#endif
#endif /* STATION_SPEC_FIXTURE_HPP */
