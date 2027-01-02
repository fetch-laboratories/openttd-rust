"""Construction of the water saves."""

import hashlib
import json
import shutil
import struct
from pathlib import Path
from types import ModuleType
from typing import Any, cast

from . import core
from .core import (
    FILE_TYPES,
    ROOT,
    Reader,
    copy_runtime,
    decode_element,
    field_spans,
    read_save,
    read_value,
    run_game,
    save_moment,
)


def prepare_water_save(
    layout: str, migration: ModuleType, out: Path, timeout: int
) -> None:
    """Build inputs with reference commands; only funding/AI identity are patched."""
    runtime = out / "reference-runtime"
    with migration.reference_lock(shared=True):
        binary = copy_runtime(
            migration.REFERENCE_BUILD, migration.REFERENCE_BUILD / "openttd", runtime
        )
    scripts = out / "water-ai"
    shutil.copytree(ROOT / "tools/water-scenario-ai", scripts)
    # An unnamed preparation input; run_game reads no name.
    scenario = cast(
        core.Scenario,
        {
            "kind": "save",
            "save": str(migration.REFERENCE / "regression/stationlist/test.sav"),
            "ticks": 1,
            "console": ["unpause"],
        },
    )
    initial = run_game(
        scenario,
        binary,
        runtime,
        out / "initial",
        timeout,
        migration.environment(),
        False,
    )
    if initial["exit"] != 0 or not initial["snapshots"]:
        raise RuntimeError("water preparation could not emit the original save")
    emitted = initial["snapshots"][-1]
    data, chunks = bytearray(emitted.read_bytes()), read_save(emitted)

    def element_offset(chunk: core.Chunk, wanted: int) -> tuple[int, core.Buffer]:
        reader = Reader(data, chunk["span"][0] + 5)
        reader.take(reader.gamma() - 1)
        for index, body in chunk["elements"]:
            size = reader.gamma() - 1
            begin = reader.pos
            if chunk["kind"] == 4 and reader.gamma() != index:
                raise RuntimeError("water fixture sparse index mismatch")
            offset = reader.pos
            if reader.take(size - (offset - begin)) != body:
                raise RuntimeError("water fixture table body mismatch")
            if index == wanted:
                return offset, body
        raise RuntimeError("water fixture company disappeared")

    funding: dict[str, Any] | None = None
    if layout == "structures":
        company = chunks["PLYR"]
        offset, body = element_offset(company, 1)
        header = cast(list[core.Field], company["header"])  # PLYR is a table
        begin, end, kind = field_spans(body, header)["money"]
        old = struct.unpack(FILE_TYPES[kind & 15][0], body[begin:end])[0]
        replacement = struct.pack(FILE_TYPES[kind & 15][0], 10_000_000)
        if kind != 7 or len(replacement) != end - begin:
            raise RuntimeError("water fixture money schema changed")
        data[offset + begin : offset + end] = replacement
        funding = {"company": 1, "field": "money", "old": old, "new": 10_000_000}
    funded = out / "funded-input.sav"
    funded.write_bytes(data)
    # Check every field and chunk around the sole optional funding edit.
    funded_chunks = read_save(funded)
    for cid, chunk in chunks.items():
        if cid == "PLYR" and funding:
            for (index, before), (other, after) in zip(
                chunk["elements"], funded_chunks[cid]["elements"], strict=True
            ):
                a = cast(core.Row, decode_element(chunk, before))
                b = cast(core.Row, decode_element(chunk, after))
                if index == 1:
                    a["money"] = funding["new"]
                if index != other or a != b:
                    raise RuntimeError("funding changed another company field")
        elif (
            emitted.read_bytes()[slice(*chunk["span"])]
            != data[slice(*funded_chunks[cid]["span"])]
        ):
            raise RuntimeError("funding changed another chunk")
    shutil.copy2(scripts / "setup.nut", runtime / "ai/stationlist/main.nut")
    (runtime / "ai/stationlist/parameters.nut").write_text(
        f'WATER_SETUP <- "{layout}";\n'
    )
    scenario.update(save=str(funded), ticks=6000)
    built = run_game(
        scenario,
        binary,
        runtime,
        out / "built",
        timeout,
        migration.environment(),
        False,
    )
    markers = [
        line.split("WATER-SETUP-END ", 1)[1]
        for line in built["log"]
        if "WATER-SETUP-END " in line
    ]
    if (
        built["exit"] != 0
        or len(markers) != 1
        or not markers[0].startswith(layout + " ")
    ):
        raise RuntimeError(
            "water construction did not complete; see retained preparation logs"
        )
    raw = built["snapshots"][-1]
    data, chunks = bytearray(raw.read_bytes()), read_save(raw)
    chunk = chunks["AIPL"]
    offset, body = element_offset(chunk, 1)
    if chunk["header"] != [
        {"key": "name", "type": 26},
        {"key": "settings", "type": 26},
        {"key": "version", "type": 6},
    ]:
        raise RuntimeError("water AI configuration schema changed")
    reader, renamed = Reader(body), []
    for key, kind in (
        ("name", 10),
        ("settings", 10),
        ("version", 6),
        ("running_name", 10),
    ):
        begin = reader.pos
        value = read_value(reader, kind)
        if key in ("name", "running_name"):
            if cast(str, value).casefold() != "stationlist":
                raise RuntimeError(
                    "water preparation did not use its isolated setup AI"
                )
            # Equal-length names preserve every length and all AI saved-data bytes.
            data[offset + begin + 1 : offset + reader.pos] = b"WaterScenes"
            renamed.append([offset + begin + 1, value, "WaterScenes"])
    destination = ROOT / "migration/saves" / f"water-{layout}.sav"
    uncompressed_sha, normalized_sha = core.strip_glog_ottx(data, destination)
    if destination.stat().st_size >= 1_000_000:
        raise RuntimeError("water fixture exceeds the committed-save budget")
    record = {
        "baseline": migration.BASELINE,
        "layout": layout,
        "ship": int(markers[0].split()[1]),
        "source_sha256": hashlib.sha256(
            Path(initial["snapshots"][-1]).read_bytes()
        ).hexdigest(),
        "raw_sha256": hashlib.sha256(raw.read_bytes()).hexdigest(),
        "uncompressed_sha256": uncompressed_sha,
        "normalized_sha256": normalized_sha,
        "setup_sha256": hashlib.sha256(
            (scripts / "setup.nut").read_bytes()
        ).hexdigest(),
        "funding": funding,
        "ai_renames": renamed,
        "removed_chunk": "GLOG",
        "setup_markers": markers,
        "elapsed_ticks": save_moment(raw)[2] - save_moment(funded)[2],
    }
    destination.with_suffix(".json").write_text(json.dumps(record, indent=2) + "\n")
    print(f"Prepared {destination}; raw inputs and logs: {out}")
