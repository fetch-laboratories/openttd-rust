"""Corrupt and edited saves through the production load and `LoadCheck` paths (#573).

No other scenario loads a corrupt save through `DoLoad`: every other input is a save
a game wrote. Each stream here is one bundled or pinned regression save, uncompressed,
with one listed mutation, and both games read it in two modes, which take different
paths with different outcomes:

- `LoadCheck`: `openttd -q FILE`. It loads no pool and fixes no pointer; it observes
  the exit status and the rendered error or the printed save information.
- Load: the game starts on the stream (`-g`, the path the console's `load` takes).
  A rejection prints `SaveOrLoad`'s error line, after which the intro game loads the
  unmutated save, placed as the run's `opntitle.dat`, through the same codec; the
  game's exit save is that recovered world, compared between the games. An
  accepted stream is saved by `game_start.scr` straight after the load; that save
  must carry the stream's own state (the date every bundled stream advances by one
  day) and lack what the mutation removed.

The outcome of every stream in each mode is frozen from a run of the original, and
the scenario fails when either game departs from it. The list stays fixed: #890
records that open-ended mutation can reach undefined behaviour in the original.
"""

import re
import shutil
import struct
import subprocess
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Any, cast

from . import core, savegame
from .savegame import (
    FILE_STRING,
    FILE_STRUCT,
    HAS_LENGTH,
    Field,
    Reader,
    iter_chunks,
    parse_save,
    read_value,
    rows,
    without_glog,
)
from .savegame import gamma as encode_gamma

NAME = "saveload-load-errors"
BUNDLED = core.ROOT / "migration/saves/padhattan-ridge-2000.sav"
REGRESSION = core.ROOT / "regression/stationlist/test.sav"


class Scenario(core.Scenario):
    load_errors: bool


class Result(core.Result, total=False):
    """Each stream's outcome in the original: `LoadCheck`'s, then the load's."""

    load_errors: dict[str, list[str]]


@dataclass(frozen=True)
class Outcome:
    """A stream's frozen outcome: `LoadCheck`'s, then the load's."""

    check: str
    load: str


# From a run of the original (14ec60f248). `ok` is an accepted `LoadCheck`, `loaded` an
# accepted load; a rejection names the error the game printed.
# The rendered error type of a failed load, with its colour codes.
LOAD_FAILED = "\ue04eGame load failed...\ue055"
OUTCOMES: dict[str, Outcome] = {
    "truncated": Outcome(
        "rejected: Broken savegame - Unexpected end of chunk",
        "rejected: " + LOAD_FAILED + "Broken savegame - Unexpected end of chunk",
    ),
    "unknown-chunk": Outcome(
        "rejected: Broken savegame - Unknown chunk type",
        "rejected: " + LOAD_FAILED + "Broken savegame - Unknown chunk type",
    ),
    "invalid-chunk-type": Outcome(
        "rejected: Broken savegame - Invalid chunk type",
        "rejected: " + LOAD_FAILED + "Broken savegame - Invalid chunk type",
    ),
    "table-without-header": Outcome(
        "assertion expect_table_header",
        "assertion expect_table_header",
    ),
    "invalid-chunk-size": Outcome(
        "rejected: Broken savegame - Invalid chunk size iterating array - expected to be at position 197140, actually at 197139",
        "rejected: "
        + LOAD_FAILED
        + "Broken savegame - Invalid chunk size iterating array - expected to be at position 197140, actually at 197139",
    ),
    "riff-size": Outcome(
        "rejected: Broken savegame - Invalid chunk size in RIFF in DATE - expected 30, got 29",
        "rejected: "
        + LOAD_FAILED
        + "Broken savegame - Invalid chunk size in RIFF in DATE - expected 30, got 29",
    ),
    "field-type": Outcome(
        "rejected: Broken savegame - Field type is different than expected",
        "rejected: "
        + LOAD_FAILED
        + "Broken savegame - Field type is different than expected",
    ),
    "invalid-reference": Outcome(
        "ok",
        "rejected: " + LOAD_FAILED + "Broken savegame - Referencing invalid Town",
    ),
    "list-length": Outcome(
        "rejected: Broken savegame - List exceeds storage size",
        "rejected: " + LOAD_FAILED + "Broken savegame - List exceeds storage size",
    ),
    "array-length": Outcome(
        "ok",
        "rejected: "
        + LOAD_FAILED
        + "Broken savegame - Fixed-length array is of wrong length",
    ),
    "renamed-field": Outcome(
        "ok",
        "loaded",
    ),
    "renamed-struct": Outcome(
        "ok",
        "loaded",
    ),
    "duplicate-chunk": Outcome(
        "ok",
        "loaded",
    ),
    "string-vector": Outcome(
        "ok",
        "loaded",
    ),
    "trailing-bytes": Outcome(
        "ok",
        "loaded",
    ),
    "invalid-array-length": Outcome(
        "rejected: Broken savegame - Unknown chunk type",
        "rejected: " + LOAD_FAILED + "Broken savegame - Invalid array length",
    ),
    "game-strings": Outcome(
        "ok",
        "rejected: " + LOAD_FAILED + "(undefined string)",
    ),
    "repeated-element": Outcome(
        "ok",
        "rejected: " + LOAD_FAILED + "Broken savegame - Too many ANIT entries",
    ),
}


