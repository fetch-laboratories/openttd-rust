"""Ground/flood scenario witnesses and unreachable scheduler comparisons."""

import struct
from pathlib import Path
from typing import Any, NotRequired

from . import core, objects
from .core import ROOT, branch_witnesses, patch, read_save, rows
from .effects import effect_rows
from .heightmap_files import (
    check_heightmap_inputs,
    drop_ancillary_warnings,
    heightmap_inputs,
)

# name, climate, MAPT, M3LO, M3HI, MAP5, MAP2, base height, N/W/E/S slope,
# observed chunk/value, required branches. Numeric encodings follow *_map.h.
Ground = tuple[str, int, int, int, int, int, int, int, int, str, int, str]
GROUND_CASES: tuple[Ground, ...] = (
    ("grass", 0, 0, 0, 0, 226, 0, 3, 0, "MAP5", 3, ""),
    ("field", 0, 0, 8, 0, 239, 45, 3, 0, "M3LO", 96, "field_cycle field_fence"),
    ("orphan", 0, 0, 7, 0, 239, 65535, 3, 0, "MAP5", 2, "field_orphan"),
    ("snow-start", 1, 0, 0, 0, 3, 0, 10, 0, "M3LO", 16, "snow_start"),
    ("snow-increase", 1, 0, 16, 0, 0, 0, 10, 0, "MAP5", 1, "snow_change"),
    ("snow-decrease", 1, 0, 16, 0, 3, 0, 3, 0, "MAP5", 2, "snow_change"),
    ("snow-clear", 1, 0, 16, 0, 0, 0, 3, 0, "MAP5", 3, "snow_clear"),
    ("desert", 2, 1, 0, 0, 3, 0, 3, 0, "MAP5", 23, "desert"),
    ("desert-exit", 2, 0, 0, 0, 23, 0, 3, 0, "MAP5", 3, "desert"),
    ("rail-grass", 0, 16, 0, 0, 12, 0, 3, 0, "M3HI", 1, "rail_ground"),
    ("rail-fence", 0, 16, 0, 1, 1, 0, 3, 0, "M3HI", 4, "rail_ground"),
    ("rail-half-snow", 1, 16, 0, 0, 12, 0, 10, 8, "M3HI", 14, "rail_ground"),
    ("rail-snow", 1, 16, 0, 0, 12, 0, 11, 8, "M3HI", 12, "rail_ground"),
    ("dry-coast", 0, 96, 0, 0, 16, 0, 0, 7, "MAP5", 3, "dry_coast"),
    ("dry-rail", 0, 16, 0, 13, 4, 0, 0, 7, "M3HI", 10, "dry_rail"),
    ("dry-tree", 0, 64, 0, 0, 3, 240, 0, 7, "MAP2", 48, "dry_tree"),
    ("road-side", 0, 32, 0, 0, 10, 0, 3, 0, "MAPE", 8, "roadside"),
    ("road-start", 0, 32, 0, 0, 10, 0, 3, 0, "MAPE", 48, "road_work_start"),
    ("road-end", 0, 32, 0, 0, 10, 0, 3, 0, "MAPE", 8, "road_work_end"),
    ("road-partial", 0, 32, 0, 0, 10, 0, 0, 0, "MAP5", 2, "road_remove"),
    ("road-remove", 0, 32, 0, 0, 10, 0, 0, 0, "MAPT", 0, "road_remove"),
    ("half-rail", 0, 16, 0, 0, 12, 0, 0, 8, "M3HI", 13, "half_rail"),
    ("bridge-snow", 1, 144, 241, 0, 134, 0, 2, 8, "MAP7", 47, "tunnel_ground"),
    ("bridge", 0, 144, 241, 0, 134, 0, 0, 0, "MAPT", 144, "bridge_end"),
    ("airport", 0, 80, 0, 0, 23, 0, 0, 0, "MAPT", 80, "airport_member"),
    ("victims", 0, 32, 16, 0, 65, 10, 0, 0, "MAPT", 32, "crashed_skip"),
)

