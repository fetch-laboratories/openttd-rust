"""Synthetic TTO, TTD and TTDPatch saves, loaded through the old-savegame reader (#1242).

No save written by TTO, TTD or TTDPatch ships with upstream, so these are written from the
loader's own tables (`src/saveload/oldloader_sl.cpp`): a header whose last two bytes are the
title's checksum, then one run-length stream that starts as zeros of the full length and
gets fields written at the fixed offsets `main_chunk`'s `OCL_ASSERT` entries give. They show
that both games read the same stream the same way, not that real files load (#1041).
"""

from collections.abc import Iterable
from dataclasses import dataclass, field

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
DIFFICULTY = (0, 0, 1, 1, 300, 2, 0, 2, 0, 1, 2, 0, 1, 0, 0, 0, 0)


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
    vehicles: int
    vehicle_size: int
    vehicle_count: int
    subsidies: int
    scroll: int
    difficulty: int


TTD = Layout(
    length=TTD_LENGTH,
    header=TTD_HEADER,
    town=0x264,
    town_size=94,
    town_count=70,
    map1=0x4CBA,
    map2=0x77179,
    vehicles=0x547F2,
    vehicle_size=128,
    vehicle_count=850,
    # Strings, the old hash table, 40 signs of 14 bytes, 256 engines of 28 and 2 bytes.
    subsidies=0x6F0F2 + 500 * 32 + 0x2000 + 40 * 14 + 256 * 28 + 2,
    # After the subsidies and the competitor timeout.
    scroll=0x6F0F2 + 500 * 32 + 0x2000 + 40 * 14 + 256 * 28 + 2 + 8 * 4 + 2,
    # `game_difficulty_chunk`, 34 bytes before the assertion at 0x77130.
    difficulty=0x77130 - 34,
)
TTO = Layout(
    length=TTO_LENGTH,
    header=TTO_HEADER,
    town=0x264,
    town_size=78,
    town_count=80,
    map1=0x3BA6,
    map2=0x4971D,
    vehicles=0x2C746,
    vehicle_size=0x19000 // 800,
    vehicle_count=800,
    subsidies=0x496AE,
    # After the subsidies, the competitor timeout and the monorail bitmask.
    scroll=0x496CE + 2 + 2,
    # 34 bytes before `_old_diff_level`, the last byte before the second map part.
    difficulty=0x4971D - 1 - 34,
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
    save: OldSave, number: int, xy: int, facilities: int, train: int = 0, width: int = 0
) -> None:
    """A station record in the town, owned by nobody, with no goods; `train` and
    `width` give its railway station's north tile and length."""
    size = 126 if save.tto else 142
    base = (0x23BA6 if save.tto else 0x48CBA) + number * size
    record = bytearray(size)
    record[0:2] = xy.to_bytes(2, "little")
    record[10:12] = train.to_bytes(2, "little")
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
