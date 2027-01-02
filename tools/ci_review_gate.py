"""Pure review-gate data types, report parsing and coverage predicates for ci.py."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterable, Mapping, Sequence, Set
from dataclasses import dataclass
from typing import Any, TypedDict, cast

import base_update
import cleanup_contract
import review_report
import review_start

SHA = re.compile(r"\b[0-9a-f]{7,40}\b")

# found_by_form's answers: Git reads the line as a trailer, a line starts
# with `Found-by:` outside the trailer block, or no line does.
FOUND_BY_TRAILER, FOUND_BY_OUTSIDE, FOUND_BY_NONE = "trailer", "outside", "none"
FOUND_BY_REMEDY = (
    "Git reads only the message's last paragraph as trailers; put `Found-by:` "
    "in one paragraph with `Co-Authored-By:`, with no blank line between them "
    "(docs/workflow.md#commits-and-pushes)"
)


class CommitParent(TypedDict):
    sha: str


class CommitText(TypedDict):
    message: str


class CommitRow(TypedDict):
    """A commit as GitHub's comparison lists it, with the fields read here."""

    sha: str
    commit: CommitText
    parents: list[CommitParent]


class ReviewDemand(ValueError):
    """What no review covers, the review kinds that would cover it, and
    `remedy`, the message's words on how to start one."""

    def __init__(
        self,
        uncovered: str,
        kinds: tuple[str, ...],
        remedy: str,
        *,
        flag_remedy: str = "",
        stage_one: bool = False,
    ) -> None:
        super().__init__(uncovered + remedy)
        self.uncovered = uncovered
        self.kinds = kinds
        self.remedy = remedy
        self.flag_remedy = flag_remedy
        self.stage_one = stage_one


@dataclass
class Comparison:
    """One read of `compare/BASE...HEAD`: the PR's commit rows, oldest first,
    and whether it returned every one."""

    rows: list[CommitRow]
    complete: bool


@dataclass(frozen=True)
class ReviewContext:
    """PR state shared by review-gate and changed-unsafe checks."""

    repository: str
    pr: int
    pull: Mapping[str, Any]
    head: str
    files: Sequence[Mapping[str, Any]] | None = None
    reports: Sequence[PostedReport] | None = None
    comparison: Comparison | None = None


@dataclass(frozen=True)
class PostedReport:
    """A review report among the PR's comments or submitted reviews, with the
    time it was first posted: a report corrected in place keeps it, while its
    `updated_at` moves past a later report's."""

    sha: str
    agent: str
    posted: str
    scope: str | None
    disposition: str = review_report.UNKNOWN
    url: str = ""
    # The `unsafe_item` sites its cleanup-acceptance block lists at `sha`.
    unsafe_items: frozenset[str] = frozenset()


@dataclass(frozen=True)
class PrReviewFacts:
    """Deduplicated independent reviews on a PR, and any valid self-reviews
    rejected because their agent matches the PR body's author."""

    reviews: list[review_start.Review]
    reports: list[PostedReport]
    self_reviewed: list[review_report.ReviewReport]


@dataclass(frozen=True)
class CommitCoverage:
    """Comparison rows, the commit SHAs scoped reviews cover, and the test for a
    commit that needs no review: a base merge or a docs-only commit."""

    comparison: Comparison | None
    covered_commits: set[str]
    needs_no_review: Callable[[CommitRow], bool]


def cleaned_message(message: str) -> str:
    """The message `git commit` keeps: no comment lines and no `--verbose`
    diff below the scissors line."""
    message = message.split("# ------------------------ >8 ------------------------")[0]
    return "".join(
        line for line in message.splitlines(keepends=True) if not line.startswith("#")
    )


def found_by_lines_of(text: str) -> list[str]:
    return [line for line in text.splitlines() if line.lower().startswith("found-by:")]


# Commits by title prefix that fix no behaviour, so none owes a `Found-by:`.
UNFOUND_PREFIXES = frozenset({"Cleanup", "Doc"})


