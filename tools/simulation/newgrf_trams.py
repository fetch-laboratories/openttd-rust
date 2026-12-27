"""The tram types of the `gui-*-trams` scenarios (`gui.py`, #1509).

The original has no tram, and without one no tram type is on offer. The first-party file `trams()`
makes one of a lorry that the save has none of, and adds a second tram type, which comes with the
first. So a player can choose a type that is not the default, which the toolbars then remember.
"""

from pathlib import Path

from . import savegame
from .newgrf_badges import COAL_LORRY
from .newgrf_drawing import (
    ROADVEHICLES,
    TRAMTYPES,
    File,
    install_file,
    md5sum,
    texts,
)
from .newgrf_loading import dword, grf, grf_property, info, word

GRFID = b"TR15"
FILENAME = "newgrf-trams.grf"
INTRODUCTION = 701265  # The first day of 1920.
TEXT = 0xD000  # The first text that belongs to the file alone.
# The toolbar's caption, the entry of the menu, and the caption of the depot's window.
CAPTIONS = (b"Narrow tramways", b"Narrow trams", b"Narrow tram depot")


def trams() -> bytes:
    file = File([info(GRFID)])
    file.add(texts(TEXT, *CAPTIONS))
    file.add(grf_property(ROADVEHICLES, COAL_LORRY, 0x1C, b"\1"))  # A tram.
    file.add(
        grf_property(TRAMTYPES, 0, 0x08, b"ELRL"),
        grf_property(TRAMTYPES, 1, 0x08, b"NARR"),
        *(
            grf_property(TRAMTYPES, 1, member, word(TEXT + number))
            for number, member in enumerate((0x09, 0x0A, 0x0B))
        ),
        grf_property(TRAMTYPES, 0, 0x19, b"\1NARR"),  # Introduces.
        grf_property(TRAMTYPES, 1, 0x17, dword(INTRODUCTION)),
        *(grf_property(TRAMTYPES, order, 0x1A, bytes((order,))) for order in (0, 1)),
    )
    return grf(file.actions, 2)


def tram_save(save: Path, folder: Path) -> Path:
    """The save as if it had been played with the file."""
    row = savegame.NewGRFRow(FILENAME, GRFID, md5sum(trams()))
    target = folder / "trams.sav"
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), [row]))
    return target


def install_trams(run_dir: Path) -> None:
    install_file(run_dir, FILENAME, trams())
