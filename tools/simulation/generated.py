"""generated scenario evidence."""

import shutil
from pathlib import Path
from typing import NotRequired

from . import core, objects
from .core import SNAPSHOT_TICKS, TICKS_PER_DAY


class Scenario(core.Scenario):
    generation_owner: NotRequired[str]


class Result(core.Result, total=False):
    generation_witnesses: dict[str, dict[str, int]]


def scenarios(soak: bool) -> list[Scenario]:
    scenarios: list[Scenario] = [
        {
            "name": "regression-regression",
            "kind": "regression",
            "test": "regression",
            "ticks": 30000,
        },
        {
            "name": "regression-stationlist",
            "kind": "regression",
            "test": "stationlist",
            "ticks": 30000,
        },
    ]
    if soak:
        for generator, label in ((1, "tgp"), (0, "original")):
            for size in (6, 7, 8, 9):
                for seed in (1, 12345, 777, 31337, 2024, 99):
                    scenarios.append(
                        {
                            "name": f"generate-{label}-{1 << size}-{seed}",
                            "kind": "generate",
                            "seed": seed,
                            "map_log2": size,
                            "land_generator": generator,
                            "ticks": 6 * 365 * TICKS_PER_DAY + SNAPSHOT_TICKS,
                        }
                    )
    else:
        for generator, label, size, ticks in (
            (1, "tgp", 7, 2 * 365 * TICKS_PER_DAY + SNAPSHOT_TICKS),
            (1, "tgp", 8, 2 * 365 * TICKS_PER_DAY + SNAPSHOT_TICKS),
        ):
            scenarios.append(
                {
                    "name": f"generate-{label}-{1 << size}-1",
                    "kind": "generate",
                    "seed": 1,
                    "map_log2": size,
                    "land_generator": generator,
                    "ticks": ticks,
                }
            )
    # TGP ownership evidence: keep the 3 non-soak cases with unique branch witnesses
    # (1: arctic/lighthouse/transmitter, 2: desert/tropic, 3: widen/toyland).
    generation_cases: list[tuple[int, int, int, int, int, int, int, int, int, int]] = [
        (7, 6, 12345, 1, 4, 4, 1, 2, 15, 30),
        (7, 8, 777, 2, 3, 7, 2, 3, 16, 20),
        (8, 7, 31337, 3, 5, 10, 3, 4, 5, 0),
    ]
    if soak:
        generation_cases += [
            (
                6 + i % 3,
                7 + i % 3,
                seed,
                i % 4,
                i % 6,
                i % 11,
                (i + 1) % 4,
                i % 5,
                border,
                limit,
            )
            for i, (seed, border, limit) in enumerate(
                zip(
                    (0, 99, 2024, 0xFFFFFFFE, 1, 12345, 777, 31337),
                    (2, 4, 8, 0, 15, 16, 3, 10),
                    (0, 15, 30, 40, 32, 64, 128, 255),
                    strict=True,
                )
            )
        ]
        generation_cases += [
            (10, 9, 0xFFFFFFFE, 0, 5, 1, 0, 4, 16, 255),
            (9, 10, 2024, 1, 5, 10, 3, 0, 15, 0),
            (10, 10, 99, 2, 4, 2, 2, 3, 0, 255),
            (9, 9, 1, 3, 5, 6, 1, 2, 16, 15),
            (6, 10, 777, 0, 5, 10, 2, 4, 8, 0),
            (10, 6, 12345, 3, 5, 10, 0, 0, 16, 255),
        ]
    for index, (
        mx,
        my,
        seed,
        climate,
        terrain,
        variety,
        smooth,
        sea,
        border,
        limit,
    ) in enumerate(generation_cases, start=1):
        scenarios.append(
            {
                "name": f"generate-tgp-settings-{index}-{1 << mx}x{1 << my}-{seed}",
                "kind": "generate",
                "seed": seed,
                "map_log2": mx,
                "map_log2_y": my,
                "land_generator": 1,
                "generation_owner": "snapshot",
                "ticks": 2 * SNAPSHOT_TICKS + TICKS_PER_DAY,
                "settings": {
                    "difficulty": {"terrain_type": terrain, "quantity_sea_lakes": sea},
                    "game_creation": {
                        "landscape": ("temperate", "arctic", "tropic", "toyland")[
                            climate
                        ],
                        "snow_coverage": 0,
                        "desert_coverage": 100,
                        "min_river_length": 6,
                        "variety": variety,
                        "tgen_smoothness": smooth,
                        "water_borders": border,
                        "custom_terrain_type": 1
                        if index == 16
                        else (2, 255)[index % 2],
                        "custom_sea_level": (1, 90)[index % 2],
                    },
                    "construction": {
                        "map_height_limit": limit,
                        "freeform_edges": "true" if index % 3 else "false",
                    },
                },
            }
        )
    for climate, seed in ((1, 12345), (2, 777)):
        scenarios.append(
            dict(
                name=f"generate-original-settings-{climate}",
                kind="generate",
                seed=seed,
                map_log2=7,
                map_log2_y=8 if climate == 2 else 6,
                land_generator=0,
                generation_owner="snapshot",
                ticks=2 * SNAPSHOT_TICKS + TICKS_PER_DAY,
                settings={
                    "game_creation": {
                        "landscape": ("temperate", "arctic", "tropic", "toyland")[
                            climate
                        ],
                        "snow_coverage": 100,
                        "desert_coverage": 0,
                        "amount_of_rivers": 0 if climate == 0 else 3,
                        "min_river_length": 6,
                    },
                    "construction": {
                        "freeform_edges": "false" if climate % 2 else "true"
                    },
                    "difficulty": {
                        "terrain_type": climate,
                        "quantity_sea_lakes": climate,
                    },
                },
            )
        )
    scenarios.append(
        dict(
            name="generate-river-search",
            kind="generate",
            seed=2,
            map_log2=8,
            land_generator=1,
            generation_owner="snapshot",
            ticks=2 * SNAPSHOT_TICKS + TICKS_PER_DAY,
            settings={
                "game_creation": {
                    "landscape": "temperate",
                    "amount_of_rivers": 4,
                    "min_river_length": 4,
                    "tgen_smoothness": 1,
                },
                "difficulty": {"terrain_type": 3, "quantity_sea_lakes": 0},
                "construction": {"map_height_limit": 40},
                "pf": {"yapf.max_search_nodes": 500},
            },
        )
    )
    scenarios.append(
        {
            "name": "generate-lifecycle",
            "kind": "generate",
            "seed": 12345,
            "map_log2": 6,
            "land_generator": 1,
            "generation_owner": "lifecycle",
            "ticks": SNAPSHOT_TICKS + TICKS_PER_DAY,
        }
    )
    return scenarios


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("generation_owner"):
        return scenario
    executables = job.prepared_console(
        "objects", objects.adapter, job.out / scenario["name"] / "input"
    )
    return {
        **scenario,
        "executables": executables,
        "console": ["generation_scenario " + scenario["generation_owner"]],
    }


