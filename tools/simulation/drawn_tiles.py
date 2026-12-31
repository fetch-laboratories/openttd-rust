"""Scenes that show how each type of tile is drawn: land, water, rail, catenary and roads
(#1447).

A scene is a save whose map arrays this module writes. It takes a played map, fills the
largest part of it that has no building, and leaves the rest and nearly every pool alone. The
save stays paused, so no tile loop changes it, and the exit save shows that the game kept
every byte of it. Only tiles that the game can reach go in: `Scene.fill` and the fixtures take
the original's own rules for tracks on slopes, floods, fences, bridges and the like.

Heights are pseudo-random, so every slope occurs beside every other. `Scene.fill` gives each
tile the choice that shows most of what the scene has not shown yet. `cases` then reads the
finished arrays and names what each tile shows, and a scene stops if one of the cases that it
claims (`CASES`, `SCENES`) is missing: an equal image of an empty field proves nothing.

`draw-tiles-*` draw the scenes, with transparent and with invisible objects and with NewGRFs.
`draw-generated-*` draw a map of each other climate as the original generates it.
"""

import itertools
import random
import struct
from collections import Counter
from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence
from pathlib import Path
from typing import Any, NamedTuple

from . import core, drawing, newgrf_drawing, savegame
from .core import ROOT
from .newgrf_loading import Real, grf, grf_property, info, param
from .tile_rules import (
    AXIS_X,
    BLOCKED,
    BRIDGE,
    BY_FOUNDATION,
    CANAL,
    CLEAR,
    COAST,
    COMPANY,
    CROSSING_SLOPES,
    EDGE_ROADS,
    EDGE_TRACKS,
    ELECTRIC,
    FENCES,
    FLAT,
    GRASS_LAND,
    HALF_WATER,
    INCLINED,
    LAMPS,
    LOCK,
    LOWER,
    MAGLEV,
    MONORAIL,
    NEIGHBOURS,
    NO_ROAD,
    NOBODY,
    NONE,
    OPEN,
    PARALLEL,
    PAVED,
    PYLONS,
    RAIL,
    RAILWAY,
    RIGHT,
    RIVER,
    ROAD,
    ROAD_X,
    ROADSIDES,
    SEA,
    SHIP_DEPOT,
    SHORES,
    SIGNAL_BITS,
    SLOPES,
    SNOW,
    STATION,
    STEEP,
    STEPS,
    STRAIGHT_ROADS,
    TOWN,
    TRACKS,
    TREES,
    VALID_ROADS,
    VALID_TRACKS,
    WALLS,
    WATER,
    WIRES,
    WOODED,
    WOODED_SHORES,
    WORKS,
    Foundation,
    Tile,
    X,
    Y,
    bridge_foundation,
    bridge_head_slope,
    clear,
    crossing,
    depot_slope,
    edge,
    field,
    founded,
    possible_blocks,
    rail,
    rail_depot,
    rail_foundation,
    rail_grounds,
    road,
    road_depot,
    road_foundation,
    road_tunnel,
    road_waypoint,
    slope_of,
    station,
    trees,
    tunnel_or_bridge,
    water,
    with_signals,
)

Scenario = dict[str, Any]
Case = tuple[Any, ...]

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
# A rail station of the save and its tiles, west of the area. The scenes with stations add
# tiles to it within the original's largest spread, 12 tiles.
STATION_ID, STATION_TILE = 7, 8663
FIRST_WAYPOINT = 14  # Behind the save's stations.
WAYPOINT_NAME = 0x6018  # STR_SV_STNAME_WAYPOINT.
WPF_ROAD = 1 << 0  # Of `Waypoint::waypoint_flags`.
STATION_COLUMNS, STATION_ROWS = range(94, 99), range(62, 74)
LARGEST_SPREAD = 64  # Of the setting `station.station_spread`.

# The layouts of the stations below a bridge: of their three tiles for each axis, two get
# the station type in `newgrf`.
BRIDGED = (0, 2, 4, 1, 3, 5)

# The flags of the four pairs of layouts of the station type in `newgrf`: those that no
# station of the original has.
STATION_FLAGS = (BLOCKED | WIRES | PYLONS, BLOCKED, 0, PYLONS)

RIDGES = 0.15  # How often `Scene.hills` makes a slope with opposite corners raised.


class Spot(NamedTuple):
    """A tile to fill."""

    tile: int
    slope: int
    low: bool  # At sea level.
    bridged: bool


