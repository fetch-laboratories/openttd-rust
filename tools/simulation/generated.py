"""generated scenario evidence."""

import re
import shutil
import struct
from pathlib import Path
from typing import NotRequired

from . import core, savegame
from .core import SNAPSHOT_TICKS, TICKS_PER_DAY

_PROGRESS_LINE = re.compile(r"Map generation percentage complete: (\d+)$")
_DEDICATED_VERSION = re.compile(
    r"^(dbg: \[net:3\] (?:Starting dedicated server, version |Network revision name: )).+$"
)
_CONSOLE_BANNER = re.compile(
    rb"^(OpenTTD Game Console Revision \d+ - ).+$", re.MULTILINE
)


class Scenario(core.Scenario):
    generation_owner: NotRequired[str]


class Result(core.Result, total=False):
    generation_witnesses: dict[str, dict[str, int]]


HEIGHTMAP_WORLD_STEPS: tuple[tuple[str, tuple[str, ...]], ...] = (
    # 1. Four climates with rivers and automatic map_height_limit (0 -> 63 + 15 = 78).
    # Run while `construction.map_height_limit` is still its default 0 (`GuiZeroIsSpecial`)
    # and set `freeform_edges = false` once in GM_MENU before any world exists.
    *(
        (
            f"climate-{climate_idx}",
            (
                *(
                    ("setting_newgame construction.freeform_edges false",)
                    if climate_idx == 0
                    else ()
                ),
                "setting_newgame game_creation.map_x 6",
                "setting_newgame game_creation.map_y 6",
                f"setting_newgame game_creation.landscape {climate}",
                "setting_newgame game_creation.amount_of_rivers 3",
                "setting_newgame game_creation.min_river_length 4",
                "setting_newgame game_creation.snow_coverage 40",
                "setting_newgame game_creation.desert_coverage 50",
                "setting_newgame game_creation.heightmap_height 63",
                "setting_newgame game_creation.heightmap_rotation 0",
                "setting_newgame difficulty.number_towns 1",
                "setting_newgame difficulty.industry_density 0",
                "setting_newgame game_creation.generation_seed 12345",
                "load_heightmap mountain.bmp",
            ),
        )
        for climate_idx, climate in enumerate(
            ("temperate", "arctic", "tropic", "toyland")
        )
    ),
    # 2. Corrupt heightmap -> LoadHeightmap fails -> FlatEmptyWorld fallback.
    (
        "corrupt-fallback",
        (
            "setting_newgame game_creation.map_x 6",
            "setting_newgame game_creation.map_y 6",
            "setting_newgame game_creation.landscape temperate",
            "setting_newgame game_creation.amount_of_rivers 0",
            "setting_newgame game_creation.heightmap_height 63",
            "setting_newgame difficulty.number_towns 1",
            "setting_newgame difficulty.industry_density 0",
            "load_heightmap corrupt.bmp",
        ),
    ),
    # 3. LG_ORIGINAL with map_height_limit = 0 -> automatic map_height_limit = 30.
    (
        "orig-auto-height",
        (
            "setting_newgame game_creation.map_x 6",
            "setting_newgame game_creation.map_y 6",
            "setting_newgame game_creation.landscape temperate",
            "setting_newgame game_creation.land_generator 0",
            "setting_newgame game_creation.amount_of_rivers 0",
            "setting_newgame difficulty.number_towns 1",
            "setting_newgame difficulty.industry_density 0",
            "newgame 12345",
        ),
    ),
    # 4. Non-square 64x128 rotation/aspect matrix with freeform_edges=false.
    *(
        (
            f"rot-{aspect}-{rot}-0",
            (
                "setting_newgame game_creation.map_x 6",
                "setting_newgame game_creation.map_y 7",
                "setting_newgame game_creation.landscape temperate",
                "setting_newgame game_creation.amount_of_rivers 0",
                "setting_newgame game_creation.heightmap_height 31",
                f"setting_newgame game_creation.heightmap_rotation {rot}",
                "setting_newgame difficulty.number_towns 1",
                "setting_newgame difficulty.industry_density 0",
                "setting_newgame game_creation.generation_seed 12345",
                f"load_heightmap {aspect}.bmp",
            ),
        )
        for aspect in ("wide", "tall")
        for rot in (0, 1)
    ),
    # 5. Non-square 64x128 rotation/aspect matrix with freeform_edges=true.
    # OpenTTD's `UpdateFreeformEdges` post_cb inspects `_settings_game.construction.freeform_edges`,
    # so update both the live setting and `_settings_newgame` once when flipping false -> true.
    *(
        (
            f"rot-{aspect}-{rot}-1",
            (
                *(
                    (
                        "setting construction.freeform_edges true",
                        "setting_newgame construction.freeform_edges true",
                    )
                    if aspect == "wide" and rot == 0
                    else ()
                ),
                "setting_newgame game_creation.map_x 6",
                "setting_newgame game_creation.map_y 7",
                "setting_newgame game_creation.landscape temperate",
                "setting_newgame game_creation.amount_of_rivers 0",
                "setting_newgame game_creation.heightmap_height 31",
                f"setting_newgame game_creation.heightmap_rotation {rot}",
                "setting_newgame difficulty.number_towns 1",
                "setting_newgame difficulty.industry_density 0",
                "setting_newgame game_creation.generation_seed 12345",
                f"load_heightmap {aspect}.bmp",
            ),
        )
        for aspect in ("wide", "tall")
        for rot in (0, 1)
    ),
)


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
            "name": "generate-heightmap-worlds",
            "kind": "title",
            "generation_owner": "heightmaps",
            "ticks": 1,
            "short_checkpoint": True,
            "video": "-vdedicated",
            "stdin": _heightmap_worlds_stdin(),
            "settings": {
                "network": {"server_port": 0, "server_admin_port": 0},
                "difficulty": {"number_towns": 1, "industry_density": 0},
                "game_creation": {
                    "map_x": 6,
                    "map_y": 6,
                    "amount_of_rivers": 0,
                    "generation_seed": 12345,
                },
                "construction": {
                    "freeform_edges": "false",
                    "map_height_limit": 0,
                },
            },
        }
    )
    for owner, script_name in (
        ("gamescript-cap", "GenerationCap"),
        ("gamescript-sleep", "GenerationSleep"),
    ):
        scenarios.append(
            {
                "name": f"generate-{owner}",
                "kind": "generate",
                "seed": 12345,
                "map_log2": 6,
                "land_generator": 1,
                "generation_owner": owner,
                "ticks": 1,
                "short_checkpoint": True,
                "settings": {
                    "difficulty": {"number_towns": 1, "industry_density": 0},
                    "game_scripts": {script_name: ""},
                },
            }
        )
    return scenarios


