"""The four savegame formats: every written file, loads across the games, and the errors
of damaged files (#1406).

The harness writes and unpacks its other saves as `none`, so no other scenario runs a
compression filter but the LZMA load of the intro game.

- **Writing.** Both games save one world as each value of `savegame_format`, without the
  save thread and with it. A file of one game cannot equal the other game's: the game log
  holds each build's revision. So each file is unpacked, its world compared with the other
  game's, and its content packed again by the libraries the game links, called here in the
  blocks the filters use. The result must be the file, byte for byte. The original's files
  prove this expectation.
  The harness forbids threads in every other scenario, whose saves fall back to the
  calling thread; here a run with the thread that falls back fails.
- **Loading.** The run with the thread starts from the file that the other game wrote in
  the same format without it.
- **Errors.** Each damaged stream goes through `load_errors.py`'s `LoadCheck` and load,
  whose outcomes are frozen from a run of the original.

LZO block sizes from 8,776 to 8,778 are left out: the original writes past its buffer.
"""

import ctypes
import struct
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path

from . import core, savegame
from .load_errors import (
    BUNDLED,
    LOAD_FAILED,
    Game,
    Outcome,
    Stream,
    load,
    load_outcome,
    pair,
    run_stream,
    uncompressed,
)

NAME = "saveload-formats"

NONE, LZO, ZLIB, LZMA = b"OTTN", b"OTTD", b"OTTZ", b"OTTX"
# `savegame_format` values with the tag and level the file must have. A level out of its
# format's range gives the format's default level, and an unknown name LZMA's.
FORMATS = {
    "none": (NONE, 0),
    "lzo": (LZO, 0),
    "zlib": (ZLIB, 6),
    "zlib:0": (ZLIB, 0),
    "zlib:9": (ZLIB, 9),
    "lzma": (LZMA, 2),
    "lzma:0": (LZMA, 0),
    "lzma:6": (LZMA, 6),
}
WRONG_FORMATS = {
    "zlib:10": (ZLIB, 6),
    "zlib:x": (ZLIB, 6),
    "lzma:": (LZMA, 2),
    "bogus": (LZMA, 2),
}

# The debug line of a save that could not start its thread.
NO_THREAD = "Cannot create savegame thread"

MEMORY_CHUNK_SIZE = 128 * 1024  # The dumper's blocks and the filters' output buffers.
LZO_BUFFER_SIZE = 8192
LZO_LIMIT = 8779  # The size of the load filter's buffer: a block must be smaller.
LZO_WORK_MEMORY = 16384 * ctypes.sizeof(ctypes.c_void_p)  # LZO1X_1_MEM_COMPRESS

Z_NO_FLUSH, Z_FINISH, Z_STREAM_END = 0, 4, 1
LZMA_RUN, LZMA_FINISH, LZMA_STREAM_END, LZMA_CHECK_CRC32 = 0, 3, 1, 1


class ZStream(ctypes.Structure):
    """`z_stream`."""

    _fields_ = (
        ("next_in", ctypes.c_char_p),
        ("avail_in", ctypes.c_uint),
        ("total_in", ctypes.c_ulong),
        ("next_out", ctypes.c_void_p),
        ("avail_out", ctypes.c_uint),
        ("total_out", ctypes.c_ulong),
        ("msg", ctypes.c_char_p),
        ("state", ctypes.c_void_p),
        ("zalloc", ctypes.c_void_p),
        ("zfree", ctypes.c_void_p),
        ("opaque", ctypes.c_void_p),
        ("data_type", ctypes.c_int),
        ("adler", ctypes.c_ulong),
        ("reserved", ctypes.c_ulong),
    )