class Heads(NamedTuple):
    """The heads of a bridge: flat and raised by some levels, or slopes that rise to it."""

    kind: int = RAIL
    rise: int = 0
    inclined: bool = False
    # A head for its direction, in place of a wooden bridge's of the rail type `kind`.
    make: Callable[[int], Tile] | None = None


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
        self.chunks = chunks
        self.height = self.members["height"]
        self.rng = random.Random(seed)
        self.fixed: set[int] = set()
        self.shown: Counter[Case] = Counter()
        self.waypoints: list[
            tuple[int, int, int]
        ] = []  # Northern tile, width and height.
        # What the tiles of other modules add to the save.
        self.additions: list[Callable[[bytes], bytes]] = []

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
        heads: "Heads",
    ) -> None:
        """None under the bridge is a tile that something else puts there."""
        step = WIDTH if axis else 1
        south = north + step * (len(under) + 1)
        z = self.slope(north)[1] + heads.rise
        if heads.rise or not heads.inclined:
            for head in (north, south):
                self.lift(head, z)
        if heads.inclined:
            across = 1 if axis else WIDTH
            for corner in (north, south + step):
                self.lift_corner(corner, z + 1)
                self.lift_corner(corner + across, z + 1)
        reserved = self.rng.random() < 0.5
        for head, direction in ((north, 2 - axis), (south, 3 * axis)):
            made = tunnel_or_bridge(direction, heads.kind, True, reserved)
            self.put(head, heads.make(direction) if heads.make else made, fixed=True)
        for i, values in enumerate(under, 1):
            tile = north + step * i
            self.members["type"][tile] |= axis + 1 << 2
            if values is not None:
                self.put(tile, values, fixed=True)

    def tunnel(self, north: int, axis: int, entrance: Callable[[int], Tile]) -> None:
        """Through a hill two tiles wide. An entrance is made for its direction."""
        step, across = (WIDTH, 1) if axis else (1, WIDTH)
        z = self.slope(north)[1]
        for i in range(1, 4):
            self.lift_corner(north + step * i, z + 1)
            self.lift_corner(north + step * i + across, z + 1)
        for tile, direction in ((north, 2 - axis), (north + 3 * step, 3 * axis)):
            self.put(tile, entrance(direction), fixed=True)

    def waypoint(self, north: int, axis: int) -> None:
        """A road waypoint across several roads."""
        looks = [(side, snow) for snow in (False, True) for side in range(3)]
        index = FIRST_WAYPOINT + len(self.waypoints)
        for i, look in enumerate(looks):
            tile = north + i * (1 if axis else WIDTH)
            types = ROADS[(i + axis) % len(ROADS)]
            self.put(tile, road_waypoint(index, axis, look, types), fixed=True)
        width, height = (len(looks), 1) if axis else (1, len(looks))
        self.waypoints.append((north, width, height))

    def canals(self, top: int, rows: int, families: Sequence[str]) -> int:
        """A field of canals, rivers and land with every case of the families: each pattern
        of neighbours of a canal, or each that looks different, of a river too. A random
        field misses many, so change single tiles while no change loses more cases than it
        brings. Returns the row behind the field."""
        kinds = (GRASS_LAND, water(OPEN, CANAL), water(OPEN, RIVER))
        columns = range(COLUMNS[0] + 5, COLUMNS[-1] - 1)
        for y, x in itertools.product(range(top, top + rows), columns):
            self.put(y * WIDTH + x, self.rng.choice(kinds), fixed=True)
        missing = set().union(*(CASES[family] for family in families))
        found: Counter[Case] = Counter()

        def count(tiles: Iterable[int], sign: int) -> None:
            for tile in tiles:
                for case in cases(self, tile):
                    found[case] += sign
                    if found[case] == (sign > 0) and case in wanted:
                        (missing.discard if sign > 0 else missing.add)(case)

        wanted = frozenset(missing)
        inside = [
            y * WIDTH + x for y in range(top + 1, top + rows - 1) for x in columns[1:-1]
        ]
        count(inside, 1)
        judges = frozenset(inside)
        for _ in range(100_000):
            if not missing:
                return top + rows
            tile, before = self.rng.choice(inside), len(missing)
            old = next(k for k in kinds if k["m1"] == self.member("m1", tile))
            near = [tile, *(tile + dy * WIDTH + dx for dx, dy in NEIGHBOURS)]
            near = [at for at in near if at in judges]
            count(near, -1)
            self.put(tile, self.rng.choice(kinds))
            count(near, 1)
            if len(missing) > before:
                count(near, -1)
                self.put(tile, old)
                count(near, 1)
        raise RuntimeError(f"a field of {rows} rows lacks {len(missing)} patterns")

    # Single tiles.

    def fill(
        self,
        rows: range,
        propose: Callable[["Scene", "Spot"], Tile],
        tries: int = 12,
    ) -> None:
        """Each tile without a fixture gets the proposal of whose cases most are new, or else
        the one with the rarest. By share, for a crossing shows fewer cases than track."""
        for y, x in itertools.product(rows, COLUMNS):
            tile = y * WIDTH + x
            if tile in self.fixed:
                continue
            slope, z = self.slope(tile)
            spot = Spot(tile, slope, z == 0, bool(self.member("type", tile) & 0x0C))
            best, score = GRASS_LAND, (-1.0, 0.0)
            # The slopes with two opposite corners raised are rare and take most tracks.
            for _ in range(tries * 4 if slope in (5, 10) else tries):
                proposal = propose(self, spot)
                self.put(tile, proposal)
                found = [self.shown[case] for case in cases(self, tile)] or [WIDTH]
                now = (found.count(0) / len(found), -sum(found) / len(found))
                if now > score:
                    best, score = proposal, now
            self.put(tile, best)
            self.shown.update(cases(self, tile))

    def grass(self, rows: range) -> None:
        """Grass on each tile without a fixture."""
        for y, x in itertools.product(rows, COLUMNS):
            if y * WIDTH + x not in self.fixed:
                self.put(y * WIDTH + x, GRASS_LAND)

    def foundation(self, tile: int) -> Foundation:
        """`GetFoundation_*` of the tiles that a scene has."""
        slope, _ = self.slope(tile)
        kind, m5 = self.member("type", tile) >> 4, self.member("m5", tile)
        if kind == RAILWAY and m5 >> 6 != 3:
            found = rail_foundation(slope, m5 & 63)
            assert found is not None
            return found
        if kind == ROAD and m5 >> 6 == 0:
            found = road_foundation(slope, m5 & 15 | self.member("m3", tile) & 15)
            assert found is not None
            return found
        if kind == BRIDGE and m5 & 0x80:
            return bridge_foundation(slope, m5 & 1)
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
    elif kind == ROAD or has_other_road(scene, tile):
        yield from road_cases(scene, tile, slope)
    electric = scene.member("m8", tile) & 63 == ELECTRIC
    if electric and kind in (RAILWAY, ROAD, STATION, BRIDGE):
        yield from catenary_cases(scene, tile, kind, slope)


def clear_cases(scene: Scene, tile: int, slope: int) -> Iterator[Case]:
    m3, m4, m5 = (scene.member(m, tile) for m in ("m3", "m4", "m5"))
    if m5 >> 2 & 7 != 3:
        yield ("clear", m5 >> 2 & 7, m5 & 3, m3 >> 4 & 1, slope)
        if m5 >> 2 & 7 == 2 and not m3 >> 4 & 1:
            # The lowest bit of `TileHash`, which chooses one of two sets of rocks.
            x, y = tile % WIDTH, tile // WIDTH
            yield ("rocks", (x ^ x >> 2 ^ y) - (y >> 2) & 1)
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
    if water_class == CANAL:
        yield ("canal", pattern)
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
    held = 0
    if reserved := m2 >> 8 & 7:
        held = tracks if m2 >> 11 & 1 else 1 << reserved - 1
    whole = kind == MAGLEV and founded(slope, foundation)[0] == 0
    if whole:
        yield ("whole track", tracks)
    for track in TRACKS:
        if held & track:
            yield ("reserved", track, slope)
            if whole:
                yield ("reserved whole track", track)
    if m5 >> 6 & 1:
        yield from signal_cases(tracks, m2, m3, m4)


def signal_cases(tracks: int, m2: int, m3: int, m4: int) -> Iterator[Case]:
    for track in TRACKS:
        shift = 4 if track in (LOWER, RIGHT) else 0
        for bit in SIGNAL_BITS[track] if tracks & track else ():
            if m3 >> 4 + bit & 1:
                yield (
                    *("signal", track, bit, m2 >> shift & 7),
                    *(m2 >> shift + 3 & 1, m4 >> 4 + bit & 1),
                )


def has_other_road(scene: Scene, tile: int) -> bool:
    """Whether a tile is the entrance of a road tunnel or a road waypoint."""
    kind = scene.member("type", tile) >> 4
    if kind == BRIDGE:
        return scene.member("m5", tile) >> 2 & 3 == 1
    return kind == STATION and scene.member("m6", tile) >> 3 & 15 == 8


def road_types(scene: Scene, tile: int) -> tuple[bool, bool]:
    """Whether a tile of roads has a road and a tram track."""
    road_type = scene.member("m4", tile) & 63
    tram_type = scene.member("m8", tile) >> 6 & 63
    return road_type != NO_ROAD, tram_type != NO_ROAD


def road_cases(scene: Scene, tile: int, slope: int) -> Iterator[Case]:
    m5 = scene.member("m5", tile)
    has_road, has_tram = road_types(scene, tile)
    types = "both" if has_road and has_tram else "road" if has_road else "tram"
    kind = scene.member("type", tile) >> 4
    if kind == BRIDGE:
        yield ("road tunnel", types, m5 & 3)
    elif kind == STATION:
        side, snow = scene.member("m3", tile) >> 2 & 3, scene.member("m8", tile) >> 15
        yield ("road waypoint", types, m5 & 1)
        yield ("road waypoint ground", side, snow)
    elif m5 >> 6 == 2:
        yield ("road depot", types, m5 & 3)
        yield ("road depot slope", m5 & 3, slope)
    elif m5 >> 6 == 1:
        yield from crossing_cases(scene, tile, slope, types)
    else:
        yield from plain_road_cases(scene, tile, slope, types)


def crossing_cases(scene: Scene, tile: int, slope: int, types: str) -> Iterator[Case]:
    m5, side = scene.member("m5", tile), scene.member("m6", tile) >> 3 & 7
    snow = scene.member("m7", tile) >> 5 & 1
    axis, kind = m5 & 1, scene.member("m8", tile) & 63
    ground = 3 if snow else min(side, PAVED)
    yield ("crossing slope", axis, slope)
    yield ("crossing ground", kind, axis, m5 >> 5 & 1, ground)
    yield ("crossing roads", types, m5 >> 4 & 1)
    if kind != MONORAIL:
        yield ("crossings beside", axis, *crossings_beside(scene, tile, axis))


