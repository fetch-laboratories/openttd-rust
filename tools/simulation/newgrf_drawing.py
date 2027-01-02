"""Drawn NewGRF sprites: which sprite each lookup gives a tile, a vehicle and a window (#1447).

A lookup's answer reaches no save, so the frames show it. The first-party file `lookups()`
binds sprite groups to the original's own rail and road types, canal features and engines, and
defines a station, an airport and an icon of a cargo. Nearly every group ends in `hashed`, which takes each
variable that its lookup can ask for into one number and picks a sprite set by it. Each set is
of blocks with a colour and a size of their own, so that a wrong variable, random bit, group or
register shows as wrong pixels.

`draw-newgrf-lookups` draws a whole map with that file. `gui-newgrf-lookups` (`gui.py`) opens
the windows that ask for a sprite without a tile or a vehicle, and builds the station.
`draw-world-modern` draws the grown world of ten community NewGRFs (`worlds.py`), which stay
out of Git and are fetched where it runs (ADR 0015).
"""

import hashlib
import struct
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from . import community_ai, core, drawing, savegame, world_specs
from .core import ROOT
from .newgrf_loading import (
    Real,
    Sprite,
    change,
    dword,
    grf,
    grf_property,
    info,
    param,
    sprite_binding,
    word,
)

Scenario = dict[str, Any]

NAME = "draw-newgrf-lookups"
WORLD, GROWN = "draw-world-modern", "modern-grown"
SAVE = ROOT / "migration/saves/padhattan-ridge-2016.sav"
BLITTERS = {NAME: "32bpp-optimized", WORLD: "8bpp-optimized"}
GRFID = b"NL47"
FILENAME = "newgrf-lookups.grf"

# GrfSpecFeature.
TRAINS, ROADVEHICLES, SHIPS, AIRCRAFT, STATIONS, CANALS = range(6)
GLOBAL, CARGOES, AIRPORTS, RAILTYPES, ROADTYPES, TRAMTYPES = 8, 11, 13, 16, 18, 19
BADGES = 21

# Variables of `hashed`: number, shift and mask.
CALLBACK_PARAMETER_1 = (0x10, 0, 0xFFFFFFFF)
CALLBACK_PARAMETER_2 = (0x18, 0, 0xFFFFFFFF)
RANDOM_BITS = (0x5F, 8, 0xFFFFFF)
TYPE_VARIABLES = (
    CALLBACK_PARAMETER_1,
    CALLBACK_PARAMETER_2,
    RANDOM_BITS,
    *((variable, 0, 0xFFFFFFFF) for variable in range(0x40, 0x46)),
)
CANAL_VARIABLES = (
    RANDOM_BITS,
    *((variable, 0, 0xFFFFFFFF) for variable in range(0x80, 0x84)),
)
VEHICLE_VARIABLES = (
    CALLBACK_PARAMETER_1,
    RANDOM_BITS,
    (0x40, 0, 0xFFFFFF),
    (0x43, 0, 0xFFFFFFFF),
    (0x9F, 0, 0xFF),  # `direction`, which `rotor_in_gui` replaces.
)
# All 14 purchase-list (`v == nullptr`) variables (`newgrf_engine.cpp:974-1005`).
PURCHASE_VARIABLES: tuple[tuple[int, int, int] | tuple[int, int, int, int], ...] = (
    (0x43, 0, 0xFFFFFFFF),
    (0x46, 0, 0xFFFFFFFF),
    (0x47, 0, 0xFFFFFFFF),
    (0x48, 0, 0xFFFFFFFF),
    (0x49, 0, 0xFFFFFFFF),
    (0x4B, 0, 0xFFFFFFFF),
    (0x7A, 0, 0xFFFFFFFF, 0),
    (0x92, 0, 0xFFFFFFFF),
    (0x93, 0, 0xFFFFFFFF),
    (0xC4, 0, 0xFFFFFFFF),
    (0xC6, 0, 0xFFFFFFFF),
    (0xC7, 0, 0xFFFFFFFF),
    (0xDA, 0, 0xFFFFFFFF),
    (0xF2, 0, 0xFFFFFFFF),
)
STATION_VARIABLES = (
    CALLBACK_PARAMETER_1,
    CALLBACK_PARAMETER_2,
    RANDOM_BITS,
    (0x40, 0, 0xFFFFFFFF),
    (0x42, 0, 0xFFFFFFFF),
)

# DeterministicSpriteGroupAdjustOperation.
ADD, UMOD, MUL, STORE, RESULT = 0x00, 0x09, 0x0A, 0x0E, 0x0F
CONSTANT = 0x1A  # The variable of all ones.
CONTINUE_STACK = 1 << 31
FAILED = 0x7FFF  # No group of this file: a lookup that finds nothing.
PALETTE_RECOLOUR_START = 775
# Where the eight shades of each of a company's two colours begin in the palette.
FIRST_COLOUR, SECOND_COLOUR = 0xC6, 0x50


def adjusts(
    *terms: tuple[int, int, int, int] | tuple[int, int, int, int, int],
) -> bytes:
    """Variable adjustments of an operation, a variable, a shift and a mask each, plus an
    optional parameter byte emitted before `shift | more` for variables 0x60..0x7F
    (newgrf_act2.cpp:395-405). The first one's operation is always an addition to zero and is
    not written."""
    encoded = b""
    for index, term in enumerate(terms):
        operation, variable, shift, mask = term[:4]
        more = 0x20 if index + 1 < len(terms) else 0
        encoded += bytes((operation,)) if index else b""
        if 0x60 <= variable <= 0x7F:
            param_byte = term[4] if len(term) == 5 else 0
            encoded += bytes((variable, param_byte, shift | more)) + dword(mask)
        else:
            encoded += bytes((variable, shift | more)) + dword(mask)
    return encoded


def choice(
    feature: int, setid: int, terms: bytes, groups: Mapping[int, int], default: int
) -> bytes:
    """A deterministic group of double words over the self scope."""
    return (
        bytes((2, feature, setid, 0x89))
        + terms
        + bytes((len(groups),))
        + b"".join(word(g) + dword(v) + dword(v) for v, g in groups.items())
        + word(default)
    )


Term = tuple[int, int, int, int] | tuple[int, int, int, int, int]


