"""Pure-Python two-game engine loading, type conversion, cargo climate and reliability scenarios."""

import hashlib
import re
import struct
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Literal, NotRequired

from . import community_ai, core, newgrf_drawing, savegame
from .core import ROOT, compare_pair, read_save

GRFID_OWNER_BASE = 0x4700A000
GRFID_TRUNC_BASE = 0x4700A010
GRFID_RELIABILITY = 0x4700B001
GRFID_CUTOFF = 0x4700B002

OVERRIDE_DECAY_SPEED = 33
OVERRIDE_RELIABILITY_SPD_DEC = OVERRIDE_DECAY_SPEED << 2

# Patched tile indices on `migration/saves/padhattan-ridge-2016.sav` covering every
# rail (4), road (3), and tram (3) conversion category in `ConvertRailTypes` / `ConvertRoadTypes`.
RAIL_R4AA_TILES = (961, 4668, 1006, 972)  # railway, crossing, station, tunnelbridge
RAIL_R4DD_TILE = 962  # railway (no alternate label -> RAILTYPE_RAIL)
ROAD_D4AA_TILES = (1127, 1331, 11946)  # road, road stop, road bridge
TRAM_T4AA_TILES = (1128, 1831, 12191)  # road, road stop, road bridge

TYPE_GRF_IDS: dict[str, bytes] = {
    "types-a.grf": b"T47A",
    "types-b.grf": b"T47B",
    "types-full.grf": b"T47F",
    "types-mismatch.grf": b"T47X",
    "types-missing.grf": b"T47A",
}

EngineVariant = Literal["loading-reload", "types-reload", "reliability-live"]


class Scenario(core.Scenario):
    engines: NotRequired[EngineVariant]
    engine_grfs: NotRequired[Mapping[str, bytes]]
    engine_grf_log: NotRequired[bool]
    engine_extra_saves: NotRequired[Mapping[str, Path]]
    engine_scripts: NotRequired[Mapping[str, Sequence[str]]]


def scenarios(_soak: bool) -> list[Scenario]:
    return [
        {
            "name": "engines-loading-reload",
            "kind": "generate",
            "seed": 470,
            "map_log2": 6,
            "land_generator": 0,
            "engines": "loading-reload",
            "short_checkpoint": True,
            "prepare_only": True,
            "ticks": 1,
        },
        {
            "name": "engines-types-reload",
            "kind": "save",
            "save": str(ROOT / "migration/saves/padhattan-ridge-2016.sav"),
            "engines": "types-reload",
            "short_checkpoint": True,
            "prepare_only": True,
            "ticks": 1,
        },
        {
            "name": "engines-reliability-live",
            "kind": "generate",
            "seed": 471,
            "map_log2": 6,
            "land_generator": 0,
            "engines": "reliability-live",
            "short_checkpoint": True,
            "prepare_only": True,
            "ticks": 2368,
        },
    ]


def install(scenario: Scenario, run_dir: Path) -> None:
    if grfs := scenario.get("engine_grfs"):
        for filename, payload in grfs.items():
            newgrf_drawing.install_file(run_dir, filename, payload)
    if extras := scenario.get("engine_extra_saves"):
        for base in (run_dir, *(run_dir / p for p in community_ai.PERSONAL_FOLDERS)):
            target_dir = base / "save"
            target_dir.mkdir(parents=True, exist_ok=True)
            for name, source in extras.items():
                (target_dir / name).write_bytes(source.read_bytes())
    if scripts := scenario.get("engine_scripts"):
        for filename, lines in scripts.items():
            target = run_dir / filename
            target.parent.mkdir(parents=True, exist_ok=True)
            text = "".join(f"{line}\n" for line in lines).replace("<run>", str(run_dir))
            target.write_text(text)


def game_args(scenario: Scenario) -> list[str]:
    return ["-d", "grf=1"] if scenario.get("engine_grf_log") else []


def v1_md5(data: bytes) -> bytes:
    """MD5 over an entire version-1 GRF container (matching `CalcGRFMD5Sum`)."""
    return hashlib.md5(data, usedforsecurity=False).digest()


def _word(value: int) -> bytes:
    return struct.pack("<H", value)


def _dword(value: int) -> bytes:
    return struct.pack("<I", value)


def _extended(value: int) -> bytes:
    return bytes([value]) if value < 255 else b"\xff" + _word(value)


def _prop_record(
    feature: int, first: int, items: Sequence[tuple[int, bytes]], count: int = 1
) -> bytes:
    return (
        bytes([0, feature, len(items), count])
        + _extended(first)
        + b"".join(bytes([prop]) + data for prop, data in items)
    )


def _global_table(prop: int, labels: Sequence[bytes]) -> bytes:
    return _prop_record(8, 0, [(prop, b"".join(labels))], len(labels))


@dataclass(frozen=True)
class _V1RealSprite:
    """Version-1 inline 8bpp palette real sprite (info=1, literal LZ runs)."""

    pixel: int
    width: int
    height: int

    def encode(self) -> bytes:
        pixels = bytes([self.pixel]) * (self.width * self.height)
        runs = b"".join(
            bytes((len(pixels[i : i + 127]),)) + pixels[i : i + 127]
            for i in range(0, len(pixels), 127)
        )
        body = bytes((self.height,)) + struct.pack("<Hhh", self.width, 0, 0) + runs
        return _word(len(body)) + bytes((1,)) + body


def _v1_container(sprites: Sequence[bytes | _V1RealSprite]) -> bytes:
    records: list[bytes | _V1RealSprite] = [_dword(len(sprites)), *sprites]
    encoded = (
        sprite.encode()
        if isinstance(sprite, _V1RealSprite)
        else _word(len(sprite)) + b"\xff" + sprite
        for sprite in records
    )
    return b"".join(encoded) + b"\0\0"


def _action8(
    version: int, grfid: int | bytes, name: bytes, desc: bytes = b"GPLv2"
) -> bytes:
    raw_id = _dword(grfid) if isinstance(grfid, int) else grfid
    return bytes([8, version]) + raw_id + name + b"\0" + desc + b"\0"


def _action4(feature: int, local: int, text: bytes) -> bytes:
    return bytes([4, feature, 0x7F, 1]) + _extended(local) + text + b"\0"


def _base_engine_specific(feature: int, local: int) -> list[tuple[int, bytes]]:
    specific: list[tuple[int, bytes]] = [
        [
            (5, b"\0"),
            (9, _word(80)),
            (0x0B, _word(600)),
            (0x14, b"\x20"),
            (0x15, b"\xff"),
            (0x28, _word(2)),
        ],
        [
            (5, b"\0"),
            (0x0F, b"\x20"),
            (0x10, b"\xff"),
            (0x15, b"\x49"),
            (0x1D, _word(2)),
        ],
        [
            (9, b"\1"),
            (0x23, _word(160)),
            (0x0C, b"\xff"),
            (0x0D, _word(32)),
            (0x18, _word(2)),
        ],
        [
            (9, b"\1"),
            (0x0C, b"\x64"),
            (0x0D, b"\x0a"),
            (0x0F, _word(32)),
            (0x11, b"\x08"),
            (0x18, _word(2)),
        ],
    ][feature]
    if feature == 0 and local in (301, 312):
        specific = [
            (prop, data)
            for prop, data in specific
            if prop != 0x28 and (local != 312 or prop != 0x15)
        ]
        if local == 301:
            specific = [
                (prop, b"\1" if prop == 0x15 else data) for prop, data in specific
            ]
    return specific


