"""Work a PR leaves for later is held by a comment on the open issue that does it.

`docs/planning.md#issue-placement-and-deferral`: a line in the giver's own PR
holds nothing, because the receiver's planner reads only its own issue (#1441).
`problems` reads the PR body's `## Residue` and `## Known limits` and names each
item that links no comment on an open issue that will do it: not an issue this
PR closes, not a PR, and not a tracker (an issue with `TRACKER_SUB_ISSUES` or
more sub-issues, such as a phase plan or #156, whose sub-issues do the work):

- an item of `## Residue` holds work, unless it is "None" naming no other
  issue and no phase ("None beyond PR B"), or names only an open issue the PR
  is part of and does not close, or a later PR of it ("PR 2 of #1397");
- an item of `## Known limits` that names another issue or a phase hands work
  to it, so it needs the same link; one that names neither is a note and passes;
- an item that links an ADR is held by that standing decision (a platform it
  leaves unsupported).

Enqueue runs it; GitHub's answers come in as two functions, so tests and
history replays pass their own.
"""

from __future__ import annotations

import re
from collections.abc import Callable, Collection
from dataclasses import dataclass

RULE = "docs/planning.md#issue-placement-and-deferral"
# Trackers hold 7 to 25 sub-issues (#669, #156, #1067, #1393, #1505); an issue
# that does work holds at most 2 (#736).
TRACKER_SUB_ISSUES = 3
SECTIONS = ("Residue", "Known limits")

_HEADING = re.compile(r"^##\s+(.+?)\s*$", re.M)
_HTML_COMMENT = re.compile(r"<!--.*?-->", re.S)
# A rule or a bot's footer ends the PR's own text.
_FOOTER = re.compile(r"^(?:---+|\*\*\*+|<sup>)\s*", re.M)
_SIGNATURE = re.compile(r"^🤖 Generated with .*$", re.M)
_ITEM = re.compile(r"^(?:[-*+]|\d+[.)])\s+")
_COMMENT_LINK = re.compile(r"/(?:issues|pull)/(\d+)#issuecomment-(\d+)")
_ISSUE_LINK = re.compile(r"/(?:issues|pull)/(\d+)\b")
_BARE = re.compile(r"(?<![\w/&])#(\d+)\b")
_ADR = re.compile(r"docs/adr/\d{4}-|\bADR \d{4}\b")
_PHASE = re.compile(r"\bphases?\s+\d", re.I)
_NONE = re.compile(r"^none\b", re.I)
_LATER_PR = re.compile(r"\bPRs?\s+(?:\d+[a-z]?|[A-Z])\b")


@dataclass(frozen=True)
class Item:
    section: str
    text: str


@dataclass(frozen=True)
class Ref:
    """What GitHub says number n is."""

    pull: bool
    open: bool
    tracker: bool = False


def sections(body: str) -> dict[str, str]:
    """The text under each `## ` heading, without HTML comments or a footer."""
    body = _HTML_COMMENT.sub("", body.replace("\r\n", "\n"))
    heads = list(_HEADING.finditer(body))
    found: dict[str, str] = {}
    for index, head in enumerate(heads):
        end = heads[index + 1].start() if index + 1 < len(heads) else len(body)
        text = body[head.end() : end]
        if footer := _FOOTER.search(text):
            text = text[: footer.start()]
        found[head.group(1).strip().lower()] = _SIGNATURE.sub("", text).strip()
    return found


def _split(text: str) -> list[str]:
    """Each top-level list entry with its continuation lines, a lead-in ending
    in ':' joined to each; each paragraph where there is no list."""
    lines = text.splitlines()
    if not any(_ITEM.match(line) for line in lines):
        return [" ".join(p.split()) for p in re.split(r"\n\s*\n", text) if p.strip()]
    parts: list[list[str]] = [[]]
    for line in lines:
        if _ITEM.match(line):
            parts.append([])
        if line.strip():
            parts[-1].append(_ITEM.sub("", line.strip()))
    lead, entries = " ".join(parts[0]), [" ".join(p) for p in parts[1:] if p]
    if lead.endswith(":"):
        return [f"{lead} {entry}" for entry in entries]
    return [lead, *entries] if lead else entries


def items(body: str) -> list[Item]:
    """The items of the sections that hand work on."""
    found = sections(body)
    return [
        Item(name, text)
        for name in SECTIONS
        for text in _split(found.get(name.lower(), ""))
    ]


def _named(text: str) -> set[int]:
    rest = _COMMENT_LINK.sub("", text)
    return {int(n) for n in _BARE.findall(rest) + _ISSUE_LINK.findall(rest)}


def _reasons(
    item: Item,
    closes: Collection[int],
    comment_issue: Callable[[int], int | None],
    ref: Callable[[int], Ref | None],
) -> tuple[bool, list[str]]:
    """Whether a linked comment holds the item, and why each other link fails."""
    held, reasons = False, []
    for _, comment in _COMMENT_LINK.findall(item.text):
        on = comment_issue(int(comment))
        known = ref(on) if on is not None else None
        if on is None or known is None:
            reasons.append(f"comment {comment} does not exist")
        elif on in closes:
            reasons.append(f"it links #{on}, which this PR closes")
        elif known.pull:
            reasons.append(f"it links a comment on PR #{on}, which does no work")
        elif not known.open:
            reasons.append(f"it links #{on}, which is closed")
        elif known.tracker:
            reasons.append(f"it links #{on}, a tracker: use the sub-issue that does it")
        else:
            held = True
    return held, reasons


def problems(
    body: str,
    closes: Collection[int],
    part_of: Collection[int],
    comment_issue: Callable[[int], int | None],
    ref: Callable[[int], Ref | None],
) -> list[str]:
    """One line for each item no comment on an open issue holds.

    `comment_issue(id)` gives the issue or PR a comment is on, or None when there
    is no such comment; `ref(n)` what number n is, or None when it is nothing."""
    found: list[str] = []
    own = {
        n for n in set(part_of) - set(closes) if (r := ref(n)) and r.open and not r.pull
    }
    for item in items(body):
        held, reasons = _reasons(item, closes, comment_issue, ref)
        if held or (not reasons and _ADR.search(item.text)):
            continue
        named = {n for n in _named(item.text) if (r := ref(n)) and not r.pull}
        if not reasons and not _PHASE.search(item.text):
            if item.section == "Known limits" or _NONE.match(item.text):
                if not named - own:
                    continue  # "None", a note, or one on this PR's own open issue
            elif own and named <= own and (named or _LATER_PR.search(item.text)):
                continue  # a later PR of this PR's own open issue
        why = "; ".join(reasons) or "it links no comment on the issue that does it"
        excerpt = item.text if len(item.text) <= 100 else item.text[:97] + "..."
        found.append(f"{item.section}: {excerpt!r}: {why}")
    return found


def message(pr: int, found: list[str]) -> str:
    lines = "\n".join(f"  - {line}" for line in found)
    return (
        f"PR #{pr} leaves work that no open issue holds ({RULE}):\n{lines}\n"
        "Post each item, with its files, as a comment on the open issue that will "
        "do it (or open one; a phase not yet planned has its own issue), then link "
        "that comment from the item. A note that hands nothing on goes under Known "
        "limits without an issue or phase. Edit the PR body and run enqueue again; "
        "no review is needed."
    )


def part_of(body: str) -> set[int]:
    """The issues the body says the PR is part of."""
    return {int(n) for n in re.findall(r"\bPart of #(\d+)", body or "")}