def _with_op(
    operation: int, spec: tuple[int, int, int] | tuple[int, int, int, int]
) -> Term:
    if len(spec) == 4:
        return (operation, spec[0], spec[1], spec[2], spec[3])
    return (operation, spec[0], spec[1], spec[2])


def hashed(
    feature: int,
    setid: int,
    variables: Sequence[tuple[int, int, int] | tuple[int, int, int, int]],
    groups: Sequence[int],
    error_group: int | None = None,
) -> bytes:
    """One of the groups, by every variable: h = h * 31 + variable, then h modulo their
    number, to which 31 must be prime. When `error_group` is given, an unreachable first
    range makes `error_group` (newgrf_act2.cpp:441) distinct from every valid hash output."""
    first, *others = variables
    terms: list[Term] = [_with_op(ADD, first)]
    for variable in others:
        terms += [(MUL, CONSTANT, 0, 31), _with_op(ADD, variable)]
    terms.append((UMOD, CONSTANT, 0, len(groups)))
    ranges: dict[int, int] = (
        {0xFFFFFFFF: error_group, **dict(enumerate(groups))}
        if error_group is not None
        else dict(enumerate(groups))
    )
    return choice(feature, setid, adjusts(*terms), ranges, groups[-1])


def result(feature: int, setid: int, sprite_set: int) -> bytes:
    """A group of one sprite set of the last Action 1."""
    return bytes((2, feature, setid, 1, 0)) + word(sprite_set)


@dataclass
class File:
    """The sprites of a file, in order."""

    actions: list[Sprite] = field(default_factory=list)
    drawn: int = 0
    company: bool = False

    def add(self, *actions: Sprite) -> None:
        self.actions += actions

    def sets(
        self,
        feature: int,
        count: int,
        sprites: int,
        at: tuple[int, int],
    ) -> None:
        """Action 1 with sets of blocks, no two of which look the same nearby: the colour
        goes through the palette from one block to the next, and the size has other periods.
        While `company` is set they have both colours of a company, which its colour maps
        replace."""
        self.add(bytes((1, feature, count, sprites)))
        for _ in range(count * sprites):
            n = self.drawn
            self.drawn += 1
            width, height = 4 + n % 11, 3 + n % 7
            if self.company:
                first, second = FIRST_COLOUR + n % 8, SECOND_COLOUR + n % 8
                self.add(Real(first, width, height, *at, other=second))
                continue
            # Colours of the palette's fixed part, without its company colours and the blue
            # of its transparent index.
            self.add(Real(1 + n * 7 % 0xC5, width, height, *at))

    def lookup(
        self,
        feature: int,
        variables: Sequence[tuple[int, int, int] | tuple[int, int, int, int]],
        sprites: int,
        at: tuple[int, int] = (-4, 8),
        first: int = 0,
    ) -> int:
        """Five sets of sprites, in groups from `first` on, and their choice by every
        variable; returns the choice's ID."""
        self.sets(feature, 5, sprites, at)
        self.add(*(result(feature, first + i, i) for i in range(5)))
        chosen = first + 5
        self.add(hashed(feature, chosen, variables, range(first, chosen)))
        return chosen

    def purchase_lookup(
        self,
        feature: int,
        variables: Sequence[tuple[int, int, int] | tuple[int, int, int, int]],
        sprites: int,
        at: tuple[int, int],
    ) -> int:
        """Six sets of sprites in groups 10..15: group 10 is the unavailable-variable error
        sprite (outside valid hash outputs 11..15) so dropping any supported purchase variable
        always changes the chosen sprite."""
        first = 10
        self.sets(feature, 6, sprites, at)
        self.add(*(result(feature, first + i, i) for i in range(6)))
        chosen = first + 6
        self.add(
            hashed(
                feature,
                chosen,
                variables,
                range(first + 1, chosen),
                error_group=first,
            )
        )
        return chosen


# RailTypeSpriteGroup and the number of sprites that the original draws of it. The fences take
# a number modulo that of the set, so theirs is not eight, the default's.
RAIL_GROUPS = {
    0: 16,  # RTSG_CURSORS
    1: 16,  # RTSG_OVERLAY
    2: 16,  # RTSG_GROUND
    3: 8,  # RTSG_TUNNEL
    4: 28,  # RTSG_WIRES
    5: 8,  # RTSG_PYLONS
    6: 12,  # RTSG_BRIDGE
    7: 10,  # RTSG_CROSSING
    8: 8,  # RTSG_DEPOT
    9: 5,  # RTSG_FENCES
    10: 8,  # RTSG_TUNNEL_PORTAL
    11: 16,  # RTSG_SIGNALS
    12: 16,  # RTSG_GROUND_COMPLETE
}
# RoadTypeSpriteGroup, likewise.
ROAD_GROUPS = {
    0: 12,  # ROTSG_CURSORS
    1: 19,  # ROTSG_OVERLAY
    2: 19,  # ROTSG_GROUND
    3: 4,  # ROTSG_TUNNEL
    4: 19,  # ROTSG_CATENARY_FRONT
    5: 19,  # ROTSG_CATENARY_BACK
    6: 6,  # ROTSG_BRIDGE
    8: 8,  # ROTSG_DEPOT
    10: 8,  # ROTSG_ROADSTOP
    11: 6,  # ROTSG_ONEWAY
}


WIRE_GROUPS = (4, 5)


def track_types(
    file: File,
    roads: Mapping[int, int] = ROAD_GROUPS,
    trams: Mapping[int, int] = ROAD_GROUPS,
) -> None:
    """The original's rail, electric rail and monorail types, its road and its tram type. The
    file's translation tables leave out electric rail and tram (0xFE of variable 0x45).
    Monorail has no ground group, so that its track is drawn whole."""
    file.add(
        change(GLOBAL, 0, 2, [(0x12, b"MONORAIL")]),
        change(GLOBAL, 0, 2, [(0x16, b"HWAYROAD")]),
        change(GLOBAL, 0, 1, [(0x17, b"TRAM")]),
    )
    for local, (label, groups) in enumerate(
        (
            (b"RAIL", RAIL_GROUPS),
            (b"ELRL", RAIL_GROUPS),
            (b"MONO", {g: RAIL_GROUPS[g] for g in (0, 8, 9, 10, 11)}),
        )
    ):
        track_type(file, RAILTYPES, local, label, groups)
    track_type(file, ROADTYPES, 0, b"ROAD", roads)
    file.add(grf_property(ROADTYPES, 0, 0x10, b"\x01"))  # With catenary.
    track_type(file, TRAMTYPES, 0, b"ELRL", trams)


