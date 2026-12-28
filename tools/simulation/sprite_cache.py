"""What both games decode, cache and evict of the same sprites, and their palettes (#1401).

A console command loads made-up GRFs in both containers beside the run's base set. An encoder of
its own digests what the sprite loader hands over for every sprite; the command then asks for
sprites wrongly, steps the palette animation and fills a cache too small for all sprites, from
which the next game loop evicts. Its lines and the `sprite` debug lines must match.
"""

import struct
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import NotRequired, cast

from . import core
from .console_adapter import console_adapter
from .newgrf_loading import Raw, Sprite, dword, grf, info, word

NAME = "sprite-cache"
ADAPTER = core.ROOT / "tools/simulation/sprite-cache-console.cpp"

# The colour components of a container version 2 image, and the flags of its type.
RGB, ALPHA, PALETTE = 1, 2, 4
STORED_SIZE, ROWS = 0x02, 0x08
# The GRF's number of each zoom level.
NORMAL, IN_4X, IN_2X, OUT_2X, OUT_4X, OUT_8X = range(6)


class Scenario(core.Scenario):
    sprite_cache: bool
    executables: NotRequired[dict[str, Path]]


class Result(core.Result, total=False):
    """The number of lines the original printed."""

    sprite_cache: int


def pixels(count: int, seed: int) -> bytes:
    """Bytes with repeats for the compression to find, zeros among them."""
    return bytes(
        (i % 7 * 37 + i // 11 * (seed + 1) + seed) & 0xFF if i % 13 else 0
        for i in range(count)
    )


def compress(data: bytes) -> bytes:
    """The GRF compression: runs of plain bytes, and copies of up to 16 earlier ones."""
    out, plain, last, at = bytearray(), bytearray(), dict[bytes, int](), 0

    def flush() -> None:
        while plain:
            run = plain[:128]
            out.append(len(run) & 0x7F)
            out.extend(run)
            del plain[:128]

    while at < len(data):
        source, size = last.get(data[at : at + 3], -1), 0
        if 0 <= at - source < 0x800 and source >= 0:
            while size < 16 and at + size < len(data):
                if data[source + size] != data[at + size]:
                    break
                size += 1
        step = size if size >= 3 else 1
        if size >= 3:
            flush()
            offset = at - source
            out += bytes(((-size & 0x1F) << 3 | offset >> 8, offset & 0xFF))
        else:
            plain.append(data[at])
        for index in range(at, at + step):
            last[data[index : index + 3]] = index
        at += step
    flush()
    return bytes(out)


def rows(width: int, height: int, bpp: int, seed: int, container: int) -> bytes:
    """The decompressed data of a sprite whose rows leave out transparent pixels."""
    is_wide = container == 2 and width > 256
    longest = 0x7FFF if is_wide else 0x7F
    encoded = []
    for y in range(height):
        row, x = b"", y % 5
        while True:
            length = min(longest, max(0, width - x), 3 + (y * 7 + x) % 150)
            is_last = x + length + 4 >= width
            flag = (longest + 1) * is_last
            row += struct.pack("<HH" if is_wide else "BB", length | flag, x)
            row += pixels(length * bpp, seed + y)
            if is_last:
                break
            x += length + 2
        encoded.append(row)
    for size, code in ((2, "<H"), (4, "<I")):
        table, at = b"", size * height
        for row in encoded:
            table += struct.pack(code, at) if at < 1 << 8 * size else bytes(size)
            at += len(row)
        if size == 4 or container == 1 or at <= 0xFFFF:
            break
    return table + b"".join(encoded)


def old(
    width: int,
    height: int,
    offsets: tuple[int, int] = (0, 0),
    kind: int = 1,
    data: bytes | None = None,
) -> Raw:
    """A sprite of container version 1. Its size is that of `data` decompressed, or with
    `STORED_SIZE` that of `data` as stored."""
    if data is None:
        data = (
            rows(width, height, 1, width, 1)
            if kind & ROWS
            else pixels(width * height, width)
        )
        stream = compress(data)
    else:
        stream = data if kind & STORED_SIZE else compress(data)
    size = len(stream) if kind & STORED_SIZE else len(data)
    header = bytes((kind, height)) + struct.pack("<Hhh", width, *offsets)
    return Raw(word(size + 8) + header + stream)


@dataclass(frozen=True)
class Image:
    """An image of a sprite in container version 2; the fields after `kind` replace what
    follows from the others, to make it corrupt."""

    zoom: int
    colours: int
    width: int
    height: int
    offsets: tuple[int, int] = (0, 0)
    kind: int = 0
    data: bytes | None = None
    size: int | None = None
    more: int = 0

    def record(self) -> bytes:
        bpp = 3 * (self.colours & RGB) + (self.colours >> 1 & 1) + (self.colours >> 2)
        data = self.data
        if data is None:
            data = (
                rows(self.width, self.height, bpp, self.zoom, 2)
                if self.kind & ROWS
                else pixels(self.width * self.height * bpp, self.zoom + self.colours)
            )
        body = bytes((self.colours | self.kind, self.zoom))
        body += struct.pack("<HHhh", self.height, self.width, *self.offsets)
        if self.kind & ROWS:
            body += dword(len(data) if self.size is None else self.size)
        body += compress(data)
        return dword(len(body) + self.more) + body


# An entry of the sprite section that is no image.
OTHER = dword(3) + b"\xff\x00\x00"
RECOLOUR = bytes(1) + bytes((i * 5 + 3) & 0xFF for i in range(256))
RECOLOURS: tuple[Sprite, ...] = (RECOLOUR[:17], RECOLOUR, RECOLOUR + b"more")

OLD: tuple[Sprite, ...] = (
    old(1, 1),
    old(13, 7, (-6, -3)),
    old(70, 90, (-31, 5)),
    old(64, 31, (-31, 0), kind=ROWS | 1),
    old(200, 20, (-100, -10), kind=ROWS | 1),
    old(300, 9, kind=ROWS | 1, data=rows(250, 9, 1, 3, 1)),
    old(33, 12, kind=STORED_SIZE | 1),
    old(9, 9, data=pixels(100, 9)),
    # Corrupt ones: a run and a copy past the end, a copy from before the start, a row and a run
    # outside the data, too few bytes, and too wide.
    old(4, 4, kind=STORED_SIZE | 1, data=b"\x20" + pixels(32, 1)),
    old(4, 4, kind=STORED_SIZE | 1, data=b"\x0a" + pixels(10, 1) + b"\x80\x05"),
    old(4, 4, kind=STORED_SIZE | 1, data=b"\x04" + pixels(4, 1) + b"\xf0\x09"),
    old(4, 2, kind=ROWS | 1, data=word(4) + word(60000) + b"\x80\x00\x80\x00"),
    old(4, 2, kind=ROWS | 1, data=word(4) + word(6) + b"\x80\x00\x85\x00abcdefgh"),
    old(9, 9, data=pixels(60, 9)),
    old(40000, 1, kind=STORED_SIZE | 1, data=b"\x01a"),
    # An empty one, which is no sprite.
    Raw(word(1) + b"\xff\x00"),
    *RECOLOURS,
    old(5, 5, (2, 2)),
)


@dataclass(frozen=True)
class New:
    """A sprite of the sprite section, by its images and other entries."""

    images: Sequence[Image | bytes] = field(default_factory=tuple)


ALL = RGB | ALPHA | PALETTE
NEW: tuple[New, ...] = (
    # Each colour format, and each zoom level alone.
    *(
        New([Image(NORMAL, colours, 21, 10, (-10, -4), kind)])
        for colours in range(1, 8)
        for kind in (0, ROWS)
    ),
    *(
        New([Image(zoom, colours, 37, 18, (-17, 3))])
        for zoom in range(6)
        for colours in (PALETTE, ALL)
    ),
    # Several together, whose offsets need padding on each side.
    New(
        [
            Image(NORMAL, PALETTE, 20, 10, (-9, -5)),
            Image(IN_2X, PALETTE, 41, 22, (-21, -9)),
            Image(IN_4X, PALETTE, 70, 47, (-30, -23)),
            Image(OUT_2X, PALETTE, 12, 4, (-3, -4)),
        ]
    ),
    New(
        [
            Image(NORMAL, PALETTE, 20, 10, (-9, -5)),
            Image(NORMAL, ALL, 23, 9, (-12, -5)),
            Image(IN_4X, ALL, 80, 50, (-41, -20)),
            Image(OUT_8X, ALL, 5, 5, (-1, -2)),
        ]
    ),
    New([Image(IN_4X, RGB | ALPHA, 30, 30), Image(IN_2X, RGB | ALPHA, 15, 15)]),
    New([Image(IN_2X, PALETTE, 15, 15, (3, 3)), Image(NORMAL, PALETTE, 8, 8)]),
    # A zoom level that comes twice, another after it, one that is not known, and no image.
    New(
        [
            Image(NORMAL, PALETTE, 10, 10),
            Image(NORMAL, PALETTE, 12, 12),
            Image(IN_2X, PALETTE, 25, 25),
            Image(IN_2X, ALL, 25, 25),
            Image(IN_2X, ALL, 26, 26),
            Image(NORMAL, ALL, 12, 12),
        ]
    ),
    New([Image(9, PALETTE, 10, 10), Image(NORMAL, PALETTE, 11, 11)]),
    New([Image(NORMAL, PALETTE, 10, 10), OTHER]),
    # Runs with long headers, and rows with long offsets.
    New([Image(NORMAL, PALETTE, 300, 12, (-150, 0), ROWS)]),
    New([Image(NORMAL, ALL, 257, 90, (0, -45), ROWS)]),
    New([Image(NORMAL, ALL, 200, 100, (0, 0), ROWS)]),
    # Corrupt ones: too much data, too wide, another length, a row and a run outside the data,
    # and too few bytes.
    New([Image(NORMAL, PALETTE, 4, 4, kind=ROWS, size=0x5000000)]),
    New([Image(NORMAL, PALETTE, 40000, 1, data=b"a")]),
    New([Image(NORMAL, PALETTE, 1, 40000, data=b"a")]),
    New([Image(NORMAL, PALETTE, 4, 4, more=2)]),
    New(
        [Image(NORMAL, PALETTE, 4, 1, kind=ROWS, data=word(60000) + b"\x80\x00"), OTHER]
    ),
    New([Image(NORMAL, PALETTE, 4, 1, kind=ROWS, data=word(2) + b"\x85\x00abcdefgh")]),
    New([Image(NORMAL, PALETTE, 9, 9, data=pixels(60, 9))]),
    New([Image(NORMAL, ALL, 9, 9, data=pixels(60, 9)), Image(NORMAL, PALETTE, 9, 9)]),
)


def file(identifier: bytes, sprites: Sequence[Sprite], container: int) -> bytes:
    """A GRF whose sprites are one set of a train."""
    count = b"\xff" + word(len(sprites))
    return grf([info(identifier), b"\x01\x00\x01" + count, *sprites], container)


def new_file(identifier: bytes) -> bytes:
    def reference(ident: int) -> Raw:
        return Raw(dword(4) + b"\xfd" + dword(ident))

    # Two numbers of one sprite, one without a sprite, and the one of no sprite.
    idents = [*range(1, len(NEW) + 1), 3, 5000, 0]
    empty = Raw(dword(1) + b"\xff\x00")
    sprites = [*(reference(i) for i in idents), empty, *RECOLOURS, reference(1)]
    contents = file(identifier, sprites, 2)
    section = b"".join(
        dword(ident) + (image.record() if isinstance(image, Image) else image)
        for ident, sprite in enumerate(NEW, 1)
        for image in sprite.images
    )
    # The section that `grf` wrote is empty: its end alone.
    return contents[:-4] + section + dword(0)


def fixtures(folder: Path) -> None:
    folder.mkdir(parents=True, exist_ok=True)
    for index, palette in enumerate(("dos", "win")):
        (folder / f"{palette}-1.grf").write_bytes(file(b"SC1%d" % index, OLD, 1))
        (folder / f"{palette}-2.grf").write_bytes(new_file(b"SC2%d" % index))


def scenarios(_soak: bool) -> list[Scenario]:
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1401,
            "map_log2": 6,
            "ticks": 5,
            "land_generator": 0,
            "short_checkpoint": True,
            "prepare_only": True,
            "sprite_cache": True,
        }
    ]


