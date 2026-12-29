"""Base scheduler and maintenance evidence over actual transport saves."""

from pathlib import Path
from typing import Any, NotRequired

from . import core
from .core import patch, rows

OPUS = "play-opus-55-167-002-manual"
PREFIXES = (
    "play-",
    "roads-",
    "rail-",
    "water-ferry-",
    "aircraft-",
    "effects-",
    "fleet-",
    "vehicles-",
)


COMMON = "roadveh[0]/common[0]/"
MAINTENANCE = {
    "maintenance": (
        0,
        (
            "age",
            "decay",
            "profit_age",
            "value",
            "check",
            "days",
            "started",
            "smoke",
            "delay",
            "ended",
            "countdown",
            "service",
            "percent",
        ),
    ),
    "breakdown-normal": (2, ("check", "trigger")),
    "breakdown-reduced": (1, ("check", "trigger")),
}


class Scenario(core.Scenario):
    vehicle_maintenance: NotRequired[str]
    # Other families' keys that the shared check reads.
    crash_expiry: NotRequired[str]  # roads
    effects: NotRequired[str]  # effects


def scenarios(soak: bool) -> list[Scenario]:
    del soak
    # Short typed input boundaries supplement the unchanged multi-year saves.
    breakdowns = MAINTENANCE["maintenance"][0]
    return [
        {
            "name": "vehicles-maintenance",
            "kind": "save",
            "save": str(core.ROOT / "migration/saves/opus-55-167-002.sav"),
            "vehicle_maintenance": "maintenance",
            "short_checkpoint": True,
            "ticks": 148,
            "console": [
                f"setting difficulty.vehicle_breakdowns {breakdowns}",
                "setting order.no_servicing_if_no_breakdowns 0",
                "unpause",
            ],
        }
    ]


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if "vehicle_maintenance" not in scenario:
        return scenario
    kind = scenario["vehicle_maintenance"]
    folder = job.out / scenario["name"] / "input"
    source, normalization = core.normalize(Path(scenario["save"]), folder)
    vehs = rows(source)
    if kind == "maintenance":
        # Patch four active road heads in one save for age-value, breakdown-start,
        # breakdown-countdown and service-percent instead of four separate launches.
        heads = [
            vid
            for vid, row in sorted(vehs.items())
            if row["type"] == 1 and not (row[COMMON + "vehstatus"] & 130)
        ][:4]
        if len(heads) < 4 or heads[0] != 3:
            raise RuntimeError("maintenance fixture lacks four active road heads")
        per_vehicle: dict[int, dict[str, Any]] = {
            heads[0]: {
                "age": 3659,
                "max_age": 3660,
                "economy_age": 730,
                "reliability_spd_dec": 257,
                "day_counter": 7,
                "value": 65535,
                "vehicle_flags": vehs[heads[0]][COMMON + "vehicle_flags"]
                | (1 << 8)
                | (1 << 9),
                "service_interval": 50,
                "reliability": 0,
            },
            heads[1]: {
                "breakdown_ctr": 2,
                "breakdown_delay": 2,
                "breakdowns_since_last_service": 254,
            },
            heads[2]: {
                "breakdown_ctr": 4,
                "breakdown_delay": 2,
                "breakdowns_since_last_service": 254,
            },
        }
        patch_rows = {
            vid: {COMMON + key: value for key, value in fields.items()}
            for vid, fields in per_vehicle.items()
        }
    else:
        original = vehs[3]
        if original["type"] != 1 or original[COMMON + "vehstatus"] & 130:
            raise RuntimeError("maintenance fixture is not an active road head")
        patch_rows = {
            3: {
                COMMON + key: value
                for key, value in {
                    "breakdown_ctr": 0,
                    "reliability": 0,
                    "breakdown_chance": 255,
                }.items()
            }
        }
    destination = folder / "maintenance.sav"
    record = patch(source, destination, {"VEHS": patch_rows})
    core.findings(result)["vehicle_maintenance_input"] = {
        "normalization": normalization,
        "patch": record,
    }
    return {**scenario, "save": str(destination)}


def selected(scenario: Scenario) -> bool:
    return scenario.get("name", "").startswith(PREFIXES)


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if not selected(scenario):
        return
    if scenario.get("vehicle_maintenance") == "maintenance":
        final = rows(run["snapshots"][-1])[3]
        if not (
            final[COMMON + "age"] >= 3660
            and final[COMMON + "economy_age"] > 730
            and final[COMMON + "reliability_spd_dec"] == 514
            and final[COMMON + "value"] == 65280
        ):
            raise RuntimeError("maintenance age/value boundary was not reached")
    # Only calls that return a value count in `observed_bytes`; an effect's scheduler makes none.
    required = ["outer_visits", "crossings", "scalar_read_bytes"]
    # These existing inputs already require actual expiry in semantic state.
    # Require the surrounding production scheduler to observe Tick returning false.
    if (
        scenario.get("crash_expiry") == "expiry"
        or scenario.get("effects") == "controllers"
    ):
        required.append("deleted")
    if scenario.get("name") == OPUS:
        required += [
            "visits.road",
            "days",
            "observed_bytes",
            "stations",
            "motion",
            "post_tick",
            "cargo_owner",
            "packet_lookups",
            "running_sound",
            "periodic_sound",
            "scalar_write_bytes",
        ]
    counts = core.branch_witnesses(scenario, run, role, "vehicle", required)
    if counts is None:
        return
    visits = counts["outer_visits"]
    # Post-Tick type is sampled only after survival; deleted visits remain in
    # the actual outer denominator without dereferencing a destroyed shell.
    surviving = sum(
        counts[f"visits.{kind}"]
        for kind in (
            "train",
            "road",
            "ship",
            "aircraft",
            "effect",
            "disaster",
            "end",
            "invalid",
        )
    )
    if surviving + counts["deleted"] != visits:
        raise RuntimeError("scheduler survival accounting")
    # `crossings` and `bytes` may be 0: only the warning of an old vehicle still calls C++.
    maintenance_required = (
        ["entries"]
        if scenario.get("vehicle_maintenance") or scenario["name"] == OPUS
        else []
    )
    if kind := scenario.get("vehicle_maintenance"):
        maintenance_required += list(MAINTENANCE[kind][1])
    maintenance = core.branch_witnesses(
        scenario, run, role, "vehicle_maintenance", maintenance_required
    )
    if maintenance is not None:
        core.findings(result)[f"{mode}_{role}_vehicle_maintenance"] = {
            "counts": maintenance,
            # Both selected owners' outgoing C calls. Maintenance entries count every
            # entry to a maintenance body, from the C++ facades and the Rust controllers
            # alike, so they are reported apart. Existing controller/fleet internals
            # retain their separate instrumentation.
            "selected_boundary_calls": counts["crossings"] + maintenance["crossings"],
            "selected_boundary_calls_per_outer_visit": (
                counts["crossings"] + maintenance["crossings"]
            )
            / visits,
            "maintenance_entries_per_outer_visit": maintenance["entries"] / visits,
        }
    core.findings(result)[f"{mode}_{role}_vehicle_scheduler"] = {
        "outer_visits": visits,
        "counts": counts,
        "crossings_per_outer_visit": counts["crossings"] / visits,
        "observed_bytes_per_outer_visit": counts["observed_bytes"] / visits,
        "scalar_read_bytes_per_outer_visit": counts["scalar_read_bytes"] / visits,
        "scalar_write_bytes_per_outer_visit": counts["scalar_write_bytes"] / visits,
    }
