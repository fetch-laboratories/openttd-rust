"""Scenes that show how each type of tile is drawn: land, water, rail and catenary (#1447).

A scene is a save whose map arrays this module writes. It takes a played map, fills the
largest part of it that has no building, and leaves the rest and nearly every pool alone. The
save stays paused, so no tile loop changes it, and the exit save shows that the game kept
every byte of it. Only tiles that the game can reach go in: `Scene.fill` and the fixtures take
the original's own rules for tracks on slopes, floods, fences, bridges and the like.

Heights are pseudo-random, so every slope occurs beside every other. `Scene.fill` gives each
tile the choice that shows most of what the scene has not shown yet. `cases` then reads the
finished arrays and names what each tile shows, and a scene stops if one of the cases that it
claims (`CASES`, `SCENES`) is missing: an equal image of an empty field proves nothing.

`draw-tiles-*` draw the scenes, with transparent and with invisible objects and with a NewGRF
too. `draw-generated-*` draw a generated map of each other climate on its first tick.
"""

import functools
import itertools
import random
import struct
from collections import Counter
from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence
from pathlib import Path
from typing import Any, NamedTuple

from . import core, drawing, newgrf_drawing, savegame
from .core import ROOT
from .newgrf_loading import grf, grf_property, info, param

Scenario = dict[str, Any]
Case = tuple[Any, ...]
Tile = dict[str, int]

SAVE = ROOT / "migration/saves/padhattan-ridge-1996.sav"
BLITTER = "8bpp-optimized"
WIDTH = 128
# Clear land, trees and water only: 34 by 109 tiles.
COLUMNS, ROWS = range(93, 127), range(18, 127)
# The heights of these corners belong to tiles outside the area too.
EDGE_X, EDGE_Y = (93, 127), (18, 127)

# Map chunks by the member of the tile that they hold, and its bytes.
ARRAYS = {
    "type": ("MAPT", 1),
    "height": ("MAPH", 1),
    "m1": ("MAPO", 1),
    "m2": ("MAP2", 2),
    "m3": ("M3LO", 1),
    "m4": ("M3HI", 1),
    "m5": ("MAP5", 1),
    "m6": ("MAPE", 1),
    "m7": ("MAP7", 1),
    "m8": ("MAP8", 2),
}
# TileType.
CLEAR, RAILWAY, ROAD, TREES, STATION, WATER, BRIDGE = 0, 1, 2, 4, 5, 6, 9
COMPANY, NOBODY, SEA_OWNER = 0, 16, 17
SEA, CANAL, RIVER, DRY = range(4)  # WaterClass.
OPEN, COAST, LOCK, SHIP_DEPOT = range(4)  # WaterTileType.
RAIL, ELECTRIC, MONORAIL, MAGLEV = range(4)
AXIS_X, AXIS_Y = 0, 1
# DiagDirection: NE, SE, SW, NW.
STEPS = ((-1, 0), (0, 1), (1, 0), (0, -1))
NEIGHBOURS = tuple(
    (dx, dy) for dy in (-1, 0, 1) for dx in (-1, 0, 1) if (dx, dy) != (0, 0)
)

# Corners are W, S, E and N, and each is a bit of a slope. A steep slope adds 16, and one with
# a levelled half adds 32 and the corner of that half.
W, S, E, N = range(4)
STEEP, HALFTILE = 16, 32
STEEP_SLOPES = (27, 23, 30, 29)  # By their highest corner.
SLOPES = (*range(15), *sorted(STEEP_SLOPES))
ONE_CORNER = tuple(1 << corner for corner in (W, S, E, N))
THREE_CORNERS = tuple(15 - slope for slope in ONE_CORNER)
INCLINED = (12, 6, 3, 9)  # By the DiagDirection that they rise to.
SHORES = tuple(slope for slope in SLOPES if slope not in (0, 5, 10))
CROSSING_SLOPES = (0, 5, 10, *THREE_CORNERS)  # `VALID_LEVEL_CROSSING_SLOPES`.
WOODED_SHORES = tuple(slope for slope in SHORES if slope not in ONE_CORNER)

# TrackBits.
X, Y, UPPER, LOWER, LEFT, RIGHT = 1, 2, 4, 8, 16, 32
TRACKS = (X, Y, UPPER, LOWER, LEFT, RIGHT)
CORNER_TRACKS = (LEFT, LOWER, RIGHT, UPPER)
PARALLEL = (UPPER | LOWER, LEFT | RIGHT)
# The tracks that reach each edge, by DiagDirection.
EDGE_TRACKS = (X | UPPER | RIGHT, Y | LOWER | RIGHT, X | LOWER | LEFT, Y | UPPER | LEFT)
# `_valid_tracks_without_foundation` and `_valid_tracks_on_leveled_foundation`.
UNSUPPORTED = (63, 32, 4, 1, 16, 0, 2, 8, 8, 2, 0, 16, 1, 4, 32)
LEVELLED = (0, 16, 8, 26, 32, 63, 41, 63, 4, 21, 63, 63, 38, 63, 63)

# RailGroundType. A fence stands at the edges that no track reaches.
BARREN, GRASS, SNOW, HALF_WATER, HALF_SNOW = 0, 1, 12, 13, 14
FENCES = {
    (3,): 2,
    (1,): 3,
    (1, 3): 4,
    (0,): 5,
    (2,): 6,
    (0, 2): 7,
    (0, 1): 8,
    (2, 3): 9,
    (1, 2): 10,
    (0, 3): 11,
}

Foundation = tuple[str, int]
NONE: Foundation = ("none", 0)
FLAT: Foundation = ("levelled", 0)


def overlap(tracks: int) -> bool:
    return bool(tracks & (tracks - 1)) and tracks not in PARALLEL


def highest_corner(slope: int) -> int:
    """Of a steep slope or one with one corner raised."""
    slopes = STEEP_SLOPES if slope & STEEP else ONE_CORNER
    return slopes.index(slope)


@functools.cache
def slope_of(*corners: int) -> tuple[int, int]:
    """The slope and the lowest height of a tile with these corners, from W on."""
    z = min(corners)
    slope = sum(1 << i for i, corner in enumerate(corners) if corner > z)
    return slope | (STEEP if max(corners) - z == 2 else 0), z


@functools.cache
def rail_foundation(slope: int, tracks: int) -> Foundation | None:
    """`GetRailFoundation`; None where the tracks cannot be built."""
    inclined = {X: ("inclined", AXIS_X), Y: ("inclined", AXIS_Y)}
    if slope & STEEP:
        if tracks in inclined:
            return inclined[tracks]
        corner = highest_corner(slope)
        higher = CORNER_TRACKS[corner]
        if tracks == higher:
            return ("half", corner)
        if overlap(tracks | higher):
            return None
        return ("steep both" if tracks & higher else "steep lower", 0)
    if not tracks & ~UNSUPPORTED[slope]:
        return NONE
    levelled = None if tracks & ~LEVELLED[slope] else FLAT
    if slope in ONE_CORNER and tracks in inclined:
        return inclined[tracks]
    if slope in ONE_CORNER and tracks in PARALLEL:
        corner = highest_corner(slope)
        return ("half", corner) if tracks & CORNER_TRACKS[corner] else levelled
    if tracks not in CORNER_TRACKS or levelled is None or slope in THREE_CORNERS:
        return levelled
    corner = CORNER_TRACKS.index(tracks)
    if slope & (15 - ONE_CORNER[corner ^ 2]) == ONE_CORNER[corner]:
        return ("half", corner)
    return ("special", corner)


