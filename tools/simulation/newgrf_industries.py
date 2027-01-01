"""The industries of `gui-industry-texts` (`gui.py`, #1514).

The windows of industries ask a NewGRF for a text beside each cargo, for one in the funding
window and for one in the industry's own, and read the answer by the version of the file. So
there are two first-party files: `old_file()`, of version 7, and `new_file()`, of version 8.
Between them their types give every answer that the original tells apart, and one that it reports.
`SITE` is the only tile of each, so that they fit anywhere.
"""

from collections.abc import Mapping, Sequence
from pathlib import Path

from . import savegame
from .drawn_houses import by_callback, with_registers
from .newgrf_drawing import (
    ADD,
    FAILED,
    GLOBAL,
    File,
    adjusts,
    choice,
    install_file,
    md5sum,
    texts,
)
from .newgrf_loading import change, dword, grf, grf_property, info, sprite_binding, word

INDUSTRIES = 10  # GrfSpecFeature.
HOUSES = 7  # GrfSpecFeature.
OLD_GRFID, NEW_GRFID = b"IO14", b"IN14"
OLD_FILENAME, NEW_FILENAME = "newgrf-industries-7.grf", "newgrf-industries-8.grf"
CHAIN_HOUSE_GRFID = b"IH14"
CHAIN_HOUSE_FILENAME = "newgrf-chain-house.grf"
# HouseZone::ClimateToyland | HouseZone::TownEdge: enabled in the spec table, but unavailable
# in Temperate so `HousesCanAccept` must filter by `GetClimateMaskForLandscape()`.
TOYLAND_EDGE = (1 << 15) | (1 << 0)

# CallbackID, and the bit of each in the two properties of the callback mask.
PROBABILITY, SUFFIX, FUND_TEXT, WINDOW_TEXT, REFUSE = 0x22, 0x37, 0x38, 0x3A, 0x3D
# The production callback asks with no number.
PRODUCTION = 0
MASK = {
    PRODUCTION: 1,
    PROBABILITY: 0,
    SUFFIX: 6,
    FUND_TEXT: 7,
    WINDOW_TEXT: 8,
    REFUSE: 10,
}
UNLIMITED = 1 << 18  # IndustryBehaviour::CargoTypesUnlimited.
PARAMETER = 0x18  # The variable of a callback's second parameter.
DATE = 0x00  # The variable of the date, in days since 1920.
FIRST_DAY = 27_979  # 8 August 1996, the day after that of the save.
IS_RESULT, IN_REGISTER = 0x8000, 0x100
NO_TEXT, CARGO_ALONE, TEXT_ALONE, TEXT_AND_AMOUNT = 0x400, 0x401, 0x40E, 0x40F
WITHOUT_AMOUNT = 0x800  # From here on a text without the amount.
UNKNOWN = 0x500
FIRST_TEXT = 0xD000
SUBSTITUTE = 6  # A factory, which is no raw industry.
RAW, PROCESSING = 1, 4  # IndustryLifeType.
SITE = 8  # The chimney of the power station.

# Cargoes by their place in the files' table.
LABELS = (b"PASS", b"COAL", b"MAIL", b"OIL_", b"LVST", b"GOOD")
LABELS += (b"GRAI", b"WOOD", b"IORE", b"STEL", b"VALU")
PASS, COAL, MAIL, OIL, LIVESTOCK, GOODS, GRAIN, WOOD, ORE, STEEL, VALUABLES = range(11)

TEXTS = (
    *(b"Old mill", b"Old quarry"),
    *(b"Suffix works", b"Unlimited works", b"Closed works", b"Reported works"),
    b"Works with a stock",
    *(b" (first)", b" (second)", b" (third)"),
    # What stands on the text stack.
    b" (\x7b of \x7b)",
    b"A short text of the window",
    b"A text of \x7b lines\x0dwith a number, \x7b,\x0dthat makes the window larger",
)
IDS = {text.split(b" of ")[0].decode(): place for place, text in enumerate(TEXTS)}
FIRST, SECOND, THIRD = (IDS[f" ({name})"] for name in ("first", "second", "third"))
COUNTED, SHORT, LONG = IDS[" (\x7b"], IDS["A short text"], IDS["A text"]


class Groups:
    """The groups of one type, whose IDs begin anew."""

    def __init__(self, file: File) -> None:
        self.file, self.used = file, 0

    def add(self, group: bytes) -> int:
        self.file.add(group)
        self.used += 1
        return self.used - 1

    def registers(self, answer: int, text: int, *stack: int) -> int:
        """An answer whose text stands in register 0x100, before what is on its stack."""
        values = dict(enumerate((FIRST_TEXT + text, *stack), IN_REGISTER))
        group = with_registers(self.used, values, IS_RESULT | answer, INDUSTRIES)
        return self.add(group)

    def with_stack(self, text: int, *stack: int) -> int:
        """An answer that names its text by itself, with these on the stack."""
        values = dict(enumerate(stack, IN_REGISTER))
        group = with_registers(self.used, values, IS_RESULT | text, INDUSTRIES)
        return self.add(group)

    def by_slot(self, answers: Mapping[int, int], shift: int, mask: int) -> int:
        terms = adjusts((ADD, PARAMETER, shift, mask))
        group = choice(INDUSTRIES, self.used, terms, answers, FAILED)
        return self.add(group)


