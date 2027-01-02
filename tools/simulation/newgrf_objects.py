"""First-party NewGRF objects (GRF v8 and v7) for `gui-landscape-limits`,
`gui-object-callbacks`, and `gui-animation-lifecycle` (`gui.py`, #1774).

Two files exercise every object callback, resolver variable, parent town PSA write/readonly
boundary, animated-tile trigger, and GRF v7/v8 semantic difference without C++ adapters:

- `newgrf-objects-v8.grf` (`OBV8`, GRF v8):
  - local 0 `Autoremove2x2`: 2x2 `ObjectFlag::Autoremove` (terraforming hits two-pass/indirect clear)
  - local 1 `CallbackV8`: 2x2 animated (`Animation | AnimRandomBits`, 4 views, triggers `Built | TileLoop`),
    `SlopeCheck` (invokes `0x7E` construction-variable procedure, probes readonly parent PSA slot 2,
    rejects sloped tiles; view 2 checks `var 0x60(0) == 3` on north tile `var 0x18 == 0` so building
    over an autoremove `WaterBeacon` under a bridge proves `SlopeCheck` runs before clear and reaches
    the bridge guard), randomized `Colour` (`0xA4`/`0xA5`),
    `Autoslope` (allow on view 0, disable on view 1), `AnimationSpeed`, `AnimationNextFrame`, and
    `AnimationTrigger` (`Built` stores full 32-bit `var 0x10` per tile offset into parent town PSA
    slots `10..13` and writes `0x430` to slot 2; `TileLoop` invokes live-variable `0x7E` procedure
    and stores its folded checksum into parent town PSA slot 3)
  - local 2 `NorthAnimV8`: 2x2 animated (`Animation`, trigger `TileLoopNorth` only — single-tile
    `TileLoop` disabled) storing full 32-bit `var 0x10` per tile into parent town PSA slots `14..17`
  - local 3 `WaterBeacon`: 1x1 `BuiltOnWater | Animation | AllowUnderBridge | Autoremove`, animated
    on build, for water-class restoration, under-bridge auto-clear, and animation lifecycle tests
- `newgrf-objects-v7.grf` (`OBV7`, GRF v7):
  - local 0 `CallbackV7`: 1x1 GRF v7 `SlopeCheck` requiring flat slope (`var 0x41`) and GRF v7
    pixel-height encoding `(var 0x62(0) >> 16) & 0xFF == 8` on height-1 terrain (v8 would yield `1`),
    returning `0` (v7 inverted bit 10 = accept) or `1` (reject)
"""

from collections.abc import Mapping, Sequence
from pathlib import Path

from . import savegame
from .newgrf_drawing import (
    ADD,
    CONSTANT,
    GLOBAL,
    RESULT,
    STORE,
    File,
    install_file,
    md5sum,
    texts,
)
from .newgrf_loading import (
    Real,
    change,
    dword,
    grf,
    grf_property,
    info,
    sprite_binding,
    word,
)
from .newgrf_pickers import BADGES, OBJECTS, badge_list, tile

GRFID_V8 = b"OBV8"
GRFID_V7 = b"OBV7"
FILENAME_V8 = "newgrf-objects-v8.grf"
FILENAME_V7 = "newgrf-objects-v7.grf"

# DeterministicSpriteGroupAdjustOperation values beyond newgrf_drawing's subset.
OR = 0x0C
XOR = 0x0D
STOP = 0x10  # DSGA_OP_STOP: store last_value into persistent storage slot.

# Variables and callbacks.
CALLBACK, PARAM1, PARAM2 = 0x0C, 0x10, 0x18
CB_SLOPE = 0x157
CB_ANIM_NEXT = 0x158
CB_ANIM_TRIGGER = 0x159
CB_ANIM_SPEED = 0x15A
CB_COLOUR = 0x15B
CB_AUTOSLOPE = 0x15D
IS_RESULT = 0x8000

# ObjectFlags bits.
FLAG_AUTOREMOVE = 1 << 2
FLAG_BUILT_ON_WATER = 1 << 3
FLAG_ANIMATION = 1 << 6
FLAG_ALLOW_UNDER_BRIDGE = 1 << 11
FLAG_ANIM_RANDOM_BITS = 1 << 12