def plain_road_cases(scene: Scene, tile: int, slope: int, types: str) -> Iterator[Case]:
    m5, side = scene.member("m5", tile), scene.member("m6", tile) >> 3 & 7
    snow = scene.member("m7", tile) >> 5 & 1
    pieces, tram = m5 & 15, scene.member("m3", tile) & 15
    every, top = pieces | tram, scene.top(tile)[0]
    yield ("road", types, slope, every)
    if slope == 0 and types == "both":
        yield ("road and tram", pieces, tram)
    yield ("roadside", side, snow, types, top != 0)
    if one_way := m5 >> 4 & 3:
        yield ("one way", one_way, pieces, top)
    if side in WORKS:
        yield ("road works", side, bool(every & ROAD_X))
        return
    if side in (LAMPS, WOODED):
        # Only a road with two pieces has details, but the table is read at those of both.
        if pieces & (pieces - 1):
            yield ("road details", side, every, top)
        elif every & (every - 1):
            yield ("no road details", side)
    yield from road_wire_cases(scene, tile, top)


def road_wire_cases(scene: Scene, tile: int, top: int) -> Iterator[Case]:
    pieces, tram = scene.member("m5", tile) & 15, scene.member("m3", tile) & 15
    if pieces:
        yield ("road wires", pieces, top)
        yield ("road owner", scene.member("m1", tile))
    if tram:
        yield ("tram wires", tram, top)
        yield ("tram owner", scene.member("m3", tile) >> 4)
        if tram.bit_count() > 2:
            yield ("tram junction", tram, wired_edges(scene, tile, tram))


def crossings_beside(scene: Scene, tile: int, axis: int) -> tuple[bool, bool]:
    """Whether a level crossing of the same road lies to the north and to the south."""
    step = WIDTH if axis else 1
    found = (
        scene.member("type", near) >> 4 == ROAD
        and scene.member("m5", near) >> 6 == 1
        and scene.member("m5", near) & 1 == axis
        for near in (tile - step, tile + step)
    )
    north, south = found
    return north, south