def _refit_callback_actions(feature: int, local: int) -> list[bytes]:
    cb_prop = (0x31, 0x28, 0x22, 0x22)[feature]
    # Local CTT slots: include GOODS (0 -> 1), exclude PASS (1 -> 2), leave MAIL (2 -> 0).
    group = bytes([2, feature, 0, 0x81, 0x18, 0, 0xFF, 3])
    group += b"".join(
        _word(0x8000 | value) + bytes([slot, slot])
        for slot, value in enumerate((1, 2, 0))
    )
    dispatch = bytes([2, feature, 1, 0x85, 0x0C, 0]) + _word(0xFFFF)
    dispatch += b"\1" + _word(0) + _word(0x163) + _word(0x163) + _word(0x7FFF)
    return [
        _prop_record(feature, local, [(cb_prop, b"\2")]),
        group + _word(0x7FFF),
        dispatch,
        bytes([3, feature, 1]) + _extended(local) + b"\0" + _word(1),
    ]


def _engine_actions(
    feature: int,
    local: int,
    *,
    custom: bool = True,
    name: bytes | None = None,
    extra: Sequence[tuple[int, bytes]] = (),
) -> list[bytes]:
    common = [(0, _word(10000)), (3, b"\xff"), (4, b"\xff"), (6, b"\x0f")]
    specific = _base_engine_specific(feature, local)
    result = [_prop_record(feature, local, [*common, *specific, *extra])]
    if custom:
        result += _refit_callback_actions(feature, local)
    label = name if name is not None else f"Loading {feature}:{local}".encode()
    result.append(_action4(feature, local, label))
    return result


def _loading_tables() -> list[bytes]:
    return [
        _global_table(9, [b"GOOD", b"PASS", b"MAIL", b"MISS"]),
        _global_table(0x12, [b"RAIL", b"FAIL", b"ELRL"]),
        _global_table(0x16, [b"ROAD", b"FAIL", b"ELRL"]),
        _global_table(0x17, [b"ELRL", b"FAIL", b"ROAD"]),
    ]


def _feature_500_specific(feature: int) -> list[tuple[int, bytes]]:
    return [
        [
            (0x0B, _word(0)),
            (0x13, b"\1"),
            (0x0B, _word(600)),
            (0x13, b"\0"),
            (0x13, b"\1"),
            (0x0B, _word(700)),
            (9, _word(65535)),
            (9, _word(80)),
            (0x24, b"\3"),
            (0x16, b"\x34"),
            (0x24, b"\x09"),
            (0x24, b"\0"),
            (0x16, b"\x56"),
            (0x0E, _dword(0x4B34 + 6 * 42)),
            (0x0E, _dword(0x4B35)),
            (0x22, b"\xff"),
            (0x2E, _word(0xFE80)),
            (0x17, b"\x35"),
            (0x0D, b"\x1d"),
        ],
        [
            (5, b"\xff"),
            (5, b"\0"),
            (0x08, b"\x80"),
            (0x15, b"\x7b"),
            (0x13, b"\x7f"),
            (0x14, b"\x40"),
            (0x0A, _dword(0)),
            (0x0A, _dword(0x4B34 + 6 * 45)),
            (0x0A, _dword(0xFFFFFFFF)),
            (0x21, b"\xff"),
            (0x11, b"\x35"),
            (0x09, b"\x1d"),
        ],
        [
            (0x0B, b"\xc8"),
            (0x23, _word(300)),
            (0x24, b"\0"),
            (0x14, b"\7"),
            (0x15, b"\x09"),
            (0x0D, _word(200)),
            (0x1C, b"\xff"),
            (0x0A, b"\x35"),
            (0x0F, b"\x1d"),
        ],
        [
            (9, b"\1"),
            (0x0A, b"\1"),
            (9, b"\0"),
            (0x0A, b"\1"),
            (9, b"\1"),
            (0x0A, b"\0"),
            (0x0C, b"\x50"),
            (0x0F, _word(96)),
            (0x11, b"\x14"),
            (0x0B, b"\x35"),
            (0x0E, b"\x1d"),
        ],
    ][feature]


def _owner470_1_feature_500(feature: int) -> list[bytes]:
    sprites: list[bytes] = []
    for local in (500, 501, 502):
        sprites += _engine_actions(feature, local, custom=local == 500)
    low, high = ((0x1E, 0x31), (0x17, 0x28), (0x12, 0x22), (0x14, 0x22))[feature]
    include, exclude = ((0x2C, 0x2D), (0x24, 0x25), (0x1E, 0x1F), (0x1D, 0x1E))[feature]
    order = (0x1A, 0x20, 0x1B, 0x1B)[feature]
    misc = (0x27, 0x1C, 0x17, 0x17)[feature]
    extra = (0x30, 0x27, 0x21, 0x21)[feature]
    common_500 = [
        (2, b"\x11"),
        (3, b"\x3c"),
        (4, b"\x5a"),
        (7, b"\7"),
        (low, b"\x05"),
        (high, b"\0"),
        (low, b"\x20"),
        (high, b"\2"),
        (misc, b"\2"),
        (extra, _dword(0x12340000)),
        (include, b"\2\0\2"),
        (include, b"\1\0"),
        (exclude, b"\1\1"),
    ]
    sprites.append(
        _prop_record(feature, 500, common_500 + _feature_500_specific(feature))
    )
    for local, target in (
        (500, 502),
        (502, 501),
        (501, 500),
        (500, 500),
        (500, 65001),
    ):
        sprites.append(_prop_record(feature, local, [(order, _extended(target))]))
    return sprites


