"""Pure PR-state and run-summary models and formatting helpers for ci.py."""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass, field
from typing import Any

import ci_log
import review_report
from ci_queue import QueueRun

SHOWN_REPORTS = 5


@dataclass
class TestedRun:
    """A requested or bootstrap run of the PR, with the commit it tested."""

    profile: str  # a requested profile, or "full bootstrap"
    commit: str
    run: ci_log.Run


@dataclass
class Cadence:
    """One platform cadence's latest attempt, as `cadence` reports it. `state` is
    running, passed or red (a merge stop for root to judge)."""

    state: str
    run: int
    attempt: int
    url: str
    created: str
    jobs: list[str]
    head: str = ""


@dataclass
class RunFact:
    """What `state` shows of a run or check run."""

    status: str
    conclusion: str | None
    url: str
    created_at: str | None


@dataclass
class QueueFact:
    queued: bool
    text: str


@dataclass
class NewestRequest:
    """The PR's newest requested or bootstrap run on any of its commits, which
    `enqueue` reads, and how many of the PR's commits follow the one it tested."""

    profile: str
    commit: str
    behind: int
    run: RunFact


@dataclass
class Clash:
    """An open PR, ready, queued, accepted or stamped, that the head conflicts with."""

    number: int
    files: list[str]
    order: str = ""
    queued: bool = False
    accepted_at: str | None = None


@dataclass
class TwoBases:
    """An open PR whose landing leaves the head two merge bases with the protected
    branch (#1442): `holds`, a PR whose commits the head holds, as it stands;
    `update`, the same once the head has taken the base; `take`, a finished PR it
    conflicts with, once the head has taken that PR's head. A base update is safe
    only once all of `wait_for` have landed: each PR whose commits the head holds,
    and the one it conflicts with."""

    number: int
    case: str
    wait_for: list[int]


@dataclass
class PullState:
    """One PR's state as `state` shows it, all read at one head."""

    repository: str
    number: int
    title: str
    state: str
    draft: bool
    head: str
    mergeable: str
    quick: RunFact | None
    requests: dict[str, RunFact]
    newest_request: NewestRequest | None
    queue: QueueFact
    reports: list[review_report.ReviewReport]
    enqueue_checks: str
    clashes: list[Clash]
    two_bases: list[TwoBases] = field(default_factory=list)


@dataclass
class PrRun:
    """A run `log --pr` may read: a requested run, or a merge-group run whose
    group commit names the head it tested."""

    kind: str
    run_id: int
    attempt: int
    created_at: str
    url: str
    group: QueueRun | None = None


@dataclass(frozen=True)
class LogTarget:
    """The run `log` reads: its attempt (None for the latest) and one job."""

    repository: str
    run_id: int
    attempt: int | None = None
    job_id: int | None = None


def run_fact(run: Mapping[str, Any]) -> RunFact:
    return RunFact(
        run["status"],
        run["conclusion"],
        run["html_url"],
        run.get("created_at") or run.get("started_at"),
    )


def requests_at_head(runs: list[TestedRun], head: str) -> dict[str, RunFact]:
    """The newest requested run at the head for each profile, bootstrap apart."""
    newest = {tested.profile: tested.run for tested in runs if tested.commit == head}
    return {profile: run_fact(run) for profile, run in sorted(newest.items())}


def newest_on_commits(
    runs: list[TestedRun], commits: list[str]
) -> NewestRequest | None:
    if not runs:
        return None
    newest = runs[-1]
    behind = len(commits) - 1 - commits.index(newest.commit)
    return NewestRequest(newest.profile, newest.commit, behind, run_fact(newest.run))


def mergeable_word(pull: dict) -> str:
    words = {True: "yes", False: "conflicts", None: "pending"}
    return f"{words[pull.get('mergeable')]} ({pull.get('mergeable_state', 'unknown')})"


def run_line(label: str, fact: RunFact | None) -> str:
    if fact is None:
        return f"{label}: none"
    return f"{label}: {fact.conclusion or fact.status} {fact.url}"


def report_line(report: review_report.ReviewReport) -> str:
    verdict = report.disposition
    if report.scope:
        verdict += f" ({report.scope})"
    where = "at head" if report.matches_head else f"at {report.sha[:10]}, not head"
    return f"  {report.agent}: {verdict} {where} {report.url}"


def _clash_label(clash: Clash) -> str:
    if clash.order == "ahead":
        return (
            "queued; ahead" if clash.queued else f"accepted {clash.accepted_at}; ahead"
        )
    if clash.order == "behind":
        return (
            f"accepted {clash.accepted_at}; behind"
            if clash.accepted_at
            else "not accepted; behind"
        )
    if clash.order == "undecided":
        return "not accepted yet"
    return "which is finished too"


