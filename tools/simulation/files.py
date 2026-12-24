"""Search paths, tar scans and directory scans of both games over made-up folders (#1394).

No other scenario varies where the game looks for its files: every run has its own home,
configuration file and binary. Each case here is a small tree that both games get at
their own place, and one start of `openttd` with `-d misc=9` that ends before a game
exists: `-h`, which determines the paths, scans for tars and then for base sets, or
`-q ""`, which only determines the paths. The debug output names every search path, tar,
member and base set in the order the game meets them, so both games must print the same
lines, leave the same tree and end alike. A tree's entries are created in one order, so
the system lists them in one order.

Where `HOME` is empty or unset the original asks the password database, which names the
real home of the user: those cases run `-q ""` with `-c`, so the game neither scans nor
writes there.
"""

import os
import pwd
import re
import shutil
import subprocess
from collections.abc import Mapping
from dataclasses import dataclass, field
from pathlib import Path

from . import core

NAME = "files-search-and-scan"
HELP = ("-h",)
PATHS_ONLY = ("-q", "")


class Scenario(core.Scenario):
    files: bool


class Result(core.Result, total=False):
    """The number of lines each case's original printed."""

    files: dict[str, int]


def member(
    name: str,
    contents: bytes = b"",
    kind: bytes = b"0",
    prefix: str = "",
    link: str = "",
    magic: bytes = b"ustar",
) -> bytes:
    """One entry of a tar: its header, and its contents with their padding."""
    header = bytearray(512)
    header[: len(name)] = name.encode()
    header[124:135] = f"{len(contents):011o}".encode()
    header[156:157] = kind
    header[157 : 157 + len(link)] = link.encode()
    header[257 : 257 + len(magic)] = magic
    header[345 : 345 + len(prefix)] = prefix.encode()
    return bytes(header) + contents + bytes(-len(contents) % 512)


SET = b"[metadata]\nname = %s\nshortname = %s\nversion = 1\npalette = DOS\n"
MEMBERS = b"".join(
    (
        member("Folder/", kind=b"5"),
        member("Folder/Upper.OBG", SET % (b"InTar", b"INTR")),
        member("./dotted/./file.obs", b"[metadata]\n"),
        member("name.obm", b"[metadata]\n", prefix="long/prefix"),
        member("hard", kind=b"1", link="Folder/Upper.OBG"),
        member("soft", kind=b"2", link="Folder/Upper.OBG"),
        bytes(512),
        member("after-zeros.obg", SET % (b"After", b"AFTR")),
        member("folder/upper.obg", b"a second entry of one name"),
        member("old-format.txt", b"text", magic=b""),
        member("broken.obg", magic=b"other"),
        member("never-read.obg"),
    )
)


@dataclass(frozen=True)
class Case:
    """One start: `{run}` in a value stands for the game's own folder."""

    name: str
    # What the original's output must hold, so that a case cannot go blind.
    expects: tuple[str, ...]
    files: Mapping[str, bytes] = field(default_factory=dict)
    links: Mapping[str, str] = field(default_factory=dict)
    env: Mapping[str, str] = field(default_factory=dict)
    args: tuple[str, ...] = ()
    action: tuple[str, ...] = HELP
    cwd: str = "work"


