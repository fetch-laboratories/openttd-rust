"""Games of the ordinary candidate under Valgrind's memcheck: `simulate --memcheck`.

Memcheck sees what the sanitized games do not (#1533): a read of memory that
nothing has written, and accesses inside libraries that are not instrumented.
`candidate_alone` runs the games; every report fails its scenario.
"""

import re
import shutil
from collections.abc import Iterator
from html import unescape
from pathlib import Path

# Each game's reports, in its folder; a forked process writes its own file.
REPORTS = "memcheck"
OPTIONS = (
    "--command-line-only=yes",
    "--tool=memcheck",
    "--quiet",
    "--error-limit=no",
    "--num-callers=30",
    "--xml=yes",
)
ERROR = re.compile(r"<error>.*?</error>", re.S)
FRAME = re.compile(r"<frame>(.*?)</frame>", re.S)
RUST_HASH = re.compile(r"::h[0-9a-f]{16}$")


def installed() -> bool:
    return shutil.which("valgrind") is not None


def command(run_dir: Path, *, child_reports: bool = False) -> list[str]:
    """What the launch of the game in `run_dir` begins with."""
    folder = run_dir / REPORTS
    folder.mkdir(parents=True, exist_ok=True)
    child_silent = "no" if child_reports else "yes"
    return [
        "valgrind",
        *OPTIONS,
        f"--child-silent-after-fork={child_silent}",
        f"--xml-file={folder / 'report.%p.xml'}",
    ]


def field(text: str, name: str) -> str:
    found = re.search(rf"<{name}>(.*?)</{name}>", text, re.S)
    return unescape(found[1]) if found else ""


def site(error: str, game: str) -> str:
    """The first frame in the game itself, or else the first of all."""
    frames = FRAME.findall(error.split("</stack>")[0])
    own = [frame for frame in frames if Path(field(frame, "obj")).name == game]
    frame = (own or frames or [""])[0]
    place = RUST_HASH.sub("", field(frame, "fn")) or "?"
    line = field(frame, "line")
    return f"{place} ({field(frame, 'file')}:{line})" if line else place


def reports(folder: Path) -> Iterator[tuple[str, str]]:
    """Each report under `folder`: its kind and site, and its text. A game that
    was stopped leaves its file open, so this reads whole errors, not a tree. A
    game whose folder holds no file did not run under Valgrind: that is a report
    too, or its silence would read as clean (#1568)."""
    for games in sorted(folder.rglob(REPORTS)):
        if games.is_dir() and not any(games.glob("report.*.xml")):
            where = games.parent.relative_to(folder)
            yield f"Memcheck wrote no report for {where}", str(games)
    for path in sorted(folder.rglob(f"{REPORTS}/report.*.xml")):
        text = path.read_text(errors="replace")
        # `vargv` before it names Valgrind itself.
        game = Path(field(field(text, "argv"), "exe")).name
        for error in ERROR.findall(text):
            kind = field(error, "kind")
            # The game leaves memory to the system at its exit, as the original does.
            # Valgrind 3.22 lists it with `--xml=yes` whatever `--leak-check` says.
            if kind.startswith("Leak_"):
                continue
            yield f"Memcheck {kind} in {site(error, game)}", error