def _owner470_1_variants_and_specials() -> list[bytes]:
    sprites: list[bytes] = [_prop_record(0, 350, [(6, bytes(70))], 70)]
    for local in range(301, 316):
        sprites += _engine_actions(0, local, custom=False)
    sprites += [
        _prop_record(0, 301, [(0x28, _word(0))]),
        _prop_record(0, 302, [(0x28, _word(256))]),
        _prop_record(0, 303, [(0x34, b"\2\0\2")]),
        _prop_record(0, 304, [(5, b"\1")]),
        _prop_record(0, 313, [(0x28, _word(6)), (0x29, _word(64)), (0x32, _word(2))]),
        _prop_record(0, 314, [(0x28, _word(16)), (0x29, _word(16))]),
        _prop_record(0, 315, [(0x15, b"\3")]),
        _prop_record(0, 309, [(0x28, _word(0)), (0x2C, b"\1\0"), (0x2D, b"\1\0")]),
    ]
    for local, parent in (
        (305, 310),
        (306, 306),
        (307, 308),
        (310, 311),
        (311, 310),
    ):
        sprites.append(_prop_record(0, local, [(0x2F, _word(parent))]))
    # Clean non-truncated train exercising the 0xFFFF -> 0 speed sentinel live.
    sprites += _engine_actions(
        0, 316, custom=False, name=b"Sentinel 316", extra=[(9, _word(0xFFFF))]
    )
    # Goods-only wagon with a refit mask disjoint from Mail for multi-unit refit parity.
    sprites += _engine_actions(
        0,
        317,
        custom=False,
        name=b"Goods Wagon 317",
        extra=[
            (0x0B, _word(0)),
            (0x15, b"\0"),
            (0x28, _word(0)),
            (0x2C, b"\1\0"),
            (0x2D, b"\1\2"),
        ],
    )
    for local in (301, 302, 303, 304):
        sprites += _engine_actions(1, local, custom=False)
    sprites += [
        _prop_record(1, 301, [(5, b"\xff")]),
        _prop_record(1, 302, [(5, b"\1")]),
        _prop_record(1, 303, [(0x1C, b"\1"), (5, b"\2")]),
        _prop_record(1, 304, [(0x1C, b"\1"), (5, b"\0")]),
    ]
    return sprites


def _owner470_1_cargo_icons() -> list[bytes | _V1RealSprite]:
    """Custom cargo icon (0xFFFF) covering all three GetCustomCargoSprite branches:
    Coal (1) resolves a 1-sprite custom icon; Grain (6) resolves an empty ResultSpriteGroup
    (num_sprites == 0) falling back to SPR_CARGO_GOODS; Wood (7) resolves a non-Result
    CallbackResultSpriteGroup falling back to SPR_CARGO_GOODS."""
    cargo_feature = 0x0B
    return [
        # Set sprite = 0xFFFF on Coal (1), Grain (6), Wood (7).
        _prop_record(cargo_feature, 1, [(0x0E, _word(0xFFFF))]),
        _prop_record(cargo_feature, 6, [(0x0E, _word(0xFFFF))]),
        _prop_record(cargo_feature, 7, [(0x0E, _word(0xFFFF))]),
        # Coal: Action 1 (1 set of 1 bright 10x8 real sprite) -> Action 2 -> Action 3.
        bytes((1, cargo_feature, 1, 1)),
        _V1RealSprite(0x2F, 10, 8),
        bytes((2, cargo_feature, 0, 1, 0)) + _word(0),
        bytes((3, cargo_feature, 1, 1, 0)) + _word(0),
        # Grain: Action 1 (1 set of 0 sprites -> ResultSpriteGroup num_sprites=0) -> Action 2 -> Action 3.
        bytes((1, cargo_feature, 1, 0)),
        bytes((2, cargo_feature, 1, 1, 0)) + _word(0),
        bytes((3, cargo_feature, 1, 6, 0)) + _word(1),
        # Wood: Action 2 CallbackResultSpriteGroup (0x8001) -> Action 3.
        bytes((2, cargo_feature, 2, 1, 0)) + _word(0x8001),
        bytes((3, cargo_feature, 1, 7, 0)) + _word(2),
    ]


def _build_owner470_1() -> bytes:
    sprites: list[bytes | _V1RealSprite] = [
        _action8(8, GRFID_OWNER_BASE + 1, b"Engine loading fixture")
    ]
    sprites += _loading_tables()
    sprites += _owner470_1_cargo_icons()
    for feature in range(4):
        sprites += _engine_actions(feature, 300)
        sprites += _engine_actions(feature, 0, custom=False)
    sprites += _owner470_1_variants_and_specials()
    for feature in range(4):
        sprites += _owner470_1_feature_500(feature)
    return _v1_container(sprites)


def _build_owner470_2() -> bytes:
    sprites = [_action8(7, GRFID_OWNER_BASE + 2, b"Engine loading fixture")]
    sprites += _loading_tables()
    for feature in range(4):
        sprites += _engine_actions(feature, 300)
        sprites += _engine_actions(feature, 0, custom=False)
    return _v1_container(sprites)


def _build_owner470_3() -> bytes:
    sprites = [_action8(8, GRFID_OWNER_BASE + 3, b"Engine loading fixture")]
    for target in (GRFID_OWNER_BASE + 2, 0, GRFID_OWNER_BASE + 1):
        sprites.append(
            _prop_record(8, 0, [(0x11, _dword(GRFID_OWNER_BASE + 3) + _dword(target))])
        )
    sprites += _loading_tables()
    for feature in range(4):
        # Distinct decay_speed (33 -> reliability_spd_dec 132) and name prove
        # the 0x11 override landed on owner470-1:300 rather than owner470-2:300.
        sprites += _engine_actions(
            feature,
            300,
            name=f"Override {feature}:300".encode(),
            extra=[(2, bytes([OVERRIDE_DECAY_SPEED]))],
        )
    return _v1_container(sprites)


def _build_owner470_4() -> bytes:
    sprites = [_action8(8, GRFID_OWNER_BASE + 4, b"Engine loading fixture")]
    for local in (1, 8, 65000):
        sprites.append(_action4(0, local, b"Static loading name"))
    return _v1_container(sprites)


def _build_owner470_5() -> bytes:
    sprites = [_action8(8, GRFID_OWNER_BASE + 5, b"Engine loading fixture")]
    sprites += _engine_actions(0, 450, custom=False, name=b"Stale 450")
    return _v1_container(sprites)


def _build_owner470_6() -> bytes:
    sprites = [_action8(8, GRFID_OWNER_BASE + 6, b"Engine loading fixture")]
    sprites += _engine_actions(0, 500, custom=False)
    sprites.append(
        _prop_record(
            0, 500, [(5, b"\0"), (0x19, b"\x28"), (0x19, b"\x08"), (0x19, b"\x28")]
        )
    )
    return _v1_container(sprites)


def _build_truncated_grfs() -> dict[str, bytes]:
    """Three separate minimal truncated Action 0 GRFs so each hits READ_BOUNDS independently."""
    specs = (
        ("trunc-mask.grf", 1, _prop_record(0, 600, [(0x1E, b"\xa5")], count=2)),
        (
            "trunc-badges.grf",
            2,
            _prop_record(0, 600, [(0x33, _word(2) + b"\0\0\x01")], count=1),
        ),
        (
            "trunc-order.grf",
            3,
            _prop_record(0, 600, [(0x1A, b"\xff\xf6\x01")], count=2),
        ),
    )
    files: dict[str, bytes] = {}
    for filename, offset, bad_action in specs:
        sprites = [
            _action8(8, GRFID_TRUNC_BASE + offset, filename.encode()),
            *_engine_actions(0, 600, custom=False),
            *_engine_actions(0, 601, custom=False),
            bad_action,
        ]
        files[filename] = _v1_container(sprites)
    return files