def wired_edges(scene: Scene, tile: int, tram: int) -> int:
    """The pieces of a tram junction that lead to a tile with wires, which a tram has: none
    if there is only one, since the junction then keeps all of its wires."""
    edges = 0
    for (dx, dy), piece in zip(STEPS, EDGE_ROADS, strict=True):
        near = tile + dy * WIDTH + dx
        is_road = scene.member("type", near) >> 4 == ROAD or has_other_road(scene, near)
        if tram & piece and is_road:
            edges |= piece * road_types(scene, near)[1]
    return edges if edges & (edges - 1) else 0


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
    elif kind == ROAD and m5 >> 6 == 0:
        yield from road_bridge_cases(scene, tile, axis - 1, min(clearance, 3))
    elif kind == STATION:
        yield ("bridge over station", m5 & 1, scene.member("m4", tile) != 0)
    if electric:
        yield ("wires on bridge", axis - 1, tile % WIDTH & 1, tile // WIDTH & 1)
        if scene.member("type", tile + step) >> 4 == BRIDGE:
            # The last wire is a short one if the length is odd.
            length = (tile - head) // step
            yield ("last wire", axis - 1, length % 2)


def road_bridge_cases(
    scene: Scene, tile: int, axis: int, clearance: int
) -> Iterator[Case]:
    """Lamps and trees need more room below a bridge than wires, and pillars stand at the edges
    without a road."""
    pieces, tram = scene.member("m5", tile) & 15, scene.member("m3", tile) & 15
    side = scene.member("m6", tile) >> 3 & 7
    yield ("bridge pillars at road", axis, pieces | tram)
    if side in WORKS:
        yield ("bridge over road", axis, "works", clearance)
        return
    if tram:
        yield ("bridge over road", axis, "wires", clearance)
    if side in (LAMPS, WOODED) and pieces & (pieces - 1):
        yield ("bridge over road", axis, side, clearance)


NEAR_WIRES = ("track", "plain rail", "station", "crossing", "tunnel", "bridge", "depot")


def catenary_cases(scene: Scene, tile: int, kind: int, slope: int) -> Iterator[Case]:
    m5 = scene.member("m5", tile)
    if kind == STATION:
        if not has_rail(scene, tile):
            return
        yield ("wires at station", m5)
        yield ("station flags", m5 & 1, scene.member("m3", tile) & 7)
    elif kind == ROAD:
        yield ("wires at crossing", m5 & 1, slope)
    elif kind == BRIDGE:
        yield ("wires at head", m5 >> 7, m5 & 3, slope)
        dx, dy = STEPS[m5 & 3]
        if m5 & 0x80 and scene.member("type", tile + dy * WIDTH + dx) >> 4 == BRIDGE:
            yield ("wires at joined heads", m5 & 3)
    elif m5 >> 6 == 3:
        yield ("wires at depot", m5 & 3)
    else:
        tracks = m5 & 63
        yield ("wires", slope, tracks)
        if tracks in TRACKS:
            yield ("wire place", tracks, tile % WIDTH & 1, tile // WIDTH & 1)
        yield from edge_wire_cases(scene, tile, tracks)


def edge_wire_cases(scene: Scene, tile: int, tracks: int) -> Iterator[Case]:
    """What electric track runs into. At a junction, a blocked station in line with it keeps
    the wires towards it if it has some itself."""
    for direction, (dx, dy) in enumerate(STEPS):
        beside = tile + dy * WIDTH + dx
        near = neighbour(scene, beside) if tracks & EDGE_TRACKS[direction] else None
        if near:
            yield ("wires beside", direction, near)
        if near == "station" and tracks & (tracks - 1):
            axis, flags = scene.member("m5", beside) & 1, scene.member("m3", beside)
            if axis == direction & 1 and flags & BLOCKED:
                yield ("blocked at junction", axis, flags & WIRES)


def has_rail(scene: Scene, tile: int) -> bool:
    """`HasStationRail` of a station tile: a train station or a rail waypoint."""
    return scene.member("m6", tile) >> 3 & 15 in (0, 7)


def neighbour(scene: Scene, tile: int) -> str | None:
    kind, m5 = scene.member("type", tile) >> 4, scene.member("m5", tile)
    if kind not in (RAILWAY, ROAD, STATION, BRIDGE):
        return None
    if kind == STATION and not has_rail(scene, tile):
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
ROADS = ("road", "tram", "both")
JUNCTIONS = tuple(pieces for pieces in range(16) if pieces.bit_count() > 1)
# A straight road and each slope that it can rise on.
ROAD_SLOPES = [
    (STRAIGHT_ROADS[direction & 1], slope) for direction, slope in enumerate(INCLINED)
]

# Every case of each family, from the original's rules and not from what a scene shows.
CASES: dict[str, set[Case]] = {
    "clear": {("clear", *g, slope) for g in GROUNDS for slope in SLOPES},
    "field": product("field", range(10), SLOPES),
    "fence": product("fence", range(4), range(1, 7), SLOPES),
    # The types of the arctic climate.
    "trees": product("trees", range(12, 20), range(4), range(7)),
    "tree ground": {("tree ground", *g, s) for g in TREE_GROUNDS for s in SLOPES}
    | product("tree ground", (3,), (3,), WOODED_SHORES),
    "canal": product("canal", range(256)),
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
    "bridge over water": product("bridge over water", range(2), ("open water",), (1, 2))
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
    "wire place": product("wire place", TRACKS, range(2), range(2)),
    "wires beside": product("wires beside", range(4), NEAR_WIRES),
    "wires at station": product("wires at station", range(8)),
    "wires at crossing": product("wires at crossing", range(2), CROSSING_SLOPES),
    "wires at head": {("wires at head", 1, d, 0) for d in range(4)}
    | {
        ("wires at head", bridge, d, INCLINED[d ^ 2 * bridge])
        for bridge in range(2)
        for d in range(4)
    },
    "wires at depot": product("wires at depot", range(4)),
    "wires at bridge": product("wires at bridge", range(2), TRACKS, (1, 2)),
    "bridge over station": product("bridge over station", range(2), (False, True)),
    "wires on bridge": product("wires on bridge", range(2), range(2), range(2)),
    "last wire": product("last wire", range(2), range(2)),
    "wires at joined heads": product("wires at joined heads", range(4)),
    "road": {
        ("road", types, slope, pieces | tram)
        for slope, valid in VALID_ROADS.items()
        for pieces, tram in valid
        for types in ("both" if pieces and tram else "road" if pieces else "tram",)
    },
    "road and tram": product("road and tram", range(1, 16), range(1, 16)),
    # The game starts works where road and tram have at least two pieces together, on a flat
    # foundation surface.
    "roadside": product("roadside", ROADSIDES, range(2), ROADS, (False, True))
    | product("roadside", WORKS, range(2), ROADS, (False,)),
    "road works": product("road works", WORKS, (False, True)),
    "road details": product("road details", (LAMPS, WOODED), JUNCTIONS, (0,))
    | {("road details", s, r, t) for s in (LAMPS, WOODED) for r, t in ROAD_SLOPES},
    "no road details": product("no road details", (LAMPS, WOODED)),
    "one way": product("one way", range(1, 4), STRAIGHT_ROADS, (0,))
    | {("one way", d, r, t) for d in range(1, 4) for r, t in ROAD_SLOPES},
    **{
        family: product(family, range(1, 16), (0,))
        | {(family, r, t) for r, t in ROAD_SLOPES}
        for family in ("road wires", "tram wires")
    },
    # A tram's owner has four bits, so nobody is saved as the town.
    "tram owner": product("tram owner", (COMPANY, TOWN)),
    "tram junction": {
        ("tram junction", tram, wired)
        for tram in JUNCTIONS
        if tram.bit_count() > 2
        for wired in (0, *JUNCTIONS)
        if not wired & ~tram
    },
    "road depot": product("road depot", ("road", "tram"), range(4)),
    "road depot slope": {
        ("road depot slope", d, slope)
        for d in range(4)
        for slope in SLOPES
        if depot_slope(d, slope)
    },
    "road tunnel": product("road tunnel", ROADS, range(4)),
    "road waypoint": product("road waypoint", ROADS, range(2)),
    "road waypoint ground": product("road waypoint ground", range(3), range(2)),
    "crossing slope": product("crossing slope", range(2), CROSSING_SLOPES),
    # Barren land, grass, pavement and snow or desert.
    "crossing ground": product(
        "crossing ground", range(4), range(2), range(2), range(4)
    ),
    "crossing roads": product("crossing roads", ROADS, range(2)),
    "bridge over road": product(
        "bridge over road", range(2), ("works", "wires", LAMPS, WOODED), (1, 2, 3)
    ),
    "bridge pillars at road": product("bridge pillars at road", range(2), range(1, 16)),
    # What `newgrf` changes too: crossings of track that lies on a ground of its own, and roads
    # with wires.
    "crossings beside": product(
        "crossings beside", range(2), (False, True), (False, True)
    ),
    "road owner": product("road owner", (COMPANY, TOWN, NOBODY)),
    # What `newgrf` changes: stations of its type, maglev track and rocks.
    "station flags": product(
        "station flags", range(2), (WIRES, WIRES | PYLONS, *STATION_FLAGS)
    ),
    "blocked at junction": product("blocked at junction", range(2), (0, WIRES)),
    "whole track": product("whole track", range(1, 64)),
    "reserved whole track": product("reserved whole track", TRACKS),
    "rocks": product("rocks", range(2)),
}


# What each kind of scene proposes for a tile.


def propose_land(scene: Scene, spot: Spot) -> Tile:
    rng = scene.rng
    share = rng.random()
    if share < 0.4 or spot.bridged:
        return clear(*rng.choice(LAND_GROUNDS))
    if share < 0.6:
        return field(rng.randrange(10), [rng.randrange(7) for _ in range(4)])
    ground = rng.choice(LAND_TREE_GROUNDS)
    if spot.low and spot.slope in WOODED_SHORES and rng.random() < 0.3:
        ground = (3, 3)
    return trees(rng.randrange(12, 20), rng.randrange(4), rng.randrange(7), *ground)


LAND_GROUNDS = [(g, d, bool(snow)) for g, d, snow in sorted(GROUNDS)]
LAND_TREE_GROUNDS = sorted(TREE_GROUNDS)


def propose_water(scene: Scene, spot: Spot) -> Tile:
    """Water on the level, rivers down a slope and the coast at sea level."""
    if spot.low and spot.slope in SHORES:
        return water(COAST, SEA)
    if spot.slope in (0, *INCLINED):
        return water(OPEN, SEA if spot.low else RIVER)
    return GRASS_LAND


def propose_rail(
    scene: Scene,
    spot: Spot,
    kinds: Sequence[int] = (RAIL, ELECTRIC, MONORAIL, MAGLEV),
) -> Tile:
    rng, kind, slope = scene.rng, scene.rng.choice(kinds), spot.slope
    if rng.random() < 0.06 and not spot.bridged:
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
    grounds = rail_grounds(slope, tracks, spot.low)
    ground = min(
        rng.sample(grounds, min(len(grounds), 6)),
        key=lambda g: scene.shown[ground_case(slope, foundation, g)],
    )
    made = rail(tracks, kind, ground, reserved if rng.random() < 0.5 else 0)
    if tracks in NOT_OVERLAPPING and rng.random() < 0.5:
        made = with_signals(made, rng)
    return made


def propose_wires(scene: Scene, spot: Spot) -> Tile:
    """Mostly electric track, with stations where the save's station can reach."""
    rng = scene.rng
    reserved, kind = rng.random() < 0.5, ELECTRIC if rng.random() < 0.85 else RAIL
    if not spot.bridged:
        x, y = spot.tile % WIDTH, spot.tile // WIDTH
        near_station = x in STATION_COLUMNS and y in STATION_ROWS
        if near_station and spot.slope == 0 and rng.random() < 0.5:
            return station(STATION_ID, rng.randrange(8), kind, reserved)
        if spot.slope in CROSSING_SLOPES and rng.random() < 0.1:
            return crossing(rng.randrange(2), kind, (reserved, False))
        if rng.random() < 0.05:
            return GRASS_LAND
    return propose_rail(scene, spot, (kind,))


def propose_road(scene: Scene, spot: Spot) -> Tile:
    """Roads, tram tracks and both, with some level crossings and depots."""
    rng, slope = scene.rng, spot.slope
    share = rng.random()
    if share < 0.1:
        return GRASS_LAND  # Which has no wires for a junction beside it.
    if share < 0.13 and not spot.bridged:
        turned = rng.sample(range(4), 4)
        family = "road depot slope"
        direction = min(turned, key=lambda d: scene.shown[family, d, slope])
        if depot_slope(direction, slope):
            return road_depot(direction, tram=rng.random() < 0.5)
    snow = rng.random() < 0.3
    if share < 0.25 and not spot.bridged and slope in CROSSING_SLOPES:
        types = rng.choice(ROADS)
        return crossing(
            rng.randrange(2),
            rng.randrange(4),
            (rng.random() < 0.5, rng.random() < 0.5),
            look=(rng.choice(ROADSIDES), snow),
            types=types,
        )
    return propose_plain_road(scene, slope, snow)


def propose_plain_road(scene: Scene, slope: int, snow: bool) -> Tile:
    rng = scene.rng
    # Most combinations are of both.
    types = rng.choice((*ROADS, "both", "both"))
    valid = [
        (pieces, tram)
        for pieces, tram in VALID_ROADS[slope]
        if bool(pieces) == (types != "tram") and bool(tram) == (types != "road")
    ]
    if slope or types != "both":
        unions = {pieces | tram for pieces, tram in valid}
        wanted = min(
            rng.choices(sorted(unions), k=6),
            key=lambda every: scene.shown["road", types, slope, every],
        )
        valid = [road for road in valid if road[0] | road[1] == wanted]
    pieces, tram = min(
        rng.choices(valid, k=12), key=lambda road: scene.shown["road and tram", *road]
    )
    every = pieces | tram
    foundation = road_foundation(slope, every)
    assert foundation is not None
    level = founded(slope, foundation)[0] == 0
    sides = ROADSIDES
    if level and every & (every - 1) and rng.random() < 0.2:
        sides = WORKS
    one_way = 0
    if pieces in STRAIGHT_ROADS and rng.random() < 0.5:
        one_way = rng.randrange(1, 4)
    return road(
        pieces,
        tram,
        (rng.choice(sides), snow),
        one_way,
        owners=(
            rng.choice((COMPANY, TOWN, NOBODY)) if pieces else COMPANY,
            rng.choice((COMPANY, NOBODY)),
        ),
    )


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
        scene.bridge(north, bridge_axis, under, Heads(rise=2))

    for lock_axis, bridge_axis in itertools.product(range(2 * level), range(2)):
        size = (13, 6) if bridge_axis == AXIS_X else (6, 13)
        yield *size, lambda at, a=lock_axis, b=bridge_axis: over_lock(at, a, b)
    canal = water(OPEN, CANAL)
    for axis, inclined in itertools.product(range(2 * level), (False, True)):
        size = (8, 4) if axis == AXIS_X else (4, 8)
        yield (
            *size,
            lambda at, a=axis, i=inclined: scene.bridge(
                at + WIDTH + 1, a, [canal] * 3, Heads(inclined=i)
            ),
        )
    for axis in range(2) if level else ():
        size = (9, 4) if axis == AXIS_X else (4, 9)
        under = [GRASS_LAND, canal, canal, GRASS_LAND]
        yield (
            *size,
            lambda at, a=axis, u=under: scene.bridge(
                at + WIDTH + 1, a, u, Heads(rise=1)
            ),
        )
    for axis in range(2) if not level else ():
        size = (9, 4) if axis == AXIS_X else (4, 9)
        shore, sea = water(COAST, SEA), water(OPEN, SEA)
        under = [shore, sea, sea, shore]
        yield (
            *size,
            lambda at, a=axis, u=under: scene.bridge(
                at + WIDTH + 1, a, u, Heads(rise=1)
            ),
        )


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
        yield (
            *size,
            lambda at, a=axis, r=rise, u=under, i=start: scene.bridge(
                at + i, a, u, Heads(kind, r)
            ),
        )


def wire_fixtures(scene: Scene) -> Iterator[tuple[int, int, Callable[[int], None]]]:
    """Tunnels, and bridges of an odd length and of none, from inclined heads."""
    for axis in range(2):
        size = (6, 3) if axis == AXIS_X else (3, 6)
        yield (
            *size,
            lambda at, a=axis: scene.tunnel(
                at + WIDTH + 1,
                a,
                lambda d: tunnel_or_bridge(
                    d, ELECTRIC, False, scene.rng.random() < 0.5
                ),
            ),
        )
        for length in (0, 3):
            size = (length + 4, 3) if axis == AXIS_X else (3, length + 4)
            under = [rail((Y, X)[axis], ELECTRIC)] * length
            yield (
                *size,
                lambda at, a=axis, u=under: scene.bridge(
                    at + WIDTH + 1, a, u, Heads(ELECTRIC, inclined=True)
                ),
            )
    yield from rail_bridges(scene, ELECTRIC)


def road_fixtures(scene: Scene) -> Iterator[tuple[int, int, Callable[[int], None]]]:
    """Bridges at three heights over each road, and crossings side by side."""
    looks = itertools.cycle((LAMPS, WOODED, *WORKS))
    for axis, rise in itertools.product(range(2), range(3)):
        under = []
        for pieces in range(1, 16):
            both = pieces.bit_count() > 1
            side = next(looks) if both else ROADSIDES[rise]
            under.append(road(pieces, pieces, (side, False)))
        # The heads stand on hills, which straight roads climb.
        slope = [road(STRAIGHT_ROADS[axis], look=(PAVED, False))] * rise
        under = [*slope, *under, *slope]
        size = (len(under) + 4, 5) if axis == AXIS_X else (5, len(under) + 4)
        yield (
            *size,
            lambda at, a=axis, r=rise, u=under: scene.bridge(
                at + WIDTH + 1, a, u, Heads(rise=r)
            ),
        )
    for axis, kind, length in itertools.product(
        range(2), (RAIL, MONORAIL), range(1, 4)
    ):
        size = (length + 2, 3) if axis == AXIS_X else (3, length + 2)
        yield *size, lambda at, a=axis, k=kind, n=length: crossings(scene, at, a, k, n)


def road_passages(
    scene: Scene,
) -> Iterator[tuple[int, int, Callable[[int], None]]]:
    """Tunnels for each kind of road, and waypoints."""
    for axis in range(2):
        for types in ROADS:
            size = (6, 3) if axis == AXIS_X else (3, 6)
            yield (
                *size,
                lambda at, a=axis, t=types: scene.tunnel(
                    at + WIDTH + 1, a, lambda d: road_tunnel(d, t)
                ),
            )
        size = (3, 8) if axis == AXIS_X else (8, 3)
        yield *size, lambda at, a=axis: scene.waypoint(at + WIDTH + 1, a)


def tram_junctions(
    scene: Scene,
) -> Iterator[tuple[int, int, Callable[[int], None]]]:
    """A junction to all sides for each choice of sides with wires."""

    def place(at: int, wired: int) -> None:
        middle = at + WIDTH + 1
        scene.put(middle, road(0, 15), fixed=True)
        for (dx, dy), piece in zip(STEPS, EDGE_ROADS, strict=True):
            beside = road(0, 15) if wired & piece else GRASS_LAND
            scene.put(middle + dy * WIDTH + dx, beside, fixed=True)

    for wired in JUNCTIONS:
        yield 3, 3, lambda at, w=wired: place(at, w)


def crossings(scene: Scene, at: int, axis: int, kind: int, length: int) -> None:
    """A road over parallel tracks."""
    for i in range(length):
        tile = at + WIDTH + 1 + i * (WIDTH if axis else 1)
        scene.put(tile, crossing(axis, kind, (False, False)), fixed=True)


class Part(NamedTuple):
    """Rows of the area with one kind of tiles."""

    rows: range
    kind: str
    level: int | None = None  # Of a plain, for fixtures.
    still: float = 0.0
    # Places the fixtures of another module's scene, and returns the row behind them. The rest
    # of such a part is grass.
    place: Callable[["Scene", "Part"], int] | None = None


PROPOSALS: dict[str, Callable[..., Tile]] = {
    "land": propose_land,
    "water": propose_water,
    "canals": propose_water,
    "edges": propose_water,
    "rail": propose_rail,
    "catenary": propose_wires,
    "road": propose_road,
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
        under = [station(STATION_ID, layout, ELECTRIC, False) for layout in BRIDGED]
        at = STATION_ROWS[0] * WIDTH + STATION_COLUMNS[2]
        scene.bridge(at, 1, under, Heads(ELECTRIC))
    for part in parts:
        if part.level is not None:
            place_fixtures(scene, part)
    for part in parts:
        if part.place is None:
            scene.fill(part.rows, PROPOSALS[part.kind])
        else:
            scene.grass(part.rows)
    check_heights(scene)
    return scene


def place_fixtures(scene: Scene, part: Part) -> None:
    top = part.rows[0] + 2
    if part.place:
        end = part.place(scene, part)
    elif part.kind == "canals":
        end = scene.canals(top, 46, ("canal", "edges"))
    elif part.kind == "edges":
        items = (*locks(scene), *ship_depots(scene, (CANAL, RIVER)))
        end = scene.canals(scene.shelve(top, items), 16, ("edges",))
    elif part.kind == "water":
        depots = ship_depots(scene, (CANAL, RIVER) if part.level else (SEA,))
        bridges = water_bridges(scene, part.level or 0)
        end = scene.shelve(top, (*locks(scene), *depots, *bridges))
    else:
        electric = part.kind == "catenary"
        fixtures = wire_fixtures(scene) if electric else rail_bridges(scene, RAIL)
        if part.kind == "road":
            fixtures = itertools.chain(
                road_fixtures(scene), road_passages(scene), tram_junctions(scene)
            )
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
            check_passage(scene, at)


def check_passage(scene: Scene, at: int) -> None:
    """`CmdBuildBridge` and `CmdBuildTunnel`: the ends are level and their slopes fit, and
    no land below a bridge is higher than its ends."""
    place = divmod(at, WIDTH)[::-1]
    m5 = scene.member("m5", at)
    direction = m5 & 3
    between = tiles_between(scene, at)
    dx, dy = STEPS[direction]
    slope, level = scene.top(at)
    if level != scene.top(at + (dy * WIDTH + dx) * (len(between) + 1))[1]:
        raise RuntimeError(f"a bridge or tunnel with uneven ends at {place}")
    if not m5 & 0x80:
        if slope != INCLINED[direction]:
            raise RuntimeError(f"a tunnel without a hill at {place}")
        return
    if not bridge_head_slope(direction, scene.slope(at)[0]):
        raise RuntimeError(f"a bridge on a wrong slope at {place}")
    for tile in between:
        land, z = scene.slope(tile)
        if z + (2 if land & STEEP else bool(land)) > level:
            raise RuntimeError(f"a bridge in the ground at {place}")


def tiles_between(scene: Scene, end: int) -> list[int]:
    """The tiles from one end of a bridge or a tunnel to the other. Ends of others may lie
    between them."""
    m5 = scene.member("m5", end)
    dx, dy = STEPS[m5 & 3]
    step, between = dy * WIDTH + dx, []
    while True:
        end += step
        same = scene.member("type", end) >> 4 == BRIDGE
        if same and (scene.member("m5", end) ^ m5) & 0x83 == 2:
            return between
        between.append(end)


class Sight(NamedTuple):
    """A scenario with a scene: its parts, the families of cases that it claims whole, and
    how the game draws it."""

    parts: tuple[Part, ...]
    claims: tuple[str, ...]
    settings: Mapping[str, Mapping[str, Any]] = {}
    # One for which every case that the scene claims occurs.
    seed: int = 1
    signals_left: bool = False
    newgrf: bool = False
    partial: bool = False  # `newgrf` without some groups of the roads.
    # The whole width of these rows belongs to the save's station.
    station_rows: range | None = None
    # A file of the scene's own: its name, ID and contents.
    file: tuple[str, bytes, bytes] | None = None
    desert: bool = False  # The tropical climate and `desert_newgrf`.


# Land, track of every type, catenary and water, in one scene.
MIXED = (
    Part(range(18, 33), "land"),
    Part(range(33, 56), "catenary", level=1),
    Part(range(56, 74), "catenary"),
    Part(range(74, 92), "rail", still=0.4),
    Part(range(92, 127), "water", level=1),
)
MIXED_CLAIMS = (
    *("river slope", "water building", "foundation", "signal", "reserved"),
    *("reserved depot", "rail depot", "bridge over rail", "wire place"),
    *("wires beside", "wires at station", "wires at crossing", "wires at head"),
    *("wires at depot", "wires at bridge", "wires on bridge", "last wire"),
    *("wires at joined heads", "bridge over station", "station flags"),
)


def stations_of_file(scene: Scene, part: Part) -> int:
    from . import drawn_stations  # It has this module's scenes as its base.

    drawn_stations.place(scene, part.rows)
    return part.rows.stop


def industries_of_file(scene: Scene, part: Part) -> int:
    from . import drawn_industries

    drawn_industries.place(scene, part.rows)
    return part.rows.stop


MIXED_WITH_BUILDINGS = (
    Part(range(18, 21), "land"),
    Part(range(21, 29), "industries", level=1, place=industries_of_file),
    Part(range(29, 33), "stations", level=1, place=stations_of_file),
    *MIXED[1:],
)
TO_STRUCTURES, TO_CATENARY = 6, 7


def debug_view(invisible: bool) -> dict[str, dict[str, Any]]:
    """Every kind of object transparent or invisible, reserved track shown, and no details. The
    structures are the other of the two, so that an object drawn as something else shows."""
    every, structures = 0xFF, 1 << TO_STRUCTURES  # `every` is the setting's maximum.
    misc = {
        "transparency_options": 0x1FF,
        "display_opt": "SHOW_TOWN_NAMES|SHOW_STATION_NAMES|SHOW_SIGNS|WAYPOINTS",
        "invisibility_options": every & ~structures if invisible else structures,
    }
    return {"misc": misc, "gui": {"show_track_reservation": "true"}}


ROAD_PARTS = (
    Part(range(18, 78), "road", level=1),
    Part(range(78, 88), "road", still=0.7),
    Part(range(88, 127), "road"),
)
ROAD_CLAIMS = (
    *("roadside", "road works", "road details", "no road details", "one way"),
    *("tram wires", "tram owner", "road depot", "crossing ground", "crossing roads"),
    *("bridge over road", "bridge pillars at road", "road tunnel"),
    *("road waypoint", "road waypoint ground"),
)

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
            *("canal", "edges", "river slope", "coast", "lock", "ship depot"),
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
            *(
                "tracks",
                "rail type",
                "foundation",
                "walls",
                "rail ground",
                "rail fence",
            ),
            *("half water", "signal", "rail depot", "depot slope", "bridge over rail"),
        ),
        seed=4,
    ),
    "draw-tiles-transparent": Sight(
        MIXED_WITH_BUILDINGS,
        (*MIXED_CLAIMS, "bridge over lock"),
        debug_view(invisible=False),
        signals_left=True,
        newgrf=True,
    ),
    "draw-tiles-invisible": Sight(
        MIXED_WITH_BUILDINGS,
        (*MIXED_CLAIMS, "bridge over lock"),
        debug_view(invisible=True),
        signals_left=True,
        newgrf=True,
    ),
    "draw-tiles-newgrf": Sight(
        (*MIXED[:-1], Part(MIXED[-1].rows, "edges", level=1)),
        (
            *MIXED_CLAIMS,
            "edges",
            "whole track",
            "reserved whole track",
            "rocks",
            "blocked at junction",
        ),
        {"gui": {"show_track_reservation": "true"}},
        newgrf=True,
    ),
    "draw-tiles-road": Sight(
        ROAD_PARTS,
        (
            *ROAD_CLAIMS,
            "road",
            "road and tram",
            "tram junction",
            "road depot slope",
            "crossing slope",
        ),
        seed=3,
    ),
    # Behind transparent wires, the posts of a crossing are transparent too.
    "draw-tiles-road-newgrf-partial": Sight(
        ROAD_PARTS,
        (*ROAD_CLAIMS, "crossings beside", "road wires", "road owner"),
        {
            "misc": {"transparency_options": 1 << TO_CATENARY},
            "gui": {"show_track_reservation": "true"},
        },
        newgrf=True,
        partial=True,
    ),
    "draw-tiles-road-desert": Sight(ROAD_PARTS, ROAD_CLAIMS, desert=True),
}


