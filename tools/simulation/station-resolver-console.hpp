/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station-resolver-console.hpp Controlled actual Action2 programs, run by both executables. */
#include "newgrf_station.h"
#include "newgrf.h"
#include "newgrf_spritegroup.h"
#include "grf-file-fixture.hpp"
#include "grf-config-fixture.hpp"
#include "station-spec-fixture.hpp"
#include "vehicle-record-fixture.hpp"
static void StationResolverFixture(TileIndex origin, DoCommandFlags exec, bool reloaded = false)
{
	Station *st = nullptr; Waypoint *wp = nullptr;
	if (reloaded) {
		for (Station *candidate : Station::Iterate()) if (FIXTURE_NAME(candidate) == "Resolver station") st = candidate;
		for (Waypoint *candidate : Waypoint::Iterate()) if (FIXTURE_NAME(candidate) == "Resolver waypoint") wp = candidate;
		StationNeed(st != nullptr && wp != nullptr, __LINE__);
	} else {
		TileIndex tile = origin + TileDiffXY(2, 2), waytile = origin + TileDiffXY(6, 6);
		StationNeed(Command<CMD_BUILD_RAIL_STATION>::Do(exec, tile, RAILTYPE_RAIL, AXIS_X, 2, 3, STAT_CLASS_DFLT, 0, NEW_STATION, true).Succeeded(), __LINE__);
		st = Station::GetByTile(tile); FixtureSetName(st, "Resolver station");
		_settings_game.station.station_spread = 32;
		StationNeed(Command<CMD_BUILD_ROAD_STOP>::Do(exec, origin + TileDiffXY(8, 2), 1, 1, RoadStopType::Truck, false, DIAGDIR_NE, ROADTYPE_ROAD, ROADSTOP_CLASS_DFLT, 0, st->index, true).Succeeded(), __LINE__);
		StationNeed(Command<CMD_BUILD_ROAD_STOP>::Do(exec, origin + TileDiffXY(10, 2), 1, 1, RoadStopType::Bus, false, DIAGDIR_NE, ROADTYPE_ROAD, ROADSTOP_CLASS_DFLT, 0, st->index, true).Succeeded(), __LINE__);
		StationNeed(Command<CMD_BUILD_AIRPORT>::Do(exec, origin + TileDiffXY(14, 2), AT_SMALL, 0, st->index, true).Succeeded(), __LINE__);

		StationNeed(Command<CMD_BUILD_SINGLE_RAIL>::Do(exec, waytile, RAILTYPE_RAIL, TRACK_X, false).Succeeded(), __LINE__);
		StationNeed(Command<CMD_BUILD_RAIL_WAYPOINT>::Do(exec, waytile, AXIS_X, 1, 1, STAT_CLASS_WAYP, 0, StationID::Invalid(), false).Succeeded(), __LINE__);
		wp = Waypoint::GetByTile(waytile); FixtureSetName(wp, "Resolver waypoint");
		StationNeed(FixtureCanAllocatePackets(2), __LINE__);
		FIXTURE_NEW_CARGO(st, 0).Append(FixtureNewPacket(4133, 5, st->index, tile, 0), StationID::Invalid());
		FIXTURE_NEW_CARGO(st, 1).Append(FixtureNewPacket(9, 13, st->index, tile, 0), StationID::Invalid());
	}
	TileIndex tile = FIXTURE_FIELD(st, train_station).tile, waytile = FIXTURE_FIELD(wp, train_station).tile;
	FIXTURE_FIELD(st, truck_stops)->status.Reset(RoadStopStatusFlag::Bay0Free);
	FIXTURE_FIELD(st, airport).blocks.Set({AirportBlock::Term1, AirportBlock::RunwayIn, AirportBlock::AirportClosed});

	fmt::print(stderr, "STCMD resolver-reconstruction {} {} {} {}\n", reloaded, st->index.base(), FIXTURE_TOTAL_COUNT(st, 0), FIXTURE_CARGO(st, 0).PeriodsInTransit());
	FixtureGRFFile file; file.grfid = 0x52533939; file.grf_version = 8;
	FixtureStationSpec spec{}; spec.grf_prop.grffile = &file; spec.grf_prop.grfid = file.grfid; spec.grf_prop.local_id = 19;
	StationNeed(FixtureCanAllocateGroups(6), __LINE__);
	auto *result = FixtureNew<CallbackResultSpriteGroup>(0x400);
	auto *det = FixtureNew<DeterministicSpriteGroup>(); det->var_scope = VSG_SCOPE_SELF; det->size = DSG_SIZE_DWORD;
	det->default_result = {false, FixtureBase(result)};
	FixtureSetSpriteGroup(spec, CargoGRFFileProps::SG_DEFAULT, det);
	FixtureSetSpriteGroup(spec, 0, det);
	StationResolverObject object(&spec, st, tile);
	StationNeed(object.station_scope.cargo_type == 0, __LINE__);
	for (uint8_t var : {0x40, 0x41, 0x45, 0x46, 0x47, 0x49}) {
		FixtureAssign(det->adjusts, {{.operation = DSGA_OP_RST, .variable = var, .and_mask = UINT32_MAX}, {.operation = DSGA_OP_STO, .variable = 0x1A, .and_mask = 0x100}});
		std::array<int32_t, 1> regs{};
		StationNeed(object.ResolveCallback(regs) == 0x400, __LINE__); auto first = regs[0];
		/* A persistent object retains all six caches across independent DoResolve calls. */
		auto gfx = GetStationGfx(tile);
		SetStationGfx(tile, gfx ^ 2);
		if (var == 0x45) StationNeed(Command<CMD_BUILD_SINGLE_RAIL>::Do(exec, tile + TileDiffXY(-1, 0), RAILTYPE_RAIL, TRACK_X, false).Succeeded(), __LINE__);
		object.ResolveCallback(regs); StationNeed(regs[0] == first, __LINE__);
		{ StationResolverObject fresh(&spec, st, tile); std::array<int32_t, 1> other{}; StationNeed(fresh.ResolveCallback(other) == 0x400, __LINE__); StationNeed(other[0] != first, __LINE__); }
		if (var == 0x45) StationNeed(Command<CMD_REMOVE_SINGLE_RAIL>::Do(exec, tile + TileDiffXY(-1, 0), TRACK_X).Succeeded(), __LINE__);
		SetStationGfx(tile, gfx);
		fmt::print(stderr, "STCMD resolver-cache {:x} {} {}\n", var, first, regs[0]);
	}
	/* Every variable is observed natively for availability and through actual
	 * deterministic Action2 for callback/register results, including deprecated
	 * cargo encodings and unavailable branches. Associations are transient. */
	FixtureVectorResize(FIXTURE_FIELD(st, speclist), 2); FIXTURE_FIELD(st, speclist)[1] = {&spec, file.grfid, 19};
	FixtureVectorResize(FIXTURE_FIELD(wp, speclist), 2); FIXTURE_FIELD(wp, speclist)[1] = {&spec, file.grfid, 19};
	for (TileIndex t : FIXTURE_FIELD(st, train_station)) if (st->TileBelongsToRailStation(t)) SetCustomStationSpecIndex(t, 1);
	SetCustomStationSpecIndex(waytile, 1);
	FixtureAssign(file.cargo_list, {CargoSpec::Get(0)->label, CargoSpec::Get(1)->label});
	auto variables = [&](const char *kind, BaseStation *base, TileIndex t, Axis axis) {
		StationResolverObject query(&spec, base, t); query.station_scope.axis = axis;
		for (uint var = 0x40; var <= 0xFA; ++var) {
			for (uint8_t parameter : {0, 1, 2, 0x10, 0xFF}) {
				bool available = true; auto value = query.station_scope.GetVariable(var, parameter, available);
				FixtureAssign(det->adjusts, {{.operation = DSGA_OP_RST, .variable = static_cast<uint8_t>(var), .parameter = parameter, .and_mask = UINT32_MAX}, {.operation = DSGA_OP_STO, .variable = 0x1A, .and_mask = 0x100}});
				std::array<int32_t, 1> registers{}; auto cb = query.ResolveCallback(registers);
				if (available) StationNeed(cb == 0x400 && static_cast<uint32_t>(registers[0]) == value, __LINE__);
				fmt::print(stderr, "STCMD resolver-variable {} {} {:x} {} {} {} {} {}\n", kind, file.grf_version, var, parameter, available, value, cb, registers[0]);
			}
		}
	};
	for (uint8_t version : {6, 7, 8}) for (uint8_t status : {0, 1, 2, 0x3C, 0x3F}) {
		file.grf_version = version;
		auto &ge = FIXTURE_FIELD(st, goods)[0]; ge.status = GoodsEntry::States(status); ge.time_since_pickup = 27; ge.rating = 123;
		ge.last_speed = status == 0 ? 0 : 77; ge.last_age = 11;
		variables("station", st, tile, INVALID_AXIS);
		fmt::print(stderr, "STCMD resolver-state {} {}\n", status, FIXTURE_CONVERT_STATE(st, 0));
	}
	variables("waypoint", wp, waytile, INVALID_AXIS);
	variables("purchase", nullptr, INVALID_TILE, INVALID_AXIS);
	variables("slope-x", nullptr, tile, AXIS_X); variables("slope-y", nullptr, tile, AXIS_Y);
	/* Lazy town selection remains stable over repeated resolutions; a parent
	 * Action2 program exercises native persistent storage reentry. */
	StationNeed(object.GetTown() != nullptr, __LINE__);
	auto *parent = object.GetTown(); auto *original_town = FIXTURE_FIELD(st, town); FIXTURE_FIELD(st, town) = nullptr;
#ifdef WITH_RUST
	StationNeed(object.GetTown() == parent && parent->context.town == original_town, __LINE__);
#else
	StationNeed(object.GetTown() == parent && parent->t == original_town, __LINE__);
#endif
	FIXTURE_FIELD(st, town) = original_town;
	det->var_scope = VSG_SCOPE_PARENT;
	FixtureAssign(det->adjusts, {{.operation = DSGA_OP_RST, .variable = 0x1A, .and_mask = UINT32_MAX}, {.operation = DSGA_OP_STO, .variable = 0x1A, .and_mask = 0x100}, {.operation = DSGA_OP_RST, .variable = 0x1A, .and_mask = 0x399}, {.operation = DSGA_OP_STOP, .variable = 0x1A, .and_mask = 3}, {.operation = DSGA_OP_RST, .variable = 0x7C, .parameter = 3, .and_mask = UINT32_MAX}, {.operation = DSGA_OP_STO, .variable = 0x1A, .and_mask = 0x101}});
	std::array<int32_t, 2> parent_regs{}; StationNeed(object.ResolveCallback(parent_regs) == 0x400 && parent_regs[1] == 0x399, __LINE__);
	StationResolverObject prototype(&spec, nullptr, tile);
#ifdef WITH_RUST
	StationNeed(prototype.GetTown() != nullptr && prototype.GetTown()->context.readonly, __LINE__);
#else
	StationNeed(prototype.GetTown() != nullptr && prototype.GetTown()->readonly, __LINE__);
#endif
	StationResolverObject no_town(&spec, nullptr, INVALID_TILE); StationNeed(no_town.GetTown() == nullptr, __LINE__);
	StationNeed(no_town.ResolveCallback({}) == CALLBACK_FAILED, __LINE__);
	det->var_scope = VSG_SCOPE_RELATIVE;
	StationNeed(object.ResolveCallback({}) == CALLBACK_FAILED, __LINE__); det->var_scope = VSG_SCOPE_PARENT;
	/* A readonly purchase parent cannot change the shared town storage. */
	det->adjusts[2].and_mask = 0x400; StationNeed(prototype.ResolveCallback(parent_regs) == 0x400 && parent_regs[1] == 0x399, __LINE__); det->adjusts[2].and_mask = 0x399;
	FIXTURE_FIELD(st, town) = nullptr; StationResolverObject retry(&spec, st, tile);
	StationNeed(retry.ResolveCallback({}) == CALLBACK_FAILED, __LINE__); FIXTURE_FIELD(st, town) = original_town;
	StationNeed(retry.ResolveCallback(parent_regs) == 0x400 && parent_regs[1] == 0x399, __LINE__);
	fmt::print(stderr, "STCMD resolver-scope-fallback parent relative readonly retry\n");
	/* GetStationCallback builds the object production uses. Its parent scope is the
	 * station's town, the town closest to the tile without a station, or none, where the
	 * default scope's town variable is unavailable and the callback fails. */
	{
		auto own_adjusts = FixtureCopy(det->adjusts);
		FixtureAssign(det->adjusts, {{.operation = DSGA_OP_RST, .variable = 0x80, .and_mask = UINT32_MAX}, {.operation = DSGA_OP_STO, .variable = 0x1A, .and_mask = 0x100}});
		FixtureSetSpriteGroup(spec, CargoGRFFileProps::SG_PURCHASE, det);
		struct TownCase { const char *label; BaseStation *base; TileIndex tile; };
		for (const TownCase &c : {TownCase{"station", st, tile}, TownCase{"tile", nullptr, tile}, TownCase{"none", nullptr, INVALID_TILE}}) {
			std::array<int32_t, 1> regs{0x5EED};
			uint16_t res = GetStationCallback(CBID_STATION_AVAILABILITY, 0, 0, &spec, c.base, c.tile, regs);
			fmt::print(stderr, "STCMD callback-town-{} {} {}\n", c.label, res, regs[0]);
		}
		FixtureSetSpriteGroup(spec, CargoGRFFileProps::SG_PURCHASE, nullptr);
		FixtureAssign(det->adjusts, own_adjusts);
	}

#ifdef WITH_RUST
	fmt::print(stderr, "STCMD resolver-parent {} {} {}\n", parent->context.town->index.base(), parent_regs[1], prototype.GetTown()->context.town->index.base());
#else
	fmt::print(stderr, "STCMD resolver-parent {} {} {}\n", parent->t->index.base(), parent_regs[1], prototype.GetTown()->t->index.base());
#endif
	det->var_scope = VSG_SCOPE_SELF;
	/* Real-group thresholds, division, fallbacks and cargo-map order use the
	 * same actual groups in both games. New owners snapshot root choice only. */
	auto *other = FixtureNew<CallbackResultSpriteGroup>(0x401);
	auto *real = FixtureNew<RealSpriteGroup>(); FixtureAssign(real->loading, {FixtureBase(result), FixtureBase(other)}); FixtureAssign(real->loaded, {FixtureBase(other), FixtureBase(result)});
	for (auto cargo : {CargoType{1}, CargoType{0}, CargoGRFFileProps::SG_DEFAULT, CargoGRFFileProps::SG_DEFAULT_NA, CargoGRFFileProps::SG_PURCHASE}) {
		FixtureClearSpriteGroups(spec); FixtureSetSpriteGroup(spec, cargo, real);
		if (cargo == 1) FixtureSetSpriteGroup(spec, 0, other);
		for (bool divide : {false, true}) for (uint16_t threshold : {0, 8, 9, 36, 37, 4095, 65535}) {
			spec.cargo_threshold = threshold; spec.flags.Set(StationSpecFlag::DivByStationSize, divide);
			StationResolverObject choice(&spec, st, tile);
			fmt::print(stderr, "STCMD resolver-root {} {} {} {} {}\n", cargo, divide, threshold, choice.station_scope.cargo_type, choice.ResolveCallback({}));
		}
	}
	for (BaseStation *base : {static_cast<BaseStation *>(wp), static_cast<BaseStation *>(nullptr)}) {
		StationResolverObject choice(&spec, base, base == nullptr ? INVALID_TILE : waytile);
		fmt::print(stderr, "STCMD resolver-root-null {} {} {}\n", base == nullptr, choice.station_scope.cargo_type, choice.ResolveCallback({}));
	}
	for (uint8_t empty : {0, 1, 2, 3}) {
		FixtureAssign(real->loading, (empty & 1) ? std::vector<const SpriteGroup *>{} : std::vector<const SpriteGroup *>{FixtureBase(result), FixtureBase(other)});
		FixtureAssign(real->loaded, (empty & 2) ? std::vector<const SpriteGroup *>{} : std::vector<const SpriteGroup *>{FixtureBase(other), FixtureBase(result)});
		FixtureClearSpriteGroups(spec); FixtureSetSpriteGroup(spec, CargoGRFFileProps::SG_DEFAULT, real); spec.flags.Reset(StationSpecFlag::DivByStationSize);
		for (uint16_t threshold : {36, 4095}) { spec.cargo_threshold = threshold; StationResolverObject choice(&spec, st, tile); fmt::print(stderr, "STCMD resolver-real-empty {} {} {}\n", empty, threshold, choice.ResolveCallback({})); }
	}
	FixtureClearSpriteGroups(spec); FixtureSetSpriteGroup(spec, CargoGRFFileProps::SG_DEFAULT, det); FixtureSetSpriteGroup(spec, 0, det);
	FixtureClear(det->adjusts);
	StationNeed(GetStationCallback(CBID_STATION_LAND_SLOPE_CHECK, 1, 2, &spec, st, tile) == 0x400, __LINE__);
	FixtureAssign(det->adjusts, {{.operation = DSGA_OP_RST, .variable = 0x10, .and_mask = UINT32_MAX}, {.operation = DSGA_OP_STO, .variable = 0x1A, .and_mask = 0x100}});
	for (uint8_t version : {6, 7, 8}) for (Axis axis : {AXIS_X, AXIS_Y}) for (uint16_t value : std::array<uint16_t, 3>{0x400, 0x401, CALLBACK_FAILED}) {
		file.grf_version = version; result->result = value;
		StationCost("resolver-slope", PerformStationTileSlopeCheck(tile, tile, &spec, axis, 3, 2));
	}
	/* Actual randomized Action2 requests lower-only reseeding: every member draws
	 * once for its tile even though the upper reseed mask is zero, then the
	 * station draws once. The state oracle advances a saved native RNG directly. */
	/* Scratch corner mutations expose slope nibble rotation and the distinct
	 * live/null nearby-axis rules; restore canonical terrain before simulation. */
	result->result = 0x400;
	for (TileIndex corner : {tile + TileDiffXY(1, 0), tile + TileDiffXY(0, 1)}) {
		auto height = TileHeight(corner); SetTileHeight(corner, height + 1);
		for (uint8_t version : {6, 7, 8}) for (Axis axis : {AXIS_X, AXIS_Y}) {
			file.grf_version = version; det->default_result = {false, FixtureBase(result)}; variables("terrain-live", st, tile, axis);
			variables("terrain-null", nullptr, tile, axis); det->default_result = {true, nullptr};
			for (uint8_t var : {0x10, 0x18, 0x67}) for (uint8_t shift : {0, 1, 3, 4, 7, 8}) {
				FixtureAssign(det->adjusts, {{.operation = DSGA_OP_RST, .variable = var, .shift_num = shift, .and_mask = 1}, {.operation = DSGA_OP_OR, .variable = 0x1A, .and_mask = 0x400}});
				StationCost("resolver-slope-policy", PerformStationTileSlopeCheck(tile - TileDiffXY(1, 2), tile, &spec, axis, 3, 2));
			}
		}
		SetTileHeight(corner, height);
	}
	det->default_result = {false, FixtureBase(result)};
	file.grf_version = 8;
	auto *random = FixtureNew<RandomizedSpriteGroup>(); random->var_scope = VSG_SCOPE_SELF;
	random->triggers = 1; random->lowest_randbit = 0; FixtureAssign(random->groups, {FixtureBase(result), FixtureBase(result)});
	FixtureClearSpriteGroups(spec); FixtureSetSpriteGroup(spec, CargoGRFFileProps::SG_DEFAULT, random); spec.cargo_triggers = 1;
	FixtureVectorResize(FIXTURE_FIELD(st, speclist), 2); FIXTURE_FIELD(st, speclist)[1] = {&spec, file.grfid, 19};
	uint count = 0;
	for (TileIndex t : FIXTURE_FIELD(st, train_station)) if (st->TileBelongsToRailStation(t)) { SetCustomStationSpecIndex(t, 1); ++count; }
	FIXTURE_FIELD(st, cached_cargo_triggers) = 1;
	auto expected = _random; for (uint i = 0; i < count + 1; ++i) expected.Next();
	TriggerStationRandomisation(st, tile, StationRandomTrigger::NewCargo, 0);
	StationNeed(_random.state[0] == expected.state[0] && _random.state[1] == expected.state[1], __LINE__);
	fmt::print(stderr, "STCMD resolver-rng lower {} {} {} {}\n", count, FIXTURE_FIELD(st, waiting_random_triggers).base(), _random.state[0], _random.state[1]);
	/* Upper-only, combined, trigger mismatch, cached-mask exits and CargoTaken
	 * all-empty gating. Ordered per-tile bits and final consumed-trigger removal
	 * are observable, including publication before each common resolution. */
	for (uint8_t bit : {0, 16, 17}) for (auto trigger : {StationRandomTrigger::NewCargo, StationRandomTrigger::CargoTaken, StationRandomTrigger::VehicleArrives, StationRandomTrigger::VehicleDeparts, StationRandomTrigger::VehicleLoads, StationRandomTrigger::PathReservation}) {
		random->lowest_randbit = bit; random->triggers = 1U << to_underlying(trigger);
		for (CargoTypes mask : {CargoTypes{0}, CargoTypes{1}, CargoTypes{2}, CargoTypes{1} << 63}) {
			spec.cargo_triggers = mask; FIXTURE_FIELD(st, cached_cargo_triggers) = mask;
			TriggerStationRandomisation(st, tile, trigger, 0);
			fmt::print(stderr, "STCMD resolver-rng cases {} {} {} {} {} {} {}", bit, to_underlying(trigger), mask, FIXTURE_FIELD(st, waiting_random_triggers).base(), FIXTURE_FIELD(st, random_bits), _random.state[0], _random.state[1]);
			for (TileIndex t : FIXTURE_FIELD(st, train_station)) if (st->TileBelongsToRailStation(t)) fmt::print(stderr, " {}:{}", t.base(), GetStationTileRandomBits(t));
			fmt::print(stderr, "\n");
		}
	}
	/* ALL consumes a previously waiting CargoTaken together with NewCargo. */
	random->cmp_mode = RSG_CMP_ALL; random->triggers = 3; random->lowest_randbit = 0; spec.cargo_triggers = 1; FIXTURE_FIELD(st, cached_cargo_triggers) = 1;
	TriggerStationRandomisation(st, tile, StationRandomTrigger::NewCargo, 0);
	StationNeed(FIXTURE_FIELD(st, waiting_random_triggers).None(), __LINE__);
	fmt::print(stderr, "STCMD resolver-rng all {} {} {}\n", FIXTURE_FIELD(st, random_bits), _random.state[0], _random.state[1]); random->cmp_mode = RSG_CMP_ANY;
	/* Nested lower/upper groups combine masks in one resolution. */
	auto *upper = FixtureNew<RandomizedSpriteGroup>(); upper->var_scope = VSG_SCOPE_SELF; upper->triggers = 1; upper->lowest_randbit = 16; FixtureAssign(upper->groups, {FixtureBase(result), FixtureBase(result)});
	random->lowest_randbit = 0; random->triggers = 1; FixtureAssign(random->groups, {FixtureBase(upper), FixtureBase(upper)}); spec.cargo_triggers = 1; FIXTURE_FIELD(st, cached_cargo_triggers) = 1;
	TriggerStationRandomisation(st, tile, StationRandomTrigger::NewCargo, INVALID_CARGO);
	fmt::print(stderr, "STCMD resolver-rng combined {} {} {} {}\n", FIXTURE_FIELD(st, random_bits), GetStationTileRandomBits(tile), _random.state[0], _random.state[1]);
	FixtureAssign(random->groups, {FixtureBase(result), FixtureBase(result)}); random->lowest_randbit = 17;
	/* Waypoints use the same runtime without station cargo ownership. */
	random->triggers = 4; FIXTURE_FIELD(wp, cached_cargo_triggers) = 1;
	TriggerStationRandomisation(wp, waytile, StationRandomTrigger::VehicleArrives, INVALID_CARGO);
	fmt::print(stderr, "STCMD resolver-rng waypoint {} {} {} {} {}\n", FIXTURE_FIELD(wp, waiting_random_triggers).base(), FIXTURE_FIELD(wp, random_bits), GetStationTileRandomBits(waytile), _random.state[0], _random.state[1]);
	/* A cargo absent from the station admits CargoTaken and its whole-area draw. */
	random->triggers = 2; spec.cargo_triggers = CargoTypes{1} << 63; FIXTURE_FIELD(st, cached_cargo_triggers) = spec.cargo_triggers;
	TriggerStationRandomisation(st, tile, StationRandomTrigger::CargoTaken, 63);
	fmt::print(stderr, "STCMD resolver-rng empty {} {} {} {}\n", FIXTURE_FIELD(st, waiting_random_triggers).base(), FIXTURE_FIELD(st, random_bits), _random.state[0], _random.state[1]);
	for (TileIndex t : FIXTURE_FIELD(st, train_station)) if (st->TileBelongsToRailStation(t)) SetCustomStationSpecIndex(t, 0);
	SetCustomStationSpecIndex(waytile, 0); FixtureVectorResize(FIXTURE_FIELD(wp, speclist), 0); StationUpdateCachedTriggers(wp);
	FixtureVectorResize(FIXTURE_FIELD(st, speclist), 0); StationUpdateCachedTriggers(st);
	/* Saved random/waiting/cargo fields persist; local Action2 programs and spec
	 * associations are removed before save and reconstructed by resolver-inspect. */
	FixtureDelete(real); FixtureDelete(other); FixtureDelete(upper); FixtureDelete(random); FixtureDelete(det); FixtureDelete(result);
}

