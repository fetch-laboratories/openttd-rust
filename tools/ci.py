#!/usr/bin/env python3
"""Request scoped GitHub CI for an immutable PR head, using ordinary gh CLI."""

from __future__ import annotations

import argparse
import contextlib
import itertools
import json
import re
import signal
import subprocess
import sys
import threading
import time
import tomllib
import uuid
from collections.abc import Callable, Collection, Generator, Mapping, Sequence
from dataclasses import asdict, dataclass, replace
from datetime import datetime, timedelta, timezone
from functools import cache, partial
from pathlib import Path
from typing import Any, NotRequired, TypedDict, cast
from urllib.parse import quote, urlsplit

import base_update
import ci_log
import ci_review_gate
import cleanup_contract
import joined_check
import preflight_stamp
import residue_holders
import review_report
import review_report_comment
import review_start
import stacked_base
import status_comment
import vcs
from ci_queue import (
    BASE_QUEUE as BASE_QUEUE,
)
from ci_queue import (
    QUEUE_STATE as QUEUE_STATE,
)
from ci_queue import (
    BranchQueue as BranchQueue,
)
from ci_queue import (
    Commit as Commit,
)
from ci_queue import (
    QueueConflict as QueueConflict,
)
from ci_queue import (
    QueueEntry as QueueEntry,
)
from ci_queue import (
    QueueMember as QueueMember,
)
from ci_queue import (
    QueueRemoved as QueueRemoved,
)
from ci_queue import (
    QueueRun as QueueRun,
)
from ci_queue import (
    QueueState as QueueState,
)
from ci_queue import (
    QueueUnread as QueueUnread,
)
from ci_queue import (
    conflicting as conflicting,
)
from ci_queue import (
    entry_text as entry_text,
)
from ci_queue import (
    queue_position as queue_position,
)
from ci_queue import (
    unmergeable as unmergeable,
)
from ci_review_gate import (
    FOUND_BY_NONE as FOUND_BY_NONE,
)
from ci_review_gate import (
    FOUND_BY_OUTSIDE as FOUND_BY_OUTSIDE,
)
from ci_review_gate import (
    FOUND_BY_REMEDY as FOUND_BY_REMEDY,
)
from ci_review_gate import (
    FOUND_BY_TRAILER as FOUND_BY_TRAILER,
)
from ci_review_gate import (
    SHA as SHA,
)
from ci_review_gate import (
    CommitCoverage as CommitCoverage,
)
from ci_review_gate import (
    CommitParent as CommitParent,
)
from ci_review_gate import (
    CommitRow as CommitRow,
)
from ci_review_gate import (
    CommitText as CommitText,
)
from ci_review_gate import (
    Comparison as Comparison,
)
from ci_review_gate import (
    PostedReport as PostedReport,
)
from ci_review_gate import (
    PrReviewFacts as PrReviewFacts,
)
from ci_review_gate import (
    ReviewContext as ReviewContext,
)
from ci_review_gate import (
    ReviewDemand as ReviewDemand,
)
from ci_review_gate import (
    author_of as author_of,
)
from ci_review_gate import (
    cleaned_message as cleaned_message,
)
from ci_review_gate import (
    commit_title as commit_title,
)
from ci_review_gate import (
    covered as covered,
)
from ci_review_gate import (
    found_by_lines_of as found_by_lines_of,
)
from ci_review_gate import (
    independent_reviews as independent_reviews,
)
from ci_review_gate import (
    inspects_unsafe_code as inspects_unsafe_code,
)
from ci_review_gate import (
    owes_found_by as owes_found_by,
)
from ci_review_gate import (
    posted_reports as posted_reports,
)
from ci_review_gate import (
    raw_reports as raw_reports,
)
from ci_review_gate import (
    resolve_commit_sha as resolve_commit_sha,
)
from ci_review_gate import (
    simulation_covered as simulation_covered,
)
from ci_review_gate import (
    stage_one_reports as stage_one_reports,
)
from ci_state import (
    SHOWN_REPORTS as SHOWN_REPORTS,
)
from ci_state import (
    Cadence as Cadence,
)
from ci_state import (
    Clash as Clash,
)
from ci_state import (
    LogTarget as LogTarget,
)
from ci_state import (
    NewestRequest as NewestRequest,
)
from ci_state import (
    PrRun as PrRun,
)
from ci_state import (
    PullState as PullState,
)
from ci_state import (
    QueueFact as QueueFact,
)
from ci_state import (
    RunFact as RunFact,
)
from ci_state import (
    TestedRun as TestedRun,
)
from ci_state import (
    TwoBases as TwoBases,
)
from ci_state import (
    clash_lines as clash_lines,
)
from ci_state import (
    land_wait_command as land_wait_command,
)
from ci_state import (
    mergeable_word as mergeable_word,
)
from ci_state import (
    newest_on_commits as newest_on_commits,
)
from ci_state import (
    no_jobs as no_jobs,
)
from ci_state import (
    report_line as report_line,
)
from ci_state import (
    requests_at_head as requests_at_head,
)
from ci_state import (
    run_fact as run_fact,
)
from ci_state import (
    run_line as run_line,
)
from ci_state import (
    state_lines as state_lines,
)
from ci_state import (
    two_bases_lines as two_bases_lines,
)

PROFILES = ("rust", "native", "platform", "full")
WORKFLOW = "ci-request.yml"
PROTECTED_REF = "rust-migration"
CONTEXT = "Full validation"
# ci-invalidate.yml's merge-queue status on a PR head: no Full ran on that head.
QUEUED = "Full runs in the merge queue"
# ci-invalidate.yml's pending status on a head that needs a Full of its own, or
# whose file lookup failed; a later dispatch replaces it.
PLACEHOLDER = "Request full CI for this PR head before merge"
# A request's failure when the head moved during its run; the invalidator also
# replaces it.
MOVED = "PR head changed; request validation again"
# The workflow that sets a head's Full validation status, and how long ready and
# enqueue wait for the status after dispatching it.
INVALIDATE = "ci-invalidate.yml"
STATUS_WAIT = 300
# A wait runs as a background job; a native run takes up to an hour.
WAIT_TIMEOUT = 5400
# How long `bootstrap` waits for the `plan` job while CI_ON_DEMAND is unset, and
# how often it polls so CI_ON_DEMAND=true is restored as soon as `plan` ends.
PLAN_WAIT_TIMEOUT = 600
PLAN_INTERVAL = 3
# A queue-wait runs as a background job; the queue's Full takes about an hour.
QUEUE_TIMEOUT = 5400
# GitHub computes mergeability for a few seconds after a push, and for minutes
# after a base push on a busy day; a request runs as a background job and waits.
MERGEABLE_WAIT = 300
MERGEABLE_INTERVAL = 3
# Quick's required check on a PR head, from its pull_request run.
QUICK = "Quick validation"
# The workflow whose reporting job is the Quick validation check (#1063).
QUICK_WORKFLOW = "ci-quick.yml"
# The one branch prefix of deliberate negative controls; `failures` leaves them out.
CONTROL = "control/"
FAILED = ("failure", "timed_out", "startup_failure")
# A merge-group run is cancelled only by a job timeout or by hand: its concurrency
# group is its own run, so no later run cancels it. Either removes the PR.
REMOVED = (*FAILED, "cancelled")
# The log's kind for each merge-group run that `dequeue` cancelled.
DEQUEUED = "dequeued-run"
# The jobs that only sum up others, by the last part of their name: they fail
# after a cancelled job as after a failed one.
SUMMARIES = (
    "complete",
    "Check Annotations",
    "Quick validation",
    "Require every native job",
    "Publish validation result",
)
REQUESTS = Path(".local/ci-requests")
# Job conclusions that fail a run; a cancelled job or lost runner has no failed step.
JOB_FAILED = (
    "failure",
    "timed_out",
    "cancelled",
    "action_required",
    "startup_failure",
    "stale",
)
RUN_URL = re.compile(
    r"https://github\.com/([^/\s]+/[^/\s]+)/actions/runs/(\d+)"
    r"(?:/attempts/(\d+))?(?:/job/(\d+))?/?(?:[?#]\S*)?"
)


# A read that GitHub answers with a gateway error is tried this many times.
READ_ATTEMPTS = 3
RETRY_PAUSE = 2
# gh reports a gateway error as `HTTP 502: Bad Gateway (URL)`. GitHub also
# answers a healthy login's read with `Bad credentials (HTTP 401)` now and then:
# a wait stopped twice on it in one job (#1063).
TRANSIENT = re.compile(
    r"\bHTTP 50[234]\b|\b50[234] (?:Bad Gateway|Service Unavailable|Gateway Time-?out)"
    r"|Bad credentials \(HTTP 401\)"
)
# What gh prints when the connection fails before GitHub answers: Go's network
# errors, and gh's own `error connecting to api.github.com`.
DROPPED = re.compile(
    r"\bdial tcp\b|\bi/o timeout\b|\bTLS handshake timeout\b|\bno such host\b"
    r"|\bconnection (?:refused|reset by peer|timed out)\b|\bbroken pipe\b"
    r"|\bnetwork is unreachable\b|\bunexpected EOF\b|: EOF\b"
    r"|\berror connecting to \S+|\bcontext deadline exceeded\b"
)
# A command that waits tries a read this many times, with pauses of three minutes
# in all, because its caller would only start it again (#1411).
WAIT_ATTEMPTS = 8
LONGEST_PAUSE = 60
# How often a read is tried now: main() raises it for a waiting command.
attempts_now = READ_ATTEMPTS
# Set during `_TerminationGuard.defer()` so restore/verify `gh` subprocesses run
# in their own session and survive process-group SIGTERM forwarding.
_isolate_gh_signals = False
# gh api flags that make a request other than a GET.
WRITES = ("-X", "--method", "-f", "--raw-field", "-F", "--field", "--input")


def read_only(args: tuple[str, ...]) -> bool:
    """Whether a gh call only reads: a REST GET, a variable list, a repo view, a
    PR list or the fixed QUEUE_STATE or BASE_QUEUE query (a POST that changes
    nothing). No mutation and no workflow, run or writing pr subcommand is a
    read here."""
    if args[:2] in (("variable", "list"), ("repo", "view"), ("pr", "list")):
        return True
    if args[:1] != ("api",):
        return False
    if args[1:2] == ("graphql",):
        return f"query={QUEUE_STATE}" in args or f"query={BASE_QUEUE}" in args
    return not any(arg.split("=", 1)[0] in WRITES for arg in args[1:])


def transient(error: subprocess.CalledProcessError) -> bool:
    """A gateway error or a false 401, which GitHub returns now and then, or a
    connection that failed. gh's own message is on stderr; an answer is not."""
    return bool(
        TRANSIENT.search(f"{error.stderr or ''} {error.output or ''}")
        or DROPPED.search(error.stderr or "")
    )


def _signal_killed(error: subprocess.CalledProcessError) -> bool:
    """Whether a subprocess ended from a signal (negative POSIX return code)."""
    return error.returncode < 0


def gh(*args: str) -> str:
    """Run gh; a read that fails with a transient() error is tried again."""
    attempts = attempts_now if read_only(args) else 1
    for attempt in range(1, attempts + 1):
        try:
            if _isolate_gh_signals:
                return vcs.gh(
                    *args, capture_stderr=True, start_new_session=True
                ).strip()
            return vcs.gh(*args, capture_stderr=True).strip()
        except subprocess.CalledProcessError as error:
            killed = _isolate_gh_signals and _signal_killed(error)
            if attempt == attempts or not (transient(error) or killed):
                raise
            print(
                f"gh {' '.join(args[:2])}: transient GitHub error, attempt "
                f"{attempt} of {attempts}; trying again",
                file=sys.stderr,
                flush=True,
            )
            if not killed:
                time.sleep(min(RETRY_PAUSE * 2 ** (attempt - 1), LONGEST_PAUSE))
    raise AssertionError("unreachable")


def api(repository: str, path: str) -> dict:
    return json.loads(gh("api", f"repos/{repository}/{path}"))


def repository_of(repo: str | None) -> str:
    return (
        repo
        or json.loads(gh("repo", "view", "--json", "nameWithOwner"))["nameWithOwner"]
    )


def current_head(pull: dict, head: str | None = None) -> str:
    if pull["state"] != "open" or pull["base"]["ref"] != PROTECTED_REF:
        raise ValueError("PR must be open and target rust-migration")
    current = pull["head"]["sha"]
    if head is not None and current != head:
        raise HeadMoved(
            f"PR head changed: requested {head}, current {current}; that request "
            "no longer covers the PR, so request CI for the new head"
        )
    return current


class HeadMoved(ValueError):
    """The PR's head is no longer the one a request or wait was made for."""


class MergeabilityPending(ValueError):
    """GitHub has not yet computed the PR's mergeability."""


def conflict(again: str) -> str:
    """The refusal of a PR that conflicts with its base, ending in `again`."""
    return (
        f"The PR conflicts with {PROTECTED_REF}: merge origin/{PROTECTED_REF} "
        f"into its branch (docs/workflow.md, Integration, step 1), push, and {again}"
    )


def merge_base_trap(head: str) -> str | None:
    """Why GitHub finds a conflict that is none, or None. A branch that holds the
    heads of two PRs that have since merged has two merge bases with the protected
    branch: GitHub's merge reads one of them, `git merge-tree` both (#1674, #1675).
    Advice on a refusal, so a failed read is named and leaves the ordinary one."""
    run = partial(vcs.git, cwd=CHECKOUT)
    try:
        tip = stacked_base.read_remote(run).tip
        stacked_base.fetch(run, [tip, head])
        bases = run("merge-base", "--all", tip, head).split()
        if len(bases) < 2 or stacked_base.conflicts(run, tip, head)[1]:
            return None
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"merge bases not read: {error}", file=sys.stderr)
        return None
    return (
        f"GitHub reports a conflict with {PROTECTED_REF} that Git does not find: "
        f"{head} has {len(bases)} merge bases with it, and GitHub reads one. No "
        f"check at this head can queue it: run git fetch origin {PROTECTED_REF}, merge "
        f"origin/{PROTECTED_REF} into the branch once, resolving nothing "
        "(docs/workflow.md, Integration, step 1), run the full preflight and push"
    )


def refuse_trap(pull: dict, head: str, again: str) -> None:
    """Refuse a head that GitHub reads as conflicting for its merge bases alone."""
    if pull.get("mergeable") is False and (trap := merge_base_trap(head)):
        raise ValueError(f"{trap}, and {again}")


def github_conflict(head: str, again: str) -> str:
    """The refusal of a head that GitHub reads as conflicting, ending in `again`."""
    if trap := merge_base_trap(head):
        return f"{trap}, and {again}"
    return conflict(again)


def validate_pull(pull: dict, head: str | None = None) -> str:
    # Mergeability selects the tested merge, so only requests require it. A base
    # push can leave it pending; the requested run and its result remain valid.
    current = current_head(pull, head)
    if pull.get("mergeable") is False:
        raise ValueError(github_conflict(current, "request again"))
    if pull.get("mergeable") is not True or not pull.get("merge_commit_sha"):
        raise MergeabilityPending(
            "GitHub is still computing the PR's mergeability; request again in a minute"
        )
    return current


def await_mergeable(repository: str, pr: int, pull: dict, head: str) -> dict:
    """Re-read a PR whose mergeability is pending, for up to MERGEABLE_WAIT
    seconds, at the same head; a conflict, closed PR or new head stops at once."""
    deadline = time.monotonic() + MERGEABLE_WAIT
    waiting = False
    while True:
        try:
            validate_pull(pull, head)
            return pull
        except MergeabilityPending:
            if time.monotonic() >= deadline:
                raise
        if not waiting:
            print(
                f"Waiting up to {MERGEABLE_WAIT} seconds for GitHub to compute PR "
                f"#{pr}'s mergeability",
                flush=True,
            )
            waiting = True
        time.sleep(MERGEABLE_INTERVAL)
        pull = api(repository, f"pulls/{pr}")


def expected_head(pull: dict, expected: str | None) -> str:
    """The PR's head, refused when it is not the head the caller expects."""
    head = current_head(pull)
    if expected and not head.startswith(expected):
        raise ValueError(
            f"PR head on GitHub is {head}, not the expected {expected}; push that "
            "commit, or pass the head you mean to test"
        )
    return head


def pushed_head(repository: str, pr: int, pull: dict, expected: str) -> dict:
    """The PR once GitHub shows the expected head, re-read for up to
    MERGEABLE_WAIT seconds: just after a push it can still answer with the
    previous head."""
    deadline = time.monotonic() + MERGEABLE_WAIT
    announced = False
    while not current_head(pull).startswith(expected) and time.monotonic() < deadline:
        if not announced:
            print(
                f"PR #{pr}'s head on GitHub is {current_head(pull)}, not {expected}; "
                f"waiting up to {MERGEABLE_WAIT} seconds for the push to show",
                flush=True,
            )
            announced = True
        time.sleep(MERGEABLE_INTERVAL)
        pull = api(repository, f"pulls/{pr}")
    return pull


class Creator(TypedDict, total=False):
    """The fields of a status's creator that the gate's source test reads."""

    login: str
    type: str


class CommitStatus(TypedDict):
    """A commit status as the statuses listing gives it, with the fields read here."""

    context: str
    state: str
    description: str | None
    target_url: str | None
    creator: NotRequired[Creator | None]


def full_status(repository: str, head: str) -> CommitStatus | None:
    """The head's newest Full validation status, with its creator."""
    # Combined statuses omit creators; only the gate's GitHub Actions source qualifies.
    pages: list[list[CommitStatus]] = json.loads(
        gh(
            "api",
            "--paginate",
            "--slurp",
            f"repos/{repository}/commits/{head}/statuses?per_page=100",
        )
    )
    return next(
        (item for page in pages for item in page if item["context"] == CONTEXT), None
    )


def from_actions(status: CommitStatus) -> bool:
    """Whether a status comes from GitHub Actions, the source branch protection
    requires for Full validation."""
    creator = status.get("creator") or {}
    return (
        creator.get("login") == "github-actions[bot]" and creator.get("type") == "Bot"
    )


def passed_run(repository: str, head: str) -> str | None:
    """Return the run URL of a successful Full validation already run for the head."""
    full = full_status(repository, head)
    if full and full["state"] == "success" and full.get("description") != QUEUED:
        if from_actions(full):
            return full["target_url"]
    return None


def placeholder(status: CommitStatus | None) -> bool:
    return (
        status is not None
        and status["state"] == "pending"
        and status.get("description") == PLACEHOLDER
    )


def replaceable(status: CommitStatus | None) -> bool:
    """A status ci-invalidate.yml replaces, whoever wrote it: none, its own
    placeholder, or a request's moved-head failure, which says nothing of this
    head."""
    return (
        status is None
        or placeholder(status)
        or (status["state"] == "failure" and status.get("description") == MOVED)
    )


def foreign_status(head: str, status: CommitStatus) -> str:
    login = (status.get("creator") or {}).get("login") or "an unknown creator"
    return (
        f"{CONTEXT} at {head} was set by {login}, but the required status must "
        f"come from GitHub Actions, and {INVALIDATE} keeps a context a head "
        "already has, so a dispatch cannot replace it: push a commit for a new head"
    )


def failure_text(error: subprocess.CalledProcessError) -> str:
    return (error.stderr or error.output or str(error)).strip()[-500:]


def bootstrap_needed(head: str) -> str:
    return (
        f"{head} needs a Full of its own: a PR that changes .github/workflows/ "
        "needs root's reviewed bootstrap Full (docs/workflow.md, Integration, step 3)"
    )


def settled(head: str, status: CommitStatus) -> str | None:
    """None for a status from the gate's source; why another source's is not."""
    return None if from_actions(status) else foreign_status(head, status)


def dispatch_refusal(
    repository: str, pr: int, head: str, status: CommitStatus | None
) -> str | None:
    """Why a dispatch could not set the status, or None when it can."""
    try:
        variables = json.loads(
            gh("variable", "list", "--repo", repository, "--json", "name,value")
        )
        values = {item["name"]: item["value"] for item in variables}
    except subprocess.CalledProcessError:
        # The workflow's own `if` applies the rule.
        values = {"CI_ON_DEMAND": "true"}
    if values.get("CI_ON_DEMAND") != "true":
        return (
            f"{head} needs a {CONTEXT} status, and {INVALIDATE} does not run in a "
            "bootstrap window: root dispatches it after the window "
            "(docs/root-workflow.md, CI administration)"
        )
    # The invalidator would only write its placeholder again.
    if placeholder(status) and values.get("CI_MERGE_QUEUE") == "true":
        with contextlib.suppress(subprocess.CalledProcessError):
            if changes_definitions(repository, pr):
                return bootstrap_needed(head)
    return None


def await_full_status(repository: str, pr: int, head: str, retry: str) -> str | None:
    """Poll for the status a dispatch sets, for up to STATUS_WAIT seconds."""
    deadline = time.monotonic() + STATUS_WAIT
    status = None
    while (left := deadline - time.monotonic()) > 0:
        time.sleep(min(MERGEABLE_INTERVAL, left))
        try:
            current_head(api(repository, f"pulls/{pr}"), head)
            # A read that starts past the deadline is not made: the wait is over.
            if time.monotonic() >= deadline:
                break
            status = full_status(repository, head)
        except subprocess.CalledProcessError as error:
            return f"reading PR #{pr} failed ({failure_text(error)}); {retry}"
        if status is not None and not replaceable(status):
            return settled(head, status)
    if placeholder(status):
        return (
            f"{bootstrap_needed(head)}; otherwise {INVALIDATE}'s file lookup "
            f"failed, so {retry}"
        )
    return (
        f"no {CONTEXT} status at {head} {STATUS_WAIT} seconds after the dispatch; "
        + retry
    )


def ensure_full_status(repository: str, pr: int, head: str) -> str | None:
    """None once the head has a Full validation status from GitHub Actions;
    otherwise dispatch ci-invalidate.yml when that can set one and wait for it,
    and return why the head still has none. A push or close ends the wait with
    current_head's error."""
    command = (
        *("workflow", "run", INVALIDATE, "--repo", repository),
        *("--ref", PROTECTED_REF, "-f", f"pr={pr}"),
    )
    retry = f"dispatch the status with: gh {' '.join(command)}"
    try:
        status = full_status(repository, head)
    except subprocess.CalledProcessError as error:
        return f"reading {CONTEXT} at {head} failed ({failure_text(error)}); {retry}"
    if status is not None and not replaceable(status):
        return settled(head, status)
    if reason := dispatch_refusal(repository, pr, head, status):
        return reason
    try:
        gh(*command)
    except subprocess.CalledProcessError as error:
        return f"dispatching {INVALIDATE} failed ({failure_text(error)}); {retry}"
    print(
        f"PR #{pr} at {head} needs a {CONTEXT} status; dispatched {INVALIDATE} and "
        f"waiting up to {STATUS_WAIT} seconds for it",
        flush=True,
    )
    return await_full_status(repository, pr, head, retry)


def variable(repository: str, name: str) -> str | None:
    variables = json.loads(
        gh("variable", "list", "--repo", repository, "--json", "name,value")
    )
    return next((item["value"] for item in variables if item["name"] == name), None)


def pull_files(repository: str, pr: int) -> list[dict[str, Any]]:
    return listing(repository, f"pulls/{pr}/files?per_page=100")


def changes_definitions(
    repository: str, pr: int, files: Sequence[Mapping[str, Any]] | None = None
) -> bool:
    """Whether a PR may change .github/workflows/; ci-request.yml's plan refuses
    such an ordinary Full in merge-queue mode, under the same rule."""
    if files is None:
        files = pull_files(repository, pr)

    def definition(path: object) -> bool:
        return not isinstance(path, str) or path.startswith(".github/workflows/")

    return not 0 < len(files) < 3000 or any(
        definition(item.get("filename"))
        or item.get("previous_filename") is not None
        and definition(item["previous_filename"])
        for item in files
    )


