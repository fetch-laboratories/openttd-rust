"""Scenes that show how industries and objects are drawn: each row and animation frame of the
original's tables, foundations, water, and the industry tiles and objects of NewGRFs (#1447).

A scene is made as those of `drawn_houses.py`, in the same area of the same save, whose games stay
paused. Its industries, one for each colour, and its objects are new rows of the save's pools
(`Estate`). Every tile that a scene claims is in a list of looks, and a scene stops if one finds no
place; `check_slopes` counts what lies on hills, whose slopes are random.

`draw-tiles-industries` has the original's industries and objects. `draw-tiles-industries-newgrf`
has those of the first-party file `newgrf()`, and objects below bridges, which only a NewGRF may
allow. Its houses and stations are transparent, so that a tile drawn as one of them shows. `drawn_tiles.py` has some of both beside its transparent and its invisible tiles.
`gui-object-pictures` and `gui-object-pictures-editor` (`gui.py`) draw the file's objects in the
window that builds them.
"""

import functools
import itertools
import struct
from collections import Counter
from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence
from pathlib import Path
from typing import Any, NamedTuple

from . import core, drawing, drawn_houses, drawn_tiles, newgrf_drawing, savegame
from .drawn_houses import (
    COMPLETED,
    FAILED,
    GROUND,
    IS_RESULT,
    SIZES,
    WALLS,
    Image,
    by_callback,
    in_parent,
    layout,
    sprite_sets,
)
from .drawn_tiles import COLUMNS, ROWS, SAVE, WIDTH, Heads, Scenario, Scene
from .newgrf_drawing import ADD, File, adjusts, choice, hashed, texts
from .newgrf_loading import grf, grf_property, info, sprite_binding, word
from .tile_rules import CANAL, COMPANY, DRY, GRASS_LAND, NOBODY, RIVER, SEA, STEEP, Tile

INDUSTRY, OBJECT = 8, 10  # TileType.
WATERS = (DRY, SEA, CANAL, RIVER)
COLOURS = range(16)
SLOPES = range(1, 15)  # Every slope but flat land and the steep ones.
STAGES = range(4)

NEW_INDUSTRYTILE_OFFSET, NEW_OBJECT_OFFSET = 175, 5
# The tiles whose picture follows the frame of their animation and not their stage.
BY_FRAME = (1, 30, 31, 32, 48, 88)
SPARKS, TOY_FACTORY, BUBBLES, TOFFEE_QUARRY, SUGAR_MINE = 10, 143, 162, 165, 174
# The tiles with a drawing procedure, and the frames of its table.
FRAMES = {
    SPARKS: range(8),
    TOY_FACTORY: range(50),
    BUBBLES: range(40),
    TOFFEE_QUARRY: range(70),
    SUGAR_MINE: range(96),
}
OIL_RIG = range(24, 29)
# Tiles of the original with a building that a slope does not hide.
CHIMNEY, MINE_TOWER = 8, 0
TRANSMITTER, LIGHTHOUSE, STATUE, OWNED_LAND, HEADQUARTERS = range(5)
HEADQUARTERS_SIZES = range(5)


class Works(NamedTuple):
    """What an industry tile shows."""

    gfx: int
    stage: int = COMPLETED
    frame: int = 0
    water: int = DRY
    colour: int | None = None


class Thing(NamedTuple):
    """What an object shows, on each of its tiles."""

    kind: int
    owner: int = COMPANY
    view: int = 0
    frame: int = 0
    water: int = DRY
    size: tuple[int, int] = (1, 1)
    # The maps of two colours have more of them.
    colours: int = len(COLOURS)


Look = Works | Thing


