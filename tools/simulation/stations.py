"""Station service evidence from the existing road/CAPY reference preparation."""

import hashlib
import re
import struct
import subprocess
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import NotRequired, cast

from . import core, economy
from .console_adapter import prepared_console
from .core import ROOT, SNAPSHOT_TICKS, decode_element, field_spans, read_save
from .play_saves import DISTRIBUTIONS

PREPARE_ORDER = 5
PREFIX = "normal[0]/"
VEHICLE = "roadveh[0]/common[0]/"
CARGODIST = ("cargodist", "stale-refresh", "stale-restrict", "stale-release")
# LinkRefresher/IncreaseStats branches (vehicle/visits.rs) reached by real arrivals,
# departures, full-load waits and stale-link refreshes in these inputs.
VISIT_ROUTES = ["arrival_stats", "full_load_random", "full_load_refresh"]
VISIT_WITNESSES = {
    "manual": VISIT_ROUTES + ["refresh", "seen_hop", "stats"],
    "cargodist": VISIT_ROUTES + ["refresh", "seen_hop", "stats"],
    "full-gradual": ["full_load_random", "full_load_refresh", "refresh", "stats"],
    "stale-refresh": ["refresh", "seen_hop", "stats"],
}


class Scenario(economy.Scenario):
    station_service: NotRequired[str]
    station_commands: NotRequired[str]
    station_definition_dir: NotRequired[str]


def game_environment(scenario: Scenario) -> Mapping[str, str]:
    witnessed = (
        scenario.get("station_service") or scenario.get("station_commands")
    ) and scenario.get("witnesses")
    return core.WITNESS_ENVIRONMENT if witnessed else {}


def scenarios(soak: bool) -> list[Scenario]:
    cases: list[Scenario] = (
        [
            {
                "name": "stations-cargo-rating",
                "kind": "save",
                "save": str(ROOT / "migration/saves/padhattan-ridge-2000.sav"),
                "engines": "cargo-rating-reload",
                "short_checkpoint": True,
                "ticks": 1,
            }
        ]
        + [
            {
                "name": f"stations-{mode}",
                "kind": "save",
                "save": str(ROOT / "migration/saves/grok-159-001.sav"),
                "console": DISTRIBUTIONS[
                    "cargodist" if mode in CARGODIST else "manual"
                ],
                "economy": "cargodist"
                if mode in CARGODIST
                else "stockpile"
                if mode in ("acceptance-loss", "full-gradual", "loading-context")
                else "manual",
                "station_service": mode,
                "ticks": 1
                if mode == "loading-context"
                else 32
                if mode == "acceptance-loss"
                else (8 if soak else 4) * SNAPSHOT_TICKS,
                "snapshot_minimum": 0
                if mode in ("acceptance-loss", "loading-context")
                else 2,
            }
            for mode in (
                "manual",
                "cargodist",
                "acceptance-loss",
                "full-gradual",
                "loading-context",
                "rating-expire",
                "rating-cap",
                "stale-refresh",
                "stale-remove",
                "stale-restrict",
                "stale-release",
            )
        ]
        + [
            {
                "name": "stations-airport-" + mode,
                "kind": "save",
                "save": str(ROOT / "migration/saves/road-crossing.sav"),
                "station_commands": "airport-" + mode,
                "ticks": 512,
                "short_checkpoint": True,
            }
            for mode in ("definitions", "definitions-reload")
        ]
        + [
            {
                "name": "stations-commands-" + mode,
                "kind": "save",
                "save": str(ROOT / "migration/saves/road-crossing.sav"),
                "station_commands": mode,
                "ticks": 1,
                "short_checkpoint": True,
            }
            for mode in (
                "definitions",
                "definitions-reload",
                "definitions-reordered",
                "definitions-missing",
                "commands",
                "linkgraph",
                "reload",
                "removed-destination",
                "map-edges",
                "railtype-63",
                "road-stops",
                "road-stops-reload",
                "waypoints",
                "waypoints-reload",
                "resolver",
                "resolver-reload",
                "airport",
                "airport-reload",
                "catchment",
                "catchment-reload",
                "spatial602",
                "spatial602-reload",
                "owner562-names",
                "owner562-names-reload",
                "owner562-arctic",
                "owner562-arctic-reload",
                "owner562-tropic",
                "owner562-tropic-reload",
                "owner562-delete",
                "owner562-delete-reload",
            )
        ]
    )
    return cases


def prepare(
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: core.Result,
) -> Scenario:
    if "station_commands" in scenario:
        return prepare_commands(scenario, binaries, builds, out, timeout, env, result)
    if "station_service" not in scenario:
        return scenario
    original = read_save(Path(scenario["save"]))
    source = Path(scenario["save"]).read_bytes()
    data = bytearray(source)
    patches: list[tuple[str, int, str, int]] = []

    def patch(cid: str, index: int, field: str, value: int) -> None:
        chunk = original[cid]
        body = dict(chunk["elements"])[index]
        # Every patched chunk is a table with a header.
        header = cast(list[core.Field], chunk["header"])
        begin, end, kind = field_spans(body, header)[field]
        if source.count(body, *chunk["span"]) != 1:
            raise RuntimeError("ambiguous station input row")
        encoded = struct.pack(core.FILE_TYPES[kind & 15][0], value)
        if len(encoded) != end - begin:
            raise RuntimeError("station patch width mismatch")
        start = source.index(body, *chunk["span"]) + begin
        data[start : start + len(encoded)] = encoded
        patches.append((cid, index, field, value))

    findings = core.findings(result)
    mode = scenario["station_service"]
    stations = core.rows(original, "STNN")
    if not any(row.get(PREFIX + "loading_vehicles") for row in stations.values()):
        raise RuntimeError("station input lacks a real active loading queue")
    if mode in ("acceptance-loss", "full-gradual", "loading-context"):
        front = economy.pending(original)
        if front is None:
            raise RuntimeError("station input lacks staged coal unloading")
        vehicle = core.rows(original, "VEHS")[front]
        station = vehicle[VEHICLE + "last_station_visited"]
        cargo = vehicle[VEHICLE + "cargo_type"]
        if mode == "acceptance-loss":
            field = PREFIX + f"goods[{cargo}]/status"
            patch("STNN", station, field, stations[station][field] & ~1)
            # This is a short first-unload checkpoint, before natural acceptance
            # polling can restore acceptance. Preserve the already staged packet.
            date = original["DATE"]
            tick = cast(core.Row, decode_element(date, date["elements"][0][1]))[
                "tick_counter"
            ]
            if (tick + station) % 250 > 217:
                raise RuntimeError("acceptance-loss input is too near a big tick")
        else:
            flags = vehicle[VEHICLE + "current_order.flags"]
            patch(
                "VEHS", front, VEHICLE + "current_order.flags", (flags & ~0x70) | 0x20
            )
            if mode == "loading-context":
                # Modern save fixup accepts this independent last-visited field;
                # the queue stays at the real unloading station. The original
                # resolves the vehicle's station before reservation/unloading.
                alternate = 3
                row = stations[alternate]
                if (
                    alternate == station
                    or row[PREFIX + "base[0]/owner"] != vehicle[VEHICLE + "owner"]
                    or row[PREFIX + f"goods[{cargo}]/status"] & 1
                    or row[PREFIX + "loading_vehicles"]
                    or stations[station][PREFIX + "loading_vehicles"] != (front + 1,)
                    or vehicle[VEHICLE + "load_unload_ticks"] != 1
                ):
                    raise RuntimeError(
                        "loading-context input lacks distinct station witness"
                    )
                patch("VEHS", front, VEHICLE + "last_station_visited", alternate)
        findings["station_front"] = front
        findings["station_target"] = (station, cargo)
    if mode.startswith(("rating-", "stale-")):
        # Stop transport, retaining the real waiting packet at the first rated
        # passenger station. No expected result is changed with this input.
        for index, vehicle in core.rows(original, "VEHS").items():
            if vehicle["type"] == 1:
                patch(
                    "VEHS",
                    index,
                    VEHICLE + "vehstatus",
                    vehicle[VEHICLE + "vehstatus"] | 2,
                )
    if mode.startswith("rating-") or mode == "stale-remove":
        # These manual-distribution witnesses inspect stationary cargo and edge
        # expiry, not completed link jobs. Keep the saved jobs' relative order
        # but defer their joins beyond the whole run so asynchronous reload
        # pauses cannot consume its null-driver iteration budget. Cargodist and
        # stale-refresh retain their live-flow preparation and job coverage.
        delay = (scenario["ticks"] + core.TICKS_PER_DAY - 1) // core.TICKS_PER_DAY + 32
        for index, job in core.rows(original, "LGRJ").items():
            patch("LGRJ", index, "join_date", job["join_date"] + delay)
    if mode.startswith("stale-"):
        date = core.rows(original, "DATE")[0]["economy_date"]
        old = date - 2000
        # Remove/refresh age the whole edge. Restrict ages only the
        # unrestricted update under a fresh restricted one; release the reverse.
        stamps = {"stale-restrict": (old, date), "stale-release": (date, old)}
        unrestricted, restricted = stamps.get(mode, (old, -1))
        edges = 0
        for index, row in core.rows(original, "LGRP").items():
            for field in row:
                if field.endswith("/last_unrestricted_update"):
                    patch("LGRP", index, field, unrestricted)
                    other = field.replace(
                        "last_unrestricted_update", "last_restricted_update"
                    )
                    patch("LGRP", index, other, restricted)
                    edges += 1
        if not edges:
            raise RuntimeError("station input lacks real stale-link edges")
        findings["station_edges"] = (edges, old)
    if mode.startswith("rating-"):
        station = next(
            index
            for index, row in stations.items()
            if row.get(PREFIX + "goods[0]/cargo[0]/second")
            and row[PREFIX + "goods[0]/status"] & 2
        )
        goods = PREFIX + "goods[0]/"
        patch("STNN", station, PREFIX + "base[0]/delete_ctr", 184)
        patch("STNN", station, goods + "time_since_pickup", 254)
        patch("STNN", station, goods + "rating", 1)
        patch("STNN", station, goods + "last_age", 255)
        patch("STNN", station, goods + "last_speed", 1)
        if mode == "rating-cap":
            packet = stations[station][goods + "cargo[0]/second"][0] - 1
            patch("CAPA", packet, "count", 32768)
            patch("STNN", station, goods + "max_waiting_cargo", 32768)
        findings["station_target"] = (station, 0)
    prepared = Path(scenario["save"]).with_name("station-input.sav")
    prepared.write_bytes(data)
    read_save(prepared)
    findings["station_input"] = {
        "reference_sha256": hashlib.sha256(source).hexdigest(),
        "input_sha256": hashlib.sha256(data).hexdigest(),
        "patches": patches,
        "loading_queues": {
            index: row.get(PREFIX + "loading_vehicles", ())
            for index, row in stations.items()
        },
    }
    scenario = {**scenario, "save": str(prepared)}
    if mode not in ("manual", "cargodist"):
        del scenario["economy"]
    commands = [c for c in scenario["console"] if "order.gradual_loading" not in c]
    commands.insert(0, "setting order.gradual_loading 1")
    if mode.startswith("rating-"):
        commands.insert(0, f"setting order.selectgoods {int(mode == 'rating-expire')}")
    return {**scenario, "console": commands}


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if "station_commands" in scenario:
        return check_commands(scenario, run, mode, role, result)
    if "station_service" not in scenario:
        return
    findings = core.findings(result)
    kind = scenario["station_service"]
    findings[f"{mode}_{role}_movement_profile"] = core.branch_witnesses(
        scenario,
        run,
        role,
        "movement",
        ["pixel_z", "road_stop_admit"] if kind == "manual" else [],
    )
    required = {
        "acceptance-loss": ["rejected_delivery"],
        "full-gradual": ["full_load_reserve", "gradual_unload"],
        "manual": ["unload_cargo"],
        "cargodist": ["unload_cargo"],
        "stale-remove": ["stale_remove"],
        "stale-refresh": ["stale_refresh"],
        "stale-restrict": ["stale_restrict"],
        "stale-release": ["stale_release"],
    }.get(kind, [])
    if counts := core.branch_witnesses(scenario, run, role, "station", required):
        findings[f"{mode}_{role}_station_branches"] = counts
    graph_required = {"stale-restrict": ["restrict"], "stale-release": ["release"]}.get(
        kind, []
    )
    core.branch_witnesses(scenario, run, role, "linkgraph", graph_required)
    # Route prediction and link statistics on real station visits.
    visits = VISIT_WITNESSES.get(kind, [])
    if counts := core.branch_witnesses(scenario, run, role, "vehicle_visits", visits):
        findings[f"{mode}_{role}_visit_branches"] = counts
    if not run["snapshots"]:
        return
    saved = [read_save(path) for path in run["snapshots"]]
    before = read_save(Path(scenario["save"]))
    kind = scenario["station_service"]
    if kind.startswith("stale-"):
        count, old = findings["station_edges"]
        updates = [
            value
            for row in core.rows(saved[-1], "LGRP").values()
            for field, value in row.items()
            if field.endswith("/last_unrestricted_update")
        ]
        if kind == "stale-remove" and len(updates) >= count:
            result["problems"].append(f"{mode}/{role}: no stale edge was removed")
        if kind == "stale-refresh" and not any(value > old for value in updates):
            result["problems"].append(f"{mode}/{role}: no stale edge was refreshed")
        findings[f"{mode}_{role}_station_edges"] = (count, len(updates))
        return
    if kind in ("manual", "cargodist"):
        queues = [
            row.get(PREFIX + "loading_vehicles", ())
            for chunks in saved
            for row in core.rows(chunks, "STNN").values()
        ]
        fractions = [
            value
            for chunks in saved
            for row in core.rows(chunks, "STNN").values()
            for field, value in row.items()
            if field.endswith("/amount_fract") and value
        ]
        if mode == "snapshots" and (not any(queues) or not fractions):
            result["problems"].append(
                f"{mode}/{role}: no active queue/fraction witness"
            )
        findings[f"{mode}_{role}_station_queues"] = sum(bool(q) for q in queues)
        return
    station, cargo = findings["station_target"]
    goods = PREFIX + f"goods[{cargo}]/"
    rows = [core.rows(chunks, "STNN")[station] for chunks in saved]
    if kind == "rating-expire":
        if rows[-1][goods + "status"] & 2 or rows[-1][goods + "last_speed"]:
            result["problems"].append(f"{mode}/{role}: rating did not expire")
    elif kind == "rating-cap":
        counts = [
            sum(packet["count"] for packet in core.rows(chunks, "CAPA").values())
            for chunks in (before, saved[-1])
        ]
        if counts[1] >= counts[0]:
            result["problems"].append(f"{mode}/{role}: waiting cargo did not truncate")
        findings[f"{mode}_{role}_packet_counts"] = counts
    else:
        front = findings["station_front"]
        vehicle = core.rows(saved[-1], "VEHS")[front]
        if kind == "full-gradual":
            if vehicle[VEHICLE + "vehicle_flags"] & 1:
                result["problems"].append(
                    f"{mode}/{role}: full load finished while cargo unavailable"
                )
        elif kind == "loading-context":
            initial = core.rows(before, "VEHS")[front]
            actions = vehicle[VEHICLE + "cargo.action_counts"]
            queued = rows[-1][PREFIX + "loading_vehicles"]
            if (
                actions != (0, 0, sum(initial[VEHICLE + "cargo.action_counts"]), 0)
                or vehicle[VEHICLE + "cargo.packets"]
                != initial[VEHICLE + "cargo.packets"]
                or vehicle[VEHICLE + "vehicle_flags"] & 1
                or queued != (front + 1,)
            ):
                result["problems"].append(
                    f"{mode}/{role}: vehicle station did not retain staged cargo/queue"
                )
            findings[f"{mode}_{role}_loading_context"] = {
                "last_station": vehicle[VEHICLE + "last_station_visited"],
                "queue_station": station,
                "action_counts": actions,
                "loading_queue": queued,
            }
        elif not vehicle[VEHICLE + "cargo.action_counts"][2]:
            result["problems"].append(
                f"{mode}/{role}: acceptance loss did not retain staged delivery"
            )