def find_run(record: dict, runs: list[dict]) -> dict | None:
    if record.get("run_id"):
        return next((run for run in runs if run["id"] == record["run_id"]), None)
    if record["bootstrap"]:
        prefix = f"CI full PR {record['pr']} bootstrap-"
        matches = [
            run
            for run in runs
            if run.get("display_title", "").startswith(prefix)
            and run.get("event") == "pull_request"
            and run.get("created_at", "") >= record["created_at"]
        ]
    else:
        title = f"CI {record['profile']} PR {record['pr']} {record['request']}"
        matches = [
            run
            for run in runs
            if run.get("display_title") == title
            and run.get("event") == "workflow_dispatch"
            and run.get("head_branch") == PROTECTED_REF
        ]
    if len(matches) > 1:
        raise ValueError("Request matched multiple runs; specify its recorded run_id")
    return matches[0] if matches else None


def write_request(path: Path, record: Mapping[str, object]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(record, indent=2) + "\n")


def require_stamp(pr: int, head: str, unstamped: str | None) -> None:
    """A request or ready mark needs a preflight pass on the head's tree (#920)."""
    if unstamped:
        log = preflight_stamp.log_override("unstamped", f"PR #{pr}", head, unstamped)
        print(f"PR #{pr} at {head} has no preflight stamp check; logged in {log}")
        return
    try:
        entry = preflight_stamp.stamp_for(head)
    except subprocess.CalledProcessError as error:
        raise ValueError(f"PR head {head} is not in this clone; fetch it") from error
    if entry is None:
        raise ValueError(
            f"PR #{pr} head {head} has no preflight stamp; run "
            "`python3 tools/preflight.py` on it"
        )


def require_attribution(pr: int, body: str | None) -> None:
    """The PR body carries the attribution line the growth gate reads its author
    from; the merge group's Full fails without it, after every other check."""
    if not cleanup_contract.ATTRIBUTION.search(body or ""):
        raise ValueError(
            f"PR #{pr}'s body has no attribution line; add one in the form "
            "`Agent: <path> | Model: <exact model> | Reasoning effort: <effort>`"
        )


# GitHub closes an issue a body names after one of these words (any form).
# GitHub closes an issue a body names after one of these words (any form, an
# optional colon); an issue linked by hand in the sidebar closes too.
CLOSING_WORD = re.compile(
    r"\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?):?\s+#(\d+)", re.I
)
MISSING = re.compile(r"HTTP 404|Not Found")


def residue_read(repository: str, path: str) -> dict | None:
    """What GitHub holds at path, or None when it says there is nothing; a read
    that fails otherwise raises, since the gate cannot then verify a holder."""
    try:
        return api(repository, path)
    except subprocess.CalledProcessError as error:
        if MISSING.search(f"{error.stderr or ''} {error.output or ''}"):
            return None
        raise ValueError(
            f"cannot verify the PR's residue: reading {path} failed; run enqueue again"
        ) from error


def closing_issues(repository: str, pr: int, body: str) -> set[int]:
    """The issues the merge closes: named after a closing word, or linked."""
    linked = json.loads(
        gh("pr", "view", str(pr), "--repo", repository, "--json",
           "closingIssuesReferences")
    )["closingIssuesReferences"]  # fmt: skip
    return {int(n) for n in CLOSING_WORD.findall(body)} | {
        int(issue["number"]) for issue in linked
    }


def unheld_residue(repository: str, pr: int, body: str) -> list[str]:
    """The items of the body's Residue and Known limits that no comment on an
    open issue holds (#1441, docs/planning.md#issue-placement-and-deferral)."""
    if not residue_holders.items(body):
        return []

    @cache
    def comment_issue(comment: int) -> int | None:
        found = residue_read(repository, f"issues/comments/{comment}")
        return int(found["issue_url"].rsplit("/", 1)[1]) if found else None

    @cache
    def ref(number: int) -> residue_holders.Ref | None:
        found = residue_read(repository, f"issues/{number}")
        if found is None:
            return None
        subs = (found.get("sub_issues_summary") or {}).get("total") or 0
        return residue_holders.Ref(
            "pull_request" in found,
            found["state"] == "open",
            subs >= residue_holders.TRACKER_SUB_ISSUES,
        )

    return residue_holders.problems(
        body,
        closing_issues(repository, pr, body),
        residue_holders.part_of(body),
        comment_issue,
        ref,
    )


def print_owed(repository: str, pr: int, body: str, head: str) -> None:
    """For each issue the merge closes, what other text still gives it work
    (#1441): its closer reads only its own comments. A note, never a refusal."""
    try:
        closing = closing_issues(repository, pr, body)
    except (ValueError, KeyError, subprocess.CalledProcessError) as error:
        print(f"Could not read the issues PR #{pr} closes: {error}", flush=True)
        closing = {int(n) for n in CLOSING_WORD.findall(body)}
    for number in sorted(closing):
        try:
            if "pull_request" in (residue_read(repository, f"issues/{number}") or {}):
                continue
            present = subprocess.run(
                ["git", "cat-file", "-e", f"{head}^{{commit}}"],
                cwd=CHECKOUT, capture_output=True, check=False,
            )  # fmt: skip
            at = head if present.returncode == 0 else "origin/rust-migration"
            found = residue_holders.read_owed(number, repository, at, CHECKOUT)
        except (ValueError, RuntimeError, subprocess.CalledProcessError) as error:
            print(f"Could not list what still names #{number}: {error}", flush=True)
            continue
        print(residue_holders.owed_report(number, found), flush=True)


def residue_gate(
    repository: str, pr: int, body: str, override: str | None
) -> list[str]:
    """Refuse residue no open issue holds; under --override, return it as skipped."""
    unheld = unheld_residue(repository, pr, body)
    if unheld and override is None:
        raise ValueError(residue_holders.message(pr, unheld))
    return ["work no open issue holds: " + "; ".join(unheld)] if unheld else []


def still_at(repository: str, pr: int, head: str) -> dict:
    """The PR, read again; raise HeadMoved if a push has moved it off `head`."""
    pull = api(repository, f"pulls/{pr}")
    current_head(pull, head)
    return pull


def ready(args: argparse.Namespace) -> str:
    repository = repository_of(args.repo)
    pull = api(repository, f"pulls/{args.pr}")
    if expected := checkout_head(args.pr, cast(PullHead, pull["head"])):
        pull = pushed_head(repository, args.pr, pull, expected)
    head = expected_head(pull, expected)
    refuse_trap(pull, head, "mark it ready again")
    require_stamp(args.pr, head, args.unstamped)
    require_attribution(args.pr, pull.get("body"))
    # Before the mark a status is missing only because the push started no Quick
    # run; after it, the Quick run the mark starts sets one, and a dispatch would
    # race it. A missing status does not make the mark wrong: enqueue checks again.
    if reason := ensure_full_status(repository, args.pr, head):
        print(f"PR #{args.pr}: {reason}", flush=True)
    quick = latest_quick(repository, head)
    # A push during the reads must not be marked on the old head's stamp: each
    # mark follows a read of the head.
    pull = still_at(repository, args.pr, head)
    refuse_trap(pull, head, "mark it ready again")
    if not pull.get("draft") and quick and quick["conclusion"] == "skipped":
        # Quick skipped a draft; a push landing with the ready mark left only
        # that skip at this head. Marking ready again starts it.
        gh("pr", "ready", str(args.pr), "--repo", repository, "--undo")
        pull = still_at(repository, args.pr, head)
        refuse_trap(pull, head, "mark it ready again")
        gh("pr", "ready", str(args.pr), "--repo", repository)
        print(
            f"PR #{args.pr} at {head} had only a skipped {QUICK}; returned it to "
            "draft and marked it ready again to start one"
        )
        return head
    gh("pr", "ready", str(args.pr), "--repo", repository)
    print(f"PR #{args.pr} at {head} marked ready")
    return head


def ready_command(args: argparse.Namespace) -> None:
    head = ready(args)
    repository = repository_of(args.repo)
    clashes = finished_clashes(repository, args.pr, head)
    notes = two_base_notes(repository, args.pr, head, clashes)
    for line in clash_lines(clashes) + two_bases_lines(notes, PROTECTED_REF):
        print(line, flush=True)
    if args.wait:
        quick_wait(repository_of(args.repo), args.pr, args.timeout, args.interval, head)


def full_already_passed(repository: str, pr: int, head: str) -> bool:
    """Whether an ordinary Full request is unneeded; refuse one queue mode bars."""
    # A new request would reset a passing status, including one carried across a
    # docs-only base update, to pending and repeat the run.
    if run := passed_run(repository, head):
        print(f"PR #{pr} at {head} already passed Full validation: {run}")
        return True
    try:
        queue = variable(repository, "CI_MERGE_QUEUE") == "true"
    except subprocess.CalledProcessError:
        # Reading variables needs its own token permission, which an ordinary
        # request never needed; the plan applies the same rule server-side.
        queue = False
    if queue and changes_definitions(repository, pr):
        raise ValueError(
            "In merge-queue mode a PR changing .github/workflows/ needs root's "
            "reviewed bootstrap Full"
        )
    return False


def label_request(repository: str, pr: int, pull: dict, head: str) -> None:
    if variable(repository, "CI_ON_DEMAND") == "true":
        raise ValueError(
            "Label requests need CI_ON_DEMAND unset; root must review workflow changes first"
        )
    # Remove/add is intentional: only the explicit label event requests a run.
    labels = {label["name"] for label in pull["labels"]}
    if "ci:full" in labels:
        gh("pr", "edit", str(pr), "--repo", repository, "--remove-label", "ci:full")
    validate_pull(api(repository, f"pulls/{pr}"), head)
    gh("pr", "edit", str(pr), "--repo", repository, "--add-label", "ci:full")


# Git's SCP-like remote syntax, `user@host:path`, where the path is not absolute.
SCP_REMOTE = re.compile(r"^(?:[^@/:]+@)?([^/:]+):(?!/)(.+)$")


def github_repository(url: str) -> str | None:
    """The `owner/name` of a remote URL on github.com itself, or None."""
    if "://" in url:
        parts = urlsplit(url)
        if parts.query or parts.fragment:
            return None
        try:
            host, path = parts.hostname, parts.path
        except ValueError:
            return None
    elif scp := SCP_REMOTE.match(url):
        host, path = scp[1].lower(), scp[2]
    else:
        return None
    name = path.strip("/").removesuffix(".git")
    owner_name = name.split("/")
    if host != "github.com" or len(owner_name) != 2 or not all(owner_name):
        return None
    return name


class HeadRepository(TypedDict):
    full_name: str


class PullHead(TypedDict):
    """The fields of a PR's `head` that name its commit, branch and repository."""

    sha: str
    ref: NotRequired[str]
    repo: NotRequired[HeadRepository | None]


def checkout_git(*arguments: str) -> str:
    """A Git query in this tool's checkout; empty when Git answers nothing."""
    found = subprocess.run(
        ["git", "-C", str(vcs.ROOT), *arguments], capture_output=True, text=True
    )
    return found.stdout.strip() if found.returncode == 0 else ""


def checkout_head(pr: int, head: PullHead) -> str | None:
    """This checkout's HEAD when the checkout is the PR's own, else None.

    It is the PR's when its `origin` is the PR's head repository on github.com
    and its branch, or that branch's upstream on origin, is the PR's head
    branch. There a tracking ref that is not at HEAD, ahead or behind, is
    refused at once rather than waited for.
    """
    branch = head.get("ref")
    repository = (head.get("repo") or {"full_name": ""})["full_name"]
    local = checkout_git("symbolic-ref", "--quiet", "--short", "HEAD")
    if not branch or not repository or not local:
        return None
    tracking_ref = f"refs/remotes/origin/{branch}"
    # Fully qualified, so only an upstream on origin can name the PR's branch.
    upstream = checkout_git(
        "rev-parse", "--symbolic-full-name", f"{local}@{{upstream}}"
    )
    remote = github_repository(checkout_git("remote", "get-url", "origin")) or ""
    if (branch != local and upstream != tracking_ref) or (
        remote.lower() != repository.lower()
    ):
        return None
    commit = checkout_git("rev-parse", "HEAD")
    tracking = checkout_git("rev-parse", "--verify", "--quiet", tracking_ref)
    if tracking != commit:
        raise ValueError(
            f"This checkout is PR #{pr}'s branch {branch} at {commit}, but "
            f"origin/{branch} is at {tracking or 'no commit'}: push, update the "
            "checkout, or name the head to request with --head"
        )
    print(
        f"Using this checkout's HEAD {commit}: it is PR #{pr}'s branch "
        f"{branch}, and origin/{branch} is at it",
        flush=True,
    )
    return commit


def requestable(repository: str, args: argparse.Namespace) -> tuple[dict, str] | None:
    """The PR and the head to request for, or None when Full already passed it.

    Without --head, the PR's own checkout names the head it pushed, so a read
    that still shows the previous head waits for the push to show.
    """
    pull = api(repository, f"pulls/{args.pr}")
    expected = args.head or checkout_head(args.pr, cast(PullHead, pull["head"]))
    if expected:
        pull = pushed_head(repository, args.pr, pull, expected)
    head = expected_head(pull, expected)
    require_stamp(args.pr, head, args.unstamped)
    if args.profile == "native":
        require_first_native(
            repository, args.pr, pull["created_at"], head, args.diagnose
        )
    if (
        args.profile == "full"
        and not args.bootstrap
        and full_already_passed(repository, args.pr, head)
    ):
        return None
    if args.bootstrap and args.profile != "full":
        raise ValueError("Bootstrap label requests only support --profile full")
    try:
        return await_mergeable(repository, args.pr, pull, head), head
    except HeadMoved as moved:
        if expected and not args.head:
            # The checkout's head pins the request as --head would: no retry.
            raise ValueError(
                f"{moved}; this checkout's HEAD {expected} was the head to request"
            ) from moved
        raise


# A Cargo feature as the workflows' commands name it.
FEATURE = re.compile(r"\b(openttd-(?:kernels|gui))/([a-z0-9-]+)")


def refuse_stale_merge(repository: str, pr: int, merge: str) -> None:
    """A requested run takes its workflows from the protected branch and all else
    from GitHub's test merge, which GitHub keeps as the base moves. A merge whose
    base has other composite actions, or that lacks a Cargo feature the workflows
    name, fails minutes into a paid build (#1569's `native`, #1568)."""
    run = partial(vcs.git, cwd=CHECKOUT)
    origin = github_repository(run("remote", "get-url", "origin").strip()) or ""
    if origin.lower() != repository.lower():
        raise ValueError(
            f"This checkout's origin is {origin or 'not on github.com'}, so it cannot "
            f"check the test merge of PR #{pr}: request from a checkout of {repository}"
        )
    tip = stacked_base.read_remote(run).tip
    stacked_base.fetch(run, [tip, merge])
    lacks = []
    actions = run("rev-parse", *(f"{c}:.github/actions" for c in (tip, f"{merge}^1")))
    if len(set(actions.split())) > 1:
        lacks.append("its .github/actions/")
    lines = run("grep", "-h", "-e", "--features", tip, "--", ".github/workflows")
    needed: dict[str, set[str]] = {}
    for crate, feature in FEATURE.findall(lines):
        needed.setdefault(crate, set()).add(feature)
    manifests = vcs.blobs(
        merge, (f"rust/{crate}/Cargo.toml" for crate in needed), cwd=CHECKOUT
    )
    for crate, want in sorted(needed.items()):
        manifest = manifests.get(f"rust/{crate}/Cargo.toml", "")
        features = tomllib.loads(manifest).get("features", {}) if manifest else {}
        if not isinstance(features, dict):
            features = {}
        lacks.extend(f"{crate}/{name}" for name in sorted(want - features.keys()))
    if lacks:
        raise ValueError(
            f"GitHub's test merge of PR #{pr} lacks what {PROTECTED_REF}'s workflows "
            f"rely on: {', '.join(lacks)}. Merge origin/{PROTECTED_REF} into its branch "
            "(docs/workflow.md, Integration, step 1), push and request again"
        )


def _resolve_requestable(
    repository: str, args: argparse.Namespace
) -> tuple[dict, str] | None:
    """Run `requestable`, retrying once when a just-pushed head moves while
    GitHub computes mergeability and the caller did not pin `--head`."""
    try:
        return requestable(repository, args)
    except HeadMoved:
        # Just after a push GitHub can still answer with the previous head, then
        # move to the new one while its mergeability is computed. A caller who
        # named no head asked for the current one, so read the PR once more.
        if args.head:
            raise
        print(
            f"PR #{args.pr}'s head moved while GitHub computed its mergeability "
            "(a push just before this request); requesting for the new head",
            flush=True,
        )
        return requestable(repository, args)


