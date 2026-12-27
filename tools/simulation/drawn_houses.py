"""Scenes that show how houses are drawn: every row of the original's table, lifts, foundations
and the sprite layouts of NewGRFs (#1447).

A scene is made as those of `drawn_tiles.py`, in the same area of the same save, whose games
stay paused. It places whole buildings, for loading clears a large house with a part missing and
gives a house whose NewGRF lacks it the substitute's type; `drawn_tiles.check` sees both.
`cases` names what each tile shows, and a scene stops if a case that it claims is missing.

`draw-tiles-houses` has the original's houses. `draw-tiles-houses-newgrf` has those of the
first-party file `newgrf()`, each on every second column so that no house hides one behind it,
and is drawn again with transparent and with invisible houses. `gui-house-picker` (`gui.py`)
shows houses of `picker_newgrf()` in the window.
"""

import functools
import itertools
import struct
from collections import Counter
from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence
from pathlib import Path
from typing import Any, NamedTuple

from . import core, drawing, drawn_tiles, newgrf_drawing, savegame
from .drawn_tiles import COLUMNS, ROWS, SAVE, WIDTH, Case, Scenario, Scene
from .newgrf_drawing import (
    ADD,
    CONSTANT,
    FIRST_COLOUR,
    PALETTE_RECOLOUR_START,
    RESULT,
    SECOND_COLOUR,
    STORE,
    File,
    adjusts,
    choice,
    hashed,
)
from .newgrf_loading import (
    Real,
    grf,
    grf_property,
    info,
    sprite_binding,
    word,
)
from .tile_rules import STEEP

HOUSE = 3  # MP_HOUSE.
NEW_HOUSE_OFFSET = 110
COMPLETED = 3  # TOWN_HOUSE_COMPLETED, the last of the four stages.
STAGES, VARIANTS = range(4), range(4)
TOWNS = 6  # The save has more.

# The tiles of a building from its northern one on, in the order of its house IDs.
Shape = tuple[tuple[int, int], ...]
SINGLE: Shape = ((0, 0),)
WIDE: Shape = ((0, 0), (1, 0))  # BuildingFlag::Size2x1.
DEEP: Shape = ((0, 0), (0, 1))  # BuildingFlag::Size1x2.
SQUARE: Shape = ((0, 0), (0, 1), (1, 0), (1, 1))  # BuildingFlag::Size2x2.
# The original's larger houses by their northern tiles.
LARGE = {
    **dict.fromkeys((74, 76, 87), WIDE),
    **dict.fromkeys((7, 66, 68, 99), DEEP),
    **dict.fromkeys((20, 32, 40), SQUARE),
}
OTHER_PARTS = {first + i for first, s in LARGE.items() for i in range(1, len(s))}
LIFT_HOUSES = (4, 5)  # The large office blocks.
LIFT_POSITIONS = range(37)
SLOPES = range(1, 15)  # Every slope but flat land and the steep ones.


def variant(tile: int) -> int:
    """`TileHash2Bit` of the tile's place."""
    x, y = tile % WIDTH, tile // WIDTH
    return (x ^ x >> 2 ^ y) - (y >> 2) & 3


class Building(NamedTuple):
    """The first house ID of a building, and its tiles."""

    house: int
    shape: Shape = SINGLE

    def parts(self, north: int) -> list[tuple[int, int]]:
        """The house ID and the tile of each part."""
        return [
            (self.house + i, north + dy * WIDTH + dx)
            for i, (dx, dy) in enumerate(self.shape)
        ]


ORIGINALS = tuple(
    Building(house, LARGE.get(house, SINGLE))
    for house in range(NEW_HOUSE_OFFSET)
    if house not in OTHER_PARTS
)


class Site:
    """The free tiles of a scene, and placing buildings on them."""

    def __init__(self, scene: Scene) -> None:
        self.scene = scene
        self.taken: set[int] = set()

    def fits(self, building: Building, north: int) -> bool:
        """Free tiles of the area at one height (`CheckBuildHouseSameZ`), none of them steep."""
        tops = set()
        for _, tile in building.parts(north):
            slope, z = self.scene.slope(tile)
            free = tile % WIDTH in COLUMNS and tile // WIDTH in ROWS
            if not free or tile in self.taken or slope & STEEP:
                return False
            tops.add(z + bool(slope))
        return len(tops) == 1

    def place(
        self,
        building: Building,
        north: int,
        stage: int,
        lift: int | None = None,
        town: int | None = None,
    ) -> None:
        """`MakeHouseTile`, with random bits, an age and an animation frame."""
        rng = self.scene.rng
        for house, tile in building.parts(north):
            done = stage == COMPLETED
            time = rng.randrange(64) if lift is None else lift
            self.scene.put(
                tile,
                {
                    "type": HOUSE,
                    "m1": rng.randrange(256),
                    "m2": rng.randrange(TOWNS) if town is None else town,
                    "m3": done << 7,
                    "m5": rng.randrange(256) if done else stage << 3 | rng.randrange(8),
                    "m6": time << 2,
                    "m7": 0 if house < NEW_HOUSE_OFFSET else rng.randrange(256),
                    "m8": house,
                },
                fixed=True,
            )
            self.taken.add(tile)


