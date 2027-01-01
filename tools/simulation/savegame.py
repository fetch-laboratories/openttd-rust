"""Save codec, input patches and semantic comparison."""

import fnmatch
import hashlib
import lzma
import re
import struct
import zlib
from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any, NotRequired, TypedDict, cast

from .models import Difference, Stats, empty_stats

MASKS = {
    ("DATE", "id"): "random savegame id generated for every new game",
    ("GLOG", "action/revision/revision.text"): "build revision string of each binary",
    (
        "GLOG",
        "action/revision/revision.modified",
    ): "whether each build tree was modified",
    (
        "GLOG",
        "action/revision/revision.newgrf",
    ): "OpenTTD version each build reports to NewGRFs (from its git revision)",
    # BaseConsist::round_trip_time has no initializer (base_consist.h:43), so a
    # vehicle built in a reused pool slot saves stale heap bytes until its first
    # measured round trip; the reference differs from itself here (#83).
    ("VEHS", "*/common/round_trip_time"): "uninitialized in the original",
}


class Corrupt(Exception):
    pass


class Field(TypedDict):
    """One table header entry; struct fields carry their own sub-header."""

    type: int
    key: str
    fields: NotRequired[list["Field"]]


Buffer = bytes | bytearray


class Chunk(TypedDict):
    kind: int
    elements: list[tuple[int, Buffer]]
    header: list[Field] | None
    raw: NotRequired[Buffer]
    span: tuple[int, int]
    noncanonical: int


Chunks = dict[str, Chunk]
# Decoded field values by path; each value's type follows the save's header.
Row = dict[str, Any]


class Reader:
    def __init__(self, data: Buffer, pos: int = 0, end: int | None = None) -> None:
        self.data, self.pos, self.end = data, pos, len(data) if end is None else end
        # Gammas whose bytes are not SlWriteSimpleGamma's minimal form for their value.
        self.noncanonical = 0

    def take(self, count: int) -> Buffer:
        if self.pos + count > self.end:
            raise Corrupt("read past end")
        value = self.data[self.pos : self.pos + count]
        self.pos += count
        return value

    def byte(self) -> int:
        return self.take(1)[0]

    def gamma(self) -> int:
        """Saveload SlReadSimpleGamma: 1 to 5 bytes, big endian, prefix coded."""
        start = self.pos
        first = self.byte()
        if first < 0x80:
            value = first
        elif first < 0xC0:
            value = ((first & 0x3F) << 8) | self.byte()
        elif first < 0xE0:
            value = ((first & 0x1F) << 16) | int.from_bytes(self.take(2), "big")
        elif first < 0xF0:
            value = ((first & 0x0F) << 24) | int.from_bytes(self.take(3), "big")
        elif first < 0xF8:
            value = int.from_bytes(self.take(4), "big")
        else:
            raise Corrupt("invalid gamma")
        self.noncanonical += self.data[start : self.pos] != gamma(value)
        return value


# SLE_FILE_* types: (struct format, size); 10 is STRING, 11 is STRUCT.
FILE_TYPES: dict[int, tuple[str, int]] = {
    1: (">b", 1),
    2: (">B", 1),
    3: (">h", 2),
    4: (">H", 2),
    5: (">i", 4),
    6: (">I", 4),
    7: (">q", 8),
    8: (">Q", 8),
    9: (">H", 2),
}
FILE_STRING, FILE_STRUCT, HAS_LENGTH = 10, 11, 0x10


def read_header(reader: Reader) -> list[Field]:
    """Table header: (type, key) pairs ending in type 0, then sub-headers of struct fields."""
    fields: list[Field] = []
    while True:
        kind = reader.byte()
        if kind == 0:
            break
        fields.append(
            {
                "type": kind,
                "key": reader.take(reader.gamma()).decode("utf-8", "surrogateescape"),
            }
        )
    for field in fields:
        if field["type"] & 0x0F == FILE_STRUCT:
            field["fields"] = read_header(reader)
    return fields


def read_value(reader: Reader, kind: int) -> int | str:
    base = kind & 0x0F
    if base == FILE_STRING:
        # surrogateescape keeps distinct invalid byte sequences distinct.
        return reader.take(reader.gamma()).decode("utf-8", "surrogateescape")
    fmt, size = FILE_TYPES[base]
    return struct.unpack(fmt, reader.take(size))[0]


