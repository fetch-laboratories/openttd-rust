#!/usr/bin/env python3
"""Guard comparison case counts, savegame MASKS, unread scenario keys and CI's time.

migration/harness-inventory.json records active comparison drivers' case lines
and savegame MASKS. Against --base-ref, MASKS gains no entry (shrinking is
allowed). Deleting or refactoring scenarios and tests needs no replacement
contract. A scenario key that no tool reads fails. So does a default scenario
without a time in migration/ci-scenario-seconds.json, and an inventory whose times
add up to more than the budget there: a new scenario replaces something
(docs/porting.md#evidence).
"""

import argparse
import ast
import dataclasses
import json
import math
import os
import re
import subprocess
from collections.abc import Iterable, Mapping
from pathlib import Path
from typing import Any, TypedDict

import stacked_base
import vcs

ROOT = Path(__file__).resolve().parents[1]
INVENTORY = "migration/harness-inventory.json"
TIMINGS = "migration/ci-scenario-seconds.json"
COUNT = re.compile(r"\b\d+\b")
BUDGET_APPROVAL = re.compile(r"```budget-approval\s*\n(.*?)\n```", re.S)
TRUSTED_ASSOCIATIONS = frozenset({"OWNER", "MEMBER", "COLLABORATOR"})


class Inventory(TypedDict):
    comparisons: dict[str, list[str]]
    masks: list[str]


@dataclasses.dataclass(frozen=True)
class BudgetRaise:
    """Budget-raise metadata (`budget_raise` JSON value and root authorization state)."""

    record: object = None
    authorized: bool | None = None


@dataclasses.dataclass(frozen=True)
class AuthoredText:
    """A GitHub PR body, comment or review paired with its author association."""

    body: str
    author_association: str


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


def _positive_float(value: object) -> float | None:
    """Return `float(value)` when `value` is a finite positive number (not bool)."""
    if (
        isinstance(value, (int, float))
        and not isinstance(value, bool)
        and math.isfinite(value)
        and value > 0
    ):
        return float(value)
    return None


def _budget_raise_valid(budget_raise: object, base_limit: float, limit: float) -> bool:
    """Whether `budget_raise` records this exact `base_limit -> limit` raise and its reason."""
    if not isinstance(budget_raise, Mapping):
        return False
    reason = budget_raise.get("reason")
    return (
        _positive_float(budget_raise.get("from")) == base_limit
        and _positive_float(budget_raise.get("to")) == limit
        and isinstance(reason, str)
        and bool(reason.strip())
    )


def _is_trusted_root_attribution(item: AuthoredText) -> bool:
    """Whether `item` comes from a trusted project GitHub identity attributed solely to `/root`."""
    if item.author_association not in TRUSTED_ASSOCIATIONS:
        return False
    import cleanup_contract
    import review_report

    own = review_report.own_text(item.body)
    attributions = cleanup_contract.ATTRIBUTION.findall(own)
    return len(attributions) == 1 and attributions[0][0] == "/root"


def root_authorized_budget_raise(
    pr_body: AuthoredText,
    comments: Iterable[AuthoredText],
    base_limit: float,
    limit: float,
    expected_reason: str,
) -> bool:
    """Whether root authorized raising the scenario budget from `base_limit` to `limit`
    for `expected_reason`: either the PR itself is authored by a trusted project identity
    attributed solely to `/root`, or a comment from a trusted project identity attributed
    solely to `/root` holds a fenced `budget-approval` JSON block matching
    `{from, to, reason}`."""
    expected = expected_reason.strip()
    if not expected:
        return False
    if _is_trusted_root_attribution(pr_body):
        return True
    import review_report

    for item in comments:
        if not _is_trusted_root_attribution(item):
            continue
        unquoted = review_report.QUOTED.sub("", item.body)
        for block in BUDGET_APPROVAL.findall(unquoted):
            try:
                entry = json.loads(block)
            except json.JSONDecodeError:
                continue
            reason = entry.get("reason") if isinstance(entry, dict) else None
            if (
                isinstance(entry, dict)
                and _positive_float(entry.get("from")) == base_limit
                and _positive_float(entry.get("to")) == limit
                and isinstance(reason, str)
                and reason.strip() == expected
            ):
                return True
    return False


