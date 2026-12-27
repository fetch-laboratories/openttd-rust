"""The badges of the `gui-badge-*` scenarios (`gui.py`, #1513).

The first-party file `badges()` defines classes of badges and gives them to trains, stations, an
industry and the original's own rail, road and tram types. Between them they reach each rule of
the lists, the filters and the columns: a badge without a sprite, a sprite wider than the largest
column, one that depends on the date of what wears it, the colours of a company, the flags of a
list of names, and a class without a name.
"""

from collections.abc import Mapping, Sequence
from pathlib import Path

from . import savegame
from .newgrf_drawing import (
    GLOBAL,
    RAILTYPES,
    ROADTYPES,
    ROADVEHICLES,
    STATIONS,
    TRAINS,
    TRAMTYPES,
    File,
    hashed,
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

GRFID = b"BD13"
FILENAME = "newgrf-badges.grf"

INDUSTRIES, BADGES = 10, 21  # GrfSpecFeature.
# The badge list property of each feature.
LIST = {
    **{TRAINS: 0x33, STATIONS: 0x1F, INDUSTRIES: 0x29},
    **{RAILTYPES: 0x1E, ROADTYPES: 0x1E, TRAMTYPES: 0x1E},
}
# BadgeFlag.
STOP, FIRST_ONLY, COMPANY_COLOURED, SKIP = 1 << 1, 1 << 2, 1 << 3, 1 << 4
RAIL_HIDDEN, ROAD_HIDDEN = 1 << 2, 1 << 3  # RailTypeFlag, RoadTypeFlag.
FIRST_COLOUR = 0xC6  # Of a company's own colour in the palette.
INTRODUCTION = (0x40, 0, 0xFFFFFFFF)  # The date of what wears the badge.

# Label, name, flags. A class stands before its badges, and the labels sort the classes in
# another order than their numbers do.
BADGE_ROWS: tuple[tuple[bytes, bytes, int], ...] = (
    (b"power", b"Power", 0),
    (b"power/diesel", b"Diesel", 0),
    (b"power/electric", b"Electric", 0),
    (b"power/battery", b"Battery", 0),
    (b"era", b"Era", 0),
    (b"era/old", b"Old", COMPANY_COLOURED),
    (b"era/new", b"New", COMPANY_COLOURED),
    (b"maker", b"Maker", 0),
    (b"maker/wide", b"Wide", 0),
    (b"maker/plain", b"Plain", 0),
    # A class that has no sprite, for the names alone.
    (b"notes", b"Notes", 0),
    (b"notes/skipped", b"Skipped", SKIP),
    (b"notes/first", b"First", FIRST_ONLY),
    (b"notes/last", b"Last", STOP),
    (b"notes/other", b"Other", 0),
    # A class that has no name.
    (b"blank", b"", 0),
    (b"blank/named", b"Named", 0),
)
IDS = {label.decode(): local for local, (label, _, _) in enumerate(BADGE_ROWS)}
# What is on sale in the save's year.
ELECTRIC_ENGINE, DIESEL_UNIT, COAL_WAGON, WOOD_WAGON = 24, 12, 29, 34
COAL_LORRY = 8
# What wears which badges, in this order, by feature and local ID.
WORN: Mapping[tuple[int, int], Sequence[str]] = {
    (TRAINS, ELECTRIC_ENGINE): (
        *("power/electric", "power/battery", "era/new", "maker/wide"),
        *("notes/skipped", "notes/first", "notes/other", "notes/last"),
    ),
    (TRAINS, DIESEL_UNIT): ("era/new", "power/diesel", "maker/plain", "blank/named"),
    (TRAINS, COAL_WAGON): (
        *("era/old", "maker/plain", "maker/wide"),
        *("notes/other", "notes/first", "notes/last", "notes/skipped"),
    ),
    (TRAINS, WOOD_WAGON): ("maker/wide", "notes/last", "notes/other"),
    (STATIONS, 0): ("power/electric", "notes/skipped"),
    (STATIONS, 1): ("power/diesel", "notes/first", "notes/other"),
    (STATIONS, 2): ("notes/other", "notes/first"),
    (INDUSTRIES, 0): ("era/old", "maker/wide", "notes/last", "notes/other"),
    (RAILTYPES, 0): ("power/diesel", "maker/wide"),
    (RAILTYPES, 1): ("power/electric", "maker/plain"),
    (RAILTYPES, 2): ("power/battery",),
    (ROADTYPES, 0): ("power/battery", "era/old"),
    (TRAMTYPES, 0): ("power/electric", "maker/wide"),
}


def looks(file: File) -> None:
    """A sprite for each badge but those of the notes, the plain maker and the class without a
    name. An electric one's is chosen by the date of what wears it, and is another for trains."""
    shapes = {
        "power/diesel": Real(0x2F, 9, 8),
        "power/battery": Real(0x60, 7, 11),
        "era/old": Real(FIRST_COLOUR, 12, 6),
        "era/new": Real(FIRST_COLOUR + 5, 6, 10),
        "maker/wide": Real(0x9A, 40, 9, other=0x20),
    }
    for label, shape in shapes.items():
        file.add(bytes((1, BADGES, 1, 1)), shape, result(BADGES, 0, 0))
        file.add(sprite_binding(BADGES, [IDS[label]], [], 0))
    # Enough of them that no two rail types share one.
    file.add(bytes((1, BADGES, 7, 1)))
    file.add(*(Real(0x10 + 9 * n, 10 + n, 12 - n) for n in range(7)))
    file.add(*(result(BADGES, n, n) for n in range(7)))
    file.add(hashed(BADGES, 7, [INTRODUCTION], range(6)))
    file.add(sprite_binding(BADGES, [IDS["power/electric"]], [(TRAINS, 6)], 7))


def stations(file: File) -> None:
    """Three stations in a class of their own, drawn like the original's."""
    names = (b"Badge platforms", b"First platform", b"Second platform", b"Third one")
    file.add(texts(0xD000, *names))
    file.add(bytes((1, STATIONS, 1, 1)), Real(0x50, 8, 8), result(STATIONS, 0, 0))
    for local in range(3):
        file.add(
            grf_property(STATIONS, local, 0x08, b"BDGS"),
            grf_property(STATIONS, local, 0x1C, word(0xD001 + local)),
            grf_property(STATIONS, local, 0x1D, word(0xD000)),
        )
    file.add(sprite_binding(STATIONS, [0, 1, 2], [], 0))


def track_types(file: File) -> None:
    """The original's types that wear badges. Two have a speed limit, that of the road in half
    units. Monorail and the only tram type are hidden: the construction lists leave them out, so
    that the scenario editor has none to offer for trams, and the replacement lists do not."""
    for feature, local, label, speed, hidden in (
        (RAILTYPES, 0, b"RAIL", 161, 0),
        (RAILTYPES, 1, b"ELRL", 0, 0),
        (RAILTYPES, 2, b"MONO", 0, RAIL_HIDDEN),
        (ROADTYPES, 0, b"ROAD", 101, 0),
        (TRAMTYPES, 0, b"ELRL", 0, ROAD_HIDDEN),
    ):
        file.add(
            grf_property(feature, local, 0x08, label),
            grf_property(feature, local, 0x14, word(speed)),
        )
        if hidden:
            file.add(grf_property(feature, local, 0x10, bytes((hidden,))))


def badges() -> bytes:
    file = File([info(GRFID)])
    table = b"".join(label + b"\0" for label, _, _ in BADGE_ROWS)
    file.add(change(GLOBAL, 0, len(BADGE_ROWS), [(0x18, table)]))
    file.add(change(GLOBAL, 0, 3, [(0x12, b"RAILELRLMONO")]))
    file.add(change(BADGES, 0, len(BADGE_ROWS), [(0x08, table)]))
    for local, (_, name, flags) in enumerate(BADGE_ROWS):
        file.add(grf_property(BADGES, local, 0x09, dword(flags)))
        if name:
            file.add(bytes((4, BADGES, 0x7F, 1, local)) + name + b"\0")
    looks(file)
    stations(file)
    file.add(grf_property(INDUSTRIES, 0, 0x08, b"\1"))  # A power station of its own.
    # A lorry that the save has none of becomes a tram, without which there are no tramways.
    file.add(grf_property(ROADVEHICLES, COAL_LORRY, 0x1C, b"\1"))
    track_types(file)
    for (feature, local), worn in WORN.items():
        listed = word(len(worn)) + b"".join(word(IDS[label]) for label in worn)
        file.add(grf_property(feature, local, LIST[feature], listed))
    return grf(file.actions, 2)


def badge_save(save: Path, folder: Path) -> Path:
    """The save as if it had been played with the file."""
    row = savegame.NewGRFRow(FILENAME, GRFID, md5sum(badges()))
    target = folder / "badges.sav"
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), [row]))
    return target


def install_badges(run_dir: Path) -> None:
    install_file(run_dir, FILENAME, badges())
