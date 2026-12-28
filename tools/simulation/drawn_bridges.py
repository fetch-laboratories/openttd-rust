"""A scene that shows how the bridges of a NewGRF are drawn (#1447): their heads, the tiles below
them with pillars, and the roads, tracks and wires on them.

The scene is built and checked as those of `drawn_tiles`, whose save, area and map arrays it
shares. Here every tile is a fixture, for a bridge needs land that is level at both ends. `cases`
reads the finished arrays and `CASES` names what the scene has to show, from the original's rules.
"""

import functools
import itertools
from collections.abc import Callable, Iterable, Iterator, Sequence
from pathlib import Path
from typing import Any, NamedTuple

from . import core, drawing, drawn_tiles, newgrf_drawing
from .drawn_tiles import (
    STATION_ID,
    WIDTH,
    Case,
    Heads,
    Part,
    Scenario,
    Scene,
    Sight,
    product,
)
from .newgrf_loading import grf, grf_property, info, word
from .tile_rules import (
    AXIS_X,
    AXIS_Y,
    BRIDGE,
    CLEAR,
    EDGE_ROADS,
    GRASS_LAND,
    RAIL,
    RAILS,
    RAILWAY,
    ROAD,
    STATION,
    STEEP,
    TRACKS,
    Tile,
    Transport,
    bridge_head,
    passage,
    rail,
    road,
    station,
)

AXES = (AXIS_X, AXIS_Y)
ROAD_KINDS: tuple[Transport, ...] = ("road", "tram", "both")
TRANSPORTS = (*RAILS, *ROAD_KINDS)

# BridgePieces.
NORTH, SOUTH, INNER_NORTH, INNER_SOUTH, MIDDLE_ODD, MIDDLE_EVEN = range(6)
# Of the original's bridge types: the first, and the concrete and girder ones, which have two
# tiles at most.
WOOD = 0
SHORT_TYPES = (1, 9)


# What a tile shows.


def bridge_piece(north: int, south: int) -> int:
    """`CalcBridgePiece`: the distances to the two heads."""
    if north == 1:
        return NORTH
    if south == 1:
        return SOUTH
    if north < south:
        return INNER_SOUTH if north & 1 else INNER_NORTH
    if north > south:
        return INNER_NORTH if south & 1 else INNER_SOUTH
    return MIDDLE_EVEN if north & 1 else MIDDLE_ODD


def transport_of(scene: Scene, end: int) -> Transport:
    kind = scene.member("m5", end) >> 2 & 3
    if kind == 0:
        return scene.member("m8", end) & 63
    has_road, has_tram = drawn_tiles.road_types(scene, end)
    return "both" if has_road and has_tram else "road" if has_road else "tram"


def is_head(scene: Scene, tile: int, direction: int) -> bool:
    m5 = scene.member("m5", tile)
    return scene.member("type", tile) >> 4 == BRIDGE and m5 & 0x83 == 0x80 | direction


def cases(scene: Scene, tile: int) -> Iterator[Case]:
    if scene.member("type", tile) & 0x0C:
        yield from span_cases(scene, tile)
    if scene.member("type", tile) >> 4 == BRIDGE and scene.member("m5", tile) & 0x80:
        direction, transport = scene.member("m5", tile) & 3, transport_of(scene, tile)
        kind = scene.member("m6", tile) >> 2 & 15
        yield ("typed head", kind, transport, direction, scene.top(tile)[0] != 0)


