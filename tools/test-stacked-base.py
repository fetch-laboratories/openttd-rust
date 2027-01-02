#!/usr/bin/env python3
"""Stacked PRs in scratch repositories: their gates' base and their merge groups (#1367)."""

import contextlib
import importlib.util
import io
import json
import os
import subprocess
import tempfile
import unittest
from collections.abc import Callable, Generator
from functools import partial
from pathlib import Path
from unittest.mock import patch

import ci
import cleanup_contract
import stacked_base
import vcs
from stacked_base import Pull

SPEC = importlib.util.spec_from_file_location(
    "growth_ratchet", Path(__file__).with_name("growth-ratchet.py")
)
assert SPEC and SPEC.loader
GROWTH = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GROWTH)

# Quick runs this file in every event; each case states its own.
for variable in ("GITHUB_EVENT_NAME", "GITHUB_EVENT_PATH"):
    os.environ.pop(variable, None)

TIP = "refs/heads/rust-migration"


class Stack(unittest.TestCase):
    """A remote with `rust-migration`, and a clone that builds PRs and groups."""

    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name) / "clone"
        self.remote = Path(directory.name) / "remote"
        vcs.git("init", "-q", "--bare", str(self.remote), cwd=Path(directory.name))
        vcs.git("init", "-q", str(self.root), cwd=Path(directory.name))
        self.git("config", "user.name", "test")
        self.git("config", "user.email", "test@example.invalid")
        self.git("remote", "add", "origin", str(self.remote))
        self.base = self.commit("base")
        self.push(self.base, TIP)

    def git(self, *arguments: str) -> str:
        return vcs.git(*arguments, cwd=self.root)

    def commit(self, path: str, parent: str = "", text: str = "") -> str:
        """A commit on `parent` that writes `path`."""
        if parent:
            self.git("checkout", "-q", "--detach", parent)
        (self.root / path).parent.mkdir(parents=True, exist_ok=True)
        (self.root / path).write_text(text or path)
        self.git("add", ".")
        self.git("commit", "-qm", f"Add: {path}")
        return self.git("rev-parse", "HEAD").strip()

    def merge(self, first: str, second: str) -> str:
        self.git("checkout", "-q", "--detach", first)
        self.git("merge", "-q", "--no-ff", "-m", "Update: merge", second)
        return self.git("rev-parse", "HEAD").strip()

    def push(self, commit: str, ref: str) -> None:
        self.git("push", "-qf", "origin", f"{commit}:{ref}")

    def pull(self, number: int, head: str) -> Pull:
        self.push(head, f"refs/pull/{number}/head")
        return Pull(number, head, f"t3/{number}")

    def queue(self, number: int, parent: str, head: str) -> str:
        """The PR's group commit on `parent`, with its queue branch."""
        group = self.merge(parent, head)
        self.push(group, f"{stacked_base.QUEUE}pr-{number}-{parent}")
        return group

    def leave(self, number: int, parent: str) -> None:
        self.git("push", "-q", "origin", f":{stacked_base.QUEUE}pr-{number}-{parent}")

    # The PRs `gh` says are open, or None where it fails.
    opened: tuple[int, ...] | None = ()

    def gh(self, *arguments: str) -> str:
        if self.opened is None:
            raise subprocess.CalledProcessError(1, "gh")
        number = int(arguments[-1].rsplit("/", 1)[1])
        return json.dumps({"state": "open" if number in self.opened else "closed"})

    def gate_base(self, head: str, base: str = "", **options: bool) -> str:
        with (
            contextlib.redirect_stderr(io.StringIO()) as printed,
            patch.object(vcs, "gh", self.gh),
        ):
            found = stacked_base.gate_base(
                base or self.base, head, run=self.git, **options
            )
        self.printed = printed.getvalue()
        return found

    def files(self, commit: str) -> list[str]:
        return self.git("ls-tree", "--name-only", commit).split()

    @contextlib.contextmanager
    def event(self, name: str, payload: object) -> Generator[None]:
        path = self.root.parent / "event.json"
        path.write_text(json.dumps(payload))
        values = {
            "GITHUB_EVENT_NAME": name,
            "GITHUB_EVENT_PATH": str(path),
            "GITHUB_REPOSITORY": "example/fork",
        }
        with patch.dict(os.environ, values):
            yield