class LzmaStream(ctypes.Structure):
    """`lzma_stream`."""

    _fields_ = (
        ("next_in", ctypes.c_char_p),
        ("avail_in", ctypes.c_size_t),
        ("total_in", ctypes.c_uint64),
        ("next_out", ctypes.c_void_p),
        ("avail_out", ctypes.c_size_t),
        ("total_out", ctypes.c_uint64),
        ("allocator", ctypes.c_void_p),
        ("internal", ctypes.c_void_p),
        ("reserved_pointers", ctypes.c_void_p * 4),
        ("seek_pos", ctypes.c_uint64),
        ("reserved_int", ctypes.c_uint64),
        ("reserved_sizes", ctypes.c_size_t * 2),
        ("reserved_enums", ctypes.c_int * 2),
    )


def write_loop(
    stream: ZStream | LzmaStream,
    code: Callable[[int], int],
    payload: bytes,
    finish: int,
    end: int,
) -> bytes:
    """The save filters' `WriteLoop` over each block of `payload`, then `Finish`. The run
    action is 0 in both libraries."""
    packed = bytearray()
    buffer = ctypes.create_string_buffer(MEMORY_CHUNK_SIZE)
    blocks = [
        payload[at : at + MEMORY_CHUNK_SIZE]
        for at in range(0, len(payload), MEMORY_CHUNK_SIZE)
    ]
    for block, action in [*((block, 0) for block in blocks), (b"", finish)]:
        stream.next_in, stream.avail_in = block, len(block)
        while True:
            stream.next_out = ctypes.addressof(buffer)
            stream.avail_out = MEMORY_CHUNK_SIZE
            status = code(action)
            packed += buffer.raw[: MEMORY_CHUNK_SIZE - stream.avail_out]
            if status == end:
                break
            if status != 0:
                raise RuntimeError(f"compression failed with {status}")
            if not stream.avail_in and stream.avail_out:
                break
    return bytes(packed)


def pack_zlib(payload: bytes, level: int) -> bytes:
    lib = ctypes.CDLL("libz.so.1")
    lib.zlibVersion.restype = ctypes.c_char_p
    stream = ZStream()
    size = ctypes.sizeof(stream)
    if lib.deflateInit_(ctypes.byref(stream), level, lib.zlibVersion(), size) != 0:
        raise RuntimeError("deflateInit failed")
    try:
        return write_loop(
            stream,
            lambda action: lib.deflate(ctypes.byref(stream), action),
            payload,
            Z_FINISH,
            Z_STREAM_END,
        )
    finally:
        lib.deflateEnd(ctypes.byref(stream))


def pack_lzma(payload: bytes, level: int) -> bytes:
    lib = ctypes.CDLL("liblzma.so.5")
    stream = LzmaStream()
    if lib.lzma_easy_encoder(ctypes.byref(stream), level, LZMA_CHECK_CRC32) != 0:
        raise RuntimeError("lzma_easy_encoder failed")
    try:
        return write_loop(
            stream,
            lambda action: lib.lzma_code(ctypes.byref(stream), action),
            payload,
            LZMA_FINISH,
            LZMA_STREAM_END,
        )
    finally:
        lib.lzma_end(ctypes.byref(stream))


def lzo_library() -> ctypes.CDLL:
    lib = ctypes.CDLL("liblzo2.so.2")
    lib.lzo_adler32.restype = ctypes.c_uint32
    lib.lzo_adler32.argtypes = (ctypes.c_uint32, ctypes.c_char_p, ctypes.c_size_t)
    lib.lzo1x_1_compress.argtypes = (
        ctypes.c_char_p,
        ctypes.c_size_t,
        ctypes.c_void_p,
        ctypes.POINTER(ctypes.c_size_t),
        ctypes.c_void_p,
    )
    lib.lzo1x_decompress_safe.argtypes = lib.lzo1x_1_compress.argtypes
    return lib


def lzo_block(packed: bytes, order: str = ">") -> bytes:
    """One block: the checksum of what follows it, the size and the packed bytes."""
    body = struct.pack(order + "I", len(packed)) + packed
    checksum = lzo_library().lzo_adler32(0, body, len(body))
    return struct.pack(order + "I", checksum) + body