#include "newgrf_config.h"
#include "newgrf_badge.h"
#include "newgrf_roadstop.h"
#include "newgrf/newgrf_internal.h"
#include "strings_func.h"
#include "tunnelbridge_cmd.h"
/* The two drawing consumers of a station's custom sequence, DrawTile_Station and DrawStationTile, reach it
 * through DrawCommonTileSeq and DrawCommonTileSeqInGUI with the layout's span. While a check draws, these
 * record the span and the ground sprite instead of drawing; at any other time each draws as it does. */
static std::vector<std::string> *_definition_draws = nullptr;
static std::vector<const DrawTileSeqStruct *> _definition_spans; ///< The start of each recorded sequence.
extern "C" void __real__Z17DrawCommonTileSeqPK8TileInfoPK15DrawTileSprites18TransparencyOptionijjb(const TileInfo *ti, const DrawTileSprites *dts, TransparencyOption to, int32_t orig_offset, uint32_t newgrf_offset, PaletteID default_palette, bool child_offset_is_unsigned);
extern "C" void __real__Z22DrawCommonTileSeqInGUIiiPK15DrawTileSpritesijjb(int x, int y, const DrawTileSprites *dts, int32_t orig_offset, uint32_t newgrf_offset, PaletteID default_palette, bool child_offset_is_unsigned);
extern "C" void __real__Z10DrawSpritejjiiPK9SubSprite9ZoomLevel(SpriteID img, PaletteID pal, int x, int y, const SubSprite *sub, ZoomLevel zoom);
extern "C" void __real__Z16DrawGroundSpritejjPK9SubSpriteii(SpriteID image, PaletteID pal, const SubSprite *sub, int extra_offs_x, int extra_offs_y);
static void RecordDefinitionSequence(const char *consumer, const DrawTileSprites *dts, int32_t orig_offset, uint32_t newgrf_offset)
{
	std::string line = fmt::format("{} {} {} {} {} {}", consumer, dts->ground.sprite, dts->ground.pal, orig_offset, newgrf_offset, dts->GetSequence().size());
	for (const DrawTileSeqStruct &seq : dts->GetSequence()) {
		line += fmt::format(" [{} {} {} {} {} {} {} {}]", seq.origin.x, seq.origin.y, seq.origin.z, seq.extent.x, seq.extent.y, seq.extent.z, seq.image.sprite, seq.image.pal);
	}
	_definition_draws->push_back(std::move(line));
	_definition_spans.push_back(dts->GetSequence().data());
}
extern "C" void __wrap__Z17DrawCommonTileSeqPK8TileInfoPK15DrawTileSprites18TransparencyOptionijjb(const TileInfo *ti, const DrawTileSprites *dts, TransparencyOption to, int32_t orig_offset, uint32_t newgrf_offset, PaletteID default_palette, bool child_offset_is_unsigned)
{
	if (_definition_draws == nullptr) return __real__Z17DrawCommonTileSeqPK8TileInfoPK15DrawTileSprites18TransparencyOptionijjb(ti, dts, to, orig_offset, newgrf_offset, default_palette, child_offset_is_unsigned);
	RecordDefinitionSequence("map", dts, orig_offset, newgrf_offset);
}
extern "C" void __wrap__Z22DrawCommonTileSeqInGUIiiPK15DrawTileSpritesijjb(int x, int y, const DrawTileSprites *dts, int32_t orig_offset, uint32_t newgrf_offset, PaletteID default_palette, bool child_offset_is_unsigned)
{
	if (_definition_draws == nullptr) return __real__Z22DrawCommonTileSeqInGUIiiPK15DrawTileSpritesijjb(x, y, dts, orig_offset, newgrf_offset, default_palette, child_offset_is_unsigned);
	RecordDefinitionSequence("gui", dts, orig_offset, newgrf_offset);
}
extern "C" void __wrap__Z10DrawSpritejjiiPK9SubSprite9ZoomLevel(SpriteID img, PaletteID pal, int x, int y, const SubSprite *sub, ZoomLevel zoom)
{
	if (_definition_draws == nullptr) return __real__Z10DrawSpritejjiiPK9SubSprite9ZoomLevel(img, pal, x, y, sub, zoom);
	_definition_draws->push_back(fmt::format("gui-sprite {} {}", img, pal));
}
extern "C" void __wrap__Z16DrawGroundSpritejjPK9SubSpriteii(SpriteID image, PaletteID pal, const SubSprite *sub, int extra_offs_x, int extra_offs_y)
{
	if (_definition_draws == nullptr) return __real__Z16DrawGroundSpritejjPK9SubSpriteii(image, pal, sub, extra_offs_x, extra_offs_y);
	_definition_draws->push_back(fmt::format("map-ground {} {}", image, pal));
}

