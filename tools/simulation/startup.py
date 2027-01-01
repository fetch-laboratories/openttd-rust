"""How the game starts, by its options, and how it ends (#1400).

Every other scenario starts the game with options that work and lets the null driver count
its ticks. Each case here is one short start of both games in a tree of its own, and both
must exit alike, print the same lines on `stdout` and on `stderr`, leave the same files and
write the same configuration and the same exit save. The cases are the options that no other
scenario gives, one start for each kind of failure on the way to the title screen, a server
that goes on in the background, and a server that a signal or a broken save ends.
"""

import filecmp
import os
import re
import signal
import subprocess
import sys
import time
from collections.abc import Callable, Mapping
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field, replace
from pathlib import Path
from typing import cast

from . import console_commands, core, files, ini_files
from .configuration import under_memcheck
from .newgrf_loading import grf, info

NAME = "startup-and-exit"
EXIT_SAVE = "work/save/autosave/exit.sav"
AUTOSAVE = "work/save/autosave/autosave0.sav"
CONFIG_FILE = "work/openttd.cfg"
CONFIG = b"""[misc]
language = english.lng
savegame_format = none
[gui]
autosave_on_exit = %s
threaded_saves = false
[network]
client_name = Somebody
server_name = A server
server_port = 0
min_active_clients = 1
[game_creation]
map_x = 6
map_y = 6
starting_year = 1950
land_generator = 1
[difficulty]
max_no_competitors = 0
[newgrf]
startup.grf =
"""
GRF_ID = b"STUP"
# Enough to scan, to switch to the game or the editor, and to run it for a moment.
VIDEO = "-vnull:ticks=5"
QUIET = ("-snull", "-mnull", VIDEO)
SAVE, BROKEN = "save/small.sav", "save/broken.sav"
SCENARIO = "scenario/small.scn"
LOG = "work/openttd.log"
HEIGHTMAP = "scenario/heightmap/slope.png"
# Neither a year nor a seed: the value that says that none is given.
NONE = "4294967295"
SERVE = ("-x", "-D", "127.0.0.1", "-g", SAVE)
# What a server prints once it has loaded and stands still for want of clients.
SERVING = "Game paused (number of players)"
HEIGHTMAP_SHOT = "work/screenshot/threaded.bmp"
CONSOLE_INPUT = b"echo one\r\necho two\n"


class Scenario(core.Scenario):
    startup: bool


class Result(core.Result, total=False):
    """The number of lines each case's original printed."""

    startup: dict[str, int]


@dataclass(frozen=True)
class Tree:
    """A game's own folder, and how it starts there."""

    run: Path
    env: Mapping[str, str]
    timeout: int
    # The name of the personal folder, which is not the same in both builds.
    game: str


STREAMS = ("stdout", "stderr")
# The signals that a dedicated server ignores, and those it catches: the six of the crash log,
# of which it takes SIGQUIT over, and the two that end it.
IGNORED = ("SIGPIPE",)
CAUGHT = (
    *("SIGSEGV", "SIGABRT", "SIGFPE", "SIGBUS", "SIGILL", "SIGQUIT"),
    *("SIGINT", "SIGTERM"),
)
# By name, as Windows imports this module and lacks some.
HANDLED = tuple(
    sum(1 << (getattr(signal, name, 1) - 1) for name in names)
    for names in (IGNORED, CAUGHT)
)


def wait_until(tree: Tree, done: Callable[[], bool]) -> None:
    deadline = time.monotonic() + tree.timeout
    while not done():
        if time.monotonic() > deadline:
            raise RuntimeError(f"{NAME}: no progress in {tree.timeout} s: {tree.run}")
        time.sleep(0.02)


def holds(path: Path, text: str) -> bool:
    return path.is_file() and text in path.read_text(errors="surrogateescape")


def output(tree: Tree, stream: str) -> Path:
    """Where the game of a tree prints: a file in a folder beside the tree, which holds a
    sanitized game's reports too."""
    return tree.run.with_name(f"{tree.run.name}-game") / f"{stream}.log"