def check(
    scenario: Scenario, run: core.Run, mode: core.Mode, role: core.Role, result: Result
) -> None:
    if not scenario.get("generation_owner"):
        return
    lines = [line for line in run["log"] if line.startswith("GENERATION ")]
    if not any(line.startswith("GENERATION map early ") for line in lines):
        raise RuntimeError("missing early map/RNG snapshot")
    if scenario["generation_owner"] == "lifecycle":
        lifecycle_check(lines)
        dedicated_progress_check(run["log"], mode, role, result)
        core.branch_witnesses(
            scenario,
            run,
            role,
            "generation",
            ["flat", "load_failure", "watering", "snow", "coverage_edge", "rainforest"],
        )
        return
    required = ["initialize", "fix_slopes", "watering"]
    required += ["tgp" if scenario["land_generator"] else "original"]
    climate = scenario["settings"]["game_creation"]["landscape"]
    if climate == "arctic":
        required += ["snow"]
    if climate == "tropic":
        required += ["coverage_edge", "rainforest"]
    if not scenario["land_generator"]:
        required += ["template_ne", "template_se", "template_sw", "template_nw"]
    branches = {
        "generate-original-settings-1": "sea_flatten sea_edge long_attempt short_attempt flow_recurse yapf_open_update",
        "generate-original-settings-2": "wetland sea_cutoff",
        "generate-tgp-settings-2-128x256-777": "desert",
        "generate-tgp-settings-3-256x128-31337": "widen widen_terraform widen_slope",
        "generate-river-search": "lake wetland wetland_trees yapf_found yapf_limit widen",
    }
    required += branches.get(scenario["name"], "").split()
    counts = core.branch_witnesses(scenario, run, role, "generation", required)
    if counts is not None:
        result.setdefault("generation_witnesses", {})[mode] = counts
    if scenario["name"].startswith(
        (
            "generate-tgp-settings-1-",
            "generate-tgp-settings-2-",
            "generate-tgp-settings-3-",
        )
    ):
        object_branches: tuple[str, ...] = ("generate",)
        if scenario["name"].startswith("generate-tgp-settings-1-"):
            object_branches += ("lighthouse", "transmitter")
        core.branch_witnesses(scenario, run, role, "object", object_branches)