def _decode_gsdt_int(save: Path, key: bytes) -> int:
    """Decode one integer entry `{ key = value }` from `GSDT`'s Squirrel save stream."""
    chunks = savegame.read_save(save)
    elements = chunks["GSDT"]["elements"]
    if not elements:
        raise RuntimeError(f"{save.name}: GSDT chunk is empty")
    raw = elements[0][1]
    marker = b"\x03\x01" + bytes([len(key) + 1]) + key + b"\x00\x00"
    pos = raw.find(marker)
    if pos < 0 or pos + len(marker) + 8 > len(raw):
        raise RuntimeError(
            f"{save.name}: GSDT missing saved Squirrel table key {key!r}"
        )
    return struct.unpack(">q", raw[pos + len(marker) : pos + len(marker) + 8])[0]


def _check_heightmap_climate_step(name: str, chunks: savegame.Chunks) -> None:
    pats = savegame.rows(chunks, "PATS")[0]
    if pats["construction.map_height_limit"] != 78:
        raise RuntimeError(
            f"{name}: expected auto map_height_limit=78, got {pats['construction.map_height_limit']}"
        )
    mapt, mapo = chunks["MAPT"]["raw"], chunks["MAPO"]["raw"]
    rivers = sum(
        1
        for t, o in zip(mapt, mapo, strict=True)
        if (t >> 4) == 6 and ((o >> 5) & 3) == 2
    )
    if rivers == 0:
        raise RuntimeError(f"{name}: expected river tiles in climate")
    if name == "climate-1":
        snow = sum(
            1
            for t, m3 in zip(mapt, chunks["M3LO"]["raw"], strict=True)
            if (t >> 4) == 0 and (m3 & 0x10) != 0
        )
        if snow == 0:
            raise RuntimeError("climate-1: expected snow tiles in arctic")
    elif name == "climate-2":
        desert = sum(1 for t in mapt if (t & 3) == 1)
        rainforest = sum(1 for t in mapt if (t & 3) == 2)
        if desert == 0 or rainforest == 0:
            raise RuntimeError(
                f"climate-2: expected desert and rainforest, got {desert}/{rainforest}"
            )


