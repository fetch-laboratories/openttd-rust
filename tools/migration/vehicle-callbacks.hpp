/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle-callbacks.hpp A native fixture's vehicle callbacks, answered by a native sprite group of the engine. */
#ifndef OPENTTD_VEHICLE_CALLBACKS_HPP
#define OPENTTD_VEHICLE_CALLBACKS_HPP
#include "rust/newgrf_spritegroup_table.h"
#include "rust/newgrf_vehicle_table.h"
#include "rust/shared_services_table.h"
#include "cargo_type.h"
#include "newgrf_callbacks.h"
struct OpenTTDEngine;
struct SpriteGroup;
extern "C" void openttd_test_engine_sprite(const OpenTTDEngine *, CargoType, const SpriteGroup *);
/* The standalone probes do not link the game's sprite-group and commons headers. */
inline constexpr uint8_t FIXTURE_NATIVE_GROUP_KIND = 7; ///< `SpriteGroup::Kind::Native`.
inline constexpr CargoType FIXTURE_SG_DEFAULT = NUM_CARGO; ///< `CargoGRFFileProps::SG_DEFAULT`.
/** The callback result `value`, or no result where it is `CALLBACK_FAILED`. */
inline OpenTTDResolverResult FixtureCallbackResult(uint16_t value) { return value == CALLBACK_FAILED ? OpenTTDResolverResult{} : OpenTTDResolverResult{nullptr, value, 1}; }
/** Give `engine` a default group whose body is `answer`, through the sprite-group table of the fixture's `shared` table. */
template <OpenTTDResolverResult (*answer)(const SpriteGroup *, OpenTTDResolverObject *) noexcept>
inline void FixtureVehicleCallbacks(OpenTTDSharedServices &shared, const OpenTTDEngine *engine)
{
	static OpenTTDSpriteGroupServices groups{};
	groups.active_profiler = [](const GRFFile *) noexcept -> NewGRFProfiler * { return nullptr; };
	groups.kind = [](const SpriteGroup *) noexcept { return FIXTURE_NATIVE_GROUP_KIND; };
	groups.native = answer;
	shared.sprite_groups = []() noexcept -> const OpenTTDSpriteGroupServices * { return &groups; };
	openttd_test_engine_sprite(engine, FIXTURE_SG_DEFAULT, reinterpret_cast<const SpriteGroup *>(&groups));
}
#endif /* OPENTTD_VEHICLE_CALLBACKS_HPP */
