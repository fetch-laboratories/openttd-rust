"""Disaster scheduler, live targets and lifecycle witnesses."""

import hashlib
import json
import threading
from collections.abc import Callable, Mapping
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


def _prepare_live_target(
    scenario: Scenario,
    run: Callable[[str, Mapping[str, Any], int], Path],
    folder: Path,
    record: dict[str, Any],
) -> Scenario:
    kind = scenario["disasters"]
    expected = scenario["expected_subtypes"]
    if kind == "sub-turn":
        natural = run("natural-small-sub", scenario, 1)
        live = disasters(natural)
        main = next(
            index for index, row in live.items() if row["subtype"] == expected[0]
        )
        modified = folder / "live-input.sav"
        record["live_input"] = patch(
            natural, modified, {"DATE": {0: {"next_disaster_start": 65535}}}
        )
        return {
            **scenario,
            "save": str(modified),
            "console": ["setting difficulty.disasters 0", "unpause"],
            "main": main,
        }
    natural = run("natural-airplane-world", scenario, 1)
    live = disasters(natural)
    main = next(index for index, row in live.items() if row["subtype"] == expected[0])
    if kind == "industry-release":
        record["negative_fields"] = negative_probes(natural, folder, main)
    industries = rows(natural, "INDY")
    industry = next(
        index
        for index, row in industries.items()
        if row["type"] == 4
        and (row["location.tile"] // 256) * 16 + 37 == live[main]["y_pos"]
    )
    modified = folder / "live-input.sav"
    changes: dict[str, dict[int, dict[str, int]]] = {
        "DATE": {0: {"next_disaster_start": 65535}},
        "VEHS": {
            main: {
                "disaster[0]/state": 1,
                "disaster[0]/dest_tile": industry,
                "disaster[0]/age": 0 if kind == "industry-release" else 110,
                "disaster[0]/tick_counter": 255,
            }
        },
    }
    if kind == "industry-release":
        changes["CHTS"] = {0: {"magic_bulldozer.value": 1}}
    record["live_input"] = patch(natural, modified, changes)
    if kind == "industry-attack":
        return {
            **scenario,
            "save": str(modified),
            "console": ["setting difficulty.disasters 0", "unpause"],
            "main": main,
            "industry": industry,
        }
    return {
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


def _prepare_ufo_release(
    scenario: Scenario,
    run: Callable[[str, Mapping[str, Any], int], Path],
    folder: Path,
    job: core.Job,
    result: core.Result,
) -> Scenario:
    normalized, record = core.normalize(
        ROOT / "migration/saves/padhattan-ridge-1996.sav", folder / "normalized"
    )
    ai_ready = folder / "ai-ready.sav"
    patch(normalized, ai_ready, {"PLYR": {0: {"is_ai": 1}}})
    if dict(read_save(ai_ready)["AIPL"]["elements"])[0] != core.EMPTY_AI:
        raise RuntimeError("ufo-release source company already has an AI")
    config = core.ai_config(b"MigrationDisasters") * 2 + b"\0"
    ai_ready.write_bytes(core.set_ai_slots(ai_ready.read_bytes(), {0: config}))
    bought = run(
        "ufo-release-bought",
        {
            **scenario,
            "kind": "save",
            "save": str(ai_ready),
            "action": "buy-roadveh",
            "target": 14152,
            "console": ["setting difficulty.disasters 0", "unpause"],
        },
        32,
    )
    prep_log = json.loads(
        (job.out / "disaster-fixtures/ufo-release-bought/preparation.json").read_text()
    )["log"]
    bought_lines = [
        int(line.rsplit("DISASTER-BOUGHT ", 1)[1].split()[0])
        for line in prep_log
        if "DISASTER-BOUGHT " in line
    ]
    if not bought_lines:
        raise RuntimeError("ufo-release setup AI did not buy a road vehicle")
    rv_id = bought_lines[-1]
    year, seed, expected = FAMILIES[scenario["family"]]
    spawn_in = folder / "spawn-input.sav"
    date: dict[str, int] = {
        "date": calendar(year),
        "date_fract": 73,
        "economy_date_fract": 73,
        "next_disaster_start": 1,
    }
    if seed is not None:
        date["random_state[0]"] = date["random_state[1]"] = seed
    patch(bought, spawn_in, {"DATE": {0: date}})
    spawned = run(
        "ufo-release-spawned",
        {
            **scenario,
            "kind": "save",
            "save": str(spawn_in),
            "action": "none",
            "console": ["setting difficulty.disasters 1", "unpause"],
        },
        1,
    )
    live = disasters(spawned)
    main = next(index for index, row in live.items() if row["subtype"] == expected[0])
    modified = folder / "live-input.sav"
    record["live_input"] = patch(
        spawned,
        modified,
        {
            "DATE": {0: {"next_disaster_start": 65535}},
            "VEHS": {
                main: {
                    "disaster[0]/state": 1,
                    "disaster[0]/dest_tile": rv_id,
                    "disaster[0]/age": 0,
                }
            },
        },
    )
    record["moment"] = save_moment(modified)
    core.findings(result)["disaster_input"] = record
    return {
        **scenario,
        "kind": "save",
        "save": str(modified),
        "console": ["setting difficulty.disasters 0", "unpause"],
        "expected_subtypes": expected,
        "main": main,
        "action": "sell-roadveh",
        "target": rv_id,
    }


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
        kind = scenario["disasters"]
        if kind == "ufo-release":
            return _prepare_ufo_release(scenario, run, folder, job, result)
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
        target, record = _patch_disaster_date(base, folder, kind, year, seed)
        scenario = {
            **scenario,
            "kind": "save",
            "save": str(target),
            "console": ["setting difficulty.disasters 1", "unpause"],
            "expected_subtypes": expected,
        }
        if kind in ("industry-release", "industry-attack", "sub-turn"):
            scenario = _prepare_live_target(scenario, run, folder, record)
        record["moment"] = save_moment(Path(scenario["save"]))
        core.findings(result)["disaster_input"] = record
    return scenario


def _patch_disaster_date(
    base: Path, folder: Path, kind: str, year: int, seed: int | None
) -> tuple[Path, dict[str, Any]]:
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
    record = patch(base, target, changes, "human" if kind == "train-complete" else None)
    schema = next(
        field["fields"]
        for field in cast(list[core.Field], read_save(target)["VEHS"]["header"])
        if field["key"] == "disaster"
    )
    if schema != [{"key": key, "type": dtype} for key, dtype in SCHEMA]:
        raise RuntimeError("unexpected VEHS disaster schema")
    return target, record


def _check_industry_attack(
    scenario: Scenario, path: Path, current: core.Row | None
) -> None:
    if not current or current["state"] != 3:
        raise RuntimeError("industry airplane attack did not reach state 3")
    chunks = read_save(path)
    mapt, map2, mapo = (
        chunks["MAPT"]["raw"],
        chunks["MAP2"]["raw"],
        chunks["MAPO"]["raw"],
    )
    ind_tiles = [
        tile
        for tile, tile_kind in enumerate(mapt)
        if tile_kind >> 4 == 8
        and int.from_bytes(map2[2 * tile : 2 * tile + 2], "big") == scenario["industry"]
    ]
    if not ind_tiles or any(mapo[tile] & 0x80 for tile in ind_tiles):
        raise RuntimeError("industry airplane attack did not clear MAPO bit 7")
    if not any(
        row["type"] == 4 and row.get("effect[0]/subtype") == 7
        for row in rows(path, "VEHS").values()
    ):
        raise RuntimeError("industry airplane attack left no EV_EXPLOSION_SMALL")


def _check_live_disaster(
    scenario: Scenario, path: Path, live: dict[int, core.Row], events: list[str]
) -> None:
    kind = scenario["disasters"]
    current = live.get(scenario["main"])
    if kind == "industry-release":
        if not current or current["state"] != 3:
            raise RuntimeError("industry destruction phase or release hook omitted")
        if (
            scenario["industry"] in rows(path, "INDY")
            or f"industry-close {scenario['industry']}" not in events
        ):
            raise RuntimeError("industry removal command or delivered event omitted")
    elif kind == "industry-attack":
        _check_industry_attack(scenario, path, current)
    elif kind == "sub-turn":
        initial_dir = disasters(Path(scenario["save"]))[scenario["main"]]["direction"]
        if not current or current["direction"] == initial_dir:
            raise RuntimeError("small submarine did not turn")
    elif kind == "ufo-release":
        rv_id = scenario["target"]
        if rv_id in rows(path, "VEHS"):
            raise RuntimeError(f"small-ufo target road vehicle {rv_id} was not sold")
        if not current or current["state"] != 0 or current["dest_tile"] == rv_id:
            raise RuntimeError("small UFO did not revert to random target search")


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
    if kind in ("industry-release", "industry-attack", "sub-turn", "ufo-release"):
        _check_live_disaster(scenario, path, live, events)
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
        ("industry-airplane-attack", "industry-attack", 230, "airplane"),
        ("small-sub-turn", "sub-turn", 200, "small-sub"),
        ("small-ufo-release", "ufo-release", 64, "small-ufo"),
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