def clash_lines(clashes: list[Clash]) -> list[str]:
    """What an agent reads of the finished PRs its head conflicts with, with
    acceptance order and the exact `land-wait` command when any PR is ahead."""
    if not clashes:
        return []
    lines = [
        f"Conflicts with #{clash.number}"
        + (
            f", {_clash_label(clash)},"
            if not clash.order
            else f" ({_clash_label(clash)})"
        )
        + f" in {', '.join(clash.files)}"
        for clash in clashes
    ]
    if ahead := [clash.number for clash in clashes if clash.order == "ahead"]:
        wait = land_wait_command(*ahead)
        lines.append(
            f"  Wait for conflicting PRs ahead before taking the base (`{wait}`), "
            "or run your re-check on your own base if not accepted yet "
            "(docs/workflow.md, Integration, step 1)"
        )
    elif all(clash.order == "behind" for clash in clashes):
        lines.append(
            "  Your PR was accepted first: land without waiting for PRs behind you "
            "(docs/workflow.md, Integration, step 1)"
        )
    else:
        lines.append(
            "  The PR whose re-check was accepted first lands first; the other takes "
            "the base once it has queued or landed (docs/workflow.md, Integration, "
            "step 1)"
        )
    return lines


def land_wait_command(*prs: int) -> str:
    return " ".join(["python3 tools/ci.py land-wait", *map(str, prs)])


def two_bases_lines(notes: list[TwoBases], protected: str) -> list[str]:
    """What an agent reads of the merges that would leave its head two merge bases,
    which GitHub reads as a conflict that only one more merge clears; nothing
    without one."""
    lines = []
    for note in notes:
        n = note.number
        wait = land_wait_command(*note.wait_for)
        landed = " and ".join(f"#{number}" for number in note.wait_for)
        landed += " has landed" if len(note.wait_for) == 1 else " have landed"
        if note.case == "holds":
            lines.append(
                f"Holds commits of #{n}, which has not landed: once it lands this "
                f"head has two merge bases with {protected}, which GitHub reads as "
                f"a conflict. Spend no full preflight or Quick until {landed} "
                f"(`{wait}`), then merge origin/{protected} once"
            )
        elif note.case == "update":
            lines.append(
                f"Holds commits of #{n}, which has not landed: a merge of "
                f"origin/{protected} before it lands leaves two merge bases once it "
                f"does, and one more merge. Take the base once {landed} "
                f"(`{wait}`)"
            )
        else:
            lines.append(
                f"Taking #{n}'s head leaves two merge bases once #{n} lands, and one "
                f"more merge: take the base instead, once {landed} (`{wait}`)"
            )
    if lines:
        lines.append("  (docs/workflow.md, Integration, step 1; #1442)")
    return lines


def state_lines(facts: PullState) -> list[str]:
    ready = "draft" if facts.draft else "ready"
    lines = [
        f"PR #{facts.number} {facts.state}, {ready}: {facts.title}",
        f"head {facts.head}, mergeable: {facts.mergeable}",
        run_line("Quick at head", facts.quick),
    ]
    requests = facts.requests
    lines += [run_line(f"{p} at head", fact) for p, fact in requests.items()]
    if not requests:
        lines.append("Requested runs at head: none")
    if (newest := facts.newest_request) and newest.behind:
        lines.append(
            run_line(
                f"Newest requested run, {newest.profile} at {newest.commit[:10]}, "
                f"{newest.behind} commit(s) below head",
                newest.run,
            )
        )
    lines.append(f"Queue: {facts.queue.text}")
    reports = facts.reports
    lines.append(
        f"Review reports: {len(reports)}" + (", newest first" if reports else "")
    )
    lines += [report_line(report) for report in reports[:SHOWN_REPORTS]]
    if older := reports[SHOWN_REPORTS:]:
        links = ", ".join(report.url for report in older)
        lines.append(f"  {len(older)} older: {links}")
    lines.append(f"enqueue checks: {facts.enqueue_checks}")
    lines += clash_lines(facts.clashes)
    return lines + two_bases_lines(facts.two_bases, "rust-migration")


def no_jobs(run: ci_log.Run, jobs: list[ci_log.Job], name: str | None) -> str:
    if name:
        names = ", ".join(job["name"] for job in jobs)
        return f"No job named like {name!r}; the run's jobs: {names}"
    if ci_log.unfinished(jobs) or run["status"] != "completed":
        return "No failed job yet"
    return f"No failed job: the run concluded {run['conclusion']}"
