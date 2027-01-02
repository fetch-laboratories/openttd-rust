"""A seasonal snowline table that crosses a town's altitude across one day, for
`gui-town-climates-rtl` (`gui.py`, #1514).

On 16 January 1970 (`community-arctic-1970.sav`, `date=719543`, `map_height_limit=30`) the
snowline stands at height 8 (above height-7 towns), so a town above `LowestSnowLine()` (4)
shows `STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH_REQUIRED_WINTER`. On 17 January (`date=719544`) it
drops to height 4, so `TownViewWindow`'s daily calendar timer refreshes the line to
`STR_TOWN_VIEW_CARGO_FOR_TOWNGROWTH_REQUIRED_GENERAL`.
"""

from pathlib import Path

from . import savegame
from .newgrf_drawing import install_file, md5sum
from .newgrf_loading import grf

GRFID = b"SN14"
FILENAME = "newgrf-snowline.grf"
# With `map_height_limit = 30`, version-8 Action 0 property 0x10 scales `raw * 31 // 256`:
# 70 -> height 8 (above height-7 towns), 35 -> height 4 (`LowestSnowLine() = 4`).
HIGH_SNOW, LOW_SNOW = 70, 35
CHANGE_DAY = 17  # 17 January (1-based day index in `SnowLine::table[0][day]`).


def snowline() -> bytes:
    table = bytearray([LOW_SNOW] * (12 * 32))
    for day in range(CHANGE_DAY):
        table[day] = HIGH_SNOW
    action8 = bytes((8, 8)) + GRFID + b"Snowline fixture\0Seasonal snowline\0"
    action0 = bytes((0, 8, 1, 1, 0, 0x10)) + bytes(table)
    return grf([action8, action0], 2)


def snowline_save(save: Path, folder: Path) -> Path:
    """The save as if it had been played with the seasonal snowline NewGRF."""
    row = savegame.NewGRFRow(FILENAME, GRFID, md5sum(snowline()))
    target = folder / "snowline.sav"
    target.write_bytes(savegame.set_newgrfs(save.read_bytes(), [row]))
    return target


def install_snowline(run_dir: Path) -> None:
    install_file(run_dir, FILENAME, snowline())
