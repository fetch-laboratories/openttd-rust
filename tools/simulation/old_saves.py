"""Synthetic TTO, TTD and TTDPatch saves, loaded through the old-savegame reader (#1242).

No save written by TTO, TTD or TTDPatch ships with upstream, so these are written from the
loader's own tables (`main_chunk` in `saveload/oldloader_sl/main_chunk.rs`): a header whose last two bytes are the
title's checksum, then one run-length stream that starts as zeros of the full length and
gets fields written at the fixed offsets `main_chunk`'s `OCL_ASSERT` entries give. They show
that both games read the same stream the same way, not that real files load (#1041).

Each scenario loads its save in both games with `-d oldloader=4`, whose assertion points
print the reader's position through the file. The first line of `game_start.scr` saves the
upgraded world before the first tick, and `list_saves` prints the title the header gives,
into a console log in the run folder; the check compares the two games' upgraded saves
chunk by chunk, their `oldloader` lines and their title rows, and requires the date to have
advanced where the game is not paused. The session probe loads the TTO save
(`SESSION_LOAD`) and the saves the original rejects (`rejected`), each with its own error.
"""

import re
import shutil
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from pathlib import Path

from . import core
from .game import log_lines

# `main_chunk`'s last assertion: the stream's length before TTDPatch's extra chunks.
TTD_LENGTH = 0x97179
TTO_LENGTH = 0x6971D
TTD_HEADER = 49
TTO_HEADER = 41
# `ReadTTDPatchFlags`: each multiplier step above 1 adds 850 vehicles of 128 bytes.
VEHICLE_BUMP = 850 * 128

OLD_MAP_SIZE = 256
TILES = OLD_MAP_SIZE * OLD_MAP_SIZE

# Tile types as the old map stores them, in the high nibble of the type byte.
MP_CLEAR, MP_RAILWAY, MP_ROAD, MP_HOUSE, MP_TREES, MP_STATION, MP_WATER = range(7)
MP_VOID, MP_INDUSTRY, MP_TUNNELBRIDGE, MP_OBJECT = 7, 8, 9, 10
TTO_MONORAIL = 11
OWNER_NONE, OWNER_WATER = 0x10, 0x11
# `game_difficulty_chunk` in order, two bytes each; the maximum loan is in thousands.
# Neighbours differ where the settings' ranges let them, so a swapped row shows.
DIFFICULTY = (0, 0, 2, 1, 300, 4, 1, 2, 0, 1, 3, 1, 2, 3, 1, 0, 1)
# The rows between the engine names and the difficulty, 19 bytes: currency, units, company
# tick index, ten bytes no longer in use, the inflation and interest bytes, the airports byte
# no longer in use, `road_side` and `town_name`.
SETTING_BYTES = (1, 2, 3, *(0,) * 10, 5, 6, 7, 0, 1, 4)


@dataclass(frozen=True)
class Layout:
    """Stream offsets of the fields a writer sets, before any vehicle bump."""

    length: int
    header: int
    town: int
    town_size: int
    town_count: int
    map1: int
    map2: int
    # The counters after the depots and eight bytes no longer in use.
    counters: int
    vehicles: int
    vehicle_size: int
    vehicle_count: int
    subsidies: int
    # The 40 signs, of 14 bytes each.
    signs: int
    scroll: int
    difficulty: int
    # The eight company rows, which end where the vehicles start.
    companies: int
    company_size: int
    # The custom strings: each cell's size.
    strings: int
    string_size: int


TTD = Layout(
    length=TTD_LENGTH,
    header=TTD_HEADER,
    town=0x264,
    town_size=94,
    town_count=70,
    map1=0x4CBA,
    map2=0x77179,
    counters=0x4B26 + 8,
    vehicles=0x547F2,
    vehicle_size=128,
    vehicle_count=850,
    # Strings, the old hash table, 40 signs of 14 bytes, 256 engines of 28 and 2 bytes.
    subsidies=0x6F0F2 + 500 * 32 + 0x2000 + 40 * 14 + 256 * 28 + 2,
    signs=0x6F0F2 + 500 * 32 + 0x2000,
    # After the subsidies and the competitor timeout.
    scroll=0x6F0F2 + 500 * 32 + 0x2000 + 40 * 14 + 256 * 28 + 2 + 8 * 4 + 2,
    # `game_difficulty_chunk`, 34 bytes before the assertion at 0x77130.
    difficulty=0x77130 - 34,
    companies=0x52A62,
    company_size=946,
    strings=0x6F0F2,
    string_size=32,
)
TTO = Layout(
    length=TTO_LENGTH,
    header=TTO_HEADER,
    town=0x264,
    town_size=78,
    town_count=80,
    map1=0x3BA6,
    map2=0x4971D,
    counters=0x3A20 + 8,
    vehicles=0x2C746,
    vehicle_size=0x19000 // 800,
    vehicle_count=800,
    subsidies=0x496AE,
    signs=0x46A06 + 0x2000,
    # After the subsidies, the competitor timeout and the monorail bitmask.
    scroll=0x496CE + 2 + 2,
    # 34 bytes before `_old_diff_level`, the last byte before the second map part.
    difficulty=0x4971D - 1 - 34,
    companies=0x2ADB6,
    company_size=818,
    strings=0x45746,
    string_size=24,
)


