"""First-party NewGRF builders and RNG helpers for random-draw coverage scenarios (#1039)."""

from .drawn_houses import IS_RESULT, NEW_HOUSE_OFFSET, by_callback, with_registers
from .newgrf_drawing import ADD, FAILED, File, adjusts, choice, install_file, md5sum
from .newgrf_loading import change, dword, grf, grf_property, info, sprite_binding

GLOBAL, HOUSES, INDUSTRIES = 8, 7, 10

INDUSTRY_GRFID = b"IC39"
INDUSTRY_FILENAME = "newgrf-industry-callbacks.grf"
HOUSE_GRFID = b"HC39"
HOUSE_FILENAME = "newgrf-house-watched.grf"

CBID_MONTHLY_PROD_CHANGE = 0x35
CBID_SPECIAL_EFFECT = 0x3B
CBID_WATCHED_CARGO = 0x148
CBID_PROD_CHANGE_BUILD = 0x15F

# Original Coal Mine tile 8 as a single-tile industry layout.
ONE_TILE_LAYOUT = b"\x01" + dword(5) + bytes((0, 0, 8, 0, 0x80))

INDUSTRY_COUNT = 17
STANDARD_LOCAL = 3
FIELDS_LOCAL = 15
TREES_LOCAL = 16

# Deterministic post-month-1 prod_level for each monthly callback result (by local ID).
EXPECTED_MONTHLY_LEVELS: dict[int, int] = {
    0: 64,  # 0x1: 128 / 2
    1: 8,  # 0x2: 4 * 2
    2: 0,  # 0x3: closure (remains in INDY during month 2)
    4: 32,  # 0x5: 128 / 4
    5: 16,  # 0x6: 128 / 8
    6: 8,  # 0x7: 128 / 16
    7: 4,  # 0x8: 128 / 32
    8: 16,  # 0x9: 4 * 4
    9: 32,  # 0xA: 4 * 8
    10: 64,  # 0xB: 4 * 16
    11: 128,  # 0xC: 4 * 32
    12: 15,  # 0xD: 16 - 1
    13: 17,  # 0xE: 16 + 1
    14: 42,  # 0xF: register 0x100 byte 2
}

_DIV_RESULTS = frozenset({0x1, 0x5, 0x6, 0x7, 0x8})
_MUL_RESULTS = frozenset({0x2, 0x9, 0xA, 0xB, 0xC})
_MASK32 = 0xFFFFFFFF


def _rotr32(value: int, shift: int) -> int:
    return ((value >> shift) | (value << (32 - shift))) & _MASK32


def _rotl32(value: int, shift: int) -> int:
    return ((value << shift) | (value >> (32 - shift))) & _MASK32


def random_next(state0: int, state1: int) -> tuple[int, int, int]:
    """Exact replica of OpenTTD's Randomizer::Next() (`core/random_func.cpp`)."""
    next0 = (state0 + _rotr32(state1 ^ 0x1234567F, 7) + 1) & _MASK32
    next1 = (_rotr32(state0, 3) - 1) & _MASK32
    return next1, next0, next1


def random_prev(state0: int, state1: int) -> tuple[int, int]:
    """Exact inverse of `random_next`."""
    prev0 = _rotl32((state1 + 1) & _MASK32, 3)
    prev1 = _rotl32((state0 - prev0 - 1) & _MASK32, 7) ^ 0x1234567F
    return prev0, prev1


def random_steps(
    start: tuple[int, int], target: tuple[int, int], limit: int
) -> int | None:
    """Number of `Randomizer::Next()` calls from `start` to `target`, or None if > limit."""
    s0, s1 = start
    for step in range(limit + 1):
        if (s0, s1) == target:
            return step
        _, s0, s1 = random_next(s0, s1)
    return None


def _define_monthly_industry(file: File, local: int) -> None:
    res = local + 1
    build_level = 128 if res in _DIV_RESULTS else 4 if res in _MUL_RESULTS else None
    props: list[tuple[int, bytes]] = [
        (0x08, b"\x00"),  # Substitute Coal Mine.
        (0x0A, ONE_TILE_LAYOUT),
        (0x0B, b"\x01"),  # Extractive.
        (0x16, b"\xff\xff\xff"),  # No conflicting types.
        (0x17, bytes((40 if local == STANDARD_LOCAL else 1,))),
        (0x18, b"\x00"),  # No mid-game random spawns.
        (0x1A, dword(1 << 17)),  # IndustryBehaviour::CanCloseLastInstance.
        (0x21, b"\x20"),  # IndustryCallbackMask::MonthlyProdChange.
        (0x22, bytes((0x40 if build_level is not None else 0,))),  # ProdChangeBuild.
        (0x25, b"\x01\x00"),  # Produced cargo: COAL.
    ]
    for prop, value in props:
        file.add(grf_property(INDUSTRIES, local, prop, value))
    if res == 0xF:
        file.add(
            with_registers(0, {0x100: 42 << 16}, IS_RESULT | 0xF, feature=INDUSTRIES),
            by_callback(1, {CBID_MONTHLY_PROD_CHANGE: 0}, FAILED, feature=INDUSTRIES),
            sprite_binding(INDUSTRIES, [local], [], 1),
        )
    else:
        answers = {CBID_MONTHLY_PROD_CHANGE: IS_RESULT | res}
        if build_level is not None:
            answers[CBID_PROD_CHANGE_BUILD] = IS_RESULT | build_level
        file.add(
            by_callback(0, answers, FAILED, feature=INDUSTRIES),
            sprite_binding(INDUSTRIES, [local], [], 0),
        )