def loading_grf_files(*, include_truncated: bool = False) -> dict[str, bytes]:
    files = {
        "owner470-1.grf": _build_owner470_1(),
        "owner470-2.grf": _build_owner470_2(),
        "owner470-3.grf": _build_owner470_3(),
        "owner470-4.grf": _build_owner470_4(),
        "owner470-5.grf": _build_owner470_5(),
        "owner470-6.grf": _build_owner470_6(),
    }
    if include_truncated:
        files.update(_build_truncated_grfs())
    return files


def loading_grf_rows(*, include_stale: bool = True) -> tuple[savegame.NewGRFRow, ...]:
    files = loading_grf_files()
    active = (1, 2, 3, 5, 6) if include_stale else (1, 2, 3, 6)
    return tuple(
        savegame.NewGRFRow(
            f"owner470-{which}.grf",
            _dword(GRFID_OWNER_BASE + which),
            v1_md5(files[f"owner470-{which}.grf"]),
        )
        for which in active
    )


def install_loading_grfs(run_dir: Path) -> None:
    for filename, payload in loading_grf_files().items():
        newgrf_drawing.install_file(run_dir, filename, payload)


def loading_save(source: Path, directory: Path) -> Path:
    target = directory / "engines-loading.sav"
    target.write_bytes(
        savegame.set_newgrfs(
            savegame.uncompressed(source.read_bytes()), loading_grf_rows()
        )
    )
    return target


def _type_prop(feature: int, first: int, number: int, key: int, value: bytes) -> bytes:
    return bytes((0, feature, 1, number, first, key)) + value


def _type_labels(feature: int, names: Sequence[bytes]) -> bytes:
    return _type_prop(feature, 0, len(names), 8, b"".join(names))


def _type_table(key: int, names: Sequence[bytes]) -> bytes:
    return _type_prop(8, 0, len(names), key, b"".join(names))


def _type_listing(feature: int, first: int, key: int, names: Sequence[bytes]) -> bytes:
    return _type_prop(feature, first, 1, key, bytes((len(names),)) + b"".join(names))


def _type_container(name: str, grfid: bytes, actions: Sequence[bytes]) -> bytes:
    sprites = [
        _action8(8, grfid, name.encode(), b"Type registry fixture"),
        *actions,
    ]
    return _v1_container(sprites)


def _build_types_a() -> bytes:
    a = [
        _type_labels(16, [b"\0" * 4, b"R4AA", b"R4BB", b"R4DD"]),
        _type_labels(18, [b"D4AA", b"D4DD"]),
        _type_labels(19, [b"T4AA", b"T4DD"]),
        _type_table(0x12, [b"R4AA", b"R4BB", b"R4AA", b"A4AA"]),
        _type_table(0x16, [b"D4AA", b"D4AA", b"T4AA"]),
        _type_table(0x17, [b"T4AA", b"D4AA"]),
        _type_listing(16, 1, 0x1D, [b"A4AA", b"Z4AA"]),
        _type_listing(16, 1, 0x0F, [b"R4BB", b"R4CC"]),
        _type_listing(18, 0, 0x0F, [b"D4BB", b"T4AA"]),
        _type_listing(19, 0, 0x0F, [b"T4BB"]),
        _type_listing(16, 1, 0x18, [b"R4BB"]),
        _type_listing(16, 2, 0x19, [b"R4AA"]),
        _type_listing(18, 0, 0x18, [b"T4AA"]),
        _type_listing(19, 0, 0x19, [b"D4AA"]),
    ]
    for feature, first in ((16, 1), (18, 0), (19, 0)):
        a += [
            _type_prop(feature, first, 1, 0x13, _word(13)),
            _type_prop(feature, first, 1, 0x14, _word(177)),
            _type_prop(feature, first, 1, 0x16, b"\x55"),
            _type_prop(feature, first, 1, 0x17, _dword(1)),
            _type_prop(feature, first, 1, 0x1A, b"\x33"),
            _type_prop(feature, first, 1, 0x1C, _word(19)),
            _type_prop(feature, first, 1, 0x1E, b"\0\0"),
        ]
    a += [
        _type_prop(16, 1, 1, 0x11, b"\x09"),
        _type_prop(16, 1, 1, 0x12, b"\xff"),
        _type_prop(16, 1, 1, 0x15, b"\xff"),
        _type_prop(16, 3, 1, 0x17, _dword(1)),
        _type_prop(16, 2, 1, 0x10, b"\x04"),
        _type_prop(18, 1, 1, 0x10, b"\x08"),
        _type_prop(0, 0, 1, 5, b"\0"),
        _prop_record(1, 0, [(0, _word(14610)), (4, b"\x3c"), (5, b"\0")]),
        _prop_record(
            1, 1, [(0, _word(14610)), (4, b"\x3c"), (5, b"\0"), (0x1C, b"\x01")]
        ),
        # Long-lived parent (320) and short-lived child variant (321) on R4AA (local 0)
        # so gui-engines-types observes display_last_variant before and after retirement.
        _prop_record(
            0,
            320,
            [
                (0, _word(14610)),  # 1960-01-01
                (3, b"\x3c"),  # vehicle_life = 60
                (4, b"\x3c"),  # model_life = 60 years
                (5, b"\0"),
                (6, b"\x0f"),
                (9, _word(80)),
                (0x0B, _word(600)),
            ],
        ),
        _action4(0, 320, b"Variant Parent 320"),
        _prop_record(
            0,
            321,
            [
                (0, _word(10990)),
                (3, b"\x14"),  # vehicle_life = 20
                (4, b"\x09"),  # model_life = 9 years -> p2 = 12 + gb(r, 5, 4)
                (5, b"\0"),
                (6, b"\x0f"),
                (9, _word(80)),
                (0x0B, _word(600)),
                (0x2F, _word(320)),
            ],
        ),
        _action4(0, 321, b"Retiring Variant 321"),
    ]
    return _type_container("types-a.grf", b"T47A", a)


def type_grf_files() -> dict[str, bytes]:
    b_actions = [
        _type_labels(16, [b"R4CC", b"R4BB", b"A4AA"]),
        _type_labels(18, [b"D4BB"]),
        _type_labels(19, [b"T4BB"]),
        _type_listing(16, 0, 0x1D, [b"R4AA"]),
        _type_listing(16, 1, 0x0F, [b"R4AA"]),
        _type_listing(18, 0, 0x0F, [b"D4AA"]),
    ]
    full_actions = [
        _type_labels(feature, [f"{prefix}{i:03}".encode() for i in range(count)])
        for feature, prefix, count in ((16, "X", 64), (18, "Y", 63))
    ]
    missing_actions = [
        _type_labels(16, [b"R4CC"]),
        _type_listing(16, 0, 0x1D, [b"R4AA"]),
        _type_labels(18, [b"T4AA"]),
        _type_table(0x12, [b"R4CC"]),
        _type_table(0x16, [b"ROAD"]),
        _type_table(0x17, [b"ELRL"]),
        _type_prop(0, 0, 1, 5, b"\0"),
        _type_prop(1, 0, 1, 5, b"\0"),
        _type_prop(1, 1, 1, 5, b"\0"),
        _type_prop(1, 1, 1, 0x1C, b"\x01"),
    ]
    return {
        "types-a.grf": _build_types_a(),
        "types-b.grf": _type_container("types-b.grf", b"T47B", b_actions),
        "types-full.grf": _type_container("types-full.grf", b"T47F", full_actions),
        "types-mismatch.grf": _type_container(
            "types-mismatch.grf", b"T47X", [_type_labels(18, [b"T4AA"])]
        ),
        "types-missing.grf": _type_container(
            "types-missing.grf", b"T47A", missing_actions
        ),
    }


