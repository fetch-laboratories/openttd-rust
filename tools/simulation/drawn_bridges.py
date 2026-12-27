"""Scenes that show how bridges and tunnels are drawn (#1447): their heads, the tiles below them
with pillars, and the roads, tracks and wires on them.

The scenes are built and checked as those of `drawn_tiles`, whose save, area and map arrays they
share. Here every tile is a fixture, for a bridge needs land that is level at both ends. `cases`
reads the finished arrays and `CASES` names what a scene has to show, from the original's rules.
"""

import functools
import itertools
from collections.abc import Callable, Iterable, Iterator, Sequence
from pathlib import Path
from typing import Any, NamedTuple

from . import core, drawing, drawn_tiles, newgrf_drawing
from .drawn_tiles import (
    STATION_ID,
    TO_CATENARY,
    WIDTH,
    Case,
    Heads,
    Part,
    Scenario,
    Scene,
    Sight,
    debug_view,
    product,
)
from .newgrf_loading import grf, grf_property, info, word
from .tile_rules import (
    AXIS_X,
    AXIS_Y,
    BRIDGE,
    CANAL,
    CLEAR,
    EDGE_ROADS,
    GRASS_LAND,
    INCLINED,
    MAGLEV,
    MONORAIL,
    OPEN,
    RAIL,
    RAILS,
    RAILWAY,
    ROAD,
    SEA,
    SLOPES,
    STATION,
    STEEP,
    STEPS,
    TRACKS,
    WATER,
    Tile,
    Transport,
    bridge_foundation,
    bridge_head,
    bridge_head_slope,
    founded,
    passage,
    rail,
    road,
    slope_of,
    station,
    water,
)

AXES = (AXIS_X, AXIS_Y)
ROAD_KINDS: tuple[Transport, ...] = ("road", "tram", "both")
TRANSPORTS = (*RAILS, *ROAD_KINDS)

# BridgePieces.
NORTH, SOUTH, INNER_NORTH, INNER_SOUTH, MIDDLE_ODD, MIDDLE_EVEN = range(6)
# The original's bridge types: wood, concrete, arched girder, three suspension bridges, three
# cantilever ones, girder and three tubular ones. Two of them have two tiles at most.
TYPES = range(13)
SHORT_TYPES = (1, 9)
# Three that may have any length. The tubular one has the pillars of the cantilever ones.
WOOD, SUSPENSION, TUBULAR = 0, 4, 10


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
    if kind == 2:
        return "water"
    has_road, has_tram = drawn_tiles.road_types(scene, end)
    return "both" if has_road and has_tram else "road" if has_road else "tram"


def is_head(scene: Scene, tile: int, direction: int) -> bool:
    m5 = scene.member("m5", tile)
    return scene.member("type", tile) >> 4 == BRIDGE and m5 & 0x83 == 0x80 | direction


def has_snow(scene: Scene, tile: int) -> int:
    return scene.member("m7", tile) >> 5 & 1


def is_reserved(scene: Scene, tile: int) -> int:
    return scene.member("m5", tile) >> 4 & 1


def cases(scene: Scene, tile: int) -> Iterator[Case]:
    if scene.member("type", tile) & 0x0C:
        yield from span_cases(scene, tile)
    if scene.member("type", tile) >> 4 == BRIDGE:
        if scene.member("m5", tile) & 0x80:
            yield from head_cases(scene, tile)
        else:
            yield from tunnel_cases(scene, tile)


def tunnel_cases(scene: Scene, tile: int) -> Iterator[Case]:
    direction, transport = scene.member("m5", tile) & 3, transport_of(scene, tile)
    yield ("tunnel", transport, direction, has_snow(scene, tile))
    if isinstance(transport, int) and is_reserved(scene, tile):
        yield ("reserved tunnel", transport, direction)