def flat(scene: Scene, tile: int) -> bool:
    return scene.slope(tile)[0] == 0


def tiles(rows: Iterable[int]) -> Iterator[int]:
    return (y * WIDTH + x for y in rows for x in COLUMNS)


def every_row(site: Site, rows: range) -> None:
    """Each row of `_town_draw_tile_data`: on every free tile the building and stage of whose
    parts most are new."""
    missing = set(itertools.product(range(NEW_HOUSE_OFFSET), VARIANTS, STAGES))
    for north in tiles(rows):
        best: tuple[float, Building, int] | None = None
        for building in ORIGINALS:
            if not site.fits(building, north):
                continue
            parts = building.parts(north)
            if not all(flat(site.scene, tile) for _, tile in parts):
                continue
            for stage in STAGES:
                new = sum((h, variant(t), stage) in missing for h, t in parts)
                # Of two that waste nothing the larger one, which fits in fewer places.
                score = new / len(parts) + len(parts) / 100
                if new and (best is None or score > best[0]):
                    best = score, building, stage
        if best:
            _, building, stage = best
            site.place(building, north, stage)
            missing -= {(h, variant(t), stage) for h, t in building.parts(north)}
        if not missing:
            return
    raise RuntimeError(f"no place for {len(missing)} rows of the table")


def every_lift(site: Site, rows: range) -> None:
    """Each position of a lift, at the front of the building."""
    places = itertools.product(LIFT_HOUSES, LIFT_POSITIONS)
    for tile, (house, position) in zip(spread(site, rows, True), places, strict=False):
        site.place(Building(house), tile, COMPLETED, lift=position)


def spread(site: Site, rows: range, on_flat: bool) -> Iterator[int]:
    """Free tiles of every second column, whose houses have no other in front of them."""
    for tile in tiles(rows):
        if tile % 2 and site.fits(Building(0), tile):
            if flat(site.scene, tile) == on_flat:
                yield tile


def on_slopes(site: Site, rows: range) -> None:
    """Large houses across slopes, and small ones on the tiles that are left."""
    rng = site.scene.rng
    small = [b for b in ORIGINALS if b.shape == SINGLE]
    large = itertools.cycle(b for b in ORIGINALS if b.shape != SINGLE)
    building = next(large)
    for tile in tiles(rows[::3]):
        sloped = any(not flat(site.scene, t) for _, t in building.parts(tile))
        if sloped and site.fits(building, tile):
            site.place(building, tile, rng.choice(STAGES))
            building = next(large)
    for tile in spread(site, rows, False):
        site.place(rng.choice(small), tile, rng.choice(STAGES))


# The first-party file.

HOUSES = 7  # GrfSpecFeature.
GRFID, FILENAME = b"DH47", "drawn-houses.grf"
PICKER_FILENAME = "picked-houses.grf"
SUBSTITUTE, WIDE_SUBSTITUTE = 6, 74
FAILED = newgrf_drawing.FAILED
IS_RESULT = 0x8000
CALLBACK, STAGE = 0x0C, 0x40  # Variables.
COLOUR_CALLBACK, FOUNDATION_CALLBACK = 0x1E, 0x14E  # CallbackID.
HAS_COLOUR, HAS_FOUNDATION = 1 << 4, 1 << 3  # The callback's bit of its property.
TWO_COLOURS = 1 << 14

# TileLayoutFlags.
DODRAW, SPRITE, PALETTE, CUSTOM_PALETTE = 0x01, 0x02, 0x04, 0x08
BOX_XY, BOX_Z, CHILD_X, CHILD_Y = 0x10, 0x20, 0x10, 0x20
CHILD = 0x80  # The height that makes a sprite a child.

# Sprite sets: a ground and a building of each number of sprites, sets in the colours that
# recolouring replaces, colour maps, and sprites that only a wrong or odd sum reaches.
SIZES = (1, 2, 3, 4, 6)
GROUND = {size: i for i, size in enumerate(SIZES)}
WALLS = {size: 10 + i for i, size in enumerate(SIZES)}
PAINTED_GROUND, PAINTED, SPARE, MAPS = 20, 21, 22, 23
PAINTED_SIZE = 4

ORIGINAL_GROUND, ORIGINAL_WALLS = 0x595, 0x594


class Image(NamedTuple):
    """A sprite of a layout: a set of the file or a sprite of the original."""

    sprite: int
    custom: bool = True
    palette: int = 0
    # The place of its box or its offset, with `CHILD` as the height of a child.
    at: tuple[int, int, int] = (0, 0, 0)
    # Modifiers of `PalSpriteID`, as a NewGRF writes them.
    coloured: bool = False
    transparent: bool = False
    opaque: bool = False
    # TileLayoutFlags, and the register for each in their order.
    flags: int = 0
    registers: tuple[int, ...] = ()

    def head(self, with_flags: bool) -> bytes:
        sprite = self.sprite | self.transparent << 14 | self.coloured << 15
        palette = self.palette | self.opaque << 14 | self.custom << 15
        return word(sprite) + word(palette) + (word(self.flags) if with_flags else b"")

    def box(self) -> bytes:
        place = bytes(value & 0xFF for value in self.at)
        return place if self.at[2] == CHILD else place + bytes((12, 12, 20))