def owes_found_by(message: str) -> bool:
    """Whether an unmarked commit may be a fix, by its title's first word (#1324).
    It reads the message as Git keeps it: `commit_title` puts the SHA first."""
    title = next(iter(cleaned_message(message).split("\n")), "")
    word = re.match(r"\w+", title)
    return word is None or word[0] not in UNFOUND_PREFIXES


def author_of(body: str) -> str:
    """The agent path named in a PR body's attribution line, or empty."""
    match = cleanup_contract.ATTRIBUTION.search(body)
    return match[1] if match else ""


def raw_reports(
    comments: Sequence[Mapping[str, Any]],
    reviews: Sequence[Mapping[str, Any]],
    head: str,
) -> tuple[list[review_report.ReviewReport], dict[str, review_start.Posted]]:
    """Reports read from comments and submitted reviews, with posting facts.

    A submitted GitHub review that states an explicit `Reviewed commit:` header
    pins that commit rather than the platform `commit_id` pushed later.
    """
    found = review_report.review_reports(
        cast(list[review_report.Comment], list(comments)),
        cast(list[review_report.Review], list(reviews)),
        head,
    )
    explicit_sha = {
        item["html_url"]: sha
        for item in reviews
        if item.get("html_url")
        and (sha := review_report.reviewed_sha(item.get("body") or ""))
    }
    for report in found:
        if report.url in explicit_sha:
            report.sha = explicit_sha[report.url]
            report.matches_head = head.startswith(report.sha)
    posted = {
        item["html_url"]: review_start.posting(
            cast(review_report.Comment | review_report.Review, item)
        )
        for item in (*comments, *reviews)
        if item.get("html_url")
    }
    return found, posted


def listed_unsafe_items(
    items: Iterable[Mapping[str, Any]], reports: Iterable[review_report.ReviewReport]
) -> dict[str, frozenset[str]]:
    """The `{"kind": "unsafe_item", "site": ...}` entries of each report, by URL,
    from the acceptance blocks whose `head` is its reviewed commit. A malformed
    block lists nothing."""
    bodies = {item.get("html_url"): item.get("body") or "" for item in items}
    found = {}
    for report in reports:
        try:
            blocks = cleanup_contract.acceptances(
                bodies.get(report.url, ""), report.url
            )
        except cleanup_contract.ContractError:
            continue
        found[report.url] = frozenset(
            cleanup_contract.folded_site(entry["site"])
            for block in blocks
            if report.sha and block["head"].startswith(report.sha)
            for entry in block["accept"]
            if isinstance(entry, dict)
            and entry.get("kind") == "unsafe_item"
            and isinstance(entry.get("site"), str)
        )
    return found


def posted_reports(
    comments: Sequence[Mapping[str, Any]],
    reviews: Sequence[Mapping[str, Any]] = (),
    head: str = "",
) -> list[PostedReport]:
    """The PR's review reports across comments and submitted reviews, earliest
    first, as review_start counts them: one attribution and a disposition. Any
    other text under a header is no review, so it neither starts nor covers."""
    found, posted = raw_reports(comments, reviews, head)
    valid = []
    for report in found:
        known = posted.get(
            report.url, review_start.Posted("", report.disposition, False)
        )
        if (
            report.agent == review_report.UNKNOWN
            or report.agent == "/root"
            or not known.review
        ):
            continue
        at = known.at or report.reported_at
        valid.append(
            PostedReport(
                report.sha,
                report.agent,
                at,
                report.scope,
                known.disposition,
                report.url,
            )
        )
    return sorted(valid, key=lambda report: report.posted)


