"""Pinned-original capture recipe for sprite-cache (and shared TEST base set fixture)."""

import hashlib
import os
import re
import shutil
import struct
import subprocess
from collections.abc import Callable, Iterable, Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OWN_FONTS = tuple(f"OpenTTD-{name}.ttf" for name in ("Sans", "Small", "Serif", "Mono"))

FNV_OFFSET = 0xCBF29CE484222325
FNV_PRIME = 0x00000100000001B3
FNV_MASK = 0xFFFFFFFFFFFFFFFF

# The colour components of a container version 2 image, and the flags of its type.
RGB, ALPHA, PALETTE = 1, 2, 4
STORED_SIZE, ROWS = 0x02, 0x08
NORMAL, IN_4X, IN_2X, OUT_2X, OUT_4X, OUT_8X = range(6)

SPRITE_CACHE_GROW = re.compile(
    r"^(\[sprite:4\] Increasing sprite cache to (\d+) items )\((\d+) bytes\)$"
)
# sizeof(SpriteCache) on x86_64 Linux in pinned OpenTTD 15.3.
REFERENCE_SPRITE_CACHE_ENTRY_BYTES = 40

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


def fnv_update(value: int, data: bytes) -> int:
    for byte in data:
        value = ((value ^ byte) * FNV_PRIME) & FNV_MASK
    return value


def fnv_record(value: int, line: str) -> int:
    raw = line.encode("utf-8")
    return fnv_update(fnv_update(value, struct.pack("<Q", len(raw))), raw)


def digest_lines(lines: Sequence[str]) -> str:
    value = FNV_OFFSET
    for line in lines:
        value = fnv_record(value, line)
    return f"{len(lines)} {value:016x}"


def word(value: int) -> bytes:
    return struct.pack("<H", value)


def dword(value: int) -> bytes:
    return struct.pack("<I", value)


def v1_literal_sprite(
    width: int, height: int, x_offs: int, y_offs: int, data: bytes
) -> bytes:
    """Container v1 uncompressed-via-literal-runs 8bpp normal sprite."""
    chunks = bytearray()
    for pos in range(0, len(data), 127):
        chunk = data[pos : pos + 127]
        chunks.append(len(chunk))
        chunks.extend(chunk)
    header = struct.pack("<HBBHhh", len(data) + 8, 1, height, width, x_offs, y_offs)
    return header + bytes(chunks)


def v1_recolour(data: bytes) -> bytes:
    return struct.pack("<HB", len(data), 0xFF) + data


def _glyph_sprite(index: int, spec: tuple[int, int, int, int, int, int, int]) -> bytes:
    w_base, w_mod, h_base, h_mod, y_mod, mul_p, mul_i = spec
    width = w_base + index % w_mod
    height = h_base + index % h_mod
    x_offs = index % 3 - 1
    y_offs = -(index % y_mod)
    offset = 13 if mul_p == 19 else (17 if mul_p == 23 else 19)
    px = bytes(
        ((p * mul_p + index * mul_i + offset) % 254 + 1) if (p + index) % 5 else 0
        for p in range(width * height)
    )
    return v1_literal_sprite(width, height, x_offs, y_offs, px)


def _base_sprite(sid: int) -> bytes:
    if 2 <= sid < 226:
        result = _glyph_sprite(sid - 2, (3, 7, 6, 5, 3, 19, 7))
    elif 226 <= sid < 450:
        result = _glyph_sprite(sid - 226, (2, 5, 4, 4, 2, 23, 11))
    elif 450 <= sid < 674:
        result = _glyph_sprite(sid - 450, (4, 9, 9, 6, 4, 29, 13))
    elif sid == 723:
        px = bytes(((p * 31 + 7) % 254 + 1) if p % 7 else 0 for p in range(64))
        result = v1_literal_sprite(8, 8, -4, -4, px)
    elif 775 <= sid <= 790:
        c = sid - 775
        result = v1_recolour(
            bytes([0, *((j * 13 + c * 17 + 5) & 0xFF for j in range(256))])
        )
    elif 1000 <= sid < 1120:
        px = bytes(
            ((p * 37 + sid * 11 + 3) % 254 + 1) if (p + sid) % 9 else 0
            for p in range(24 * 24)
        )
        result = v1_literal_sprite(24, 24, -12, -12, px)
    else:
        result = v1_literal_sprite(1, 1, 0, 0, bytes([(sid * 7 + 1) & 0xFF]))
    return result


