"""towns scenario evidence."""

import re
import shutil
import struct
from pathlib import Path
from typing import Any, Literal, NotRequired, TypedDict, cast

from . import core, gui, newgrf_callbacks, newgrf_drawing, preload, savegame
from .core import (
    ROOT,
    SNAPSHOT_TICKS,
    TICKS_PER_DAY,
    decode_element,
    read_save,
)


class Scenario(core.Scenario):
    town_style: NotRequired[int]
    town_seeds: NotRequired[bool]
    town_growth: NotRequired[str]
    growth_assignments: NotRequired[dict[int, str]]
    house_definitions: NotRequired[bool]
    house_definition_dir: NotRequired[str]
    house_definition_gui_script: NotRequired[str]
    preload: NotRequired[str]
    fonts_file: NotRequired[str]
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


HOUSE_DEFINITION_GRFS = (
    "owner477-houses.grf",
    "owner477-conflict.grf",
    "owner477-colours.grf",
    "owner477-cargo.grf",
    "owner477-badges.grf",
    "owner477-oversized.grf",
    "owner477-invalid-id.grf",
    "owner477-reject.grf",
)
H477_GRFID = int.from_bytes(b"H477", "little")
R477_GRFID = int.from_bytes(b"R477", "little")
H477_VALID_LOCALS = frozenset({0, 1, 2, 4, 6, 8, 10, 12, 13})
H477_REJECTED_LOCALS = frozenset({3, 5, 7, 9})
R477_LOCALS = frozenset({0, 1})
HOUSE_DEFINITION_DIAGNOSTICS = (
    "[owner477-colours.grf:5] DecodeSpecialSprite: Tried to read past end of pseudo-sprite data",
    "[owner477-cargo.grf:4] DecodeSpecialSprite: Tried to read past end of pseudo-sprite data",
    "[owner477-badges.grf:6] DecodeSpecialSprite: Tried to read past end of pseudo-sprite data",
    "[owner477-invalid-id.grf:5] TownHouseChangeInfo: Too many houses loaded (65536), max (4096). Ignoring.",
    "FinaliseHouseArray: owner477-houses.grf defines house 3 as multitile, but no suitable tiles follow. Disabling house.",
    "FinaliseHouseArray: owner477-houses.grf defines multitile house 5 with non-zero population on additional tiles. Disabling house.",
    "FinaliseHouseArray: owner477-houses.grf defines house 7 with different house size then it's substitute type. Disabling house.",
    "FinaliseHouseArray: owner477-houses.grf defines house 9 without a size but marked it as available. Disabling house.",
)


class HouseDefinitionCapture(TypedDict):
    hids: int
    h477_tiles: int
    missing_h477_substituted: int
    r477_allow_tiles: int
    diagnostics: int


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
        ("owner477-houses.grf", main),
        ("owner477-conflict.grf", conflict),
        ("owner477-colours.grf", colours),
        ("owner477-cargo.grf", cargo),
        ("owner477-badges.grf", badges),
        ("owner477-oversized.grf", oversized),
        ("owner477-invalid-id.grf", invalid_id),
        ("owner477-reject.grf", reject),
    ):
        (folder / name).write_bytes(grf(actions, 2))


def _house_definition_diagnostics(log: list[str]) -> list[str]:
    """Filter `-d grf=1` diagnostics for the owner477 house-definition GRFs."""
    return [
        line
        for line in log
        if any(
            token in line
            for token in (
                "DecodeSpecialSprite:",
                "TownHouseChangeInfo:",
                "FinaliseHouseArray:",
            )
        )
    ]


def _check_house_definition_diagnostics(log: list[str], context: str) -> list[str]:
    lines = _house_definition_diagnostics(log)
    for expected in HOUSE_DEFINITION_DIAGNOSTICS:
        if not any(expected in line for line in lines):
            raise RuntimeError(f"{context}: missing NewGRF diagnostic: {expected}")
    return lines


def _decode_house_definition_hids(
    chunks: core.Chunks,
) -> dict[int, tuple[int, int, int]]:
    """Decode HIDS (`index -> (grfid, entity_id, substitute_id)`) and verify owner477 locals."""
    hids_chunk = chunks["HIDS"]
    hids: dict[int, tuple[int, int, int]] = {}
    for index, body in hids_chunk["elements"]:
        row = cast(core.Row, decode_element(hids_chunk, body))
        hids[index] = (
            int(row["grfid"]),
            int(row["entity_id"]),
            int(row["substitute_id"]),
        )
    h477_locals = {local for grfid, local, _ in hids.values() if grfid == H477_GRFID}
    r477_locals = {local for grfid, local, _ in hids.values() if grfid == R477_GRFID}
    if not H477_VALID_LOCALS.issubset(h477_locals):
        raise RuntimeError(f"HIDS missing valid H477 locals: {sorted(h477_locals)}")
    if rejected := h477_locals & H477_REJECTED_LOCALS:
        raise RuntimeError(f"HIDS retained invalid H477 locals: {sorted(rejected)}")
    if r477_locals != R477_LOCALS:
        raise RuntimeError(f"HIDS R477 locals mismatch: {sorted(r477_locals)}")
    return hids


