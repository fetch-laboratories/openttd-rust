"""Sanitized scenarios of the candidate alone: `simulate --sanitize --candidate-alone`.

Every PR's `native` run compares the two games; a sanitized run looks for memory
faults of the candidate (#1533). So a scenario's preparation takes the candidate
in both roles, its two games run the candidate only, and nothing is compared.
A scenario whose candidate leaves a sanitizer report, fails or writes no exit
save then runs as usual, with both games: a report the original also makes is
recorded as original behaviour, and every other one fails the scenario.
`simulate --memcheck` runs the ordinary candidate so under Valgrind, and has no pair.
"""

import shutil
import time
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import cast

from . import memcheck, sanitizers
from .configuration import configuration
from .game import (
    EXIT_STATUS,
    Job,
    cache_warnings,
    log_lines,
    prepare_scenario,
    run_game,
)
from .models import (
    CANDIDATE_BOTH,
    ROLES,
    ROOT,
    AloneRecord,
    Result,
    Scenario,
    empty_stats,
)
from .scenario_runner import exit_save_problems, played, scenario_modes

# The games of the candidate alone, beside the scenarios' own folders: a root for each
# scenario, since some modules prepare in a folder that a run's scenarios share, and
# a report there must reach every scenario that uses it.
FOLDER = "candidate-alone"


def reports(folder: Path) -> sanitizers.Findings:
    """Every sanitizer report under `folder`, whichever game left it: a module
    may start games of its own, and reads none of their reports."""
    config = configuration()
    roots = (config.reference.resolve(), ROOT)
    builds = (config.reference_build, config.candidate_build)
    found = sanitizers.Findings()
    for log in sorted(folder.rglob("stderr.log")):
        for key, text in sanitizers.split_log(log_lines(log.parent), roots, builds)[
            1
        ].reports.items():
            found.add(key, text)
        for line in log.read_text(errors="replace").splitlines():
            if sanitizers.RUST_CHECK in line:
                found.add(f"Rust {line.strip()}", line)
    for reported in sorted(folder.rglob(sanitizers.REPORTS)):
        sanitizers.file_findings(reported.parent, roots, found, builds)
    launched = folder.rglob(EXIT_STATUS) if config.memcheck else ()
    for key, text in memcheck.reports(folder, [path.parent for path in launched]):
        found.add(key, text)
    return found


def play(scenario: Scenario, job: Job, result: Result) -> tuple[list[str], list[str]]:
    """Prepare the scenario and run its candidate games; fatal problems and cache warnings."""
    scenario = prepare_scenario(scenario, job, result)
    scenario = {
        **scenario,
        **scenario.get("role_inputs", {}).get("candidate", {}),
        "witnesses": False,
    }
    problems: list[str] = []
    warnings: list[str] = []
    for mode, desync in scenario_modes(scenario):
        run = run_game(
            played(scenario, desync),
            scenario.get("executables", job.binaries)["candidate"],
            job.builds["candidate"],
            job.out / scenario["name"] / mode / "candidate",
            job.timeout,
            job.env,
            desync,
        )
        if run["exit"] != 0:
            problems.append(f"{mode}: candidate exited with {run['exit']}")
            continue
        if desync and not scenario.get("gameless", False) and not run["trace"]:
            problems.append(f"{mode}: candidate has no command log")
        elif found := cache_warnings(run["trace"]):
            # The pair that then runs, or a record, tells whether the original warns too.
            warnings += [
                f"{mode}: candidate logged {row!r}" for row in dict.fromkeys(found)
            ]
        exit_path = (
            run["snapshots"][-1]
            if run["snapshots"] and run["snapshots"][-1].name == "exit.sav"
            else None
        )
        problems += exit_save_problems(scenario, mode, [exit_path])
    return problems, warnings


def run(
    pair: Callable[..., Result] | None,
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    *options: object,
) -> Result:
    """The candidate's own result when it is clean or there is no pair, or else
    `pair`'s, which runs both games. Without a pair, what `memcheck.ORIGINAL` records is a
    note. `options` are the pair's own from its limit on: the limit, the
    timeout, the environment and the rest."""
    timeout, env = cast(int, options[1]), cast(dict[str, str], options[2])
    started = time.monotonic()
    name = scenario["name"]
    folder = out / FOLDER / name
    # A call cut off earlier may have left game folders: read only this call's.
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    result: Result = {
        "scenario": name,
        "plain_speed": {"samples": [], "median_candidate_reference_ratio": None},
        "differences": [],
        "problems": [],
        "notes": [],
        "snapshots": 0,
        "stats": empty_stats(),
    }
    job = Job(
        {role: binaries["candidate"] for role in ROLES},
        {role: builds["candidate"] for role in ROLES},
        folder,
        timeout,
        {**env, CANDIDATE_BOTH: "1"},
    )
    failures: list[str] = []
    warnings: list[str] = []
    unprepared: list[str] = []
    try:
        # The pair prepares the scenario again, so it keeps the unchanged one.
        failures, warnings = play(cast(Scenario, dict(scenario)), job, result)
    except Exception as error:  # The pair says whether the original fails too.
        unprepared = [f"{type(error).__name__}: {error}"]
    found = reports(folder)
    stale: list[str] = []
    if pair is None:
        stale = settle_recorded(result, warnings, found)
    record = AloneRecord(
        failures=failures,
        warnings=warnings,
        unprepared=unprepared,
        reports=sorted(found.reports),
    )
    clean = not failures and not warnings and not unprepared and not found.reports
    if clean or pair is None:
        result["candidate_alone"] = record
        result["problems"] = [
            *failures,
            *warnings,
            *unprepared,
            *record["reports"],
            *stale,
        ]
        result["passed"] = not result["problems"]
        if result["passed"]:
            shutil.rmtree(folder, ignore_errors=True)
        result["seconds"] = round(time.monotonic() - started, 3)
        return result
    paired = pair(scenario, binaries, builds, out, *options)
    paired["candidate_alone"] = record
    paired["problems"] += unexplained(record, paired)
    paired["passed"] = not paired["differences"] and not paired["problems"]
    if paired["passed"]:
        shutil.rmtree(folder, ignore_errors=True)
    paired["seconds"] = round(time.monotonic() - started, 3)
    return paired


def settle_recorded(
    result: Result, warnings: list[str], found: sanitizers.Findings
) -> list[str]:
    """Turn the warnings and reports that `memcheck.ORIGINAL` has for the scenario into
    notes; a problem for each record that nothing matched, which is stale."""
    stale = []
    for text, reason in memcheck.ORIGINAL.get(result["scenario"], {}).items():
        if text in warnings:
            warnings.remove(text)
        elif found.reports.pop(text, None) is None:
            stale.append(f"did not occur, so its record is stale: {text}")
            continue
        result["notes"].append(f"the original does so too: {text}: {reason}")
    return stale


def unexplained(record: AloneRecord, paired: Result) -> Sequence[str]:
    """What the candidate alone did and the pair does not show the original
    doing. Failed preparation and cache warnings are left to the pair, which
    runs both games and compares their whole command logs. A report that only
    the original's games of the pair make is original behaviour too: the pair may
    play a preparation with the original alone."""
    pair = paired.get("sanitizer", {})
    original = {*pair.get("original", []), *pair.get("reference_only", [])}
    return [
        f"candidate alone: {text}"
        for text in (
            *record["failures"],
            *(key for key in record["reports"] if key not in original),
        )
    ]