@dataclass
class Tile:
    """One old map tile's bytes; `m3`, `m4` and `m6` are absent from TTO saves."""

    kind: int = MP_CLEAR
    height: int = 0
    m1: int = OWNER_NONE
    m2: int = 0
    m3: int = 0
    m4: int = 0
    m5: int = 0
    m6: int = 0


@dataclass
class ExtraChunk:
    """A TTDPatch extra chunk after the main stream: an ID, then its body."""

    ident: int
    body: bytes


@dataclass
class OldSave:
    """A synthetic save; `edits` overwrite stream bytes after the map is laid out."""

    tto: bool
    title: str
    tiles: dict[int, Tile] = field(default_factory=dict)
    vehicle_multiplier: int = 1
    ttdp2: bool = False
    extra: list[ExtraChunk] = field(default_factory=list)
    edits: dict[int, bytes] = field(default_factory=dict)
    vehicle_edits: dict[int, bytes] = field(default_factory=dict)
    header_edits: dict[int, int] = field(default_factory=dict)
    # Stream bytes kept, for a save cut short; `None` keeps them all.
    truncate: int | None = None

    @property
    def layout(self) -> Layout:
        return TTO if self.tto else TTD

    @property
    def bump(self) -> int:
        return (self.vehicle_multiplier - 1) * VEHICLE_BUMP

    def after_vehicles(self, offset: int) -> int:
        """An offset past the vehicle array, moved by the TTDPatch multiplier."""
        return offset + self.bump


def checksum(title: bytes) -> int:
    """`VerifyOldNameChecksum`: `char` is signed on the platforms the harness runs."""
    total = 0
    for byte in title:
        total = (total + (byte - 256 if byte >= 128 else byte)) & 0xFFFF
        total = ((total << 1) | (total >> 15)) & 0xFFFF
    return total ^ 0xAAAA


def header(save: OldSave) -> bytes:
    size = save.layout.header
    title = save.title.encode()[: size - 2].ljust(size - 2, b"\0")
    data = bytearray(title + checksum(title).to_bytes(2, "little"))
    for offset, value in save.header_edits.items():
        data[offset] = value
    return bytes(data)


def default_tile(index: int) -> Tile:
    """Clear land, with the void edges along the south-west and south-east."""
    x, y = index % OLD_MAP_SIZE, index // OLD_MAP_SIZE
    if x == OLD_MAP_SIZE - 1 or y == OLD_MAP_SIZE - 1:
        return Tile(kind=MP_VOID, m1=0)
    return Tile()


def write_map(save: OldSave, data: bytearray) -> None:
    layout = save.layout
    tiles = [save.tiles.get(index) or default_tile(index) for index in range(TILES)]
    part1 = layout.map1
    data[part1 : part1 + TILES] = bytes(tile.m1 for tile in tiles)
    data[part1 + TILES : part1 + 2 * TILES] = bytes(tile.m2 for tile in tiles)
    if not save.tto:
        base = part1 + 2 * TILES
        for index, tile in enumerate(tiles):
            data[base + 2 * index] = tile.m3
            data[base + 2 * index + 1] = tile.m4
        base += 2 * TILES
        for index in range(0, TILES, 4):
            data[base + index // 4] = sum(
                (tiles[index + bit].m6 & 3) << (2 * bit) for bit in range(4)
            )
    part2 = save.after_vehicles(layout.map2)
    data[part2 : part2 + TILES] = bytes(
        (tile.kind << 4) | tile.height for tile in tiles
    )
    data[part2 + TILES : part2 + 2 * TILES] = bytes(tile.m5 for tile in tiles)


def town(save: OldSave, data: bytearray, xy: int) -> None:
    """One town at `xy` with an automatic name: a game without a town is refused."""
    base = save.layout.town
    data[base : base + 2] = xy.to_bytes(2, "little")
    name_type = 0x10B6 if save.tto else 0x20C1
    data[base + 4 : base + 6] = name_type.to_bytes(2, "little")
    data[base + 6 : base + 10] = (0x1234).to_bytes(4, "little")


def plain_rows(save: OldSave, data: bytearray) -> None:
    """A distinct nonzero value for each plain row of `main_chunk` that the rest of the
    stream leaves alone, so that two rows read in the wrong order differ."""
    layout = save.layout

    def words(offset: int, *values: int) -> None:
        for index, value in enumerate(values):
            data[offset + 2 * index : offset + 2 * index + 2] = value.to_bytes(
                2, "little"
            )

    # The cargo age and tick counters and the tile loop's cursor.
    words(layout.counters, 5, 1234, 0x4321)
    scroll = save.after_vehicles(layout.scroll)
    # The competitor timeout; the monorail bitmask follows it in TTO alone.
    words(scroll - (4 if save.tto else 2), 300)
    words(scroll + 4, 1)  # zoom
    words(scroll + 14, 50, 700)  # the economy's fluctuation and the disaster delay
    difficulty = save.after_vehicles(layout.difficulty)
    data[difficulty - len(SETTING_BYTES) : difficulty] = bytes(SETTING_BYTES)
    data[difficulty + 34] = 1  # `_old_diff_level`
    if not save.tto:
        # The climate, the tree counter, a byte no longer in use and the snow line, in pixels.
        data[difficulty + 35 : difficulty + 39] = bytes((1, 77, 0, 56))


