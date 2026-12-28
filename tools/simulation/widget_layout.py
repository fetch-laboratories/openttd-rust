"""How both games lay out the widgets of every window description (#1507).

A console command makes a window of its own class with each registered `WindowDesc` and never shows
it. It gives the panels, lists and empty widgets a size and steps that follow from their IDs, as the
windows of the game do from their contents. It lays out each window at its smallest size and at four
larger ones, shaded, with each plane of each selection, with several numbers of elements in each
matrix, and with other paddings, at three interface scales, from left to right and from right to left. The small map and the
NewGRF settings hold widgets that insist on their own window, so the command opens these.

Each line has a digest of all widgets with an ID and one of the widgets found on a grid of points.
When a line differs, both games run again and print the widgets of that layout.
"""

from collections import Counter
from collections.abc import Callable, Mapping, Sequence
from itertools import zip_longest
from pathlib import Path

from . import core
from .console_adapter import console_adapter

NAME = "widget-layout"
ADAPTER = core.ROOT / "tools/simulation/widget-layout-console.cpp"

# The window descriptions of the original.
DESCRIPTIONS = 163
# Those of them that right to left changes; the others are symmetrical.
MIRRORED = 152
LANGUAGES = ("en_GB", "he_IL")
SCALES = ("100", "200", "500")
LAYOUTS = (
    "smallest",
    *(f"larger/{size}" for size in ("0x0", "61x203", "350x90", "997x450")),
)
MAIN_VIEW = ("main_gui.cpp#0", "smallest")
# Parts of the names of layouts that some description must have.
VARIANTS = (
    "shaded",
    "plane/",
    "matrix/",
    "/scrolled",
    "/clicked",
    "padded/",
    "read-only/",
)


class Scenario(core.Scenario):
    widget_layout: bool


class Result(core.Result, total=False):
    """The number of layouts of the original."""

    widget_layout: int


def scenarios(_soak: bool) -> list[Scenario]:
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1507,
            "map_log2": 6,
            "ticks": 5,
            "land_generator": 0,
            "short_checkpoint": True,
            "prepare_only": True,
            "widget_layout": True,
        }
    ]


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(build, folder, env, ADAPTER, "widget_layout")


# What a layout is of: its description, language, scale and variant.
Key = tuple[str, str, str, str]
Layouts = Mapping[Key, str]
Capture = Callable[[str, str], Mapping[core.Role, Sequence[str]]]


def layouts(log: Sequence[str]) -> Layouts:
    """The line of each layout. A name that came twice would hide the first."""
    found: dict[Key, str] = {}
    for line in log:
        if not line.startswith("LAYOUT ") or line == "LAYOUT complete":
            continue
        _, description, language, scale, variant, rest = line.split(" ", 5)
        key = (description, language, scale, variant)
        if key in found:
            raise RuntimeError(f"two layouts are named {' '.join(key)}")
        found[key] = rest
    return found


def descriptions(found: Layouts) -> set[str]:
    return {key[0] for key in found}


def empty(found: Layouts) -> list[str]:
    """The layouts that every description must have and that are missing, have no size, or
    show no widget at any point."""
    problems = []
    for description in sorted(descriptions(found)):
        for language in LANGUAGES:
            for scale in SCALES:
                for variant in LAYOUTS:
                    line = found.get((description, language, scale, variant), "")
                    words = line.split()
                    # The main view alone has no smallest size; one step gives it one.
                    is_empty = not words or (
                        (
                            "0" in words[1].split("x")
                            or words[words.index("hits") + 1] == "0"
                        )
                        and (description, variant) != MAIN_VIEW
                    )
                    if is_empty:
                        problems.append(f"{description} {language} {scale} {variant}")
    return problems


def check_complete(role: str, found: Layouts) -> None:
    """Every description was laid out, in every way that is asked for."""
    if problems := empty(found):
        raise RuntimeError(
            f"the {role} lays out nothing in {len(problems)} layouts: {problems[:10]}"
        )


