"""Construction of the road crash saves."""

import hashlib
import json
import shutil
from pathlib import Path
from types import ModuleType
from typing import NotRequired, cast

from . import continuation, core
from .core import ROOT, copy_runtime, decode_element, patch, read_save

COMMON = "roadveh[0]/common[0]/"


class Scenario(core.Scenario):
    road_setup: NotRequired[str]


def install(scenario: Scenario, run_dir: Path) -> None:
    """The setup AI of prepare_crossing's unnamed game."""
    if setup := scenario.get("road_setup"):
        ai = core.install_ai(
            scenario, run_dir, "road-crossing", f'ROAD_SETUP <- "{setup}";\n'
        )
        shutil.copy2(ai / "setup.nut", ai / "main.nut")


def prepare_crossing(migration: ModuleType, out: Path, operation: str) -> None:
    """Freeze reference-built road crash fixtures through ordinary commands."""
    runtime = out / "reference-runtime"
    with migration.reference_lock(shared=True):
        continuation.native_inputs(migration.REFERENCE_BUILD)
        binary = copy_runtime(
            migration.REFERENCE_BUILD, migration.REFERENCE_BUILD / "openttd", runtime
        )
    scripts = out / "road-scenario-ai"
    shutil.copytree(ROOT / "tools/road-scenario-ai", scripts)
    source = ROOT / "migration/saves/water-ferry.sav"
    preparation = None
    fixture_source = source
    if operation == "flooding":
        # Keep the existing 18 passengers aboard during construction. Postpone
        # loaded link jobs: overdue ones can spend every null-driver iteration
        # waiting for threads.
        unpacked_source = out / "water-ferry-unpacked.sav"
        unpacked_source.write_bytes(core.uncompressed(source.read_bytes()))
        chunks = read_save(unpacked_source)
        fixture_source = out / "setup-input.sav"
        preparation = patch(
            unpacked_source,
            fixture_source,
            {
                "VEHS": {21: {COMMON + "vehstatus": 10}},
                "LGRJ": {
                    index: {
                        "join_date": cast(
                            core.Row, decode_element(chunks["LGRJ"], body)
                        )["join_date"]
                        + 32
                    }
                    for index, body in chunks["LGRJ"]["elements"]
                },
            },
        )
    # A preparation game outside the scenario list: install its setup AI explicitly.
    scenario = cast(
        Scenario,
        {
            "kind": "save",
            "save": str(fixture_source),
            "ticks": 1000,
            "road_setup": operation,
            "scenario_ai": str(scripts),
            "console": ["unpause"],
        },
    )
    plan = core.prepare_game(
        scenario,
        binary,
        runtime,
        out / "built",
        1200,
        migration.environment(),
        False,
    )
    install(scenario, plan["dir"])
    run = core.read_game(core.execute_game(plan))
    marker = "ROAD-FLOOD-BUILT " if operation == "flooding" else "ROAD-CROSSING-BUILT "
    markers = [line.split(marker, 1)[1] for line in run["log"] if marker in line]
    expected = ["1201"] if operation == "flooding" else ["10005 1"]
    if run["exit"] != 0 or markers != expected or not run["snapshots"]:
        raise RuntimeError("reference road crash construction failed")
    destination = ROOT / "migration/saves" / f"road-{operation}.sav"
    unpacked_dest = out / f"road-{operation}-unpacked.sav"
    record = patch(run["snapshots"][-1], unpacked_dest, {})
    record["uncompressed_sha256"], record["sha256"] = core.compress_ottx(
        unpacked_dest.read_bytes(), destination
    )
    if destination.stat().st_size >= 1_000_000:
        raise RuntimeError("road crossing exceeds committed-save budget")
    record["raw_sha256"] = record["source_sha256"]
    record.update(
        baseline=migration.BASELINE,
        committed_source="migration/saves/water-ferry.sav",
        source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),
        setup_files={
            p.name: hashlib.sha256(p.read_bytes()).hexdigest()
            for p in sorted(scripts.glob("*.nut"))
        },
        setup={
            key: value
            for key, value in scenario.items()
            if key not in ("scenario_ai", "save")
        },
        setup_markers=markers,
    )
    record.pop("source", None)
    if preparation is not None:
        preparation["source"] = "migration/saves/water-ferry.sav"
        record["preparation"] = preparation
    destination.with_suffix(".json").write_text(json.dumps(record, indent=2) + "\n")
    print(f"Prepared {destination}; construction evidence: {out}")


if __name__ == "__main__":
    import sys

    import migration

    if sys.argv[1:] not in (["--prepare-crossing"], ["--prepare-flooding"]):
        raise SystemExit(
            "usage: PYTHONPATH=tools python3 -m simulation.roads --prepare-{crossing,flooding}"
        )
    operation = sys.argv[1].removeprefix("--prepare-")
    out = migration.LOCAL / f"road-{operation}-preparation"
    if out.exists():
        raise SystemExit(f"retain or remove previous preparation first: {out}")
    out.mkdir(parents=True)
    migration.COMMON_LOCAL.mkdir(parents=True, exist_ok=True)
    prepare_crossing(migration, out, operation)
