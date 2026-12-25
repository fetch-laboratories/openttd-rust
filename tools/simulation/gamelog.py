"""The gamelog of a written log that holds every change type, printed and saved (#1398).

The logs of the committed and pinned saves hold only a new game's changes, and most
scenarios cut the chunk. So the two inputs here are such saves with their `GLOG` replaced
by a written one: a table save, and a version 194 save, whose changes end with a marker. Both
games load it, print it with the `gamelog` command, log a changed setting, print it again
and save it. A small stream for each format the chunk ever had, and for each check of a
type, goes through `openttd -q`, which rejects a chunk whose length does not fit.

The original adds a revision to the log when the last one is not its own. So the last
written revision is neither build's, and only the added one differs between the builds.
"""

import hashlib
import struct
from pathlib import Path
from typing import NamedTuple, cast

from . import core, legacy_saves, load_errors, savegame
from .newgrf_loading import grf, info
from .savegame import FILE_STRING, FILE_STRUCT, HAS_LENGTH, gamma

TABLE, LEGACY = "gamelog-table", "legacy-title-194-gamelog"
CURRENT = 362
CONSOLE_LOG = "gamelog.log"
END = "---- gamelog end ----"

START, LOAD, GRF, CHEAT, SETTING, GRFBUG, EMERGENCY = range(7)
Value = int | bytes


class Change(NamedTuple):
    """A change: its type, the order of `STRUCTS`, and its members in the order saved."""

    kind: str
    values: tuple[Value, ...]


class Action(NamedTuple):
    at: int
    tick: int
    changes: list[Change]


U8, I32, U16, U32, U64, BOOL = 2, 5, 4, 6, 8, 1
STRING, STRUCT, MD5 = (
    FILE_STRING | HAS_LENGTH,
    FILE_STRUCT | HAS_LENGTH,
    U8 | HAS_LENGTH,
)
# Each struct of a change, in the order of the change types, with its members.
STRUCTS: dict[str, list[tuple[int, str]]] = {
    "mode": [(U8, "mode"), (U8, "landscape")],
    "revision": [(STRING, "text"), (U32, "newgrf"), (U16, "slver"), (U8, "modified")],
    "oldver": [(U32, "type"), (U32, "version")],
    "setting": [(STRING, "name"), (I32, "oldval"), (I32, "newval")],
    "grfadd": [(U32, "grfid"), (MD5, "md5sum")],
    "grfrem": [(U32, "grfid")],
    "grfcompat": [(U32, "grfid"), (MD5, "md5sum")],
    "grfparam": [(U32, "grfid")],
    "grfmove": [(U32, "grfid"), (I32, "offset")],
    "grfbug": [(U64, "data"), (U32, "grfid"), (U8, "bug")],
    "emergency": [(BOOL, "is_emergency_save")],
}
KINDS = list(STRUCTS)

# Two files in the run folder. The log names the first by its checksum and the second by
# its ID alone; no file has the other IDs.
FILES = {name: grf([info(name)], 1) for name in (b"GLG1", b"GLG2")}
EXACT, ID_ONLY, UNKNOWN, NEVER = (
    int.from_bytes(name, "little") for name in (*FILES, b"GLG3", b"GLG4")
)
CHECKSUM = hashlib.md5(FILES[b"GLG1"], usedforsecurity=False).digest()
OTHER = bytes(range(16))


def change(kind: str, *values: Value) -> Change:
    return Change(kind, values)