class Estate:
    """New industries, one for each colour, and new objects."""

    TEMPLATE = 0  # An industry of the save, a coal mine.
    TOWNS = 6  # The save has more.

    def __init__(self, scene: Scene) -> None:
        self.scene = scene
        chunk = scene.chunks["INDY"]
        header = chunk["header"]
        assert header is not None
        self.header, self.template = header, dict(chunk["elements"])[self.TEMPLATE]
        self.first = 1 + max(i for i, _ in chunk["elements"])
        self.first_object = 1 + max(i for i, _ in scene.chunks["OBJS"]["elements"])
        self.northern: dict[int, int] = {}  # Of each industry, by its colour.
        self.colours = itertools.cycle(COLOURS)
        self.objects: list[bytes] = []
        self.looks: dict[int, Look] = {}

    def make(self, tile: int, look: Look) -> dict[int, Tile]:
        """The tiles of a look from its northern one on, which join the pools."""
        self.looks[tile] = look
        if isinstance(look, Works):
            return {tile: self.industry_tile(tile, look)}
        return self.object_tiles(tile, look)

    def industry_tile(self, tile: int, look: Works) -> Tile:
        """`MakeIndustry`, and its stage and its frame."""
        rng = self.scene.rng
        colour = next(self.colours) if look.colour is None else look.colour
        self.northern.setdefault(colour, tile)
        done = look.stage == COMPLETED
        # The two bits of the stage count no more once the tile is completed.
        stage = rng.randrange(4) if done else look.stage
        return dict(
            type=INDUSTRY,
            m1=done << 7 | look.water << 5 | stage,
            m2=self.first + colour,
            m3=rng.randrange(256),
            m5=look.gfx & 0xFF,
            m6=look.gfx >> 8 << 2,
            m7=look.frame,
        )

    def object_tiles(self, tile: int, look: Thing) -> dict[int, Tile]:
        """`MakeObject`, and its frame."""
        rng, number = self.scene.rng, len(self.objects)
        width, height = look.size[:: -1 if look.view % 2 else 1]
        self.objects.append(
            struct.pack(
                ">IBBIIBBH",
                *(tile, width, height),
                1 + number % self.TOWNS,
                700_000 + number,  # Its date.
                (number * 7 + 3) % look.colours,
                *(look.view, look.kind),
            )
        )
        return {
            tile + dy * WIDTH + dx: dict(
                type=OBJECT,
                m1=look.owner | look.water << 5,
                m2=self.first_object + number,
                m3=rng.randrange(256),
                m7=look.frame,
            )
            for dy, dx in itertools.product(range(height), range(width))
        }

    def put(self, tile: int, look: Look) -> None:
        for at, values in self.make(tile, look).items():
            self.scene.put(at, values, fixed=True)

    def save(self, data: bytes) -> bytes:
        header = self.scene.chunks["OBJS"]["header"]
        assert header is not None
        objects = dict(enumerate(self.objects, self.first_object))
        for row in objects.values():
            savegame.field_spans(row, header)  # Fails if a row has other fields.
        data = savegame.set_elements(data, "OBJS", header, objects)
        return savegame.set_elements(data, "INDY", self.header, self.industries())

    def industries(self) -> dict[int, bytes]:
        """The save's own industry with other values, one for each colour."""
        spans = savegame.field_spans(self.template, self.header)
        rows: dict[int, bytes] = {}
        for colour in COLOURS:
            made = bytearray(self.template)
            for path, value in {
                "location.tile": self.northern.get(colour, core_tile()),
                "location.w": 1,
                "location.h": 1,
                "random_colour": colour,
                "construction_date": 710_000 + 97 * colour,
                "selected_layout": 1 + colour % 4,
                "random": colour * 7919 % 65536,
            }.items():
                begin, end, _ = spans[path]
                made[begin:end] = value.to_bytes(end - begin, "big")
            rows[self.first + colour] = bytes(made)
        return rows


def core_tile() -> int:
    """A tile of the area, for an industry without one."""
    return ROWS[0] * WIDTH + COLUMNS[0]


# Where the parts of a scene are.


def spots(scene: Scene, rows: range) -> Iterator[int]:
    """Free tiles of every second column, which have no other straight in front of them."""
    for y, x in itertools.product(rows, COLUMNS[1:-1:2]):
        if y * WIDTH + x not in scene.fixed:
            yield y * WIDTH + x


def singles(estate: Estate, tiles: Iterator[int], looks: Iterable[Look]) -> None:
    for look in looks:
        if (tile := next(tiles, None)) is None:
            raise RuntimeError("no place for every industry and object")
        estate.put(tile, look)


