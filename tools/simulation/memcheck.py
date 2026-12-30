"""Games of the ordinary candidate under Valgrind's memcheck: `simulate --memcheck`.

Memcheck sees what the sanitized games do not (#1533): a read of memory that
nothing has written, and accesses inside libraries that are not instrumented.
`candidate_alone` runs the games; every report fails its scenario.
"""

import re
import shutil
from collections.abc import Iterable, Iterator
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
# What the original does too, by scenario: the exact text of the report or warning, and why.
# `--memcheck` has no original to ask. Anything else still fails, and so does a record whose
# text did not occur.
WARNING = "snapshots: candidate logged 'warning: {} cache mismatch: {}'"
ORIGINAL: dict[str, dict[str, str]] = {
    "ownership-dispatch": {
        WARNING.format("infrastructure", "company 1"): "ChangeTileOwner_Station"
        " (src/station_cmd.cpp) leaves the old owner its count of airports",
    },
    "saveload-load-errors": {
        "Memcheck InvalidRead in openttd_kernels::saveload::save_load_ref, saving"
        f" VehsChunkHandler of crashed saveload-load-errors/input/{role}/"
        "table-without-header/load: Invalid read of size 4, Address 0x31 is not"
        " stack'd, malloc'd or (recently) free'd": "CrashLog::WriteSavegame"
        " (src/crashlog.cpp) saves a world whose load crashed, and ReferenceToInt"
        " (src/saveload/saveload.cpp) follows a reference that is still an index"
        for role in ("reference", "candidate")
    },
    "water-commands": {
        WARNING.format("infrastructure", "company 1"): "the scenario lays canals and"
        " clears land behind the game, which CheckCaches (src/cachecheck.cpp) finds",
        **{
            WARNING.format("town", f"town {town}"): "the scenario clears houses behind"
            " the game, which CheckCaches (src/cachecheck.cpp) finds"
            for town in (3, 11, 20)
        },
    },
}
CRASH_SAVE = "openttd_kernels::crashlog::write_savegame"
CHUNK = re.compile(r"\w+ChunkHandler")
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


def crash_save(error: str) -> str:
    """The chunk that a crash's emergency save wrote at the error, or "" for any other
    error. Such a save meets a half-loaded world."""
    calls = [field(frame, "fn") for frame in FRAME.findall(error)]
    if CRASH_SAVE not in calls:
        return ""
    found = (CHUNK.search(call) for call in calls[: calls.index(CRASH_SAVE)])
    return next((chunk[0] for chunk in found if chunk), "no chunk")


def reports(folder: Path, launched: Iterable[Path] = ()) -> Iterator[tuple[str, str]]:
    """Each report under `folder`: its kind and site, and its text. A game that
    was stopped leaves its file open, so this reads whole errors, not a tree. A
    game whose folder holds no file did not run under Valgrind: that is a report
    too, or its silence would read as clean (#1568). So is each folder of `launched`
    games without a folder of reports: nothing put Valgrind before its game (#1656)."""
    for game_folder in sorted(launched):
        if not (game_folder / REPORTS).is_dir():
            where = game_folder.relative_to(folder)
            yield f"launched without Valgrind: {where}", str(game_folder)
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
            place = site(error, game)
            # `ORIGINAL` may hold a report of this kind, so it names all that tells it from
            # another: the game, the chunk, and the size and address of the access (#1656).
            if crash := crash_save(error):
                where = path.parents[1].relative_to(folder)
                place += f", saving {crash} of crashed {where}: "
                place += f"{field(error, 'what')}, {field(error, 'auxwhat')}"
            yield f"Memcheck {kind} in {place}", error