def track_type(
    file: File, feature: int, local: int, label: bytes, groups: Mapping[int, int]
) -> None:
    file.add(grf_property(feature, local, 0x08, label))
    for group, sprites in groups.items():
        # The wires of a road have the colour of its owner.
        file.company = feature in (ROADTYPES, TRAMTYPES) and group in WIRE_GROUPS
        at = (-24 + group % 4 * 12, 4 + group % 3 * 6)
        chosen = file.lookup(feature, TYPE_VARIABLES, sprites, at)
        file.add(sprite_binding(feature, [local], [(group, chosen)], chosen))
    file.company = False


def canals(file: File) -> None:
    """Each canal feature. Those that a water tile draws have the sprite offset callback, which
    turns the tile's sprites by its variables; the slopes start with a flat sprite."""
    counts = {0: 5, 1: 24, 2: 24, 3: 1, 4: 4, 5: 5, 6: 60, 7: 5, 8: 1}
    offsets = 100
    callbacks = [0x8000 + offset for offset in range(3)]
    file.add(
        hashed(CANALS, offsets, (*CANAL_VARIABLES, CALLBACK_PARAMETER_1), callbacks)
    )
    for feature, sprites in counts.items():
        called = feature in (0, 1, 2, 5, 6)
        chosen = file.lookup(
            CANALS, CANAL_VARIABLES, sprites + 3 * called, (-20 + feature * 4, 6)
        )
        if called:
            is_callback = adjusts((ADD, 0x0C, 0, 0xFFFF))
            root = chosen + 1
            file.add(choice(CANALS, root, is_callback, {0x147: offsets}, chosen))
            file.add(grf_property(CANALS, feature, 0x08, b"\x01"))
            chosen = root
        if feature in (0, 5):
            file.add(grf_property(CANALS, feature, 0x09, b"\x01"))
        file.add(sprite_binding(CANALS, [feature], [], chosen))


# Engines by their local IDs, which are the original's: those of vehicles of the save, but for
# the last multihead engine and bus, which the purchase lists still show, and the plain
# helicopter, whose rotor has no sprites and which `vehicle_changes` makes of a stacked one.
SPRITE_PROPERTY = {TRAINS: 0x12, ROADVEHICLES: 0x0E, SHIPS: 0x08, AIRCRAFT: 0x08}
FLAGS_PROPERTY = {TRAINS: 0x27, ROADVEHICLES: 0x1C, SHIPS: 0x17, AIRCRAFT: 0x17}
SPRITE_STACK = 0x80
FIRST_ENGINE = {TRAINS: 0, ROADVEHICLES: 116, SHIPS: 204, AIRCRAFT: 215}
MULTIHEAD, HEAD, OVERRIDDEN_WAGON, LOADED_WAGON, FAILED_WAGON = 22, 26, 31, 57, 33
SOLD_MULTIHEAD = 25
SHORTENED_ENGINE = 24  # SH '40' (Electric): shortened 2 units -> length 6 (0.4 vs 0.3).
STACKED_BUS, TRUCK, SOLD_BUS = 2, 23, 3
FERRY, STACKED_SHIP = 3, 4
PLANE, HELICOPTER, STACKED_HELICOPTER, PLAIN_HELICOPTER = 9, 38, 39, 40
# What the callback for the colour map gives an engine: a map to which the company's colour is
# added (bit 14), one that is used as it is, and nothing, for an engine of two colours.
COLOUR_MAPS = {
    (ROADVEHICLES, TRUCK): 0x4000 | PALETTE_RECOLOUR_START + 1,
    (SHIPS, FERRY): PALETTE_RECOLOUR_START + 5,
    (TRAINS, MULTIHEAD): None,
}
CALLBACK_MASK_PROPERTY = {TRAINS: 0x1E, ROADVEHICLES: 0x17, SHIPS: 0x12}
COLOUR_MAPPING, USES_COLOUR_REMAP, USES_TWO_COLOURS = 0x2D, 1 << 6, 1 << 1
# Local engine IDs whose vehicles show a sprite of the file.
CUSTOM_ENGINES = {
    TRAINS: (
        *(MULTIHEAD, HEAD, OVERRIDDEN_WAGON, LOADED_WAGON, FAILED_WAGON),
        SOLD_MULTIHEAD,
    ),
    ROADVEHICLES: (STACKED_BUS, TRUCK, SOLD_BUS),
    SHIPS: (FERRY, STACKED_SHIP),
    AIRCRAFT: (PLANE, HELICOPTER, STACKED_HELICOPTER, PLAIN_HELICOPTER),
}


def stack(file: File, feature: int) -> int:
    """A stack of three sprites in four layers: the first and the last recoloured through
    register 0x100, the second empty, which must not end the stack."""
    layers = []
    for layer, (register, sets) in enumerate(
        (
            (CONTINUE_STACK | PALETTE_RECOLOUR_START + 3, 5),
            (CONTINUE_STACK, 0),
            (CONTINUE_STACK, 5),
            (PALETTE_RECOLOUR_START + 9, 5),
        )
    ):
        first = layer * 10
        target = FAILED
        if sets:
            at = (-9 + layer * 5, -12 + layer * 3)
            target = file.lookup(feature, VEHICLE_VARIABLES, 8, at, first=first)
        store = adjusts(
            (ADD, CONSTANT, 0, register),
            (STORE, CONSTANT, 0, 0x100),
            (RESULT, CONSTANT, 0, 0),
        )
        layers.append(first + 9)
        file.add(choice(feature, first + 9, store, {0: target}, target))
    chosen = 60
    by_layer = adjusts((ADD, 0x10, 8, 0xFF))
    file.add(
        choice(feature, chosen, by_layer, dict(enumerate(layers)), layers[-1]),
    )
    return chosen


def stacked(file: File, feature: int, local: int) -> None:
    """An engine whose sprites are a stack."""
    flags = bytes((SPRITE_STACK,))
    file.add(grf_property(feature, local, FLAGS_PROPERTY[feature], flags))
    file.add(sprite_binding(feature, [local], [], stack(file, feature)))