def read_object(reader: Reader, fields: list[Field], prefix: str, out: Row) -> None:
    """Flatten one object into out[path] = value, following SlObject's table encoding."""
    for field in fields:
        path = prefix + field["key"]
        kind, base = field["type"], field["type"] & 0x0F
        if base == FILE_STRUCT:
            for index in range(reader.gamma()):
                read_object(reader, field["fields"], f"{path}[{index}]/", out)
        elif base == FILE_STRING or not kind & HAS_LENGTH:
            out[path] = read_value(reader, kind)
        else:
            out[path] = tuple(read_value(reader, kind) for _ in range(reader.gamma()))


def compress_ottx(raw: bytes, destination: Path) -> tuple[str, str]:
    """Write uncompressed OTTN `raw` as OTTX and return (uncompressed, compressed) sha256."""
    if raw[:4] != b"OTTN":
        raise Corrupt("cannot compress non-OTTN save")
    packed = b"OTTX" + raw[4:8] + lzma.compress(raw[8:])
    destination.write_bytes(packed)
    return hashlib.sha256(raw).hexdigest(), hashlib.sha256(packed).hexdigest()


def strip_glog_ottx(data: bytes | bytearray, destination: Path) -> tuple[str, str]:
    """Strip GLOG, write as OTTX, and return (uncompressed, compressed) sha256."""
    unpacked = destination.with_suffix(".ottn.tmp")
    try:
        strip_glog(data, unpacked)
        return compress_ottx(unpacked.read_bytes(), destination)
    finally:
        unpacked.unlink(missing_ok=True)


def verify_fixture_hash(
    source: Path, record: Mapping[str, Any], key: str, label: str
) -> None:
    """Verify both the fixture file digest and its uncompressed OTTN payload digest."""
    raw = source.read_bytes()
    if hashlib.sha256(raw).hexdigest() != record[key]:
        raise RuntimeError(f"{label} differs from its preparation record")
    if (
        "uncompressed_sha256" in record
        and hashlib.sha256(uncompressed(raw)).hexdigest()
        != record["uncompressed_sha256"]
    ):
        raise RuntimeError(f"{label} payload differs from its preparation record")


def read_save(path: Path) -> Chunks:
    """Return {chunk id: chunk} for an OTTN, OTTX or OTTZ save."""
    return parse_save(uncompressed(path.read_bytes()), path.name)


def parse_save(data: Buffer, name: str = "save") -> Chunks:
    """Return {chunk id: chunk}; a chunk present twice keeps its last copy."""
    return Chunks(iter_chunks(data, name))


def iter_chunks(data: Buffer, name: str = "save") -> Iterator[tuple[str, Chunk]]:
    """Yield (chunk id, chunk) in file order, duplicates included."""
    if data[:4] != b"OTTN":
        raise Corrupt(f"{name} is not an uncompressed save")
    reader = Reader(data, 8)
    while True:
        chunk_start = reader.pos
        cid = reader.take(4)
        if cid == b"\0\0\0\0":
            return
        mode = reader.byte()
        kind = mode & 0x0F
        chunk: Chunk = {
            "kind": kind,
            "elements": [],
            "header": None,
            "span": (0, 0),
            "noncanonical": 0,
        }
        before = reader.noncanonical
        if kind == 0:  # CH_RIFF
            length = int.from_bytes(reader.take(3), "big") + ((mode >> 4) << 24)
            chunk["raw"] = reader.take(length)
        else:
            if kind in (3, 4):  # CH_TABLE, CH_SPARSE_TABLE
                length = reader.gamma() - 1
                header = Reader(reader.take(length))
                chunk["header"] = read_header(header)
                reader.noncanonical += header.noncanonical
            index = 0
            while True:
                length = reader.gamma()
                if length == 0:
                    break
                element = Reader(reader.take(length - 1))
                if kind in (2, 4):  # sparse: index precedes the element body
                    index = element.gamma()
                    reader.noncanonical += element.noncanonical
                # SlIterateArray skips empty non-sparse slots; a sparse element
                # always counts because its length includes the index.
                if kind in (2, 4) or element.pos < len(element.data):
                    chunk["elements"].append((index, element.data[element.pos :]))
                index += 1
        chunk["span"] = (chunk_start, reader.pos)
        # Chunk, header, element and sparse-index lengths decode to integers, so a
        # non-minimal gamma would otherwise compare equal.
        chunk["noncanonical"] = reader.noncanonical - before
        yield cid.decode("latin-1"), chunk


def decode_element(chunk: Chunk, body: Buffer) -> Row | None:
    if chunk["header"] is None:
        return None
    reader, out = Reader(body), Row()
    try:
        read_object(reader, chunk["header"], "", out)
    except (Corrupt, struct.error, KeyError):
        return None
    # Chunks whose handlers append data beyond the described fields fall back to bytes.
    return out if reader.pos == len(body) else None


