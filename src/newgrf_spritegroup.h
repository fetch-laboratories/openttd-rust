/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_spritegroup.h Action 2 handling. */

#ifndef NEWGRF_SPRITEGROUP_H
#define NEWGRF_SPRITEGROUP_H

#include "town_type.h"
#include "engine_type.h"
#include "house_type.h"
#include "industry_type.h"

#include "newgrf_callbacks.h"
#include "newgrf_generic.h"
#include "newgrf_storage.h"
#include "newgrf_commons.h"
#include "rust/newgrf_spritegroup_ffi.h"

struct SpriteGroup;
struct ResultSpriteGroup;
struct TileLayoutSpriteGroup;
struct IndustryProductionSpriteGroup;
struct ResolverObject;
using CallbackResult = uint16_t;

/**
 * Result of resolving sprite groups:
 * - std::monostate: Failure.
 * - CallbackResult: Callback result.
 * - SpriteGroup: ResultSpriteGroup, TileLayoutSpriteGroup, IndustryProductionSpriteGroup
 */
using ResolverResult = std::variant<std::monostate, CallbackResult, const ResultSpriteGroup *, const TileLayoutSpriteGroup *, const IndustryProductionSpriteGroup *>;

/** The kind of a sprite group: the fork's replacement for the original's virtual table (Rust `SpriteGroupKind`). */
enum class SpriteGroupKind : uint8_t { Real, Deterministic, Randomized, Callback, Result, Layout, Production, Native };

/* Shared by deterministic and random groups. */
enum VarSpriteGroupScope : uint8_t {
	VSG_BEGIN,

	VSG_SCOPE_SELF = VSG_BEGIN, ///< Resolved object itself
	VSG_SCOPE_PARENT,           ///< Related object of the resolved one
	VSG_SCOPE_RELATIVE,         ///< Relative position (vehicles only)

	VSG_END
};
DECLARE_INCREMENT_DECREMENT_OPERATORS(VarSpriteGroupScope)

enum DeterministicSpriteGroupSize : uint8_t {
	DSG_SIZE_BYTE,
	DSG_SIZE_WORD,
	DSG_SIZE_DWORD,
};

enum DeterministicSpriteGroupAdjustType : uint8_t {
	DSGA_TYPE_NONE,
	DSGA_TYPE_DIV,
	DSGA_TYPE_MOD,
};

enum DeterministicSpriteGroupAdjustOperation : uint8_t {
	DSGA_OP_ADD,  ///< a + b
	DSGA_OP_SUB,  ///< a - b
	DSGA_OP_SMIN, ///< (signed) min(a, b)
	DSGA_OP_SMAX, ///< (signed) max(a, b)
	DSGA_OP_UMIN, ///< (unsigned) min(a, b)
	DSGA_OP_UMAX, ///< (unsigned) max(a, b)
	DSGA_OP_SDIV, ///< (signed) a / b
	DSGA_OP_SMOD, ///< (signed) a % b
	DSGA_OP_UDIV, ///< (unsigned) a / b
	DSGA_OP_UMOD, ///< (unsigned) a & b
	DSGA_OP_MUL,  ///< a * b
	DSGA_OP_AND,  ///< a & b
	DSGA_OP_OR,   ///< a | b
	DSGA_OP_XOR,  ///< a ^ b
	DSGA_OP_STO,  ///< store a into temporary storage, indexed by b. return a
	DSGA_OP_RST,  ///< return b
	DSGA_OP_STOP, ///< store a into persistent storage, indexed by b, return a
	DSGA_OP_ROR,  ///< rotate a b positions to the right
	DSGA_OP_SCMP, ///< (signed) comparison (a < b -> 0, a == b = 1, a > b = 2)
	DSGA_OP_UCMP, ///< (unsigned) comparison (a < b -> 0, a == b = 1, a > b = 2)
	DSGA_OP_SHL,  ///< a << b
	DSGA_OP_SHR,  ///< (unsigned) a >> b
	DSGA_OP_SAR,  ///< (signed) a >> b
};

enum RandomizedSpriteGroupCompareMode : uint8_t {
	RSG_CMP_ANY,
	RSG_CMP_ALL,
};

