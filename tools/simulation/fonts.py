"""What both games measure, render and look up in the same fonts (#1402).

A console command prints the measures of the four fonts, and for some 400 characters the glyph,
its width and a digest of its sprite: for the sprite fonts and the games' own TrueType fonts at
several interface scales, and for the fonts that the `font` command then loads by path and by
name. Some of those are bitmap fonts and damaged files that this module writes. A Fontconfig file
of the run lists one folder of fonts, so no result depends on what the machine has installed; its
rules give copies of one font other spacings, slants and weights, which the search for a fallback
font reads. The command's lines, the `fontcache` debug lines and the console's log must match.
"""

import shutil
import struct
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path
from typing import NotRequired
from xml.sax.saxutils import escape

from . import core
from .console_adapter import console_adapter

NAME = "fonts"
ADAPTER = core.ROOT / "tools/simulation/fonts-console.cpp"
CONSOLE_LOG = "fonts-console.txt"
# Personal folders of the two builds, below the run's home.
PERSONAL = (".openttd", ".openttd-rust")
OWN_FONTS = tuple(f"OpenTTD-{name}.ttf" for name in ("Sans", "Small", "Serif", "Mono"))


class Scenario(core.Scenario):
    fonts: bool
    # The folder that `write_fonts` made, for a preparation game.
    font_files: NotRequired[str]


class Result(core.Result, total=False):
    """The number of lines the original printed."""

    fonts: int


# The copies of OpenTTD-Sans.ttf that the Fontconfig file lists beside the games' own fonts, with
# the properties its rules set; None deletes one. Searches for a monospaced font consider the ones
# whose spacing is 100, and all searches those whose spacing is 90.
MONO, DUAL = 100, 90
COPIES: Mapping[str, Mapping[str, int | None]] = {
    "Bold": {"spacing": MONO, "weight": 200},
    "Regular": {"spacing": MONO, "weight": 80},
    # As near as the one above, so the later of the two wins.
    "Medium": {"spacing": MONO, "weight": 100},
    "Slanted": {"spacing": MONO, "weight": 100, "slant": 100},
    # The search reads the spacing again where there is no slant.
    "No Slant": {"spacing": MONO, "weight": 100, "slant": None},
    # And the slant where there is no weight.
    "No Weight": {"spacing": MONO, "weight": None},
    "Dual": {"spacing": DUAL, "weight": 210},
}


def bdf(registry: str, encoding: str, codes: Sequence[int]) -> str:
    """A bitmap font 12 pixels high, whose glyphs differ in their size, offset and advance."""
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
    """A TrueType file without outlines, with bitmaps of `A` to `C` in several sizes. The
    original chooses the wrong one of three or more sizes when it has none of the size asked."""
    first, count = ord("A"), 3
    # Glyph 0, which stands for a missing character, has no bitmap.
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
        # Without padding between the rows.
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
    """The configuration that lists one folder, and changes the properties of the copies."""
    rules = []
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


def copy_name(name: str) -> str:
    return f"Copy-{name.replace(' ', '-')}.ttf"


