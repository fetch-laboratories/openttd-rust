"""Real file-loaded NewGRF interpreter, failure and reset/reload comparisons."""

import calendar
import struct
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import NotRequired, TypedDict, cast

from . import core
from .console_adapter import console_adapter


class Scenario(TypedDict):
    name: str
    kind: str
    save: str
    newgrf_loading: str
    short_checkpoint: bool
    ticks: int
    console: NotRequired[list[str]]
    executables: NotRequired[dict[str, Path]]
    role_inputs: NotRequired[dict[str, dict[str, str]]]
    loading_fixture_dir: NotRequired[str]


class Run(TypedDict):
    exit: int
    log: list[str]
    snapshots: list[Path]


class Result(TypedDict, total=False):
    loading_input: object
    problems: list[str]
    differences: list[core.Difference]


ADAPTER = core.ROOT / "tools/simulation/newgrf-loading-console.cpp"
# Reference town-name lines per scenario and mode, compared with the candidate run.
TOWN_NAMES: dict[tuple[str, str], list[str]] = {}


def scenarios(soak: bool) -> list[Scenario]:
    return [
        {
            "name": "newgrf-loading-" + mode,
            "kind": "save",
            "save": str(core.ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            "newgrf_loading": mode,
            "short_checkpoint": True,
            "ticks": 74 if soak else 1,
        }
        for mode in ("v1", "v2", "bindings", "reload")
    ]


def game_args(scenario: Scenario) -> list[str]:
    return ["-d", "grf=1"] if "newgrf_loading" in scenario else []


def dword(value: int) -> bytes:
    return struct.pack("<I", value)


def param(target: int, value: int, operation: int = 0, source: int = 255) -> bytes:
    return bytes((13, target, operation, source, 255)) + dword(value)


@dataclass(frozen=True)
class Real:
    """A real sprite: inline in container version 1, and in version 2 a reference from the
    data section (length 4, type 0xFD, an ID) to a record of the sprite section. A block of
    one palette colour, of one pixel unless version 2 is given a size and an offset, in
    which every other pixel may have another colour."""

    pixel: int = 0
    width: int = 1
    height: int = 1
    x: int = 0
    y: int = 0
    other: int | None = None

    def record(self) -> bytes:
        """The version 2 record without its ID and length: palette pixels at normal zoom, the
        size, the offsets, and the pixels as literal runs of the LZ coding."""
        other = self.pixel if self.other is None else self.other
        pixels = bytes(
            (self.pixel, other)[n % 2] for n in range(self.width * self.height)
        )
        runs = (pixels[at : at + 127] for at in range(0, len(pixels), 127))
        data = b"".join(bytes((len(run),)) + run for run in runs)
        size = struct.pack("<HHhh", self.height, self.width, self.x, self.y)
        return bytes((0x04, 0)) + size + data


@dataclass(frozen=True)
class Inline:
    """A real sprite inline in the data section in either container version, which version
    2's LoadNextSprite rejects and Action 0x11 skips as an unexpected real sprite."""

    pixel: int = 0


@dataclass(frozen=True)
class Raw:
    """A data-section sprite written as given, header included."""

    data: bytes


Sprite = bytes | Real | Inline | Raw


def inline_sprite(pixel: int, length: Callable[[int], bytes]) -> bytes:
    """A 1x1 palette sprite: type, the 7-byte header and one LZ-coded pixel."""
    return length(9) + bytes((1, 1)) + struct.pack("<Hhh", 1, 0, 0) + bytes((1, pixel))


def grf(actions: Sequence[Sprite], version: int) -> bytes:
    """Construct both documented container encodings; version 2's sprite section holds a
    record per Real, numbered from 1 in order."""
    length: Callable[[int], bytes] = (
        dword if version == 2 else lambda n: struct.pack("<H", n)
    )
    body = length(4) + b"\xff" + dword(len(actions))
    section, sprites = b"", 0
    for action in actions:
        if isinstance(action, bytes):
            body += length(len(action)) + b"\xff" + action
        elif isinstance(action, Raw):
            body += action.data
        elif isinstance(action, Inline) or version == 1:
            body += inline_sprite(action.pixel, length)
        else:
            sprites += 1
            body += dword(4) + b"\xfd" + dword(sprites)
            record = action.record()
            section += dword(sprites) + dword(len(record)) + record
    body += length(0)
    if version == 1:
        return body
    return (
        b"\x00\x00GRF\x82\r\n\x1a\n"
        + dword(len(body) + 1)
        + b"\x00"
        + body
        + section
        + dword(0)
    )


def info(identifier: bytes) -> bytes:
    return b"\x08\x08" + identifier + b"Interpreter fixture\x00Loading test\x00"


def action2(
    feature: int,
    setid: int,
    ranges: Sequence[tuple[int, int, int]],
    default: int = 0x7FFF,
    kind: int = 0x81,
    variable: int = 0x0C,
) -> bytes:
    width = {0x81: 1, 0x85: 2, 0x89: 4}[kind]

    def pack(value: int) -> bytes:
        return value.to_bytes(width, "little")

    return (
        bytes((2, feature, setid, kind, variable, 0))
        + pack((1 << (width * 8)) - 1)
        + bytes((len(ranges),))
        + b"".join(
            struct.pack("<H", group) + pack(low) + pack(high)
            for group, low, high in ranges
        )
        + struct.pack("<H", default)
    )


def fixtures(folder: Path, version: int) -> None:
    folder.mkdir(parents=True, exist_ok=True)
    seasonal = bytes(
        (month * 37 + day * 11) % 256 for month in range(12) for day in range(32)
    )
    for name, identifier, table in (
        ("snow", b"SN17", seasonal),
        ("snow-duplicate", b"SN18", bytes([17]) * 384),
    ):
        action8 = (
            bytes((8, 7 if version == 1 else 8))
            + identifier
            + b"Snow fixture\0Seasonal\0"
        )
        action0 = bytes((0, 8, 1, 1, 0, 0x10)) + table
        (folder / f"{name}.grf").write_bytes(grf([action8, action0], version))
    main = [
        info(b"R471"),
        param(0, 77),
        bytes((16, 0x42)),
        bytes((6, 0, 1, 4, 255)),
        bytes((9, 0, 1, 2, 0, 0x42)),
        param(1, 999),
        bytes((16, 0x42)),
        param(1, 123),
        param(2, 0),
        bytes((16, 0x31)),
        param(2, 1, operation=1, source=2),
        bytes((9, 2, 1, 4, 2, 0x31)),
        # A complete usable road engine definition, parsed natively at activation.
        bytes((0, 1, 5, 1, 0, 0, 0, 0, 6, 15, 8, 124, 15, 33, 4, 255)),
        # General-sprite reservation persists from reserve to activation.
        bytes((13, 3, 0, 0, 254)) + dword((3 << 16) | (8 << 8) | 255),
        # Nonfatal GRM exhaustion must not disable the file.
        bytes((13, 4, 0, 4, 254)) + dword((129 << 16) | (11 << 8) | 255),
        bytes((13, 30, 0, 0x13, 254)) + dword(0xFFFF),
        bytes((9, 0x85, 1, 0, 13, 0x66)),
        param(31, 999),
        bytes((16, 0x66)),
        param(31, 66),
        param(32, 0, operation=128),
        bytes((7, 0, 1, 2, 77, 1)),
        param(32, 55),
        bytes((13, 35, 0, 0x84, 0)),
        param(40, 0xFFFFFFFF),
        param(40, 2, operation=1, source=40),
        param(41, 0x80000000),
        param(41, 0xFFFFFFFF, operation=6, source=41),
        param(42, 0xFFFFFFF7),
        param(42, 2, operation=10, source=42),
        param(43, 17),
        param(43, 0, operation=9, source=43),
        param(20, 0xFFFFFFFF),
        bytes((6, 20, 0x84, 5, 255)),
        param(22, 1),
        bytes((14, 1)) + b"V471",
    ]
    main += [
        # The first overlapping range supplies the actual build/refit capacity.
        bytes((0, 1, 3, 1, 0, 0x17, 8, 0x1C, 32, 0x1D, 255, 255)),
        bytes((2, 1, 12, 0x80, 2, 0, 3)) + struct.pack("<HHH", 0x8037, 0x8042, 0x8037),
        bytes((1, 1, 1, 0, 0)),  # A zero-sized Action1 set needs no real sprites.
        bytes((2, 1, 13, 0, 0)),
        bytes((2, 1, 14, 1, 0, 55, 128)),
        bytes((2, 1, 15, 2, 2)) + struct.pack("<HHHH", 0x8037, 0x8037, 0x8037, 0x8037),
        bytes((2, 1, 16, 2, 2)) + struct.pack("<HHHH", 0x8037, 0x8042, 0x8037, 0x8037),
        action2(1, 17, [], default=15, kind=0x85, variable=0x1A),
        bytes((2, 1, 18, 0x81, 0x7E, 17, 0x40, 255, 0, 0, 1))
        + struct.pack("<HBBH", 16, 0, 255, 14),
        action2(
            1,
            10,
            [(18, 0x15, 0x20), (12, 1, 1), (0x8042, 0, 0xFFFFFFFF)],
            default=13,
            kind=0x89,
        ),
        bytes((3, 1, 1, 0, 0, 10, 0)),
        # A native station definition consumes the file-loaded callback graph.
        bytes((0, 4, 3, 1, 0, 8))
        + b"A485"
        + bytes((9, 8))
        + dword(0) * 8
        + bytes((11, 1)),
        action2(4, 11, [(0x8001, 0x13, 0x13)], kind=0x85),
        bytes((3, 4, 1, 0, 0, 11, 0)),
    ]
    main += [
        bytes((0, 9, 1, 1, 0, 8, 0)),
        bytes((2, 9, 20, 0x41))
        + struct.pack("<HHH", 1, 0, 2)
        + bytes((0,))
        + struct.pack("<HHH", 1, 0, 0x12)
        + bytes((0, 0, 0, 1, 1, 1, 0, 0, 0)),
        bytes((3, 9, 1, 0, 0, 20, 0)),
    ]
    for variant in range(3):
        main += [
            bytes((0, 10, 7, 1, variant, 8, 0, 10, 1))
            + dword(7)
            + bytes((0, 0, 0xFE, 0, 0, 0, 0x80))
            + bytes((0x0F, 1, 0x16, 255, 255, 255, 0x21, 4, 0x1A))
            + dword(1 << 15)
            + bytes((0x0B, 1)),
        ]
        if variant == 0:
            payload = struct.pack("<hhhHHB", -2, 0, 0, 7, 0, 0)
        elif variant == 1:
            payload = bytes((0, 0, 0, 1, 0, 0))
        else:
            payload = bytes((0, 1, 1, 1, 0))
        main += [
            bytes((2, 10, 30 + variant, variant)) + payload,
            # Store 7 into register 1 before entering the production result.
            bytes((2, 10, 40 + variant, 0x81, 0x1A, 0x20, 7, 14, 0x1A, 0, 1, 1))
            + struct.pack("<HBBH", 30 + variant, 0, 255, 0x7FFF),
            bytes((3, 10, 1, variant, 0, 40 + variant, 0)),
        ]
    broken = [
        info(b"B471"),
        param(0, 21),
        # The speed mutation survives the following capacity read failure.
        bytes((0, 1, 2, 1, 1, 8, 88, 15)),
    ]
    graph_broken = [
        info(b"B485"),
        action2(1, 30, [(0x8003, 0, 255)]),
        # A callback and partial deterministic node remain pooled; slot 30 retains
        # its prior group until loader reset erases the temporary publication map.
        bytes((2, 1, 30, 0x81, 0x0C, 0, 255, 1, 4, 128)),
    ]

    def town_names(identifier: bytes, actions: Sequence[bytes]) -> list[bytes]:
        return [info(identifier)] + [bytes((15,)) + action for action in actions]

    def text(prob: int, value: bytes) -> bytes:
        return bytes((prob,)) + value + b"\x00"

    # ActionF: <id> [<lang> <name>]... 00 <parts> {<texts> <bitstart> <bitcount> {<prob> ...}}
    names_a = town_names(
        b"TNA5",
        [
            bytes((0x01, 1, 2, 0, 8)) + text(1, b"Al") + text(127, b"Be"),
            # A repeated definition appends a second part list.
            bytes((0x01, 1, 1, 8, 4)) + text(5, b"ton"),
            bytes((0x02, 1, 3, 12, 0)) + text(0, b"X") + text(3, b"Y") + text(0, b"Z"),
            # Two localized names; bit 7 of the second language is cleared.
            bytes((0x83, 0x7F))
            + b"Alpha\x00\x81Alpha US\x00\x00"
            # A 32-bit count follows the x86 shift masking of the original GB.
            + bytes((2, 2, 16, 2, 0x81, 0x01, 0x82, 0x02, 1, 30, 32))
            + text(1, b" Hill"),
            bytes((0x84, 0x7F))
            + b"Beta\x00\x00"
            + bytes((1, 2, 0, 16, 0xFF, 0x03))
            + text(1, b"Q"),
        ],
    )
    names_bad = town_names(
        b"TNX5",
        [
            bytes((0x05, 1, 1, 0, 1)) + text(1, b"ok"),
            bytes((0x80, 0x7F))
            + b"Bad\x00\x00"
            + bytes((1, 2, 0, 1))
            + text(1, b"ok")
            + bytes((0x81, 0x10)),
        ],
    )
    names_b = town_names(
        b"TNB5",
        [
            bytes((0x85, 0x7F))
            + b"Gamma\x00\x00"
            + bytes((1, 1, 0, 1))
            + text(1, b"Gam\x9e")
        ],
    )
    # The reference byte of the last part is missing.
    names_short = town_names(
        b"TNS5",
        [
            bytes((0x81, 0x7F))
            + b"Short\x00\x00"
            + bytes((2, 1, 0, 3))
            + text(2, b"Short")
            + bytes((3, 4, 4))
            + text(1, b"ort")
            + bytes((0x82,)),
        ],
    )
    for name, actions in (
        ("main", main),
        ("names-a", names_a),
        ("names-bad", names_bad),
        ("names-b", names_b),
        ("names-short", names_short),
        ("graph-broken", graph_broken),
        ("broken", broken),
        ("victim", [info(b"V471"), param(0, 999)]),
        (
            "fatal",
            [
                info(b"F471"),
                param(0, 11),
                bytes((13, 1, 0, 0, 254)) + dword((129 << 16) | (11 << 8) | 255),
            ],
        ),
        ("before", [bytes((9, 0x84, 4, 2)) + dword(0) + b"\x00", info(b"Z471")]),
        (
            "after",
            [info(b"E471"), bytes((9, 0x88, 4, 10)) + b"NONE\x00", param(0, 999)],
        ),
    ):
        (folder / f"{name}.grf").write_bytes(grf(actions, version))
    # Action 0's dispatch, one file per case: <00> <feature> <num-props> <num-info> <id>.
    for name, identifier, changes in (
        # A ship property no handler knows disables the file with the property's number.
        ("change-unknown", b"A0U5", [bytes((0, 2, 1, 1, 0, 0x7F))]),
        # Airports 127 and 128 pass the 128 a file may define: an invalid ID.
        ("change-invalid-id", b"A0I5", [bytes((0, 13, 1, 2, 127, 8, 0))]),
        # A feature past GSF_END is skipped; the canal property after it is read.
        (
            "change-past-end",
            b"A0E5",
            [bytes((0, 0x30, 1, 1, 0, 8, 0)), bytes((0, 5, 1, 1, 0, 8, 0))],
        ),
        # GSF_SIGNALS has no handler and is skipped likewise.
        (
            "change-signals",
            b"A0S5",
            [bytes((0, 14, 1, 1, 0, 8, 0)), bytes((0, 5, 1, 1, 1, 8, 0))],
        ),
        # Cargoes leave activation unhandled before their feature is marked.
        ("change-cargo", b"A0C5", [bytes((0, 11, 0, 1, 0))]),
        # Three properties announced, one present: the loop ends at the sprite's end.
        ("change-short", b"A0N5", [bytes((0, 5, 3, 1, 0, 8, 0))]),
        # The canal handler reads past the sprite.
        ("change-bounds", b"A0B5", [bytes((0, 5, 1, 1, 0, 8))]),
        # The safety scan: bridge property 0x0D and an absent source are safe ...
        (
            "safety-bridge",
            b"A0F5",
            [
                bytes((0, 6, 1, 1, 0, 0x0D, 0)),
                bytes((0, 8, 1, 1, 0, 0x11)) + b"NONEDEST",
            ],
        ),
        # ... a non-static source and any other property are not.
        ("safety-source", b"A0G5", [bytes((0, 8, 1, 1, 0, 0x11)) + b"R471DEST"]),
        ("safety-property", b"A0H5", [bytes((0, 1, 1, 1, 0, 8, 0))]),
    ):
        (folder / f"{name}.grf").write_bytes(grf([info(identifier), *changes], version))


def word(value: int) -> bytes:
    return struct.pack("<H", value)


def change(
    feature: int, first: int, count: int, properties: Sequence[tuple[int, bytes]]
) -> bytes:
    """Action 0: <00> <feature> <num-props> <num-info> <id> (<property> <new-info>)...; each
    property's bytes hold its values for all `count` IDs."""
    ident = bytes((first,)) if first < 0xFF else b"\xff" + word(first)
    return (
        bytes((0, feature, len(properties), count))
        + ident
        + b"".join(bytes((prop,)) + value for prop, value in properties)
    )


@dataclass(frozen=True)
class Act0File:
    """One Action 0 fixture file: its name, GRFID and actions after Action 8."""

    name: str
    grfid: bytes
    actions: tuple[Sprite, ...]


def bridge_tables(first: int, tables: int) -> bytes:
    """Property 0x0D's value: a table range and 32 sprite and palette words per table, a
    recolour bit in the first entry of each; a table at or past NUM_BRIDGE_PIECES takes 32
    dwords all the same."""
    value = bytes((first, tables))
    for table in range(first, first + tables):
        for sprite in range(32):
            image = 0x1000 + table * 32 + sprite
            pal = 0x300 + sprite
            if sprite == 0:
                image |= 0x8000
                pal |= 0x4000
            value += word(image & 0xFFFF) + word(pal)
    return value


def act0_files(version: int) -> list[Act0File]:
    """The fixture files of Action 0's badge, bridge, canal, cargo, global variable, object
    and sound features. An unknown property, an invalid ID and a read past the end each
    disable their file, so each such case is a file of its own."""
    badges = change(0x08, 0, 2, [(0x18, b"t/a\0t/b\0")])
    one_sound: list[Sprite] = (
        [bytes((0x11,)) + word(1), b"\xffRIFF9"]
        if version == 1
        else [bytes((0x11,)) + word(1), *reals(1, 190)]
    )
    two_sounds: list[Sprite] = (
        [bytes((0x11,)) + word(2), b"\xffRIFF9", b"\xffRIFF9"]
        if version == 1
        else [bytes((0x11,)) + word(2), *reals(2, 190)]
    )
    cargo = 63
    return [
        Act0File(
            "act0-badges",
            b"A0BD",
            (
                badges,
                # The table appended at its size.
                change(0x08, 2, 1, [(0x18, b"t/c\0")]),
                change(0x15, 0, 2, [(0x08, b"t/a\0t/b\0")]),
                # A defined tag remapped.
                change(0x15, 0, 1, [(0x08, b"t/c\0")]),
                # Flags truncated to the set's byte.
                change(0x15, 0, 2, [(0x09, dword(0x01) + dword(0x102))]),
                # The class rules: a member of a class that does not exist yet, a member of
                # an existing class, a member whose class label tag 6 defines later, and two
                # separators, whose class is the part before the first.
                change(0x15, 2, 4, [(0x08, b"u/x\0t/f\0v/1\0w/y/z\0")]),
                change(0x15, 6, 1, [(0x08, b"v\0")]),
                # A named member of a class whose class badge has no name.
                bytes((4, 21, 0x7F, 1, 2)) + b"named\0",
            ),
        ),
        Act0File(
            "act0-badge-undefined", b"A0BU", (change(0x15, 5, 1, [(0x09, dword(1))]),)
        ),
        # An unknown property on an undefined tag is an invalid ID.
        Act0File("act0-badge-unknown", b"A0BK", (change(0x15, 5, 1, [(0x0A, b"\0")]),)),
        Act0File(
            "act0-badge-last", b"A0BL", (change(0x15, 0xFFFE, 1, [(0x08, b"x\0")]),)
        ),
        # The first tag's flags survive the second's truncated read.
        Act0File(
            "act0-badge-truncated",
            b"A0BT",
            (
                change(0x15, 0, 2, [(0x08, b"t/d\0t/e\0")]),
                change(0x15, 0, 2, [(0x09, dword(4))]),
            ),
        ),
        # A badge table that starts neither at zero nor at its size.
        Act0File(
            "act0-badge-table-start", b"A0BW", (change(0x08, 3, 1, [(0x18, b"x\0")]),)
        ),
        Act0File(
            "act0-bridges",
            b"A0BR",
            (
                change(
                    0x06,
                    0,
                    2,
                    [
                        (0x0D, bridge_tables(5, 3) + bridge_tables(0, 1)),
                        (0x08, bytes((0, 5))),
                        (0x09, bytes((1, 2))),
                        (0x0A, bytes((17, 10))),
                        (0x0B, bytes((3, 4))),
                        (0x0C, word(0) + word(100)),
                        (0x0E, bytes((1, 0))),
                        (0x10, word(0x000E) + word(0x006D)),
                        (0x11, word(0x002D) + word(0x4830)),
                        (0x12, word(0x004E) + word(0x1234)),
                        (
                            0x15,
                            bytes((8,))
                            + bytes(range(1, 13))
                            + word(0x5555) * 2
                            + bytes((1, 0x0F, 0x0F)),
                        ),
                    ],
                ),
                # The long year and the word price overwrite bridge 0's byte forms; bridge 1
                # keeps them.
                change(0x06, 0, 1, [(0x0F, dword(0xFFFFFFFF)), (0x13, word(300))]),
                change(0x06, 2, 1, [(0x0F, dword(6000000)), (0x13, word(400))]),
                # Property 0x0D after 0x15 keeps the custom pillar flags; alone it sets the
                # invalid flag.
                change(0x06, 1, 2, [(0x0D, bridge_tables(2, 1) + bridge_tables(6, 1))]),
            ),
        ),
        Act0File("act0-bridge-last", b"A0BX", (change(0x06, 13, 1, [(0x08, b"\0")]),)),
        Act0File(
            "act0-bridge-truncated", b"A0BY", (change(0x06, 3, 2, [(0x09, b"\x07")]),)
        ),
        Act0File(
            "act0-canals",
            b"A0CA",
            (
                change(0x05, 2, 2, [(0x08, bytes((1, 2))), (0x09, bytes((3, 4)))]),
                # Features 2 and 3 bound, which no other fixture binds, so FinaliseCanals
                # publishes their properties.
                action2(0x05, 0, []),
                bytes((3, 0x05, 2, 2, 3, 0)) + word(0),
            ),
        ),
        Act0File("act0-canal-last", b"A0CL", (change(0x05, 8, 2, [(0x08, b"\0\0")]),)),
        Act0File(
            "act0-canal-truncated", b"A0CT", (change(0x05, 2, 2, [(0x09, b"\x05")]),)
        ),
        Act0File(
            "act0-cargo",
            b"A0CR",
            (
                # The callback and persistent texts the cargo strings reference.
                bytes((4, 0x0B, 0xFF, 1)) + word(0xD000) + b"callback\0",
                bytes((4, 0x0B, 0xFF, 1)) + word(0xD800) + b"persistent\0",
                change(
                    0x0B,
                    cargo - 2,
                    3,
                    [
                        (0x08, bytes((0xFF, 30, 31))),
                        (0x09, word(0x0001) + word(0x002E) + word(0xD000)),
                        (0x0A, word(0x0002) + word(0x004D) + word(0xD400)),
                        (0x0B, word(0x0003) + word(0x0050) + word(0xD800)),
                        (0x0C, word(0x0004) + word(0x008E) + word(0x0000)),
                        (0x0D, word(0x0005) + word(0x00AD) + word(0x483B)),
                        (0x0E, word(1) + word(2) + word(0xFFF)),
                        (0x0F, bytes((16, 32, 48))),
                        (0x10, bytes((1, 2, 3))),
                        (0x11, bytes((4, 5, 6))),
                        (0x12, dword(100) + dword(0xFFFFFFFF) + dword(5000)),
                        (0x13, bytes((7, 8, 9))),
                        (0x14, bytes((10, 11, 12))),
                        (0x15, bytes((0, 1, 2))),
                        (0x16, word(1) + word(0x8001) + word(0x4000)),
                        (0x17, b"TSTATSTBTSTC"),
                        (0x18, bytes((0x05, 0xFF, 0x07))),
                        (0x19, word(1) * 3),
                        (0x1A, bytes((1, 2, 0xFF))),
                        (0x1D, word(0) + word(5) + word(1)),
                        (0x1E, bytes((0x02, 0xFF, 0x09))),
                        (0x1F, word(0) + word(3) + word(1)),
                    ],
                ),
                # Units and amount strings mapped twice on cargo 62, which bit 30 makes
                # valid so its strings are kept: the later one stays.
                change(
                    0x0B, cargo - 1, 1, [(0x1B, word(0x0051)), (0x1C, word(0x00D1))]
                ),
            ),
        ),
        # A label with a cargo translation table installs no fallback list.
        Act0File(
            "act0-cargo-table",
            b"A0CB",
            (
                change(0x08, 0, 1, [(0x09, b"PASS")]),
                change(0x0B, 60, 1, [(0x17, b"TSTD")]),
            ),
        ),
        Act0File("act0-cargo-last", b"A0CX", (change(0x0B, 64, 1, [(0x08, b"\xff")]),)),
        Act0File(
            "act0-cargo-truncated", b"A0CZ", (change(0x0B, 58, 2, [(0x0F, b"\x09")]),)
        ),
        # The target of A0GL's override, which takes a copy of its translation table.
        Act0File("act0-override-target", b"A0OT", ()),
        Act0File(
            "act0-global",
            b"A0GL",
            (
                change(0x08, 0, 1, [(0x11, b"A0GLA0OT")]),
                change(0x08, 0, 2, [(0x12, b"RAILELRL")]),
                # Price 70 is the last of PR_END; 71 is out of range.
                change(0x08, 70, 2, [(0x08, bytes((30, 30)))]),
                *[
                    change(
                        0x08,
                        currency,
                        1,
                        [
                            (0x0A, word(0x4802)),
                            (0x0B, dword(12345)),
                            (0x0C, word(options)),
                            (0x0D, b"\x01P\0Q"),
                            (0x0E, b" kr\0"),
                            (0x0F, word(2002)),
                        ],
                    )
                    # A TTDPatch currency that converts, one past the table, one past the
                    # currencies.
                    for currency, options in ((2, 0x12C), (20, 0x007), (50, 0x12E))
                ],
                change(0x08, 1, 1, [(0x15, b"\x01")]),
                change(0x08, 2, 1, [(0x15, b"\x14")]),
                change(
                    0x08,
                    2,
                    1,
                    [
                        (0x13, b"\x01\xc3\x9em\0\x02w\0\x03x\0\0"),
                        (0x14, b"\x01nom\0\0"),
                    ],
                ),
                change(
                    0x08,
                    0x7E,
                    1,
                    [(0x13, b"\x01m\0\0"), (0x14, b"\x01nom\0\0"), (0x15, b"\x01")],
                ),
            ),
        ),
        Act0File(
            "act0-global-table-start",
            b"A0GS",
            (
                # A label installs the fallback list, which the rejected table keeps while
                # clearing its flag. Cargo 60's label is A0CB's.
                change(0x0B, 60, 1, [(0x17, b"TSTD")]),
                change(0x08, 1, 1, [(0x09, b"ABCD")]),
            ),
        ),
        Act0File(
            "act0-global-truncated", b"A0GT", (change(0x08, 70, 2, [(0x08, b"\x0a")]),)
        ),
        Act0File(
            "act0-objects",
            b"A0OJ",
            (
                change(0x08, 0, 1, [(0x18, b"t/a\0")]),
                # Properties before the class are ignored, each by its width.
                change(
                    0x0F, 0, 1, [(0x0B, b"\x01"), (0x09, word(1)), (0x0E, dword(1))]
                ),
                change(
                    0x0F,
                    0,
                    2,
                    [
                        (0x08, b"OTSTOTST"),
                        (0x09, word(0x0008) + word(0x0009)),
                        (0x0A, word(0x000A) + word(0x000B)),
                        (0x0B, bytes((1, 2))),
                        (0x0C, bytes((0x22, 0x30))),
                        (0x0D, bytes((5, 6))),
                        (0x0E, dword(700000) + dword(710000)),
                        (0x0F, dword(800000) + dword(810000)),
                        (0x10, word(0x100) + word(0x40)),
                        (0x11, bytes((3, 1, 4, 0))),
                        (0x12, bytes((2, 3))),
                        (0x13, word(5) + word(6)),
                        (0x15, word(0x1FF) + word(1)),
                        (0x16, bytes((9, 10))),
                        (0x17, bytes((2, 3))),
                        (0x18, bytes((11, 12))),
                        (0x19, word(3) + word(0) * 2 + word(5) + word(0)),
                    ],
                ),
                # Object 1's list of one badge, then a list of none, which clears it.
                change(0x0F, 1, 1, [(0x19, word(1) + word(0))]),
                change(0x0F, 1, 1, [(0x19, word(0))]),
                # The removal cost overwrites object 0's; object 1 keeps 0x0D's.
                change(0x0F, 0, 1, [(0x14, b"\x07")]),
                action2(0x0F, 0, []),
                bytes((3, 0x0F, 2, 0, 1, 0)) + word(0),
            ),
        ),
        # An unknown property before the class is ignored as unknown, which outranks the
        # ignored property before it.
        Act0File(
            "act0-object-unknown",
            b"A0OU",
            (change(0x0F, 0, 1, [(0x0B, b"\x01"), (0x1A, b"\0")]),),
        ),
        # Objects 63999 and 64000 pass the 64000 a file may define.
        Act0File(
            "act0-object-last",
            b"A0OL",
            (change(0x0F, 63999, 2, [(0x08, b"ABCDEFGH")]),),
        ),
        Act0File("act0-sound-none", b"A0SN", (change(0x0C, 73, 1, [(0x08, b"\x01")]),)),
        Act0File(
            "act0-sound-last",
            b"A0SL",
            (*one_sound, change(0x0C, 73, 3, [(0x08, b"\x01\x02\x03")])),
        ),
        # The first sound's volume survives the second's truncated read.
        Act0File(
            "act0-sound-truncated",
            b"A0ST",
            (*two_sounds, change(0x0C, 73, 2, [(0x08, b"\x20")])),
        ),
    ]


def act0_fixtures(folder: Path, version: int) -> None:
    for fixture in act0_files(version):
        actions = [info(fixture.grfid), *fixture.actions]
        (folder / f"{fixture.name}.grf").write_bytes(grf(actions, version))


# Prices of table/pricebase.h: three train prices (GSF_TRAINS), and the version 7 fallback
# chains PR_BUILD_OBJECT <- PR_CLEAR_ROUGH and PR_INFRASTRUCTURE_WATER <- PR_BUILD_CANAL <-
# PR_CLEAR_WATER.
PR_BUILD_VEHICLE_TRAIN = 15
PR_BUILD_VEHICLE_WAGON = 16
PR_RUNNING_TRAIN_STEAM = 42
PR_CLEAR_ROUGH = 23
PR_CLEAR_WATER = 34


def prices(*values: tuple[int, int]) -> list[Sprite]:
    """Global variable property 0x08 for each (price, multiplier): one Action 0 each, its
    byte the multiplier plus 8."""
    return [
        change(0x08, price, 1, [(0x08, bytes((multiplier + 8,)))])
        for price, multiplier in values
    ]


TRAINS = change(0x00, 0, 1, [])


@dataclass(frozen=True)
class PriceFile:
    """A FinalisePriceBaseMultipliers fixture: its name, GRFID, GRF version, whether it uses
    trains or road vehicles, the GRFID it overrides and its (price, multiplier) settings."""

    name: str
    grfid: bytes
    version: int = 8
    trains: bool = True
    road: bool = False
    target: bytes | None = None
    settings: tuple[tuple[int, int], ...] = ()
    objects: bool = False


TRAIN, WAGON, STEAM = (
    PR_BUILD_VEHICLE_TRAIN,
    PR_BUILD_VEHICLE_WAGON,
    PR_RUNNING_TRAIN_STEAM,
)
# In loading order. Each case gives a different result from its neighbour (Decision 11 of
# #1192's PR 3 plan):
PRICE_FILES = (
    # 1: a target, then a later source that overrides it; one price only in the source, one
    # only in the target, one in both. The target uses road vehicles, not trains: both files
    # gain the union of their vehicle features.
    PriceFile(
        "price-1-target",
        b"PT11",
        trains=False,
        road=True,
        settings=((WAGON, 2), (STEAM, 4)),
    ),
    PriceFile(
        "price-1-source", b"PS11", target=b"PT11", settings=((TRAIN, 3), (STEAM, 1))
    ),
    # 2: a source, then a later target, with the same three prices.
    PriceFile(
        "price-2-source", b"PS22", target=b"PT22", settings=((TRAIN, 3), (STEAM, 1))
    ),
    PriceFile("price-2-target", b"PT22", settings=((WAGON, 2), (STEAM, 4))),
    # 3: a source whose target is not loaded, and a file that overrides itself.
    PriceFile("price-3-orphan", b"PS33", target=b"NONE", settings=((TRAIN, 3),)),
    PriceFile("price-3-self", b"PF33", target=b"PF33", settings=((TRAIN, 2),)),
    # 4: walk order upward: B overrides A, C overrides B, the price set only in C; then two
    # later files that override one earlier target with different values.
    PriceFile("price-4-a", b"P4A4"),
    PriceFile("price-4-b", b"P4B4", target=b"P4A4"),
    PriceFile("price-4-c", b"P4C4", target=b"P4B4", settings=((TRAIN, 5),)),
    PriceFile("price-4-d", b"P4D4"),
    PriceFile("price-4-e", b"P4E4", target=b"P4D4", settings=((WAGON, 1),)),
    PriceFile("price-4-f", b"P4F4", target=b"P4D4", settings=((WAGON, 6),)),
    # 5: walk order downward: A overrides B, B overrides C, the price set only in A; then two
    # earlier files that override one later target with different values.
    PriceFile("price-5-a", b"P5A5", target=b"P5B5", settings=((TRAIN, 5),)),
    PriceFile("price-5-b", b"P5B5", target=b"P5C5"),
    PriceFile("price-5-c", b"P5C5"),
    PriceFile("price-5-g", b"P5G5", target=b"P5J5", settings=((WAGON, 1),)),
    PriceFile("price-5-h", b"P5H5", target=b"P5J5", settings=((WAGON, 6),)),
    PriceFile("price-5-j", b"P5J5"),
    # 6: a version 7 file that defines an object and sets PR_CLEAR_WATER and PR_CLEAR_ROUGH,
    # then a version 8 file that sets both to other values and passes neither on.
    PriceFile(
        "price-6-v7",
        b"P6V7",
        version=7,
        trains=False,
        objects=True,
        settings=((PR_CLEAR_WATER, 2), (PR_CLEAR_ROUGH, 1)),
    ),
    PriceFile(
        "price-6-v8",
        b"P6V8",
        trains=False,
        objects=True,
        settings=((PR_CLEAR_WATER, 3), (PR_CLEAR_ROUGH, 0)),
    ),
    # 7: a file with no vehicle that sets a train price, which then applies globally.
    PriceFile("price-7-global", b"P7G7", trains=False, settings=((STEAM, 2),)),
    # A file that sets nothing: the constructor's defaults.
    PriceFile("price-none", b"PZN0", trains=False),
)


def price_fixtures(folder: Path, version: int) -> None:
    for fixture in PRICE_FILES:
        actions: list[Sprite] = [
            bytes((8, fixture.version)) + fixture.grfid + b"Price fixture\x00\x00"
        ]
        if fixture.target is not None:
            actions.append(change(0x08, 0, 1, [(0x11, fixture.grfid + fixture.target)]))
        if fixture.trains:
            actions.append(TRAINS)
        if fixture.road:
            actions.append(change(0x01, 0, 1, []))
        if fixture.objects:
            actions.append(change(0x0F, 0, 1, []))
        actions += prices(*fixture.settings)
        (folder / f"{fixture.name}.grf").write_bytes(grf(actions, version))


def reals(count: int, first: int = 1) -> list[Sprite]:
    return [Real(first + n) for n in range(count)]


# The introduction date at which the badge sprite fixture's variational Action 2 selects
# its second set.
BADGE_DATE = 700000

# Each fixture GRF of the sprite, error and sound actions, by its config's GRFID.
SPRITE_FILES = (
    "SP52",
    "ER52",
    "EF52",
    "EV52",
    "EL52",
    "SA52",
    "SB52",
    "XG52",
    "XE52",
    "XA52",
)


def sprite_fixtures(folder: Path, version: int) -> None:
    """Actions 1, 5, 0A, 0B, 0C, 11 and 12 over real sprites in both containers.

    Version 1 loads the fallback set: Action 0A over the original shore sprites without an
    Action 5 shore block, and a tramway block that covers only the with-track depot.
    Version 2 loads the precedence set: the same Action 0A after a full Action 5 shore block,
    and a tramway block that also covers the no-track depot.
    """
    folder.mkdir(parents=True, exist_ok=True)
    precedence = version == 2
    sprites: list[Sprite] = [
        info(b"SP52"),
        # Action 1, basic: two canal sets of two views.
        bytes((1, 5, 2, 2)),
        *reals(4, 10),
        # A feature past GSF_END skips its sets' sprites.
        bytes((1, 0x40, 1, 3)),
        *reals(3, 20),
        # Action 1, extended: set 3, one set of two views.
        bytes((1, 5, 0, 3, 1, 2)),
        *reals(2, 30),
        # Action 2 over sets 1 and 3, bound by Action 3 to canal features 5 and 6.
        bytes((2, 5, 0x41, 1, 0)) + word(1),
        bytes((2, 5, 0x43, 1, 0)) + word(3),
        bytes((3, 5, 1, 5, 0)) + word(0x41),
        bytes((3, 5, 1, 6, 0)) + word(0x43),
        # Action 5: a one-way block at offset 2 ending below ONEWAY_SLOPE_N_OFFSET.
        bytes((5, 0x89, 3, 2)),
        *reals(3, 40),
        # An invalid type skips its sprites.
        bytes((5, 0x0E, 2)),
        *reals(2, 50),
        # Fewer than 16 shore sprites skip the block.
        bytes((5, 0x0D, 4)),
        *reals(4, 60),
        # A count past max_sprites truncates and skips the rest.
        bytes((5, 0x92, 4, 6)),
        *reals(4, 70),
        # An offset at max_sprites skips the block.
        bytes((5, 0x92, 2, 8)),
        *reals(2, 80),
        # The tramway's with-track depot.
        bytes((5, 0x8B, 1, 49)),
        Real(90),
    ]
    if precedence:
        sprites += [
            # A full shore block; its offset is ignored. The no-track depot follows.
            bytes((5, 0x8D, 16, 3)),
            *reals(16, 100),
            bytes((5, 0x8B, 1, 113)),
            Real(120),
        ]
    sprites += [
        # Action 0A below SPR_OPENTTD_BASE, over the original shore sprites.
        bytes((0x0A, 1, 2)) + word(4062),
        *reals(2, 130),
        # Above it without a reservation: loaded at the current sprite.
        bytes((0x0A, 1, 1)) + word(5000),
        Real(140),
        # Above it inside a GRM reservation that Action 6 patches in.
        bytes((13, 0, 0, 0, 254)) + dword((2 << 16) | (8 << 8) | 255),
        bytes((6, 0, 2, 3, 255)),
        bytes((0x0A, 1, 2)) + word(0),
        *reals(2, 150),
        # Action 0x12: two glyphs of the normal font, and one of an unsupported size.
        bytes((0x12, 2, 0, 2)) + word(0x2600) + bytes((5, 1)) + word(0x2602),
        *reals(3, 160),
        # Action 0x0C with a byte StrMakeValid replaces.
        b"\x0cFixture \xff comment\x00",
    ]
    errors = [
        info(b"ER52"),
        param(0, 0x11),
        param(1, 0x22),
        # A built-in message with data and two parameters; without bit 7, from reserve.
        bytes((0x0B, 0, 0x7F, 0)) + b"D\x800\x00" + bytes((0, 1)),
        # A custom message with bit 7, from init; byte 0x80 maps by the call's byte80.
        bytes((0x0B, 0x81, 0x7F, 0xFF)) + b"Cus\x80tom\x00x\x80\x00",
        # An invalid message ID.
        bytes((0x0B, 0x82, 0x7F, 9)) + b"z\x00",
        # An invalid severity becomes 2; no message data follows.
        bytes((0x0B, 0x87, 0x7F, 1, 0)),
        # A language CheckGrfLangID rejects.
        bytes((0x0B, 0x81, 0x7E, 1)) + b"L\x00",
        # A built-in message without data, and one parameter number.
        bytes((0x0B, 0x82, 0x7F, 3, 0)) + bytes((1,)),
        bytes((0x0B, 1, 0x7F, 6)) + b"\x00" + bytes((1,)),
        # Severity 2 without bit 7, from reserve.
        bytes((0x0B, 2, 0x7F, 4)) + b"S\x00",
        # A custom message and no data.
        bytes((0x0B, 0x80, 0x7F, 0xFF)) + b"Only\x00",
    ]
    fatal = [
        info(b"EF52"),
        param(0, 7),
        # Severity 3 disables the file before its message ID is checked.
        bytes((0x0B, 0x83, 0x7F, 0x10)) + b"F\x00",
        param(0, 9),
    ]
    fatal_valid = [
        info(b"EV52"),
        # Severity 3 with a valid message: the error survives the disable.
        bytes((0x0B, 0x83, 0x7F, 2)) + b"V\x00",
    ]
    fatal_late = [
        info(b"EL52"),
        # Severity 3 without bit 7: the init stage defers it, the reserve stage disables.
        bytes((0x0B, 3, 0x7F, 2)) + b"L\x00",
    ]
    # Action 0 sets SA52's local sound 1 (ID 73 + 1) apart from the import's defaults.
    sound_properties = [
        bytes((0, 0x0C, 2, 1, 74, 0x08, 50, 0x09, 7)),
        # SoundEffectChangeInfo: a volume above the maximum is clamped; a range of two IDs
        # writes the first entry twice; an original sound is overwritten by the entry, and
        # one past the originals is only logged.
        change(0x0C, 75, 1, [(0x08, bytes((200,)))]),
        change(0x0C, 75, 2, [(0x09, bytes((5, 6)))]),
        change(0x0C, 75, 1, [(0x0A, bytes((5,)))]),
        change(0x0C, 75, 1, [(0x0A, bytes((80,)))]),
    ]
    sounds_a: list[Sprite] = [info(b"SA52")]
    if version == 1:
        sounds_a += [
            bytes((0x11,)) + word(4),
            b"\xffRIFF0",
            b"\xffRIFF1",
            # An unexpected real sprite and an unknown inner action are skipped.
            Inline(1),
            b"\x42xyz",
            *sound_properties,
        ]
    else:
        sounds_a += [
            bytes((0x11,)) + word(8),
            *reals(2, 170),
            Inline(1),
            b"\x42xyz",
            # A reference of the wrong length, then one the sprite section lacks.
            Raw(dword(5) + b"\xfd" + dword(999) + b"\x00"),
            Raw(dword(4) + b"\xfd" + dword(999)),
            Real(175),
            # An inline sound, which version 2 rejects.
            b"\xffRIFF2",
            *sound_properties,
            # A second Action 0x11 with more entries: the ninth is out of range.
            bytes((0x11,)) + word(9),
            *[b"\x42z"] * 8,
            Real(180),
        ]
    sounds_b = [
        info(b"SB52"),
        bytes((0x11,)) + word(3),
        # An import from SA52, one from a file without sounds and an invalid sound ID.
        b"\xfe\x00" + b"SA52" + word(1),
        b"\xfe\x00" + b"R471" + word(0),
        b"\xfe\x01" + b"SA52" + word(9),
    ]
    # Reads past the end: of each skip body in the file scan, and of GraphicsNew's offset
    # and GRFLoadError's message ID in loading.
    bounds = {
        "bounds-act1": bytes((1, 5, 0)),
        "bounds-act5": bytes((5,)),
        "bounds-acta": bytes((0x0A, 2, 1)) + word(5000) + bytes((1,)),
        "bounds-act11": bytes((0x11, 1)),
        "bounds-act12": bytes((0x12, 1, 0, 2)),
    }
    for name, action in bounds.items():
        (folder / f"{name}.grf").write_bytes(grf([info(b"XS52"), action], version))
    # GetBadgeSprite's inputs: badge 0 bound for GSF_TRAINS to a variational Action 2 on
    # variable 0x40, the introduction date, that selects set 0 before BADGE_DATE and set 1
    # from it, and bound for the default to set 1; badge 1 bound to set 2, which has no
    # sprites; badge 2 with no binding; badge 3, with UseCompanyColour, bound to set 0.
    badge_sprites: list[Sprite] = [
        info(b"BZ52"),
        change(0x15, 0, 4, [(0x08, b"sprite/a\0sprite/b\0sprite/c\0sprite/d\0")]),
        change(0x15, 3, 1, [(0x09, dword(1 << 3))]),
        bytes((1, 21, 2, 1)),
        *reals(2, 200),
        # Extended Action 1: set 2, of no sprites.
        bytes((1, 21, 0, 2, 1, 0)),
        bytes((2, 21, 0x50, 1, 0)) + word(0),
        bytes((2, 21, 0x51, 1, 0)) + word(1),
        bytes((2, 21, 0x52, 1, 0)) + word(2),
        action2(21, 0x53, [(0x50, 0, BADGE_DATE - 1)], 0x51, 0x89, 0x40),
        bytes((3, 21, 1, 0, 1, 0)) + word(0x53) + word(0x51),
        bytes((3, 21, 1, 1, 0)) + word(0x52),
        bytes((3, 21, 1, 3, 0)) + word(0x50),
    ]
    for name, actions in (
        ("sprites-precedence" if precedence else "sprites-fallback", sprites),
        ("badge-sprites", badge_sprites),
        ("errors", errors),
        ("error-fatal", fatal),
        ("error-fatal-valid", fatal_valid),
        ("error-fatal-late", fatal_late),
        ("sounds-a", sounds_a),
        ("sounds-b", sounds_b),
        ("bounds-graphics", [info(b"XG52"), bytes((5, 0x89, 3))]),
        ("bounds-error", [info(b"XE52"), bytes((0x0B, 0x80, 0x7F))]),
        # SkipAct11's word, read in the label scan.
        ("bounds-sound", [info(b"XA52"), bytes((0x11, 1))]),
    ):
        (folder / f"{name}.grf").write_bytes(grf(actions, version))


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(
        build,
        folder,
        env,
        ADAPTER,
        "newgrf_loading",
        replace_objects=("/newgrf/newgrf_act2.cpp.o", "/newgrf_text.cpp.o"),
        native_test_support=True,
    )


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if "newgrf_loading" not in scenario:
        return scenario
    folder = job.out / scenario["name"] / "input"
    normalized, record = core.normalize(Path(scenario["save"]), folder / "source")
    result["loading_input"] = record
    mode = scenario["newgrf_loading"]
    fixtures(folder / "grfs", 1 if mode == "v1" else 2)
    sprite_fixtures(folder / "grfs", 1 if mode == "v1" else 2)
    act0_fixtures(folder / "grfs", 1 if mode == "v1" else 2)
    price_fixtures(folder / "grfs", 1 if mode == "v1" else 2)
    info_fixtures(folder / "grfs")
    if mode in ("bindings", "reload"):
        text_fixtures(folder / "grfs")
        binding_fixtures(folder / "grfs")
    if mode == "reload":
        compat_fixtures(folder / "grfs", folder / "grfs-inspected")
    scenario = {**scenario, "loading_fixture_dir": str(folder / "grfs")}
    executables = job.prepared_console("newgrf_loading", adapter, folder)
    command = f'loading_scenario run "{folder / "grfs"}"'
    if mode != "reload":
        return {
            **scenario,
            "save": str(normalized),
            "executables": executables,
            "console": ['debug_level "grf=8"', command, "unpause"],
        }
    saves = {role: folder / role / "loaded.sav" for role in executables}
    captures = job.capture_pair(
        lambda role: cast(
            core.Scenario,
            dict(
                scenario,
                save=str(normalized),
                console=[
                    'debug_level "grf=8"',
                    command + f' "{saves[role]}"',
                    "unpause",
                ],
                ticks=1,
            ),
        ),
        executables,
        folder,
    )
    for role, run in captures.items():
        seasonal_observations(
            run["log"], ("first", "reset", "reconstructed", "reload"), 8
        )
        sprite_action_observations(run["log"], ("first", "reload"), 2, True)
        comment_observations(run["log"])
        info_observations(run["log"])
        if (
            run["exit"]
            or not saves[role].is_file()
            or "LOADING complete true" not in run["log"]
        ):
            raise RuntimeError("file-loaded GRF capture failed: " + role)
    differences = core.compare_pair(saves)
    if differences or captures["reference"]["log"] != captures["candidate"]["log"]:
        result["differences"].extend(differences)
        raise RuntimeError("file-loaded GRF captures differ")
    return {
        **scenario,
        "loading_fixture_dir": str(folder / "grfs-inspected"),
        "executables": executables,
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
        "console": ["loading_scenario inspect", "unpause"],
    }


def seasonal_scaled(raw: int, version: int, limit: int) -> int:
    """Independent fixture expectation for the documented Action0 byte encoding."""
    if raw == 255 or (version < 8 and raw >= 128):
        return 255
    return raw * (1 + limit) // (128 if version < 8 else 256)


def seasonal_observations(
    log: list[str], phases: tuple[str, ...], version: int
) -> list[str]:
    """Validate complete calendar matrices and every transient field before comparison."""
    observations = [line for line in log if line.startswith("LOADING snow ")]
    keys = [
        (phase, year, month, day)
        for phase in phases
        for year in (1999, 2000, 2001, 2100)
        for month in range(12)
        for day in range(1, calendar.monthrange(year, month + 1)[1] + 1)
    ]
    if len(observations) != len(keys):
        raise RuntimeError("seasonal snow matrix missing, truncated or duplicated")
    previous_rng: dict[str, tuple[int, ...]] = {}
    for line, (phase, year, month, day) in zip(observations, keys, strict=True):
        fields = line.split()
        if len(fields) != 17 or fields[2:6] != [phase, str(year), str(month), str(day)]:
            raise RuntimeError("seasonal snow observation key or payload malformed")
        if fields[6] != str(phase != "reset").lower():
            raise RuntimeError("seasonal snow install/reset state differs")
        value, highest, lowest, grf_version, limit, static, *rng = map(int, fields[7:])
        if grf_version != (0 if phase == "reset" else version):
            raise RuntimeError("seasonal snow fixture version missing")

        table = [
            seasonal_scaled((m * 37 + d * 11) % 256, version, limit)
            for m in range(12)
            for d in range(32)
        ]
        expected = (
            (static, static, static)
            if phase == "reset"
            else (
                seasonal_scaled((month * 37 + day * 11) % 256, version, limit),
                max(table),
                min(table),
            )
        )
        if (value, highest, lowest) != expected or not all(
            0 <= v <= 0xFFFFFFFF for v in rng
        ):
            raise RuntimeError("seasonal snow value/extrema/RNG payload differs")
        seed = tuple(rng)
        if previous_rng.setdefault(phase, seed) != seed:
            raise RuntimeError("seasonal snow observations consumed random draws")
    return observations


def townname_observations(log: list[str], phases: tuple[str, ...]) -> list[str]:
    """Require one native display line per style before comparing roles."""
    names = [line for line in log if line.startswith("LOADING townname ")]
    for phase in phases:
        prefix = f"LOADING townname {phase} "
        sizes = [line for line in names if line.startswith(prefix + "styles ")]
        if len(sizes) != 1:
            raise RuntimeError("file-loaded GRF style count missing: " + phase)
        count = int(sizes[0].split()[-1])
        styles = {
            line.split()[4] for line in names if line.startswith(prefix + "style ")
        }
        if styles != {str(gen) for gen in range(count + 1)}:
            raise RuntimeError("file-loaded GRF style display missing: " + phase)
    return names


CHANGE_INFO_FILES = ("A0U5", "A0I5", "A0E5", "A0S5", "A0C5", "A0N5", "A0B5")
SAFETY_FILES = ("safety-bridge", "safety-source", "safety-property", "sounds-a")


def change_info_observations(log: list[str], phases: tuple[str, ...]) -> list[str]:
    """Require one Action 0 line per file and phase and one per safety scan."""
    lines = [
        line
        for line in log
        if line.startswith(("LOADING change-info ", "LOADING safety "))
    ]
    for phase in phases:
        found = [
            line.split()[3]
            for line in lines
            if line.startswith(f"LOADING change-info {phase} ")
        ]
        if sorted(found) != sorted(CHANGE_INFO_FILES):
            raise RuntimeError("file-loaded Action 0 observation missing: " + phase)
    scans = [line.split()[2] for line in lines if line.startswith("LOADING safety ")]
    if sorted(scans) != sorted(SAFETY_FILES):
        raise RuntimeError("file-loaded Action 0 safety scan missing")
    return lines


# Lines of each kind Action0Records prints per phase: a config and a file line per fixture
# file, every bridge, cargoes 58 to 63, two currencies, two objects, five badges, the
# overwritten original sound, the last price, whose multiplier A0GL sets, A0CA's two
# published canal features and A0ST's two sounds.
ACT0_KINDS = {
    "config": 26,
    "file": 26,
    "bridge": 13,
    "cargo": 6,
    "currency": 2,
    "object": 2,
    "badge": 5,
    "sound": 1,
    "price": 1,
    "water": 2,
    "sound-entry": 2,
}


def price_observations(log: list[str], phases: tuple[str, ...]) -> list[str]:
    """Require each phase's price lines: each price file's features and multipliers, every
    price, and a file's defaults; the roles' comparison then holds candidate to reference."""
    lines = [line for line in log if line.startswith("LOADING price ")]
    for phase in phases:
        for kind, count in (("file", len(PRICE_FILES)), ("prices", 1), ("defaults", 1)):
            found = [
                line
                for line in lines
                if line.startswith(f"LOADING price {phase} {kind}")
            ]
            if len(found) != count:
                raise RuntimeError(
                    f"file-loaded price observation missing: {phase} {kind}"
                )
    return lines


def act0_observations(log: list[str], phases: tuple[str, ...]) -> list[str]:
    """Require each phase's Action 0 record lines, which the roles' comparison then holds
    candidate to reference."""
    lines = [line for line in log if line.startswith("LOADING act0 ")]
    for phase in phases:
        for kind, count in ACT0_KINDS.items():
            found = [
                line
                for line in lines
                if line.startswith(f"LOADING act0 {phase} {kind} ")
            ]
            if len(found) != count:
                raise RuntimeError(
                    f"file-loaded Action 0 observation missing: {phase} {kind}"
                )
    # The run that loads the files also resets them once, to every bridge's defaults.
    resets = [line for line in lines if line.startswith("LOADING act0 reset bridge ")]
    if len(resets) != (ACT0_KINDS["bridge"] if "first" in phases else 0):
        raise RuntimeError("file-loaded Action 0 observation missing: reset bridge")
    return lines


@dataclass(frozen=True)
class BadgeRow:
    """A badge-table row: one badge after FinaliseBadges."""

    label: str
    index: int
    class_index: int
    flags: int
    features: int
    has_name: bool
    grfid: str
    local_id: int

    @classmethod
    def parse(cls, row: list[str]) -> "BadgeRow":
        return cls(
            row[0],
            int(row[1]),
            int(row[2]),
            int(row[3]),
            int(row[4]),
            row[5] == "true",
            row[6],
            int(row[7]),
        )


@dataclass(frozen=True)
class BadgeSpriteRow:
    """A badge-sprite row: GetBadgeSprite of a badge for a feature and a date (-1: none)."""

    label: str
    feature: int
    date: int
    sprite: int
    pal: int

    @classmethod
    def parse(cls, row: list[str]) -> "BadgeSpriteRow":
        return cls(row[0], int(row[1]), int(row[2]), int(row[3]), int(row[4]))


@dataclass(frozen=True)
class BadgeSpecRow:
    """A badge-spec row: the badges of one spec of a bindings file."""

    grfid: str
    kind: str
    local_id: str
    badges: tuple[int, ...]

    @classmethod
    def parse(cls, row: list[str]) -> "BadgeSpecRow":
        # The badges print as "[ 1 2 ]".
        return cls(
            row[0],
            row[1],
            row[2],
            tuple(int(badge) for badge in row[3:] if badge not in "[]"),
        )


@dataclass(frozen=True)
class FileBadgeRow:
    """The badge-file row: BD52's file badge and its features."""

    index: int
    features: int

    @classmethod
    def parse(cls, row: list[str]) -> "FileBadgeRow":
        return cls(int(row[0]), int(row[1]))


def badge_rows_differ(rows: dict[str, BadgeRow], classes: list[int]) -> str:
    """The original's class rules over act0-badges' labels: a member's class badge comes
    first and shares its class index, a label with two separators belongs to the class
    before the first, the class badges are listed in class order, and a class badge whose
    member has a name gains HasText (bit 5). Returns the first rule broken, or ''."""
    for label in ("u", "u/x", "t", "t/f", "v", "v/1", "w", "w/y/z"):
        if label not in rows:
            return "missing badge " + label
    if "w/y" in rows:
        return "a class of two separators"
    for member, cls in (("u/x", "u"), ("t/f", "t"), ("v/1", "v"), ("w/y/z", "w")):
        if (
            rows[member].class_index != rows[cls].class_index
            or rows[cls].index >= rows[member].index
        ):
            return "class of " + member
    for label, row in rows.items():
        if "/" not in label and (
            row.class_index >= len(classes) or classes[row.class_index] != row.index
        ):
            return "class list at " + label
    if not rows["u/x"].has_name or rows["u"].has_name or not rows["u"].flags & 32:
        return "class text of u"
    return ""


def badge_sprite_rows_differ(rows: list[BadgeSpriteRow]) -> str:
    """GetBadgeSprite: badge sprite/a's GSF_TRAINS group selects one set before BADGE_DATE
    and another from it, every other feature takes its default set, the set of no sprites
    and the badge with no binding give sprite 0, and only sprite/d's UseCompanyColour takes
    the remap 0x1234 (4660); the others PAL_NONE. Returns the first rule broken, or ''."""
    found = {(row.label, row.feature, row.date): (row.sprite, row.pal) for row in rows}
    if len(found) != 36 or len(rows) != 36:
        return "rows"
    early = found[("sprite/a", 0, BADGE_DATE - 1)][0]
    late = found[("sprite/a", 0, BADGE_DATE)][0]
    if 0 in (early, late) or early == late:
        return "the two sets"
    for (label, feature, date), value in found.items():
        if label == "sprite/a" and feature == 0 and date != -1:
            want = (early if date < BADGE_DATE else late, 0)
        elif label == "sprite/a" and feature != 0:
            want = (late, 0)
        elif label in ("sprite/b", "sprite/c"):
            want = (0, 0)
        elif label == "sprite/d":
            want = (early, 4660)
        else:
            continue
        if value != want:
            return f"{label} {feature} {date}"
    return ""


# The feature of each spec kind the console prints the badges of.
SPEC_FEATURES = {
    "engine": 0,
    "station": 4,
    "object": 15,
    "airport": 13,
    "airtile": 17,
    "roadstop": 20,
}
# The features of BD52's file badge: each spec kind above, and the houses, industry tiles
# and industries, whose specs the console reads only through this mask.
FILE_BADGE_FEATURES = (*SPEC_FEATURES.values(), 7, 9, 10)
# The spec rows the console must print: GRF ID, kind and local ID.
SPEC_ROWS = {("BD52", kind, "0") for kind in SPEC_FEATURES} | {
    ("BN52", "station", "0"),
    ("BN52", "object", "0"),
}


def badge_spec_rows_differ(
    table: dict[str, BadgeRow], specs: list[BadgeSpecRow], files: list[FileBadgeRow]
) -> str:
    """FinaliseBadges over the bindings files: each spec of BD52, its train engine included,
    lists its property badge and then the file badge, the file badge has the feature of each
    such spec, and BN52's specs, in a file with no file badge, list their property badge
    alone. Returns the first rule broken, or ''."""
    file_label = "newgrf/" + b"BD52".hex()
    if (
        len(files) != 1
        or "prop/a" not in table
        or "prop/b" not in table
        or file_label not in table
        or table[file_label].index != files[0].index
    ):
        return "file badge"
    if sorted((row.grfid, row.kind, row.local_id) for row in specs) != sorted(
        SPEC_ROWS
    ):
        return "spec rows"
    if any(not files[0].features & 1 << feature for feature in FILE_BADGE_FEATURES):
        return "file badge features"
    file_badge = files[0]
    for row in specs:
        want = (
            (table["prop/a"].index, file_badge.index)
            if row.grfid == "BD52"
            else (table["prop/b"].index,)
        )
        if row.badges != want or (
            row.grfid == "BD52"
            and not file_badge.features & 1 << SPEC_FEATURES[row.kind]
        ):
            return f"badges of {row.grfid} {row.kind}"
    return ""


def badge_observations(
    log: list[str], phases: tuple[str, ...], bindings: bool
) -> list[str]:
    """Require each phase's badge table, class list and badge sprites, and with the bindings
    files each spec's badges and the file badge, and check the original's rules over them
    before the roles are compared."""
    lines = [
        line
        for line in log
        if line.startswith(
            (
                "LOADING badge-table ",
                "LOADING badge-classes ",
                "LOADING badge-sprite ",
                "LOADING badge-spec ",
                "LOADING badge-file ",
            )
        )
    ]
    for phase in phases:

        def fields(kind: str, phase: str = phase) -> list[list[str]]:
            prefix = f"LOADING {kind} {phase} "
            return [
                line[len(prefix) :].split()
                for line in lines
                if line.startswith(prefix) or line == prefix.rstrip()
            ]

        table = {row.label: row for row in map(BadgeRow.parse, fields("badge-table"))}
        classes = fields("badge-classes")
        if len(classes) != 1:
            raise RuntimeError("file-loaded GRF badge classes missing: " + phase)
        broken = badge_rows_differ(
            table, [int(index) for index in classes[0]]
        ) or badge_sprite_rows_differ(
            [BadgeSpriteRow.parse(row) for row in fields("badge-sprite")]
        )
        if bindings and not broken:
            broken = badge_spec_rows_differ(
                table,
                [BadgeSpecRow.parse(row) for row in fields("badge-spec")],
                [FileBadgeRow.parse(row) for row in fields("badge-file")],
            )
        if broken:
            raise RuntimeError(f"file-loaded GRF badges differ: {phase}: {broken}")
    return lines


# U+E03B and U+E05B in UTF-8: Action 0x0B's byte 0x80 as SCC_RAW_STRING_POINTER in a custom
# message, and as SCC_NEWGRF_PRINT_WORD_STRING_ID in its data.
RAW_STRING_POINTER = "EE80BB"
PRINT_WORD_STRING_ID = "EE819B"
BOUNDS_FILES = (
    "bounds-act1",
    "bounds-act5",
    "bounds-acta",
    "bounds-act11",
    "bounds-act12",
)


def sprite_error_checks(configs: dict[str, list[str]], errors: list[list[str]]) -> bool:
    """ER52's six errors in creation order: the init stage's three with bit 7, then the
    reserve stage's three; the fatal files are disabled (GCS_DISABLED, 1), with the error of
    a valid message kept; the bounds files are disabled with one error."""
    # Each row: nfo_line, severity, message, custom_message, data, param_value[0..1], and
    # whether the severity is STR_NEWGRF_ERROR_MSG_FATAL and the message
    # STR_NEWGRF_ERROR_READ_BOUNDS, which the console compares by name.
    rows = [row[2:] for row in errors if row[1] == "ER52"]
    keyed = {row[1]: row[2:] for row in errors if row[1] != "ER52"}
    return (
        configs.keys() == set(SPRITE_FILES)
        and configs["EF52"] == ["1", "false", "0"]
        and configs["EV52"] == ["1", "false", "1"]
        and configs["EL52"] == ["1", "false", "1"]
        and all(configs[x][0::2] == ["1", "1"] for x in ("XG52", "XE52", "XA52"))
        and keyed.keys() == {"EV52", "EL52", "XG52", "XE52", "XA52"}
        and all(keyed[x][7:] == ["true", "true"] for x in ("XG52", "XE52", "XA52"))
        # The valid fatal messages keep their data: "V" and "L".
        and keyed["EV52"][4:] == ["56", "0", "0", "true", "false"]
        and keyed["EL52"][4:] == ["4C", "0", "0", "true", "false"]
        and keyed["EV52"][2] == keyed["EL52"][2] != "0"
        and configs["ER52"][2] == "6"
        and len(rows) == 6
        and RAW_STRING_POINTER in rows[0][3]
        and PRINT_WORD_STRING_ID in rows[0][4]
        and rows[1][5:7] == ["34", "0"]
        and rows[2][3:5] == ["4F6E6C79", "-"]
        and PRINT_WORD_STRING_ID in rows[3][4]
        and rows[3][5:7] == ["17", "34"]
        and rows[4][5:7] == ["34", "0"]
    )


def comment_observations(log: list[str]) -> list[str]:
    """Action 0x0C's messages after StrMakeValid, from the grf=8 log; the roles compare them."""
    comments = [
        line.split("GRFComment: ", 1)[1] for line in log if "GRFComment: " in line
    ]
    if not any(comment.startswith("Fixture ") for comment in comments):
        raise RuntimeError("file-loaded GRF Action 0x0C comment missing")
    # EL52's severity 3 without bit 7: the init stage (3) defers it before the reserve
    # stage disables the file.
    deferred = [
        "GRFLoadError: " + line.split("GRFLoadError: ", 1)[1]
        for line in log
        if "error-fatal-late.grf:" in line and "GRFLoadError: Skipping" in line
    ]
    if not deferred or any(
        line != "GRFLoadError: Skipping non-fatal GRFLoadError in stage 3"
        for line in deferred
    ):
        raise RuntimeError("file-loaded GRF deferred fatal error missing")
    return comments + deferred


SpriteFields = Callable[[str], list[list[str]]]
# table/sprites.h: SPR_SHORE_BASE, SPR_AQUEDUCT_BASE and the tramway base (5986)'s depots and
# one-way block.
SPR_SHORE_BASE = 5936
SPR_AQUEDUCT_BASE = 5393
SPR_TRAMWAY_DEPOT_WITH_TRACK = 5986 + 49
SPR_TRAMWAY_DEPOT_NO_TRACK = 5986 + 113
SPR_ONEWAY_BASE = 5986 + 119


def fixture_sprites(version: int) -> set[int]:
    """The sprite IDs the fixture's Action 5 and 0A blocks load at fixed places: the one-way
    block at offset 2 with its duplicates at +6 and +12, the aqueduct block's first two,
    the original shore sprites, the with-track depot and, in version 2, the shore block and
    the no-track depot."""
    oneway = {SPR_ONEWAY_BASE + 2 + n + slope for n in range(3) for slope in (0, 6, 12)}
    fixed = oneway | {SPR_AQUEDUCT_BASE + 6, SPR_AQUEDUCT_BASE + 7, 4062, 4063}
    fixed |= {SPR_TRAMWAY_DEPOT_WITH_TRACK}
    if version == 2:
        fixed |= set(range(SPR_SHORE_BASE, SPR_SHORE_BASE + 16))
        fixed |= {SPR_TRAMWAY_DEPOT_NO_TRACK}
    return fixed


def sprite_rows_differ(fields: SpriteFields, version: int) -> bool:
    """The sprite rows (ID, origin file, file-local ID): the shore and tram depot rows, then
    every sprite of the fixture file, the duplicated one-way sprites included; and the
    Action 1 sets through their canal binding. Set 3 follows set 1's two sprites, the
    skipping Action 1 at line 7, its three skipped sprites and the extended Action 1:
    seven lines later."""
    sprites = fields("sprite")
    origin = {row[0]: row[2] for row in sprites if row[1].startswith("sprites-")}
    ids = [int(row[0]) for row in sprites]
    sets = fields("sprite-set")
    return (
        (len(sprites), sum(row[1].startswith("sprites-") for row in sprites))
        != ((58, 31) if version == 1 else (73, 61))
        # SPR_SHORE_BASE's eighteen, then the two tram depots' six each, interleaved, then
        # the fixture's sprites in ascending order.
        or ids[:18] != list(range(SPR_SHORE_BASE, SPR_SHORE_BASE + 18))
        or ids[18:30:2]
        != list(range(SPR_TRAMWAY_DEPOT_WITH_TRACK, SPR_TRAMWAY_DEPOT_WITH_TRACK + 6))
        or ids[19:30:2]
        != list(range(SPR_TRAMWAY_DEPOT_NO_TRACK, SPR_TRAMWAY_DEPOT_NO_TRACK + 6))
        or ids[30:] != sorted(set(ids[30:]))
        or not fixture_sprites(version)
        <= {int(row[0]) for row in sprites if row[1].startswith("sprites-")}
        or [row[0] for row in sets] != ["5", "6"]
        or [row[2] for row in sets] != ["2", "2"]
        or int(sets[1][1]) - int(sets[0][1]) != 2
        or int(origin.get(sets[1][1], "0")) - int(origin.get(sets[0][1], "0")) != 7
    )


def sound_rows_differ(fields: SpriteFields, version: int) -> bool:
    """SA52's entries per container version, then SB52's three. Each entry: file, index,
    volume, priority, source file, offset, source, container version."""
    count = 4 if version == 1 else 8
    sounds = fields("sound")
    files = {row[1]: int(row[3]) for row in sounds if row[0] == "file"}
    entries = [row[1:] for row in sounds if row[0] == "entry"]
    return (
        sum(row[0] == "count" for row in sounds) != 1
        or files != {"SA52": count, "SB52": 3}
        or len(entries) != count + 3
        or entries[1][2:5] != ["50", "7", "sounds-a"]
        or entries[count][2:5] != ["128", "0", "sounds-a"]
        or entries[count][5] != entries[1][5]
        or (version == 2 and entries[5][2:5] != ["128", "0", "-"])
        or (
            version == 2
            and [entries[4], entries[7]]
            != [["SA52", n, "0", "0", "-", "0", "0", "0"] for n in ("4", "7")]
        )
        or (version == 2 and entries[6][4] != "sounds-a")
    )


def glyph_rows_differ(fields: SpriteFields) -> bool:
    """The two normal-font glyphs map to sprites; the unsupported size maps none."""
    glyphs = fields("glyph")
    return (
        [row[0] for row in glyphs] != ["2600", "2601", "2602"]
        or "0" in (glyphs[0][1], glyphs[1][1])
        or glyphs[2][1] != "0"
    )


def error_rows_differ(fields: SpriteFields) -> bool:
    errors = fields("error")
    configs = {row[1]: row[2:] for row in errors if row[0] == "config"}
    return not sprite_error_checks(
        configs, [row for row in errors if row[0] == "entry"]
    )


def base_and_bounds_differ(lines: list[str]) -> bool:
    """The base set alone: openttd.grf's ten shore sprites give SHORE_REPLACE_ONLY_NEW (3),
    and its tramway block covers the no-track depot (2). A read past the end in a skip
    body's safety scan disables the static file (1) with one error, which FillGRFDetails
    still reports as filled, and Action 0x11's scan marks its file unsafe without reading."""
    base = [
        line.split()[3:] for line in lines if line.startswith("LOADING features base ")
    ]
    base_ids = [
        int(line.split()[3])
        for line in lines
        if line.startswith("LOADING sprite base ")
    ]
    bounds = {
        line.split()[2]: line.split()[3:8]
        for line in lines
        if line.startswith("LOADING bounds ")
    }
    return (
        base != [["3", "2"]]
        or base_ids != list(range(base_ids[0], base_ids[0] + 18) if base_ids else [1])
        or bounds
        != {
            name: ["true", "1", "false", "1", "true"]
            if name != "bounds-act11"
            else ["false", "0", "true", "0", "false"]
            for name in BOUNDS_FILES
        }
    )


def sprite_action_observations(
    log: list[str], phases: tuple[str, ...], version: int, loaded: bool
) -> list[str]:
    """Require each phase's sprite, set, sound, glyph and error lines, and check what the
    fixtures decide before the roles are compared."""
    lines = [
        line
        for line in log
        if line.startswith(
            (
                "LOADING features ",
                "LOADING sprite ",
                "LOADING sprite-set ",
                "LOADING sound ",
                "LOADING glyph ",
                "LOADING error ",
                "LOADING bounds ",
            )
        )
    ]
    for phase in phases:

        def fields(kind: str, phase: str = phase) -> list[list[str]]:
            prefix = f"LOADING {kind} {phase} "
            return [
                line[len(prefix) :].split() for line in lines if line.startswith(prefix)
            ]

        # Shore: SHORE_REPLACE_ACTION_A (2) or _ACTION_5 (1); tram: depot with track (1)
        # or without (2).
        features = ["2", "1"] if version == 1 else ["1", "2"]
        for name, differs in (
            ("shore or tram replacement", fields("features") != [features]),
            ("sprites and Action 1 sets", sprite_rows_differ(fields, version)),
            ("sounds", sound_rows_differ(fields, version)),
            ("glyphs", glyph_rows_differ(fields)),
            ("errors", error_rows_differ(fields)),
        ):
            if differs:
                raise RuntimeError(f"file-loaded GRF {name} differ: {phase}")
    if loaded and base_and_bounds_differ(lines):
        raise RuntimeError("file-loaded GRF base shore or read bounds differ")
    return lines


def check(scenario: Scenario, run: Run, mode: str, role: str, result: Result) -> None:
    if "newgrf_loading" not in scenario or run["exit"]:
        return
    expected = (
        ("LOADING complete true",)
        if scenario["newgrf_loading"] != "reload"
        else ("LOADING reload true",)
    )
    expected += (
        "LOADING case action2-file-graph true",
        "LOADING case action2-normalized-graph true",
        "LOADING case action2-layout-consumer true",
    )
    if scenario["newgrf_loading"] != "reload":
        expected += tuple(
            f"LOADING case townname-{case} true"
            for case in ("fallback", "partial-read", "found")
        )
    if scenario["newgrf_loading"] != "reload":
        expected += (
            "LOADING case action2-station-command true",
            "LOADING case action2-industry-command true",
            "LOADING case action2-random-trigger true",
            "LOADING case action2-production-v0 true",
            "LOADING case action2-production-v1 true",
            "LOADING case action2-production-v2 true",
        )
    else:
        expected += ("LOADING case action2-industry-reload true",)
    for marker in expected:
        if marker not in run["log"]:
            raise RuntimeError("file-loaded GRF result missing: " + marker)
    phases = (
        ("inspect",) if scenario["newgrf_loading"] == "reload" else ("first", "reload")
    )
    snow_phases = (
        ("inspect",)
        if scenario["newgrf_loading"] == "reload"
        else ("first", "reset", "reconstructed", "reload")
    )
    snow = seasonal_observations(
        run["log"], snow_phases, 7 if scenario["newgrf_loading"] == "v1" else 8
    )
    text = text_observations(
        run["log"], phases, scenario["newgrf_loading"] in ("bindings", "reload")
    )
    bindings = (
        binding_observations(run["log"], phases)
        if scenario["newgrf_loading"] in ("bindings", "reload")
        else []
    )
    change_info = (
        change_info_observations(run["log"], phases)
        if scenario["newgrf_loading"] != "reload"
        else []
    )
    act0 = (
        act0_observations(run["log"], phases)
        + price_observations(run["log"], phases)
        + badge_observations(
            run["log"], phases, scenario["newgrf_loading"] in ("bindings", "reload")
        )
    )
    sprite_actions = sprite_action_observations(
        run["log"],
        phases,
        1 if scenario["newgrf_loading"] == "v1" else 2,
        scenario["newgrf_loading"] != "reload",
    )
    if scenario["newgrf_loading"] != "reload":
        sprite_actions += comment_observations(run["log"])
    configs = config_observations(
        run["log"], phases, scenario["newgrf_loading"] != "reload"
    )
    if scenario["newgrf_loading"] == "reload":
        compat_checks(configs)
    names = (
        townname_observations(run["log"], phases)
        + pool_observations(run["log"], phases)
        + snow
        + text
        + bindings
        + change_info
        + act0
        + sprite_actions
        + configs
    )
    # Generated name bytes and style lookups are not saved; compare them across roles.
    key = (scenario["name"], mode)
    if role == "reference":
        TOWN_NAMES[key] = names
    elif TOWN_NAMES.pop(key, None) != names:
        raise RuntimeError("file-loaded GRF town names or seasonal snow differ")


def install(scenario: Scenario, run_dir: Path) -> None:
    if "loading_fixture_dir" not in scenario:
        return
    source = Path(scenario["loading_fixture_dir"])
    for personal in (
        run_dir / ".openttd",
        run_dir / ".openttd-rust",
        run_dir / "xdg-data/openttd",
        run_dir / "xdg-data/openttd-rust",
    ):
        target = personal / "newgrf/owner471"
        target.mkdir(parents=True, exist_ok=True)
        for path in source.glob("*.grf"):
            (target / path.name).write_bytes(path.read_bytes())


def node_t(ident: bytes, lang: int, text: bytes) -> bytes:
    """An Action 0x14 text node: type, ID, language and the NUL-terminated text."""
    return b"T" + ident + bytes((lang,)) + text + b"\0"


def node_b(ident: bytes, data: bytes, length: int | None = None) -> bytes:
    """An Action 0x14 binary node, whose length word may claim more than the data."""
    return b"B" + ident + word(len(data) if length is None else length) + data


def node_c(ident: bytes, *children: bytes) -> bytes:
    """An Action 0x14 branch node and its zero-terminated children."""
    return b"C" + ident + b"".join(children) + b"\0"


def action14(*nodes: bytes) -> bytes:
    return b"\x14" + b"".join(nodes) + b"\0"


INFO_FILES = (
    "info-a",
    "info-b",
    "info-c",
    "info-para",
    "info-stop",
    "info-cut",
    "info-npar",
    "info-mask",
)


def info_fixtures(folder: Path) -> None:
    """Saves keep no Action 0x14 member: each case's config after the file scan is printed.

    Action 0x14 comes before Action 8, which ends the file scan. A handler's false ends the
    whole sprite, so each such case is a sprite of its own, after the nodes it must not hide.
    """
    files: dict[str, list[bytes]] = {
        "info-a": [
            action14(
                node_c(
                    b"INFO",
                    node_t(b"NAME", 0x7F, b"Alpha"),
                    node_t(b"NAME", 1, b"Alpha EN"),
                    node_t(b"DESC", 0x7F, b"Alpha desc"),
                    node_t(b"DESC", 2, b"Alpha DE"),
                    node_t(b"URL_", 0x7F, b"http://a"),
                    node_t(b"URL_", 1, b"http://a/en"),
                    node_t(b"NAME", 1, b"Alpha EN 2"),
                    # A value below the default first, so the clamp to 0x80 is seen.
                    node_b(b"NPAR", b"\x05"),
                    node_b(b"NPAR", b"\x90"),
                    node_b(b"NPAR", b"\x01\x02"),
                    node_b(b"PALS", b"W"),
                    node_b(b"PALS", b"WD"),
                    node_b(b"BLTR", b"3"),
                    node_b(b"BLTR", b"38"),
                    node_b(b"VRSN", dword(20)),
                    node_b(b"VRSN", b"\x01\x02\x03"),
                    node_b(b"MINV", dword(30)),
                    node_b(b"MINV", b"\x01\x02"),
                )
            ),
            info(b"IA14"),
        ],
        "info-b": [
            action14(
                node_c(
                    b"INFO",
                    node_b(b"MINV", dword(5)),
                    node_b(b"VRSN", dword(9)),
                    node_b(b"MINV", dword(4)),
                    node_b(b"PALS", b"*"),
                    node_b(b"BLTR", b"3"),
                    node_b(b"BLTR", b"8"),
                    node_b(b"PALS", b"X"),
                    node_b(b"BLTR", b"Q"),
                    node_b(b"NPAR", b"\x02"),
                    # The file's only DFLT, of the wrong length: it still sets
                    # has_param_defaults.
                    node_c(b"PARA", node_c(dword(0), node_b(b"DFLT", b"\x01\x02"))),
                )
            ),
            info(b"IB14"),
        ],
        "info-c": [
            action14(
                node_c(
                    b"INFO",
                    node_b(b"PALS", b"A"),
                    node_b(b"PALS", b"D"),
                    node_b(b"BLTR", b"3"),
                    node_b(b"BLTR", b"\xc8"),
                    node_b(b"PALS", b"\xc8"),
                    node_b(b"VRSN", dword(0)),
                    node_b(b"MINV", dword(7)),
                )
            ),
            info(b"IC14"),
        ],
        "info-para": [
            action14(
                node_c(
                    b"INFO",
                    node_b(b"NPAR", b"\x04"),
                    node_c(
                        b"PARA",
                        node_c(
                            dword(0),
                            node_t(b"NAME", 0x7F, b"P0"),
                            node_t(b"DESC", 0x7F, b"P0 desc"),
                            node_b(b"TYPE", b"\x00"),
                            node_b(b"LIMI", dword(1) + dword(10)),
                            node_b(b"MASK", b"\x00"),
                            node_b(b"DFLT", dword(5)),
                            node_c(
                                b"VALU",
                                node_t(dword(1), 0x7F, b"one"),
                                node_t(dword(3), 0x7F, b"three"),
                                node_t(dword(0), 0x7F, b"zero"),
                                node_t(dword(2), 0x7F, b"two"),
                                node_t(dword(2), 1, b"two en"),
                                node_t(dword(99), 0x7F, b"big"),
                                node_b(dword(5), b"\x01"),
                            ),
                        ),
                        node_c(
                            dword(1),
                            node_b(b"TYPE", b"\x01"),
                            node_b(b"LIMI", dword(0) + dword(1)),
                            node_b(b"MASK", b"\x01\x28\x05"),
                            node_b(b"DFLT", b"\x01\x02"),
                            node_b(b"TYPE", b"\x01\x02"),
                        ),
                        node_c(
                            dword(2),
                            node_b(b"TYPE", b"\x02"),
                            node_b(b"LIMI", dword(9)),
                            node_b(b"LIMI", dword(9) + dword(3)),
                            node_b(b"MASK", b"\x80\x01"),
                            node_b(b"MASK", b"\x02\x03\x04\x05"),
                            node_b(b"DFLT", dword(7)),
                        ),
                        node_c(
                            dword(3),
                            node_b(b"LIMI", dword(0) + dword(2)),
                            node_b(b"MASK", b"\x03\x08"),
                            node_c(
                                b"VALU",
                                node_t(dword(0), 0x7F, b"a"),
                                node_t(dword(1), 0x7F, b"b"),
                                node_t(dword(2), 0x7F, b"c"),
                            ),
                        ),
                        node_c(dword(4), node_t(b"NAME", 0x7F, b"too far")),
                        node_t(dword(1), 0x7F, b"wrong type"),
                    ),
                )
            ),
            info(b"IP14"),
        ],
        "info-stop": [
            action14(
                node_c(
                    b"INFO",
                    node_t(b"NAME", 0x7F, b"Stop"),
                    node_t(b"ZZZZ", 1, b"unknown text"),
                    node_c(
                        b"ZZZZ",
                        node_t(b"ABCD", 1, b"x"),
                        node_b(b"ABCD", b"\x01\x02"),
                        node_c(b"DEEP", node_b(b"EFGH", b"")),
                    ),
                    node_b(b"QQQQ", b"\x01\x02\x03"),
                    node_b(b"NAME", b"\x01"),
                    node_b(b"NPAR", b"\x05"),
                )
            ),
            # An unknown type ends the sprite before the name after it.
            action14(
                node_c(
                    b"INFO",
                    node_t(b"DESC", 0x7F, b"kept"),
                    b"XWXYZ",
                    node_t(b"NAME", 0x7F, b"hidden"),
                )
            ),
            # A data node longer than the bytes left ends the sprite without reading it.
            action14(
                node_c(
                    b"INFO",
                    node_t(b"URL_", 0x7F, b"stop url"),
                    node_b(b"VRSN", dword(1), 100),
                    node_t(b"NAME", 0x7F, b"hidden too"),
                )
            ),
            action14(
                node_c(b"ROOT", node_t(b"NAME", 1, b"x")),
                node_c(b"INFO", node_b(b"VRSN", dword(3))),
            ),
            info(b"IS14"),
        ],
        # A text cut before its terminator: the next read fails, the file is disabled and
        # its Action 8 is never reached.
        "info-cut": [
            action14(node_c(b"INFO", node_b(b"NPAR", b"\x05"))),
            b"\x14CINFOTDESC\x01cut text",
            info(b"IU14"),
        ],
        "info-npar": [
            action14(
                node_c(
                    b"INFO",
                    node_b(b"NPAR", b"\x01\x02\x03"),
                    node_c(b"PARA", node_c(dword(5), node_b(b"DFLT", dword(1)))),
                )
            ),
            info(b"IN14"),
        ],
        "info-mask": [
            action14(
                node_c(
                    b"INFO",
                    node_b(b"NPAR", b"\x02"),
                    node_c(
                        b"PARA",
                        node_c(dword(2), node_b(b"DFLT", dword(9))),
                        node_c(
                            dword(1),
                            node_b(b"MASK", b"\x01\x05\x02"),
                            node_b(b"DFLT", dword(3)),
                        ),
                    ),
                )
            ),
            info(b"IM14"),
        ],
    }
    assert tuple(files) == INFO_FILES
    for name, actions in files.items():
        (folder / f"{name}.grf").write_bytes(grf(actions, 2))
    # The scan's duplicate test: two byte-identical files under two names, and a third
    # with the same GRF ID and another body.
    copy = grf([info(b"SC14")], 2)
    (folder / "scan-copy-a.grf").write_bytes(copy)
    (folder / "scan-copy-b.grf").write_bytes(copy)
    (folder / "scan-variant.grf").write_bytes(
        grf([action14(node_c(b"INFO", node_b(b"VRSN", dword(2)))), info(b"SC14")], 2)
    )


COMPAT_FILES = ("compat-same", "compat-new", "compat-minv", "compat-gone")


def compat_file(
    ident: bytes, version: int, min_version: int | None, body: int
) -> bytes:
    """A file whose Action 0x14 sets its version (and minimum), and a body byte that changes
    its checksum between builds."""
    nodes = [node_b(b"VRSN", dword(version))]
    if min_version is not None:
        nodes.append(node_b(b"MINV", dword(min_version)))
    return grf([action14(node_c(b"INFO", *nodes)), info(ident), param(0x40, body)], 2)


def compat_fixtures(saved: Path, inspected: Path) -> None:
    """IsGoodGRFConfigList's outcomes on the production path, which a reload of the save
    reaches: the saving run loads four files, and the inspecting run's scan finds one
    unchanged, a changed build that VRSN and MINV keep compatible, a changed build whose
    MINV is above the saved version, and none of the fourth."""
    builds = {
        "compat-same": (
            compat_file(b"CS14", 1, None, 1),
            compat_file(b"CS14", 1, None, 1),
        ),
        "compat-new": (compat_file(b"CN14", 2, None, 1), compat_file(b"CN14", 3, 2, 2)),
        "compat-minv": (
            compat_file(b"CM14", 2, None, 1),
            compat_file(b"CM14", 5, 3, 2),
        ),
        "compat-gone": (compat_file(b"CG14", 1, None, 1), None),
    }
    assert tuple(builds) == COMPAT_FILES
    inspected.mkdir(parents=True, exist_ok=True)
    for path in saved.glob("*.grf"):
        (inspected / path.name).write_bytes(path.read_bytes())
    for name, (first, second) in builds.items():
        (saved / f"{name}.grf").write_bytes(first)
        if second is not None:
            (inspected / f"{name}.grf").write_bytes(second)


def compat_checks(lines: list[str]) -> None:
    """The four configs of the inspecting run: the exact match, the compatible replacement
    with Compatible and original_md5sum set, and the two rejections with GCS_NOT_FOUND."""
    # The console's columns: phase, index, GRF ID, filename, MD5 sum, original MD5 sum,
    # version, flags, status, parameters.
    fields = {
        parts[4]: parts
        for parts in (line.split(" ") for line in lines)
        if parts[:3] == ["LOADING", "grfconfig", "inspect"] and len(parts) >= 11
    }
    zero = "0" * 32
    expected = {
        # GRF ID: (flags has Compatible, original checksum set, status): the two found
        # files are activated (GCS_ACTIVATED), the two rejected not found (GCS_NOT_FOUND).
        "43533134": (False, False, "4"),
        "434E3134": (True, True, "4"),
        "434D3134": (False, False, "2"),
        "43473134": (False, False, "2"),
    }
    for grfid, (compatible, original, status) in expected.items():
        parts = fields.get(grfid)
        if parts is None:
            raise RuntimeError("file-loaded GRF reload config missing: " + grfid)
        flags = int(parts[9], 16)
        if (
            bool(flags & 0x08) != compatible
            or (parts[7] != zero) != original
            or parts[10] != status
        ):
            raise RuntimeError(
                "file-loaded GRF reload config differs: " + " ".join(parts)
            )


# Each info file's parameter rows: (index, whether the slot is absent).
INFO_PARAMS: dict[str, tuple[tuple[int, bool], ...]] = {
    "info-b": ((0, False),),
    "info-para": ((0, False), (1, False), (2, False), (3, False)),
    "info-npar": tuple((i, i < 5) for i in range(6)),
    "info-mask": ((0, True), (1, False)),
}


def info_observations(log: list[str]) -> None:
    """Every info file's summary, texts and defaults, and the parameter rows each file
    defines, with the absent slots, so no observed row can disappear from both roles."""
    required = [
        f"LOADING {kind} {name} "
        for name in INFO_FILES
        for kind in ("info", "info-text", "info-defaults")
    ]
    for name, rows in INFO_PARAMS.items():
        required += [
            f"LOADING info-param {name} {index} " + ("absent" if absent else "")
            for index, absent in rows
        ]
    for prefix in required:
        if not any(line.startswith(prefix) for line in log):
            raise RuntimeError("file-loaded GRF info observation missing: " + prefix)
        if not prefix.endswith("absent") and prefix.startswith("LOADING info-param"):
            if any(line.startswith(prefix + "absent") for line in log):
                raise RuntimeError("file-loaded GRF info parameter absent: " + prefix)


def config_observations(
    log: list[str], phases: tuple[str, ...], scan: bool
) -> list[str]:
    """Action 0x14's config members and the config lists, which saves omit."""
    lines = [
        line
        for line in log
        if line.startswith(("LOADING info", "LOADING all-grfs ", "LOADING grfconfig "))
    ]
    required = [f"LOADING grfconfig {phase} " for phase in phases]
    required += [f"LOADING all-grfs {phase} " for phase in phases]
    if scan:
        info_observations(log)
        required += ["LOADING all-grfs start "]
    for prefix in required:
        if not any(line.startswith(prefix) for line in lines):
            raise RuntimeError("file-loaded GRF config observation missing: " + prefix)
    scanned = [line for line in lines if line.startswith("LOADING all-grfs start ")]
    if scan and sum(" 53433134 " in line for line in scanned) != 2:
        # SC14's two bodies: the byte-identical copy is not added a second time.
        raise RuntimeError("file-loaded GRF scan duplicate test missing")
    return lines


def text_fixtures(folder: Path) -> None:
    """Saves and town-name samples cannot distinguish Action 4/13 table bytes or targets."""

    def name_action(
        feature: int,
        language: int,
        local: int,
        texts: tuple[bytes, ...],
        generic: bool = True,
    ) -> bytes:
        encoded = (
            struct.pack("<H", local)
            if generic
            else (
                b"\xff" + struct.pack("<H", local)
                if feature <= 3 or feature == 21
                else bytes((local,))
            )
        )
        return (
            bytes((4, feature, language | (0x80 if generic else 0), len(texts)))
            + encoded
            + b"\0".join(texts)
            + b"\0"
        )

    modern = [info(b"TX52")]
    for feature, prop, value in (
        (4, 8, b"ST52"),
        (7, 8, b"\0"),
        (17, 8, b"\0"),
        (21, 8, b"badge/text52\0"),
    ):
        modern.append(grf_property(feature, 256 if feature == 21 else 0, prop, value))
    for prop, value in (
        (0x13, b"\x07m\0\x08f\0\0"),
        (0x14, b"\x09nom\0\x0agen\0\0"),
        (0x15, b"\x06"),
    ):
        modern.append(grf_property(8, 7, prop, value))
    modern += [grf_property(8, 96, 0x15, b"\x01")]
    for feature in (*range(22), 0x48):
        modern.append(
            name_action(feature, 1, 0xD800 + feature, (f"feature-{feature}".encode(),))
        )
    for feature in range(4):
        modern.append(name_action(feature, 1, 0, (b"vehicle-name",), False))
    modern += [
        name_action(0x48, 7, 0xD000, (b"localized-7",)),
        name_action(21, 7, 256, (b"badge-name",), False),
        name_action(21, 7, 257, (b"undefined-badge",), False),
    ]
    for local in (
        0xC400,
        0xC500,
        0xC700,
        0xC900,
        0xC4FF,
        0xC5FF,
        0xC7FF,
        0xC9FF,
        0xC600,
    ):
        modern.append(name_action(0x48, 1, local, (b"spec-name",)))
    choice = b"\x9a\x13\x80\x9a\x11default\x9a\x10\x07male\x9a\x12"
    case = b"\x9a\x14\x9a\x11base\x9a\x10\x09nom\x9a\x15\x81\x9a\x11many\x9a\x10\x01one\x9a\x12\x9a\x12"
    modern += [
        name_action(
            0x48, 1, 0xD000, (b"Line\r\n\x80\x81\x01\xd8\x9a\x03\x34\x12\x9e",)
        ),
        name_action(
            0x48,
            7,
            0xD001,
            (
                choice,
                case,
                b"\x9a\x0e\x07\x9a\x0f\x09",
                b"\xc3\x9e\xee\x82\x80\xff\xed\xa0\x80",
                # Gender 5, which the language-7 map does not hold: the set-gender code
                # writes nothing, and the gender list falls back to its default.
                b"\x9a\x0e\x05\x9a\x13\x80\x9a\x11default\x9a\x10\x05five\x9a\x12",
            ),
        ),
        name_action(0x48, 96, 0xD005, (choice,)),
        name_action(0x48, 1, 0xFFFF, (b"wrapped", b"end")),
        name_action(0xFE, 1, 0xD000, (b"unsupported",)),
        name_action(0x48, 7, STACK_TEXT, STACK_TEXTS),
        name_action(0x48, 7, STACK_DATES, STACK_DATE_TEXTS),
    ]
    old = [
        b"\x08\x06TX56Legacy\0Text\0",
        name_action(0x48, 28, 0xD000, (b"old-languages",)),
        name_action(0x48, 31, 0xD001, (b"old-english-first",)),
    ]
    translated = [
        info(b"TT52"),
        b"\x13TX52\x07\x02\x06\xd0translated\0second\0",
        b"\x13TX52\x01\x02\x0a\xd0\0after-empty\0",
        b"\x13NONEignored\0",
        b"\x13TX52\x01\x01\x00\xc0range\0",
    ]
    for name, actions in (
        ("translation-before", [info(b"TB52"), b"\x13TX52\x07\x01\x00\xd0before\0"]),
        ("text-modern", modern),
        ("text-old", old),
        ("text-translate", translated),
        (
            "text-translate7",
            [
                b"\x08\x07TP57Legacy translation\0Text\0",
                b"\x13TX52\x01\x02\xd0generic-translation\0",
            ],
        ),
        ("translation-bounds", [info(b"TE52"), b"\x13TX"]),
    ):
        (folder / f"{name}.grf").write_bytes(grf(actions, 2))


# Texts that take parameters from the text stack: one of each code, then the codes that change
# the stack, choice lists that must be skipped, and texts inside a text. The original does not
# take a negative number of days, so the two dates of four bytes come last, from STACK_DATES on.
STACK_TEXT = 0xD010
STACK_DATES = 0xD060
STACK_TEXTS = (
    *(bytes((code,)) for code in (*range(0x7B, 0x80), 0x80, 0x82, 0x83, 0x84, 0x87)),
    *(
        bytes((0x9A, code))
        for code in (0x01, 0x06, 0x07, 0x08, 0x0B, 0x0C, 0x0D, *range(0x18, 0x1F), 0x21)
    ),
    b"\x85\x9a\x07 \x85\x9a\x07",
    b"\x86" + b"\x9a\x07 " * 5,
    b"\x9a\x03\x34\x12" + b"\x9a\x07 " * 3,
    b"\x81\x01\xd8 \x81\x10\xd0 \x7c",
    b"\x7c\x9a\x15\x80\x9a\x11many\x9a\x10\x01one\x9a\x12\x7c",
    b"\x9a\x13\x80\x9a\x11default\x9a\x10\x07male\x9a\x12\x7c",
    b"\x9a\x14\x9a\x11base\x9a\x10\x09nom\x9a\x12\x7c",
    b"\x9a\x0e\x07\x9a\x0f\x09\x7c",
    # More than the stack holds.
    b"\x7b " * 20,
)
STACK_DATE_TEXTS = (b"\x9a\x16", b"\x9a\x17")
STACK_REGISTERS = 3


def require_text_stacks(observations: list[str], phase: str) -> None:
    """Require every text of the text stack once for each set of registers."""
    stacks = [
        line.split()
        for line in observations
        if line.startswith(f"LOADING text {phase} stack ")
    ]
    count = len(STACK_TEXTS) * STACK_REGISTERS + len(STACK_DATE_TEXTS) * 2
    if len({tuple(row[4:6]) for row in stacks}) != count:
        raise RuntimeError("GRF text stack strings missing: " + phase)


def require_text_languages(observations: list[str], phase: str) -> None:
    """Require the state of each language switch and both language schemes."""
    languages = [
        line.split()
        for line in observations
        if line.startswith(f"LOADING text {phase} language ")
    ]
    if len(languages) != 6 or {int(row[4]) for row in languages} != {
        0,
        1,
        2,
        7,
        96,
        127,
    }:
        raise RuntimeError("GRF text language switch missing or duplicated")
    for row in languages:
        language = int(row[4])
        mask = {2: 4, 3: 8, 4: 16}.get(language, 3)
        expected_mask = sum(1 << value for value in range(32) if value & mask)
        if (
            len(row) != 10
            or int(row[5]) != language
            or int(row[6]) != expected_mask
            or row[7:9] != ["true", "true"]
        ):
            raise RuntimeError("GRF text language state or old/new scheme differs")


def text_observations(
    log: list[str], phases: tuple[str, ...], extended: bool
) -> list[str]:
    """Require table keys and switches; saves do not retain bytes or language fallbacks."""
    observations = [line for line in log if line.startswith("LOADING text ")]
    modern = int.from_bytes(b"TX52", "little")
    old = int.from_bytes(b"TX56", "little")
    expected = {(modern, 0xD800 + feature, 1) for feature in (*range(22), 0x48)}
    expected |= {
        (modern, 0xD000, 1),
        (modern, 0xD000, 7),
        (modern, 0xD005, 96),
        (modern, 0xD002, 127),
        (modern, 0xD00B, 1),
    }
    expected |= {(modern, local, 7) for local in range(0xD001, 0xD006)}
    expected |= {(modern, local, 7) for local in (0xD006, 0xD007)}
    expected |= {(old, 0xD000, language) for language in (2, 3, 4)} | {(old, 0xD001, 1)}
    for phase in phases:
        rows = [
            line.split()
            for line in observations
            if line.startswith(f"LOADING text {phase} row ")
        ]
        keys = {(int(row[4], 16), int(row[5], 16), int(row[6], 16)) for row in rows}
        if not rows or len(keys) != len(rows) or (extended and not expected <= keys):
            raise RuntimeError("GRF text table keys missing or duplicated: " + phase)
        for row in rows:
            if len(row) != 10 or not 0x20000 <= int(row[8]) < 0xA0000:
                raise RuntimeError("GRF text return ID or bytes missing")
            if row[9] != "-":
                bytes.fromhex(row[9])
        require_text_languages(observations, phase)
        if extended:
            require_text_stacks(observations, phase)
        if f"LOADING text {phase} byte80 21" not in observations:
            raise RuntimeError("GRF text custom byte-80 translation missing")
    return observations


def grf_property(feature: int, local: int, prop: int, value: bytes) -> bytes:
    """One Action 0 property, retaining extended local IDs."""
    encoded = bytes((local,)) if local < 255 else b"\xff" + struct.pack("<H", local)
    return bytes((0, feature, 1, 1)) + encoded + bytes((prop,)) + value


def sprite_binding(
    feature: int,
    ids: Sequence[int],
    cargos: Sequence[tuple[int, int]],
    default: int,
    override: bool = False,
) -> bytes:
    """Action 3 encoding; generic callbacks intentionally use the ignored cargo byte."""
    encoded = b"".join(
        bytes((local,)) if local < 255 else b"\xff" + struct.pack("<H", local)
        for local in ids
    )
    return (
        bytes((3, feature, len(ids) | (128 if override else 0)))
        + encoded
        + bytes((len(cargos),))
        + b"".join(struct.pack("<BH", cargo, group) for cargo, group in cargos)
        + struct.pack("<H", default)
    )


# The badge list property of each feature the bindings file defines a spec of: trains,
# stations, houses, industry tiles, industries, airports, objects, rail types, airport tiles,
# road types, tram types and road stops.
BADGE_PROPERTIES = (
    (0, 0x33),
    (4, 0x1F),
    (7, 0x24),
    (9, 0x14),
    (10, 0x29),
    (13, 0x12),
    (15, 0x19),
    (16, 0x1E),
    (17, 0x12),
    (18, 0x1E),
    (19, 0x1E),
    (20, 0x16),
)


def binding_fixtures(folder: Path) -> None:
    """Saves erase binding identity/order and partial parse history; earlier GRFs omit these handlers."""
    main = [
        info(b"BD52"),
        action2(0, 210, [(0x8091, 0, 255)], 0x8091),
        action2(0, 211, [(0x8092, 0, 255)], 0x8092),
    ]
    main += [
        sprite_binding(0, [0, 1], [(0, 210), (255, 211), (254, 256)], 210),
        sprite_binding(0, [27], [(0, 211)], 211, True),
        sprite_binding(0, [1], [], 211),
        sprite_binding(0, [27], [(255, 210)], 210, True),
    ]
    for feature, value in (
        (4, b"BS52"),
        (7, b"\0"),
        (9, b"\0"),
        (10, b"\0"),
        (13, b"\0"),
        (15, b"BO52"),
        (16, b"R052"),
        (17, b"\0"),
        (18, b"D052"),
        (19, b"T052"),
        (20, b"BR52"),
        (21, b"badge/bindings52\0"),
    ):
        main.append(grf_property(feature, 0, 8, value))
    for feature in (4, 5, 7, 9, 10, 11, 13, 15, 16, 17, 18, 19, 20, 21):
        main += [
            action2(feature, 210, [(0x8091, 0, 255)], 0x8091),
            action2(feature, 211, [(0x8092, 0, 255)], 0x8092),
        ]
        if feature in (4, 20):
            cargos = [(0, 210), (254, 211), (255, 210), (254, 256)]
        elif feature in (16, 18, 19, 21):
            cargos = [(0, 210), (255, 211)]
        else:
            cargos = [(255, 210), (0, 211)]
        main += [
            sprite_binding(
                feature,
                [0, 255],
                cargos,
                211 if feature in (7, 9, 10, 13, 15, 17, 21) else 210,
            ),
            sprite_binding(
                feature,
                [0],
                [(255 if feature not in (16, 18, 19, 21) else 0, 211)],
                210 if feature in (7, 9, 10, 13, 15, 17, 21) else 211,
            ),
        ]
    # FinaliseBadges: the file's badge table holds a property badge and the file badge,
    # labelled by the file's GRF ID in hex, and every spec gets the property badge, after
    # which FinaliseBadges appends the file badge.
    main.append(
        change(
            0x08, 0, 2, [(0x18, b"prop/a\0newgrf/" + b"BD52".hex().encode() + b"\0")]
        )
    )
    main += [
        grf_property(feature, 0, prop, word(1) + word(0))
        for feature, prop in BADGE_PROPERTIES
    ]
    # Nonzero unsupported features are still marked; an out-of-range feature is not.
    main += [bytes((3, 8, 1)), bytes((3, 254, 1))]
    histories = [
        ("bindings-partial-ids", [info(b"BP52"), bytes((3, 0, 2, 2))]),
        (
            "bindings-after-ids",
            [
                info(b"BO52"),
                action2(0, 210, [(0x8094, 0, 255)], 0x8094),
                sprite_binding(0, [27], [], 210, True),
            ],
        ),
        (
            "bindings-partial-group",
            [
                info(b"BQ52"),
                action2(0, 210, [(0x8095, 0, 255)], 0x8095),
                sprite_binding(0, [3], [(0, 210)], 210)[:-2],
            ],
        ),
        (
            "bindings-after-group",
            [
                info(b"BR52"),
                action2(0, 210, [(0x8096, 0, 255)], 0x8096),
                sprite_binding(0, [27], [], 210, True),
            ],
        ),
    ]
    # A station and an object with a property badge, in a file with no file badge.
    no_file_badge = [
        info(b"BN52"),
        change(0x08, 0, 1, [(0x18, b"prop/b\0")]),
        grf_property(4, 0, 8, b"BN52"),
        grf_property(15, 0, 8, b"BN52"),
        grf_property(4, 0, 0x1F, word(1) + word(0)),
        grf_property(15, 0, 0x19, word(1) + word(0)),
        # Action 3 gives the object its file, without which it is not published.
        action2(15, 210, [(0x8091, 0, 255)], 0x8091),
        sprite_binding(15, [0], [], 210),
    ]
    for name, actions in [
        ("bindings-empty", [info(b"BE52"), bytes((3, 0, 128))]),
        ("bindings-no-file-badge", no_file_badge),
        ("bindings-main", main),
        *histories,
        (
            "bindings-generic-a",
            [
                info(b"BG52"),
                action2(1, 210, [(0x8097, 0, 255)], 0x8097),
                bytes((3, 1, 0, 123, 210, 0)),
            ],
        ),
        (
            "bindings-generic-b",
            [
                info(b"BH52"),
                action2(1, 210, [(0x8098, 0, 255)], 0x8098),
                bytes((3, 1, 0, 99, 210, 0)),
            ],
        ),
    ]:
        (folder / f"{name}.grf").write_bytes(grf(actions, 2))


def pool_observations(log: list[str], phases: tuple[str, ...]) -> list[str]:
    """Require the sprite-group pool's line in each phase; a reload rebuilds the same pool."""
    rows = {}
    for phase in phases:
        lines = [line for line in log if line.startswith(f"LOADING pool {phase} ")]
        if len(lines) != 1 or len(lines[0].split()) != 7:
            raise RuntimeError("sprite-group pool observation missing: " + phase)
        rows[phase] = lines[0].split()[3:]
    if "first" in rows and rows["first"] != rows["reload"]:
        raise RuntimeError(
            "the reloaded sprite-group pool differs from the first load's"
        )
    return [f"LOADING pool {phase} {' '.join(row)}" for phase, row in rows.items()]


def binding_observations(log: list[str], phases: tuple[str, ...]) -> list[str]:
    """Reject missing handlers/order/flags before comparing normalized roots and RNG."""
    observations = [line for line in log if line.startswith("LOADING binding ")]
    expected = {("standard", str(feature)) for feature in (7, 9, 10, 13, 15, 17)}
    expected |= {("station", str(feature)) for feature in (4, 20)}
    expected |= {("engine", str(local)) for local in (0, 1, 2, 3, 27)}
    expected |= {("override", str(index)) for index in range(6)}
    expected |= {("selected", str(local)) for local in range(4)}
    expected |= {("leaf", str(feature)) for feature in (5, 11, 16, 18, 19)}
    expected |= {
        ("flags", grfid)
        for grfid in ("BE52", "BD52", "BG52", "BH52", "BP52", "BO52", "BQ52", "BR52")
    }
    expected |= {("badge", ""), ("generic", ""), ("rng", "")}
    lengths = {
        "standard": 9,
        "station": 10,
        "engine": 10,
        "override": 9,
        "selected": 6,
        "leaf": 7,
        "flags": 7,
        "badge": 6,
        "generic": 6,
        "rng": 8,
    }
    overrides = [
        (0, 146, "0,1,"),
        (64, 146, "0,1,"),
        (65, 145, "1,"),
        (64, 145, "1,"),
        (64, 148, "2,0,"),
        (64, 150, "3,"),
    ]
    features = sum(
        1 << feature
        for feature in (0, 4, 5, 7, 8, 9, 10, 11, 13, 15, 16, 17, 18, 19, 20, 21)
    )
    for phase in phases:
        rows = [
            line.split()
            for line in observations
            if line.startswith(f"LOADING binding {phase} ")
        ]
        keys: set[tuple[str, str]] = set()
        for row in rows:
            kind = row[3]
            if kind not in lengths or len(row) != lengths[kind]:
                raise RuntimeError("malformed binding observation")
            key = (
                kind,
                row[5]
                if kind == "override"
                else ""
                if kind in ("badge", "generic", "rng")
                else row[4],
            )
            if key in keys:
                raise RuntimeError("duplicate binding observation")
            keys.add(key)
            if kind == "override":
                if (
                    row[4] != "27"
                    or (int(row[6]), int(row[7]), row[8]) != overrides[int(row[5])]
                ):
                    raise RuntimeError(
                        "wagon override publication/history order differs"
                    )
            elif kind == "flags":
                status = 1 if row[4] in ("BE52", "BP52", "BQ52") else 4
                flags = (
                    0
                    if row[4] in ("BG52", "BH52")
                    else features
                    if row[4] == "BD52"
                    else 1
                )
                if int(row[5]) != status or int(row[6], 16) != flags:
                    raise RuntimeError(
                        "generic/unsupported/partial feature flags differ"
                    )
            elif kind == "leaf" and int(row[6]) != 146:
                raise RuntimeError("native binding leaf did not replace its group")
            elif kind == "engine":
                groups = {
                    0: (145, 145, 146),
                    1: (145, 146, 146),
                    2: (-1, -1, -1),
                    3: (149, -1, -1),
                    27: (-1, -1, -1),
                }
                if tuple(map(int, row[7:])) != groups[int(row[4])]:
                    raise RuntimeError(
                        "engine cargo/default/purchase partial publication differs"
                    )
            elif kind == "rng" and not all(
                0 <= int(value) <= 0xFFFFFFFF for value in row[4:]
            ):
                raise RuntimeError("binding RNG observation missing")
        if keys != expected:
            raise RuntimeError(
                "binding handlers, override order or flags missing: " + phase
            )
    return observations
