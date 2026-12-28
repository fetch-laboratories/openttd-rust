"""Every setting read and changed through the console, in the menu and in a game (#1321).

Each game first lists all settings and prints each by name: its value, range and default,
which their callbacks give. The original's answers then make a second script, which gives
each number its minimum, its maximum, a number beyond each and a word that is none, and each
text three texts, prints the setting after each, and ends with its default. So each check,
each callback and each write of the configuration runs in both games, which must log the same
lines and leave the same configuration files.

A callback that draws or moves a window has no display here; what it changes is not seen.
"""

import re
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path

from . import core, ini_files
from .configuration import configuration
from .console import DATE
from .console_settings import saved_settings

NAME = "setting-console"
LOG = "console.txt"


class Scenario(core.Scenario):
    setting_console: bool


class Result(core.Result, total=False):
    """The number of lines each script's original logged."""

    setting_console: dict[str, int]


@dataclass(frozen=True)
class Place:
    """Where the script runs: the file that the original executes there, and the options."""

    name: str
    script: str
    options: tuple[str, ...]


PLACES = (
    Place("menu", "autoexec.scr", ()),
    Place("game", "game_start.scr", ("-g", "-G", "1321")),
)
CONFIG = (
    b"[misc]\nlanguage = english.lng\n"
    b"[network]\nclient_name = Somebody\n"
    b"[game_creation]\nmap_x = 6\nmap_y = 6\nstarting_year = 1950\n"
    b"[difficulty]\nmax_no_competitors = 0\n"
)
# Short names, a name of two settings, unknown names, and settings of a company.
NAMES = (
    "max_loan",
    "yapf.rail_slope_penalty",
    "rail_slope_penalty",
    "small_size",
    "gui",
    "no_such_setting",
    "company.engine_renew",
    "engine_renew",
)
FORMS = (
    "list_settings yapf",
    "list_settings no_such_setting",
    "setting",
    "setting max_loan 100000 1",
    "setting max_loan 1e5",
    'setting max_loan ""',
    "setting company.engine_renew 1",
    "setting no_such_setting 1",
    "setting_newgame max_loan",
    "setting_newgame max_loan 200000",
    "setting_newgame max_loan",
    "setting max_loan",
)
# Drawn at random in each start.
DRAWN = "network_id|client_secret_key|client_public_key|server_invite_code_secret"
MASKED = re.compile(
    rf"^((?:network\.)?(?:{DRAWN}) = "
    rf"|Current value for '(?:network\.)?(?:{DRAWN})' is ').*$"
)
NUMBER = re.compile(
    r"^Current value for '([^']+)' is '.*' "
    r"\(min: (?:\(0\) )?(-?\d+), max: (\d+), def: (-?\d+)\)\.$"
)
TEXT = re.compile(r"^Current value for '([^']+)' is '.*'\.$")
# What the original must log, so that the scenario reaches what it names.
MARKERS = {
    "read": (
        "All settings with their current value:",
        "'no_such_setting' is an unknown setting.",
        "'company.engine_renew' is an unknown setting.",
        "Current value for 'difficulty.max_loan' is '200000'",
    ),
    "change": (
        "'many' is not a valid value for this setting.",
        "Current value for 'network.server_name' is 'made up'",
    ),
}


def scenarios(_soak: bool) -> list[Scenario]:
    # The game after the scripts only shows that a start still reaches one.
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1321,
            "map_log2": 6,
            "ticks": 200,
            "land_generator": 0,
            "short_checkpoint": True,
            "prepare_only": True,
            "setting_console": True,
        }
    ]


def reading(names: list[str]) -> list[str]:
    """List all settings and print each."""
    lines = ["list_settings", *(f"setting {name}" for name in [*names, *NAMES])]
    return [*lines, *FORMS]


def changing(log: list[str]) -> list[str]:
    """Change each setting that `log` prints, once for each of its names."""
    lines: list[str] = []
    for line in dict.fromkeys(log):
        number, text = NUMBER.match(line), TEXT.match(line)
        if number is not None:
            name, *limits = number.groups()
            low, high, default = map(int, limits)
            values = [str(v) for v in (low, high, low - 1, high + 1)] + ["many"]
            values.append(str(default))
        elif text is not None:
            name, values = text[1], ['"  made up  "', '"*"', '""']
        else:
            continue
        for value in values:
            lines += [f"setting {name} {value}", f"setting {name}"]
    return [*lines, "list_settings"]


def run(
    games: ini_files.Games, place: Place, script: list[str], folder: Path
) -> tuple[dict[str, list[str]], list[str]]:
    """Both games' console logs of a script at a place, and every departure."""
    logs: dict[str, list[str]] = {}

    def start(role: str) -> ini_files.Observation:
        home = folder / role
        (home / "scripts").mkdir(parents=True)
        (home / "openttd.cfg").write_bytes(CONFIG)
        lines = [f"script {home / LOG}", *script, "script"]
        (home / "scripts" / place.script).write_text("\n".join(lines) + "\n")
        options = (*ini_files.OPTIONS, *place.options)
        seen = ini_files.start(games, role, home, ini_files.Launch(options=options))
        text = (home / LOG).read_bytes().decode(errors="surrogateescape")
        logs[role] = [
            MASKED.sub(r"\1<MASKED>", DATE.sub("", line.replace(str(home), "<run>")))
            for line in text.splitlines()
        ]
        return seen

    # Each change writes the configuration files, so a start mostly waits for the disk.
    with ThreadPoolExecutor() as pool:
        seen = dict(zip(core.ROLES, pool.map(start, core.ROLES), strict=True))
    where = f"{place.name}, {folder.name}"
    problems = ini_files.compare(where, seen["reference"], seen["candidate"])
    if logs["reference"] != logs["candidate"]:
        difference = core.first_difference(logs["reference"], logs["candidate"])
        problems.append(f"{where}: console logs differ: {difference}")
    return logs, problems


def run_place(
    games: ini_files.Games, place: Place, folder: Path
) -> tuple[dict[str, int], list[str]]:
    """The reading and the changing script at a place: their lines, and every departure."""
    names = [*saved_settings(configuration().reference / "src/table/settings")]
    read, problems = run(games, place, reading(names), folder / place.name / "read")
    script = changing(read["reference"])
    changed, found = run(games, place, script, folder / place.name / "change")
    problems += found
    lines: dict[str, int] = {}
    for part, logs in (("read", read), ("change", changed)):
        original = logs["reference"]
        lines[f"{place.name}-{part}"] = len(original)
        problems += [
            f"{place.name}, {part}: the original did not log {marker!r}"
            for marker in MARKERS[part]
            if not any(marker in line for line in original)
        ]
    return lines, problems


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("setting_console"):
        return scenario
    folder = job.out / scenario["name"] / "input"
    games = ini_files.Games(job.binaries, job.builds, job.timeout, job.env)
    observed: dict[str, int] = {}
    problems: list[str] = []
    for place in PLACES:
        lines, found = run_place(games, place, folder)
        observed |= lines
        problems += found
    result["setting_console"] = observed
    if problems:
        raise RuntimeError("setting console: " + "; ".join(problems))
    return scenario
