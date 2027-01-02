"""Object ownership scenarios and named unchanged-original-body gap inputs."""

from itertools import product
from pathlib import Path
from typing import Literal, NotRequired

from . import core
from .console_adapter import console_adapter, error_messages, link_target
from .core import ROOT, branch_witnesses


class Scenario(core.Scenario):
    objects: NotRequired[Literal["commands", "gaps"]]


def scenarios(soak: bool) -> list[Scenario]:
    return [
        Scenario(
            name="objects-" + mode,
            kind="save",
            objects=mode,
            ticks=1,
            save=str(ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            short_checkpoint=True,
        )
        for mode in ("commands", "gaps")
    ]


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    progress_wraps = (
        ()
        if link_target(build) == "openttd-rust"
        else (
            "_Z26SetGeneratingWorldProgress16GenWorldProgressj",
            "_Z31IncreaseGeneratingWorldProgress16GenWorldProgress",
        )
    )
    return console_adapter(
        build,
        folder,
        env,
        ROOT / "tools/simulation/objects-console.cpp",
        "objects",
        wraps=(
            *progress_wraps,
            *error_messages(build),
        ),
        replace_objects=("/src/object_cmd.cpp.o",),
        native_test_support=True,
    )


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if "objects" not in scenario:
        return scenario
    folder = job.out / scenario["name"] / "input"
    source, _ = core.normalize(Path(scenario["save"]), folder / "normalized")
    return {
        **scenario,
        "save": str(source),
        "executables": job.prepared_console("objects", adapter, folder),
        "console": ["objects_scenario " + scenario["objects"], "unpause"],
    }


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if "objects" not in scenario:
        return
    for marker in (
        "invocation-roots",
        "invocation-parent",
        "invocation-parent-callback",
        "invocation-animation",
        "invocation-complete",
        "invocation-rng",
    ):
        if sum(x.startswith("OBJECT " + marker + " ") for x in run["log"]) != 1:
            raise RuntimeError(f"{mode}/{role}: missing {marker}")
    for name in (
        "invocation-slope-reject-test",
        "invocation-slope-reject-execute",
        "invocation-autoslope-disabled",
    ):
        if sum(x.startswith("OBJECT cost " + name + " ") for x in run["log"]) != 1:
            raise RuntimeError(f"{mode}/{role}: missing real callback result {name}")
    admissions = [
        tuple(x.split()[2:5])
        for x in run["log"]
        if x.startswith("OBJECT invocation-eligibility ")
    ]
    expected_admissions = set(
        product(("1", "2"), ("false", "true"), map(str, range(8)))
    )
    if len(admissions) != 32 or set(admissions) != expected_admissions:
        raise RuntimeError(
            f"{mode}/{role}: missing actual availability admission boundaries"
        )
    required = {
        "commands": ("hq-cargo 5 2 1", "id-reused true", "water-clear 1 16 2 17 0 17"),
        "gaps": (
            "scratch-growth true true|callback-before-clear true|"
            "cleared-before-bridge true|callback-colour true|"
            "cancellation 0 true|cancellation 1 true|query-animation-order true"
        ).split("|"),
    }[scenario["objects"]]
    for text in required:
        if "OBJECT " + text not in run["log"]:
            raise RuntimeError(f"{mode}/{role}: missing object evidence: {text}")
    lines = [line for line in run["log"] if line.startswith("OBJECT ")]
    if (
        scenario["objects"] == "gaps"
        and sum(line.startswith("OBJECT query ") for line in lines) != 96
    ):
        raise RuntimeError(f"{mode}/{role}: missing object query results")
    if scenario["objects"] == "gaps":
        lifecycle = "house-replace house-clear industry-clear industry-terraform rail-remove roadstop-remove airport-remove oilrig-convert object-clear object-preserve object-remove station-preserve station-remove".split()
        rows = [
            line.split()[2:4]
            for line in lines
            if line.startswith("OBJECT animation-lifecycle ")
        ]
        expected_rows = {
            (key, phase) for key in lifecycle for phase in ("before", "after")
        }
        if (
            len(rows) != len(expected_rows)
            or {tuple(row) for row in rows} != expected_rows
        ):
            raise RuntimeError("missing/duplicate keyed animation lifecycle")
    branches = {
        "commands": "build clear hq_grow hq_relocate area cargo hq_pass hq_mail owner colours autoslope build_above".split(),
        "gaps": ("slope_callback",),
    }[scenario["objects"]]
    branch_witnesses(scenario, run, role, "object", branches)
    if scenario["objects"] == "commands":  # Object clearing redispatches to water.
        branch_witnesses(scenario, run, role, "water_cmd", ("owner",))
