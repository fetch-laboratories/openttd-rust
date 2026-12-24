#!/usr/bin/env python3
"""Tests of joined_check.py on a scratch repository, with a stand-in for Cargo."""

import subprocess
import sys
import tempfile
import unittest
from collections.abc import Mapping
from pathlib import Path
from unittest.mock import patch

import joined_check

import migration

# Fails as rustc does on a file that uses a name no file defines.
CARGO = """
import os, pathlib, sys
assert os.environ["CARGO_TARGET_DIR"].endswith("enqueue-check/target")
text = {p: p.read_text() for p in sorted(pathlib.Path("rust").glob("*.rs"))}
bad = [p for p, t in text.items() if "use old" in t and "fn old" not in str(text)]
for path in bad * 9:
    print(f"{path}:1:5: error[E0432]: unresolved import `old`")
    print("a line of detail")
sys.exit(bool(bad))
"""


class JoinedCheckTests(unittest.TestCase):
    def setUp(self) -> None:
        self.top = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.root = self.top / "repository"
        self.root.mkdir()
        self.local = self.top / "local"
        self.git("init", "-q")
        self.git("config", "user.name", "t")
        self.git("config", "user.email", "t@t")
        self.tip = self.commit(None, {"rust/a.rs": "fn old() {}\n", "notes": "1\n"})
        command = (sys.executable, "-c", CARGO)
        self.enterContext(patch.object(joined_check, "COMMAND", command))
        self.printed = self.enterContext(patch("builtins.print"))
        # It would raise the CPU weight of the agent that runs the tests.
        weighted = patch.object(joined_check.validation_execution, "weighted")
        self.weighted = self.enterContext(weighted)

    def git(self, *arguments: str) -> str:
        command = ["git", *arguments]
        return subprocess.check_output(command, cwd=self.root, text=True).strip()

    def commit(self, parent: str | None, files: Mapping[str, str | None]) -> str:
        """A commit on `parent` with these files written, or deleted for None."""
        if parent:
            self.git("checkout", "-q", "--detach", parent)
        for name, text in files.items():
            path = self.root / name
            path.parent.mkdir(exist_ok=True)
            if text is None:
                path.unlink()
            else:
                path.write_text(text)
        self.git("add", "-A")
        self.git("commit", "-qm", "x")
        return self.git("rev-parse", "HEAD")

    def refusal(self, head: str, *ahead: str) -> str | None:
        self.printed.reset_mock()
        queued = list(enumerate(ahead, 1))
        return joined_check.refusal(self.root, self.local, head, self.tip, queued)

    def compiled(self) -> bool:
        return self.printed.called

    def test_a_pr_that_uses_what_a_queued_one_deletes_is_refused(self) -> None:
        deletes = self.commit(self.tip, {"rust/a.rs": "fn new() {}\n"})
        other = self.commit(self.tip, {"rust/c.rs": "fn c() {}\n"})
        uses = self.commit(self.tip, {"rust/b.rs": "use old;\n"})
        reason = self.refusal(uses, other, deletes)
        assert reason is not None
        self.assertIn("not compile on rust-migration, queued #1, queued #2. ", reason)
        self.assertEqual(reason.count("rust/b.rs:1:5: error[E0432]"), 5)
        self.assertNotIn("a line of detail", reason)
        self.assertIn(str(self.local / "enqueue-check/check.log"), reason)
        slots = migration.COMMON_LOCAL / migration.BUILD_SLOTS
        self.weighted.assert_called_once_with(slots)
        # The kept checkout follows the next tree, past a killed run's leftovers.
        (self.local / "enqueue-check/index.lock").touch()
        self.assertIsNone(self.refusal(uses, other))
        self.assertTrue(self.compiled())
        tree = self.local / "enqueue-check/tree"
        self.assertEqual((tree / "rust/a.rs").read_text(), "fn old() {}\n")
        self.assertIsNone(self.refusal(other, deletes))
        self.assertFalse((tree / "rust/b.rs").exists())
        # Neither HEAD nor the index of the repository moved.
        self.assertEqual(self.git("status", "--porcelain"), "")
        self.assertEqual(self.git("rev-parse", "HEAD"), uses)

    def test_a_queued_pr_that_conflicts_with_those_ahead_is_left_out(self) -> None:
        one = self.commit(self.tip, {"rust/a.rs": "fn old() {}\nfn one() {}\n"})
        dropped = self.commit(self.tip, {"rust/a.rs": "fn new() {}\n"})
        uses = self.commit(self.tip, {"rust/b.rs": "use old;\n"})
        self.assertIsNone(self.refusal(uses, one, dropped))
        self.assertTrue(self.compiled())

    def test_nothing_compiles_where_ci_already_has(self) -> None:
        rust = self.commit(self.tip, {"rust/b.rs": "use old;\n"})
        notes = self.commit(self.tip, {"notes": "2\n"})
        upper = self.commit(rust, {"rust/c.rs": "fn c() {}\n"})
        for head, ahead in ((rust, []), (rust, [notes]), (notes, [rust])):
            with self.subTest(head=head, ahead=ahead):
                self.assertIsNone(self.refusal(head, *ahead))
                self.assertFalse(self.compiled())
        # Its own CI compiled a PR that holds the one ahead.
        self.assertIsNone(self.refusal(upper, rust))
        self.assertFalse(self.compiled())
        lang = {"src/lang/english.txt": "STR_A :a\n"}
        (self.root / "src").mkdir(exist_ok=True)
        (self.root / "src/lang").mkdir(exist_ok=True)
        self.assertIsNone(self.refusal(rust, self.commit(self.tip, lang)))
        self.assertTrue(self.compiled())

    def test_a_failure_without_errors_shows_how_the_output_ends(self) -> None:
        broken = (sys.executable, "-c", "print('no network'); raise SystemExit(101)")
        one = self.commit(self.tip, {"rust/b.rs": "fn b() {}\n"})
        two = self.commit(self.tip, {"rust/c.rs": "fn c() {}\n"})
        with (
            patch.object(joined_check, "COMMAND", broken),
            self.assertRaisesRegex(
                ValueError, "without a compile error.*\n.*no network"
            ),
        ):
            self.refusal(one, two)

    def test_a_tip_that_moved_since_the_prs_quick_is_compiled(self) -> None:
        uses = self.commit(self.tip, {"rust/b.rs": "use old;\n"})
        notes = self.commit(self.tip, {"notes": "2\n"})
        self.tip = self.commit(self.tip, {"rust/a.rs": "fn new() {}\n"})
        for ahead in ([notes], []):
            with self.subTest(ahead=ahead):
                reason = self.refusal(uses, *ahead)
                self.assertIn("does not compile on rust-migration", reason or "")
        # Its own Quick compiled a head that holds the tip.
        self.assertIsNone(self.refusal(self.commit(self.tip, {"rust/c.rs": ""})))
        self.assertFalse(self.compiled())


if __name__ == "__main__":
    unittest.main()
