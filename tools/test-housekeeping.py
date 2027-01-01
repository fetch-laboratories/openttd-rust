#!/usr/bin/env python3
"""Exercise housekeeping on a fixture clone: the dry run lists exactly what --apply removes."""

import contextlib
import errno
import io
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import unittest
from collections.abc import Callable, Generator, Iterator
from pathlib import Path
from typing import cast
from unittest.mock import patch

import housekeeping

OpenOutputs = Callable[[], tuple[list[housekeeping.OutputHandle], str | None]]
# Injected PR states; branches absent here have no PR.
PR_STATES = {
    "open": "OPEN",
    "closed": "CLOSED",
    "closed-local": "CLOSED",
    "squashed": "MERGED",
}
IDENTITY = {
    "GIT_AUTHOR_NAME": "t",
    "GIT_AUTHOR_EMAIL": "t@t",
    "GIT_COMMITTER_NAME": "t",
    "GIT_COMMITTER_EMAIL": "t@t",
}


def git(cwd: Path, *arguments: str) -> str:
    env = dict(os.environ, **IDENTITY)
    return subprocess.check_output(["git", *arguments], cwd=cwd, env=env, text=True)


def write(path: Path, text: str = "x") -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    return path


def read_only(folder: Path) -> Path:
    write(folder / "file")
    folder.chmod(stat.S_IRUSR | stat.S_IXUSR)
    return folder


def pr_state(repo: Path, branch: str) -> str | None:
    return PR_STATES.get(branch)


@contextlib.contextmanager
def held_output(path: Path) -> Generator[subprocess.Popen[str]]:
    """The pipe confirms open before planning and keeps the descriptor live until close."""
    child = subprocess.Popen(
        [
            sys.executable,
            "-c",
            """
import sys
with open(sys.argv[1], "a") as output:
    print("ready", flush=True)
    for command in sys.stdin:
        if command.strip() == "close":
            break
        output.write("visible\\n")
        output.flush()
        print("written", flush=True)
""",
            str(path),
        ],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    )
    try:
        assert child.stdout is not None
        assert child.stdout.readline() == "ready\n"
        yield child
    finally:
        if child.stdin is not None:
            child.stdin.close()
        child.wait(timeout=10)
        if child.stdout is not None:
            child.stdout.close()


def child_write(child: subprocess.Popen[str]) -> None:
    assert child.stdin is not None and child.stdout is not None
    child.stdin.write("write\n")
    child.stdin.flush()
    assert child.stdout.readline() == "written\n"


