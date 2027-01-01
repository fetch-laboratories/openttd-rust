"""towns scenario evidence."""

import json
import re
import shutil
import struct
from pathlib import Path
from typing import Any, Literal, NotRequired, TypedDict, cast

from . import core, newgrf_callbacks, savegame
from .core import (
    ROOT,
    SNAPSHOT_TICKS,
    TICKS_PER_DAY,
    branch_witnesses,
    decode_element,
    read_save,
)


class Scenario(core.Scenario):
    town_style: NotRequired[int]
    town_seeds: NotRequired[bool]
    town_growth: NotRequired[str]
    growth_assignments: NotRequired[dict[int, str]]
    town_founding: NotRequired[str]
    house_definition_dir: NotRequired[str]
    watched_cargo: NotRequired[bool]


TOWN_STYLES = (
    "english french german american latin silly swedish dutch finnish polish "
    "slovak norwegian hungarian austrian romanian czech swiss danish turkish "
    "italian catalan"
).split()
# Explicit name parts, not world-generation seeds. Add source-derived branch
# witnesses here; single-bit/complement pairs exercise every input bit.
TOWN_SEEDS = (
    (0, 0xFFFFFFFF)
    + tuple(seed for bit in range(32) for seed in (1 << bit, 0xFFFFFFFF ^ (1 << bit)))
    + (
        # Finnish 5/10 thresholds, vowel harmony and trailing i -> e.
        21845,
        21846,
        43690,
        43691,
        3797316664,
        855005920,
        614243145,
        # Original/additional English initial-prefix substitutions.
        3674656959,
        737232967,
        2886390889,
        352485267,
        4261417127,
        587458959,
        3672210199,
        3736173387,
        1913994190,
        2719700081,
        470823877,
        3741662038,
        969238826,
        1323165768,
        1779546584,
        3668169832,
        2130189588,
        # Czech tail thresholds, fixed/free stems and required/absent postfix.
        45,
        49,
        65,
        69,
        3121,
        8257,
        10825,
        11821,
        13825,
        14901,
        26625,
        27209,
        94209,
        29249,
        9729,  # Czech dynamic feminine ending.
        15361,  # Czech avava postfix suppression.
    )
)


def _town_name_pairs() -> list[tuple[int, int]]:
    return [
        (0x20C0 + style, seed)
        for style in range(len(TOWN_STYLES))
        for seed in TOWN_SEEDS
    ]


def prepare_town_names(
    scenario: Scenario, job: core.Job
) -> tuple[Scenario, dict[str, Any]]:
    """Patch CITY name type/parts across all built-in styles and explicit seeds."""
    setup = {k: v for k, v in scenario.items() if k not in ("console", "town_seeds")}
    setup["ticks"] = 1
    setup["short_checkpoint"] = True
    key = f"town-names-{scenario['seed']}-{scenario['map_log2']}"
    run = job.cached_reference(key, cast(Scenario, setup), desync=False)
    if run["exit"] != 0 or not run["snapshots"]:
        raise RuntimeError("town-name preparation failed")
    fixture = run["snapshots"][-1]
    city = read_save(fixture)["CITY"]
    pairs = _town_name_pairs()
    elements = city["elements"]
    if len(elements) < len(pairs):
        raise RuntimeError("too few towns for the explicit style/seed corpus")
    out_dir = job.out / scenario["name"] / "prepare"
    out_dir.mkdir(parents=True, exist_ok=True)
    normalized = out_dir / "town-name-input.sav"
    # check_town_observer requires each town's built-in, unnamed style and seed.
    record = core.patch(
        fixture,
        normalized,
        {
            "CITY": {
                index: {
                    "townnametype": pairs[pos % len(pairs)][0],
                    "townnameparts": pairs[pos % len(pairs)][1],
                }
                for pos, (index, _) in enumerate(elements)
            }
        },
    )
    return {**scenario, "kind": "save", "save": str(normalized)}, record


def check_town_observer(scenario: Scenario, run: core.Run) -> None:
    """Require every exact rendered row; equal empty or truncated logs cannot pass."""
    city = read_save(run["snapshots"][-1])["CITY"]
    pairs = _town_name_pairs()
    expected: list[int] = []
    for pos, (index, body) in enumerate(city["elements"]):
        fields = decode_element(city, body)
        expected_style = (
            pairs[pos % len(pairs)][0]
            if scenario["town_seeds"]
            else 0x20C0 + scenario["town_style"]
        )
        if (
            fields is None
            or fields["townnamegrfid"] != 0
            or fields["name"]
            or fields["townnametype"] != expected_style
        ):
            raise RuntimeError("observed towns do not have the required built-in style")
        if (
            scenario["town_seeds"]
            and fields["townnameparts"] != pairs[pos % len(pairs)][1]
        ):
            raise RuntimeError("explicit town seed changed on load")
        expected.append(index)
    rows = [re.search(r"TOWN-NAME (\d+) (.+)$", line) for line in run["log"]]
    ids = [int(row[1]) for row in rows if row]
    markers = [
        line.rsplit("TOWN-NAME-END ", 1)[1]
        for line in run["log"]
        if "TOWN-NAME-END " in line
    ]
    if not expected or ids != expected or markers != [str(len(expected))]:
        raise RuntimeError(
            "town-name observer missing ordered rows or completion/count marker"
        )


