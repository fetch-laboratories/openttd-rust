"""PNG and BMP files for the heightmap reader, written byte by byte (#1405).

The files include every kind of image the game reads and one for each rule by which it
refuses a file or accepts a damaged one. What a file expects was read from the original,
which prints libpng's messages on `stderr`.
"""

import functools
import random
import struct
import zlib
from collections.abc import Iterable, Sequence
from dataclasses import dataclass, replace
from itertools import batched

Colour = tuple[int, int, int]
GREY, RGB, PALETTE, GREY_ALPHA, RGBA = 0, 2, 3, 4, 6
CHANNELS = {GREY: 1, RGB: 3, PALETTE: 1, GREY_ALPHA: 2, RGBA: 4}
SIGNATURE = b"\x89PNG\r\n\x1a\n"
# Each pass of Adam7: its first column and row, and the steps to the next.
ADAM7 = (
    (0, 0, 8, 8),
    (4, 0, 8, 8),
    (0, 4, 4, 8),
    (2, 0, 4, 4),
    (0, 2, 2, 4),
    (1, 0, 2, 2),
    (0, 1, 1, 2),
)


@dataclass(frozen=True)
class Input:
    """A file, and what both games make of it."""

    # None: there is no such file.
    data: bytes | None
    # What `GetHeightmapDimensions` reads; None: it fails, and so does the load.
    size: tuple[int, int] | None
    loads: bool = True
    # libpng's lines on `stderr` for one read.
    said: tuple[str, ...] = ()
    # Its warnings about ancillary chunks, which the game never reads. The candidate does
    # not look into them.
    ancillary: tuple[str, ...] = ()


def png_chunk(kind: bytes, data: bytes) -> bytes:
    body = kind + data
    return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))


def damaged(chunk: bytes) -> bytes:
    """The chunk with a wrong CRC."""
    return chunk[:-1] + bytes([chunk[-1] ^ 1])