def census(
    scene: Scene,
    claims: Iterable[str],
    families: Mapping[str, set[Case]] = CASES,
    show: Callable[[Scene, int], Iterable[Case]] = cases,
) -> dict[str, tuple[int, int]]:
    """How many tiles show the claimed cases, by family, and how many cases it has."""
    shown = Counter(
        case for y in ROWS for x in COLUMNS for case in show(scene, y * WIDTH + x)
    )
    counts = {}
    for family in claims:
        wanted = families[family]
        missing = wanted - shown.keys()
        if missing:
            raise RuntimeError(
                f"{len(missing)} of {len(wanted)} cases of {family!r} are"
                f" missing: {sorted(missing, key=repr)[:5]}"
            )
        counts[family] = (sum(shown[c] for c in wanted), len(wanted))
    return counts


GRFID, FILENAME = b"DT47", "drawn-tiles.grf"
DESERT_GRFID, DESERT_FILENAME = b"DR47", "drawn-desert.grf"
ARCTIC, TROPIC = 1, 2


# The wires of tunnels and of bridges stand behind the 19 of a road (ROTSG_CATENARY_*).
ROAD_GROUPS = {**newgrf_drawing.ROAD_GROUPS, 4: 29, 5: 29}
# Without a front or a back of the wires and without a depot, whose default graphics then stand
# on the type's own overlay. The road has no ground of its own for tunnels either, and none for
# bridges: the offset is then added to nothing and draws one of the first sprites.
PARTIAL_ROADS = {g: n for g, n in ROAD_GROUPS.items() if g not in (3, 5, 6, 8)}
PARTIAL_TRAMS = {g: n for g, n in ROAD_GROUPS.items() if g not in (4, 8)}