def type_grf_rows(names: Sequence[str]) -> tuple[savegame.NewGRFRow, ...]:
    files = type_grf_files()
    return tuple(
        savegame.NewGRFRow(name, TYPE_GRF_IDS[name], v1_md5(files[name]))
        for name in names
    )


def install_type_grfs(
    run_dir: Path, names: Sequence[str] = ("types-a.grf", "types-b.grf")
) -> None:
    files = type_grf_files()
    for name in names:
        newgrf_drawing.install_file(run_dir, name, files[name])


def types_save(source: Path, directory: Path) -> Path:
    target = directory / "engines-types.sav"
    target.write_bytes(
        savegame.set_newgrfs(
            savegame.uncompressed(source.read_bytes()),
            type_grf_rows(("types-a.grf", "types-b.grf")),
        )
    )
    return target


def _reliability_grf() -> bytes:
    """Short-lived parent (301) and lower-ID SyncReliability variant (300)."""
    # Days since 1920-01-01: 1980-01-01 = 21915, 2004-01-01 = 30681.
    parent = _prop_record(
        0,
        301,
        [
            (0, _word(21915)),
            (3, b"\x05"),
            (4, b"\x01"),
            (5, b"\0"),
            (6, b"\x0f"),
            (9, _word(80)),
            (0x0B, _word(600)),
        ],
    )
    variant = _prop_record(
        0,
        300,
        [
            (0, _word(30681)),
            (3, b"\x05"),
            (4, b"\x01"),
            (5, b"\0"),
            (6, b"\x0f"),
            (9, _word(80)),
            (0x0B, _word(600)),
            (0x2F, _word(301)),
            (0x30, _dword(1 << 3)),  # ExtraEngineFlag::SyncReliability
        ],
    )
    return _v1_container(
        [
            _action8(8, GRFID_RELIABILITY, b"Reliability fixture"),
            parent,
            _action4(0, 301, b"Short Parent 301"),
            variant,
            _action4(0, 300, b"Synced Variant 300"),
        ]
    )


def _reliability_cutoff_grf() -> bytes:
    """Every base and custom engine ends before 2050 so default 2050 cutoff applies."""
    sprites = [_action8(8, GRFID_CUTOFF, b"Reliability cutoff fixture")]
    for feature, count in ((0, 116), (1, 88), (2, 11), (3, 41)):
        sprites.append(
            _prop_record(
                feature,
                0,
                [(0, _word(21915) * count), (3, bytes(count))],
                count=count,
            )
        )
    sprites.append(
        _prop_record(
            0,
            300,
            [
                (0, _word(21915)),
                (3, b"\0"),
                (4, b"\x14"),
                (5, b"\0"),
                (6, b"\x0f"),
                (9, _word(80)),
                (0x0B, _word(600)),
            ],
        )
    )
    sprites.append(_action4(0, 300, b"Cutoff Engine 300"))
    return _v1_container(sprites)


def _sanitize_grf_log(run: core.Run) -> list[str]:
    """Extract deterministic `-d grf=1` lines independent of run paths."""
    root = str(run["dir"])
    lines: list[str] = []
    for line in run["log"]:
        if not line.startswith("dbg: [grf"):
            continue
        cleaned = line.replace(root, "<run>")
        cleaned = re.sub(r"0x[0-9a-fA-F]{8,16}", "<addr>", cleaned)
        lines.append(cleaned)
    return lines


def _read_script_log(run: core.Run, filename: str = "dump.log") -> list[str]:
    path = run["dir"] / filename
    if not path.is_file():
        raise RuntimeError(f"missing console script log: {path}")
    text = path.read_text(errors="surrogateescape").replace(str(run["dir"]), "<run>")
    return [
        re.sub(r"GRF: ([0-9A-F]{8}) = .*?/newgrf/", r"GRF: \1 = <newgrf>/", line)
        for line in text.splitlines()
    ]


@dataclass(frozen=True)
class _PairRunner:
    job: core.Job
    folder: Path
    result: core.Result

    def run(
        self,
        name: str,
        spec: Mapping[str, Any] | Callable[[str], Mapping[str, Any]],
        *,
        expect_dump: bool = False,
        grf_log: bool = False,
    ) -> tuple[dict[str, core.Run], dict[str, Path]]:
        runs = self.job.capture_pair(spec, self.job.binaries, self.folder, name=name)
        for role, run in runs.items():
            if run["exit"] != 0 or not run["snapshots"]:
                raise RuntimeError(
                    f"{name}/{role} failed (exit={run['exit']}, snapshots={len(run['snapshots'])})"
                )
        if grf_log:
            logs = {role: _sanitize_grf_log(run) for role, run in runs.items()}
            if logs["reference"] != logs["candidate"]:
                raise RuntimeError(
                    f"{name}: -d grf=1 differs: "
                    f"{core.first_difference(logs['reference'], logs['candidate'])}"
                )
        if expect_dump:
            dumps = {role: _read_script_log(run) for role, run in runs.items()}
            if dumps["reference"] != dumps["candidate"]:
                raise RuntimeError(
                    f"{name}: console dump differs: "
                    f"{core.first_difference(dumps['reference'], dumps['candidate'])}"
                )
        saves = {role: run["snapshots"][-1] for role, run in runs.items()}
        if differences := compare_pair(saves):
            self.result["differences"].extend(differences)
            raise RuntimeError(f"{name}: saves differ: {differences[0]}")
        return runs, saves


def _engine_ids_by_key(save: Path) -> dict[tuple[int, int, int], int]:
    chunks = read_save(save)
    eids = savegame.rows(chunks, "EIDS")
    return {
        (int(row["grfid"]), int(row["type"]), int(row["internal_id"])): index
        for index, row in eids.items()
    }


