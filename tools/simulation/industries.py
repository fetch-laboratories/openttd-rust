"""Industry production, history, funding, resolver and definition evidence."""

import struct
from collections.abc import Iterable
from pathlib import Path
from typing import Any, NotRequired

from . import core
from .console_adapter import console_adapter
from .core import (
    ROOT,
    SNAPSHOT_TICKS,
    TICKS_PER_DAY,
    branch_witnesses,
    read_save,
)

AI_FOLDER = "industry-scenario-ai"


class Scenario(core.Scenario):
    industry: NotRequired[str]
    industry_soak: NotRequired[bool]
    industry_definition_dir: NotRequired[str]


def lumber_harvested(industries: Iterable[core.Row]) -> bool:
    """Whether a tropic lumber mill records production, all of it from cut trees."""
    return any(
        row["type"] == 25
        and row.get("produced[0]/rate") == 0
        and any(
            value > 0
            for key, value in row.items()
            if key.startswith("produced[0]/history[") and key.endswith("/production")
        )
        for row in industries
    )


def uses_ai(scenario: Scenario) -> bool:
    return scenario.get("industry") in ("lumber", "water-check")


def install(scenario: Scenario, run_dir: Path) -> None:
    if source := scenario.get("industry_definition_dir"):
        for personal in (
            run_dir / ".openttd",
            run_dir / ".openttd-rust",
            run_dir / "xdg-data/openttd",
            run_dir / "xdg-data/openttd-rust",
        ):
            target = personal / "newgrf/industry-definitions"
            target.mkdir(parents=True, exist_ok=True)
            for path in Path(source).glob("*.grf"):
                (target / path.name).write_bytes(path.read_bytes())
    if uses_ai(scenario):
        core.install_ai(
            scenario,
            run_dir,
            "industry-scenarios",
            f'INDUSTRY_MODE <- "{scenario["industry"]}";\n',
        )


def game_args(scenario: Scenario) -> list[str]:
    return ["-d", "script=2"] if uses_ai(scenario) else []