def _dispatch_request(
    repository: str,
    pull: dict,
    head: str,
    args: argparse.Namespace,
    *,
    announce_wait: bool = True,
) -> Path:
    """Write a schema-1 request record and dispatch it (bootstrap label or workflow_dispatch)."""
    # The identifier ends with the head, so enqueue finds a head's requests (#922).
    request_id = f"{uuid.uuid4().hex}-{head}"
    record = {
        "schema_version": 1,
        "repository": repository,
        "pr": args.pr,
        "head": head,
        "base": pull["base"]["sha"],
        "profile": args.profile,
        "request": request_id,
        "bootstrap": args.bootstrap,
        "created_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    }
    path = args.request_file or REQUESTS / f"{request_id}.json"
    write_request(path, record)
    # Nothing after this point retries: a second dispatch would repeat a paid run.
    if args.bootstrap:
        label_request(repository, args.pr, pull, head)
    else:
        gh(
            "workflow",
            "run",
            WORKFLOW,
            "--repo",
            repository,
            "--ref",
            PROTECTED_REF,
            "-f",
            f"pr={args.pr}",
            "-f",
            f"head={head}",
            "-f",
            f"profile={args.profile}",
            "-f",
            f"request={request_id}",
        )
    print(
        f"Requested {args.profile} CI for PR #{args.pr} at {head}\nRequest file: {path}"
    )
    if announce_wait and not args.wait:
        print(f"Wait for it as a background job: python3 tools/ci.py wait {path}")
    return path


def request(args: argparse.Namespace) -> Path | None:
    repository = repository_of(args.repo)
    found = _resolve_requestable(repository, args)
    if found is None:
        return None
    pull, head = found
    # A bootstrap run takes its workflows from the test merge too, and `rust` runs
    # Quick alone, on free runners.
    if not args.bootstrap and args.profile != "rust":
        refuse_stale_merge(repository, args.pr, pull["merge_commit_sha"])
    return _dispatch_request(repository, pull, head, args)


class BootstrapInterrupted(BaseException):
    """A termination signal arrived while CI_ON_DEMAND was unset."""

    def __init__(self, signum: int) -> None:
        super().__init__(f"interrupted by signal {signum}")
        self.signum = signum


@dataclass(frozen=True)
class BootstrapActor:
    """Validated attribution fields for the bootstrap audit comment."""

    agent: str
    model: str
    effort: str

    @property
    def line(self) -> str:
        return (
            f"Agent: {self.agent} | Model: {self.model} | "
            f"Reasoning effort: {self.effort}"
        )


@dataclass(frozen=True)
class Invalidation:
    """Outcome of dispatching ci-invalidate.yml for one PR changed in the window."""

    pr: int
    before: str | None
    after: str
    error: str | None = None


@dataclass
class BootstrapWindow:
    """Facts recorded across one CI_ON_DEMAND-unset bootstrap window."""

    repository: str
    pr: int
    head: str
    unset_at: str
    restored_at: str
    run: dict[str, Any] | None = None
    plan: ci_log.Job | None = None
    error: str | None = None
    invalidations: list[Invalidation] | None = None
    list_error: str | None = None


def bootstrap_actor(agent: str, model: str, effort: str) -> BootstrapActor:
    """Validate single-token attribution fields before any GitHub mutation."""
    if not re.fullmatch(r"/[^\s>]+", agent):
        raise ValueError(
            f"--agent takes your agent path, such as /root/routine, not {agent!r}"
        )
    if not re.fullmatch(r"\S+", model):
        raise ValueError(f"--model must be one non-empty token, not {model!r}")
    if not re.fullmatch(r"\S+", effort):
        raise ValueError(
            f"--effort must be one non-empty token (or not-reported-by-host), "
            f"not {effort!r}"
        )
    actor = BootstrapActor(agent, model, effort)
    if not cleanup_contract.ATTRIBUTION.fullmatch(actor.line):
        raise ValueError(f"invalid attribution line: {actor.line!r}")
    return actor


def open_pr_heads(repository: str) -> dict[int, str]:
    """Snapshot open PR head SHAs targeting PROTECTED_REF."""
    rows = json.loads(
        gh(
            "pr",
            "list",
            "--repo",
            repository,
            "--state",
            "open",
            "--base",
            PROTECTED_REF,
            "--limit",
            "1000",
            "--json",
            "number,headRefOid",
        )
    )
    return {int(row["number"]): str(row["headRefOid"]) for row in rows}


def _warn_on_demand_unset(repository: str, detail: str) -> None:
    print(
        f"CI_ON_DEMAND IS UNSET ({detail}): run "
        f"`gh variable set CI_ON_DEMAND --body true --repo {repository}` now",
        file=sys.stderr,
        flush=True,
    )


def _set_on_demand_true(repository: str) -> None:
    """Set CI_ON_DEMAND=true (idempotent), retrying transient or signal-killed
    failures."""
    last_error: subprocess.CalledProcessError | None = None
    for attempt in range(1, READ_ATTEMPTS + 1):
        try:
            gh(
                "variable",
                "set",
                "CI_ON_DEMAND",
                "--body",
                "true",
                "--repo",
                repository,
            )
            return
        except subprocess.CalledProcessError as error:
            last_error = error
            killed = _signal_killed(error)
            if attempt == READ_ATTEMPTS or not (transient(error) or killed):
                break
            kind = "interrupted subprocess" if killed else "transient GitHub error"
            print(
                f"gh variable set CI_ON_DEMAND: {kind}, attempt "
                f"{attempt} of {READ_ATTEMPTS}; trying again",
                file=sys.stderr,
                flush=True,
            )
            if not killed:
                time.sleep(min(RETRY_PAUSE * 2 ** (attempt - 1), LONGEST_PAUSE))
    if last_error is None:
        raise AssertionError("unreachable")
    detail = failure_text(last_error)
    _warn_on_demand_unset(repository, detail)
    raise ValueError(
        f"failed to restore CI_ON_DEMAND=true ({detail}); "
        f"run: gh variable set CI_ON_DEMAND --body true --repo {repository}"
    ) from last_error


def restore_on_demand(repository: str) -> str:
    """Unconditionally restore CI_ON_DEMAND=true and verify the read-back value."""
    _set_on_demand_true(repository)
    restored_at = utc_stamp(datetime.now(timezone.utc))
    try:
        verified = variable(repository, "CI_ON_DEMAND")
    except subprocess.CalledProcessError as error:
        detail = failure_text(error)
        _warn_on_demand_unset(repository, f"verification failed: {detail}")
        raise ValueError(
            f"set CI_ON_DEMAND=true but failed to verify it ({detail}); "
            f"verify with: gh variable list --repo {repository}"
        ) from error
    if verified != "true":
        _warn_on_demand_unset(repository, f"read back {verified!r}")
        raise ValueError(
            f"CI_ON_DEMAND verification failed: expected 'true', got {verified!r}; "
            f"run: gh variable set CI_ON_DEMAND --body true --repo {repository}"
        )
    print(f"Restored CI_ON_DEMAND=true at {restored_at} (verified)", flush=True)
    return restored_at


def _recover_failed_delete(
    repository: str, defer: Callable[[], contextlib.AbstractContextManager[None]]
) -> str | None:
    """After a failed or interrupted delete, confirm CI_ON_DEMAND is still
    'true' (returning None) or restore it (returning `restored_at`)."""
    with defer():
        known_true = False
        try:
            known_true = variable(repository, "CI_ON_DEMAND") == "true"
        except (ValueError, OSError, subprocess.CalledProcessError):
            known_true = False
        if known_true:
            return None
        return restore_on_demand(repository)


def _unset_on_demand(
    repository: str,
    defer: Callable[
        [], contextlib.AbstractContextManager[None]
    ] = contextlib.nullcontext,
) -> tuple[str, str | None, BaseException | None]:
    """Delete CI_ON_DEMAND. Returns `(unset_at, None, None)` on success.

    If deletion raises and CI_ON_DEMAND is confirmed still 'true', re-raises
    directly (no window opened). Otherwise restores CI_ON_DEMAND=true under
    `defer` and returns `(attempted_at, restored_at, error)` so the caller runs
    post-window invalidation and audit before re-raising `error`.
    """
    attempted_at = utc_stamp(datetime.now(timezone.utc))
    try:
        gh("variable", "delete", "CI_ON_DEMAND", "--repo", repository)
    except BaseException as error:
        restored_at = _recover_failed_delete(repository, defer)
        if restored_at is None:
            raise
        return attempted_at, restored_at, error
    unset_at = utc_stamp(datetime.now(timezone.utc))
    print(f"Unset CI_ON_DEMAND at {unset_at}", flush=True)
    return unset_at, None, None


class _TerminationGuard:
    """Convert SIGTERM/SIGHUP into BootstrapInterrupted during the bootstrap
    window, and defer SIGTERM/SIGHUP/SIGINT while `defer()` is active so
    cancellation cannot abort restoring CI_ON_DEMAND=true mid-flight."""

    def __init__(self) -> None:
        self._deferring = False
        self._pending: int | None = None
        self._pending_int = False
        self._previous: dict[int, Any] = {}

    def _handle_term(self, signum: int, _frame: object) -> None:
        if self._deferring:
            if self._pending is None:
                self._pending = signum
            return
        raise BootstrapInterrupted(signum)

    def _handle_int(self, _signum: int, _frame: object) -> None:
        self._pending_int = True

    def __enter__(self) -> _TerminationGuard:
        if threading.current_thread() is threading.main_thread():
            for sig in (signal.SIGTERM, signal.SIGHUP):
                self._previous[sig] = signal.signal(sig, self._handle_term)
        return self

    def __exit__(self, *_exc: object) -> None:
        for sig, handler in self._previous.items():
            signal.signal(sig, handler)
        self._previous.clear()

    @contextlib.contextmanager
    def defer(self) -> Generator[None, None, None]:
        global _isolate_gh_signals
        was_deferring = self._deferring
        was_isolated = _isolate_gh_signals
        self._deferring = True
        _isolate_gh_signals = True
        prev_int: Any = None
        on_main = threading.current_thread() is threading.main_thread()
        if on_main and not was_deferring:
            prev_int = signal.signal(signal.SIGINT, self._handle_int)
        try:
            yield
        finally:
            self._deferring = was_deferring
            _isolate_gh_signals = was_isolated
            if on_main and not was_deferring:
                signal.signal(signal.SIGINT, prev_int)

    def consume_pending(self) -> BaseException | None:
        if self._pending_int:
            self._pending_int = False
            return KeyboardInterrupt()
        if self._pending is not None:
            signum = self._pending
            self._pending = None
            return BootstrapInterrupted(signum)
        return None


def _check_plan_state(
    repository: str, run: dict[str, Any], window: BootstrapWindow
) -> tuple[dict[str, Any], ci_log.Job] | None:
    """Inspect `run`'s jobs for `plan`; return `(run, plan)` when `plan` succeeds,
    raise RunFailed if `plan` fails/skips or the run ends before `plan` finishes."""
    if window.run is None:
        print(f"Bootstrap run: {run['html_url']}", flush=True)
    window.run = run
    jobs = run_jobs(repository, run["id"])
    plan = next((job for job in jobs if job["name"] == "plan"), None)
    if plan is not None:
        window.plan = plan
        if plan["status"] == "completed":
            if plan["conclusion"] == "success":
                return run, plan
            plan_url = plan.get("html_url") or run["html_url"]
            raise RunFailed(
                f"Bootstrap plan job concluded {plan['conclusion']}: {plan_url}",
                repository,
                run["id"],
            )
    if run["status"] == "completed":
        raise RunFailed(
            f"Bootstrap run concluded {run['conclusion']} before plan completed: "
            f"{run['html_url']}",
            repository,
            run["id"],
        )
    return None


def wait_for_plan(
    path: Path, timeout: int, interval: int, window: BootstrapWindow
) -> tuple[dict[str, Any], ci_log.Job]:
    """Poll until the bootstrap run's `plan` job completes (succeeding or failing)."""
    deadline = time.monotonic() + timeout
    poll_interval = min(interval, PLAN_INTERVAL)
    while True:
        record = read_request(path)
        repository = record["repository"]
        current_head(api(repository, f"pulls/{record['pr']}"), record["head"])
        run = recorded_run(path, record)
        if run is not None and (done := _check_plan_state(repository, run, window)):
            return done
        if time.monotonic() >= deadline:
            if window.run is not None:
                raise WaitTimeout(
                    f"Bootstrap plan job did not complete within {timeout} seconds "
                    f"({window.run['html_url']}); CI_ON_DEMAND has been restored to "
                    f"true. Check the run or resume with: python3 tools/ci.py wait {path}"
                )
            raise WaitTimeout(
                f"Bootstrap workflow run did not appear within {timeout} seconds; "
                f"CI_ON_DEMAND has been restored to true. Check PR #{window.pr}'s "
                "Actions runs before retrying."
            )
        time.sleep(min(poll_interval, max(0.0, deadline - time.monotonic())))


def invalidate_window_prs(
    repository: str,
    pr: int,
    before: Mapping[int, str],
    window: BootstrapWindow,
) -> list[Invalidation]:
    """Dispatch ci-invalidate.yml for each other open PR whose head changed or
    that opened during the CI_ON_DEMAND-unset window."""
    try:
        after = open_pr_heads(repository)
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        window.list_error = str(error)
        print(
            f"Warning: could not list open PRs after restoring CI_ON_DEMAND ({error}); "
            f"check open PRs pushed since {window.unset_at} and run "
            f"`gh workflow run {INVALIDATE} --repo {repository} --ref {PROTECTED_REF} "
            "-f pr=N` manually",
            file=sys.stderr,
            flush=True,
        )
        return []
    results: list[Invalidation] = []
    for number, after_sha in sorted(after.items()):
        if number == pr or before.get(number) == after_sha:
            continue
        before_sha = before.get(number)
        command = (
            *("workflow", "run", INVALIDATE, "--repo", repository),
            *("--ref", PROTECTED_REF, "-f", f"pr={number}"),
        )
        try:
            gh(*command)
        except subprocess.CalledProcessError as error:
            detail = failure_text(error)
            print(
                f"Warning: dispatching {INVALIDATE} for PR #{number} failed ({detail}); "
                f"retry with: gh {' '.join(command)}",
                file=sys.stderr,
                flush=True,
            )
            results.append(Invalidation(number, before_sha, after_sha, detail))
        else:
            print(f"Dispatched {INVALIDATE} for PR #{number} ({after_sha})", flush=True)
            results.append(Invalidation(number, before_sha, after_sha))
    window.invalidations = results
    return results


def _format_run_line(window: BootstrapWindow) -> str:
    if window.run and window.plan and window.plan.get("status") == "completed":
        conclusion = window.plan.get("conclusion")
        return (
            f"- Bootstrap Full run: {window.run['html_url']} "
            f"(`plan` conclusion: `{conclusion}`)"
        )
    if window.run and window.error:
        return (
            f"- Bootstrap Full run: {window.run['html_url']} "
            f"(stopped before `plan` completed: {window.error})"
        )
    if window.run:
        return f"- Bootstrap Full run: {window.run['html_url']}"
    return f"- Bootstrap Full run: none ({window.error or 'not started'})"


def _format_invalidation_lines(window: BootstrapWindow) -> list[str]:
    if window.list_error:
        return [
            "- Open PRs invalidated after the window: could not list open PRs "
            f"({window.list_error}); check open PRs pushed during the window manually"
        ]
    if not window.invalidations:
        return [
            "- Open PRs invalidated after the window: none (no other open PR "
            "changed head or opened during the window)"
        ]
    lines = ["- Open PRs invalidated after the window:"]
    for item in window.invalidations:
        change = (
            f"opened at `{item.after}`"
            if item.before is None
            else f"`{item.before}` -> `{item.after}`"
        )
        if item.error is None:
            outcome = f"dispatched `{INVALIDATE}`"
        else:
            outcome = (
                f"dispatch failed: {item.error}; retry: "
                f"`gh workflow run {INVALIDATE} --repo {window.repository} "
                f"--ref {PROTECTED_REF} -f pr={item.pr}`"
            )
        lines.append(f"  - PR #{item.pr}: {change} ({outcome})")
    return lines


def format_bootstrap_comment(window: BootstrapWindow, actor: BootstrapActor) -> str:
    """Format the attributed PR audit comment for one bootstrap window."""
    lines = [
        f"Bootstrap Full window audit (`{window.head}`):",
        "",
        f"- `CI_ON_DEMAND` unset (`gh variable delete CI_ON_DEMAND`): `{window.unset_at}`",
        _format_run_line(window),
        f"- `CI_ON_DEMAND=true` restored (`gh variable set CI_ON_DEMAND --body true`): "
        f"`{window.restored_at}` (verified `CI_ON_DEMAND=true`)",
        *_format_invalidation_lines(window),
        "",
        actor.line,
    ]
    return "\n".join(lines)


def post_bootstrap_comment(window: BootstrapWindow, actor: BootstrapActor) -> str:
    """Post the attributed bootstrap audit comment on the PR; return its URL."""
    body = format_bootstrap_comment(window, actor)
    answer = gh(
        "api",
        "--method",
        "POST",
        f"repos/{window.repository}/issues/{window.pr}/comments",
        "-f",
        f"body={body}",
    )
    url = json.loads(answer).get("html_url", "") if answer else ""
    print(f"Posted bootstrap audit comment: {url or f'PR #{window.pr}'}", flush=True)
    return url


def _finish_bootstrap_comment(
    window: BootstrapWindow,
    actor: BootstrapActor,
    path: Path | None,
    window_error: BaseException | None,
) -> None:
    """Post the audit comment; never mask an existing window error."""
    try:
        post_bootstrap_comment(window, actor)
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        if window_error is not None:
            print(
                f"Warning: could not post bootstrap audit comment ({error})",
                file=sys.stderr,
                flush=True,
            )
            return
        body = format_bootstrap_comment(window, actor)
        resume = (
            f" Resume waiting with: python3 tools/ci.py wait {path}" if path else ""
        )
        print(
            f"Bootstrap audit comment (not posted due to error):\n{body}",
            file=sys.stderr,
            flush=True,
        )
        raise ValueError(
            f"posting bootstrap audit comment failed ({error}); post the audit "
            f"comment above on PR #{window.pr}.{resume}"
        ) from error


def _bootstrap_request_args(
    args: argparse.Namespace, repository: str, head: str | None = None
) -> argparse.Namespace:
    return argparse.Namespace(
        pr=args.pr,
        profile="full",
        bootstrap=True,
        repo=repository,
        head=head if head is not None else args.head,
        unstamped=args.unstamped,
        diagnose=None,
        wait=args.wait,
        request_file=args.request_file,
    )


def _validate_bootstrap(
    repository: str, args: argparse.Namespace
) -> tuple[dict[str, Any], str, dict[int, str]]:
    """Verify stamp, mergeability, workflow change, same-repo head and
    CI_ON_DEMAND=true, then snapshot open PR heads — all before any mutation."""
    found = _resolve_requestable(repository, _bootstrap_request_args(args, repository))
    if found is None:
        raise AssertionError("unreachable")
    pull, head = found
    head_info = pull.get("head") or {}
    if "repo" in head_info:
        head_repo = head_info["repo"]
        full_name = (
            str(head_repo.get("full_name") or "")
            if isinstance(head_repo, Mapping)
            else ""
        )
        if full_name.lower() != repository.lower():
            raise ValueError(
                f"PR #{args.pr} head repository is {full_name or 'deleted'}, not "
                f"{repository}; ci-request.yml only runs bootstrap pull_request "
                "events from the same repository"
            )
    if not changes_definitions(repository, args.pr):
        raise ValueError(
            f"PR #{args.pr} does not change .github/workflows/; "
            "bootstrap Full is only for workflow changes"
        )
    current_on_demand = variable(repository, "CI_ON_DEMAND")
    if current_on_demand != "true":
        raise ValueError(
            f"CI_ON_DEMAND is {current_on_demand!r}, not 'true'; another bootstrap "
            "window may be open or an earlier one left it unset. Restore it with: "
            f"gh variable set CI_ON_DEMAND --body true --repo {repository}"
        )
    before_pulls = open_pr_heads(repository)
    if args.pr in before_pulls and before_pulls[args.pr] != head:
        raise HeadMoved(
            f"PR head changed before unsetting CI_ON_DEMAND: expected {head}, "
            f"snapshot saw {before_pulls[args.pr]}; run bootstrap again for the new head"
        )
    return pull, head, before_pulls


def _invalidation_error(window: BootstrapWindow, path: Path | None) -> str | None:
    """Failure message with copyable recovery commands when post-window
    invalidation is incomplete, or None when every required invalidation
    succeeded."""
    resume = (
        f"\nResume waiting with:\n  python3 tools/ci.py wait {path}" if path else ""
    )
    if window.list_error:
        return (
            f"post-window open PR listing failed ({window.list_error}); check "
            f"open PRs pushed since {window.unset_at} and dispatch:\n"
            f"  gh workflow run {INVALIDATE} --repo {window.repository} "
            f"--ref {PROTECTED_REF} -f pr=N{resume}"
        )
    failed = [item for item in (window.invalidations or []) if item.error]
    if not failed:
        return None
    commands = "\n".join(
        f"  gh workflow run {INVALIDATE} --repo {window.repository} "
        f"--ref {PROTECTED_REF} -f pr={item.pr}"
        for item in failed
    )
    prs = ", ".join(f"#{item.pr}" for item in failed)
    return f"invalidating window PR(s) {prs} failed; retry with:\n{commands}{resume}"


def _error_summary(error: BaseException) -> str:
    if isinstance(error, subprocess.CalledProcessError):
        return failure_text(error)
    return str(error) or type(error).__name__


def _apply_pending_signal(
    guard: _TerminationGuard,
    window: BootstrapWindow,
    window_error: BaseException | None,
) -> BaseException | None:
    pending = guard.consume_pending()
    if pending is None:
        return window_error
    if window_error is None or (
        isinstance(window_error, subprocess.CalledProcessError)
        and _signal_killed(window_error)
    ):
        window.error = _error_summary(pending)
        return pending
    return window_error


def bootstrap(args: argparse.Namespace) -> Path:
    """Automate docs/root-workflow.md's bootstrap Full CI_ON_DEMAND window."""
    actor = bootstrap_actor(args.agent, args.model, args.effort)
    repository = repository_of(args.repo)
    pull, head, before_pulls = _validate_bootstrap(repository, args)
    request_args = _bootstrap_request_args(args, repository, head)
    plan_timeout = min(args.plan_timeout, args.timeout)
    path: Path | None = None
    with _TerminationGuard() as guard:
        unset_at, restored_at, window_error = _unset_on_demand(repository, guard.defer)
        window = BootstrapWindow(repository, args.pr, head, unset_at, restored_at or "")
        if window_error is not None:
            window.error = _error_summary(window_error)
        else:
            try:
                path = _dispatch_request(
                    repository, pull, head, request_args, announce_wait=False
                )
                wait_for_plan(path, plan_timeout, args.interval, window)
            except BaseException as error:
                window_error = error
                window.error = _error_summary(error)
            finally:
                with guard.defer():
                    window.restored_at = restore_on_demand(repository)
        window_error = _apply_pending_signal(guard, window, window_error)
    invalidate_window_prs(repository, args.pr, before_pulls, window)
    _finish_bootstrap_comment(window, actor, path, window_error)
    if window_error is not None:
        raise window_error
    if problem := _invalidation_error(window, path):
        raise ValueError(problem)
    if path is None:
        raise AssertionError("unreachable")
    return path


def read_request(path: Path) -> dict:
    record = json.loads(path.read_text())
    if record.get("schema_version") != 1:
        raise ValueError("Unsupported CI request record schema")
    return record


def recorded_run(path: Path, record: dict) -> dict | None:
    """The request's run, found once by its identity and then kept in its file."""
    repository = record["repository"]
    if record.get("run_id"):
        return api(repository, f"actions/runs/{record['run_id']}")
    runs = api(repository, f"actions/workflows/{WORKFLOW}/runs?per_page=100")[
        "workflow_runs"
    ]
    run = find_run(record, runs)
    if run is None and runs and runs[-1]["created_at"] > record["created_at"]:
        # Newer runs filled the newest page: search from the request, allowing
        # for a clock behind GitHub's.
        made = datetime.fromisoformat(record["created_at"].replace("Z", "+00:00"))
        opened = utc_stamp(made - timedelta(hours=1))
        event = "pull_request" if record["bootstrap"] else "workflow_dispatch"
        found = workflow_runs(repository, event, opened)
        run = find_run(record, cast(list[dict], found))
    if run:
        record["run_id"] = run["id"]
        record["run_url"] = run["html_url"]
        write_request(path, record)
    return run


def status(path: Path) -> tuple[dict, dict | None]:
    record = read_request(path)
    repository = record["repository"]
    current_head(api(repository, f"pulls/{record['pr']}"), record["head"])
    run = recorded_run(path, record)
    if run and run["status"] != "completed":
        run["failed_jobs"] = failed_jobs(repository, run["id"])
    return record, run


def run_jobs(
    repository: str, run_id: int, attempt: int | None = None
) -> list[ci_log.Job]:
    """Every job of the run's attempt, the latest by default, through every page."""
    jobs = f"attempts/{attempt}/jobs?" if attempt else "jobs?filter=latest&"
    pages = json.loads(
        gh(
            "api",
            "--paginate",
            "--slurp",
            f"repos/{repository}/actions/runs/{run_id}/{jobs}per_page=100",
        )
    )
    return [job for page in pages for job in page["jobs"]]


def failed_jobs(repository: str, run_id: int) -> list[ci_log.Job]:
    return [
        job for job in run_jobs(repository, run_id) if job["conclusion"] in JOB_FAILED
    ]


class RunFailed(ValueError):
    """A requested run failed; `run_id` names it for the log summary."""

    def __init__(
        self,
        message: str,
        repository: str,
        run_id: int | None,
        attempt: int | None = None,
    ) -> None:
        super().__init__(message)
        self.repository = repository
        self.run_id = run_id
        self.attempt = attempt


def verify_children(record: dict, run: dict) -> None:
    if run.get("failed_jobs"):
        failed = ", ".join(
            f"{job['name']} ({job['html_url']})" for job in run["failed_jobs"]
        )
        raise RunFailed(
            f"Failed child jobs: {failed}. Other jobs continue; successful jobs remain available for retry.",
            record["repository"],
            run.get("id"),
        )


def verify_completion(record: dict, run: dict) -> None:
    if run["conclusion"] != "success":
        raise RunFailed(
            f"Requested CI concluded {run['conclusion']}: {run['html_url']}",
            record["repository"],
            run.get("id"),
        )
    if record["profile"] != "full":
        return
    repository = record["repository"]
    current_head(api(repository, f"pulls/{record['pr']}"), record["head"])
    combined = api(repository, f"commits/{record['head']}/status")
    matching = [
        item
        for item in combined["statuses"]
        if item["context"] == CONTEXT and item["target_url"] == run["html_url"]
    ]
    if len(matching) != 1 or matching[0]["state"] != "success":
        raise ValueError(
            "This run did not publish a successful Full validation commit status"
        )


class WaitTimeout(Exception):
    """The run is still going when the wait ends; resuming is not a failure."""


def report_failed(jobs: list[ci_log.Job], shown: set[int]) -> None:
    """Print each failed job once, as it appears."""
    for job in jobs:
        if job["id"] not in shown:
            shown.add(job["id"])
            print(f"failed job: {job['name']} ({job['html_url']})", flush=True)


def rerun_hint(
    repository: str, run_id: int, failed: list[ci_log.Job], attempt: int | None = None
) -> str:
    """The failed jobs and the rerun command; a rerun follows the run's latest
    attempt, so a pinned earlier attempt says so."""
    names = ", ".join(job["name"] for job in failed) or "none listed"
    hint = (
        f"failed jobs: {names}; rerun them with: "
        f"gh run rerun {run_id} --failed --repo {repository}"
    )
    if attempt is not None:
        try:
            latest = api(repository, f"actions/runs/{run_id}").get(
                "run_attempt", attempt
            )
        except subprocess.CalledProcessError:
            return hint  # Best effort: the failure itself is already known.
        if latest != attempt:
            hint += (
                f" (it reruns attempt {latest}'s failed jobs, not attempt {attempt}'s)"
            )
    return hint


def wait(path: Path, timeout: int, interval: int, complete: bool = False) -> None:
    """Wait on a request's run. With `complete`, a failed job is reported and
    the wait goes on until the run completes, so it can be rerun."""
    deadline = time.monotonic() + timeout
    previous = None
    shown: set[int] = set()
    while True:
        record, run = status(path)
        state = "awaiting workflow run" if run is None else run["status"]
        if state != previous:
            print(state + (f": {run['html_url']}" if run else ""), flush=True)
            previous = state
        if run and complete:
            report_failed(run.get("failed_jobs") or [], shown)
        elif run:
            verify_children(record, run)
        if run and run["status"] == "completed":
            if complete and run["conclusion"] != "success":
                failed = failed_jobs(record["repository"], run["id"])
                raise RunFailed(
                    f"Requested CI concluded {run['conclusion']}: {run['html_url']}; "
                    + rerun_hint(record["repository"], run["id"], failed),
                    record["repository"],
                    run["id"],
                )
            verify_completion(record, run)
            print(f"{record['profile']} CI passed for {record['head']}")
            return
        if time.monotonic() >= deadline:
            flag = " --complete" if complete else ""
            raise WaitTimeout(
                f"CI still running after {timeout} seconds; "
                f"resume with: python3 tools/ci.py wait {path}{flag}"
            )
        time.sleep(min(interval, max(0, deadline - time.monotonic())))


@dataclass(frozen=True)
class RunTarget:
    """A run and the attempt a wait follows."""

    repository: str
    run_id: int
    attempt: int

    @property
    def url(self) -> str:
        return (
            f"https://github.com/{self.repository}/actions/runs/{self.run_id}"
            f"/attempts/{self.attempt}"
        )


def run_target(text: str, repo: str | None) -> RunTarget:
    """A run ID or URL; a URL with /attempts/N pins that attempt, and otherwise
    the run's latest attempt, read now, is pinned."""
    if match := RUN_URL.fullmatch(text):
        repository, run_id, attempt = match[1], int(match[2]), match[3]
    elif text.isdigit():
        repository, run_id, attempt = repository_of(repo), int(text), None
    else:
        raise ValueError(f"--run takes a run ID or URL, not {text!r}")
    if attempt is None:
        attempt = api(repository, f"actions/runs/{run_id}").get("run_attempt", 1)
    return RunTarget(repository, run_id, int(attempt))


def wait_run(target: RunTarget, timeout: int, interval: int, complete: bool) -> None:
    """Wait on one attempt of any run, with no request record: a cadence run, a
    rerun or a merge-group run."""
    deadline = time.monotonic() + timeout
    previous = None
    shown: set[int] = set()
    path = f"actions/runs/{target.run_id}/attempts/{target.attempt}"
    while True:
        run = api(target.repository, path)
        jobs = run_jobs(target.repository, target.run_id, target.attempt)
        failed = [job for job in jobs if job["conclusion"] in JOB_FAILED]
        if run["status"] != previous:
            print(f"{run['status']}: {target.url}", flush=True)
            previous = run["status"]
        if failed and not complete:
            raise RunFailed(
                f"Failed jobs in {target.url}: "
                + ", ".join(f"{job['name']} ({job['html_url']})" for job in failed)
                + ". Other jobs continue; wait with --complete to see the run end.",
                target.repository,
                target.run_id,
                target.attempt,
            )
        report_failed(failed, shown)
        if run["status"] == "completed":
            if run["conclusion"] == "success":
                print(f"Run {target.run_id} attempt {target.attempt} passed")
                return
            raise RunFailed(
                f"Run {target.url} concluded {run['conclusion']}; "
                + rerun_hint(target.repository, target.run_id, failed, target.attempt),
                target.repository,
                target.run_id,
                target.attempt,
            )
        if time.monotonic() >= deadline:
            flag = " --complete" if complete else ""
            raise WaitTimeout(
                f"Run still going after {timeout} seconds; resume with: "
                f"python3 tools/ci.py wait --run {target.url}{flag}"
            )
        time.sleep(min(interval, max(0, deadline - time.monotonic())))


def quick_wait(
    repository: str, pr: int, timeout: int, interval: int, head: str | None = None
) -> None:
    """Wait for Quick validation at `head` (the PR's head when None); a push
    ends the wait. A skipped run is no verdict: on a draft the wait says to run
    `ready`; on a ready PR it waits up to MERGEABLE_WAIT seconds for the run the
    ready mark starts, then says the same. With no run or only a skip, a PR that
    conflicts ends the wait at once: GitHub starts no Quick run for it. So does
    one with a merge base too many (`merge_base_trap`), whatever Quick says: its
    head cannot queue."""
    pull = api(repository, f"pulls/{pr}")
    head = current_head(pull, head)
    deadline = time.monotonic() + timeout
    grace = time.monotonic() + min(timeout, MERGEABLE_WAIT)
    previous = None
    while True:
        # At every read: a landing can turn a real conflict into this one.
        refuse_trap(pull, head, f"run python3 tools/ci.py ready {pr} --wait")
        quick = latest_quick(repository, head)
        skipped = quick is not None and quick["conclusion"] == "skipped"
        if (quick is None or skipped) and pull.get("mergeable") is False:
            # Before the skip test: a ready PR's only check can be its draft's skip.
            then = (
                f"then start the new head's Quick with: python3 tools/ci.py ready "
                f"{pr} --wait"
                if pull.get("draft")
                else "the new head's Quick starts by itself"
            )
            raise ValueError(
                f"PR #{pr} conflicts with {PROTECTED_REF}, and GitHub starts no "
                f"Quick run for a push while it does: merge origin/{PROTECTED_REF} "
                "into its branch (docs/workflow.md, Integration, step 1) and push; "
                + then
            )
        now = time.monotonic()
        if skipped and now < deadline and (pull.get("draft") or now >= grace):
            raise ValueError(
                f"{QUICK} at {head} only skipped, as it does for a draft; start it "
                f"with: python3 tools/ci.py ready {pr} --wait"
            )
        state = "awaiting Quick" if quick is None or skipped else quick["status"]
        if state != previous:
            where = "" if quick is None or skipped else f": {quick['html_url']}"
            print(f"{QUICK} at {head}: {state}{where}", flush=True)
            previous = state
        if quick and not skipped and quick["status"] == "completed":
            if quick["conclusion"] == "success":
                print(f"{QUICK} passed at {head}")
                return
            found = RUN_URL.search(quick.get("details_url") or "")
            raise RunFailed(
                f"{QUICK} at {head} concluded {quick['conclusion']}: "
                f"{quick['html_url']}",
                repository,
                int(found[2]) if found else None,
            )
        if time.monotonic() >= deadline:
            raise WaitTimeout(
                f"{QUICK} still running after {timeout} seconds; resume with: "
                f"python3 tools/ci.py wait {pr} --quick"
            )
        time.sleep(min(interval, max(0, deadline - time.monotonic())))
        pull = api(repository, f"pulls/{pr}")
        current_head(pull, head)


class RequestRecord(TypedDict):
    """A request file (schema 1); `run_id` and `run_url` once its run is found."""

    schema_version: int
    repository: str
    pr: int
    head: str
    base: str | None
    profile: str
    request: str
    bootstrap: bool
    created_at: str
    run_id: NotRequired[int]
    run_url: NotRequired[str]


@dataclass
class Candidate:
    """A request `wait PR` may choose: its record, its file and where it was found."""

    record: RequestRecord
    path: Path
    source: str  # "local record" or "GitHub"


@dataclass
class DispatchedRun:
    """A requested run, with the profile and request identifier its name gives."""

    run: ci_log.Run
    profile: str
    request: str


def local_requests(repository: str, pr: int, head: str) -> list[Candidate]:
    """This checkout's request records for the PR head, bootstrap labels aside."""
    found = []
    for path in sorted(REQUESTS.glob("*.json")):
        try:
            record = json.loads(path.read_text())
        except (OSError, ValueError):
            continue
        if (
            record.get("schema_version") == 1
            and record.get("repository") == repository
            and record.get("pr") == pr
            and record.get("head") == head
            and not record.get("bootstrap")
        ):
            found.append(Candidate(record, path, "local record"))
    return found


# GitHub's run listing returns at most this many runs of one filtered search.
SEARCH_LIMIT = 1000


def utc_stamp(moment: datetime) -> str:
    return moment.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


class RunsPage(TypedDict):
    """One page of the workflow runs listing."""

    total_count: NotRequired[int]
    workflow_runs: list[ci_log.Run]


def workflow_runs(repository: str, event: str, opened: str) -> list[ci_log.Run]:
    """Every ci-request.yml run of `event` created since `opened`."""
    listing = f"actions/workflows/{WORKFLOW}/runs?event={event}"
    return listed_runs(repository, listing, opened)


def listed_runs(
    repository: str, listing: str, opened: str, until: datetime | None = None
) -> list[ci_log.Run]:
    """Every run of a listing created from `opened` to `until` (now), paginated.
    A search GitHub cuts at its limit is split in two, so a PR open across more
    runs than that is read back to its opening."""
    start = datetime.fromisoformat(opened.replace("Z", "+00:00"))
    if start.tzinfo is None:  # A bare date is UTC, as GitHub reads it.
        start = start.replace(tzinfo=timezone.utc)
    end = until or datetime.now(timezone.utc)
    span = quote(f"{utc_stamp(start)}..{utc_stamp(end)}")
    sep = "&" if "?" in listing else "?"
    pages: list[RunsPage] = json.loads(
        gh(
            "api",
            "--paginate",
            "--slurp",
            f"repos/{repository}/{listing}{sep}created={span}&per_page=100",
        )
    )
    runs = [run for page in pages for run in page["workflow_runs"]]
    total = max((page.get("total_count", 0) for page in pages), default=0)
    if total <= len(runs) or (end - start).total_seconds() < 2:
        return runs
    middle = start + (end - start) / 2
    found = {
        run["id"]: run
        for run in listed_runs(repository, listing, utc_stamp(middle), end)
        + listed_runs(repository, listing, opened, middle)
    }
    return list(found.values())


def pr_dispatched_runs(repository: str, pr: int, opened: str) -> list[DispatchedRun]:
    """The PR's requested runs on GitHub, found by their identifier, which ends with
    the commit they test (#922): every dispatched run since the PR opened at
    `opened`."""
    found = []
    for run in workflow_runs(repository, "workflow_dispatch", opened):
        title = (run.get("display_title") or "").split()
        if (
            len(title) == 5
            and title[0] == "CI"
            and title[1] in PROFILES
            and title[2:4] == ["PR", str(pr)]
            and run.get("head_branch") == PROTECTED_REF
        ):
            found.append(DispatchedRun(run, title[1], title[4]))
    return found


def dispatched_runs(
    repository: str, pr: int, opened: str, head: str
) -> list[DispatchedRun]:
    """The PR's requested runs at `head`."""
    return [
        dispatched
        for dispatched in pr_dispatched_runs(repository, pr, opened)
        if dispatched.request.endswith(f"-{head}")
    ]


def remote_requests(
    repository: str, pr: int, opened: str, head: str
) -> list[Candidate]:
    """Request records rebuilt from the PR head's requested runs on GitHub."""
    found = []
    for dispatched in dispatched_runs(repository, pr, opened, head):
        run = dispatched.run
        record: RequestRecord = {
            "schema_version": 1,
            "repository": repository,
            "pr": pr,
            "head": head,
            "base": None,
            "profile": dispatched.profile,
            "request": dispatched.request,
            "bootstrap": False,
            "created_at": run["created_at"],
            "run_id": run["id"],
            "run_url": run["html_url"],
        }
        path = REQUESTS / f"{dispatched.request}.json"
        found.append(Candidate(record, path, "GitHub"))
    return found


def newest_request(
    candidates: list[Candidate], pr: int, head: str, profile: str | None
) -> Candidate:
    """The newest candidate; the newest of each other profile is named."""
    newest: dict[str, Candidate] = {}
    for candidate in sorted(
        candidates, key=lambda c: (c.record["created_at"], c.record["request"])
    ):
        newest[candidate.record["profile"]] = candidate
    if not newest:
        named = f"{profile} " if profile else ""
        raise ValueError(
            f"No {named}request for PR #{pr} at its head {head}; request one with: "
            f"python3 tools/ci.py request {pr} --profile {profile or 'native'} --wait"
        )
    chosen = max(
        newest.values(), key=lambda c: (c.record["created_at"], c.record["request"])
    )
    for other in sorted(set(newest) - {chosen.record["profile"]}):
        print(
            f"PR #{pr} also has a {other} request at {head}; wait on it with: "
            f"python3 tools/ci.py wait {pr} --profile {other}",
            flush=True,
        )
    return chosen


def resolve_request(repository: str, pr: int, profile: str | None) -> Path:
    """Fix, once, the newest request for the PR's current head among this
    checkout's records and the requested runs GitHub lists, one per request: a
    request made elsewhere counts, and so does one GitHub does not list yet. A
    later request is not followed."""
    pull = api(repository, f"pulls/{pr}")
    head = current_head(pull)
    local = local_requests(repository, pr, head)
    known = {candidate.record["request"] for candidate in local}
    remote = [
        candidate
        for candidate in remote_requests(repository, pr, pull["created_at"], head)
        if candidate.record["request"] not in known
    ]
    chosen = newest_request(
        [c for c in local + remote if profile in (None, c.record["profile"])],
        pr,
        head,
        profile,
    )
    record = chosen.record
    if chosen.source == "GitHub":
        write_request(chosen.path, record)
    print(
        f"Waiting on the newest {record['profile']} request for PR #{pr} at {head} "
        f"(from {chosen.source}): {record.get('run_url') or 'run not listed yet'}",
        flush=True,
    )
    return chosen.path


def queue_state(repository: str, pr: int) -> QueueState:
    owner, name = repository.split("/", 1)
    answer = json.loads(
        gh(
            "api",
            "graphql",
            "-f",
            f"query={QUEUE_STATE}",
            "-F",
            f"owner={owner}",
            "-F",
            f"name={name}",
            "-F",
            f"number={pr}",
        )
    )
    return answer["data"]["repository"]["pullRequest"]


def branch_queue(repository: str, branch: str) -> BranchQueue:
    """The merge queue of a protected branch on github.com. GraphQL answers
    `mergeQueue: null` for a branch with no queue; for the branch asked about
    that means the read missed, so it raises QueueUnread rather than report an
    empty queue, as it does for any other null or missing field."""
    owner, name = repository.split("/", 1)
    # github.com whatever GH_HOST says: the hook asks only for github.com pushes.
    # -f keeps each variable a string; -F would send a name like 2048 as an Int.
    answer = json.loads(
        gh(
            "api",
            "graphql",
            "--hostname",
            "github.com",
            "-f",
            f"query={BASE_QUEUE}",
            "-f",
            f"owner={owner}",
            "-f",
            f"name={name}",
            "-f",
            f"branch={branch}",
        )
    )
    unread = QueueUnread(f"no merge queue reads for {repository} {branch}")
    try:
        entries = answer["data"]["repository"]["mergeQueue"]["entries"]
        return BranchQueue(
            tuple(
                QueueMember(
                    state=str(node["state"]),
                    position=int(node["position"]),
                    number=int(node["pullRequest"]["number"]),
                )
                for node in entries["nodes"]
            ),
            int(entries["totalCount"]),
        )
    except (KeyError, TypeError, ValueError) as error:
        # A null anywhere on the path, a missing queue included, is a missed read.
        raise unread from error


def queue_runs(repository: str, pr: int, opened: str) -> list[QueueRun]:
    """The merge-group runs of the PR opened at `opened`, newest first."""
    runs = cast(list[QueueRun], workflow_runs(repository, "merge_group", opened))
    prefix = f"gh-readonly-queue/{PROTECTED_REF}/pr-{pr}-"
    ours = [run for run in runs if (run["head_branch"] or "").startswith(prefix)]
    return sorted(ours, key=lambda run: run["created_at"], reverse=True)


def queue_run(repository: str, pr: int, opened: str) -> QueueRun | None:
    """The PR's latest merge-group run of the CI request workflow."""
    return next(iter(queue_runs(repository, pr, opened)), None)


def removal(repository: str, pr: int, state: str) -> QueueRemoved:
    pull = api(repository, f"pulls/{pr}")
    run = queue_run(repository, pr, pull["created_at"])
    reason = taken_out(pr, pull["head"]["sha"])
    taken = f"taken out with ci.py dequeue: {reason}"
    if run is None:
        text = f"PR #{pr} left the merge queue ({state}); no merge-group run found"
        text += f"\n{taken}" if reason else ""
        return QueueRemoved(text, repository, None)
    lines = [
        f"PR #{pr} left the merge queue ({state}); merge-group run "
        f"{run['status']}/{run['conclusion']}: {run['html_url']}"
    ]
    if reason:
        lines.append(taken)
    lines += [
        f"failed job: {job['name']} ({job['html_url']})"
        for job in failed_jobs(repository, run["id"])
    ]
    return QueueRemoved("\n".join(lines), repository, run["id"])


def queue_conflict(repository: str, pr: int) -> QueueConflict | None:
    """Disarm auto-merge on a conflicting PR and say what comes next. Auto-merge
    stays armed across a push, so GitHub would queue the new head without
    enqueue's gates read at it. None when the PR no longer conflicts out of
    the queue."""
    disarm = ("pr", "merge", str(pr), "--repo", repository, "--disable-auto")
    try:
        gh(*disarm)
        disarmed = "auto-merge is disarmed"
    except subprocess.CalledProcessError:
        # gh refuses to disarm a PR that entered the queue since the read, and
        # a disarm can take effect though its answer is lost.
        pull = queue_state(repository, pr)
        if (
            pull["state"] != "OPEN"
            or pull["mergeQueueEntry"]
            or pull.get("mergeable") != "CONFLICTING"
        ):
            return None
        disarmed = (
            f"disarm it with `gh {' '.join(disarm)}`"
            if pull["autoMergeRequest"]
            else "auto-merge is disarmed"
        )
    if trap := merge_base_trap(api(repository, f"pulls/{pr}")["head"]["sha"]):
        return QueueConflict(
            f"PR #{pr}: {disarmed}. {trap}, wait for Quick and run enqueue again"
        )
    return QueueConflict(
        f"PR #{pr} conflicts with {PROTECTED_REF}, so GitHub will not queue it; "
        f"{disarmed}. Merge origin/{PROTECTED_REF} into its branch "
        "(docs/workflow.md, Integration, step 1), push, wait for Quick and run "
        "enqueue again"
    )


# Without its lower PR a queued PR's group can only fail (stacked_base.hold).
DEQUEUE = """
mutation($id: ID!) {
  dequeuePullRequest(input: {id: $id}) { clientMutationId }
}
"""


def out_of_queue(repository: str, pulls: Sequence[int]) -> list[int]:
    """Those of `pulls` that are neither merged nor queued."""
    states = {number: queue_state(repository, number) for number in pulls}
    return [
        number
        for number, state in states.items()
        if state["state"] != "MERGED" and not state["mergeQueueEntry"]
    ]


def dequeue(repository: str, pr: int) -> None:
    node = api(repository, f"pulls/{pr}")["node_id"]
    gh("api", "graphql", "-f", f"query={DEQUEUE}", "-f", f"id={node}")


def dequeue_command(args: argparse.Namespace) -> None:
    """Take a PR out of the queue, cancel its group's runs and log the reason. The
    log names each run cancelled here before a job of it had failed: `requeue_gate`
    does not count those as failures (#1690). GitHub lists a group's run some time
    after the entry, so there may be none yet."""
    repository = repository_of(args.repo)
    pull = api(repository, f"pulls/{args.pr}")
    if not queue_state(repository, args.pr)["mergeQueueEntry"]:
        raise ValueError(f"PR #{args.pr} is not in the merge queue")
    dequeue(repository, args.pr)
    head = pull["head"]["sha"]
    log = preflight_stamp.log_override("dequeue", f"PR #{args.pr}", head, args.reason)
    print(f"PR #{args.pr} taken out of the merge queue; logged in {log}", flush=True)
    for run in queue_runs(repository, args.pr, pull["created_at"]):
        if run["status"] == "completed":
            continue
        url = run["html_url"]
        failed = failed_jobs(repository, run["id"])
        try:
            gh("run", "cancel", str(run["id"]), "--repo", repository)
        except subprocess.CalledProcessError as error:
            print(f"{url} not cancelled, so its result counts: {failure_text(error)}")
            continue
        if failed:
            print(f"cancelled {url}, which counts as failed: {failed[0]['name']}")
        else:
            preflight_stamp.log_override(DEQUEUED, url, run["head_sha"], args.reason)
            print(f"cancelled {url}")


def queued_ahead(
    repository: str, pr: int
) -> tuple[stacked_base.Remote, list[tuple[int, str]]]:
    """The PRs queued ahead of this one with their heads, in queue order, and the
    remote they were read from."""
    try:
        queue = branch_queue(repository, PROTECTED_REF)
    except QueueUnread as error:
        raise ValueError(f"{error}; run it again") from error
    entries = sorted(queue.entries, key=lambda entry: entry["position"])
    numbers = [entry["number"] for entry in entries]
    ahead = numbers[: numbers.index(pr)] if pr in numbers else numbers
    remote = stacked_base.read_remote(partial(vcs.git, cwd=CHECKOUT))
    return remote, [(n, remote.pulls[n]) for n in ahead if n in remote.pulls]


def queue_clash(repository: str, pr: int, head: str) -> str | None:
    """Why the head cannot merge behind the PRs queued ahead of it, with what to
    do, or None. GitHub's mergeability compares with the protected branch alone
    (#1380)."""
    remote, heads = queued_ahead(repository, pr)
    run = partial(vcs.git, cwd=CHECKOUT)
    found = stacked_base.queue_clash(run, remote.tip, head, heads)
    if found is None:
        return None
    number, files = found
    if number is None:
        return conflict("run enqueue again")
    clash = (
        f"PR #{pr} conflicts with PR #{number}, which is queued ahead of it, in "
        f"{', '.join(files)}. "
    )
    taken = stacked_base.drawn_merge(run, head, remote.pulls[number])
    landing = [sha for _, sha in heads]
    if stacked_base.bases_once_landed(run, remote.tip, taken, landing) > 1:
        # Those whose head this one holds, too: see `two_base_notes`.
        wait_for = [
            n
            for n, sha in heads
            if n == number or stacked_base.contains(run, head, sha)
        ]
        return (
            f"{clash}Its head would leave two merge bases once it lands (#1442): wait "
            f"for the landing (`{land_wait_command(*wait_for)}`), then merge "
            f"origin/{PROTECTED_REF} into the branch (docs/workflow.md, Integration, "
            "step 1), push, wait for Quick and run enqueue again"
        )
    return (
        f"{clash}Merge #{number}'s head {remote.pulls[number]} into its "
        "branch (docs/workflow.md, Integration, step 1), push, wait for Quick and "
        "run enqueue again"
    )


def _accepted_recheck_at(pr: int, node: Mapping[str, Any]) -> str | None:
    """Earliest accepted re-check/closure timestamp on `pr`, or None."""
    comments: list[review_report.Comment] = [
        {
            "id": index,
            "html_url": str(item.get("url") or ""),
            "created_at": str(item.get("createdAt") or ""),
            "updated_at": str(item.get("updatedAt") or item.get("createdAt") or ""),
            "body": str(item.get("body") or ""),
        }
        for index, item in enumerate((node.get("comments") or {}).get("nodes") or ())
    ]
    reviews: list[review_report.Review] = [
        {
            "html_url": str(item.get("url") or ""),
            "state": str(item.get("state") or ""),
            "body": str(item.get("body") or ""),
            "commit_id": str((item.get("commit") or {}).get("oid") or ""),
            "submitted_at": str(item.get("submittedAt") or ""),
        }
        for item in (node.get("reviews") or {}).get("nodes") or ()
    ]
    accepted = [
        report.reported_at
        for report in review_report.review_reports(comments, reviews, "")
        if report.disposition == "accepted"
        and review_start.stage(pr, report.agent) == "recheck"
        and report.reported_at
    ]
    return min(accepted) if accepted else None


def clash_order_facts(
    repository: str, numbers: Sequence[int]
) -> dict[int, tuple[bool, str | None]]:
    """Batch-read queue membership and earliest accepted re-check timestamp for
    `numbers` in one GraphQL call; empty dict on any read error."""
    if not numbers:
        return {}
    owner, name = repository.split("/", 1)
    fields = (
        "{ mergeQueueEntry { position } "
        "comments(last: 100) { nodes { body createdAt updatedAt url } } "
        "reviews(last: 50) { nodes { body state submittedAt url commit { oid } } } }"
    )
    aliases = " ".join(f"p{n}: pullRequest(number: {n}) {fields}" for n in numbers)
    query = f"query($owner: String!, $name: String!) {{ repository(owner: $owner, name: $name) {{ {aliases} }} }}"
    try:
        answer = json.loads(
            gh(
                "api",
                "graphql",
                "-f",
                f"query={query}",
                "-F",
                f"owner={owner}",
                "-F",
                f"name={name}",
            )
        )
        repo_data = answer["data"]["repository"]
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError):
        return {}
    facts: dict[int, tuple[bool, str | None]] = {}
    for number in numbers:
        node = repo_data.get(f"p{number}")
        if isinstance(node, Mapping):
            facts[number] = (
                bool(node.get("mergeQueueEntry")),
                _accepted_recheck_at(number, node),
            )
    return facts