def newgrf(partial: bool = False) -> bytes:
    """The track types and canal features of `newgrf_drawing`, whose sprites tell each lookup
    apart. Rocks take the second set of the original's, and maglev is a type whose flat track
    is one sprite for each combination (`NoSpriteCombine`)."""
    file = newgrf_drawing.File([info(GRFID), param(0x9E, 1 << 6)])
    if partial:
        newgrf_drawing.track_types(file, PARTIAL_ROADS, PARTIAL_TRAMS)
    else:
        newgrf_drawing.track_types(file, ROAD_GROUPS, ROAD_GROUPS)
    newgrf_drawing.canals(file)
    groups = {1: 16, 2: 16, 8: 8, 12: 63}
    newgrf_drawing.track_type(file, newgrf_drawing.RAILTYPES, 3, b"MGLV", groups)
    file.add(grf_property(newgrf_drawing.RAILTYPES, 3, 0x10, bytes((1 << 3,))))
    newgrf_drawing.station(file)
    for number, flag, unset in (
        (0x11, PYLONS, 0),
        (0x14, WIRES, 1),
        (0x15, BLOCKED, 0),
    ):
        pairs = (bool(flags & flag) != unset for flags in STATION_FLAGS)
        layouts = sum(on * 3 << 2 * pair for pair, on in enumerate(pairs))
        file.add(grf_property(newgrf_drawing.STATIONS, 0, number, bytes((layouts,))))
    return grf(file.actions, 2)


