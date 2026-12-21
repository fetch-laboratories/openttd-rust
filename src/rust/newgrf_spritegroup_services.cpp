/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_spritegroup_services.cpp Immutable parsed nodes and shared native resolver frames. */
#include "../stdafx.h"
#include "../newgrf_spritegroup.h"
#include "../newgrf_profiling.h"
#include "../newgrf.h"
#include "../debug.h"
#include "newgrf_global_ffi.h"
#include "settings_services.h"
#include "services_rail.h"
#include "services_industry.h"
#include "environment_services.h"
#include "services_newgrf.h"
#include "../newgrf_engine.h"
#include "../newgrf_station.h"
#include "../newgrf_industries.h"
#include "../newgrf_industrytiles.h"
#include "../newgrf_airport.h"
#include "../newgrf_airporttiles.h"
#include "../newgrf_object.h"
#include "../newgrf_roadstop.h"
#include "../industry.h"
#include "../industry_map.h"
#include "object_ffi.h"
#include "newgrf_storage_ffi.h"
#include "newgrf_spritegroup_table.h"
#include "../newgrf/newgrf_internal.h"
#include "../safeguards.h"

static_assert(VSG_SCOPE_SELF == 0 && VSG_SCOPE_PARENT == 1 && VSG_SCOPE_RELATIVE == 2 && VSG_END == 3);
static_assert(DSG_SIZE_BYTE == 0 && DSG_SIZE_WORD == 1 && DSG_SIZE_DWORD == 2);
static_assert(DSGA_TYPE_NONE == 0 && DSGA_TYPE_DIV == 1 && DSGA_TYPE_MOD == 2);
static_assert(DSGA_OP_ADD == 0 && DSGA_OP_SUB == 1 && DSGA_OP_SMIN == 2 && DSGA_OP_SMAX == 3 && DSGA_OP_UMIN == 4 && DSGA_OP_UMAX == 5);
static_assert(DSGA_OP_SDIV == 6 && DSGA_OP_SMOD == 7 && DSGA_OP_UDIV == 8 && DSGA_OP_UMOD == 9 && DSGA_OP_MUL == 10 && DSGA_OP_AND == 11 && DSGA_OP_OR == 12 && DSGA_OP_XOR == 13);
static_assert(DSGA_OP_STO == 14 && DSGA_OP_RST == 15 && DSGA_OP_STOP == 16 && DSGA_OP_ROR == 17 && DSGA_OP_SCMP == 18 && DSGA_OP_UCMP == 19 && DSGA_OP_SHL == 20 && DSGA_OP_SHR == 21 && DSGA_OP_SAR == 22);
static_assert(RSG_CMP_ANY == 0 && RSG_CMP_ALL == 1 && SP_CUSTOM == 3 && VEHICLEINFO_FULL_VEHICLE_WIDTH == 32);
static_assert(RAILTYPE_RAIL == 0 && RAILTYPE_ELECTRIC == 1 && RAILTYPE_MONO == 2 && RAILTYPE_MAGLEV == 3 && to_underlying(GrfMiscBit::TrainWidth32Pixels) == 3);

