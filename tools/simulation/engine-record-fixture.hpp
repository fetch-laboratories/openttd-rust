/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** Engine fields address the canonical owner in the candidate and original fields in the oracle. */
#ifndef ENGINE_RECORD_FIXTURE_HPP
#define ENGINE_RECORD_FIXTURE_HPP
#include "engine_base.h"
#include "core/backup_type.hpp"
#include "newgrf_engine.h"
#include "grf-file-fixture.hpp"
template <class E>
static decltype(auto) EngineFields(E *engine)
{
#ifdef WITH_RUST
	return (engine->Record());
#else
	return (*engine);
#endif
}

template <class E>
static decltype(auto) EngineBindings(E *engine)
{
#ifdef WITH_RUST
	return (engine->Record().bindings);
#else
	return (*engine);
#endif
}
#ifdef WITH_RUST
#include "rust/engine_capabilities_ffi.h"
#include "rust/services_ffi.h"
extern "C" {
OpenTTDEngineBindings *openttd_test_engine_bindings_clone(const OpenTTDEngineBindings *);
void openttd_test_engine_bindings_drop(OpenTTDEngineBindings *);
void openttd_test_engine_sprites_clear(RustVector<OpenTTDEngineCargoBinding> *);
void openttd_test_engine_sprite(const OpenTTDEngine *, CargoType, const SpriteGroup *);
}
using FixtureEngineGRFProps = OpenTTDEngineGRFProps;
inline bool operator==(const OpenTTDEngineCargoBinding &a, const OpenTTDEngineCargoBinding &b) { return a.cargo == b.cargo && a.group == b.group; }
template <typename T, typename R> inline bool operator==(const RustVector<T> &a, const R &b) { return std::ranges::equal(a, b); }
/** Deep copies only fixture snapshots; shell and pool ownership never enter the snapshot. */
template <typename T> struct FixtureEngineBackup {
	T &original;
	OpenTTDEngineBindings *snapshot;
	bool valid = true;
	static constexpr size_t Offset()
	{
		if constexpr (std::is_same_v<T, OpenTTDEngineGRFProps>) return offsetof(OpenTTDEngineBindings, grf_prop);
		else if constexpr (std::is_same_v<T, RustVector<OpenTTDEngineCargoBinding>>) return offsetof(OpenTTDEngineBindings, grf_prop) + offsetof(OpenTTDEngineGRFProps, spritegroups);
		else if constexpr (std::is_same_v<T, RustVector<OpenTTDEngineWagonOverride>>) return offsetof(OpenTTDEngineBindings, overrides);
		else { static_assert(std::is_same_v<T, RustVector<BadgeID>>); return offsetof(OpenTTDEngineBindings, badges); }
	}
	static T &Value(OpenTTDEngineBindings *bindings) { return *reinterpret_cast<T *>(reinterpret_cast<char *>(bindings) + Offset()); }
	explicit FixtureEngineBackup(T &value) : original(value), snapshot(openttd_test_engine_bindings_clone(reinterpret_cast<OpenTTDEngineBindings *>(reinterpret_cast<char *>(&value) - Offset()))) {}
	FixtureEngineBackup(T &value, const std::vector<BadgeID> &replacement) : FixtureEngineBackup(value) { FixtureAssign(value, replacement); }
	FixtureEngineBackup(const FixtureEngineBackup &) = delete;
	~FixtureEngineBackup() { if (this->valid) this->Restore(); openttd_test_engine_bindings_drop(this->snapshot); }
	const T &GetOriginalValue() const { assert(this->valid); return Value(this->snapshot); }
	bool Verify() const { assert(this->valid); return Value(this->snapshot) == this->original; }
	void Revert() { assert(this->valid); auto *copy = openttd_test_engine_bindings_clone(this->snapshot); std::swap(this->original, Value(copy)); openttd_test_engine_bindings_drop(copy); }
	void Trash() { assert(this->valid); this->valid = false; }
	void Restore() { this->Revert(); this->Trash(); }
};
inline void FixtureClearEngineSprites(Engine *e) { openttd_test_engine_sprites_clear(&EngineBindings(e).grf_prop.spritegroups); }
inline void FixtureSetEngineSprite(Engine *e, CargoType cargo, const SpriteGroup *group) { openttd_test_engine_sprite(&EngineFields(e), cargo, group); }
inline void FixtureSetEngineBadges(Engine *e, std::span<const BadgeID> badges) { FixtureAssign(EngineBindings(e).badges, badges); }
#else
using FixtureEngineGRFProps = CargoGRFFileProps;
template <typename T> using FixtureEngineBackup = Backup<T>;
inline void FixtureClearEngineSprites(Engine *e) { e->grf_prop.spritegroups.clear(); }
inline void FixtureSetEngineSprite(Engine *e, CargoType cargo, const SpriteGroup *group) { e->grf_prop.SetSpriteGroup(cargo, group); }
inline void FixtureSetEngineBadges(Engine *e, std::span<const BadgeID> badges) { e->badges.assign(badges.begin(), badges.end()); }
#endif
/** The capacity of an engine in the purchase list. */
inline uint FixtureEngineCapacity(const Engine *engine)
{
#ifdef WITH_RUST
	return openttd_rust_engine_capacity(&GetRustEngineCapabilitiesServices(), &engine->Record(), nullptr, nullptr);
#else
	return engine->DetermineCapacity(nullptr);
#endif
}
/** Whether an engine can carry something. */
inline bool FixtureEngineCanCarryCargo(const Engine *engine)
{
#ifdef WITH_RUST
	return openttd_rust_engine_can_carry_abi(&GetRustEngineCapabilitiesServices(), &engine->Record()) != 0;
#else
	return engine->CanCarryCargo();
#endif
}
/** Whether an engine is enabled. */
inline bool FixtureEngineEnabled(const Engine *engine)
{
#ifdef WITH_RUST
	return openttd_rust_engine_enabled_abi(&engine->Record()) != 0;
#else
	return engine->IsEnabled();
#endif
}
/** The cost of a new engine. */
inline Money FixtureEngineCost(const Engine *engine)
{
#ifdef WITH_RUST
	return openttd_rust_engine_cost(&GetRustEngineCapabilitiesServices(), &engine->Record());
#else
	return engine->GetCost();
#endif
}
/** The life length in days of a vehicle of an engine. */
inline TimerGameCalendar::Date FixtureEngineLifeLength(const Engine *engine)
{
#ifdef WITH_RUST
	return TimerGameCalendar::Date{openttd_rust_engine_life_days(&engine->Record())};
#else
	return engine->GetLifeLengthInDays();
#endif
}
inline const SpriteGroup *FixtureEngineSprite(const Engine *engine, CargoType cargo)
{
#ifdef WITH_RUST
	const auto &groups = EngineBindings(engine).grf_prop.spritegroups;
	const auto it = std::ranges::lower_bound(groups, cargo, {}, &OpenTTDEngineCargoBinding::cargo);
	return it != groups.end() && it->cargo == cargo ? it->group : nullptr;
#else
	return engine->grf_prop.GetSpriteGroup(cargo);
#endif
}
#endif
