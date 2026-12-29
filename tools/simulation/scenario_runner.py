"""Run scenario pairs and collect their semantic observations."""

import functools
import json
import shutil
import statistics
import time
from collections.abc import Callable, Mapping
from dataclasses import asdict
from pathlib import Path
from typing import Any, cast

from .configuration import configuration
from .console_settings import setting_line
from .game import (
    EXIT_STATUS,
    SANITIZER_ROLE,
    Job,
    cache_warnings,
    log_lines,
    prepare_scenario,
    run_game,
)
from .instructions import Profiling
from .models import (
    CANDIDATE_BOTH,
    ROLES,
    ROOT,
    Check,
    Mode,
    Result,
    Role,
    Run,
    Scenario,
    empty_stats,
    findings,
)
from .registry import Hook, hook_modules, sanitized
from .savegame import (
    Row,
    compare_saves,
    decode_element,
    first_difference,
    read_save,
    save_moment,
)

GameRunner = Callable[..., Run]


def setting_problems(scenario: Scenario, runs: Mapping[Role, Run]) -> list[str]:
    """Each console setting line that had no effect in a run's first snapshot, which
    is the exit save where no periodic save is written: console output is invisible
    without a GUI. Values must be written as PATS stores them (numbers, not
    true/false or names), and only saved game settings qualify."""
    lines = [
        found for line in scenario.get("console", []) if (found := setting_line(line))
    ]
    problems = []
    for role, run in runs.items():
        if not lines or not run["snapshots"]:
            continue
        first = run["snapshots"][0]
        chunk = read_save(first)["PATS"]
        saved = cast(Row, decode_element(chunk, chunk["elements"][0][1]))
        problems += [
            f"{role}: {key} is {saved.get(key)}, not {value}, in {first.name}"
            for key, value in lines
            if str(saved.get(key)) != value
        ]
    return problems


def played(scenario: Scenario, desync: bool) -> Scenario:
    """The scenario at the length of its mode."""
    if not desync or "checked_ticks" not in scenario:
        return scenario
    return {**scenario, "ticks": scenario["checked_ticks"]}


def failures(mode: Mode, logged: bool, runs: Mapping[Role, Run]) -> list[str]:
    """A game that failed, or whose command log the harness does not find: two missing
    logs would compare equal."""
    return [
        f"{mode}: {role} exited with {run['exit']}"
        if run["exit"] != 0
        else f"{mode}: {role} has no command log"
        for role, run in runs.items()
        if run["exit"] != 0 or (logged and not run["trace"])
    ]


def candidate_both_warnings(
    mode: Mode, runs: Mapping[Role, Run], env: Mapping[str, str]
) -> list[str]:
    """Fail CANDIDATE_BOTH=1 runs on any candidate cache warning."""
    if env.get(CANDIDATE_BOTH) != "1":
        return []
    return [
        f"{mode}: {role} logged {warnings[0]!r}"
        for role, run in runs.items()
        if (warnings := cache_warnings(run["trace"]))
    ]


def scenario_modes(
    scenario: Scenario, benchmark_repetitions: int = 0
) -> tuple[tuple[Mode, bool], ...]:
    """Which execution modes `scenario` needs.

    Multi-tick scenarios run both `snapshots` (`desync=3`, verifying caches
    every tick and writing periodic checkpoints) and `plain` (cached pathing
    and uninstrumented speed). Prepare-only scenarios finish all comparisons in
    `prepare()` and need no dummy game runs; paused `draw` scenarios run only
    `plain` (preserving `plain_speed` for speed anchors); `gui` and 1-tick
    scenarios run only `snapshots` (keeping `CheckCaches` and
    `commands-out.log` without repeating identical runs).
    """
    if benchmark_repetitions:
        return (("plain", False),) * benchmark_repetitions
    if scenario.get("prepare_only"):
        return ()
    if scenario.get("draw"):
        return (("plain", False),)
    if "gui" in scenario or scenario.get("ticks") == 1:
        return (("snapshots", True),)
    return (("snapshots", True), ("plain", False))


def exit_save_problems(
    scenario: Scenario, mode: Mode, exits: list[Path | None]
) -> list[str]:
    if scenario.get("saveless"):
        return [f"{mode}: an exit save was written"] if any(exits) else []
    return [] if all(exits) else [f"{mode}: an exit save is missing"]