static_assert(to_underlying(SpriteGroupKind::Real) == 0 && to_underlying(SpriteGroupKind::Deterministic) == 1 && to_underlying(SpriteGroupKind::Randomized) == 2 && to_underlying(SpriteGroupKind::Callback) == 3);
static_assert(to_underlying(SpriteGroupKind::Result) == 4 && to_underlying(SpriteGroupKind::Layout) == 5 && to_underlying(SpriteGroupKind::Production) == 6 && to_underlying(SpriteGroupKind::Native) == 7);
// Scalar enum aliases have explicit uint8_t representation, including unnamed grammar values.
static_assert(std::is_same_v<std::underlying_type_t<DeterministicSpriteGroupAdjustOperation>, uint8_t> && std::is_same_v<std::underlying_type_t<DeterministicSpriteGroupAdjustType>, uint8_t>);
static_assert(std::is_same_v<std::underlying_type_t<VarSpriteGroupScope>, uint8_t> && std::is_same_v<std::underlying_type_t<RandomizedSpriteGroupCompareMode>, uint8_t>);
static_assert(GSF_TRAINS == 0 && GSF_ROADVEHICLES == 1 && GSF_SHIPS == 2 && GSF_AIRCRAFT == 3 && GSF_STATIONS == 4 && GSF_CANALS == 5 && GSF_HOUSES == 7);
static_assert(GSF_INDUSTRYTILES == 9 && GSF_INDUSTRIES == 10 && GSF_AIRPORTS == 13 && GSF_OBJECTS == 15 && GSF_AIRPORTTILES == 17 && GSF_TRAMTYPES == 19 && GSF_ROADSTOPS == 20 && GSF_BADGES == 21 && MAX_SPRITEGROUP == UINT8_MAX);
static_assert(TLF_DODRAW == 1 && TLF_SPRITE == 2 && TLF_PALETTE == 4 && TLF_CUSTOM_PALETTE == 8);
static_assert(TLF_BB_XY_OFFSET == 16 && TLF_BB_Z_OFFSET == 32 && TLF_CHILD_X_OFFSET == 16 && TLF_CHILD_Y_OFFSET == 32);
static_assert(TLF_SPRITE_VAR10 == 64 && TLF_PALETTE_VAR10 == 128 && TLF_KNOWN_FLAGS == 255 && TLR_MAX_VAR10 == 7);
static_assert(SPR_IMG_QUERY == 723 && PAL_NONE == 0 && SPRITE_WIDTH == 24);
static_assert(SPRITE_MODIFIER_CUSTOM_SPRITE == 29 && SPRITE_MODIFIER_OPAQUE == 28 && PALETTE_MODIFIER_TRANSPARENT == 31 && PALETTE_MODIFIER_COLOUR == 30);
static_assert(INDUSTRY_NUM_INPUTS == 16 && INDUSTRY_NUM_OUTPUTS == 16 && INDUSTRY_ORIGINAL_NUM_INPUTS == 3 && INDUSTRY_ORIGINAL_NUM_OUTPUTS == 2);

static ResolverResult NativeResult(const OpenTTDResolverResult &result)
{
	switch (result.kind) {
		case 1: return result.callback;
		case 2: return reinterpret_cast<const ResultSpriteGroup *>(result.group);
		case 3: return reinterpret_cast<const TileLayoutSpriteGroup *>(result.group);
		case 4: return reinterpret_cast<const IndustryProductionSpriteGroup *>(result.group);
		default: return std::monostate{};
	}
}
static OpenTTDResolverResult RustResult(const ResolverResult &result)
{
	OpenTTDResolverResult out{nullptr, 0, static_cast<uint8_t>(result.index())};
	std::visit([&](auto value) {
		using T = decltype(value);
		if constexpr (std::is_same_v<T, CallbackResult>) out.callback = value;
		else if constexpr (!std::is_same_v<T, std::monostate>) out.group = value == nullptr ? nullptr : &value->base;
	}, result);
	return out;
}

