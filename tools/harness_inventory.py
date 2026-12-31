#!/usr/bin/env python3
"""Guard comparison case counts, savegame MASKS, unread scenario keys and CI's time.

migration/harness-inventory.json records active comparison drivers' case lines
and savegame MASKS. Against --base-ref, MASKS gains no entry (shrinking is
allowed). Deleting or refactoring scenarios and tests needs no replacement
contract. A scenario key that no tool reads fails. So does a default scenario
without a positive finite time under migration/ci-scenario-seconds/, and an
inventory whose times add up to more than the budget in
migration/ci-scenario-seconds.json (docs/porting.md#evidence).
"""

import argparse
import ast
import dataclasses
import json
import math
import re
from collections.abc import Iterable, Mapping
from pathlib import Path
from typing import TypedDict

import shared_lists
import stacked_base
import vcs

ROOT = Path(__file__).resolve().parents[1]
INVENTORY = "migration/harness-inventory.json"
COUNT = re.compile(r"\b\d+\b")


class Inventory(TypedDict):
    comparisons: dict[str, list[str]]
    masks: list[str]


def discover() -> list[Path]:
    return [
        tool for tool in sorted(ROOT.glob("tools/*-comparison.py")) if tool.is_file()
    ]


def counts(line: str) -> list[int]:
    return [int(number) for number in COUNT.findall(line)]


def case_errors(
    recorded: Mapping[str, list[str]], printed: Mapping[str, list[str]]
) -> list[str]:
    """Each run driver prints a nonzero inventory with no recorded line shrinking."""
    errors = []
    for driver, lines in sorted(printed.items()):
        if not lines:
            errors.append(f"{driver}: no case inventory")
        errors += [
            f"{driver}: zero count: {line}" for line in lines if 0 in counts(line)
        ]
        now = {COUNT.sub("#", line): counts(line) for line in lines}
        for line in recorded.get(driver, []):
            found = now.get(COUNT.sub("#", line))
            if found is None or any(
                a < b for a, b in zip(found, counts(line), strict=True)
            ):
                errors.append(f"{driver}: fewer cases than recorded: {line}")
    return errors


def scenario_keys(scenario: object) -> list[str]:
    if isinstance(scenario, Mapping):
        return [str(key) for key in scenario]
    if not dataclasses.is_dataclass(scenario):
        raise TypeError(f"untyped scenario record: {scenario!r}")
    return [field.name for field in dataclasses.fields(scenario)]


def unread_keys(scenarios: Iterable[object], sources: Iterable[Path]) -> list[str]:
    """Keys whose only spelling in the tools is a dictionary-literal key."""
    used = set()
    for path in sources:
        tree = ast.parse(path.read_text(), str(path))
        written = {
            id(key)
            for node in ast.walk(tree)
            if isinstance(node, ast.Dict)
            for key in node.keys
        }
        for node in ast.walk(tree):
            if isinstance(node, ast.Attribute):
                used.add(node.attr)
            elif isinstance(node, ast.Constant) and id(node) not in written:
                used.add(node.value)
    return sorted(
        {key for scenario in scenarios for key in scenario_keys(scenario)} - used
    )


def tree_inventory() -> tuple[Inventory, list[str]]:
    """The tree's active comparisons and MASKS, plus unread scenario keys."""
    from simulation import core

    soak = core.scenario_list(True)
    sources = [
        path
        for path in [*ROOT.glob("tools/*.py"), *ROOT.glob("tools/simulation/*.py")]
        if not path.name.startswith("test-") and path.name != Path(__file__).name
    ]
    inventory = Inventory(
        comparisons={tool.name: [] for tool in discover()},
        masks=sorted(":".join(key) for key in core.MASKS),
    )
    return inventory, unread_keys(soak, sources)


def errors(tree: Inventory, recorded: Inventory, base: Inventory) -> list[str]:
    found = []
    for name in sorted(set(recorded["masks"]) ^ set(tree["masks"])):
        where = "tree" if name in tree["masks"] else "inventory"
        found.append(f"masks {name} only in the {where}; update {INVENTORY}")
    if set(recorded["comparisons"]) != set(tree["comparisons"]):
        found.append(f"comparison drivers differ from {INVENTORY}")
    found += case_errors({}, recorded["comparisons"])
    found += [
        f"mask added or widened: {m}" for m in set(tree["masks"]) - set(base["masks"])
    ]
    return found


def valid_positive(value: object) -> bool:
    return (
        isinstance(value, int | float)
        and not isinstance(value, bool)
        and math.isfinite(value)
        and value > 0
    )


def budget_errors(
    names: Iterable[str], seconds: Mapping[str, float], budget: float
) -> list[str]:
    """Every default scenario has a positive finite time, none is left over, and all fit."""
    expected = set(names)
    found = [
        f"no time for scenario {n} in {shared_lists.SECONDS}"
        for n in expected - set(seconds)
    ]
    found += [
        f"time for no scenario: {n} in {shared_lists.SECONDS}"
        for n in set(seconds) - expected
    ]
    bad_times = [
        f"invalid time for scenario {n} ({v!r}) in {shared_lists.SECONDS}"
        for n, v in seconds.items()
        if not valid_positive(v)
    ]
    found += bad_times
    if not valid_positive(budget):
        found.append(f"invalid budget {budget!r} in {shared_lists.BUDGET}")
    elif not bad_times:
        total = sum(seconds.values())
        if total > budget:
            found.append(f"scenarios take {total:.0f} s of a budget of {budget:.0f} s")
    return sorted(found)


def load(text: str) -> Inventory:
    raw = json.loads(text)
    return Inventory(
        comparisons=dict(raw.get("comparisons", {})),
        masks=list(raw.get("masks", [])),
    )


def write(inventory: Inventory) -> None:
    (ROOT / INVENTORY).write_text(json.dumps(inventory, indent=1) + "\n")


def git(*args: str) -> str:
    return vcs.git(*args, cwd=ROOT)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-ref", default="origin/rust-migration")
    parser.add_argument(
        "--write",
        action="store_true",
        help="update recorded MASKS and active comparison drivers",
    )
    args = parser.parse_args()
    args.base_ref = stacked_base.gate_base(args.base_ref, run=git, announce=True)
    tree, unread = tree_inventory()
    recorded = load((ROOT / INVENTORY).read_text())
    if args.write:
        tree["comparisons"] = {
            driver: recorded["comparisons"].get(driver, [])
            for driver in sorted(tree["comparisons"])
        }
        write(tree)
        return 0
    tracked = git("ls-tree", "--name-only", args.base_ref, INVENTORY).strip()
    base = load(git("show", f"{args.base_ref}:{INVENTORY}")) if tracked else recorded
    found = errors(tree, recorded, base)
    found += [f"scenario key read by no tool: {key}" for key in unread]
    from simulation import core

    budget = json.loads((ROOT / shared_lists.BUDGET).read_text())
    if "seconds" in budget:
        found.append(f"scenario times in {shared_lists.BUDGET}; {shared_lists.REMEDY}")
    found += budget_errors(
        [scenario["name"] for scenario in core.scenario_list(False)],
        shared_lists.scenario_times(ROOT),
        budget["budget"],
    )
    for line in found:
        print(f"error: {line}")
    print(
        f"Harness inventory: {len(tree['comparisons'])} comparisons, {len(tree['masks'])} masks; {len(found)} errors"
    )
    return int(bool(found))


if __name__ == "__main__":
    raise SystemExit(main())
