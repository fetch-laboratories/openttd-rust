/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The house specs a fixture reads and edits, in both roles. The original's are a C++
 * std::vector<HouseSpec> behind HouseSpec::Specs(), HouseSpec::Get and Index(); the
 * candidate's are a Rust vector (house.rs) behind house.h's inline accessors, whose records
 * own their badges. Both roles get GetHouseSpec, GetHouseSpecs and GetHouseIndex,
 * HouseSpecAt for a loop that writes, ResizeHouseSpecs and CopyHouseSpec, a deep copy.
 */
#ifndef HOUSE_SPEC_FIXTURE_HPP
#define HOUSE_SPEC_FIXTURE_HPP
#include "house.h"
#ifdef WITH_RUST
extern "C" {
void openttd_test_house_specs_resize(size_t);
void openttd_test_house_spec_copy(HouseSpec *, const HouseSpec *);
}
/** `HouseSpec::Specs()[index]`, writable. */
inline HouseSpec &HouseSpecAt(size_t index) { return GetHouseSpecs()[index]; }
/** `HouseSpec::Specs().resize(count)`. */
inline void ResizeHouseSpecs(size_t count) { openttd_test_house_specs_resize(count); }
/** `*target = *source`. */
inline void CopyHouseSpec(HouseSpec *target, const HouseSpec *source) { openttd_test_house_spec_copy(target, source); }
#else
inline HouseSpec *GetHouseSpec(size_t house_id) { return HouseSpec::Get(house_id); }
inline std::vector<HouseSpec> &GetHouseSpecs() { return HouseSpec::Specs(); }
inline HouseID GetHouseIndex(const HouseSpec *spec) { return spec->Index(); }
inline HouseSpec &HouseSpecAt(size_t index) { return HouseSpec::Specs()[index]; }
inline void ResizeHouseSpecs(size_t count) { HouseSpec::Specs().resize(count); }
inline void CopyHouseSpec(HouseSpec *target, const HouseSpec *source) { *target = *source; }
#endif
#endif /* HOUSE_SPEC_FIXTURE_HPP */