/* The sprite groups, each kind a record that starts with the SpriteGroup header, defined once in
 * Rust (newgrf_spritegroup.rs), whose sprite-group pool allocates them. */
#include "abi-record-sprite_group.h"

/**
 * A fixture's C++ group, which resolves through its own virtual Resolve; it is not pooled.
 * The sprite-group table's native slot dispatches to it.
 */
struct NativeSpriteGroup : SpriteGroup {
	NativeSpriteGroup() : SpriteGroup{UINT32_MAX, SpriteGroupKind::Native, 0} {}
	virtual ~NativeSpriteGroup() = default;
	virtual ResolverResult Resolve(ResolverObject &object) const = 0;
};

/** SpriteGroup::Resolve: the (re)entry of a resolution of `group`, for a NativeSpriteGroup that forwards to a program. */
ResolverResult ResolveSpriteGroup(const SpriteGroup *group, ResolverObject &object, bool top_level = true);

SpriteLayoutProcessor ProcessRegisters(const TileLayoutSpriteGroup &group, const ResolverObject &object, uint8_t *stage);

/**
 * Interface to query and set values specific to a single #VarSpriteGroupScope (action 2 scope).
 *
 * Multiple of these interfaces are combined into a #ResolverObject to allow access
 * to different game entities from a #SpriteGroup-chain (action 1-2-3 chain).
 */
struct ScopeResolver {
	ResolverObject &ro; ///< Surrounding resolver object.

	ScopeResolver(ResolverObject &ro) : ro(ro) {}
	virtual ~ScopeResolver() = default;

	virtual uint32_t GetRandomBits() const;
	virtual uint32_t GetRandomTriggers() const;

	virtual uint32_t GetVariable(uint8_t variable, [[maybe_unused]] uint32_t parameter, bool &available) const;
	virtual void StorePSA(uint reg, int32_t value);
};

/**
 * Interface for #SpriteGroup-s to access the gamestate.
 *
 * Using this interface #SpriteGroup-chains (action 1-2-3 chains) can be resolved,
 * to get the results of callbacks, rerandomisations or normal sprite lookups.
 */
struct ResolverObject {
private:
	OpenTTDResolverObject record; ///< The Rust record of an object C++ builds.
	OpenTTDResolverObject *active; ///< The record this object is a face of; set once by the constructor.

protected:
	/**
	 * Constructor of a view of a record a Rust caller built, which leaves the record unchanged.
	 * @param record The Rust record.
	 */
	explicit ResolverObject(OpenTTDResolverObject &record)
		: active(&record), default_scope(*this), callback(this->active->callback), callback_param1(this->active->callback_param1), callback_param2(this->active->callback_param2), last_value(this->active->last_value), waiting_random_triggers(this->active->waiting_random_triggers), used_random_triggers(this->active->used_random_triggers), reseed(this->active->reseed), grffile(this->active->grffile), root_spritegroup(this->active->root_spritegroup)
	{
	}

public:
	/**
	 * Resolver constructor.
	 * @param grffile NewGRF file associated with the object (or \c nullptr if none).
	 * @param callback Callback code being resolved (default value is #CBID_NO_CALLBACK).
	 * @param callback_param1 First parameter (var 10) of the callback (only used when \a callback is also set).
	 * @param callback_param2 Second parameter (var 18) of the callback (only used when \a callback is also set).
	 */
	ResolverObject(const GRFFile *grffile, CallbackID callback = CBID_NO_CALLBACK, uint32_t callback_param1 = 0, uint32_t callback_param2 = 0)
		: active(&this->record), default_scope(*this), callback(this->active->callback), callback_param1(this->active->callback_param1), callback_param2(this->active->callback_param2), last_value(this->active->last_value), waiting_random_triggers(this->active->waiting_random_triggers), used_random_triggers(this->active->used_random_triggers), reseed(this->active->reseed), grffile(this->active->grffile), root_spritegroup(this->active->root_spritegroup)
	{
		openttd_rust_resolver_init(this->active, this, grffile, callback, callback_param1, callback_param2);
	}

	virtual ~ResolverObject() = default;

	ResolverResult DoResolve();
	OpenTTDResolverObject *CommonState() const { return this->active; }