def head_cases(scene: Scene, tile: int) -> Iterator[Case]:
    direction, transport = scene.member("m5", tile) & 3, transport_of(scene, tile)
    slope, snow = scene.slope(tile)[0], has_snow(scene, tile)
    top, level = scene.top(tile)
    if transport == "water":
        yield ("aqueduct head", direction, snow)
    else:
        kind = scene.member("m6", tile) >> 2 & 15
        yield ("typed head", kind, transport, direction, top != 0)
        yield ("head", transport, direction, top != 0)
        yield ("head slope", direction, slope)
        yield ("head ground", direction, top != 0, snow)
        if isinstance(transport, int) and is_reserved(scene, tile):
            yield ("reserved head", transport, direction, top != 0)
    dx, dy = STEPS[direction]
    beside = tile + dy * WIDTH + dx
    if level == 0 and not snow and scene.member("type", beside) >> 4 == WATER:
        yield ("head by water", direction, slope, scene.member("m1", beside) >> 5 & 3)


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
    if transport == "water":
        yield ("aqueduct", axis, min(clearance, 3))
        return
    yield ("span", transport, axis)
    yield ("piece", kind, transport, axis, piece)
    if isinstance(transport, int):
        yield (
            *("reserved span", axis),
            *(is_reserved(scene, north), is_reserved(scene, south)),
        )
        if is_reserved(scene, north):
            yield ("reserved piece", transport, axis)
    if below == CLEAR:
        yield ("pillars", kind, axis, slope, clearance)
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


def typed_cases(
    types: Iterable[int], transports: Sequence[Transport], both_heads: bool = True
) -> tuple[set[Case], set[Case]]:
    """Each piece and each head of bridge types. The short ones have two pieces."""
    pieces, heads = set(), set()
    for kind in types:
        shown = (NORTH, SOUTH) if kind in SHORT_TYPES else range(6)
        pieces |= product("piece", (kind,), transports, AXES, shown)
        heads |= product("typed head", (kind,), transports, range(4), (False, True))
    return pieces, heads


# The types whose pillars `bridges_newgrf` puts at one edge, by DiagDirection.
EDGE_TYPES = {0: 0, 2: 1, 3: 2, 5: 3}
WHOLE, SINGLE, FIRST, EMPTY, NEAR = 4, 6, 8, 10, 7

PLAIN_PIECES, PLAIN_HEADS = typed_cases(TYPES, (RAIL, "road"))
FAST_PIECES, FAST_HEADS = typed_cases(TYPES, (MONORAIL, MAGLEV))
WHOLE_PIECES, WHOLE_HEADS = typed_cases((WHOLE,), TRANSPORTS)
PART_PIECES, PART_HEADS = typed_cases((SINGLE, FIRST, EMPTY), (RAIL, "road"))
VALID_HEADS = {(d, s) for d in range(4) for s in SLOPES if bridge_head_slope(d, s)}