def lzo_blocks(payload: bytes) -> list[bytes]:
    """`payload` in the blocks `LZOSaveFilter` writes."""
    lib = lzo_library()
    out = ctypes.create_string_buffer(LZO_LIMIT)
    memory = ctypes.create_string_buffer(LZO_WORK_MEMORY)
    size = ctypes.c_size_t()
    blocks = []
    for at in range(0, len(payload), LZO_BUFFER_SIZE):
        block = payload[at : at + LZO_BUFFER_SIZE]
        lib.lzo1x_1_compress(block, len(block), out, ctypes.byref(size), memory)
        blocks.append(lzo_block(out.raw[: size.value]))
    return blocks


def unpack_lzo(packed: bytes) -> bytes:
    lib = lzo_library()
    out = ctypes.create_string_buffer(LZO_BUFFER_SIZE)
    payload = bytearray()
    at = 0
    while at < len(packed):
        (size,) = struct.unpack_from(">I", packed, at + 4)
        length = ctypes.c_size_t(LZO_BUFFER_SIZE)
        block = packed[at + 8 : at + 8 + size]
        if len(block) != size:
            raise RuntimeError(f"the LZO block at {at} is cut short")
        if lib.lzo1x_decompress_safe(block, size, out, ctypes.byref(length), None):
            raise RuntimeError(f"the LZO block at {at} does not unpack")
        payload += out.raw[: length.value]
        at += 8 + size
    return bytes(payload)


def pack(data: bytes, tag: bytes, level: int) -> bytes:
    """The uncompressed save `data` as the file its format and level give."""
    payload = data[8:]
    if tag == ZLIB:
        payload = pack_zlib(payload, level)
    elif tag == LZMA:
        payload = pack_lzma(payload, level)
    elif tag == LZO:
        payload = b"".join(lzo_blocks(payload))
    return tag + data[4:8] + payload


def unpack(file: bytes) -> bytes:
    """A save in any of the four formats, as an uncompressed one."""
    if file[:4] == LZO:
        return NONE + file[4:8] + unpack_lzo(file[8:])
    return savegame.uncompressed(file)


def damage(name: str, mutate: Callable[[bytes], bytes]) -> Stream:
    return Stream(name, BUNDLED, mutate)