@functools.cache
def founded(slope: int, foundation: Foundation) -> tuple[int, int]:
    """`ApplyFoundationToSlope`: the slope on top, and how much higher it starts."""
    kind, detail = foundation
    lift = 1 if slope & STEEP else 0
    if kind == "none":
        return slope, 0
    if kind == "levelled":
        return 0, 1 + lift
    if kind == "half":
        return slope | HALFTILE | detail << 6, 0
    if kind == "special":
        return 15 - ONE_CORNER[detail ^ 2], 0
    corner = highest_corner(slope)
    if kind == "inclined":
        if detail == AXIS_X:
            return INCLINED[2 if corner in (W, S) else 0], lift
        return INCLINED[1 if corner in (S, E) else 3], lift
    half = HALFTILE | corner << 6 if kind == "steep both" else 0
    return ONE_CORNER[corner] | half, lift


@functools.cache
def edge(slope: int, z: int, first: int, second: int) -> tuple[int, int]:
    """`GetSlopePixelZOnEdge` in height levels: the heights at two neighbouring corners."""
    heights = []
    for corner, other in ((first, second), (second, first)):
        height = z + (slope >> corner & 1)
        height += slope & 31 == STEEP_SLOPES[corner]
        height += bool(slope & HALFTILE) and slope >> 6 == other
        heights.append(height)
    return heights[0], heights[1]


# The corners of a tile's NW and NE edge, and those of its neighbour there.
WALLS = (((0, -1), (W, N), (S, E)), ((-1, 0), (E, N), (S, W)))


def possible_blocks(slope: int, foundation: Foundation) -> Iterator[int]:
    """The blocks of foundation sprites that a tile can need. It has a wall at an edge where
    it stands higher than its neighbour, which only its own foundation can bring about."""
    top, lift = founded(slope, foundation)
    raised = [edge(top, lift, *own) != edge(slope, 0, *own) for _, own, _ in WALLS]
    for block in range(4):
        if all(block >> i & 1 or raised[i] for i in range(2)):
            yield block


VALID_TRACKS = {
    slope: tuple(t for t in range(1, 64) if rail_foundation(slope, t) is not None)
    for slope in SLOPES
}


# The same by foundation: most combinations of a slope share one.
BY_FOUNDATION = {
    slope: [
        [t for t in valid if rail_foundation(slope, t) == foundation]
        for foundation in sorted({rail_foundation(slope, t) or NONE for t in valid})
    ]
    for slope, valid in VALID_TRACKS.items()
}


def depot_slope(direction: int, slope: int) -> bool:
    """`CanBuildDepotByTileh`, with flat land."""
    entrance = INCLINED[direction]
    met = slope & entrance
    return slope == 0 or (met == entrance if slope & STEEP else bool(met))


@functools.cache
def rail_grounds(slope: int, tracks: int, low: bool) -> tuple[int, ...]:
    """The ground types that the tile loop and floods give these tracks."""
    foundation = rail_foundation(slope, tracks)
    assert foundation is not None
    free = tuple(d for d, reach in enumerate(EDGE_TRACKS) if not tracks & reach)
    grounds = [BARREN, GRASS, SNOW]
    for count in (1, 2):
        grounds += [FENCES[edges] for edges in itertools.combinations(free, count)]
    if foundation[0] in ("half", "steep both"):
        grounds.append(HALF_SNOW)
    if low:  # `FloodHalftile`.
        if slope in ONE_CORNER:
            flooded = tracks == CORNER_TRACKS[highest_corner(slope)]
        else:
            flooded = bool(slope & STEEP) or slope in THREE_CORNERS
            flooded = flooded and founded(slope, foundation)[1] == 0
        if flooded:
            grounds.append(HALF_WATER)
    return tuple(grounds)


# Each builder returns the members of a tile that are not zero, as the original's `Make*` does.


def clear(ground: int, density: int, snow: bool = False) -> Tile:
    return dict(type=CLEAR, m1=NOBODY, m3=snow << 4, m5=ground << 2 | density)


GRASS_LAND = clear(0, 3)


def field(kind: int, fences: Sequence[int]) -> Tile:
    """Fences by DiagDirection."""
    ne, se, sw, nw = fences
    return dict(
        type=CLEAR,
        m1=NOBODY,
        m2=0xFFFF,
        m3=ne << 5 | kind,
        m4=sw << 5 | se << 2,
        m5=3 << 2 | 3,
        m6=nw << 2,
    )


def trees(kind: int, count: int, growth: int, ground: int, density: int) -> Tile:
    on_water = SEA if ground == 3 else DRY
    return dict(
        type=TREES,
        m1=NOBODY | on_water << 5,
        m2=ground << 6 | density << 4,
        m3=kind,
        m5=count << 6 | growth,
    )


def water(kind: int, water_class: int, detail: int = 0) -> Tile:
    natural = water_class != CANAL and kind in (OPEN, COAST)
    owner = SEA_OWNER if natural else COMPANY
    return dict(type=WATER, m1=owner | water_class << 5, m5=kind << 4 | detail)


def rail(tracks: int, kind: int, ground: int = GRASS, reserved: int = 0) -> Tile:
    m2 = 0
    if reserved:
        track = reserved & -reserved
        m2 = track.bit_length() << 8 | (reserved != track) << 11
    return dict(type=RAILWAY, m1=COMPANY, m2=m2, m4=ground, m5=tracks, m8=kind)


def rail_depot(direction: int, kind: int, snow: bool, reserved: bool) -> Tile:
    ground = SNOW if snow else GRASS
    m5 = 3 << 6 | reserved << 4 | direction
    return dict(type=RAILWAY, m1=COMPANY, m4=ground, m5=m5, m8=kind)


# For each track, the signals that can stand on it, by bit; and where `DrawSignals` puts them.
SIGNAL_BITS = {X: (3, 2), Y: (3, 2), UPPER: (3, 2), LEFT: (2, 3), LOWER: (1, 0), RIGHT: (0, 1)}


def with_signals(tile: Tile, rng: random.Random) -> Tile:
    """Signals on each track of the tile, whose tracks do not overlap."""
    m2, m3, m4 = tile["m2"], 0, tile["m4"]
    for track in TRACKS:
        if tile["m5"] & track:
            kind, semaphore = rng.randrange(6), rng.randrange(2)
            shift = 4 if track in (LOWER, RIGHT) else 0
            m2 |= (semaphore << 3 | kind) << shift
            # Path signals stand on one side only. The bits of the first two tracks of
            # `SIGNAL_BITS` follow those of the others.
            present = rng.choice((1, 2) if kind >= 4 else (1, 2, 3)) << 2 - shift // 2
            m3 |= present << 4
            m4 |= (rng.randrange(16) & present) << 4
    return dict(tile, m2=m2, m3=m3, m4=m4, m5=tile["m5"] | 1 << 6)


def crossing(road_axis: int, kind: int, reserved: bool) -> Tile:
    """A town's road over a company's track."""
    return dict(
        type=ROAD,
        m1=COMPANY,
        m3=0xF0,
        m5=1 << 6 | reserved << 4 | road_axis,
        m6=1 << 3,
        m7=15,
        m8=0x3F << 6 | kind,
    )


def tunnel_or_bridge(
    direction: int, kind: int, bridge: bool, reserved: bool = False
) -> Tile:
    m5 = bridge << 7 | reserved << 4 | direction
    return dict(type=BRIDGE, m1=COMPANY, m5=m5, m8=kind)


# A rail station of the save and its tiles, west of the area. The scenes with stations add
# tiles to it within the original's largest spread, 12 tiles.
STATION_ID, STATION_TILE = 7, 8663
STATION_COLUMNS, STATION_ROWS = range(94, 99), range(62, 74)


def station(layout: int, kind: int, reserved: bool) -> Tile:
    """Wires at each layout, and pylons where there is no roof."""
    flags = 2 | (layout < 4) << 2
    return dict(
        type=STATION,
        m1=COMPANY | DRY << 5,
        m2=STATION_ID,
        m3=flags,
        m5=layout,
        m6=reserved << 2,
        m8=kind,
    )


RIDGES = 0.15  # How often `Scene.hills` makes a slope with opposite corners raised.