# Station construction (station_cmd.rs): inputs for the unchanged reference
# bodies and Rust command owner. The private tile callbacks need a fixture
# translation unit; the pinned source is included verbatim and its ordinary
# object is replaced only in this executable.
COMMAND_SOURCE = r"""
#include "station_cmd.cpp"
#include "console_internal.h"
#include "vehicle-record-fixture.hpp"
#include "engine-record-fixture.hpp"
#include "grf-file-fixture.hpp"
#include "house-spec-fixture.hpp"
#include "station-spec-fixture.hpp"
#include "airport-spec-fixture.hpp"
#include "cargo-pool-fixture.hpp"
// TYPE_RESERVE_FIXTURE
#include "clear_map.h"
#include "order_cmd.h"
#include "waypoint_cmd.h"
#include "road_cmd.h"
#include "vehicle_cmd.h"
#include "engine_func.h"
#include "newgrf_cargo.h"
#include "saveload/saveload.h"
#include "settings_func.h"
#include "industry_cmd.h"
#include "industry-pool-fixture.hpp"
#include "town_cmd.h"
#include <set>
/** A company's members: the candidate's record, the reference's company. */
#ifdef WITH_RUST
template <class T> static auto &CompanyMembers(T *c) { return c->Record(); }
#else
template <class T> static auto &CompanyMembers(T *c) { return *c; }
#endif
static void StationNeed(bool value, int line) { if (!value) { fmt::print(stderr, "STCMD setup-failure {}\n", line); std::abort(); } }
static void StationCost(const char *label, const CommandCost &cost)
{
	fmt::print(stderr, "STCMD cost {} {} {} {} rng {} {}\n", label, cost.Succeeded(), cost.GetCost(), cost.GetErrorMessage(), _random.state[0], _random.state[1]);
}
static size_t StationPathSize(const RoadVehicle *v)
{
#ifdef WITH_RUST
	return v->PathSize();
#else
	return v->path.size();
#endif
}
static void StationPathPush(RoadVehicle *v, Trackdir trackdir, TileIndex tile)
{
#ifdef WITH_RUST
	v->PathPush(trackdir, tile);
#else
	v->path.emplace_back(trackdir, tile);
#endif
}
/* #354: road stop status and drive-through entries, read through the native API. */
static void StationRoadStops(const char *label)
{
	for (const RoadStop *rs : FixtureRoadStops()) {
		fmt::print(stderr, "STCMD road-stop {} {} {} {}", label, rs->index.base(), rs->xy.base(), rs->status.base());
		if (IsDriveThroughStopTile(rs->xy)) {
			const FixtureEntry east = FixtureStopEntry(rs, DIAGDIR_NE), west = FixtureStopEntry(rs, DIAGDIR_NW);
			fmt::print(stderr, " east {} {} west {} {}", east.length, east.occupied, west.length, west.occupied);
		}
		fmt::print(stderr, "\n");
	}
}
/* Place a stopped fixture vehicle at the tile centre and enter the tile natively. */
static void StationRoadEnter(RoadVehicle *v, TileIndex t, Direction dir, Trackdir td)
{
	FIXTURE_SET(v, Tile, tile, t); FIXTURE_FIELD(v, x_pos) = TileX(t) * TILE_SIZE + 8; FIXTURE_FIELD(v, y_pos) = TileY(t) * TILE_SIZE + 8; FIXTURE_SET(v, Direction, direction, dir);
	FIXTURE_FIELD(v, cur_speed) = 0; FIXTURE_SET(v, VehStatus, vehstatus, FIXTURE_GET(v, VehStatus, vehstatus).Set(VehState::Stopped));
#ifdef WITH_RUST
	v->SetState(td); v->SetFrame(0);
	auto state = [v] { return v->GetState(); };
#else
	v->state = td; v->frame = 0;
	auto state = [v] { return v->state; };
#endif
	v->UpdatePosition();
	auto entered = VehicleEnterTile(v, t, FIXTURE_FIELD(v, x_pos), FIXTURE_FIELD(v, y_pos));
	fmt::print(stderr, "STCMD road-enter {} {} {} {}\n", v->index.base(), t.base(), entered.base(), state());
}
static TileIndex StationPatch()
{
	for (uint y = 8; y + 32 < Map::MaxY(); y += 8) for (uint x = 8; x + 32 < Map::MaxX(); x += 8) {
		TileArea area(TileXY(x, y), 32, 32);
		bool usable = true;
		for (TileIndex t : area) if ((GetTileType(t) != MP_CLEAR && GetTileType(t) != MP_TREES && GetTileType(t) != MP_WATER) || IsBridgeAbove(t) || VehiclesOnTile(t).begin() != VehiclesOnTile(t).end()) usable = false;
		auto height = [x, y](uint xx, uint yy) {
			int d = std::max({int(x) - int(xx), int(xx) - int(x + 32), int(y) - int(yy), int(yy) - int(y + 32), 0});
			return static_cast<uint>(std::clamp<int>(TileHeight(TileXY(xx, yy)), std::max(0, 1 - d), 1 + d));
		};
		/* Preserve live vehicle corner heights so their saved z remains valid. */
		for (const Vehicle *v : Vehicle::Iterate()) {
			if (!v->IsGroundVehicle()) continue;
			uint xx = TileX(FIXTURE_GET(v, Tile, tile)), yy = TileY(FIXTURE_GET(v, Tile, tile));
			for (uint dy = 0; dy < 2; dy++) for (uint dx = 0; dx < 2; dx++) if (height(xx + dx, yy + dy) != TileHeight(TileXY(xx + dx, yy + dy))) usable = false;
		}
		if (!usable) continue;
		/* Clamp a one-level plateau with a valid one-level transition for reload. */
		for (uint yy = 0; yy < Map::SizeY(); yy++) for (uint xx = 0; xx < Map::SizeX(); xx++) SetTileHeight(TileXY(xx, yy), height(xx, yy));
		for (TileIndex t : area) MakeClear(t, CLEAR_GRASS, 3);
		return area.tile;
	}
	StationNeed(false, __LINE__); return INVALID_TILE;
}

/* #410: actual Action2 and association mutations in the default command fixtures.
 * Synthetic GRF groups are process-local; reload first checks missing specs,
 * then explicitly reattaches them. This does not test external GRF loading. */
struct RoadResolverFixture {
	FixtureGRFFile file;
	std::array<FixtureRoadStopSpec, 64> specs;
	std::array<uint16_t, 64> indices;
	RoadStopClassID cls;
	CallbackResultSpriteGroup *one, *empty, *cargo0, *cargo1;
	DeterministicSpriteGroup *purchase;
	RoadResolverFixture(bool waypoint)
	{
		file.grfid = waypoint ? 0x41000002 : 0x41000001; file.grf_version = 8;
		std::vector<CargoLabel> labels; for (CargoType cargo = 0; cargo < NUM_CARGO; cargo++) { file.cargo_map[cargo] = cargo; labels.push_back(CargoSpec::Get(cargo)->label); } FixtureAssign(file.cargo_list, labels);
		cls = waypoint ? ROADSTOP_CLASS_WAYP : ROADSTOP_CLASS_DFLT;
		FixtureCanAllocateGroups(5);
		one = FixtureNew<CallbackResultSpriteGroup>(1); empty = FixtureNew<CallbackResultSpriteGroup>(13); cargo0 = FixtureNew<CallbackResultSpriteGroup>(17); cargo1 = FixtureNew<CallbackResultSpriteGroup>(23);
		purchase = FixtureNew<DeterministicSpriteGroup>(); purchase->size = DSG_SIZE_DWORD; purchase->var_scope = VSG_SCOPE_SELF; purchase->default_result.group = FixtureBase(one);
		for (uint8_t var : {0x40, 0x41, 0x43, 0x44, 0x50}) {
			FixturePush(purchase->adjusts, {.operation = DSGA_OP_RST, .type = DSGA_TYPE_NONE, .variable = var, .and_mask = UINT32_MAX});
			FixturePush(purchase->adjusts, {.operation = DSGA_OP_STO, .type = DSGA_TYPE_NONE, .variable = 0x1A, .and_mask = uint32_t(0x100 + purchase->adjusts.size() / 2)});
		}
		for (uint i = 0; i < specs.size(); i++) {
			auto &spec = specs[i]; spec.grf_prop.grffile = &file; spec.grf_prop.grfid = file.grfid; spec.grf_prop.local_id = i + 256;
			spec.callback_mask.Set(RoadStopCallbackMask::Avail); spec.cargo_triggers = 3; spec.animation.triggers.Set(StationAnimationTrigger::Built);
			FixtureSetSpriteGroup(spec, CargoGRFFileProps::SG_PURCHASE, purchase); FixtureSetSpriteGroup(spec, CargoGRFFileProps::SG_DEFAULT, one);
			FixtureSetSpriteGroup(spec, CargoGRFFileProps::SG_DEFAULT_NA, empty); FixtureSetSpriteGroup(spec, 0, cargo0); FixtureSetSpriteGroup(spec, 1, cargo1);
			indices[i] = RoadStopClass::Get(cls)->GetSpecCount(); spec.class_index = cls; RoadStopClass::Assign(&spec);
		}
	}
};
static RoadResolverFixture &RoadResolverSpecs(bool waypoint)
{
	static RoadResolverFixture stops(false), waypoints(true);
	return waypoint ? waypoints : stops;
}
static void RoadResolverState(const char *label, BaseStation *st)
{
	fmt::print(stderr, "STCMD resolver-state {} {} {} {} {} {} rng {} {}\n", label, st->index.base(), FIXTURE_FIELD(st, roadstop_speclist).size(), FIXTURE_FIELD(st, cached_roadstop_anim_triggers).base(), FIXTURE_FIELD(st, cached_roadstop_cargo_triggers), FIXTURE_FIELD(st, waiting_random_triggers).base(), _random.state[0], _random.state[1]);
	for (size_t i = 0; i < FIXTURE_FIELD(st, roadstop_speclist).size(); i++) { const auto &slot = FIXTURE_FIELD(st, roadstop_speclist)[i]; fmt::print(stderr, "STCMD resolver-slot {} {} {} {} {}\n", label, i, slot.spec != nullptr, slot.grfid, slot.localidx); }
	for (const auto &data : FIXTURE_FIELD(st, custom_roadstop_tile_data)) fmt::print(stderr, "STCMD resolver-tile {} {} {} {} {}\n", label, data.tile.base(), GetCustomRoadStopSpecIndex(data.tile), FixtureRoadStopRandomBits(st, data.tile), FixtureRoadStopAnimationFrame(st, data.tile));
}
static void RoadResolverQueries(BaseStation *st, TileIndex tile, bool waypoint)
{
	auto &f = RoadResolverSpecs(waypoint); auto *spec = &f.specs[0];
	for (BaseStation *owner : {st, static_cast<BaseStation *>(nullptr)}) {
		RoadStopResolverObject ro(spec, owner, tile, ROADTYPE_ROAD, GetStationType(tile), GetStationGfx(tile));
		for (bool incoming : {false, true}) for (uint8_t var : {0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x49, 0x50, 0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6A, 0x6B, 0x7A, 0xF0, 0xFA, 0xFF}) for (uint32_t parameter : {0U, 1U, 0x101U, 0xFFU}) {
			if (owner == nullptr && (var == 0x49 || var == 0x66 || var == 0x68 || var == 0x6B)) continue;
			bool available = incoming; auto value = ro.roadstop_scope.GetVariable(var, parameter, available);
			fmt::print(stderr, "STCMD resolver-variable {} {} {} {} {} {} {}\n", waypoint, owner != nullptr, var, parameter, incoming, available, value);
		}
		StationNeed(ro.GetTown() == ro.GetTown(), __LINE__);
		StationNeed(ro.GetScope(VSG_SCOPE_SELF) == &ro.roadstop_scope && ro.GetScope(VSG_SCOPE_PARENT) == ro.GetTown(), __LINE__);
	}
	std::array<int32_t, 5> regs{};
	StationNeed(GetRoadStopCallback(CBID_STATION_AVAILABILITY, 0, 0, spec, nullptr, INVALID_TILE, ROADTYPE_ROAD, GetStationType(tile), 3, regs) == 1, __LINE__);
	StationNeed(regs[0] == 3 && regs[4] == 16, __LINE__);
	fmt::print(stderr, "STCMD resolver-registers {} {} {} {} {} {}\n", waypoint, regs[0], regs[1], regs[2], regs[3], regs[4]);
	auto root = [&] { return GetRoadStopCallback(CBID_STATION_AVAILABILITY, 0, 0, spec, st, tile, INVALID_ROADTYPE, GetStationType(tile), GetStationGfx(tile)); };
	StationNeed(root() == 13, __LINE__);
	if (!waypoint) {
		Station *station = Station::From(st);
		for (CargoType c : {1, 0}) { StationNeed(FixtureCanAllocatePackets(), __LINE__); FIXTURE_NEW_CARGO(station, c).Append(FixtureNewPacket(st->index, 7, Source{FIXTURE_FIELD(st, town)->index, SourceType::Town}), StationID::Invalid()); }
		StationNeed(root() == 17, __LINE__);
		FIXTURE_CARGO(station, 0).Truncate(); StationNeed(root() == 23, __LINE__);
		FIXTURE_CARGO(station, 1).Truncate(); StationNeed(root() == 13, __LINE__);
	}
	FixtureSetSpriteGroup(*spec, CargoGRFFileProps::SG_DEFAULT_NA, nullptr); StationNeed(root() == 1, __LINE__);
	FixtureSetSpriteGroup(*spec, CargoGRFFileProps::SG_DEFAULT_NA, f.empty);
	fmt::print(stderr, "STCMD resolver-roots {} ordered purchase default\n", waypoint);
	/* GetTown of the object GetRoadStopCallback builds: a parent-scope group stores town variable 0x80
	 * in register 0x100, for the live station and for no station at its tile. The station's town is
	 * set apart from the tile's closest town for the two calls, so the two registers differ. */
	FixtureCanAllocateGroups(1);
	auto *parent = FixtureNew<DeterministicSpriteGroup>(); parent->size = DSG_SIZE_DWORD; parent->var_scope = VSG_SCOPE_PARENT; parent->default_result.group = FixtureBase(f.one);
	FixturePush(parent->adjusts, {.operation = DSGA_OP_RST, .type = DSGA_TYPE_NONE, .variable = 0x80, .and_mask = UINT32_MAX});
	FixturePush(parent->adjusts, {.operation = DSGA_OP_STO, .type = DSGA_TYPE_NONE, .variable = 0x1A, .and_mask = 0x100});
	FixtureSetSpriteGroup(*spec, CargoGRFFileProps::SG_PURCHASE, parent); FixtureSetSpriteGroup(*spec, CargoGRFFileProps::SG_DEFAULT_NA, parent);
	Town *own = FIXTURE_FIELD(st, town), *other = nullptr;
	for (Town *t : Towns().Iterate()) if (other == nullptr && t != ClosestTownFromTile(tile, UINT_MAX)) other = t;
	StationNeed(other != nullptr, __LINE__);
	FIXTURE_FIELD(st, town) = other;
	std::array<int32_t, 2> parent_registers{};
	for (BaseStation *owner : {st, static_cast<BaseStation *>(nullptr)}) {
		std::array<int32_t, 1> reg{0x5A5A5A5A};
		uint16_t result = GetRoadStopCallback(CBID_STATION_AVAILABILITY, 0, 0, spec, owner, tile, ROADTYPE_ROAD, GetStationType(tile), GetStationGfx(tile), reg);
		parent_registers[owner == nullptr] = reg[0];
		fmt::print(stderr, "STCMD resolver-parent-town {} {} {} {}\n", waypoint, owner != nullptr, result, reg[0]);
	}
	StationNeed(parent_registers[0] != parent_registers[1], __LINE__);
	FIXTURE_FIELD(st, town) = own;
	FixtureSetSpriteGroup(*spec, CargoGRFFileProps::SG_PURCHASE, f.purchase); FixtureSetSpriteGroup(*spec, CargoGRFFileProps::SG_DEFAULT_NA, f.empty);
	FixtureDelete(parent);
	fmt::print(stderr, "STCMD resolver-parent-towns {} station tile\n", waypoint);
}
static void RoadResolverRandom(BaseStation *st, TileIndex tile, bool waypoint)
{
	auto &f = RoadResolverSpecs(waypoint); auto *spec = &f.specs[0];
	FixtureCanAllocateGroups(3); auto *lower = FixtureNew<RandomizedSpriteGroup>(), *upper = FixtureNew<RandomizedSpriteGroup>(); auto *publication = FixtureNew<DeterministicSpriteGroup>();
	publication->var_scope = VSG_SCOPE_SELF; publication->size = DSG_SIZE_DWORD;
	for (auto [var, reg] : {std::pair<uint8_t, uint32_t>{0x5F, 0x105}, {0x0C, 0x106}}) {
		FixturePush(publication->adjusts, {.operation = DSGA_OP_RST, .type = DSGA_TYPE_NONE, .variable = var, .and_mask = 0xFF});
		FixturePush(publication->adjusts, {.operation = DSGA_OP_STO, .type = DSGA_TYPE_NONE, .variable = 0x1A, .and_mask = reg});
	}
	lower->var_scope = upper->var_scope = VSG_SCOPE_SELF; lower->lowest_randbit = 3; upper->lowest_randbit = 18;
	FixtureAssign(lower->groups, {FixtureBase(f.one), FixtureBase(f.one)}); FixtureAssign(upper->groups, {FixtureBase(lower), FixtureBase(lower)});
	for (uint8_t mask : {1, 2, 3}) for (StationRandomTrigger trigger : {StationRandomTrigger::NewCargo, StationRandomTrigger::CargoTaken, StationRandomTrigger::VehicleArrives, StationRandomTrigger::VehicleDeparts, StationRandomTrigger::VehicleLoads}) {
		if (waypoint && (trigger == StationRandomTrigger::NewCargo || trigger == StationRandomTrigger::CargoTaken)) continue;
		lower->triggers = mask & 1 ? 1 << to_underlying(trigger) : 0; upper->triggers = mask & 2 ? 1 << to_underlying(trigger) : 0;
		publication->default_result.group = mask == 1 ? FixtureBase(lower) : FixtureBase(upper);
		FixtureSetSpriteGroup(*spec, CargoGRFFileProps::SG_DEFAULT_NA, publication);
		FIXTURE_FIELD(st, waiting_random_triggers) = {}; FIXTURE_FIELD(st, random_bits) = 0xA55A;
		StationNeed(std::ranges::any_of(FIXTURE_FIELD(st, custom_roadstop_tile_data), [tile](const auto &data) { return data.tile == tile; }), __LINE__);
		for (auto &data : FIXTURE_FIELD(st, custom_roadstop_tile_data)) if (data.tile == tile) data.random_bits = 0x69;
		RoadStopUpdateCachedTriggers(st);
		RoadStopResolverObject object(spec, st, tile, INVALID_ROADTYPE, GetStationType(tile), GetStationGfx(tile), CBID_RANDOM_TRIGGER); object.SetWaitingRandomTriggers(StationRandomTriggers(1 << to_underlying(trigger))); object.ResolveRerandomisation();
		uint32_t expected_mask = (mask & 1 ? 8 : 0) | (mask & 2 ? 1 << 18 : 0);
		StationNeed(object.GetReseedSum() == expected_mask && object.GetUsedRandomTriggers().Test(trigger), __LINE__);
		Randomizer interactive = _interactive_random; Randomizer unarmed = _random; TriggerRoadStopRandomisation(st, tile, trigger, INVALID_CARGO);
		StationNeed(std::ranges::equal(_random.state, unarmed.state) && std::ranges::equal(_interactive_random.state, interactive.state) && FIXTURE_FIELD(st, waiting_random_triggers).Test(trigger) && FIXTURE_FIELD(st, random_bits) == 0xA55A && FixtureRoadStopRandomBits(st, tile) == 0x69, __LINE__);
		ResolverObject registers(&f.file); StationNeed(registers.GetRegister(0x105) == (1 << to_underlying(trigger)) && registers.GetRegister(0x106) == CBID_NO_CALLBACK, __LINE__);
		fmt::print(stderr, "STCMD resolver-unarmed {} {} {} no-reseed waiting-retained published\n", waypoint, mask, to_underlying(trigger));
		fmt::print(stderr, "STCMD resolver-mask {} {} {} {} {} {}\n", waypoint, mask, to_underlying(trigger), object.GetReseedSum(), object.GetUsedRandomTriggers().base(), object.roadstop_scope.GetRandomBits());
	}
	Randomizer before = _random;
	FIXTURE_FIELD(st, waiting_random_triggers) = {}; spec->cargo_triggers = 0; RoadStopUpdateCachedTriggers(st); TriggerRoadStopRandomisation(st, tile, StationRandomTrigger::VehicleArrives);
	StationNeed(FIXTURE_FIELD(st, waiting_random_triggers).None() && std::ranges::equal(_random.state, before.state), __LINE__);
	spec->cargo_triggers = 3; RoadStopUpdateCachedTriggers(st); TriggerRoadStopRandomisation(st, tile, StationRandomTrigger::NewCargo, 2);
	StationNeed(FIXTURE_FIELD(st, waiting_random_triggers).None() && std::ranges::equal(_random.state, before.state), __LINE__);
	if (!waypoint) {
		auto &&cargo = FIXTURE_NEW_CARGO(Station::From(st), 1); StationNeed(FixtureCanAllocatePackets(), __LINE__); cargo.Append(FixtureNewPacket(st->index, 1, Source{FIXTURE_FIELD(st, town)->index, SourceType::Town}), StationID::Invalid());
		TriggerRoadStopRandomisation(st, tile, StationRandomTrigger::CargoTaken, 0);
		StationNeed(FIXTURE_FIELD(st, waiting_random_triggers).Test(StationRandomTrigger::CargoTaken) && std::ranges::equal(_random.state, before.state), __LINE__); cargo.Truncate();
	}
	FIXTURE_FIELD(st, waiting_random_triggers) = {}; FixtureSetSpriteGroup(*spec, CargoGRFFileProps::SG_DEFAULT_NA, f.empty);
	FixtureDelete(publication); FixtureDelete(upper); FixtureDelete(lower);
	fmt::print(stderr, "STCMD resolver-gating {} cached cargo all-empty\n", waypoint);
}
static void StationRoadResolver(TileIndex tile, bool waypoint, DoCommandFlags test, DoCommandFlags exec)
{
	auto &f = RoadResolverSpecs(waypoint);
	TileIndexDiff step = waypoint ? TileDiffXY(0, 1) : TileDiffXY(1, 0);
	if (waypoint) for (uint i = 0; i < 2; i++) StationNeed(Command<CMD_BUILD_ROAD>::Do(exec, tile + i * step, ROAD_X, ROADTYPE_ROAD, DRD_NONE, TownID::Invalid()).Succeeded(), __LINE__);
	auto build = [&](DoCommandFlags flags, uint16_t spec, uint8_t width, StationID join) { return waypoint ? Command<CMD_BUILD_ROAD_WAYPOINT>::Do(flags, tile, AXIS_X, 1, width, f.cls, spec, join, true) : Command<CMD_BUILD_ROAD_STOP>::Do(flags, tile, width, 1, RoadStopType::Bus, true, DIAGDIR_NE, ROADTYPE_ROAD, f.cls, spec, join, true); };
	auto remove = [&](TileIndex t) { return waypoint ? Command<CMD_REMOVE_FROM_ROAD_WAYPOINT>::Do(exec, t, t) : Command<CMD_REMOVE_ROAD_STOP>::Do(exec, t, 1, 1, RoadStopType::Bus, false); };
	StationNeed(build(test, f.indices[0], 2, NEW_STATION).Succeeded() && !IsAnyRoadStopTile(tile), __LINE__);
	StationNeed(build(exec, f.indices[0], 2, NEW_STATION).Succeeded(), __LINE__);
	BaseStation *st = BaseStation::GetByTile(tile); StationID id = st->index; FixtureSetName(st, waypoint ? "Owner410 waypoint" : "Owner410 stop");
	StationNeed(FIXTURE_FIELD(st, roadstop_speclist).size() == 2 && GetCustomRoadStopSpecIndex(tile) == 1 && GetCustomRoadStopSpecIndex(tile + step) == 1, __LINE__);
	AssignSpecToRoadStop(nullptr, st, 0); DeallocateSpecFromRoadStop(st, 0);
	SetCustomRoadStopSpecIndex(tile, 63); StationNeed(GetRoadStopSpec(tile) == nullptr, __LINE__); SetCustomRoadStopSpecIndex(tile, 1);
	RoadResolverState("assigned", st); RoadResolverQueries(st, tile, waypoint); RoadResolverRandom(st, tile, waypoint);
	StationNeed(remove(tile).Succeeded() && FIXTURE_FIELD(st, roadstop_speclist)[1].spec == &f.specs[0], __LINE__);
	StationNeed(build(test, f.indices[1], 1, id).Succeeded() && FIXTURE_FIELD(st, roadstop_speclist).size() == 2, __LINE__);
	StationNeed(build(exec, f.indices[1], 1, id).Succeeded() && GetCustomRoadStopSpecIndex(tile) == 2, __LINE__);
	StationNeed(remove(tile).Succeeded() && FIXTURE_FIELD(st, roadstop_speclist).size() == 2, __LINE__);
	/* Missing-GRF slots remain occupied, while a genuine hole can be reused. */
	FixtureVectorResize(FIXTURE_FIELD(st, roadstop_speclist), 4); FIXTURE_FIELD(st, roadstop_speclist)[3].grfid = 0xDEAD410;
	StationNeed(AllocateSpecToRoadStop(&f.specs[2], st) == 2, __LINE__); AssignSpecToRoadStop(&f.specs[2], st, 2);
	StationNeed(AllocateSpecToRoadStop(&f.specs[2], st) == 2 && AllocateSpecToRoadStop(&f.specs[3], st) == 4, __LINE__);
	DeallocateSpecFromRoadStop(st, 2); StationNeed(FIXTURE_FIELD(st, roadstop_speclist).size() == 4 && AllocateSpecToRoadStop(&f.specs[3], st) == 2, __LINE__);
	AssignSpecToRoadStop(&f.specs[2], st, 4); StationNeed(AllocateSpecToRoadStop(&f.specs[2], st) == 4, __LINE__);
	AssignSpecToRoadStop(&f.specs[2], st, 2); StationNeed(AllocateSpecToRoadStop(&f.specs[2], st) == 2, __LINE__);
	DeallocateSpecFromRoadStop(st, 2); DeallocateSpecFromRoadStop(st, 4); StationNeed(FIXTURE_FIELD(st, roadstop_speclist).size() == 4, __LINE__);
	for (uint8_t index = 2; index < 63; index++) { FixtureVectorResize(FIXTURE_FIELD(st, roadstop_speclist), index + 1); FIXTURE_FIELD(st, roadstop_speclist)[index].grfid = 0xDEAD410; }
	StationNeed(!AllocateSpecToRoadStop(&f.specs[3], st).has_value() && build(test, f.indices[3], 1, id).Failed() && !IsAnyRoadStopTile(tile), __LINE__);
	for (uint8_t index = 62; index > 1; index--) DeallocateSpecFromRoadStop(st, index);
	StationNeed(FIXTURE_FIELD(st, roadstop_speclist).size() == 2 && AllocateSpecToRoadStop(nullptr, st) == 0 && AllocateSpecToRoadStop(&f.specs[0], nullptr) == 1, __LINE__);
	StationNeed(remove(tile + step).Succeeded() && FIXTURE_FIELD(st, roadstop_speclist).empty() && FIXTURE_FIELD(st, cached_roadstop_anim_triggers).None() && FIXTURE_FIELD(st, cached_roadstop_cargo_triggers) == 0, __LINE__);
	StationNeed(build(exec, f.indices[0], 2, id).Succeeded(), __LINE__);
	RoadResolverState("lifecycle", st);
	fmt::print(stderr, "STCMD resolver-lifecycle {} test execute reuse full partial clear shrink\n", waypoint);
}
static void StationRoadResolverReload(bool waypoint)
{
	BaseStation *st = nullptr;
	for (BaseStation *candidate : BaseStation::Iterate()) if (FIXTURE_NAME(candidate) == (waypoint ? "Owner410 waypoint" : "Owner410 stop")) st = candidate;
	StationNeed(st != nullptr && FIXTURE_FIELD(st, roadstop_speclist).size() == 2, __LINE__);
	StationNeed(FIXTURE_FIELD(st, roadstop_speclist)[1].spec == nullptr && FIXTURE_FIELD(st, roadstop_speclist)[1].grfid == (waypoint ? 0x41000002U : 0x41000001U), __LINE__);
	StationNeed(FIXTURE_FIELD(st, cached_roadstop_anim_triggers).None() && FIXTURE_FIELD(st, cached_roadstop_cargo_triggers) == 0, __LINE__);
	RoadResolverState("missing-reload", st);
	auto &f = RoadResolverSpecs(waypoint); AssignSpecToRoadStop(&f.specs[0], st, 1); RoadStopUpdateCachedTriggers(st);
	StationNeed(FIXTURE_FIELD(st, cached_roadstop_anim_triggers).Test(StationAnimationTrigger::Built) && FIXTURE_FIELD(st, cached_roadstop_cargo_triggers) == 3, __LINE__);
	RoadResolverState("reattached-cache", st); RoadResolverQueries(st, FIXTURE_FIELD(st, custom_roadstop_tile_data).front().tile, waypoint);
	fmt::print(stderr, "STCMD resolver-reload {} missing reattached cache\n", waypoint);
}

/* #366: complete transactions through the unchanged reference command bodies. */
static void StationWaypoints(TileIndex origin, Company *company, DoCommandFlags test, DoCommandFlags exec)
{
	auto at = [origin](int x, int y) { return origin + TileDiffXY(x, y); };
	auto check = [](const char *label, CommandCost cost, bool success = true) { StationCost(label, cost); StationNeed(cost.Succeeded() == success, __LINE__); };
	for (Axis axis : {AXIS_X, AXIS_Y}) {
		TileIndex rail = at(axis == AXIS_X ? 2 : 10, 2), road = at(axis == AXIS_X ? 2 : 10, 10);
		TileIndexDiff step = TileOffsByAxis(OtherAxis(axis));
		uint8_t width = axis == AXIS_X ? 1 : 2, height = axis == AXIS_X ? 2 : 1;
		auto build = [&](DoCommandFlags f, TileIndex t, uint8_t w, uint8_t h, StationID id, bool adjacent) { return Command<CMD_BUILD_RAIL_WAYPOINT>::Do(f, t, axis, w, h, STAT_CLASS_WAYP, 0, id, adjacent); };
		for (uint i = 0; i < 3; ++i) check("wp-track", Command<CMD_BUILD_SINGLE_RAIL>::Do(exec, rail + i * step, RAILTYPE_RAIL, AxisToTrack(axis), false));
		check("wp-invalid-axis", Command<CMD_BUILD_RAIL_WAYPOINT>::Do(test, rail, INVALID_AXIS, width, height, STAT_CLASS_WAYP, 0, NEW_STATION, true), false);
		check("wp-invalid-size", build(test, rail, 0, 0, NEW_STATION, true), false);
		check("wp-test", build(test, rail, width, height, NEW_STATION, true));
		check("wp-build", build(exec, rail, width, height, NEW_STATION, true));
		Waypoint *wp = Waypoint::GetByTile(rail); StationID id = wp->index;
		StationNeed(GetAxisForNewRailWaypoint(rail) == axis, __LINE__);
		check("wp-replace", build(exec, rail, width, height, id, true));
		check("wp-adjacent", build(exec, rail + 2 * step, 1, 1, StationID::Invalid(), false));
		StationNeed(GetStationIndex(rail + 2 * step) == id, __LINE__);
		TileIndex distant = rail + 4 * TileOffsByAxis(axis);
		check("wp-track", Command<CMD_BUILD_SINGLE_RAIL>::Do(exec, distant, RAILTYPE_RAIL, AxisToTrack(axis), false));
		check("wp-distant", build(exec, distant, 1, 1, id, true));
		std::string name = fmt::format("Migration waypoint {}", axis);
		check("wp-rename", Command<CMD_RENAME_WAYPOINT>::Do(exec, id, name));
		check("wp-duplicate", Command<CMD_RENAME_WAYPOINT>::Do(test, id, name), false);
		check("wp-long-name", Command<CMD_RENAME_WAYPOINT>::Do(test, id, std::string(32, 'x')), false);
		check("wp-move", std::get<0>(Command<CMD_MOVE_WAYPOINT_NAME>::Do(exec, id, rail + step)));
		check("wp-move-outside", std::get<0>(Command<CMD_MOVE_WAYPOINT_NAME>::Do(test, id, at(30, 30))), false);
		Owner owner = FIXTURE_FIELD(wp, owner); FIXTURE_FIELD(wp, owner) = OWNER_NONE;
		check("wp-neutral-rename", Command<CMD_RENAME_WAYPOINT>::Do(test, id, "Neutral")); FIXTURE_FIELD(wp, owner) = owner;
		check("wp-reset", Command<CMD_RENAME_WAYPOINT>::Do(exec, id, ""));
		check("wp-rename", Command<CMD_RENAME_WAYPOINT>::Do(exec, id, name));
		for (uint i = 0; i < 3; ++i) check("wp-remove", Command<CMD_REMOVE_FROM_RAIL_WAYPOINT>::Do(exec, rail + i * step, rail + i * step, true));
		check("wp-remove-distant", Command<CMD_REMOVE_FROM_RAIL_WAYPOINT>::Do(exec, distant, distant, true));
		check("wp-reuse", build(exec, rail, width, height, StationID::Invalid(), false));
		StationNeed(GetStationIndex(rail) == id && FIXTURE_NAME(Waypoint::Get(id)) == name, __LINE__);
		for (uint i = 0; i < 3; ++i) check("wp-road", Command<CMD_BUILD_ROAD>::Do(exec, road + i * step, axis == AXIS_X ? ROAD_X : ROAD_Y, ROADTYPE_ROAD, DRD_NONE, TownID::Invalid()));
		auto build_road = [&](DoCommandFlags f, TileIndex t, uint8_t w, uint8_t h, StationID join, bool adjacent) { return Command<CMD_BUILD_ROAD_WAYPOINT>::Do(f, t, axis, w, h, ROADSTOP_CLASS_WAYP, 0, join, adjacent); };
		check("wp-road-test", build_road(test, road, width, height, NEW_STATION, true));
		check("wp-road-build", build_road(exec, road, width, height, NEW_STATION, true));
		StationID rid = GetStationIndex(road); StationNeed(GetAxisForNewRoadWaypoint(road) == axis, __LINE__);
		TileIndex road_distant = road + 4 * TileOffsByAxis(axis);
		check("wp-road", Command<CMD_BUILD_ROAD>::Do(exec, road_distant, axis == AXIS_X ? ROAD_X : ROAD_Y, ROADTYPE_ROAD, DRD_NONE, TownID::Invalid()));
		check("wp-road-distant", build_road(exec, road_distant, 1, 1, rid, true));
		check("wp-road-replace", build_road(exec, road, width, height, rid, true));
		check("wp-road-join", build_road(exec, road + 2 * step, 1, 1, StationID::Invalid(), false));
		StationNeed(GetStationIndex(road + 2 * step) == rid, __LINE__);
		/* A real vehicle occupies the replacement tile. Restore its spatial hash before saving. */
		RoadVehicle *v = nullptr; for (RoadVehicle *candidate : RoadVehicle::Iterate()) if (!FIXTURE_GET(candidate, VehStatus, vehstatus).Test(VehState::Hidden)) { v = candidate; break; }
		StationNeed(v != nullptr, __LINE__); TileIndex old_tile = FIXTURE_GET(v, Tile, tile); int old_x = FIXTURE_FIELD(v, x_pos), old_y = FIXTURE_FIELD(v, y_pos), old_z = FIXTURE_FIELD(v, z_pos);
		FIXTURE_SET(v, Tile, tile, road); FIXTURE_FIELD(v, x_pos) = TileX(road) * TILE_SIZE + 8; FIXTURE_FIELD(v, y_pos) = TileY(road) * TILE_SIZE + 8; FIXTURE_FIELD(v, z_pos) = GetTileZ(road); v->UpdatePosition();
		check("wp-occupied", build_road(test, road, width, height, rid, true), false);
		FIXTURE_SET(v, Tile, tile, old_tile); FIXTURE_FIELD(v, x_pos) = old_x; FIXTURE_FIELD(v, y_pos) = old_y; FIXTURE_FIELD(v, z_pos) = old_z; v->UpdatePosition();
		check("wp-road-remove", Command<CMD_REMOVE_FROM_ROAD_WAYPOINT>::Do(exec, road, road + 2 * step));
		check("wp-road-remove-distant", Command<CMD_REMOVE_FROM_ROAD_WAYPOINT>::Do(exec, road_distant, road_distant));
		check("wp-road-reuse", build_road(exec, road, width, height, StationID::Invalid(), false));
		StationNeed(GetStationIndex(road) == rid, __LINE__);
		check("wp-road-rename", Command<CMD_RENAME_WAYPOINT>::Do(exec, rid, fmt::format("Migration road waypoint {}", axis)));
	}
	/* Deleted candidates at the same distance: retain pool order, not spatial order. */
	StationID ids[2];
	for (uint i = 0; i < 2; ++i) {
		TileIndex tile = at(2 + 4 * i, 22);
		check("wp-tie-track", Command<CMD_BUILD_SINGLE_RAIL>::Do(exec, tile, RAILTYPE_RAIL, TRACK_X, false));
		check("wp-tie-build", Command<CMD_BUILD_RAIL_WAYPOINT>::Do(exec, tile, AXIS_X, 1, 1, STAT_CLASS_WAYP, 0, NEW_STATION, true)); ids[i] = GetStationIndex(tile);
		check("wp-tie-remove", Command<CMD_REMOVE_FROM_RAIL_WAYPOINT>::Do(exec, tile, tile, true));
	}
	check("wp-tie-track", Command<CMD_BUILD_SINGLE_RAIL>::Do(exec, at(4, 22), RAILTYPE_RAIL, TRACK_X, false));
	check("wp-tie-reuse", Command<CMD_BUILD_RAIL_WAYPOINT>::Do(exec, at(4, 22), AXIS_X, 1, 1, STAT_CLASS_WAYP, 0, StationID::Invalid(), false));
	StationNeed(GetStationIndex(at(4, 22)) == std::min(ids[0], ids[1]), __LINE__);
	fmt::print(stderr, "STCMD waypoints axes reuse tie occupied {} {} {}\n", CompanyMembers(company).infrastructure.station, CompanyMembers(company).infrastructure.rail[RAILTYPE_RAIL], CompanyMembers(company).infrastructure.road[ROADTYPE_ROAD]);
}

/* #378: real graph mutations plus arithmetic outside ordinary play's range. */
#ifdef WITH_RUST
extern "C" int32_t OPENTTD_RUST_CALL openttd_test_linkgraph_last_update(const OpenTTDLiveEdge *) noexcept;
extern "C" void OPENTTD_RUST_CALL openttd_test_linkgraph_edge_update(OpenTTDLiveEdge *, uint32_t, uint32_t, uint32_t, uint8_t) noexcept;
extern "C" void OPENTTD_RUST_CALL openttd_test_linkgraph_edge_restrict(OpenTTDLiveEdge *) noexcept;
extern "C" void OPENTTD_RUST_CALL openttd_test_linkgraph_edge_release(OpenTTDLiveEdge *) noexcept;
#endif
static void StationGraphs()
{
	auto last_update = [](const auto &edge) {
#ifdef WITH_RUST
		return openttd_test_linkgraph_last_update(&edge);
#else
		return edge.LastUpdate().base();
#endif
	};
	auto travel_time = [](const auto &edge) {
#ifdef WITH_RUST
		return LinkGraph::EdgeTravelTime(edge);
#else
		return edge.TravelTime();
#endif
	};
	constexpr CargoType cargo = 0;
	std::array<Station *, 4> stations; std::array<LinkGraphID, 4> graphs; std::array<NodeID, 4> nodes;
	auto it = Station::Iterate().begin();
	for (size_t i = 0; i < stations.size(); i++, ++it) { StationNeed(it != Station::Iterate().end(), __LINE__); stations[i] = *it; graphs[i] = FIXTURE_FIELD(stations[i], goods)[cargo].link_graph; nodes[i] = FIXTURE_FIELD(stations[i], goods)[cargo].node; }
	auto join = [cargo](LinkGraph *g, Station *st) { FIXTURE_FIELD(st, goods)[cargo].link_graph = g->index; FIXTURE_FIELD(st, goods)[cargo].node = g->AddNode(st); };
	StationNeed(LinkGraph::CanAllocateItem(2), __LINE__);
	LinkGraph *first = new LinkGraph(cargo), *second = new LinkGraph(cargo);
	Backup<GoodsEntry::States> acceptance(FIXTURE_FIELD(stations[2], goods)[cargo].status);
	FIXTURE_FIELD(stations[2], goods)[cargo].status.Set(GoodsEntry::State::Acceptance);
	join(first, stations[0]); join(first, stations[1]); join(second, stations[2]); join(second, stations[3]);
	(*first)[0].AddEdge(1, 65535, 5, 120, {EdgeUpdateMode::Increase, EdgeUpdateMode::Restricted});
	(*second)[0].UpdateEdge(1, 65536, 4, 17, {EdgeUpdateMode::Unrestricted});
	(*second)[0].UpdateSupply(11);
#ifdef WITH_RUST
	const auto *settings = reinterpret_cast<const OpenTTDLinkGraphJobSettings *>(&_settings_game.linkgraph);
	std::unique_ptr<OpenTTDLinkGraphJobRecord, decltype(&openttd_rust_linkgraph_job_delete)> copy(
		openttd_rust_linkgraph_job_new(second->RustState(), settings), &openttd_rust_linkgraph_job_delete);
#else
	LinkGraph copy(*second);
#endif
	FIXTURE_FIELD(stations[2], goods)[cargo].status.Reset(GoodsEntry::State::Acceptance);
	first->Merge(second);
#ifdef WITH_RUST
	StationNeed(first->Record().nodes[2].demand == 0, __LINE__);
#else
	StationNeed((*first)[2].demand == 0, __LINE__);
#endif
#ifdef WITH_RUST
	const size_t copy_size = copy->graph->nodes.size();
#else
	const size_t copy_size = copy.Size();
#endif
	fmt::print(stderr, "STCMD graph merge {} {} {} {} {}\n", first->Size(), copy_size, FIXTURE_FIELD(stations[2], goods)[cargo].node, last_update((*first)[2][3]), (*first)[2][3].travel_time_sum);
	first->RemoveNode(1);
	fmt::print(stderr, "STCMD graph nonlast {} {} {}\n", first->Size(), FIXTURE_FIELD(stations[3], goods)[cargo].node, (*first)[2][1].dest_node);
	first->RemoveNode(first->Size() - 1);
	fmt::print(stderr, "STCMD graph last {}\n", first->Size());
	acceptance.Restore();
	for (size_t i = 0; i < stations.size(); i++) { FIXTURE_FIELD(stations[i], goods)[cargo].link_graph = graphs[i]; FIXTURE_FIELD(stations[i], goods)[cargo].node = nodes[i]; }
	delete first;
	for (uint cap : {1U, 65535U, 65536U, UINT32_MAX}) {
#ifdef WITH_RUST
		StationNeed(LinkGraph::CanAllocateItem(), __LINE__);
		auto graph_owner = std::make_unique<LinkGraph>(cargo);
		auto &graph = *graph_owner;
#else
		LinkGraph graph(cargo);
#endif
		graph.Init(1);
		graph[0].UpdateSupply(UINT32_MAX); graph[0].UpdateSupply(2);
		{
#ifdef WITH_RUST
			auto &edge = *openttd_rust_live_node_append_edge(graph.RustState(), 0);
#else
			auto &edge = graph[0].edges.emplace_back();
#endif
			edge.dest_node = 0; edge.capacity = cap; edge.usage = cap - 1; edge.travel_time_sum = UINT64_MAX - 1;
			edge.last_restricted_update = TimerGameEconomy::date;
		}
		graph.Compress(); graph.ShiftDates(TimerGameEconomy::Date{9});
		const auto &graph_node = graph[0];
		const auto &edge = graph_node[0];
		fmt::print(stderr, "STCMD graph compress {} {} {} {} {} {} {}\n", cap, edge.capacity, edge.usage, edge.travel_time_sum, edge.last_unrestricted_update.base(), last_update(edge), travel_time(edge));
		fmt::print(stderr, "STCMD graph scale {} {} {}\n", graph.Monthly(UINT32_MAX), LinkGraph::Scale(edge.travel_time_sum, TimerGameEconomy::Date{257}, TimerGameEconomy::Date{3}), LinkGraph::Scale(0, TimerGameEconomy::Date{1}, TimerGameEconomy::Date{-1}));
	}
	for (uint64_t sum : {uint64_t{0}, UINT64_MAX - 1}) {
		LinkGraph::BaseEdge edge(0); edge.capacity = UINT32_MAX - 2; edge.usage = UINT32_MAX - 3; edge.travel_time_sum = sum;
#ifdef WITH_RUST
		openttd_test_linkgraph_edge_update(&edge, 7, 6, 100, (EdgeUpdateModes{EdgeUpdateMode::Increase, EdgeUpdateMode::Refresh, EdgeUpdateMode::Restricted}).base());
		openttd_test_linkgraph_edge_update(&edge, 11, 3, 0, (EdgeUpdateModes{EdgeUpdateMode::Refresh, EdgeUpdateMode::Unrestricted}).base());
		openttd_test_linkgraph_edge_update(&edge, 5, 1, 0, (EdgeUpdateModes{EdgeUpdateMode::Increase}).base());
		openttd_test_linkgraph_edge_restrict(&edge); openttd_test_linkgraph_edge_release(&edge);
#else
		edge.Update(7, 6, 100, {EdgeUpdateMode::Increase, EdgeUpdateMode::Refresh, EdgeUpdateMode::Restricted});
		edge.Update(11, 3, 0, {EdgeUpdateMode::Refresh, EdgeUpdateMode::Unrestricted});
		edge.Update(5, 1, 0, {EdgeUpdateMode::Increase});
		edge.Restrict(); edge.Release();
#endif
		fmt::print(stderr, "STCMD graph update {} {} {} {} {}\n", edge.capacity, edge.usage, edge.travel_time_sum, travel_time(edge), last_update(edge));
	}
	fmt::print(stderr, "STCMD complete\n");
}
/* #516: normalized catchment, rectangle and nearby-set state. Both games read it
 * through their native station, town and industry readers. */
static void CatchmentDump(const char *label)
{
	for (const Station *st : Station::Iterate()) {
		const TileArea &area = FIXTURE_CATCHMENT_TILES(st);
		uint64_t hash = 0; uint count = 0;
		if (area.w != 0 && area.h != 0) {
			const BitmapTileArea &tiles = FIXTURE_CATCHMENT_TILES(st); BitmapTileIterator it(tiles);
			for (TileIndex t = it; t != INVALID_TILE; t = ++it) { hash = hash * 1000003 + t.base(); ++count; }
		}
		fmt::print(stderr, "STCMD catchment {} station {} rect {} {} {} {} empty {} radius {} area {} {} {} tiles {} {}", label, st->index.base(), FIXTURE_FIELD(st, rect).left, FIXTURE_FIELD(st, rect).top, FIXTURE_FIELD(st, rect).right, FIXTURE_FIELD(st, rect).bottom, FIXTURE_FIELD(st, rect).IsEmpty(), st->GetCatchmentRadius(), area.tile.base(), area.w, area.h, count, hash);
		for (const auto &entry : FIXTURE_INDUSTRIES_NEAR(st)) fmt::print(stderr, " ind {}:{}", entry.industry->index.base(), entry.distance);
		fmt::print(stderr, "\n");
	}
	for (const Town *t : Towns().Iterate()) {
		if (FixtureStationsNear(t).empty()) continue;
		fmt::print(stderr, "STCMD catchment {} town {}", label, t->index.base());
		for (const Station *st : FixtureStationsNear(t)) fmt::print(stderr, " {}", st->index.base());
		fmt::print(stderr, "\n");
	}
	for (const Industry *i : Industries().Iterate()) {
		fmt::print(stderr, "STCMD catchment {} industry {} size {}", label, i->index.base(), FixtureStationsNear(i).size());
		for (const Station *st : FixtureStationsNear(i)) fmt::print(stderr, " {}", st->index.base());
		fmt::print(stderr, "\n");
	}
}
static void CatchmentCargo(const char *label, TileIndex tile, int w, int h, int rad)
{
	CargoTypes always = 0;
	CargoArray acceptance = GetAcceptanceAroundTiles(tile, w, h, rad, &always);
	CargoArray null_mask = GetAcceptanceAroundTiles(tile, w, h, rad);
	CargoArray produced = GetProductionAroundTiles(tile, w, h, rad);
	fmt::print(stderr, "STCMD catchment-cargo {} always {}", label, always);
	for (CargoType c = 0; c < NUM_CARGO; ++c) {
		if (acceptance[c] != 0 || produced[c] != 0 || null_mask[c] != 0) fmt::print(stderr, " {}:{}/{}/{}", c, acceptance[c], null_mask[c], produced[c]);
	}
	fmt::print(stderr, "\n");
	for (Station *st : Station::Iterate()) {
		UpdateStationAcceptance(st, false);
		fmt::print(stderr, "STCMD catchment-acceptance {} {} {} {}\n", label, st->index.base(), GetAcceptanceMask(st), FIXTURE_FIELD(st, always_accepted));
	}
}
static void CatchmentSetting(const char *name, int32_t value)
{
	IConsoleSetSetting(name, value);
	fmt::print(stderr, "STCMD catchment-setting {} {}\n", name, value);
}
static void StationCatchmentFixture(TileIndex origin, const DoCommandFlags &test, const DoCommandFlags &exec)
{
	auto tile = [origin](int x, int y) { return origin + TileDiffXY(x, y); };
	Backup<PlaceHouses> place(_settings_game.economy.place_houses, PH_ALLOWED_CONSTRUCTED);
	/* Houses through the real deity command: each placement scans nearby stations. */
	std::vector<TileIndex> houses;
	auto place_house = [&](TileIndex t) {
		Backup<CompanyID> deity(_current_company, OWNER_DEITY);
		for (const HouseSpec &spec : GetHouseSpecs()) {
			if (GetHouseIndex(&spec) >= NEW_HOUSE_OFFSET) break;
			if (!spec.enabled || !spec.building_flags.Test(BuildingFlag::Size1x1)) continue;
			if (Command<CMD_PLACE_HOUSE>::Do({}, t, GetHouseIndex(&spec), false, false).Failed()) continue;
			CommandCost placed = Command<CMD_PLACE_HOUSE>::Do(DoCommandFlag::Execute, t, GetHouseIndex(&spec), false, false);
			StationCost("catchment-house", placed);
			StationNeed(placed.Succeeded() && IsTileType(t, MP_HOUSE), __LINE__);
			houses.push_back(t);
			break;
		}
		deity.Restore();
		StationNeed(!houses.empty() && houses.back() == t, __LINE__);
	};
	/* Membership through the shared nearby lists, not the dumped labels alone. */
	auto town_near = [](const Town *t, const Station *st) { for (const Station *s : FixtureStationsNear(t)) if (s == st) return true; return false; };
	place_house(tile(4, 4));
	CatchmentDump("houses-before");
	auto rail = [&](DoCommandFlags f, TileIndex t, StationID join, uint8_t n, uint8_t len) { return Command<CMD_BUILD_RAIL_STATION>::Do(f, t, RAILTYPE_RAIL, AXIS_X, n, len, STAT_CLASS_DFLT, 0, join, true); };
	StationCost("catchment-rail", rail(exec, tile(6, 6), NEW_STATION, 1, 5));
	StationNeed(IsRailStationTile(tile(6, 6)), __LINE__);
	StationID station = GetStationIndex(tile(6, 6));
	CatchmentDump("rail");
	StationNeed(town_near(GetTownByTile(tile(4, 4)), Station::Get(station)), __LINE__);
	place_house(tile(9, 4)); place_house(tile(12, 8));
	CatchmentDump("houses-after");
	/* Distant join with a truck bay, then a refused spread at a reduced limit. */
	StationCost("catchment-truck", Command<CMD_BUILD_ROAD_STOP>::Do(exec, tile(6, 14), 1, 1, RoadStopType::Truck, false, DIAGDIR_NE, ROADTYPE_ROAD, ROADSTOP_CLASS_DFLT, 0, station, false));
	CatchmentDump("truck");
	Backup<uint8_t> spread(_settings_game.station.station_spread, 8);
	StationCost("catchment-spread-test", rail(test, tile(6, 24), station, 1, 1));
	StationCost("catchment-spread", rail(exec, tile(6, 24), station, 1, 1));
	CatchmentDump("spread-refused");
	spread.Restore();
	StationCost("catchment-spread-ok", rail(exec, tile(6, 16), station, 1, 1));
	CatchmentDump("spread-ok");
	/* Industry construction inside an existing catchment populates its nearby set. */
	{
		Backup<CompanyID> deity(_current_company, OWNER_DEITY);
		/* An accepting industry beside the platform reaches the delivery list. */
		Industry *built = nullptr;
		for (IndustryType type = 0; type < NUM_INDUSTRYTYPES; ++type) {
			const IndustrySpec *spec = GetIndustrySpec(type);
			if (!spec->enabled || !IsValidCargoType(spec->accepts_cargo[0])) continue;
			if (Command<CMD_BUILD_INDUSTRY>::Do({}, tile(7, 8), type, 0, false, 12345).Failed()) continue;
			/* The layout need not cover its origin tile, so the new industry is the one absent before. */
			std::set<const Industry *> existing;
			for (const Industry *i : Industries().Iterate()) existing.insert(i);
			CommandCost cost = Command<CMD_BUILD_INDUSTRY>::Do(DoCommandFlag::Execute, tile(7, 8), type, 0, false, 12345);
			StationCost("catchment-industry", cost);
			for (Industry *i : Industries().Iterate()) if (!existing.contains(i)) built = i;
			StationNeed(cost.Succeeded() && built != nullptr, __LINE__);
			break;
		}
		deity.Restore();
		/* PopulateStationsNearby and Station::AddIndustryToDeliver, observed before any later recompute. */
		StationNeed(built != nullptr, __LINE__);
		const Station *st = Station::Get(station);
		bool industry_near = false, delivers = false;
		for (const Station *s : FixtureStationsNear(built)) industry_near |= s == st;
		for (const auto &entry : FIXTURE_INDUSTRIES_NEAR(st)) delivers |= entry.industry == built;
		StationNeed(industry_near && delivers, __LINE__);
	}
	CatchmentDump("industry");
	CatchmentCargo("industry", tile(6, 6), 5, 1, 4);
	/* Settings through their real paths, in both directions. */
	CatchmentSetting("station.modified_catchment", 0); CatchmentDump("unmodified");
	CatchmentSetting("station.modified_catchment", 1); CatchmentDump("modified");
	/* An oil rig station replaces industry land; neutral serving in both directions. */
	Industry *rig = FixtureNewIndustry(); rig->location = TileArea(tile(20, 20), 1, 1); rig->town = *Towns().Iterate().begin(); rig->type = 5;
	MakeIndustry(tile(20, 20), rig->index, 0, 0, WaterClass::Sea);
	StationCost("catchment-rig-neighbour", Command<CMD_BUILD_RAIL_STATION>::Do(exec, tile(20, 17), RAILTYPE_RAIL, AXIS_X, 1, 1, STAT_CLASS_DFLT, 0, NEW_STATION, true));
	CatchmentDump("rig-before");
	BuildOilRig(tile(20, 20)); StationNeed(IsOilRig(tile(20, 20)), __LINE__);
	CatchmentDump("rig-serve");
	CatchmentSetting("station.serve_neutral_industries", 0); CatchmentDump("rig-neutral");
	CatchmentCargo("rig-neutral", tile(20, 20), 1, 1, 4);
	CatchmentSetting("station.serve_neutral_industries", 1); CatchmentDump("rig-serve-again");
	DeleteOilRig(tile(20, 20)); StationNeed(rig->neutral_station == nullptr, __LINE__); FixtureDeleteIndustry(rig);
	CatchmentDump("rig-removed");
	/* A hole in the platform, then an edge, then the remaining tiles. */
	StationCost("catchment-hole", Command<CMD_REMOVE_FROM_RAIL_STATION>::Do(exec, tile(8, 6), tile(8, 6), true));
	CatchmentDump("hole");
	StationCost("catchment-edge", Command<CMD_REMOVE_FROM_RAIL_STATION>::Do(exec, tile(10, 6), tile(10, 6), true));
	CatchmentDump("edge");
	/* The last covered house of a town leaves its nearby set. */
	if (!houses.empty()) {
		Backup<CompanyID> deity(_current_company, OWNER_DEITY);
		StationCost("catchment-house-clear", Command<CMD_LANDSCAPE_CLEAR>::Do(DoCommandFlag::Execute, houses.front()));
		deity.Restore();
	}
	CatchmentDump("house-cleared");
	CatchmentCargo("final", tile(6, 6), 5, 1, 4);
	place.Restore();
}
static void StationCatchmentInspect(const DoCommandFlags &exec)
{
	CatchmentDump("reloaded");
	Station *found = nullptr;
	for (Station *st : Station::Iterate()) if (found == nullptr && FIXTURE_FIELD(st, facilities).Test(StationFacility::Train)) found = st;
	StationNeed(found != nullptr, __LINE__);
	TileIndex t = FIXTURE_FIELD(found, train_station).tile;
	StationCost("catchment-reload-remove", Command<CMD_REMOVE_FROM_RAIL_STATION>::Do(exec, t, t, true));
	CatchmentDump("reloaded-mutated");
	CatchmentCargo("reloaded", FIXTURE_FIELD(found, xy), 1, 1, 4);
}
// OWNER399
static bool StationCommands(std::span<std::string_view> args)
{
	if (args.size() < 2) return false;
	if (args[1] == "linkgraph") { StationGraphs(); return true; }
	Company *company = *Company::Iterate().begin();
	RoadVehicle *bus = nullptr;
	if (args[1] == "removed-destination") {
		for (RoadVehicle *v : RoadVehicle::Iterate()) if (v->IsPrimaryVehicle() && FIXTURE_FIELD(v, cargo_type) == 0 && !v->IsInDepot()) { bus = v; break; }
		StationNeed(bus != nullptr, __LINE__);
		company = Company::Get(FIXTURE_GET(bus, Owner, owner));
	}
	Backup<CompanyID> current(_current_company, company->index);
	/* Declare the builtin tram type available without an external vehicle GRF. */
	CompanyMembers(company).avail_roadtypes.Set(ROADTYPE_TRAM);
	_settings_game.station.distant_join_stations = true;
	_settings_game.station.never_expire_airports = true;
	_settings_game.construction.road_stop_on_town_road = true;
	_settings_game.construction.road_stop_on_competitor_road = true;
	const DoCommandFlags test{DoCommandFlag::NoTestTownRating};
	const DoCommandFlags exec{DoCommandFlag::Execute, DoCommandFlag::NoTestTownRating};
	if (args[1].starts_with("spatial602")) {
		bool reload = args[1].ends_with("inspect");
		Station602Fixture(reload ? INVALID_TILE : StationPatch(), exec, reload);
		if (!reload && args.size() == 3) StationNeed(SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) == SL_OK, __LINE__);
		fmt::print(stderr, "STCMD complete\n"); current.Restore(); return true;
	}
	if (args[1].starts_with("owner562-")) {
		/* Interactive RNG is process-time seeded and is not saved. */
		_interactive_random.SetSeed(0x562);
		const Randomizer interactive = _interactive_random;
		bool reload = args[1].ends_with("inspect"), stage = args[1].ends_with("stage");
		TileIndex origin = reload ? INVALID_TILE : StationPatch();
		if (args[1].starts_with("owner562-names")) { if (reload) Station562InspectNames(); else Station562Names(origin, exec); }
		else if (args[1].starts_with("owner562-delete")) Station562Delete(origin, reload, stage);
		else Station562Waypoints(reload ? INVALID_TILE : origin + TileDiffXY(2, 2), exec, args[1].starts_with("owner562-arctic"), reload);
		StationNeed(std::ranges::equal(_interactive_random.state, interactive.state), __LINE__);
		if (!reload && args.size() == 3) StationNeed(SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) == SL_OK, __LINE__);
		fmt::print(stderr, "STCMD complete\n"); current.Restore(); return true;
	}
	if (args[1].starts_with("airport-definitions")) {
		bool reload = args[1].ends_with("inspect");
		if (!reload) { StationNeed(args.size() >= 3, __LINE__); AirportDefinitionLoad(args[2]); }
		AirportDefinitionFixture(reload ? INVALID_TILE : StationPatch(), test, exec, reload);
		if (!reload && args.size() == 4) StationNeed(SaveOrLoad(std::string(args[3]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) == SL_OK, __LINE__);
		fmt::print(stderr, "STCMD complete\n"); current.Restore(); return true;
	}
	if (args[1].starts_with("definitions")) {
		bool reload = args[1].ends_with("inspect");
		if (args[1] == "definitions-missing-inspect") { StationDefinitionMissing(); fmt::print(stderr, "STCMD complete\n"); current.Restore(); return true; }
		if (!reload) { StationNeed(args.size() >= 3, __LINE__); StationDefinitionLoad(args[2]); }
		StationDefinitionFixture(reload ? INVALID_TILE : StationPatch(), test, exec, reload);
		if (!reload && args.size() == 4) StationNeed(SaveOrLoad(std::string(args[3]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) == SL_OK, __LINE__);
		fmt::print(stderr, "STCMD complete\n"); current.Restore(); return true;
	}
	if (args[1] == "airport-inspect") { StationAirportFixture(INVALID_TILE, test, exec, true); fmt::print(stderr, "STCMD complete\n"); current.Restore(); return true; }
	if (args[1] == "resolver-inspect") { StationResolverFixture(INVALID_TILE, exec, true); fmt::print(stderr, "STCMD complete\n"); current.Restore(); return true; }
	if (args[1] == "waypoints-inspect") {
		StationRoadResolverReload(true);
		uint found = 0;
		for (Waypoint *wp : Waypoint::Iterate()) if (FIXTURE_NAME(wp).starts_with("Migration ")) { ++found; StationCost("wp-reload-name", Command<CMD_RENAME_WAYPOINT>::Do(test, wp->index, std::string(FIXTURE_NAME(wp)))); }
		StationNeed(found == 4, __LINE__); fmt::print(stderr, "STCMD complete\n"); current.Restore(); return true;
	}
	if (args[1] == "road-stops-inspect") {
		StationRoadResolverReload(false); StationRoadStops("reloaded"); fmt::print(stderr, "STCMD complete\n");
		current.Restore(); return true;
	}
	if (args[1] == "catchment-inspect") { StationCatchmentInspect(exec); fmt::print(stderr, "STCMD complete\n"); current.Restore(); return true; }
	if (args[1] == "inspect") {
		Station *found = nullptr;
		for (Station *st : Station::Iterate()) if (FIXTURE_NAME(st) == "Migration station") found = st;
		StationNeed(found != nullptr, __LINE__);
		StationCost("reload-name", Command<CMD_RENAME_STATION>::Do(exec, found->index, "Reloaded station"));
		UpdateStationDockingTiles(found);
		fmt::print(stderr, "STCMD reloaded {} {}\n", found->index.base(), FIXTURE_FIELD(found, facilities).base());
	} else {
		TileIndex origin = StationPatch();
		auto tile = [origin](int x, int y) { return origin + TileDiffXY(x, y); };
		if (args[1] == "catchment") { StationCatchmentFixture(origin, test, exec); fmt::print(stderr, "STCMD complete\n"); if (args.size() == 3) SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false); current.Restore(); return true; }
		if (args[1] == "airport") { StationAirportFixture(origin, test, exec); fmt::print(stderr, "STCMD complete\n"); if (args.size() == 3) SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false); current.Restore(); return true; }
		if (args[1] == "resolver") { StationResolverFixture(origin, exec); fmt::print(stderr, "STCMD complete\n"); if (args.size() == 3) SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false); current.Restore(); return true; }
		if (args[1] == "waypoints") {
			StationRoadResolver(tile(25, 25), true, test, exec); StationWaypoints(origin, company, test, exec); fmt::print(stderr, "STCMD complete\n");
			if (args.size() == 3) SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false);
			current.Restore(); return true;
		}
		if (args[1] == "removed-destination") {
			TileIndex stop = tile(12, 1);
			StationNeed(Command<CMD_BUILD_ROAD_STOP>::Do(exec, stop, 1, 1, RoadStopType::Bus, false, DIAGDIR_NE, ROADTYPE_ROAD, ROADSTOP_CLASS_DFLT, 0, NEW_STATION, true).Succeeded(), __LINE__);
			StationID id = GetStationIndex(stop);
			StationNeed(Command<CMD_DELETE_ORDER>::Do(exec, bus->index, VehicleOrderID(255)).Succeeded(), __LINE__);
			Order order; order.MakeGoToStation(id);
			StationNeed(OrderList::CanAllocateItem(), __LINE__);
			InsertOrder(bus, Order(order), 0);
			FIXTURE_GET(bus, CurrentOrder, current_order) = order;
			FIXTURE_CONSIST(bus, cur_implicit_order_index) = FIXTURE_CONSIST(bus, cur_real_order_index) = 0;
			bus->SetDestTile(stop);
			/* A cached route while en route, through the vehicle owner's public API. */
			StationPathPush(bus, TRACKDIR_X_NE, FIXTURE_GET(bus, Tile, tile));
			StationNeed(FIXTURE_GET(bus, Tile, tile) != stop && StationPathSize(bus) != 0 && bus->GetNumOrders() == 1, __LINE__);
			StationCost("removed-destination", Command<CMD_REMOVE_ROAD_STOP>::Do(exec, stop, 1, 1, RoadStopType::Bus, false));
			fmt::print(stderr, "STCMD removed-destination {} {} {}\n", FIXTURE_GET(bus, DestTile, dest_tile).base(), StationPathSize(bus), IsAnyRoadStopTile(stop));
			StationNeed(FIXTURE_GET(bus, DestTile, dest_tile) == TileIndex{} && StationPathSize(bus) == 0 && !IsAnyRoadStopTile(stop), __LINE__);
			fmt::print(stderr, "STCMD complete\n");
			current.Restore(); return true;
		}
		if (args[1] == "map-edges") {
			bool all_edges = true;
			DoCommandFlags edge_test = test; edge_test.Set(DoCommandFlag::Auto);
			for (Axis axis : {AXIS_X, AXIS_Y}) {
				TileIndex start = axis == AXIS_X ? TileXY(Map::MaxX() - 1, 8) : TileXY(8, Map::MaxY() - 1);
				uint8_t w = axis == AXIS_X ? 2 : 1, h = axis == AXIS_Y ? 2 : 1;
				for (uint dy = 0; dy < 2; dy++) for (uint dx = 0; dx < 2; dx++) SetTileHeight(start + TileDiffXY(dx, dy), 1);
				/* An obstacle on the first tile exposes early-error precedence. */
				MakeRoadNormal(start, ROAD_ALL, ROADTYPE_ROAD, INVALID_ROADTYPE, TownID(0), OWNER_TOWN, OWNER_NONE);
				auto rejected = [&](const char *label, const CommandCost &cost) {
					StationCost(label, cost);
					all_edges &= cost.Failed() && cost.GetErrorMessage() == INVALID_STRING_ID;
				};
				rejected("edge-rail", Command<CMD_BUILD_RAIL_STATION>::Do(edge_test, start, RAILTYPE_RAIL, AXIS_X, h, w, STAT_CLASS_DFLT, 0, NEW_STATION, true));
				rejected("edge-road", Command<CMD_BUILD_ROAD_STOP>::Do(edge_test, start, w, h, RoadStopType::Bus, false, DIAGDIR_NE, ROADTYPE_ROAD, ROADSTOP_CLASS_DFLT, 0, NEW_STATION, true));
				MakeClear(start, CLEAR_GRASS, 3);
				StationNeed(Command<CMD_BUILD_ROAD_STOP>::Do(exec, start, 1, 1, RoadStopType::Bus, false, DIAGDIR_NE, ROADTYPE_ROAD, ROADSTOP_CLASS_DFLT, 0, NEW_STATION, true).Succeeded(), __LINE__);
				rejected("edge-remove-test", Command<CMD_REMOVE_ROAD_STOP>::Do(test, start, w, h, RoadStopType::Bus, false));
				rejected("edge-remove-exec", Command<CMD_REMOVE_ROAD_STOP>::Do(exec, start, w, h, RoadStopType::Bus, false));
				all_edges &= IsBayRoadStopTile(start);
				if (IsBayRoadStopTile(start)) StationNeed(Command<CMD_REMOVE_ROAD_STOP>::Do(exec, start, 1, 1, RoadStopType::Bus, false).Succeeded(), __LINE__);
				fmt::print(stderr, "STCMD map-edge {} preserved {}\n", axis, all_edges);
			}
			StationNeed(all_edges, __LINE__);
			fmt::print(stderr, "STCMD complete\n");
			current.Restore(); return true;
		}
		if (args[1] == "road-stops") {
			StationRoadResolver(tile(25, 25), false, test, exec);
			/* Seven new single-part buses, built in a depot and placed by the fixture. */
			StationNeed(Command<CMD_BUILD_ROAD_DEPOT>::Do(exec, tile(4, 4), ROADTYPE_ROAD, DIAGDIR_NE).Succeeded(), __LINE__);
			EngineID engine = EngineID::Invalid();
			for (const Engine *e : Engine::IterateType(VEH_ROAD)) {
				if (engine == EngineID::Invalid() && IsEngineBuildable(e->index, VEH_ROAD, company->index) && e->VehInfo<RoadVehicleInfo>().roadtype == ROADTYPE_ROAD && !EngineFields(e).info.callback_mask.Test(VehicleCallbackMask::ArticEngine)) engine = e->index;
			}
			StationNeed(engine != EngineID::Invalid(), __LINE__);
			std::vector<RoadVehicle *> buses;
			for (int i = 0; i < 7; i++) {
				auto [cost, id, refit, capacity, cargo] = Command<CMD_BUILD_VEHICLE>::Do(exec, tile(4, 4), engine, false, INVALID_CARGO, INVALID_CLIENT_ID);
				StationNeed(cost.Succeeded() && RoadVehicle::Get(id)->Next() == nullptr, __LINE__);
				buses.push_back(RoadVehicle::Get(id));
				FIXTURE_SET(buses.back(), VehStatus, vehstatus, FIXTURE_GET(buses.back(), VehStatus, vehstatus).Reset(VehState::Hidden));
			}
			for (int x = 8; x < 17; x++) MakeRoadNormal(tile(x, 10), ROAD_X, ROADTYPE_ROAD, INVALID_ROADTYPE, TownID(0), OWNER_TOWN, OWNER_NONE);
			for (int y = 8; y < 15; y++) MakeRoadNormal(tile(20, y), ROAD_Y, ROADTYPE_ROAD, INVALID_ROADTYPE, TownID(0), OWNER_TOWN, OWNER_NONE);
			auto stop = [&](TileIndex t, bool drive, Axis axis, StationID join) {
				DiagDirection ddir = drive ? (axis == AXIS_X ? DIAGDIR_NE : DIAGDIR_SE) : DIAGDIR_NE;
				StationCost("road-stop", Command<CMD_BUILD_ROAD_STOP>::Do(exec, t, 1, 1, RoadStopType::Bus, drive, ddir, ROADTYPE_ROAD, ROADSTOP_CLASS_DFLT, 0, join, true));
				StationNeed(IsStationRoadStop(t), __LINE__);
			};
			auto remove = [&](TileIndex t) {
				StationCost("road-stop-remove", Command<CMD_REMOVE_ROAD_STOP>::Do(exec, t, 1, 1, RoadStopType::Bus, false));
				StationNeed(!IsAnyRoadStopTile(t), __LINE__);
			};
			/* X axis: alone, then a southern join that makes the new stop the parent. */
			stop(tile(11, 10), true, AXIS_X, NEW_STATION);
			StationID id = GetStationIndex(tile(11, 10));
			StationRoadEnter(buses[0], tile(11, 10), DIR_NE, TRACKDIR_X_NE);
			stop(tile(10, 10), true, AXIS_X, id);
			stop(tile(13, 10), true, AXIS_X, id);
			StationRoadEnter(buses[1], tile(13, 10), DIR_SW, TRACKDIR_X_SW);
			StationRoadStops("x-parts");
			/* Merge two occupied lines, then join one more tile from the north. */
			stop(tile(12, 10), true, AXIS_X, id);
			stop(tile(14, 10), true, AXIS_X, id);
			StationRoadStops("x-joined");
			/* Y axis, both directions. */
			stop(tile(20, 11), true, AXIS_Y, id);
			StationRoadEnter(buses[2], tile(20, 11), DIR_SE, TRACKDIR_Y_SE);
			stop(tile(20, 12), true, AXIS_Y, id);
			StationRoadEnter(buses[3], tile(20, 12), DIR_NW, TRACKDIR_Y_NW);
			stop(tile(20, 10), true, AXIS_Y, id);
			StationRoadStops("y-joined");
			/* Interior removal splits and rebuilds both lines; then head and tail. */
			remove(tile(12, 10));
			StationRoadStops("x-split");
			remove(tile(10, 10));
			remove(tile(14, 10));
			StationRoadStops("x-ends");
			/* Leaving through deletion, then the last tile of a line. */
			delete buses[3];
			remove(tile(20, 12));
			remove(tile(20, 10));
			StationRoadStops("y-ends");
			delete buses[2];
			remove(tile(20, 11));
			StationRoadStops("y-last");
			/* Bays: first bay, busy refusal, second bay, full refusal. */
			stop(tile(24, 4), false, AXIS_X, NEW_STATION);
			RoadStop *bay = nullptr;
			for (RoadStop *rs : FixtureRoadStops()) if (rs->xy == tile(24, 4)) bay = rs;
			StationNeed(bay != nullptr, __LINE__);
			StationRoadEnter(buses[4], tile(24, 4), DIR_SW, TRACKDIR_X_SW);
			StationRoadEnter(buses[5], tile(24, 4), DIR_SW, TRACKDIR_X_SW);
			bay->status.Reset(RoadStopStatusFlag::EntryBusy);
			StationRoadEnter(buses[5], tile(24, 4), DIR_SW, TRACKDIR_X_SW);
			StationRoadStops("bays");
			bay->status.Reset(RoadStopStatusFlag::EntryBusy);
			StationRoadEnter(buses[6], tile(24, 4), DIR_SW, TRACKDIR_X_SW);
			StationRoadStops("bays-full");
			/* Free bay 1, then admit the previously refused vehicle into it. */
#ifdef WITH_RUST
			openttd_rust_road_stop_leave(&GetRustSharedServices(), RustVehicle(buses[5]), buses[5]->GetRustState());
#else
			bay->Leave(buses[5]);
#endif
			delete buses[5];
			StationRoadStops("bays-freed");
			StationRoadEnter(buses[6], tile(24, 4), DIR_SW, TRACKDIR_X_SW);
			StationRoadStops("bays-reused");
			fmt::print(stderr, "STCMD complete\n");
			if (args.size() == 3) SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false);
			current.Restore(); return true;
		}
		if (args[1] == "railtype-63") {
			RailType last = RAILTYPE_RAIL;
			for (uint32_t label = 1; ; label++) {
				RailType rt = static_cast<RailType>(ReserveFixtureType<GSF_RAILTYPES>(label));
				if (rt == INVALID_RAILTYPE) break;
				CompanyMembers(company).avail_railtypes.Set(rt); last = rt;
			}
			StationNeed(last == 63, __LINE__);
			TileIndex plain = tile(1, 1);
			StationNeed(Command<CMD_BUILD_SINGLE_RAIL>::Do(exec, plain, last, TRACK_X, false).Succeeded(), __LINE__);
			for (DoCommandFlags flags : {test, exec}) {
				flags.Set(DoCommandFlag::Auto);
				auto cost = Command<CMD_BUILD_RAIL_STATION>::Do(flags, plain, last, AXIS_X, 1, 1, STAT_CLASS_DFLT, 0, NEW_STATION, true);
				StationCost("railtype-63", cost); StationNeed(cost.Succeeded(), __LINE__);
			}
			StationNeed(IsRailStationTile(plain) && GetRailType(plain) == last, __LINE__);
			/* Remove the synthetic type before saving; no external GRF is required. */
			StationNeed(Command<CMD_LANDSCAPE_CLEAR>::Do(exec, plain).Succeeded(), __LINE__);
			fmt::print(stderr, "STCMD railtype-63 overbuilt\nSTCMD complete\n");
			current.Restore(); return true;
		}
		auto rail = [&](DoCommandFlags f, TileIndex t, StationID join, uint8_t n = 2, uint8_t len = 3) { return Command<CMD_BUILD_RAIL_STATION>::Do(f, t, RAILTYPE_RAIL, AXIS_X, n, len, STAT_CLASS_DFLT, 0, join, true); };
		StationCost("rail-test", rail(test, tile(1, 1), NEW_STATION));
		StationCost("rail-build", rail(exec, tile(1, 1), NEW_STATION));
		StationNeed(IsRailStationTile(tile(1, 1)), __LINE__);
		StationID station = GetStationIndex(tile(1, 1));
		StationCost("rail-bridge-low", CheckBuildAbove_Station(tile(1, 1), test, AXIS_Y, 4));
		StationCost("rail-bridge-high", CheckBuildAbove_Station(tile(1, 1), test, AXIS_Y, 12));
		StationCost("rail-extension", rail(exec, tile(1, 3), station));
		StationCost("rail-invalid", rail(test, tile(1, 8), NEW_STATION, 0));
		StationCost("rail-overbuild", rail(test, tile(1, 1), NEW_STATION));
		StationCost("rename-test", Command<CMD_RENAME_STATION>::Do(test, station, "Migration station"));
		StationCost("rename", Command<CMD_RENAME_STATION>::Do(exec, station, "Migration station"));
		StationCost("move-sign", std::get<0>(Command<CMD_MOVE_STATION_NAME>::Do(exec, station, tile(1, 2))));
		StationCost("rename-missing", Command<CMD_RENAME_STATION>::Do(test, StationID::Invalid(), "Missing"));
		StationCost("terraform-rail", TerraformTile_Station(tile(1, 1), test, GetTileZ(tile(1, 1)), SLOPE_FLAT));
		StationCost("clear-auto", ClearTile_Station(tile(1, 1), DoCommandFlag::Auto));
		StationCost("rail-other", rail(exec, tile(7, 1), NEW_STATION, 1, 1));
		StationID other = GetStationIndex(tile(7, 1));
		StationCost("rename-duplicate", Command<CMD_RENAME_STATION>::Do(test, other, "Migration station"));
		/* Mixed ownership reaches the original accumulated-error/partial effects. */
		FIXTURE_FIELD(Station::Get(other), owner) = OWNER_NONE;
		StationCost("rail-partial-test", CmdRemoveFromRailStation(test, tile(1, 1), tile(7, 1), true));
		StationCost("rail-partial", CmdRemoveFromRailStation(exec, tile(1, 1), tile(7, 1), true));
		FIXTURE_FIELD(Station::Get(other), owner) = company->index;
		StationCost("clear-rail", Command<CMD_LANDSCAPE_CLEAR>::Do(exec, tile(7, 1)));
		StationCost("rail-delete", Command<CMD_REMOVE_FROM_RAIL_STATION>::Do(exec, tile(1, 2), tile(3, 4), true));
		StationCost("rail-reuse", rail(exec, tile(1, 1), StationID::Invalid(), 1, 2));
		fmt::print(stderr, "STCMD reuse {}\n", GetStationIndex(tile(1, 1)) == station);
		StationCost("waypoint-build", Command<CMD_BUILD_RAIL_WAYPOINT>::Do(exec, tile(1, 2), AXIS_X, 1, 2, STAT_CLASS_WAYP, 0, NEW_STATION, true));
		StationNeed(IsRailWaypointTile(tile(1, 2)), __LINE__);
		StationCost("waypoint-remove", Command<CMD_REMOVE_FROM_RAIL_WAYPOINT>::Do(exec, tile(1, 2), tile(1, 3), true));
		auto road = [&](DoCommandFlags f, TileIndex t, bool drive, StationID join) { return Command<CMD_BUILD_ROAD_STOP>::Do(f, t, 2, 1, RoadStopType::Bus, drive, DIAGDIR_NE, ROADTYPE_ROAD, ROADSTOP_CLASS_DFLT, 0, join, true); };
		StationCost("bay-test", road(test, tile(12, 1), false, NEW_STATION));
		StationCost("bay-build", road(exec, tile(12, 1), false, NEW_STATION));
		StationNeed(IsBayRoadStopTile(tile(12, 1)), __LINE__);
		StationCost("bay-bridge-low", CheckBuildAbove_Station(tile(12, 1), test, AXIS_Y, 4));
		StationCost("bay-bridge-high", CheckBuildAbove_Station(tile(12, 1), test, AXIS_Y, 12));
		StationCost("bay-remove", Command<CMD_REMOVE_ROAD_STOP>::Do(exec, tile(12, 1), 2, 1, RoadStopType::Bus, false));
		for (int x = 12; x < 14; x++) MakeRoadNormal(tile(x, 4), ROAD_X, ROADTYPE_ROAD, INVALID_ROADTYPE, TownID(0), OWNER_TOWN, OWNER_NONE);
		StationCost("drive-test", road(test, tile(12, 4), true, NEW_STATION));
		StationCost("drive-build", road(exec, tile(12, 4), true, NEW_STATION));
		StationNeed(IsDriveThroughStopTile(tile(12, 4)), __LINE__);
		StationCost("drive-remove", Command<CMD_REMOVE_ROAD_STOP>::Do(exec, tile(12, 4), 2, 1, RoadStopType::Bus, false));
		fmt::print(stderr, "STCMD road-owner {}\n", GetRoadOwner(tile(12, 4), RTT_ROAD) == OWNER_TOWN);
		StationCost("tram-test", Command<CMD_BUILD_ROAD_STOP>::Do(test, tile(12, 7), 1, 1, RoadStopType::Bus, true, DIAGDIR_NE, ROADTYPE_TRAM, ROADSTOP_CLASS_DFLT, 0, NEW_STATION, true));
		StationCost("tram-build", Command<CMD_BUILD_ROAD_STOP>::Do(exec, tile(12, 7), 1, 1, RoadStopType::Bus, true, DIAGDIR_NE, ROADTYPE_TRAM, ROADSTOP_CLASS_DFLT, 0, NEW_STATION, true));
		StationNeed(IsDriveThroughStopTile(tile(12, 7)), __LINE__);
		StationCost("tram-remove", Command<CMD_REMOVE_ROAD_STOP>::Do(exec, tile(12, 7), 1, 1, RoadStopType::Bus, false));
		StationCost("road-waypoint-test", Command<CMD_BUILD_ROAD_WAYPOINT>::Do(test, tile(12, 4), AXIS_X, 1, 1, ROADSTOP_CLASS_WAYP, 0, NEW_STATION, true));
		StationCost("road-waypoint-build", Command<CMD_BUILD_ROAD_WAYPOINT>::Do(exec, tile(12, 4), AXIS_X, 1, 1, ROADSTOP_CLASS_WAYP, 0, NEW_STATION, true));
		StationNeed(IsRoadWaypointTile(tile(12, 4)), __LINE__);
		StationCost("road-waypoint-remove", Command<CMD_REMOVE_FROM_ROAD_WAYPOINT>::Do(exec, tile(12, 4), tile(12, 4)));
		StationCost("airport-test", Command<CMD_BUILD_AIRPORT>::Do(test, tile(20, 1), AT_SMALL, 0, NEW_STATION, true));
		StationCost("airport-build", Command<CMD_BUILD_AIRPORT>::Do(exec, tile(20, 1), AT_SMALL, 0, NEW_STATION, true));
		StationNeed(IsAirportTile(tile(20, 1)), __LINE__);
		StationID airport = GetStationIndex(tile(20, 1));
		Backup<bool> noise_setting(_settings_game.economy.station_noise_level, true);
		uint distance; Town *nearest = AirportGetNearestTown(GetAirportSpec(AT_SMALL), FIXTURE_FIELD(Station::Get(airport), airport).rotation, tile(20, 1), AirportTileIterator(Station::Get(airport)), distance);
		Backup<uint16_t> noise(nearest->noise_reached, UINT16_MAX);
		auto noisy = Command<CMD_BUILD_AIRPORT>::Do(test, tile(20, 1), AT_SMALL, 0, NEW_STATION, true);
		StationCost("airport-noise-limit", noisy); StationNeed(noisy.GetErrorMessage() == STR_ERROR_LOCAL_AUTHORITY_REFUSES_NOISE, __LINE__);
		noise.Restore(); noise_setting.Restore();
		StationCost("airport-bridge-low", CheckBuildAbove_Station(tile(20, 1), test, AXIS_Y, 4));
		StationCost("airport-bridge-high", CheckBuildAbove_Station(tile(20, 1), test, AXIS_Y, 12));
		StationCost("airport-close-test", Command<CMD_OPEN_CLOSE_AIRPORT>::Do(test, airport));
		StationCost("airport-close", Command<CMD_OPEN_CLOSE_AIRPORT>::Do(exec, airport));
		StationCost("airport-open", Command<CMD_OPEN_CLOSE_AIRPORT>::Do(exec, airport));
		UpdateAirportsNoise();
		StationCost("airport-remove-test", Command<CMD_LANDSCAPE_CLEAR>::Do(test, tile(20, 1)));
		StationCost("airport-remove", Command<CMD_LANDSCAPE_CLEAR>::Do(exec, tile(20, 1)));
		/* A deterministic synthetic shoreline input, followed by real dock commands. */
		for (int y = 16; y < 23; y++) for (int x = 0; x < 8; x++) { SetTileHeight(tile(x, y), 0); MakeSea(tile(x, y)); }
		SetTileHeight(tile(3, 16), 1); SetTileHeight(tile(4, 16), 1); MakeClear(tile(3, 16), CLEAR_GRASS, 3);
		StationCost("dock-invalid", Command<CMD_BUILD_DOCK>::Do(test, tile(9, 16), NEW_STATION, true));
		StationCost("dock-test", Command<CMD_BUILD_DOCK>::Do(test, tile(3, 16), NEW_STATION, true));
		StationCost("dock-build", Command<CMD_BUILD_DOCK>::Do(exec, tile(3, 16), NEW_STATION, true));
		StationNeed(IsDockTile(tile(3, 16)), __LINE__);
		Station *dock = Station::GetByTile(tile(3, 16));
		StationCost("dock-bridge-low", CheckBuildAbove_Station(tile(3, 16), test, AXIS_Y, 4));
		StationCost("dock-bridge-high", CheckBuildAbove_Station(tile(3, 16), test, AXIS_Y, 12));
		UpdateStationDockingTiles(dock); CheckForDockingTile(tile(3, 18));
		fmt::print(stderr, "STCMD docking {}\n", IsPossibleDockingTile(tile(3, 18)));
		StationCost("dock-remove-test", Command<CMD_LANDSCAPE_CLEAR>::Do(test, tile(3, 16)));
		StationCost("dock-remove", Command<CMD_LANDSCAPE_CLEAR>::Do(exec, tile(3, 16)));
		Industry *industry = FixtureNewIndustry(); industry->location = TileArea(tile(20, 20), 1, 1); industry->town = *Towns().Iterate().begin(); industry->type = 5;
		MakeIndustry(tile(20, 20), industry->index, 0, 0, WaterClass::Sea);
		BuildOilRig(tile(20, 20)); StationNeed(IsOilRig(tile(20, 20)), __LINE__);
		fmt::print(stderr, "STCMD oilrig {}\n", industry->neutral_station != nullptr);
		DeleteOilRig(tile(20, 20)); StationNeed(industry->neutral_station == nullptr, __LINE__); FixtureDeleteIndustry(industry);
		ChangeTileOwner(tile(1, 1), company->index, company->index);
		fmt::print(stderr, "STCMD complete\n");
		if (args.size() == 3) SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false);
	}
	current.Restore(); return true;
}
extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv() { __real__Z22IConsoleStdLibRegisterv(); IConsole::CmdRegister("stations_scenario", StationCommands); }
"""


