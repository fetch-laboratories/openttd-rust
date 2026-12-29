"""One start of both games over a tree of made-up files (#1394), for the scenarios that vary what
the game finds: `base_sets`, `console_commands`, `drivers`, `file_lists`, `ini_files`, `startup`.

Each game gets the tree at its own place, with its own home and a link to its binary. A tree's
entries are created in one order, so the system lists them in one order. `run_case` starts
`openttd` with `-d misc=9` and an option that ends it before a game exists. The debug output names
every search path, tar, member and base set in the order the game meets them, so both games must
print the same lines, leave the same tree and end alike.
"""

import fnmatch
import re
import shutil
from collections.abc import Iterable, Mapping
from dataclasses import dataclass, field
from pathlib import Path

from . import core

HELP = ("-h",)  # Determines the paths, scans for tars and then for base sets.
PATHS_ONLY = ("-q", "")


def member(name: str, contents: bytes = b"") -> bytes:
    """One entry of a tar: the header of a regular file of the `ustar` format, and its contents
    with their padding."""
    header = bytearray(512)
    header[: len(name)] = name.encode()
    header[124:135] = f"{len(contents):011o}".encode()
    header[156:157] = b"0"
    header[257:262] = b"ustar"
    return bytes(header) + contents + bytes(-len(contents) % 512)


@dataclass(frozen=True)
class Case:
    """One start: `{run}` in a value stands for the game's own folder, and `{game}` in the
    name of a file for that of its personal folder."""

    name: str
    # What the original's output must hold, so that a case cannot go blind.
    expects: tuple[str, ...]
    files: Mapping[str, bytes] = field(default_factory=dict)
    env: Mapping[str, str] = field(default_factory=dict)
    args: tuple[str, ...] = ()
    action: tuple[str, ...] = HELP


HOME = {"HOME": "{run}/home"}


def personal_name(
    run: Path,
    binary: Path,
    timeout: int,
    env: dict[str, str],
    *,
    role: core.Role | None = None,
) -> str:
    """The name of the game's personal folder, without its dot. It is a build option, and
    the two builds have different ones; the game itself prints it as a search path."""
    probe = Case("name", (), env=HOME, args=("-c", "{run}/own.cfg"), action=PATHS_ONLY)
    lay_out(probe, run, binary, "")
    for line in start(probe, run, timeout, env, role=role)[1]:
        if match := re.search(r"/home/\.([^/]+)/ added as search path", line):
            if match[1] != "local":
                return match[1]
    raise RuntimeError(f"files: {binary} names no personal folder")


def lay_out(case: Case, run: Path, binary: Path, game: str) -> None:
    """Create the case's tree below `run`, in the order the case lists it."""
    if run.exists():
        shutil.rmtree(run)
    for folder in ("home", "work", "bin"):
        (run / folder).mkdir(parents=True)
    (run / "bin/openttd").symlink_to(binary)
    for name, contents in case.files.items():
        path = run / name.replace("{game}", game)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(contents)


# The graphics sets of a build, for `bring_along`.
GRAPHICS_SETS = ("baseset/*.obg", "baseset/opengfx")


def bring_along(build: Path, folder: Path, without: Iterable[str] = ()) -> None:
    """Link what a build has beside its binary into a binary's folder, but for the files
    that a pattern of `without` matches."""
    for name in ("baseset", "lang"):
        (folder / name).mkdir()
        for path in (build / name).iterdir():
            member = f"{name}/{path.name}"
            if not any(fnmatch.fnmatch(member, pattern) for pattern in without):
                (folder / member).symlink_to(path)


@dataclass(frozen=True)
class Observation:
    """What one game did in a case."""

    exit: int
    lines: list[str]
    tree: list[str]


def start(
    case: Case,
    run: Path,
    timeout: int,
    env: dict[str, str],
    *,
    role: core.Role | None = None,
) -> tuple[int, list[str]]:
    """Start the game in its tree: its exit, and the lines it prints."""
    unset = ("HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME")
    environment = {key: value for key, value in env.items() if key not in unset}
    environment |= {key: value.format(run=run) for key, value in case.env.items()}
    completed = core.run_own_game(
        [
            str(run / "bin/openttd"),
            "-d",
            "misc=9",
            *(arg.format(run=run) for arg in case.args),
            *case.action,
        ],
        run,
        cwd=run / "work",
        env=environment,
        role=role,
        timeout=timeout,
    )
    text = (completed.stderr + completed.stdout).decode(errors="surrogateescape")
    return completed.returncode, text.splitlines()


def observe(
    case: Case, run: Path, binary: Path, timeout: int, env: dict[str, str]
) -> Observation:
    """What the game does in its tree, and the tree it leaves, with the folders and the
    game's personal folder replaced by names."""
    game = personal_name(run, binary, timeout, env)
    lay_out(case, run, binary, game)
    status, lines = start(case, run, timeout, env)
    personal = re.compile(rf"(?<=[/.]){re.escape(game)}(?=/|$)")

    def neutral(text: str) -> str:
        return personal.sub("openttd", text)

    return Observation(
        status,
        [neutral(line.replace(str(run), "<RUN>")) for line in lines],
        sorted(
            neutral(str(path.relative_to(run)))
            for path in run.rglob("*")
            if not path.name.startswith("crash")
        ),
    )


def kept(lines: list[str]) -> list[str]:
    """The lines two builds share, without the time in front of a debug line: all but the
    revision and what a crash writes after the text of the exception."""
    crash = next((i for i, line in enumerate(lines) if "what():" in line), len(lines))
    return [
        re.sub(r"^\[[-0-9: ]+\] ", "", line)
        for line in lines[: crash + 1]
        if not line.startswith("OpenTTD ")
    ]


def run_case(
    case: Case,
    binaries: dict[str, Path],
    folder: Path,
    timeout: int,
    env: dict[str, str],
) -> tuple[int, list[str]]:
    """Both games on one case: the lines of the original, and every departure."""
    seen = {
        role: observe(case, folder / case.name / role, binaries[role], timeout, env)
        for role in core.ROLES
    }
    reference, candidate = seen["reference"], seen["candidate"]
    problems = [
        f"{case.name}: the original did not print {text!r}"
        for text in case.expects
        if not any(text in line for line in reference.lines)
    ]
    if reference.exit != candidate.exit:
        problems.append(f"{case.name}: exits {reference.exit} and {candidate.exit}")
    pairs = (
        ("output", kept(reference.lines), kept(candidate.lines)),
        ("tree", reference.tree, candidate.tree),
    )
    problems += [
        f"{case.name}: {what} differs: {core.first_difference(original, port)}"
        for what, original, port in pairs
        if original != port
    ]
    return len(kept(reference.lines)), problems