def scenarios(soak: bool) -> list[Scenario]:
    return [
        {
            "name": "industry-lumber",
            "kind": "generate",
            "seed": 777,
            "map_log2": 8,
            "land_generator": 1,
            "industry": "lumber",
            "industry_soak": soak,
            # Three months of harvest; only a soak lasts into the yearly history.
            "ticks": 6 * 365 * TICKS_PER_DAY if soak else 3 * SNAPSHOT_TICKS,
            "console": ["setting difficulty.disasters 0"],
            "settings": {
                "game_creation": {"landscape": "tropic"},
                "difficulty": {"industry_density": 4, "max_loan": 1000000},
            },
        },
        {
            "name": "industry-water-check-depot",
            "kind": "generate",
            "seed": 12345,
            "map_log2": 7,
            "land_generator": 1,
            "industry": "water-check",
            "ticks": 6 * SNAPSHOT_TICKS,
            "settings": {
                "game_creation": {"starting_year": 1980},
                "difficulty": {
                    "industry_density": 0,
                    "max_loan": 20000000,
                    "terrain_type": 0,
                    "quantity_sea_lakes": 3,
                },
                "construction": {"raw_industry_construction": 1},
            },
            "console": [
                "setting difficulty.disasters 0",
                "start_ai MigrationIndustries",
            ],
        },
        {
            "name": "industry-resolver",
            "kind": "save",
            "industry": "resolver",
            "ticks": 1,
            "short_checkpoint": True,
            "save": str(ROOT / "migration/saves/padhattan-ridge-2000.sav"),
        },
        {
            "name": "industry-definitions-reload",
            "kind": "save",
            "save": str(ROOT / "migration/saves/grok-159-001.sav"),
            "industry": "definitions-reload",
            "ticks": (8 if soak else 4) * SNAPSHOT_TICKS,
            "settings": {
                "construction": {"raw_industry_construction": 1},
                "economy": {"multiple_industry_per_town": True},
            },
        },
    ]


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(
        build,
        folder,
        env,
        ROOT / "tools/simulation/industries-console.cpp",
        "industries",
        native_test_support=True,
    )


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    mode = scenario.get("industry")
    if mode == "definitions-reload":
        return prepare_definitions(scenario, job, result)
    if mode == "resolver":
        folder = job.out / scenario["name"] / "input"
        source, _ = core.normalize(Path(scenario["save"]), folder / "normalized")
        executables = job.prepared_console("industries", adapter, folder)
        return {
            **scenario,
            "save": str(source),
            "executables": executables,
            "console": ["industries_scenario", "unpause"],
        }
    if mode == "lumber":
        setup: Scenario = {
            **scenario,
            # Long enough to build the mill, too short for it to harvest.
            "ticks": 500,
            "console": [*scenario["console"], "start_ai MigrationIndustries"],
        }
        run = job.reference(setup, job.out / scenario["name"] / "input" / "reference")
        if run["exit"] or not any(
            "INDUSTRY-LUMBER ready true" in line for line in run["log"]
        ):
            raise RuntimeError("reference setup AI did not build the lumber mill")
        source = run["snapshots"][-1]
        if lumber_harvested(core.rows(read_save(source), "INDY").values()):
            raise RuntimeError("the lumber input save already holds a harvest")
        target = job.out / scenario["name"] / "input" / "lumber.sav"
        core.findings(result)["industry_input"] = core.patch(source, target, {})
        return {**scenario, "kind": "save", "save": str(target)}
    return scenario


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    kind = scenario.get("industry")
    if kind == "definitions-reload":
        check_definitions(scenario, run, mode, role, result)
        return
    if kind == "resolver":
        branch_witnesses(
            scenario,
            run,
            role,
            "industry_resolver",
            (
                "variable",
                "tile_variable",
                "count",
                "filtered_count",
                "location",
                "root",
                "tile_root",
                "town",
                "refusal",
                "probability",
            ),
        )
        for marker in (
            "var67 0",
            "var68 0",
            "parent-towns true",
            "refusal true",
            "location 0 2271560481",
            "checkpoint true",
            "unavailable-fallback true",
            "count-wrap true",
            "tile-identities true",
            "callbacks true",
            "randomized true",
            "complete true",
        ):
            if not any("INDUSTRY-RESOLVER " + marker in line for line in run["log"]):
                raise RuntimeError(
                    f"{mode}/{role}: missing industry resolver evidence: {marker}"
                )
        return
    if kind == "water-check":
        for branch in ("plain", "depot", "fund"):
            marker = f"INDUSTRY-WATER {branch} ready true"
            if not any(marker in line for line in run["log"]):
                result["problems"].append(
                    f"{mode}/{role}: water-check {branch} branch missing"
                )
        if not run["snapshots"] or not any(
            row["type"] == 5 and row["founder"] < 15
            for row in core.rows(read_save(run["snapshots"][-1]), "INDY").values()
        ):
            result["problems"].append(f"{mode}/{role}: no player-funded oil rig")
        return
    if kind is None or not run["snapshots"]:
        return
    saved = [read_save(path) for path in run["snapshots"]]
    rows = [core.rows(chunks, "INDY") for chunks in saved]
    facts: dict[str, Any] = {
        "industries": len(rows[-1]),
        "produced_history": max(
            (
                value
                for sample in rows
                for row in sample.values()
                for key, value in row.items()
                if key.endswith("/production")
            ),
            default=0,
        ),
        "transported_history": max(
            (
                value
                for sample in rows
                for row in sample.values()
                for key, value in row.items()
                if key.endswith("/transported")
            ),
            default=0,
        ),
        "accepted_history": max(
            (
                value
                for sample in rows
                for row in sample.values()
                for key, value in row.items()
                if key.startswith("accepted[") and key.endswith("/accepted")
            ),
            default=0,
        ),
        "valid_history": max(
            (row["valid_history"] for sample in rows for row in sample.values()),
            default=0,
        ),
    }
    facts["year_history"] = bool(facts["valid_history"] & (1 << 42))
    facts["lumber_harvest"] = any(lumber_harvested(sample.values()) for sample in rows)
    if not facts["lumber_harvest"]:
        result["problems"].append(f"{mode}/{role}: no actual lumber harvest")
    core.findings(result)[f"{mode}_{role}_industry"] = facts
    if facts["produced_history"] == 0:
        result["problems"].append(f"{mode}/{role}: no industry production history")
    if scenario["industry_soak"] and not facts["year_history"]:
        result["problems"].append(f"{mode}/{role}: no yearly industry history")