def _check_loading_phase1(runs: dict[str, core.Run], save: Path) -> tuple[int, int]:
    grf_lines = _sanitize_grf_log(runs["reference"])
    for bad in ("trunc-mask.grf", "trunc-badges.grf", "trunc-order.grf"):
        if not any(
            bad in line and "past end of pseudo-sprite" in line for line in grf_lines
        ):
            raise RuntimeError(f"phase1-loaded: missing READ_BOUNDS log for {bad}")

    chunks1 = read_save(save)
    eids1 = _engine_ids_by_key(save)
    engn1 = savegame.rows(chunks1, "ENGN")
    grfids1 = {key[0] for key in eids1}
    for required in (1, 2, 5, 6):
        if GRFID_OWNER_BASE + required not in grfids1:
            raise RuntimeError(f"EIDS missing owner470-{required}")
    for forbidden in (3, 4):
        if GRFID_OWNER_BASE + forbidden in grfids1:
            raise RuntimeError(f"EIDS unexpectedly allocated owner470-{forbidden}")
    overridden = int(
        engn1[eids1[(GRFID_OWNER_BASE + 1, 0, 300)]]["reliability_spd_dec"]
    )
    unoverridden = int(
        engn1[eids1[(GRFID_OWNER_BASE + 2, 0, 300)]]["reliability_spd_dec"]
    )
    if overridden != OVERRIDE_RELIABILITY_SPD_DEC:
        raise RuntimeError(
            f"owner470-1:300 reliability_spd_dec={overridden}, "
            f"expected {OVERRIDE_RELIABILITY_SPD_DEC}"
        )
    if unoverridden == OVERRIDE_RELIABILITY_SPD_DEC:
        raise RuntimeError("owner470-2:300 unexpectedly received owner470-3 override")
    return overridden, unoverridden


def _check_climate_cargotypes(scenario: Scenario, runner: _PairRunner) -> list[str]:
    climate_markers = {
        "temperate": "COAL",
        "arctic": "FOOD",
        "tropic": "RUBR",
        "toyland": "SUGR",
    }
    for climate, label in climate_markers.items():
        clim_spec = {
            **scenario,
            "settings": {
                "game_creation": {"landscape": climate},
                "gui": {"newgrf_developer_tools": "true"},
            },
            "engine_scripts": {
                "engines.scr": [
                    "script <run>/dump.log",
                    "dump_info cargotypes",
                    "script",
                ]
            },
            "console": ["exec engines.scr"],
        }
        clim_runs, _ = runner.run(f"climate-{climate}", clim_spec, expect_dump=True)
        lines = _read_script_log(clim_runs["reference"])
        if not any(label in line for line in lines):
            raise RuntimeError(f"climate-{climate}: dump_info cargotypes lacks {label}")
    return list(climate_markers)


def _prepare_loading_reload(scenario: Scenario, runner: _PairRunner) -> Scenario:
    grfs = loading_grf_files(include_truncated=True)
    active_cfg = {name: "" for name in grfs if name != "owner470-4.grf"}
    phase1_spec = {
        **scenario,
        "engine_grfs": grfs,
        "engine_grf_log": True,
        "settings": {
            "vehicle": {"dynamic_engines": "true"},
            "gui": {"newgrf_developer_tools": "true"},
            "newgrf": active_cfg,
            "newgrf-static": {"owner470-4.grf": ""},
        },
        "engine_scripts": {
            "engines.scr": [
                "script <run>/dump.log",
                "reload_newgrfs",
                "dump_info cargotypes",
                "dump_info railtypes",
                "dump_info roadtypes",
                "script",
            ]
        },
        "console": ["exec engines.scr"],
    }
    runs1, saves1 = runner.run(
        "phase1-loaded", phase1_spec, expect_dump=True, grf_log=True
    )
    overridden, unoverridden = _check_loading_phase1(runs1, saves1["reference"])

    # Phase 2: reload each role's own Phase-1 save with owner470-5.grf absent -> EIDS preserves A005:450.
    grfs_without_5 = {k: v for k, v in grfs.items() if k != "owner470-5.grf"}
    phase2_base = {
        "name": scenario["name"],
        "kind": "save",
        "ticks": 1,
        "engine_grfs": grfs_without_5,
        "engine_grf_log": True,
        "settings": {
            "vehicle": {"dynamic_engines": "true"},
            "gui": {"newgrf_developer_tools": "true"},
            "newgrf-static": {"owner470-4.grf": ""},
        },
        "engine_scripts": {
            "engines.scr": ["script <run>/dump.log", "resetengines", "script"]
        },
        "console": ["exec engines.scr"],
    }
    _, saves2 = runner.run(
        "phase2-stale",
        lambda role: {**phase2_base, "save": str(saves1[role])},
        expect_dump=True,
        grf_log=True,
    )
    eids2 = _engine_ids_by_key(saves2["reference"])
    engn2 = savegame.rows(read_save(saves2["reference"]), "ENGN")
    stale_key = (GRFID_OWNER_BASE + 5, 0, 450)
    if stale_key not in eids2:
        raise RuntimeError("phase2-stale: EIDS dropped missing owner470-5:450")
    if engn2[eids2[stale_key]]["company_avail"] != 0:
        raise RuntimeError("phase2-stale: missing owner470-5:450 remained buildable")

    climates = _check_climate_cargotypes(scenario, runner)
    core.findings(runner.result)["engines_loading_reload"] = {
        "override_spd_dec": overridden,
        "unoverridden_spd_dec": unoverridden,
        "stale_engine_id": eids2[stale_key],
        "climates": climates,
    }
    return scenario


def _patch_type_conversion_save(source: Path, target: Path) -> Path:
    """Write R4AA/R4DD/D4AA/T4AA labels and tiles across all 4 rail, 3 road, 3 tram categories."""
    r4aa = int.from_bytes(b"R4AA", "big")
    r4dd = int.from_bytes(b"R4DD", "big")
    d4aa = int.from_bytes(b"D4AA", "big")
    t4aa = int.from_bytes(b"T4AA", "big")
    intermediate = target.with_name(target.stem + "-labels.sav")
    savegame.patch(
        source,
        intermediate,
        {
            "RAIL": {4: {"label": r4aa}, 5: {"label": r4dd}},
            "ROTT": {
                2: {"label": d4aa, "subtype": 0},
                3: {"label": t4aa, "subtype": 1},
            },
        },
    )
    raw = savegame.uncompressed(intermediate.read_bytes())
    chunks = savegame.parse_save(raw)
    map8 = bytearray(chunks["MAP8"]["raw"])
    m3hi = bytearray(chunks["M3HI"]["raw"])
    m3lo = bytearray(chunks["M3LO"]["raw"])
    map5 = chunks["MAP5"]["raw"]

    def set_rail(tile: int, value: int) -> None:
        word = struct.unpack_from(">H", map8, tile * 2)[0]
        struct.pack_into(">H", map8, tile * 2, (word & ~0x3F) | value)

    def set_tram(tile: int, value: int) -> None:
        word = struct.unpack_from(">H", map8, tile * 2)[0]
        struct.pack_into(">H", map8, tile * 2, (word & ~(0x3F << 6)) | (value << 6))

    for tile in RAIL_R4AA_TILES:
        set_rail(tile, 4)
    set_rail(RAIL_R4DD_TILE, 5)
    for tile in ROAD_D4AA_TILES:
        m3hi[tile] = (m3hi[tile] & ~0x3F) | 2
    for tile in TRAM_T4AA_TILES:
        set_tram(tile, 3)
    # Give the MP_ROAD tram tile valid tram bits matching its road direction.
    m3lo[TRAM_T4AA_TILES[0]] = (m3lo[TRAM_T4AA_TILES[0]] & 0xF0) | (
        map5[TRAM_T4AA_TILES[0]] & 0x0F
    )
    updated = savegame.set_map_arrays(
        raw, {"MAP8": bytes(map8), "M3HI": bytes(m3hi), "M3LO": bytes(m3lo)}
    )
    target.write_bytes(updated)
    return target