def mask_for(cid: str, path: str) -> str | None:
    """Return the MASKS pattern covering this field, if any."""
    generic = re.sub(r"\[\d+\]", "", path)
    return next(
        (
            pattern
            for chunk, pattern in MASKS
            if cid == chunk and fnmatch.fnmatchcase(generic, pattern)
        ),
        None,
    )


def compare_chunk(
    cid: str, ref: Chunk, cand: Chunk, stats: Stats
) -> Iterator[tuple[str, str, object, object]]:
    """Yield (element, field, reference, candidate) differences in one chunk."""
    if ref["kind"] != cand["kind"]:
        yield ("", "chunk type", ref["kind"], cand["kind"])
        return
    if ref["noncanonical"] != cand["noncanonical"]:
        yield ("", "gamma encoding", ref["noncanonical"], cand["noncanonical"])
    if ref["kind"] == 0:
        a, b = ref["raw"], cand["raw"]
        stats["elements"] += 1
        if a != b:
            if len(a) != len(b):
                yield ("", "length", len(a), len(b))
            for offset in range(min(len(a), len(b))):
                if a[offset] != b[offset]:
                    yield (f"byte {offset}", "", a[offset], b[offset])
        return
    if ref["header"] != cand["header"]:
        yield ("", "table header", "differs", "differs")
        return
    left, right = dict(ref["elements"]), dict(cand["elements"])
    for index in sorted(set(left) | set(right)):
        stats["elements"] += 1
        a, b = left.get(index), right.get(index)
        if a == b:
            continue
        if a is None or b is None:
            yield (
                str(index),
                "element",
                "present" if a is not None else "absent",
                "present" if b is not None else "absent",
            )
            continue
        fields_a, fields_b = decode_element(ref, a), decode_element(cand, b)
        if fields_a is None or fields_b is None:
            # Undecodable element: masks cannot apply, so any difference counts.
            yield (str(index), "bytes", a.hex()[:64], b.hex()[:64])
            continue
        if fields_a == fields_b:
            # Equal fields from different bytes differ only in gamma encoding.
            yield (str(index), "encoding", a.hex()[:64], b.hex()[:64])
            continue
        for path in sorted(set(fields_a) | set(fields_b)):
            va, vb = fields_a.get(path), fields_b.get(path)
            if va == vb:
                continue
            pattern = mask_for(cid, path)
            if pattern is None:
                yield (str(index), path, va, vb)
            else:
                stats["masked"][f"{cid}:{pattern}"] = (
                    stats["masked"].get(f"{cid}:{pattern}", 0) + 1
                )


def compare_pair(
    saves: Mapping[str, Path], limit: int = 10, stats: Stats | None = None
) -> list[Difference]:
    """compare_saves() of the two roles' saves."""
    return compare_saves(saves["reference"], saves["candidate"], limit, stats)


def compare_saves(
    ref_path: Path, cand_path: Path, limit: int = 10, stats: Stats | None = None
) -> list[Difference]:
    """Return the first `limit` difference records, counting into any `stats`."""
    if stats is None:
        stats = empty_stats()
    ref_items = list(iter_chunks(ref_path.read_bytes(), ref_path.name))
    cand_items = list(iter_chunks(cand_path.read_bytes(), cand_path.name))
    ref, cand = Chunks(ref_items), Chunks(cand_items)
    records: list[Difference] = []
    # The chunks keyed by ID compare equal whatever order the codec wrote them in, or
    # however often: the save's ordered list of IDs, duplicates included, does not.
    ref_order = [cid for cid, _ in ref_items]
    cand_order = [cid for cid, _ in cand_items]
    order: list[tuple[str, str, object, object]] = []
    if ref_order != cand_order:
        order = [("", "chunk order", " ".join(ref_order), " ".join(cand_order))]
    for cid in ["", *sorted(set(ref) | set(cand))]:
        diffs: Iterable[tuple[str, str, object, object]]
        if not cid:
            diffs = order
        elif cid not in ref or cid not in cand:
            stats["chunks"] += 1
            diffs = [("", "chunk", cid in ref, cid in cand)]
        else:
            stats["chunks"] += 1
            diffs = compare_chunk(cid, ref[cid], cand[cid], stats)
        for element, field, ref_value, cand_value in diffs:
            records.append(
                {
                    "snapshot": ref_path.name,
                    "chunk": cid,
                    "element": element,
                    "field": field,
                    "reference": repr(ref_value),
                    "candidate": repr(cand_value),
                }
            )
            if len(records) >= limit:
                return records
    return records