def to_its_end(tree: Tree, game: "subprocess.Popen[str]") -> tuple[int, ...]:
    return (game.wait(tree.timeout),)


def terminated(tree: Tree, game: "subprocess.Popen[str]") -> tuple[int, ...]:
    """Ask a server to end once it stands still."""
    wait_until(
        tree,
        lambda: game.poll() is not None or holds(output(tree, "stdout"), SERVING),
    )
    game.send_signal(signal.SIGTERM)
    return (game.wait(tree.timeout),)


def quit_by_sigquit(tree: Tree, game: "subprocess.Popen[str]") -> tuple[int, ...]:
    """End a server by SIGQUIT once it stands still."""
    wait_until(
        tree,
        lambda: game.poll() is not None or holds(output(tree, "stdout"), SERVING),
    )
    game.send_signal(signal.SIGQUIT)
    return (game.wait(tree.timeout),)


def console_buffered(
    tree: Tree, game: "subprocess.Popen[str]", *, close_after_one: bool
) -> tuple[int, ...]:
    """Write two lines in one write to a server's stdin: with stdin kept open, the C++ buffer
    holds the second line while `select` sees nothing; closing stdin lets `select` fire again."""
    assert game.stdin is not None
    try:
        wait_until(
            tree,
            lambda: game.poll() is not None or holds(output(tree, "stdout"), SERVING),
        )
        os.write(game.stdin.fileno(), CONSOLE_INPUT)
        wait_until(
            tree,
            lambda: game.poll() is not None or holds(output(tree, "stdout"), "\none\n"),
        )
        if close_after_one:
            game.stdin.close()
            wait_until(
                tree,
                lambda: (
                    game.poll() is not None or holds(output(tree, "stdout"), "\ntwo\n")
                ),
            )
        else:
            # A few ticks so an unbuffered reader would consume the second line before SIGTERM.
            time.sleep(0.1)
        game.send_signal(signal.SIGTERM)
        return (game.wait(tree.timeout),)
    finally:
        game.stdin.close()


def console_open(tree: Tree, game: "subprocess.Popen[str]") -> tuple[int, ...]:
    return console_buffered(tree, game, close_after_one=False)


def console_eof(tree: Tree, game: "subprocess.Popen[str]") -> tuple[int, ...]:
    return console_buffered(tree, game, close_after_one=True)


def bmp_complete(path: Path) -> bool:
    if not path.is_file():
        return False
    data = path.read_bytes()
    return (
        len(data) >= 54
        and data[:2] == b"BM"
        and len(data) == int.from_bytes(data[2:6], "little")
    )


def after_heightmap(tree: Tree, game: "subprocess.Popen[str]") -> tuple[int, ...]:
    """Wait until the queued heightmap screenshot is complete, then end by SIGTERM."""
    shot = tree.run / HEIGHTMAP_SHOT
    wait_until(
        tree,
        lambda: game.poll() is not None or bmp_complete(shot),
    )
    game.send_signal(signal.SIGTERM)
    return (game.wait(tree.timeout),)


def handled(tree: Tree, game: "subprocess.Popen[str]") -> tuple[int, ...]:
    """End a server as `terminated` does, once it told which signals it ignores and which it
    catches: two masks, whose bit 0 is signal 1. The C library's own signals start at 32."""
    wait_until(
        tree, lambda: game.poll() is not None or holds(output(tree, "stdout"), SERVING)
    )
    if under_memcheck():
        # The process is Valgrind's, which catches signals of its own.
        return (*terminated(tree, game), *HANDLED)
    status = Path(f"/proc/{game.pid}/status").read_text()
    masks = [
        int(line.split()[1], 16) & 0x7FFFFFFF
        for name in ("SigIgn", "SigCgt")
        for line in status.splitlines()
        if line.startswith(f"{name}:")
    ]
    return (*terminated(tree, game), *masks)


def autosaved(tree: Tree, game: "subprocess.Popen[str]") -> tuple[int, ...]:
    """Ask a server to end once the timer has saved its game, a minute after the start."""
    save = tree.run / AUTOSAVE
    wait_until(tree, lambda: game.poll() is not None or save.is_file())
    # The game writes the file before it looks for a signal.
    game.send_signal(signal.SIGTERM)
    return (game.wait(tree.timeout),)