REMOTE = {
    "bridge": (4290, ((21, 4292, 8),)),
    "airport": (9556, ((1, 9687, 1),)),
    "victims": (10005, ((17, 10005, 0), (21, 10005, 0))),
}
REQUIRED = {
    "bridge": "bridge_start bridge_end vehicle_crash",
    "airport": "airport_member vehicle_crash",
    "victims": "vehicle_crash crashed_skip",
    "half-rail": "half_rail_remove half_rail",
}
SINGLE_GROUND = ("bridge", "bridge-snow", "airport", "victims")
GROUND_GROUPS: tuple[tuple[str, int], ...] = (
    ("temperate", 0),
    ("arctic", 1),
    ("tropic", 2),
)
# Galois LFSR feedback terms matching tile_loop.rs::FEEDBACKS (12..24 bits).
LFSR_FEEDBACKS = (
    0xD8F,
    0x1296,
    0x2496,
    0x4357,
    0x8679,
    0x1030E,
    0x206CD,
    0x403FE,
    0x807B8,
    0x0010_04B2,
    0x0020_06A8,
    0x0040_04B2,
    0x0080_0B87,
)


class Scenario(core.Scenario):
    ground: NotRequired[Ground]
    ground_group: NotRequired[tuple[Ground, ...]]
    ground_tile: NotRequired[int]
    ground_tiles: NotRequired[dict[str, int]]
    landscape_commands: NotRequired[str]
    generation_probe: NotRequired[bool]
    roads: NotRequired[str]  # roads.Scenario's key, read by check.


def scenarios(soak: bool) -> list[Scenario]:
    del soak
    saves = {"airport": "aircraft-route", "victims": "road-crossing"}
    by_name = {case[0]: case for case in GROUND_CASES}
    grouped: list[Scenario] = []
    for label, climate in GROUND_GROUPS:
        # Place road-start first so it consumes the patched RNG state before other tiles.
        members = sorted(
            (
                case
                for case in GROUND_CASES
                if case[0] not in SINGLE_GROUND and case[1] == climate
            ),
            key=lambda c: 0 if c[0] == "road-start" else 1,
        )
        grouped.append(
            {
                "name": "landscape-" + label,
                "kind": "save",
                "ground_group": tuple(members),
                "save": str(ROOT / "migration/saves/road-flooding.sav"),
                "short_checkpoint": True,
                "ticks": 1,
                "console": ["unpause"],
            }
        )
    singles: list[Scenario] = [
        {
            "name": "landscape-" + name,
            "kind": "save",
            "ground": by_name[name],
            "save": str(
                ROOT / "migration/saves" / (saves.get(name, "road-flooding") + ".sav")
            ),
            "short_checkpoint": True,
            "ticks": 1,
            "console": ["unpause"],
        }
        for name in SINGLE_GROUND
    ]
    return (
        grouped
        + singles
        + [
            {
                "name": "landscape-commands-reload",
                "kind": "save",
                "landscape_commands": "reload",
                "save": str(ROOT / "migration/saves/padhattan-ridge-2000.sav"),
                "ticks": 1,
                "short_checkpoint": True,
            },
            {
                "name": "generate-heightmap-and-cancellation",
                "kind": "generate",
                "seed": 1,
                "map_log2": 6,
                "map_log2_y": 7,
                "land_generator": 1,
                "generation_probe": True,
                "ticks": 1,
                "short_checkpoint": True,
            },
        ]
    )


def _check_landscape_control_lines(
    scenario: Scenario, run: core.Run, role: str
) -> list[str]:
    lines = [line for line in run["log"] if line.startswith("LANDSCAPE ")]
    if len(lines) < 35:
        raise RuntimeError("missing landscape command output")
    costs = {parts[1]: parts for line in lines if len(parts := line.split()) == 7}
    names = "raise lower recursive level-test level-exec terraform-limit level-limit clear-test clear-exec clear-limit clear-cash level-cash object-two-pass partial-clear object-remove editor edge void too-high bridge-build bridge-damage bridge-remove tunnel-build tunnel-damage tunnel-remove occupied-clear occupied-limit final".split()
    if (
        set(names) - {line.split()[1] for line in lines}
        or "LANDSCAPE editor-restored true" not in lines
    ):
        raise RuntimeError("landscape command/restoration evidence missing")
    if any(int(costs[name][5]) <= 0 for name in ("clear-cash", "level-cash")):
        raise RuntimeError("landscape insufficient-cash branch missing")
    branch_witnesses(
        scenario,
        run,
        role,
        "landscape_cmd",
        ("recursive", "two_pass", "indirect", "partial"),
    )
    return lines


