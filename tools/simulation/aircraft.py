"""Reference-built aircraft transport/controller evidence."""

import hashlib
import json
import shutil
import threading
from collections.abc import Mapping
from pathlib import Path
from types import ModuleType
from typing import Any, NotRequired, cast

from . import core
from .core import (
    ROOT,
    SNAPSHOT_TICKS,
    TICKS_PER_DAY,
    copy_runtime,
    decode_element,
    patch,
    read_save,
    rows,
    save_moment,
)
from .play_saves import DISTRIBUTIONS

AI_FOLDER = "aircraft-controller-ai"


class Scenario(core.Scenario):
    aircraft_fixture: NotRequired[bool]
    aircraft_control: NotRequired[str]
    aircraft_setup: NotRequired[bool]
    aircraft_controller_setup: NotRequired[bool]
    aircraft_action: NotRequired[str]
    aircraft_action_target: NotRequired[int]
    aircraft_action_airports: NotRequired[list[int]]
    aircraft_selected: NotRequired[int]
    # Disaster scenarios' keys, read by the shared check hook.
    disasters: NotRequired[str]
    family: NotRequired[str]


LOCK = threading.Lock()


def scenarios(soak: bool) -> list[Scenario]:
    cases: list[Scenario] = [
        {
            "name": "aircraft-route-manual",
            "kind": "save",
            "aircraft_fixture": True,
            "save": str(ROOT / "migration/saves/aircraft-route.sav"),
            "console": DISTRIBUTIONS["manual"],
            "ticks": (4 if soak else 2) * 365 * TICKS_PER_DAY + SNAPSHOT_TICKS,
        }
    ]

    cases += [
        {
            "name": f"aircraft-controller-{kind}",
            "kind": "save",
            "aircraft_control": kind,
            "ticks": 6000,
            "short_checkpoint": True,
            "console": ["unpause"],
        }
        for kind in ("orphan", "crash")
    ]
    return cases


def uses_ai(scenario: Scenario) -> bool:
    return "aircraft_control" in scenario


def install(scenario: Scenario, run_dir: Path) -> None:
    if scenario.get("aircraft_controller_setup") or scenario.get("aircraft_action"):
        core.install_ai(
            scenario,
            run_dir,
            "aircraft-controller",
            f'AIRCRAFT_ACTION <- "{scenario.get("aircraft_action", "none")}";\n'
            f"AIRCRAFT_TARGET <- {scenario.get('aircraft_action_target', 0)};\n"
            f"AIRCRAFT_AIRPORTS <- {json.dumps(scenario.get('aircraft_action_airports', []))};\n",
        )


def game_args(scenario: Scenario) -> list[str]:
    return (
        ["-d", "script=2"]
        if scenario.get("aircraft_setup") or scenario.get("aircraft_controller_setup")
        else []
    )


def configure_setup(scenario: Scenario, plan: core.Plan) -> core.Plan:
    """Install aircraft setup AI and diagnostics on an unnamed preparation plan."""
    install(scenario, plan["dir"])
    plan["command"] += game_args(scenario)
    return plan