FORKED = re.compile(r"(?<=Forked to background with pid )\d+")


def running(process: int) -> bool:
    """Whether a process that is no child of this one still runs."""
    try:
        status = Path(f"/proc/{process}/stat").read_text()
    except (FileNotFoundError, ProcessLookupError):
        return False
    return status.rpartition(")")[2].split()[0] != "Z"


# Runs the game of its arguments as the parent that Linux gives the game's orphans
# (PR_SET_CHILD_SUBREAPER), and writes how the game and then the server it left behind ended.
ADOPTER = """
import ctypes, os, subprocess, sys
if ctypes.CDLL(None, use_errno=True).prctl(36, 1, 0, 0, 0) != 0:
    raise OSError(ctypes.get_errno(), "prctl")
exits = [subprocess.Popen(sys.argv[2:]).wait()]
try:
    exits.append(os.waitstatus_to_exitcode(os.waitpid(-1, 0)[1]))
except ChildProcessError:
    pass
with open(sys.argv[1], "w") as file:
    print(*exits, file=file)
"""


def in_background(tree: Tree, adopter: "subprocess.Popen[str]") -> tuple[int, ...]:
    """The exits of the game that forked and of the server it leaves behind, which ends by
    itself, or by a signal once it stands still."""

    def forked() -> re.Match[str] | None:
        said = output(tree, "stderr").read_text(errors="surrogateescape")
        return FORKED.search(said)

    wait_until(tree, lambda: adopter.poll() is not None or forked() is not None)
    if (found := forked()) is None:
        raise RuntimeError(f"{NAME}: {tree.run} did not fork")
    server = int(found[0])
    log = tree.run / LOG
    try:
        wait_until(tree, lambda: adopter.poll() is not None or holds(log, SERVING))
        if running(server):
            os.kill(server, signal.SIGTERM)
        adopter.wait(tree.timeout)
    finally:
        if running(server):
            os.kill(server, signal.SIGKILL)
    return tuple(map(int, output(tree, "exits").read_text().split()))


def small_save() -> bytes:
    return (core.ROOT / "migration/saves/aircraft-route.sav").read_bytes()


# It gives the exit of the game, and that of a server it left in the background.
Ending = Callable[[Tree, "subprocess.Popen[str]"], tuple[int, ...]]


@dataclass(frozen=True)
class Case:
    """One start. `prints` is what the original must print, so that no case goes blind."""

    name: str
    options: tuple[str, ...]
    prints: tuple[str, ...] = ()
    exits: tuple[int, ...] = (0,)
    # Whether the original leaves an exit save, whether it writes its configuration, and
    # whether its world is a random one (`drawn_world`).
    save: bool = True
    writes: bool = True
    drawn: bool = False
    # Whether it ends at the title screen, which moves its camera by the time of day.
    at_title: bool = False
    autosave_on_exit: bool = True
    # The files that a build brings along and this case takes away.
    without: tuple[str, ...] = ()
    # How the game ends.
    ends: Ending = to_its_end
    # Whether the game that forked and its server print on `stderr` at the same time.
    prints_together: bool = False
    # What its configuration has in place of a line of `CONFIG`.
    settings: tuple[tuple[bytes, bytes], ...] = ()
    # Whether the timer saves the game while it runs.
    autosave: bool = False
    # Extra environment variables and extra files for the case's tree.
    env: Mapping[str, str] = field(default_factory=dict)
    contents: Mapping[str, bytes] = field(default_factory=dict)
    # Whether the game gets a pipe on stdin.
    stdin_pipe: bool = False
    # Substrings that the original must NOT print.
    forbids: tuple[str, ...] = ()
    # Relative path of an extra output file whose bytes must match between both games.
    artifact: str = ""

    def configuration(self) -> bytes:
        text = CONFIG % (b"true" if self.autosave_on_exit else b"false")
        for line, wanted in self.settings:
            text = text.replace(line, wanted)
        return text