def packed_streams(name: str, tag: bytes, level: int) -> tuple[Stream, ...]:
    """The damaged streams of a library that keeps one stream for the whole file."""

    def cut(data: bytes) -> bytes:
        file = pack(data, tag, level)
        return file[: len(file) // 2]

    def changed(data: bytes) -> bytes:
        file = bytearray(pack(data, tag, level))
        file[len(file) // 2] ^= 0xFF
        return bytes(file)

    def bad_end(data: bytes) -> bytes:
        file = pack(data, tag, level)
        return file[:-1] + bytes([file[-1] ^ 0xFF])

    return (
        damage(f"{name}-cut", cut),
        damage(f"{name}-changed", changed),
        # The checksum that ends a zlib stream, and the magic number that ends LZMA's.
        damage(f"{name}-bad-end", bad_end),
        damage(
            f"{name}-ends-early",
            lambda data: pack(data[: len(data) // 2], tag, level),
        ),
    )


def lzo_file(data: bytes, last: Callable[[bytes], bytes]) -> bytes:
    """Two whole LZO blocks of `data`, then what `last` makes of the third."""
    blocks = lzo_blocks(data[8 : 8 + 3 * LZO_BUFFER_SIZE])
    return LZO + data[4:8] + blocks[0] + blocks[1] + last(blocks[2])


def with_version(data: bytes, version: int) -> bytes:
    return data[:4] + struct.pack(">HH", version, 0) + data[8:]


def oldest_block(_: bytes) -> bytes:
    """A file without a tag, whose block has its numbers in the host's order: version 0,
    before the byte order was fixed. It is one literal run and LZO's end mark."""
    literals = b"XXXX\0\0\0\0"
    return lzo_block(bytes([17 + len(literals)]) + literals + b"\x11\0\0", "<")


STREAMS = (
    damage("short-header", lambda data: data[:4]),
    damage("too-new", lambda data: with_version(data, 363)),
    damage("patch-pack", lambda data: with_version(data, 220)),
    *packed_streams("zlib", ZLIB, 6),
    *packed_streams("lzma", LZMA, 2),
    damage("lzo-cut-header", lambda data: lzo_file(data, lambda block: block[:4])),
    damage("lzo-cut-block", lambda data: lzo_file(data, lambda block: block[:-1])),
    damage(
        "lzo-size",
        lambda data: lzo_file(
            data, lambda block: block[:4] + struct.pack(">I", LZO_LIMIT) + block[8:]
        ),
    ),
    damage(
        "lzo-checksum",
        lambda data: lzo_file(data, lambda block: bytes([block[0] ^ 1]) + block[1:]),
    ),
    # A literal run longer than the block.
    damage(
        "lzo-unpack", lambda data: lzo_file(data, lambda _: lzo_block(b"\xff" * 16))
    ),
    damage("no-tag", lambda data: b"XXXX" + data[4:]),
    damage("oldest-format", oldest_block),
)


def rejected(error: str, before: str = "") -> Outcome:
    """`LoadCheck` and the load reject the stream with one error. The load prints it with
    its debug output, after the line `before`."""
    return Outcome(f"rejected: {error}", f"rejected: {before}{LOAD_FAILED}{error}")


# From a run of the original (14ec60f248). The text of an unreadable file has no place for
# the detail "File read failed" of a cut block header.
NOT_READABLE = "File not readable"
INFLATE = "Internal error: inflate() failed"
LIBLZMA = "Internal error: liblzma returned error code"
CORRUPT = "Broken savegame - "
UNKNOWN_TAG = "Unknown savegame type, trying to load it as the buggy format / "
OUTCOMES = {
    "short-header": rejected(NOT_READABLE),
    "too-new": rejected("Savegame is made with newer version"),
    "patch-pack": rejected("Savegame is made with a modified version"),
    "zlib-cut": rejected(INFLATE),
    # The changed stream still unpacks, to other bytes.
    "zlib-changed": rejected(CORRUPT + "Unknown chunk type"),
    "zlib-bad-end": rejected(INFLATE),
    "zlib-ends-early": rejected(CORRUPT + "Unexpected end of chunk"),
    "lzma-cut": rejected(LIBLZMA),
    "lzma-changed": rejected(LIBLZMA),
    "lzma-bad-end": rejected(LIBLZMA),
    "lzma-ends-early": rejected(CORRUPT + "Unexpected end of chunk"),
    "lzo-cut-header": rejected(NOT_READABLE),
    "lzo-cut-block": rejected(NOT_READABLE),
    "lzo-size": rejected(CORRUPT + "Inconsistent size"),
    "lzo-checksum": rejected(CORRUPT + "Bad checksum"),
    "lzo-unpack": rejected(NOT_READABLE),
    "no-tag": rejected(CORRUPT + "Inconsistent size", UNKNOWN_TAG),
    "oldest-format": rejected(CORRUPT + "Unknown chunk type", UNKNOWN_TAG),
}
NOT_WRITEABLE = "rejected: \ue04eGame save failed...\ue055File not writeable"


class Scenario(core.Scenario):
    save_formats: bool


class Result(core.Result, total=False):
    """Each stream's outcome in the original: `LoadCheck`'s, then the load's."""

    save_formats: dict[str, list[str]]


def scenarios(soak: bool) -> list[Scenario]:
    return [
        Scenario(
            name=NAME,
            kind="save",
            save_formats=True,
            save=str(BUNDLED),
            ticks=74 if soak else 1,
            short_checkpoint=True,
            prepare_only=True,
        )
    ]


@dataclass(frozen=True)
class Formats:
    """Both games, the world they save and the folder of their runs."""

    games: Mapping[str, Game]
    world: Path
    folder: Path

    def written(
        self, value: str, threaded: bool, sources: Mapping[str, Path]
    ) -> tuple[dict[str, Path], list[str]]:
        """Each game's save of its source with `savegame_format = value`, and what is
        wrong with it. A game that does not load its source leaves no save."""
        tag, level = (FORMATS | WRONG_FORMATS)[value]
        name = f"{value.replace(':', '-')}-{'threaded' if threaded else 'plain'}"
        files, worlds, problems = {}, {}, []
        for role, game in self.games.items():
            run = load(
                game,
                sources[role],
                self.world,
                self.folder / role / name,
                {
                    "native_threads": threaded,
                    "settings": {
                        "misc": {"savegame_format": value},
                        "gui": {"threaded_saves": str(threaded).lower()},
                    },
                },
            )
            if (outcome := load_outcome(run)) != "loaded":
                problems.append(f"{name}: {role}: {outcome}")
                continue
            if threaded and any(NO_THREAD in line for line in run["log"]):
                problems.append(f"{name}: {role} saved without its thread")
            files[role] = run["dir"] / "save/loaded.sav"
            file = files[role].read_bytes()
            data = unpack(file)
            if file != pack(data, tag, level):
                problems.append(
                    f"{name}: {role}'s {file[:4]!r} file is not {tag!r} at level {level}"
                )
            worlds[role] = run["dir"] / "unpacked.sav"
            worlds[role].write_bytes(data)
        if len(worlds) < len(self.games):
            return files, problems
        # The format's tag, which `none` replaces, and the version.
        if len({world.read_bytes()[:8] for world in worlds.values()}) != 1:
            problems.append(f"{name}: the versions differ")
        if differences := core.compare_pair(worlds):
            problems.append(f"{name}: saves differ: {differences}")
        return files, problems


def write_and_load(formats: Formats) -> list[str]:
    """Every format written, and loaded by the other game."""
    problems: list[str] = []
    bundled: dict[str, Path] = dict.fromkeys(core.ROLES, formats.world)
    for value in FORMATS:
        files, found = formats.written(value, False, bundled)
        problems += found
        if len(files) < len(core.ROLES):
            continue
        first, second = core.ROLES
        crossed: dict[str, Path] = {first: files[second], second: files[first]}
        problems += formats.written(value, True, crossed)[1]
    for value in WRONG_FORMATS:
        problems += formats.written(value, False, bundled)[1]
    return problems


def not_writeable(formats: Formats) -> list[str]:
    """A save into a folder that does not exist."""
    problems = []
    for role, game in formats.games.items():
        run = load(
            game,
            formats.world,
            formats.world,
            formats.folder / role / "not-writeable",
            {"console": ["save missing/loaded"]},
        )
        if (outcome := load_outcome(run)) != NOT_WRITEABLE:
            problems.append(f"not-writeable: {role}: {outcome}")
    return problems


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("save_formats"):
        return scenario
    folder = job.out / scenario["name"] / "input"
    folder.mkdir(parents=True, exist_ok=True)
    world = folder / "world.sav"
    world.write_bytes(uncompressed(BUNDLED))
    formats = Formats(pair(job), world, folder)
    problems = write_and_load(formats) + not_writeable(formats)
    observed: dict[str, list[str]] = {}
    for stream in STREAMS:
        original, found = run_stream(stream, formats.games, folder, OUTCOMES)
        observed[stream.name] = [original.check, original.load]
        problems += found
    result["save_formats"] = observed
    if problems:
        raise RuntimeError("save formats: " + "; ".join(problems))
    return {**scenario, "save": str(world)}
