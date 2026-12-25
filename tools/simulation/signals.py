"""Signal traversal and rail command evidence on real maps."""

from collections.abc import Mapping
from pathlib import Path
from typing import Any, NotRequired

from . import core
from .console_adapter import console_adapter, prepared_console

ADAPTER = core.ROOT / "tools/simulation/signals-console.cpp"


class Scenario(core.Scenario):
    signals: NotRequired[str]


def scenarios(soak: bool) -> list[Scenario]:
    cases: list[Scenario] = [
        {
            "name": f"signals-{year}",
            "kind": "save",
            "save": str(core.ROOT / f"migration/saves/padhattan-ridge-{year}.sav"),
            "signals": str(year),
            "ticks": (2 if soak else 1) * 365 * core.TICKS_PER_DAY
            + core.SNAPSHOT_TICKS,
            "console": ["signals_scenario ordinary", "unpause"],
        }
        for year in (1996, 2000, 2006)
    ]

    cases.append(
        {
            **cases[2],
            "name": "signals-rail-commands",
            "signals": "rail-commands",
            "ticks": 45 * core.TICKS_PER_DAY + core.SNAPSHOT_TICKS,
            "console": ["signals_scenario rail-commands", "unpause"],
        }
    )
    return cases


# Rail command owner (rail_cmd.rs) branches reached by the rail-commands scenario.
RAIL_COMMAND_BRANCHES = (
    "build_rail",
    "build_not_plain",
    "build_convert",
    "build_remove_signals",
    "build_crossing",
    "build_clear",
    "remove_rail",
    "remove_crossing",
    "remove_signal_charge",
    "remove_diagonal_crossing",
    "drag_build",
    "drag_remove",
    "drag_obstacle",
    "depot_build",
    "depot_rotate",
    "signal_build",
    "signal_convert",
    "signal_variant",
    "signal_cycle_type",
    "signal_cycle_side",
    "signal_copy",
    "signal_pbs_state",
    "signal_reserve",
    "signal_drag",
    "signal_drag_remove",
    "signal_minimise",
    "signal_autofill",
    "signal_wormhole",
    "signal_remove",
    "convert_rail",
    "convert_depot",
    "convert_wormhole",
    "convert_station_crossing",
    "convert_reroute",
    "clear_rail",
    "clear_depot",
    "owner_transfer",
    "owner_clear",
    "terraform_corner",
    "terraform_depot",
    "build_above_clear",
)


def install(scenario: Scenario, run_dir: Path) -> None:
    if "signals" in scenario:
        (run_dir / "rail-live.scr").write_text("signals_scenario rail-live\n")


def game_environment(scenario: Scenario) -> Mapping[str, str]:
    return (
        core.WITNESS_ENVIRONMENT
        if scenario.get("signals") and scenario.get("witnesses")
        else {}
    )


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    """The signal console with the road console it includes."""
    folder.mkdir(parents=True, exist_ok=True)
    source = folder / "signals-source.cpp"
    source.write_text(
        ADAPTER.read_text().replace(
            '#include "roads-console.cpp"',
            (core.ROOT / "tools/simulation/roads-console.cpp").read_text(),
        )
    )
    return console_adapter(
        build, folder, env, source, "signals", native_test_support=True
    )


def prepare(
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: core.Result,
) -> Scenario:
    if "signals" not in scenario:
        return scenario

    from .core import normalize

    folder = out / scenario["name"] / "input"
    source, record = normalize(Path(scenario["save"]), folder / "normalized")
    core.findings(result)["signals_input"] = record
    executables = prepared_console("signals", adapter, binaries, builds, folder, env)
    if binaries["reference"] == binaries["candidate"]:
        # Reuse the identical reference adapter in --self. Distinct output paths
        # would incorrectly make the core expect Rust-only branch witnesses.
        executables["candidate"] = executables["reference"]
    return {**scenario, "save": str(source), "executables": executables}


def boundary_profile(counts: dict[str, int] | None) -> dict[str, Any] | None:
    if counts is None:
        return None
    total = sum(
        counts[name]
        for name in (
            "entries",
            "services",
            "context_acquisitions",
            "occupancy_accessors",
        )
    )
    copied = counts["bytes"] + counts["context_bytes"] + counts["occupancy_accessors"]
    return {
        "counts": counts,
        "total_crossings": total,
        "returned_bytes": copied,
        "top_level_services_per_tile": counts["services"] / counts["tiles"]
        if counts["tiles"]
        else None,
        "total_crossings_per_tile": total / counts["tiles"]
        if counts["tiles"]
        else None,
        "total_crossings_per_update": total / counts["updates"]
        if counts["updates"]
        else None,
        "returned_bytes_per_tile": copied / counts["tiles"]
        if counts["tiles"]
        else None,
        "returned_bytes_per_update": copied / counts["updates"]
        if counts["updates"]
        else None,
        "scope": "ordinary facade entries, signal world services, context acquisitions through the native GetRustSignalContext getter (signal::context reads the command tables uncounted), direct occupancy GetTrack reads; returned typed records/context/scalars include padding; excludes call arguments and witness reporting; counters disabled during timing",
    }


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if "signals" not in scenario or run["exit"] or not run["snapshots"]:
        return
    if scenario["signals"] == "rail-commands":
        lines = [line for line in run["log"] if line.startswith("RAILCMD ")]
        if len(lines) < 150 or not any("live-reserved" in line for line in lines):
            result["problems"].append(f"{mode}/{role}: missing rail command results")
        core.branch_witnesses(scenario, run, role, "rail_cmd", RAIL_COMMAND_BRANCHES)
        return
    if not any(line.startswith("SIGNALS cost convert true ") for line in run["log"]):
        result["problems"].append(f"{mode}/{role}: missing signal conversions")
    from .rails import vehicle_rows

    positions: dict[int, set[tuple[int, int, int]]] = {}
    for path in [Path(scenario["save"]), *run["snapshots"]]:
        for vehicle, row in vehicle_rows(path).items():
            if row["type"] == 0:
                positions.setdefault(vehicle, set()).add(
                    (row["tile"], row["x_pos"], row["y_pos"])
                )
    moving = [vehicle for vehicle, poses in positions.items() if len(poses) > 1]
    if not moving:
        result["problems"].append(
            f"{mode}/{role}: signal fixture has no actual train movement"
        )
    core.findings(result)[f"{mode}_{role}_signals_moving"] = moving
    counts = core.branch_witnesses(
        scenario,
        run,
        role,
        "signal",
        (
            "updates",
            "tiles",
            "changed",
            "train",
            "depot",
            "split",
            "pbs",
            "multi_enter",
            "exit",
            "green_exit",
            "station",
            "reserved_skip",
            "combo",
            "propagate",
            *(("crossing",) if scenario["signals"] in ("2000", "2006") else ()),
            *(("wormhole",) if scenario["signals"] == "2006" else ()),
        ),
    )
    if counts is not None:
        core.findings(result)[mode + "_signals_profile"] = boundary_profile(counts)
