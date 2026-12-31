"""The bridges of `gui-bridges` (`gui.py`, #1514).

Among the original's bridges no two are equally fast, each has a speed that is shown, and one spans
any length. The first-party file `bridges()` changes the numbers of some, so that the list has what
its orders and texts tell apart, and no bridge spans more than `LONGEST` tiles. The tram types are
those of `newgrf_trams.py`, for a road bridge that is replaced by one with a tram.
"""

from pathlib import Path

from . import savegame
from .newgrf_drawing import install_file, md5sum
from .newgrf_loading import grf, grf_property, info, word
from .newgrf_trams import FILENAME as TRAMS
from .newgrf_trams import GRFID as TRAMS_GRFID
from .newgrf_trams import install_trams, trams

GRFID = b"BR15"
FILENAME = "newgrf-bridges.grf"
BRIDGES = 6  # GrfSpecFeature.
MAXIMUM_LENGTH, SPEED = 0x0A, 0x0C
LONGEST = 8  # Tiles between the ramps.
# Those that the original lets span any length.
ANY_LENGTH = (0, 4, 5, 10, 11, 12)
# Two pairs that are equally fast, and one without a limit, which 0 means.
SPEEDS = {3: 96, 4: 96, 6: 208, 7: 208, 8: 0}


def bridges() -> bytes:
    actions = [
        info(GRFID),
        *(
            grf_property(BRIDGES, bridge, MAXIMUM_LENGTH, bytes((LONGEST,)))
            for bridge in ANY_LENGTH
        ),
        *(
            grf_property(BRIDGES, bridge, SPEED, word(speed))
            for bridge, speed in SPEEDS.items()
        ),
    ]
    return grf(actions, 2)


def bridge_save(save: Path, folder: Path) -> Path:
    """The save as if it had been played with both files."""
    rows = [
        savegame.NewGRFRow(TRAMS, TRAMS_GRFID, md5sum(trams())),
        savegame.NewGRFRow(FILENAME, GRFID, md5sum(bridges())),
    ]
    target = folder / "bridges.sav"
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), rows))
    return target


def install_bridges(run_dir: Path) -> None:
    install_trams(run_dir)
    install_file(run_dir, FILENAME, bridges())