/** The C++ view of a record a Rust caller built, for the unported bodies that take a C++ object: a fixture group's Resolve and the profiler's BeginResolve. */
struct RustResolverView final : ResolverObject {
	explicit RustResolverView(OpenTTDResolverObject *record) : ResolverObject(*record) {}
	GrfSpecFeature GetFeature() const override { return static_cast<GrfSpecFeature>(openttd_rust_resolver_feature(&GetRustSpriteGroupServices(), this->CommonState())); }
	uint32_t GetDebugID() const override { return openttd_rust_resolver_debug_id(&GetRustSpriteGroupServices(), this->CommonState()); }
};
/** Call `f` with the C++ object of `record`: the object that embeds it, or a view of a Rust-built record. */
template <typename F>
static auto WithResolver(OpenTTDResolverObject *record, F f)
{
	if (record->native != nullptr) return f(*record->native);
	RustResolverView view(record);
	return f(view);
}
static NewGRFProfiler *ActiveProfiler(const GRFFile *grf) noexcept
{
	auto profiler = std::ranges::find(_newgrf_profilers, grf, &NewGRFProfiler::grffile);
	if (profiler == _newgrf_profilers.end() || !profiler->active) return nullptr;
	return &*profiler;
}
static OpenTTDScopeResolver ScopeValue(OpenTTDScopeClass class_, const void *data, ScopeResolver *native) { return {class_, data, native}; }
static void ScopeBinding(ScopeResolver *scope, OpenTTDScopeResolver *out) noexcept
{
	if (auto *v = dynamic_cast<VehicleScopeResolver *>(scope)) *out = ScopeValue(OpenTTDScopeClass::Vehicle, &v->state, scope);
	else if (auto *st = dynamic_cast<StationScopeResolver *>(scope)) *out = ScopeValue(OpenTTDScopeClass::Station, &st->state, scope);
	else if (auto *i = dynamic_cast<IndustriesScopeResolver *>(scope)) *out = ScopeValue(OpenTTDScopeClass::Industries, &i->context, scope);
	else if (auto *it = dynamic_cast<IndustryTileScopeResolver *>(scope)) *out = ScopeValue(OpenTTDScopeClass::IndustryTile, &it->context, scope);
	else if (auto *o = dynamic_cast<ObjectScopeResolver *>(scope)) *out = ScopeValue(OpenTTDScopeClass::Object, &o->context, scope);
	else if (auto *t = dynamic_cast<TownScopeResolver *>(scope)) *out = ScopeValue(OpenTTDScopeClass::Town, &t->context, scope);
	else if (auto *a = dynamic_cast<AirportScopeResolver *>(scope)) *out = ScopeValue(OpenTTDScopeClass::Airport, &a->state, scope);
	else if (auto *at = dynamic_cast<AirportTileScopeResolver *>(scope)) *out = ScopeValue(OpenTTDScopeClass::AirportTile, &at->state, scope);
	else if (auto *rs = dynamic_cast<RoadStopScopeResolver *>(scope)) *out = ScopeValue(OpenTTDScopeClass::RoadStop, &rs->state, scope);
	else if (auto *h = dynamic_cast<HouseScopeResolver *>(scope)) *out = ScopeValue(OpenTTDScopeClass::House, &h->context, scope);
	else *out = ScopeValue(typeid(*scope) == typeid(ScopeResolver) ? OpenTTDScopeClass::Base : OpenTTDScopeClass::Unported, nullptr, scope);
}
static void ResolverBinding(ResolverObject *ro, OpenTTDResolverScopes *out) noexcept
{
	const OpenTTDScopeResolver default_scope = ScopeValue(OpenTTDScopeClass::Base, nullptr, &ro->default_scope);
	*out = {.resolver_class = OpenTTDResolverClass::Base, .self_scope = default_scope, .parent_scope = default_scope, .relative_scope = default_scope, .default_scope = default_scope, .state = nullptr};
	/* Only the named scopes a class has are bound; an absent one keeps the default scope. */
	if (auto *v = dynamic_cast<VehicleResolverObject *>(ro)) {
		out->resolver_class = OpenTTDResolverClass::Vehicle; out->state = &v->cached_relative_count;
		ScopeBinding(&v->self_scope, &out->self_scope); ScopeBinding(&v->parent_scope, &out->parent_scope); ScopeBinding(&v->relative_scope, &out->relative_scope);
	} else if (auto *st = dynamic_cast<StationResolverObject *>(ro)) {
		out->resolver_class = OpenTTDResolverClass::Station; out->state = &st->station_scope.state;
		ScopeBinding(&st->station_scope, &out->self_scope);
	} else if (auto *i = dynamic_cast<IndustriesResolverObject *>(ro)) {
		out->resolver_class = OpenTTDResolverClass::Industries;
		ScopeBinding(&i->industries_scope, &out->self_scope);
	} else if (auto *it = dynamic_cast<IndustryTileResolverObject *>(ro)) {
		out->resolver_class = OpenTTDResolverClass::IndustryTile;
		ScopeBinding(&it->indtile_scope, &out->self_scope); ScopeBinding(&it->ind_scope, &out->parent_scope);
	} else if (auto *rs = dynamic_cast<RoadStopResolverObject *>(ro)) {
		out->resolver_class = OpenTTDResolverClass::RoadStop; out->state = &rs->roadstop_scope.state;
		ScopeBinding(&rs->roadstop_scope, &out->self_scope);
	} else if (auto *h = dynamic_cast<HouseResolverObject *>(ro)) {
		out->resolver_class = OpenTTDResolverClass::House;
		ScopeBinding(&h->house_scope, &out->self_scope); ScopeBinding(&h->town_scope, &out->parent_scope);
	} else if (auto *t = dynamic_cast<TownResolverObject *>(ro)) {
		out->resolver_class = OpenTTDResolverClass::Town;
		ScopeBinding(&t->town_scope, &out->self_scope);
	} else if (auto *a = dynamic_cast<AirportResolverObject *>(ro)) {
		out->resolver_class = OpenTTDResolverClass::Airport;
		ScopeBinding(&a->airport_scope, &out->self_scope);
	} else if (auto *at = dynamic_cast<AirportTileResolverObject *>(ro)) {
		out->resolver_class = OpenTTDResolverClass::AirportTile;
		ScopeBinding(&at->tiles_scope, &out->self_scope); ScopeBinding(&at->airport_scope, &out->parent_scope);
	} else if (auto *o = dynamic_cast<ObjectResolverObject *>(ro)) {
		out->resolver_class = OpenTTDResolverClass::Object; out->state = &o->object_scope.context;
		ScopeBinding(&o->object_scope, &out->self_scope);
	} else if (typeid(*ro) != typeid(ResolverObject)) {
		out->resolver_class = OpenTTDResolverClass::Unported;
	}
}
/**
 * The int division EvalAdjustT and ParamSet perform, for the operands whose division the
 * original leaves undefined: a zero divisor, or INT32_MIN by -1. Rust passes only those, so
 * the processor's trap, its SIGFPE and the crash log are the original's own.
 */