# Preserve church/stadium flags, but explicitly control growth-related bits.
GROWTH_FIELDS = (
    "flags",
    "grow_counter",
    "growth_rate",
    "fund_buildings_months",
    "road_build_months",
    "layout",
    "goal",
    "received[0]/old_act",
    "received[0]/new_act",
)
GROWTH_CASES = ("normal", "custom", "none", "funded", "blocked", "supplied")


def town_growth_rows(chunks: core.Chunks) -> dict[int, core.Row]:
    city = chunks["CITY"]
    return {
        index: cast(core.Row, decode_element(city, body))
        for index, body in city["elements"]
    }


def prepare_growth(
    scenario: Scenario, job: core.Job
) -> tuple[Scenario, dict[str, Any]]:
    """Patch only growth inputs in an unchanged-reference-produced modern save."""
    setup = {k: v for k, v in scenario.items() if k != "town_growth"}
    setup["ticks"] = 2 * SNAPSHOT_TICKS + TICKS_PER_DAY
    run = job.reference(cast(Scenario, setup), job.out / scenario["name"] / "prepare")
    if run["exit"] != 0 or not run["snapshots"]:
        raise RuntimeError("town-growth preparation failed")
    fixture = run["snapshots"][-1]
    towns = town_growth_rows(read_save(fixture))
    if len(towns) < len(GROWTH_CASES):
        raise RuntimeError("town-growth fixture needs six CITY records")
    changes: dict[int, dict[str, int | tuple[int, ...]]] = {}
    assignments: dict[int, str] = {}
    for ordinal, (index, fields) in enumerate(towns.items()):
        case = GROWTH_CASES[ordinal % len(GROWTH_CASES)]
        assignments[index] = case
        values: dict[str, int | tuple[int, ...]] = {
            "flags": fields["flags"] & 6 | (0 if case == "normal" else 9),
            "grow_counter": 0,
            "growth_rate": 511,
            "fund_buildings_months": 3 if case == "funded" else 0,
            "road_build_months": 6 if case == "funded" else 0,
            "goal": (1 if case in ("funded", "blocked", "supplied") else 0,) * 6,
        }
        if case == "none":
            values.update(
                {
                    "flags": fields["flags"] & 6 | 8,
                    "grow_counter": 65535,
                    "growth_rate": 65535,
                }
            )
        if case == "funded":
            values["flags"] = fields["flags"] & 6 | 1
        for cargo in range(6):
            for period in ("old", "new"):
                values[f"received[{cargo}]/{period}_act"] = int(case == "supplied")
                values[f"received[{cargo}]/{period}_max"] = int(case == "supplied")
        changes[index] = values
    normalized = fixture.parent / "town-growth-input.sav"
    record = core.patch(fixture, normalized, {"CITY": changes})
    prepared: Scenario = {
        **scenario,
        "kind": "save",
        "save": str(normalized),
        "growth_assignments": assignments,
    }
    return prepared, {**record, "cases": assignments}