def colour_map(file: File, feature: int, local: int, sprites: int) -> int:
    """Give an engine the callback for its colour map, beside a group of its sprites. That
    group is no result of a callback, so that the callback fails with it."""
    colours = COLOUR_MAPS[feature, local]
    mask = bytes((USES_COLOUR_REMAP,))
    file.add(grf_property(feature, local, CALLBACK_MASK_PROPERTY[feature], mask))
    if colours is None:
        flags = bytes((USES_TWO_COLOURS,))
        file.add(grf_property(feature, local, FLAGS_PROPERTY[feature], flags))
        return sprites
    by_callback = adjusts((ADD, 0x0C, 0, 0xFFFF))
    root = sprites + 1
    groups = {COLOUR_MAPPING: 0x8000 | colours}
    file.add(choice(feature, root, by_callback, groups, sprites))
    return root


def vehicles(file: File) -> None:
    file.add(param(0x8E, 5))  # The height that train icons move down by.
    # Shorten SH '40' by 2 units (PROP_TRAIN_SHORTEN_FACTOR = 0x21) so its 6-unit consist
    # exercises CeilDiv(6 * 10, 16) = 4 (0.4) against truncation (0.3) in depots.
    file.add(grf_property(TRAINS, SHORTENED_ENGINE, 0x21, b"\x02"))
    for feature, engines in CUSTOM_ENGINES.items():
        for local in engines:
            file.add(grf_property(feature, local, SPRITE_PROPERTY[feature], b"\xfd"))
    # Eight directions, four, or three, which the direction is taken modulo.
    purchase_engines = {
        (TRAINS, SOLD_MULTIHEAD),
        (ROADVEHICLES, SOLD_BUS),
        (SHIPS, FERRY),
        (AIRCRAFT, PLANE),
    }
    for feature, local, sprites in (
        (TRAINS, MULTIHEAD, 8),
        (TRAINS, SOLD_MULTIHEAD, 8),
        (ROADVEHICLES, TRUCK, 3),
        (ROADVEHICLES, SOLD_BUS, 8),
        (SHIPS, FERRY, 4),
        (AIRCRAFT, PLANE, 8),
        (AIRCRAFT, PLAIN_HELICOPTER, 8),
    ):
        file.company = (feature, local) in COLOUR_MAPS
        chosen = file.lookup(feature, VEHICLE_VARIABLES, sprites, (-6, -9))
        cargoes: list[tuple[int, int]] = []
        if (feature, local) in purchase_engines:
            purchase = file.purchase_lookup(
                feature, PURCHASE_VARIABLES, sprites, (-6, -9)
            )
            if file.company:
                purchase = colour_map(file, feature, local, purchase)
            cargoes.append((0xFF, purchase))
        if file.company:
            chosen = colour_map(file, feature, local, chosen)
            file.company = False
        file.add(sprite_binding(feature, [local], cargoes, chosen))
    stacked(file, ROADVEHICLES, STACKED_BUS)
    stacked(file, SHIPS, STACKED_SHIP)
    # A lookup that finds nothing: the original's sprite is drawn.
    file.sets(TRAINS, 1, 1, (0, 0))
    file.add(choice(TRAINS, 0, adjusts((ADD, 0x10, 0, 0)), {0: FAILED}, FAILED))
    file.add(sprite_binding(TRAINS, [FAILED_WAGON], [], 0))
    # The wagon's own sprites, and those that the engine at its head gives it.
    chosen = file.lookup(TRAINS, VEHICLE_VARIABLES, 8, (-6, -9))
    file.add(sprite_binding(TRAINS, [OVERRIDDEN_WAGON], [], chosen))
    chosen = file.lookup(TRAINS, VEHICLE_VARIABLES, 8, (-6, -9))
    file.add(sprite_binding(TRAINS, [HEAD], [], chosen))
    chosen = file.lookup(TRAINS, VEHICLE_VARIABLES, 8, (-3, -14))
    file.add(sprite_binding(TRAINS, [OVERRIDDEN_WAGON], [], chosen, override=True))
    # Two loads, moving and at a station.
    file.sets(TRAINS, 4, 8, (-6, -9))
    file.add(bytes((2, TRAINS, 0, 2, 2)) + b"".join(map(word, range(4))))
    file.add(sprite_binding(TRAINS, [LOADED_WAGON], [], 0))
    # Rotors: an override of the helicopter by itself, which the engine of the last binding
    # gets. The stacked one's has a stack too.
    chosen = file.lookup(AIRCRAFT, VEHICLE_VARIABLES, 8, (-6, -9))
    file.add(sprite_binding(AIRCRAFT, [HELICOPTER], [], chosen))
    chosen = file.lookup(AIRCRAFT, VEHICLE_VARIABLES, 3, (-10, -16))
    file.add(sprite_binding(AIRCRAFT, [HELICOPTER], [], chosen, override=True))
    stacked(file, AIRCRAFT, STACKED_HELICOPTER)
    rotor = stack(file, AIRCRAFT)
    file.add(sprite_binding(AIRCRAFT, [STACKED_HELICOPTER], [], rotor, override=True))


def texts(first: int, *values: bytes) -> bytes:
    """Action 4: English texts of the file, from an ID on."""
    ends = b"".join(value + b"\0" for value in values)
    return bytes((4, 0x48, 0x81, len(values))) + word(first) + ends


PASSENGERS, COAL, MAIL, GOODS, WOOD = 0, 1, 2, 5, 7  # Cargoes of the temperate climate.
# CBID_AIRPORT_ADDITIONAL_TEXT and CBID_AIRPORT_LAYOUT_NAME.
ADDITIONAL_TEXT, LAYOUT_NAME = 0x155, 0x156


# Engines that the save's year still sells, and of which the save has no vehicle: the head of
# an articulated bus and its last part, and that of an articulated train. The parts of that
# train are two mail vans and a goods van. And the wagon of a loaded train.
ARTICULATED_BUS, MAIL_TRAILER = 39, 38
ARTICULATED_TRAIN, MAIL_VAN, GOODS_VAN, IRON_ORE_WAGON = 55, 58, 62, 35
REFIT_CAPACITY, ARTICULATED_ENGINE, CARGO_SUFFIX = 0x15, 0x16, 0x19
# The variables of a vehicle's own cargo and subtype.
CARGO_TYPE, CARGO_SUBTYPE = 0xB9, 0xF2