def build_base_grf() -> bytes:
    return b"".join(_base_sprite(sid) for sid in range(4793)) + b"\x00\x00"


def build_logos_grf() -> bytes:
    parts = []
    for k in range(103):
        sid = 4793 + k
        if 4845 <= sid < 4882:
            px = bytes((p * 17 + k * 5 + 1) & 0xFF for p in range(16))
            parts.append(v1_literal_sprite(4, 4, 0, 0, px))
        else:
            parts.append(v1_literal_sprite(1, 1, 0, 0, bytes([(k * 13 + 3) & 0xFF])))
    return b"".join(parts) + b"\x00\x00"


def write_baseset(baseset_dir: Path, repo_root: Path = ROOT) -> None:
    """Write the deterministic synthetic TEST base graphics set + git-tracked fonts/extras."""
    baseset_dir.mkdir(parents=True, exist_ok=True)
    media = repo_root / "media/baseset"
    base_bytes = build_base_grf()
    logos_bytes = build_logos_grf()
    (baseset_dir / "base.grf").write_bytes(base_bytes)
    (baseset_dir / "logos.grf").write_bytes(logos_bytes)
    for name in ("orig_extra.grf", "openttd.grf", *OWN_FONTS):
        shutil.copyfile(media / name, baseset_dir / name)
    base_md5 = hashlib.md5(base_bytes, usedforsecurity=False).hexdigest()
    logos_md5 = hashlib.md5(logos_bytes, usedforsecurity=False).hexdigest()
    extra_md5 = (media / "orig_extra.grf.hash").read_text().strip()
    obg = "\n".join(
        [
            "[metadata]",
            "name = TEST",
            "shortname = TEST",
            "version = 1",
            "description = Synthetic test graphics set",
            "palette = DOS",
            "",
            "[files]",
            "base = base.grf",
            "logos = logos.grf",
            "arctic = logos.grf",
            "tropical = logos.grf",
            "toyland = logos.grf",
            "extra = orig_extra.grf",
            "",
            "[md5s]",
            f"base.grf = {base_md5}",
            f"logos.grf = {logos_md5}",
            f"orig_extra.grf = {extra_md5}",
            "",
            "[origin]",
            "default = Synthetic test fixture",
            "",
        ]
    )
    (baseset_dir / "test.obg").write_text(obg)
    (baseset_dir / "no_sound.obs").write_text(
        "[metadata]\nname = NoSound\nshortname = NULL\nversion = 2\nfallback = true\n"
        "description = None\n[files]\nsamples =\n[md5s]\n[origin]\ndefault = Fixture\n"
    )
    songs = "\n".join(
        f"{name} ="
        for name in (
            "theme",
            *(f"{g}_{i}" for g in ("old", "new", "ezy") for i in range(10)),
        )
    )
    (baseset_dir / "no_music.obm").write_text(
        "[metadata]\nname = NoMusic\nshortname = NULL\nversion = 0\nfallback = true\n"
        f"description = None\n[files]\n{songs}\n[md5s]\n[origin]\ndefault = Fixture\n"
    )


@dataclass(frozen=True)
class ConsoleRun:
    """Optional arguments for a hermetic reference console run."""

    args: Sequence[str] = ()
    extra_env: Mapping[str, str] | None = None
    personal_files: Mapping[str, bytes] | None = None
    ticks: int = 5
    seed: int = 1401