def _h477_tile_substitutes(
    chunks: core.Chunks, hids: dict[int, tuple[int, int, int]]
) -> dict[int, int]:
    """Return `tile -> substitute_id` for every occupied `H477` house tile on the map."""
    mapt = chunks["MAPT"]["raw"]
    map8 = chunks["MAP8"]["raw"]
    substitutes: dict[int, int] = {}
    for tile, kind in enumerate(mapt):
        if kind >> 4 != 3:
            continue
        house_id = int.from_bytes(map8[2 * tile : 2 * tile + 2], "big") & 0xFFF
        entry = hids.get(house_id)
        if entry is not None and entry[0] == H477_GRFID:
            substitutes[tile] = entry[2]
    return substitutes


def _house_definition_counts(
    chunks: core.Chunks,
) -> tuple[dict[int, tuple[int, int, int]], int, int, int]:
    """Decode HIDS and count MAP8 tiles owned by H477, R477 local 0 (rejected) and R477 local 1."""
    hids = _decode_house_definition_hids(chunks)
    mapt = chunks["MAPT"]["raw"]
    map8 = chunks["MAP8"]["raw"]
    counts = {
        (H477_GRFID, None): 0,
        (R477_GRFID, 0): 0,
        (R477_GRFID, 1): 0,
    }
    for tile, kind in enumerate(mapt):
        if kind >> 4 != 3:
            continue
        house_id = int.from_bytes(map8[2 * tile : 2 * tile + 2], "big") & 0xFFF
        entry = hids.get(house_id)
        if entry is None:
            continue
        grfid, local, _ = entry
        key = (H477_GRFID, None) if grfid == H477_GRFID else (grfid, local)
        if key in counts:
            counts[key] += 1
    return (
        hids,
        counts[(H477_GRFID, None)],
        counts[(R477_GRFID, 0)],
        counts[(R477_GRFID, 1)],
    )


def _render_gui_steps(steps: tuple[gui.Step, ...]) -> str:
    """Render `gui.Step` actions into the `openttd_gui_input` script format."""
    lines: list[str] = []
    for index, step in enumerate(steps):
        if step.approach:
            lines += [f"step {2 * index}", *step.approach]
        lines += [f"step {2 * index + 1}", *step.act, f"round {step.wait}"]
    return "".join(f"{line}\n" for line in lines)


def _live_remove_h477_script() -> str:
    """GUI input script removing active H477 (`owner477-houses.grf`) and applying live reload."""
    return _render_gui_steps(
        (
            gui.Step(
                "the save is loaded",
                "enter",
                (),
                ("enter", "motion 320 240"),
                gui.LOADING,
            ),
            gui.key("dismiss startup NewGRF errors", "delete"),
            gui.choose("settings menu: NewGRF settings", (52, 11), 58),
            gui.click("active: select owner477-houses", 150, 122),
            gui.click("active: remove owner477-houses", 133, 210),
            gui.click("apply changes: open confirmation", 516, 408),
            gui.click("confirmation: answer Yes", 367, 275),
            gui.click("NewGRF settings: close after apply", 78, 52),
            gui.close("the window is closed", 1),
        )
    )


def _decode_active_grfids(chunks: dict) -> set[int]:
    """Decode every active GRFID from a savegame's NGRF table chunk."""
    grfids: set[int] = set()
    for _, payload in chunks["NGRF"]["elements"]:
        fields = decode_element(chunks["NGRF"], payload)
        if fields is None:
            raise RuntimeError("NGRF chunk has no table header after live H477 removal")
        grfids.add(int(fields["ident.grfid"]))
    return grfids


