"""Road commands on a real map, and the construction of the road crash saves."""

import hashlib
import json
import shutil
from pathlib import Path
from types import ModuleType
from typing import NotRequired, cast

from . import continuation, core, signals
from .core import ROOT, copy_runtime, decode_element, patch, read_save

ROAD = "roadveh[0]/"
COMMON = ROAD + "common[0]/"


class Scenario(signals.Scenario):
    """road_commands scenarios reuse the signal fixture (prepare)."""

    road_commands: NotRequired[str]
    road_setup: NotRequired[str]


def install(scenario: Scenario, run_dir: Path) -> None:
    """The setup AI of prepare_crossing's unnamed game."""
    if setup := scenario.get("road_setup"):
        ai = core.install_ai(
            scenario, run_dir, "road-crossing", f'ROAD_SETUP <- "{setup}";\n'
        )
        shutil.copy2(ai / "setup.nut", ai / "main.nut")


def scenarios(soak: bool) -> list[Scenario]:
    del soak
    return [
        {
            "name": f"roads-commands-{variant}",
            "kind": "save",
            "save": str(ROOT / "migration/saves/padhattan-ridge-1996.sav"),
            "road_commands": variant,
            "short_checkpoint": True,
            "ticks": ticks,
            "console": [f"road_commands {argument}", "unpause"],
        }
        for variant, argument, ticks in (
            ("reload", "build", 74),
            # Front trams reach dead ends whose turn-around build query
            # succeeds (the tram waits) or is refused (it turns short).
            ("tram", "tram", 300),
        )
    ]


def check_tram(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
    lines: list[str],
) -> None:
    """Both executables: the buildable dead end holds its tram, unturned, at the
    last X_SW frame. Candidate: the controller's build query had both outcomes."""
    ends = {
        int(y): (int(v), int(tile))
        for y, v, tile in (
            line.split()[2:] for line in lines if line.startswith("ROADCMD tram-end ")
        )
    }
    vehicle, tile = ends.get(4, (None, None))
    vehicles = rows(run["snapshots"][-1]) if run["snapshots"] else {}
    final = vehicles.get(vehicle) if vehicle is not None else None
    pose = final and (
        final[COMMON + "tile"],
        final[ROAD + "state"],
        final[ROAD + "frame"],
    )
    if pose != (tile, 8, 15):
        result["problems"].append(f"{mode}/{role}: tram does not wait at its dead end")
    core.findings(result)[f"{mode}_{role}_tram"] = core.branch_witnesses(
        scenario, run, role, "road", ("tram_build", "tram_refused")
    )


def rows(path: Path) -> dict[int, core.Row]:
    chunk = read_save(path)["VEHS"]
    return {
        index: fields
        for index, body in chunk["elements"]
        if (fields := cast(core.Row, decode_element(chunk, body)))["type"] == 1
    }


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    lines = [line for line in run["log"] if line.startswith("ROADCMD ")]
    required = {"reload": "ROADCMD reload ", "tram": "ROADCMD tram-end "}.get(
        scenario["road_commands"], "ROADCMD rng "
    )
    if not any(line.startswith(required) for line in lines):
        result["problems"].append(f"{mode}/{role}: missing road command outcomes")
    if scenario["road_commands"] == "tram":
        check_tram(scenario, run, mode, role, result, lines)
    if scenario["road_commands"] == "commands":
        for expected in (
            "automatic-convert-exec true",
            "tb-done true",
            "tb-invalid-type-255 false",
            "tb-invalid-type-256 false",
            "tb-invalid-type-4294967295 false",
            "tb-tunnel-0-exec true",
            "tb-tunnel-1-exec true",
            "tb-tunnel-y-exec true",
            "tb-town-downgrade-exec false",
            "tb-town-refuse-exec false",
            *COVERAGE_OUTCOMES,
        ):
            if not any(
                (line + " ").startswith(f"ROADCMD {expected} ") for line in lines
            ):
                result["problems"].append(f"{mode}/{role}: missing {expected}")
        if not any(
            line.startswith("ROADCMD crossing-autoslope true ") for line in lines
        ):
            result["problems"].append(
                f"{mode}/{role}: missing non-flat crossing autoslope outcome"
            )
        for kind in (0, 1):
            for action in ("remove", "convert"):
                prefix = f"ROADCMD non-road-{action}-{kind}-exec false "
                if not any(line.startswith(prefix) for line in lines):
                    result["problems"].append(f"{mode}/{role}: missing {prefix}")
        core.branch_witnesses(scenario, run, role, "road_commands", COMMAND_BRANCHES)
        core.branch_witnesses(
            scenario,
            run,
            role,
            "tunnelbridge",
            (
                "build_bridge",
                "build_tunnel",
                "replace_bridge",
                "new_bridge",
                "tunnel_terraform",
                "clear_tunnel",
                "clear_bridge",
                "occupied",
                "change_owner",
                "autoslope",
                "build_above",
                "deity",
                "town_rating",
                "ai_query",
            ),
        )
        for length in (0, 1, 2, 3, 4, 5, 25, 26, 50, 51, 100, 200, 1000):
            prefix = f"ROADCMD tb-price {length} "
            if not any(line.startswith(prefix) for line in lines):
                result["problems"].append(f"{mode}/{role}: missing {prefix}")
        for axis in (0, 1):
            for transport in (0, 1, 2):
                prefix = f"ROADCMD tb-bridge-{axis}-{transport}-exec true "
                if not any(line.startswith(prefix) for line in lines):
                    result["problems"].append(f"{mode}/{role}: missing {prefix}")