def _lfsr_clear_tiles(
    types: bytes | bytearray, width: int, height: int, needed: int
) -> tuple[int, list[int]]:
    bits = (width * height).bit_length() - 1
    feedback = LFSR_FEEDBACKS[bits - 12]
    batch = (width * height) >> 8
    for start in range(1, 500):
        tile = start
        picked: list[tuple[int, int, int]] = []
        for _ in range(batch):
            x, y = tile % width, tile // width
            if (
                3 <= x < width - 4
                and 4 <= y < height - 4
                and all(
                    types[tile + dy * width + dx] >> 4 == 0
                    for dy in range(-3, 3)
                    for dx in range(-2, 3)
                )
                and all(abs(x - px) >= 6 or abs(y - py) >= 6 for _, px, py in picked)
            ):
                picked.append((tile, x, y))
                if len(picked) == needed:
                    return start, [t for t, _, _ in picked]
            tile = (tile >> 1) ^ (feedback if tile & 1 else 0)
    raise RuntimeError(f"could not find {needed} separated LFSR clear tiles")


def _put_tile(
    data: bytearray, chunks: core.Chunks, cid: str, tile: int, value: int
) -> None:
    size = 2 if cid in ("MAP2", "MAP8") else 1
    position = chunks[cid]["span"][0] + 8 + size * tile
    data[position : position + size] = value.to_bytes(size, "big")


def _patch_ground_surroundings(
    data: bytearray, chunks: core.Chunks, case: Ground, tile: int, width: int
) -> None:
    if case[0] in REMOTE:
        edge = 5 if case[0] == "airport" else 2
        for y in range(-3, edge + 4):
            for x in range(-3, edge + 4):
                t = tile + y * width + x
                distance = max(-x, x - edge, -y, y - edge, 0)
                _put_tile(
                    data, chunks, "MAPH", t, min(chunks["MAPH"]["raw"][t], distance)
                )
        return
    if case[0] == "bridge-snow":
        return
    for y in range(-2, 3):
        for x in range(-2, 3):
            t = tile + y * width + x
            for cid in ("MAP2", "M3LO", "M3HI", "MAPE", "MAP7", "MAP8"):
                _put_tile(data, chunks, cid, t, 0)
            _put_tile(data, chunks, "MAPT", t, case[2] & 3)
            _put_tile(data, chunks, "MAPO", t, 0 if t == tile and case[2] == 16 else 16)
            _put_tile(data, chunks, "MAP5", t, 3)
            _put_tile(data, chunks, "MAPH", t, case[7])


