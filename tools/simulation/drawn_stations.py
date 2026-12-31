"""Scenes that show how stations are drawn: each tile of the original's tables, docks, foundations,
bridges above, and the stations, road stops, waypoints and airport tiles of NewGRFs (#1447).

A scene is made as those of `drawn_houses.py`, in the same area of the same save, whose games stay
paused. The stations and waypoints of its tiles are new rows of the save's pool (`Pool`), one for a
band of rows, so that none is wider than the original allows. `cases` names what each tile shows,
and a scene stops if a case that it claims is missing.

`draw-tiles-stations` has the original's stations. `draw-tiles-stations-newgrf` has those of the
first-party file `newgrf()`, below and above the snow line, on tracks and roads whose types overlay
the ground and on some that do not. `draw-tiles-stations-desert` has them in and beside the desert,
with transparent buildings and nothing else transparent, so that a sprite drawn as another kind of
object shows. `gui-station-pickers` (`gui.py`) draws the same file in the pickers.
"""

import functools
import itertools
import struct
from collections import Counter
from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence
from pathlib import Path
from typing import Any, NamedTuple

from . import core, drawing, drawn_tiles, newgrf_drawing, savegame
from .drawn_houses import (
    BOX_XY,
    BOX_Z,
    CHILD_X,
    CHILD_Y,
    CUSTOM_PALETTE,
    DODRAW,
    PALETTE,
    SPRITE,
    Image,
    by_callback,
    child,
    layout,
    with_registers,
)
from .drawn_tiles import COLUMNS, ROWS, SAVE, WIDTH, Case, Heads, Scenario, Scene
from .newgrf_drawing import (
    ADD,
    COAL_LORRY,
    CONSTANT,
    FAILED,
    FIRST_COLOUR,
    MUL,
    RESULT,
    ROADTYPES,
    ROADVEHICLES,
    SECOND_COLOUR,
    STATIONS,
    STORE,
    TRAMTYPES,
    File,
    adjusts,
    choice,
    hashed,
    result,
    texts,
)
from .newgrf_loading import (
    Real,
    Sprite,
    dword,
    grf,
    grf_property,
    info,
    sprite_binding,
    word,
)
from .newgrf_trams import INTRODUCTION
from .tile_rules import (
    CANAL,
    COMPANY,
    DRY,
    ELECTRIC,
    GRASS_LAND,
    INCLINED,
    MAGLEV,
    MONORAIL,
    NO_ROAD,
    NOBODY,
    PYLONS,
    RAIL,
    RIVER,
    ROAD_TYPE,
    SEA,
    SEA_OWNER,
    STATION,
    STEEP,
    STEPS,
    TRAM_TYPE,
    WIRES,
    Tile,
)

# StationType.
TYPES = range(9)
TRAIN, AIRPORT, TRUCK, BUS, OILRIG, DOCK, BUOY, RAIL_WAYPOINT, ROAD_WAYPOINT = TYPES
RAIL_KINDS = (TRAIN, RAIL_WAYPOINT)
ROAD_KINDS = (TRUCK, BUS, ROAD_WAYPOINT)
WAYPOINTS = (RAIL_WAYPOINT, ROAD_WAYPOINT, BUOY)
# StationFacility, by the type of a tile.
FACILITIES = {
    TRAIN: 1 << 0,
    AIRPORT: 1 << 3,
    TRUCK: 1 << 1,
    BUS: 1 << 2,
    OILRIG: 1 << 3 | 1 << 4,
    DOCK: 1 << 4,
    BUOY: 1 << 7 | 1 << 4,
    RAIL_WAYPOINT: 1 << 7 | 1 << 0,
    ROAD_WAYPOINT: 1 << 7 | 1 << 2 | 1 << 1,
}
# The tile layouts of each type but airports.
VIEWS = {
    TRAIN: range(8),
    TRUCK: range(6),
    BUS: range(6),
    OILRIG: range(1),
    DOCK: range(6),
    BUOY: range(1),
    RAIL_WAYPOINT: range(2),
    ROAD_WAYPOINT: range(4, 6),
}
DRIVE_THROUGH = range(4, 6)
TRACKS = (RAIL, ELECTRIC, MONORAIL, MAGLEV)
ROADS = ("road", "tram", "both")
NEW_AIRPORTTILE_OFFSET = 74
# The airport tiles with a picture for each frame, and their number of frames.
ANIMATED = {31: 12, 39: 4, 51: 12, 52: 12, 73: 4}
INTERCONTINENTAL, OILRIG_AIRPORT = 7, 9  # AirportTypes.
AIRPORT_WIDTH = 9  # Of an intercontinental one, which is deeper than `Pool.BAND`.
SLOPES = range(1, 15)  # Every slope but flat land and the steep ones.
DIRECTIONS = range(4)
NO_TILE = 0xFFFFFFFF


# The pool of stations and waypoints.


class Members(NamedTuple):
    """The tiles of a station by their type, and the types of a NewGRF that it lists."""

    tiles: dict[int, list[int]]
    rail_specs: list[int]
    stop_specs: list[int]
    # The random bits and the frame of each stop of a NewGRF.
    stop_data: dict[int, tuple[int, int]]


Area = tuple[int, int, int]


