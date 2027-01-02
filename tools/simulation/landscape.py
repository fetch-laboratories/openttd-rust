"""Ground tile and oil-rig animation lifecycle scenario witnesses."""

import struct
from pathlib import Path
from typing import Any, NotRequired

from . import core, savegame
from .core import ROOT, branch_witnesses, patch, read_save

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
    ("half-rail", 0, 16, 0, 0, 12, 0, 0, 8, "M3HI", 13, "half_rail_remove half_rail"),
)

GROUND_GROUPS: tuple[tuple[str, int], ...] = (
    ("temperate", 0),
    ("arctic", 1),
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

# AnimatedTileState encodings (animated_tile_map.rs:20-26).
ANIM_DELETED, ANIM_ANIMATED = 1, 3
# Oil-rig conversion fixture in road-flooding.sav (256x256): two flat sea tiles (4, 4) & (4, 5)
# and two existing object tiles (95, 13) & (17, 39) acting as animated queue survivors.
OILRIG_TOP = 4 * 256 + 4
OILRIG_BOTTOM = 5 * 256 + 4
OILRIG_SURVIVORS = (13 * 256 + 95, 39 * 256 + 17)
GFX_OILRIG_1 = 24


class Scenario(core.Scenario):
    ground_group: NotRequired[tuple[Ground, ...]]
    ground_tiles: NotRequired[dict[str, int]]
    oilrig_animate: NotRequired[bool]


def scenarios(soak: bool) -> list[Scenario]:
    del soak
    grouped: list[Scenario] = []
    for label, climate in GROUND_GROUPS:
        # Place road-start first so it consumes the patched RNG state before other tiles.
        members = sorted(
            (case for case in GROUND_CASES if case[1] == climate),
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
    grouped.append(
        {
            "name": "landscape-oilrig-animate",
            "kind": "save",
            "oilrig_animate": True,
            "save": str(ROOT / "migration/saves/road-flooding.sav"),
            "short_checkpoint": True,
            "ticks": 1,
            "console": ["unpause"],
        }
    )
    return grouped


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
    for y in range(-2, 3):
        for x in range(-2, 3):
            t = tile + y * width + x
            for cid in ("MAPT", "MAP2", "M3LO", "M3HI", "MAPE", "MAP7", "MAP8"):
                _put_tile(data, chunks, cid, t, 0)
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


def _prepare_oilrig_animate(scenario: Scenario, job: core.Job) -> Scenario:
    folder = job.out / scenario["name"] / "input"
    folder.mkdir(parents=True, exist_ok=True)
    source = Path(scenario["save"])
    fixture = folder / "oilrig-animate.sav"
    patch(
        source,
        fixture,
        {
            "DATE": {0: {"cur_tileloop_tile": OILRIG_TOP}},
            # IT_OIL_RIG (5) has IndustryBehaviour::BuiltOnWater so TileLoop_Water does not flood it.
            "INDY": {0: {"type": 5}},
        },
    )
    raw = savegame.uncompressed(fixture.read_bytes())
    chunks = savegame.parse_save(raw)
    data = bytearray(raw)
    # Two vertically adjacent GFX_OILRIG_1 tiles for INDY[0]; top tile is one step before
    # completion (completed=0, stage=2, counter=3 -> m1 = 2 | (3 << 2) = 14, WaterClass::Sea=0).
    for tile, m1 in ((OILRIG_TOP, 14), (OILRIG_BOTTOM, 0x83)):
        _put_tile(data, chunks, "MAPT", tile, 8 << 4)  # MP_INDUSTRY
        _put_tile(data, chunks, "MAPO", tile, m1)
        _put_tile(data, chunks, "MAP2", tile, 0)  # IndustryID(0)
        _put_tile(data, chunks, "M3LO", tile, 0)
        _put_tile(data, chunks, "M3HI", tile, 0)
        _put_tile(data, chunks, "MAP5", tile, GFX_OILRIG_1)
        _put_tile(
            data, chunks, "MAPE", tile, ANIM_ANIMATED if tile == OILRIG_TOP else 0
        )
        _put_tile(data, chunks, "MAP7", tile, 0)
    # Clear existing ANIT tile states and mark OILRIG_TOP + 2 object survivors as Animated (3).
    existing = savegame.rows(chunks, "ANIT")[0]["tiles"]
    mape = bytearray(chunks["MAPE"]["raw"])
    for tile in existing:
        mape[tile] &= ~0x3
    for tile in (OILRIG_TOP, *OILRIG_SURVIVORS):
        mape[tile] = (mape[tile] & ~0x3) | ANIM_ANIMATED
    raw = savegame.set_map_arrays(bytes(data), {"MAPE": bytes(mape)})
    chunks = savegame.parse_save(raw)
    anit_header = chunks["ANIT"]["header"]
    assert anit_header is not None
    queued = (OILRIG_TOP, *OILRIG_SURVIVORS)
    anit_payload = savegame.gamma(len(queued)) + b"".join(
        struct.pack(">I", t) for t in queued
    )
    raw = savegame.set_elements(raw, "ANIT", anit_header, {0: anit_payload})
    fixture.write_bytes(raw)
    return {**scenario, "save": str(fixture)}


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    del result
    if scenario.get("oilrig_animate"):
        return _prepare_oilrig_animate(scenario, job)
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
    return scenario


def _check_ground_group(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    cases = scenario["ground_group"]
    required_branches = sorted({b for case in cases for b in case[11].split()})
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


def _check_oilrig_animate(run: core.Run, mode: core.Mode, role: core.Role) -> None:
    chunks = read_save(run["snapshots"][-1])
    mapt = chunks["MAPT"]["raw"]
    mape = chunks["MAPE"]["raw"]
    tile_type = mapt[OILRIG_TOP] >> 4
    station_type = (mape[OILRIG_TOP] >> 3) & 0xF
    # StationType::Oilrig == 4 on MP_STATION (5).
    if (tile_type, station_type) != (5, 4):
        raise RuntimeError(
            f"{mode}/{role}: OILRIG_TOP did not convert to oil-rig station: ({tile_type}, {station_type})"
        )
    anit = tuple(savegame.rows(chunks, "ANIT")[0]["tiles"])
    expected_anit = (OILRIG_TOP, *OILRIG_SURVIVORS)
    if anit != expected_anit:
        raise RuntimeError(
            f"{mode}/{role}: pre-tick ANIT {anit} != expected {expected_anit}"
        )
    top_state = mape[OILRIG_TOP] & 0x3
    if top_state != ANIM_DELETED:
        raise RuntimeError(
            f"{mode}/{role}: OILRIG_TOP animated state {top_state} != Deleted ({ANIM_DELETED})"
        )
    for survivor in OILRIG_SURVIVORS:
        state = mape[survivor] & 0x3
        if state != ANIM_ANIMATED:
            raise RuntimeError(
                f"{mode}/{role}: survivor {survivor} animated state {state} != Animated ({ANIM_ANIMATED})"
            )


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if scenario.get("oilrig_animate"):
        _check_oilrig_animate(run, mode, role)
        return
    if "ground_group" in scenario:
        _check_ground_group(scenario, run, mode, role, result)


def write_heightmaps(run_dir: Path) -> None:
    """The two small bitmaps loaded by `session-console.cpp` and `generate-heightmap-worlds`."""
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