def define(
    groups: Groups,
    local: int,
    name: str,
    callbacks: Mapping[int, int],
    properties: Mapping[int, bytes],
) -> None:
    """A type with the groups that answer its callbacks."""
    mask = sum(1 << MASK[callback] for callback in callbacks)
    layout = bytes((0, 0, SITE, 0, 0x80))
    for prop, value in {
        0x08: bytes((SUBSTITUTE,)),
        # The same tile twice, so that a layout has to be drawn.
        0x0A: b"\2" + dword(2 * len(layout)) + 2 * layout,
        0x0B: bytes((PROCESSING,)),
        0x16: b"\xff" * 3,  # No other type is too close.
        0x1A: dword(0),
        0x1F: word(FIRST_TEXT + IDS[name]),
        0x21: bytes((mask & 0xFF,)),
        0x22: bytes((mask >> 8,)),
        **properties,
    }.items():
        groups.file.add(grf_property(INDUSTRIES, local, prop, value))
    root = groups.add(by_callback(groups.used, callbacks, FAILED, INDUSTRIES))
    groups.file.add(sprite_binding(INDUSTRIES, [local], [], root))


def cargoes(produced: Sequence[int], accepted: Sequence[int]) -> dict[int, bytes]:
    """Lists of any length, with a rate for each that is produced."""
    rates = [8 + 3 * place for place in range(len(produced))]
    return {
        0x25: bytes((len(produced), *produced)),
        0x26: bytes((len(accepted), *accepted)),
        0x27: bytes((len(rates), *rates)),
    }


def started(identifier: bytes) -> File:
    file = File([identifier])
    file.add(change(GLOBAL, 0, len(LABELS), [(0x09, b"".join(LABELS))]))
    file.add(texts(FIRST_TEXT, *TEXTS))
    return file


def old_file() -> bytes:
    """A low byte of 0xFF is no text here, and every other answer from 0x400 on is unknown."""
    file = started(b"\x08\x07" + OLD_GRFID + b"Old industries\0Of version 7\0")
    groups = Groups(file)
    slots = {
        0: IS_RESULT | 0x3FF,
        1: groups.with_stack(COUNTED, 3, 7),
        2: IS_RESULT | NO_TEXT,
        3: IS_RESULT | SECOND,
        4: FAILED,
    }
    answers = {
        SUFFIX: groups.by_slot(slots, 0, 0xFF),
        FUND_TEXT: IS_RESULT | SHORT,
        WINDOW_TEXT: groups.registers(TEXT_AND_AMOUNT, LONG, 3, 42),
    }
    lists = cargoes((GOODS, MAIL), (COAL, ORE, WOOD))
    define(groups, 0, "Old mill", answers, lists)
    raw = {**cargoes((COAL,), ()), 0x0B: bytes((RAW,)), 0x12: b"\0"}
    groups = Groups(file)
    answers = {SUFFIX: IS_RESULT | FIRST, WINDOW_TEXT: FAILED}
    # Without a rate it produces nothing until a player changes that.
    define(groups, 1, "Old quarry", answers, {**raw, 0x27: b"\1\0"})
    return grf(file.actions, 2)


