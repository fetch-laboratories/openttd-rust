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
NAME = 0x09  # The property that names a cargo.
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


def cargo_save(save: Path) -> Path:
    """The save as if it had been played with the file."""
    row = savegame.NewGRFRow(FILENAME, GRFID, md5sum(long_name()))
    target = save.with_name("cargo.sav")
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), [row]))
    return target