def budget_errors(
    names: Iterable[str],
    seconds: Mapping[str, object],
    budget: object,
    base_budget: object = None,
    *,
    raise_info: BudgetRaise | None = None,
) -> list[str]:
    """Every default scenario has a valid positive time, none is left over,
    the total fits `budget`, and any raise over `base_budget` carries a valid
    `budget_raise` record authorized by `/root`."""
    expected = set(names)
    found = [f"no time for scenario {n} in {TIMINGS}" for n in expected - set(seconds)]
    found += [
        f"time for no scenario: {n} in {TIMINGS}" for n in set(seconds) - expected
    ]
    parsed: list[float] = []
    for name, value in seconds.items():
        if (number := _positive_float(value)) is None:
            found.append(
                f"invalid time for scenario {name} in {TIMINGS}: {value!r} "
                "(must be a finite number > 0)"
            )
        else:
            parsed.append(number)
    limit = _positive_float(budget)
    if limit is None:
        found.append(
            f"invalid budget in {TIMINGS}: {budget!r} (must be a finite number > 0)"
        )
    elif len(parsed) == len(seconds):
        total = sum(parsed)
        if total > limit:
            found.append(
                f"scenarios take {total:.0f} s of a budget of {limit:.0f} s; take out what "
                "the new ones replace"
            )
    base_limit = _positive_float(base_budget) if base_budget is not None else None
    if limit is not None and base_limit is not None and limit > base_limit:
        info = raise_info or BudgetRaise()
        if not _budget_raise_valid(info.record, base_limit, limit):
            found.append(
                f"budget raised in {TIMINGS}: {limit:g} s > base "
                f"{base_limit:g} s without a matching budget_raise "
                "({from, to, reason}) naming what the time buys "
                "(docs/porting.md#evidence)"
            )
        elif info.authorized is False:
            found.append(
                f"budget raised in {TIMINGS}: {limit:g} s > base "
                f"{base_limit:g} s lacks root authorization (open as Agent: /root "
                "or post a /root budget-approval comment; docs/porting.md#evidence)"
            )
    return sorted(found)


def _in_ci_authorization_context() -> bool:
    return bool(os.getenv("GITHUB_ACTIONS")) or os.getenv("GITHUB_EVENT_NAME") in (
        "pull_request",
        "merge_group",
        "push",
        "workflow_dispatch",
    )


def _resolve_pull_target(head: str) -> tuple[str, int | str | None, str]:
    """Resolve `(repository, pr_number, expected_head)` for commit `head`."""
    import cleanup_contract

    event = (
        json.loads(Path(path).read_text())
        if (path := os.getenv("GITHUB_EVENT_PATH"))
        else {}
    )
    pull = event.get("pull_request", {})
    candidates: list[tuple[str, Any]] = [(head, lambda _: True)]
    if pull:
        head = pull["head"]["sha"]
    elif len(git("rev-list", "--parents", "-n", "1", head).split()) == 3:
        merge = head
        second = git("rev-parse", f"{merge}^2").strip()
        candidates += [
            (
                second,
                lambda found: (
                    found["state"] == "open" or found.get("merge_commit_sha") == merge
                ),
            ),
            (
                git("rev-parse", f"{merge}^1").strip(),
                lambda found: found["state"] == "open",
            ),
        ]
        head = second
    repository = (
        os.getenv("GITHUB_REPOSITORY")
        or json.loads(vcs.gh("repo", "view", "--json", "nameWithOwner"))[
            "nameWithOwner"
        ]
    )
    number = pull.get("number") or (event.get("inputs") or {}).get("pr")
    if not number:
        for sha, accepts in candidates:
            pulls = [
                found
                for found in cleanup_contract.commit_pulls(repository, sha)
                if accepts(found)
            ]
            if candidate := cleanup_contract.associated_pull(pulls, sha):
                number = candidate["number"]
                head = candidate["head"]["sha"]
                break
    return repository, number, head


def pull_budget_discussion(
    head: str,
) -> tuple[AuthoredText | None, list[AuthoredText], str]:
    """Fetch PR body and discussion comments with GitHub `author_association`."""
    import cleanup_contract

    repository, number, expected_head = _resolve_pull_target(head)
    if not number:
        return None, [], expected_head
    prefix = f"repos/{repository}"
    current = json.loads(vcs.gh("api", f"{prefix}/pulls/{number}"))
    if current["head"]["sha"] != expected_head:
        raise cleanup_contract.ContractError(
            "PR head changed since the captured checkout"
        )
    pr_body = AuthoredText(
        current.get("body") or "", current.get("author_association") or ""
    )
    comments: list[AuthoredText] = []
    for endpoint in (f"issues/{number}/comments", f"pulls/{number}/reviews"):
        pages = json.loads(
            vcs.gh("api", "--paginate", "--slurp", f"{prefix}/{endpoint}")
        )
        comments.extend(
            AuthoredText(row.get("body") or "", row.get("author_association") or "")
            for page in pages
            for row in page
        )
    return pr_body, comments, expected_head


