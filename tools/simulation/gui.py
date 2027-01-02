"""Windows driven by one script of input in both games, frame by frame (#1506).

A preloaded Rust library (`rust/openttd-gui-input`) answers the games' calls for input
from the scenario's script, runs them on a clock that moves only when they sleep, and
records the pixels of every update of the window. `check` compares those records, the
commands the games sent and their configuration files; the runner compares the saves.

To write a scenario, read positions from the images of the original that this makes, one
for each step:

    python3 -m tools.simulation.gui gui-toolbar

With `--where` it prints instead every window that is open after each step, with the ID,
the type and the place of each widget, as gdb reads them from the original.
"""

import argparse
import array
import contextlib
import filecmp
import gzip
import hashlib
import io
import json
import math
import os
import re
import shutil
import struct
import sys
import tarfile
import tempfile
from collections.abc import Callable, Generator, Iterator, Mapping, Sequence
from dataclasses import dataclass, field, replace
from pathlib import Path
from typing import Any, NamedTuple, NotRequired, cast, overload

if __name__ == "__main__":
    sys.path[:0] = [str(Path(__file__).resolve().parents[1])]
    from simulation import gui

    sys.exit(gui.main())

from . import (
    base_sets,
    community_ai,
    content_protocol,
    core,
    drawn_industries,
    drawn_stations,
    files,
    gui_network,
    newgrf_badges,
    newgrf_bridges,
    newgrf_cargo,
    newgrf_cursor,
    newgrf_debug,
    newgrf_drawing,
    newgrf_income,
    newgrf_industries,
    newgrf_objects,
    newgrf_pickers,
    newgrf_settings,
    newgrf_snowline,
    newgrf_trams,
    objective_records,
    preload,
    savegame,
    sound,
    text_files,
    world_specs,
)
from . import (
    screenshots as screenshot_tools,
)
from .console_adapter import prepared_console
from .core import ROOT
from .drawing import check_base_graphics, check_blitter, comparable_save
from .game import EXIT_STATUS, command_lines, execute_game, prepare_game
from .gui_network import Game
from .heightmap_files import png_file
from .models import Mode, Result, Role, Run, empty_stats, findings
from .objective_records import EVERYONE, Goal, Page, PageElement, Records, Row, Table
from .registry import sanitized

LIBRARY_SOURCE = ROOT / "rust/openttd-gui-input/src/lib.rs"
SCRIPT, RECORD, CALLS = "gui-script.txt", "gui-record.bin", "gui-calls.txt"
SAVE = ROOT / "migration/saves/padhattan-ridge-1996.sav"
# The same company four years later, with helicopters.
LATER_SAVE = ROOT / "migration/saves/padhattan-ridge-2000.sav"
# Two companies, of which the second has no vehicles, two signs and a link graph.
COMPANIES_SAVE = ROOT / "migration/saves/road-crossing.sav"
# Four companies with 270 stations, whose passengers and mail are distributed over many of them.
BUSY_SAVE = ROOT / "migration/saves/world-busy-grown.sav"
# Two companies (human 0 and AI 1 with locks, aqueduct, ship depots, canals, rail, airport, docks).
WATER_STRUCTURES_SAVE = ROOT / "migration/saves/water-structures.sav"
TITLE_GAME = ROOT / "media/baseset/opntitle.dat"

LEFT, RIGHT = 1, 3  # SDL's button numbers.
SHIFT, CTRL, ALT = 0x0001, 0x0040, 0x0100  # KMOD_LSHIFT, KMOD_LCTRL, KMOD_LALT.
MODIFIER_KEYS = {
    "shift": (225, 0x400000E1, SHIFT),
    "ctrl": (224, 0x400000E0, CTRL),
    "alt": (226, 0x400000E2, ALT),
}
# SDL's scancode and key code by name; the key code of a key without a character is its
# scancode with bit 30 set.
KEYS = {
    **{chr(97 + i): (4 + i, 97 + i) for i in range(26)},
    **{str((i + 1) % 10): (30 + i, ord(str((i + 1) % 10))) for i in range(10)},
    **{f"f{i + 1}": (58 + i, 0x4000003A + i) for i in range(12)},
    **{"return": (40, 13), "escape": (41, 27), "backspace": (42, 8), "space": (44, 32)},
    **{"backquote": (53, 96), "pause": (72, 0x40000048), "tab": (43, 9)},
    **{"insert": (73, 0x40000049), "page up": (75, 0x4000004B)},
    **{"page down": (78, 0x4000004E)},
    **{"minus": (45, 45), "equals": (46, 61)},
    **{"left bracket": (47, 91), "right bracket": (48, 93), "backslash": (49, 92)},
    **{"semicolon": (51, 59), "quote": (52, 39), "comma": (54, 44)},
    **{"period": (55, 46), "slash": (56, 47)},
    **{"numpad divide": (84, 0x40000054), "numpad multiply": (85, 0x40000055)},
    **{"numpad minus": (86, 0x40000056), "numpad plus": (87, 0x40000057)},
    **{"numpad enter": (88, 0x40000058), "numpad period": (99, 0x40000063)},
    **{f"numpad {i + 1}": (89 + i, 0x40000059 + i) for i in range(9)},
    **{"numpad 0": (98, 0x40000062)},
    **{"home": (74, 0x4000004A), "delete": (76, 127), "end": (77, 0x4000004D)},
    **{"right": (79, 0x4000004F), "left": (80, 0x40000050)},
    **{"down": (81, 0x40000051), "up": (82, 0x40000052)},
}

# What lets both games draw through OpenGL without a screen or a graphics card, by Mesa's
# software renderer.
OPENGL = {
    "SDL_VIDEODRIVER": "offscreen",
    "LIBGL_ALWAYS_SOFTWARE": "true",
    # The games refuse this renderer by its own name.
    "force_gl_renderer": "test renderer",
    # No thread but the game's: Mesa's timed waits read the clock of the preloaded library.
    "LP_NUM_THREADS": "0",
    "mesa_glthread": "false",
    # What one game compiled must not serve the next.
    "MESA_SHADER_CACHE_DISABLE": "true",
}
# A version that lacks what lets the games keep a buffer mapped or clear it in one call.
OPENGL_3_3 = {
    "MESA_GL_VERSION_OVERRIDE": "3.3",
    "MESA_GLSL_VERSION_OVERRIDE": "330",
    "MESA_EXTENSION_OVERRIDE": "-GL_ARB_buffer_storage -GL_ARB_clear_buffer_object",
}

# Rounds from the start until the save is loaded and drawn, until a mouse that moved
# has settled, and the rounds of a drag. A round is one draw tick, 60 a second.
LOADING, SETTLING, DRAGGING = 30, 2, 8


@dataclass(frozen=True)
class Step:
    """One input of a script. `label` says in words what it does, for the report."""

    label: str
    what: str
    # Script lines that bring the mouse there, then those of the input itself.
    approach: tuple[str, ...]
    act: tuple[str, ...]
    wait: int
    # Whether the original must show another frame after the input.
    visible: bool = True


def motions(points: list[tuple[int, int]]) -> tuple[str, ...]:
    return tuple(line for x, y in points for line in (f"motion {x} {y}", "round 1"))


def move(label: str, x: int, y: int, wait: int = 10) -> Step:
    return Step(label, f"move {x},{y}", (), (f"motion {x} {y}",), wait)


def with_held(modifier: str, step: Step) -> Step:
    """The step, with `ctrl`, `shift` or `alt` held during its input."""
    scancode, keycode, mask = MODIFIER_KEYS[modifier]
    down = f"key down {scancode} {keycode} {mask}"
    act = (down, "round 1", *step.act, "round 1", f"key up {scancode} {keycode} 0")
    return replace(step, what=f"{modifier}+{step.what}", act=act)


def with_ctrl(step: Step) -> Step:
    return with_held("ctrl", step)


def click(label: str, x: int, y: int, wait: int = 10, ctrl: bool = False) -> Step:
    press = (f"button down {LEFT} {x} {y}", "round 2", f"button up {LEFT} {x} {y}")
    approach = (f"motion {x} {y}", f"round {SETTLING}")
    step = Step(label, f"click {x},{y}", approach, press, wait)
    return with_ctrl(step) if ctrl else step


def double_click(label: str, x: int, y: int, wait: int = 10) -> Step:
    step = click(label, x, y, wait)
    return replace(
        step, what=f"double {step.what}", act=(*step.act, "round 2", *step.act)
    )


def click_apart(label: str, first: tuple[int, int], second: tuple[int, int]) -> Step:
    """Two clicks as fast as a double click, in two places."""
    step, other = click(label, *first), click(label, *second)
    act = (*step.act, "round 1", other.approach[0], *other.act)
    return replace(step, what=f"{step.what}, then {other.what}", act=act)


def right_click(label: str, x: int, y: int, held: int = 2) -> Step:
    """Press the right button for a number of rounds."""
    step = click(label, x, y)
    act = (
        f"button down {RIGHT} {x} {y}",
        f"round {held}",
        f"button up {RIGHT} {x} {y}",
    )
    return replace(step, what=f"right {step.what} for {held}", act=act)


def drag(
    label: str,
    start: tuple[int, int],
    end: tuple[int, int],
    wait: int = 10,
    button: int = LEFT,
) -> Step:
    """Hold a button from one position to another. The harness's default scroll mode
    lets the mouse move while the right button scrolls a view."""
    (x, y), (to_x, to_y) = start, end
    path = [
        (x + (to_x - x) * i // DRAGGING, y + (to_y - y) * i // DRAGGING)
        for i in range(1, DRAGGING + 1)
    ]
    act = (
        f"button down {button} {x} {y}",
        "round 2",
        *motions(path),
        f"button up {button} {to_x} {to_y}",
    )
    held = "right " if button == RIGHT else ""
    return Step(
        label,
        f"{held}drag {x},{y} to {to_x},{to_y}",
        (f"motion {x} {y}", f"round {SETTLING}"),
        act,
        wait,
    )


def jump(label: str, start: tuple[int, int], end: tuple[int, int]) -> Step:
    """A drag in one motion, so that nothing sees the places between."""
    step = drag(label, start, end)
    act = (*step.act[:2], *motions([end]), step.act[-1])
    return replace(step, what=f"{step.what} in one motion", act=act)


def hold(label: str, x: int, y: int, rounds: int, wait: int = 10) -> Step:
    """Hold the button in one place for a number of rounds."""
    step = click(label, x, y, wait)
    act = (step.act[0], f"round {rounds}", step.act[2])
    return replace(step, what=f"hold {x},{y} for {rounds}", act=act)


def carry(
    label: str, start: tuple[int, int], *stops: tuple[int, int, int], wait: int = 10
) -> Step:
    """Press the button, carry it from stop to stop, at each of which it stays held for a
    number of rounds, and let it go at the last."""
    step = click(label, *start, wait)
    path = [
        line
        for x, y, rounds in stops
        for line in (f"motion {x} {y}", f"round {rounds}")
    ]
    act = (*step.act[:2], *path, f"button up {LEFT} {stops[-1][0]} {stops[-1][1]}")
    places = " by ".join(f"{x},{y}" for x, y, _ in stops)
    return replace(step, what=f"carry {start[0]},{start[1]} to {places}", act=act)


def sweep(
    label: str, start: tuple[int, int], end: tuple[int, int], *widths: int
) -> Step:
    """A drag that first goes around its start in ellipses of these half widths, which
    are circles on the ground: a drag in every direction, for the price of the last."""
    x, y = start
    angles = [math.pi * i / 8 for i in range(16)]
    around = [
        (x + round(width * math.cos(a)), y + round(width * math.sin(a) / 2))
        for width in widths
        for a in angles
    ]
    step = drag(label, start, end)
    act = (*step.act[:2], *motions(around), *step.act[2:])
    return replace(step, what=f"{step.what} by way of circles {widths}", act=act)


def during(step: Step, other: Step) -> Step:
    """A drag with another input just before its button goes up."""
    act = (*step.act[:-1], *other.act, "round 2", step.act[-1])
    return replace(step, what=f"{step.what} with {other.what}", act=act)


def wheel(label: str, x: int, y: int, notches: int, wait: int = 10) -> Step:
    """Turn the wheel over a position; positive is away from the user."""
    turn = f"wheel 0 {1 if notches > 0 else -1}"
    return Step(
        label,
        f"wheel {notches:+} at {x},{y}",
        (f"motion {x} {y}", f"round {SETTLING}"),
        (turn, "round 1") * abs(notches),
        wait,
    )


def wheel_precise(
    label: str,
    at: tuple[int, int],
    notches: tuple[int, int],
    precise: tuple[float, float],
    wait: int = 10,
) -> Step:
    """Turn the wheel with distinct integer and precise SDL deltas."""
    x, y = at
    dx, dy = notches
    precise_x, precise_y = precise
    return Step(
        label,
        f"wheel {dx},{dy} ({precise_x},{precise_y}) at {x},{y}",
        (f"motion {x} {y}", f"round {SETTLING}"),
        (f"wheel {dx} {dy} {precise_x} {precise_y}", "round 1"),
        wait,
    )


def key(label: str, name: str, wait: int = 10, held: int = 1) -> Step:
    """Press a key, such as `f2` or `ctrl+d`, for a number of rounds."""
    *modifiers, last = name.split("+")
    down, up, state = [], [], 0
    for modifier in modifiers:
        scancode, keycode, mask = MODIFIER_KEYS[modifier]
        up.insert(0, f"key up {scancode} {keycode} {state}")
        state |= mask
        down.append(f"key down {scancode} {keycode} {state}")
    scancode, keycode = KEYS[last]
    act = (
        *down,
        f"key down {scancode} {keycode} {state}",
        f"round {held}",
        f"key up {scancode} {keycode} {state}",
        *up,
    )
    return Step(label, f"key {name}", (), act, wait)


def text(label: str, typed: str, wait: int = 10) -> Step:
    """Type into the edit box that has the focus, a character a round."""
    act = tuple(line for c in typed for line in (f"text {c}", "round 1"))
    return Step(label, f"type {typed!r}", (), act, wait)


def paste(label: str, contents: str, by: str = "ctrl+v") -> Step:
    """Put a text on the clipboard and press the keys that paste it."""
    step = key(label, by)
    line = contents.replace("\\", "\\\\").replace("\n", "\\n")
    act = (f"clipboard {line}", *step.act)
    return replace(step, what=f"paste {contents!r} by {by}", act=act)


def pause(label: str, rounds: int) -> Step:
    """Only wait."""
    return Step(label, f"wait {rounds}", (), (), rounds)


def together(label: str, *steps: Step) -> Step:
    """Several inputs as one step, for what a script only prepares."""
    act = tuple(
        line for s in steps for line in (*s.approach, *s.act, f"round {s.wait}")
    )
    return Step(label, ", ".join(s.what for s in steps), (), act, 1)


def close(label: str, wait: int = 10) -> Step:
    """Close the game's window."""
    return Step(label, "quit", (), ("quit",), wait)


def resize(label: str, width: int, height: int, wait: int = 10) -> Step:
    """Resize the window and deliver SDL's resulting window events."""
    return Step(
        label,
        f"resize {width}x{height}",
        (),
        (f"resize {width} {height}", "system"),
        wait,
    )


def with_system(step: Step) -> Step:
    """The step, followed by SDL's own queued window events."""
    return replace(step, act=(*step.act, "round 1", "system"))


def window_event(label: str, kind: str, wait: int = 10) -> Step:
    """Deliver a single synthetic window event (`enter`, `leave` or `exposed`)."""
    return Step(label, kind, (), (kind,), wait)


def hold_keys(label: str, *names: str, wait: int = 10) -> tuple[Step, Step]:
    """Press modifier keys that stay down for the steps after it, and the step that lets
    them go."""
    down, up, state = [], [], 0
    for name in names:
        scancode, keycode, mask = MODIFIER_KEYS[name]
        up.insert(0, f"key up {scancode} {keycode} {state}")
        state |= mask
        down.append(f"key down {scancode} {keycode} {state}")
    keys = "+".join(names)
    return (
        Step(label, f"hold {keys}", (), tuple(down), wait),
        Step(f"{label}, and let them go", f"release {keys}", (), tuple(up), wait),
    )


def played(step: Step, *orders: str, after: int = 8) -> Step:
    """The step, with lines for the peers a few rounds after its input: the game connects in
    one of its ticks and sends in the next, of which each takes one or two rounds."""
    return replace(step, act=(*step.act, f"round {after}", *orders))


def answers(label: str, *orders: str, after: int = 1) -> Step:
    """What the peers do by themselves, a number of rounds later."""
    return played(Step(label, "the peers", (), (), 10), *orders, after=after)


def serve(name: str, *packets: bytes, idle: bool = False) -> str:
    """The line by which a peer answers."""
    return f"serve {name} {b''.join(packets).hex()}{' idle' if idle else ''}"


def serve_rounds(
    name: str, *rounds: bytes, idle: bool = False, between: int = 2
) -> tuple[str, ...]:
    """Emit one `serve` order per round with `round` ticks between chunks."""
    orders: list[str] = []
    for index, chunk in enumerate(rounds):
        if index > 0:
            orders.append(f"round {between}")
        orders.append(serve(name, chunk, idle=idle or index > 0))
    return tuple(orders)


def unseen(step: Step) -> Step:
    """A step that need not change the original's frame."""
    return replace(step, visible=False)


class Scenario(core.Scenario):
    gui: NotRequired[str]
    preload: NotRequired[str]
    # The link that leads each game in turn to its folder.
    folder: NotRequired[str]
    # The configuration of a system without fonts.
    fonts_file: NotRequired[str]
    # Substitutions applied to `gui-script.txt` for dynamically prepared archives.
    script_replacements: NotRequired[dict[str, str]]


@dataclass(frozen=True)
class Additions:
    """What a GameScript or a player would have added to a save."""

    # The titles of the script's league tables, which replace the game's own.
    leagues: tuple[str, ...] = ()


class LazySteps(Sequence[Step]):
    """Defer expensive script-step builders (savegame patching, ChaCha20) until read (#1798)."""

    def __init__(self, build: Callable[[], tuple[Step, ...]]) -> None:
        self._build = build
        self._steps: tuple[Step, ...] | None = None

    def _resolve(self) -> tuple[Step, ...]:
        if self._steps is None:
            self._steps = self._build()
        return self._steps

    @overload
    def __getitem__(self, index: int) -> Step: ...

    @overload
    def __getitem__(self, index: slice) -> tuple[Step, ...]: ...

    def __getitem__(self, index: int | slice) -> Step | tuple[Step, ...]:
        return self._resolve()[index]

    def __len__(self) -> int:
        return len(self._resolve())


@dataclass(frozen=True)
class Script:
    blitter: str
    steps: Sequence[Step]
    # Commands that the original must send.
    commands: tuple[str, ...] = ()
    # Client settings that the harness does not set by itself.
    settings: Mapping[str, Mapping[str, int | bool | str]] = field(default_factory=dict)
    save: Path = SAVE
    # Whether the save has the first-party NewGRF of `newgrf_drawing.py`.
    newgrf_lookups: bool = False
    # Whether the save has that of `newgrf_badges.py`.
    newgrf_badges: bool = False
    # Whether the save has that of `newgrf_trams.py`.
    newgrf_trams: bool = False
    # Whether the save has that of `newgrf_bridges.py`, with that of the trams.
    newgrf_bridges: bool = False
    # Whether the save has that of `newgrf_cursor.py`.
    newgrf_cursor: bool = False
    # What the save has of the first-party NewGRF of `newgrf_debug.py`.
    debug_grf: newgrf_debug.Mode | None = None
    # Whether the save has that of `newgrf_income.py`.
    newgrf_income: bool = False
    # Whether the save has those of `newgrf_industries.py`.
    newgrf_industries: bool = False
    # Whether the save has those of `newgrf_objects.py` (GRF v8 + v7).
    newgrf_objects: bool = False
    # Whether the save has the climate-filtered house of `newgrf_industries.py`.
    newgrf_chain_house: bool = False
    # Whether the save has the seasonal snowline of `newgrf_snowline.py`.
    newgrf_snowline: bool = False
    # What the save has of the first-party NewGRF of `newgrf_pickers.py`.
    pickers: newgrf_pickers.Contents | None = None
    # Whether the save has that of `drawn_industries.py`.
    drawn_industries: bool = False
    # Whether the save has that of `drawn_stations.py`.
    drawn_stations: bool = False
    # The groups of `favs.cfg`, in the order in which the original must write them.
    favourites: tuple[str, ...] = ()
    # Fields of the save's chunks to change, as `core.patch` takes them.
    changes: Mapping[str, Mapping[int, Mapping[str, Any]]] = field(default_factory=dict)
    # What the toolbars' scenarios add to the save (`toolbar_save`).
    additions: "Additions | None" = None
    # Whether a window shows the path of the game's folder, which no two games share.
    shows_folder: bool = False
    # Whether the scenario editor opens the save.
    editor: bool = False
    # Whether the system has fonts for the game to find.
    fonts: bool = True
    # Files by name that lie beside the configuration file when the game starts.
    files: Mapping[str, str | bytes] = field(default_factory=dict)
    # What the original must say about a NewGRF.
    complaints: tuple[str, ...] = ()
    # The files of screenshots that the original must write.
    screenshots: tuple[str, ...] = ()
    # Relative paths under the run directory that both games must export identically.
    exported_files: tuple[str, ...] = ()
    # What changes the save where fields alone do not do: it writes a copy and returns its path.
    changed_by: "Callable[[Path], Path] | None" = None
    # The folder in `tools/` of a game script that the save starts, and the script's name.
    game_script: tuple[str, str] | None = None
    # Content installed via `community_ai.install_content` (e.g. own AI / GameScript).
    content: tuple[str, ...] = ()
    # Additional saves patched from `save` and written relative to the run directory.
    extra_saves: Mapping[str, Mapping[str, Mapping[int, Mapping[str, Any]]]] = field(
        default_factory=dict
    )
    # Explicit modification times (Unix seconds) applied after writing `files` and `extra_saves`.
    file_mtimes: Mapping[str, int] = field(default_factory=dict)
    # The seed of a small map to generate, in place of a save.
    seed: int | None = None
    # Whether the game loads the save, or else starts at the title screen.
    loads: bool = True
    # Whether a last step closes the window; otherwise the last of `steps` ends the game.
    closes: bool = True
    # Whether the original ends without an exit save.
    saveless: bool = False
    # It ends before there is a game, so there is no command log either.
    gameless: bool = False
    # Names of the title game's signs, by which its view moves, in place of their own.
    title_signs: Mapping[int, str] = field(default_factory=dict)
    # Whether it is played over the network: both games have one revision, and the packets they
    # send are compared.
    networked: bool = False
    # What a line of the original's traffic must hold, beside a message to each peer.
    sends: tuple[str, ...] = ()
    # Non-default monitor refresh rate (Hz) reported for display 0 mode 0 (`SDL_GetDisplayMode`).
    refresh_rate: int | None = None
    # The files beside the game's binary that it has to do without.
    without: tuple[str, ...] = ()
    # Whether the games draw through OpenGL: the environment of such a script beside `OPENGL`.
    opengl: Mapping[str, str] | None = None
    # Extra driver parameters beside `no_threads` (e.g. `no_mouse_capture`).
    video_params: tuple[str, ...] = ()
    # The blitters that the original must take by itself, in this order, in place of `blitter`.
    chooses: tuple[str, ...] = ()
    # Whether the game skips its first scan of NewGRF files (`-Q`).
    skip_newgrf_scan: bool = False
    # Whether `prepare()` links non-`.obg` OpenGFX files and packs `opengfx.obg` for bootstrap.
    bootstrap_graphics: bool = False
    # Lines that must appear in `configuration_lines` for the original run.
    expected_config: tuple[str, ...] = ()
    # Whether `clock_gettime(CLOCK_REALTIME)` advances deterministically on each read so
    # framerate measurements record nonzero, varying durations under the controlled clock.
    perf_clock: bool = False
    # Whether `-ssdl` runs with synchronous SDL audio callbacks (`OPENTTD_GUI_SOUND_TICKS=1`)
    # so `PFE_SOUND` measurements and sound pool allocations populate deterministically.
    sound_ticks: bool = False
    # Optional semantic assertions run on the final save snapshot.
    check_save: "Callable[[Path], list[str]] | None" = None
    # Intermediate saves (under `save/`) compared semantically between reference and candidate.
    compared_saves: tuple[str, ...] = ()
    # Candidate branch witnesses required after the run: `(group, (branch, ...))`.
    witnesses: tuple[tuple[str, tuple[str, ...]], ...] = ()


# The main toolbar's buttons that open a menu, by the middle of each.
MENUS = {
    "settings": 52,
    "save": 73,
    "map": 94,
    "towns": 115,
    "subsidies": 136,
    "stations": 157,
    "finances": 178,
    "companies": 199,
    "graphs": 262,
    "league": 283,
    "industries": 304,
    "trains": 325,
    "road vehicles": 346,
    "ships": 367,
    "aircraft": 388,
    "railways": 451,
    "roads": 472,
    "trams": 493,
    "waterways": 514,
    "airports": 535,
    "landscaping": 556,
    "sound": 577,
    "messages": 598,
    "help": 619,
}


def menu(name: str) -> Step:
    return click(f"main toolbar: open the {name} menu", MENUS[name], 11, 4)


def choose(entry: str, button: tuple[int, int], y: int, wait: int = 10) -> Step:
    """Open a menu, which spans its button, and choose the entry at a height."""
    x, _ = button
    return together(entry, click("", *button, 4), click("", x, y, wait))


def opens(
    entry: str, button: tuple[int, int], y: int, by: str = "delete"
) -> tuple[Step, Step]:
    """Choose an entry that opens a window, and close it by a key. If nothing opened,
    closing it changes nothing on the screen, which fails."""
    return (
        choose(entry, button, y),
        key(f"close what it opened: {entry}", by, 4),
    )


# The three classes of badges of `newgrf_drawing.py`, each in a column of its own.
BADGE_COLUMNS = {"favs.cfg": "[badges_trains]\npower = 0\nmake = 1\nera = 2\n"}
MAGLEV_ENGINE = 84
# What the scenarios of engines change in the save: the realistic acceleration of trains, which
# shows their tractive effort, and a maglev that is sold.
ENGINE_CHANGES: dict[str, dict[int, dict[str, Any]]] = {
    "PATS": {0: {"vehicle.train_acceleration_model": 1}},
    "ENGN": {MAGLEV_ENGINE: {"company_avail": 0xFFFF, "flags": 1}},
}
# The same, with the realistic acceleration of road vehicles, whose details then tell their
# weight and power.
REALISTIC = {
    **ENGINE_CHANGES,
    "PATS": {
        0: {
            "vehicle.train_acceleration_model": 1,
            "vehicle.roadveh_acceleration_model": 1,
        }
    },
}
# An electric train and the diesel unit that joins its preview, a maglev, a bus, a ferry and a
# plane, which are not sold.
PREVIEWED = (24, 12, MAGLEV_ENGINE, 117, 206, 236)
# 30 May 2016, so that a script can let one day pass, and later the month end.
END_OF_MAY = 736479


def sort_engines(where: str, order: str, place: int, right: int = 193) -> Step:
    """Choose an order of a list of engines, by its place in the menu."""
    return drag(f"{where}: sort by {order}", (right, 58), (right, 70 + 10 * place))


def available(vehicles: str, name: str) -> Step:
    """Close every window, and open the list of what a company can buy of a type."""
    y = 248 if name in ("shift+f1", "shift+f2") else 260
    return together(
        f"open the available {vehicles}",
        *(key("", "shift+delete"), key("", name), click("", 342, y)),
    )


# The button of a purchase list that opens the menu of cargoes, beside a rail depot.
PURCHASE_FILTER = (172, 196)
# Shift and Ctrl together show the cargo of every vehicle in a window.
SHOW_CARGO, HIDE_CARGO = hold_keys("show the icons of cargoes", "ctrl", "shift")
PAUSED: dict[str, dict[int, dict[str, Any]]] = {
    "PATS": {0: {"construction.command_pause_level": 3}},
}
# What the scenarios of vehicles change in the save: commands work while it is paused, wagons
# have a livery of their own, and others have carried a part of what a wagon, two lorries, a
# ship, a plane with its mail and a helicopter have loaded.
VEHICLE_CHANGES: dict[str, dict[int, dict[str, Any]]] = {
    "PATS": {0: {"construction.command_pause_level": 3}},
    # LS_FREIGHT_WAGON in its own two colours, so that a wagon differs from its engine. A scheme
    # counts only if LS_DEFAULT is in use.
    "PLYR": {
        0: {
            "liveries[0]/in_use": 3,
            "liveries[13]/in_use": 3,
            "liveries[13]/colour1": 4,
            "liveries[13]/colour2": 6,
        }
    },
    "CAPA": {
        packet - 1: {"feeder_share": share}  # A saved link is an index plus one.
        for packet, share in {
            **{70: 1234, 43: 432, 54: 777},
            **{18: 345, 78: 67, 67: 5678, 82: 9012, 56: 34, 42: 456},
        }.items()
    },
}


def details(
    name: str,
    vehicles: str,
    y: int,
    scroll: int = 0,
    mirrored: bool = False,
) -> Step:
    """Close every window, and open the details of a vehicle that is at a height in the list
    of its type, which a function key opens, after notches of the wheel. In a language that is
    read from right to left the windows are mirrored."""
    row, button = (160, 9) if mirrored else (480, 241)
    # The window of a lorry has one button less above that one.
    height = 335 if vehicles == "shift+f2" else 352
    return together(
        f"{name}: open the details",
        key("", "shift+delete"),
        key("", vehicles),
        *([wheel("", row, 100, -scroll)] if scroll else []),
        click("", row, y),
        click("", button, height),
    )


def buy(label: str, engine: tuple[int, int], button: tuple[int, int]) -> Step:
    """Choose an engine in the purchase window, and buy it."""
    return together(label, click("", *engine), click("", *button))


def chosen_script(script: str, y: int) -> tuple[Step, Step]:
    """Choose a script for the company that the AI settings, in the corner, have chosen."""
    return (
        click(f"AI settings: list the AIs, for {script}", 78, 261),
        together(
            f"available AIs: choose {script}",
            click("", 313, y),
            click("", 313, 344),
        ),
    )


# What each number key makes transparent, with Ctrl, or invisible, with Shift as well.
TRANSPARENCY = (
    *("signs", "trees", "houses", "industries", "buildings"),
    *("bridges", "structures", "catenary", "loading indicators"),
)


def autorail_pieces(where: str, x: int, y: int) -> tuple[Step, ...]:
    """The six places in a tile, whose north corner is at a position, where autorail takes
    another direction on flat land. On a slope some of them fall elsewhere."""
    places = {
        "upper": (0, 6),
        "lower": (0, 26),
        "left": (-22, 16),
        "right": (22, 16),
        "along the X axis": (12, 8),
        "along the Y axis": (-12, 8),
    }
    return tuple(
        move(f"autorail: {direction}, over {where}", x + across, y + down, 4)
        for direction, (across, down) in places.items()
    )


def placed_sign(name: str, x: int, y: int) -> tuple[Step, ...]:
    return (
        menu("landscaping"),
        click(f"landscaping menu: choose to place the sign {name!r}", 575, 73),
        click(f"main view: place the sign {name!r}", x, y),
        text(f"sign window: type {name!r}", name),
        key(f"sign window: accept {name!r}", "return"),
    )


# The console's first lines name the build.
CLEAR_CONSOLE = {"scripts/autoexec.scr": "clear\n"}


# The classes of `newgrf_badges.py` that a player arranged for trains: one hidden, and one that has
# no sprite between two that have.
BADGE_CLASSES = {
    "favs.cfg": "[badges_trains]\npower = 0\nnotes = 0\nmaker = !0\nera = 1\n"
}

# All in one column, with classes that have no sprite or no badge between them. The file that the
# game writes shows where a move leaves those.
BADGES_APART = {
    "favs.cfg": "[badges_trains]\npower = 0\nnotes = 0\nmaker = !0\ngone = 0\nera = 0\n"
}


def at_tile(step: Step, x: int, y: int) -> Step:
    """The step, on the middle of the window at 320,240, after the console has scrolled the
    main view there to a tile."""
    typed = text("", f"scrollto instant {x} {y}").act
    scroll = (*key("", "backquote").act, "round 2", *typed, *key("", "return").act)
    # The console takes the key that opened it as typed text.
    leave = ("round 1", *text("", "`").act, "round 2")
    return replace(
        step,
        what=f"{step.what} on tile {x},{y}",
        approach=(*scroll, *leave, *step.approach),
    )


def tile_at(along_x: int, along_y: int) -> tuple[int, int]:
    """Where a flat tile shows after `at_tile`, by its distance from that tile."""
    return 320 + 32 * (along_y - along_x), 240 + 16 * (along_x + along_y)


def corner_at(along_x: int, along_y: int) -> tuple[int, int]:
    """Where a flat grid corner shows after `at_tile`, matching `tile_at`'s north corner."""
    return 320 + 32 * (along_y - along_x), 224 + 16 * (along_x + along_y)


def half(along_x: int, along_y: int, x: int = 0, y: int = 0) -> tuple[int, int]:
    """As `tile_at`, this many sixteenths of a tile further along each axis."""
    across, down = tile_at(along_x, along_y)
    return across + 2 * (y - x), down + x + y


def by_console(label: str, command: str) -> Step:
    """Open the console, run a command and close the console by its key."""
    return together(
        f"console: {label}",
        key("", "backquote", 2),
        text("", command, 1),
        key("", "return", 2),
        text("", "`", 2),
    )


def newgame_with_same_tick_resize() -> Step:
    """Trigger a pending mode switch and clamped resize (`40x200` -> `64x200`) in one draw tick
    so `UpdateWindows` is skipped, `anim_buf` keeps its water pixels at `64x200`, and only
    `32bpp-anim` `PaletteAnimate` marks the screen dirty before `Paint`."""
    down_ret, round_1, up_ret = key("", "return").act
    return Step(
        "console: new game with same-tick resize",
        "newgame 1 with clamped resize 40x200 in the same draw tick",
        (*key("", "backquote").act, "round 2", *text("", "newgame 1").act, "round 1"),
        (down_ret, "resize 40 200", "system", round_1, up_ret, "round 2"),
        10,
    )


def land_info(tiles: Mapping[str, tuple[int, int]]) -> tuple[Step, ...]:
    """Take the tool that describes land, and click one tile after another with it."""
    return (
        menu("help"),
        click("help menu: choose the land area information", 560, 28),
        *(
            at_tile(click(f"land information: {thing}", 320, 240), *tile)
            for thing, tile in tiles.items()
        ),
    )


def quick_sign(name: str, x: int, y: int) -> Step:
    """Place a sign by the key of the landscaping toolbar, which is open. One without a name
    is only closed: an empty name would delete it."""
    return together(
        f"main view: place the sign {name!r}" if name else "main view: place a sign",
        key("", "o", 2),
        click("", x, y, 4),
        *(
            (text("", name, 1), key("", "return", 4))
            if name
            else (key("", "escape", 4),)
        ),
    )


def stop_views(kind: str) -> tuple[Step, ...]:
    """The picker of a road toolbar's bus or lorry station: the types of a class at every view but
    the first, which it opens with."""
    views = {
        "southeast": (382, 388),
        "southwest": (314, 388),
        "northeast": (382, 336),
        "the X axis": (450, 336),
        "the Y axis": (450, 388),
    }
    return (
        drag(f"{kind} picker: make it larger", (633, 317), (633, 460)),
        *(click(f"{kind} picker: {view}", x, y) for view, (x, y) in views.items()),
    )


def tram_axes(kind: str, left: int) -> tuple[Step, ...]:
    """The picker of a tram toolbar's station, made larger: its types on both axes. The picker
    opens with the Y axis, the last choice in another, and its first button is at a position."""
    corner = left + 256
    return (
        drag(f"{kind} tram picker: make it larger", (corner, 264), (corner, 450)),
        click(f"{kind} tram picker: along the X axis", left, 378),
        click(f"{kind} tram picker: along the Y axis", left + 68, 378),
    )


def depot_directions(kind: str, left: int) -> tuple[Step, ...]:
    """Choose each direction in a depot picker whose left edge is at a position. The picker
    opens with the one to the north-west."""
    places = {
        "north-east": (104, 102),
        "south-east": (104, 154),
        "south-west": (36, 154),
        "north-west": (36, 102),
    }
    return tuple(
        click(f"{kind} depot: to the {direction}", left + across, y)
        for direction, (across, y) in places.items()
    )


def go_on(what: str) -> Step:
    """Push the button of the story book at which the script of `gui-game-script` does its next
    work, and wait until the button is released."""
    return click(f"story book: let the script {what}", 193, 86, 30)


def pages_listed(what: str) -> Step:
    """Open the story book's list of pages, and close it by a click on the title bar."""
    return together(f"story book: {what}", click("", 193, 315), click("", 200, 30))


# The settings menu's entries for names and signs, with the place of each. The save has no
# station without facilities, no waypoint and no competitor.
DISPLAYED = {
    "town names": 98,
    "station names": 108,
    "train stations": 118,
    "lorry stations": 128,
    "bus stops": 138,
    "docks": 148,
    "airports": 158,
    "ghost stations": 168,
    "waypoint names": 178,
    "signs": 188,
    "competitors' names": 198,
}
NOT_IN_SAVE = {"ghost stations", "waypoint names", "competitors' names"}


# The entries whose windows take the Delete key for themselves.
CLOSED_BY = {
    "the high scores": "escape",
    **dict.fromkeys(
        (
            *("save", "load", "the window for saving", "the window for loading"),
            *("a scenario to save", "a scenario to load"),
            *("a heightmap to save", "a heightmap to load"),
        ),
        "shift+delete",
    ),
}
# The menus whose first entry opens a window for saving or chooses a tool.
RELEASED_BY = {"save": "shift+delete", "help": "escape"}
# The buttons that `MENUS` leaves out, as they are disabled in most saves.
STORY, GOALS = 220, 241


def entries(menu: str, x: int, *places: tuple[str, int]) -> tuple[Step, ...]:
    """Every entry of a menu of the main toolbar that opens a window, by its height."""
    return tuple(
        step
        for name, y in places
        for step in opens(
            f"{menu} menu: {name}", (x, 11), y, CLOSED_BY.get(name, "delete")
        )
    )


def caret(box: str, *names: str) -> tuple[Step, ...]:
    """Move the caret of an edit box by these keys, and wait until it has blinked."""
    return tuple(key(f"{box}: {name}", name, 24) for name in names)


def command(typed: str, wait: int = 10) -> tuple[Step, Step]:
    """Type a command into the console and run it."""
    return (
        text(f"console: type {typed.strip()[:20]!r}", typed),
        key(f"console: run {typed.strip()[:20]!r}", "return", wait),
    )


def scaled_entries(
    scale: int, *places: tuple[str, int, int], held: bool = False
) -> tuple[Step, ...]:
    """Entries that open a window, of a toolbar whose interface is this many times as large:
    the middle of the button, and the height that the entry has at the usual size. `held`
    keeps the mouse button down from the toolbar to the entry."""
    steps = []
    for name, x, y in places:
        button, by = (x, 11 * scale), CLOSED_BY.get(name.rpartition(": ")[2], "delete")
        chosen, closed = opens(name, button, y * scale, by)
        steps += [drag(name, button, (x, y * scale)) if held else chosen, closed]
    return tuple(steps)


def released(scale: int, *menus: tuple[str, int, str]) -> tuple[Step, ...]:
    """With `toolbar_dropdown_autoselect`, letting a menu's button go chooses the entry that
    the menu has chosen. Each menu by its button and by what closes the entry's window."""
    return tuple(
        step
        for name, x, by in menus
        for step in (
            click(f"{name} menu: let the button go, which chooses", x, 11 * scale),
            key(f"close what the {name} menu chose", by, 4),
        )
    )


def typed_year(what: str, typed: str) -> Step:
    """Type a starting year in the scenario editor in place of the one that stands there."""
    return together(
        f"starting year: type {what}",
        click("", 255, 11),
        *(key("", "backspace", 1),) * 7,
        text("", typed, 1),
        key("", "return"),
    )


def tool(what: str, menu: str, y: int, wait: int = 10) -> Step:
    """Choose an entry of a menu of the main toolbar that opens no window to close."""
    return choose(what, (MENUS[menu], 11), y, wait)


def shown_graph(
    what: str, window: Step, button: tuple[int, int], left: int = 0
) -> Step:
    """Open the window of an industry or a town, then its graph by a button. A graph wider
    than the screen is then dragged to the left by its title."""
    moved = (drag("", (327, 44), (327 - left, 44)),) if left else ()
    return together(f"{what}: open its graph", window, click("", *button), *moved)


# The groups of `favs.cfg` for the pickers, in the order in which the original writes new ones:
# that of its files in the build, and of the pickers in each.
PICKER_GROUPS = (
    *("objects", "stations", "waypoints"),
    *("passenger_roadstops", "freight_roadstops", "road_waypoints", "houses"),
)


def favourites(group: str, *known: str) -> str:
    """A group of `favs.cfg` with these favourites, two that no file has, and lines of every
    wrong form. Each wrong line has a number of its own, so that reading it adds a favourite."""
    wrong = (
        *("504B3133|50", "DEADBEEF|1", "504B313|60", "504B3133|+61", "504B3133|65598"),
        *(
            "504B313363",
            "504B3133|64x",
            "504G3133|65",
            "504B3133|",
            "|66",
            "504B3133|-67",
        ),
    )
    lines = "\n".join((*known, *wrong, known[0]))
    return f"[fav_{group}]\n{lines}\n"


def display_options(verb: str) -> tuple[Step, ...]:
    """Choose each of the entries once."""
    return tuple(
        step
        for name, y in DISPLAYED.items()
        for chosen in (click(f"settings menu: {verb} the {name}", 120, y),)
        for step in (
            menu("settings"),
            unseen(chosen) if name in NOT_IN_SAVE else chosen,
        )
    )


# What the graphs show of the second company: sums that saturate at either end of 64 bits, the
# value that marks a missing point, and amounts whose sum passes 32 bits. No two of them are
# neighbours: the original wraps such a pair, and the port does not (ADR 0002).
LEAST, MOST = -(2**63), 2**63 - 1
EXTREMES = {
    "old_economy[0]/income": MOST - 1000,
    "old_economy[0]/expenses": 5000,
    "old_economy[0]/company_value": MOST,
    "old_economy[0]/delivered_cargo": (2**32 - 1, 0, 7, 0, 40, *[0] * 59),
    "old_economy[1]/income": LEAST + 1000,
    "old_economy[1]/expenses": -5000,
}


def paused(save: Path) -> Path:
    target = save.with_name("paused.sav")
    core.patch(save, target, {"DATE": {0: {"pause_mode": 1}}})
    return target


def with_records(records: Records) -> Callable[[Path], Path]:
    """The save, paused, with what a game script would have added."""

    def change(save: Path) -> Path:
        target = paused(save)
        target.write_bytes(objective_records.add(target.read_bytes(), records))
        return target

    return change


def error_pause(save: Path) -> Path:
    """The save in the pause of an error, as after a load without its NewGRFs, and of a player."""
    target = save.with_name("error-pause.sav")
    core.patch(save, target, {"DATE": {0: {"pause_mode": 1 << 3 | 1}}})
    return target


def at_months_end(save: Path, days: int, elapsed: int) -> dict[str, Any]:
    """What makes the save, paused, a number of days older, at the first tick of the last day of
    a month, of which this many days have passed."""
    date = savegame.rows(save, "DATE")[0]
    dates = {name: date[name] + days for name in ("date", "economy_date")}
    fractions = {"date_fract": 0, "economy_date_fract": 0}
    return {
        "DATE": {
            0: {
                **dates,
                **fractions,
                "days_since_last_month": elapsed,
                "pause_mode": 1,
            }
        },
        "LGRJ": {
            index: {"join_date": job["join_date"] + days}
            for index, job in savegame.rows(save, "LGRJ").items()
        },
    }


def last_day(save: Path) -> Path:
    """The save, paused, on the last day of the quarter, at whose end the second company is
    deleted after ten months in debt."""
    debt = {"money": -1_000_000, "current_loan": 300_000, "max_loan": 300_000}
    target = save.with_name("last-day.sav")
    changes = {
        "PLYR": {1: {**EXTREMES, **debt, "months_of_bankruptcy": 9, "is_ai": 0}},
        **at_months_end(save, 22, 29),  # From 8 to 30 June.
    }
    # As a player's, the company has no script whose failure opens a window.
    core.patch(save, target, changes, ai="human")
    return target


def quarters_end(save: Path) -> Path:
    """The save, paused, on the last day of the quarter, at whose end the second company, now the
    worse of the two, gets the better rating."""
    target = save.with_name("quarters-end.sav")
    ratings = {
        0: {"old_economy[0]/performance_history": 900},
        1: {
            "old_economy[0]/performance_history": 100,
            "cur_economy[0]/income": 10**6,
            "money": 10**7,
            "current_loan": 0,
            "is_ai": 0,
        },
    }
    changes = {"PLYR": ratings, **at_months_end(save, 22, 29)}  # From 8 to 30 June.
    core.patch(save, target, changes, ai="human")
    return target


def news_styles_save(save: Path) -> Path:
    """The 2000 save paused four ticks before 2002, in Deutsche Mark, with an expiring
    subsidy on 1 January 2002 and a road vehicle reaching max age on 2 January 2002."""
    target = save.with_name("news-styles.sav")
    end = at_months_end(save, 369, 30)
    changes = {
        **end,
        "DATE": {0: {**end["DATE"][0], "date_fract": 70, "economy_date_fract": 70}},
        "PATS": {
            0: {
                **PAUSED_WORK,
                "economy.found_town": 1,
                "difficulty.infinite_money": 1,
                "locale.currency": 8,  # CURRENCY_DEM -> Euro in 2002.
            }
        },
        "VEHS": {12: {"roadveh[0]/common[0]/age": 5488}},
        "SUBS": {0: {"remaining": 1}},
    }
    core.patch(save, target, changes)
    return target


def equal_row(number: int) -> Row:
    """One of the rows with equal ratings. The sort puts the second one last, just above the
    table's footer, so that one opens a company."""
    company = number % 2 if number % 3 else EVERYONE
    link = objective_records.COMPANY if number == 1 else objective_records.NOWHERE
    return Row(0, 7, company, f"One of the equals, {number}", "7", link, 1)


# What the windows of goals and of a script's league tables show in `COMPANIES_SAVE`, whose map
# is 256 tiles wide and which has no industry 58. The last goal of the second company has the
# widest progress of all. More than 16 rows with equal ratings move when they are sorted.
SOUTHERN_CORNER, REMOVED_INDUSTRY = 256 * 256 - 1, 58
GOALS_AND_TABLES = Records(
    goals=[
        Goal(EVERYONE, "Go nowhere", progress="half"),
        Goal(EVERYONE, "The void", objective_records.TILE, SOUTHERN_CORNER),
        Goal(
            EVERYONE,
            "A removed industry",
            objective_records.INDUSTRY,
            REMOVED_INDUSTRY,
            "gone",
        ),
        Goal(EVERYONE, "A company's page", objective_records.STORY_PAGE, 1),
        Goal(EVERYONE, "A tile", objective_records.TILE, 100 * 256 + 100, "all", True),
        Goal(EVERYONE, "An industry", objective_records.INDUSTRY, 0),
        Goal(EVERYONE, "A town", objective_records.TOWN, 1),
        Goal(EVERYONE, "A company", objective_records.COMPANY, 1),
        Goal(EVERYONE, "Everybody's page", objective_records.STORY_PAGE, 0),
        *(Goal(EVERYONE, f"One more goal, number {n}") for n in range(1, 5)),
        Goal(1, "Another's goal", progress="the widest progress of all the goals"),
        Goal(
            0,
            "Our own page, with a text that is so long that it ends where the widest "
            "progress of any company would begin",
            objective_records.STORY_PAGE,
            1,
            "a third",
        ),
        Goal(0, "Everybody's page", objective_records.STORY_PAGE, 0),
        Goal(0, "Another's page", objective_records.STORY_PAGE, 2),
    ],
    pages=[
        Page(EVERYONE, "Everybody's page", 0, 714207),
        Page(0, "Our page", 1, 714207),
        Page(1, "Their page", 2, 714207),
    ],
    tables=[
        Table(
            "The long table",
            "A header that is so long that it does not fit into one line of this window, "
            "but only into two",
            "A footer that is so long as well that this window has to break it into "
            "two lines, however wide the rows make it",
        ),
        Table("The short table"),
    ],
    rows=[
        *(equal_row(n) for n in range(9)),
        Row(0, 50, 1, "A page", "fifty", objective_records.STORY_PAGE, 0),
        Row(0, 60, 0, "A company", "60", objective_records.COMPANY, 1),
        Row(0, 100, 0, "A town", "a hundred", objective_records.TOWN, 1),
        Row(0, 80, 1, "A tile", "80", objective_records.TILE, 100 * 256 + 100),
        Row(0, 80, EVERYONE, "An industry", "80", objective_records.INDUSTRY, 0),
        *(equal_row(n) for n in range(9, 18)),
        Row(1, -5, EVERYONE, "A negative rating", "-5"),
        Row(1, 5, EVERYONE, "A positive one", "5"),
    ],
)


LONGEST_TITLE = Page(
    0, "The company's last page, whose longer title makes a book wider still", 6, 729243
)


def floats(page: int, first_order: int) -> list[PageElement]:
    """Buttons on both sides of texts, and then two that leave no room between them."""
    button, left, right = (
        objective_records.button,
        objective_records.LEFT,
        objective_records.RIGHT,
    )
    wide = "A button that needs so much of the page that a text has no room beside it"
    contents = (
        (objective_records.PUSH, "Left", button(5, left)),
        (objective_records.PUSH, "Left as well", button(6, left)),
        (objective_records.PUSH, "Right", button(7, right)),
        (
            objective_records.TEXT,
            "This text stands between buttons that float on its left and on its right, "
            "and it is long enough to go on for a while.",
            0,
        ),
        (objective_records.PUSH, wide, button(8, left)),
        (objective_records.PUSH, "Right again", button(9, right)),
        (objective_records.TEXT, "This text finds no room beside them.", 0),
        (objective_records.PUSH, "Left of nothing", button(10, left)),
    )
    return [
        PageElement(page, kind, text, reference, first_order + place)
        for place, (kind, text, reference) in enumerate(contents)
    ]


# The story book in `SAVE`. The pages, and the elements of one, do not stand in the order of
# their numbers. Goal 2 was removed.
STORY_PAGES = Records(
    goals={
        0: Goal(EVERYONE, "An open goal"),
        1: Goal(EVERYONE, "A goal that is done", progress="all", completed=True),
        3: Goal(EVERYONE, "The last goal"),
    },
    pages=[
        Page(
            0,
            "The company's own page, whose title makes a book wider",
            5,
            729243,
        ),
        Page(EVERYONE, "", 2, 729243),
        Page(EVERYONE, "Every element", 1, objective_records.NO_DATE),
        Page(EVERYONE, "Floating buttons", 3, 729243),
    ],
    elements=[
        PageElement(
            2,
            objective_records.CHOOSE_TILE,
            "Choose a tile",
            objective_records.button(4, cursor=objective_records.DEMOLISH),
            7,
        ),
        PageElement(
            2, objective_records.TEXT, "A text of " + "very " * 40 + "many words", 0, 1
        ),
        PageElement(2, objective_records.LOCATION, "A place", 40 * 128 + 40, 2),
        PageElement(2, objective_records.GOAL, "", 0, 3),
        PageElement(2, objective_records.GOAL, "", 1, 4),
        PageElement(2, objective_records.GOAL, "", 2, 5),
        PageElement(2, objective_records.PUSH, "Push", objective_records.button(3), 6),
        PageElement(
            2,
            objective_records.CHOOSE_VEHICLE,
            "Choose a train",
            objective_records.button(
                2,
                cursor=objective_records.CLONE_TRAIN,
                vehicle=objective_records.TRAIN,
            ),
            8,
        ),
        PageElement(
            2, objective_records.TEXT, "The last " + "very " * 60 + "long text", 0, 9
        ),
        PageElement(1, objective_records.TEXT, "This page has no title.", 0, 10),
        *floats(3, 11),
    ],
)


# The window that builds objects, opened by a key and with every object of `drawn_industries.py`.
PICKER_KEY = {
    **CLEAR_CONSOLE,
    "hotkeys.cfg": "[buildobject]\nfocus_filter_box = F,GLOBAL+J\n",
}


def vehicle_fields(kind: str, **changes: int) -> dict[str, int]:
    """Fields of a vehicle of a type, by their paths in the save."""
    return {f"{kind}[0]/common[0]/{name}": value for name, value in changes.items()}


def played_by(
    company: int, names: Mapping[int, str] | None = None
) -> Callable[[Path], Path]:
    """The save, paused, with a player in place of the script of a company, commands that work
    while it is paused, and names for some vehicles."""

    def change(save: Path) -> Path:
        target = save.with_name("played.sav")
        changes = {
            "PLYR": {company: {"is_ai": 0}},
            "DATE": {0: {"pause_mode": 1}},
            "PATS": {0: {"construction.command_pause_level": 3}},
        }
        core.patch(save, target, changes)
        data = core.set_ai_slots(target.read_bytes(), {company: savegame.EMPTY_AI})
        if names:
            data = savegame.set_texts(data, "VEHS", "/common[0]/name", names)
        target.write_bytes(data)
        return target

    return change


def _low_cash_road_toolbar_save(save: Path) -> Path:
    """Give Company 0 enough cash for gui-road-toolbar's builds plus 500 for partial drag removal."""
    target = save.with_name("road-toolbar-low-cash.sav")
    core.patch(save, target, {"PLYR": {0: {"money": 72_368}}})
    return target


def _takeover_rail_save(save: Path) -> Path:
    """`world-busy-grown.sav` paused with human Companies 0 and 3 (AI slots cleared), raised
    vehicle caps, and AI Companies 1 and 2 ready for hostile takeover into Company 0."""
    target = save.with_name("takeover-rail.sav")
    changes: dict[str, dict[int, dict[str, Any]]] = {
        "DATE": {0: {"pause_mode": 1}},
        "PATS": {
            0: {
                **PAUSED_WORK,
                "difficulty.max_no_competitors": 0,
                "economy.infrastructure_maintenance": 1,
                "vehicle.max_trains": 5000,
                "vehicle.max_roadveh": 5000,
                "vehicle.max_aircraft": 5000,
                "vehicle.max_ships": 5000,
            }
        },
        "PLYR": {
            0: {"is_ai": 0, "money": 500_000_000},
            3: {"is_ai": 0},
        },
    }
    core.patch(save, target, changes)
    data = core.set_ai_slots(
        target.read_bytes(), {0: savegame.EMPTY_AI, 3: savegame.EMPTY_AI}
    )
    target.write_bytes(data)
    return target


def _bankrupt_water_save(save: Path) -> Path:
    """`water-structures.sav` paused 4 ticks before 1955-06-01 with human Companies 0 and 1,
    Company 1 insolvent at month 9 but holding 50,000 cash to build a road waypoint and bought land."""
    target = save.with_name("bankrupt-water.sav")
    date = core.rows(save, "DATE")[0]
    changes: dict[str, dict[int, dict[str, Any]]] = {
        "DATE": {
            0: {
                "date": date["date"] + 6,
                "economy_date": date["economy_date"] + 6,
                "date_fract": 70,
                "economy_date_fract": 70,
                "days_since_last_month": 30,
                "pause_mode": 1,
            }
        },
        "VIEW": {0: {"zoom": 2}},
        "LGRJ": {
            i: {"join_date": v["join_date"] + 365}
            for i, v in core.rows(save, "LGRJ").items()
        },
        "PATS": {
            0: {
                **PAUSED_WORK,
                "difficulty.max_no_competitors": 0,
                "economy.infrastructure_maintenance": 1,
            }
        },
        "PLYR": {
            1: {
                "money": 50_000,
                "current_loan": 5_000_000,
                "max_loan": 300_000,
                "months_of_bankruptcy": 9,
                "is_ai": 0,
            }
        },
        "INDY": {
            0: {"founder": 1, "exclusive_supplier": 1, "exclusive_consumer": 1},
            1: {"exclusive_supplier": 1},
        },
    }
    core.patch(save, target, changes, ai="human")
    return target


def replacing(
    rules: tuple[tuple[int, int], ...],
    change: Callable[[Path], Path] | None = None,
    groups: Mapping[int, str] | None = None,
) -> Callable[[Path], Path]:
    """The save after another change, in which the first company replaces models of vehicles by
    others, in all groups, and by nothing else, and some groups have another name."""

    def changed(save: Path) -> Path:
        target = save.with_name("replacing.sav")
        # A saved link is an index plus one.
        first = {"PLYR": {0: {"settings[0]/engine_renew_list": 1}}}
        core.patch(change(save) if change else save, target, first)
        header = cast(
            list[savegame.Field],
            savegame.parse_save(target.read_bytes())["ERNW"]["header"],
        )
        all_vehicles = 0xFFFD  # ALL_GROUP.
        elements = {
            number: struct.pack(
                ">HHIHB", *rule, (number + 2) % (len(rules) + 1), all_vehicles, 0
            )
            for number, rule in enumerate(rules)
        }
        data = savegame.set_elements(target.read_bytes(), "ERNW", header, elements)
        target.write_bytes(savegame.set_texts(data, "GRPS", "name", groups or {}))
        return target

    return changed


# The orders of a list of vehicles, and of one of groups that share orders, as their menus have
# them, and the two buttons above the list that open other menus.
VEHICLE_ORDERS = (
    *("number", "name", "age", "profit this year", "profit last year", "capacity"),
    *("reliability", "speed", "model", "value", "length", "life time", "delay"),
)
GROUP_ORDERS = (
    *("number of vehicles", "total profit this year", "total profit last year"),
    *("average profit this year", "average profit last year"),
)
GROUPING, CARGO_FILTER, MANAGE = (155, 44), (288, 56), (243, 249)
# Differences of profits and of values that are multiples of 2**32, some delays, and a line of
# lorries with two cargoes.
VEHICLE_EXTREMES: dict[str, dict[int, dict[str, Any]]] = {
    "VEHS": {
        178: vehicle_fields("roadveh", lateness_counter=500),
        350: vehicle_fields("roadveh", profit_this_year=2**48, value=2**40),
        211: vehicle_fields(
            "roadveh", profit_last_year=-(2**48), lateness_counter=-300
        ),
        352: vehicle_fields("roadveh", lateness_counter=100_000),
        # It shares orders with five that carry wheat, and it is to carry paper.
        471: vehicle_fields("roadveh", cargo_type=9),
    }
}


STOPPED = 1 << 1  # VehState::Stopped.
LOST, STUCK = 1 << 7, 1 << 8  # VehicleFlag::PathfinderLost, VehicleRailFlag::Stuck.
# OrderType; the bits above it are not shown.
NO_ORDER, TO_DEPOT, LEAVING = 0, 2, 4
# OrderDepotActionFlag, above the three bits that say why a vehicle goes to a depot.
HALT, UNBUNCH = 1 << 3, 1 << 5
NOWHERE = 0xFFFF


def order(kind: int, to: int, flags: int = 0) -> dict[str, int]:
    """The fields of a vehicle's current order."""
    names = ("type", "dest", "flags")
    return {
        f"current_order.{name}": value
        for name, value in zip(names, (kind, to, flags), strict=True)
    }


def state(kind: str, own: int | None = None, **fields: int) -> dict[str, int]:
    """Fields that all vehicles have, and the flags that only those of a type have."""
    flags = {} if own is None else {f"{kind}[0]/flags": own}
    return {**vehicle_fields(kind, **fields), **flags}


# One vehicle in each state that its window has a text for.
VEHICLE_STATES: dict[str, dict[int, dict[str, Any]]] = {
    **PAUSED,
    "VEHS": {
        5: state("train", own=STUCK),
        37: state("train", own=STUCK),
        43: state("train", vehstatus=8 | STOPPED),
        # The first bus of its model has crashed (`newgrf_drawing.py`).
        6: state("roadveh", breakdown_ctr=1),
        69: state("roadveh", vehstatus=8 | STOPPED),
        41: state("roadveh", vehicle_flags=LOST),
        90: state("roadveh", **order(LEAVING, 12)),
        71: state("roadveh", vehicle_flags=LOST, **order(TO_DEPOT, 8, HALT)),
        72: state("roadveh", vehicle_flags=LOST, **order(TO_DEPOT, 8)),
        88: state("roadveh", vehicle_flags=LOST, **order(TO_DEPOT, 8, UNBUNCH)),
        85: state("roadveh", **order(TO_DEPOT, 8, UNBUNCH)),
        22: state("roadveh", orders=0, **order(NO_ORDER, 0)),
        18: state("roadveh", **order(NO_ORDER, 0)),
        87: state("roadveh", **order(TO_DEPOT, NOWHERE)),
        70: state("ship", vehicle_flags=LOST),
        57: state("aircraft", own=1),  # VAF_DEST_TOO_FAR.
        30: state("aircraft", **order(LEAVING, 15)),
        28: state("aircraft", orders=0, **order(LEAVING, 15)),
    },
}


def vehicle_window(state: str, vehicles: str, row: int, scroll: int = 0) -> Step:
    """Close every window, and open that of a vehicle by its place in the list of its type, which
    a function key opens, after notches of the wheel."""
    return together(
        f"open the window of {state}",
        key("", "shift+delete"),
        key("", vehicles),
        *([wheel("", 480, 100, -scroll)] if scroll else []),
        click("", 480, 80 + (36 if vehicles in ("shift+f1", "shift+f2") else 48) * row),
    )


def over_state(state: str, y: int = 369) -> Step:
    """Move the mouse onto the text about the vehicle of the last window."""
    return move(f"rest over the text of {state}", 111, y)


def view_buttons(vehicle: str, vehicles: str, top: int) -> tuple[Step, ...]:
    """Open the first vehicle of a type, whose window begins at a height, and press each button
    that a vehicle on its way has, but for those that only trains have."""
    title, depot, turn, orders, details, status = (
        top + down for down in (8, 25, 43, 61, 79, 113)
    )
    window = f"{vehicle} window"
    return (
        vehicle_window(f"the first {vehicle}", vehicles, 0),
        click(f"{window}: scroll to the {vehicle}", 203, title),
        click(f"{window}: send it to a depot", 241, depot),
        click(f"{window}: send it for servicing", 241, depot, ctrl=True),
        click(f"{window}: scroll to where it goes", 229, status),
        *(
            (click(f"{window}: turn it round", 241, turn),)
            if vehicle == "lorry"
            else (unseen(click(f"{window}: no refit on its way", 241, turn)),)
        ),
        click(f"{window}: stop the {vehicle}", 111, status),
        click(f"{window}: start it", 111, status),
        together(
            f"{window}: rename it",
            *(click("", 19, title), text("", "Flyer"), key("", "return")),
        ),
        together(
            f"{window}: open the orders, and move them away",
            *(click("", 241, orders), drag("", (206, top + 22), (400, 430))),
        ),
        together(
            f"{window}: open the details, in place of them, and move them away",
            *(click("", 241, details), drag("", (206, top + 22), (400, 430))),
        ),
        click(f"{window}: open its group", 241, details, ctrl=True),
        together(
            f"{window}: open the timetable, and move it away",
            click("", 241, orders, ctrl=True),
            drag("", (206, top + 22), (400, 430)),
        ),
        click(f"{window}: another view of the {vehicle}", 203, title, ctrl=True),
        together(
            f"{window}: another view of where it goes, beside that",
            *(click("", 8, 30), click("", 229, status, ctrl=True)),
        ),
    )


def bought_and_cloned(
    vehicle: str,
    depot: tuple[int, int],
    button: tuple[int, int],
    engine: tuple[int, int],
    clone: tuple[int, int],
) -> tuple[Step, ...]:
    """Buy a vehicle in the depot on a tile, with the places of the button that opens what the
    depot sells and of an engine, and clone it by a button of its own window."""
    return (
        at_tile(
            together(
                f"{vehicle}: buy one",
                *(key("", "shift+delete"), click("", 320, 240)),
                *(click("", *button), double_click("", *engine)),
            ),
            *depot,
        ),
        click(f"{vehicle} window: clone it, whose window opens", *clone),
        click(f"{vehicle} window: clone it with shared orders", *clone, ctrl=True),
    )


# Groups of lorries within others, some of them protected from replacement, beside which each
# group keeps its wagon removal.
GROUP_TREE: dict[str, dict[int, dict[str, Any]]] = {
    "GRPS": {
        12: {"parent": 3},
        14: {"parent": 3, "flags": 3},
        15: {"parent": 14},
        49: {"parent": 14, "flags": 3},
        55: {"parent": 15},
        56: {"flags": 3},
    }
}


def sort_vehicles(order: str, place: int, menu: int = 155, turn: int = 36) -> Step:
    """Choose an order of a list of vehicles in the corner, and then turn it round. The menu of
    orders and the button beside it have their middles at `menu` and `turn`."""
    return together(
        f"vehicle list: sort by {order}, up and down",
        choose("", (menu, 56), 68 + 10 * place),
        click("", turn, 56),
    )


def group_by_orders(
    vehicles: str,
    down: int = 0,
    columns: tuple[int, int] = (155, 288),
    cargo: int = 68,
) -> Step:
    """Group a list by shared orders, and sort it by a key that differs between the groups. No
    vehicle is shown until then: groups that tie stand in the order of their addresses. The list
    lies `down` below the toolbar, and its two columns of menus have their middles at `columns`,
    and `cargo` is the cargo filter entry chosen once sorted (default: all cargo types)."""
    orders, cargoes = columns
    return together(
        f"{vehicles}: group by shared orders, sorted by the profit this year",
        *(
            choose("", (x, down + button), down + entry)
            for x, button, entry in (
                (cargoes, 56, 88),
                (orders, 44, 66),
                (orders, 56, 78),
                (cargoes, 56, cargo),
            )
        ),
    )


def new_group(name: str) -> Step:
    """Create a group in the corner's window, inside the selected one, and name it."""
    return together(
        f"groups: create {name!r}",
        click("", 11, 245),
        text("", name),
        key("", "return"),
    )


def with_industry_text(save: Path) -> Path:
    """The save after a game script has given its refinery a text."""
    said = "A text of the script, which is so long that it takes more than one line"
    target = save.with_name("industry-text.sav")
    target.write_bytes(savegame.set_texts(save.read_bytes(), "INDY", "text", {4: said}))
    return target


def last_of_august(save: Path) -> Path:
    """`SAVE`, paused, on 31 August instead of 7 August."""
    target = save.with_name("last-of-august.sav")
    core.patch(save, target, at_months_end(save, 24, 30))
    return target


# The signals of either kind in the signal window, with the middle of each button.
SIGNALS = {
    **{"normal": 296, "entry": 318, "exit": 340, "combined": 362},
    **{"path": 388, "one-way path": 410},
}


def sort_bridges(order: str, place: int) -> Step:
    """Choose an order of the first list of bridges, by its place in the menu."""
    return drag(f"bridges: sort by {order}", (502, 197), (502, 209 + 10 * place))


# The orders of the directory of industries, as its menu has them.
DIRECTORY_ORDERS = ("name", "type", "production", "transported")
# The cargoes in its menus.
DIRECTORY_CARGOES = (
    *("all", "none", "passengers", "mail", "coal", "goods", "grain", "iron ore"),
    *("livestock", "oil", "steel", "valuables", "wood"),
)
# What some industries of `COMPANIES_SAVE` transported in the last month, of what they produced:
# two farms with an equal share by other cargoes, and mines with equal ones.
TRANSPORTED: dict[int, dict[str, int]] = {
    **{mine: {"produced[0]/history[1]/transported": 60} for mine in (15, 16, 17, 20)},
    45: {"produced[0]/history[1]/transported": 36},
    46: {"produced[1]/history[1]/transported": 20},
    50: {
        "produced[0]/history[1]/transported": 117,
        "produced[1]/history[1]/transported": 45,
    },
}


def filter_directory(what: str, cargo: str) -> Step:
    """Show the industries that accept or produce a cargo."""
    x, y = (
        {"accept": 112, "produce": 337}[what],
        68 + 10 * DIRECTORY_CARGOES.index(cargo),
    )
    return drag(f"directory: those that {what} {cargo}", (x, 56), (x, y))


def not_allowed(corrected_by: str, *steps: Step) -> tuple[Step, Step]:
    """Give the original's station one track and a length of five, which a station of the
    first-party file does not allow, and choose that one in a way that corrects both."""
    size = click("", 67, 64), click("", 29, 214), click("", 89, 239)
    return (
        together("station picker: one track of length five", *size),
        together(f"station picker: a size corrected by {corrected_by}", *steps),
    )


def electrified(save: Path) -> Path:
    """The save with all its plain track electrified, so that the rail type most in use is
    neither the first nor the last one."""
    data = savegame.uncompressed(save.read_bytes())
    chunks = dict(savegame.iter_chunks(data))
    types, extra = (bytes(chunks[name]["raw"]) for name in ("MAPT", "MAP8"))
    changed = bytearray(extra)
    for tile, kind in enumerate(types):
        if kind >> 4 == 1:  # MP_RAILWAY.
            changed[2 * tile + 1] = (
                extra[2 * tile + 1] & ~0x3F | 1
            )  # RAILTYPE_ELECTRIC.
    target = save.with_name("electrified.sav")
    target.write_bytes(savegame.set_map_arrays(data, {"MAP8": bytes(changed)}))
    return target


# Cursors of every kind, at `LATER_SAVE` while it is still paused.
CURSORS = (
    key("open the aircraft list", "shift+f4"),
    # Its cursor has two sprites, as the rotor is one of its own; that of a dragged
    # wagon has one, however long the train is.
    drag("aircraft list: drag a helicopter away", (320, 85), (500, 400)),
    drag("aircraft list: drag another to the edge", (320, 133), (638, 350)),
    key("close the aircraft list", "delete"),
    key("open the rail toolbar", "shift+f7"),
    click("rail toolbar: choose the demolition", 408, 49),
    move("main view: move there with the demolition", 300, 200),
    pause("the cursor of the demolition changes", 60),
    click("main toolbar: end the pause", 10, 11),
    click("rail toolbar: choose the depot", 432, 49),
    click("main view: build a depot", 440, 320),
    key("rail toolbar: choose nothing", "escape"),
    click("main view: open the depot", 440, 320),
    click("depot: open the new vehicles", 355, 198),
    click("new vehicles: choose the mail van", 130, 154),
    click("new vehicles: buy one", 60, 271),
    click("new vehicles: buy another", 60, 271),
    click("new vehicles: choose the engine", 130, 120),
    click("new vehicles: buy it", 60, 271),
    drag("depot: take a van out of the train", (375, 82), (375, 120)),
)


# With `CLEAR_CONSOLE`, once the game goes on.
WATER = at_tile(pause("main view: the water moves", 40), 50, 120)

GRAPHICS_OPTIONS = (
    menu("settings"),
    click("settings menu: open the game options", 80, 28),
    click("game options: turn to graphics", 240, 81),
)


def at_title(
    listeners: Mapping[str, int],
    *steps: Step,
    steps_factory: Callable[[], tuple[Step, ...]] | None = None,
    settings: Mapping[str, Mapping[str, int | bool | str]] | None = None,
    sends: tuple[str, ...] = (),
) -> Script:
    """A script over the network, with the ports on which its peers listen. It begins at the
    title screen, whose map is empty without the title game, so that nothing in it moves."""
    listen = tuple(f"listen {name} {port}" for name, port in listeners.items())
    first = unseen(Step("the peers listen", "listen", (), listen, 1))
    script_steps: Sequence[Step] = (
        LazySteps(lambda: (first, *steps, *steps_factory()))
        if steps_factory is not None
        else (first, *steps)
    )
    given = {"network": {}, **(settings or {})}
    return Script(
        "32bpp-optimized",
        script_steps,
        settings={
            **given,
            "network": {"participate_survey": "no", **given["network"]},
        },
        loads=False,
        saveless=True,
        networked=True,
        sends=sends,
        without=("baseset/opntitle.dat",),
    )


def add_server(what: str, port: int, *answer: bytes) -> Step:
    """Add a server by its address, in place of the last address, and let it answer the question
    that the game asks it at once; without an answer nothing listens there."""
    step = together(
        f"add a server that {what}",
        click("", 397, 450),
        key("", "ctrl+u"),
        text("", f"127.0.0.1:{port}"),
        key("", "return"),
    )
    if answer:
        step = played(step, serve(str(port), *answer))
    return replace(step, wait=10)


def type_in(label: str, button: tuple[int, int], typed: str) -> Step:
    """Press a button that asks for a text, and answer in place of the text that it offers."""
    return together(
        label,
        click("", *button),
        key("", "ctrl+u"),
        text("", typed),
        key("", "return"),
    )


def type_password(label: str, password: str) -> Step:
    return together(label, text("", password), key("", "return"))


def _tar_gz(entries: Mapping[str, bytes]) -> bytes:
    """Pack project-authored fixture files into a deterministic `.tar.gz`."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w", format=tarfile.USTAR_FORMAT) as tar:
        for name, data in entries.items():
            member = tarfile.TarInfo(name)
            member.size = len(data)
            tar.addfile(member, io.BytesIO(data))
    return gzip.compress(buffer.getvalue(), mtime=0)


CONTENT_DEMO_AI = content_protocol.script("AI", "DemoAI", "DMAI")
CONTENT_DEMO_AI_FILES: dict[str, str | bytes] = {
    "ai/DemoAI/info.nut": CONTENT_DEMO_AI["info.nut"],
    "ai/DemoAI/main.nut": CONTENT_DEMO_AI["main.nut"],
    "ai/DemoAI/readme.txt": "DemoAI Readme\nInstalled AI textfile.\n",
    "ai/DemoAI/changelog.txt": "v1.0 Initial release.\n",
    "ai/DemoAI/license.txt": "GPLv2\n",
}
CONTENT_SCENARIO_DATA = b"OpenTTD-Rust Alpine Pass scenario fixture\n"
CONTENT_NEWGRF_DATA = newgrf_settings.make_grf(
    b"BRG1", b"Bridge Set", b"Stone and steel bridges."
)
CONTENT_DOWNLOAD_A = _tar_gz(
    {
        "alpine/alpine.scn": CONTENT_SCENARIO_DATA,
        "alpine/alpine.scn.id": b"4004\n",
    }
)
CONTENT_DOWNLOAD_B = _tar_gz({"bridges/bridges.grf": CONTENT_NEWGRF_DATA})
CONTENT_LIST_INFO: tuple[bytes, ...] = (
    content_protocol.info(
        content_protocol.AI,
        1,
        1024,
        b"DemoAI",
        version=b"1.0",
        url=b"https://example.invalid/demoai",
        desc=b"Installed AI with textfiles.",
        uid=int.from_bytes(b"DMAI", "little"),
        md5=content_protocol.nut_checksum(CONTENT_DEMO_AI),
        tags=(b"ai", b"local"),
    ),
    content_protocol.info(
        content_protocol.SOUNDS,
        2,
        2048,
        b"NullSoundPlus",
        version=b"2.0",
        desc=b"Upgrade for Null sound set.",
        uid=content_protocol.NULL_SOUNDS,
        md5=b"\x22" * 16,
        tags=(b"sound",),
    ),
    content_protocol.info(
        content_protocol.AI,
        3,
        1536,
        b"DemoAI",
        version=b"2.0",
        desc=b"Newer DemoAI release.",
        uid=int.from_bytes(b"DMAI", "little"),
        md5=b"\x33" * 16,
        tags=(b"ai", b"upgrade"),
    ),
    content_protocol.info(
        content_protocol.SCENARIO,
        4,
        len(CONTENT_DOWNLOAD_A),
        b"Alpine Pass",
        version=b"1.2",
        url=b"https://example.invalid/alpine",
        desc=b"Mountain valley map.",
        uid=4004,
        md5=hashlib.md5(CONTENT_SCENARIO_DATA, usedforsecurity=False).digest(),
        deps=(5,),
        tags=(b"rail", b"mountain"),
    ),
    content_protocol.info(
        content_protocol.NEWGRF,
        5,
        len(CONTENT_DOWNLOAD_B),
        b"Bridge Set",
        version=b"1.0",
        desc=b"Stone and steel bridges.",
        uid=int.from_bytes(b"BRG1", "big"),
        md5=newgrf_drawing.md5sum(CONTENT_NEWGRF_DATA),
        tags=(b"bridge",),
    ),
    content_protocol.info(
        content_protocol.NEWGRF,
        6,
        1200,
        b"Track Pack",
        version=b"2",
        uid=0x54524B02,
        md5=b"\x66" * 16,
        tags=(b"rail",),
    ),
    content_protocol.info(
        content_protocol.NEWGRF,
        7,
        1400,
        b"Track Pack",
        version=b"10",
        uid=0x54524B0A,
        md5=b"\x77" * 16,
        tags=(b"rail",),
    ),
    content_protocol.info(
        content_protocol.NEWGRF,
        8,
        800,
        b"track pack",
        version=b"3",
        uid=0x54524B03,
        md5=b"\x88" * 16,
        tags=(b"rail",),
    ),
    content_protocol.info(
        content_protocol.BASE_GRAPHICS,
        9,
        5000,
        b"ClassicGFX",
        version=b"1.0",
        uid=0x43474658,
        md5=b"\x99" * 16,
    ),
    content_protocol.info(
        content_protocol.MUSIC,
        10,
        3200,
        b"SynthTunes",
        version=b"1.1",
        uid=0x53594E54,
        md5=b"\xaa" * 16,
    ),
    content_protocol.info(
        content_protocol.AI_LIBRARY,
        11,
        600,
        b"PathLib",
        version=b"4",
        uid=0x50415448,
        md5=b"\xbb" * 16,
    ),
    content_protocol.info(
        content_protocol.GAME,
        12,
        900,
        b"CityBuilder",
        version=b"2.1",
        uid=0x43495459,
        md5=b"\xcc" * 16,
    ),
    content_protocol.info(
        content_protocol.GAME_LIBRARY,
        13,
        450,
        b"UtilGS",
        version=b"1.0",
        uid=0x5554494C,
        md5=b"\xdd" * 16,
    ),
    content_protocol.info(
        content_protocol.HEIGHTMAP,
        14,
        2100,
        b"FjordMap",
        version=b"1.0",
        uid=4014,
        md5=b"\xee" * 16,
        tags=(b"water",),
    ),
)
CONTENT_RTL_INFO: tuple[bytes, ...] = CONTENT_LIST_INFO[:5]
CONTENT_MISSING_ROWS: tuple[savegame.NewGRFRow, ...] = (
    savegame.NewGRFRow("missing1.grf", b"CM01", b"\x11" * 16),
    savegame.NewGRFRow("missing2.grf", b"CM02", b"\x22" * 16),
)
CONTENT_MISSING_BASE_INFO: tuple[bytes, ...] = (
    content_protocol.info(
        content_protocol.BASE_GRAPHICS,
        1,
        4096,
        b"FancyGFX",
        version=b"1.0",
        desc=b"Base graphics with NewGRF dependency.",
        uid=int.from_bytes(b"FGFX", "little"),
        md5=b"\x31" * 16,
        deps=(2,),
    ),
    content_protocol.info(
        content_protocol.NEWGRF,
        2,
        1024,
        b"ExtraBridges",
        version=b"1.0",
        desc=b"Dependency hidden until parent is selected.",
        uid=int.from_bytes(b"EBRG", "big"),
        md5=b"\x32" * 16,
    ),
)
CONTENT_MISSING_FOUND_INFO: bytes = content_protocol.info(
    content_protocol.NEWGRF,
    10,
    512,
    b"Found Missing",
    version=b"1.0",
    desc=b"Matches missing1.grf.",
    uid=int.from_bytes(b"CM01", "big"),
    md5=b"\x11" * 16,
)


def by_relay(label: str, token: str, button: int = 575) -> Step:
    """Refresh the chosen server, or join it, for which the Game Coordinator has only a relay."""
    return played(
        click(label, button, 430),
        serve("gc", gui_network.connecting(token, "+RELAY"), gui_network.relay(token)),
    )


def downloading(server: gui_network.Admission) -> tuple[Step, Step]:
    """The server sends a part of a map, and only then says how large it is."""
    parts = (
        server.packet(gui_network.SERVER_MAP_BEGIN, bytes(4)),
        server.packet(gui_network.SERVER_MAP_DATA, bytes(3000)),
    )
    size = server.packet(gui_network.SERVER_MAP_SIZE, gui_network.u32(10000))
    return (
        answers(
            "server: a part of the map, of unknown size",
            serve("server", *parts, idle=True),
        ),
        answers("server: the size of the map", serve("server", size, idle=True)),
    )


def join_peer(
    name: str,
    player: gui_network.Player,
    display: str,
    company: int = gui_network.COMPANY_SPECTATOR,
) -> Step:
    """Connect a scripted player to the game's server and advance it to `STATUS_PRE_ACTIVE`."""
    return together(
        f"player {display!r} joins",
        answers("", f"join {name}", after=1),
        answers("", serve(name, player.join(), idle=True), after=6),
        answers("", serve(name, player.auth_response()), after=6),
        answers("", serve(name, player.identify(display, company)), after=6),
        answers("", serve(name, player.get_map()), after=6),
        answers("", serve(name, player.map_ok()), after=10),
    )


def guest_companies_map() -> bytes:
    """`COMPANIES_SAVE`, paused, with company 0 human, company 1 AI, and both allowing the guest."""
    key = gui_network.Admission.GUEST_KEY
    with tempfile.TemporaryDirectory() as folder:
        patched = Path(folder) / "patched.sav"
        packed = Path(folder) / "packed.sav"
        core.patch(
            COMPANIES_SAVE,
            patched,
            {
                "DATE": {0: {"pause_mode": 1}},
                "PLYR": {0: {"is_ai": 0}, 1: {"is_ai": 1}},
            },
        )
        data = savegame.set_allow_list(patched.read_bytes(), {0: (key,), 1: (key,)})
        savegame.compress_ottx(data, packed)
        return packed.read_bytes()


def enter_guest_game(
    server: gui_network.Admission,
    compressed: bytes,
    clients: tuple[tuple[int, int, str, str], ...],
    server_name: str = "Peer server",
    max_companies: int = 15,
) -> tuple[Step, ...]:
    """From the title screen, join `server` on port 4001, load `compressed`, and enter the game."""
    welcome = server.welcome(2)
    infos = b"".join(server.client_info(*entry) for entry in clients)
    rounds = server.map_rounds(compressed)
    first_frame = server.frame(0, 0, token=1)
    config = server.config_update(max_companies, server_name)
    transfer = [
        answers("server: map part 1", serve("server", rounds[0]), after=6),
        *(
            answers(
                f"server: map part {index}",
                serve("server", chunk, idle=True),
                after=4,
            )
            for index, chunk in enumerate(rounds[1:], 2)
        ),
    ]
    return (
        played(
            click("title menu: open the server list", 319, 244),
            serve("server", JOINABLE.answer()),
        ),
        played(
            click("list: join the server", 465, 430),
            serve("server", server.ask()),
        ),
        unseen(answers("server: admit", serve("server", server.admit()), after=6)),
        unseen(
            answers(
                "server: welcome and initial clients",
                serve("server", welcome, infos),
                after=6,
            )
        ),
        *transfer,
        answers(
            "server: first frame and configuration",
            serve("server", first_frame, config),
            after=20,
        ),
    )


def guest_chat_steps(
    server: gui_network.Admission,
    compressed: bytes,
) -> tuple[Step, ...]:
    """Steps for `gui-chat`: four chat keys, sending, Tab completion, colours/wrap/expiry,
    scroll/drag/cursor/full-console, newspaper moving up and down, and interface scale."""
    welcome = server.welcome(2)
    infos = b"".join(
        (
            server.client_info(1, gui_network.COMPANY_SPECTATOR, "ServerHost"),
            server.client_info(2, 0, "Guest", server.GUEST_KEY),
            server.client_info(3, 0, "Paddler"),
            server.client_info(4, gui_network.COMPANY_SPECTATOR, "Padton"),
        )
    )
    rounds = server.map_rounds(compressed)
    enter = (
        played(
            click("title menu: open the server list", 319, 244),
            serve("server", JOINABLE.answer()),
        ),
        played(
            click("list: join the server", 465, 430),
            serve("server", server.ask()),
        ),
        unseen(answers("server: admit", serve("server", server.admit()), after=6)),
        unseen(
            answers(
                "server: welcome and initial clients",
                serve("server", welcome, infos),
                after=6,
            )
        ),
        answers("server: map part 1", serve("server", rounds[0]), after=6),
        *(
            answers(
                f"server: map part {index}",
                serve("server", chunk, idle=True),
                after=4,
            )
            for index, chunk in enumerate(rounds[1:], 2)
        ),
        answers(
            "server: enter company 0",
            serve(
                "server",
                server.move(2, 0),
                server.frame(0, 0, token=1),
                server.config_update(15, "Chat server"),
            ),
            after=20,
        ),
    )
    move_teammate = (
        server.client_info(3, gui_network.COMPANY_SPECTATOR, "Paddler"),
        server.frame(0, 0),
    )
    keepalive_tab = server.frame(0, 0)
    lines_batch = (
        server.frame(0, 0),
        server.chat(gui_network.ACTION_CHAT, 1, "Public line from host"),
        server.chat(gui_network.ACTION_CHAT_COMPANY, 2, "Company chat line"),
        server.chat(gui_network.ACTION_SERVER_MESSAGE, 1, "Server notice line"),
        server.external_chat("IRC", 12, "Bot", "White external message"),
        server.external_chat(
            "IRC",
            14,
            "Bot",
            "A long yellow external chat message that wraps onto more than one line inside the box",
        ),
        server.external_chat("IRC", 10, "Bot", "Sixth line pushes the first one off"),
    )
    keepalive_expire = server.frame(0, 0)
    fresh_batch = (
        server.frame(0, 0),
        server.chat(gui_network.ACTION_CHAT, 4, "Fresh line over the map"),
        server.external_chat("IRC", 13, "Relay", "Second fresh line for undraw"),
    )
    keepalive_console = server.frame(0, 0)
    news_packet = server.custom_news("Railway newspaper headline for chat test!", 1)
    news_frame = server.frame(1, 1)
    scale_batch = (
        server.frame(1, 1),
        server.chat(gui_network.ACTION_CHAT, 1, "Line before interface scale change"),
        server.external_chat("IRC", 14, "Bot", "Second line shown while rescaling"),
    )
    return (
        *enter,
        together(
            "chat: send company chat to spectators (nonzero destination) from client list",
            click("", 198, 177),
            text("", "Hello team"),
            key("", "return"),
        ),
        key("close the client list", "delete"),
        # Four chat keys while Guest has a team member (Client 3 in Company 0).
        together(
            "chat keys with a team member: Return opens team chat",
            key("", "return"),
            key("", "escape"),
        ),
        together(
            "chat keys with a team member: Shift, Ctrl, Ctrl+Shift",
            key("", "shift+return"),
            key("", "escape"),
            key("", "ctrl+return"),
            key("", "escape"),
            key("", "ctrl+shift+return"),
            key("", "escape"),
        ),
        # Move teammate out of Company 0: Return opens All chat; Ctrl and Ctrl+Shift still open
        # Company and Server chat for a lone player.
        unseen(
            answers(
                "server: teammate moves to spectators",
                serve("server", *move_teammate, idle=True),
            )
        ),
        together(
            "Ctrl+Return without a team member opens company chat",
            key("", "ctrl+return"),
            key("", "escape"),
        ),
        together(
            "Ctrl+Shift+Return without a team member opens server chat",
            key("", "ctrl+shift+return"),
            key("", "escape"),
        ),
        key("Return without a team member opens All chat", "return"),
        together(
            "chat: send by the Send button",
            text("", "Hello button"),
            click("", 609, 461),
        ),
        together(
            "chat: send by Return",
            key("", "shift+return"),
            text("", "Hello return"),
            key("", "return"),
        ),
        together(
            "chat: sending empty text sends nothing",
            key("", "shift+return"),
            key("", "return"),
        ),
        played(
            together(
                "chat: cancel with close button sends nothing",
                key("", "shift+return"),
                text("", "Not sent"),
                click("", 6, 461),
            ),
            serve("server", keepalive_tab, idle=True),
            after=1,
        ),
        # Tab completion: clients before towns, start of line `: `, after word ` `, wrap, reset.
        key("chat: open for Tab completion", "shift+return"),
        text("chat: type prefix matching players and town", "Pad"),
        key("chat: Tab completes first player with colon", "tab"),
        key("chat: Tab completes second player", "tab"),
        key("chat: Tab completes town after players", "tab"),
        key("chat: Tab wraps back to initial text", "tab"),
        key("chat: Tab cycles back to first player", "tab"),
        together(
            "chat: after a word, Tab appends space and typing resets",
            key("", "ctrl+u"),
            text("", "hi Pad"),
            key("", "tab"),
            text("", "x"),
            key("", "tab"),
        ),
        key("chat: close after Tab completion", "escape"),
        # Coloured, wrapped, overflowing lines; expiry; reappear when chat window opens.
        answers(
            "server: six coloured and wrapped chat lines",
            serve("server", *lines_batch, idle=True),
        ),
        answers(
            "wait until chat lines expire",
            serve("server", keepalive_expire, idle=True),
            after=200,
        ),
        key("chat: open window brings expired lines back", "shift+return"),
        key("chat: close window hides expired lines again", "escape"),
        # Over scrolling view, window dragged across it, cursor on it, full-screen console.
        answers(
            "server: fresh lines over the map",
            serve("server", *fresh_batch, idle=True),
        ),
        move("move cursor onto the chat box", 80, 420),
        drag(
            "scroll the main view behind the chat box",
            (320, 240),
            (220, 180),
            button=RIGHT,
        ),
        together(
            "drag town directory across the chat box and close it",
            key("", "f5"),
            drag("", (100, 30), (80, 360)),
            key("", "delete"),
        ),
        together(
            "open console to full size, hiding the chat box",
            key("", "backquote"),
            key("", "ctrl+return"),
        ),
        played(
            text("close console, chat box redraws", "`"),
            serve("server", keepalive_console, idle=True),
            after=2,
        ),
        # Newspaper above chat window: open moves newspaper up, close moves it down again.
        unseen(
            answers(
                "server: send a newspaper item",
                serve("server", news_packet, news_frame, idle=True),
            )
        ),
        tool("messages menu: show the newspaper", "messages", 28, 100),
        key("chat: open while newspaper is shown moves newspaper up", "shift+return"),
        key("chat: close moves newspaper down again", "escape"),
        key("close the newspaper", "space"),
        # Change interface scale from game options while chat lines show.
        answers(
            "server: lines shown before scaling",
            serve("server", *scale_batch, idle=True),
        ),
        together(
            "game options: double interface scale while chat lines show",
            *GRAPHICS_OPTIONS,
            click("", 283, 127, 30),
        ),
    )


def guest_rtl_steps(
    server: gui_network.Admission,
    compressed: bytes,
) -> tuple[Step, ...]:
    """Steps for `gui-chat-right-to-left`: RTL client list, tooltips, chat window, and a
    taller-than-screen chat box at 175% interface scale."""
    welcome = server.welcome(2)
    infos = b"".join(
        (
            server.client_info(1, 0, "Host"),
            server.client_info(
                2, gui_network.COMPANY_SPECTATOR, "Guest", server.GUEST_KEY
            ),
            server.client_info(3, 1, "BotPeer"),
        )
    )
    rounds = server.map_rounds(compressed)
    first_frame = server.frame(0, 0, token=1)
    config = server.config_update(15, "RTL Server")
    keepalive_rtl = server.frame(0, 0)
    lines = (
        server.frame(0, 0),
        server.chat(gui_network.ACTION_CHAT, 1, "RTL line from host"),
        server.external_chat(
            "IRC",
            14,
            "Bot",
            "A wrapped line inside a chat box taller than the 1024x768 screen at 175 percent scale",
        ),
        server.external_chat("IRC", 12, "Bot", "Third line in the tall chat box"),
    )
    keepalive = server.frame(0, 0)
    return (
        played(
            click("title menu: open the server list", 511, 388),
            serve("server", JOINABLE.answer()),
        ),
        played(
            click("list: join the server", 290, 690),
            serve("server", server.ask()),
        ),
        unseen(answers("server: admit", serve("server", server.admit()), after=6)),
        unseen(
            answers(
                "server: welcome and initial clients",
                serve("server", welcome, infos),
                after=6,
            )
        ),
        answers("server: map part 1", serve("server", rounds[0]), after=6),
        *(
            answers(
                f"server: map part {index}",
                serve("server", chunk, idle=True),
                after=4,
            )
            for index, chunk in enumerate(rounds[1:], 2)
        ),
        answers(
            "server: first frame and configuration",
            serve("server", first_frame, config),
            after=20,
        ),
        # RTL client list buttons, icons and tooltips, plus opening the RTL chat window from a button.
        move("RTL tooltip: company join button", 706, 221, 25),
        move("RTL tooltip: client chat button", 678, 245, 25),
        move("RTL tooltip: host player icon", 1013, 245, 25),
        move("RTL tooltip: self player icon", 1013, 341, 25),
        played(
            together(
                "RTL client list: chat to Host and send",
                click("", 678, 245),
                text("", "Hello RTL"),
                key("", "return"),
            ),
            serve("server", keepalive_rtl),
            after=4,
        ),
        answers(
            "server: chat lines into taller-than-screen box",
            serve("server", *lines, idle=True),
        ),
        move("move cursor over the tall chat box", 500, 500),
        drag("scroll view behind tall chat box", (500, 350), (400, 280), button=RIGHT),
        answers(
            "wait until tall chat box lines expire",
            serve("server", keepalive, idle=True),
            after=200,
        ),
        key("chat: open RTL chat window to bring expired lines back", "shift+return"),
    )


def host_client_list_steps() -> tuple[Step, ...]:
    """Steps for `gui-client-list-host`: Ctrl+Generate server, rename, visibility and all GC
    connection types, three joined players, chat, authorize, modal admin queries, reset, and
    company join/found."""
    p1, p2, p3 = (gui_network.Player(seed) for seed in (0x33, 0x34, 0x35))
    gc_types = (
        ("direct", gui_network.DIRECT),
        ("STUN", gui_network.STUN_TYPE),
        ("TURN", gui_network.TURN_TYPE),
    )
    return (
        click("title menu: open the server list", 319, 244),
        click("start a server", 560, 450),
        together(
            "start server by Ctrl+Generate and pause",
            replace(click("", 240, 270, ctrl=True), wait=60),
            click("", 10, 11),
        ),
        # Bind a scripted listener AFTER the game is already listening, exercising the own-bind
        # guard in `exports::listen` before GC connects and players join the game's listener.
        unseen(
            answers(
                "listen for the Game Coordinator while server listens",
                f"listen gc {gui_network.COORDINATOR}",
                after=1,
            )
        ),
        # Server and player name queries: cancel and accept each.
        together(
            "server name: open and cancel",
            click("", 204, 61),
            key("", "escape"),
        ),
        type_in("server name: rename server", (204, 61), "Renamed host"),
        together(
            "player name: open and cancel",
            click("", 204, 132),
            key("", "escape"),
        ),
        type_in("player name: rename host", (204, 132), "HostTwo"),
        # Visibility to each value and every Game Coordinator connection type.
        played(
            choose("visibility: public, GC answers Isolated", (174, 75), 97),
            serve("gc", gui_network.registered("+HOST1", gui_network.ISOLATED)),
        ),
        *(
            answers(
                f"GC: connection type {label}",
                serve("gc", gui_network.registered("+HOST1", kind), idle=True),
            )
            for label, kind in gc_types
        ),
        played(
            choose("visibility: invite-only, GC answers Unlisted", (174, 75), 107),
            serve("gc", gui_network.registered("+HOST1", gui_network.UNLISTED)),
        ),
        choose("visibility: back to local", (174, 75), 87),
        # Three players join and advance to `STATUS_PRE_ACTIVE` on distinct loopback IPs.
        join_peer("p1", p1, "Alice"),
        join_peer("p2", p2, "Bob"),
        join_peer("p3", p3, "Cara"),
        # Tooltips of every button kind and self player icon (hover).
        move("tooltip: company admin button", 198, 155, 25),
        move("tooltip: company chat button", 183, 155, 25),
        move("tooltip: spectators chat button", 183, 185, 25),
        move("tooltip: spectators join button", 167, 185, 25),
        move("tooltip: remote client admin button", 198, 200, 25),
        move("tooltip: client chat button", 183, 200, 25),
        move("tooltip: client authorize button", 167, 200, 25),
        move("tooltip: self player icon", 7, 170, 25),
        # Disabled buttons do nothing.
        unseen(click("self admin button is disabled", 198, 170)),
        unseen(click("spectators admin button is disabled", 198, 185)),
        # Chat to company, spectators (delivers to Alice, Bob, Cara), and Alice alone.
        together(
            "chat to company",
            click("", 183, 155),
            text("", "Hi team"),
            key("", "return"),
        ),
        together(
            "chat to spectators",
            click("", 183, 185),
            text("", "Hi specs"),
            key("", "return"),
        ),
        together(
            "chat to Alice",
            click("", 183, 200),
            text("", "Hi Alice"),
            key("", "return"),
        ),
        # Authorize Alice (spectator).
        click("authorize Alice for company 0", 167, 200),
        # Company admin menu: Reset is disabled while company has clients; clicking it does
        # nothing, and closing outside takes no action.
        unseen(
            drag(
                "company admin menu: clicking disabled reset does nothing",
                (198, 155),
                (198, 165),
            )
        ),
        carry(
            "company admin menu: reset disabled, close outside",
            (198, 155),
            (198, 165, 6),
            (300, 200, 2),
        ),
        # Kick second player (Bob, row 4, y=215) while Alice, Bob, Cara are live.
        drag(
            "Bob: open admin menu and choose Kick",
            (198, 215),
            (198, 224),
        ),
        click("click Cara admin while modal question is open", 198, 230),
        click("kick Bob: answer No", 72, 187),
        drag(
            "Bob: choose Kick again",
            (198, 215),
            (198, 224),
        ),
        click("kick Bob: answer Yes", 167, 187),
        # Ban Cara (now row 4, y=215, on 127.0.0.4): Alice (127.0.0.2) remains connected.
        drag(
            "Cara: choose Ban",
            (198, 215),
            (198, 236),
        ),
        click("ban Cara: answer Yes", 167, 187),
        together(
            "chat to Alice after banning Cara proves Alice remains connected",
            click("", 183, 200),
            text("", "Still here Alice"),
            key("", "return"),
        ),
        # Become spectator, hover New Company, rejoin company 0, leave, found company 1,
        # leave company 1, then reset nonzero company 1 (No, Yes) while company 0 survives.
        click("become a spectator", 167, 185),
        move("tooltip: new company button", 197, 155, 25),
        click("rejoin existing company 0", 167, 170),
        click("become a spectator again", 167, 185),
        click("found a second company (company 1)", 197, 155),
        click("become a spectator from company 1", 167, 200),
        drag("company 1: choose Reset (nonzero company)", (198, 185), (198, 194)),
        click("reset company 1: answer No", 72, 187),
        drag("company 1: choose Reset again", (198, 185), (198, 194)),
        click("reset company 1: answer Yes", 167, 187),
        choose(
            "companies menu: open company 0 as spectator",
            (MENUS["companies"], 11),
            38,
        ),
        click("company 0: join company from company view (server move)", 588, 184),
    )


def guest_client_list_steps(server: gui_network.Admission) -> tuple[Step, ...]:
    """Steps for `gui-client-list-guest`: 15 clients, disabled AI join, scroll/hover/resize,
    move, peer rename/move/quit, and chat window closing when its target leaves."""
    clients = (
        (1, 0, "Host", ""),
        (2, gui_network.COMPANY_SPECTATOR, "Guest", server.GUEST_KEY),
        *((cid, 0, f"Human {cid:02}", "") for cid in range(3, 8)),
        *((cid, 1, f"AI {cid:02}", "") for cid in range(8, 11)),
        *(
            (cid, gui_network.COMPANY_SPECTATOR, f"Spec {cid:02}", "")
            for cid in range(11, 16)
        ),
    )
    enter = enter_guest_game(
        server,
        guest_companies_map(),
        clients,
        server_name="Guest target",
        max_companies=10,
    )
    renamed_self = (
        server.client_info(
            2, gui_network.COMPANY_SPECTATOR, "GuestTwo", server.GUEST_KEY
        ),
        server.frame(0, 0),
    )
    keepalive = server.frame(0, 0)
    moved_self = (
        server.move(2, 0),
        server.client_info(2, 0, "GuestTwo", server.GUEST_KEY),
        server.frame(0, 0),
    )
    peer_updates = (
        server.client_info(3, 0, "Renamed03"),
        server.client_info(4, gui_network.COMPANY_SPECTATOR, "Human 04"),
        server.quit(15),
        server.frame(0, 0),
    )
    quit_chat_target = (server.quit(3), server.frame(0, 0))
    to_spectator = (
        server.move(2, gui_network.COMPANY_SPECTATOR),
        server.client_info(
            2, gui_network.COMPANY_SPECTATOR, "GuestTwo", server.GUEST_KEY
        ),
        server.frame(0, 0),
    )
    rejoined_self = (
        server.move(2, 0),
        server.client_info(2, 0, "GuestTwo", server.GUEST_KEY),
        server.frame(0, 0),
    )
    return (
        *enter,
        unseen(click("guest cannot rename the server", 204, 61)),
        played(
            type_in("guest renames itself", (204, 94), "GuestTwo"),
            serve("server", *renamed_self),
        ),
        move("hover over a row in the list", 80, 147),
        move("tooltip: host player icon", 7, 147, 25),
        wheel("scroll list down by wheel", 80, 200, -4),
        drag("scroll list back by scrollbar", (213, 250), (213, 130)),
        unseen(click("AI company join button is disabled", 180, 237)),
        move("tooltip: disabled AI join button", 180, 237, 25),
        played(
            drag("make the list as small as it gets", (213, 312), (100, 150)),
            serve("server", keepalive, idle=True),
            after=1,
        ),
        drag("make the list larger", (187, 192), (280, 380)),
        played(
            click("ask to join human company 0", 248, 132),
            serve("server", *moved_self),
        ),
        move("tooltip: self player icon", 7, 147, 25),
        answers(
            "server: rename client 3, move client 4, remove client 15",
            serve("server", *peer_updates, idle=True),
        ),
        click("open chat window to Renamed03", 265, 162),
        answers(
            "server: Renamed03 leaves, closing the chat window",
            serve("server", *quit_chat_target, idle=True),
        ),
        choose("companies menu: open AI company 1", (MENUS["companies"], 11), 58),
        unseen(click("company 1: AI company join button is disabled", 592, 198)),
        answers(
            "server: move guest to spectator",
            serve("server", *to_spectator, idle=True),
        ),
        choose("companies menu: open human company 0", (MENUS["companies"], 11), 38),
        played(
            click("company 0: join company from company view (client move)", 381, 198),
            serve("server", *rejoined_self),
        ),
    )


# A server that the player can join, and one for each reason against it.
JOINABLE = Game("Joinable", hours=100)
SERVERS = {
    4001: JOINABLE.answer(),
    4002: Game("Of another version", "14.1", landscape=1).answer(),
    4003: Game(
        "With missing NewGRFs", newgrfs=("Trains nobody has", "Houses nobody has")
    ).answer(),
    4004: Game("With all its players", clients=(25, 25), size=(4096, 64)).answer(),
    4005: Game("With a password", password=True, landscape=2).answer(),
    4006: Game("With a script", script=("The script", 42), landscape=3).answer(),
    4007: gui_network.packet(gui_network.SERVER_FULL),
    4008: gui_network.packet(gui_network.SERVER_BANNED),
    4009: gui_network.error(gui_network.NOT_EXPECTED),
}


# What the Game Coordinator lists: names that sort by their numbers, equal names, numbers of
# clients and areas, and servers of every order of the last column.
LISTED = {
    "+NAME2": Game("Server 2", clients=(1, 10), size=(64, 64), hours=1),
    "+NAME10": Game("Server 10", clients=(1, 10), size=(128, 32), hours=2),
    "+TWIN1": Game(
        "Twin", clients=(7, 20), size=(512, 512), dates=(730000, 1), hours=5
    ),
    "+TWIN2": Game(
        "Twin", clients=(7, 20), size=(512, 512), dates=(730000, 1), hours=6
    ),
    "+FEWER": Game("With fewer places", clients=(7, 10), size=(1024, 256), hours=700),
    "+LOWER": Game("lower case", clients=(0, 10), dates=(700000, 690000), hours=0),
    "+UPPER": Game("Upper case", clients=(0, 10), dates=(740000, 690000), hours=0),
    "+LOCK1": Game("Locked", clients=(12, 25), password=True, hours=30),
    "+LOCK2": Game("Locked and old", "14.1", clients=(12, 25), password=True),
    "+OLD1": Game("Old", "14.1", clients=(20, 25), size=(4096, 4096)),
    "+OLD2": Game("Older", "13.4", clients=(3, 25), size=(4096, 2048), hours=9000),
    "+GRF1": Game("Rails", clients=(15, 25), newgrfs=("Rails nobody has",)),
    "+GRF2": Game("Roads", clients=(2, 25), newgrfs=("Roads nobody has",)),
    "+FULL": Game("Full", clients=(25, 25), companies=(15, 15), landscape=1),
    "+LONG": Game("A server with a name too long for its column to show it whole"),
    "192.0.2.1:3979": Game("By address", clients=(24, 25), landscape=2),
}
OTHER_RELAY = gui_network.TURN - 1
OPEN, GUARDED = gui_network.Admission(), gui_network.Admission("secret")
LARGE_SCREEN = {"misc": {"resolution": "1024,768", "gui_scale": 100}}


VALUABLES = 10


def every_cargo(besides: int | None = None) -> dict[str, int]:
    """Fields of a station that accepts and rates every cargo of the temperate climate, or all
    but one."""
    fields = {"status": 3, "rating": 140}  # Acceptance and rating.
    return {
        f"normal[0]/goods[{cargo}]/{name}": value
        for cargo in range(11)
        if cargo != besides
        for name, value in fields.items()
    }


# The buttons of a station's window in the corner that open the groupings and the orders of its
# cargo.
GROUP_CARGO, SORT_CARGO = (211, 44), (211, 56)
# The orders of a list of stations, as its menu has them, and the button that opens its cargoes.
STATION_ORDERS = (
    *("name", "type", "waiting cargo", "available cargo"),
    *("best rating", "worst rating"),
)
CARGOES_SHOWN = (207, 44)


def long_name(save: Path) -> Path:
    """The save, paused, with a dock whose name leaves no room for all its ratings in a list."""
    target = paused(save)
    names = {9: "A dock with a rather long name!"}
    target.write_bytes(
        savegame.set_texts(target.read_bytes(), "STNN", "normal[0]/base[0]/name", names)
    )
    return target


def neutral_stations(save: Path) -> Path:
    """The save, played by the third company, with two stations that belong to nobody: that
    company's vehicles visit one, and only a competitor's the other. Two more have names whose
    numbers sort otherwise than their digits."""
    nobody, visited, unvisited = 16, 46, 12  # OWNER_NONE.
    target = save.with_name("neutral.sav")
    owned = {"normal[0]/base[0]/owner": nobody}
    core.patch(
        played_by(2)(save),
        target,
        {"STNN": {visited: {**every_cargo(VALUABLES), **owned}, unvisited: owned}},
    )
    names = {
        visited: "A neutral one with many ratings",
        unvisited: "A neutral one of others",
        45: "Line 10",
        47: "Line 2",
    }
    data = savegame.set_texts(
        target.read_bytes(), "STNN", "normal[0]/base[0]/name", names
    )
    chunks = dict(savegame.iter_chunks(data))
    types, owners, stations = (
        bytes(chunks[name]["raw"]) for name in ("MAPT", "MAPO", "MAP2")
    )
    changed = bytearray(owners)
    for tile, kind in enumerate(types):
        number = int.from_bytes(stations[2 * tile : 2 * tile + 2], "big")
        # MP_STATION. Its owner has the low five bits.
        if kind >> 4 == 5 and number in (visited, unvisited):
            changed[tile] = owners[tile] & ~0x1F | nobody
    target.write_bytes(savegame.set_map_arrays(data, {"MAPO": bytes(changed)}))
    return target


def linkgraph_bankrupt(save: Path) -> Path:
    """BUSY_SAVE with neutral stations, company 0 human, paused at the end of February 2013
    with company 1 about to go bankrupt on the next month tick."""
    debt = {"money": -1_000_000, "current_loan": 300_000, "max_loan": 300_000}
    base = played_by(0)(neutral_stations(save))
    target = save.with_name("linkgraph-bankrupt.sav")
    changes = {
        "PLYR": {
            1: {**debt, "months_of_bankruptcy": 9, "is_ai": 0},
            3: {"is_ai": 0},
        },
        "PATS": {0: {"difficulty.max_no_competitors": 0}},
        **at_months_end(base, 4, 27),
    }
    core.patch(base, target, changes, ai="human")
    target.write_bytes(core.set_ai_slots(target.read_bytes(), {3: savegame.EMPTY_AI}))
    return target


# The modifiers of the keys for chat: to the team or all, to all, to the team, to the server.
CHAT = ("", "shift+", "ctrl+", "ctrl+shift+")
# What lets commands work while a save is paused.
PAUSED_WORK = {"construction.command_pause_level": 3}


def found_town(x: int, y: int, right_to_left: bool = False) -> Step:
    """Choose a place for a new town, which `Additions` allows."""
    menu, button = (525, 574) if right_to_left else (MENUS["towns"], 66)
    return together(
        f"found a town at {x},{y}",
        choose("", (menu, 11), 38),
        *(click("", button, 47), click("", x, y)),
    )


def found_towns_on(label: str, *tiles: tuple[int, int]) -> Step:
    """Open the Found Town window, found a town on each clear tile, and close it."""
    places = [at_tile(click("", 320, 240, 2), *tile) for tile in tiles]
    return together(
        label,
        choose("", (MENUS["towns"], 11), 38, 4),
        click("", 66, 47, 2),
        *places,
        key("", "shift+delete", 2),
    )


def start_date(what: str, *choices: Step, ctrl: bool = False) -> tuple[Step, ...]:
    """Set a date at which the timetable is to start; with Ctrl for all that share its orders."""
    return (
        click(f"timetable: ask for the start date, for {what}", 325, 397, ctrl=ctrl),
        *choices,
        click(f"date window: set {what}", 270, 360),
    )


# The buttons of the transparency options, by the middle of each.
OPTIONS = {
    **{"signs": 430, "trees": 452, "houses": 474, "industries": 496},
    **{"buildings": 518, "bridges": 551, "structures": 585, "catenary": 607},
    "loading": 629,
}


def options(label: str, *names: str, ctrl: bool = False) -> Step:
    """Press several buttons of the transparency options."""
    return together(label, *(click("", OPTIONS[n], 125, ctrl=ctrl) for n in names))


def from_title(what: str, y: int, x: int, top: int) -> tuple[Step, Step]:
    """Press a button of the title menu, and the box that closes the window it opens."""
    return (
        click(f"title menu: {what}", 319, y, 20),
        click(f"close what it opened: {what}", x, top),
    )


def _music_set_files() -> dict[str, bytes]:
    """Two synthetic multi-song `.obm` sets with distinct tracks across all classes."""
    alpha_songs = {
        "theme": "theme.mid",
        "old_0": "old0.mid",
        "old_1": "old1.mid",
        "old_2": "old2.mid",
        "new_0": "new0.mid",
        "new_1": "new1.mid",
        "ezy_0": "ezy0.mid",
        "ezy_1": "ezy1.mid",
    }
    alpha_names = (
        "[names]\n"
        "theme.mid = Alpha Theme\n"
        "old0.mid = Ragtime One\n"
        "old1.mid = Ragtime Two\n"
        "old2.mid = Ragtime Three\n"
        "new0.mid = Synth One\n"
        "new1.mid = Synth Two\n"
        "ezy0.mid = Smooth One\n"
        "ezy1.mid = Smooth Two\n"
    )
    beta_songs = {
        "theme": "b_theme.mid",
        "old_0": "b_old0.mid",
        "new_0": "b_new0.mid",
        "ezy_0": "b_ezy0.mid",
    }
    beta_names = (
        "[names]\n"
        "b_theme.mid = Beta Theme\n"
        "b_old0.mid = Brass March Extended\n"
        "b_new0.mid = Electric Pulse\n"
        "b_ezy0.mid = Velvet Lounge\n"
    )
    digest = base_sets.md5(base_sets.DATA).encode()
    wrong = base_sets.WRONG.encode()
    # Place Beta Beats in `gm/` (`OLD_GM_DIR`, scanned before `baseset/`) and Alpha Tunes in
    # `baseset/` (`BASESET_DIR`) so dropdown order is deterministic (0 = Beta Beats, 1 = Alpha
    # Tunes) regardless of filesystem `readdir` order inside `baseset/`.
    out: dict[str, bytes] = {
        "baseset/jukebox_a/jukebox_a.obm": base_sets.music(
            "Alpha Tunes", "ALPA", alpha_songs, alpha_names
        ).replace(wrong, digest),
        "gm/jukebox_b/jukebox_b.obm": base_sets.music(
            "Beta Beats", "BETA", beta_songs, beta_names
        ).replace(wrong, digest),
    }
    for fname in alpha_songs.values():
        out[f"baseset/jukebox_a/{fname}"] = base_sets.DATA
    for fname in beta_songs.values():
        out[f"gm/jukebox_b/{fname}"] = base_sets.DATA
    return out


def _with_mountain_hill(save: Path) -> Path:
    """Raise a smooth height-18 pyramid on clear/tree tiles at (90, 130) in `road-crossing.sav`."""
    data = savegame.uncompressed(save.read_bytes())
    chunks = savegame.parse_save(data, save.name)
    maps = savegame.decode_element(chunks["MAPS"], chunks["MAPS"]["elements"][0][1])
    assert maps is not None
    dx, dy = int(maps["dim_x"]), int(maps["dim_y"])
    heights = bytearray(chunks["MAPH"]["raw"])
    assert len(heights) == dx * dy
    cx, cy, peak = 90, 130, 18
    for oy in range(-peak, peak + 1):
        for ox in range(-peak, peak + 1):
            height = peak - max(abs(ox), abs(oy))
            if height <= 0:
                continue
            pos = (cy + oy) * dx + (cx + ox)
            if height > heights[pos]:
                heights[pos] = height
    target = save.with_name("mountain.sav")
    target.write_bytes(savegame.set_map_arrays(data, {"MAPH": heights}))
    return target


def _sound_set_files() -> dict[str, bytes]:
    """Build a deterministic valid base sound set so `gui-framerate` allocates sound-pool bytes."""
    sample = sound.wav(sound.form(bits=16), sound.chunk(b"data", sound.SIXTEEN))
    table, body = b"", b""
    for n in range(sound.SOUND_COUNT):
        position = 8 * sound.SOUND_COUNT + len(body)
        if n == 0:
            position |= sound.NEW_FORMAT
        table += sound.dword(position) + sound.dword(len(sample))
        body += b"\x05sound" + sample
    samples = table + body
    return {
        "baseset/test_sfx/test_sfx.cat": samples,
        "baseset/test_sfx/test_sfx.obs": sound.sound_set(
            "Test SFX", "TSFX", samples, "test_sfx.cat"
        ),
    }


def _highscore_dat(entries: Mapping[int, tuple[tuple[str, int], ...]]) -> bytes:
    """Build an `hs.dat` file for the 4 saved difficulty profiles (5 slots each)."""
    out = bytearray()
    for profile in range(4):
        slots = list(entries.get(profile, ()))
        slots.extend([("", 0)] * (5 - len(slots)))
        for name, score in slots[:5]:
            raw = name.encode("utf-8")[:255]
            out.append(len(raw))
            out.extend(raw)
            out.extend(struct.pack("<H", score))
            out.extend(b"  ")
    return bytes(out)


def _authority_nine_companies(save: Path) -> Path:
    """`own-scripts-april.sav` with human company 0 at exact Medium Advertising cost (11,718),
    nine companies (`0..=8`) so `DrawRatings` overflows and resizes, all eight rating bands
    plus unrated exclusive company 8 on town 4, and a delivered numeric cargo goal on town 3."""
    base = played_by(0)(save)
    data = savegame.uncompressed(base.read_bytes())
    chunks = savegame.parse_save(data, base.name)
    plyr = chunks["PLYR"]
    template = dict(plyr["elements"])[1]
    data = savegame.set_elements(
        data,
        "PLYR",
        cast(list[savegame.Field], plyr["header"]),
        {cid: template for cid in range(2, 9)},
    )
    expanded = save.with_name("authority-expanded.sav")
    expanded.write_bytes(data)
    target = save.with_name("authority-nine.sav")
    # `PR_TOWN_ACTION` in `own-scripts-april.sav` is 750,000 (`construction_cost = 0`,
    # `inflation_prices = 65536`): Small = 5,859 (< 11,718), Medium = 11,718 (== 11,718),
    # Large = 26,367 (> 11,718).
    medium_cost = (750_000 * 4) >> 8
    ratings = (
        -400,
        -200,
        0,
        200,
        400,
        600,
        800,
        1000,
        500,
        500,
        500,
        500,
        500,
        500,
        500,
    )
    changes = {
        "PLYR": {
            0: {"money": medium_cost},
            **{cid: {"colour": cid, "is_ai": 0} for cid in range(2, 9)},
        },
        "CITY": {
            # Town 3: numeric goal 20 already met (25 >= 20 -> DELIVERED).
            3: {"goal": (0, 20, 0, 0, 0, 0), "received[1]/old_act": 25},
            # Town 4: 8 rated companies spanning every rating band + unrated exclusive company 8.
            4: {
                "have_ratings": 0xFF,
                "ratings": ratings,
                "exclusivity": 8,
                "exclusive_counter": 10,
            },
        },
    }
    core.patch(expanded, target, changes)
    return target


def _arctic_human_paused(save: Path) -> Path:
    """`community-arctic-1970.sav` paused two ticks before 17 January with all four companies
    human (so no AI acts during the day rollover) and exclusivity on town 0."""
    target = save.with_name("arctic-human.sav")
    changes = {
        "DATE": {
            0: {
                "date": 719543,
                "date_fract": 72,
                "economy_date": 719543,
                "economy_date_fract": 72,
                "pause_mode": 1,
            }
        },
        "PLYR": {cid: {"is_ai": 0} for cid in range(4)},
        "CITY": {0: {"exclusivity": 1, "exclusive_counter": 10}},
    }
    core.patch(save, target, changes)
    target.write_bytes(
        core.set_ai_slots(
            target.read_bytes(), {cid: savegame.EMPTY_AI for cid in range(4)}
        )
    )
    return target


def _editor_desert_town(save: Path) -> Path:
    """`LATER_SAVE` with town 0's centre tile marked `TROPICZONE_DESERT` (`MAPT` bits 0..2 = 1)."""
    data = savegame.uncompressed(save.read_bytes())
    chunks = savegame.parse_save(data, save.name)
    town0 = savegame.decode_element(chunks["CITY"], dict(chunks["CITY"]["elements"])[0])
    assert town0 is not None
    xy = int(town0["xy"])
    mapt = bytearray(chunks["MAPT"]["raw"])
    mapt[xy] = (mapt[xy] & ~0x3) | 1  # `TROPICZONE_DESERT`.
    target = save.with_name("editor-desert.sav")
    target.write_bytes(savegame.set_map_arrays(data, {"MAPT": bytes(mapt)}))
    return target


def _object_callbacks_save(save: Path) -> Path:
    """`WATER_STRUCTURES_SAVE` patched with a river tile beside canal (72, 111), high Company 1
    economy + aged `VEHS[12]` profit for live score >= 800 (level-5 HQ `MAP7 == 4`), and paused start."""
    patched = save.with_name("object-callbacks-patched.sav")
    core.patch(
        save,
        patched,
        {
            "DATE": {0: {"pause_mode": 1}},
            "VIEW": {0: {"zoom": 2}},
            "PATS": {
                0: {
                    **PAUSED_WORK,
                    "difficulty.max_no_competitors": 0,
                    "economy.infrastructure_maintenance": 0,
                }
            },
            "PLYR": {
                0: {"money": 20_000_000},
                1: {
                    "money": 20_000_000,
                    "current_loan": 0,
                    "old_economy[0]/income": 200_000,
                    "old_economy[0]/expenses": 0,
                    "old_economy[1]/income": 200_000,
                    "old_economy[1]/expenses": 0,
                    "old_economy[0]/delivered_cargo": (5_000,) * 8 + (0,) * 56,
                },
            },
            "VEHS": {
                12: {
                    "roadveh[0]/common[0]/age": 800,
                    "roadveh[0]/common[0]/economy_age": 800,
                    "roadveh[0]/common[0]/profit_last_year": 2_560_000,
                }
            },
        },
    )
    data = savegame.uncompressed(patched.read_bytes())
    chunks = savegame.parse_save(data, patched.name)
    # Patch clear tile (73, 111) beside canal (72, 111) to WaterClass::River (m1 bits 5..6 = 2).
    river_tile = 111 * 256 + 73
    mapt = bytearray(chunks["MAPT"]["raw"])
    mapo = bytearray(chunks["MAPO"]["raw"])
    map5 = bytearray(chunks["MAP5"]["raw"])
    mapt[river_tile] = 6 << 4  # MP_WATER
    mapo[river_tile] = (2 << 5) | 16  # WaterClass::River, OWNER_NONE
    map5[river_tile] = 0  # WaterTileType::Clear
    target = save.with_name("object-callbacks.sav")
    target.write_bytes(
        savegame.set_map_arrays(
            data, {"MAPT": bytes(mapt), "MAPO": bytes(mapo), "MAP5": bytes(map5)}
        )
    )
    return target


# AnimatedTileState encodings (animated_tile_map.rs:20-26).
ANIM_NONE, ANIM_DELETED, ANIM_ANIMATED = 0, 1, 3
# Seeded existing tiles in WATER_STRUCTURES_SAVE for `gui-animation-lifecycle`:
# house-replace, house-clear, industry-terraform (autoslope), industry-clear,
# roadstop-remove, and Company 1 rail station (station-preserve on takeover,
# direct rail-remove on post-takeover state, and station-remove on stop_ai 2).
# Airport-remove is exercised on a freshly built empty City Airport at (144, 228)
# whose animated radar tile is added by CmdBuildAirport and deleted on demolish.
ANIM_SEED_TILES = (
    16 * 256 + 192,  # house-replace
    17 * 256 + 192,  # house-clear
    76 * 256 + 239,  # industry-terraform (INDY[0], lower corner autoslope)
    163 * 256 + 201,  # industry-clear (INDY[2])
    130 * 256 + 131,  # roadstop-remove (Company 1 bus stop)
    31 * 256
    + 22,  # rail station (Company 1: station-preserve, rail-remove, station-remove)
)
ANIM_SURVIVORS = (5 * 256 + 4, 6 * 256 + 4)
ANIM_OBJ_CLEAR = 7 * 256 + 4
ANIM_OBJ_C1 = 8 * 256 + 4


def _landscape_limits_save(save: Path) -> Path:
    """`LATER_SAVE` with a legal height-15 pyramid centered at `(66, 56)` inside the
    clear/tree patch `(52..80, 42..70)` so raising `(66, 56)` hits `map_height_limit = 15`."""
    data = savegame.uncompressed(save.read_bytes())
    chunks = savegame.parse_save(data, save.name)
    maph = bytearray(chunks["MAPH"]["raw"])
    cx, cy = 66, 56
    for y in range(cy - 11, cy + 12):
        for x in range(cx - 11, cx + 12):
            target_h = 15 - max(abs(x - cx), abs(y - cy))
            tile = y * 128 + x
            if target_h > maph[tile]:
                maph[tile] = target_h
    target = save.with_name("landscape-limits.sav")
    target.write_bytes(savegame.set_map_arrays(data, {"MAPH": bytes(maph)}))
    return target


def _animation_lifecycle_save(save: Path) -> Path:
    """`WATER_STRUCTURES_SAVE` strictly paused with `ANIT` seeded to the 8 existing target tiles
    marked `AnimatedTileState::Animated` (`MAPE & 3 == 3`)."""
    patched = save.with_name("anim-lifecycle-patched.sav")
    core.patch(
        save,
        patched,
        {
            "DATE": {0: {"pause_mode": 1}},
            "VIEW": {0: {"zoom": 2}},
            "PATS": {
                0: {
                    **PAUSED_WORK,
                    "economy.place_houses": 1,
                    "difficulty.max_no_competitors": 0,
                }
            },
            "CHTS": {0: {"magic_bulldozer.value": 1}},
            "PLYR": {0: {"money": 50_000_000}, 1: {"money": 50_000_000}},
        },
    )
    data = savegame.uncompressed(patched.read_bytes())
    chunks = savegame.parse_save(data, patched.name)
    existing = savegame.rows(chunks, "ANIT")[0]["tiles"]
    mape = bytearray(chunks["MAPE"]["raw"])
    for t in existing:
        mape[t] &= ~0x3
    for t in ANIM_SEED_TILES:
        mape[t] = (mape[t] & ~0x3) | ANIM_ANIMATED
    data = savegame.set_map_arrays(data, {"MAPE": bytes(mape)})
    chunks = savegame.parse_save(data, patched.name)
    anit_header = chunks["ANIT"]["header"]
    assert anit_header is not None
    anit_payload = savegame.gamma(len(ANIM_SEED_TILES)) + b"".join(
        struct.pack(">I", t) for t in ANIM_SEED_TILES
    )
    data = savegame.set_elements(data, "ANIT", anit_header, {0: anit_payload})
    target = save.with_name("anim-lifecycle.sav")
    target.write_bytes(data)
    return target


SCRIPTS = {
    # The cargo of a station's window: every grouping and order with rows open in each column, rows
    # of "any" station and of reserved cargo, and flows that a job of the link graphs replaces.
    "gui-station-cargo": Script(
        "32bpp-optimized",
        (
            at_tile(
                together(
                    "main view: open the station, and make it larger",
                    click("", 320, 240),
                    drag("", (288, 143), (330, 440)),
                ),
                *(101, 57),
            ),
            click("station: open the passengers", 60, 69),
            click("station: open the first source", 60, 79),
            click("station: open the first next hop", 60, 89),
            choose("station: sort by the waiting amount", SORT_CARGO, 79),
            click("station: turn the order round", 63, 56),
            choose("station: sort by the planned station", SORT_CARGO, 89),
            choose("station: sort by the planned amount", SORT_CARGO, 99),
            click("station: turn the order back", 63, 56),
            choose("station: group by source, destination, next", GROUP_CARGO, 67),
            click("station: open the last column of that", 60, 89),
            choose("station: group by next, source, destination", GROUP_CARGO, 77),
            click("station: open the last column of that", 60, 99),
            choose("station: group by next, destination, source", GROUP_CARGO, 87),
            choose("station: group by destination, source, next", GROUP_CARGO, 97),
            click("station: open the last column of that", 60, 89),
            choose("station: group by destination, next, source", GROUP_CARGO, 107),
            choose("station: group by source, next, destination", GROUP_CARGO, 57),
            choose("station: sort by the waiting station", SORT_CARGO, 69),
            click("station: close the passengers", 60, 69),
            click("station: open the mail", 60, 79),
            together(
                "station: open its first source, and the next hop of that",
                *(click("", 60, y) for y in (89, 99)),
            ),
            wheel("station: scroll down", 60, 200, -5),
            click("station: open the row under the mouse", 60, 199),
            click("station: centre on the station of a row", 60, 189, ctrl=True),
            drag("station: scroll by the bar", (323, 80), (323, 200)),
            click("station: open another row there", 60, 199),
            drag("station: make it as small as it gets", (330, 434), (100, 100)),
            key("close the station", "delete"),
            at_tile(
                together(
                    "main view: open a station with 'any', larger, and its passengers",
                    click("", 320, 240),
                    drag("", (288, 143), (288, 300)),
                    click("", 60, 69),
                ),
                *(210, 169),
            ),
            click("station of 'any': open the first source", 60, 79),
            click("station of 'any': turn the order round", 63, 56),
            click("station of 'any': open the first source again", 60, 79),
            key("close the station of 'any'", "delete"),
            at_tile(
                together(
                    "main view: open that of reserved cargo, larger, and its passengers",
                    click("", 320, 240),
                    drag("", (244, 143), (244, 250)),
                    click("", 60, 69),
                ),
                *(93, 46),
            ),
            click("reserved: open the first source", 60, 79),
            click("reserved: turn the order round", 41, 56),
            key("close the station of reserved cargo", "delete"),
            at_tile(click("main view: open that whose flows change", 320, 240), 59, 39),
            choose("flows: sort by the planned station", (167, 56), 89),
            click("flows: open the cargo", 60, 69),
            together(
                "main toolbar: end the pause, and close what a missing AI opens",
                click("", 10, 11),
                click("", 18, 44),
            ),
            pause("flows: they are planned anew", 90),
        ),
        save=BUSY_SAVE,
        files=CLEAR_CONSOLE,
        changes={
            # The next job of the link graphs joins on the next day, and replaces this share.
            "DATE": {
                0: {
                    **{"date": 735293, "economy_date": 735293},
                    **{"date_fract": 60, "economy_date_fract": 60},
                }
            },
            "STNN": {100: {"normal[0]/goods[8]/flow[0]/share": 7}},
        },
        changed_by=played_by(2),
    ),
    # What a station's window shows and does beside its cargo. Mail is not distributed. Station 4
    # needs more lines than the window has for its ratings and for what it accepts.
    "gui-station-window": Script(
        "32bpp-optimized",
        (
            at_tile(click("main view: open a station", 320, 240), 101, 57),
            click("station: open the mail, which has sources alone", 60, 79),
            unseen(click("station: click a source, which has no more", 60, 89)),
            wheel("station: scroll to the last sources", 60, 89, -9),
            click("station: show the ratings, for which it grows", 35, 153),
            click("station: show what it accepts again", 35, 253),
            click("station: close the airport", 106, 153),
            click("station: open the airport", 106, 153),
            together(
                "station: give it another name",
                click("", 19, 30),
                text("", " A", 1),
                key("", "return"),
            ),
            click("station: rename it again", 19, 30),
            click("station name: cancel", 287, 255),
            together(
                "station: give it its default name",
                click("", 19, 30),
                click("", 222, 255),
            ),
            click("station: show the coverage", 177, 153),
            click("station: hide the coverage", 177, 153),
            together(
                "station name: choose to move it",
                click("", 19, 30),
                click("", 417, 255),
            ),
            click("station: show the coverage meanwhile", 177, 153),
            click("station: hide it, which shows the station", 177, 153),
            key("main view: Escape, which ends the moving", "escape"),
            click("station name: close it", 195, 226),
            click("station: an extra viewport", 248, 30, ctrl=True),
            key("close the windows", "delete"),
            at_tile(click("main view: open the station again", 320, 240), 101, 57),
            by_console("look elsewhere", "scrollto instant 20 20"),
            click("station: centre the main view", 248, 30),
            click("station: open the list of its aircraft", 272, 153),
            click("station: open the list of its road vehicles", 238, 153),
            click("station: close it with its lists", 6, 30),
            at_tile(
                click("main view: open one that transferred mail has left", 320, 240),
                *(210, 169),
            ),
            choose("station: show the planned mail, without shares", SORT_CARGO, 89),
            key("close the station", "delete"),
            at_tile(
                together(
                    "main view: open the ratings where a competitor has the rights",
                    click("", 320, 240),
                    click("", 35, 143),
                ),
                *(170, 223),
            ),
            key("close the station of the rights", "delete"),
            at_tile(click("main view: open a competitor's", 320, 240), 222, 161),
            unseen(click("station: its name cannot be changed", 19, 30)),
            key("close the competitor's station", "delete"),
            at_tile(click("main view: open one with trains", 320, 240), 148, 54),
            click("station: open the list of its trains", 177, 143),
            key("close the station of trains", "shift+delete"),
            together(
                "open the rail toolbar, and take the demolition",
                key("", "shift+f7"),
                click("", 408, 49),
            ),
            at_tile(
                together(
                    "main view: open a road stop, and demolish it",
                    key("", "escape"),
                    click("", 320, 240),
                    click("", 408, 49),
                    click("", 320, 240),
                ),
                *(20, 28),
            ),
        ),
        ("CmdOpenCloseAirport", "CmdRenameStation", "CmdClearArea"),
        settings={"gui": {"advanced_vehicle_list": 0}},
        save=BUSY_SAVE,
        files={
            **CLEAR_CONSOLE,
            f"newgrf/{newgrf_cargo.FILENAME}": newgrf_cargo.long_name(),
        },
        changes={
            "PATS": {0: {"linkgraph.distribution_mail": 0}},
            "CITY": {
                11: {"exclusivity": 2, "exclusive_counter": 9},
                7: {"exclusivity": 3, "exclusive_counter": 9},
            },
            "STNN": {4: every_cargo()},
        },
        changed_by=lambda save: newgrf_cargo.cargo_save(played_by(2)(save)),
    ),
    # The list of a company's stations: its orders, its filters, which last after it closes, and
    # neutral stations, of which it names those that its vehicles visit.
    "gui-station-list": Script(
        "32bpp-optimized",
        (
            choose("stations menu: open those of the company", (157, 11), 49),
            drag("stations: make the list larger", (353, 177), (420, 437)),
            *(
                together(
                    f"stations: sort by {order}, up and down",
                    choose("", (162, 56), 69 + 10 * place),
                    click("", 40, 56),
                )
                for place, order in enumerate(STATION_ORDERS)
                if place
            ),
            click("stations: turn the order round", 40, 56),
            choose("stations: sort by the name again", (162, 56), 69),
            click("stations: only those with trains", 8, 44),
            click("stations: those with buses as well", 39, 44, ctrl=True),
            click("stations: no longer those with trains", 8, 44, ctrl=True),
            click("stations: only those with lorries", 23, 44),
            click("stations: only airports", 55, 44),
            click("stations: only docks, of which there are none", 72, 44),
            click("stations: all of them", 89, 44),
            choose("stations: only those that rate passengers", CARGOES_SHOWN, 86),
            click("stations: open the cargoes", *CARGOES_SHOWN),
            with_ctrl(hold("cargoes: add coal", 207, 106, 8)),
            with_ctrl(hold("cargoes: add no rating", 207, 76, 8)),
            with_ctrl(hold("cargoes: take passengers out", 207, 86, 8)),
            click("cargoes: show more", 207, 196),
            with_ctrl(hold("cargoes: add one that no station has", 207, 176, 8)),
            click("cargoes: choose no rating alone", 207, 76),
            together(
                "cargoes: take that out too, which leaves none",
                click("", *CARGOES_SHOWN),
                with_ctrl(hold("", 207, 76, 8)),
            ),
            key("close the stations", "shift+delete"),
            choose("stations menu: open them, still filtered", (157, 11), 49),
            choose("stations: choose all", CARGOES_SHOWN, 56),
            click("stations: centre on the first", 100, 69),
            click("stations: an extra viewport of the third", 100, 91, ctrl=True),
            wheel("stations: scroll down", 100, 120, -3),
            drag("stations: scroll by the bar", (353, 90), (353, 120)),
            drag("stations: make the list as small as it gets", (353, 177), (100, 100)),
            key("close the stations once more", "shift+delete"),
            choose("stations menu: open those of a competitor", (157, 11), 59),
            key("close those of the competitor", "shift+delete"),
            choose("stations menu: open them by waiting cargo", (157, 11), 49),
            choose("stations: sort by the available cargo", (162, 56), 99),
        ),
        save=BUSY_SAVE,
        files=CLEAR_CONSOLE,
        changed_by=neutral_stations,
    ),
    # Both windows in a language that is read from right to left, with periods in place of months:
    # a company without stations, a dock, and ratings that find no room in the list.
    "gui-stations-right-to-left": Script(
        "32bpp-optimized",
        (
            choose("stations menu: open those of a company without any", (483, 11), 29),
            click("stations: open the cargoes, of which none is rated", 433, 44),
            key("close the empty list", "shift+delete"),
            choose("stations menu: open those of the competitor", (483, 11), 39),
            click("stations: open the cargoes", 433, 44),
            with_ctrl(hold("cargoes: take one out", 433, 96, 8)),
            key("close the cargoes and the list", "shift+delete"),
            at_tile(click("main view: open the station of a dock", 320, 240), 197, 15),
            click("station: open the passengers", 560, 69),
            click("station: open the first next hop", 560, 79),
            click("station: open its first destination", 560, 89),
            choose("station: sort by the planned station", (473, 56), 89),
            click("station: show the ratings", 598, 143),
            drag("station: make it larger", (396, 243), (300, 300)),
            click("station: open the list of its ships", 332, 290),
            key("close the station of the dock", "shift+delete"),
            choose("stations menu: open the competitor's again", (483, 11), 39),
            choose("stations: sort by the waiting cargo", (477, 56), 89),
            together(
                "main toolbar: fast forward, and close what a missing AI opens",
                click("", 608, 11, 2),
                click("", 629, 11),
                click("", 629, 30),
            ),
            pause("stations: after ten days they are sorted again", 60),
        ),
        settings={
            "misc": {"language": "hebrew.lng"},
            "gui": {"advanced_vehicle_list": 0},
        },
        save=COMPANIES_SAVE,
        files=CLEAR_CONSOLE,
        changes={
            "PATS": {0: {"economy.timekeeping_units": 1}},
            "STNN": {9: every_cargo()},
        },
        changed_by=long_name,
    ),
    # The server list: servers of every kind, added by address, as a line and with their details.
    "gui-server-list": at_title(
        {str(port): port for port in SERVERS},
        played(
            click("title menu: open the server list", 319, 244),
            serve("4001", SERVERS[4001]),
            serve("4002", SERVERS[4002]),
        ),
        add_server("lacks its NewGRFs here", 4003, SERVERS[4003]),
        add_server("has all the players it takes", 4004, SERVERS[4004]),
        add_server("asks for a password", 4005, SERVERS[4005]),
        add_server("runs a game script", 4006, SERVERS[4006]),
        add_server("says that it is full", 4007, SERVERS[4007]),
        add_server("has banned the player", 4008, SERVERS[4008]),
        add_server("is too old to answer", 4009, SERVERS[4009]),
        add_server("is not there", 4010),
        click("list: choose the first server", 100, 61),
        *(key(f"list: go down to number {row}", "down") for row in range(2, 11)),
        key("list: go to the first by Home", "home"),
        key("list: go to the last by End", "end"),
        key("list: go up by one", "up"),
        key("list: go to the first by Page Up", "page up"),
        key("list: go to the last by Page Down", "page down"),
        key("list: remove the last server", "delete"),
        double_click("list: ask to join what cannot be joined", 100, 131),
        click("list: choose the server with missing NewGRFs", 100, 117),
        click("details: open the server's NewGRFs", 520, 418),
        click("NewGRFs: close them", 80, 51),
        click("details: look for the missing NewGRFs", 520, 406),
        click("last joined: choose it", 100, 429),
        click("details: ask the server again", 575, 430),
        answers(
            "the answer comes, with one more player",
            serve("4001", replace(JOINABLE, clients=(5, 25)).answer()),
        ),
        click("list: choose no server", 100, 300),
        click("last joined: choose it again", 100, 429),
        key("list: remove the server joined last", "delete"),
        unseen(click("last joined: choose it, which is gone", 100, 429)),
        together(
            "type the player's name", click("", 554, 28), text("", "Somebody else")
        ),
        settings={
            "network": {"last_joined": "127.0.0.1:4001"},
            "servers": {"127.0.0.1:4002": ""},
        },
        sends=("127.0.0.1:4010 refused", "127.0.0.1:3978 refused"),
    ),
    # The same list in every order, filtered, scrolled and at other widths, and a second listing
    # without some of its servers.
    "gui-server-list-sorting": at_title(
        {"gc": gui_network.COORDINATOR},
        click("title menu: open the server list", 511, 388),
        played(
            click("search the internet", 141, 721),
            serve("gc", gui_network.listed(LISTED)),
        ),
        click("list: choose the first server", 200, 80),
        *(
            click(f"list: sort by the {column}, {order}", x, 67)
            for column, x in (
                ("name", 224),
                ("clients", 472),
                ("size of the map", 557),
                ("date", 626),
                ("time played", 696),
                ("compatibility", 750),
            )
            for order in ("first", "the other way")
        ),
        together(
            "filter: names that the chosen server does not match",
            click("", 400, 47),
            text("", "lock"),
        ),
        click("filter: empty it", 770, 47),
        drag("make the window as small as it gets", (1005, 735), (100, 100)),
        wheel("list: scroll down", 100, 150, -1),
        drag("list: scroll back by the bar", (299, 170), (299, 100)),
        key("list: go a page down, which scrolls", "page down"),
        key("list: go to the first, which scrolls back", "page up"),
        drag("make the window wide enough for the map", (535, 301), (640, 301)),
        click("list: sort by the clients again", 260, 67),
        click("list: choose a server that the next listing leaves out", 100, 80),
        answers(
            "the second listing comes, after 30 seconds",
            serve(
                "gc",
                gui_network.listed(
                    {
                        code: game
                        for code, game in LISTED.items()
                        if code not in ("+GRF2", "+TWIN1", "+OLD2")
                    }
                ),
            ),
            after=1800,
        ),
        click("close the list", 18, 26),
        click("title menu: open the list again, in the last order", 511, 388),
        click("search the network of this place", 387, 721),
        settings=LARGE_SCREEN,
        # A datagram to the broadcast address that the library gives every machine.
        sends=("192.0.2.255:3979 030000",),
    ),
    # The window for starting a server, up to the windows that choose the game.
    "gui-start-server": replace(
        at_title(
            {},
            click("title menu: open the server list", 511, 390),
            click("start a server, without a player's name", 886, 725),
            click("close the error", 280, 348),
            together("type the player's name", click("", 875, 49), text("", "Host")),
            click("start a server", 886, 725),
            *(
                choose(f"start server: {who} can find it", (371, 359), y)
                for who, y in (
                    ("everybody", 416),
                    ("who has the code", 398),
                    ("nobody", 380),
                    ("everybody", 416),
                )
            ),
            type_in("start server: set a password", (653, 359), "secret"),
            type_in("start server: set no password", (653, 359), ""),
            type_in("start server: set another password", (653, 359), "hidden"),
            *(
                step
                for what, x, down, up in (
                    ("clients", 371, 244, 497),
                    ("companies", 653, 526, 779),
                )
                for step in (
                    click(f"start server: fewer {what}", down, 407),
                    click_apart(
                        f"start server: fewer {what}, twice at once",
                        (down, 407),
                        (down, 407),
                    ),
                    type_in(f"start server: too many {what}", (x, 407), "99999"),
                    click(f"start server: no more {what} are possible", up, 407),
                    type_in(f"start server: too few {what}", (x, 407), "0"),
                    click(f"start server: no fewer {what} are possible", down, 407),
                    click(f"start server: one more {what}", up, 407),
                    click_apart(
                        f"start server: more {what}, twice at once",
                        (up, 407),
                        (up, 407),
                    ),
                    unseen(type_in(f"start server: no number of {what}", (x, 407), "")),
                )
            ),
            click("start server: generate a game, without a server's name", 371, 441),
            click("close the error", 280, 348),
            together(
                "start server: type the server's name",
                click("", 512, 311),
                text("", "A server"),
            ),
            *(
                step
                for what, place, corner in (
                    ("generate a game", (371, 441), (134, 150)),
                    ("load a game", (653, 441), (84, 139)),
                    ("play a scenario", (371, 468), (84, 139)),
                    ("play a heightmap", (653, 468), (297, 116)),
                )
                for step in (
                    click(f"start server: {what}", *place),
                    click(f"{what}: close the window", *corner),
                )
            ),
            click("start server: cancel, which opens the list", 512, 502),
            click("start a server again", 886, 725),
            choose("start server: nobody can find it, for the game", (371, 359), 380),
            click("start server: generate a game to play", 371, 441),
            # The game that comes is a server's, which shows its list of clients.
            replace(click("generate a game: play it", 511, 587), wait=60),
            settings={
                # At this scale the paddings and widths grow and the font does not. The star that
                # the original puts beside the button for a set password shows at none: the
                # button's own area clips it.
                "misc": {"resolution": "1024,768", "gui_scale": 175},
                "network": {"server_name": "", "server_port": 0},
                "server_bind_addresses": {"127.0.0.1": ""},
                "game_creation": {"map_x": 6, "map_y": 6},
            },
        ),
        saveless=False,
        shows_folder=True,
    ),
    # Joining a server: each state that the window for it shows, and each way out of it.
    "gui-join-server": at_title(
        {"server": 4001},
        played(
            click("title menu: open the server list", 319, 244),
            serve("server", JOINABLE.answer()),
        ),
        click("join without a player's name", 465, 430),
        click("close the error", 188, 215),
        together("type the player's name", click("", 554, 28), text("", "Guest")),
        played(
            click(
                "join by the button, for which the server wants a password", 465, 430
            ),
            serve("server", GUARDED.ask()),
        ),
        played(
            type_password("give the password", "secret"),
            serve("server", GUARDED.admit(), GUARDED.welcome()),
        ),
        answers(
            "server: three clients come first",
            serve("server", GUARDED.packet(gui_network.SERVER_WAIT, bytes([3]))),
        ),
        *downloading(GUARDED),
        answers(
            "server: more of the map",
            serve(
                "server",
                GUARDED.packet(gui_network.SERVER_MAP_DATA, bytes(5000)),
                idle=True,
            ),
        ),
        click("disconnect, which opens the list", 320, 271),
        played(
            double_click("list: join by a double click", 100, 61),
            serve("server", GUARDED.ask()),
        ),
        played(
            type_password("give a wrong password", "public"),
            serve("server", gui_network.error(gui_network.WRONG_PASSWORD)),
        ),
        click("close the error", 188, 225),
        played(
            click("join once more", 465, 430),
            serve("server", GUARDED.ask()),
        ),
        key("give no password", "escape"),
        settings={"network": {"last_joined": "127.0.0.1:4001"}},
    ),
    # A server that only the relay of the Game Coordinator reaches: each answer to the question
    # whether to use it.
    "gui-relay": at_title(
        {"gc": gui_network.COORDINATOR, "relay": gui_network.TURN},
        played(
            click("title menu: open the server list", 319, 244),
            serve("gc", gui_network.connecting("one", "+RELAY")),
        ),
        answers(
            "the Game Coordinator has only a relay",
            serve("gc", gui_network.relay("one"), idle=True),
        ),
        played(
            click("relay: no", 206, 261),
            serve("gc", gui_network.connect_failed("one")),
        ),
        by_relay("ask the server again", "two"),
        played(
            click("relay: yes, this once", 319, 261),
            serve("relay", gui_network.relayed()),
        ),
        answers(
            "the server answers through the relay",
            serve("relay", JOINABLE.answer()),
            after=8,
        ),
        by_relay("ask the server once more", "three"),
        answers(
            "the Game Coordinator offers another relay, which asks anew",
            serve("gc", gui_network.relay("three", OTHER_RELAY), idle=True),
        ),
        played(
            click("relay: close the question", 139, 210),
            serve("gc", gui_network.connect_failed("three")),
        ),
        by_relay("ask the server before the coordinator gives up", "aborted"),
        answers(
            "the Game Coordinator fails while the relay question is open",
            serve("gc", gui_network.connect_failed("aborted"), idle=True),
        ),
        by_relay("ask the server a last time", "four"),
        played(
            click("relay: yes, always", 433, 261),
            serve("relay", gui_network.relayed()),
        ),
        answers(
            "the server answers through the relay again",
            serve("relay", JOINABLE.answer()),
            after=8,
        ),
        by_relay("join the server, by the relay without a question", "five", 465),
        answers("the relay has the server", serve("relay", gui_network.relayed())),
        settings={"network": {"last_joined": "+RELAY", "client_name": "Guest"}},
    ),
    # The list from right to left, at the two widths where its columns differ.
    "gui-server-list-right-to-left": at_title(
        {"gc": gui_network.COORDINATOR, "server": 4001},
        played(
            click("title menu: open the server list", 511, 388),
            serve("server", JOINABLE.answer()),
        ),
        played(
            click("search the internet", 882, 721),
            serve("gc", gui_network.listed({**LISTED, "127.0.0.1:4001": JOINABLE})),
        ),
        click("list: choose the third server", 800, 108),
        drag("make the window as small as it gets", (18, 735), (900, 100)),
        click("last joined: choose it", 868, 266),
        played(click("join by the button", 661, 267), serve("server", OPEN.ask())),
        unseen(
            answers(
                "server: let the player in",
                serve("server", OPEN.admit(), OPEN.welcome()),
            )
        ),
        *downloading(OPEN),
        settings={
            "misc": {**LARGE_SCREEN["misc"], "language": "hebrew.lng"},
            "network": {"last_joined": "127.0.0.1:4001", "client_name": "Guest"},
        },
    ),
    # Client list on a server started by Ctrl+Generate: renames, visibility and GC connection
    # types, joined players, chat, authorize, modal admin menus, reset, and joining/founding.
    "gui-client-list-host": replace(
        at_title(
            {},
            *host_client_list_steps(),
            settings={
                "network": {
                    "server_name": "Host server",
                    "server_port": 0,
                    "client_name": "Host",
                    "max_init_time": 32000,
                    "max_join_time": 32000,
                    "server_game_type": "local",
                },
                "gui": {"threaded_saves": "false"},
                "server_bind_addresses": {"127.0.0.1": ""},
                "game_creation": {"map_x": 6, "map_y": 6},
            },
        ),
        commands=("CmdCompanyAllowListCtrl", "CmdCompanyCtrl"),
        saveless=False,
    ),
    # Client list as a guest with 15 clients, a human company and an AI company, hover/scroll/
    # resize, move, peer updates, and a chat window closing when its target leaves.
    "gui-client-list-guest": replace(
        at_title(
            {"server": 4001},
            steps_factory=lambda: guest_client_list_steps(gui_network.Admission()),
            settings={
                "network": {
                    "last_joined": "127.0.0.1:4001",
                    "client_name": "Guest",
                }
            },
        ),
        saveless=False,
    ),
    # Chat window and chat box as a guest: all four chat keys, sending, Tab completion, colours,
    # wrapping, expiry and return, scrolling/drag/cursor/full console, newspaper, and rescaling.
    "gui-chat": replace(
        at_title(
            {"server": 4001},
            steps_factory=lambda: guest_chat_steps(
                gui_network.Admission(), SAVE.read_bytes()
            ),
            settings={
                "network": {
                    "last_joined": "127.0.0.1:4001",
                    "client_name": "Guest",
                },
                "gui": {
                    "network_chat_timeout": 2,
                    "network_chat_box_height": 5,
                    "network_chat_box_width_pct": 60,
                },
            },
        ),
        files=CLEAR_CONSOLE,
        saveless=False,
    ),
    # Client list and chat box from right to left at 175% scale, with a box taller than screen.
    "gui-chat-right-to-left": replace(
        at_title(
            {"server": 4001},
            steps_factory=lambda: guest_rtl_steps(
                gui_network.Admission(), guest_companies_map()
            ),
            settings={
                "misc": {
                    "resolution": "1024,768",
                    "gui_scale": 175,
                    "language": "hebrew.lng",
                },
                "network": {
                    "last_joined": "127.0.0.1:4001",
                    "client_name": "Guest",
                },
                "gui": {
                    "network_chat_timeout": 2,
                    "network_chat_box_height": 255,
                    "network_chat_box_width_pct": 100,
                },
            },
        ),
        saveless=False,
    ),
    "gui-toolbar": Script(
        "32bpp-anim",
        (
            *(
                step
                for name in MENUS
                for step in (
                    menu(name),
                    click(f"main toolbar: close the {name} menu", MENUS[name], 11, 4),
                )
            ),
            *(
                step
                for name, hotkey in (
                    ("the map", "f4"),
                    ("the town directory", "f5"),
                    ("the stations", "f7"),
                    ("the finances", "f8"),
                    ("the operating profit graph", "f10"),
                    ("the train list", "shift+f1"),
                    ("the rail toolbar", "shift+f7"),
                    ("the tree window", "shift+f11"),
                )
                for step in (
                    key(f"open {name}", hotkey, 4),
                    key(f"close {name}", "delete", 4),
                )
            ),
            click("main toolbar: zoom in", 409, 11),
            click("main toolbar: zoom out", 430, 11),
            wheel("main view: zoom in", 320, 240, 1),
            wheel("main view: zoom out", 320, 240, -1),
            drag("main view: scroll", (400, 300), (250, 200), button=RIGHT),
            key("main view: scroll to the right", "right", held=15),
            key("main view: scroll up", "up", held=15),
        ),
    ),
    # The menus from the railways to the help, with every rail type, and the tools that stay
    # chosen until they are used or chosen again. The help menu's window about the game is only
    # pointed at, as it names the build.
    "gui-toolbar-tools": Script(
        "32bpp-optimized",
        (
            *(
                step
                for name, y in (
                    ("rail", 33),
                    ("electrified rail", 53),
                    ("monorail", 73),
                )
                for step in (
                    *entries("railways", MENUS["railways"], (name, y)),
                    menu("railways"),
                    click(
                        f"railways menu: it has {name} chosen", MENUS["railways"], 11
                    ),
                )
            ),
            *entries("roads", MENUS["roads"], ("road", 33)),
            menu("trams"),
            click("trams menu: close it", MENUS["trams"], 11),
            *entries("waterways", MENUS["waterways"], ("the toolbar", 28)),
            *entries("airports", MENUS["airports"], ("the toolbar", 33)),
            *entries(
                "landscaping",
                MENUS["landscaping"],
                ("the toolbar", 33),
                ("the trees", 53),
            ),
            tool("landscaping menu: choose the sign", "landscaping", 73),
            click("main view: place the sign", 300, 300),
            text("sign window: type the name", "Here"),
            key("sign window: accept the name", "return"),
            tool("landscaping menu: choose the sign again", "landscaping", 73),
            tool("landscaping menu: a second time, which ends it", "landscaping", 73),
            tool("help menu: choose the land query", "help", 28),
            click("main view: query the land", 350, 300),
            key("close the land's window", "delete"),
            tool("help menu: choose the query again, which ends it", "help", 28),
            tool("help menu: choose the query once more", "help", 28),
            tool("landscaping menu: the sign takes over", "landscaping", 73),
            tool("help menu: the land query takes over", "help", 28),
            click("main view: query more land", 400, 300),
            key("close that land's window", "delete"),
            tool("landscaping menu: choose the sign a last time", "landscaping", 73),
            key("stop placing", "escape"),
            *entries("sound", MENUS["sound"], ("the music", 28)),
            click("main toolbar: end the pause", 10, 11),
            tool("towns menu: found a town", "towns", 38),
            click("town window: choose the place", 65, 46),
            click("main view: found it, which makes news", 330, 440, 120),
            click("main toolbar: pause", 10, 11),
            key("close the town's window", "delete", 60),
            tool("messages menu: the last one, which slides in", "messages", 28, 120),
            key("close the last message", "delete"),
            tool("messages menu: the history", "messages", 38),
            tool("messages menu: delete all", "messages", 48),
            key("close the history", "delete"),
            *entries("help", MENUS["help"], ("the manual", 38)),
            tool("help menu: open the console", "help", 58, 20),
            text("console: the typed key closes it", "`", 20),
            *entries(
                "help",
                MENUS["help"],
                ("the script debug window", 68),
                ("the screenshots", 78),
                ("the frame rate", 88),
                ("the sprite aligner", 108),
            ),
            menu("help"),
            move("help menu: point at the window about the game", MENUS["help"], 98),
            click("help menu: close it", MENUS["help"], 11),
            *(
                tool(f"help menu: {verb} the {what}", "help", y)
                for what, y in (
                    ("bounding boxes", 118),
                    ("dirty blocks", 128),
                    ("widget outlines", 138),
                )
                for verb in ("show", "hide")
            ),
            *(
                click(f"main toolbar: zoom {way}, step {number}", x, 11)
                for way, x, count in (("in", 409, 3), ("out", 430, 5))
                for number in range(1, count + 1)
            ),
            unseen(click("main toolbar: zoom out no further", 430, 11)),
            tool("help menu: open the console again", "help", 58, 20),
            text(
                "console: have the menus choose",
                "setting toolbar_dropdown_autoselect 1",
            ),
            key("console: accept", "return"),
            text("console: the typed key closes it again", "`", 20),
            *released(
                1,
                *(
                    (name, x, RELEASED_BY.get(name, "delete"))
                    for name, x in (
                        *MENUS.items(),
                        ("story book", STORY),
                        ("goals", GOALS),
                    )
                    if name not in {"trams", "messages"}
                ),
            ),
            *(
                click(f"{name} menu: let the button go, with nothing to open", x, 11)
                for name, x in MENUS.items()
                if name in {"trams", "messages"}
            ),
            drag("map menu: let the button go beside it", (94, 11), (300, 300)),
        ),
        ("CmdPlaceSign", "CmdFoundTown"),
        settings={"gui": {"newgrf_developer_tools": "true"}},
        save=LATER_SAVE,
        additions=Additions(),
        shows_folder=True,
        # The console's first lines name the build.
        files={"scripts/autoexec.scr": "clear\n"},
    ),
    # A tram type that is not the default, chosen in the menu: its toolbar opens, the menu shows it
    # chosen, and the hotkey opens the same one again.
    "gui-toolbar-trams": Script(
        "32bpp-optimized",
        (
            menu("trams"),
            click("trams menu: choose the second type", 500, 53),
            key("close its toolbar", "delete"),
            menu("trams"),
            click("trams menu: it has the second type chosen", MENUS["trams"], 11),
            key("open the toolbar of the second type by its key", "shift+u"),
            key("close it", "delete"),
            menu("trams"),
            click("trams menu: choose the first type", 500, 33),
            key("close the toolbar of the first type", "delete"),
            key("open the toolbar of the first type by its key", "shift+u"),
        ),
        save=newgrf_drawing.SAVE,
        newgrf_trams=True,
        files={"hotkeys.cfg": "[maintoolbar]\nbuild_tram = SHIFT+U\n"},
    ),
    # The same in the scenario editor, whose hotkey opens the menu.
    "gui-editor-trams": Script(
        "32bpp-optimized",
        (
            click("editor toolbar: open the trams menu", 499, 11),
            click("trams menu: choose the second type", 499, 53),
            key("close its toolbar", "delete"),
            # Below the mouse the menu would choose at once.
            unseen(move("main view: take the mouse away", 300, 300)),
            key("open the menu by its key: it has the second type chosen", "shift+u"),
            click("trams menu: choose the first type", 499, 33),
            at_tile(key("main view: over flat land, choose autotram", "3"), 77, 36),
            drag("autotram: along the X axis", tile_at(5, 0), tile_at(0, 0)),
            drag("autotram: along the Y axis", tile_at(2, 0), tile_at(2, 5)),
            unseen(key("tram toolbar: there is no depot", "5")),
            key("tram toolbar: remove, by its key", "r"),
            drag("autotram: remove a part", tile_at(2, 5), tile_at(2, 4)),
            key("open the road toolbar by autoroad's key", "j"),
            drag("autoroad: along the X axis", tile_at(5, 2), tile_at(0, 2)),
            unseen(key("road toolbar: there is no waypoint", "9")),
            key("road toolbar: one way, by its key", "8"),
            drag("autoroad: a part one way", tile_at(4, 2), tile_at(3, 2)),
            click("editor toolbar: open the trams menu again", 499, 11),
            click("trams menu: choose the second type to convert", 499, 53),
            together(
                "convert the trams, by its key",
                key("", "c"),
                drag("", tile_at(5, 0), tile_at(3, 0)),
            ),
            key("close the tram toolbar", "delete"),
            key("open it again by autotram's key", "u"),
        ),
        ("CmdBuildLongRoad", "CmdRemoveLongRoad", "CmdConvertRoad"),
        save=newgrf_drawing.SAVE,
        newgrf_trams=True,
        editor=True,
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": "[scenedit_maintoolbar]\nbuild_tram = SHIFT+U\n"
            "[roadtoolbar]\nautoroad = 3,GLOBAL+J\n"
            "[tramtoolbar]\nautoroad = 3,GLOBAL+U\n",
        },
    ),
    # The toolbar in two rows of 15 buttons, twice as large, and every button of both.
    "gui-toolbar-split": Script(
        "32bpp-anim",
        (
            click("upper row: end the pause", 21, 22),
            click("upper row: pause", 21, 22),
            click("upper row: fast forward", 63, 22),
            click("upper row: end the fast forward", 63, 22),
            *scaled_entries(
                2,
                ("upper row, map: the map", 105, 28),
                ("trains: the second company", 147, 40),
                ("road vehicles: the second company", 189, 40),
                ("ships: the second company", 231, 40),
                ("aircraft: the second company", 274, 40),
                ("railways: the toolbar", 317, 33),
                ("roads: the toolbar", 360, 33),
                ("waterways: the toolbar", 403, 28),
                ("airports: the toolbar", 446, 33),
                ("landscaping: the toolbar", 489, 33),
            ),
            click("upper row: zoom in", 532, 22),
            click("upper row: zoom out", 575, 22),
            click("upper row: change to the lower one", 618, 22),
            click("lower row: end the pause", 21, 22),
            click("lower row: pause", 21, 22),
            *scaled_entries(
                2,
                ("settings: the transparency options", 63, 78),
                ("lower row, map: the sign list", 105, 58),
                ("save: abandon the game", 147, 48),
                ("towns: the directory", 189, 28),
                ("subsidies: the list", 231, 28),
                ("stations: the second company", 274, 40),
                ("finances: the second company", 317, 40),
                ("companies: the second company", 360, 40),
                ("graphs: the operating profit", 403, 28),
                ("graphs: the income", 403, 38),
                ("graphs: the cargo delivered", 403, 48),
                ("graphs: the performance", 403, 58),
                ("graphs: the company values", 403, 68),
                ("graphs: the cargo payment rates", 403, 78),
                ("graphs: the league table", 403, 88),
                ("graphs: the performance rating", 403, 98),
                ("graphs: the high scores", 403, 108),
                ("industries: the chain", 446, 38),
                ("sound: the music", 489, 28),
                ("messages: the history", 532, 38),
                ("help: the manual", 575, 38),
            ),
            click("lower row: change to the upper one", 618, 22),
        ),
        ("CmdPause",),
        settings={"misc": {"gui_scale": 200}},
        save=COMPANIES_SAVE,
        additions=Additions(),
        shows_folder=True,
    ),
    # The scenario editor's toolbar: each button, menu entry and hotkey, and the object picker
    # with the original's objects. The exit save has the dates of the vehicles and link graphs,
    # which a new starting year shifts.
    "gui-editor-toolbar": Script(
        "32bpp-optimized",
        (
            click("editor toolbar: end the pause", 25, 11, 30),
            click("editor toolbar: fast forward", 47, 11, 30),
            click("editor toolbar: end the fast forward", 47, 11),
            click("editor toolbar: pause", 25, 11),
            *scaled_entries(
                1,
                ("settings: the game options", 69, 28),
                ("settings: the AI settings", 69, 38),
                ("settings: the game script settings", 69, 48),
                ("settings: the NewGRF settings", 69, 58),
                ("settings: the transparency options", 69, 68),
                ("save: a scenario to save", 91, 28),
                ("save: a scenario to load", 91, 38),
                ("save: a heightmap to save", 91, 48),
                ("save: a heightmap to load", 91, 58),
                ("save: abandon the scenario", 91, 68),
                ("map: the map", 333, 28),
                ("map: an extra viewport", 333, 38),
                ("map: the sign list", 333, 48),
                ("map: the town directory", 333, 58),
                ("map: the industry directory", 333, 68),
                ("towns: found a town", 433, 28),
                ("towns: place a house", 433, 38),
                ("roads: the toolbar", 477, 33),
                ("sound: the music", 593, 28),
                ("help: the manual", 615, 38),
                ("help: the script debug window", 615, 68),
                ("help: the screenshots", 615, 78),
            ),
            choose("settings menu: hide the town names", (69, 11), 88),
            click("starting year: one back", 203, 11, 40),
            click("starting year: one on", 308, 11, 40),
            hold("starting year: on by the held button", 308, 11, 60, 40),
            hold("starting year: back by the held button", 203, 11, 90, 40),
            typed_year("a later one", "1987"),
            typed_year("none, which means the default", ""),
            typed_year("the first there is", "0"),
            unseen(click("starting year: no year before the first", 203, 11, 40)),
            typed_year("one after the last, which is the last", "9999999"),
            unseen(click("starting year: no year after the last", 308, 11, 40)),
            typed_year("one between them again", "1962"),
            click("starting year: open the question", 255, 11),
            text("starting year: type one more", "7"),
            key("starting year: cancel", "escape"),
            click("editor toolbar: zoom in", 361, 11, 40),
            click("editor toolbar: zoom out", 383, 11, 40),
            *(
                step
                for what, x in (
                    ("the land generation", 411),
                    ("the industries", 455),
                    ("the waterways", 521),
                    ("the trees", 543),
                )
                for step in (
                    click(f"editor toolbar: open {what}", x, 11),
                    key(f"close {what}", "delete", 40),
                )
            ),
            # The original's objects, in two classes, without a NewGRF.
            click("editor toolbar: open the land generation again", 411, 11),
            click("land generation: open the object picker", 137, 51),
            at_tile(click("main view: build a lighthouse", 540, 300), 99, 62),
            click("object picker: choose the class of transmitters", 231, 78),
            click("object picker: make them a favourite", 348, 94, ctrl=True),
            click("main view: build a transmitter", 540, 340),
            click("object picker: show the used", 378, 60),
            key("close the object picker and the land generation", "delete", 40),
            click("editor toolbar: choose the sign", 565, 11, 40),
            click("main view: place the sign", 300, 300),
            text("sign window: type the name", "Here"),
            key("sign window: accept the name", "return"),
            click("editor toolbar: choose the sign again", 565, 11, 40),
            click("editor toolbar: a second time, which ends it", 565, 11, 40),
            choose("help menu: choose the land query", (615, 11), 28),
            click("main view: query the land", 350, 300),
            key("close the land's window", "delete"),
            choose("help menu: choose the query again, which ends it", (615, 11), 28),
            *(
                step
                for name, hotkey in (
                    ("the game options", "f2"),
                    ("the window for saving", "f3"),
                    ("the land generation", "f4"),
                    ("the industries", "f6"),
                    ("the waterways", "f8"),
                    ("the trees", "f9"),
                    ("the music", "f11"),
                    ("the question before the giant screenshot", "shift+x"),
                    ("the landscaping toolbar", "l"),
                    ("the map", "m"),
                    ("an extra viewport", "v"),
                )
                for step in (
                    key(f"open {name} by its key", hotkey),
                    key(f"close {name}", CLOSED_BY.get(name, "delete"), 40),
                )
            ),
            *(
                step
                for name, hotkey, x, y in (
                    ("towns", "f5", 433, 38),
                    ("roads", "f7", 477, 33),
                )
                for step in (
                    key(f"open the {name} menu by its key", hotkey),
                    click(f"{name} menu: choose an entry", x, y),
                    key(f"close what the {name} menu opened", "delete"),
                )
            ),
            unseen(
                click("editor toolbar: the trams, of which there are none", 499, 11)
            ),
            key("open the empty trams menu by its key", "shift+u"),
            key("close the empty trams menu", "delete"),
            key("end the pause by its key", "f1", 30),
            key("fast forward by its key", "shift+g", 30),
            key("end the fast forward by its key", "shift+g", 30),
            key("pause by the other key", "pause", 30),
            key("choose the sign by its key", "f10", 40),
            key("choose the land query by its key", "f12"),
            click("main view: query more land", 400, 300),
            key("close that land's window", "delete"),
            key("stop placing", "escape"),
            key("zoom in by a key", "equals"),
            key("zoom out by a key", "minus"),
            key("zoom in by another key", "shift+f5"),
            key("zoom out by another key", "shift+f6"),
            key("take the view", "ctrl+s"),
            key("ask for the view zoomed in", "ctrl+p"),
            key("close the question", "delete"),
            key("take the view at the default zoom", "ctrl+d"),
            choose("save menu: exit", (91, 11), 88),
        ),
        ("CmdBuildObjectArea", "CmdPause", "CmdPlaceSign"),
        settings={
            "misc": {"screenshot_format": "bmp"},
            "gui": {"fast_forward_speed_limit": 300},
        },
        save=COMPANIES_SAVE,
        additions=Additions(),
        shows_folder=True,
        editor=True,
        closes=False,
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": """\
[scenedit_maintoolbar]
fastforward = SHIFT+G
build_tram = SHIFT+U
giant_screenshot = SHIFT+X
""",
        },
        favourites=PICKER_GROUPS,
        screenshots=("screenshot.bmp", "screenshot#1.bmp"),
    ),
    # The editor's toolbar in two rows, twice as large.
    "gui-editor-split": Script(
        "32bpp-anim",
        (
            click("upper row: the starting year one back", 18, 22, 40),
            click("upper row: the starting year one on", 228, 22, 40),
            *scaled_entries(
                2,
                ("upper row, map: the town directory", 265, 58),
                ("towns: found a town", 343, 28),
                ("roads: the toolbar", 421, 33),
                held=True,
            ),
            unseen(click("upper row: the trams, of which there are none", 460, 22)),
            *(
                step
                for what, x in (
                    ("the land generation", 304),
                    ("the industries", 382),
                    ("the waterways", 500),
                    ("the trees", 540),
                )
                for step in (
                    click(f"upper row: open {what}", x, 22),
                    key(f"close {what}", "delete", 40),
                )
            ),
            click("upper row: choose the sign", 580, 22, 40),
            click("upper row: choose nothing", 580, 22, 40),
            click("upper row: change to the lower one", 620, 22),
            click("lower row: end the pause", 19, 22),
            click("lower row: pause", 19, 22),
            click("lower row: fast forward", 58, 22),
            click("lower row: end the fast forward", 58, 22),
            *scaled_entries(
                2,
                ("settings: the transparency options", 97, 68),
                ("save: abandon the scenario", 136, 68),
                ("lower row, map: the map", 421, 28),
                ("sound: the music", 540, 28),
                ("help: the manual", 580, 38),
                held=True,
            ),
            click("lower row: the starting year one back", 174, 22, 40),
            click("lower row: the starting year one on", 384, 22, 40),
            click("lower row: type a starting year", 279, 22),
            text("starting year: a digit more", "0"),
            key("starting year: accept", "return"),
            click("lower row: zoom in", 460, 22, 40),
            click("lower row: zoom out", 500, 22, 40),
            *released(
                2,
                ("settings", 97, "delete"),
                ("save", 136, "shift+delete"),
                ("lower row, map", 421, "delete"),
                ("sound", 540, "delete"),
                ("help", 580, "escape"),
            ),
            click("lower row: change to the upper one", 620, 22),
            *released(
                2,
                ("upper row, map", 265, "delete"),
                ("towns", 343, "delete"),
                ("roads", 421, "delete"),
            ),
        ),
        ("CmdPause",),
        settings={
            "misc": {"gui_scale": 200},
            "gui": {"toolbar_dropdown_autoselect": "true"},
        },
        save=COMPANIES_SAVE,
        additions=Additions(),
        shows_folder=True,
        editor=True,
    ),
    "gui-town-industry": Script(
        "8bpp-optimized",
        (
            menu("towns"),
            click("towns menu: open the town directory", 160, 28),
            click("town directory: sort downwards", 40, 43),
            click("town directory: open the sort orders", 135, 43),
            click("town directory: sort by population", 100, 70),
            click("town directory: enter the filter", 175, 43),
            text("town directory: filter", "dun"),
            click("town directory: show the first town", 60, 56, 90),
            click("main view: open the town", 320, 226),
            click("town window: rename the town", 249, 29),
            key("town name: delete the last letter", "backspace", 4),
            key("town name: go to the start", "home", 4),
            # The caret may be in the dark half of its blinking.
            unseen(key("town name: go right", "right", 4)),
            key("town name: delete the second letter", "delete", 4),
            text("town name: type two letters", "ow"),
            key("town name: accept", "return"),
            click("main toolbar: end the pause", 10, 11),
            click("town window: open the local authority", 270, 178),
            click("local authority: close it", 19, 43),
            menu("industries"),
            click("industries menu: open the industry directory", 360, 28),
            click("industry directory: sort downwards", 40, 237),
            drag("industry directory: scroll sideways", (420, 395), (300, 395)),
            click("main view: open the industry", 115, 425),
            pause("the windows follow the running game", 60),
            click("industry directory: scroll to the left by a page", 30, 395),
            click("industry directory: scroll to the right by the arrow", 445, 395),
            hold("industry directory: scroll on by the held arrow", 445, 395, 60),
        ),
        ("CmdRenameTown",),
    ),
    # The window that funds industries, with a setting by which raw ones are only prospected, and one
    # type with badges. The tool stays after a building until something ends it.
    "gui-industry-funding": Script(
        "32bpp-optimized",
        (
            at_tile(
                choose("industries menu: fund one", (MENUS["industries"], 11), 48),
                *(79, 40),
            ),
            wheel("industry funding: scroll by the wheel", 85, 90, -2),
            drag("industry funding: scroll by the bar", (163, 90), (163, 60)),
            click("industry funding: open the chain of the bank", 45, 215),
            click("chain: close it", 6, 229),
            drag("industry funding: make it larger", (163, 215), (190, 320)),
            click("industry funding: choose a coal mine", 80, 59),
            click("industry funding: prospect it", 143, 313),
            click("industry funding: prospect another", 143, 313),
            click(
                "industry funding: choose a factory, which is not prospected", 80, 73
            ),
            click("industry funding: fund it", 143, 313),
            click("main view: fail to build it near another one", *tile_at(-3, 2)),
            move("main view: the tool is still there", 500, 340),
            click("industry funding: choose a sawmill, which keeps the tool", 80, 199),
            click("main view: build it", *tile_at(-1, -3)),
            click("industry funding: choose a forest, which ends the tool", 80, 101),
            double_click("industry funding: prospect an iron ore mine", 80, 115),
            double_click("industry funding: fund the type with badges", 80, 185),
            click("main view: build it", *tile_at(1, 2)),
            click("industry funding: end the tool by its button", 143, 313),
            click("industry funding: take it again", 143, 313),
            key("end the tool", "escape"),
            click("industry funding: open the chain of the chosen type", 60, 313),
            click("chain: close it again", 149, 30),
            menu("settings"),
            click("settings menu: open the game options", 80, 28),
            click("game options: list the languages", 320, 126),
            click(
                "languages: German, by whose names the types are sorted", 160, 339, 30
            ),
            click("game options: close them", 68, 56),
        ),
        ("CmdBuildIndustry",),
        newgrf_badges=True,
        # Of an unreleased build the list of languages says how complete each is, so both games
        # have one revision.
        networked=True,
        files=CLEAR_CONSOLE,
        changes={
            "PATS": {
                0: {
                    **PAUSED_WORK,
                    "construction.raw_industry_construction": 2,
                    "economy.multiple_industry_per_town": 1,
                },
            },
            "PLYR": {0: {"money": 10**9}},
        },
    ),
    # The window that builds industries in the scenario editor. By this setting it does not keep a
    # tool after a building, whether it was built or not, until the console gives the setting its
    # default.
    "gui-industry-editor": Script(
        "32bpp-optimized",
        (
            at_tile(key("open the industries by their key", "f6"), 38, 120),
            click("industries: choose an oil rig", 80, 167),
            click("industries: build it", 123, 217),
            click("main view: where a game would not allow it", *tile_at(0, 0)),
            double_click("industries: build a factory", 80, 97),
            click("main view: fail to build it in the sea", *tile_at(0, 4)),
            by_console("keep the tools", "setting persistent_buildingtools 1"),
            double_click("industries: build another oil rig", 80, 167),
            click("main view: build it", *tile_at(-4, 0)),
            click("main view: build another with the same tool", *tile_at(-6, 2)),
            key("end the tool", "escape"),
            at_tile(click("industries: remove all of them", 85, 56), 92, 70),
            click("question: refuse", 272, 260),
            click("industries: remove all of them after all", 85, 56),
            click("question: confirm", 368, 260),
            click("industries: create random ones", 85, 44),
            click("question: refuse", 272, 260),
            click("industries: create random ones after all", 85, 44),
            click("question: confirm", 368, 260),
            click("industries: choose a coal mine, which shows the numbers", 80, 83),
            click("industries: open the chain", 45, 217),
        ),
        ("CmdBuildIndustry",),
        settings={"gui": {"persistent_buildingtools": "false"}},
        # It is large enough for some random industries.
        save=COMPANIES_SAVE,
        editor=True,
        # The numbers of random ones by density follow the land, which only a new map counts.
        changes={
            "PATS": {
                0: {
                    "difficulty.industry_density": 6,
                    "economy.multiple_industry_per_town": 1,
                }
            }
        },
        files=CLEAR_CONSOLE,
    ),
    # The same on the editor's own map, which has no town. There the tool stays.
    "gui-industry-editor-empty": Script(
        "32bpp-optimized",
        (
            key("open the industries by their key", "f6"),
            click("industries: create random ones", 85, 44),
            click("question: confirm", 368, 260),
            double_click("industries: build a factory", 80, 97),
            click("main view: fail without a town", 400, 350),
            click("main view: fail again, with the same tool", 300, 300),
            key("end the tool", "escape"),
        ),
        settings={"gui": {"persistent_buildingtools": "false"}},
        editor=True,
        loads=False,
    ),
    # The window of an industry whose production the cheat may change, with the original economy, in
    # which it has a level, and with units of time that follow the clock. The last level typed is
    # one whose rounding passes 32 bits.
    "gui-industry-production": Script(
        "32bpp-optimized",
        (
            at_tile(click("main view: open a coal mine", 320, 240), 20, 4),
            click("coal mine: raise the level", 35, 166, 30),
            together("coal mine: raise it to the end", *(click("", 35, 166),) * 2),
            unseen(click("coal mine: no higher level", 35, 166)),
            click("coal mine: lower the level", 22, 166),
            together("coal mine: lower it to the end", *(click("", 22, 166),) * 4),
            unseen(click("coal mine: no lower level", 22, 166)),
            click("coal mine: type a level", 100, 166),
            key("level: leave it", "escape"),
            type_in("coal mine: type 100", (100, 166), "100"),
            type_in("coal mine: type letters", (100, 166), "abc"),
            type_in("coal mine: type nothing", (100, 166), ""),
            type_in("coal mine: type 134217728", (100, 166), "134217728"),
            type_in("coal mine: type 0", (100, 166), "0"),
            type_in("coal mine: type a level above all", (100, 166), "9999"),
            wheel("coal mine: zoom out", 130, 84, -1),
            wheel("coal mine: zoom in", 130, 84, 2),
            drag(
                "coal mine: fail to move its view", (130, 84), (170, 100), button=RIGHT
            ),
            drag("coal mine: make it larger", (254, 183), (330, 260)),
            click("coal mine: shade it", 302, 30),
            click("coal mine: unshade it", 302, 30),
            click("coal mine: open the chain", 80, 260),
            click("coal mine: open its graph", 250, 260),
            click("coal mine: close it with the graph", 6, 30),
            key("close the chain", "delete"),
            at_tile(click("main view: open a refinery with a text", 320, 240), 85, 15),
            at_tile(move("main view: far away", 500, 300), 40, 60),
            click("refinery: go there", 213, 30, 30),
            with_ctrl(click("refinery: open a view of it", 213, 30)),
            key("close both windows", "delete"),
            at_tile(click("main view: open one that will close", 320, 240), 83, 21),
        ),
        save=LATER_SAVE,
        files=CLEAR_CONSOLE,
        changes={
            "PATS": {
                0: {
                    **PAUSED_WORK,
                    "economy.type": 0,
                    "economy.timekeeping_units": 1,
                    "economy.industry_cargo_scale": 50,
                }
            },
            "CHTS": {0: {"setup_prod.value": 1}},
            "INDY": {1: {"prod_level": 0}},
        },
        changed_by=with_industry_text,
    ),
    # The texts of `newgrf_industries.py` in the three windows of industries, from right to left,
    # where the names of the files' types stand among those of the language. With the smooth economy
    # the cheat changes the rate of each cargo.
    "gui-industry-texts": Script(
        "32bpp-optimized",
        (
            at_tile(choose("industries menu: fund one", (335, 11), 48), 79, 40),
            drag("industry funding: make it larger", (443, 227), (420, 434)),
            click("industry funding: choose one that is not available", 560, 213),
            click("industry funding: choose the old mill", 560, 227),
            click("industry funding: fund it", 470, 423),
            click("main view: build it", *tile_at(0, -2)),
            click("industry funding: choose the old quarry", 560, 241),
            click("main view: build it", *tile_at(0, 0)),
            click("industry funding: choose one with unknown answers", 560, 255),
            click("main view: build it", *tile_at(2, 0)),
            click("industry funding: choose one with every answer", 560, 269),
            click("main view: build it", *tile_at(0, 2)),
            click("industry funding: choose one with many cargoes", 560, 283),
            click("main view: build it", *tile_at(2, 2)),
            click("industry funding: choose one that shows its stock", 560, 297),
            click("main view: build it", *tile_at(-2, 0)),
            click("industry funding: the first again, which ends the tool", 560, 213),
            click("main toolbar: end the pause, until it is available", 629, 11, 300),
            click("main toolbar: pause again", 629, 11),
            key("close the industry funding", "delete"),
            click("main view: open the old mill", *tile_at(0, -2)),
            key("close the old mill", "delete"),
            click("main view: open the old quarry", *tile_at(0, 0)),
            click("old quarry: raise its rate from nothing", 602, 147, 30),
            together("old quarry: raise it to the end", *(click("", 602, 147),) * 8),
            unseen(click("old quarry: no higher rate", 602, 147)),
            click("old quarry: lower the rate", 614, 147),
            type_in("old quarry: type an amount", (480, 147), "804"),
            type_in("old quarry: type one above all", (480, 147), "9999"),
            key("close the old quarry", "delete"),
            click("main view: open the one with unknown answers", *tile_at(2, 0)),
            key("close it", "delete"),
            click("main view: open the one with every answer", *tile_at(0, 2)),
            click("works: raise its level, as it keeps a stock", 602, 224),
            key("close the works", "delete"),
            click("main view: open the one with many cargoes", *tile_at(2, 2)),
            click("works: raise the rate of the third cargo", 602, 248),
            click("works: lower the rate of the last cargo", 614, 280),
            key("close the works again", "delete"),
            click("main view: open the one that shows its stock", *tile_at(-2, 0)),
            key("close it again", "delete"),
            choose("industries menu: open the directory", (335, 11), 28),
            drag(
                "directory: those that accept coal, which one refuses",
                (530, 56),
                (530, 168),
            ),
            drag("directory: of them those that produce goods", (300, 56), (300, 128)),
        ),
        ("CmdBuildIndustry",),
        newgrf_industries=True,
        complaints=("0x37", "0x38", "0x3A", "0x400", "0x500"),
        settings={"misc": {"language": "hebrew.lng"}},
        files=CLEAR_CONSOLE,
        changes={
            "PATS": {
                0: {**PAUSED_WORK, "construction.raw_industry_construction": 1},
            },
            "PLYR": {0: {"money": 10**9}},
            "CHTS": {0: {"setup_prod.value": 1}},
        },
    ),
    # The directory of industries: each order both ways, the two filters by a cargo, alone and
    # together, the one by a name, and a list that is built only now and then: it stays filtered
    # when the filters are reset, and it can name an industry that is gone.
    "gui-industry-directory": Script(
        "32bpp-optimized",
        (
            choose(
                "industries menu: open the directory", (MENUS["industries"], 11), 28
            ),
            wheel("directory: scroll by the wheel", 225, 120, -3),
            drag("directory: scroll by the bar", (457, 70), (457, 130)),
            hold("directory: scroll to the right by the arrow", 443, 201, 30),
            click("directory: turn the names around", 36, 44),
            drag("directory: make it larger", (457, 201), (610, 455)),
            *(
                step
                for place, order in enumerate(DIRECTORY_ORDERS[1:], 1)
                for step in (
                    drag(
                        f"directory: sort by {order}", (113, 44), (113, 56 + 10 * place)
                    ),
                    click(f"directory: turn the {order} around", 36, 44),
                )
            ),
            filter_directory("accept", "grain"),
            filter_directory("produce", "goods"),
            filter_directory("accept", "all"),
            filter_directory("produce", "livestock"),
            drag("directory: sort by production", (113, 44), (113, 76)),
            filter_directory("produce", "none"),
            filter_directory("accept", "none"),
            filter_directory("produce", "all"),
            key("directory: enter the filter by its key", "f"),
            text("directory: filter by a name", "ton"),
            click("directory: show the first one", 60, 70, 30),
            with_ctrl(click("directory: open a view of the second", 60, 80)),
            key("close the view and the directory", "delete"),
            choose("industries menu: open it again", (MENUS["industries"], 11), 28),
            filter_directory("accept", "none"),
            click("directory: make it stay", 457, 30),
            key("open the rail toolbar", "a"),
            key("rail toolbar: choose the demolition", "6"),
            drag("main view: remove a mine", (290, 245), (320, 255), 30),
            menu("settings"),
            click("settings menu: open the game options", 80, 28),
            click("game options: turn to graphics", 240, 81),
            click("game options: double the interface size", 283, 127, 30),
            key("close the windows, but for the directory", "delete"),
            click("directory: turn it around", 71, 88),
        ),
        ("CmdClearArea",),
        save=COMPANIES_SAVE,
        files=CLEAR_CONSOLE,
        changes={
            "CHTS": {0: {"magic_bulldozer.value": 1}},
            "DATE": {0: {"pause_mode": 1}},
            "INDY": TRANSPORTED,
        },
    ),
    # Industry chain window (#1514 PR 2-s): Temperate industry/cargo modes, 3-cargo Factory
    # diagonal/vertical/label clicks, tooltips (shown & suppressed), Farm num_cargoes == 0 &
    # Steel other_accepted stub, Oil Rig absent Passengers stub, Notify smallmap & break link,
    # and reopen from toolbar while open.
    "gui-industry-chain": Script(
        "32bpp-optimized",
        (
            menu("industries"),
            click("industries menu: open industry chains", MENUS["industries"], 38),
            # Choose Factory (3 accepted cargoes: Grain, Livestock, Steel; Houses customer).
            choose("industry chain: select Factory", (350, 179), 213),
            # Scroll by wheel and scrollbar while at default 2-row height, then resize larger
            # to 3 rows and back down/up.
            wheel("industry chain: scroll down by wheel", 240, 100, -1),
            wheel("industry chain: scroll up by wheel", 240, 100, 1),
            drag("industry chain: scroll down by scrollbar", (490, 90), (490, 140)),
            drag("industry chain: scroll up by scrollbar", (490, 140), (490, 70)),
            drag("industry chain: resize larger to 3 rows", (490, 179), (490, 240)),
            drag("industry chain: resize smaller to 2 rows", (490, 229), (490, 170)),
            drag(
                "industry chain: resize larger again to 3 rows", (490, 179), (490, 240)
            ),
            # Tooltips while Factory is central: supplier shown, central Factory suppressed,
            # Houses suppressed, cargo line shown.
            right_click("industry chain: tooltip on supplier Farm (shown)", 75, 90, 10),
            unseen(
                right_click(
                    "industry chain: tooltip on central Factory (suppressed)",
                    250,
                    140,
                    10,
                )
            ),
            unseen(
                right_click(
                    "industry chain: tooltip on Houses (suppressed)", 415, 90, 10
                )
            ),
            right_click(
                "industry chain: tooltip on Grain cargo bar (shown)", 153, 118, 10
            ),
            # Interior diagonal clicks in Factory's 3-cargo column (col 1, between bars 0 & 1):
            # (1) row=1, col=1 (row == col boundary): supp_cargoes[1]=0, cust_cargoes[1]=1 -> no-op.
            unseen(
                click(
                    "industry chain: interior diagonal row==col on Steel Mill/Factory (no-op)",
                    157,
                    141,
                )
            ),
            # (2) row=0, col=1 (row < col customer side): cust_cargoes[0]=1, supp_cargoes[0]=0 -> Grain.
            click(
                "industry chain: interior diagonal row<col customer click (Grain)",
                157,
                128,
            ),
            # Click Factory in Grain cargo mode to return to Factory.
            click("industry chain: click Factory from Grain cargo view", 390, 90),
            # (3) row=2, col=1 (row >= col supplying side): supp_cargoes[2]=1 -> Steel.
            click(
                "industry chain: interior diagonal row>=col supplier click (Steel)",
                157,
                154,
            ),
            # Return to Factory via dropdown, then click vertical Livestock bar and Goods label.
            choose("industry chain: select Factory again", (350, 229), 263),
            click("industry chain: click vertical Livestock bar", 162, 118),
            choose("industry chain: select Factory for label click", (350, 229), 263),
            click(
                "industry chain: click Goods cargo label (CFT_CARGO_LABEL)", 260, 178
            ),
            # Return to Factory, click Farm (0 accepted cargoes -> num_cargoes == 0; Factory
            # customer has Steel other_accepted stub), then click the Steel stub -> Steel cargo mode.
            choose("industry chain: select Factory for Farm click", (350, 229), 263),
            click("industry chain: click supplier Farm (num_cargoes == 0)", 75, 90),
            click("industry chain: click Factory other_accepted Steel stub", 352, 104),
            # In Steel cargo mode: right-click tooltip on current cargo is suppressed.
            unseen(
                right_click(
                    "industry chain: tooltip on current Steel cargo (suppressed)",
                    245,
                    90,
                    10,
                )
            ),
            # Cargo dropdown -> Oil (item 7 after Passengers, Mail, Coal, Goods, Grain, Iron Ore, Livestock):
            # verify Oil Rig's Passengers stub is absent (INVALID_CARGO popped first by HasBit).
            choose("industry chain: select Oil from cargo dropdown", (441, 229), 314),
            # Toggle Link to smallmap (opens smallmap in Industries mode), bring chain window
            # above smallmap (leaving smallmap legend and buttons visible below), switch to
            # Power Station (updates smallmap and tests 0 produced cargoes), then click None
            # in smallmap to break the link (raises WID_IC_NOTIFY).
            click("industry chain: enable Link to smallmap", 44, 229),
            click("industry chain: raise above smallmap", 235, 30),
            choose(
                "industry chain: select Power Station (updates smallmap)",
                (350, 229),
                333,
            ),
            click("smallmap: click None to break industry chain link", 45, 344),
            # Reopen Industry Chains from toolbar while already open (BringWindowToFrontById + InvalidateData).
            choose(
                "industries menu: reopen chain window while open",
                (MENUS["industries"], 11),
                38,
            ),
        ),
        settings={"gui": {"hover_delay_ms": 0}},
        save=LATER_SAVE,
        newgrf_chain_house=True,
    ),
    # Industry chain window in Hebrew RTL (#1514 PR 2-s) on Arctic climate: Food Processing Plant
    # and Printing Works (Arctic houses via ClimateSubarctic*), RTL column order, legend blob,
    # stubs, clicks, tooltip, and Notify smallmap.
    "gui-industry-chain-rtl": Script(
        "32bpp-optimized",
        (
            click("main toolbar RTL: open industries menu", 325, 11, 4),
            click("industries menu RTL: open industry chains", 325, 38),
            # Select Food Processing Plant (item 9: Livestock + Wheat -> Food -> Houses).
            choose("industry chain RTL: select Food Processing Plant", (359, 190), 294),
            # Right-click tooltip on supplier (shown) and central industry (suppressed) in RTL.
            right_click("industry chain RTL: tooltip on supplier (shown)", 575, 84, 10),
            unseen(
                right_click(
                    "industry chain RTL: tooltip on central industry (suppressed)",
                    440,
                    121,
                    10,
                )
            ),
            # Click supplier Farm on the right in RTL (shows other_accepted stub on left).
            click("industry chain RTL: click supplier Farm", 575, 84),
            # Return to Food Processing Plant, click Livestock vertical cargo line in RTL.
            choose(
                "industry chain RTL: select Food Processing Plant again",
                (359, 190),
                294,
            ),
            click("industry chain RTL: click Wheat cargo bar in RTL", 509, 120),
            # Select Printing Works (Houses accept Goods) and click Goods cargo label in RTL.
            choose("industry chain RTL: select Printing Works", (359, 190), 213),
            click("industry chain RTL: click Goods cargo label in RTL", 440, 152),
            choose("industry chain RTL: select Printing Works again", (359, 190), 213),
            # Enable Link to smallmap in RTL, drag smallmap down and raise chain window above it,
            # switch to Food Processing Plant (updates smallmap), then click Disable all to break link.
            click("industry chain RTL: enable Link to smallmap", 587, 190),
            drag("smallmap RTL: drag down below industry chain", (398, 30), (398, 160)),
            click("industry chain RTL: raise above smallmap", 444, 30),
            choose(
                "industry chain RTL: select Food Processing Plant (updates smallmap)",
                (359, 190),
                294,
            ),
            click("smallmap RTL: click Disable all to break link", 530, 459),
        ),
        settings={"misc": {"language": "hebrew.lng"}, "gui": {"hover_delay_ms": 0}},
        save=ROOT / "migration/saves/community-arctic-1970.sav",
        changes={"DATE": {0: {"pause_mode": 1}}},
    ),
    # Industry chain window on Tropic climate (#1514 PR 2-s): Water Tower, Food Processing Plant,
    # Factory (12 cargoes, Tropic ClimateSubtropic houses accepting Food/Goods), and cargo dropdown.
    "gui-industry-chain-tropic": Script(
        "32bpp-optimized",
        (
            key("pause", "f1"),
            choose(
                "industries menu: open industry chains", (MENUS["industries"], 11), 38
            ),
            choose("industry chain tropic: select Water Tower", (333, 179), 313),
            choose(
                "industry chain tropic: select Food Processing Plant", (333, 179), 243
            ),
            drag("industry chain tropic: resize larger", (490, 179), (490, 240)),
            choose("industry chain tropic: select Factory", (333, 229), 273),
            click("industry chain tropic: open cargo dropdown", 441, 229),
            click("industry chain tropic: choose Water from cargo dropdown", 441, 353),
        ),
        settings={"game_creation": {"landscape": "tropic"}},
        seed=1514,
    ),
    # Industry chain window on Toyland climate (#1514 PR 2-s): Toy Factory, Sweet Factory,
    # Fizzy Drink Factory (Toyland ClimateToyland houses accepting Sweets/Fizzy Drinks,
    # multi-cargo connections & stubs).
    "gui-industry-chain-toyland": Script(
        "32bpp-optimized",
        (
            key("pause", "f1"),
            choose(
                "industries menu: open industry chains", (MENUS["industries"], 11), 38
            ),
            choose("industry chain toyland: select Toy Factory", (337, 179), 283),
            drag("industry chain toyland: resize larger", (490, 179), (490, 240)),
            choose("industry chain toyland: select Sweet Factory", (337, 229), 313),
            choose(
                "industry chain toyland: select Fizzy Drink Factory", (337, 229), 283
            ),
            choose(
                "industry chain toyland: select Cola from cargo dropdown",
                (440, 229),
                295,
            ),
        ),
        settings={"game_creation": {"landscape": "toyland"}},
        seed=1514,
    ),
    # Subsidies window (#1514 PR 2-s): calendar expiry, Industry/Town source combinations,
    # offered & awarded scrolling/resizing, header/blank no-ops, src->dst click fallback,
    # Ctrl+click two viewports, and live month-rollover expiry to "None" with num == 0 click.
    "gui-subsidies": Script(
        "32bpp-optimized",
        (
            menu("subsidies"),
            click("subsidies menu: open subsidies list", MENUS["subsidies"], 28),
            # Cover with town directory, then raise subsidies via F6 hotkey.
            key("open town directory over subsidies", "f5"),
            drag("drag town directory over subsidies", (100, 146), (100, 50)),
            key("raise subsidies window by F6", "f6"),
            # Resize to minimum (5 lines) so scrollbar is active, scroll by wheel & scrollbar,
            # then resize larger to show all 9 lines.
            drag("subsidies: resize to minimum height", (493, 133), (493, 60)),
            wheel("subsidies: scroll down by wheel", 240, 65, -3),
            wheel("subsidies: scroll up by wheel", 240, 65, 2),
            drag("subsidies: scroll down by scrollbar", (493, 60), (493, 78)),
            drag("subsidies: scroll back to top by scrollbar", (493, 78), (493, 50)),
            drag("subsidies: resize larger to show all rows", (493, 84), (493, 155)),
            # Click headers and blank line (no-ops).
            unseen(click("subsidies: click offered header (no-op)", 120, 45)),
            unseen(click("subsidies: click blank separator line (no-op)", 120, 75)),
            unseen(click("subsidies: click subsidised header (no-op)", 120, 85)),
            # Click offered Industry->Town row twice: scrolls to src (Industry), then dst (Town).
            click("subsidies: click offered Industry->Town (scroll to src)", 120, 55),
            click(
                "subsidies: click offered Industry->Town again (scroll to dst)",
                120,
                55,
            ),
            # Click awarded Industry->Industry row twice: scrolls to src, then dst.
            click(
                "subsidies: click awarded Industry->Industry (scroll to src)", 120, 95
            ),
            click(
                "subsidies: click awarded Industry->Industry again (scroll to dst)",
                120,
                95,
            ),
            # Ctrl+click an offered Town->Town row: opens two extra viewports (src, then dst).
            with_ctrl(
                click("subsidies: Ctrl+click Town->Town opens two viewports", 120, 65)
            ),
            click("close second extra viewport", 19, 43),
            click("close first extra viewport", 346, 207),
            # Shrink to 7 visible rows (below the 9-row count) before month rollover so
            # OnInvalidateData must update the scrollbar count from 9 to 7 (full thumb).
            drag(
                "subsidies: shrink to 7 rows before rollover",
                (493, 154),
                (493, 104),
            ),
            # Unpause across month boundary (Jan 31 -> Feb 1): both offered subsidies and one
            # awarded subsidy expire (OnInvalidateData from game thread).
            key("unpause across month rollover", "f1", wait=12),
            key("pause after month rollover", "f1"),
            # Click "None" under Offered (no-op), then click first awarded row under "None"
            # (exercises num == 0 branch in OnClick).
            unseen(click("subsidies: click None under offered (no-op)", 120, 55)),
            click("subsidies: click awarded row below None (num == 0 branch)", 120, 85),
        ),
        commands=("CmdPause",),
        save=ROOT / "migration/saves/grok-159-001.sav",
        changed_by=played_by(0),
        changes={
            "DATE": {
                0: {
                    "date": 727959,
                    "economy_date": 727959,
                    "date_fract": 72,
                    "economy_date_fract": 72,
                    "pause_mode": 1,
                }
            },
            "PATS": {
                0: {
                    "linkgraph.distribution_pax": 1,
                    "linkgraph.distribution_mail": 1,
                    "linkgraph.distribution_armoured": 1,
                    "linkgraph.distribution_default": 1,
                }
            },
            "SUBS": {
                0: {
                    "cargo_type": 1,
                    "remaining": 8,
                    "awarded": 0,
                    "src_type": 0,
                    "dst_type": 0,
                    "src": 0,
                    "dst": 1,
                },
                1: {
                    "cargo_type": 0,
                    "remaining": 1,
                    "awarded": 0,
                    "src_type": 1,
                    "dst_type": 1,
                    "src": 14,
                    "dst": 1,
                },
                2: {
                    "cargo_type": 5,
                    "remaining": 3,
                    "awarded": 0,
                    "src_type": 0,
                    "dst_type": 1,
                    "src": 5,
                    "dst": 2,
                },
                3: {
                    "cargo_type": 5,
                    "remaining": 1,
                    "awarded": 255,
                    "src_type": 0,
                    "dst_type": 1,
                    "src": 5,
                    "dst": 15,
                },
                4: {
                    "cargo_type": 0,
                    "remaining": 7,
                    "awarded": 0,
                    "src_type": 1,
                    "dst_type": 1,
                    "src": 9,
                    "dst": 13,
                },
                5: {
                    "cargo_type": 2,
                    "remaining": 1,
                    "awarded": 255,
                    "src_type": 1,
                    "dst_type": 1,
                    "src": 11,
                    "dst": 13,
                },
            },
        },
    ),
    # Subsidies window in wallclock units and Hebrew RTL (#1514 PR 2-s).
    "gui-subsidies-wallclock": Script(
        "32bpp-optimized",
        (
            key("open subsidies by F6", "f6"),
            click("subsidies RTL: click offered Industry->Industry (src)", 400, 55),
            click(
                "subsidies RTL: click offered Industry->Industry again (dst)", 400, 55
            ),
            click("subsidies RTL: click awarded Town->Town (src)", 400, 85),
            click("subsidies RTL: click awarded Town->Town again (dst)", 400, 85),
            with_ctrl(click("subsidies RTL: Ctrl+click offered row", 400, 55)),
        ),
        settings={"misc": {"language": "hebrew.lng"}},
        save=LATER_SAVE,
        changes={"PATS": {0: {"economy.timekeeping_units": 1}}},
    ),
    # The station picker, first by its key without a toolbar, with the stations of the first-party
    # file: their sizes, corrected in each way there is, names that need a larger window, filters,
    # favourites and modes, and one placed at a fixed size.
    "gui-rail-station": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(key("open the station picker by its global key", "j"), 77, 36),
            click("station picker: choose the class of the file", 67, 78),
            click("station picker: two tracks, which corrects the length", 44, 214),
            *not_allowed("a class", click("", 67, 78)),
            *not_allowed(
                "a length",
                click("", 74, 252),
                click("", 67, 78),
                click("", 59, 239),
            ),
            *not_allowed(
                "the drag button",
                click("", 74, 252),
                click("", 67, 78),
                click("", 74, 252),
            ),
            click("station picker: a station without any length", 253, 94),
            click("station picker: one whose badges need more room", 185, 146),
            unseen(click("station picker: one that is not available", 253, 146)),
            click("station picker: the other direction", 109, 170),
            click("station picker: show the coverage", 105, 276),
            click("station picker: hide the coverage", 45, 276),
            click("station picker: make one a favourite", 253, 94, ctrl=True),
            click("station picker: the first is one no more", 185, 94, ctrl=True),
            click("station picker: show the used", 216, 60),
            click("station picker: and the saved", 260, 60),
            click("station picker: only the saved", 216, 60),
            click("station picker: no longer the saved", 260, 60),
            click("station picker: choose the class, which ends showing all", 67, 78),
            unseen(key("station picker: enter the filter of stations", "ctrl+j", 4)),
            text("station picker: filter by the name of a badge", "fancy"),
            unseen(key("station picker: enter the filter of classes", "ctrl+j", 4)),
            text("station picker: filter the classes", "defa"),
            click("station picker: clear the filter of classes", 143, 46),
            click("station picker: clear the filter of stations", 281, 46),
            click("station picker: close it", 6, 29),
            together(
                "open the picker from the toolbar",
                key("", "a"),
                key("", "9"),
            ),
            move("station picker: over the ground", *tile_at(5, -2)),
            click("main view: build a station of that size", *tile_at(5, -2)),
            together(
                "rail toolbar: remove, which selects one tile",
                click("", 607, 49),
                move("", *tile_at(4, -1)),
            ),
            click("rail toolbar: build again", 607, 49),
            click("station picker: the first direction", 326, 208),
            click("main view: build another", *tile_at(8, 1)),
            at_tile(
                click("main view: fail to build on a road", *tile_at(8, 0)), 45, 17
            ),
        ),
        ("CmdBuildRailStation",),
        save=LATER_SAVE,
        additions=Additions(),
        pickers="all",
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        settings={"gui": {"default_rail_type": 1}},
        files={
            **CLEAR_CONSOLE,
            "favs.cfg": favourites("stations", "504B3133|0", "504b3133|3"),
            "hotkeys.cfg": "[buildrailstation]\nfocus_filter_box = F,CTRL+J,GLOBAL+J\n",
        },
    ),
    # Each tool of the rail toolbar, by its button or its key, and each way to remove. The toolbar is
    # linked to the one for landscaping, and opens on the type most in use until electrified rail
    # goes away under it.
    "gui-rail-toolbar": Script(
        "32bpp-optimized",
        (
            wheel("main view: zoom in", 450, 200, 1),
            at_tile(
                key("open the toolbar of the most used type by autorail's key", "a"),
                *(77, 36),
            ),
            drag("autorail: along the X axis", tile_at(0, 0), tile_at(5, 0)),
            together(
                "rail along the Y axis, by its key",
                key("", "4"),
                drag("", tile_at(2, 2), tile_at(2, 8)),
            ),
            click("rail toolbar: choose the vertical rail", 138, 49),
            drag("vertical rail: build it", (512, 220), (512, 290)),
            together(
                "horizontal rail, by its key",
                key("", "3"),
                drag("", (480, 180), (580, 180)),
            ),
            together(
                "demolish the vertical rail, by its key",
                key("", "6"),
                drag("", (512, 230), (512, 260)),
            ),
            key("rail toolbar: choose the depot", "7"),
            click("main view: a depot at the end of a line", *tile_at(6, 0)),
            click("rail depot: to the north-east", 231, 102),
            click("main view: turn it to the line", *tile_at(6, 0)),
            click("main view: a depot beside the other line", *tile_at(3, 5)),
            click("rail depot: to the south-west", 163, 154),
            click("main view: a depot opposite it", *tile_at(1, 5)),
            key("rail toolbar: choose the waypoint", "8"),
            click("main view: build a waypoint", *tile_at(2, 7)),
            click("rail toolbar: end the waypoint, with Ctrl", 296, 49, ctrl=True),
            click("rail toolbar: waypoints, to remove", 296, 49, ctrl=True),
            drag("main view: remove the waypoint", tile_at(2, 7), tile_at(2, 8)),
            key("rail toolbar: choose the station", "9"),
            drag("main view: build a station", tile_at(4, 6), tile_at(5, 8)),
            key("rail toolbar: end the station", "9"),
            click("rail toolbar: stations, to remove", 328, 49, ctrl=True),
            drag("main view: remove part of it", tile_at(4, 6), tile_at(4, 7)),
            key("rail toolbar: choose the rail along the X axis", "2"),
            click("rail toolbar: remove", 449, 49),
            drag("rail along X: remove a part", tile_at(1, 0), tile_at(2, 0)),
            key("rail toolbar: choose autorail", "5"),
            click("autorail: remove one with Ctrl", *tile_at(4, 0), ctrl=True),
            key("rail toolbar: choose the bridge", "b"),
            drag("main view: drag a bridge", tile_at(0, 3), tile_at(0, 7)),
            click("bridges: choose the second", 500, 383),
            click("main view: replace it from its end", *tile_at(0, 7)),
            click("bridges: choose the first", 500, 359),
            together(
                "convert to monorail, by its key",
                tool("", "railways", 73),
                key("", "c"),
                drag("", tile_at(3, 0), tile_at(5, 0)),
            ),
            with_ctrl(
                drag("convert a diagonal", tile_at(1, 4), tile_at(3, 4)),
            ),
            tool("railways menu: electrified rail", "railways", 53),
            by_console("no more electrified rail", "setting disable_elrails 1"),
            key("rail toolbar: choose the tunnel", "t"),
            at_tile(click("main view: build a tunnel", 320, 240), 78, 87),
        ),
        (
            *("CmdBuildRailroadTrack", "CmdClearArea", "CmdBuildTrainDepot"),
            *("CmdBuildSingleRail", "CmdRemoveSingleRail", "CmdRemoveRailroadTrack"),
            *("CmdBuildRailWaypoint", "CmdRemoveFromRailWaypoint"),
            *("CmdBuildRailStation", "CmdRemoveFromRailStation"),
            *("CmdBuildBridge", "CmdBuildTunnel", "CmdConvertRail"),
        ),
        save=LATER_SAVE,
        additions=Additions(),
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        changed_by=electrified,
        settings={"gui": {"default_rail_type": 2, "link_terraform_toolbar": "true"}},
        files=CLEAR_CONSOLE,
    ),
    # Stations and waypoints joined to another one or kept apart, in the window that asks.
    "gui-rail-joining": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(key("open the rail toolbar by autorail's key", "a"), 77, 36),
            drag("autorail: a line", tile_at(8, 3), tile_at(2, 3)),
            key("rail toolbar: choose the station", "9"),
            together(
                "station picker: a station of the file",
                click("", 352, 116),
                click("", 470, 184),
            ),
            drag("main view: build a station", tile_at(3, -2), tile_at(3, -4)),
            with_ctrl(
                drag("main view: ask what to join", tile_at(5, -2), tile_at(5, -3))
            ),
            click("join window: that station", 90, 56),
            with_ctrl(drag("main view: ask once more", tile_at(7, -2), tile_at(7, -3))),
            click("join window: build it apart", 90, 42),
            with_ctrl(
                drag("main view: ask a third time", tile_at(8, -1), tile_at(8, -1))
            ),
            click("station picker: the other direction, which ends it", 394, 208),
            key("rail toolbar: choose the waypoint", "8"),
            click("waypoint picker: choose the class of the file", 352, 116),
            click("main view: build a waypoint", *tile_at(8, 3)),
            with_ctrl(click("main view: ask what to join", *tile_at(6, 3))),
            click("join window: that waypoint", 90, 56),
            with_ctrl(click("main view: ask what to join again", *tile_at(5, 3))),
            click("waypoint picker: the other one, which ends it", 538, 132),
            click("waypoint picker: make it a favourite", 538, 132, ctrl=True),
            with_ctrl(click("main view: ask with the other one", *tile_at(5, 3))),
            # The selection is read when the window answers.
            click("waypoint picker: show the used, without the chosen", 499, 98),
            by_console("choose one that is there", "reload_newgrfs"),
            click("join window: build it apart, with the other one", 90, 42),
            # Build 3 parallel X-axis tracks under a bridge: 3-platform Signpost falls back to
            # default pieces (0, 2, 0) and fails under the bridge, while 2-platform Signpost uses
            # its custom bridgeable layout (pieces 0 and 6) and succeeds.
            together(
                "rail along X: three parallel tracks for bridgeable waypoint check",
                key("", "2"),
                drag("", tile_at(1, 5), tile_at(3, 5)),
                drag("", tile_at(1, 6), tile_at(3, 6)),
                drag("", tile_at(1, 7), tile_at(3, 7)),
            ),
            key("rail toolbar: choose the bridge", "b"),
            drag(
                "main view: drag a bridge across the three tracks",
                tile_at(2, 4),
                tile_at(2, 8),
            ),
            click("bridges: choose the first bridge", 500, 383),
            click("rail toolbar: choose the waypoint", 452, 49),
            click("waypoint picker: choose Picker posts", 352, 116),
            click("waypoint picker: choose Signpost", 470, 132),
            drag(
                "main view: 3-platform Signpost fails under bridge",
                tile_at(2, 5),
                tile_at(2, 7),
            ),
            drag(
                "main view: 2-platform custom Signpost succeeds under bridge",
                tile_at(2, 5),
                tile_at(2, 6),
            ),
        ),
        ("CmdBuildRailStation", "CmdBuildRailWaypoint", "CmdBuildBridge"),
        save=LATER_SAVE,
        additions=Additions(),
        pickers="all",
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        settings={"gui": {"newgrf_developer_tools": "true"}},
        files={**CLEAR_CONSOLE, "favs.cfg": favourites("waypoints", "504B3133|4")},
        check_save=lambda path: _check_rail_joining_waypoints(path),
    ),
    # Reloading a save whose rail station holds a reordered active GRF spec (slot 1) and a
    # missing GRF spec (slot 2) rebinds slot 1 by `(grfid, localidx)`, resolves cargo-dependent
    # real sprite groups with `DivByStationSize` on both sides of `cargo_threshold`, skips reserved
    # slot 2 to allocate slot 3 when joining a second spec, and then removes the NewGRF live so
    # `ReloadNewGRFData` must clear populated `cached_anim_triggers` and `cached_cargo_triggers`
    # before unpausing through tile-loop and cargo activity.
    "gui-station-definitions-reload": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(key("open the rail toolbar by autorail's key", "a"), 62, 22),
            key("rail toolbar: choose the station", "9"),
            together(
                "station picker: select Endless hall (local 1, first in Picker halls)",
                click("", 352, 116),
                click("", 470, 132),
            ),
            click("main view: join local 1 tile to STNN[29]", *tile_at(4, -2)),
            key("close the rail toolbar", "delete"),
            choose("settings menu: open NewGRF settings", (52, 11), 58),
            click("active: select newgrf-pickers to remove", 150, 122),
            click("active: remove newgrf-pickers", 133, 210),
            click("apply changes: open confirmation", 516, 408),
            click("confirmation: answer Yes to reload NewGRFs", 367, 275),
            click("NewGRF settings: close after live reload", 78, 52),
            click(
                "main toolbar: unpause to exercise tile loop and cargo triggers",
                10,
                11,
                300,
            ),
            click("main toolbar: pause", 10, 11),
        ),
        ("CmdBuildRailStation", "CmdPause"),
        save=newgrf_drawing.SAVE,
        pickers="reordered stations",
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        settings={"gui": {"scenario_developer": "true"}},
        changed_by=newgrf_pickers.reordered_stations_save,
        files=CLEAR_CONSOLE,
        check_save=lambda path: _check_station_definitions_reload(path),
    ),
    # Station coverage texts (passengers/non-passengers/all), highlight redraw checks,
    # waypoint coverage adjacency, and SelectStationWindow interactions (hover, scroll,
    # resize, defsize, deleted station inside area and strict spread limit, abort/reopen,
    # unbuildable tile, and distant_join_stations disabled).
    "gui-station-join": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            # Coverage texts over a tile near town houses and a steel mill: accepts & supplies
            # both passengers and non-passengers.
            at_tile(key("open the road toolbar by autoroad's key", "j"), 65, 31),
            key("road toolbar: choose the bus station", "6"),
            move("bus picker: hover over town and industry", *tile_at(2, 0)),
            key("road toolbar: choose the lorry station", "7"),
            move("lorry picker: hover beside the industry", *tile_at(2, 1)),
            key("open the rail toolbar by autorail's key", "a"),
            key("rail toolbar: choose the station", "9"),
            move("rail picker: hover over town and industry", *tile_at(2, 0)),
            # Build 5 split rail stations, a rail waypoint, and a road waypoint on the plateau.
            at_tile(
                together(
                    "main view: build 5 split stations and lines for waypoints",
                    click("", *tile_at(4, 0)),
                    click("", *tile_at(6, 0)),
                    click("", *tile_at(4, 2)),
                    click("", *tile_at(6, 2)),
                    click("", *tile_at(2, -2)),
                    key("", "a"),
                    drag("", tile_at(5, 3), tile_at(8, 3)),
                    key("", "8"),
                    click("", *tile_at(6, 3)),
                    key("", "j"),
                    drag("", tile_at(1, 3), tile_at(4, 3)),
                    key("", "9"),
                    click("", *tile_at(2, 3)),
                ),
                77,
                36,
            ),
            # Road waypoint hover on road (max_c=1) vs off road (max_c=0).
            move("road waypoint: hover on adjacent road", *tile_at(3, 3)),
            move("road waypoint: hover off road beside waypoint", *tile_at(2, 4)),
            # Rail waypoint hover on rail (max_c=1) vs off rail (max_c=0).
            key("open the rail toolbar", "a"),
            key("rail toolbar: choose the waypoint", "8"),
            move("rail waypoint: hover on adjacent rail", *tile_at(7, 3)),
            move("rail waypoint: hover off rail beside waypoint", *tile_at(6, 4)),
            # Station coverage highlight: on station tile, adjacent to 1, adjacent to 2, Ctrl.
            key("rail toolbar: choose the station", "9"),
            click("rail picker: show the coverage", 390, 222),
            move("rail picker: hover over existing station", *tile_at(4, 0)),
            move("rail picker: hover adjacent to one station", *tile_at(3, 0)),
            move("rail picker: hover between two stations", *tile_at(5, 0)),
            move("rail picker: return adjacent to one station", *tile_at(3, 0)),
            *hold_keys("rail picker: hold Ctrl adjacent to one station", "ctrl"),
            # SelectStationWindow with 6 rows (NEW_STATION + 5 stations): hover, resize, defsize,
            # scroll (when resized shorter than 6 rows), and click scrolled row.
            with_ctrl(click("main view: open join window with 6 rows", *tile_at(5, 1))),
            move("join window: hover a station row", 90, 56),
            move("join window: hover NEW_STATION row", 90, 42),
            move("join window: hover window caption", 90, 28),
            drag(
                "join window: resize smaller to overflow scrollbar",
                (193, 195),
                (193, 85),
            ),
            wheel("join window: scroll down", 90, 56, -1),
            click("join window: scroll up via scrollbar", 193, 42),
            drag("join window: resize larger", (193, 85), (193, 215)),
            click("join window: reset to default size", 193, 28),
            drag("join window: resize smaller again", (193, 201), (193, 70)),
            wheel("join window: scroll down to bottom", 90, 56, -2),
            click("join window: join scrolled station", 90, 74),
            # Build station F at (0,-2) after E at (2,-2) and demolish both so they are !IsInUse().
            # A 3x1 proposal at (0,-2)..(2,-2) visits F before E in footprint tile order, while
            # BaseStation::Iterate() visits E (older ID) before F and adds E first via IsInsideBS.
            click("main view: build station F after E", *tile_at(0, -2)),
            key("rail toolbar: choose dynamite", "6"),
            together(
                "main view: demolish stations E and F",
                click("", *tile_at(2, -2)),
                click("", *tile_at(0, -2)),
            ),
            key("rail toolbar: choose the station", "9"),
            click("rail picker: choose length 3", 345, 185),
            with_ctrl(
                click(
                    "main view: 3x1 proposal covering deleted stations F and E",
                    *tile_at(0, -2),
                )
            ),
            # With join window still open (no picker click in between), Ctrl+click a second 3x1
            # proposal extending away from E: tests abort + UpdateTileSelection + reopen.
            with_ctrl(
                click(
                    "main view: replace open join window with 3x1 proposal away from E",
                    *tile_at(4, -2),
                )
            ),
            # Corner distances to deleted station E are 2 and 4; spiral radius 3 still reaches it,
            # so spread 4 drops it (testing strict < vs <= and OnInvalidateData).
            by_console(
                "reduce station spread to 4", "setting station.station_spread 4"
            ),
            click("join window: close via closebox", 6, 28),
            # Unbuildable tile with Ctrl: proc(true) fails, no join window opens.
            click("rail picker: choose length 1", 315, 185),
            with_ctrl(
                click("main view: Ctrl+click existing station tile", *tile_at(4, 0))
            ),
            # distant_join_stations = 0: Ctrl+click builds directly without join window.
            by_console(
                "disable distant join", "setting station.distant_join_stations 0"
            ),
            with_ctrl(
                click("main view: build directly with distant join off", *tile_at(3, 0))
            ),
        ),
        (
            "CmdBuildRailStation",
            "CmdBuildRailWaypoint",
            "CmdBuildRoadWaypoint",
            "CmdClearArea",
        ),
        save=LATER_SAVE,
        additions=Additions(),
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": "[roadtoolbar]\nautoroad = 3,GLOBAL+J\n",
        },
    ),
    # The signal window and what is built with and without it, until a new year gives it the other
    # kind of signal.
    "gui-rail-signals": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(key("open the rail toolbar by autorail's key", "a"), 77, 36),
            together(
                "autorail: a line along each axis",
                drag("", tile_at(0, 0), tile_at(6, 0)),
                drag("", tile_at(2, 2), tile_at(2, 8)),
            ),
            together(
                "horizontal rail: both in one tile",
                key("", "3"),
                click("", 320, 360),
                click("", 320, 376),
            ),
            click("rail toolbar: choose the signals", 516, 49),
            *(
                together(
                    f"signal window: a {kind} signal, {name}",
                    click("", x, y),
                    click("", *tile),
                )
                for kind, y, tiles in (
                    ("semaphore", 87, [tile_at(place, 0) for place in range(6)]),
                    ("light", 113, [tile_at(2, 2 + place) for place in range(6)]),
                )
                for (name, x), tile in zip(SIGNALS.items(), tiles, strict=True)
            ),
            with_ctrl(click("main view: the next block signal", *tile_at(3, 0))),
            with_ctrl(click("main view: the next path signal", *tile_at(5, 0))),
            by_console("cycle through all signals", "setting cycle_signal_types 1"),
            with_ctrl(click("main view: the next after the last", *tile_at(5, 0))),
            together(
                "main view: a signal on each rail of a tile",
                click("", 320, 360),
                click("", 320, 376),
            ),
            click("main view: a signal without a rail", 480, 240),
            drag("main view: a row of signals", tile_at(2, 2), tile_at(2, 8)),
            with_ctrl(
                drag("main view: a row, with Ctrl", tile_at(0, 0), tile_at(6, 0))
            ),
            together(
                "signal window: convert one",
                click("", 296, 87),
                click("", 432, 87),
                drag("", tile_at(2, 2), tile_at(2, 4)),
            ),
            with_ctrl(
                click(
                    "signal window: Ctrl-convert path signal variant",
                    *tile_at(4, 0),
                )
            ),
            click("signal window: end convert", 432, 87),
            click("signal window: the least distance", 427, 118),
            together(
                "signal window: the largest distance", *(click("", 436, 118, 1),) * 19
            ),
            together(
                "main view: remove a signal",
                click("", 607, 49),
                click("", *tile_at(2, 2)),
            ),
            drag("main view: remove a row", tile_at(2, 3), tile_at(2, 8)),
            click("signal window: a signal ends removing", 388, 87),
            click("rail toolbar: end the signals, with Ctrl", 516, 49, ctrl=True),
            click("signal window: close it", 291, 67),
            click("rail toolbar: signals without the window", 516, 49, ctrl=True),
            click("main view: the usual signal", *tile_at(2, 3)),
            drag("main view: a row of the usual signals", tile_at(2, 4), tile_at(2, 8)),
            by_console("path signals alone", "setting signal_gui_mode 0"),
            together(
                "rail toolbar: open the window of path signals",
                click("", 516, 49),
                click("", 516, 49),
            ),
            together(
                "main toolbar: end the pause until the new year brings light signals",
                click("", 10, 11),
                pause("", 540),
            ),
            click("main view: a light signal", *tile_at(2, 2)),
            click("main toolbar: pause before minimised-gap bridge", 10, 11),
            key("rail toolbar: choose autorail for bridge line", "5"),
            drag(
                "autorail: west approach before bridge",
                tile_at(-1, -2),
                tile_at(1, -2),
            ),
            drag(
                "autorail: east approach after bridge",
                tile_at(5, -2),
                tile_at(7, -2),
            ),
            key("rail toolbar: choose rail bridge", "b"),
            drag(
                "main view: rail bridge spanning nominal signal tile",
                tile_at(2, -2),
                tile_at(4, -2),
            ),
            click("bridges: choose the first rail bridge", 210, 280),
            by_console(
                "minimise signal gaps",
                "setting gui.drag_signals_fixed_distance false",
            ),
            by_console("signal density 3", "setting gui.drag_signals_density 3"),
            click("rail toolbar: choose signals for minimised-gap autofill", 516, 49),
            with_ctrl(
                drag(
                    "main view: autofill signals across bridge with minimised gaps",
                    tile_at(-1, -2),
                    tile_at(0, -2),
                )
            ),
            # Build a closed 4-tile diamond rail loop at (82..83, 40..41) with two bidirectional
            # COMBO signals at (82, 40) and (83, 41) (both GREEN). Ctrl-converting (82, 40) with a
            # PBS signal selected must read its existing COMBO type at rail_cmd.rs:1818 so the PBS
            # state reset does not run; deleting only rail_cmd.rs:1818 clears (82, 40) to RED,
            # causing UpdateSignalsInBuffer to cascade both COMBO signals to RED.
            by_console(
                "all signals for combo-loop Ctrl-convert",
                "setting gui.signal_gui_mode 1",
            ),
            together(
                "horizontal rail: north/south corners of 4-tile combo loop",
                key("", "3"),
                click("", tile_at(5, 4)[0], tile_at(5, 4)[1] + 8),
                click("", tile_at(6, 5)[0], tile_at(6, 5)[1] - 8),
            ),
            together(
                "vertical rail: west/east corners of 4-tile combo loop",
                key("", "1"),
                click("", tile_at(6, 4)[0] + 16, tile_at(6, 4)[1]),
                click("", tile_at(5, 5)[0] - 16, tile_at(5, 5)[1]),
            ),
            click("rail toolbar: open all-signals window for combo loop", 516, 49),
            click("signal window: choose semaphore combo signal", 362, 87),
            click(
                "main view: build combo signal A at (82, 40)",
                tile_at(5, 4)[0],
                tile_at(5, 4)[1] + 8,
            ),
            click(
                "main view: build combo signal B at (83, 41)",
                tile_at(6, 5)[0],
                tile_at(6, 5)[1] - 8,
            ),
            click("signal window: select PBS path signal", 388, 87),
            click("signal window: turn on Convert Signal", 432, 87),
            with_ctrl(
                click(
                    "signal window: Ctrl-convert combo signal A with PBS selected",
                    tile_at(5, 4)[0],
                    tile_at(5, 4)[1] + 8,
                )
            ),
        ),
        (
            *("CmdBuildSingleSignal", "CmdBuildSignalTrack", "CmdBuildBridge"),
            *("CmdRemoveSingleSignal", "CmdRemoveSignalTrack"),
        ),
        save=LATER_SAVE,
        additions=Additions(),
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        settings={
            "gui": {
                "signal_gui_mode": 1,
                "drag_signals_density": 2,
                "semaphore_build_before": 2001,
                "show_finances": "false",
            }
        },
        files=CLEAR_CONSOLE,
        check_save=lambda path: _check_rail_signals(path),
    ),
    # Each tool of the road toolbar, by its button or its key, and each way to remove. The toolbar is
    # linked to the one for landscaping.
    "gui-road-toolbar": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(key("open the road toolbar by autoroad's key", "j"), 77, 36),
            drag(
                "autoroad: from half a tile to half a tile",
                half(0, 0, x=4),
                half(5, 0, x=-4),
            ),
            together(
                "road along the Y axis, by its key",
                key("", "2"),
                drag("", half(2, 2, y=4), half(2, 7, y=4)),
            ),
            click("road toolbar: choose the road along the X axis", 184, 49),
            drag("road along X: across the other", tile_at(4, 4), tile_at(0, 4)),
            click("road toolbar: one way", 360, 49),
            drag("road along X: one way", tile_at(1, 0), tile_at(3, 0)),
            click("road toolbar: remove, which raises one way", 449, 49),
            drag("road along X: remove a part", half(4, 4, x=4), half(3, 4, x=-4)),
            click("road toolbar: one way, which raises remove", 360, 49),
            key("road toolbar: choose autoroad", "3"),
            with_ctrl(
                drag("autoroad: remove with Ctrl", half(2, 7, y=4), half(2, 6, y=-4))
            ),
            together(
                "demolish a part, by its key",
                key("", "4"),
                drag("", tile_at(0, 4), tile_at(1, 4)),
            ),
            key("road toolbar: choose the depot", "5"),
            click("main view: a depot at the first road", *tile_at(5, 1)),
            click("road depot: to the north-east", 277, 102),
            click("main view: a depot at the second road", *tile_at(3, 5)),
            key("road toolbar: choose the bus station", "6"),
            click("main view: build a bus station", *tile_at(0, 1)),
            click("road toolbar: choose the lorry station", 338, 49),
            click("main view: build a lorry station", *tile_at(4, 1)),
            click("road toolbar: choose the waypoint, which has no picker", 294, 49),
            click("main view: build a waypoint", *tile_at(2, 3)),
            key("road toolbar: remove, by its key", "r"),
            click("main view: remove the waypoint", *tile_at(2, 3)),
            together(
                "drag a bridge, by its key",
                key("", "b"),
                drag("", tile_at(6, 3), tile_at(6, 7)),
            ),
            click("bridges: choose the second", 420, 408),
            click("main view: replace it from its end", *tile_at(6, 7)),
            click("bridges: choose the first", 420, 384),
            together(
                "fail to build a tunnel",
                click("", 427, 49),
                click("", *tile_at(8, 2)),
            ),
            at_tile(
                together(
                    "a road before each end of a tunnel",
                    key("", "2"),
                    drag("", tile_at(-1, -1), tile_at(-1, 1)),
                    drag("", tile_at(3, -1), tile_at(3, 1)),
                ),
                *(78, 87),
            ),
            key("road toolbar: choose the tunnel by its key", "t"),
            click("main view: build a tunnel", *tile_at(0, 0)),
            together(
                "convert an area, by its key",
                key("", "c"),
                drag("", tile_at(-1, -1), tile_at(-1, 1)),
            ),
            with_ctrl(drag("convert: a diagonal", tile_at(3, -1), tile_at(3, 1))),
            together(
                "road toolbar: choose the depot by its button",
                click("", 124, 50),
                click("", 272, 49),
            ),
            at_tile(
                click(
                    "road toolbar: choose road along X for low-cash removal", 184, 49
                ),
                77,
                36,
            ),
            key("road toolbar: choose remove for low-cash drag", "r"),
            drag(
                "road along X: low-cash partial drag removal",
                tile_at(0, 0),
                tile_at(5, 0),
            ),
            drag(
                "road along X: unaffordable first-tile drag removal",
                tile_at(3, 0),
                tile_at(5, 0),
            ),
        ),
        (
            *("CmdBuildLongRoad", "CmdRemoveLongRoad", "CmdBuildRoad", "CmdClearArea"),
            *("CmdBuildRoadDepot", "CmdBuildRoadStop", "CmdBuildRoadWaypoint"),
            *("CmdRemoveFromRoadWaypoint", "CmdBuildBridge", "CmdBuildTunnel"),
            "CmdConvertRoad",
        ),
        save=LATER_SAVE,
        additions=Additions(),
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        changed_by=_low_cash_road_toolbar_save,
        settings={"gui": {"link_terraform_toolbar": "true"}},
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": "[roadtoolbar]\nautoroad = 3,GLOBAL+J\n",
        },
        check_save=lambda path: _check_road_toolbar(path),
    ),
    # Tools that end once they have built, and take their pickers with them, but stay when they fail:
    # the depot, the stop, the bridge, which is connected to the roads before its ends, and the tunnel.
    "gui-road-tools-once": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(key("open the road toolbar by autoroad's key", "j"), 77, 36),
            together(
                "autoroad: three roads along the X axis",
                drag("", tile_at(9, 0), tile_at(0, 0)),
                drag("", tile_at(7, 2), tile_at(5, 2)),
                drag("", tile_at(6, 7), tile_at(5, 7)),
            ),
            key("road toolbar: choose the depot", "5"),
            click("main view: fail to build it, which keeps the tool", *tile_at(4, 0)),
            click("main view: a depot, which ends the tool", *tile_at(5, 1)),
            key("road toolbar: choose the bus station", "6"),
            click("main view: fail to build that, which keeps it", *tile_at(2, 0)),
            click("main view: a bus station, which ends the tool", *tile_at(0, 1)),
            key("road toolbar: choose the bridge", "b"),
            drag(
                "main view: a bridge, which ends the tool", tile_at(6, 3), tile_at(6, 6)
            ),
            click("bridges: choose the first, between two roads", 420, 384),
            key("road toolbar: choose the tunnel", "t"),
            click("main view: fail to build it, which keeps the tool", *tile_at(8, 2)),
            at_tile(
                click("main view: a tunnel, which ends the tool", *tile_at(0, 0)),
                *(78, 87),
            ),
        ),
        (
            *("CmdBuildLongRoad", "CmdBuildRoadDepot", "CmdBuildRoadStop"),
            *("CmdBuildBridge", "CmdBuildRoad", "CmdBuildTunnel"),
        ),
        save=LATER_SAVE,
        additions=Additions(),
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        settings={"gui": {"persistent_buildingtools": "false"}},
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": "[roadtoolbar]\nautoroad = 3,GLOBAL+J\n",
        },
    ),
    # The picker of road stops with those of the first-party file, for buses and lorries: classes,
    # filters, favourites and modes, bays and stops to drive through, and what each connects.
    "gui-road-stations": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(key("open the road toolbar by autoroad's key", "j"), 77, 36),
            together(
                "autoroad: two roads along the X axis",
                drag("", tile_at(9, 0), tile_at(0, 0)),
                drag("", tile_at(9, 2), tile_at(0, 2)),
            ),
            key("road toolbar: choose the bus station", "6"),
            click("bus picker: choose the class of the file", 380, 116),
            click("main view: a bay that opens to one road", *tile_at(7, 1)),
            click("bus picker: to the south-east", 382, 248),
            click("main view: a bay that opens to the other", *tile_at(8, 1)),
            click("bus picker: one whose badges need more room", 522, 184),
            click("bus picker: along the Y axis", 450, 248),
            click("main view: a stop between the roads", *tile_at(6, 1)),
            click("bus picker: to the south-west", 314, 248),
            click("bus picker: one to drive through, which turns it", 590, 184),
            click("bus picker: that one along the Y axis", 416, 196),
            click("bus picker: back to one that has bays too", 522, 184),
            click("bus picker: one that connects nothing", 590, 132),
            click("main view: build it between the roads", *tile_at(5, 1)),
            unseen(click("bus picker: one that is not available", 522, 236)),
            with_ctrl(click("main view: ask what to join", *tile_at(7, 3))),
            click("join window: that station", 90, 56),
            with_ctrl(click("main view: ask once more", *tile_at(8, 3))),
            click("join window: build it apart", 90, 42),
            with_ctrl(click("main view: ask a third time", *tile_at(9, 3))),
            click("bus picker: along the X axis, which ends it", 450, 196),
            click("bus picker: show the coverage", 412, 291),
            click("bus picker: hide the coverage", 352, 291),
            click("bus picker: make one a favourite", 590, 184, ctrl=True),
            click("bus picker: show the used", 552, 98),
            click("bus picker: and the saved", 596, 98),
            together(
                "bus picker: neither, but all", click("", 552, 98), click("", 596, 98)
            ),
            click("bus picker: choose the class, which ends showing all", 380, 116),
            together(
                "bus picker: filter the types by the name of a badge",
                key("", "ctrl+j", 4),
                text("", "fancy"),
            ),
            together(
                "bus picker: filter the classes",
                key("", "ctrl+j", 4),
                text("", "defa"),
            ),
            click("road toolbar: remove", 607, 49),
            drag("main view: remove two", tile_at(5, 1), tile_at(6, 1)),
            with_ctrl(click("main view: remove one with its road", *tile_at(7, 1))),
            key("road toolbar: choose the lorry station", "7"),
            click("lorry picker: choose the class for lorries alone", 380, 130),
            drag("main view: build two", tile_at(4, 4), tile_at(5, 4)),
        ),
        ("CmdBuildRoadStop", "CmdRemoveRoadStop", "CmdBuildRoad"),
        save=LATER_SAVE,
        additions=Additions(),
        pickers="road stops",
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        files={
            **CLEAR_CONSOLE,
            "favs.cfg": favourites("passenger_roadstops", "504B3133|1")
            + favourites("freight_roadstops", "504B3133|6"),
            "hotkeys.cfg": "[roadtoolbar]\nautoroad = 3,GLOBAL+J\n"
            "[buildroadstop]\nfocus_filter_box = F,CTRL+J\n",
        },
    ),
    # The same pickers for trams, which have no bays and whose passengers have one class alone, and
    # the pictures of their depot. The company has no tram, so none of these tools are left once it may
    # buy no more road vehicles.
    "gui-tram-stations": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(key("open the tram toolbar by autotram's key", "u"), 77, 36),
            together(
                "autotram: two tracks along the X axis",
                drag("", tile_at(9, 0), tile_at(0, 0)),
                drag("", tile_at(9, 2), tile_at(0, 2)),
            ),
            key("tram toolbar: choose the passenger station", "6"),
            click("passenger picker: the stop of the file", 590, 132),
            click("passenger picker: along the Y axis", 446, 196),
            click("main view: a stop between the tracks", *tile_at(5, 1)),
            click("tram toolbar: choose the freight station", 518, 49),
            click("freight picker: choose the class of the file", 400, 116),
            click("main view: another between the tracks", *tile_at(6, 1)),
            key("tram toolbar: choose the depot", "5"),
            click("tram depot: to the south-east", 457, 154),
            click("main view: a depot between the tracks", *tile_at(7, 1)),
            together(
                "tram toolbar: remove a track",
                key("", "1"),
                key("", "r"),
                drag("", tile_at(9, 0), tile_at(8, 0)),
            ),
            key("tram toolbar: choose the depot again", "5"),
            by_console("no trams any more", "setting max_roadveh 0"),
            move("tram toolbar: why there is no depot", 452, 49, 60),
            key("close the tram toolbar", "delete"),
        ),
        (
            *("CmdBuildLongRoad", "CmdRemoveLongRoad", "CmdBuildRoad"),
            *("CmdBuildRoadStop", "CmdBuildRoadDepot"),
        ),
        save=LATER_SAVE,
        additions=Additions(),
        pickers="road stops",
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": "[tramtoolbar]\nautoroad = 3,GLOBAL+U\n",
        },
    ),
    # Waypoints on roads along both axes, joined to another one or kept apart in the window that
    # asks, and with a type that changed while it was open.
    "gui-road-waypoints": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(key("open the road toolbar by autoroad's key", "j"), 77, 36),
            together(
                "autoroad: a road along each axis",
                drag("", tile_at(9, 2), tile_at(0, 2)),
                drag("", tile_at(3, 4), tile_at(3, 9)),
            ),
            key("road toolbar: choose the waypoint", "9"),
            click("waypoint picker: choose the class of the file", 400, 116),
            click("main view: a waypoint along the X axis", *tile_at(8, 2)),
            click("waypoint picker: the other type", 590, 132),
            click("main view: a waypoint along the Y axis", *tile_at(3, 6)),
            with_ctrl(click("main view: ask what to join", *tile_at(7, 2))),
            click("join window: that waypoint", 90, 56),
            with_ctrl(click("main view: ask what to join again", *tile_at(6, 2))),
            click("waypoint picker: the first type, which ends it", 522, 132),
            click("waypoint picker: make the other a favourite", 590, 132, ctrl=True),
            with_ctrl(click("main view: ask with the first type", *tile_at(5, 2))),
            click("waypoint picker: show the saved, without the chosen", 596, 98),
            by_console("choose one that is there", "reload_newgrfs"),
            click("join window: build it apart, with the other type", 90, 42),
            click("main view: fail beside the road", *tile_at(6, 4)),
            click("road toolbar: remove", 607, 49),
            drag("main view: remove two", tile_at(8, 2), tile_at(7, 2)),
            click("waypoint picker: close it, which ends the tool", 337, 67),
        ),
        ("CmdBuildRoadWaypoint", "CmdRemoveFromRoadWaypoint"),
        save=LATER_SAVE,
        additions=Additions(),
        pickers="road stops",
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        settings={"gui": {"newgrf_developer_tools": "true"}},
        files={
            **CLEAR_CONSOLE,
            "favs.cfg": favourites("road_waypoints", "504B3133|40"),
            "hotkeys.cfg": "[roadtoolbar]\nautoroad = 3,GLOBAL+J\n",
        },
    ),
    # Every widget of the airport toolbar and its picker, with airports of the first-party file: one
    # turned, one that comes with the new year, and one whose badges make the picker taller. The
    # toolbar is linked to the one for landscaping.
    "gui-airport-toolbar": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(tool("airports menu: open the toolbar", "airports", 33), 74, 42),
            key("close the airport toolbar", "delete"),
            key("open the airport picker by its global key", "j"),
            drag("airport picker: move it", (506, 66), (480, 80)),
            wheel("airport picker: scroll down", 464, 294, -1),
            click("airport picker: scroll up by the bar", 590, 263),
            click("airport picker: one whose badges need more room", 464, 279),
            click("airport picker: the turned layout", 591, 346),
            move("airport picker: over the ground", *tile_at(3, -1)),
            click("main view: build it, which closes the picker", *tile_at(3, -1)),
            click("airport toolbar: choose the airport again", 407, 49),
            click("airport picker: the other layout", 395, 332),
            unseen(click("airport picker: one whose time is over", 490, 279)),
            click("airport picker: show the coverage", 557, 356),
            move("airport picker: beside the railway station", *tile_at(0, -5)),
            with_ctrl(click("main view: ask what to join", *tile_at(0, -5))),
            click("join window: the railway station", 90, 62),
            key("airport toolbar: choose the airport by its key", "1"),
            choose("airport picker: choose the heliports", (506, 94), 140),
            click("airport picker: the last one", 490, 279),
            with_ctrl(click("main view: ask once more", *tile_at(5, -4))),
            click("join window: build it apart", 90, 42),
            key("airport toolbar: choose the airport a last time", "1"),
            click("airport picker: hide the coverage", 454, 356),
            choose("airport picker: a class that offers none yet", (506, 94), 128),
            unseen(click("airport picker: one that is not available", 490, 251)),
            unseen(click("main view: build none", *tile_at(8, 2))),
            click("main toolbar: end the pause until the new year", 10, 11, 540),
            click("main toolbar: pause", 10, 11),
            click("airport picker: one that is available now", 490, 265),
            click("airport picker: close it, which ends the tool", 392, 66),
            click("airport toolbar: choose the demolition", 449, 49),
            click("main view: demolish a tile, which takes an airport", *tile_at(4, 1)),
            drag(
                "main view: demolish the heliport area",
                tile_at(5, -4),
                tile_at(6, -4),
            ),
            key("airport toolbar: end the demolition by its key", "2"),
            key("airport toolbar: choose the airport before the last", "1"),
            choose("airport picker: return to small airports", (506, 94), 104),
            click("airport picker: select Picker field while paused", 464, 265),
            click(
                "main view: build Picker field while paused to observe Built callback (0x152)",
                *tile_at(3, -1),
            ),
            click("airport toolbar: close it", 392, 29),
        ),
        ("CmdBuildAirport", "CmdClearArea"),
        save=LATER_SAVE,
        additions=Additions(),
        pickers="all",
        changes={
            "PATS": {
                0: {
                    "construction.command_pause_level": 3,
                    "economy.station_noise_level": 1,
                    "economy.infrastructure_maintenance": 1,
                }
            }
        },
        settings={
            "gui": {
                "link_terraform_toolbar": "true",
                "persistent_buildingtools": "false",
                "show_finances": "false",
            }
        },
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": "[airtoolbar]\nairport = 1,GLOBAL+J\n",
        },
        check_save=lambda path: _check_airport_toolbar_animation(path),
    ),
    # Each tool of the waterways toolbar, by its button or its key, on an inlet between two coasts.
    # The toolbar is linked to the one for landscaping.
    "gui-waterways": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(tool("waterways menu: open the toolbar", "waterways", 28), 47, 107),
            key("close the waterways toolbar", "delete"),
            key("open the toolbar with the canal by its global key", "j"),
            drag("main view: a canal", tile_at(3, 2), tile_at(6, 2)),
            with_ctrl(
                drag("main view: a diagonal canal", tile_at(3, -2), tile_at(5, 0))
            ),
            key("waterways toolbar: choose the lock", "2"),
            move("main view: a lock on the slope", *tile_at(1, 2)),
            click("main view: build the lock", *tile_at(1, 2)),
            click("waterways toolbar: choose the lock again", 354, 49),
            click("main view: fail to build a lock on flat land", *tile_at(3, 0)),
            click("error message: close it", 92, 32),
            click("waterways toolbar: choose the demolition", 383, 49),
            drag("main view: demolish the diagonal", tile_at(3, -2), tile_at(5, 0)),
            key("waterways toolbar: choose the depot", "4"),
            together(
                "ship depot: build one in the other direction",
                click("", 473, 110),
                click("", *tile_at(-1, -6)),
            ),
            click("waterways toolbar: choose the depot again", 405, 49),
            together(
                "ship depot: build one in the first direction",
                click("", 373, 110),
                click("", *tile_at(-4, -8)),
            ),
            key("waterways toolbar: choose the dock", "5"),
            click("dock picker: show the coverage", 428, 94),
            move("main view: a dock on the slope", *tile_at(1, 0)),
            click("main view: build it, which closes the picker", *tile_at(1, 0)),
            click("waterways toolbar: choose the dock again", 427, 49),
            with_ctrl(click("main view: ask what to join", *tile_at(1, -3))),
            click("join window: that dock", 90, 52),
            key("waterways toolbar: choose the dock once more", "5"),
            with_ctrl(click("main view: ask what to join again", *tile_at(1, -5))),
            click("join window: build it apart", 90, 42),
            key("waterways toolbar: choose the dock a last time", "5"),
            click("dock picker: hide the coverage", 368, 94),
            click("main view: fail to build a dock on flat land", *tile_at(4, 1)),
            key("waterways toolbar: choose the buoy", "6"),
            click("main view: build a buoy", *tile_at(-1, 1)),
            click("waterways toolbar: choose the aqueduct", 471, 49),
            move("main view: an aqueduct between two slopes", *tile_at(1, -2)),
            click("main view: build it", *tile_at(1, -2)),
            click(
                "main view: fail to build an aqueduct from flat land", *tile_at(2, 3)
            ),
            click(
                "main view: fail to build an aqueduct that is too long", *tile_at(1, 6)
            ),
            together(
                "waterways toolbar: end the aqueduct and choose it, by its two keys",
                key("", "8"),
                key("", "b"),
            ),
            # Build a height-2 road bridge over the lower end (52, 106) of slope (53, 106),
            # reopen waterways (opening roads closes waterways), and attempt a lock on (53, 106)
            # to verify the "Bridge is 150 m too low for lock" error from middle-tile height.
            choose("road menu: open road toolbar", (MENUS["roads"], 11), 33),
            key("road toolbar: choose bridge", "b"),
            drag(
                "main view: road bridge over lower end of lock site",
                (64, 264),
                (160, 312),
            ),
            click("bridges: choose the first road bridge", 240, 326),
            key("reopen waterways toolbar by global key", "j"),
            key("waterways toolbar: choose the lock for low-bridge check", "2"),
            click(
                "main view: fail to build lock under low bridge (150 m)",
                96,
                304,
            ),
            click("error message: close low-bridge lock refusal", 6, 48),
            click("waterways toolbar: close it", 327, 29),
            key("open the small map by hotkey to observe buoy", "f4"),
            click("small map: switch to routes mode to observe buoy colour", 429, 310),
        ),
        (
            *("CmdBuildCanal", "CmdBuildLock", "CmdBuildShipDepot", "CmdBuildDock"),
            *("CmdBuildBuoy", "CmdBuildBridge", "CmdClearArea"),
        ),
        save=LATER_SAVE,
        additions=Additions(),
        changes={
            "PATS": {
                0: {
                    "construction.command_pause_level": 3,
                    "construction.max_bridge_length": 5,
                }
            }
        },
        settings={
            "gui": {
                "link_terraform_toolbar": "true",
                "persistent_buildingtools": "false",
            }
        },
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": "[dockstoolbar]\ncanal = 1,GLOBAL+J\n",
        },
    ),
    # The same toolbar in the scenario editor, which has the river and lacks what a company builds.
    "gui-editor-waterways": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(click("editor toolbar: open the waterways", 521, 11, 40), 47, 107),
            key("close them", "delete", 40),
            key("open them by the key", "f8", 40),
            click("waterways: choose the canal", 523, 49),
            drag("main view: a canal", tile_at(3, 2), tile_at(6, 2)),
            with_ctrl(drag("main view: a lake", tile_at(3, 4), tile_at(5, 6))),
            click("waterways: choose the river", 593, 49),
            drag("main view: a river", tile_at(5, -2), tile_at(8, -2)),
            with_ctrl(
                drag("main view: a diagonal river", tile_at(3, -2), tile_at(5, 0))
            ),
            click("waterways: end the river by its button", 593, 49),
            click("waterways: choose the lock", 545, 49),
            move("main view: a lock on the slope", *tile_at(1, 2)),
            click("main view: build the lock", *tile_at(1, 2)),
            click("main view: build a lock on the river slope", 64, 288),
            click("waterways: choose the aqueduct", 615, 49),
            move("main view: an aqueduct between two slopes", *tile_at(1, -2)),
            click("main view: build it", *tile_at(1, -2)),
            click("waterways: choose the demolition", 571, 49),
            click("main view: demolish the river lock", 64, 288),
            drag(
                "main view: demolish a part of the lake", tile_at(3, 4), tile_at(4, 5)
            ),
            click("waterways: close them, which ends the tool", 518, 29, 40),
            at_tile(key("open land generation at (54, 113)", "f4"), 54, 113),
            key("land generation: choose lower land", "q"),
            click("land generation: set brush size to 2", 156, 78),
            click(
                "main view: lower inland tile (54, 113) to height 0",
                *tile_at(-1, -1),
            ),
            key("close land generation", "delete"),
            key("reopen editor waterways by key", "f8", 40),
            click("waterways: choose canal for height-0 sea", 523, 49),
            with_ctrl(click("main view: place height-0 editor sea", 320, 248)),
            click("waterways: close them again", 518, 29, 40),
        ),
        (
            "CmdBuildCanal",
            "CmdBuildLock",
            "CmdBuildBridge",
            "CmdClearArea",
            "CmdTerraformLand",
        ),
        save=LATER_SAVE,
        editor=True,
        files=CLEAR_CONSOLE,
        check_save=lambda path: _check_editor_waterways(path),
    ),
    # The airport and waterways toolbars of a company without vehicles, once it may have none.
    "gui-toolbars-disabled": Script(
        "32bpp-optimized",
        (
            key("open the airport picker by its global key", "j"),
            click("airport picker: show the coverage", 571, 356),
            at_tile(move("airport picker: hover the map edge at x=0", 320, 26), 0, 2),
            by_console("no aircraft any more", "setting max_aircraft 0"),
            move("airport toolbar: why there is no airport", 585, 49, 60),
            key("open the ship depot picker by its global key", "k"),
            by_console("no ships any more", "setting max_ships 0"),
            move("waterways toolbar: why there is no depot", 563, 49, 60),
            move("waterways toolbar: why there is no dock", 585, 49, 60),
            move("waterways toolbar: why there is no buoy", 607, 49, 60),
            by_console("ships again", "setting max_ships 10"),
            move("waterways toolbar: what the depot is for", 563, 49, 60),
            move("waterways toolbar: what the dock is for", 585, 49, 60),
            move("waterways toolbar: what the buoy is for", 607, 49, 60),
            key("waterways toolbar: choose the dock", "5"),
            by_console("no ships once more", "setting max_ships 0"),
            key("close the waterways toolbar", "delete"),
        ),
        save=COMPANIES_SAVE,
        additions=Additions(),
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": "[airtoolbar]\nairport = 1,GLOBAL+J\n"
            "[dockstoolbar]\ndepot = 4,GLOBAL+K\n",
        },
    ),
    # The windows of a rail waypoint, a road waypoint and a buoy, also while the name of a station and
    # that of a waypoint are being moved.
    "gui-waypoint-window": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(
                together(
                    "main view: a waypoint on a railway",
                    key("", "a"),
                    drag("", tile_at(6, 0), tile_at(2, 0)),
                    key("", "8"),
                    click("", *tile_at(4, 0)),
                    key("", "delete"),
                ),
                *(74, 41),
            ),
            together(
                "main view: a waypoint on a road",
                key("", "j"),
                drag("", tile_at(6, 3), tile_at(2, 3)),
                key("", "9"),
                click("", *tile_at(4, 3)),
                key("", "delete"),
            ),
            click("main view: open the waypoint of the railway", *tile_at(4, 0)),
            click("waypoint window: show the coverage", 115, 139),
            click("waypoint window: open the list of trains", 239, 139),
            click("waypoint window: an extra viewport", 215, 30, ctrl=True),
            click("waypoint window: close it with its list", 6, 30),
            key("close the extra viewport", "delete"),
            click("main view: open a station", 320, 80),
            click("main view: open the waypoint of the road", *tile_at(4, 3)),
            drag("waypoint window: move it off the station", (380, 30), (460, 330)),
            click("station window: rename the station", 19, 30),
            click("station name: choose to move it", 417, 255),
            click("waypoint window: show the coverage meanwhile", 446, 439),
            click("waypoint window: hide it, which shows the station", 446, 439),
            key("main view: Escape, which ends the moving", "escape"),
            click("station name: close it", 195, 226),
            click("waypoint window: rename the waypoint", 350, 330),
            click("waypoint name: choose to move it", 417, 255),
            click("waypoint window: show the coverage instead", 446, 439),
            click("waypoint window: hide it, which shows the waypoint", 446, 439),
            click("main view: move the name to where it is", *tile_at(4, 3)),
            together(
                "waypoint window: give the waypoint another name",
                click("", 350, 330),
                text("", " A", 1),
                key("", "return"),
            ),
            click("waypoint window: centre the main view", 546, 330),
            click("waypoint window: show the coverage again", 446, 439),
            drag("waypoint window: make it larger", (586, 440), (620, 452)),
            together(
                "main view: demolish the waypoint",
                key("", "l"),
                key("", "d"),
                click("", 320, 240),
                key("", "escape"),
            ),
            at_tile(click("main view: open a buoy", 320, 240), 50, 120),
            click("buoy window: show the coverage", 115, 267),
            click("buoy window: open the list of ships", 239, 267),
            click("buoy window: close it with its list", 6, 158),
            click("waypoint window: centre on what is out of use", 580, 330, 60),
        ),
        ("CmdRenameWaypoint", "CmdMoveWaypointName", "CmdClearArea"),
        save=LATER_SAVE,
        additions=Additions(),
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": "[roadtoolbar]\nautoroad = 3,GLOBAL+J\n",
        },
    ),
    "gui-options": Script(
        "32bpp-optimized",
        (
            menu("settings"),
            click("settings menu: open the game options", 80, 28),
            click("game options: open the currencies", 500, 205),
            click("game options: pick a currency", 200, 227),
            click("game options: turn to graphics", 240, 81),
            click("game options: turn to sound", 318, 81),
            click("game options: turn to social", 396, 81),
            click("game options: turn to advanced", 474, 81),
            drag("game options: make it larger", (518, 424), (560, 444)),
            drag("game options: move it", (320, 56), (290, 40)),
            wheel("game options: scroll", 250, 180, -3),
            click("game options: enter the filter", 300, 85),
            text("game options: filter", "scroll", 20),
            click("game options: raise the wheel's speed", 150, 256),
            click("game options: open the wheel's functions", 142, 240),
            click("game options: pick a function", 160, 264),
            click("game options: close it", 92, 40),
            key("open the town directory", "f5"),
            move("town directory: rest on the sort button for its tip", 40, 43, 90),
            drag("town directory: make it larger", (225, 210), (300, 260)),
            click("town directory: keep this size", 281, 29, ctrl=True),
            click("town directory: keep it sticky", 294, 29, ctrl=True),
            menu("settings"),
            click("settings menu: open the game options again", 80, 28),
            click("game options: turn to sound again", 318, 81),
            click("game options: turn the effects down", 300, 126),
            drag("game options: turn the music up", (330, 154), (460, 154)),
            click("game options: turn to graphics again", 240, 81),
            click("game options: open the refresh rates", 410, 248),
            click("game options: pick 165 Hz", 410, 330),
        ),
        refresh_rate=165,
    ),
    # The settings tree of the game options: every page unfolded by click, expand and collapse
    # all, each restriction and type, all three hidden-result warnings, every kind of setting
    # control (switch, both arrows to both limits, special zero, typed money value and Default,
    # dropdown closed by its own button, uneditable setting with scrolling help text), and reset
    # all refused then confirmed.
    "gui-options-settings": Script(
        "32bpp-optimized",
        (
            together(
                "open the game options on the advanced tab and make them tall",
                menu("settings"),
                click("", 80, 28),
                click("", 475, 82),
                drag("", (320, 56), (320, 28)),
                drag("", (518, 396), (518, 466)),
            ),
            # Unfold every page by click (bottom to top so earlier rows keep their places;
            # panel rows are 16 px high starting at y=125, so row r has middle 133 + 16*r).
            together(
                "settings tree: unfold network, competitors, environment and its subpages",
                click("", 200, 341),  # Network (row 13)
                click("", 200, 325),  # Competitors (row 12)
                click("", 200, 341),  # Computer players (row 13)
                click("", 200, 309),  # Environment (row 11)
                wheel(
                    "", 250, 200, -4
                ),  # Scroll down 4 rows so Environment's 6 subpages sit at rows 8..13
                click("", 200, 341),  # Trees (visible row 13)
                click("", 200, 325),  # Cargo distribution (visible row 12)
                click("", 200, 309),  # Industries (visible row 11)
                click("", 200, 293),  # Towns (visible row 10)
                click("", 200, 277),  # Authorities (visible row 9)
                click("", 200, 261),  # Time (visible row 8)
                wheel("", 250, 200, 4),  # Scroll back to row 0
            ),
            together(
                "settings tree: unfold world generation, disasters, limitations and vehicles",
                click("", 200, 293),  # World generation (row 10)
                click("", 200, 277),  # Disasters (row 9)
                click("", 200, 261),  # Limitations (row 8)
                click("", 200, 245),  # Vehicles (row 7)
                click("", 200, 293),  # Orders (row 10)
                click("", 200, 277),  # Routing (row 9)
                click("", 200, 261),  # Physics (row 8)
            ),
            together(
                "settings tree: unfold accounting, company, advisors and interface",
                click("", 200, 229),  # Accounting (row 6)
                click("", 200, 213),  # Company (row 5)
                click("", 200, 197),  # Advisors (row 4)
                click("", 200, 181),  # Interface (row 3)
                click("", 200, 229),  # Construction (row 6)
                click("", 200, 213),  # Viewports (row 5)
                click("", 200, 197),  # General (row 4)
            ),
            together(
                "settings tree: unfold sound, graphics and localisation",
                click("", 200, 165),  # Sound (row 2)
                click("", 200, 149),  # Graphics (row 1)
                click("", 200, 133),  # Localisation (row 0)
            ),
            click("settings tree: collapse all", 319, 360),
            click("settings tree: expand all", 189, 360),
            together(
                "settings tree: filter for feeder payment share",
                click("", 338, 114),
                text("", "feeder", 10),
            ),
            click("settings tree: raise feeder payment share (game setting)", 169, 149),
            choose(
                "settings tree: restrict to basic (category warning)", (348, 86), 98
            ),
            choose(
                "settings tree: type client (category and type warning)",
                (348, 100),
                142,
            ),
            choose("settings tree: restrict to all (type warning)", (348, 86), 118),
            choose("settings tree: restrict to advanced", (348, 86), 108),
            choose(
                "settings tree: restrict to changed against default", (348, 86), 128
            ),
            choose("settings tree: restrict to changed against new", (348, 86), 138),
            choose("settings tree: type game", (348, 100), 122),
            choose("settings tree: type company", (348, 100), 132),
            together(
                "settings tree: show all categories and types",
                choose("", (348, 86), 118),
                choose("", (348, 100), 112),
            ),
            together(
                "settings tree: filter for autorenew settings",
                click("", 338, 114),
                key("", "ctrl+u"),
                text("", "autorenew", 10),
            ),
            click("settings tree: toggle autorenew switch (company setting)", 162, 149),
            together(
                "settings tree: open money query for autorenew money",
                click("", 260, 181),
                click("", 260, 181),
            ),
            together(
                "settings tree: type money value in USD",
                key("", "ctrl+u"),
                text("", "500000", 5),
                key("", "return"),
            ),
            together(
                "settings tree: reset autorenew money via Default button",
                click("", 260, 181),
                click("", 230, 260),
            ),
            together(
                "settings tree: filter for graph line thickness",
                click("", 338, 114),
                key("", "ctrl+u"),
                text("", "graph line", 10),
            ),
            together(
                "settings tree: step graph line thickness down to minimum",
                click("", 158, 149, 15),
                click("", 158, 149, 15),
            ),
            together(
                "settings tree: step graph line thickness up to maximum",
                click("", 169, 149, 15),
                click("", 169, 149, 15),
                click("", 169, 149, 15),
                click("", 169, 149, 15),
            ),
            together(
                "settings tree: filter for hover delay (special zero)",
                click("", 338, 114),
                key("", "ctrl+u"),
                text("", "hover", 10),
            ),
            click("settings tree: step hover delay down to special zero", 169, 165, 15),
            click("settings tree: step hover delay up past special zero", 181, 165, 15),
            together(
                "settings tree: filter for smallmap land colour dropdown",
                click("", 338, 114),
                key("", "ctrl+u"),
                text("", "smallmap", 10),
            ),
            click("settings tree: open smallmap land colour dropdown", 162, 149),
            click(
                "settings tree: close smallmap land colour dropdown by its own button",
                162,
                149,
            ),
            together(
                "settings tree: filter for uneditable timekeeping units",
                click("", 338, 114),
                key("", "ctrl+u"),
                text("", "timekeeping", 10),
            ),
            click(
                "settings tree: click uneditable setting to show long help text",
                175,
                165,
            ),
            click("settings tree: scroll help text down", 507, 438),
            together(
                "settings tree: clear filter and click reset all",
                click("", 338, 114),
                key("", "ctrl+u"),
                click("", 449, 360),
            ),
            click("reset all confirmation: refuse", 271, 269),
            click("settings tree: click reset all again", 449, 360),
            click("reset all confirmation: confirm", 366, 269),
        ),
        ("CmdChangeSetting", "CmdChangeCompanySetting"),
        settings={
            "gui": {"settings_restriction_mode": 2, "hover_delay_ms": 50},
            "locale": {"currency": "USD"},
        },
        changes=PAUSED,
    ),
    # General, graphics and sound tabs of the game options: autosave, survey switch, refresh rate
    # with its warning, chunky bevels, both font switches, sound and music sets, the jukebox,
    # automatic scale on and off, and scale slider dragged with and without Ctrl.
    "gui-options-tabs": Script(
        "32bpp-optimized",
        (
            menu("settings"),
            click("settings menu: open the game options", 80, 28),
            click("game options: open autosave choices", 319, 166),
            click("game options: choose autosave every 30 minutes", 319, 196),
            click("game options: enable survey participation", 143, 245),
            click("game options: disable survey participation", 143, 245),
            click("game options: turn to sound", 319, 82),
            click("game options: open sound sets", 283, 202),
            click("game options: choose NoSound sound set", 283, 224),
            click("game options: open music sets", 283, 283),
            click("game options: choose NoMusic music set", 283, 305),
            click("game options: open the jukebox", 497, 304),
            click("close the jukebox", 6, 28),
            click("game options: turn to graphics", 241, 82),
            click("game options: toggle chunky bevels off", 143, 166),
            click("game options: toggle font anti-aliasing", 143, 198),
            click(
                "game options: enable sprite font (disables anti-aliasing)", 143, 182
            ),
            click("game options: disable sprite font", 143, 182),
            click("game options: open refresh rates", 414, 252),
            click("game options: choose 75 Hz (shows warning)", 414, 286),
            click("dismiss refresh rate warning", 188, 220),
            click("game options: turn automatic scale on", 143, 150),
            click("game options: turn automatic scale off", 143, 150),
            drag(
                "game options: drag scale slider without Ctrl (snaps to 125%)",
                (215, 131),
                (228, 131),
                20,
            ),
            with_ctrl(
                drag(
                    "game options: drag scale slider with Ctrl (smooth)",
                    (228, 131),
                    (255, 131),
                    20,
                )
            ),
            drag(
                "game options: drag scale slider to 200% (2x sprite zoom)",
                (240, 195),
                (265, 195),
                20,
            ),
            click("game options: turn to advanced at 2x sprite zoom", 585, 102),
            drag(
                "game options: move window right to show 2x fold markers",
                (200, 58),
                (340, 58),
            ),
        ),
        files={
            "baseset/quiet/quiet.obs": (
                b"[metadata]\nname = Quiet\nshortname = QIET\nversion = 1\n"
                b"description = Quiet test sound set\n[files]\nsamples =\n[md5s]\n[origin]\ndefault = Harness\n"
            ),
            "baseset/texts/texts.obm": base_sets.music(
                text_files.MUSIC,
                "TXTS",
                {"theme": "theme.mid"},
                "[names]\ntheme.mid = Theme\n",
            ).replace(base_sets.WRONG.encode(), base_sets.md5(base_sets.DATA).encode()),
            "baseset/texts/theme.mid": base_sets.DATA,
        },
        changes=PAUSED,
    ),
    # The game options opened from the title screen: menu-specific setting type names, "changed
    # against new" disabled, a new-game setting written to openttd.cfg, and choosing a base
    # graphics set again so closing reloads the title menu.
    "gui-options-title": Script(
        "32bpp-optimized",
        (
            click("title menu: open the game options", 319, 274),
            click("game options: turn to advanced", 475, 82),
            click("game options: open setting types (menu names)", 348, 128),
            click("game options: choose game settings", 348, 150),
            click(
                "game options: open restrictions (changed against new greyed out)",
                348,
                114,
            ),
            click("game options: choose all settings", 348, 146),
            click("game options: unfold accounting", 200, 193),
            click("game options: select inflation (shows menu type label)", 240, 225),
            click("game options: toggle inflation for new games", 162, 225),
            click("game options: turn to graphics", 241, 82),
            click("game options: open base graphics sets", 238, 351),
            click("game options: choose OpenGFX again (marks reload)", 238, 365),
            click("game options: close to reload the title menu", 121, 56, 40),
        ),
        settings={
            "gui": {"autosave_on_exit": "false", "settings_restriction_mode": 2},
            "network": {"participate_survey": "no"},
        },
        networked=True,
        loads=False,
        saveless=True,
    ),
    # The custom currency window: every button to both limits, each text typed, cancelled and
    # emptied, a rate and a year outside their range, and closing game options over it.
    "gui-custom-currency": Script(
        "32bpp-optimized",
        (
            menu("settings"),
            click("settings menu: open the game options", 80, 28),
            click("game options: open the currencies", 319, 205),
            wheel("currencies: scroll to the bottom", 300, 300, -30),
            click("currencies: choose custom currency", 250, 455),
            drag("custom currency: move window off centre", (320, 184), (320, 290)),
            together(
                "game options: reselect custom currency (closes moved window and reopens centred)",
                click("", 319, 205),
                wheel("", 300, 300, -30),
                click("", 250, 455),
            ),
            click("custom currency: raise rate to 2", 212, 206),
            click("custom currency: lower rate back to 1 (disables down)", 200, 206),
            together(
                "custom currency: open rate query and cancel it",
                click("", 335, 206),
                key("", "escape"),
            ),
            together(
                "custom currency: submit empty rate (refused)",
                click("", 335, 206),
                key("", "ctrl+u"),
                key("", "return"),
            ),
            together(
                "custom currency: type rate above UINT16_MAX (clamps to 65535)",
                click("", 335, 206),
                key("", "ctrl+u"),
                text("", "99999", 5),
                key("", "return"),
            ),
            click("custom currency: lower rate from 65535 to 65534", 200, 206),
            click("custom currency: raise rate back to 65535 (disables up)", 212, 206),
            together(
                "custom currency: type rate 0 (clamps to 1)",
                click("", 335, 206),
                key("", "ctrl+u"),
                text("", "0", 5),
                key("", "return"),
            ),
            together(
                "custom currency: type rate 42",
                click("", 335, 206),
                key("", "ctrl+u"),
                text("", "42", 5),
                key("", "return"),
            ),
            together(
                "custom currency: edit separator past 7-byte limit via button",
                click("", 206, 222),
                key("", "ctrl+u"),
                text("", "123456789", 5),
                key("", "return"),
            ),
            together(
                "custom currency: open separator via text and cancel",
                click("", 335, 222),
                key("", "escape"),
            ),
            together(
                "custom currency: empty separator",
                click("", 335, 222),
                key("", "ctrl+u"),
                key("", "return"),
            ),
            together(
                "custom currency: edit prefix past 15-byte limit via button",
                click("", 206, 238),
                key("", "ctrl+u"),
                text("", "PREFIX_1234567890", 5),
                key("", "return"),
            ),
            together(
                "custom currency: open prefix via text and cancel",
                click("", 335, 238),
                key("", "escape"),
            ),
            together(
                "custom currency: empty prefix",
                click("", 335, 238),
                key("", "ctrl+u"),
                key("", "return"),
            ),
            together(
                "custom currency: edit suffix past 15-byte limit via button",
                click("", 206, 254),
                key("", "ctrl+u"),
                text("", "SUFFIX_1234567890", 5),
                key("", "return"),
            ),
            together(
                "custom currency: open suffix via text and cancel",
                click("", 335, 254),
                key("", "escape"),
            ),
            together(
                "custom currency: empty suffix",
                click("", 335, 254),
                key("", "ctrl+u"),
                key("", "return"),
            ),
            click("custom currency: raise euro year from never to 2000", 212, 270),
            click("custom currency: raise euro year to 2001", 212, 270),
            click("custom currency: lower euro year back to 2000", 200, 270),
            click(
                "custom currency: lower euro year to never (disables down)", 200, 270
            ),
            together(
                "custom currency: type euro year below 2000 (clamps to 2000)",
                click("", 335, 270),
                key("", "ctrl+u"),
                text("", "1999", 5),
                key("", "return"),
            ),
            together(
                "custom currency: type euro year above MAX_YEAR (clamps to 5000000)",
                click("", 335, 270),
                key("", "ctrl+u"),
                text("", "9999999", 5),
                key("", "return"),
            ),
            click("custom currency: lower euro year from 5000000", 200, 270),
            click(
                "custom currency: raise euro year back to 5000000 (disables up)",
                212,
                270,
            ),
            together(
                "custom currency: open euro year query and cancel",
                click("", 335, 270),
                key("", "escape"),
            ),
            together(
                "custom currency: empty euro year (sets never)",
                click("", 335, 270),
                key("", "ctrl+u"),
                key("", "return"),
            ),
            together(
                "custom currency: set non-empty prefix and suffix for config",
                click("", 206, 238),
                text("", "Q", 5),
                key("", "return"),
                click("", 206, 254),
                text("", "z", 5),
                key("", "return"),
            ),
            unseen(
                click("custom currency: click preview (non-button click)", 320, 290)
            ),
            click("game options: close over custom currency window", 121, 56),
        ),
        changes=PAUSED,
    ),
    # The game options and custom currency window in Hebrew (right to left): currency window,
    # settings tree, arrows, a setting's dropdown list, and the GUI scale slider.
    "gui-options-right-to-left": Script(
        "32bpp-optimized",
        (
            click("main toolbar: open the settings menu", 588, 11, 4),
            click("settings menu: open the game options", 560, 28),
            click("game options: open the currencies", 319, 205),
            wheel("currencies: scroll to the bottom", 300, 300, -30),
            click("currencies: choose custom currency", 350, 455),
            click("custom currency: raise rate", 421, 206),
            click("custom currency: lower rate", 433, 206),
            click("custom currency: raise euro year", 421, 270),
            click("custom currency: lower euro year", 433, 270),
            click("custom currency: close window", 443, 184),
            click("game options: turn to advanced", 125, 82),
            click("settings tree: unfold graphics page", 440, 177),
            click("settings tree: lower graph line thickness in RTL", 511, 273, 15),
            click("settings tree: raise graph line thickness in RTL", 499, 273, 15),
            click("settings tree: unfold localisation page", 440, 161),
            click("settings tree: open velocity units dropdown in RTL", 505, 177),
            click("settings tree: pick a velocity unit in RTL", 450, 201),
            click("settings tree: open velocity units dropdown again in RTL", 505, 177),
            click(
                "settings tree: close velocity units dropdown by its own button in RTL",
                505,
                177,
            ),
            click("settings tree: expand all", 480, 324),
            click("settings tree: collapse all", 319, 324),
            click("game options: turn to graphics", 416, 82),
            drag("game options: drag scale slider in RTL", (476, 131), (450, 131), 20),
        ),
        settings={
            "misc": {"language": "hebrew.lng"},
            "gui": {"settings_restriction_mode": 2},
        },
        changes=PAUSED,
    ),
    "gui-drawing": Script(
        "32bpp-anim",
        (
            key("main view: show bounding boxes", "ctrl+b"),
            click("main toolbar: zoom out", 430, 11),
            click("main toolbar: zoom in", 409, 11),
            key("main view: hide bounding boxes", "ctrl+b"),
            key("show dirty blocks", "ctrl+i"),
            move("main view: move over dirty blocks", 200, 300),
            key("open the town directory", "f5"),
            key("hide dirty blocks", "ctrl+i"),
            key("show widget outlines", "ctrl+o"),
            key("hide widget outlines", "ctrl+o"),
            key("close the town directory", "delete"),
            menu("help"),
            click("help menu: open the sprite aligner", 560, 108),
            click("sprite aligner: pick a sprite", 326, 51),
            click("main view: pick the sprites of the transmitter", 157, 388),
            click("sprite aligner: show the second one", 320, 85),
            click("sprite aligner: zoom in", 326, 281),
            key("close the sprite aligner", "delete"),
            key("main view: make everything transparent", "x"),
            key("main view: make everything opaque", "x"),
            *CURSORS,
            menu("settings"),
            click("settings menu: open the game options", 80, 28),
            click("game options: turn to graphics", 240, 81),
            click("game options: double the interface size", 283, 127, 30),
            move("move the large cursor", 200, 400),
            key("close the game options", "delete"),
            WATER,
            resize("shrink window to 64 by 200 over water", 64, 200),
            newgame_with_same_tick_resize(),
        ),
        ("CmdBuildTrainDepot", "CmdBuildVehicle", "CmdMoveRailVehicle"),
        settings={"gui": {"newgrf_developer_tools": "true"}},
        save=LATER_SAVE,
        files=CLEAR_CONSOLE,
    ),
    # What the back-end of `opengl.rs` draws, by each of its three programs. This one has a
    # buffer of its own for the colours that the palette animates, and both stay mapped. The
    # window that grows shows its lowest left part, and black where it had no pixels before.
    "gui-opengl": Script(
        "40bpp-anim",
        (
            *CURSORS,
            WATER,
            *GRAPHICS_OPTIONS,
            click("game options: double the interface size", 283, 127, 30),
            move("move the large cursor", 200, 400),
            move("move the large cursor to the corner", 632, 474),
            click("game options: open the resolutions", 480, 418),
            click("game options: choose 800x600", 480, 212, 30),
            move("move the cursor in the larger window", 300, 500),
        ),
        ("CmdBuildTrainDepot", "CmdBuildVehicle", "CmdMoveRailVehicle"),
        save=LATER_SAVE,
        files=CLEAR_CONSOLE,
        opengl={},
    ),
    # Without the extensions that keep a buffer mapped or clear it in one call. The game chooses
    # its blitter: the save's NewGRF asks for 32bpp and changes the mouse's cursor, and the new
    # game does without it.
    "gui-opengl-8bpp": Script(
        "8bpp-optimized",
        (
            key("open the aircraft list", "shift+f4"),
            drag("aircraft list: drag a helicopter away", (320, 85), (500, 400)),
            key("close the aircraft list", "delete"),
            click("main toolbar: end the pause", 10, 11),
            WATER,
            by_console("a new game, whose blitter has 8bpp", "newgame 1"),
            pause("main view: the water moves in 8bpp", 60),
            key("open the rail toolbar", "shift+f7"),
            click("rail toolbar: choose the demolition", 408, 49),
            move("main view: move there with the demolition", 300, 200, 40),
            *GRAPHICS_OPTIONS,
            click("game options: open the resolutions", 410, 232),
            click("game options: choose 800x600", 410, 256, 30),
            move("move the cursor in the larger window", 300, 500),
        ),
        save=LATER_SAVE,
        newgrf_cursor=True,
        changes={"NGRF": {0: {"palette": newgrf_cursor.GRFP_BLT_32BPP}}},
        settings={
            "misc": {"support8bpp": "system", "global_aa": "false"},
            "game_creation": {"map_x": 6, "map_y": 6},
        },
        files=CLEAR_CONSOLE,
        opengl=OPENGL_3_3,
        chooses=("8bpp-optimized", "40bpp-anim", "8bpp-optimized"),
    ),
    "gui-opengl-32bpp": Script(
        "32bpp-optimized",
        (
            key("open the aircraft list", "shift+f4"),
            drag("aircraft list: drag a helicopter away", (320, 85), (500, 400)),
            key("close the aircraft list", "delete"),
            *GRAPHICS_OPTIONS,
            click("game options: open the resolutions", 410, 232),
            click("game options: choose 800x600", 410, 256, 30),
            move("move the cursor in the larger window", 300, 500),
        ),
        save=LATER_SAVE,
        opengl={},
    ),
    # The SDL2 window lifecycle, resizing (including below 64x64), exposed/leave/enter events,
    # rightclick_emulate, Alt+Enter and Game Options fullscreen, and Tab fast-forward (#1522).
    "gui-window": Script(
        "8bpp-optimized",
        (
            resize("resize the window larger", 800, 600),
            resize("resize the window smaller", 500, 380),
            resize("resize the window below 64 by 64", 40, 30),
            resize("resize the window back to 640 by 480", 640, 480),
            unseen(window_event("expose the window", "exposed")),
            window_event("mouse leaves the window", "leave"),
            window_event("mouse enters the window", "enter"),
            with_ctrl(drag("right-click scroll by Ctrl+drag", (320, 240), (260, 200))),
            *GRAPHICS_OPTIONS,
            with_system(key("toggle full screen on by Alt+Enter", "alt+return")),
            with_system(key("toggle full screen off by Alt+Enter", "alt+return")),
            resize("resize the window back to 640 by 480 again", 640, 480),
            with_system(click("game options: turn full screen on", 143, 262)),
            key("close the game options", "delete"),
            wheel_precise(
                "scroll map by precise wheel deltas", (320, 240), (0, 0), (1.5, -2.5)
            ),
            key("end the pause", "f1"),
            key("fast forward by holding Tab", "tab", wait=10, held=30),
        ),
        ("CmdPause",),
        settings={
            "misc": {"rightclick_emulate": "true"},
            "gui": {
                "fast_forward_speed_limit": 300,
                "scroll_mode": 0,
                "scrollwheel_scrolling": 1,
            },
        },
        video_params=("no_mouse_capture",),
    ),
    # Every key of SDL's `_vk_mapping` that no other script presses, each bound to a distinct
    # window-opening hotkey so swapping any two keys changes the screen, plus toggling VSync in
    # the game options under `sdl-opengl` (#1522).
    "gui-sdl-keys": Script(
        "32bpp-optimized",
        (
            *(
                step
                for name, action in (
                    ("0", "smallmap"),
                    ("numpad 0", "smallmap"),
                    ("numpad 1", "town_list"),
                    ("numpad 2", "subsidies"),
                    ("numpad 3", "station_list"),
                    ("numpad 4", "finances"),
                    ("numpad 5", "companies"),
                    ("numpad 6", "story_book"),
                    ("numpad 7", "goal_list"),
                    ("numpad 8", "graphs"),
                    ("numpad 9", "league"),
                    ("y", "industry_list"),
                    ("numpad divide", "train_list"),
                    ("numpad multiply", "roadveh_list"),
                    ("numpad minus", "ship_list"),
                    ("numpad plus", "aircraft_list"),
                    ("numpad enter", "build_rail"),
                    ("numpad period", "build_road"),
                    ("slash", "build_docks"),
                    ("semicolon", "build_airport"),
                    ("left bracket", "build_trees"),
                    ("backslash", "music"),
                    ("right bracket", "ai_debug"),
                    ("quote", "terraform"),
                    ("comma", "extra_viewport"),
                    ("period", "sign_list"),
                )
                for step in (
                    key(f"open {action} with {name}", name, wait=2),
                    key(f"close {action}", "delete", wait=2),
                )
            ),
            *GRAPHICS_OPTIONS,
            click("game options: turn vsync on", 143, 294, wait=4),
            click("game options: turn vsync off", 143, 294, wait=10),
        ),
        files={
            "hotkeys.cfg": """\
[maintoolbar]
smallmap = 0
town_list = 1
subsidies = 2
station_list = 3
finances = 4
companies = 5
story_book = 6
goal_list = 7
graphs = 8
league = 9
industry_list = Y
train_list = NUM_DIV
roadveh_list = NUM_MUL
ship_list = NUM_MINUS
aircraft_list = NUM_PLUS
zoomin =
zoomout =
build_rail = NUM_ENTER
build_road = NUM_DOT
build_docks = SLASH
build_airport = SEMICOLON
build_trees = L_BRACKET
music = BACKSLASH
ai_debug = R_BRACKET
terraform = SINGLEQUOTE
extra_viewport = COMMA
sign_list = PERIOD
"""
        },
        opengl={},
    ),
    # What `viewport.cpp` draws. The view starts at 2x out, two levels from the last.
    "gui-viewport": Script(
        "32bpp-anim",
        (
            wheel("main view: zoom out to 4x", 320, 240, -1),
            drag("main view: scroll at 4x", (400, 300), (300, 200), button=RIGHT),
            wheel("main view: zoom out to 8x", 320, 240, -1),
            key("main view: scroll left at 8x", "left", held=15),
            key("main view: scroll up at 8x, past the north corner", "up", held=30),
            key("main view: scroll down at 8x", "down", held=30),
            wheel("main view: zoom in to 4x", 320, 240, 1),
            wheel("main view: zoom in to 2x", 320, 240, 1),
            wheel("main view: zoom in to 1x", 320, 240, 1),
            drag("main view: scroll at 1x", (400, 300), (330, 210), button=RIGHT),
            wheel("main view: zoom in to 2x in", 320, 240, 1),
            wheel("main view: zoom in to 4x in", 320, 240, 1),
            key("main view: scroll at 4x in", "right", held=15),
            wheel("main view: zoom out to 2x again", 320, 240, -3),
            menu("towns"),
            click("towns menu: open the town directory", 160, 28),
            click("town directory: show the town of Runtston", 60, 94, 90),
            key("close the town directory", "delete"),
            key("main view: show bounding boxes", "ctrl+b"),
            wheel("main view: zoom in with bounding boxes", 320, 240, 1),
            wheel("main view: zoom out with bounding boxes", 320, 240, -1),
            key("main view: hide bounding boxes", "ctrl+b"),
            menu("map"),
            click("map menu: open an extra viewport", 130, 38),
            drag("extra viewport: move it over the main view", (120, 30), (330, 120)),
            click("extra viewport: zoom out", 235, 355),
            drag("extra viewport: scroll", (330, 220), (280, 190), button=RIGHT),
            drag("main view: scroll below it", (100, 400), (160, 340), button=RIGHT),
            drag("main view: scroll back", (160, 340), (20, 400), button=RIGHT),
            key("close the extra viewport", "delete"),
            *(
                unseen(step) if number in unseen_here else step
                for held, word, unseen_here, last in (
                    ("ctrl", "transparent", {6, 8, 9}, 9),
                    ("ctrl+shift", "invisible", {6, 8}, 8),
                )
                for number, what in enumerate(TRANSPARENCY[:last], 1)
                for step in (key(f"make {what} {word}", f"{held}+{number}", 6),)
            ),
            key("main view: make everything opaque", "x"),
            click("main toolbar: end the pause", 10, 11),
            pause("vehicles and moving tiles are drawn again", 60),
            # What `viewport/movement.rs` does: following a vehicle and what ends it,
            # and scrolling and zooming below windows and at the limits.
            key("open the road vehicles", "shift+f2"),
            click("road vehicles: open the first", 400, 282),
            click("road vehicles: close them", 6, 229),
            double_click("vehicle window: let the main view follow it", 203, 29, 40),
            # Off the centre, and the view still follows: it does not zoom to the cursor.
            wheel("main view: zoom out while it follows", 500, 330, -1, 30),
            wheel("main view: zoom in while it follows", 140, 380, 1, 30),
            drag(
                "main view: scroll, which ends the following",
                (400, 300),
                (300, 340),
                button=RIGHT,
            ),
            double_click(
                "vehicle window: let the main view follow it again", 203, 29, 40
            ),
            key("main view: scroll by a key, which ends it too", "down", held=15),
            click(
                "vehicle window: open a view that follows it", 203, 29, 40, ctrl=True
            ),
            drag("vehicle window: move it over the view", (100, 29), (330, 180)),
            drag(
                "main view: scroll below both, up and left",
                (100, 400),
                (150, 440),
                button=RIGHT,
            ),
            drag(
                "main view: scroll below both, down and right",
                (150, 440),
                (60, 400),
                button=RIGHT,
            ),
            wheel("main view: zoom in at a corner", 60, 420, 1),
            wheel("main view: zoom out at another", 600, 420, -1),
            wheel("extra view: zoom out off its centre", 40, 200, -1),
            wheel("extra view: zoom in off its centre", 200, 330, 1),
            key("close the windows", "delete"),
            key("open the town directory", "f5"),
            click("town directory: show the town of Runtston again", 60, 94, 90),
            menu("map"),
            click("map menu: open the small map", 130, 25),
            drag("small map: scroll it", (400, 250), (330, 200), button=RIGHT),
            click(
                "town directory: show the town again, which moves the small map",
                60,
                94,
                30,
            ),
            key("close the small map and the directory", "delete"),
            wheel("main view: zoom out to 8x to reach the corners", 320, 240, -2),
            key("main view: scroll beyond the north corner", "up", held=90),
            key("main view: scroll beyond the west corner", "left", held=120),
            key("main view: scroll beyond the south corner", "down", held=120),
            key("main view: scroll beyond the east corner", "right", held=120),
            menu("map"),
            click("map menu: open an extra viewport", 130, 38),
            menu("settings"),
            click("settings menu: open the game options", 80, 28),
            click("game options: turn to advanced", 474, 81),
            click("game options: open the categories", 300, 113),
            click("game options: show every setting", 300, 150),
            click("game options: enter the filter", 300, 141),
            text("game options: filter", "zoom", 20),
            click("game options: open the largest zoom", 162, 192),
            click("game options: allow no more than 2x", 162, 206, 30),
            wheel("main view: zoom in as far as possible", 60, 420, 4),
            wheel("extra view: zoom in as far as possible", 60, 150, 4),
            click("game options: open the smallest zoom", 162, 176),
            click("game options: allow no less than 1x", 170, 210, 30),
        ),
        settings={"gui": {"newgrf_developer_tools": "true"}},
    ),
    # What an extra viewport does itself (`viewport_gui.cpp`): its zoom buttons at the two
    # limits, its other buttons, its number, and what `windows.cfg` keeps of it. The main
    # view follows a vehicle, which moving the view away must end.
    "gui-extra-viewport": Script(
        "32bpp-anim",
        (
            key("open the road vehicles", "shift+f2"),
            click("road vehicles: open the first shown", 400, 80),
            click("road vehicles: close them", 6, 30),
            double_click("vehicle window: let the main view follow it", 203, 264, 30),
            key("close the vehicle window", "delete"),
            menu("map"),
            click("map menu: open an extra viewport, which cannot zoom in", 130, 38),
            click("extra viewport: zoom out by the button", 33, 265),
            click("extra viewport: zoom in by the button", 11, 265),
            wheel("extra viewport: zoom out by the wheel to the limit", 60, 150, -3),
            wheel("extra viewport: zoom in by the wheel to the limit", 60, 150, 3),
            drag("extra viewport: scroll it", (120, 150), (60, 100), button=RIGHT),
            click("extra viewport: move the main view to its place", 90, 265, 60),
            drag("main view: scroll away", (400, 300), (330, 210), button=RIGHT),
            click("extra viewport: move it to the main view's place", 190, 265, 60),
            wheel("extra viewport: zoom out", 60, 150, -1),
            click("extra viewport: move the main view, which is closer", 90, 265, 60),
            drag("extra viewport: scroll it back", (60, 100), (120, 150), button=RIGHT),
            click("extra viewport: move it, which is farther", 190, 265, 60),
            drag("extra viewport: make it larger", (294, 284), (380, 340)),
            click("extra viewport: keep it open", 379, 30, ctrl=True),
            click("extra viewport: keep its size for others", 366, 30, ctrl=True),
            menu("map"),
            click("map menu: open a second one", 130, 38),
            unseen(move("main view: point at a tile", 60, 420)),
            key("open a third at the tile below the mouse", "v"),
            unseen(move("main toolbar: point at no tile", 300, 11)),
            key("open a fourth at the main view's place", "v"),
            click("first extra viewport: close it", 6, 30),
            key("open another, which takes its number", "v"),
        ),
        # `ZoomLevel::Normal` and `ZoomLevel::Out2x`.
        settings={"gui": {"zoom_min": 2, "zoom_max": 3}},
    ),
    # What `viewport.cpp` draws over the tiles that a tool, a station or a town selects.
    # Trees are invisible, as they would hide it.
    "gui-highlight": Script(
        "32bpp-anim",
        (
            drag("main view: scroll", (400, 400), (100, 200), button=RIGHT),
            key("make trees invisible", "ctrl+shift+2"),
            click("main view: open the town", 155, 350),
            click("town window: show its coverage", 125, 178),
            click("town window: open the local authority", 37, 178),
            click("local authority: show the zone", 531, 28),
            click("local authority: hide the zone", 531, 28),
            click("town window: hide its coverage", 125, 178),
            key("close the town's windows", "delete"),
            click("main view: open the station", 192, 335),
            click("station window: show its coverage", 125, 142),
            key("close the station", "delete"),
            wheel("main view: zoom in", 450, 200, 1),
            click("main toolbar: end the pause", 10, 11, 4),
            menu("landscaping"),
            click("landscaping menu: open the toolbar", 560, 28),
            click("landscaping: choose to raise land", 515, 49),
            move("raise land: over flat land", 330, 250),
            move("raise land: over a slope", 165, 215),
            click("raise land: raise a corner", 321, 290),
            click("raise land: raise another corner", 257, 386),
            click("raise land: raise it again, for steep slopes", 257, 380),
            move("raise land: over the top", 257, 372),
            move("raise land: over a steep slope", 257, 395),
            move("raise land: over a steep slope's side", 240, 390),
            key("close the landscaping toolbar", "delete"),
            key("open the rail toolbar", "shift+f7"),
            click("rail toolbar: choose autorail", 386, 49),
            click("autorail: build on half a tile", 321, 285),
            *autorail_pieces("flat land", 385, 194),
            *autorail_pieces("the half tile", 321, 276),
            *autorail_pieces("the steep slope", 257, 370),
            *autorail_pieces("the inclined slope", 175, 340),
            drag("autorail: along the X axis", (420, 200), (260, 280)),
            drag("autorail: along the Y axis", (240, 230), (360, 290)),
            drag("autorail: to the right, upper", (200, 330), (380, 330)),
            drag("autorail: to the right, lower", (200, 352), (380, 352)),
            drag("autorail: down, on the right", (340, 220), (340, 400)),
            drag("autorail: down, on the left", (300, 220), (300, 400)),
            click("rail toolbar: remove", 607, 49),
            move("autorail: remove, in red", 420, 200),
            click("rail toolbar: choose the demolition", 408, 49),
            drag("demolition: a rectangle", (450, 380), (450, 430)),
            with_ctrl(drag("demolition: a diagonal one", (420, 370), (520, 420))),
            click("rail toolbar: choose the tunnel", 585, 49),
            click("tunnel: fail", 90, 350),
            click("error message: close it", 6, 95),
            click("rail toolbar: choose the station", 488, 49),
            click("station picker: show the coverage", 390, 222),
            move("station picker: over flat land", 250, 400),
            move("station picker: over a slope", 170, 215),
            click("rail toolbar: remove", 607, 49),
            move("station picker: remove, in red", 250, 390),
            key("close the rail toolbar", "delete"),
            wheel("main view: zoom out", 320, 240, -1),
            drag("main view: scroll to the edge", (100, 100), (400, 400), button=RIGHT),
            menu("landscaping"),
            click("landscaping menu: open it at the edge", 560, 28),
            click("landscaping: choose to level land", 537, 49),
            move("level land: beyond the edge", 100, 200),
            move("level land: at the edge", 200, 290),
            drag("level land: over the edge", (220, 300), (160, 230)),
            click("landscaping: choose to raise land again", 515, 49),
            click("raise land: fail, for the red square", 387, 373, 30),
        ),
        ("CmdLevelLand", "CmdBuildSingleRail", "CmdBuildRailroadTrack", "CmdClearArea"),
    ),
    # Tools that take a click or a drag (`viewport/placing.rs`, `viewport/drag.rs`): every
    # method of dragging with its measuring tip, what ends a drag, and what else a click in
    # a view does.
    "gui-placing": Script(
        "32bpp-anim",
        (
            drag("main view: scroll", (400, 400), (100, 200), button=RIGHT),
            key("make trees invisible", "ctrl+shift+2"),
            click("main toolbar: end the pause", 10, 11, 4),
            key("open the finances", "f8"),
            click("finances: borrow as much as possible", 70, 337, ctrl=True),
            key("close the finances", "delete"),
            wheel("main view: zoom in", 450, 200, 1),
            menu("roads"),
            click("roads menu: open the road toolbar", 500, 33),
            click("road toolbar: choose autoroad", 386, 48),
            sweep(
                "autoroad: along the X axis, over a slope",
                (430, 120),
                (260, 200),
                40,
                150,
            ),
            sweep(
                "autoroad: along the Y axis, over a slope", (450, 290), (590, 352), 100
            ),
            click("road toolbar: choose the road along the X axis", 342, 48),
            sweep("road along X: away from the line", (300, 330), (180, 340), 60, 200),
            click("road toolbar: choose the road along the Y axis", 364, 48),
            sweep("road along Y: away from the line", (60, 300), (180, 330), 50, 150),
            during(
                drag("road along Y: Escape during the drag", (250, 300), (330, 340)),
                key("during the drag", "escape"),
            ),
            click("road toolbar: choose autoroad again", 386, 48),
            click("road toolbar: choose the tunnel instead", 585, 48),
            move("tunnel: over a slope", 175, 222),
            move("tunnel: over flat land", 300, 260),
            key("close the road toolbar", "delete"),
            drag("main view: scroll again", (600, 420), (100, 170), button=RIGHT),
            key("open the rail toolbar", "shift+f7"),
            click("rail toolbar: choose the vertical rail", 296, 49),
            sweep(
                "vertical rail: around, then to the right of the line",
                (200, 300),
                (270, 400),
                40,
                160,
            ),
            click("rail toolbar: choose the horizontal rail", 340, 49),
            sweep(
                "horizontal rail: around, then on the line, over a slope",
                (150, 420),
                (420, 420),
                40,
                160,
            ),
            click("rail toolbar: choose autorail", 386, 49),
            sweep(
                "autorail: from the left of a tile",
                (350, 266),
                (290, 296),
                30,
                40,
                50,
                180,
            ),
            sweep(
                "autorail: from the right of a tile",
                (460, 220),
                (540, 220),
                30,
                40,
                50,
                180,
            ),
            sweep(
                "autorail: from the middle of a tile",
                (400, 340),
                (400, 400),
                30,
                40,
                50,
                180,
            ),
            click("rail toolbar: choose the signals", 516, 49),
            sweep("signals: along the rail", (180, 420), (380, 420), 40, 160),
            click("rail toolbar: choose the station", 488, 49),
            sweep(
                "station: larger than the spread, then a small one",
                (80, 330),
                (110, 330),
                300,
                560,
            ),
            click("rail toolbar: choose the rail along the Y axis", 362, 49),
            drag("rail along Y: build it", (450, 330), (610, 410)),
            click("rail toolbar: choose the waypoint", 454, 49),
            sweep(
                "waypoint: along the X axis, beyond the limit",
                (350, 266),
                (350, 266),
                100,
                560,
            ),
            sweep(
                "waypoint: along the Y axis, beyond the limit",
                (512, 361),
                (512, 361),
                100,
                560,
            ),
            key("close the rail toolbar", "delete"),
            click("main view: open the waypoint", 512, 361),
            click("waypoint window: show its coverage", 118, 138),
            click("waypoint window: rename it", 17, 29),
            click("waypoint name: choose to move it", 417, 254),
            click("main view: move the waypoint's name", 523, 362),
            key("close the waypoint", "delete"),
            click("main view: open the station", 80, 330),
            click("station window: rename it", 17, 29),
            click("station name: choose to move it", 417, 254),
            click("main view: move the station's name", 110, 320),
            click("station window: show its coverage", 125, 142),
            key("open the rail toolbar", "shift+f7"),
            click("rail toolbar: choose the demolition", 408, 49),
            click("demolition: a part of the covered station", 80, 330),
            drag("demolition: the rest of the covered station", (60, 330), (130, 330)),
            click("rail toolbar: choose the station again", 488, 49),
            click("station: ask what to join", 480, 270, ctrl=True),
            move("join window: the selection is frozen", 520, 420),
            key("close the windows", "delete"),
            key("open the rail toolbar for a drag", "shift+f7"),
            click("rail toolbar: choose autorail to be closed", 386, 49),
            during(
                drag(
                    "autorail: the toolbar closes during the drag",
                    (480, 270),
                    (560, 310),
                ),
                key("during the drag", "delete"),
            ),
            menu("landscaping"),
            click("landscaping menu: open the toolbar", 560, 28),
            click("landscaping: choose to level land", 537, 49),
            sweep("level land: around, over a slope", (500, 180), (530, 200), 60, 200),
            with_ctrl(
                sweep(
                    "level land: a diagonal one around", (200, 180), (230, 230), 60, 200
                )
            ),
            key("close the landscaping toolbar", "delete"),
            key("open the tree window", "shift+f11"),
            click("tree window: choose a tree", 90, 100),
            drag("trees: plant an area", (300, 300), (330, 380)),
            key("close the tree window", "delete"),
            key("open the road vehicles", "shift+f2"),
            click("road vehicles: open the second", 400, 118),
            click("vehicle window: open its orders", 240, 317),
            click("road vehicles: open the first", 400, 82),
            click("road vehicles: close them", 6, 29),
            click("vehicle window: let the main view go there", 593, 277),
            click("orders: choose where to go", 380, 366),
            click("orders: miss the vehicle", 120, 120),
            click("orders: pick the vehicle, to share its orders", 348, 243, ctrl=True),
            key("orders: choose nothing", "escape"),
            click("main view: click it", 364, 251),
            click("main view: stop it", 372, 253, ctrl=True),
            key("close the vehicles' windows", "delete"),
            menu("waterways"),
            click("waterways menu: open the toolbar", 520, 28),
            click("waterways toolbar: choose the dock", 585, 49),
            move("dock: at the shore", 408, 400),
            move("dock: at another place of the shore", 380, 440),
            move("dock: over land", 300, 200),
            key("close the waterways toolbar", "delete"),
            wheel("main view: zoom out", 320, 240, -2),
            key("main view: scroll to the south corner", "down", held=40),
            key("open the rail toolbar at the edge", "shift+f7"),
            click("rail toolbar: choose the vertical rail at the edge", 296, 49),
            sweep(
                "vertical rail: beyond the map's south corner",
                (278, 215),
                (278, 230),
                60,
                300,
            ),
            click("rail toolbar: choose the horizontal rail at the edge", 340, 49),
            sweep(
                "horizontal rail: beyond the map's south corner",
                (278, 215),
                (278, 215),
                60,
                300,
            ),
        ),
        (
            *("CmdBuildLongRoad", "CmdBuildRailroadTrack", "CmdBuildSignalTrack"),
            *("CmdBuildRailStation", "CmdBuildRailWaypoint", "CmdMoveWaypointName"),
            *("CmdMoveStationName", "CmdClearArea", "CmdLevelLand", "CmdPlantTree"),
            *("CmdCloneOrder", "CmdStartStopVehicle"),
        ),
        settings={"gui": {"smooth_scroll": "false"}},
    ),
    # The landscaping toolbar (`terraform_gui.cpp`): each tool by its button and by its key, with
    # Ctrl for a diagonal area, and its place below another toolbar. The save has no free edges,
    # so an area that is dragged beyond a southern one ends before it.
    "gui-landscaping": Script(
        "32bpp-optimized",
        (
            wheel("main view: zoom in", 450, 200, 1),
            at_tile(key("open the landscaping toolbar by its key", "l"), 103, 64),
            click("landscaping: choose to lower land", 471, 49),
            click("lower land: one corner", *tile_at(0, 0)),
            key("landscaping: choose to raise land, by its key", "w"),
            drag("raise land: an area", tile_at(-2, -4), tile_at(0, -2)),
            key("landscaping: choose to lower land, by its key", "q"),
            drag("lower land: an area", tile_at(1, 2), tile_at(3, 4)),
            click("landscaping: choose to raise land", 493, 49),
            with_ctrl(drag("raise land: a diagonal", tile_at(4, -4), tile_at(4, 0))),
            key("landscaping: choose to level land, by its key", "e"),
            drag("level land: over a slope", tile_at(-2, -4), tile_at(-3, 0)),
            click("landscaping: raise the button again", 515, 49),
            click("landscaping: choose to level land", 515, 49),
            with_ctrl(drag("level land: a diagonal", tile_at(1, 2), tile_at(3, 2))),
            key("landscaping: choose the demolition, by its key", "d"),
            drag("demolition: an area", tile_at(4, -4), tile_at(6, -2)),
            click("landscaping: raise the demolition's button", 541, 49),
            click("landscaping: choose the demolition", 541, 49),
            with_ctrl(drag("demolition: a diagonal", tile_at(-2, -6), tile_at(-2, -3))),
            click("landscaping: choose to buy land", 563, 49),
            drag("buy land: an area", tile_at(0, 0), tile_at(1, 1)),
            key("landscaping: end buying land, by its key", "u"),
            key("landscaping: choose it again", "u"),
            with_ctrl(drag("buy land: a diagonal", tile_at(5, 1), tile_at(5, 5))),
            click("landscaping: open the trees", 585, 49),
            click("tree window: close it", 6, 29),
            key("landscaping: open the trees, by their key", "i"),
            click("tree window: close it again", 6, 29),
            click("landscaping: choose the sign", 607, 49),
            click("main view: place a sign", *tile_at(-2, 1)),
            text("sign window: type its name", "Here"),
            key("sign window: accept", "return"),
            quick_sign("There", *tile_at(2, 5)),
            click("landscaping: open the object picker", 629, 49),
            key("close both windows", "delete"),
            key("open the landscaping toolbar by the key that raises land", "w"),
            at_tile(click("raise land: fail below a house", 320, 240, 30), 88, 58),
            key("landscaping: open the object picker, by its key", "p"),
            key("close both windows again", "delete"),
            key("open the toolbar by the key that levels land", "e"),
            at_tile(
                drag("level land: beyond the edge", (320, 240), (320, 380)), 251, 251
            ),
            key("landscaping: choose to buy land at the edge", "u"),
            drag("buy land: beyond the edge", (320, 240), (320, 380)),
            key("open the rail toolbar", "a"),
            key("open the landscaping toolbar below it", "l"),
        ),
        (
            *("CmdLevelLand", "CmdClearArea", "CmdBuildObjectArea"),
            *("CmdPlaceSign", "CmdRenameSign"),
        ),
        save=COMPANIES_SAVE,
        additions=Additions(),
        pickers="all",
        settings={"gui": {"link_terraform_toolbar": "false"}},
        files=CLEAR_CONSOLE,
    ),
    # The tree window (`tree_gui.cpp`) of a toyland, which has three trees in a row: one type and any
    # type, one tile, an area and a diagonal one, and everything that ends the planting.
    "gui-trees": Script(
        "32bpp-optimized",
        (
            key("pause", "f1"),
            wheel("main view: zoom in", 450, 200, 1),
            key("open the tree window by its key", "shift+f11"),
            click("tree window: choose the first type", 20, 64),
            click("trees: plant one", 480, 220),
            click("trees: plant another beside it", 480, 220),
            drag("trees: plant an area", (300, 100), (300, 200)),
            click("tree window: choose the type again, which ends it", 20, 64),
            click("tree window: choose any type", 58, 193),
            drag("trees: plant any types", (400, 380), (300, 420)),
            click("tree window: choose any type again, which ends it", 58, 193),
            click("tree window: choose the last type", 95, 162),
            with_ctrl(drag("trees: plant a diagonal", (200, 260), (330, 260))),
            click("tree window: another type instead", 57, 113),
            key("stop placing", "escape"),
            click("tree window: choose a type", 95, 64),
            together(
                "trees: plant until the tile is full, and fail",
                *(click("", 480, 220),) * 3,
            ),
            key("open the rail toolbar, which leaves the trees", "a"),
            key("rail toolbar: choose the demolition, which ends the trees", "6"),
            click("tree window: choose a type, which ends the demolition", 20, 113),
            key("close both windows", "delete"),
            key("open the tree window again", "shift+f11"),
        ),
        ("CmdPlantTree",),
        settings={
            "game_creation": {"landscape": "toyland"},
            "construction": {"command_pause_level": 3},
        },
        seed=1514,
    ),
    # The window that shapes the land in the scenario editor, in the tropics. The save was played, so
    # there is something to remove when the landscape is reset, buoys as well.
    "gui-editor-landscaping": Script(
        "32bpp-optimized",
        (
            wheel("main view: zoom in", 450, 200, 1),
            at_tile(key("open the land generation by its key", "f4"), 50, 106),
            click("land generation: no size below one", 156, 91),
            click("land generation: choose to lower land", 38, 51),
            click("lower land: one corner", *tile_at(2, 3)),
            key("land generation: choose to raise land, by its key", "w"),
            click("raise land: one corner", *tile_at(4, -1)),
            click("land generation: a size of two", 156, 78),
            click("land generation: a size of three", 156, 78),
            click("raise land: the lowest of an area", *tile_at(-2, 1)),
            key("land generation: choose to lower land, by its key", "q"),
            click("lower land: the highest of an area", *tile_at(3, 3)),
            together(
                "land generation: the largest size",
                *(click("", 156, 78),) * 5,
            ),
            click("land generation: no larger one", 156, 78),
            click("land generation: one less", 156, 91),
            click("land generation: choose the rocks", 104, 51),
            drag("rocks: an area over the shore", tile_at(-3, -4), tile_at(1, -2)),
            key("land generation: end the rocks, by their key", "r"),
            click("land generation: choose the desert", 126, 51),
            drag("desert: an area", tile_at(-2, 0), tile_at(3, 4)),
            key("land generation: end the desert, by its key", "t"),
            key("land generation: choose it again", "t"),
            with_ctrl(drag("desert: take a part back", tile_at(0, 1), tile_at(1, 2))),
            click("land generation: choose to level land", 82, 51),
            drag("level land: an area", tile_at(-4, 3), tile_at(-1, 5)),
            click("land generation: choose the demolition", 16, 51),
            drag("demolition: an area", tile_at(4, 1), tile_at(5, 3)),
            click("land generation: a new scenario", 82, 112),
            key("close the new scenario's window", "delete"),
            key("open the land generation again", "f4"),
            click("land generation: reset the landscape", 82, 125),
            click("question: refuse", 272, 260),
            at_tile(click("land generation: reset it, at a station", 82, 125), 70, 95),
            click("question: confirm", 368, 260),
        ),
        ("CmdTerraformLand", "CmdLandscapeClear", "CmdLevelLand", "CmdClearArea"),
        save=LATER_SAVE,
        changes={"PATS": {0: {"game_creation.landscape": 2}}},
        editor=True,
        files=CLEAR_CONSOLE,
    ),
    # The tree window of the editor, with its groups of trees. Only those of a chosen type that needs
    # a rainforest make one.
    "gui-editor-trees": Script(
        "32bpp-optimized",
        (
            wheel("main view: zoom in", 450, 200, 1),
            at_tile(key("open the tree window by its key", "f9"), 50, 106),
            click("tree window: choose a tree of the rainforest", 20, 64),
            drag("trees: single ones, along the way", tile_at(0, 5), tile_at(3, 5)),
            click("tree window: small groups", 75, 206),
            click("trees: a small group, which makes a rainforest", *tile_at(-1, 6)),
            click("tree window: any type", 75, 193),
            click("trees: a small group of any type", *tile_at(2, 0)),
            click("tree window: large groups", 124, 206),
            click("trees: a large group of any type", *tile_at(0, 3)),
            click("tree window: a cactus instead", 131, 113),
            drag("trees: large groups, along the way", tile_at(-1, 2), tile_at(2, 2)),
            click("tree window: single trees again", 26, 206),
            click("trees: a cactus on the island", 512, 80),
            click("tree window: trees everywhere", 75, 219),
            click("tree window: trees everywhere again", 75, 219),
            key("stop placing", "escape"),
        ),
        ("CmdPlantTree",),
        save=LATER_SAVE,
        changes={"PATS": {0: {"game_creation.landscape": 2}}},
        editor=True,
        files=CLEAR_CONSOLE,
    ),
    # The list of bridges (`bridge_gui.cpp`): every order both ways, the scrollbar, a larger size, a
    # choice by a click, by keys and with Ctrl, for rails, roads and trams, and no bridge that fits.
    "gui-bridges": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(key("open the rail toolbar", "a"), 77, 36),
            key("rail toolbar: choose the bridge", "b"),
            drag("rail bridge: open the list", tile_at(-2, -4), tile_at(-2, 0)),
            click("bridges: the slowest first", 415, 197),
            sort_bridges("cost", 1),
            click("bridges: the most expensive first", 415, 197),
            sort_bridges("number", 0),
            click("bridges: the lowest number first", 415, 197),
            wheel("bridges: scroll down", 466, 251, -2),
            drag("bridges: scroll back by the bar", (560, 240), (560, 200)),
            drag("bridges: make the list longer", (560, 292), (560, 345)),
            click("bridges: choose the second", 466, 239),
            click("rail bridge: from its end, in the same order", *tile_at(-2, -4)),
            key("bridges: choose the third by its digit", "3"),
            click("rail bridge: from its end again", *tile_at(-2, -4)),
            key("bridges: choose the fifth by its digit and Shift", "shift+5"),
            drag("rail bridge: fail at a station", tile_at(-3, 0), tile_at(-7, 0)),
            with_ctrl(
                drag(
                    "rail bridge: too long for the last type",
                    tile_at(4, -5),
                    tile_at(4, 5),
                )
            ),
            click("bridges: close the list, which has one type", 353, 353),
            drag("rail bridge: too long for any", tile_at(4, -5), tile_at(4, 8)),
            together(
                "road toolbar: choose the bridge",
                key("", "delete"),
                key("", "j"),
                key("", "b"),
            ),
            drag("road bridge: open the list", tile_at(1, -4), tile_at(1, 0)),
            click("bridges: choose the second for the road", 370, 287),
            together(
                "rail toolbar: choose the bridge again",
                key("", "delete"),
                key("", "a"),
                key("", "b"),
            ),
            with_ctrl(
                drag("rail bridge: the last type again", tile_at(3, -4), tile_at(3, 0))
            ),
            together(
                "road toolbar: choose the bridge, after one for rails",
                key("", "delete"),
                key("", "j"),
                key("", "b"),
            ),
            with_ctrl(
                drag("road bridge: the last type again", tile_at(5, 1), tile_at(5, 5))
            ),
            together(
                "tram toolbar: choose the bridge",
                key("", "delete"),
                key("", "u"),
                key("", "b"),
            ),
            click("tram bridge: over the road's, from its end", *tile_at(1, -4)),
            click("bridges: choose the third for both", 242, 247),
            together(
                "road toolbar: choose the bridge again",
                key("", "delete"),
                key("", "j"),
                key("", "b"),
            ),
            click("road bridge: over the tram's", *tile_at(1, -4)),
            click("road toolbar: close it, and the list with it", 336, 30),
        ),
        ("CmdBuildBridge",),
        save=LATER_SAVE,
        additions=Additions(),
        newgrf_bridges=True,
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": "[roadtoolbar]\nautoroad = 3,GLOBAL+J\n"
            "[tramtoolbar]\nautoroad = 3,GLOBAL+U\n",
        },
    ),
    # The same windows in a language that is read from right to left, with the rail toolbar on the
    # other side of the landscaping toolbar.
    "gui-landscaping-right-to-left": Script(
        "32bpp-optimized",
        (
            together(
                "main view: zoom in, without trees",
                wheel("", 450, 200, 1),
                key("", "ctrl+shift+2"),
            ),
            at_tile(key("open the rail toolbar, with the other", "a"), 77, 36),
            key("open the tree window", "shift+f11"),
            key("rail toolbar: choose the bridge", "b"),
            drag("rail bridge: open the list", tile_at(0, 3), tile_at(0, 7)),
            click("bridges: the slowest first", 575, 341),
            click("bridges: choose the third", 541, 407),
        ),
        ("CmdBuildBridge",),
        save=LATER_SAVE,
        additions=Additions(),
        newgrf_bridges=True,
        changes={"PATS": {0: {"construction.command_pause_level": 3}}},
        settings={
            "misc": {"language": "hebrew.lng"},
            "gui": {"link_terraform_toolbar": "true"},
        },
        files=CLEAR_CONSOLE,
    ),
    # A spectator, whom the toolbars open nothing for (`terraform_gui.cpp`, `tree_gui.cpp`). Only a
    # network game has one, so the game is a server of its own: it takes a port that is free, is not
    # advertised, and has the player as its one client.
    "gui-spectator": Script(
        "32bpp-optimized",
        (
            click("title: open the multiplayer window", 319, 244, 40),
            together(
                "multiplayer: type the player's name",
                click("", 554, 28),
                text("", "Player"),
            ),
            click("multiplayer: start a server", 554, 450, 40),
            together(
                "start server: type its name",
                click("", 320, 197),
                text("", "Server"),
            ),
            click("start server: load a game", 404, 273, 40),
            click("load window: choose the save", 188, 182),
            click("load window: load it", 497, 374, 120),
            key("open the landscaping toolbar", "l"),
            key("open the tree window", "shift+f11"),
            key("open the industry funding", "f12"),
            by_console("become a spectator", "move 1 255"),
            unseen(key("the toolbar's key leaves it as it is", "l")),
            unseen(key("a global key of the toolbar", "w")),
            unseen(key("the key of the trees", "shift+f11")),
            unseen(key("the key of the industry funding", "f12")),
            key("close the windows", "delete"),
            unseen(key("the toolbar's key opens none", "l")),
            unseen(key("a global key of the toolbar opens none", "w")),
            unseen(key("the key of the trees opens none", "shift+f11")),
            unseen(key("the key of the industry funding opens none", "f12")),
            by_console("take the company again", "move 1 1"),
            key("the global key opens the toolbar", "w"),
            key("the key opens the industry funding again", "f12"),
        ),
        ("CmdRenamePresident",),
        settings={
            "network": {
                "server_port": 0,
                "server_game_type": "local",
                "participate_survey": "no",
            },
        },
        loads=False,
        files={**CLEAR_CONSOLE, "save/played.sav": COMPANIES_SAVE.read_bytes()},
        shows_folder=True,
        networked=True,
    ),
    # The list of windows (`window.rs`, `window/list.rs`): their order, what closes with a
    # window, where the focus goes, and the news that waits for a frame.
    "gui-windows": Script(
        "32bpp-optimized",
        (
            key("open the small map", "f4", 4),
            key("open the town directory", "f5", 4),
            key("open the subsidies", "f6", 4),
            key("open the stations", "f7", 4),
            key("open the finances", "f8", 4),
            key("open the operating profit graph", "f10", 4),
            key("open the company league", "f11", 4),
            key("open the industry directory", "f12", 4),
            key("open the trains", "shift+f1", 4),
            key("open the road vehicles", "shift+f2", 4),
            click("operating profit graph: raise it", 300, 71),
            click("subsidies: raise them", 30, 440),
            click("stations: raise them", 200, 43),
            click("operating profit graph: raise it again", 500, 71),
            click("subsidies: close them, in the middle", 6, 343),
            key("industry funding: raise it, as it is open", "f12"),
            click("main toolbar: end the pause", 10, 11),
            click("industry funding: fund a bank", 187, 285),
            click("main view: fail to fund it", 560, 420),
            click("town directory: open the sort orders beside the message", 520, 43),
            click("stations: raise them, which closes the sort orders", 200, 43),
            click("error message: close it", 370, 160),
            key("industry funding: raise it, whose tool is active", "f12"),
            click("industry funding: close it with its tool", 71, 99),
            click("town directory: raise it", 500, 29),
            double_click("town directory: open the keyboard for its filter", 580, 43),
            click("keyboard: type a letter into the filter", 300, 260),
            click("town directory: show the town, so the keyboard closes", 440, 56, 60),
            click("town directory: make it sticky", 632, 29),
            key("close the windows that are not sticky", "delete"),
            click("town directory: close it", 416, 29),
            click("main view: open the town", 320, 226),
            click("town window: open the local authority", 37, 178),
            click("town window: rename the town", 17, 29),
            click("town window: close it with the question", 6, 29),
            key("close the local authority", "delete"),
            menu("industries"),
            click("industries menu: open the industry directory", 360, 28),
            click("industry directory: show an industry", 60, 80, 60),
            key("close the industry directory", "delete"),
            click("main view: open the industry", 320, 255),
            click("industry window: open its cargo graph", 185, 168),
            click("industry window: close it with the graph", 6, 29),
            pause("the game goes on without the closed windows", 90),
            key("open the rail toolbar", "shift+f7"),
            click("rail toolbar: open the station picker", 488, 49),
            move("station picker: a station under the mouse", 300, 300),
            click("rail toolbar: close it with the picker and the tool", 291, 29),
        ),
        settings={"gui": {"smooth_scroll": "false"}},
    ),
    # Where a new window goes, by each attempt of the original to place one, and what moves and
    # sizes a window later.
    # Drop-down lists: how each opens, scrolls, chooses and closes.
    "gui-drop-down": Script(
        "32bpp-optimized",
        (
            carry(
                "settings menu: let the button go beside it", (52, 11), (320, 300, 4)
            ),
            carry("settings menu: let it go on an entry", (52, 11), (80, 28, 4)),
            carry(
                "currencies: hold the button below the list, above it and on one",
                (500, 205),
                (300, 475, 60),
                (300, 206, 20),
                (300, 300, 4),
            ),
            carry(
                "currencies: let the button go beside them", (500, 205), (60, 300, 4)
            ),
            wheel("currencies: scroll by the wheel", 300, 300, -2),
            click("currencies: scroll by the arrow", 501, 460),
            drag("currencies: scroll by the bar", (501, 260), (501, 300)),
            click("currencies: pick one", 200, 300),
            click("game options: open the currencies again", 500, 205),
            click("currencies: close them by a click elsewhere", 560, 300),
            drag("game options: move it down", (320, 56), (320, 113)),
            click("game options: open the currencies upwards", 500, 256),
            wheel("currencies: scroll up", 300, 150, 2),
            click("currencies: close them by their button", 500, 256),
            click("game options: open the currencies once more", 500, 256),
            click("game options: close it with its list", 121, 113),
            click("stations menu: let the button go, which opens them", 157, 11),
            click("stations: open the cargoes", 207, 44),
            with_ctrl(hold("cargoes: take one out", 207, 100, 8)),
            click("cargoes: show more, which replaces the list", 207, 166),
            with_ctrl(hold("cargoes: put another in or out", 207, 110, 8)),
            click("cargoes: choose one alone", 207, 100),
            key("close the stations", "delete"),
            click("trains menu: let the button go, which opens them", 325, 11),
            click("trains: open what to do with the list", 529, 249),
            click("the list: replace the vehicles", 529, 262),
            click("vehicle replacement: open the kinds", 232, 70),
            click("kinds: choose the wagons", 232, 92),
            click("vehicle replacement: choose a wagon", 380, 95),
            click("vehicle replacement: open the ways to start", 150, 345),
            unseen(click("ways to start: a disabled one", 80, 368)),
            click("ways to start: the other one", 80, 358),
            click("vehicle replacement: close it", 19, 44),
            click("trains: open one", 445, 90),
            click("train: open its orders", 241, 335),
            click("orders: choose the first", 200, 292),
            click("orders: open the ways to load, of which one is hidden", 236, 354),
            click("ways to load: a full load of all", 185, 376),
        ),
        ("CmdSetAutoReplace", "CmdModifyOrder"),
        settings={"gui": {"toolbar_dropdown_autoselect": "true"}},
    ),
    # Keys: which window, list or edit box gets each, what `hotkeys.cfg` makes of them, and what
    # the timers of windows do.
    "gui-keys": Script(
        "32bpp-optimized",
        (
            key("a key of two global lists: the first opens the sign list", "k"),
            key("the same key again", "k"),
            text("sign list: a letter that is a hotkey goes to the filter", "k"),
            key("sign list: clear the filter", "escape"),
            key("sign list: leave the empty filter", "escape"),
            key("close the sign list", "delete"),
            key("a global key opens the landscaping toolbar", "w"),
            key("landscaping toolbar: its global key as its own", "q"),
            key("landscaping toolbar: a key of its own", "u"),
            key("stop placing", "escape"),
            key("close the landscaping toolbar", "delete"),
            key("a key of the main window goes before the toolbar's", "f5"),
            key("the same key takes it back", "f5"),
            key("a key that the main window refuses reaches the toolbar", "f8"),
            key("close the finances", "delete"),
            unseen(key("a key of an item without a value", "f6")),
            unseen(key("a key of an item with an empty value", "f7")),
            unseen(key("the default key of a changed item", "f12")),
            key("the new key of that item opens the industry funding", "ctrl+shift+j"),
            key("open the town directory", "n"),
            unseen(key("town directory: focus the filter", "f")),
            text("town directory: filter", "fun"),
            unseen(key("town directory: an arrow moves the caret alone", "left", 4)),
            key("town directory: a key the filter does not take", "f9"),
            key(
                "town directory: delete goes to the filter, which keeps the focus",
                "delete",
            ),
            key("town directory: clear the filter", "escape"),
            unseen(key("town directory: leave the empty filter", "escape")),
            key("close all", "delete"),
            with_ctrl(unseen(pause("Ctrl alone, whose key nothing has", 10))),
            key("a global key opens the rail toolbar", "a"),
            with_ctrl(pause("rail toolbar: Ctrl alone turns to removing", 10)),
            click("main view: remove a rail where there is none", 120, 400),
            pause("the error closes itself", 420),
            key("rail toolbar: a second key of an item", "5"),
            key("close the rail toolbar", "delete"),
            key("scroll to the right", "right", held=15),
            key("scroll faster to the right", "shift+right", held=15),
            key("scroll up", "up", held=15),
            key("scroll faster down", "shift+down", held=15),
            key("scroll to the left", "left", held=15),
            key("open the console", "backquote", 20),
            text("console: type a command", "echo f5"),
            key("console: delete a letter", "backspace"),
            key("console: accept", "return"),
            text("console: the typed key closes it", "`", 20),
            key("open the town directory again", "n"),
            unseen(click("town directory: enter the filter by a click", 180, 43)),
            click("town directory: open the keyboard on the screen", 180, 43),
            text("keyboard on the screen: type", "dun"),
            key("keyboard on the screen: accept", "return"),
            key("close all", "delete"),
            click("main toolbar: zoom out", 430, 11, 2),
            pause("main toolbar: the button rises after its timeout", 40),
        ),
        settings={"gui": {"auto_scrolling": 0}},
        # The keys are names that the original knows, in both spellings, and does not know, and keys
        # that several lists claim.
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": """\
[scenedit_maintoolbar]
pause = SHIFT+A,CTRL+A,ALT+A,META+A,GLOBAL+A,GLOBAL+SHIFT+CTRL+ALT+META+Z
fastforward = ESC,BACKSPACE,INS,DEL,PAGEUP,PAGEDOWN,END,HOME,RETURN,SPACE
settings = F12,F11,F10,F9,F8,F7,F6,F5,F4,F3,F2,F1,BACKQUOTE,PAUSE
saveload = NUM_DIV,NUM_MUL,NUM_MINUS,NUM_PLUS,NUM_ENTER,NUM_DOT
gen_land = SLASH,SEMICOLON,EQUALS,L_BRACKET,BACKSLASH,R_BRACKET,SINGLEQUOTE,COMMA,PERIOD,MINUS
gen_town = /,;,=,[,\\,],',.,-
gen_industry = shift+f1, Ctrl + a ,\tz,0,9,!,~
build_road = NOPE,A+B,AB,F13,,+,SHIFT+NOPE,Q
build_tram = A,A,a
build_docks = SHIFT+
build_trees = SHIFT+CTRL
build_sign = \u00e9,A\u00e9
music
land_info =
terraform = "CTRL+L"

[no_such_list]
pause = F1

[global]
no_such_item = F1
toggle_transparency = F5
close_news = F8

[signlist]
focus_filter_box = GLOBAL+K

[terraform]
lower = GLOBAL+K,GLOBAL+Q

[maintoolbar]
town_list = N,F5
subsidies
station_list =
industry_list = CTRL+SHIFT+J
""",
        },
    ),
    # What a click, a held button, the wheel and a resting mouse do to windows (`window/mouse.rs`).
    "gui-mouse": Script(
        "32bpp-anim",
        (
            key("open the subsidies", "f6"),
            drag("subsidies: move them down", (250, 30), (350, 310)),
            key("open the town directory", "f5"),
            # It was above the subsidies until now, so only its lower edge snaps.
            jump("town directory: jump beside them", (60, 30), (164, 116)),
            drag("town directory: snap to their left edge", (164, 116), (166, 118)),
            drag("town directory: move it away", (160, 114), (400, 40)),
            drag("town directory: make it larger", (564, 222), (600, 263)),
            drag("town directory: smaller than it goes", (600, 262), (350, 60)),
            wheel("town directory: turn the wheel over the list", 440, 90, -2),
            wheel("town directory: turn it over the scrollbar", 563, 82, 1),
            unseen(wheel("town directory: turn it over a button", 376, 56, -1)),
            hold("town directory: hold the lower arrow", 563, 108, 40),
            drag("town directory: move the scrollbar", (563, 85), (563, 62)),
            unseen(wheel("town directory: unshade it, as it is", 441, 42, -1)),
            wheel("town directory: shade it by its caption", 441, 42, 1),
            wheel("town directory: unshade it by its caption", 441, 42, -1),
            wheel("town directory: shade it by its button", 534, 42, 1),
            wheel("town directory: unshade it by its button", 534, 42, -1),
            click("town directory: open the sort orders", 449, 56),
            click("town directory: the same click closes them", 449, 56),
            click("town directory: go to the default size", 547, 42),
            drag("town directory: make it larger again", (564, 222), (600, 263)),
            click("town directory: keep this size", 583, 42, ctrl=True),
            drag("town directory: make it smaller", (600, 262), (564, 222)),
            click("town directory: go to the kept size", 547, 42),
            with_ctrl(double_click("town directory: forget that size", 583, 42)),
            click("town directory: go to the default size again", 583, 42),
            click_apart("town directory: enter the filter", (521, 56), (515, 56)),
            double_click("town directory: open the keyboard", 521, 56),
            click("subsidies: make them sticky, without the keyboard", 592, 310),
            unseen(right_click("subsidies: sticky windows stay", 343, 369)),
            right_click("town directory: close it by a right click", 400, 80),
            click("subsidies: close them", 106, 310),
            key("open the small map", "f4"),
            click("small map: show the industries", 473, 289),
            move("small map: a type of industry blinks", 40, 300, 30),
            move("small map: leave it at once, so nothing blinks", 600, 400, 30),
            key("close the small map", "delete"),
            menu("settings"),
            click("settings menu: open the game options", 80, 28),
            move("game options: rest for a tip", 400, 82, 40),
            move("game options: move a little, so it stays", 403, 82),
            move("game options: move more, so it goes", 390, 84),
            pause("game options: rest for it again", 30),
            click("game options: turn to advanced", 474, 81),
            click("game options: reset all, which asks a question", 450, 323),
            click("game options: the question holds them back", 474, 81),
            pause("the question's white border goes", 40),
            click("question: answer no", 271, 265),
            click("game options: close them", 121, 56),
            click("main toolbar: end the pause", 10, 11),
            key("open the rail toolbar", "shift+f7"),
            click("rail toolbar: choose the depot", 432, 49),
            click("main view: build a depot", 440, 320),
            key("close the rail toolbar", "delete"),
            click("main view: open the depot", 440, 320),
            click("depot: open the new vehicles", 76, 161),
            click("new vehicles: choose the mail van", 480, 154),
            click("new vehicles: buy one", 423, 272),
            click("new vehicles: buy another", 423, 272),
            click("new vehicles: choose the engine", 480, 120),
            click("new vehicles: buy it", 423, 272),
            right_click("depot: hold the right button on a van", 98, 44, 20),
            drag("depot: take the van out of the train", (98, 44), (98, 75)),
            drag("depot: sell it", (70, 60), (337, 56)),
            move("train window: over the button that starts it", 111, 295),
            move("train window: leave it at once", 500, 400),
            during(
                drag("train window: it closes during the drag", (111, 176), (200, 300)),
                key("during the drag", "shift+delete"),
            ),
        ),
        (
            "CmdBuildTrainDepot",
            "CmdBuildVehicle",
            "CmdMoveRailVehicle",
            "CmdSellVehicle",
        ),
        settings={"gui": {"right_click_wnd_close": "except sticky"}},
        save=LATER_SAVE,
    ),
    # Errors of the configuration: the settings' wait in a queue, and a NewGRF's is shown at once.
    "gui-config-errors": Script(
        "8bpp-optimized",
        (
            click("the missing NewGRF's error: close it", 188, 210),
            click("the first setting's error: close it", 188, 210),
            click("the second setting's error: close it", 188, 210),
            click("the list's error: close it", 188, 210),
        ),
        settings={
            "gui": {"autosave_interval": "many", "window_snap_radius": "3x"},
            "music": {"custom_1": "1,2,3"},
            "newgrf": {"missing.grf": "1"},
        },
    ),
    # What `viewport.cpp` and `texteff.cpp` draw over the world. The tree of the signs gives
    # the third one before the second, which is drawn over it.
    "gui-signs": Script(
        "32bpp-anim",
        (
            wheel("main view: zoom out to 4x", 320, 240, -1),
            drag("main view: scroll", (545, 325), (320, 240), button=RIGHT),
            wheel("main view: zoom in to 2x", 320, 240, 1),
            *placed_sign("Alpha", 200, 340),
            *placed_sign("Beta with a long name", 232, 340),
            *placed_sign("Gamma with a long name", 184, 332),
            *placed_sign("Over the stations", 330, 250),
            click("main view: click the upper one of two signs", 205, 328),
            key("sign window: close it", "escape"),
            click("main view: click the lower one of two signs", 150, 324),
            text("sign window: type more", " too"),
            click("sign window: choose to move the sign", 400, 254),
            click("main view: move the sign there", 420, 200),
            click("main view: click the sign to delete", 240, 332),
            double_click("sign window: open the keyboard on the screen", 300, 241),
            drag("keyboard on the screen: off the sign window", (320, 178), (320, 300)),
            click("sign window: delete the sign, with its keyboard", 340, 254),
            click("main view: click a station over a sign", 345, 246),
            click("station window: rename the station", 18, 29),
            text("station name: type more", " Port"),
            key("station name: accept", "return"),
            key("close the station", "delete"),
            click("main view: click the town's name", 300, 226),
            click("town window: rename the town", 18, 29),
            text("town name: type more", "by"),
            key("town name: accept", "return"),
            key("close the town", "delete"),
            key("make signs transparent", "ctrl+1"),
            key("make signs invisible", "ctrl+shift+1"),
            click("main view: click the town's name without signs", 300, 226),
            key("close the town again", "delete"),
            unseen(click("main view: click an invisible station", 280, 246)),
            key("make signs opaque", "ctrl+1"),
            wheel("main view: zoom out to 4x again", 320, 240, -1),
            wheel("main view: zoom out to 8x", 320, 240, -1),
            *display_options("hide"),
            *display_options("show"),
            wheel("main view: zoom in to 2x again", 320, 240, 2),
            click("main toolbar: end the pause", 10, 11),
            pause("vehicles arrive, for income and percentages", 450),
            key("hide the loading indicators", "ctrl+9"),
            key("show the loading indicators", "ctrl+9"),
            pause("a vehicle loads", 60),
            key("close the finances of the new year", "delete"),
            pause("a train arrives", 200),
            menu("landscaping"),
            click("landscaping menu: open the toolbar", 575, 33),
            click("landscaping: choose the demolition", 560, 49),
            click("main view: clear trees, for a cost that rises", 120, 400, 15),
            click("main toolbar: pause while it rises", 10, 11),
            wheel("main view: zoom in to the cost", 120, 380, 1),
            unseen(pause("the cost does not rise", 30)),
        ),
        (
            *("CmdPlaceSign", "CmdRenameSign", "CmdMoveSign"),
            *("CmdRenameStation", "CmdRenameTown", "CmdClearArea"),
        ),
        save=LATER_SAVE,
    ),
    # The sign list with its filter, and the sign window.
    "gui-sign-list": Script(
        "32bpp-optimized",
        (
            menu("landscaping"),
            click("landscaping menu: open the toolbar", 575, 33),
            quick_sign("sign 10", 120, 300),
            quick_sign("Beta", 200, 340),
            quick_sign("sign 9", 280, 300),
            quick_sign("", 360, 340),
            quick_sign("alpha", 440, 300),
            quick_sign("", 120, 380),
            quick_sign("Sign 2", 200, 420),
            quick_sign("Zeta", 280, 380),
            menu("map"),
            click("map menu: open the sign list", 130, 58),
            drag("sign list: make it as small as it gets", (351, 149), (300, 60)),
            wheel("sign list: scroll by the wheel", 100, 70, -1),
            click("sign list: scroll by the arrow", 300, 84),
            drag("sign list: scroll by the bar", (300, 68), (300, 50)),
            drag("sign list: make it larger", (300, 99), (340, 139)),
            unseen(key("sign list: enter the filter by its key", "f")),
            text("sign list: filter", "sIgn"),
            click("sign list: match the case", 302, 138),
            text("sign list: a filter that nothing matches", "x"),
            click("sign list: ignore the case, and still nothing matches", 302, 138),
            click("sign list: clear the filter by its button", 262, 138),
            unseen(click("sign list: enter the filter by a click", 100, 138)),
            click("sign list: open the keyboard on the screen", 100, 138),
            text("keyboard on the screen: type", "eta"),
            key("keyboard on the screen: accept", "return"),
            click("sign list: shade it", 313, 30),
            click("sign list: unshade it", 313, 30),
            click("sign list: clear the filter by its button again", 262, 138),
            click("sign list: shade it again", 313, 30),
            quick_sign("Newer", 120, 220),
            click("sign list: unshade it, with a sign more", 313, 30),
            click("main view: delete a sign by Ctrl", 285, 381, ctrl=True),
            click("sign list: show the sign of a row", 60, 64),
            click("main view: open that sign", 320, 236),
            click("sign window: go to the sign before", 434, 255),
            click("sign window: go to the first sign", 434, 255),
            click("sign window: go back, to the last sign", 434, 255),
            click("sign window: go on, to the first sign", 445, 255),
            click("sign window: open an extra viewport", 444, 226, ctrl=True),
            drag("main view: scroll away", (560, 300), (500, 330), button=RIGHT),
            click("sign window: show the sign", 444, 226),
            click("sign window: go to the last sign again", 434, 255),
            click("sign window: go to the last sign but one", 434, 255),
            text("sign window: type more", "9"),
            click("sign window: accept, and the list keeps its order", 218, 255),
            pause("sign list: the timer sorts the renamed sign", 200),
            click("main view: open the renamed sign", 320, 236),
            click("sign window: choose to move it", 399, 255),
            click("sign window: choose not to", 399, 255),
            click("sign window: choose to move it again", 399, 255),
            unseen(click("sign window: enter the name", 300, 241)),
            text("sign window: type more before the move", "th"),
            click("main view: move the sign there", 500, 400),
            click("main view: open the moved sign", 500, 400),
            click("sign window: cancel", 279, 255),
            click("main view: open the moved sign again", 500, 400),
            click("sign window: delete it", 339, 255),
            click("sign list: close it", 6, 30),
            key("open the sign list by its global key, with the filter", "k"),
            text("sign list: filter again", "sign"),
            key("sign list: clear the filter", "escape"),
            menu("settings"),
            # Only the player has signs here, which stay in the list.
            click("settings menu: hide the competitors' signs", 120, 198),
        ),
        ("CmdPlaceSign", "CmdRenameSign", "CmdMoveSign"),
        files={"hotkeys.cfg": "[signlist]\nfocus_filter_box = F,GLOBAL+K\n"},
    ),
    # The widgets and the graphs in a language written from right to left. Without NewGRFs only
    # the house picker shows a matrix, and it opens only once a game setting allows it.
    "gui-right-to-left": Script(
        "32bpp-anim",
        (
            key("open the town directory", "f5"),
            click("town directory: sort downwards", 590, 43),
            click("town directory: open the sort orders", 505, 43),
            click("town directory: sort by population", 530, 65),
            drag("town directory: make it smaller", (416, 210), (450, 110)),
            wheel("town directory: scroll by the wheel", 560, 90, -1),
            drag("town directory: make it larger", (416, 110), (350, 200)),
            click("town directory: shade it", 377, 29),
            click("town directory: unshade it", 377, 29),
            key("close the town directory", "delete"),
            click("main toolbar: open the industries menu", 320, 11, 4),
            click("industries menu: open the industry directory", 250, 28),
            click("industry directory: scroll by the right arrow", 634, 201),
            click("industry directory: scroll by the left arrow", 195, 201),
            hold("industry directory: scroll on by the held arrow", 195, 201, 40),
            drag("industry directory: scroll by the bar", (400, 201), (385, 201)),
            click("industry directory: scroll back by a page", 624, 201),
            click("industry directory: scroll on by a page", 210, 201),
            key("close the industry directory", "delete"),
            key("open the small map", "f4"),
            drag("small map: scroll", (300, 120), (200, 150), button=RIGHT),
            click("small map: show the vehicles", 169, 288),
            key("close the small map", "delete"),
            click("main toolbar: open the settings menu", 588, 11, 4),
            click("settings menu: open the game options", 560, 28),
            click("game options: turn to sound", 322, 81),
            click("game options: turn the effects down", 400, 126),
            drag("game options: turn the music up", (310, 154), (150, 154)),
            click("game options: turn to advanced", 120, 81),
            click("game options: expand all categories", 480, 325),
            click("game options: scroll down by the arrow", 84, 308),
            hold("game options: scroll down by the held arrow", 84, 308, 40),
            click("game options: scroll down by a page", 84, 290),
            drag("game options: scroll by the bar", (84, 185), (84, 250)),
            # The caret may be in the dark half of its blinking.
            unseen(click("game options: enter the filter", 300, 141)),
            text("game options: filter", "placimg", 20),
            *caret("game options", "right", "right", "left"),
            key("game options: delete the letter before the caret", "backspace"),
            text("game options: type the right one", "n", 20),
            *caret("game options", "home"),
            click("game options: open the choices for houses", 505, 192),
            click("game options: allow the placing of houses", 480, 217),
            key("close the game options", "delete"),
            click("main toolbar: open the towns menu", 509, 11, 4),
            click("towns menu: open the house picker", 480, 38),
            click("house picker: choose the town centre", 570, 119),
            click("house picker: choose another house", 388, 147),
            *(click("house picker: make the pictures larger", 275, 59),) * 5,
            wheel("house picker: scroll its matrix", 388, 122, -1),
            key("close the house picker", "delete"),
            click("main toolbar: open the landscaping menu", 68, 11, 4),
            click("landscaping menu: open the toolbar", 55, 33),
            quick_sign("Alpha", 320, 300),
            quick_sign("Beta", 320, 380),
            click("main toolbar: open the map menu", 546, 11, 4),
            click("map menu: open the sign list", 520, 58),
            key("close the sign list and the toolbar", "delete"),
            key("open the league of the companies", "f11"),
            key("close the league", "delete"),
            # Thick lines from right to left, in graphs wider than the screen.
            choose("graphs menu: the operating profit", (367, 11), 28),
            click("operating profit: open the key", 65, 30),
            drag("key: move it down", (515, 30), (515, 365)),
            drag("operating profit: move it to see the start", (300, 30), (53, 30)),
            click("key: hide the company", 515, 371),
            click("key: show the company", 515, 371),
            key("close the graph and the key", "delete"),
            choose("graphs menu: the payment rates", (367, 11), 78),
            click("payment rates: hide livestock", 119, 116),
            move("payment rates: valuables blink under the mouse", 119, 124, 60),
            drag("payment rates: make them larger", (82, 220), (20, 400)),
            key("close the payment rates", "delete"),
            shown_graph("factory", at_tile(click("", 320, 240), 71, 72), (456, 207)),
            click("factory: hide what was transported", 40, 119),
            click("factory: show quarters", 40, 291),
            drag("factory: move the graph to see the start", (500, 44), (147, 44)),
            key("close the factory with its graph", "delete"),
            choose("graphs menu: the performance", (367, 11), 58),
            click("performance: open the details", 115, 30),
            key("close the performance and its details", "delete"),
            choose("help menu: open the manual", (10, 11), 38),
            click("manual: open the readme", 247, 226),
            click("readme: do not wrap", 50, 29),
        ),
        ("CmdChangeSetting",),
        settings={
            "misc": {"language": "hebrew.lng"},
            "gui": {"settings_restriction_mode": 2, "graph_line_thickness": 5},
        },
        files={**CLEAR_CONSOLE, **text_files.HELP_FILES},
    ),
    # Every key of an edit box, pasting, the caret in a text wider than its box, the keyboard on
    # the screen, a box for numbers, and what a new interface size does to a text. The caret may
    # be in the dark half of its blinking, so a step that moves it alone may change nothing.
    "gui-text-boxes": Script(
        "32bpp-optimized",
        (
            key("open the town directory", "f5"),
            unseen(click("town directory: enter the filter", 175, 43)),
            paste("town directory: paste a filter", "dun"),
            click("town directory: show the first town", 60, 56, 90),
            click("main view: open the town", 320, 226),
            click("town window: rename the town", 249, 29),
            key("town name: delete all", "ctrl+u"),
            text(
                "town name: type words, one with a combining mark",
                "One two e\u0301x four",
            ),
            *caret("town name", "left", "ctrl+left", "ctrl+left", "right"),
            key("town name: delete the character with its mark", "backspace"),
            text("town name: type it again", "ae\u0301"),
            key("town name: delete the mark alone", "backspace"),
            text("town name: type the mark again", "\u0301"),
            *caret("town name", "left"),
            key(
                "town name: delete the character after the caret, and its mark",
                "delete",
            ),
            key("town name: delete the word before the caret", "ctrl+backspace"),
            *caret("town name", "home", "ctrl+right"),
            key("town name: delete the word after the caret", "ctrl+delete"),
            *caret("town name", "end"),
            paste("town name: paste up to a line break", " five\nsix"),
            paste(
                "town name: paste more than it takes",
                " " + "W\u00c9 " * 20,
                "shift+insert",
            ),
            unseen(text("town name: type into the full box", "z")),
            *caret("town name", "ctrl+left", "ctrl+left", "ctrl+left", "home"),
            unseen(paste("town name: paste from an empty clipboard", "")),
            click("town name: clear it by the button", 438, 241),
            unseen(key("town name: delete before the start", "backspace")),
            double_click("town name: open the keyboard on the screen", 300, 241),
            click("keyboard on the screen: q", 230, 244),
            click("keyboard on the screen: shift", 207, 280),
            click("keyboard on the screen: a, large by shift", 239, 262),
            click("keyboard on the screen: s, small again", 257, 262),
            click("keyboard on the screen: caps", 212, 262),
            click("keyboard on the screen: d, large by caps", 275, 262),
            click("keyboard on the screen: end caps", 212, 262),
            click("keyboard on the screen: space", 324, 298),
            click("keyboard on the screen: f", 293, 262),
            click("keyboard on the screen: backspace", 428, 210),
            click("keyboard on the screen: left", 419, 298, 24),
            click("keyboard on the screen: left again", 419, 298, 24),
            click("keyboard on the screen: g, before the last letter", 311, 262),
            click("keyboard on the screen: right", 437, 298, 24),
            click("keyboard on the screen: accept", 356, 210),
            double_click("town directory: open the keyboard on the screen", 175, 43),
            click("keyboard on the screen: x", 266, 280),
            click("keyboard on the screen: cancel, which takes x back", 248, 210),
            click("town directory: enter the filter again", 175, 43, 40),
            paste("town directory: paste more than the filter shows", "WWW " * 6),
            *caret("town directory", "ctrl+left", "ctrl+left", "ctrl+left", "home"),
            menu("settings"),
            click("settings menu: open the game options", 80, 28),
            click("game options: turn to advanced", 474, 81),
            click("game options: enter the filter", 300, 141, 24),
            text("game options: filter", "scroll", 20),
            click("game options: choose a setting", 316, 270),
            click("game options: enter its number", 316, 270),
            key("number: delete all", "ctrl+u"),
            unseen(text("number: type a letter", "a")),
            paste("number: paste digits before a letter", "3b7"),
            key("number: accept", "return"),
            click("game options: turn to graphics", 240, 81),
            click("game options: set the interface to twice its size", 282, 128, 24),
            click("game options: turn to the filter, whose text has grown", 590, 108),
            *caret("filter", "home"),
        ),
        ("CmdRenameTown",),
    ),
    # The console: its command line, history, suggestions, backlog and sizes, and commands that
    # close it from inside its own key press. Its first lines, which are cleared, name the build.
    "gui-console": Script(
        "8bpp-optimized",
        (
            choose("help menu: open the console", (MENUS["help"], 11), 58, 20),
            *command("echo one"),
            *command("nonsense"),
            key("console: accept nothing", "return"),
            *command("  echo two"),
            *command("echo two"),
            *(key("console: go back in the history", "up"),) * 3,
            unseen(key("console: go back past its end", "up", 24)),
            *(key("console: go on in the history", "down"),) * 3,
            unseen(key("console: go on past its end", "down", 24)),
            text("console: type the start of commands", "scr"),
            *(key("console: complete it", "tab"),) * 5,
            key("console: delete all", "ctrl+u"),
            text("console: type the start of a command to help with", "help ec"),
            *(key("console: complete that", "tab"),) * 3,
            key("console: delete all of it", "ctrl+u"),
            text("console: type what is no command", "echo ec"),
            unseen(key("console: suggest nothing", "tab")),
            key("console: delete that", "ctrl+u"),
            *command('echo "' + "many words that wrap " * 8 + '"'),
            *command("list_cmds"),
            key("console: scroll back by a page", "shift+page up"),
            key("console: scroll back by a line", "shift+up"),
            key("console: scroll on by a line", "shift+down"),
            key("console: scroll on by a page", "shift+page down"),
            wheel("console: scroll back by the wheel", 100, 100, 3),
            key("console: end the scrolling", "escape"),
            wheel("console: scroll back by the wheel again", 100, 100, 200),
            text("console: type, which ends the scrolling", "x"),
            key("console: show it on the whole screen", "ctrl+return"),
            key("console: show it on a third of the screen", "ctrl+return"),
            text("console: type more than fits", " many words that do not wrap" * 5),
            *caret("console", "ctrl+left", "left", "home", "end"),
            key("console: delete the last word", "ctrl+backspace"),
            paste("console: paste", "p\u00e4ste\nd"),
            key("console: clear the backlog", "ctrl+l"),
            click("main view: click beside the console", 400, 400, 24),
            click("console: enter it again", 300, 100, 24),
            key("console: delete the long line", "ctrl+u"),
            *command("help"),
            *command("list_aliases"),
            text("console: type before it closes", "echo kept"),
            wheel("console: scroll back before it closes", 100, 100, 9),
            text("console: close it by its key", "`", 20),
            key("open the console by its key", "backquote", 20),
            pause("the timer cuts the backlog", 2400),
            key("console: delete what was kept", "ctrl+u"),
            *command("screenshot viewport no_con shot", 20),
            key("open the console again", "backquote", 20),
            *command("save one", 20),
            *command("load one", 60),
        ),
        settings={
            "gui": {"console_backlog_timeout": 10, "console_backlog_length": 10},
            "misc": {"screenshot_format": "bmp"},
        },
        files={"scripts/autoexec.scr": "clear\n"},
        screenshots=("shot.bmp",),
    ),
    # Every window that asks a NewGRF for a sprite without a tile or a vehicle, and a station
    # of the file on flat land and on a slope, which the land information names with the file.
    "gui-newgrf-lookups": Script(
        "32bpp-optimized",
        (
            menu("railways"),
            click("railways menu: open the rail toolbar", 500, 33),
            click("rail toolbar: choose the signals", 511, 49),
            click("rail toolbar: choose the depot", 432, 49),
            click("rail toolbar: choose the tunnel", 585, 49),
            click("rail toolbar: choose the station", 488, 49),
            click("station picker: choose the file's class", 290, 116),
            click("main toolbar: end the pause", 10, 11),
            drag("main view: build a station on a slope", (388, 375), (324, 407)),
            drag("main view: build one on flat land", (100, 420), (140, 440)),
            key("close the rail toolbar", "delete"),
            wheel("main view: zoom in", 364, 380, 2),
            wheel("main view: zoom out", 364, 380, -2),
            menu("roads"),
            click("roads menu: open the road toolbar", 500, 33),
            click("road toolbar: choose the depot", 413, 49),
            click("road toolbar: choose the bus station", 466, 49),
            key("close the road toolbar", "delete"),
            key("open the train list", "shift+f1"),
            click("train list: open the second train", 480, 110),
            click("train window: open the details", 241, 352),
            key("close every window of the train", "shift+delete"),
            key("open the train list again", "shift+f1"),
            click("train list: open the available trains", 342, 248),
            click("available trains: open the cargo filter", 162, 69),
            key("close every window of trains", "shift+delete"),
            key("open the road vehicle list", "shift+f2"),
            click("road vehicle list: open the available ones", 342, 248),
            wheel("available vehicles: scroll to the bus", 120, 140, -20),
            key("close every window of road vehicles", "shift+delete"),
            key("open the ship list", "shift+f3"),
            click("ship list: open the available ships", 342, 260),
            key("close every window of ships", "shift+delete"),
            key("open the aircraft list", "shift+f4"),
            click("aircraft list: open the available aircraft", 342, 260),
            wheel("available aircraft: scroll to the helicopters", 120, 140, -20),
            key("close every window of aircraft", "shift+delete"),
            menu("airports"),
            click("airports menu: open the airport toolbar", 540, 33),
            click("airport toolbar: choose the airport", 585, 49),
            click("airport picker: open the classes", 519, 93),
            click("airport picker: choose the large ones", 480, 116),
            click("airport picker: choose the file's", 480, 265),
            click("airport picker: choose the next layout", 631, 331),
            key("close the airport toolbar", "shift+delete"),
            menu("help"),
            click("help menu: choose the land area information", 560, 28),
            click("land information: the station of the file", 120, 430),
        ),
        ("CmdBuildRailStation",),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
    ),
    # The arrangement of badges in the purchase list and in the station picker: every button of the
    # configuration, a filter by each kind of badge, two at once, and the text. The game writes the
    # arrangement to `favs.cfg`.
    "gui-badge-filters": Script(
        "32bpp-optimized",
        (
            key("open the train list", "shift+f1"),
            click("train list: open the available trains", 342, 248),
            click("available trains: open the configuration", 291, 70),
            click(
                "configuration: a line between two columns, which closes it", 349, 144
            ),
            click("available trains: open the configuration again", 291, 70),
            click("configuration: show the hidden class", 301, 132),
            click("configuration: move the first down past a hidden one", 403, 116),
            click("configuration: move it up again", 392, 132),
            click("configuration: move the second into the next column", 403, 132),
            click("configuration: move the last into the last column", 403, 158),
            click("configuration: move the first into the next column", 403, 116),
            click("configuration: move the first back", 392, 128),
            click("configuration: hide a class", 301, 116),
            click("configuration: add a filter", 301, 268),
            click("configuration: add another", 301, 236),
            click("configuration: add a third", 301, 252),
            click("available trains: close the configuration", 321, 70),
            click("available trains: open the filter by power", 170, 122),
            click("power: choose the electric ones", 170, 177),
            click("available trains: open the filter by maker", 170, 98),
            click("makers: choose the one with the wide sprite", 170, 138),
            click("available trains: open the filter by maker again", 170, 98),
            click("makers: choose any", 170, 110),
            click("available trains: open the configuration with a choice", 321, 70),
            click("configuration: take that filter away", 331, 268),
            click("available trains: close the configuration again", 321, 70),
            click("available trains: open the filter by notes", 170, 110),
            click("notes: choose one", 170, 160),
            click("available trains: open the configuration to reset it", 321, 70),
            click("configuration: reset, which keeps the choice", 340, 82),
            click("available trains: close the configuration once more", 321, 70),
            together(
                "available trains: filter by the name of a badge",
                *(click("", 150, 84), text("", "plain")),
            ),
            together(
                "open the station picker",
                key("", "shift+delete"),
                menu("railways"),
                *(click("", 500, 33), click("", 488, 49), click("", 350, 114)),
            ),
            click("station picker: open the configuration", 582, 84),
            click("configuration: hide the icons of the only class", 550, 132),
            click("configuration: add the filter by notes", 550, 167),
            click("configuration: add the filter by power", 550, 183),
            click("station picker: close the configuration", 582, 84),
            click("station picker: open the filter by power", 505, 110),
            click("power: choose diesel", 505, 141),
            together(
                "station picker: choose any power",
                *(click("", 505, 110), click("", 505, 122)),
            ),
            together(
                "station picker: filter by the name of a badge",
                *(click("", 505, 84), text("", "electric")),
            ),
        ),
        save=newgrf_drawing.SAVE,
        newgrf_badges=True,
        files=BADGE_CLASSES,
    ),
    # Every order of the engines on sale, groups of variants, badges in three columns, hidden
    # engines and the filter by an additional text; what replaces an engine in use; and a lorry
    # that is still sorted by its old name.
    "gui-engine-lists": Script(
        "32bpp-optimized",
        (
            available("trains", "shift+f1"),
            drag("available trains: make the window higher", (296, 297), (296, 460)),
            sort_engines("available trains", "cost", 1),
            sort_engines("available trains", "speed", 2),
            click("available trains: reverse the order by speed", 49, 58),
            sort_engines("available trains", "power, downwards", 3),
            sort_engines("available trains", "tractive effort, downwards", 4),
            click("available trains: sort upwards", 49, 58),
            sort_engines("available trains", "introduction", 5),
            sort_engines("available trains", "name", 6),
            sort_engines("available trains", "running cost", 7),
            click("available trains: reverse the order by running cost", 49, 58),
            sort_engines("available trains", "power for the cost, downwards", 8),
            click("available trains: sort upwards by it", 49, 58),
            sort_engines("available trains", "reliability", 9),
            sort_engines("available trains", "capacity", 10),
            sort_engines("available trains", "their number", 0),
            wheel("available trains: scroll to the wagons", 150, 140, -27),
            click("available trains: open the group of the coal truck", 20, 276),
            click("available trains: open the group inside it", 28, 308),
            click("available trains: choose the wagon in it", 150, 324),
            click("available trains: close the inner group", 28, 308),
            click("available trains: hide a wagon", 150, 260, ctrl=True),
            click("available trains: show what is hidden", 47, 70),
            together(
                "available trains: filter by an additional text",
                *(click("", 140, 84), text("", "quiet", 1)),
            ),
            together(
                "open the replacement of trains",
                *(key("", "shift+delete"), key("", "shift+f1")),
                *(click("", 535, 248), click("", 535, 262)),
            ),
            click("replacement: choose an engine in use", 131, 112),
            click("replacement: open the group of an engine", 270, 96),
            drag("replacement: sort by cost", (432, 70), (432, 92)),
            click("replacement: choose an engine to buy", 400, 112),
            click("replacement: start", 60, 337),
            together(
                "open the available oil lorries",
                available("", "shift+f2"),
                drag("", (185, 70), (185, 185)),
            ),
            sort_engines("available lorries", "name", 4),
            together(
                "available lorries: rename the second",
                *(click("", 131, 116), click("", 182, 287)),
                *(key("", "ctrl+backspace", 1),) * 3,
                *(text("", "Alpha", 1), key("", "return")),
            ),
            click("available lorries: reverse the order, by its old name", 49, 58),
            sort_engines("available lorries", "capacity", 7),
            together(
                "available ships: sort by capacity",
                *(available("", "shift+f3"), sort_engines("", "", 7)),
            ),
            available("aircraft", "shift+f4"),
            sort_engines("available aircraft", "capacity", 7),
            sort_engines("available aircraft", "range", 8),
        ),
        ("CmdSetVehicleVisibility", "CmdRenameEngine", "CmdSetAutoReplace"),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        files=BADGE_COLUMNS,
        changes=ENGINE_CHANGES,
    ),
    # The replacement of vehicles of a group, of all trains and of road vehicles without a group:
    # rules of the group and of the company, every widget and order, and a fleet that changes
    # while the window is open.
    "gui-autoreplace": Script(
        "32bpp-optimized",
        (
            key("open the trains by group", "shift+f1"),
            click("trains: choose a group inside another", 60, 79),
            choose("trains: open the replacement of the group", (529, 249), 262),
            click("group: choose the engine with a rule of the company", 130, 130),
            click("group: choose another engine", 130, 147),
            unseen(
                click(
                    "group: end the rule, which is not the group's", 130, 130, ctrl=True
                )
            ),
            click("group: choose the engine with the rule again", 130, 130),
            click("group: choose what else to replace it with", 400, 164),
            click("group: start, which makes a rule of the group", 80, 345),
            click("group: choose another engine once more", 130, 147),
            unseen(click("group: end the rule of the group", 130, 130, ctrl=True)),
            click("group: choose the engine whose rule is the company's", 130, 130),
            click("group: keep the length of trains", 388, 332),
            click("group: remove wagons, in its subgroups too", 388, 332, ctrl=True),
            move("group: rest on that button, for its tip", 388, 333, 40),
            key("close the windows", "shift+delete"),
            key("open the trains again", "shift+f1"),
            choose("trains: open the replacement of all of them", (529, 249), 262),
            click("all trains: do not keep their length", 388, 332),
            move("all trains: rest on that button, for its other tip", 388, 333, 40),
            wheel("all trains: scroll what is in use by the wheel", 130, 150, -1),
            click("all trains: scroll what is on offer by its arrow", 506, 217),
            drag("all trains: sort by cost", (432, 70), (432, 92)),
            click("all trains: turn the order round", 307, 70),
            drag("all trains: sort by speed", (432, 70), (432, 102)),
            click("all trains: choose an engine in use", 130, 164),
            click("all trains: choose the same to buy", 400, 113),
            click("all trains: start, with its own model when it is old", 80, 345),
            click("all trains: stop", 424, 345),
            click("all trains: choose another to buy", 400, 164),
            choose("all trains: start when it is old", (150, 345), 368),
            click("all trains: open the ways to start again", 150, 345),
            click("all trains: start now", 80, 358),
            drag("all trains: only electric ones", (107, 70), (107, 104)),
            drag("all trains: only monorail", (107, 70), (107, 114)),
            drag("all trains: the wagons", (232, 70), (232, 92)),
            drag("all trains: every rail type", (107, 70), (107, 82)),
            drag("all trains: the engines", (232, 70), (232, 82)),
            drag("all trains: make it larger", (508, 345), (560, 420)),
            click("all trains: shade it", 532, 44),
            click("all trains: unshade it", 532, 44),
            drag("all trains: make it smaller", (560, 414), (400, 300)),
            key("close the windows once more", "shift+delete"),
            key("open the road vehicles", "shift+f2"),
            click("road vehicles: those without a group", 60, 56),
            choose("road vehicles: replace those", (529, 249), 262),
            drag("lorries: a road type of which there are none", (107, 70), (107, 104)),
            drag("lorries: every road type", (107, 70), (107, 82)),
            key("close the windows of road vehicles", "shift+delete"),
            at_tile(click("main view: open a depot", 320, 240), 53, 36),
            click("depot: open the new vehicles", 76, 161),
            key("depot: open the trains", "shift+f1"),
            choose("trains: replace all beside the depot", (541, 263), 276),
            drag("replacement: move it down", (249, 44), (249, 180)),
            click("trains: close them", 18, 44),
            double_click("new vehicles: buy a model that is not in use", 484, 137),
            click("train: close it", 18, 44),
            drag("depot: sell it, the last of its model", (40, 45), (337, 56)),
            click("new vehicles: hide an engine", 484, 154, ctrl=True),
            click("new vehicles: hide one that is in use", 484, 120, ctrl=True),
            drag("replacement: the wagons", (231, 202), (231, 224)),
            drag(
                "replacement: the engines, also the hidden one", (231, 202), (231, 214)
            ),
            click("replacement: show what is hidden", 297, 218),
        ),
        (
            *("CmdSetAutoReplace", "CmdSetGroupFlag", "CmdChangeCompanySetting"),
            *("CmdBuildVehicle", "CmdSellVehicle", "CmdSetVehicleVisibility"),
        ),
        save=ROOT / "migration/saves/own-scripts-april.sav",
        files=CLEAR_CONSOLE,
        newgrf_trams=True,
        # The company's own rule, and steam engines of which it has none, so that the list of
        # what is in use can scroll.
        changed_by=replacing(
            ((26, 25), (1, 2), (3, 4), (5, 6), (7, 8), (8, 9)),
            played_by(0),
            # Its title is wider than the window, which is measured before it knows the group.
            {
                1: "The group of all the trains that go from the one end of the world to the other"
            },
        ),
    ),
    # The same window in a language that is read from right to left, with badges, groups of
    # variants, an engine whose details need more lines than there are, and the types of vehicles
    # that the other scenario does not show.
    "gui-autoreplace-right-to-left": Script(
        "32bpp-anim",
        (
            key("open the trains", "shift+f1"),
            click("trains: open the available trains", 300, 249),
            click("available trains: open the group of an engine", 633, 118),
            click("available trains: choose it, beside its circle", 618, 118),
            together(
                "available trains: close the group, and open the configuration",
                *(click("", 633, 118), click("", 358, 56)),
            ),
            choose("trains: replace them", (110, 249), 262),
            click("trains: choose another engine in use", 520, 98),
            click("trains: open the group of an engine", 384, 82),
            click("trains: choose the engine inside it", 270, 98),
            click("trains: choose one with fewer details", 270, 114),
            click("trains: start", 570, 363),
            click("trains: open the ways to start", 487, 363),
            click("trains: start when it is old", 560, 386),
            drag("trains: the wagons", (439, 56), (439, 78)),
            click("wagons: choose the one of a group, not in use", 520, 114),
            click("wagons: open the group", 384, 82),
            click("wagons: open the group inside it", 376, 98),
            click("wagons: choose one that is not on offer", 250, 98),
            click("wagons: close the group", 384, 82),
            together(
                "wagons: close the window, and raise the available trains",
                *(click("", 632, 30), click("", 380, 266)),
            ),
            key("close the windows of trains", "shift+delete"),
            key("open the road vehicles", "shift+f2"),
            choose("road vehicles: replace them", (110, 249), 262),
            click("road vehicles: open a group", 384, 98),
            drag("road vehicles: sort by name", (204, 56), (204, 108)),
            click("road vehicles: choose one to buy", 250, 98),
            click("road vehicles: start", 570, 301),
            key("close the windows of road vehicles", "shift+delete"),
            key("open the ships", "shift+f3"),
            choose("ships: replace them", (110, 261), 274),
            click("ships: turn the order round", 360, 56),
            click("ships: choose one to buy", 250, 86),
            click("ships: start", 570, 269),
            key("close the windows of ships", "shift+delete"),
            key("open the aircraft", "shift+f4"),
            choose("aircraft: replace them", (110, 261), 274),
            click("aircraft: choose another one in use", 520, 125),
            drag("aircraft: sort by range", (238, 56), (238, 148)),
            click("aircraft: choose one to buy", 250, 125),
            click("aircraft: start", 570, 309),
        ),
        ("CmdSetAutoReplace",),
        settings={
            "misc": {"language": "hebrew.lng"},
            "gui": {"show_newgrf_name": "true"},
        },
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        files=BADGE_COLUMNS,
        changes=ENGINE_CHANGES,
        # A wagon whose group is inside another, and in use nowhere.
        changed_by=replacing(((newgrf_drawing.WOOD_WAGON, newgrf_drawing.WOOD_WAGON),)),
    ),
    # The details of an engine of each type, as they are sold and refitted, with everything that
    # a NewGRF adds to them.
    "gui-engine-details": Script(
        "32bpp-anim",
        (
            at_tile(click("main view: open the rail depot", 320, 240), 88, 98),
            click("rail depot: open the new vehicles", 76, 155),
            click("new vehicles: choose the wagon with power", 140, 274),
            click("new vehicles: choose a wagon", 140, 290),
            drag("new vehicles: only for goods", (168, 196), (168, 278)),
            click("new vehicles: choose the coal truck", 140, 274),
            key("close the windows of trains", "shift+delete"),
            available("trains", "shift+f1"),
            drag("available trains: for any cargo", (185, 70), (185, 82)),
            click("available trains: choose the maglev", 150, 132),
            key("close the windows of maglevs", "shift+delete"),
            at_tile(click("main view: open the road depot", 320, 240), 54, 12),
            click("road depot: open the new vehicles", 72, 125),
            drag("new vehicles: only for goods", (494, 56), (494, 118)),
            click("new vehicles: choose a lorry for goods alone", 466, 86),
            key("close the windows of road vehicles", "shift+delete"),
            at_tile(click("main view: open the ship depot", 320, 240), 122, 15),
            click("ship depot: open the new ships", 72, 117),
            click("new ships: choose the one that is slower on canals", 170, 264),
            drag("new ships: only for mail", (176, 158), (176, 194)),
            click("new ships: choose the first", 170, 192),
            key("close the windows of ships", "shift+delete"),
            at_tile(click("main view: open the hangar", 320, 240), 46, 93),
            click("hangar: open the new aircraft", 76, 147),
            click("new aircraft: choose one with mail", 460, 129),
            wheel("new aircraft: scroll to the end", 460, 130, -20),
            click("new aircraft: choose the helicopter", 460, 163),
            drag("new aircraft: only for goods", (489, 56), (489, 118)),
            click("new aircraft: choose the one with badges", 460, 129),
        ),
        files=CLEAR_CONSOLE,
        settings={"gui": {"show_newgrf_name": "true"}},
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        changes=REALISTIC,
    ),
    # Buying trains: a filter that nothing passes, engines alone and what carries nothing, wagons
    # that join the train in the depot, one of them refitted and one of a group inside a group, a
    # price that is only asked, hiding, names, and the sizes of the window. The trains on sale
    # stand beside it and show the same groups.
    "gui-purchase": Script(
        "32bpp-optimized",
        (
            at_tile(click("main view: open the rail depot", 320, 240), 88, 98),
            click("rail depot: open the new vehicles", 76, 155),
            key("new vehicles: go to the filter by its key", "f"),
            text("new vehicles: a name that none has", "zz"),
            click("new vehicles: clear the filter", 278, 210),
            choose("new vehicles: engines only", PURCHASE_FILTER, 218),
            double_click("new vehicles: buy an engine", 140, 242),
            choose("new vehicles: those that carry nothing", PURCHASE_FILTER, 228),
            choose("new vehicles: for goods", PURCHASE_FILTER, 278),
            click("new vehicles: choose the coal truck", 140, 274),
            click("new vehicles: buy it with a refit", 68, 453),
            click("new vehicles: choose a head that is not for goods", 140, 226),
            choose("new vehicles: every cargo", PURCHASE_FILTER, 208),
            wheel("new vehicles: scroll to the wagons", 140, 266, -9),
            together(
                "open the available trains",
                *(key("", "shift+f1"), click("", 342, 388), click("", 8, 170)),
            ),
            wheel("available trains: scroll to the same group", 149, 110, -37),
            click("new vehicles: open the group of the coal truck", 8, 242),
            click("new vehicles: open the group inside it", 18, 274),
            double_click("new vehicles: buy the wagon inside both", 140, 306),
            click("new vehicles: close the outer group", 8, 242),
            click("new vehicles: open it again", 8, 242),
            with_held(
                "shift",
                double_click("new vehicles: only ask the price of another", 140, 258),
            ),
            click("message: close it", 8, 462),
            choose("new vehicles: for wood", PURCHASE_FILTER, 369),
            click("new vehicles: choose the head of the group", 140, 242),
            click("new vehicles: hide it", 170, 453),
            click("new vehicles: show what is hidden", 34, 196),
            click("new vehicles: choose the hidden one", 140, 242),
            click("new vehicles: show it again", 170, 453),
            click("new vehicles: choose the wagon in the group", 140, 274),
            click("new vehicles: choose an empty place", 140, 306),
            together(
                "new vehicles: choose the wagon again, and open its name",
                *(click("", 140, 274), click("", 238, 453)),
            ),
            click("name: cancel", 319, 255),
            together(
                "new vehicles: rename it",
                *(click("", 238, 453), text("", " II"), key("", "return")),
            ),
            together(
                "new vehicles: rename it to the default",
                *(click("", 238, 453), click("", 233, 255)),
            ),
            choose("new vehicles: every cargo again", PURCHASE_FILTER, 208),
            click("new vehicles: scroll by the arrow", 280, 308),
            drag("new vehicles: scroll by the bar", (280, 250), (280, 226)),
            drag("new vehicles: make it larger", (282, 453), (380, 465)),
            click("new vehicles: shade it", 351, 170),
            click("new vehicles: unshade it", 351, 170),
            drag("new vehicles: make it smaller", (380, 453), (100, 200)),
            click("new vehicles: open the menu of cargoes", 160, 196),
            click("new vehicles: close them with that menu open", 6, 170),
        ),
        (
            *("CmdBuildVehicle", "CmdMoveRailVehicle"),
            *("CmdSetVehicleVisibility", "CmdRenameEngine"),
        ),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        files={**CLEAR_CONSOLE, **BADGE_COLUMNS},
        changes={
            **ENGINE_CHANGES,
            "PATS": {
                0: {
                    "vehicle.train_acceleration_model": 1,
                    "construction.command_pause_level": 3,
                }
            },
        },
    ),
    # What the place of a depot changes in the list of what it sells: a rail depot and a tram depot
    # that are converted while the list is open, and a hangar for helicopters alone, each beside the
    # list of all vehicles of its type; and an order of road vehicles that ends with their
    # realistic acceleration.
    "gui-purchase-depots": Script(
        "32bpp-optimized",
        (
            at_tile(tool("railways menu: open the toolbar", "railways", 33), 77, 36),
            together(
                "main view: build a rail depot",
                *(click("", 431, 49), click("", 512, 368), key("", "escape")),
            ),
            click("main view: open the rail depot", 512, 368),
            click("rail depot: open the new vehicles", 352, 196),
            tool("railways menu: monorail", "railways", 73),
            together(
                "convert the depot, by its key", key("", "c"), click("", 512, 368)
            ),
            key("close the windows of trains", "shift+delete"),
            tool("trams menu: open the toolbar", "trams", 33),
            together(
                "main view: build a tram depot", key("", "5"), click("", 576, 368)
            ),
            key("close the tram toolbar", "delete"),
            click("main view: open the tram depot", 576, 368),
            click("tram depot: open the new vehicles", 71, 113),
            tool("trams menu: the second type", "trams", 53),
            together(
                "convert the tram depot, by its key",
                *(key("", "c"), click("", 576, 368)),
            ),
            click("tram toolbar: close it", 359, 30),
            key("open the road vehicles", "shift+f2"),
            click("road vehicles: open the available vehicles", 355, 263),
            drag("available vehicles: move them down", (100, 44), (100, 200)),
            click("road vehicles: close them", 18, 44),
            drag("available vehicles: sort by capacity", (169, 214), (169, 326)),
            drag("new trams: sort by power for the cost", (497, 44), (497, 136)),
            by_console(
                "the original acceleration, which has neither order",
                "setting roadveh_acceleration_model 0",
            ),
            click("available vehicles: close them", 18, 200),
            together(
                "open the available vehicles again, in the first order",
                *(key("", "shift+f2"), click("", 355, 263)),
            ),
            key("close the windows of road vehicles", "shift+delete"),
            tool("airports menu: open the toolbar", "airports", 33),
            click("airport toolbar: choose the airport", 590, 49),
            choose("airport picker: choose the heliports", (510, 91), 137),
            click("airport picker: choose the one with a hangar", 510, 265),
            click("main view: build it", 160, 60),
            key("close the airport toolbar", "delete"),
            click("main view: open the hangar", 128, 76),
            click("hangar: open the new aircraft", 76, 147),
            together(
                "open the available aircraft",
                *(key("", "shift+f4"), click("", 355, 275)),
            ),
        ),
        (
            *("CmdBuildTrainDepot", "CmdConvertRail", "CmdBuildRoadDepot"),
            *("CmdConvertRoad", "CmdBuildAirport"),
        ),
        save=ROOT / "migration/saves/own-scripts-april.sav",
        files=CLEAR_CONSOLE,
        newgrf_trams=True,
        changed_by=played_by(0),
    ),
    # A manufacturer's offers, one above the other. A click with Shift closes none of them, nor
    # does the key that closes other windows.
    "gui-engine-preview": Script(
        "32bpp-optimized",
        (
            click("main toolbar: end the pause", 10, 11, 90),
            click("main toolbar: pause", 10, 11),
            with_held("shift", click("plane: No with Shift, which keeps it", 286, 325)),
            unseen(key("a key that closes other windows", "delete")),
            drag("plane: move the window away", (300, 145), (180, 40)),
            click("ferry: No", 286, 315),
            click("bus: Yes", 354, 315),
            with_held(
                "shift", click("maglev: Yes with Shift, which only asks", 354, 320)
            ),
            click("maglev: Yes", 354, 320),
            click("train: Yes, which its variant joins", 354, 320),
            key("close the windows", "shift+delete"),
            click(
                "main toolbar: go on until June, when the engines are sold", 10, 11, 260
            ),
            click("main toolbar: pause at the news about an engine", 10, 11),
        ),
        ("CmdWantEnginePreview",),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        changes={
            "DATE": {0: {"date": END_OF_MAY, "date_fract": 44}},
            "PATS": {0: {"vehicle.train_acceleration_model": 1}},
            "ENGN": {
                engine: {
                    "flags": 2,  # EngineFlag::ExclusivePreview.
                    "company_avail": 0,
                    "preview_asked": 0,
                    "preview_company": 0xFF,
                }
                for engine in PREVIEWED
            },
        },
    ),
    "gui-vehicle-details": Script(
        "32bpp-optimized",
        (
            key("open the train list", "shift+f1"),
            click("train list: open the first train", 480, 80),
            click("train window: open the orders", 241, 334),
            drag("orders: move them away", (206, 278), (500, 420)),
            click("train window: open the details, which closes them", 241, 352),
            wheel("details: scroll by the wheel", 223, 370, -2),
            click("details: scroll by the arrow", 440, 406),
            click("details: show the information", 168, 431),
            click("details: show the capacities", 274, 431),
            click("details: show the totals", 380, 431),
            drag("details: make them larger", (441, 431), (600, 460)),
            click("details: show the cargo again", 64, 455),
            drag("details: make them smaller", (600, 460), (380, 380)),
            click("details: a longer interval", 25, 390),
            click("details: a shorter one, by half the step", 17, 390, ctrl=True),
            move("details: rest over the shorter interval", 17, 389, 40),
            choose("interval menu: percent", (68, 390), 426),
            unseen(click("details: a longer interval than there is", 25, 390)),
            click("details: a shorter interval in percent", 17, 390),
            click("details: a longer one, by half the step", 25, 390, ctrl=True),
            move("details: rest over the longer interval", 25, 389, 40),
            choose("interval menu: days", (68, 390), 414),
            choose("interval menu: the default", (68, 390), 402),
            details("the train with subtypes", "shift+f1", 115),
            click("details: show the capacity with its subtype", 274, 431),
            details("the loaded train", "shift+f1", 150),
            click("details: show the totals with the transfers", 380, 431),
            details("the lorry", "shift+f2", 115),
            details("the crashed bus", "shift+f2", 188, scroll=2),
            details("the ship", "shift+f3", 80),
            details("the plane", "shift+f4", 85),
            details("the helicopter", "shift+f4", 181),
        ),
        ("CmdChangeServiceInt",),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        changes=VEHICLE_CHANGES,
    ),
    # A train longer than the window that refits it: a head and its rear, which are selected
    # together, and wagons whose cargoes come one after another. One of them has the same subtype
    # 256 times, which counts once.
    "gui-refit": Script(
        "32bpp-optimized",
        (
            at_tile(click("main view: open the rail depot", 320, 240), 88, 98),
            click("rail depot: open the new vehicles", 76, 155),
            double_click("new vehicles: buy an engine with two heads", 140, 242),
            wheel("new vehicles: scroll to the wagons", 140, 266, -9),
            together(
                "new vehicles: buy eight wagons",
                *(
                    double_click("", 140, y)
                    for y in (242, 226, 290, 290, 306, 242, 258, 274)
                ),
            ),
            click("train window: open the refit", 602, 84),
            click("train refit: select a wagon", 415, 57),
            click("train refit: choose its goods", 489, 125),
            click("train refit: choose an empty row", 489, 181),
            click("train refit: choose the mail", 489, 97),
            drag("train refit: select four from the left", (445, 57), (533, 57)),
            drag("train refit: select four from the right", (564, 57), (475, 57)),
            click("train refit: select from one to the end", 533, 57, ctrl=True),
            drag("train refit: scroll the train by its bar", (440, 71), (600, 71)),
            click("train refit: select the rear head, and with it the other", 600, 57),
            drag("train refit: scroll it back", (560, 71), (400, 71)),
            click("train refit: select a wagon for ore", 475, 57),
            click("train refit: choose the coal", 489, 125),
            click("train refit: choose its subtype", 489, 139),
            wheel("train refit: scroll the cargoes", 489, 140, -3),
            click("train refit: choose the last cargo", 489, 195),
            click("train refit: refit the wagon, which leaves the window", 489, 231),
            wheel("train refit: scroll back", 489, 140, 9),
            double_click("train refit: refit the whole train to coal", 489, 125),
            click("train window: open the refit again", 602, 84),
            together(
                "train refit: move it away, and make it longer than the train",
                *(drag("", (496, 43), (381, 253)), drag("", (495, 441), (620, 455))),
            ),
            click("train refit: select a wagon in the middle", 420, 267),
            click(
                "train refit: click beside the train, which selects it all", 268, 267
            ),
            drag("train refit: make it smaller", (620, 455), (300, 300)),
            click("train refit: select a wagon again", 300, 267),
            double_click("new vehicles: buy a wagon, which selects all", 140, 242),
            click("train window: open the refit once more, in place of it", 602, 84),
            click("train window: close it, and the refit with it", 368, 30),
        ),
        ("CmdRefitVehicle",),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        files=CLEAR_CONSOLE,
        changes=PAUSED,
    ),
    # The refits of the other types, and those by an order. The last part of the bus lacks one of the
    # subtypes of its goods, and has no room with one of those of its mail.
    "gui-refit-orders": Script(
        "32bpp-optimized",
        (
            at_tile(click("main view: open a road depot", 320, 240), 72, 110),
            click("road depot: open the new vehicles", 70, 124),
            wheel("new vehicles: scroll to the bus of three parts", 450, 150, -30),
            double_click("new vehicles: buy the bus", 450, 166),
            click("bus window: inspect the bus", 203, 140),
            click("bus inspector: close it", 19, 44),
            click("bus window: open the refit", 241, 175),
            click("bus refit: choose the goods, which lack a subtype", 120, 235),
            click("bus refit: choose their only subtype", 120, 249),
            click("bus refit: choose the mail", 120, 221),
            click("bus refit: choose its first subtype", 120, 235),
            click("bus refit: choose the second, with less room", 120, 249),
            click("bus refit: refit it", 120, 341),
            key("close the windows of road vehicles", "shift+delete"),
            at_tile(click("main view: open a ship depot", 320, 240), 40, 94),
            together(
                "ship depot: buy a cargo ship",
                *(click("", 70, 118), double_click("", 200, 262)),
            ),
            click("ship window: open the refit", 595, 65),
            double_click("ship refit: refit it to coal by the list", 480, 107),
            key("close the windows of ships", "shift+delete"),
            at_tile(click("main view: open a hangar", 320, 240), 52, 91),
            click("hangar: open the new aircraft", 70, 145),
            double_click("new aircraft: buy one with mail", 480, 93),
            click("plane window: open the refit", 241, 197),
            click("plane refit: choose the passengers, beside which is mail", 120, 225),
            click("plane refit: choose the valuables", 120, 267),
            key("close the windows of aircraft", "shift+delete"),
            key("open the trains", "shift+f1"),
            click("trains: open the train that can refit", 480, 115),
            click("train window: open the orders", 241, 335),
            click("orders: select the station where it loads", 150, 302),
            choose("orders: refit there to one cargo", (417, 354), 390),
            unseen(click("train refit: click a wagon, as none is selected", 134, 291)),
            click("train refit: choose the mail, which shows no price", 120, 345),
            double_click("train refit: refit to coal by the list", 120, 359),
            choose("orders: go to the nearest depot", (467, 367), 391),
            click("orders: select the depot", 150, 302),
            click("orders: refit there", 185, 354),
            click("train refit: choose the goods", 120, 373),
            click("train refit: refit to them", 127, 463),
        ),
        ("CmdRefitVehicle", "CmdOrderRefit"),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        settings={"gui": {"newgrf_developer_tools": "true"}},
        files=CLEAR_CONSOLE,
        changes=PAUSED,
    ),
    # What each button of a vehicle on its way does, with Ctrl too.
    "gui-vehicle-view": Script(
        "32bpp-optimized",
        (
            key("open the trains", "shift+f1"),
            click("trains: open the first", 480, 80),
            click("train window: send it to a depot", 241, 281),
            click("train window: send it for servicing", 241, 281, ctrl=True),
            click("train window: ignore the next signal", 241, 299),
            click("train window: turn it round", 241, 317),
            click("trains: close them", 6, 30),
            click("train window: scroll to the train", 203, 264),
            double_click("train window: follow the train", 203, 264),
            unseen(key("train window: sound the horn", "h")),
            click("train window: scroll there, and follow no longer", 203, 264),
            unseen(key("train window: no horn now", "h")),
            click("train window: open the timetable", 241, 335, ctrl=True),
            drag("timetable: move it away", (206, 278), (400, 430)),
            click("train window: open the orders, in place of it", 241, 335),
            drag("orders: move them away", (206, 278), (400, 430)),
            click("train window: open the details, in place of them", 241, 353),
            drag("details: move them away", (206, 278), (400, 430)),
            click("train window: open the timetable again", 241, 335, ctrl=True),
            click("train window: close it, and the timetable with it", 6, 264),
            key("open the trains again", "shift+f1"),
            click("trains: open the first again", 480, 80),
            click("train window: open its group", 241, 353, ctrl=True),
            click("trains: close them again", 6, 30),
            click("train window: open the name", 19, 264),
            click("name: cancel", 319, 255),
            together(
                "train window: rename it",
                *(click("", 19, 264), text("", "Flyer"), key("", "return")),
            ),
            together(
                "train window: rename it to the default",
                *(click("", 19, 264), click("", 233, 255)),
            ),
            click("train window: stop the train", 111, 383),
            click("train window: start it", 111, 383),
            click("train window: another view of the train", 203, 264, ctrl=True),
            click("train window: scroll to where it goes", 229, 383),
            click("train window: another view of that", 229, 383, ctrl=True),
        ),
        (
            *("CmdStartStopVehicle", "CmdRenameVehicle", "CmdSendVehicleToDepot"),
            *("CmdReverseTrainDirection", "CmdForceTrainProceed"),
        ),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        files=CLEAR_CONSOLE,
        changes=PAUSED,
    ),
    # The same for the types that are no trains, in two scripts.
    "gui-vehicle-view-types": Script(
        "32bpp-optimized",
        (
            *view_buttons("lorry", "shift+f2", 256),
            *view_buttons("ship", "shift+f3", 268),
        ),
        (
            *("CmdStartStopVehicle", "CmdRenameVehicle", "CmdSendVehicleToDepot"),
            "CmdTurnRoadVeh",
        ),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        files=CLEAR_CONSOLE,
        changes=PAUSED,
    ),
    "gui-vehicle-view-aircraft": Script(
        "32bpp-optimized",
        view_buttons("plane", "shift+f4", 268),
        ("CmdStartStopVehicle", "CmdRenameVehicle", "CmdSendVehicleToDepot"),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        files=CLEAR_CONSOLE,
        changes=PAUSED,
    ),
    # A vehicle in a depot has other buttons. The windows that its own has opened close with it, but
    # for one that is to stay, and the main view no longer follows a vehicle that is sold.
    "gui-vehicle-view-depots": Script(
        "32bpp-optimized",
        (
            at_tile(click("main view: open the rail depot", 320, 240), 88, 98),
            click("rail depot: open the new vehicles", 76, 155),
            double_click("new vehicles: buy an engine, whose window opens", 140, 242),
            together(
                "new vehicles: buy a wagon that can be refitted, and close them",
                *(wheel("", 140, 266, -9), double_click("", 140, 242)),
                click("", 6, 170),
            ),
            wheel("train window: zoom out over its view", 470, 90, -1),
            by_console("the wheel does nothing", "setting scrollwheel_scrolling 2"),
            unseen(wheel("train window: no zoom", 470, 90, -1)),
            drag("train window: make it larger", (605, 149), (630, 200)),
            click(
                "train window: start the train, and with it change the buttons",
                473,
                200,
            ),
            click("train window: stop it again", 473, 200),
            click("train window: clone the train, whose window opens", 628, 47),
            click("train window: clone it with shared orders", 628, 47, ctrl=True),
            click("second train: open the orders", 241, 241),
            together(
                "orders: make them stay, and move them away",
                *(click("", 481, 184), drag("", (206, 184), (400, 330))),
            ),
            click("second train: open the details", 241, 259),
            drag("details: move them away", (206, 184), (420, 250)),
            click("second train: open the refit", 241, 223),
            click("second train: close it, and all but the orders", 6, 170),
            key("close the windows, and the orders with them", "shift+delete"),
            *bought_and_cloned("lorry", (72, 110), (70, 124), (450, 150), (241, 157)),
            *bought_and_cloned("ship", (40, 94), (70, 118), (140, 262), (595, 47)),
            *bought_and_cloned("plane", (52, 91), (70, 145), (480, 93), (241, 179)),
            key("close the windows of the clones", "delete"),
            at_tile(click("main view: open the rail depot again", 320, 240), 88, 98),
            click("rail depot: open the second train", 40, 58),
            double_click("train window: follow the train", 565, 30),
            drag(
                "rail depot: sell the train that the view follows", (40, 58), (337, 66)
            ),
            click("main toolbar: end the pause", 10, 11, 60),
        ),
        ("CmdStartStopVehicle", "CmdCloneVehicle", "CmdSellVehicle"),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        files=CLEAR_CONSOLE,
        changes=PAUSED,
    ),
    # Each text about what a vehicle does, and what it says under the mouse. An electric engine has
    # no power once its depot has lost the wires.
    "gui-vehicle-status": Script(
        "32bpp-optimized",
        (
            vehicle_window("a stuck train", "shift+f1", 0),
            unseen(over_state("the stuck train", 383)),
            vehicle_window("a stuck train that loads", "shift+f1", 1),
            unseen(over_state("the stuck train that loads", 383)),
            vehicle_window("a train that brakes", "shift+f1", 2),
            over_state("the train that brakes", 383),
            vehicle_window("a crashed bus", "shift+f2", 0, 5),
            unseen(over_state("the crashed bus")),
            vehicle_window("a lorry that broke down", "shift+f2", 1),
            vehicle_window("a stopped bus", "shift+f2", 2),
            over_state("the stopped bus"),
            move("leave the text of the stopped bus", 400, 420),
            vehicle_window("a lost lorry", "shift+f2", 3),
            vehicle_window("a lorry that leaves", "shift+f2", 4),
            vehicle_window("a lost bus on the way to halt", "shift+f2", 0),
            vehicle_window("a lost bus on the way to service", "shift+f2", 1, 5),
            vehicle_window("a lost lorry on the way to unbunch", "shift+f2", 2, 5),
            vehicle_window("a lorry on the way to unbunch", "shift+f2", 3, 5),
            vehicle_window("a bus without orders", "shift+f2", 4, 5),
            vehicle_window("a bus with orders, but none now", "shift+f2", 0, 10),
            vehicle_window("a bus on the way to no depot", "shift+f2", 1, 10),
            vehicle_window("a lost ship on the way to a buoy", "shift+f3", 3, 1),
            vehicle_window("a plane whose goal is too far", "shift+f4", 0),
            vehicle_window("a plane that leaves", "shift+f4", 1),
            vehicle_window("a plane that leaves without orders", "shift+f4", 2),
            at_tile(
                together(
                    "rail depot: buy an electric engine",
                    *(key("", "shift+delete"), click("", 320, 240), click("", 76, 155)),
                    *(double_click("", 140, 242), click("", 6, 170)),
                ),
                *(88, 98),
            ),
            tool("railways menu: open the toolbar", "railways", 33),
            together(
                "convert the depot, by its key, to rails without wires",
                *(key("", "c"), click("", 320, 240)),
            ),
        ),
        ("CmdBuildVehicle", "CmdConvertRail"),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        files=CLEAR_CONSOLE,
        changes=VEHICLE_STATES,
    ),
    # Both windows in a language that is read from right to left, also at the double interface size,
    # where a drag over the parts of a bus selects all of them. The save of the second has a
    # competitor, whose vehicles have fewer buttons, but nothing that can be refitted.
    "gui-refit-right-to-left": Script(
        "32bpp-optimized",
        (
            at_tile(click("main view: open the rail depot", 320, 240), 88, 98),
            click("rail depot: open the new vehicles", 564, 155),
            together(
                "new vehicles: buy an engine with two heads",
                *(double_click("", 500, 242), wheel("", 500, 266, -9)),
            ),
            together(
                "new vehicles: buy eight wagons",
                *(
                    double_click("", 500, y)
                    for y in (242, 226, 290, 290, 306, 242, 258, 274)
                ),
            ),
            click("train window: open the refit", 38, 84),
            click("train refit: select a wagon", 225, 57),
            click("train refit: choose the mail", 151, 97),
            drag("train refit: select four from the right", (195, 57), (107, 57)),
            drag("train refit: select four from the left", (76, 57), (165, 57)),
            click("train refit: select from one to the end", 107, 57, ctrl=True),
            drag("train refit: scroll the train by its bar", (200, 71), (40, 71)),
            click("train refit: select a wagon near the end", 127, 57),
            click("train refit: choose its goods", 151, 111),
            click("train refit: refit the wagon", 151, 231),
            key("close the windows", "delete"),
            at_tile(click("main view: open a road depot", 320, 240), 72, 110),
            together(
                "road depot: buy the bus of three parts",
                *(click("", 569, 124), wheel("", 190, 150, -30)),
                double_click("", 190, 166),
            ),
            key("close the windows of road vehicles", "delete"),
            together(
                "game options: double the interface size",
                *(click("", 588, 11), click("", 560, 28), click("", 400, 81)),
                *(click("", 381, 127, 30), key("", "delete")),
            ),
            key("open the trains", "shift+f1"),
            click("trains: open the new one", 160, 202),
            click("train window: open the refit", 154, 166),
            drag("train refit: select four wagons", (500, 114), (330, 114)),
            click("train refit: choose the passengers", 386, 194),
            click("train refit: choose their subtype", 386, 222),
            key("close the windows of trains", "delete"),
            key("open the road vehicles", "shift+f2"),
            wheel("road vehicles: scroll to the bus", 160, 160, -8),
            click("road vehicles: open the bus", 160, 202),
            click("bus window: open the refit", 154, 130),
            drag(
                "bus refit: drag from part to part, which selects all",
                (431, 114),
                (372, 114),
            ),
            click("bus refit: choose the mail", 386, 222),
            click("bus refit: choose the subtype with less room", 386, 278),
            click("bus refit: refit the whole bus", 386, 454),
        ),
        ("CmdRefitVehicle",),
        settings={"misc": {"language": "hebrew.lng"}},
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        files=CLEAR_CONSOLE,
        changes=PAUSED,
    ),
    "gui-vehicle-view-right-to-left": Script(
        "32bpp-optimized",
        (
            key("open the trains", "shift+f1"),
            click("trains: open the first", 160, 80),
            click("train window: stop the train", 130, 383),
            move("leave the text, which lies beside the flag", 320, 420),
            click("train window: scroll to the train", 48, 264),
            drag("train window: make it higher", (8, 384), (8, 440)),
            click("main toolbar: open the road vehicles menu", 293, 11),
            click("road vehicles menu: open those of a competitor", 250, 38),
            click("lorries: open the first", 560, 80),
            unseen(click("lorry window: no depot", 388, 281)),
            unseen(click("lorry window: no turn", 388, 299)),
            unseen(click("lorry window: no other name", 620, 264)),
            click("lorry window: open its orders", 388, 317),
            click("lorry window: close it, and them", 633, 264),
            key("close the windows", "delete"),
            together(
                "game options: double the interface size",
                *(click("", 588, 11), click("", 560, 28), click("", 400, 81)),
                *(click("", 381, 127, 30), key("", "delete")),
            ),
            key("open the trains again", "shift+f1"),
            click("trains: open the first again", 160, 130),
        ),
        ("CmdStartStopVehicle",),
        settings={"misc": {"language": "hebrew.lng"}},
        save=ROOT / "migration/saves/community-arctic-1970.sav",
        files=CLEAR_CONSOLE,
        changed_by=played_by(0),
    ),
    # The pictures of depots in the pickers of ships, two rail types and roads, with each
    # direction chosen. No tram type is available in the save's year.
    # The list of vehicles that is no group window: every order up and down, the filter by cargo,
    # and shared orders as one line, among 500 lorries and the fleets of competitors. The groups
    # of the cargoes that are chosen here differ in every key: those that tie stand in the order
    # of their addresses, which no two games share.
    "gui-vehicle-lists": Script(
        "32bpp-optimized",
        (
            key("open the road vehicles", "shift+f2"),
            drag("road vehicles: make the list larger", (331, 249), (420, 455)),
            *(
                sort_vehicles(order, place)
                for place, order in enumerate(VEHICLE_ORDERS)
                if place > 0
            ),
            wheel("road vehicles: scroll by the wheel", 162, 152, -20),
            drag("road vehicles: scroll by the bar", (413, 90), (413, 300)),
            sort_vehicles("number", 0),
            choose("road vehicles: only freight", CARGO_FILTER, 78),
            choose("road vehicles: only those without cargo", CARGO_FILTER, 88),
            choose("road vehicles: only wheat", CARGO_FILTER, 178),
            choose("road vehicles: group by shared orders", GROUPING, 66),
            *(sort_vehicles(order, place) for place, order in enumerate(GROUP_ORDERS)),
            choose("road vehicles: every cargo", CARGO_FILTER, 68),
            drag("road vehicles: make the list smaller", (421, 428), (200, 120)),
            key("close the list", "delete"),
            key("open the road vehicles again, as they were", "shift+f2"),
            choose("road vehicles: no longer group them", GROUPING, 56),
            sort_vehicles("value", 9),
            click("road vehicles: open the menu of orders", 155, 56),
            key("close the list with its menu open", "delete"),
            menu("road vehicles"),
            with_ctrl(
                hold(
                    "road vehicles menu: open the groups, in the same order", 400, 38, 8
                )
            ),
            key("close the groups", "delete"),
            menu("trains"),
            click("trains menu: open the list of a competitor", 380, 48),
            sort_vehicles("length", 10),
            choose("trains: only those with coal", CARGO_FILTER, 98),
            choose("trains: group by shared orders", GROUPING, 66),
            sort_vehicles("total profit last year", 2),
            menu("ships"),
            click("ships menu: open the list of a competitor", 420, 58),
            click("ships: open the menu of orders, which has no length", 457, 56),
            key("close the lists", "delete"),
        ),
        settings={"gui": {"advanced_vehicle_list": 0}},
        save=ROOT / "migration/saves/community-arctic-1970.sav",
        changes=VEHICLE_EXTREMES,
        changed_by=played_by(1, {350: "Zebra 10", 211: "Zebra 9"}),
    ),
    "gui-vehicle-list-actions": Script(
        "32bpp-optimized",
        (
            key("open the aircraft, which fly to four airports and more", "shift+f4"),
            key("close them", "delete"),
            key("open the trains", "shift+f1"),
            click("trains: open the first", 200, 80),
            click("trains: open the group of the second", 200, 110, ctrl=True),
            key("close the windows", "delete"),
            key("open the trains again", "shift+f1"),
            click("trains: stop them all", 307, 249),
            click("trains: start them all", 318, 249),
            choose("trains: send them for servicing", MANAGE, 300),
            choose("trains: send them to depots", MANAGE, 310),
            choose("trains: make a group of them", MANAGE, 280),
            key("close the windows", "delete"),
            key("open the trains once more", "shift+f1"),
            click("trains: open the available trains", 53, 249),
            choose("trains: open the replacement of vehicles", MANAGE, 262),
            key("close the windows", "delete"),
            key("open the road vehicles", "shift+f2"),
            group_by_orders("road vehicles"),
            click("road vehicles: open the only one of a group", 200, 80),
            click("road vehicles: open its orders", 200, 80, ctrl=True),
            click("orders: wait for a vehicle whose orders to share", 540, 133),
            click("road vehicles: share those of a group of one", 100, 110, ctrl=True),
            key("close the windows", "delete"),
            at_tile(click("main view: open a station", 320, 240), 46, 29),
            click("station: open the list of its trains", 177, 143),
            key("close the windows", "delete"),
            at_tile(click("main view: open a waypoint", 320, 240), 61, 29),
            click("waypoint: open the list of its trains", 239, 139),
            key("close the windows", "delete"),
            at_tile(click("main view: open a depot", 320, 240), 53, 36),
            click("depot: open the list of trains that visit it", 315, 161),
            click("trains of the depot: close them", 6, 176),
            click("depot: take the tool that clones", 230, 161),
            key("open the trains for it", "shift+f1"),
            group_by_orders("trains", 146),
            click("trains: clone a pair of two engines, which cannot be", 200, 253),
            click("close the error", 188, 215),
            choose("trains: no longer group them", (155, 190), 202),
            click("trains: clone the fifth", 200, 343),
            click("depot: take the tool again", 230, 161),
            click("depot: clone the new train, with shared orders", 60, 45, ctrl=True),
            click("depot: clone it once more", 60, 45, ctrl=True),
            key("depot: lay the tool down", "escape"),
            choose("trains: group them again", (155, 190), 212),
            click("trains: open the list of the new three", 200, 343),
            drag("depot: sell the first of them", (35, 45), (337, 92)),
            click("trains: open the list of the two that are left", 200, 343),
            click("shared orders: open them by the button of the title", 569, 176),
        ),
        (
            *("CmdMassStartStopVehicle", "CmdSendVehicleToDepot", "CmdAddVehicleGroup"),
            *("CmdCloneOrder", "CmdCloneVehicle", "CmdSellVehicle"),
        ),
        settings={"gui": {"advanced_vehicle_list": 0}},
        save=ROOT / "migration/saves/own-scripts-april.sav",
        files=CLEAR_CONSOLE,
        changed_by=played_by(0),
    ),
    # What a line of a list says of a vehicle, in a language that is read from right to left and
    # with periods in place of years: orders beside the picture, cargoes, names, groups, a depot,
    # age and a lost vehicle.
    "gui-vehicle-lists-right-to-left": Script(
        "32bpp-optimized",
        (
            key("open the ships", "shift+f3"),
            SHOW_CARGO,
            HIDE_CARGO,
            click("ships: turn the order round", 603, 56),
            drag("ships: make the list larger", (297, 229), (120, 420)),
            group_by_orders("ships", 0, (479, 342)),
            click("ships: open the orders of one", 500, 80, ctrl=True),
            click("orders: wait for a ship whose orders to share", 237, 119),
            click("ships: share those of the fourth", 500, 200, ctrl=True),
            key("close the windows", "delete"),
            key("open the ships, with a line of two", "shift+f3"),
            click("ships: open the list of the two", 500, 195),
            key("close the lists", "delete"),
            key("open the aircraft", "shift+f4"),
            click("aircraft: open the menu of actions", 387, 229),
            group_by_orders("aircraft", 0, (479, 342)),
            key("close the aircraft", "delete"),
            at_tile(click("main view: open a hangar", 320, 240), 46, 93),
            click("hangar: open the list of aircraft that visit it", 354, 147),
            key("close the windows once more", "delete"),
            key("open the road vehicles, one of them in a group", "shift+f2"),
            key("open the trains", "shift+f1"),
        ),
        settings={
            "misc": {"language": "hebrew.lng"},
            "gui": {"advanced_vehicle_list": 0, "show_cargo_in_vehicle_lists": "true"},
        },
        save=newgrf_drawing.SAVE,
        commands=("CmdCloneOrder",),
        files=CLEAR_CONSOLE,
        changes={
            "PATS": {0: {"economy.timekeeping_units": 1}},
            # The third ship is lost.
            "VEHS": {42: vehicle_fields("ship", vehicle_flags=0x189)},
        },
        changed_by=played_by(0, {57: "Alpha", 2: "Beta"}),
    ),
    # The groups in the window of groups: their tree, in the order of their names, and what the
    # buttons below it do. The window that names a group closes with the group.
    "gui-groups": Script(
        "32bpp-optimized",
        (
            key("open the groups of trains", "shift+f1"),
            new_group("Line 10"),
            new_group("Line 2"),
            new_group("Twins"),
            new_group("Twins"),
            click("trains: select a group", 140, 68),
            new_group("Alpha"),
            click("trains: select the group within it", 140, 80),
            new_group("Deep"),
            drag("trains: move a group into another", (140, 128), (140, 140)),
            drag("trains: move it out, to the empty space", (140, 140), (140, 176)),
            drag("trains: move a group with its own to all", (140, 80), (140, 44)),
            drag("trains: move it into its own child", (140, 68), (140, 80)),
            click("trains: close the error", 188, 216),
            click("trains: protect it and its own", 279, 245, ctrl=True),
            click("trains: protect it alone no longer", 279, 245),
            click("trains: select the group with the other trains", 140, 104),
            click("trains: fold the group around it", 7, 92),
            click("trains: open the colours, which list folded groups too", 73, 245),
            click("colours: close them", 6, 264),
            double_click("trains: unfold it by a double click", 140, 92),
            click("trains: ask whether to delete it", 33, 245),
            click("question: answer no", 266, 160),
            click("trains: select the first of the twins", 140, 140),
            click("trains: rename that", 55, 245),
            click("trains: ask whether to delete it meanwhile", 33, 245),
            click("question: answer yes, which also closes the name", 361, 160),
            click("trains: select a named group", 140, 116),
            click("trains: rename it", 55, 245),
            key("name of the group: cancel", "escape"),
            click("trains: rename it again", 55, 245),
            click("name of the group: go back to its number", 233, 255),
            click("trains: select a group with trains", 140, 92),
            choose("trains: open the replacement of its vehicles", (529, 249), 262),
            click("replacement: choose the engine to buy", 381, 96),
            click("replacement: start it", 60, 345),
            click("replacement: close it, for the sign beside the group", 19, 44),
            click("trains: ask whether to delete the group", 33, 245),
            click("question: answer yes, for the group within it too", 361, 160),
        ),
        (
            *("CmdCreateGroup", "CmdAlterGroup", "CmdDeleteGroup", "CmdSetGroupFlag"),
            "CmdSetAutoReplace",
        ),
        save=ROOT / "migration/saves/own-scripts-april.sav",
        changed_by=played_by(0),
    ),
    # The vehicles in the window of groups: trains dragged to groups and to other lines, lines of
    # trains that share orders, which only a click opens, and the menu of actions for all trains,
    # those without a group and one group. The tool that clones takes a single train only.
    "gui-group-vehicles": Script(
        "32bpp-optimized",
        (
            key("open the groups of trains", "shift+f1"),
            drag("trains: move the first out of its group", (440, 80), (140, 56)),
            drag("trains: move the third to a group", (440, 152), (140, 80)),
            drag("trains: move the second to its own group", (440, 116), (140, 80)),
            with_ctrl(
                drag("trains: move two that share orders", (440, 224), (140, 56))
            ),
            click("trains: select all", 140, 44),
            drag("trains: move the first to a new group", (440, 80), (140, 150)),
            text("name of the new group", "Fresh"),
            key("name of the new group: accept it", "return"),
            drag("trains: drop the second on another line", (440, 116), (440, 188)),
            click("trains: fold the first group", 7, 68),
            click("trains: select the group in it by a train", 440, 116, ctrl=True),
            click("trains: open the first train of the group", 440, 80),
            click("trains: select the ungrouped", 140, 56),
            click("train: go to its group in the open window", 240, 353, ctrl=True),
            click("train: close it", 6, 264),
            click("trains: select the ungrouped again", 140, 56),
            choose("trains: replace the ungrouped", (529, 249), 263),
            click("replacement: close it", 19, 44),
            choose("trains: send the ungrouped for servicing", (529, 249), 303),
            choose("trains: send the ungrouped to depots", (529, 249), 313),
            choose("trains: make a group of them", (529, 249), 283),
            key("name of the new group: keep its number", "escape"),
            click("trains: select the new group with one train", 140, 92),
            choose("trains: add those that share orders", (529, 249), 283),
            choose("trains: send the group for servicing", (529, 249), 313),
            choose("trains: send the group to depots", (529, 249), 323),
            choose("trains: remove all from the group", (529, 249), 293),
            click("trains: select all once more", 140, 44),
            click("trains: stop them all", 596, 249),
            click("trains: start them all", 608, 249),
            choose("trains: replace them all", (529, 249), 263),
            click("replacement: close it again", 19, 44),
            choose("trains: send them all for servicing", (529, 249), 283),
            choose("trains: send them all to depots", (529, 249), 293),
            click("trains: open the available trains", 343, 249),
            key("close the windows", "delete"),
            key("open the groups of trains again", "shift+f1"),
            group_by_orders("trains", 0, (445, 578)),
            click("trains: open the list of the first line", 440, 80),
            click("trains of the line: close their list", 19, 44),
            click("trains: open the orders of the second line", 440, 116, ctrl=True),
            click("orders: close them", 6, 264),
            drag("trains: move a line to a group", (440, 152), (140, 92)),
            drag("trains: drop a line on another", (440, 80), (440, 188)),
            click("trains: select a group with a line of one train", 140, 80),
            click("trains: open the only train of a line", 440, 80),
            key("close the windows once more", "delete"),
            at_tile(click("main view: open a depot", 320, 240), 53, 36),
            key("open the groups of trains below it", "shift+f1"),
            click("depot: take the tool that clones", 230, 161),
            click("trains: click a line of two, which ends the tool", 440, 226),
            click("trains of the line: close them", 19, 44),
            choose("trains: no longer group them", (445, 190), 202),
            click("depot: take the tool again", 230, 161),
            click("trains: clone the fifth", 440, 370),
        ),
        (
            *("CmdAddVehicleGroup", "CmdAddSharedVehicleGroup", "CmdCloneVehicle"),
            *("CmdRemoveAllVehiclesGroup", "CmdMassStartStopVehicle"),
            "CmdSendVehicleToDepot",
        ),
        save=ROOT / "migration/saves/own-scripts-april.sav",
        files=CLEAR_CONSOLE,
        changed_by=played_by(0),
    ),
    # The window of groups in a language that is read from right to left, with 500 lorries: a tree
    # of four levels, every order up and down, both filters, and the groups of a competitor.
    "gui-groups-right-to-left": Script(
        "32bpp-optimized",
        (
            key("open the groups of road vehicles", "shift+f2"),
            click("groups: open the menu of orders", 195, 56),
            key("close the groups with the menu open", "delete"),
            key("open the groups again", "shift+f2"),
            wheel("groups: scroll the groups by the wheel", 500, 128, -6),
            drag("groups: scroll them back by the bar", (357, 100), (357, 60)),
            drag("groups: make the window higher", (6, 249), (6, 420)),
            wheel("groups: scroll the vehicles by the wheel", 183, 152, -20),
            drag("groups: scroll them by the bar", (9, 90), (9, 300)),
            *(
                sort_vehicles(order, place, 189, 313)
                for place, order in enumerate(VEHICLE_ORDERS)
                if place > 0
            ),
            sort_vehicles("number", 0, 189, 313),
            click("groups: select one with others in it", 500, 80),
            choose("groups: only those with coal", (52, 56), 98),
            click("groups: fold one in the selected", 612, 104),
            click("groups: fold the one around it", 632, 68),
            click("groups: unfold that", 632, 68),
            choose("groups: every cargo again", (52, 56), 68),
            carry(
                "groups: carry a vehicle over some groups, and drop it on all",
                (200, 80),
                *((500, y, 3) for y in (68, 80, 116, 56, 44)),
            ),
            click("groups: select all", 500, 44),
            choose("groups: only wheat", (52, 56), 128),
            choose("groups: group by shared orders", (189, 44), 66),
            *(
                sort_vehicles(order, place, 189, 313)
                for place, order in enumerate(GROUP_ORDERS)
            ),
            drag("groups: make the window lower", (6, 393), (6, 100)),
            choose("groups: no longer group them", (189, 44), 56),
            click("groups: open the menu of actions", 123, 213),
            click("main toolbar: open the road vehicles menu", 293, 11),
            click("road vehicles menu: open the groups of a competitor", 250, 28),
        ),
        settings={
            "misc": {"language": "hebrew.lng"},
            "gui": {"advanced_vehicle_list": 2},
        },
        save=ROOT / "migration/saves/community-arctic-1970.sav",
        changes={
            **VEHICLE_EXTREMES,
            "PATS": {0: {"economy.timekeeping_units": 1}},
            **GROUP_TREE,
        },
        changed_by=played_by(1),
    ),
    "gui-depots": Script(
        "32bpp-optimized",
        (
            menu("waterways"),
            click("waterways menu: open the toolbar", 520, 28),
            click("waterways toolbar: choose the depot", 563, 49),
            click("ship depot: along the Y axis", 588, 110),
            click("ship depot: along the X axis", 488, 110),
            menu("railways"),
            click("railways menu: open the rail toolbar", 500, 33),
            click("rail toolbar: choose the depot", 432, 49),
            *depot_directions("rail", 285),
            menu("railways"),
            click("railways menu: open the electrified rail toolbar", 500, 53),
            click("electrified rail toolbar: choose the depot", 432, 49),
            *depot_directions("electrified rail", 285),
            menu("roads"),
            click("roads menu: open the road toolbar", 500, 33),
            click("road toolbar: choose the depot", 430, 49),
            *depot_directions("road", 331),
        ),
    ),
    # The train depot window: buying a long train and free wagon, drag-and-drop onto another
    # train and sell buttons, tooltips, cargo overlays, scroll/resize, rename, mass actions,
    # autoreplace, cloning shared orders, and sticky vs non-sticky child windows.
    "gui-depot-trains": Script(
        "32bpp-optimized",
        (
            at_tile(click("main view: open the rail depot", 320, 240), 53, 36),
            click("rail depot: open the new vehicles", 76, 161),
            together(
                "new vehicles: buy a long train, a second train, three more engines and close",
                click("", 355, 30),  # make depot sticky while buying
                click("", 477, 86),  # select Kirby Paul Tank
                click("", 423, 272),  # buy Train 9
                wheel("", 477, 120, -15),  # scroll to wagons
                *(
                    step
                    for y in (86, 103, 120, 137, 154)
                    for step in (
                        click("", 477, y),
                        click("", 423, 272),
                        click("", 423, 272),
                    )
                ),  # 10 wagons on Train 9 (hscroll active)
                wheel("", 477, 120, 20),  # back to top of engines
                click("", 477, 86),  # select Kirby Paul Tank
                click("", 423, 272),  # buy Train 10
                wheel("", 477, 120, -15),
                click("", 477, 86),  # Mail Van
                click("", 423, 272),
                click("", 477, 103),  # Coal Truck
                click("", 423, 272),
                wheel("", 477, 120, 20),
                click("", 477, 86),  # select Kirby Paul Tank
                click("", 423, 272),  # Train 11
                click("", 423, 272),  # Train 12
                click("", 423, 272),  # Train 13
                key("", "delete"),  # close build window and all vehicle views
                click("", 355, 30),  # unstick depot
            ),
            # Drag a wagon to empty Row 5 -> free wagon row (STR_DEPOT_NO_ENGINE) + vscroll active.
            drag(
                "rail depot: drag a wagon to empty space as a free wagon",
                (71, 46),
                (71, 131),
            ),
            # Horizontal scroll while Train 9 is long (5.0 tiles) and free wagon stays un-scrolled.
            drag("rail depot: scroll horizontally", (80, 147), (200, 147)),
            # Right-click near the right edge of the free wagon while hscroll > 0: proves free
            # wagon hit-testing uses the 32px indent and omits hscroll.
            right_click(
                "rail depot: free wagon tooltip while scrolled horizontally",
                85,
                131,
                20,
            ),
            drag("rail depot: scroll back horizontally", (200, 147), (80, 147)),
            unseen(click("rail depot: click the free wagon header (no-op)", 20, 131)),
            unseen(click("rail depot: click the free wagon counter (no-op)", 316, 131)),
            unseen(click("rail depot: click the free wagon itself (no-op)", 71, 131)),
            click(
                "rail depot: click a train's length counter to open its view", 316, 46
            ),
            click("train window: close it", 368, 30),
            click("rail depot: click a train's unit number to open its view", 20, 46),
            click("train window: close it again", 368, 30),
            click(
                "rail depot: click-drop a front engine onto itself to open its view",
                42,
                46,
            ),
            click("train window: close it once more", 368, 30),
            click("rail depot: click a train's start/stop flag", 6, 97),
            # Drag over same train (CountDraggedLength == 0), end and middle of Train 11
            # (vehicle_over, CountDraggedLength), non-drag header inside WID_D_MATRIX (keeps
            # vehicle_over), toggle Ctrl mid-drag (OnCTRLStateChange), then drop into middle.
            during(
                carry(
                    "rail depot: drag over same train, train 11 end/middle/header, toggle Ctrl, drop",
                    (71, 46),
                    (160, 46, 4),
                    (160, 80, 4),
                    (100, 80, 4),
                    (20, 80, 3),
                    (100, 80, 2),
                ),
                with_ctrl(move("", 101, 80)),
            ),
            unseen(
                drag(
                    "rail depot: drop a wagon onto the front engine of train 11 (no-op)",
                    (71, 46),
                    (42, 80),
                )
            ),
            drag(
                "rail depot: drop a wagon onto the end of train 11",
                (71, 46),
                (200, 80),
            ),
            click(
                "rail depot: Ctrl+click a locomotive in place to flip it",
                42,
                80,
                ctrl=True,
            ),
            # Hover and drop on WID_D_SELL_CHAIN (hover lower + OnTimeout raise),
            # and Ctrl+drag onto WID_D_SELL (sell chain via Ctrl).
            drag(
                "rail depot: drag a wagon chain onto sell chain",
                (187, 46),
                (337, 92),
                wait=2,
            ),
            pause("rail depot: sell chain button rises after timeout", 15),
            with_ctrl(
                drag(
                    "rail depot: Ctrl+drag a wagon chain onto sell",
                    (129, 46),
                    (337, 56),
                    wait=2,
                )
            ),
            pause("rail depot: sell button rises after timeout", 15),
            # Single-wagon and whole-chain tooltips, plus Shift+Ctrl cargo overlays (OnMouseLoop).
            right_click("rail depot: single wagon tooltip", 71, 46, 20),
            with_ctrl(right_click("rail depot: whole chain tooltip", 71, 46, 20)),
            SHOW_CARGO,
            HIDE_CARGO,
            # Vertical scrolling, and resize smaller then larger.
            wheel("rail depot: scroll vertically", 160, 90, -2),
            drag("rail depot: resize smaller", (355, 161), (260, 161)),
            drag("rail depot: resize larger", (260, 161), (355, 161)),
            # Rename depot: cancel, custom name, reset to default.
            click("rail depot: open rename dialog", 19, 30),
            key("rename depot: cancel", "escape"),
            together(
                "rail depot: rename to Central Shed",
                click("", 19, 30),
                key("", "ctrl+u"),
                text("", "Central Shed"),
                key("", "return"),
            ),
            together(
                "rail depot: reset name to default",
                click("", 19, 30),
                click("", 233, 255),
            ),
            # Location click (scroll viewport first so location visibly moves it) and Ctrl+click.
            together(
                "main view: scroll away, then click depot location",
                drag("", (450, 320), (550, 360), button=RIGHT),
                click("", 315, 30),
            ),
            click(
                "rail depot: Ctrl+click location for extra viewport", 315, 30, ctrl=True
            ),
            click("extra viewport: close it", 6, 176),
            # Mass stop all / start all.
            click("rail depot: stop all trains", 330, 161),
            click("rail depot: start all trains", 342, 161),
            # Set an autoreplace rule (Kirby Paul Tank -> Chaney 'Jubilee') and mass autoreplace.
            together(
                "trains: set autoreplace rule for Kirby Paul Tank -> Chaney 'Jubilee'",
                key("", "shift+f1"),
                choose("", (243, 395), 408),
                click("", 500, 97),  # right side: Chaney 'Jubilee'
                click("", 220, 330),  # Start Replacing Vehicles
                click("", 166, 30),  # close Replace Vehicles
            ),
            click("rail depot: mass autoreplace in depot", 337, 143),
            # Clone tool toggle on/off, and OnVehicleSelect(begin, end) on v26/v30 pair.
            click("rail depot: toggle clone tool on", 230, 161),
            click("rail depot: toggle clone tool off", 230, 161),
            # Filter to Passengers so the five newly bought zero-profit freight/engine trains
            # are excluded: shared-order groups tying on profit are ordered by pointer address.
            group_by_orders("trains", 146, cargo=98),
            together(
                "rail depot: clone shared-orders pair v26/v30 without Ctrl",
                click("", 230, 161),
                click("", 150, 315),
            ),
            click("cloned train window: close it", 368, 30),
            together(
                "rail depot: clone shared-orders pair v26/v30 with Ctrl (tool stays active)",
                click("", 230, 161),
                click("", 150, 315, ctrl=True),
            ),
            key("rail depot: abort clone tool after Ctrl clone", "escape"),
            click("trains: close the list", 6, 176),
            # Close depot with WC_BUILD_VEHICLE and WC_TRAINS_LIST (non-sticky -> both close).
            together(
                "rail depot: open build and depot train list, then close depot",
                click("", 76, 161),
                click("", 315, 161),
                click("", 6, 30),
            ),
            # Reopen depot, pin BOTH build (force=true -> closes) and depot list (force=false -> stays).
            at_tile(click("main view: reopen the rail depot", 320, 240), 53, 36),
            together(
                "rail depot: open sticky build and sticky depot train list",
                click("", 76, 161),
                click(
                    "", 599, 30
                ),  # stickybox of WC_BUILD_VEHICLE (closes: force=true)
                click("", 315, 161),
                click(
                    "", 331, 176
                ),  # stickybox of depot train list (stays: force=false)
            ),
            click(
                "rail depot: close depot (sticky build closes, sticky list stays)",
                6,
                30,
            ),
        ),
        (
            "CmdBuildVehicle",
            "CmdMoveRailVehicle",
            "CmdReverseTrainDirection",
            "CmdSellVehicle",
            "CmdRenameDepot",
            "CmdMassStartStopVehicle",
            "CmdSetAutoReplace",
            "CmdDepotMassAutoReplace",
            "CmdStartStopVehicle",
            "CmdCloneVehicle",
        ),
        settings={"gui": {"advanced_vehicle_list": 0}},
        save=ROOT / "migration/saves/own-scripts-april.sav",
        files=CLEAR_CONSOLE,
        changed_by=played_by(0),
    ),
    # Road, ship and aircraft depots with custom NewGRF widths (`_consistent_train_width == 0`),
    # loaded cargo tooltips, multi-column resize, vertical vs horizontal flags, hidden hangar
    # rename, and `OrderBackup::Reset` on open (`INVALID_TILE`, across depots) and on close
    # (`tile`, separated from reopening).
    "gui-depot-types": Script(
        "32bpp-optimized",
        (
            # Road depot (72, 110): patched loaded vehicle 60 (unit 29, 4 passengers, orders 41).
            at_tile(click("main view: open the road depot", 320, 240), 72, 110),
            right_click(
                "road depot: tooltip of patched loaded vehicle 60 (4 passengers)",
                46,
                46,
                20,
            ),
            click("road depot: open the new vehicles", 72, 125),
            together(
                "new road vehicles: buy articulated 3-part bus and four lorries, keep bus view open",
                wheel("", 450, 150, -30),
                double_click("", 450, 166),  # articulated 3-part bus (unit 10)
                wheel("", 450, 150, 30),
                click("", 450, 150),  # Goss Goods Truck
                click("", 407, 273),  # Buy lorry 1 (unit 16)
                click("", 352, 288),  # close lorry 1 view
                click("", 450, 102),  # Foster Oil Tanker
                click("", 407, 273),  # Buy lorry 2
                click("", 352, 288),  # close lorry 2 view
                click("", 407, 273),  # Buy lorry 3
                click("", 352, 288),  # close lorry 3 view
                click("", 407, 273),  # Buy lorry 4 (wraps onto row 2 at 5 columns)
                click("", 352, 288),  # close lorry 4 view
                click("", 352, 30),  # close New Road Vehicles
            ),
            right_click(
                "road depot: multi-part tooltip of articulated 3-part bus", 46, 46, 20
            ),
            # Resize wider (num_columns grows 5 -> 7 -> row 2 moves onto row 1) and back narrower.
            drag("road depot: resize wider (more columns)", (339, 125), (463, 125)),
            drag("road depot: resize narrower (fewer columns)", (463, 125), (339, 125)),
            # Horizontal layout: flag (left) toggles start/stop; unit number opens view.
            click("road depot: click horizontal flag of lorry", 68, 46),
            click("road depot: click unit number of lorry to open view", 82, 46),
            click("lorry view: close it", 256, 140),
            # Cargo icon overlays in road depot (OnMouseLoop).
            SHOW_CARGO,
            HIDE_CARGO,
            # OrderBackup::Reset(INVALID_TILE, true) on open: copy-clone patched vehicle 60
            # (orders 41) and sell the clone (creates OrderBackup on tile 14152), then open the
            # ship depot while the road depot stays open (posts CmdClearOrderBackup for tile 14152)
            # before an intervening command from the open bus window.
            together(
                "road depot: copy-clone patched vehicle 60 and close cloned view",
                click("", 218, 125),  # WID_D_CLONE
                click("", 46, 62),  # clone vehicle 60 (unit 29, orders 41)
                click("", 256, 140),  # close cloned view
            ),
            drag(
                "road depot: sell second ordered vehicle (creates OrderBackup on tile 14152)",
                (108, 62),
                (321, 56),
            ),
            at_tile(
                click(
                    "main view: open ship depot while road depot stays open (resets OrderBackup across depots)",
                    320,
                    240,
                ),
                40,
                94,
            ),
            click(
                "bus view: toggle bus between ship depot open and road depot close (orders CmdClearOrderBackup)",
                111,
                245,
            ),
            click("ship depot: close it", 256, 140),
            # OrderBackup::Reset(tile) on close: sell the remaining ordered vehicle (orders 41, at
            # row 1 col 0 = 46, 62), close depot (posts CmdClearOrderBackup), then issue
            # CmdStartStopVehicle from the open bus window BEFORE reopening the depot.
            drag(
                "road depot: sell remaining ordered vehicle (creates OrderBackup)",
                (46, 62),
                (321, 56),
            ),
            click("road depot: close depot (resets OrderBackup on tile)", 6, 30),
            click(
                "bus view: start bus between depot close and reopen (orders CmdClearOrderBackup)",
                111,
                245,
            ),
            at_tile(click("main view: reopen road depot", 320, 240), 72, 110),
            together(
                "road depot: buy a replacement truck (no restored orders) and close all",
                click("", 72, 125),
                click("", 311, 383),
                key("", "delete"),
            ),
            # Ship depot (40, 94): vertical layout (unit number top, flag bottom),
            # click-drop self opens view, stop all / start all.
            at_tile(click("main view: open the ship depot", 320, 240), 40, 94),
            together(
                "ship depot: buy two ships and close build/view windows",
                click("", 347, 30),  # make ship depot sticky
                click("", 74, 117),  # open New Ships (opens at 0, 124)
                click("", 140, 262),  # select cargo ship
                click("", 65, 396),  # Buy ship 1
                click("", 65, 396),  # Buy ship 2
                key("", "delete"),  # close build & ship views
                click("", 347, 30),  # unstick ship depot
            ),
            click("ship depot: click unit number (top) to open ship view", 6, 44),
            click("ship view: close it", 360, 30),
            click(
                "ship depot: click vertical flag (bottom) to toggle start/stop", 6, 54
            ),
            click(
                "ship depot: click-drop second ship onto itself to open view", 160, 50
            ),
            click("second ship view: close it", 360, 30),
            click("ship depot: stop all ships", 322, 117),
            click("ship depot: start all ships", 334, 117),
            key("close ship depot", "delete"),
            # Aircraft hangar (52, 91): rename hidden (SZSP_NONE), vertical flag vs unit number,
            # two-part tooltip (passengers + mail), clone and sell.
            at_tile(click("main view: open the hangar", 320, 240), 52, 91),
            together(
                "hangar: buy an aircraft with mail and close build/view windows",
                click("", 311, 30),  # make hangar sticky
                click("", 65, 147),  # open New Aircraft
                click("", 449, 95),  # Bakewell Luckett LB80 (passengers + mail)
                click("", 387, 279),  # Buy aircraft
                key("", "delete"),
                click("", 311, 30),  # unstick hangar
            ),
            click("hangar: click vertical flag (bottom) to toggle start/stop", 6, 53),
            click("hangar: click unit number (top) to open aircraft view", 6, 44),
            click("aircraft view: close it", 324, 30),
            right_click(
                "hangar: right-click tooltip summing passengers and mail", 50, 55, 20
            ),
            together(
                "hangar: clone the aircraft and close cloned view",
                click("", 197, 147),  # WID_D_CLONE
                click("", 50, 55),  # clone aircraft in hangar
                click("", 324, 30),  # close cloned aircraft view
            ),
            drag("hangar: sell the cloned aircraft", (144, 55), (293, 67)),
            key("close hangar", "delete"),
            # Rail depot (88, 98): _consistent_train_width == 0 (no vertical separators), and buy
            # the shortened SH '40' (length 6 -> counter displays 0.4 via CeilDiv, not 0.3).
            at_tile(click("main view: open the rail depot", 320, 240), 88, 98),
            together(
                "rail depot: buy shortened SH '40' (length 6 -> 0.4) and close build/view",
                click("", 355, 30),  # make rail depot sticky
                click("", 76, 155),  # open New Electric Rail Vehicles
                click("", 140, 226),  # select shortened SH '40' (engine 24)
                click("", 65, 444),  # Buy Vehicle
                key("", "delete"),  # close build & train view windows
                click("", 355, 30),  # unstick rail depot
            ),
        ),
        (
            "CmdBuildVehicle",
            "CmdStartStopVehicle",
            "CmdSellVehicle",
            "CmdMassStartStopVehicle",
            "CmdCloneVehicle",
            "CmdClearOrderBackup",
        ),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        files=CLEAR_CONSOLE,
        changes={
            **PAUSED,
            "VEHS": {
                60: {
                    **vehicle_fields(
                        "roadveh",
                        tile=14152,
                        x_pos=72 * 16 + 8,
                        y_pos=110 * 16 + 8,
                        vehstatus=1 | STOPPED | 8,
                        cur_speed=0,
                    ),
                    "roadveh[0]/state": 0xFE,
                },
            },
        },
    ),
    # Right-to-left depots in Hebrew: unitnumber_digits growth (2 -> 3) with aged red unit number,
    # mirrored train depot with separators, free wagon and drag length counter, and competitor
    # depots with disabled owner buttons.
    "gui-depot-right-to-left": Script(
        "32bpp-optimized",
        (
            # Road depot (236, 202): contains patched vehicle 926 (unitnumber=123 ->
            # unitnumber_digits grows 2 -> 3 via ReInit(), age=5400/5490 -> red unit number).
            at_tile(
                together(
                    "main view: zoom in and open road depot (236, 202)",
                    wheel("", 320, 240, 2),
                    click("", 320, 240),
                ),
                236,
                202,
            ),
            # ReInit() grew width to 376px at x=299 (past right edge); move left to show red 123.
            drag(
                "road depot: move left so 3-digit red unit number is on screen",
                (500, 30),
                (350, 30),
            ),
            click("road depot: open new road vehicles", 445, 115),
            together(
                "new road vehicles: buy five buses for multi-column RTL reflow and close",
                click("", 156, 30),  # make road depot sticky (left edge 149)
                *(click("", 330, 374) for _ in range(5)),  # buy 5 buses
                key("", "delete"),  # close build window & bus views
                click("", 156, 30),  # unstick road depot
            ),
            # Resize RTL road depot wider (leftward, 5 -> 7 columns) and back narrower (7 -> 5).
            drag(
                "road depot: resize wider in RTL (more columns)", (156, 115), (20, 115)
            ),
            drag(
                "road depot: resize narrower in RTL (fewer columns)",
                (20, 115),
                (156, 115),
            ),
            key("close road depot", "delete"),
            # Company 0 rail depot (112, 127): mirrored header, free-wagon indent,
            # vertical tile separators (_consistent_train_width == 29), hscroll, drag-over.
            at_tile(click("main view: open rail depot (112, 127)", 320, 240), 112, 127),
            together(
                "rail depot: buy a long train, a second train and free wagons in RTL",
                click("", 285, 30),  # make rail depot sticky
                click("", 563, 143),  # open New Rail Vehicles (at 35, 22)
                click("", 163, 85),  # select first engine
                click("", 216, 271),  # Buy Train 33
                wheel("", 163, 120, -15),  # scroll to wagons
                *(
                    step
                    for y in (85, 99, 113, 127)
                    for step in (
                        click("", 163, y),
                        click("", 216, 271),
                        click("", 216, 271),
                    )
                ),  # 8 wagons on Train 33 (hscroll active)
                wheel("", 163, 120, 20),  # back to top
                click("", 163, 85),  # select first engine
                click("", 216, 271),  # Buy Train 34
                wheel("", 163, 120, -15),
                click("", 163, 85),  # free wagon 1
                click("", 216, 271),
                click("", 163, 99),  # free wagon 2
                click("", 216, 271),
                key("", "delete"),  # close build & vehicle views
                click("", 285, 30),  # unstick rail depot
            ),
            # Horizontal scroll in RTL: Train 33 & separators shift while free wagons stay put.
            drag("rail depot: scroll horizontally in RTL", (580, 129), (420, 129)),
            drag("rail depot: scroll back horizontally in RTL", (600, 129), (350, 129)),
            # Attach one wagon to Train 34, then drag over its end & middle in RTL with Ctrl
            # (observing RTL drag-over highlight and left-side length counter).
            drag(
                "rail depot: attach a wagon to train 34 in RTL",
                (560, 45),
                (530, 59),
            ),
            # Hold Ctrl through mouse-up to move the whole remaining wagon chain onto Train 34
            # in RTL (posts CmdMoveRailVehicle with move_chain=true, alongside move_chain=false).
            with_ctrl(
                carry(
                    "rail depot: Ctrl+drag wagon chain over end and middle of train 34 in RTL and drop",
                    (560, 45),
                    (470, 59, 4),
                    (560, 59, 4),
                )
            ),
            # Resize rail depot narrower and wider (RTL resize box is bottom-left at 285, 143).
            drag("rail depot: resize wider in RTL", (285, 143), (220, 143)),
            drag("rail depot: resize back in RTL", (220, 143), (285, 143)),
            key("close rail depot", "delete"),
            # Competitor company 2 rail depot (50, 129): 9 owner buttons disabled,
            # location and vehicle list enabled.
            at_tile(
                click("main view: open competitor rail depot (50, 129)", 320, 240),
                50,
                129,
            ),
            unseen(click("competitor rail depot: build button disabled", 563, 143)),
            unseen(click("competitor rail depot: clone button disabled", 410, 143)),
            unseen(click("competitor rail depot: rename button disabled", 620, 30)),
            together(
                "competitor rail depot: scroll away, then click location",
                drag("", (120, 320), (220, 360), button=RIGHT),
                click("", 324, 30),
            ),
            click("competitor rail depot: open vehicle list", 324, 143),
            key("close competitor rail windows", "delete"),
            # Competitor company 3 ship depot (39, 10): 9 owner buttons disabled,
            # location and vehicle list enabled.
            at_tile(
                click("main view: open competitor ship depot (39, 10)", 320, 240),
                39,
                10,
            ),
            unseen(click("competitor ship depot: build button disabled", 565, 120)),
            unseen(click("competitor ship depot: stop all disabled", 318, 120)),
            together(
                "competitor ship depot: scroll away, then click location",
                drag("", (120, 320), (220, 360), button=RIGHT),
                click("", 332, 30),
            ),
            click("competitor ship depot: open vehicle list", 332, 120),
        ),
        ("CmdBuildVehicle", "CmdMoveRailVehicle"),
        settings={"misc": {"language": "hebrew.lng"}},
        save=ROOT / "migration/saves/community-arctic-1970.sav",
        files=CLEAR_CONSOLE,
        changes={"VEHS": {926: vehicle_fields("roadveh", unitnumber=123, age=5400)}},
        changed_by=played_by(0),
    ),
    # What draws a vehicle, finds it below a click and shows its engine in a window: boxes, two
    # buses that overlap, smoke, a depot of each type with what it sells, the icons of cargoes
    # and of a company, and all of that at the double interface size.
    "gui-vehicles": Script(
        "32bpp-anim",
        (
            key("main view: show bounding boxes", "ctrl+b"),
            key("open the road vehicles", "shift+f2"),
            click("road vehicles: open the first", 480, 80),
            click("vehicle window: let the main view go there", 203, 264, 60),
            key("close the windows", "delete"),
            wheel("main view: zoom in", 320, 240, 1),
            click("main view: open one of two buses that overlap", 326, 238),
            click("main view: open the ship", 355, 335),
            click("main view: open the ship depot", 555, 305),
            click("ship depot: open the new ships", 60, 240),
            key("close the windows", "delete"),
            wheel("main view: zoom in", 320, 240, 1),
            click("main view: open the first bus", 312, 249),
            click("main view: open the other", 341, 224),
            key("close the windows", "delete"),
            key("open the road vehicles", "shift+f2"),
            wheel("road vehicles: scroll to the last", 480, 100, -20),
            click("road vehicles: open the last", 480, 220),
            click("vehicle window: let the main view go there", 203, 264, 60),
            key("close the windows", "delete"),
            wheel("main view: zoom out", 320, 240, -1),
            key("make industries transparent, and with them their smoke", "ctrl+4"),
            key("make industries invisible", "ctrl+shift+4"),
            click("main view: open the road depot", 305, 265),
            click("main view: open the rail depot", 398, 389),
            click("rail depot: open the new vehicles", 60, 260),
            click("road depot: open the new vehicles", 70, 114),
            key("close the windows", "delete"),
            key("open the aircraft list", "shift+f4"),
            click("aircraft list: open the flying helicopter", 480, 180),
            click("vehicle window: let the main view go there", 203, 276, 60),
            key("close the windows", "delete"),
            click("main view: open the helicopter", 320, 235),
            click("main view: click its shadow, which opens the heliport", 320, 276),
            click("main view: open the hangar", 256, 281),
            click("hangar: open the new aircraft", 315, 274),
            click("new aircraft: open the cargo filter", 162, 184),
            menu("league"),
            click("league menu: open the company league", 300, 28),
            key("close the windows", "delete"),
            click("main toolbar: end the pause", 10, 11, 60),
            wheel("main view: zoom out, as vehicles move", 320, 240, -1, 60),
            key("open the ship list", "shift+f3"),
            click("ship list: open the available ships", 342, 260),
            click("available ships: make them stay", 275, 44),
            key("open the aircraft list", "shift+f4"),
            click("aircraft list: open the available aircraft", 354, 289),
            click("available aircraft: make them stay", 277, 58),
            menu("settings"),
            click("settings menu: open the game options", 80, 28),
            click("game options: turn to graphics", 240, 81),
            click("game options: double the interface size", 283, 127, 30),
            key("close the windows, but for what is sold", "delete"),
            wheel("available aircraft: scroll to the helicopters", 140, 250, -20),
            click("available aircraft: close them", 39, 74),
            key("open the train list", "shift+f1"),
            click("train list: open the available trains", 546, 424),
            key("close the windows of trains", "delete"),
            key("open the road vehicles", "shift+f2"),
            click("road vehicles: open the available ones", 546, 424),
        ),
        settings={"gui": {"newgrf_developer_tools": "true"}},
        save=LATER_SAVE,
    ),
    # Every picture the window takes. The game asks before it takes the whole world of this
    # save, whose map has 256 tiles a side, and the view, which is zoomed out, zoomed in.
    "gui-screenshot": Script(
        "8bpp-optimized",
        (
            click("the script debug window: close it", 6, 29),
            click("main toolbar: pause", 10, 11),
            menu("help"),
            click("help menu: open the screenshot window", 560, 78),
            click("screenshot window: take the screen", 70, 47),
            click("screenshot window: take the view as it is", 70, 87),
            click("screenshot window: take a heightmap", 70, 127),
            click("screenshot window: take a map", 70, 147),
            click("screenshot window: ask for the whole world", 70, 107),
            click("the question: answer no", 270, 271),
            click("screenshot window: ask for the view zoomed in", 70, 67),
            click("the question: answer yes", 367, 271),
            tool("help menu: open the console", "help", 58, 20),
        ),
        settings={"misc": {"screenshot_format": "bmp"}},
        save=ROOT / "migration/saves/road-flooding.sav",
        files=CLEAR_CONSOLE,
        screenshots=(
            "Unnamed, 1955-06-08.bmp",
            *(f"Unnamed, 1955-06-08#{serial}.bmp" for serial in range(1, 5)),
        ),
    ),
    # A game asks, unless it saves itself, as every other script has it do.
    "gui-close-game": Script(
        "32bpp-anim",
        (
            close("close the window for the first time"),
            click("the question: answer no", 270, 260),
            close("close the window for the second time"),
            unseen(click("the question: answer yes", 367, 260)),
        ),
        settings={"gui": {"autosave_on_exit": "false"}},
        closes=False,
        saveless=True,
    ),
    # The land information window on each kind of tile of a game of four computer companies.
    # A headquarters is the only object that a click opens a window for.
    "gui-land-info": Script(
        "32bpp-optimized",
        (
            click("the script debug window: close it", 6, 29),
            click("main toolbar: pause", 10, 11),
            *land_info(
                {
                    "bare land": (32, 168),
                    "grass": (208, 179),
                    "snowy grass": (62, 76),
                    "rough land": (183, 177),
                    "snowy rough land": (90, 79),
                    "rocks": (241, 158),
                    "snowy rocks": (95, 82),
                    "a field": (228, 170),
                    "trees": (124, 109),
                    "a house": (60, 187),
                    "a house under construction": (21, 189),
                    "an industry": (108, 119),
                    "an industry under construction": (41, 94),
                    "plain rail": (135, 168),
                    "block signals": (87, 138),
                    "entry signals": (33, 90),
                    "one-way path signals": (49, 102),
                    "a rail depot": (144, 166),
                    "a town's road": (119, 132),
                    "a road with street lights": (73, 189),
                    "a road with trees": (87, 195),
                    "a level crossing with two owners": (59, 92),
                    "a road depot": (84, 189),
                    "a rail station": (152, 159),
                    "a bus stop": (83, 190),
                    "a lorry stop": (166, 194),
                    "a dock": (24, 177),
                    "a rail bridge": (97, 171),
                    "a road bridge": (94, 153),
                    "a rail tunnel": (41, 163),
                    "a road tunnel": (150, 224),
                    "a transmitter": (42, 167),
                    "a lighthouse": (238, 48),
                    "a headquarters": (73, 180),
                    "the sea": (240, 109),
                    "a river": (215, 125),
                    "a coast": (12, 90),
                    "a ship depot": (22, 176),
                }
            ),
            key("put the tool away", "escape"),
            key("close the land information", "delete"),
            at_tile(click("main view: click the headquarters", 320, 240), 73, 180),
        ),
        save=ROOT / "migration/saves/community-arctic-1970.sav",
        files=CLEAR_CONSOLE,
    ),
    # The window that asks yes or no (`misc_gui.cpp`): every way to answer it, two that stand
    # side by side, one asked twice, and its place beside the edge. The first is asked by the
    # core, before the pause of an error ends (`AskUnsafeUnpauseCallback`). The second company has
    # vehicles that stand in depots.
    "gui-questions": Script(
        "32bpp-optimized",
        (
            click("main toolbar: ask whether to end the pause of an error", 10, 11),
            key("unsafe unpause: Escape, for no", "escape"),
            click("main toolbar: ask again", 10, 11),
            key("unsafe unpause: Return, for yes", "return"),
            move("main view: leave the button, whose tip goes", 320, 240),
            key("open the sandbox options", "ctrl+alt+c"),
            click("sandbox options: play as the second company", 20, 62),
            key("close the sandbox options", "delete"),
            at_tile(click("main view: open a road depot", 320, 240), 137, 130),
            click("road depot: ask whether to sell all", 316, 75),
            click("road depot's question: answer no", 122, 93),
            at_tile(click("main view: open a train depot", 320, 240), 44, 92),
            click("road depot: ask again", 316, 75),
            click("train depot: ask the same beside it", 337, 221),
            click("road depot: press a button, which its question refuses", 316, 75),
            key("train depot's question: Escape", "escape"),
            click("road depot's question: close it by its box", 56, 42),
            drag("road depot: move it over the left edge", (157, 30), (19, 300)),
            click("road depot: ask, for a question inside the screen", 178, 345),
            key("close the depots, one of them under its question", "delete"),
            at_tile(click("main view: open the train depot again", 320, 240), 44, 92),
            click("train depot: ask again", 337, 121),
            click("train depot's question: answer yes", 228, 116),
            at_tile(click("main view: open the road depot again", 320, 240), 137, 130),
            click("road depot: ask a last time", 316, 221),
            key("road depot's question: Return, for yes", "return"),
            key("ask whether to abandon the game", "ctrl+w"),
            drag("abandoning: move the question", (326, 210), (480, 400)),
            key("ask that again, which closes the first question", "ctrl+w"),
            drag("abandoning: move the new question", (326, 210), (480, 400)),
            key("ask whether to exit, which leaves that question open", "ctrl+q"),
            unseen(key("exiting: Return, which ends the game", "return")),
        ),
        ("CmdDepotSellAllVehicles", "CmdPause"),
        settings={"gui": {"autosave_on_exit": "false"}},
        save=COMPANIES_SAVE,
        additions=Additions(),
        changed_by=error_pause,
        files=CLEAR_CONSOLE,
        closes=False,
        saveless=True,
    ),
    # The window that asks for a text (`misc_gui.cpp`), what else ends it, and moving the name
    # of a station and of a waypoint. The keyboard on the screen has fewer keys than the
    # original's, one of them for a character that the configuration may not hold.
    "gui-queries": Script(
        "32bpp-optimized",
        (
            by_console("allow all in the pause", "setting command_pause_level 3"),
            at_tile(click("main view: open a station", 320, 240), 87, 67),
            click("station window: rename the station", 19, 30),
            drag("station name: move the window down", (326, 226), (326, 400)),
            click("station name: choose to move it", 417, 429),
            click("main view: move the name to another tile", 336, 248),
            click("station name: choose to move it again", 417, 429),
            click("main view: fail to move it beside the station", 160, 300),
            click("error message: close it", 188, 216),
            key("main view: Escape, which ends the moving", "escape"),
            click("station name: choose to move it a third time", 417, 429),
            click("station name: choose not to", 417, 429),
            click("station name: choose to move it a last time", 417, 429),
            # The caret may be in the dark half of its blinking.
            unseen(click("station name: enter it, while the moving goes on", 300, 415)),
            key("station name: Escape, which closes it and ends the moving", "escape"),
            click("station window: rename the station again", 19, 30),
            text("station name: type more", " Port"),
            click("station name: accept", 352, 255),
            click("station window: rename it once more", 19, 30),
            click("station name: accept it as it is, which sends nothing", 352, 255),
            click("station window: rename it to the default", 19, 30),
            click("station name: the default", 222, 255),
            click("station window: rename it with the keyboard", 19, 30),
            double_click("station name: open the keyboard on the screen", 320, 241),
            click("keyboard: accept the same text, which closes it alone", 356, 210),
            # Until its white border goes, which would paint what the next step changes.
            double_click("station name: open the keyboard again", 320, 241, 40),
            click("keyboard: shift, for the other row", 207, 280),
            click("keyboard: a capital, which ends the shift", 221, 226),
            click("keyboard: accept, which answers the query", 356, 210),
            click("station window: rename it a last time", 19, 30),
            click("station window: close it with the query", 6, 30),
            at_tile(click("main view: open a buoy", 320, 240), 50, 120),
            click("buoy window: rename the buoy", 19, 30),
            drag("buoy name: move the window down", (326, 226), (326, 400)),
            click("buoy name: choose to move it", 417, 429),
            click("main view: move it to where it is", 320, 240),
            click("buoy name: choose to move it again", 417, 429),
            click("main view: fail to move it away", 160, 300),
            click("error message: close it", 188, 216),
            key("main view: Escape, which ends the moving of the buoy", "escape"),
            click("buoy name: choose to move it a third time", 417, 429),
            click("buoy name: choose not to", 417, 429),
            unseen(click("buoy name: enter it again", 300, 415)),
            text("buoy name: type more", " 2"),
            click("buoy name: accept", 352, 429),
            click("buoy window: rename it again", 19, 30),
            key("open the sandbox options", "ctrl+alt+c"),
            click("sandbox options: a query that replaces the open one", 450, 158),
            click("map height: accept it as it is, which counts", 352, 255),
        ),
        (
            *("CmdMoveStationName", "CmdRenameStation"),
            *("CmdMoveWaypointName", "CmdRenameWaypoint"),
        ),
        settings={"misc": {"keyboard": "abc\x07def", "keyboard_caps": "ABC"}},
        save=LATER_SAVE,
        files=CLEAR_CONSOLE,
    ),
    # Error messages (`error_gui.cpp`) with one, two and three lines and with a competitor's
    # face, above and below the mouse, and what closes them. The player has a company of their
    # own, and later plays as one that has lorries.
    "gui-errors": Script(
        "32bpp-optimized",
        (
            click("the script debug window: close it", 6, 29),
            click("main toolbar: pause", 10, 11),
            by_console("allow all in the pause", "setting command_pause_level 3"),
            menu("railways"),
            click("railways menu: open the rail toolbar", 500, 33),
            click("rail toolbar: choose autorail", 384, 48),
            at_tile(click("main view: build a rail", 100, 400), 51, 120),
            click("main view: fail on a competitor's rail, near the top", 200, 110),
            click("main view: fail on a road, which replaces the message", 400, 345),
            right_click("main view: close the message by the right button", 500, 250),
            click("main view: fail on the road again", 400, 345),
            key("close the message by its key", "f8"),
            with_held("shift", click("main view: estimate a cost", 60, 430)),
            click("rail toolbar: remove", 607, 48),
            with_held("shift", click("main view: estimate an income", 100, 400)),
            key("close the message and the toolbar", "delete"),
            key("open the sandbox options", "ctrl+alt+c"),
            *(click("sandbox options: play as the company before", 8, 62),) * 3,
            key("close the sandbox options", "delete"),
            key("open the road vehicles", "shift+f2"),
            click("road vehicles: open the first, a lorry", 450, 80),
            click("road vehicles: close them", 6, 30),
            click("lorry window: open its orders", 252, 317),
            click("orders: choose where to go", 396, 367),
            at_tile(click("orders: fail on a bus stop", 544, 320), 79, 178),
            by_console(
                "refuse dynamic_engines change with existing vehicles",
                "setting vehicle.dynamic_engines 0",
            ),
            key("close the dynamic engines error", "f8"),
            tool("help menu: open the console", "help", 58, 20),
        ),
        ("CmdBuildSingleRail",),
        save=ROOT / "migration/saves/community-arctic-1970.sav",
        # By default the key that closes a message is that of the news, which takes it.
        files={**CLEAR_CONSOLE, "hotkeys.cfg": "[global]\nclose_error = F8\n"},
    ),
    # Tips at two edges of the screen, by a resting mouse and by the right button, and the
    # buttons of the land information (`misc_gui.cpp`), one of which a setting adds, until
    # the rail that it inspects is gone.
    "gui-tips": Script(
        "32bpp-optimized",
        (
            move("main toolbar: rest on the last button, for three lines", 619, 11, 40),
            move("status bar: rest on it, for a tip above", 320, 474, 40),
            key("open the sandbox options", "ctrl+alt+c"),
            move("sandbox options: rest on a setting, for its help", 172, 191, 40),
            key("close the sandbox options", "delete"),
            *land_info({"a rail of the player's": (87, 30)}),
            drag("main view: scroll away", (400, 300), (300, 200), button=RIGHT),
            click("land information: go back there", 180, 30),
            by_console("add the debug button", "setting newgrf_developer_tools 1"),
            click("land information: inspect the rail", 180, 30),
            click("rail's variables: close them", 193, 30),
            by_console("allow all in the pause", "setting command_pause_level 3"),
            key("open the rail toolbar", "shift+f7"),
            click("rail toolbar: choose the demolition", 410, 49),
            click("main view: demolish the rail, which ends its button", 320, 240),
            key("stop placing", "escape"),
            by_console("tips by the right button", "setting hover_delay_ms 0"),
            right_click("main toolbar: hold the right button for a tip", 619, 11, 20),
            with_ctrl(click("land information: open a view of the tile", 137, 30)),
        ),
        ("CmdClearArea",),
        save=LATER_SAVE,
        files=CLEAR_CONSOLE,
    ),
    # The manual's texts, whose window is the largest of the game: links of each type, the way
    # back and forward, the headings, wrapping, and a text that is cut.
    "gui-help-files": Script(
        "32bpp-optimized",
        (
            tool("help menu: open the manual", "help", 38),
            drag("manual: move it", (320, 192), (180, 385)),
            unseen(click("manual: the known bugs, a file that is not there", 253, 435)),
            click("manual: open the license, with a character no font has", 253, 447),
            click("the missing character's warning: close it", 188, 204),
            click("license: close it", 11, 29),
            click("manual: open the text on fonts", 253, 459),
            click("fonts: close it", 11, 29),
            click("manual: open the changelog", 253, 423),
            drag("changelog: scroll to where it is cut", (616, 80), (616, 440)),
            wheel("changelog: scroll back by the wheel", 300, 250, 2),
            drag("changelog: move it off the button", (100, 29), (420, 29)),
            click("manual: open the readme", 253, 411),
            drag("readme: move it off the button", (100, 29), (420, 29)),
            click("manual: open the readme again, beside the first", 253, 411),
            move("readme: rest on a link to a part", 80, 106, 40),
            move("readme: rest on a link to a site", 133, 166, 40),
            move("readme: rest beside the links", 500, 166, 40),
            click("readme: follow the link to a part", 80, 106),
            wheel("readme: scroll on", 300, 250, -2),
            click("readme: go back", 25, 29),
            click("readme: go forward, to where it was left", 40, 29),
            click("readme: go back again", 25, 29),
            unseen(click("readme: a link to a missing part", 270, 116)),
            unseen(click("readme: a link to a missing file", 140, 156)),
            unseen(click("readme: a link to a picture", 240, 156)),
            unseen(click("readme: a link above the folder, which is none", 330, 156)),
            click("readme: a link whose text has a bracket", 130, 116),
            click("readme: go back from there", 25, 29),
            click("readme: a link to a part of another file", 225, 136),
            click("fonts: a link beside that file", 110, 136),
            click("more: go back to the fonts", 25, 29),
            click("fonts: go back to the readme", 25, 29),
            click("readme: the changes, in place of the way forward", 90, 136),
            move("changelog: rest where the readme had a link", 80, 106, 40),
            click("changelog: click where the readme had another", 510, 156),
            click("loud text: go back to the changelog", 25, 29),
            click("changelog: go back to the readme", 25, 29),
            click("readme: a link with a missing part of a file", 190, 146),
            click("fonts: go back to the readme from its start", 25, 29),
            click("readme: open the headings", 300, 46),
            click("readme: choose the third part", 300, 82),
            click("readme: do not wrap, while scrolled", 553, 29),
            drag("readme: scroll back to the wide line", (586, 380), (586, 60)),
            drag("readme: scroll to the right", (60, 455), (75, 455)),
            # A link answers where it would be without the scrolling.
            click("readme: click where a link was before", 90, 136),
            click("changelog: wrap", 548, 29),
            click("changelog: go back, to the left edge", 25, 29),
            drag("readme: make it smaller", (580, 455), (300, 250)),
            click("readme: follow a link by its second row", 30, 166),
            drag("fonts: make it larger", (300, 250), (630, 440)),
        ),
        additions=Additions(),
        files=text_files.HELP_FILES,
        fonts=False,
    ),
    # The readme of a game script, which only the scenario editor lets a player choose here.
    "gui-game-script-text": Script(
        "32bpp-optimized",
        (
            choose("settings menu: the game script settings", (69, 11), 48),
            click("game script settings: list the scripts", 177, 375),
            together(
                "available game scripts: choose Teller",
                click("", 313, 158),
                click("", 313, 344),
            ),
            click("game script settings: open the readme, from a tar", 490, 375),
            click("readme: wrap, which reads the file again", 593, 29),
        ),
        editor=True,
        files=text_files.GAME_SCRIPT_FILES,
    ),
    # The texts beside a script, a NewGRF and a base set, in a window that starts small.
    "gui-text-files": Script(
        "32bpp-optimized",
        (
            choose("settings menu: the AI settings", (52, 11), 38),
            drag("AI settings: move them", (320, 114), (175, 34)),
            click("AI settings: choose the second company", 168, 134),
            *chosen_script("Reader", 158),
            click("AI settings: open the readme, a text of no language", 281, 261),
            drag("readme: move it down", (320, 146), (450, 300)),
            click("AI settings: open the changelog of British English", 195, 273),
            # A decompressor that stops early shows only here.
            drag("changelog: scroll to its end", (494, 175), (494, 330)),
            drag("changelog: scroll back by a page", (494, 300), (494, 150)),
            wheel("changelog: scroll by the wheel", 320, 250, -3),
            click("changelog: wrap, which reads the file again", 474, 147),
            drag("changelog: move it off the button", (200, 146), (460, 60)),
            click("AI settings: open the license", 281, 273),
            click("license: wrap", 466, 147),
            drag("license: scroll to its end", (498, 175), (498, 330)),
            drag("license: move it off the button", (200, 146), (80, 320)),
            click("AI settings: open the license again, in its place", 281, 273),
            *chosen_script("Writer, which has only a changelog", 214),
            *chosen_script("Silent, which has no text", 186),
            *chosen_script("Reader again", 158),
            click("AI settings: open the license once more", 281, 273),
            click("AI settings: close them over the license", 6, 29),
            choose("settings menu: the NewGRF settings", (52, 11), 58),
            click("NewGRF settings: choose the one there is", 138, 288),
            click("NewGRF settings: open its readme", 515, 370),
            click("readme: a link to a part, which works untrusted", 300, 204),
            click("readme: go back", 150, 147),
            unseen(click("readme: a site, which is no link", 180, 214)),
            move("readme: rest on a file, which is no link", 470, 214, 40),
            drag("readme: move it down", (320, 146), (150, 320)),
            click("NewGRF settings: open its license", 515, 382),
            click("NewGRF settings: add it, which closes its texts", 158, 402),
            click("NewGRF settings: choose the added one", 162, 119),
            click("NewGRF settings: open its readme again", 515, 370),
            click("NewGRF settings: close them over the readme", 78, 51),
            choose("settings menu: the game options", (52, 11), 28),
            click("game options: turn to sound", 318, 81),
            click("game options: open the music's readme", 413, 325),
            drag("readme: move it down", (320, 146), (330, 350)),
            click("game options: close them over the readme", 121, 56),
        ),
        settings={
            "gui": {"scenario_developer": "true"},
            "misc": {"musicset": text_files.MUSIC},
        },
        additions=Additions(),
        files=text_files.FILES,
    ),
    # The view of the main window: its links, its keys and what closes windows and messages. At
    # last the game is abandoned for the title screen, where the quit key does not ask.
    "gui-main-window": Script(
        "32bpp-optimized",
        (
            tool("map menu: the cargo flow legend", "map", 48),
            click("legend: choose all cargoes", 151, 117),
            click("legend: choose all companies", 83, 117),
            drag("legend: move it down", (90, 30), (520, 340)),
            drag("main view: scroll", (400, 300), (100, 200), button=RIGHT),
            pause("main view: the links of the new part appear", 40),
            move("main view: the tip on a link", 447, 175, 60),
            click("legend: close it", 436, 340),
            move("main view: leave the link", 200, 330),
            key("main view: scroll to the mouse", "c", 60),
            key("main view: go there, as close as can be", "z", 30),
            key("main view: scroll there, when it is so close already", "z", 60),
            wheel("main view: zoom out again", 320, 240, -2),
            together(
                "open two windows and pin one",
                *(key("", "f5"), click("", 223, 30), key("", "shift+f4")),
            ),
            key("close all but the pinned one", "delete"),
            key("close that one too", "shift+delete"),
            # Its blocks change their colour at each redraw.
            key("show what is drawn again", "ctrl+i"),
            key("draw the whole screen", "ctrl+r"),
            key("no longer show what is drawn again", "ctrl+i"),
            unseen(
                together(
                    "the keys for chat, in a game without a network",
                    *(key("", f"{held}t") for held in CHAT),
                )
            ),
            found_town(300, 420),
            click("main view: found another beside it, which fails", 300, 440),
            unseen(key("the key for news leaves the error open", "space")),
            key("close the error by a key of its own", "shift+e"),
            key("close the window for towns", "delete"),
            click("main toolbar: end the pause", 10, 11),
            pause("the news come", 60),
            unseen(key("the key for errors leaves the news open", "shift+e")),
            key("close the news", "space"),
            click("status bar: open the news again", 320, 474, 60),
            key("delete all messages", "ctrl+delete"),
            click("status bar: there are none", 320, 474),
            pause("the links are read again after 7,650 ms", 460),
            tool("league menu: the high scores", "league", 48),
            key("high scores: the key that quits asks", "ctrl+q"),
            click("the question: answer no", 270, 260),
            key("high scores: close them", "space"),
            key("abandon the game", "ctrl+w"),
            click("the question: answer yes", 367, 260, 60),
            unseen(key("title screen: there is nothing to abandon", "ctrl+w")),
            unseen(key("title screen: quit", "ctrl+q")),
        ),
        commands=("CmdFoundTown",),
        settings={
            "gui": {
                "autosave_on_exit": "false",
                "newgrf_developer_tools": "true",
                "show_finances": "false",
            },
            "network": {"participate_survey": "no"},
            "news_display": {"open": "full", "acceptance": "off"},
        },
        save=LATER_SAVE,
        additions=Additions(),
        changes={"PATS": {0: PAUSED_WORK}},
        files={"hotkeys.cfg": "[global]\nclose_error = SHIFT+E\n"},
        networked=True,
        closes=False,
        saveless=True,
    ),
    # The title game moves its view by the names of its signs: here it pans, zooms in and out,
    # and starts anew. A mouse that moves stops the panning. Each button but the new game with
    # Ctrl, whose map is random; the content server cannot be reached.
    "gui-title": Script(
        "32bpp-optimized",
        (
            pause("the mouse has rested for two seconds, and the view pans", 160),
            move("the mouse moves, and the view stops", 600, 400, 30),
            pause("the second sign: zoomed out", 140),
            pause("the third sign: the view follows a train", 120),
            *from_title("a new game", 118, 95, 105),
            *from_title("a heightmap", 142, 197, 87),
            *from_title("a scenario", 166, 76, 100),
            *from_title("a saved game", 190, 76, 100),
            click("title menu: the high scores", 319, 214),
            click("high scores: close them", 319, 214),
            *from_title("a network game", 244, 6, 7),
            *from_title("the game options", 274, 121, 57),
            *from_title("the online content", 298, 188, 225),
            *from_title("help", 346, 173, 192),
            click("title menu: the scenario editor", 319, 322, 30),
            key("editor: abandon the scenario", "ctrl+w"),
            click("the question: answer yes", 367, 260, 60),
            unseen(click("title menu: exit", 319, 376)),
        ),
        settings={
            "gui": {"autosave_on_exit": "false"},
            "network": {"participate_survey": "no"},
        },
        title_signs={0: "T  10 PC+ 5", 1: "T 20 BL- 2", 2: "T 30 CV21 2"},
        shows_folder=True,
        networked=True,
        loads=False,
        closes=False,
        saveless=True,
    ),
    # The status bar in a game with infinite money: news that run through it, to their end and
    # with a pause between, news of which only a dot tells, and what a click on each part does.
    "gui-status-bar": Script(
        "32bpp-optimized",
        (
            found_town(400, 380),
            key("close the window for towns", "shift+delete"),
            click("main view: open the town", 397, 363),
            click("town: open the authority", 42, 179),
            click("main toolbar: end the pause", 10, 11),
            pause("status bar: the news run", 200),
            click("main toolbar: pause, which stops them", 10, 11),
            unseen(pause("status bar: nothing runs", 20)),
            click("main toolbar: end the pause again", 10, 11),
            pause("status bar: the news run to their end", 470),
            click("authority: choose the reconstruction of roads", 340, 195),
            click("authority: do it, of which a dot tells", 424, 299),
            pause("status bar: the dot goes by itself", 100),
            click("status bar: open the last news", 320, 474),
            click("authority: choose the exclusive rights", 340, 225),
            click("authority: do it, of which a dot tells too", 424, 299),
            key("delete all messages, and with them the dot", "ctrl+delete", 30),
            click("status bar: open the finances", 570, 474),
            key("close all", "delete"),
            together(
                "rail toolbar: choose the demolition",
                *(key("", "shift+f7"), click("", 408, 49)),
            ),
            click("status bar: click on the date, which ends it", 70, 474),
        ),
        commands=("CmdFoundTown", "CmdDoTownAction"),
        settings={
            "news_display": {
                "open": "summarized",
                "general": "off",
                "acceptance": "off",
            }
        },
        additions=Additions(),
        changes={"PATS": {0: {**PAUSED_WORK, "difficulty.infinite_money": 1}}},
    ),
    "gui-status-bar-right-to-left": Script(
        "32bpp-optimized",
        (
            found_town(400, 380, right_to_left=True),
            key("close the window for towns", "shift+delete"),
            click("main toolbar: end the pause", 630, 11),
            pause("status bar: the news run in", 200),
            pause("status bar: the news run to their end", 460),
        ),
        commands=("CmdFoundTown",),
        settings={
            "misc": {"language": "hebrew.lng"},
            "news_display": {"open": "summarized", "acceptance": "off"},
        },
        additions=Additions(),
        changes={"PATS": {0: PAUSED_WORK}},
    ),
    # Small renewal-failed message (caption, group button, body, close box) and two thin
    # messages with a tile (click, Ctrl+click, 16,650 ms rollover, Space to close).
    "gui-news": Script(
        "32bpp-optimized",
        (
            found_towns_on("found two towns", (36, 26), (80, 32)),
            click("main toolbar: end the pause", 10, 11),
            pause("first thin newspaper slides in", 100),
            click("main toolbar: pause", 10, 11),
            click("thin newspaper: click its body to scroll to the town", 320, 366),
            click(
                "thin newspaper: Ctrl+click its body for an extra viewport",
                320,
                366,
                ctrl=True,
            ),
            click("extra viewport: close it", 6, 30),
            click("main toolbar: end the pause for the timer", 10, 11),
            pause("wait past 16,650 ms so the second thin newspaper follows", 1050),
            click("main toolbar: pause on the second thin newspaper", 10, 11),
            key("thin newspaper: close by Space", "space"),
            click("main toolbar: end the pause for the small message", 10, 11),
            pause("small renewal-failed newspaper slides in", 100),
            click("main toolbar: pause on the small newspaper", 10, 11),
            click("small newspaper: click its caption to open the vehicle", 318, 386),
            click("small newspaper: click its group button", 451, 386),
            click("small newspaper: click its body to scroll to the vehicle", 320, 456),
            click("group window: close it", 18, 30),
            together(
                "vehicle view: turn Road Vehicle #17 around and send it to depot",
                click("", 241, 65, 2),
                click("", 241, 47, 2),
                click("", 6, 30, 2),
            ),
            together(
                "queue newer full news: road reconstruction in Prutown",
                at_tile(click("", 320, 225, 4), 36, 26),
                click("", 42, 179, 4),
                click("", 340, 195, 4),
                click("", 424, 299, 4),
                click("", 272, 30, 2),
                click("", 6, 30, 2),
            ),
            click(
                "main toolbar: end the pause so the vehicle enters the depot", 10, 11
            ),
            pause("wait for Road Vehicle #17 to enter the depot", 280),
            click("main toolbar: pause once the vehicle is in the depot", 10, 11),
            at_tile(click("main view: open road depot", 320, 240), 45, 84),
            drag(
                "depot: sell Road Vehicle #17 so the newer road-rebuilding news follows",
                (28, 45),
                (316, 51),
                140,
            ),
            click("road-rebuilding newspaper: close by its close box", 117, 314),
        ),
        commands=(
            "CmdFoundTown",
            "CmdPause",
            "CmdTurnRoadVeh",
            "CmdSendVehicleToDepot",
            "CmdDoTownAction",
            "CmdSellVehicle",
        ),
        save=LATER_SAVE,
        files=CLEAR_CONSOLE,
        settings={
            "gui": {"show_finances": "false"},
            "news_display": {
                "advice": "full",
                "open": "full",
                "general": "full",
                "economy": "full",
                "arrival_player": "off",
                "accident": "off",
                "company_info": "off",
                "close": "off",
                "production_player": "off",
                "production_other": "off",
                "production_nobody": "off",
                "new_vehicles": "off",
                "acceptance": "off",
                "subsidies": "off",
            },
        },
        changes={
            "DATE": {0: {"pause_mode": 1}},
            "PATS": {
                0: {
                    **PAUSED_WORK,
                    "economy.found_town": 1,
                    # Crosses 2000-12-31 -> 2001-01-01 in DEM without Euro conversion or news.
                    "locale.currency": 8,
                }
            },
            "PLYR": {
                0: {
                    "money": 186_634_126,
                    "settings[0]/settings.engine_renew": 1,
                    "settings[0]/settings.engine_renew_money": 2_000_000,
                }
            },
            "VEHS": {12: {"roadveh[0]/common[0]/age": 5490 + 366}},
        },
    ),
    # Normal (Euro), Company (exclusive rights), Vehicle (new engine), Thin before and after
    # `coloured_news_year` (ShadeGrey vs ShadeDimmed), and display settings off/summarized/full.
    "gui-news-styles": Script(
        "32bpp-optimized",
        (
            found_town(400, 380),
            key("close the window for towns", "shift+delete"),
            click("main toolbar: end the pause", 10, 11),
            pause("thin before colour year slides in and 2002 begins", 70),
            click("main toolbar: pause on thin before colour year", 10, 11),
            key("close thin newspaper before colour year", "space"),
            click("main toolbar: end the pause for new vehicle and ticker", 10, 11),
            pause("vehicle new-engine newspaper slides in and ticker runs", 160),
            click("main toolbar: pause on vehicle newspaper", 10, 11),
            key("close vehicle newspaper", "space"),
            click("main toolbar: end the pause for euro", 10, 11),
            pause("normal euro newspaper slides in", 120),
            click("main toolbar: pause on euro newspaper", 10, 11),
            key("close euro newspaper", "space"),
            found_towns_on("found a town in 2002", (46, 14)),
            click("main toolbar: end the pause for thin after colour year", 10, 11),
            pause("thin after colour year slides in", 120),
            click("main toolbar: pause on thin after colour year", 10, 11),
            key("close thin newspaper after colour year", "space"),
            at_tile(click("main view: open the town", 320, 225), 46, 14),
            click("town: open the authority", 42, 179),
            click("authority: choose exclusive rights", 340, 225),
            click("authority: buy exclusive rights", 424, 299),
            click("main toolbar: end the pause for company newspaper", 10, 11),
            pause("company exclusive-rights newspaper slides in", 120),
            click("main toolbar: pause on company newspaper", 10, 11),
            key("close company newspaper", "space"),
            choose(
                "messages menu: open message history before NewGRF reload",
                (MENUS["messages"], 11),
                38,
            ),
            choose("settings menu: open NewGRF settings", (52, 11), 58),
            click("available: select Disable AirTaxi", 150, 290),
            click("available: add Disable AirTaxi", 158, 402),
            click("apply changes: open confirmation", 516, 408),
            click("confirmation: answer Yes to reload NewGRFs", 367, 275),
            click("NewGRF settings: close after reload", 78, 52),
        ),
        commands=("CmdFoundTown", "CmdPause", "CmdDoTownAction"),
        save=LATER_SAVE,
        files={
            **CLEAR_CONSOLE,
            "newgrf/disable-airtaxi.grf": newgrf_settings.DISABLE_AIRTAXI_GRF,
        },
        settings={
            "gui": {
                "coloured_news_year": 2002,
                "show_finances": "false",
                "scenario_developer": "true",
            },
            "news_display": {
                "open": "full",
                "economy": "full",
                "new_vehicles": "full",
                "general": "full",
                "advice": "summarized",
                "subsidies": "off",
                "arrival_player": "off",
                "accident": "off",
                "company_info": "off",
                "close": "off",
                "production_player": "off",
                "production_other": "off",
                "production_nobody": "off",
                "acceptance": "off",
            },
        },
        changed_by=news_styles_save,
    ),
    # Message history with more items than fit (wheel, scrollbar, resize, new item while scrolled,
    # click to open), last-message cycling past oldest to newest skipping off types, and delete all.
    "gui-news-history": Script(
        "32bpp-optimized",
        (
            found_towns_on(
                "found four towns (off)", (24, 14), (46, 14), (72, 14), (94, 22)
            ),
            together(
                "first town action: road reconstruction (full)",
                at_tile(click("", 320, 225, 4), 94, 22),
                click("", 42, 179, 4),
                click("", 340, 195, 4),
                click("", 424, 299, 4),
                key("", "shift+delete", 2),
            ),
            found_towns_on(
                "found four more towns (off)",
                (36, 26),
                (80, 32),
                (112, 32),
                (48, 38),
            ),
            together(
                "second town action: exclusive rights (full)",
                at_tile(click("", 320, 225, 4), 48, 38),
                click("", 42, 179, 4),
                click("", 340, 225, 4),
                click("", 424, 299, 4),
                key("", "shift+delete", 2),
            ),
            found_towns_on(
                "found three newest towns (off)", (98, 40), (68, 44), (36, 50)
            ),
            choose("messages menu: open message history", (MENUS["messages"], 11), 38),
            wheel("message history: scroll down by wheel", 193, 99, -2),
            drag("message history: drag the scrollbar down", (393, 75), (393, 125)),
            drag("message history: resize slightly larger", (393, 153), (470, 165)),
            click(
                "message history: open exclusive rights from scrolled list",
                193,
                58,
                140,
            ),
            together(
                "found a town while message history and forced newspaper are open",
                choose("", (MENUS["towns"], 11), 38, 4),
                click("", 543, 47, 2),
                at_tile(click("", 320, 240, 2), 84, 50),
                click("", 483, 30, 2),
            ),
            choose(
                "messages menu: show last message steps past insertion to road reconstruction",
                (MENUS["messages"], 11),
                28,
                140,
            ),
            choose(
                "messages menu: show last message wraps past oldest to exclusive rights",
                (MENUS["messages"], 11),
                28,
                140,
            ),
            choose(
                "messages menu: show last message steps to road reconstruction again",
                (MENUS["messages"], 11),
                28,
                140,
            ),
            choose(
                "messages menu: delete all messages with both windows open",
                (MENUS["messages"], 11),
                48,
            ),
        ),
        commands=("CmdFoundTown", "CmdDoTownAction"),
        save=LATER_SAVE,
        files=CLEAR_CONSOLE,
        settings={
            "gui": {"show_finances": "false"},
            "news_display": {
                "open": "off",
                "general": "full",
                "arrival_player": "off",
                "accident": "off",
                "company_info": "off",
                "close": "off",
                "economy": "off",
                "production_player": "off",
                "production_other": "off",
                "production_nobody": "off",
                "advice": "off",
                "new_vehicles": "off",
                "acceptance": "off",
                "subsidies": "off",
            },
        },
        changes={
            "DATE": {0: {"pause_mode": 1}},
            "PATS": {
                0: {
                    **PAUSED_WORK,
                    "economy.found_town": 1,
                    "difficulty.infinite_money": 1,
                }
            },
        },
    ),
    # Message history and a small renewal-failed message mirrored in Hebrew.
    "gui-news-right-to-left": Script(
        "32bpp-optimized",
        (
            click("main toolbar: end the pause", 630, 11),
            pause("wait for autorenew to fail", 650),
            click("main toolbar: pause", 630, 11),
            choose("messages menu: open message history", (32, 11), 38),
            click("small newspaper: close by close box", 453, 386),
            click("message history: reopen small message", 447, 46, 80),
        ),
        commands=("CmdPause",),
        save=LATER_SAVE,
        settings={
            "misc": {"language": "hebrew.lng"},
            "gui": {"show_finances": "false"},
            "news_display": {
                "advice": "full",
                "open": "full",
                "arrival_player": "off",
                "accident": "off",
                "company_info": "off",
                "close": "off",
                "economy": "full",
                "production_player": "off",
                "production_other": "off",
                "production_nobody": "off",
                "new_vehicles": "off",
                "acceptance": "off",
                "subsidies": "off",
                "general": "off",
            },
        },
        changes={
            # Crosses 2001-12-31 -> 2002-01-01 in CHF (non-converting) without Euro news.
            "DATE": {
                0: {
                    "date": 730846 + 365,
                    "economy_date": 730846 + 365,
                    "pause_mode": 1,
                }
            },
            "ENGN": {239: {"flags": 1}},
            "PATS": {0: {**PAUSED_WORK, "locale.currency": 6}},
            "PLYR": {
                0: {
                    "money": 100_000,
                    "settings[0]/settings.engine_renew": 1,
                }
            },
            "VEHS": {12: {"roadveh[0]/common[0]/age": 5490 + 366}},
        },
    ),
    "gui-transparency": Script(
        "32bpp-optimized",
        (
            key("open the transparency options", "ctrl+x"),
            *(options(f"transparency: {name}", name) for name in OPTIONS),
            options("transparency: every other one off", *[*OPTIONS][1::2]),
            *(
                click(f"invisibility: {name}", x, 142)
                for name, x in OPTIONS.items()
                if name != "loading"
            ),
            unseen(click("invisibility: loading has none", OPTIONS["loading"], 142)),
            *(options(f"lock {name}", name, ctrl=True) for name in OPTIONS),
            unseen(key("the key for all, with each locked", "x")),
            options("unlock all but the first two", *[*OPTIONS][2:], ctrl=True),
            key("the key for all: the others off", "x"),
            key("the key for all: the others as before", "x"),
            together(
                "each transparency by its key",
                *(key("", f"ctrl+{number}") for number in range(1, 10)),
            ),
            together(
                "each invisibility by its key",
                *(key("", f"ctrl+shift+{number}") for number in range(1, 9)),
            ),
        ),
    ),
    # The date at which a timetable starts, also one that no calendar has.
    "gui-set-date": Script(
        "32bpp-optimized",
        (
            together(
                "open the timetable of a lorry",
                *(key("", "shift+f2"), click("", 440, 75), click("", 6, 30)),
                click("", 241, 317, ctrl=True),
            ),
            *start_date(
                "31 February",
                click("date window: open the days", 189, 342),
                click("days: the last", 175, 327),
                click("date window: open the months", 270, 342),
                click("months: February", 257, 228),
                choose("date window: the second year", (351, 342), 187),
            ),
            *start_date(
                "the last year, for all that share the orders",
                choose("date window: the last year", (351, 342), 327),
                ctrl=True,
            ),
            click("timetable: ask for the start date once more", 325, 397),
            click("timetable: close it, and with it the date window", 19, 278),
        ),
        commands=("CmdSetTimetableStart",),
        settings={"gui": {"timetable_mode": "days"}},
        save=ROOT / "migration/saves/grok-159-001.sav",
        # Ten lorries share the orders of the first, which get a complete timetable: their waits
        # and their travels are no longer estimates.
        changes={"ORDL": {0: {"orders[0]/flags": 0x88, "orders[1]/flags": 0x88}}},
        changed_by=played_by(0),
    ),
    # The timetable window in Days mode: late and early arrivals, expected vs scheduled toggle,
    # wait/travel time and speed edits (single and Ctrl-bulk), autofill, reset lateness, shared
    # order list, child query closing, shared-order invalidations, and pinned remove-all.
    "gui-timetable": Script(
        "32bpp-optimized",
        (
            # 1. Capture late lorry (veh 3, +222 ticks) before any reset/clear/start, toggling Expected/Scheduled.
            together(
                "open the timetable of the first (late) lorry",
                *(key("", "shift+f2"), click("", 440, 75), click("", 6, 30)),
                click("", 241, 317, ctrl=True),
            ),
            click("late timetable: show scheduled times", 450, 411),
            click("late timetable: show expected times again", 450, 411),
            # 2. Capture early lorry (veh 7, -222 ticks) before any reset/clear/start, toggling Expected/Scheduled.
            together(
                "close late lorry and open early lorry's timetable",
                *(click("", 6, 264), key("", "shift+f2"), click("", 440, 219)),
                *(click("", 6, 30), click("", 241, 317, ctrl=True)),
            ),
            click("early timetable: show scheduled times", 450, 411),
            click("early timetable: show expected times again", 450, 411),
            # 2b. Capture loading lorry (veh 8, OT_LOADING with non-stop bits, -222 ticks) to cover
            # BuildArrivalDepartureList's loading branch (!travelling suppresses green early arrival).
            together(
                "close early lorry and open loading lorry's timetable",
                *(
                    click("", 6, 264),
                    key("", "shift+f2"),
                    wheel("", 440, 150, -1),
                    click("", 440, 219),
                ),
                *(click("", 6, 30), click("", 241, 317, ctrl=True)),
            ),
            # 3. Reopen first lorry's timetable and exercise wait-row controls (speed buttons stay disabled).
            together(
                "close loading lorry and reopen first lorry's timetable",
                *(click("", 6, 264), key("", "shift+f2"), click("", 440, 75)),
                *(click("", 6, 30), click("", 241, 317, ctrl=True)),
            ),
            click("timetable: select station 0 wait row", 100, 293),
            unseen(
                click("timetable: change speed stays disabled on wait row", 200, 397)
            ),
            unseen(
                click("timetable: clear speed stays disabled on wait row", 200, 411)
            ),
            together(
                "timetable: set wait time to 5 days",
                *(
                    click("", 75, 397),
                    key("", "backspace"),
                    text("", "5"),
                    key("", "return"),
                ),
            ),
            # AcceptUnchanged query: submitting the prefilled wait time without editing still posts CmdChangeTimetable.
            together(
                "wait query: submit prefilled value unchanged",
                click("", 75, 397),
                key("", "return"),
            ),
            together(
                "timetable: Ctrl+set wait time to 3 days for all orders",
                click("", 75, 397, ctrl=True),
                *(key("", "backspace"), text("", "3"), key("", "return")),
            ),
            click("timetable: clear wait time", 75, 411),
            click("timetable: Ctrl+clear wait time for all orders", 75, 411, ctrl=True),
            # 4. Select travel row (row 1) and exercise time + speed (single and Ctrl-bulk),
            # non-AcceptUnchanged submission, and 64-bit parsing (4294967296 -> u32 wrap to 0).
            click("timetable: select travel row 1", 100, 303),
            together(
                "timetable: set travel time to 10 days",
                click("", 75, 397),
                *(
                    key("", "backspace"),
                    key("", "backspace"),
                    text("", "10"),
                    key("", "return"),
                ),
            ),
            together(
                "timetable: set max speed to 40",
                *(click("", 200, 397), text("", "40"), key("", "return")),
            ),
            click("timetable: reopen speed query to verify prefilled speed", 200, 397),
            # Non-AcceptUnchanged query: pressing Return without editing closes without sending a command.
            key("speed query: submit prefilled value unchanged", "return"),
            # 64-bit parsing vs 32-bit clamping: 4294967296 (2^32) parses as u64 and narrows to 0 as u32.
            together(
                "timetable: submit 4294967296 to distinguish 64-bit parse from 32-bit clamp",
                click("", 200, 397),
                *(
                    key("", "backspace"),
                    key("", "backspace"),
                    text("", "4294967296"),
                    key("", "return"),
                ),
            ),
            together(
                "timetable: Ctrl+set max speed to 50 for all orders",
                click("", 200, 397, ctrl=True),
                *(
                    key("", "backspace"),
                    key("", "backspace"),
                    text("", "50"),
                    key("", "return"),
                ),
            ),
            click("timetable: clear max speed", 200, 411),
            click(
                "timetable: Ctrl+clear max speed for all orders", 200, 411, ctrl=True
            ),
            # 5. Reset Lateness (normal + Ctrl) BEFORE Autofill clears TimetableStarted; then Autofill & Shared Order List.
            click("timetable: reset lateness", 325, 411),
            click(
                "timetable: Ctrl+reset lateness for shared vehicles",
                325,
                411,
                ctrl=True,
            ),
            click("timetable: enable autofill", 450, 397),
            click("timetable: Ctrl+toggle autofill", 450, 397, ctrl=True),
            click("timetable: open shared order vehicle list", 520, 397),
            click("shared order list: close it", 271, 32),
            # 6. Child query interactions: click another row, click same row (deselect), close with child open.
            click("timetable: open wait query on row 1", 75, 397),
            click("timetable: click row 0 while child query open", 100, 293),
            click("timetable: click row 0 again to deselect", 100, 293),
            click("timetable: select row 3 (order 0 travel row)", 100, 323),
            click("timetable: open query then close timetable", 75, 397),
            click("timetable: close with child query open", 19, 278),
            # 7. Shared-order invalidations via second lorry (veh 7) while first lorry's timetable is open on row 3.
            together(
                "reopen first lorry timetable, select order 0 travel row",
                click("", 241, 317, ctrl=True),
                click("", 100, 323),
            ),
            together(
                "open fifth lorry's orders window at top for shared-order edits",
                *(key("", "shift+f2"), click("", 440, 219), click("", 6, 30)),
                click("", 254, 97),
            ),
            # Insert a nearest-depot order in fifth lorry's orders: wraps order-0 travel selection in first lorry's timetable!
            choose("fifth lorry orders: insert nearest depot order", (478, 147), 172),
            # Move the inserted depot order (order 2) onto order 0: shifts selection in first lorry's timetable.
            drag("fifth lorry orders: move order 2 to order 0", (100, 93), (100, 73)),
            # Select row 0 and open a child query on first lorry's timetable, then delete order 0 via fifth lorry's orders
            # so OnInvalidateData closes the child query and resets sel_index to -1.
            together(
                "first lorry timetable: select row 0 and open child query",
                click("", 100, 293),
                click("", 75, 397),
            ),
            together(
                "fifth lorry orders: delete order 0 (closes first timetable's child query)",
                click("", 100, 73),
                click("", 255, 147),
            ),
            # Close fifth lorry's orders and vehicle windows.
            together(
                "close fifth lorry windows",
                click("", 32, 58),
                click("", 19, 44),
            ),
            # 8. Pin (sticky) first lorry's timetable, open first lorry's OWN orders window via
            # WID_VT_ORDER_VIEW (sticky preserves timetable across CloseWindowById(..., false)),
            # move orders up, select row 0 with a child query open in timetable, and stop sharing
            # so VIWD_REMOVE_ALL_ORDERS hits this lorry's open timetable directly.
            together(
                "pin first timetable and open same lorry's orders (sticky keeps timetable)",
                click("", 520, 278),
                click("", 456, 278),
                drag("", (200, 278), (200, 58)),
            ),
            together(
                "first timetable: select row 0 and open child query",
                click("", 100, 293),
                click("", 75, 397),
            ),
            together(
                "first lorry orders: select End of Shared Orders and stop sharing (VIWD_REMOVE_ALL_ORDERS)",
                click("", 100, 93),
                click("", 242, 147),
            ),
            # 9. Close orders, unpin timetable, switch to orders via WID_VT_ORDER_VIEW, then back via ShowTimetableWindow.
            click("first lorry orders: close them", 19, 58),
            click("first timetable: unpin sticky box", 520, 278),
            click("first timetable: switch to orders view", 456, 278),
            click("first orders: switch back to timetable view", 418, 278),
        ),
        commands=(
            "CmdChangeTimetable",
            "CmdBulkChangeTimetable",
            "CmdSetVehicleOnTime",
            "CmdAutofillTimetable",
            "CmdInsertOrder",
            "CmdMoveOrder",
            "CmdDeleteOrder",
            "CmdCloneOrder",
        ),
        settings={"gui": {"timetable_mode": 0, "timetable_arrival_departure": "true"}},
        save=ROOT / "migration/saves/grok-159-001.sav",
        changes={
            "ORDL": {0: {"orders[0]/flags": 0x88, "orders[1]/flags": 0x88}},
            "VEHS": {
                3: {"roadveh[0]/common[0]/lateness_counter": 222},
                7: {"roadveh[0]/common[0]/lateness_counter": -222},
                8: {
                    "roadveh[0]/common[0]/current_order.type": 0xC3,
                    "roadveh[0]/common[0]/lateness_counter": -222,
                },
            },
        },
        changed_by=played_by(0),
    ),
    # The timetable window under wallclock units (constructor forces Seconds mode), start countdown
    # repainted by WindowTickTimer, hiding arrival/departure via VIWD_MODIFY_ORDERS and reopening
    # fresh with it off, and closing the window past another full tick period.
    "gui-timetable-seconds": Script(
        "32bpp-optimized",
        (
            together(
                "open the timetable of the early lorry under wallclock units",
                *(key("", "shift+f2"), click("", 440, 219), click("", 6, 30)),
                click("", 241, 317, ctrl=True),
            ),
            together(
                "timetable: set start in 10 seconds",
                *(click("", 301, 397), text("", "10"), key("", "return")),
            ),
            together(
                "timetable: Ctrl+set start in 20 seconds for all shared vehicles",
                *(click("", 301, 397, ctrl=True), text("", "20"), key("", "return")),
            ),
            # Switch to solo Road Vehicle #2 (veh 4, unshared ORDL[1], current_order_time=12) and
            # shade its vehicle view so neither shared-order arrivals nor the vehicle viewport dirty
            # the timetable while unpaused, strictly isolating WindowTickTimer's redraw_interval.
            together(
                "switch to solo lorry #2, set start in 20s, and shade its vehicle view",
                *(click("", 6, 264), key("", "shift+f2"), click("", 440, 111)),
                *(click("", 6, 30), click("", 241, 317, ctrl=True)),
                *(click("", 301, 397), text("", "20"), key("", "return")),
                click("", 213, 264),
            ),
            # Unpause past TICKS_PER_SECOND (37) ticks so WindowTickTimer repaints relative seconds.
            click(
                "main toolbar: unpause for >37 ticks so redraw_interval fires",
                10,
                11,
                70,
            ),
            click("main toolbar: pause again", 10, 11),
            # Hide arrival/departure panel via VIWD_MODIFY_ORDERS, then close and reopen fresh with it off.
            by_console(
                "hide arrival/departure panel via setting",
                "setting gui.timetable_arrival_departure false",
            ),
            click("timetable: close it with arrival/departure off", 19, 278),
            together(
                "unshade lorry window and reopen timetable fresh with arrival/departure off",
                click("", 213, 264),
                click("", 241, 317, ctrl=True),
            ),
            # Close timetable, let it delete, and run past another full period (>37 ticks) to test Drop.
            click("timetable: close it to unregister WindowTickTimer", 19, 278),
            click("main toolbar: unpause past another full tick period", 10, 11, 70),
            click("main toolbar: pause at end", 10, 11),
        ),
        commands=("CmdSetTimetableStart",),
        settings={"gui": {"timetable_mode": 0, "timetable_arrival_departure": "true"}},
        save=ROOT / "migration/saves/grok-159-001.sav",
        files=CLEAR_CONSOLE,
        changes={
            "PATS": {0: {"economy.timekeeping_units": 1}},
            "ORDL": {0: {"orders[0]/flags": 0x88, "orders[1]/flags": 0x88}},
            "VEHS": {
                7: {"roadveh[0]/common[0]/lateness_counter": -222},
            },
        },
        changed_by=played_by(0),
    ),
    # Long order list (>8 orders), all DrawOrderString variants (station valid/unusable, load/unload,
    # refit, non-stop, train stop location, depot specific/nearest/hangar/service/halt/refit/unbunch,
    # waypoint normal/non-stop, conditional unconditional/max-speed/bool/numeric with wait, implicit,
    # dummy), short-range aircraft out-of-range check, and Ticks timetable mode.
    "gui-timetable-orders": Script(
        "32bpp-optimized",
        (
            # 1. Ship 5 (veh 70, 14 orders): wheel, scrollbar drag, resize down & up, then switch to Orders.
            together(
                "open ship 5's timetable (14 orders, Ticks mode)",
                *(key("", "shift+f3"), wheel("", 480, 150, -1), click("", 480, 224)),
                *(click("", 6, 30), click("", 241, 329, ctrl=True)),
            ),
            wheel("ship timetable: scroll down with wheel", 200, 330, -4),
            drag("ship timetable: drag scrollbar to bottom", (520, 335), (520, 370)),
            drag("ship timetable: move up for room to resize", (200, 290), (200, 50)),
            drag("ship timetable: resize larger", (520, 184), (620, 324)),
            drag("ship timetable: resize smaller", (620, 324), (520, 184)),
            click("ship timetable: switch to orders view", 456, 50),
            wheel("ship orders: scroll to middle orders (7..12)", 200, 330, -6),
            wheel(
                "ship orders: scroll to last orders (implicit + dummy)", 200, 330, -4
            ),
            key("close ship windows", "shift+delete"),
            # 2. Train 1 (veh 5): non-stop and non-default train stop_location.
            together(
                "open train 1's orders (non-stop + stop location)",
                *(key("", "shift+f1"), click("", 480, 80), click("", 6, 30)),
                click("", 241, 335),
            ),
            click("train 1 orders: switch to timetable view", 418, 278),
            key("close train windows", "shift+delete"),
            # 3. Aircraft 4 (veh 44, nearest hangar) and Aircraft 12 (veh 7, engine 235 range 80 < 122.6).
            together(
                "open aircraft 4's orders (nearest hangar) and switch to timetable",
                *(key("", "shift+f4"), click("", 480, 224), click("", 6, 30)),
                click("", 241, 329),
            ),
            click("aircraft 4 orders: switch to timetable view", 418, 290),
            key("close aircraft 4 windows", "shift+delete"),
            together(
                "open aircraft 12's orders (short range 80 -> out of range)",
                *(key("", "shift+f4"), wheel("", 480, 150, -8), click("", 480, 224)),
                *(click("", 6, 30), click("", 241, 329)),
            ),
            click("aircraft 12 orders: switch to timetable view", 418, 290),
            click("aircraft 12 timetable: select travel row 1", 100, 315),
            unseen(
                click("aircraft 12 timetable: change speed stays disabled", 200, 409)
            ),
            unseen(
                click("aircraft 12 timetable: clear speed stays disabled", 200, 423)
            ),
            together(
                "aircraft 12 timetable: set travel time to 150 ticks",
                *(
                    click("", 75, 409),
                    key("", "backspace"),
                    key("", "backspace"),
                    key("", "backspace"),
                    key("", "backspace"),
                ),
                *(text("", "150"), key("", "return")),
            ),
        ),
        commands=("CmdChangeTimetable",),
        settings={
            "gui": {
                "timetable_mode": 2,
                "timetable_arrival_departure": "true",
                "stop_location": 2,
            }
        },
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        files=CLEAR_CONSOLE,
        changes={
            **PAUSED,
            "ORDL": {
                16: {
                    # 0: valid dock 0, FullLoad (0x20) + wait/travel timetabled (0x88)
                    "orders[0]/type": 1,
                    "orders[0]/flags": 0xA8,
                    "orders[0]/dest": 0,
                    "orders[0]/refit_cargo": 254,
                    "orders[0]/wait_time": 74,
                    "orders[0]/travel_time": 222,
                    "orders[0]/max_speed": 65535,
                    # 1: unusable truck station 4, Unload (1) + auto-refit (253), estimated times + speed
                    "orders[1]/type": 1,
                    "orders[1]/flags": 0x01,
                    "orders[1]/dest": 4,
                    "orders[1]/refit_cargo": 253,
                    "orders[1]/wait_time": 111,
                    "orders[1]/travel_time": 333,
                    "orders[1]/max_speed": 20,
                    # 2: valid dock 1, Transfer (2) + NoLoad (0x40) + travel timetabled (0x80) + speed
                    "orders[2]/type": 1,
                    "orders[2]/flags": 0xC2,
                    "orders[2]/dest": 1,
                    "orders[2]/refit_cargo": 254,
                    "orders[2]/wait_time": 0,
                    "orders[2]/travel_time": 148,
                    "orders[2]/max_speed": 16,
                    # 3: valid dock 0, NoUnload (4) + FullLoadAny (0x30) + refit cargo 0, speed only
                    "orders[3]/type": 1,
                    "orders[3]/flags": 0x34,
                    "orders[3]/dest": 0,
                    "orders[3]/refit_cargo": 0,
                    "orders[3]/wait_time": 0,
                    "orders[3]/travel_time": 0,
                    "orders[3]/max_speed": 24,
                    # 4: specific depot 0, Service (1) + PartOfOrders (2) + Unbunch (0x20)
                    "orders[4]/type": 2,
                    "orders[4]/flags": 0x23,
                    "orders[4]/dest": 0,
                    "orders[4]/refit_cargo": 254,
                    "orders[4]/wait_time": 0,
                    "orders[4]/travel_time": 100,
                    "orders[4]/max_speed": 65535,
                    # 5: nearest depot (0x10) + Halt (0x08) + PartOfOrders (2) + refit cargo 0
                    "orders[5]/type": 2,
                    "orders[5]/flags": 0x1A,
                    "orders[5]/dest": 0,
                    "orders[5]/refit_cargo": 0,
                    "orders[5]/wait_time": 0,
                    "orders[5]/travel_time": 0,
                    "orders[5]/max_speed": 65535,
                    # 6: specific depot 0, PartOfOrders (2) + refit cargo 0 (without Halt)
                    "orders[6]/type": 2,
                    "orders[6]/flags": 0x02,
                    "orders[6]/dest": 0,
                    "orders[6]/refit_cargo": 0,
                    "orders[6]/wait_time": 0,
                    "orders[6]/travel_time": 0,
                    "orders[6]/max_speed": 65535,
                    # 7: normal waypoint 43
                    "orders[7]/type": 6,
                    "orders[7]/flags": 0,
                    "orders[7]/dest": 43,
                    "orders[7]/refit_cargo": 254,
                    "orders[7]/wait_time": 0,
                    "orders[7]/travel_time": 0,
                    "orders[7]/max_speed": 65535,
                    # 8: non-stop waypoint 44
                    "orders[8]/type": 6 | 0x40,
                    "orders[8]/flags": 0,
                    "orders[8]/dest": 44,
                    "orders[8]/refit_cargo": 254,
                    "orders[8]/wait_time": 0,
                    "orders[8]/travel_time": 0,
                    "orders[8]/max_speed": 65535,
                    # 9: conditional Unconditionally (var=5), skip to order 0, timetabled wait
                    "orders[9]/type": 7,
                    "orders[9]/flags": 0,
                    "orders[9]/dest": 5 << 11,
                    "orders[9]/refit_cargo": 254,
                    "orders[9]/wait_time": 74,
                    "orders[9]/travel_time": 0,
                    "orders[9]/max_speed": 65535,
                    # 10: conditional MaxSpeed (var=2) == 20, skip to order 1
                    "orders[10]/type": 7,
                    "orders[10]/flags": 1,
                    "orders[10]/dest": (2 << 11) | 20,
                    "orders[10]/refit_cargo": 254,
                    "orders[10]/wait_time": 0,
                    "orders[10]/travel_time": 0,
                    "orders[10]/max_speed": 65535,
                    # 11: conditional RequiresService (var=4) IsTrue (occ=6), skip to order 2
                    "orders[11]/type": 7 | (6 << 5),
                    "orders[11]/flags": 2,
                    "orders[11]/dest": 4 << 11,
                    "orders[11]/refit_cargo": 254,
                    "orders[11]/wait_time": 0,
                    "orders[11]/travel_time": 0,
                    "orders[11]/max_speed": 65535,
                    # 12: implicit order at dock 0
                    "orders[12]/type": 8,
                    "orders[12]/flags": 0,
                    "orders[12]/dest": 0,
                    "orders[12]/refit_cargo": 254,
                    "orders[12]/wait_time": 0,
                    "orders[12]/travel_time": 0,
                    "orders[12]/max_speed": 65535,
                    # 13: dummy order
                    "orders[13]/type": 5,
                    "orders[13]/flags": 0,
                    "orders[13]/dest": 0,
                    "orders[13]/refit_cargo": 254,
                    "orders[13]/wait_time": 0,
                    "orders[13]/travel_time": 0,
                    "orders[13]/max_speed": 65535,
                },
                # Train 1 (veh 5, orders_ref=4 -> ORDL[3]): non-stop + NearEnd stop location, and via + Middle
                3: {
                    "orders[0]/type": 1 | 0x40 | (0 << 4),
                    "orders[0]/flags": 0x00,
                    "orders[1]/type": 1 | 0x80 | (1 << 4),
                    "orders[1]/flags": 0x00,
                },
                # Aircraft 4 (veh 44): order 2 = nearest hangar + service
                27: {
                    "orders[2]/type": 2,
                    "orders[2]/flags": 0x13,
                    "orders[2]/dest": 0,
                    "orders[2]/refit_cargo": 254,
                    "orders[2]/wait_time": 0,
                },
            },
            "VEHS": {
                # Ship 5: TimetableStarted, real=0, implicit=12, lateness=50 (< DAY_TICKS, > 0)
                70: {
                    "ship[0]/common[0]/vehicle_flags": 8,
                    "ship[0]/common[0]/cur_real_order_index": 0,
                    "ship[0]/common[0]/cur_implicit_order_index": 12,
                    "ship[0]/common[0]/lateness_counter": 50,
                },
            },
        },
    ),
    # Right-to-left layout for Timetable and Orders windows (with active real + implicit orders
    # showing mirrored arrow sprites, order-index alignment, and travel strings) plus a competitor
    # vehicle whose timetable disables all eight editing buttons.
    "gui-timetable-right-to-left": Script(
        "32bpp-optimized",
        (
            together(
                "open company 0 train 1's timetable in RTL",
                *(key("", "shift+f1"), click("", 160, 80), click("", 633, 30)),
                click("", 11, 335, ctrl=True),
            ),
            click("train 1: switch to orders view in RTL", 69, 278),
            key("close train windows", "shift+delete"),
            click("main toolbar: open the road vehicles menu", 293, 11),
            click("road vehicles menu: open those of a competitor", 250, 38),
            click("competitor lorries: open the first", 560, 80),
            click("competitor lorry: open its timetable", 41, 83, ctrl=True),
            click(
                "competitor timetable: select row 0 (all edit buttons disabled)",
                400,
                70,
            ),
        ),
        settings={
            "misc": {"language": "hebrew.lng"},
            "gui": {"timetable_mode": 0, "timetable_arrival_departure": "true"},
        },
        save=ROOT / "migration/saves/community-arctic-1970.sav",
        files=CLEAR_CONSOLE,
        changes={
            "ORDL": {
                16: {
                    "orders[1]/type": 8,
                    "orders[1]/flags": 0,
                }
            },
            "VEHS": {
                39: {
                    "train[0]/common[0]/cur_real_order_index": 0,
                    "train[0]/common[0]/cur_implicit_order_index": 1,
                }
            },
        },
        changed_by=played_by(0),
    ),
    # Ground-vehicle orders window (_orders_train_desc): auto-refit, load/unload/non-stop
    # buttons & dropdowns, GetOrderCmdFromTile (station, depot, rail waypoint, invalid tile),
    # depot actions, conditional orders & clamping, drag/drop, skip, quick_goto, and all 11 hotkeys.
    "gui-orders": Script(
        "32bpp-optimized",
        (
            # Build a rail waypoint on straight rail (89, 96) first.
            together(
                "rail toolbar: build a rail waypoint at (89, 96)",
                key("", "a"),
                key("", "8"),
                at_tile(click("", 320, 240), 89, 96),
                key("", "shift+delete"),
            ),
            # Open Train 3 (veh 37, auto-refittable wagon 39 of type 35, 2 station orders:
            # quick_goto does NOT activate OPOS_GOTO when >= 2 station orders exist).
            together(
                "open Train 3 orders (2 station orders: quick_goto stays inactive)",
                key("", "shift+f1"),
                click("", 480, 115),
                click("", 6, 30),
                click("", 241, 335),
            ),
            # Select order 1 (station with FullLoadAny -> refit dropdown enabled).
            click("orders: select station order 1", 150, 303),
            # Exercise WID_O_REFIT_DROPDOWN before setting NoLoad or Via:
            # item 1 (CARGO_AUTO_REFIT), then Ctrl+click (CARGO_NO_REFIT).
            choose(
                "orders: set auto-refit to available cargo (item 1)",
                (469, 354),
                377,
            ),
            click("orders: Ctrl+click refit to cancel refitting", 410, 354, ctrl=True),
            # Exercise WID_O_NON_STOP button + dropdown (Go Via disables load/unload/refit,
            # then back to Non-stop to).
            click("orders: toggle non-stop button half", 60, 354),
            choose("orders: set Go via (station mask 0)", (122, 354), 387),
            choose("orders: restore Go non-stop to", (122, 354), 377),
            # Exercise WID_O_FULL_LOAD button + dropdown (NoLoad disables refit).
            click("orders: toggle full load button half", 175, 354),
            choose("orders: set No loading via dropdown", (237, 354), 397),
            # Exercise WID_O_UNLOAD button + dropdown (Unload & Transfer each post second MOF_LOAD=NoLoad).
            choose(
                "orders: set Transfer (also posts MOF_LOAD=NoLoad)", (353, 354), 387
            ),
            choose("orders: set No unloading", (353, 354), 397),
            click(
                "orders: toggle unload button half (posts MOF_LOAD=NoLoad)", 290, 354
            ),
            # Both station orders now have NoLoad (no Full Load), so Unbunch depot is legal.
            # Activate OPOS_GOTO via WID_O_GOTO button half and exercise GetOrderCmdFromTile.
            click("orders: start Go To via button half", 390, 367),
            unseen(
                at_tile(
                    click("orders: Go To invalid grass tile (Order::Free)", 320, 240),
                    80,
                    96,
                )
            ),
            at_tile(click("orders: Go To train depot (88, 98)", 320, 240), 88, 98),
            at_tile(
                click("orders: Ctrl+Go To train depot (Unbunch)", 320, 240, ctrl=True),
                88,
                98,
            ),
            at_tile(click("orders: Go To rail waypoint (89, 96)", 320, 240), 89, 96),
            at_tile(
                click(
                    "orders: Ctrl+Go To rail waypoint (toggle non-stop)",
                    320,
                    240,
                    ctrl=True,
                ),
                89,
                96,
            ),
            # Cancel OPOS_GOTO by clicking WID_O_GOTO button half again.
            click("orders: cancel Go To via button half", 390, 367),
            # Select depot order (order 1 was selected, inserted before it -> check rows:
            # 0: st, 1: depot, 2: depot unbunch, 3: wayp, 4: wayp, 5: st).
            # Select rail waypoint order (row 3) and open WID_O_NON_STOP dropdown (mask 3).
            click("orders: select rail waypoint order", 150, 323),
            choose("orders: waypoint non-stop dropdown (mask 3)", (122, 354), 367),
            # Delete the Ctrl-inserted Unbunch depot order (row 2) first so we can exercise
            # WID_O_DEPOT_ACTION Unbunch on the remaining depot order (row 1) via MOF_DEPOT_ACTION.
            together(
                "orders: delete Ctrl-inserted Unbunch depot order",
                click("", 150, 313),
                click("", 242, 367),
            ),
            # Select depot order (row 1): open WID_O_NON_STOP dropdown (mask 12), then cycle all
            # four WID_O_DEPOT_ACTION entries (Service, Stop/Halt, Unbunch, Always Go).
            click("orders: select depot order", 150, 303),
            choose("orders: depot non-stop dropdown (mask 12)", (122, 354), 367),
            choose("orders: depot action Service (disables Refit)", (353, 354), 377),
            choose("orders: depot action Stop (disables Refit)", (353, 354), 387),
            choose("orders: depot action Unbunch (MOF_DEPOT_ACTION)", (353, 354), 397),
            choose(
                "orders: depot action Always Go (clears Unbunch, enables Refit)",
                (353, 354),
                367,
            ),
            # Select row 2 so the conditional order inserts at row 2 (y=313).
            click("orders: select row 2 before inserting conditional", 150, 313),
            # Insert conditional order via WID_O_GOTO dropdown index 2 (OPOS_CONDITIONAL).
            choose("orders: choose Conditional from Go To dropdown", (467, 367), 401),
            click("orders: pick jump target row 0 for conditional", 150, 293),
            # Select the inserted conditional order (at row 2, y=313) and test variable/comparator/value.
            click("orders: select conditional order", 150, 313),
            choose("orders: conditional variable MaxSpeed", (90, 354), 397),
            together(
                "orders: set MaxSpeed conditional value to 100 (ConvertDisplaySpeedToSpeed)",
                click("", 398, 354),
                key("", "backspace"),
                text("", "100"),
                key("", "return"),
            ),
            choose("orders: conditional variable LoadPercentage", (90, 354), 367),
            together(
                "orders: set LoadPercentage to 150 (clamps to 100)",
                click("", 398, 354),
                key("", "backspace"),
                key("", "backspace"),
                key("", "backspace"),
                text("", "150"),
                key("", "return"),
            ),
            choose("orders: conditional variable Age", (90, 354), 407),
            together(
                "orders: set Age to 3000 (clamps to 2047)",
                click("", 398, 354),
                key("", "backspace"),
                key("", "backspace"),
                key("", "backspace"),
                text("", "3000"),
                key("", "return"),
            ),
            choose("orders: conditional comparator != (mask 0xC0)", (244, 354), 377),
            choose("orders: conditional variable RequiresService", (90, 354), 427),
            choose(
                "orders: conditional comparator IsFalse (mask 0x3F)", (244, 354), 377
            ),
            choose("orders: conditional variable Unconditionally", (90, 354), 437),
            # Double-click train station order (row 0) to cycle stop_location, then Ctrl+click
            # row 0 (scrolls main view to Order::GetLocation without changing selection).
            double_click(
                "orders: double-click station order 0 (stop location)", 150, 293
            ),
            click(
                "orders: Ctrl+click order 0 (scroll without deselecting)",
                150,
                293,
                ctrl=True,
            ),
            # Drag & drop: drag row 1 (depot) over row 3 (order_over highlight) and drop (CmdMoveOrder),
            # then drag row 2 onto WID_O_DELETE.
            drag(
                "orders: drag order 1 over list and drop onto row 3 (CmdMoveOrder)",
                (150, 303),
                (150, 323),
            ),
            drag("orders: drag order 2 onto Delete button", (150, 313), (242, 367)),
            # WID_O_SKIP normal and Ctrl+click (skip to selected order).
            click("orders: skip current order", 89, 367),
            together(
                "orders: select row 3 and Ctrl+skip to it",
                click("", 150, 323),
                click("", 89, 367, ctrl=True),
            ),
            # All 11 hotkeys (D, F, G, H, J, K + 1..5 bound in hotkeys.cfg).
            together(
                "orders: exercise all 11 hotkeys",
                click("", 150, 333),  # select station order 4 (row 4)
                key("", "h"),  # OHK_NONSTOP
                key("", "j"),  # OHK_FULLLOAD
                key("", "5"),  # OHK_NO_LOAD
                key("", "k"),  # OHK_UNLOAD
                key("", "3"),  # OHK_TRANSFER
                key("", "4"),  # OHK_NO_UNLOAD
                key("", "d"),  # OHK_SKIP
                key("", "1"),  # OHK_NEAREST_DEPOT (inserts before row 4)
                click("", 150, 333),  # select inserted depot order
                key("", "2"),  # OHK_ALWAYS_SERVICE
                key("", "f"),  # OHK_DELETE
                key("", "g"),  # OHK_GOTO
                key("", "escape"),
            ),
            # Delete all orders via End of Orders (row 5 after 5 orders) + Delete, close & reopen
            # orders to test quick_goto auto-activating OPOS_GOTO (< 2 station orders), then click
            # station normal + Ctrl (FullLoadAny).
            together(
                "orders: delete all orders and reopen to verify quick_goto activates",
                click("", 150, 343),  # End of Orders (row 5)
                click("", 242, 367),  # Delete all
                click("", 19, 278),  # close orders
                click("", 241, 335),  # reopen orders -> quick_goto activates OPOS_GOTO
            ),
            at_tile(
                click("orders: quick_goto click station (84, 102)", 320, 240), 84, 102
            ),
            at_tile(
                click(
                    "orders: quick_goto Ctrl+click station (FullLoadAny)",
                    320,
                    240,
                    ctrl=True,
                ),
                84,
                102,
            ),
        ),
        (
            "CmdInsertOrder",
            "CmdModifyOrder",
            "CmdMoveOrder",
            "CmdDeleteOrder",
            "CmdSkipToOrder",
            "CmdOrderRefit",
            "CmdBuildRailWaypoint",
        ),
        save=newgrf_drawing.SAVE,
        newgrf_lookups=True,
        changes={"PATS": {0: {**PAUSED["PATS"][0], "locale.units_velocity": 1}}},
        settings={"gui": {"quick_goto": "true", "new_nonstop": "true"}},
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": (
                "[order]\n"
                "nearest_depot = 1\n"
                "always_service = 2\n"
                "transfer = 3\n"
                "no_unload = 4\n"
                "no_load = 5\n"
            ),
        },
    ),
    # Non-ground orders (_orders_desc) for aircraft & ships, road waypoint orders, and
    # VIWD_CONSIST_CHANGED refreshing depot refit availability.
    "gui-orders-types": Script(
        "32bpp-optimized",
        (
            # 1. Aircraft (_orders_desc): nearest hangar dropdown, airport, hangar, conditional.
            together(
                "open Aircraft 1 orders (_orders_desc)",
                key("", "shift+f4"),
                click("", 480, 80),
                click("", 6, 30),
                click("", 241, 335),
            ),
            choose(
                "aircraft orders: insert nearest hangar (dropdown item 1)",
                (467, 379),
                398,
            ),
            click("aircraft orders: start Go To", 390, 379),
            at_tile(click("aircraft orders: click airport (48, 91)", 320, 240), 48, 91),
            click("aircraft orders: start Go To for hangar", 390, 379),
            at_tile(
                click(
                    "aircraft orders: click hangar (52, 91) -> GetDepotDestinationIndex",
                    320,
                    240,
                ),
                52,
                91,
            ),
            choose("aircraft orders: insert conditional order", (467, 379), 408),
            click("aircraft orders: jump target row 0", 150, 305),
            # Cycle station (DP_ROW_LOAD), depot (DP_ROW_DEPOT + depot action), conditional (DP_ROW_CONDITIONAL).
            click("aircraft orders: select station order (DP_ROW_LOAD)", 150, 305),
            click(
                "aircraft orders: select nearest hangar order (DP_ROW_DEPOT)", 150, 325
            ),
            move(
                "aircraft orders: hover hangar action for aircraft tooltip",
                380,
                366,
                25,
            ),
            choose("aircraft orders: change hangar depot action", (469, 366), 379),
            click(
                "aircraft orders: select conditional order (DP_ROW_CONDITIONAL)",
                150,
                355,
            ),
            key("close aircraft windows", "shift+delete"),
            # 2. Ship (_orders_desc): buoy (no ownership), dock, ship depot.
            together(
                "open Ship 1 orders",
                key("", "shift+f3"),
                click("", 480, 80),
                click("", 6, 30),
                click("", 241, 335),
            ),
            click("ship orders: start Go To for buoy", 390, 379),
            at_tile(click("ship orders: click buoy (31, 102)", 320, 240), 31, 102),
            click("ship orders: start Go To for dock", 390, 379),
            at_tile(click("ship orders: click dock (20, 110)", 320, 240), 20, 110),
            click("ship orders: start Go To for ship depot", 390, 379),
            at_tile(
                click("ship orders: click ship depot (23, 108)", 320, 240), 23, 108
            ),
            key("close ship windows", "shift+delete"),
            # 3. Road vehicle + road waypoint (normal + Ctrl).
            together(
                "road toolbar: build road waypoint at (104, 8)",
                choose("", (475, 11), 30),
                key("", "9"),
                at_tile(click("", 320, 240), 104, 8),
                key("", "shift+delete"),
            ),
            together(
                "open first road vehicle orders",
                key("", "shift+f2"),
                click("", 480, 80),
                click("", 6, 30),
                click("", 241, 317),
            ),
            click("road orders: start Go To for road waypoint", 390, 367),
            at_tile(
                click("road orders: click road waypoint (104, 8)", 320, 240), 104, 8
            ),
            click("road orders: start Go To for Ctrl road waypoint", 390, 367),
            at_tile(
                click(
                    "road orders: Ctrl+click road waypoint (104, 8)",
                    320,
                    240,
                    ctrl=True,
                ),
                104,
                8,
            ),
            key("close road windows", "shift+delete"),
            # 4. VIWD_CONSIST_CHANGED: buy a non-refittable locomotive (SH '40') in rail depot
            # (88, 98), open its orders with a depot order selected (WID_O_REFIT disabled), then
            # buy and attach a refittable 'Dash' unit so VIWD_CONSIST_CHANGED enables WID_O_REFIT.
            at_tile(click("open rail depot at (88, 98)", 320, 240), 88, 98),
            click("rail depot: open New Vehicles", 76, 161),
            double_click(
                "new vehicles: buy non-refittable SH '40' locomotive", 450, 98
            ),
            click("rail depot: open bought locomotive window", 40, 50),
            click("locomotive window: open orders", 241, 247),
            choose("locomotive orders: insert nearest depot order", (467, 279), 303),
            click("locomotive orders: select depot order (Refit disabled)", 150, 205),
            double_click("new vehicles: buy refittable 'Dash' unit", 450, 84),
            drag(
                "rail depot: attach 'Dash' to SH '40' (VIWD_CONSIST_CHANGED enables Refit)",
                (40, 61),
                (65, 45),
            ),
        ),
        (
            "CmdInsertOrder",
            "CmdBuildRoadWaypoint",
            "CmdModifyOrder",
            "CmdBuildVehicle",
            "CmdMoveRailVehicle",
        ),
        save=newgrf_drawing.SAVE,
        changes=PAUSED,
        settings={
            "gui": {
                "new_nonstop": "true",
                "quick_goto": "false",
                "hover_delay_ms": 50,
            }
        },
        files=CLEAR_CONSOLE,
    ),
    # Shared orders, neutral-station oil rig (MP_INDUSTRY), OnVehicleSelect / on_vehicles_select
    # (GB_SHARED_ORDERS copy & share), stop sharing (first & non-first shared), and competitor orders.
    "gui-orders-shared": Script(
        "32bpp-optimized",
        (
            # 1. Open Ship 1 (veh 1908, FirstShared on ORDL[70]) and close the ships list so
            # the main viewport at (320, 240) is unobstructed for clicking oil rig 37.
            together(
                "open Ship 1 (FirstShared on ORDL[70]) orders",
                key("", "shift+f3"),
                click("", 480, 80),
                click("", 6, 30),
                click("", 241, 329),
            ),
            # Neutral-station industry (MP_INDUSTRY): click oil rig 37 tile (95, 236).
            click("ship 1 orders: start Go To for oil rig", 390, 379),
            at_tile(
                click(
                    "ship 1 orders: click oil rig MP_INDUSTRY tile (95, 236)", 320, 240
                ),
                95,
                236,
            ),
            # Click WID_O_SHARED_ORDER_LIST -> opens Shared orders of 4 Vehicles (ships 1, 2, 3, 4).
            click("ship 1 orders: open shared orders vehicle list", 481, 366),
            # Select 'End of Shared Orders' on Ship 1 (FirstShared) and unshare via normal click (NextShared).
            # Doing this before opening Gadwood Docks Ships ensures group sizes are 4, 3, 1 (no 4-vs-4 tie).
            wheel("ship 1 orders: scroll to End of Shared Orders", 243, 329, -30),
            click("ship 1 orders: select End of Shared Orders", 150, 355),
            click("ship 1 orders: Stop Sharing (FirstShared -> NextShared)", 242, 379),
            # Open Gadwood Docks (32, 205) station view -> its Ships VehicleListWindow grouped by
            # Shared Orders, sorted by Total profit last year descending (strictly unique keys for
            # every subset; 4-ship group £53,546 is always row 0), and dock right at (261, 22).
            at_tile(click("open Gadwood Docks station view", 320, 240), 32, 205),
            together(
                "Gadwood Docks: open Ships list, group by Shared Orders, sort by last year profit desc, dock right",
                click("", 473, 143),
                choose("", (168, 58), 81),
                choose("", (168, 70), 101),
                click("", 50, 70),
                drag("", (189, 44), (437, 30)),
            ),
            # With non-empty orders and OPOS_GOTO (no Ctrl), clicking a vehicle or GB_SHARED_ORDERS
            # row returns false (falls through to opening vehicle / shared-orders list).
            click("ship 1 orders: start Go To (non-empty orders)", 390, 379),
            click(
                "ship 1 orders: click Ship 2 while non-empty (on_vehicle_select returns false -> opens Ship 2)",
                100,
                80,
            ),
            click(
                "ship 1 orders: click GB_SHARED_ORDERS row 0 while non-empty (on_vehicles_select returns false)",
                420,
                80,
            ),
            together(
                "cancel Go To and close windows opened by fallthrough",
                click("", 396, 290),  # close Ship 2 view opened at (390, 282)
                click("", 390, 379),  # cancel Go To on Ship 1 orders
                click("", 19, 44),  # close fallthrough Shared orders list at (13, 36)
            ),
            # Close Ship 1 orders & view; open Ship 3 (non-first shared: row 1 in 3-ship list at 0,22)
            # -> VehicleView opens at (261, 236), Orders button at (502, 297).
            together(
                "close Ship 1 and open Ship 3 (non-first shared) orders",
                click("", 19, 290),
                click("", 6, 276),
                click("", 100, 120),
                click("", 502, 297),
            ),
            wheel("ship 3 orders: scroll to End of Shared Orders", 400, 297, -30),
            click("ship 3 orders: select End of Shared Orders", 300, 323),
            click(
                "ship 3 orders: Stop Sharing (non-first -> PreviousShared)", 395, 347
            ),
            # Close Ship 3 windows; open Ship 2 (still shared with Ship 4, row 0 in 2-ship list at 0,22).
            together(
                "close Ship 3 and open Ship 2 orders",
                click("", 172, 258),
                click("", 267, 244),
                click("", 100, 80),
                click("", 502, 297),
            ),
            # On Ship 2 orders: Ctrl+click Stop Sharing on End of Shared Orders -> OrderClick_Delete (empties orders).
            wheel("ship 2 orders: scroll to End of Shared Orders", 400, 297, -30),
            click("ship 2 orders: select End of Shared Orders", 300, 323),
            click(
                "ship 2 orders: Ctrl+click Stop Sharing -> OrderClick_Delete (empties orders)",
                395,
                347,
                ctrl=True,
            ),
            # Now Ship 2 has 0 orders: OPOS_GOTO (no Ctrl) on GB_SHARED_ORDERS 4-ship row 0 in
            # Gadwood Docks Ships (261, 22) -> on_vehicles_select posts CO_COPY!
            click("ship 2 orders: start Go To (empty orders)", 543, 347),
            click(
                "ship 2 orders: click GB_SHARED_ORDERS 4-ship row -> on_vehicles_select CO_COPY",
                420,
                80,
            ),
            # OPOS_SHARE (dropdown index 3) on GB_SHARED_ORDERS 4-ship row -> on_vehicles_select posts CO_SHARE!
            choose("ship 2 orders: choose Share Orders (OPOS_SHARE)", (620, 347), 386),
            click(
                "ship 2 orders: click GB_SHARED_ORDERS 4-ship row -> on_vehicles_select CO_SHARE",
                420,
                80,
            ),
            # Drag 'End of Shared Orders' onto WID_O_STOP_SHARING -> OrderClick_StopSharing.
            wheel("ship 2 orders: scroll to End of Shared Orders", 400, 297, -30),
            drag(
                "ship 2 orders: drag End of Shared Orders onto Stop Sharing",
                (300, 323),
                (395, 347),
            ),
            key("close ship windows", "shift+delete"),
            # Rival-owned destinations: open a company-1 road vehicle's orders, activate Go To,
            # and click company-0's matching road depot (218, 26) and truck stop (219, 28) to
            # exercise is_tile_owner and st.owner() rejection in GetOrderCmdFromTile.
            together(
                "open company-1 road vehicle orders and start Go To",
                key("", "shift+f2"),
                click("", 480, 80),
                click("", 6, 30),
                click("", 241, 317),
                click("", 390, 367),
            ),
            unseen(
                at_tile(
                    click(
                        "road veh orders: click rival company-0 road depot (218, 26) (rejected)",
                        320,
                        240,
                    ),
                    218,
                    26,
                )
            ),
            unseen(
                at_tile(
                    click(
                        "road veh orders: click rival company-0 truck stop (219, 28) (rejected)",
                        320,
                        240,
                    ),
                    219,
                    28,
                )
            ),
            key("close company-1 road vehicle windows", "shift+delete"),
            # Competitor orders (_other_orders_desc): open company 0 (Grisly Dagger Fleet) road vehicle.
            click("main toolbar: open road vehicles menu", 346, 11),
            click("road vehicles menu: open company 0 (competitor)", 346, 30),
            click("competitor road vehicles: open first", 150, 80),
            click("competitor lorry: open orders", 621, 83),
            unseen(
                click("competitor orders: click row 0 (selection stays -1)", 300, 60)
            ),
            click(
                "competitor orders: Ctrl+click row 0 (scrolls main view)",
                300,
                60,
                ctrl=True,
            ),
            key("competitor orders: press D hotkey (ES_NOT_HANDLED)", "d"),
        ),
        ("CmdInsertOrder", "CmdDeleteOrder", "CmdCloneOrder"),
        save=ROOT / "migration/saves/world-modern-grown.sav",
        content=tuple(world_specs.WORLDS["modern-grown"].content),
        changed_by=played_by(1),
        changes=PAUSED,
        settings={"gui": {"quick_goto": "false"}},
        files=CLEAR_CONSOLE,
    ),
    # Right-to-left orders windows (_orders_train_desc, _orders_desc, _other_orders_desc):
    # split-button ButtonHit vs dropdown, drag highlight bar, scrollbar/wheel, and resize.
    "gui-orders-right-to-left": Script(
        "32bpp-optimized",
        (
            # 1. Ground vehicle (_orders_train_desc) in Hebrew RTL.
            together(
                "open company 1 train orders in RTL",
                key("", "shift+f1"),
                click("", 160, 80),
                click("", 11, 335),
            ),
            # Row 2 (y=313) is a station order (row 0 is conditional, row 1 is depot).
            click("RTL train orders: select station order row 2", 400, 313),
            # Split-button ButtonHit (right half) vs dropdown (left arrow) on NON_STOP, FULL_LOAD, GOTO.
            click("RTL train orders: toggle Non-stop button half", 580, 354),
            choose("RTL train orders: Non-stop dropdown (left arrow)", (504, 354), 377),
            click("RTL train orders: toggle Full load button half", 420, 354),
            choose(
                "RTL train orders: Full load dropdown (left arrow)", (342, 354), 387
            ),
            click("RTL train orders: Go To button half (start)", 130, 367),
            click("RTL train orders: Go To button half (cancel)", 130, 367),
            choose(
                "RTL train orders: Go To dropdown (left arrow -> nearest depot)",
                (20, 367),
                389,
            ),
            # Drag highlight bar (order_over) and move order in RTL.
            drag("RTL train orders: drag order 2 over row 3", (400, 313), (400, 323)),
            # Resize down then up (bottom-left resizebox at 7, 367).
            drag("RTL train orders: resize window larger", (7, 367), (7, 427)),
            drag("RTL train orders: resize window smaller", (7, 427), (7, 367)),
            key("close RTL train windows", "shift+delete"),
            # 2. Non-ground vehicle (_orders_desc) with 22 shared orders: scrollbar & wheel in RTL.
            together(
                "open company 1 ship orders (22 orders) in RTL",
                key("", "shift+f3"),
                click("", 160, 80),
                click("", 11, 329),
            ),
            wheel("RTL ship orders: wheel down order list", 337, 317, -3),
            click("RTL ship orders: click scrollbar down arrow", 7, 344),
            wheel("RTL ship orders: wheel up order list", 337, 317, 3),
            key("close RTL ship windows", "shift+delete"),
            # 3. Competitor vehicle (_other_orders_desc) in RTL (company 0 road vehicle).
            # Main toolbar in RTL: road vehicles menu is at (283, 11); company 0 is item 0 at y=30.
            click("RTL main toolbar: open road vehicles menu", 283, 11),
            click("RTL road vehicles menu: open company 0 (competitor)", 250, 30),
            click("RTL competitor road vehicles: open first", 500, 80),
            click("RTL competitor lorry: open orders", 9, 83),
            unseen(click("RTL competitor orders: click row (no selection)", 200, 60)),
        ),
        ("CmdModifyOrder", "CmdInsertOrder", "CmdMoveOrder"),
        save=ROOT / "migration/saves/world-modern-grown.sav",
        content=tuple(world_specs.WORLDS["modern-grown"].content),
        changed_by=played_by(1),
        changes=PAUSED,
        settings={"misc": {"language": "hebrew.lng"}},
        files=CLEAR_CONSOLE,
    ),
    # Without a graphics set the game asks whether to download one.
    "gui-bootstrap": Script(
        "32bpp-anim",
        (unseen(click("the question: answer no", 395, 267)),),
        loads=False,
        closes=False,
        saveless=True,
        gameless=True,
        without=files.GRAPHICS_SETS,
    ),
    # The graphs of companies, their key and the details of a performance, in a paused game.
    # Then a quarter ends, with the second company, and the details follow five days later.
    "gui-graphs": Script(
        "32bpp-optimized",
        (
            tool("graphs menu: the operating profit", "graphs", 28),
            click("operating profit: open the key", 511, 30),
            click("key: hide the second company, which leaves small losses", 125, 280),
            click("key: hide the first company as well", 125, 268),
            click("key: show the second company alone", 125, 280),
            click("key: press the row of a company that does not exist", 125, 292),
            click("key: show the first company again", 125, 268),
            click("operating profit: close it", 6, 30),
            key("open the operating profit by its key", "f10"),
            drag("operating profit: make it larger", (569, 237), (630, 420)),
            click("operating profit: close the larger one", 6, 30),
            drag("key: move it down", (100, 252), (100, 272)),
            *(
                step
                for name, y in (
                    ("income", 38),
                    ("cargo delivered", 48),
                    ("company values", 68),
                )
                for step in (
                    tool(f"graphs menu: the {name}", "graphs", y),
                    click(f"{name}: hide the second company", 125, 300),
                    click(f"{name}: show the second company", 125, 300),
                    click(f"{name}: close the graph", 6, 30),
                )
            ),
            tool("graphs menu: the performance", "graphs", 58),
            click("performance: hide the second company", 125, 300),
            click("performance: show the second company", 125, 300),
            click("performance: open the details", 491, 30),
            drag("details: move them below the graph", (177, 44), (475, 274)),
            click("details: choose the second company", 373, 290),
            unseen(click("details: press the button of no company", 413, 290)),
            click("details: choose the first company", 333, 290),
            click("details: choose the second company again", 373, 290),
            click("details: close them", 317, 270),
            click("performance: open the details, still of the second", 491, 30),
            drag("details: move them there again", (177, 44), (475, 274)),
            key("open the league, which loses the second company as well", "f11"),
            click(
                "main toolbar: end the pause, and the month a day later", 10, 11, 180
            ),
            pause("five days later the details are new", 700),
            click("main toolbar: pause", 10, 11),
        ),
        ("CmdPause", "CmdCompanyCtrl"),
        # The newspaper would cover the windows.
        settings={"news_display": {"company_info": "off"}},
        save=COMPANIES_SAVE,
        changed_by=last_day,
    ),
    # The graphs of cargoes: hidden ones, ranges, scales, and what blinks under the mouse. Steel
    # was never delivered to the factory, so it has no history. A game that is loaded shows
    # every cargo again but for those of towns.
    "gui-graphs-cargoes": Script(
        "32bpp-optimized",
        (
            tool("graphs menu: the cargo payment rates", "graphs", 78),
            click("payment rates: hide the valuables, for another scale", 522, 172),
            click("payment rates: hide all", 529, 88),
            click("payment rates: show all", 529, 80),
            click("payment rates: hide coal", 522, 116),
            move("payment rates: goods blink under the mouse", 522, 124, 200),
            drag("payment rates: make them larger", (562, 220), (630, 400)),
            click("payment rates: close them", 6, 30),
            shown_graph(
                "refinery",
                at_tile(click("", 320, 240), 85, 14),
                (189, 187),
                60,
            ),
            click("refinery: hide what it produced", 581, 80),
            click("refinery: hide what was transported", 581, 88),
            click("refinery: hide what was delivered", 581, 96),
            click("refinery: hide what waited, the last line", 581, 104),
            click("refinery: show what it produced", 581, 80),
            click("refinery: show what was transported", 581, 88),
            click("refinery: show what was delivered", 581, 96),
            click("refinery: show what waited", 581, 104),
            move("refinery: what it produced blinks under the mouse", 581, 80, 100),
            click("refinery: show quarters", 581, 236),
            click("refinery: show years", 581, 244),
            click("refinery: hide all cargoes", 581, 124),
            click("refinery: show all cargoes", 581, 116),
            click("refinery: hide the goods", 574, 136),
            drag("refinery: make the graph larger", (614, 279), (634, 440)),
            click("refinery window: close it with its graph", 6, 30),
            shown_graph(
                "farm, which only produces",
                at_tile(click("", 320, 240), 87, 100),
                (186, 169),
                60,
            ),
            unseen(click("farm: press a range that it does not have", 581, 96)),
            click("farm: show years", 581, 244),
            key("close the farm with its graph", "delete"),
            shown_graph(
                "power station, which only accepts",
                at_tile(click("", 320, 240), 83, 21),
                (186, 159),
                60,
            ),
            key("close the power station with its graph", "delete"),
            shown_graph(
                "factory, whose steel has no history",
                at_tile(click("", 320, 240), 71, 72),
                (186, 207),
                60,
            ),
            click("factory: hide grain", 574, 144),
            click("factory: hide livestock, so that only steel is left", 574, 152),
            move("factory: steel blinks under the mouse", 574, 160, 100),
            click("factory: show quarters", 581, 236),
            key("close the factory with its graph", "delete"),
            shown_graph(
                "town",
                at_tile(click("", 355, 226), 41, 87),
                (210, 179),
                60,
            ),
            click("town: hide what it produced", 581, 80),
            click("town: show what it produced", 581, 80),
            click("town: hide what was transported", 581, 88),
            click("town: show quarters", 581, 220),
            click("town: hide all cargoes", 581, 108),
            click("town: show all cargoes", 581, 100),
            click("town: hide mail", 574, 128),
            move("town: passengers blink under the mouse", 574, 120, 100),
            together(
                "console: load the game again",
                key("", "backquote", 2),
                text("", "reload", 1),
                key("", "return", LOADING),
            ),
            tool("payment rates again, with coal", "graphs", 78),
            key("close the payment rates", "delete"),
            shown_graph(
                "factory again, with its goods, grain and livestock",
                at_tile(click("", 320, 240), 71, 72),
                (186, 207),
                60,
            ),
            key("close the factory with its graph again", "delete"),
            shown_graph(
                "town again, still without mail",
                at_tile(click("", 355, 226), 41, 87),
                (210, 179),
                60,
            ),
            # The end of a month, which both graphs of a history follow.
            drag("town: move the graph down", (267, 44), (267, 290)),
            shown_graph(
                "factory beside the town",
                at_tile(click("", 320, 240), 71, 72),
                (452, 207),
                60,
            ),
            click(
                "main toolbar: end the pause, and the month a day later", 10, 11, 180
            ),
            click("main toolbar: pause", 10, 11),
            key("close both graphs", "delete"),
            # Coal pays by the day, so its line is new after the three seconds of a timer.
            tool("payment rates, as the days pass", "graphs", 78),
            click("main toolbar: end the pause again", 10, 11, 240),
            click("main toolbar: pause again", 10, 11),
            move("payment rates: coal blinks, with its new rates", 522, 116, 60),
        ),
        ("CmdPause",),
        # The newspaper would cover the windows.
        settings={"news_display": {"company_info": "off", "economy": "off"}},
        changed_by=last_of_august,
        newgrf_income=True,
        files=CLEAR_CONSOLE,
    ),
    # Graphs whose time is in minutes, or in seconds. The tropics have 12 cargoes, one more
    # than a graph's list shows at its smallest size.
    "gui-graphs-wallclock": Script(
        "32bpp-optimized",
        (
            click("main toolbar: fast forward three minutes", 31, 11, 480),
            click("main toolbar: pause", 10, 11),
            shown_graph("copper ore mine", click("", 385, 240), (186, 159)),
            click("mine: show periods of three minutes", 541, 236),
            click("mine: show periods of twelve minutes", 541, 244),
            key("close the mine with its graph", "delete"),
            shown_graph("town", click("", 63, 189), (210, 209)),
            key("close the town with its graph", "delete"),
            tool("graphs menu: the cargo payment rates", "graphs", 78),
            wheel("payment rates: scroll to the last cargo", 522, 140, -1),
            wheel("payment rates: scroll back", 522, 140, 1),
            click("payment rates: scroll by the arrow", 557, 180),
            click("payment rates: scroll back by the other arrow", 557, 100),
            drag("payment rates: scroll by the bar", (557, 140), (557, 170)),
            click("payment rates: hide the last cargo", 522, 180),
            move("payment rates: the one before blinks under the mouse", 522, 172, 60),
            drag(
                "payment rates: make them higher, for all cargoes",
                (562, 220),
                (562, 330),
            ),
            key("close the payment rates", "delete"),
            tool("graphs menu: the performance", "graphs", 58),
            click("performance: open the details", 461, 30),
            move("details: how vehicles count, by the period", 177, 88, 30),
            move("details: how the least profit counts", 177, 120, 30),
        ),
        settings={
            "game_creation": {"landscape": "tropic"},
            "economy": {"timekeeping_units": 1},
        },
        seed=1515,
    ),
    # The object picker, with the objects of the first-party file: each number of views, each text
    # of the callback, the three modes, favourites, badges and filters, and an object, an area and
    # a diagonal one built. The preferences start with lines of every wrong form.
    "gui-object-picker": Script(
        "32bpp-optimized",
        (
            wheel("main view: zoom in", 470, 300, 1),
            menu("landscaping"),
            click("landscaping menu: open the toolbar", 575, 33),
            click("landscaping toolbar: open the object picker", 618, 49),
            click("object picker: choose the second class", 67, 78),
            wheel("object picker: scroll its classes", 67, 92, -1),
            wheel("object picker: scroll them back", 67, 92, 1),
            click("object picker: choose the first class", 67, 64),
            click("object picker: choose its second view", 109, 195),
            at_tile(click("main view: build it", 470, 240), 99, 62),
            click("object picker: choose the object with four views", 184, 146),
            click("object picker: its third view, whose text grows", 40, 220),
            click("object picker: its fourth, with an unknown answer", 109, 220),
            click("object picker: its first, without a text", 40, 170),
            click("object picker: choose the object with one view", 184, 94),
            drag("main view: build an area of it", (420, 280), (470, 290)),
            with_ctrl(drag("main view: build a diagonal", (540, 280), (580, 280))),
            # The save has no free edges, and the area ends on the last tile before them.
            at_tile(
                drag(
                    "main view: build over the edge of the map", (470, 240), (470, 440)
                ),
                *(250, 250),
            ),
            unseen(click("object picker: choose one not yet introduced", 252, 146)),
            click("object picker: make it a favourite", 252, 146, ctrl=True),
            click("object picker: the second is one no more", 252, 94, ctrl=True),
            pause("object picker: the used ones appear", 200),
            click("object picker: show the used, which shows all classes", 214, 60),
            click("object picker: and the saved", 258, 60),
            click("object picker: only the saved", 214, 60),
            click("object picker: no longer the saved", 258, 60),
            click("object picker: larger pictures", 296, 60),
            click("object picker: the largest", 296, 60, ctrl=True),
            wheel("object picker: scroll its objects", 218, 162, -2),
            click("object picker: smaller pictures", 285, 60),
            click("object picker: the smallest", 285, 60, ctrl=True),
            click("object picker: choose a class, which ends showing all", 67, 64),
            unseen(key("object picker: enter the filter of objects", "ctrl+j", 4)),
            text("object picker: filter by the name of a badge", "fancy"),
            unseen(key("object picker: enter the filter of classes", "ctrl+j", 4)),
            text("object picker: filter the classes", "fill"),
            click("object picker: clear the filter of classes", 138, 46),
            click("object picker: clear the filter of objects", 279, 46),
            click("object picker: open the configuration of badges", 295, 46),
            click("configuration: hide the icons", 302, 94),
            click("configuration: add a filter", 302, 129),
            click("object picker: close the configuration", 295, 46),
            click("object picker: open the filter by badge", 225, 60),
            click("badges: choose the fancy ones", 225, 95),
            click("object picker: open the configuration again", 295, 46),
            key("object picker: close it with its list open", "delete"),
            key("open the object picker by its global key", "j"),
        ),
        ("CmdBuildObject", "CmdBuildObjectArea"),
        save=COMPANIES_SAVE,
        additions=Additions(),
        pickers="all",
        complaints=("Callback 0x15C returned unknown/invalid result 0x401",),
        files={
            **CLEAR_CONSOLE,
            "favs.cfg": favourites("objects", "504B3133|1", "504b3133|2"),
            "hotkeys.cfg": "[buildobject]\nfocus_filter_box = F,CTRL+J,GLOBAL+J\n",
        },
    ),
    # The pictures of the station and waypoint pickers.
    "gui-station-pickers": Script(
        "32bpp-optimized",
        (
            menu("railways"),
            click("railways menu: open the rail toolbar", 500, 33),
            click("rail toolbar: choose the station", 488, 49),
            click("station picker: choose the file's class", 321, 116),
            drag("station picker: make it larger", (550, 340), (630, 460)),
            click("station picker: along the Y axis", 362, 306),
            click("station picker: larger pictures", 619, 98),
            click("rail toolbar: choose the waypoint", 446, 49),
            drag("waypoint picker: make it larger", (400, 167), (600, 420)),
            unseen(key("close the rail toolbar", "delete", 4)),
            menu("railways"),
            click("railways menu: open the monorail toolbar", 500, 73),
            click("monorail toolbar: choose the station", 488, 49),
            drag("station picker: make it larger again", (550, 340), (630, 460)),
            click("station picker: choose the default class", 321, 102),
            click("monorail toolbar: choose the waypoint", 446, 49),
            unseen(key("close the monorail toolbar", "delete", 4)),
            menu("roads"),
            click("roads menu: open the road toolbar", 500, 33),
            click("road toolbar: choose the bus station", 466, 49),
            click("bus picker: choose the file's class", 375, 116),
            *stop_views("bus"),
            click("road toolbar: choose the lorry station", 488, 49),
            *stop_views("lorry"),
            click("road toolbar: choose the waypoint", 444, 49),
            drag(
                "waypoint picker: show every type on the road", (454, 167), (454, 330)
            ),
            unseen(key("close the road toolbar", "delete", 4)),
            menu("roads"),
            click("roads menu: open that of the type without sprites", 500, 53),
            click("road toolbar: choose the bus station of it", 466, 49),
            click("bus picker: choose the default class", 375, 102),
            unseen(key("close the second road toolbar", "delete", 4)),
            menu("trams"),
            click("trams menu: open the tram toolbar", 500, 33),
            click("tram toolbar: choose the passenger station", 488, 49),
            click("tram picker: choose the file's class", 392, 116),
            *tram_axes("passenger", 369),
            click("tram toolbar: choose the freight station", 510, 49),
            *tram_axes("freight", 369),
            click("tram toolbar: choose the waypoint", 466, 49),
            drag(
                "waypoint picker: show every type on the track", (476, 167), (476, 330)
            ),
            unseen(key("close the tram toolbar", "delete", 4)),
            menu("trams"),
            click("trams menu: open that of the type without sprites", 500, 53),
            click("tram toolbar: choose the passenger station of it", 488, 49),
            *tram_axes("passenger", 378),
            click("tram toolbar: choose the freight station of it", 510, 49),
            *tram_axes("freight", 378),
            click("freight tram picker: choose the default class", 400, 102),
            click("tram toolbar: choose the waypoint of it", 466, 49),
            drag("waypoint picker: show every type on it", (500, 167), (500, 330)),
            unseen(key("close the second tram toolbar", "delete", 4)),
        ),
        save=newgrf_drawing.SAVE,
        drawn_stations=True,
    ),
    # The pictures of the object picker, in a game and in the scenario editor, where no company
    # gives them its colours.
    "gui-object-pictures": Script(
        "32bpp-optimized",
        (
            key("open the object picker by its global key", "j"),
            drag("object picker: make it larger", (287, 163), (632, 458)),
            click("object picker: choose the object with four views", 312, 94),
            click("object picker: its second view", 101, 73),
            click("object picker: its third view", 33, 124),
            click("object picker: its fourth view", 101, 124),
            click("object picker: choose the object with two views", 244, 94),
            click("object picker: the first of its two views", 33, 73),
            click("object picker: choose the object of 2 by 3 tiles", 584, 94),
            click("object picker: its second view too", 101, 73),
            click("object picker: choose the object with a purchase group", 176, 146),
            click("object picker: choose the object in two colours", 380, 94),
            click("object picker: choose the object with four views again", 312, 94),
            click("object picker: larger pictures", 628, 60),
            # A view of the selected object is also that of every other object with as many.
            click("object picker: the second view, larger", 101, 73),
            click("object picker: the third view, larger", 33, 124),
            click("object picker: the fourth view, larger", 101, 124),
            click("object picker: choose the object with two views, larger", 244, 102),
            click("object picker: the first of its two views, larger", 33, 73),
            click("object picker: choose the object of 2 by 3 tiles, larger", 584, 102),
            click("object picker: its second view, larger", 101, 73),
            click(
                "object picker: choose the object with a purchase group, larger",
                176,
                170,
            ),
            click("object picker: choose the object in two colours, larger", 380, 102),
        ),
        save=COMPANIES_SAVE,
        # A second colour of its own.
        changes={"PLYR": {0: {"liveries[0]/colour2": 9}}},
        additions=Additions(),
        drawn_industries=True,
        files=PICKER_KEY,
    ),
    "gui-object-pictures-editor": Script(
        "32bpp-optimized",
        (
            key("open the object picker by its global key", "j"),
            click("object picker: choose the file's class", 67, 92),
            drag("object picker: make it larger", (295, 254), (632, 458)),
            click("object picker: choose the object with four views", 320, 94),
            click("object picker: its second view", 108, 361),
            click("object picker: its third view", 40, 412),
            click("object picker: its fourth view", 108, 412),
            click("object picker: choose the object with two views", 252, 94),
            click("object picker: the first of its two views", 40, 361),
            click("object picker: choose the object of 2 by 3 tiles", 184, 146),
            click("object picker: its second view too", 108, 361),
            click("object picker: choose the object with a purchase group", 252, 146),
            click("object picker: choose the object in two colours", 388, 94),
            click("object picker: choose the object with four views again", 320, 94),
            click("object picker: larger pictures", 568, 60),
            # A view of the selected object is also that of every other object with as many.
            click("object picker: the second view, larger", 108, 361),
            click("object picker: the third view, larger", 40, 412),
            click("object picker: the fourth view, larger", 108, 412),
            click("object picker: choose the object with two views, larger", 252, 102),
            click("object picker: the first of its two views, larger", 40, 361),
            click("object picker: choose the object of 2 by 3 tiles, larger", 184, 170),
            click("object picker: its second view, larger", 108, 361),
            click(
                "object picker: choose the object with a purchase group, larger",
                252,
                170,
            ),
            click("object picker: choose the object in two colours, larger", 388, 102),
        ),
        save=COMPANIES_SAVE,
        additions=Additions(),
        drawn_industries=True,
        editor=True,
        files=PICKER_KEY,
    ),
    # The object picker without its list of classes, as only one class offers anything, in a
    # language written from right to left and twice as large.
    "gui-object-picker-one-class": Script(
        "8bpp-optimized",
        (
            key("open the object picker by its global key", "j"),
            text("object picker: filter by name", "pavi"),
            click("object picker: clear the filter", 48, 92),
            click("object picker: choose the object with four views", 100, 188),
            click("object picker: larger pictures", 11, 120),
            click("object picker: smaller pictures", 33, 120),
            drag("object picker: make it larger", (14, 345), (14, 375)),
            drag("object picker: move it to show its views", (500, 60), (400, 60)),
            click("object picker: choose the view on the left", 430, 240),
            at_tile(click("main view: build it", 300, 430), 71, 51),
            pause("object picker: the used one appears", 200),
        ),
        ("CmdBuildObjectArea",),
        save=COMPANIES_SAVE,
        additions=Additions(),
        pickers="one class",
        settings={"misc": {"language": "hebrew.lng", "gui_scale": 200}},
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": "[buildobject]\nfocus_filter_box = F,GLOBAL+J\n",
        },
    ),
    # The house picker, with the houses of the first-party file: their names, years and cargo, a
    # protected one, one of each size placed, one replaced, the modes, favourites and the filter
    # by badge. `gui-house-picker` is for the pictures. The groups of `favs.cfg` that are there
    # keep their places, and the others follow.
    "gui-house-picker-choices": Script(
        "32bpp-optimized",
        (
            wheel("main view: zoom in", 470, 300, 1),
            menu("towns"),
            click("towns menu: open the house picker", 115, 48),
            unseen(key("house picker: enter the filter of houses by its key", "f")),
            text("house picker: filter by name", "picker"),
            click("house picker: choose the protected house", 184, 106),
            click("house picker: choose the one with cargo by a callback", 252, 106),
            click("house picker: end the protection, which stayed", 74, 240),
            click(
                "house picker: make the protected one a favourite", 184, 106, ctrl=True
            ),
            at_tile(click("main view: place the other", 470, 240), 99, 62),
            click("house picker: choose the house of four tiles", 184, 158),
            click("main view: place it", 420, 290),
            click("house picker: choose one of two tiles", 252, 158),
            click("main view: place it too", 540, 290),
            click("house picker: show every class", 170, 72),
            click("house picker: choose one of two tiles the other way", 184, 210),
            click("main view: place it as well", 480, 340),
            click("house picker: choose the protected house again", 184, 106),
            unseen(click("main view: it cannot stand on another", 470, 240)),
            click("house picker: allow it to replace one", 74, 253),
            click("main view: replace the house", 470, 240),
            # The marks go by the original's own numbers.
            unseen(pause("house picker: the used ones get no mark", 200)),
            click("house picker: show the used", 214, 72),
            click(
                "house picker: make one a favourite, as the original's",
                252,
                106,
                ctrl=True,
            ),
            click("house picker: show the saved of the used", 258, 72),
            click("house picker: show only the saved", 214, 72),
            click("house picker: clear the filter of houses", 279, 46),
            click("house picker: no longer the saved", 258, 72),
            click("house picker: open the filter by badge", 225, 60),
            click("badges: choose the fancy ones", 225, 95),
            click("house picker: choose the last class", 67, 120),
            click("house picker: open the filter by badge again", 225, 60),
            click("badges: choose any", 225, 72),
            pause("house picker: the houses show another view", 200),
            click("house picker: choose one of them", 252, 158),
            key("house picker: close it", "delete"),
        ),
        ("CmdPlaceHouse",),
        save=COMPANIES_SAVE,
        additions=Additions(),
        pickers="all",
        files={
            **CLEAR_CONSOLE,
            "favs.cfg": favourites(
                "houses", "00000000|6", "504B3133|1", "00000000|4095"
            )
            + "[fav_objects]\n[badges_houses]\nstyle = ?!0\n",
        },
        favourites=("houses", *PICKER_GROUPS[:-1]),
    ),
    # What a game script changes while a window shows it, one thing for each push of its button:
    # a page of the story book, questions of each type, goals and a league table, whose title
    # names a company. Then it shows a page in the open book, and one in a book that it opens.
    "gui-game-script": Script(
        "32bpp-optimized",
        (
            unseen(pause("the script starts", 30)),
            choose("story book menu: the company's", (STORY, 11), 38),
            go_on("change a text of the page"),
            go_on("add a place to the page"),
            go_on("remove the place"),
            go_on("change the title of the page"),
            go_on("add a page"),
            pages_listed("the list of pages with the new one"),
            go_on("remove the page"),
            pages_listed("the list of pages without it"),
            go_on("ask a question with one button"),
            click("question: answer yes", 320, 250),
            go_on("inform, with two buttons"),
            click("information: answer with the second", 364, 261),
            go_on("warn, with three buttons"),
            click("warning: answer with the third", 420, 250),
            go_on("show an error without a button"),
            click("error: close it", 156, 225),
            go_on("ask two questions of one number"),
            click("the second question: close it, above the first", 156, 215),
            click("the first question: close it", 156, 215),
            choose("goals menu: everybody's", (GOALS, 11), 28),
            go_on("add a goal"),
            click("goals: go to the tile of the new one", 60, 353),
            go_on("complete the goal"),
            go_on("remove the goal"),
            choose("league menu: the script's", (MENUS["league"], 11), 28),
            drag("league table: move it down", (432, 30), (432, 332)),
            go_on("rename the company that the title names"),
            go_on("add a row, which makes the table wider"),
            go_on("raise the row to the first place"),
            go_on("remove the row"),
            go_on("show the second page in the open book"),
            go_on("ask whether to show the first"),
            click("story book: close it", 6, 30),
            click("question: answer yes, which shows the first page", 360, 250, 30),
        ),
        ("CmdStoryPageButton", "CmdGoalQuestionAnswer"),
        changed_by=paused,
        game_script=("gui-objectives-game", "GuiObjectives"),
    ),
    # The league of companies on the last day of a quarter: the new ratings show at once, in the old
    # order, until the timer of the list runs out.
    "gui-league": Script(
        "32bpp-optimized",
        (
            key("open the league by its key", "f11"),
            key("close the league", "delete"),
            tool("league menu: the companies", "league", 28),
            drag("league: move it", (150, 30), (250, 130)),
            click("main toolbar: end the pause, and the quarter", 10, 11, 180),
            pause("the league follows in its new order", 1200),
            click("main toolbar: pause", 10, 11),
        ),
        ("CmdPause",),
        settings={"news_display": {"company_info": "off", "economy": "off"}},
        save=COMPANIES_SAVE,
        changed_by=quarters_end,
    ),
    # Goals with each kind of destination, and a script's league tables with each kind of link.
    "gui-goals": Script(
        "32bpp-optimized",
        (
            choose("goals menu: everybody's", (GOALS, 11), 28),
            unseen(
                together(
                    "goals: click four that lead nowhere",
                    *(click("", 60, 43 + 10 * row) for row in range(4)),
                )
            ),
            click("goals: go to the tile", 60, 83),
            click("goals: go to the industry", 60, 93),
            click("goals: open a view of the town", 60, 103, ctrl=True),
            click("goals: open the company", 60, 113),
            click("goals: open everybody's page", 60, 123),
            together(
                "close the book, the company and the view",
                click("", 19, 44),
                click("", 230, 148),
                click("", 6, 148),
            ),
            wheel("goals: scroll down", 60, 83, -1),
            drag("goals: scroll back by the bar", (493, 82), (493, 60)),
            drag("goals: make the window larger", (493, 134), (593, 194)),
            click("goals: shade the window", 566, 30),
            click("goals: unshade it", 566, 30),
            click("goals: open those of the company", 534, 30),
            unseen(click("company's goals: click another's page", 60, 241)),
            click("company's goals: open its own page", 60, 221),
            click("company's goals: turn to everybody's page", 440, 231),
            click("everybody's goals: close them", 6, 30),
            click("company's goals: open everybody's again", 434, 208),
            key("close the goals and the book", "delete"),
            choose("league menu: the long table", (MENUS["league"], 11), 28),
            unseen(click("long table: click its header", 60, 62)),
            unseen(click("long table: click its footer", 60, 310)),
            click("long table: go to the town", 60, 71),
            click("long table: open a view of the tile", 60, 81, ctrl=True),
            click("long table: go to the industry", 60, 91),
            click("long table: open the company", 60, 101),
            click("long table: open the page", 60, 111),
            key("close the table with what it opened", "delete"),
            choose("league menu: the short table", (MENUS["league"], 11), 38),
        ),
        save=COMPANIES_SAVE,
        changed_by=with_records(GOALS_AND_TABLES),
    ),
    # The story book: how it finds its pages, each kind of element, and tools that a click on a
    # page ends, or does not.
    "gui-story": Script(
        "32bpp-optimized",
        (
            choose("story book menu: everybody's", (STORY, 11), 28),
            choose("story book: the page without a title", (200, 315), 338),
            click("story book: next, the floating buttons", 514, 315),
            click("story book: previous", 50, 315),
            click("story book: previous, every element", 50, 315),
            click("story book: go to the place", 100, 123),
            click("story book: open a view of the place", 100, 123, ctrl=True),
            click("view: close it", 19, 44),
            click("story book: open the goals", 100, 213),
            click("goals: close them", 6, 330),
            click("story book: push the button, until it is released", 255, 245, 60),
            click("story book: choose a tile", 255, 279),
            click("story book: leave the tile", 255, 279),
            click("story book: choose a tile again", 255, 279),
            click("main view: this one", 580, 400),
            together(
                "story book: push the button, and choose a tile before it is released",
                click("", 255, 245, 2),
                click("", 255, 279, 60),
            ),
            click("main view: a tile without its button", 580, 380),
            click("story book: choose a tile, by the first of all elements", 255, 279),
            click("story book: turn to the next page, which keeps the tool", 514, 315),
            click("main view: a tile without its page", 580, 400),
            key("open the rail toolbar", "shift+f7"),
            click("rail toolbar: choose the demolition", 410, 49),
            click("story book: turn back, which ends that tool", 50, 315),
            together(
                "rail toolbar: bring it to the front and close it",
                click("", 580, 30),
                click("", 291, 30),
            ),
            wheel("story book: scroll to the end", 255, 200, -30),
            together(
                "open the views of a road vehicle and of a train",
                *(key("", "shift+f2"), click("", 480, 80)),
                *(key("", "shift+f1"), click("", 480, 108)),
                *(click("", 18, 44),) * 2,
            ),
            click("story book: choose a train", 255, 238),
            unseen(click("road vehicle's view: click it, which is refused", 118, 380)),
            click("train's view: click the train", 454, 390),
            drag("story book: make it larger", (571, 315), (625, 430)),
            drag("story book: make it as small as it gets", (625, 430), (300, 60)),
            click("story book: scroll by the arrow", 571, 45),
            key("close the book", "delete"),
            choose("story book menu: the company's", (STORY, 11), 38),
            choose("company's book: its own page", (200, 315), 368),
        ),
        ("CmdStoryPageButton",),
        # The title of page 0 counts as that of the selected page, whoever's book it is. A
        # longer one shows which pages the list has when a book is measured.
        changed_by=with_records(
            replace(STORY_PAGES, pages=[*STORY_PAGES.pages, LONGEST_TITLE])
        ),
    ),
    # The lists of goals and of a script's table, and pages with every element and with floats, from
    # right to left. The league of companies is in `gui-right-to-left`.
    "gui-objectives-right-to-left": Script(
        "32bpp-optimized",
        (
            choose("league menu: the script's table", (346, 11), 28),
            key("close the table", "delete"),
            choose("goals menu: everybody's", (388, 11), 28),
            key("close the goals", "delete"),
            choose("story book menu: everybody's", (409, 11), 28),
            click("story book: go to the place", 550, 123),
            click("story book: next", 180, 315),
            click("story book: next, the floating buttons", 180, 315),
            click("story book: push the first button", 595, 85, 60),
        ),
        ("CmdStoryPageButton",),
        settings={"misc": {"language": "hebrew.lng"}},
        changed_by=with_records(
            replace(
                STORY_PAGES,
                tables=[Table("A table", "The header", "The footer")],
                rows=[
                    Row(0, 5, 0, "The player", "five"),
                    Row(0, 7, EVERYONE, "Nobody", "seven"),
                ],
            )
        ),
    ),
    # The livery colour scheme window: initial open with gui.liveries = 0, setting toggled via
    # console (0, 1, 2), every vehicle class, trains scrolling/resizing/multi-selection/no
    # selection, both primary and secondary colour dropdowns (including default, Ctrl, masked
    # competitor colour, and a group's secondary colour), and own-company-only fallback to general
    # with both lists disabled for a competitor via sandbox company switch.
    "gui-livery": Script(
        "32bpp-optimized",
        (
            choose("companies menu: open company 0", (MENUS["companies"], 11), 28),
            click("company view: open colour scheme", 156, 193),
            click("livery: rail class works before gui.liveries invalidation", 33, 226),
            by_console("set gui.liveries to 2", "setting gui.liveries 2"),
            by_console(
                "set gui.liveries to 0: disables vehicle classes and falls back to general",
                "setting gui.liveries 0",
            ),
            by_console(
                "set gui.liveries back to 2: re-enables vehicle classes",
                "setting gui.liveries 2",
            ),
            click(
                "general: open primary colour list (competitor's red masked)", 197, 314
            ),
            click("general: choose dark blue as primary colour", 197, 150),
            click("general: open secondary colour list (red not masked)", 288, 314),
            click("general: choose red as secondary colour", 288, 190),
            click("livery: road class", 55, 226),
            click("livery: ship class", 77, 226),
            click("livery: aircraft class", 99, 226),
            click("livery: rail class", 33, 226),
            wheel("trains: scroll down by wheel", 167, 272, -3),
            drag("trains: scroll up by scrollbar", (341, 268), (341, 245)),
            drag("trains: make window larger", (341, 314), (380, 384)),
            click("trains: select second row", 167, 258),
            click("trains: add third row with Ctrl", 167, 272, ctrl=True),
            click("trains: deselect second row with Ctrl", 167, 258, ctrl=True),
            click(
                "trains: deselect third row with Ctrl, leaving none selected",
                167,
                272,
                ctrl=True,
            ),
            click("trains: select first row again", 167, 244),
            click("trains: open primary colour list (red not masked)", 236, 384),
            click("trains: choose red as primary colour", 236, 260),
            click("trains: open primary colour list for default", 236, 384),
            click("trains: choose default primary colour", 236, 210),
            click("trains: open secondary colour list", 327, 384),
            with_ctrl(
                hold("trains: choose green for all rail schemes with Ctrl", 327, 280, 8)
            ),
            click("trains: open secondary colour list for default", 327, 384),
            click("trains: choose default secondary colour", 327, 210),
            together(
                "create a road group and close groups",
                key("", "shift+f2"),
                click("", 23, 259),
                key("", "escape"),
                click("", 18, 44),
            ),
            click("livery: road groups class", 143, 226),
            click("road group: open secondary colour list", 327, 384),
            click("road group: choose red as secondary colour", 327, 260),
            click("livery: return to rail class before gui.liveries = 1", 33, 226),
            by_console(
                "set gui.liveries to 1: own company only", "setting gui.liveries 1"
            ),
            key("open sandbox options while livery window is open", "ctrl+alt+c"),
            click("sandbox options: switch to competitor company 1", 316, 62),
            click(
                "sandbox options: close to observe competitor's disabled livery lists",
                302,
                29,
            ),
        ),
        ("CmdSetCompanyColour", "CmdCreateGroup", "CmdSetGroupLivery"),
        settings={"gui": {"liveries": 0}},
        save=COMPANIES_SAVE,
        drawn_industries=True,
        changes={**PAUSED, "DATE": {0: {"pause_mode": 1}}},
        files=CLEAR_CONSOLE,
    ),
    # Livery groups and manager face window in Hebrew (right-to-left): four-level lorry group tree
    # with parent group 3 given its own colour, child's default entry, group with/without parent,
    # empty train groups, opening from group window for distant/second groups, group create/delete
    # while open, RTL manager face style/part arrows, and closing parent company view closing face.
    "gui-livery-right-to-left": Script(
        "32bpp-optimized",
        (
            key("open the groups of road vehicles", "shift+f2"),
            wheel("groups: scroll down to a distant group", 502, 128, -10),
            click("groups: select a distant group", 502, 128),
            click("groups: open livery window for that distant group", 566, 245),
            click("groups: select a second middle group while livery is open", 502, 92),
            click("groups: update open livery window to the second group", 566, 245),
            wheel("groups: scroll back to the top", 502, 128, 20),
            click("groups: select group 14 (child of group 3)", 502, 80),
            click("groups: jump open livery window to group 14", 566, 245),
            click(
                "livery: open colour list for child of group 3 (default shows parent's red)",
                64,
                371,
            ),
            click("livery: give child of group 3 green", 64, 267),
            click("livery: open colour list for child of group 3 again", 64, 371),
            click("livery: restore child of group 3 to parent default", 64, 197),
            wheel("livery: scroll lorry groups down by wheel", 153, 329, -6),
            click("livery: select a top-level group without a parent", 153, 301),
            click(
                "livery: open colour list for top-level group (company default)",
                64,
                371,
            ),
            click("livery: give top-level group blue", 64, 287),
            click("livery: open colour list for top-level group again", 64, 371),
            click("livery: restore top-level group to company default", 64, 197),
            drag(
                "livery: scroll lorry groups back up by scrollbar", (9, 322), (9, 304)
            ),
            click("livery: train groups show empty text", 170, 283),
            click("livery: return to lorry groups", 148, 283),
            together(
                "groups: create a new group while livery window is open",
                click("", 629, 245),
                key("", "escape"),
            ),
            click("groups: select group 14 in the open livery window", 566, 245),
            together(
                "groups: delete the selected group while livery window is open",
                click("", 607, 245),
                click("", 273, 160),
            ),
            choose("companies menu: open company 1", (431, 11), 38),
            click("company view: open manager face", 590, 427),
            drag("face: move window left so advanced view fits", (584, 29), (320, 29)),
            click("face: toggle to advanced view", 272, 29),
            click("face: next style (right arrow)", 395, 45),
            click("face: previous style (left arrow)", 382, 45),
            click("face: next hair part (right arrow)", 395, 63),
            click("face: previous hair part (left arrow)", 382, 63),
            click(
                "company view: close parent window (also closes face editor)", 633, 264
            ),
        ),
        ("CmdSetGroupLivery", "CmdCreateGroup", "CmdDeleteGroup"),
        settings={
            "misc": {"language": "hebrew.lng"},
            "gui": {"advanced_vehicle_list": 2},
        },
        save=ROOT / "migration/saves/community-arctic-1970.sav",
        changes={
            "GRPS": {
                **GROUP_TREE["GRPS"],
                3: {"livery.in_use": 1, "livery.colour1": 4},
            }
        },
        changed_by=played_by(1),
    ),
    # The company manager face window: simple/advanced toggle by both buttons, all four styles,
    # every part of one style up and down past both ends, toggle showing/hiding parts, click
    # beside buttons, scrolling parts, random new face twice, load empty, save/change/load,
    # face codes (valid, legacy numeric, invalid, cancelled), Cancel, and OK.
    "gui-face": Script(
        "32bpp-optimized",
        (
            choose("companies menu: open company 0", (MENUS["companies"], 11), 28),
            click("company view: open manager face", 52, 193),
            drag("face: move window clear of message popups", (468, 29), (52, 227)),
            click("face: open advanced view by title button", 97, 227),
            click("face: return to simple view by bottom button", 50, 379),
            click("face: open advanced view by bottom button", 51, 379),
            click("face: return to simple view by title button", 246, 227),
            click("face: open advanced view again", 51, 379),
            click("face: style 2 (right arrow)", 118, 243),
            click("face: style 3 (right arrow)", 118, 243),
            click("face: style 4 (right arrow)", 118, 243),
            click("face: wrap to style 1 (right arrow)", 118, 243),
            together(
                "face: wrap style left to 4 and back right to 1",
                click("", 108, 243),
                click("", 118, 243),
            ),
            unseen(click("face: click beside part buttons", 170, 261)),
            together(
                "face: Hair and Eyebrows down past 0 and up past max",
                *(
                    step
                    for y in (261, 279)
                    for step in (
                        click("", 108, y),
                        click("", 118, y),
                        click("", 118, y),
                    )
                ),
            ),
            together(
                "face: Eye colour palette down past 0 and up past max",
                click("", 108, 297),
                click("", 118, 297),
                click("", 118, 297),
            ),
            together(
                "face: Nose and Lips down past 0 and up past max",
                *(
                    step
                    for y in (333, 351)
                    for step in (
                        click("", 108, y),
                        click("", 118, y),
                        click("", 118, y),
                    )
                ),
            ),
            click(
                "face: toggle moustache on (hides nose/lips, shows moustache)",
                113,
                315,
            ),
            together(
                "face: Moustache down past 0 and up past max",
                click("", 108, 333),
                click("", 108, 333),
                click("", 118, 333),
                click("", 118, 333),
                click("", 118, 333),
            ),
            click("face: toggle moustache off (restores nose/lips)", 113, 315),
            together(
                "face: Chin, Jacket, Collar and Tie down past 0 and up past max",
                *(
                    step
                    for y in (369, 387, 405, 423)
                    for step in (
                        click("", 108, y),
                        click("", 118, y),
                        click("", 118, y),
                    )
                ),
            ),
            wheel("face: scroll parts down to glasses toggle", 170, 342, -2),
            click("face: toggle glasses on (adds glasses style row)", 113, 423),
            wheel("face: scroll parts down to glasses style", 170, 342, -2),
            together(
                "face: Glasses down past 0 and up past max",
                click("", 108, 423),
                click("", 118, 423),
                click("", 118, 423),
            ),
            drag("face: scroll parts back up by scrollbar", (245, 378), (245, 278)),
            click("face: random new face (first)", 50, 365),
            click("face: random new face (second)", 50, 365),
            click("face: load with nothing saved", 50, 398),
            click("face: save face to config", 50, 422),
            click("face: change style after save", 118, 243),
            click("face: load saved face back", 50, 398),
            together(
                "face: type valid face code",
                click("", 50, 410),
                key("", "ctrl+u"),
                text("", "default/face2:12345"),
                key("", "return"),
            ),
            together(
                "face: type legacy numeric face code",
                click("", 50, 410),
                key("", "ctrl+u"),
                text("", "123456789"),
                key("", "return"),
            ),
            together(
                "face: type invalid face code",
                click("", 50, 410),
                key("", "ctrl+u"),
                text("", "not-a-face"),
                key("", "return"),
            ),
            together(
                "face: type a valid face code and cancel",
                click("", 50, 410),
                key("", "ctrl+u"),
                text("", "default/face4:12345"),
                key("", "escape"),
            ),
            click("face: cancel without applying", 59, 439),
            click("company view: reopen manager face", 52, 193),
            together(
                "face: random new face and accept",
                click("", 467, 167),
                click("", 493, 197),
            ),
        ),
        ("CmdSetCompanyManagerFace",),
        save=SAVE,
        changes=PAUSED,
    ),
    # Company finances and infrastructure windows: opening by hotkey, re-focusing while shaded,
    # 3 s max_money rescale widening the window, toggling small/large unshaded and while shaded,
    # borrowing and repaying (interval and Ctrl+max to disabled limits), infrastructure resize/
    # wheel/scrollbar, and toggling infrastructure maintenance via console.
    "gui-finances": Script(
        "32bpp-optimized",
        (
            key("finances: open company 0 by hotkey", "f8"),
            click("finances: shade window", 404, 30),
            key("finances: re-focus shaded window by hotkey", "f8"),
            pause("finances: wait 3 s for rescale_interval to widen window", 200),
            click("finances: toggle to small size", 412, 30),
            click("finances: toggle back to large size", 272, 30),
            click("finances: shade window before toggle", 425, 30),
            click("finances: toggle size while shaded (unshades to small)", 412, 30),
            click("finances: toggle back to large size again", 272, 30),
            click("finances: borrow one interval", 74, 338),
            click("finances: borrow max with Ctrl", 74, 338, ctrl=True),
            click("finances: repay one interval", 223, 338),
            click("finances: repay max with Ctrl", 223, 338, ctrl=True),
            click("finances: open infrastructure window", 372, 338),
            drag("infrastructure: resize window smaller", (273, 465), (273, 420)),
            wheel("infrastructure: scroll down by wheel", 133, 390, -4),
            drag("infrastructure: scroll back up by scrollbar", (273, 395), (273, 372)),
            by_console(
                "turn economy.infrastructure_maintenance off",
                "setting infrastructure_maintenance 0",
            ),
            by_console(
                "turn economy.infrastructure_maintenance back on",
                "setting infrastructure_maintenance 1",
            ),
            wheel("infrastructure: scroll down to total cost bar", 133, 390, -10),
        ),
        ("CmdIncreaseLoan", "CmdDecreaseLoan", "CmdChangeSetting"),
        save=ROOT / "migration/saves/padhattan-ridge-2016.sav",
        changes={
            "DATE": {0: {"pause_mode": 1}},
            "PATS": {0: {**PAUSED_WORK, "economy.infrastructure_maintenance": 1}},
            "PLYR": {0: {"money": 6_000_000_000}},
        },
        files=CLEAR_CONSOLE,
    ),
    # Company view and buy-company windows: opening by hotkey and toolbar menus, face/livery
    # buttons, long manager name resize, company rename, HQ build/toggle/Shift-estimate/map-click/
    # View/Ctrl+View/Relocate/abort, live road build dirtying infrastructure, AI foreign company
    # view and finances, Give Money (invalid and USD / rate), hostile takeover 3 s rescale,
    # bankruptcy takeover offer (3 s skip), and completing the purchase.
    "gui-company": Script(
        "32bpp-optimized",
        (
            key("company view: open company 0 by hotkey", "f9"),
            click("company 0: open manager face editor", 52, 193),
            click("company 0: close manager face editor", 422, 30),
            click("company 0: open colour scheme window", 156, 193),
            click("company 0: close colour scheme window", 6, 207),
            type_in(
                "company 0: rename president to long multi-line name",
                (260, 193),
                "Archibald Bartholomew Wellington III",
            ),
            type_in("company 0: rename company", (364, 213), "Acme Freight"),
            click("company 0: lower Build HQ button", 368, 48),
            click("company 0: raise Build HQ button", 368, 48),
            click("company 0: lower Build HQ button again", 368, 48),
            with_held(
                "shift",
                click(
                    "company 0: Shift+click tile estimates HQ and keeps tool active",
                    500,
                    320,
                ),
            ),
            click("company 0: build HQ on flat tile", 500, 320),
            click("company 0: close before clicking HQ on map", 6, 30),
            click("map: click HQ tile to reopen company 0", 500, 320),
            click("company 0: click View HQ to scroll viewport", 368, 282),
            click(
                "company 0: Ctrl+click View HQ for extra viewport",
                368,
                282,
                ctrl=True,
            ),
            click("company 0: close extra viewport", 6, 30),
            click("company 0: lower Relocate HQ button", 368, 296),
            key("company 0: Escape aborts Relocate HQ", "escape"),
            click("company 0: lower Relocate HQ button again", 368, 296),
            click("company 0: relocate HQ to nearby flat tile", 380, 180),
            click("company 0: open infrastructure details", 368, 366),
            together(
                "company 0: open road toolbar and select autoroad",
                choose("", (MENUS["roads"], 11), 33),
                key("", "3"),
            ),
            drag(
                "company 0: build road while infrastructure window is open",
                (540, 260),
                (490, 285),
                wait=2,
            ),
            pause("company 0: wait 1 s for infrastructure redraw_interval", 70),
            key("close company 0 and road toolbar", "delete"),
            choose("companies menu: open AI company 1", (MENUS["companies"], 11), 38),
            choose(
                "finances menu: open AI company 1 finances",
                (MENUS["finances"], 11),
                38,
            ),
            click("company 1: close finances window", 220, 30),
            click("company 1: open hostile takeover dialog", 368, 184),
            together(
                "company 1: give money ignores empty/non-numeric input",
                click("", 368, 198),
                key("", "return"),
            ),
            type_in(
                "company 1: give oversized USD amount clamps to u64::MAX / rate",
                (368, 198),
                "99999999999999999999",
            ),
            click("dismiss give money error popup", 188, 211),
            type_in("company 1: give 50000 USD (25000 base)", (368, 198), "50000"),
            pause(
                "buy company (hostile): wait 3 s for rescale_interval to lower quote",
                200,
            ),
            click("buy company (hostile): click No to close", 153, 365),
            together(
                "unpause ~20 ticks for bankruptcy takeover offer then pause",
                key("", "f1", wait=40),
                key("", "f1", wait=10),
            ),
            unseen(
                pause(
                    "buy company (bankrupt): wait 3 s (skips rescale)",
                    200,
                )
            ),
            click("buy company (bankrupt): click No to close", 179, 205),
            click("close dummy AI debug window", 19, 44),
            click("company 1: reopen hostile takeover dialog", 368, 184),
            click("buy company: click Yes to buy company 1", 225, 365),
        ),
        (
            "CmdRenamePresident",
            "CmdRenameCompany",
            "CmdBuildObject",
            "CmdBuildLongRoad",
            "CmdGiveMoney",
            "CmdBuyCompany",
            "CmdPause",
        ),
        settings={"news_display": {"company_info": "off"}},
        save=COMPANIES_SAVE,
        changes={
            "DATE": {0: {"pause_mode": 1}},
            "PATS": {
                0: {
                    **PAUSED_WORK,
                    "economy.infrastructure_maintenance": 1,
                    "economy.give_money": 1,
                    "locale.currency": 1,
                }
            },
            "PLYR": {
                0: {"money": 2_000_000},
                1: {
                    "money": -50_000,
                    "bankrupt_asked": 2,
                    "bankrupt_timeout": 0,
                    "bankrupt_value": 50_000,
                },
            },
        },
    ),
    # Hostile takeover across locks, aqueduct, ship depots, canals, OBJECT_OWNED_LAND,
    # plain rail, airport, docks, road stops, objects and industry exclusivity/founder roles.
    "gui-takeover-water": Script(
        "32bpp-optimized",
        (
            key("open cheats to switch to company 1", "ctrl+alt+c"),
            click("cheats: switch to company 1 (+)", 17, 63),
            click("cheats: close", 6, 28),
            at_tile(
                key("open landscaping toolbar at (138, 111)", "l"),
                138,
                111,
            ),
            key("landscaping: choose purchase land", "u"),
            click(
                "main view: buy land at (138, 112) as company 1",
                *tile_at(0, 1),
            ),
            key("close landscaping toolbar", "delete"),
            key("open cheats to switch back to company 0", "ctrl+alt+c"),
            click("cheats: switch back to company 0 (-)", 7, 63),
            click("cheats: close", 6, 28),
            choose("companies menu: open AI company 1", (MENUS["companies"], 11), 38),
            click("company 1: open hostile takeover dialog", 368, 184),
            click("buy company: click Yes to buy company 1", 225, 365),
            key("company 0: open company view", "f9"),
            click("company 0: open infrastructure details", 368, 132),
            at_tile(
                choose(
                    "road menu: open road toolbar at town bridge (195, 16)",
                    (MENUS["roads"], 11),
                    33,
                ),
                195,
                16,
            ),
            key("road toolbar: choose road bridge", "b"),
            drag(
                "main view: attempt slower bridge over town road bridge",
                tile_at(-1, 0),
                tile_at(1, 0),
            ),
            click("bridges: choose wooden bridge (slower than town bridge)", 430, 304),
            click("error message: close town bridge downgrade refusal", 219, 430),
            key("close road toolbar", "delete"),
            at_tile(
                key("open landscaping toolbar at west edge (2, 120)", "l"),
                2,
                120,
            ),
            key("landscaping: choose raise land", "w"),
            click("main view: raise corner (2, 120)", 320, 224),
            click("main view: raise corner (2, 121)", 352, 240),
            click("main view: raise corner (3, 120)", 288, 240),
            click("main view: raise corner (3, 121)", 320, 256),
            key("close landscaping toolbar", "delete"),
            choose(
                "waterways menu: open waterways toolbar for edge lock check",
                (MENUS["waterways"], 11),
                28,
            ),
            key("waterways toolbar: choose lock for map-edge refusal", "2"),
            click(
                "main view: attempt lock with lower end on map edge (0, 120)",
                *tile_at(-1, 0),
            ),
            click("error message: close edge lock refusal", 219, 430),
            key("close waterways toolbar", "delete"),
            together(
                "unpause ~10 rounds for CheckCaches then pause",
                key("", "f1", wait=15),
                key("", "f1", wait=5),
            ),
        ),
        (
            "CmdBuildObjectArea",
            "CmdBuyCompany",
            "CmdBuildBridge",
            "CmdLevelLand",
            "CmdBuildLock",
            "CmdPause",
        ),
        settings={"news_display": {"company_info": "off"}},
        save=WATER_STRUCTURES_SAVE,
        changes={
            "DATE": {0: {"pause_mode": 1}},
            "VIEW": {0: {"zoom": 2}},
            "PATS": {
                0: {
                    **PAUSED_WORK,
                    "economy.infrastructure_maintenance": 1,
                    "difficulty.max_no_competitors": 0,
                }
            },
            "PLYR": {0: {"money": 50_000_000}},
            "INDY": {
                0: {"founder": 1, "exclusive_supplier": 1, "exclusive_consumer": 1},
                1: {"exclusive_supplier": 1},
            },
        },
        files=CLEAR_CONSOLE,
        check_save=lambda path: _check_takeover_water(path),
    ),
    # Hostile takeover across plain rail, signals, rail/road bridges, rail tunnels, crossings,
    # depots, stations and objects on a mature 4-company network.
    "gui-takeover-rail": Script(
        "32bpp-optimized",
        (
            choose("companies menu: open AI company 2", (MENUS["companies"], 11), 52),
            click("company 2: open hostile takeover dialog", 368, 184),
            click("buy company 2: click Yes", 225, 365),
            choose("companies menu: open AI company 1", (MENUS["companies"], 11), 38),
            click("company 1: open hostile takeover dialog", 368, 184),
            click("buy company 1: click Yes", 225, 365),
            key("company 0: open company view", "f9"),
            click("company 0: open infrastructure details", 368, 132),
            together(
                "unpause ~10 rounds for CheckCaches then pause",
                key("", "f1", wait=15),
                key("", "f1", wait=5),
            ),
        ),
        ("CmdBuyCompany", "CmdPause"),
        settings={"news_display": {"company_info": "off"}},
        save=BUSY_SAVE,
        changed_by=_takeover_rail_save,
        files=CLEAR_CONSOLE,
        check_save=lambda path: _check_takeover_rail(path),
    ),
    # Bankruptcy across an owned road waypoint (becoming unowned road), OBJECT_OWNED_LAND (cleared),
    # locks, aqueduct, ship depots, canals, rail, airport, docks, road stops and industry roles.
    "gui-bankrupt-water": Script(
        "32bpp-optimized",
        (
            key("open cheats to switch to company 1", "ctrl+alt+c"),
            click("cheats: switch to company 1 (+)", 17, 63),
            click("cheats: close", 6, 28),
            at_tile(
                key("open road toolbar by autoroad key at (138, 111)", "j"),
                138,
                111,
            ),
            drag(
                "main view: build 3-tile road (138..140, 111) as company 1",
                tile_at(0, 0),
                tile_at(2, 0),
            ),
            key("road toolbar: choose road waypoint", "9"),
            click(
                "main view: build road waypoint at (139, 111) as company 1",
                *tile_at(1, 0),
            ),
            key("open landscaping toolbar", "l"),
            key("landscaping: choose purchase land", "u"),
            click(
                "main view: buy land at (138, 112) as company 1",
                *tile_at(0, 1),
            ),
            key("close toolbars", "delete"),
            key("open cheats to switch back to company 0", "ctrl+alt+c"),
            click("cheats: switch back to company 0 (-)", 7, 63),
            click("cheats: close", 6, 28),
            together(
                "unpause ~30 rounds across month-end bankruptcy then pause",
                key("", "f1", wait=30),
                key("", "f1", wait=5),
            ),
        ),
        (
            "CmdBuildLongRoad",
            "CmdBuildRoadWaypoint",
            "CmdBuildObjectArea",
            "CmdPause",
            "CmdCompanyCtrl",
        ),
        settings={"news_display": {"company_info": "off"}},
        save=WATER_STRUCTURES_SAVE,
        changed_by=_bankrupt_water_save,
        files={
            **CLEAR_CONSOLE,
            "hotkeys.cfg": "[roadtoolbar]\nautoroad = 3,GLOBAL+J\n",
        },
        check_save=lambda path: _check_bankrupt_water(path),
    ),
    # Company view, finances, and infrastructure in Hebrew (right-to-left) with wallclock units
    # and tram infrastructure.
    "gui-company-right-to-left": Script(
        "32bpp-optimized",
        (
            together(
                "build tram tracks so company 0 has tram infrastructure",
                choose("", (136, 11), 33),
                key("", "3"),
                drag("", (200, 300), (140, 330)),
                key("", "delete"),
            ),
            key("company view: open company 0 in Hebrew", "f9"),
            key("finances: open company 0 in Hebrew", "f8"),
            click("finances: open infrastructure in Hebrew", 72, 338),
            wheel(
                "infrastructure: scroll down to see Tram pieces and Total bar",
                140,
                410,
                -10,
            ),
        ),
        ("CmdBuildLongRoad",),
        settings={"misc": {"language": "hebrew.lng"}},
        save=ROOT / "migration/saves/own-scripts-april.sav",
        newgrf_trams=True,
        changes={
            "PATS": {
                0: {
                    "economy.timekeeping_units": 1,
                    "economy.infrastructure_maintenance": 1,
                }
            },
            "PLYR": {0: {"inaugurated_year_calendar": 2040}},
        },
        changed_by=played_by(0),
    ),
    # NewGRF settings from the world generation window: filter, keys, wheel and scrollbars,
    # adding, moving and removing by button, double click and drag, a duplicate GRF ID,
    # presets saved, chosen, overwritten and deleted, two and three columns, and closing.
    "gui-newgrf-settings": Script(
        "32bpp-optimized",
        (
            click("title menu: open world generation", 511, 262),
            click("world generation: open NewGRF settings", 659, 469),
            text("filter: type Versioned to check version order", "Versioned"),
            click("available: select first Versioned (0xFFFFFFFF before 1)", 350, 434),
            key("available: move down to second Versioned", "down"),
            click("filter: clear with cancel button", 562, 410),
            click("available: select Alpha Trains", 350, 434),
            key("available: down to Bravo Wagons (no description)", "down"),
            key("available: page down", "page down"),
            key("available: end to Zulu Signals", "end"),
            key("available: up from last", "up"),
            key("available: page up", "page up"),
            key("available: home to Alpha Trains", "home"),
            wheel("available: scroll down by wheel", 350, 470, -3),
            drag("available: scroll by scrollbar", (562, 465), (562, 510)),
            wheel("available: scroll back up by wheel", 350, 470, 8),
            click("available: add Alpha Trains by button", 353, 546),
            click(
                "active: select Alpha Trains to inspect default parameters", 350, 266
            ),
            double_click("available: add Bravo Wagons by double click", 350, 434),
            drag(
                "available: drag Charlie Roads to empty last active row",
                (350, 434),
                (350, 290),
                wait=40,
            ),
            drag(
                "available: drag Delta Ships to middle of active list",
                (360, 434),
                (350, 278),
            ),
            click("available: add Duplicate Alpha by button", 353, 546),
            click("available: try adding Duplicate Beta (duplicate GRF ID)", 353, 546),
            click("close duplicate GRF ID error", 380, 369),
            key("available: end to last file (Zulu Signals)", "end"),
            click("available: add last file (selects previous)", 353, 546),
            key("available: home to top", "home"),
            double_click("available: add Echo Planes", 350, 446),
            double_click("available: add Foxtrot Stations", 350, 446),
            wheel("active: scroll down by wheel", 350, 295, -2),
            drag("active: scroll by scrollbar", (562, 295), (562, 265)),
            click("active: select Delta Ships (row 1)", 350, 278),
            click("active: move up by button", 425, 348),
            click("active: move down by button", 425, 360),
            drag("active: drag row 1 down to row 4", (350, 278), (350, 314)),
            drag("active: drag row 4 up to row 2", (350, 314), (350, 290)),
            wheel("active: scroll to show empty last row", 350, 295, -3),
            drag("active: drag onto empty last row", (350, 302), (350, 326)),
            click("active: select middle item to remove", 350, 278),
            click("active: remove middle item by button", 328, 354),
            double_click("active: remove item by double click", 350, 266),
            drag(
                "active: remove by dragging over available list", (350, 266), (350, 470)
            ),
            click("active: select last item", 350, 314),
            click("active: remove last item (selects previous)", 328, 354),
            click("presets: open save preset for first", 351, 229),
            together(
                "save preset: type first and save",
                text("", "first"),
                click("", 505, 432),
            ),
            double_click("available: add Golf Bridges", 350, 446),
            click("presets: open save preset for second", 351, 229),
            together(
                "save preset: type second and save",
                text("", "second"),
                click("", 505, 432),
            ),
            choose("presets: choose None (clear active list)", (465, 217), 229),
            choose("presets: choose first", (465, 217), 241),
            click("presets: open save preset to overwrite second", 351, 229),
            click("save preset: select second in list", 490, 362),
            click("save preset: overwrite second", 505, 432),
            choose(
                "presets: choose None before checking overwritten second",
                (465, 217),
                229,
            ),
            choose("presets: reload overwritten second", (465, 217), 253),
            click("presets: delete second", 500, 229),
            together(
                "filter: type Invalid to inspect incompatible file",
                click("", 444, 410),
                text("", "Invalid"),
            ),
            click("available: select Invalid Version", 350, 434),
            click("filter: clear filter", 562, 410),
            drag(
                "NewGRF settings: move left to make room for three columns",
                (511, 196),
                (260, 196),
            ),
            drag(
                "NewGRF settings: resize wide for three columns", (498, 571), (980, 620)
            ),
            drag(
                "NewGRF settings: resize small for two columns", (973, 613), (300, 400)
            ),
            click("NewGRF settings: close (applies to newgame config)", 22, 196),
        ),
        settings={
            **LARGE_SCREEN,
            "gui": {"newgrf_show_old_versions": "true"},
            "network": {"participate_survey": "no"},
        },
        loads=False,
        saveless=True,
        networked=True,
        without=("baseset/opntitle.dat",),
        files=newgrf_settings.SETTINGS_FILES,
    ),
    # NewGRF parameter window with Action 14 metadata and without, then read-only.
    "gui-newgrf-parameters": Script(
        "32bpp-optimized",
        (
            choose("settings menu: NewGRF settings", (52, 11), 58),
            click("NewGRF settings: select Action 14 file", 150, 122),
            click("NewGRF settings: set parameters (Action 14)", 427, 402),
            click("parameters: toggle bool switch", 85, 159),
            click("parameters: open full choice dropdown", 85, 177),
            click("parameters: close dropdown by its own button", 85, 177),
            click("parameters: reopen full choice dropdown", 85, 177),
            click("parameters: choose Fast from dropdown", 85, 210),
            click("parameters: increase partial range arrow", 90, 195, wait=2),
            pause("parameters: arrow raised by its timer", 15),
            click("parameters: decrease partial range arrow", 80, 195),
            double_click("parameters: open query string for partial range", 180, 195),
            together(
                "parameters: type a number too large and accept",
                key("", "ctrl+a"),
                text("", "999999999"),
                key("", "return"),
            ),
            click("parameters: select dummy unnamed parameter 4", 180, 213),
            click("parameters: increase dummy parameter 4", 90, 213),
            click("parameters: reset Action 14 parameters", 87, 335),
            click("parameters: toggle bool on before read-only check", 85, 159),
            click("parameters: increase partial range before read-only check", 90, 195),
            click("parameters: close Action 14 parameter window", 76, 143),
            click("NewGRF settings: select plain file", 150, 134),
            click("NewGRF settings: set parameters (plain)", 427, 402),
            click("plain parameters: increase parameter count to 1", 92, 161),
            click("plain parameters: increase parameter count to 2", 92, 161),
            click("plain parameters: increase parameter 1 value", 90, 181),
            double_click(
                "plain parameters: open query string for parameter 2", 180, 199
            ),
            together(
                "plain parameters: type 42 for parameter 2",
                key("", "ctrl+a"),
                text("", "42"),
                key("", "return"),
            ),
            click("plain parameters: decrease parameter count to 1", 80, 161),
            click("plain parameters: reset parameters", 87, 323),
            click("plain parameters: increase parameter count to 1 again", 92, 161),
            click("plain parameters: close plain parameter window", 76, 143),
            click("NewGRF settings: apply parameter changes", 516, 408),
            click("confirmation: accept parameter changes", 367, 275),
            click("NewGRF settings: close editable window", 78, 52),
            by_console(
                "disable scenario developer for read-only view",
                "setting scenario_developer false",
            ),
            choose("settings menu: reopen NewGRF settings read-only", (52, 11), 58),
            click("read-only: select Action 14 file", 150, 122),
            click("read-only: view Action 14 parameters", 472, 408),
            unseen(click("read-only: bool ignores click", 85, 159)),
            unseen(click("read-only: reset ignores click", 87, 335)),
            click("read-only: close Action 14 parameters", 76, 143),
            click("read-only: select plain file", 150, 134),
            click("read-only: view plain parameters", 472, 408),
            unseen(click("read-only: numpar inc ignores click", 92, 161)),
            click("read-only: close plain parameters", 76, 143),
            click("read-only: close NewGRF settings", 78, 52),
        ),
        settings={"gui": {"scenario_developer": "true"}},
        changed_by=newgrf_settings.save_with_newgrfs(newgrf_settings.PARAM_ROWS),
        files={**CLEAR_CONSOLE, **newgrf_settings.PARAM_FILES},
    ),
    # Applying NewGRF changes in a game: startup error, upgrade, compatible match,
    # palette toggle, missing content without a network, Close without applying, No then Yes.
    "gui-newgrf-apply": Script(
        "32bpp-optimized",
        (
            unseen(
                Step(
                    "the content peer listens",
                    "listen",
                    (),
                    (f"listen content {gui_network.CONTENT}",),
                    1,
                )
            ),
            click("close startup compatible NewGRF notice", 188, 225),
            click("close startup fatal NewGRF error", 188, 215),
            choose("settings menu: NewGRF settings", (52, 11), 58),
            click("active: select Error Report", 150, 122),
            click("active: select Upgradeable (32bpp, v1, param 42)", 150, 134),
            click("active: select Breaking Upgrade (v1, param 33)", 150, 146),
            click("active: select Compatible Match", 150, 158),
            click("active: select Upgradeable to toggle palette", 150, 134),
            click("toggle 32bpp palette before closing without apply", 427, 414),
            click("NewGRF settings: close without applying", 78, 52),
            choose("settings menu: reopen NewGRF settings", (52, 11), 58),
            click("active: select Upgradeable (palette unchanged)", 150, 134),
            played(
                click("find missing content online", 304, 408),
                serve(
                    "content",
                    content_protocol.info(
                        content_protocol.NEWGRF,
                        1,
                        100,
                        b"Compatible Match",
                        uid=int.from_bytes(b"NACP", "big"),
                        md5=b"\x11" * 16,
                    ),
                ),
                "hang up content",
            ),
            click("close content window", 11, 29),
            click("upgrade active NewGRFs", 328, 210),
            click("active: inspect upgraded Upgradeable (32bpp, param kept)", 150, 134),
            click("toggle upgraded 32bpp palette to Default 32bpp", 427, 414),
            click("active: inspect upgraded Breaking Upgrade (param reset)", 150, 146),
            click("active: select Error Report to remove", 150, 122),
            click("active: remove Error Report", 133, 210),
            click("available: select Added Later", 150, 290),
            click("available: add Added Later", 158, 402),
            click("apply changes: open confirmation", 516, 408),
            click("confirmation: answer No", 272, 275),
            click("apply changes: open confirmation again", 516, 408),
            click("confirmation: answer Yes", 367, 275),
            click("NewGRF settings: close after apply", 78, 52),
        ),
        settings={
            "gui": {"scenario_developer": "true"},
            "network": {"participate_survey": "no"},
        },
        changed_by=newgrf_settings.save_with_newgrfs(newgrf_settings.APPLY_ROWS),
        files=newgrf_settings.APPLY_FILES,
        networked=True,
        # PACKET_CONTENT_CLIENT_INFO_EXTID_MD5 (0x03), count 1, CONTENT_TYPE_NEWGRF (0x02),
        # byteswapped GRFID b"NACP" (0x4e414350 LE -> 5043414e), original_md5sum (0x11 * 16).
        sends=("content 19000301025043414e" + "11" * 16,),
    ),
    # Rescanning NewGRFs after `-Q`: first scan with nothing selected, second scan closing
    # an active readme after clicking below the filtered available list, then 255-file preset + 1.
    "gui-newgrf-rescan": Script(
        "32bpp-optimized",
        (
            click("close startup missing-NewGRF error", 188, 225),
            choose("settings menu: NewGRF settings", (52, 11), 58),
            click("first rescan with nothing selected", 304, 396),
            together(
                "filter: type Zebra to leave one available file",
                click("", 249, 266),
                text("", "Zebra"),
            ),
            click("active: select Found Alpha", 150, 122),
            click("active: open Found Alpha readme", 515, 370),
            drag(
                "readme: move to top-right above NewGRF settings", (320, 187), (500, 32)
            ),
            click(
                "available: click below last row (clears active_sel, keeps readme)",
                150,
                350,
            ),
            click("second rescan (callback closes readme)", 304, 396),
            click("filter: clear with cancel button", 367, 266),
            choose("presets: load 254-file preset", (270, 73), 97),
            click("available: select 255th file (Found Alpha)", 150, 290),
            click("available: add 255th file (succeeds at limit)", 158, 402),
            click("available: try adding 256th file (too many NewGRFs)", 158, 402),
            click("close too-many-NewGRFs error", 188, 225),
            click("NewGRF settings: close", 78, 52),
        ),
        settings={
            "gui": {"scenario_developer": "true"},
            "preset-full": newgrf_settings.RESCAN_PRESET,
        },
        changed_by=newgrf_settings.save_with_newgrfs(newgrf_settings.RESCAN_ROWS),
        files=newgrf_settings.RESCAN_FILES,
        skip_newgrf_scan=True,
    ),
    # NewGRF settings and parameters in Hebrew (RTL): two and three columns, warning sign,
    # and parameter arrows/limits from right to left.
    "gui-newgrf-right-to-left": Script(
        "32bpp-optimized",
        (
            key("pause the game", "pause"),
            click("close startup RTL NewGRF error", 643, 359),
            choose("settings menu: NewGRF settings", (803, 11), 58),
            click("active: select Warning GRF in two-column RTL", 630, 266),
            drag(
                "NewGRF settings: move right for three columns", (512, 196), (750, 196)
            ),
            drag(
                "NewGRF settings: resize wide for three-column RTL",
                (506, 571),
                (40, 620),
            ),
            click("available: select Available RTL in three-column RTL", 800, 254),
            click("active: select RTL Parameters in three-column RTL", 510, 278),
            click("NewGRF settings: open parameters in RTL", 290, 594),
            click("RTL parameters: toggle bool switch", 746, 303),
            click("RTL parameters: open Choice dropdown", 746, 321),
            click("RTL parameters: choose Third from dropdown", 746, 354),
            click("RTL parameters: decrease Arrows to 1", 750, 339, wait=2),
            pause("RTL parameters: decrease arrow raised by timer", 15),
            click("RTL parameters: decrease Arrows to minimum", 750, 339),
            click("RTL parameters: increase Arrows to 1", 740, 339, wait=2),
            pause("RTL parameters: increase arrow raised by timer", 15),
            click("RTL parameters: increase Arrows to 2", 740, 339),
            click("RTL parameters: increase Arrows to maximum", 740, 339),
            click("RTL parameters: close parameters window", 755, 287),
            drag(
                "NewGRF settings: resize back to two-column RTL", (40, 620), (506, 571)
            ),
            click("NewGRF settings: close in RTL", 993, 196),
        ),
        settings={
            "misc": {**LARGE_SCREEN["misc"], "language": "hebrew.lng"},
            "gui": {"scenario_developer": "true"},
            "newgrf": {"rtl-warn.grf": "", "rtl-params.grf": "0 1 2"},
        },
        seed=1518,
        files=newgrf_settings.RTL_FILES,
    ),
    # Link graph overlay and legend window: company/cargo filtering, tooltips (unidirectional,
    # asymmetric bidirectional with back_time, bidirectional used, unused), neutral dashed links,
    # colour schemes, smallmap SMT_LINKSTATS facade, and company bankruptcy invalidation.
    "gui-linkgraph-overlay": Script(
        "32bpp-optimized",
        (
            tool("map menu: open the cargo flow legend", "map", 48),
            # Hover enabled company 0, disabled company 4, and cargo Passengers (OnTooltip).
            move("legend: hover enabled company", 65, 46, 50),
            move("legend: hover disabled company", 83, 60, 50),
            move("legend: hover cargo passengers", 126, 46, 50),
            # Toggle individual company and cargo, then None/All and close/reopen (SetOverlay).
            click("legend: toggle company 0", 65, 46),
            click("legend: toggle cargo passengers", 126, 46),
            click("legend: close to test SetOverlay restore", 6, 30),
            tool("map menu: reopen the cargo flow legend", "map", 48),
            click("legend: companies none", 83, 129),
            click("legend: cargoes none", 151, 129),
            click("legend: companies all", 83, 117),
            click("legend: cargoes all", 151, 117),
            # Station 4 (101, 57): multi-cargo links, steep/shallow orientations, edge clipping.
            together(
                "jump to station 4",
                by_console("", "scrollto 101 57"),
                pause("", 60),
            ),
            # Filter to company 2 + mail and hover unidirectional 250 -> 4.
            click("legend: companies none for mail", 83, 129),
            click("legend: select company 2", 101, 46),
            click("legend: cargoes none for mail", 151, 129),
            click("legend: select mail", 126, 60),
            move("main view: hover unidirectional 250 -> 4", 272, 157, 60),
            # Restore All companies and All cargoes, then hover asymmetric 34 <-> 38.
            click("legend: restore all companies", 83, 117),
            click("legend: restore all cargoes", 151, 117),
            move("main view: hover asymmetric 34 <-> 38", 505, 220, 60),
            # Station 193 (28, 5): bidirectional used 193 <-> 255 (return + averaged time)
            # and an unused link (no tooltip).
            together(
                "jump to station 193",
                by_console("", "scrollto 28 5"),
                pause("", 60),
            ),
            move("main view: hover bidirectional 193 <-> 255", 305, 227, 60),
            move("main view: hover unused link (no tooltip)", 410, 340, 60),
            # Station 46 (35, 61): neutral dashed link 46 -> 40 with only company 0 selected.
            together(
                "jump to station 46",
                by_console("", "scrollto 35 61"),
                pause("", 60),
            ),
            click("legend: companies none for neutral", 83, 129),
            click("legend: select company 0 only", 65, 46),
            click("legend: companies none hides neutral links and dots", 83, 129),
            # Cycle gui.linkgraph_colours through schemes 1, 2, 3.
            click("legend: companies all for schemes", 83, 117),
            by_console("colour scheme 1", "set gui.linkgraph_colours 1"),
            by_console("colour scheme 2", "set gui.linkgraph_colours 2"),
            by_console("colour scheme 3", "set gui.linkgraph_colours 3"),
            # Smallmap SMT_LINKSTATS facade: scroll, zoom, toggle legend cargo, change scheme.
            key("open the small map", "f4"),
            click("small map: switch to link stats", 407, 425),
            drag("small map: scroll", (240, 270), (190, 240), button=RIGHT),
            click("small map: zoom out", 363, 425),
            click("small map: toggle passengers in legend", 40, 396),
            by_console("colour scheme 0 for smallmap", "set gui.linkgraph_colours 0"),
            click("close the small map", 6, 144),
            # Bankruptcy: unpause across Feb 28 -> Mar 1 so company 1 goes bankrupt.
            click("main toolbar: unpause for bankruptcy", 10, 11),
            pause("company 1 goes bankrupt and legend disables its button", 180),
        ),
        commands=("CmdPause", "CmdCompanyCtrl"),
        settings={"news_display": {"company_info": "off"}},
        save=BUSY_SAVE,
        files=CLEAR_CONSOLE,
        changed_by=linkgraph_bankrupt,
    ),
    # Link graph overlay and legend in Hebrew (RTL) with wallclock units and left-hand traffic.
    "gui-linkgraph-right-to-left": Script(
        "32bpp-optimized",
        (
            choose("map menu: open the cargo flow legend", (545, 11), 48),
            move("legend RTL: hover enabled company", 575, 46, 50),
            move("legend RTL: hover cargo", 513, 46, 50),
            click("legend RTL: select company 0", 575, 46),
            click("legend RTL: all cargoes", 488, 117),
            together(
                "jump to station 193",
                by_console("", "scrollto 28 5"),
                pause("", 60),
            ),
            move("main view RTL: hover 193 <-> 255", 305, 227, 60),
            click("legend RTL: close to test SetOverlay restore", 633, 30),
            choose("map menu: reopen the cargo flow legend", (545, 11), 48),
        ),
        settings={
            "misc": {"language": "hebrew.lng"},
            "gui": {"linkgraph_colours": 2},
        },
        save=BUSY_SAVE,
        files=CLEAR_CONSOLE,
        changed_by=played_by(2),
        changes={"PATS": {0: {"economy.timekeeping_units": 1, "vehicle.road_side": 0}}},
    ),
    # Small map window: all seven modes, colour schemes, tram-only tiles, blinking industry
    # highlight, heightmap/name toggles, and legend enable/disable/solo on an Arctic map.
    "gui-smallmap-modes": Script(
        "32bpp-optimized",
        (
            menu("trams"),
            click("trams menu: choose Narrow trams", 500, 53),
            at_tile(key("tram toolbar: choose autotram", "3"), 171, 143),
            drag(
                "autotram: build a tram-only strip on empty grass",
                tile_at(-2, 0),
                tile_at(3, 0),
            ),
            key("close the tram toolbar", "delete"),
            tool("map menu: open the small map", "map", 28),
            by_console(
                "contour: switch to dark green colour scheme",
                "set gui.smallmap_land_colour 1",
            ),
            by_console(
                "contour: switch to violet colour scheme",
                "set gui.smallmap_land_colour 2",
            ),
            by_console(
                "contour: restore green colour scheme",
                "set gui.smallmap_land_colour 0",
            ),
            click("small map: switch to vehicles mode", 451, 289),
            click("small map: switch to industries mode", 473, 289),
            click("industries: toggle heightmap background on", 81, 329),
            click("industries: toggle industry names on", 155, 329),
            move("industries: hover Farm in legend to start highlight", 40, 293, 4),
            pause("industries: wait 450ms for blink off", 27),
            pause("industries: wait 450ms for blink back on", 27),
            move("industries: move off legend to stop highlight", 242, 158),
            click("small map: switch to link stats mode", 407, 311),
            click("link stats: toggle heightmap off for routes background", 81, 329),
            click("link stats: toggle heightmap on for contour background", 81, 329),
            click(
                "link stats: disable all cargoes leaving saturation rows enabled",
                33,
                329,
            ),
            click("link stats: enable all cargoes", 9, 329),
            click("small map: switch to routes mode", 429, 311),
            click("routes: zoom out to 2x across all station types", 363, 311),
            click("small map: switch to vegetation mode", 451, 311),
            click("small map: switch to owners mode", 473, 311),
            click("owners: toggle heightmap off", 81, 329),
            by_console(
                "owners: switch to dark green colour scheme",
                "set gui.smallmap_land_colour 1",
            ),
            click("owners: toggle heightmap back on", 81, 329),
            by_console(
                "owners: take minimap screenshot with show height on",
                "screenshot minimap owners-heightmap",
            ),
            click("owners: toggle one company off to reveal heightmap", 40, 305),
            with_ctrl(click("owners: Ctrl+click to solo a company", 40, 311)),
            with_ctrl(
                click("owners: Ctrl+click again to restore all companies", 40, 311)
            ),
            click("owners: disable all companies", 33, 329),
            click("owners: enable all companies", 9, 329),
            click("small map: return to contours mode", 429, 289),
        ),
        commands=("CmdBuildLongRoad",),
        settings={"misc": {"screenshot_format": "bmp"}},
        save=ROOT / "migration/saves/community-arctic-1970.sav",
        newgrf_trams=True,
        changed_by=played_by(0),
        files=CLEAR_CONSOLE,
        screenshots=("owners-heightmap.bmp",),
    ),
    # Small map window: all five zoom levels, wheel zoom and SWS_OFF, left/right drag and
    # clamping, recentering, resize reflow, persistent state, industry chain sync, and
    # bankruptcy invalidation.
    "gui-smallmap-interactions": Script(
        "32bpp-optimized",
        (
            key("open the small map by hotkey", "f4"),
            click("small map: zoom out to 2x", 363, 293),
            click("small map: zoom out to 4x", 363, 293),
            click("small map: zoom out to 6x", 363, 293),
            click("small map: zoom out to 8x (disables zoom out)", 363, 293),
            unseen(click("small map: zoom out disabled at 8x", 363, 293)),
            click("small map: zoom in to 6x", 363, 271),
            click("small map: zoom in to 4x", 363, 271),
            click("small map: zoom in to 2x", 363, 271),
            click("small map: zoom in to 1x (disables zoom in)", 363, 271),
            unseen(click("small map: zoom in disabled at 1x", 363, 271)),
            wheel("small map: wheel zoom out at off-centre pixel", 120, 100, -1),
            wheel("small map: wheel zoom in at off-centre pixel", 120, 100, 1),
            by_console(
                "disable scrollwheel scrolling (SWS_OFF)",
                "set gui.scrollwheel_scrolling 2",
            ),
            unseen(wheel("small map: wheel ignored under SWS_OFF", 120, 100, -1)),
            by_console(
                "restore scrollwheel scrolling", "set gui.scrollwheel_scrolling 0"
            ),
            click("small map: left-click moves main viewport", 100, 90),
            drag(
                "small map: left-drag pans main viewport",
                (100, 90),
                (350, 210),
                button=LEFT,
            ),
            drag(
                "small map: right-drag past bottom-right boundary",
                (400, 230),
                (20, 50),
                button=RIGHT,
            ),
            drag(
                "small map: right-drag past top-left boundary",
                (20, 50),
                (460, 250),
                button=RIGHT,
            ),
            click("small map: recenter on main viewport", 385, 271),
            drag(
                "small map: resize narrow to reflow legend rows",
                (477, 329),
                (355, 329),
            ),
            drag(
                "small map: resize wider to reflow legend rows",
                (427, 329),
                (600, 329),
            ),
            click("small map: toggle town names off", 508, 311),
            click("small map: close via closebox", 6, 30),
            key("reopen small map by hotkey (preserves town names off)", "f4"),
            tool("industries menu: open industry chain", "industries", 38),
            click(
                "industry chain: notify small map to sync displayed industries",
                57,
                193,
            ),
            click("small map: click legend industry to break chain link", 40, 263),
            click(
                "industry chain: bring forward to show notify button raised", 503, 100
            ),
            click("industry chain: close via closebox", 19, 44),
            click("small map: switch to owners mode", 473, 293),
            click("small map: close in owners mode via closebox", 6, 30),
            key("reopen small map by hotkey (preserves owners mode)", "f4"),
            click("main toolbar: unpause for company 1 bankruptcy", 10, 11),
            pause("company 1 goes bankrupt and owner legend updates live", 180),
        ),
        commands=("CmdPause", "CmdCompanyCtrl"),
        settings={"news_display": {"company_info": "off"}},
        save=BUSY_SAVE,
        changed_by=lambda save: newgrf_cargo.extra_cargoes_save(
            linkgraph_bankrupt(save)
        ),
        files={
            **CLEAR_CONSOLE,
            f"newgrf/{newgrf_cargo.EXTRA_FILENAME}": newgrf_cargo.extra_cargoes(),
        },
    ),
    # Small map window on a 64x64 Tropic map with freeform_edges=false: height legend rebuild
    # via CHT_EDIT_MAX_HL, Tropic vegetation colours, and industry legend controls.
    "gui-smallmap-climates": Script(
        "32bpp-optimized",
        (
            click("dismiss bank placement message", 188, 206),
            tool("map menu: open the small map", "map", 28),
            drag(
                "small map: right-drag toward (0,0) border at zoom 1",
                (240, 150),
                (240, 240),
                button=RIGHT,
            ),
            click("small map: zoom out to 2x", 363, 311),
            click("small map: zoom out to 4x", 363, 311),
            drag(
                "small map: right-drag toward (0,0) border at zoom 4",
                (240, 150),
                (240, 240),
                button=RIGHT,
            ),
            click("small map: zoom in to 2x", 363, 289),
            click("small map: zoom in to 1x", 363, 289),
            click("small map: recenter on map", 385, 289),
            key("open the cheat window", "ctrl+alt+c"),
            together(
                "cheat window: raise max map height to 25",
                click("", 180, 170),
                key("", "ctrl+u"),
                text("", "25", 5),
                key("", "return"),
            ),
            click("cheat window: close via closebox", 19, 44),
            click("small map: switch to vegetation mode", 451, 311),
            click("small map: switch to industries mode", 473, 289),
            click("industries: disable all", 33, 329),
            click("industries: enable all", 9, 329),
            with_ctrl(click("industries: Ctrl+click to solo one industry", 40, 287)),
            with_ctrl(click("industries: Ctrl+click again to restore all", 40, 287)),
        ),
        commands=("CmdPause",),
        settings={
            "game_creation": {"landscape": "tropic", "map_x": 6, "map_y": 6},
            "construction": {"freeform_edges": "false", "map_height_limit": 15},
            "gui": {"pause_on_newgame": "true"},
        },
        seed=1516,
    ),
    # Small map window in Hebrew RTL: mirrored legend hit-testing, blink, resizing, shade, and
    # default size.
    "gui-smallmap-right-to-left": Script(
        "32bpp-optimized",
        (
            key("open the small map in RTL", "f4"),
            click("small map RTL: switch to industries mode", 167, 271),
            click("small map RTL: toggle industry names on", 390, 329),
            move("small map RTL: hover rightmost industry in legend", 600, 263, 4),
            pause("small map RTL: wait 450ms for blink off", 27),
            click(
                "small map RTL: toggle an industry off via mirrored hit-test",
                600,
                263,
            ),
            with_ctrl(click("small map RTL: Ctrl+click to solo an industry", 480, 263)),
            with_ctrl(
                click("small map RTL: Ctrl+click again to restore all", 480, 263)
            ),
            click("small map RTL: switch to link stats mode", 233, 293),
            click("small map RTL: toggle a cargo in legend", 600, 263),
            click("small map RTL: switch to owners mode", 167, 293),
            click("small map RTL: toggle a company in legend", 600, 287),
            drag("small map RTL: resize narrow", (163, 329), (280, 329)),
            drag("small map RTL: resize wider", (206, 329), (40, 329)),
            click("small map RTL: reset to default size", 59, 30),
            click("small map RTL: shade window", 66, 30),
            click("small map RTL: unshade window", 66, 30),
            click("small map RTL: close via closebox", 511, 30),
        ),
        settings={"misc": {"language": "hebrew.lng"}},
        save=ROOT / "migration/saves/community-arctic-1970.sav",
        changed_by=lambda save: newgrf_cargo.extra_cargoes_save(played_by(0)(save)),
        files={f"newgrf/{newgrf_cargo.EXTRA_FILENAME}": newgrf_cargo.extra_cargoes()},
    ),
    # Bootstrap graphics download: excludes `baseset/opengfx` via `files.GRAPHICS_SETS`,
    # links only its non-`.obg` data files in `prepare()`, downloads `opengfx.obg` over TCP,
    # and enters `GM_MENU`.
    "gui-bootstrap-download": Script(
        "32bpp-optimized",
        (
            unseen(
                Step(
                    "the content peer listens",
                    "listen",
                    (),
                    (f"listen content {gui_network.CONTENT}",),
                    1,
                )
            ),
            played(
                click("bootstrap query: answer yes", 245, 267),
                "serve content <BOOTSTRAP_INFO>",
            ),
            answers(
                "bootstrap download: first chunk shows progress bar",
                "serve content <BOOTSTRAP_PART1>",
                after=8,
            ),
            answers(
                "bootstrap download: final chunk finishes and enters title menu",
                "serve content <BOOTSTRAP_PART2> idle",
                after=8,
            ),
        ),
        settings={"network": {"participate_survey": "no"}},
        loads=False,
        saveless=True,
        networked=True,
        without=(*files.GRAPHICS_SETS, "baseset/opntitle.dat"),
        bootstrap_graphics=True,
        sends=("content 16000001", "content 090005010001000000"),
    ),
    # Bootstrap graphics download error: unwritable target filename closes the download status
    # window without `_exit_game`, opening `BootstrapErrorWindow` until Quit is clicked.
    "gui-bootstrap-error": Script(
        "32bpp-optimized",
        (
            unseen(
                Step(
                    "the content peer listens",
                    "listen",
                    (),
                    (f"listen content {gui_network.CONTENT}",),
                    1,
                )
            ),
            played(
                click("bootstrap query: answer yes", 245, 267),
                serve(
                    "content",
                    content_protocol.info(
                        content_protocol.BASE_GRAPHICS,
                        1,
                        10,
                        b"BrokenGFX",
                        uid=int.from_bytes(b"BGFX", "little"),
                    ),
                ),
            ),
            answers(
                "bootstrap download: unwritable filename opens error window",
                serve(
                    "content",
                    gui_network.content_download_metadata(
                        content_protocol.BASE_GRAPHICS, 1, "no_such_dir/bad", 10
                    ),
                ),
                after=8,
            ),
            unseen(click("bootstrap error: click quit", 320, 263)),
        ),
        loads=False,
        closes=False,
        saveless=True,
        gameless=True,
        networked=True,
        without=files.GRAPHICS_SETS,
        sends=("content 16000001", "content 090005010001000000"),
    ),
    # Survey opt-in window on abandoning a paused game: click Link, then No -> `private.cfg`.
    "gui-survey": Script(
        "32bpp-optimized",
        (
            choose("disk menu: abandon game", (73, 11), 49),
            click("abandon confirmation: answer yes", 367, 260, 40),
            unseen(click("survey dialog: click details link", 391, 256)),
            click("survey dialog: answer no", 248, 276),
        ),
        settings={
            "gui": {"autosave_on_exit": "false"},
            "network": {"participate_survey": "ask"},
        },
        changes={"DATE": {0: {"pause_mode": 1}}},
        saveless=True,
        networked=True,
        without=("baseset/opntitle.dat",),
        expected_config=("private.cfg: participate_survey = no",),
    ),
    # Survey opt-in window: answer Yes -> `private.cfg` records `yes` (separate script because
    # `ASKED_ONCE` fires once per process).
    "gui-survey-yes": Script(
        "32bpp-optimized",
        (
            choose("disk menu: abandon game", (73, 11), 49),
            click("abandon confirmation: answer yes", 367, 260, 40),
            click("survey dialog: answer yes", 391, 276),
        ),
        settings={
            "gui": {"autosave_on_exit": "false"},
            "network": {"participate_survey": "ask"},
        },
        changes={"DATE": {0: {"pause_mode": 1}}},
        saveless=True,
        networked=True,
        without=("baseset/opntitle.dat",),
        expected_config=("private.cfg: participate_survey = yes",),
    ),
    # Online content list and download status windows: sorting, filtering, selection, details,
    # textfile viewer, external search disclaimer, and TCP download with cancel and completion.
    "gui-content": replace(
        at_title(
            {"content": gui_network.CONTENT},
            played(
                click("title menu: open online content", 319, 298),
                serve("content", *CONTENT_LIST_INFO),
            ),
            click("select AlreadyHere DemoAI row", 120, 71),
            click("open DemoAI readme textfile", 549, 412),
            together(
                "close DemoAI readme textfile and click Open URL",
                click("", 11, 17),
                click("", 398, 412),
            ),
            together(
                "select Alpine Pass row and toggle with Return",
                click("", 120, 253),
                key("", "return"),
            ),
            click("select autoselected Bridge Set to show reverse dep", 120, 197),
            click("toggle PathLib checkbox without changing selection", 24, 99),
            double_click(
                "double-click ClassicGFX without changing selection", 120, 113
            ),
            click("sort by type descending (mirrors list_pos)", 71, 58),
            click("sort by name ascending (natural digit versions)", 206, 58),
            click("sort by name descending", 206, 58),
            click("sort by state ascending", 24, 58),
            click("sort by state descending", 24, 58),
            click("sort by type descending again", 71, 58),
            together(
                "select Alpine Pass and filter by tag water (keeps selected, disables upgrades)",
                click("", 120, 71),
                click("", 474, 38),
                text("", "water"),
            ),
            together(
                "focused space keeps selection unchanged; filter by name fjord alone",
                key("", "space"),
                key("", "ctrl+u"),
                text("", "fjord"),
            ),
            together(
                "clear filter and unfocus on matrix row",
                key("", "ctrl+u"),
                click("", 120, 85),
            ),
            drag(
                "resize content list smaller to enable scrolling",
                (628, 458),
                (500, 240),
            ),
            wheel("wheel down over content matrix", 150, 110, -3),
            click("click scrollbar down arrow", 244, 197),
            key("keyboard down moves selection", "down"),
            key("keyboard page down jumps a page", "page down"),
            key("keyboard end jumps to last item", "end"),
            key("keyboard up selects upgrade item DemoAI 2.0", "up"),
            key("keyboard page up jumps back", "page up"),
            key("keyboard home jumps to first item", "home"),
            key("space toggles unfocused selection", "space"),
            drag("resize content list back larger", (498, 247), (628, 458)),
            click("select upgrades", 89, 424),
            click("unselect all items", 243, 424),
            click("external search: open disclaimer first time", 166, 444),
            click("external search disclaimer: answer No", 272, 286),
            click("external search: open disclaimer second time", 166, 444),
            together(
                "accept disclaimer and verify third click skips it",
                click("", 367, 286),
                click("", 166, 444),
            ),
            click("check Alpine Pass for download", 24, 71),
            played(
                click(
                    "download: HTTP fails synchronously and falls back to TCP", 474, 444
                ),
                serve(
                    "content",
                    gui_network.content_download_metadata(
                        content_protocol.SCENARIO,
                        4,
                        "alpine",
                        len(CONTENT_DOWNLOAD_A),
                    )
                    + gui_network.content_download_chunk(
                        CONTENT_DOWNLOAD_A[: len(CONTENT_DOWNLOAD_A) // 2]
                    ),
                ),
            ),
            click("cancel download in progress", 320, 278),
            played(
                click("download again to completion", 474, 444),
                *serve_rounds(
                    "content",
                    *gui_network.content_download(
                        content_protocol.SCENARIO, 4, "alpine", CONTENT_DOWNLOAD_A
                    ),
                    *gui_network.content_download(
                        content_protocol.NEWGRF, 5, "bridges", CONTENT_DOWNLOAD_B
                    ),
                ),
            ),
            click("download complete: click OK to close and rescan", 320, 278, wait=20),
            played(
                click("title menu: reopen online content to verify rescans", 319, 298),
                serve("content", CONTENT_LIST_INFO[3], CONTENT_LIST_INFO[4]),
            ),
            sends=("content 0d000502000400000005000000",),
        ),
        files=CONTENT_DEMO_AI_FILES,
    ),
    # Online content refusal, type-filtered dependency visibility, and missing-content auto-select.
    "gui-content-missing": Script(
        "32bpp-optimized",
        (
            click("close startup missing-NewGRF error", 188, 225),
            choose("settings menu: open game options", (52, 11), 28),
            click("game options: turn to graphics", 240, 81),
            # Flow (a): refusal before any `listen` triggers OnConnect(false) and closes the list.
            click("game options: open online content while server refuses", 474, 351),
            click("dismiss could-not-connect error", 188, 225),
            # Flow (b): start listening, reopen type-filtered base graphics list with NewGRF dep.
            unseen(
                Step(
                    "the content peer listens",
                    "listen",
                    (),
                    (f"listen content {gui_network.CONTENT}",),
                    1,
                )
            ),
            played(
                click("game options: reopen base graphics online content", 474, 351),
                serve("content", *CONTENT_MISSING_BASE_INFO),
            ),
            click("check FancyGFX to reveal autoselected NewGRF dependency", 24, 83),
            click("uncheck FancyGFX to hide NewGRF dependency again", 24, 83),
            click("close type-filtered content list", 11, 29),
            click("close game options", 121, 57),
            # Flow (c): Find missing content online (auto_select=true) with found + DoesNotExist.
            choose("settings menu: open NewGRF settings", (52, 11), 58),
            played(
                click("NewGRF settings: find missing content online", 304, 408),
                serve("content", CONTENT_MISSING_FOUND_INFO),
            ),
            click("select DoesNotExist entry to inspect details", 120, 97),
            click("missing content: unselect all", 243, 436),
            click("missing content: select all", 89, 436),
            click("missing content: open external search disclaimer", 166, 456),
            click("missing content disclaimer: answer No", 272, 286),
            click("close missing content list", 11, 29),
            click("close NewGRF settings", 78, 52),
        ),
        settings={"network": {"participate_survey": "no"}},
        changed_by=newgrf_settings.save_with_newgrfs(CONTENT_MISSING_ROWS),
        networked=True,
        sends=("127.0.0.1:3978 refused",),
    ),
    # Online content list and download progress bar in Hebrew (right-to-left).
    "gui-content-right-to-left": replace(
        at_title(
            {"content": gui_network.CONTENT},
            played(
                click("title menu RTL: open online content", 319, 298),
                serve("content", *CONTENT_RTL_INFO),
            ),
            click("RTL list: select DemoAI row", 480, 71),
            click("RTL list: select Alpine Pass row to inspect RTL details", 480, 127),
            click("RTL list: check Alpine Pass checkbox", 615, 127),
            click("RTL list: sort by name", 400, 58),
            played(
                click("RTL list: start download", 166, 444),
                serve(
                    "content",
                    gui_network.content_download_metadata(
                        content_protocol.SCENARIO,
                        4,
                        "alpine",
                        len(CONTENT_DOWNLOAD_A),
                    )
                    + gui_network.content_download_chunk(
                        CONTENT_DOWNLOAD_A[: len(CONTENT_DOWNLOAD_A) // 2]
                    ),
                ),
            ),
            answers(
                "RTL download: finish both files",
                *serve_rounds(
                    "content",
                    gui_network.content_download_chunk(
                        CONTENT_DOWNLOAD_A[len(CONTENT_DOWNLOAD_A) // 2 :]
                    )
                    + gui_network.content_download_end(),
                    *gui_network.content_download(
                        content_protocol.NEWGRF, 5, "bridges", CONTENT_DOWNLOAD_B
                    ),
                    idle=True,
                ),
                after=8,
            ),
            click("RTL download: click OK to close both windows", 320, 278, wait=20),
            played(
                click(
                    "title menu RTL: reopen online content to verify rescans", 319, 298
                ),
                serve("content", CONTENT_LIST_INFO[3], CONTENT_LIST_INFO[4]),
            ),
            settings={"misc": {"language": "hebrew.lng"}},
        ),
        files=CONTENT_DEMO_AI_FILES,
    ),
    # NewGRF debug/inspector windows (#1518 PR 2-s): exercises every reachable NIFeature
    # (articulated train & road vehicle chain, ship, industry tile -> industry with all 5
    # sections & pinned 15.3 GSF_FAKE_TOWNS Parent no-op, airport tile -> visible 0x60 row
    # click-loop off-by-one quirk -> airport with PSA, station, road stop, house, object,
    # road type, rail type), 0x60+x hex query & invalid hex, resize, closing with query open,
    # and demolishing an inspected tile (DeleteNewGRFInspectWindow + WC_LAND_INFO invalidation).
    "gui-newgrf-inspect": Script(
        "32bpp-optimized",
        (
            # 1. Articulated 14-part monorail train (_newgrf_inspect_chain_desc).
            together(
                "buy 14-part articulated monorail train",
                at_tile(click("", 320, 240, 4), 66, 18),
                click("", 76, 161, 4),
                double_click("", 477, 102, 6),
            ),
            click("train window: open NewGRF inspect", 202, 176),
            # Step chain forward into overflow (skip > 0) and back once.
            together(
                "train inspect: step chain next 8 times into overflow",
                *(click("", 34, 62, 2),) * 8,
            ),
            click("train inspect: step chain prev", 20, 62),
            # Click non-0x60 variable row (line 1: var 0x40 at y = 73 + 2 + 1*12 + 6 = 93) -> no query.
            unseen(click("train inspect: click non-0x60 variable row", 120, 93)),
            # Click 0x60+x variable row (line 15: var 0x60 at y = 73 + 2 + 15*12 + 6 = 261):
            # invalid hex ("zz") is ignored; valid hex ("3a" = MAIL_VAN) returns 7 remaining
            # mail vans in the consist (proving the resolver receives the parameter).
            together(
                "train inspect: var 0x60 invalid hex ignored",
                click("", 120, 261, 4),
                text("", "zz", 2),
                key("", "return", 6),
            ),
            together(
                "train inspect: var 0x60 set hex param 3a",
                click("", 120, 261, 4),
                text("", "3a", 2),
                key("", "return", 6),
            ),
            # Scroll down with wheel & scrollbar to view Badges (StrMakeValid) & unmasked Callbacks.
            wheel(
                "train inspect: scroll down to badges and unmasked callbacks",
                200,
                180,
                -14,
            ),
            click("train inspect: scroll up via scrollbar arrow", 406, 80),
            # Resize smaller, then larger.
            drag("train inspect: resize smaller", (406, 318), (320, 200)),
            drag("train inspect: resize larger", (320, 209), (450, 360)),
            # Open query child on var 0x60 and close window with query open.
            wheel("train inspect: scroll back to top", 200, 180, 20),
            click("train inspect: open var 0x60 query child", 120, 261),
            click("train inspect: close window with query open", 19, 44),
            # 1b. Raise max_train_length above 7.0 tiles, buy a Mail Van (attaching at
            # chain_index 14 of Train #2), inspect it, detach it in the depot while the lead
            # engine's inspector stays open, and verify ValidateChainIndex resets to 0 (disabling
            # Previous) and Next still navigates cleanly.
            by_console(
                "raise max_train_length to attach a rear wagon",
                "setting vehicle.max_train_length 10",
            ),
            together(
                "buy and attach a Mail Van to train 2 in monorail depot",
                wheel("", 477, 120, -20, 4),
                double_click("", 477, 152, 6),
            ),
            click(
                "train window: reopen NewGRF inspect for consist-shorten test",
                202,
                176,
            ),
            drag("train inspect: move below depot window", (180, 44), (180, 200)),
            together(
                "train inspect: step chain next 14 times onto attached rear wagon",
                *(click("", 34, 218, 2),) * 14,
            ),
            # Scroll depot row to the right so the rear wagon is visible, then detach it to Row 2.
            drag(
                "monorail depot: scroll horizontally to rear wagon",
                (80, 147),
                (280, 147),
            ),
            drag(
                "monorail depot: detach rear wagon while inspecting it (resets chain_index to 0)",
                (230, 45),
                (70, 90),
            ),
            click("train inspect: step chain next after consist-change reset", 34, 218),
            key("close train setup windows", "shift+delete"),
            # 2. Articulated 3-part road vehicle (_newgrf_inspect_chain_desc, VEH_ROAD).
            together(
                "buy 3-part articulated road vehicle",
                at_tile(click("", 320, 240, 4), 41, 11),
                click("", 71, 115, 4),
                wheel("", 454, 127, -30, 4),
                double_click("", 454, 166, 6),
            ),
            click("bus window: open NewGRF inspect", 202, 130),
            click("bus inspect: step chain next", 31, 61),
            key("close bus windows", "shift+delete"),
            # 3. Ship 2 (_newgrf_inspect_desc with WID_NGRFI_PARENT enabled).
            together(
                "open Ship 2 window",
                key("", "shift+f3", 4),
                click("", 400, 95, 6),
            ),
            click("ship window: open NewGRF inspect", 202, 276),
            unseen(click("ship inspect: click parent (self)", 353, 44)),
            key("close ship windows", "shift+delete"),
            # 3b. Aircraft 3 (aircraft resolver var 0x44 = 00000101 vs ship's ffffffff).
            together(
                "open Aircraft 3 window",
                key("", "shift+f4", 4),
                click("", 400, 180, 6),
            ),
            click("aircraft window: open NewGRF inspect", 202, 276),
            key("close aircraft windows", "shift+delete"),
            # 4. Industry tile (70, 71) -> Parent -> Factory industry (all 5 sections) -> Parent no-op.
            *land_info({"industry tile": (70, 71)}),
            click("land info: open industry tile inspect", 203, 30),
            click("industry tile inspect: open parent industry", 551, 30),
            wheel("industry inspect: scroll to PSA", 200, 180, -24),
            wheel("industry inspect: scroll to badges and properties", 200, 180, -64),
            wheel(
                "industry inspect: scroll to properties tail and callbacks",
                200,
                180,
                -25,
            ),
            unseen(
                click(
                    "industry inspect: click parent (GSF_FAKE_TOWNS 15.3 no-op)",
                    353,
                    44,
                )
            ),
            key("close industry inspect windows", "shift+delete"),
            # 5. Airport tile (103, 14) -> click visible 0x60 row (unavailable 0x40 off-by-one quirk)
            # -> Parent -> Airport with PSA. (Land Info cursor remains active across shift+delete.)
            at_tile(click("land info: airport tile", 320, 240), 103, 14),
            click("land info: open airport tile inspect", 215, 30),
            # Panel top is y=38, frametext.top=2, step=12 -> visible line 5 (0x60) is y = 38+2+5*12+6 = 106.
            unseen(
                click(
                    "airport tile inspect: click visible 0x60 row (no query due to unavailable 0x40)",
                    300,
                    106,
                )
            ),
            click("airport tile inspect: open parent airport", 563, 30),
            wheel("airport inspect: scroll to PSA and badges", 200, 180, -10),
            key("close airport inspect windows", "shift+delete"),
            # 6. Station, road stop, house, object, road type, rail type + demolish inspected rail.
            at_tile(click("land info: station tile", 320, 240), 110, 7),
            click("land info: open station inspect", 215, 30),
            key("close station inspect", "delete"),
            at_tile(click("land info: road stop tile", 320, 240), 111, 8),
            click("land info: open road stop inspect", 215, 30),
            key("close road stop inspect", "delete"),
            at_tile(click("land info: house tile", 320, 240), 114, 7),
            click("land info: open house inspect", 235, 30),
            key("close house inspect", "delete"),
            at_tile(click("land info: object tile", 320, 240), 81, 6),
            click("land info: open object inspect", 158, 30),
            key("close object inspect", "delete"),
            at_tile(click("land info: road tile", 320, 240), 103, 8),
            click("land info: open road type inspect", 215, 30),
            key("close road type inspect", "delete"),
            at_tile(click("land info: rail tile", 320, 240), 65, 7),
            click("land info: open rail type inspect", 179, 30),
            # Shrink rail inspect vertically so tile (65, 7) at (320, 240) is visible for demolition.
            drag(
                "rail inspect: shrink so rail tile is unobstructed",
                (580, 308),
                (580, 150),
            ),
            # Demolish the inspected rail tile while both Land Info and Inspect are open.
            key("open rail toolbar", "shift+f7"),
            click("rail toolbar: choose demolition", 410, 49),
            click(
                "main view: demolish inspected rail tile (closes inspect & invalidates land info)",
                320,
                240,
            ),
        ),
        ("CmdBuildVehicle", "CmdClearArea", "CmdMoveRailVehicle"),
        settings={"gui": {"newgrf_developer_tools": "true"}},
        save=newgrf_drawing.SAVE,
        debug_grf="inspect",
        files=CLEAR_CONSOLE,
    ),
    # Sprite aligner window (#1518 PR 2-s): previous/next wrap, goto (Action 5, Action A,
    # No-Action, out-of-range), picker & list scroll, offset nudging with/without Ctrl,
    # relative reset, centre/crosshair toggles, zoom buttons & zoom_min/max clamping, resize,
    # and closing with the Goto query child open.
    "gui-sprite-aligner": Script(
        "32bpp-optimized",
        (
            menu("help"),
            click("help menu: open sprite aligner", 560, 108),
            # Wrap across 0 -> GetMaxSpriteID() - 1 (No-Action), then wrap back with Next.
            click("sprite aligner: previous wraps across 0", 50, 52),
            click("sprite aligner: next wraps to start", 216, 52),
            click("sprite aligner: next sprite", 216, 52),
            # Goto: recolour sprite 775 skips to normal Action A sprite 805; Previous and Next
            # skip across the recolour range (805 -> 774 -> 805); In4x clips 805 at panel edges;
            # then Action 5 (4900), No-Action (6280), and out-of-range (999999) wrapping to 0.
            together(
                "sprite aligner: goto 775 (skips recolour to Action A 805)",
                click("", 133, 52, 4),
                text("", "775", 2),
                key("", "return", 6),
            ),
            click("sprite aligner: previous skips recolour to 774", 50, 52),
            click("sprite aligner: next skips recolour to 805", 216, 52),
            click(
                "sprite aligner: zoom In4x clips sprite 805 at panel edges", 327, 282
            ),
            click("sprite aligner: restore Normal zoom", 327, 306),
            together(
                "sprite aligner: goto 4900 (Action 5)",
                click("", 133, 52, 4),
                text("", "4900", 2),
                key("", "return", 6),
            ),
            together(
                "sprite aligner: goto 6280 (No-Action)",
                click("", 133, 52, 4),
                text("", "6280", 2),
                key("", "return", 6),
            ),
            together(
                "sprite aligner: goto 999999 (out-of-range wraps to 0)",
                click("", 133, 52, 4),
                text("", "999999", 2),
                key("", "return", 6),
            ),
            # Scroll so the 18-sprite stacked object at (81, 6) sits beside SpriteAlignerWindow
            # around (520, 220), pick it (filling >15 rows in WID_SA_LIST), scroll WID_SA_LIST,
            # and select a scrolled row (also testing MarkWholeScreenDirty when nudged below).
            by_console(
                "scroll stacked object beside sprite aligner", "scrollto instant 86 1"
            ),
            click("sprite aligner: activate picker", 327, 52),
            click("main view: pick stacked object sprites", 480, 228),
            wheel("sprite aligner: scroll picked list down", 320, 160, -4),
            click("sprite aligner: select a scrolled picked sprite", 320, 82),
            # Centre and crosshair toggles.
            click("sprite aligner: toggle centre off", 50, 342),
            click("sprite aligner: toggle crosshair off", 216, 342),
            click("sprite aligner: toggle centre on", 50, 342),
            click("sprite aligner: toggle crosshair on", 216, 342),
            # Zoom buttons (In2x..Out8x; In4x/Normal tested on clipped sprite 805 above) and nudging.
            click("sprite aligner: zoom In2x", 327, 294),
            click("sprite aligner: zoom Out2x", 327, 318),
            click("sprite aligner: nudge up", 133, 67),
            click("sprite aligner: nudge left", 15, 183),
            click("sprite aligner: nudge down", 133, 298),
            click("sprite aligner: nudge right", 251, 183),
            with_ctrl(click("sprite aligner: nudge up x8", 133, 67)),
            with_ctrl(click("sprite aligner: nudge right x8", 251, 183)),
            click("sprite aligner: reset relative offsets", 133, 342),
            click("sprite aligner: zoom Out4x", 327, 330),
            click("sprite aligner: zoom Out8x", 327, 342),
            # Restrict zoom_min/zoom_max via console so OnInvalidateData disables & clamps zoom.
            by_console("set zoom_min 1", "setting gui.zoom_min 1"),
            by_console("set zoom_max 3", "setting gui.zoom_max 3"),
            # Resize larger and back to minimal size.
            drag("sprite aligner: resize larger", (405, 356), (460, 420)),
            drag("sprite aligner: resize back to minimal", (460, 412), (390, 330)),
            # Toggle centre and crosshair off, close with Goto query open, then reopen from Help
            # to verify process-wide zoom (Out2x != initial Normal), centre, and crosshair persist.
            click("sprite aligner: toggle centre off before close", 50, 342),
            click("sprite aligner: toggle crosshair off before close", 216, 342),
            # Open Goto query child and close SpriteAlignerWindow with child open.
            click("sprite aligner: open goto query", 133, 52),
            click("sprite aligner: close with query open", 6, 30),
            menu("help"),
            click(
                "help menu: reopen sprite aligner (persists zoom, centre, crosshair)",
                560,
                108,
            ),
        ),
        settings={"gui": {"newgrf_developer_tools": "true"}},
        save=LATER_SAVE,
        debug_grf="aligner",
        files=CLEAR_CONSOLE,
    ),
    # NewGRF inspect chain and sprite aligner in Hebrew RTL (#1518 PR 2-s): observes
    # DrawVehicleChainWidget RTL highlight rect (r.right - sel_end + skip with skip > 0) and
    # SpriteAlignerWindow NWID_HORIZONTAL_LTR keeping Left/Sprite/Right in LTR order.
    "gui-newgrf-debug-rtl": Script(
        "32bpp-optimized",
        (
            together(
                "buy 14-part articulated monorail train in RTL",
                at_tile(click("", 320, 240, 4), 66, 18),
                click("", 563, 161, 4),
                double_click("", 163, 102, 6),
            ),
            click("train window RTL: open NewGRF inspect", 325, 176),
            # Step chain next 8 times into overflow (skip > 0) and back once in RTL.
            together(
                "train inspect RTL: step chain next 8 times into overflow",
                *(click("", 619, 194, 2),) * 8,
            ),
            click("train inspect RTL: step chain prev", 633, 194),
            key("close train windows in RTL", "shift+delete"),
            click("help menu in RTL", 10, 11, 4),
            click("help menu: open sprite aligner in RTL", 70, 108),
            click("sprite aligner RTL: next sprite", 406, 52),
            click("sprite aligner RTL: nudge left (LTR button)", 367, 183),
            click("sprite aligner RTL: nudge right (LTR button)", 624, 183),
            click("sprite aligner RTL: toggle centre", 586, 342),
            click("sprite aligner RTL: toggle crosshair", 406, 342),
        ),
        ("CmdBuildVehicle",),
        settings={
            "misc": {"language": "hebrew.lng"},
            "gui": {"newgrf_developer_tools": "true"},
        },
        save=newgrf_drawing.SAVE,
        debug_grf="inspect",
        files=CLEAR_CONSOLE,
    ),
    # Music jukebox & track selection (#1510 PR 2-s): toolbar/hotkey opening, transport controls,
    # volume sliders, shuffle toggle, all 6 playlists, custom playlist add/remove/clear (shuffled
    # and unshuffled), music-set dropdown switching, and title-menu disabled widgets.
    "gui-music": Script(
        "32bpp-optimized",
        (
            choose("sound menu: open jukebox", (MENUS["sound"], 11), 29),
            click("jukebox: close by close box", 6, 28),
            key("reopen jukebox by Shift+F12", "shift+f12"),
            click("jukebox: play", 77, 49),
            click("jukebox: next track", 33, 49),
            click("jukebox: prev track", 11, 49),
            click("jukebox: stop", 55, 49),
            click("jukebox: play again", 77, 49),
            drag("jukebox: drag music volume slider", (127, 52), (150, 52)),
            drag("jukebox: drag effects volume slider", (200, 52), (175, 52)),
            click("jukebox: enable shuffle", 31, 70),
            click("jukebox: next track while shuffled", 33, 49),
            click("jukebox: disable shuffle", 31, 70),
            click("jukebox: select Old Style playlist", 60, 85),
            click("jukebox: select New Style playlist", 100, 85),
            click("jukebox: select Ezy Street playlist", 140, 85),
            click("jukebox: select Custom 1 playlist", 180, 85),
            click("jukebox: select Custom 2 playlist", 220, 85),
            click("jukebox: select All playlist", 20, 85),
            click("jukebox: open track selection", 209, 70),
            unseen(
                click("track selection: Clear is disabled on All playlist", 216, 201)
            ),
            click("track selection: switch to Custom 1", 216, 169),
            # Add two tracks unshuffled, play the second, remove the first so playlist_position
            # stays at the old last index, then drag the jukebox to force a repaint before wrapping.
            click("track selection: add Ragtime One unshuffled", 92, 119),
            click("track selection: add Ragtime Two unshuffled", 92, 125),
            click("jukebox: advance to second custom track", 33, 49),
            click("track selection: remove first track while playing second", 340, 113),
            drag("jukebox: drag to repaint stale current slot", (120, 28), (140, 28)),
            drag("jukebox: drag back to original position", (140, 28), (120, 28)),
            click("jukebox: next wraps out of stale slot", 33, 49),
            # Add another track and remove unshuffled.
            click("track selection: add Synth One unshuffled", 92, 137),
            click("track selection: remove second track unshuffled", 340, 119),
            # Enable shuffle on jukebox, then add & remove tracks while shuffled.
            click("jukebox: enable shuffle for custom playlist", 31, 70),
            click("track selection: add Ragtime Three shuffled", 92, 131),
            click("track selection: add Smooth One shuffled", 92, 149),
            click("track selection: remove first track shuffled", 340, 113),
            # Clear Custom 1, then add one track so custom_1 is saved in openttd.cfg.
            click("track selection: clear Custom 1", 216, 201),
            click("track selection: add Alpha Theme to Custom 1", 92, 113),
            # Switch music set via WID_MTS_MUSICSET dropdown (triggers caption update & ReInit).
            click("track selection: open music set dropdown", 393, 96),
            click("track selection: choose Beta Beats", 393, 109),
            # Abandon to title screen and open jukebox from Game Options -> Sound to verify
            # title-menu disabled widgets (only Play/Stop enabled in GM_MENU).
            key("abandon game to title screen", "ctrl+w"),
            click("abandon dialog: confirm yes", 367, 260, 60),
            click("title menu: open game options", 319, 274),
            click("game options: turn to sound tab", 319, 82),
            click("game options: open jukebox on title menu", 497, 304),
            click("title menu: close game options", 121, 57),
            drag("title jukebox: move fully into view", (200, 434), (200, 100)),
            click("title jukebox: stop theme", 170, 121),
            click("title jukebox: play theme", 192, 121),
        ),
        settings={
            "misc": {"musicset": "Alpha Tunes"},
            "gui": {"autosave_on_exit": "false"},
            "network": {"participate_survey": "no"},
            "music": {
                "playing": "false",
                "shuffle": "false",
                "playlist": 0,
                "music_vol": 64,
                "effect_vol": 64,
            },
        },
        expected_config=(
            'openttd.cfg: musicset = "Beta Beats"',
            "openttd.cfg: music_vol = 110",
            "openttd.cfg: effect_vol = 14",
            "openttd.cfg: custom_1 = 1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0",
        ),
        files=_music_set_files(),
        changes=PAUSED,
        networked=True,
        saveless=True,
    ),
    # Cheat window (#1510 PR 2-s): Ctrl+Alt+C and Settings menu opening, money cheat, company
    # switch, all 5 bool cheats, max height limit rejection & success, date cheat (arrows + query),
    # sandbox setting (infinite_money toggle + tooltip), closing with query open, and CHTS save.
    "gui-cheats": Script(
        "32bpp-optimized",
        (
            # Exercise the wallclock-economy date-cheat guard first (calendar year changes while
            # Finances keeps the unchanged economy year), then reload the calendar-economy save so
            # the exit save still verifies all CHTS flags and calendar/economy date synchronization.
            by_console("save calendar start", "save cal-start"),
            by_console("load wallclock economy save", "load wallclock.sav"),
            key("open cheats in wallclock mode", "ctrl+alt+c"),
            click("cheats (wallclock): advance year (+)", 17, 175),
            click("cheats (wallclock): open change date query", 120, 175),
            together(
                "change date query (wallclock): set year 1960",
                key("", "backspace", 1),
                key("", "backspace", 1),
                key("", "backspace", 1),
                key("", "backspace", 1),
                text("", "1960", 1),
                key("", "return", 6),
            ),
            click("cheats (wallclock): close by close box", 6, 28),
            choose(
                "finances menu: open company finances in wallclock mode",
                (MENUS["finances"], 11),
                29,
            ),
            by_console("reload calendar start save", "load cal-start.sav"),
            key("open cheats by Ctrl+Alt+C", "ctrl+alt+c"),
            click("cheats: close by close box", 6, 28),
            choose("settings menu: open sandbox options", (MENUS["settings"], 11), 68),
            click("cheats: add money (+)", 17, 47),
            click("cheats: subtract money (-)", 7, 47),
            click("cheats: switch to next company (+)", 17, 63),
            click("cheats: switch back to previous company (-)", 7, 63),
            click("cheats: toggle magic bulldozer", 12, 79),
            click("cheats: toggle crossing tunnels", 12, 95),
            click("cheats: toggle no jet crash", 12, 111),
            click("cheats: toggle setup production", 12, 127),
            click("cheats: toggle station rating", 12, 143),
            # Keep Contours SmallMap open during height-limit edits to verify WC_SMALLMAP refresh.
            key("open smallmap (contours) for height-limit refresh", "f4"),
            click("cheats: open max height limit query", 120, 159),
            together(
                "max height query: enter 15 (too low for height-18 hill)",
                key("", "backspace", 1),
                key("", "backspace", 1),
                text("", "15", 1),
                key("", "return", 6),
            ),
            click("dismiss too-high-mountain error", 188, 220),
            click("cheats: lower max height limit to 19 (-)", 7, 159),
            click("cheats: lower max height limit to 18 (exact peak height)", 7, 159),
            click("cheats: raise max height limit to 19 (+)", 17, 159),
            click("cheats: raise max height limit to 20 (+)", 17, 159),
            click("cheats: raise max height limit to 21 (+)", 17, 159),
            click("cheats: advance year (+)", 17, 175),
            click("cheats: revert year (-)", 7, 175),
            click("cheats: open change date query", 120, 175),
            together(
                "change date query: set year 1960",
                key("", "backspace", 1),
                key("", "backspace", 1),
                key("", "backspace", 1),
                key("", "backspace", 1),
                text("", "1960", 1),
                key("", "return", 6),
            ),
            click("sandbox settings: toggle infinite money on", 12, 191),
            move("sandbox settings: hover for tooltip", 120, 191, 25),
            click("sandbox settings: toggle infinite money off", 12, 191),
            click("cheats: reopen date query before closing parent", 120, 175),
            click("cheats: close window while query child is open", 6, 28),
        ),
        commands=("CmdMoneyCheat", "CmdChangeSetting"),
        settings={"gui": {"hover_delay_ms": 50}},
        save=COMPANIES_SAVE,
        files=CLEAR_CONSOLE,
        extra_saves={
            "save/wallclock.sav": {
                "PATS": {0: {"economy.timekeeping_units": 1}},
                "DATE": {0: {"pause_mode": 1}},
            }
        },
        changes={
            "PATS": {
                0: {
                    "construction.command_pause_level": 3,
                    "construction.map_height_limit": 20,
                }
            },
            "DATE": {0: {"pause_mode": 1}},
        },
        changed_by=_with_mountain_hill,
    ),
    # Framerate & frametime graph windows (#1510 PR 2-s): live WorldTycoon AI and WorldDirector
    # GameScript under the controlled clock, Help menu & fps_wnd opening, console fps output,
    # resize/scroll, shade/unshade, graph windows, and 100ms/500ms timer ticks.
    "gui-framerate": Script(
        "32bpp-optimized",
        (
            pause("run unpaused ticks for framerate data", 65),
            by_console("open framerate window via fps_wnd", "fps_wnd"),
            key("close framerate window opened by fps_wnd", "delete"),
            choose("help menu: open framerate window", (MENUS["help"], 11), 89),
            key("open console", "backquote", 2),
            together(
                "console: print framerate via fps",
                text("", "fps", 1),
                key("", "return", 4),
            ),
            text("close console", "`", 2),
            drag(
                "framerate: resize smaller to activate scrollbar",
                (333, 259),
                (333, 190),
            ),
            wheel("framerate: scroll down via wheel", 56, 130, -3),
            # Click visible row 6 while scrolled down by 3 -> opens AI 1 WorldTycoon (not World ticks).
            click(
                "framerate: open AI 1 WorldTycoon graph from scrolled row (Names column)",
                56,
                167,
            ),
            together(
                "framerate: scroll back up via scrollbar up arrow",
                *(click("", 333, 90, 2),) * 3,
            ),
            drag("framerate: resize larger to show all rows", (333, 199), (333, 260)),
            click("framerate: shade window (small caption)", 318, 30),
            pause("framerate: wait 100ms timer while shaded", 10),
            click("framerate: unshade window", 318, 30),
            click("framerate: open Game loop graph (Current column)", 145, 107),
            click(
                "framerate: open Graphics rendering graph (Average column)", 216, 207
            ),
            pause("step past 100ms and 500ms framerate timers", 35),
        ),
        save=ROOT / "migration/saves/own-scripts-april.sav",
        content=("WorldTycoon", "WorldDirector"),
        settings={"misc": {"soundsset": "Test SFX"}, "sound": {"click_beep": "true"}},
        files={**CLEAR_CONSOLE, **_sound_set_files()},
        perf_clock=True,
        sound_ticks=True,
    ),
    # High score & end-game windows (#1510 PR 2-s): pre-populated hs.dat, opening paused (stays
    # paused on close) vs unpaused (CmdPause round-trip + swallowed key + Ctrl+Q quit hotkey +
    # Space dismiss), normal EndGameWindow and SCORE_MAX EndGameWindow via _check_end_game, and
    # TC_RED highlight.
    "gui-highscore": Script(
        "32bpp-optimized",
        (
            choose(
                "league menu: open high scores while paused", (MENUS["league"], 11), 48
            ),
            click("high scores: close by click (stays paused)", 320, 240),
            click("main toolbar: unpause game", 10, 11),
            choose(
                "league menu: open high scores while unpaused",
                (MENUS["league"], 11),
                48,
            ),
            unseen(key("high scores: unhandled backquote swallowed", "backquote")),
            key("high scores: Ctrl+Q opens quit confirmation", "ctrl+q"),
            key("quit confirmation: dismiss by Escape", "escape"),
            key("high scores: close by Space (unpauses)", "space"),
            pause("advance across 1996 -> 1997 for normal end-game chart", 150),
            key("end game (normal): dismiss into high scores", "return"),
            key("high scores: dismiss by Escape", "escape"),
            by_console("re-enable exit save", "set gui.autosave_on_exit true"),
            by_console("load scoremax save", "load scoremax.sav"),
            pause("advance across 1996 -> 1997 for SCORE_MAX end-game chart", 60),
            click("end game (SCORE_MAX): dismiss into high scores", 320, 240),
            key("high scores: dismiss after SCORE_MAX", "space"),
        ),
        commands=("CmdPause",),
        settings={
            "gui": {"autosave_on_exit": "false"},
            "news_display": {"new_vehicles": "off"},
        },
        save=SAVE,
        changes={
            "PATS": {0: {"game_creation.ending_year": 1996}},
            "DATE": {
                0: {
                    "date": 729389,
                    "date_fract": 10,
                    "economy_date": 729388,
                    "pause_mode": 1,
                }
            },
        },
        extra_saves={
            "save/scoremax.sav": {
                "PATS": {0: {"game_creation.ending_year": 1996}},
                "DATE": {
                    0: {
                        "date": 729389,
                        "date_fract": 60,
                        "economy_date": 729388,
                        "pause_mode": 0,
                    }
                },
                "PLYR": {0: {"old_economy[0]/performance_history": 1000}},
            }
        },
        files={
            **CLEAR_CONSOLE,
            "hs.dat": _highscore_dat(
                {
                    3: (
                        ("Champion Rail", 900),
                        ("Silver Transit", 500),
                        ("Bronze Express", 100),
                        ("Starter Lines", 50),
                    )
                }
            ),
        },
    ),
    # Music, cheat, and framerate windows in Hebrew RTL (#1510 PR 2-s): swapped Prev/Next/Play
    # sprites and mirrored sliders, RTL cheat button/icon layout, and RTL framerate columns.
    "gui-misc-windows-right-to-left": Script(
        "32bpp-optimized",
        (
            pause("collect framerate samples in RTL", 25),
            click("main toolbar RTL: pause", 629, 11),
            key("open music window RTL", "shift+f12"),
            click("jukebox RTL: play", 563, 49),
            drag("jukebox RTL: drag music volume slider", (494, 52), (465, 52)),
            click("jukebox RTL: open track selection", 359, 70),
            key("close track selection RTL", "delete"),
            key("open cheat window RTL", "ctrl+alt+c"),
            click("cheats RTL: switch company", 633, 63),
            click("cheats RTL: toggle magic bulldozer", 628, 79),
            by_console("open framerate window RTL", "fps_wnd"),
            click("main toolbar RTL: unpause for framerate update", 629, 11),
            pause("framerate RTL: wait for 100ms refresh", 15),
        ),
        commands=("CmdPause",),
        save=ROOT / "migration/saves/own-scripts-april.sav",
        content=("WorldTycoon", "WorldDirector"),
        settings={
            "misc": {"language": "hebrew.lng", "musicset": "Alpha Tunes"},
            "music": {
                "playing": "false",
                "shuffle": "false",
                "playlist": 0,
                "music_vol": 80,
                "effect_vol": 40,
            },
        },
        files={**CLEAR_CONSOLE, **_music_set_files()},
    ),
    # World generation window (`GenerateLandscapeWindow`, GLWM_GENERATE) from the title screen.
    "gui-genworld": Script(
        "32bpp-optimized",
        (
            click("title menu: open New Game", 319, 118, 20),
            # Switch through all 4 climates (snow/desert/spacer NWID_SELECTION planes).
            click("genworld: select Arctic climate", 267, 148),
            click("genworld: decrease snow coverage", 430, 189),
            click("genworld: increase snow coverage", 535, 189),
            together(
                "genworld: query snow coverage to 50",
                click("", 482, 189),
                *(key("", "backspace", 1),) * 4,
                text("", "50", 1),
                key("", "return"),
            ),
            together(
                "genworld: query snow coverage empty reverts to default",
                click("", 482, 189),
                *(key("", "backspace", 1),) * 4,
                key("", "return"),
            ),
            click("genworld: select Tropic climate", 373, 148),
            click("genworld: decrease desert coverage", 430, 189),
            click("genworld: increase desert coverage", 535, 189),
            together(
                "genworld: query desert coverage to 45",
                click("", 482, 189),
                *(key("", "backspace", 1),) * 4,
                text("", "45", 1),
                key("", "return"),
            ),
            together(
                "genworld: query desert coverage empty reverts to default",
                click("", 482, 189),
                *(key("", "backspace", 1),) * 4,
                key("", "return"),
            ),
            click("genworld: select Toyland climate", 479, 148),
            click("genworld: select Temperate climate", 161, 148),
            # Mapsize X and Y to 64x64 (item 0).
            choose("genworld: set mapsize X to 64", (232, 189), 202),
            choose("genworld: set mapsize Y to 64", (299, 189), 202),
            # Terrain type: Custom (item 5) -> empty default, then valid value.
            together(
                "genworld: terrain type Custom empty reverts to minimum",
                choose("", (266, 205), 268),
                *(key("", "backspace", 1),) * 4,
                key("", "return"),
            ),
            together(
                "genworld: terrain type Custom typed 20",
                choose("", (266, 205), 268),
                *(key("", "backspace", 1),) * 4,
                text("", "20", 1),
                key("", "return"),
            ),
            # Variety, smoothness, rivers.
            choose("genworld: variety distribution High", (266, 221), 274),
            choose("genworld: smoothness Rough", (266, 237), 270),
            choose("genworld: rivers Lot", (266, 253), 296),
            # Borders presets: Random -> Manual -> toggle NW/NE/SE/SW -> Infinite water.
            choose("genworld: borders preset Manual", (266, 269), 292),
            click("genworld: toggle NW water border", 264, 289),
            click("genworld: toggle NE water border", 374, 289),
            click("genworld: toggle SE water border", 374, 301),
            click("genworld: toggle SW water border", 264, 301),
            choose("genworld: borders preset Infinite water", (266, 269), 302),
            # Sea level: Custom (item 4) -> typed 12.
            together(
                "genworld: sea level Custom typed 12",
                choose("", (482, 269), 322),
                *(key("", "backspace", 1),) * 4,
                text("", "12", 1),
                key("", "return"),
            ),
            # Start date down/up + query (cancel, typed, empty default).
            click("genworld: decrease start year", 430, 205),
            click("genworld: increase start year", 535, 205),
            click("genworld: open start year query", 482, 205),
            key("genworld: cancel start year query", "escape"),
            together(
                "genworld: query start year typed 1975",
                click("", 482, 205),
                *(key("", "backspace", 1),) * 6,
                text("", "1975", 1),
                key("", "return"),
            ),
            together(
                "genworld: query start year empty reverts to default",
                click("", 482, 205),
                *(key("", "backspace", 1),) * 6,
                key("", "return"),
            ),
            # Naturally sorted town names, plus custom towns & industries.
            choose("genworld: choose naturally sorted town name", (482, 221), 244),
            together(
                "genworld: towns Custom typed 8",
                choose("", (482, 237), 290),
                *(key("", "backspace", 1),) * 5,
                text("", "8", 1),
                key("", "return"),
            ),
            together(
                "genworld: industries Custom typed 6",
                choose("", (482, 253), 326),
                *(key("", "backspace", 1),) * 5,
                text("", "6", 1),
                key("", "return"),
            ),
            # Open/close AI, GS, and NewGRF configuration buttons.
            click("genworld: open AI Settings", 172, 325),
            click("genworld: close AI Settings", 159, 108),
            click("genworld: open Game Script Settings", 319, 325),
            click("genworld: close Game Script Settings", 76, 72),
            click("genworld: open NewGRF Settings", 467, 325),
            click("genworld: close NewGRF Settings", 82, 52),
            # Generate 64x64 world (exit save verifies seed, settings, and progress init).
            click("genworld: generate 64x64 world", 320, 358, 40),
        ),
        settings={
            "network": {"participate_survey": "no"},
        },
        networked=True,
        loads=False,
    ),
    # Heightmap load dialog (`GLWM_HEIGHTMAP`): corrupt PNG before valid PNG to observe
    # InteractiveRandom() before GetHeightmapDimensions, rotation swap, borders, aspect warning.
    "gui-genworld-heightmap": Script(
        "32bpp-optimized",
        (
            unseen(
                Step(
                    "the content peer listens",
                    "listen",
                    (),
                    (f"listen content {gui_network.CONTENT}",),
                    1,
                )
            ),
            click("title menu: open Play Heightmap", 319, 142, 20),
            click("heightmap browser: select corrupt.png", 260, 161),
            click(
                "heightmap browser: load corrupt.png (draws seed, fails)", 373, 385, 20
            ),
            click("dismiss corrupt heightmap error", 188, 211),
            click("title menu: reopen Play Heightmap", 319, 142, 20),
            played(
                click("heightmap browser: open online content", 253, 385),
                serve(
                    "content",
                    content_protocol.info(
                        content_protocol.HEIGHTMAP,
                        1,
                        100,
                        b"Fixture Heightmap",
                    ),
                ),
                "hang up content",
            ),
            click("heightmap browser: close content window", 11, 17),
            click("heightmap browser: select wide.png", 260, 171),
            click("heightmap browser: load wide.png", 373, 385, 20),
            # Rotation dropdown: CCW (64x16) -> CW (16x64) -> CCW (64x16).
            choose("heightmap: rotate Clockwise (swaps dimensions)", (264, 246), 269),
            choose("heightmap: rotate Counter clockwise", (264, 246), 259),
            # Heightmap height down/up + query + empty default.
            click("heightmap: decrease heightmap height", 213, 262),
            click("heightmap: increase heightmap height", 316, 262),
            together(
                "heightmap: query heightmap height to 25",
                click("", 264, 262),
                *(key("", "backspace", 1),) * 4,
                text("", "25", 1),
                key("", "return"),
            ),
            together(
                "heightmap: query heightmap height empty reverts to default",
                click("", 264, 262),
                *(key("", "backspace", 1),) * 4,
                key("", "return"),
            ),
            # Borders dropdown: open visibly (verifying Random is hidden), pick Infinite water.
            click("heightmap: open borders dropdown (Random hidden)", 264, 294),
            click("heightmap: choose Infinite water border preset", 264, 317),
            # Mapsize 64x64 triggers aspect-ratio warning for 64x16 heightmap.
            choose("heightmap: set mapsize X to 64", (233, 230), 243),
            choose("heightmap: set mapsize Y to 64", (296, 230), 243),
            click(
                "heightmap: click Generate (triggers aspect-ratio warning)", 320, 351
            ),
            click("aspect-ratio warning: cancel (No)", 272, 268),
            click("heightmap: click Generate again", 320, 351),
            click("aspect-ratio warning: confirm (Yes, generates world)", 367, 268, 40),
        ),
        settings={
            "network": {"participate_survey": "no"},
        },
        files={
            "scenario/heightmap/corrupt.png": b"\x89PNG\r\n\x1a\nCORRUPT",
            "scenario/heightmap/wide.png": png_file(
                64,
                16,
                8,
                0,
                [
                    [64 if 4 <= x < 60 and 2 <= y < 14 else 0 for x in range(64)]
                    for y in range(16)
                ],
            ),
        },
        file_mtimes={
            "scenario/heightmap/corrupt.png": 1_700_000_200,
            "scenario/heightmap/wide.png": 1_700_000_100,
        },
        shows_folder=True,
        networked=True,
        loads=False,
        # PACKET_CONTENT_CLIENT_INFO_LIST (0x00), CONTENT_TYPE_HEIGHTMAP (0x06).
        sends=("content 16000006",),
    ),
    # Scenario editor world generation (`CreateScenarioWindow` and `GenerateLandscapeWindow`
    # under `GM_EDITOR` + `LG_ORIGINAL`).
    "gui-genworld-scenario": Script(
        "32bpp-optimized",
        (
            key("editor: open land generation toolbar", "f4"),
            click("land generation: open Create Scenario", 82, 112),
            # Switch through all 4 climates in CreateScenarioWindow.
            click("create scenario: select Arctic climate", 279, 221),
            click("create scenario: select Tropic climate", 361, 221),
            click("create scenario: select Toyland climate", 443, 221),
            click("create scenario: select Temperate climate", 197, 221),
            # Mapsize 64x64.
            choose("create scenario: set mapsize X to 64", (377, 262), 275),
            choose("create scenario: set mapsize Y to 64", (450, 262), 275),
            # Start date down/up + query + empty string (must NOT revert in CreateScenarioWindow).
            click("create scenario: decrease start year", 353, 278),
            click("create scenario: increase start year", 475, 278),
            together(
                "create scenario: query start year to 1980",
                click("", 414, 278),
                *(key("", "backspace", 1),) * 6,
                text("", "1980", 1),
                key("", "return"),
            ),
            together(
                "create scenario: open start year query and clear text",
                click("", 414, 278),
                *(key("", "backspace", 1),) * 6,
            ),
            key("create scenario: accept empty start year (does not revert)", "return"),
            # Flat land height up/down + query.
            click("create scenario: increase flat land height", 475, 294),
            click("create scenario: decrease flat land height", 353, 294),
            together(
                "create scenario: query flat land height to 3",
                click("", 414, 294),
                *(key("", "backspace", 1),) * 4,
                text("", "3", 1),
                key("", "return"),
            ),
            # Generate flat world (`SM_EDITOR`), then reopen -> Random land (`GM_EDITOR` + `LG_ORIGINAL`).
            click("create scenario: generate flat land", 201, 266, 30),
            key("editor: reopen land generation toolbar", "f4"),
            click("land generation: reopen Create Scenario", 82, 112),
            click(
                "create scenario: open Random land (GM_EDITOR, LG_ORIGINAL)", 201, 290
            ),
            # Terrain pulldown hides Alpinist/Custom under LG_ORIGINAL.
            click(
                "genworld editor: open terrain pulldown (Alpinist/Custom hidden)",
                266,
                205,
            ),
            click("genworld editor: select Hilly terrain", 266, 238),
            # Sea level pulldown hides Custom under LG_ORIGINAL.
            click("genworld editor: open sea level pulldown (Custom hidden)", 482, 269),
            click("genworld editor: select Low sea level", 482, 292),
            # Arctic and Tropic disable terrain/water under LG_ORIGINAL; Temperate re-enables them.
            click("genworld editor: select Arctic (disables terrain/water)", 267, 148),
            click("genworld editor: select Tropic (disables terrain/water)", 373, 148),
            click(
                "genworld editor: select Temperate (re-enables terrain/water)", 161, 148
            ),
            click("genworld editor: generate 64x64 random map", 320, 358, 40),
        ),
        settings={
            "game_creation": {"land_generator": 0},
            "network": {"participate_survey": "no"},
        },
        save=SAVE,
        editor=True,
    ),
    # World generation and scenario creation windows in Hebrew RTL.
    "gui-genworld-right-to-left": Script(
        "32bpp-optimized",
        (
            click("title menu RTL: open Scenario Editor", 319, 322, 30),
            key("editor RTL: open land generation toolbar", "f4"),
            click("land generation RTL: open Create Scenario", 558, 112),
            click("create scenario RTL: select Arctic climate", 361, 221),
            click("create scenario RTL: select Temperate climate", 443, 221),
            key("create scenario RTL: close window", "delete"),
            key("editor RTL: abandon scenario to title", "ctrl+w"),
            click("abandon query RTL: confirm Yes", 272, 260, 40),
            click("title menu RTL: open New Game", 319, 118, 20),
            click("genworld RTL: select Arctic climate (snow panel)", 371, 148),
            click("genworld RTL: select Tropic climate (desert panel)", 269, 148),
            click("genworld RTL: select Temperate climate", 473, 148),
            choose("genworld RTL: set mapsize X to 64", (432, 189), 202),
            choose("genworld RTL: set mapsize Y to 64", (364, 189), 202),
            choose("genworld RTL: borders preset Manual", (398, 269), 292),
            click("genworld RTL: toggle NW water border", 372, 289),
            click("genworld RTL: toggle NE water border", 267, 289),
            click("genworld RTL: toggle SE water border", 267, 301),
            click("genworld RTL: toggle SW water border", 372, 301),
            click("genworld RTL: generate 64x64 world", 319, 358, 40),
        ),
        settings={
            "misc": {"language": "hebrew.lng"},
            "network": {"participate_survey": "no"},
        },
        networked=True,
        loads=False,
    ),
    # Save/Load dialog in load mode (`SaveLoadWindow`, FT_SAVEGAME, SLO_LOAD).
    "gui-fios-load": Script(
        "32bpp-optimized",
        (
            unseen(
                Step(
                    "the content peer listens",
                    "listen",
                    (),
                    (f"listen content {gui_network.CONTENT}",),
                    1,
                )
            ),
            choose("save menu: open Load Game", (MENUS["save"], 11), 38),
            move("load dialog: hover over toyland_company.sav row", 180, 214),
            click("load dialog: select toyland_company.sav", 180, 214),
            click("load dialog: select legacy.sv1", 180, 224),
            double_click(
                "load dialog: select and double-click missing_grf.sav (stays open without developer mode)",
                180,
                234,
            ),
            click("load dialog: open read-only NewGRF info", 379, 374),
            click("load dialog: close NewGRF info", 82, 52),
            played(
                click("load dialog: find missing NewGRFs online", 445, 361),
                serve(
                    "content",
                    content_protocol.info(
                        content_protocol.NEWGRF,
                        1,
                        100,
                        b"Missing Fixture GRF",
                        uid=int.from_bytes(b"FMS1", "big"),
                        md5=b"\x22" * 16,
                    ),
                ),
                "hang up content",
            ),
            click("load dialog: close content window", 11, 29),
            click("load dialog: select titled.sav (Custom Titled Game)", 180, 244),
            click("load dialog: select corrupt.sav (red error)", 180, 254),
            by_console(
                "enable scenario_developer to allow loading missing NewGRF",
                "setting scenario_developer true",
            ),
            click("load dialog: reselect missing_grf.sav (Load now enabled)", 180, 234),
            # Sort Name asc/desc, Date asc/desc.
            click("load dialog: sort by name ascending", 129, 149),
            click("load dialog: sort by name descending", 129, 149),
            click("load dialog: sort by date ascending", 248, 149),
            click("load dialog: sort by date descending", 248, 149),
            # Filter editbox: filter out selected item, then clear filter.
            together(
                "load dialog: filter by Custom (clears selection)",
                click("", 216, 136),
                text("", "Custom"),
            ),
            together(
                "load dialog: clear filter editbox",
                *(key("", "backspace", 1),) * 6,
            ),
            # Scrollbar and wheel.
            wheel("load dialog: wheel down file list", 180, 220, -3),
            click("load dialog: scrollbar down arrow", 313, 374),
            wheel("load dialog: wheel back up file list", 180, 220, 4),
            # Rescan reusing capacity: sub/ (5 items <= 32) keeps hover slot at index 4.
            click("load dialog: enter sub directory (reuses storage)", 180, 204),
            move("load dialog: hover empty row below sub files", 180, 244),
            click("load dialog: click nested_1.sav in sub", 180, 174),
            click("load dialog: click .. to go up", 180, 164),
            # Rescan reallocating capacity with filter and cursor over empty row:
            # big_z/ (71 items > 32) puts big_match.sav at index 3 (visible row 0) while
            # cursor stays on empty row 1, so stale hover index must not highlight row 0.
            together(
                "load dialog: filter by big",
                click("", 216, 136),
                text("", "big"),
            ),
            click("load dialog: enter big_z directory (reallocates storage)", 180, 174),
            together(
                "load dialog: return home and clear big filter",
                click("", 314, 149),
                click("", 216, 136),
                *(key("", "backspace", 1),) * 3,
            ),
            # Resize dialog larger, then Escape closes (unpauses PauseMode::SaveLoad).
            drag("load dialog: resize larger", (564, 375), (600, 415)),
            key("load dialog: Escape closes and unpauses", "escape"),
            # Reopen and double-click to load a valid save.
            choose("save menu: reopen Load Game", (MENUS["save"], 11), 38),
            double_click("load dialog: double-click titled.sav to load", 180, 244, 30),
        ),
        commands=("CmdPause",),
        settings={
            "network": {"participate_survey": "no"},
        },
        save=COMPANIES_SAVE,
        changes={"DATE": {0: {"pause_mode": 1}}},
        extra_saves={
            "save/titled.sav": {},
            "save/toyland_company.sav": {
                "PATS": {0: {"game_creation.landscape": 3}},
                "PLYR": {0: {"name_1": 0x70E6, "name_2": 0x00010000}},
            },
            "save/sub/nested_1.sav": {},
            "save/sub/nested_2.sav": {},
            "save/sub/nested_3.sav": {},
            "save/sub/nested_4.sav": {},
            **{f"save/pad_{i:02d}.sav": {} for i in range(1, 20)},
        },
        files={
            **CLEAR_CONSOLE,
            "save/titled.sav.title": b"Custom Titled Game",
            "save/corrupt.sav": b"OTTXcorrupt-save-data",
            "save/legacy.sv1": b"Legacy TTD Save".ljust(49, b"\x00"),
            "save/missing_grf.sav": savegame.set_newgrfs(
                savegame.uncompressed(SAVE.read_bytes()),
                (savegame.NewGRFRow("missing.grf", b"FMS1", b"\x22" * 16),),
            ),
            "save/big_a/placeholder.sav": b"",
            "save/big_z/big_match.sav": b"",
            **{f"save/big_z/fill_{i:02d}.sav": b"" for i in range(1, 70)},
        },
        file_mtimes={
            "save/titled.sav": 1_700_000_500,
            "save/toyland_company.sav": 1_700_000_900,
            "save/corrupt.sav": 1_700_000_200,
            "save/legacy.sv1": 1_700_000_800,
            "save/missing_grf.sav": 1_700_000_600,
            "save/sub/nested_1.sav": 1_700_000_400,
            "save/sub/nested_2.sav": 1_700_000_390,
            "save/sub/nested_3.sav": 1_700_000_380,
            "save/sub/nested_4.sav": 1_700_000_370,
            "save/big_a/placeholder.sav": 1_700_000_050,
            "save/big_z/fill_01.sav": 1_700_000_900,
            "save/big_z/fill_02.sav": 1_700_000_890,
            "save/big_z/big_match.sav": 1_700_000_880,
            **{
                f"save/big_z/fill_{i:02d}.sav": 1_700_000_870 - (i - 3) * 5
                for i in range(3, 70)
            },
            **{f"save/pad_{i:02d}.sav": 1_700_000_100 + i * 5 for i in range(1, 20)},
        },
        shows_folder=True,
        networked=True,
        # PACKET_CONTENT_CLIENT_INFO_EXTID_MD5 (0x03), count 1, CONTENT_TYPE_NEWGRF (0x02),
        # byteswapped GRFID b"FMS1" (0x464d5331 LE -> 31534d46), md5 (0x22 * 16).
        sends=("content 190003010231534d46" + "22" * 16,),
    ),
    # Save/Load dialog in save mode plus editor scenario/heightmap/town-data dialogs.
    "gui-fios-save": Script(
        "32bpp-optimized",
        (
            unseen(
                Step(
                    "the content peer listens",
                    "listen",
                    (),
                    (f"listen content {gui_network.CONTENT}",),
                    1,
                )
            ),
            choose("save menu: open Save Game", (MENUS["save"], 11), 28),
            click(
                "save dialog: click existing_b.sav (copies title, enables Delete)",
                180,
                184,
            ),
            together(
                "save dialog: focus editbox and type suffix (clears selection, disables Delete)",
                click("", 195, 359),
                *(key("", "backspace", 1),) * 4,
                text("", "_new", 1),
            ),
            click("save dialog: save new file", 259, 373, 25),
            choose(
                "save menu: reopen Save Game for overwrite", (MENUS["save"], 11), 28
            ),
            click("save dialog: click existing_b.sav", 180, 194),
            click("save dialog: click Save for overwrite query", 259, 373, 15),
            click("overwrite query: cancel (No)", 272, 257),
            click("save dialog: click Save again for overwrite query", 259, 373, 15),
            click("overwrite query: confirm (Yes)", 367, 257, 25),
            choose("save menu: reopen Save Game for delete", (MENUS["save"], 11), 28),
            click("save dialog: click existing_a.sav", 180, 204),
            click("save dialog: click Delete for delete query", 134, 373, 15),
            click("delete query: cancel (No)", 272, 257),
            click("save dialog: click Delete again for delete query", 134, 373, 15),
            click(
                "delete query: confirm (Yes, rescans & regenerates name)", 367, 257, 15
            ),
            key("save dialog: close by Escape", "escape"),
            # Switch to Scenario Editor via title screen.
            key("abandon game to title", "ctrl+w"),
            click("abandon query: confirm Yes", 367, 260, 40),
            click("title menu: open Scenario Editor", 319, 322, 30),
            choose("editor save menu: open Save Scenario", (91, 11), 28),
            click("save scenario: click Save (UNNAMED, StartupEngines)", 259, 373, 25),
            choose("editor save menu: open Load Scenario", (91, 11), 38),
            played(
                click("load scenario: open online content", 195, 376),
                serve(
                    "content",
                    content_protocol.info(
                        content_protocol.SCENARIO,
                        1,
                        100,
                        b"Fixture Scenario",
                    ),
                ),
                "hang up content",
            ),
            click("load scenario: close content window", 11, 29),
            click("load scenario: select UNNAMED.scn", 170, 184),
            click("load scenario: click Load", 488, 376, 30),
            choose("editor save menu: open Save Heightmap", (91, 11), 48),
            click("save heightmap: click Save", 259, 373, 25),
            choose(
                "editor save menu: reopen Save Heightmap for overwrite", (91, 11), 48
            ),
            click("save heightmap: click existing_hm.png", 180, 184),
            click("save heightmap: click Save for overwrite query", 259, 373, 15),
            click("heightmap overwrite query: cancel (No)", 272, 257),
            click("save heightmap: click Save again for overwrite query", 259, 373, 15),
            click("heightmap overwrite query: confirm (Yes)", 367, 257, 25),
            choose("editor towns menu: open Found Town", (433, 11), 28),
            click("found town: open Load Town Data dialog", 70, 89),
            click("load town data: select towns.json", 260, 161),
            click("load town data: click Load", 373, 385, 25),
        ),
        commands=("CmdPause",),
        settings={
            "network": {"participate_survey": "no"},
        },
        changes={"DATE": {0: {"pause_mode": 1}}},
        extra_saves={
            "save/existing_a.sav": {},
            "save/existing_b.sav": {},
        },
        files={
            "scenario/heightmap/existing_hm.png": b"\x89PNG\r\n\x1a\nOLD",
            "scenario/heightmap/towns.json": json.dumps(
                [
                    {
                        "name": "Import Alpha",
                        "population": 200,
                        "city": False,
                        "x": 0.4,
                        "y": 0.4,
                    },
                    {
                        "name": "Import Beta",
                        "population": 500,
                        "city": True,
                        "x": 0.65,
                        "y": 0.55,
                    },
                ]
            ),
        },
        file_mtimes={
            "save/existing_a.sav": 1_700_000_100,
            "save/existing_b.sav": 1_700_000_200,
            "scenario/heightmap/existing_hm.png": 1_700_000_250,
            "scenario/heightmap/towns.json": 1_700_000_300,
        },
        exported_files=(
            "scenario/heightmap/UNNAMED.png",
            "scenario/heightmap/existing_hm.png",
        ),
        shows_folder=True,
        networked=True,
        # PACKET_CONTENT_CLIENT_INFO_LIST (0x00), CONTENT_TYPE_SCENARIO (0x05).
        sends=("content 16000005",),
    ),
    # Save/Load dialogs in Hebrew RTL.
    "gui-fios-right-to-left": Script(
        "32bpp-optimized",
        (
            choose("save menu RTL: open Load Game", (563, 11), 38),
            click("load dialog RTL: select rtl_01.sav", 450, 184),
            click("load dialog RTL: sort by name ascending", 510, 149),
            click("load dialog RTL: sort by date descending", 391, 149),
            wheel("load dialog RTL: wheel down list", 450, 220, -3),
            click("load dialog RTL: scrollbar down arrow", 327, 374),
            drag("load dialog RTL: resize larger", (76, 375), (40, 415)),
            key("load dialog RTL: close by Escape", "escape"),
            choose("save menu RTL: open Save Game", (563, 11), 28),
            click("save dialog RTL: select rtl_01.sav", 450, 184),
            key("save dialog RTL: close by Escape", "escape"),
        ),
        commands=("CmdPause",),
        settings={
            "misc": {"language": "hebrew.lng"},
            "network": {"participate_survey": "no"},
        },
        changes={"DATE": {0: {"pause_mode": 1}}},
        extra_saves={
            **{f"save/rtl_{i:02d}.sav": {} for i in range(1, 25)},
        },
        file_mtimes={
            f"save/rtl_{i:02d}.sav": 1_700_000_100 + (25 - i) * 10 for i in range(1, 25)
        },
        shows_folder=True,
    ),
    # Town directory: all four rating icons (including boundary values), Name/Population/Rating
    # sorts asc & desc (rated above unrated, unrated ascending by name in both directions),
    # F hotkey, matching + empty (`STR_TOWN_DIRECTORY_NONE`) filter, Escape clear, wheel/scrollbar,
    # resize smaller/larger, click to scroll and Ctrl+click extra viewport.
    "gui-town-directory": Script(
        "32bpp-optimized",
        (
            key("open the town directory by F5", "f5"),
            click("town directory: sort Name descending", 36, 44),
            click("town directory: sort Name ascending", 36, 44),
            choose("town directory: sort by Population", (109, 44), 65),
            click("town directory: sort Population descending", 36, 44),
            choose("town directory: sort by Rating", (109, 44), 75),
            click("town directory: toggle Rating sort order", 36, 44),
            click("town directory: toggle Rating sort order back", 36, 44),
            choose("town directory: sort by Name again", (109, 44), 55),
            key("town directory: focus filter by F hotkey", "f"),
            text("town directory: filter matching towns", "an"),
            text("town directory: filter to zero matches (NONE)", "zzzz"),
            key("town directory: clear filter with Escape (ACTION_CLEAR)", "escape"),
            wheel("town directory: scroll down with wheel", 97, 126, -3),
            drag("town directory: drag scrollbar thumb down", (201, 80), (201, 150)),
            drag("town directory: resize smaller to minimum", (201, 209), (201, 100)),
            drag("town directory: resize larger", (201, 110), (280, 300)),
            click("town directory: click a town row to scroll main view", 97, 56),
            click(
                "town directory: Ctrl+click a town row for extra viewport",
                97,
                68,
                ctrl=True,
            ),
        ),
        save=COMPANIES_SAVE,
        changes={
            "DATE": {0: {"pause_mode": 1}},
            "CITY": {
                # Boundary values for directory rating icons: <= -200 appalling,
                # -199..400 mediocre, > 400 good; plus tie (401 on two towns).
                0: {"have_ratings": 1, "ratings": (-200, *([500] * 14))},
                1: {"have_ratings": 1, "ratings": (-199, *([500] * 14))},
                2: {"have_ratings": 1, "ratings": (400, *([500] * 14))},
                3: {"have_ratings": 1, "ratings": (401, *([500] * 14))},
                4: {"have_ratings": 1, "ratings": (401, *([500] * 14))},
            },
        },
    ),
    # Town view + local authority: GS text, station noise, numeric cargo goals (required &
    # delivered), viewport wheel zoom, resize re-centre, centre view + Ctrl viewport, catchment
    # toggle and close cleanup, 9-company DrawRatings overflow resize across all 8 rating bands
    # + unrated exclusive company, zone toggle, strict `<` affordability (`avail == cost`),
    # double-click guard on unavailable action, double-click fallthrough and Do It button.
    "gui-town-authority": Script(
        "32bpp-optimized",
        (
            at_tile(
                click("open town 1 view (numeric required goal)", 320, 205), 84, 100
            ),
            click("town 1 view: close it", 6, 29),
            at_tile(
                click("open town 3 view (numeric delivered goal)", 320, 205), 39, 34
            ),
            click("town 3 view: close it", 6, 29),
            at_tile(click("open town 4 view (GS text, noise)", 320, 205), 80, 36),
            by_console(
                "town 4 view: enable station noise (ResizeWindowAsNeeded)",
                "setting economy.station_noise_level 1",
            ),
            wheel("town 4 view: wheel-zoom viewport in", 133, 84, -1),
            wheel("town 4 view: wheel-zoom viewport out", 133, 84, 1),
            drag(
                "town 4 view: resize larger (OnResize re-centre)",
                (259, 199),
                (320, 260),
            ),
            drag("town 4 view: resize back to minimum", (320, 260), (259, 199)),
            by_console(
                "main view: pan away from town 4 before Centre click",
                "scrollto instant 88 45",
            ),
            click("town 4 view: centre main view", 219, 30),
            click("town 4 view: Ctrl+centre opens extra viewport", 219, 30, ctrl=True),
            click("extra viewport: close it", 272, 29),
            click("town 4 view: toggle catchment on", 126, 199),
            click("town 4 view: toggle catchment off", 126, 199),
            click("town 4 view: toggle catchment on before authority", 126, 199),
            click("town 4 view: open Local Authority (9-company overflow)", 42, 199),
            click("local authority: toggle Zone on (show_zone kdtree)", 532, 30),
            click("local authority: toggle Zone off", 532, 30),
            click(
                "local authority: select Small advertising (avail > cost -> yellow)",
                431,
                177,
            ),
            click(
                "local authority: select Medium advertising (avail == cost -> red, enabled)",
                431,
                187,
            ),
            click(
                "local authority: select Large advertising (avail < cost -> red, disabled)",
                431,
                197,
            ),
            unseen(
                double_click(
                    "local authority: double-click unavailable Large (no command)",
                    431,
                    197,
                )
            ),
            double_click(
                "local authority: double-click affordable Small (fallthrough)", 431, 177
            ),
            click("local authority: single-click Do It for second Small", 424, 311),
            click("local authority: select Road reconstruction", 431, 207),
            by_console(
                "local authority: disable fund_roads while selected",
                "setting economy.fund_roads 0",
            ),
            click("local authority: close it", 272, 29),
            click("town 4 view: close with catchment active (clears highlight)", 6, 29),
        ),
        commands=("CmdDoTownAction", "CmdChangeSetting"),
        save=ROOT / "migration/saves/own-scripts-april.sav",
        files=CLEAR_CONSOLE,
        changes={"PATS": {0: PAUSED_WORK}},
        changed_by=_authority_nine_companies,
    ),
    # Arctic climate + Hebrew RTL + wallclock + seasonal snowline NewGRF crossing a town's
    # altitude across a day boundary (`REQUIRED_WINTER` -> `REQUIRED_GENERAL` via daily timer),
    # delivered winter goal, RTL directory & authority with disabled actions (`GetNthSetBit`).
    "gui-town-climates-rtl": Script(
        "32bpp-optimized",
        (
            key("open town directory in RTL by F5", "f5"),
            click("town directory RTL: close it", 633, 30),
            at_tile(
                click("open town 2 view (delivered winter, growing)", 345, 208), 59, 100
            ),
            at_tile(
                click("open town 0 view (REQUIRED_WINTER before day tick)", 355, 205),
                69,
                75,
            ),
            click(
                "main toolbar RTL: unpause across 16->17 Jan day boundary", 629, 11, 20
            ),
            click("main toolbar RTL: pause again after snowline drop", 629, 11),
            click("town 0 view RTL: open Local Authority", 339, 209),
            click("local authority RTL: select row 0 (Small advertising)", 474, 165),
            click(
                "local authority RTL: select row 3 (Build statue via GetNthSetBit)",
                474,
                195,
            ),
            click(
                "local authority RTL: select row 5 (Buy rights wallclock minutes)",
                474,
                215,
            ),
            click("local authority RTL: toggle Zone on", 374, 30),
            click("local authority RTL: toggle Zone off", 374, 30),
        ),
        commands=("CmdPause",),
        settings={"misc": {"language": "hebrew.lng"}},
        save=ROOT / "migration/saves/community-arctic-1970.sav",
        newgrf_snowline=True,
        files=CLEAR_CONSOLE,
        changes={
            "PATS": {
                0: {
                    **PAUSED_WORK,
                    "economy.timekeeping_units": 1,
                    "economy.fund_roads": 0,
                    "economy.bribe": 0,
                    "economy.station_noise_level": 1,
                }
            }
        },
        changed_by=_arctic_human_paused,
    ),
    # In-game Found Town with `TF_CUSTOM_LAYOUT`: hidden editor panes (`SZSP_HORIZONTAL`/
    # `SZSP_VERTICAL`), size/city/layout buttons, double-click OSK mode 1 + `UpdateOSKOriginalText`
    # on randomize + OSK cancel, custom name, Shift cost estimate (no rerandomize), place town
    # (`CmdFoundTown` + `CcFoundTown` tool reset), Escape abort, and closing with child OSK open.
    "gui-town-found-game": Script(
        "32bpp-optimized",
        (
            choose("towns menu: open Found Town", (MENUS["towns"], 11), 38),
            click("found town: select Small size", 36, 113),
            click("found town: select Random size", 70, 125),
            click("found town: select Medium size", 103, 113),
            click("found town: toggle City on", 70, 139),
            click("found town: toggle City off", 70, 139),
            click("found town: select Original road layout", 36, 165),
            click("found town: select 2x2 grid road layout", 36, 177),
            click("found town: select 3x3 grid road layout", 103, 177),
            click("found town: select Random road layout", 70, 189),
            click("found town: select Better roads layout", 103, 165),
            at_tile(click("found town: activate New Town tool", 70, 47), 98, 97),
            double_click(
                "found town: double-click editbox to open OSK (mode 1)", 70, 73
            ),
            drag("OSK: move clear of centre tile", (320, 178), (480, 330)),
            with_held(
                "shift",
                click("main view: Shift+click tile for cost estimate", 320, 240),
            ),
            click(
                "main view: found town while OSK open (CcFoundTown + UpdateOSKOriginalText)",
                320,
                240,
            ),
            click("OSK: type letter to dirty editbox", 390, 403),
            click("OSK: cancel (restores updated random name)", 408, 369),
            at_tile(click("found town: randomize town name", 70, 87), 30, 15),
            together(
                "found town: type custom town name",
                click("", 129, 73),
                text("", "Newville"),
            ),
            click("found town: activate New Town tool for custom name", 70, 47),
            click("main view: place custom-named town", 320, 240),
            click("found town: activate New Town tool before Escape", 70, 47),
            key("found town: abort placement with Escape", "escape"),
            click("found town: select 3x3 grid layout before mode switch", 103, 177),
            by_console(
                "found town: disable custom layout while open",
                "setting economy.found_town 1",
            ),
            at_tile(
                click("found town: activate New Town tool after layout reset", 70, 47),
                45,
                25,
            ),
            click("main view: place town using game setting layout", 320, 240),
            double_click("found town: reopen OSK before closing parent", 70, 73),
            click("found town: close with child OSK open", 6, 29),
        ),
        commands=("CmdFoundTown", "CmdChangeSetting"),
        save=LATER_SAVE,
        settings={"gui": {"persistent_buildingtools": "false", "osk_activation": 1}},
        files=CLEAR_CONSOLE,
        changes={
            "DATE": {0: {"pause_mode": 1}},
            "PATS": {0: {**PAUSED_WORK, "economy.found_town": 2}},
            "PLYR": {0: {"money": 10**9}},
        },
    ),
    # Scenario editor Found Town, Town Directory (`SPR_TOWN_RATING_NA`) and desert Town View
    # (`_town_editor_view_desc`, `TOWN_GROWTH_DESERT`): Large + 2x2 layout, Random town
    # (`CcFoundRandomTown`), Many random towns (`GenerateTowns`), Load from file (`shows_folder`),
    # Expand All + persistent static `expand_modes`, editor view Expand/Buildings/Roads/Catchment/
    # Delete (`CmdDeleteTown`).
    "gui-town-editor": Script(
        "32bpp-optimized",
        (
            choose("editor toolbar: open Found Town", (433, 11), 28),
            click("editor found town: select Large size", 36, 167),
            click("editor found town: select 2x2 grid layout", 36, 219),
            click("editor found town: create Random Town (CcFoundRandomTown)", 70, 61),
            together(
                "editor found town: create 3 many random towns (GenerateTowns)",
                click("", 70, 75),
                key("", "backspace"),
                key("", "backspace"),
                key("", "backspace"),
                text("", "3"),
                key("", "return"),
            ),
            click("editor found town: open Load from file dialog", 70, 89),
            click("load town data dialog: close it", 197, 87),
            click("editor found town: toggle Expand Roads off", 103, 271),
            click("editor found town: Expand All Towns (Buildings only)", 70, 257),
            click("editor found town: toggle Expand Buildings off", 36, 271),
            click("editor found town: toggle Expand Roads on", 103, 271),
            click("editor found town: close to test static expand_modes", 6, 29),
            choose(
                "editor toolbar: reopen Found Town (expand_modes persisted)",
                (433, 11),
                28,
            ),
            click("editor found town: close it", 6, 29),
            choose("editor: open Town Directory (SPR_TOWN_RATING_NA)", (333, 11), 58),
            click("open generated town editor view for clean Delete", 320, 224),
            click(
                "generated town editor view: Delete town (CmdDeleteTown succeeds)",
                287,
                191,
            ),
            click("editor town directory: close it", 6, 29),
            at_tile(
                click("open town 0 editor view (TOWN_GROWTH_DESERT)", 352, 224), 41, 87
            ),
            click("town 0 editor view: Expand Buildings", 114, 208),
            click("town 0 editor view: Expand Roads", 214, 208),
            click("town 0 editor view: Expand (Buildings+Roads)", 30, 208),
            click("town 0 editor view: toggle Catchment on", 180, 221),
            click("town 0 editor view: close with catchment active", 6, 29),
        ),
        commands=("CmdFoundTown", "CmdExpandTown", "CmdDeleteTown"),
        save=LATER_SAVE,
        editor=True,
        shows_folder=True,
        files=CLEAR_CONSOLE,
        changes={
            "PATS": {0: {"game_creation.landscape": 2}},
            "CITY": {
                0: {
                    "goal": (0, 0, 0, 0, 0xFFFFFFFF, 0xFFFFFFFF),
                    "received[5]/old_act": 5,
                }
            },
        },
        changed_by=_editor_desert_town,
    ),
    # Landscaping limits, low-cash partial stops, recursive raise, map_height_limit=15 refusal,
    # Autoremove2x2 two-pass/indirect terraform, partial clear against transmitter, bridge/tunnel
    # middle terraform, void edge, occupied clear refusal, and paused Save/Load reload (#1774).
    "gui-landscape-limits": Script(
        "32bpp-optimized",
        (
            # 1. Start paused at (96, 98) with low cash (260), terraform_limit = 2<<16, clear_limit = 0.
            at_tile(key("open landscaping toolbar", "l"), 96, 98),
            key("landscaping: raise land", "w"),
            click("raise corner (96,98) consuming 1 terraform unit", *corner_at(0, 0)),
            key("landscaping: level land", "e"),
            drag(
                "level land partial terraform_limit=1<<16 stop",
                tile_at(-1, -1),
                tile_at(1, 1),
            ),
            key("landscaping: raise land at terraform_limit=0", "w"),
            click("raise land refused at terraform_limit=0", *corner_at(1, 0)),
            key("landscaping: demolish at clear_limit=0", "d"),
            click("demolish refused at clear_limit=0", *tile_at(1, 0)),
            # 2. Briefly enable limit replenishment and unpause ~4 ticks (~120 tiles < burst 500),
            #    then freeze replenishment at 0 so limits stay non-default and decrement cleanly.
            by_console(
                "enable terraform replenishment",
                "setting construction.terraform_per_64k_frames 2000000",
            ),
            by_console(
                "enable clear replenishment",
                "setting construction.clear_per_64k_frames 2000000",
            ),
            together(
                "unpause briefly to replenish limits then pause",
                key("", "f1", wait=10),
                key("", "f1", wait=4),
            ),
            by_console(
                "freeze terraform replenishment",
                "setting construction.terraform_per_64k_frames 0",
            ),
            by_console(
                "freeze clear replenishment",
                "setting construction.clear_per_64k_frames 0",
            ),
            # 3. Low-cash partial CmdLevelLand (nonflat farmland (90,97)..(96,97): heights 2,2,2,1,1,1,1)
            #    and low-cash partial CmdClearArea stops.
            key("landscaping: level land low-cash", "e"),
            at_tile(
                drag(
                    "level land partial low-cash stop",
                    corner_at(-4, 0),
                    corner_at(2, 0),
                ),
                94,
                97,
            ),
            key("landscaping: demolish low-cash", "d"),
            at_tile(
                drag(
                    "demolish partial low-cash stop",
                    tile_at(-2, -2),
                    tile_at(2, 2),
                ),
                96,
                98,
            ),
            # 4. Close error/toolbar so CheatWindow opens at (0, 22), then +£10M.
            key("close windows before cheats", "delete"),
            key("open cheats for money", "ctrl+alt+c"),
            click("cheats: +£10M", 17, 47),
            click("cheats: close", 6, 28),
            # 5. Build Autoremove2x2 on untouched flat clear (100, 96) and terraform under it.
            at_tile(key("open landscaping for Autoremove2x2", "l"), 103, 93),
            key("open object picker", "p"),
            click("place Autoremove2x2 at (100,96)", *tile_at(-3, 3)),
            key("close object picker", "delete"),
            by_console("save Autoremove2x2 built checkpoint", "save autoremove_built"),
            at_tile(key("open landscaping under Autoremove2x2", "l"), 100, 96),
            key("landscaping: raise land under Autoremove2x2", "w"),
            click(
                "raise corner (101,97) under Autoremove2x2 (two_pass+indirect)",
                *corner_at(1, 1),
            ),
            # 6. 3-level recursive raise (1->4) at (97, 99) + legal map_height_limit=15 refusal at (66, 56).
            at_tile(click("raise (97,99) 1->2", *corner_at(1, 1)), 96, 98),
            click("raise (97,99) 2->3", *corner_at(1, 1)),
            click("raise (97,99) 3->4 (recursive)", *corner_at(1, 1)),
            at_tile(
                click(
                    "raise (66,56) 15->16 refused by map_height_limit=15",
                    *corner_at(0, 0),
                ),
                66,
                56,
            ),
            # 7. Road bridge across flat (95, 95) (abutments 94,95 & 96,95) and tunnel at (97, 92)..(99, 92).
            at_tile(click("raise abutment corner (94,95)", *corner_at(-1, 0)), 95, 95),
            click("raise abutment corner (94,96)", *corner_at(-1, 1)),
            click("raise abutment corner (97,95)", *corner_at(2, 0)),
            click("raise abutment corner (97,96)", *corner_at(2, 1)),
            at_tile(click("raise tunnel corner (98,92)", *corner_at(0, 0)), 98, 92),
            click("raise tunnel corner (98,93)", *corner_at(0, 1)),
            click("raise tunnel corner (99,92)", *corner_at(1, 0)),
            click("raise tunnel corner (99,93)", *corner_at(1, 1)),
            choose("open road toolbar", (MENUS["roads"], 11), 33),
            key("road toolbar: bridge", "b"),
            at_tile(
                drag(
                    "build road bridge across (94,95)..(96,95)",
                    tile_at(-1, 0),
                    tile_at(1, 0),
                ),
                95,
                95,
            ),
            click("bridges: choose wooden bridge", 430, 304),
            key("road toolbar: tunnel", "t"),
            at_tile(click("build road tunnel at (97,92)", *tile_at(-1, 0)), 98, 92),
            key("close road toolbar", "delete"),
            key("open landscaping for bridge/tunnel middle damage", "l"),
            key("landscaping: raise land under bridge middle", "w"),
            at_tile(
                click("raise under bridge (95,95) refused", *corner_at(0, 0)), 95, 95
            ),
            key("landscaping: lower land above tunnel middle", "q"),
            at_tile(
                click("lower above tunnel (98,92) refused", *corner_at(0, 0)), 98, 92
            ),
            # 8. Partial clear across clear (47, 31) + transmitter (47, 32) (CannotRemove).
            key("landscaping: demolish", "d"),
            at_tile(
                drag(
                    "demolish clear + transmitter (partial)",
                    tile_at(0, -1),
                    tile_at(0, 0),
                ),
                47,
                32,
            ),
            # 9. Void-tile terraform refusal at edge (0, 0) with freeform_edges=true.
            key("landscaping: raise land at void edge", "w"),
            at_tile(click("raise void corner (0,0) refused", *corner_at(-1, -1)), 1, 1),
            # 10. GUI clear refusal on vehicle-occupied road tile (70, 115).
            key("landscaping: demolish vehicle-occupied tile", "d"),
            at_tile(
                click("demolish occupied (70,115) refused", *tile_at(0, 0)), 70, 115
            ),
            # 11. Paused Save Game + Load Game + post-reload raise & clear (on tree tile 47,33).
            choose("save menu: open Save Game", (MENUS["save"], 11), 28),
            together(
                "save dialog: name limits_reload",
                click("", 195, 359),
                key("", "end", 1),
                *(key("", "backspace", 1),) * 40,
                text("", "limits_reload", 1),
            ),
            click("save dialog: click Save", 259, 373, 25),
            choose("save menu: open Load Game", (MENUS["save"], 11), 38),
            double_click("load dialog: load limits_reload.sav", 180, 184, 30),
            at_tile(key("post-reload: open landscaping", "l"), 99, 98),
            key("post-reload: raise land", "w"),
            click("post-reload: raise corner (99,98)", *corner_at(0, 0)),
            key("post-reload: demolish", "d"),
            at_tile(
                click("post-reload: demolish tree tile (47,33)", *tile_at(0, 0)),
                47,
                33,
            ),
        ),
        (
            "CmdLevelLand",
            "CmdClearArea",
            "CmdBuildObject",
            "CmdBuildBridge",
            "CmdBuildTunnel",
        ),
        save=LATER_SAVE,
        newgrf_objects=True,
        changed_by=_landscape_limits_save,
        changes={
            "DATE": {0: {"pause_mode": 1}},
            "VIEW": {0: {"zoom": 2}},
            "PATS": {
                0: {
                    **PAUSED_WORK,
                    "construction.map_height_limit": 15,
                    "construction.terraform_per_64k_frames": 0,
                    "construction.terraform_frame_burst": 500,
                    "construction.clear_per_64k_frames": 0,
                    "construction.clear_frame_burst": 500,
                }
            },
            "PLYR": {
                0: {
                    "money": 20000,
                    "current_loan": 0,
                    "terraform_limit": 2 << 16,
                    "clear_limit": 0,
                }
            },
        },
        files=CLEAR_CONSOLE,
        check_save=lambda path: _check_landscape_limits(path),
        compared_saves=("autoremove_built.sav", "limits_reload.sav"),
        witnesses=(
            ("landscape_cmd", ("recursive", "two_pass", "indirect", "partial")),
        ),
    ),
    # Object NewGRF callbacks (GRF v8 + v7), parent town PSA write/readonly + per-tile var 0x10
    # animation RNG words, autoslope allow/disable, level-5 HQ relocation + Land Area Info + Bus
    # Stop hover + bridge over HQ + unpaused cargo/TileLoop/TileLoopNorth + stop_ai water restore (#1774).
    "gui-object-callbacks": Script(
        "32bpp-optimized",
        (
            # 1. Build a height-2 bridge over flat height-0 (195, 75) via a 5-tile span
            #    (193, 75)..(197, 75), then place WaterBeacon (AllowUnderBridge, height 1: 0 + 1 < 2)
            #    underneath, then attempt CallbackV8 view 2 which reads var 0x60(0) == 3 (proving
            #    SlopeCheck fires before clear) before failing with STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST.
            at_tile(key("open landscaping at (195,75)", "l"), 195, 75),
            key("landscaping: lower (195,75) to flat height 0", "q"),
            click("lower (195,75) NW", *corner_at(0, 0)),
            click("lower (195,75) NE", *corner_at(0, 1)),
            click("lower (195,75) SW", *corner_at(1, 0)),
            click("lower (195,75) SE", *corner_at(1, 1)),
            key(
                "landscaping: raise outer bridge abutments at (193,75) & (197,75)", "w"
            ),
            click("raise abutment (193,75)", *corner_at(-2, 0)),
            click("raise abutment (193,76)", *corner_at(-2, 1)),
            click("raise abutment (198,75)", *corner_at(3, 0)),
            click("raise abutment (198,76)", *corner_at(3, 1)),
            choose("open road toolbar", (MENUS["roads"], 11), 33),
            key("road toolbar: bridge", "b"),
            drag(
                "build height-2 bridge over height-0 (195,75)",
                tile_at(-2, 0),
                tile_at(2, 0),
            ),
            click("bridges: choose wooden bridge", 338, 280),
            key("close road toolbar", "delete"),
            # 2. Place WaterBeacon under bridge at (195,75), then CallbackV8 (slope reject, view 0,
            #    view 1, view 2 over WaterBeacon under bridge), NorthAnimV8, and CallbackV7.
            key("open landscaping for object picker", "l"),
            key("open object picker", "p"),
            click("object picker: select WaterBeacon for under-bridge", 252, 146),
            at_tile(
                click(
                    "place WaterBeacon under height-2 bridge at (195,75)",
                    *tile_at(-3, 3),
                ),
                198,
                72,
            ),
            click("object picker: select CallbackV8", 252, 94),
            at_tile(
                click("CallbackV8 view 0 rejected on slope (194,75)", *tile_at(-3, 3)),
                197,
                72,
            ),
            at_tile(
                click("place CallbackV8 view 0 at (195,78)", *tile_at(-3, 3)),
                198,
                75,
            ),
            click("object picker: choose view 1", 109, 170),
            at_tile(
                click("place CallbackV8 view 1 at (198,78)", *tile_at(-3, 3)),
                201,
                75,
            ),
            click("object picker: choose view 2", 40, 220),
            at_tile(
                click(
                    "CallbackV8 view 2 over WaterBeacon under bridge refused",
                    *tile_at(-4, 0),
                ),
                199,
                75,
            ),
            click("object picker: select NorthAnimV8", 184, 146),
            at_tile(
                click("place NorthAnimV8 at (195,81)", *tile_at(-3, 3)),
                198,
                78,
            ),
            click("object picker: select V7 objects class", 67, 78),
            click("object picker: select CallbackV7", 184, 94),
            at_tile(
                click("CallbackV7 rejected on slope (194,75)", *tile_at(-3, 3)),
                197,
                72,
            ),
            at_tile(
                drag(
                    "CallbackV7 area build (198,81)..(199,82)",
                    tile_at(-3, 3),
                    tile_at(-2, 4),
                ),
                201,
                78,
            ),
            key("close object picker", "delete"),
            # 3. Autoslope allow (view 0) vs disable (view 1) + clear one CallbackV7 tile.
            at_tile(key("open landscaping for autoslope", "l"), 195, 78),
            key("landscaping: lower land for autoslope", "q"),
            click("autoslope allow on CallbackV8 view 0", *corner_at(0, 0)),
            click("autoslope disabled on CallbackV8 view 1", *corner_at(3, 0)),
            key("landscaping: demolish one CallbackV7", "d"),
            click("demolish CallbackV7 at (199,82)", *tile_at(4, 4)),
            key("close landscaping", "delete"),
            # 4. Change Company 0 colour (UpdateObjectColours -> OBJECT_COLOURS).
            key("open Company 0 view", "f9"),
            click("Company 0: open colour scheme", 156, 193),
            click("livery: open primary colour list", 197, 314),
            click("livery: choose dark blue", 197, 150),
            key("close livery and company view", "delete"),
            # 5. Switch to Company 1: relocate HQ to (146, 230) (level-5 MAP7==4), inspect Land Area
            #    Info, hover+build Bus Stop beside HQ at (146, 232), attempt bridge over HQ, WaterBeacons.
            key("open cheats to switch to Company 1", "ctrl+alt+c"),
            click("cheats: switch to Company 1", 17, 63),
            click("cheats: close", 6, 28),
            key("open Company 1 view", "f9"),
            click("Company 1: click Relocate HQ", 368, 62),
            at_tile(
                click("relocate Company 1 HQ to (146,230)", *tile_at(-3, 3)),
                149,
                227,
            ),
            key("close Company 1 view", "delete"),
            choose("help menu: open Land Area Info", (MENUS["help"], 11), 28),
            at_tile(
                click("Land Area Info on level-5 HQ (146,230)", *tile_at(0, 0)),
                146,
                230,
            ),
            key("close Land Area Info", "delete"),
            choose("open road toolbar for bus stop + bridge", (MENUS["roads"], 11), 33),
            click("road toolbar: choose bus stop", 474, 49),
            move(
                "hover bus stop at (146,232) showing HQ acceptance/supply",
                *tile_at(0, 2),
            ),
            click("build bus stop at (146,232) beside HQ", *tile_at(0, 2)),
            key("road toolbar: bridge over HQ", "b"),
            drag(
                "attempt bridge over HQ (build_above refusal)",
                tile_at(-1, 0),
                tile_at(2, 0),
            ),
            key("close road toolbar", "delete"),
            # Build WaterBeacon (Test objects class = 67,64; col 1, row 1 = 252,146) on canal/river/sea.
            key("open landscaping for WaterBeacon", "l"),
            key("open object picker for WaterBeacon", "p"),
            click("object picker: switch back to Test objects class", 67, 64),
            click("object picker: select WaterBeacon", 252, 146),
            at_tile(click("WaterBeacon on canal (72,111)", *tile_at(-3, 3)), 75, 108),
            click("WaterBeacon on river (73,111)", *tile_at(-2, 3)),
            at_tile(click("WaterBeacon on sea (4,4)", *tile_at(-3, 3)), 7, 1),
            key("close object picker", "delete"),
            # 6. Unpause for full 256-tick TileLoop cycles (HQ pass/mail + TileLoop + TileLoopNorth), then pause.
            key("unpause for TileLoop & animation ticks", "f1", wait=10),
            pause("run ~900 rounds (~540 ticks > 2 full TileLoop cycles)", 900),
            key("pause after TileLoop cycles", "f1", wait=10),
            key("close any AI debug popup", "delete"),
            by_console("save level-5 HQ checkpoint before stop_ai", "save hq_level5"),
            # 7. Switch back to Company 0 and delete Company 1 via stop_ai 2 (OBJECT_OWNER).
            key("open cheats to switch back to Company 0", "ctrl+alt+c"),
            click("cheats: switch to Company 0", 7, 63),
            click("cheats: close", 6, 28),
            by_console("delete AI company 1 via stop_ai 2", "stop_ai 2"),
        ),
        (
            "CmdBuildObject",
            "CmdBuildObjectArea",
            "CmdClearArea",
            "CmdLevelLand",
            "CmdBuildBridge",
            "CmdBuildRoadStop",
            "CmdSetCompanyColour",
            "CmdPause",
            "CmdCompanyCtrl",
        ),
        settings={"news_display": {"company_info": "off"}},
        save=WATER_STRUCTURES_SAVE,
        newgrf_objects=True,
        changed_by=_object_callbacks_save,
        files=CLEAR_CONSOLE,
        check_save=lambda path: _check_object_callbacks(path),
        compared_saves=("hq_level5.sav",),
        witnesses=(
            (
                "object",
                (
                    "build",
                    "clear",
                    "hq_grow",
                    "hq_relocate",
                    "area",
                    "autoslope",
                    "owner",
                    "colours",
                    "cargo",
                    "hq_pass",
                    "hq_mail",
                    "slope_callback",
                    "build_above",
                ),
            ),
        ),
    ),
    # All 12 non-oilrig animation-lifecycle operations while strictly PAUSED so pre-tick ANIT
    # ordering and MAPE AnimatedTileState (None=0, Deleted=1, Animated=3) are preserved (#1774).
    "gui-animation-lifecycle": Script(
        "32bpp-optimized",
        (
            # 1. Build 2 surviving WaterBeacons + 1 cleared WaterBeacon as Company 0 (cell 252,146).
            key("open landscaping for WaterBeacon", "l"),
            key("open object picker for WaterBeacon", "p"),
            click("object picker: select WaterBeacon", 252, 146),
            at_tile(
                click("build survivor WaterBeacon 1 at (4,5)", *tile_at(-3, 3)),
                7,
                2,
            ),
            click("build survivor WaterBeacon 2 at (4,6)", *tile_at(-3, 4)),
            click("build clear-target WaterBeacon at (4,7)", *tile_at(-3, 5)),
            key("close object picker", "delete"),
            at_tile(key("open landscaping to clear WaterBeacon", "l"), 4, 7),
            key("landscaping: demolish", "d"),
            click("object-clear WaterBeacon at (4,7)", *tile_at(0, 0)),
            key("close landscaping", "delete"),
            # 2. Build an empty City Airport at (144, 228) (animated radar added to ANIT) then remove it.
            choose("open airport toolbar", (MENUS["airports"], 11), 33),
            click("airport toolbar: open build airport", 587, 49),
            choose("airport picker: select Large airports class", (520, 94), 114),
            at_tile(
                click("build empty City Airport at (144,228)", *tile_at(2, -2)),
                142,
                230,
            ),
            key("close airport picker", "delete"),
            at_tile(key("open landscaping to demolish airport", "l"), 144, 228),
            key("landscaping: demolish airport", "d"),
            click("airport-remove City Airport at (144,228)", *tile_at(0, 0)),
            key("close landscaping", "delete"),
            # 3. Switch to Company 1: build 1 WaterBeacon at (4,8), remove roadstop (keep rail
            #    station (22,31) alive for takeover preserve, direct rail-remove, and stop_ai remove).
            key("open cheats to switch to Company 1", "ctrl+alt+c"),
            click("cheats: switch to Company 1", 17, 63),
            click("cheats: close", 6, 28),
            key("open landscaping for Company 1 WaterBeacon", "l"),
            key("open object picker for Company 1 WaterBeacon", "p"),
            click("object picker: select WaterBeacon", 252, 146),
            at_tile(
                click("build Company 1 WaterBeacon at (4,8)", *tile_at(-3, 3)),
                7,
                5,
            ),
            key("close object picker", "delete"),
            key("open landscaping to demolish Company 1 roadstop", "l"),
            key("landscaping: demolish Company 1 roadstop", "d"),
            at_tile(click("roadstop-remove at (131,130)", *tile_at(0, 0)), 131, 130),
            key("close landscaping", "delete"),
            # 4. Switch back to Company 0: house-replace, house-clear, industry-terraform (lower), industry-clear.
            key("open cheats to switch back to Company 0", "ctrl+alt+c"),
            click("cheats: switch to Company 0", 7, 63),
            click("cheats: close", 6, 28),
            choose("towns menu: open house picker", (MENUS["towns"], 11), 38),
            click("house picker: allow replace", 74, 253),
            at_tile(click("house-replace at (192,16)", *tile_at(-3, 3)), 195, 13),
            key("close house picker", "delete"),
            key("open landscaping to demolish house & industry", "l"),
            key("landscaping: demolish house & industry", "d"),
            at_tile(click("house-clear at (192,17)", *tile_at(0, 0)), 192, 17),
            at_tile(
                click("industry-clear INDY[2] at (201,163)", *tile_at(0, 0)),
                201,
                163,
            ),
            key("landscaping: lower land for industry-terraform (autoslope)", "q"),
            at_tile(
                click("industry-terraform INDY[0] at (239,76)", *corner_at(0, 0)),
                239,
                76,
            ),
            key("close landscaping", "delete"),
            # 5. Save paused pre-takeover checkpoint via Save Game.
            choose("save menu: open Save Game", (MENUS["save"], 11), 28),
            together(
                "save dialog: name anim_pre_takeover",
                click("", 195, 359),
                key("", "end", 1),
                *(key("", "backspace", 1),) * 40,
                text("", "anim_pre_takeover", 1),
            ),
            click("save dialog: click Save", 259, 373, 25),
            # 6. Hostile takeover (rail station-preserve + object-preserve) -> save preserved.sav.
            choose("companies menu: open AI company 1", (MENUS["companies"], 11), 38),
            click("company 1: open hostile takeover dialog", 368, 184),
            click("buy company: click Yes", 225, 365),
            by_console("save preserved takeover state", "save preserved"),
            # 7. Directly demolish acquired rail station (22,31) (rail-remove) -> save rail_removed.sav.
            key("open landscaping to demolish acquired rail station", "l"),
            key("landscaping: demolish rail station", "d"),
            at_tile(click("rail-remove at (22,31)", *tile_at(0, 0)), 22, 31),
            key("close landscaping", "delete"),
            by_console("save post-rail-remove state", "save rail_removed"),
            # 8. Reload anim_pre_takeover.sav (row 2 y=204 under rail_removed/preserved) & stop_ai 2
            #    (rail station-remove + object-remove).
            choose("save menu: open Load Game", (MENUS["save"], 11), 38),
            double_click("load dialog: load anim_pre_takeover.sav", 180, 204, 30),
            by_console("delete AI company 1 via stop_ai 2", "stop_ai 2"),
        ),
        (
            "CmdBuildObjectArea",
            "CmdBuildAirport",
            "CmdClearArea",
            "CmdPlaceHouse",
            "CmdLevelLand",
            "CmdBuyCompany",
            "CmdCompanyCtrl",
        ),
        settings={"news_display": {"company_info": "off"}},
        save=WATER_STRUCTURES_SAVE,
        newgrf_objects=True,
        changed_by=_animation_lifecycle_save,
        files=CLEAR_CONSOLE,
        check_save=lambda path: _check_animation_lifecycle(path),
        compared_saves=("anim_pre_takeover.sav", "preserved.sav", "rail_removed.sav"),
    ),
}


def steps(name: str) -> list[Step]:
    """The scenario's steps between the two that every script has."""
    script = SCRIPTS[name]
    saved = script.loads and script.seed is None
    loaded = "the save is loaded" if saved else "the game has started"
    return [
        Step(loaded, "enter", (), ("enter", "motion 320 240"), LOADING),
        *script.steps,
        *([unseen(close("the window is closed", 1))] if script.closes else []),
    ]


def script_text(name: str, replacements: Mapping[str, str] | None = None) -> str:
    """The library's script. Mark `2 * i` begins the approach of step `i` and
    `2 * i + 1` its input, so that a frame which the moving mouse changes is not
    taken for the input's effect."""
    lines = []
    for index, step in enumerate(steps(name)):
        if step.approach:
            lines += [f"step {2 * index}", *step.approach]
        lines += [f"step {2 * index + 1}", *step.act, f"round {step.wait}"]
    rendered = "".join(f"{line}\n" for line in lines)
    for token, value in (replacements or {}).items():
        rendered = rendered.replace(token, value)
    return rendered


def described(name: str, mark: int) -> str:
    step = steps(name)[mark // 2]
    moving = "" if mark % 2 else ", as the mouse moves there"
    return f'step {mark // 2} "{step.label}" ({step.what}){moving}'


def start(script: Script) -> Scenario:
    """What the game begins with: a map of 64 by 64 tiles, the save or the title screen."""
    if script.seed is not None:
        generated = {"seed": script.seed, "map_log2": 6, "land_generator": 1}
        return cast(Scenario, {"kind": "generate", **generated})
    if script.loads:
        return cast(Scenario, {"kind": "save", "save": str(script.save)})
    return cast(Scenario, {"kind": "title"})


def scenarios(soak: bool) -> list[Scenario]:
    return [
        {
            "name": name,
            "gui": name,
            **start(script),
            **({"saveless": True} if script.saveless else {}),
            **({"gameless": True} if script.gameless else {}),
            "save_config": True,
            **({"sound_driver": "-ssdl"} if script.sound_ticks else {}),
            "video": (
                f"-v{'sdl' if script.opengl is None else 'sdl-opengl'}:"
                + ",".join(("no_threads", *script.video_params))
            ),
            "ticks": 1,
            "short_checkpoint": True,
            **({"witnesses": True} if script.witnesses else {}),
            **({"settings": script.settings} if script.settings else {}),
        }
        for name, script in SCRIPTS.items()
    ]


def prepared_save(scenario: Scenario, script: Script, job: core.Job) -> Path:
    """The scenario's save, with everything that its script changes in it."""
    save = comparable_save(scenario, job)
    for wanted, change in (
        (script.newgrf_lookups, newgrf_drawing.lookup_save),
        (script.newgrf_badges, newgrf_badges.badge_save),
        (script.newgrf_trams, newgrf_trams.tram_save),
        (script.newgrf_bridges, newgrf_bridges.bridge_save),
        (script.drawn_industries, drawn_industries.picker_save),
        (script.newgrf_cursor, newgrf_cursor.cursor_save),
        (script.newgrf_income, newgrf_income.income_save),
        (script.newgrf_industries, newgrf_industries.industry_save),
        (script.newgrf_objects, newgrf_objects.objects_save),
        (script.newgrf_chain_house, newgrf_industries.chain_house_save),
        (script.newgrf_snowline, newgrf_snowline.snowline_save),
        (script.drawn_stations, drawn_stations.picker_save),
    ):
        if wanted:
            save = change(save, save.parent)
    if script.debug_grf:
        save = newgrf_debug.save_for(save, save.parent, script.debug_grf)
    if script.pickers:
        save = newgrf_pickers.picker_save(save, save.parent, script.pickers)
    if script.changes:
        changed = save.with_name("changed.sav")
        core.patch(save, changed, script.changes)
        save = changed
    if script.additions:
        save = toolbar_save(save, script.additions)
    if script.changed_by:
        save = script.changed_by(save)
    if script.game_script:
        started = save.with_name("game-script.sav")
        name = script.game_script[1].encode()
        started.write_bytes(savegame.set_game_script(save.read_bytes(), name))
        save = started
    return save


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    libraries = [
        str(
            preload.library(
                LIBRARY_SOURCE, "openttd_gui_input", job.out / "gui-input", job.env
            )
        )
    ]
    if sanitized():
        libraries.insert(0, preload.address_sanitizer(job.env))
    script = SCRIPTS[scenario["gui"]]
    prepared: Scenario = {**scenario, "preload": ":".join(libraries)}
    folder = job.out / scenario["name"]
    if script.networked:
        prepared["executables"] = prepared_console(
            "gui", adapter, job.binaries, job.builds, folder / "relinked", job.env
        )
    if script.without:
        binaries = prepared.get("executables", job.binaries)
        prepared["executables"] = {
            role: runtime_without(
                script.without,
                folder / "runtime" / role,
                job.builds[role],
                binary,
                bootstrap_graphics=script.bootstrap_graphics,
            )
            for role, binary in binaries.items()
        }
    if script.bootstrap_graphics:
        prepared["script_replacements"] = bootstrap_replacements(
            job.builds["reference"]
        )
    if not script.fonts:
        fonts_file = job.out / scenario["name"] / "fonts.conf"
        fonts_file.parent.mkdir(parents=True, exist_ok=True)
        fonts_file.write_text('<?xml version="1.0"?><fontconfig></fontconfig>\n')
        prepared["fonts_file"] = str(fonts_file.absolute())
    if script.shows_folder:
        prepared["folder"] = str((job.out / scenario["name"] / "game").absolute())
    if scenario["kind"] == "save":
        prepared["save"] = str(prepared_save(scenario, script, job))
    elif scenario["kind"] == "generate" or script.networked:
        check_base_graphics(job)
    return prepared


def toolbar_save(save: Path, additions: Additions) -> Path:
    """The save, paused, with every entry that a toolbar's menus can have: towns and houses
    may be placed, and there are a goal, a page of the story book and any league tables."""
    allowed = {"economy.found_town": 1, "economy.place_houses": 1}
    patched = save.with_name("allowed.sav")
    changes = {
        "PATS": {0: allowed},
        "PLYR": {0: {"money": 10**9}},  # Enough to found a town.
        "DATE": {0: {"pause_mode": 1}},  # `PauseMode::Normal` is the lowest bit.
    }
    core.patch(save, patched, changes)
    records = Records(
        goals=[Goal(EVERYONE, "Carry coal", progress="half")],
        pages=[Page(EVERYONE, "The first page")],
        tables=[Table(title, "Header", "Footer") for title in additions.leagues],
    )
    target = save.with_name("toolbar.sav")
    target.write_bytes(objective_records.add(patched.read_bytes(), records))
    return target


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    """The game of a networked script, which a run and CI's bundle build once."""
    return gui_network.relinked(build, folder, env, "gui")


BOOTSTRAP_GRAPHICS_FILES: tuple[tuple[str, str], ...] = (
    ("base", "ogfx1_base.grf"),
    ("arctic", "ogfxc_arctic.grf"),
    ("tropical", "ogfxh_tropical.grf"),
    ("toyland", "ogfxt_toyland.grf"),
    ("logos", "ogfxi_logos.grf"),
    ("extra", "ogfxe_extra.grf"),
)


def bootstrap_graphics_archive(build: Path) -> bytes:
    """Build a project-authored `.obg` descriptor referencing the runtime's graphics files."""
    folder = build / "baseset/opengfx"
    md5_lines = [
        f"{filename} = {newgrf_drawing.md5sum((folder / filename).read_bytes()).hex()}"
        for _, filename in BOOTSTRAP_GRAPHICS_FILES
    ]
    descriptor = (
        "\n".join(
            [
                "[metadata]",
                "name = BootstrapFixture",
                "shortname = BSGF",
                "version = 1",
                "description = First-party bootstrap graphics descriptor.",
                "palette = DOS",
                "blitter = 8bpp",
                "",
                "[files]",
                *(
                    f"{slot} = {filename}"
                    for slot, filename in BOOTSTRAP_GRAPHICS_FILES
                ),
                "",
                "[md5s]",
                *md5_lines,
                "",
                "[origin]",
                "default = Local bootstrap test fixture.",
            ]
        ).encode()
        + b"\n"
    )
    return _tar_gz({"opengfx/bootstrap.obg": descriptor})


def bootstrap_replacements(build: Path) -> dict[str, str]:
    """Wire packets for `gui-bootstrap-download` using a project-authored `.obg` descriptor."""
    archive = bootstrap_graphics_archive(build)
    split = len(archive) // 2
    info_bytes = content_protocol.info(
        content_protocol.BASE_GRAPHICS,
        1,
        len(archive),
        b"BootstrapFixture",
        version=b"1",
        uid=int.from_bytes(b"BSGF", "little"),
    )
    part1 = gui_network.content_download_metadata(
        content_protocol.BASE_GRAPHICS, 1, "opengfx", len(archive)
    ) + gui_network.content_download_chunk(archive[:split])
    part2 = (
        gui_network.content_download_chunk(archive[split:])
        + gui_network.content_download_end()
    )
    return {
        "<BOOTSTRAP_INFO>": info_bytes.hex(),
        "<BOOTSTRAP_PART1>": part1.hex(),
        "<BOOTSTRAP_PART2>": part2.hex(),
    }


def runtime_without(
    without: tuple[str, ...],
    folder: Path,
    build: Path,
    binary: Path,
    *,
    bootstrap_graphics: bool = False,
) -> Path:
    """A link to a role's binary, in a folder that lacks some files of its build."""
    folder.mkdir(parents=True)
    files.bring_along(build, folder, without)
    if bootstrap_graphics:
        target = folder / "baseset" / "opengfx.tar" / "opengfx"
        target.mkdir(parents=True)
        for entry in sorted((build / "baseset" / "opengfx").iterdir()):
            if entry.suffix.lower() != ".obg":
                (target / entry.name).symlink_to(entry)
    (folder / "openttd").symlink_to(binary)
    return folder / "openttd"


def _install_staged_files(script: Script, run_dir: Path) -> None:
    """Write staged `files` and `extra_saves`, then apply any pinned `file_mtimes`."""
    for file, contents in script.files.items():
        target = run_dir / file
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(
            contents if isinstance(contents, bytes) else contents.encode()
        )
    for file, changes in script.extra_saves.items():
        target = run_dir / file
        target.parent.mkdir(parents=True, exist_ok=True)
        core.patch(script.save, target, changes)
    for file, timestamp in script.file_mtimes.items():
        os.utime(run_dir / file, (timestamp, timestamp))


def install(scenario: Scenario, run_dir: Path) -> None:
    (run_dir / SCRIPT).write_text(
        script_text(scenario["gui"], scenario.get("script_replacements"))
    )
    script = SCRIPTS[scenario["gui"]]
    if folder := scenario.get("folder"):
        link = Path(folder)
        link.parent.mkdir(parents=True, exist_ok=True)
        link.unlink(missing_ok=True)
        link.symlink_to(run_dir.absolute())
    for wanted, install_files in (
        (script.newgrf_lookups, newgrf_drawing.install_lookups),
        (script.newgrf_badges, newgrf_badges.install_badges),
        (script.newgrf_trams, newgrf_trams.install_trams),
        (script.newgrf_bridges, newgrf_bridges.install_bridges),
        (script.drawn_industries, drawn_industries.install_file),
        (script.newgrf_cursor, newgrf_cursor.install_cursor),
        (script.debug_grf, newgrf_debug.install_debug),
        (script.newgrf_income, newgrf_income.install_income),
        (script.newgrf_industries, newgrf_industries.install_industries),
        (script.newgrf_objects, newgrf_objects.install_objects),
        (script.newgrf_chain_house, newgrf_industries.install_chain_house),
        (script.newgrf_snowline, newgrf_snowline.install_snowline),
        (script.drawn_stations, drawn_stations.install_pickers),
    ):
        if wanted:
            install_files(run_dir)
    if script.pickers:
        newgrf_pickers.install_pickers(run_dir, script.pickers)
    if script.game_script:
        folder = script.game_script[0]
        shutil.copytree(ROOT / "tools" / folder, run_dir / "game" / folder)
    if script.content:
        community_ai.install_content(script.content, run_dir)
    if script.title_signs:
        title = savegame.uncompressed(TITLE_GAME.read_bytes())
        target = run_dir / "baseset" / TITLE_GAME.name
        target.parent.mkdir()
        target.write_bytes(
            savegame.set_texts(title, "SIGN", "name", script.title_signs)
        )
    _install_staged_files(script, run_dir)


def game_args(scenario: Scenario) -> list[str]:
    script = SCRIPTS[scenario["gui"]]
    has_newgrf = (
        script.newgrf_lookups
        or script.newgrf_badges
        or script.drawn_industries
        or script.drawn_stations
        or script.pickers
        or script.newgrf_trams
        or script.newgrf_bridges
        or script.newgrf_cursor
        or script.debug_grf
        or script.newgrf_income
        or script.newgrf_industries
        or script.newgrf_objects
        or script.newgrf_chain_house
        or script.newgrf_snowline
    )
    levels = "driver=1,grf=1" if has_newgrf else "driver=1"
    # `-e` after `-g`, which stands before these.
    editor = ["-e"] if script.editor else []
    no_scan = ["-Q"] if script.skip_newgrf_scan else []
    # The last `-c` counts.
    folder = scenario.get("folder")
    config = ["-c", f"{folder}/openttd.cfg"] if folder else []
    blitter = [] if script.chooses else ["-b", script.blitter]
    return [*blitter, "-d", levels, *editor, *no_scan, *config]


def game_environment(scenario: Scenario) -> dict[str, str]:
    script = SCRIPTS[scenario["gui"]]
    opengl = script.opengl
    return {
        **(gui_network.environment() if script.networked else {}),
        "SDL_VIDEODRIVER": "dummy",
        **({} if opengl is None else {**OPENGL, **opengl}),
        "OPENTTD_HARNESS_PRELOAD": scenario["preload"],
        **(
            {"OPENTTD_GUI_FOLDER": folder} if (folder := scenario.get("folder")) else {}
        ),
        **(
            {"FONTCONFIG_FILE": fonts_file}
            if (fonts_file := scenario.get("fonts_file"))
            else {}
        ),
        **(
            {"OPENTTD_GUI_REFRESH_RATE": str(script.refresh_rate)}
            if script.refresh_rate is not None
            else {}
        ),
        **({"OPENTTD_GUI_PERF_CLOCK": "1"} if script.perf_clock else {}),
        **(
            {"SDL_AUDIODRIVER": "dummy", "OPENTTD_GUI_SOUND_TICKS": "1"}
            if script.sound_ticks
            else {}
        ),
    }


FRAME, STEP = (int.from_bytes(word, "little") for word in (b"FRAM", b"STEP"))


class Entry(NamedTuple):
    """One entry of a record (`screen.rs`): the start of a mark, or a changed frame with
    its size and the place of its runs."""

    round: int
    mark: int
    size: tuple[int, int] | None = None
    start: int = 0
    end: int = 0


class Record:
    """What one game showed. The last entry of a game that crashed may be cut short;
    it is left out."""

    def __init__(self, run_dir: Path) -> None:
        path = run_dir / RECORD
        if not path.is_file():
            raise RuntimeError(
                f"{run_dir}: no {RECORD}; the input library was not loaded"
            )
        data = path.read_bytes()
        self.words = array.array("I", data[: len(data) // 4 * 4])
        self.entries = list(self._entries())

    def _entries(self) -> Iterator[Entry]:
        words, at = self.words, 0
        while at + 3 <= len(words):
            if words[at] == STEP:
                yield Entry(words[at + 1], words[at + 2])
                at += 3
                continue
            if words[at] != FRAME:
                raise RuntimeError(f"{RECORD}: no entry at word {at}")
            if at + 6 > len(words) or at + 6 + words[at + 5] > len(words):
                return
            _, turn, mark, width, height, count = words[at : at + 6]
            yield Entry(turn, mark, (width, height), at + 6, at + 6 + count)
            at += 6 + count

    def content(self, entry: Entry) -> tuple[object, ...]:
        """An entry without its place in the record."""
        return (*entry[:3], self.words[entry.start : entry.end])

    def screens(self) -> Generator[tuple[Entry, "Screen"]]:
        """The screen after each entry; it changes with the next one."""
        screen = Screen((0, 0), array.array("I"))
        for entry in self.entries:
            if entry.size is not None:
                if entry.size != screen.size:
                    width, height = entry.size
                    screen = Screen(
                        entry.size, array.array("I", bytes(4 * width * height))
                    )
                at = entry.start
                while at < entry.end:
                    first, length = self.words[at : at + 2]
                    at += 2
                    screen.pixels[first : first + length] = self.words[at : at + length]
                    at += length
            yield entry, screen

    def screen_after(self, turn: int) -> "Screen":
        """The screen at the end of a round."""
        shown = Screen((0, 0), array.array("I"))
        for entry, screen in self.screens():
            if entry.round > turn:
                break
            shown = Screen(screen.size, screen.pixels[:])
        return shown


@dataclass
class Screen:
    size: tuple[int, int]
    pixels: "array.array[int]"

    def rows(self) -> list[bytes]:
        """Each row's red, green and blue bytes."""
        raw = self.pixels.tobytes()
        colours = bytearray(3 * len(self.pixels))
        for place in range(3):
            colours[place::3] = raw[2 - place :: 4]
        width = 3 * self.size[0]
        return [bytes(colours[i : i + width]) for i in range(0, len(colours), width)]

    def write(self, path: Path) -> None:
        path.write_bytes(png_file(*self.size, 8, 2, self.rows()))


@dataclass(frozen=True)
class Changed:
    """The pixels in which two screens of one size differ."""

    places: list[int]
    width: int

    def __str__(self) -> str:
        columns = [place % self.width for place in self.places]
        rows = [place // self.width for place in self.places]
        return (
            f"{len(self.places):,} pixels differ in x {min(columns)}-{max(columns)}, "
            f"y {min(rows)}-{max(rows)}"
        )


def changed(a: Screen, b: Screen) -> Changed:
    pairs = zip(a.pixels, b.pixels, strict=True)
    return Changed([i for i, (x, y) in enumerate(pairs) if x != y], a.size[0])


def write_comparison(path: Path, a: Screen, b: Screen, difference: Changed) -> None:
    """The original, the candidate, and the differing pixels in red on a dimmed
    original, side by side."""
    marked = Screen(a.size, array.array("I", ((p >> 2) & 0x3F3F3F for p in a.pixels)))
    for place in difference.places:
        marked.pixels[place] = 0xFF0000
    gap = b"\xff" * 12
    rows = [
        gap.join(parts) for parts in zip(a.rows(), b.rows(), marked.rows(), strict=True)
    ]
    path.write_bytes(png_file(len(rows[0]) // 3, len(rows), 8, 2, rows))


def shown_path(path: Path) -> str:
    return str(path.relative_to(ROOT) if path.is_relative_to(ROOT) else path)


def frame_problem(name: str, reference: Path, candidate: Path) -> str | None:
    """Where the frames part, in words and in an image beside the two runs."""
    if filecmp.cmp(reference / RECORD, candidate / RECORD, shallow=False):
        return None
    records = [Record(reference), Record(candidate)]
    contents = [map(record.content, record.entries) for record in records]
    equal = 0
    for a, b in zip(*contents, strict=False):
        if a != b:
            break
        equal += 1
    here = [r.entries[equal] for r in records if equal < len(r.entries)]
    first = min(here, key=lambda entry: entry.round)
    # Marks begin in the same round of both games.
    began = max(
        (e.round for e in records[0].entries if e.mark == first.mark and not e.size),
        default=0,
    )
    a, b = (record.screen_after(first.round) for record in records)
    where = (
        f"{described(name, first.mark)}, {first.round - began} rounds after it began "
        f"(round {first.round})"
    )
    if a.size != b.size:
        return f"{where}: the window is {a.size} in the original, {b.size} here"
    difference = changed(a, b)
    if not difference.places:
        return f"{where}: the games drew the same pixels in different rounds"
    path = candidate.parent / f"step-{first.mark // 2}.png"
    write_comparison(path, a, b, difference)
    return f"{where}: {difference} -> {shown_path(path)}"


def first_change(reference: list[str], candidate: list[str]) -> str | None:
    if reference == candidate:
        return None
    index, a, b = core.first_difference(reference, candidate)
    return f"line {index + 1}: {a!r} -> {b!r}"


def configuration_lines(run_dir: Path) -> list[str]:
    """Every line of the configuration files the game wrote, byte for byte, but for the two
    that name the build."""
    return [
        f"{path.name}: {line}"
        for path in sorted(run_dir.glob("*.cfg"))
        for line in path.read_bytes().decode("latin-1").split("\n")
        if not line.startswith(("version_string = ", "version_number = "))
    ]


def complaints(run_dir: Path) -> list[str]:
    """What a game said about faults of a NewGRF, without the time."""
    log = (run_dir / "stderr.log").read_text(errors="replace").splitlines()
    return [line.partition("dbg: ")[2] for line in log if "dbg: [grf:0]" in line]


def calls(run_dir: Path) -> list[str]:
    """The SDL calls the library recorded (`exports.rs`), with the revision in a window's title
    masked."""
    return [
        re.sub(r'(SDL_CreateWindow "OpenTTD )[^"]*(")', r"\1<REVISION>\2", line)
        for line in (run_dir / CALLS).read_text().splitlines()
    ]


def blitters_taken(run_dir: Path) -> tuple[str, ...]:
    """The blitters a game took one after the other, by itself (`probed`) or by a name."""
    log = (run_dir / "stderr.log").read_text(errors="replace")
    return tuple(re.findall(r"Successfully (?:probed|loaded) blitter '(.*?)'", log))


def favourite_groups(run_dir: Path) -> tuple[str, ...]:
    """The groups of the pickers in `favs.cfg`, in the order of the file."""
    path = run_dir / "favs.cfg"
    written = path.read_text().splitlines() if path.is_file() else []
    return tuple(
        line.strip("[]").removeprefix("fav_")
        for line in written
        if line.startswith("[fav_")
    )


def screenshots(run_dir: Path) -> list[Path]:
    return sorted((run_dir / "screenshot").glob("*"))


def screenshot_problem(reference: Path, candidate: Path) -> str | None:
    """The first file that one game did not write, or not with the same bytes."""
    folders = (reference, candidate)
    names = [[path.name for path in screenshots(folder)] for folder in folders]
    if names[0] != names[1]:
        return f"{names[0]} -> {names[1]}"
    for a, b in zip(*map(screenshots, folders), strict=True):
        if not filecmp.cmp(a, b, shallow=False):
            return f"{a.name}: {a.stat().st_size} -> {b.stat().st_size} bytes differ"
    return None


def window_revision(run_dir: Path) -> bytes:
    """The build revision recorded in `SDL_CreateWindow "OpenTTD <REVISION>"`."""
    for line in (run_dir / CALLS).read_text().splitlines():
        if match := re.search(r'SDL_CreateWindow "OpenTTD ([^"]+)"', line):
            return match.group(1).encode()
    raise RuntimeError(f"{run_dir / CALLS}: no OpenTTD revision in SDL_CreateWindow")


def _normalized_export(run_dir: Path, rel: str) -> bytes:
    """Read an exported file, validating and stripping a PNG's `Software` revision."""
    data = (run_dir / rel).read_bytes()
    if rel.lower().endswith(".png"):
        return screenshot_tools.without_revision(data, window_revision(run_dir))
    return data


def _exported_file_problems(script: Script, run_dir: Path) -> list[str]:
    """Files named in `exported_files` that the original did not write validly."""
    found: list[str] = []
    for rel in script.exported_files:
        path = run_dir / rel
        if not path.is_file() or path.stat().st_size == 0:
            found.append(f"the original did not write {rel}")
            continue
        try:
            _normalized_export(run_dir, rel)
        except RuntimeError as error:
            found.append(f"{rel}: {error}")
    return found


def exported_file_problem(
    exported: tuple[str, ...], reference: Path, candidate: Path
) -> str | None:
    """The first exported file missing from either game or differing in normalized bytes."""
    for rel in exported:
        a, b = reference / rel, candidate / rel
        if not a.is_file() or not b.is_file():
            return f"{rel}: {a.is_file()} -> {b.is_file()}"
        try:
            ref_bytes = _normalized_export(reference, rel)
            cand_bytes = _normalized_export(candidate, rel)
        except RuntimeError as error:
            return f"{rel}: {error}"
        if ref_bytes != cand_bytes:
            return f"{rel}: {len(ref_bytes)} -> {len(cand_bytes)} bytes differ"
    return None


def _config_problems(script: Script, run_dir: Path) -> list[str]:
    """Configuration lines that the original must persist."""
    expected = list(script.expected_config)
    if script.refresh_rate is not None:
        expected.append(f"openttd.cfg: refresh_rate = {script.refresh_rate}")
    if not expected:
        return []
    config = configuration_lines(run_dir)
    return [
        f"the original did not persist {line}"
        for line in expected
        if line not in config
    ]


def _check_rail_joining_waypoints(save: Path) -> list[str]:
    """Verify the paired custom-layout bridgeable waypoint outcomes in `gui-rail-joining`:
    tiles `(79, 41)` and `(79, 42)` hold the 2-platform Signpost pieces `0` and `6`, while
    `(79, 43)` stayed plain rail after the 3-platform default-layout build failed."""
    chunks = savegame.read_save(save)
    mapt, m5, m6 = (chunks[name]["raw"] for name in ("MAPT", "MAP5", "MAPE"))
    problems: list[str] = []
    for (x, y), expected_m5 in (((79, 41), 0), ((79, 42), 6)):
        tile = y * 128 + x
        tile_type = mapt[tile] >> 4
        station_type = (m6[tile] >> 3) & 0xF
        if tile_type != 5 or station_type != 7 or m5[tile] != expected_m5:
            problems.append(
                f"waypoint tile ({x}, {y}) expected MP_STATION/RailWaypoint/m5={expected_m5}, "
                f"got type={tile_type} station_type={station_type} m5={m5[tile]}"
            )
    third = 43 * 128 + 79
    if mapt[third] >> 4 != 1:
        problems.append(
            f"third parallel track (79, 43) should stay MP_RAILWAY (1), got {mapt[third] >> 4}"
        )
    return problems


def _check_airport_toolbar_animation(save: Path) -> list[str]:
    """Verify both `CBID_AIRPTILE_ANIMATION_TRIGGER` (0x152, Built -> frame 5 while paused)
    and `CBID_AIRPTILE_ANIMATION_NEXT_FRAME` (0x153, tick -> frame 3) on ATID 74 tiles."""
    chunks = savegame.read_save(save)
    mapt, m5, m7 = chunks["MAPT"]["raw"], chunks["MAP5"]["raw"], chunks["MAP7"]["raw"]
    frames = {
        m7[tile]
        for tile in range(len(mapt))
        if (mapt[tile] >> 4) == 5 and m5[tile] == 74
    }
    problems: list[str] = []
    if 5 not in frames:
        problems.append(
            f"expected paused Picker field custom tile at Built frame 5 (0x152), got {sorted(frames)}"
        )
    if 3 not in frames:
        problems.append(
            f"expected ticked Picker field custom tile at NextFrame 3 (0x153), got {sorted(frames)}"
        )
    return problems


def _check_station_definitions_reload(save: Path) -> list[str]:
    """Verify reordered GRF rebinding, missing-slot preservation (slot 2), next-slot
    allocation (slot 3), and cleared cargo/animation triggers after live GRF removal."""
    chunks = savegame.read_save(save)
    st29 = savegame.rows(chunks, "STNN")[newgrf_pickers.REORDERED_STATION]
    grfid = int.from_bytes(newgrf_pickers.GRFID, "little")
    missing = int.from_bytes(newgrf_pickers.MISSING_GRFID, "little")
    problems: list[str] = []
    for slot, expected in (
        (1, (grfid, 0)),
        (2, (missing, 0)),
        (3, (grfid, 1)),
    ):
        actual = (
            st29.get(f"speclist[{slot}]/grfid"),
            st29.get(f"speclist[{slot}]/localidx"),
        )
        if actual != expected:
            problems.append(
                f"STNN[29] speclist[{slot}] expected {expected}, got {actual}"
            )
    m4 = chunks["M3HI"]["raw"]
    for label, tile, expected in (
        ("rebound (65, 20)", newgrf_pickers.REORDERED_TILE, 1),
        ("missing (65, 21)", newgrf_pickers.REORDERED_MISSING_TILE, 2),
        ("joined (66, 20)", newgrf_pickers.REORDERED_JOIN_TILE, 3),
    ):
        if m4[tile] != expected:
            problems.append(f"{label} expected M3HI={expected}, got {m4[tile]}")
    waiting = st29.get("normal[0]/base[0]/waiting_triggers", 0)
    if waiting:
        problems.append(
            f"STNN[29] waiting_triggers expected 0 after live GRF removal, got {waiting}"
        )
    animated = set(savegame.rows(chunks, "ANIT")[0]["tiles"])
    if newgrf_pickers.REORDERED_JOIN_TILE not in animated:
        problems.append("joined local-1 tile (66, 20) not animated in ANIT")
    for label, tile in (
        ("rebound local-0 tile (65, 20)", newgrf_pickers.REORDERED_TILE),
        ("missing-GRF tile (65, 21)", newgrf_pickers.REORDERED_MISSING_TILE),
    ):
        if tile in animated:
            problems.append(f"{label} unexpectedly animated in ANIT")
    return problems


def _check_editor_waterways(save: Path) -> list[str]:
    """Verify river-lock removal restores WaterClass::River on all three tiles and Ctrl+Click
    Canal on a lowered height-0 inland tile places WaterClass::Sea owned by OWNER_WATER (17)."""
    chunks = savegame.read_save(save)
    mapt, mapo, map5, maph = (
        chunks[name]["raw"] for name in ("MAPT", "MAPO", "MAP5", "MAPH")
    )
    problems: list[str] = []
    for x in (52, 53, 54):
        tile = 105 * 128 + x
        tt, wtt, wc = mapt[tile] >> 4, map5[tile], (mapo[tile] >> 5) & 3
        if (tt, wtt, wc) != (6, 0, 2):
            problems.append(
                f"river lock tile ({x}, 105) expected MP_WATER/Clear/River (6, 0, 2), "
                f"got ({tt}, {wtt}, {wc})"
            )
    sea = 113 * 128 + 54
    tt, wtt, wc, owner, height = (
        mapt[sea] >> 4,
        map5[sea],
        (mapo[sea] >> 5) & 3,
        mapo[sea] & 0x1F,
        maph[sea],
    )
    if (tt, wtt, wc, owner, height) != (6, 0, 0, 17, 0):
        problems.append(
            f"editor height-0 sea (54, 113) expected (6, 0, 0, 17, 0), "
            f"got ({tt}, {wtt}, {wc}, {owner}, {height})"
        )
    return problems


def _owned_tile_count(chunks: Mapping[str, Any], owners: set[int]) -> int:
    """Count tiles whose MAPO low-5-bit owner is in `owners`, excluding ownerless tile types
    (MP_HOUSE=3, MP_VOID=7, MP_INDUSTRY=8) per `src/tile_map.h:126-143`."""
    return sum(
        1
        for t, o in zip(chunks["MAPT"]["raw"], chunks["MAPO"]["raw"], strict=True)
        if (t >> 4) not in (3, 7, 8) and (o & 0x1F) in owners
    )


def _check_takeover_water(save: Path) -> list[str]:
    """Verify Company 1 takeover into Company 0 transfers OBJECT_OWNED_LAND, lock, aqueduct,
    ship depots, canals, rail, airport, docks, road stops, objects and industry roles."""
    chunks = savegame.read_save(save)
    plyr = savegame.rows(chunks, "PLYR")
    mapt, mapo, map5 = (chunks[name]["raw"] for name in ("MAPT", "MAPO", "MAP5"))
    problems: list[str] = []
    if 1 in plyr:
        problems.append("company 1 still present in PLYR after takeover")
    if leftover := _owned_tile_count(chunks, {1}):
        problems.append(f"company 1 retained {leftover} owned tiles after takeover")
    bought = 112 * 256 + 138
    objs = savegame.rows(chunks, "OBJS")
    bought_types = [r["type"] for r in objs.values() if r["location.tile"] == bought]
    if mapt[bought] >> 4 != 10 or (mapo[bought] & 0x1F) != 0 or bought_types != [3]:
        problems.append(
            f"OBJECT_OWNED_LAND (138, 112) expected MP_OBJECT/owner 0/type [3], "
            f"got tt={mapt[bought] >> 4} owner={mapo[bought] & 0x1F} objs={bought_types}"
        )
    for label, x, y, expected_tt in (
        ("lock", 160, 190, 6),
        ("aqueduct", 169, 190, 9),
        ("canal ship depot", 154, 190, 6),
        ("sea ship depot", 63, 111, 6),
        ("canal", 72, 111, 6),
        ("plain rail", 21, 39, 1),
        ("airport", 116, 125, 5),
        ("dock", 68, 114, 5),
        ("road stop", 132, 130, 5),
        ("statue", 227, 126, 10),
    ):
        tile = y * 256 + x
        if mapt[tile] >> 4 != expected_tt or (mapo[tile] & 0x1F) != 0:
            problems.append(
                f"transferred {label} ({x}, {y}) expected tt={expected_tt} owner=0, "
                f"got tt={mapt[tile] >> 4} owner={mapo[tile] & 0x1F}"
            )
    hq = 129 * 256 + 129
    if mapt[hq] >> 4 != 0:
        problems.append(
            f"company 1 HQ (129, 129) expected cleared (0), got {mapt[hq] >> 4}"
        )
    if (map5[190 * 256 + 160] >> 4) != 2:
        problems.append("lock middle tile (160, 190) lost WaterTileType::Lock")
    indy = savegame.rows(chunks, "INDY")
    got0 = (
        indy[0]["founder"],
        indy[0]["exclusive_supplier"],
        indy[0]["exclusive_consumer"],
    )
    got1 = (
        indy[1]["founder"],
        indy[1]["exclusive_supplier"],
        indy[1]["exclusive_consumer"],
    )
    if got0 != (0, 0, 0) or got1 != (16, 0, 255):
        problems.append(f"INDY roles expected (0,0,0)/(16,0,255), got {got0}/{got1}")
    problems.extend(_check_takeover_water_guards(chunks))
    return problems


def _check_takeover_water_guards(chunks: dict[str, Any]) -> list[str]:
    """Verify town road bridge downgrade refusal and freeform_edges=0 lock edge refusal."""
    mapt, mapo, mape, maph = (
        chunks[name]["raw"] for name in ("MAPT", "MAPO", "MAPE", "MAPH")
    )
    problems: list[str] = []
    for x in (194, 196):
        tile = 16 * 256 + x
        got = (mapt[tile] >> 4, mapo[tile] & 0x1F, (mape[tile] >> 2) & 0x0F)
        if got != (9, 15, 9):
            problems.append(
                f"town road bridge ({x}, 16) expected (9, 15, 9), got {got}"
            )
    edge_slope = 120 * 256 + 1
    if any(maph[y * 256 + x] != 1 for x in (2, 3) for y in (120, 121)):
        problems.append("west edge plateau corners (2..3, 120..121) expected height 1")
    if mapt[edge_slope] >> 4 == 6:
        problems.append(
            "map-edge shore (1, 120) became MP_WATER instead of refusing lock"
        )
    return problems


def _check_rail_signals(save: Path) -> list[str]:
    """Verify Ctrl-convert toggles variant while preserving PBS type and red state, and
    minimise_gaps places the fallback signal right before the rail bridge."""
    chunks = savegame.read_save(save)
    mx = savegame.rows(chunks, "MAPS")[0]["dim_x"]
    mapt, map2, m3lo, m3hi, map5 = (
        chunks[name]["raw"] for name in ("MAPT", "MAP2", "M3LO", "M3HI", "MAP5")
    )
    problems: list[str] = []
    ctrl_tile = 36 * mx + 81
    m2 = int.from_bytes(map2[2 * ctrl_tile : 2 * ctrl_tile + 2], "big")
    sig_type, sig_var = m2 & 0x7, (m2 >> 3) & 1
    present, states = m3lo[ctrl_tile] >> 4, m3hi[ctrl_tile] >> 4
    if (
        (mapt[ctrl_tile] >> 4, map5[ctrl_tile] >> 6, sig_type, sig_var)
        != (
            1,
            1,
            4,
            0,
        )
        or present == 0
        or (states & present) != 0
    ):
        problems.append(
            f"Ctrl-converted signal (81, 36) expected MP_RAILWAY/Signals/PBS/electric/red, "
            f"got tt={mapt[ctrl_tile] >> 4} rtt={map5[ctrl_tile] >> 6} type={sig_type} "
            f"var={sig_var} present={present:#x} states={states:#x}"
        )
    combo_a = 40 * mx + 82
    combo_b = 41 * mx + 83
    for label, tile, pos_shift, expected_pres, expected_var in (
        ("combo A (82, 40)", combo_a, 4, 0x3, 0),
        ("combo B (83, 41)", combo_b, 0, 0xC, 1),
    ):
        cm2 = int.from_bytes(map2[2 * tile : 2 * tile + 2], "big")
        ctype, cvar = (cm2 >> pos_shift) & 0x7, (cm2 >> (pos_shift + 3)) & 1
        cpresent, cstates = m3lo[tile] >> 4, m3hi[tile] >> 4
        if (
            (mapt[tile] >> 4, map5[tile] >> 6, ctype, cvar) != (1, 1, 3, expected_var)
            or cpresent != expected_pres
            or (cstates & cpresent) != cpresent
        ):
            problems.append(
                f"Ctrl-converted {label} expected MP_RAILWAY/Signals/combo/var={expected_var}/green, "
                f"got tt={mapt[tile] >> 4} rtt={map5[tile] >> 6} type={ctype} "
                f"var={cvar} present={cpresent:#x} states={cstates:#x}"
            )
    fallback = 34 * mx + 78
    bridge = 34 * mx + 79
    if (mapt[bridge] >> 4) != 9:
        problems.append(
            f"rail bridge (79, 34) expected MP_TUNNELBRIDGE (9), got {mapt[bridge] >> 4}"
        )
    if (mapt[fallback] >> 4, map5[fallback] >> 6) != (1, 1):
        problems.append(
            f"minimise-gaps fallback signal (78, 34) expected MP_RAILWAY/Signals (1, 1), "
            f"got ({mapt[fallback] >> 4}, {map5[fallback] >> 6})"
        )
    return problems


def _check_road_toolbar(save: Path) -> list[str]:
    """Verify low-cash CmdRemoveLongRoad clears the affordable prefix and leaves the suffix."""
    chunks = savegame.read_save(save)
    mx = savegame.rows(chunks, "MAPS")[0]["dim_x"]
    mapt = chunks["MAPT"]["raw"]
    money = savegame.rows(chunks, "PLYR")[0]["money"]
    problems: list[str] = []
    cleared = 36 * mx + 78
    last = 36 * mx + 82
    if (mapt[cleared] >> 4) != 0:
        problems.append(
            f"affordable road prefix (78, 36) expected MP_CLEAR (0), got {mapt[cleared] >> 4}"
        )
    if (mapt[last] >> 4) != 2:
        problems.append(
            f"unaffordable road suffix (82, 36) expected MP_ROAD (2), got {mapt[last] >> 4}"
        )
    if not (0 <= money < 147):
        problems.append(
            f"company 0 low-cash remainder expected in [0, 147), got {money}"
        )
    return problems


def _check_takeover_rail(save: Path) -> list[str]:
    """Verify Companies 1 & 2 takeover into Company 0 transfers plain rail, signals,
    rail bridges, rail tunnels and road bridges."""
    chunks = savegame.read_save(save)
    plyr = savegame.rows(chunks, "PLYR")
    mapt, mapo, map5 = (chunks[name]["raw"] for name in ("MAPT", "MAPO", "MAP5"))
    problems: list[str] = []
    for company in (1, 2):
        if company in plyr:
            problems.append(f"company {company} still present in PLYR after takeover")
    if leftover := _owned_tile_count(chunks, {1, 2}):
        problems.append(f"companies 1/2 retained {leftover} owned tiles after takeover")
    for label, x, y, expected_tt in (
        ("plain rail", 209, 4, 1),
        ("signal", 18, 10, 1),
        ("rail bridge", 211, 5, 9),
        ("rail tunnel", 170, 205, 9),
        ("road bridge", 25, 10, 9),
    ):
        tile = y * 256 + x
        if mapt[tile] >> 4 != expected_tt or (mapo[tile] & 0x1F) != 0:
            problems.append(
                f"transferred {label} ({x}, {y}) expected tt={expected_tt} owner=0, "
                f"got tt={mapt[tile] >> 4} owner={mapo[tile] & 0x1F}"
            )
    if (map5[10 * 256 + 18] >> 6) != 1:
        problems.append("signal tile (18, 10) lost RailTileType::Signals")
    return problems


def _check_bankrupt_water(save: Path) -> list[str]:
    """Verify Company 1 bankruptcy converts owned road waypoint to unowned normal road, clears
    OBJECT_OWNED_LAND and private structures, releases canals/locks/aqueduct to OWNER_NONE,
    and resets industry roles."""
    chunks = savegame.read_save(save)
    plyr = savegame.rows(chunks, "PLYR")
    mapt, mapo, map5 = (chunks[name]["raw"] for name in ("MAPT", "MAPO", "MAP5"))
    problems: list[str] = []
    if 1 in plyr:
        problems.append("company 1 still present in PLYR after bankruptcy")
    if leftover := _owned_tile_count(chunks, {1}):
        problems.append(f"company 1 retained {leftover} owned tiles after bankruptcy")
    wp = 111 * 256 + 139
    if (mapt[wp] >> 4, map5[wp] >> 6, mapo[wp] & 0x1F) != (2, 0, 16):
        problems.append(
            f"road waypoint (139, 111) expected unowned normal road (2, 0, 16), "
            f"got ({mapt[wp] >> 4}, {map5[wp] >> 6}, {mapo[wp] & 0x1F})"
        )
    bought = 112 * 256 + 138
    if (mapt[bought] >> 4) != 0:
        problems.append(
            f"OBJECT_OWNED_LAND (138, 112) expected MP_CLEAR (0), got {mapt[bought] >> 4}"
        )
    for label, x, y, expected_tt, expected_owner in (
        ("lock", 160, 190, 6, 16),
        ("aqueduct", 169, 190, 9, 16),
        ("canal", 72, 111, 6, 16),
        ("canal ship depot", 154, 190, 6, 16),
        ("sea ship depot", 63, 111, 6, 17),
        ("plain rail", 21, 39, 0, 16),
        ("airport", 116, 125, 0, 16),
        ("dock water", 68, 114, 6, 17),
        ("dock shore", 69, 114, 0, 16),
        ("HQ", 129, 129, 0, 16),
        ("statue", 227, 126, 0, 16),
    ):
        tile = y * 256 + x
        if (mapt[tile] >> 4, mapo[tile] & 0x1F) != (expected_tt, expected_owner):
            problems.append(
                f"bankrupt {label} ({x}, {y}) expected ({expected_tt}, {expected_owner}), "
                f"got ({mapt[tile] >> 4}, {mapo[tile] & 0x1F})"
            )
    indy = savegame.rows(chunks, "INDY")
    for idx in (0, 1):
        got = (
            indy[idx]["founder"],
            indy[idx]["exclusive_supplier"],
            indy[idx]["exclusive_consumer"],
        )
        if got != (16, 255, 255):
            problems.append(f"INDY[{idx}] expected (16, 255, 255), got {got}")
    return problems


def _check_landscape_terrain(post_chunks: savegame.Chunks) -> list[str]:
    problems: list[str] = []
    mapt, maph = post_chunks["MAPT"]["raw"], post_chunks["MAPH"]["raw"]
    if (mapt[96 * 128 + 100] >> 4) != 0 or maph[97 * 128 + 101] != 2:
        problems.append(
            f"Autoremove2x2 (100,96) not auto-cleared/raised: tt={mapt[96 * 128 + 100] >> 4}, h(101,97)={maph[97 * 128 + 101]}"
        )
    if maph[56 * 128 + 66] != 15:
        problems.append(
            f"map_height_limit peak (66,56) expected height 15, got {maph[56 * 128 + 66]}"
        )
    for label, x, y in (
        ("bridge north", 94, 95),
        ("bridge south", 96, 95),
        ("tunnel west", 97, 92),
        ("tunnel east", 99, 92),
    ):
        if (mapt[y * 128 + x] >> 4) != 9:
            problems.append(
                f"{label} ({x},{y}) expected MP_TUNNELBRIDGE (9), got {mapt[y * 128 + x] >> 4}"
            )
    if maph[92 * 128 + 98] != 2:
        problems.append(
            f"tunnel middle (98,92) expected height 2 after refused lower, got {maph[92 * 128 + 98]}"
        )
    return problems


def _check_landscape_limits(save: Path) -> list[str]:
    problems: list[str] = []
    save_dir = save.parents[1]
    pre_path = save_dir / "limits_reload.sav"
    built_path = save_dir / "autoremove_built.sav"
    for req in (pre_path, built_path):
        if not req.is_file():
            return [f"missing checkpoint save {req.name}"]

    built_chunks = savegame.read_save(built_path)
    built_mapt = built_chunks["MAPT"]["raw"]
    built_maph = built_chunks["MAPH"]["raw"]
    if (built_mapt[96 * 128 + 100] >> 4) != 10:
        problems.append(
            f"autoremove_built.sav: Autoremove2x2 (100,96) expected MP_OBJECT (10), got {built_mapt[96 * 128 + 100] >> 4}"
        )
    if built_maph[97 * 128 + 93] != 2 or built_maph[97 * 128 + 94] != 1:
        problems.append(
            f"autoremove_built.sav: low-cash CmdLevelLand expected partial raise h(93,97)=2 h(94,97)=1, "
            f"got ({built_maph[97 * 128 + 93]}, {built_maph[97 * 128 + 94]})"
        )

    pre = savegame.rows(savegame.read_save(pre_path), "PLYR")[0]
    post_chunks = savegame.read_save(save)
    post = savegame.rows(post_chunks, "PLYR")[0]
    for field_name in ("money", "terraform_limit", "clear_limit"):
        before, after = pre[field_name], post[field_name]
        if not (0 < after < before):
            problems.append(
                f"PLYR[0].{field_name} did not survive reload and decrement: before={before}, after={after}"
            )
    return problems + _check_landscape_terrain(post_chunks)


def _check_object_psa(chunks: savegame.Chunks) -> list[str]:
    problems: list[str] = []
    found_storage = next(
        (
            storage
            for row in savegame.rows(chunks, "PSAC").values()
            if (storage := row.get("storage"))
            and len(storage) >= 18
            and storage[newgrf_objects.PSA_WRITABLE_SLOT]
            == newgrf_objects.PSA_WRITABLE_VALUE
        ),
        None,
    )
    if found_storage is None:
        return ["PSAC missing OBV8 parent-town storage with slot 2 == 0x430"]
    if found_storage[newgrf_objects.PSA_LIVE_HASH_SLOT] == 0:
        problems.append("PSAC slot 3 (live-variable checksum) is 0")
    for label, slots in (
        ("Built", newgrf_objects.PSA_BUILT_SLOTS),
        ("TileLoopNorth", newgrf_objects.PSA_NORTH_SLOTS),
    ):
        vals = [found_storage[s] & 0xFFFFFFFF for s in slots]
        if any(v == 0 for v in vals):
            problems.append(f"PSAC {label} slots {slots} contain zero: {vals}")
            continue
        highs = [v >> 16 for v in vals]
        if any((a & b) != a for a, b in zip(highs, highs[1:], strict=False)):
            problems.append(
                f"PSAC {label} high 16 bits did not follow SB(random, 0, 16, Random()) monotonic OR: {[hex(v) for v in vals]}"
            )
        if len({v & 0xFFFF for v in vals}) < 2:
            problems.append(
                f"PSAC {label} low 16 bits should refresh per tile: {[hex(v) for v in vals]}"
            )
    return problems


def _check_object_callbacks(save: Path) -> list[str]:
    problems: list[str] = []
    hq_save = save.parents[1] / "hq_level5.sav"
    if not hq_save.is_file():
        problems.append(f"missing {hq_save.name}")
    else:
        hq_chunks = savegame.read_save(hq_save)
        hq_tile = 230 * 256 + 146
        hq_type = hq_chunks["MAPT"]["raw"][hq_tile] >> 4
        hq_size = hq_chunks["MAP7"]["raw"][hq_tile]
        if hq_type != 10 or hq_size != 4:
            problems.append(
                f"Company 1 relocated HQ (146,230) expected MP_OBJECT (10) level-5 MAP7==4, got ({hq_type}, {hq_size})"
            )

    chunks = savegame.read_save(save)
    mapt, mapo = chunks["MAPT"]["raw"], chunks["MAPO"]["raw"]
    under_bridge = 75 * 256 + 195
    if (mapt[under_bridge] >> 4) != 10 or (mapt[under_bridge] & 0x0C) == 0:
        problems.append(
            f"(195,75) expected intact MP_OBJECT (10) with bridge above, got type={mapt[under_bridge] >> 4} bridge={mapt[under_bridge] & 0x0C:#x}"
        )
    v7_built = 81 * 256 + 198
    if (mapt[v7_built] >> 4) != 10:
        problems.append(
            f"CallbackV7 (198,81) expected built MP_OBJECT (10), got {mapt[v7_built] >> 4}"
        )
    for label, x, y, expected_wc in (
        ("canal", 72, 111, 1),
        ("river", 73, 111, 2),
        ("sea", 4, 4, 0),
    ):
        t = y * 256 + x
        got = (mapt[t] >> 4, (mapo[t] >> 5) & 3)
        if got != (6, expected_wc):
            problems.append(
                f"restored {label} ({x},{y}) expected (MP_WATER=6, wc={expected_wc}), got {got}"
            )
    statue = 126 * 256 + 227
    if (mapt[statue] >> 4) != 0:
        problems.append(
            f"Company 1 statue (227,126) expected cleared MP_CLEAR (0), got {mapt[statue] >> 4}"
        )
    return problems + _check_object_psa(chunks)


def _swap_remove_tile(queue: tuple[int, ...], tile: int) -> tuple[int, ...]:
    if tile not in queue:
        return ()
    items = list(queue)
    items[items.index(tile)] = items[-1]
    items.pop()
    return tuple(items)


def _check_animation_checkpoint(
    label: str,
    path: Path,
    expected_anit: tuple[int, ...],
    expected_states: tuple[int, int, int | None],
) -> list[str]:
    rail_state, obj_state, rail_owner = expected_states
    problems: list[str] = []
    indy_kept, rail_tile = ANIM_SEED_TILES[2], ANIM_SEED_TILES[5]
    removed_before = (
        *ANIM_SEED_TILES[:2],
        ANIM_SEED_TILES[3],
        ANIM_SEED_TILES[4],
        ANIM_OBJ_CLEAR,
    )
    chunks = savegame.read_save(path)
    anit = tuple(savegame.rows(chunks, "ANIT")[0]["tiles"])
    mape = chunks["MAPE"]["raw"]
    if anit != expected_anit:
        problems.append(f"{label}: ordered ANIT {anit} != expected {expected_anit}")
    for survivor in (indy_kept, *ANIM_SURVIVORS):
        if (mape[survivor] & 3) != ANIM_ANIMATED or anit.count(survivor) != 1:
            problems.append(
                f"{label}: survivor {survivor} state={mape[survivor] & 3} count={anit.count(survivor)}"
            )
    for tile in removed_before:
        if (mape[tile] & 3) != ANIM_NONE:
            problems.append(
                f"{label}: removed tile {tile} expected None(0), got {mape[tile] & 3}"
            )
    if (mape[rail_tile] & 3) != rail_state:
        problems.append(
            f"{label}: rail {rail_tile} state={mape[rail_tile] & 3} != {rail_state}"
        )
    if (
        rail_owner is not None
        and (chunks["MAPO"]["raw"][rail_tile] & 0x1F) != rail_owner
    ):
        problems.append(
            f"{label}: rail {rail_tile} owner={chunks['MAPO']['raw'][rail_tile] & 0x1F} != {rail_owner}"
        )
    if (mape[ANIM_OBJ_C1] & 3) != obj_state:
        problems.append(
            f"{label}: company-1 object {ANIM_OBJ_C1} state={mape[ANIM_OBJ_C1] & 3} != {obj_state}"
        )
    return problems


def _check_animation_lifecycle(save: Path) -> list[str]:
    save_dir = save.parents[1]
    pre_path = save_dir / "anim_pre_takeover.sav"
    preserved_path = save_dir / "preserved.sav"
    rail_removed_path = save_dir / "rail_removed.sav"
    for req in (pre_path, preserved_path, rail_removed_path):
        if not req.is_file():
            return [f"missing {req.name}"]

    indy_kept, rail_tile = ANIM_SEED_TILES[2], ANIM_SEED_TILES[5]
    pre_anit = tuple(savegame.rows(savegame.read_save(pre_path), "ANIT")[0]["tiles"])
    expected_alive = {indy_kept, *ANIM_SURVIVORS, rail_tile, ANIM_OBJ_C1}
    problems: list[str] = []
    if set(pre_anit) != expected_alive or len(pre_anit) != len(expected_alive):
        problems.append(
            f"pre_takeover: ANIT {pre_anit} expected set {sorted(expected_alive)}"
        )

    expected_rail_removed = _swap_remove_tile(pre_anit, rail_tile)
    expected_after_stop = _swap_remove_tile(expected_rail_removed, ANIM_OBJ_C1)
    for label, path, expected_anit, expected_states in (
        ("preserved", preserved_path, pre_anit, (ANIM_ANIMATED, ANIM_ANIMATED, 0)),
        (
            "rail_removed",
            rail_removed_path,
            expected_rail_removed,
            (ANIM_NONE, ANIM_ANIMATED, None),
        ),
        ("deleted", save, expected_after_stop, (ANIM_NONE, ANIM_NONE, None)),
    ):
        problems += _check_animation_checkpoint(
            label, path, expected_anit, expected_states
        )
    return problems


def original_problems(name: str, run_dir: Path, mode: Mode) -> list[str]:
    """Inputs that reached nothing, which equal games would not show."""
    record = Record(run_dir)
    shown = {entry.mark for entry in record.entries if entry.size}
    problems = [
        f"{described(name, 2 * index + 1)} changed nothing on the original's screen"
        for index, step in enumerate(steps(name))
        if step.visible and 2 * index + 1 not in shown
    ]
    last = record.entries[-1].mark if record.entries else 0
    if last != 2 * len(steps(name)) - 1:
        problems.append(f"it ended in {described(name, last)}")
    written = tuple(path.name for path in screenshots(run_dir))
    if set(written) != set(SCRIPTS[name].screenshots):
        problems.append(f"the original wrote the screenshots {written}")
    favourites = favourite_groups(run_dir)
    if (expected := SCRIPTS[name].favourites) and favourites != expected:
        problems.append(f"the original wrote the groups {favourites} to favs.cfg")
    said = complaints(run_dir)
    problems += [
        f"the original did not say {complaint!r}"
        for complaint in SCRIPTS[name].complaints
        if not any(complaint in line for line in said)
    ]
    script = SCRIPTS[name]
    if "no_mouse_capture" in script.video_params:
        recorded = calls(run_dir)
        hint = 'SDL_SetHint "SDL_MOUSE_AUTO_CAPTURE" "0"'
        if not any(hint in line for line in recorded):
            problems.append(f"the original did not call {hint}")
    if script.networked:
        peers = list(
            dict.fromkeys(
                line.split(" ")[1]
                for step in script.steps
                for line in step.act
                if line.startswith(("listen ", "join "))
            )
        )
        problems += gui_network.unasked(
            gui_network.traffic(run_dir), peers, script.sends
        )
    problems += _config_problems(script, run_dir)
    problems += _exported_file_problems(script, run_dir)
    if mode == "snapshots":
        sent = command_lines(run_dir)
        problems += [
            f"the original sent no {command}"
            for command in SCRIPTS[name].commands
            if not any(line.endswith(f"({command})") for line in sent)
        ]
    return problems


def original_differs(first: Path, second: Path) -> list[str]:
    """What differs between two runs of the pinned original on identical input (#1440)."""
    for folder in (first, second):
        status = folder / EXIT_STATUS
        if not status.is_file() or json.loads(status.read_text())["exit"] != 0:
            return []
    parts = {
        "frames": filecmp.cmp(first / RECORD, second / RECORD, shallow=False),
        "configuration": configuration_lines(first) == configuration_lines(second),
        "calls": calls(first) == calls(second),
        "screenshots": screenshot_problem(first, second) is None,
        "packets": gui_network.traffic(first) == gui_network.traffic(second),
    }
    return [part for part, equal in parts.items() if not equal]


def compare_roles(
    name: str, reference: Path, candidate: Path, mode: Mode
) -> dict[str, str | None]:
    """Compare one mode's GUI outputs between `reference` and `candidate`."""
    parts: dict[str, str | None] = {"frames": frame_problem(name, reference, candidate)}
    if mode == "snapshots":  # The other mode writes no command log.
        parts["commands"] = first_change(
            command_lines(reference), command_lines(candidate)
        )
    parts["configuration"] = first_change(
        configuration_lines(reference), configuration_lines(candidate)
    )
    parts["complaints"] = first_change(complaints(reference), complaints(candidate))
    parts["calls"] = first_change(calls(reference), calls(candidate))
    if SCRIPTS[name].networked:
        parts["packets"] = first_change(
            gui_network.traffic(reference), gui_network.traffic(candidate)
        )
    if SCRIPTS[name].screenshots:
        parts["screenshots"] = screenshot_problem(reference, candidate)
    if SCRIPTS[name].exported_files:
        parts["exported_files"] = exported_file_problem(
            SCRIPTS[name].exported_files, reference, candidate
        )
    for save_name in SCRIPTS[name].compared_saves:
        diff = core.compare_pair(
            {
                "reference": reference / "save" / save_name,
                "candidate": candidate / "save" / save_name,
            }
        )
        parts[f"save/{save_name}"] = str(diff) if diff else None
    return parts


def _reference_passes(scenario: Scenario, run: Run, mode: Mode) -> bool:
    if run["exit"] != 0:
        return False
    probe: Result = {
        "scenario": scenario["name"],
        "plain_speed": {"samples": [], "median_candidate_reference_ratio": None},
        "differences": [],
        "problems": [],
        "notes": [],
        "snapshots": 0,
        "stats": empty_stats(),
    }
    check(scenario, run, mode, "reference", probe)
    return not probe["problems"]


def recheck_reference(
    scenario: Scenario,
    runs: Mapping[Role, Run],
    mode: Mode,
    result: Result,
    rerun: Callable[[], Run],
) -> Run | None:
    """Re-run the original once when a GUI comparison disagrees with it.

    OpenTTD 15.3 has a heap UAF in `src/gfx_layout_icu.cpp:438,463` when wrapping
    long strings (#1440), which can cause the pinned original to lay out a frame
    differently across runs of identical input. Only if the original disagrees
    with itself in `frames` alone and the candidate matches the second original
    run do we clear the GUI frames-only mismatch and record an explicit note.
    They match when their frames are equal byte for byte. `runs["reference"]`
    stays unchanged so save-state, snapshot, log, and stdout comparisons still run
    against the initial reference run.
    Otherwise the scenario still fails, naming any self-disagreement of the
    original (#1568).
    """
    prefix = f"{mode}/"
    mode_diffs = [p for p in result["problems"] if p.startswith(prefix)]
    if not mode_diffs:
        return None
    equal_prefix = f"{mode}: equal in both games:"
    if any(
        p.startswith(f"{mode}: ") and not p.startswith(equal_prefix)
        for p in result["problems"]
    ):
        return None
    recheck = rerun()
    if not _reference_passes(scenario, recheck, mode):
        return recheck
    parts_differing = original_differs(runs["reference"]["dir"], recheck["dir"])
    if not parts_differing:
        return recheck
    name = scenario["gui"]
    candidate_dir = runs["candidate"]["dir"]
    frames_only = (
        parts_differing == ["frames"]
        and len(mode_diffs) == 1
        and mode_diffs[0].startswith(f"{mode}/frames: ")
    )
    if (
        frames_only
        and filecmp.cmp(recheck["dir"] / RECORD, candidate_dir / RECORD, shallow=False)
        and not any(compare_roles(name, recheck["dir"], candidate_dir, mode).values())
    ):
        result["problems"] = [
            p
            for p in result["problems"]
            if not p.startswith(f"{mode}/frames: ") and not p.startswith(equal_prefix)
        ]
        info = findings(result)
        info["gui_reference_retries"] = info.get("gui_reference_retries", 0) + 1
        result["notes"].append(
            f"{mode}: original's own two runs differed in frames "
            "(OpenTTD 15.3 src/gfx_layout_icu.cpp:438 UAF, #1440); "
            "candidate matched the second original run"
        )
        return recheck
    result["problems"].append(
        f"the original's own two games differ in {', '.join(parts_differing)}: "
        "run this scenario again before reading a fault of the port into it"
    )
    return recheck


def check(scenario: Scenario, run: Run, mode: Mode, role: Role, result: Result) -> None:
    name = scenario["gui"]
    script = SCRIPTS[name]
    if not script.chooses:
        check_blitter(run["dir"], script.blitter)
    elif (taken := blitters_taken(run["dir"])) != script.chooses:
        raise RuntimeError(f"{run['dir']}: the game took the blitters {taken}")
    if (
        script.newgrf_lookups
        or script.newgrf_badges
        or script.drawn_industries
        or script.drawn_stations
        or script.pickers
        or script.newgrf_trams
        or script.newgrf_bridges
        or script.newgrf_cursor
        or script.debug_grf
        or script.newgrf_income
        or script.newgrf_industries
        or script.newgrf_objects
        or script.newgrf_chain_house
        or script.newgrf_snowline
    ):
        newgrf_drawing.check_loaded(run)
    for group, branches in script.witnesses:
        if counts := core.branch_witnesses(scenario, run, role, group, branches):
            core.findings(result)[f"{mode}_{group}_witnesses"] = counts
    if script.check_save is not None and run["snapshots"]:
        tag = "save" if role == "reference" else "candidate-save"
        result["problems"] += [
            f"{mode}/{tag}: {problem}"
            for problem in script.check_save(run["snapshots"][-1])
        ]
    if role == "reference":
        result["problems"] += [
            f"{mode}: {problem}"
            for problem in original_problems(name, run["dir"], mode)
        ]
        return
    # Coverage hands the reference run to both roles.
    reference, candidate = run["dir"].parent / "reference", run["dir"]
    if json.loads((reference / EXIT_STATUS).read_text())["exit"] != 0:
        return  # There is nothing complete to compare with.
    parts = compare_roles(name, reference, candidate, mode)
    if differing := {part: found for part, found in parts.items() if found}:
        equal = [part for part in parts if part not in differing]
        result["problems"] += [
            *(f"{mode}/{part}: {found}" for part, found in differing.items()),
            f"{mode}: equal in both games: {', '.join(equal) or 'none of these'}",
        ]


def failed(
    scenario: Scenario, run: Run, mode: Mode, role: Role, result: Result
) -> None:
    """Where a game was that did not end by itself."""
    said = f"; its log ends {run['log'][-1]!r}" if run["log"] else ""
    entries = Record(run["dir"]).entries if (run["dir"] / RECORD).is_file() else []
    if not entries:
        result["problems"].append(
            f"{mode}: {role} ended before it asked for input{said}"
        )
        return
    where = f"{mode}: {role} ended in {described(scenario['gui'], entries[-1].mark)}"
    frames = [entry.round for entry in entries if entry.size]
    if not frames:
        result["problems"].append(f"{where}, before it drew a frame{said}")
        return
    path = run["dir"].parent / f"{role}-last.png"
    Record(run["dir"]).screen_after(frames[-1]).write(path)
    result["problems"].append(
        f"{where}, after it last drew in round {frames[-1]} -> {shown_path(path)}{said}"
    )


@contextlib.contextmanager
def _original() -> Generator[tuple[Path, Path, dict[str, str]]]:
    import migration

    with migration.reference_lock(shared=True):
        build = migration.REFERENCE_BUILD.resolve()
        yield build / "openttd", build, migration.environment()


def print_places(name: str, job: core.Job, scenario: Scenario) -> int:
    """Run the original below gdb and print where its windows are after each step."""
    run_dir = job.out / "run"
    binary = scenario.get("executables", {}).get("reference", job.binaries["reference"])
    plan = prepare_game(scenario, binary, job.builds["reference"], run_dir, 900)
    places = run_dir / "places.txt"
    plan["env"]["OPENTTD_GUI_WHERE"] = str(places)
    # gdb starts the launcher, so that the limit on threads and the preloaded library
    # reach the game alone.
    plan["command"] = [
        *("gdb", "-batch", "-nx", "-x", str(ROOT / "tools/simulation/gui_where.py")),
        *("--args", sys.executable, str(ROOT / "tools/simulation/game_launcher.py")),
        *plan["command"],
    ]
    plan["native_threads"] = True
    done = execute_game(plan)
    lines = places.read_text().splitlines() if places.is_file() else []
    if done["exit"] != 0 or f"mark {2 * len(steps(name)) - 1}" not in lines:
        print((run_dir / "stderr.log").read_text()[-2000:])
        return 1
    before: list[str] = []
    for part in "\n".join(lines).split("mark ")[1:]:
        mark, _, shown = part.partition("\n")
        index, is_input = divmod(int(mark), 2)
        # The windows at the first mark of a step are those that the one before left.
        if index == 0 or (is_input and steps(name)[index].approach):
            continue
        print(f"after {described(name, 2 * index - 1)}:")
        # A window's widgets are indented below its own line.
        windows = re.split(r"\n(?=  \S)", shown.rstrip("\n"))
        for window in windows:
            title = window.partition("\n")[0]
            print(f"{title}, all as before" if window in before else window)
        before = windows
    return os.EX_OK


def main() -> int:
    """Run the original on one scenario and write its screen after each step."""
    arguments = argparse.ArgumentParser(prog="python3 -m tools.simulation.gui")
    arguments.add_argument("name", choices=SCRIPTS)
    arguments.add_argument(
        "--where", action="store_true", help="print the places of windows and widgets"
    )
    parsed = arguments.parse_args()
    name = parsed.name
    out = ROOT / ".local/gui" / (f"{name}-where" if parsed.where else name)
    # A library built before an edit of its source must not be used again.
    shutil.rmtree(out, ignore_errors=True)
    with _original() as (binary, build, env):
        if SCRIPTS[name].networked:
            # Not the shared build, beside which its relinked game would be left.
            build = files.linked_runtime(build, out / "build")
        job = core.Job({"reference": binary}, {"reference": build}, out, 300, env)
        found = next(s for s in scenarios(False) if s["name"] == name)
        scenario = prepare(found, job, cast(Result, {}))
        if parsed.where:
            return print_places(name, job, scenario)
        executable = scenario.get("executables", {}).get("reference")
        run = job.reference(scenario, out / "run", executable=executable)
    print(f"exit {run['exit']} after {run['seconds']} s")
    if run["exit"] != 0:
        print("\n".join(run["log"][-5:]))
    record = Record(run["dir"])
    shown: dict[int, Screen] = {}
    for entry, screen in record.screens():
        shown[entry.mark // 2] = Screen(screen.size, screen.pixels[:])
    for index, screen in shown.items():
        path = out / f"step-{index:02}.png"
        screen.write(path)
        print(f"{shown_path(path)}: {described(name, 2 * index + 1)}")
    traffic = gui_network.traffic(run["dir"])
    for line in (*command_lines(run["dir"]), *traffic):
        print(line)
    for problem in original_problems(name, run["dir"], "snapshots"):
        print(f"PROBLEM {problem}")
    check_save = SCRIPTS[name].check_save
    if check_save is not None and run["snapshots"]:
        for problem in check_save(run["snapshots"][-1]):
            print(f"PROBLEM save: {problem}")
    return os.EX_OK
