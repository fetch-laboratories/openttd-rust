"""What the original allows on a slope: tracks, roads, foundations, grounds and depots, and the map
members of a tile of each kind. `drawn_tiles` builds its scenes from these rules (#1447).

A slope is an int as in `Slope`, a foundation a kind with its axis or corner.
"""

import functools
import itertools
import random
from collections.abc import Iterator, Sequence

Tile = dict[str, int]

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
ON_SLOPE = (63, 32, 4, 1, 16, 0, 2, 8, 8, 2, 0, 16, 1, 4, 32)
ON_LEVEL = (0, 16, 8, 26, 32, 63, 41, 63, 4, 21, 63, 63, 38, 63, 63)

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

# RoadBits.
ROAD_NW, ROAD_SW, ROAD_SE, ROAD_NE = 1, 2, 4, 8
ROAD_X, ROAD_Y = ROAD_SW | ROAD_NE, ROAD_NW | ROAD_SE
STRAIGHT_ROADS = (ROAD_X, ROAD_Y)  # By axis.
# The piece that reaches each edge, by DiagDirection.
EDGE_ROADS = (ROAD_NE, ROAD_SE, ROAD_SW, ROAD_NW)
# The first half of `_invalid_tileh_slopes_road`: the pieces that no foundation levels.
NOT_LEVELLED = (0, 12, 9, 8, 3, 0, 1, 0, 6, 4, 0, 0, 2, 0, 0)

# Roadside; 4 is unused.
ROAD_BARREN, ROAD_GRASS, PAVED, LAMPS, WOODED = 0, 1, 2, 3, 5
WORKS = (6, 7)  # On grass and on pavement.
ROADSIDES = (ROAD_BARREN, ROAD_GRASS, PAVED, LAMPS, WOODED)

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
    if not slope & STEEP and not tracks & ~ON_SLOPE[slope]:
        return NONE
    diagonal = tracks in (X, Y)
    if diagonal and (slope & STEEP or slope in ONE_CORNER):
        return ("inclined", AXIS_X if tracks == X else AXIS_Y)
    if slope & STEEP:
        return steep_foundation(slope, tracks)
    levelled = None if tracks & ~ON_LEVEL[slope] else FLAT
    if slope in ONE_CORNER and tracks in PARALLEL:
        corner = highest_corner(slope)
        return ("half", corner) if tracks & CORNER_TRACKS[corner] else levelled
    if tracks in CORNER_TRACKS and levelled and slope not in THREE_CORNERS:
        corner = CORNER_TRACKS.index(tracks)
        half = slope & (15 - ONE_CORNER[corner ^ 2]) == ONE_CORNER[corner]
        return ("half" if half else "special", corner)
    return levelled


def steep_foundation(slope: int, tracks: int) -> Foundation | None:
    corner = highest_corner(slope)
    higher = CORNER_TRACKS[corner]
    if tracks == higher:
        return ("half", corner)
    if overlap(tracks | higher):
        return None
    return ("steep both" if tracks & higher else "steep lower", 0)


@functools.cache
def road_foundation(slope: int, roads: int) -> Foundation | None:
    """`GetRoadFoundation`; None where `CheckRoadSlope` lets no road have these pieces."""
    if slope == 0:
        return NONE
    if slope & STEEP:
        slope = ONE_CORNER[highest_corner(slope)]
    if not NOT_LEVELLED[slope] & roads:
        return FLAT
    if roads not in STRAIGHT_ROADS:
        return None
    axis = STRAIGHT_ROADS.index(roads)
    if slope in ONE_CORNER:
        return ("inclined", axis)
    return NONE if slope in (INCLINED[axis], INCLINED[axis + 2]) else None


@functools.cache
def bridge_foundation(slope: int, axis: int) -> Foundation:
    """`GetBridgeFoundation`."""
    if slope in (0, INCLINED[axis], INCLINED[axis + 2]):
        return NONE
    single = slope in ONE_CORNER or slope & STEEP
    return ("inclined", axis) if single else FLAT


def bridge_head_slope(direction: int, slope: int) -> bool:
    """`CheckBridgeSlope`: the head lies flat or falls towards the bridge."""
    top, _ = founded(slope, bridge_foundation(slope, direction & 1))
    return top in (0, INCLINED[direction ^ 2])


@functools.cache
def founded(slope: int, foundation: Foundation) -> tuple[int, int]:
    """`ApplyFoundationToSlope`: the slope on top, and how much higher it starts."""
    kind, detail = foundation
    steep = 1 if slope & STEEP else 0
    if kind == "inclined":
        # The slope rises to the south from these corners' side.
        south = highest_corner(slope) in ((W, S), (S, E))[detail]
        return INCLINED[2 - detail if south else 3 * detail], steep
    if kind.startswith("steep"):
        corner = highest_corner(slope)
        half = HALFTILE | corner << 6 if kind == "steep both" else 0
        return ONE_CORNER[corner] | half, steep
    return {
        "none": (slope, 0),
        "levelled": (0, 1 + steep),
        "half": (slope | HALFTILE | detail << 6, 0),
        "special": (15 - ONE_CORNER[detail ^ 2], 0),
    }[kind]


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