def check_original(found: Layouts) -> None:
    """No part of the scenario goes blind while both games agree."""
    check_complete("reference", found)
    if (count := len(descriptions(found))) != DESCRIPTIONS:
        raise RuntimeError(
            f"the original has {count} descriptions and not {DESCRIPTIONS}"
        )
    names = {key[3] for key in found}
    missing = [part for part in VARIANTS if not any(part in name for name in names)]
    if missing:
        raise RuntimeError(f"no description of the original has a layout {missing}")
    # The layouts of each scale and direction are layouts of their own.
    left, right = LANGUAGES
    widest = LAYOUTS[-1]
    for scale in SCALES:
        lines = {
            language: [
                line for key, line in found.items() if key[1:3] == (language, scale)
            ]
            for language in LANGUAGES
        }
        for language in LANGUAGES:
            columns = {line[-1] for line in lines[language] if " columns " in line}
            if columns != {"2", "3"}:
                raise RuntimeError(
                    f"the NewGRF window has {columns} columns in {language} at {scale}"
                )
        mirrored = [
            name
            for name in descriptions(found)
            if found[name, left, scale, widest] != found[name, right, scale, widest]
        ]
        if len(mirrored) != MIRRORED:
            raise RuntimeError(
                f"{len(mirrored)} descriptions and not {MIRRORED} are mirrored at {scale}"
            )
    for name in descriptions(found):
        for language in LANGUAGES:
            if len({found[name, language, scale, widest] for scale in SCALES}) < 3:
                raise RuntimeError(f"two scales of {name} are the same in {language}")


def widgets(role_log: Sequence[str]) -> list[str]:
    return [line for line in role_log if line.startswith(("WIDGET ", "LAYOUT "))]


def explain(key: Key, first: Mapping[core.Role, Layouts], capture: Capture) -> str:
    """The widgets of one layout that differ, from a second run of both games."""
    logs = capture("detail", f"widget_layout_scenario {' '.join(key)}")
    for role in core.ROLES:
        if (line := layouts(logs[role]).get(key)) != first[role].get(key):
            return f"the {role} lays it out otherwise in the second run: {line}"
    reference, candidate = (widgets(logs[role]) for role in core.ROLES)
    lines = [
        f"  original:  {a}\n  candidate: {b}"
        for a, b in zip_longest(reference, candidate, fillvalue="nothing")
        if a != b
    ]
    return "\n".join([f"{len(lines)} lines of it differ:", *lines[:12]])


def compare(reference: Layouts, candidate: Layouts, capture: Capture) -> None:
    """Report descriptions of one game alone first, as each differs in all its layouts."""
    ours, theirs = descriptions(candidate), descriptions(reference)
    if ours != theirs:
        raise RuntimeError(
            f"window descriptions of the original alone: {sorted(theirs - ours)}; "
            f"of the candidate alone: {sorted(ours - theirs)}"
        )
    check_complete("candidate", candidate)
    differing = [
        key
        for key in [*reference, *(key for key in candidate if key not in reference)]
        if reference.get(key) != candidate.get(key)
    ]
    if not differing:
        return
    first = differing[0]
    kinds = Counter(f"{language} {scale}" for _, language, scale, _ in differing)
    raise RuntimeError(
        f"{len(differing)} of {len(reference)} layouts differ, "
        f"in {len({key[0] for key in differing})} descriptions; {dict(kinds)}\n"
        f"first: {' '.join(first)}\n"
        f"  original:  {reference.get(first)}\n  candidate: {candidate.get(first)}\n"
        f"{explain(first, {'reference': reference, 'candidate': candidate}, capture)}"
    )


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    folder = job.out / scenario["name"] / "input"
    executables = job.prepared_console("widget_layout", adapter, folder)

    def capture(name: str, command: str) -> dict[core.Role, Sequence[str]]:
        runs = job.capture_pair(
            {**scenario, "console": [command]}, executables, folder, name
        )
        for role in core.ROLES:
            log = runs[role]["log"]
            if runs[role]["exit"] or "LAYOUT complete" not in log:
                raise RuntimeError(
                    f"the {role} stopped with {runs[role]['exit']}: {log[-5:]}"
                )
        return {role: runs[role]["log"] for role in core.ROLES}

    logs = capture("capture", "widget_layout_scenario")
    reference, candidate = (layouts(logs[role]) for role in core.ROLES)
    check_original(reference)
    compare(reference, candidate, capture)
    result["widget_layout"] = len(reference)
    return scenario