def definition_grfs(folder: Path) -> None:
    """Write real GRF containers with independent property and layout expectations."""
    folder.mkdir(parents=True, exist_ok=True)

    def action(
        feature: int, first: int, properties: list[tuple[int, bytes]], count: int = 1
    ) -> bytes:
        return bytes((0, feature, len(properties), count, first)) + b"".join(
            bytes((prop,)) + data for prop, data in properties
        )

    def byte(value: int) -> bytes:
        return bytes((value,))

    def word(value: int) -> bytes:
        return struct.pack("<H", value)

    def dword(value: int) -> bytes:
        return struct.pack("<I", value)

    def layout(*tables: bytes) -> bytes:
        data = b"".join(tables)
        # A short declared size is warning-only; the table terminators control parsing.
        return byte(len(tables)) + dword(0) + data

    custom = bytes((0, 0, 0xFE)) + word(0) + bytes((0, 0x80))
    duplicate = bytes((0, 0, 0, 0, 0, 1, 0, 0x80))
    imported = bytes((0xFE, 0, 0))
    water = bytes((0xFF, 1, 0xFF, 0, 0, 0, 0, 0x80))
    for name, identifier, properties in (
        (
            "main",
            b"I475",
            [
                action(8, 0, [(0x18, b"owner475/main\0")]),
                # Eighty-two early reservations cross the 0xFF water-marker hole.
                action(9, 0, [(8, bytes(82))], count=82),
                action(
                    9,
                    0,
                    [
                        (8, byte(5)),
                        (9, byte(250)),
                        (9, byte(0)),
                        (0x0F, bytes((3, 0))),
                        (0x10, byte(4)),
                        (0x11, byte(0)),
                        (0x12, byte(2)),
                        (0x13, bytes((2, 1, 8, 0, 0xFC))),
                        (0x14, word(3) + word(0) + word(0) + word(99)),
                    ],
                ),
                action(
                    10,
                    17,
                    [
                        (8, byte(0)),
                        (8, byte(3)),
                        (9, byte(250)),
                        (9, byte(0)),
                        (0x0A, layout(custom, duplicate, imported)),
                        (0x0F, byte(1)),
                        (0x14, byte(0)),
                        (0x16, bytes((255, 255, 255))),
                        (0x19, byte(77)),
                        (0x1A, dword(0)),
                        (0x20, dword(0xFEDCBA98)),
                        (0x21, byte(0)),
                        (0x22, byte(0)),
                        (0x23, dword(12345)),
                        (0x24, word(0)),
                        (0x25, bytes((1, 1))),
                        (0x26, byte(0)),
                        (0x27, bytes((1, 80))),
                        (
                            0x28,
                            bytes((2, 2))
                            + word(256)
                            + word(512)
                            + word(768)
                            + word(1024),
                        ),
                    ],
                ),
                action(10, 17, [(0x29, word(1) + word(0))]),
                action(9, 90, [(0x0F, bytes((3, 0)))]),
                action(10, 90, [(0x0A, byte(0)), (0x29, word(0)), (0x0F, byte(12))]),
                action(
                    10,
                    18,
                    [(8, byte(3)), (0x0A, layout(water)), (0x15, bytes((2, 3, 4)))],
                ),
            ],
        ),
        (
            "conflict",
            b"C475",
            [
                action(9, 0, [(8, byte(1)), (9, byte(0))]),
                action(10, 17, [(8, byte(0)), (9, byte(0))]),
            ],
        ),
        # The first animation byte is published even though the second read fails.
        ("partial", b"P475", [action(9, 0, [(8, byte(2)), (0x0F, byte(7))])]),
        # Scalar industry mutation likewise survives the later truncated dword.
        (
            "broken",
            b"B475",
            [action(10, 19, [(8, byte(3)), (0x0F, byte(93)), (0x20, word(1))])],
        ),
        (
            "badges",
            b"Q475",
            [
                action(
                    8, 0, [(0x18, b"owner475/partial1\0owner475/partial2\0")], count=2
                ),
                action(
                    9,
                    0,
                    [
                        (8, byte(2)),
                        (0x14, word(1) + word(1)),
                        (0x14, word(2) + word(0)),
                    ],
                ),
            ],
        ),
        (
            "invalid",
            b"X475",
            [action(10, 20, [(8, byte(3)), (0x0A, layout(bytes((0xFE, 255, 0))))])],
        ),
    ):
        actions = [
            b"\x08\x07" + identifier + b"Industry definitions\0Ownership fixture\0",
            *properties,
        ]
        payload = word(4) + b"\xff" + dword(len(actions))
        payload += b"".join(word(len(data)) + b"\xff" + data for data in actions)
        (folder / (name + ".grf")).write_bytes(payload + word(0))


