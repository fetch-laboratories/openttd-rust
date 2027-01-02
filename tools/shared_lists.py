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
DEBT = ("migration/clippy-debt.json", "migration/ruff-debt.json")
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


def _ordered_keys(
    spec: row_union.ListSpec,
    merged_map: dict[str, row_union.Row],
    ours_rows: dict[str, row_union.Row],
    theirs_rows: dict[str, row_union.Row],
) -> list[str]:
    if spec.sorted_output:
        return sorted(merged_map)
    seen: list[str] = [k for k in ours_rows if k in merged_map]
    seen.extend(k for k in theirs_rows if k in merged_map and k not in ours_rows)
    return seen


def resolved_list(path: str, texts: list[str]) -> str:
    """The merge of ours, the start of both and theirs."""
    spec = row_union.spec_for(path)
    if spec is None:
        raise ValueError("not a known row list")
    in_shape = shaped if path in RUST else str
    ours, start, theirs = map(in_shape, texts)
    left = row_union.conflicted(ours, start, theirs).splitlines()
    out: list[str] = []
    for before, parts in row_union.sections(left):
        out += before
        if parts:
            if before and row_union.owns_next(
                before[-1],
                line_based=spec.line_based,
                python_fields=spec.python_fields,
            ):
                raise ValueError(f"a conflict under {before[-1].strip()}")
            parsed = [
                row_union.rows(
                    part,
                    spec.forms,
                    line_based=spec.line_based,
                    allow_blank=spec.allow_blank,
                    python_fields=spec.python_fields,
                )
                for part in parts
            ]
            both = row_union.merged(*parsed)
            keys = _ordered_keys(spec, both, parsed[0], parsed[2])
            out += [line for key in keys for line in both[key]]
    result = in_shape("\n".join(out) + "\n")
    if not row_union.merges_items(path, [ours, start, theirs, result]):
        raise ValueError(
            "both sides changed an import or its attributes, not in one place"
        )
    return result


def dump_debt(data: dict[str, Any]) -> str:
    """Format debt JSON identically to tools/lint-ratchet.py."""
    entries = []
    for key in sorted(data):
        value = data[key]
        if key == "sites" and isinstance(value, dict) and value:
            rows = ",\n".join(
                f"    {json.dumps(site)}: {json.dumps(value[site], sort_keys=True)}"
                for site in sorted(value)
            )
            entries.append(f'  "sites": {{\n{rows}\n  }}')
        else:
            entries.append(f"  {json.dumps(key)}: {json.dumps(value, sort_keys=True)}")
    return "{\n" + ",\n".join(entries) + "\n}\n" if entries else "{}\n"


def _debt_exceeds(values: list[int], allowed: list[int]) -> bool:
    """Same descending order check as `baseline_ratchet.exceeds`."""
    values, allowed = sorted(values, reverse=True), sorted(allowed, reverse=True)
    return len(values) > len(allowed) or any(
        value > limit for value, limit in zip(values, allowed, strict=False)
    )


def _merge_debt_site(
    key: str,
    mine: list[int] | None,
    before: list[int] | None,
    other: list[int] | None,
) -> list[int] | None:
    if mine == before:
        return other
    if other == before or mine == other:
        return mine
    if (
        before is not None
        and (mine is None or not _debt_exceeds(mine, before))
        and (other is None or not _debt_exceeds(other, before))
    ):
        if mine is None or other is None:
            return None
        if not _debt_exceeds(mine, other):
            return mine
        if not _debt_exceeds(other, mine):
            return other
    raise ValueError(f"both sides changed {key}")


def resolve_debt(texts: list[str]) -> str:
    """3-way merge of a Clippy/Ruff debt JSON's `sites` map, keeping base metadata.
    Where both sides strictly shrank or removed the same site, keep the tighter
    allowance; any growth or incomparable change is left for `lint-ratchet.py --write`."""
    ours, start, theirs = map(json.loads, texts)
    if ours.get("schema") != theirs.get("schema"):
        raise ValueError("debt JSON schema changed")
    mine_s, before_s, other_s = ours["sites"], start["sites"], theirs["sites"]
    sites: dict[str, list[int]] = {}
    for key in mine_s | before_s | other_s:
        kept = _merge_debt_site(
            key, mine_s.get(key), before_s.get(key), other_s.get(key)
        )
        if kept is not None:
            sites[key] = kept
    return dump_debt({**theirs, "sites": sites})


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


def _known_list(path: str) -> bool:
    return path == BUDGET or path in DEBT or row_union.spec_for(path) is not None


def _resolve_one(root: Path, path: str, stages: dict[int, str]) -> None:
    if len(stages) != 3:
        raise ValueError("a side added or deleted the file")
    texts = [
        git(root, "cat-file", "blob", stages[stage]) for stage in (OURS, 1, THEIRS)
    ]
    if path == BUDGET:
        resolve_times(root, texts)
        git(root, "add", "-A", "--", SECONDS)
    elif path in DEBT:
        (root / path).write_text(resolve_debt(texts))
    else:
        (root / path).write_text(resolved_list(path, texts))


def resolve(root: Path) -> int:
    """Settle the conflicts of the merge under way in the lists."""
    stages: dict[str, dict[int, str]] = {}
    for entry in git(root, "ls-files", "-u", "-z").split("\0"):
        if entry:
            facts, path = entry.split("\t")
            _, blob, stage = facts.split()
            stages.setdefault(path, {})[int(stage)] = blob
    known = sorted(path for path in stages if _known_list(path))
    failed = 0
    for path in known:
        try:
            _resolve_one(root, path, stages[path])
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
    others = sorted(path for path in stages if not _known_list(path))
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