def runs(name: str, *options: str, prints: tuple[str, ...] = ()) -> Case:
    """A start that reaches the editor or a game, and ends by itself."""
    return Case(name, (*QUIET, *options), prints)


def titled(name: str, *options: str, prints: tuple[str, ...] = ()) -> Case:
    """A start that ends at the title screen."""
    return Case(name, (*QUIET, *options), prints, at_title=True)


def fails(name: str, *options: str, prints: str, without: tuple[str, ...] = ()) -> Case:
    """A start that ends before the title screen."""
    return Case(name, options, (prints,), (1,), False, False, without=without)


SEEDED = ("-g", "-G", "5")
HELP = "Command line options:"
CASES = (
    # The first to start, as it takes the timer's shortest interval, a minute.
    Case(
        "timed-autosave",
        SERVE,
        save=False,
        writes=False,
        autosave_on_exit=False,
        ends=autosaved,
        settings=(
            (b"[gui]\n", b"[gui]\nautosave_interval = 1\n"),
            (b"min_active_clients = 1", b"min_active_clients = 0"),
        ),
        autosave=True,
    ),
    replace(fails("help", "-h", prints=HELP), exits=(0,)),
    fails("unknown-option", "-z", prints=HELP),
    fails("missing-value", "-t", prints=HELP),
    fails("extra-argument", "-x", "more", prints=HELP),
    titled(
        "bad-values",
        *("-r", "640x", "-t", "abc", "-G", "5x", "-d", "nosuch=1", "-p", "secret"),
        prints=(
            "Invalid resolution '640x'",
            "Invalid start year: abc",
            "Invalid generation seed: 5x",
            "nosuch",
        ),
    ),
    titled("resolution", "-r", "800x600"),
    runs("seed-after-game", "-t", "1965", *SEEDED),
    runs("seed-before-game", "-G", "5", "-t", NONE, "-g"),
    replace(runs("no-seed", "-G", NONE, "-g"), drawn=True),
    runs("editor", "-e", "-G", "5"),
    runs("editor-then-scenario", "-e", "-g", SCENARIO),
    runs("scenario-then-editor", "-g", SCENARIO, "-e"),
    runs("scenario", "-g", SCENARIO),
    runs("heightmap", "-G", "5", "-g", HEIGHTMAP),
    runs("editor-then-heightmap", "-e", "-G", "5", "-g", HEIGHTMAP),
    runs("heightmap-then-editor", "-G", "5", "-g", HEIGHTMAP, "-e"),
    titled("unknown-kind", "-g", "nosuch.txt"),
    titled("missing-save", "-g", "nosuch.sav"),
    runs("scans-newgrfs", *SEEDED),
    runs("skips-newgrfs", "-Q", *SEEDED),
    runs("disables-newgrfs", "-QQ", *SEEDED),
    titled("known-music", "-M", "NoMusic"),
    titled("unknown-sets", "-I", "nosuch", "-S", "nosuch", "-M", "nosuch"),
    replace(titled("keeps-configuration", "-x"), writes=False),
    # A later option wins over what `-D` sets.
    Case("server-without-its-driver", ("-D", "127.0.0.1", VIDEO), at_title=True),
    *(
        # The original looks for no language pack before it could read the save.
        fails(name, "-q", save, prints="Failed to open savegame", without=without)
        for name, save, without in (
            ("asks-missing-save", "nosuch.sav", ()),
            ("asks-missing-save-without-languages", "nosuch.sav", ("lang/*",)),
            ("asks-broken-save", BROKEN, ()),
        )
    ),
    fails("unknown-blitter", "-b", "nosuch", prints="requested blitter 'nosuch'"),
    fails("unknown-video-driver", "-v", "nosuch", prints="No such video driver"),
    # The control character becomes a question mark, and the byte that is no UTF-8 goes.
    fails(
        "invalid-utf-8",
        *("-v", "no\x07such\udcffdriver"),
        prints="No such video driver: no?suchdriver",
    ),
    fails("unknown-sound-driver", VIDEO, "-s", "nosuch", prints="No such sound driver"),
    fails(
        "unknown-music-driver",
        *(VIDEO, "-snull", "-m", "nosuch"),
        prints="No such music driver",
    ),
    fails(
        "bad-driver-parameter",
        *("-v", "null:ticks=many"),
        prints="Invalid value for driver parameter ticks: many",
    ),
    fails("no-languages", *QUIET, prints="language packs", without=("lang/*",)),
    fails("no-sounds", *QUIET, prints="sounds set", without=("baseset/*.obs",)),
    fails("no-music", *QUIET, prints="music set", without=("baseset/*.obm",)),
    fails(
        "no-graphics",
        *(*QUIET, "-b", "null"),
        prints="Failed to find a graphics set",
        without=files.GRAPHICS_SETS,
    ),
    Case(
        "background-server",
        ("-f", *SERVE),
        ("Forked to background with pid",),
        (0, 0),
        writes=False,
        ends=in_background,
    ),
    Case(
        "background-server-without-log",
        ("-c", f"{Path(CONFIG_FILE).name}/none/own.cfg", "-f", *SERVE),
        ("Forked to background with pid", "Unable to open logfile: Not a directory"),
        (0, 1),
        save=False,
        writes=False,
        ends=in_background,
        prints_together=True,
    ),
    Case("terminated-server", SERVE, writes=False, ends=terminated),
    Case("server-signals", SERVE, exits=(0, *HANDLED), writes=False, ends=handled),
    Case(
        "terminated-server-without-save",
        SERVE,
        save=False,
        writes=False,
        autosave_on_exit=False,
        ends=terminated,
    ),
    Case(
        "server-with-broken-save",
        ("-x", "-D", "127.0.0.1", "-g", BROKEN),
        ("Loading requested map failed; closing server.",),
        save=False,
        writes=False,
    ),
    # Dedicated server signal and buffered stdin quirks, and threaded SDL queue + SIGTERM (#1522).
    Case("server-quit", SERVE, writes=False, ends=quit_by_sigquit),
    Case(
        "server-console",
        SERVE,
        prints=("one",),
        forbids=("two",),
        writes=False,
        ends=console_open,
        stdin_pipe=True,
    ),
    Case(
        "server-console-eof",
        SERVE,
        prints=("one", "two"),
        writes=False,
        ends=console_eof,
        stdin_pipe=True,
    ),
    Case(
        "threaded-window",
        (
            "-x",
            "-vsdl",
            "-snull",
            "-mnull",
            "-b",
            "8bpp-simple",
            "-r",
            "640x480",
            "-d",
            "driver=1",
            "-g",
            SAVE,
        ),
        ("using thread for game-loop",),
        writes=False,
        ends=after_heightmap,
        settings=((b"[misc]\n", b"[misc]\nscreenshot_format = bmp\n"),),
        env={"SDL_VIDEODRIVER": "dummy"},
        contents={
            "work/scripts/game_start.scr": b"pause\nscreenshot heightmap threaded\n"
        },
        artifact=HEIGHTMAP_SHOT,
    ),
)