def prepare_crossing(migration: ModuleType, out: Path, operation: str) -> None:
    """Freeze reference-built road crash fixtures through ordinary commands."""
    runtime = out / "reference-runtime"
    with migration.reference_lock(shared=True):
        continuation.native_inputs(migration.REFERENCE_BUILD)
        binary = copy_runtime(
            migration.REFERENCE_BUILD, migration.REFERENCE_BUILD / "openttd", runtime
        )
    scripts = out / "road-scenario-ai"
    shutil.copytree(ROOT / "tools/road-scenario-ai", scripts)
    source = ROOT / "migration/saves/water-ferry.sav"
    preparation = None
    fixture_source = source
    if operation == "flooding":
        # Keep the existing 18 passengers aboard during construction. Postpone
        # loaded link jobs: overdue ones can spend every null-driver iteration
        # waiting for threads.
        unpacked_source = out / "water-ferry-unpacked.sav"
        unpacked_source.write_bytes(core.uncompressed(source.read_bytes()))
        chunks = read_save(unpacked_source)
        fixture_source = out / "setup-input.sav"
        preparation = patch(
            unpacked_source,
            fixture_source,
            {
                "VEHS": {21: {COMMON + "vehstatus": 10}},
                "LGRJ": {
                    index: {
                        "join_date": cast(
                            core.Row, decode_element(chunks["LGRJ"], body)
                        )["join_date"]
                        + 32
                    }
                    for index, body in chunks["LGRJ"]["elements"]
                },
            },
        )
    # A preparation game outside the scenario list: install its setup AI explicitly.
    scenario = cast(
        Scenario,
        {
            "kind": "save",
            "save": str(fixture_source),
            "ticks": 1000,
            "road_setup": operation,
            "scenario_ai": str(scripts),
            "console": ["unpause"],
        },
    )
    plan = core.prepare_game(
        scenario,
        binary,
        runtime,
        out / "built",
        1200,
        migration.environment(),
        False,
    )
    install(scenario, plan["dir"])
    run = core.read_game(core.execute_game(plan))
    marker = "ROAD-FLOOD-BUILT " if operation == "flooding" else "ROAD-CROSSING-BUILT "
    markers = [line.split(marker, 1)[1] for line in run["log"] if marker in line]
    expected = ["1201"] if operation == "flooding" else ["10005 1"]
    if run["exit"] != 0 or markers != expected or not run["snapshots"]:
        raise RuntimeError("reference road crash construction failed")
    destination = ROOT / "migration/saves" / f"road-{operation}.sav"
    unpacked_dest = out / f"road-{operation}-unpacked.sav"
    record = patch(run["snapshots"][-1], unpacked_dest, {})
    record["uncompressed_sha256"], record["sha256"] = core.compress_ottx(
        unpacked_dest.read_bytes(), destination
    )
    if destination.stat().st_size >= 1_000_000:
        raise RuntimeError("road crossing exceeds committed-save budget")
    record["raw_sha256"] = record["source_sha256"]
    record.update(
        baseline=migration.BASELINE,
        committed_source="migration/saves/water-ferry.sav",
        source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),
        setup_files={
            p.name: hashlib.sha256(p.read_bytes()).hexdigest()
            for p in sorted(scripts.glob("*.nut"))
        },
        setup={
            key: value
            for key, value in scenario.items()
            if key not in ("scenario_ai", "save")
        },
        setup_markers=markers,
    )
    record.pop("source", None)
    if preparation is not None:
        preparation["source"] = "migration/saves/water-ferry.sav"
        record["preparation"] = preparation
    destination.with_suffix(".json").write_text(json.dumps(record, indent=2) + "\n")
    print(f"Prepared {destination}; construction evidence: {out}")