def articulated(file: File) -> None:
    """A train whose head has three more parts, too long for a line of its details. A bus of
    three parts, the first two of which carry passengers and the last one mail, and which can
    be refitted to two subtypes of its cargoes: the first has its text from the callback's
    result, the second from register 0x100 (0x40F) and no room in the last part, so that its
    details need a line less. The last part lacks the second for goods, which the list of
    refits then does not offer. A wagon has one text for every subtype, may be refitted to what
    fills that list, and by an order at a station."""
    file.add(
        texts(0xD020, b" (Lookup seats)", b" (Lookup berths)", b" (Lookup ore)"),
    )
    cargoes = 1 << PASSENGERS | 1 << MAIL | 1 << GOODS
    for local, cargo in ((ARTICULATED_BUS, PASSENGERS), (MAIL_TRAILER, MAIL)):
        file.add(
            grf_property(ROADVEHICLES, local, SPRITE_PROPERTY[ROADVEHICLES], b"\xfd"),
            grf_property(ROADVEHICLES, local, 0x10, bytes((cargo,))),
            grf_property(ROADVEHICLES, local, 0x16, dword(cargoes)),
            # The callbacks for the capacity, the parts and the subtype.
            grf_property(ROADVEHICLES, local, 0x17, b"\x38"),
        )
    file.add(
        grf_property(TRAINS, IRON_ORE_WAGON, 0x1E, b"\x20"),
        grf_property(
            TRAINS, IRON_ORE_WAGON, 0x1D, dword(0x7FF & ~(1 << GOODS | 1 << WOOD))
        ),
        grf_property(
            TRAINS, IRON_ORE_WAGON, 0x27, b"\x10"
        ),  # EngineMiscFlag::AutoRefit.
        grf_property(TRAINS, ARTICULATED_TRAIN, 0x13, b"\0"),  # Without a second head.
        grf_property(TRAINS, ARTICULATED_TRAIN, 0x1E, b"\x10"),
        # A part must be an engine that the file names. These need no callback.
        grf_property(TRAINS, MAIL_VAN, 0x1E, b"\0"),
        grf_property(TRAINS, GOODS_VAN, 0x1E, b"\0"),
    )
    part = adjusts((ADD, 0x10, 0, 0xFF))
    parts = {1: 0x8000 | ARTICULATED_BUS, 2: 0x8000 | MAIL_TRAILER}
    vans = {1: 0x8000 | MAIL_VAN, 2: 0x8000 | MAIL_VAN, 3: 0x8000 | GOODS_VAN}
    berths = adjusts(
        (ADD, CONSTANT, 0, 0xD021),
        (STORE, CONSTANT, 0, 0x100),
        (RESULT, CONSTANT, 0, 0),
    )
    subtype = adjusts((ADD, CARGO_SUBTYPE, 0, 0xFF))
    cargo = adjusts((ADD, CARGO_TYPE, 0, 0xFF))
    by_callback = adjusts((ADD, 0x0C, 0, 0xFFFF))
    sprites = file.lookup(ROADVEHICLES, VEHICLE_VARIABLES, 8, (-6, -9))
    file.add(
        choice(ROADVEHICLES, 20, part, parts, 0xFFFF),
        choice(ROADVEHICLES, 21, berths, {0: 0x840F}, 0x840F),
        choice(ROADVEHICLES, 22, subtype, {0: 0x8020, 1: 21}, 0x8400),
        choice(
            ROADVEHICLES,
            23,
            by_callback,
            {ARTICULATED_ENGINE: 20, CARGO_SUFFIX: 22},
            sprites,
        ),
        sprite_binding(ROADVEHICLES, [ARTICULATED_BUS], [], 23),
        choice(ROADVEHICLES, 28, subtype, {1: 0x8002}, FAILED),
        choice(ROADVEHICLES, 29, subtype, {1: 0x8000}, FAILED),
        choice(ROADVEHICLES, 24, cargo, {PASSENGERS: 28, MAIL: 29}, FAILED),
        choice(ROADVEHICLES, 26, subtype, {0: 0x8020}, 0x8400),
        choice(ROADVEHICLES, 27, cargo, {GOODS: 26}, 22),
        choice(
            ROADVEHICLES,
            25,
            by_callback,
            {REFIT_CAPACITY: 24, CARGO_SUFFIX: 27},
            sprites,
        ),
        sprite_binding(ROADVEHICLES, [MAIL_TRAILER], [], 25),
        choice(TRAINS, 0, by_callback, {CARGO_SUFFIX: 0x8022}, FAILED),
        sprite_binding(TRAINS, [IRON_ORE_WAGON], [], 0),
        choice(TRAINS, 0, part, vans, 0xFFFF),
        choice(TRAINS, 1, by_callback, {ARTICULATED_ENGINE: 0}, FAILED),
        sprite_binding(TRAINS, [ARTICULATED_TRAIN], [], 1),
    )


def airport(file: File) -> None:
    """An airport of the original's large class with two layouts, a preview sprite for each, a
    layout name that a callback gives by its number, and an additional text that one gives by
    register 0x100 (0x40F). It is not built, so one tile is enough of a layout."""
    layouts = b"".join(bytes((turn, 0, 0, 5, 0, 0x80)) for turn in (0, 2))
    file.add(
        texts(
            0xD000, b"Lookup name", b"Lookup layout", b"Lookup text", b"Lookup airport"
        ),
        grf_property(AIRPORTS, 0, 0x08, b"\x01"),
        grf_property(AIRPORTS, 0, 0x0A, b"\x02" + dword(len(layouts)) + layouts),
        grf_property(AIRPORTS, 0, 0x10, word(0xD003)),
    )
    preview = file.lookup(AIRPORTS, (CALLBACK_PARAMETER_1, (0x40, 0, 0xFF)), 1, (0, 0))
    additional = adjusts(
        (ADD, CONSTANT, 0, 0xD002),
        (STORE, CONSTANT, 0, 0x100),
        (RESULT, CONSTANT, 0, 0),
    )
    by_callback = adjusts((ADD, 0x0C, 0, 0xFFFF))
    root = {ADDITIONAL_TEXT: 20, LAYOUT_NAME: 0x8001}
    file.add(
        choice(AIRPORTS, 20, additional, {0: 0x840F}, 0x840F),
        choice(AIRPORTS, 21, by_callback, root, preview),
        sprite_binding(AIRPORTS, [0], [(0xFF, 21)], 21),
    )


