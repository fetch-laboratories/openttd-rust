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
#include "../safeguards.h"

static_assert(VSG_SCOPE_SELF == 0 && VSG_SCOPE_PARENT == 1 && VSG_SCOPE_RELATIVE == 2 && VSG_END == 3);
static_assert(DSG_SIZE_BYTE == 0 && DSG_SIZE_WORD == 1 && DSG_SIZE_DWORD == 2);
static_assert(DSGA_TYPE_NONE == 0 && DSGA_TYPE_DIV == 1 && DSGA_TYPE_MOD == 2);
static_assert(DSGA_OP_ADD == 0 && DSGA_OP_SUB == 1 && DSGA_OP_SMIN == 2 && DSGA_OP_SMAX == 3 && DSGA_OP_UMIN == 4 && DSGA_OP_UMAX == 5);
static_assert(DSGA_OP_SDIV == 6 && DSGA_OP_SMOD == 7 && DSGA_OP_UDIV == 8 && DSGA_OP_UMOD == 9 && DSGA_OP_MUL == 10 && DSGA_OP_AND == 11 && DSGA_OP_OR == 12 && DSGA_OP_XOR == 13);
static_assert(DSGA_OP_STO == 14 && DSGA_OP_RST == 15 && DSGA_OP_STOP == 16 && DSGA_OP_ROR == 17 && DSGA_OP_SCMP == 18 && DSGA_OP_UCMP == 19 && DSGA_OP_SHL == 20 && DSGA_OP_SHR == 21 && DSGA_OP_SAR == 22);
static_assert(RSG_CMP_ANY == 0 && RSG_CMP_ALL == 1 && SP_CUSTOM == 3 && VEHICLEINFO_FULL_VEHICLE_WIDTH == 32);
static_assert(RAILTYPE_RAIL == 0 && RAILTYPE_ELECTRIC == 1 && RAILTYPE_MONO == 2 && RAILTYPE_MAGLEV == 3 && to_underlying(GrfMiscBit::TrainWidth32Pixels) == 3);

static_assert(to_underlying(SpriteGroup::Kind::Real) == 0 && to_underlying(SpriteGroup::Kind::Deterministic) == 1 && to_underlying(SpriteGroup::Kind::Randomized) == 2 && to_underlying(SpriteGroup::Kind::Callback) == 3);
static_assert(to_underlying(SpriteGroup::Kind::Result) == 4 && to_underlying(SpriteGroup::Kind::Layout) == 5 && to_underlying(SpriteGroup::Kind::Production) == 6 && to_underlying(SpriteGroup::Kind::Native) == 7);

