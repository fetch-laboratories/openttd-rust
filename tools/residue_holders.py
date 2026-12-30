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
- an item of `## Stays in C++` that names another issue or a phase is read the
  same way, but a comment the body links elsewhere on that issue also holds it
  (#1595 wrote "until `main` is Rust (#1400)" there, with Residue "None");
- an item that links an ADR is held by that standing decision (a platform it
  leaves unsupported).

Enqueue runs it; GitHub's answers come in as two functions, so tests and
history replays pass their own.

`owed` lists, for an issue about to close, what other text still gives it work:
items of merged PRs, lines of open issues and lines of the tree that name it.
Its closer reads only its own issue's comments, so these are what it would miss
(#1441: #1400 closed without #1595's export or #736's row for it).

    python3 tools/residue_holders.py owed 1400
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from collections.abc import Callable, Collection, Iterable
from dataclasses import dataclass
from pathlib import Path

RULE = "docs/planning.md#issue-placement-and-deferral"
# Trackers hold 7 to 25 sub-issues (#669, #156, #1067, #1393, #1505); an issue
# that does work holds at most 2 (#736).
TRACKER_SUB_ISSUES = 3
SECTIONS = ("Residue", "Known limits", "Stays in C++")
# Sections whose item hands work on only when it names an issue or a phase.
NOTES = ("Known limits", "Stays in C++")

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


_TABLE_RULE = re.compile(r"^\|[\s:|-]+\|?$")


def _rows(text: str) -> tuple[str, list[str]]:
    """The text without its Markdown tables, and each table's data rows: one
    row can hold an item while the next hands work to nobody (#1540)."""
    lines, kept, rows = text.splitlines(), [], []
    for n, line in enumerate(lines):
        row = line.strip()
        if not row.startswith("|"):
            kept.append(line)
        elif _TABLE_RULE.match(row):
            continue
        elif n + 1 < len(lines) and _TABLE_RULE.match(lines[n + 1].strip()):
            continue  # the header above the rule
        else:
            rows.append(" ".join(row.strip("|").split()))
    return "\n".join(kept), rows


def _split(text: str) -> list[str]:
    """Each top-level list entry with its continuation lines, a lead-in ending
    in ':' joined to each; each paragraph where there is no list; each table
    row."""
    text, rows = _rows(text)
    return _entries(text) + rows


def _entries(text: str) -> list[str]:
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


def _holders(
    body: str,
    closes: Collection[int],
    comment_issue: Callable[[int], int | None],
    ref: Callable[[int], Ref | None],
) -> set[int]:
    """The issues on which an item of the body links a comment that holds work."""
    found: set[int] = set()
    for item in items(body):
        for _, comment in _COMMENT_LINK.findall(item.text):
            on = comment_issue(int(comment))
            known = ref(on) if on is not None else None
            if (
                on is not None
                and known
                and known.open
                and not (known.pull or known.tracker)
            ):
                if on not in closes:
                    found.add(on)
    return found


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
    linked = _holders(body, closes, comment_issue, ref)
    for item in items(body):
        held, reasons = _reasons(item, closes, comment_issue, ref)
        if held or (not reasons and _ADR.search(item.text)):
            continue
        named = {n for n in _named(item.text) if (r := ref(n)) and not r.pull}
        if item.section == "Stays in C++" and not reasons and named & linked:
            if not named - linked - own:
                continue  # a Residue item links the comment that holds it
        if not reasons and not _PHASE.search(item.text):
            if item.section in NOTES or _NONE.match(item.text):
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


def _names(number: int) -> re.Pattern[str]:
    return re.compile(rf"(?<![\w/&])#{number}\b|/(?:issues|pull)/{number}\b")


def _excerpt(text: str, limit: int = 160) -> str:
    text = " ".join(text.split())
    return text if len(text) <= limit else text[: limit - 3] + "..."


def owed(
    number: int,
    pulls: Iterable[tuple[int, str]],
    issues: Iterable[tuple[int, str]],
    tree: Iterable[str],
) -> list[str]:
    """What still names issue `number` outside its own comments: the items of
    merged PRs' handing-on sections, the lines of other open issues' bodies,
    and the lines of the tree (`path:line:text`). Each is one line."""
    names = _names(number)
    found = [
        f"PR #{pr}, {item.section}: {_excerpt(item.text)}"
        for pr, body in sorted(pulls)
        for item in items(body)
        if names.search(item.text)
    ]
    for issue, body in sorted(issues):
        if issue == number:
            continue
        text = _HTML_COMMENT.sub("", (body or "").replace("\r\n", "\n"))
        found += [
            f"#{issue}: {_excerpt(line)}"
            for line in text.splitlines()
            if names.search(line)
        ]
    found += [_excerpt(line, 200) for line in tree if names.search(line)]
    return found


def _gh(*args: str) -> str:
    return subprocess.run(
        ["gh", *args], check=True, capture_output=True, text=True
    ).stdout


def read_owed(
    number: int, repository: str, at: str, cwd: str | Path | None = None
) -> list[str]:
    """`owed` over GitHub's merged PRs and open issues and the tree at `at`."""
    fields = ("--repo", repository, "--json", "number,body")
    pulls = json.loads(
        _gh("pr", "list", "--state", "merged", "--search", f"{number} in:body",
            "--limit", "1000", *fields)
    )  # fmt: skip
    issues = json.loads(
        _gh("issue", "list", "--state", "open", "--limit", "1000", *fields)
    )
    grep = subprocess.run(
        ["git", "grep", "-n", "-E",
         f"(#|/issues/|/pull/){number}([^0-9]|$)", at, "--",
         "rust", "src", "tools", "migration", "docs", ".github", ":!docs/history",
         ":!docs/roadmap.md"],
        capture_output=True, text=True, cwd=cwd,
    )  # fmt: skip
    if grep.returncode > 1:
        raise RuntimeError(grep.stderr.strip())
    tree = [line.removeprefix(f"{at}:") for line in grep.stdout.splitlines()]
    return owed(
        number,
        [(p["number"], p["body"] or "") for p in pulls],
        [(i["number"], i["body"] or "") for i in issues],
        tree,
    )


def owed_report(number: int, found: list[str]) -> str:
    if not found:
        return f"Nothing outside #{number}'s own comments names it."
    lines = "\n".join(f"  - {line}" for line in found)
    return (
        f"Outside its own comments, these still name #{number} ({RULE}):\n{lines}\n"
        f"Before #{number} closes, put each item it leaves undone in a comment on the "
        "open issue that will do it (or fix the record, row or table that names it), "
        "and say where in the closing comment's `Owed:` line."
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    commands = parser.add_subparsers(dest="command", required=True)
    listing = commands.add_parser("owed", help="what still names an issue")
    listing.add_argument("issue", type=int)
    listing.add_argument("--repo", default="fetch-laboratories/openttd-rust")
    listing.add_argument("--at", default="origin/rust-migration")
    args = parser.parse_args(argv)
    print(owed_report(args.issue, read_owed(args.issue, args.repo, args.at)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