LOG = [
    Action(
        START,
        0,
        [
            change("revision", b"written-1", 0x1F080001, 300, 0),
            change("mode", 1, 0),
            change("grfadd", EXACT, CHECKSUM),
            change("grfadd", ID_ONLY, OTHER),
            change("grfadd", UNKNOWN, OTHER),
        ],
    ),
    Action(
        LOAD,
        7,
        [
            change("revision", "écrit-2".encode(), 0x10000002, 65535, 1),
            change("oldver", 3, 0x040102),
            change("oldver", 4, 0),
            change("oldver", 0, 0),
            change("oldver", 1, 0),
            change("oldver", 1, 0x01234567),
            change("oldver", 2, 0),
            change("oldver", 2, 0x89ABCDEF),
            change("grfrem", UNKNOWN),
            change("grfcompat", ID_ONLY, bytes(16)),
            change("grfcompat", NEVER, OTHER),
            change("grfrem", 1),
        ],
    ),
    Action(
        GRF,
        65535,
        [
            change("grfadd", UNKNOWN, OTHER),
            change("grfadd", UNKNOWN, OTHER),
            change("grfparam", EXACT),
            change("grfparam", 1),
            change("grfmove", EXACT, 2),
            change("grfmove", ID_ONLY, -1),
            change("grfmove", 1, 0),
            change("grfrem", EXACT),
            change("grfrem", EXACT),
        ],
    ),
    Action(CHEAT, 8, [change("mode", 0, 3)]),
    Action(
        SETTING,
        9,
        [
            change("setting", b"vehicle.road_side", 0, -5),
            change("setting", "é \U0001f600".encode(), 1, 2),
            change("setting", b"bad \xff byte", -(2**31), 2**31 - 1),
        ],
    ),
    Action(
        GRFBUG,
        10,
        [change("grfbug", 0xABCDEF0123, ID_ONLY, 0), change("grfbug", 0, EXACT, 0)],
    ),
    Action(EMERGENCY, 11, [change("emergency", 1)]),
    Action(LOAD, 12, [change("revision", b"written-3", 0x1F000003, 1, 2)]),
]

# What the original prints for each of the log's branches.
PRINTED = [
    *(
        f"Tick {action.tick}: {text}"
        for action, text in zip(
            LOG,
            (
                "new game started",
                "game loaded",
                "GRF config changed",
                "cheat was used",
                "settings changed",
                "GRF bug triggered",
                "emergency savegame",
                "game loaded",
            ),
            strict=True,
        )
    ),
    "savegame version 300, not modified, _openttd_newgrf_version = 0x1f080001",
    "Revision text changed to écrit-2, savegame version 65535, maybe modified",
    "savegame version 1, modified",
    "OTTD savegame without gamelog: version 1025, 2",
    "TTO savegame",
    "TTD savegame",
    "TTDP savegame, old format, TTDP version 1.2.3.17767",
    "TTDP savegame, new format, TTDP version 137.10.11.52719",
    "(md5sum matches)",
    "(matches GRFID only)",
    ", unknown GRF",
    "Missing NewGRF: ",
    "Removed NewGRF: ",
    "Compatible NewGRF loaded: ",
    "GrfID was already added!",
    "GrfID was never added!",
    "GRF parameter changed: ",
    "moved 2 places down",
    "moved 1 places up",
    "Setting changed: é \U0001f600 : 1 -> 2",
    "internal ID 0xABCDEF0123",
    "New game mode: 0 landscape: 3",
]
SETTING_LINE = "Setting changed: difficulty.infinite_money : 0 -> 1"

BROKEN = "rejected: Broken savegame - "


def value(kind: int, member: Value, version: int, length: int | None = None) -> bytes:
    """A member's bytes in a save of `version`."""
    if isinstance(member, bytes):
        if length is not None:
            member = member.ljust(length, b"\0")
        # Fixed arrays carry their length from 293 on; strings always do.
        counted = version >= 293 or (kind == STRING and length is None)
        return (gamma(len(member)) if counted else b"") + member
    return struct.pack(savegame.FILE_TYPES[kind][0], member)


def record(item: Change, version: int) -> bytes:
    if item.kind == "emergency" and version < 294:
        return b""
    body = b""
    for (kind, _), member in zip(STRUCTS[item.kind], item.values, strict=True):
        # The revision is an array of 15 bytes before 314.
        array = item.kind == "revision" and kind == STRING and version < 314
        body += value(kind, member, version, 15 if array else None)
    return body


