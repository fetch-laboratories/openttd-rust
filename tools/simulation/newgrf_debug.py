"""First-party NewGRF and save patcher for the NewGRF debug GUI scenarios (`gui.py`, #1518).

Defines one compact container-v2 NewGRF (`debug_grf()`) that gives `padhattan-ridge-2016.sav`
an inspectable entity for every reachable `NewGRFInspectWindow` feature:
- Articulated monorail train (14 parts, overflowing `WID_NGRFI_VEH_CHAIN`) and articulated bus
  (3 parts) with masked and unmasked callbacks and badges (including an invalid UTF-8 byte in a
  badge label to exercise `StrMakeValid`).
- Ship and aircraft engines (`_newgrf_inspect_desc` with `WID_NGRFI_PARENT` enabled).
- Factory industry (producing Goods and accepting Livestock/Grain/Steel, plus `N/A` slots) and
  its tile, with persistent storage (`PSAC[0]`), badges, properties, and masked callbacks.
- Metropolitan airport and its tile, with persistent storage (`PSAC[1]`), badges, and callbacks.
- Station tile, road stop tile, house tile, object tile, rail type (`MONO`), and road type
  (`ROAD`), each with badges.
"""

import struct
from pathlib import Path
from typing import Literal

from . import core, drawn_houses, savegame
from .newgrf_drawing import (
    ADD,
    AIRCRAFT,
    AIRPORTS,
    ARTICULATED_BUS,
    ARTICULATED_TRAIN,
    BADGES,
    FAILED,
    GLOBAL,
    MAIL_TRAILER,
    MAIL_VAN,
    RAILTYPES,
    ROADTYPES,
    ROADVEHICLES,
    SHIPS,
    STATIONS,
    TRAINS,
    File,
    adjusts,
    choice,
    install_file,
    md5sum,
    result,
    texts,
)
from .newgrf_loading import Real, change, grf, grf_property, info, sprite_binding, word
from .newgrf_pickers import HOUSES, OBJECTS, ROAD_STOPS, badge_list, tile

GRFID = b"ND18"
FILENAME = "newgrf-debug.grf"
Mode = Literal["inspect", "aligner"]

INDUSTRYTILES, INDUSTRIES, AIRPORTTILES = 9, 10, 17  # GrfSpecFeature.

# Savegame ID offsets for custom NewGRF types.
NEW_OBJECT_OFFSET = 5
NEW_AIRPORT_OFFSET = 10
NEW_INDUSTRY_OFFSET = 37
NEW_AIRPORTTILE_OFFSET = 74
NEW_HOUSE_OFFSET = 110
NEW_INDUSTRYTILE_OFFSET = 175

# Existing entities in `padhattan-ridge-2016.sav` (`newgrf_drawing.SAVE`) patched to use this GRF.
MAP_WIDTH = 128
FACTORY_INDUSTRY = (
    5  # INDY[5], Factory (type 6), produces Goods, accepts Livestock/Grain/Steel.
)
FACTORY_TILE = 71 * MAP_WIDTH + 70  # (70, 71), m5 = 39
AIRPORT_STATION = 14  # STNN[14], Metropolitan (type 3)
AIRPORT_TILE = 14 * MAP_WIDTH + 103  # (103, 14), m5 = 1 (away from station sign)
TRAIN_STATION = 30  # STNN[30], has rail tile (110, 7) and bus stop (111, 8)
STATION_TILE = 7 * MAP_WIDTH + 110  # (110, 7)
ROAD_STOP_TILE = 8 * MAP_WIDTH + 111  # (111, 8)
HOUSE_TILE = 7 * MAP_WIDTH + 114  # (114, 7), clean house type 6
OBJECT_INDEX = 3  # OBJS[3] at (81, 6), transmitter

# Existing ship and aircraft engine local IDs in `padhattan-ridge-2016.sav`.
SHIP_ENGINE = 4  # engine 208 (Ship 2)
HELICOPTER_ENGINE = 39  # engine 254 (Aircraft 3)