def span_cases(scene: Scene, tile: int) -> Iterator[Case]:
    axis = (scene.member("type", tile) >> 2 & 3) - 1
    step = WIDTH if axis else 1
    north, south = tile - step, tile + step
    while not is_head(scene, north, 2 - axis):
        north -= step
    while not is_head(scene, south, 3 * axis):
        south += step
    piece = bridge_piece((tile - north) // step, (south - tile) // step)
    transport, kind = (
        transport_of(scene, south),
        scene.member("m6", south) >> 2 & 15,
    )
    slope, z = scene.slope(tile)
    clearance = scene.top(south)[1] + 1 - z - (2 if slope & STEEP else bool(slope))
    below, m5 = scene.member("type", tile) >> 4, scene.member("m5", tile)
    yield ("piece", kind, transport, axis, piece)
    if below == CLEAR:
        yield ("deep pillars", kind, axis, clearance)
    elif below == STATION:
        yield ("pillars at station", kind, axis, piece, m5)
    elif kind in EDGE_TYPES:
        yield ("pillars at edge", *below_case(below, m5), EDGE_TYPES[kind], axis)


def below_case(below: int, m5: int) -> tuple[str, int]:
    """A tile that blocks pillars at some edges, by what decides on the edges."""
    if below == ROAD:
        return "road", m5 & 15
    if below == RAILWAY:
        return "track", m5 & 63
    return ("head", m5 & 1) if m5 & 0x80 else ("tunnel", m5 & 3)


def typed_cases(types: Iterable[int], transports: Sequence[Transport]) -> set[Case]:
    """Each piece and each head of bridge types."""
    return product("piece", types, transports, AXES, range(6)) | product(
        "typed head", types, transports, range(4), (False, True)
    )


# The types whose pillars `bridges_newgrf` puts at one edge, by DiagDirection.
EDGE_TYPES = {0: 0, 2: 1, 3: 2, 5: 3}
WHOLE, SINGLE, FIRST, EMPTY, NEAR = 4, 6, 8, 10, 7

CASES: dict[str, set[Case]] = {
    "whole table": typed_cases((WHOLE,), TRANSPORTS),
    "part of the table": typed_cases((SINGLE, FIRST, EMPTY), (RAIL, "road")),
    "long piece": product("piece", SHORT_TYPES, (RAIL, "road"), AXES, range(6)),
    "no far pillars": product("deep pillars", (NEAR,), AXES, range(1, 6)),
    # Those layouts of a station have a large building, which blocks the pillars at some corners.
    "whole table at station": product(
        *("pillars at station", (WHOLE,), AXES),
        *((INNER_NORTH, INNER_SOUTH), range(4, 8)),
    ),
    "pillars at road": product(
        "pillars at edge", ("road",), EDGE_ROADS, range(4), AXES
    ),
    "pillars at track": product("pillars at edge", ("track",), TRACKS, range(4), AXES),
    "pillars at passage": {
        ("pillars at edge", kind, d if kind == "tunnel" else d & 1, edge, 1 - (d & 1))
        for kind in ("tunnel", "head")
        for d in range(4)
        for edge in (d, d ^ 1)
    },
}


# Fixtures. Each has the size that it needs with the corners that it raises, and is placed on a
# plain at sea level.


class Fixture(NamedTuple):
    along: int
    across: int
    axis: int
    place: Callable[[int], None]  # Takes the northern tile.

    def size(self) -> tuple[int, int]:
        """Columns and rows."""
        size = self.along, self.across
        return size if self.axis == AXIS_X else size[::-1]


# Where the land around the area does not reach the plain.
FREE_COLUMNS, FREE_ROWS = range(99, 126), range(24, 126)


def pack(
    fixtures: Iterable[Fixture], taken: Iterable[tuple[int, int, int, int]]
) -> None:
    """Place each fixture in the first gap, the largest first. A taken place is a column, a row
    and a size."""
    used: set[tuple[int, int]] = set()

    def area(x: int, y: int, width: int, height: int) -> set[tuple[int, int]]:
        return set(itertools.product(range(x, x + width), range(y, y + height)))

    for place in taken:
        used |= area(*place)
    for fixture in sorted(fixtures, key=lambda f: (-min(f.size()), -max(f.size()))):
        width, height = fixture.size()
        for y, x in itertools.product(
            FREE_ROWS[: 1 - height], FREE_COLUMNS[: len(FREE_COLUMNS) + 1 - width]
        ):
            if (x, y) not in used and not used & (wanted := area(x, y, width, height)):
                used |= wanted
                fixture.place(y * WIDTH + x)
                break
        else:
            raise RuntimeError(f"no room for a fixture of {width} by {height} tiles")


def steps(axis: int) -> tuple[int, int]:
    """The next tile along an axis and across it."""
    return (WIDTH, 1) if axis else (1, WIDTH)


def crossing_of(transport: Transport, kind: int) -> Callable[[int], Tile]:
    """The heads of a bridge by their direction."""
    return functools.partial(bridge_head, transport=transport, bridge_type=kind)


def spans(
    scene: Scene, types: Iterable[int], transports: Iterable[Transport]
) -> Iterator[Fixture]:
    """Two bridges of each type and transport on each axis, which show every piece and head: a
    shorter one from inclined heads, and one from flat heads."""
    for kind, transport, axis in itertools.product(types, transports, AXES):
        make = crossing_of(transport, kind)
        for inclined, length in ((True, 3), (False, 5)):
            heads = Heads(inclined=inclined, make=make)
            under = [GRASS_LAND] * length
            yield Fixture(
                *(length + 3, 2, axis),
                functools.partial(scene.bridge, axis=axis, under=under, heads=heads),
            )


class Line(NamedTuple):
    """A bridge across a valley."""

    kind: int
    transport: Transport
    stations: bool = False


VALLEY, DEPTH = (
    22,
    4,
)  # Tiles between the heads, and levels that these stand above the sea.
VALLEYS = (
    Line(WHOLE, "road", stations=True),
    Line(NEAR, RAIL),
    Line(EMPTY, "both"),
)


def valley(scene: Scene, first: int, axis: int) -> None:
    """Parallel bridges between two ridges. `first` is the northern head of the first one."""
    step, across = steps(axis)
    corners = {
        first + a * step + c * across: a
        for a in range(VALLEY + 3)
        for c in range(2 * len(VALLEYS))
    }
    for corner, a in corners.items():
        from_ridge = min(max(a - 1, 0), max(VALLEY + 1 - a, 0))
        scene.height[corner] = max(0, DEPTH - from_ridge)
    for corner in corners:
        scene.lift_corner(corner, scene.height[corner])
    for c, line in enumerate(VALLEYS):
        north = first + 2 * c * across
        under: list[Tile | None] = [
            station(STATION_ID, 4 + (i // 2 + c) % 4, RAIL, False)
            if line.stations and scene.slope(north + i * step) == (0, 0)
            else GRASS_LAND
            for i in range(1, VALLEY + 1)
        ]
        make = crossing_of(line.transport, line.kind)
        scene.bridge(north, axis, under, Heads(make=make))


def valley_size(axis: int) -> tuple[int, int]:
    """With the land that comes down from the ridges, but only on one side of each axis."""
    size = VALLEY + 3 + DEPTH + 1, 2 * len(VALLEYS) + DEPTH
    return size if axis == AXIS_X else size[::-1]


def valleys(scene: Scene) -> list[tuple[int, int, int, int]]:
    """One along each axis, in the rows of the station; returns the places that they take."""
    taken = []
    top = STATION_ROWS[0] + DEPTH + 2
    for axis, column in ((AXIS_Y, FREE_COLUMNS[0]), (AXIS_X, 98)):
        width, height = valley_size(axis)
        valley(scene, top * WIDTH + column, axis)
        taken.append(
            (column - DEPTH - 1, top - DEPTH - 1, width + DEPTH + 1, height + DEPTH + 1)
        )
        top += height + DEPTH
    if top > FREE_ROWS.stop + DEPTH:
        raise RuntimeError(f"the valleys end at row {top}")
    return taken


def edge_pillars(scene: Scene) -> Iterator[Fixture]:
    """Bridges with pillars at one edge over roads and tracks that reach some edges."""
    below = [road(pieces) for pieces in EDGE_ROADS]
    below += [rail(tracks, RAIL) for tracks in TRACKS]
    under = [GRASS_LAND, *below, GRASS_LAND]
    for kind, axis in itertools.product(EDGE_TYPES, AXES):
        heads = Heads(rise=1, make=crossing_of(RAIL, kind))
        yield Fixture(
            *(len(under) + 3, 2, axis),
            functools.partial(scene.bridge, axis=axis, under=under, heads=heads),
        )
    for axis, bridged, turned in itertools.product(AXES, (False, True), (0, 1)):
        yield Fixture(
            *(7, 7, axis),
            functools.partial(crossed_passage, scene, axis, bridged, turned),
        )


def crossed_passage(
    scene: Scene, axis: int, bridged: bool, turned: int, at: int
) -> None:
    """A tunnel or a bridge with a bridge over each of its ends, whose pillars stand at the edge
    of the entrance or at another."""
    step, across = steps(axis)
    north = at + step + 3 * across
    if bridged:
        make = crossing_of(RAIL, WOOD)
        scene.bridge(north, axis, [GRASS_LAND] * 2, Heads(make=make))
    else:
        scene.tunnel(north, axis, lambda d: passage(d, RAIL))
    by_edge = {edge: kind for kind, edge in EDGE_TYPES.items()}
    for end, direction in ((north, 2 - axis), (north + 3 * step, 3 * axis)):
        make = crossing_of("road", by_edge[direction ^ turned])
        under = [GRASS_LAND, None, GRASS_LAND]
        first = end - 2 * across
        scene.bridge(first, 1 - axis, under, Heads(rise=1, make=make))


def place(scene: Scene, _part: Part) -> int:
    taken = valleys(scene)
    fixtures = (
        *spans(scene, (WHOLE,), TRANSPORTS),
        *spans(scene, (SINGLE, FIRST, EMPTY), (RAIL, "road")),
        *spans(scene, SHORT_TYPES, (RAIL, "road")),
        *edge_pillars(scene),
    )
    pack(fixtures, taken)
    return FREE_ROWS.stop


# The NewGRF of `draw-tiles-bridges-custom`: bridge properties alone, so that roads and tracks
# keep the original's types and take their decks from `SPR_BRIDGE_DECKS_*`.

BRIDGES = 6  # GSF_BRIDGES.
GRFID, FILENAME = b"DB47", "drawn-bridges.grf"
HEAD, PIECES = 6, 7
MAXIMUM_LENGTH, SPRITE_TABLES, FLAGS, PILLARS = 0x0A, 0x0D, 0x0E, 0x15
# The original's own sprites of bridges, and its recolourings of structures.
FIRST_SPRITE, SPRITES, FIRST_PALETTE = 0x985, 0x9F, 795
OPAQUE = 1 << 14  # Of a palette, and a bit of the sprite in the game.


def sprite_table(kind: int, piece: int, empty: bool) -> bytes:
    """Eight rows of four sprites, no two of which are alike nearby. With `empty`, some are 0:
    decks, roofs and pillars, a roof of which only a flag is set, and such a pillar."""
    table = b""
    for i in range(32):
        n = kind * 37 + piece * 32 + i
        sprite, palette = FIRST_SPRITE + n % SPRITES, FIRST_PALETTE + n % 7
        if n % 3 == 0:
            palette = 0
        if empty and piece < HEAD:
            choice = (i // 4 + piece) % 4
            if i % 4 == choice:
                sprite, palette = 0, 0
            elif choice == 3 and i % 4 in (1, 2):
                sprite, palette = 0, OPAQUE
        table += word(sprite) + word(palette)
    return table


def tables(kind: int, first: int, count: int, empty: bool = False) -> bytes:
    pieces = range(first, first + count)
    contents = b"".join(sprite_table(kind, piece, empty) for piece in pieces)
    return grf_property(BRIDGES, kind, SPRITE_TABLES, bytes((first, count)) + contents)


def bridges_newgrf() -> bytes:
    """Pillars at one edge, two of them with sprites of their own, set before and after; one type
    with whole tables and no flags for the pillars; two with a part of the tables; one with empty
    sprites; one without the pillars at the back; and
    some that may be longer."""
    file = newgrf_drawing.File([info(GRFID)])
    flags = {
        kind: grf_property(
            BRIDGES, kind, PILLARS, bytes((HEAD,)) + bytes((1 << 4 + edge,)) * 2 * HEAD
        )
        for kind, edge in EDGE_TYPES.items()
    }
    file.add(flags[0], flags[2], flags[3], tables(3, 0, PIECES))
    file.add(tables(5, 0, PIECES), flags[5], tables(WHOLE, 0, PIECES))
    file.add(tables(SINGLE, INNER_NORTH, 1), tables(SINGLE, HEAD, 1))
    file.add(tables(FIRST, 0, 1), tables(EMPTY, 0, PIECES, empty=True))
    file.add(grf_property(BRIDGES, NEAR, FLAGS, b"\1"))
    for kind in SHORT_TYPES:
        file.add(grf_property(BRIDGES, kind, MAXIMUM_LENGTH, b"\5"))
    for kind in (2, 3, NEAR):
        file.add(grf_property(BRIDGES, kind, MAXIMUM_LENGTH, b"\xff"))  # Any.
    return grf(file.actions, 2)


STATION_ROWS = range(62, 126)
SCENES = {
    "draw-tiles-bridges-custom": Sight(
        (Part(range(18, 127), "bridges", level=0, place=place),),
        tuple(CASES),
        station_rows=STATION_ROWS,
        file=(FILENAME, GRFID, bridges_newgrf()),
    ),
}


def census(scene: Scene, claims: Iterable[str]) -> dict[str, tuple[int, int]]:
    return drawn_tiles.census(scene, claims, CASES, cases)


def scenarios(soak: bool) -> list[Scenario]:
    return drawn_tiles.scene_scenarios(SCENES)


def install(scenario: Scenario, run_dir: Path) -> None:
    drawn_tiles.install_file(SCENES[scenario["name"]], run_dir)


game_args = drawn_tiles.game_args
game_environment = drawn_tiles.game_environment
check = drawn_tiles.check


def prepare(scenario: Scenario, job: core.Job, result: dict[str, Any]) -> Scenario:
    source = drawing.comparable_save(scenario, job)
    sight = SCENES[scenario["name"]]
    scene = drawn_tiles.scene_save(source, source.parent, sight, census)
    return dict(scenario, save=str(scene))
