"""The console's lists of saves, scenarios and heightmaps over a made-up folder (#1394).

Every other scenario names the file it loads. Here both games start once in the same tree of
empty or tiny files, whose times the scenario sets, and run the same console commands from
`autoexec.scr`: they list, browse and remove files. The console's log and the files left at the
end must match. A second start asks `-q` about a save that has a title.

Two files that are equal to the sort keep the order the C++ library leaves them in, which shows
when a command removes one by its number.
"""

import os
import subprocess
from collections.abc import Mapping
from dataclasses import dataclass, field
from pathlib import Path

from . import core, files

NAME = "file-lists"
LOG = "console.log"
SAVE = "work/save"
SCENARIO = "work/scenario"
HEIGHTMAP = "work/scenario/heightmap"

# Nanoseconds since 1970: a moment of 2001, and the units the times differ in.
WHEN = 1_000_000_000 * 10**9
MILLISECOND = 10**6
HOUR = 3600 * 10**9


class Scenario(core.Scenario):
    file_lists: bool


class Result(core.Result, total=False):
    """The number of lines the original logged and printed."""

    file_lists: dict[str, int]


@dataclass(frozen=True)
class Tree:
    """Files by name, created in this order, and the times of those that have their own."""

    files: Mapping[str, bytes]
    times: Mapping[str, int] = field(default_factory=dict)


# Enough files of one time and one title that the sort does more than insert them.
EQUAL = tuple(f"{SAVE}/equal/{name}.sav" for name in "qwertyuiopasdfghjklzxcvb")

TREE = Tree(
    files={
        f"{SAVE}/old.sav": b"",
        f"{SAVE}/new.SAV": b"",
        f"{SAVE}/plain.sav": b"",
        f"{SAVE}/number 10.sav": b"",
        f"{SAVE}/number 9.sav": b"",
        f"{SAVE}/titled.sav": b"",
        f"{SAVE}/titled.sav.title": b"My title",
        # 79 bytes, and a character of two that the 80th byte cuts.
        f"{SAVE}/long.sav": b"",
        f"{SAVE}/long.sav.title": b"L" * 79 + "\u00e9 and more".encode(),
        f"{SAVE}/invalid.sav": b"",
        f"{SAVE}/invalid.sav.title": b"in\xffvalid\n",
        f"{SAVE}/untitled.sav": b"",
        f"{SAVE}/untitled.sav.title": b"",
        # The two within one millisecond, whose titles decide.
        f"{SAVE}/within b.sav": b"",
        f"{SAVE}/within a.sav": b"",
        f"{SAVE}/within c.sav": b"",
        # Too short to have a name, and no save at all.
        f"{SAVE}/short.ss1": b"short",
        f"{SAVE}/short.SV2": b"short",
        f"{SAVE}/scenario.scn": b"",
        f"{SAVE}/none": b"",
        f"{SAVE}/dotted.d/none": b"",
        f"{SAVE}/.hidden/a.sav": b"",
        f"{SAVE}/.{{game}}/a.sav": b"",
        f"{SAVE}/sub/deep/a.sav": b"",
        f"{SAVE}/sub/in sub.sav": b"",
        **dict.fromkeys(EQUAL, b""),
        **{f"{name}.title": b"Equal" for name in EQUAL},
        f"{SCENARIO}/loose old.scn": b"",
        f"{SCENARIO}/loose new.scn": b"",
        f"{SCENARIO}/nested/deeper/nested.scn": b"",
        f"{SCENARIO}/patch.sv0": b"short",
        f"{SCENARIO}/preset.ss0": b"short",
        f"{SCENARIO}/pack.tar": b"".join(
            (
                files.member("pack/Tarred.scn"),
                # The 80 bytes the game reads go on into the padding.
                files.member("pack/tarred.scn.title", b"Title in a tar"),
                files.member("pack/picture.png"),
            )
        ),
        "home/.{game}/scenario/personal.scn": b"",
        f"{HEIGHTMAP}/loose.PNG": b"",
        f"{HEIGHTMAP}/loose.bmp": b"",
        f"{HEIGHTMAP}/loose.bmp.title": b"Mountains",
        f"{HEIGHTMAP}/nested/loose.png": b"",
        f"{HEIGHTMAP}/pictures.tar": files.member("pictures/tarred.png"),
    },
    times={
        f"{SAVE}/old.sav": WHEN - HOUR,
        f"{SAVE}/new.SAV": WHEN + HOUR,
        f"{SAVE}/number 10.sav": WHEN - 2 * HOUR,
        f"{SAVE}/number 9.sav": WHEN - 2 * HOUR,
        f"{SAVE}/within a.sav": WHEN - 3 * HOUR + MILLISECOND // 10,
        f"{SAVE}/within b.sav": WHEN - 3 * HOUR + MILLISECOND * 9 // 10,
        f"{SAVE}/within c.sav": WHEN - 3 * HOUR + MILLISECOND * 11 // 10,
        f"{SCENARIO}/loose old.scn": WHEN - HOUR,
        f"{SCENARIO}/loose new.scn": WHEN + HOUR,
        f"{HEIGHTMAP}/loose.bmp": WHEN - HOUR,
    },
)

