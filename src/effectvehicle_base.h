/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file effectvehicle_base.h Base class for all effect vehicles. */

#ifndef EFFECTVEHICLE_BASE_H
#define EFFECTVEHICLE_BASE_H

#include "vehicle_base.h"
#include "transparency.h"
#include "rust/effect_ffi.h"

/**
 * A special vehicle is one of the following:
 *  - smoke
 *  - electric sparks for trains
 *  - explosions
 *  - bulldozer (road works)
 *  - bubbles (industry)
 */
struct EffectVehicle final : public SpecializedVehicle<EffectVehicle, VEH_EFFECT> {
	/** We don't want GCC to zero our struct! It already is zeroed and has an index! */
	EffectVehicle() : SpecializedVehicleBase() {}
protected:
	/** We want to 'destruct' the right class. */
	~EffectVehicle() override = default;
public:

	uint16_t GetAnimationState() const
	{
		return this->record->effect->animation_state;
	}
	uint8_t GetAnimationSubstate() const
	{
		return this->record->effect->animation_substate;
	}
	void SetAnimationState(uint16_t state)
	{
		this->record->effect->animation_state = state;
	}
	void SetAnimationSubstate(uint8_t state)
	{
		this->record->effect->animation_substate = state;
	}

	void UpdateDeltaXY() override;
	TransparencyOption GetTransparencyOption() const;
};

/** Stack-only serialization staging; nested boundaries restore their predecessor.
 * Private bytes remain owned by Rust. Partial loads are committed on unwind too. */
class EffectVehicleAnimationScope {
	static inline EffectVehicleAnimationScope *active = nullptr;
	EffectVehicleAnimationScope *previous;
	EffectVehicle *vehicle;
	bool loading;
	uint16_t animation_state;
	uint8_t animation_substate;
public:
	EffectVehicleAnimationScope(EffectVehicle *v, bool loading) : previous(active), vehicle(v), loading(loading), animation_state(v->GetAnimationState()), animation_substate(v->GetAnimationSubstate()) { active = this; }
	~EffectVehicleAnimationScope()
	{
		if (this->loading) {
			this->vehicle->SetAnimationState(this->animation_state);
			this->vehicle->SetAnimationSubstate(this->animation_substate);
		}
		active = this->previous;
	}
	static uint16_t &State() { return active->animation_state; }
	static uint8_t &Substate() { return active->animation_substate; }
};
#endif /* EFFECTVEHICLE_BASE_H */