def layout(setid: int, ground: Image, *images: Image) -> bytes:
    """`TileLayoutSpriteGroup`, with flags only if a sprite has some."""
    flags = any(image.flags for image in (ground, *images))
    body = ground.head(flags) + bytes(ground.registers)
    for image in images:
        body += image.head(flags) + image.box() + bytes(image.registers)
    return bytes((2, HOUSES, setid, len(images) | flags << 6)) + body


def with_registers(setid: int, values: Mapping[int, int], group: int) -> bytes:
    """A group behind stores to registers."""
    terms: list[tuple[int, int, int, int]] = []
    for register, value in values.items():
        terms.append((RESULT if terms else ADD, CONSTANT, 0, value & 0xFFFFFFFF))
        terms.append((STORE, CONSTANT, 0, register))
    return choice(HOUSES, setid, adjusts(*terms), {0: group}, group)


def by_callback(setid: int, answers: Mapping[int, int], picture: int) -> bytes:
    terms = adjusts((ADD, CALLBACK, 0, 0xFFFF))
    return choice(HOUSES, setid, terms, answers, picture)


def in_parent(group: bytes) -> bytes:
    """The deterministic group over the parent scope, which is the town."""
    return group[:3] + b"\x8a" + group[4:]


def random_group(setid: int, first_bit: int, groups: Sequence[int]) -> bytes:
    chosen = b"".join(map(word, groups))
    return bytes((2, HOUSES, setid, 0x80, 0, first_bit, len(groups))) + chosen


def sprite_sets(file: File) -> None:
    """Every set by the extended form of Action 1, which gives each a size of its own. The
    colour goes through the fixed part of the palette, and the size has other periods."""
    drawn = itertools.count()

    def add(number: int, sprites: Iterable[Real | bytes]) -> None:
        listed = list(sprites)
        file.add(bytes((1, HOUSES, 0, number, 1, len(listed))), *listed)

    def ground(painted: bool = False) -> Real:
        n = next(drawn)
        size = (34 + n % 9 * 2, 11 + n % 5)
        return block(n, painted, size, (-17 - n % 9, 8))

    def walls(painted: bool = False) -> Real:
        n = next(drawn)
        return block(n, painted, (9 + n % 11, 13 + n % 7), (-6, -14 - n % 7))

    def block(
        n: int, painted: bool, size: tuple[int, int], at: tuple[int, int]
    ) -> Real:
        if painted:
            return Real(FIRST_COLOUR + n % 8, *size, *at, other=SECOND_COLOUR + n % 8)
        return Real(1 + n * 7 % 0xC5, *size, *at)

    for size, number in GROUND.items():
        add(number, (ground() for _ in range(size)))
    for size, number in WALLS.items():
        add(number, (walls() for _ in range(size)))
    add(PAINTED_GROUND, (ground(painted=True) for _ in range(PAINTED_SIZE)))
    add(PAINTED, (walls(painted=True) for _ in range(PAINTED_SIZE)))
    # The quirk of a custom palette adds up to six to the sprite of the set before these.
    add(SPARE, (walls() for _ in range(8)))
    # A map turns each colour but the transparent one into another. The first byte says that it
    # is one.
    for size, number in ((PAINTED_SIZE, MAPS), (1, MAPS + 1)):
        add(
            number,
            (
                bytes((0, 0)) + bytes((c + 23 * (n + 1)) % 0xC5 + 1 for c in range(255))
                for n in range(size)
            ),
        )


class Kind(NamedTuple):
    """A house of the file: its groups, of which the last is the root, and what else it has."""

    groups: tuple[bytes, ...] = ()
    root: int | None = 0
    # The group before the house exists, if it has one of its own.
    purchase: int | None = None
    colour: bool = False
    foundation: bool = False
    overrides: int | None = None
    wide: bool = False
    # Whether it is also drawn on slopes.
    sloped: bool = False


def plain(size: int = 4, setid: int = 0) -> bytes:
    return layout(setid, Image(GROUND[size]), Image(WALLS[size]))


def child(sprite: int, x: int, y: int) -> Image:
    return Image(sprite, at=(x, y, CHILD))


def registered(values: Mapping[int, int], ground: Image, *images: Image) -> Kind:
    return Kind((layout(0, ground, *images), with_registers(1, values, 0)), 1)


painted_ground = functools.partial(Image, PAINTED_GROUND, coloured=True)
painted_walls = functools.partial(Image, PAINTED, coloured=True)


def coloured(answer: int | None) -> Kind:
    """Painted sprites, and the answer to the callback for their colour."""
    picture = layout(0, painted_ground(), painted_walls())
    if answer is None:
        return Kind(
            (picture, by_callback(1, {COLOUR_CALLBACK: FAILED}, 0)), 1, colour=True
        )
    answers = {COLOUR_CALLBACK: IS_RESULT | answer}
    return Kind((picture, by_callback(1, answers, 0)), 1, colour=True)