def sign(save: OldSave, number: int, string_id: int) -> None:
    """A sign with the name of `string_id`, whose z has a high byte the loader drops."""
    words = (string_id, 1601, 1777, 0x0108)
    offset = save.after_vehicles(save.layout.signs) + 14 * number
    save.edits[offset] = b"".join(word.to_bytes(2, "little") for word in words)


def stream(save: OldSave) -> bytes:
    layout = save.layout
    data = bytearray(layout.length + save.bump)
    town(save, data, 0x8080)
    # No subsidy: zero is a valid cargo.
    for number in range(8):
        data[save.after_vehicles(layout.subsidies) + 4 * number] = 0xFF
    scroll = save.after_vehicles(layout.scroll)
    data[scroll : scroll + 2] = (-320 & 0xFFFF).to_bytes(2, "little")
    data[scroll + 2 : scroll + 4] = (3856).to_bytes(2, "little")
    # The loan: `AfterLoadGame` divides by the difficulty's maximum.
    data[scroll + 10 : scroll + 14] = (300_000).to_bytes(4, "little")
    difficulty = save.after_vehicles(layout.difficulty)
    for index, value in enumerate(DIFFICULTY):
        data[difficulty + 2 * index : difficulty + 2 * index + 2] = value.to_bytes(
            2, "little"
        )
    plain_rows(save, data)
    write_map(save, data)
    for offset, value in save.vehicle_edits.items():
        data[layout.vehicles + offset : layout.vehicles + offset + len(value)] = value
    for offset, value in save.edits.items():
        data[offset : offset + len(value)] = value
    for chunk in save.extra:
        data += chunk.ident.to_bytes(2, "little")
        data += len(chunk.body).to_bytes(4, "little")
        data += chunk.body
    return bytes(data)


def runs(data: bytes) -> Iterable[bytes]:
    """`ReadByte`'s run-length code: a negative count repeats the next byte, a
    non-negative one copies that many bytes plus one."""
    index = 0
    literal = bytearray()
    while index < len(data):
        end = index
        while end < len(data) and end - index < 129 and data[end] == data[index]:
            end += 1
        if end - index >= 3:
            while literal:
                yield bytes([len(literal[:128]) - 1]) + bytes(literal[:128])
                del literal[:128]
            yield bytes([(1 - (end - index)) & 0xFF, data[index]])
            index = end
        else:
            literal += data[index:end]
            index = end
    while literal:
        yield bytes([len(literal[:128]) - 1]) + bytes(literal[:128])
        del literal[:128]


def encode(save: OldSave) -> bytes:
    data = stream(save)
    if save.truncate is not None:
        data = data[: save.truncate]
    return header(save) + b"".join(runs(data))


def tile_index(x: int, y: int) -> int:
    return y * OLD_MAP_SIZE + x


def station(
    save: OldSave,
    number: int,
    xy: int,
    facilities: int,
    train: tuple[int, int] = (0, 0),
) -> None:
    """A station record in the town, owned by nobody, with no goods; `train` gives its
    railway station's north tile and length."""
    tile, width = train
    size = 126 if save.tto else 142
    base = (0x23BA6 if save.tto else 0x48CBA) + number * size
    record = bytearray(size)
    record[0:2] = xy.to_bytes(2, "little")
    record[10:12] = tile.to_bytes(2, "little")
    record[16] = width
    # The old automatic name.
    record[20:22] = (0x180F if save.tto else 0x300F).to_bytes(2, "little")
    after_goods = 28 + (11 if save.tto else 12) * 8
    record[after_goods + 3] = OWNER_NONE
    record[after_goods + 4] = facilities
    save.edits[base] = bytes(record)


def depot(save: OldSave, number: int, xy: int) -> None:
    """A depot record in the town: its tile, then the town's old index."""
    base = (0x3438 if save.tto else 0x452C) + number * 6
    save.edits[base] = xy.to_bytes(2, "little")


def industry(save: OldSave, number: int, xy: int, kind: int) -> None:
    """A one-tile industry record in the town, owned by nobody."""
    size = 40 if save.tto else 0x547F2 - 0x48CBA - 250 * 142 - 8 * 0x3B2
    base = (0x29E16 if save.tto else 0x48CBA + 250 * 142) + number * size
    record = bytearray(size)
    record[0:2] = xy.to_bytes(2, "little")
    record[6] = record[7] = 1
    type_offset = 36 if save.tto else 0
    record[type_offset] = kind
    save.edits[base] = bytes(record)