def desert_newgrf() -> bytes:
    """Roads in the desert with pavement (`DesertPavedRoads`), and depots for trams with track
    alone (`TRAMWAY_REPLACE_DEPOT_WITH_TRACK`): six sprites behind the 49th of Action 5's
    type 0x0B."""
    file = newgrf_drawing.File([info(DESERT_GRFID), param(0x9E, 1 << 1)])
    file.add(bytes((5, 0x80 | 0x0B, 6, 49)))
    file.add(*(Real(1 + n * 7, 20 + n, 12, -10, -6) for n in range(6)))
    return grf(file.actions, 2)


def scene_files(sight: Sight) -> list[tuple[str, bytes, bytes]]:
    """The scene's own NewGRF, and those of the buildings beside it."""
    files = [file] if (file := scene_file(sight)) else []
    if any(part.place for part in sight.parts):
        from . import drawn_industries, drawn_stations

        name, grfid = drawn_industries.FILENAME, drawn_industries.GRFID
        files.append((name, grfid, drawn_industries.newgrf()))

        name, grfid = drawn_stations.FILENAME, drawn_stations.GRFID
        files.append((name, grfid, drawn_stations.newgrf(with_tracks=False)))
    return files


def scene_file(sight: Sight) -> tuple[str, bytes, bytes] | None:
    """The name, ID and contents of a scene's NewGRF."""
    if sight.file:
        return sight.file
    if sight.newgrf:
        return FILENAME, GRFID, newgrf(sight.partial)
    if sight.desert:
        return DESERT_FILENAME, DESERT_GRFID, desert_newgrf()
    return None


def meets_junction(scene: Scene, tile: int) -> bool:
    """Whether electric track of more than one kind runs into the station tile's own track."""
    axis = scene.member("m5", tile) & 1
    for direction in (axis, axis + 2):
        dx, dy = STEPS[direction]
        beside = tile - dy * WIDTH - dx
        tracks = scene.member("m5", beside) & 63
        if neighbour(scene, beside) == "track" and tracks & (tracks - 1):
            if tracks & EDGE_TRACKS[direction]:
                return neighbour(scene, tile) == "station"
    return False


def own_stations(scene: Scene) -> None:
    """Give two of three station tiles the type in `newgrf`, on the axis they have, and each
    that meets a junction one of its blocked layouts."""
    tiles = [
        y * WIDTH + x
        for y, x in itertools.product(STATION_ROWS, STATION_COLUMNS)
        if x in COLUMNS and scene.member("type", y * WIDTH + x) >> 4 == STATION
    ]
    pairs = [itertools.cycle(range(4)) for _ in range(2)]
    blocked = [itertools.cycle(range(2)) for _ in range(2)]
    for count, tile in enumerate(tiles):
        axis = scene.member("m5", tile) & 1
        at_junction = meets_junction(scene, tile)
        if at_junction or count % 3:
            pair = next((blocked if at_junction else pairs)[axis])
            scene.members["m3"][tile] = STATION_FLAGS[pair]
            scene.members["m4"][tile] = 1  # The type's place in the station's list.
            scene.members["m5"][tile] = pair * 2 + axis