# ObjectCallbackMask bits.
MASK_SLOPE = 1 << 0
MASK_ANIM_NEXT = 1 << 1
MASK_ANIM_SPEED = 1 << 2
MASK_COLOUR = 1 << 3
MASK_AUTOSLOPE = 1 << 5

# ObjectAnimationTrigger bits.
TRIG_BUILT = 1 << 0
TRIG_TILE_LOOP = 1 << 1
TRIG_TILE_LOOP_NORTH = 1 << 2

# PSA slots written in the parent town's persistent storage for `OBV8`.
PSA_WRITABLE_SLOT = 2
PSA_WRITABLE_VALUE = 0x430
PSA_READONLY_ATTEMPT = 0x431
PSA_LIVE_HASH_SLOT = 3
PSA_BUILT_SLOTS = (10, 11, 12, 13)
PSA_NORTH_SLOTS = (14, 15, 16, 17)

BADGE_ROWS = (
    (b"obj", b"Obj"),
    (b"obj/test", b"Test"),
)

V8_TEXTS = (
    b"Test objects",
    b"Auto 2x2",
    b"Callback V8",
    b"North Anim V8",
    b"Water Beacon",
)
V7_TEXTS = (
    b"V7 objects",
    b"Callback V7",
)

# Each term is (op, var, param_or_None, shift, mask). `param` is emitted when var is 0x60..0x7F.
Term = tuple[int, int, int | None, int, int]


def var_adjusts(*terms: Term) -> bytes:
    encoded = bytearray()
    for index, (op, var, param, shift, mask) in enumerate(terms):
        if index > 0:
            encoded.append(op)
        encoded.append(var)
        if 0x60 <= var <= 0x7F:
            assert param is not None, f"var {var:#x} requires a parameter byte"
            encoded.append(param)
        more = 0x20 if index + 1 < len(terms) else 0
        encoded.append(shift | more)
        encoded.extend(dword(mask))
    return bytes(encoded)


def _dsg_bytes(
    kind: int,
    feature: int,
    setid: int,
    terms: Sequence[Term],
    ranges_and_default: tuple[Mapping[int, int], int],
) -> bytes:
    groups, default = ranges_and_default
    ranges = groups if groups else {0: default}
    return (
        bytes((2, feature, setid, kind))
        + var_adjusts(*terms)
        + bytes((len(ranges),))
        + b"".join(word(g) + dword(v) + dword(v) for v, g in ranges.items())
        + word(default)
    )


def dsg(
    feature: int,
    setid: int,
    terms: Sequence[Term],
    groups: Mapping[int, int],
    default: int,
) -> bytes:
    """Action 2 self-scope dword DeterministicSpriteGroup (`0x89`)."""
    return _dsg_bytes(0x89, feature, setid, terms, (groups, default))


def parent_dsg(
    feature: int,
    setid: int,
    terms: Sequence[Term],
    groups: Mapping[int, int],
    default: int,
) -> bytes:
    """Action 2 parent-scope dword DeterministicSpriteGroup (`0x8A`)."""
    return _dsg_bytes(0x8A, feature, setid, terms, (groups, default))


def random_self(feature: int, setid: int, groups: Sequence[int]) -> bytes:
    """Action 2 self-scope RandomizedSpriteGroup (`0x80`, triggers=0, lowest_randbit=0)."""
    return bytes((2, feature, setid, 0x80, 0, 0, len(groups))) + b"".join(
        word(g) for g in groups
    )


def _define_object(
    file: File,
    local: int,
    header: tuple[bytes, int, int],
    props: Mapping[int, bytes],
) -> None:
    label, class_str, name_str = header
    base: list[tuple[int, bytes]] = [
        (0x08, label),
        (0x09, word(class_str)),
        (0x0A, word(name_str)),
        (0x0B, b"\x0f"),  # All climates.
        (0x0D, b"\x01"),  # Build cost multiplier.
        *props.items(),
    ]
    for prop, value in base:
        file.add(grf_property(OBJECTS, local, prop, value))