@dataclass(frozen=True)
class Company:
    """The fields of a company row that differ between the companies; `company` derives the
    rest from the company's number, each value with its sign or top bit where the loader
    widens it."""

    name: int
    president: int
    colour: int
    money: int
    face: int = 0
    # Months, the companies asked and the ticks to wait for an answer.
    bankruptcy: tuple[int, int, int] = (0, 0, 0)
    hq: int = 0


def company(save: OldSave, number: int, row: Company) -> None:
    """A company record. Its yearly expenses are all distinct, and the current quarter and
    the oldest one have an income and expenses of both signs."""

    def signed(value: int) -> bytes:
        return value.to_bytes(4, "little", signed=True)

    def word(value: int) -> bytes:
        return value.to_bytes(2, "little")

    def quarter(index: int) -> bytes:
        base = 1000 * number + 10 * index
        values = [-(base + 1), base + 2, base + 3, base + 4]
        if not save.tto:
            values.append(-(base + 5))
        return b"".join(signed(value) for value in values)

    months, asked, timeout = row.bankruptcy
    categories = 12 if save.tto else 13
    record = b"".join(
        (
            word(row.name),
            signed(70 + number),
            row.face.to_bytes(4, "little"),
            word(row.president),
            signed(80 + number),
            signed(row.money),
            signed(200_000 + number),
            bytes((row.colour, 90 + number, months, asked)),
            (0x8000_0001 if months else 0).to_bytes(4, "little"),
            word(timeout),
            bytes(2 if save.tto else 4),
            b"".join(
                signed((-1) ** index * (10_000 * (number + 1) + index))
                for index in range(3 * categories)
            ),
            b"".join(quarter(index) for index in range(25)),
            word(1950 + number),
            word(tile_index(60 + number, 200)),
            bytes((20 + number,)),
            b"\xee" * 230,
            bytes((2 + number,)),
            b"" if save.tto else b"\xee" * 2,
            word(row.hq),
            b"" if save.tto else b"\xee" * 12,
        )
    )
    layout = save.layout
    if len(record) != layout.company_size:
        raise RuntimeError(f"a company row of {len(record)} bytes")
    save.edits[layout.companies + number * layout.company_size] = record


def custom_string(save: OldSave, number: int, text: bytes) -> None:
    """An old custom string, behind the vehicles; its string ID ends in `number`."""
    layout = save.layout
    offset = save.after_vehicles(layout.strings) + number * layout.string_size
    save.edits[offset] = text.ljust(layout.string_size, b"\0")


UPGRADED = "oldloader-upgraded"
# `PauseMode::Error`'s bit in the saved `PauseModes`.
PAUSE_MODE_ERROR = 1 << 3
TICKS = 300
# The console log of `list_saves`, in the run folder.
TITLES = "oldloader-titles.txt"


PLANTED_HEIGHTS = {tile_index(x, y): 1 for x in (130, 131) for y in (130, 131)}
# `AfterLoadGame` clears these bits, so the reader's unit test checks them instead.
PLANTED_M6 = {tile_index(140 + bit, 140): bit for bit in range(4)}


def planted_problems(upgraded: Path) -> list[str]:
    """The TTD save's heights, read from the type byte, in the upgraded world."""
    heights = core.read_save(upgraded)["MAPH"]["raw"]
    return [
        f"tile {tile}: height {heights[tile]}, not {want}"
        for tile, want in PLANTED_HEIGHTS.items()
        if heights[tile] != want
    ]


def ttd() -> OldSave:
    """Every arm of `FixTTDMapArray`: a station with the eight drive-through values,
    signals with presignals and PBS bits, and one river tile for the draw."""
    save = OldSave(tto=False, title="Synthetic TTD")
    station(save, 0, tile_index(100, 100), 0x02 | 0x04)
    for offset, m5 in enumerate(range(0x53, 0x5B)):
        save.tiles[tile_index(100 + offset, 100)] = Tile(kind=MP_STATION, m5=m5)
    for offset, m4 in enumerate((0x00, 0x02, 0x04, 0x06, 0x0E, 0x10, 0xF2)):
        save.tiles[tile_index(100 + offset, 110)] = Tile(
            kind=MP_RAILWAY, m2=0xC0, m3=0xC0, m4=m4, m5=0x41
        )
    # Plain track with PBS bits in m4.
    save.tiles[tile_index(100, 111)] = Tile(kind=MP_RAILWAY, m4=0x30, m5=0x01)
    save.tiles[tile_index(120, 120)] = Tile(kind=MP_WATER, m1=OWNER_WATER, m3=3)
    # A raised plateau, read from the type byte's low nibble, and one packed m6 byte
    # with four distinct two-bit values.
    for tile, height in PLANTED_HEIGHTS.items():
        save.tiles[tile] = Tile(height=height)
    for tile, m6 in PLANTED_M6.items():
        save.tiles[tile] = Tile(m6=m6)
    # The money of old scenarios, which the loader replaces with the loan, and a
    # headquarters. An unnamed first company is renamed.
    hq = tile_index(60, 60)
    for offset, m5 in ((0, 0x80), (1, 0x82), (OLD_MAP_SIZE, 0x81), (257, 0x83)):
        save.tiles[hq + offset] = Tile(kind=MP_OBJECT, m1=0, m5=m5)
    company(save, 0, Company(0x7000, 0x70E7, 4, 893_288, face=0x1234_5678, hq=hq))
    # A custom name and president, asked of all eight companies about its bankruptcy.
    custom_string(save, 3, b"Old Company")
    custom_string(save, 4, b"Old President")
    custom_string(save, 5, b"Old Sign")
    company(
        save,
        1,
        Company(0x7803, 0x7804, 9, -5000, bankruptcy=(1, 0xFF, 0x7000)),
    )
    sign(save, 2, 0x7805)
    return save