def _verify_live_h477_removal(
    scenario: Scenario,
    job: core.Job,
    result: core.Result,
    initial_saves: dict[str, Path],
    initial_chunks: core.Chunks,
) -> int:
    """Remove H477 via live in-game NewGRF settings Apply (`ReloadNewGRFData`) and check tiles."""
    folder = job.out / scenario["name"] / "input"
    hids = _decode_house_definition_hids(initial_chunks)
    initial_h477_substitutes = _h477_tile_substitutes(initial_chunks, hids)
    libraries = [
        str(
            preload.library(
                gui.LIBRARY_SOURCE, "openttd_gui_input", job.out / "gui-input", job.env
            )
        )
    ]
    if gui.sanitized():
        libraries.insert(0, preload.address_sanitizer(job.env))
    fonts_file = folder / "fonts.conf"
    fonts_file.write_text('<?xml version="1.0"?><fontconfig></fontconfig>\n')
    script_body = _live_remove_h477_script()

    def live_remove_scenario(role: str) -> Scenario:
        return {
            **scenario,
            "kind": "save",
            "save": str(initial_saves[role]),
            "house_definition_gui_script": script_body,
            "preload": ":".join(libraries),
            "fonts_file": str(fonts_file.absolute()),
            "video": "-vsdl:no_threads",
            "ticks": 1,
            "short_checkpoint": True,
            "console": [],
            "settings": {
                **scenario.get("settings", {}),
                "gui": {"scenario_developer": "true"},
            },
        }

    live_runs = job.capture_pair(
        live_remove_scenario, job.binaries, folder / "live-remove-h477"
    )
    live_saves = {
        role: run["snapshots"][-1]
        for role, run in live_runs.items()
        if not run["exit"] and run["snapshots"]
    }
    if len(live_saves) != len(live_runs):
        raise RuntimeError("live in-game H477 removal failed")
    if live_diffs := core.compare_pair(live_saves):
        result["differences"].extend(live_diffs)
        raise RuntimeError("live in-game H477 removal save differs")
    reloaded_chunks = read_save(live_saves["reference"])
    if H477_GRFID in _decode_active_grfids(reloaded_chunks):
        raise RuntimeError("live in-game NewGRF Apply did not remove H477 from NGRF")
    reloaded_hids = _decode_house_definition_hids(reloaded_chunks)
    if {k: v for k, v in reloaded_hids.items() if v[0] == H477_GRFID} != {
        k: v for k, v in hids.items() if v[0] == H477_GRFID
    }:
        raise RuntimeError("live in-game H477 removal did not retain HIDS mappings")
    reloaded_mapt = reloaded_chunks["MAPT"]["raw"]
    reloaded_map8 = reloaded_chunks["MAP8"]["raw"]
    for tile, expected_sub in initial_h477_substitutes.items():
        actual_clean = (
            int.from_bytes(reloaded_map8[2 * tile : 2 * tile + 2], "big") & 0xFFF
        )
        if reloaded_mapt[tile] >> 4 != 3 or actual_clean != expected_sub:
            raise RuntimeError(
                f"live H477 removal tile {tile}: expected house {expected_sub}, "
                f"got type={reloaded_mapt[tile] >> 4} id={actual_clean}"
            )
    return len(initial_h477_substitutes)


def prepare_house_definitions(
    scenario: Scenario, job: core.Job, result: core.Result
) -> Scenario:
    folder = job.out / scenario["name"] / "input"
    grf_dir = folder / "grfs"
    house_definition_fixtures(grf_dir)
    scenario = {**scenario, "house_definition_dir": str(grf_dir)}
    capture_settings = {
        **scenario.get("settings", {}),
        "newgrf": dict.fromkeys(HOUSE_DEFINITION_GRFS, ""),
    }

    def capture_scenario(_role: str) -> Scenario:
        return {
            **scenario,
            "kind": "generate",
            "ticks": 1,
            "short_checkpoint": True,
            "console": [],
            "settings": capture_settings,
        }

    runs = job.capture_pair(capture_scenario, job.binaries, folder)
    saves: dict[str, Path] = {}
    diagnostics: dict[str, list[str]] = {}
    for role, run in runs.items():
        if run["exit"] or not run["snapshots"]:
            raise RuntimeError("house definition file-loaded capture failed: " + role)
        saves[role] = run["snapshots"][-1]
        diagnostics[role] = _check_house_definition_diagnostics(
            run["log"], f"capture/{role}"
        )
    differences = core.compare_pair(saves)
    if differences or diagnostics["reference"] != diagnostics["candidate"]:
        result["differences"].extend(differences)
        raise RuntimeError(
            "house definition loading, diagnostics, placement or RNG differs"
        )
    initial_chunks = read_save(saves["reference"])
    hids, h477_tiles, r477_reject_tiles, r477_allow_tiles = _house_definition_counts(
        initial_chunks
    )
    if h477_tiles == 0 or r477_reject_tiles != 0 or r477_allow_tiles == 0:
        raise RuntimeError(
            f"unexpected initial house-definition tile counts: "
            f"H477={h477_tiles}, R477[0]={r477_reject_tiles}, R477[1]={r477_allow_tiles}"
        )
    substituted = _verify_live_h477_removal(
        scenario, job, result, saves, initial_chunks
    )
    towns = town_growth_rows(initial_chunks)
    if not towns:
        raise RuntimeError("house-definition capture produced no towns")
    patched = folder / "house-definitions-input.sav"
    core.patch(
        saves["reference"],
        patched,
        {
            "CITY": {
                index: {
                    "flags": int(fields["flags"]) | 1,
                    "fund_buildings_months": 3,
                    "road_build_months": 3,
                    "grow_counter": 0,
                    "growth_rate": 20,
                }
                for index, fields in towns.items()
            }
        },
    )
    core.findings(result)["house_definition_capture"] = HouseDefinitionCapture(
        hids=len(hids),
        h477_tiles=h477_tiles,
        missing_h477_substituted=substituted,
        r477_allow_tiles=r477_allow_tiles,
        diagnostics=len(diagnostics["reference"]),
    )
    return {
        **scenario,
        "kind": "save",
        "save": str(patched),
        "ticks": 30 * TICKS_PER_DAY,
        "short_checkpoint": True,
        "console": ["unpause"],
    }


