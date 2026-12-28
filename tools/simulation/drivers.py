"""Which driver the game takes, and what it says of the others (#1521).

Every other scenario names its drivers, or takes the only ones that can start. Each case here is
one short start of both games in a tree of its own. The debug lines of the drivers name every
one that is probed, fails or is skipped, in order. Both games must print the same lines on
`stderr`, exit alike and leave the same files and the same configuration.

A start under the null video driver counts a few ticks. A start under SDL's ends by a script.
In the case `mixes` the script also asks for the rates of the game, which name the mixer only
where the sound driver's thread has called it.
"""

import re
from collections.abc import Mapping
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field, replace
from pathlib import Path

from . import core, files, ini_files

NAME = "driver-selection"
CONFIG_FILE = "work/openttd.cfg"
CONFIG = b"""[misc]
language = english.lng
prefer_sprite_font = true
%s
[gui]
autosave_on_exit = false
[network]
client_name = Somebody
"""
LOG = "console.log"
MIXED = "Sound mixing times:"
HWACCEL_FILE = "work/hwaccel.dat"
NULL_VIDEO = "-vnull:ticks=5"
# A game that a script ends.
GAME = ("-b", "8bpp-simple", "-r", "640x480", "-g", "-G", "1521")
EXIT_SCRIPT = b"exit\n"
DUMMY_SOUND = {"SDL_AUDIODRIVER": "dummy"}
DUMMY_VIDEO = {"SDL_VIDEODRIVER": "dummy"}


class Scenario(core.Scenario):
    drivers: bool


class Result(core.Result, total=False):
    """The number of lines each case's original printed."""

    drivers: dict[str, int]


@dataclass(frozen=True)
class Case:
    """One start. `prints` is what the original must print, so that no case goes blind."""

    name: str
    options: tuple[str, ...]
    prints: tuple[str, ...]
    exit: int = 0
    env: Mapping[str, str] = field(default_factory=dict)
    # Further lines of the section `misc`.
    misc: bytes = b""
    contents: Mapping[str, bytes] = field(default_factory=dict)
    # What the configuration must hold in the end.
    writes: bytes = b""


def sound(
    name: str,
    driver: str | None,
    prints: tuple[str, ...],
    *,
    code: int = 0,
    env: Mapping[str, str] = DUMMY_SOUND,
) -> Case:
    named = () if driver is None else (f"-s{driver}",)
    return Case(name, (NULL_VIDEO, "-mnull", *named), prints, code, env)


def video(name: str, prints: tuple[str, ...], contents: Mapping[str, bytes]) -> Case:
    """A start that probes the video drivers with hardware acceleration on."""
    return Case(
        name,
        ("-snull", "-mnull", *GAME),
        prints,
        env=DUMMY_VIDEO,
        misc=b"video_hw_accel = true",
        contents={"work/scripts/game_start.scr": EXIT_SCRIPT, **contents},
        writes=b"video_hw_accel = false",
    )


def invalid(name: str, value: str) -> str:
    return f"Invalid value for driver parameter {name}: {value}"


LOADED = "Successfully loaded sound driver 'sdl'"
CASES = (
    sound("sound-named", "sdl", (LOADED,)),
    sound("sound-parameters", "SDL:hz=22050,samples=512", (LOADED,)),
    sound("sound-bad-number", "sdl:hz=x", (invalid("hz", "x"),), code=1),
    sound("sound-no-number", "sdl:hz", (invalid("hz", ""),), code=1),
    sound("sound-other-parameter", "sdl:hzz=x", (LOADED,)),
    sound("sound-unknown", "nosuch:hz=1", ("No such sound driver: nosuch",), code=1),
    sound("sound-probed", None, ("Successfully probed sound driver 'sdl'",)),
    sound(
        "sound-probe-fails",
        None,
        (
            "Probing sound driver 'sdl' failed with error: ",
            "Successfully probed sound driver 'null'",
        ),
        env={"SDL_AUDIODRIVER": "none-such"},
    ),
    replace(
        sound("sound-configured", None, (LOADED,)),
        misc=b'sounddriver = "sdl:samples=2048"',
    ),
    sound(
        "sound-named-fails",
        "sdl",
        ("Unable to load driver 'sdl'. The error was: Audio target 'none-such'",),
        code=1,
        env={"SDL_AUDIODRIVER": "none-such"},
    ),
    Case(
        "mixes",
        ("-vsdl", "-ssdl", "-mnull", *GAME),
        (LOADED,),
        env={**DUMMY_VIDEO, **DUMMY_SOUND},
        contents={"work/scripts/game_start.scr": f"script {LOG}\nfps\nexit\n".encode()},
    ),
    Case(
        "music-unknown",
        (NULL_VIDEO, "-snull", "-mnosuch"),
        ("No such music driver: nosuch",),
        1,
    ),
    Case("music-probed", (NULL_VIDEO, "-snull"), ("Successfully probed music driver",)),
    video(
        "video-probed",
        (
            "Probing video driver 'sdl-opengl' failed with error: ",
            "Successfully probed video driver 'sdl'",
        ),
        {},
    ),
    video(
        "video-after-crash",
        (
            "Probing video driver 'sdl-opengl' skipped due to earlier crash",
            "Successfully probed video driver 'sdl'",
        ),
        {HWACCEL_FILE: b""},
    ),
)


