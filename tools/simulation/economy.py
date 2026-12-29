"""Cargo payment/delivery evidence using the existing road corpus."""

import hashlib
import struct
from collections.abc import Iterable
from pathlib import Path
from typing import NotRequired, cast

from . import core
from .core import (
    ROOT,
    SNAPSHOT_TICKS,
    Chunks,
    Field,
    field_spans,
    read_save,
    rows,
    run_game,
)
from .play_saves import DISTRIBUTIONS


class Scenario(core.Scenario):
    economy: NotRequired[str]
    engines: NotRequired[str]


def scenarios(soak: bool) -> list[Scenario]:
    del soak
    return [
        {
            "name": "economy-stockpile",
            "kind": "save",
            "save": str(ROOT / "migration/saves/grok-159-001.sav"),
            "snapshot_minimum": 0,
            "short_checkpoint": True,
            "console": [
                "setting order.gradual_loading 0",
                *DISTRIBUTIONS["manual"],
            ],
            "economy": "stockpile",
            "ticks": 32,
        }
    ]


def pending(chunks: Chunks) -> int | None:
    """Actual unloading coal vehicle with a live payment, not a synthetic packet."""
    vehicles = rows(chunks, "VEHS")
    for payment in rows(chunks, "CAPY").values():
        index = payment["front"] - 1
        v = vehicles[index]
        prefix = "roadveh[0]/common[0]/"
        if (
            v.get(prefix + "cargo_type") == 1
            and v[prefix + "cargo.action_counts"][1] > 5
        ):
            return index
    return None


def active_monitors(
    path: Path, cargoes: Iterable[int] = (0, 1), amount: int = 0
) -> None:
    """Register cargo 0/1 town/industry monitors through the real modern loader."""
    from .core import gamma

    chunks = read_save(path)
    keys = sorted(
        (company << 25) | (cargo << 19) | (industry << 16) | index
        for company in rows(chunks, "PLYR")
        for cargo in cargoes
        for industry, cid in ((0, "CITY"), (1, "INDY"))
        for index in rows(chunks, cid)
    )
    data = path.read_bytes()
    for cid in ("CMDL", "CMPU"):
        chunk = read_save(path)[cid]
        reader = core.Reader(data, chunk["span"][0] + 5)
        reader.take(reader.gamma() - 1)
        payload = (
            b"".join(gamma(9) + struct.pack(">II", key, amount) for key in keys) + b"\0"
        )
        data = data[: reader.pos] + payload + data[chunk["span"][1] :]
        path.write_bytes(data)


def _prepare_fixture(scenario: Scenario, job: core.Job) -> tuple[Path, Scenario]:
    mode = scenario["economy"]
    base_console = (
        DISTRIBUTIONS["manual"] if mode == "stockpile" else scenario["console"]
    )
    key_material = f"{Path(scenario['save']).name}|{base_console}"
    key = "economy-" + hashlib.sha256(key_material.encode()).hexdigest()[:12]
    setup: Scenario = {
        "name": scenario["name"],
        "kind": "save",
        "save": scenario["save"],
        "console": base_console,
        "ticks": 8 * SNAPSHOT_TICKS,
    }
    run = job.cached_reference(key, setup)
    candidates = [p for p in run["snapshots"] if read_save(p)["CAPY"]["elements"]]

    def witness(path: Path) -> bool:
        chunks = read_save(path)
        if mode == "stockpile":
            return pending(chunks) is not None
        field = "visual_transfer" if mode == "cargodist" else "route_profit"
        return any(payment[field] != 0 for payment in rows(chunks, "CAPY").values())

    fixture = next((p for p in candidates if witness(p)), None)
    if run["exit"] or fixture is None:
        raise RuntimeError("reference preparation lacks active CAPY/unloading witness")
    if mode != "cargodist":
        return fixture, scenario
    drain_console = [
        "setting linkgraph.recalc_time 9000",
        *(c for c in scenario["console"] if "linkgraph.recalc_time " not in c),
    ]
    drain: Scenario = {
        "name": scenario["name"],
        "kind": "save",
        "save": str(fixture),
        "console": drain_console,
        "ticks": 4 * SNAPSHOT_TICKS,
    }
    drained = job.cached_reference(key + "-drain", drain)

    def future_jobs(path: Path) -> list[tuple[int, core.Buffer]] | bool:
        chunks = read_save(path)
        date = core.save_moment(path)[0]
        return chunks["CAPY"]["elements"] and all(
            link["join_date"] > date for link in rows(chunks, "LGRJ").values()
        )

    fixture = next((p for p in drained["snapshots"] if future_jobs(p)), None)
    if drained["exit"] or fixture is None:
        raise RuntimeError("reference preparation did not drain overdue link jobs")
    rest = [
        c
        for c in scenario["console"]
        if not any(
            k in c for k in ("linkgraph.recalc_time ", "linkgraph.recalc_interval ")
        )
    ]
    return fixture, {
        **scenario,
        "console": [
            "setting linkgraph.recalc_time 9000",
            "setting linkgraph.recalc_interval 90",
            *rest,
        ],
    }


