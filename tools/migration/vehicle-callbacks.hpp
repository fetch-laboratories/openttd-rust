/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle-callbacks.hpp A native fixture's vehicle callbacks, answered by a native sprite group of the engine. */
#ifndef OPENTTD_VEHICLE_CALLBACKS_HPP
#define OPENTTD_VEHICLE_CALLBACKS_HPP
#include "rust/newgrf_spritegroup_table.h"
#include "rust/newgrf_vehicle_table.h"
#include "newgrf_commons.h"
#include "newgrf_spritegroup.h"
extern "C" void openttd_test_engine_sprite(const OpenTTDEngine *, CargoType, const SpriteGroup *);
/** The callback result `value`, or no result where it is `CALLBACK_FAILED`. */
inline OpenTTDResolverResult FixtureCallbackResult(uint16_t value) { return value == CALLBACK_FAILED ? OpenTTDResolverResult{} : OpenTTDResolverResult{nullptr, value, 1}; }
/** Give `engine` a default group whose body is `answer`, through the sprite-group table of `resolver`. */
template <OpenTTDResolverResult (*answer)(const SpriteGroup *, OpenTTDResolverObject *) noexcept>
inline void FixtureVehicleCallbacks(OpenTTDVehicleResolverServices &resolver, const OpenTTDEngine *engine)
{
	static OpenTTDSpriteGroupServices groups{};
	groups.active_profiler = [](const GRFFile *) noexcept -> NewGRFProfiler * { return nullptr; };
	groups.kind = [](const SpriteGroup *) noexcept { return to_underlying(SpriteGroup::Kind::Native); };
	groups.native = answer;
	resolver.common = []() noexcept -> const OpenTTDSpriteGroupServices * { return &groups; };
	openttd_test_engine_sprite(engine, CargoGRFFileProps::SG_DEFAULT, reinterpret_cast<const SpriteGroup *>(&groups));
}
#endif /* OPENTTD_VEHICLE_CALLBACKS_HPP */