def tto() -> OldSave:
    """The arms of `FixTTOMapArray`, each on a row of its own."""
    save = OldSave(tto=True, title="Synthetic TTO")

    def row(y: int, tiles: list[Tile]) -> None:
        for offset, tile in enumerate(tiles):
            save.tiles[tile_index(100 + offset, y)] = tile

    row(100, [Tile(kind=TTO_MONORAIL, m5=0x01), Tile(kind=TTO_MONORAIL, m5=0x02)])
    row(102, [Tile(kind=MP_RAILWAY, m5=m5) for m5 in (0x58, 0x61, 0x40)])
    depot(save, 0, tile_index(100, 104))
    row(104, [Tile(kind=MP_RAILWAY, m2=7, m5=0xC0)])
    row(106, [Tile(kind=MP_ROAD, m2=4, m5=0x05), Tile(kind=MP_ROAD, m2=1, m5=0x0A)])
    row(108, [Tile(kind=MP_ROAD, m5=0x10), Tile(kind=MP_ROAD, m5=0x18)])
    row(110, [Tile(kind=MP_HOUSE, m2=m2) for m2 in (0xC2, 0xC5, 0x47)])
    row(112, [Tile(kind=MP_TREES, m5=0x1B), Tile(kind=MP_TREES, m5=0xC2)])
    station(save, 0, tile_index(100, 114), 0x01, (tile_index(100, 114), 1))
    station(save, 1, tile_index(100, 116), 0x01, (tile_index(100, 116), 1))
    station(save, 2, tile_index(100, 118), 0x02 | 0x04)
    row(114, [Tile(kind=MP_STATION, m2=0, m5=0x00)])
    row(116, [Tile(kind=MP_STATION, m2=1, m5=0x09)])
    row(118, [Tile(kind=MP_STATION, m2=2, m5=m5) for m5 in (0x4B, 0x51)])
    # Sea floods the flat land at sea level around it, so the sea tile and the road
    # bridge over water lie far from the rows above, whose rail has no owner for the
    # flooded signals to update.
    save.tiles[tile_index(30, 220)] = Tile(kind=MP_WATER, m1=OWNER_WATER, m2=3)
    for offset, tile in enumerate(
        (
            Tile(kind=MP_TUNNELBRIDGE, m5=0x82),
            Tile(kind=MP_TUNNELBRIDGE, m1=OWNER_WATER, m5=0xCA),
            Tile(kind=MP_TUNNELBRIDGE, m5=0xA2),
        )
    ):
        save.tiles[tile_index(150 + offset, 220)] = tile
    industry(save, 0, tile_index(100, 122), 0)
    row(
        122,
        [
            Tile(kind=MP_INDUSTRY, m5=m5)
            for m5 in (0x24, 0x25, 0x27, 0x28, 0x2B, 0x2C, 0x01)
        ],
    )
    # Two tunnels, rail and monorail, each with its far end three tiles on.
    row(
        124,
        [
            Tile(kind=MP_TUNNELBRIDGE, m5=0x02),
            Tile(),
            Tile(),
            Tile(kind=MP_TUNNELBRIDGE, m5=0x00),
        ],
    )
    row(
        126,
        [
            Tile(kind=MP_TUNNELBRIDGE, m5=0x0A),
            Tile(),
            Tile(),
            Tile(kind=MP_TUNNELBRIDGE, m5=0x08),
        ],
    )
    # Rail and monorail over monorail bridges: head, middle, head.
    row(128, [Tile(kind=MP_TUNNELBRIDGE, m5=m5) for m5 in (0x80, 0xC0, 0xA0)])
    row(132, [Tile(kind=MP_TUNNELBRIDGE, m5=m5) for m5 in (0x86, 0xFE, 0xA6)])
    row(134, [Tile(kind=MP_OBJECT, m2=5, m5=0x00)])
    # An automatic name and president, and a face that would be black in TTD; the empty
    # name and president, and a colour past TTO's 16; a custom name and president. The
    # crossings of row 108 keep no owner, so that they become plain road.
    company(save, 0, Company(0x4CD7, 0x4CDA, 3, 893_288, face=0x0800_1234))
    company(save, 1, Company(0x4C00, 0x0006, 17, 5000, face=0x0C08_5678))
    custom_string(save, 3, b"Old Company")
    custom_string(save, 4, b"Old President")
    custom_string(save, 5, b"Old Sign")
    company(save, 2, Company(0x5203, 0x5204, 5, -6000, face=0x0800_0000 | 1 << 19))
    # One named and one that keeps no name.
    sign(save, 2, 0x4E05)
    sign(save, 3, 0x140A)
    return save