def _apply_economy_patches(
    original: Chunks,
    source: bytes,
    data: bytearray,
    edits: list[tuple[str, int, str, int]],
) -> list[tuple[str, int, str, int]]:
    for cid, index, field, value in edits:
        chunk = original[cid]
        body = dict(chunk["elements"])[index]
        begin, end, kind = field_spans(body, cast(list[Field], chunk["header"]))[field]
        if source.count(body, *chunk["span"]) != 1:
            raise RuntimeError("ambiguous economy input row")
        start = source.index(body, *chunk["span"]) + begin
        fmt, _ = core.FILE_TYPES[kind & 15]
        encoded = struct.pack(fmt, value)
        if len(encoded) != end - begin:
            raise RuntimeError("economy patch width mismatch")
        data[start : start + len(encoded)] = encoded
    return edits


def _patch_stockpile(
    original: Chunks, source: bytes, data: bytearray, result: core.Result
) -> list[tuple[str, int, str, int]]:
    # Reloaded overdue link jobs can consume the null driver's entire short
    # unload window while waiting for worker threads. Move their input join
    # dates together, retaining relative order, beyond this checkpoint.
    edits: list[tuple[str, int, str, int]] = [
        ("LGRJ", index, "join_date", link["join_date"] + 32)
        for index, link in rows(original, "LGRJ").items()
    ]
    front = pending(original)
    prefix = "roadveh[0]/common[0]/"
    # Stop other transport vehicles, make this real staged unload immediate,
    # and leave exactly five units of capacity in every industry's stockpile.
    for i, v in rows(original, "VEHS").items():
        if v.get("type") == 1:
            edits.append(
                ("VEHS", i, prefix + "load_unload_ticks", 1)
                if i == front
                else ("VEHS", i, prefix + "vehstatus", v[prefix + "vehstatus"] | 2)
            )
    for i, industry in rows(original, "INDY").items():
        edits.append(("INDY", i, "was_cargo_delivered", 0))
        edits.extend(
            ("INDY", i, field, 65530)
            for field in industry
            if field.startswith("accepted[")
            and field.endswith("/waiting")
            and "/history" not in field
        )
    core.findings(result)["stockpile_front"] = front
    return _apply_economy_patches(original, source, data, edits)


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if "economy" not in scenario:
        return scenario
    fixture, scenario = _prepare_fixture(scenario, job)
    original = read_save(fixture)
    source = fixture.read_bytes()
    data = bytearray(source)
    patches = (
        _patch_stockpile(original, source, data, result)
        if scenario["economy"] == "stockpile"
        else []
    )
    out_dir = job.out / scenario["name"] / "prepare"
    out_dir.mkdir(parents=True, exist_ok=True)
    normalized = out_dir / "economy-input.sav"
    core.strip_glog(data, normalized)
    active_monitors(normalized)
    core.findings(result)["economy_input"] = {
        "reference_sha256": hashlib.sha256(source).hexdigest(),
        "normalized_sha256": hashlib.sha256(normalized.read_bytes()).hexdigest(),
        "payments": rows(original, "CAPY"),
        "patches": patches,
    }
    if scenario["economy"] == "stockpile":
        from .engines import adapter

        scenario = {
            **scenario,
            "executables": job.prepared_console(
                "engines", adapter, normalized.parent / "monitors"
            ),
        }
    return {**scenario, "save": str(normalized)}


def check_industry_history(
    saved: list[Chunks], mode: core.Mode, role: core.Role, result: core.Result
) -> None:
    industry_rows = [rows(chunks, "INDY") for chunks in saved]
    transported = max(
        (
            value
            for sample in industry_rows
            for row in sample.values()
            for key, value in row.items()
            if key.endswith("/transported")
        ),
        default=0,
    )
    accepted = max(
        (
            value
            for sample in industry_rows
            for row in sample.values()
            for key, value in row.items()
            if key.startswith("accepted[") and key.endswith("/accepted")
        ),
        default=0,
    )
    if transported == 0 or accepted == 0:
        result["problems"].append(f"{mode}/{role}: no transported/accepted history")


