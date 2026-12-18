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

from .game import EXIT_STATUS
from .models import CANDIDATE_BOTH, ROLES, Result, Scenario
from .registry import sanitized
from .sanitizers import REFERENCE_STOPS, ReferenceStop, report_files

# The second passes' folders, beside the scenarios' own.
SECOND_PASS = "reference-stops"


def games(
    folder: Path, builds: Mapping[str, Path]
) -> Iterator[tuple[str | None, Path, int | str]]:
    """Each executed game under `folder`: its role, by the build it ran in,
    its folder and its exit status."""
    roles = {str(build): role for role, build in builds.items()}
    for status in sorted(folder.rglob(EXIT_STATUS)):
        record = json.loads(status.read_text())
        yield roles.get(record["build"]), status.parent, record["exit"]


def first_pass_problems(
    stop: ReferenceStop, folder: Path, builds: Mapping[str, Path]
) -> list[str]:
    """Why a failed first pass is not the recorded stop alone."""
    problems = []
    proven = False
    for role, game, code in games(folder, builds):
        where = game.relative_to(folder)
        if role == "reference":
            proven = proven or (code != 0 and stop.proven(game))
        elif code != 0:
            problems.append(
                f"reference stop: candidate game {where} exited with {code}"
            )
        elif reports := report_files(game):
            problems.append(
                f"reference stop: candidate game {where} left {reports[0].name}"
            )
    if not proven:
        problems.insert(
            0,
            f"reference stop at {stop.site} not proven: no reference game"
            " folder holds its proof with a failing status",
        )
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
    for _, game, _ in games(folder, builds):
        for report in report_files(game):
            second["problems"].append(
                f"reference stop second pass: sanitizer report {report.relative_to(folder)}"
            )
    if any(
        second.get("sanitizer", {}).get(key)
        for key in ("original", "candidate_only", "reference_only")
    ):
        second["problems"].append("reference stop second pass: a sanitizer report")
    second["reference_stop"] = {"site": stop.site, "reason": stop.reason}
    second["passed"] = not second["differences"] and not second["problems"]
    if second["passed"]:
        shutil.rmtree(folder, ignore_errors=True)
        shutil.rmtree(out / name, ignore_errors=True)
    return second