static ResolverResult NativeResult(const OpenTTDResolverResult &result)
{
	switch (result.kind) {
		case 1: return result.callback;
		case 2: return static_cast<const ResultSpriteGroup *>(result.group);
		case 3: return static_cast<const TileLayoutSpriteGroup *>(result.group);
		case 4: return static_cast<const IndustryProductionSpriteGroup *>(result.group);
		default: return std::monostate{};
	}
}
static OpenTTDResolverResult RustResult(const ResolverResult &result)
{
	OpenTTDResolverResult out{nullptr, 0, static_cast<uint8_t>(result.index())};
	std::visit([&](auto value) {
		using T = decltype(value);
		if constexpr (std::is_same_v<T, CallbackResult>) out.callback = value;
		else if constexpr (!std::is_same_v<T, std::monostate>) out.group = value;
	}, result);
	return out;
}
ResolverResult RustNativeSpriteGroup(const SpriteGroup *group, ResolverObject &object) { return group->Resolve(object); }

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
template <typename T>
static const T *VectorLeaf(const std::vector<T> &vector, size_t *size) noexcept
{
	*size = vector.size();
	return vector.data();
}
static const DeterministicSpriteGroup &Deterministic(const SpriteGroup *group) { return *static_cast<const DeterministicSpriteGroup *>(group); }
static const RandomizedSpriteGroup &Randomized(const SpriteGroup *group) { return *static_cast<const RandomizedSpriteGroup *>(group); }
static const RealSpriteGroup &Real(const SpriteGroup *group) { return *static_cast<const RealSpriteGroup *>(group); }
static const IndustryProductionSpriteGroup &Production(const SpriteGroup *group) { return *static_cast<const IndustryProductionSpriteGroup *>(group); }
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
		.add_output = [](const SpriteGroup *g) noexcept { return Production(g).add_output.data(); },
		.adjusts = [](const SpriteGroup *g, size_t *size) noexcept { return VectorLeaf(Deterministic(g).adjusts, size); },
		.again = [](const SpriteGroup *g) noexcept { return &Production(g).again; },
		.airport = &GetAirportResolverServices(),
		.begin_resolve = [](NewGRFProfiler *p, OpenTTDResolverObject *ro) noexcept { WithResolver(ro, [&](ResolverObject &object) { p->BeginResolve(object); }); },
		.cargo_input = [](const SpriteGroup *g) noexcept { return Production(g).cargo_input.data(); },
		.cargo_output = [](const SpriteGroup *g) noexcept { return Production(g).cargo_output.data(); },
		.cmp_mode = [](const SpriteGroup *g) noexcept -> uint8_t { return Randomized(g).cmp_mode; },
		.count = [](const SpriteGroup *g) noexcept { return Randomized(g).count; },
		.default_result = [](const SpriteGroup *g) noexcept { return &Deterministic(g).default_result; },
		.deterministic_var_scope = [](const SpriteGroup *g) noexcept -> uint8_t { return Deterministic(g).var_scope; },
		.divide = IntDivide,
		.end_resolve = [](NewGRFProfiler *p, const OpenTTDResolverResult *result) noexcept { p->EndResolve(NativeResult(*result)); },
		.error_group = [](const SpriteGroup *g) noexcept { return Deterministic(g).error_group; },
		.global = &GetRustGlobalVariableServices(),
		.groups = [](const SpriteGroup *g, size_t *size) noexcept { return VectorLeaf(Randomized(g).groups, size); },
		.house = &GetHouseResolverServices(),
		.industry = &GetIndustryResolverServices(),
		.industry_builder = RustIndustryBuilderState,
		.kind = [](const SpriteGroup *g) noexcept { return to_underlying(g->kind); },
		.loaded = [](const SpriteGroup *g, size_t *size) noexcept { return VectorLeaf(Real(g).loaded, size); },
		.loading = [](const SpriteGroup *g, size_t *size) noexcept { return VectorLeaf(Real(g).loading, size); },
		.lowest_randbit = [](const SpriteGroup *g) noexcept { return Randomized(g).lowest_randbit; },
		.native = [](const SpriteGroup *g, OpenTTDResolverObject *ro) noexcept { return WithResolver(ro, [&](ResolverObject &object) { return RustResult(RustNativeSpriteGroup(g, object)); }); },
		.num_input = [](const SpriteGroup *g) noexcept { return &Production(g).num_input; },
		.num_output = [](const SpriteGroup *g) noexcept { return &Production(g).num_output; },
		.object = &GetRustObjectServices(),
		.randomized_var_scope = [](const SpriteGroup *g) noexcept -> uint8_t { return Randomized(g).var_scope; },
		.random_bits = [](const ScopeResolver *s) noexcept { return s->GetRandomBits(); },
		.random_triggers = [](const ScopeResolver *s) noexcept { return s->GetRandomTriggers(); },
		.ranges = [](const SpriteGroup *g, size_t *size) noexcept { return VectorLeaf(Deterministic(g).ranges, size); },
		.recursive_resolve = [](NewGRFProfiler *p) noexcept { p->RecursiveResolve(); },
		.remainder = IntRemainder,
		.resolver_binding = ResolverBinding,
		.result = [](const SpriteGroup *g) noexcept { return static_cast<const CallbackResultSpriteGroup *>(g)->result; },
		.scope = [](ResolverObject *ro, uint8_t scope, uint8_t relative) noexcept { return ro->GetScope(static_cast<VarSpriteGroupScope>(scope), relative); },
		.scope_binding = ScopeBinding,
		.size = [](const SpriteGroup *g) noexcept -> uint8_t { return Deterministic(g).size; },
		.storage = &GetRustStorageServices(),
		.store_psa = [](ScopeResolver *s, uint32_t reg, int32_t value) noexcept { s->StorePSA(reg, value); },
		.subtract_input = [](const SpriteGroup *g) noexcept { return Production(g).subtract_input.data(); },
		.triggers = [](const SpriteGroup *g) noexcept { return Randomized(g).triggers; },
		.variable = [](const ScopeResolver *s, uint8_t var, uint32_t param, bool *available) noexcept { return s->GetVariable(var, param, *available); },
		.vehicle = &GetRustVehicleResolverServices(),
		.version = [](const SpriteGroup *g) noexcept { return &Production(g).version; },
	};
	return services;
}
const OpenTTDGlobalVariableServices &GetRustGlobalVariableServices() noexcept
{
	static const OpenTTDGlobalVariableServices services{
		.get_grf_config = [](uint32_t grfid, uint32_t mask) noexcept { return GetGRFConfig(grfid, mask); },
		.misc_grf_features = RustGRFMiscBits,
		.openttd_newgrf_version = RustNewGRFVersion,
		.palette = [](const GRFConfig *config) noexcept { return config->palette; },
		.set_misc_grf_features = [](uint8_t value) noexcept { _misc_grf_features = GrfMiscBits{value}; },
		.shared = &GetRustSharedServices(),
	};
	return services;
}
ResolverResult SpriteGroup::Resolve(const SpriteGroup *group, ResolverObject &object, bool top_level)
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