def packed(row: Sequence[int], depth: int) -> bytes:
    """A row of samples, each in `depth` bits."""
    if depth == 16:
        return struct.pack(f">{len(row)}H", *row)
    if depth == 8:
        return bytes(row)
    bits = "".join(format(v, f"0{depth}b") for v in row)
    bits += "0" * (-len(bits) % 8)
    return int(bits, 2).to_bytes(len(bits) // 8, "big")


def paeth(a: int, b: int, c: int) -> int:
    distance = {side: abs(a + b - c - side) for side in (c, b, a)}
    return min((a, b, c), key=lambda side: distance[side])


def filtered(kind: int, row: bytes, above: bytes, step: int) -> bytes:
    """A row of a pass with its filter byte. `step` is a pixel's size in whole bytes."""
    if kind == 0:
        return b"\0" + row
    out = bytearray([kind])
    for i, value in enumerate(row):
        a = row[i - step] if i >= step else 0
        c = above[i - step] if i >= step else 0
        b = above[i]
        guess = {1: a, 2: b, 3: (a + b) // 2, 4: paeth(a, b, c)}[kind]
        out.append((value - guess) % 256)
    return bytes(out)


@dataclass(frozen=True)
class Image:
    """An image; each row lists its samples, `CHANNELS[colour]` for a pixel."""

    width: int
    height: int
    depth: int
    colour: int
    samples: Sequence[Sequence[int]]
    palette: list[Colour] | None = None
    interlaced: bool = False
    # Row `n` of a pass has filter `filters[n % len(filters)]`.
    filters: tuple[int, ...] = (0,)

    def header(self, **changes: int) -> bytes:
        fields = {
            "width": self.width,
            "height": self.height,
            "depth": self.depth,
            "colour": self.colour,
            "compression": 0,
            "filter": 0,
            "interlace": int(self.interlaced),
        } | changes
        return png_chunk(b"IHDR", struct.pack(">IIBBBBB", *fields.values()))

    def passes(self) -> Iterable[list[Sequence[int]]]:
        """The rows of samples of each pass."""
        channels = CHANNELS[self.colour]
        if not self.interlaced:
            yield list(self.samples)
            return
        for left, top, across, down in ADAM7:
            yield [
                [s for x in pixels[left::across] for s in x]
                for row in self.samples[top::down]
                for pixels in (list(batched(row, channels)),)
                if len(pixels) > left
            ]

    def raw(self) -> bytes:
        """The filtered rows, which the image's data compresses."""
        step = max(1, CHANNELS[self.colour] * self.depth // 8)
        out = []
        for number, rows in enumerate(self.passes()):
            above = b""
            for n, samples in enumerate(rows):
                row = packed(samples, self.depth)
                kind = self.filters[(n + number) % len(self.filters)]
                out.append(filtered(kind, row, above or bytes(len(row)), step))
                above = row
        return b"".join(out)

    def plte(self) -> bytes:
        if self.palette is None:
            return b""
        return png_chunk(b"PLTE", b"".join(bytes(c) for c in self.palette))

    def file(
        self,
        *,
        header: bytes | None = None,
        plte: bytes | None = None,
        before: bytes = b"",
        idat: bytes | None = None,
        after: bytes = b"",
        end: bytes | None = None,
    ) -> bytes:
        """The PNG file, with the parts given in place of its own or between them."""
        return b"".join(
            (
                SIGNATURE,
                self.header() if header is None else header,
                self.plte() if plte is None else plte,
                before,
                png_chunk(b"IDAT", zlib.compress(self.raw())) if idat is None else idat,
                after,
                png_chunk(b"IEND", b"") if end is None else end,
            )
        )


def png_file(
    width: int,
    height: int,
    depth: int,
    colour: int,
    samples: Sequence[Sequence[int]],
    palette: list[Colour] | None = None,
) -> bytes:
    """A filter-0 PNG; each row lists its samples, packed to `depth` bits."""
    return Image(width, height, depth, colour, samples, palette).file()


def bmp_header(
    width: int,
    height: int,
    bpp: int,
    palette: Sequence[Colour],
    *,
    size: int = 40,
    planes: int = 1,
    compression: int = 0,
    colours: int | None = None,
    gap: int = 0,
) -> bytes:
    """All of a BMP before its pixels. `size` is the info header's and `gap` moves the
    offset of the pixels away from the end of the palette."""
    if size == 12:
        info = struct.pack("<IHHHH", size, width, height, planes, bpp)
        table = b"".join(bytes((b, g, r)) for r, g, b in palette)
    else:
        count = len(palette) if colours is None else colours
        info = struct.pack(
            "<IIIHHIIiiII",
            *(size, width, height, planes, bpp, compression, 0, 0, 0, count, 0),
        ).ljust(size, b"\0")
        table = b"".join(bytes((b, g, r, 0)) for r, g, b in palette)
    offset = 14 + len(info) + len(table) + gap
    return struct.pack("<2sIHHI", b"BM", 0, 0, 0, offset) + info + table


def bmp_pixels(bpp: int, indices: Iterable[Sequence[int]]) -> bytes:
    """Bottom-up uncompressed lines."""
    pixels = b""
    for row in reversed(list(indices)):
        if bpp == 24:
            line = b"".join(bytes((v, (v * 3) % 256, (v * 7) % 256)) for v in row)
        else:
            line = packed(row, bpp)
        pixels += line + bytes(-len(line) % 4)
    return pixels


W, H = 9, 5
BLACK_WHITE: list[Colour] = [(0, 0, 0), (255, 255, 255)]
GREY16: list[Colour] = [(17 * i, 17 * i, 17 * i) for i in range(16)]
COLOUR16: list[Colour] = [(255 - 16 * i, 40 + 8 * i, (90 * i) % 256) for i in range(16)]
COLOUR256: list[Colour] = [(i, (i * 5) % 256, (255 - i)) for i in range(256)]


def grid(limit: int, width: int = W, height: int = H) -> list[list[int]]:
    return [[(x * 7 + y * 13) % limit for x in range(width)] for y in range(height)]


def picture(
    width: int, height: int, depth: int, colour: int, *, interlaced: bool = False
) -> Image:
    """An image of a legal kind that has rows of all five filters where it can."""
    channels = CHANNELS[colour]
    limit = 1 << depth
    samples = [
        [(x * 37 + y * y * 11 + x * y) % limit for x in range(width * channels)]
        for y in range(height)
    ]
    if depth == 16:
        samples = [[(v * 1237) % limit for v in row] for row in samples]
    palette = COLOUR256[:limit] if colour == PALETTE else None
    filters = (4, 3, 2, 1, 0)
    return Image(width, height, depth, colour, samples, palette, interlaced, filters)


KINDS = (
    *((GREY, depth) for depth in (1, 2, 4, 8, 16)),
    *((PALETTE, depth) for depth in (1, 2, 4, 8)),
    *((colour, depth) for colour in (RGB, GREY_ALPHA, RGBA) for depth in (8, 16)),
)
KIND_NAMES = {
    GREY: "grey",
    RGB: "rgb",
    PALETTE: "palette",
    GREY_ALPHA: "grey-alpha",
    RGBA: "rgba",
}


def read_pngs() -> dict[str, Input]:
    """Sound files: each colour type and depth, and small interlaced images."""
    found = {
        f"{KIND_NAMES[colour]}{depth}{'-interlaced' * interlaced}.png": Input(
            picture(11, 13, depth, colour, interlaced=interlaced).file(), (11, 13)
        )
        for colour, depth in KINDS
        for interlaced in (False, True)
    }
    # An image without a column or a row in some of the passes.
    for width in range(1, 6):
        for height in range(1, 6):
            depth = (1, 2, 4, 8)[(width + height) % 4]
            image = picture(width, height, depth, GREY, interlaced=True)
            found[f"interlaced-{width}x{height}.png"] = Input(
                image.file(), (width, height)
            )
    # Data that does not compress, in one chunk longer than a read of the file.
    noise = random.Random(1405)
    samples = [[noise.randrange(256) for _ in range(150)] for _ in range(150)]
    found["noise.png"] = Input(png_file(150, 150, 8, GREY, samples), (150, 150))
    found |= {
        "palette-grey16.png": Input(
            png_file(W, H, 4, PALETTE, grid(16), GREY16), (W, H)
        ),
        "palette-colour16.png": Input(
            png_file(W, H, 4, PALETTE, grid(16), COLOUR16), (W, H)
        ),
    }
    return found


def refused(data: bytes, *said: str) -> Input:
    return Input(data, None, False, said)


def png_error(message: str) -> str:
    return f"libpng error: {message}"


def png_warning(message: str) -> str:
    return f"libpng warning: {message}"


KNOWN_ANCILLARY = (
    *("bKGD", "cHRM", "eXIf", "gAMA", "hIST", "iCCP", "iTXt", "oFFs", "pCAL"),
    *("pHYs", "sBIT", "sCAL", "sPLT", "sRGB", "tEXt", "tIME", "tRNS", "zTXt"),
)


def refused_pngs(grey: Image, colours: Image, rgb: Image) -> dict[str, Input]:
    """A file for each rule of libpng that refuses one."""
    sound = grey.file()
    stream = zlib.compress(grey.raw())
    idat = png_chunk(b"IDAT", stream)
    end = png_chunk(b"IEND", b"")

    def invalid(reason: str, **changes: int) -> Input:
        return refused(
            grey.file(header=grey.header(**changes)),
            png_warning(reason),
            png_error("Invalid IHDR data"),
        )

    combination = "Invalid color type/bit depth combination in IHDR"
    # The window of the stream's header, with its check bits put right.
    window = 0x88 << 8
    window += 31 - window % 31
    found = {
        "corrupt.png": refused(
            SIGNATURE + b"\0" * 24, png_error("[00][00][00][00]: invalid chunk type")
        ),
        "signature.png": refused(b"\x88" + sound[1:], png_error("Not a PNG file")),
        "line-ends.png": refused(
            sound.replace(b"\r\n", b"\n", 1),
            png_error("PNG file corrupted by ASCII conversion"),
        ),
        "empty.png": refused(b"", png_error("Read Error")),
        "chunk-length.png": refused(
            grey.file(before=b"\x80\0\0\0tEXt"),
            png_error("PNG unsigned integer out of range"),
        ),
        "chunk-name.png": refused(
            grey.file(before=png_chunk(b"t3Xt", b"")),
            png_error("t[33]Xt: invalid chunk type"),
        ),
        "header-crc.png": refused(
            grey.file(header=damaged(grey.header())), png_error("IHDR: CRC error")
        ),
        "palette-crc.png": refused(
            colours.file(plte=damaged(colours.plte())), png_error("PLTE: CRC error")
        ),
        "data-crc.png": refused(
            grey.file(idat=damaged(idat)), png_error("IDAT: CRC error")
        ),
        "end-crc.png": refused(
            grey.file(end=damaged(end)), png_error("IEND: CRC error")
        ),
        "critical.png": refused(
            grey.file(before=png_chunk(b"ABCD", b"xyz")),
            png_error("ABCD: unhandled critical chunk"),
        ),
        "critical-behind.png": refused(
            grey.file(after=png_chunk(b"ABCD", b"xyz")),
            png_error("ABCD: unhandled critical chunk"),
        ),
        "header-twice.png": refused(
            grey.file(before=grey.header()), png_error("IHDR: out of place")
        ),
        "header-behind.png": refused(
            grey.file(after=grey.header()), png_error("IHDR: out of place")
        ),
        "header-length.png": refused(
            grey.file(header=png_chunk(b"IHDR", bytes(12))),
            png_error("IHDR: invalid"),
        ),
        "header-side.png": refused(
            grey.file(header=grey.header(width=1 << 31)),
            png_error("PNG unsigned integer out of range"),
        ),
        "no-width.png": invalid("Image width is zero in IHDR", width=0),
        "no-height.png": invalid("Image height is zero in IHDR", height=0),
        "width-limit.png": invalid(
            "Image width exceeds user limit in IHDR", width=1000001
        ),
        "height-limit.png": invalid(
            "Image height exceeds user limit in IHDR", height=1000001
        ),
        "depth.png": invalid("Invalid bit depth in IHDR", depth=3),
        "colour-type.png": invalid("Invalid color type in IHDR", colour=5),
        "depth-of-rgb.png": invalid(combination, depth=4, colour=RGB),
        "depth-of-palette.png": invalid(combination, depth=16, colour=PALETTE),
        "interlace.png": invalid("Unknown interlace method in IHDR", interlace=2),
        "compression.png": invalid("Unknown compression method in IHDR", compression=1),
        "filter-method.png": refused(
            grey.file(header=grey.header(filter=1)),
            png_warning("Unknown filter method in IHDR"),
            png_warning("Invalid filter method in IHDR"),
            png_error("Invalid IHDR data"),
        ),
        "all-of-header.png": refused(
            grey.file(
                header=grey.header(
                    width=0,
                    height=0,
                    depth=0,
                    colour=7,
                    compression=9,
                    filter=9,
                    interlace=9,
                )
            ),
            png_warning("Image width is zero in IHDR"),
            png_warning("Image height is zero in IHDR"),
            png_warning("Invalid bit depth in IHDR"),
            png_warning("Invalid color type in IHDR"),
            png_warning("Unknown interlace method in IHDR"),
            png_warning("Unknown compression method in IHDR"),
            png_warning("Unknown filter method in IHDR"),
            png_warning("Invalid filter method in IHDR"),
            png_error("Invalid IHDR data"),
        ),
        "no-palette.png": refused(
            colours.file(plte=b""), png_error("IDAT: Missing PLTE before IDAT")
        ),
        "palette-long.png": refused(
            colours.file(plte=png_chunk(b"PLTE", bytes(771))),
            png_error("PLTE: invalid"),
        ),
        "palette-uneven.png": refused(
            colours.file(plte=png_chunk(b"PLTE", bytes(10))),
            png_error("PLTE: invalid"),
        ),
        "palette-empty.png": refused(
            colours.file(plte=png_chunk(b"PLTE", b"")), png_error("Invalid palette")
        ),
        "palette-empty-rgb.png": refused(
            rgb.file(plte=png_chunk(b"PLTE", b"")), png_error("Invalid palette")
        ),
        "palette-twice.png": refused(
            colours.file(before=colours.plte()), png_error("PLTE: duplicate")
        ),
        "palette-behind.png": refused(
            colours.file(after=colours.plte()), png_error("PLTE: duplicate")
        ),
        "palette-twice-grey.png": refused(
            grey.file(plte=colours.plte(), after=colours.plte()),
            png_warning("PLTE: ignored in grayscale PNG"),
            png_error("PLTE: duplicate"),
        ),
        # Longer than libpng's limit for a chunk, and than the file.
        "palette-huge.png": refused(
            colours.file(plte=struct.pack(">I", 9000000) + b"PLTE"),
            png_warning("PLTE: chunk data is too large"),
            png_error("Read Error"),
        ),
        "filter5.png": refused(
            grey.file(idat=png_chunk(b"IDAT", zlib.compress(b"\5" + grey.raw()[1:]))),
            png_error("bad adaptive filter value"),
        ),
        "window.png": refused(
            grey.file(idat=png_chunk(b"IDAT", window.to_bytes(2, "big") + stream[2:])),
            png_error("IDAT: invalid window size (libpng)"),
        ),
        "dictionary.png": refused(
            grey.file(idat=png_chunk(b"IDAT", b"\x78\xbb\0\0\0\1" + stream[2:])),
            png_error("IDAT: missing LZ dictionary"),
        ),
        "stream-header.png": refused(
            grey.file(idat=png_chunk(b"IDAT", b"\x78\x9d" + stream[2:])),
            png_error("IDAT: incorrect header check"),
        ),
        "stream-damaged.png": refused(
            grey.file(idat=png_chunk(b"IDAT", stream[:2] + b"\x07" + stream[3:])),
            png_error("IDAT: invalid block type"),
        ),
        "stream-short.png": refused(
            grey.file(idat=png_chunk(b"IDAT", stream[:-9])),
            png_error("Not enough image data"),
        ),
        "rows-short.png": refused(
            grey.file(idat=png_chunk(b"IDAT", zlib.compress(grey.raw()[:-1]))),
            png_error("Not enough image data"),
        ),
        # The stream's end is missing, though each row is there.
        "stream-unended.png": refused(
            grey.file(idat=png_chunk(b"IDAT", stream[:-4])),
            png_error("Not enough image data"),
        ),
        "stream-interrupted.png": refused(
            grey.file(
                idat=png_chunk(b"IDAT", stream[:9])
                + png_chunk(b"tIME", bytes(7))
                + png_chunk(b"IDAT", stream[9:])
            ),
            png_error("Not enough image data"),
        ),
        "checksum.png": refused(
            grey.file(idat=png_chunk(b"IDAT", stream[:-1] + b"\0")),
            png_error("IDAT: incorrect data check"),
        ),
        "no-end.png": refused(grey.file(end=b""), png_error("Read Error")),
        "cut-in-header.png": refused(sound[:20], png_error("Read Error")),
        "cut-in-data.png": refused(sound[:-20], png_error("Read Error")),
        # Damaged after it is known to be too large: the damage is what counts.
        "wide-damaged.png": refused(
            replace(grey, width=8193, height=1, samples=[[7] * 8193]).file(
                idat=png_chunk(b"IDAT", stream)
            ),
            png_error("Not enough image data"),
        ),
        "wide.png": refused(png_file(8193, 1, 1, GREY, [[1, 0] * 4096 + [1]])),
        "high-interlaced.png": refused(
            Image(1, 8193, 8, GREY, [[7]] * 8193, interlaced=True).file()
        ),
        "missing.png": Input(None, None, False),
    }
    late = {
        "PLTE": "PLTE: missing IHDR",
        "IDAT": "IDAT: Missing IHDR before IDAT",
        "IEND": "IEND: out of place",
        **{name: f"{name}: missing IHDR" for name in KNOWN_ANCILLARY},
    }
    for name, said in late.items():
        first = png_chunk(name.encode(), bytes(3))
        found[f"{name}-first.png"] = refused(
            grey.file(header=first + grey.header()), png_error(said)
        )
    return found


def accepted_pngs(grey: Image, colours: Image, rgb: Image) -> dict[str, Input]:
    """Damaged files that libpng reads nevertheless, most of them with a warning."""
    stream = zlib.compress(grey.raw())

    def read(data: bytes, *said: str, ancillary: tuple[str, ...] = ()) -> Input:
        # The three images have one size.
        size = grey.width, grey.height
        warnings = tuple(map(png_warning, said))
        return Input(data, size, True, warnings, tuple(map(png_warning, ancillary)))

    def pieces(*parts: bytes) -> bytes:
        return b"".join(png_chunk(b"IDAT", part) for part in parts)

    return {
        "text.png": read(grey.file(before=png_chunk(b"tEXt", b"Title\0Hills"))),
        "unknown-first.png": read(
            grey.file(header=png_chunk(b"prVt", b"x") + grey.header())
        ),
        "text-crc.png": read(
            grey.file(before=damaged(png_chunk(b"tEXt", b"Title\0Hills"))),
            ancillary=("tEXt: CRC error",),
        ),
        "unknown-crc.png": read(
            grey.file(after=damaged(png_chunk(b"prVt", b"x"))),
            ancillary=("prVt: CRC error",),
        ),
        "ancillary-content.png": read(
            rgb.file(
                before=png_chunk(b"gAMA", bytes(3))
                + png_chunk(b"sBIT", bytes(7))
                + png_chunk(b"eXIf", b"none of it")
                + png_chunk(b"iCCP", b"profile\0\0" + bytes(100))
                + png_chunk(b"zTXt", b"key\0\0not a stream")
                + png_chunk(b"tRNS", bytes(1)),
                after=png_chunk(b"pHYs", bytes(9)),
            ),
            ancillary=(
                "gAMA: invalid",
                "sBIT: invalid",
                "eXIf: incorrect byte-order specifier",
                "iCCP: unknown compression method",
                "zTXt: incorrect header check",
                "tRNS: invalid",
                "pHYs: out of place",
            ),
        ),
        "palette-in-grey.png": read(
            grey.file(plte=png_chunk(b"PLTE", bytes(5))),
            "PLTE: ignored in grayscale PNG",
        ),
        "palette-in-rgb.png": read(rgb.file(plte=colours.plte())),
        "palette-long-rgb.png": read(
            rgb.file(plte=png_chunk(b"PLTE", bytes(771))), "PLTE: invalid"
        ),
        "palette-uneven-rgb.png": read(
            rgb.file(plte=png_chunk(b"PLTE", bytes(4))), "PLTE: invalid"
        ),
        "palettes-behind-rgb.png": read(
            rgb.file(after=colours.plte() * 2),
            "PLTE: out of place",
            "PLTE: out of place",
        ),
        "palette-behind-crc.png": refused(
            rgb.file(after=damaged(colours.plte())), png_error("PLTE: CRC error")
        ),
        # Cut to the 16 entries that the depth has.
        "palette-cut.png": read(
            colours.file(
                plte=png_chunk(b"PLTE", b"".join(map(bytes, COLOUR256[90:120])))
            )
        ),
        "end-data.png": read(
            grey.file(end=png_chunk(b"IEND", b"data")), "IEND: invalid"
        ),
        "behind-end.png": read(grey.file() + b"\0" * 9),
        "pieces.png": read(grey.file(idat=pieces(*(bytes([b]) for b in stream)))),
        "empty-pieces.png": read(
            grey.file(idat=pieces(b"", stream[:20], b"", b"", stream[20:], b""))
        ),
        # A wrong checksum that starts a chunk is read after the last row.
        "checksum-behind.png": read(
            grey.file(idat=pieces(stream[:-4], b"\0\0\0\0")),
            "IDAT: incorrect data check",
        ),
        "checksum-split.png": read(
            grey.file(idat=pieces(stream[:-2], b"\0\0")),
            "IDAT: incorrect data check",
        ),
        "stream-long.png": read(
            grey.file(idat=pieces(stream + b"more")), "IDAT: Extra compressed data"
        ),
        "rows-long.png": read(
            grey.file(idat=pieces(zlib.compress(grey.raw() + bytes(3000)))),
            "IDAT: Too much image data",
        ),
        "data-behind.png": read(
            grey.file(idat=pieces(stream, b"more")),
        ),
        "data-behind-text.png": read(
            grey.file(after=png_chunk(b"tEXt", b"Title\0Hills") + pieces(b"", b"more")),
            "IDAT: ..Too many IDATs found",
            "IDAT: ..Too many IDATs found",
        ),
    }


def rle(bpp: int, stream: bytes, **changes: int) -> bytes:
    """A compressed bitmap: compression 1 has 8 bits a pixel, and 2 has 4."""
    palette = COLOUR256 if bpp == 8 else COLOUR16
    compression = {8: 1, 4: 2}[bpp]
    return bmp_header(W, H, bpp, palette, compression=compression, **changes) + stream


def compressed_bmps() -> dict[str, Input]:
    """Both compressions, with each escape and each way out of them."""
    size = W, H
    line, end = b"\0\0", b"\0\1"
    # An encoded run longer than the line, as some programs write.
    long = b"\x0c\x4b"
    found = {}
    for bpp in (4, 8):
        # Five pixels of data, which end on an odd byte.
        five = b"\0\5" + (b"\x12\x34\x50\0" if bpp == 4 else b"\1\2\3\4\5\0")
        four = b"\0\4" + (b"\x67\x89" if bpp == 4 else b"\6\7\x08\x09")
        three = b"\0\3" + (b"\xab\xc0" if bpp == 4 else b"\x0a\x0b\x0c\0")
        streams = {
            "whole": (
                b"".join(
                    (
                        *(five, b"\4\x21", line, long, line),
                        *(b"\1\x35", five, b"\3\x7e", line),
                        *(four, five, line, b"\5\x9d", four, end),
                    )
                ),
                True,
            ),
            # The bitmap ends when its last line is full, without an escape.
            "unended": ((long + line) * 4 + long, True),
            "early-end": (three + line + b"\2\x44" + end, True),
            "delta": (
                b"\2\x11" + b"\0\2\3\1" + b"\2\x22" + b"\0\2\0\2" + three + end,
                True,
            ),
            "delta-aside": (b"\0\2\x09\0" + end, False),
            "delta-below": (b"\0\2\0\5" + end, False),
            "delta-cut": (b"\0\2", False),
            "data-overrun": (b"\6\x11" + four + end, False),
            "data-cut": (b"\0\5\x12", False),
            "too-many-lines": (line * 5 + end, False),
            "cut": (five, False),
        }
        for name, (stream, loads) in streams.items():
            found[f"rle{bpp}-{name}.bmp"] = Input(rle(bpp, stream), size, loads)
    return found


def bmps() -> dict[str, Input]:
    size = W, H

    def plain(
        bpp: int, palette: Sequence[Colour], width: int = W, **changes: int
    ) -> bytes:
        limit = 256 if bpp == 24 else 1 << bpp
        return bmp_header(width, H, bpp, palette, **changes) + bmp_pixels(
            bpp, grid(limit, width)
        )

    eight = plain(8, COLOUR256)
    not_read = Input(None, None, False)

    def broken(data: bytes) -> Input:
        return replace(not_read, data=data)

    return {
        "mono.bmp": Input(plain(1, BLACK_WHITE, 8), (8, H)),
        # BmpRead1 pads 1-bit lines by 4 - width / 8, so this reads past the end.
        "mono-odd.bmp": Input(plain(1, BLACK_WHITE), size, False),
        "colour16.bmp": Input(plain(4, COLOUR16), size),
        "grey16.bmp": Input(plain(4, GREY16), size),
        "colour256.bmp": Input(eight, size),
        "rgb.bmp": Input(plain(24, []), size),
        **{
            f"rgb-{width}.bmp": Input(plain(24, [], width), (width, H))
            for width in (1, 2, 3, 4)
        },
        # The two colours are the sea and the land, whatever they are.
        "two-of-16.bmp": Input(
            bmp_header(W, H, 4, COLOUR16[:2]) + bmp_pixels(4, grid(2)), size
        ),
        "two-of-256.bmp": Input(
            bmp_header(W, H, 8, COLOUR256[:2]) + bmp_pixels(8, grid(2)), size
        ),
        "all-colours.bmp": Input(plain(8, COLOUR256, colours=0), size),
        "os2-256.bmp": Input(plain(8, COLOUR256, size=12), size),
        "os2-16.bmp": Input(plain(4, COLOUR16, size=12), size),
        "os2-rgb.bmp": Input(plain(24, [], size=12), size),
        "long-header.bmp": Input(plain(8, COLOUR256, size=108), size),
        "gap.bmp": Input(
            bmp_header(W, H, 8, COLOUR256, gap=6) + bytes(6) + bmp_pixels(8, grid(256)),
            size,
        ),
        **compressed_bmps(),
        # The header is valid, so only the load (not the dimensions) fails.
        "truncated.bmp": Input(eight[:-20], size, False),
        "header.bmp": broken(b"BM" + b"\0" * 20),
        "signature.bmp": broken(b"BN" + eight[2:]),
        "header-size.bmp": broken(plain(8, COLOUR256, size=8)),
        # The sizes that are left of a header of 13 bytes wrap around.
        "header-odd.bmp": broken(eight[:14] + b"\x0d" + eight[15:]),
        "planes.bmp": broken(plain(8, COLOUR256, planes=2)),
        "depth16.bmp": broken(bmp_header(W, H, 16, []) + bytes(100)),
        "compression3.bmp": broken(plain(8, COLOUR256, compression=3)),
        "compressed-mono.bmp": broken(plain(1, BLACK_WHITE, compression=1)),
        "palette-long.bmp": broken(
            bmp_header(W, H, 4, COLOUR256[:17]) + bmp_pixels(4, grid(16))
        ),
        "offset.bmp": broken(plain(8, COLOUR256, gap=-1)),
        "wide.bmp": broken(
            bmp_header(8193, 1, 1, [(0, 0, 0), (9, 9, 9)]) + bytes(1028)
        ),
        # Top-down, which the reader takes for a huge height.
        "top-down.bmp": broken(
            bmp_header(W, (1 << 32) - H, 8, COLOUR256) + bmp_pixels(8, grid(256))
        ),
        "no-width.bmp": broken(bmp_header(0, H, 8, COLOUR256)),
        "missing.bmp": not_read,
    }


@functools.cache
def heightmap_inputs() -> dict[str, Input]:
    grey = Image(W, H, 8, GREY, grid(256))
    colours = Image(W, H, 4, PALETTE, grid(16), COLOUR16)
    rgb = picture(W, H, 8, RGB)
    images = grey, colours, rgb
    found = [read_pngs(), refused_pngs(*images), accepted_pngs(*images), bmps()]
    merged = {name: given for part in found for name, given in part.items()}
    if len(merged) != sum(map(len, found)):
        raise RuntimeError("two heightmap inputs have one name")
    return merged


def drop_ancillary_warnings(log: list[str]) -> list[str]:
    """The log without the lines about ancillary chunks that its inputs name; each has to
    be there once for each of the two reads."""
    kept: list[str] = []
    waiting = {
        name: [*given.ancillary] * 2
        for name, given in heightmap_inputs().items()
        if given.ancillary
    }
    # The game names an input after it has read it.
    start = 0
    for line in log:
        kept.append(line)
        if not line.startswith("GENERATION input "):
            continue
        name = line.split()[2]
        for dropped in waiting.pop(name, []):
            try:
                del kept[kept.index(dropped, start)]
            except ValueError:
                raise RuntimeError(f"{name}: no line {dropped!r}") from None
        start = len(kept)
    if waiting:
        raise RuntimeError(f"no heightmap inputs {sorted(waiting)}")
    return kept


def check_heightmap_inputs(log: list[str]) -> None:
    """Every input reports dimensions, load result, one error per failed read and what
    libpng says about it. The log is without the warnings about ancillary chunks."""
    found: dict[str, tuple[list[str], list[str]]] = {}
    said: list[str] = []
    for line in log:
        if line.startswith("libpng "):
            said.append(line)
        elif line.startswith("GENERATION input ") and len(parts := line.split()) == 9:
            found[parts[2]] = parts[3:], said
            said = []
    problems = []
    for name, given in heightmap_inputs().items():
        read = given.size is not None
        width, height = given.size or (4294967295, 4294967295)
        result = [str(read).lower(), str(width), str(height), str(int(not read))]
        result += [str(given.loads).lower(), str(int(not given.loads))]
        expected = result, [*given.said] * 2
        if found.get(name) != expected:
            problems.append(f"{name}: {found.get(name)} != {expected}")
    if problems:
        raise RuntimeError("heightmap inputs: " + "\n".join(problems))