def game_args(_scenario: Scenario) -> list[str]:
    return ["-d", "sprite=6"]


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(build, folder, env, ADAPTER, "sprite_cache")


# What the original must print, so that no part of the scenario goes blind.
EXPECTED = (
    *(
        f"[{line}] Loading corrupted sprite"
        for line in (66, 80, 88, 91, 126, 152, 179, 240, 326, 344)
    ),
    "unused extra bytes",
    "Ignoring duplicate zoom level",
    "DeleteEntriesFromSpriteCache",
    "Tried to load recolour sprite",
    "Tried to load non-existing sprite",
    "SPRITES complete",
)


def observed(log: Sequence[str]) -> list[str]:
    """The console's lines, and the debug lines about sprites without their time."""
    return [
        line if line.startswith("SPRITES ") else line[line.index("[sprite:") :]
        for line in log
        if line.startswith("SPRITES ") or "[sprite:" in line
    ]


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    folder = job.out / scenario["name"] / "input"
    fixtures(folder / "grfs")
    executables = job.prepared_console("sprite_cache", adapter, folder)
    capture = cast(
        core.Scenario,
        {**scenario, "console": [f'sprite_cache_scenario "{folder / "grfs"}"']},
    )
    runs = job.capture_pair(capture, executables, folder)
    reference, candidate = (observed(runs[role]["log"]) for role in core.ROLES)
    if any(runs[role]["exit"] for role in core.ROLES):
        raise RuntimeError(f"exits {[runs[role]['exit'] for role in core.ROLES]}")
    missing = [text for text in EXPECTED if not any(text in line for line in reference)]
    if missing:
        raise RuntimeError(f"the original did not print {missing}")
    if reference != candidate:
        difference = core.first_difference(reference, candidate)
        raise RuntimeError(f"sprites differ: {difference}")
    result["sprite_cache"] = len(reference)
    return scenario