def large(estate: Estate, rows: range, looks: Sequence[Thing]) -> int:
    """Larger objects with grass between them. Returns the row behind them."""
    places = [(y, x) for y in rows[1::4] for x in COLUMNS[1:-4:4]]
    if len(looks) > len(places):
        raise RuntimeError("no place for every large object")
    for (y, x), look in zip(places, looks, strict=False):
        estate.put(y * WIDTH + x, look)
    return places[len(looks) - 1][0] + 3


def on_slopes(estate: Estate, rows: range, looks: Sequence[Look]) -> None:
    """Each of the looks on each slope, beside others whose foundations hide a part of theirs.
    Only owned land may lie on a steep one."""
    scene = estate.scene
    counts: Counter[tuple[int, int]] = Counter()
    for y, x in itertools.product(rows, COLUMNS[1:-1]):
        tile = y * WIDTH + x
        slope, _ = scene.slope(tile)
        if not slope or x % 3 == 0 or y % 3 == 0 or tile in scene.fixed:
            continue
        if slope & STEEP:
            if Thing(OWNED_LAND) in looks:
                estate.put(tile, Thing(OWNED_LAND))
            continue
        number = min(range(len(looks)), key=lambda n: counts[slope, n])
        counts[slope, number] += 1
        estate.put(tile, looks[number])


def check_slopes(estate: Estate, looks: Sequence[Look]) -> None:
    wanted = set(itertools.product(range(len(looks)), SLOPES))
    if Thing(OWNED_LAND) in looks:
        steep = itertools.product((looks.index(Thing(OWNED_LAND)),), (23, 27, 29, 30))
        wanted |= set(steep)
    for tile, look in estate.looks.items():
        if look in looks:
            wanted.discard((looks.index(look), estate.scene.slope(tile)[0]))
    if wanted:
        raise RuntimeError(f"missing on slopes: {sorted(wanted)[:8]}")


# The original's.


def original_works(missing: int) -> Iterator[Works]:
    """Each row of `_industry_draw_tile_data`, each frame of the drawing procedures, and a tile
    whose NewGRF is missing."""
    for gfx, stage in itertools.product(range(NEW_INDUSTRYTILE_OFFSET), STAGES):
        if gfx in BY_FRAME:
            # By the two low bits of the frame, at another stage.
            yield Works(gfx, (stage + 1) % 4, frame=stage | stage << 4)
        else:
            yield Works(gfx, stage)
    for gfx, frames in FRAMES.items():
        yield from (Works(gfx, frame=frame) for frame in frames)
        yield from (Works(gfx, stage, frame=11) for stage in STAGES[:-1])
    yield from (Works(BUBBLES, colour=colour) for colour in COLOURS)
    yield from (Works(g, water=w) for w, g in itertools.product(WATERS[1:], OIL_RIG))
    yield from (Works(missing, stage) for stage in STAGES)


def headquarters(owner: int, size: int) -> Thing:
    return Thing(HEADQUARTERS, owner, frame=size, size=(2, 2))


OWNERS = (COMPANY, NOBODY)
EACH_HEADQUARTERS = tuple(
    itertools.starmap(headquarters, itertools.product(OWNERS, HEADQUARTERS_SIZES))
)
SLOPED: tuple[Look, ...] = (
    Works(MINE_TOWER),
    Works(CHIMNEY, 1),
    Thing(TRANSMITTER, NOBODY),
    Thing(LIGHTHOUSE, NOBODY),
    Thing(STATUE),
    Thing(OWNED_LAND),
    Thing(NEW_OBJECT_OFFSET),  # Its NewGRF is missing.
)
PLAIN_ROWS, HILLY_ROWS = range(18, 97), range(97, 127)