def changes_bytes(changes: list[Change], version: int) -> bytes:
    body = gamma(len(changes)) if version >= 294 else b""
    for item in changes:
        body += bytes([KINDS.index(item.kind)])
        for kind in KINDS:
            present = kind == item.kind
            # From 293 on, whether each struct follows.
            if version >= 293:
                body += bytes([present])
            if present:
                body += record(item, version)
    return body if version >= 294 else body + b"\xff"


def header(version: int) -> bytes:
    def fields(entries: list[tuple[int, str]]) -> bytes:
        return (
            b"".join(
                bytes([kind]) + gamma(len(key)) + key.encode() for kind, key in entries
            )
            + b"\0"
        )

    text = STRING if version >= 314 else MD5
    result = fields(
        [(U8, "at"), (U64 if version >= 300 else U16, "tick"), (STRUCT, "action")]
    )
    result += fields([(U8, "ct"), *((STRUCT, kind) for kind in KINDS)])
    for kind, members in STRUCTS.items():
        result += fields(
            [
                (
                    text if (kind, key) == ("revision", "text") else member,
                    key if kind == "emergency" else f"{kind}.{key}",
                )
                for member, key in members
            ]
        )
    return result


def elements(bodies: list[bytes]) -> bytes:
    return b"".join(gamma(len(body) + 1) + body for body in bodies) + b"\0"


def riff(body: bytes) -> bytes:
    return b"GLOG\0" + len(body).to_bytes(3, "big") + body


def chunk(log: list[Action], version: int) -> bytes:
    """The `GLOG` chunk of a save of `version`."""
    bodies = [
        bytes([at])
        + (struct.pack(">Q", tick) if version >= 300 else struct.pack(">H", tick))
        + changes_bytes(changes, version)
        for at, tick, changes in log
    ]
    if version < 294:
        return riff(b"".join(bodies) + b"\xff")
    if version == 294:
        return b"GLOG\1" + elements(bodies)
    return b"GLOG\3" + elements([header(version), *bodies])


def with_log(data: bytes) -> bytes:
    """`data` with its game log replaced by `LOG`."""
    begin, end = savegame.parse_save(data)["GLOG"]["span"]
    return data[:begin] + chunk(LOG, int.from_bytes(data[4:6], "big")) + data[end:]


def streams() -> dict[str, tuple[int, bytes, str]]:
    """Each stream's version, `GLOG` chunk and outcome in the original."""
    formats = (98, 292, 293, 294, 295, 299, 300, 313, 314, CURRENT)
    end = bytes([len(KINDS)])
    counted = b"\0" * 3 + gamma(1) + end
    action, changed = (
        f"{BROKEN}Invalid gamelog {kind} type" for kind in ("action", "change")
    )
    return {
        **{f"format-{v}": (v, chunk(LOG, v), "ok") for v in formats},
        "action-type": (98, riff(b"\7\xff"), action),
        "change-type": (98, riff(b"\1\0\0" + end), changed),
        "counted-change-type": (294, b"GLOG\1" + elements([counted]), action),
        # The table's action type is not checked.
        "table-action-type": (CURRENT, chunk([Action(0x42, 0, [])], CURRENT), "ok"),
    }


class Scenario(core.Scenario):
    gamelog: bool


def scenarios(soak: bool) -> list[Scenario]:
    del soak
    return [
        Scenario(
            name=name,
            kind="save",
            gamelog=True,
            # Written by `prepare`.
            save="",
            console=["exec gamelog.scr"],
            ticks=1,
            short_checkpoint=True,
        )
        for name in (TABLE, LEGACY)
    ]


def check_streams(
    binaries: dict[str, Path],
    builds: dict[str, Path],
    folder: Path,
    timeout: int,
    env: dict[str, str],
) -> dict[str, str]:
    """`openttd -q` of every stream: both games give the expected outcome and output."""
    observed = {}
    folder.mkdir(parents=True, exist_ok=True)
    for name, (version, glog, expected) in streams().items():
        path = folder / f"{name}.sav"
        path.write_bytes(b"OTTN" + struct.pack(">HH", version, 0) + glog + bytes(4))
        found = {
            role: load_errors.load_check(
                load_errors.Game(binaries[role], builds[role], timeout, env),
                path,
                folder / role / name,
            )
            for role in core.ROLES
        }
        reference, candidate = (found[role] for role in core.ROLES)
        if reference != candidate or reference[0] != expected:
            raise RuntimeError(f"gamelog stream {name}: {found}, not {expected}")
        observed[name] = expected
    return observed