def founded(answer: int | None) -> Kind:
    answers = {FOUNDATION_CALLBACK: FAILED if answer is None else IS_RESULT | answer}
    groups = (plain(), by_callback(1, answers, 0))
    return Kind(groups, 1, foundation=True, sloped=True)


def chosen(group: Callable[[int, Sequence[int]], bytes], count: int = 5) -> Kind:
    """One of some layouts."""
    pictures = tuple(
        layout(i, Image(GROUND[SIZES[i]]), Image(WALLS[SIZES[-1 - i]]))
        for i in range(count)
    )
    return Kind((*pictures, group(count, range(count))), count)


PLACE_VARIABLES = tuple(
    (variable, 0, 0xFFFFFFFF) for variable in (0x40, 0x41, 0x43, 0x46, 0x47)
)
RANDOM_VARIABLE = (0x5F, 8, 0xFF)
VARIABLES = (*PLACE_VARIABLES, RANDOM_VARIABLE)
FIRST = 0x10  # The first register that `registered` uses.


def kinds() -> dict[str, Kind]:
    """The houses of the file, in the order of their local IDs."""
    made = {
        # Without groups, the substitute's rows.
        "no groups": Kind(root=None, sloped=True),
        "override": Kind((plain(),), overrides=11),
        "no layout": Kind(
            (plain(), by_callback(1, {0: FAILED}, FAILED)), 1, sloped=True
        ),
        "wide": Kind((plain(),), wide=True),
        # Layouts without registers.
        **{f"sets of {size}": Kind((plain(size),)) for size in SIZES},
        "original sprites": Kind(
            (
                layout(
                    0,
                    Image(ORIGINAL_GROUND, custom=False),
                    Image(ORIGINAL_WALLS, custom=False, palette=797),
                ),
            )
        ),
        "no ground": Kind((layout(0, Image(0, custom=False), Image(WALLS[4])),)),
        "children": Kind(
            (
                layout(
                    0,
                    Image(GROUND[4]),
                    child(WALLS[4], 20, 12),  # On the ground, before a parent.
                    Image(WALLS[4]),
                    child(WALLS[4], 14, 5),
                    child(WALLS[4], 200, 3),
                    Image(WALLS[4], at=(8, 8, 10)),
                    child(WALLS[4], 6, 150),
                ),
            )
        ),
        # Sets of different sizes have registers, which only hold the sizes.
        **{
            f"sets of {a} and {b}": Kind(
                (layout(0, Image(GROUND[a]), Image(WALLS[b]), child(WALLS[a], 15, 3)),)
            )
            for a, b in ((1, 6), (2, 4), (3, 1), (4, 3), (6, 2))
        },
        # Modifiers. A house may leave the choice of a palette to its random colour.
        "coloured": Kind((layout(0, painted_ground(), painted_walls()),)),
        "own palette": Kind(
            (layout(0, painted_ground(palette=778), painted_walls(palette=779)),)
        ),
        "transparent": Kind(
            (
                layout(
                    0,
                    Image(GROUND[4]),
                    Image(WALLS[4]),
                    child(WALLS[4], 9, 4)._replace(transparent=True, palette=802),
                    child(WALLS[4], 3, 9)._replace(transparent=True),
                ),
            )
        ),
        "opaque": Kind(
            (
                layout(
                    0,
                    Image(GROUND[4]),
                    child(WALLS[4], 20, 9)._replace(opaque=True),
                    Image(WALLS[4], opaque=True),
                    child(WALLS[4], 12, 6),
                    child(WALLS[4], 3, 14)._replace(opaque=True),
                    Image(WALLS[4], at=(6, 0, 4)),
                    child(WALLS[4], 12, 1)._replace(opaque=True),
                ),
            )
        ),
        # The callback for the colour.
        "colour failed": coloured(None),
        "colour of a palette": coloured(PALETTE_RECOLOUR_START + 5),
        "two colours": coloured(TWO_COLOURS | 0x4B),
        "colour by place": Kind(
            (
                layout(0, painted_ground(), painted_walls()),
                hashed(
                    HOUSES,
                    1,
                    VARIABLES,
                    [IS_RESULT | PALETTE_RECOLOUR_START + 3 * i for i in range(5)],
                ),
                by_callback(2, {COLOUR_CALLBACK: 1}, 0),
            ),
            2,
            colour=True,
        ),
        # The callback for the foundation.
        "own foundation": Kind((plain(),), sloped=True),
        "foundation failed": founded(None),
        "no foundation": founded(0),
        "foundation": founded(1),
        # The choice of a layout.
        "choice": chosen(lambda i, groups: hashed(HOUSES, i, VARIABLES, groups)),
        "choice by town": chosen(
            lambda i, groups: in_parent(
                hashed(HOUSES, i, [(0x41, 0, 0xFFFF), (0x80, 0, 0xFFFF)], groups)
            )
        ),
        "random choice": chosen(lambda i, groups: random_group(i, 3, groups), 4),
        **registers(),
    }
    return made


