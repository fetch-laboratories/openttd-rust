"""Pinned-original capture recipe for fonts (and shared font fixture builders)."""

import shutil
import struct
from collections.abc import Callable, Iterable, Mapping, Sequence
from pathlib import Path
from xml.sax.saxutils import escape

from sprite_cache_capture import (
    OWN_FONTS,
    ROOT,
    ConsoleRun,
    digest_lines,
    run_reference_console,
)

MONO, DUAL = 100, 90
COPIES: Mapping[str, Mapping[str, int | None]] = {
    "Bold": {"spacing": MONO, "weight": 200},
    # Distinct weight (75, distance 5) from Medium (100, distance 0) so the winning fallback
    # does not depend on Fontconfig's path-hashed FcFontList iteration order.
    "Regular": {"spacing": MONO, "weight": 75},
    "Medium": {"spacing": MONO, "weight": 100},
    "Slanted": {"spacing": MONO, "weight": 100, "slant": 100},
    "No Slant": {"spacing": MONO, "weight": 100, "slant": None},
    "No Weight": {"spacing": MONO, "weight": None},
    "Dual": {"spacing": DUAL, "weight": 210},
}

LAYOUT_CODES = (
    *range(0x20, 0x7F),
    0xE9,
    0xFC,
    *range(0x5D0, 0x5EB),
    *range(0x621, 0x653),
    *range(0xE01, 0xE3B),
    *range(0xE3F, 0xE5C),
    *range(0xFE70, 0xFEFD),
)

EXPECTED = (
    "[fontcache:2] Initialized",
    'default 32bpp-simple aa-true 500 size medium "OpenTTD Sans, Bold"',
    'sprite 8bpp-simple aa-false 100 size mono "sprite"',
    "using 'OpenTTD Serif Regular'",
    "Requested 'personal-font.ttf', using 'OpenTTD Sans Bold'",
    "Requested 'Copy Dual, bold', using",
    'mono size mono "ISO10646 Bitmap, ',
    'mono size mono "TEST Bitmap, ',
    'mono size mono "Test Strikes, Regular"',
    'medium size medium "TEST Bitmap, ',
    "Font is missing glyphs to display char 0x5",
    "Font is missing glyphs to display char 0x6",
    '[fontcache:1] Font "',
    "misses no glyphs",
    '" misses glyphs',
    "FONTS complete",
)


def copy_name(name: str) -> str:
    return f"Copy-{name.replace(' ', '-')}.ttf"


def bdf(registry: str, encoding: str, codes: Sequence[int]) -> str:
    """Bitmap font 12px high with deterministic varied metrics and bitmaps."""
    lines = [
        "STARTFONT 2.1",
        f"FONT -Test-{registry} Bitmap-Medium-R-Normal--12-120-75-75-P-70-{registry}-{encoding}",
        "SIZE 12 75 75",
        "FONTBOUNDINGBOX 11 12 -1 -3",
        "STARTPROPERTIES 7",
        f'FAMILY_NAME "{registry} Bitmap"',
        'WEIGHT_NAME "Medium"',
        "PIXEL_SIZE 12",
        "FONT_ASCENT 9",
        "FONT_DESCENT 3",
        f'CHARSET_REGISTRY "{registry}"',
        f'CHARSET_ENCODING "{encoding}"',
        "ENDPROPERTIES",
        f"CHARS {len(codes)}",
    ]
    for code in codes:
        width, height = 3 + code % 9, 5 + code % 7
        rows = [(0xB6D9 * (row + code) & 0xFFFF) >> 1 | 0x8000 for row in range(height)]
        mask = 0xFFFF << 16 - width & 0xFFFF
        lines += [
            f"STARTCHAR char{code}",
            f"ENCODING {code}",
            f"SWIDTH {(width + 1) * 80} 0",
            f"DWIDTH {width + 1} 0",
            f"BBX {width} {height} {code % 3 - 1} {-(code % 4)}",
            "BITMAP",
            *(f"{row & mask:04X}"[: 4 if width > 8 else 2] for row in rows),
            "ENDCHAR",
        ]
    return "\n".join([*lines, "ENDFONT", ""])