def scenarios(_soak: bool) -> list[Scenario]:
    # The game after the cases only shows that a start still reaches one.
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1521,
            "map_log2": 6,
            "ticks": 200,
            "land_generator": 0,
            "short_checkpoint": True,
            "prepare_only": True,
            "drivers": True,
        }
    ]


@dataclass(frozen=True)
class Observation:
    """What one game did in a case."""

    exit: int
    lines: list[str]
    tree: list[str]
    configuration: list[bytes]


def start(role: str, case: Case, run: Path, job: core.Job) -> Observation:
    build, binary = job.builds[role], job.binaries[role]
    game = files.personal_name(run, binary, job.timeout, job.env)
    contents = {CONFIG_FILE: CONFIG % case.misc, **case.contents}
    files.lay_out(files.Case(case.name, (), contents), run, binary, game)
    # Beside the game's binary it looks for what a build brings along.
    for name in ("baseset", "lang"):
        (run / "bin" / name).symlink_to(build / name)
    completed = core.run_own_game(
        [str(run / "bin/openttd"), "-d", "driver=1", *case.options],
        run,
        cwd=run / "work",
        env={
            **job.env,
            "HOME": str(run / "home"),
            "XDG_DATA_HOME": str(run / "data"),
            "XDG_CONFIG_HOME": str(run / "config"),
            **case.env,
        },
        timeout=job.timeout,
    )
    text = completed.stderr.decode(errors="surrogateescape")
    # The time in front of a debug line, and the game's own folder.
    text = re.sub(r"(?m)^\[[-0-9: ]+\] ", "", text).replace(str(run), "<RUN>")
    configuration = (run / CONFIG_FILE).read_bytes()
    return Observation(
        completed.returncode,
        text.splitlines(),
        sorted(
            str(path.relative_to(run))
            for path in (run / "work").rglob("*")
            if path.is_file()
        ),
        ini_files.shared(configuration).splitlines(keepends=True),
    )


def run_case(case: Case, folder: Path, job: core.Job) -> tuple[int, list[str]]:
    """Both games on one case: the lines of the original, and every departure."""
    with ThreadPoolExecutor() as pool:
        reference, candidate = pool.map(
            lambda role: start(role, case, folder / case.name / role, job), core.ROLES
        )
    problems = [
        f"{case.name}: the original did not print {text!r}"
        for text in case.prints
        if not any(text in line for line in reference.lines)
    ]
    if reference.exit != case.exit:
        problems.append(f"{case.name}: the original exits {reference.exit}")
    if case.writes and case.writes + b"\n" not in reference.configuration:
        problems.append(f"{case.name}: the original did not write {case.writes!r}")
    if reference.exit != candidate.exit:
        problems.append(f"{case.name}: exits {reference.exit} and {candidate.exit}")
    pairs = (
        ("stderr", reference.lines, candidate.lines),
        ("tree", reference.tree, candidate.tree),
        ("configuration", reference.configuration, candidate.configuration),
    )
    problems += [
        f"{case.name}: {what} differs: {core.first_difference(original, port)}"
        for what, original, port in pairs
        if original != port
    ]
    if case.name == "mixes":
        for role in core.ROLES:
            log = folder / case.name / role / "work" / LOG
            if not log.is_file() or MIXED not in log.read_text(errors="replace"):
                problems.append(f"{case.name}: the {role} did not mix")
    return len(reference.lines), problems


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("drivers"):
        return scenario
    folder = job.out / scenario["name"] / "input"
    observed: dict[str, int] = {}
    problems: list[str] = []
    for case in CASES:
        observed[case.name], found = run_case(case, folder, job)
        problems += found
    result["drivers"] = observed
    if problems:
        raise RuntimeError(f"{NAME}: " + "; ".join(problems))
    return scenario