def _clash_order(
    pr: int,
    own_accepted: str | None,
    other: int,
    other_queued: bool,
    other_accepted: str | None,
) -> str:
    if other_queued or (
        other_accepted is not None
        and (own_accepted is None or (other_accepted, other) < (own_accepted, pr))
    ):
        return "ahead"
    if own_accepted is not None and (
        other_accepted is None or (own_accepted, pr) < (other_accepted, other)
    ):
        return "behind"
    return "undecided"


def finished_clashes(repository: str, pr: int, head: str) -> list[Clash]:
    """The other open PRs — ready, queued, re-check accepted, or stamped — that
    the head conflicts with (#1553, #1442), ordered by acceptance timestamp so
    `state` and `ready` name which PRs are ahead and print `land-wait`. Advice,
    so a failed read is named and stops nothing."""
    run = partial(vcs.git, cwd=CHECKOUT)
    try:
        listed = json.loads(
            gh("api", f"repos/{repository}/pulls?state=open&per_page=100")
        )
        others = {row["number"]: row for row in listed if row["number"] != pr}
        heads = [(number, row["head"]["sha"]) for number, row in others.items()]
        tip = stacked_base.read_remote(run).tip
        raw_clashes = stacked_base.clashes(run, tip, head, heads)
        if not raw_clashes:
            return []
        order_facts = clash_order_facts(repository, [pr, *sorted(raw_clashes)])
        own_accepted = order_facts.get(pr, (False, None))[1]
        found: list[Clash] = []
        for number, files in raw_clashes.items():
            other_queued, other_accepted = order_facts.get(number, (False, None))
            included = (
                not others[number]["draft"]
                or other_queued
                or other_accepted is not None
                or stamped(run, tip, others[number]["head"]["sha"])
            )
            if not included:
                continue
            if order_facts:
                order = _clash_order(
                    pr, own_accepted, number, other_queued, other_accepted
                )
                found.append(
                    Clash(
                        number,
                        files,
                        order=order,
                        queued=other_queued,
                        accepted_at=other_accepted,
                    )
                )
            else:
                found.append(Clash(number, files))
        return found
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"open PRs not compared for conflicts: {error}", file=sys.stderr)
        return []


