"""A PR's reviewer call, on the review row, within the review limits (#1091).

`ci.py reviewer PR KIND` prints the `delegate_task` call that starts one
reviewer: the review row's default model, provider and effort from docs/team.md's
role table (Roles and models), worktree isolation and a fixed message for its
kind. Before printing it, the command counts the PR's
reviews, from the reports on GitHub and the starts it printed in this checkout,
and refuses a review beyond what docs/workflow.md's Review gives a PR: a second
whole-PR review of one kind, a second re-check after an accepted one, or any
review after the third round (ADR 0059). The first stage is one round and each
later review another. A re-check waits for every first-stage report, and a
closure check for its re-check's. --override passes any other limit, logged
with its reason; no review starts after the third round (ADR 0059), where root
reads what is left and accepts pending cleanup records itself (#1574).

A start holds its place until its report lands: --again prints the same call
for a dispatch that failed, and --release frees a start whose reviewer ended
with no report, which counts as no review (docs/workflow.md, Review).

A report with no disposition counts for nothing here.

The limits sit here because the implementer is the one agent that sees its
reviews pile up, and the host sends root nothing while a child waits on a job
with `t3_background_wait` (docs/team.md, Background jobs).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Generator, Iterable, Mapping
from contextlib import contextmanager
from dataclasses import dataclass, field
from datetime import datetime, timezone
from functools import cache
from pathlib import Path
from typing import Any, NotRequired, TypedDict

import preflight_stamp
import review_report
import status_comment
import validation_execution
import vcs
from status_comment import Target

TEAM = vcs.ROOT / "docs" / "team.md"
LEDGER = vcs.ROOT / ".local" / "reviewers"
REVIEW_ROW = "Independent review"
KINDS = ("behaviour", "porting", "recheck", "base", "simulation", "records")
# A scoped review's subject and the review it gets (docs/workflow.md, Review).
SCOPED = {"base": "behaviour", "simulation": "behaviour", "records": "porting"}
FIRST_STAGE = ("behaviour", "porting")
# The first stage's parallel reviews are one round, each later review another.
ROUNDS = 3
PROTECTED = "origin/rust-migration"
# A first-stage name, including legacy numbered names.
FIRST = re.compile(r"(behaviour|porting)(?:-\d+)?")
PROVIDERS = {
    "gpt-": ("codex", "reasoningEffort"),
    "claude-": ("claudeAgent", "effort"),
    "gemini-": ("antigravity", "thought_level"),
}
CELL = re.compile(r"`([^`]+)`,\s*([a-z]+)")
HELP = """Print the delegate_task call that starts one reviewer of a PR, on the
review row of docs/team.md with a fixed message for its kind, or refuse a
review beyond the PR's limits (--override passes any but the three rounds).
KIND is behaviour or porting (the first stage), recheck, or a scoped review:
base (a base update's conflicts), simulation (a CI-found simulation fix) or
records (the acceptance of any pending cleanup record or unsafe_code item at the head)."""


def review_row(team: Path = TEAM) -> dict[str, tuple[str, str]]:
    """The review row's model and effort under each root's host."""
    lines = team.read_text().splitlines()
    header = next(line for line in lines if line.startswith("| Role |"))
    hosts = [cell.strip() for cell in header.strip("|").split("|")][1:]
    row = next(line for line in lines if line.startswith(f"| {REVIEW_ROW} |"))
    cells = [cell.strip() for cell in row.strip("|").split("|")][1:]
    found = {}
    for host, cell in zip(hosts, cells, strict=True):
        match = CELL.search(cell)
        if match is None:
            raise ValueError(
                f"docs/team.md's {REVIEW_ROW} row has no model in {cell!r}"
            )
        found[host] = (match[1], match[2])
    return found


def own_row(environ: dict[str, str] | os._Environ[str] = os.environ) -> tuple[str, str]:
    """The review row for this agent's host: an implementer runs on its root's."""
    row = review_row()
    host = "Claude Code" if environ.get("CLAUDECODE") else "Codex"
    for name, value in row.items():
        if host in name:
            return value
    return next(iter(row.values()))


DECIDED = re.compile(
    r"^\W*Disposition\W*:\W*(accepted|findings to remediate)\b", re.I | re.M
)


def stated(body: str) -> str:
    """The disposition a report records: on its closing line, or on a line of
    its own that later follow-up text pushed up; UNKNOWN when it records none."""
    known = review_report.disposition(body)[0]
    if known != review_report.UNKNOWN:
        return known
    line = DECIDED.search(review_report.own_text(body))
    return line[1].lower() if line else review_report.UNKNOWN


def decided(body: str) -> bool:
    """Whether a report records its disposition (`stated`)."""
    return stated(body) != review_report.UNKNOWN


@dataclass(frozen=True)
class Review:
    name: str  # the agent path's last part, such as review-1066-records-porting-2
    stage: str  # behaviour, porting, recheck, base or scoped
    at: str
    url: str | None = None
    disposition: str = review_report.UNKNOWN


def _rest(pr: int, agent: str) -> str:
    """The reviewer's name after `review-<PR>-`, or a bare `review-` when nested
    under an implementer path such as `/root/implement-<...>/review-behaviour`."""
    name = agent.rsplit("/", 1)[-1]
    stripped = name.removeprefix(f"review-{pr}-")
    return stripped if stripped != name else name.removeprefix("review-")


def stage(pr: int, agent: str) -> str:
    """A review's stage, from its agent name (`/root/review-<PR>-<rest>`)."""
    # Names before this command were written by hand, and nested paths drop the
    # PR number: `pr-behaviour`, `review-behaviour`, `records-recheck` and
    # `recheck-2` name the stages too.
    rest = _rest(pr, agent).removeprefix("pr-")
    if "recheck" in rest:
        return "recheck"
    if first := FIRST.fullmatch(rest):
        return first[1]
    if rest.startswith("base"):
        return "base"
    return "scoped"


def open_recheck_refusal(earlier: list[Review]) -> str | None:
    """Why a re-check cannot start while an earlier re-check has no report."""
    rechecks = [review for review in earlier if review.stage == "recheck"]
    if not rechecks or rechecks[-1].url:
        return None
    return (
        f"a closure check while the re-check {rechecks[-1].name} has no report: wait "
        "for it, or free one that ended with none with --release NAME "
        "(docs/workflow.md, Review)"
    )


def closure_refusal(earlier: list[Review]) -> str | None:
    """Why a PR that has had a re-check gets no further one, or None. A re-check
    that reported findings to remediate gets one closure check of the commits
    that answer it; that check, or an accepted re-check, is the last review
    (docs/workflow.md, Review)."""
    if found := open_recheck_refusal(earlier):
        return found
    rechecks = [review for review in earlier if review.stage == "recheck"]
    if not rechecks or rechecks[-1].disposition == "findings to remediate":
        return None
    return (
        "a second re-check after an accepted one: it is the PR's last review. Queue "
        "(docs/workflow.md, Review)"
    )


def all_accepted(earlier: list[Review], required: tuple[str, ...]) -> bool:
    """Whether the latest re-check accepted, or without one each first-stage
    review the pull request needs."""
    reported = {review.stage: review.disposition for review in earlier if review.url}
    if any(review.stage == "recheck" for review in earlier):
        return reported.get("recheck") == "accepted"
    return all(reported.get(stage) == "accepted" for stage in required)


def rounds(stages: Iterable[str], required: tuple[str, ...] = FIRST_STAGE) -> int:
    """Review rounds used (ADR 0059): the PR's required first-stage reviews
    (at most one of each) are round 1; every other review is another round.
    Round 1's slot is always reserved."""
    seen_first: set[str] = set()
    extra = 0
    for item in stages:
        if item in required and item not in seen_first:
            seen_first.add(item)
        else:
            extra += 1
    return 1 + extra


def round_refusal(
    kind: str, earlier: list[Review], required: tuple[str, ...] = FIRST_STAGE
) -> str | None:
    """Why a review after the third round is refused, or None. A required
    first-stage review that has yet to start belongs to the first round
    whenever it starts; a second one of its kind is a later round."""
    stages = [r.stage for r in earlier]
    first = kind in required and kind not in stages
    if first or rounds(stages, required) < ROUNDS:
        return None
    return (
        f"a review after its {ROUNDS} rounds ({', '.join(r.name for r in earlier)}): "
        "fix the last findings, and root reads what is left and accepts any "
        "pending cleanup record itself (docs/workflow.md, Review)"
    )


def recheck_open(kind: str, earlier: list[Review]) -> str | None:
    """A records review while a re-check started here has no report: the re-check
    or closure check accepts the pending records itself (#1096, #1100, #1277).
    Simulation and base reviews read behaviour and are not held."""
    waiting = [r.name for r in earlier if r.stage == "recheck" and not r.url]
    if kind != "records" or not waiting:
        return None
    return (
        f"a records review while the re-check {', '.join(waiting)} has no report: "
        "the re-check or closure check accepts the pending records itself "
        "(docs/workflow.md, Review). Wait for its report, or free a re-check that "
        "ended with none with --release NAME"
    )


def refusal(
    pr: int, kind: str, earlier: list[Review], required: tuple[str, ...] = FIRST_STAGE
) -> str | None:
    """Why one more review of this kind is beyond the PR's limits, or None.
    `required` is the first stage the PR's shape needs: behaviour alone for a PR
    with no game code (docs/workflow.md, Review)."""
    stages = [review.stage for review in earlier]
    if kind in FIRST_STAGE and kind in stages:
        return (
            f"a second whole-PR {kind} review: a PR is reviewed whole, once, by "
            "one reviewer of each kind (docs/workflow.md, Review)"
        )
    if found := (
        recheck_open(kind, earlier)
        or (kind == "recheck" and open_recheck_refusal(earlier))
        or round_refusal(kind, earlier, required)
        or (kind == "recheck" and closure_refusal(earlier))
    ):
        return found
    reported = {r.stage for r in earlier if r.stage in FIRST_STAGE and r.url}
    if kind == "recheck" and (missing := [s for s in required if s not in reported]):
        return (
            "a re-check before every first-stage report: it needs a "
            f"{' and a '.join(missing)} report"
        )
    return None


# The kind of review a stage's next start asks for.
NEXT = {
    "behaviour": "behaviour",
    "porting": "porting",
    "recheck": "recheck",
    "base": "base",
}


def past_limits(
    pr: int, earlier: list[Review], required: tuple[str, ...] = FIRST_STAGE
) -> list[str]:
    """Each review that started where this command refuses, the reviews before
    it taken as they stood."""
    return [
        review.name
        for index, review in enumerate(earlier)
        if refusal(pr, kind_of(pr, review), earlier[:index], required)
    ]


def kind_of(pr: int, review: Review) -> str:
    """The kind a review was started as: its stage, or for a scoped review the
    kind its name begins with. A hand-written scoped name counts as records."""
    if review.stage in NEXT:
        return NEXT[review.stage]
    rest = _rest(pr, review.name)
    return next((kind for kind in SCOPED if rest.startswith(kind)), "records")


class DelegateTarget(TypedDict):
    providerInstanceId: str
    model: str
    options: dict[str, str]


class DelegateCall(TypedDict):
    """The `delegate_task` arguments that start one reviewer."""

    title: str
    role: str
    isolation: str
    target: DelegateTarget
    task: str


class LedgerEntry(TypedDict):
    """A start this command printed, kept until its report lands."""

    name: str
    kind: str
    at: str
    call: DelegateCall


class Head(TypedDict):
    sha: str


class Pull(TypedDict):
    """A PR as the API gives it, with the fields read here."""

    html_url: str
    head: Head
    merged_at: NotRequired[str | None]
    merge_commit_sha: NotRequired[str | None]


def ledger_path(pr: int) -> Path:
    return LEDGER / f"{pr}.json"


def audit_path(pr: int) -> Path:
    return LEDGER / f"{pr}.audit.json"


def read_audit_receipt(pr: int) -> dict[str, str]:
    path = audit_path(pr)
    try:
        data = json.loads(path.read_text())
    except (FileNotFoundError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def save_audit_receipt(pr: int, key: str, head: str) -> None:
    path = audit_path(pr)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(f"{pr}.audit.json.tmp")
    payload = {
        "key": key,
        "head": head,
        "at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    }
    temporary.write_text(json.dumps(payload, indent=1) + "\n")
    os.replace(temporary, path)


@contextmanager
def locked(pr: int) -> Generator[None]:
    """Hold the PR's ledger while a start is read, checked and written: two
    reviewers started together each see the other."""
    with validation_execution.file_lock(
        LEDGER / f"{pr}.lock", label=f"PR #{pr} reviewers"
    ):
        yield


def well_formed(entry: object) -> bool:
    """A start: its name, kind and time as text, and a saved call, if any, with
    the fields `delegate_task` takes."""
    if not isinstance(entry, dict) or not all(
        isinstance(entry.get(key), str) for key in ("name", "kind", "at")
    ):
        return False
    call = entry.get("call", {"task": "", "target": {}})
    return (
        isinstance(call, dict)
        and isinstance(call.get("task"), str)
        and isinstance(call.get("target"), dict)
    )


def started(pr: int) -> list[LedgerEntry]:
    path = ledger_path(pr)
    try:
        text = path.read_text()
    except FileNotFoundError:
        return []
    try:
        entries = json.loads(text)
        if not isinstance(entries, list) or not all(map(well_formed, entries)):
            raise ValueError("not a list of starts")
    except ValueError as error:
        raise ValueError(
            f"{path} is not a ledger of starts ({error}); read it, then repair or "
            "remove it"
        ) from error
    return entries


def save(pr: int, entries: list[LedgerEntry]) -> None:
    path = ledger_path(pr)
    temporary = path.with_suffix(".json.tmp")
    temporary.write_text(json.dumps(entries, indent=1) + "\n")
    os.replace(temporary, path)


@dataclass(frozen=True)
class Posted:
    """What the PR's comment at one URL says about the report in it."""

    at: str  # when it was posted, so that an edit does not reorder it
    disposition: str  # the disposition it states (`stated`)
    review: bool = True  # one attribution and a disposition: a review at all


def _start_name(pr: int, name: str) -> str:
    """The `ci.py reviewer` start name that `name` aliases, or `name` itself.

    Maps nested bare `review-` names without the PR number (and short scoped
    names such as `review-base` or `review-170-base`) to the `review-<PR>-...`
    start name that `name_for` produces.
    """
    if not name.startswith("review-"):
        return name
    prefix = f"review-{pr}-"
    rest = _rest(pr, name).removeprefix("pr-")
    if FIRST.fullmatch(rest) or re.fullmatch(r"recheck(?:-\d+)?", rest):
        return f"{prefix}{rest}"
    for kind, subject in SCOPED.items():
        if match := re.fullmatch(rf"{kind}(?:-{subject})?(-\d+)?", rest):
            return f"{prefix}{kind}-{subject}{match[1] or ''}"
    return name


def _reported_names(pr: int, earlier: list[Review]) -> set[str]:
    """Each reported review's name and the `ci.py reviewer` start name it aliases."""
    return {
        alias
        for review in earlier
        if review.url
        for alias in (review.name, _start_name(pr, review.name))
    }


def reviews(
    pr: int,
    found: list[review_report.ReviewReport],
    starts: list[LedgerEntry],
    posted: Mapping[str, Posted] | None = None,
) -> list[Review]:
    """The PR's reviews: each report, and each start printed here that has none.
    A report `posted` says is no review, that has no agent, or that belongs to
    `/root` counts for nothing."""
    posted = posted or {}
    seen: dict[str, Review] = {}
    reported_starts: set[str] = set()

    def at(report: review_report.ReviewReport) -> str:
        known = posted.get(report.url)
        return (known.at if known else "") or report.reported_at

    for report in sorted(found, key=at):
        known = posted.get(report.url, Posted("", report.disposition))
        if (
            report.agent == review_report.UNKNOWN
            or report.agent == "/root"
            or not known.review
        ):
            continue
        name = report.agent.rsplit("/", 1)[-1]
        seen.setdefault(
            name,
            Review(
                name,
                stage(pr, report.agent),
                at(report),
                report.url,
                known.disposition,
            ),
        )
        reported_starts.add(_start_name(pr, name))
    for start in starts:
        if start["name"] in reported_starts:
            continue
        seen.setdefault(
            start["name"], Review(start["name"], stage(pr, start["name"]), start["at"])
        )
    return sorted(seen.values(), key=lambda review: review.at)


def name_for(pr: int, kind: str, earlier: list[Review]) -> str:
    base = f"review-{pr}-" + (kind if kind not in SCOPED else f"{kind}-{SCOPED[kind]}")
    names = {
        alias
        for review in earlier
        for alias in (review.name, _start_name(pr, review.name))
    }
    if base not in names:
        return base
    number = 2
    while f"{base}-{number}" in names:
        number += 1
    return f"{base}-{number}"


def target(model: str, effort: str) -> DelegateTarget:
    for prefix, (provider, option) in PROVIDERS.items():
        if model.startswith(prefix):
            return {
                "providerInstanceId": provider,
                "model": model,
                "options": {option: effort},
            }
    raise ValueError(f"no provider known for the review row's model {model}")


@dataclass(frozen=True)
class Start:
    """One reviewer to start: what it reviews and what it is given."""

    kind: str
    name: str
    commits: list[str]
    findings: list[str]


def message(url: str, start: Start, row: tuple[str, str]) -> str:
    model, effort = row
    you = f"You are /root/{start.name}, on {model} at {effort} effort."
    commits = " ".join(start.commits)
    if start.kind == "recheck":
        return (
            f"Re-check PR {url} under `docs/review-brief.md`. {you} Check the fixing "
            f"commits {commits} against the findings in {' '.join(start.findings)}, "
            "and judge and accept every cleanup record and `unsafe_code` item still "
            "pending at the reviewed head. Name on the closing line each base-update "
            "merge whose conflict resolutions you read."
        )
    if start.kind == "records":
        # An acceptance, not a third review of the fixes (#1073).
        return (
            f"Do a records review of PR {url} under `docs/review-brief.md`. {you} "
            f"Judge the cleanup records and `unsafe_code` items the commits {commits} "
            "change and any other cleanup record or `unsafe_code` item still pending "
            "at the reviewed head."
        )
    if start.kind == "base":
        return (
            f"Review PR {url} under `docs/review-brief.md` for behaviour. {you} "
            f"Review the commits {commits}, and judge and accept any cleanup "
            "record still pending at the reviewed head. Name on the closing line each "
            "commit you read, and list each `unsafe_code` item you judged as its "
            'section "A base review" says.'
        )
    review = SCOPED.get(start.kind, start.kind)
    scope = f"the commits {commits}" if start.kind in SCOPED else "the whole PR"
    return f"Review PR {url} under `docs/review-brief.md` for {review}. {you} Review {scope}."


def pull(repository: str, pr: int) -> Pull:
    return json.loads(status_comment.gh("api", f"repos/{repository}/pulls/{pr}"))


def pull_reviews(repository: str, pr: int) -> list[review_report.Review]:
    pages = json.loads(
        status_comment.gh(
            "api",
            "--paginate",
            "--slurp",
            f"repos/{repository}/pulls/{pr}/reviews?per_page=100",
        )
    )
    return [review for page in pages for review in page]


@dataclass(frozen=True)
class Facts:
    head: str
    earlier: list[Review]
    required: tuple[str, ...]  # the first stage the PR's shape needs
    base: str = PROTECTED
    stage1_reports: tuple[str, ...] = field(default_factory=tuple)


def pull_files(repository: str, pr: int) -> list[str]:
    pages = json.loads(
        status_comment.gh(
            "api",
            "--paginate",
            "--slurp",
            f"repos/{repository}/pulls/{pr}/files?per_page=100",
        )
    )
    return [item["filename"] for page in pages for item in page]


@cache
def changes_game_rust(head: str, base: str = PROTECTED) -> bool:
    """Whether a commit changes more than test code under rust/ since its merge
    base with `base`. One this clone
    lacks, or whose files cannot be read, is taken to. The check runs as its own
    process: its parser dependencies re-execute the importing process under uv."""
    script = vcs.ROOT / "tools/code-standards-inventory.py"
    command = [sys.executable, str(script), "--game-code", base, "--head", head]
    done = subprocess.run(command, capture_output=True, text=True, check=False)
    if done.returncode:
        reason = (done.stderr.strip().splitlines() or ["no output"])[-1]
        print(f"rust/ at {head[:10]} counted as game code: {reason}", file=sys.stderr)
        return True
    return bool(json.loads(done.stdout))


def base_of(facts: Pull) -> str:
    """What a PR's changes are measured from: a merged one's head is on the
    protected branch, so the branch as it stood before that merge (#1604)."""
    merge = facts.get("merge_commit_sha")
    return f"{merge}^1" if facts.get("merged_at") and merge else PROTECTED


def first_stage(files: list[str], head: str, base: str = PROTECTED) -> tuple[str, ...]:
    """Behaviour and porting for a PR that changes game code, behaviour alone
    for one that changes only tools, CI, records or the tests under rust/
    (docs/workflow.md, Review)."""
    if any(name.startswith("src/") for name in files):
        return FIRST_STAGE
    if any(name.startswith("rust/") for name in files) and changes_game_rust(
        head, base
    ):
        return FIRST_STAGE
    return ("behaviour",)


def posting(item: status_comment.Comment | review_report.Review) -> Posted:
    """What one PR comment or submitted review says about the report in it."""
    body = item.get("body") or ""
    return Posted(
        item.get("created_at") or item.get("submitted_at") or "",
        stated(body),
        decided(body) and len(review_report.attributions(body)) == 1,
    )


def read_reviews(repository: str, pr: int) -> Facts:
    """The PR's head and its reviews, from GitHub and this checkout's ledger."""
    facts = pull(repository, pr)
    head = facts["head"]["sha"]
    comments = status_comment.comments(Target(repository, pr, "PR", str(pr)))
    submitted = pull_reviews(repository, pr)
    found = review_report.review_reports(comments, submitted, head)
    # A report has one attribution and a disposition (`ci.py report`); any other
    # text under a header is no review.
    posted = {item["html_url"]: posting(item) for item in [*comments, *submitted]}
    earlier = reviews(pr, found, started(pr), posted)
    body_by_url = {
        item["html_url"]: item.get("body") or "" for item in [*comments, *submitted]
    }
    # Match begin()'s findings selection: a closure check reads the latest re-check
    # report's Majors; a first re-check reads the first-stage reports' Majors.
    recheck_bodies = [
        body_by_url[r.url]
        for r in earlier
        if r.stage == "recheck" and r.url and r.url in body_by_url
    ]
    prior_bodies = tuple(
        recheck_bodies[-1:]
        or [
            body_by_url[r.url]
            for r in earlier
            if r.stage in FIRST_STAGE and r.url and r.url in body_by_url
        ]
    )
    base = base_of(facts)
    return Facts(
        head,
        earlier,
        first_stage(pull_files(repository, pr), head, base),
        base,
        prior_bodies,
    )


def show(pr: int, facts: Facts) -> None:
    earlier = facts.earlier
    used = rounds((r.stage for r in earlier), facts.required) if earlier else 0
    print(
        f"PR #{pr}, head {facts.head[:10]}: {len(earlier)} reviews ({used}/{ROUNDS} "
        f"rounds); its first stage is {' and '.join(facts.required)}"
    )
    for review in earlier:
        where = review.url or "(started here, no report yet)"
        print(f"  {review.at} {review.stage}: {review.name} {where}")
    past = past_limits(pr, earlier, facts.required)
    print(f"Past the limits: {len(past)}" + (f" ({', '.join(past)})" if past else ""))
    for kind in KINDS:
        found = refusal(pr, kind, earlier, facts.required)
        print(f"  {kind}: " + (f"refused, {found}" if found else "allowed"))


def release(pr: int, name: str, earlier: list[Review]) -> None:
    reported = _reported_names(pr, earlier)
    entries = started(pr)
    kept = [entry for entry in entries if entry["name"] != name]
    if len(kept) == len(entries):
        raise ValueError(f"no start named {name} in {ledger_path(pr)}")
    if name in reported:
        raise ValueError(f"{name} has reported; a report is a review, not a start")
    save(pr, kept)
    print(f"Released {name}: it counts for nothing now.")


def pass_limit(
    pr: int, start: str, head: str, reason: str | None, override: str | None
) -> None:
    """Refuse a start for `reason`, a limit's, unless `override` passes it: then
    print the limit and log the override with REASON."""
    if reason is None:
        return
    if override is None:
        print(f"Not started: PR #{pr} asks for {reason}.", file=sys.stderr)
        raise SystemExit(1)
    log = preflight_stamp.log_override(
        "reviewer-override", f"PR #{pr} {start}", head, override
    )
    print(f"Override, logged in {log}: PR #{pr} asks for {reason}.", file=sys.stderr)


def again(
    pr: int, kind: str, facts: Facts, name: str | None, override: str | None
) -> None:
    earlier = facts.earlier
    reported = _reported_names(pr, earlier)
    waiting = [
        entry
        for entry in started(pr)
        if entry["kind"] == kind and entry["name"] not in reported and "call" in entry
    ]
    if name is not None:
        waiting = [entry for entry in waiting if entry["name"] == name]
    if not waiting:
        raise ValueError(
            f"PR #{pr} has no {kind} start {name or ''} without a report to print again"
        )
    if len(waiting) > 1:
        names = ", ".join(entry["name"] for entry in waiting)
        raise ValueError(
            f"PR #{pr} has {len(waiting)} {kind} starts without a report ({names}); "
            "name the one whose dispatch failed: --again NAME"
        )
    # A start printed again is held by an open re-check as a new one is.
    found = (
        source_refusal(waiting[0], earlier)
        if kind == "recheck"
        else recheck_open(kind, earlier)
    )
    # A start reserved past the third round, as an older CLI allowed, is
    # printed again by no override either (ADR 0059). Every other review and
    # start counts, whatever order a report's posting time gives it.
    others = [r for r in earlier if r.name != waiting[0]["name"]]
    if late := round_refusal(kind, others, facts.required):
        pass_limit(pr, waiting[0]["name"], facts.head, late, None)
    pass_limit(pr, waiting[0]["name"], facts.head, found, override)
    print(json.dumps(waiting[0]["call"], indent=1))
    print(
        "The same start, again: pass it to delegate_task as written.", file=sys.stderr
    )


REPORT_URL = re.compile(r"https://\S+?#(?:issuecomment|pullrequestreview)-\d+")


def source_refusal(entry: LedgerEntry, earlier: list[Review]) -> str | None:
    """Why a re-check start cannot be printed again, or None. Each report its
    message names must still be a review; a re-check's, which makes the start a
    closure check, must still report findings to remediate (docs/workflow.md,
    Review)."""
    current = {r.url: r for r in earlier if r.url}
    for url in REPORT_URL.findall(entry["call"]["task"]):
        source = current.get(url)
        if source is None:
            return (
                f"a re-check whose source report {url} no longer records a "
                f"disposition: start one anew, or --release {entry['name']}"
            )
        if source.stage == "recheck" and source.disposition != "findings to remediate":
            return (
                "a second re-check after an accepted one: it is the PR's last "
                "review. Queue (docs/workflow.md, Review)"
            )
        if source.stage not in ("recheck", *FIRST_STAGE):
            return (
                f"a re-check whose source report {url} is now a {source.stage} "
                "review, which a re-check does not follow: start one anew, or "
                f"--release {entry['name']}"
            )
    return None


def run_fix_audit(
    commits: list[str],
    head: str,
    base: str,
    stage1_reports: tuple[str, ...] = (),
    *,
    blockers_only: bool = False,
) -> dict[str, Any] | None:
    """Run tools/fix_audit.py as its own process (it uses uv when parsers need it).
    Returns None when the local clone lacks the commits/head."""
    script = vcs.ROOT / "tools/fix_audit.py"
    if not script.is_file():
        return None
    command = [
        sys.executable,
        str(script),
        "--head",
        head,
        "--base-ref",
        base,
        "--repo-root",
        str(vcs.ROOT),
        "--json",
    ]
    findings_file: Path | None = None
    try:
        if blockers_only:
            command.append("--blockers-only")
        else:
            command.extend(["--commits", *commits])
            if stage1_reports:
                with tempfile.NamedTemporaryFile(
                    mode="w", suffix=".json", delete=False
                ) as handle:
                    json.dump(list(stage1_reports), handle)
                    findings_file = Path(handle.name)
                command.extend(["--findings-file", str(findings_file)])
        done = subprocess.run(command, capture_output=True, text=True, check=False)
    finally:
        if findings_file is not None:
            findings_file.unlink(missing_ok=True)
    if done.returncode not in (0, 1) or not done.stdout.strip():
        reason = (done.stderr.strip().splitlines() or ["no output"])[-1]
        print(
            f"fix-commit audit skipped at {head[:10]}: {reason}",
            file=sys.stderr,
        )
        return None
    return json.loads(done.stdout)


def _audit_key(resolved_commits: list[str]) -> str:
    return hashlib.sha256(" ".join(sorted(resolved_commits)).encode()).hexdigest()


def enforce_fix_audit(
    pr: int,
    kind: str,
    name: str,
    args: argparse.Namespace,
    facts: Facts,
) -> None:
    """Enforce mechanical blockers (porting/recheck) and point-of-use fix-commit
    audit (recheck) before reserving a review round (#1729).

    Any `--override REASON` bypass of a blocker or audit refusal is logged via
    `pass_limit` to `.local/preflight/overrides.log`."""
    if kind not in ("porting", "recheck"):
        return
    blockers_only = kind == "porting"
    audit = run_fix_audit(
        args.commits or [],
        facts.head,
        facts.base,
        facts.stage1_reports,
        blockers_only=blockers_only,
    )
    if audit is None:
        return
    blockers = audit.get("blockers") or []
    report = audit.get("report") or ""
    if blockers:
        print(report, file=sys.stderr)
        pass_limit(
            pr,
            name,
            facts.head,
            f"a {kind} review with {len(blockers)} mechanical unsafe/allocation "
            "blocker(s) above; fix them in a new commit first",
            args.override,
        )
        return
    if blockers_only:
        return
    if not audit.get("needs_audit"):
        print(
            f"Fix-commit audit clean at {facts.head[:10]} (0 blockers, 0 risk sites).",
            file=sys.stderr,
        )
        return
    key = _audit_key(audit.get("commits") or list(args.commits or []))
    receipt = read_audit_receipt(pr)
    audited_note = (args.audited or "").strip()
    if receipt.get("key") != key or not audited_note:
        if args.override is not None:
            print(report, file=sys.stderr)
            pass_limit(
                pr,
                name,
                facts.head,
                "a re-check bypassing the two-step fix-commit audit (#1729)",
                args.override,
            )
            return
        print(report, file=sys.stderr)
        commits_arg = " ".join(args.commits or [])
        if receipt.get("key") != key:
            save_audit_receipt(pr, key, facts.head)
            if audited_note:
                print(
                    "\nPass --audited only after inspecting the audit report printed "
                    "above for these exact commits.",
                    file=sys.stderr,
                )
            print(
                "\nFix-commit audit required before spending a re-check round (#1729):\n"
                "1. Inspect every flagged site above against docs/porting.md "
                "(shared helpers/constants, no extra allocations/clones even in UI paths, "
                "no added assertions, safe/unsafe contracts).\n"
                "2. Verify every prior-review Major above is resolved across ALL call sites.\n"
                "3. Fix any defect in a new commit (new commits will be audited fresh).\n"
                "4. Once every item holds, re-run:\n"
                f"   python3 tools/ci.py reviewer {pr} recheck --commits {commits_arg} "
                '--audited "checked: <short summary>"',
                file=sys.stderr,
            )
        else:
            print(
                "\nAudit report already shown for these commits. Re-run with "
                f'--audited "checked: <short summary>" once every item holds:\n'
                f"   python3 tools/ci.py reviewer {pr} recheck --commits {commits_arg} "
                '--audited "checked: <short summary>"',
                file=sys.stderr,
            )
        raise SystemExit(2)


def begin(args: argparse.Namespace, repository: str, kind: str) -> None:
    pr = args.pr
    with locked(pr):
        facts = read_reviews(repository, pr)
        earlier = facts.earlier
        if args.again and (args.model or args.effort):
            raise ValueError(
                "--again prints the call as it was; for another model or effort, "
                "--release the start and begin a new one"
            )
        if args.again:
            name = None if args.again is True else args.again
            again(pr, kind, facts, name, args.override)
            return
        name = name_for(pr, kind, earlier)
        reported = [(r.stage, r.url) for r in earlier if r.url]
        # A closure check reads the re-check's findings; a re-check the first stage's.
        findings = [url for stage, url in reported if stage == "recheck"][-1:] or [
            url for stage, url in reported if stage in FIRST_STAGE
        ]
        asked = Start(kind, name, args.commits or [], findings)
        found = refusal(pr, kind, earlier, facts.required)
        # ADR 0059 holds whatever the reason: --override passes no round.
        late = round_refusal(kind, earlier, facts.required)
        if found and (args.override is None or late):
            pass_limit(
                pr, name, facts.head, found if args.override is None else late, None
            )
        if kind == "recheck" and not findings:
            raise ValueError(
                f"PR #{pr} has no first-stage report for a re-check to check"
            )
        enforce_fix_audit(pr, kind, name, args, facts)
        row = own_row()
        model, effort = args.model or row[0], args.effort or row[1]
        call: DelegateCall = {
            "title": f"Review PR {pr} {name.removeprefix(f'review-{pr}-')}",
            "role": "review",
            "isolation": "worktree",
            "target": target(model, effort),
            "task": message(pull(repository, pr)["html_url"], asked, (model, effort)),
        }
        entry: LedgerEntry = {
            "name": name,
            "kind": kind,
            "at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
            "call": call,
        }
        pass_limit(pr, name, facts.head, found, args.override)
        save(pr, [*started(pr), entry])
    print(json.dumps(call, indent=1))
    print(
        "Pass this to delegate_task as written. If the dispatch fails, print it "
        f"again with `ci.py reviewer {pr} {kind} --again`.",
        file=sys.stderr,
    )


def run(args: argparse.Namespace, repository: str) -> None:
    pr = args.pr
    if args.check:
        show(pr, read_reviews(repository, pr))
        return
    if args.release:
        with locked(pr):
            release(pr, args.release, read_reviews(repository, pr).earlier)
        return
    if args.override is not None and not args.override.strip():
        raise ValueError("--override requires a non-empty REASON")
    kind = args.kind
    if kind is None:
        raise ValueError("name the review's KIND, or pass --check or --release NAME")
    if (kind == "recheck" or kind in SCOPED) and not args.commits and not args.again:
        raise ValueError(
            f"a {kind} review names the commits it reviews: --commits SHA ..."
        )
    begin(args, repository, kind)


def register(commands: argparse._SubParsersAction) -> None:
    parser = commands.add_parser(
        "reviewer",
        help="print the delegate_task call for a PR's next reviewer, within its review limits",
        description=HELP,
    )
    parser.add_argument("pr", type=int, metavar="PR")
    parser.add_argument("kind", nargs="?", choices=KINDS, metavar="KIND")
    parser.add_argument(
        "--commits",
        nargs="+",
        metavar="SHA",
        help="the commits a re-check or scoped review reads",
    )
    parser.add_argument(
        "--model",
        help="a model other than the review row's, where the user named one for "
        "the session's reviews",
    )
    parser.add_argument("--effort", help="as --model, for the effort")
    parser.add_argument(
        "--override",
        metavar="REASON",
        help="start past a review limit other than the three rounds; logged "
        "with REASON. For root, or an agent root authorizes",
    )
    parser.add_argument(
        "--again",
        nargs="?",
        const=True,
        metavar="NAME",
        help="print a start with no report again, for a failed dispatch",
    )
    parser.add_argument(
        "--release",
        metavar="NAME",
        help="free a start whose reviewer ended with no report",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="print the PR's reviews and limits; start nothing",
    )
    parser.add_argument(
        "--audited",
        metavar="SUMMARY",
        help="confirm you inspected the fix-commit audit printed by a prior "
        "`ci.py reviewer PR recheck` call on these exact commits (#1729)",
    )
    parser.add_argument("--repo")