def station(file: File) -> None:
    """A station in a class of its own, with the original's tile layouts, whose ground sprite
    is looked up by itself, and with foundations of its own. Variable 0x10 tells the three
    lookups apart; a foundation adds register 0x100."""
    file.add(
        texts(0xD010, b"Lookup class", b"Lookup station"),
        grf_property(STATIONS, 0, 0x08, b"NL47"),
        grf_property(STATIONS, 0, 0x09, bytes((8,)) + station_layouts()),
        # Separate ground sprites and foundations of its own.
        grf_property(STATIONS, 0, 0x13, b"\x09"),
        grf_property(STATIONS, 0, 0x1C, word(0xD011)),
        grf_property(STATIONS, 0, 0x1D, word(0xD010)),
    )
    # The purchase list asks without a station, whose groups are of another cargo type.
    bought = file.lookup(STATIONS, STATION_VARIABLES, 12, (-10, -4))
    built = file.lookup(STATIONS, STATION_VARIABLES, 12, (-10, -4), first=10)
    foundation = file.lookup(STATIONS, STATION_VARIABLES, 12, (-16, 2), first=20)
    offset = adjusts(
        (ADD, CONSTANT, 0, 2),
        (STORE, CONSTANT, 0, 0x100),
        (RESULT, CONSTANT, 0, 0),
    )
    by_lookup = adjusts((ADD, 0x10, 0, 0xFF))
    file.add(
        choice(STATIONS, 30, offset, {0: foundation}, foundation),
        choice(STATIONS, 31, by_lookup, {2: 30}, built),
        sprite_binding(STATIONS, [0], [(0xFF, bought)], 31),
    )


def station_layouts() -> bytes:
    """Eight layouts of a ground sprite and one building, both of the file: bit 15 of the
    colour says so of a ground sprite, and the opposite of a building."""
    layouts = b""
    for tile in range(8):
        layouts += word(0x42D + tile % 2) + word(0x8000)
        layouts += bytes((0, 0, 0, 16, 5, 2)) + word(0x42D + 2 + tile) + word(0)
        layouts += b"\x80"
    return layouts


def cargo_icons(file: File) -> None:
    """Coal has an icon of the file, larger than any other, and mail asks for one that no group
    gives, so that it gets the icon of goods."""
    for cargo in (COAL, MAIL):
        file.add(change(CARGOES, cargo, 1, [(0x0E, word(0xFFFF))]))
    file.add(bytes((1, CARGOES, 1, 1)), Real(0x2F, 24, 13))
    file.add(result(CARGOES, 0, 0), sprite_binding(CARGOES, [COAL], [], 0))


# Badges, by their local IDs: each class, then its members. The labels sort the classes in
# another order than the file does.
BADGE_LABELS = (
    *(b"power", b"power/diesel", b"power/electric"),
    *(b"make", b"make/lookup", b"make/other"),
    *(b"era", b"era/old", b"era/new"),
)
POWER, DIESEL, ELECTRIC, MAKE, LOOKUP, OTHER, ERA, OLD, NEW = range(len(BADGE_LABELS))
COMPANY_COLOURED = 1 << 3  # BadgeFlag::UseCompanyColour.
# What a purchase list shows of an engine, by local IDs that the save's year sells and of which
# it has no vehicle: the property that names the engine whose variant one is, that of its
# badges, and those of what it can be refitted to and for how much.
VARIANT_PROPERTY = {TRAINS: 0x2F, ROADVEHICLES: 0x26, SHIPS: 0x20, AIRCRAFT: 0x20}
BADGE_PROPERTY = {TRAINS: 0x33, ROADVEHICLES: 0x2A, SHIPS: 0x26, AIRCRAFT: 0x24}
REFIT_MASK_PROPERTY = {TRAINS: 0x1D, ROADVEHICLES: 0x16, SHIPS: 0x11}
REFIT_COST_PROPERTY = {TRAINS: 0x1C, ROADVEHICLES: 0x1A, SHIPS: 0x13, AIRCRAFT: 0x15}
ELECTRIC_ENGINE, DIESEL_UNIT = 24, 12
COAL_WAGON, OIL_WAGON, WOOD_WAGON = 29, 30, 34
MAIL_WAGON, POWERED_WAGON, ARMOURED_WAGON = 28, 36, 37
COAL_LORRY, LATER_COAL_LORRY = 8, 9
OIL_SHIP, CARGO_SHIP = 1, 8
JET, LONGER_JET, SHORT_RANGE_JET = 16, 14, 20
PURCHASE_TEXT, MODIFY_PROPERTY, ENGINE_NAME = 0x23, 0x36, 0x161  # CBID_VEHICLE_*.
# Where the running costs of steam engines are in the original's table of prices.
STEAM_RUNNING_COST = 0x4C30


def badges(file: File) -> None:
    """Three classes of two badges, each badge with a sprite. Those of one class have the
    colours of a company."""
    file.add(
        change(
            GLOBAL,
            0,
            len(BADGE_LABELS),
            [(0x18, b"".join(label + b"\0" for label in BADGE_LABELS))],
        )
    )
    for local, label in enumerate(BADGE_LABELS):
        name = label.rpartition(b"/")[2].capitalize()
        file.add(
            grf_property(BADGES, local, 0x08, label + b"\0"),
            bytes((4, BADGES, 1, 1, local)) + name + b"\0",
        )
        if b"/" not in label:
            continue
        file.company = label.startswith(b"make/")
        if file.company:
            file.add(grf_property(BADGES, local, 0x09, dword(COMPANY_COLOURED)))
        file.sets(BADGES, 1, 1, (0, 0))
        file.company = False
        file.add(result(BADGES, 0, 0), sprite_binding(BADGES, [local], [], 0))


def with_badges(file: File, feature: int, local: int, *worn: int) -> None:
    listed = word(len(worn)) + b"".join(map(word, worn))
    file.add(grf_property(feature, local, BADGE_PROPERTY[feature], listed))


def variant(file: File, feature: int, local: int, parent: int) -> None:
    file.add(grf_property(feature, local, VARIANT_PROPERTY[feature], word(parent)))