def two_base_notes(
    repository: str, pr: int, head: str, clashes: Sequence[Clash]
) -> list[TwoBases]:
    """The open PRs whose landing would leave the head two merge bases (#1442):
    each one whose commits it holds, as it stands or once it has taken the base,
    and each finished one of `clashes`, once it has taken that PR's head. GitHub
    reads such a head as conflicting, so each costs a merge, a preflight and a
    Quick more. Advice, so a failed read is named and stops nothing."""
    run = partial(vcs.git, cwd=CHECKOUT)
    try:
        listed = json.loads(
            gh("api", f"repos/{repository}/pulls?state=open&per_page=100")
        )
        pulls = [
            stacked_base.Pull(row["number"], row["head"]["sha"], row["head"]["ref"])
            for row in listed
        ]
        heads = {pull.number: pull.head for pull in pulls}
        branch = next((p.branch for p in pulls if p.number == pr), "")
        remote, ahead = queued_ahead(repository, pr)
        tip = remote.tip
        own = stacked_base.Pull(pr, head, branch)
        created = partial(stacked_base.branch_created, partial(gh, "api"), repository)
        held = stacked_base.foreign_commits(run, own, pulls, tip, created)
        # Each lands on the ones before it: two heads that are safe alone can leave
        # two merge bases together. The queue's order first, then the rest.
        order = [number for number, _ in ahead if number in heads]
        order += sorted(held.keys() - order)
        # The base may be taken once all of them have landed: one that lands after a
        # base update lacks that base.
        below = [number for number in order if number in held]
        updated = stacked_base.drawn_merge(run, head, tip)
        notes = []
        for index, number in enumerate(order, 1):
            if number not in held:
                continue
            landing = [heads[lower] for lower in order[:index]]
            if stacked_base.bases_once_landed(run, tip, head, landing) > 1:
                notes.append(TwoBases(number, "holds", below))
            elif stacked_base.bases_once_landed(run, tip, updated, landing) > 1:
                notes.append(TwoBases(number, "update", below))
        for clash in clashes:
            number = clash.number
            if number in held or number not in heads:
                continue
            taken = stacked_base.drawn_merge(run, head, heads[number])
            after = order if number in order else [*order, number]
            landing = [heads[lower] for lower in after]
            if stacked_base.bases_once_landed(run, tip, taken, landing) > 1:
                notes.append(TwoBases(number, "take", [*below, number]))
        return notes
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        print(f"open PRs not compared for merge bases: {error}", file=sys.stderr)
        return []


def stamped(run: stacked_base.Git, tip: str, head: str) -> bool:
    """Whether a PR's head has a preflight stamp of its own branch."""
    mine = stacked_base.commits(run, head, f"^{tip}")
    return preflight_stamp.stamp_for(head, mine) is not None


def clone_local() -> Path:
    """The `.local` that every worktree of the clone shares."""
    return preflight_stamp.common_local().parent


def build_clash(repository: str, pr: int, head: str) -> str | None:
    """Why the head's Rust does not compile on the protected branch behind the PRs
    queued ahead, or None."""
    remote, heads = queued_ahead(repository, pr)
    return joined_check.refusal(CHECKOUT, clone_local(), head, remote.tip, heads)


def refuse_clash(repository: str, pr: int, head: str) -> None:
    if reason := queue_clash(repository, pr, head):
        raise ValueError(reason)
    if reason := build_clash(repository, pr, head):
        raise ValueError(f"PR #{pr}: {reason}")


def leave_clash(repository: str, pr: int) -> QueueConflict:
    """Take a PR that GitHub cannot merge behind the queue out of it, and say what
    it conflicts with."""
    reason = None
    # What it conflicts with is advice: it leaves the queue without it too.
    with contextlib.suppress(ValueError, subprocess.CalledProcessError):
        head = api(repository, f"pulls/{pr}")["head"]["sha"]
        reason = queue_clash(repository, pr, head)
    dequeue(repository, pr)
    return QueueConflict(
        f"PR #{pr} taken out of the merge queue, where GitHub read it as "
        "UNMERGEABLE. "
        + (
            reason
            or "Merge the head of the PR it conflicts with, one that was queued ahead "
            f"of it, or origin/{PROTECTED_REF} once that has merged, into its branch "
            "(docs/workflow.md, Integration, step 1), push, wait for Quick and run "
            "enqueue again"
        )
    )


def leave_queue(repository: str, pr: int, lost: list[int]) -> QueueRemoved:
    """Take a PR out of the queue after one it stacks on left, and cancel its
    group's runs, which can only fail. Cancelling only saves machine time: a run
    that has just ended refuses it."""
    dequeue(repository, pr)
    runs: list[QueueRun] = []
    with contextlib.suppress(subprocess.CalledProcessError):
        opened = api(repository, f"pulls/{pr}")["created_at"]
        runs = queue_runs(repository, pr, opened)
    for run in runs:
        if run["status"] != "completed":
            with contextlib.suppress(subprocess.CalledProcessError):
                gh("run", "cancel", str(run["id"]), "--repo", repository)
    return QueueRemoved(
        f"PR #{pr} taken out of the merge queue: {stacked_base.names(lost)}, which it "
        "stacks on, left without merging. Queue it again behind that PR, with --retry "
        "at an unchanged head",
        repository,
        None,
    )


def queue_wait(
    repository: str, pr: int, timeout: int, interval: int, below: Sequence[int] = ()
) -> str:
    """Block until the PR merges (return its merge commit) or leaves the queue, as
    it does here once one of the PRs `below` it has."""
    deadline = time.monotonic() + timeout
    previous = None
    suspects: list[int] = []
    while True:
        pull = queue_state(repository, pr)
        commit = pull["mergeCommit"]
        if pull["state"] == "MERGED" and commit:
            return commit["oid"]
        # CONFLICTING is GitHub's computed answer, so one read is enough. A PR
        # with a queue entry is left to GitHub, which removes it (exit 3).
        if conflicting(pull) and (error := queue_conflict(repository, pr)):
            raise error
        if unmergeable(pull):
            raise leave_clash(repository, pr)
        # A merging PR reads for a moment as open and out of the queue before it
        # reads as merged, so a removal counts once a second read confirms it.
        state = queue_position(pull)
        if state is None and previous == "leaving the merge queue":
            raise removal(repository, pr, pull["state"].lower())
        # As above, a merging PR reads for a moment as out of the queue.
        lost = out_of_queue(repository, below) if state else []
        if confirmed := [number for number in lost if number in suspects]:
            raise leave_queue(repository, pr, confirmed)
        suspects = lost
        state = state or "leaving the merge queue"
        if state != previous:
            print(state, flush=True)
            previous = state
        if time.monotonic() >= deadline:
            raise WaitTimeout(
                f"PR #{pr} still queued after {timeout} seconds; "
                f"resume with: python3 tools/ci.py queue-wait {pr} --repo {repository}"
            )
        time.sleep(min(interval, max(0, deadline - time.monotonic())))


class CheckRun(TypedDict):
    """A check run as the check-runs API lists it, with the fields read here."""

    status: str
    conclusion: str | None
    started_at: str | None
    html_url: str
    details_url: NotRequired[str]


def latest_quick(repository: str, head: str) -> CheckRun | None:
    """The head's latest Quick validation check run, from its pull_request run.

    A skipped run carries no verdict: one left from the PR's draft can be stamped
    after the run that validated the same head, so it counts only when no other
    run exists. With no check or only a skip, an unfinished Quick run at the head
    answers as a check in progress.
    """
    checks = api(
        repository, f"commits/{head}/check-runs?check_name={quote(QUICK)}&filter=latest"
    )
    runs: list[CheckRun] = sorted(
        checks["check_runs"],
        key=lambda run: (run["conclusion"] != "skipped", run["started_at"] or ""),
    )
    if runs and runs[-1]["conclusion"] != "skipped":
        return runs[-1]
    return running_quick(repository, head) or (runs[-1] if runs else None)


def running_quick(repository: str, head: str) -> CheckRun | None:
    """The head's unfinished pull_request run of Quick's workflow, as a check in
    progress. The Quick validation check reports Quick's other jobs and appears
    only once they end, so for most of a run the head has no such check, or only
    the skip its draft push left (#1063)."""
    runs: list[ci_log.Run] = api(
        repository,
        f"actions/workflows/{QUICK_WORKFLOW}/runs?event=pull_request"
        f"&head_sha={head}&per_page=100",
    )["workflow_runs"]
    running = [run for run in runs if run["status"] != "completed"]
    if not running:
        return None
    run = max(running, key=lambda run: run.get("run_started_at") or "")
    return CheckRun(
        status=run["status"],
        conclusion=None,
        started_at=run.get("run_started_at"),
        html_url=run["html_url"],
        details_url=run["html_url"],
    )


def bootstrap_runs(
    repository: str, pr: int, opened: str, commits: Collection[str]
) -> list[ci_log.Run]:
    """The PR's ci:full bootstrap label runs of ci-request.yml at `commits`, since
    the PR opened at `opened`, paginated.

    Every label starts a run; only a ci:full bootstrap runs its plan. A run whose
    plan has not been decided yet may be a bootstrap, so an unfinished run counts
    until its plan job is skipped.
    """
    return [
        run
        for run in workflow_runs(repository, "pull_request", opened)
        if runs_for(run, pr) and run.get("head_sha") in commits
        if is_bootstrap(repository, run)
    ]


def runs_for(run: ci_log.Run, pr: int) -> bool:
    """Whether a ci-request.yml run's name, `CI PROFILE PR N ...`, names PR `pr`."""
    return (run.get("display_title") or "").split()[2:4] == ["PR", str(pr)]


def is_bootstrap(repository: str, run: ci_log.Run) -> bool:
    """Whether a label run of ci-request.yml is, or may yet be, a bootstrap: its
    plan ran, or it has not finished and its plan is not yet skipped."""
    plans = [
        job
        for job in api(repository, f"actions/runs/{run['id']}/jobs")["jobs"]
        if job["name"] == "plan"
    ]
    return any(job["conclusion"] != "skipped" for job in plans) or (
        not plans and run["status"] != "completed"
    )


def pr_comparison(repository: str, head: str) -> Comparison:
    compare = api(repository, f"compare/{PROTECTED_REF}...{head}")
    rows = cast(list[CommitRow], compare.get("commits", []))
    return Comparison(rows, bool(rows) and compare.get("total_commits", 0) <= len(rows))


def pr_commits(
    repository: str, head: str, comparison: Comparison | None = None
) -> list[str]:
    """The PR's own commits, oldest first and ending at `head`: those of
    `compare/BASE...HEAD`. A comparison that omits commits counts the head only."""
    found = comparison or pr_comparison(repository, head)
    if not found.complete:
        return [head]
    commits = [row["sha"] for row in found.rows]
    return commits if commits[-1] == head else [*commits, head]


@dataclass
class PrRuns:
    """One read of the PR's commits and of its requested runs on them, which
    `state` shows and `enqueue`'s checks judge."""

    commits: list[str]
    runs: list[TestedRun]
    # The comparison the commits came from, which `enqueue` lists commits from.
    comparison: Comparison | None = None


def pr_requested_runs(
    repository: str, pr: int, opened: str, commits: list[str]
) -> PrRuns:
    """The PR's requested and bootstrap runs on its `commits`, oldest first by
    `(created_at, id)`: the one order `enqueue` and `state` read."""
    found: dict[int, TestedRun] = {}
    for dispatched in pr_dispatched_runs(repository, pr, opened):
        commit = dispatched.request.rpartition("-")[2]
        if commit in commits:
            found[dispatched.run["id"]] = TestedRun(
                dispatched.profile, commit, dispatched.run
            )
    for run in bootstrap_runs(repository, pr, opened, commits):
        found[run["id"]] = TestedRun("full bootstrap", run["head_sha"], run)
    runs = sorted(
        found.values(), key=lambda tested: (tested.run["created_at"], tested.run["id"])
    )
    return PrRuns(commits, runs)


def ejected_head(repository: str, run: QueueRun) -> str:
    """The PR head a merge-group run tested: its group commit's second parent."""
    return api(repository, f"commits/{run['head_sha']}")["parents"][1]["sha"]


def taken_out(pr: int, head: str) -> str | None:
    """Why `dequeue_command` took the PR out at this head, or None where it did not
    or a requeue has since answered it."""
    entry = preflight_stamp.last_logged(("dequeue", "requeue"), f"PR #{pr}", head)
    return entry["reason"] if entry and entry["kind"] == "dequeue" else None


def dequeued(repository: str, run: QueueRun) -> bool:
    """Whether a merge-group run ended only because `dequeue_command` cancelled it.
    GitHub calls a cancelled run so even where a job of it failed by itself, before
    the cancel or while it took effect: such a run has failed."""
    if run["conclusion"] != "cancelled" or not preflight_stamp.last_logged(
        (DEQUEUED,), run["html_url"], run["head_sha"]
    ):
        return False
    return not any(
        job["conclusion"] in FAILED
        and job["name"].rpartition(" / ")[2] not in SUMMARIES
        for job in run_jobs(repository, run["id"])
    )


def requeue_gate(
    repository: str, pr: int, opened: str, head: str, retry: str | None
) -> None:
    """After the queue removes a PR for a failure, it queues again only with a new
    head that has a preflight stamp, or once unchanged after a runner or network
    failure the agent names with --retry. A new head may be behind the base:
    refuse_clash tests it on the current one (#1411).

    A run that `dequeue_command` cancelled is no failure: a new head after it owes
    no stamp here, unless the head taken out had failed by itself before (#1690).
    An unchanged head still needs --retry, which says why the reason is settled,
    whether or not GitHub had listed a run when it was taken out. So the removal
    judged is the last one: a dequeue logged since the newest listed run, or that
    run."""
    reason = taken_out(pr, head)
    if reason is not None and not retry:
        raise ValueError(
            f"PR #{pr} was taken out of the queue at this head ({reason}). "
            "Once that is settled, queue it again with --retry REASON"
        )
    runs = queue_runs(repository, pr, opened)
    last = preflight_stamp.last_logged(("dequeue",), f"PR #{pr}")
    if last and (not runs or last["at"] > runs[0]["created_at"]):
        tested, what = last["commit"], f"its dequeue ({last['reason']})"
    elif runs and runs[0]["conclusion"] in REMOVED:
        last = None
        tested, what = ejected_head(repository, runs[0]), runs[0]["html_url"]
    else:
        return
    failed = [
        run
        for run in runs
        if run["conclusion"] in REMOVED
        and not dequeued(repository, run)
        and ejected_head(repository, run) == tested
    ]
    if tested != head:
        if failed:
            require_stamp(pr, head, None)
        if reason is None:
            return
    elif not retry:
        if last and not failed:
            return  # A requeue has answered the dequeue.
        raise ValueError(
            f"The queue removed PR #{pr} at this head ({what}). Fix the cause and "
            "pass preflight; for a runner or network failure, "
            "queue it once more with --retry REASON"
        )
    elif len(failed) > 1:
        raise ValueError(
            f"PR #{pr} failed the queue {len(failed)} times at {head}; "
            "a second failure goes to root"
        )
    log = preflight_stamp.log_override("requeue", f"PR #{pr}", head, str(retry))
    print(f"Queueing PR #{pr} again unchanged after {what}; logged in {log}")


# The platform cadence: a direct dispatch of this workflow on PROTECTED_REF.
CADENCE_WORKFLOW = "ci-build.yml"
# The cadences `cadence` reads back to the newest that passed.
CADENCE_PAGE = 20


def cadence_state(repository: str, run: ci_log.Run) -> Cadence:
    attempt = run.get("run_attempt", 1)
    created = run.get("created_at", "")

    def cadence(state: str, jobs: list[ci_log.Job]) -> Cadence:
        names = [job["name"] for job in jobs]
        url = f"{run['html_url']}/attempts/{attempt}"
        head = run.get("head_sha", "")
        return Cadence(state, run["id"], attempt, url, created, names, head)

    if run["status"] != "completed":
        return cadence("running", [])
    if run["conclusion"] == "success":
        return cadence("passed", [])
    jobs = run_jobs(repository, run["id"], attempt)
    return cadence("red", [job for job in jobs if job["conclusion"] in JOB_FAILED])


def cadences(repository: str) -> list[Cadence]:
    """The newest cadences back to the newest that passed, newest first, read
    page by page to the end of the listing if none passed. One a later cadence
    passed past is superseded. Any other stays listed, so a rerun that turns
    red after the next cadence is dispatched is still reported."""
    found: list[Cadence] = []
    for number in itertools.count(1):
        page = api(
            repository,
            f"actions/workflows/{CADENCE_WORKFLOW}/runs?event=workflow_dispatch"
            f"&branch={PROTECTED_REF}&per_page={CADENCE_PAGE}&page={number}",
        )
        runs = cast(list[ci_log.Run], page["workflow_runs"])
        for run in runs:
            found.append(cadence_state(repository, run))
            if found[-1].state == "passed":
                return found
        if len(runs) < CADENCE_PAGE:
            return found
    raise AssertionError("unreachable")


CADENCE_LINES = {
    "running": "running: {url}",
    "passed": "passed: {url}",
    "red": "red: {url}: failed jobs {jobs}. A red cadence stops merges until "
    "root judges it",
}


# How many merges apart docs/root-workflow.md's Cadences puts each of these.
CADENCE_MERGES = 10
STOCKTAKE_MERGES = 12
# The roadmap's line on where the fork stands, which each stocktake rewrites.
COUNTED = re.compile(r"^Counted at merge \d+ \(`([0-9a-f]{7,40})`", re.M)


def red_pushes(repository: str, since: str) -> list[ci_log.Run]:
    """The push runs of Quick on PROTECTED_REF since `since` that did not pass at
    their latest completed attempt, newest first. A later push that passes hides
    none (#1604), nor does a rerun before it passes, and a job that ran out of
    time leaves its run `cancelled`."""
    runs = listed_runs(
        repository,
        f"actions/workflows/{QUICK_WORKFLOW}/runs?event=push&branch={PROTECTED_REF}",
        since,
    )
    ended = []
    for run in runs:
        attempt = run.get("run_attempt", 1)
        if run["status"] == "completed":
            ended.append(run)
        elif attempt > 1:  # A rerun under way: the attempt before it stands.
            path = f"actions/runs/{run['id']}/attempts/{attempt - 1}"
            ended.append(cast(ci_log.Run, api(repository, path)))
    red = [run for run in ended if run["conclusion"] not in ("success", "skipped")]
    return sorted(red, key=lambda run: (run["created_at"], run["id"]), reverse=True)


def due_line(what: str, every: int, since: str) -> str:
    """How many merges have landed since the commit `since`, and how far past
    `every` that is."""
    merges = int(
        vcs.git(
            *("rev-list", "--count", "--first-parent", "--merges"),
            f"{since}..{BASE_REF}",
            cwd=CHECKOUT,
        )
    )
    late = merges - every
    state = f"{late} overdue" if late > 0 else "due now" if late == 0 else "not due"
    return f"{what}: {merges} merges since the last, one every {every}: {state}"


def due_lines(dispatched: str | None) -> list[str]:
    """What is due of the platform cadence, last dispatched at the commit
    `dispatched`, and of the stocktake. A count that cannot be read says so."""
    lines = []
    try:
        vcs.git("fetch", "--quiet", "origin", PROTECTED_REF, cwd=CHECKOUT)
        if dispatched:
            lines.append(due_line("Platform cadence", CADENCE_MERGES, dispatched))
        roadmap = vcs.git("show", f"{BASE_REF}:docs/roadmap.md", cwd=CHECKOUT)
        if counted := COUNTED.search(roadmap):
            lines.append(due_line("Stocktake", STOCKTAKE_MERGES, counted[1]))
        else:
            lines.append("Stocktake: docs/roadmap.md has no `Counted at merge` line")
    except (OSError, subprocess.CalledProcessError) as error:
        lines.append(f"Merges since the last cadence or stocktake not counted: {error}")
    return lines


def cadence_command(args: argparse.Namespace) -> None:
    """Print each cadence back to the newest that passed, then each push Quick of
    the base since that one that did not pass, then what is due; exit 1 when a
    cadence or a push is red. --json prints the cadences alone and exits 0."""
    repository = repository_of(args.repo)
    found = cadences(repository)
    if args.json:
        print(json.dumps([asdict(cadence) for cadence in found]))
        return
    if not found:
        print("No platform cadence run found")
    for cadence in found:
        print(
            CADENCE_LINES[cadence.state].format(
                url=cadence.url, jobs=", ".join(cadence.jobs)
            )
        )
    # The last of `found` is the newest that passed, or the oldest there is.
    red_base = red_pushes(repository, found[-1].created) if found else []
    for quick in red_base:
        print(
            f"Quick validation {quick['conclusion']} on {PROTECTED_REF}: "
            f"{quick['html_url']} at {quick.get('head_sha', '')}. A red base "
            "stops merges until root judges it; a passing rerun, or the next "
            "cadence that passes, clears it"
        )
    for line in due_lines(found[0].head if found else None):
        print(line)
    if red_base or any(cadence.state == "red" for cadence in found):
        raise SystemExit(1)


def read_pr_runs(repository: str, pr: int, opened: str, head: str) -> PrRuns:
    """The PR's commits and requested or bootstrap runs on them."""
    comparison = pr_comparison(repository, head)
    commits = pr_commits(repository, head, comparison)
    read = pr_requested_runs(repository, pr, opened, commits)
    read.comparison = comparison
    return read