static uint32_t StationDefinitionID()
{
	return uint32_t('S') | uint32_t('4') << 8 | uint32_t('8') << 16 | uint32_t('4') << 24;
}
/* Full loading frees failed specs. These production-entry observations retain the
 * original ByteReader frame to distinguish partial mutations before that cleanup. */
static void StationDefinitionPartialReads()
{
	FixtureGRFFile file; file.grf_version = 8;
	AutoRestoreBackup current(_cur_gps.grffile, static_cast<GRFFile *>(&file));
	AutoRestoreBackup skip(_cur_gps.skip_sprites, 0);
	auto read = [&](GrfSpecFeature feature, uint32_t first, uint32_t last, int property, std::initializer_list<uint8_t> data) {
		const std::span<const uint8_t> bytes{data.begin(), data.size()};
		const ChangeInfoFixtureResult read = feature == GSF_STATIONS ? ChangeInfoFixture<GSF_STATIONS>(GLS_ACTIVATION, first, last, property, bytes) : ChangeInfoFixture<GSF_ROADSTOPS>(GLS_ACTIVATION, first, last, property, bytes);
		fmt::print(stderr, "STCMD definitions-partial {} {} {} {} {} {}\n", to_underlying(feature), property, first, read.result, read.bounds, read.remaining);
		return read.bounds;
	};
	StationNeed(read(GSF_STATIONS, 0, 1, 8, {'D', 'F'}) && file.stations[0] != nullptr, __LINE__);
	StationNeed(!read(GSF_STATIONS, 0, 1, 8, {'D', 'F', 'L', 'T'}), __LINE__);
	StationNeed(read(GSF_STATIONS, 0, 1, 0x16, {7}) && file.stations[0]->animation.frames == 7, __LINE__);
	StationNeed(read(GSF_STATIONS, 0, 1, 0x20, {3, 4, 5}), __LINE__);
	StationNeed(file.stations[0]->bridgeable_info.size() == 3 && file.stations[0]->bridgeable_info[1].height == 5 && file.stations[0]->bridgeable_info[2].height == 0, __LINE__);
	StationNeed(read(GSF_STATIONS, 0, 1, 9, {2, 1, 0}) && file.stations[0]->renderdata.size() == 1, __LINE__);
	StationNeed(read(GSF_STATIONS, 0, 1, 0x1A, {2, 1, 1, 0}) && file.stations[0]->renderdata.size() == 1, __LINE__);
	StationNeed(read(GSF_STATIONS, 0, 1, 0x0E, {2, 2, 0, 1, 2}) && FixtureStationLayoutCount(*file.stations[0]) == 0, __LINE__);
	StationNeed(!read(GSF_STATIONS, 1, 2, 0x16, {4, 0}), __LINE__);
	StationNeed(!read(GSF_ROADSTOPS, 1, 2, 0x0E, {4, 0}), __LINE__);
	StationNeed(read(GSF_ROADSTOPS, 0, 1, 8, {'D', 'F'}) && file.roadstops[0] != nullptr, __LINE__);
	StationNeed(!read(GSF_ROADSTOPS, 0, 1, 8, {'D', 'F', 'L', 'T'}), __LINE__);
	StationNeed(read(GSF_ROADSTOPS, 0, 1, 0x15, {23}) && file.roadstops[0]->build_cost_multiplier == 23 && file.roadstops[0]->clear_cost_multiplier == 16, __LINE__);
	StationNeed(read(GSF_ROADSTOPS, 0, 1, 0x13, {7, 4, 5, 6}) && file.roadstops[0]->bridgeable_info[2].height == 6, __LINE__);
	StationNeed(!read(GSF_ROADSTOPS, 0, 2, 0xFE, {99}), __LINE__);
	BadgeID badge = FixtureGetOrCreateBadge("owner484/partial");
	BadgeID skipped = FixtureGetOrCreateBadge("owner484/skipped");
	FixtureAssign(file.badge_list, {badge, skipped});
	StationNeed(!read(GSF_ROADSTOPS, 1, 2, 0x16, {1, 0, 1, 0}) && !GetBadge(skipped)->features.Test(GSF_ROADSTOPS), __LINE__);
	StationNeed(read(GSF_STATIONS, 0, 1, 0x1F, {2, 0, 0, 0}) && file.stations[0]->badges.empty() && GetBadge(badge)->features.Test(GSF_STATIONS), __LINE__);
	StationNeed(read(GSF_ROADSTOPS, 0, 1, 0x16, {2, 0, 0, 0}) && file.roadstops[0]->badges.empty() && GetBadge(badge)->features.Test(GSF_ROADSTOPS), __LINE__);
	StationNeed(read(GSF_STATIONS, 0, 1, 9, {2, 1, 0, 0, 0, 5, 6}) && file.stations[0]->renderdata[0].ground.sprite == 1 && file.stations[0]->renderdata[0].seq.empty(), __LINE__);
	fmt::print(stderr, "STCMD definitions-partial-state {} {} {} {}\n", file.stations[0]->animation.frames, file.stations[0]->renderdata[0].seq.size(), file.stations[0]->bridgeable_info[1].height, file.roadstops[0]->bridgeable_info[2].height);
}
static void StationDefinitionMissing()
{
	uint count = 0;
	for (BaseStation *st : BaseStation::Iterate()) {
		if (!FIXTURE_NAME(st).starts_with("Definitions ")) continue;
		for (const auto &slot : FIXTURE_FIELD(st, speclist)) if (slot.grfid != 0) {
			StationNeed(slot.spec == nullptr && slot.grfid == StationDefinitionID(), __LINE__);
			fmt::print(stderr, "STCMD definitions-identity missing-rail {} {} {}\n", st->index.base(), slot.grfid, slot.localidx);
		}
		for (const auto &slot : FIXTURE_FIELD(st, roadstop_speclist)) if (slot.grfid != 0) {
			StationNeed(slot.spec == nullptr && slot.grfid == StationDefinitionID(), __LINE__);
			fmt::print(stderr, "STCMD definitions-identity missing-road {} {} {}\n", st->index.base(), slot.grfid, slot.localidx);
		}
		StationNeed(FIXTURE_FIELD(st, cached_anim_triggers).None() && FIXTURE_FIELD(st, cached_cargo_triggers) == 0 && FIXTURE_FIELD(st, cached_roadstop_anim_triggers).None() && FIXTURE_FIELD(st, cached_roadstop_cargo_triggers) == 0, __LINE__);
		if (FIXTURE_NAME(st) == "Definitions station") {
			FixtureStationSpec spec{};
			auto next = AllocateSpecToStation(&spec, st);
			StationNeed(next.has_value() && *next == 3, __LINE__);
		}
		++count;
	}
	StationNeed(count == 4, __LINE__);
	fmt::print(stderr, "STCMD definitions-missing {} preserved no-reuse\n", count);
}
static void StationDefinitionLoad(std::string_view folder)
{
	StationDefinitionPartialReads();
	SetRandomSeed(0x48400001);
	ClearGRFConfigList(_grfconfig);
	for (const char *name : {"stations", "broken-station", "broken-road", "invalid-layout"}) {
		auto config = FixtureMakeGRFConfig(std::string(folder) + "/" + name + ".grf");
		StationNeed(FillGRFDetails(*config, false, NO_DIRECTORY), __LINE__);
		config->flags.Reset(GRFConfigFlag::InitOnly);
		FixtureAppend(_grfconfig, std::move(config));
	}
	ReloadNewGRFData();
}