def check_growth(scenario: Scenario, run: core.Run) -> dict[str, Any]:
    """Require physical growth and saved control transitions, not equal emptiness."""
    paths = [Path(scenario["save"]), *run["snapshots"]]
    chunks = [read_save(path) for path in paths]
    towns = [town_growth_rows(chunk) for chunk in chunks]
    initial, final = chunks[0], chunks[-1]
    tile_types = [chunk["MAPT"]["raw"] for chunk in chunks]
    houses = sum(
        a >> 4 != 3 and b >> 4 == 3
        for a, b in zip(tile_types[0], tile_types[-1], strict=True)
    )
    roads = sum(
        a >> 4 != 2 and b >> 4 == 2
        for a, b in zip(tile_types[0], tile_types[-1], strict=True)
    )
    if scenario["town_growth"] == "buildings" and roads:
        raise RuntimeError("town built roads while road expansion was disabled")
    if not houses:
        raise RuntimeError("town-growth scenario did not build houses")
    aged_houses = 0
    if scenario["town_growth"] == "buildings":
        if core.save_moment(paths[-1])[0] - core.save_moment(paths[0])[0] < 366:
            raise RuntimeError("yearly house-age scenario did not cross a year")
        # Completion lives in M3LO bit 7; MAP5 is age only for completed houses.
        # Count surviving unchanged house IDs/town owners with the expected age.
        # Full semantic comparison still checks every saved tile, including the
        # construction, replacement and saturation paths outside this witness.
        for i, (before, after) in enumerate(
            zip(tile_types[0], tile_types[-1], strict=True)
        ):
            if before >> 4 != 3 or after >> 4 != 3:
                continue
            if not initial["M3LO"]["raw"][i] & final["M3LO"]["raw"][i] & 128:
                continue
            if any(
                initial[key]["raw"][2 * i : 2 * i + 2]
                != final[key]["raw"][2 * i : 2 * i + 2]
                for key in ("MAP2", "MAP8")
            ):
                continue
            old_age, new_age = initial["MAP5"]["raw"][i], final["MAP5"]["raw"][i]
            aged_houses += old_age < 255 and new_age == old_age + 1
        if not aged_houses:
            raise RuntimeError(
                "yearly traversal did not age any surviving completed house"
            )
    moments = [core.save_moment(path)[2] for path in paths]
    failed_intervals = 0
    for index, case in scenario["growth_assignments"].items():
        if case != "custom" or scenario["town_growth"] == "disabled":
            continue
        # With a fixed rate of 511, successful calls alone repeat every 512
        # ticks. A residue change proves the shorter failed-growth retry ran.
        for before, after, begin, end in zip(
            towns[:-1], towns[1:], moments[:-1], moments[1:], strict=True
        ):
            failed_intervals += (
                before[index]["grow_counter"] - (end - begin)
            ) % 512 != after[index]["grow_counter"]
    if scenario["town_growth"] == "buildings" and not failed_intervals:
        raise RuntimeError("buildings-only growth did not exercise failed retries")
    witnesses: dict[str, dict[str, list[dict[str, Any]]]] = {}
    for case in GROWTH_CASES:
        ids = [
            index
            for index, label in scenario["growth_assignments"].items()
            if label == case
        ]
        rows = [[saved[index] for saved in towns] for index in ids]
        if case == "none" and any(
            row["growth_rate"] != 65535
            or row["flags"] & 1
            or row["grow_counter"] != 65535
            for history in rows
            for row in history
        ):
            raise RuntimeError("disabled custom growth changed its sentinel/counter")
        if case in ("custom", "supplied", "blocked") and any(
            row["growth_rate"] != 511 or not row["flags"] & 8
            for history in rows
            for row in history
        ):
            raise RuntimeError("custom growth rate/flag did not survive reload")
        if case == "funded" and any(
            history[-1]["fund_buildings_months"] or history[-1]["road_build_months"]
            for history in rows
        ):
            raise RuntimeError("monthly funding/road actions did not expire")
        if case in ("blocked", "supplied", "funded") and any(
            history[-1]["flags"] & 1 for history in rows
        ):
            raise RuntimeError("unsatisfied cargo goals did not stop custom growth")
        if case == "supplied" and any(
            history[-1]["received[0]/old_act"] or history[-1]["received[0]/new_act"]
            for history in rows
        ):
            raise RuntimeError(
                "monthly cargo record rotation did not exhaust supplied goals"
            )
        if scenario["town_growth"] == "disabled" and any(
            history[-1]["flags"] & 1 for history in rows
        ):
            raise RuntimeError(
                "disabled global growth did not stop after funding expired"
            )
        if case == "normal" and not any(
            row["growth_rate"] != history[0]["growth_rate"]
            for history in rows
            for row in history[1:]
        ):
            raise RuntimeError("normal growth rate was not recomputed")
        if (
            case in ("custom", "funded")
            and (case == "funded" or scenario["town_growth"] != "disabled")
            and not any(
                row["grow_counter"] != history[0]["grow_counter"]
                for history in rows
                for row in history[1:]
            )
        ):
            raise RuntimeError(f"no grow-counter transition for {case}")
        witnesses[case] = {
            str(index): [{key: row[key] for key in GROWTH_FIELDS} for row in history]
            for index, history in zip(ids, rows, strict=True)
        }
    return {
        "yearly_aged_houses": aged_houses,
        "new_house_tiles": houses,
        "new_road_tiles": roads,
        "failed_growth_intervals": failed_intervals,
        "towns": witnesses,
    }


def growth_scenarios(soak: bool) -> list[Scenario]:
    scenarios: list[Scenario] = []
    for mode in ("buildings", "disabled") if soak else ("buildings",):
        scenario: Scenario = {
            "name": f"town-growth-0-temperate-{mode}-reload",
            "kind": "generate",
            "seed": 12345 if soak else 1,
            "map_log2": 7,
            "land_generator": 1,
            "town_growth": mode,
            "ticks": 370 * TICKS_PER_DAY + SNAPSHOT_TICKS,
            "console": [
                f"setting economy.allow_town_roads {int(mode != 'buildings')}",
                f"setting economy.town_growth_rate {0 if mode == 'disabled' else 4}",
                "unpause",
            ],
            "settings": {
                "difficulty": {"number_towns": 4},
                "game_creation": {"custom_town_number": 12, "landscape": "temperate"},
                "economy": {"town_layout": 0},
            },
        }
        if mode == "disabled":
            scenario["kind"] = "save"
            scenario["save"] = str(ROOT / "migration/saves/opus-55-167-002.sav")
        scenarios.append(scenario)
    return scenarios


class HouseDefinitionCapture(TypedDict):
    definition_rows: int
    hids: int