def _check_heightmap_rot_step(name: str, chunks: savegame.Chunks) -> bytes:
    maps = savegame.rows(chunks, "MAPS")[0]
    maph = bytes(chunks["MAPH"]["raw"])
    if (maps["dim_x"], maps["dim_y"]) != (64, 128):
        raise RuntimeError(f"{name}: expected 64x128, got {maps}")
    if len(set(maph)) < 2:
        raise RuntimeError(f"{name}: heightmap produced flat heights")
    return maph


def _check_heightmap_reference_steps(save_dir: Path, step_names: list[str]) -> None:
    rot_heights: dict[str, bytes] = {}
    for name in step_names:
        chunks = savegame.read_save(save_dir / f"{name}.sav")
        if name.startswith("rot-"):
            rot_heights[name] = _check_heightmap_rot_step(name, chunks)
        elif name.startswith("climate-"):
            _check_heightmap_climate_step(name, chunks)
        elif name == "corrupt-fallback":
            maph = chunks["MAPH"]["raw"]
            if len(set(maph)) > 2:
                raise RuntimeError(
                    f"corrupt-fallback: expected flat fallback world, got {len(set(maph))} heights"
                )
        elif name == "orig-auto-height":
            limit = savegame.rows(chunks, "PATS")[0]["construction.map_height_limit"]
            if limit != 30:
                raise RuntimeError(
                    f"orig-auto-height: expected auto map_height_limit=30, got {limit}"
                )
    for aspect in ("wide", "tall"):
        if rot_heights[f"rot-{aspect}-0-0"] == rot_heights[f"rot-{aspect}-1-0"]:
            raise RuntimeError(f"64x128 {aspect} CCW and CW heightmaps did not differ")


def _progress_runs(lines: list[str]) -> list[list[int]]:
    """Split dedicated `-d net=3` generation percentages into one list per world."""
    runs: list[list[int]] = []
    for line in lines:
        if m := _PROGRESS_LINE.search(line):
            pct = int(m.group(1))
            if not runs or pct <= runs[-1][-1]:
                runs.append([pct])
            else:
                runs[-1].append(pct)
    return runs


def _check_heightmap_progress(
    runs: list[list[int]], step_names: list[str]
) -> list[str]:
    expected_runs = 1 + len(step_names)
    if len(runs) != expected_runs:
        return [
            f"expected {expected_runs} dedicated progress runs (boot + {len(step_names)} steps), got {len(runs)}"
        ]
    problems: list[str] = []
    by_step = dict(zip(step_names, runs[1:], strict=True))
    # GWP_LANDSCAPE (5%..14%): temperate/arctic/toyland have total=3 -> 5, 11 (all 3 increments);
    # tropic has total=15 -> 5, 10; GWP_RIVER (14%..17%) emits 15; corrupt fallback skips both -> 5, 60.
    for name, expected_prefix in (
        ("climate-0", [5, 11, 15]),
        ("climate-1", [5, 11, 15]),
        ("climate-2", [5, 10, 15]),
        ("climate-3", [5, 11, 15]),
        ("corrupt-fallback", [5, 60]),
    ):
        got = by_step[name][: len(expected_prefix)]
        if got != expected_prefix:
            problems.append(
                f"{name}: dedicated progress prefix {got} != expected {expected_prefix} (full={by_step[name]})"
            )
    return problems


def _check_heightmap_worlds(
    scenario: Scenario, run: core.Run, mode: core.Mode, role: core.Role, result: Result
) -> None:
    save_dir = run["dir"] / "save"
    step_names = [name for name, _ in HEIGHTMAP_WORLD_STEPS]
    missing = [name for name in step_names if not (save_dir / f"{name}.sav").is_file()]
    if missing:
        raise RuntimeError(f"{mode}/{role}: missing heightmap step saves: {missing}")

    progress = _progress_runs(run["log"])
    run["log"] = [
        _DEDICATED_VERSION.sub(r"\1<version>", line)
        for line in run["log"]
        if not line.startswith("dbg: [net:3] Network revision name: ")
    ]
    run["stdout"] = _CONSOLE_BANNER.sub(rb"\1<version>", run["stdout"])
    if role == "reference":
        _check_heightmap_reference_steps(save_dir, step_names)
        for problem in _check_heightmap_progress(progress, step_names):
            raise RuntimeError(f"{mode}/reference: {problem}")
    else:
        ref_dir = run["dir"].parent / "reference"
        ref_save_dir = ref_dir / "save"
        ref_progress = _progress_runs(core.log_lines(ref_dir))
        if progress != ref_progress:
            result["problems"].append(
                f"{mode}/progress differs: ref={ref_progress} cand={progress}"
            )
        for name in step_names:
            diff = core.compare_pair(
                {
                    "reference": ref_save_dir / f"{name}.sav",
                    "candidate": save_dir / f"{name}.sav",
                }
            )
            if diff:
                result["problems"].append(f"{mode}/{name}.sav differs: {diff}")

    counts = core.branch_witnesses(
        scenario,
        run,
        role,
        "generation",
        [
            "flat",
            "load_failure",
            "heightmap_ccw",
            "heightmap_cw",
            "fix_slopes",
            "watering",
            "snow",
            "coverage_edge",
            "rainforest",
        ],
    )
    if counts is not None:
        result.setdefault("generation_witnesses", {})[mode] = counts