def _tile_types(save: Path) -> tuple[dict[int, int], dict[int, int], dict[int, int]]:
    chunks = read_save(save)
    map8 = chunks["MAP8"]["raw"]
    m3hi = chunks["M3HI"]["raw"]
    rails = {
        tile: struct.unpack_from(">H", map8, tile * 2)[0] & 0x3F
        for tile in (*RAIL_R4AA_TILES, RAIL_R4DD_TILE)
    }
    roads = {tile: m3hi[tile] & 0x3F for tile in ROAD_D4AA_TILES}
    trams = {
        tile: (struct.unpack_from(">H", map8, tile * 2)[0] >> 6) & 0x3F
        for tile in TRAM_T4AA_TILES
    }
    return rails, roads, trams


def _label_slots(save: Path, cid: str) -> dict[bytes, int]:
    rows = savegame.rows(read_save(save), cid)
    return {
        int(row["label"]).to_bytes(4, "big"): index
        for index, row in rows.items()
        if int(row["label"]) != 0
    }


def _check_type_conversion(
    save: Path, expected: tuple[int, int, int, int], case: str
) -> None:
    expected_r4aa, expected_r4dd, expected_d4aa, expected_t4aa = expected
    rails, roads, trams = _tile_types(save)
    for tile in RAIL_R4AA_TILES:
        if rails[tile] != expected_r4aa:
            raise RuntimeError(
                f"{case}: rail tile {tile} got {rails[tile]}, expected {expected_r4aa}"
            )
    if rails[RAIL_R4DD_TILE] != expected_r4dd:
        raise RuntimeError(
            f"{case}: R4DD tile {RAIL_R4DD_TILE} got {rails[RAIL_R4DD_TILE]}, "
            f"expected {expected_r4dd}"
        )
    for tile in ROAD_D4AA_TILES:
        if roads[tile] != expected_d4aa:
            raise RuntimeError(
                f"{case}: road tile {tile} got {roads[tile]}, expected {expected_d4aa}"
            )
    for tile in TRAM_T4AA_TILES:
        if trams[tile] != expected_t4aa:
            raise RuntimeError(
                f"{case}: tram tile {tile} got {trams[tile]}, expected {expected_t4aa}"
            )


def _prepare_types_reload(scenario: Scenario, runner: _PairRunner) -> Scenario:
    normalized, record = core.normalize(
        Path(scenario["save"]), runner.folder / "source"
    )
    core.findings(runner.result)["engines_types_input"] = record
    base_patched = _patch_type_conversion_save(
        normalized, runner.folder / "patched-base.sav"
    )
    base_raw = savegame.uncompressed(base_patched.read_bytes())
    grfs = type_grf_files()

    # 1. Reordered: [types-b.grf, types-a.grf] shifts R4AA/D4AA/T4AA away from 4/2/3.
    reordered_sav = runner.folder / "reordered-input.sav"
    reordered_sav.write_bytes(
        savegame.set_newgrfs(base_raw, type_grf_rows(("types-b.grf", "types-a.grf")))
    )
    _, saves_reordered = runner.run(
        "types-reordered",
        {
            "name": scenario["name"],
            "kind": "save",
            "save": str(reordered_sav),
            "ticks": 1,
            "engine_grfs": {k: grfs[k] for k in ("types-a.grf", "types-b.grf")},
            "settings": {"gui": {"newgrf_developer_tools": "true"}},
            "engine_scripts": {
                "engines.scr": [
                    "script <run>/dump.log",
                    "dump_info railtypes",
                    "dump_info roadtypes",
                    "script",
                ]
            },
            "console": ["exec engines.scr"],
        },
        expect_dump=True,
    )
    rail_slots = _label_slots(saves_reordered["reference"], "RAIL")
    road_slots = _label_slots(saves_reordered["reference"], "ROTT")
    if (rail_slots[b"R4AA"], road_slots[b"D4AA"], road_slots[b"T4AA"]) == (4, 2, 3):
        raise RuntimeError("types-reordered: R4AA/D4AA/T4AA did not shift slots")
    _check_type_conversion(
        saves_reordered["reference"],
        (
            rail_slots[b"R4AA"],
            rail_slots[b"R4DD"],
            road_slots[b"D4AA"],
            road_slots[b"T4AA"],
        ),
        "types-reordered",
    )

    # 2. Missing + subtype mismatch: [types-missing.grf] -> R4AA->R4CC, R4DD->0, D4AA->0, T4AA->1.
    missing_sav = runner.folder / "missing-input.sav"
    missing_sav.write_bytes(
        savegame.set_newgrfs(base_raw, type_grf_rows(("types-missing.grf",)))
    )
    _, saves_missing = runner.run(
        "types-missing",
        {
            "name": scenario["name"],
            "kind": "save",
            "save": str(missing_sav),
            "ticks": 1,
            "engine_grfs": {"types-missing.grf": grfs["types-missing.grf"]},
            "settings": {"gui": {"newgrf_developer_tools": "true"}},
            "engine_scripts": {
                "engines.scr": [
                    "script <run>/dump.log",
                    "dump_info railtypes",
                    "dump_info roadtypes",
                    "script",
                ]
            },
            "console": ["exec engines.scr"],
        },
        expect_dump=True,
    )
    missing_rail = _label_slots(saves_missing["reference"], "RAIL")
    _check_type_conversion(
        saves_missing["reference"],
        (missing_rail[b"R4CC"], 0, 0, 1),
        "types-missing",
    )

    # 3 & 4. Exhaustion ([types-a, types-b, types-mismatch, types-full]) followed by
    # in-process load of [types-a, types-b] so ResetRailTypes/ResetRoadTypes clears X000/Y000.
    reset_sav = runner.folder / "reset-target.sav"
    reset_sav.write_bytes(
        savegame.set_newgrfs(
            savegame.uncompressed(normalized.read_bytes()),
            type_grf_rows(("types-a.grf", "types-b.grf")),
        )
    )
    exhaust_runs, saves_reset = runner.run(
        "types-exhaust-and-reset",
        {
            "name": scenario["name"],
            "kind": "generate",
            "seed": 472,
            "map_log2": 6,
            "land_generator": 0,
            "ticks": 2400,
            "engine_grfs": {
                k: grfs[k]
                for k in (
                    "types-a.grf",
                    "types-b.grf",
                    "types-mismatch.grf",
                    "types-full.grf",
                )
            },
            "engine_extra_saves": {"reset-target.sav": reset_sav},
            "settings": {
                "gui": {
                    "newgrf_developer_tools": "true",
                    "smooth_scroll": "false",
                },
                "newgrf": {
                    "types-a.grf": "",
                    "types-b.grf": "",
                    "types-mismatch.grf": "",
                    "types-full.grf": "",
                },
            },
            "engine_scripts": {
                "scripts/autoexec.scr": [
                    "script <run>/dump.log",
                    'alias next "schedule on-next-calendar-month scripts/step1.scr"',
                ],
                "scripts/game_start.scr": ["next"],
                "scripts/step1.scr": [
                    "dump_info railtypes",
                    "dump_info roadtypes",
                    "echo ---AFTER-RESET---",
                    'alias next "exec scripts/step2.scr"',
                    "load reset-target",
                ],
                "scripts/step2.scr": [
                    "dump_info railtypes",
                    "dump_info roadtypes",
                    "script",
                    'alias next ""',
                ],
            },
        },
        expect_dump=True,
    )
    dump_text = "\n".join(_read_script_log(exhaust_runs["reference"]))
    before_reset, _, after_reset = dump_text.partition("---AFTER-RESET---")
    if "X000" not in before_reset or "Y000" not in before_reset:
        raise RuntimeError("types-exhaust: X000/Y000 missing before reset")
    if "Tram T4AA" not in before_reset:
        raise RuntimeError("types-exhaust: Tram T4AA missing before reset")
    if "R4AA" not in after_reset or "D4AA" not in after_reset:
        raise RuntimeError("types-reset: post-reset dump_info did not run")
    if "X000" in after_reset or "Y000" in after_reset:
        raise RuntimeError("types-reset: X000/Y000 leaked past reset")
    reset_rails = _label_slots(saves_reset["reference"], "RAIL")
    reset_roads = _label_slots(saves_reset["reference"], "ROTT")
    if b"X000" in reset_rails or b"Y000" in reset_roads:
        raise RuntimeError("types-reset: exhausted labels persisted in save")
    if b"R4AA" not in reset_rails or b"D4AA" not in reset_roads:
        raise RuntimeError("types-reset: types-a labels not restored after reset")

    core.findings(runner.result)["engines_types_reload"] = {
        "reordered_slots": (
            rail_slots[b"R4AA"],
            road_slots[b"D4AA"],
            road_slots[b"T4AA"],
        ),
        "missing_r4cc_slot": missing_rail[b"R4CC"],
    }
    return scenario


