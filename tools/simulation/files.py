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

import fnmatch
import os
import re
import shutil
from collections.abc import Iterable, Mapping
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


# Where a tar header holds the fields the cases vary.
FIELDS = {"kind": 156, "link": 157, "magic": 257, "prefix": 345}


def member(name: str, contents: bytes = b"", **fields: bytes) -> bytes:
    """One entry of a tar: its header, and its contents with their padding. It is a
    regular file of the `ustar` format where `fields` does not say otherwise."""
    header = bytearray(512)
    header[: len(name)] = name.encode()
    header[124:135] = f"{len(contents):011o}".encode()
    for field_name, value in {"kind": b"0", "magic": b"ustar", **fields}.items():
        start = FIELDS[field_name]
        header[start : start + len(value)] = value
    return bytes(header) + contents + bytes(-len(contents) % 512)


SET = b"[metadata]\nname = %s\nshortname = %s\nversion = 1\npalette = DOS\n"
MEMBERS = b"".join(
    (
        member("Folder/", kind=b"5"),
        member("Folder/Upper.OBG", SET % (b"InTar", b"INTR")),
        member("./dotted/./file.obs", b"[metadata]\n"),
        member("name.obm", b"[metadata]\n", prefix=b"long/prefix"),
        member("hard", kind=b"1", link=b"Folder/Upper.OBG"),
        member("soft", kind=b"2", link=b"Folder/Upper.OBG"),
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
    """One start: `{run}` in a value stands for the game's own folder, and `{game}` in the
    name of a file for that of its personal folder."""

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
            "home/.local/share/{game}/openttd.cfg": CONFIG,
        },
        env=HOME,
    ),
    Case(
        "config-in-xdg-data",
        ("<RUN>/home/.local/share/openttd/ found as config directory",),
        files={
            "home/.local/share/{game}/openttd.cfg": CONFIG,
            "home/.{game}/openttd.cfg": CONFIG,
        },
        env=HOME,
    ),
    Case(
        "config-in-home",
        ("<RUN>/home/.openttd/ found as config directory",),
        files={"home/.{game}/openttd.cfg": CONFIG, "bin/openttd.cfg": CONFIG},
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
            "home/.{game}/baseset/same.TAR": member(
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
            "land_generator": 1,
            "ticks": 200,
            "short_checkpoint": True,
            "prepare_only": True,
            "files": True,
        }
    ]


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
    for name, target in case.links.items():
        path = run / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.symlink_to(target)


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


def linked_runtime(build: Path, folder: Path) -> Path:
    """A folder with links to all that a game needs of a build when it runs."""
    folder.mkdir(parents=True)
    for name in core.RUNTIME_DIRECTORIES:
        if (build / name).is_dir():
            (folder / name).symlink_to(build / name)
    return folder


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
        cwd=run / case.cwd,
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
    import pwd  # Unix only: Windows imports this module and never runs these cases

    game = personal_name(run, binary, timeout, env)
    lay_out(case, run, binary, game)
    status, lines = start(case, run, timeout, env)
    home = pwd.getpwuid(os.getuid()).pw_dir
    personal = re.compile(rf"(?<=[/.]){re.escape(game)}(?=/|$)")

    def neutral(text: str) -> str:
        return personal.sub("openttd", text)

    return Observation(
        status,
        [
            neutral(line.replace(str(run), "<RUN>").replace(home, "<PASSWORD HOME>"))
            for line in lines
        ],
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


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("files"):
        return scenario
    folder = job.out / scenario["name"] / "input"
    observed: dict[str, int] = {}
    problems: list[str] = []
    for case in CASES:
        observed[case.name], found = run_case(
            case, job.binaries, folder, job.timeout, job.env
        )
        problems += found
    result["files"] = observed
    if problems:
        raise RuntimeError("files: " + "; ".join(problems))
    return scenario