HOME = {"HOME": "{run}/home"}
CONFIG = b"[misc]\n"
CASES = (
    Case(
        "home",
        (
            "<RUN>/home/.local/share/openttd/ added as search path",
            "<RUN>/home/.config/openttd/ found as config directory",
            "<RUN>/home/.local/share/openttd/ found as personal directory",
        ),
        env=HOME,
    ),
    Case(
        "xdg",
        (
            "<RUN>/data/openttd/ added as search path",
            "<RUN>/config/openttd/ found as config directory",
        ),
        env={
            **HOME,
            "XDG_DATA_HOME": "{run}/data",
            "XDG_CONFIG_HOME": "{run}/config",
        },
    ),
    Case(
        "empty-xdg",
        ("<RUN>/home/.config/openttd/ found as config directory",),
        env={**HOME, "XDG_DATA_HOME": "", "XDG_CONFIG_HOME": ""},
    ),
    Case(
        "home-unset",
        ("<PASSWORD HOME>/.openttd/ added as search path",),
        args=("-c", "{run}/openttd.cfg"),
        action=PATHS_ONLY,
    ),
    Case(
        "home-empty",
        ("<PASSWORD HOME>/.openttd/ added as search path",),
        env={"HOME": "", "XDG_DATA_HOME": "{run}/data"},
        args=("-c", "{run}/openttd.cfg"),
        action=PATHS_ONLY,
    ),
    Case(
        "work-is-home",
        ("<RUN>/home/.openttd/ added as search path",),
        files={"home/unscanned.tar": MEMBERS, "home/baseset/unscanned.obg": SET},
        env=HOME,
        cwd="home",
    ),
    Case(
        "config-in-work",
        ("<RUN>/work/ found as config directory",),
        files={
            "work/openttd.cfg": CONFIG,
            "home/.local/share/openttd/openttd.cfg": CONFIG,
        },
        env=HOME,
    ),
    Case(
        "config-in-xdg-data",
        ("<RUN>/home/.local/share/openttd/ found as config directory",),
        files={
            "home/.local/share/openttd/openttd.cfg": CONFIG,
            "home/.openttd/openttd.cfg": CONFIG,
        },
        env=HOME,
    ),
    Case(
        "config-in-home",
        ("<RUN>/home/.openttd/ found as config directory",),
        files={"home/.openttd/openttd.cfg": CONFIG, "bin/openttd.cfg": CONFIG},
        env=HOME,
    ),
    Case(
        "config-in-bin",
        ("<RUN>/bin/ found as config directory",),
        files={"bin/openttd.cfg": CONFIG},
        env=HOME,
    ),
    Case(
        "c-with-folder",
        ("<RUN>/real/ found as config directory",),
        files={"real/openttd.cfg": CONFIG},
        links={"link": "real"},
        env=HOME,
        args=("-c", "{run}/link/../link/other.cfg"),
    ),
    Case(
        "c-without-folder",
        ("<RUN>/work/ found as config directory",),
        env=HOME,
        args=("-c", "own.cfg"),
    ),
    Case(
        "c-missing-folder",
        ("none/deep/ found as config directory",),
        env=HOME,
        args=("-c", "none/./deep/own.cfg"),
    ),
    Case(
        "local-only",
        ("<RUN>/home/.local/share/openttd/ found as personal directory",),
        env=HOME,
        args=("-X",),
    ),
    Case(
        "local-only-with-config",
        ("<RUN>/work/ found as config directory",),
        files={"work/openttd.cfg": CONFIG},
        env=HOME,
        args=("-X",),
    ),
    Case(
        "scan",
        (
            "Found file in tar: folder/upper.obg",
            "Found file in tar: long/prefix/name.obm",
            "Found dir in tar: folder/",
            "Ignoring link in tar: hard -> Folder/Upper.OBG",
            "Ignoring link in tar: soft -> Folder/Upper.OBG",
            "isn't a valid tar-file",
            "with 0 new files",
        ),
        files={
            "work/baseset/loose.obg": SET % (b"Loose", b"LOOS"),
            "work/baseset/UPPER.OBG": SET % (b"Upper", b"UPPR"),
            "work/baseset/one/two/deep.obg": SET % (b"Deep", b"DEEP"),
            "work/baseset/all.tar": MEMBERS,
            "work/baseset/same.TAR": member("a.obg", SET % (b"First", b"FRST")),
            "home/.openttd/baseset/same.TAR": member(
                "a.obg", SET % (b"Second", b"2ND ")
            ),
            "work/data/old.tar": member("old.obg", SET % (b"Old", b"OLD ")),
            "work/gm/music.tar": member("songs.obm", b"[metadata]\n"),
            "work/baseset/truncated.tar": MEMBERS[:700],
            "work/baseset/empty.tar": b"",
            "elsewhere/linked.obg": SET % (b"Linked", b"LINK"),
        },
        links={
            "work/baseset/folder-link": "../../elsewhere",
            "work/baseset/dangling.obg": "missing",
        },
        env=HOME,
    ),
    Case(
        "link-to-itself",
        ("Too many levels of symbolic links",),
        links={"work/baseset/loop.obg": "loop.obg"},
        env=HOME,
    ),
)


def scenarios(_soak: bool) -> list[Scenario]:
    # The game after the cases only shows that a start still reaches one.
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1394,
            "map_log2": 6,
            "ticks": 200,
            "short_checkpoint": True,
            "files": True,
        }
    ]


def lay_out(case: Case, run: Path, binary: Path) -> None:
    """Create the case's tree below `run`, in the order the case lists it."""
    if run.exists():
        shutil.rmtree(run)
    for folder in ("home", "work", "bin"):
        (run / folder).mkdir(parents=True)
    (run / "bin/openttd").symlink_to(binary)
    for name, contents in case.files.items():
        path = run / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(contents)
    for name, target in case.links.items():
        path = run / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.symlink_to(target)


@dataclass(frozen=True)
class Observation:
    """What one game did in a case."""

    exit: int
    lines: list[str]
    tree: list[str]


def observe(
    case: Case, run: Path, binary: Path, timeout: int, env: dict[str, str]
) -> Observation:
    """Start the game in its tree: its exit, its debug lines and base sets, and the tree
    it leaves, with the folders replaced by names."""
    lay_out(case, run, binary)
    unset = ("HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME")
    environment = {key: value for key, value in env.items() if key not in unset}
    environment |= {key: value.format(run=run) for key, value in case.env.items()}
    command = [
        str(run / "bin/openttd"),
        "-d",
        "misc=9",
        *(arg.format(run=run) for arg in case.args),
        *case.action,
    ]
    completed = subprocess.run(
        command,
        cwd=run / case.cwd,
        env=environment,
        capture_output=True,
        timeout=timeout,
        check=False,
    )
    text = (completed.stderr + completed.stdout).decode(errors="surrogateescape")
    text = text.replace(str(run), "<RUN>")
    text = text.replace(pwd.getpwuid(os.getuid()).pw_dir, "<PASSWORD HOME>")
    lines = text.splitlines()
    tree = sorted(
        str(path.relative_to(run))
        for path in run.rglob("*")
        if not path.name.startswith("crash")
    )
    return Observation(completed.returncode, lines, tree)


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


def prepare(
    scenario: Scenario,
    binaries: dict[str, Path],
    _builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: Result,
) -> Scenario:
    if not scenario.get("files"):
        return scenario
    folder = out / scenario["name"] / "input"
    observed: dict[str, int] = {}
    problems: list[str] = []
    for case in CASES:
        observed[case.name], found = run_case(case, binaries, folder, timeout, env)
        problems += found
    result["files"] = observed
    if problems:
        raise RuntimeError("files: " + "; ".join(problems))
    return scenario