def prepare_aircraft_save(migration: ModuleType, out: Path, timeout: int) -> None:
    """Construct with the pinned reference; comparison never installs the setup AI."""
    runtime = out / "reference-runtime"
    with migration.reference_lock(shared=True):
        binary = copy_runtime(
            migration.REFERENCE_BUILD, migration.REFERENCE_BUILD / "openttd", runtime
        )
    scripts = ROOT / "tools/aircraft-scenario-ai"
    frozen = runtime / "ai/aircraft-setup"
    shutil.copytree(scripts, frozen)
    setup: dict[str, Any] = {
        "kind": "generate",
        "aircraft_setup": True,
        "seed": 86,
        "map_log2": 7,
        "land_generator": 1,
        "ticks": 6000,
        "console": ["start_ai MigrationAircraft", "unpause"],
        "settings": {
            "game_creation": {
                "starting_year": 1980,
                "terrain_type": 0,
                "quantity_sea_lakes": 0,
                "variety": 0,
                "custom_town_number": 20,
            },
            "difficulty": {
                "number_towns": 4,
                "max_loan": 2_000_000,
            },
            "economy": {"initial_city_size": 4},
        },
    }
    # A preparation game outside the scenario list: install diagnostics explicitly.
    plan = configure_setup(
        cast(Scenario, setup),
        core.prepare_game(
            cast(Scenario, setup),
            binary,
            runtime,
            out / "built",
            timeout,
            migration.environment(),
            False,
        ),
    )
    run = core.read_game(core.execute_game(plan))
    markers = [
        line.split("AIRCRAFT-SETUP-END ", 1)[1]
        for line in run["log"]
        if "AIRCRAFT-SETUP-END " in line
    ]
    if run["exit"] != 0 or len(markers) != 1:
        raise RuntimeError(
            f"aircraft construction did not complete; see {out / 'built'}"
        )
    raw = run["snapshots"][-1]
    data, chunks = raw.read_bytes(), read_save(raw)
    destination = ROOT / "migration/saves/aircraft-route.sav"
    uncompressed_sha, normalized_sha = core.strip_glog_ottx(data, destination)
    if destination.stat().st_size >= 1_000_000:
        raise RuntimeError("aircraft fixture exceeds committed-save budget")
    if core.read_value(core.Reader(chunks["GSDT"]["elements"][0][1]), 10):
        raise RuntimeError("aircraft fixture contains a GameScript")
    first, last, plane, helicopter = map(int, markers[0].split())
    record = {
        "baseline": migration.BASELINE,
        "raw_sha256": hashlib.sha256(data).hexdigest(),
        "uncompressed_sha256": uncompressed_sha,
        "normalized_sha256": normalized_sha,
        "setup_files": {
            path.name: hashlib.sha256(path.read_bytes()).hexdigest()
            for path in sorted(frozen.glob("*.nut"))
        },
        "setup": setup,
        "airports": [first, last],
        "aircraft": {"plane": plane, "helicopter": helicopter},
        "removed_chunk": "GLOG",
        "setup_markers": markers,
        "save_moment": save_moment(raw),
    }
    destination.with_suffix(".json").write_text(json.dumps(record, indent=2) + "\n")
    print(f"Prepared {destination}; raw input and logs: {out}")


CROSSING_CAPS = {
    "aircraft-route-manual": 75,
    "play-padhattan-ridge-2000-manual": 110,
    "play-padhattan-ridge-2016-manual": 110,
}


def counted_scenario(scenario: Mapping[str, Any]) -> str | bool:
    return (
        scenario.get("aircraft_control")
        or scenario.get("aircraft_fixture")
        or scenario.get("name", "").startswith("play-")
        or "disasters" in scenario
    )