def run_reference_console(
    binary: Path,
    run_dir: Path,
    console_lines: Sequence[str],
    ref_lang_dir: Path,
    opts: ConsoleRun | None = None,
) -> subprocess.CompletedProcess[str]:
    """Run a relinked reference console binary hermetically against the TEST base set."""
    opts = opts or ConsoleRun()
    shutil.rmtree(run_dir, ignore_errors=True)
    for sub in ("work/scripts", "home/.openttd", "data/openttd", "config", "cache"):
        (run_dir / sub).mkdir(parents=True)
    baseset_dir = run_dir / "work/baseset"
    write_baseset(baseset_dir)
    (run_dir / "work/lang").symlink_to(ref_lang_dir, target_is_directory=True)
    for rel, content in (opts.personal_files or {}).items():
        for root in (run_dir / "home/.openttd", run_dir / "data/openttd"):
            target = root / rel
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(content)
    cfg = run_dir / "work/openttd.cfg"
    cfg.write_text(
        "[misc]\n"
        "language = english.lng\n"
        "savegame_format = none\n"
        "[gui]\n"
        "autosave_on_exit = false\n"
        "threaded_saves = false\n"
        "[game_creation]\n"
        "map_x = 6\n"
        "map_y = 6\n"
        "land_generator = 0\n"
        "[difficulty]\n"
        "max_no_competitors = 0\n"
    )
    (run_dir / "work/scripts/game_start.scr").write_text(
        "\n".join(console_lines) + "\n"
    )
    env = {
        **os.environ,
        "HOME": str(run_dir / "home"),
        "XDG_DATA_HOME": str(run_dir / "data"),
        "XDG_CONFIG_HOME": str(run_dir / "config"),
        "XDG_CACHE_HOME": str(run_dir / "cache"),
        "LC_ALL": "C",
        **(opts.extra_env or {}),
    }
    cmd = [
        str(binary),
        "-x",
        "-c",
        str(cfg),
        "-I",
        "TEST",
        "-snull",
        "-mnull",
        f"-vnull:ticks={opts.ticks}",
        "-g",
        "-G",
        str(opts.seed),
        *opts.args,
    ]
    return subprocess.run(
        cmd, cwd=run_dir / "work", env=env, capture_output=True, text=True, check=False
    )


# --- Synthetic GRF builders matching the retired tools/simulation/sprite_cache.py ---


@dataclass(frozen=True)
class Raw:
    data: bytes


Sprite = bytes | Raw


def pixels(count: int, seed: int) -> bytes:
    return bytes(
        (i % 7 * 37 + i // 11 * (seed + 1) + seed) & 0xFF if i % 13 else 0
        for i in range(count)
    )


def compress(data: bytes) -> bytes:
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
    table = b""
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
    old(4, 4, kind=STORED_SIZE | 1, data=b"\x20" + pixels(32, 1)),
    old(4, 4, kind=STORED_SIZE | 1, data=b"\x0a" + pixels(10, 1) + b"\x80\x05"),
    old(4, 4, kind=STORED_SIZE | 1, data=b"\x04" + pixels(4, 1) + b"\xf0\x09"),
    old(4, 2, kind=ROWS | 1, data=word(4) + word(60000) + b"\x80\x00\x80\x00"),
    old(4, 2, kind=ROWS | 1, data=word(4) + word(6) + b"\x80\x00\x85\x00abcdefgh"),
    old(9, 9, data=pixels(60, 9)),
    old(40000, 1, kind=STORED_SIZE | 1, data=b"\x01a"),
    Raw(word(1) + b"\xff\x00"),
    *RECOLOURS,
    old(5, 5, (2, 2)),
)


@dataclass(frozen=True)
class New:
    images: Sequence[Image | bytes] = field(default_factory=tuple)