def _badges(file: File) -> None:
    table = b"".join(label + b"\0" for label, _ in BADGE_ROWS)
    file.add(change(GLOBAL, 0, len(BADGE_ROWS), [(0x18, table)]))
    file.add(change(BADGES, 0, len(BADGE_ROWS), [(0x08, table)]))
    for local, (_, name) in enumerate(BADGE_ROWS):
        file.add(bytes((4, BADGES, 0x7F, 1, local)) + name + b"\0")
    file.add(
        bytes((1, BADGES, 1, 1)),
        Real(0x2F, 9, 8),
        bytes((2, BADGES, 0, 1, 0)) + word(0),
    )
    file.add(sprite_binding(BADGES, [1], [], 0))


def objects_v8() -> bytes:
    file = File([info(GRFID_V8)])
    file.add(texts(0xD000, *V8_TEXTS))
    _badges(file)

    # Local 0: Autoremove2x2.
    _define_object(
        file,
        0,
        (b"OB8C", 0xD000, 0xD001),
        {
            0x0C: b"\x22",
            0x10: word(FLAG_AUTOREMOVE),
            0x17: b"\x01",
        },
    )
    # Local 1: CallbackV8.
    _define_object(
        file,
        1,
        (b"OB8C", 0xD000, 0xD002),
        {
            0x0C: b"\x22",
            0x10: word(FLAG_ANIMATION | FLAG_ANIM_RANDOM_BITS),
            0x11: bytes((4, 1)),  # 4 frames, AnimationStatus::Looping.
            0x12: b"\x01",
            0x13: word(TRIG_BUILT | TRIG_TILE_LOOP),
            0x15: word(
                MASK_SLOPE
                | MASK_ANIM_NEXT
                | MASK_ANIM_SPEED
                | MASK_COLOUR
                | MASK_AUTOSLOPE
            ),
            0x17: b"\x04",
            0x19: badge_list(1),
        },
    )
    # Local 2: NorthAnimV8 (TileLoopNorth ONLY; single-tile TileLoop disabled).
    _define_object(
        file,
        2,
        (b"OB8C", 0xD000, 0xD003),
        {
            0x0C: b"\x22",
            0x10: word(FLAG_ANIMATION),
            0x11: bytes((4, 1)),
            0x12: b"\x02",
            0x13: word(TRIG_TILE_LOOP_NORTH),
            0x17: b"\x01",
        },
    )
    # Local 3: WaterBeacon (AllowUnderBridge height 1 + Autoremove so overbuilding under a height-2
    # bridge passes Auto clear-test, runs SlopeCheck, and reaches the bridge guard).
    _define_object(
        file,
        3,
        (b"OB8C", 0xD000, 0xD004),
        {
            0x0C: b"\x11",
            0x10: word(
                FLAG_BUILT_ON_WATER
                | FLAG_ANIMATION
                | FLAG_ALLOW_UNDER_BRIDGE
                | FLAG_AUTOREMOVE
            ),
            0x11: bytes((4, 1)),
            0x12: b"\x01",
            0x13: word(TRIG_BUILT),
            0x16: b"\x01",
            0x17: b"\x01",
        },
    )

    # Base tile sprite layouts (setids 0..3).
    for setid, building in enumerate((0x58F, 0x5A6, 0x5B0, 0x5C4)):
        file.add(tile(OBJECTS, setid, building))

    # Local 0: Autoremove2x2 -> layout 0.
    file.add(sprite_binding(OBJECTS, [0], [], 0))

    # SetID 10: construction-safe procedure querying 0x41, 0x42, 0x44..0x46, 0x48,
    # 0x60, 0x62, 0x64 (5 reg 0x100 filters), and 0x7A (badges 0 and 1); stores folded
    # value in temp reg 2 and returns 0x77.
    v8_id = int.from_bytes(GRFID_V8, "little")
    v7_id = int.from_bytes(GRFID_V7, "little")
    proc_construction: list[Term] = [
        (ADD, 0x41, None, 0, 0xFFFFFFFF),
        (XOR, 0x42, None, 0, 0xFFFFFFFF),
        (XOR, 0x44, None, 0, 0xFFFFFFFF),
        (XOR, 0x45, None, 0, 0xFFFFFFFF),
        (XOR, 0x46, None, 0, 0xFFFFFFFF),
        (XOR, 0x48, None, 0, 0xFFFFFFFF),
        (XOR, 0x60, 0x00, 0, 0xFFFFFFFF),
        (XOR, 0x62, 0x01, 0, 0xFFFFFFFF),
        (XOR, 0x7A, 0x00, 0, 0xFFFFFFFF),
        (XOR, 0x7A, 0x01, 0, 0xFFFFFFFF),
        (STORE, CONSTANT, None, 0, 2),
    ]
    for grfid, local_param in (
        (0, 0),
        (0xFFFFFFFF, 1),
        (v8_id, 1),
        (v7_id, 0),
        (0x87654321, 1),
    ):
        proc_construction += [
            (RESULT, CONSTANT, None, 0, grfid),
            (STORE, CONSTANT, None, 0, 0x100),
            (RESULT, 0x7D, 2, 0, 0xFFFFFFFF),
            (XOR, 0x64, local_param, 0, 0xFFFFFFFF),
            (STORE, CONSTANT, None, 0, 2),
        ]
    file.add(dsg(OBJECTS, 10, proc_construction, {}, IS_RESULT | 0x77))

    # SetID 11: live-object procedure invoking 0x7E(10) plus live-only vars 0x40, 0x43, 0x47,
    # 0x61(0), 0x63(0); folds into temp reg 2 (with bit 0 forced to 1 so stored PSA is nonzero).
    proc_live: list[Term] = [
        (ADD, 0x7E, 10, 0, 0xFFFFFFFF),
        (XOR, 0x7D, 2, 0, 0xFFFFFFFF),
        (XOR, 0x40, None, 0, 0xFFFFFFFF),
        (XOR, 0x43, None, 0, 0xFFFFFFFF),
        (XOR, 0x47, None, 0, 0xFFFFFFFF),
        (XOR, 0x61, 0x00, 0, 0xFFFFFFFF),
        (XOR, 0x63, 0x00, 0, 0xFFFFFFFF),
        (OR, CONSTANT, None, 0, 1),
        (STORE, CONSTANT, None, 0, 2),
    ]
    file.add(dsg(OBJECTS, 11, proc_live, {}, IS_RESULT | 0x78))

    # SetID 12 (parent scope): attempts to write PSA_READONLY_ATTEMPT into slot 2 during
    # SlopeCheck (readonly -> must NOT overwrite 0x430 written on live object).
    file.add(
        parent_dsg(
            OBJECTS,
            12,
            [
                (ADD, CONSTANT, None, 0, 0xFFFFFFFF),
                (STORE, CONSTANT, None, 0, 0x100),
                (RESULT, CONSTANT, None, 0, PSA_READONLY_ATTEMPT),
                (STOP, CONSTANT, None, 0, PSA_WRITABLE_SLOT),
            ],
            {},
            IS_RESULT | 0x400,
        )
    )
    # SetID 13: view 2 north-tile SlopeCheck — accept ONLY if var 0x60(0) == 3 (WaterBeacon still
    # intact under the bridge, proving SlopeCheck fires before clear).
    file.add(
        dsg(
            OBJECTS,
            13,
            [(ADD, 0x60, 0x00, 0, 0xFFFF)],
            {3: 12},
            IS_RESULT | 0x401,
        )
    )
    # SetID 19: view 2 SlopeCheck dispatch by relative footprint offset `var 0x18`
    # (`TileY(diff) << 4 | TileX(diff)`): north tile 0x00 checks WaterBeacon via SetID 13,
    # other footprint tiles accept so the command reaches the bridge guard.
    file.add(
        dsg(
            OBJECTS,
            19,
            [(ADD, PARAM2, None, 0, 0xFF)],
            {0x00: 13},
            IS_RESULT | 0x400,
        )
    )
    # SetID 14: normal views SlopeCheck — invoke 0x7E(10), accept flat slope (0), reject sloped.
    file.add(
        dsg(
            OBJECTS,
            14,
            [
                (ADD, 0x7E, 10, 0, 0xFFFFFFFF),
                (RESULT, 0x41, None, 8, 0x1F),
            ],
            {0: 12},
            IS_RESULT | 0x401,
        )
    )
    # SetID 15: SlopeCheck dispatch by view (`var 0x48`).
    file.add(dsg(OBJECTS, 15, [(ADD, 0x48, None, 0, 0xFF)], {2: 19}, 14))

    # SetID 16: randomized colour (`0xA4` / `0xA5`).
    file.add(random_self(OBJECTS, 16, (IS_RESULT | 0xA4, IS_RESULT | 0xA5)))

    # SetID 17: Autoslope — allow (`0`) on view 0, disable (`1`) on view 1.
    file.add(
        dsg(
            OBJECTS,
            17,
            [(ADD, 0x48, None, 0, 0xFF)],
            {1: IS_RESULT | 1},
            IS_RESULT | 0,
        )
    )

    # SetID 18: AnimationNextFrame — reads var 0x10 (AnimRandomBits) and cycles frame 0..3.
    file.add(
        dsg(
            OBJECTS,
            18,
            [
                (ADD, PARAM1, None, 0, 0xFFFFFFFF),
                (RESULT, 0x43, None, 0, 0xFF),
            ],
            {0: IS_RESULT | 1, 1: IS_RESULT | 2, 2: IS_RESULT | 3},
            IS_RESULT | 0,
        )
    )

    # SetIDs 20..23 (parent scope): Built trigger stores full 32-bit var 0x10 into PSA
    # slots 10..13 and writes PSA_WRITABLE_VALUE (0x430) into slot 2, reading it via 0x7C.
    for index, slot in enumerate(PSA_BUILT_SLOTS):
        file.add(
            parent_dsg(
                OBJECTS,
                20 + index,
                [
                    (ADD, CONSTANT, None, 0, 0xFFFFFFFF),
                    (STORE, CONSTANT, None, 0, 0x100),
                    (RESULT, PARAM1, None, 0, 0xFFFFFFFF),
                    (STOP, CONSTANT, None, 0, slot),
                    (RESULT, CONSTANT, None, 0, PSA_WRITABLE_VALUE),
                    (STOP, CONSTANT, None, 0, PSA_WRITABLE_SLOT),
                    (RESULT, 0x7C, PSA_WRITABLE_SLOT, 0, 0xFFFFFFFF),
                ],
                {},
                IS_RESULT | 1,
            )
        )
    # SetID 24: Built dispatch by 2x2 tile offset `var 0x40 & 0x101`.
    file.add(
        dsg(
            OBJECTS,
            24,
            [(ADD, 0x40, None, 0, 0x101)],
            {0x000: 20, 0x001: 21, 0x100: 22, 0x101: 23},
            IS_RESULT | 1,
        )
    )

    # SetID 25 (parent scope): store live-variable checksum from temp reg 2 into PSA slot 3.
    file.add(
        parent_dsg(
            OBJECTS,
            25,
            [
                (ADD, CONSTANT, None, 0, 0xFFFFFFFF),
                (STORE, CONSTANT, None, 0, 0x100),
                (RESULT, 0x7D, 2, 0, 0xFFFFFFFF),
                (STOP, CONSTANT, None, 0, PSA_LIVE_HASH_SLOT),
            ],
            {},
            IS_RESULT | 2,
        )
    )
    # SetID 26: TileLoop handler invokes live procedure 0x7E(11), then stores PSA slot 3.
    file.add(dsg(OBJECTS, 26, [(ADD, 0x7E, 11, 0, 0xFFFFFFFF)], {}, 25))

    # SetID 27: AnimationTrigger dispatch (`var 0x18`: 0=Built, 1=TileLoop).
    file.add(
        dsg(
            OBJECTS,
            27,
            [(ADD, PARAM2, None, 0, 0xFF)],
            {0: 24, 1: 26},
            IS_RESULT | 1,
        )
    )

    # SetID 28: CallbackV8 root.
    file.add(
        dsg(
            OBJECTS,
            28,
            [(ADD, CALLBACK, None, 0, 0xFFFF)],
            {
                CB_SLOPE: 15,
                CB_ANIM_NEXT: 18,
                CB_ANIM_TRIGGER: 27,
                CB_ANIM_SPEED: IS_RESULT | 1,
                CB_COLOUR: 16,
                CB_AUTOSLOPE: 17,
            },
            1,
        )
    )
    file.add(sprite_binding(OBJECTS, [1], [(0xFF, 28)], 28))

    # Local 2: NorthAnimV8 — stores full 32-bit var 0x10 per tile on TileLoopNorth into PSA 14..17.
    for index, slot in enumerate(PSA_NORTH_SLOTS):
        file.add(
            parent_dsg(
                OBJECTS,
                30 + index,
                [
                    (ADD, CONSTANT, None, 0, 0xFFFFFFFF),
                    (STORE, CONSTANT, None, 0, 0x100),
                    (RESULT, PARAM1, None, 0, 0xFFFFFFFF),
                    (STOP, CONSTANT, None, 0, slot),
                ],
                {},
                IS_RESULT | 1,
            )
        )
    file.add(
        dsg(
            OBJECTS,
            34,
            [(ADD, 0x40, None, 0, 0x101)],
            {0x000: 30, 0x001: 31, 0x100: 32, 0x101: 33},
            IS_RESULT | 1,
        )
    )
    file.add(
        dsg(OBJECTS, 35, [(ADD, CALLBACK, None, 0, 0xFFFF)], {CB_ANIM_TRIGGER: 34}, 2)
    )
    file.add(sprite_binding(OBJECTS, [2], [], 35))

    # Local 3: WaterBeacon — animated on build.
    file.add(
        dsg(
            OBJECTS,
            36,
            [(ADD, CALLBACK, None, 0, 0xFFFF)],
            {CB_ANIM_TRIGGER: IS_RESULT | 1},
            3,
        )
    )
    file.add(sprite_binding(OBJECTS, [3], [], 36))

    return grf(file.actions, 2)