def original(estate: Estate) -> None:
    end = large(estate, PLAIN_ROWS, EACH_HEADQUARTERS)
    objects = [
        Thing(kind, owner)
        for kind in (*range(HEADQUARTERS), NEW_OBJECT_OFFSET)
        for owner in OWNERS
    ]
    looks = (*objects, *original_works(NEW_INDUSTRYTILE_OFFSET))
    singles(estate, spots(estate.scene, range(end, PLAIN_ROWS.stop - 1)), looks)
    # Whole headquarters across slopes, before the tiles that are left.
    places = ((y, x) for y in HILLY_ROWS[1:-2:8] for x in COLUMNS[2:-3:7])
    for (y, x), look in zip(places, itertools.cycle(EACH_HEADQUARTERS), strict=False):
        parts = [(y + dy) * WIDTH + x + dx for dy in range(2) for dx in range(2)]
        if not any(estate.scene.slope(tile)[0] & STEEP for tile in parts):
            estate.put(parts[0], look)
    on_slopes(estate, HILLY_ROWS, SLOPED)


# The first-party file.

GRFID, FILENAME = b"DI47", "drawn-industries.grf"
INDUSTRYTILES, OBJECTS = 9, 15  # GrfSpecFeature.
FOUNDATION_CALLBACK = 0x30  # CBID_INDTILE_DRAW_FOUNDATIONS.
HAS_FOUNDATION = 1 << 5  # IndustryTileCallbackMask::DrawFoundations.
# ObjectFlag.
HAS_NO_FOUNDATION, TWO_COLOURS = 1 << 5, 1 << 8
DRAW_WATER, ALLOW_UNDER_BRIDGE = 1 << 10, 1 << 11
PURCHASE = 0xFF  # What the window shows, in place of a cargo.
VIEW = 0x48  # The variable of an object's view.
WATER_GROUND, BARE_LAND = 4061, 0xF54
ALL = 0xFFFFFFFF
RANDOM_BITS = (0x5F, 8, 0xFFFFFF)

INDUSTRYTILE_VARIABLES = (
    RANDOM_BITS,
    *((variable, 0, ALL) for variable in range(0x40, 0x45)),
)
INDUSTRY_VARIABLES = (RANDOM_BITS, *((variable, 0, ALL) for variable in (0x44, 0x46)))
OBJECT_VARIABLES = (
    RANDOM_BITS,
    *((variable, 0, ALL) for variable in range(0x40, 0x49)),
)
TOWN_VARIABLES = ((0x41, 0, 0xFFFF), (0x80, 0, 0xFFFF))


class Kind(NamedTuple):
    """A type of the file: its groups, which of them is its root, and its properties."""

    groups: tuple[bytes, ...] = ()
    root: int | None = 0
    properties: Mapping[int, bytes] = {}


class ObjectKind(NamedTuple):
    groups: tuple[bytes, ...] = ()
    root: int | None = 0
    views: int = 1
    size: tuple[int, int] = (1, 1)
    flags: int = 0
    # The group of the window, if it is not the root.
    purchase: int | None = None


# The houses that show the parts of a sprite layout: sets of several sizes, children, modifiers
# and registers. The same layouts serve here, where another colour and another stage go in.
LAYOUTS = tuple(
    name
    for name in drawn_houses.KINDS
    if name.startswith("sets of ")
    or name
    in (
        *("original sprites", "no ground", "children"),
        *("coloured", "own palette", "transparent", "opaque"),
    )
    or name in drawn_houses.registers()
    and name != "registers and colour"  # Which asks a callback of houses.
)
# An object has no stage, so that one set of each size shows the same.
OBJECT_LAYOUTS = tuple(name for name in LAYOUTS if not name.startswith("sets of "))


def of_feature(name: str, feature: int) -> tuple[tuple[bytes, ...], int | None]:
    """The groups of a house for another feature, and its root."""
    kind = drawn_houses.KINDS[name]
    groups = tuple(g[:1] + bytes((feature,)) + g[2:] for g in kind.groups)
    return groups, kind.root


def plain(feature: int, setid: int = 0, ground: Image | None = None) -> bytes:
    images = ground or Image(GROUND[4]), Image(WALLS[4])
    return layout(setid, *images, feature=feature)


def pictures(feature: int) -> tuple[bytes, ...]:
    """Layouts that a choice tells apart."""
    return tuple(
        layout(
            i,
            Image(GROUND[SIZES[i]]),
            Image(WALLS[SIZES[-1 - i]]),
            feature=feature,
        )
        for i in range(len(SIZES))
    )


def chosen(feature: int, variables: Sequence[tuple[int, int, int]]) -> bytes:
    return hashed(feature, len(SIZES), variables, range(len(SIZES)))