def _recorded_role(folder: Path, builds: Mapping[str, Path]) -> Role | None:
    marker = folder / SANITIZER_ROLE
    if marker.is_file():
        value = marker.read_text().strip()
        if value in ROLES:
            return value
    status = folder / EXIT_STATUS
    if status.is_file() and builds["reference"] != builds["candidate"]:
        build = json.loads(status.read_text()).get("build")
        for role in ROLES:
            if build == str(builds[role]):
                return role
    return None


def _prepare_role(
    path: Path, scenario_dir: Path, builds: Mapping[str, Path]
) -> Role | None:
    """Role that produced a preparation artifact under `scenario_dir`, or None."""
    parts = path.relative_to(scenario_dir).parts
    if not parts or parts[0] in ("snapshots", "plain"):
        return None
    if (recorded := _recorded_role(path, builds)) is not None:
        return recorded
    for part in reversed(parts):
        for role in ROLES:
            if part == role or part.startswith(f"{role}-"):
                return role
    return None


def _ensure_sanitizer_roles(sanitizer_reports: dict[str, Any]) -> None:
    from . import sanitizers

    for role in ROLES:
        sanitizer_reports.setdefault(role, sanitizers.Findings())


def _collect_prepare_log(
    log: Path,
    role: Role,
    roots: tuple[Path, Path],
    builds: tuple[Path, Path],
    sanitizer_reports: dict[str, Any],
) -> None:
    from . import sanitizers

    _ensure_sanitizer_roles(sanitizer_reports)
    found = sanitizer_reports[role]
    lines = log_lines(log.parent)
    for key, text in sanitizers.split_log(lines, roots, builds)[1].reports.items():
        found.add(key, text)
    for line in log.read_text(errors="replace").splitlines():
        if sanitizers.RUST_CHECK in line:
            found.add(f"Rust {line.strip()}", line)


def _collect_prepare_sanitizer_reports(
    scenario_dir: Path,
    sanitizer_reports: dict[str, Any],
    builds: Mapping[str, Path],
) -> None:
    """Harvest sanitizer reports left by `prepare()` games under `scenario_dir`."""
    if not sanitized() or not scenario_dir.is_dir():
        return
    from . import sanitizers

    config = configuration()
    roots = (config.reference.resolve(), ROOT)
    build_roots = (config.reference_build, config.candidate_build)
    for log in sorted(scenario_dir.rglob("stderr.log")):
        if (role := _prepare_role(log.parent, scenario_dir, builds)) is not None:
            _collect_prepare_log(log, role, roots, build_roots, sanitizer_reports)
    for reported in sorted(scenario_dir.rglob(sanitizers.REPORTS)):
        if (
            reported.is_dir()
            and (role := _prepare_role(reported.parent, scenario_dir, builds))
            is not None
        ):
            _ensure_sanitizer_roles(sanitizer_reports)
            sanitizers.file_findings(
                reported.parent, roots, sanitizer_reports[role], build_roots
            )


def _record_sanitizer(sanitizer_reports: dict[str, Any], role: Role, run: Run) -> None:
    if run.get("sanitizer") is not None:
        from .sanitizers import Findings

        found = sanitizer_reports.setdefault(role, Findings())
        for key, text in run["sanitizer"].reports.items():
            found.add(key, text)


def _maybe_recheck_gui_reference(
    scenario: Scenario,
    runs: Mapping[Role, Run],
    mode: Mode,
    result: Result,
    rerun: Callable[[], Run],
) -> Run | None:
    if (
        "gui" not in scenario
        or runs["reference"]["exit"] != 0
        or runs["candidate"]["exit"] != 0
    ):
        return None
    from . import gui

    return gui.recheck_reference(
        cast(gui.Scenario, scenario), runs, mode, result, rerun
    )


