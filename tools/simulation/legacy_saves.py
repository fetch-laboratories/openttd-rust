"""Upstream's old title games and scenarios, loaded through AfterLoadGame's map conversions (#1242).

Each input is a save from upstream's own repository, pinned by tag, path, version and
SHA-256 in `migration/legacy-saves.json` and fetched into `.local/legacy-saves`, never
committed (ADR 0015). A scenario loads it in both games; the first line of
`game_start.scr`, which runs after the load and before the first tick, saves the upgraded
world as `legacy-upgraded`, and the check hook compares the two games' copies chunk by
chunk, which includes every map array. A variant overwrites listed bytes of the raw map
arrays to reach a conversion's arm no input reaches. The session probe loads two more
variants that the original rejects (`legacy-rejected/`).

Every path that holds one of these maps starts with `legacy-`, so `ci_native.py` keeps
them out of the evidence artifacts.
"""

import hashlib
import json
import shutil
import subprocess
import tempfile
import urllib.parse
from collections import Counter
from collections.abc import Callable, Mapping
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from . import core
from .savegame import Chunks, parse_save, unpack

MANIFEST = core.ROOT / "migration/legacy-saves.json"
CACHE = core.ROOT / ".local/legacy-saves"
UPGRADED = "legacy-upgraded"
# Enough ticks for the tile loop to visit the converted tiles' neighbourhoods.
TICKS = 300


@dataclass(frozen=True)
class Write:
    """One map field of one tile, in a raw (`CH_RIFF`) map array."""

    chunk: str
    tile: int
    value: int


@dataclass(frozen=True)
class Input:
    """An upstream save, or a variant of one that overwrites map bytes."""

    name: str
    purpose: str
    inventory: dict[str, int]
    tag: str = ""
    path: str = ""
    version: int = 0
    sha256: str = ""
    save: str = ""
    writes: list[Write] = field(default_factory=list)
    rejected: bool = False

    @property
    def url(self) -> str:
        return (
            "https://raw.githubusercontent.com/OpenTTD/OpenTTD/"
            f"{self.tag}/{urllib.parse.quote(self.path)}"
        )


class Scenario(core.Scenario):
    legacy: str


def inputs() -> list[Input]:
    rows = json.loads(MANIFEST.read_text())
    return [
        Input(
            **{key: value for key, value in row.items() if key != "writes"},
            writes=[Write(**write) for write in row.get("writes", [])],
        )
        for row in rows
    ]


def by_name() -> dict[str, Input]:
    return {entry.name: entry for entry in inputs()}


def fetch() -> dict[str, Path]:
    """The pinned upstream saves, downloaded once; a cached copy is checked again."""
    CACHE.mkdir(parents=True, exist_ok=True)
    paths = {}
    with core.file_lock(CACHE / "download.lock", label="legacy saves"):
        for entry in inputs():
            if entry.save:
                continue
            path = CACHE / f"{entry.name}.sav"
            if not path.exists():
                with tempfile.TemporaryDirectory(dir=CACHE) as temporary:
                    download = Path(temporary) / path.name
                    subprocess.run(
                        [
                            "curl",
                            "--fail",
                            "--location",
                            "--silent",
                            "--show-error",
                            "--max-time",
                            "120",
                            entry.url,
                            "--output",
                            str(download),
                        ],
                        check=True,
                    )
                    if (
                        hashlib.sha256(download.read_bytes()).hexdigest()
                        != entry.sha256
                    ):
                        raise RuntimeError(f"download hash mismatch: {entry.name}")
                    download.replace(path)
            if hashlib.sha256(path.read_bytes()).hexdigest() != entry.sha256:
                raise RuntimeError(f"cached input hash mismatch: {entry.name}")
            paths[entry.name] = path
    return paths


def field_width(chunk: str, version: int) -> int:
    """Bytes per tile of a raw map array: `MAP2` is 16-bit from `SLV_5`, `MAPE` packs
    four tiles in a byte before `SLV_42` and is not edited."""
    if chunk == "MAP2":
        return 1 if version < 5 else 2
    if chunk in ("MAPT", "MAPH", "MAPO", "M3LO", "M3HI", "MAP5", "MAP7"):
        return 1
    raise RuntimeError(f"map array {chunk} is not editable")


