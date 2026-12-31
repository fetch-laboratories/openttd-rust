#!/usr/bin/env python3
"""Reject independent C++/boundary growth; require reviewed exceptions.

A proposal binds to the PR's own growth: the counter and its added keys and
counts, not the counter's base and head totals, so another PR's merge does not
void it (#904). An acceptance binds to the record: it names the head its
reviewer read, and holds at any later head whose record is unchanged, so a base
update, a review fix or an edit to the excepted file keeps it.

A proposal lives in the change's tracked cleanup records; the acceptance is a
reviewer's attributed PR comment. Growth whose proposal awaits that acceptance
is pending review: it passes on pull-request events and fails in the merge
group. Growth with no proposal always fails.

A push to the base branch may carry several merges, each bound to its own PR's
proposals (run 48343039580 compared #1149's and #1148's together). With
`--event push`, each first-parent commit of base..head is judged against its
own first parent, with that commit's records and the PR it merged, as its
merge group judged it. Any other event judges base against head once.

A PR stacked on a queued one is compared with that PR's head, and its merge
group passes only after that PR has merged (stacked_base.py). In the checks of a
PR stacked on one that is only open, a growth also matches when it is exactly one
of the PR's own proposals plus the records accepted on the PRs below it (#1690).
"""

import argparse

# Load pinned AST dependencies before code_lines can re-exec for Pygments.
import importlib
import importlib.util
import json
import os
import subprocess
import sys
from collections import Counter
from collections.abc import Callable
from functools import cache, partial
from pathlib import Path
from typing import Any

import commit_cache
import stacked_base
from cleanup_contract import (
    ACCEPTED,
    MISSING,
    Below,
    context,
    default_event,
    pending_fails,
    records_below,
    review_state,
    run,
)

importlib.import_module("rust_syntax")

SPEC = importlib.util.spec_from_file_location(
    "port_metrics", Path(__file__).with_name("port-metrics.py")
)
assert SPEC and SPEC.loader
METRICS: Any = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(METRICS)


def increases(
    before: dict[str, dict[str, int]], after: dict[str, dict[str, int]]
) -> list[dict[str, Any]]:
    result = []
    for counter in sorted(before.keys() | after.keys()):
        old, new = before.get(counter, {}), after.get(counter, {})
        a, b = sum(old.values()), sum(new.values())
        if b > a:
            result.append(
                {
                    "counter": counter,
                    "old": a,
                    "new": b,
                    "added": {
                        key: value - old.get(key, 0)
                        for key, value in sorted(new.items())
                        if value > old.get(key, 0)
                    },
                }
            )
    return result


BOUND = ("counter", "added")


def proposed(growth: dict[str, Any], proposal: dict[str, Any]) -> bool:
    # "old" and "new" are the counter's totals, which other merges move.
    return proposal["kind"] == "growth" and all(
        proposal.get(key) == growth[key] for key in BOUND
    )


NONE_BELOW = Below([], [])


def above(
    delta: dict[str, Any], proposals: list[dict[str, Any]], below: Below
) -> list[dict[str, Any]]:
    """The change's own proposals that, added to every accepted record below it for
    the counter, are exactly the delta. The tree also holds the proposals of the PRs
    below that await their acceptance: those are not the change's own."""
    lower = [r for r in below.accepted if r["counter"] == delta["counter"]]
    if not lower:
        return []
    counts = sum((Counter(record["added"]) for record in lower), Counter())
    return [
        proposal
        for proposal in proposals
        if proposal["kind"] == "growth"
        and proposal["counter"] == delta["counter"]
        and proposal not in (*below.accepted, *below.pending)
        and counts + Counter(proposal["added"]) == Counter(delta["added"])
    ]


def read_below(base: str, head: str) -> Below:
    """The records of the open PRs that `head` holds; none where they cannot be
    read, so that the gate then asks for a record of the whole growth."""
    try:
        return records_below(base, stacked_base.open_below(METRICS.git, base, head))
    except (subprocess.CalledProcessError, OSError, ValueError) as error:
        print(f"records of the PRs below not read: {error}", file=sys.stderr)
        return NONE_BELOW


