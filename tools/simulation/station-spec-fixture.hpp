/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The station and road-stop specs a fixture builds and reads, in both roles. The original's are
 * C++ records with std containers; the candidate's are Rust records (newgrf_station.rs,
 * newgrf_roadstop.rs) whose vectors Rust allocates and frees, viewed as RustVector. Both roles
 * get FixtureStationSpec and FixtureRoadStopSpec, a spec with the original's defaults that frees
 * its vectors; the sprite-group operations of grf_prop; and the custom layouts of a station spec
 * by key. Field reads and writes stay in place.
 */
#ifndef STATION_SPEC_FIXTURE_HPP
#define STATION_SPEC_FIXTURE_HPP
#include "newgrf_station.h"
#include "newgrf_roadstop.h"
#include <algorithm>
#include "sprite-group-fixture.hpp"
#include <span>
#ifdef WITH_RUST
#include "rust/station_association_ffi.h"
#include "rust/station_command_ffi.h"
#include "rust/station_service_ffi.h"
extern "C" {
void openttd_test_station_spec_default(StationSpec *);
void openttd_test_station_spec_drop(StationSpec *);
void openttd_test_road_stop_spec_default(RoadStopSpec *);
void openttd_test_road_stop_spec_drop(RoadStopSpec *);
void openttd_test_grf_props_sprite(OpenTTDEngineGRFProps *, CargoType, const SpriteGroup *);
void openttd_test_engine_sprites_clear(RustVector<OpenTTDEngineCargoBinding> *);
}
/** `StationSpec()`, freed with its owner. */
struct FixtureStationSpec : StationSpec {
	FixtureStationSpec() { openttd_test_station_spec_default(this); }
	~FixtureStationSpec() { openttd_test_station_spec_drop(this); }
	FixtureStationSpec(const FixtureStationSpec &) = delete;
	FixtureStationSpec &operator=(const FixtureStationSpec &) = delete;
};
/** `RoadStopSpec{}`, freed with its owner. */
struct FixtureRoadStopSpec : RoadStopSpec {
	FixtureRoadStopSpec() { openttd_test_road_stop_spec_default(this); }
	~FixtureRoadStopSpec() { openttd_test_road_stop_spec_drop(this); }
	FixtureRoadStopSpec(const FixtureRoadStopSpec &) = delete;
	FixtureRoadStopSpec &operator=(const FixtureRoadStopSpec &) = delete;
};
/** `AllocateSpecToStation(spec, st)`, whose callers are Rust. */
inline std::optional<uint8_t> AllocateSpecToStation(const StationSpec *spec, BaseStation *st)
{
	auto index = openttd_rust_station_spec_allocate(spec, st->record);
	return index.valid ? std::optional<uint8_t>{index.value} : std::nullopt;
}
/** `StationUpdateCachedTriggers(st)` and `RoadStopUpdateCachedTriggers(st)`, whose callers are Rust. */
inline void StationUpdateCachedTriggers(BaseStation *st) { openttd_rust_station_spec_cache(st->record); }
inline void RoadStopUpdateCachedTriggers(BaseStation *st) { openttd_rust_roadstop_cache(st->record); }
/** `DeleteOilRig(tile)` and `UpdateStationAcceptance(st, show_msg)`, whose callers are Rust. */
inline void DeleteOilRig(TileIndex tile) { openttd_rust_station_delete_oilrig(&GetRustStationCommandServices(), tile.base()); }
inline void UpdateStationAcceptance(Station *st, bool show_msg) { openttd_rust_station_acceptance(st->record, &GetRustStationServices(), show_msg); }
/** `spec.grf_prop.SetSpriteGroup(cargo, group)`. */
template <typename Spec, typename G> inline void FixtureSetSpriteGroup(Spec &spec, CargoType cargo, const G *group) { openttd_test_grf_props_sprite(&spec.grf_prop, cargo, FixtureBase(group)); }
template <typename Spec> inline void FixtureSetSpriteGroup(Spec &spec, CargoType cargo, std::nullptr_t) { openttd_test_grf_props_sprite(&spec.grf_prop, cargo, nullptr); }
/** `spec.grf_prop.GetSpriteGroup(cargo)`: the group of `cargo` in the sorted vector, or null. */
template <typename Spec> inline const SpriteGroup *FixtureGetSpriteGroup(const Spec &spec, CargoType cargo)
{
	auto it = std::ranges::lower_bound(spec.grf_prop.spritegroups, cargo, std::less{}, &OpenTTDEngineCargoBinding::cargo);
	if (it == std::end(spec.grf_prop.spritegroups) || it->cargo != cargo) return nullptr;
	return it->group;
}
/** `spec.grf_prop.spritegroups.clear()`. */
template <typename Spec> inline void FixtureClearSpriteGroups(Spec &spec) { openttd_test_engine_sprites_clear(&spec.grf_prop.spritegroups); }
/** Whether `spec.layouts` holds `key`. */
inline bool FixtureStationLayoutFound(const StationSpec &spec, uint16_t key) { return std::ranges::any_of(spec.layouts, [key](const auto &entry) { return entry.first == key; }); }
/** `spec.layouts.at(key)`: the layout's bytes, or an empty span if there is none. */
inline std::span<const uint8_t> FixtureStationLayout(const StationSpec &spec, uint16_t key)
{
	for (const auto &entry : spec.layouts) {
		if (entry.first == key) return entry.second;
	}
	return {};
}
inline uint32_t FixtureGetVariable(StationScopeResolver &scope, uint8_t var, uint32_t param, bool &available) { return openttd_rust_station_variable(&scope.state, scope.ro.CommonState(), var, param, &available); }
inline uint32_t FixtureGetVariable(RoadStopScopeResolver &scope, uint8_t var, uint32_t param, bool &available) { return openttd_rust_roadstop_variable(&scope.state, scope.ro.CommonState(), var, param, &available); }
#else
using FixtureStationSpec = StationSpec;
using FixtureRoadStopSpec = RoadStopSpec;
template <typename Spec> inline void FixtureSetSpriteGroup(Spec &spec, CargoType cargo, const SpriteGroup *group) { spec.grf_prop.SetSpriteGroup(cargo, group); }
template <typename Spec> inline const SpriteGroup *FixtureGetSpriteGroup(const Spec &spec, CargoType cargo) { return spec.grf_prop.GetSpriteGroup(cargo); }
template <typename Spec> inline void FixtureClearSpriteGroups(Spec &spec) { spec.grf_prop.spritegroups.clear(); }
inline bool FixtureStationLayoutFound(const StationSpec &spec, uint16_t key) { return spec.layouts.contains(key); }
inline std::span<const uint8_t> FixtureStationLayout(const StationSpec &spec, uint16_t key)
{
	auto it = spec.layouts.find(key);
	if (it == std::end(spec.layouts)) return {};
	return it->second;
}
inline uint32_t FixtureGetVariable(StationScopeResolver &scope, uint8_t var, uint32_t param, bool &available) { return scope.GetVariable(var, param, available); }
inline uint32_t FixtureGetVariable(RoadStopScopeResolver &scope, uint8_t var, uint32_t param, bool &available) { return scope.GetVariable(var, param, available); }
#endif
/** `a.layouts == b.layouts`: the same keys, each with the same bytes. */
inline bool FixtureStationLayoutsEqual(const StationSpec &a, const StationSpec &b)
{
	if (a.layouts.size() != b.layouts.size()) return false;
	for (const auto &entry : a.layouts) {
		if (!FixtureStationLayoutFound(b, entry.first)) return false;
		if (!std::ranges::equal(std::span<const uint8_t>(entry.second), FixtureStationLayout(b, entry.first))) return false;
	}
	return true;
}
#endif /* STATION_SPEC_FIXTURE_HPP */
