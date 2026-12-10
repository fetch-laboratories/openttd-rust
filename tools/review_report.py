"""Review reports on a PR: the reviewed commit, the reviewer and the disposition.

A report is a PR comment starting `Reviewed commit: <sha>`, attributed as
`Agent: <path> | Model: <model> | Reasoning effort: <effort>` and ending with its
disposition: accepted, or findings to remediate (docs/review-brief.md, Report).
What a report's text does not give is `unknown`, never guessed. A comment that
does not start with the header is not a report, and fenced blocks and quoted
lines, such as an earlier report quoted in a re-check, give nothing.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import NotRequired, TypedDict

from cleanup_contract import ATTRIBUTION

# The header anywhere in a text: what marks a comment as holding a report.
REVIEWED = re.compile(r"\bReviewed\s+(?:commit|head):\s*`?([0-9a-f]{7,40})\b", re.I)
# The header where a report has it: the comment's opening line.
HEADER = re.compile(
    r"\A\s*[*_]*Reviewed\s+(?:commit|head):[*_]*\s*`?([0-9a-f]{7,40})\b", re.I
)
# A plan review's header, `Reviewed plan: #<issue> at <commit>`: anywhere, as
# REVIEWED marks a PR report, and where the report has it (#1063).
PLAN = r"Reviewed\s+plan:[*_]*\s*#(\d+)\s+at\s+`?([0-9a-f]{7,40})\b"
PLANNED = re.compile(r"\b" + PLAN, re.I)
PLAN_HEADER = re.compile(r"\A\s*[*_]*" + PLAN, re.I)
# A fence opens with three or more backticks or tildes (a backtick fence's info
# string has no backtick) and closes with the same character, at least as many,
# alone on its line; an unclosed fence runs to the end (GitHub Flavored Markdown).
FENCE_OPEN = re.compile(r" {0,3}(`{3,}|~{3,})(.*)")
# An attribution is a line of its own, emphasis or a list marker aside.
ATTRIBUTION_LINE = re.compile(
    r"^\s*(?:[-*]\s+)?[*_`]*(" + ATTRIBUTION.pattern + r")[*_`]*\s*$", re.M
)
QUOTED = re.compile(r"^\s*>.*\n?", re.M)
DISPOSITIONS = ("accepted", "findings to remediate")
PLAN_DISPOSITIONS = ("plan accepted", "findings to remediate")
UNKNOWN = "unknown"


class User(TypedDict):
    login: str


class Comment(TypedDict):
    """An issue comment as the API lists it, with the fields these tools read."""

    id: int
    html_url: str
    created_at: NotRequired[str]
    updated_at: str
    body: str
    user: NotRequired[User | None]
    issue_url: NotRequired[str]


class Review(TypedDict):
    """A submitted PR review as the API lists it, with the fields read here."""

    html_url: str
    state: str
    body: str | None
    commit_id: NotRequired[str | None]
    submitted_at: NotRequired[str | None]


@dataclass
class ReviewReport:
    sha: str
    url: str
    reported_at: str
    source: str
    matches_head: bool
    agent: str = UNKNOWN
    disposition: str = UNKNOWN
    scope: str | None = None


def unfenced(body: str) -> str:
    """The body without its fenced blocks."""
    kept: list[str] = []
    fence = ""
    for line in body.splitlines(keepends=True):
        text = line.rstrip("\r\n")
        if fence:
            closing = re.fullmatch(r" {0,3}(`+|~+)\s*", text)
            if closing and closing[1][0] == fence[0] and len(closing[1]) >= len(fence):
                fence = ""
        elif (found := FENCE_OPEN.fullmatch(text)) and not (
            found[1][0] == "`" and "`" in found[2]
        ):
            fence = found[1]
        else:
            kept.append(line)
    return "".join(kept)


def own_text(body: str) -> str:
    """The body without fenced blocks or quoted lines."""
    return QUOTED.sub("", unfenced(body))


def reviewed_sha(body: str) -> str | None:
    """The commit the report's header names. The header opens the comment
    (docs/review-brief.md, Report); the same words later in it, in prose, inline
    code or a quotation, are not a header."""
    header = HEADER.match(body)
    return header[1] if header else None


def reviewed_plan(body: str) -> tuple[int, str] | None:
    """The issue and commit a plan review's opening header names."""
    header = PLAN_HEADER.match(body)
    return (int(header[1]), header[2]) if header else None


def attributions(body: str) -> list[str]:
    """The agent path of each attribution line outside fences and quotations."""
    return [line[2] for line in ATTRIBUTION_LINE.finditer(own_text(body))]


def agent(body: str) -> str:
    """The report's attributed agent path."""
    found = attributions(body)
    return found[0] if found else UNKNOWN


def disposition(
    body: str, names: tuple[str, ...] = DISPOSITIONS
) -> tuple[str, str | None]:
    """The disposition its closing line gives, and the scope after it, such as
    `whole PR` or `group 2`. A fenced block (a cleanup acceptance) or the
    attribution line after the disposition does not hide it. A plan review's
    names are PLAN_DISPOSITIONS."""
    lines = [
        line
        for line in own_text(body).splitlines()
        if line.strip() and not ATTRIBUTION.search(line)
    ]
    if not lines:
        return UNKNOWN, None
    closing = lines[-1].strip().strip("*_`-> ").strip()
    closing = re.sub(r"^\**disposition\**\s*:\**\s*", "", closing, flags=re.I)
    for name in names:
        if re.match(re.escape(name) + r"\b", closing.lower()):
            scope = closing[len(name) :].strip(" ,.;:*_`")
            return name, scope or None
    return UNKNOWN, None


def parsed(found: ReviewReport, body: str) -> ReviewReport:
    """The report with its agent and disposition read from its text."""
    found.agent = agent(body)
    found.disposition, found.scope = disposition(body)
    return found


def review_reports(
    comments: list[Comment], reviews: list[Review], head: str
) -> list[ReviewReport]:
    """Reports in PR comments, then submitted GitHub reviews, against `head`."""
    reports = [
        parsed(
            ReviewReport(
                sha,
                item["html_url"],
                item["updated_at"],
                "report text",
                head.startswith(sha),
            ),
            item.get("body") or "",
        )
        for item in comments
        if (sha := reviewed_sha(item.get("body") or ""))
    ]
    reports.extend(
        parsed(
            ReviewReport(
                sha,
                item["html_url"],
                at,
                "GitHub review: " + item["state"],
                sha == head,
            ),
            item.get("body") or "",
        )
        for item in reviews
        if (sha := item.get("commit_id")) and (at := item.get("submitted_at"))
    )
    return reports