def registers() -> dict[str, Kind]:
    """Layouts with registers: each flag with values that count and values out of range."""
    r = FIRST
    return {
        "drawn or not": registered(
            {r: 0, r + 1: 5},
            Image(GROUND[4], flags=DODRAW, registers=(r + 1,)),
            Image(WALLS[4], flags=DODRAW, registers=(r + 1,)),
            child(WALLS[4], 14, 2)._replace(flags=DODRAW, registers=(r,)),
            # Its palette would be asked for if the sprite were.
            child(PAINTED, 3, 14)._replace(
                coloured=True,
                palette=MAPS,
                flags=DODRAW | CUSTOM_PALETTE,
                registers=(r,),
            ),
            Image(WALLS[4], at=(8, 0, 0), flags=DODRAW, registers=(r,)),
            child(WALLS[4], 18, 9),  # Its parent is not drawn.
        ),
        "ground not drawn": registered(
            {r: 0},
            Image(GROUND[4], flags=DODRAW, registers=(r,)),
            Image(WALLS[4]),
        ),
        "sprite offsets": registered(
            {r: 2, r + 1: 5, r + 2: 6, r + 3: -1, r + 4: 0x10001},
            Image(GROUND[4], flags=SPRITE, registers=(r,)),
            Image(WALLS[6], flags=SPRITE, registers=(r + 1,)),
            child(WALLS[6], 20, 0)._replace(flags=SPRITE, registers=(r + 2,)),
            child(WALLS[6], 20, 16)._replace(flags=SPRITE, registers=(r + 3,)),
            child(WALLS[6], 0, 16)._replace(flags=SPRITE, registers=(r + 4,)),
        ),
        "ground out of range": registered(
            {r: 4},
            Image(GROUND[4], flags=SPRITE, registers=(r,)),
            Image(WALLS[4]),
        ),
        "offsets of original sprites": registered(
            {r: -1, r + 1: 12, r + 2: 0x7FFF0001},
            Image(ORIGINAL_GROUND, custom=False, flags=SPRITE, registers=(r + 2,)),
            Image(ORIGINAL_WALLS, custom=False, flags=SPRITE, registers=(r,)),
            child(ORIGINAL_WALLS, 8, 0)._replace(
                custom=False, flags=SPRITE, registers=(r + 1,)
            ),
        ),
        "palette offsets": registered(
            {r: 1, r + 1: 3, r + 2: 4, r + 3: -2, r + 4: 0x10002},
            painted_ground(
                palette=MAPS, flags=PALETTE | CUSTOM_PALETTE, registers=(r,)
            ),
            painted_walls(
                palette=MAPS, flags=PALETTE | CUSTOM_PALETTE, registers=(r + 1,)
            ),
            child(PAINTED, 20, 0)._replace(
                coloured=True,
                palette=MAPS,
                flags=PALETTE | CUSTOM_PALETTE,
                registers=(r + 2,),
            ),
            child(PAINTED, 20, 16)._replace(
                coloured=True,
                palette=MAPS,
                flags=PALETTE | CUSTOM_PALETTE,
                registers=(r + 3,),
            ),
            child(PAINTED, 0, 16)._replace(
                coloured=True,
                palette=MAPS,
                flags=PALETTE | CUSTOM_PALETTE,
                registers=(r + 4,),
            ),
        ),
        "offsets of original palettes": registered(
            {r: 4, r + 1: -3},
            painted_ground(palette=780, flags=PALETTE, registers=(r,)),
            painted_walls(palette=780, flags=PALETTE, registers=(r + 1,)),
        ),
        # The stage goes to the sprite and not to the palette.
        "custom palette": Kind(
            (
                layout(
                    0,
                    painted_ground(palette=MAPS, flags=CUSTOM_PALETTE),
                    painted_walls(palette=MAPS, flags=CUSTOM_PALETTE),
                    child(WALLS[6], 16, 0),
                ),
            )
        ),
        # All sets are of one size, so that the stage goes to the palette.
        "custom palette of one size": Kind(
            (
                layout(
                    0,
                    painted_ground(palette=MAPS, flags=CUSTOM_PALETTE),
                    painted_walls(palette=MAPS, flags=CUSTOM_PALETTE),
                ),
            )
        ),
        "box offsets": registered(
            {r: 7, r + 1: -5, r + 2: 9, r + 3: 300, r + 4: 1},
            Image(GROUND[4]),
            Image(WALLS[4], flags=BOX_XY, registers=(r, r + 1)),
            child(WALLS[4], 10, 3),
            Image(WALLS[4], at=(8, 8, 0), flags=BOX_Z, registers=(r + 2,)),
            Image(
                WALLS[4],
                at=(-3, 0, 2),
                flags=BOX_XY | BOX_Z,
                registers=(r + 1, r, r + 3),
            ),
            # The highest box, which one more makes a child, though not for its registers.
            Image(WALLS[4], at=(20, 6, 0x7F), flags=BOX_Z, registers=(r + 4,)),
        ),
        "child offsets": registered(
            {r: 9, r + 1: 140, r + 2: -4, r + 3: 270},
            Image(GROUND[4]),
            child(WALLS[4], 12, 8)._replace(flags=CHILD_X, registers=(r + 2,)),
            Image(WALLS[4]),
            child(WALLS[4], 2, 3)._replace(flags=CHILD_X, registers=(r,)),
            child(WALLS[4], 2, 3)._replace(flags=CHILD_Y, registers=(r,)),
            child(WALLS[4], 30, 2)._replace(
                flags=CHILD_X | CHILD_Y, registers=(r + 1, r + 2)
            ),
            child(WALLS[4], 2, 60)._replace(
                flags=CHILD_X | CHILD_Y, registers=(r + 3, r + 1)
            ),
        ),
        # The callback clears the registers, so it comes behind them.
        "registers and colour": Kind(
            (
                layout(
                    0,
                    painted_ground(flags=SPRITE, registers=(r,)),
                    painted_walls(flags=DODRAW, registers=(r + 1,)),
                    child(PAINTED, 4, 4)._replace(
                        coloured=True, flags=SPRITE, registers=(r,)
                    ),
                ),
                with_registers(1, {r: 2, r + 1: 1}, 0),
                by_callback(
                    2, {COLOUR_CALLBACK: IS_RESULT | PALETTE_RECOLOUR_START + 8}, 1
                ),
            ),
            2,
            colour=True,
        ),
    }


