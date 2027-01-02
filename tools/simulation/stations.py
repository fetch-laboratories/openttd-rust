"""A stale restricted link on a real road network."""

import struct
from collections.abc import Iterable
from pathlib import Path

from . import core
from .core import ROOT, SNAPSHOT_TICKS, read_save
from .play_saves import DISTRIBUTIONS

PREFIX = "normal[0]/"
VEHICLE = "roadveh[0]/common[0]/"


class Scenario(core.Scenario):
    pass


def scenarios(soak: bool) -> list[Scenario]:
    return [
        {
            "name": "stations-stale-restrict",
            "kind": "save",
            "save": str(ROOT / "migration/saves/grok-159-001.sav"),
            "console": DISTRIBUTIONS["cargodist"],
            "ticks": (8 if soak else 4) * SNAPSHOT_TICKS,
            "snapshot_minimum": 2,
        },
    ]


def active_monitors(
    path: Path, cargoes: Iterable[int] = (0, 1), amount: int = 0
) -> None:
    """Register town/industry cargo monitors through the real modern loader."""
    chunks = read_save(path)
    keys = sorted(
        (company << 25) | (cargo << 19) | (industry << 16) | index
        for company in core.rows(chunks, "PLYR")
        for cargo in cargoes
        for industry, cid in ((0, "CITY"), (1, "INDY"))
        for index in core.rows(chunks, cid)
    )
    data = path.read_bytes()
    for cid in ("CMDL", "CMPU"):
        chunk = read_save(path)[cid]
        reader = core.Reader(data, chunk["span"][0] + 5)
        reader.take(reader.gamma() - 1)
        payload = (
            b"".join(core.gamma(9) + struct.pack(">II", key, amount) for key in keys)
            + b"\0"
        )
        data = data[: reader.pos] + payload + data[chunk["span"][1] :]
        path.write_bytes(data)


def loading_fixture(scenario: Scenario, job: core.Job) -> Path:
    """A reference save with a live transfer payment and no overdue link job."""
    setup: Scenario = {
        "name": scenario["name"],
        "kind": "save",
        "save": scenario["save"],
        "console": scenario["console"],
        "ticks": 8 * SNAPSHOT_TICKS,
    }
    run = job.cached_reference("stations-loading", setup)
    fixture = next(
        (
            path
            for path in run["snapshots"]
            if any(
                payment["visual_transfer"]
                for payment in core.rows(path, "CAPY").values()
            )
        ),
        None,
    )
    if run["exit"] or fixture is None:
        raise RuntimeError("reference preparation lacks active CAPY/unloading witness")
    drain: Scenario = {
        **setup,
        "save": str(fixture),
        "console": [
            "setting linkgraph.recalc_time 9000",
            *(c for c in scenario["console"] if "linkgraph.recalc_time " not in c),
        ],
        "ticks": 4 * SNAPSHOT_TICKS,
    }
    drained = job.cached_reference("stations-loading-drain", drain)

    def future_jobs(path: Path) -> bool:
        chunks = read_save(path)
        date = core.save_moment(path)[0]
        return bool(chunks["CAPY"]["elements"]) and all(
            link["join_date"] > date for link in core.rows(chunks, "LGRJ").values()
        )

    fixture = next((p for p in drained["snapshots"] if future_jobs(p)), None)
    if drained["exit"] or fixture is None:
        raise RuntimeError("reference preparation did not drain overdue link jobs")
    return fixture


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    folder = job.out / scenario["name"] / "prepare"
    folder.mkdir(parents=True, exist_ok=True)
    source = folder / "loading-input.sav"
    core.strip_glog(loading_fixture(scenario, job).read_bytes(), source)
    active_monitors(source)
    original = read_save(source)
    if not any(
        row.get(PREFIX + "loading_vehicles")
        for row in core.rows(original, "STNN").values()
    ):
        raise RuntimeError("station input lacks a real active loading queue")
    # Stop transport; the real waiting packets stay.
    changes: dict[str, dict[int, dict[str, int]]] = {
        "VEHS": {
            index: {VEHICLE + "vehstatus": vehicle[VEHICLE + "vehstatus"] | 2}
            for index, vehicle in core.rows(original, "VEHS").items()
            if vehicle["type"] == 1
        },
        "LGRP": {},
    }
    # Age only the unrestricted update of each edge, under a fresh restricted one.
    date = core.rows(original, "DATE")[0]["economy_date"]
    edges = 0
    for index, row in core.rows(original, "LGRP").items():
        for field in row:
            if field.endswith("/last_unrestricted_update"):
                restricted = field.replace(
                    "last_unrestricted_update", "last_restricted_update"
                )
                changes["LGRP"].setdefault(index, {}).update(
                    {field: date - 2000, restricted: date}
                )
                edges += 1
    if not edges:
        raise RuntimeError("station input lacks real stale-link edges")
    findings = core.findings(result)
    findings["station_edges"] = edges
    prepared = folder / "station-input.sav"
    findings["station_input"] = core.patch(source, prepared, changes)
    return {
        **scenario,
        "save": str(prepared),
        "console": [
            "setting order.gradual_loading 1",
            "setting linkgraph.recalc_time 9000",
            "setting linkgraph.recalc_interval 90",
            *(c for c in scenario["console"] if "linkgraph.recalc_" not in c),
        ],
    }


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    findings = core.findings(result)
    if counts := core.branch_witnesses(
        scenario, run, role, "station", ["stale_restrict"]
    ):
        findings[f"{mode}_{role}_station_branches"] = counts
    core.branch_witnesses(scenario, run, role, "linkgraph", ["restrict"])
    if run["snapshots"]:
        updates = sum(
            field.endswith("/last_unrestricted_update")
            for row in core.rows(run["snapshots"][-1], "LGRP").values()
            for field in row
        )
        findings[f"{mode}_{role}_station_edges"] = (findings["station_edges"], updates)