def house_definition_fixtures(folder: Path) -> None:
    """Documented Action0 house properties loaded from actual GRF files."""
    from .newgrf_loading import action2, grf, info

    folder.mkdir(parents=True, exist_ok=True)

    def word(value: int) -> bytes:
        return struct.pack("<H", value)

    def prop(local: int, number: int, data: bytes) -> bytes:
        return bytes((0, 7, 1, 1, local, number)) + data

    def definition(local: int, substitute: int, **values: bytes) -> list[bytes]:
        return [prop(local, 8, bytes((substitute,)))] + [
            prop(local, int(number, 16), data) for number, data in values.items()
        ]

    main = [info(b"H477")]
    # The file's own badge, which FinaliseBadges adds to every house the file defines.
    main += [bytes((0, 8, 1, 1, 0, 0x18)) + b"newgrf/48343737\0"]
    # The text property 12 names local 2's house with; the mapping is finalised after the
    # file loads, into the spec before its publication.
    main += [bytes((4, 7, 0xFF, 1)) + word(0xD077) + b"Definition house\0"]
    # Properties before the first 08 consume their original lengths, including
    # variable data, without constructing a shell.
    main += [prop(100, 9, b"\xff"), prop(100, 0x23, b"\x02\x00\x07\x01\x09")]
    main += definition(
        0,
        7,
        **{
            "0b": b"\x29",
            "13": word(0xF81F),
            "21": word(2100),
            "22": word(65535),
            "14": b"\x01",
        },
    )
    main += definition(1, 8)
    # Repeated 08 must preserve the first substitute and all modified fields.
    main += [prop(0, 8, b"\x00"), prop(0, 0x15, b"\x07")]
    main += definition(
        2,
        0,
        **{
            "0b": b"\x49",
            "0c": b"\x1d",
            "13": word(0),
            "14": b"\x34",
            "1d": b"\x12",
            "16": b"\xff",
            "1b": b"\x00",
            "1c": b"\x08",
            "21": word(2345),
            "22": word(65535),
            "15": b"\x07",
            "12": word(0xD077),
        },
    )
    main += [
        prop(2, 0x20, b"\x01\x00"),
        prop(2, 0x20, b"\x02\x02\xff"),
        prop(2, 0x23, b"\x02\x00\x07\x02\x09"),
    ]
    # Missing/nonpart neighbour, population on a part, substitute size mismatch,
    # and an available part without a north-tile size each fail local validation.
    main += definition(3, 7) + definition(4, 0, **{"13": word(0)})
    main += definition(5, 7) + definition(6, 8, **{"0b": b"\x01"})
    main += definition(7, 0, **{"09": b"\x08"}) + definition(8, 8)
    main += definition(9, 8, **{"13": word(0x101F)})
    main += definition(10, 0, **{"13": word(0), "0f": b"\x80", "0a": word(0x9697)})
    # Retained nonconsecutive HIDS entries exercise the second validation pass.
    main += definition(12, 7, **{"13": word(0)}) + definition(13, 8)
    # Disable original houses after all substitutes have copied their defaults.
    main += [bytes((0, 7, 1, 110, 0, 8)) + b"\xff" * 110]
    conflict = [info(b"O477")] + definition(0, 0, **{"13": word(0), "15": b"\x07"})
    colours = (
        [info(b"B477")]
        + definition(0, 0, **{"13": word(0), "0b": b"\x4d"})
        + [prop(0, 0x17, b"\x01\x02")]
    )
    cargo = (
        [info(b"C477")]
        + definition(0, 0, **{"13": word(0)})
        + [prop(0, 0x23, b"\x01\x02")]
    )
    badges = [
        info(b"D477"),
        bytes((0, 8, 1, 2, 0, 0x18)) + b"house/keep\x00house/partial\x00",
    ] + definition(0, 0, **{"13": word(0)})
    badges += [prop(0, 0x24, word(1) + word(0)), prop(0, 0x24, word(2) + word(1))]
    oversized = (
        [info(b"L477")]
        + definition(0, 0, **{"13": word(0), "0b": b"\x35"})
        + [prop(0, 0x23, b"\x11")]
    )
    invalid_id = (
        [info(b"I477")]
        + definition(0, 0, **{"13": word(0), "0b": b"\x36"})
        + [bytes((0, 7, 1, 1, 255)) + word(65535) + b"\x08\x00"]
    )
    # Equal houses whose AllowConstruction callback (0x17) answers 0 and 1.
    # They share local 0's long introduction year, so EnsureEarlyHouse repairs
    # all three together.
    reject = [info(b"R477")]
    for local in (0, 1):
        reject += definition(
            local,
            0,
            **{
                "13": word(0xF81F),
                "21": word(2100),
                "22": word(65535),
                "14": b"\x01",
            },
        )
        reject += [
            action2(7, local, [(0x8000 | local, 0x17, 0x17)]),
            bytes((3, 7, 1, local, 0)) + word(local),
        ]
    for name, actions in (
        ("houses", main),
        ("conflict", conflict),
        ("colours", colours),
        ("cargo", cargo),
        ("badges", badges),
        ("oversized", oversized),
        ("invalid-id", invalid_id),
        ("reject", reject),
    ):
        (folder / f"{name}.grf").write_bytes(grf(actions, 2))


def prepare_house_definitions(
    scenario: Scenario, job: core.Job, result: core.Result
) -> Scenario:
    folder = job.out / scenario["name"] / "input"
    house_definition_fixtures(folder / "grfs")
    executables = job.prepared_console("towns", adapter, folder)
    scenario = {
        **scenario,
        "executables": executables,
        "house_definition_dir": str(folder / "grfs"),
    }
    saves = {role: folder / role / "houses.sav" for role in executables}

    def capture_scenario(role: str) -> Scenario:
        return {
            **scenario,
            "console": [
                f'towns_scenario definitions "{folder / "grfs"}" "{saves[role]}"'
            ],
            "ticks": 1,
        }

    runs = job.capture_pair(capture_scenario, executables, folder)
    for role, run in runs.items():
        if (
            run["exit"]
            or not saves[role].is_file()
            or "TOWN definition-complete true" not in run["log"]
        ):
            raise RuntimeError("house definition file-loaded capture failed: " + role)
    differences = core.compare_pair(saves)
    traces = {
        role: [line for line in run["log"] if line.startswith("TOWN definition")]
        for role, run in runs.items()
    }
    if differences or traces["reference"] != traces["candidate"]:
        result["differences"].extend(differences)
        raise RuntimeError(
            "house definition eligibility, placement, cargo or RNG differs"
        )
    core.findings(result)["house_definition_capture"] = HouseDefinitionCapture(
        definition_rows=len(traces["reference"]),
        hids=len(read_save(saves["reference"])["HIDS"]["elements"]),
    )
    return {
        **scenario,
        "kind": "save",
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
        "console": ["towns_scenario definitions-inspect", "unpause"],
    }


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    folder.mkdir(parents=True, exist_ok=True)
    local = folder / "towns-console.cpp"
    local.write_bytes((ROOT / "tools/simulation/towns-console.cpp").read_bytes())
    shutil.copy2(ROOT / "tools/simulation/storage-console.inc", folder)
    shutil.copy2(ROOT / "tools/simulation/house-resolver-console.inc", folder)
    from .console_adapter import console_adapter, error_messages

    return console_adapter(
        build,
        folder,
        env,
        local,
        "towns",
        wraps=error_messages(build),
        native_test_support=True,
    )