def define(file: File, local: int, kind: Kind) -> None:
    """The properties and groups of a house, and of its second tile."""
    parts = 2 if kind.wide else 1
    substitute = WIDE_SUBSTITUTE if kind.wide else SUBSTITUTE
    for part in range(parts):
        at = local + part
        for prop, value in (
            (0x08, bytes((substitute + part,))),
            (0x0B, bytes((0 if part else 40,))),  # Its people.
            (0x14, bytes((kind.colour * HAS_COLOUR,))),
            (0x1D, bytes((kind.foundation * HAS_FOUNDATION,))),
            (0x17, bytes((4, 7, 10, 13))),  # The random colours.
        ):
            file.add(grf_property(HOUSES, at, prop, value))
    if kind.overrides is not None:
        file.add(grf_property(HOUSES, local, 0x15, bytes((kind.overrides,))))
    file.add(*kind.groups)
    if kind.root is not None:
        locals_ = list(range(local, local + parts))
        bought = [] if kind.purchase is None else [(0xFF, kind.purchase)]
        file.add(sprite_binding(HOUSES, locals_, bought, kind.root))


KINDS = kinds()
LOCALS: dict[str, int] = {}
for _name, _kind in KINDS.items():
    LOCALS[_name] = len(LOCALS) + ("wide" in LOCALS)
KIND_OF = {NEW_HOUSE_OFFSET + local: name for name, local in LOCALS.items()}
KIND_OF[NEW_HOUSE_OFFSET + LOCALS["wide"] + 1] = "wide, second tile"
KIND_OF[11] = "overridden"
SLOPED = tuple(name for name, kind in KINDS.items() if kind.sloped)


VIEW = (0x5F, 8, 3)  # The window passes the view as random bits.
CHURCH = 3
# HouseZones: the edge of a town in the temperate climate.
AT_EDGE = 1 << 0 | 1 << 12


def by_view() -> Kind:
    """A house that is bought with other sprites than it has when built. The view chooses the
    set and the colour, and a register adds it to the sprite. Variable 0x40 holds the last stage
    at every view, and another value would give the sprites of a house that is built."""
    views = range(4)
    painted = Image(PAINTED, coloured=True, flags=SPRITE, registers=(FIRST,))
    beside = Image(WALLS[6], at=(20, 3, CHILD), flags=SPRITE, registers=(FIRST,))
    pictures = [
        layout(
            view,
            painted_ground(flags=SPRITE, registers=(FIRST,)),
            *(painted, beside)[: 1 + view % 2],
        )
        for view in views
    ]
    store = adjusts((ADD, *VIEW), (STORE, CONSTANT, 0, FIRST))
    colours = {view: IS_RESULT | PALETTE_RECOLOUR_START + 4 * view for view in views}
    stages = adjusts((ADD, STAGE, 0, 0xFF))
    built = 9
    groups = (
        *pictures,
        plain(3, built),
        choice(HOUSES, 4, store, {view: view for view in views}, built),
        choice(HOUSES, 5, adjusts((ADD, *VIEW)), colours, colours[0]),
        choice(HOUSES, 6, stages, {COMPLETED: 4}, built),
        by_callback(7, {COLOUR_CALLBACK: 5}, 6),
    )
    return Kind(groups, built, colour=True, purchase=7)


def picker_newgrf() -> bytes:
    """The houses for the window. The original's church is taken out, for the picker would open
    on it: the original reads a text that is already freed when it breaks the church's line about
    cargo, and now and then breaks it elsewhere. It did so for no house of more than one cargo."""
    file = File([info(GRFID)])
    file.add(grf_property(HOUSES, CHURCH, 0x08, b"\xff"))
    sprite_sets(file)
    houses = (
        Kind(root=None),
        by_view(),
        # Its random colour is the first at every view.
        Kind((layout(0, painted_ground(), painted_walls()),)),
        # The window leaves its picture empty, for its own group for purchase gives no layout.
        Kind((plain(), by_callback(1, {0: FAILED}, FAILED)), purchase=1),
        Kind((plain(),), wide=True),
    )
    for local, kind in enumerate(houses):
        define(file, local, kind)
        file.add(grf_property(HOUSES, local, 0x13, word(AT_EDGE)))
    return grf(file.actions, 2)