def save_moment(path: Path) -> tuple[int, int, int]:
    """(date, date_fract, tick_counter) at which a save was written."""
    chunk = read_save(path)["DATE"]
    fields = cast(Row, decode_element(chunk, chunk["elements"][0][1]))
    return fields["date"], fields["date_fract"], fields["tick_counter"]


def first_difference(
    a: Sequence[object], b: Sequence[object]
) -> tuple[int, object, object]:
    index = next(
        i
        for i, (x, y) in enumerate(zip([*a, None], [*b, None], strict=False))
        if x != y
    )
    return (
        index,
        (a[index] if index < len(a) else None),
        (b[index] if index < len(b) else None),
    )


def field_spans(body: Buffer, header: list[Field]) -> dict[str, tuple[int, int, int]]:
    """Locate table values for input patches without changing semantic decoding."""
    reader, spans = Reader(body), dict[str, tuple[int, int, int]]()

    def visit(fields: list[Field], prefix: str) -> None:
        for field in fields:
            kind, path = field["type"], prefix + field["key"]
            if kind & 15 == FILE_STRUCT:
                for index in range(reader.gamma()):
                    visit(field["fields"], f"{path}[{index}]/")
            else:
                begin = reader.pos
                if kind & 15 == FILE_STRING:
                    reader.take(reader.gamma())
                else:
                    count = reader.gamma() if kind & HAS_LENGTH else 1
                    reader.take(FILE_TYPES[kind & 15][1] * count)
                spans[path] = (begin, reader.pos, kind)

    visit(header, "")
    if reader.pos != len(body):
        raise RuntimeError("prepared VEHS element has undescribed bytes")
    return spans


def gamma(value: int) -> bytes:
    """Saveload SlWriteSimpleGamma, the inverse of Reader.gamma."""
    for size, limit, prefix in (
        (1, 128, 0),
        (2, 16384, 0x8000),
        (3, 2097152, 0xC00000),
        (4, 268435456, 0xE0000000),
    ):
        if value < limit:
            return (value | prefix).to_bytes(size, "big")
    return b"\xf0" + value.to_bytes(4, "big")


def rows(source: Path | Chunks, cid: str = "VEHS") -> dict[int, Row]:
    """Decoded table elements by index from a save path or its read_save chunks."""
    chunk = (source if isinstance(source, dict) else read_save(source))[cid]
    result = {index: decode_element(chunk, body) for index, body in chunk["elements"]}
    if any(row is None for row in result.values()):
        raise RuntimeError(f"undecodable {cid} element")
    return cast(dict[int, Row], result)


def without_glog(data: Buffer, name: str = "save") -> bytes:
    """Save bytes without optional GLOG history; other chunks keep every byte.

    Input fixtures only: a reference-produced revision log would make only the
    candidate append a load-revision event. Output GLOG is compared normally."""
    chunks = parse_save(data, name)
    begin, end = chunks["GLOG"]["span"] if "GLOG" in chunks else (0, 0)
    normalized = bytes(data[:begin] + data[end:])
    check = parse_save(normalized, name)
    if set(check) != set(chunks) - {"GLOG"} or any(
        data[slice(*chunks[cid]["span"])] != normalized[slice(*check[cid]["span"])]
        for cid in check
    ):
        raise RuntimeError(f"{name} changed outside optional GLOG history")
    return normalized


def strip_glog(data: Buffer, target: Path) -> Chunks:
    """Write `without_glog(data)` to `target`; return its chunks."""
    normalized = without_glog(data, target.name)
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(normalized)
    return read_save(target)


def uncompressed(packed: Buffer) -> bytes:
    """An OTTX (LZMA) or OTTZ (zlib) save as uncompressed OTTN bytes; other saves as they
    are."""
    if packed[:4] == b"OTTX":
        return b"OTTN" + bytes(packed[4:8]) + lzma.decompress(packed[8:])
    if packed[:4] == b"OTTZ":
        return b"OTTN" + bytes(packed[4:8]) + zlib.decompress(packed[8:])
    return bytes(packed)


def unpack(packed: Buffer) -> bytes | None:
    """`uncompressed` of an OTTX, OTTZ or OTTN save; None for any other container."""
    if packed[:4] in (b"OTTX", b"OTTZ", b"OTTN"):
        return uncompressed(packed)
    return None


def normalize(source: Path, directory: Path) -> tuple[Path, dict[str, Any]]:
    """Keep every original chunk byte except optional GLOG history."""
    packed = source.read_bytes()
    data = unpack(packed)
    if data is None:
        raise Corrupt(f"{source.name} is neither OTTX, OTTZ nor OTTN")
    directory.mkdir(parents=True, exist_ok=True)
    (directory / "owner-uncompressed.sav").write_bytes(data)
    normalized = directory / "rail-input.sav"
    check = strip_glog(data, normalized)
    return normalized, {
        "source": str(source),
        "source_sha256": hashlib.sha256(packed).hexdigest(),
        "normalized_sha256": hashlib.sha256(normalized.read_bytes()).hexdigest(),
        "removed_chunk": "GLOG",
        "typed_edits": [],
        "unchanged_chunks": sorted(check),
    }