ALL = RGB | ALPHA | PALETTE
NEW: tuple[New, ...] = (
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
    New([Image(NORMAL, PALETTE, 300, 12, (-150, 0), ROWS)]),
    New([Image(NORMAL, ALL, 257, 90, (0, -45), ROWS)]),
    New([Image(NORMAL, ALL, 200, 100, (0, 0), ROWS)]),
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


def _grf(actions: Sequence[Sprite], version: int) -> bytes:
    length = dword if version == 2 else word
    body = length(4) + b"\xff" + dword(len(actions))
    for action in actions:
        if isinstance(action, bytes):
            body += length(len(action)) + b"\xff" + action
        else:
            body += action.data
    body += length(0)
    if version == 1:
        return body
    return (
        b"\x00\x00GRF\x82\r\n\x1a\n" + dword(len(body) + 1) + b"\x00" + body + dword(0)
    )


def _info(identifier: bytes) -> bytes:
    return b"\x08\x08" + identifier + b"Interpreter fixture\x00Loading test\x00"


def _file(identifier: bytes, sprites: Sequence[Sprite], container: int) -> bytes:
    count = b"\xff" + word(len(sprites))
    return _grf([_info(identifier), b"\x01\x00\x01" + count, *sprites], container)


def _new_file(identifier: bytes) -> bytes:
    def reference(ident: int) -> Raw:
        return Raw(dword(4) + b"\xfd" + dword(ident))

    idents = [*range(1, len(NEW) + 1), 3, 5000, 0]
    empty = Raw(dword(1) + b"\xff\x00")
    sprites: list[Sprite] = [
        *(reference(i) for i in idents),
        empty,
        *RECOLOURS,
        reference(1),
    ]
    contents = _file(identifier, sprites, 2)
    section = b"".join(
        dword(ident) + (image.record() if isinstance(image, Image) else image)
        for ident, sprite in enumerate(NEW, 1)
        for image in sprite.images
    )
    return contents[:-4] + section + dword(0)


def write_grfs(folder: Path) -> None:
    folder.mkdir(parents=True, exist_ok=True)
    for index, palette in enumerate(("dos", "win")):
        (folder / f"{palette}-1.grf").write_bytes(_file(b"SC1%d" % index, OLD, 1))
        (folder / f"{palette}-2.grf").write_bytes(_new_file(b"SC2%d" % index))


def canonicalize_sprite_debug(line: str) -> str:
    """Validate x86_64 SpriteCache entry byte size and canonicalize for 32/64-bit portability."""
    match = SPRITE_CACHE_GROW.match(line)
    if match is None:
        return line
    items, actual_bytes = int(match.group(2)), int(match.group(3))
    expected = items * REFERENCE_SPRITE_CACHE_ENTRY_BYTES
    if actual_bytes != expected:
        raise RuntimeError(
            f"unexpected SpriteCache size: {actual_bytes} != {items} * {REFERENCE_SPRITE_CACHE_ENTRY_BYTES}"
        )
    return f"{match.group(1)}(<bytes>)"


def capture(binary: Path, out: Path, ref_lang_dir: Path) -> str:
    """Run the relinked reference sprite-cache console binary and return observed lines."""
    grfs = out / "grfs"
    write_grfs(grfs)
    run_dir = out / "run"
    completed = run_reference_console(
        binary,
        run_dir,
        [f'sprite_cache_scenario "{grfs}"'],
        ref_lang_dir,
        ConsoleRun(args=("-d", "sprite=6"), ticks=5, seed=1401),
    )
    if completed.returncode != 0:
        raise RuntimeError(
            f"sprite_cache reference exited {completed.returncode}:\n{completed.stderr[-2000:]}"
        )
    raw_lines = completed.stderr.splitlines()
    observed = [
        line if line.startswith("SPRITES ") else line[line.index("[sprite:") :]
        for line in raw_lines
        if line.startswith("SPRITES ") or "[sprite:" in line
    ]
    start = next(
        i for i, line in enumerate(observed) if line.startswith("SPRITES file ")
    )
    observed = observed[start:]
    missing = [text for text in EXPECTED if not any(text in line for line in observed)]
    if missing:
        raise RuntimeError(f"sprite_cache capture missed expected markers: {missing}")
    return "\n".join(observed) + "\n"


DEBUG_PHASES = (
    "load",
    "base",
    "zoom-0",
    "zoom-1",
    "zoom-2",
    "wrong",
    "palettes",
    "fill",
)


class _SpriteCacheFold:
    def __init__(self) -> None:
        self.phase = "load"
        self.load_rows: list[str] = []
        self.base_until = ""
        self.base_buckets: dict[int, list[str]] = {}
        self.zoom_until: dict[str, str] = {}
        self.zoom_files: dict[tuple[str, str], list[str]] = {}
        self.wrong_rows: list[str] = []
        self.font_rows: list[str] = []
        self.palette_groups: dict[tuple[str, str], list[str]] = {}
        self.contrast_rows: list[str] = []
        self.gradient_rows: list[str] = []
        self.debug_by_phase: dict[str, list[str]] = {p: [] for p in DEBUG_PHASES}

    def ingest_debug(self, line: str) -> None:
        if self.phase == "zoom-2" and "Tried to load recolour sprite" in line:
            self.phase = "wrong"
        self.debug_by_phase[self.phase].append(canonicalize_sprite_debug(line))

    def _ingest_base_or_zoom(self, kind: str, parts: list[str], line: str) -> None:
        self.phase = kind
        if kind == "base":
            if parts[2] == "until":
                self.base_until = f"until {parts[3]}"
            else:
                self.base_buckets.setdefault(int(parts[2]) // 256, []).append(line)
        elif parts[2] == "until":
            self.zoom_until[kind] = f"{kind} until {parts[3]}"
        else:
            self.zoom_files.setdefault((kind, parts[4]), []).append(line)

    def _ingest_palette_or_misc(self, kind: str, parts: list[str], line: str) -> None:
        if kind == "palette":
            self.phase = "palettes"
            self.palette_groups.setdefault((parts[2], parts[3]), []).append(line)
        elif kind == "contrast":
            self.contrast_rows.append(f"{parts[2]} {digest_lines([line])}")
        elif kind == "gradient":
            self.gradient_rows.append(line.removeprefix("SPRITES gradient "))
            if parts[2] == "15":
                self.phase = "fill"
        elif kind == "complete":
            self.phase = "fill"

    def ingest_sprite(self, line: str) -> None:
        parts = line.split(" ")
        kind = parts[1]
        if kind in ("file", "status", "cached"):
            self.load_rows.append(line.removeprefix("SPRITES "))
        elif kind == "base" or kind.startswith("zoom-"):
            self._ingest_base_or_zoom(kind, parts, line)
        elif kind == "wrong":
            self.phase = "wrong"
            self.wrong_rows.append(line.removeprefix("SPRITES "))
        elif kind == "font":
            self.phase = "wrong"
            self.font_rows.append(line)
        else:
            self._ingest_palette_or_misc(kind, parts, line)

    def emit(self, section: Callable[[str, Iterable[str]], list[str]]) -> list[str]:
        base_rows = [self.base_until] + [
            f"{b * 256}..{(b + 1) * 256} {digest_lines(self.base_buckets[b])}"
            for b in sorted(self.base_buckets)
        ]
        zoom_rows: list[str] = []
        for z in ("zoom-0", "zoom-1", "zoom-2"):
            zoom_rows.append(self.zoom_until[z])
            for fname in ("dos-1", "dos-2", "win-1", "win-2"):
                group = self.zoom_files.get((z, fname), [])
                zoom_rows.append(f"{z} {fname} {digest_lines(group)}")
        wrong_rows = [*self.wrong_rows, f"font-glyphs {digest_lines(self.font_rows)}"]
        palette_rows = [
            f"{blitter} {land} {digest_lines(self.palette_groups[(blitter, land)])}"
            for blitter in ("32bpp-optimized", "8bpp-optimized", "32bpp-anim")
            for land in ("0", "3")
        ]
        debug_rows = [
            f"{p} {digest_lines(self.debug_by_phase[p])}" for p in DEBUG_PHASES
        ]
        return [
            *section("load", self.load_rows),
            *section("base", base_rows),
            *section("zoom", zoom_rows),
            *section("wrong", wrong_rows),
            *section("palette", palette_rows),
            *section("contrast", self.contrast_rows),
            *section("gradient", self.gradient_rows),
            *section("debug", debug_rows),
        ]


def convert(
    lines: Sequence[str],
    section: Callable[[str, Iterable[str]], list[str]],
) -> list[str]:
    """Fold pinned-original sprite-cache stream into compact hierarchical FNV-1a sections."""
    fold = _SpriteCacheFold()
    for line in lines:
        if line.startswith("[sprite:"):
            fold.ingest_debug(line)
        elif line.startswith("SPRITES "):
            fold.ingest_sprite(line)
    return fold.emit(section)