def write_fonts(folder: Path, own_fonts: Path) -> None:
    """The files that both games read by the same paths."""
    installed, files = folder / "installed", folder / "files"
    for path in (installed, files, folder / "personal"):
        shutil.rmtree(path, ignore_errors=True)
        path.mkdir(parents=True)
    for name in OWN_FONTS:
        shutil.copyfile(own_fonts / name, installed / name)
    sans = (own_fonts / "OpenTTD-Sans.ttf").read_bytes()
    for name in COPIES:
        (installed / copy_name(name)).write_bytes(sans)
    # A name that no working folder has: only the search through the games' folders finds it.
    (folder / "personal/personal-font.ttf").write_bytes(sans)
    (folder / "fonts.conf").write_text(fontconfig(installed))
    # Without its tables; and with those that come first in the file, which leaves it no name.
    (files / "truncated.ttf").write_bytes(sans[:100])
    (files / "nameless.ttf").write_bytes(sans[: len(sans) // 3])
    (files / "text.ttf").write_text("This is no font.\n")
    codes = [*range(0x20, 0x5B), 0xE9]
    (files / "unicode.bdf").write_text(bdf("ISO10646", "1", codes))
    (files / "own-encoding.bdf").write_text(bdf("TEST", "0", codes))
    (files / "strikes.ttf").write_bytes(strikes((10, 16, 24, 40)))


def font(size: str, *arguments: object) -> list[str]:
    """The `font` command, and what the fonts then are."""
    given = " ".join(f'"{argument}"' for argument in arguments)
    return [f"font {size} {given}", f"fonts_scenario print {size}"]


def console(folder: Path, log: Path) -> list[str]:
    installed, files = folder / "installed", folder / "files"
    mono = installed / "OpenTTD-Mono.ttf"

    def names() -> list[str]:
        """Each way to name a font, and a size of 0, for which the font's own is used."""
        return [
            *font("medium", installed / "OpenTTD-Serif.ttf", 14),
            *font("medium", 0),
            *font("small", installed / "OpenTTD-Sans.ttf", 0),
            *font("large", installed / "OpenTTD-Small.ttf", 0),
            *font("large", "personal-font.ttf", 20),
            *font("small", "OpenTTD Serif"),
            *font("small", "openttd SERIF,   regular", 9),
            *font("medium", "OpenTTD Serif,", 11),
            *font("mono", mono),
            *font("mono", "Copy Dual, bold", 12),
            # Another style than the font has, a family that no font has, and no family.
            *font("mono", "OpenTTD Serif, Oblique"),
            *font("mono", "No Such Font", 0),
            *font("mono", ", Bold"),
            *font("mono", files / "truncated.ttf"),
            *font("mono", files / "text.ttf"),
            *font("mono", files / "no-such-file.ttf"),
        ]

    def bitmaps(size: str) -> list[str]:
        """Bitmap fonts, whose sizes are fixed."""
        return [
            line
            for name, sizes in (
                ("unicode.bdf", (12, 0, 40)),
                ("own-encoding.bdf", (12, 5)),
                ("strikes.ttf", (1, 10, 12, 14, 16, 21, 24, 40, 60, 0)),
            )
            for requested in sizes
            for line in font(size, files / name, requested)
        ]

    default = [
        line
        for size in ("medium", "small", "large", "mono")
        for line in font(size, "", 0)
    ]
    return [
        f'script "{log}"',
        "fonts_scenario begin",
        "fonts_scenario fonts",
        "fonts_scenario clearing",
        "fonts_scenario widths default",
        *names(),
        "fonts_scenario widths named",
        *bitmaps("mono"),
        *default,
        # The mono font has no Hebrew, the listed ones do. No font has Arabic.
        "fonts_scenario language he_IL",
        "fonts_scenario print hebrew-default",
        *font("medium", mono, 10),
        *font("small", mono, 10),
        "fonts_scenario language ar_EG",
        "fonts_scenario print arabic",
        # Without a font that has all characters the configured ones stay, so here the medium
        # font, which has a shadow, can be a bitmap font.
        *bitmaps("medium"),
        "fonts_scenario aa off",
        *bitmaps("medium"),
        "fonts_scenario aa on",
        "fonts_scenario widths bitmap",
        "fonts_scenario language en_GB",
        *default,
        *font("mono", mono, 10),
        *(
            line
            for text in ("plain", "code", "hebrew", "arabic")
            for line in (f"fonts_scenario text {text}", "fonts_scenario print text")
        ),
        *default,
        "fonts_scenario end",
        "script",
    ]


def scenarios(_soak: bool) -> list[Scenario]:
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1402,
            "map_log2": 6,
            "ticks": 5,
            "land_generator": 0,
            "short_checkpoint": True,
            "fonts": True,
        }
    ]


def install(scenario: Scenario, run_dir: Path) -> None:
    if source := scenario.get("font_files"):
        for name in PERSONAL:
            shutil.copytree(
                Path(source) / "personal", run_dir / name, dirs_exist_ok=True
            )