def prepare_founding(
    scenario: Scenario, job: core.Job, result: core.Result
) -> Scenario:
    if scenario["town_founding"] == "definitions":
        return prepare_house_definitions(scenario, job, result)
    folder = job.out / scenario["name"] / "input"
    executables = job.prepared_console("towns", adapter, folder)
    scenario = {**scenario, "executables": executables}
    if scenario["town_founding"] == "data":
        return {**scenario, "console": ["towns_scenario data", "unpause"]}
    if scenario["town_founding"] == "storage":
        from .core import normalize

        source, core.findings(result)["storage_source_input"] = normalize(
            Path(scenario["save"]), folder / "source"
        )
        scenario = {**scenario, "save": str(source)}
        captures: dict[str, list[core.Row]] = {}
        action2: dict[str, list[str]] = {}
        saves = {role: folder / role / "storage.sav" for role in executables}

        def capture_scenario(role: str) -> Scenario:
            return {
                **scenario,
                "console": [f'towns_scenario storage "{saves[role]}"'],
                "ticks": 1,
            }

        runs = job.capture_pair(capture_scenario, executables, folder)
        for role, run in runs.items():
            save = saves[role]
            if (
                run["exit"]
                or "STORAGE saved true" not in run["log"]
                or not save.is_file()
            ):
                raise RuntimeError(f"{role} nonempty storage capture failed")
            markers = [
                line for line in run["log"] if line.startswith("STORAGE action2 ")
            ]
            if len(markers) != 1:
                raise RuntimeError(f"{role} real common Action2 cases missing")
            action2[role] = markers
            chunk = read_save(save)["PSAC"]
            values = [
                cast(core.Row, decode_element(chunk, body))
                for _, body in chunk["elements"]
            ]
            if len(values) != 4 or not all(any(row["storage"]) for row in values):
                raise RuntimeError(f"{role} nonempty PSAC marker missing")
            captures[role] = values
        if (
            action2["reference"] != action2["candidate"]
            or captures["reference"] != captures["candidate"]
            or core.compare_pair(saves)
        ):
            raise RuntimeError(
                "captured storage payloads or native associations differ"
            )
        save, core.findings(result)["storage_reload_input"] = normalize(
            saves["reference"], folder / "normalized"
        )
        return {
            **scenario,
            "kind": "save",
            "save": str(save),
            "console": ["towns_scenario storage-inspect", "unpause"],
        }
    if scenario["town_founding"] == "authority":
        return {**scenario, "console": ["towns_scenario authority", "unpause"]}
    if scenario["town_founding"] == "houses":
        return {
            **scenario,
            "console": [
                "setting economy.town_cargogen_mode 1",
                "towns_scenario houses",
                "unpause",
            ],
        }
    return {**scenario, "console": ["towns_scenario commands", "unpause"]}


def _founding_base(name: str, soak: bool) -> Scenario:
    return {
        "name": name,
        "kind": "generate",
        "seed": 12345 if soak else 1,
        "map_log2": 7,
        "land_generator": 1,
        "ticks": (3 if soak else 2) * SNAPSHOT_TICKS,
        "settings": {
            "difficulty": {"number_towns": 4},
            "game_creation": {"custom_town_number": 1, "landscape": "temperate"},
            "economy": {"town_layout": 0},
        },
    }


def founding_scenarios(soak: bool) -> list[Scenario]:
    no_cities = _founding_base("town-founding-no-cities", soak)
    no_cities["town_founding"] = "commands"
    cast(dict[str, dict[str, Any]], no_cities["settings"])["economy"][
        "larger_towns"
    ] = 0
    return [no_cities]


def house_scenarios(soak: bool) -> list[Scenario]:
    """Placement, clearance, autoslope, lift and rebuild; house definitions."""
    binomial = _founding_base("town-houses-binomial", soak)
    binomial["town_founding"] = "houses"
    binomial["ticks"] = (90 if soak else 60) * TICKS_PER_DAY + SNAPSHOT_TICKS
    definitions = _founding_base("town-house-definitions-reload", soak)
    definitions["town_founding"] = "definitions"
    definitions["ticks"] = 1
    definitions["short_checkpoint"] = True
    return [binomial, definitions]


def town(
    name: object, population: object, city: object, x: object, y: object
) -> dict[str, object]:
    return {"name": name, "population": population, "city": city, "x": x, "y": y}


