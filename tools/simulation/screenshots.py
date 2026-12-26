"""Screenshots of every kind, in each format and colour depth, and a crash's (#1405).

Each game draws through SDL's headless dummy driver, takes its pictures by console
commands and exits. Both games must then have written the same files with the same names,
byte for byte, but for the revision that a PNG file names; and their consoles and the
`misc` lines of their logs must say the same. One save is made by the original, with
two AI companies and a NewGRF, which the text of a PNG file lists; the other is a
committed one with a human's company.
"""

import os
import re
import signal
import subprocess
import sys
import time
import zlib
from collections.abc import Callable, Iterator
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path
from typing import TypeVar, cast

from . import core, crash_log, drawing
from .network_protocol import Peer, StepExpired, clean_up

T = TypeVar("T")

NAME = "screenshot-formats"
HUMAN_SAVE = core.ROOT / "migration/saves/padhattan-ridge-1996.sav"
LOG = "console.log"
FAILED = "Screenshot failed!"
# The names that pictures without one get: the company's and the date.
OWN_NAMES = {
    True: "Padhattan Ridge Transport, 1996-08-07",
    False: "Unnamed, 1950-01-11",
}
# The bytes that wait in a pipe before a write to it does.
PIPE = 1 << 16
# The x86-64 number of the call a game writes with, as /proc shows it.
WRITE = "1"
# A line of the log about a picture that was not written.
REFUSAL = r"\[misc:.*(\[libpng\]|bpp screenshot)"

# Every kind of picture but the whole world. `blocks` crosses the 1600 pixels that the game
# draws at once and two flushes of the PNG writer; `small` is smaller than a tile.
PICTURES = (
    "viewport no_con view",
    "normal normal",
    "big big",
    "heightmap heights",
    "minimap map",
    "normal size 1700 1300 blocks",
    "normal size 5 3 small",
)
# The game numbers its own names and those that end in `#`, and overwrites others.
NAMES = tuple(
    f"normal size {40 + width} 30{name}"
    for name in ("", " same", " count#")
    for width in (0, 1)
) + ("heightmap", "heightmap")
# A folder that does not exist, and a full disk, which a small file does not notice.
FAILURES = (
    "normal size 40 30 absent/small",
    "normal size 40 30 full",
    "normal size 1700 1300 full",
)
# In one format, for the time it takes; `draw-*` compare it as BMP.
GIANT = "giant giant"
# Wider than a PNG file may be.
TOO_WIDE = "big size 1000001 1 wide"


@dataclass(frozen=True)
class Case:
    """One start of each game."""

    format: str
    blitter: str
    human: bool = False

    @property
    def name(self) -> str:
        return f"{self.format}-{self.blitter}"

    @property
    def commands(self) -> tuple[str, ...]:
        more = (GIANT, TOO_WIDE) if self.format == "png" else ()
        return (*PICTURES, *NAMES, *FAILURES, *more)


CASES = (
    Case("png", "8bpp-optimized", human=True),
    Case("png", "32bpp-optimized"),
    Case("bmp", "8bpp-optimized"),
    Case("bmp", "32bpp-optimized"),
    Case("pcx", "8bpp-optimized"),
    Case("pcx", "32bpp-optimized"),
)
# A blitter without palette animation, so that a paused game stands still.
CRASH = Case("png", "32bpp-simple")


@dataclass(frozen=True)
class Shown:
    """What one game wrote and said."""

    files: dict[str, bytes]
    console: list[str]
    misc: list[str]


class Scenario(core.Scenario, total=False):
    screenshots: bool


def scenarios(soak: bool) -> list[Scenario]:
    # The game after the pictures only shows that a start still reaches one.
    return [
        Scenario(
            name=NAME,
            kind="save",
            screenshots=True,
            save=str(HUMAN_SAVE),
            ticks=1,
            short_checkpoint=True,
        )
    ]


def chunks(png: bytes) -> Iterator[tuple[str, bytes]]:
    at = 8
    while at < len(png):
        length = int.from_bytes(png[at : at + 4], "big")
        yield png[at + 4 : at + 8].decode(), png[at + 8 : at + 8 + length]
        at += 12 + length


def without_revision(png: bytes, revision: bytes) -> bytes:
    """The file without its `Software` text, which must name the game's own revision."""
    found = [data for kind, data in chunks(png) if kind == "tEXt"]
    text = b"Software\0" + revision
    if found != [text]:
        raise RuntimeError(f"a screenshot's texts are {found}, not {text!r}")
    chunk = len(text).to_bytes(4, "big") + b"tEXt" + text
    whole = chunk + zlib.crc32(chunk[4:]).to_bytes(4, "big")
    if png.count(whole) != 1:
        raise RuntimeError("a screenshot's Software chunk is damaged")
    return png.replace(whole, b"")