EMPTY_AI = b"\0\0\xff\xff\xff\xff"  # AIPL slot without a configured AI


def ai_config(name: bytes) -> bytes:
    """AIPL configuration prefix: script name, empty settings, version 1."""
    return gamma(len(name)) + name + b"\0" + struct.pack(">I", 1)


def set_elements(
    data: Buffer, cid: str, header: list[Field], new: Mapping[int, Buffer]
) -> bytes:
    """Replace or append elements of a table by index; other chunks keep every byte."""
    chunks = parse_save(data)
    chunk = chunks[cid]
    if chunk["kind"] not in (3, 4) or chunk["header"] != header:
        raise RuntimeError(f"unexpected {cid} schema")
    elements = {**dict(chunk["elements"]), **new}
    reader = Reader(data, chunk["span"][0] + 5)
    reader.take(reader.gamma() - 1)
    listed = (
        [elements.get(index, b"") for index in range(max(elements) + 1)]
        if chunk["kind"] == 3
        else [gamma(index) + elements[index] for index in sorted(elements)]
    )
    body = b"".join(gamma(len(element) + 1) + element for element in listed)
    prepared = bytes(data[: reader.pos] + body + b"\0" + data[chunk["span"][1] :])
    after = parse_save(prepared)
    if set(after) != set(chunks) or any(
        data[slice(*chunks[other]["span"])] != prepared[slice(*after[other]["span"])]
        for other in set(chunks) - {cid}
    ):
        raise RuntimeError(f"the new {cid} elements changed another chunk")
    return prepared


def set_texts(data: Buffer, cid: str, key: str, texts: Mapping[int, str]) -> bytes:
    """Give elements of a table another text in the field whose path ends in `key`."""
    chunk = parse_save(data)[cid]
    header, elements = cast(list[Field], chunk["header"]), dict(chunk["elements"])
    changed = {}
    for index, text in texts.items():
        body, contents = elements[index], text.encode()
        spans = field_spans(body, header)
        (begin, end, _) = next(spans[path] for path in spans if path.endswith(key))
        changed[index] = b"".join(
            (body[:begin], gamma(len(contents)), contents, body[end:])
        )
    return set_elements(data, cid, header, changed)


def struct_span(body: Buffer, header: list[Field], target: str) -> tuple[int, int]:
    """Byte span `(begin, end)` of a struct-list field `target` (including its count gamma)."""
    reader = Reader(body)
    found: tuple[int, int] | None = None

    def visit(fields: list[Field], prefix: str) -> None:
        nonlocal found
        for field in fields:
            kind, path = field["type"], prefix + field["key"]
            if kind & 15 == FILE_STRUCT:
                begin = reader.pos
                for index in range(reader.gamma()):
                    visit(field["fields"], f"{path}[{index}]/")
                if path == target:
                    found = (begin, reader.pos)
            elif kind & 15 == FILE_STRING:
                reader.take(reader.gamma())
            else:
                count = reader.gamma() if kind & HAS_LENGTH else 1
                reader.take(FILE_TYPES[kind & 15][1] * count)

    visit(header, "")
    if reader.pos != len(body) or found is None:
        raise RuntimeError(f"table element has no struct field {target!r}")
    return found


def set_allow_list(data: Buffer, keys: Mapping[int, Sequence[str]]) -> bytes:
    """Replace `allow_list` on named `PLYR` companies with the given public-key strings."""
    chunk = parse_save(data)["PLYR"]
    header, elements = cast(list[Field], chunk["header"]), dict(chunk["elements"])
    changed = {}
    for index, allowed in keys.items():
        body = elements[index]
        begin, end = struct_span(body, header, "allow_list")
        encoded = gamma(len(allowed)) + b"".join(
            gamma(len(raw)) + raw for raw in (key.encode() for key in allowed)
        )
        changed[index] = bytes(body[:begin]) + encoded + bytes(body[end:])
    return set_elements(data, "PLYR", header, changed)