def edit(data: bytes, writes: list[Write]) -> bytes:
    """Overwrite each write's field in place; no length changes, and nothing else does."""
    version = int.from_bytes(data[4:6], "big")
    chunks = parse_save(data)
    work = bytearray(data)
    for write in writes:
        chunk = chunks[write.chunk]
        if chunk["kind"] != 0:
            raise RuntimeError(f"{write.chunk} is not a raw map array")
        width = field_width(write.chunk, version)
        # Chunk id, type and 24-bit length, then one field per tile.
        offset = chunk["span"][0] + 8 + write.tile * width
        if write.tile < 0 or write.tile * width + width > len(chunk["raw"]):
            raise RuntimeError(f"tile {write.tile} is outside {write.chunk}")
        work[offset : offset + width] = write.value.to_bytes(width, "big")
    return bytes(work)


def map_size(chunks: Chunks, version: int) -> int:
    if version < 6:
        return 256 * 256
    if "MAPS" not in chunks:
        raise RuntimeError(f"version {version} save lacks MAPS")
    raw = chunks["MAPS"]["raw"]
    return int.from_bytes(raw[:4], "big") * int.from_bytes(raw[4:8], "big")


def station_class(gfx: int) -> str:
    """`SLV_72`'s ranges of the old station graphics."""
    for low, high, name in (
        (0, 8, "rail"),
        (8, 67, "airport"),
        (67, 71, "truck"),
        (71, 75, "bus"),
        (75, 76, "oilrig"),
        (76, 82, "dock"),
        (82, 83, "buoy"),
        (83, 168, "extended-airport"),
        (168, 170, "drive-through-truck"),
        (170, 172, "drive-through-bus"),
    ):
        if low <= gfx < high:
            return name
    return "unconverted"


# Each tile type's label: the class its conversions branch on, from (m3, m4, m5).
LABELS: dict[int, Callable[[int, int, int], str]] = {
    0: lambda m3, m4, m5: f"clear:{(m5 >> 2) & 7}",
    1: lambda m3, m4, m5: f"rail:{m5 >> 6}",
    2: lambda m3, m4, m5: f"road:{(m5 >> 4) & 3}",
    3: lambda m3, m4, m5: f"house:{m3 >> 6}",
    4: lambda m3, m4, m5: "trees",
    5: lambda m3, m4, m5: f"station:{station_class(m5)}",
    6: lambda m3, m4, m5: f"water:{m5 >> 4}",
    8: lambda m3, m4, m5: f"industry:{m5}",
    9: lambda m3, m4, m5: f"tunnelbridge:{m5 >> 4}",
    10: lambda m3, m4, m5: f"object:{m5 >> 7}",
}


@dataclass(frozen=True)
class OldTile:
    """One tile's unconverted fields the inventory reads; `m7` is absent before `SLV_42`."""

    kind: int
    m3: int
    m4: int
    m5: int
    m7: int | None


def extra_labels(tile: OldTile, version: int) -> list[str]:
    """Labels a tile adds beside its class: field fences, a signal tile's whole `m4`
    (before `SLV_48` its signal type, PBS and semaphore bits and the reservation bits
    `SLV_21` clears), the old water class (moved into the water class by `SLV_146`) and
    the pre-NRT road type bits in `m7`."""
    labels = []
    if tile.kind == 1 and tile.m5 >> 6 == 1:
        labels.append(f"rail:signals-m4-{tile.m4:02x}")
    if tile.kind in (0, 4) and tile.m4 & 0xFC:
        labels.append(f"{'clear' if tile.kind == 0 else 'trees'}:fences")
    if tile.kind == 6 and version < 146:
        labels.append(f"water:m3-{tile.m3 & 3}")
    if tile.kind == 2 and tile.m7 is not None and version < 214:
        labels.append(f"road:m7-{tile.m7 >> 6}")
    return labels


