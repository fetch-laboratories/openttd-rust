"""Sanitized scenarios whose reference the original's own memory error stops.

Such a scenario cannot be compared with the original (#1241). Under `--sanitize`
it runs twice: first as usual, which must stop the reference as its record in
`sanitizers.REFERENCE_STOPS` says, with every candidate game clean; then with
the candidate in both roles, through every preparation game, check, exit and
desync check, with no sanitizer report anywhere. Each run proves the record
again, so a record cannot outlive its cause.
"""

import json
import shutil
from collections.abc import Callable, Iterator, Mapping
from pathlib import Path
from typing import cast

from .game import EXIT_STATUS, cache_warnings, trace_lines
from .models import CANDIDATE_BOTH, ROLES, ExitStatus, Result, Scenario, StopRecord
from .registry import sanitized
from .sanitizers import REFERENCE_STOPS, ReferenceStop, report_files

# The second passes' folders, beside the scenarios' own.
SECOND_PASS = "reference-stops"


def games(
    folder: Path, builds: Mapping[str, Path]
) -> Iterator[tuple[str | None, Path, int | str | None]]:
    """Each game launched under `folder`: its role, by the build it ran in,
    its folder and its exit status, None for a launch that did not complete."""
    roles = {str(build): role for role, build in builds.items()}
    for path in sorted(folder.rglob(EXIT_STATUS)):
        record = cast(ExitStatus, json.loads(path.read_text()))
        yield roles.get(record["build"]), path.parent, record["exit"]


def beside(folder: Path, game: Path) -> Path | None:
    """The candidate game that ran beside a reference game in the same stage:
    its folder with the role's part renamed, or None for a stage that runs the
    reference alone, such as `towns.prepare_founding`'s capture."""
    parts = game.relative_to(folder).parts
    if "reference" not in parts:
        return None
    index = parts.index("reference")
    return folder.joinpath(*parts[:index], "candidate", *parts[index + 1 :])


def first_pass_problems(
    stop: ReferenceStop, folder: Path, builds: Mapping[str, Path]
) -> list[str]:
    """Why a failed first pass is not the recorded stop alone."""
    problems = []
    proofs = []
    candidates = set()
    for role, game, code in games(folder, builds):
        where = game.relative_to(folder)
        if role == "reference":
            # The stop's own exit: not a timeout, a kill nor a failed launch.
            if code == stop.exit and stop.proven(game):
                proofs.append(game)
            continue
        candidates.add(game)
        if code is None:
            problems.append(
                f"reference stop: candidate game {where} did not complete its launch"
            )
        elif code != 0:
            problems.append(
                f"reference stop: candidate game {where} exited with {code}"
            )
        elif reports := report_files(game):
            problems.append(
                f"reference stop: candidate game {where} left {reports[0].name}"
            )
    if not proofs:
        problems.insert(
            0,
            f"reference stop at {stop.site} not proven: no reference game"
            f" folder holds its proof with the stop's exit {stop.exit}",
        )
    for proof in proofs:
        candidate = beside(folder, proof)
        if candidate is not None and candidate not in candidates:
            problems.append(
                f"reference stop: no candidate game ran beside"
                f" {proof.relative_to(folder)}"
            )
    return problems


def second_pass_problems(
    folder: Path, builds: Mapping[str, Path], second: Result
) -> list[str]:
    """Sanitizer reports and preparation cache warnings from the second pass."""
    problems: list[str] = []
    for _, game, _ in games(folder, builds):
        rel = game.relative_to(folder)
        for report in report_files(game):
            problems.append(
                f"reference stop second pass: sanitizer report {report.relative_to(folder)}"
            )
        if rel.parts[:1] not in (("snapshots",), ("plain",)):
            if warnings := cache_warnings(trace_lines(game)):
                problems.append(
                    f"reference stop second pass: {rel} logged {warnings[0]!r}"
                )
    if any(
        second.get("sanitizer", {}).get(key)
        for key in ("original", "candidate_only", "reference_only")
    ):
        problems.append("reference stop second pass: a sanitizer report")
    return problems


def run(
    runner: Callable[..., Result],
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    *options: object,
) -> Result:
    """`runner`'s result, or for a listed sanitized scenario, its second
    pass's with `reference_stop` added. `options` are the runner's own from
    its limit on: the limit, the timeout, the environment and the rest."""
    stop = REFERENCE_STOPS.get(scenario["name"]) if sanitized() else None
    if stop is None:
        return runner(scenario, binaries, builds, out, *options)
    name = scenario["name"]
    second_out = out / SECOND_PASS
    # A call cut off earlier may have left game folders: read only this call's.
    for folder in (out / name, second_out / name):
        shutil.rmtree(folder, ignore_errors=True)
    first = runner(scenario, binaries, builds, out, *options)
    if first["passed"]:
        first["problems"].append(
            f"reference stop at {stop.site} did not occur: the record is stale"
        )
        first["passed"] = False
        return first
    if problems := first_pass_problems(stop, out / name, builds):
        first["problems"] += problems
        return first
    env = cast(dict[str, str], options[2])
    second = runner(
        scenario,
        {role: binaries["candidate"] for role in ROLES},
        {role: builds["candidate"] for role in ROLES},
        second_out,
        *options[:2],
        {**env, CANDIDATE_BOTH: "1"},
        *options[3:],
    )
    folder = second_out / name
    second["problems"] += second_pass_problems(folder, builds, second)
    second["reference_stop"] = StopRecord(site=stop.site, reason=stop.reason)
    second["passed"] = not second["differences"] and not second["problems"]
    if second["passed"]:
        shutil.rmtree(folder, ignore_errors=True)
        shutil.rmtree(out / name, ignore_errors=True)
    return second