def strikes(sizes: Sequence[int]) -> bytes:
    """Bitmap-only TrueType font with strikes of A..C in the given pixel sizes."""
    first, count = ord("A"), 3
    segments = ((first, first + count - 1, 1 - first), (0xFFFF, 0xFFFF, 1))
    ends, starts, deltas = (
        struct.pack(">2H", *(segment[part] & 0xFFFF for segment in segments))
        for part in (1, 0, 2)
    )
    cmap = struct.pack(">7H", 4, 32, 0, 4, 4, 1, 0) + ends + bytes(2)
    cmap += starts + deltas + bytes(4)
    images = struct.pack(">I", 0x00020000)
    tables, headers = b"", b""
    for size in sizes:
        width, height = size // 2, size - 2
        length = (width * height + 7) // 8
        start = 8 + 48 * len(sizes) + len(tables)
        metrics = struct.pack(
            ">BBbbBbbB", height, width, 1, height - 2, width + 2, 0, 0, size
        )
        subtable = struct.pack(">HHII", 2, 5, len(images), length) + metrics
        array = struct.pack(">HHI", 1, count, 8)
        tables += array + subtable
        images += b"".join(
            bytes((i * 91 + size * glyph) & 0xFF for i in range(length))
            for glyph in range(1, count + 1)
        )
        line = struct.pack(">bbB9b", size - 3, -3, width + 2, *bytes(9))
        headers += struct.pack(">4I", start, len(array + subtable), 1, 0) + line * 2
        headers += struct.pack(">HHBBBb", 1, count, size, size, 1, 1)
    names = {1: "Test Strikes", 2: "Regular"}
    texts = {number: text.encode("utf-16-be") for number, text in names.items()}
    name, at = struct.pack(">3H", 0, len(texts), 6 + 12 * len(texts)), 0
    for number, text in texts.items():
        name += struct.pack(">6H", 3, 1, 0x409, number, len(text), at)
        at += len(text)
    files = {
        b"EBDT": images,
        b"EBLC": struct.pack(">II", 0x00020000, len(sizes)) + headers + tables,
        b"cmap": struct.pack(">HHHHI", 0, 1, 3, 1, 12) + cmap,
        b"head": struct.pack(
            ">IIIIHHQQ4hHHhhh",
            *(0x00010000, 0x00010000, 0, 0x5F0F3CF5, 0, 1000, 0, 0),
            *(0, -200, 800, 800, 0, 6, 2, 0, 0),
        ),
        b"hhea": struct.pack(">I3hH11hH", 0x00010000, 800, -200, 0, 600, *bytes(11), 1),
        b"hmtx": struct.pack(">Hh", 600, 0) + bytes(2 * count),
        b"maxp": struct.pack(">IH", 0x00005000, count + 1),
        b"name": name + b"".join(texts.values()),
    }
    directory = struct.pack(">I4H", 0x00010000, len(files), 128, 3, 0)
    data = b""
    for tag, content in sorted(files.items()):
        offset = 12 + 16 * len(files) + len(data)
        directory += tag + struct.pack(">3I", 0, offset, len(content))
        data += content + bytes(-len(content) % 4)
    return directory + data


def fontconfig(installed: Path) -> str:
    # Give OpenTTD-{Small,Mono,Sans}.ttf distinct non-zero weight distances so OpenTTD-Serif.ttf
    # (weight 80, distance 0) is the unique best non-mono fallback independent of Fontconfig's
    # path-hashed FcFontList iteration order.
    own_weights = (
        ("OpenTTD-Small.ttf", 50),
        ("OpenTTD-Mono.ttf", 120),
        ("OpenTTD-Sans.ttf", 150),
    )
    rules = [
        f'<match target="scan"><test name="file"><string>{escape(str(installed / fname))}</string></test>'
        f'<edit name="weight" mode="assign"><int>{weight}</int></edit></match>'
        for fname, weight in own_weights
    ]
    for name, properties in COPIES.items():
        edits = [f'<edit name="family"><string>Copy {name}</string></edit>']
        for key, value in properties.items():
            edits.append(
                f'<edit name="{key}" mode="delete_all"/>'
                if value is None
                else f'<edit name="{key}" mode="assign"><int>{value}</int></edit>'
            )
        file = escape(str(installed / copy_name(name)))
        rules.append(
            f'<match target="scan"><test name="file"><string>{file}</string></test>'
            f"{''.join(edits)}</match>"
        )
    return "\n".join(
        [
            '<?xml version="1.0"?>',
            "<fontconfig>",
            f"<dir>{escape(str(installed))}</dir>",
            '<cachedir prefix="xdg">fontconfig</cachedir>',
            *rules,
            "</fontconfig>",
            "",
        ]
    )


