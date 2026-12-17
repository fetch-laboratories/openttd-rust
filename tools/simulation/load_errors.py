"""Corrupt and edited saves through the production load and `LoadCheck` paths (#573).

No other scenario loads a corrupt save through `DoLoad`: every other input is a save
a game wrote. Each stream here is one bundled or pinned regression save, uncompressed,
with one listed mutation, and both games read it in two modes, which take different
paths with different outcomes:

- `LoadCheck`: `openttd -q FILE`. It loads no pool and fixes no pointer; it observes
  the exit status and the rendered error or the printed save information.
- Load: the game starts on the stream (`-g`, the path the console's `load` takes).
  A rejection prints `SaveOrLoad`'s error line, after which the intro game loads the
  unmutated save, placed as the run's `opntitle.dat`, through the same codec. An
  accepted stream is saved by `game_start.scr` straight after the load; that save
  must carry the stream's own state (the date every bundled stream advances by one
  day) and lack what the mutation removed.

The outcome of every stream in each mode is frozen from a run of the original, and
the scenario fails when either game departs from it. The list stays fixed: #890
records that open-ended mutation can reach undefined behaviour in the original.
"""

import shutil
import struct
import subprocess
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path
from typing import cast

from . import core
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
OUTCOMES: dict[str, Outcome] = {}


def uncompressed(path: Path) -> bytes:
    """The save at `path` as an uncompressed OTTN stream."""
    import lzma

    packed = path.read_bytes()
    if packed[:4] == b"OTTX":
        return b"OTTN" + packed[4:8] + lzma.decompress(packed[8:])
    if packed[:4] != b"OTTN":
        raise RuntimeError(f"{path} is neither OTTX nor OTTN")
    return packed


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
    bundled("invalid-array-length", lambda data: duplicate_element(data, "ANIT")),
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


def check_outcome(code: int, stdout: bytes, stderr: str) -> str:
    """`openttd -q`'s outcome: `ok`, the rendered error, or the exit status."""
    if code == 0:
        return "ok"
    lines = stderr.splitlines()
    if code == 1 and "Failed to open savegame" in lines:
        rest = lines[lines.index("Failed to open savegame") + 1 :]
        return f"rejected: {rest[0] if rest else ''}"
    return f"exit {code}"


def load_check(
    stream: Path,
    binary: Path,
    build: Path,
    run_dir: Path,
    timeout: int,
    env: dict[str, str],
) -> tuple[str, bytes]:
    """`openttd -q stream`: its outcome and its output, which both games must share."""
    shutil.rmtree(run_dir, ignore_errors=True)
    run_dir.mkdir(parents=True)
    core.write_config(cast(core.Scenario, {"kind": "save"}), build, run_dir)
    result = subprocess.run(
        [str(binary), "-x", "-c", str(run_dir / "openttd.cfg"), "-q", str(stream)],
        cwd=build,
        env=dict(env, HOME=str(run_dir), XDG_DATA_HOME=str(run_dir / "xdg-data")),
        capture_output=True,
        timeout=timeout,
        check=False,
    )
    stderr = result.stderr.decode(errors="surrogateescape")
    return check_outcome(result.returncode, result.stdout, stderr), result.stdout


def load(
    stream: Path,
    pristine: Path,
    binary: Path,
    build: Path,
    run_dir: Path,
    timeout: int,
    env: dict[str, str],
) -> core.Run:
    """Start a game on `stream`; `game_start.scr` saves what it loaded, and the
    unmutated save is the intro game a rejection falls back to."""
    scenario = cast(
        core.Scenario,
        {"name": NAME, "kind": "save", "ticks": 1, "console": ["save loaded"]},
    )
    core.prepare_run_dir(scenario, build, run_dir)
    (run_dir / "baseset").mkdir()
    shutil.copy2(pristine, run_dir / "baseset/opntitle.dat")
    plan: core.Plan = {
        "dir": run_dir,
        "command": [
            str(binary),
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
            env,
            HOME=str(run_dir),
            XDG_DATA_HOME=str(run_dir / "xdg-data"),
            XDG_CONFIG_HOME=str(run_dir / "xdg-config"),
            XDG_CACHE_HOME=str(run_dir / "xdg-cache"),
        ),
        "build": build,
        "timeout": timeout,
        "isolate": False,
        "instructions": None,
        "native_threads": False,
    }
    return core.read_game(core.execute_game(plan))


def load_outcome(run: core.Run) -> str:
    """The load's outcome: `loaded`, `SaveOrLoad`'s error line, or the exit status."""
    errors = [line for line in run["log"] if "[sl:0]" in line]
    if run["exit"] != 0:
        return f"exit {run['exit']}"
    if errors:
        return "rejected: " + errors[0].split("[sl:0] ", 1)[1]
    return "loaded" if (run["dir"] / "save/loaded.sav").is_file() else "no save"


def codec_lines(run: core.Run) -> list[str]:
    """The codec's chunk and field lines, in order: the reference must print the same."""
    return [line for line in run["log"] if "[sl:" in line]


def prepare(
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: Result,
) -> Scenario:
    if not scenario.get("load_errors"):
        return scenario
    folder = out / scenario["name"] / "input"
    folder.mkdir(parents=True, exist_ok=True)
    observed: dict[str, Outcome] = {}
    problems: list[str] = []
    for stream in STREAMS:
        source = uncompressed(stream.source)
        pristine = folder / f"{stream.source.stem}-{stream.name}-pristine.sav"
        pristine.write_bytes(source)
        mutated = folder / f"{stream.name}.sav"
        mutated.write_bytes(stream.mutate(source))
        outcomes: dict[str, Outcome] = {}
        outputs, lines, runs = {}, {}, {}
        for role in core.ROLES:
            base = folder / role / stream.name
            check, outputs[role] = load_check(
                mutated, binaries[role], builds[role], base / "check", timeout, env
            )
            run = load(
                mutated,
                pristine,
                binaries[role],
                builds[role],
                base / "load",
                timeout,
                env,
            )
            runs[role], lines[role] = run, codec_lines(run)
            outcomes[role] = Outcome(check, load_outcome(run))
        observed[stream.name] = outcomes["reference"]
        if outcomes["candidate"] != outcomes["reference"]:
            problems.append(f"{stream.name}: {outcomes}")
        if outputs["candidate"] != outputs["reference"]:
            problems.append(f"{stream.name}: LoadCheck output differs")
        if lines["candidate"] != lines["reference"]:
            problems.append(f"{stream.name}: codec debug lines differ")
        if OUTCOMES.get(stream.name) != outcomes["reference"]:
            problems.append(
                f"{stream.name}: original outcome {outcomes['reference']} is not the frozen {OUTCOMES.get(stream.name)}"
            )
        if outcomes["reference"].load == "loaded":
            problems += accepted(stream, source, runs)
    result["load_errors"] = {name: [o.check, o.load] for name, o in observed.items()}
    if problems:
        raise RuntimeError("load errors: " + "; ".join(problems))
    return scenario


def accepted(stream: Stream, source: bytes, runs: dict[str, core.Run]) -> list[str]:
    """An accepted load's save: equal between the games, with the stream's own date and
    without what the mutation removed."""
    saves = {role: run["dir"] / "save/loaded.sav" for role, run in runs.items()}
    problems = []
    differences = core.compare_saves(
        saves["reference"], saves["candidate"], NAME, 10, core.empty_stats()
    )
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