def uncompressed(path: Path) -> bytes:
    """The save at `path` as an uncompressed OTTN stream without its optional GLOG
    history, which only the candidate would extend with a revision event."""
    return without_glog(savegame.uncompressed(path.read_bytes()), path.name)


@dataclass(frozen=True)
class ChunkLayout:
    """Byte offsets of one chunk: its ID, type byte, table header and elements."""

    start: int
    end: int
    mode: int
    header: tuple[int, int] | None  # The header's bytes, after its length gamma.
    fields: list[Field] | None
    elements: list[tuple[int, int, int]]  # (length gamma, body start, body end)


def layout(data: bytes, cid: str) -> ChunkLayout:
    """The first chunk `cid` of `data`."""
    for found, chunk in iter_chunks(data):
        if found != cid:
            continue
        start, end = chunk["span"]
        mode = data[start + 4]
        reader = Reader(data, start + 5, end)
        header = None
        elements = []
        if mode & 0x0F in (1, 2, 3, 4):
            if mode & 0x0F in (3, 4):
                length = reader.gamma() - 1
                header = (reader.pos, reader.pos + length)
                reader.pos += length
            while True:
                at = reader.pos
                length = reader.gamma()
                if length == 0:
                    break
                elements.append((at, reader.pos, reader.pos + length - 1))
                reader.pos += length - 1
        return ChunkLayout(start, end, mode, header, chunk["header"], elements)
    raise RuntimeError(f"no {cid} chunk")


def header_key(data: bytes, cid: str, key: str) -> int:
    """The offset of the type byte of top-level header field `key` in chunk `cid`."""
    chunk = layout(data, cid)
    assert chunk.header is not None
    reader = Reader(data, *chunk.header)
    while True:
        at = reader.pos
        kind = reader.byte()
        if kind == 0:
            break
        if reader.take(reader.gamma()) == key.encode():
            return at
    raise RuntimeError(f"no {cid} field {key}")


def field_span(data: bytes, cid: str, element: int, path: str) -> tuple[int, int]:
    """Offsets of `path` in element `element` of table chunk `cid`: its value, or for a
    struct, list or array its length gamma."""
    chunk = layout(data, cid)
    assert chunk.fields is not None
    _, body, end = chunk.elements[element]
    reader = Reader(data, body, end)
    if chunk.mode & 0x0F == 4:  # CH_SPARSE_TABLE: the index precedes the body.
        reader.gamma()
    spans: dict[str, tuple[int, int]] = {}
    walk(reader, chunk.fields, "", spans)
    return spans[path]