def failed_steps(repository: str, run: ci_log.Run) -> str:
    """A completed failed run's jobs, each with its failed step, and the rerun
    command, appended to the one-line refusal; empty where the jobs cannot be
    read. The jobs are the attempt the run was read at; when a later attempt has
    started since, it gives no rerun command but asks for a fresh read. A job that failed before any build or test
    is rerun once (docs/workflow.md#checks)."""
    if run["status"] != "completed":
        return ""
    attempt = run.get("run_attempt")
    try:
        jobs = run_jobs(repository, run["id"], attempt)
    except subprocess.CalledProcessError:
        return ""
    failed = [
        cast(ci_log.Job, {**job, "name": f"{job['name']} at step {step['name']!r}"})
        if (step := ci_log.failing_step(job)) and "name" in step
        else job
        for job in jobs
        if job["conclusion"] in JOB_FAILED
    ]
    if not failed:
        return ""
    if attempt is not None:
        try:
            latest = api(repository, f"actions/runs/{run['id']}").get(
                "run_attempt", attempt
            )
        except subprocess.CalledProcessError:
            latest = attempt
        if latest != attempt:
            names = ", ".join(job["name"] for job in failed)
            return (
                f"; attempt {attempt}'s failed jobs: {names}; attempt {latest} has "
                "started since, so read the run again and judge that attempt "
                "(docs/workflow.md#checks) before any rerun"
            )
    return (
        f"; {rerun_hint(repository, run['id'], failed)}; rerun them once "
        "only when each failed before any build or test (docs/workflow.md#checks)"
    )


def gate_run(
    repository: str,
    pr: int,
    head: str,
    read: PrRuns,
    files: Sequence[Mapping[str, Any]] | None = None,
) -> TestedRun:
    """The run `enqueue` reads: the PR's newest requested or bootstrap run on any of
    its own commits, which must have succeeded. A workflow change also needs a
    green bootstrap Full at the head itself (root-workflow.md, CI administration),
    and its newest run there."""
    runs = read.runs
    if not runs:
        raise ValueError(
            f"PR #{pr} has no requested run on its commits up to {head}; "
            f"run ci.py request {pr} --profile native"
        )
    newest = runs[-1]
    run = newest.run
    if run["conclusion"] != "success":
        raise ValueError(
            f"The newest requested run of PR #{pr}, {newest.profile} at "
            f"{newest.commit}, is not green: "
            f"{run['status']}/{run['conclusion']}: {run['html_url']}"
            + failed_steps(repository, run)
        )
    if changes_definitions(repository, pr, files=files):
        if newest.commit != head:
            raise ValueError(
                f"PR #{pr} changes .github/workflows/, so its passing run must be at "
                f"its head {head}; the newest, {newest.profile} {run['html_url']}, "
                f"ran at {newest.commit}"
            )
        bootstraps = [
            tested.run
            for tested in runs
            if tested.profile == "full bootstrap" and tested.commit == head
        ]
        if not bootstraps or bootstraps[-1]["conclusion"] != "success":
            state = bootstraps and bootstraps[-1]["html_url"]
            raise ValueError(
                f"PR #{pr} changes .github/workflows/ and needs root's green "
                f"bootstrap Full at its head {head}: {state or 'none'}"
            )
    return newest


def failed_full(repository: str, pr: int, named: str) -> ci_log.Run:
    """The failed Full of PR `pr` that `named`, a run ID or URL, names: a
    merge-group, requested or bootstrap run of the request workflow that failed
    or was cancelled."""
    match = RUN_URL.fullmatch(named)
    if not match and not named.isdigit():
        raise ValueError(f"--diagnose takes a run ID or URL, not {named!r}")
    if match and (match[1] != repository or match[3] or match[4]):
        raise ValueError(
            f"--diagnose takes a run of {repository}, with no attempt or job: {named}"
        )
    run = cast(
        ci_log.Run, api(repository, f"actions/runs/{match[2] if match else named}")
    )
    queued = (run.get("head_branch") or "").startswith(
        f"gh-readonly-queue/{PROTECTED_REF}/pr-{pr}-"
    )
    title = (run.get("display_title") or "").split()
    full = (
        queued
        if run.get("event") == "merge_group"
        else title[1:4]
        == [
            "full",
            "PR",
            str(pr),
        ]
    )
    if run.get("path") != f".github/workflows/{WORKFLOW}" or not full:
        raise ValueError(f"{run['html_url']} is not a Full of PR #{pr}")
    if run["conclusion"] not in REMOVED:
        raise ValueError(
            f"{run['html_url']} did not fail: {run['status']}/{run['conclusion']}"
        )
    return run


def require_first_native(
    repository: str, pr: int, opened: str, head: str, diagnose: str | None
) -> None:
    """A PR has one `native` run (workflow.md, checks): once one has passed on
    the PR's commits, another needs --diagnose RUN, naming the failed Full it
    diagnoses.

    A paid run that repeats a green one was a quarter of each day's CI spend
    before the rule (#896). A green Full does not count: a checker-only Full
    runs Quick alone. A workflow change needs no exception: the bootstrap Full
    it queues on is its passing run at the head."""
    runs = read_pr_runs(repository, pr, opened, head).runs
    passed = [
        tested
        for tested in runs
        if tested.profile == "native" and tested.run["conclusion"] == "success"
    ]
    if not passed:
        return
    green = passed[-1]
    if diagnose:
        failed = failed_full(repository, pr, diagnose)
        log = preflight_stamp.log_override(
            "diagnose", f"PR #{pr}", head, failed["html_url"]
        )
        print(
            f"PR #{pr} runs `native` again to diagnose {failed['html_url']}; "
            f"logged in {log}"
        )
        return
    raise ValueError(
        f"PR #{pr} has had its one `native` run: it passed at {green.commit} "
        f"({green.run['html_url']}). A review fix or a base update queues on Quick "
        f"validation: run ci.py enqueue {pr}, and the queue's Full runs every job "
        "`native` runs. To diagnose a failed Full, name it: --diagnose RUN"
    )


def pull_checks(pr: int, pull: dict) -> str:
    """enqueue's checks that read only the pull: return the head, or raise. A
    pending mergeability passes: state runs these and must not wait."""
    head = current_head(pull)
    if pull.get("draft"):
        refuse_trap(pull, head, f"mark it ready with ci.py ready {pr}")
        raise ValueError(f"PR #{pr} is a draft; mark it ready with ci.py ready")
    if pull.get("mergeable") is False:
        raise ValueError(github_conflict(head, "enqueue again once Quick is green"))
    require_attribution(pr, pull.get("body"))
    return head


Discussion = tuple[Sequence[Mapping[str, Any]], Sequence[Mapping[str, Any]]]


@dataclass(frozen=True)
class GateOptions:
    """Optional overrides and preloaded discussion for `checked_gate`."""

    no_recheck: str | None = None
    override: str | None = None
    discussion: Discussion | None = None


def enqueue_checks(
    repository: str,
    pr: int,
    pull: dict,
    read: PrRuns | None = None,
    *,
    discussion: Discussion | None = None,
) -> str:
    """enqueue's checks before its requeue gate, read-only: return the head, or
    raise naming the first that fails."""
    return checked_gate(repository, pr, pull, read, GateOptions(discussion=discussion))[
        0
    ]


def checked(
    repository: str, pr: int, pull: dict, read: PrRuns | None = None
) -> tuple[str, PrRuns, list[PostedReport]]:
    """enqueue_checks, also returning the runs and review reports it read."""
    head, read, reports, _ = checked_gate(repository, pr, pull, read)
    return head, read, reports


def checked_gate(
    repository: str,
    pr: int,
    pull: dict,
    read: PrRuns | None = None,
    options: GateOptions | None = None,
) -> tuple[str, PrRuns, list[PostedReport], list[str]]:
    """enqueue_checks, returning the head, runs, independent reports, and
    what --override or --no-recheck skipped."""
    options = options or GateOptions()
    if options.no_recheck is not None and options.override is not None:
        raise ValueError("pass either --no-recheck or --override, not both")
    if options.no_recheck is not None and not options.no_recheck.strip():
        raise ValueError("--no-recheck requires a non-empty REASON")
    if options.override is not None and not options.override.strip():
        raise ValueError("--override requires a non-empty REASON")
    head = pull_checks(pr, pull)
    quick = latest_quick(repository, head)
    if quick and quick["conclusion"] == "skipped":
        raise ValueError(
            f"{QUICK} at {head} only skipped, as it does for a draft; run "
            f"python3 tools/ci.py ready {pr} to start it"
        )
    if not quick or quick["conclusion"] != "success":
        state = (
            quick and f"{quick['status']}/{quick['conclusion']}: {quick['html_url']}"
        )
        raise ValueError(
            f"{QUICK} at {head} is not green: {state}"
            if state
            else f"{QUICK} at {head} is not green: no run. If the push was just "
            f"now, its run has not appeared yet: wait with python3 tools/ci.py wait "
            f"{pr} --quick. If no Quick started, as after a [skip ci] push, push a "
            "commit without [skip ci]"
        )
    if read is None:
        read = read_pr_runs(repository, pr, pull["created_at"], head)
    files = pull_files(repository, pr)
    gate_run(repository, pr, head, read, files=files)
    if options.discussion is not None:
        comments, reviews = options.discussion
    else:
        comments = listing(repository, f"issues/{pr}/comments?per_page=100")
        reviews = listing(repository, f"pulls/{pr}/reviews?per_page=100")
    review_facts = independent_reviews(
        pr, comments, reviews, head, author_of(pull.get("body") or "")
    )
    read.comparison = without_lower(
        read.comparison, stacked_on(repository, pr, pull)[1]
    )
    ctx = ReviewContext(
        repository, pr, pull, head, files, review_facts.reports, read.comparison
    )
    skipped = review_demands(ctx, review_facts, options, (comments, reviews))
    skipped += residue_gate(repository, pr, pull.get("body") or "", options.override)
    return head, read, review_facts.reports, skipped


def stacked_on(repository: str, pr: int, pull: dict) -> tuple[list[int], set[str]]:
    """The queued PRs this one stacks on, and the commits their own gates judge.
    Raise ValueError where it contains commits of an unmerged PR not in the queue."""
    run = partial(vcs.git, cwd=CHECKOUT)
    # The tip after the PRs: one that merges between the two reads is on it.
    read = partial(gh, "api")
    pulls = stacked_base.unmerged_pulls(read, repository)
    own = stacked_base.Pull(pr, pull["head"]["sha"], pull["head"]["ref"])
    created = partial(stacked_base.branch_created, read, repository)
    remote = stacked_base.read_remote(run)
    return stacked_base.queued_below(run, own, pulls, remote, created)


def without_lower(comparison: Comparison | None, lower: set[str]) -> Comparison | None:
    """The comparison without the commits of the PRs below, which their own reviews
    cover. The merge that brought them stays, so a later one needs a re-check."""
    if comparison is None or not lower:
        return comparison
    rows = [row for row in comparison.rows if row["sha"] not in lower]
    return Comparison(rows, comparison.complete)


def stage_one_demand_error(
    pr: int,
    stage_one: ReviewDemand,
    earlier: list[review_start.Review],
    required: tuple[str, ...],
) -> ValueError:
    """Error for missing Stage-1 reports, naming only stages `reviewer` starts."""
    startable: list[str] = []
    blocked: list[tuple[str, str]] = []
    for kind in stage_one.kinds:
        if reason := review_start.refusal(pr, kind, earlier, required):
            blocked.append((kind, reason))
        else:
            startable.append(kind)
    if startable and not blocked:
        return stage_one
    if startable:
        commands = "; ".join(
            f"python3 tools/ci.py reviewer {pr} {kind}" for kind in startable
        )
        notes = "; ".join(f"{kind}: {reason}" for kind, reason in blocked)
        return ValueError(
            f"{stage_one.uncovered}; start with {commands}\n"
            f"Already started or blocked ({notes})."
        )
    waiting = [r.name for r in earlier if r.stage in stage_one.kinds and not r.url]
    if waiting:
        return ValueError(
            f"{stage_one.uncovered}\n"
            f"Started review(s) awaiting a report: {', '.join(waiting)}. "
            "Wait for them, or free one that ended with none with "
            f"python3 tools/ci.py reviewer {pr} --release NAME."
        )
    reasons = [reason for _, reason in blocked]
    return ValueError(
        f"{stage_one.uncovered}\n"
        "ci.py reviewer starts no review for this, as it would be "
        + "; or ".join(dict.fromkeys(reasons))
        + ".\nRoot reads what is uncovered and queues with "
        f"python3 tools/ci.py enqueue {pr} --override 'REASON'"
    )


def blocked_demands_error(
    pr: int,
    pending: list[ReviewDemand],
    refused: list[tuple[ReviewDemand, list[str]]],
    earlier: list[review_start.Review],
    required: tuple[str, ...],
) -> ValueError:
    """Error when `ci.py reviewer` refuses every pending review demand."""
    open_reviews = [r.name for r in earlier if not r.url]
    all_reasons = [reason for _, reasons in refused for reason in reasons]
    lines = [
        *(demand.uncovered for demand in pending),
        "ci.py reviewer starts no review for this, as it would be "
        + "; or ".join(dict.fromkeys(all_reasons))
        + ".",
    ]
    if open_reviews:
        lines.append(
            f"Wait for started review(s) ({', '.join(open_reviews)}) to report, "
            "or free one that ended with none with "
            f"python3 tools/ci.py reviewer {pr} --release NAME."
        )
        return ValueError("\n".join(lines))
    lead = "Root"
    if len(pending) == 1 and pending[0].flag_remedy:
        lines.append(pending[0].flag_remedy)
        if review_start.refusal(pr, "simulation", earlier, required) is None:
            lines.append(
                "For a CI-found simulation fix, start: "
                f"python3 tools/ci.py reviewer {pr} simulation --commits <SHA ...>"
            )
        lead = "Otherwise, root"
    lines.append(
        f"{lead} reads what is uncovered and queues with "
        f"python3 tools/ci.py enqueue {pr} --override 'REASON'"
    )
    return ValueError("\n".join(lines))


def review_demands_error(
    ctx: ReviewContext,
    pending: list[ReviewDemand],
    earlier: list[review_start.Review],
    required: tuple[str, ...],
) -> ValueError:
    """Build the refusal for uncovered demands against `review_start.refusal`."""
    if stage_one := next((d for d in pending if d.stage_one), None):
        return stage_one_demand_error(ctx.pr, stage_one, earlier, required)
    needed_kinds = {kind for demand in pending for kind in demand.kinds}
    if open_covering := [
        r.name
        for r in earlier
        if not r.url
        and (r.stage == "recheck" or review_start.kind_of(ctx.pr, r) in needed_kinds)
    ]:
        return ValueError(
            "\n".join(demand.uncovered for demand in pending)
            + f"\nStarted review(s) awaiting a report: {', '.join(open_covering)}. "
            "Wait for them, or free one that ended with none with "
            f"python3 tools/ci.py reviewer {ctx.pr} --release NAME."
        )
    refused: list[tuple[ReviewDemand, list[str]]] = []
    for index, demand in enumerate(pending):
        reasons = [
            reason
            for kind in demand.kinds
            if (reason := review_start.refusal(ctx.pr, kind, earlier, required))
        ]
        if not reasons:
            others = [
                *(d.uncovered for d, _ in refused),
                *(d.uncovered for d in pending[index + 1 :]),
            ]
            if not others:
                return demand
            return ValueError(
                f"{demand}\nAlso uncovered (cover in that review or after it):\n"
                + "\n".join(others)
            )
        refused.append((demand, reasons))
    return blocked_demands_error(ctx.pr, pending, refused, earlier, required)


def review_demands(
    ctx: ReviewContext,
    review_facts: PrReviewFacts,
    options: GateOptions,
    discussion: Discussion,
) -> list[str]:
    """Refuse what no review covers, or return what an override skipped. The
    refusal names a review only if `ci.py reviewer` would start it; otherwise
    it tells the caller to wait for open starts or have root read what is left
    and queue with `--override`. The re-check comes first: it covers the rest."""
    skipped: list[str] = []
    pending: list[ReviewDemand] = []

    def recheck() -> None:
        if review_gate(ctx, review_facts, options.no_recheck):
            skipped.append("a re-check")

    for check in (
        recheck,
        lambda: unreviewed_base_updates(
            ctx.repository, ctx.pr, ctx.head, review_facts.reports
        ),
        lambda: missing_acceptances(
            ctx.repository, ctx.pr, cast(dict, ctx.pull), ctx.head
        ),
        lambda: enforce_exempt_unsafe(ctx),
    ):
        try:
            check()
        except ReviewDemand as demand:
            skipped.append(demand.uncovered)
            pending.append(demand)
    if options.override is not None:
        if held := [d for d in pending if isinstance(d, AcceptanceDemand)]:
            raise ValueError(held[0].root_block())
    if not pending or options.override is not None:
        return skipped
    found, posted = raw_reports(*discussion, ctx.head)
    earlier = review_start.reviews(ctx.pr, found, review_start.started(ctx.pr), posted)
    required = ci_review_gate.required_stages(ctx)
    raise review_demands_error(ctx, pending, earlier, required)


# The repository this checkout holds, where base updates are classified.
CHECKOUT = Path(__file__).resolve().parents[1]
BASE_REF = f"origin/{PROTECTED_REF}"


def found_by_form(message: str) -> str:
    """Whether a commit message's trailers, as `git interpret-trailers --parse`
    reads them, hold `Found-by:`; else whether a line of the message starts
    with it, which Git does not read (#1213); else none."""
    text = cleaned_message(message)
    parsed = subprocess.run(
        ["git", "interpret-trailers", "--parse", "--no-divider"],
        input=text,
        capture_output=True,
        text=True,
        check=False,
    )
    if found_by_lines_of(parsed.stdout):
        return FOUND_BY_TRAILER
    return FOUND_BY_OUTSIDE if found_by_lines_of(text) else FOUND_BY_NONE


def has_found_by(message: str) -> bool:
    """Whether the message's trailer block holds `Found-by:`. A `Found-by:`
    line in the body with prose after it is no trailer."""
    return found_by_form(message) == FOUND_BY_TRAILER


def is_base_update_merge(row: CommitRow) -> bool:
    """Whether a comparison commit row is a merge whose second parent is on
    BASE_REF. Synthetic 0/1-parent rows never invoke git merge-base."""
    parents = row.get("parents", [])
    if len(parents) < 2:
        return False
    second = parents[1].get("sha", "")
    if not second:
        return False
    return (
        base_update.git_bytes(
            CHECKOUT, "merge-base", "--is-ancestor", second, BASE_REF
        ).returncode
        == 0
    )


def in_checkout(commit: str) -> bool:
    return not base_update.git_bytes(
        CHECKOUT, "cat-file", "-e", f"{commit}^{{commit}}"
    ).returncode


def changed_paths(before: str, after: str) -> set[str]:
    """Paths that differ between two commits, both sides of a rename."""
    names = base_update.git(
        CHECKOUT, "diff", "--no-renames", "--name-only", "-z", before, after, "--"
    )
    return {name for name in names.split("\0") if name}


def needs_no_review(row: CommitRow) -> bool:
    """Whether a later commit leaves a review standing: a base merge, or a
    non-merge commit of docs-only paths, which could go straight to the base."""
    parents = row.get("parents", [])
    if len(parents) != 1:
        return is_base_update_merge(row)
    parent = parents[0].get("sha", "")
    if not all(map(in_checkout, (parent, row["sha"]))):
        return False
    return all(map(preflight_stamp.inert, changed_paths(parent, row["sha"])))


def is_adoption(row: CommitRow) -> bool:
    """Whether a commit that a base review names may be one that moves the branch
    onto what a base merge brought, or readies it for a merge after it (#1537). The
    reviewer read it and says so; the files it changes do not tell, since a merge can
    break a file it leaves alone (#1416, #1449). A fix of a review finding, which
    its `Found-by: review` marks, needs a re-check whoever names it."""
    if len(row["parents"]) != 1:
        return False
    found_by = found_by_lines_of(row["commit"]["message"])
    return not any(re.match(r"(?i)found-by:\s*review\b", line) for line in found_by)


def adopted_commits(ctx: ReviewContext, reports: Sequence[PostedReport]) -> set[str]:
    """The adoption commits that accepted base reviews name beside a base merge.
    A review whose commit is not one of the PR's, or not in this clone, covers
    nothing."""
    accepted = ci_review_gate.accepted_base_reports(ctx.pr, reports)
    if not accepted:
        return set()
    comparison = ctx.comparison or pr_comparison(ctx.repository, ctx.head)
    if not comparison.complete:
        return set()
    rows = {row["sha"]: row for row in comparison.rows}
    found: set[str] = set()
    for report in accepted:
        reviewed = resolve_commit_sha(report.sha, comparison)
        if reviewed not in rows or not in_checkout(reviewed):
            continue
        line = base_update.git(
            CHECKOUT, "rev-list", "--first-parent", "--reverse", reviewed
        ).split()
        named = ci_review_gate.named_commits(report, comparison.rows, line)
        # A review that names no base merge read no base update.
        if any(is_base_update_merge(rows[sha]) for sha in named):
            found |= {sha for sha in named if is_adoption(rows[sha])}
    return found


def uncovered_after(
    sha: str,
    comparison: Comparison | None,
    covered_commits: set[str] | None = None,
) -> tuple[str | None, list[CommitRow]]:
    """Any coverage verification error, and substantive commits after `sha`."""
    coverage = CommitCoverage(comparison, covered_commits or set(), needs_no_review)
    return ci_review_gate.uncovered_after(sha, coverage)


def stage_one_issue(
    stage: str,
    report: PostedReport,
    comparison: Comparison | None,
    covered_commits: set[str] | None = None,
) -> str | None:
    """Why one Stage-1 report does not satisfy State A, or None."""
    coverage = CommitCoverage(comparison, covered_commits or set(), needs_no_review)
    return ci_review_gate.stage_one_issue(stage, report, coverage)


def recheck_issue(
    recheck: PostedReport,
    comparison: Comparison | None,
    covered_commits: set[str] | None = None,
) -> str | None:
    """Why a single re-check does not satisfy State C, or None."""
    coverage = CommitCoverage(comparison, covered_commits or set(), needs_no_review)
    return ci_review_gate.recheck_issue(recheck, coverage)


def review_gate_reasons(
    required: tuple[str, ...],
    stage_reports: Mapping[str, PostedReport],
    rechecks: Sequence[PostedReport],
    comparison: Comparison | None,
    covered_commits: set[str] | None = None,
) -> list[str]:
    """Why the PR is in State D (needs a re-check or --no-recheck), or empty
    for States A (clean stage-1), B (closure check), or C (accepted re-check)."""
    coverage = CommitCoverage(comparison, covered_commits or set(), needs_no_review)
    return ci_review_gate.review_gate_reasons(
        required, stage_reports, rechecks, coverage
    )


def review_gate(
    ctx: ReviewContext,
    review_facts: PrReviewFacts,
    no_recheck: str | None = None,
) -> bool:
    """Enforce Stage-1 presence and States A-D; return True when --no-recheck
    was required to pass State D."""
    return ci_review_gate.review_gate(
        ctx,
        review_facts,
        no_recheck,
        needs_no_review=needs_no_review,
        adopted=adopted_commits(ctx, review_facts.reports),
    )