class GateBaseTests(Stack):
    def test_a_queued_lower_pr_is_the_base_and_an_unqueued_one_is_not(self) -> None:
        lower = self.commit("lower", self.base)
        upper = self.commit("upper", self.merge(self.commit("own", self.base), lower))
        self.pull(1, lower)
        self.pull(2, upper)
        self.assertEqual(self.gate_base(upper), self.base)
        self.queue(1, self.base, lower)
        self.assertEqual(self.gate_base(upper), lower)
        self.assertEqual(self.gate_base(upper, lower), lower)
        self.leave(1, self.base)
        self.assertEqual(self.gate_base(upper), self.base)

    def test_a_local_gate_takes_an_open_lower_pr_and_the_others_do_not(self) -> None:
        lower = self.commit("lower", self.base)
        abandoned = self.commit("abandoned", lower)
        upper = self.commit("upper", abandoned)
        self.git("checkout", "-qB", "work", upper)
        self.pull(1, lower)
        self.pull(2, abandoned)
        self.pull(3, upper)
        # A closed PR's commits, here #2's, stay this change's.
        self.opened = (1, 3)
        self.assertEqual(self.gate_base("HEAD"), lower)
        self.assertEqual(self.gate_base("HEAD", queued_only=True), self.base)
        with self.event("pull_request", {"number": 3}):
            self.assertEqual(self.gate_base("HEAD"), self.base)
        self.opened = None
        self.assertEqual(self.gate_base("HEAD"), self.base)
        self.assertIn("not read", self.printed)
        # Without a branch name nothing tells the change's own PR from a lower one.
        self.opened = (1, 3)
        self.git("checkout", "-q", "--detach")
        self.assertEqual(self.gate_base("HEAD"), self.base)

    def test_a_window_of_the_protected_branch_keeps_its_base(self) -> None:
        lower = self.commit("lower", self.base)
        tip = self.merge(self.base, lower)
        self.pull(1, lower)
        self.push(tip, TIP)
        self.assertEqual(self.gate_base(tip), self.base)
        self.assertEqual(self.gate_base(self.commit("own", tip)), tip)

    def test_an_unrelated_queued_pr_or_the_pr_itself_changes_nothing(self) -> None:
        own, other = self.commit("own", self.base), self.commit("other", self.base)
        self.pull(1, own)
        self.pull(2, other)
        self.queue(2, self.queue(1, self.base, own), other)
        self.assertEqual(self.gate_base(own), self.base)
        # A pushed head below unpushed work is the PR's own, by its branch or number.
        later = self.commit("later", own)
        self.git("checkout", "-qB", "work", later)
        self.push(own, "refs/heads/work")
        self.assertEqual(self.gate_base("HEAD"), self.base)
        self.git("push", "-q", "origin", ":refs/heads/work")
        with self.event("pull_request", {"number": 1}):
            self.assertEqual(self.gate_base("HEAD"), self.base)

    def test_real_base_events_never_move_the_base(self) -> None:
        lower = self.commit("lower", self.base)
        upper = self.commit("upper", lower)
        self.pull(1, lower)
        self.queue(1, self.base, lower)
        for name in ("merge_group", "push", "schedule"):
            with self.subTest(name), self.event(name, {}):
                self.assertEqual(self.gate_base(upper), self.base)

    def test_several_lower_prs_and_a_newer_fork_point_are_joined(self) -> None:
        first, second = self.commit("one", self.base), self.commit("two", self.base)
        tip = self.commit("newer", self.base)
        self.push(tip, TIP)
        upper = self.commit("upper", self.merge(self.merge(tip, first), second))
        self.pull(1, first)
        self.pull(2, second)
        self.queue(2, self.queue(1, tip, first), second)
        found = self.gate_base(upper, tip)
        self.assertEqual(self.files(found), ["base", "newer", "one", "two"])
        # A step that passes the found base on compares with the same commit.
        self.assertEqual(self.gate_base(upper, found), found)

    def test_a_join_that_conflicts_keeps_the_merge_base(self) -> None:
        first = self.commit("same", self.base, "first")
        second = self.commit("same", self.base, "second")
        self.git("checkout", "-q", "--detach", first)
        self.git("merge", "-q", "-s", "ours", "-m", "Update: merge", second)
        upper = self.commit("upper")
        self.pull(1, first)
        self.pull(2, second)
        self.push(first, f"{stacked_base.QUEUE}pr-1-{self.base}")
        self.push(second, f"{stacked_base.QUEUE}pr-2-{first}")
        self.assertEqual(self.gate_base(upper), self.base)
        self.assertIn("not read or joined", self.printed)

    def test_an_unreadable_remote_keeps_the_merge_base(self) -> None:
        upper = self.commit("upper", self.base)
        self.git("remote", "set-url", "origin", str(self.root / "absent"))
        self.assertEqual(self.gate_base(upper), self.base)
        self.assertIn("not read or joined", self.printed)

    def test_a_lower_pr_merged_since_the_recorded_base_is_not_counted(self) -> None:
        lower = self.commit("lower", self.base)
        newer = self.commit("newer", self.base)
        upper = self.commit("upper", self.merge(newer, lower))
        self.pull(1, lower)
        self.push(newer, TIP)
        self.push(self.merge(newer, lower), TIP)
        self.git("update-ref", "-d", "refs/remotes/origin/rust-migration")
        self.assertEqual(self.files(self.gate_base(upper)), ["base", "lower", "newer"])

    def test_a_requested_run_reads_its_test_merge(self) -> None:
        lower = self.commit("lower", self.base)
        upper = self.commit("upper", lower)
        self.pull(1, lower)
        self.pull(2, upper)
        self.queue(2, self.queue(1, self.base, lower), upper)
        tested = self.merge(self.base, upper)
        with self.event("workflow_dispatch", {"inputs": {"pr": "2"}}):
            self.assertEqual(self.gate_base(tested), lower)


class ForeignTests(Stack):
    def foreign(self, own: Pull, *pulls: Pull) -> dict[int, set[str]]:
        return stacked_base.foreign_commits(self.git, own, [own, *pulls], self.base)

    def test_each_commit_belongs_to_the_lower_pr(self) -> None:
        first = self.commit("one", self.base)
        lower = self.commit("two", first)
        started = self.commit("upper", lower)
        merged = self.merge(self.commit("own", self.base), first)
        cases = (
            # The upper PR's head, the lower one's, and what the upper one carries.
            ("started from the lower", started, lower, {first, lower}),
            ("merged an older lower head", merged, lower, {first}),
            (
                "started from an older lower head",
                self.commit("x", first),
                lower,
                {first},
            ),
            ("the same head under a later number", lower, lower, {first, lower}),
            ("nothing shared", self.commit("alone", self.base), lower, set()),
        )
        for name, upper, below, carried in cases:
            with self.subTest(name):
                low, high = self.pull(1, below), self.pull(2, upper)
                wanted = {1: carried} if carried else {}
                self.assertEqual(self.foreign(high, low), wanted)
                self.assertEqual(self.foreign(low, high), {})

    def test_a_lower_pr_opened_after_the_one_above_it_keeps_its_commits(self) -> None:
        """#1565 was opened after #1562, which had started from its branch."""
        shared = self.commit("two", self.commit("one", self.base))
        lower = self.pull(2, self.commit("lower", shared))
        upper = self.pull(1, self.commit("upper", shared))
        both = {shared, self.git("rev-parse", f"{shared}^").strip()}
        times = {
            lower.branch: "2026-12-26T14:56:25Z",
            upper.branch: "2026-12-26T15:18:38Z",
        }

        def api(path: str) -> str:
            self.assertIn("repos/example/fork/activity?ref=refs/heads/t3/", path)
            branch = path.split("refs/heads/")[1].split("&")[0]
            return json.dumps([{"timestamp": times[branch]}] if times[branch] else [])

        def foreign(own: Pull, other: Pull) -> dict[int, set[str]]:
            created = partial(stacked_base.branch_created, api, "example/fork")
            return stacked_base.foreign_commits(
                self.git, own, [own, other], self.base, created
            )

        self.assertEqual(foreign(lower, upper), {})
        self.assertEqual(foreign(upper, lower), {2: both})
        # Without both times the lower number decides, as before.
        times[lower.branch] = ""
        self.assertEqual(foreign(upper, lower), {})
        self.assertEqual(foreign(lower, upper), {1: both})

    def test_an_unread_first_push_is_no_time(self) -> None:
        def api(_path: str) -> str:
            raise subprocess.CalledProcessError(1, "gh")

        with contextlib.redirect_stderr(io.StringIO()) as printed:
            self.assertEqual(stacked_base.branch_created(api, "example/fork", "b"), "")
        self.assertIn("first push of b not read", printed.getvalue())

    def test_a_pr_of_the_same_branch_is_the_same_change(self) -> None:
        head = self.commit("own", self.base)
        earlier = Pull(1, head, "t3/2")
        self.assertEqual(
            self.foreign(self.pull(2, self.commit("b", head)), earlier), {}
        )

    def test_enqueue_takes_a_stack_only_behind_its_queued_lower_pr(self) -> None:
        lower = self.commit("lower", self.base)
        upper = self.commit("upper", self.merge(self.commit("own", self.base), lower))
        pulls = [self.pull(1, lower), self.pull(2, upper)]

        def below() -> tuple[list[int], set[str]]:
            remote = stacked_base.read_remote(self.git)
            return stacked_base.queued_below(self.git, pulls[1], pulls, remote)

        with self.assertRaisesRegex(ValueError, "commits of #1, which has not merged"):
            below()
        group = self.queue(1, self.base, lower)
        self.assertEqual(below(), ([1], {lower}))
        # Queued at a head without the commits the upper PR took: not enough.
        pulls[0] = self.pull(1, self.commit("other", self.base))
        self.push(self.commit("kept", lower), "refs/pull/3/head")
        pulls.append(Pull(3, self.commit("kept2", lower), "t3/3"))
        with self.assertRaisesRegex(ValueError, "commits of #3"):
            below()
        self.push(group, TIP)
        self.assertEqual(below(), ([], set()))

    def test_closed_unmerged_prs_are_listed_and_merged_ones_are_not(self) -> None:
        def row(number: int, merged: str | None = None) -> dict[str, object]:
            head = {"sha": str(number), "ref": "b"}
            return {"number": number, "head": head, "merged_at": merged}

        pages = {
            "state=open&page=1": [row(n) for n in range(100)],
            "state=open&page=2": [row(100)],
            "state=closed": [row(101), row(102, "2026-12-24T00:00:00Z")],
        }

        def api(path: str) -> str:
            return json.dumps(next(v for k, v in pages.items() if k in path))

        found = stacked_base.unmerged_pulls(api, "example/fork")
        self.assertEqual([pull.number for pull in found], list(range(102)))