def founded(answer: int | None, picture: int = 0) -> Kind:
    """The answer to the callback for the foundation, beside a picture or none."""
    group = FAILED if answer is None else IS_RESULT | answer
    answers = {FOUNDATION_CALLBACK: group}
    groups = (
        plain(INDUSTRYTILES),
        by_callback(1, answers, picture, feature=INDUSTRYTILES),
    )
    return Kind(groups, 1, {0x0E: bytes((HAS_FOUNDATION,))})


def without_layout(substitute: int) -> Kind:
    no_layout = by_callback(1, {0: FAILED}, FAILED, feature=INDUSTRYTILES)
    return Kind((plain(INDUSTRYTILES), no_layout), 1, {0x08: bytes((substitute,))})


OVERRIDDEN = 5  # A tile of the original that the file replaces.


def industry_kinds() -> dict[str, Kind]:
    """The industry tiles, in the order of their local IDs."""
    water = Image(WATER_GROUND, custom=False)
    many = pictures(INDUSTRYTILES)
    made = {
        # The substitute's rows and frames.
        **{
            f"no groups, {gfx}": Kind(root=None, properties={0x08: bytes((gfx,))})
            for gfx in (*FRAMES, BY_FRAME[0])
        },
        "no layout": without_layout(CHIMNEY),
        "no layout, by frame": without_layout(SUGAR_MINE),
        "override": Kind(
            (plain(INDUSTRYTILES),), properties={0x09: bytes((OVERRIDDEN,))}
        ),
        "own foundation": Kind((plain(INDUSTRYTILES),)),
        "foundation failed": founded(None),
        "no foundation": founded(0),
        "foundation": founded(1),
        # The substitute then draws a foundation after all.
        "no foundation and no layout": founded(0, FAILED),
        "water ground": Kind((plain(INDUSTRYTILES, ground=water),)),
        "choice": Kind(
            (*many, chosen(INDUSTRYTILES, INDUSTRYTILE_VARIABLES)), len(many)
        ),
        "choice by industry": Kind(
            (*many, in_parent(chosen(INDUSTRYTILES, INDUSTRY_VARIABLES))), len(many)
        ),
    }
    for name in LAYOUTS:
        made[name] = Kind(*of_feature(name, INDUSTRYTILES))
    return made


def by_view(count: int) -> ObjectKind:
    """Another layout for each view."""
    many = pictures(OBJECTS)[:count]
    terms = adjusts((ADD, VIEW, 0, 0xFF))
    views = choice(OBJECTS, count, terms, {i: i for i in range(count)}, 0)
    return ObjectKind((*many, views), count, views=count)


def object_kinds() -> dict[str, ObjectKind]:
    """The objects, in the order of their local IDs."""
    ground = functools.partial(Image, custom=False)
    picture = (plain(OBJECTS),)
    water = (plain(OBJECTS, ground=ground(WATER_GROUND)),)
    no_layout = (*picture, by_callback(1, {0: FAILED}, FAILED, feature=OBJECTS))
    many, painted = pictures(OBJECTS), of_feature("coloured", OBJECTS)[0]
    choices = (*many, chosen(OBJECTS, OBJECT_VARIABLES))
    by_town = (*many, in_parent(chosen(OBJECTS, TOWN_VARIABLES)))
    made = {
        "plain": ObjectKind(picture),
        "two views": by_view(2),
        "four views": by_view(4),
        "two colours": ObjectKind(painted, flags=TWO_COLOURS),
        "no groups": ObjectKind(root=None),
        "no layout": ObjectKind(no_layout, 1),
        "choice": ObjectKind(choices, len(many), views=4),
        "large choice": ObjectKind(choices, len(many), views=2, size=(2, 3)),
        # The window has no object and no tile, so it could not look for the closest town.
        "choice by town": ObjectKind(by_town, len(many), purchase=2),
        "water ground": ObjectKind(water),
        "draws water": ObjectKind(picture, flags=DRAW_WATER),
        "draws water without a ground": ObjectKind(
            of_feature("no ground", OBJECTS)[0], flags=DRAW_WATER
        ),
        "no foundation": ObjectKind(picture, flags=HAS_NO_FOUNDATION),
        # Which only an object of the original turns into clear land.
        "no foundation on bare land": ObjectKind(
            (plain(OBJECTS, ground=ground(BARE_LAND)),), flags=HAS_NO_FOUNDATION
        ),
        "below a bridge": ObjectKind(choices, len(many), flags=ALLOW_UNDER_BRIDGE),
        "below a bridge without a layout": ObjectKind(
            no_layout, 1, flags=ALLOW_UNDER_BRIDGE
        ),
    }
    for name in OBJECT_LAYOUTS:
        made[name] = ObjectKind(*of_feature(name, OBJECTS))
    return made


