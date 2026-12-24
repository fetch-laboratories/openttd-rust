#!/usr/bin/env python3
"""Tests of the per-commit result store (#1371)."""

import contextlib
import fcntl
import io
import json
import os
import signal
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest.mock import patch

import commit_cache
import vcs

SCRIPT = "tool.py"
HOLDER = """
import fcntl, sys, time
lock = open(sys.argv[1], "a+b")
fcntl.flock(lock, fcntl.LOCK_EX)
print("held", flush=True)
time.sleep(20)
"""


class CommitCacheTests(unittest.TestCase):
    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.tools = self.root / "tools"
        self.folder = self.root / ".local/commit-results"
        (self.tools / "package").mkdir(parents=True)
        self.write(SCRIPT, "def f():\n    import direct\n")
        self.write(
            "direct.py", "from package import inner\ndef f():\n    import other\n"
        )
        self.write("package/__init__.py", "")
        self.write("package/inner.py", "")
        self.write("other.py", "")
        for replaced in (
            patch.object(vcs, "ROOT", self.root),
            patch.object(
                vcs.git, "__kwdefaults__", {"cwd": self.root, "errors": "strict"}
            ),
            patch.object(commit_cache, "TOOLS", self.tools),
            patch.object(commit_cache, "FOLDER", self.folder),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            replaced.__enter__()
            self.addCleanup(replaced.__exit__, None, None, None)
        self.git("init", "-q")
        self.git("config", "user.name", "test")
        self.git("config", "user.email", "test@example.invalid")
        self.first = self.commit("first")
        self.calls: list[str] = []

    def git(self, *arguments: str) -> str:
        return vcs.git(*arguments, cwd=self.root)

    def commit(self, name: str) -> str:
        self.git("commit", "-q", "--allow-empty", "-m", name)
        return self.git("rev-parse", "HEAD").strip()

    def write(self, name: str, text: str) -> None:
        (self.tools / name).write_text(text)

    def compute(self, commit: str) -> dict[str, str]:
        self.calls.append(commit)
        return {"commit": commit}

    def result(self, revision: str = "HEAD", *inputs: str) -> object:
        commit_cache.tool_key.cache_clear()  # As a new process starts.
        return commit_cache.result(revision, (SCRIPT,), (), self.compute, *inputs)

    def computes(self, revision: str = "HEAD", *inputs: str) -> bool:
        """Whether a call computed, after checking that its result is right."""
        before = len(self.calls)
        expected = {"commit": self.git("rev-parse", revision).strip()}
        self.assertEqual(self.result(revision, *inputs), expected)
        return len(self.calls) > before

    def entry(self) -> Path:
        (found,) = self.folder.glob("*.json")
        return found

    def test_a_commit_is_computed_once_by_its_hash(self) -> None:
        self.assertTrue(self.computes())
        self.assertFalse(self.computes(self.first))
        self.commit("second")
        self.assertTrue(self.computes())
        self.assertFalse(self.computes("HEAD~1"))
        self.assertTrue(self.computes("HEAD", "another result"))
        self.assertEqual({len(call) for call in self.calls}, {40})

    def test_nothing_is_stored_until_enabled(self) -> None:
        with patch.object(commit_cache, "FOLDER", None):
            self.assertEqual(self.result("any"), {"commit": "any"})
            self.assertEqual(self.result("any"), {"commit": "any"})
            self.assertEqual(self.calls, ["any", "any"])
            self.assertFalse(self.folder.exists())
            commit_cache.enable()
            self.assertEqual(commit_cache.FOLDER, self.folder.resolve())

    def test_every_source_and_version_is_in_the_key(self) -> None:
        self.computes()
        for name in (SCRIPT, "direct.py", "package/__init__.py", "package/inner.py"):
            with self.subTest(name=name):
                self.write(name, (self.tools / name).read_text() + "# changed\n")
                self.assertTrue(self.computes())
        self.write("other.py", "# changed\n")
        self.assertFalse(self.computes())
        with patch.object(sys, "version", "another"):
            self.assertTrue(self.computes())
        (self.root / ".git/info/attributes").write_text("*.rs export-ignore\n")
        self.assertTrue(self.computes())
        self.git("config", "core.autocrlf", "input")
        self.assertTrue(self.computes())
        self.write("package/inner.py", "import nested.deep.leaf\nfrom . import near\n")
        self.write("package/near.py", "from .last import name\n")
        self.write("package/last.py", "")
        (self.tools / "nested/deep").mkdir(parents=True)
        self.write("nested/deep/leaf.py", "")
        self.write("nested/__init__.py", "")
        self.assertTrue(self.computes())
        self.write("nested/__init__.py", "# changed\n")
        self.assertTrue(self.computes())
        self.write("package/last.py", "# changed\n")
        self.assertTrue(self.computes())
        run = vcs.git

        def newer(*arguments: str, cwd: Path = self.root) -> str:
            return "2" if arguments == ("--version",) else run(*arguments, cwd=cwd)

        with patch.object(vcs, "git", newer):
            self.assertTrue(self.computes())
        keys = set()
        for version in ("1", "2"):
            commit_cache.tool_key.cache_clear()
            with patch.object(commit_cache.metadata, "version", return_value=version):
                keys.add(commit_cache.tool_key((SCRIPT,), ("parser",)))
        self.assertEqual(len(keys), 2)

    def test_a_script_edited_in_a_run_does_not_change_its_key(self) -> None:
        """The code that runs was loaded before the edit."""
        key = commit_cache.tool_key((SCRIPT,), ())
        self.write(SCRIPT, "changed = 1\n")
        self.assertEqual(commit_cache.tool_key((SCRIPT,), ()), key)

    def test_a_damaged_entry_is_computed_again(self) -> None:
        self.computes()
        good = self.entry().read_text()
        value = json.loads(good)
        self.computes("HEAD", "another result")
        (other,) = {*self.folder.glob("*.json")} - {
            path for path in self.folder.glob("*.json") if path.read_text() == good
        }
        foreign = other.read_text()
        other.unlink()
        for bad in (
            "",
            good[: len(good) // 2],
            "[]",
            "{}",
            json.dumps({"digest": value["digest"]}),
            json.dumps({"result": value["result"]}),
            json.dumps(value | {"result": value["result"].replace(self.first, "x")}),
            foreign,
        ):
            with self.subTest(bad=bad):
                self.entry().write_text(bad)
                self.assertTrue(self.computes())
                self.assertEqual(self.entry().read_text(), good)
        self.entry().write_bytes(b"\xff\xfe")
        self.assertTrue(self.computes())

    def test_a_write_is_atomic(self) -> None:
        """An entry appears whole by a rename; a failed write leaves nothing."""
        replace = os.replace

        def renamed(source: Path, target: Path) -> None:
            self.assertFalse(target.exists())
            self.assertIn("digest", json.loads(source.read_text()))
            replace(source, target)

        with patch.object(commit_cache.os, "replace", side_effect=renamed) as calls:
            self.assertTrue(self.computes())
        calls.assert_called_once()
        self.entry().unlink()
        with patch.object(commit_cache.os, "replace", side_effect=OSError):
            self.assertTrue(self.computes())
        self.assertEqual([p.suffix for p in self.folder.iterdir()], [".lock"])

    def test_an_unusable_folder_costs_no_result(self) -> None:
        self.folder.parent.mkdir()
        self.folder.write_text("a file")
        self.assertTrue(self.computes())
        self.assertTrue(self.computes())

    def test_a_failed_computation_stores_nothing(self) -> None:
        with (
            patch.object(self, "compute", side_effect=SystemExit("stop")),
            self.assertRaises(SystemExit),
        ):
            self.result()
        self.assertTrue(self.computes())

    def test_a_used_entry_is_marked_for_housekeeping(self) -> None:
        self.computes()
        os.utime(self.entry(), (1, 1))
        self.computes()
        self.assertGreater(self.entry().stat().st_mtime, 1)

    def test_calls_together_compute_once(self) -> None:
        inside, waiting = threading.Event(), threading.Event()
        flock = fcntl.flock

        def compute(commit: str) -> dict[str, str]:
            inside.set()
            self.assertTrue(waiting.wait(30))
            time.sleep(0.2)
            return self.compute(commit)

        def locked(handle: int, operation: int) -> None:
            if inside.is_set():
                waiting.set()
            flock(handle, operation)

        results: list[object] = []

        def call() -> None:
            results.append(commit_cache.result("HEAD", (SCRIPT,), (), compute))

        threads = [threading.Thread(target=call) for _ in range(2)]
        with patch.object(fcntl, "flock", side_effect=locked):
            threads[0].start()
            self.assertTrue(inside.wait(30))
            threads[1].start()
            for thread in threads:
                thread.join(60)
        self.assertEqual(results, [{"commit": self.first}] * 2)
        self.assertEqual(self.calls, [self.first])

    def test_a_dead_holder_blocks_nobody(self) -> None:
        self.computes()
        lock = self.entry().with_suffix(".lock")
        self.entry().unlink()
        with subprocess.Popen(
            [sys.executable, "-c", HOLDER, str(lock)],
            stdout=subprocess.PIPE,
            text=True,
        ) as holder:
            assert holder.stdout
            self.assertEqual(holder.stdout.readline(), "held\n")
            results: list[bool] = []
            waiter = threading.Thread(target=lambda: results.append(self.computes()))
            waiter.start()
            waiter.join(0.5)
            self.assertEqual(results, [])
            holder.send_signal(signal.SIGKILL)
            waiter.join(30)
        self.assertEqual(results, [True])


if __name__ == "__main__":
    unittest.main()