def game_args(scenario: Scenario) -> list[str]:
    return ["-d", "yapf=3"] if scenario.get("name") == "generate-river-search" else []


def install(scenario: Scenario, run_dir: Path) -> None:
    if scenario.get("generation_owner") == "lifecycle":
        shutil.copytree(
            core.ROOT / "tools/simulation/generation-game", run_dir / "game"
        )
        from .landscape import write_heightmaps

        write_heightmaps(run_dir)


def heightmap_worlds_check(lines: list[str]) -> None:
    """Check the climate, landscape steps and river steps of the four worlds."""
    worlds = [
        list(map(int, line.split()[2:]))
        for line in lines
        if line.startswith("GENERATION heightmap-world ")
    ]
    if (
        [world[0] for world in worlds] != [0, 1, 2, 3]
        or any(steps != (15 if climate == 2 else 3) for climate, steps, _ in worlds)
        or any(rivers < 5 for _, _, rivers in worlds)
        or lines.count("GENERATION progress set 1 3") != 3
        or lines.count("GENERATION progress set 1 15") != 1
        or sum(line.startswith("GENERATION progress set 2 ") for line in lines) != 4
    ):
        raise RuntimeError(f"heightmap landscape/climate/river steps differ: {worlds}")


def dedicated_progress_check(
    log: list[str],
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    prefix = "Map generation percentage complete: "
    percents = [int(line.split(prefix, 1)[1]) for line in log if prefix in line]
    resets = sum(b < a for a, b in zip(percents, percents[1:], strict=False))
    if len(percents) < 20 or resets < 5:
        raise RuntimeError(
            f"missing dedicated-server generation progress evidence: {percents[:20]}"
        )
    findings = core.findings(result)
    findings[f"{mode}_{role}_dedicated_progress"] = percents
    if (
        role == "candidate"
        and percents != findings[f"{mode}_reference_dedicated_progress"]
    ):
        difference = core.first_difference(
            findings[f"{mode}_reference_dedicated_progress"], percents
        )
        result["problems"].append(
            f"{mode}: dedicated generation progress percentages differ: {difference}"
        )


def lifecycle_check(lines: list[str]) -> None:
    callbacks = [
        line.split()[2:4]
        for line in lines
        if line.startswith("GENERATION callback-result ")
    ]
    if callbacks != [
        [str(kind), str(attempt)] for kind in range(8) for attempt in range(2)
    ]:
        raise RuntimeError("missing native completion registration/dispatch evidence")
    rows = [
        line.split()[2:] for line in lines if line.startswith("GENERATION lifecycle ")
    ]
    if [int(row[0]) for row in rows] != list(range(20)):
        raise RuntimeError("missing complete default world lifecycle evidence")
    for row in rows:
        kind, mode, height, done, cleanup, aborted, company, local = map(int, row[:8])
        generating, storage, exiting, warmup, script, active_mode = row[8:]
        if generating != "false" or (kind != 14 and local != 255) or cleanup < 1:
            raise RuntimeError(
                f"world cleanup or local-company restoration failed: {row}"
            )
        if kind < 6:
            expected_storage = 33 if kind in (1, 2, 3, 5) else 0
            if (aborted, done, company, int(storage), exiting) != (
                1,
                int(kind == 4),
                255,
                expected_storage,
                "true",
            ):
                raise RuntimeError(f"world abort partial effects changed: {row}")
        elif kind != 14:
            if (done, aborted, company, exiting) != (1, 0, 255, "false"):
                raise RuntimeError(f"world completion failed: {row}")
            if kind in (6, 7, 11, 15) and (mode, height, int(warmup)) != (1, 56, 0):
                raise RuntimeError(
                    f"empty editor automatic height/reset changed: {row}"
                )
            if (kind == 8 or kind >= 16) and (mode, height) != (3, 78):
                raise RuntimeError(f"heightmap world or fallback height changed: {row}")
            if kind == 10 and height != 30:
                raise RuntimeError(f"original automatic height changed: {row}")
        if kind == 14 and (active_mode != "0" or company != local):
            raise RuntimeError(
                "nondedicated abortion did not enter the intro company context"
            )
        if (kind in (8, 9, 10, 12, 13) or kind >= 16) and int(warmup) != 1280:
            raise RuntimeError("nonempty generation skipped tile warm-up")
        if kind == 12 and not 0 < int(script) < 2500:
            raise RuntimeError("GameScript did not reach explicit sleep")
        if kind == 13 and int(script) != 2500:
            raise RuntimeError("GameScript did not reach the 2500-iteration cap")
    if rows[14][5] != "1" or rows[14][10] != "false":
        raise RuntimeError(
            "nondedicated abortion did not return through mode switching"
        )
    heightmap_worlds_check(lines)