def game_args(scenario: Scenario) -> list[str]:
    return ["-d", "fontcache=2"] if "font_files" in scenario else []


def game_environment(scenario: Scenario) -> dict[str, str]:
    source = scenario.get("font_files")
    return {"FONTCONFIG_FILE": f"{source}/fonts.conf"} if source else {}


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(build, folder, env, ADAPTER, "fonts")


# What the original must print, so that no part of the scenario goes blind.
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
CONSOLE_EXPECTED = (
    'Requested: "No Such Font", size 0',
    'Currently active: "sprite", size',
    "Using system fallback font instead.",
    "to see how to solve this.",
)


def observed(lines: Sequence[str], folders: Sequence[Path]) -> list[str]:
    """The lines about fonts, without the time of a debug line and the role's own folders."""
    result = []
    for line in lines:
        if "[fontcache:" in line:
            line = line[line.index("[fontcache:") :]
        elif not line.startswith("FONTS ") and "FreeType" not in line:
            continue
        for folder in folders:
            line = line.replace(f"{folder}/", "<game>/")
        result.append(line)
    return result


def compare(
    what: str,
    lines: Mapping[core.Role, list[str]],
    expected: Sequence[str],
) -> int:
    reference, candidate = (lines[role] for role in core.ROLES)
    missing = [text for text in expected if not any(text in line for line in reference)]
    if missing:
        raise RuntimeError(f"{what}: the original did not print {missing}")
    if reference != candidate:
        difference = core.first_difference(reference, candidate)
        raise RuntimeError(f"{what} differ: {difference}")
    return len(reference)


def ends(
    capture: Callable[[str, Sequence[str]], dict[str, core.Run]],
    name: str,
    arguments: Sequence[object],
    message: str,
) -> None:
    """Load a mono font with which both games must end with a message."""
    runs = capture(name, ["fonts_scenario begin", *font("mono", *arguments)])
    lines = {
        role: [
            f"exit {runs[role]['exit']}",
            *(message for line in runs[role]["log"] if message in line),
        ]
        for role in core.ROLES
    }
    compare(f"ends of {name}", lines, [message])


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    folder = job.out / scenario["name"] / "input"
    own_fonts = {role: job.builds[role] / "baseset" for role in core.ROLES}
    for name in OWN_FONTS:
        reference, candidate = (
            (own_fonts[role] / name).read_bytes() for role in core.ROLES
        )
        if reference != candidate:
            raise RuntimeError(f"the games have another {name}")
    write_fonts(folder, own_fonts["reference"])
    executables = job.prepared_console("fonts", adapter, folder)

    def capture(name: str, extra: Sequence[str] | None = None) -> dict[str, core.Run]:
        def game(role: str) -> Scenario:
            log = folder / role / name / CONSOLE_LOG
            lines = console(folder, log) if extra is None else list(extra)
            return {**scenario, "font_files": str(folder), "console": lines}

        return job.capture_pair(game, executables, folder, name)

    runs = capture("capture")
    exits = [runs[role]["exit"] for role in core.ROLES]
    if any(exits):
        raise RuntimeError(f"exits {exits}")
    folders = {
        role: (runs[role]["dir"], folder / role, job.builds[role])
        for role in core.ROLES
    }
    result["fonts"] = compare(
        "fonts",
        {role: observed(runs[role]["log"], folders[role]) for role in core.ROLES},
        EXPECTED,
    )
    logs = {
        role: [
            line.replace(f"{runs[role]['dir']}/", "<run>/")
            for line in (runs[role]["dir"] / CONSOLE_LOG)
            .read_text(errors="replace")
            .splitlines()
        ]
        for role in core.ROLES
    }
    compare("console lines", logs, CONSOLE_EXPECTED)

    # A glyph that is too large ends the game, and so does a font without a name.
    ends(capture, "too-large", ["OpenTTD Serif", 600], "Font glyph is too large")
    nameless = folder / "files/nameless.ttf"
    ends(capture, "nameless", [nameless, 10], "string pointer is null")
    return scenario