def independent_reviews(
    pr: int,
    comments: Sequence[Mapping[str, Any]],
    reviews: Sequence[Mapping[str, Any]],
    head: str,
    pr_author: str,
) -> PrReviewFacts:
    """Deduplicated valid independent reviews across comments and submitted PR
    reviews via review_start.reviews (one entry per reviewer name, earliest
    timestamp), rejecting reviews attributed to `pr_author`."""
    found, posted = raw_reports(comments, reviews, head)
    listed = listed_unsafe_items((*comments, *reviews), found)
    by_url: dict[str, review_report.ReviewReport] = {}
    self_reviewed: list[review_report.ReviewReport] = []
    independent: list[review_report.ReviewReport] = []
    for report in found:
        by_url.setdefault(report.url, report)
        known = posted.get(report.url)
        is_valid = report.agent != review_report.UNKNOWN and (
            known.review if known is not None else False
        )
        if pr_author and report.agent == pr_author:
            if is_valid:
                self_reviewed.append(report)
            continue
        independent.append(report)
    canonical = review_start.reviews(pr, independent, [], posted)
    reports = [
        PostedReport(
            by_url[review.url].sha,
            by_url[review.url].agent,
            review.at,
            by_url[review.url].scope,
            review.disposition,
            review.url,
            listed.get(review.url, frozenset()),
        )
        for review in canonical
        if review.url is not None and review.url in by_url
    ]
    return PrReviewFacts(canonical, reports, self_reviewed)


def simulation_covered(
    pr: int, reports: Sequence[PostedReport], comparison: Comparison | None
) -> set[str]:
    """Commit SHAs covered by accepted independent scoped `simulation` reviews."""
    if comparison is None:
        return set()
    rows = comparison.rows
    found: set[str] = set()
    for report in reports:
        if report.disposition != "accepted":
            continue
        review = review_start.Review(
            report.agent.rsplit("/", 1)[-1],
            review_start.stage(pr, report.agent),
            report.posted,
            report.url or None,
            report.disposition,
        )
        if review_start.kind_of(pr, review) != "simulation":
            continue
        targets = SHA.findall(report.scope or "") or [report.sha]
        found |= {
            row["sha"]
            for row in rows
            if any(row["sha"].startswith(target) for target in targets)
        }
    return found


def uncovered_after(
    sha: str, coverage: CommitCoverage
) -> tuple[str | None, list[CommitRow]]:
    """Any coverage verification error, and substantive commits after `sha`."""
    comparison = coverage.comparison
    if comparison is None or not comparison.complete:
        return "GitHub's comparison omits some of the PR's commits", []
    at = next(
        (i for i, row in enumerate(comparison.rows) if row["sha"].startswith(sha)),
        None,
    )
    if at is None:
        return f"the reviewed commit {sha[:10]} is not among the PR's commits", []
    substantive = [
        row
        for row in comparison.rows[at + 1 :]
        if not coverage.needs_no_review(row)
        and row["sha"] not in coverage.covered_commits
    ]
    return None, substantive


def stage_one_reports(
    pr: int, required: tuple[str, ...], review_facts: PrReviewFacts
) -> dict[str, PostedReport]:
    """First-stage independent reports keyed by stage; raise if any is missing."""
    found: dict[str, PostedReport] = {}
    for report in review_facts.reports:
        stage = review_start.stage(pr, report.agent)
        if stage in required:
            found.setdefault(stage, report)
    missing = [stage for stage in required if stage not in found]
    if not missing:
        return found
    note = ""
    if review_facts.self_reviewed:
        agents = ", ".join(sorted({r.agent for r in review_facts.self_reviewed}))
        note = f" (rejected self-review by {agents})"
    commands = "; ".join(
        f"python3 tools/ci.py reviewer {pr} {stage}" for stage in missing
    )
    raise ReviewDemand(
        f"PR #{pr} lacks required independent Stage-1 review report(s): "
        f"{', '.join(missing)}{note}",
        tuple(missing),
        f"; start with {commands}",
        stage_one=True,
    )


def stage_one_issue(
    stage: str, report: PostedReport, coverage: CommitCoverage
) -> str | None:
    """Why one Stage-1 report does not satisfy State A, or None."""
    parts = []
    if report.disposition != "accepted":
        parts.append(f"{stage} reported {report.disposition} at {report.sha[:10]}")
    problem, substantive = uncovered_after(report.sha, coverage)
    if problem:
        parts.append(f"{stage} at {report.sha[:10]}: {problem}")
    elif substantive:
        parts.append(
            f"{len(substantive)} substantive commit(s) after {stage} ({report.sha[:10]})"
        )
    return "; ".join(parts) if parts else None