def inventory(data: bytes) -> dict[str, int]:
    """Tiles per tile type and the class each conversion branches on, read from the
    unconverted map arrays: rail and road tile types, station graphic ranges, water
    `m5` types and old water classes, industry graphics, unfinished houses, field fences
    and HQ bits."""
    chunks = parse_save(data)
    version = int.from_bytes(data[4:6], "big")
    kinds, m3, m4, m5 = (chunks[cid]["raw"] for cid in ("MAPT", "M3LO", "M3HI", "MAP5"))
    m7 = chunks["MAP7"]["raw"] if "MAP7" in chunks else None
    counts: Counter[str] = Counter()
    for tile in range(map_size(chunks, version)):
        kind = kinds[tile] >> 4
        label = LABELS.get(kind)
        counts[label(m3[tile], m4[tile], m5[tile]) if label else f"type:{kind}"] += 1
        counts.update(
            extra_labels(
                OldTile(
                    kind, m3[tile], m4[tile], m5[tile], None if m7 is None else m7[tile]
                ),
                version,
            )
        )
    return dict(sorted(counts.items()))


def materialize(entry: Input, folder: Path) -> Path:
    """The input's uncompressed data with its writes, checked against its inventory."""
    table = by_name()
    source = table[entry.save] if entry.save else entry
    data = unpack(fetch()[source.name].read_bytes())
    if data is None or int.from_bytes(data[4:6], "big") != source.version:
        raise RuntimeError(f"{source.name} is not a version {source.version} save")
    data = edit(data, entry.writes)
    observed = inventory(data)
    if observed != entry.inventory:
        raise RuntimeError(
            f"{entry.name} inventory differs from the manifest: {observed}"
        )
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / f"{entry.name}.sav"
    path.write_bytes(data)
    return path


def rejected(folder: Path) -> list[Path]:
    """The variants the original rejects, for the session probe's `legacy-rejected/`."""
    return [
        materialize(entry, folder / "legacy-rejected")
        for entry in inputs()
        if entry.rejected
    ]


def scenarios(soak: bool) -> list[Scenario]:
    del soak
    return [
        Scenario(
            name=entry.name,
            kind="save",
            legacy=entry.name,
            # Resolved by `prepare`, which fetches and edits the input.
            save="",
            console=[f"save {UPGRADED}", "unpause"],
            ticks=TICKS,
            snapshot_minimum=0,
        )
        for entry in inputs()
        if not entry.rejected
    ]


def prepare(
    scenario: Mapping[str, Any],
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: dict[str, Any],
) -> Mapping[str, Any]:
    del binaries, builds, timeout, env
    entry = by_name()[scenario["legacy"]]
    path = materialize(entry, out / scenario["name"] / "input")
    result["legacy_input"] = {"input": entry.name, "inventory": entry.inventory}
    return dict(scenario, save=str(path))


def upgraded(run: core.Run) -> Path | None:
    found = sorted(run["dir"].rglob(f"{UPGRADED}.sav"))
    return found[0] if len(found) == 1 else None


def check(
    scenario: Mapping[str, Any],
    run: core.Run,
    mode: str,
    role: str,
    result: dict[str, Any],
) -> None:
    """Require the save written before the first tick from both games and compare them."""
    if "legacy" not in scenario:
        return
    path = upgraded(run)
    if path is None:
        result["problems"].append(f"{mode}: {role} wrote no single {UPGRADED}.sav")
        return
    if role != "candidate":
        return
    reference = upgraded({**run, "dir": run["dir"].parent / "reference"})
    if reference is None:
        return
    for difference in core.compare_saves(
        reference, path, scenario["name"], 10, core.empty_stats()
    ):
        result["differences"].append(
            {**difference, "snapshot": f"{mode}/{UPGRADED}.sav"}
        )


def copy_rejected(scenario: Mapping[str, Any], run_dir: Path) -> None:
    """Put the rejected variants where the session probe loads them from."""
    folder = run_dir / "legacy-rejected"
    folder.mkdir(parents=True, exist_ok=True)
    for path in scenario.get("legacy_rejected", []):
        shutil.copyfile(path, folder / Path(path).name)