def run_scenario(
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    limit: int,
    timeout: int,
    env: dict[str, str],
    benchmark_repetitions: int = 0,
    instructions: bool | Profiling = False,
    *,
    game_runner: GameRunner | None = None,
    prepared: bool = False,
) -> Result:
    """Run both binaries twice (with and without desync snapshots) and compare.

    The child launcher denies worker threads, selecting the original synchronous
    fallback for link graph computation. No wall-time-dependent join pauses
    consume null-driver iterations, so every save and complete log is compared."""
    if instructions:
        benchmark_repetitions = 1
    name = scenario["name"]
    started = time.monotonic()
    result: Result = {
        "scenario": name,
        "plain_speed": {"samples": [], "median_candidate_reference_ratio": None},
        "differences": [],
        "problems": [],
        "notes": [],
        "snapshots": 0,
        "stats": empty_stats(),
    }
    sanitizer_reports: dict[str, Any] = {}
    runs: dict[Role, Run] = {}

    def compare(mode: Mode, snapshot: str) -> None:
        records = compare_saves(
            next(p for p in runs["reference"]["snapshots"] if p.name == snapshot),
            next(p for p in runs["candidate"]["snapshots"] if p.name == snapshot),
            limit,
            result["stats"],
        )
        for record in records:
            record["snapshot"] = f"{mode}/{snapshot}"
            result["differences"].append(record)

    try:
        if not prepared:
            job = Job(
                binaries,
                builds,
                out,
                timeout,
                env,
                benchmark=bool(benchmark_repetitions),
            )
            scenario = prepare_scenario(scenario, job, result)
        result["requested_ticks"] = scenario["ticks"]
        # Only a distinct candidate counts branches, or the candidate role of a
        # reference stop's second pass; timed runs keep counters off.
        scenario = {
            **scenario,
            "witnesses": not benchmark_repetitions
            and (
                binaries["candidate"] != binaries["reference"]
                or env.get(CANDIDATE_BOTH) == "1"
            ),
        }

        def run_role(role: Role, run_dir: Path, mode_desync: bool) -> Run:
            return (game_runner or run_game)(
                cast(
                    Scenario,
                    dict(
                        played(scenario, mode_desync),
                        **scenario.get("role_inputs", {}).get(role, {}),
                        witnesses=scenario["witnesses"] and role == "candidate",
                    ),
                ),
                scenario.get("executables", binaries)[role],
                builds[role],
                run_dir,
                timeout,
                env,
                mode_desync,
                isolate=bool(benchmark_repetitions),
                **cast(
                    dict[str, Any],
                    {"instructions": instructions} if instructions else {},
                ),
            )

        modes = scenario_modes(scenario, benchmark_repetitions)
        for index, (mode, desync) in enumerate(modes):
            runs = {
                role: run_role(role, out / name / mode / role, desync) for role in ROLES
            }
            logged = desync and not scenario.get("gameless", False)
            result["problems"] += failures(
                mode, logged, runs
            ) + candidate_both_warnings(mode, runs, env)
            for role, run in runs.items():
                _record_sanitizer(sanitizer_reports, role, run)
                # A failed game lacks what its checks read; its exit is recorded, and
                # a module may say more in `failed`.
                hook: Hook = "check" if run["exit"] == 0 else "failed"
                for module in hook_modules(scenario, hook):
                    cast(Check, getattr(module, hook))(
                        scenario, run, mode, role, result
                    )
                findings(result)[f"{mode}_{role}_seconds"] = run["seconds"]
            if (
                not benchmark_repetitions
                and not instructions
                and binaries["candidate"] != binaries["reference"]
                and (
                    rechecked := _maybe_recheck_gui_reference(
                        scenario,
                        runs,
                        mode,
                        result,
                        functools.partial(
                            run_role,
                            "reference",
                            out / name / mode / "reference-recheck",
                            desync,
                        ),
                    )
                )
                is not None
            ):
                _record_sanitizer(sanitizer_reports, "reference", rechecked)
            exits = [
                runs[role]["snapshots"][-1]
                if runs[role]["snapshots"]
                and runs[role]["snapshots"][-1].name == "exit.sav"
                else None
                for role in ("reference", "candidate")
            ]
            clean = all(exits) and all(run["exit"] == 0 for run in runs.values())
            moments = [save_moment(path) if path else None for path in exits]
            findings(result)[f"{mode}_end_moments"] = moments
            same_end = clean and moments[0] == moments[1]
            result["problems"] += exit_save_problems(scenario, mode, exits)
            periodic = [
                [p.name for p in runs[role]["snapshots"] if p.name != "exit.sav"]
                for role in ("reference", "candidate")
            ]
            if periodic[0] != periodic[1]:
                result["problems"].append(
                    f"{mode}: snapshot dates differ: {first_difference(*periodic)}"
                )
            common = sorted(set(periodic[0]) & set(periodic[1]))
            if mode == "snapshots" or (index == 0 and not benchmark_repetitions):
                result["snapshots"] = len(common) + bool(same_end)
                if len(common) < scenario.get(
                    "snapshot_minimum",
                    0 if scenario.get("short_checkpoint") else 2,
                ):
                    result["problems"].append(
                        "fewer than the required periodic snapshots were written"
                    )
                result["problems"] += setting_problems(scenario, runs)
            for snapshot in common:
                compare(mode, snapshot)
                if result["differences"]:
                    break  # Later snapshots only repeat the first divergence.
            findings(result)[f"{mode}_exit_compared"] = bool(all(exits))
            if all(exits):
                compare(mode, "exit.sav")
            if all(exits) and moments[0] != moments[1]:
                result["problems"].append(
                    f"{mode}: runs ended at different moments: "
                    f"{moments[0]} vs {moments[1]}"
                )
            # The trace holds each command and each cache that failed its check, which
            # the game repairs before a save could show it.
            for label in ("trace", "log", "stdout"):
                a, b = (
                    runs[role]["stdout"].splitlines()
                    if label == "stdout"
                    else runs[role][label]
                    for role in ROLES
                )
                if a != b:
                    index, ref_line, cand_line = first_difference(a, b)
                    result["differences"].append(
                        {
                            "snapshot": f"{mode}/{label}",
                            "chunk": "",
                            "element": str(index + 1),
                            "field": "line",
                            "reference": repr(ref_line),
                            "candidate": repr(cand_line),
                        }
                    )
            if instructions:
                from . import instructions as profiler

                profiler.record(Profiling(instructions), name, runs, result)
            if mode == "plain" and not instructions:
                reference_seconds = runs["reference"]["seconds"]
                candidate_seconds = runs["candidate"]["seconds"]
                ratio = (
                    candidate_seconds / reference_seconds
                    if (
                        same_end
                        and not result["differences"]
                        and not result["problems"]
                        and reference_seconds > 0
                    )
                    else None
                )
                result["plain_speed"]["samples"].append(
                    {
                        "reference_seconds": reference_seconds,
                        "candidate_seconds": candidate_seconds,
                        "candidate_reference_ratio": ratio,
                        "same_end": same_end,
                    }
                )
                if benchmark_repetitions:
                    result["plain_commands"] = {
                        role: run["command"] for role, run in runs.items()
                    }
            if benchmark_repetitions and (result["differences"] or result["problems"]):
                break  # Preserve the first failing repetition instead of overwriting it.
    except (
        Exception
    ) as error:  # Record and continue, so the report covers every scenario.
        result["problems"].append(f"harness error: {type(error).__name__}: {error}")
    _collect_prepare_sanitizer_reports(out / name, sanitizer_reports, builds)
    # A game ASan stopped can end the scenario early; its reports still count.
    if len(sanitizer_reports) == 2:
        from .sanitizers import compare as compare_reports

        comparison = compare_reports(sanitizer_reports)
        texts = sanitizer_reports["candidate"].reports
        result["sanitizer"] = {
            **asdict(comparison),
            "reports": {
                key: texts[key]
                for key in comparison.original + comparison.candidate_only
            },
        }
        for key in comparison.candidate_only:
            result["problems"].append(f"candidate-only sanitizer report: {key}")
    ratios = [
        sample["candidate_reference_ratio"]
        for sample in result["plain_speed"]["samples"]
        if sample["candidate_reference_ratio"] is not None
    ]
    if ratios:
        result["plain_speed"]["median_candidate_reference_ratio"] = statistics.median(
            ratios
        )
    if benchmark_repetitions:
        from .instructions import speed_budget

        result["plain_speed"]["budget"] = speed_budget(
            scenario["name"],
            result["plain_speed"]["median_candidate_reference_ratio"],
        )
    result["passed"] = not result["differences"] and not result["problems"]
    # Keep only failing runs; a reference stop's second pass keeps its folders
    # for the wrapper to read every game's sanitizer reports.
    if result["passed"] and not benchmark_repetitions and CANDIDATE_BOTH not in env:
        shutil.rmtree(out / name, ignore_errors=True)
    result["seconds"] = round(time.monotonic() - started, 3)
    return result