def _check_house_definitions(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode | Literal["capture"],
    role: core.Role,
    result: core.Result,
) -> None:
    if run["exit"] or not run["snapshots"]:
        raise RuntimeError(f"{mode}/{role}: town-house-definitions-reload failed")
    diagnostics = _check_house_definition_diagnostics(run["log"], f"{mode}/{role}")
    _, _, _, before_allow = _house_definition_counts(read_save(Path(scenario["save"])))
    hids, h477_tiles, r477_reject_tiles, r477_allow_tiles = _house_definition_counts(
        read_save(run["snapshots"][-1])
    )
    if h477_tiles == 0:
        raise RuntimeError(f"{mode}/{role}: H477 house tiles vanished after reload")
    if r477_reject_tiles != 0:
        raise RuntimeError(
            f"{mode}/{role}: rejected R477[0] house was built ({r477_reject_tiles} tiles)"
        )
    if r477_allow_tiles <= before_allow:
        raise RuntimeError(
            f"{mode}/{role}: allowed R477[1] house did not grow after reload "
            f"({before_allow} -> {r477_allow_tiles})"
        )
    core.findings(result)[f"{mode}_{role}_house_definitions"] = {
        "hids": len(hids),
        "h477_tiles": h477_tiles,
        "r477_allow_before": before_allow,
        "r477_allow_after": r477_allow_tiles,
        "diagnostics": len(diagnostics),
    }


def house_scenarios(soak: bool) -> list[Scenario]:
    """File-loaded house definitions, Action0 validation diagnostics, HIDS and reload growth."""
    return [
        {
            "name": "town-house-definitions-reload",
            "kind": "generate",
            "seed": 12345 if soak else 1,
            "map_log2": 7,
            "land_generator": 1,
            "house_definitions": True,
            "ticks": 30 * TICKS_PER_DAY,
            "short_checkpoint": True,
            "settings": {
                "difficulty": {"number_towns": 4},
                "game_creation": {"custom_town_number": 1, "landscape": "temperate"},
                "economy": {
                    "town_layout": 2,
                    "allow_town_roads": "true",
                    "town_growth_rate": 4,
                },
            },
        }
    ]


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
        *house_scenarios(soak),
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


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if scenario.get("watched_cargo"):
        return _prepare_watched_cargo(scenario, job, result)
    if scenario.get("house_definitions"):
        return prepare_house_definitions(scenario, job, result)
    if "town_growth" in scenario:
        scenario, core.findings(result)["reload_input"] = prepare_growth(scenario, job)
    if scenario.get("town_seeds"):
        scenario, core.findings(result)["town_name_input"] = prepare_town_names(
            scenario, job
        )
    return scenario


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
    if scenario.get("house_definitions"):
        _check_house_definitions(scenario, run, mode, role, result)
        return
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
    if "house_definition_dir" in scenario:
        for source in sorted(Path(scenario["house_definition_dir"]).glob("*.grf")):
            newgrf_drawing.install_file(run_dir, source.name, source.read_bytes())
    if gui_script := scenario.get("house_definition_gui_script"):
        (run_dir / gui.SCRIPT).write_text(gui_script)
    if "town_seeds" in scenario:
        shutil.copytree(scenario["scenario_ai"], run_dir / "ai/town-names")


def game_args(scenario: Scenario) -> list[str]:
    if "town_seeds" in scenario:
        return ["-d", "script=2"]
    if scenario.get("house_definition_gui_script"):
        return ["-b", "32bpp-optimized", "-d", "driver=1,grf=1"]
    if scenario.get("house_definitions"):
        return ["-d", "grf=1"]
    return []


def game_environment(scenario: Scenario) -> dict[str, str]:
    if not scenario.get("house_definition_gui_script"):
        return {}
    return {
        "SDL_VIDEODRIVER": "dummy",
        "OPENTTD_HARNESS_PRELOAD": scenario["preload"],
        "FONTCONFIG_FILE": scenario["fonts_file"],
    }


PREPARE_ORDER = 1


AI_FOLDER = "town-name-observer"


def uses_ai(scenario: Scenario) -> bool:
    return "town_seeds" in scenario