static void StationDefinitionFixture(TileIndex origin, DoCommandFlags test, DoCommandFlags exec, bool reload)
{
	const auto id = StationDefinitionID();
	const GRFFile *file = GetFileByGRFID(id);
	StationNeed(file != nullptr && GetGRFConfig(id)->status == GCS_ACTIVATED, __LINE__);
	const StationSpec *rail = StationClass::GetByGrf(id, 0), *extra = StationClass::GetByGrf(id, 1), *way = StationClass::GetByGrf(id, 2);
	const RoadStopSpec *road = RoadStopClass::GetByGrf(id, 0), *roadway = RoadStopClass::GetByGrf(id, 1);
	StationNeed(rail != nullptr && extra != nullptr && way != nullptr && road != nullptr && roadway != nullptr, __LINE__);
	StationNeed(StationClass::GetClassCount() == 5 && StationClass::GetUIClassCount() == 4 && RoadStopClass::GetClassCount() == 5, __LINE__);
	StationNeed(StationClass::Get(rail->class_index)->GetSpecCount() == 2 && rail->index == (FixtureGetParam(*file, 0) != 0 ? 1 : 0) && extra->index == (FixtureGetParam(*file, 0) != 0 ? 0 : 1) && IsWaypointClass(*StationClass::Get(way->class_index)) && IsWaypointClass(*RoadStopClass::Get(roadway->class_index)), __LINE__);
	StationNeed(GetString(rail->name) == "Station 484" && GetString(StationClass::Get(rail->class_index)->name) == "Class 484" && GetString(road->name) == "Road stop 484" && GetString(RoadStopClass::Get(road->class_index)->name) == "Road class 484", __LINE__);
	for (uint32_t broken : {uint32_t('B') | uint32_t('4') << 8 | uint32_t('8') << 16 | uint32_t('4') << 24, uint32_t('R') | uint32_t('4') << 8 | uint32_t('8') << 16 | uint32_t('4') << 24}) {
		const GRFConfig *config = GetGRFConfig(broken);
		StationNeed(config != nullptr && config->status == GCS_DISABLED && config->errors.size() == 1 && config->errors.front().message == STR_NEWGRF_ERROR_READ_BOUNDS, __LINE__);
	}
	const GRFConfig *invalid = GetGRFConfig(uint32_t('L') | uint32_t('4') << 8 | uint32_t('8') << 16 | uint32_t('4') << 24);
	StationNeed(invalid != nullptr && invalid->status == GCS_DISABLED && invalid->errors.size() == 1 && invalid->errors.front().message == STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT, __LINE__);
	fmt::print(stderr, "STCMD definitions-malformed real-file read-bounds\n");
	StationNeed(StationClass::Get(static_cast<StationClassID>(2))->name == STR_UNDEFINED && RoadStopClass::Get(static_cast<RoadStopClassID>(2))->name == STR_UNDEFINED, __LINE__);
	fmt::print(stderr, "STCMD definitions-registry {} {} {} {} {}\n", rail->class_index, way->class_index, road->class_index, roadway->class_index, StationClass::Get(STAT_CLASS_DFLT)->GetSpecCount());
	StationNeed(rail->renderdata.size() == 2 && extra->renderdata.empty() && std::ranges::equal(FixtureStationLayout(*rail, GetStationLayoutKey(1, 2)), std::vector<uint8_t>{0, 2}) && FixtureStationLayoutsEqual(*extra, *rail), __LINE__);
	StationNeed(rail->renderdata[0].ground.sprite == 1 && rail->renderdata[0].seq.size() == 1, __LINE__);
	const auto &sequence = rail->renderdata[0].seq[0];
	StationNeed(sequence.origin.x == 1 && sequence.origin.y == 2 && sequence.origin.z == 3 && sequence.extent.x == 4 && sequence.extent.y == 5 && sequence.extent.z == 6 && sequence.image.sprite == 2, __LINE__);
	StationNeed(way->renderdata.size() == 2 && way->renderdata[0].ground.sprite == 1 && way->renderdata[1].ground.sprite == 2, __LINE__);
	/* The property badge, then the file's own badge, which FinaliseBadges adds to every spec of the file. */
	StationNeed(rail->badges.size() == 2 && std::ranges::equal(road->badges, rail->badges) && GetBadge(rail->badges[0])->features.Test(GSF_STATIONS) && GetBadge(rail->badges[0])->features.Test(GSF_ROADSTOPS), __LINE__);
	const Badge *file_badge = FixtureGetBadgeByLabel("newgrf/53343834");
	StationNeed(file_badge != nullptr && rail->badges[1] == file_badge->index && file_badge->features.Test(GSF_STATIONS) && file_badge->features.Test(GSF_ROADSTOPS), __LINE__);
	for (const auto &[label, badges] : {std::pair{"rail", std::span<const BadgeID>(rail->badges)}, std::pair{"extra", std::span<const BadgeID>(extra->badges)}, std::pair{"way", std::span<const BadgeID>(way->badges)}, std::pair{"road", std::span<const BadgeID>(road->badges)}, std::pair{"roadway", std::span<const BadgeID>(roadway->badges)}}) {
		StationNeed(!badges.empty() && badges.back() == file_badge->index, __LINE__);
		std::string list;
		for (BadgeID badge : badges) list += fmt::format(" {}", badge.base());
		fmt::print(stderr, "STCMD definitions-badges {}{}\n", label, list);
	}
	/* AddBadgeToSpecs visits the file's vectors, so unpublished specs get the badge too. */
	for (size_t i = 0; i < file->stations.size(); i++) {
		const StationSpec *spec = std::to_address(file->stations[i]);
		if (spec == nullptr) continue;
		StationNeed(!spec->badges.empty() && spec->badges.back() == file_badge->index, __LINE__);
	}
	for (size_t i = 0; i < file->roadstops.size(); i++) {
		const RoadStopSpec *spec = std::to_address(file->roadstops[i]);
		if (spec == nullptr) continue;
		StationNeed(!spec->badges.empty() && spec->badges.back() == file_badge->index, __LINE__);
	}
	fmt::print(stderr, "STCMD definitions-badges-file {} {}\n", file->stations.size(), file->roadstops.size());
	StationNeed(rail->bridgeable_info.size() == 3 && rail->bridgeable_info[2].height == 6 && rail->bridgeable_info[1].disallowed_pillars.base() == 2 && road->bridgeable_info[5].height == 6, __LINE__);
	/* Properties 13 and 14 carry seven tiles each: the sixth is the last stored, the seventh is read and discarded, and the cost property after it reads its own bytes. */
	StationNeed(road->bridgeable_info[5].disallowed_pillars.base() == 6 && road->build_cost_multiplier == 0x20 && road->clear_cost_multiplier == 0x18, __LINE__);
	fmt::print(stderr, "STCMD definitions-layout {} {} {} {} {}\n", rail->renderdata.size(), extra->renderdata.size(), rail->tileflags[0].base(), rail->tileflags[1].base(), rail->bridgeable_info[2].height);
	/* Property 09's four zero bytes take the original layout of the tile: the second of the rail spec's three. */
	{
		const NewGRFSpriteLayout &taken = rail->renderdata[1];
		const DrawTileSprites *original = GetStationTileLayout(StationType::Rail, 1);
		const std::span<const DrawTileSeqStruct> sequence = original->GetSequence();
		StationNeed(taken.consistent_max_offset == UINT16_MAX && taken.ground.sprite == original->ground.sprite && taken.ground.pal == original->ground.pal && !sequence.empty() && taken.seq.size() == sequence.size(), __LINE__);
		for (size_t i = 0; i < sequence.size(); i++) {
			const DrawTileSeqStruct &a = taken.seq[i], &b = sequence[i];
			StationNeed(a.origin.x == b.origin.x && a.origin.y == b.origin.y && a.origin.z == b.origin.z && a.extent.x == b.extent.x && a.extent.y == b.extent.y && a.extent.z == b.extent.z && a.offset.x == b.offset.x && a.offset.y == b.offset.y && a.offset.z == b.offset.z && a.image.sprite == b.image.sprite && a.image.pal == b.image.pal, __LINE__);
		}
		fmt::print(stderr, "STCMD definitions-original-layout {} {} {}\n", taken.ground.sprite, taken.ground.pal, taken.seq.size());
	}
	/* Property 0A copies each layout whole: the copy's sequence and registers are its own, with the source's modifiers. */
	{
		const StationSpec *registered = &*file->stations[3], *copy = &*file->stations[4];
		StationNeed(registered->renderdata.size() == 2 && copy->renderdata.size() == 2, __LINE__);
		for (size_t i = 0; i < 2; i++) {
			const NewGRFSpriteLayout &source = registered->renderdata[i], &copied = copy->renderdata[i];
			StationNeed(source.registers.size() == 2 && source.registers[1].flags == TLF_SPRITE && source.registers[1].sprite == 0x42, __LINE__);
			StationNeed(!copied.seq.empty() && !copied.registers.empty() && copied.seq.begin() != source.seq.begin() && copied.registers.begin() != source.registers.begin(), __LINE__);
			StationNeed(copied.registers.size() == source.registers.size() && copied.registers[1].flags == source.registers[1].flags && copied.registers[1].sprite == source.registers[1].sprite && copied.seq[0].image.sprite == source.seq[0].image.sprite, __LINE__);
			fmt::print(stderr, "STCMD definitions-copied-layout {} {} {} {}\n", i, copied.seq.size(), copied.registers.size(), copied.consistent_max_offset);
		}
	}
	Station *station = nullptr, *stop = nullptr;
	Waypoint *waypoint = nullptr, *roadpoint = nullptr;
	if (!reload) {
		auto at = [origin](uint x, uint y) { return origin + TileDiffXY(x, y); };
		auto checked = [](const char *label, CommandCost cost) { StationCost(label, cost); StationNeed(cost.Succeeded(), __LINE__); return cost.GetCost(); };
		auto build = [&](DoCommandFlags flags, TileIndex tile, const StationSpec *spec, StationID join) { return Command<CMD_BUILD_RAIL_STATION>::Do(flags, tile, RAILTYPE_RAIL, AXIS_X, 1, 2, spec->class_index, spec->index, join, true); };
		auto price = checked("definition-rail-test", build(test, at(2, 2), rail, NEW_STATION));
		StationNeed(price == checked("definition-rail-exec", build(exec, at(2, 2), rail, NEW_STATION)), __LINE__);
		station = Station::GetByTile(at(2, 2)); FixtureSetName(station, "Definitions station");
		checked("definition-second", build(exec, at(2, 3), extra, station->index));
		checked("definition-same-new-slot", build(exec, at(2, 4), rail, station->index));
		StationNeed(GetCustomStationSpecIndex(at(2, 4)) == 3, __LINE__);
		checked("definition-remove-middle", Command<CMD_REMOVE_FROM_RAIL_STATION>::Do(exec, at(2, 3), at(3, 3), true));
		checked("definition-reuse", build(exec, at(2, 5), extra, station->index));
		StationNeed(GetCustomStationSpecIndex(at(2, 5)) == 2, __LINE__);
		checked("definition-remove-high", Command<CMD_REMOVE_FROM_RAIL_STATION>::Do(exec, at(2, 4), at(3, 4), true));
		StationNeed(FIXTURE_FIELD(station, speclist).size() == 3, __LINE__);
		checked("definition-way-track", Command<CMD_BUILD_SINGLE_RAIL>::Do(exec, at(8, 2), RAILTYPE_RAIL, TRACK_X, false));
		auto build_way = [&](DoCommandFlags flags) { return Command<CMD_BUILD_RAIL_WAYPOINT>::Do(flags, at(8, 2), AXIS_X, 1, 1, way->class_index, way->index, NEW_STATION, true); };
		price = checked("definition-way-test", build_way(test)); StationNeed(price == checked("definition-way-exec", build_way(exec)), __LINE__);
		waypoint = Waypoint::GetByTile(at(8, 2)); FixtureSetName(waypoint, "Definitions waypoint");
		/* A two-tile waypoint of the spec's custom layout for two platforms of one tile, whose pieces differ from the default ones (2, 0),
		 * under a bridge that the spec allows above the custom pieces 0 and 6 but not above piece 2. The bridge check reads the pieces of the
		 * same layout: three platforms, which have no custom layout, take the default pieces (0, 2, 0) and fail under the bridge. */
		for (uint y : {2, 3, 4}) checked("definition-way-long-track", Command<CMD_BUILD_SINGLE_RAIL>::Do(exec, at(20, y), RAILTYPE_RAIL, TRACK_X, false));
		checked("definition-way-long-bridge", Command<CMD_BUILD_BRIDGE>::Do(exec, at(20, 5), at(20, 1), TRANSPORT_RAIL, BridgeType{0}, RAILTYPE_RAIL));
		StationNeed(way->bridgeable_info.size() == 7 && way->bridgeable_info[0].height == 1 && way->bridgeable_info[2].height == 0 && way->bridgeable_info[6].height == 1, __LINE__);
		const CommandCost default_pieces = Command<CMD_BUILD_RAIL_WAYPOINT>::Do(test, at(20, 2), AXIS_X, 1, 3, way->class_index, way->index, NEW_STATION, true);
		StationCost("definition-way-default-pieces", default_pieces);
		StationNeed(default_pieces.Failed() && default_pieces.GetErrorMessage() == STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST, __LINE__);
		checked("definition-way-long", Command<CMD_BUILD_RAIL_WAYPOINT>::Do(exec, at(20, 2), AXIS_X, 1, 2, way->class_index, way->index, NEW_STATION, true));
		StationNeed(GetStationGfx(at(20, 2)) == 0 && GetStationGfx(at(20, 3)) == 6, __LINE__);
		fmt::print(stderr, "STCMD definitions-way-layout {} {}\n", GetStationGfx(at(20, 2)), GetStationGfx(at(20, 3)));
		auto build_stop = [&](DoCommandFlags flags) { return Command<CMD_BUILD_ROAD_STOP>::Do(flags, at(12, 2), 1, 1, RoadStopType::Bus, false, DIAGDIR_NE, ROADTYPE_ROAD, road->class_index, road->index, NEW_STATION, true); };
		price = checked("definition-road-test", build_stop(test)); StationNeed(price == checked("definition-road-exec", build_stop(exec)), __LINE__);
		stop = Station::GetByTile(at(12, 2)); FixtureSetName(stop, "Definitions stop");
		/* RoadStopSpec::GetClearCost with the clear multiplier the file loads (property 0x15), not the
		 * default 16. The removal is tested only, so the stop stays for the lines below. */
		StationNeed(road->clear_cost_multiplier != 16, __LINE__);
		checked("definition-road-clear", Command<CMD_REMOVE_ROAD_STOP>::Do(test, at(12, 2), 1, 1, RoadStopType::Bus, false));
		checked("definition-road-track", Command<CMD_BUILD_ROAD>::Do(exec, at(16, 2), ROAD_X, ROADTYPE_ROAD, DRD_NONE, TownID::Invalid()));
		auto build_roadway = [&](DoCommandFlags flags) { return Command<CMD_BUILD_ROAD_WAYPOINT>::Do(flags, at(16, 2), AXIS_X, 1, 1, roadway->class_index, roadway->index, NEW_STATION, true); };
		price = checked("definition-roadway-test", build_roadway(test)); StationNeed(price == checked("definition-roadway-exec", build_roadway(exec)), __LINE__);
		roadpoint = Waypoint::GetByTile(at(16, 2)); FixtureSetName(roadpoint, "Definitions roadpoint");
	} else {
		for (Station *st : Station::Iterate()) {
			if (FIXTURE_NAME(st) == "Definitions station") station = st;
			if (FIXTURE_NAME(st) == "Definitions stop") stop = st;
		}
		for (Waypoint *wp : Waypoint::Iterate()) {
			if (FIXTURE_NAME(wp) == "Definitions waypoint") waypoint = wp;
			if (FIXTURE_NAME(wp) == "Definitions roadpoint") roadpoint = wp;
		}
	}
	StationNeed(station != nullptr && stop != nullptr && waypoint != nullptr && roadpoint != nullptr, __LINE__);
	for (BaseStation *st : {static_cast<BaseStation *>(station), static_cast<BaseStation *>(waypoint)}) {
		for (const auto &slot : FIXTURE_FIELD(st, speclist)) if (slot.grfid != 0) {
			StationNeed(slot.spec == StationClass::GetByGrf(slot.grfid, slot.localidx), __LINE__);
			fmt::print(stderr, "STCMD definitions-identity rail {} {} {} {} {} {}\n", st->index.base(), slot.grfid, slot.localidx, slot.spec->index, FIXTURE_FIELD(st, cached_anim_triggers).base(), FIXTURE_FIELD(st, cached_cargo_triggers));
		}
	}
	for (BaseStation *st : {static_cast<BaseStation *>(stop), static_cast<BaseStation *>(roadpoint)}) {
		for (const auto &slot : FIXTURE_FIELD(st, roadstop_speclist)) if (slot.grfid != 0) {
			StationNeed(slot.spec == RoadStopClass::GetByGrf(slot.grfid, slot.localidx), __LINE__);
			fmt::print(stderr, "STCMD definitions-identity road {} {} {} {} {} {}\n", st->index.base(), slot.grfid, slot.localidx, slot.spec->index, FIXTURE_FIELD(st, cached_roadstop_anim_triggers).base(), FIXTURE_FIELD(st, cached_roadstop_cargo_triggers));
		}
	}
	uint occupied = 0;
	for (TileIndex tile : Map::Iterate()) {
		if (!IsTileType(tile, MP_STATION)) continue;
		if (GetStationIndex(tile) != station->index && GetStationIndex(tile) != waypoint->index && GetStationIndex(tile) != stop->index && GetStationIndex(tile) != roadpoint->index) continue;
		++occupied;
		fmt::print(stderr, "STCMD definitions-occupied {} {} {}\n", tile.base(), to_underlying(GetStationType(tile)), HasStationTileRail(tile) ? GetCustomStationSpecIndex(tile) : GetCustomRoadStopSpecIndex(tile));
	}
	StationNeed(occupied == 7, __LINE__);
	/* Both drawing consumers draw the rail spec's custom layout 0: its ground and its one-sprite sequence, through a
	 * span over the layout's own storage. The map draws the station's first rail tile, of gfx 0; the GUI tile 2 is past the spec's two
	 * layouts, so it takes the layout of its axis. */
	{
		const NewGRFSpriteLayout &custom = rail->renderdata[0];
		const DrawTileSeqStruct *stored = std::to_address(custom.seq.begin());
		const TileIndex drawn = FIXTURE_FIELD(station, train_station).tile;
		StationNeed(GetStationIndex(drawn) == station->index && GetStationGfx(drawn) == 0 && FIXTURE_FIELD(station, speclist)[GetCustomStationSpecIndex(drawn)].spec == rail, __LINE__);
		std::vector<std::string> draws;
		_definition_spans.clear();
		_definition_draws = &draws;
		TileInfo ti{};
		ti.x = TileX(drawn) * TILE_SIZE; ti.y = TileY(drawn) * TILE_SIZE; ti.z = 0; ti.tileh = GetTileSlope(drawn); ti.tile = drawn;
		DrawTile_Station(&ti);
		const bool gui_drawn = DrawStationTile(0, 0, RAILTYPE_RAIL, AXIS_X, rail->class_index, rail->index);
		_definition_draws = nullptr;
		/* One sequence from each consumer, each a span over the stored sequence, with the stored sprite. */
		const std::string sequence = fmt::format(" 1 [1 2 3 4 5 6 {} {}]", custom.seq[0].image.sprite, custom.seq[0].image.pal);
		std::vector<std::string> sequences;
		for (const std::string &line : draws) {
			if (line.starts_with("map ") || line.starts_with("gui ")) sequences.push_back(line);
			fmt::print(stderr, "STCMD definitions-draw {}\n", line);
		}
		StationNeed(gui_drawn && sequences.size() == 2 && sequences[0].starts_with("map ") && sequences[1].starts_with("gui "), __LINE__);
		StationNeed(sequences[0].ends_with(sequence) && sequences[1].ends_with(sequence), __LINE__);
		StationNeed(_definition_spans.size() == 2 && _definition_spans[0] == stored && _definition_spans[1] == stored, __LINE__);
	}
	StationResolverObject rail_query(rail, station, FIXTURE_FIELD(station, train_station).tile);
	RoadStopResolverObject road_query(road, stop, FIXTURE_FIELD(stop, bus_stops)->xy, ROADTYPE_ROAD, StationType::Bus, 0);
	for (CargoType cargo : {CargoGRFFileProps::SG_DEFAULT, CargoType{0}}) {
		rail_query.root_spritegroup = FixtureGetSpriteGroup(*rail, cargo);
		road_query.root_spritegroup = FixtureGetSpriteGroup(*road, cargo);
		auto r = rail_query.ResolveCallback({}), b = road_query.ResolveCallback({});
		StationNeed(r == (cargo == 0 ? 0x402 : 0x400) && r == b, __LINE__);
		fmt::print(stderr, "STCMD definitions-callbacks {} {} {}\n", cargo, r, b);
	}
	TriggerStationRandomisation(station, FIXTURE_FIELD(station, train_station).tile, StationRandomTrigger::NewCargo, 0);
	TriggerRoadStopRandomisation(stop, FIXTURE_FIELD(stop, bus_stops)->xy, StationRandomTrigger::NewCargo, 0);
	fmt::print(stderr, "STCMD definitions-rng {} {} {} {} {}\n", reload, _random.state[0], _random.state[1], FIXTURE_FIELD(station, waiting_random_triggers).base(), FIXTURE_FIELD(stop, waiting_random_triggers).base());
}