# File name, contents (None: missing) and expected towns, signs and error lines.
TOWN_DATA_INPUTS: tuple[tuple[str, str | None, int, int, int], ...] = (
    (
        "valid-ccw.json",
        json.dumps(
            [
                town("Import Alpha", 0, False, 0.25, 0.3),
                town("Import Beta", 400, True, 0.6, 0.55),
                town("Import Gamma", 250.7, False, 0.8, 0.2),
            ]
        ),
        3,
        0,
        0,
    ),
    (
        "valid-cw.json",
        json.dumps(
            [
                # A negative population narrows to a huge unsigned target.
                town("Import Delta", -5, True, 0.5, 0.5),
                # The spiral reaches a void edge tile, where Command::Do returns a
                # default TownID (0): the import expands town 0 instead.
                town("Import Epsilon", 100, False, 0.01, 0.99),
            ]
        ),
        1,
        0,
        0,
    ),
    (
        "duplicate-cw.json",
        json.dumps(
            [
                town("Import Alpha", 10, False, 0.3, 0.3),
                town("Import Beta", 10, False, 0.7, 0.4),
            ]
        ),
        0,
        2,
        1,
    ),
    (
        "malformed-later.json",
        json.dumps(
            [
                town("Import Zeta", 5000, False, 0.4, 0.7),
                town("Import Eta", "many", False, 0.5, 0.5),
            ]
        ),
        1,
        0,
        1,
    ),
    (
        "bad-coordinate-cw.json",
        json.dumps(
            [
                town("Import Theta", 10, False, 0.3, 0.6),
                town("Import Iota", 10, False, 1.0, 0.5),
            ]
        ),
        1,
        0,
        1,
    ),
    (
        # The conversions of numbers that no uint32_t holds: a target of 0, as for a number
        # past 2^63, and of 1. The byte order mark is skipped, and a NUL ends the text.
        "numbers-cw.json",
        "\ufeff"
        + json.dumps(
            [
                town("Import Kappa", 1e30, False, 0.55, 0.75),
                town("Import Lambda", 4294967297.5, False, 0.2, 0.75),
            ]
        )
        + "\0]",
        2,
        0,
        0,
    ),
    (
        # As a float it is 1.
        "rounded-coordinate.json",
        json.dumps([town("Import Mu", 10, False, 0.99999999, 0.5)]),
        0,
        0,
        1,
    ),
    ("not-array.json", json.dumps({"name": "Import"}), 0, 0, 1),
    ("syntax.json", "[{", 0, 0, 1),
    ("not-object.json", "[5]", 0, 0, 1),
    ("bad-name.json", json.dumps([town(5, 1, False, 0.5, 0.5)]), 0, 0, 1),
    ("missing.json", None, 0, 0, 1),
    (
        # The wrapped counter-clockwise coordinate leaves the spiral entirely outside the map.
        "empty-spiral.json",
        json.dumps([town("Import Empty", 10, False, 0.001, 0.5)]),
        0,
        0,
        1,
    ),
)


def check_town_data(run: core.Run) -> None:
    """Each input reports its founded towns, failure signs and error lines."""
    rows = {
        p[2]: p[3:6]
        for line in run["log"]
        if line.startswith("TOWN data ") and len(p := line.split()) == 10
    }
    for name, _, towns, signs, errors in TOWN_DATA_INPUTS:
        if rows.get(name) != [str(towns), str(signs), str(errors)]:
            raise RuntimeError(f"town data {name}: {rows.get(name)}")
    if sum(line.startswith("TOWN data-error ") for line in run["log"]) != sum(
        errors for _, _, _, _, errors in TOWN_DATA_INPUTS
    ):
        raise RuntimeError("import error messages missing")
    if sum(line.startswith("TOWN data-town ") for line in run["log"]) != 8:
        raise RuntimeError("imported town records missing")


def command_scenarios(soak: bool) -> list[Scenario]:
    scenario = _founding_base("town-commands", soak)
    scenario["town_founding"] = "authority"
    scenario["ticks"] = 14 * TICKS_PER_DAY + SNAPSHOT_TICKS
    return [scenario]