def scenarios(_soak: bool) -> list[Scenario]:
    # The game after the cases only shows that a start still reaches one.
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1400,
            "map_log2": 6,
            "ticks": 200,
            "land_generator": 0,
            "short_checkpoint": True,
            "prepare_only": True,
            "startup": True,
        }
    ]


def lay_out(case: Case, run: Path, build: Path, binary: Path, game: str) -> None:
    """The case's tree: its files, and what the build brings along beside its binary."""
    save = small_save()
    contents = {
        CONFIG_FILE: case.configuration(),
        f"work/{SAVE}": save,
        f"work/{BROKEN}": save[: len(save) // 2],
        f"work/{SCENARIO}": save,
        f"work/{HEIGHTMAP}": console_commands.heightmap(),
        "work/newgrf/startup.grf": grf([info(GRF_ID)], 2),
        **case.contents,
    }
    files.lay_out(files.Case(case.name, (), contents), run, binary, game)
    files.bring_along(build, run / "bin", case.without)


@dataclass(frozen=True)
class Observation:
    """What one game did in a case."""

    exits: tuple[int, ...]
    stdout: list[str]
    stderr: list[str]
    # What the server in the background printed.
    log: list[str]
    tree: list[str]
    configuration: list[bytes]


# What two runs or two builds do not share, in a line that the game prints.
MASKS = (
    (re.compile(r"^\[[-0-9: ]+\] "), ""),
    (FORKED, "<PID>"),
    (re.compile(r"^(OpenTTD ).*"), r"\1<REVISION>"),
    (re.compile(r"(?<=Starting dedicated server, version ).*"), "<REVISION>"),
)
# The first caller prints this line: the original's thread for HTTP or its main thread,
# whichever is faster.
RACED = "Network revision name: "


def start(case: Case, role: str, run: Path, job: core.Job) -> Observation:
    binary = job.binaries[role]
    typed_role = cast(core.Role, role)
    game = files.personal_name(run, binary, job.timeout, job.env, role=typed_role)
    lay_out(case, run, job.builds[role], binary, game)
    folders = {"HOME": "home", "XDG_DATA_HOME": "data", "XDG_CONFIG_HOME": "config"}
    env = (
        job.env
        | {name: str(run / folder) for name, folder in folders.items()}
        | dict(case.env)
    )
    tree = Tree(run, env, job.timeout, game)
    command = [str(run / "bin/openttd"), *case.options]
    output(tree, "stdout").parent.mkdir()
    if case.ends is in_background:
        command = core.memcheck_command(
            command, output(tree, "stdout").parent, child_reports=True
        )
        exits = str(output(tree, "exits"))
        command = [sys.executable, "-c", ADOPTER, exits, *command]
    with (
        output(tree, "stdout").open("wb") as stdout,
        output(tree, "stderr").open("wb") as stderr,
        core.open_own_game(
            command,
            output(tree, "stdout").parent,
            env,
            stdout.fileno(),
            run / "work",
            role=typed_role,
            stdin=subprocess.PIPE if case.stdin_pipe else subprocess.DEVNULL,
            stderr=stderr.fileno(),
        ) as process,
    ):
        try:
            status = case.ends(tree, process)
        finally:
            process.kill()

    def neutral(text: str) -> str:
        text = text.replace(str(run), "<RUN>")
        text = re.sub(rf"(?<=[/.]){re.escape(game)}(?=/|$)", "openttd", text)
        for pattern, replacement in MASKS:
            text = pattern.sub(replacement, text)
        return text

    def lines(path: Path) -> list[str]:
        if not path.is_file():
            return []
        printed = core.without_reports(path.read_bytes())
        text = printed.decode(errors="surrogateescape")
        return [neutral(line) for line in text.splitlines() if RACED not in line]

    errors = lines(output(tree, "stderr"))
    if case.prints_together:
        errors.sort()
    written = (run / CONFIG_FILE).read_bytes()
    return Observation(
        status,
        lines(output(tree, "stdout")),
        errors,
        lines(run / LOG),
        sorted(
            neutral(str(path.relative_to(run)))
            for path in run.rglob("*")
            if path.relative_to(run).parts[0] != "bin"
        ),
        ini_files.shared(written).splitlines(keepends=True),
    )


def unmet(case: Case, original: Observation) -> list[str]:
    """What the original did not do, though the case is there for it."""
    lines = [*original.stdout, *original.stderr, *original.log]
    problems = [
        f"the original did not print {text!r}"
        for text in case.prints
        if not any(text in line for line in lines)
    ]
    problems += [
        f"the original printed forbidden {text!r}"
        for text in case.forbids
        if any(line == text for line in original.stdout)
    ]
    if case.artifact and case.artifact not in original.tree:
        problems.append(f"the original did not write {case.artifact!r}")
    if (AUTOSAVE in original.tree) != case.autosave:
        problems.append(f"the original's timer saved: {not case.autosave}")
    writes = b"".join(original.configuration) != case.configuration()
    actual = (original.exits, EXIT_SAVE in original.tree, writes)
    if actual != (wanted := (case.exits, case.save, case.writes)):
        problems.append(
            f"the original's exits, exit save and written configuration are {actual}, "
            f"not {wanted}"
        )
    return problems


def seed_of(save: Path) -> str:
    settings = core.rows(core.read_save(save), "PATS")[0]
    return str(settings["game_creation.generation_seed"])


def drawn_world(case: Case, folder: Path, job: core.Job) -> list[str]:
    """What is wrong with the port's world of a seed that it drew.

    Two games draw two seeds, so their exit saves are not compared. The port must draw another
    seed when it starts again, and the original must make the same world from the port's first
    seed, which compares the whole exit save.
    """
    first = folder / "candidate"
    # The games seed `InteractiveRandom` by the second.
    before = int(time.time())
    while int(time.time()) == before:
        time.sleep(0.02)
    start(case, "candidate", folder / "again", job)
    drawn, again = (seed_of(run / EXIT_SAVE) for run in (first, folder / "again"))
    if NONE in (drawn, again) or drawn == again:
        return [f"the port did not draw its seeds, {drawn} and {again}"]
    options = tuple(drawn if option == NONE else option for option in case.options)
    start(replace(case, options=options), "reference", folder / "replay", job)
    saves = {
        "reference": folder / "replay" / EXIT_SAVE,
        "candidate": first / EXIT_SAVE,
    }
    differences = core.compare_pair(saves)
    if not differences:
        return []
    return [f"the exit save of the seed {drawn} differs: {differences[:3]}"]


def run_case(case: Case, folder: Path, job: core.Job) -> tuple[int, list[str]]:
    """Both games on one case: the lines the original printed, and every departure."""
    runs = {role: folder / case.name / role for role in core.ROLES}
    # Both at once where each takes a minute.
    with ThreadPoolExecutor(len(core.ROLES) if case.autosave else 1) as pool:
        reference, candidate = pool.map(
            lambda role: start(case, role, runs[role], job), core.ROLES
        )
    problems = unmet(case, reference)
    problems += [
        f"{what} differs: {core.first_difference(original, port)}"
        for what, original, port in (
            ("exits", [*reference.exits], [*candidate.exits]),
            ("stdout", reference.stdout, candidate.stdout),
            ("stderr", reference.stderr, candidate.stderr),
            ("log", reference.log, candidate.log),
            ("tree", reference.tree, candidate.tree),
            ("configuration", reference.configuration, candidate.configuration),
        )
        if original != port
    ]
    if case.artifact and not problems:
        ref_file, cand_file = (runs[role] / case.artifact for role in core.ROLES)
        if not filecmp.cmp(ref_file, cand_file, shallow=False):
            problems.append(f"artifact {case.artifact} differs")
    if case.autosave and not problems:
        # The clock ends the two games at different ticks, so each save is only read.
        for run in runs.values():
            core.read_save(run / AUTOSAVE)
    if case.drawn and not problems:
        problems = drawn_world(case, folder / case.name, job)
    elif case.save and not problems:
        saves: dict[str, Path] = {role: run / EXIT_SAVE for role, run in runs.items()}
        differences = [
            difference
            for difference in core.compare_pair(saves)
            if not (case.at_title and difference["chunk"] == "VIEW")
        ]
        if differences:
            problems.append(f"the exit save differs: {differences[:3]}")
    lines = len(reference.stdout) + len(reference.stderr) + len(reference.log)
    return lines, [f"{case.name}: {problem}" for problem in problems]


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("startup"):
        return scenario
    folder = job.out / scenario["name"] / "input"
    # A start mostly waits, for the disk and for its next tick.
    with ThreadPoolExecutor() as pool:
        ran = list(pool.map(lambda case: run_case(case, folder, job), CASES))
    result["startup"] = {
        case.name: lines for case, (lines, _) in zip(CASES, ran, strict=True)
    }
    if problems := [problem for _, found in ran for problem in found]:
        raise RuntimeError(f"{NAME}: " + "; ".join(problems))
    return scenario
