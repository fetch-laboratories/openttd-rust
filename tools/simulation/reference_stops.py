"""Sanitized scenarios whose reference the original's own memory error stops.

Such a scenario cannot be compared with the original (#1241). Under `--sanitize`
it runs twice: first as usual, which must stop the reference as its record in
`sanitizers.REFERENCE_STOPS` says, or let it run on as the record says, with
every candidate game clean; then with the candidate in both roles, through every
preparation game, check, exit and desync check, with no sanitizer report anywhere. Each run proves the record
again, so a record cannot outlive its cause.
"""

import json
import re
import shutil
from collections.abc import Callable, Iterator, Mapping
from pathlib import Path
from typing import cast

from .game import EXIT_STATUS, cache_warnings, log_lines, trace_lines
from .models import CANDIDATE_BOTH, ROLES, ExitStatus, Result, Scenario, StopRecord
from .registry import sanitized
from .sanitizers import REFERENCE_STOPS, ReferenceStop, report_files, split_log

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


def own_log(game: Path) -> str:
    """A game's log without timestamps and sanitizer reports."""
    if not (game / "stderr.log").is_file():
        return ""  # Its launch did not complete, which is a problem of its own.
    return "\n".join(split_log(log_lines(game), ())[0])


def before_running_on(stop: ReferenceStop, game: Path) -> str | None:
    """What a game that the memory error let run on logged before the line that
    the error changed, or None for a game without them."""
    if not stop.ran_on:
        return None
    log = own_log(game)
    found = re.search(rf"^(?:{stop.ran_on})$", log, re.M)
    return log[: found.start("error")] if found else None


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
            if (code == stop.exit and stop.proven(game)) or (
                code == 0 and before_running_on(stop, game) is not None
            ):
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
            f" folder holds its proof with the stop's exit {stop.exit}"
            + (", nor its other outcome with exit 0" if stop.ran_on else ""),
        )
    return problems + beside_problems(stop, folder, proofs, candidates)


def beside_problems(
    stop: ReferenceStop, folder: Path, proofs: list[Path], candidates: set[Path]
) -> list[str]:
    """Each proof whose candidate game is missing, or logged something else
    before the error where the reference ran on."""
    problems = []
    for proof in proofs:
        candidate = beside(folder, proof)
        if candidate is None:
            continue
        where = proof.relative_to(folder)
        if candidate not in candidates:
            problems.append(f"reference stop: no candidate game ran beside {where}")
        elif not own_log(candidate).startswith(before_running_on(stop, proof) or ""):
            problems.append(
                f"reference stop: the logs of {where} and the candidate differ"
                f" before {stop.site}"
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