def area(tiles: Sequence[int]) -> Area:
    """The northern tile, the width and the height."""
    if not tiles:
        return NO_TILE, 0, 0
    columns = [tile % WIDTH for tile in tiles]
    rows = [tile // WIDTH for tile in tiles]
    north = min(rows) * WIDTH + min(columns)
    return north, max(columns) - min(columns) + 1, max(rows) - min(rows) + 1


class Pool:
    """New stations and waypoints, and the road stops of the stations."""

    TEMPLATE = 13  # A station of the save without cargo and vehicles.
    BAND = 8  # The rows of a station.

    def __init__(self, chunks: core.Chunks, scene: Scene) -> None:
        self.chunks, self.scene = chunks, scene
        self.first = max(i for i, _ in chunks["STNN"]["elements"]) + 1
        self.first_stop = max(i for i, _ in chunks["ROAD"]["elements"]) + 1
        self.of: dict[tuple[int, ...], int] = {}
        self.members: dict[int, Members] = {}

    def join(self, kind: int, tile: int) -> int:
        """The station of a new tile. A buoy is a waypoint of its own, and an airport is no wider
        than its type."""
        band = tile // WIDTH // self.BAND
        key = {
            BUOY: (BUOY, tile),
            OILRIG: (OILRIG, tile),
            RAIL_WAYPOINT: (RAIL_WAYPOINT, band),
            ROAD_WAYPOINT: (ROAD_WAYPOINT, band),
            AIRPORT: (AIRPORT, band, tile % WIDTH // AIRPORT_WIDTH),
        }.get(kind, (band,))
        index = self.of.setdefault(key, self.first + len(self.of))
        members = self.members.setdefault(index, Members({}, [], [], {}))
        members.tiles.setdefault(kind, []).append(tile)
        return index

    def spec(self, index: int, kind: int, local: int) -> int:
        """The place of a type in the station's list, whose first is empty."""
        members = self.members[index]
        listed = members.rail_specs if kind in RAIL_KINDS else members.stop_specs
        if local not in listed:
            listed.append(local)
        return listed.index(local) + 1

    def save(self, data: bytes) -> bytes:
        stops: dict[int, bytes] = {}
        rows = {i: self.row(i, members, stops) for i, members in self.members.items()}
        for cid, new in (("STNN", rows), ("ROAD", stops)):
            header = savegame.parse_save(data)[cid]["header"]
            assert header is not None
            for row in new.values():
                savegame.field_spans(row, header)  # Fails if a row has other fields.
            if new:
                data = savegame.set_elements(data, cid, header, new)
        return data

    def row(self, index: int, members: Members, stops: dict[int, bytes]) -> bytes:
        facilities = 0
        for kind in members.tiles:
            facilities |= FACILITIES[kind]
        lists = spec_list(members.rail_specs) + spec_list(members.stop_specs)
        lists += savegame.gamma(len(members.stop_data)) + b"".join(
            struct.pack(">IBB", tile, *values)
            for tile, values in sorted(members.stop_data.items())
        )
        if any(kind in WAYPOINTS for kind in members.tiles):
            return self.waypoint(index, members, facilities) + lists
        return self.station(members, facilities, stops) + lists

    def waypoint(self, index: int, members: Members, facilities: int) -> bytes:
        ((kind, tiles),) = members.tiles.items()
        owner = NOBODY if kind == BUOY else COMPANY
        name = drawn_tiles.WAYPOINT_NAME
        fields = (tiles[0], 1, name, 0, 0, owner, facilities, 0, index * 7919 % 65536)
        base = struct.pack(">IIHBBBBiHB", *fields, 0)
        rails = area(tiles if kind == RAIL_WAYPOINT else [])
        roads = area(tiles if kind == ROAD_WAYPOINT else [])
        flags = drawn_tiles.WPF_ROAD if kind == ROAD_WAYPOINT else 0
        number = struct.pack(">H", index)
        areas = struct.pack(">IBB", *rails) + struct.pack(">HIBB", flags, *roads)
        return bytes((facilities, 0, 1, 1)) + base + number + areas

    def station(
        self, members: Members, facilities: int, stops: dict[int, bytes]
    ) -> bytes:
        """The save's own station with other parts."""
        chunk = self.chunks["STNN"]
        header, body = chunk["header"], dict(chunk["elements"])[self.TEMPLATE]
        assert header is not None
        tiles = members.tiles
        rig = OILRIG in tiles
        harbour = tiles.get(DOCK, []) + tiles.get(OILRIG, [])
        ship, port = area(harbour), area(tiles.get(AIRPORT, []) + tiles.get(OILRIG, []))
        rails = area(tiles.get(TRAIN, []))
        values: dict[str, int] = {
            "facilities": facilities,
            "normal[0]/base[0]/xy": min(itertools.chain(*tiles.values())),
            "normal[0]/base[0]/owner": NOBODY if rig else COMPANY,
            "normal[0]/base[0]/facilities": facilities,
            "normal[0]/bus_stops": self.stops(tiles.get(BUS, []), stops),
            "normal[0]/truck_stops": self.stops(tiles.get(TRUCK, []), stops),
            "normal[0]/airport.type": OILRIG_AIRPORT if rig else INTERCONTINENTAL,
            "normal[0]/airport.rotation": 0,
        }
        for name, (north, width, height) in (
            ("train_station", rails),
            ("ship_station", ship),
            ("airport", port),
        ):
            for part, value in zip("twh", (north, width, height), strict=True):
                field = "tile" if part == "t" else part
                values[f"normal[0]/{name}.{field}"] = value
        made, spans = bytearray(body), savegame.field_spans(body, header)
        for path, value in values.items():
            begin, end, _ = spans[path]
            made[begin:end] = value.to_bytes(end - begin, "big")
        if made[-3:] != bytes(3):
            raise RuntimeError("the save's station has types or road stops")
        return bytes(made[:-3])

    def stops(self, tiles: Sequence[int], stops: dict[int, bytes]) -> int:
        """Add the stops, and return the reference to the first."""
        if not tiles:
            return 0
        first = self.first_stop + len(stops)
        for i, tile in enumerate(tiles):
            following = first + i + 2 if i + 1 < len(tiles) else 0
            # Both bays free. The northern one of joined drive-through stops has their entry.
            view = self.scene.member("m5", tile)
            north = tile - (WIDTH if view == DRIVE_THROUGH[1] else 1)
            joined = north in tiles and self.scene.member("m5", north) == view
            base = view in DRIVE_THROUGH and not joined
            stops[first + i] = struct.pack(">IBI", tile, base << 6 | 3, following)
        return first + 1


def spec_list(locals_: Sequence[int]) -> bytes:
    if not locals_:
        return savegame.gamma(0)
    grfid = int.from_bytes(GRFID, "little")
    listed = [struct.pack(">IH", 0, 0)]
    listed += [struct.pack(">IH", grfid, local) for local in locals_]
    return savegame.gamma(len(listed)) + b"".join(listed)


INDUSTRY, OIL_RIG, RIG_TILE = 8, 5, 24  # MP_INDUSTRY, IT_OIL_RIG and GFX_OILRIG_1.
RIG_INDUSTRY = 10  # Behind the save's.


def oil_rig(board: "Board", tile: int) -> None:
    """The station of an oil rig, and the tile of the industry without which loading takes the
    station away."""
    board.put(tile, Look(OILRIG, 0, water=SEA))
    below = dict(type=INDUSTRY, m1=1 << 7 | SEA << 5, m2=RIG_INDUSTRY, m5=RIG_TILE)
    board.scene.put(tile + WIDTH, below, fixed=True)


def with_oil_rig(data: bytes, pool: Pool) -> bytes:
    """An industry of one tile, whose station is the oil rig's. Its other fields are those of
    the save's first."""
    rigs = [
        (i, m.tiles[OILRIG][0]) for i, m in pool.members.items() if OILRIG in m.tiles
    ]
    if not rigs:
        return data
    ((index, tile),) = rigs
    chunk = savegame.parse_save(data)["INDY"]
    header, elements = chunk["header"], dict(chunk["elements"])
    assert header is not None
    if len(elements) != RIG_INDUSTRY:
        raise RuntimeError("the save has another number of industries")
    made, spans = bytearray(elements[0]), savegame.field_spans(elements[0], header)
    for path, value in (
        ("location.tile", tile + WIDTH),
        ("location.w", 1),
        ("location.h", 1),
        ("neutral_station", index + 1),
        ("type", OIL_RIG),
    ):
        begin, end, _ = spans[path]
        made[begin:end] = value.to_bytes(end - begin, "big")
    return savegame.set_elements(data, "INDY", header, {RIG_INDUSTRY: made})


# Tiles.


class Look(NamedTuple):
    """What a station's tile shows."""

    kind: int
    gfx: int
    track: int = RAIL
    reserved: bool = False
    roads: str = "road"
    water: int = DRY
    frame: int = 0
    # The local ID of its type in the file.
    local: int | None = None
    # The land beside a road waypoint, a Roadside.
    side: int = 0


class Board:
    """The scene, its stations and the tiles that are still free."""

    def __init__(self, scene: Scene, pool: Pool) -> None:
        self.scene, self.pool = scene, pool
        self.looks: dict[int, Look] = {}

    def make(self, tile: int, look: Look) -> Tile:
        """`MakeStation` and what follows it for each type. Adds the tile to a station."""
        kind, gfx = look.kind, look.gfx
        index = self.pool.join(kind, tile)
        owner = COMPANY
        if kind == OILRIG:
            owner = NOBODY
        elif kind == BUOY and look.water in (SEA, RIVER):
            owner = SEA_OWNER
        made = dict(
            type=STATION,
            m1=owner | look.water << 5,
            m2=index,
            m5=gfx,
            m6=kind << 3 | look.reserved << 2,
        )
        random = self.scene.rng.randrange(16)
        spec = None
        if look.local is not None and kind != AIRPORT:
            spec = self.pool.spec(index, kind, look.local)
        if kind in RAIL_KINDS:
            made["m3"] = random << 4 | station_flags(gfx)
            made["m4"] = spec or 0
            made["m8"] = look.track
        elif kind in ROAD_KINDS:
            is_road, is_tram = look.roads != "tram", look.roads != "road"
            made["m3"] = COMPANY << 4 | look.side << 2
            made["m4"] = ROAD_TYPE if is_road else NO_ROAD
            made["m7"] = COMPANY
            made["m8"] = (TRAM_TYPE if is_tram else NO_ROAD) << 6 | (spec or 0)
            if spec:
                bits = self.scene.rng.randrange(256)
                self.pool.members[index].stop_data[tile] = bits, look.frame
        elif kind == AIRPORT:
            made["m3"] = random << 4
            made["m7"] = look.frame
        return made

    def put(self, tile: int, look: Look) -> None:
        self.looks[tile] = look
        self.scene.put(tile, self.make(tile, look), fixed=True)


def station_flags(gfx: int) -> int:
    """The flags that loading gives a rail tile whose type sets none."""
    return WIRES | (PYLONS if gfx < 4 else 0)


# Where the parts of a scene are. Tiles of every second column and row have no other tile in
# front of them.


def every_second(rows: range, columns: range = COLUMNS[1:-1]) -> Iterator[int]:
    return (y * WIDTH + x for y in rows[::2] for x in columns[::2])


def singles(board: Board, tiles: Iterator[int], looks: Iterable[Look]) -> None:
    for look in looks:
        if (tile := next(tiles, None)) is None:
            raise RuntimeError("no place for every station")
        board.put(tile, look)


def docks(board: Board, columns: range, rows: range, classes: Sequence[int]) -> None:
    """A dock to each side on each class of water, whose land rises behind it."""
    places = itertools.product(rows[1::4], columns[1::4])
    looks = itertools.product(classes, DIRECTIONS)
    level = board.scene.height[rows[1] * WIDTH + columns[1]]
    for (y, x), (water_class, direction) in zip(places, looks, strict=False):
        tile = y * WIDTH + x
        raised = INCLINED[direction ^ 2]
        for bit, corner in enumerate(
            (tile + 1, tile + WIDTH + 1, tile + WIDTH, tile)  # W, S, E and N.
        ):
            if raised >> bit & 1:
                board.scene.lift_corner(corner, level + 1)
        dx, dy = STEPS[direction]
        board.put(tile, Look(DOCK, direction))
        board.put(
            tile + dy * WIDTH + dx,
            Look(DOCK, 4 + direction % 2, water=water_class),
        )


RISE = 5  # The levels that a bridge needs above the largest station.


def bridges(board: Board, first: int, axis: int, looks: Sequence[Look]) -> None:
    """Parallel wooden bridges between two ridges, and stations on the plain below them."""
    scene, count = board.scene, 6
    step, across = (WIDTH, 1) if axis else (1, WIDTH)
    length = count + 2 * RISE
    lines = [first + 2 * i * across for i in range((len(looks) + count - 1) // count)]
    level = scene.slope(first)[1]
    for north, end in itertools.product(lines, (0, length + 1)):
        scene.lift(north + end * step, level + RISE)
    remaining = iter(looks)
    for north in lines:
        under: list[Tile | None] = []
        for i in range(1, length + 1):
            tile = north + i * step
            low = scene.slope(tile) == (0, level)
            look = next(remaining, None) if low else None
            under.append(board.make(tile, look) if look else GRASS_LAND)
        scene.bridge(north, axis, under, Heads())
    if next(remaining, None):
        raise RuntimeError("no place for every station below a bridge")


def on_slopes(board: Board, rows: range, looks: Sequence[Look]) -> None:
    """Each station on each slope, beside others whose foundations hide a part of theirs."""
    scene = board.scene
    counts: Counter[tuple[int, int]] = Counter()
    for y, x in itertools.product(rows, COLUMNS[1:-1]):
        tile = y * WIDTH + x
        slope, _ = scene.slope(tile)
        # Pairs of two and one of a kind of four, with grass between them.
        if not slope or slope & STEEP or x % 3 == 0 or y % 3 == 0:
            continue
        number = min(range(len(looks)), key=lambda n: counts[slope, n])
        counts[slope, number] += 1
        board.put(tile, looks[number])


# The original's stations.


def original_looks() -> Iterator[Look]:
    """Each row of `table/station_land.h` that is not water."""
    for track, reserved in itertools.product(TRACKS, (False, True)):
        for kind in RAIL_KINDS:
            for gfx in VIEWS[kind]:
                yield Look(kind, gfx, track=track, reserved=reserved)
    for gfx in range(NEW_AIRPORTTILE_OFFSET):
        for frame in range(ANIMATED.get(gfx, 1)):
            yield Look(AIRPORT, gfx, frame=frame)
    for kind, gfx in itertools.product(ROAD_KINDS, range(6)):
        if gfx in VIEWS[kind]:
            for roads in ROADS if gfx in DRIVE_THROUGH else ROADS[:1]:
                yield Look(kind, gfx, roads=roads, side=gfx % 3)
    for water_class in (CANAL, RIVER):
        yield Look(BUOY, 0, water=water_class)


SLOPED = (
    Look(TRAIN, 0),
    Look(TRAIN, 7, track=MONORAIL),
    Look(RAIL_WAYPOINT, 1),
    Look(AIRPORT, 24),
    Look(TRUCK, 1),
    Look(BUS, 4, roads="both"),
    Look(ROAD_WAYPOINT, 5),
)


def bridged_looks() -> list[Look]:
    """The large rail stations first, which stand below the middle of the bridges too."""
    looks = [
        Look(kind, gfx, water=CANAL if kind in (DOCK, BUOY) else DRY)
        for kind, views in VIEWS.items()
        for gfx in views
        if kind != OILRIG and (kind != DOCK or gfx in DRIVE_THROUGH)
    ]
    return sorted(looks, key=lambda look: look.kind != TRAIN or look.gfx < 4)


PLAIN_ROWS, HILLY_ROWS = range(18, 99), range(99, 127)
LOW_COLUMNS, LOW_ROWS = range(114, 126), range(86, 98)


def original(board: Board) -> None:
    singles(board, every_second(PLAIN_ROWS[:32]), original_looks())
    looks = bridged_looks()
    bridges(board, 56 * WIDTH + 100, 0, looks)
    bridges(board, 77 * WIDTH + 100, 1, looks)
    docks(board, LOW_COLUMNS, range(72, 84), (CANAL, RIVER))
    docks(board, LOW_COLUMNS, LOW_ROWS, (SEA,))
    corner = LOW_ROWS[-3] * WIDTH + LOW_COLUMNS[-3]
    board.put(corner, Look(BUOY, 0, water=SEA))
    oil_rig(board, corner - 3)
    on_slopes(board, HILLY_ROWS, SLOPED)


# The first-party file.

GRFID, FILENAME = b"DS47", "drawn-stations.grf"
AIRPORT_TILES, ROAD_STOPS = 17, 20  # GrfSpecFeature.
IS_RESULT = 0x8000
LAYOUT_CALLBACK, FOUNDATION_CALLBACK = 0x14, 0x150  # CallbackID.
VARIABLE_10 = 0x10
SPRITE_VAR10, PALETTE_VAR10 = 0x40, 0x80  # TileLayoutFlags.
# StationSpecFlag.
SEPARATE_GROUND, CUSTOM_FOUNDATIONS, EXTENDED_FOUNDATIONS = 1 << 0, 1 << 3, 1 << 4
# RoadStopDrawMode and RoadStopSpecFlag.
DRAW_ROAD, DRAW_OVERLAY, DRAW_WAYPOINT_GROUND = 1 << 0, 1 << 1, 1 << 2
NO_CATENARY, DRAW_MODE_REGISTER = 1 << 2, 1 << 8

# A station's layout counts its sprites from this one of the original, which the game takes off
# the first sprite of the set that a lookup gives.
BASE = 0x42D
# The places of the sprites of a set. The type of the track adds up to two to a ground, and the
# quirk of a custom palette to its sprite, so that the last ones show too.
GROUNDS, PAINTED_GROUNDS, WALLS, PAINTED = 0, 4, 6, 12
MAPS, SPARE, SET_SIZE = 16, 20, 24
CHOICES = range(5)

# What the ground of a station's layout may be so that an overlay replaces it, along X and Y: the
# track of rail, monorail and maglev, without snow and with it.
TRACK_GROUNDS = (1012, 1011, 1094, 1093, 1176, 1175, 1038, 1037, 1120, 1119, 1185, 1184)
ORIGINAL_WALLS = 1070  # SPR_RAIL_PLATFORM_X_REAR.
WATER_GROUND, APRON, PAVEMENT = 4061, 2634, 1332

STATION_VARIABLES = (
    (VARIABLE_10, 0, 0xFFFFFFFF),
    (0x18, 0, 0xFFFFFFFF),
    (0x5F, 8, 0xFFFFFF),
    *((variable, 0, 0xFFFFFFFF) for variable in (0x40, 0x41, 0x42)),
)
STOP_VARIABLES = (
    (0x5F, 8, 0xFFFFFF),
    *((variable, 0, 0xFFFFFFFF) for variable in (0x40, 0x41, 0x42, 0x43, 0x44, 0x49)),
)
AIRPORT_VARIABLES = (
    (0x5F, 8, 0xFFFFFF),
    *((variable, 0, 0xFFFFFFFF) for variable in (0x41, 0x43, 0x44)),
)


class Kind(NamedTuple):
    """A type of the file: its properties, its groups and which of them is its root."""

    properties: Mapping[int, bytes] = {}
    groups: tuple[bytes, ...] = ()
    root: int | None = 0
    # The layouts of a rail type that a scene shows.
    shown: range = range(4)


def block(n: int, size: tuple[int, int], at: tuple[int, int], painted: bool) -> Real:
    if painted:
        return Real(FIRST_COLOUR + n % 8, *size, *at, other=SECOND_COLOUR + n % 8)
    return Real(1 + n * 7 % 0xC5, *size, *at)


class Sprites:
    """Blocks, no two of which look the same nearby."""

    def __init__(self) -> None:
        self.drawn = itertools.count()

    def ground(self, painted: bool = False) -> Real:
        n = next(self.drawn)
        return block(n, (34 + n % 9 * 2, 11 + n % 5), (-17 - n % 9, 8), painted)

    def walls(self, painted: bool = False) -> Real:
        n = next(self.drawn)
        return block(n, (9 + n % 11, 13 + n % 7), (-6, -14 - n % 7), painted)

    def foundation(self) -> Real:
        n = next(self.drawn)
        return block(n, (20 + n % 7, 6 + n % 5), (-24 + n % 13 * 2, -2 + n % 11), False)

    def colour_map(self) -> bytes:
        """Turns each colour but the transparent one into another."""
        shift = 23 * (next(self.drawn) % 8 + 1)
        return bytes((0, 0)) + bytes((c + shift) % 0xC5 + 1 for c in range(255))


def add_set(file: File, feature: int, number: int, sprites: Sequence[Sprite]) -> None:
    """A set of the extended Action 1, which gives each a size of its own."""
    file.add(bytes((1, feature, 0, number, 1, len(sprites))), *sprites)


def at_set(
    place: int,
    *,
    at: tuple[int, int, int] = (0, 0, 0),
    flags: int = 0,
    registers: tuple[int, ...] = (),
) -> Image:
    """A sprite of the set that a station's lookup gives."""
    return Image(BASE + place, at=at, flags=flags, registers=registers)


def painted(
    place: int,
    *,
    at: tuple[int, int, int] = (0, 0, 0),
    palette: int = 0,
    flags: int = 0,
    registers: tuple[int, ...] = (),
) -> Image:
    """One in the colours of the company or of a palette."""
    image = at_set(place, at=at, flags=flags, registers=registers)
    return image._replace(palette=palette, coloured=True)


def station_layout(ground: Image, *images: Image) -> bytes:
    """A layout of property 0x1A, with flags only if a sprite has some."""
    flags = any(image.flags for image in (ground, *images))
    made = bytes((len(images) | flags << 6,)) + ground.head(flags)
    made += bytes(ground.registers)
    for image in images:
        made += image.head(flags) + image.box() + bytes(image.registers)
    return made


def layouts(*made: bytes) -> bytes:
    return bytes((len(made),)) + b"".join(made)


# The groups of rail types that each kind may use as its root.
PICTURE = 5
WITH_FOUNDATION, WITH_OFFSET, WITHOUT_FOUNDATION = 14, 16, 17
OWN = 30  # The first group of a kind's own.
FIRST = 0x10  # The first register that a layout reads.


def picture_groups(file: File) -> None:
    """The pictures of rail types by every variable, and their foundations, which variable 10
    asks for by 2."""
    sprites = Sprites()
    for number in CHOICES:
        made: list[Sprite] = [sprites.ground() for _ in range(4)]
        made += [sprites.ground(painted=True) for _ in range(2)]
        made += [sprites.walls() for _ in range(6)]
        made += [sprites.walls(painted=True) for _ in range(4)]
        made += [sprites.colour_map() for _ in range(4)]
        made += [sprites.walls() for _ in range(4)]
        if len(made) != SET_SIZE:
            raise RuntimeError("a set has another number of sprites")
        add_set(file, STATIONS, number, made)
    for number in CHOICES:
        add_set(file, STATIONS, 5 + number, [sprites.foundation() for _ in range(13)])
    file.add(*(result(STATIONS, i, i) for i in CHOICES))
    file.add(hashed(STATIONS, PICTURE, STATION_VARIABLES, CHOICES))
    file.add(*(result(STATIONS, 6 + i, 5 + i) for i in CHOICES))
    foundation, offset = 11, 15
    file.add(hashed(STATIONS, foundation, STATION_VARIABLES, range(6, 11)))
    file.add(with_registers(offset, {0x100: 3}, foundation, feature=STATIONS))
    asked = adjusts((ADD, VARIABLE_10, 0, 0xFF))
    for root, answer in (
        (WITH_FOUNDATION, foundation),
        (WITH_OFFSET, offset),
        (WITHOUT_FOUNDATION, FAILED),
    ):
        file.add(choice(STATIONS, root, asked, {2: answer}, PICTURE))


def answered(answer: int | None, count: int = 4) -> Kind:
    """Layouts, and the answer to the callback that chooses one."""
    group = FAILED if answer is None else IS_RESULT | answer
    return Kind(
        {0x0B: bytes((1 << 1,)), 0x1A: layouts(*plain_layouts(count))},
        (by_callback(OWN, {LAYOUT_CALLBACK: group}, PICTURE, feature=STATIONS),),
        OWN,
    )


def plain_layouts(count: int = 8) -> list[bytes]:
    """Layouts without registers."""
    painted_ground = painted(
        PAINTED_GROUNDS,
    )
    grounds = (
        at_set(GROUNDS),
        painted_ground,
        # The palette of a ground is moved as its sprite is.
        painted_ground._replace(palette=BASE + MAPS, flags=0),
        at_set(GROUNDS + 1),
    )
    return [
        station_layout(
            grounds[i % 4],
            at_set(WALLS + i % 6),
            painted(PAINTED + i % 4, at=(8, 8, 0)),
            child(BASE + WALLS + (i + 1) % 6, 14, 3),
            child(BASE + WALLS + (i + 2) % 6, 200, 6),
        )
        for i in range(count)
    ]


def varying(count: int, group: int = PICTURE) -> bytes:
    """Registers that hold something else for each value of variable 10."""
    terms: list[tuple[int, int, int, int]] = []
    for i in range(count):
        terms += [
            (RESULT if terms else ADD, VARIABLE_10, 0, 0xFF),
            (MUL, CONSTANT, 0, 3 + i),
            (ADD, CONSTANT, 0, 1 + i),
            (STORE, CONSTANT, 0, FIRST + i),
        ]
    return choice(STATIONS, OWN, adjusts(*terms), {0: group}, group)


def registered(
    values: Mapping[int, int], pair: tuple[bytes, bytes], flags: int = 0
) -> Kind:
    """Two layouts that read registers."""
    return Kind(
        {0x13: bytes((flags,)), 0x1A: layouts(*pair)},
        (with_registers(OWN, values, PICTURE, feature=STATIONS),),
        OWN,
        range(2),
    )


def by_variable_10(flags: int) -> Kind:
    """Sprites and palettes of several lookups, two in one layout, whose registers differ."""
    r = FIRST
    custom = CUSTOM_PALETTE | PALETTE_VAR10
    pair = (
        station_layout(
            at_set(GROUNDS, flags=SPRITE, registers=(r,)),
            at_set(WALLS, flags=SPRITE_VAR10, registers=(3,)),
            painted(
                PAINTED,
                palette=BASE + MAPS,
                at=(8, 8, 0),
                flags=custom | SPRITE_VAR10,
                registers=(3, 5),
            ),
            child(BASE + WALLS, 14, 3)._replace(
                flags=SPRITE | CHILD_X | CHILD_Y | SPRITE_VAR10,
                registers=(r + 1, r, r + 1, 4),
            ),
        ),
        station_layout(
            painted(
                PAINTED_GROUNDS,
                palette=BASE + MAPS,
                flags=custom | SPRITE_VAR10,
                registers=(6, 7),
            ),
            painted(
                PAINTED,
                palette=BASE + MAPS,
                flags=PALETTE | custom,
                registers=(r + 1, 1),
            ),
            at_set(
                WALLS,
                at=(6, 2, 4),
                flags=BOX_XY | BOX_Z | SPRITE_VAR10,
                registers=(r, r + 1, r, 2),
            ),
        ),
    )
    return Kind(
        {0x13: bytes((flags,)), 0x1A: layouts(*pair)}, (varying(2),), OWN, range(2)
    )


def tracks_as_ground(sprites: Sequence[int]) -> Kind:
    made = (
        station_layout(Image(sprite, custom=False), at_set(WALLS + i % 6))
        for i, sprite in enumerate(sprites)
    )
    return Kind({0x1A: layouts(*made)}, root=PICTURE, shown=range(len(sprites)))


def rail_kinds() -> dict[str, Kind]:
    r = FIRST
    plain = layouts(*plain_layouts())
    original_track = functools.partial(Image, custom=False)
    foundations = {
        "simple": (CUSTOM_FOUNDATIONS, WITH_FOUNDATION),
        "extended": (CUSTOM_FOUNDATIONS | EXTENDED_FOUNDATIONS, WITH_FOUNDATION),
        "simple with offset": (CUSTOM_FOUNDATIONS, WITH_OFFSET),
        "extended with offset": (
            CUSTOM_FOUNDATIONS | EXTENDED_FOUNDATIONS,
            WITH_OFFSET,
        ),
        "no sprites": (CUSTOM_FOUNDATIONS, WITHOUT_FOUNDATION),
        "not asked": (0, WITH_FOUNDATION),
    }
    return {
        "no layouts": Kind(root=PICTURE, shown=range(8)),
        # Four zero bytes take the original's.
        "original layouts": Kind({0x09: b"\x08" + bytes(32)}, root=PICTURE),
        "layouts": Kind({0x1A: plain}, root=PICTURE, shown=range(8)),
        "separate ground": Kind(
            {0x13: bytes((SEPARATE_GROUND,)), 0x1A: plain}, root=PICTURE
        ),
        "own palette": Kind(
            {
                0x1A: layouts(
                    *(
                        station_layout(
                            painted(
                                PAINTED_GROUNDS,
                                palette=BASE + MAPS + i,
                                flags=CUSTOM_PALETTE,
                            ),
                            painted(
                                PAINTED + i,
                                palette=BASE + MAPS + i,
                                flags=CUSTOM_PALETTE,
                            ),
                        )
                        for i in range(2)
                    )
                )
            },
            root=PICTURE,
            shown=range(2),
        ),
        # The pickers show the third layout and the fourth.
        "track as ground": tracks_as_ground(TRACK_GROUNDS),
        "snowy track as ground": tracks_as_ground(TRACK_GROUNDS[6:8] * 2),
        "callback failed": answered(None),
        "callback": answered(3),
        "callback beyond the end": answered(40),
        # Layouts with registers.
        "registers": registered(
            {r: 2, r + 1: 0},
            (
                station_layout(
                    at_set(GROUNDS, flags=SPRITE, registers=(r,)),
                    at_set(WALLS),
                    child(BASE + WALLS + 1, 12, 4)._replace(
                        flags=DODRAW, registers=(r + 1,)
                    ),
                ),
                station_layout(
                    painted(
                        PAINTED_GROUNDS,
                    ),
                    at_set(WALLS + 2, flags=DODRAW, registers=(r + 1,)),
                    painted(PAINTED, flags=SPRITE, registers=(r,)),
                ),
            ),
        ),
        # Sprites of the original take the offset of the type of the track.
        "registers of original sprites": registered(
            {r: 1},
            (
                station_layout(
                    original_track(TRACK_GROUNDS[0]),
                    original_track(ORIGINAL_WALLS, coloured=True),
                    at_set(WALLS, at=(8, 8, 0), flags=SPRITE, registers=(r,)),
                ),
                station_layout(
                    original_track(TRACK_GROUNDS[1]),
                    # An offset of its own takes the place of the type's.
                    original_track(ORIGINAL_WALLS, flags=SPRITE, registers=(r,)),
                    at_set(WALLS, at=(8, 8, 0)),
                ),
            ),
        ),
        "ground not drawn": registered(
            {r: 0},
            (
                station_layout(
                    at_set(GROUNDS, flags=DODRAW, registers=(r,)), at_set(WALLS)
                ),
                station_layout(
                    original_track(TRACK_GROUNDS[1], flags=DODRAW, registers=(r,)),
                    at_set(WALLS + 1),
                ),
            ),
        ),
        "variable 10": by_variable_10(0),
        "variable 10 and separate ground": by_variable_10(SEPARATE_GROUND),
        **{
            f"foundation: {name}": Kind(
                {0x13: bytes((flags,)), 0x1A: plain}, root=root, shown=range(2)
            )
            for name, (flags, root) in foundations.items()
        },
        # The foundations are asked about the layout as a byte, 4 or 5.
        "foundation: layout beyond a byte": Kind(
            {
                0x0B: bytes((1 << 1,)),
                0x13: bytes((CUSTOM_FOUNDATIONS,)),
                0x1A: plain,
            },
            (
                by_callback(
                    OWN,
                    {LAYOUT_CALLBACK: IS_RESULT | 0x104},
                    WITH_FOUNDATION,
                    feature=STATIONS,
                ),
            ),
            OWN,
            range(2),
        ),
        # Two layouts have a height and pillars of their own, and the others none.
        "pillars": Kind(
            {
                0x1A: plain,
                0x20: bytes((2, 1, 1)),
                0x21: bytes((2, 0x0F, 0xF0)),
            },
            root=PICTURE,
        ),
        "waypoint": Kind({0x1A: plain}, root=PICTURE),
        # The map shows the original's waypoint, and the picker the original's station.
        "waypoint without layouts": Kind(root=PICTURE, shown=range(2)),
        "waypoint with registers": by_variable_10(SEPARATE_GROUND),
    }


# The sets of road stops and airport tiles, whose layouts name them.
TILE_GROUND, TILE_WALLS, TILE_PAINTED_GROUND, TILE_PAINTED = 0, 5, 10, 11


def tile_sets(file: File, feature: int) -> None:
    sprites = Sprites()
    for number in CHOICES:
        add_set(
            file, feature, TILE_GROUND + number, [sprites.ground() for _ in range(4)]
        )
    for number in CHOICES:
        add_set(file, feature, TILE_WALLS + number, [sprites.walls() for _ in range(4)])
    grounds = [sprites.ground(painted=True) for _ in range(4)]
    add_set(file, feature, TILE_PAINTED_GROUND, grounds)
    walls = [sprites.walls(painted=True) for _ in range(4)]
    add_set(file, feature, TILE_PAINTED, walls)


def tile_layout(
    feature: int, setid: int = 0, ground: Image | None = None, number: int = 0
) -> bytes:
    """A layout with a child whose offset is another one as a signed byte."""
    return layout(
        setid,
        ground or Image(TILE_GROUND + number),
        Image(TILE_WALLS + number),
        Image(TILE_PAINTED, coloured=True, at=(8, 8, 0)),
        child(TILE_WALLS + (number + 1) % 5, 14, 3),
        child(TILE_WALLS + (number + 2) % 5, 200, 150),
        feature=feature,
    )


def tile_choice(feature: int, variables: Sequence[tuple[int, int, int]]) -> Kind:
    pictures = tuple(tile_layout(feature, i, number=i) for i in CHOICES)
    chosen = hashed(feature, len(CHOICES), variables, CHOICES)
    return Kind(groups=(*pictures, chosen), root=len(CHOICES))


def tile_registers(feature: int) -> tuple[bytes, ...]:
    r = FIRST
    return (
        layout(
            0,
            Image(TILE_PAINTED_GROUND, coloured=True, flags=SPRITE, registers=(r,)),
            Image(TILE_WALLS, flags=BOX_XY, registers=(r + 1, r)),
            child(TILE_WALLS + 1, 12, 4)._replace(flags=DODRAW, registers=(r + 2,)),
            Image(TILE_PAINTED, coloured=True, flags=SPRITE, registers=(r + 1,)),
            feature=feature,
        ),
        with_registers(1, {r: 2, r + 1: 3, r + 2: 0}, 0, feature=feature),
    )


PAINTED_FLOOR = Image(TILE_PAINTED_GROUND, coloured=True)


def stop_kinds() -> dict[str, Kind]:
    picture = tile_layout(ROAD_STOPS, ground=PAINTED_FLOOR)
    both = DRAW_ROAD | DRAW_OVERLAY

    def mode(value: int) -> Kind:
        return Kind({0x0C: bytes((value,))}, (picture,))

    return {
        "choice": tile_choice(ROAD_STOPS, STOP_VARIABLES),
        "draws all": mode(both | DRAW_WAYPOINT_GROUND),
        "draws road": mode(DRAW_ROAD),
        "draws overlay": mode(DRAW_OVERLAY),
        "draws waypoint ground": mode(DRAW_WAYPOINT_GROUND),
        "draws neither": mode(0),
        "no wires": Kind({0x12: struct.pack("<I", NO_CATENARY)}, (picture,)),
        "no layout": Kind(
            groups=(picture, by_callback(1, {0: FAILED}, 0, feature=ROAD_STOPS)),
            root=1,
        ),
        # The flag is beyond those that the original keeps, so the register changes nothing.
        "mode in a register": Kind(
            {
                0x0C: bytes((DRAW_ROAD,)),
                0x12: struct.pack("<I", DRAW_MODE_REGISTER),
            },
            (
                picture,
                with_registers(
                    1,
                    {0x100: DRAW_OVERLAY | DRAW_WAYPOINT_GROUND},
                    0,
                    feature=ROAD_STOPS,
                ),
            ),
            1,
        ),
        "registers": Kind(
            {0x0C: bytes((both | DRAW_WAYPOINT_GROUND,))},
            tile_registers(ROAD_STOPS),
            1,
        ),
        "no ground": Kind(
            {0x0C: bytes((both | DRAW_WAYPOINT_GROUND,))},
            (tile_layout(ROAD_STOPS, ground=Image(0, custom=False)),),
        ),
        "original ground": Kind(
            groups=(tile_layout(ROAD_STOPS, ground=Image(PAVEMENT, custom=False)),)
        ),
        "pillars": Kind(
            {0x13: bytes((6, *(6 * (1,)))), 0x14: bytes((6, 1, 2, 4, 8, 0x0F, 0xF0))},
            (picture,),
        ),
        # Without a type in their class the toolbar opens no picker for road waypoints.
        "waypoint": tile_choice(ROAD_STOPS, STOP_VARIABLES)._replace(
            properties={0x0C: bytes((DRAW_WAYPOINT_GROUND,))}
        ),
        "waypoint on the road alone": mode(both),
        "waypoint with ground": mode(both | DRAW_WAYPOINT_GROUND),
        "waypoint without a ground sprite": Kind(
            {0x0C: bytes((DRAW_WAYPOINT_GROUND,))},
            (tile_layout(ROAD_STOPS, ground=Image(0, custom=False)),),
        ),
    }


def founded(answer: int | None) -> Kind:
    group = FAILED if answer is None else IS_RESULT | answer
    return Kind(
        {0x0E: bytes((1 << 5,))},
        (
            tile_layout(AIRPORT_TILES),
            by_callback(1, {FOUNDATION_CALLBACK: group}, 0, feature=AIRPORT_TILES),
        ),
        1,
    )


ANIMATED_SUBSTITUTE, PLAIN_SUBSTITUTE = 31, 24
FRAMES = 12


def airport_kinds() -> dict[str, Kind]:
    make = functools.partial(tile_layout, AIRPORT_TILES)
    original_ground = functools.partial(Image, custom=False)
    return {
        "choice": tile_choice(AIRPORT_TILES, AIRPORT_VARIABLES),
        # The substitute's picture, by the tile's own frame.
        "no groups": Kind({0x08: bytes((ANIMATED_SUBSTITUTE,))}, root=None),
        "no layout": Kind(
            groups=(make(), by_callback(1, {0: FAILED}, 0, feature=AIRPORT_TILES)),
            root=1,
        ),
        "registers": Kind(groups=tile_registers(AIRPORT_TILES), root=1),
        "coloured ground": Kind(groups=(make(ground=PAINTED_FLOOR),)),
        "no ground": Kind(groups=(make(ground=original_ground(0)),)),
        "original ground": Kind(groups=(make(ground=original_ground(APRON)),)),
        "water ground": Kind(groups=(make(ground=original_ground(WATER_GROUND)),)),
        "foundation failed": founded(None),
        "no foundation": founded(0),
        "foundation": founded(1),
    }


RAIL_TYPES, STOP_TYPES, TILE_TYPES = rail_kinds(), stop_kinds(), airport_kinds()
LOCALS = {
    kind: {name: i for i, name in enumerate(kinds)}
    for kind, kinds in ((TRAIN, RAIL_TYPES), (BUS, STOP_TYPES), (AIRPORT, TILE_TYPES))
}


def define(file: File, feature: int, local: int, kind: Kind) -> None:
    for prop, value in kind.properties.items():
        file.add(grf_property(feature, local, prop, value))
    file.add(*kind.groups)
    if kind.root is not None:
        file.add(sprite_binding(feature, [local], [], kind.root))


def plain_road_types(file: File) -> None:
    """A road and a tram type without sprites, so without overlays, which come with those of
    `track_types` and stand behind them in the menus."""
    for feature, own, label in (
        (ROADTYPES, b"ROAD", b"PLRD"),
        (TRAMTYPES, b"ELRL", b"PLTR"),
    ):
        file.add(
            grf_property(feature, 0, 0x08, own),
            grf_property(feature, 1, 0x08, label),
            grf_property(feature, 0, 0x19, b"\1" + label),  # Introduces.
            grf_property(feature, 1, 0x17, dword(INTRODUCTION)),
            *(grf_property(feature, i, 0x1A, bytes((i,))) for i in (0, 1)),
        )


def newgrf(with_tram: bool = False, with_tracks: bool = True) -> bytes:
    """Tracks, roads and canal features of `newgrf_drawing`, whose overlays replace the ground of
    a station, and the types of the three features. A tram makes the game offer tram tracks."""
    file = File([info(GRFID)])
    if with_tram:
        file.add(grf_property(ROADVEHICLES, COAL_LORRY, 0x1C, b"\1"))
        plain_road_types(file)
    if with_tracks:
        newgrf_drawing.track_types(file)
        newgrf_drawing.canals(file)
    file.add(texts(0xD000, b"Drawn stations", b"Drawn waypoints", b"Drawn type"))
    picture_groups(file)
    for local, (name, kind) in enumerate(RAIL_TYPES.items()):
        waypoint = is_waypoint(name)
        for prop, value in (
            (0x08, b"WAYP" if waypoint else b"DS47"),
            (0x1C, word(0xD002)),
        ):
            file.add(grf_property(STATIONS, local, prop, value))
        if not waypoint:
            file.add(grf_property(STATIONS, local, 0x1D, word(0xD000)))
        define(file, STATIONS, local, kind)
    tile_sets(file, ROAD_STOPS)
    for local, (name, kind) in enumerate(STOP_TYPES.items()):
        waypoint = is_waypoint(name)
        for prop, value in (
            (0x08, b"WAYP" if waypoint else b"DS47"),
            (0x0A, word(0xD002)),
            (0x0B, word(0xD001 if waypoint else 0xD000)),
        ):
            file.add(grf_property(ROAD_STOPS, local, prop, value))
        define(file, ROAD_STOPS, local, kind)
    tile_sets(file, AIRPORT_TILES)
    for local, kind in enumerate(TILE_TYPES.values()):
        substitute = kind.properties.get(0x08, bytes((PLAIN_SUBSTITUTE,)))
        properties = {0x08: substitute, **kind.properties}
        define(file, AIRPORT_TILES, local, kind._replace(properties=properties))
    return grf(file.actions, 2)


def is_waypoint(name: str) -> bool:
    return name.startswith("waypoint")


# The rail types whose ground or whose original sprites depend on the type of the track.
ON_EACH_TRACK = (
    *("no layouts", "layouts", "own palette", "track as ground"),
    *("registers of original sprites", "variable 10 and separate ground"),
)


def rail_looks(tracks: Sequence[int]) -> Iterator[Look]:
    """The original's stations, whose ground an overlay replaces, and each type of the file."""
    for track, reserved in itertools.product(tracks, (False, True)):
        yield from (Look(TRAIN, gfx, track, reserved) for gfx in range(2, 4))
        yield from (Look(RAIL_WAYPOINT, gfx, track, reserved) for gfx in range(2))
    for local, (name, kind) in enumerate(RAIL_TYPES.items()):
        station = RAIL_WAYPOINT if is_waypoint(name) else TRAIN
        # Two of the types tell most lookups apart: one of overlays and one without.
        on = tracks if name in ON_EACH_TRACK else (RAIL, MONORAIL)
        for track, gfx in itertools.product(on, kind.shown):
            yield Look(station, gfx, track, reserved=bool(gfx & 2), local=local)


def stop_looks() -> Iterator[Look]:
    """The original's on these roads, and each type of the file, of which only those in the class
    of waypoints make one."""
    names: tuple[str | None, ...] = (None, *STOP_TYPES)
    for name in names:
        turns = itertools.cycle(ROADS)
        local = None if name is None else LOCALS[BUS][name]
        kinds = ROAD_KINDS
        if name:
            kinds = (ROAD_WAYPOINT,) if is_waypoint(name) else (BUS, TRUCK)
        for kind, view in itertools.product(kinds, range(6)):
            look = Look(kind, view, local=local, frame=view)
            if view in DRIVE_THROUGH:
                yield look._replace(roads=next(turns), side=view % 3)
            elif kind == (BUS, TRUCK)[view % 2]:
                yield look


def airport_looks() -> Iterator[Look]:
    for local, name in enumerate(TILE_TYPES):
        gfx = NEW_AIRPORTTILE_OFFSET + local
        if name == "no groups":
            yield from (Look(AIRPORT, gfx, frame=frame) for frame in range(FRAMES))
            continue
        waters = (DRY, CANAL, RIVER) if name == "water ground" else (DRY, DRY)
        for frame, water_class in enumerate(waters):
            yield Look(AIRPORT, gfx, frame=frame, water=water_class)
        if name == "choice":
            yield from (Look(AIRPORT, gfx, frame=frame) for frame in range(10))


def of_file(
    kind: int, name: str, gfx: int = 0, *, track: int = RAIL, roads: str = "road"
) -> Look:
    if kind == AIRPORT:
        gfx = NEW_AIRPORTTILE_OFFSET + LOCALS[AIRPORT][name]
        return Look(AIRPORT, gfx)
    listed = LOCALS[TRAIN if kind in RAIL_KINDS else BUS]
    return Look(kind, gfx, local=listed[name], track=track, roads=roads)


FOUNDATIONS = tuple(name for name in RAIL_TYPES if name.startswith("foundation"))
SLOPED_OF_FILE = (
    *(of_file(TRAIN, name, i % 2) for i, name in enumerate(FOUNDATIONS)),
    of_file(AIRPORT, "foundation failed"),
    of_file(AIRPORT, "no foundation"),
    of_file(AIRPORT, "foundation"),
    of_file(ROAD_WAYPOINT, "waypoint with ground", 4, roads="both"),
)
BRIDGED_OF_FILE = (
    *(of_file(TRAIN, "pillars", gfx) for gfx in range(4)),
    of_file(TRAIN, "layouts"),
    *(of_file(BUS, "pillars", view) for view in range(6)),
    of_file(TRUCK, "choice", 1),
)
SNOW_LINE, SNOWY = 2, 3
FILE_ROWS, SNOWY_ROWS = range(18, 76), range(78, 84)
BRIDGE_ROW, FILE_HILLS = 89, range(98, 127)


def with_newgrf(board: Board) -> None:
    # The picture of a buoy is that of a canal feature.
    looks = (Look(BUOY, 0, water=CANAL), *rail_looks(TRACKS), *stop_looks())
    looks += tuple(airport_looks())
    singles(board, every_second(FILE_ROWS), looks)
    # The tracks as a ground, whose snow an overlay takes from the height of the tile.
    name = "track as ground"
    snowy = [
        of_file(TRAIN, name, gfx, track=track)
        for track in (RAIL, ELECTRIC)
        for gfx in RAIL_TYPES[name].shown
    ]
    snowy += [Look(TRAIN, gfx, track) for track in TRACKS for gfx in range(2)]
    singles(board, every_second(SNOWY_ROWS), snowy)
    bridges(board, BRIDGE_ROW * WIDTH + 100, 0, BRIDGED_OF_FILE)
    on_slopes(board, FILE_HILLS, SLOPED_OF_FILE)


# Beside the tiles of `drawn_tiles`, whose scenes hide what stands on a tile.
AMONG_TILES = (
    *(of_file(TRAIN, name, i) for name in ("layouts", "registers") for i in range(2)),
    of_file(RAIL_WAYPOINT, "waypoint with registers"),
    *(of_file(BUS, "choice", view) for view in range(6)),
    of_file(TRUCK, "registers", 4, roads="tram"),
    of_file(TRUCK, "registers", 1),
    of_file(BUS, "no wires", 5, roads="both"),
    of_file(ROAD_WAYPOINT, "waypoint with ground", 4, roads="both"),
    of_file(ROAD_WAYPOINT, "waypoint on the road alone", 5),
    *(of_file(AIRPORT, name) for name in TILE_TYPES),
)


def place(scene: Scene, rows: range) -> None:
    """Put these stations into another module's scene."""
    pool = Pool(scene.chunks, scene)
    singles(Board(scene, pool), every_second(rows[1:]), AMONG_TILES)
    scene.additions.append(lambda data: with_airport_tiles(pool.save(data)))


# What a scene shows by chance.


def hides_foundation(scene: Scene, tile: int) -> bool:
    """Whether a simple foundation has no part to draw: its slope has only the two walls at the
    far edges, and higher land hides both."""
    return scene.slope(tile)[0] == 7 and scene.block(tile) == 3


def check_foundations(board: Board, wanted: Sequence[Look], walls: bool) -> None:
    """Each of the stations is on each slope. With `walls`, those with foundations of their own
    have each pair of walls at the far edges."""
    scene = board.scene
    shown: set[Case] = set()
    claimed: set[Case] = {
        ("slope", i, slope) for i in range(len(wanted)) for slope in SLOPES
    }
    if walls:
        simple = LOCALS[TRAIN]["foundation: simple"]
        extended = LOCALS[TRAIN]["foundation: extended"]
        claimed |= {("walls", i, n) for i in (simple, extended) for n in range(4)}
        claimed.add(("hidden", simple))
    for tile, look in board.looks.items():
        slope, _ = scene.slope(tile)
        if not slope or look not in wanted:
            continue
        shown.add(("slope", wanted.index(look), slope))
        shown.add(("walls", look.local, scene.block(tile)))
        if hides_foundation(scene, tile):
            shown.add(("hidden", look.local))
    if missing := claimed - shown:
        raise RuntimeError(f"missing foundations: {sorted(missing, key=repr)[:8]}")


# Scenarios.


class Sight(NamedTuple):
    """A scenario with a scene: what it holds, its plains by their level, and how the game draws
    it."""

    fill: Callable[[Board], None]
    plains: tuple[tuple[range, range, int], ...]
    hills: range
    sloped: Sequence[Look]
    # One for which every station stands on every slope.
    seed: int
    newgrf: bool = False
    desert: bool = False
    settings: Mapping[str, Mapping[str, Any]] = {}


RESERVED = {"gui": {"show_track_reservation": "true"}}
TO_BUILDINGS = 4  # TransparencyOption.
FILE_PLAINS = (
    (range(18, 98), COLUMNS, 1),
    (range(SNOWY_ROWS[0] - 1, SNOWY_ROWS[-1] + 2), COLUMNS, SNOWY),
)
SCENES = {
    "draw-tiles-stations": Sight(
        original,
        ((PLAIN_ROWS, COLUMNS, 1), (LOW_ROWS, LOW_COLUMNS, 0)),
        HILLY_ROWS,
        SLOPED,
        seed=1,
        settings=RESERVED,
    ),
    "draw-tiles-stations-newgrf": Sight(
        with_newgrf,
        FILE_PLAINS,
        FILE_HILLS,
        SLOPED_OF_FILE,
        seed=1,
        newgrf=True,
        settings=RESERVED,
    ),
    "draw-tiles-stations-desert": Sight(
        with_newgrf,
        FILE_PLAINS,
        FILE_HILLS,
        SLOPED_OF_FILE,
        seed=1,
        newgrf=True,
        desert=True,
        settings={"misc": {"transparency_options": 1 << TO_BUILDINGS}},
    ),
}


def build(chunks: core.Chunks, sight: Sight) -> Board:
    scene = Scene(chunks, sight.seed)
    outside = tuple(scene.height)
    scene.hills(sight.hills, 0.2)
    for rows, columns, level in sight.plains:
        for y, x in itertools.product(rows, columns):
            scene.height[y * WIDTH + x] = level
    scene.settle(outside)
    if sight.desert:
        for y, x in itertools.product(ROWS, COLUMNS):
            # Of each four columns two lie in the desert (TROPICZONE_DESERT).
            scene.members["type"][y * WIDTH + x] |= x // 2 % 2
    board = Board(scene, Pool(chunks, scene))
    sight.fill(board)
    scene.grass(ROWS)
    drawn_tiles.check_heights(scene)
    check_foundations(board, sight.sloped, sight.newgrf)
    return board


def with_file(data: bytes) -> bytes:
    """List the file in the save, and its airport tiles."""
    row = savegame.NewGRFRow(FILENAME, GRFID, newgrf_drawing.md5sum(newgrf()))
    return with_airport_tiles(savegame.set_newgrfs(data, [row]))


def with_airport_tiles(data: bytes) -> bytes:
    """List the ID of each of the file's airport tiles."""
    header: list[savegame.Field] = [
        {"type": 6, "key": "grfid"},
        {"type": 4, "key": "entity_id"},
        {"type": 4, "key": "substitute_id"},
    ]
    tiles = {i: bytes(8) for i in range(NEW_AIRPORTTILE_OFFSET)}
    for local, kind in enumerate(TILE_TYPES.values()):
        substitute = kind.properties.get(0x08, bytes((PLAIN_SUBSTITUTE,)))[0]
        grfid = int.from_bytes(GRFID, "little")
        tiles[NEW_AIRPORTTILE_OFFSET + local] = struct.pack(
            ">IHH", grfid, local, substitute
        )
    return savegame.set_elements(data, "ATID", header, tiles)


def scene_save(source: Path, folder: Path, sight: Sight) -> Path:
    patched = folder / "patched.sav"
    climate = drawn_tiles.TROPIC if sight.desert else drawn_tiles.ARCTIC
    settings = {
        "game_creation.landscape": climate,
        "game_creation.snow_line_height": SNOW_LINE,
    }
    core.patch(source, patched, {"PATS": {0: settings}})
    data = patched.read_bytes()
    board = build(savegame.parse_save(data), sight)
    data = savegame.set_map_arrays(data, board.scene.arrays())
    data = with_oil_rig(board.pool.save(data), board.pool)
    if sight.newgrf:
        data = with_file(data)
    target = folder / "scene.sav"
    target.write_bytes(data)
    return target


def picker_save(save: Path, folder: Path) -> Path:
    """The save as if it had been played with the file."""
    contents = newgrf(with_tram=True)
    row = savegame.NewGRFRow(FILENAME, GRFID, newgrf_drawing.md5sum(contents))
    target = folder / "stations.sav"
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), [row]))
    return target


def install_pickers(run_dir: Path) -> None:
    newgrf_drawing.install_file(run_dir, FILENAME, newgrf(with_tram=True))


def scenarios(soak: bool) -> list[Scenario]:
    drawn = drawing.scenarios(soak)[0]
    made: list[Scenario] = []
    for name, sight in SCENES.items():
        settings = {section: dict(s) for section, s in sight.settings.items()}
        settings.setdefault("misc", {}).update(drawn["settings"]["misc"])
        # Without the names of stations, which hide tiles.
        settings["misc"]["display_opt"] = "SHOW_TOWN_NAMES|FULL_ANIMATION|FULL_DETAIL"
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
    for line in run["log"]:
        if f"[{FILENAME}:" in line:
            raise RuntimeError(f"{run['dir']}: {line}")
    drawn_tiles.check(scenario, run, mode, role, result)