def set_map_arrays(data: Buffer, arrays: Mapping[str, Buffer]) -> bytes:
    """Replace raw chunks by ones of the same size; other chunks keep every byte."""
    chunks = parse_save(data)
    prepared = bytearray(data)
    for cid, array in arrays.items():
        if chunks[cid]["kind"] != 0 or len(chunks[cid]["raw"]) != len(array):
            raise RuntimeError(f"{cid} is not a raw chunk of {len(array)} bytes")
        end = chunks[cid]["span"][1]
        prepared[end - len(array) : end] = array
    after = parse_save(prepared)
    if set(after) != set(chunks) or any(
        after[cid].get("raw", b"") != arrays[cid]
        if cid in arrays
        else data[slice(*chunks[cid]["span"])] != prepared[slice(*after[cid]["span"])]
        for cid in chunks
    ):
        raise RuntimeError("the new map arrays changed another chunk")
    return bytes(prepared)


def set_ai_slots(data: Buffer, slots: Mapping[int, Buffer]) -> bytes:
    """Replace AIPL elements by company index."""
    header: list[Field] = [
        {"type": 26, "key": "name"},
        {"type": 26, "key": "settings"},
        {"type": 6, "key": "version"},
    ]
    return set_elements(data, "AIPL", header, slots)


def set_game_script(data: Buffer, name: bytes) -> bytes:
    """Name the game script that starts with the save, without data of its own."""
    header: list[Field] = [
        {"type": 26, "key": "name"},
        {"type": 26, "key": "settings"},
        {"type": 6, "key": "version"},
    ]
    return set_elements(data, "GSDT", header, {0: ai_config(name) + b"\0"})


@dataclass(frozen=True)
class NewGRFRow:
    """A NewGRF of a save, without parameters: its file, GRF ID and MD5 sum."""

    filename: str
    grfid: bytes
    md5sum: bytes

    def element(self) -> bytes:
        name = self.filename.encode()
        return (
            gamma(len(name))
            + name
            + struct.pack(">I", int.from_bytes(self.grfid, "little"))
            + gamma(len(self.md5sum))
            + self.md5sum
            + struct.pack(">I", 0)
            + gamma(128)
            + bytes(4 * 128)
            + bytes((0, 0))  # No parameter is used; the DOS palette.
        )


def set_newgrfs(data: Buffer, newgrfs: Sequence[NewGRFRow]) -> bytes:
    """Give a save that has no NewGRF these ones, in order."""
    if parse_save(data)["NGRF"]["elements"]:
        raise RuntimeError("the save has NewGRFs of its own")
    header: list[Field] = [
        {"type": 26, "key": "filename"},
        {"type": 6, "key": "ident.grfid"},
        {"type": 18, "key": "ident.md5sum"},
        {"type": 6, "key": "version"},
        {"type": 22, "key": "param"},
        {"type": 2, "key": "num_params"},
        {"type": 2, "key": "palette"},
    ]
    rows = {index: newgrf.element() for index, newgrf in enumerate(newgrfs)}
    return set_elements(data, "NGRF", header, rows)


def patch(
    source: Path,
    target: Path,
    changes: Mapping[str, Mapping[int, Mapping[str, Any]]],
    ai: str | None = None,
) -> dict[str, Any]:
    """Only declared typed input fields, AIPL company 1 and optional GLOG change."""
    original = uncompressed(source.read_bytes())
    chunks = parse_save(original, source.name)
    work: Buffer = bytearray(original)
    allowed: set[int] = set()
    assignments: list[list[object]] = []
    for cid, byindex in changes.items():
        chunk = chunks[cid]
        if chunk["kind"] not in (3, 4):
            raise RuntimeError(f"unexpected input table {cid}")
        reader = Reader(original, chunk["span"][0] + 5)
        reader.take(reader.gamma() - 1)
        index, seen = 0, set()
        while length := reader.gamma():
            end = reader.pos + length - 1
            if chunk["kind"] == 4:
                index = reader.gamma()
            begin = reader.pos
            body = reader.take(end - begin)
            if index in byindex:
                fields, locations = (
                    cast(Row, decode_element(chunk, body)),
                    field_spans(body, cast(list[Field], chunk["header"])),
                )
                for key, value in byindex[index].items():
                    lo, hi, kind = locations[key]
                    fmt, width = FILE_TYPES[kind & 15]
                    vals = value if kind & HAS_LENGTH else (value,)
                    at = begin + lo
                    if kind & HAS_LENGTH:
                        array = Reader(body, lo)
                        if array.gamma() != len(vals):
                            raise RuntimeError("input array size differs")
                        at = begin + array.pos
                    if at + len(vals) * width != begin + hi:
                        raise RuntimeError("input field width differs")
                    for value_index, scalar in enumerate(vals):
                        struct.pack_into(fmt, work, at + value_index * width, scalar)
                    allowed.update(range(at, begin + hi))
                    assignments.append([cid, index, key, fields.get(key), value])
                seen.add(index)
            index += 1
        if seen != set(byindex):
            raise RuntimeError("input omitted edited element")
    if any(
        a != b and index not in allowed
        for index, (a, b) in enumerate(zip(original, work, strict=True))
    ):
        raise RuntimeError("input changed undeclared bytes")
    if ai is not None:
        if ai == "human" and dict(chunks["AIPL"]["elements"])[0] != EMPTY_AI:
            raise RuntimeError("company zero is not an empty human AI slot")
        config = ai_config(b"MigrationDisasters") * 2 + b"\0"
        work = set_ai_slots(work, {1: EMPTY_AI if ai == "human" else config})
        assignments.append(["AIPL", 1, "configuration", ai])
    after, patched = strip_glog(work, target), target.read_bytes()
    for cid in set(after) - set(changes) - ({"AIPL"} if ai is not None else set()):
        if original[slice(*chunks[cid]["span"])] != patched[slice(*after[cid]["span"])]:
            raise RuntimeError(f"input changed unrelated {cid}")
    return {
        "source": str(source),
        "source_sha256": hashlib.sha256(original).hexdigest(),
        "sha256": hashlib.sha256(patched).hexdigest(),
        "assignments": assignments,
        "removed_chunk": "GLOG",
    }