# Callback IDs.
ARTICULATED_ENGINE = 0x16

# Badges: class `dbg`, valid label `dbg/ok`, and invalid UTF-8 byte `dbg/raw\xfftag`
# (`StrMakeValid` skips the invalid UTF-8 byte, producing `dbg/rawtag`).
BADGE_ROWS = (
    (b"dbg", b"Debug"),
    (b"dbg/ok", b"Debug OK"),
    (b"dbg/raw\xfftag", b"Raw Tag"),
)
BADGE_OK, BADGE_RAW = 1, 2

TEXTS = (
    b"Debug stations",
    b"Debug platform",
    b"Debug stops",
    b"Debug bay",
    b"Debug objects",
    b"Debug tower",
)

ID_HEADER: list[savegame.Field] = [
    {"type": 6, "key": "grfid"},
    {"type": 4, "key": "entity_id"},
    {"type": 4, "key": "substitute_id"},
]


def _badges(file: File) -> None:
    table = b"".join(label + b"\0" for label, _ in BADGE_ROWS)
    file.add(change(GLOBAL, 0, len(BADGE_ROWS), [(0x18, table)]))
    file.add(change(BADGES, 0, len(BADGE_ROWS), [(0x08, table)]))
    for local, (_, name) in enumerate(BADGE_ROWS):
        file.add(bytes((4, BADGES, 0x7F, 1, local)) + name + b"\0")


def _vehicles(file: File) -> None:
    """Articulated monorail train (14 parts), articulated bus (3 parts), ship, and helicopter."""
    part = adjusts((ADD, 0x10, 0, 0xFF))
    by_cb = adjusts((ADD, 0x0C, 0, 0xFFFF))

    # Monorail train: single-headed engine + 13 articulated mail vans -> 14 parts (> 400 px).
    file.add(
        grf_property(TRAINS, ARTICULATED_TRAIN, 0x13, b"\x00"),
        # VisualEffect (bit 0) | ArticEngine (bit 4) | ColourRemap (bit 6).
        grf_property(TRAINS, ARTICULATED_TRAIN, 0x1E, b"\x51"),
        grf_property(TRAINS, ARTICULATED_TRAIN, 0x33, badge_list(BADGE_OK, BADGE_RAW)),
        grf_property(TRAINS, MAIL_VAN, 0x1E, b"\x01"),
        grf_property(TRAINS, MAIL_VAN, 0x33, badge_list(BADGE_OK)),
    )
    train_parts = {i: 0x8000 | MAIL_VAN for i in range(1, 14)}
    file.add(
        choice(TRAINS, 0, part, train_parts, 0xFFFF),
        choice(TRAINS, 1, by_cb, {ARTICULATED_ENGINE: 0}, FAILED),
        sprite_binding(TRAINS, [ARTICULATED_TRAIN], [], 1),
    )

    # Articulated bus: head + 2 mail trailers -> 3 parts.
    file.add(
        grf_property(ROADVEHICLES, ARTICULATED_BUS, 0x17, b"\x10"),  # ArticEngine
        grf_property(ROADVEHICLES, ARTICULATED_BUS, 0x2A, badge_list(BADGE_OK)),
        grf_property(ROADVEHICLES, MAIL_TRAILER, 0x17, b"\x00"),
        grf_property(ROADVEHICLES, MAIL_TRAILER, 0x2A, badge_list(BADGE_OK)),
    )
    bus_parts = {1: 0x8000 | MAIL_TRAILER, 2: 0x8000 | MAIL_TRAILER}
    file.add(
        choice(ROADVEHICLES, 0, part, bus_parts, 0xFFFF),
        choice(ROADVEHICLES, 1, by_cb, {ARTICULATED_ENGINE: 0}, FAILED),
        sprite_binding(ROADVEHICLES, [ARTICULATED_BUS], [], 1),
    )

    # Existing ship (Ship 2) and helicopter (Aircraft 3) engines.
    file.add(
        grf_property(SHIPS, SHIP_ENGINE, 0x12, b"\x01"),  # VisualEffect
        grf_property(SHIPS, SHIP_ENGINE, 0x26, badge_list(BADGE_OK)),
        grf_property(AIRCRAFT, HELICOPTER_ENGINE, 0x14, b"\x01"),
        grf_property(AIRCRAFT, HELICOPTER_ENGINE, 0x24, badge_list(BADGE_OK)),
    )