def _define_special_effect_industry(file: File, local: int, active_kind: int) -> None:
    # Black-hole life_type (0x0B = 0) causes ChangeIndustryProduction to return early
    # at industry_cmd.cpp:2919 so smooth economy never raises rate 0 to 1.
    props: list[tuple[int, bytes]] = [
        (0x08, b"\x00"),  # Substitute Coal Mine.
        (0x0A, ONE_TILE_LAYOUT),
        (0x0B, b"\x00"),  # INDUSTRYLIFE_BLACK_HOLE.
        (0x16, b"\xff\xff\xff"),
        (0x17, b"\x03"),
        (0x18, b"\x00"),
        (
            0x1A,
            dword((1 << 0) | (1 << 1) | (1 << 17)),
        ),  # PlantFields|CutTrees|CanCloseLast.
        (0x21, b"\x00"),
        (0x22, b"\x02"),  # IndustryCallbackMask::SpecialEffect.
        (0x25, b"\x01\x00"),  # Produced cargo: COAL.
        (0x27, b"\x01\x00"),  # production_rate = 0.
    ]
    for prop, value in props:
        file.add(grf_property(INDUSTRIES, local, prop, value))
    rand_bool = choice(
        INDUSTRIES,
        0,
        adjusts((ADD, 0x10, 0, 1)),
        {0: IS_RESULT | 0, 1: IS_RESULT | 1},
        IS_RESULT | 0,
    )
    branches = (
        {0: 0, 1: IS_RESULT | 0} if active_kind == 0 else {0: IS_RESULT | 0, 1: 0}
    )
    by_kind = choice(INDUSTRIES, 1, adjusts((ADD, 0x18, 0, 0xFF)), branches, FAILED)
    root = by_callback(2, {CBID_SPECIAL_EFFECT: 1}, FAILED, feature=INDUSTRIES)
    file.add(rand_bool, by_kind, root, sprite_binding(INDUSTRIES, [local], [], 2))


def industry_callbacks_grf() -> bytes:
    """17 custom industries covering monthly results 0x1..0xF and special-effect callbacks."""
    file = File([info(INDUSTRY_GRFID)])
    file.add(change(GLOBAL, 0, 1, [(0x09, b"COAL")]))
    # Disable all 37 original industries so map generation places only this GRF's types.
    file.add(change(INDUSTRIES, 0, 37, [(0x08, b"\xff" * 37)]))
    for local in range(15):
        _define_monthly_industry(file, local)
    _define_special_effect_industry(file, FIELDS_LOCAL, active_kind=0)
    _define_special_effect_industry(file, TREES_LOCAL, active_kind=1)
    return grf(file.actions, 2)


def house_watched_cargo_grf() -> bytes:
    """Single-tile house watching PASS and setting animation frame from callback var 0x18."""
    file = File([info(HOUSE_GRFID)])
    file.add(change(GLOBAL, 0, 1, [(0x09, b"PASS")]))
    for prop, value in (
        (0x08, b"\x06"),  # Substitute house 6.
        (0x1A, bytes((32,))),  # 32 animation frames, non-looping.
        (0x1B, bytes((8,))),  # Animation speed 8.
        (0x20, b"\x01\x00"),  # watched_cargoes: PASS.
        (0x23, b"\x01\x00\x08"),  # Accepts PASS: 8.
    ):
        file.add(grf_property(HOUSES, 0, prop, value))
    # (var 0x18 >> 16) & 0x0F holds the low nibble of the 16-bit Random() draw.
    by_random = choice(
        HOUSES,
        0,
        adjusts((ADD, 0x18, 16, 0x0F)),
        {nibble: IS_RESULT | (1 + nibble) for nibble in range(16)},
        IS_RESULT | 1,
    )
    root = by_callback(1, {CBID_WATCHED_CARGO: 0}, FAILED, feature=HOUSES)
    file.add(by_random, root, sprite_binding(HOUSES, [0], [], 1))
    return grf(file.actions, 2)


__all__ = [
    "EXPECTED_MONTHLY_LEVELS",
    "FIELDS_LOCAL",
    "HOUSE_FILENAME",
    "HOUSE_GRFID",
    "INDUSTRY_COUNT",
    "INDUSTRY_FILENAME",
    "INDUSTRY_GRFID",
    "NEW_HOUSE_OFFSET",
    "STANDARD_LOCAL",
    "TREES_LOCAL",
    "house_watched_cargo_grf",
    "industry_callbacks_grf",
    "install_file",
    "md5sum",
    "random_next",
    "random_prev",
    "random_steps",
]