RELOADS = {
    "spatial602-reload": ("spatial602", "spatial602-inspect"),
    "owner562-names-reload": ("owner562-names", "owner562-names-inspect"),
    "owner562-arctic-reload": ("owner562-arctic", "owner562-arctic-inspect"),
    "owner562-tropic-reload": ("owner562-tropic", "owner562-tropic-inspect"),
    "owner562-delete-reload": ("owner562-delete-stage", "owner562-delete-inspect"),
    "airport-definitions-reload": (
        "airport-definitions",
        "airport-definitions-inspect",
    ),
    "reload": ("commands", "inspect"),
    "definitions-reload": ("definitions", "definitions-inspect"),
    "definitions-reordered": ("definitions", "definitions-inspect"),
    "definitions-missing": ("definitions", "definitions-missing-inspect"),
    "road-stops-reload": ("road-stops", "road-stops-inspect"),
    "resolver-reload": ("resolver", "resolver-inspect"),
    "airport-reload": ("airport", "airport-inspect"),
    "catchment-reload": ("catchment", "catchment-inspect"),
    "waypoints-reload": ("waypoints", "waypoints-inspect"),
}
# Road stop owner (road_stop.rs) branches; cache checks run only with desync snapshots.
ROAD_STOPS = (
    "clear_head clear_last clear_split clear_tail enter_bay0 enter_bay1 enter_drive"
    " enter_refused leave_bay leave_drive make_alone make_join make_merge make_parent rebuild"
    " rebuild_vehicle"
).split()


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    import probe

    import migration

    from .console_adapter import console_adapter, link_target

    folder.mkdir(parents=True, exist_ok=True)
    migration.ensure_reference()
    original = (migration.REFERENCE / "src/town_cmd.cpp").read_text()
    (folder / "station602-town-original.hpp").write_text(
        "\n".join(
            probe.body(original, signature)
            for signature in (
                "template <typename Func>\nstatic void ForAllStationsNearTown(",
                "static void UpdateTownRating(",
                "static int CountActiveStations(",
            )
        )
    )
    target = "openttd-rust" if (build / "openttd-rust").exists() else "openttd"
    news = [
        line.split()[-1]
        for line in subprocess.check_output(
            ["nm", str(build / target)], text=True
        ).splitlines()
        if " T _Z11AddNewsItem" in line
    ]
    if len(news) != 1:
        raise RuntimeError(
            "station crash observation needs the canonical AddNewsItem symbol"
        )
    source = folder / "station-commands.cpp"
    source.write_text(
        COMMAND_SOURCE.replace(
            "// TYPE_RESERVE_FIXTURE",
            (ROOT / "tools/simulation/change-info-fixture.hpp").read_text()
            + (ROOT / "tools/simulation/type-reserve-fixture.hpp")
            .read_text()
            .replace('#include "change-info-fixture.hpp"\n', ""),
        ).replace(
            "// OWNER399",
            (ROOT / "tools/simulation/station-resolver-console.hpp").read_text()
            + (ROOT / "tools/simulation/airport-resolver-console.hpp").read_text()
            + (ROOT / "tools/simulation/station-lifecycle-console.hpp").read_text()
            + (ROOT / "tools/simulation/station-spatial-console.hpp")
            .read_text()
            .replace("STATION602_NEWS_SYMBOL", news[0]),
        )
    )
    return console_adapter(
        build,
        folder,
        env,
        source,
        "stations",
        wraps=(
            ()
            if link_target(build) == "openttd-rust"
            else (
                "_ZN2AI8NewEventE6PoolIDIh12CompanyIDTagLh15ELh255EEP11ScriptEvent",
                "_ZN4Game8NewEventEP11ScriptEvent",
            )
        )
        + (
            "_Z16SndPlayVehicleFxtPK7Vehicle",
            news[0],
            # The definitions check records what the two drawing consumers draw.
            "_Z17DrawCommonTileSeqPK8TileInfoPK15DrawTileSprites18TransparencyOptionijjb",
            "_Z22DrawCommonTileSeqInGUIiiPK15DrawTileSpritesijjb",
            "_Z10DrawSpritejjiiPK9SubSprite9ZoomLevel",
            "_Z16DrawGroundSpritejjPK9SubSpriteii",
        ),
        replace_objects=("/src/station_cmd.cpp.o",),
        native_test_support=True,
    )