def check_boundary(
    scenario: Mapping[str, Any],
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if not counted_scenario(scenario):
        return
    counts = core.branch_witnesses(
        cast(core.Scenario, scenario),
        run,
        role,
        "aircraft",
        (
            *(
                # Loading aircraft, or ticking stopped ones, need call no service.
                ("ticks", "services", "station_resolutions", "observation_bytes")
                if scenario.get("aircraft_control")
                or scenario.get("aircraft_fixture")
                or "padhattan-ridge-2000" in scenario.get("name", "")
                or "padhattan-ridge-2016" in scenario.get("name", "")
                else ()
            ),
            *(
                ("disaster_entries",)
                if scenario.get("family") in ("airplane", "helicopter")
                and scenario.get("disasters") in ("industry-release", "init-soak")
                else ()
            ),
            "entries",
        ),
    )
    if counts is None:
        return
    core.findings(result)[f"{mode}_{role}_aircraft_boundary"] = dict(
        counts,
        services_per_tick=counts["services"] / counts["ticks"]
        if counts["ticks"]
        else None,
        entries_per_tick=counts["entries"] / counts["ticks"]
        if counts["ticks"]
        else None,
        observation_bytes_per_tick=counts["observation_bytes"] / counts["ticks"]
        if counts["ticks"]
        else None,
    )

    cap = CROSSING_CAPS.get(scenario["name"])
    if (
        mode == "plain"
        and cap is not None
        and counts["services"] / counts["ticks"] > cap
    ):
        raise RuntimeError(
            f"aircraft boundary exceeds {cap} outgoing services/tick: {counts}"
        )


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    check_boundary(scenario, run, mode, role, result)

    if scenario.get("aircraft_control"):
        check_control(scenario, run)
        return
    if not scenario.get("aircraft_fixture"):
        return
    source = Path(scenario["save"])
    record = json.loads(source.with_suffix(".json").read_text())
    core.verify_fixture_hash(source, record, "normalized_sha256", "aircraft fixture")
    if not any("loading 'dummy' AI" in line for line in run["log"]) or any(
        "AIRCRAFT-BUILD" in line or "AIRCRAFT-SETUP-END" in line for line in run["log"]
    ):
        raise RuntimeError(
            "aircraft comparison did not replace setup logic with the dummy AI"
        )
    paths = [source, *run["snapshots"]]
    observations = []
    for path in paths:
        chunk = read_save(path)["VEHS"]
        observations.append(
            {
                index: cast(core.Row, decode_element(chunk, body))
                for index, body in chunk["elements"]
            }
        )
    witnesses = {}
    for name, head in record["aircraft"].items():
        if any(head not in snapshot for snapshot in observations):
            raise RuntimeError(f"{name} disappeared from aircraft snapshots")
        rows = [snapshot[head] for snapshot in observations]
        if any(row["type"] != 3 for row in rows):
            raise RuntimeError("aircraft witness is not an aircraft")
        prefix = "aircraft[0]/common[0]/"
        positions = {
            tuple(row[prefix + field] for field in ("x_pos", "y_pos", "z_pos"))
            for row in rows
        }
        cargo_counts = []
        for snapshot in observations:
            index, cargo = head, 0
            while index is not None:
                row = snapshot[index]
                cargo += sum(row[prefix + "cargo.action_counts"])
                index = row[prefix + "next"] - 1 if row[prefix + "next"] else None
            cargo_counts.append(cargo)
        paid = [
            b[prefix + "profit_this_year"] - a[prefix + "profit_this_year"]
            for a, b in zip(rows, rows[1:], strict=False)
            if a[prefix + "profit_last_year"] == b[prefix + "profit_last_year"]
            and b[prefix + "profit_this_year"] > a[prefix + "profit_this_year"]
        ]
        stations = sorted(
            {row[prefix + "last_station_visited"] for row in rows} - {65535}
        )
        states = sorted({row["aircraft[0]/state"] for row in rows})
        motion = [row[prefix + "motion_counter"] for row in (rows[0], rows[-1])]
        if (len(positions) < 2 and motion[0] == motion[1]) or (
            mode == "snapshots"
            and (
                not any(cargo_counts)
                or not paid
                or len(stations) < 2
                or 14 not in states
            )
        ):
            raise RuntimeError(
                f"{name} lacks aircraft movement/cargo/delivery witnesses"
            )
        witnesses[name] = {
            "head": head,
            "positions": sorted(positions),
            "motion_counter": motion,
            "stations": stations,
            "airport_states": states,
            "cargo_counts": cargo_counts,
            "positive_profit_deltas": paid,
        }
    core.findings(result)[f"{mode}_{role}_aircraft"] = witnesses


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    """Reference-built airport layouts and an airborne plane that the script acts on."""
    if not scenario.get("aircraft_control"):
        return scenario
    with LOCK:
        kind = scenario["aircraft_control"]
        folder = job.out / "aircraft-controller-fixture"
        source = folder / "save/autosave/exit.sav"
        if not source.exists():
            setup: dict[str, Any] = {
                "kind": "generate",
                "aircraft_controller_setup": True,
                "scenario_ai": scenario["scenario_ai"],
                "seed": 86,
                "map_log2": 7,
                "land_generator": 1,
                "ticks": 6000,
                "console": ["start_ai MigrationAircraftController", "unpause"],
                "settings": {
                    "game_creation": {
                        "starting_year": 2000,
                        "terrain_type": 0,
                        "quantity_sea_lakes": 0,
                        "variety": 0,
                        "custom_town_number": 20,
                    },
                    "difficulty": {
                        "number_towns": 4,
                        "max_loan": 20_000_000,
                        "disasters": "false",
                    },
                    "economy": {"initial_city_size": 4, "inflation": "false"},
                    "vehicle": {"plane_crashes": 0},
                },
            }
            # A preparation game outside the scenario list: install its AI and args explicitly.
            plan = configure_setup(
                cast(Scenario, setup),
                core.prepare_game(
                    cast(Scenario, setup),
                    job.binaries["reference"],
                    job.builds["reference"],
                    folder,
                    job.timeout,
                    job.env,
                    False,
                ),
            )
            trial = core.read_game(core.execute_game(plan))
            if trial["exit"] or not any(
                "AIRCRAFT-CONTROL-END" in line for line in trial["log"]
            ):
                raise RuntimeError(
                    f"reference aircraft controller construction failed: {folder}"
                )
        original = source.read_bytes()
        ai_configuration = original[slice(*read_save(source)["AIPL"]["span"])]
        for attempt in range(30):
            vehicles = rows(source)
            flight = next(
                (
                    index
                    for index, row in vehicles.items()
                    if row["type"] == 3
                    and row["aircraft[0]/common[0]/subtype"] == 2
                    and row["aircraft[0]/state"] == 14
                    and row["aircraft[0]/targetairport"] == 1
                ),
                None,
            )
            if flight is not None:
                break
            trial = job.reference(
                cast(
                    Scenario,
                    {
                        "kind": "save",
                        "save": str(source),
                        "ticks": 128,
                        "console": ["unpause"],
                    },
                ),
                folder / f"airborne-{attempt}",
                desync=False,
            )
            if trial["exit"]:
                raise RuntimeError("reference airborne preparation failed")
            source = trial["snapshots"][-1]
        else:
            raise RuntimeError("controller input lacks an airborne plane")
        heads = [
            index
            for index, row in vehicles.items()
            if row["type"] == 3 and row["aircraft[0]/common[0]/subtype"] <= 2
        ]
        airports = {
            index: row["normal[0]/airport.tile"]
            for index, row in rows(source, "STNN").items()
            if row.get("normal[0]/airport.type") in (4, 8)
        }
        if len(heads) != 2 or len(airports) != 3:
            raise RuntimeError(
                "controller reference input lacks all aircraft/airport layouts"
            )
        action: dict[str, Any] = {"aircraft_action": kind}
        if kind == "orphan":
            action["aircraft_action_target"] = airports[1]
        else:
            action["aircraft_action_airports"] = [
                airports[index] for index in sorted(airports, reverse=True)
            ]
        destination = job.out / scenario["name"] / "input.sav"
        destination.parent.mkdir(parents=True, exist_ok=True)
        record = patch(source, destination, {})
        # Reference stepping installed a dummy AI. Restore only the setup's
        # exact AIPL configuration so both roles execute the frozen command.
        data = destination.read_bytes()
        begin, end = read_save(destination)["AIPL"]["span"]
        destination.write_bytes(data[:begin] + ai_configuration + data[end:])
        record["assignments"].append(
            ["AIPL", "configuration", "reference setup AI restored"]
        )
        record["sha256"] = hashlib.sha256(destination.read_bytes()).hexdigest()
        core.findings(result)["aircraft_input"] = {**record, "selected": flight}
        return {
            **scenario,
            "save": str(destination),
            "aircraft_selected": flight,
            **action,
        }


def check_control(scenario: Scenario, run: core.Run) -> None:
    kind = scenario["aircraft_control"]
    if not any(f"AIRCRAFT-ACTION {kind} true" in line for line in run["log"]):
        raise RuntimeError("aircraft airport command did not execute")
    selected = scenario["aircraft_selected"]
    observations = [rows(path) for path in run["snapshots"]]
    if kind == "crash" and selected in observations[-1]:
        raise RuntimeError("crashed aircraft did not complete animation/deletion")
    # HandleMissingAircraftOrders sends an orderless plane, whose target lost
    # its airport, to a hangar (source DepotCommandFlag{} is Service).
    if kind == "orphan" and not any(
        snapshot.get(selected, {}).get("aircraft[0]/state") == 1
        for snapshot in observations
    ):
        raise RuntimeError("orderless aircraft was not sent to a hangar")