def prepare(
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: core.Result,
) -> Scenario:
    folder = out / scenario["name"] / "input"
    if scenario["name"] == LEGACY:
        source = legacy_saves.by_name()["legacy-title-194"]
        data = legacy_saves.materialize(source, folder).read_bytes()
    else:
        core.findings(result)["gamelog_streams"] = check_streams(
            binaries, builds, folder / "streams", timeout, env
        )
        committed = core.ROOT / "migration/saves/padhattan-ridge-2000.sav"
        data = savegame.uncompressed(committed.read_bytes())
    path = folder / "gamelog.sav"
    path.write_bytes(with_log(data))
    return cast(Scenario, {**scenario, "save": str(path)})


def install(scenario: Scenario, run_dir: Path) -> None:
    del scenario
    (run_dir / "newgrf").mkdir()
    for name, data in FILES.items():
        (run_dir / "newgrf" / f"{name.decode()}.grf").write_bytes(data)
    (run_dir / "gamelog.scr").write_text(
        f'script "{run_dir / CONSOLE_LOG}"\n'
        "gamelog\nsetting difficulty.infinite_money 1\ngamelog\nscript\n"
    )


def printed(run_dir: Path) -> list[list[str]]:
    """The lines of each printed log, with the revision a build added blanked."""
    path = run_dir / CONSOLE_LOG
    lines = path.read_text().splitlines() if path.is_file() else []
    logs: list[list[str]] = []
    inside = False
    for line in lines:
        if line == "---- gamelog start ----":
            logs.append([])
            inside = True
        elif inside:
            # The end marker is kept, so a log without one differs.
            logs[-1].append(line)
            inside = line != END
    written = sum(1 + len(action.changes) for action in LOG)
    revision = "Revision text changed to "
    return [
        log[:written]
        + [revision if line.startswith(revision) else line for line in log[written:]]
        for log in logs
    ]


def own_problems(run_dir: Path) -> list[str]:
    """What one game lacks: without it, equal logs would prove little."""
    logs = printed(run_dir)
    if len(logs) != 2:
        return [f"printed {len(logs)} logs"]
    if any(log[-1:] != [END] for log in logs):
        return ["printed a log without its end"]
    text = "\n".join(logs[0])
    problems = [f"did not print {part!r}" for part in PRINTED if part not in text]
    if SETTING_LINE in text or SETTING_LINE not in logs[1]:
        problems.append("did not log the changed setting")
    return problems


def saved_log(run_dir: Path) -> list[core.Row]:
    """The written actions' rows in the exit save, whose revisions both builds keep."""
    rows = savegame.rows(run_dir / "save/autosave/exit.sav", "GLOG")
    return [rows[index] for index in range(len(LOG))]


def check(
    scenario: Scenario, run: core.Run, mode: str, role: str, result: core.Result
) -> None:
    """Both games' printed logs and the written actions' rows; the harness compares the
    whole saves, where it masks every revision."""
    del scenario
    run_dir = run["dir"]
    problems = own_problems(run_dir)
    result["problems"] += [f"{mode}: {role} {problem}" for problem in problems]
    if role != "candidate" or problems:
        return
    reference = run_dir.parent / "reference"
    expected, actual = printed(reference), printed(run_dir)
    if expected != actual:
        lines = [[line for log in logs for line in log] for logs in (expected, actual)]
        difference = core.first_difference(*lines)
        result["problems"].append(f"{mode}: printed gamelogs differ: {difference}")
    if saved_log(reference) != saved_log(run_dir):
        result["problems"].append(f"{mode}: saved gamelogs differ")
