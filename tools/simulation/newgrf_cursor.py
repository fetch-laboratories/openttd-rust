"""The mouse cursor of `gui-opengl-8bpp` (`gui.py`, #1522).

OpenGL draws the cursor from textures of its own, and every cursor of the base set has a palette's
colours alone. The first-party file `cursor()` puts a cursor with true colours, some see-through
and some with a palette's colour as well, in place of the mouse's. A game without the file shows the
base set's again, so a cursor that the back-end kept would be seen.
"""

import struct
from dataclasses import dataclass
from pathlib import Path

from . import savegame
from .newgrf_drawing import File, install_file, md5sum
from .newgrf_loading import Real, grf, info, word

GRFID = b"CU15"
FILENAME = "newgrf-cursor.grf"
MOUSE = 0  # SPR_CURSOR_MOUSE.
RGB_ALPHA_PALETTE = 0x07
WIDTH, HEIGHT = 14, 18
COMPANY_COLOUR = 0xC6
# The flag of a NewGRF's palette for which the game takes a blitter of 32bpp.
GRFP_BLT_32BPP = 0x10


@dataclass(frozen=True)
class TrueColours(Real):
    """A sprite in which no channel is like another and no row or column like the next."""

    def record(self) -> bytes:
        pixels = b"".join(
            bytes(
                (
                    255 - 9 * x,
                    12 * y,
                    40 + 3 * x + 2 * y,
                    255 if x < WIDTH // 2 else 100 + 8 * y,
                    COMPANY_COLOUR + y % 8 if y >= HEIGHT // 2 and x % 4 == 0 else 0,
                )
            )
            for y in range(HEIGHT)
            for x in range(WIDTH)
        )
        runs = (pixels[at : at + 127] for at in range(0, len(pixels), 127))
        data = b"".join(bytes((len(run),)) + run for run in runs)
        size = struct.pack("<HHhh", HEIGHT, WIDTH, self.x, self.y)
        return bytes((RGB_ALPHA_PALETTE, 0)) + size + data


def cursor() -> bytes:
    file = File([info(GRFID)])
    file.add(bytes((0x0A, 1, 1)) + word(MOUSE), TrueColours(x=-3, y=-2))
    return grf(file.actions, 2)


def cursor_save(save: Path, folder: Path) -> Path:
    """The save as if it had been played with the file."""
    row = savegame.NewGRFRow(FILENAME, GRFID, md5sum(cursor()))
    target = folder / "cursor.sav"
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), [row]))
    return target


def install_cursor(run_dir: Path) -> None:
    install_file(run_dir, FILENAME, cursor())