def _world_features(file: File) -> None:
    """Industry, industry tile, airport, airport tile, station, road stop, house, object,
    rail type, and road type."""
    # Factory industry (substitute 6) and its tile (substitute 39).
    file.add(
        grf_property(INDUSTRIES, 0, 0x08, bytes((6,))),
        grf_property(INDUSTRIES, 0, 0x21, b"\x41"),  # Probability + CargoSuffix
        grf_property(INDUSTRIES, 0, 0x22, b"\x01"),  # WindowMoreText
        grf_property(INDUSTRIES, 0, 0x29, badge_list(BADGE_OK, BADGE_RAW)),
        grf_property(INDUSTRYTILES, 0, 0x08, bytes((39,))),
        grf_property(
            INDUSTRYTILES, 0, 0x0E, b"\x21"
        ),  # AnimationNextFrame + DrawFoundations
        grf_property(INDUSTRYTILES, 0, 0x14, badge_list(BADGE_OK)),
    )

    # Metropolitan airport (substitute 3) and its tile (substitute 1).
    file.add(
        grf_property(AIRPORTS, 0, 0x08, bytes((3,))),
        grf_property(AIRPORTS, 0, 0x12, badge_list(BADGE_OK)),
        grf_property(AIRPORTTILES, 0, 0x08, bytes((1,))),
        grf_property(AIRPORTTILES, 0, 0x0E, b"\x01"),  # AnimationNextFrame
        grf_property(AIRPORTTILES, 0, 0x12, badge_list(BADGE_OK)),
    )

    # Station (class DBGS) and road stop (class DBGR).
    file.add(
        grf_property(STATIONS, 0, 0x08, b"DBGS"),
        grf_property(STATIONS, 0, 0x0B, b"\x01"),  # Avail
        grf_property(STATIONS, 0, 0x1C, word(0xD001)),
        grf_property(STATIONS, 0, 0x1D, word(0xD000)),
        grf_property(STATIONS, 0, 0x1F, badge_list(BADGE_OK)),
        bytes((1, STATIONS, 1, 1)),
        Real(0x50, 8, 8),
        result(STATIONS, 0, 0),
        sprite_binding(STATIONS, [0], [], 0),
        grf_property(ROAD_STOPS, 0, 0x08, b"DBGR"),
        grf_property(ROAD_STOPS, 0, 0x09, b"\x02"),  # For both buses and lorries
        grf_property(ROAD_STOPS, 0, 0x0A, word(0xD003)),
        grf_property(ROAD_STOPS, 0, 0x0B, word(0xD002)),
        grf_property(ROAD_STOPS, 0, 0x11, b"\x01"),  # Avail
        grf_property(ROAD_STOPS, 0, 0x16, badge_list(BADGE_OK)),
        tile(ROAD_STOPS, 0, 0x58F),
        sprite_binding(ROAD_STOPS, [0], [], 0),
    )

    # House (substitute 6) and object (class DBGO) with 18 stacked custom sprites so
    # `gui-sprite-aligner` picks >15 sprites at one tile and scrolls `WID_SA_LIST`.
    file.add(
        grf_property(HOUSES, 0, 0x08, bytes((6,))),
        grf_property(HOUSES, 0, 0x1D, b"\x01"),  # AllowConstruction
        grf_property(HOUSES, 0, 0x24, badge_list(BADGE_OK)),
        grf_property(OBJECTS, 0, 0x08, b"DBGO"),
        grf_property(OBJECTS, 0, 0x09, word(0xD004)),
        grf_property(OBJECTS, 0, 0x0A, word(0xD005)),
        grf_property(OBJECTS, 0, 0x0B, b"\x0f"),
        grf_property(OBJECTS, 0, 0x15, word(0x01)),  # SlopeCheck
        grf_property(OBJECTS, 0, 0x19, badge_list(BADGE_OK)),
        bytes((1, OBJECTS, 18, 1)),
        *(Real(0xB0 + i, 32, 32, -16, -16) for i in range(18)),
        drawn_houses.layout(
            0,
            drawn_houses.Image(0xF54, custom=False),
            *(drawn_houses.Image(i, custom=True) for i in range(18)),
            feature=OBJECTS,
        ),
        sprite_binding(OBJECTS, [0], [], 0),
    )

    # Rail type (MONO, on tile (65, 7)) and road type (ROAD, on tile (103, 8)).
    file.add(
        grf_property(RAILTYPES, 0, 0x08, b"MONO"),
        grf_property(RAILTYPES, 0, 0x1E, badge_list(BADGE_OK)),
        grf_property(ROADTYPES, 0, 0x08, b"ROAD"),
        grf_property(ROADTYPES, 0, 0x1E, badge_list(BADGE_OK)),
    )