class HoldTests(Stack):
    """The upper PR's merge group, with ticks that change the remote between reads."""

    def setUp(self) -> None:
        super().setUp()
        self.lower = self.commit("lower", self.base)
        self.upper = self.commit("upper", self.lower)
        self.pulls = [self.pull(1, self.lower), self.pull(2, self.upper)]
        self.below = self.queue(1, self.base, self.lower)
        self.group = self.queue(2, self.below, self.upper)

    def held(self, group: str, parent: str, number: int = 2) -> list[int]:
        ref = f"{stacked_base.QUEUE}pr-{number}-{parent}"
        event = {"merge_group": {"head_ref": ref, "head_sha": group}}
        with (
            self.event("merge_group", event),
            patch.object(stacked_base, "unmerged_pulls", return_value=self.pulls),
            patch.object(stacked_base.time, "sleep"),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            return stacked_base.held(self.git, group)

    def hold(self, *ticks: object) -> int:
        """Hold the group, calling one tick per wait; return the seconds waited."""
        waits = iter(ticks)
        now = 0

        def sleep(seconds: float) -> None:
            nonlocal now
            now += int(seconds)
            tick = next(waits, None)
            if callable(tick):
                tick()

        with contextlib.redirect_stdout(io.StringIO()):
            stacked_base.hold(
                self.git, self.group, [1], sleep=sleep, clock=lambda: float(now)
            )
        return now

    def test_the_group_passes_only_once_the_lower_pr_merged(self) -> None:
        self.assertEqual(self.held(self.group, self.below), [1])

        def merged() -> None:
            self.push(self.below, TIP)
            self.leave(1, self.base)

        self.assertEqual(self.hold(None, None, merged), 3 * stacked_base.HOLD_INTERVAL)

    def test_the_group_fails_once_the_queue_drops_the_lower_pr(self) -> None:
        with self.assertRaisesRegex(SystemExit, "dropped the group that merges #1"):
            self.hold(None, lambda: self.leave(1, self.base))
        # Queued again on another parent, behind this PR or not, it is another group.
        self.push(self.group, f"{stacked_base.QUEUE}pr-1-{self.group}")
        with self.assertRaisesRegex(SystemExit, "dropped the group"):
            self.hold()

    def test_a_branch_deleted_before_the_tip_moves_is_no_removal(self) -> None:
        self.hold(
            lambda: self.leave(1, self.base), None, lambda: self.push(self.below, TIP)
        )

    def test_an_unread_queue_is_read_again_and_a_stuck_one_times_out(self) -> None:
        def broken() -> None:
            self.git("remote", "set-url", "origin", str(self.root / "absent"))

        def repaired() -> None:
            self.git("remote", "set-url", "origin", str(self.remote))
            self.push(self.below, TIP)

        self.hold(broken, None, None, None, None, None, repaired)
        self.push(self.base, TIP)
        with (
            patch.object(stacked_base, "HOLD_SECONDS", 60),
            self.assertRaisesRegex(SystemExit, "did not merge in time"),
        ):
            self.hold()

    def test_the_rebuilt_group_without_the_lower_pr_fails(self) -> None:
        self.leave(1, self.base)
        rebuilt = self.queue(2, self.base, self.upper)
        # The tree ci-request.yml's carry compares is the dropped group's own.
        trees = self.git("rev-parse", f"{rebuilt}^{{tree}}", f"{self.group}^{{tree}}")
        self.assertEqual(len(set(trees.split())), 1)
        with self.assertRaisesRegex(SystemExit, "commits of unmerged #1"):
            self.held(rebuilt, self.base)

    def test_the_lower_pr_and_an_unrelated_one_are_not_held(self) -> None:
        self.assertEqual(self.held(self.below, self.base, 1), [])
        self.pulls.append(self.pull(3, self.commit("alone", self.base)))
        alone = self.queue(3, self.group, self.pulls[2].head)
        self.assertEqual(self.held(alone, self.group, 3), [])

    def test_a_moved_head_a_wrong_checkout_and_an_unread_list_fail(self) -> None:
        with self.assertRaisesRegex(SystemExit, "not this event's merge group"):
            self.held(self.group, "main")
        error = subprocess.CalledProcessError(1, "gh")
        with (
            patch.object(stacked_base, "foreign_commits", side_effect=error),
            self.assertRaises(subprocess.CalledProcessError),
        ):
            self.held(self.group, self.below)
        self.pulls[1] = self.pull(2, self.commit("later", self.upper))
        with self.assertRaisesRegex(SystemExit, "head moved"):
            self.held(self.group, self.below)

    def gate(self, event: str, head: str, payload: object, base: str) -> int | str:
        """growth-ratchet.py's exit on `event`, with a file as one unit of growth."""

        def inventory(revision: str) -> dict[str, dict[str, int]]:
            return {"files": dict.fromkeys(self.files(revision), 1)}

        argv = ["growth-ratchet.py", "--base-ref", base, "--head", head]
        with (
            self.event(event, payload),
            patch("sys.argv", argv),
            patch.object(GROWTH.METRICS, "git", self.git),
            patch.object(GROWTH.METRICS, "keep_code_lines"),
            patch.object(GROWTH.METRICS, "boundary", return_value={}),
            patch.object(GROWTH.METRICS, "growth_inventory", inventory),
            patch.object(GROWTH, "context", return_value=("", [], [], head)),
            patch.object(GROWTH, "increases", self.increases),
            patch.object(stacked_base, "unmerged_pulls", return_value=self.pulls),
            # hold() took time.sleep as a default when it was defined, so a patched
            # time.sleep does not reach it.
            patch.object(stacked_base, "HOLD_INTERVAL", 0),
            contextlib.redirect_stdout(io.StringIO()),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            try:
                return GROWTH.main()
            except SystemExit as stop:
                return str(stop.code)

    def increases(
        self, before: dict[str, dict[str, int]], after: dict[str, dict[str, int]]
    ) -> list[dict[str, object]]:
        """The added files, but for the upper PR's own, as growth without a record."""
        added = after["files"].keys() - before["files"].keys() - {"upper"}
        return [{"counter": name, "added": {name: 1}} for name in sorted(added)]

    def group_event(self, group: str, parent: str) -> object:
        ref = f"{stacked_base.QUEUE}pr-2-{parent}"
        return {"merge_group": {"head_ref": ref, "head_sha": group}}

    def test_the_growth_gate_holds_the_group(self) -> None:
        event = self.group_event(self.group, self.below)
        self.leave(1, self.base)
        found = self.gate("merge_group", self.group, event, self.below)
        self.assertIn("dropped the group that merges #1", str(found))
        rebuilt = self.queue(2, self.base, self.upper)
        event = self.group_event(rebuilt, self.base)
        found = self.gate("merge_group", rebuilt, event, self.base)
        self.assertIn("commits of unmerged #1", str(found))
        self.push(self.below, TIP)
        event = self.group_event(self.group, self.below)
        self.assertEqual(self.gate("merge_group", self.group, event, self.below), 0)

    def test_the_growth_gate_counts_only_the_upper_prs_growth(self) -> None:
        event = {"number": 2}
        self.assertEqual(self.gate("pull_request", self.upper, event, self.base), 0)
        self.leave(1, self.base)
        self.assertEqual(self.gate("pull_request", self.upper, event, self.base), 1)


class OpenBelowTests(Stack):
    """The growth of a PR stacked on one that is only open, as `native` judges it:
    #1683 on #1671, whose sum no single record matched (#1690)."""

    LOWER = {"error-messages.hpp": 25}
    OWN = {"network_protocol.cpp": 13, "sound.cpp": 12}

    def record(self, name: str, added: dict[str, int], parent: str) -> str:
        """A commit whose cleanup records propose the growth `added`."""
        reasons = ("reason", "existing_alternatives", "retiring_owner")
        proposal = {
            "kind": "growth",
            "counter": "tools_cpp",
            "added": added,
            **dict.fromkeys((*reasons, "retirement_condition"), "r"),
        }
        path = f"{cleanup_contract.RECORDS}/{name}.json"
        (self.root / path).parent.mkdir(parents=True, exist_ok=True)
        self.comments[name] = [
            "Agent: /review | Model: m | Reasoning effort: high\n```cleanup-acceptance\n"
            + json.dumps({"head": "a" * 40, "accept": [proposal]})
            + "\n```"
        ]
        return self.commit(path, parent, json.dumps([proposal]))

    def setUp(self) -> None:
        super().setUp()
        self.comments: dict[str, list[str]] = {}
        self.lower = self.record("1", self.LOWER, self.base)
        self.upper = self.record("2", self.OWN, self.lower)
        self.pull(1, self.lower)
        self.pull(2, self.upper)
        self.tested = self.merge(self.base, self.upper)
        self.opened = (1, 2)
        self.number = 2

    def github(self, *arguments: str, **_: object) -> str:
        path = arguments[-1]
        number = path.split("/")[4]
        if path.endswith("/comments"):
            return json.dumps([[{"body": b} for b in self.comments[number]]])
        if path.endswith("/reviews"):
            return "[[]]"
        found = json.loads(self.gh(*arguments))
        body = f"Agent: /impl{number} | Model: m | Reasoning effort: high"
        return json.dumps({**found, "body": body, "head": {"sha": self.upper}})

    def test_a_pending_record_below_is_not_the_prs_own(self) -> None:
        """#3 adds no record; #2's, between it and #1, awaits its acceptance."""
        self.comments["2"] = []
        self.comments["3"] = []
        self.upper = self.commit("top", self.upper)
        self.pull(3, self.upper)
        self.tested = self.merge(self.base, self.upper)
        self.opened = (1, 2, 3)
        self.number = 3
        refused, printed = self.judge(self.LOWER | self.OWN)
        self.assertTrue(refused, printed)
        self.assertIn("has no proposal", printed)

    def judge(
        self, added: dict[str, int], event: str = "workflow_dispatch"
    ) -> tuple[bool, str]:
        """Whether the gate refuses the growth `added` of the top PR's test merge."""
        delta = {"counter": "tools_cpp", "old": 0, "new": 1, "added": added}
        printed = io.StringIO()
        self.git("checkout", "-q", "--detach", self.tested)
        with (
            self.event(event, {"inputs": {"pr": str(self.number)}}),
            patch.object(GROWTH.METRICS, "git", self.git),
            patch.object(vcs, "gh", self.github),
            patch.object(cleanup_contract, "gh", self.github),
            # Its default `run` was bound when it was defined.
            patch.object(
                cleanup_contract,
                "discussion",
                partial(cleanup_contract.discussion, run=self.github),
            ),
            patch.object(cleanup_contract, "git", self.git),
            patch.object(cleanup_contract, "ROOT", self.root),
            contextlib.redirect_stdout(printed),
            contextlib.redirect_stderr(printed),
        ):
            contract = cleanup_contract.context(self.base)
            below = partial(GROWTH.read_below, self.base, self.tested)
            refused = GROWTH.unaccepted([delta], contract, event, below)
        return refused, printed.getvalue()

    def test_a_growth_is_the_prs_own_record_and_the_accepted_ones_below(self) -> None:
        both = self.LOWER | self.OWN
        refused, printed = self.judge(both)
        self.assertFalse(refused, printed)
        self.assertIn('"accepted_at"', printed)
        self.comments["2"] = []
        refused, printed = self.judge(both)
        self.assertFalse(refused, printed)
        self.assertIn("pending review: growth tools_cpp", printed)

    def test_any_other_sum_is_refused(self) -> None:
        both = self.LOWER | self.OWN
        refused, printed = self.judge(both | {"sound.cpp": 13})
        self.assertTrue(refused)
        self.assertIn("has no proposal", printed)
        # A merge group and a push judge each PR's own growth alone.
        for event in ("merge_group", "push"):
            self.assertTrue(self.judge(both, event)[0], event)
        # The PR below is closed, or its head has moved on past the one held here.
        self.opened = (2,)
        self.assertTrue(self.judge(both)[0])
        self.opened = (1, 2)
        self.pull(1, self.commit("later", self.lower))
        self.assertTrue(self.judge(both)[0])

    def test_the_record_below_counts_only_once_accepted(self) -> None:
        self.comments["1"] = []
        self.assertTrue(self.judge(self.LOWER | self.OWN)[0])

    def test_an_unread_github_asks_for_a_record_of_the_whole_growth(self) -> None:
        with patch.object(
            GROWTH, "records_below", side_effect=subprocess.CalledProcessError(1, "gh")
        ):
            refused, printed = self.judge(self.LOWER | self.OWN)
        self.assertTrue(refused)
        self.assertIn("not read", printed)


class StaleMergeTests(Stack):
    """GitHub's test merge of a PR, kept while the base moved on (#1568)."""

    MANIFEST = "rust/openttd-kernels/Cargo.toml"
    WORKFLOW = ".github/workflows/ci-build.yml"
    ACTION = ".github/actions/x/action.yml"

    def setUp(self) -> None:
        super().setUp()
        for path in (self.MANIFEST, self.WORKFLOW, self.ACTION):
            (self.root / path).parent.mkdir(parents=True)
        self.commit(self.ACTION, self.base)
        self.commit(self.MANIFEST, text="[features]\ncurl = []\n")
        clippy = "run: cargo clippy --features openttd-kernels/curl"
        self.base = self.commit(self.WORKFLOW, text=clippy)
        self.tree = self.commit("own", self.base)
        self.stale = self.merge(self.base, self.tree)
        self.push(self.stale, "refs/pull/1/merge")

    def refusal(self, tip: str, merge: str = "", origin: str = "Example/fork") -> str:
        self.push(tip, TIP)
        with (
            patch.object(ci, "CHECKOUT", self.root),
            # The scratch remote is a folder.
            patch.object(ci, "github_repository", return_value=origin),
        ):
            try:
                ci.refuse_stale_merge("example/fork", 1, merge or self.stale)
            except ValueError as refusal:
                return str(refusal)
        return ""

    def test_a_checkout_of_another_repository_judges_no_merge(self) -> None:
        said = "request from a checkout of example/fork"
        self.assertIn(said, self.refusal(self.base, origin="someone/fork"))
        self.assertIn(said, self.refusal(self.base, origin=""))

    def test_only_what_the_bases_workflows_rely_on_refuses(self) -> None:
        self.assertEqual(self.refusal(self.base), "")
        moved = self.commit("elsewhere", self.base)
        self.assertEqual(self.refusal(moved), "")
        # #1569: a composite action changed on the base alone.
        action = self.commit(self.ACTION, moved, "new")
        self.assertIn("rely on: its .github/actions/. Merge", self.refusal(action))
        # The PR's own change of an action is no stale base.
        own = self.merge(self.base, self.commit(self.ACTION, self.tree, "own"))
        self.assertEqual(self.refusal(self.base, own), "")
        # #1563: a feature that the base's workflow and manifest gained together.
        both = "[features]\ncurl = []\nlzo = []\n"
        manifest = self.commit(self.MANIFEST, moved, both)
        named = "--features openttd-kernels/curl,openttd-kernels/lzo"
        feature = self.commit(self.WORKFLOW, manifest, named)
        self.assertIn("rely on: openttd-kernels/lzo. Merge", self.refusal(feature))
        self.assertEqual(self.refusal(feature, self.merge(feature, self.tree)), "")

    def test_openttd_gui_features_are_checked_against_gui_manifest(self) -> None:
        """#1755 / #1758: workflows naming `openttd-gui/<feat>` are checked
        against `rust/openttd-gui/Cargo.toml`, even when `openttd-kernels` has
        a feature of the same name or the stale merge lacks `openttd-gui` or
        its `[features]` table."""
        gui = "rust/openttd-gui/Cargo.toml"
        # Base has `openttd-kernels/freetype`, and gains `openttd-gui/freetype`.
        kernels = self.commit(
            self.MANIFEST, self.base, "[features]\ncurl = []\nfreetype = []\n"
        )
        gui_manifest = self.commit(
            gui, kernels, "[features]\nfreetype = ['openttd-kernels/freetype']\n"
        )
        named = "--features openttd-kernels/curl,openttd-gui/freetype"
        tip = self.commit(self.WORKFLOW, gui_manifest, named)
        # Stale merge without `rust/openttd-gui/Cargo.toml` at all is refused.
        self.assertIn("rely on: openttd-gui/freetype. Merge", self.refusal(tip))
        # Stale merge with `openttd-kernels/freetype` and a gui manifest without
        # `[features]` (or without `freetype`) is still refused.
        no_table = self.commit(gui, kernels, '[package]\nname = "openttd-gui"\n')
        self.assertIn(
            "rely on: openttd-gui/freetype. Merge",
            self.refusal(tip, self.merge(no_table, self.tree)),
        )
        other_feature = self.commit(gui, kernels, "[features]\nnative-debug = []\n")
        self.assertIn(
            "rely on: openttd-gui/freetype. Merge",
            self.refusal(tip, self.merge(other_feature, self.tree)),
        )
        # Missing features from both crates are reported together, sorted.
        both_tip = self.commit(
            self.WORKFLOW,
            gui_manifest,
            "--features openttd-kernels/curl,openttd-kernels/lzo,openttd-gui/freetype",
        )
        self.assertIn(
            "rely on: openttd-gui/freetype, openttd-kernels/lzo. Merge",
            self.refusal(both_tip),
        )
        # Once merged from the tip that adds `openttd-gui/freetype`, it passes.
        self.assertEqual(self.refusal(tip, self.merge(tip, self.tree)), "")


class EnqueueTests(Stack):
    def test_the_lower_prs_commits_and_records_are_left_to_it(self) -> None:
        folder = self.root / cleanup_contract.RECORDS
        folder.mkdir(parents=True)

        def carry(name: str) -> tuple[str, dict[str, str]]:
            record = {"kind": "carry", "tool": "rust", "from": name, "to": f"{name}2"}
            path = f"{cleanup_contract.RECORDS}/{name}.json"
            return path, record

        self.git("checkout", "-q", "--detach", self.base)
        path, below = carry("lower")
        lower = self.commit(path, text=json.dumps([below]))
        path, own = carry("upper")
        upper = self.commit(path, text=json.dumps([own]))
        self.pull(1, lower)
        self.pull(2, upper)
        answer = {"merge_base_commit": {"sha": self.base}}
        rooted = partial(vcs.git, cwd=self.root)
        with (
            patch.object(ci, "api", return_value=answer),
            patch.object(ci.cleanup_contract, "git", rooted),
        ):
            both = ci.added_records("example/fork", upper)
            self.queue(1, self.base, lower)
            alone = ci.added_records("example/fork", upper)
        self.assertEqual((both, alone), ([below, own], [own]))

    def clash(
        self,
        head: str,
        queue: list[int],
        pr: int = 9,
        check: Callable[[str, int, str], str | None] = ci.queue_clash,
    ) -> str | None:
        """`check` for a PR at `head`, with the PRs in `queue` queued."""
        entries: list[ci.QueueMember] = [
            {"state": "QUEUED", "position": place, "number": number}
            for place, number in enumerate(queue, 1)
        ]
        found = ci.BranchQueue(tuple(reversed(entries)), len(entries))
        with (
            patch.object(ci, "branch_queue", return_value=found),
            patch.object(ci, "CHECKOUT", self.root),
        ):
            return check("example/fork", pr, head)

    def test_a_pr_that_conflicts_with_a_queued_one_names_it_and_the_files(
        self,
    ) -> None:
        """#1380: GitHub compares the PR with the protected branch alone."""
        self.pull(1, self.commit("other", self.base))
        queued = self.commit("shared", self.base, "theirs")
        self.pull(2, queued)
        # It conflicts with #2 too, so the queue builds nothing on it.
        dropped = self.commit("shared", self.base, "dropped")
        self.pull(3, self.commit("late", dropped))
        ours = self.commit("shared", self.base, "ours")
        reason = self.clash(ours, [1, 2, 3])
        assert reason is not None
        self.assertIn(
            "conflicts with PR #2, which is queued ahead of it, in shared.", reason
        )
        self.assertIn(f"Merge #2's head {queued} into its branch", reason)
        # #1442: on a newer base than #2's, enqueue says to wait, as `state` does.
        moved = self.commit("moved", self.base)
        self.push(moved, TIP)
        reason = self.clash(self.merge(ours, moved), [1, 2, 3])
        assert reason is not None
        self.assertIn("conflicts with PR #2, which is queued ahead of it", reason)
        self.assertIn("python3 tools/ci.py land-wait 2", reason)
        self.assertNotIn("Merge #2's head", reason)
        self.push(self.base, TIP)
        # A conflict with the protected branch is not laid on a queued PR.
        self.push(self.commit("shared", self.base, "merged"), TIP)
        reason = self.clash(ours, [1])
        assert reason is not None
        self.assertIn("conflicts with rust-migration", reason)
        self.push(self.base, TIP)
        # Entries behind its own do not matter, and nor does an empty queue.
        self.assertIsNone(self.clash(ours, [1, 9, 2]))
        self.assertIsNone(self.clash(ours, []))
        # Clean beside each queued PR, and once it holds the queued one.
        self.assertIsNone(self.clash(self.commit("own", self.base), [1, 2, 3]))
        self.assertIsNone(self.clash(self.commit("shared", queued, "both"), [1, 2, 3]))

    def finished_clashes(self, pr: int, head: str, drafts: dict[int, bool]) -> str:
        """What `state` and `ready` say of a PR at `head` among open PRs, given as
        whether each is a draft."""
        remote = stacked_base.read_remote(self.git)
        listed = [
            {"number": n, "draft": draft, "head": {"sha": remote.pulls[n]}}
            for n, draft in drafts.items()
        ]
        with (
            patch.object(ci, "gh", return_value=json.dumps(listed)),
            patch.object(ci, "CHECKOUT", self.root),
            patch.object(ci.preflight_stamp, "ROOT", self.root),
            contextlib.redirect_stderr(io.StringIO()) as printed,
        ):
            found = ci.finished_clashes("example/fork", pr, head)
        self.printed = printed.getvalue()
        return "\n".join(ci.clash_lines(found))

    def test_a_finished_pr_that_conflicts_is_named_before_it_queues(self) -> None:
        """#1553: #1544 and #1548 each learned of #1549 and #1552 only from
        enqueue, after their last preflight."""
        self.git("fetch", "-q", "origin")
        ours = self.commit("shared", self.base, "ours")
        self.pull(9, ours)
        self.pull(1, self.commit("other", self.base))
        self.pull(2, self.commit("shared", self.base, "theirs"))
        # On top of ours, so it merges.
        self.pull(3, self.commit("shared", ours, "stacked"))
        ready = {1: False, 2: False, 3: False, 9: False}
        text = self.finished_clashes(9, ours, ready)
        self.assertIn("Conflicts with #2, which is finished too, in shared\n", text)
        self.assertIn("The PR whose re-check was accepted first lands first", text)
        self.assertEqual(text.count("Conflicts with"), 1)
        # A draft counts once its head, or one that differs in docs only, is stamped.
        draft = self.commit("shared", self.base, "draft")
        self.pull(2, self.commit("AGENTS.md", draft))
        self.assertEqual(self.finished_clashes(9, ours, ready | {2: True}), "")
        with patch.object(ci.preflight_stamp, "ROOT", self.root):
            ci.preflight_stamp.record(self.base, draft)
        self.assertIn("#2", self.finished_clashes(9, ours, ready | {2: True}))
        # The base has moved: #1 conflicts with it alone, and #4 took part of it.
        moved = self.commit("other", self.base, "merged")
        self.push(moved, TIP)
        both = self.commit("other", self.commit("own", self.base), "ours too")
        self.pull(4, self.commit("late", moved))
        old = ready | {4: False}
        self.assertEqual(self.finished_clashes(9, ours, {1: False, 4: False}), "")
        # #1442 R4: when BOTH #9 and #1 changed "other" incompatibly (even while
        # tip also changed "other"), #1 is still a genuine clash — not a tip artifact.
        self.assertIn("with #1,", self.finished_clashes(9, both, old))
        self.assertNotIn("#4,", self.finished_clashes(9, both, old))
        self.assertIn("with #2,", self.finished_clashes(9, ours, old))
        late = self.commit("later", moved)
        self.assertEqual(self.finished_clashes(4, late, {1: False}), "")
        # #1442: a head that conflicts with the base in "other" does not blame #2
        # (which never touched "other") for "other", only for "shared".
        stale = self.commit("shared", self.commit("other", self.base, "stale"), "ours")
        text = self.finished_clashes(9, stale, {2: False, 4: False})
        self.assertIn("Conflicts with #2, which is finished too, in shared\n", text)
        self.assertNotIn("in other", text)
        self.assertNotIn("#4,", text)
        # Both stale on the exact same shared file "other" alone: still detected!
        only_other = self.commit("other", self.base, "stale-only")
        self.pull(5, self.commit("other", self.base, "peer-only"))
        text = self.finished_clashes(9, only_other, {5: False, 4: False})
        self.assertIn("Conflicts with #5, which is finished too, in other\n", text)
        self.assertNotIn("#4,", text)
        self.push(self.base, TIP)
        # Silent with no conflict, and a failed read stops nothing.
        self.assertEqual(self.finished_clashes(9, ours, {1: False, 9: False}), "")
        self.assertEqual(self.printed, "")
        with patch.object(stacked_base, "fetch", side_effect=ValueError("no remote")):
            self.assertEqual(self.finished_clashes(9, ours, ready), "")
        self.assertIn("not compared for conflicts: no remote", self.printed)

    def test_finished_clashes_orders_by_acceptance_and_includes_accepted_drafts(
        self,
    ) -> None:
        """#1442 R4: accepted-but-still-draft PRs are included, and clashes report
        acceptance order plus the exact `land-wait` command for PRs ahead."""
        self.git("fetch", "-q", "origin")
        ours = self.commit("shared", self.base, "ours")
        self.pull(9, ours)
        self.pull(2, self.commit("shared", self.base, "earlier-draft"))
        self.pull(3, self.commit("shared", self.base, "later-ready"))
        self.pull(4, self.commit("shared", self.base, "queued-pr"))
        remote = stacked_base.read_remote(self.git)
        listed = [
            {"number": 2, "draft": True, "head": {"sha": remote.pulls[2]}},
            {"number": 3, "draft": False, "head": {"sha": remote.pulls[3]}},
            {"number": 4, "draft": False, "head": {"sha": remote.pulls[4]}},
        ]

        def recheck_node(at: str | None, queued: bool = False) -> dict:
            nodes = []
            if at:
                body = (
                    f"Reviewed commit: {ours[:10]}\n"
                    "Agent: /root/review-recheck | Model: test | Reasoning effort: high\n"
                    "Disposition: accepted\n"
                )
                nodes.append(
                    {
                        "body": body,
                        "createdAt": at,
                        "updatedAt": at,
                        "url": "https://example/c",
                    }
                )
            return {
                "mergeQueueEntry": {"position": 1} if queued else None,
                "comments": {"nodes": nodes},
                "reviews": {"nodes": []},
            }

        gql = {
            "data": {
                "repository": {
                    "p9": recheck_node("2027-01-01T18:08:33Z"),
                    "p2": recheck_node("2027-01-01T17:28:30Z"),
                    "p3": recheck_node("2027-01-01T19:00:00Z"),
                    "p4": recheck_node(None, queued=True),
                }
            }
        }

        def fake_gh(*args: str) -> str:
            if args[:2] == ("api", "graphql"):
                return json.dumps(gql)
            return json.dumps(listed)

        with (
            patch.object(ci, "gh", side_effect=fake_gh),
            patch.object(ci, "CHECKOUT", self.root),
            patch.object(ci.preflight_stamp, "ROOT", self.root),
        ):
            found = ci.finished_clashes("example/fork", 9, ours)
        by_num = {c.number: c for c in found}
        self.assertEqual(set(by_num), {2, 3, 4})
        self.assertEqual(by_num[2].order, "ahead")
        self.assertEqual(by_num[3].order, "behind")
        self.assertEqual(by_num[4].order, "ahead")
        self.assertTrue(by_num[4].queued)
        text = "\n".join(ci.clash_lines(found))
        self.assertIn("#2 (accepted 2027-01-01T17:28:30Z; ahead)", text)
        self.assertIn("#3 (accepted 2027-01-01T19:00:00Z; behind)", text)
        self.assertIn("#4 (queued; ahead)", text)
        self.assertIn("python3 tools/ci.py land-wait 2 4", text)
        # When all clashing PRs are behind us, tell the agent to land without waiting.
        behind_only = "\n".join(ci.clash_lines([by_num[3]]))
        self.assertIn("Your PR was accepted first: land without waiting", behind_only)

    # The PRs whose branches GitHub knows the first push of, earliest first.
    created: tuple[int, ...] = ()

    def two_bases(
        self,
        pr: int,
        head: str,
        others: dict[int, str],
        clash: int = 0,
        queue: tuple[int, ...] = (),
    ) -> str:
        """What `state` and `ready` say of the merge bases of a PR at `head`, among
        the open PRs `others` with their heads; `clash` is a finished PR it
        conflicts with and `queue` the PRs queued ahead."""
        listed = [
            {"number": n, "head": {"sha": sha, "ref": f"t3/{n}"}}
            for n, sha in {pr: head, **others}.items()
        ]
        clashes = [ci.Clash(clash, ["shared"])] if clash else []

        def gh(*arguments: str) -> str:
            if "/activity?" not in arguments[-1]:
                return json.dumps(listed)
            number = int(arguments[-1].split("refs/heads/t3/")[1].split("&")[0])
            if number not in self.created:
                return "[]"
            day = self.created.index(number) + 1
            return json.dumps([{"timestamp": f"2026-12-0{day}"}])

        def ahead(*_: object) -> tuple[stacked_base.Remote, list[tuple[int, str]]]:
            return stacked_base.read_remote(self.git), [(n, others[n]) for n in queue]

        with (
            patch.object(ci, "gh", gh),
            patch.object(ci, "queued_ahead", ahead),
            patch.object(ci, "CHECKOUT", self.root),
            contextlib.redirect_stderr(io.StringIO()) as printed,
        ):
            found = ci.two_base_notes("example/fork", pr, head, clashes)
        self.printed = printed.getvalue()
        return "\n".join(ci.two_bases_lines(found, "rust-migration"))

    def test_a_merge_that_leaves_two_merge_bases_is_named_before_it_is_made(
        self,
    ) -> None:
        """#1442: ten clean merges of the base in merges 470 to 520 followed a
        held head that landed after the branch had taken a newer base (#1674,
        #1678, #1693, #1694, #1708 among them)."""
        self.git("fetch", "-q", "origin")
        theirs = self.commit("theirs", self.base)
        own = self.commit("own", self.base)
        moved = self.commit("moved", self.base)
        self.push(moved, TIP)
        updated = self.merge(own, moved)
        # Taking a head whose base is older than one the branch took.
        text = self.two_bases(9, updated, {2: theirs}, clash=2)
        self.assertIn("Taking #2's head leaves two merge bases once #2 lands", text)
        self.assertIn("once #2 has landed (`python3 tools/ci.py land-wait 2`)", text)
        self.assertIn("docs/workflow.md, Integration, step 1", text)
        # The branch took no newer base: the head lands as one merge base.
        self.assertEqual(self.two_bases(9, own, {2: theirs}, clash=2), "")
        # A head that took the base after the PR ahead did is safe to take.
        current = self.merge(theirs, moved)
        self.assertEqual(self.two_bases(9, updated, {2: current}, clash=2), "")
        # Holding the head beside the newer base, as it stands.
        holding = self.merge(updated, theirs)
        text = self.two_bases(9, holding, {2: theirs})
        self.assertIn("Holds commits of #2, which has not landed: once it lands", text)
        self.assertIn("python3 tools/ci.py land-wait 2", text)
        # Holding only the head: a base update before it lands would do the same.
        stacked = self.merge(own, theirs)
        text = self.two_bases(9, stacked, {2: theirs})
        self.assertIn("a merge of origin/rust-migration before it lands", text)
        # Once #2 has taken the base, its new head holds both: taking it is safe.
        self.assertIn("#2", self.two_bases(9, stacked, {2: current}))
        self.assertEqual(
            self.two_bases(9, self.merge(stacked, current), {2: current}), ""
        )
        # Nothing held and nothing finished: silent; a failed read stops nothing.
        self.assertEqual(self.two_bases(9, updated, {2: theirs}), "")
        self.assertEqual(self.printed, "")
        with patch.object(stacked_base, "fetch", side_effect=ValueError("no remote")):
            self.assertEqual(self.two_bases(9, holding, {2: theirs}), "")
        self.assertIn("not compared for merge bases: no remote", self.printed)

    def test_heads_that_land_one_after_another_are_drawn_together(self) -> None:
        """Each of two held heads is safe alone; the second to land is not."""
        one, two = self.commit("one", self.base), self.commit("two", self.base)
        both = self.merge(self.merge(self.commit("own", self.base), one), two)
        others = {2: two, 3: one}
        self.assertEqual(self.two_bases(9, both, {2: two}), "")
        text = self.two_bases(9, both, others, queue=(3, 2))
        self.assertIn("Holds commits of #2,", text)
        self.assertNotIn("Holds commits of #3,", text)
        # The queue's order decides which is the second, not the number.
        text = self.two_bases(9, both, others, queue=(2, 3))
        self.assertIn("Holds commits of #3,", text)
        self.assertNotIn("Holds commits of #2,", text)
        # A queued PR that is neither held nor in conflict is not named.
        moved = self.commit("moved", self.base)
        self.push(moved, TIP)
        newer = self.merge(self.commit("own", self.base), moved)
        self.assertEqual(self.two_bases(9, newer, others, queue=(3, 2)), "")
        self.push(self.base, TIP)
        # Git's own answer once both have landed.
        landed = self.merge(self.merge(self.base, one), two)
        self.assertEqual(len(self.git("merge-base", "--all", both, landed).split()), 2)
        # Taking a second queued head beside a held one is named too.
        holding = self.merge(self.commit("own", self.base), one)
        text = self.two_bases(9, holding, others, 2, (3, 2))
        self.assertIn("Taking #2's head leaves two merge bases", text)

    def test_a_base_update_waits_for_every_held_head(self) -> None:
        """#1733's re-check: a port holding #3 that waits only for the queued #2
        takes a base that #3 lacks, and merges once more when #3 lands."""
        held = self.commit("held", self.base)
        theirs = self.commit("theirs", self.base)
        head = self.merge(self.commit("own", self.base), held)
        text = self.two_bases(9, head, {2: theirs, 3: held}, 2, (2,))
        self.assertIn(
            "once #3 and #2 have landed (`python3 tools/ci.py land-wait 3 2`)", text
        )
        # Git's answer to both: too early, then as advised.
        first = self.merge(self.base, theirs)
        both = self.merge(first, held)

        def bases(branch: str) -> int:
            return len(self.git("merge-base", "--all", branch, both).split())

        self.assertEqual(bases(self.merge(head, first)), 2)
        self.assertEqual(bases(self.merge(head, both)), 1)
        # Two held heads, of which only the second is named, wait for both.
        other = self.commit("other", self.base)
        text = self.two_bases(9, self.merge(head, other), {3: held, 4: other})
        self.assertNotIn("Holds commits of #3,", text)
        self.assertIn("land-wait 3 4`), then merge origin/rust-migration", text)

    def test_a_held_pr_opened_after_the_one_above_it_is_found(self) -> None:
        """#1565 was opened after #1562, which had started from its branch."""
        shared = self.commit("shared", self.base)
        lower = self.commit("lower", shared)
        moved = self.commit("moved", self.base)
        self.push(moved, TIP)
        upper = self.merge(self.commit("upper", shared), moved)
        self.created = (2, 1)
        text = self.two_bases(1, upper, {2: lower})
        self.assertIn("Holds commits of #2,", text)
        self.created = (1, 2)
        self.assertEqual(self.two_bases(1, upper, {2: lower}), "")

    def test_the_compile_check_gets_the_queue_ahead_in_order(self) -> None:
        heads = [self.commit(name, self.base) for name in ("one", "two", "own")]
        for number, sha in enumerate(heads, 1):
            self.pull(number, sha)
        with (
            patch.object(ci, "clone_local", return_value=self.root),
            patch.object(ci.joined_check, "refusal", return_value="why") as refusal,
        ):
            reason = self.clash(heads[2], [2, 1, 3, 4], 3, ci.build_clash)
            self.assertEqual(reason, "why")
            self.clash(heads[2], [3, 1], 3, ci.build_clash)
        given = (self.root, self.root, heads[2], self.base)
        ahead = [(2, heads[1]), (1, heads[0])]
        self.assertEqual(
            [call.args for call in refusal.call_args_list],
            [(*given, ahead), (*given, [])],
        )

    def test_a_git_failure_is_no_conflict(self) -> None:
        own = self.commit("own", self.base)
        real = vcs.git

        def broken(*arguments: str, cwd: Path) -> str:
            if arguments[0] == "merge-tree":
                raise subprocess.CalledProcessError(128, arguments, "")
            return real(*arguments, cwd=cwd)

        self.pull(1, self.commit("other", self.base))
        with (
            patch.object(ci.vcs, "git", broken),
            self.assertRaises(subprocess.CalledProcessError),
        ):
            self.clash(own, [1])

    def test_the_merge_that_brought_a_lower_pr_still_needs_its_review(self) -> None:
        rows: list[ci.CommitRow] = [
            {"sha": sha * 40, "commit": {"message": "x"}, "parents": []}
            for sha in "abc"
        ]
        found = ci.without_lower(ci.Comparison(rows, True), {"b" * 40})
        assert found is not None
        self.assertEqual([row["sha"][0] for row in found.rows], ["a", "c"])


if __name__ == "__main__":
    unittest.main()