def _prepare_reliability_live(scenario: Scenario, runner: _PairRunner) -> Scenario:
    rel_grf = {"reliability.grf": _reliability_grf()}
    parent_key = (GRFID_RELIABILITY, 0, 301)
    variant_key = (GRFID_RELIABILITY, 0, 300)

    # 1. never_expire_vehicles = false: parent retires, SyncReliability variant matches.
    _, saves_retire = runner.run(
        "reliability-retire",
        {
            **scenario,
            "engine_grfs": rel_grf,
            "settings": {
                "game_creation": {"starting_year": "2005"},
                "vehicle": {
                    "dynamic_engines": "true",
                    "never_expire_vehicles": "false",
                },
                "newgrf": {"reliability.grf": ""},
            },
        },
    )
    eids_r = _engine_ids_by_key(saves_retire["reference"])
    engn_r = savegame.rows(read_save(saves_retire["reference"]), "ENGN")
    parent_r, variant_r = engn_r[eids_r[parent_key]], engn_r[eids_r[variant_key]]
    if (
        parent_r["company_avail"] != 0
        or parent_r["reliability"] != parent_r["reliability_final"]
    ):
        raise RuntimeError(f"reliability-retire: parent did not retire: {parent_r}")
    if (
        variant_r["company_avail"] != 0
        or variant_r["reliability"] != parent_r["reliability"]
    ):
        raise RuntimeError(
            f"reliability-retire: variant did not sync: {variant_r} vs {parent_r}"
        )

    # 2. never_expire_vehicles = true: parent stays available at reliability_max; variant syncs.
    _, saves_keep = runner.run(
        "reliability-never-expire",
        {
            **scenario,
            "engine_grfs": rel_grf,
            "settings": {
                "game_creation": {"starting_year": "2005"},
                "vehicle": {
                    "dynamic_engines": "true",
                    "never_expire_vehicles": "true",
                },
                "newgrf": {"reliability.grf": ""},
            },
        },
    )
    eids_k = _engine_ids_by_key(saves_keep["reference"])
    engn_k = savegame.rows(read_save(saves_keep["reference"]), "ENGN")
    parent_k, variant_k = engn_k[eids_k[parent_key]], engn_k[eids_k[variant_key]]
    if (
        parent_k["company_avail"] == 0
        or parent_k["reliability"] != parent_k["reliability_max"]
    ):
        raise RuntimeError(f"reliability-never-expire: parent expired: {parent_k}")
    if variant_k["reliability"] != parent_k["reliability"]:
        raise RuntimeError(
            f"reliability-never-expire: variant did not sync: {variant_k} vs {parent_k}"
        )

    # 3. Default 2050 aging cutoff: age stays unchanged across the 2050-01 -> 2050-02 boundary.
    cutoff_runs, saves_cutoff = runner.run(
        "reliability-cutoff-2050",
        {
            **scenario,
            "engine_grfs": {"reliability-cutoff.grf": _reliability_cutoff_grf()},
            "settings": {
                "game_creation": {"starting_year": "2050"},
                "vehicle": {"dynamic_engines": "true"},
                "newgrf": {"reliability-cutoff.grf": ""},
            },
            "console": ["save before"],
        },
    )
    before_saves = {
        role: run["dir"] / "save/before.sav" for role, run in cutoff_runs.items()
    }
    if differences := compare_pair(before_saves):
        runner.result["differences"].extend(differences)
        raise RuntimeError(
            f"reliability-cutoff-2050 before saves differ: {differences[0]}"
        )
    before_chunks = read_save(before_saves["reference"])
    after_chunks = read_save(saves_cutoff["reference"])
    date_before = int(savegame.rows(before_chunks, "DATE")[0]["date"])
    date_after = int(savegame.rows(after_chunks, "DATE")[0]["date"])
    if date_after - date_before < 31:
        raise RuntimeError(
            f"reliability-cutoff-2050: did not cross month boundary ({date_before} -> {date_after})"
        )
    cutoff_id = _engine_ids_by_key(saves_cutoff["reference"])[(GRFID_CUTOFF, 0, 300)]
    age_before = savegame.rows(before_chunks, "ENGN")[cutoff_id]["age"]
    age_after = savegame.rows(after_chunks, "ENGN")[cutoff_id]["age"]
    if age_after != age_before:
        raise RuntimeError(
            f"reliability-cutoff-2050: age incremented past 2050 ({age_before} -> {age_after})"
        )

    core.findings(runner.result)["engines_reliability_live"] = {
        "retired_reliability": parent_r["reliability"],
        "never_expire_reliability": parent_k["reliability"],
        "cutoff_age": age_after,
    }
    return scenario


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    runner = _PairRunner(job, job.out / scenario["name"] / "input", result)
    variant = scenario["engines"]
    if variant == "loading-reload":
        return _prepare_loading_reload(scenario, runner)
    if variant == "types-reload":
        return _prepare_types_reload(scenario, runner)
    return _prepare_reliability_live(scenario, runner)