if __name__ == "__main__":
    import sys

    import migration

    if sys.argv[1:] not in (["--prepare-crossing"], ["--prepare-flooding"]):
        raise SystemExit(
            "usage: PYTHONPATH=tools python3 -m simulation.roads --prepare-{crossing,flooding}"
        )
    operation = sys.argv[1].removeprefix("--prepare-")
    out = migration.LOCAL / f"road-{operation}-preparation"
    if out.exists():
        raise SystemExit(f"retain or remove previous preparation first: {out}")
    out.mkdir(parents=True)
    migration.COMMON_LOCAL.mkdir(parents=True, exist_ok=True)
    prepare_crossing(migration, out, operation)


# #156 outcomes: refusals, vehicles in the way (4162), wormholes, owner changes.
COVERAGE_OUTCOMES = """\
crossing-convert-exec false 0 4088
crossing-disallowed-exec false 0 4088
slope-remove-half-exec true 270
depot-autoslope true
stop-remove-last-exec true
tunnel-convert-exec true
rv-rotate-exec false 0 4162
rv-depot-remove-exec false 0 4162
rv-depot-convert-exec false 0 4162
rv-depot-power-exec true
rv-oneway-exec false 0 4162
rv-remove-exec false 0 4162
rv-bridge-exec false 0 4162
rv-tunnel-exec false 0 4162
town-rating-exec false 0 3945
town-convert-rating-exec false 0 3945
town-convert-exec false 0 3937
town-convert-power-exec true
town-refuse-exec false 0 3945
transfer-depot true true""".splitlines()

COMMAND_BRANCHES = (
    "build",
    "build_clear",
    "oneway",
    "build_long",
    "drag_obstacle",
    "remove",
    "remove_long",
    "remove_money",
    "remove_crossing",
    "slope",
    "depot_build",
    "depot_rotate",
    "depot_remove",
    "clear",
    "owner",
    "terraform",
    "autoslope",
    "convert",
    "convert_tile",
    "build_above",
    "flood_works",
    "non_road",
    "town_remove",
    "build_crossing",
    "build_wormhole",
    "remove_wormhole",
    "convert_wormhole",
    "build_stop",
    "remove_stop",
)


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    # Reuse the signal fixture and its frozen-object relinking path.
    probe: Scenario = {**scenario, "signals": "road-commands"}
    prepared = signals.prepare(probe, job, result)
    prepared.pop("signals")
    prepared = cast(Scenario, prepared)
    if scenario["road_commands"] != "reload":
        return prepared
    saves: dict[str, Path] = {}
    logs: dict[str, list[str]] = {}
    runs = job.capture_pair(
        prepared, prepared["executables"], job.out / scenario["name"]
    )
    capture_spec: Scenario = {
        **prepared,
        "road_commands": "commands",
        "witnesses": job.counts_witnesses(),
    }
    for role, run in runs.items():
        if run["exit"] or not run["snapshots"]:
            raise RuntimeError("road command reload capture failed")
        check(capture_spec, run, "snapshots", cast(core.Role, role), result)
        saves[role] = run["snapshots"][-1]
        logs[role] = [line for line in run["log"] if line.startswith("ROADCMD ")]
    if result["problems"]:
        raise RuntimeError(
            "road command reload capture incomplete: " + "; ".join(result["problems"])
        )
    if logs["reference"] != logs["candidate"] or core.compare_pair(
        saves, limit=20, stats=result["stats"]
    ):
        raise RuntimeError("road command reload input differs")
    return {
        **prepared,
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
        "console": ["road_commands inspect", "unpause"],
    }
