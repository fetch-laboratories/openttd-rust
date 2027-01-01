"""What both games draw with the functions of `gfx_func.h`, pixel by pixel (#1403).

A console command gives the game a small screen of its own within a larger buffer, puts a
pattern on it before each step, and prints a digest of the whole buffer after it: rectangles,
polygons, lines, boxes, sprites, characters, texts, areas, scrolling and the cursor, over each edge of
the screen and of a part of it. A window of its own notes what `DrawDirtyBlocks` paints and marks
more while it does, and a video driver of its own notes what the game shows. It runs with a
paletted blitter, one of 32 bits, and one that keeps its own record of the animated colours.

The end of the process destroys the driver, which prints that too (#1521).

The command knows which steps must change pixels and which must not. It prints a `BLIND` line for
a step that did otherwise, so that two games cannot agree because neither drew.
"""

from collections import Counter
from collections.abc import Sequence
from itertools import zip_longest
from pathlib import Path

from . import core
from .console_adapter import console_adapter

NAME = "drawing-primitives"
ADAPTER = core.ROOT / "tools/simulation/drawing-primitives-console.cpp"
BLITTERS = ("8bpp-simple", "32bpp-optimized", "32bpp-anim")


class Scenario(core.Scenario):
    drawing_primitives: bool


class Result(core.Result, total=False):
    """The number of lines the original printed."""

    drawing_primitives: int


def scenarios(_soak: bool) -> list[Scenario]:
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1403,
            "map_log2": 6,
            "ticks": 5,
            "land_generator": 0,
            "short_checkpoint": True,
            "prepare_only": True,
            "drawing_primitives": True,
        }
    ]


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(
        build, folder, env, ADAPTER, "drawing_primitives", native_test_support=True
    )


# The parts of the command, by the first part of the names of their steps.
SECTIONS = (
    *("rect", "polygon", "line", "outline", "box", "sprite", "sub-sprite"),
    *(
        "text-sprite",
        "char",
        "text",
        "lines",
        "measure",
        "size",
        "picker",
        "dpi",
        "scroll",
    ),
    *("cursor", "dirty", "redraw", "scale", "speed", "complete", "destroyed"),
)


def section(line: str) -> str:
    """The part of the command that printed a line."""
    return line.split(maxsplit=2)[1].split("/")[0]


def blind(lines: Sequence[str]) -> list[str]:
    """The steps that changed nothing and should have, or the reverse."""
    return [line for line in lines if line.startswith("DRAW BLIND ")]


def compare(blitter: str, reference: Sequence[str], candidate: Sequence[str]) -> None:
    printed = {section(line) for line in reference}
    if missing := [name for name in SECTIONS if name not in printed]:
        raise RuntimeError(f"{blitter}: the original printed nothing of {missing}")
    if steps := blind(reference):
        raise RuntimeError(f"{blitter}: steps of the original show nothing: {steps}")
    if reference == candidate:
        return
    # A line that only the candidate prints would shift all lines after it.
    extra = blind(candidate)
    rest = [line for line in candidate if line not in extra]
    differing = Counter(
        section(a or b) for a, b in zip_longest(reference, rest, fillvalue="") if a != b
    )
    raise RuntimeError(
        f"{blitter}: {core.first_difference(reference, candidate)}; "
        f"differing lines by part: {dict(differing)}; blind: {extra[:20]}"
    )


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    folder = job.out / scenario["name"] / "input"
    executables = job.prepared_console("drawing_primitives", adapter, folder)
    result["drawing_primitives"] = 0
    for blitter in BLITTERS:
        capture = {
            **scenario,
            # The adapter's own driver; it is the null driver but for what it notes.
            "video": f"-vdrawing:ticks={scenario['ticks']}",
            "console": [f"drawing_primitives_scenario {blitter}"],
        }
        runs = job.capture_pair(capture, executables, folder, blitter)
        reference, candidate = (
            [line for line in runs[role]["log"] if line.startswith("DRAW ")]
            for role in core.ROLES
        )
        compare(blitter, reference, candidate)
        if any(runs[role]["exit"] for role in core.ROLES):
            raise RuntimeError(
                f"{blitter}: exits {[runs[role]['exit'] for role in core.ROLES]}"
            )
        result["drawing_primitives"] += len(reference)
    return scenario
