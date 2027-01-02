/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The house specs a fixture reads in both roles. The original's are a C++
 * std::vector<HouseSpec> behind HouseSpec::Get; the candidate's are a Rust
 * vector (house.rs) behind house.h's inline GetHouseSpec accessor.
 */
#ifndef HOUSE_SPEC_FIXTURE_HPP
#define HOUSE_SPEC_FIXTURE_HPP
#include "house.h"
#ifndef WITH_RUST
inline HouseSpec *GetHouseSpec(size_t house_id) { return HouseSpec::Get(house_id); }
#endif
#endif /* HOUSE_SPEC_FIXTURE_HPP */
