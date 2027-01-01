"""A cargo with a long name, for `gui-station-window` (`gui.py`, #1516).

The window of a station has three lines for the cargoes that it accepts, and grows if they need
more. The names of all cargoes of a climate never do, in any language: in the first-party file
`long_name()` the name of coal alone is long enough.
"""

from pathlib import Path

from . import savegame
from .newgrf_drawing import CARGOES, COAL, File, md5sum, texts, word
from .newgrf_loading import grf, grf_property, info

GRFID = b"CA16"
FILENAME = "newgrf-cargo.grf"
EXTRA_GRFID = b"SM16"
EXTRA_FILENAME = "newgrf-smallmap-cargoes.grf"
BITNUM = 0x08
NAME = 0x09  # The property that names a cargo.
LEGEND_COLOUR = 0x14
LABEL = 0x17
TEXT = 0xD000


def long_name() -> bytes:
    file = File([info(GRFID)])
    file.add(
        texts(
            TEXT,
            b"Coal of every kind that the mines in all of these valleys dig up, and "
            b"that the trains of every company carry to power stations",
        ),
        grf_property(CARGOES, COAL, NAME, word(TEXT)),
    )
    return grf(file.actions, 2)


def extra_cargoes() -> bytes:
    """Eight extra cargoes in slots 12..19 so a small map has 19 cargoes in link-stats mode:
    at 3 legend columns (2 cargo columns + 1 saturation column) that needs 10 rows, and at 4
    columns (3 cargo columns + 1 saturation column) it reflows down to 7 rows."""
    file = File([info(EXTRA_GRFID)])
    names = tuple(f"Cargo {i + 1}".encode() for i in range(8))
    file.add(texts(TEXT, *names))
    for i, slot in enumerate(range(12, 20)):
        file.add(
            grf_property(CARGOES, slot, BITNUM, bytes((slot,))),
            grf_property(CARGOES, slot, NAME, word(TEXT + i)),
            grf_property(CARGOES, slot, LEGEND_COLOUR, bytes((0x20 + i * 8,))),
            grf_property(CARGOES, slot, LABEL, f"EX{i:02d}".encode()),
        )
    return grf(file.actions, 2)


def cargo_save(save: Path) -> Path:
    """The save as if it had been played with the file."""
    row = savegame.NewGRFRow(FILENAME, GRFID, md5sum(long_name()))
    target = save.with_name("cargo.sav")
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), [row]))
    return target


def extra_cargoes_save(save: Path) -> Path:
    """The save with the eight extra cargoes of `extra_cargoes()` enabled."""
    row = savegame.NewGRFRow(EXTRA_FILENAME, EXTRA_GRFID, md5sum(extra_cargoes()))
    target = save.with_name("extra-cargoes.sav")
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), [row]))
    return target