# The pieces of road and of tram track, one of which may be none, that a tile can have together.
VALID_ROADS = {
    slope: tuple(
        (road, tram)
        for road, tram in itertools.product(range(16), repeat=2)
        if road | tram
        for foundation in (road_foundation(slope, road | tram),)
        # Only what is levelled can have different pieces of both.
        if foundation == FLAT
        or slope == 0
        or (
            foundation is not None
            and road in (0, tram, road | tram)
            and tram in (0, road | tram)
        )
    )
    for slope in SLOPES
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
SIGNAL_BITS = {
    X: (3, 2),
    Y: (3, 2),
    UPPER: (3, 2),
    LEFT: (2, 3),
    LOWER: (1, 0),
    RIGHT: (0, 1),
}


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


# RoadType, of which the original has these two, and the owners of a road.
NO_ROAD, ROAD_TYPE, TRAM_TYPE = 63, 0, 1
TOWN = 15

# A roadside, and whether it has snow or lies in the desert.
Look = tuple[int, bool]
ON_GRASS: Look = (ROAD_GRASS, False)


def road(
    pieces: int,
    tram: int = 0,
    look: Look = ON_GRASS,
    one_way: int = 0,
    owners: tuple[int, int] = (COMPANY, COMPANY),
) -> Tile:
    """A normal road, a tram track or both, with the owner of each. No owner of a tram is saved
    as the town."""
    side, snow = look
    owner, tram_owner = owners
    return dict(
        type=ROAD,
        m1=owner,
        m3=(TOWN if tram_owner == NOBODY else tram_owner) << 4 | tram,
        m4=ROAD_TYPE if pieces else NO_ROAD,
        m5=one_way << 4 | pieces,
        m6=side << 3,
        m7=snow << 5,
        m8=(TRAM_TYPE if tram else NO_ROAD) << 6,
    )


def road_depot(direction: int, tram: bool) -> Tile:
    return dict(
        type=ROAD,
        m1=COMPANY,
        m4=NO_ROAD if tram else ROAD_TYPE,
        m5=2 << 6 | direction,
        m7=COMPANY,
        m8=(TRAM_TYPE if tram else NO_ROAD) << 6,
    )


def crossing(
    road_axis: int,
    kind: int,
    state: tuple[bool, bool],
    look: Look = ON_GRASS,
    types: str = "road",
) -> Tile:
    """A town's road, a company's tram track or both over its track, which may be
    reserved and may be barred."""
    side, snow = look
    reserved, barred = state
    has_road, has_tram = types != "tram", types != "road"
    return dict(
        type=ROAD,
        m1=COMPANY,
        m3=(COMPANY if has_tram else TOWN) << 4,
        m4=ROAD_TYPE if has_road else NO_ROAD,
        m5=1 << 6 | barred << 5 | reserved << 4 | road_axis,
        m6=side << 3,
        m7=snow << 5 | (TOWN if has_road else COMPANY),
        m8=(TRAM_TYPE if has_tram else NO_ROAD) << 6 | kind,
    )


def tunnel_or_bridge(
    direction: int, kind: int, bridge: bool, reserved: bool = False
) -> Tile:
    m5 = bridge << 7 | reserved << 4 | direction
    return dict(type=BRIDGE, m1=COMPANY, m5=m5, m8=kind)


def road_tunnel(direction: int, types: str) -> Tile:
    """A company's road, tram track or both."""
    road_type = NO_ROAD if types == "tram" else ROAD_TYPE
    tram_type = NO_ROAD if types == "road" else TRAM_TYPE
    return dict(
        type=BRIDGE,
        m1=COMPANY,
        m4=road_type,
        m5=1 << 2 | direction,
        m7=COMPANY,
        m8=tram_type << 6,
    )


# What crosses a bridge or a tunnel: a rail type, "road", "tram" or "both", or "water".
Transport = int | str
RAILS: tuple[Transport, ...] = (RAIL, ELECTRIC, MONORAIL, MAGLEV)


def passage(
    direction: int, transport: Transport, snow: bool = False, reserved: bool = False
) -> Tile:
    """The entrance of a tunnel."""
    if isinstance(transport, int):
        made = tunnel_or_bridge(direction, transport, False, reserved)
    else:
        made = road_tunnel(direction, transport)
    return dict(made, m7=made.get("m7", 0) | snow << 5)


def bridge_head(
    direction: int,
    transport: Transport,
    bridge_type: int = 0,
    snow: bool = False,
    reserved: bool = False,
) -> Tile:
    if transport == "water":
        made = dict(type=BRIDGE, m1=COMPANY, m5=2 << 2 | direction)
    else:
        made = passage(direction, transport, reserved=reserved)
    return dict(
        made,
        m5=made["m5"] | 1 << 7,
        m6=bridge_type << 2,
        m7=made.get("m7", 0) | snow << 5,
    )


def road_waypoint(index: int, axis: int, look: Look, types: str) -> Tile:
    """A company's waypoint on a town's road, its own tram track or both."""
    side, snow = look
    road_type = NO_ROAD if types == "tram" else ROAD_TYPE
    tram_type = NO_ROAD if types == "road" else TRAM_TYPE
    return dict(
        type=STATION,
        m1=COMPANY | DRY << 5,
        m2=index,
        m3=COMPANY << 4 | side << 2,
        m4=road_type,
        m5=4 + axis,
        m6=8 << 3,
        m7=COMPANY if types == "tram" else TOWN,
        m8=snow << 15 | tram_type << 6,
    )


# The flags of a rail station's tile, which the game works out from its type when it loads.
BLOCKED, WIRES, PYLONS = 1, 2, 4


def station(index: int, layout: int, kind: int, reserved: bool) -> Tile:
    """Wires at each layout, and pylons where there is no roof."""
    flags = WIRES | (PYLONS if layout < 4 else 0)
    return dict(
        type=STATION,
        m1=COMPANY | DRY << 5,
        m2=index,
        m3=flags,
        m5=layout,
        m6=reserved << 2,
        m8=kind,
    )