TILE_SIZE, TILE_HEIGHT = 16, 8
ZOOM_LEVELS = range(6)  # The default zoom_min and zoom_max leave a loaded zoom in it.


def untabled_viewport(chunks: Chunks) -> list[Row | None]:
    """VIEW and MAPS rows of an untabled save (such as `regression/stationlist/test.sav`,
    version 211), whose VIEW and MAPS are raw `CH_RIFF` or single-element `CH_ARRAY`.
    PATS there is positional, so `freeform_edges` is taken as on: its box is the smaller
    one, inside the other, and the viewport is copied only from a table save."""

    def body(cid: str) -> Buffer:
        # CH_RIFF until SLV_RIFF_TO_ARRAY (294), then one CH_ARRAY element.
        chunk = chunks[cid]
        return chunk["raw"] if chunk["kind"] == 0 else chunk["elements"][0][1]

    x, y, zoom = struct.unpack(">iiB", body("VIEW"))
    dim_x, dim_y = struct.unpack(">II", body("MAPS"))
    return [
        {"x": x, "y": y, "zoom": zoom},
        {"dim_x": dim_x, "dim_y": dim_y},
        {"construction.freeform_edges": 1, "untabled": True},
    ]


def read_viewport(
    source: Path, refuse: Callable[[str], RuntimeError]
) -> tuple[Buffer, Chunks, tuple[Row, Row, Row], Buffer]:
    """A save's uncompressed data, chunks, VIEW, MAPS and PATS rows and MAPH bytes."""
    packed = source.read_bytes()
    try:
        unpacked = unpack(packed)
        if unpacked is None:
            raise refuse(
                f"container {bytes(packed[:4])!r} is neither OTTX, OTTZ nor OTTN"
            )
        data = unpacked
        chunks = parse_save(data, source.name)
        fields = (
            untabled_viewport(chunks)
            if chunks["VIEW"]["header"] is None
            else [
                decode_element(chunks[cid], chunks[cid]["elements"][0][1])
                for cid in ("VIEW", "MAPS", "PATS")
            ]
        )
        heights = chunks["MAPH"]["raw"]
    except (
        Corrupt,
        lzma.LZMAError,
        zlib.error,
        KeyError,
        IndexError,
        struct.error,
    ) as error:
        raise refuse(f"{type(error).__name__}: {error}") from error
    required = (
        ("x", "y", "zoom"),
        ("dim_x", "dim_y"),
        ("construction.freeform_edges",),
    )
    if any(
        row is None or any(not isinstance(row.get(key), int) for key in keys)
        for row, keys in zip(fields, required, strict=True)
    ):
        raise refuse(
            "VIEW, MAPS or PATS lacks an integer field the viewport check reads"
        )
    view, size, settings = cast(list[Row], fields)
    if not heights or len(heights) != size["dim_x"] * size["dim_y"]:
        # MAPHChunkHandler::Load reads one height per tile.
        raise refuse(
            f"MAPH holds {len(heights)} heights for {size['dim_x']}x{size['dim_y']} tiles"
        )
    return data, chunks, (view, size, settings), heights