def answers(file: File, feature: int, local: int, text: int, cost: int) -> None:
    """Callbacks for an additional text, by its number or, from 0xD000 on, by register 0x100
    (0x40F), and for the factor of the engine's price."""
    price = {TRAINS: 0x17, ROADVEHICLES: 0x11, SHIPS: 0x0A, AIRCRAFT: 0x0B}[feature]
    in_register = adjusts(
        (ADD, CONSTANT, 0, text),
        (STORE, CONSTANT, 0, 0x100),
        (RESULT, CONSTANT, 0, 0),
    )
    by_callback = adjusts((ADD, 0x0C, 0, 0xFFFF))
    shown = 0 if text >= 0xD000 else 0x8000 | text
    file.add(
        choice(feature, 0, in_register, {0: 0x840F}, 0x840F),
        choice(
            feature, 1, adjusts((ADD, 0x10, 0, 0xFF)), {price: 0x8000 | cost}, FAILED
        ),
        choice(
            feature, 2, by_callback, {PURCHASE_TEXT: shown, MODIFY_PROPERTY: 1}, FAILED
        ),
        sprite_binding(feature, [local], [], 2),
    )


def named_by_context(file: File, local: int, names: Mapping[int, int]) -> None:
    """The callback for the name of a train's engine or wagon: a text for each
    `EngineNameContext`, and elsewhere its own name."""
    file.add(grf_property(TRAINS, local, 0x31, b"\x01"))  # VehicleCallbackMask::Name.
    for setid, text in enumerate(names.values()):
        in_register = adjusts(
            (ADD, CONSTANT, 0, text),
            (STORE, CONSTANT, 0, 0x100),
            (RESULT, CONSTANT, 0, 0),
        )
        file.add(choice(TRAINS, setid, in_register, {0: 0x840F}, 0x840F))
    by_context, root = len(names), len(names) + 1
    context, callback = adjusts((ADD, 0x10, 0, 0xFF)), adjusts((ADD, 0x0C, 0, 0xFFFF))
    texts_by_context = {name: setid for setid, name in enumerate(names)}
    file.add(
        choice(TRAINS, by_context, context, texts_by_context, FAILED),
        choice(TRAINS, root, callback, {ENGINE_NAME: by_context}, FAILED),
        sprite_binding(TRAINS, [local], [], root),
    )


def purchase_lists(file: File) -> None:
    """What the lists of engines and their details show: groups of variants, one inside
    another, badges in three classes, additional texts, prices by a callback, a ship that is
    slower on canals, an engine that gives its wagons power, a wagon with power of its own, and
    wagons that cost money to run, and two planes with a range."""
    badges(file)
    file.add(
        texts(0xD030, b"Quiet inside", b"Smells of oil", b"Tows a boat", b"Has wings"),
        texts(0xD034, b"Timber", b"Timber on sale"),
    )
    file.add(
        grf_property(TRAINS, ELECTRIC_ENGINE, 0x1B, word(250)),
        grf_property(TRAINS, ELECTRIC_ENGINE, 0x23, b"\x03"),
        grf_property(TRAINS, POWERED_WAGON, 0x0B, word(100)),
        *(
            action
            for local, cost in ((MAIL_WAGON, 40), (ARMOURED_WAGON, 90))
            for action in (
                grf_property(TRAINS, local, 0x0E, dword(STEAM_RUNNING_COST)),
                grf_property(TRAINS, local, 0x0D, bytes((cost,))),
            )
        ),
        grf_property(SHIPS, CARGO_SHIP, 0x15, b"\x80"),  # Half as fast on canals.
        grf_property(SHIPS, OIL_SHIP, 0x09, b"\x01"),  # Refittable.
        grf_property(AIRCRAFT, JET, 0x1F, word(300)),  # The range in tiles.
        grf_property(AIRCRAFT, LONGER_JET, 0x1F, word(450)),
        grf_property(AIRCRAFT, SHORT_RANGE_JET, 0x1F, word(80)),
    )
    variant(file, TRAINS, DIESEL_UNIT, ELECTRIC_ENGINE)
    # ExtraEngineFlag::JoinPreview: whoever accepts an offer of the other gets this one too.
    file.add(grf_property(TRAINS, DIESEL_UNIT, 0x30, dword(1 << 2)))
    variant(file, TRAINS, OIL_WAGON, COAL_WAGON)
    variant(file, TRAINS, WOOD_WAGON, OIL_WAGON)
    variant(file, ROADVEHICLES, LATER_COAL_LORRY, COAL_LORRY)
    for feature, local in (
        (TRAINS, COAL_WAGON),
        (TRAINS, DIESEL_UNIT),
        (ROADVEHICLES, COAL_LORRY),
        (SHIPS, OIL_SHIP),
        (SHIPS, CARGO_SHIP),
    ):
        cargoes = dword(1 << COAL | 1 << MAIL | 1 << GOODS)
        file.add(
            grf_property(feature, local, REFIT_MASK_PROPERTY[feature], cargoes),
            grf_property(feature, local, REFIT_COST_PROPERTY[feature], b"\x60"),
        )
    file.add(grf_property(AIRCRAFT, JET, REFIT_COST_PROPERTY[AIRCRAFT], b"\x60"))
    with_badges(file, TRAINS, ELECTRIC_ENGINE, ELECTRIC, LOOKUP, NEW)
    with_badges(file, TRAINS, DIESEL_UNIT, DIESEL, ELECTRIC, OTHER)
    with_badges(file, TRAINS, COAL_WAGON, OTHER, OLD)
    with_badges(file, TRAINS, WOOD_WAGON, LOOKUP)
    with_badges(file, ROADVEHICLES, COAL_LORRY, DIESEL, LOOKUP)
    with_badges(file, SHIPS, CARGO_SHIP, DIESEL, OLD)
    with_badges(file, AIRCRAFT, JET, OTHER, NEW)
    answers(file, TRAINS, ELECTRIC_ENGINE, 0x30, 60)
    answers(file, TRAINS, OIL_WAGON, 0xD031, 90)
    # EngineNameContext::Generic, which the box for a new name shows, and PurchaseList.
    named_by_context(file, WOOD_WAGON, {0x00: 0xD034, 0x20: 0xD035})
    answers(file, ROADVEHICLES, COAL_LORRY, 0x31, 200)
    answers(file, SHIPS, CARGO_SHIP, 0xD032, 240)
    answers(file, AIRCRAFT, JET, 0xD033, 10)