def walk(
    reader: Reader, fields: list[Field], prefix: str, out: dict[str, tuple[int, int]]
) -> None:
    """Record each field's span, as `read_object` reads the element."""
    for field in fields:
        path, kind = prefix + field["key"], field["type"]
        at = reader.pos
        if kind & 0x0F == FILE_STRUCT:
            count = reader.gamma()
            out[path] = (at, reader.pos)
            for index in range(count):
                walk(reader, field["fields"], f"{path}[{index}]/", out)
        elif kind & 0x0F == FILE_STRING or not kind & HAS_LENGTH:
            read_value(reader, kind)
            out[path] = (at, reader.pos)
        else:
            count = reader.gamma()
            out[path] = (at, reader.pos)
            for _ in range(count):
                read_value(reader, kind)


def replace(data: bytes, span: tuple[int, int], value: bytes) -> bytes:
    return data[: span[0]] + value + data[span[1] :]


def advance_date(data: bytes) -> bytes:
    """The bundled save one calendar day later: its own state, which an accepted load
    keeps and the unmutated save lacks."""
    span = field_span(data, "DATE", 0, "date")
    (date,) = struct.unpack(">i", data[span[0] : span[1]])
    return replace(data, span, struct.pack(">i", date + 1))


def rename(data: bytes, cid: str, key: str, renamed: str) -> bytes:
    """Rename a header field to a key of the same length that no table knows."""
    assert len(renamed) == len(key)
    at = header_key(data, cid, key)
    name = data.index(key.encode(), at)
    return replace(data, (name, name + len(key)), renamed.encode())


def set_type(data: bytes, cid: str, key: str, kind: int) -> bytes:
    """Give a header field another file type."""
    at = header_key(data, cid, key)
    return replace(data, (at, at + 1), bytes([kind]))


def set_gamma(data: bytes, span: tuple[int, int], value: int) -> bytes:
    return replace(data, span, encode_gamma(value))


def grow_element(data: bytes, cid: str, element: int) -> bytes:
    """One byte more in an element than its handler reads."""
    at, body, end = layout(data, cid).elements[element]
    return (
        data[:at] + encode_gamma(end - body + 2) + data[body:end] + b"\0" + data[end:]
    )


def grow_riff(data: bytes, cid: str) -> bytes:
    """One byte more in a RIFF chunk than its handler reads."""
    chunk = layout(data, cid)
    length = chunk.end - chunk.start - 8 + 1
    head = bytes([chunk.mode & 0x0F | (length >> 24) << 4]) + (
        length & 0xFFFFFF
    ).to_bytes(3, "big")
    return (
        data[: chunk.start + 4] + head + data[chunk.start + 8 : chunk.end] + b"\0"
    ) + data[chunk.end :]


def end_index(data: bytes, cid: str) -> bytes:
    """A sparse chunk whose first element index reads as `SlIterateArray`'s end, -1, so the
    handler stops before the array's terminator."""
    at, body, end = layout(data, cid).elements[0]
    index = Reader(data, body, end)
    index.gamma()
    element = b"\xf0\xff\xff\xff\xff" + data[index.pos : end]
    return data[:at] + encode_gamma(len(element) + 1) + element + data[end:]


def duplicate_element(data: bytes, cid: str) -> bytes:
    """A single-element chunk with its element twice."""
    at, _, end = layout(data, cid).elements[0]
    return data[:end] + data[at:end] + data[end:]


def chunk_mode(data: bytes, cid: str, mode: int) -> bytes:
    start = layout(data, cid).start
    return data[: start + 4] + bytes([mode]) + data[start + 5 :]


def empty_table(data: bytes, cid: str) -> bytes:
    """A table chunk whose data starts with the array terminator, not its header."""
    chunk = layout(data, cid)
    return data[: chunk.start + 5] + b"\0" + data[chunk.end :]


def rename_chunk(data: bytes, cid: str, renamed: str) -> bytes:
    start = layout(data, cid).start
    return data[:start] + renamed.encode() + data[start + 4 :]