def viewport_input(source: Path, target: Path, screen: tuple[int, int]) -> Path:
    """Return a save whose main viewport the game's map clamp leaves alone (#1216).

    `UpdateWindows` moves a loaded viewport only when a 1 ms clock gate opens,
    and then only through `ClampViewportToMap`, so an input whose viewport is
    off its map makes the exit save depend on host timing in both games.
    `InverseRemapCoords2` clamps nothing when the flat inverse of the centre is
    in the box `[min, max - zb]` on each axis, where `zb` bounds half of
    `GetSlopePixelZ`: a tile's highest corner plus two levels for a foundation
    or a bridge ramp. A save in the box is returned as it is; otherwise an
    uncompressed copy with VIEW's x and y moved to the box's nearest point is
    written to `target` and returned. Every other byte of the data is kept."""

    def refuse(cause: str) -> RuntimeError:
        return RuntimeError(f"input viewport of {source}: {cause}")

    data, chunks, (view, size, settings), heights = read_viewport(source, refuse)
    if view["zoom"] not in ZOOM_LEVELS:
        raise refuse(f"zoom {view['zoom']} is outside {ZOOM_LEVELS}")
    half = ((screen[0] << view["zoom"]) // 2, (screen[1] << view["zoom"]) // 2)
    low = TILE_SIZE if settings["construction.freeform_edges"] else 0
    lift = (max(heights) + 2) * TILE_HEIGHT // 2
    high = tuple((size[key] - 1) * TILE_SIZE - 1 - lift for key in ("dim_x", "dim_y"))
    if min(high) < low:
        raise refuse(f"the map has no point {lift} units from its edges")
    # InverseRemapCoords of the centre; RemapCoords at z = 0 inverts it exactly.
    cx, cy = view["x"] + half[0], view["y"] + half[1]
    flat = ((cy * 2 - cx) >> 4, (cy * 2 + cx) >> 4)
    x, y = (min(max(value, low), top) for value, top in zip(flat, high, strict=True))
    if (x, y) == flat:
        return source
    if settings.get("untabled"):
        raise refuse("a save from before table chunks has its viewport off the map")
    work = bytearray(data)
    begin = chunks["VIEW"]["span"][0]
    reader = Reader(data, begin + 5)  # Chunk id and type, then the header's length.
    reader.take(reader.gamma() - 1)
    reader.gamma()  # The element's length; VIEW is a table with one element.
    spans = field_spans(
        chunks["VIEW"]["elements"][0][1], cast(list[Field], chunks["VIEW"]["header"])
    )
    for key, value in (("x", (y - x) * 8 - half[0]), ("y", (x + y) * 4 - half[1])):
        lo, hi, kind = spans[key]
        if hi - lo != 4 or kind & 15 != 5:
            raise refuse(f"VIEW.{key} is not a 32-bit integer")
        struct.pack_into(">i", work, reader.pos + lo, value)
    after = parse_save(work, target.name)
    if set(after) != set(chunks) or any(
        data[slice(*chunks[cid]["span"])] != work[slice(*after[cid]["span"])]
        for cid in set(chunks) - {"VIEW"}
    ):
        raise refuse("the copy changed a chunk other than VIEW")
    written = cast(Row, decode_element(after["VIEW"], after["VIEW"]["elements"][0][1]))
    cx, cy = written["x"] + half[0], written["y"] + half[1]
    if ((cy * 2 - cx) >> 4, (cy * 2 + cx) >> 4) != (x, y) or written["zoom"] != view[
        "zoom"
    ]:
        raise refuse("the copy's viewport is not the box point")
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(work)
    return target


def vehicle_rows(path: Path) -> dict[int, Row]:
    """Decode common transport-vehicle fields from a save's VEHS chunk."""
    chunk = read_save(path)["VEHS"]
    vehicles: dict[int, Row] = {}
    for index, body in chunk["elements"]:
        fields = cast(Row, decode_element(chunk, body))
        if fields["type"] not in (0, 1, 2, 3):
            continue
        kind = {0: "train", 1: "roadveh", 2: "ship", 3: "aircraft"}[fields["type"]]
        prefix = f"{kind}[0]/common[0]/"
        vehicles[index] = {
            name: fields[prefix + name]
            for name in (
                "next",
                "tile",
                "x_pos",
                "y_pos",
                "z_pos",
                "last_station_visited",
                "motion_counter",
                "cargo.packets",
                "cargo.action_counts",
                "profit_this_year",
                "profit_last_year",
            )
        }
        vehicles[index]["type"] = fields["type"]
        if kind == "roadveh":
            vehicles[index]["state"] = fields["roadveh[0]/state"]
        if kind == "train":
            vehicles[index]["track"] = fields["train[0]/track"]
        if kind == "aircraft":
            vehicles[index]["airport_state"] = fields["aircraft[0]/state"]
    return vehicles