def with_station_type(data: bytes) -> bytes:
    """List the type in `newgrf` at the station, behind the empty first place."""
    chunk = savegame.parse_save(data)["STNN"]
    header, body = chunk["header"], dict(chunk["elements"])[STATION_ID]
    assert header is not None
    keys = [field["key"] for field in header[-3:]]
    if keys != ["speclist", "roadstopspeclist", "roadstoptiledata"] or body[
        -3:
    ] != bytes(3):
        raise RuntimeError("the save's station has types or road stops")
    types = struct.pack(">IHIH", 0, 0, int.from_bytes(GRFID, "little"), 0)
    body = body[:-3] + savegame.gamma(2) + types + bytes(2)
    return savegame.set_elements(data, "STNN", header, {STATION_ID: body})


def with_waypoints(data: bytes, waypoints: Sequence[tuple[int, int, int]]) -> bytes:
    """Add the rows of road waypoints of company 0 near the first town to the station pool."""
    chunk = savegame.parse_save(data)["STNN"]
    header, elements = chunk["header"], dict(chunk["elements"])
    assert header is not None
    if max(elements) + 1 != FIRST_WAYPOINT:
        raise RuntimeError("the save's stations end elsewhere")
    facilities = 1 << 7 | 1 << 2 | 1 << 1  # Waypoint, bus stop and truck stop.
    rows: dict[int, bytes] = {}
    for number, (north, width, height) in enumerate(waypoints):
        base = struct.pack(
            ">IIHBBBBiHB", north, 1, WAYPOINT_NAME, 0, 0, COMPANY, facilities, 0, 0, 0
        )
        rails = struct.pack(">IBB", 0xFFFFFFFF, 0, 0)
        roads = struct.pack(">HIBB", WPF_ROAD, north, width, height)
        # No station, one waypoint and its one base, and no types or road stops.
        start = bytes((facilities, 0, 1, 1))
        row = start + base + struct.pack(">H", number) + rails + roads + bytes(3)
        savegame.field_spans(
            row, header
        )  # Fails if the row does not have the save's fields.
        rows[FIRST_WAYPOINT + number] = row
    return savegame.set_elements(data, "STNN", header, rows)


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
        elif (kind, m5 >> 6) not in ((RAILWAY, 3), (ROAD, 2)):
            continue
        index = first + len(added)
        scene.members["m2"][tile] = index
        added[index] = struct.pack(">IIHBi", tile, 0, 100 + len(added), 0, 0)
    return added


def scene_save(
    source: Path,
    folder: Path,
    sight: Sight,
    count: Callable[[Scene, Iterable[str]], object] = census,
) -> Path:
    """The arctic climate, which has snow, or the tropical one, and a station that reaches the
    area."""
    x, y = STATION_TILE % WIDTH, STATION_TILE // WIDTH
    rows, columns = STATION_ROWS, STATION_COLUMNS
    area = "normal[0]/train_station."
    settings = {"game_creation.landscape": TROPIC if sight.desert else ARCTIC}
    if sight.signals_left:
        settings["construction.train_signal_side"] = 0
    if sight.station_rows:
        rows, columns = sight.station_rows, COLUMNS
        settings["station.station_spread"] = LARGEST_SPREAD
        if max(len(rows), columns[-1] + 1 - x) > LARGEST_SPREAD:
            raise RuntimeError("the station is larger than any can be")
    patched = folder / "patched.sav"
    core.patch(
        source,
        patched,
        {
            "PATS": {0: settings},
            "STNN": {
                STATION_ID: {
                    area + "tile": rows[0] * WIDTH + x,
                    area + "w": columns[-1] + 1 - x,
                    area + "h": len(rows),
                }
            },
        },
    )
    if y not in rows:
        raise RuntimeError("the save's station lies outside its new area")
    data = patched.read_bytes()
    chunks = savegame.parse_save(data)
    scene = build(chunks, sight.parts, sight.seed)
    if sight.newgrf:
        own_stations(scene)
    count(scene, sight.claims)
    depots = depot_elements(scene, 1 + max(i for i, _ in chunks["DEPT"]["elements"]))
    header = chunks["DEPT"]["header"]
    assert header is not None
    data = savegame.set_elements(data, "DEPT", header, depots)
    data = savegame.set_map_arrays(data, scene.arrays())
    if scene.waypoints:
        data = with_waypoints(data, scene.waypoints)
    for add in scene.additions:
        data = add(data)
    if files := scene_files(sight):
        rows_of_files = [
            savegame.NewGRFRow(filename, grfid, newgrf_drawing.md5sum(contents))
            for filename, grfid, contents in files
        ]
        data = savegame.set_newgrfs(data, rows_of_files)
    if sight.newgrf:
        data = with_station_type(data)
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
    return [
        *scene_scenarios(SCENES),
        *({**drawn, "name": name, "save": ""} for name in CLIMATES),
    ]


def scene_scenarios(scenes: Mapping[str, Sight]) -> list[Scenario]:
    drawn = drawing.scenarios(False)[0]
    made: list[Scenario] = []
    for name, sight in scenes.items():
        settings = {section: dict(s) for section, s in sight.settings.items()}
        settings.setdefault("misc", {}).update(drawn["settings"]["misc"])
        made.append({**drawn, "name": name, "save": str(SAVE), "settings": settings})
    return made


def generated_save(name: str, job: core.Job) -> Path:
    """A map that the original generates, paused. A new game cannot draw it: the picture is
    taken before the title screen gives way to it."""
    climate = CLIMATES[name]
    folder = job.out / name / "source"
    settings = {
        "game_creation": {"landscape": climate.landscape},
        "construction": {"freeform_edges": str(climate.free_edges).lower()},
    }
    generation = dict(kind="generate", seed=1, map_log2=7, land_generator=1, ticks=1)
    run = job.reference(
        {**generation, "settings": settings}, folder / "generation", desync=False
    )
    if run["exit"] != 0:
        raise RuntimeError(
            f"{name}: the original's generation ended with {run['exit']}"
        )
    target = folder / "paused.sav"
    core.patch(run["snapshots"][-1], target, {"DATE": {0: {"pause_mode": 1}}})
    check_climate(name, target)
    return target


def install(scenario: Scenario, run_dir: Path) -> None:
    if sight := SCENES.get(scenario["name"]):
        install_file(sight, run_dir)


def install_file(sight: Sight, run_dir: Path) -> None:
    for filename, _, contents in scene_files(sight):
        newgrf_drawing.install_file(run_dir, filename, contents)


def game_args(scenario: Scenario) -> list[str]:
    return [*drawing.arguments(BLITTER), "-d", "grf=1"]


def game_environment(scenario: Scenario) -> dict[str, str]:
    return drawing.game_environment(scenario)


def prepare(scenario: Scenario, job: core.Job, result: dict[str, Any]) -> Scenario:
    if scenario["name"] in CLIMATES:
        drawing.check_base_graphics(job)
        return dict(scenario, save=str(generated_save(scenario["name"], job)))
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
    # A game that repaired or advanced the map draws something else.
    before = core.read_save(Path(scenario["save"]))
    after = core.read_save(run["snapshots"][-1])
    for cid, _ in ARRAYS.values():
        if before[cid]["raw"] != after[cid]["raw"]:
            raise RuntimeError(f"{run['dir']}: the game changed {cid}")
    drawing.check_images(run, mode, role, result, BLITTER)
    if role == "candidate":
        # Two tiles of a map with free edges are not drawn, and one of any other.
        climate = CLIMATES.get(scenario["name"])
        tiles = WIDTH - (1 if climate and not climate.free_edges else 2)
        if result[f"{mode}_image"]["width"] != tiles * 64 + 1:
            raise RuntimeError(f"{run['dir']}: the image is not of the whole map")