static int32_t IntDivide(int32_t a, int32_t b) noexcept
{
	return a / b;
}

/** The int remainder, as IntDivide. */
static int32_t IntRemainder(int32_t a, int32_t b) noexcept
{
	return a % b;
}

const OpenTTDSpriteGroupServices &GetRustSpriteGroupServices() noexcept
{
	static const OpenTTDSpriteGroupServices services{
		.active_profiler = ActiveProfiler,
		.airport = &GetAirportResolverServices(),
		.begin_resolve = [](NewGRFProfiler *p, OpenTTDResolverObject *ro) noexcept { WithResolver(ro, [&](ResolverObject &object) { p->BeginResolve(object); }); },
		.divide = IntDivide,
		.end_resolve = [](NewGRFProfiler *p, const OpenTTDResolverResult *result) noexcept { p->EndResolve(NativeResult(*result)); },
		.global = &GetRustGlobalVariableServices(),
		.house = &GetHouseResolverServices(),
		.industry = &GetIndustryResolverServices(),
		.industry_builder = RustIndustryBuilderState,
		.native = [](const SpriteGroup *g, OpenTTDResolverObject *ro) noexcept { return WithResolver(ro, [&](ResolverObject &object) { return RustResult(static_cast<const NativeSpriteGroup *>(g)->Resolve(object)); }); },
		.object = &GetRustObjectServices(),
		.random_bits = [](const ScopeResolver *s) noexcept { return s->GetRandomBits(); },
		.random_triggers = [](const ScopeResolver *s) noexcept { return s->GetRandomTriggers(); },
		.recursive_resolve = [](NewGRFProfiler *p) noexcept { p->RecursiveResolve(); },
		.remainder = IntRemainder,
		.resolver_binding = ResolverBinding,
		.scope = [](ResolverObject *ro, uint8_t scope, uint8_t relative) noexcept { return ro->GetScope(static_cast<VarSpriteGroupScope>(scope), relative); },
		.scope_binding = ScopeBinding,
		.storage = &GetRustStorageServices(),
		.store_psa = [](ScopeResolver *s, uint32_t reg, int32_t value) noexcept { s->StorePSA(reg, value); },
		.variable = [](const ScopeResolver *s, uint8_t var, uint32_t param, bool *available) noexcept { return s->GetVariable(var, param, *available); },
		.vehicle = &GetRustVehicleResolverServices(),
	};
	return services;
}
const OpenTTDGlobalVariableServices &GetRustGlobalVariableServices() noexcept
{
	static const OpenTTDGlobalVariableServices services{
		.openttd_newgrf_version = RustNewGRFVersion,
		.shared = &GetRustSharedServices(),
	};
	return services;
}
ResolverResult ResolveSpriteGroup(const SpriteGroup *group, ResolverObject &object, bool top_level)
{
	return NativeResult(openttd_rust_spritegroup_resolve(&GetRustSpriteGroupServices(), group, object.CommonState(), top_level));
}
ResolverResult ResolverObject::DoResolve()
{
	return NativeResult(openttd_rust_resolver_resolve(&GetRustSpriteGroupServices(), this->CommonState()));
}
uint32_t ScopeResolver::GetRandomBits() const { return openttd_rust_scope_default_random(); }
uint32_t ScopeResolver::GetRandomTriggers() const { return openttd_rust_scope_default_random(); }
uint32_t ScopeResolver::GetVariable(uint8_t variable, uint32_t, bool &available) const
{
	return openttd_rust_scope_default_variable(variable, &available);
}
void ScopeResolver::StorePSA(uint, int32_t) {}
#include "service_table_check.hpp"
#include "abi-visit-OpenTTDSpriteGroupServices.hpp"
#include "abi-visit-OpenTTDGlobalVariableServices.hpp"
bool CheckAbi_spritegroup() { return AbiServicesComplete(GetRustSpriteGroupServices()) && AbiServicesComplete(GetRustGlobalVariableServices()); }
