"""Object ownership scenarios and named unchanged-original-body gap inputs."""

from collections.abc import Sequence
from itertools import product
from pathlib import Path
from typing import Literal, NotRequired

from . import core, generated
from .console_adapter import console_adapter, prepared_console
from .core import ROOT, WITNESS_ENVIRONMENT, branch_witnesses


class Scenario(core.Scenario):
    generation_owner: NotRequired[str]  # generated.Scenario's; it imports this module
    objects: NotRequired[Literal["commands", "gaps", "reload"]]
    objects_generation: NotRequired[bool]


def scenarios(soak: bool) -> list[Scenario]:
    worlds = [s for s in generated.scenarios(soak) if "settings-" in s["name"]][:4]
    return [
        {**s, "name": "objects-generation-" + str(i), "objects_generation": True}
        for i, s in enumerate(worlds)
    ] + [
        Scenario(
            name="objects-" + mode,
            kind="save",
            objects=mode,
            ticks=1,
            save=str(ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            short_checkpoint=True,
        )
        for mode in ("commands", "gaps", "reload")
    ]


def game_environment(scenario: Scenario) -> dict[str, str]:
    selected = "objects" in scenario or "objects_generation" in scenario
    return WITNESS_ENVIRONMENT if selected and scenario.get("witnesses") else {}


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(
        build,
        folder,
        env,
        ROOT / "tools/simulation/objects-console.cpp",
        "objects",
        wraps=(
            "_Z16SetModalProgressb",
            "_Z26SetGeneratingWorldProgress16GenWorldProgressj",
            "_Z31IncreaseGeneratingWorldProgress16GenWorldProgress",
            "_Z16ShowErrorMessageO13EncodedStringS0_12WarningLeveliiS0_6PoolIDIh12CompanyIDTagLh15ELh255EE",
        ),
        replace_objects=("/src/object_cmd.cpp.o", "/src/saveload/saveload.cpp.o"),
        native_test_support=True,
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
    if "objects" not in scenario:
        return scenario
    folder = out / scenario["name"] / "input"
    source, _ = core.normalize(Path(scenario["save"]), folder / "normalized")
    scenario = {**scenario, "save": str(source)}
    executables = prepared_console("objects", adapter, binaries, builds, folder, env)
    if scenario["objects"] == "gaps":
        for kind in ("valid", "header", "partial", "excess", "fixed", "riff"):
            logs: dict[str, list[str]] = {}
            probe: Scenario = {**scenario, "console": ["objects_scenario anit-" + kind]}
            runs = core.capture_pair(
                probe, executables, builds, folder, timeout, env, "anit-" + kind
            )
            for role, run in runs.items():
                logs[role] = [x for x in run["log"] if x.startswith("OBJECT ")]
                if (
                    run["exit"]
                    or len(logs[role]) != 2
                    or logs[role][-1:] != ["OBJECT animation-load-complete " + kind]
                ):
                    raise RuntimeError(f"{role}: missing actual ANIT {kind} evidence")
            if logs["reference"] != logs["candidate"]:
                raise RuntimeError(f"actual ANIT {kind} differs: {logs}")
    if scenario["objects"] != "reload":
        return {
            **scenario,
            "executables": executables,
            "console": ["objects_scenario " + scenario["objects"], "unpause"],
        }
    saves = {role: folder / role / "objects.sav" for role in executables}

    def commands(role: str) -> Scenario:
        console = [f'objects_scenario commands "{saves[role]}"', "unpause"]
        return {**scenario, "console": console}

    runs = core.capture_pair(
        commands,
        executables,
        builds,
        folder,
        timeout,
        env,
    )
    for role, capture in runs.items():
        if (
            capture["exit"]
            or not saves[role].is_file()
            or "OBJECT id-reused true" not in capture["log"]
        ):
            raise RuntimeError("object reload capture failed")
        state = [x for x in capture["log"] if x.startswith("OBJECT animation-reload ")]
        if len(state) != 1 or (
            role == "candidate" and state != core.findings(result)["saved_animation"]
        ):
            raise RuntimeError("nonempty animation reload capture differs/missing")
        core.findings(result)["saved_animation"] = state
    differences = core.compare_saves(
        saves["reference"],
        saves["candidate"],
        scenario["name"],
        10,
        core.empty_stats(),
    )
    if differences:
        raise RuntimeError(f"object reload capture differs: {differences}")
    return {
        **scenario,
        "executables": executables,
        "role_inputs": {r: {"save": str(s)} for r, s in saves.items()},
        "console": ["objects_scenario inspect", "unpause"],
    }


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if "objects_generation" in scenario:
        branches: Sequence[str] = ("generate",)
        if scenario["name"].endswith("-1"):
            branches += ("lighthouse", "transmitter")
        branch_witnesses(scenario, run, role, "object", branches)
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
        "reload": ("afterload-counts true",),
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
    if scenario["objects"] == "reload":
        state = [x for x in lines if x.startswith("OBJECT animation-reload ")]
        if state != core.findings(result)["saved_animation"]:
            raise RuntimeError(
                "animation queue/frame/bits/records/RNG changed on reload"
            )

    branches = {
        "commands": "build clear hq_grow hq_relocate area cargo hq_pass hq_mail owner colours autoslope build_above".split(),
        "gaps": ("slope_callback",),
        "reload": (),
    }[scenario["objects"]]
    branch_witnesses(scenario, run, role, "object", branches)
    if scenario["objects"] == "commands":  # Object clearing redispatches to water.
        branch_witnesses(scenario, run, role, "water_cmd", ("owner",))