def scenarios(soak: bool) -> list[Scenario]:
    # One non-English mapgen scenario (live town_name setting -> GenerateTownName,
    # while other generated scenarios cover English) + one 1024x1024 seeded map
    # covering all 21 built-in styles across all 106 explicit seeds (2,226 pairs)
    # instead of 42 separate launches.
    generate_names: Scenario = {
        "name": "town-names-generate",
        "kind": "generate",
        "seed": 12345 if soak else 1,
        "map_log2": 6,
        "land_generator": 1,
        "town_style": TOWN_STYLES.index("czech"),
        "town_seeds": False,
        "short_checkpoint": True,
        "ticks": 64,
        "console": ["start_ai MigrationTownNames", "unpause"],
        "settings": {
            "difficulty": {"number_towns": 4},
            "game_creation": {
                "custom_town_number": 8,
                "town_name": "czech",
            },
        },
    }
    names: Scenario = {
        "name": "town-names-seeds",
        "kind": "generate",
        "seed": 12345 if soak else 1,
        "map_log2": 10,
        "land_generator": 1,
        "town_seeds": True,
        "short_checkpoint": True,
        "ticks": 64,
        "console": ["start_ai MigrationTownNames", "unpause"],
        "settings": {
            "difficulty": {"number_towns": 4},
            "game_creation": {"custom_town_number": 3000, "town_name": "english"},
        },
    }
    return [
        generate_names,
        names,
        *growth_scenarios(soak),
        *founding_scenarios(soak),
        *house_scenarios(soak),
        *command_scenarios(soak),
        {
            "name": "town-data-import",
            "kind": "generate",
            "seed": 1,
            "map_log2": 7,
            "land_generator": 1,
            "town_founding": "data",
            "short_checkpoint": True,
            "ticks": 1,
            "settings": {
                "difficulty": {"number_towns": 4},
                "game_creation": {"custom_town_number": 4},
            },
        },
        {
            "name": "town-storage-reload",
            "witnesses": not soak,
            "kind": "save",
            "save": str(ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            "town_founding": "storage",
            "short_checkpoint": True,
            "ticks": 1,
        },
        {
            "name": "town-house-watched-cargo",
            "kind": "save",
            "save": str(ROOT / "migration/saves/padhattan-ridge-1996.sav"),
            "watched_cargo": True,
            "short_checkpoint": True,
            "ticks": 600,
            "console": ["setting difficulty.disasters 0", "unpause"],
        },
    ]


def _prepare_watched_cargo(
    scenario: Scenario, job: core.Job, result: core.Result
) -> Scenario:
    folder = job.out / scenario["name"] / "input"
    normalized, record = core.normalize(Path(scenario["save"]), folder / "normalized")
    data = normalized.read_bytes()
    chunks = savegame.parse_save(data, normalized.name)
    width = core.rows(chunks, "MAPS")[0]["dim_x"]
    mapt = chunks["MAPT"]["raw"]
    map8 = bytearray(chunks["MAP8"]["raw"])
    map7 = bytearray(chunks["MAP7"]["raw"])
    stations = [
        (tile % width, tile // width) for tile, b in enumerate(mapt) if b >> 4 == 5
    ]
    rewritten: list[int] = []
    for tile, kind in enumerate(mapt):
        if kind >> 4 != 3:
            continue
        raw = int.from_bytes(map8[2 * tile : 2 * tile + 2], "big")
        if raw & 0xFFF != 6:
            continue
        x, y = tile % width, tile // width
        if any(max(abs(x - sx), abs(y - sy)) <= 5 for sx, sy in stations):
            struct.pack_into(
                ">H", map8, 2 * tile, (raw & 0xF000) | newgrf_callbacks.NEW_HOUSE_OFFSET
            )
            map7[tile] = 0
            rewritten.append(tile)
    if len(rewritten) != 35:
        raise RuntimeError(
            f"expected 35 house-6 tiles near stations, found {len(rewritten)}"
        )
    data = savegame.set_map_arrays(data, {"MAP8": bytes(map8), "MAP7": bytes(map7)})
    grf_bytes = newgrf_callbacks.house_watched_cargo_grf()
    row = savegame.NewGRFRow(
        newgrf_callbacks.HOUSE_FILENAME,
        newgrf_callbacks.HOUSE_GRFID,
        newgrf_callbacks.md5sum(grf_bytes),
    )
    data = savegame.set_newgrfs(data, [row])
    header: list[savegame.Field] = [
        {"type": 6, "key": "grfid"},
        {"type": 4, "key": "entity_id"},
        {"type": 4, "key": "substitute_id"},
    ]
    houses = {
        i: struct.pack(">IHH", 0, 0, 0)
        for i in range(newgrf_callbacks.NEW_HOUSE_OFFSET)
    }
    houses[newgrf_callbacks.NEW_HOUSE_OFFSET] = struct.pack(
        ">IHH", int.from_bytes(newgrf_callbacks.HOUSE_GRFID, "little"), 0, 6
    )
    data = savegame.set_elements(data, "HIDS", header, houses)
    target = folder / "watched-cargo-input.sav"
    target.write_bytes(data)
    core.findings(result)["watched_cargo_input"] = {
        **record,
        "rewritten_tiles": len(rewritten),
    }
    return {**scenario, "save": str(target)}


def _check_watched_cargo(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode | Literal["capture"],
    role: core.Role,
    result: core.Result,
) -> None:
    if run["exit"] or not run["snapshots"]:
        raise RuntimeError(f"{mode}/{role}: town-house-watched-cargo failed")
    faults = (f"[{newgrf_callbacks.HOUSE_FILENAME}:", "FinaliseHouseArray")
    for line in run["log"]:
        if any(fault in line for fault in faults):
            raise RuntimeError(f"{mode}/{role}: NewGRF error: {line}")
    initial = read_save(Path(scenario["save"]))
    final = read_save(run["snapshots"][-1])
    watched = [
        tile
        for tile, kind in enumerate(initial["MAPT"]["raw"])
        if kind >> 4 == 3
        and int.from_bytes(initial["MAP8"]["raw"][2 * tile : 2 * tile + 2], "big")
        & 0xFFF
        == newgrf_callbacks.NEW_HOUSE_OFFSET
    ]
    if len(watched) != 35:
        raise RuntimeError(
            f"{mode}/{role}: expected 35 watched house tiles, got {len(watched)}"
        )
    animated = [
        (tile, final["MAP7"]["raw"][tile])
        for tile in watched
        if final["MAPT"]["raw"][tile] >> 4 == 3
        and int.from_bytes(final["MAP8"]["raw"][2 * tile : 2 * tile + 2], "big") & 0xFFF
        == newgrf_callbacks.NEW_HOUSE_OFFSET
        and final["MAP7"]["raw"][tile] > 0
    ]
    if not animated:
        raise RuntimeError(
            f"{mode}/{role}: no watched house-110 tile advanced its MAP7 animation frame"
        )
    core.findings(result)[f"{mode}_{role}_watched_cargo"] = {
        "watched_tiles": len(watched),
        "animated_tiles": len(animated),
    }


def _check_houses_founding(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode | Literal["capture"],
    role: core.Role,
    result: core.Result,
) -> None:
    if counts := branch_witnesses(scenario, run, role, "house", HOUSE_BRANCHES):
        core.findings(result)[mode + "_house_branches"] = counts
    markers = (
        "parent-readonly-null true",
        "construction-production-var44-var64-var65 true",
    )
    if any("HOUSE_RESOLVER " + marker not in run["log"] for marker in markers):
        raise RuntimeError("house resolver mandatory semantic marker missing")
    if not any(line.startswith("TOWN house-done ") for line in run["log"]):
        raise RuntimeError("house command witness missing")
    overrides = [
        line.split() for line in run["log"] if line.startswith("TOWN house-override ")
    ]
    if (
        len(overrides) != 12
        or {int(line[3]) for line in overrides} != {1, 2, 4}
        or any(not any(word.startswith("rng=") for word in line) for line in overrides)
    ):
        raise RuntimeError("overridden-house placement/RNG trace missing")


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if scenario.get("watched_cargo"):
        return _prepare_watched_cargo(scenario, job, result)
    if "town_founding" in scenario:
        return prepare_founding(scenario, job, result)
    if "town_growth" in scenario:
        scenario, core.findings(result)["reload_input"] = prepare_growth(scenario, job)
    if scenario.get("town_seeds"):
        scenario, core.findings(result)["town_name_input"] = prepare_town_names(
            scenario, job
        )
    return scenario


HOUSE_BRANCHES = (
    "stage complete lift_start lift_stop rebuild replace clear_auto clear_refused "
    "clear_execute autoslope place place_error protected binomial"
).split()
FOUNDING_BRANCHES = (
    "placement growth generated coast manual deity editor duplicate "
    "retry rename name_duplicate grid name_set no_cities"
).split()


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode | Literal["capture"],
    role: core.Role,
    result: core.Result,
) -> None:
    if scenario.get("watched_cargo"):
        _check_watched_cargo(scenario, run, mode, role, result)
        return
    if scenario.get("town_founding") == "data":
        check_town_data(run)
    elif scenario.get("town_founding") == "definitions" and not run["exit"]:
        if "TOWN definition-reloaded true" not in run["log"]:
            raise RuntimeError(
                "house definition HIDS/occupied tile reload witness missing"
            )
    elif scenario.get("town_founding") == "storage" and not run["exit"]:
        if "STORAGE reloaded true" not in run["log"] or not any(
            line.startswith("STORAGE action2 ") for line in run["log"]
        ):
            raise RuntimeError("nonempty storage reference/owner reload marker missing")
        if counts := branch_witnesses(
            scenario,
            run,
            role,
            "common_action2",
            "binary error indirect linear procedure reseed storage".split(),
        ):
            core.findings(result)[mode + "_common_action2_branches"] = counts
    elif scenario.get("town_founding") == "authority" and not run["exit"]:
        required = "action delete delete_bridge delete_oilrig destruct object_detach object_rehome statue".split()
        if counts := branch_witnesses(scenario, run, role, "town_command", required):
            core.findings(result)[mode + "_town_command_branches"] = counts
        markers = (
            "oilrig-refusal true true",
            "deleted-dependencies true true",
            "deletion true true true",
            "deletion-reuse true",
            "final-town 0 0",
        )
        if any("TOWN " + marker not in run["log"] for marker in markers):
            raise RuntimeError("town authority/deletion witness missing")
    elif scenario.get("town_founding") == "houses" and not run["exit"]:
        _check_houses_founding(scenario, run, mode, role, result)
    elif "town_founding" in scenario and not run["exit"] and run["snapshots"]:
        counts = branch_witnesses(scenario, run, role, "town", FOUNDING_BRANCHES)
        if counts:
            core.findings(result)[mode + "_town_branches"] = counts
        expected = (
            "automatic true true",
            "lifetime true true",
            "reuse true",
            "generate true",
            "name-generated true ",
            "default 4 65535",
        )
        if any(
            not any(line.startswith("TOWN " + marker) for line in run["log"])
            for marker in expected
        ):
            raise RuntimeError("town command/lifetime witness missing")
    if "town_growth" in scenario:
        core.findings(result)[f"{mode}_{role}_town_growth"] = check_growth(
            scenario, run
        )
    if "town_seeds" in scenario:
        check_town_observer(scenario, run)


def install(scenario: Scenario, run_dir: Path) -> None:
    if scenario.get("watched_cargo"):
        newgrf_callbacks.install_file(
            run_dir,
            newgrf_callbacks.HOUSE_FILENAME,
            newgrf_callbacks.house_watched_cargo_grf(),
        )
    if scenario.get("town_founding") == "data":
        (run_dir / "town-data").mkdir(exist_ok=True)
        for name, text, *_ in TOWN_DATA_INPUTS:
            if text is not None:
                (run_dir / "town-data" / name).write_text(text)
        names = "\n".join(name for name, *_ in TOWN_DATA_INPUTS)
        (run_dir / "town-data-inputs.txt").write_text(names + "\n")
    if "house_definition_dir" in scenario:
        for personal in (
            ".openttd",
            ".openttd-rust",
            "xdg-data/openttd",
            "xdg-data/openttd-rust",
        ):
            target = run_dir / personal / "newgrf/owner477"
            target.mkdir(parents=True, exist_ok=True)
            for source in Path(scenario["house_definition_dir"]).glob("*.grf"):
                shutil.copy2(source, target / source.name)
    if "town_seeds" in scenario:
        shutil.copytree(scenario["scenario_ai"], run_dir / "ai/town-names")


def game_args(scenario: Scenario) -> list[str]:
    return ["-d", "script=2"] if "town_seeds" in scenario else []


PREPARE_ORDER = 1


AI_FOLDER = "town-name-observer"


def uses_ai(scenario: Scenario) -> bool:
    return "town_seeds" in scenario