def debug_grf() -> bytes:
    """Build the compact first-party NewGRF for NewGRF debug/inspect scenarios."""
    file = File([info(GRFID)])
    file.add(texts(0xD000, *TEXTS))
    _badges(file)
    _vehicles(file)
    _world_features(file)
    return grf(file.actions, 2)


def _spec_list(grfid_u32: int) -> bytes:
    return (
        savegame.gamma(2) + struct.pack(">IH", 0, 0) + struct.pack(">IH", grfid_u32, 0)
    )


def _psa_row(grfid_u32: int, head_values: tuple[int, ...]) -> bytes:
    values = list(head_values) + [0] * (256 - len(head_values))
    return (
        struct.pack(">I", grfid_u32)
        + savegame.gamma(256)
        + struct.pack(">256i", *values)
    )


def _patch_id_chunks(data: bytes, grfid_u32: int) -> bytes:
    for cid, offset, subst in (
        ("IIDS", NEW_INDUSTRY_OFFSET, 6),
        ("TIDS", NEW_INDUSTRYTILE_OFFSET, 39),
        ("APID", NEW_AIRPORT_OFFSET, 3),
        ("ATID", NEW_AIRPORTTILE_OFFSET, 1),
        ("HIDS", NEW_HOUSE_OFFSET, 6),
        ("OBID", NEW_OBJECT_OFFSET, 0),
    ):
        rows = {i: bytes(8) for i in range(offset)}
        rows[offset] = struct.pack(">IHH", grfid_u32, 0, subst)
        data = savegame.set_elements(data, cid, ID_HEADER, rows)
    return data


def _patch_station_and_psa(data: bytes, grfid_u32: int) -> bytes:
    chunks = savegame.parse_save(data)

    # Populate PSAC[0] (for Factory INDY[5]) and PSAC[1] (for Airport STNN[14]).
    psac_header = chunks["PSAC"]["header"]
    assert psac_header is not None
    psac_rows = {
        0: _psa_row(grfid_u32, (11, -22, 333, -4444, 0x12345, -99, 7, 8)),
        1: _psa_row(grfid_u32, (101, -202, 303, -404, 505, 606, 707, 808)),
    }
    data = savegame.set_elements(data, "PSAC", psac_header, psac_rows)

    # Attach StationSpec + RoadStopSpec to STNN[30].
    stnn_header = chunks["STNN"]["header"]
    assert stnn_header is not None
    stnn_rows = dict(chunks["STNN"]["elements"])
    st30 = stnn_rows[TRAIN_STATION]
    if st30[-3:] != bytes(3):
        raise RuntimeError("STNN[30] already has NewGRF spec lists")
    st30_patched = st30[:-3] + _spec_list(grfid_u32) + _spec_list(grfid_u32) + b"\x00"
    savegame.field_spans(st30_patched, stnn_header)
    data = savegame.set_elements(
        data, "STNN", stnn_header, {TRAIN_STATION: st30_patched}
    )

    # Patch map tiles: factory tile, airport tile, station tile, road stop tile, house tile.
    chunks = savegame.parse_save(data)
    m4 = bytearray(chunks["M3HI"]["raw"])
    m5 = bytearray(chunks["MAP5"]["raw"])
    m8 = list(struct.unpack(f">{MAP_WIDTH * MAP_WIDTH}H", chunks["MAP8"]["raw"]))
    m5[FACTORY_TILE] = NEW_INDUSTRYTILE_OFFSET
    m5[AIRPORT_TILE] = NEW_AIRPORTTILE_OFFSET
    m4[STATION_TILE] = 1
    m8[ROAD_STOP_TILE] = (m8[ROAD_STOP_TILE] & ~0x3F) | 1
    m8[HOUSE_TILE] = (m8[HOUSE_TILE] & 0xF000) | NEW_HOUSE_OFFSET
    data = savegame.set_map_arrays(
        data,
        {
            "M3HI": bytes(m4),
            "MAP5": bytes(m5),
            "MAP8": struct.pack(f">{MAP_WIDTH * MAP_WIDTH}H", *m8),
        },
    )
    return data