def verify_budget_raise_authorization(
    base_limit: float,
    limit: float,
    expected_reason: str,
    revision: str | None = None,
) -> tuple[bool | None, str]:
    """Verify via GitHub PR discussion whether a trusted `/root` identity authorized
    `base_limit -> limit` for `expected_reason`.

    Returns `(True, note)` when authorized, `(False, note)` when unauthorized or
    unverifiable in CI, and `(None, note)` locally before a PR exists."""
    import cleanup_contract

    head = git("rev-parse", revision or "HEAD").strip()
    in_ci = _in_ci_authorization_context()
    try:
        pr_body, comments, _ = pull_budget_discussion(head)
    except (
        subprocess.CalledProcessError,
        OSError,
        cleanup_contract.ContractError,
    ) as error:
        if in_ci:
            return False, f"cannot verify root budget authorization ({error})"
        return (
            None,
            f"pending root authorization (PR discussion unreadable locally: {error})",
        )
    if pr_body is None:
        if in_ci:
            return False, "no pull request found to verify root budget authorization"
        return (
            None,
            f"pending root authorization: budget raise {base_limit:g} s -> {limit:g} s "
            "awaits a trusted /root PR or /root budget-approval comment",
        )
    if root_authorized_budget_raise(
        pr_body, comments, base_limit, limit, expected_reason
    ):
        return (
            True,
            f"budget raise {base_limit:g} s -> {limit:g} s authorized by /root",
        )
    return False, ""


def _timings_at(revision: str) -> dict[str, Any] | None:
    if not git("ls-tree", "--name-only", revision, TIMINGS).strip():
        return None
    return json.loads(git("show", f"{revision}:{TIMINGS}"))


def _push_budget_raise_errors(base_ref: str) -> list[str]:
    """On a push carrying merges, verify each first-parent commit that raised `budget`."""
    found: list[str] = []
    listed = git(
        "rev-list", "--first-parent", "--reverse", "--parents", f"{base_ref}..HEAD"
    )
    for line in listed.splitlines():
        shas = line.split()
        if len(shas) < 2:
            continue
        after, before = shas[0], shas[1]
        old_data, new_data = _timings_at(before), _timings_at(after)
        if old_data is None or new_data is None:
            continue
        old_limit = _positive_float(old_data.get("budget"))
        new_limit = _positive_float(new_data.get("budget"))
        if old_limit is None or new_limit is None or new_limit <= old_limit:
            continue
        budget_raise = new_data.get("budget_raise")
        authorized: bool | None = None
        if _budget_raise_valid(budget_raise, old_limit, new_limit):
            assert isinstance(budget_raise, Mapping)
            authorized, note = verify_budget_raise_authorization(
                old_limit, new_limit, str(budget_raise["reason"]), after
            )
            if note:
                print(note)
        step_errors = budget_errors(
            (),
            {},
            new_limit,
            base_budget=old_limit,
            raise_info=BudgetRaise(budget_raise, authorized),
        )
        found += [f"commit {after[:10]}: {err}" for err in step_errors]
    return found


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

    timings = json.loads((ROOT / TIMINGS).read_text())
    scenario_names = [scenario["name"] for scenario in core.scenario_list(False)]
    if os.getenv("GITHUB_EVENT_NAME") == "push":
        found += budget_errors(scenario_names, timings["seconds"], timings["budget"])
        found += _push_budget_raise_errors(args.base_ref)
    else:
        base_timings = _timings_at(args.base_ref)
        base_budget = base_timings["budget"] if base_timings is not None else None
        limit = _positive_float(timings["budget"])
        base_limit = _positive_float(base_budget) if base_budget is not None else None
        budget_raise = timings.get("budget_raise")
        authorized: bool | None = None
        if (
            limit is not None
            and base_limit is not None
            and limit > base_limit
            and _budget_raise_valid(budget_raise, base_limit, limit)
        ):
            assert isinstance(budget_raise, Mapping)
            authorized, note = verify_budget_raise_authorization(
                base_limit, limit, str(budget_raise["reason"])
            )
            if note:
                print(note)
        found += budget_errors(
            scenario_names,
            timings["seconds"],
            timings["budget"],
            base_budget=base_budget,
            raise_info=BudgetRaise(budget_raise, authorized),
        )
    for line in found:
        print(f"error: {line}")
    print(
        f"Harness inventory: {len(tree['comparisons'])} comparisons, {len(tree['masks'])} masks; {len(found)} errors"
    )
    return int(bool(found))


if __name__ == "__main__":
    raise SystemExit(main())