INDUSTRY_KINDS, OBJECT_KINDS = industry_kinds(), object_kinds()
GFX = {name: NEW_INDUSTRYTILE_OFFSET + i for i, name in enumerate(INDUSTRY_KINDS)}
OBJECT_TYPES = {name: NEW_OBJECT_OFFSET + i for i, name in enumerate(OBJECT_KINDS)}


def substitute_of(kind: Kind) -> int:
    return kind.properties.get(0x08, bytes((MINE_TOWER,)))[0]


def newgrf() -> bytes:
    """The industry tiles and objects above."""
    file = File([info(GRFID)])
    file.add(texts(0xD000, b"Drawn objects", b"Drawn object"))
    sprite_sets(file, INDUSTRYTILES)
    for local, kind in enumerate(INDUSTRY_KINDS.values()):
        properties = {0x08: bytes((substitute_of(kind),)), **kind.properties}
        for prop, value in properties.items():
            file.add(grf_property(INDUSTRYTILES, local, prop, value))
        file.add(*kind.groups)
        if kind.root is not None:
            file.add(sprite_binding(INDUSTRYTILES, [local], [], kind.root))
    sprite_sets(file, OBJECTS)
    for local, thing in enumerate(OBJECT_KINDS.values()):
        width, height = thing.size
        for prop, value in (
            (0x08, GRFID),
            (0x09, word(0xD000)),
            (0x0A, word(0xD001)),
            (0x0B, b"\x0f"),  # In every climate.
            (0x0C, bytes((height << 4 | width,))),
            (0x10, word(thing.flags)),
            (0x16, b"\x01"),  # Its height.
            (0x17, bytes((thing.views,))),
        ):
            file.add(grf_property(OBJECTS, local, prop, value))
        file.add(*thing.groups)
        if thing.root is not None:
            window = [] if thing.purchase is None else [(PURCHASE, thing.purchase)]
            file.add(sprite_binding(OBJECTS, [local], window, thing.root))
    return grf(file.actions, 2)


def works_of_file() -> Iterator[Works]:
    """Each kind at each stage, and those with a choice at many places more."""
    for name, gfx in GFX.items():
        kind = INDUSTRY_KINDS[name]
        if kind.root is None or name == "no layout, by frame":
            frames = FRAMES.get(substitute_of(kind), range(8))
            yield from (Works(gfx, frame=frame) for frame in frames[::3])
            yield from (Works(gfx, stage, frame=6) for stage in STAGES)
            continue
        waters = WATERS if name == "water ground" else WATERS[:1]
        yield from (
            Works(gfx, stage, frame=stage * 5, water=water)
            for water, stage in itertools.product(waters, STAGES)
        )
        if name.startswith("choice"):
            yield from (Works(gfx, i % 4, frame=i * 37 % 256) for i in range(24))
    yield from (Works(OVERRIDDEN, stage) for stage in STAGES)
    yield from (Works(gfx, frame=9) for gfx in FRAMES)


def thing_of_file(
    name: str, owner: int = COMPANY, view: int = 0, frame: int = 0, water: int = DRY
) -> Thing:
    kind = OBJECT_KINDS[name]
    colours = 256 if kind.flags & TWO_COLOURS else len(COLOURS)
    type_ = OBJECT_TYPES[name]
    return Thing(type_, owner, view, frame, water, kind.size, colours)