def new_file() -> bytes:
    file = started(info(NEW_GRFID))
    # The three slots of accepted cargoes, and then the two of produced ones.
    groups = Groups(file)
    slots = {
        0: IS_RESULT | NO_TEXT,
        1: IS_RESULT | CARGO_ALONE,
        2: groups.registers(TEXT_ALONE, COUNTED, 5, 9),
        3: groups.registers(TEXT_AND_AMOUNT, COUNTED, 11, 13),
        4: IS_RESULT | FIRST,
    }
    # Another answer for each kind of window.
    by_window = {
        0: groups.by_slot(slots, 0, 0xFF),
        1: groups.by_slot({**slots, 0: IS_RESULT | THIRD}, 0, 0xFF),
        2: groups.by_slot({**slots, 3: IS_RESULT | SECOND}, 0, 0xFF),
    }
    answers = {
        SUFFIX: groups.by_slot(by_window, 8, 0xFF),
        FUND_TEXT: groups.registers(TEXT_AND_AMOUNT, LONG, 3, 77),
        WINDOW_TEXT: IS_RESULT | SHORT,
        REFUSE: groups.by_slot({COAL: IS_RESULT}, 0, 0xFF),
        PRODUCTION: FAILED,  # With which it keeps a stock.
    }
    lists = cargoes((GOODS, MAIL), (COAL, ORE, WOOD))
    define(groups, 0, "Suffix works", answers, lists)
    # By the cargo, which stands above the direction: 1 for what is accepted.
    groups = Groups(file)
    slots = {
        COAL << 16 | 1: IS_RESULT | WITHOUT_AMOUNT | FIRST,
        ORE << 16 | 1: IS_RESULT | THIRD,
        OIL << 16 | 1: IS_RESULT | CARGO_ALONE,
        GOODS << 16: IS_RESULT | WITHOUT_AMOUNT | SECOND,
        STEEL << 16: groups.registers(TEXT_AND_AMOUNT, COUNTED, 2, 4),
        MAIL << 16: IS_RESULT | FIRST,
        VALUABLES << 16: IS_RESULT | NO_TEXT,
    }
    # Without the kind of window.
    answers = {
        SUFFIX: groups.by_slot(slots, 0, 0xFF00FF),
        WINDOW_TEXT: IS_RESULT | NO_TEXT,
        FUND_TEXT: IS_RESULT | NO_TEXT,
    }
    lists = cargoes(
        (GOODS, STEEL, MAIL, VALUABLES, PASS), (COAL, ORE, OIL, GRAIN, LIVESTOCK)
    )
    many = {**lists, 0x1A: dword(UNLIMITED)}
    define(groups, 1, "Unlimited works", answers, many)
    # It may be built from some day on.
    groups = Groups(file)
    allowed = dict.fromkeys(range(FIRST_DAY, FIRST_DAY + 200), IS_RESULT | 1)
    terms = adjusts((ADD, DATE, 0, 0xFFFF))
    later = groups.add(choice(INDUSTRIES, 0, terms, allowed, IS_RESULT))
    lists = cargoes((GOODS,), (COAL,))
    define(groups, 2, "Closed works", {PROBABILITY: later}, lists)
    unknown = dict.fromkeys((SUFFIX, FUND_TEXT, WINDOW_TEXT), IS_RESULT | UNKNOWN)
    lists = cargoes((GOODS,), (WOOD,))
    define(Groups(file), 3, "Reported works", unknown, lists)
    # What it accepts is shown with the amount in stock and without it, and without a text.
    groups = Groups(file)
    slots = {
        0: groups.registers(TEXT_AND_AMOUNT, COUNTED, 6, 8),
        1: IS_RESULT | WITHOUT_AMOUNT | SECOND,
        2: IS_RESULT | NO_TEXT,
    }
    answers = {SUFFIX: groups.by_slot(slots, 0, 0xFF), PRODUCTION: FAILED}
    lists = cargoes((GOODS,), (COAL, WOOD, ORE))
    define(groups, 4, "Works with a stock", answers, lists)
    return grf(file.actions, 2)


FILES = (
    (OLD_FILENAME, OLD_GRFID, old_file),
    (NEW_FILENAME, NEW_GRFID, new_file),
)


def industry_save(save: Path, folder: Path) -> Path:
    """The save as if it had been played with both files."""
    rows = [
        savegame.NewGRFRow(name, grfid, md5sum(made())) for name, grfid, made in FILES
    ]
    target = folder / "industries.sav"
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), rows))
    return target


def install_industries(run_dir: Path) -> None:
    for name, _, made in FILES:
        install_file(run_dir, name, made())


def chain_house_file() -> bytes:
    """One enabled Toyland-only house accepting Oil (`#1514` PR 2-s climate-filter check)."""
    file = File([info(CHAIN_HOUSE_GRFID)])
    file.add(change(GLOBAL, 0, 1, [(0x09, b"OIL_")]))
    for prop, value in (
        (0x08, bytes((6,))),  # Substitute single-tile house (`enabled = true`).
        (0x09, bytes((1,))),  # BuildingFlag::Size1x1.
        (0x0D, bytes((8,))),  # cargo_acceptance[0] = 8.
        (0x13, word(TOYLAND_EDGE)),  # Toyland-only availability mask.
        (0x1E, bytes((0, 0xFF, 0xFF, 0xFF))),  # accepts_cargo[0] = Oil (slot 0).
        (0x21, word(0)),
        (0x22, word(0xFFFF)),
    ):
        file.add(grf_property(HOUSES, 0, prop, value))
    # Minimal Action 2 house tile using original bare-land and building sprites.
    tile = (
        bytes((2, HOUSES, 0, 0))
        + word(0xF54)
        + word(0)
        + word(0x58F)
        + word(0)
        + bytes((2, 2, 12, 12, 20))
    )
    file.add(tile)
    file.add(sprite_binding(HOUSES, [0], [], 0))
    return grf(file.actions, 2)


def chain_house_save(save: Path, folder: Path) -> Path:
    """The save with `CHAIN_HOUSE_FILENAME` loaded so Temperate tests `HousesCanAccept`."""
    row = savegame.NewGRFRow(
        CHAIN_HOUSE_FILENAME, CHAIN_HOUSE_GRFID, md5sum(chain_house_file())
    )
    target = folder / "chain-house.sav"
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), [row]))
    return target


def install_chain_house(run_dir: Path) -> None:
    install_file(run_dir, CHAIN_HOUSE_FILENAME, chain_house_file())