def truncate_in(data: bytes, cid: str) -> bytes:
    chunk = layout(data, cid)
    return data[: (chunk.start + chunk.end) // 2]


def duplicate_chunk(data: bytes, cid: str) -> bytes:
    chunk = layout(data, cid)
    return data[: chunk.end] + data[chunk.start : chunk.end] + data[chunk.end :]


def string_vector_keys(data: bytes) -> bytes:
    """A save of `SLV_COMPANY_ALLOW_LIST`, whose company has two client keys in a vector of
    strings: a last field of `PLYR`'s header and element, in place of the struct list."""
    # These fields had another type at that version; no table knows the new names.
    for cid, key, renamed in (
        ("VEHS", b"path", b"patx"),
        ("BKOR", b"orders", b"ordexs"),
    ):
        header = layout(data, cid).header
        assert header is not None
        size = encode_gamma(len(key))
        fields = data[slice(*header)].replace(size + key, size + renamed)
        data = replace(data, header, fields)
    data = rename(data, "PLYR", "allow_list", "allow_lisx")
    chunk = layout(data, "PLYR")
    assert chunk.header is not None
    begin, end = chunk.header
    reader = Reader(data, begin, end)
    while data[reader.pos] != 0:
        reader.byte()
        reader.take(reader.gamma())
    key = b"allow_list"
    field = bytes([FILE_STRING | HAS_LENGTH]) + encode_gamma(len(key)) + key
    header = data[begin : reader.pos] + field + data[reader.pos : end]
    _, body, last = chunk.elements[0]
    keys = b"".join(encode_gamma(len(text)) + text for text in (b"beta", b"alpha"))
    element = data[body:last] + encode_gamma(2) + keys
    return (
        data[:4]
        + struct.pack(">H", 335)
        + data[6 : chunk.start + 5]
        + encode_gamma(len(header) + 1)
        + header
        + encode_gamma(len(element) + 1)
        + element
        + data[last:]
    )


def break_game_string(data: bytes) -> bytes:
    """A game string whose command has a number without its colon, a fatal error."""
    chunk = layout(data, "GSTR")
    strings = data[chunk.start : chunk.end]
    assert strings.count(b"{COMPANY}") == 1
    broken = strings.replace(b"{COMPANY}", b"{9COMPAN}")
    return replace(data, (chunk.start, chunk.end), broken)


@dataclass(frozen=True)
class Stream:
    """One listed mutation of one input."""

    name: str
    source: Path
    mutate: Callable[[bytes], bytes]
    # For an accepted load: a decoded value the loaded game must no longer hold,
    # as (chunk, element, path).
    lost: tuple[str, int, str] | None = None


def bundled(
    name: str,
    mutate: Callable[[bytes], bytes],
    lost: tuple[str, int, str] | None = None,
) -> Stream:
    """A mutation of the bundled save, on top of its advanced date."""
    return Stream(name, BUNDLED, lambda data: mutate(advance_date(data)), lost)


STREAMS = (
    bundled("truncated", lambda data: truncate_in(data, "VEHS")),
    bundled("unknown-chunk", lambda data: rename_chunk(data, "SIGN", "SIGX")),
    bundled("invalid-chunk-type", lambda data: chunk_mode(data, "SIGN", 5)),
    bundled("table-without-header", lambda data: empty_table(data, "SIGN")),
    bundled("invalid-array-length", lambda data: end_index(data, "VEHS")),
    # A single-element chunk checks its own count before the codec's array end.
    bundled("repeated-element", lambda data: duplicate_element(data, "ANIT")),
    bundled("invalid-chunk-size", lambda data: grow_element(data, "DATE", 0)),
    Stream("riff-size", REGRESSION, lambda data: grow_riff(data, "DATE")),
    # SLE_FILE_I32 to SLE_FILE_U32.
    bundled("field-type", lambda data: set_type(data, "DATE", "date", 0x06)),
    bundled(
        "invalid-reference",
        lambda data: replace(
            data, field_span(data, "DEPT", 0, "town"), struct.pack(">I", 0x7FFF)
        ),
    ),
    bundled(
        "list-length",
        lambda data: set_gamma(data, field_span(data, "PLYR", 0, "settings"), 2),
    ),
    bundled(
        "array-length",
        lambda data: set_gamma(data, field_span(data, "CITY", 0, "ratings"), 14),
    ),
    bundled(
        "renamed-field",
        lambda data: rename(data, "PLYR", "money", "monez"),
        lost=("PLYR", 0, "money"),
    ),
    bundled(
        "renamed-struct",
        lambda data: rename(data, "PLYR", "cur_economy", "cur_ecxnomy"),
        lost=("PLYR", 0, "cur_economy[0]/income"),
    ),
    bundled("duplicate-chunk", lambda data: duplicate_chunk(data, "ANIT")),
    # `SlVector` reserves a vector of strings (#1473).
    bundled("string-vector", string_vector_keys),
    # The game script's string no longer compiles, which ends the load without `SlError`.
    bundled("game-strings", break_game_string),
    bundled("trailing-bytes", lambda data: data + b"trailing"),
)


def scenarios(soak: bool) -> list[Scenario]:
    return [
        Scenario(
            name=NAME,
            kind="save",
            load_errors=True,
            save=str(BUNDLED),
            ticks=74 if soak else 1,
            short_checkpoint=True,
        )
    ]


def crash(run_dir: Path) -> str | None:
    """The kind of a crash the game logged in `run_dir`. A failed assertion's file, line
    and predicate text differ between the original and a Rust site, so it is named by the
    last name in its predicate."""
    for log in sorted(run_dir.glob("crash*.json.log")):
        for line in log.read_text(errors="surrogateescape").splitlines():
            if '"reason": "Assertion failed at line' in line:
                # The predicate's last name: `!_sl.expect_table_header` in the original,
                # `!shared(|s| s.expect_table_header)` at the Rust site.
                return "assertion " + re.findall(r"\w+", line.split(": ", 2)[2])[-1]
            if '"reason":' in line:
                return "crash"
    return None


def check_outcome(run_dir: Path, code: int, stderr: str) -> str:
    """`openttd -q`'s outcome: `ok`, the rendered error, a crash, or the exit status."""
    if (kind := crash(run_dir)) is not None:
        return kind
    if code == 0:
        return "ok"
    lines = stderr.splitlines()
    if code == 1 and "Failed to open savegame" in lines:
        rest = lines[lines.index("Failed to open savegame") + 1 :]
        return f"rejected: {rest[0] if rest else ''}"
    return f"exit {code}"


@dataclass(frozen=True)
class Game:
    """One role's game: its binary and build, the per-game limit and environment."""

    binary: Path
    build: Path
    timeout: int
    env: dict[str, str]


def load_check(game: Game, stream: Path, run_dir: Path) -> tuple[str, bytes]:
    """`openttd -q stream`: its outcome and its output, which both games must share."""
    shutil.rmtree(run_dir, ignore_errors=True)
    run_dir.mkdir(parents=True)
    core.write_config(cast(core.Scenario, {"kind": "save"}), game.build, run_dir)
    result = subprocess.run(
        [str(game.binary), "-x", "-c", str(run_dir / "openttd.cfg"), "-q", str(stream)],
        cwd=game.build,
        env=dict(game.env, HOME=str(run_dir), XDG_DATA_HOME=str(run_dir / "xdg-data")),
        capture_output=True,
        timeout=game.timeout,
        check=False,
    )
    stderr = result.stderr.decode(errors="surrogateescape")
    outcome = check_outcome(run_dir, result.returncode, stderr)
    # A crash's output holds its own addresses and paths.
    return outcome, b"" if outcome.startswith(("assertion", "crash")) else result.stdout


def pair(job: core.Job) -> dict[str, Game]:
    """Each role's game of `job`."""
    return {
        role: Game(job.binaries[role], job.builds[role], job.timeout, job.env)
        for role in core.ROLES
    }


def load(
    game: Game,
    stream: Path,
    pristine: Path,
    run_dir: Path,
    changes: Mapping[str, Any] | None = None,
) -> core.Run:
    """Start a game on `stream`; `game_start.scr` saves what it loaded, and the
    unmutated save is the intro game a rejection falls back to. `changes` replaces keys of
    the scenario."""
    scenario = cast(
        core.Scenario,
        {"name": NAME, "kind": "save", "ticks": 1, "console": ["save loaded"]}
        | dict(changes or {}),
    )
    core.prepare_run_dir(scenario, game.build, run_dir)
    (run_dir / "baseset").mkdir()
    shutil.copy2(pristine, run_dir / "baseset/opntitle.dat")
    plan: core.Plan = {
        "dir": run_dir,
        "command": [
            str(game.binary),
            "-x",
            "-c",
            str(run_dir / "openttd.cfg"),
            "-g",
            str(stream),
            "-snull",
            "-mnull",
            "-vnull:ticks=1",
            "-d",
            "sl=2",
        ],
        "env": dict(
            game.env,
            HOME=str(run_dir),
            XDG_DATA_HOME=str(run_dir / "xdg-data"),
            XDG_CONFIG_HOME=str(run_dir / "xdg-config"),
            XDG_CACHE_HOME=str(run_dir / "xdg-cache"),
        ),
        "build": game.build,
        "timeout": game.timeout,
        "isolate": False,
        "instructions": None,
        # The launcher forbids threads unless the scenario asks for them.
        "native_threads": scenario.get("native_threads", False),
    }
    return core.read_game(core.execute_game(plan))


def load_outcome(run: core.Run) -> str:
    """The load's outcome: `loaded`, the codec's error lines (`SaveOrLoad`'s last), or the
    exit status. An error of the recovery is one more line than the frozen outcome."""
    errors = [line for line in run["log"] if "[sl:0]" in line]
    if (kind := crash(run["dir"])) is not None:
        return kind
    if run["exit"] != 0:
        return f"exit {run['exit']}"
    if errors:
        return "rejected: " + " / ".join(line.split("[sl:0] ", 1)[1] for line in errors)
    return "loaded" if (run["dir"] / "save/loaded.sav").is_file() else "no save"


def recovered(run: core.Run, pristine: bytes) -> bool:
    """After the rejection, the intro game loads the unmutated save through the same
    codec: every chunk in order. The frozen outcome holds every error line, so that a
    further error of the recovery is a departure from it."""
    lines = codec_lines(run)
    error = max(i for i, line in enumerate(lines) if "[sl:0]" in line)
    after = lines[error + 1 :]
    loaded = [
        line.split("Loading chunk ", 1)[1] for line in after if "Loading chunk " in line
    ]
    order = [cid for cid, _ in iter_chunks(pristine)]
    return loaded == order


def recovered_world(
    stream: Stream, source: bytes, runs: dict[str, core.Run]
) -> list[str]:
    """The world the recovery load left, saved on exit in the same process: equal between
    the games, and the unmutated save's (its date, not the stream's)."""
    saves = {role: run["dir"] / "save/autosave/exit.sav" for role, run in runs.items()}
    if not all(save.is_file() for save in saves.values()):
        return [f"{stream.name}: no exit save after the recovery"]
    problems = []
    differences = core.compare_pair(saves)
    if differences:
        problems.append(f"{stream.name}: recovered worlds differ: {differences}")
    recovered, pristine = (
        parse_save(saves["candidate"].read_bytes()),
        parse_save(source),
    )
    # A save from before table chunks keeps DATE as RIFF bytes, which decode to no rows.
    if pristine["DATE"]["header"] is not None and (
        rows(recovered, "DATE")[0]["date"] != rows(pristine, "DATE")[0]["date"]
    ):
        problems.append(
            f"{stream.name}: the recovered world is not the unmutated save's"
        )
    return problems


def codec_lines(run: core.Run) -> list[str]:
    """The codec's chunk and field lines, in order: the reference must print the same."""
    return [line for line in run["log"] if "[sl:" in line]


def run_stream(
    stream: Stream,
    games: Mapping[str, Game],
    folder: Path,
    frozen: Mapping[str, Outcome] = OUTCOMES,
) -> tuple[Outcome, list[str]]:
    """Both games on one stream: the original's outcome, and every departure."""
    source = uncompressed(stream.source)
    pristine = folder / f"{stream.source.stem}-{stream.name}-pristine.sav"
    pristine.write_bytes(source)
    mutated = folder / f"{stream.name}.sav"
    mutated.write_bytes(stream.mutate(source))
    outcomes, outputs, lines, runs = {}, {}, {}, {}
    for role, game in games.items():
        base = folder / role / stream.name
        check, outputs[role] = load_check(game, mutated, base / "check")
        runs[role] = load(game, mutated, pristine, base / "load")
        lines[role] = codec_lines(runs[role])
        outcomes[role] = Outcome(check, load_outcome(runs[role]))
    original = outcomes["reference"]
    problems = []
    if outcomes["candidate"] != original:
        problems.append(f"{stream.name}: {outcomes}")
    if outputs["candidate"] != outputs["reference"]:
        problems.append(f"{stream.name}: LoadCheck output differs")
    if lines["candidate"] != lines["reference"]:
        problems.append(f"{stream.name}: codec debug lines differ")
    if frozen.get(stream.name) != original:
        problems.append(
            f"{stream.name}: original outcome {original} is not the frozen {frozen.get(stream.name)}"
        )
    if outcomes["candidate"].load != original.load:
        return original, problems  # The games left no two saves to compare.
    if original.load == "loaded":
        problems += accepted(stream, source, runs)
    elif original.load.startswith("rejected"):
        problems += [
            f"{stream.name}: {role} did not recover with the unmutated save"
            for role, run in runs.items()
            if not recovered(run, source)
        ]
        problems += recovered_world(stream, source, runs)
    return original, problems


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("load_errors"):
        return scenario
    folder = job.out / scenario["name"] / "input"
    folder.mkdir(parents=True, exist_ok=True)
    games = pair(job)
    observed: dict[str, list[str]] = {}
    problems: list[str] = []
    for stream in STREAMS:
        original, found = run_stream(stream, games, folder)
        observed[stream.name] = [original.check, original.load]
        problems += found
    result["load_errors"] = observed
    if problems:
        raise RuntimeError("load errors: " + "; ".join(problems))
    # The ordinary run loads the unmutated bundled save without its GLOG history.
    ordinary = folder / "ordinary.sav"
    ordinary.write_bytes(uncompressed(BUNDLED))
    return {**scenario, "save": str(ordinary)}


def accepted(stream: Stream, source: bytes, runs: dict[str, core.Run]) -> list[str]:
    """An accepted load's save: equal between the games, with the stream's own date and
    without what the mutation removed."""
    saves = {role: run["dir"] / "save/loaded.sav" for role, run in runs.items()}
    problems = []
    differences = core.compare_pair(saves)
    if differences:
        problems.append(f"{stream.name}: loaded saves differ: {differences}")
    pristine = parse_save(source)
    loaded = parse_save(saves["candidate"].read_bytes())
    if rows(loaded, "DATE")[0]["date"] != rows(pristine, "DATE")[0]["date"] + 1:
        problems.append(f"{stream.name}: the loaded game is not the stream's")
    if stream.lost is not None:
        cid, element, path = stream.lost
        if rows(loaded, cid)[element].get(path) == rows(pristine, cid)[element][path]:
            problems.append(f"{stream.name}: {cid} {path} survived its rename")
    return problems