def write_fonts(folder: Path, repo_root: Path = ROOT) -> bytes:
    """Write installed/, files/, and fonts.conf; return OpenTTD-Sans.ttf bytes for personal dir."""
    own_fonts = repo_root / "media/baseset"
    installed, files = folder / "installed", folder / "files"
    for path in (installed, files):
        shutil.rmtree(path, ignore_errors=True)
        path.mkdir(parents=True)
    for name in OWN_FONTS:
        shutil.copyfile(own_fonts / name, installed / name)
    sans = (own_fonts / "OpenTTD-Sans.ttf").read_bytes()
    for name in COPIES:
        (installed / copy_name(name)).write_bytes(sans)
    (folder / "fonts.conf").write_text(fontconfig(installed))
    (files / "truncated.ttf").write_bytes(sans[:100])
    (files / "nameless.ttf").write_bytes(sans[: len(sans) // 3])
    (files / "text.ttf").write_text("This is no font.\n")
    codes = [*range(0x20, 0x5B), 0xE9]
    (files / "unicode.bdf").write_text(bdf("ISO10646", "1", codes))
    (files / "own-encoding.bdf").write_text(bdf("TEST", "0", codes))
    (files / "strikes.ttf").write_bytes(strikes((10, 16, 24, 40)))
    (files / "layout.bdf").write_text(bdf("ISO10646", "1", LAYOUT_CODES))
    return sans


def _font_cmd(size: str, *arguments: object) -> list[str]:
    given = " ".join(f'"{argument}"' for argument in arguments)
    return [f"font {size} {given}", f"fonts_scenario print {size}"]


def _console_script(folder: Path) -> list[str]:
    installed, files = folder / "installed", folder / "files"
    mono = installed / "OpenTTD-Mono.ttf"
    names = [
        *_font_cmd("medium", installed / "OpenTTD-Serif.ttf", 14),
        *_font_cmd("medium", 0),
        *_font_cmd("small", installed / "OpenTTD-Sans.ttf", 0),
        *_font_cmd("large", installed / "OpenTTD-Small.ttf", 0),
        *_font_cmd("large", "personal-font.ttf", 20),
        *_font_cmd("small", "OpenTTD Serif"),
        *_font_cmd("small", "openttd SERIF,   regular", 9),
        *_font_cmd("medium", "OpenTTD Serif,", 11),
        *_font_cmd("mono", mono),
        *_font_cmd("mono", "Copy Dual, bold", 12),
        *_font_cmd("mono", "OpenTTD Serif, Oblique"),
        *_font_cmd("mono", "No Such Font", 0),
        *_font_cmd("mono", ", Bold"),
        *_font_cmd("mono", files / "truncated.ttf"),
        *_font_cmd("mono", files / "text.ttf"),
        *_font_cmd("mono", files / "no-such-file.ttf"),
    ]

    def bitmaps(size: str) -> list[str]:
        return [
            line
            for name, sizes in (
                ("unicode.bdf", (12, 0, 40)),
                ("own-encoding.bdf", (12, 5)),
                ("strikes.ttf", (1, 10, 12, 14, 16, 21, 24, 40, 60, 0)),
            )
            for requested in sizes
            for line in _font_cmd(size, files / name, requested)
        ]

    default = [
        line
        for size in ("medium", "small", "large", "mono")
        for line in _font_cmd(size, "", 0)
    ]
    return [
        "fonts_scenario begin",
        "fonts_scenario fonts",
        "fonts_scenario clearing",
        "fonts_scenario widths default",
        *names,
        "fonts_scenario widths named",
        *bitmaps("mono"),
        *default,
        "fonts_scenario language he_IL",
        "fonts_scenario print hebrew-default",
        *_font_cmd("medium", mono, 10),
        *_font_cmd("small", mono, 10),
        "fonts_scenario language ar_EG",
        "fonts_scenario print arabic",
        *bitmaps("medium"),
        "fonts_scenario aa off",
        *bitmaps("medium"),
        "fonts_scenario aa on",
        "fonts_scenario widths bitmap",
        "fonts_scenario language en_GB",
        *default,
        *_font_cmd("mono", mono, 10),
        *(
            line
            for text in ("plain", "code", "hebrew", "arabic")
            for line in (f"fonts_scenario text {text}", "fonts_scenario print text")
        ),
        *default,
        "fonts_scenario end",
    ]


def _canonicalize_lines(lines: Sequence[str], prefixes: Sequence[Path]) -> list[str]:
    result = []
    for line in lines:
        if "[fontcache:" in line:
            line = line[line.index("[fontcache:") :]
        elif not line.startswith("FONTS ") and "FreeType" not in line:
            continue
        for prefix in prefixes:
            line = line.replace(f"{prefix}/", "<root>/")
        result.append(line)
    return result


def write_probe_fonts(folder: Path) -> Path:
    """Write a minimal deterministic Fontconfig fixture where every eligible missing-glyph font
    has weight distance 0 and the unique winning fallback has weight distance 50, so every eligible
    font is guaranteed to be probed in every FcFontList order."""
    media = ROOT / "media/baseset"
    probe_dir = folder / "probe"
    shutil.rmtree(probe_dir, ignore_errors=True)
    probe_dir.mkdir(parents=True)
    sans = (media / "OpenTTD-Sans.ttf").read_bytes()
    # Codepoints satisfying Fontconfig's `:lang=en` orthography while missing `(` (0x28), Hebrew,
    # and Arabic, guaranteeing `misses glyphs` diagnostics on every language/textfile probe.
    probe_en = [
        *range(0x41, 0x5B),
        *range(0x61, 0x7B),
        *range(0xC0, 0x100),
        *range(0x2018, 0x201E),
    ]
    probe_bdf = bdf("ISO10646", "1", probe_en).encode("ascii")
    specs: tuple[tuple[str, str, bytes, dict[str, int | None]], ...] = (
        (
            "Probe-Missing-Prop.bdf",
            "Probe Missing Prop",
            probe_bdf,
            {"spacing": 0, "weight": 100},
        ),
        (
            "Probe-Missing-Mono.bdf",
            "Probe Missing Mono",
            probe_bdf,
            {"spacing": MONO, "weight": 100},
        ),
        (
            "Probe-Missing-Dual.bdf",
            "Probe Missing Dual",
            probe_bdf,
            {"spacing": DUAL, "weight": 80},
        ),
        (
            "Probe-Win.ttf",
            "Probe Win",
            sans,
            {"spacing": DUAL, "weight": 150},
        ),
        (
            "Probe-Slanted.ttf",
            "Probe Slanted",
            sans,
            {"spacing": DUAL, "weight": 100, "slant": 100},
        ),
        (
            "Probe-No-Slant.ttf",
            "Probe No Slant",
            sans,
            {"spacing": DUAL, "weight": 100, "slant": None},
        ),
    )
    rules: list[str] = []
    for filename, family, data, props in specs:
        (probe_dir / filename).write_bytes(data)
        edits = [f'<edit name="family"><string>{family}</string></edit>']
        for key, value in props.items():
            if value is None:
                edits.append(f'<edit name="{key}" mode="delete_all"/>')
            else:
                edits.append(
                    f'<edit name="{key}" mode="assign"><int>{value}</int></edit>'
                )
        rules.append(
            f'<match target="scan"><test name="file"><string>{escape(str(probe_dir / filename))}'
            f"</string></test>{''.join(edits)}</match>"
        )
    conf = folder / "fonts-probe.conf"
    conf.write_text(
        "\n".join(
            [
                '<?xml version="1.0"?>',
                "<fontconfig>",
                f"<dir>{escape(str(probe_dir))}</dir>",
                '<cachedir prefix="xdg">fontconfig</cachedir>',
                *rules,
                "</fontconfig>",
                "",
            ]
        )
    )
    return conf


def _capture_probe_debug(binary: Path, out: Path, ref_lang_dir: Path) -> list[str]:
    """Capture 100%-exact Fontconfig fallback probe diagnostics from pinned OpenTTD 15.3."""
    folder = out / "probe-input"
    conf = write_probe_fonts(folder)
    probe_dir = folder / "probe"
    run_dir = out / "run-probe"
    completed = run_reference_console(
        binary,
        run_dir,
        [
            "fonts_scenario begin",
            f'font medium "{probe_dir / "Probe-Missing-Prop.bdf"}" 12',
            "fonts_scenario language en_GB",
            "fonts_scenario print probe-lang-en",
            f'font mono "{probe_dir / "Probe-Missing-Mono.bdf"}" 12',
            "fonts_scenario text hebrew",
            "fonts_scenario print probe-text-hebrew",
            "fonts_scenario text arabic",
            "fonts_scenario print probe-text-arabic",
            "fonts_scenario end",
        ],
        ref_lang_dir,
        ConsoleRun(
            args=("-d", "fontcache=2"),
            extra_env={"FONTCONFIG_FILE": str(conf)},
            ticks=5,
            seed=1402,
        ),
    )
    if completed.returncode != 0:
        raise RuntimeError(
            f"fonts probe reference exited {completed.returncode}:\n{completed.stderr[-2000:]}"
        )
    observed = _canonicalize_lines(
        completed.stderr.splitlines(), (run_dir / "work", folder)
    )
    begin = next(
        i for i, line in enumerate(observed) if line.startswith("FONTS part begin")
    )
    stage_starts = {
        "FONTS part language en_GB": "probe-lang-en",
        "FONTS part text hebrew": "probe-text-hebrew",
        "FONTS part text arabic": "probe-text-arabic",
    }
    tagged: list[str] = []
    by_stage: dict[str, list[str]] = {s: [] for s in PROBE_DEBUG_STAGES}
    stage = ""
    for line in observed[begin:]:
        if line in stage_starts:
            stage = stage_starts[line]
            tagged.append(f"FONTS probe {stage}")
        elif line.startswith("FONTS part "):
            stage = ""
        elif stage and (line.startswith("[fontcache:") or "FreeType" in line):
            by_stage[stage].append(line)
            tagged.append(line)
    for name in PROBE_DEBUG_STAGES:
        if not any('" misses glyphs' in line for line in by_stage[name]):
            raise RuntimeError(
                f"probe-debug stage {name} did not emit any missing-glyph probes"
            )
    for name in ("probe-lang-en", "probe-text-hebrew"):
        if not any('" misses no glyphs' in line for line in by_stage[name]):
            raise RuntimeError(
                f"probe-debug stage {name} did not emit a winning fallback probe"
            )
    return tagged


def capture(binary: Path, out: Path, ref_lang_dir: Path) -> str:
    """Capture main fonts pass, sprite-widths pass, and deterministic probe-debug pass."""
    folder = out / "fonts-input"
    sans = write_fonts(folder)
    env = {"FONTCONFIG_FILE": str(folder / "fonts.conf")}

    run_dir = out / "run-main"
    completed = run_reference_console(
        binary,
        run_dir,
        _console_script(folder),
        ref_lang_dir,
        ConsoleRun(
            args=("-d", "fontcache=2"),
            extra_env=env,
            personal_files={"personal-font.ttf": sans},
            ticks=5,
            seed=1402,
        ),
    )
    if completed.returncode != 0:
        raise RuntimeError(
            f"fonts reference exited {completed.returncode}:\n{completed.stderr[-2000:]}"
        )
    prefixes = (run_dir / "work", folder)
    observed = _canonicalize_lines(completed.stderr.splitlines(), prefixes)
    missing = [text for text in EXPECTED if not any(text in line for line in observed)]
    if missing:
        raise RuntimeError(f"fonts capture missed expected markers: {missing}")

    # Brief sprite-widths pass so fonts-oracle.txt also covers `widths sprite` for default cargo test.
    sprite_run = out / "run-sprite-widths"
    sprite_done = run_reference_console(
        binary,
        sprite_run,
        [
            "fonts_scenario begin",
            "text_layout_scenario sprites on",
            "fonts_scenario widths sprite",
            "text_layout_scenario sprites off",
            "fonts_scenario end",
        ],
        ref_lang_dir,
        ConsoleRun(args=("-d", "fontcache=2"), extra_env=env, ticks=5, seed=1402),
    )
    if sprite_done.returncode != 0:
        raise RuntimeError(
            f"fonts sprite-widths reference exited {sprite_done.returncode}:\n"
            f"{sprite_done.stderr[-2000:]}"
        )
    sprite_widths = [
        line
        for line in sprite_done.stderr.splitlines()
        if line.startswith("FONTS widths sprite ")
    ]
    if len(sprite_widths) != 8:
        raise RuntimeError(f"expected 8 sprite width lines, got {len(sprite_widths)}")

    probe_lines = _capture_probe_debug(binary, out, ref_lang_dir)

    # Keep main lines starting from `FONTS part begin ` (after startup), plus sprite-widths and probe-debug.
    begin = next(
        i for i, line in enumerate(observed) if line.startswith("FONTS part begin")
    )
    return "\n".join([*sprite_widths, *observed[begin:], *probe_lines]) + "\n"


def _parse_font_body(line: str) -> str:
    """Return the `<name>` prefix of `FONTS <name> size ...` or `FONTS <name> char ...`."""
    rest = line.removeprefix("FONTS ")
    for marker in (" size ", " char "):
        if marker in rest:
            return rest[: rest.index(marker)]
    raise RuntimeError(f"unexpected FONTS line: {line}")


_STAGE_BY_PART_AND_NAME: Mapping[tuple[str, str], str] = {
    ("widths", "default"): "names",
    ("widths", "named"): "bitmaps-mono",
    ("language", "he_IL"): "hebrew",
    ("language", "ar_EG"): "arabic",
    ("language", "en_GB"): "english",
    ("aa", "off"): "bitmaps-medium-aa-off",
    ("aa", "on"): "widths-bitmap",
    ("print", "arabic"): "bitmaps-medium-aa-on",
}
_STAGE_BY_PART: Mapping[str, str] = {
    "fonts": "fonts",
    "clearing": "clearing",
    "end": "end",
}
DEBUG_STAGES = (
    "begin",
    "fonts",
    "clearing",
    "names",
    "bitmaps-mono",
    "hebrew",
    "arabic",
    "bitmaps-medium-aa-on",
    "bitmaps-medium-aa-off",
    "widths-bitmap",
    "english",
    "text-plain",
    "text-code",
    "text-hebrew",
    "text-arabic",
    "end",
)


def _next_debug_stage(stage: str, part: str, name: str) -> str:
    """Deterministic milestone bucket for [fontcache:*] / FreeType debug lines."""
    if part == "text":
        return f"text-{name}"
    return _STAGE_BY_PART_AND_NAME.get((part, name), _STAGE_BY_PART.get(part, stage))


# Strictly higher-weight copies in `installed/` whose probing depends on whether Fontconfig's
# path-hashed FcFontList visits the unique lower-weight winner first (`weight > best_weight`).
# Every guaranteed probe (`weight_distance <= winner_distance`) is kept intact and compared!
_PRUNED_PROBES: dict[str, frozenset[str]] = {
    "hebrew": frozenset({"OpenTTD-Small.ttf", "OpenTTD-Sans.ttf", "Copy-Dual.ttf"}),
    "english": frozenset(
        {"OpenTTD-Mono.ttf", "OpenTTD-Small.ttf", "OpenTTD-Sans.ttf", "Copy-Dual.ttf"}
    ),
    "text-hebrew": frozenset(
        {"Copy-Bold.ttf", "Copy-Regular.ttf", "Copy-Dual.ttf", "Copy-No-Weight.ttf"}
    ),
}
PROBE_DEBUG_STAGES = ("probe-lang-en", "probe-text-hebrew", "probe-text-arabic")


def _probe_block_at(lines: Sequence[str], start: int) -> tuple[str, int] | None:
    """If `lines[start]` begins an `FcFontList` fallback probe block, return `(filename, end)`."""
    line = lines[start]
    for folder in ("installed", "probe"):
        prefix = f"[fontcache:2] Requested '<root>/{folder}/"
        if line.startswith(prefix):
            font_path = line.split("'", 2)[1]
            fname = font_path.rsplit("/", 1)[-1]
            req_prefix = f"[fontcache:2] Requested '{font_path}'"
            miss_prefix = f'[fontcache:1] Font "{font_path}" misses'
            j = start
            while j < len(lines) and lines[j].startswith(req_prefix):
                j += 1
            if j < len(lines) and lines[j].startswith(
                "[fontcache:0] Font is missing glyphs"
            ):
                j += 1
            if j < len(lines) and lines[j].startswith(miss_prefix):
                return fname, j + 1
    return None


def _canonicalize_probe_blocks(
    lines: Sequence[str], pruned: frozenset[str]
) -> list[str]:
    """Keep all non-pruned fallback probe blocks intact, sorting consecutive probe blocks
    lexicographically to remove Fontconfig's path-hashed FcFontList iteration order."""
    out: list[str] = []
    pending: list[list[str]] = []

    def flush() -> None:
        if pending:
            for block in sorted(pending):
                out.extend(block)
            pending.clear()

    i = 0
    while i < len(lines):
        found = _probe_block_at(lines, i)
        if found is not None:
            fname, end = found
            if fname not in pruned:
                pending.append(list(lines[i:end]))
            i = end
            continue
        flush()
        out.append(lines[i])
        i += 1
    flush()
    return out


def _canonicalize_debug_stage(stage: str, lines: Sequence[str]) -> list[str]:
    """Keep debug streams invariant under Fontconfig's path-hashed FcFontList order."""
    if stage in ("arabic", "text-arabic", *PROBE_DEBUG_STAGES):
        return _canonicalize_probe_blocks(lines, frozenset())
    if stage in _PRUNED_PROBES:
        return _canonicalize_probe_blocks(lines, _PRUNED_PROBES[stage])
    return list(lines)


class _FontsFold:
    def __init__(self) -> None:
        self.sprite_widths: list[str] = []
        self.sprite_fonts: dict[str, list[str]] = {}
        self.default_fonts: dict[str, list[str]] = {}
        self.clearing: dict[str, list[str]] = {}
        self.widths: list[str] = []
        self.prints: list[tuple[str, list[str]]] = []
        self.debug_by_stage: dict[str, list[str]] = {s: [] for s in DEBUG_STAGES}
        self.probe_debug: dict[str, list[str]] = {s: [] for s in PROBE_DEBUG_STAGES}
        self.stage = "begin"
        self.probe_stage = ""
        self.current_part = ""

    def _ingest_body(self, line: str) -> None:
        if self.current_part == "fonts":
            key = _parse_font_body(line)
            target = (
                self.sprite_fonts if key.startswith("sprite ") else self.default_fonts
            )
            target.setdefault(key, []).append(line)
        elif self.current_part == "clearing":
            self.clearing.setdefault(_parse_font_body(line), []).append(line)
        elif self.current_part == "print":
            self.prints[-1][1].append(line)

    def ingest(self, line: str) -> None:
        if line.startswith("FONTS probe "):
            self.probe_stage = line.removeprefix("FONTS probe ").strip()
        elif line.startswith("FONTS widths sprite "):
            parts = line.split(" ")
            self.sprite_widths.append(f"{parts[3]} {parts[4]} {digest_lines([line])}")
        elif line.startswith("[fontcache:") or (
            not line.startswith("FONTS ") and "FreeType" in line
        ):
            if line != "[fontcache:2] Initialized":
                if self.probe_stage:
                    self.probe_debug[self.probe_stage].append(line)
                else:
                    self.debug_by_stage[self.stage].append(line)
        elif line.startswith("FONTS part "):
            part, _, name = line.removeprefix("FONTS part ").strip().partition(" ")
            self.current_part = part
            if part == "print":
                self.prints.append((name, []))
            self.stage = _next_debug_stage(self.stage, part, name)
        elif line.startswith("FONTS widths "):
            parts = line.split(" ")
            self.widths.append(
                f"{parts[2]} {parts[3]} {parts[4]} {digest_lines([line])}"
            )
        elif line != "FONTS complete":
            self._ingest_body(line)

    def emit(self, section: Callable[[str, Iterable[str]], list[str]]) -> list[str]:
        return [
            *section("sprite-widths", self.sprite_widths),
            *section(
                "sprite-fonts",
                [f"{k} {digest_lines(v)}" for k, v in self.sprite_fonts.items()],
            ),
            *section(
                "default-fonts",
                [f"{k} {digest_lines(v)}" for k, v in self.default_fonts.items()],
            ),
            *section(
                "clearing",
                [f"{k} {digest_lines(v)}" for k, v in self.clearing.items()],
            ),
            *section("widths", self.widths),
            *section(
                "print",
                [
                    f"{i} {name} {digest_lines(grp)}"
                    for i, (name, grp) in enumerate(self.prints)
                ],
            ),
            *section(
                "debug",
                [
                    f"{s} {digest_lines(_canonicalize_debug_stage(s, self.debug_by_stage[s]))}"
                    for s in DEBUG_STAGES
                ],
            ),
            *section(
                "probe-debug",
                [
                    f"{s} {digest_lines(_canonicalize_debug_stage(s, self.probe_debug[s]))}"
                    for s in PROBE_DEBUG_STAGES
                ],
            ),
        ]


def convert(
    lines: Sequence[str],
    section: Callable[[str, Iterable[str]], list[str]],
) -> list[str]:
    """Fold pinned-original fonts stream into compact hierarchical FNV-1a sections."""
    fold = _FontsFold()
    for line in lines:
        fold.ingest(line)
    return fold.emit(section)