def recheck_issue(
    recheck: PostedReport,
    coverage: CommitCoverage,
    *,
    label: str = "recheck",
) -> str | None:
    """Why a re-check or closure check does not satisfy the gate, or None."""
    if recheck.disposition != "accepted":
        return f"{label} reported {recheck.disposition} at {recheck.sha[:10]}"
    problem, substantive = uncovered_after(recheck.sha, coverage)
    if problem:
        return f"{label} at {recheck.sha[:10]}: {problem}"
    if substantive:
        return f"{len(substantive)} substantive commit(s) after {label} ({recheck.sha[:10]})"
    return None


def review_gate_reasons(
    required: tuple[str, ...],
    stage_reports: Mapping[str, PostedReport],
    rechecks: Sequence[PostedReport],
    coverage: CommitCoverage,
) -> list[str]:
    """Why the PR is in State D (needs a re-check, --no-recheck, or --override),
    or empty for States A (clean stage-1), B (accepted closure check at head),
    or C (accepted re-check at head)."""
    stage_issues = [
        issue
        for stage in required
        if (issue := stage_one_issue(stage, stage_reports[stage], coverage))
    ]
    if not stage_issues:
        return []
    if not rechecks:
        return stage_issues
    label = "closure check" if len(rechecks) >= 2 else "recheck"
    issue = recheck_issue(rechecks[-1], coverage, label=label)
    return [*stage_issues, issue] if issue else []


def required_stages(ctx: ReviewContext) -> tuple[str, ...]:
    """The first stage the PR's changed files need."""
    names = [item.get("filename") for item in (ctx.files or ())]
    return review_start.first_stage([n for n in names if isinstance(n, str)], ctx.head)


def _latest_round_accepted(
    pr: int,
    required: tuple[str, ...],
    reports: Sequence[PostedReport],
    rechecks: Sequence[PostedReport],
) -> bool:
    """Whether the latest whole-PR review and every report posted after it accepted."""
    whole_stages = ("recheck",) if rechecks else required
    latest = {
        stage: report.disposition
        for report in reports
        if (stage := review_start.stage(pr, report.agent)) in whole_stages
    }
    last_whole = max(
        (
            index
            for index, report in enumerate(reports)
            if review_start.stage(pr, report.agent) in whole_stages
        ),
        default=-1,
    )
    return all(latest.get(stage) == "accepted" for stage in whole_stages) and all(
        report.disposition == "accepted" for report in reports[last_whole + 1 :]
    )


def review_gate(
    ctx: ReviewContext,
    review_facts: PrReviewFacts,
    no_recheck: str | None = None,
    *,
    needs_no_review: Callable[[CommitRow], bool],
    adopted: Set[str] = frozenset(),
) -> bool:
    """Enforce Stage-1 presence and States A-D; return True when --no-recheck
    was required to pass State D. `adopted` are the commits base reviews cover."""
    if no_recheck is not None and not no_recheck.strip():
        raise ValueError("--no-recheck requires a non-empty REASON")
    required = required_stages(ctx)
    stage_reports = stage_one_reports(ctx.pr, required, review_facts)
    rechecks = [
        report
        for report in review_facts.reports
        if review_start.stage(ctx.pr, report.agent) == "recheck"
    ]
    covered_commits = simulation_covered(ctx.pr, review_facts.reports, ctx.comparison)
    coverage = CommitCoverage(
        ctx.comparison, covered_commits | adopted, needs_no_review
    )
    reasons = review_gate_reasons(required, stage_reports, rechecks, coverage)
    if not reasons:
        return False
    used_rounds = review_start.rounds(
        (review.stage for review in review_facts.reviews), required
    )
    if used_rounds >= review_start.ROUNDS or len(rechecks) >= 2:
        latest_accepted = _latest_round_accepted(
            ctx.pr, required, review_facts.reports, rechecks
        )
        if no_recheck is not None and latest_accepted:
            return True
        raise ReviewDemand(
            f"PR #{ctx.pr} at {ctx.head} cannot queue after its {review_start.ROUNDS} "
            "review rounds: " + "; ".join(reasons),
            ("recheck",),
            "; root must inspect what is left and queue with "
            f"python3 tools/ci.py enqueue {ctx.pr} --override 'REASON'",
            flag_remedy=(
                "For rule-exempt post-review fixes, pass "
                f"python3 tools/ci.py enqueue {ctx.pr} --no-recheck 'REASON'."
                if latest_accepted
                else ""
            ),
        )
    if no_recheck is not None:
        return True
    raise ReviewDemand(
        f"PR #{ctx.pr} at {ctx.head} needs a re-check before queueing: "
        + "; ".join(reasons),
        ("recheck",),
        f"; start one with python3 tools/ci.py reviewer {ctx.pr} recheck --commits "
        "<SHA ...>, or pass --no-recheck REASON for rule-exempt post-review fixes",
        flag_remedy=(
            "For rule-exempt post-review fixes, pass "
            f"python3 tools/ci.py enqueue {ctx.pr} --no-recheck 'REASON'."
        ),
    )