CASES: dict[str, set[Case]] = {
    "piece": PLAIN_PIECES,
    "typed head": PLAIN_HEADS,
    "fast piece": FAST_PIECES,
    "fast head": FAST_HEADS,
    "span": product("span", TRANSPORTS, AXES),
    "head": product("head", TRANSPORTS, range(4), (False, True)),
    "head slope": {("head slope", *head) for head in VALID_HEADS},
    "head ground": product("head ground", range(4), (False, True), range(2)),
    "head by water": {
        ("head by water", d, s, SEA)
        for d, s in VALID_HEADS
        if founded(s, bridge_foundation(s, d & 1))[1] == 0
    }
    | {("head by water", d, INCLINED[d ^ 2], CANAL) for d in range(4)},
    "aqueduct": product("aqueduct", AXES, range(1, 4)),
    "aqueduct head": product("aqueduct head", range(4), range(2)),
    # The reservations of both heads differ while a train leaves the bridge.
    "reserved span": product("reserved span", AXES, range(2), range(2)),
    "reserved piece": product("reserved piece", (MONORAIL, MAGLEV), AXES),
    "reserved head": product(
        "reserved head", (MONORAIL, MAGLEV), range(4), (False, True)
    ),
    # With sprites of its own, the plain track differs on a flat and on a sloped ramp.
    "reserved ramp": product("reserved head", (RAIL,), range(4), (False, True)),
    "tunnel": product("tunnel", TRANSPORTS, range(4), range(2)),
    "reserved tunnel": product("reserved tunnel", RAILS, range(4)),
    "pillars": product("pillars", (WOOD,), AXES, SLOPES, range(1, 4)),
    # Those layouts of a station have a large building, which blocks the pillars at some corners.
    "pillars at station": product(
        *("pillars at station", (WOOD, SUSPENSION, TUBULAR), AXES),
        *((INNER_NORTH, INNER_SOUTH), range(4, 8)),
    ),
    # What `bridges_newgrf` changes.
    "whole table": WHOLE_PIECES | WHOLE_HEADS,
    "part of the table": PART_PIECES | PART_HEADS,
    "long piece": product("piece", SHORT_TYPES, (RAIL, "road"), AXES, range(6)),
    "no far pillars": product("deep pillars", (NEAR,), AXES, range(1, 6)),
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
    fixtures: Iterable[Fixture], taken: Iterable[tuple[int, int, int, int]] = ()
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


def crossing_of(
    transport: Transport,
    kind: int,
    snow: tuple[bool, bool] = (False, False),
    reserved: tuple[bool, bool] = (False, False),
) -> Callable[[int], Tile]:
    """The heads of a bridge by their direction; snow and reservation are of the northern and of
    the southern one."""

    def head(direction: int) -> Tile:
        south = direction in (0, 3)
        return bridge_head(
            direction, transport, kind, snow=snow[south], reserved=reserved[south]
        )

    return head


def spans(
    scene: Scene,
    types: Iterable[int],
    transports: Iterable[Transport],
    reserved: bool = False,
    long: bool = False,
) -> Iterator[Fixture]:
    """Two bridges of each type and transport on each axis, which show every piece and head: a
    shorter one from inclined heads, and one from flat heads."""
    for kind, transport, axis in itertools.product(types, transports, AXES):
        lengths = (1, 2) if kind in SHORT_TYPES and not long else (3, 5)
        make = crossing_of(transport, kind, reserved=(reserved, reserved))
        for inclined, length in zip((True, False), lengths, strict=True):
            heads = Heads(inclined=inclined, make=make)
            under = [GRASS_LAND] * length
            yield Fixture(
                *(length + 3, 2, axis),
                functools.partial(scene.bridge, axis=axis, under=under, heads=heads),
            )


class Line(NamedTuple):
    """A bridge across a valley. The land below one that is carved shows `pillars`."""

    kind: int
    transport: Transport
    carved: bool = False
    stations: bool = False
    reserved: tuple[bool, bool] = (False, False)


VALLEY, DEPTH = (
    22,
    4,
)  # Tiles between the heads, and levels that these stand above the sea.
VALLEYS = (
    Line(TUBULAR, "tram", stations=True),
    Line(WOOD, "both", stations=True),
    Line(SUSPENSION, "road", stations=True),
    Line(WOOD, "water"),
    *(
        Line(WOOD, kind, carved=True, reserved=(kind < 2, kind % 2 == 0))
        for kind in RAILS
        if isinstance(kind, int)
    ),
)
CUSTOM_VALLEYS = (
    Line(WHOLE, "road", stations=True),
    Line(NEAR, RAIL),
    Line(EMPTY, "both"),
)


def valley(scene: Scene, first: int, axis: int, lines: Sequence[Line]) -> None:
    """Parallel bridges between two ridges. `first` is the northern head of the first one."""
    step, across = steps(axis)
    corners = {
        first + a * step + c * across: (a, c)
        for a in range(VALLEY + 3)
        for c in range(2 * len(lines))
    }
    for corner, (a, c) in corners.items():
        from_ridge = min(max(a - 1, 0), max(VALLEY + 1 - a, 0))
        scene.height[corner] = max(0, DEPTH - from_ridge)
        # An aqueduct starts on slopes.
        if lines[c // 2].transport == "water" and a in (0, VALLEY + 2):
            scene.height[corner] += 1
    carve(
        scene,
        axis,
        {
            corner: 1 < a < VALLEY + 1 and lines[c // 2].carved
            for corner, (a, c) in corners.items()
        },
        [
            tile
            for tile, (a, c) in corners.items()
            if 1 <= a <= VALLEY and c % 2 == 0 and lines[c // 2].carved
        ],
    )
    for corner in corners:
        scene.lift_corner(corner, scene.height[corner])
    for c, line in enumerate(lines):
        north = first + 2 * c * across
        under: list[Tile | None] = [
            station(STATION_ID, 4 + (i // 2 + c) % 4, RAIL, False)
            if line.stations and scene.slope(north + i * step) == (0, 0)
            else GRASS_LAND
            for i in range(1, VALLEY + 1)
        ]
        make = crossing_of(line.transport, line.kind, reserved=line.reserved)
        scene.bridge(north, axis, under, Heads(make=make))


def carve(
    scene: Scene, axis: int, corners: dict[int, bool], tiles: Sequence[int]
) -> None:
    """Move single corners, those that are true, until the tiles show every slope at one to
    three levels below the bridges over them. No neighbours come to differ by two levels."""
    if not tiles:
        return
    wanted = {case[3:] for case in CASES["pillars"] if case[2] == axis}
    judges = frozenset(tiles)
    shown = {tile: pillar_case(scene, tile) for tile in tiles}
    free = [corner for corner, moves in corners.items() if moves]
    height = scene.height
    for _ in range(400_000):
        missing = len(wanted - set(shown.values()))
        if not missing:
            return
        corner, move = scene.rng.choice(free), scene.rng.choice((-1, 1))
        new = height[corner] + move
        near = (corner - 1, corner + 1, corner - WIDTH, corner + WIDTH)
        if not 0 <= new <= DEPTH or any(
            at in corners and abs(height[at] - new) > 1 for at in near
        ):
            continue
        height[corner] = new
        around = [
            tile
            for tile in (corner, corner - 1, corner - WIDTH, corner - WIDTH - 1)
            if tile in judges
        ]
        before = {tile: shown[tile] for tile in around}
        shown.update({tile: pillar_case(scene, tile) for tile in around})
        if len(wanted - set(shown.values())) > missing:
            height[corner] -= move
            shown.update(before)
    raise RuntimeError(f"a valley lacks {sorted(wanted - set(shown.values()))}")


def pillar_case(scene: Scene, tile: int) -> tuple[int, int]:
    height, south = scene.height, tile + WIDTH
    slope, z = slope_of(
        height[tile + 1], height[south + 1], height[south], height[tile]
    )
    return slope, DEPTH + 1 - z - (2 if slope & STEEP else bool(slope))


def valley_size(lines: Sequence[Line], axis: int) -> tuple[int, int]:
    """With the land that comes down from the ridges, but only on one side of each axis."""
    size = VALLEY + 3 + DEPTH + 1, 2 * len(lines) + DEPTH
    return size if axis == AXIS_X else size[::-1]


def valleys(scene: Scene, lines: Sequence[Line]) -> list[tuple[int, int, int, int]]:
    """One along each axis, in the rows of the station; returns the places that they take."""
    taken = []
    top = STATION_ROWS[0] + DEPTH + 2
    for axis, column in ((AXIS_Y, FREE_COLUMNS[0]), (AXIS_X, 98)):
        width, height = valley_size(lines, axis)
        valley(scene, top * WIDTH + column, axis, lines)
        taken.append(
            (column - DEPTH - 1, top - DEPTH - 1, width + DEPTH + 1, height + DEPTH + 1)
        )
        top += height + DEPTH
    if top > FREE_ROWS.stop + DEPTH:
        raise RuntimeError(f"the valleys end at row {top}")
    return taken


def inclined_heads(scene: Scene) -> Iterator[Fixture]:
    """A short bridge for each transport."""
    for transport, axis in itertools.product(TRANSPORTS, AXES):
        is_rail = isinstance(transport, int)
        heads = Heads(
            inclined=True,
            make=crossing_of(transport, WOOD, reserved=(is_rail, is_rail)),
        )
        yield Fixture(
            *(4, 2, axis),
            functools.partial(scene.bridge, axis=axis, under=[GRASS_LAND], heads=heads),
        )


def head_slopes(scene: Scene) -> Iterator[Fixture]:
    """Bridges between every slope that a head can stand on. Land around a steep slope rises too,
    so those of one axis stand together."""
    for axis in AXES:
        north, south = 2 - axis, 3 * axis
        pairs: list[tuple[int, int]] = []
        for lifted in (False, True):
            sides = [
                [
                    slope
                    for d, slope in sorted(VALID_HEADS)
                    if d == direction
                    and bool(founded(slope, bridge_foundation(slope, axis))[1])
                    == lifted
                ]
                for direction in (north, south)
            ]
            pairs += zip(*sides, strict=True)
        bridges = []
        for number, slopes in enumerate(pairs):
            transport = TRANSPORTS[number % len(TRANSPORTS)]
            snow = number // 2 % 2 == 0
            bridges.append(
                (slopes, crossing_of(transport, WOOD, snow=(snow, not snow)))
            )
        yield Fixture(
            *(13, 3 * -(-len(bridges) // 2) + 1, axis),
            functools.partial(place_heads, scene, axis, bridges),
        )


# The slopes below the northern and the southern head, and the heads by their direction.
Ends = tuple[tuple[int, int], Callable[[int], Tile]]


def place_heads(
    scene: Scene,
    axis: int,
    bridges: Sequence[Ends],
    at: int,
) -> None:
    step, across = steps(axis)
    for number, ends in enumerate(bridges):
        row, column = divmod(number, 2)
        north = at + (1 + 6 * column) * step + (1 + 3 * row) * across
        bridge_on_slopes(scene, north, axis, ends, [GRASS_LAND] * 2)


def bridge_on_slopes(
    scene: Scene,
    north: int,
    axis: int,
    ends: Ends,
    under: Sequence[Tile],
) -> None:
    """A bridge between a slope at either end, on a plain."""
    slopes, make = ends
    south = north + steps(axis)[0] * (len(under) + 1)
    z = scene.slope(north)[1]
    for tile, slope in ((north, slopes[0]), (south, slopes[1])):
        corners = (tile + 1, tile + WIDTH + 1, tile + WIDTH, tile)  # W, S, E and N.
        for bit, corner in enumerate(corners):
            if slope >> bit & 1:
                highest = slope & STEEP and not slope >> (bit ^ 2) & 1
                scene.lift_corner(corner, z + (2 if highest else 1))
    for tile, direction in ((north, 2 - axis), (south, 3 * axis)):
        scene.put(tile, make(direction), fixed=True)
    for i, values in enumerate(under, 1):
        tile = north + steps(axis)[0] * i
        scene.members["type"][tile] |= axis + 1 << 2
        scene.put(tile, values, fixed=True)


def heads_by_water(scene: Scene) -> Iterator[Fixture]:
    """At sea level, beside the sea and beside a canal."""
    for axis in AXES:
        sides = [
            sorted(case[2] for case in CASES["head by water"] if case[1::2] == (d, SEA))
            for d in (2 - axis, 3 * axis)
        ]
        looks = [(slopes, SEA) for slopes in zip(*sides, strict=True)]
        own = INCLINED[3 * axis], INCLINED[2 - axis]  # Which fall towards the bridge.
        looks.append((own, CANAL))
        for number, (slopes, water_class) in enumerate(looks):
            make = crossing_of(TRANSPORTS[number], WOOD)
            under = [water(OPEN, water_class)] * 2
            yield Fixture(
                *(5, 2, axis),
                functools.partial(
                    bridge_on_slopes,
                    *(scene,),
                    axis=axis,
                    ends=(slopes, make),
                    under=under,
                ),
            )
        for snow in ((False, True), (True, False)):
            make = crossing_of("water", WOOD, snow=snow)
            yield Fixture(
                *(5, 2, axis),
                functools.partial(
                    scene.bridge,
                    axis=axis,
                    under=[GRASS_LAND] * 2,
                    heads=Heads(inclined=True, make=make),
                ),
            )


def tunnels(scene: Scene) -> Iterator[Fixture]:
    """One end of each has snow. The rail ends are reserved in turn."""
    for axis, transport, snow in itertools.product(AXES, TRANSPORTS, (False, True)):

        def entrance(d: int, t: Transport = transport, s: bool = snow) -> Tile:
            snowy = s == (d in (0, 3))
            return passage(d, t, snow=snowy, reserved=isinstance(t, int) and snowy)

        yield Fixture(
            *(5, 2, axis),
            functools.partial(scene.tunnel, axis=axis, entrance=entrance),
        )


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


def place_types(
    transports: Sequence[Transport], reserved: bool
) -> Callable[[Scene, Part], int]:
    def place(scene: Scene, part: Part) -> int:
        pack(spans(scene, TYPES, transports, reserved))
        return FREE_ROWS.stop

    return place


def place_ground(scene: Scene, part: Part) -> int:
    taken = valleys(scene, VALLEYS)
    fixtures = (
        *(*head_slopes(scene), *inclined_heads(scene)),
        *(*heads_by_water(scene), *tunnels(scene)),
    )
    pack(fixtures, taken)
    return FREE_ROWS.stop


def place_custom(scene: Scene, part: Part) -> int:
    taken = valleys(scene, CUSTOM_VALLEYS)
    fixtures = (
        *spans(scene, (WHOLE,), TRANSPORTS),
        *spans(scene, (SINGLE, FIRST, EMPTY), (RAIL, "road")),
        *spans(scene, SHORT_TYPES, (RAIL, "road"), long=True),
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


def part(place: Callable[[Scene, Part], int]) -> tuple[Part]:
    return (Part(range(18, 127), "bridges", level=0, place=place),)


RESERVED = {"gui": {"show_track_reservation": "true"}}
GROUND = part(place_ground)
GROUND_CLAIMS = (
    *("span", "head", "head slope", "head ground", "head by water", "aqueduct"),
    *("aqueduct head", "reserved span", "tunnel", "reserved tunnel", "pillars"),
    *("pillars at station", "reserved ramp"),
)
SCENES: dict[str, Sight] = {
    "draw-tiles-bridges": Sight(
        part(place_types((RAIL, "road"), False)), ("piece", "typed head")
    ),
    "draw-tiles-bridges-fast": Sight(
        part(place_types((MONORAIL, MAGLEV), True)),
        ("fast piece", "fast head", "reserved piece", "reserved head"),
        RESERVED,
    ),
    "draw-tiles-bridges-ground": Sight(
        GROUND, GROUND_CLAIMS, RESERVED, station_rows=STATION_ROWS
    ),
    "draw-tiles-bridges-transparent": Sight(
        GROUND,
        GROUND_CLAIMS,
        debug_view(invisible=False),
        station_rows=STATION_ROWS,
    ),
    # With invisible wires none would be drawn, wherever the bridge's own test stood.
    "draw-tiles-bridges-invisible": Sight(
        GROUND,
        GROUND_CLAIMS,
        debug_view(invisible=True, solid=1 << TO_CATENARY),
        station_rows=STATION_ROWS,
    ),
    "draw-tiles-bridges-newgrf": Sight(
        GROUND, GROUND_CLAIMS, RESERVED, newgrf=True, station_rows=STATION_ROWS
    ),
    "draw-tiles-bridges-newgrf-partial": Sight(
        GROUND,
        GROUND_CLAIMS,
        RESERVED,
        newgrf=True,
        partial=True,
        station_rows=STATION_ROWS,
    ),
    "draw-tiles-bridges-custom": Sight(
        part(place_custom),
        (
            *("whole table", "part of the table", "long piece", "no far pillars"),
            *("whole table at station", "pillars at road", "pillars at track"),
            "pillars at passage",
        ),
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