def debug_save(save: Path, folder: Path) -> Path:
    """Patch `padhattan-ridge-2016.sav` to pause, attach `debug_grf()`, and bind custom specs."""
    grfid_u32 = int.from_bytes(GRFID, "little")
    patched = folder / "debug-fields.sav"
    core.patch(
        save,
        patched,
        {
            "DATE": {0: {"pause_mode": 1}},
            "PATS": {0: {"construction.command_pause_level": 3}},
            "INDY": {
                FACTORY_INDUSTRY: {
                    "type": NEW_INDUSTRY_OFFSET,
                    "psa": 1,  # PSAC[0] + 1
                }
            },
            "STNN": {
                AIRPORT_STATION: {
                    "normal[0]/airport.type": NEW_AIRPORT_OFFSET,
                    "normal[0]/airport.psa": 2,  # PSAC[1] + 1
                }
            },
            "OBJS": {OBJECT_INDEX: {"type": NEW_OBJECT_OFFSET}},
        },
    )
    data = savegame.uncompressed(patched.read_bytes())
    data = _patch_id_chunks(data, grfid_u32)
    data = _patch_station_and_psa(data, grfid_u32)
    row = savegame.NewGRFRow(FILENAME, GRFID, md5sum(debug_grf()))
    data = savegame.set_newgrfs(data, [row])
    target = folder / "newgrf-debug.sav"
    target.write_bytes(data)
    return target


def save_for(save: Path, folder: Path, mode: Mode) -> Path:
    """Patch `save` for the `inspect` (`padhattan-ridge-2016.sav`) or `aligner` (`LATER_SAVE`)
    scenario."""
    if mode == "aligner":
        return aligner_save(save, folder)
    return debug_save(save, folder)


def aligner_save(save: Path, folder: Path) -> Path:
    """Patch `LATER_SAVE` to pause and bind the 18-sprite stacked object at `(81, 6)`."""
    grfid_u32 = int.from_bytes(GRFID, "little")
    patched = folder / "aligner-fields.sav"
    core.patch(
        save,
        patched,
        {
            "DATE": {0: {"pause_mode": 1}},
            "OBJS": {OBJECT_INDEX: {"type": NEW_OBJECT_OFFSET}},
        },
    )
    data = savegame.uncompressed(patched.read_bytes())
    rows = {i: bytes(8) for i in range(NEW_OBJECT_OFFSET)}
    rows[NEW_OBJECT_OFFSET] = struct.pack(">IHH", grfid_u32, 0, 0)
    data = savegame.set_elements(data, "OBID", ID_HEADER, rows)
    row = savegame.NewGRFRow(FILENAME, GRFID, md5sum(debug_grf()))
    data = savegame.set_newgrfs(data, [row])
    target = folder / "aligner.sav"
    target.write_bytes(data)
    return target


def install_debug(run_dir: Path) -> None:
    install_file(run_dir, FILENAME, debug_grf())