def found_by_lines(
    comparison: Comparison | None, reports: list[PostedReport]
) -> list[str]:
    """The non-merge commits after the earliest report's commit whose message
    has no `Found-by:` and whose title prefix may be a fix's, and apart those whose `Found-by:` is outside the trailer
    block, or one line saying there are none. It lists and never refuses: those
    commits are pushed and reviewed, and rewording one moves the reviewed head
    and the `native` run's commit."""
    if not reports:
        return ["Found-by: no review report yet, so no commit to list."]
    first = reports[0].sha
    rows = comparison.rows if comparison else []
    at = next((i for i, row in enumerate(rows) if row["sha"].startswith(first)), None)
    if comparison is None or not comparison.complete or at is None:
        why = (
            f"the reported commit {first[:10]} is not among the PR's commits"
            if comparison and comparison.complete
            else "GitHub's comparison omits some of the PR's commits"
        )
        return [f"Found-by: trailers not checked: {why}."]
    forms: dict[str, list[CommitRow]] = {FOUND_BY_NONE: [], FOUND_BY_OUTSIDE: []}
    for row in rows[at + 1 :]:
        if len(row.get("parents", [])) < 2:
            message = row["commit"]["message"]
            form = found_by_form(message)
            if form != FOUND_BY_NONE or owes_found_by(message):
                forms.get(form, []).append(row)
    missing, outside = forms[FOUND_BY_NONE], forms[FOUND_BY_OUTSIDE]
    if not missing and not outside:
        return [
            f"Found-by: no commit after the first review report ({first[:10]}) lacks "
            "the trailer (`Cleanup` and `Doc` commits need none)."
        ]
    lines = []
    if missing:
        lines += [
            f"Found-by: {len(missing)} commit(s) after the first review report "
            f"({first[:10]}) have no `Found-by:` trailer; a review fix ends with "
            "`Found-by: review` (docs/workflow.md#commits-and-pushes):",
            *(f"  {commit_title(row)}" for row in missing),
        ]
    if outside:
        lines += [
            f"Found-by: {len(outside)} commit(s) after the first review report "
            f"({first[:10]}) have `Found-by:` outside the trailer block, which "
            f"Git does not read: {FOUND_BY_REMEDY}:",
            *(
                f"  {commit_title(row)}: "
                + "; ".join(
                    found_by_lines_of(cleaned_message(row["commit"]["message"]))
                )
                for row in outside
            ),
        ]
    return lines


def base_updates_needing_review(
    repository: str, reviewed: str, head: str
) -> tuple[list[base_update.Merge], list[str]]:
    """The base updates after `reviewed` on the head's first-parent line that
    need a reviewer, and that line's commits after `reviewed`, oldest first."""
    try:
        merges = base_update.merges_since(CHECKOUT, reviewed, head)
    except RuntimeError as error:
        raise ValueError(f"Base updates not classified: {error}") from error
    needing = []
    for sha in merges:
        merge = base_update.classify(CHECKOUT, sha, BASE_REF)
        if merge.classification == base_update.NOT_BASE and len(merge.parents) == 2:
            parent = merge.parents[1]
            found = api(repository, f"compare/{PROTECTED_REF}...{parent}")
            if found.get("status") in ("behind", "identical"):
                raise ValueError(
                    f"Merge {sha[:10]}'s second parent {parent[:10]} is on "
                    f"{PROTECTED_REF} but not on the local {BASE_REF}: run git "
                    f"fetch origin {PROTECTED_REF}, then run this again"
                )
            continue  # a merge of another branch: no base update
        if merge.classification == base_update.NEEDS_REVIEW:
            needing.append(merge)
    line = base_update.git(
        CHECKOUT, "rev-list", "--reverse", "--first-parent", f"{reviewed}..{head}"
    ).split()
    return needing, line


def unreviewed_base_updates(
    repository: str, pr: int, head: str, reports: list[PostedReport]
) -> None:
    """Refuse while a base update after the earliest review report resolved a
    conflict that no base review or re-check covers (docs/workflow.md#review)."""
    if not reports:
        return
    for commit in (head, reports[0].sha):
        if base_update.git_bytes(
            CHECKOUT, "rev-parse", "-q", "--verify", f"{commit}^{{commit}}"
        ).returncode:
            raise ValueError(
                f"Commit {commit} is not in this clone; run git fetch origin, then "
                "run this again"
            )
    reviewed = base_update.git(CHECKOUT, "rev-parse", f"{reports[0].sha}^{{commit}}")
    needing, line = base_updates_needing_review(repository, reviewed, head)
    done = covered(pr, needing, line, reports)
    missing = [merge for merge in needing if merge.sha not in done]
    if missing:
        raise ReviewDemand(
            f"PR #{pr} at {head} has {len(missing)} base update(s) with conflicts "
            "after its first review that no base review or re-check covers:\n"
            + "\n".join(
                f"  {merge.sha[:10]} in {', '.join(base_update.review_files([merge])) or 'unparsed output'}"
                for merge in missing
            ),
            ("base",),
            "\nHave one review name them all (docs/workflow.md#review): "
            f"python3 tools/ci.py reviewer {pr} base --commits "
            + " ".join(merge.sha for merge in missing),
        )


def added_records(repository: str, head: str) -> list[dict[str, Any]]:
    """The cleanup records the PR adds at its head.

    They are read from the commit, not the working tree, against the merge base
    GitHub reports, so neither this checkout nor a stale local base matters. A
    queued PR below this one answers for its own records.
    """
    found = api(repository, f"compare/{PROTECTED_REF}...{head}")
    base = found["merge_base_commit"]["sha"]
    for commit in (head, base):
        if not cleanup_contract.has_commit(commit):
            raise ValueError(f"Commit {commit} is not in this clone; fetch it")
    base = stacked_base.gate_base(
        base, head, run=cleanup_contract.git, queued_only=True
    )
    return cleanup_contract.records_between(base, head)


def changed_exempt_unsafe_sites(before_sha: str, head: str) -> list[str]:
    """Exempt unsafe_code sites whose body changed between `before_sha` and `head`.

    lint-policy.py runs as its own process: its parser dependencies re-execute
    the importing process under uv.
    """
    script = CHECKOUT / "tools" / "lint-policy.py"
    command = [sys.executable, str(script), "--changed-exempt-unsafe", before_sha, head]
    done = subprocess.run(command, capture_output=True, text=True)
    if done.returncode != 0:
        detail = (done.stderr or done.stdout).strip()[-2000:]
        raise ValueError(
            f"Checking changed exempt unsafe_code between {before_sha} and {head} "
            f"failed (exit {done.returncode}); run git fetch origin if a commit is "
            f"missing from this clone: {detail}"
        )
    parsed = json.loads(done.stdout)
    if not isinstance(parsed, list) or not all(isinstance(s, str) for s in parsed):
        raise ValueError(
            f"Unexpected output from lint-policy.py --changed-exempt-unsafe "
            f"{before_sha} {head}: {done.stdout.strip()[-200:]}"
        )
    return parsed


def same_items(questions: list[tuple[str, str, str]]) -> list[bool]:
    """Whether each `(site, before, after)` names an item with equal code at both
    commits, from one lint-policy.py process: it parses a file version once."""
    script = Path(__file__).with_name("lint-policy.py")
    done = subprocess.run(
        [sys.executable, str(script), "--same-items"],
        input=json.dumps(questions),
        capture_output=True,
        text=True,
    )
    if done.returncode:
        raise ValueError(
            f"Comparing unsafe_code items failed (exit {done.returncode}); run git "
            "fetch origin if a commit is missing from this clone: "
            f"{(done.stderr or done.stdout).strip()[-2000:]}"
        )
    return json.loads(done.stdout)


def judged_by_report(
    ctx: ReviewContext, reports: Sequence[PostedReport], sites: list[str]
) -> set[str]:
    """The changed unsafe_code items an accepted report lists and whose code is
    equal at its reviewed commit and at the head. The reviewer judged the item as
    it stands, so neither the kind of review nor the commit that changed the item
    matters (#1590). A reviewed commit that is not the PR's, or not in this clone,
    judges nothing."""
    listing_reports = [
        report
        for report in reports
        if report.disposition == "accepted" and report.unsafe_items.intersection(sites)
    ]
    if not listing_reports:
        return set()
    comparison = ctx.comparison or pr_comparison(ctx.repository, ctx.head)
    commits = {row["sha"] for row in comparison.rows}
    questions = [
        (site, reviewed, ctx.head)
        for report in listing_reports
        if (reviewed := resolve_commit_sha(report.sha, comparison)) in commits
        and in_checkout(reviewed)
        for site in sorted(report.unsafe_items.intersection(sites))
    ]
    if not questions:
        return set()
    answers = same_items(questions)
    return {site for (site, *_), same in zip(questions, answers, strict=True) if same}


def changed_unsafe_since_review(ctx: ReviewContext) -> tuple[str, list[str]]:
    """The latest unsafe-inspecting review SHA and any exempt unsafe_code sites
    whose body changed between it and `ctx.head` and that no report judged since."""
    files = ctx.files if ctx.files is not None else pull_files(ctx.repository, ctx.pr)
    if not any(
        isinstance(name := item.get("filename"), str) and name.startswith("rust/")
        for item in files
    ):
        return "", []
    reports = ctx.reports
    if reports is None:
        comments = listing(ctx.repository, f"issues/{ctx.pr}/comments?per_page=100")
        reviews = listing(ctx.repository, f"pulls/{ctx.pr}/reviews?per_page=100")
        reports = independent_reviews(
            ctx.pr, comments, reviews, ctx.head, author_of(ctx.pull.get("body") or "")
        ).reports
    required = ci_review_gate.required_stages(replace(ctx, files=files))
    inspecting = [
        report
        for report in reports
        if inspects_unsafe_code(
            ctx.pr,
            review_start.Review(
                report.agent.rsplit("/", 1)[-1],
                review_start.stage(ctx.pr, report.agent),
                report.posted,
                report.url or None,
                report.disposition,
            ),
            required,
        )
    ]
    if not inspecting:
        return "", []
    latest = max(inspecting, key=lambda report: report.posted)
    latest_sha = resolve_commit_sha(latest.sha, ctx.comparison)
    if ctx.head.startswith(latest_sha):
        return latest_sha, []
    sites = changed_exempt_unsafe_sites(latest_sha, ctx.head)
    owned = base_owned(latest_sha, ctx.head, sites)
    sites = [site for site in sites if site not in owned]
    judged = judged_by_report(ctx, reports, sites) if sites else set()
    return latest_sha, [site for site in sites if site not in judged]


def base_owned(reviewed: str, head: str, sites: list[str]) -> set[str]:
    """The sites whose item at the head is the clean merge of the base's change
    to it into the item as reviewed: base updates brought every change since,
    and CI covers them as it covers the rest of a base update (#1574)."""
    if not sites:
        return set()
    found = [
        base_update.git_bytes(CHECKOUT, "merge-base", commit, BASE_REF)
        for commit in (reviewed, head)
    ]
    # Without both merge bases nothing is the base's: the demand stands.
    if any(done.returncode for done in found):
        return set()
    at_review, at_head = (done.stdout.decode().strip() for done in found)
    if at_review == at_head:
        return set()
    script = Path(__file__).with_name("lint-policy.py")
    questions = [(site, at_review, reviewed, at_head, head) for site in sites]
    done = subprocess.run(
        [sys.executable, str(script), "--merged-items"],
        input=json.dumps(questions),
        capture_output=True,
        text=True,
    )
    if done.returncode:
        raise ValueError(
            f"Comparing unsafe_code items with the base failed (exit "
            f"{done.returncode}); run git fetch origin if a commit is missing from "
            f"this clone: {(done.stderr or done.stdout).strip()[-2000:]}"
        )
    answers = json.loads(done.stdout)
    return {site for site, merged in zip(sites, answers, strict=True) if merged}


def unreviewed_exempt_unsafe(ctx: ReviewContext) -> list[str]:
    """Formatted pending changed exempt unsafe_code items since the latest
    unsafe-inspecting review."""
    latest_sha, sites = changed_unsafe_since_review(ctx)
    return [f"changed unsafe_code since {latest_sha[:10]}: {site}" for site in sites]


def enforce_exempt_unsafe(ctx: ReviewContext) -> None:
    """Refuse queueing when any exempt unsafe_code body changed since the
    latest unsafe-inspecting review (including after closure or --no-recheck)."""
    latest_sha, sites = changed_unsafe_since_review(ctx)
    if not sites:
        return
    raise ReviewDemand(
        f"PR #{ctx.pr} at {ctx.head} changed {len(sites)} exempt unsafe_code item(s) "
        f"since {latest_sha[:10]}:\n" + "\n".join(f"  {site}" for site in sites),
        ("records",),
        "\nHave a records review accept them: "
        f"python3 tools/ci.py reviewer {ctx.pr} records --commits "
        f"{latest_sha[:10]}..{ctx.head[:10]}",
    )


def unaccepted(repository: str, pr: int, body: str, head: str) -> list[dict[str, Any]]:
    """Each record the PR adds at `head` that no reviewer has accepted.

    With Quick green at the head every growth, suppression and exception has a
    record, so every record accepted is what the merge group's gates will read.
    """
    records = [
        record
        for record in added_records(repository, head)
        if record["kind"] in cleanup_contract.NEEDS_REVIEW
    ]
    if not records:
        return []
    author = author_of(body)
    comments = cleanup_contract.discussion(f"repos/{repository}", pr, run=gh)
    return [
        record
        for record in records
        if not cleanup_contract.reviewed(record, comments, author)
    ]


def unaccepted_records(repository: str, pr: int, body: str, head: str) -> list[str]:
    """The names of `unaccepted`'s records."""
    return [
        cleanup_contract.record_name(record)
        for record in unaccepted(repository, pr, body, head)
    ]


class AcceptanceDemand(ReviewDemand):
    """Records without an acceptance, which the merge group refuses whatever
    `enqueue --override` says: root accepts them itself after the third round."""

    def __init__(self, pr: int, head: str, records: list[dict[str, Any]]) -> None:
        names = [cleanup_contract.record_name(record) for record in records]
        super().__init__(
            f"PR #{pr} at {head} lacks {len(names)} cleanup acceptance(s); have "
            "each accepted, or delete a record nothing uses:\n"
            + "\n".join(f"  {line}" for line in names)
            + "\nThe merge group reads each acceptance from the PR's comments and "
            "refuses a record without one, whatever enqueue is told",
            ("records",),
            f"\nStart one: python3 tools/ci.py reviewer {pr} records --commits {head}",
        )
        self.pr, self.head, self.records = pr, head, records

    def root_block(self) -> str:
        """The refusal under --override: the block root posts once it has read
        the records, since no review starts after the third round (#1574)."""
        block = json.dumps({"head": self.head, "accept": self.records}, indent=1)
        return (
            f"{self.uncovered}\n--override passes no cleanup acceptance. Within "
            "the three rounds, have the next review accept them. After them, root "
            "reads each record against the PR's diff and, where it holds, posts "
            "this block in a PR comment under root's own attribution line, then "
            f"runs python3 tools/ci.py enqueue {self.pr} --override 'REASON' "
            "again (docs/workflow.md#review):\n"
            f"```cleanup-acceptance\n{block}\n```"
        )


def missing_acceptances(repository: str, pr: int, pull: dict, head: str) -> None:
    """Refuse, naming each record the PR adds that no reviewer has accepted."""
    if records := unaccepted(repository, pr, pull.get("body") or "", head):
        raise AcceptanceDemand(pr, head, records)


def acceptances_command(args: argparse.Namespace) -> None:
    repository = repository_of(args.repo)
    pull = api(repository, f"pulls/{args.pr}")
    head = pull["head"]["sha"]
    if args.head and not head.startswith(args.head):
        raise ValueError(f"PR #{args.pr} head is {head}, not {args.head}")
    missing = [
        *unaccepted_records(repository, args.pr, pull.get("body") or "", head),
        *unreviewed_exempt_unsafe(ReviewContext(repository, args.pr, pull, head)),
    ]
    if not missing:
        print(f"PR #{args.pr} at {head}: 0 missing cleanup acceptances")
        return
    print(f"PR #{args.pr} at {head}: {len(missing)} missing cleanup acceptance(s):")
    for line in missing:
        print(f"  {line}")


def merge_pull(repository: str, pr: int, head: str) -> None:
    """Run `gh pr merge --match-head-commit`, retrying once on a transient error."""
    merge = ("pr", "merge", str(pr), "--repo", repository, "--merge")
    try:
        gh(*merge, "--match-head-commit", head)
    except subprocess.CalledProcessError as error:
        # The first call may have taken effect before its answer was lost.
        if not transient(error):
            raise
        state = queue_state(repository, pr)
        if not (state["mergeQueueEntry"] or state["autoMergeRequest"]):
            if state.get("mergeable") == "CONFLICTING":
                raise ValueError(
                    github_conflict(head, "enqueue again once Quick is green")
                ) from error
            print("gh pr merge: transient GitHub error; trying once more", flush=True)
            gh(*merge, "--match-head-commit", head)


def wait_below(repository: str, pr: int, below: Sequence[int]) -> bool:
    """Wait until the queued PRs `below` this one have merged; whether there were
    any. GitHub drops a PR queued behind one whose commits it holds within
    seconds (`invalid_merge_commit`: #1613 and #1620, #1604)."""
    if not below:
        return False
    names = stacked_base.names(below)
    print(
        f"PR #{pr} stacks on {names}: waiting for the merge before queueing", flush=True
    )
    deadline = time.monotonic() + QUEUE_TIMEOUT
    suspects: list[int] = []
    while any(queue_state(repository, number)["state"] != "MERGED" for number in below):
        # A merging PR reads for a moment as out of the queue, so two reads count.
        lost = out_of_queue(repository, below)
        if confirmed := [number for number in lost if number in suspects]:
            raise ValueError(
                f"{stacked_base.names(confirmed)}, which PR #{pr} stacks on, left the "
                "merge queue without merging; run enqueue again once it is queued"
            )
        suspects = lost
        if time.monotonic() >= deadline:
            raise WaitTimeout(
                f"{names} has not merged after {QUEUE_TIMEOUT} seconds, so PR #{pr} is "
                f"not queued; resume with: python3 tools/ci.py enqueue {pr}"
            )
        time.sleep(15)
    return True


def enqueue(args: argparse.Namespace) -> str:
    """Queue a PR whose head has green Quick and requested runs, once the queued
    PRs it stacks on have merged; report the entry."""
    no_recheck: str | None = args.no_recheck
    override: str | None = getattr(args, "override", None)
    repository = repository_of(args.repo)
    pull = api(repository, f"pulls/{args.pr}")
    head, read, reports, skipped = checked_gate(
        repository,
        args.pr,
        pull,
        options=GateOptions(no_recheck=no_recheck, override=override),
    )
    if wait_below(repository, args.pr, stacked_on(repository, args.pr, pull)[0]):
        return enqueue(args)  # The base has moved: every check reads it anew.
    for line in found_by_lines(read.comparison, reports):
        print(line, flush=True)
    requeue_gate(repository, args.pr, pull["created_at"], head, args.retry)
    if skipped and override is not None:
        log = preflight_stamp.log_override(
            "enqueue-override", f"PR #{args.pr}", head, override
        )
        print(
            f"Queueing PR #{args.pr} past its review checks, logged in {log}:\n"
            + "\n".join(skipped),
            flush=True,
        )
    elif skipped and no_recheck is not None:
        log = preflight_stamp.log_override(
            "no-recheck", f"PR #{args.pr}", head, no_recheck
        )
        print(f"Queueing PR #{args.pr} without re-check; logged in {log}", flush=True)
    # Without the required status, gh pr merge arms auto-merge and GitHub never
    # queues the PR. This writes, so it stays out of enqueue_checks.
    if reason := ensure_full_status(repository, args.pr, head):
        raise ValueError(f"{reason}; then run ci.py enqueue {args.pr} again")
    # The base can move during the reads and the wait; --match-head-commit sees
    # only the head.
    pull_checks(args.pr, still_at(repository, args.pr, head))
    # Held until the PR is queued, so that of two PRs one sees the other ahead.
    with joined_check.locked(clone_local(), args.pr):
        refuse_clash(repository, args.pr, head)
        merge_pull(repository, args.pr, head)
    # After the merge, so that a failed read cannot hold up the queue.
    print_owed(repository, args.pr, pull.get("body") or "", head)
    state = queue_state(repository, args.pr)
    if entry := state["mergeQueueEntry"]:
        return entry_text(entry)
    if state["autoMergeRequest"]:
        return (
            "auto-merge armed: GitHub queues the PR once its pending required "
            "checks pass"
        )
    raise ValueError(f"PR #{args.pr} is neither queued nor armed for auto-merge")


def enqueue_assessment(
    repository: str,
    pr: int,
    pull: dict,
    read: PrRuns | Exception,
    *,
    discussion: Discussion | None = None,
) -> str:
    """What enqueue's current checks say of the PR, without queueing or logging:
    `pass` or `blocked: <reason>`. Passing them is not permission to merge."""
    try:
        # The pull's own checks first, so a conflict shows past a failed run read.
        pull_checks(pr, pull)
        if isinstance(read, Exception):
            raise read
        head = enqueue_checks(repository, pr, pull, read, discussion=discussion)
        requeue_gate(repository, pr, pull["created_at"], head, None)
    except (ValueError, subprocess.CalledProcessError) as error:
        return f"blocked: {error}"
    return "pass"


def listing(repository: str, path: str) -> list:
    """A paginated REST array, its items as the API gives them."""
    pages = json.loads(gh("api", "--paginate", "--slurp", f"repos/{repository}/{path}"))
    return [item for page in pages for item in page]


def queue_fact(repository: str, pr: int, opened: str) -> QueueFact:
    pull = queue_state(repository, pr)
    if pull["state"] == "MERGED":
        return QueueFact(False, "merged")
    if position := queue_position(pull):
        return QueueFact(True, position)
    last = queue_run(repository, pr, opened)
    text = "not queued"
    if last and last["conclusion"] in REMOVED:
        text += f"; last merge-group run {last['conclusion']}: {last['html_url']}"
    return QueueFact(False, text)


def pull_state(repository: str, pr: int) -> PullState:
    """One PR's state as the tools read it, from one head; refuse a view read
    across a push."""
    pull = api(repository, f"pulls/{pr}")
    head = pull["head"]["sha"]
    comments = listing(repository, f"issues/{pr}/comments?per_page=100")
    reviews = listing(repository, f"pulls/{pr}/reviews?per_page=100")
    reports = review_report.review_reports(comments, reviews, head)
    reports.sort(key=lambda report: report.reported_at, reverse=True)
    quick = latest_quick(repository, head)
    # One read for the view and the checks; a failed read blocks only the checks.
    read: PrRuns | Exception
    try:
        read = read_pr_runs(repository, pr, pull["created_at"], head)
    except (ValueError, subprocess.CalledProcessError) as error:
        read = error
    shown = read if isinstance(read, PrRuns) else PrRuns([head], [])
    facts = PullState(
        repository=repository,
        number=pr,
        title=pull["title"],
        state="merged" if pull.get("merged_at") else pull["state"],
        draft=bool(pull.get("draft")),
        head=head,
        mergeable=mergeable_word(pull),
        quick=run_fact(quick) if quick else None,
        requests=requests_at_head(shown.runs, head),
        newest_request=newest_on_commits(shown.runs, shown.commits),
        queue=queue_fact(repository, pr, pull["created_at"]),
        reports=reports,
        enqueue_checks=enqueue_assessment(
            repository, pr, pull, read, discussion=(comments, reviews)
        ),
        clashes=[]
        if pull["state"] != "open"
        else finished_clashes(repository, pr, head),
    )
    if pull["state"] == "open":
        facts.two_bases = two_base_notes(repository, pr, head, facts.clashes)
    end = api(repository, f"pulls/{pr}")["head"]["sha"]
    if end != head:
        raise ValueError(
            f"PR #{pr} head moved from {head} to {end} while its state was read; "
            f"run python3 tools/ci.py state {pr} again"
        )
    return facts


def show_state(repository: str, pr: int, as_json: bool) -> None:
    facts = pull_state(repository, pr)
    text = (
        json.dumps(asdict(facts), indent=2)
        if as_json
        else "\n".join(state_lines(facts))
    )
    print(text)