def definition_grfs(folder: Path, reordered: bool = False) -> None:
    """File-loaded station, rail-waypoint, road-stop and road-waypoint definitions."""
    from .newgrf_loading import grf, info

    folder.mkdir(parents=True, exist_ok=True)

    def word(value: int) -> bytes:
        return struct.pack("<H", value)

    def dword(value: int) -> bytes:
        return struct.pack("<I", value)

    def prop(feature: int, local: int, properties: list[tuple[int, bytes]]) -> bytes:
        return bytes((0, feature, len(properties), 1, local)) + b"".join(
            bytes((key,)) + value for key, value in properties
        )

    def group(feature: int, index: int, value: int) -> bytes:
        result = word(0x8000 | value)
        return (
            bytes((2, feature, index, 0x81, 0x1A, 0, 0xFF, 1))
            + result
            + b"\0\xff"
            + result
        )

    def mapping(
        feature: int,
        local: int,
        default: int,
        specific: Sequence[tuple[int, int]] = (),
    ) -> bytes:
        return (
            bytes((3, feature, 1, local, len(specific)))
            + b"".join(bytes((cargo,)) + word(index) for cargo, index in specific)
            + word(default)
        )

    # ReadSpriteLayout of one building sprite with flags (0x41): the ground, then a sprite
    # with TLF_SPRITE, its offset, extent and the register of its sprite offset.
    registered_layout = (
        b"\x41"
        + word(1)
        + word(0)
        + word(0)
        + word(2)
        + word(0)
        + word(0x02)
        + bytes((0, 0, 0, 1, 1, 1, 0x42))
    )
    actions = [
        info(b"S484"),
        bytes((13, 0, 0, 255, 255)) + dword(int(reordered)),
        prop(8, 0, [(0x18, b"owner484/badge\0")]),
        # The file's own badge, which FinaliseBadges adds to every spec the file defines.
        prop(8, 1, [(0x18, b"newgrf/53343834\0")]),
    ]
    for feature in (4, 20):
        actions += [group(feature, index, 0x400 + index) for index in range(3)]
    actions += [
        prop(
            4,
            0,
            [
                (8, b"OLD4"),
                (0x1C, word(0xD000)),
                (0x1D, word(0xD001)),
                (
                    9,
                    b"\3"
                    + dword(1)
                    + bytes((1, 2, 3, 4, 5, 6))
                    + dword(0x80000002)
                    + b"\x80"
                    + bytes(8),
                ),
                (0x1F, word(3) + word(0) + word(0) + word(99)),
                (0x0E, b"\2\1\1\3\0\0"),
                (0x11, b"\x55"),
                (0x14, b"\xaa"),
                (0x15, b"\0"),
                (0x12, dword(1)),
                (0x16, b"\4\0"),
                (0x17, b"\2"),
                (0x18, word(1)),
                (0x20, b"\3\4\5\6"),
                (0x21, b"\2\1\2"),
            ],
        ),
        prop(4, 0, [(8, b"NEW4")]),
        prop(4, 1, [(8, b"NEW4"), (0x0A, b"\0"), (0x0A, b"\1"), (0x0F, b"\0")]),
        prop(
            4,
            2,
            [
                (8, b"\xffWP4"),
                (0x1A, b"\2\0" + dword(1) + b"\0" + dword(2)),
                (0x12, dword(1)),
                # A two-tile waypoint layout whose pieces differ from the default ones.
                (0x0E, b"\1\2\0\6\0\0"),
                # Bridges may pass over the custom pieces 0 and 6, not over the default 2.
                (0x20, b"\7\1\1\0\0\0\0\1"),
            ],
        ),
        # An advanced layout with one building sprite whose sprite offset comes from register
        # 0x42, and an unpublished copy of it (property 0A).
        prop(4, 3, [(8, b"NEW4"), (0x1A, b"\2" + registered_layout * 2)]),
        prop(4, 4, [(8, b"NEW4"), (0x0A, b"\3")]),
        prop(
            20,
            0,
            [
                (8, b"OLD4"),
                (9, b"\2"),
                (0x0A, word(0xD002)),
                (0x0B, word(0xD003)),
                (0x16, word(1) + word(0)),
                (0x0C, b"\3"),
                (0x0D, dword(1)),
                (0x0E, b"\4\0"),
                (0x0F, b"\2"),
                (0x10, word(1)),
                (0x13, b"\7\1\2\3\4\5\6\7"),
                # Seven tiles of pillars: the seventh byte is read and discarded.
                (0x14, b"\7\1\2\3\4\5\6\7"),
                (0x15, b"\x20\x18"),
            ],
        ),
        prop(
            20, 1, [(8, b"\xffRW4"), (9, b"\2"), (0x0D, dword(1)), (0x15, b"\x18\x20")]
        ),
        bytes((4, 4, 0xFF, 4))
        + word(0xD000)
        + b"Station 484\0Class 484\0Road stop 484\0Road class 484\0",
    ]
    actions.append(prop(20, 0, [(8, b"RST4")]))
    publication = ((4, 0), (4, 1), (4, 2), (20, 0), (20, 1))
    for feature, local in reversed(publication) if reordered else publication:
        actions += [mapping(feature, local, 0), mapping(feature, local, 1, [(0, 2)])]
    (folder / "stations.grf").write_bytes(grf(actions, 1))
    (folder / "invalid-layout.grf").write_bytes(
        grf(
            [
                info(b"L484"),
                prop(4, 0, [(8, b"DFLT")]),
                prop(4, 0, [(0x1A, b"\2\x40" + dword(1) + word(0x10))]),
            ],
            1,
        )
    )
    for feature, ident, name in (
        (4, b"B484", "broken-station"),
        (20, b"R484", "broken-road"),
    ):
        (folder / (name + ".grf")).write_bytes(
            grf(
                [
                    info(ident),
                    prop(feature, 0, [(8, b"DFLT")]),
                    prop(feature, 0, [(0x16 if feature == 4 else 0x0E, b"\x09")]),
                ],
                1,
            )
        )


