/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file animation_types.hpp Native typed animation resolver tables. */
#ifndef RUST_ANIMATION_TYPES_HPP
#define RUST_ANIMATION_TYPES_HPP
/* The reads of one feature's `Animate*Tile`: its entry and its `random_animation` argument. */
template <typename Spec, typename Obj> struct OpenTTDAnimationBinding {
	OpenTTDAnimationEntry<Spec, Obj> (*entry)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(entry);
	bool (*random_animation)(const Spec *) noexcept OPENTTD_SERVICE_DEFAULT(random_animation);
};

struct OpenTTDAirportAnimation {
	bool (*random_animation)(const AirportTileSpec *) noexcept OPENTTD_SERVICE_DEFAULT(random_animation);
};
#endif /* RUST_ANIMATION_TYPES_HPP */