def lookups() -> bytes:
    """The file of the first two scenarios."""
    file = File([info(GRFID)])
    track_types(file)
    canals(file)
    vehicles(file)
    airport(file)
    station(file)
    cargo_icons(file)
    articulated(file)
    purchase_lists(file)
    return grf(file.actions, 2)


def md5sum(contents: bytes) -> bytes:
    """`CalcGRFMD5Sum`: of the header and the data section of a version 2 container."""
    end = 14 + struct.unpack_from("<I", contents, 10)[0]
    return hashlib.md5(contents[:end], usedforsecurity=False).digest()


CUSTOM, CUSTOM_REVERSED = 0xFD, 0xFE  # CUSTOM_VEHICLE_SPRITENUM and its reversed one.
SHADOW, ROTOR = 4, 6
FLIPPED = 1 << 4  # VehicleRailFlag::Flipped.
CRASHED = 1 << 7  # VehState::Crashed.


def paths(row: core.Row) -> dict[str, str]:
    """The path of each member of a vehicle, by its own name."""
    return {path.rsplit("/", 1)[-1]: path for path in row}


def changes_of_first(feature: int, local: int, row: core.Row) -> dict[str, int]:
    """What only the first vehicle of an engine gets."""
    if (feature, local) == (TRAINS, OVERRIDDEN_WAGON):
        return {"train[0]/flags": row["train[0]/flags"] ^ FLIPPED}
    if (feature, local) == (ROADVEHICLES, STACKED_BUS):
        status = paths(row)["vehstatus"]
        return {status: row[status] | CRASHED}
    return {}


def vehicle_changes(chunks: core.Chunks) -> dict[int, dict[str, int]]:
    """Every vehicle of CUSTOM_ENGINES shows custom sprites. The rear head and one lorry show
    reversed ones, one wagon is flipped, one stacked helicopter becomes a plain one, and one
    stacked bus has crashed, so that it ignores the colours of its sprites."""
    changes: dict[int, dict[str, int]] = {}
    seen: set[tuple[int, int]] = set()
    rows = core.rows(chunks)
    plain: list[int] = []  # The parts of the plain helicopter.
    for index, row in rows.items():
        found = paths(row)
        if "engine_type" not in found:
            continue
        feature = row["type"]
        local = row[found["engine_type"]] - FIRST_ENGINE[feature]
        if local not in CUSTOM_ENGINES[feature]:
            continue
        change = changes.setdefault(index, {})
        if feature == AIRCRAFT and row[found["subtype"]] in (SHADOW, ROTOR):
            continue
        first = (feature, local) not in seen
        if (feature, local) == (AIRCRAFT, STACKED_HELICOPTER) and first:
            part = index
            while part >= 0:  # A saved link is an index plus one.
                plain.append(part)
                part = rows[part][paths(rows[part])["next"]] - 1
        seen.add((feature, local))
        lorry = feature == ROADVEHICLES and local == TRUCK and first
        rear = feature == TRAINS and local == MULTIHEAD and row[found["spritenum"]] % 2
        change[found["spritenum"]] = CUSTOM_REVERSED if rear or lorry else CUSTOM
        if first:
            change.update(changes_of_first(feature, local, row))
    for part in plain:
        path = paths(rows[part])["engine_type"]
        changes[part][path] = FIRST_ENGINE[AIRCRAFT] + PLAIN_HELICOPTER
    kinds = {feature for feature, _ in seen}
    if kinds != set(CUSTOM_ENGINES) or len(plain) != 3:
        raise RuntimeError(
            f"the save has vehicles of types {kinds}, plain ones {plain}"
        )
    return {index: change for index, change in changes.items() if change}


def lookup_save(save: Path, folder: Path) -> Path:
    """The save as if it had been played with the file."""
    chunks = core.read_save(save)
    patched = folder / "patched.sav"
    core.patch(save, patched, {"VEHS": vehicle_changes(chunks)})
    contents = lookups()
    row = savegame.NewGRFRow(FILENAME, GRFID, md5sum(contents))
    target = folder / "lookups.sav"
    target.write_bytes(savegame.set_newgrfs(patched.read_bytes(), [row]))
    return target


def install_lookups(run_dir: Path) -> None:
    install_file(run_dir, FILENAME, lookups())


def install_file(run_dir: Path, filename: str, contents: bytes) -> None:
    for personal in community_ai.PERSONAL_FOLDERS:
        target = run_dir / personal / "newgrf"
        target.mkdir(parents=True, exist_ok=True)
        (target / filename).write_bytes(contents)


def scenarios(soak: bool) -> list[Scenario]:
    drawn = drawing.scenarios(soak)[0]
    return [
        {**drawn, "name": NAME, "save": str(SAVE)},
        {**drawn, "name": WORLD, "save": str(community_ai.grown_save(GROWN))},
    ]


def install(scenario: Scenario, run_dir: Path) -> None:
    if scenario["name"] == NAME:
        install_lookups(run_dir)
    else:
        # The save's scripts too, whose absence would replace them. Both games are paused.
        community_ai.install_content(world_specs.WORLDS[GROWN].content, run_dir)


def game_args(scenario: Scenario) -> list[str]:
    return [*drawing.arguments(BLITTERS[scenario["name"]]), "-d", "grf=1"]


def game_environment(scenario: Scenario) -> dict[str, str]:
    return drawing.game_environment(scenario)


def prepare(scenario: Scenario, job: core.Job, result: dict[str, Any]) -> Scenario:
    if scenario["name"] == WORLD:
        world_specs.verify_grown_save(GROWN)
    save = drawing.comparable_save(scenario, job)
    if scenario["name"] == NAME:
        save = lookup_save(save, save.parent)
    return dict(scenario, save=str(save))


def check_loaded(run: Mapping[str, Any]) -> None:
    """A game without the save's files draws the original's sprites in both roles."""
    missing = [line for line in run["log"] if "NewGRF" in line and "not found" in line]
    if missing:
        raise RuntimeError(f"{run['dir']}: {missing[0]}")


def check(
    scenario: Scenario,
    run: dict[str, Any],
    mode: str,
    role: str,
    result: dict[str, Any],
) -> None:
    check_loaded(run)
    drawing.check_images(run, mode, role, result, BLITTERS[scenario["name"]])