def description(png: bytes) -> str:
    """The text of a PNG file about the game."""
    (data,) = (data for kind, data in chunks(png) if kind == "zTXt")
    keyword, packed = data.split(b"\0", 1)
    if keyword != b"Description":
        raise RuntimeError(f"a screenshot describes {keyword!r}")
    return zlib.decompress(packed[1:]).decode()


@dataclass(frozen=True)
class Game:
    """One role's build, and what its runs share."""

    binary: Path
    build: Path
    revision: bytes
    timeout: int
    env: dict[str, str]

    def plan(
        self, case: Case, save: Path, folder: Path, script: list[str]
    ) -> core.Plan:
        """A start that runs the script; its console logs into the folder."""
        scenario = crash_log.game(
            "server",
            [f"script {folder / LOG}", "pause", *script],
            {"misc": {"screenshot_format": case.format}, "gui": {"errmsg_duration": 0}},
        )
        plan = core.prepare_game(
            cast(
                core.Scenario,
                {**scenario, "save": str(save), "video": "-vsdl:no_threads"},
            ),
            self.binary,
            self.build,
            folder,
            self.timeout,
            self.env,
            False,
        )
        crash_log.add_inputs(folder)
        plan["command"] += [*drawing.arguments(case.blitter), "-d", "misc=1,driver=1"]
        plan["env"]["SDL_VIDEODRIVER"] = "dummy"
        return plan


def revision(binary: Path, env: dict[str, str]) -> bytes:
    """The revision that `-h` prints in its first line."""
    printed = subprocess.run(
        [str(binary), "-h"],
        cwd=binary.parent,
        env=env,
        capture_output=True,
        check=False,
    ).stdout
    first = printed.split(b"\n", 1)[0]
    if not first.startswith(b"OpenTTD "):
        raise RuntimeError(f"{binary} -h begins {first!r}")
    return first.removeprefix(b"OpenTTD ")


def take(game: Game, case: Case, save: Path, folder: Path) -> Shown:
    """What a game writes and says when it takes each of the case's pictures."""
    commands = [f"screenshot {arguments}" for arguments in case.commands]
    plan = game.plan(case, save, folder, [*commands, "exit"])
    pictures = folder / "screenshot"
    pictures.mkdir(exist_ok=True)
    full = pictures / f"full.{case.format}"
    full.symlink_to("/dev/full")
    run = core.execute_game(plan)
    if run["exit"] != 0:
        raise RuntimeError(f"{folder}: exit {run['exit']}")
    drawing.check_blitter(folder, case.blitter)
    full.unlink()
    files = {path.name: path.read_bytes() for path in pictures.iterdir()}
    if case.format == "png":
        # The file that is too wide is empty but for its signature, or less.
        files = {
            name: without_revision(data, game.revision) if name != "wide.png" else data
            for name, data in files.items()
        }

    def said(lines: list[str]) -> list[str]:
        return [line.replace(str(folder), "<RUN>") for line in lines]

    log = core.log_lines(folder)
    return Shown(
        files,
        said((folder / LOG).read_text().splitlines()),
        [line for line in said(log) if re.search(REFUSAL, line)],
    )


def expected_files(case: Case) -> set[str]:
    """The pictures that a case leaves. PCX has only 8 bits a pixel, and the map of the
    owners always has 32."""
    pictures = [line.rsplit(" ", 1)[1] for line in PICTURES]
    numbered = 4
    if case.format == "pcx" and case.blitter.startswith("32"):
        named, numbered = {"heights"}, 2
    else:
        named = {*pictures, "same", "count", "count#1"}
        if case.format == "pcx":
            named.remove("map")
    if case.format == "png":
        named |= {"giant", "wide"}
    own = OWN_NAMES[case.human]
    named |= {own, *(f"{own}#{serial}" for serial in range(1, numbered))}
    return {f"{name}.{case.format}" for name in named}


def problems(case: Case, shown: Shown) -> Iterator[str]:
    """What the original's pictures lack: without it, equal ones would prove little."""
    if (names := set(shown.files)) != (wanted := expected_files(case)):
        yield f"files {sorted(names ^ wanted)} are missing or too many"
        return
    failed = sum(FAILED in line for line in shown.console)
    failures = len(case.commands) - len(names - {"wide.png"})
    if not (case.format == "pcx" and case.blitter.startswith("32")):
        # Two pictures have one name, and the small one on the full disk counts as written.
        failures -= 2
    if failed != failures:
        yield f"{failed} pictures failed, not {failures}"
    # A side that is too long, its reason, and the full disk. PCX refuses the map of the owners,
    # and each picture with 32 bits a pixel, before it opens the file.
    refusals = {"png": 3, "bmp": 0, "pcx": 1}[case.format]
    if case.format == "pcx" and case.blitter.startswith("32"):
        refusals = failures
    if len(shown.misc) != refusals:
        yield f"{len(shown.misc)} lines about refused pictures, not {refusals}"
    if case.format == "png":
        text = description(shown.files["view.png"])
        company = ": Human\n" if case.human else ": MigrationCompanies (v1)\n"
        for part in (company, *(() if case.human else (crash_log.GRF_NAME,))):
            if part not in text:
                yield f"no {part!r} in {text!r}"