def things_of_file() -> Iterator[Thing]:
    """Each kind of one tile in each view and on each class of water that it tells apart."""
    for name, kind in OBJECT_KINDS.items():
        if kind.size != (1, 1):
            continue
        waters = WATERS if "water" in name else WATERS[:1]
        for water, view in itertools.product(waters, range(kind.views)):
            yield thing_of_file(name, OWNERS[view % 2], view, water=water)
        more = 24 if "choice" in name else 12 if name == "two colours" else 0
        for i in range(more):
            view, frame = i % kind.views, i * 41 % 256
            yield thing_of_file(name, OWNERS[i // 3 % 2], view, frame)


SLOPED_OF_FILE: tuple[Look, ...] = (
    *(
        Works(GFX[name])
        for name in (
            *("no groups, 174", "no layout", "own foundation", "foundation failed"),
            *("no foundation", "foundation", "no foundation and no layout"),
        )
    ),
    *(
        thing_of_file(name)
        for name in (
            "plain",
            "no layout",
            "no foundation",
            "no foundation on bare land",
        )
    ),
)
# The objects below each bridge.
BRIDGED = ("below a bridge", "below a bridge without a layout", "below a bridge")


def bridges(estate: Estate, top: int) -> int:
    """Over the objects that allow it, along both axes and at three heights. Returns the row
    behind the bridges."""

    def place(at: int, axis: int, rise: int) -> None:
        step = WIDTH if axis else 1
        north = at + WIDTH + 1
        under: list[Tile | None] = [GRASS_LAND] * rise
        for name in BRIDGED:
            tile = north + step * (len(under) + 1)
            under += estate.make(tile, thing_of_file(name)).values()
        under += [GRASS_LAND] * rise
        estate.scene.bridge(north, axis, under, Heads(rise=rise))

    items: list[tuple[int, int, Callable[[int], None]]] = []
    for axis, rise in itertools.product(range(2), range(3)):
        length = len(BRIDGED) + 2 * rise + 4
        size = (5, length) if axis else (length, 5)
        items.append((*size, functools.partial(place, axis=axis, rise=rise)))
    return estate.scene.shelve(top, items)


BRIDGE_ROWS = range(76, 97)


def with_newgrf(estate: Estate) -> None:
    turned = [(OWNERS[view], view) for view in range(2)] * 3
    large_looks = [thing_of_file("large choice", *look) for look in turned]
    end = large(estate, PLAIN_ROWS, large_looks)
    if bridges(estate, BRIDGE_ROWS[0]) > BRIDGE_ROWS.stop:
        raise RuntimeError("no place for every bridge")
    looks = (*works_of_file(), *things_of_file())
    singles(estate, spots(estate.scene, range(end, BRIDGE_ROWS[0] - 1)), looks)
    on_slopes(estate, HILLY_ROWS, SLOPED_OF_FILE)


# Beside the tiles of `drawn_tiles`, whose scenes hide what stands on a tile.
AMONG_TILES: tuple[Look, ...] = (
    *(
        Works(gfx, frame=frame)
        for gfx in FRAMES
        for frame in (4, 20 % len(FRAMES[gfx]))
    ),
    Works(CHIMNEY, 1),
    *(
        Works(GFX[name], stage)
        for name in ("choice", "children", "opaque", "transparent", "drawn or not")
        for stage in (1, COMPLETED)
    ),
    Works(GFX["no groups, 174"], frame=30),
    Works(GFX["water ground"], water=CANAL),
    *(Thing(kind) for kind in (TRANSMITTER, LIGHTHOUSE, STATUE, OWNED_LAND)),
    *(
        thing_of_file(name)
        for name in (
            *("four views", "two colours", "no layout", "children", "opaque"),
            *("transparent", "drawn or not", "draws water"),
        )
    ),
)


def place(scene: Scene, rows: range) -> None:
    """Put these industries and objects into another module's scene."""
    estate = Estate(scene)
    own = [headquarters(COMPANY, size) for size in HEADQUARTERS_SIZES]
    end = large(estate, rows, own)
    singles(estate, spots(scene, range(end, rows.stop)), AMONG_TILES)
    scene.additions.append(lambda data: with_ids(estate.save(data)))


# Scenarios.


class Sight(NamedTuple):
    """A scenario with a scene: what it holds, and what stands on each slope."""

    fill: Callable[[Estate], None]
    sloped: Sequence[Look]
    # One for which every look stands on every slope.
    seed: int
    newgrf: bool = False
    # The kinds of objects that are transparent, by their bit.
    transparent: int = 0


TO_HOUSES, TO_BUILDINGS = 2, 4  # TransparencyOption.
SCENES = {
    "draw-tiles-industries": Sight(original, SLOPED, seed=1),
    "draw-tiles-industries-newgrf": Sight(
        with_newgrf,
        SLOPED_OF_FILE,
        seed=1,
        newgrf=True,
        transparent=1 << TO_HOUSES | 1 << TO_BUILDINGS,
    ),
}


def build(chunks: core.Chunks, sight: Sight) -> Estate:
    scene = Scene(chunks, sight.seed)
    outside = tuple(scene.height)
    scene.hills(HILLY_ROWS, 0.2)
    scene.plain(PLAIN_ROWS, 1)
    scene.settle(outside)
    estate = Estate(scene)
    sight.fill(estate)
    scene.grass(ROWS)
    drawn_tiles.check_heights(scene)
    check_slopes(estate, sight.sloped)
    return estate


ID_HEADER: list[savegame.Field] = [
    {"type": 6, "key": "grfid"},
    {"type": 4, "key": "entity_id"},
    {"type": 4, "key": "substitute_id"},
]


def with_ids(data: bytes, grfid: bytes = GRFID) -> bytes:
    """List the ID of each industry tile and object of the file."""
    number = int.from_bytes(grfid, "little")
    lists = (
        (
            "TIDS",
            NEW_INDUSTRYTILE_OFFSET,
            [substitute_of(kind) for kind in INDUSTRY_KINDS.values()],
        ),
        ("OBID", NEW_OBJECT_OFFSET, [0] * len(OBJECT_KINDS)),
    )
    for chunk, first, substitutes in lists:
        rows = {i: bytes(8) for i in range(first)}
        for local, substitute in enumerate(substitutes):
            rows[first + local] = struct.pack(">IHH", number, local, substitute)
        data = savegame.set_elements(data, chunk, ID_HEADER, rows)
    return data


def with_file(data: bytes) -> bytes:
    """List the file in a save."""
    row = savegame.NewGRFRow(FILENAME, GRFID, newgrf_drawing.md5sum(newgrf()))
    return savegame.set_newgrfs(data, [row])


def scene_save(source: Path, folder: Path, sight: Sight) -> Path:
    patched = folder / "patched.sav"
    climate = {"game_creation.landscape": drawn_tiles.ARCTIC}
    core.patch(source, patched, {"PATS": {0: climate}})
    data = patched.read_bytes()
    estate = build(savegame.parse_save(data), sight)
    data = savegame.set_map_arrays(data, estate.scene.arrays())
    # The scene without the file has a tile and an object of one that is missing.
    data = with_ids(estate.save(data), GRFID if sight.newgrf else b"GONE")
    if sight.newgrf:
        data = with_file(data)
    target = folder / "scene.sav"
    target.write_bytes(data)
    return target


def picker_save(save: Path, folder: Path) -> Path:
    """The save as if it had been played with the file."""
    target = folder / "objects.sav"
    target.write_bytes(with_file(save.read_bytes()))
    return target


def install_file(run_dir: Path) -> None:
    newgrf_drawing.install_file(run_dir, FILENAME, newgrf())


def scenarios(soak: bool) -> list[Scenario]:
    drawn = drawing.scenarios(soak)[0]
    return [
        {
            **drawn,
            "name": name,
            "save": str(SAVE),
            "settings": {
                "misc": {
                    **drawn["settings"]["misc"],
                    "transparency_options": sight.transparent,
                }
            },
        }
        for name, sight in SCENES.items()
    ]


def install(scenario: Scenario, run_dir: Path) -> None:
    if SCENES[scenario["name"]].newgrf:
        install_file(run_dir)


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
    for line in run["log"]:
        if f"[{FILENAME}:" in line:
            raise RuntimeError(f"{run['dir']}: {line}")
    drawn_tiles.check(scenario, run, mode, role, result)
