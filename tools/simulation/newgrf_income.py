"""A cargo whose payment rate follows the date, for `gui-graphs-cargoes` (`gui.py`, #1515).

The graph of the payment rates calculates them again every three seconds. Between two changes of
the prices only a file can make another curve of that: in the first-party file `income()` the
callback for the profit of coal gives another factor on each day of eight.
"""

from pathlib import Path

from . import savegame
from .newgrf_drawing import (
    ADD,
    CONSTANT,
    FAILED,
    MUL,
    File,
    adjusts,
    choice,
    install_file,
    md5sum,
    sprite_binding,
)
from .newgrf_loading import grf, grf_property, info

GRFID = b"IN15"
FILENAME = "newgrf-income.grf"
CARGOES, COAL = 0x0B, 1  # The GrfSpecFeature, and the cargo's number without a table.
CALLBACKS, PROFIT = 0x1A, 1  # The property, and its flag for the callback.
DATE = 0x00  # The variable that counts the days.


def income() -> bytes:
    file = File([info(GRFID)])
    # From 16 to 44, near what the original gives for the graph's distance. Without a group to
    # choose from, the callback's result is the number itself.
    factor = adjusts((ADD, DATE, 0, 7), (MUL, CONSTANT, 0, 4), (ADD, CONSTANT, 0, 16))
    file.add(
        grf_property(CARGOES, COAL, CALLBACKS, bytes((PROFIT,))),
        choice(CARGOES, 0, factor, {}, FAILED),
        sprite_binding(CARGOES, [COAL], [], 0),
    )
    return grf(file.actions, 2)


def income_save(save: Path, folder: Path) -> Path:
    """The save as if it had been played with the file."""
    row = savegame.NewGRFRow(FILENAME, GRFID, md5sum(income()))
    target = folder / "income.sav"
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), [row]))
    return target


def install_income(run_dir: Path) -> None:
    install_file(run_dir, FILENAME, income())
