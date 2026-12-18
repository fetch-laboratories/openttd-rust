"""Default objectives commands, unsaved results/events, semantic chunks and reload."""

from pathlib import Path
from typing import Any

from . import core
from .console_adapter import console_adapter, link_target, prepared_console


class Scenario(core.Scenario):
    objectives: bool


Run = core.Run


def scenarios(soak: bool) -> list[Scenario]:
    return [
        Scenario(
            name="objectives-native-boundaries",
            kind="save",
            objectives=True,
            save=str(core.ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            ticks=74 if soak else 1,
            short_checkpoint=True,
        )
    ]


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(
        build,
        folder,
        env,
        core.ROOT / "tools/simulation/objectives-console.cpp",
        "objectives",
        wraps=()
        if link_target(build) == "openttd-rust"
        else ("_ZN4Game8NewEventEP11ScriptEvent",),
    )


def observations(run: Run) -> list[str]:
    lines = [line for line in run["log"] if line.startswith("OBJECTIVES ")]
    required = (
        "commands-complete",
        "page-wrap 4294967295 0",
        "element-wrap 4294967295 0",
        "element-reset 0 1",
        "state-complete",
        "events-complete 6",
        "result goal-global-private false",
        "result goal-destination-refused false",
        "result page-cap-refused false",
        "result button-push-test true",
        "result button-push true",
        "result button-vehicle true",
        "result button-tile true",
        "result answer-client true",
        "result question-missing-client-test false",
        "result question-missing-client-execute true",
    )
    if run["exit"] or any(
        sum(line.startswith("OBJECTIVES " + marker) for line in lines) != 1
        for marker in required
    ):
        raise RuntimeError(
            "missing required production objectives result/event evidence"
        )
    if len([line for line in lines if line.startswith("OBJECTIVES event ")]) != 6:
        raise RuntimeError("missing ordered GS goal/button event payloads")
    return lines


def prepare(
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: core.Result,
) -> Scenario:
    if "objectives" not in scenario:
        return scenario
    folder = out / scenario["name"] / "input"
    source, _ = core.normalize(Path(scenario["save"]), folder / "normalized")
    scenario = {**scenario, "save": str(source)}
    executables = prepared_console("objectives", adapter, binaries, builds, folder, env)
    saves = {role: folder / role / "objectives.sav" for role in executables}

    def capture(role: str) -> Scenario:
        console = [f'objectives_scenario commands "{saves[role]}"', "unpause"]
        return {**scenario, "console": console}

    captures = core.capture_pair(
        capture,
        executables,
        builds,
        folder,
        timeout,
        env,
    )
    traces = {role: observations(run) for role, run in captures.items()}
    differences = core.compare_saves(
        saves["reference"],
        saves["candidate"],
        scenario["name"],
        10,
        core.empty_stats(),
    )
    if traces["reference"] != traces["candidate"] or differences:
        raise RuntimeError("objectives production results, events or save state differ")
    # Keep the independently executed original trace for #736's capture-before-retirement.
    core.findings(result)["objectives_original_trace"] = traces["reference"]
    core.findings(result)["objectives_state"] = [
        line
        for line in traces["reference"]
        if line.split()[1]
        in ("goal", "page", "element", "entry", "rng", "state-complete")
    ]
    return {
        **scenario,
        "executables": executables,
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
        "console": ["objectives_scenario inspect", "unpause"],
    }


def check(
    scenario: Scenario,
    run: Run,
    mode: core.Mode,
    role: core.Role,
    result: dict[str, Any],
) -> None:
    if "objectives" in scenario:
        lines = [line for line in run["log"] if line.startswith("OBJECTIVES ")]
        state_end = (
            lines.index("OBJECTIVES state-complete") + 1
            if "OBJECTIVES state-complete" in lines
            else 0
        )
        if not state_end or lines[:state_end] != result["objectives_state"]:
            raise RuntimeError(
                f"{mode}/{role}: missing or changed objectives reload state"
            )

        for marker in (
            "result reload-page true",
            "result reload-element true",
            "loaded-sorts ",
            "reload-complete",
        ):
            if sum(line.startswith("OBJECTIVES " + marker) for line in lines) != 1:
                raise RuntimeError(
                    f"{mode}/{role}: missing native loader sort assignment evidence"
                )
        captures = result.setdefault("objectives_reload", {})
        if captures and lines != next(iter(captures.values())):
            raise RuntimeError(
                f"{mode}/{role}: objectives reload commands/sort state differ"
            )
        captures[role] = lines