def commit_title(row: Mapping[str, Any]) -> str:
    title = (row["commit"]["message"].splitlines() or ["(no message)"])[0]
    return f"{row['sha'][:10]} {title}"


def covered(
    pr: int,
    needing: list[base_update.Merge],
    line: list[str],
    reports: list[PostedReport],
) -> set[str]:
    """The merges a base report or a re-check covers. A report that states a scope
    with SHAs covers the merges it names and no other, whatever its reviewed
    commit; a base report that names none covers the merge its reviewed commit is, or the nearest
    merge needing review before that commit on the first-parent line."""
    found: set[str] = set()
    for report in reports:
        stage = review_start.stage(pr, report.agent)
        if stage not in ("base", "recheck"):
            continue
        if named := SHA.findall(report.scope or ""):
            found |= {m.sha for m in needing if any(m.sha.startswith(n) for n in named)}
            continue
        if stage == "recheck":
            continue
        at = next((i for i, sha in enumerate(line) if sha.startswith(report.sha)), None)
        if at is None:
            continue
        before = [m.sha for m in needing if line.index(m.sha) <= at]
        found |= set(before[-1:])
    return found


def accepted_base_reports(
    pr: int, reports: Sequence[PostedReport]
) -> list[PostedReport]:
    """The accepted base-update reviews among independent reports."""
    return [
        report
        for report in reports
        if report.disposition == "accepted"
        and review_start.stage(pr, report.agent) == "base"
    ]


def named_commits(
    report: PostedReport, rows: Sequence[CommitRow], line: Sequence[str]
) -> list[str]:
    """The PR commits on `line` that the report's scope names, oldest first.
    `line` is the first-parent line up to its reviewed commit, so a later commit
    is never named, and neither is one a short SHA leaves in doubt."""
    named = set()
    for sha in SHA.findall(report.scope or ""):
        matches = [row["sha"] for row in rows if row["sha"].startswith(sha)]
        if len(matches) == 1:
            named.add(matches[0])
    return [sha for sha in line if sha in named]


def inspects_unsafe_code(
    pr: int, review: review_start.Review, required: tuple[str, ...]
) -> bool:
    """Whether a review inspects unsafe_code bodies: the last of the first stage
    `required` (porting, or behaviour where it is alone), recheck, or an accepted
    records review (never simulation or base)."""
    if review.stage in ("porting", "recheck", required[-1]):
        return True
    return (
        review_start.kind_of(pr, review) == "records"
        and review.disposition == "accepted"
    )


def resolve_commit_sha(sha: str, comparison: Comparison | None) -> str:
    if comparison is None:
        return sha
    return next(
        (row["sha"] for row in comparison.rows if row["sha"].startswith(sha)), sha
    )