def ttdp(active: bool) -> OldSave:
    """Vehicle multiplier 2, so the assertion offsets move; the `TTDp` header; extra
    chunks 0x3, 0x8004 with one GRF, active or not, and one unknown ID."""
    save = OldSave(
        tto=False,
        title="Synthetic TTDPatch",
        vehicle_multiplier=2,
        tiles={
            0: Tile(m3=2),
            TILES - 3: Tile(kind=MP_VOID, m1=0, m3=ord("T"), m4=ord("T")),
            TILES - 2: Tile(kind=MP_VOID, m1=0, m3=ord("D"), m4=ord("p")),
            TILES - 1: Tile(kind=MP_VOID, m1=0, m3=3),
        },
    )
    # The first entry is TTDPatch's Action D hack, which the loader skips.
    grfs = (0x0000FFFF).to_bytes(4, "little") + b"\x01"
    grfs += (0x12345678).to_bytes(4, "little") + bytes([1 if active else 0])
    save.extra = [
        ExtraChunk(0x3, (0x02061234).to_bytes(4, "little") + bytes(6)),
        ExtraChunk(0x8004, grfs),
        ExtraChunk(0x0777, b"abc"),
    ]
    return save


@dataclass(frozen=True)
class Input:
    """A synthetic save; `paused` where `AfterLoadGame` leaves the game paused."""

    name: str
    build: Callable[[], OldSave]
    title: str
    paused: bool = False


INPUTS = (
    Input("oldloader-ttd", ttd, "(TTD) Synthetic TTD"),
    Input("oldloader-ttdp", lambda: ttdp(False), "(TTD) Synthetic TTDPatch"),
    # The active GRF is missing, so `AfterLoadGame` sets `PauseMode::Error`, which the
    # console cannot clear: only the upgraded save is compared.
    Input("oldloader-ttdp-grf", lambda: ttdp(True), "(TTD) Synthetic TTDPatch", True),
)

# TTO's engine conversion calls `StartupOneEngine`, which seeds from the generation seed
# a load keeps from the world before it, and the game draws that seed from the clock at
# startup. So the TTO save loads in the session probe, which sets the seed first.
SESSION_LOAD = "oldloader-tto"

# The saves the original rejects, each on its own path: an unknown header, a stream cut
# in the first map part, `SlErrorCorrupt` through a native frame, a procedure that returns
# false, and a TTO tile type `FixTTOMapArray` refuses.
REJECTED: dict[str, Callable[[], OldSave]] = {
    "oldloader-checksum": lambda: OldSave(tto=False, title="Bad", header_edits={47: 0}),
    "oldloader-cut": lambda: OldSave(tto=False, title="Cut", truncate=TTD.map1 + 1000),
    "oldloader-ttd-vehicle": lambda: OldSave(
        tto=False, title="Vehicle", vehicle_edits={0: b"\x16"}
    ),
    "oldloader-tto-vehicle": lambda: OldSave(
        tto=True, title="Vehicle", vehicle_edits={0: b"\x27"}
    ),
    "oldloader-tto-tile": lambda: OldSave(
        tto=True, title="Tile", tiles={tile_index(10, 10): Tile(kind=12)}
    ),
}


# What each rejection shows in the session probe: the error it reports and the one
# `oldloader:0` line it prints, or none where `SlErrorCorrupt` leaves a native frame.
REJECTED_WITNESSES: dict[str, tuple[str, str | None]] = {
    "legacy-rejected-oldloader-checksum": (
        "Data integrity check failed",
        "dbg: [oldloader:0] Unknown savegame type; cannot be loaded",
    ),
    "legacy-rejected-oldloader-cut": (
        "Data integrity check failed",
        "dbg: [oldloader:0] Read past end of file, loading failed",
    ),
    "legacy-rejected-oldloader-ttd-vehicle": ("Data integrity check failed", None),
    "legacy-rejected-oldloader-tto-vehicle": (
        "Data integrity check failed",
        "dbg: [oldloader:0] Loading failed",
    ),
    "legacy-rejected-oldloader-tto-tile": (
        "Data integrity check failed",
        "dbg: [oldloader:0] Conversion failed",
    ),
    "old-missing-load": (
        "File not readable",
        "dbg: [oldloader:0] Cannot open file 'session-missing.sv1'",
    ),
}
SESSION_TITLE = "(TTO) Synthetic TTO"
SESSION_CONVERTED = "dbg: [oldloader:1] TTO savegame successfully converted"