def pr_runs(repository: str, pr: int, profile: str | None) -> tuple[str, list[PrRun]]:
    """The PR's head and its candidate runs: requested runs at that head and
    merge-group runs."""
    pull = api(repository, f"pulls/{pr}")
    head = pull["head"]["sha"]
    runs = []
    if profile != "queue":
        runs += [
            PrRun(
                f"requested {d.profile}",
                d.run["id"],
                d.run.get("run_attempt", 1),
                d.run["created_at"],
                d.run["html_url"],
            )
            for d in dispatched_runs(repository, pr, pull["created_at"], head)
            if profile in (None, d.profile)
        ]
    if profile in (None, "queue"):
        runs += [
            PrRun(
                "merge-group",
                run["id"],
                run.get("run_attempt", 1),
                run["created_at"],
                run["html_url"],
                run,
            )
            for run in queue_runs(repository, pr, pull["created_at"])
        ]
    return head, runs


def pr_run(repository: str, pr: int, profile: str | None) -> int:
    """The newest of the PR's candidate runs, saying which it chose and why."""
    head, runs = pr_runs(repository, pr, profile)
    if not runs:
        raise ValueError(
            f"PR #{pr} has no {profile or 'requested'} run at its head {head} and no "
            "merge-group run; pass the run ID or URL: python3 tools/ci.py log RUN"
        )
    runs.sort(key=lambda run: (run.created_at, run.run_id))
    chosen = runs[-1]
    group = chosen.group
    tested = head if group is None else ejected_head(repository, group)
    print(
        f"Selected the newest {chosen.kind} run for PR #{pr}: run {chosen.run_id} "
        f"attempt {chosen.attempt}, tested head {tested} "
        f"(PR head {head}): {chosen.url}"
    )
    others = {run.kind: run for run in runs if run.kind != chosen.kind}
    if others:
        listed = ", ".join(f"{kind} run {run.run_id}" for kind, run in others.items())
        print(f"Also found: {listed}; pass --profile or the run ID to read another")
    return chosen.run_id


def request_run(path: Path) -> tuple[str, int]:
    record = read_request(path)
    run = recorded_run(path, record)
    if run is None:
        raise ValueError(
            f"The request in {path} has no run yet; wait for it: "
            f"python3 tools/ci.py wait {path}"
        )
    return record["repository"], run["id"]


def log_target(args: argparse.Namespace) -> LogTarget:
    """The run, attempt and job that `log`'s arguments name."""
    if (args.pr is None) == (args.target is None):
        raise ValueError(
            "name one run: python3 tools/ci.py log RUN_ID|RUN_URL|JOB_URL|"
            "REQUEST_FILE, or python3 tools/ci.py log --pr N"
        )
    if args.pr is not None:
        repository = repository_of(args.repo)
        return LogTarget(repository, pr_run(repository, args.pr, args.profile))
    if match := RUN_URL.fullmatch(args.target):
        attempt, job = (int(n) if n else None for n in (match[3], match[4]))
        return LogTarget(match[1], int(match[2]), attempt, job)
    if args.target.isdigit():
        return LogTarget(repository_of(args.repo), int(args.target))
    return LogTarget(*request_run(Path(args.target)))


def selected_jobs(
    repository: str, jobs: list[ci_log.Job], job_id: int | None, name: str | None
) -> list[ci_log.Job]:
    if job_id is not None:
        return [cast(ci_log.Job, api(repository, f"actions/jobs/{job_id}"))]
    if name:
        return [job for job in jobs if name.lower() in job["name"].lower()]
    return [job for job in jobs if job["conclusion"] in JOB_FAILED]


def log_lines(target: LogTarget, args: argparse.Namespace) -> list[str]:
    """The run's heading, then each selected job's log as `args` asks."""
    grep: str | None = args.grep
    pattern = re.compile(grep) if grep else None
    repository = target.repository
    attempt = f"/attempts/{target.attempt}" if target.attempt else ""
    run = cast(ci_log.Run, api(repository, f"actions/runs/{target.run_id}{attempt}"))
    jobs = run_jobs(repository, target.run_id, target.attempt)
    lines = ci_log.run_heading(run, jobs)
    chosen = selected_jobs(repository, jobs, target.job_id, args.job)
    if not chosen:
        lines.append(no_jobs(run, jobs, args.job))
    for job in chosen:
        lines += ci_log.job_report(repository, job, pattern, args.full)
    return lines


def show_log(args: argparse.Namespace) -> None:
    print("\n".join(log_lines(log_target(args), args)))


def failure_logs(
    repository: str, run_id: int | None, attempt: int | None = None
) -> None:
    """Best effort: the failed jobs' summary after a failed wait, of the attempt
    the wait pinned. A failure to read them prints one line and changes no exit
    status."""
    if run_id is None:
        return
    summary = argparse.Namespace(job=None, grep=None, full=False)
    try:
        lines = log_lines(LogTarget(repository, run_id, attempt), summary)
        print("\n".join(lines), flush=True)
    except Exception as error:  # Any failure here must keep the wait's status.
        target = (
            f"https://github.com/{repository}/actions/runs/{run_id}/attempts/{attempt}"
            if attempt
            else f"{run_id} --repo {repository}"
        )
        print(
            f"Could not read the failed jobs' logs ({error}); read them with: "
            f"python3 tools/ci.py log {target}",
            flush=True,
        )


def control(repository: str, run: dict, branches: dict[int, str]) -> bool:
    """Whether a run tested a negative control: a PR branch under CONTROL."""
    branch = run.get("head_branch") or ""
    queued = branch.removeprefix(f"gh-readonly-queue/{PROTECTED_REF}/pr-")
    title = (run.get("display_title") or "").split()
    if queued != branch:
        number = int(queued.split("-")[0])
    elif run.get("event") == "workflow_dispatch" and title[2:3] == ["PR"]:
        number = int(title[3])
    else:
        return branch.startswith(CONTROL)
    if number not in branches:
        branches[number] = api(repository, f"pulls/{number}")["head"]["ref"]
    return branches[number].startswith(CONTROL)


def failed_attempts(repository: str, run: dict) -> list[int]:
    """Every attempt number of `run` whose conclusion is in FAILED."""
    latest = int(run.get("run_attempt", 1) or 1)
    attempts: list[int] = []
    if latest > 1:
        for attempt in range(1, latest):
            prior = api(repository, f"actions/runs/{run['id']}/attempts/{attempt}")
            if prior.get("conclusion") in FAILED:
                attempts.append(attempt)
    if run.get("conclusion") in FAILED:
        attempts.append(latest)
    return attempts


def failures(args: argparse.Namespace) -> None:
    """Count failed workflow attempts since a date, leaving out negative controls."""
    repository = repository_of(args.repo)
    runs = [
        cast(dict, run) for run in listed_runs(repository, "actions/runs", args.since)
    ]
    branches: dict[int, str] = {}
    all_entries: list[tuple[dict, int]] = []
    control_entries: list[tuple[dict, int]] = []
    for run in runs:
        attempts = failed_attempts(repository, run)
        if not attempts:
            continue
        is_control = control(repository, run, branches)
        for attempt in attempts:
            entry = (run, attempt)
            all_entries.append(entry)
            if is_control:
                control_entries.append(entry)
    counted = (
        all_entries
        if args.controls
        else [entry for entry in all_entries if entry not in control_entries]
    )
    for run, attempt in counted:
        latest = int(run.get("run_attempt", 1) or 1)
        url = f"{run['html_url']}/attempts/{attempt}" if latest > 1 else run["html_url"]
        print(f"{url} {run['name']}: {run.get('display_title')}")
    left = "" if args.controls else f", leaving out {len(control_entries)} on {CONTROL}"
    run_count = len({run.get("id", id(run)) for run, _ in counted})
    runs_note = f" ({run_count} runs)" if run_count != len(counted) else ""
    print(f"{len(counted)} failed attempts{runs_note} since {args.since}{left}")


def report_status(path: Path) -> None:
    record, run = status(path)
    print(json.dumps({"request": record, "run": run}, indent=2))
    if run:
        verify_children(record, run)
    if run and run["status"] == "completed":
        verify_completion(record, run)


def positive(text: str) -> int:
    value = int(text)
    if value <= 0:
        raise argparse.ArgumentTypeError("must be positive")
    return value


def sha(text: str) -> str:
    if not 7 <= len(text) <= 40 or any(c not in "0123456789abcdef" for c in text):
        raise argparse.ArgumentTypeError("must be 7 to 40 lowercase hex digits")
    return text


def complete_option(parser: argparse.ArgumentParser) -> None:
    parser.add_argument(
        "--complete",
        action="store_true",
        help="report failed jobs as they appear but exit only when the run "
        "completes, so gh run rerun --failed can follow",
    )


def timing(parser: argparse.ArgumentParser) -> None:
    parser.add_argument(
        "--timeout",
        type=positive,
        default=WAIT_TIMEOUT,
        help=f"seconds to wait before exit 2 (default {WAIT_TIMEOUT})",
    )
    parser.add_argument("--interval", type=positive, default=15)


def wait_command(args: argparse.Namespace) -> None:
    """`wait PR|REQUEST_FILE`, `wait PR --quick` or `wait --run RUN`."""
    if args.run is not None:
        if args.target or args.profile or args.quick:
            raise ValueError("--run names the run; give no PR, request or --profile")
        target = run_target(args.run, args.repo)
        wait_run(target, args.timeout, args.interval, args.complete)
    elif args.target is None:
        raise ValueError("name a PR, a request file or --run RUN")
    elif args.quick:
        if not args.target.isdigit() or args.profile or args.complete:
            raise ValueError("--quick takes a PR number and no other option")
        quick_wait(
            repository_of(args.repo), int(args.target), args.timeout, args.interval
        )
    else:
        wait(wait_target(args), args.timeout, args.interval, args.complete)


def wait_target(args: argparse.Namespace) -> Path:
    """A wait's request file: the one named, or the one a PR number resolves to."""
    if args.target.isdigit():
        return resolve_request(repository_of(args.repo), int(args.target), args.profile)
    if args.profile or args.repo:
        raise ValueError(
            "--profile and --repo apply to a PR number; a request file names both"
        )
    return Path(args.target)


def land_wait(
    repository: str, pr: int, timeout: int, interval: int, rest: Sequence[int] = ()
) -> str:
    """Block until another agent's PR merges, queued yet or not; return its merge
    commit. Read-only, unlike `queue_wait`, which acts on a PR that cannot merge.
    A timeout's resume command also names the `rest`, still to be waited for."""
    deadline = time.monotonic() + timeout
    previous = None
    while True:
        pull = queue_state(repository, pr)
        if pull["state"] == "MERGED" and (commit := pull["mergeCommit"]):
            return commit["oid"]
        if pull["state"] == "CLOSED":
            raise ValueError(f"PR #{pr} was closed without merging")
        state = queue_position(pull) or "not queued yet"
        if state != previous:
            print(f"PR #{pr}: {state}", flush=True)
            previous = state
        if time.monotonic() >= deadline:
            raise WaitTimeout(
                f"PR #{pr} has not merged after {timeout} seconds; resume with: "
                f"{land_wait_command(pr, *rest)} --repo {repository}"
            )
        time.sleep(min(interval, max(0, deadline - time.monotonic())))


def land_waits(args: argparse.Namespace) -> None:
    repository = repository_of(args.repo)
    for index, pr in enumerate(args.pr, 1):
        rest = args.pr[index:]
        merge = land_wait(repository, pr, args.timeout, args.interval, rest)
        print(f"PR #{pr} merged: {merge}", flush=True)


def queue_wait_command(args: argparse.Namespace) -> None:
    repository = repository_of(args.repo)
    below: list[int] = []
    # This only saves the runs of a group that cannot merge, so it never stops a wait.
    with contextlib.suppress(ValueError, subprocess.CalledProcessError):
        below = stacked_on(repository, args.pr, api(repository, f"pulls/{args.pr}"))[0]
    merge = queue_wait(repository, args.pr, args.timeout, args.interval, below)
    print(f"PR #{args.pr} merged: {merge}")


def request_command(args: argparse.Namespace) -> None:
    path = request(args)
    if path and args.wait:
        wait(path, args.timeout, args.interval, args.complete)


def bootstrap_command(args: argparse.Namespace) -> None:
    path = bootstrap(args)
    if args.wait:
        wait(path, args.timeout, args.interval, args.complete)
    else:
        print(f"Wait for it as a background job: python3 tools/ci.py wait {path}")


HANDLERS = {
    "log": show_log,
    "logs": show_log,
    "comment": lambda args: status_comment.run(args, repository_of(args.repo)),
    "report": lambda args: review_report_comment.run(args, repository_of(args.repo)),
    "reviewer": lambda args: review_start.run(args, repository_of(args.repo)),
    "acceptances": acceptances_command,
    "queue-wait": queue_wait_command,
    "land-wait": land_waits,
    "dequeue": dequeue_command,
    "ready": ready_command,
    "enqueue": lambda args: print(f"PR #{args.pr}: {enqueue(args)}"),
    "failures": failures,
    "request": request_command,
    "bootstrap": bootstrap_command,
    "wait": lambda args: wait_command(args),
    "cadence": cadence_command,
}
# The commands whose failure prints the failed jobs' log summary.
WAITS = ("wait", "request", "queue-wait", "ready", "bootstrap")


def dispatch(args: argparse.Namespace) -> None:
    if handler := HANDLERS.get(args.command):
        handler(args)
    elif str(args.target).isdigit():
        show_state(repository_of(args.repo), int(args.target), args.json)
    elif args.repo or args.json:
        raise ValueError(
            "--repo and --json apply to a PR number; a request file names its repository"
        )
    else:
        report_status(Path(args.target))


def log_parser(commands: argparse._SubParsersAction) -> None:
    logs = commands.add_parser(
        "log",
        aliases=["logs"],
        help="print each failed job's failing step, error lines and tail, from "
        "logs cached under .local/ci-logs/; works while other jobs still run",
    )
    logs.add_argument(
        "target",
        nargs="?",
        metavar="RUN_ID|RUN_URL|JOB_URL|REQUEST_FILE",
        help="the run (or one job) to read",
    )
    logs.add_argument(
        "--pr", type=int, help="the PR's newest requested or merge-group run"
    )
    logs.add_argument(
        "--profile",
        choices=(*PROFILES, "queue"),
        help="with --pr: that profile's requests, or queue for merge-group runs",
    )
    logs.add_argument("--repo", help="with a run ID or --pr")
    logs.add_argument(
        "--job", metavar="NAME", help="read the jobs whose name contains NAME"
    )
    logs.add_argument("--grep", metavar="RE", help="print the log lines matching RE")
    logs.add_argument("--full", action="store_true", help="print the raw cached log")


def request_parser(commands: argparse._SubParsersAction) -> None:
    submit = commands.add_parser("request", help="request CI (default: Rust checks)")
    submit.add_argument("pr", type=int)
    submit.add_argument(
        "--profile",
        choices=PROFILES,
        default="rust",
        help="full gates Windows x64, Linux and 32-bit Rust; platform diagnoses the whole matrix",
    )
    submit.add_argument("--repo")
    submit.add_argument("--request-file", type=Path)
    submit.add_argument(
        "--bootstrap",
        action="store_true",
        help="ci:full label request for reviewed workflow changes with CI_ON_DEMAND unset",
    )
    submit.add_argument(
        "--wait", action="store_true", help="then wait for the run, like wait"
    )
    complete_option(submit)
    submit.add_argument(
        "--head",
        metavar="SHA",
        type=sha,
        help="refuse unless the PR's head on GitHub is SHA (or starts with it)",
    )
    timing(submit)
    submit.add_argument(
        "--unstamped",
        metavar="REASON",
        help="request a head without a preflight stamp, such as a seeded control; logged",
    )
    submit.add_argument(
        "--diagnose",
        metavar="RUN_ID|RUN_URL",
        help="request native for a PR that has had its one green native run, to "
        "diagnose this failed Full of the PR (a merge-group, requested or "
        "bootstrap run); logged",
    )


def bootstrap_parser(commands: argparse._SubParsersAction) -> None:
    boot = commands.add_parser(
        "bootstrap",
        help="run a reviewed workflow PR's bootstrap Full CI_ON_DEMAND window, "
        "restore CI_ON_DEMAND=true once plan ends, invalidate window PRs and "
        "post the audit comment",
    )
    boot.add_argument("pr", type=int)
    boot.add_argument(
        "--agent",
        required=True,
        metavar="PATH",
        help="your agent path for the audit comment attribution",
    )
    boot.add_argument(
        "--model",
        required=True,
        metavar="MODEL",
        help="exact model token for the audit comment attribution",
    )
    boot.add_argument(
        "--effort",
        required=True,
        metavar="EFFORT",
        help="reasoning effort token (or not-reported-by-host) for the audit comment",
    )
    boot.add_argument("--repo")
    boot.add_argument("--request-file", type=Path)
    boot.add_argument(
        "--wait",
        action=argparse.BooleanOptionalAction,
        default=True,
        help="wait for the full bootstrap run to complete after restoring CI_ON_DEMAND "
        "(default: true; pass --no-wait to exit after restoring and posting the audit)",
    )
    complete_option(boot)
    boot.add_argument(
        "--head",
        metavar="SHA",
        type=sha,
        help="refuse unless the PR's head on GitHub is SHA (or starts with it)",
    )
    timing(boot)
    boot.add_argument(
        "--plan-timeout",
        type=positive,
        default=PLAN_WAIT_TIMEOUT,
        help=f"seconds to wait for the plan job before restoring CI_ON_DEMAND and "
        f"exiting 2 (default {PLAN_WAIT_TIMEOUT})",
    )
    boot.add_argument(
        "--unstamped",
        metavar="REASON",
        help="bootstrap a head without a preflight stamp; logged",
    )


def cadence_parser(commands: argparse._SubParsersAction) -> None:
    read = commands.add_parser(
        "cadence",
        help="print each platform cadence's latest attempt back to the newest "
        "that passed: running, passed or red (exit 1); then the push runs since that "
        "did not pass (exit 1), and the merges since the last cadence and stocktake",
    )
    read.add_argument("--repo")
    read.add_argument(
        "--json", action="store_true", help="print them as JSON and exit 0 on red"
    )


def pr_parsers(commands: argparse._SubParsersAction) -> None:
    marked = commands.add_parser(
        "ready", help="mark a draft PR ready once its head has a preflight stamp"
    )
    marked.add_argument("pr", type=int)
    marked.add_argument("--repo")
    marked.add_argument(
        "--wait",
        action="store_true",
        help="then wait for Quick at the head: exit 0 passed, 1 failed, 2 still "
        "running at the timeout",
    )
    marked.add_argument(
        "--unstamped",
        metavar="REASON",
        help="mark a head without a preflight stamp; logged. For root, or an agent "
        "root authorizes",
    )
    timing(marked)
    for command in ("state", "status"):
        shown = commands.add_parser(
            command,
            help="print a PR's head, checks, requested runs, queue, review reports "
            "and enqueue checks"
            + (", or a request file's state once" if command == "status" else ""),
        )
        shown.add_argument(
            "target",
            metavar="PR" if command == "state" else "PR|REQUEST_FILE",
            type=int if command == "state" else str,
        )
        shown.add_argument("--repo")
        shown.add_argument("--json", action="store_true", help="the same facts as JSON")
    waited = commands.add_parser(
        "wait",
        help="wait for a request: exit 0 passed, 1 failed, 2 still running at the "
        "timeout (resume with the command it prints)",
    )
    waited.add_argument(
        "target",
        nargs="?",
        metavar="PR|REQUEST_FILE",
        help="a request file, or a PR number for the newest request at its head",
    )
    waited.add_argument("--profile", choices=PROFILES, help="with a PR number")
    waited.add_argument("--repo", help="with a PR number or run ID")
    waited.add_argument(
        "--quick", action="store_true", help="with a PR number: wait for its Quick"
    )
    waited.add_argument(
        "--run",
        metavar="RUN_ID|RUN_URL",
        help="wait on any run with no request record; an /attempts/N URL pins "
        "that attempt, otherwise the latest attempt is pinned at the start",
    )
    complete_option(waited)
    timing(waited)
    accepted = commands.add_parser(
        "acceptances",
        help="print every cleanup record at the PR's head that lacks a reviewer's acceptance",
    )
    accepted.add_argument("pr", type=int)
    accepted.add_argument("--repo")
    accepted.add_argument(
        "--head",
        metavar="SHA",
        type=sha,
        help="refuse unless the PR's head on GitHub is SHA (or starts with it)",
    )
    entered = commands.add_parser(
        "enqueue",
        help="queue a PR whose head has green Quick and requested runs; one that "
        "stacks on a queued PR waits for that merge first",
    )
    entered.add_argument("pr", type=int)
    entered.add_argument("--repo")
    entered.add_argument(
        "--retry",
        metavar="REASON",
        help="queue an unchanged head once more after a runner or network failure, or "
        "after dequeue; logged",
    )
    entered.add_argument(
        "--no-recheck",
        metavar="REASON",
        help="queue after rule-exempt post-review fixes without a re-check; logged",
    )
    entered.add_argument(
        "--override",
        metavar="REASON",
        help="pass every review check at this head but cleanup acceptances, which "
        "the merge group requires, and never CI; prints what it skips and logs "
        "REASON. For root, or an agent root authorizes",
    )
    taken = commands.add_parser(
        "dequeue",
        help="take a PR out of the merge queue, cancel its group's run and log REASON. "
        "For root, or an agent root authorizes",
    )
    taken.add_argument("pr", type=int)
    taken.add_argument("reason", metavar="REASON")
    taken.add_argument("--repo")
    counted = commands.add_parser(
        "failures", help=f"count failed runs, leaving out {CONTROL} negative controls"
    )
    counted.add_argument("--since", required=True, help="date, such as 2026-11-10")
    counted.add_argument("--controls", action="store_true", help="count them too")
    counted.add_argument("--repo")
    queued = commands.add_parser(
        "queue-wait",
        help="wait until a queued PR merges (exit 0) or leaves the queue (exit 3)",
    )
    queued.add_argument("pr", type=int)
    queued.add_argument("--repo")
    queued.add_argument("--timeout", type=positive, default=QUEUE_TIMEOUT)
    queued.add_argument("--interval", type=positive, default=15)
    landed = commands.add_parser(
        "land-wait",
        help="wait, reading only, until each of other PRs merges, queued yet or not",
    )
    landed.add_argument("pr", type=int, nargs="+")
    landed.add_argument("--repo")
    landed.add_argument("--timeout", type=positive, default=QUEUE_TIMEOUT)
    landed.add_argument("--interval", type=positive, default=60)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    log_parser(commands)
    status_comment.register(commands)
    review_report_comment.register(commands)
    review_start.register(commands)
    request_parser(commands)
    bootstrap_parser(commands)
    pr_parsers(commands)
    cadence_parser(commands)
    args = parser.parse_args()
    global attempts_now
    waits = args.command in WAITS and getattr(args, "wait", True)
    attempts_now = WAIT_ATTEMPTS if waits else READ_ATTEMPTS
    try:
        dispatch(args)
        return 0
    except BootstrapInterrupted as interrupted:
        print(f"ci.py {args.command} failed: {interrupted}", file=sys.stderr)
        return 128 + interrupted.signum
    except WaitTimeout as timeout:
        print(timeout)
        return 2
    except QueueRemoved as removed:
        print(removed)
        failure_logs(removed.repository, removed.run_id)
        return 3
    except RunFailed as failed:
        print(f"ci.py {args.command} failed: {failed}", file=sys.stderr)
        if args.command in WAITS:
            failure_logs(failed.repository, failed.run_id, failed.attempt)
        return 1
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        print(f"ci.py {args.command} failed: {error}", file=sys.stderr)
        if isinstance(error, subprocess.CalledProcessError) and error.stderr:
            print(error.stderr.strip(), file=sys.stderr)
        return 1
    finally:
        attempts_now = READ_ATTEMPTS


if __name__ == "__main__":
    raise SystemExit(main())
