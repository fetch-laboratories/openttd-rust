#!/usr/bin/env python3
"""Keep the lists that every window port edits in a shape that merges, and merge them.

Two ports that each add a row to one of these lists met there in most base updates
(#1699). So each import in the Rust files of `row_union.ROWS` is a line of its own, since
rustfmt fills the lines of a list in braces and moves every name behind a new one, and the
time of each scenario is a file of its own under migration/ci-scenario-seconds/.

Without an option this puts the lists of the checkout in that shape, however often it runs;
`tools/check-rust-workspace.py` and `tools/harness_inventory.py` refuse any other.

`--resolve` settles the conflicts that a `git merge` has left in these lists: it takes both
sides in that shape, so a branch from before the change needs nothing else, keeps each row
that a side added or left alone, and drops each that a side removed. It stages what it
settles. It leaves a file alone, and says so, where both sides changed one row or where code
conflicts. GitHub's merge reads no `merge=union`, so rows that two PRs put in one place
still conflict there.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections.abc import Collection
from pathlib import Path
from typing import Any

import row_union

ROOT = Path(__file__).resolve().parents[1]
RUST = tuple(path for path in row_union.ROWS if path.endswith(".rs"))
BUDGET = "migration/ci-scenario-seconds.json"
SECONDS = "migration/ci-scenario-seconds"
REMEDY = "run python3 tools/shared_lists.py"
OURS, THEIRS = 2, 3
Times = dict[str, float]


def git(root: Path, *arguments: str) -> str:
    return subprocess.run(
        ["git", *arguments], cwd=root, check=True, capture_output=True, text=True
    ).stdout


def shaped(text: str) -> str:
    """The Rust file with one import a line, as rustfmt orders them."""
    return subprocess.run(
        ["rustfmt", "--edition", "2024"],
        input=row_union.one_name_a_line(text),
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    ).stdout


def shape_errors(root: Path) -> list[str]:
    """The Rust lists in which an import holds several names."""
    found = []
    for path in RUST:
        if not (root / path).is_file():
            continue
        text = (root / path).read_text()
        try:
            # The order is rustfmt's to check.
            same = sorted(row_union.one_name_a_line(text).splitlines()) == sorted(
                text.splitlines()
            )
        except ValueError as error:
            found.append(f"{path}: {error}")
            continue
        if not same:
            found.append(f"{path}: an import names several items; {REMEDY}")
    return found


def scenario_times(root: Path) -> Times:
    """The seconds of each scenario, by its name."""
    files = sorted((root / SECONDS).glob("*.json"))
    return {file.stem: json.loads(file.read_text()) for file in files}


def write_time(root: Path, name: str, seconds: float) -> None:
    (root / SECONDS).mkdir(parents=True, exist_ok=True)
    (root / SECONDS / f"{name}.json").write_text(f"{json.dumps(seconds)}\n")


def write_budget(root: Path, budget: dict[str, Any]) -> None:
    (root / BUDGET).write_text(json.dumps(budget, indent=2) + "\n")


def reshape(root: Path, but: Collection[str] = ()) -> list[str]:
    """Put the lists in their shape, but for the files named; returns the files changed."""
    changed = []
    for path in RUST:
        if path in but or not (root / path).is_file():
            continue
        text = (root / path).read_text()
        if (new := shaped(text)) != text:
            (root / path).write_text(new)
            changed.append(path)
    if BUDGET not in but and (root / BUDGET).is_file():
        budget = json.loads((root / BUDGET).read_text())
        if "seconds" in budget:
            for name, seconds in budget.pop("seconds").items():
                write_time(root, name, seconds)
            write_budget(root, budget)
            changed += [BUDGET, SECONDS]
    return changed


def resolved_list(path: str, texts: list[str]) -> str:
    """The merge of ours, the start of both and theirs."""
    in_shape = shaped if path in RUST else str
    ours, start, theirs = map(in_shape, texts)
    left = row_union.conflicted(ours, start, theirs).splitlines()
    forms = row_union.ROWS[path]
    out: list[str] = []
    for before, parts in row_union.sections(left):
        out += before
        if parts:
            if before and row_union.owns_next(before[-1]):
                raise ValueError(f"a conflict under {before[-1].strip()}")
            rows = row_union.merged(*(row_union.rows(part, forms) for part in parts))
            out += [line for key in sorted(rows) for line in rows[key]]
    result = in_shape("\n".join(out) + "\n")
    if not row_union.merges_items(path, [ours, start, theirs, result]):
        raise ValueError(
            "both sides changed an import or its attributes, not in one place"
        )
    return result


def resolve_times(root: Path, texts: list[str]) -> None:
    """Move the times that this branch still has in one file, or changed there."""
    ours, start, theirs = map(json.loads, texts)
    mine, before = ours.pop("seconds", {}), start.pop("seconds", {})
    if "seconds" in theirs or not mine:
        raise ValueError("both sides changed the budget or its measurement")
    budget = row_union.merged(ours, start, theirs)
    now = scenario_times(root)
    times = row_union.merged(mine, before, now)
    for name in now.keys() - times.keys():
        (root / SECONDS / f"{name}.json").unlink()
    for name, seconds in times.items():
        if now.get(name) != seconds:
            write_time(root, name, seconds)
    write_budget(root, budget)


def resolve(root: Path) -> int:
    """Settle the conflicts of the merge under way in the lists."""
    stages: dict[str, dict[int, str]] = {}
    for entry in git(root, "ls-files", "-u", "-z").split("\0"):
        if entry:
            facts, path = entry.split("\t")
            _, blob, stage = facts.split()
            stages.setdefault(path, {})[int(stage)] = blob
    failed = 0
    for path in (*row_union.ROWS, BUDGET):
        if path not in stages:
            continue
        try:
            if len(stages[path]) != 3:
                raise ValueError("a side added or deleted the file")
            texts = [
                git(root, "cat-file", "blob", stages[path][stage])
                for stage in (OURS, 1, THEIRS)
            ]
            if path == BUDGET:
                resolve_times(root, texts)
                git(root, "add", "-A", "--", SECONDS)
            else:
                (root / path).write_text(resolved_list(path, texts))
        except (ValueError, subprocess.CalledProcessError) as error:
            print(f"left for you: {path}: {error}")
            failed += 1
            continue
        git(root, "add", "--", path)
        print(f"resolved: {path}")
    # Git merges a list without a conflict where only one side touched a place.
    for path in reshape(root, stages.keys()):
        git(root, "add", "-A", "--", path)
        print(f"put in shape: {path}")
    others = sorted(stages.keys() - {*row_union.ROWS, BUDGET})
    for path in others:
        print(f"not one of the lists: {path}")
    return int(bool(failed or others))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--resolve",
        action="store_true",
        help="settle the conflicts of the merge under way in these lists; exit 1 while"
        " conflicts are left",
    )
    args = parser.parse_args()
    if args.resolve:
        return resolve(ROOT)
    reshape(ROOT)
    return 0


if __name__ == "__main__":
    sys.exit(main())