class Scene:
    """The map arrays of a save, with an area to fill."""

    def __init__(self, chunks: core.Chunks, seed: int = 0) -> None:
        self.members = {
            member: [
                int.from_bytes(raw[i : i + size], "big")
                for i in range(0, len(raw), size)
            ]
            for member, (cid, size) in ARRAYS.items()
            for raw in (chunks[cid]["raw"],)
        }
        self.height = self.members["height"]
        self.rng = random.Random(seed)
        self.fixed: set[int] = set()
        self.shown: Counter[Case] = Counter()

    def arrays(self) -> dict[str, bytes]:
        return {
            cid: b"".join(v.to_bytes(size, "big") for v in self.members[member])
            for member, (cid, size) in ARRAYS.items()
        }

    def member(self, name: str, tile: int) -> int:
        return self.members[name][tile]

    def put(self, tile: int, values: Mapping[str, int], fixed: bool = False) -> None:
        """Every member of a tile but its height and the bridge above it."""
        kind = self.members["type"]
        kind[tile] = values["type"] << 4 | kind[tile] & 0x0F
        for member in ("m1", "m2", "m3", "m4", "m5", "m6", "m7", "m8"):
            self.members[member][tile] = values.get(member, 0)
        if fixed:
            if tile in self.fixed:
                raise RuntimeError(f"two fixtures at {divmod(tile, WIDTH)}")
            self.fixed.add(tile)

    def slope(self, tile: int) -> tuple[int, int]:
        """`GetTileSlopeZ`."""
        height, south = self.height, tile + WIDTH
        return slope_of(
            height[tile + 1], height[south + 1], height[south], height[tile]
        )

    # Heights.

    def hills(self, rows: range, still: float, highest: int = 3) -> None:
        """Random corners, no two neighbours further apart than one level. A corner keeps the
        height of a neighbour with a chance of `still`."""
        for y, x in itertools.product(rows, COLUMNS):
            at = y * WIDTH + x
            near = [self.height[at - 1]] if x > COLUMNS[0] else []
            near += [self.height[at - WIDTH]] if y > rows[0] else []
            low = max([0, *(h - 1 for h in near)])
            high = min([highest, *(h + 1 for h in near)])
            same = [h for h in near if low <= h <= high]
            if len(near) == 2 and near[0] == near[1] and self.rng.random() < RIDGES:
                # Two opposite corners at a height make the rarest slopes, 5 and 10.
                same, low = [], (high := self.height[at - WIDTH - 1])
            self.height[at] = (
                self.rng.choice(same)
                if same and self.rng.random() < still
                else self.rng.randint(low, high)
            )

    def plain(self, rows: range, level: int) -> None:
        for y, x in itertools.product(rows, COLUMNS):
            self.height[y * WIDTH + x] = level

    def settle(self, outside: Sequence[int]) -> None:
        """Join the area to the land around it, which keeps its heights, and its parts to each
        other, with slopes of one level for each tile."""
        columns, rows = range(EDGE_X[0], EDGE_X[1] + 1), range(EDGE_Y[0], EDGE_Y[1] + 1)
        # The least that each corner needs so that the outside can come down to it.
        least = [-WIDTH] * len(outside)
        for y, x in itertools.product(rows, columns):
            if x in EDGE_X or y in EDGE_Y:
                at = y * WIDTH + x
                least[at] = self.height[at] = outside[at]
        for sign, reach in ((-1, least), (1, self.height)):
            for step, ys, xs in ((-1, rows, columns), (1, rows[::-1], columns[::-1])):
                for y, x in itertools.product(ys, xs):
                    at = y * WIDTH + x
                    near = [reach[at + step]] if x + step in columns else []
                    near += [reach[at + step * WIDTH]] if y + step in rows else []
                    limits = [sign * reach[at], *(sign * h + 1 for h in near)]
                    reach[at] = sign * min(limits)
            if reach is least:
                self.height[:] = map(max, self.height, least)

    def lift(self, tile: int, height: int) -> None:
        """Raise the corners of a tile to a height, and the land around with them."""
        for corner in (tile, tile + 1, tile + WIDTH, tile + WIDTH + 1):
            self.lift_corner(corner, height)

    def lift_corner(self, corner: int, height: int) -> None:
        for dy, dx in itertools.product(range(-height, height + 1), repeat=2):
            at = corner + dy * WIDTH + dx
            self.height[at] = max(self.height[at], height - abs(dx) - abs(dy))

    # Fixtures: tiles that belong together.

    def shelve(
        self, top: int, items: Iterable[tuple[int, int, Callable[[int], None]]]
    ) -> int:
        """Place items of a width and a height in rows from `top` on; returns the row behind
        them. An item gets its northern tile."""
        first, last = COLUMNS[0] + 6, COLUMNS[-1] - 1
        x, y, deepest = first, top, 0
        for width, depth, place in sorted(items, key=lambda item: -item[1]):
            if x + width > last:
                x, y, deepest = first, y + deepest, 0
            place(y * WIDTH + x)
            x, deepest = x + width, max(deepest, depth)
        return y + deepest

    def lock(self, middle: int, direction: int) -> None:
        dx, dy = STEPS[direction]
        rise = dy * WIDTH + dx
        self.lift(middle + rise, self.slope(middle)[1] + 1)
        for part, tile in enumerate((middle, middle - rise, middle + rise)):
            self.put(tile, water(LOCK, CANAL, part << 2 | direction), fixed=True)

    def ship_depot(self, north: int, axis: int, water_class: int) -> None:
        for part in range(2):
            tile = north + part * (WIDTH if axis else 1)
            self.put(tile, water(SHIP_DEPOT, water_class, axis << 1 | part), fixed=True)

    def bridge(
        self,
        north: int,
        axis: int,
        under: Sequence[Tile | None],
        kind: int = RAIL,
        rise: int = 0,
        inclined: bool = False,
    ) -> None:
        """A wooden rail bridge from flat heads, raised by a number of levels, or from ones
        that already rise to it. None under it is a tile that something else puts there."""
        step = WIDTH if axis else 1
        south = north + step * (len(under) + 1)
        z = self.slope(north)[1]
        if inclined:
            across = 1 if axis else WIDTH
            for corner in (north, south + step):
                self.lift_corner(corner, z + 1)
                self.lift_corner(corner + across, z + 1)
        else:
            for head in (north, south):
                self.lift(head, z + rise)
        reserved = self.rng.random() < 0.5
        for head, direction in ((north, 2 - axis), (south, 3 * axis)):
            self.put(head, tunnel_or_bridge(direction, kind, True, reserved), fixed=True)
        for i, values in enumerate(under, 1):
            tile = north + step * i
            self.members["type"][tile] |= axis + 1 << 2
            if values is not None:
                self.put(tile, values, fixed=True)

    def tunnel(self, north: int, axis: int, kind: int) -> None:
        """Through a hill two tiles wide."""
        step, across = (WIDTH, 1) if axis else (1, WIDTH)
        z = self.slope(north)[1]
        for i in range(1, 4):
            self.lift_corner(north + step * i, z + 1)
            self.lift_corner(north + step * i + across, z + 1)
        for tile, direction in ((north, 2 - axis), (north + 3 * step, 3 * axis)):
            reserved = self.rng.random() < 0.5
            self.put(tile, tunnel_or_bridge(direction, kind, False, reserved), fixed=True)

    def canals(self, top: int, rows: int, classes: Sequence[int]) -> int:
        """A field of water and land in which every pattern of neighbours occurs around a
        tile of each class. Each new tile completes the neighbours of the one to its north:
        it is the one that shows most. What is missing at the end gets a place of its own.
        Returns the row behind the field."""
        columns = range(COLUMNS[0] + 5, COLUMNS[-1] - 1)
        for y, x in itertools.product(range(top, top + rows), columns):
            at, best = y * WIDTH + x, GRASS_LAND
            if y > top + 1 and x > columns[1]:
                best = self.choose(at, at - WIDTH - 1, classes)
            elif self.rng.random() < 0.6:
                best = water(OPEN, self.rng.choice(classes))
            self.put(at, best, fixed=True)
        shown = {
            case
            for y in range(top + 1, top + rows - 1)
            for x in columns[1:-1]
            for case in cases(self, y * WIDTH + x)
        }
        family = "edges" if len(classes) > 1 else "canal"
        wanted = sorted(
            c for c in CASES[family] if c not in shown and c[1] in classes
        )
        for i, (_, water_class, pattern) in enumerate(wanted):
            row, column = divmod(i, len(columns) // 3)
            middle = (top + rows + 1 + row * 3) * WIDTH + columns[1] + column * 3
            self.put(middle, water(OPEN, water_class), fixed=True)
            for bit, (dx, dy) in enumerate(NEIGHBOURS):
                wet = water(OPEN, water_class) if pattern >> bit & 1 else GRASS_LAND
                self.put(middle + dy * WIDTH + dx, wet, fixed=True)
        blocks = len(columns) // 3
        return top + rows + (len(wanted) + blocks - 1) // blocks * 3

    def choose(self, tile: int, judge: int, classes: Sequence[int]) -> Tile:
        options = [GRASS_LAND, *(water(OPEN, c) for c in classes)]
        self.rng.shuffle(options)
        scores = []
        for option in options:
            self.put(tile, option)
            scores.append(sum(c not in self.shown for c in cases(self, judge)))
        best = options[scores.index(max(scores))]
        self.put(tile, best)
        self.shown.update(cases(self, judge))
        return best

    # Single tiles.

    def fill(
        self,
        rows: range,
        propose: Callable[["Scene", int, int, bool, bool], Tile],
        tries: int = 12,
    ) -> None:
        """Each tile without a fixture gets the proposal of whose cases most are new, or else
        the one with the rarest. By share, for a crossing shows fewer cases than track."""
        for y, x in itertools.product(rows, COLUMNS):
            tile = y * WIDTH + x
            if tile in self.fixed:
                continue
            slope, z = self.slope(tile)
            bridged = bool(self.member("type", tile) & 0x0C)
            best, score = GRASS_LAND, (-1.0, 0.0)
            # The slopes with two opposite corners raised are rare and take most tracks.
            for _ in range(tries * 4 if slope in (5, 10) else tries):
                proposal = propose(self, tile, slope, z == 0, bridged)
                self.put(tile, proposal)
                found = [self.shown[case] for case in cases(self, tile)] or [WIDTH]
                now = (found.count(0) / len(found), -sum(found) / len(found))
                if now > score:
                    best, score = proposal, now
            self.put(tile, best)
            self.shown.update(cases(self, tile))

    def foundation(self, tile: int) -> Foundation:
        """`GetFoundation_*` of the tiles that a scene has."""
        slope, _ = self.slope(tile)
        kind, m5 = self.member("type", tile) >> 4, self.member("m5", tile)
        if kind == RAILWAY and m5 >> 6 != 3:
            found = rail_foundation(slope, m5 & 63)
            assert found is not None
            return found
        if kind == BRIDGE and m5 & 0x80:
            axis = m5 & 1
            if slope in (0, INCLINED[axis], INCLINED[axis + 2]):
                return NONE
            single = slope in ONE_CORNER or slope & STEEP
            return ("inclined", axis) if single else FLAT
        built = kind in (RAILWAY, ROAD, STATION)
        return FLAT if built and slope else NONE

    def top(self, tile: int) -> tuple[int, int]:
        """`GetFoundationSlope`."""
        slope, z = self.slope(tile)
        slope, lift = founded(slope, self.foundation(tile))
        return slope, z + lift

    def block(self, tile: int) -> int:
        """The block of foundation sprites that `DrawFoundation` takes."""
        block = 0
        for bit, ((dx, dy), own, other) in enumerate(WALLS):
            here = edge(*self.top(tile), *own)
            there = edge(*self.top(tile + dy * WIDTH + dx), *other)
            wall = any(a > b for a, b in zip(here, there, strict=True))
            block |= (not wall) << bit
        return block


# What a tile shows.


def cases(scene: Scene, tile: int) -> Iterator[Case]:
    """The cases of `CASES` that a tile shows, and others that the scenes do not claim."""
    kind = scene.member("type", tile) >> 4
    slope, z = scene.slope(tile)
    if scene.member("type", tile) & 0x0C:
        yield from bridge_cases(scene, tile, kind, z)
    if kind == CLEAR:
        yield from clear_cases(scene, tile, slope)
    elif kind == TREES:
        m2, m5 = scene.member("m2", tile), scene.member("m5", tile)
        yield ("tree ground", m2 >> 6, m2 >> 4 & 3, slope)
        yield ("trees", scene.member("m3", tile), m5 >> 6, m5 & 7)
    elif kind == WATER:
        yield from water_cases(scene, tile, slope, z)
    elif kind == RAILWAY:
        yield from rail_cases(scene, tile, slope)
    electric = scene.member("m8", tile) & 63 == ELECTRIC
    if electric and kind in (RAILWAY, ROAD, STATION, BRIDGE):
        yield from catenary_cases(scene, tile, kind, slope)


def clear_cases(scene: Scene, tile: int, slope: int) -> Iterator[Case]:
    m3, m4, m5 = (scene.member(m, tile) for m in ("m3", "m4", "m5"))
    if m5 >> 2 & 7 != 3:
        yield ("clear", m5 >> 2 & 7, m5 & 3, m3 >> 4 & 1, slope)
        return
    yield ("field", m3 & 15, slope)
    fences = (m3 >> 5, m4 >> 2 & 7, m4 >> 5, scene.member("m6", tile) >> 2 & 7)
    for side, fence in enumerate(fences):
        if fence:
            yield ("fence", side, fence, slope)


def water_cases(scene: Scene, tile: int, slope: int, z: int) -> Iterator[Case]:
    m5, water_class = scene.member("m5", tile), scene.member("m1", tile) >> 5 & 3
    if m5 >> 4 in (LOCK, SHIP_DEPOT):
        yield ("water building", m5)
    if m5 >> 4 == COAST:
        yield ("coast", slope)
    elif m5 >> 4 == LOCK:
        # The upper part's own ground is one level higher (`DrawWaterLock`).
        part = m5 >> 2 & 3
        yield ("lock", part, m5 & 3, z > (part == 2))
    elif m5 >> 4 == SHIP_DEPOT:
        yield ("ship depot", water_class, m5 & 3)
    elif water_class == RIVER and slope:
        yield ("river slope", slope)
    if m5 >> 4 != OPEN or water_class == SEA:
        return
    pattern = 0
    for bit, (dx, dy) in enumerate(NEIGHBOURS):
        near = tile + dy * WIDTH + dx
        kind = scene.member("type", near) >> 4
        if kind not in (CLEAR, WATER) or scene.member("m5", near) >> 4 and kind:
            return  # Not a neighbour of `Scene.canals`.
        pattern |= (kind == WATER) << bit
    yield ("canal", water_class, pattern)
    yield ("edges", water_class, visible_edges(pattern))


def visible_edges(pattern: int) -> int:
    """A corner shows only between two sides with water."""
    wet = {step for bit, step in enumerate(NEIGHBOURS) if pattern >> bit & 1}
    return sum(
        1 << bit
        for bit, (dx, dy) in enumerate(NEIGHBOURS)
        if (dx, dy) in wet and (not dx or not dy or {(dx, 0), (0, dy)} <= wet)
    )


def rail_cases(scene: Scene, tile: int, slope: int) -> Iterator[Case]:
    m2, m3, m4, m5 = (scene.member(m, tile) for m in ("m2", "m3", "m4", "m5"))
    kind, ground, tracks = scene.member("m8", tile) & 63, m4 & 15, m5 & 63
    if m5 >> 6 == 3:
        yield ("rail depot", kind, m5 & 3, ground == SNOW)
        yield ("depot slope", m5 & 3, slope)
        yield ("reserved depot", m5 & 3, m5 >> 4 & 1)
        return
    foundation = scene.foundation(tile)
    yield ("tracks", slope, tracks)
    if slope == 0:
        yield ("rail type", kind, tracks)
    if foundation != NONE:
        # The sprite is that of the slope and the foundation in the block of the walls.
        yield ("foundation", slope, foundation)
        yield ("walls", foundation, scene.block(tile))
    yield ground_case(slope, foundation, ground)
    if reserved := m2 >> 8 & 7:
        yield ("reserved", 1 << reserved - 1, slope)
        if m2 >> 11 & 1:
            yield ("reserved", tracks & ~(1 << reserved - 1), slope)
    if m5 >> 6 & 1:
        for track in TRACKS:
            shift = 4 if track in (LOWER, RIGHT) else 0
            for bit in SIGNAL_BITS[track] if tracks & track else ():
                if m3 >> 4 + bit & 1:
                    yield (
                        *("signal", track, bit, m2 >> shift & 7),
                        *(m2 >> shift + 3 & 1, m4 >> 4 + bit & 1),
                    )


def ground_case(slope: int, foundation: Foundation, ground: int) -> Case:
    if ground in FENCES.values():
        return ("rail fence", ground, founded(slope, foundation)[0])
    if ground == HALF_WATER:
        return ("half water", slope)
    return ("rail ground", ground, slope, foundation)


def bridge_cases(scene: Scene, tile: int, kind: int, z: int) -> Iterator[Case]:
    axis = scene.member("type", tile) >> 2 & 3
    step = WIDTH if axis == 2 else 1
    slope, _ = scene.slope(tile)
    head = tile
    while scene.member("type", head) >> 4 != BRIDGE:
        head -= step
    height = scene.top(head)[1] + 1
    clearance = height - z - (2 if slope & STEEP else 1 if slope else 0)
    m5 = scene.member("m5", tile)
    electric = scene.member("m8", head) == ELECTRIC
    if kind == WATER:
        under = ("open water", "coast", "lock")[m5 >> 4]
        yield ("bridge over water", axis - 1, under, min(clearance, 2))
        if m5 >> 4 == LOCK:
            yield ("bridge over lock", axis - 1, m5 & 1)
    elif kind == RAILWAY:
        yield ("bridge over rail", axis - 1, m5 & 63, min(clearance, 2))
        if electric and scene.member("m8", tile) == ELECTRIC:
            yield ("wires at bridge", axis - 1, m5 & 63, min(clearance, 2))
    if electric:
        yield ("wires on bridge", axis - 1, tile % WIDTH & 1, tile // WIDTH & 1)


NEAR_WIRES = ("track", "plain rail", "station", "crossing", "tunnel", "bridge", "depot")


def catenary_cases(scene: Scene, tile: int, kind: int, slope: int) -> Iterator[Case]:
    m5 = scene.member("m5", tile)
    if kind == STATION:
        yield ("wires at station", m5)
    elif kind == ROAD:
        yield ("wires at crossing", m5 & 1, slope)
    elif kind == BRIDGE:
        yield ("wires at head", m5 >> 7, m5 & 3, slope)
    elif m5 >> 6 == 3:
        yield ("wires at depot", m5 & 3)
    else:
        tracks = m5 & 63
        yield ("wires", slope, tracks)
        if tracks in TRACKS:
            yield ("wire place", tracks, tile % WIDTH & 1, tile // WIDTH & 1)
        for direction, (dx, dy) in enumerate(STEPS):
            if tracks & EDGE_TRACKS[direction]:
                near = neighbour(scene, tile + dy * WIDTH + dx)
                if near:
                    yield ("wires beside", direction, near)


def neighbour(scene: Scene, tile: int) -> str | None:
    kind, m5 = scene.member("type", tile) >> 4, scene.member("m5", tile)
    if kind not in (RAILWAY, ROAD, STATION, BRIDGE):
        return None
    if scene.member("m8", tile) & 63 != ELECTRIC:
        return "plain rail"
    if kind == RAILWAY:
        return "depot" if m5 >> 6 == 3 else "track"
    if kind == BRIDGE:
        return "bridge" if m5 & 0x80 else "tunnel"
    return "station" if kind == STATION else "crossing"


def product(name: str, *values: Iterable[Any]) -> set[Case]:
    return {(name, *case) for case in itertools.product(*values)}


# Clear ground: grass at four densities, rough and rocks; bare or with snow.
GROUNDS = {(0, d, 0) for d in range(4)} | {(1, 3, 0), (2, 3, 0)}
GROUNDS |= {(ground, d, 1) for ground in range(3) for d in range(4)}
# Trees on grass, rough land, snow, shore and rough snow.
TREE_GROUNDS = {(0, d) for d in range(4)} | {(1, 3)}
TREE_GROUNDS |= {(ground, d) for ground in (2, 4) for d in range(4)}
RAIL_CASES = [
    (slope, tracks, foundation, ground)
    for slope, valid in VALID_TRACKS.items()
    for tracks in valid
    for foundation in (rail_foundation(slope, tracks),)
    if foundation is not None
    for ground in rail_grounds(slope, tracks, True)
]
NOT_OVERLAPPING = (*TRACKS, *PARALLEL)

# Every case of each family, from the original's rules and not from what a scene shows.
CASES: dict[str, set[Case]] = {
    "clear": {("clear", *g, slope) for g in GROUNDS for slope in SLOPES},
    "field": product("field", range(10), SLOPES),
    "fence": product("fence", range(4), range(1, 7), SLOPES),
    # The types of the arctic climate.
    "trees": product("trees", range(12, 20), range(4), range(7)),
    "tree ground": {("tree ground", *g, s) for g in TREE_GROUNDS for s in SLOPES}
    | product("tree ground", (3,), (3,), WOODED_SHORES),
    "canal": product("canal", (CANAL,), range(256)),
    "edges": {
        ("edges", water_class, visible_edges(pattern))
        for water_class in (CANAL, RIVER)
        for pattern in range(256)
    },
    "river slope": product("river slope", INCLINED),
    "coast": product("coast", SHORES),
    "lock": product("lock", range(3), range(4), (False, True)),
    "ship depot": product("ship depot", (SEA, CANAL, RIVER), range(4)),
    "water building": product(
        "water building", [*range(LOCK << 4, (LOCK << 4) + 12), *range(0x30, 0x34)]
    ),
    "bridge over water": product(
        "bridge over water", range(2), ("open water",), (1, 2)
    )
    | product("bridge over water", range(2), ("coast",), (1,))
    | product("bridge over water", range(2), ("lock",), (2,)),
    "bridge over lock": product("bridge over lock", range(2), range(2)),
    "tracks": {("tracks", s, t) for s, valid in VALID_TRACKS.items() for t in valid},
    "rail type": product("rail type", range(4), range(1, 64)),
    "foundation": {
        ("foundation", slope, foundation)
        for slope, _, foundation, _ in RAIL_CASES
        if foundation != NONE
    },
    "walls": {
        ("walls", foundation, block)
        for slope, _, foundation, _ in RAIL_CASES
        if foundation != NONE
        for block in possible_blocks(slope, foundation)
    },
    **{
        family: {
            case
            for slope, _, foundation, ground in RAIL_CASES
            for case in (ground_case(slope, foundation, ground),)
            if case[0] == family
        }
        for family in ("rail ground", "rail fence", "half water")
    },
    "signal": {
        ("signal", track, bit, *kind)
        for track, bits in SIGNAL_BITS.items()
        for bit in bits
        for kind in itertools.product(range(6), range(2), range(2))
    },
    "reserved": {
        ("reserved", track, slope)
        for slope, valid in VALID_TRACKS.items()
        for tracks in valid
        for track in TRACKS
        if tracks & track
    },
    "reserved depot": product("reserved depot", range(4), range(2)),
    "rail depot": product("rail depot", range(4), range(4), (False, True)),
    "depot slope": {
        ("depot slope", d, slope)
        for d in range(4)
        for slope in SLOPES
        if depot_slope(d, slope)
    },
    "bridge over rail": product("bridge over rail", range(2), TRACKS, (1, 2)),
    "wires": {("wires", s, t) for s, valid in VALID_TRACKS.items() for t in valid},
    "wire place": product("wire place", TRACKS, range(2), range(2)),
    "wires beside": product("wires beside", range(4), NEAR_WIRES),
    "wires at station": product("wires at station", range(8)),
    "wires at crossing": product("wires at crossing", range(2), CROSSING_SLOPES),
    "wires at head": {("wires at head", 1, d, 0) for d in range(4)}
    | {("wires at head", bridge, d, INCLINED[d ^ 2 * bridge])
       for bridge in range(2) for d in range(4)},
    "wires at depot": product("wires at depot", range(4)),
    "wires at bridge": product("wires at bridge", range(2), TRACKS, (1, 2)),
    "wires on bridge": product("wires on bridge", range(2), range(2), range(2)),
}


# What each kind of scene proposes for a tile.


def propose_land(
    scene: Scene, tile: int, slope: int, low: bool, bridged: bool
) -> Tile:
    rng = scene.rng
    share = rng.random()
    if share < 0.4 or bridged:
        return clear(*rng.choice(LAND_GROUNDS))
    if share < 0.6:
        return field(rng.randrange(10), [rng.randrange(7) for _ in range(4)])
    ground = rng.choice(LAND_TREE_GROUNDS)
    if low and slope in WOODED_SHORES and rng.random() < 0.3:
        ground = (3, 3)
    return trees(rng.randrange(12, 20), rng.randrange(4), rng.randrange(7), *ground)


LAND_GROUNDS = [(g, d, bool(snow)) for g, d, snow in sorted(GROUNDS)]
LAND_TREE_GROUNDS = sorted(TREE_GROUNDS)


def propose_water(
    scene: Scene, tile: int, slope: int, low: bool, bridged: bool
) -> Tile:
    """Water on the level, rivers down a slope and the coast at sea level."""
    if low and slope in SHORES:
        return water(COAST, SEA)
    if slope in INCLINED:
        return water(OPEN, RIVER)
    if slope == 0:
        return water(OPEN, SEA) if low else water(OPEN, RIVER)
    return GRASS_LAND


def propose_rail(
    scene: Scene,
    tile: int,
    slope: int,
    low: bool,
    bridged: bool,
    kinds: Sequence[int] = (RAIL, ELECTRIC, MONORAIL, MAGLEV),
) -> Tile:
    rng, kind = scene.rng, scene.rng.choice(kinds)
    if rng.random() < 0.1 and not bridged:
        turned = rng.sample(range(4), 4)
        direction = min(turned, key=lambda d: scene.shown["depot slope", d, slope])
        if depot_slope(direction, slope):
            snow, reserved = rng.random() < 0.5, rng.random() < 0.5
            return rail_depot(direction, kind, snow, reserved)
    valid: Sequence[int] = VALID_TRACKS[slope]
    if rng.random() < 0.5:
        valid = rng.choice(BY_FOUNDATION[slope])
    elif rng.random() < 0.3:
        valid = tuple(tracks for tracks in valid if tracks in NOT_OVERLAPPING)
    # The rarest of a few, since some slopes have as many valid combinations as tiles.
    sample = [rng.choice(valid) for _ in range(6)]
    family = "wires" if kind == ELECTRIC else "tracks"
    tracks = min(sample, key=lambda t: scene.shown[family, slope, t])
    reserved = rng.choice([t for t in TRACKS if t & tracks])
    if tracks in PARALLEL and rng.random() < 0.5:
        reserved = tracks
    foundation = rail_foundation(slope, tracks) or NONE
    grounds = rail_grounds(slope, tracks, low)
    ground = min(
        rng.sample(grounds, min(len(grounds), 6)),
        key=lambda g: scene.shown[ground_case(slope, foundation, g)],
    )
    made = rail(tracks, kind, ground, reserved if rng.random() < 0.5 else 0)
    if tracks in NOT_OVERLAPPING and rng.random() < 0.5:
        made = with_signals(made, rng)
    return made


def propose_wires(
    scene: Scene, tile: int, slope: int, low: bool, bridged: bool
) -> Tile:
    """Mostly electric track, with stations where the save's station can reach."""
    rng = scene.rng
    reserved, kind = rng.random() < 0.5, ELECTRIC if rng.random() < 0.85 else RAIL
    if not bridged:
        x, y = tile % WIDTH, tile // WIDTH
        near_station = x in STATION_COLUMNS and y in STATION_ROWS
        if near_station and slope == 0 and rng.random() < 0.5:
            return station(rng.randrange(8), kind, reserved)
        if slope in CROSSING_SLOPES and rng.random() < 0.1:
            return crossing(rng.randrange(2), kind, reserved)
        if rng.random() < 0.05:
            return GRASS_LAND
    return propose_rail(scene, tile, slope, low, bridged, (kind,))


# The fixtures of each kind of scene, on a plain.


def locks(scene: Scene) -> Iterator[tuple[int, int, Callable[[int], None]]]:
    for direction in range(4):
        yield 5, 5, lambda at, d=direction: scene.lock(at + 2 * WIDTH + 2, d)


def ship_depots(
    scene: Scene, classes: Sequence[int]
) -> Iterator[tuple[int, int, Callable[[int], None]]]:
    for axis, water_class in itertools.product(range(2), classes):
        yield 3, 3, lambda at, a=axis, c=water_class: scene.ship_depot(at, a, c)


def water_bridges(
    scene: Scene, level: int
) -> Iterator[tuple[int, int, Callable[[int], None]]]:
    """Over locks along and across; over a canal at both critical heights; over coasts."""

    def over_lock(at: int, lock_axis: int, bridge_axis: int) -> None:
        along, across = (WIDTH, 1) if bridge_axis else (1, WIDTH)
        middle = at + 2 * along + across * 2
        middle += along * (3 if lock_axis == bridge_axis else 2)
        direction = 3 if lock_axis else 0
        length = 6 if lock_axis == bridge_axis else 5
        north = middle - along * 3
        under: list[Tile | None] = [GRASS_LAND] * length
        for i in range(1, 4) if lock_axis == bridge_axis else (2,):
            under[i] = None
        scene.lock(middle, direction)
        scene.bridge(north, bridge_axis, under, rise=2)

    for lock_axis, bridge_axis in itertools.product(range(2 * level), range(2)):
        size = (13, 6) if bridge_axis == AXIS_X else (6, 13)
        yield *size, lambda at, a=lock_axis, b=bridge_axis: over_lock(at, a, b)
    canal = water(OPEN, CANAL)
    for axis, inclined in itertools.product(range(2 * level), (False, True)):
        size = (8, 4) if axis == AXIS_X else (4, 8)
        yield *size, lambda at, a=axis, i=inclined: scene.bridge(
            at + WIDTH + 1, a, [canal] * 3, inclined=i
        )
    for axis in range(2) if level else ():
        size = (9, 4) if axis == AXIS_X else (4, 9)
        under = [GRASS_LAND, canal, canal, GRASS_LAND]
        yield *size, lambda at, a=axis: scene.bridge(at + WIDTH + 1, a, under, rise=1)
    for axis in range(2) if not level else ():
        size = (9, 4) if axis == AXIS_X else (4, 9)
        shore, sea = water(COAST, SEA), water(OPEN, SEA)
        under = [shore, sea, sea, shore]
        yield *size, lambda at, a=axis: scene.bridge(at + WIDTH + 1, a, under, rise=1)


def rail_bridges(
    scene: Scene, kind: int
) -> Iterator[tuple[int, int, Callable[[int], None]]]:
    """Over each single track at both critical heights."""
    for axis, rise in itertools.product(range(2), range(2)):
        slope = (rail(X, kind), rail(Y, kind))[axis]
        under = [rail(tracks, kind) for tracks in TRACKS]
        if rise:
            under = [slope, *under, slope]
        length = len(under) + 4
        size = (length, 5) if axis == AXIS_X else (5, length)
        # Along each axis one on an even row or column and one on an odd: wires differ.
        start = 1 + WIDTH + (0 if axis else rise * WIDTH)
        yield *size, lambda at, a=axis, r=rise, u=under, i=start: scene.bridge(
            at + i, a, u, kind, r
        )


def wire_fixtures(scene: Scene) -> Iterator[tuple[int, int, Callable[[int], None]]]:
    """Tunnels, and bridges from inclined heads."""
    for axis in range(2):
        size = (6, 3) if axis == AXIS_X else (3, 6)
        yield *size, lambda at, a=axis: scene.tunnel(at + WIDTH + 1, a, ELECTRIC)
        under = [rail((Y, X)[axis], ELECTRIC)] * 2
        yield *size, lambda at, a=axis, u=under: scene.bridge(
            at + WIDTH + 1, a, u, ELECTRIC, inclined=True
        )
    yield from rail_bridges(scene, ELECTRIC)


class Part(NamedTuple):
    """Rows of the area with one kind of tiles."""

    rows: range
    kind: str
    level: int | None = None  # Of a plain, for fixtures.
    still: float = 0.0


PROPOSALS: dict[str, Callable[..., Tile]] = {
    "land": propose_land,
    "water": propose_water,
    "canals": propose_water,
    "edges": propose_water,
    "rail": propose_rail,
    "catenary": propose_wires,
}


def build(chunks: core.Chunks, parts: Sequence[Part], seed: int) -> Scene:
    scene = Scene(chunks, seed)
    outside = tuple(scene.height)
    types = {scene.member("type", y * WIDTH + x) for y in ROWS for x in COLUMNS}
    if {kind >> 4 for kind in types} - {CLEAR, TREES, WATER} or any(
        kind & 0x0C for kind in types
    ):
        raise RuntimeError("the area of the save has more than land, trees and water")
    for part in parts:
        if part.level is None:
            scene.hills(part.rows, part.still)
        else:
            scene.plain(part.rows, part.level)
    scene.settle(outside)
    if any(part.kind == "catenary" for part in parts):
        for y, x in itertools.product(STATION_ROWS, STATION_COLUMNS):
            scene.lift(y * WIDTH + x, 6)
    for part in parts:
        if part.level is not None:
            place_fixtures(scene, part)
    for part in parts:
        scene.fill(part.rows, PROPOSALS[part.kind])
    check_heights(scene)
    return scene


def place_fixtures(scene: Scene, part: Part) -> None:
    top = part.rows[0] + 2
    if part.kind == "canals":
        end = scene.canals(top, 34, (CANAL,))
    elif part.kind == "edges":
        items = (*locks(scene), *ship_depots(scene, (CANAL, RIVER)))
        end = scene.canals(scene.shelve(top, items), 14, (CANAL, RIVER))
    elif part.kind == "water":
        depots = ship_depots(scene, (CANAL, RIVER) if part.level else (SEA,))
        bridges = water_bridges(scene, part.level or 0)
        end = scene.shelve(top, (*locks(scene), *depots, *bridges))
    else:
        electric = part.kind == "catenary"
        fixtures = wire_fixtures(scene) if electric else rail_bridges(scene, RAIL)
        end = scene.shelve(top, fixtures)
    if end > part.rows.stop:
        raise RuntimeError(f"{part}: its fixtures end at row {end}")


def check_heights(scene: Scene) -> None:
    for y, x in itertools.product(ROWS, COLUMNS):
        at = y * WIDTH + x
        for near in (at + 1, at + WIDTH):
            if abs(scene.height[at] - scene.height[near]) > 1:
                raise RuntimeError(f"a cliff at {(x, y)}")
        if scene.member("type", at) >> 4 == BRIDGE:
            direction = scene.member("m5", at) & 3
            dx, dy = STEPS[direction]
            other = at + dy * WIDTH + dx
            while scene.member("type", other) >> 4 != BRIDGE:
                other += dy * WIDTH + dx
            if scene.top(at)[1] != scene.top(other)[1]:
                raise RuntimeError(f"a bridge or tunnel with uneven ends at {(x, y)}")
            if scene.foundation(at) != NONE:
                raise RuntimeError(f"a bridge on a foundation at {(x, y)}")


class Sight(NamedTuple):
    """A scenario with a scene: its parts, the families of cases that it claims whole, and
    how the game draws it."""

    parts: tuple[Part, ...]
    claims: tuple[str, ...]
    settings: Mapping[str, Mapping[str, Any]] = {}
    signals_left: bool = False
    newgrf: bool = False


# Land, track of every type, catenary and water, in one scene.
MIXED = (
    Part(range(18, 36), "land"),
    Part(range(36, 56), "catenary", level=1),
    Part(range(56, 74), "catenary"),
    Part(range(74, 92), "rail"),
    Part(range(92, 127), "water", level=1),
)
MIXED_CLAIMS = (
    *("river slope", "water building", "foundation", "signal", "reserved"),
    *("reserved depot", "rail depot", "depot slope", "bridge over rail", "wire place"),
    *("wires beside", "wires at station", "wires at crossing", "wires at head"),
    *("wires at depot", "wires at bridge", "wires on bridge"),
)


def debug_view(invisible: bool) -> dict[str, dict[str, Any]]:
    """Every kind of object transparent or invisible, reserved track shown, and no details."""
    shown = "SHOW_TOWN_NAMES|SHOW_STATION_NAMES|SHOW_SIGNS|WAYPOINTS"
    misc = {"transparency_options": 0x1FF, "display_opt": shown}
    misc["invisibility_options"] = 0xFF if invisible else 0  # The setting's maximum.
    return {"misc": misc, "gui": {"show_track_reservation": "true"}}


SCENES: dict[str, Sight] = {
    "draw-tiles-land": Sight(
        (Part(range(18, 127), "land"),),
        ("clear", "field", "fence", "trees", "tree ground"),
    ),
    "draw-tiles-water": Sight(
        (
            Part(range(18, 26), "water"),
            Part(range(26, 59), "water", level=1),
            Part(range(59, 74), "water", level=0),
            Part(range(74, 127), "canals", level=1),
        ),
        (
            *("canal", "river slope", "coast", "lock", "ship depot"),
            *("bridge over water", "bridge over lock"),
        ),
    ),
    "draw-tiles-rail": Sight(
        (
            Part(range(18, 50), "rail", still=0.7),
            Part(range(50, 70), "rail", level=1),
            Part(range(70, 127), "rail"),
        ),
        (
            *("tracks", "rail type", "foundation", "walls", "rail ground", "rail fence"),
            *("half water", "signal", "rail depot", "depot slope", "bridge over rail"),
        ),
    ),
    "draw-tiles-catenary": Sight(
        (
            Part(range(18, 80), "catenary"),
            Part(range(80, 100), "catenary", level=1),
            Part(range(100, 127), "catenary", still=0.7),
        ),
        (
            *("wires", "wire place", "wires beside", "wires at station"),
            *("wires at crossing", "wires at head", "wires at depot"),
            *("wires at bridge", "wires on bridge"),
        ),
    ),
    "draw-tiles-transparent": Sight(
        MIXED, (*MIXED_CLAIMS, "bridge over lock"), debug_view(invisible=False), signals_left=True
    ),
    "draw-tiles-invisible": Sight(
        MIXED, (*MIXED_CLAIMS, "bridge over lock"), debug_view(invisible=True), signals_left=True
    ),
    "draw-tiles-newgrf": Sight(
        (*MIXED[:-1], Part(MIXED[-1].rows, "edges", level=1)),
        (*MIXED_CLAIMS, "edges"),
        {"gui": {"show_track_reservation": "true"}},
        newgrf=True,
    ),
}


def census(scene: Scene, claims: Iterable[str]) -> dict[str, tuple[int, int]]:
    """How many tiles show the claimed cases, by family, and how many cases it has."""
    shown = Counter(
        case for y in ROWS for x in COLUMNS for case in cases(scene, y * WIDTH + x)
    )
    counts = {}
    for family in claims:
        missing = CASES[family] - shown.keys()
        if missing:
            raise RuntimeError(
                f"{len(missing)} of {len(CASES[family])} cases of {family!r} are"
                f" missing: {sorted(missing)[:5]}"
            )
        counts[family] = (sum(shown[c] for c in CASES[family]), len(CASES[family]))
    return counts


SEED = 1
GRFID, FILENAME = b"DT47", "drawn-tiles.grf"
ARCTIC, TROPIC, TOYLAND = 1, 2, 3


def newgrf() -> bytes:
    """The track types and canal features of `newgrf_drawing`, whose sprites tell each lookup
    apart. Rocks take the second set of the original's, and maglev is a type whose flat track
    is one sprite for each combination (`NoSpriteCombine`)."""
    file = newgrf_drawing.File([info(GRFID), param(0x9E, 1 << 6)])
    newgrf_drawing.track_types(file)
    newgrf_drawing.canals(file)
    groups = {1: 16, 2: 16, 8: 8, 12: 63}
    newgrf_drawing.track_type(file, newgrf_drawing.RAILTYPES, 3, b"MAGL", groups)
    file.add(grf_property(newgrf_drawing.RAILTYPES, 3, 0x10, bytes((1 << 3,))))
    return grf(file.actions, 2)


def depot_elements(scene: Scene, first: int) -> dict[int, bytes]:
    """Give each depot of the area an ID from the first free one on, and return the rows of
    the depot pool: the tile, the town and its count, no name and a build date."""
    added: dict[int, bytes] = {}
    for y, x in itertools.product(ROWS, COLUMNS):
        tile = y * WIDTH + x
        kind, m5 = scene.member("type", tile) >> 4, scene.member("m5", tile)
        if (kind, m5 >> 4) == (WATER, SHIP_DEPOT):
            if m5 & 1:  # The southern part has the northern one's depot.
                north = tile - (WIDTH if m5 & 2 else 1)
                scene.members["m2"][tile] = scene.member("m2", north)
                continue
        elif (kind, m5 >> 6) != (RAILWAY, 3):
            continue
        index = first + len(added)
        scene.members["m2"][tile] = index
        added[index] = struct.pack(">IIHBi", tile, 0, 100 + len(added), 0, 0)
    return added


def scene_save(source: Path, folder: Path, sight: Sight) -> Path:
    """The arctic climate, which has snow, and a station that reaches the area."""
    x, y = STATION_TILE % WIDTH, STATION_TILE // WIDTH
    area = "normal[0]/train_station."
    settings = {"game_creation.landscape": ARCTIC}
    if sight.signals_left:
        settings["construction.train_signal_side"] = 0
    patched = folder / "patched.sav"
    core.patch(
        source,
        patched,
        {
            "PATS": {0: settings},
            "STNN": {
                STATION_ID: {
                    area + "tile": STATION_ROWS[0] * WIDTH + x,
                    area + "w": STATION_COLUMNS[-1] + 1 - x,
                    area + "h": len(STATION_ROWS),
                }
            },
        },
    )
    if y not in STATION_ROWS:
        raise RuntimeError("the save's station lies outside its new area")
    data = patched.read_bytes()
    chunks = savegame.parse_save(data)
    scene = build(chunks, sight.parts, SEED)
    census(scene, sight.claims)
    depots = depot_elements(scene, len(chunks["DEPT"]["elements"]))
    header = chunks["DEPT"]["header"]
    assert header is not None
    data = savegame.set_elements(data, "DEPT", header, depots)
    data = savegame.set_map_arrays(data, scene.arrays())
    if sight.newgrf:
        md5sum = newgrf_drawing.md5sum(newgrf())
        row = savegame.NewGRFRow(FILENAME, GRFID, md5sum)
        data = savegame.set_newgrfs(data, [row])
    target = folder / "scene.sav"
    target.write_bytes(data)
    return target


class Climate(NamedTuple):
    """A generated map: its climate, whether its edges are free, and what it has to show: clear
    grounds with their density and snow, and types of trees."""

    landscape: str
    free_edges: bool
    grounds: set[tuple[int, int, int]]
    trees: range


CLIMATES = {
    "draw-generated-arctic": Climate(
        "arctic", True, {(0, d, 1) for d in range(4)}, range(12, 20)
    ),
    # Desert at its two densities; the trees of rainforest, desert and the rest.
    "draw-generated-tropic": Climate(
        "tropic", False, {(5, 1, 0), (5, 3, 0)}, range(20, 32)
    ),
    "draw-generated-toyland": Climate("toyland", True, set(), range(32, 41)),
}


def check_climate(name: str, save: Path) -> None:
    climate, scene = CLIMATES[name], Scene(core.read_save(save))
    inside = range(1, WIDTH - 1)
    shown = {
        case[:4] if case[0] == "clear" else case[:2]
        for y, x in itertools.product(inside, inside)
        for case in cases(scene, y * WIDTH + x)
        if case[0] in ("clear", "trees")
    }
    wanted: set[Case] = {("clear", *ground) for ground in climate.grounds}
    wanted |= {("trees", kind) for kind in climate.trees}
    if missing := wanted - shown:
        raise RuntimeError(f"{name}: the map lacks {sorted(missing)}")


def scenarios(soak: bool) -> list[Scenario]:
    drawn = drawing.scenarios(soak)[0]
    drawn.pop("save")
    made = []
    for name, sight in SCENES.items():
        settings = {section: dict(s) for section, s in sight.settings.items()}
        settings.setdefault("misc", {}).update(drawn["settings"]["misc"])
        made.append({**drawn, "name": name, "save": str(SAVE), "settings": settings})
    for name, climate in CLIMATES.items():
        settings = {
            **drawn["settings"],
            "game_creation": {"landscape": climate.landscape},
            "construction": {"freeform_edges": str(climate.free_edges).lower()},
        }
        generated = dict(kind="generate", seed=1, map_log2=7, land_generator=1)
        made.append({**drawn, **generated, "name": name, "settings": settings})
    return made


def install(scenario: Scenario, run_dir: Path) -> None:
    if scenario["name"] in SCENES and SCENES[scenario["name"]].newgrf:
        newgrf_drawing.install_file(run_dir, FILENAME, newgrf())


def game_args(scenario: Scenario) -> list[str]:
    return [*drawing.arguments(BLITTER), "-d", "grf=1"]


def game_environment(scenario: Scenario) -> dict[str, str]:
    return drawing.game_environment(scenario)


def prepare(scenario: Scenario, job: core.Job, result: dict[str, Any]) -> Scenario:
    if scenario["name"] in CLIMATES:
        return scenario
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
    newgrf_drawing.check_loaded(run)
    exit_save = run["snapshots"][-1]
    if scenario["name"] in CLIMATES:
        check_climate(scenario["name"], exit_save)
    else:
        # A game that repaired or advanced the scene draws something else.
        before, after = (core.read_save(p) for p in (Path(scenario["save"]), exit_save))
        for cid, _ in ARRAYS.values():
            if before[cid]["raw"] != after[cid]["raw"]:
                raise RuntimeError(f"{run['dir']}: the game changed {cid}")
    drawing.check_images(run, mode, role, result, BLITTER)
