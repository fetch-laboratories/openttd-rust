"""The objects, houses, stations, airports, road stops and waypoints of the picker scenarios
(`gui.py`).

The first-party file `pickers()` has what the pickers of objects and houses tell apart: classes
of which one offers nothing, one, two and four views, the four answers of the callback for a text,
houses of each size, both forms of the callback for a name, cargo by a callback, and badges. For
those of stations it has sizes that a station does not allow, one that a callback makes
unavailable, and a class of waypoints. For those of airports it has one with two layouts, one that
comes a year later, and enough others that the list scrolls. It draws with sprites of the original.

For the pickers of road stops it has only those: for buses, for lorries and for both, on roads and
on tram tracks alone, and waypoints. One of the original's lorries is a tram there.
"""

import struct
from pathlib import Path
from typing import Literal

from . import savegame
from .newgrf_drawing import (
    ADD,
    AIRPORTS,
    COAL_LORRY,
    CONSTANT,
    FAILED,
    GLOBAL,
    LAYOUT_NAME,
    RESULT,
    ROADVEHICLES,
    STORE,
    File,
    adjusts,
    choice,
    install_file,
    md5sum,
    result,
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

# All but the road stops, only one class of objects that offers something, for which the picker
# leaves out the class list, the road stops alone, or two rail stations published in reverse order.
Contents = Literal["all", "one class", "road stops", "reordered stations"]

GRFID = b"PK13"
MISSING_GRFID = b"MISS"
FILENAME = "newgrf-pickers.grf"

# GrfSpecFeature.
STATIONS, HOUSES, OBJECTS, AIRPORT_TILES, ROAD_STOPS, BADGES = 4, 7, 15, 17, 20, 21
# Only a station or a road stop has badges of the classes after the first.
BADGE_ROWS = (
    (b"style", b"Style"),
    (b"style/plain", b"Plain"),
    (b"style/fancy", b"Fancy"),
    (b"use", b"Use"),
    (b"use/post", b"Post"),
    (b"roof", b"Roof"),
    (b"roof/glass", b"Glass"),
    (b"wall", b"Wall"),
    (b"wall/brick", b"Brick"),
)
PLAIN, FANCY = 1, 2
MANY_BADGES = (PLAIN, 4, 6, 8)
# The properties that list badges.
STATION_BADGES, OBJECT_BADGES, HOUSE_BADGES, STOP_BADGES = 0x1F, 0x19, 0x24, 0x16
AIRPORT_BADGES = 0x12

CALLBACK, PARAMETER, VIEW, LAYOUT = 0x0C, 0x10, 0x48, 0x40  # Variables.
# CallbackID.
FUND_MORE_TEXT, CUSTOM_NAME, PRODUCE_CARGO = 0x15C, 0x14D, 0x2E
AIRPTILE_ANIMATION_TRIGGER = 0x152
AIRPTILE_ANIMATION_NEXT_FRAME = 0x153
STATION_AVAILABILITY = 0x13
STATION_ANIMATION_TRIGGER = 0x140
IS_RESULT = 0x8000
NO_TEXT, UNKNOWN, IN_REGISTER, CARGO_END = 0x400, 0x401, 0x40F, 0x20FF
ONLY_IN_EDITOR = 1 << 0  # ObjectFlag::OnlyInScenedit.
BARE_LAND = 0xF54  # SPR_FLAT_BARE_LAND.
FAR_FUTURE = 800_000  # Days, in the year 2190.

# The texts from 0xD000 on; a callback gives one by its place.
TEXTS = (
    *(b"Picker garden", b"Picker works", b"Picker nothing"),
    *(b"Bench", b"Pavilion", b"Fountain", b"Monorail statue"),
    *(b"Editor's own", b"Crane", b"Never seen"),
    b"A short text",
    # A line for each of the parameters that the registers after the first hold.
    b"Grown for \x7b years\x0dby \x7b gardeners\x0dwho want this box to be taller than it was",
    *(
        b"Picker lodge",
        b"Picker shop",
        b"Picker square",
        b"Picker row",
        b"Picker terrace",
    ),
    *(b"Unfinished lodge", b"Unfinished shop"),
    *(b"Filler class", b"Filler"),
    *(b"Picker halls", b"Narrow hall", b"Endless hall", b"Closed hall", b"Grand hall"),
    *(b"Picker posts", b"Signpost", b"Lantern"),
    *(b"Picker stands", b"Bus stand", b"Shared stand", b"Through stand", b"Lone stand"),
    *(b"Closed stand", b"Lorry stand", b"Picker yards", b"Lorry yard", b"Tram stand"),
    *(
        b"Picker field",
        b"Later hub",
        b"Former field",
        b"Spare field",
        b"Along the X axis",
    ),
)
IDS = {text.split(b"\x0d")[0].decode(): place for place, text in enumerate(TEXTS)}
GROWING = "Grown for \x7b years"


def named(text: str) -> bytes:
    return word(0xD000 + IDS[text])


def tile(feature: int, setid: int, building: int) -> bytes:
    """A tile of bare land and one building, both sprites of the original."""
    ground = word(BARE_LAND) + word(0)
    return (
        bytes((2, feature, setid, 0))
        + ground
        + word(building)
        + word(0)
        + bytes((2, 2, 12, 12, 20))
    )


def by(
    feature: int, setid: int, variable: int, groups: dict[int, int], default: int
) -> bytes:
    """A group by the value of a variable."""
    terms = adjusts((ADD, variable, 0, 0xFFFF))
    return choice(feature, setid, terms, groups, default)


def from_registers(feature: int, setid: int, text: str, *stack: int) -> bytes:
    """The callback result that takes the text of register 0x100, with what stands on its stack
    in the registers behind it."""
    terms = []
    for register, value in enumerate((0xD000 + IDS[text], *stack)):
        terms += [
            (RESULT if terms else ADD, CONSTANT, 0, value),
            (STORE, CONSTANT, 0, 0x100 + register),
        ]
    answer = IS_RESULT | IN_REGISTER
    return choice(feature, setid, adjusts(*terms), {0: answer}, answer)


def define_object(
    file: File, local: int, label: bytes, class_name: str, name: str, **other: bytes
) -> None:
    """`other` gives a property by `p` and its number."""
    for prop, value in (
        (0x08, label),
        (0x09, named(class_name)),
        (0x0A, named(name)),
        (0x0B, b"\x0f"),  # In every climate.
        (0x0D, b"\x01"),
        *((int(key[1:], 16), value) for key, value in other.items()),
    ):
        file.add(grf_property(OBJECTS, local, prop, value))


def badge_list(*badges: int) -> bytes:
    return word(len(badges)) + b"".join(map(word, badges))


def objects(file: File, contents: Contents) -> None:
    """A garden with one, two and four views, and one of its objects not yet introduced; a class
    with an object of the scenario editor beside another; one with nothing else; and four classes
    more, so that the list of classes scrolls."""
    garden = (b"PKGA", "Picker garden")
    define_object(file, 0, *garden, "Bench", p19=badge_list(PLAIN))
    # Two tiles along the X axis by three.
    pavilion = {"p0C": b"\x32", "p17": b"\x02", "p19": badge_list(FANCY)}
    define_object(file, 1, *garden, "Pavilion", **pavilion)
    fountain = {"p15": word(1 << 4), "p17": b"\x04", "p19": badge_list(PLAIN, FANCY)}
    define_object(file, 2, *garden, "Fountain", **fountain)
    define_object(file, 3, *garden, "Monorail statue", p0E=dword(FAR_FUTURE))
    editor = {"p10": word(ONLY_IN_EDITOR)}
    bound = [0, 1, 2, 3, 6]
    define_object(file, 6, b"PKNO", "Picker nothing", "Never seen", **editor)
    if contents == "all":
        works = (b"PKWO", "Picker works")
        define_object(file, 4, *works, "Editor's own", **editor)
        define_object(file, 5, *works, "Crane", p19=badge_list(FANCY))
        for local in range(7, 11):
            label = b"PKF" + bytes((ord("0") + local - 7,))
            define_object(file, local, label, "Filler class", "Filler")
        bound += [4, 5, *range(7, 11)]
    # A building for each view.
    for view, building in enumerate((0x58F, 0x5A6, 0x5B0, 0x5C4)):
        file.add(tile(OBJECTS, view, building))
    file.add(by(OBJECTS, 4, VIEW, {view: view for view in range(4)}, 0))
    file.add(from_registers(OBJECTS, 5, GROWING, 25, 3))
    answers = {
        0: IS_RESULT | NO_TEXT,
        1: IS_RESULT | IDS["A short text"],
        2: 5,
        3: IS_RESULT | UNKNOWN,
    }
    file.add(by(OBJECTS, 6, VIEW, answers, IS_RESULT | NO_TEXT))
    file.add(by(OBJECTS, 7, CALLBACK, {FUND_MORE_TEXT: 6}, 4))
    file.add(sprite_binding(OBJECTS, bound, [], 7))


# HouseZones: the edge of the town, the zone after it, and the temperate climate.
EDGE, OUTSKIRT, TEMPERATE = 1 << 0, 1 << 1, 1 << 12
SINGLE, WIDE, DEEP, SQUARE = 1 << 0, 1 << 2, 1 << 3, 1 << 4  # BuildingFlags.
ALWAYS = 0xFFFF  # No last year.
CHURCH = 3  # The first house of the original that stands at the edge of a town.


# A house of the original for each size, and how many tiles follow the first.
SUBSTITUTES = {SINGLE: (6, 0), WIDE: (74, 1), DEEP: (7, 1), SQUARE: (20, 3)}


def define_house(file: File, local: int, size: int, name: str, zones: int) -> None:
    """A house of every year in place of one of the original's of its size. Its other tiles are
    houses of their own that follow it, without a size, people or a zone."""
    substitute, others = SUBSTITUTES[size]
    for part in range(others + 1):
        first = part == 0
        for prop, value in (
            (0x08, bytes((substitute + part,))),
            (0x09, bytes((size if first else 0,))),
            (0x0B, bytes((40 if first else 0,))),
            (0x12, named(name)),
            (0x13, word(TEMPERATE | zones if first else 0)),
            (0x21, word(0)),
            (0x22, word(ALWAYS)),
        ):
            file.add(grf_property(HOUSES, local + part, prop, value))


LODGE, SHOP, SQUARE_HOUSE, ROW, TERRACE = 0, 1, 2, 6, 8


def houses(file: File) -> None:
    """A protected house and one that produces cargo by its callback, both of one tile and with a
    name by a callback, and a house of each larger size, whose years say each kind of text."""
    # The picker would open on the original's church. About one game of the original in 45 broke
    # its line about cargo elsewhere, since it reads a text there that is already freed
    # (`line_break_preceding` in `gfx_layout_icu.rs`). No line of another length did, so no
    # house that the scenario chooses accepts one cargo alone. The save has churches, which now
    # count as used houses that the list must leave out.
    file.add(grf_property(HOUSES, CHURCH, 0x08, b"\xff"))
    define_house(file, LODGE, SINGLE, "Unfinished lodge", EDGE)
    define_house(file, SHOP, SINGLE, "Unfinished shop", EDGE | OUTSKIRT)
    define_house(file, SQUARE_HOUSE, SQUARE, "Picker square", EDGE)
    define_house(file, ROW, WIDE, "Picker row", EDGE)
    define_house(file, TERRACE, DEEP, "Picker terrace", OUTSKIRT)
    # Mail, goods and coal, each with its amount.
    cargoes = bytes((3, 1, 8, 2, 4, 3, 2))
    for local, prop, value in (
        (LODGE, 0x19, b"\x02"),  # HouseExtraFlag::BuildingIsProtected.
        (LODGE, HOUSE_BADGES, badge_list(PLAIN)),
        (SHOP, 0x1D, b"\x02"),  # HouseCallbackMask::ProduceCargo.
        (SHOP, 0x23, cargoes),
        (SHOP, HOUSE_BADGES, badge_list(FANCY)),
        (SQUARE_HOUSE, 0x23, bytes((2, 0, 4, 1, 2))),  # Passengers and mail.
        (SQUARE_HOUSE, 0x21, word(1930)),
        (SQUARE_HOUSE, 0x22, word(1960)),
        (ROW, 0x21, word(1940)),
        (TERRACE, 0x22, word(1970)),
    ):
        file.add(grf_property(HOUSES, local, prop, value))
    # The picker asks for the name with 1 in this variable, as for a finished house.
    name = {1: IS_RESULT | IDS["Picker lodge"]}
    unfinished = IS_RESULT | IDS["Unfinished lodge"]
    file.add(tile(HOUSES, 0, 0x5A6), by(HOUSES, 1, PARAMETER, name, unfinished))
    file.add(by(HOUSES, 2, CALLBACK, {CUSTOM_NAME: 1}, 0))
    file.add(sprite_binding(HOUSES, [LODGE], [], 2))
    file.add(tile(HOUSES, 0, 0x5B0), from_registers(HOUSES, 1, "Picker shop"))
    unfinished = IS_RESULT | IDS["Unfinished shop"]
    file.add(by(HOUSES, 2, PARAMETER, {1: 1}, unfinished))
    # Eight of coal, five of a cargo that does not exist, none of mail, four of goods.
    produced = (0x0308, 0x7E05, 0x0100, 0x0204)
    answers = {turn: IS_RESULT | answer for turn, answer in enumerate(produced)}
    file.add(by(HOUSES, 3, PARAMETER, answers, IS_RESULT | CARGO_END))
    file.add(by(HOUSES, 4, CALLBACK, {CUSTOM_NAME: 2, PRODUCE_CARGO: 3}, 0))
    file.add(sprite_binding(HOUSES, [SHOP], [], 4))


def sizes(*numbers: int) -> bytes:
    """The numbers of tracks or lengths, from 1 on, that a station does not allow."""
    return bytes((sum(1 << number - 1 for number in numbers),))


def stations(file: File) -> None:
    """Four stations beside the original's and two waypoints beside its own, all with the tile
    layouts of the original."""
    halls, posts = (b"PKST", "Picker halls"), (b"\xffPKW", "Picker posts")
    some = {0x0C: sizes(1, 3), 0x0D: sizes(2, 5)}
    every = {0x0D: sizes(*range(1, 9))}
    called = {0x0B: b"\x01"}  # StationCallbackMask::Avail.
    # Custom 2-platform waypoint layout (pieces 0 and 6) bridgeable at height 1,
    # while the default 3-platform piece 2 is unbridgeable (0).
    signpost = {
        0x0E: b"\x01\x02\x00\x06\x00\x00",
        0x20: b"\x07\x01\x01\x00\x00\x00\x00\x01",
    }
    for local, ((label, class_name), name, badges, other) in enumerate(
        (
            (halls, "Narrow hall", (PLAIN,), some),
            (halls, "Endless hall", (FANCY,), every),
            (halls, "Closed hall", (), called),
            (halls, "Grand hall", MANY_BADGES, {}),
            (posts, "Signpost", (PLAIN,), signpost),
            (posts, "Lantern", (FANCY,), {}),
        )
    ):
        for prop, value in (
            (0x08, label),
            *other.items(),
            (0x1C, named(name)),
            (0x1D, named(class_name)),
            (STATION_BADGES, badge_list(*badges)),
        ):
            file.add(grf_property(STATIONS, local, prop, value))
    file.add(bytes((1, STATIONS, 1, 1)), Real(0x50, 8, 8), result(STATIONS, 0, 0))
    file.add(by(STATIONS, 1, CALLBACK, {STATION_AVAILABILITY: IS_RESULT}, 0))
    file.add(sprite_binding(STATIONS, [0, 1, 3, 4, 5], [], 0))
    file.add(sprite_binding(STATIONS, [2], [], 1))


def station_tile_layout(sprite: int) -> bytes:
    """Eight-entry Action 0 property 0x09 layout with bare land and one custom sprite."""
    entry = dword(BARE_LAND) + bytes((2, 2, 0, 12, 12, 20)) + dword(sprite) + b"\x80"
    return bytes((8,)) + entry * 8


def real_group(
    feature: int, setid: int, loaded: tuple[int, ...], loading: tuple[int, ...]
) -> bytes:
    """Action 2 RealSpriteGroup with distinct loaded (<= threshold) and loading (> threshold) sets."""
    return (
        bytes((2, feature, setid, len(loaded), len(loading)))
        + b"".join(word(i) for i in loaded)
        + b"".join(word(i) for i in loading)
    )


def reordered_stations(file: File) -> None:
    """Two rail stations in class `PKST` published with local 1 before local 0, `DivByStationSize`,
    cargo-dependent real sprite groups on both sides of `cargo_threshold`, and populated animation
    and cargo trigger masks so a live reload must rebind by `(grfid, localidx)` and clear caches."""
    halls = (b"PKST", "Picker halls")
    for local, name, threshold, triggers in (
        # STNN[29] holds 52 units of waiting cargo (35 PASS + 17 MAIL) on a 1x3 (w+h=4) -> 2x3 (w+h=5)
        # station. With DivByStationSize:
        # - local 0 (threshold 20): 52/4 = 13 -> loaded[1] (yellow), then 52/5 = 10 -> loaded[0] (green);
        #   dropping DivByStationSize gives 52 > 20 -> loading[0] (red).
        # - local 1 (threshold 8): 52/5 = 10 > 8 -> loading[0] (blue) on the station, loaded[0] when empty.
        (0, "Narrow hall", 20, (1 << 1) | (1 << 7)),  # NewCargo | TileLoop
        (1, "Endless hall", 8, 1 | (1 << 1) | (1 << 7)),  # Built | NewCargo | TileLoop
    ):
        for prop, value in (
            (0x08, halls[0]),
            (0x09, station_tile_layout(0x42D)),
            (0x10, word(threshold)),
            (0x12, dword(0xFFFFFFFF)),  # All cargoes: populates cached_cargo_triggers.
            (0x13, b"\x02"),  # StationSpecFlag::DivByStationSize.
            (0x16, b"\x04\x00"),
            (0x17, b"\x00"),
            (0x18, word(triggers)),
            (0x1C, named(name)),
            (0x1D, named(halls[1])),
        ):
            file.add(grf_property(STATIONS, local, prop, value))
    file.add(
        bytes((1, STATIONS, 4, 1)),
        Real(
            0x50, 20, 20, -10, -10
        ),  # Set 0: dark green (local 0 loaded[0], local 1 loaded[0]).
        Real(
            0xC5, 20, 20, -10, -10
        ),  # Set 1: bright yellow (local 0 loaded[1] before join).
        Real(
            0xB8, 20, 20, -10, -10
        ),  # Set 2: red (local 0 loading[0] if DivByStationSize dropped).
        Real(
            0x9A, 20, 20, -10, -10
        ),  # Set 3: blue (local 1 loading[0] above threshold 8).
        real_group(STATIONS, 0, (0, 1), (2,)),
        real_group(STATIONS, 1, (0,), (3,)),
    )
    file.add(by(STATIONS, 2, CALLBACK, {STATION_ANIMATION_TRIGGER: IS_RESULT}, 1))
    # Publish local 1 first so class index 0 is local 1 and class index 1 is local 0.
    file.add(sprite_binding(STATIONS, [1], [], 2))
    file.add(sprite_binding(STATIONS, [0], [], 0))


# AirportTiles of the original's small airport, by its places from the north along the X axis.
FIELD = ((35, 34, 33, 43), (39, 38, 37, 36), (42, 41, 41, 40))
DIR_N, DIR_E = 0, 2
SMALL, INTERNATIONAL = 0, 4  # AirportTypes.


def layout(rotation: int, *tiles: tuple[int, int, int]) -> bytes:
    """A layout of an airport: a building for each place, or `-1` for custom tile local 0."""
    body = b"".join(
        bytes((x, y, 0xFE)) + word(0) if building < 0 else bytes((x, y, building))
        for x, y, building in tiles
    )
    return bytes((rotation,)) + body + bytes((0, 0x80))


def airport_tiles(file: File) -> None:
    """One custom animated airport tile (local 0 -> ATID 74, substitute 35) with
    `AirportTileCallbackMask::AnimationNextFrame` (0x01) alone and `Built` trigger (0x11 = 1)."""
    for prop, value in (
        (0x08, b"\x23"),  # Substitute tile 35.
        (0x0E, b"\x01"),  # AirportTileCallbackMask::AnimationNextFrame alone.
        (0x0F, b"\x08\x00"),  # 8 frames.
        (0x10, b"\x00"),  # Speed 0.
        (0x11, b"\x01"),  # AirportAnimationTrigger::Built.
    ):
        file.add(grf_property(AIRPORT_TILES, 0, prop, value))
    file.add(tile(AIRPORT_TILES, 0, 0x58F))
    file.add(
        by(
            AIRPORT_TILES,
            1,
            CALLBACK,
            {
                AIRPTILE_ANIMATION_TRIGGER: IS_RESULT | 5,
                AIRPTILE_ANIMATION_NEXT_FRAME: IS_RESULT | 3,
            },
            0,
        )
    )
    file.add(sprite_binding(AIRPORT_TILES, [0], [], 1))


def airports(file: File) -> None:
    """Small airports: one with a layout along each axis, of which a callback names the first, and
    four more, so that the list scrolls; the time of the first is over. And a hub of the year 2001, before which the class has
    nothing to offer."""
    places = [
        (x, y, -1 if (x, y) == (0, 0) else building)
        for y, row in enumerate(FIELD)
        for x, building in enumerate(row)
    ]
    along_x = layout(DIR_N, *places)
    along_y = layout(DIR_E, *((y, 3 - x, building) for x, y, building in places))
    both = b"\x02" + dword(len(along_x + along_y)) + along_x + along_y
    since, later = (1950, ALWAYS), (2001, ALWAYS)
    for local, (kind, name, years, badges, other) in enumerate(
        (
            (SMALL, "Picker field", since, MANY_BADGES, {0x0A: both}),
            (INTERNATIONAL, "Later hub", later, (PLAIN,), {0x0F: b"\x07"}),
            (SMALL, "Former field", (1950, 1999), (), {}),
            (SMALL, "Spare field", since, (), {0x0E: b"\x09"}),
            (SMALL, "Spare field", since, (FANCY,), {0x11: word(20)}),
            (SMALL, "Spare field", since, (), {}),
        )
    ):
        for prop, value in (
            (0x08, bytes((kind,))),  # It also takes the place of the original's.
            *other.items(),
            (0x0C, b"".join(map(word, years))),
            (0x10, named(name)),
            (AIRPORT_BADGES, badge_list(*badges)),
        ):
            file.add(grf_property(AIRPORTS, local, prop, value))
    first = {0: IS_RESULT | IDS["Along the X axis"]}
    file.add(by(AIRPORTS, 0, LAYOUT, first, FAILED))
    file.add(by(AIRPORTS, 1, CALLBACK, {LAYOUT_NAME: 0}, FAILED))
    file.add(sprite_binding(AIRPORTS, [0], [(0xFF, 1)], 1))


# RoadStopAvailabilityType, then the bits of RoadStopSpecFlag.
FOR_BUSES, FOR_LORRIES, FOR_BOTH = 0, 1, 2
THROUGH_ONLY, UNCONNECTED, ON_ROADS, ON_TRAM_TRACKS = 1 << 3, 1 << 4, 1 << 5, 1 << 6


def road_stops(file: File) -> None:
    """A class for roads with what buses, lorries or both can use, one for lorries alone, one stop
    for trams in the default class, so that their bus picker lists that class alone, and two
    waypoints beside the original's."""
    # Without a tram the game offers no tram track.
    file.add(grf_property(ROADVEHICLES, COAL_LORRY, 0x1C, b"\1"))
    stands, yards = (b"PKST", "Picker stands"), (b"PKYA", "Picker yards")
    default, posts = (b"DFLT", None), (b"\xffPKW", "Picker posts")
    for local, ((label, class_name), name, users, flags, badges) in enumerate(
        (
            (stands, "Bus stand", FOR_BUSES, ON_ROADS, (PLAIN,)),
            (stands, "Shared stand", FOR_BOTH, ON_ROADS, MANY_BADGES),
            (stands, "Through stand", FOR_BOTH, ON_ROADS | THROUGH_ONLY, (FANCY,)),
            (stands, "Lone stand", FOR_BOTH, ON_ROADS | UNCONNECTED, (FANCY,)),
            (stands, "Closed stand", FOR_BOTH, ON_ROADS, ()),
            (stands, "Lorry stand", FOR_LORRIES, ON_ROADS, (PLAIN,)),
            (yards, "Lorry yard", FOR_LORRIES, 0, (PLAIN,)),
            (default, "Tram stand", FOR_BOTH, ON_TRAM_TRACKS, (FANCY,)),
            (posts, "Signpost", FOR_BOTH, 0, (PLAIN,)),
            (posts, "Lantern", FOR_BOTH, 0, (FANCY,)),
        )
    ):
        for prop, value in (
            (0x08, label),
            (0x09, bytes((users,))),
            (0x0A, named(name)),
            *(((0x0B, named(class_name)),) if class_name else ()),
            # RoadStopCallbackMask::Avail.
            (0x11, bytes((name == "Closed stand",))),
            (0x12, dword(flags)),
            # Nondefault build (0x20) and clear (0x18) cost multipliers for the two built stands.
            *(((0x15, b"\x20\x18"),) if local in (0, 1) else ()),
            (STOP_BADGES, badge_list(*badges)),
        ):
            file.add(grf_property(ROAD_STOPS, local, prop, value))
    for picture, building in enumerate((0x58F, 0x5A6, 0x5B0)):
        file.add(tile(ROAD_STOPS, picture, building))
    file.add(by(ROAD_STOPS, 3, CALLBACK, {STATION_AVAILABILITY: IS_RESULT}, 0))
    for group, stops in enumerate(([0, 3, 6, 8], [1, 5, 9], [2, 7], [4])):
        file.add(sprite_binding(ROAD_STOPS, stops, [], group))


def badges(file: File) -> None:
    table = b"".join(label + b"\0" for label, _ in BADGE_ROWS)
    file.add(change(GLOBAL, 0, len(BADGE_ROWS), [(0x18, table)]))
    file.add(change(BADGES, 0, len(BADGE_ROWS), [(0x08, table)]))
    for local, (_, name) in enumerate(BADGE_ROWS):
        file.add(bytes((4, BADGES, 0x7F, 1, local)) + name + b"\0")
    for badge, shape in ((PLAIN, Real(0x2F, 9, 8)), (FANCY, Real(0x9A, 12, 6))):
        file.add(bytes((1, BADGES, 1, 1)), shape, result(BADGES, 0, 0))
        file.add(sprite_binding(BADGES, [badge], [], 0))


def pickers(contents: Contents) -> bytes:
    file = File([info(GRFID)])
    file.add(change(GLOBAL, 0, 4, [(0x09, b"PASSMAILGOODCOAL")]))
    file.add(texts(0xD000, *TEXTS))
    badges(file)
    if contents == "road stops":
        road_stops(file)
        return grf(file.actions, 2)
    if contents == "reordered stations":
        reordered_stations(file)
        return grf(file.actions, 2)
    objects(file, contents)
    if contents == "all":
        houses(file)
        stations(file)
        airport_tiles(file)
        airports(file)
    return grf(file.actions, 2)


REORDERED_STATION = 29  # STNN[29] in padhattan-ridge-2016.sav, rail tiles (65, 20..22).
REORDERED_TILE = 20 * 128 + 65
REORDERED_MISSING_TILE = 21 * 128 + 65
REORDERED_JOIN_TILE = 20 * 128 + 66


def reordered_stations_save(save: Path) -> Path:
    """Patch `STNN[29]` with `speclist[1] = (PK13, 0)` and `speclist[2] = (MISS, 0)` (missing
    GRF) and bind rail tiles `(65, 20)` to slot 1 and `(65, 21)` to slot 2 (`M3HI`)."""
    data = savegame.uncompressed(save.read_bytes())
    chunks = savegame.parse_save(data)
    stnn_header = chunks["STNN"]["header"]
    assert stnn_header is not None
    st29 = dict(chunks["STNN"]["elements"])[REORDERED_STATION]
    if st29[-3:] != bytes(3):
        raise RuntimeError("STNN[29] already has NewGRF spec lists")
    grfid = int.from_bytes(GRFID, "little")
    missing = int.from_bytes(MISSING_GRFID, "little")
    speclist = (
        savegame.gamma(3)
        + struct.pack(">IH", 0, 0)
        + struct.pack(">IH", grfid, 0)
        + struct.pack(">IH", missing, 0)
    )
    st29_patched = st29[:-3] + speclist + b"\x00\x00"
    savegame.field_spans(st29_patched, stnn_header)
    data = savegame.set_elements(
        data, "STNN", stnn_header, {REORDERED_STATION: st29_patched}
    )
    chunks = savegame.parse_save(data)
    m4 = bytearray(chunks["M3HI"]["raw"])
    m4[REORDERED_TILE] = 1
    m4[REORDERED_MISSING_TILE] = 2
    data = savegame.set_map_arrays(data, {"M3HI": bytes(m4)})
    target = save.with_name("reordered-stations.sav")
    target.write_bytes(data)
    return target


def picker_save(save: Path, folder: Path, contents: Contents) -> Path:
    """The save as if it had been played with the file."""
    row = savegame.NewGRFRow(FILENAME, GRFID, md5sum(pickers(contents)))
    target = folder / "pickers.sav"
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), [row]))
    return target


def install_pickers(run_dir: Path, contents: Contents) -> None:
    install_file(run_dir, FILENAME, pickers(contents))