def differences(reference: Shown, candidate: Shown) -> Iterator[str]:
    for what in ("console", "misc"):
        a, b = (getattr(shown, what) for shown in (reference, candidate))
        if a != b:
            yield f"{what}: {core.first_difference(a, b)}"
    for name in sorted(reference.files.keys() | candidate.files.keys()):
        x, y = (shown.files.get(name) for shown in (reference, candidate))
        if x is None or y is None:
            yield f"{name}: {'the original' if x is None else 'the candidate'} has none"
        elif x != y:
            at = next(
                (
                    i
                    for i, pair in enumerate(zip(x, y, strict=False))
                    if len({*pair}) > 1
                ),
                min(len(x), len(y)),
            )
            yield f"{name}: {len(x)} and {len(y)} bytes differ from byte {at}"


def crash(game: Game, save: Path, folder: Path) -> bytes:
    """The picture that a game takes when it is aborted. It has a screen to take only while
    it draws, so it is stopped there: it writes a picture to a pipe that no one empties."""
    script = [
        "screenshot viewport no_con drawn",
        "screenshot normal size 1700 1300 pipe",
    ]
    plan = game.plan(CRASH, save, folder, script)
    pipe = folder / "screenshot/pipe.png"
    pipe.parent.mkdir(exist_ok=True)
    os.mkfifo(pipe)
    reader = os.open(pipe, os.O_RDONLY | os.O_NONBLOCK)
    peers: list[Peer] = []
    try:
        with core.game_slot():
            process = subprocess.Popen(
                plan["command"],
                cwd=plan["build"],
                env=plan["env"],
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                bufsize=1,
            )
            peers.append(Peer(process, folder, game.timeout))
            deadline = time.monotonic() + peers[0].step
            while waiting_bytes(reader) < PIPE:
                if time.monotonic() > deadline or process.poll() is not None:
                    raise StepExpired(f"{folder}: the pipe never filled")
                time.sleep(0.01)
            crash_log.crash_at_rest(peers[0], signal.SIGABRT, WRITE)
            code = peers[0].exited("SIGABRT")
    finally:
        os.close(reader)
        left = clean_up(peers)
    if left:
        raise StepExpired("cleanup: " + "; ".join(left))
    found = list(folder.glob("crash*.png"))
    if code != 2 or len(found) != 1:
        raise RuntimeError(f"{folder}: exit {code} with crash screenshots {found}")
    return without_revision(found[0].read_bytes(), game.revision)


def waiting_bytes(pipe: int) -> int:
    # Not at import: Windows imports this module, and has no such modules.
    import fcntl
    import termios

    count = fcntl.ioctl(pipe, termios.FIONREAD, bytes(4))
    return int.from_bytes(count, sys.byteorder)


def both(run: Callable[[core.Role], T]) -> tuple[T, T]:
    """The two games' results. They run at the same time."""
    with ThreadPoolExecutor(len(core.ROLES)) as pool:
        reference, candidate = pool.map(run, core.ROLES)
    return reference, candidate


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    folder = job.out / NAME / "input"
    human = drawing.comparable_save(scenario, job)
    companies = crash_log.make_input(
        job.binaries["reference"], job.builds["reference"], folder, job.timeout, job.env
    )
    games = {
        role: Game(
            job.binaries[role],
            job.builds[role],
            revision(job.binaries[role], job.env),
            job.timeout,
            job.env,
        )
        for role in core.ROLES
    }
    found = []
    for case in CASES:
        save = human if case.human else companies
        reference, candidate = both(
            lambda role, case=case, save=save: take(
                games[role], case, save, folder / case.name / role
            )
        )
        found += [f"{case.name}: the original: {p}" for p in problems(case, reference)]
        found += [f"{case.name}: {p}" for p in differences(reference, candidate)]
        core.findings(result)[f"screenshots_{case.name}"] = len(reference.files)
    crashed, too = both(
        lambda role: crash(games[role], companies, folder / "crash" / role)
    )
    if crashed != too:
        found.append("the crash screenshots differ")
    if found:
        raise RuntimeError("\n".join(found))
    return {**scenario, "save": str(human)}