def picker_save(save: Path, folder: Path) -> Path:
    """The save as if it had been played with the window's file."""
    row = savegame.NewGRFRow(
        PICKER_FILENAME, GRFID, newgrf_drawing.md5sum(picker_newgrf())
    )
    target = folder / "picked-houses.sav"
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), [row]))
    return target


def install_picker(run_dir: Path) -> None:
    newgrf_drawing.install_file(run_dir, PICKER_FILENAME, picker_newgrf())


def newgrf() -> bytes:
    """The houses of `KINDS`."""
    file = File([info(GRFID)])
    sprite_sets(file)
    for name, kind in KINDS.items():
        define(file, LOCALS[name], kind)
    return grf(file.actions, 2)


def every_kind(site: Site, rows: range) -> None:
    """Each house of the file at each variant and stage, and those with a choice at many places
    more."""
    wide = NEW_HOUSE_OFFSET + LOCALS["wide"]
    single = [house for house in KIND_OF if house not in (wide, wide + 1)]
    wanted = [(h, v, s) for h in single for v in VARIANTS for s in STAGES]
    by_place = [NEW_HOUSE_OFFSET + LOCALS[n] for n in LOCALS if "choice" in n]
    by_place.append(NEW_HOUSE_OFFSET + LOCALS["colour by place"])
    wanted += [
        (h, v, s)
        for _, h, v, s in itertools.product(range(3), by_place, VARIANTS, STAGES)
    ]
    double = Building(wide, WIDE)
    pairs = set(itertools.product((wide, wide + 1), VARIANTS, STAGES))
    for tile in spread(site, rows, True):
        if pairs and site.fits(double, tile) and flat(site.scene, tile + 1):
            parts = double.parts(tile)
            shown = [{(h, variant(t), stage) for h, t in parts} for stage in STAGES]
            stage = max(STAGES, key=lambda s: len(shown[s] & pairs))
            if shown[stage] & pairs:
                site.place(double, tile, stage)
                pairs -= shown[stage]
                continue
        match = next((w for w in wanted if w[1] == variant(tile)), None)
        if match:
            site.place(Building(match[0]), tile, match[2])
            wanted.remove(match)
    if wanted or pairs:
        raise RuntimeError(f"no place for {len(wanted) + len(pairs)} houses")


def kinds_on_slopes(site: Site, rows: range) -> None:
    """The houses that the callback for foundations tells apart, on each slope."""
    counts: Counter[tuple[int, int]] = Counter()
    houses = [NEW_HOUSE_OFFSET + LOCALS[name] for name in SLOPED]
    for tile in spread(site, rows, False):
        slope, _ = site.scene.slope(tile)
        house = min(houses, key=lambda h: counts[slope, h])
        counts[slope, house] += 1
        site.place(Building(house), tile, site.scene.rng.choice(STAGES))


# What a tile shows.


def cases(scene: Scene, tile: int) -> Iterator[Case]:
    if scene.member("type", tile) >> 4 != HOUSE:
        return
    house = scene.member("m8", tile) & 0xFFF
    done = scene.member("m3", tile) >> 7
    stage = COMPLETED if done else scene.member("m5", tile) >> 3 & 3
    slope, _ = scene.slope(tile)
    if name := KIND_OF.get(house):
        yield ("house of the file", name, variant(tile), stage)
        if slope:
            yield ("slope of the file", name, slope)
    if house < NEW_HOUSE_OFFSET:
        yield ("house", house, variant(tile), stage)
        if slope:
            large = house in LARGE or house in OTHER_PARTS
            yield ("slope of a large house", slope) if large else ("slope", slope)
    if house in LIFT_HOUSES and stage == COMPLETED:
        yield ("lift", house, scene.member("m6", tile) >> 2)


CASES: dict[str, set[Case]] = {
    "house": {
        ("house", *row)
        for row in itertools.product(range(NEW_HOUSE_OFFSET), VARIANTS, STAGES)
    },
    "lift": {("lift", *row) for row in itertools.product(LIFT_HOUSES, LIFT_POSITIONS)},
    "slope": {("slope", slope) for slope in SLOPES},
    # The inclined slopes, on which a large house stands most often.
    "slope of a large house": {("slope of a large house", s) for s in (3, 6, 9, 12)},
    "house of the file": {
        ("house of the file", *row)
        for row in itertools.product(KIND_OF.values(), VARIANTS, STAGES)
    },
    "slope of the file": {
        ("slope of the file", *row) for row in itertools.product(SLOPED, SLOPES)
    },
}


class Sight(NamedTuple):
    """A scenario: what fills its flat and its hilly rows, and the cases that it claims."""

    plain: tuple[Callable[[Site, range], None], ...]
    hills: Callable[[Site, range], None]
    claims: tuple[str, ...]
    settings: Mapping[str, Mapping[str, Any]] = {}
    newgrf: bool = False