def airport_definition_grfs(folder: Path) -> None:
    """Real parser files include usable layouts, callbacks and exhausted publication."""
    from .newgrf_loading import grf, info

    folder.mkdir(parents=True, exist_ok=True)

    def word(value: int) -> bytes:
        return struct.pack("<H", value)

    def prop(feature: int, local: int, properties: list[tuple[int, bytes]]) -> bytes:
        return bytes((0, feature, len(properties), 1, local)) + b"".join(
            bytes((key,)) + value for key, value in properties
        )

    def callback(feature: int) -> bytes:
        result = word(0x8003)
        return (
            bytes((2, feature, 0, 0x81, 0x1A, 0, 0xFF, 1)) + result + b"\0\xff" + result
        )

    # Country airport tiles from airport_defaults.h preserve its native hangar/FSM.
    tiles = (35, 34, 33, 43, 39, 38, 37, 36, 42, 41, 41, 40)
    layout = b"\1" + struct.pack("<I", 0xFFFFFFFF) + b"\0"
    for index, gfx in enumerate(tiles):
        layout += bytes((index % 4, index // 4, gfx)) if index else b"\0\0\xfe\0\0"
    layout += b"\0\x80"
    actions = [
        info(b"A492"),
        prop(8, 0, [(0x18, b"owner492/badge\0")]),
        prop(
            17,
            0,
            [
                (8, b"\0"),
                (8, b"\1"),
                (9, b"\0"),
                (0x0E, b"\x03"),
                (0x0F, b"\x08\0"),
                (0x10, b"\0"),
                (0x11, b"\1"),
                (0x12, word(1) + word(0)),
            ],
        ),
        callback(17),
        bytes((3, 17, 1, 0, 0)) + word(0),
        prop(
            13,
            0,
            [
                (8, b"\0"),
                (8, b"\1"),
                (0x0A, layout),
                (0x0C, word(0) + word(0xFFFF)),
                (0x0D, b"\0"),
                (0x0E, b"\xff"),
                (0x0F, b"\x07"),
                (0x10, word(0xD000)),
                (0x11, word(123)),
                (0x12, word(1) + word(0)),
            ],
        ),
        bytes((4, 13, 0xFF, 1)) + word(0xD000) + b"Airport 492\0",
    ]
    (folder / "airports.grf").write_bytes(grf(actions, 1))
    (folder / "competing.grf").write_bytes(
        grf(
            [
                info(b"C492"),
                prop(17, 0, [(8, b"\0"), (9, b"\0")]),
                prop(13, 0, [(8, b"\0")]),
            ],
            1,
        )
    )
    for feature, identifier, name, property_id, payload in (
        (13, b"B492", "broken-airport", 0x0C, b"\x34\x12"),
        (17, b"T492", "broken-tile", 0x0F, b"\x07"),
    ):
        (folder / (name + ".grf")).write_bytes(
            grf(
                [
                    info(identifier),
                    prop(feature, 0, [(8, b"\0"), (property_id, payload)]),
                ],
                1,
            )
        )
    exhausted = [info(b"E492")]
    exhausted += [
        prop(17, local, [(8, b"\0"), (0x0F, b"\x13\0")]) for local in range(183)
    ]
    exhausted += [prop(13, local, [(8, b"\0")]) for local in range(119)]
    (folder / "exhausted.grf").write_bytes(grf(exhausted, 1))


def install(scenario: Scenario, run_dir: Path) -> None:
    if folder := scenario.get("station_definition_dir"):
        from . import newgrf_loading
        from .newgrf_loading import install as install_grfs

        # newgrf_loading.install reads only the fixture folder.
        install_grfs(
            cast(newgrf_loading.Scenario, {"loading_fixture_dir": folder}), run_dir
        )


def prepare_commands(
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: core.Result,
) -> Scenario:
    folder = out / scenario["name"] / "input"
    source = Path(scenario["save"])
    read_save(source)
    if scenario["station_commands"].startswith("airport-definitions"):
        airport_definition_grfs(folder / "grfs")
        scenario = {**scenario, "station_definition_dir": str(folder / "grfs")}
    if scenario["station_commands"].startswith("definitions"):
        definition_grfs(folder / "grfs")
        scenario = {**scenario, "station_definition_dir": str(folder / "grfs")}
    executables = prepared_console("stations", adapter, binaries, builds, folder, env)
    if binaries["candidate"] == binaries["reference"]:
        executables["candidate"] = executables["reference"]
    scenario = {**scenario, "save": str(source), "executables": executables}
    extra = f' "{folder / "grfs"}"' if "station_definition_dir" in scenario else ""
    # Reload modes capture the command fixture's save, then inspect it after load.
    capture, inspect = RELOADS.get(scenario["station_commands"], (None, None))
    if capture:
        saves = {role: folder / role / "stations.sav" for role in executables}

        def capture_scenario(role: str) -> Scenario:
            return {
                **scenario,
                "console": [
                    f'stations_scenario {capture}{extra} "{saves[role]}"',
                    "unpause",
                ],
            }

        runs = core.capture_pair(
            capture_scenario,
            executables,
            builds,
            folder,
            timeout,
            env,
        )
        logs = {}
        for role, run in runs.items():
            if (
                run["exit"]
                or not saves[role].is_file()
                or "STCMD complete" not in run["log"]
            ):
                raise RuntimeError("station reload capture failed")
            if capture == "spatial602":
                check_spatial602(run["log"], False)
            require_road_stop_clear_cost(capture, run["log"])
            logs[role] = [line for line in run["log"] if line.startswith("STCMD ")]
        differences = core.compare_saves(
            saves["reference"],
            saves["candidate"],
            scenario["name"],
            10,
            result["stats"],
        )
        if differences or logs["reference"] != logs["candidate"]:
            raise RuntimeError("station reload input differs")
        if scenario["station_commands"] == "definitions-reordered":
            definition_grfs(folder / "grfs", reordered=True)
        elif scenario["station_commands"] == "definitions-missing":
            (folder / "grfs/stations.grf").unlink()
        return {
            **scenario,
            "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
            "console": [f"stations_scenario {inspect}", "unpause"],
        }
    return {
        **scenario,
        "console": [
            "stations_scenario " + scenario["station_commands"] + extra,
            "unpause",
        ],
    }


def check_definitions(scenario: Scenario, run: core.Run) -> None:
    """Require the file-loaded station definitions' evidence and completion."""
    markers = (
        ("identity", "missing")
        if scenario["station_commands"] == "definitions-missing"
        else (
            "registry",
            "layout",
            "identity",
            "callbacks",
            "occupied",
            "rng",
            "malformed",
            # The custom sequence each drawing consumer draws through the layout's span.
            "draw map ",
            "draw gui ",
        )
    )
    for marker in markers:
        if not any(
            line.startswith("STCMD definitions-" + marker) for line in run["log"]
        ):
            raise RuntimeError("file-loaded station evidence missing: " + marker)
    require_road_stop_clear_cost(scenario["station_commands"], run["log"])
    if "STCMD complete" not in run["log"]:
        raise RuntimeError("file-loaded station scenario did not complete")


def require_road_stop_clear_cost(commands: str, log: list[str]) -> None:
    """Require the priced removal of the loaded road stop in a fresh definitions run."""
    if commands != "definitions":
        return
    if not any(line.startswith("STCMD cost definition-road-clear ") for line in log):
        raise RuntimeError("road stop clear cost evidence missing")


def check_airport_definition_state(snapshots: list[Path], log: list[str]) -> None:
    """Require saved custom identities and actual flight after the build commands."""
    state = read_save(snapshots[-1])
    grfid = int.from_bytes(b"A492", "little")
    for chunk, index in (("APID", 10), ("ATID", 74)):
        row = core.rows(state, chunk).get(index)
        if row is None or tuple(
            row[field] for field in ("grfid", "entity_id", "substitute_id")
        ) != (grfid, 0, 0):
            raise RuntimeError("airport definition identity absent from " + chunk)
    line = next(line for line in log if line.startswith("STCMD airport-def-plane "))
    vehicle, x, y, z = map(int, line.split()[2:])
    row = core.rows(state)[vehicle]
    prefix = "aircraft[0]/common[0]/"
    if tuple(row[prefix + field] for field in ("x_pos", "y_pos", "z_pos")) == (x, y, z):
        raise RuntimeError("file-loaded airport aircraft did not move")


def check_spatial602(log: list[str], reload: bool) -> None:
    phases = (
        ["reload"]
        if reload
        else ["build", "move-unchanged", "move-away", "move-back", "remove", "reuse"]
    )
    markers = [f"STCMD spatial602-visit {phase} " for phase in phases]
    markers += [
        "STCMD spatial602-visit zero ",
        "STCMD spatial602-visit edge ",
        "STCMD owner562-rng spatial602-before ",
        "STCMD owner562-rng spatial602 ",
        "STCMD complete",
    ]
    markers += [
        f"STCMD spatial602-town {value} " for value in (-32768, -1000, 999, 32767)
    ]
    markers += [
        f"STCMD spatial602-rating {radius} {amount} "
        for radius in (0, 1, 2, 8)
        for amount in (-160, -1, 0, 1, 255)
    ]
    markers += [
        f"STCMD spatial602-animation {axis} {blocked} {area} "
        for axis in (0, 1)
        for blocked in ("false", "true")
        for area in (0, 1, 2)
    ]
    markers += [
        f"STCMD spatial602-random {axis} {blocked} {area} "
        for axis in (0, 1)
        for blocked in ("false", "true")
        for area in (1, 2)
    ]
    if reload:
        markers += ["STCMD spatial602-crash-reload 40"]
    else:
        markers += [
            "STCMD spatial602-crash-input 20 ",
            "STCMD spatial602-crash-event ai-event ",
            "STCMD spatial602-crash-event game-event ",
            "STCMD spatial602-crash 0 ai-event 200",
            "STCMD spatial602-crash 1 game-event 200",
            "STCMD spatial602-crash 2 news 200",
            "STCMD spatial602-crash 3 sound 40",
            "STCMD owner562-rng spatial602-crash ",
            "STCMD spatial602-stop occupied-articulated ",
            "STCMD spatial602-collisions true true",
            "STCMD spatial602-deleted-tie ",
            "STCMD spatial602-waypoint ",
        ]
        markers += [
            f"STCMD spatial602-stop {bus} {incompatible} "
            for bus in ("true", "false")
            for incompatible in ("false", "true")
        ]
        markers += [
            f"STCMD spatial602-rail {axis} {blocked} {area} "
            for axis in (0, 1)
            for blocked in ("false", "true")
            for area in (0, 1, 2)
        ]
    for marker in markers:
        rows = [line for line in log if line.startswith(marker)]
        if len(rows) != 1:
            raise RuntimeError(
                "missing or duplicate station spatial observation: " + marker
            )
        payload = rows[0][len(marker) :]
        if "-visit " in marker:
            members = "*" if any(p in marker for p in ("zero ", "edge ")) else "+"
            pattern = rf"\d+ \d+(?: \d+:(?:true|false):-?\d+){members}"
        elif "-rating " in marker:
            pattern = rf"\d+:\d+(?: \d+:\d+){{{18 if reload else 19}}}"
        elif any(p in marker for p in ("-animation ", "-random ")):
            pattern = r"(?:\d+:\d+ ){6}rng \d+ \d+ \d+ \d+"
        elif "-crash-event " in marker:
            pattern = r"type \d+ id 21 site 10005 reason 1 victims \d+ expected \d+ rng \d+ \d+"
        elif "-crash-input " in marker:
            pattern = r"\d+ \d+ \d+ \d+ \d+"
        elif "-rng " in marker:
            pattern = r"\d+ \d+ \d+ \d+"
        elif any(p in marker for p in ("-rail ", "-waypoint ")):
            pattern = r"\d+ \d+ \d+"
        elif any(p in marker for p in ("-town ", "-stop ", "-deleted-tie ")):
            pattern = r"\d+ -?\d+"
        else:
            pattern = ""
        if re.fullmatch(pattern, payload) is None:
            raise RuntimeError("incomplete station spatial observation: " + rows[0])


def check_commands(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if scenario["station_commands"].startswith("spatial602"):
        check_spatial602(run["log"], scenario["station_commands"].endswith("reload"))
        return
    if scenario["station_commands"].startswith("owner562-"):
        kind = scenario["station_commands"].split("-")[1]
        required = {
            "names": "STCMD owner562-name ",
            "arctic": "STCMD owner562-ground true 3 false 1",
            "tropic": "STCMD owner562-ground false 3 true 1",
            "delete": "STCMD owner562-delete after 5 1 0",
        }[kind]
        if not any(line.startswith(required) for line in run["log"]):
            raise RuntimeError("station owner fixture did not reach " + kind)
        if "STCMD complete" not in run["log"] or not any(
            line.startswith("STCMD owner562-rng ") for line in run["log"]
        ):
            raise RuntimeError("station owner fixture lacks completion or RNG evidence")
        return
    if scenario["station_commands"].startswith("airport-definitions"):
        markers = [
            "registry",
            "class",
            "spec",
            "layout",
            "tile-map",
            "callbacks",
            "occupied",
            "plane",
            "rng",
        ]
        if not scenario["station_commands"].endswith("reload"):
            markers += ["partial-state", "exhaustion"]
        for marker in markers:
            if not any(
                line.startswith("STCMD airport-def-" + marker) for line in run["log"]
            ):
                raise RuntimeError("file-loaded airport evidence missing: " + marker)
        if "STCMD complete" not in run["log"]:
            raise RuntimeError("file-loaded airport scenario did not complete")
        check_airport_definition_state(run["snapshots"], run["log"])
        return
    if scenario["station_commands"].startswith("definitions"):
        check_definitions(scenario, run)
        return
    if scenario["station_commands"] == "linkgraph":
        core.branch_witnesses(
            scenario,
            run,
            role,
            "linkgraph",
            [
                "merge",
                "remove_last",
                "remove_nonlast",
                "restrict",
                "release",
                "compress",
            ],
        )
    required = (
        ["rename"]
        if scenario["station_commands"] == "reload"
        else [
            "build_rail",
            "build_road",
            "build_airport",
            "remove_airport",
            "build_dock",
            "remove_dock",
            "build_oilrig",
            "delete_oilrig",
            "check_docking",
            "rename",
            "move_name",
            "change_owner",
            "clear",
            "terraform",
            "remove_road_tile",
            "remove_rail_area",
            "join",
            "reuse",
            "partial_rail",
            "build_above",
        ]
    )
    fidelity = {
        "removed-destination": (
            ["remove_road_tile"],
            ["STCMD removed-destination 0 0 false"],
        ),
        "map-edges": (
            ["build_rail", "build_road", "remove_road_tile"],
            ["STCMD map-edge 0 preserved true", "STCMD map-edge 1 preserved true"],
        ),
        "railtype-63": (["build_rail"], ["STCMD railtype-63 overbuilt"]),
    }
    if scenario["station_commands"] in fidelity:
        required, evidence = fidelity[scenario["station_commands"]]
        for line in evidence:
            if line not in run["log"]:
                raise RuntimeError("station fidelity witness missing: " + line)
    if scenario["station_commands"].startswith("road-stops"):
        reload = scenario["station_commands"] == "road-stops-reload"
        required = [] if reload else ["build_road", "remove_road_tile"]
        branches = ["after_load", "rebuild_vehicle"] if reload else ROAD_STOPS
        cached = ["integrity"] if mode == "snapshots" else []
        core.branch_witnesses(scenario, run, role, "road_stop", branches + cached)
        core.branch_witnesses(
            scenario,
            run,
            role,
            "movement",
            [] if reload else ["road_stop_admit", "road_stop_refuse"],
        )
        core.branch_witnesses(
            scenario,
            run,
            role,
            "occupancy",
            ["insert", "reset"] + ([] if reload else ["same_bucket"]),
        )
    if scenario["station_commands"].startswith("waypoints"):
        required = []
        branches = (
            ["rename"]
            if scenario["station_commands"].endswith("reload")
            else [
                "build_rail",
                "build_road",
                "axis_rail",
                "axis_road",
                "reuse",
                "tie",
                "rename",
                "move_name",
                "validate",
            ]
        )
        core.branch_witnesses(scenario, run, role, "waypoint_command", branches)
    if scenario["station_commands"].startswith("airport"):
        required = (
            [] if scenario["station_commands"].endswith("reload") else ["build_airport"]
        )
        markers = [
            "airport-built",
            "airport-animation",
            "airport-parent",
            "airport-variable airport",
            "airport-variable tile",
            "airport-variable preview",
            "airport-variable nowhere",
            "airport-date",
            "airport-storage-zero",
            "airport-roots live-default purchase",
            "airport-parameter",
            "airport-relative-wrap",
            "airport-town",
            "airport-random",
            "airport-id",
            "airport-offset",
            "airport-selection",
            "airport-state",
        ]
        if not scenario["station_commands"].endswith("reload"):
            markers += [
                "cost airport-admission",
                "airport-bounds",
                "cost airport-build-test",
                "cost airport-build",
            ]
        for marker in markers:
            if not any(line.startswith("STCMD " + marker) for line in run["log"]):
                raise RuntimeError("airport runtime witness missing: " + marker)
    if scenario["station_commands"].startswith("resolver"):
        required = (
            [] if scenario["station_commands"].endswith("reload") else ["build_rail"]
        )
        for marker in [
            "resolver-cache " + v for v in ("40", "41", "45", "46", "47", "49")
        ] + [
            "resolver-rng lower",
            "resolver-rng cases",
            "resolver-rng empty",
            "resolver-rng combined",
            "resolver-rng all",
            "resolver-rng waypoint",
            "cost resolver-slope",
            "resolver-reconstruction",
            "resolver-variable station",
            "resolver-variable waypoint",
            "resolver-variable purchase",
            "resolver-variable slope-x",
            "resolver-variable slope-y",
            "resolver-parent",
            "resolver-scope-fallback",
            "callback-town-station",
            "callback-town-tile",
            "callback-town-none",
            "resolver-root",
            "resolver-root-null",
            "resolver-state",
            "resolver-real-empty",
            "cost resolver-slope-policy",
            "resolver-variable terrain-live",
            "resolver-variable terrain-null",
        ]:
            if not any(line.startswith("STCMD " + marker) for line in run["log"]):
                raise RuntimeError("station resolver witness missing: " + marker)
    if scenario["station_commands"].startswith(("road-stops", "waypoints")):
        waypoint = scenario["station_commands"].startswith("waypoints")
        kind = str(waypoint).lower()
        reload = scenario["station_commands"].endswith("reload")
        markers = (
            [f"STCMD resolver-reload {kind} missing reattached cache"]
            if reload
            else [
                f"STCMD resolver-roots {kind} ordered purchase default",
                f"STCMD resolver-parent-towns {kind} station tile",
                f"STCMD resolver-gating {kind} cached cargo all-empty",
                f"STCMD resolver-lifecycle {kind} test execute reuse full partial clear shrink",
            ]
        )
        for marker in markers:
            if marker not in run["log"]:
                raise RuntimeError("road-stop owner evidence missing: " + marker)
        if not reload and sum(
            line.startswith("STCMD resolver-mask ") for line in run["log"]
        ) != (9 if waypoint else 15):
            raise RuntimeError("road-stop owner reseed matrix incomplete")
    if scenario["station_commands"].startswith("catchment"):
        reload = scenario["station_commands"].endswith("reload")
        required = [] if reload else ["build_rail", "build_road", "build_oilrig"]
        phases = (
            ["reloaded", "reloaded-mutated"]
            if reload
            else [
                "houses-before",
                "rail",
                "houses-after",
                "truck",
                "spread-refused",
                "spread-ok",
                "industry",
                "unmodified",
                "modified",
                "rig-before",
                "rig-serve",
                "rig-neutral",
                "rig-serve-again",
                "rig-removed",
                "hole",
                "edge",
                "house-cleared",
            ]
        )
        for phase in phases:
            if not any(
                line.startswith(f"STCMD catchment {phase} station ")
                for line in run["log"]
            ):
                raise RuntimeError("catchment phase missing: " + phase)
        cargo = ["reloaded"] if reload else ["industry", "rig-neutral", "final"]
        for label in cargo:
            if not any(
                line.startswith(f"STCMD catchment-cargo {label} ")
                for line in run["log"]
            ):
                raise RuntimeError("catchment cargo phase missing: " + label)
    if scenario["station_commands"] != "linkgraph":
        core.branch_witnesses(scenario, run, role, "station_command", required)
    lines = [line for line in run["log"] if line.startswith("STCMD ")]
    expected = (
        "STCMD reloaded"
        if scenario["station_commands"] == "reload"
        else "STCMD complete"
    )
    if not any(line.startswith(expected) for line in lines):
        raise RuntimeError("station command scenario did not complete")