def _check_monitors(
    initial: Chunks, final: Chunks, mode: core.Mode, role: core.Role
) -> dict[str, dict[str, int]]:
    counts: dict[str, dict[str, int]] = {}
    for cid in ("CMDL", "CMPU"):
        before, after = rows(initial, cid), rows(final, cid)
        changed = sum(row["amount"] != before[i]["amount"] for i, row in after.items())
        if not before or not after or not changed:
            raise RuntimeError(f"{mode}/{role}: {cid} lacks active changed monitors")
        counts[cid] = {
            "registered": len(after),
            "changed": changed,
            "amount": sum(row["amount"] for row in after.values()),
        }
    return counts


def _check_stockpile(
    scenario: Scenario,
    run: core.Run,
    final: Chunks,
    context: tuple[core.Mode, core.Role],
    result: core.Result,
) -> None:
    import migration

    mode, role = context
    capture = run["dir"] / "immediate.sav"
    executable = scenario["executables"][role]
    reload: Scenario = {
        **scenario,
        "save": str(run["snapshots"][-1]),
        "ticks": 1,
        "console": [f'engines_scenario monitors-capture "{capture}"'],
    }
    loaded = run_game(
        reload,
        executable,
        executable.parent,
        run["dir"] / "reload",
        120,
        migration.environment(),
        False,
    )
    if loaded["exit"] or "MONITOR captured true" not in loaded["log"]:
        raise RuntimeError("positive monitor reload failed")
    for cid in ("CMDL", "CMPU"):
        before = {v["number"]: v["amount"] for v in rows(final, cid).values()}
        after = {
            v["number"]: v["amount"] for v in rows(read_save(capture), cid).values()
        }
        if before != after or not any(after.values()):
            raise RuntimeError("immediate monitor reload changed " + cid)
    core.findings(result)[f"{mode}_{role}_monitor_reload"] = True
    delivered = [i for i in rows(final, "INDY").values() if i["was_cargo_delivered"]]
    if not delivered or not any(i.get("accepted[0]/waiting") == 0 for i in delivered):
        result["problems"].append(f"{mode}/{role}: no near-full stockpile flush")
    # The pending coal packet has more than five pieces; only five can fit.
    old = rows(read_save(Path(scenario["save"])), "PLYR")
    new = rows(final, "PLYR")
    delta = sum(
        v["cur_economy[0]/delivered_cargo"][1]
        - old[i]["cur_economy[0]/delivered_cargo"][1]
        for i, v in new.items()
    )
    if delta != 5:
        result["problems"].append(
            f"{mode}/{role}: expected partial acceptance 5, saw {delta}"
        )
    core.findings(result)[f"{mode}_{role}_partial_acceptance"] = delta


def _check_cargodist(
    initial: Chunks,
    saved: list[Chunks],
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    # In this vanilla fixture new packets have zero feeder share; split/merge
    # preserves total credit and delivery removes it. A net increase requires
    # new PayTransfer credit, rather than merely inheriting loaded shares.
    def feeder(chunks: Chunks) -> int:
        return sum(p["feeder_share"] for p in rows(chunks, "CAPA").values())

    credit_states = [initial, *saved]
    if any(
        packet["feeder_share"] < 0
        for chunks in credit_states
        for packet in rows(chunks, "CAPA").values()
    ):
        result["problems"].append(
            f"{mode}/{role}: negative feeder credit invalidates transfer witness"
        )
    before = feeder(credit_states[0])
    after = max(feeder(chunks) for chunks in saved)
    core.findings(result)[f"{mode}_{role}_feeder_credit"] = {
        "before": before,
        "after": after,
    }
    if after <= before:
        result["problems"].append(
            f"{mode}/{role}: no new transfer credit ({before} -> {after})"
        )


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if "economy" not in scenario or not run["snapshots"]:
        return
    saved = [read_save(p) for p in run["snapshots"]]
    initial = read_save(Path(scenario["save"]))
    core.findings(result)[f"{mode}_{role}_monitors"] = _check_monitors(
        initial, saved[-1], mode, role
    )
    if scenario["economy"] == "stockpile":
        _check_stockpile(scenario, run, saved[-1], (mode, role), result)
        return
    payments = [p for c in saved for p in rows(c, "CAPY").values()]

    def delivered(chunks: Chunks) -> int:
        return sum(
            sum(value)
            for company in rows(chunks, "PLYR").values()
            for field, value in company.items()
            if field.endswith("/delivered_cargo")
        )

    delivered_delta = delivered(saved[-1]) - delivered(initial)
    if not any(p["route_profit"] != 0 for p in payments) and delivered_delta <= 0:
        result["problems"].append(f"{mode}/{role}: no final delivery payment")
    if scenario["economy"] == "cargodist":
        _check_cargodist(initial, saved, mode, role, result)
    core.findings(result).update(
        {
            f"{mode}_{role}_payment_samples": len(payments),
            f"{mode}_{role}_delivered_delta": delivered_delta,
        }
    )
    check_industry_history(saved, mode, role, result)
