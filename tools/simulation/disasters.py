"""Disaster scheduler, live targets and lifecycle witnesses."""

import hashlib
import json
import threading
from collections.abc import Mapping
from pathlib import Path
from typing import Any, NotRequired, cast

from . import aircraft, core
from .core import (
    ROOT,
    patch,
    read_save,
    rows,
    save_moment,
)


class Scenario(core.Scenario):
    disasters: NotRequired[str]
    family: NotRequired[str]
    setup: NotRequired[bool]
    expected_subtypes: NotRequired[tuple[int, ...]]
    main: NotRequired[int]
    industry: NotRequired[int]
    action: NotRequired[str]
    target: NotRequired[int]


AI_FOLDER = "disaster-scenario-ai"
LOCK = threading.Lock()
SCHEMA = list(
    zip(
        "next subtype tile dest_tile x_pos y_pos z_pos direction owner vehstatus state sprite_cache.sprite_seq.seq[0].sprite age tick_counter image_override big_ufo_destroyer_target flags".split(),
        (6, 2, 6, 6, 5, 5, 5, 2, 2, 2, 4, 4, 5, 2, 6, 6, 2),
        strict=True,
    )
)
# Year and random state that select each family, and the subtypes it creates.
FAMILIES: dict[str, tuple[int, int | None, tuple[int, ...]]] = {
    "zeppelin": (1935, 0, (0, 1)),
    "small-ufo": (1969, 4, (2, 3)),
    "airplane": (1965, 1, (4, 5)),
    "helicopter": (1995, 0, (6, 7, 8)),
    "big-ufo": (2099, None, (9, 10)),
    "small-sub": (1945, 6, (13,)),
    "big-sub": (2005, 6, (14,)),
}


def uses_ai(scenario: Scenario) -> bool:
    return "disasters" in scenario


def install(scenario: Scenario, run_dir: Path) -> None:
    if uses_ai(scenario):
        core.install_ai(
            scenario,
            run_dir,
            "disasters",
            f'DISASTER_SETUP <- {str(scenario.get("setup", False)).lower()};\nDISASTER_ACTION <- "{scenario.get("action", "none")}";\nDISASTER_TARGET <- {scenario.get("target", 0)};\n',
        )


def game_args(scenario: Scenario) -> list[str]:
    return (
        ["-d", "script=2"] if uses_ai(scenario) and scenario["kind"] != "save" else []
    )


def disasters(path: Path) -> dict[int, core.Row]:
    return {
        index: {
            key.removeprefix("disaster[0]/"): value
            for key, value in row.items()
            if key != "type"
        }
        for index, row in rows(path).items()
        if row["type"] == 5
    }


def negative_probes(source: Path, folder: Path, main: int) -> list[str]:
    """The unchanged semantic decoder must expose each Rust-private saved field."""
    baseline = folder / "negative-baseline.sav"
    patch(source, baseline, {})
    observed = disasters(source)[main]
    checked: list[str] = []
    for field in ("state", "image_override", "big_ufo_destroyer_target", "flags"):
        changed = folder / f"negative-{field}.sav"
        key = f"disaster[0]/{field}"
        patch(source, changed, {"VEHS": {main: {key: observed[field] ^ 1}}})
        differences = core.compare_saves(baseline, changed, limit=2)
        if (
            len(differences) != 1
            or differences[0]["chunk"] != "VEHS"
            or differences[0]["element"] != str(main)
            or differences[0]["field"] != key
        ):
            raise RuntimeError(f"semantic decoder hid private disaster field {field}")
        checked.append(field)
    return checked