def prepare_definitions(
    scenario: Scenario, job: core.Job, result: core.Result
) -> Scenario:
    folder = job.out / scenario["name"] / "input"
    source, _ = core.normalize(Path(scenario["save"]), folder / "normalized")
    definition_grfs(folder / "grfs")
    executables = job.prepared_console("industries", adapter, folder)
    scenario = {
        **scenario,
        "executables": executables,
        "save": str(source),
        "industry_definition_dir": str(folder / "grfs"),
    }
    saves = {role: folder / role / "definitions.sav" for role in executables}

    def capture(role: str) -> Scenario:
        return {
            **scenario,
            "console": [
                f'industry_definitions run "{folder / "grfs"}" "{saves[role]}"',
                "unpause",
            ],
            "ticks": 1,
            "short_checkpoint": True,
        }

    captures = job.capture_pair(capture, executables, folder)
    for role, run in captures.items():
        if (
            run["exit"]
            or not saves[role].is_file()
            or "INDUSTRY-DEFINITIONS complete true" not in run["log"]
        ):
            raise RuntimeError("industry capture failed: " + role)
    differences = core.compare_pair(saves)
    if differences or captures["reference"]["log"] != captures["candidate"]["log"]:
        result["differences"].extend(differences)
        raise RuntimeError("industry captures differ")
    return {
        **scenario,
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
        "console": [
            "industry_definitions inspect",
            "setting difficulty.industry_density 0",
            "unpause",
        ],
    }


def check_definitions(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if run["exit"]:
        return
    marker = "INDUSTRY-DEFINITIONS complete true"
    if marker not in run["log"]:
        raise RuntimeError(f"{mode}/{role}: missing real-GRF industry definitions")
    saves = [read_save(path) for path in run["snapshots"]]
    if not saves:
        raise RuntimeError("industry definition scenario produced no saves")
    identity = int.from_bytes(b"I475", "little")
    for saved in saves:
        industries = core.rows(saved, "INDY")
        mapping = core.rows(saved, "IIDS")
        tiles = core.rows(saved, "TIDS")
        if not any(
            row["grfid"] == identity and row["entity_id"] == 18
            for row in mapping.values()
        ):
            raise RuntimeError("industry mapping identity was not retained")
        custom = [row for row in tiles.values() if row["grfid"] == identity]
        if len(custom) != 82 or 255 in tiles or tiles[256]["entity_id"] != 80:
            raise RuntimeError("early tile reservations or 0xFF exclusion changed")
        coal = [row for row in industries.values() if row["type"] == 0]
        if len(coal) < 2:
            raise RuntimeError("industry funding did not create a second coal mine")
    final = core.rows(saves[-1], "INDY")
    funded = [
        row
        for row in final.values()
        if row["type"] == 0 and row["location.w"] == 1 and row["location.h"] == 1
    ]
    if len(funded) != 1:
        raise RuntimeError("funded custom layout identity was not retained")
    for field in ("production", "transported"):
        if not any(
            value > 0
            for key, value in funded[0].items()
            if key.startswith("produced[0]/history[") and key.endswith("/" + field)
        ):
            raise RuntimeError("funded custom industry has no cargo " + field)