FLAT_ROWS, HILLY_ROWS = range(18, 94), range(94, 127)
NEWGRF_SIGHT = Sight(
    (every_lift, every_kind),
    kinds_on_slopes,
    ("lift", "house of the file", "slope of the file"),
    newgrf=True,
)
SCENES = {
    "draw-tiles-houses": Sight(
        (every_row, every_lift),
        on_slopes,
        ("house", "lift", "slope", "slope of a large house"),
    ),
    "draw-tiles-houses-newgrf": NEWGRF_SIGHT,
    "draw-tiles-houses-transparent": NEWGRF_SIGHT._replace(
        settings=drawn_tiles.debug_view(invisible=False)
    ),
    "draw-tiles-houses-invisible": NEWGRF_SIGHT._replace(
        settings=drawn_tiles.debug_view(invisible=True)
    ),
}


def build(chunks: core.Chunks, sight: Sight) -> Scene:
    scene = Scene(chunks)
    outside = tuple(scene.height)
    scene.plain(FLAT_ROWS, 1)
    scene.hills(HILLY_ROWS, 0.2)
    scene.settle(outside)
    drawn_tiles.check_heights(scene)
    for tile in tiles(ROWS):
        scene.put(tile, drawn_tiles.GRASS_LAND)
    site = Site(scene)
    for fill in sight.plain:
        fill(site, FLAT_ROWS)
    sight.hills(site, HILLY_ROWS)
    census(scene, sight.claims)
    return scene


def census(scene: Scene, claims: Iterable[str]) -> dict[str, tuple[int, int]]:
    """How many tiles show the claimed cases, by family, and how many cases it has."""
    shown = Counter(case for tile in tiles(ROWS) for case in cases(scene, tile))
    counts = {}
    for family in claims:
        if missing := CASES[family] - shown.keys():
            raise RuntimeError(
                f"{len(missing)} of {len(CASES[family])} cases of {family!r} are"
                f" missing: {sorted(missing)[:5]}"
            )
        counts[family] = (sum(shown[c] for c in CASES[family]), len(CASES[family]))
    return counts


def with_file(data: bytes, filename: str, contents: bytes) -> bytes:
    """List the file in the save, and the ID of each of its houses."""
    row = savegame.NewGRFRow(filename, GRFID, newgrf_drawing.md5sum(contents))
    data = savegame.set_newgrfs(data, [row])
    header: list[savegame.Field] = [
        {"type": 6, "key": "grfid"},
        {"type": 4, "key": "entity_id"},
        {"type": 4, "key": "substitute_id"},
    ]
    wide = LOCALS["wide"]
    locals_ = range(max(LOCALS.values()) + 1)
    substitutes = {wide: WIDE_SUBSTITUTE, wide + 1: WIDE_SUBSTITUTE + 1}
    houses: dict[int, bytes] = {
        i: struct.pack(">IHH", 0, 0, 0) for i in range(NEW_HOUSE_OFFSET)
    }
    for local in locals_:
        houses[NEW_HOUSE_OFFSET + local] = struct.pack(
            ">IHH",
            int.from_bytes(GRFID, "little"),
            local,
            substitutes.get(local, SUBSTITUTE),
        )
    return savegame.set_elements(data, "HIDS", header, houses)


def scene_save(source: Path, folder: Path, sight: Sight) -> Path:
    """The scene in the climate with snow."""
    patched = folder / "patched.sav"
    climate = {"game_creation.landscape": drawn_tiles.ARCTIC}
    core.patch(source, patched, {"PATS": {0: climate}})
    data = patched.read_bytes()
    scene = build(savegame.parse_save(data), sight)
    data = savegame.set_map_arrays(data, scene.arrays())
    if sight.newgrf:
        data = with_file(data, FILENAME, newgrf())
    target = folder / "scene.sav"
    target.write_bytes(data)
    return target


def scenarios(soak: bool) -> list[Scenario]:
    drawn = drawing.scenarios(soak)[0]
    drawn.pop("save")
    made: list[Scenario] = []
    for name, sight in SCENES.items():
        settings = {section: dict(s) for section, s in sight.settings.items()}
        settings.setdefault("misc", {}).update(drawn["settings"]["misc"])
        made.append({**drawn, "name": name, "save": str(SAVE), "settings": settings})
    return made


def install(scenario: Scenario, run_dir: Path) -> None:
    if SCENES[scenario["name"]].newgrf:
        newgrf_drawing.install_file(run_dir, FILENAME, newgrf())


game_args = drawn_tiles.game_args
game_environment = drawn_tiles.game_environment


def prepare(scenario: Scenario, job: core.Job, result: dict[str, Any]) -> Scenario:
    source = drawing.comparable_save(scenario, job)
    scene = scene_save(source, source.parent, SCENES[scenario["name"]])
    return dict(scenario, save=str(scene))


def check(
    scenario: Scenario,
    run: dict[str, Any],
    mode: str,
    role: str,
    result: dict[str, Any],
) -> None:
    # A file with a fault loads all the same, and draws less than it claims.
    faults = (f"[{FILENAME}:", "FinaliseHouseArray")
    for line in run["log"]:
        if any(fault in line for fault in faults):
            raise RuntimeError(f"{run['dir']}: {line}")
    drawn_tiles.check(scenario, run, mode, role, result)