def _check_gamescript_owner(
    owner: str, run: core.Run, mode: core.Mode, role: core.Role, result: Result
) -> None:
    if owner == "gamescript-cap":
        iters = _decode_gsdt_int(run["snapshots"][-1], b"iters")
        if iters <= 0:
            raise RuntimeError(f"{mode}/{role}: GenerationCap iters={iters} <= 0")
        core.findings(result)[f"{mode}_{role}_gs_cap_iters"] = iters
    else:
        wakes = _decode_gsdt_int(run["snapshots"][-1], b"wakes")
        if not 0 < wakes < 10:
            raise RuntimeError(
                f"{mode}/{role}: GenerationSleep wakes={wakes} outside (0, 10)"
            )
        core.findings(result)[f"{mode}_{role}_gs_sleep_wakes"] = wakes


def check(
    scenario: Scenario, run: core.Run, mode: core.Mode, role: core.Role, result: Result
) -> None:
    owner = scenario.get("generation_owner")
    if not owner:
        return
    if owner == "heightmaps":
        _check_heightmap_worlds(scenario, run, mode, role, result)
        return
    if owner in ("gamescript-cap", "gamescript-sleep"):
        _check_gamescript_owner(owner, run, mode, role, result)
        return

    required = ["initialize", "fix_slopes", "watering"]
    required += ["tgp" if scenario["land_generator"] else "original"]
    climate = scenario["settings"]["game_creation"]["landscape"]
    required += {"arctic": ["snow"], "tropic": ["coverage_edge", "rainforest"]}.get(
        climate, []
    )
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
    if scenario.get("name") == "generate-river-search":
        return ["-d", "yapf=3"]
    if scenario.get("generation_owner") == "heightmaps":
        return ["-D", "127.0.0.1", "-G", "12345", "-d", "net=3"]
    return []


def _heightmap_worlds_stdin() -> bytes:
    lines: list[str] = []
    for name, commands in HEIGHTMAP_WORLD_STEPS:
        lines.extend(commands)
        lines.append(f"save {name}")
    lines.append("quit")
    return ("\n".join(lines) + "\n").encode()


def _mountain_height_pixel(x: int, y: int, w: int, h: int) -> int:
    if x < 4 or x >= w - 6 or y < 4 or y >= h - 4:
        return 0
    if x < 20:
        return 8  # Flat lowland plain (height ~2) for tropic desert.
    if x < 36:
        # Horseshoe ridge (height ~10) enclosing flat spring bowls (height ~8).
        if y in (12, 13, 24, 25, 36, 37, 48, 49) and 24 <= x <= 35:
            return 32
        return 40
    return max(0, 32 - ((x - 36) * 32) // 22)


def _install_heightmap_worlds(run_dir: Path) -> None:
    from .landscape import write_heightmaps

    hm_dir = run_dir / "scenario/heightmap"
    hm_dir.mkdir(parents=True, exist_ok=True)
    write_heightmaps(hm_dir)
    w, h = 64, 64
    pixels = b"".join(
        bytes(v for x in range(w) for v in (_mountain_height_pixel(x, y, w, h),) * 3)
        for y in range(h)
    )
    header = struct.pack("<2sIHHI", b"BM", 54 + len(pixels), 0, 0, 54)
    header += struct.pack("<IiiHHIIiiII", 40, w, h, 1, 24, 0, len(pixels), 0, 0, 0, 0)
    (hm_dir / "mountain.bmp").write_bytes(header + pixels)
    (hm_dir / "corrupt.bmp").write_bytes(b"BM" + b"\0" * 18)


def install(scenario: Scenario, run_dir: Path) -> None:
    owner = scenario.get("generation_owner")
    if owner in ("gamescript-cap", "gamescript-sleep"):
        shutil.copytree(
            core.ROOT / "tools/simulation/generation-game", run_dir / "game"
        )
    elif owner == "heightmaps":
        _install_heightmap_worlds(run_dir)