class HousekeepingTests(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.top = Path(scratch.name)
        self.proc = self.top / "proc"
        self.proc.mkdir()
        (self.proc / str(os.getpid())).symlink_to(Path("/proc") / str(os.getpid()))
        proc_patch = patch.object(housekeeping, "PROC_ROOT", self.proc)
        proc_patch.start()
        self.addCleanup(proc_patch.stop)
        # TemporaryDirectory cleanup cannot enter a read-only folder that survives.
        self.addCleanup(housekeeping.writable, self.top)
        origin, self.main = self.top / "origin.git", self.top / "main"
        git(self.top, "init", "--quiet", "--bare", str(origin))
        git(self.top, "init", "--quiet", "-b", "rust-migration", str(self.main))
        write(self.main / ".git/info/exclude", ".local/\nbuild-rust/\n")
        git(self.main, "commit", "--quiet", "--allow-empty", "-m", "Add: base")
        git(self.main, "remote", "add", "origin", str(origin))
        git(self.main, "push", "--quiet", "-u", "origin", "rust-migration")
        self.removable: set[Path] = set()
        self.kept: set[Path] = set()

        merged = self.branch("merged")
        read_only(merged / ".local/runtime")
        self.branch("merged-dirty")
        for name in ("merged", "merged-dirty"):
            git(self.main, "merge", "--quiet", "--no-ff", "-m", "Add: merge", name)
        git(self.main, "push", "--quiet", "origin", "rust-migration")
        write(self.top / "trees/merged-dirty/stray.txt")
        self.branch("open")
        self.branch("closed")
        closed_local = self.branch("closed-local")
        git(closed_local, "commit", "--quiet", "--allow-empty", "-m", "Add: unpushed")
        self.branch("squashed")
        self.branch("fresh", commit=False)
        self.removable |= {self.top / "trees" / n for n in ("merged", "closed")}
        self.removable.add(self.top / "trees/squashed")
        # A closed PR's checkout with a commit origin lacks holds unpushed work.
        kept = ("merged-dirty", "open", "fresh", "closed-local")
        self.kept |= {self.top / "trees" / n for n in kept}
        reference = self.main / ".local/reference/openttd"
        git(self.main, "worktree", "add", "--quiet", "--detach", str(reference))
        self.kept.add(reference)
        self.fixture_local()

    def branch(self, name: str, commit: bool = True) -> Path:
        tree = self.top / "trees" / name
        git(self.main, "worktree", "add", "--quiet", "-b", name, str(tree))
        if commit:
            git(tree, "commit", "--quiet", "--allow-empty", "-m", f"Add: {name}")
            git(tree, "push", "--quiet", "-u", "origin", name)
        return tree

    def t3_tree(self, name: str, detached: bool = False) -> Path:
        tree = self.top / ".t3/worktrees/openttd-rust" / name
        git(
            self.main,
            "worktree",
            "add",
            "--quiet",
            *(["--detach"] if detached else ["-b", name]),
            str(tree),
        )
        self.age(tree, 2 * housekeeping.RUNNING_SECONDS)
        return tree

    def age(self, tree: Path, seconds: float) -> None:
        """Date the admin HEAD, index, reflog and top-level files SECONDS ago."""
        admin = Path(git(tree, "rev-parse", "--absolute-git-dir").strip())
        marks = [admin / "HEAD", admin / "index"]
        marks += [child for child in tree.iterdir() if child.is_file()]
        when = time.time() - seconds
        log = admin / "logs/HEAD"
        if log.exists():
            entries = log.read_text()
            log.write_text(re.sub(r"> \d+ ([-+]\d{4})", rf"> {int(when)} \1", entries))
        for mark in marks:
            if mark.exists():
                os.utime(mark, (when, when))

    def test_recently_active_t3_task_is_kept(self) -> None:
        """A detached, clean task without a live cwd is kept while its admin HEAD is recent."""
        tree = self.t3_tree("t3-active", detached=True)
        admin = Path(git(tree, "rev-parse", "--absolute-git-dir").strip())
        os.utime(admin / "HEAD")
        entries = housekeeping.list_worktrees(self.main)[1:]
        items = housekeeping.plan_worktrees(self.main, entries, pr_state)
        item = next(i for i in items if i.path == tree)
        self.assertFalse(item.remove, item.reason)
        self.assertIn("active", item.reason)
        for seconds, removable in (
            (4 * 3600 - 60, False),
            (4 * 3600 + 60, True),
        ):
            self.age(tree, seconds)
            items = housekeeping.plan_worktrees(self.main, entries, pr_state)
            item = next(i for i in items if i.path == tree)
            self.assertEqual(item.remove, removable, item.reason)

    def test_a_reflog_that_gc_rewrote_is_no_activity(self) -> None:
        """`git gc --auto` in one worktree rewrites every worktree's reflog."""
        tree = self.t3_tree("t3-gc")
        log = Path(git(tree, "rev-parse", "--absolute-git-dir").strip()) / "logs/HEAD"
        os.utime(log)
        self.assertFalse(housekeeping.recently_active(tree))
        commit = "0" * 40
        entry = f"{commit} {commit} t <t@t> {int(time.time())} +0000\tcommit: x\n"
        log.write_text(log.read_text() + entry)
        os.utime(log, (0, 0))
        self.assertTrue(housekeeping.recently_active(tree))

    def test_a_reference_names_the_whole_folder(self) -> None:
        for name, text, kept in (
            ("trial", "a trial of the trials, trial by trial", False),
            ("trial", "see `/tmp/x/trial`.", True),
            ("trial", "kept: /tmp/x/trial. And", True),
            ("trial", "Keep the `trial` worktree", True),
            ("trial", "/w/trial/.local", True),
            ("trial", "/w/trial-longer, /w/trial.md and `trial-longer`", False),
            ("t3-18", "/w/t3-18-longer", False),
            ("t3-18", "in t3-185c0669", False),
            ("t3-18", "in t3-18-b", False),
            ("t3-18", "kept: t3-18.", True),
            ("t3-18", "`.t3/worktrees/openttd-rust/t3-18/.local`", True),
        ):
            with self.subTest(name=name, text=text):
                found = housekeeping.retained_refusal(
                    self.main, Path("/w") / name, text
                )
                self.assertEqual(found is not None, kept)

    def test_recent_completed_tasks_bypass_only_activity_fallback(self) -> None:
        merged = self.review_checkout("recent-merged", "merged")
        closed = self.review_checkout("recent-closed", "closed")
        unpushed = self.review_checkout("recent-unpushed", "closed-local")
        ambiguous = self.t3_tree("recent-ambiguous", detached=True)
        # A checkout with no PR of its own at a merged head, such as a reviewer's
        # once the reviewed PR merges, is not finished by that merge.
        reviewing = self.review_checkout("recent-reviewing", "merged")
        protected = {
            name: self.review_checkout(f"recent-{name}", "merged")
            for name in ("dirty", "locked", "reference", "cwd", "writer")
        }
        for tree in (
            merged,
            closed,
            unpushed,
            ambiguous,
            reviewing,
            *protected.values(),
        ):
            admin = Path(git(tree, "rev-parse", "--absolute-git-dir").strip())
            os.utime(admin / "HEAD")
        write(protected["dirty"] / "untracked")
        git(self.main, "worktree", "lock", str(protected["locked"]))
        cwd = self.proc / "123/cwd"
        cwd.parent.mkdir()
        cwd.symlink_to(protected["cwd"])
        output = write(protected["writer"] / ".local/output.log")
        references = str(protected["reference"])
        states = {
            merged.name: "MERGED",
            closed.name: "CLOSED",
            unpushed.name: "CLOSED",
            **{tree.name: "MERGED" for tree in protected.values()},
        }
        with patch.dict(PR_STATES, states), held_output(output) as child:
            (self.proc / str(child.pid)).symlink_to(Path("/proc") / str(child.pid))
            items = {
                item.path: item
                for item in housekeeping.plan_worktrees(
                    self.main,
                    housekeeping.list_worktrees(self.main)[1:],
                    pr_state,
                    references,
                )
            }
            for tree in (merged, closed):
                self.assertTrue(items[tree].remove, items[tree].reason)
                self.assertIn(
                    "referenced",
                    housekeeping.remove(self.main, items[tree], str(tree)) or "",
                )
                late_cwd = self.proc / "124/cwd"
                late_cwd.parent.mkdir(exist_ok=True)
                late_cwd.symlink_to(tree)
                self.assertIn("cwd", housekeeping.remove(self.main, items[tree]) or "")
                late_cwd.unlink()
                self.assertIsNone(housekeeping.remove(self.main, items[tree]))
                self.assertFalse(tree.exists())
            self.assertIn("active", items[reviewing].reason)
            self.assertIn("unpushed", items[unpushed].reason)
            for tree in (unpushed, ambiguous, reviewing, *protected.values()):
                self.assertFalse(items[tree].remove, (tree, items[tree].reason))
                self.assertTrue(tree.exists())
            child_write(child)

    def test_detached_task_keeps_unpublished_commits(self) -> None:
        tree = self.t3_tree("t3-detached-unpublished", detached=True)

        def planned() -> housekeeping.Item:
            # Test retained history after the activity window has expired.
            future = time.time() + 2 * housekeeping.RUNNING_SECONDS
            with patch.object(housekeeping.time, "time", return_value=future):
                return next(
                    item
                    for item in housekeeping.plan_worktrees(
                        self.main,
                        housekeeping.list_worktrees(self.main)[1:],
                        pr_state,
                    )
                    if item.path == tree
                )

        self.assertTrue(planned().remove)
        write(tree / "work/unpublished.txt", "work not held by any branch\n")
        git(tree, "add", "work/unpublished.txt")
        git(tree, "commit", "--quiet", "-m", "Add: unpublished detached work")
        head = git(tree, "rev-parse", "HEAD").strip()
        self.age(tree, 2 * housekeeping.RUNNING_SECONDS)
        self.assertFalse(planned().remove)
        self.assertEqual(git(tree, "rev-parse", "HEAD").strip(), head)
        self.assertEqual(
            (tree / "work/unpublished.txt").read_text(), "work not held by any branch\n"
        )

        git(tree, "push", "--quiet", "origin", "HEAD:refs/heads/retained-detached")
        item = planned()
        self.assertTrue(item.remove, item.reason)
        self.assertEqual(
            git(self.main, "rev-parse", "origin/retained-detached").strip(), head
        )

    def planned(self, tree: Path) -> housekeeping.Item:
        return next(
            item
            for item in housekeeping.plan_worktrees(
                self.main, housekeeping.list_worktrees(self.main)[1:], pr_state
            )
            if item.path == tree
        )

    def test_finished_prs_keep_unpushed_commits_until_pushed(self) -> None:
        """A merged or closed PR's checkout with a commit origin lacks stays."""
        closed = self.top / "trees/closed-local"
        merged_later = self.branch("merged-later")
        git(merged_later, "commit", "--quiet", "--allow-empty", "-m", "Add: later")
        with patch.dict(PR_STATES, {"merged-later": "MERGED"}):
            for tree, name in (
                (closed, "closed-local"),
                (merged_later, "merged-later"),
            ):
                with self.subTest(name=name):
                    item = self.planned(tree)
                    self.assertFalse(item.remove, item.reason)
                    self.assertIn("unpushed", item.reason)
                    git(
                        tree,
                        "push",
                        "--quiet",
                        "origin",
                        f"HEAD:refs/heads/{name}-kept",
                    )
                    item = self.planned(tree)
                    self.assertTrue(item.remove, item.reason)
                    self.assertIsNone(housekeeping.remove(self.main, item))
                    self.assertFalse(tree.exists())
                    # Origin holds the commits under another name, so the branch stays.
                    self.assertIn(name, self.branches())

    def test_a_head_that_moves_after_planning_is_kept(self) -> None:
        """A commit made after planning keeps the checkout and its branch."""
        tree = self.top / "trees/merged"
        with patch.dict(PR_STATES, {"merged": "MERGED"}):
            item = self.planned(tree)
        self.assertTrue(item.remove, item.reason)
        self.assertEqual(item.branch, "merged")
        git(tree, "commit", "--quiet", "--allow-empty", "-m", "Add: after planning")
        head = git(tree, "rev-parse", "HEAD").strip()
        self.assertIn("head moved", housekeeping.remove(self.main, item) or "")
        self.assertTrue(tree.exists())
        self.assertEqual(git(self.main, "rev-parse", "merged").strip(), head)
        git(tree, "switch", "--quiet", "--detach", "HEAD~1")
        self.assertIn("head moved", housekeeping.remove(self.main, item) or "")
        self.assertTrue(tree.exists())

    def test_a_head_that_moves_during_the_permission_walk_is_kept(self) -> None:
        tree = self.top / "trees/merged"
        # Its own merged PR makes it removable under .t3/worktrees/ too.
        with patch.dict(PR_STATES, {"merged": "MERGED"}):
            item = self.planned(tree)
        self.assertTrue(item.remove, item.reason)
        real = housekeeping.writable

        def commit_during(path: Path) -> None:
            real(path)
            git(tree, "switch", "--quiet", "--detach")
            git(tree, "commit", "--quiet", "--allow-empty", "-m", "Add: unpublished")

        with patch.object(housekeeping, "writable", side_effect=commit_during):
            self.assertIn("head moved", housekeeping.remove(self.main, item) or "")
        self.assertTrue(tree.exists())

    def closed_item(self) -> tuple[Path, housekeeping.Item]:
        tree = self.top / "trees/closed"
        with patch.dict(PR_STATES, {"closed": "CLOSED"}):
            item = self.planned(tree)
        self.assertTrue(item.remove, item.reason)
        self.assertEqual(item.branch, "closed")
        return tree, item

    def after_checks(
        self, action: Callable[[], object]
    ) -> contextlib.AbstractContextManager[object]:
        """Run ACTION after removal's last check, before the worktree goes."""
        real = housekeeping.changed_refusal

        def then(planned: housekeeping.Item) -> str | None:
            refusal = real(planned)
            action()
            return refusal

        return patch.object(housekeeping, "changed_refusal", side_effect=then)

    def test_a_branch_that_moves_after_its_checkout_goes_is_kept(self) -> None:
        tree, item = self.closed_item()
        moved = git(
            self.main, "commit-tree", "-m", "Add: elsewhere", f"{item.head}^{{tree}}"
        ).strip()
        update = ["update-ref", "refs/heads/closed", moved, item.head]
        with self.after_checks(lambda: git(self.main, *update)):
            refusal = housekeeping.remove(self.main, item)
        self.assertIn("branch closed kept", refusal or "")
        self.assertFalse(tree.exists())
        self.assertEqual(git(self.main, "rev-parse", "closed").strip(), moved)

    def test_a_removed_checkouts_branch_and_its_config_go(self) -> None:
        _, item = self.closed_item()
        self.assertIsNone(housekeeping.remove(self.main, item))
        self.assertNotIn("closed", self.branches())
        config = subprocess.run(
            [
                "git",
                "-C",
                str(self.main),
                "config",
                "--get-regexp",
                "^branch[.]closed[.]",
            ],
            capture_output=True,
            text=True,
        )
        self.assertEqual(config.stdout, "")

    def test_a_branch_checked_out_again_elsewhere_is_kept(self) -> None:
        """Reattached at the planned tip after its checkout went, the branch stays."""
        tree, item = self.closed_item()
        git(self.main, "worktree", "remove", str(tree))
        again = self.top / "trees/closed-again"
        git(self.main, "worktree", "add", "--quiet", str(again), "closed")
        self.assertIn(
            "branch closed kept", housekeeping.delete_branch(self.main, item) or ""
        )
        self.assertEqual(git(self.main, "rev-parse", "closed").strip(), item.head)
        self.assertIn("origin", git(self.main, "config", "branch.closed.remote"))

    def test_finished_t3_and_protected_tasks(self) -> None:
        finished = self.t3_tree("t3-finished")
        detached = self.t3_tree("t3-detached", detached=True)
        protected = [
            self.t3_tree("t3-" + name)
            for name in (
                "dirty",
                "locked",
                "issue",
                "checkpoint",
                "deep",
                "anchor",
                "pinned",
                "open",
                "unmerged",
            )
        ]
        dirty, locked, issue, checkpoint, deep, anchor, pinned, open_tree, unmerged = (
            protected
        )
        git(unmerged, "commit", "--quiet", "--allow-empty", "-m", "Add: unfinished")
        write(dirty / "untracked")
        git(self.main, "worktree", "lock", str(locked))
        write(deep / ".local/output")
        write(anchor / ".local/output")
        write(pinned / ".local/runtime/provenance.json", "{}")
        write(
            self.main / ".local/deep/99999999/report.json",
            json.dumps({"output": str(deep / ".local/output")}),
        )
        write(
            self.main / "tools/simulation/instructions.py",
            f'RUNTIME = "{anchor}/.local/output"',
        )
        references = f"Open issue body: {issue}\nResume checkpoint: `{checkpoint.name}`"
        with patch.dict(PR_STATES, {open_tree.name: "OPEN"}):
            items = housekeeping.plan_worktrees(
                self.main,
                housekeeping.list_worktrees(self.main)[1:],
                pr_state,
                references,
            )
        candidates = {item.path: item for item in items}
        self.assertTrue(candidates[finished].remove)
        self.assertTrue(candidates[detached].remove)
        for tree in protected:
            self.assertFalse(candidates[tree].remove, (tree, candidates[tree].reason))
        for tree in (finished, detached):
            self.assertIsNone(
                housekeeping.remove(self.main, candidates[tree], references)
            )
            self.assertFalse(tree.exists())
        for tree in protected:
            self.assertTrue(tree.exists())

    def test_cwd_and_references_are_rechecked_at_removal(self) -> None:
        tree = self.t3_tree("t3-cwd")
        item = next(
            i
            for i in housekeeping.plan_worktrees(
                self.main, housekeeping.list_worktrees(self.main)[1:], pr_state
            )
            if i.path == tree
        )
        self.assertTrue(item.remove)
        cwd = self.proc / "123/cwd"
        cwd.parent.mkdir()
        folder = tree / "src"
        folder.mkdir()
        cwd.symlink_to(folder)
        self.assertIn("cwd", housekeeping.remove(self.main, item) or "")
        self.assertTrue(tree.exists())
        cwd.unlink()
        self.assertIn(
            "referenced", housekeeping.remove(self.main, item, str(tree)) or ""
        )
        self.assertIsNone(housekeeping.remove(self.main, item))

    def hidden_process_plan(
        self, name: str, offset: float, missing: str = "", comm: str = "job"
    ) -> bool:
        """Plan with a same-user process whose cwd is unreadable, started OFFSET
        seconds after the worktree was created; return whether it is removable."""
        tree = self.t3_tree(name)
        creation = housekeeping.created(tree)
        assert creation is not None
        self.assertGreater(creation, 0)
        boot, ticks = int(creation) - 3600, os.sysconf("SC_CLK_TCK")
        write(self.proc / "stat", f"cpu  1 2 3\nbtime {boot}\n")
        start = round((creation + offset - boot) * ticks)
        fields = " ".join(["0"] * 18)
        write(self.proc / "88/stat", f"88 (a (job)) S {fields} {start} 0 0\n")
        write(self.proc / "88/comm", f"{comm}\n")
        if missing:
            target = (
                self.proc / "88/stat"
                if missing == "start"
                else self.proc / "stat"
                if missing == "boot"
                else tree / ".git"
            )
            target.unlink()
        original = Path.resolve

        def resolve(path: Path, strict: bool = False) -> Path:
            if path.parent.name == "88" and path.name == "cwd":
                raise PermissionError(errno.EACCES, "Permission denied")
            return original(path, strict=strict)

        with patch.object(Path, "resolve", resolve):
            return housekeeping.worktree_refusal(self.main, tree, "") is None

    def test_uninspectable_cwd_keeps_worktree(self) -> None:
        # A job started inside the live worktree, then made non-dumpable.
        self.assertFalse(self.hidden_process_plan("t3-hidden-cwd", 60))

    def test_uninspectable_session_manager_cwd_is_ignored(self) -> None:
        # The user's `systemd --user` may start after a worktree was created.
        self.assertTrue(self.hidden_process_plan("t3-manager", 60, comm="systemd"))

    def test_loose_file_in_run_folder_follows_idle_rule(self) -> None:
        log = write(self.top / "local/verification/run.log")
        now = log.stat().st_mtime
        for at, removable in (
            (now, False),
            (now + 2 * housekeeping.RUNNING_SECONDS, True),
        ):
            items = housekeeping.plan_local(self.top / "local", at)
            self.assertEqual(next(i for i in items if i.path == log).remove, removable)

    def test_uninspectable_cwd_older_than_worktree_is_ignored(self) -> None:
        # `(sd-pam)` and other session processes predate every task worktree.
        self.assertTrue(self.hidden_process_plan("t3-old-hidden-cwd", -60))

    def test_uninspectable_cwd_with_unknown_time_keeps_worktree(self) -> None:
        for missing in ("start", "boot", "creation"):
            with (
                self.subTest(missing=missing),
                patch.object(housekeeping.time, "time", return_value=0),
            ):
                self.assertFalse(
                    self.hidden_process_plan(f"t3-unknown-{missing}", -60, missing)
                )

    def test_process_start_rounding_keeps_worktree(self) -> None:
        for ticks, creation in ((10000, 1100.5), (10000, 1100.005)):
            with self.subTest(creation=creation):
                write(self.proc / "stat", "cpu 1 2 3\nbtime 1000\n")
                write(
                    self.proc / "88/stat",
                    f"88 (a (job)) S {'0 ' * 18}{ticks} 0 0\n",
                )
                with patch.object(housekeeping.os, "sysconf", return_value=100):
                    latest = housekeeping.started(self.proc / "88")
                assert latest is not None
                self.assertGreater(latest, creation)
                self.assertAlmostEqual(latest, 1101.01)

    def test_foreign_process_is_skipped_and_same_user_cwd_kept(self) -> None:
        init = Path("/proc/1")
        try:
            (init / "cwd").resolve(strict=True)
            self.skipTest("init's cwd is readable here")
        except PermissionError:
            pass
        self.assertNotEqual(init.stat().st_uid, os.geteuid())
        (self.proc / "1").symlink_to(init)
        tree = self.t3_tree("t3-foreign-cwd")

        def planned() -> housekeeping.Item:
            return next(
                i
                for i in housekeeping.plan_worktrees(
                    self.main, housekeeping.list_worktrees(self.main)[1:], pr_state
                )
                if i.path == tree
            )

        self.assertTrue(planned().remove, planned().reason)
        (self.proc / "123").mkdir()
        (self.proc / "123/cwd").symlink_to(tree)
        self.assertEqual(planned().reason, "live process cwd inside worktree")

    def test_dangling_runtime_link_keeps_live_target_protection(self) -> None:
        tree = self.t3_tree("t3-runtime-links")
        runtime = tree / ".local/runtime"
        runtime.mkdir(parents=True)
        (runtime / "game").symlink_to(self.top / "missing-game")
        # As a game's search for files can leave one.
        (runtime / "loop.obg").symlink_to("loop.obg")
        target = write(self.top / "target.log")
        (runtime / "output").symlink_to(target)
        with held_output(target) as child:
            (self.proc / str(child.pid)).symlink_to(Path("/proc") / str(child.pid))
            handles, _ = housekeeping.open_outputs()
            for error in (None, "hidden process descriptors"):
                with self.subTest(error=error):
                    self.assertEqual(
                        housekeeping.output_refusal(
                            tree, handles if error is None else [], error
                        ),
                        "live open output handle",
                    )
            child_write(child)
            self.assertEqual(target.read_text(), "xvisible\n")
        for error in (None, "hidden process descriptors"):
            with self.subTest(error=error):
                self.assertIsNone(housekeeping.output_refusal(tree, [], error))
        item = housekeeping.Item(tree, True, "finished T3 task", True)
        self.assertIsNone(housekeeping.remove(self.main, item))
        self.assertFalse(tree.exists())
        self.assertEqual(target.read_text(), "xvisible\n")

    def fixture_local(self) -> None:
        local = self.main / ".local"
        sim = local / "simulation"
        integrated = git(self.main, "rev-parse", "HEAD").strip()
        candidate = json.dumps({"candidate_commit": integrated})
        # An open PR's head is not on the base, so its runs may be its evidence.
        open_head = git(self.top / "trees/open", "rev-parse", "HEAD").strip()
        unintegrated = json.dumps({"candidate_commit": open_head})
        profile = "scenario/plain/candidate/callgrind.out"
        stale = read_only(sim / "20260101T000000Z-1/ro").parent
        write(stale / "report.json", candidate)
        write(sim / "20260102T000000Z-2/report.json", candidate)
        write(sim / "20260102T000000Z-2" / profile)
        write(sim / "20260103T000000Z-3/report.json", candidate)
        write(sim / "20260103T000000Z-3" / profile)
        write(sim / "20260104T000000Z-4/report.json")
        write(sim / "20260105T000000Z-5/scenario/log")
        interrupted = write(sim / "20260106T000000Z-6/scenario/log").parents[1]
        old = time.time() - 2 * housekeeping.RUNNING_SECONDS
        for path in (interrupted, interrupted / "scenario"):
            os.utime(path, (old, old))
        coverage = write(local / "coverage/20260101T000000Z/zero.log").parent
        os.utime(coverage, (old, old))
        os.utime(coverage / "zero.log", (old, old))
        current = f'{{"simulation_report": "{sim}/20260104T000000Z-4/report.json"}}'
        deep_old = json.dumps({"commit": integrated})
        write(local / "deep/20260101T000000Z-aaaa/report.json", deep_old)
        write(local / "deep/20260102T000000Z-bbbb/report.json", current)
        self.removable |= {
            stale,
            sim / "20260102T000000Z-2",
            interrupted,
            coverage,
            write(
                local / "verification/20260101T000000.000000Z/report.json", candidate
            ).parent,
            local / "deep/20260101T000000Z-aaaa",
            write(local / "adhoc.log"),
            write(local / "comparison-logs/a.log").parent,
        }
        runtime = local / "tip-profile-anchored-runtime"
        write(runtime / "provenance.json", "{}")
        read_only(runtime / "runtime/usr/lib")
        self.kept |= {
            sim / "20260103T000000Z-3",
            sim / "20260104T000000Z-4",
            sim / "20260105T000000Z-5",
            write(sim / "20260109T000000Z-9/report.json", unintegrated).parent,
            write(sim / "20260110T000000Z-10/report.json", "{}").parent,
            local / "deep/20260102T000000Z-bbbb",
            runtime,
            write(local / "compiler-cache/entry").parent,
            write(local / "ci-logs/owner/repo/1/1/2.log").parents[4],
            write(local / "build-reference/openttd").parent,
            write(local / "cargo/env").parent,
            write(local / "rustup/settings.toml").parent,
            write(local / "deps/usr/lib").parents[1],
            write(local / "speed-reference-profiles/p.callgrind.out").parent,
            write(local / "deep.lock", ""),
            write(local / "mystery/output").parent,
        }

    def test_ci_log_cache_is_known_and_kept(self) -> None:
        local = self.top / "local"
        cache = write(local / "ci-logs/owner/repo/1/1/2.log").parents[4]
        [item] = housekeeping.plan_local(local, time.time())
        self.assertEqual(item.path, cache)
        self.assertFalse(item.remove, item.reason)
        self.assertIn("tools/ci.py log", item.reason)

    def test_explicit_older_profile_references_survive_symlinked_output(self) -> None:
        local = self.main / ".local"
        simulation = local / "simulation"
        older = simulation / "20260102T000000Z-2"
        unreferenced = simulation / "20260101T000000Z-1"
        profile = older / "scenario/plain/candidate/callgrind.out"
        storage = self.top / "storage"
        storage.mkdir()
        simulation.rename(storage / "simulation")
        simulation.symlink_to(storage / "simulation", target_is_directory=True)
        local.rename(storage / "local")
        local.symlink_to(storage / "local", target_is_directory=True)
        for reference in (
            "`.local/simulation/20260102T000000Z-2`",
            "Retained profiles under `.local/simulation/`:\n  - older profile, `20260102T000000Z-2`;",
            str(older),
            str(profile),
            str(older.resolve()),
            str(profile.resolve()),
        ):
            with self.subTest(reference=reference):
                removals = self.run_main(references=reference)
                self.assertNotIn(older, removals)
                self.assertIn(unreferenced, removals)
                self.assertTrue(profile.is_file())
        self.assertIn(older, self.run_main())

    def test_partial_profile_keeps_other_scenarios_until_replaced(self) -> None:
        simulation = self.main / ".local/simulation"
        earlier = simulation / "20260103T000000Z-3"
        later = simulation / "20260107T000000Z-7"
        write(earlier / "other/plain/candidate/callgrind.out")
        write(later / "scenario/plain/candidate/callgrind.out")
        write(later / "report.json", "{}")
        self.assertNotIn(earlier, self.run_main())
        self.run_main("--apply")
        self.assertTrue((earlier / "other/plain/candidate/callgrind.out").is_file())
        self.assertTrue((later / "scenario/plain/candidate/callgrind.out").is_file())

        replacement = simulation / "20260108T000000Z-8"
        write(replacement / "other/plain/candidate/callgrind.out")
        write(replacement / "report.json", "{}")
        self.assertIn(earlier, self.run_main())
        self.run_main("--apply")
        self.assertFalse(earlier.exists())
        self.assertTrue((later / "scenario/plain/candidate/callgrind.out").is_file())
        self.assertTrue((replacement / "other/plain/candidate/callgrind.out").is_file())

    def test_live_outputs_and_parents_survive_until_close(self) -> None:
        local = self.main / ".local"
        for path in (local / "live.log", local / "coverage/old/output.log"):
            with self.subTest(path=path):
                write(path)
                with held_output(path) as child:
                    (self.proc / str(child.pid)).symlink_to(
                        Path("/proc") / str(child.pid)
                    )
                    old = time.time() - 2 * housekeeping.RUNNING_SECONDS
                    for entry in (path, path.parent):
                        os.utime(entry, (old, old))
                    target = path if path.parent == local else path.parent
                    self.assertNotIn(target, self.run_main())
                    self.run_main("--apply")
                    child_write(child)
                    self.assertEqual(path.read_text(), "xvisible\n")
                os.utime(path, (old, old))
                os.utime(path.parent, (old, old))
                self.assertIn(target, self.run_main())
                self.run_main("--apply")
                self.assertFalse(target.exists())

    def _assert_permission_race_skipped(
        self, tree: Path, process: Path, *, exited: bool
    ) -> None:
        original_stat = Path.stat
        original_resolve = Path.resolve
        original_iterdir = Path.iterdir
        foreign_uid = os.geteuid() + 1

        def make_stat() -> Callable[..., os.stat_result]:
            calls = 0

            def stat_fn(path: Path, *, follow_symlinks: bool = True) -> os.stat_result:
                nonlocal calls
                if path != process:
                    return original_stat(path, follow_symlinks=follow_symlinks)
                calls += 1
                if calls < 2:
                    return original_stat(path, follow_symlinks=follow_symlinks)
                if exited:
                    raise FileNotFoundError(errno.ENOENT, "No such file or directory")
                real = original_stat(path, follow_symlinks=follow_symlinks)
                return os.stat_result(
                    (
                        real.st_mode,
                        real.st_ino,
                        real.st_dev,
                        real.st_nlink,
                        foreign_uid,
                        real.st_gid,
                        real.st_size,
                        real.st_atime,
                        real.st_mtime,
                        real.st_ctime,
                    )
                )

            return stat_fn

        def resolve_fn(path: Path, strict: bool = False) -> Path:
            if path == process / "cwd":
                raise PermissionError(errno.EACCES, "Permission denied")
            return original_resolve(path, strict=strict)

        def iterdir_fn(path: Path) -> Iterator[Path]:
            if path == process / "fd":
                raise PermissionError(errno.EACCES, "Permission denied")
            return original_iterdir(path)

        with (
            patch.object(Path, "stat", make_stat()),
            patch.object(Path, "resolve", resolve_fn),
        ):
            self.assertIsNone(housekeeping.cwd_refusal(tree))
        with (
            patch.object(Path, "stat", make_stat()),
            patch.object(Path, "iterdir", iterdir_fn),
        ):
            _, error = housekeeping.open_outputs()
            self.assertIsNone(error)

    def test_cwd_and_outputs_skip_process_that_changes_uid_or_exits_on_permission_error(
        self,
    ) -> None:
        """A process that transitions to another UID or exits between stat and
        inspection must not block worktree removal or output checks (#1742)."""
        tree = self.t3_tree("t3-uid-race")
        process = self.proc / "89"
        (process / "fd").mkdir(parents=True)
        write(process / "comm", "helper\n")
        for exited in (False, True):
            with self.subTest(exited=exited):
                self._assert_permission_race_skipped(tree, process, exited=exited)

    @contextlib.contextmanager
    def unreadable_held_output(self, path: Path) -> Generator[subprocess.Popen[str]]:
        """Hold PATH open in a child whose fake /proc/<pid>/fd raises PermissionError,
        without making the host process non-dumpable via prctl (#1742)."""
        with held_output(path) as child:
            proc_entry = self.proc / str(child.pid)
            (proc_entry / "fd").mkdir(parents=True)
            write(proc_entry / "comm", "python3\n")
            (proc_entry / "cwd").symlink_to(Path("/proc") / str(child.pid) / "cwd")
            original = Path.iterdir

            def iterdir(target: Path) -> Iterator[Path]:
                if target == proc_entry / "fd":
                    raise PermissionError(errno.EACCES, "Permission denied")
                return original(target)

            try:
                with patch.object(Path, "iterdir", iterdir):
                    yield child
            finally:
                shutil.rmtree(proc_entry, ignore_errors=True)

    def test_unreadable_same_user_output_prevents_deletion(self) -> None:
        path = write(self.main / ".local/private.log")
        item = next(
            i
            for i in housekeeping.plan_local(path.parent, time.time())
            if i.path == path
        )
        with self.unreadable_held_output(path) as child:
            # Host /proc/<pid>/cwd stays readable so concurrent housekeeping is unaffected.
            self.assertTrue(
                (Path("/proc") / str(child.pid) / "cwd").resolve(strict=True).is_dir()
            )
            self.assertNotIn(path, self.run_main())
            self.assertEqual(
                housekeeping.remove(self.main, item), "live open output handle"
            )
            child_write(child)
            self.assertEqual(path.read_text(), "xvisible\n")
        self.assertIn(path, self.run_main())
        self.assertIsNone(housekeeping.remove(self.main, item))
        self.assertFalse(path.exists())

    def test_a_session_managers_hidden_descriptors_hide_no_output(self) -> None:
        """Its error made every run ask the kernel about each file of each tree."""
        process = self.proc / "88"
        (process / "fd").mkdir(parents=True)
        original = Path.iterdir

        def iterdir(path: Path) -> Iterator[Path]:
            if path == process / "fd":
                raise PermissionError(errno.EACCES, "Permission denied")
            return original(path)

        with patch.object(Path, "iterdir", iterdir):
            for comm, shown in (("systemd", False), ("(sd-pam)", False), ("a", True)):
                with self.subTest(comm):
                    write(process / "comm", f"{comm}\n")
                    _, error = housekeeping.open_outputs()
                    self.assertEqual(error is not None, shown)

    def test_unreadable_process_does_not_keep_unrelated_closed_outputs(self) -> None:
        path = write(self.main / ".local/private.log")
        closed = write(self.main / ".local/closed.log")
        with self.unreadable_held_output(path) as child:
            listed = self.run_main()
            self.assertNotIn(path, listed)
            self.assertIn(closed, listed)
            self.run_main("--apply")
            self.assertFalse(closed.exists())
            child_write(child)
            self.assertEqual(path.read_text(), "xvisible\n")

    def test_unreadable_output_subdirectory_fails_closed(self) -> None:
        folder = self.main / ".local/coverage/unreadable"
        path = write(folder / "private/output.log")
        with self.unreadable_held_output(path) as child:
            item = housekeeping.Item(folder, True, "idle output")
            path.parent.chmod(stat.S_IXUSR)
            try:
                handles, error = housekeeping.open_outputs()
                self.assertIsNotNone(error)
                self.assertIn(
                    "cannot inspect output candidate",
                    housekeeping.output_refusal(folder, handles, error) or "",
                )
                self.assertIn(
                    "cannot inspect output candidate",
                    housekeeping.remove(self.main, item) or "",
                )
            finally:
                path.parent.chmod(stat.S_IRWXU)
            child_write(child)
            self.assertEqual(path.read_text(), "xvisible\n")

    def test_opened_after_planning_is_protected_at_removal(self) -> None:
        path = write(self.main / ".local/late.log")
        item = next(
            i
            for i in housekeeping.plan_local(path.parent, time.time())
            if i.path == path
        )
        self.assertTrue(item.remove)
        with held_output(path) as child:
            (self.proc / str(child.pid)).symlink_to(Path("/proc") / str(child.pid))
            self.assertIn("live", housekeeping.remove(self.main, item) or "")
            child_write(child)
            self.assertEqual(path.read_text(), "xvisible\n")
        self.assertIsNone(housekeeping.remove(self.main, item))
        self.assertFalse(path.exists())

    def test_replaced_output_candidates_are_kept(self) -> None:
        for directory, during in (
            (False, False),
            (False, True),
            (True, False),
            (True, True),
        ):
            with self.subTest(directory=directory, during_inspection=during):
                path = self.main / ".local" / f"replaced-{int(directory)}-{int(during)}"
                write(path / "output.log" if directory else path)
                item = housekeeping.Item(path, True, "idle output")
                retained = path.with_name(path.name + ".retained")

                def replace_output(
                    path: Path = path,
                    retained: Path = retained,
                    directory: bool = directory,
                ) -> tuple[list[housekeeping.OutputHandle], None]:
                    path.rename(retained)
                    write(path / "new.log" if directory else path, "new output")
                    return [], None

                if during:
                    with patch.object(housekeeping, "open_outputs", replace_output):
                        refusal = housekeeping.remove(self.main, item)
                else:
                    replace_output()
                    refusal = housekeeping.remove(self.main, item)
                self.assertIn("identity changed", refusal or "")
                self.assertEqual(
                    (path / "new.log" if directory else path).read_text(), "new output"
                )
                self.assertTrue(retained.exists())

    def run_main(
        self,
        *arguments: str,
        issues: housekeeping.IssueState = lambda *_: "OPEN",
        references: str = "",
    ) -> list[Path]:
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            code = housekeeping.main(
                [*arguments, "--repo", str(self.main)],
                pr_state,
                lambda _: references,
                issues,
            )
        self.assertEqual(code, 0)
        lines = output.getvalue().splitlines()
        removals = [line for line in lines if line.startswith("remove ")]
        return [Path(line.split(maxsplit=2)[2].rsplit(" (", 1)[0]) for line in removals]

    def review_checkout(self, name: str, of: str) -> Path:
        """A T3 checkout on its own branch that pushes to OF's branch."""
        tree = self.top / ".t3/worktrees/openttd-rust" / name
        git(self.main, "worktree", "add", "--quiet", "-b", name, str(tree), of)
        self.age(tree, 2 * housekeeping.RUNNING_SECONDS)
        return tree

    def test_pushed_review_checkouts_stale_locks_and_missing_folders(self) -> None:
        self.branch("pr-head")
        pushed, unpushed, dirty, merged_lock, open_lock = (
            self.review_checkout(f"review-{name}", "pr-head")
            for name in ("pushed", "unpushed", "dirty", "merged-lock", "open-lock")
        )
        git(unpushed, "commit", "--quiet", "--allow-empty", "-m", "Add: unpushed")
        write(dirty / "untracked")
        git(self.main, "worktree", "lock", "--reason", "Review #900", str(merged_lock))
        git(self.main, "worktree", "lock", "--reason", "Fixing #901", str(open_lock))
        missing = self.review_checkout("review-missing", "pr-head")
        housekeeping.writable(missing)
        shutil.rmtree(missing)
        removed = {pushed, merged_lock, missing}
        states = {900: "CLOSED\n", 901: "OPEN\n"}.get
        with patch.dict(PR_STATES, {"pr-head": "OPEN"}):
            listed = set(self.run_main(issues=lambda _, n: states(n) or ""))
            self.assertEqual(listed, removed | self.removable)
            self.run_main("--apply", issues=lambda _, n: states(n) or "")
        for tree in removed:
            self.assertFalse(tree.exists(), tree)
        for tree in (unpushed, dirty, open_lock):
            self.assertTrue(tree.exists(), tree)
        records = git(self.main, "worktree", "list", "--porcelain")
        self.assertNotIn(f"worktree {missing}\n", records)
        self.assertIn(f"worktree {open_lock}\nHEAD", records)
        # Review branches have no same-head origin branch, so they stay.
        self.assertIn("review-pushed", self.branches())

    def branches(self) -> set[str]:
        return set(git(self.main, "branch", "--format=%(refname:short)").split())

    def build(self, tree: Path, seconds: float) -> Path:
        """A git-ignored build-rust; the tree's marks and every build entry SECONDS old."""
        build = tree / "build-rust"
        write(build / "cargo/release/libopenttd_gui.a")
        write(build / "CMakeCache.txt")
        self.age(tree, seconds)
        when = time.time() - seconds
        for folder, directories, files in os.walk(build):
            for name in directories + files:
                os.utime(os.path.join(folder, name), (when, when))
        return build

    def planned_builds(self, references: str = "") -> dict[Path, housekeeping.Item]:
        items = housekeeping.plan_worktrees(
            self.main,
            housekeeping.list_worktrees(self.main)[1:],
            pr_state,
            references,
        )
        items = housekeeping.with_builds(
            self.main, items, pr_state, references, housekeeping.IDLE_HOURS
        )
        return {item.path: item for item in items if item.path.name == "build-rust"}

    def test_kept_worktree_builds_are_reclaimed_when_finished_or_idle(self) -> None:
        """#824: finished or idle kept worktrees lose only build-rust."""
        idle = housekeeping.IDLE_HOURS * 3600
        dirty = self.top / "trees/merged-dirty"  # merged, kept because dirty
        write(dirty / "staged.txt", "staged\n")
        git(dirty, "add", "staged.txt")
        finished = self.build(dirty, 60)  # recent, but its work is merged
        over = self.build(self.t3_tree("t3-review-over"), idle + 60)  # open PR
        under = self.build(self.t3_tree("t3-review-under"), idle - 60)  # active
        live, locked, issue, linked = (
            self.t3_tree(f"t3-{name}") for name in ("live", "locked", "issue", "linked")
        )
        for tree in (live, locked, issue):
            self.build(tree, idle + 60)
        git(self.main, "worktree", "lock", str(locked))
        cwd = self.proc / "123/cwd"
        cwd.parent.mkdir()
        cwd.symlink_to(live / "build-rust")
        target = write(self.top / "shared-build/CMakeCache.txt").parent
        (linked / "build-rust").symlink_to(target)
        self.age(linked, idle + 60)
        # Listed by its resolved path, outside the main checkout.
        # An idle non-T3 checkout under an open PR keeps its build (ruling B).
        plain = self.build(self.top / "trees/open", idle + 60)
        profile = self.top / "storage/worktrees/root-profile-824"
        git(self.main, "worktree", "add", "--quiet", "--detach", str(profile))
        self.build(profile, idle + 60)
        references = f"Retained: {issue.name}"
        states = {"t3-review-over": "OPEN", "t3-review-under": "OPEN", "open": "OPEN"}
        with patch.dict(PR_STATES, states):
            builds = self.planned_builds(references)
            listed = self.run_main(references=references)
        self.assertIn("merged/closed", builds[finished].reason)
        self.assertIn("idle 2h", builds[over].reason)
        for build in (finished, over):
            self.assertTrue(builds[build].remove, builds[build].reason)
            self.assertIn(build, listed)
        expected = {
            under: "active within 2h",
            live / "build-rust": "live process cwd",
            locked / "build-rust": "locked",
            issue / "build-rust": "referenced",
            linked / "build-rust": "symlinked",
            plain: "not a T3 task",
            profile / "build-rust": "retained profile",
        }
        for build, reason in expected.items():
            self.assertFalse(builds[build].remove, builds[build].reason)
            self.assertIn(reason, builds[build].reason)
            self.assertNotIn(build, listed)

        # Activity after planning keeps an idle build; the next plan reclaims it.
        os.utime(over / "CMakeCache.txt")
        self.assertIn(
            "activity", housekeeping.remove(self.main, builds[over], references) or ""
        )
        self.build(over.parent, idle + 60)
        for build in (finished, over):
            self.assertIsNone(housekeeping.remove(self.main, builds[build], references))
            self.assertFalse(build.exists(), build)
            self.assertTrue(build.parent.exists(), build.parent)
        # The dirty checkout keeps its staged and untracked files.
        self.assertEqual(git(dirty, "diff", "--cached", "--name-only"), "staged.txt\n")
        self.assertTrue((dirty / "stray.txt").exists())
        for build in expected:
            self.assertTrue(build.exists(), build)
        self.assertTrue((target / "CMakeCache.txt").exists())

    def test_untracked_top_level_files_count_as_build_activity(self) -> None:
        idle = housekeeping.IDLE_HOURS * 3600
        tree = self.t3_tree("t3-scratch")
        build = self.build(tree, idle + 60)
        scratch = write(tree / "fresh-untracked.txt")
        with patch.dict(PR_STATES, {tree.name: "OPEN"}):
            self.assertIn("active within", self.planned_builds()[build].reason)
            when = time.time() - idle - 60
            os.utime(scratch, (when, when))
            item = self.planned_builds()[build]
            self.assertTrue(item.remove, item.reason)
            os.utime(scratch)  # written between planning and removal
            self.assertIn("activity", housekeeping.remove(self.main, item) or "")
        self.assertTrue(build.exists())

    def test_tracked_or_staged_build_files_keep_the_build(self) -> None:
        idle = housekeeping.IDLE_HOURS * 3600
        staged_tree, late_tree = self.t3_tree("t3-staged"), self.t3_tree("t3-late")
        staged = self.build(staged_tree, idle + 60)
        late = self.build(late_tree, idle + 60)
        git(staged_tree, "add", "-f", "build-rust/CMakeCache.txt")
        self.age(staged_tree, idle + 60)
        with patch.dict(PR_STATES, {"t3-staged": "OPEN", "t3-late": "OPEN"}):
            builds = self.planned_builds()
            self.assertFalse(builds[staged].remove, builds[staged].reason)
            self.assertIn("tracked or staged", builds[staged].reason)
            self.assertTrue(builds[late].remove, builds[late].reason)
            # Staged after planning: the removal recheck keeps it.
            git(late_tree, "add", "-f", "build-rust/CMakeCache.txt")
            self.build(late_tree, idle + 60)
            self.assertIn(
                "tracked or staged", housekeeping.remove(self.main, builds[late]) or ""
            )
        for tree in (staged_tree, late_tree):
            self.assertEqual(
                git(tree, "diff", "--cached", "--name-only"),
                "build-rust/CMakeCache.txt\n",
            )
            self.assertTrue((tree / "build-rust/CMakeCache.txt").exists())

    def test_activity_during_output_inspection_keeps_the_build(self) -> None:
        idle = housekeeping.IDLE_HOURS * 3600
        tree = self.t3_tree("t3-inspected")
        build = self.build(tree, idle + 60)
        with patch.dict(PR_STATES, {tree.name: "OPEN"}):
            item = self.planned_builds()[build]
        self.assertTrue(item.remove, item.reason)
        inspect = housekeeping.open_outputs

        def touched_during_scan() -> tuple[list[housekeeping.OutputHandle], str | None]:
            os.utime(build / "CMakeCache.txt")
            return inspect()

        with patch.object(housekeeping, "open_outputs", touched_during_scan):
            self.assertIn("activity", housekeeping.remove(self.main, item) or "")
        self.assertTrue((build / "CMakeCache.txt").exists())

    def test_idle_boundary_uses_the_option(self) -> None:
        tree = self.t3_tree("t3-boundary")
        build = self.build(tree, 3 * 3600)
        with patch.dict(PR_STATES, {tree.name: "OPEN"}):
            self.assertNotIn(build, self.run_main("--idle-hours", "3.1"))
            self.assertIn(build, self.run_main("--idle-hours", "2.9"))
            self.assertIn(build, self.run_main("--apply", "--idle-hours", "2.9"))
        self.assertFalse(build.exists())
        self.assertTrue(tree.exists())

    def test_an_unfinished_deep_run_and_what_it_names_are_kept(self) -> None:
        local = self.top / "deep-checkout/.local"
        integrated = git(self.main, "rev-parse", "HEAD").strip()
        soak = local / "simulation/20260101T000000Z-simulate-soak"
        write(soak / "report.json", json.dumps({"candidate_commit": integrated}))
        write(soak / "run.json")
        sanitized = local / "simulation/20260101T000000Z-simulate-sanitized"
        write(sanitized / "results/a.json")
        run = local / "deep/20260101T000000Z-abc"
        record = {"members": {m.name: {"run_dir": str(m)} for m in (soak, sanitized)}}
        write(run / "run.json", json.dumps(record))
        old = time.time() - 2 * housekeeping.RUNNING_SECONDS
        for path in (*local.rglob("*"), local):
            os.utime(path, (old, old))
        items = {
            item.path: item for item in housekeeping.plan_local(local, time.time())
        }
        self.assertEqual(items[run].reason, "unfinished deep run")
        for member in (soak, sanitized):
            self.assertFalse(items[member].remove, items[member].reason)
            self.assertEqual(items[member].reason, "named by an unfinished deep run")
        write(run / "report.json", json.dumps({"commit": integrated}))
        items = {
            item.path: item for item in housekeeping.plan_local(local, time.time())
        }
        self.assertEqual(items[run].reason, "current deep report")

    def test_a_worktree_holding_an_unfinished_deep_run_keeps_its_build(self) -> None:
        tree = self.top / "trees/merged"
        write(tree / ".local/deep/20260101T000000Z-abc/run.json", "{}")
        build = self.build(tree, housekeeping.IDLE_HOURS * 3600 + 60)
        self.assertNotIn(tree, self.run_main())
        self.assertNotIn(build, self.run_main("--apply"))
        self.assertTrue((build / "CMakeCache.txt").exists())
        self.assertIn("unfinished deep run", self.planned_builds()[build].reason)

    def nested(self, outer: Path, name: str = "s1-base") -> Path:
        """A detached worktree inside OUTER's ignored .local, as merge 189 had."""
        inner = outer / ".local" / name
        git(self.main, "worktree", "add", "--quiet", "--detach", str(inner))
        self.age(inner, 2 * housekeeping.RUNNING_SECONDS)
        return inner

    def merged_task(self, name: str) -> Path:
        """A finished T3 checkout whose branch merged into the base."""
        tree = self.t3_tree(name)
        git(tree, "commit", "--quiet", "--allow-empty", "-m", f"Add: {name}")
        git(tree, "push", "--quiet", "-u", "origin", name)
        git(self.main, "merge", "--quiet", "--no-ff", "-m", "Add: merge", name)
        git(self.main, "push", "--quiet", "origin", "rust-migration")
        self.age(tree, 2 * housekeeping.RUNNING_SECONDS)
        return tree

    def run_main_output(self, *arguments: str) -> str:
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            code = housekeeping.main(
                [*arguments, "--repo", str(self.main)],
                pr_state,
                lambda _: "",
                lambda *_: "OPEN",
            )
        self.assertEqual(code, 0)
        return output.getvalue()

    def test_a_checkout_holding_a_kept_worktree_is_kept(self) -> None:
        idle = housekeeping.IDLE_HOURS * 3600
        outer = self.merged_task("t3-outer")
        inner = self.nested(outer)
        write(inner / "untracked.txt")  # dirty: the inner checkout is kept
        build = self.build(inner, idle + 60)
        self.age(outer, 2 * housekeeping.RUNNING_SECONDS)
        output = self.run_main_output("--apply")
        self.assertIn(f"keep         - {outer} (holds kept worktree s1-base)", output)
        self.assertIn("remove", output.split(str(build))[0].splitlines()[-1])
        self.assertTrue((inner / "untracked.txt").exists())
        self.assertFalse(build.exists())
        self.assertTrue(outer.exists())

    def test_nested_removable_worktrees_go_inner_first_and_count_once(self) -> None:
        outer = self.merged_task("t3-outer")
        inner = self.nested(outer)
        write(outer / ".local/payload", "y" * 4096)
        self.age(outer, 2 * housekeeping.RUNNING_SECONDS)
        dry = self.run_main_output()
        self.assertIn("remove", dry.split(f" {outer} (")[0].splitlines()[-1], dry)
        rows = [line for line in dry.splitlines() if line.startswith("remove")]
        paths = [line.split(maxsplit=2)[2].rsplit(" (", 1)[0] for line in rows]
        self.assertLess(paths.index(str(inner)), paths.index(str(outer)))
        # The outer row's size holds the inner one, which adds nothing.
        expected = sum(housekeeping.size(Path(p)) for p in paths if p != str(inner))
        self.assertEqual(dry.splitlines()[-1].split()[0], housekeeping.human(expected))
        with_inner = expected + housekeeping.size(inner)
        self.assertNotEqual(
            housekeeping.human(with_inner), housekeeping.human(expected)
        )
        self.run_main_output("--apply")
        self.assertFalse(outer.exists())
        self.assertFalse(inner.exists())

    def test_an_inner_worktree_refused_at_removal_keeps_its_container(self) -> None:
        outer = self.merged_task("t3-outer")
        inner = self.nested(outer)
        self.age(outer, 2 * housekeeping.RUNNING_SECONDS)
        changed = housekeeping.changed_refusal

        def refused(item: housekeeping.Item) -> str | None:
            return "worktree became dirty" if item.path == inner else changed(item)

        with patch.object(housekeeping, "changed_refusal", refused):
            output = self.run_main_output("--apply")
        self.assertIn("kept: holds kept worktree s1-base", output)
        self.assertTrue(inner.exists())
        self.assertTrue(outer.exists())

    def test_output_folders_holding_a_worktree_are_kept(self) -> None:
        run = self.main / ".local/simulation/20250101T000000Z-9"
        inner = self.nested(
            run.parent.parent.parent, "simulation/20250101T000000Z-9/s1"
        )
        git(self.main, "worktree", "lock", str(inner))
        old = time.time() - 2 * housekeeping.RUNNING_SECONDS
        for path in (inner, run):
            os.utime(path, (old, old))
        items = housekeeping.hold_kept(
            self.main, housekeeping.plan_local(self.main / ".local", time.time())
        )
        (row,) = [item for item in items if item.path == run]
        self.assertEqual((row.remove, row.reason), (False, "holds kept worktree s1"))
        later = self.main / ".local/simulation/20250102T000000Z-9"
        write(later / "log")
        for path in (later / "log", later):
            os.utime(path, (old, old))
        (row,) = [
            item
            for item in housekeeping.plan_local(self.main / ".local", time.time())
            if item.path == later
        ]
        self.assertTrue(row.remove, row.reason)
        made = self.nested(
            later.parent.parent.parent, "simulation/20250102T000000Z-9/s2"
        )
        self.assertEqual(housekeeping.remove(self.main, row), "holds kept worktree s2")
        self.assertTrue(made.exists())
        # Review finding 8: one made during the permission walk is seen too.
        walked = self.main / ".local/simulation/20250103T000000Z-9"
        write(walked / "log")
        for path in (walked / "log", walked):
            os.utime(path, (old, old))
        (row,) = [
            item
            for item in housekeeping.plan_local(self.main / ".local", time.time())
            if item.path == walked
        ]
        permissions = housekeeping.writable

        def walk(path: Path) -> None:
            if path == walked:
                self.nested(
                    walked.parent.parent.parent, "simulation/20250103T000000Z-9/s3"
                )
            permissions(path)

        with patch.object(housekeeping, "writable", side_effect=walk):
            self.assertEqual(
                housekeeping.remove(self.main, row), "holds kept worktree s3"
            )
        self.assertTrue((walked / "s3").exists())
        tree = self.t3_tree("t3-kept")
        build = self.build(tree, housekeeping.IDLE_HOURS * 3600 + 60)
        git(self.main, "worktree", "add", "--quiet", "--detach", str(build / "nested"))
        git(self.main, "worktree", "lock", str(build / "nested"))
        self.build(tree, housekeeping.IDLE_HOURS * 3600 + 60)  # age it again
        with patch.dict(PR_STATES, {"t3-kept": "OPEN"}):
            output = self.run_main_output()
        self.assertIn(f"keep         - {build} (holds kept worktree nested)", output)

    def test_a_build_whose_worktree_vanished_is_kept_not_raised(self) -> None:
        idle = housekeeping.IDLE_HOURS * 3600
        for late in (False, True):
            with self.subTest(late=late):
                tree = self.t3_tree(f"t3-vanishing-{late}")
                build = self.build(tree, idle + 60)
                with patch.dict(PR_STATES, {tree.name: "OPEN"}):
                    item = self.planned_builds()[build]
                self.assertTrue(item.remove, item.reason)
                if not late:
                    shutil.rmtree(tree)
                    self.assertEqual(
                        housekeeping.remove(self.main, item),
                        "worktree gone since planning",
                    )
                    continue

                def vanish(
                    tree: Path = tree, inspect: object = housekeeping.open_outputs
                ) -> tuple[list[housekeeping.OutputHandle], str | None]:
                    shutil.rmtree(tree)
                    return cast(OpenOutputs, inspect)()

                with patch.object(housekeeping, "open_outputs", vanish):
                    self.assertEqual(
                        housekeeping.remove(self.main, item),
                        "worktree gone since planning",
                    )
        original = housekeeping.remove
        tree = self.t3_tree("t3-vanishing-main")
        build = self.build(tree, idle + 60)

        def removed_first(
            main: Path, item: housekeeping.Item, *rest: str
        ) -> str | None:
            if item.path == build:
                shutil.rmtree(tree)
            return original(main, item, *rest)

        with (
            patch.dict(PR_STATES, {tree.name: "OPEN"}),
            patch.object(housekeeping, "remove", removed_first),
        ):
            output = self.run_main_output("--apply")
        self.assertIn("kept: worktree gone since planning", output)

    def test_dry_run_lists_exactly_what_apply_removes(self) -> None:
        listed = self.run_main()
        self.assertEqual(sorted(listed), sorted(self.removable))
        for path in self.removable | self.kept:
            self.assertTrue(path.exists(), path)
        before = self.branches()

        self.assertEqual(sorted(self.run_main("--apply")), sorted(self.removable))
        for path in self.removable:
            self.assertFalse(path.exists(), path)
        for path in self.kept:
            self.assertTrue(path.exists(), path)
        # Merged and closed-on-origin branches go; unpushed and unmerged heads stay.
        self.assertEqual(before - self.branches(), {"merged", "closed"})
        worktrees = git(self.main, "worktree", "list", "--porcelain")
        for path in (p for p in self.removable if "trees" in p.parts):
            self.assertNotIn(f"worktree {path}\n", worktrees)

        self.assertEqual(self.run_main(), [])

    def test_dry_run_skips_fetch_and_apply_or_flag_fetches(self) -> None:
        calls: list[tuple[str, ...]] = []
        real_git = housekeeping.git

        def spy_git(repo: Path, *arguments: str) -> str:
            if arguments and arguments[0] == "fetch":
                calls.append(arguments)
                return ""
            return real_git(repo, *arguments)

        with patch.object(housekeeping, "git", side_effect=spy_git):
            self.run_main()
            self.assertEqual(calls, [])
            self.run_main("--fetch")
            self.assertEqual(calls, [("fetch", "--prune", "--quiet", "origin")])
            calls.clear()
            self.run_main("--apply")
            self.assertEqual(calls, [("fetch", "--prune", "--quiet", "origin")])

    def test_bulk_pr_state_preload_and_memoization(self) -> None:
        rows = [
            {"headRefName": "dup", "state": "CLOSED"},
            {"headRefName": "dup", "state": "MERGED"},
            {"headRefName": "dup-open", "state": "MERGED"},
            {"headRefName": "dup-open", "state": "OPEN"},
            {"headRefName": "only-closed", "state": "CLOSED"},
        ]
        gh_calls: list[tuple[str, ...]] = []

        def fake_gh(*args: str, cwd: Path | None = None) -> str:
            del cwd
            gh_calls.append(args)
            if "--limit" in args:
                return json.dumps(rows)
            return "OPEN\n"

        with patch.object(housekeeping.vcs, "gh", side_effect=fake_gh):
            lookup = housekeeping.memoized_pr_state(housekeeping.gh_pr_state)
            self.assertEqual(lookup(self.main, "dup"), "MERGED")
            self.assertEqual(lookup(self.main, "dup-open"), "OPEN")
            self.assertEqual(lookup(self.main, "only-closed"), "CLOSED")
            self.assertIsNone(lookup(self.main, "absent"))
            self.assertEqual(lookup(self.main, "dup"), "MERGED")
        self.assertEqual(len(gh_calls), 1)
        self.assertIn("--limit", gh_calls[0])

        # Truncated bulk load falls back to per-branch lookup and memoizes it.
        # Truncated bulk list (>= limit) only trusts OPEN; non-OPEN/missing branches
        # fall back to per-branch gh (memoized) so an older OPEN/MERGED PR is never missed.
        limit = patch.object(housekeeping, "PR_LIST_LIMIT", 3)
        limit.start()
        self.addCleanup(limit.stop)
        full_rows = [
            {"headRefName": f"b{i}", "state": "OPEN" if i == 1 else "CLOSED"}
            for i in range(housekeeping.PR_LIST_LIMIT)
        ]
        gh_calls.clear()

        def truncated_gh(*args: str, cwd: Path | None = None) -> str:
            del cwd
            gh_calls.append(args)
            if "--limit" in args:
                return json.dumps(full_rows)
            if "--head" in args and args[args.index("--head") + 1] == "b0":
                return "OPEN\nCLOSED\n"
            return "MERGED\n"

        with patch.object(housekeeping.vcs, "gh", side_effect=truncated_gh):
            lookup = housekeeping.memoized_pr_state(housekeeping.gh_pr_state)
            self.assertEqual(lookup(self.main, "b1"), "OPEN")
            self.assertEqual(lookup(self.main, "b0"), "OPEN")
            self.assertEqual(lookup(self.main, "b0"), "OPEN")
            self.assertEqual(lookup(self.main, "old-branch"), "MERGED")
            self.assertEqual(lookup(self.main, "old-branch"), "MERGED")
        self.assertEqual(len(gh_calls), 3)
        limit.stop()

        # Injected delegate is memoized across plan_worktrees and with_builds.
        seen: list[str] = []

        def counting_pr(_repo: Path, branch: str) -> str | None:
            seen.append(branch)
            return "OPEN" if branch == "open" else PR_STATES.get(branch)

        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            code = housekeeping.main(
                ["--repo", str(self.main)],
                counting_pr,
                lambda _: "",
                lambda *_: "OPEN",
            )
        self.assertEqual(code, 0)
        self.assertEqual(len(seen), len(set(seen)))

    def test_first_parent_is_computed_once_per_plan(self) -> None:
        dirty = self.top / "trees/merged-dirty"
        self.build(dirty, 60)
        real_git = housekeeping.git
        rev_lists = 0

        def spy_git(repo: Path, *arguments: str) -> str:
            nonlocal rev_lists
            if arguments[:2] == ("rev-list", "--first-parent"):
                rev_lists += 1
            return real_git(repo, *arguments)

        with patch.object(housekeeping, "git", side_effect=spy_git):
            self.run_main()
        self.assertEqual(rev_lists, 1)

    def test_detached_t3_pushed_head_does_not_query_origin_none(self) -> None:
        tree = self.t3_tree("t3-detached-pushed", detached=True)
        git(tree, "commit", "--quiet", "--allow-empty", "-m", "Add: detached")
        git(tree, "push", "--quiet", "origin", "HEAD:refs/heads/pushed-detached")
        self.age(tree, 2 * housekeeping.RUNNING_SECONDS)
        real_origin_head = housekeeping.origin_head
        queried: list[str] = []

        def spy_origin_head(main: Path, branch: str) -> str:
            queried.append(branch)
            return real_origin_head(main, branch)

        entries = [
            entry
            for entry in housekeeping.list_worktrees(self.main)[1:]
            if entry.path == tree
        ]
        with patch.object(housekeeping, "origin_head", side_effect=spy_origin_head):
            [item] = housekeeping.plan_worktrees(self.main, entries, pr_state)
        self.assertTrue(item.remove, item.reason)
        self.assertIsNone(item.branch)
        self.assertNotIn("None", queried)
        self.assertEqual(queried, [])

    def test_the_bulk_pr_list_reads_past_a_thousand_prs(self) -> None:
        """At 1,075 PRs a cap of 1,000 sent every branch to its own query (#1728)."""
        rows = [{"headRefName": f"b{i}", "state": "MERGED"} for i in range(1075)]
        calls: list[tuple[str, ...]] = []

        def fake_gh(*args: str, cwd: Path | None = None) -> str:
            del cwd
            calls.append(args)
            limit = int(args[args.index("--limit") + 1])
            return json.dumps(rows[:limit])

        with patch.object(housekeeping.vcs, "gh", side_effect=fake_gh):
            lookup = housekeeping.memoized_pr_state(housekeeping.gh_pr_state)
            self.assertEqual(lookup(self.main, "b0"), "MERGED")
            self.assertIsNone(lookup(self.main, "never-a-pr"))
        self.assertEqual(len(calls), 1)

    def detached(self, name: str) -> Path:
        """A detached checkout outside T3's folder, as root's stocktake trees are."""
        root = self.top
        if ".t3/worktrees/" in root.as_posix():
            # TMPDIR inside a T3 checkout would make every fixture a T3 task's.
            outside = tempfile.TemporaryDirectory(dir="/tmp")
            self.addCleanup(outside.cleanup)
            root = Path(outside.name)
        tree = root / "local-worktrees" / name
        git(self.main, "worktree", "add", "--quiet", "--detach", str(tree))
        self.age(tree, 2 * housekeeping.RUNNING_SECONDS)
        return tree

    def test_detached_checkouts_outside_t3_go_like_tasks(self) -> None:
        """A detached checkout was kept for good wherever it lay (#1728)."""
        idle = self.detached("root-stocktake-1")
        active = self.detached("root-stocktake-2")
        os.utime(Path(git(active, "rev-parse", "--absolute-git-dir").strip()) / "HEAD")
        named = self.detached("root-stocktake-3")
        dirty = self.detached("root-stocktake-4")
        write(dirty / "edit.txt")
        unpublished = self.detached("root-stocktake-5")
        git(unpublished, "commit", "--quiet", "--allow-empty", "-m", "Add: local")
        self.age(unpublished, 2 * housekeeping.RUNNING_SECONDS)
        items = {
            item.path: item
            for item in housekeeping.plan_worktrees(
                self.main,
                housekeeping.list_worktrees(self.main)[1:],
                pr_state,
                "kept: `root-stocktake-3`",
            )
        }
        self.assertTrue(items[idle].remove, items[idle].reason)
        self.assertIn("detached checkout", items[idle].reason)
        self.assertIsNone(items[idle].branch)
        for tree, why in (
            (active, "active"),
            (named, "referenced"),
            (dirty, "dirty"),
            (unpublished, "unmerged"),
        ):
            self.assertFalse(items[tree].remove, items[tree].reason)
            self.assertIn(why, items[tree].reason)
        late = self.proc / "321/cwd"
        late.parent.mkdir()
        late.symlink_to(idle)
        self.assertIn("cwd", housekeeping.remove(self.main, items[idle]) or "")
        late.unlink()
        os.utime(Path(git(idle, "rev-parse", "--absolute-git-dir").strip()) / "HEAD")
        self.assertIn("active", housekeeping.remove(self.main, items[idle]) or "")
        self.age(idle, 2 * housekeeping.RUNNING_SECONDS)
        self.assertIsNone(housekeeping.remove(self.main, items[idle]))
        self.assertFalse(idle.exists())

    def profile_run(
        self, tree: Path, run: str, scenario: str, commit: str, counted: bool = True
    ) -> Path:
        """A run as the simulator reports it; without COUNTED, its comparison failed."""
        folder = tree / ".local/simulation" / run
        write(folder / scenario / "plain/candidate/callgrind.out")
        result: dict[str, object] = {"scenario": scenario, "passed": False}
        if counted:
            result["instruction_speed"] = {"candidate": {"Ir": 1}}
        report = {"candidate_commit": commit, "results": [result]}
        write(folder / "report.json", json.dumps(report))
        return folder

    def test_a_removed_checkout_leaves_its_newest_tip_profile(self) -> None:
        """Five stocktakes lost their profile with their tree (#1728)."""
        tip = git(self.main, "rev-parse", "HEAD").strip()
        tree = self.detached("root-stocktake-6")
        pr_head = git(self.top / "trees/open", "rev-parse", "HEAD").strip()
        newer = self.profile_run(tree, "20270101T000000Z-1", "scenario", tip)
        older = self.profile_run(tree, "20250101T000000Z-2", "scenario", tip)
        other = self.profile_run(tree, "20250101T000000Z-3", "half-b", tip)
        branch = self.profile_run(tree, "20270102T000000Z-4", "half-c", pr_head)
        unfinished = tree / ".local/simulation/20270103T000000Z-5"
        write(unfinished / "half-d/plain/candidate/callgrind.out")
        # Neither an interrupted retry nor a failed one hides a usable profile.
        retry = tree / ".local/simulation/20270105T000000Z-7"
        write(retry / "half-b/plain/candidate/callgrind.out")
        failed = self.profile_run(tree, "20270107T000000Z-9", "half-b", tip, False)
        item = self.planned(tree)
        self.assertTrue(item.remove, item.reason)
        self.assertEqual(item.profiles, (other, newer))
        self.assertIn("moves 2 profile run(s) to .local/tip-profiles", item.reason)
        self.assertIsNone(housekeeping.remove(self.main, item))
        self.assertFalse(tree.exists())
        profiles = self.main / ".local/tip-profiles"
        for run in (newer, other):
            self.assertTrue((profiles / run.name / "report.json").is_file())
        for run in (older, branch, unfinished, retry, failed):
            self.assertFalse((profiles / run.name).exists())
        kept = housekeeping.retained_runs(self.main / ".local")
        self.assertEqual(kept[profiles / newer.name], "current tip profile")
        self.assertEqual(kept[profiles / other.name], "current tip profile")
        # The simulator's startup pruning reads only .local/simulation.
        self.assertNotIn(profiles / newer.name, self.run_main())

        # A newer tip profile of one scenario supersedes only that scenario's.
        later = self.detached("root-stocktake-8")
        self.profile_run(later, "20270106T000000Z-8", "scenario", tip)
        self.assertIsNone(housekeeping.remove(self.main, self.planned(later)))
        # Among the kept profiles too, a failed run supersedes none.
        stray = self.profile_run(self.main, "20270108T000000Z-10", "half-b", tip, False)
        shutil.move(stray, profiles / stray.name)
        removed = self.run_main("--apply")
        self.assertIn(profiles / newer.name, removed)
        self.assertTrue((profiles / other.name).is_dir())
        self.assertTrue((profiles / "20270106T000000Z-8").is_dir())

        clash = self.detached("root-stocktake-7")
        self.profile_run(clash, "20270104T000000Z-6", "half-b", tip)
        item = self.planned(clash)
        write(profiles / "20270104T000000Z-6/stray")
        self.assertIn("already in", housekeeping.remove(self.main, item) or "")
        self.assertTrue(clash.exists())

    def test_a_planner_on_a_held_back_commit_goes(self) -> None:
        """Planners started from root's docs commits before root rewrote them (#1728)."""

        def commit(tree: Path, *arguments: str) -> str:
            git(tree, "commit", "--quiet", "--allow-empty", *arguments)
            return git(tree, "rev-parse", "HEAD").strip()

        held = commit(self.main, "-m", "Doc: held back")
        planner = self.t3_tree("t3-planner")
        worker = self.t3_tree("t3-worker")
        commit(worker, "-m", "Add: work of its own")
        # The main checkout visited this task's commit, but the task made it.
        visited = self.t3_tree("t3-visited")
        git(self.main, "checkout", "--quiet", commit(visited, "-m", "Add: visited"))
        git(self.main, "checkout", "--quiet", "rust-migration")
        # This one started at another checkout's unpublished commit.
        other = self.t3_tree("t3-other")
        git(self.main, "branch", "--quiet", "elsewhere", "t3-worker")
        git(self.main, "worktree", "remove", str(other))
        git(self.main, "worktree", "add", "--quiet", str(other), "elsewhere")
        commit(self.main, "--amend", "-m", "Doc: pushed")
        git(self.main, "push", "--quiet", "origin", "rust-migration")
        # Reflog expiry can leave a task's own commit as its oldest entry.
        entries = len(git(visited, "reflog", "--format=%H").splitlines())
        for index in range(entries - 1, 0, -1):
            git(visited, "reflog", "delete", f"HEAD@{{{index}}}")
        for tree in (planner, worker, visited, other):
            self.age(tree, 2 * housekeeping.RUNNING_SECONDS)
        for tree in (worker, visited, other):
            item = self.planned(tree)
            self.assertFalse(item.remove, (tree, item.reason))
            self.assertIn("unmerged", item.reason)
        item = self.planned(planner)
        self.assertTrue(item.remove, item.reason)
        self.assertIsNone(housekeeping.remove(self.main, item))
        self.assertFalse(planner.exists())
        self.assertEqual(git(self.main, "branch", "--list", planner.name), "")
        # The main checkout's reflog still holds the commit.
        self.assertIn(held, git(self.main, "reflog", "--format=%H"))

    def test_growth_inputs_prunes_only_old_rs_dumps_beyond_keep(self) -> None:
        local = self.top / "local-growth"
        folder = local / "growth-inputs"
        now = time.time()
        old = now - 2 * housekeeping.RUNNING_SECONDS
        recent = now - 60
        dumps = []
        for idx in range(5):
            path = write(folder / f"dump-{idx}.rs", f"// {idx}\n")
            stamp = recent if idx == 2 else old + idx
            os.utime(path, (stamp, stamp))
            dumps.append(path)
        keep_files = [
            write(folder / "code-lines-abc.sqlite", ""),
            write(folder / "mask-spans-abc.sqlite-wal", ""),
            write(folder / "cache-123.json", "{}"),
            write(folder / "cache-123.lock", ""),
        ]
        for path in keep_files:
            os.utime(path, (old, old))
        items = {item.path: item for item in housekeeping.plan_local(local, now)}
        self.assertFalse(items[folder].remove)
        # Newest 2 are dump-2 (recent) and dump-4 (old+4); dump-3, dump-1, dump-0 are stale.
        for kept in (dumps[2], dumps[4]):
            self.assertNotIn(kept, items)
        for stale in (dumps[0], dumps[1], dumps[3]):
            self.assertTrue(items[stale].remove, items[stale].reason)
        for path in keep_files:
            self.assertNotIn(path, items)

    def test_commit_results_keep_the_most_recently_used(self) -> None:
        folder = self.top / "local-results/commit-results"
        now = time.time()
        old = now - 2 * housekeeping.RUNNING_SECONDS
        files = []
        for idx, stamp in enumerate((old, old + 1, old + 2, now - 60, now - 50)):
            suffix = ("json", "lock", "json.123")[idx % 3]
            files.append(write(folder / f"{idx}.{suffix}", "{}"))
            os.utime(files[-1], (stamp, stamp))

        def removed(keep: int) -> set[Path]:
            with patch.object(housekeeping, "COMMIT_RESULTS_KEEP", keep):
                items = housekeeping.plan_local(folder.parent, now)
            self.assertNotIn(folder, [item.path for item in items if item.remove])
            return {item.path for item in items if item.remove}

        self.assertEqual(removed(3), set(files[:2]))
        # One used within the last 12 hours stays, however many there are.
        self.assertEqual(removed(0), set(files[:3]))

    def test_the_rust_that_enqueue_compiled_goes_once_large_and_unused(self) -> None:
        folder = self.top / "local-enqueue/enqueue-check"
        now = time.time()
        write(folder / "target/debug/lib.rmeta", "x" * 100)
        log = write(folder / "check.log", "")
        old = now - housekeeping.RUNNING_SECONDS - 60
        for used, limit, removed in (
            (old, 99, [folder / "target"]),
            (old, 100, []),
            (now - 60, 99, []),
        ):
            os.utime(log, (used, used))
            with (
                self.subTest(used=used, limit=limit),
                patch.object(housekeeping, "ENQUEUE_TARGET_BYTES", limit),
            ):
                items = housekeeping.plan_local(folder.parent, now)
                self.assertEqual([i.path for i in items if i.remove], removed)

    def test_preflight_prunes_only_old_push_dirs_beyond_keep(self) -> None:
        local = self.top / "local-preflight"
        folder = local / "preflight"
        now = time.time()
        old = now - 2 * housekeeping.RUNNING_SECONDS
        recent = now - 60
        total = housekeeping.PREFLIGHT_KEEP_PUSH + 4
        pushes = []
        for idx in range(total):
            log = write(folder / f"push-20260101-{idx:06d}/01.log", "ok\n")
            stamp = recent if idx == 0 else old + idx
            os.utime(log, (stamp, stamp))
            os.utime(log.parent, (stamp, stamp))
            pushes.append(log.parent)
        kept_entries = [
            write(folder / "runs.jsonl", ""),
            write(folder / "timings.json", "{}"),
            write(folder / "stamps/abc.json", "{}").parent,
            write(folder / "20260101-000000/01.log", "ok\n").parent,
            write(folder / "timings.json.lock", ""),
        ]
        for path in kept_entries:
            os.utime(path, (old, old))
        items = {item.path: item for item in housekeeping.plan_local(local, now)}
        self.assertFalse(items[folder].remove)
        # push-0 (recent) + newest 19 (idx total-19..total-1) stay; idx 1,2,3,4 are stale.
        for stale in pushes[1:5]:
            self.assertTrue(items[stale].remove, items[stale].reason)
        for kept in [pushes[0], *pushes[5:]]:
            self.assertNotIn(kept, items)
        for path in kept_entries:
            self.assertNotIn(path, items)


if __name__ == "__main__":
    unittest.main()