def session_segments(lines: list[str]) -> tuple[dict[str, list[str]], dict[str, str]]:
    """Each checked load's `oldloader` lines, and each reported error, by label."""
    segments: dict[str, list[str]] = {}
    errors: dict[str, str] = {}
    current: list[str] = []
    for line in lines:
        if line.startswith("dbg: [oldloader:"):
            current.append(line)
        elif line.startswith("SESSION check "):
            segments[line.split()[2]] = current
            current = []
        elif line.startswith("SESSION error "):
            label, _, message = line.removeprefix("SESSION error ").partition(" ")
            errors[label] = message
    return segments, errors


def session_problems(lines: list[str]) -> list[str]:
    """What the session probe's old loads must show in one game's capture."""
    segments, errors = session_segments(lines)
    problems = []
    for label, (error, failure) in REJECTED_WITNESSES.items():
        if errors.get(label) != error:
            problems.append(f"{label}: error {errors.get(label)!r}, not {error!r}")
        segment = segments.get(label, [])
        failures = [line for line in segment if line.startswith("dbg: [oldloader:0]")]
        if not segment or failures != ([failure] if failure else []):
            problems.append(f"{label}: oldloader failure lines {failures}")
    segment = segments.get(SESSION_LOAD, [])
    if SESSION_CONVERTED not in segment or any(
        line.startswith("dbg: [oldloader:0]") for line in segment
    ):
        problems.append(f"{SESSION_LOAD}: not converted")
    if f"SESSION title {SESSION_LOAD} {SESSION_TITLE}" not in lines:
        problems.append(f"{SESSION_LOAD}: listed no {SESSION_TITLE!r} title")
    return problems


class Scenario(core.Scenario):
    oldloader: str


def write(name: str, save: OldSave, folder: Path) -> Path:
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / f"{name}.sv1"
    path.write_bytes(encode(save))
    return path


def rejected(folder: Path) -> list[Path]:
    """The rejected saves, for the session probe's `legacy-rejected/`."""
    return [
        write(name, build(), folder / "legacy-rejected")
        for name, build in REJECTED.items()
    ]


# `FixTTOEngines` rebuilds each TTD engine with no TTO equivalent (its `ttd_to_tto` entry
# is 255) by placement new outside the engine pool, which leaves its `index` unset, and
# `StartupOneEngine` seeds the engine's reliability draw with that `index`: the original
# gives these fields different values from one run to the next on the same save and seed
# (#1252). Every other field, and these fields of the engines read from the save, are
# compared.
DEFAULT_TTO_ENGINES = frozenset(
    {
        1,
        2,
        3,
        4,
        5,
        6,
        7,
        16,
        17,
        18,
        19,
        20,
        21,
        38,
        39,
        40,
        41,
        42,
        43,
        44,
        45,
        46,
        47,
        48,
        49,
        50,
        51,
        52,
        53,
        54,
        56,
        68,
        69,
        70,
        71,
        72,
        73,
        74,
        75,
        76,
        77,
        78,
        79,
        80,
        81,
        82,
        83,
        84,
        85,
        86,
        87,
        88,
        89,
        90,
        91,
        92,
        93,
        94,
        95,
        96,
        97,
        98,
        99,
        100,
        101,
        102,
        103,
        104,
        105,
        106,
        107,
        108,
        109,
        110,
        111,
        112,
        113,
        114,
        115,
        119,
        120,
        121,
        122,
        125,
        128,
        129,
        130,
        131,
        134,
        137,
        140,
        143,
        146,
        149,
        152,
        155,
        156,
        157,
        158,
        159,
        160,
        161,
        162,
        163,
        164,
        165,
        166,
        167,
        168,
        169,
        170,
        171,
        172,
        173,
        174,
        175,
        176,
        177,
        178,
        179,
        180,
        181,
        182,
        183,
        184,
        185,
        186,
        187,
        188,
        189,
        190,
        191,
        192,
        193,
        194,
        195,
        196,
        197,
        198,
        199,
        200,
        201,
        202,
        203,
        209,
        210,
        213,
        214,
        239,
        240,
        241,
        242,
        243,
        244,
        245,
        246,
        247,
        248,
        249,
        250,
        251,
        252,
        254,
        255,
    }
)
UNSET_ENGINE_INDEX_FIELDS = frozenset(
    {
        "reliability_start",
        "reliability_max",
        "reliability_final",
        "duration_phase_1",
        "duration_phase_2",
        "duration_phase_3",
    }
)
# `FixTTOEngines` calls `CalcEngineReliability` straight after `StartupOneEngine`, so
# `reliability` derives from those six and the age: it is left out only for an engine
# whose own six differ (root's amended ruling on #1252).
DERIVED_ENGINE_FIELD = "reliability"


def without_unset_engine_index(
    differences: list[core.Difference],
) -> list[core.Difference]:
    """The TTO load's differences but those the unset engine index decides (#1252)."""

    def unset(difference: core.Difference) -> bool:
        return (
            difference["chunk"] == "ENGN"
            and difference["field"] in UNSET_ENGINE_INDEX_FIELDS
            and int(difference["element"]) in DEFAULT_TTO_ENGINES
        )

    drawn = {difference["element"] for difference in differences if unset(difference)}
    return [
        difference
        for difference in differences
        if not unset(difference)
        and not (
            difference["chunk"] == "ENGN"
            and difference["field"] == DERIVED_ENGINE_FIELD
            and difference["element"] in drawn
        )
    ]


