#!/usr/bin/env python3
"""Read-only PR file overlaps, stocktakes, base-update checks and Found-by counts."""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections.abc import Callable, Mapping
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from functools import partial
from itertools import combinations
from pathlib import Path
from typing import Any

import base_update
import ci

ROOT = Path(__file__).resolve().parents[1]
# GitHub allows 100 calls at once for one account.
PULLS_AT_ONCE = 6


def changed_files(repository: str, number: int) -> list[str]:
    return [file["filename"] for file in ci.pull_files(repository, number)]


def overlaps(files: Mapping[int, list[str]]) -> list[dict[str, Any]]:
    """The files that two of the PRs both change, a row a pair."""
    return [
        {"prs": [left, right], "files": shared}
        for left, right in combinations(files, 2)
        if (shared := sorted({*files[left]} & {*files[right]}))
    ]


def stocktake(start: str, end: str) -> dict[str, Any]:
    endpoints = [
        json.loads(
            subprocess.check_output(
                [
                    sys.executable,
                    str(ROOT / "tools/port-metrics.py"),
                    "--whole-fork",
                    "--json",
                    "--head",
                    rev,
                ],
                cwd=ROOT,
                text=True,
            )
        )
        for rev in (start, end)
    ]
    metadata = (
        "metric_version",
        "metric_scope",
        "metric_implementation",
        "baseline",
        "original_total",
    )
    if any(endpoints[0].get(key) != endpoints[1].get(key) for key in metadata):
        raise ValueError("stocktake endpoints use different metric versions or scopes")
    keys = (
        "original_total",
        "whole_fork_retired",
        "compiled_cpp",
        "fork_cpp",
        "candidate_cpp_upper_bound",
        "rust",
        "rust_code",
        "rust_text",
        "tooling",
    )
    return {
        **{key: endpoints[0][key] for key in metadata},
        "heads": [point["head"] for point in endpoints],
        "rows": [
            {
                "metric": key,
                "start": endpoints[0][key],
                "end": endpoints[1][key],
                "delta": endpoints[1][key] - endpoints[0][key],
            }
            for key in keys
        ],
        "endpoints": endpoints,
        "limits": [
            "Both endpoints are recounted by this metric; inventory corrections are not deletion credit."
        ],
    }


# GitHub's list of a PR's commits ends here; a longer PR cannot be read whole.
PULL_COMMITS = 250


def found_by_rows(
    number: int, reports: list[ci.PostedReport], commits: list[dict[str, Any]]
) -> list[str]:
    """The stocktake's row for one PR: the non-merge commits after its first
    review report, by the form of their `Found-by:` (#1213). The commits are
    the PR's own list, which a merged PR keeps, not the comparison with the
    protected branch, which is empty once the PR merged."""
    if not reports:
        return [f"#{number}: no review report"]
    first = reports[0]
    if len(commits) >= PULL_COMMITS:
        return [
            f"#{number}: not checked: GitHub lists at most {PULL_COMMITS} of a "
            "PR's commits"
        ]
    shas = [commit["sha"] for commit in commits]
    at = next((i for i, sha in enumerate(shas) if sha.startswith(first.sha)), None)
    if at is None:
        return [
            f"#{number}: not checked: the reported commit {first.sha[:10]} is not "
            "among the PR's commits"
        ]
    after = [c for c in commits[at + 1 :] if len(c.get("parents", [])) < 2]
    forms: dict[str, list[dict[str, Any]]] = {
        ci.FOUND_BY_TRAILER: [],
        ci.FOUND_BY_OUTSIDE: [],
        ci.FOUND_BY_NONE: [],
    }
    exempt = 0  # Unmarked `Cleanup` and `Doc` commits, which owe no trailer.
    for commit in after:
        message = commit["commit"]["message"]
        form = ci.found_by_form(message)
        if form == ci.FOUND_BY_NONE and not ci.owes_found_by(message):
            exempt += 1
        else:
            forms[form].append(commit)
    lines = [
        f"#{number}: first report {first.posted} at {first.sha[:10]}; "
        f"{len(after)} commits after it: {len(forms[ci.FOUND_BY_TRAILER])} with "
        f"the trailer, {len(forms[ci.FOUND_BY_OUTSIDE])} outside the block, "
        f"{len(forms[ci.FOUND_BY_NONE])} with none, "
        f"{exempt} `Cleanup` or `Doc` with none"
    ]
    for form, label in (
        (ci.FOUND_BY_OUTSIDE, "outside the block (a fix Git does not read)"),
        (ci.FOUND_BY_NONE, "no Found-by"),
    ):
        lines += [f"  {label}: {ci.commit_title(commit)}" for commit in forms[form]]
    return lines


def found_by(repository: str, numbers: list[int]) -> int:
    for number in dict.fromkeys(numbers):
        reports = ci.posted_reports(
            ci.listing(repository, f"issues/{number}/comments?per_page=100"),
            ci.listing(repository, f"pulls/{number}/reviews?per_page=100"),
        )
        commits = ci.listing(repository, f"pulls/{number}/commits?per_page=100")
        for line in found_by_rows(number, reports, commits):
            print(line)
    return 0


def repository_of(given: str | None) -> str:
    """The `--repo` given, or the checkout's own GitHub repository."""
    if given:
        return given
    return json.loads(ci.gh("repo", "view", "--json", "nameWithOwner"))["nameWithOwner"]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    command = commands.add_parser(
        "readiness", help="the files that two PRs both change"
    )
    command.add_argument("prs", nargs="+", type=int)
    command.add_argument("--repo")
    command = commands.add_parser("stocktake")
    command.add_argument("start")
    command.add_argument("end")
    command.add_argument("--json", action="store_true")
    base_update.add_parser(commands)
    command = commands.add_parser(
        "found-by",
        help="each PR's commits after its first review report, by Found-by form",
    )
    command.add_argument("prs", nargs="+", type=int)
    command.add_argument("--repo")
    args = parser.parse_args()
    runners: dict[str, Callable[[], int]] = {
        "found-by": lambda: found_by(repository_of(args.repo), args.prs),
        "base-update": lambda: base_update.run(args, Path.cwd()),
    }
    if args.command in runners:
        sys.exit(runners[args.command]())
    result: dict[str, Any]
    if args.command == "stocktake":
        result = stocktake(args.start, args.end)
    else:
        repository = repository_of(args.repo)
        with ThreadPoolExecutor(PULLS_AT_ONCE) as reads:
            numbers = list(dict.fromkeys(args.prs))
            read = reads.map(partial(changed_files, repository), numbers)
            files = dict(zip(numbers, read, strict=True))
        result = {
            "repository": repository,
            "pulls": [{"number": pr, "files": files[pr]} for pr in files],
            "overlaps": overlaps(files),
        }
    result.update(schema_version=1, observed_at=datetime.now(timezone.utc).isoformat())
    if args.command == "stocktake" and not args.json:
        print(
            f"Metric v{result['metric_version']}: {result['heads'][0]} -> {result['heads'][1]}"
        )
        print("Metric | start | end | delta")
        for row in result["rows"]:
            print(
                f"{row['metric']} | {row['start']} | {row['end']} | {row['delta']:+d}"
            )
    else:
        print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