def objects_v7() -> bytes:
    # Action 8 with GRF version 7 (so CBID_OBJECT_LAND_SLOPE_CHECK inverts bit 10 and var 0x62 uses v7).
    v7_info = bytes((8, 7)) + GRFID_V7 + b"V7 Object fixture\0Object test\0"
    file = File([v7_info])
    file.add(texts(0xD000, *V7_TEXTS))
    _define_object(
        file,
        0,
        (b"OB7C", 0xD000, 0xD001),
        {
            0x0C: b"\x11",
            0x15: word(MASK_SLOPE),
            0x17: b"\x01",
        },
    )
    file.add(tile(OBJECTS, 0, 0x5C4))
    # SetID 3: require GRF v7 pixel height encoding `(var 0x62(0) >> 16) & 0xFF == 8` on height-1
    # terrain (GRF v8 divides by TILE_HEIGHT=8 and yields 1, which fails with 0xFF01).
    file.add(
        dsg(
            OBJECTS,
            3,
            [(ADD, 0x62, 0x00, 16, 0xFF)],
            {8: 0xFF00},
            0xFF01,
        )
    )
    # SetID 1: reject sloped tiles (`var 0x41 >> 8 & 0x1F != 0`), else verify v7 var 0x62 via SetID 3.
    file.add(
        dsg(
            OBJECTS,
            1,
            [(ADD, 0x41, None, 8, 0x1F)],
            {0: 3},
            0xFF01,
        )
    )
    file.add(dsg(OBJECTS, 2, [(ADD, CALLBACK, None, 0, 0xFFFF)], {CB_SLOPE: 1}, 0))
    file.add(sprite_binding(OBJECTS, [0], [], 2))
    return grf(file.actions, 2)


def objects_save(save: Path, folder: Path) -> Path:
    """Attach both GRF v8 (`OBV8`) and GRF v7 (`OBV7`) object NewGRFs to `save`."""
    rows = [
        savegame.NewGRFRow(FILENAME_V8, GRFID_V8, md5sum(objects_v8())),
        savegame.NewGRFRow(FILENAME_V7, GRFID_V7, md5sum(objects_v7())),
    ]
    target = folder / "objects.sav"
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), rows))
    return target


def install_objects(run_dir: Path) -> None:
    install_file(run_dir, FILENAME_V8, objects_v8())
    install_file(run_dir, FILENAME_V7, objects_v7())