def calendar(year: int) -> int:
    return year * 365 + (year - 1) // 4 - (year - 1) // 100 + (year - 1) // 400 + 1


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if "disasters" not in scenario:
        return scenario
    folder = job.out / scenario["name"] / "input"
    folder.mkdir(parents=True, exist_ok=True)

    def run(label: str, setup: Mapping[str, Any], ticks: int) -> Path:
        cache = job.out / "disaster-fixtures" / label
        fixture = cache / "save/autosave/exit.sav"
        if not fixture.exists():
            trial = job.reference(
                cast(Scenario, {**setup, "ticks": ticks}), cache, desync=False
            )
            if trial["exit"] or not fixture.exists():
                raise RuntimeError(f"disaster preparation {label} failed")
            (cache / "preparation.json").write_text(
                json.dumps(
                    {
                        "ticks": ticks,
                        "moment": save_moment(fixture),
                        "sha256": hashlib.sha256(fixture.read_bytes()).hexdigest(),
                        "log": trial["log"],
                    },
                    indent=2,
                )
                + "\n"
            )
        return fixture

    with LOCK:
        base = run(
            "world",
            {
                "kind": "generate",
                "seed": 1,
                "map_log2": 8,
                "land_generator": 1,
                "settings": {
                    "game_creation": {"landscape": "temperate", "starting_year": 1950},
                    "difficulty": {"number_industries": 4, "disasters": "false"},
                },
            },
            600,
        )
        kind = scenario["disasters"]
        if kind in ("zeppelin-large", "small-ufo-crash", "train-complete"):
            initial = run(
                "stationlist",
                {"kind": "save", "save": str(ROOT / "regression/stationlist/test.sav")},
                1,
            )
            script = job.out / "disaster-fixtures/script.sav"
            patch(initial, script, {}, "observer")
            setup: Scenario = {
                **scenario,
                "kind": "save",
                "save": str(script),
                "setup": True,
                "console": [
                    "setting difficulty.disasters 0",
                    "setting linkgraph.recalc_time 9000",
                    "setting linkgraph.recalc_interval 4",
                    "unpause",
                ],
            }
            base = run("rail", setup, 3000)
            if not (
                rows(base)[17]["train[0]/common[0]/tile"] == 10007
                and rows(base)[17]["train[0]/common[0]/subtype"] & 1
            ):
                raise RuntimeError(
                    "reference rail commands did not park actual front train 17 on plain rail"
                )
            if kind == "zeppelin-large":
                base = run(
                    "large-airport",
                    {
                        **scenario,
                        "kind": "save",
                        "save": str(base),
                        "action": "large-airport",
                        "console": ["unpause"],
                    },
                    64,
                )
                if rows(base, "STNN")[0]["normal[0]/airport.type"] != 1:
                    raise RuntimeError("actual large-airport construction failed")
        year, seed, expected = FAMILIES[scenario["family"]]
        date: dict[str, int] = {
            "date": calendar(year),
            "date_fract": 73,
            "economy_date_fract": 73,
            "next_disaster_start": 1,
        }
        if kind == "train-complete":
            date.pop("date_fract")
            date.pop("economy_date_fract")
        if seed is not None:
            date["random_state[0]"] = date["random_state[1]"] = seed
        changes: dict[str, dict[int, dict[str, int]]] = {"DATE": {0: date}}
        if kind == "train-complete":
            changes["PLYR"] = {1: {"is_ai": 0}}
        target = folder / "input.sav"
        record = patch(
            base, target, changes, "human" if kind == "train-complete" else None
        )
        schema = next(
            field["fields"]
            for field in cast(list[core.Field], read_save(target)["VEHS"]["header"])
            if field["key"] == "disaster"
        )
        if schema != [{"key": key, "type": dtype} for key, dtype in SCHEMA]:
            raise RuntimeError("unexpected VEHS disaster schema")
        scenario = {
            **scenario,
            "kind": "save",
            "save": str(target),
            "console": ["setting difficulty.disasters 1", "unpause"],
            "expected_subtypes": expected,
        }
        if kind == "industry-release":
            natural = run("natural-airplane-world", scenario, 1)
            live = disasters(natural)
            main = next(
                index for index, row in live.items() if row["subtype"] == expected[0]
            )
            record["negative_fields"] = negative_probes(natural, folder, main)
            industries = rows(natural, "INDY")
            industry = next(
                index
                for index, row in industries.items()
                if row["type"] == 4
                and (row["location.tile"] // 256) * 16 + 37 == live[main]["y_pos"]
            )
            modified = folder / "live-input.sav"
            record["live_input"] = patch(
                natural,
                modified,
                {
                    "DATE": {0: {"next_disaster_start": 65535}},
                    "CHTS": {0: {"magic_bulldozer.value": 1}},
                    "VEHS": {
                        main: {
                            "disaster[0]/state": 1,
                            "disaster[0]/dest_tile": industry,
                            "disaster[0]/age": 0,
                            "disaster[0]/tick_counter": 255,
                        }
                    },
                },
            )
            scenario = {
                **scenario,
                "save": str(modified),
                "console": [
                    "setting difficulty.disasters 0",
                    "start_ai MigrationDisasters",
                    "unpause",
                ],
                "main": main,
                "industry": industry,
                "action": "industry",
                "target": industries[industry]["location.tile"],
            }
        record["moment"] = save_moment(Path(scenario["save"]))
        core.findings(result)["disaster_input"] = record
    return scenario


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    aircraft.check_boundary(scenario, run, mode, role, result)
    if "disasters" not in scenario or run["exit"] or not run["snapshots"]:
        return
    path = run["snapshots"][-1]
    elapsed = save_moment(path)[2] - save_moment(Path(scenario["save"]))[2]
    if elapsed != scenario["ticks"]:
        raise RuntimeError(
            f"disaster witness elapsed {elapsed}, expected {scenario['ticks']}"
        )
    live, kind = disasters(path), scenario["disasters"]
    observed = tuple(sorted(row["subtype"] for row in live.values()))
    date = rows(path, "DATE")[0]
    events = [
        line.rsplit("DISASTER-EVENT ", 1)[1]
        for line in run["log"]
        if "DISASTER-EVENT " in line
    ]
    if kind == "init" and observed != scenario["expected_subtypes"]:
        raise RuntimeError(f"natural scheduler omitted subtype family: {observed}")
    if kind == "init" and not 730 <= date["next_disaster_start"] <= 1241:
        raise RuntimeError("scheduler delay reset omitted")
    if kind == "zeppelin-large":
        airport = rows(path, "STNN")[0]["normal[0]/airport.flags"]
        if (
            live
            or airport != 0
            or "zeppelin-crashed 0" not in events
            or "zeppelin-cleared 0" not in events
        ):
            raise RuntimeError(
                "zeppelin crash, clear, removal or delivered events omitted"
            )
    if kind == "small-ufo-crash" and not any(
        event.startswith("vehicle-crashed ") and event.split()[2] == "2"
        for event in events
    ):
        raise RuntimeError("small UFO did not crash a real road vehicle")
    if kind == "train-complete":
        types = read_save(path)["MAPT"]["raw"]
        if (
            live
            or any(types[tile] >> 4 != 0 for tile in (10005, 10006))
            or types[10007] >> 4 != 1
        ):
            raise RuntimeError(
                "big UFO clearing, occupied-rail retention or destroyer expiry omitted"
            )
    if kind == "industry-release":
        current = live.get(scenario["main"])
        if not current or current["state"] != 3:
            raise RuntimeError("industry destruction phase or release hook omitted")
        if (
            scenario["industry"] in rows(path, "INDY")
            or f"industry-close {scenario['industry']}" not in events
        ):
            raise RuntimeError("industry removal command or delivered event omitted")
    core.findings(result)[f"{mode}_{role}_disasters"] = {
        "elapsed_ticks": elapsed,
        "vehicles": live,
        "delay": date["next_disaster_start"],
        "events": events,
    }


def scenarios(soak: bool) -> list[Scenario]:
    # Only keep init-* for families without a full DoDisaster lifecycle run below
    # (zeppelin, small-ufo, big-ufo already initialize live in their lifecycle scenarios;
    # small-sub covers DisasterInitSubmarine).
    cases: list[tuple[str, str, int, str]] = [
        (f"init-{family}", "init", 1, family)
        for family in ("airplane", "helicopter", "small-sub")
    ]
    cases += [
        ("zeppelin-large-19000", "zeppelin-large", 19000, "zeppelin"),
        ("small-ufo-crash", "small-ufo-crash", 19000, "small-ufo"),
        ("train-complete", "train-complete", 20000, "big-ufo"),
        ("industry-airplane-release", "industry-release", 64, "airplane"),
    ]
    if soak:
        cases += [
            (f"soak-{family}", "init-soak", 9000, family)
            for family in ("small-sub", "big-sub", "airplane", "helicopter")
        ]
    return [
        {
            "name": f"disasters-{label}",
            "kind": "save",
            "disasters": kind,
            "family": family,
            "ticks": ticks,
            "short_checkpoint": True,
        }
        for label, kind, ticks, family in cases
    ]