def session_load(folder: Path) -> Path:
    """The TTO save, for the session probe."""
    return write(SESSION_LOAD, tto(), folder)


def by_name() -> dict[str, Input]:
    return {entry.name: entry for entry in INPUTS}


def scenarios(soak: bool) -> list[Scenario]:
    del soak
    return [
        Scenario(
            name=entry.name,
            kind="save",
            oldloader=entry.name,
            # Written by `prepare`.
            save="",
            console=[f"save {UPGRADED}", "exec oldloader-titles.scr", "unpause"],
            ticks=TICKS,
            snapshot_minimum=0,
        )
        for entry in INPUTS
    ]


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    del result
    entry = by_name()[scenario["oldloader"]]
    path = write(entry.name, entry.build(), job.out / scenario["name"] / "input")
    return {**scenario, "save": str(path)}


def install(scenario: Scenario, run_dir: Path) -> None:
    """The input in the save folder, for `list_saves`, and the script that logs it."""
    source = Path(scenario["save"])
    (run_dir / "save").mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, run_dir / "save" / source.name)
    (run_dir / "oldloader-titles.scr").write_text(
        f'script "{run_dir / TITLES}"\nlist_saves\nscript\n'
    )


def game_args(scenario: Scenario) -> list[str]:
    """Level 4 prints the reader's position at every assertion point. An old save has
    no settings: `StartupOneEngine`, which TTO's engine conversion calls, seeds from
    the new game's generation seed."""
    del scenario
    return ["-d", "oldloader=4", "-G", "1"]


def oldloader_lines(run_dir: Path) -> list[str]:
    return [line for line in log_lines(run_dir) if line.startswith("dbg: [oldloader:")]


def title_rows(run_dir: Path) -> list[str]:
    """The listed rows, without the log's opening and closing lines, which name its path."""
    path = run_dir / TITLES
    if not path.is_file():
        return []
    return [
        row
        for row in path.read_text(errors="surrogateescape").splitlines()
        if re.match(r"\d+\) ", row)
    ]


def own_problems(entry: Input, run_dir: Path) -> list[str]:
    """What one game must show: its upgraded save, reader positions, the listed title
    and, where the game is not paused, a later date at exit."""
    upgraded = run_dir / "save" / f"{UPGRADED}.sav"
    if not upgraded.is_file():
        return [f"wrote no {UPGRADED}.sav"]
    problems = []
    if not any("Assert point: " in line for line in oldloader_lines(run_dir)):
        problems.append("printed no oldloader assertion positions")
    if entry.name == "oldloader-ttd":
        problems += planted_problems(upgraded)
    if not any(entry.title in row for row in title_rows(run_dir)):
        problems.append(f"listed no {entry.title!r} save")
    exit_save = run_dir / "save/autosave/exit.sav"
    date = core.rows(upgraded, "DATE")[0]
    error_paused = int(date["pause_mode"]) & PAUSE_MODE_ERROR != 0
    if entry.paused:
        # The missing active GRF pauses the game on an error, which `unpause` cannot
        # clear: the exit save is the upgraded save's moment, still paused on the error.
        if not error_paused:
            problems.append("not paused on the missing GRF's error")
        exit_date = core.rows(exit_save, "DATE")[0] if exit_save.is_file() else None
        if exit_date is None or any(
            exit_date[name] != date[name]
            for name in ("date", "date_fract", "tick_counter")
        ):
            problems.append("time passed while paused")
        if exit_date is None or int(exit_date["pause_mode"]) & PAUSE_MODE_ERROR == 0:
            problems.append("error pause cleared at exit")
    elif error_paused or (
        not exit_save.is_file()
        or core.rows(exit_save, "DATE")[0]["date"] <= date["date"]
    ):
        problems.append("date did not advance")
    return problems


def check(
    scenario: Scenario,
    run: core.Run,
    mode: str,
    role: str,
    result: core.Result,
) -> None:
    """Both games' upgraded saves, reader positions and title rows; a running date."""
    run_dir = run["dir"]
    problems = own_problems(by_name()[scenario["oldloader"]], run_dir)
    result["problems"] += [f"{mode}: {role} {problem}" for problem in problems]
    reference = run_dir.parent / "reference"
    upgraded, other = (
        folder / "save" / f"{UPGRADED}.sav" for folder in (run_dir, reference)
    )
    if role != "candidate" or not upgraded.is_file() or not other.is_file():
        return
    if oldloader_lines(reference) != oldloader_lines(run_dir):
        result["problems"].append(f"{mode}: oldloader lines differ")
    if title_rows(reference) != title_rows(run_dir):
        result["problems"].append(f"{mode}: list_saves rows differ")
    for difference in core.compare_saves(other, upgraded):
        result["differences"].append(
            {**difference, "snapshot": f"{mode}/{UPGRADED}.sav"}
        )