def unaccepted(
    growth: list[dict[str, Any]],
    contract: tuple[str, list[dict[str, Any]], list[str], str],
    event: str,
    below: Callable[[], Below] = lambda: NONE_BELOW,
) -> bool:
    """Report each delta; whether any fails on this event.

    `contract` is `cleanup_contract.context()`: author, proposals, comments, head.
    `below` reads the records of the open PRs the change stacks on.
    """
    author, proposals, comments, head = contract
    failed = False
    for delta in growth:
        counter = delta["counter"]
        matching = [proposal for proposal in proposals if proposed(delta, proposal)]
        if not matching:
            matching = above(delta, proposals, below())
        state, _ = review_state(matching, comments, author)
        if state == ACCEPTED:
            print(json.dumps({"accepted_at": head, "growth": delta}, sort_keys=True))
        elif state == MISSING:
            print(
                f"unreviewed growth: {counter} has no proposal in the cleanup records"
            )
            failed = True
        elif pending_fails(event):
            print(f"unreviewed growth: {counter} lacks its reviewer's acceptance")
            failed = True
        else:
            print(f"pending review: growth {counter} awaits its reviewer's acceptance")
    return failed


def steps(base: str, head: str, event: str) -> list[tuple[str, str]]:
    """The (before, after) pairs judged: one per first-parent commit of a push,
    else base and head."""
    if event != "push":
        return [(base, head)]
    listed = METRICS.git(
        "rev-list", "--first-parent", "--reverse", "--parents", f"{base}..{head}"
    )
    return [(shas[1], shas[0]) for shas in map(str.split, listed.splitlines())]


def measured(revision: str) -> dict[str, Any]:
    """What this gate reads from one commit's tree, parsed once per clone."""
    return commit_cache.result(
        revision,
        ("growth-ratchet.py", "port-metrics.py"),
        ("pygments", "tree-sitter", "tree-sitter-rust"),
        lambda commit: {
            "inventory": METRICS.growth_inventory(commit),
            "boundary": METRICS.boundary(commit),
        },
        str(METRICS.BASELINE),
    )


def report(before: dict[str, Any], after: dict[str, Any]) -> list[dict[str, Any]]:
    """Print one step's inventories and growth; return the growth."""
    growth = increases(before["inventory"], after["inventory"])
    print(
        json.dumps(
            {
                "metric_version": METRICS.METRIC_VERSION,
                "metric_scope": METRICS.METRIC_SCOPE,
                "base": before["inventory"],
                "head": after["inventory"],
                "historical_boundary": {
                    "base": before["boundary"],
                    "head": after["boundary"],
                },
                "growth": growth,
            },
            sort_keys=True,
            indent=2,
        )
    )
    return growth


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-ref", default="origin/rust-migration")
    parser.add_argument("--head", default="HEAD")
    parser.add_argument(
        "--event",
        default=default_event(),
        help="the CI event (default: GITHUB_EVENT_NAME, else pull_request);"
        " growth pending review fails only in merge_group",
    )
    args = parser.parse_args()
    # A merge group may not carry another PR's commits past that PR (#1367).
    grouped = os.getenv("GITHUB_EVENT_NAME") == "merge_group"
    lower = stacked_base.held(METRICS.git, args.head) if grouped else []
    args.base_ref = stacked_base.gate_base(
        args.base_ref, args.head, run=METRICS.git, announce=True
    )
    METRICS.keep_code_lines()
    # A push of N merges reads N + 1 inventories, not 2N.
    inventory = cache(measured)
    push = args.event == "push"
    failed = False
    for before, after in steps(args.base_ref, args.head, args.event):
        if push:
            print(f"step {before}..{after}")
        growth = report(inventory(before), inventory(after))
        if growth and unaccepted(
            growth,
            context(before, after if push else None),
            args.event,
            cache(partial(read_below, before, after)),
        ):
            failed = True
            if push:
                print(f"step {before}..{after} fails")
    if not failed:
        stacked_base.hold(METRICS.git, args.head, lower)
    return int(failed)


if __name__ == "__main__":
    run(main)