def _apply_ground_case(
    data: bytearray,
    chunks: core.Chunks,
    case: Ground,
    tile: int,
    sea: int | None,
) -> None:
    width = struct.unpack(">II", chunks["MAPS"]["elements"][0][1])[0]
    _patch_ground_surroundings(data, chunks, case, tile, width)
    for cid, value in zip(
        ("MAPT", "M3LO", "M3HI", "MAP5", "MAP2"), case[2:7], strict=True
    ):
        _put_tile(data, chunks, cid, tile, value)
    if case[0] == "victims":
        for cid, value in (
            ("MAPT", 16),
            ("MAPO", 1),
            ("MAP2", 0),
            ("M3LO", 0),
            ("M3HI", 0),
            ("MAP5", 1),
            ("MAPE", 0),
        ):
            _put_tile(data, chunks, cid, tile + 1, value)
    for offset, bit in zip((0, 1, width, width + 1), (8, 1, 4, 2), strict=True):
        _put_tile(data, chunks, "MAPH", tile + offset, case[7] + bool(case[8] & bit))
    if case[0].startswith("road-"):
        start = case[0] in ("road-start", "road-side")
        _put_tile(data, chunks, "MAP8", tile, 4032)
        _put_tile(data, chunks, "MAPE", tile, 0 if start else 48)
        _put_tile(data, chunks, "MAP7", tile, 0 if start else 14)
    water = [sea] if sea is not None else []
    if case[0] in ("road-partial", "road-remove"):
        water += [tile - 1] if case[0] == "road-partial" else [tile - 1, tile + 1]
    for t in water:
        for cid, value in (("MAPT", 96), ("MAPO", 17), ("MAP5", 0), ("M3LO", 0)):
            _put_tile(data, chunks, cid, t, value)


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if scenario.get("generation_probe"):
        executables = job.prepared_console(
            "objects", objects.adapter, job.out / scenario["name"] / "input"
        )
        return {
            **scenario,
            "executables": executables,
            "console": ["generation_scenario probe"],
        }

    if "landscape_commands" in scenario:
        folder = job.out / scenario["name"] / "input"
        source, record = core.normalize(Path(scenario["save"]), folder / "normalized")
        core.findings(result)["landscape_input"] = record
        scenario = {**scenario, "save": str(source)}
        executables = job.prepared_console("objects", objects.adapter, folder)
        saves = {
            role: folder / role / "landscape.sav" for role in ("reference", "candidate")
        }

        def control(role: str) -> Scenario:
            return {
                **scenario,
                "console": [f'landscape_scenario control "{saves[role]}"', "unpause"],
            }

        runs = job.capture_pair(control, executables, folder)
        capture_spec: Scenario = {**scenario, "witnesses": job.counts_witnesses()}
        reload_inputs: dict[str, dict[str, Any]] = {}
        control_lines: dict[str, list[str]] = {}
        for role, run in runs.items():
            reload_inputs[role] = {
                "save": str(saves[role]),
                "console": ["landscape_scenario inspect", "unpause"],
            }
            save = saves[role]
            if (
                run["exit"]
                or not save.is_file()
                or not any(line.startswith("LANDSCAPE final ") for line in run["log"])
            ):
                raise RuntimeError("landscape reload setup failed")
            control_lines[role] = _check_landscape_control_lines(
                capture_spec, run, role
            )
        if control_lines["reference"] != control_lines["candidate"]:
            raise RuntimeError("landscape control output differs")
        if core.compare_pair(saves):
            raise RuntimeError("landscape reload setup differs")
        return {
            **scenario,
            "executables": executables,
            "role_inputs": reload_inputs,
        }
    if "ground_group" in scenario:
        cases = scenario["ground_group"]
        folder = job.out / scenario["name"] / "input"
        folder.mkdir(parents=True, exist_ok=True)
        source = Path(scenario["save"])
        chunks = read_save(source)
        width, height = struct.unpack(">II", chunks["MAPS"]["elements"][0][1])
        start, slots = _lfsr_clear_tiles(
            chunks["MAPT"]["raw"], width, height, len(cases)
        )
        fixture = folder / "ground.sav"
        changes: dict[str, dict[int, dict[str, Any]]] = {
            "DATE": {0: {"cur_tileloop_tile": start}},
            "PATS": {
                0: {
                    "game_creation.landscape": cases[0][1],
                    "game_creation.snow_line_height": 10,
                    "economy.mod_road_rebuild": 1,
                }
            },
        }
        ground_tiles: dict[str, int] = {}
        placements: list[tuple[Ground, int, int | None]] = []
        for case, slot in zip(cases, slots, strict=True):
            if case[0] == "half-rail":
                tile, sea = slot - width, slot
            else:
                tile, sea = slot, None
            ground_tiles[case[0]] = tile
            placements.append((case, tile, sea))
            if case[0] == "road-start":
                changes["CITY"] = {0: {"xy": tile, "road_build_months": 1}}
                changes["DATE"][0].update({"random_state[0]": 8, "random_state[1]": 0})
        patch(source, fixture, changes)
        data = bytearray(fixture.read_bytes())
        for case, tile, sea in placements:
            _apply_ground_case(data, chunks, case, tile, sea)
        fixture.write_bytes(data)
        return {**scenario, "save": str(fixture), "ground_tiles": ground_tiles}
    if "ground" not in scenario:
        return scenario
    case = scenario["ground"]
    folder = job.out / scenario["name"] / "input"
    folder.mkdir(parents=True, exist_ok=True)
    source = Path(scenario["save"])
    chunks = read_save(source)
    width = struct.unpack(">II", chunks["MAPS"]["elements"][0][1])[0]
    tile, victims = REMOTE.get(case[0], (4290, ()))
    sea = tile - 1 if victims else None
    fixture = folder / "ground.sav"
    changes = {
        "DATE": {0: {"cur_tileloop_tile": sea if sea is not None else tile}},
        "PATS": {
            0: {
                "game_creation.landscape": case[1],
                "game_creation.snow_line_height": 0 if case[0] == "bridge-snow" else 10,
                "economy.mod_road_rebuild": 1,
            }
        },
    }
    for vehicle, target, z in victims:
        kind = "train" if vehicle == 17 else "aircraft" if vehicle == 1 else "roadveh"
        x = target % width * 16 + (0 if case[0] == "bridge" else 8)
        x += (vehicle == 21 and case[0] == "victims") - 4 * (vehicle == 17)
        values = (target, x, target // width * 16 + 8, z, 10)
        changes.setdefault("VEHS", {})[vehicle] = {
            f"{kind}[0]/common[0]/{key}": value
            for key, value in zip(
                ("tile", "x_pos", "y_pos", "z_pos", "vehstatus"), values, strict=True
            )
        }
        if vehicle != 1:
            leaf = "track" if vehicle == 17 else "state"
            value = 8 if case[0] == "bridge" else 1
            changes["VEHS"][vehicle][f"{kind}[0]/{leaf}"] = value
    if case[0] == "victims":
        for v in (18, 19):
            changes["VEHS"][v] = dict(changes["VEHS"][17])
            changes["VEHS"][v]["train[0]/common[0]/x_pos"] += 8 * (v - 17)
            changes["VEHS"][v]["train[0]/common[0]/tile"] += v == 19
    patch(source, fixture, changes)
    data = bytearray(fixture.read_bytes())
    _apply_ground_case(data, chunks, case, tile, sea)
    fixture.write_bytes(data)
    return {**scenario, "save": str(fixture), "ground_tile": tile}


def _check_ground_group(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    cases = scenario["ground_group"]
    required_branches = sorted(
        {b for case in cases for b in REQUIRED.get(case[0], case[11]).split() if b}
    )
    counts = branch_witnesses(scenario, run, role, "landscape", required_branches)
    chunks = read_save(run["snapshots"][-1])
    endpoints: dict[str, int] = {}
    for case in cases:
        size = 2 if case[9] == "MAP2" else 1
        at = scenario["ground_tiles"][case[0]] * size
        actual = int.from_bytes(chunks[case[9]]["raw"][at : at + size], "big")
        if actual != case[10]:
            raise RuntimeError(f"{case[0]} tile endpoint {actual} != {case[10]}")
        endpoints[case[0]] = actual
    core.findings(result)[f"{mode}_{role}_ground"] = {
        "endpoints": endpoints,
        "branches": counts,
    }


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if scenario.get("generation_probe"):
        # Not the candidate's, whose reader does not look into those chunks.
        if role == "reference":
            run["log"] = drop_ancillary_warnings(run["log"])
        lines = [line for line in run["log"] if line.startswith("GENERATION ")]
        if "GENERATION missing false" not in lines:
            raise RuntimeError("missing heightmap failure evidence")
        if (
            sum(
                line.startswith("GENERATION heightmap ") and line.endswith("true")
                for line in lines
            )
            != 8
        ):
            raise RuntimeError("missing heightmap rotation/aspect/edge cases")
        check_heightmap_inputs(run["log"])
        # The outer missing-file load also reports its decoded error.
        expected_errors = 1 + sum(
            int(given.size is None) + int(not given.loads)
            for given in heightmap_inputs().values()
        )
        if (
            sum(line.startswith("GENERATION error ") for line in lines)
            != expected_errors
        ):
            raise RuntimeError("missing heightmap error messages")
        if any(
            len(line.split()) != 10
            for line in lines
            if line.startswith("GENERATION map ")
        ):
            raise RuntimeError("missing map or simulation/interactive RNG observations")
        if sum(line.startswith("GENERATION map ") for line in lines) != 9 + len(
            heightmap_inputs()
        ):
            raise RuntimeError("missing early/heightmap map and RNG snapshots")
        counts = branch_witnesses(
            scenario,
            run,
            role,
            "generation",
            [
                "heightmap_ccw",
                "heightmap_cw",
                "fix_slopes",
                "load_failure",
            ],
        )
        if counts is not None:
            # One initial world + eight direct loads.
            if counts["fix_slopes"] < 9:
                raise RuntimeError("missing heightmap slope passes")
            core.findings(result).setdefault("generation_witnesses", {})[mode] = counts
        return

    if "landscape_commands" in scenario:
        lines = [line for line in run["log"] if line.startswith("LANDSCAPE ")]
        if len(lines) < 1:
            raise RuntimeError("missing landscape command output")
        branch_witnesses(scenario, run, role, "landscape_cmd", ())
        return
    if scenario.get("roads") == "flooding":
        required = "flood_success flood_fail vehicle_crash wakeup".split()
        core.findings(result)[f"{mode}_{role}_flood"] = branch_witnesses(
            scenario, run, role, "landscape", required
        )
        return
    if "ground_group" in scenario:
        _check_ground_group(scenario, run, mode, role, result)
        return
    if "ground" not in scenario:
        return
    case = scenario["ground"]
    counts = branch_witnesses(
        scenario, run, role, "landscape", REQUIRED.get(case[0], case[11]).split()
    )
    chunks = read_save(run["snapshots"][-1])
    size = 2 if case[9] == "MAP2" else 1
    at = scenario["ground_tile"] * size
    actual = int.from_bytes(chunks[case[9]]["raw"][at : at + size], "big")
    if actual != case[10]:
        raise RuntimeError(f"{case[0]} tile endpoint {actual} != {case[10]}")
    core.findings(result)[f"{mode}_{role}_ground"] = {
        "endpoint": actual,
        "branches": counts,
    }
    if case[0] in REMOTE:
        vehicles = rows(run["snapshots"][-1])
        heads = tuple(v for v, _, _ in REMOTE[case[0]][1])
        for head in heads:
            while head is not None:
                row = vehicles[head]
                prefix = next(
                    k.removesuffix("vehstatus") for k in row if k.endswith("/vehstatus")
                )
                if not row[prefix + "vehstatus"] & 128:
                    raise RuntimeError("flood left a live consist member")
                head = row[prefix + "next"] - 1 if row[prefix + "next"] else None
        effects = effect_rows(run["snapshots"][-1])
        if sum(r["subtype"] == 5 for r in effects.values()) < len(heads):
            raise RuntimeError("flood victim explosions missing")


def write_heightmaps(run_dir: Path) -> None:
    """The two small bitmaps the generation console loads by name."""
    for name, width, height in (("wide", 17, 9), ("tall", 9, 17)):
        pixels = b"".join(
            b"".join(
                bytes([(0, 1, 254, 255)[(x + 2 * y) % 4]]) * 3 for x in range(width)
            )
            + bytes((-width * 3) % 4)
            for y in range(height)
        )
        header = struct.pack("<2sIHHI", b"BM", 54 + len(pixels), 0, 0, 54)
        header += struct.pack(
            "<IiiHHIIiiII", 40, width, height, 1, 24, 0, len(pixels), 0, 0, 0, 0
        )
        (run_dir / f"{name}.bmp").write_bytes(header + pixels)


def install(scenario: Scenario, run_dir: Path) -> None:
    if not scenario.get("generation_probe"):
        return
    write_heightmaps(run_dir)
    names = []
    (run_dir / "heightmap-inputs").mkdir()
    for name, given in heightmap_inputs().items():
        names.append(name)
        if given.data is not None:
            (run_dir / "heightmap-inputs" / name).write_bytes(given.data)
    (run_dir / "heightmap-inputs.txt").write_text("\n".join(names) + "\n")
