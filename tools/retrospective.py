#!/usr/bin/env python3
"""Read-only PR readiness, stocktakes, base-update checks and Found-by counts."""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from functools import partial
from pathlib import Path
from typing import Any, cast

import base_update
import ci
from review_report import Comment, Review, ReviewReport, review_reports

ROOT = Path(__file__).resolve().parents[1]
# Each makes up to five GitHub calls at once; GitHub allows 100 for one account.
PULLS_AT_ONCE = 6


@dataclass
class PullFacts:
    number: int
    url: str
    state: str
    head: str
    base: str
    base_ref: str
    base_tip: str
    mergeable: bool | None
    mergeable_state: str
    stable_snapshot: bool
    full: dict[str, Any] | None
    passing_full_url: str | None
    reports: list[ReviewReport]
    files: list[str]
    milestones: list[dict[str, Any]]


def pages(repository: str, path: str) -> list[dict[str, Any]]:
    """Read paginated REST arrays using the existing authenticated gh helper."""
    return [
        item
        for page in json.loads(
            ci.gh("api", "--paginate", "--slurp", f"repos/{repository}/{path}")
        )
        for item in page
    ]


def collect_pull(repository: str, number: int) -> PullFacts:
    pull = ci.api(repository, f"pulls/{number}")
    head = pull["head"]["sha"]
    # The PR's base sha is its last sync point, not the base branch's current tip.
    branch = f"branches/{pull['base']['ref']}"
    base_tip = ci.api(repository, branch)["commit"]["sha"]
    # Each read is a GitHub call of about a second and none needs another's answer.
    # The head and tip are read before all of them and again after.
    with ThreadPoolExecutor() as reads:
        listed = [
            reads.submit(pages, repository, f"{path}?per_page=100")
            for path in (
                f"issues/{number}/comments",
                f"pulls/{number}/reviews",
                f"commits/{head}/statuses",
                f"pulls/{number}/files",
            )
        ]
        passed = reads.submit(ci.passed_run, repository, head)
    comments, reviews, statuses, changed = (read.result() for read in listed)
    passing_full_url = passed.result()
    full = next((s for s in statuses if s["context"] == ci.CONTEXT), None)
    full_fact = (
        {
            key: full.get(key)
            for key in (
                "state",
                "target_url",
                "description",
                "created_at",
                "updated_at",
                "creator",
            )
        }
        if full
        else None
    )
    milestones = [
        {"event": key, "at": pull[key], "url": pull["html_url"], "cause": None}
        for key in ("created_at", "closed_at", "merged_at")
        if pull.get(key)
    ]
    files = [f["filename"] for f in changed]
    current = ci.api(repository, f"pulls/{number}")
    current_tip = ci.api(repository, branch)["commit"]["sha"]
    return PullFacts(
        number,
        pull["html_url"],
        pull["state"],
        head,
        pull["base"]["sha"],
        pull["base"]["ref"],
        base_tip,
        pull.get("mergeable"),
        pull.get("mergeable_state", "unknown"),
        head == current["head"]["sha"]
        and pull["base"]["sha"] == current["base"]["sha"]
        and base_tip == current_tip,
        full_fact,
        passing_full_url,
        review_reports(
            cast(list[Comment], comments), cast(list[Review], reviews), head
        ),
        files,
        milestones,
    )


def overlaps(pulls: list[PullFacts]) -> list[dict[str, Any]]:
    return [
        {
            "prs": [left.number, right.number],
            "files": sorted(set(left.files) & set(right.files)),
        }
        for index, left in enumerate(pulls)
        for right in pulls[index + 1 :]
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
    command = commands.add_parser("readiness")
    command.add_argument("prs", nargs="+", type=int)
    command.add_argument("--repo")
    command.add_argument("--json", action="store_true")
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
            pulls = list(
                reads.map(partial(collect_pull, repository), dict.fromkeys(args.prs))
            )
        result = {
            "repository": repository,
            "pulls": [asdict(p) for p in pulls],
            "overlaps": overlaps(pulls),
        }
    result.update(schema_version=1, observed_at=datetime.now(timezone.utc).isoformat())
    if args.json:
        print(json.dumps(result, indent=2))
    elif args.command == "stocktake":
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