	ScopeResolver default_scope; ///< Default implementation of the grf scope.

	/**
	 * Gets the value of a so-called newgrf "register".
	 * @param i index of the register
	 * @return the value of the register
	 * @pre i < 0x110
	 */
	inline int32_t GetRegister(uint i) const
	{
		return openttd_rust_storage_temp_get(i);
	}

	/**
	 * Sets the value of a so-called newgrf "register".
	 * @param i index of the register
	 * @param value the value of the register
	 * @pre i < 0x110
	 */
	inline void SetRegister(uint i, int32_t value)
	{
		openttd_rust_storage_temp_store(i, value);
	}

	CallbackID &callback;
	uint32_t &callback_param1, &callback_param2, &last_value;
protected:
	uint32_t &waiting_random_triggers, &used_random_triggers;
public:
	std::array<uint32_t, VSG_END> &reseed;

	const GRFFile *&grffile; ///< GRFFile the resolved SpriteGroup belongs to
	const SpriteGroup *&root_spritegroup; ///< Root SpriteGroup to use for resolving

	/**
	 * Resolve SpriteGroup.
	 * @return Result spritegroup.
	 * @tparam TSpriteGroup Sprite group type
	 */
	template <class TSpriteGroup>
	inline const TSpriteGroup *Resolve()
	{
		auto result = this->DoResolve();
		const auto *group = std::get_if<const TSpriteGroup *>(&result);
		if (group == nullptr) return nullptr;
		return *group;
	}

	/**
	 * Resolve bits to be rerandomised.
	 * Access results via:
	 * - reseed: Bits to rerandomise per scope, for features with proper PARENT rerandomisation. (only industry tiles)
	 * - GetReseedSum: Bits to rerandomise for SELF scope, for features with broken-by-design PARENT randomisation. (all but industry tiles)
	 * - GetUsedRandomTriggers: Consumed random triggers to be reset.
	 */
	inline void ResolveRerandomisation()
	{
		/* The Resolve result has no meaning.
		 * It can be a SpriteSet, a callback result, or even an invalid SpriteGroup reference (nullptr). */
		this->DoResolve();
	}

	/**
	 * Resolve callback.
	 * @param[out] regs100 Additional result values from registers 100+
	 * @return Callback result.
	 */
	inline CallbackResult ResolveCallback(std::span<int32_t> regs100)
	{
		return openttd_rust_resolver_callback(&GetRustSpriteGroupServices(), this->active, regs100.data(), regs100.size());
	}


	virtual ScopeResolver *GetScope(VarSpriteGroupScope scope = VSG_SCOPE_SELF, uint8_t relative = 0);


	/**
	 * Returns the OR-sum of all bits that need reseeding
	 * independent of the scope they were accessed with.
	 * @return OR-sum of the bits.
	 */
	uint32_t GetReseedSum() const
	{
		return openttd_rust_resolver_reseed_sum(this->active);
	}

	/**
	 * Get the feature number being resolved for.
	 * This function is mainly intended for the callback profiling feature.
	 */
	virtual GrfSpecFeature GetFeature() const { return GSF_INVALID; }
	/**
	 * Get an identifier for the item being resolved.
	 * This function is mainly intended for the callback profiling feature,
	 * and should return an identifier recognisable by the NewGRF developer.
	 */
	virtual uint32_t GetDebugID() const { return 0; }
};

/**
 * Specialization of ResolverObject with type-safe access to RandomTriggers.
 */
template <class RandomTriggers>
struct SpecializedResolverObject : public ResolverObject {
	using ResolverObject::ResolverObject;

	/**
	 * Set waiting triggers for rerandomisation.
	 * This is scope independent, even though this is broken-by-design in most cases.
	 */
	void SetWaitingRandomTriggers(RandomTriggers triggers)
	{
		this->waiting_random_triggers = triggers.base();
	}

	/**
	 * Get the triggers, which were "consumed" by some rerandomisation.
	 * This is scope independent, even though this is broken-by-design in most cases.
	 */
	RandomTriggers GetUsedRandomTriggers() const
	{
		return static_cast<RandomTriggers>(this->used_random_triggers);
	}
};

#endif /* NEWGRF_SPRITEGROUP_H */