COMMANDS = (
    "pwd",
    "ls",
    "list_scenarios",
    "list_heightmaps",
    # By title, by name without `.sav`, and what names no save.
    'rm "My title"',
    "rm plain",
    "rm 999",
    "rm -1",
    "rm 1x",
    "rm sub",
    "ls",
    # A file, a folder, one that is not there, and up again.
    "cd old.sav",
    "cd nowhere",
    "cd sub",
    "pwd",
    "ls",
    "cd deep",
    "pwd",
    "cd ..",
    "cd 0",
    "pwd",
    # Equal files: which one a number names is the order the sort leaves.
    "cd equal",
    "ls",
    "rm 3",
    "rm 11",
    "rm 20",
    "ls",
    # The other lists have paths of their own.
    "list_scenarios",
    "cd ..",
    "cd ..",
    "pwd",
)

EXPECTED = (
    "0) .. (Parent directory)",
    "My title",
    # The game drops the half of a character, and shows a line feed as `?`.
    ") " + "L" * 79,
    "invalid?",
    "untitled.sav",
    ".openttd/ (Directory)",
    "(broken) Unable to read file",
    "Title in a tar",
    "nested.scn",
    "personal.scn",
    "tarred.png",
    "3) Mountains",
    "'999' could not be found.",
    "'sub' is not a savegame.",
    "old.sav: Not a directory.",
    "nowhere: No such file or directory.",
    "<RUN>/work/save/sub/deep/",
    "24) Equal",
)

QUERIED = files.Case(
    "query",
    ("Name:         A title for -q",),
    {
        "work/save/asked.sav": (
            core.ROOT / "migration/saves/padhattan-ridge-1996.sav"
        ).read_bytes(),
        "work/save/asked.sav.title": b"A title for -q",
    },
    env=files.HOME,
    action=("-q", "asked.sav"),
)


def scenarios(_soak: bool) -> list[Scenario]:
    # The game after the lists only shows that a start still reaches one.
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1394,
            "map_log2": 6,
            "ticks": 200,
            "land_generator": 0,
            "short_checkpoint": True,
            "file_lists": True,
        }
    ]


def list_files(role: str, folder: Path, job: core.Job) -> files.Observation:
    """Run the commands in a tree of the game's own: its exit, what its console logged and
    the tree it leaves, in which its folders have the same names for both games."""
    run = folder / "commands" / role
    build = job.builds[role]
    game = files.personal_name(run, job.binaries[role], job.timeout, job.env)
    script = "\n".join((f"script {LOG}", *COMMANDS, "script", "")).encode()
    contents = {**TREE.files, "work/scripts/autoexec.scr": script}
    files.lay_out(files.Case(NAME, (), contents), run, job.binaries[role], game)
    # Beside the game's binary it looks for what a build brings along.
    for name in ("baseset", "lang"):
        (run / "bin" / name).symlink_to(build / name)
    for name in contents:
        time = TREE.times.get(name, WHEN)
        os.utime(run / name.replace("{game}", game), ns=(time, time))
    completed = subprocess.run(
        [
            str(run / "bin/openttd"),
            *("-snull", "-mnull", "-vnull:ticks=1"),
        ],
        cwd=run / "work",
        env=job.env
        | {
            "HOME": str(run / "home"),
            "XDG_DATA_HOME": str(run / "data"),
            "XDG_CONFIG_HOME": str(run / "config"),
        },
        capture_output=True,
        timeout=job.timeout,
        check=False,
    )
    log = run / "work" / LOG
    if not log.is_file():
        error = completed.stderr.decode(errors="replace")[-2000:]
        raise RuntimeError(f"{NAME}: {role} logged nothing: {error}")

    def neutral(text: str) -> str:
        return text.replace(str(run), "<RUN>").replace(f".{game}/", ".openttd/")

    return files.Observation(
        completed.returncode,
        neutral(log.read_text(encoding="utf-8")).splitlines(),
        sorted(
            neutral(str(path.relative_to(run)))
            for path in (run / "work").rglob("*")
            if path.is_file()
        ),
    )


def problems_of(
    reference: files.Observation, candidate: files.Observation
) -> list[str]:
    """What the original's log lacks, and every departure of the candidate."""
    problems = [
        f"the original did not log {text!r}"
        for text in EXPECTED
        if not any(text in line for line in reference.lines)
    ]
    left = sum(name in reference.tree for name in EQUAL)
    if left != len(EQUAL) - 3:
        problems.append(f"the original left {left} of {len(EQUAL)} equal files")
    if reference.exit or candidate.exit:
        problems.append(f"exits {reference.exit} and {candidate.exit}")
    problems += [
        f"{what} differs: {core.first_difference(original, port)}"
        for what, original, port in (
            ("log", reference.lines, candidate.lines),
            ("tree", reference.tree, candidate.tree),
        )
        if original != port
    ]
    return problems


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("file_lists"):
        return scenario
    folder = job.out / scenario["name"] / "input"
    reference, candidate = (list_files(role, folder, job) for role in core.ROLES)
    problems = problems_of(reference, candidate)
    asked, found = files.run_case(QUERIED, job.binaries, folder, job.timeout, job.env)
    problems += found
    result["file_lists"] = {"commands": len(reference.lines), "query": asked}
    if problems:
        raise RuntimeError(f"{NAME}: " + "; ".join(problems))
    return scenario
