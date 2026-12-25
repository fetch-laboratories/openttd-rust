#!/usr/bin/env python3
"""Check that tool_test.py runs a test again whenever something it read has changed."""

import contextlib
import io
import json
import os
import subprocess
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

import tool_test

OUTER = {key: value for key, value in os.environ.items() if key != tool_test.TRACE}


class ReuseTests(unittest.TestCase):
    """A scratch checkout with one test, which logs each run outside of it."""

    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        base = Path(directory.name).resolve()
        self.root, self.store, self.log = base / "tree", base / "store", base / "log"
        self.enterContext(patch.dict(os.environ, OUTER, clear=True))
        self.write("tools/helper.py", "VALUE = 1\n")
        self.write("data/input.txt", "one")
        self.git("init", "--quiet")
        self.git("add", ".")

    def write(self, name: str, text: str) -> None:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        # An input as new as the run may have changed during it.
        before = time.time() - 60
        os.utime(path, (before, before))

    def git(self, *arguments: str) -> None:
        subprocess.run(["git", *arguments], cwd=self.root, check=True)

    def body(self, text: str) -> None:
        self.write(
            "tools/test-it.py",
            "import os, subprocess, sys\nfrom pathlib import Path\n"
            f"open({str(self.log)!r}, 'a').write('ran ')\n"
            f"root = Path({str(self.root)!r})\n{text}\n",
        )

    def ran(self) -> bool:
        """Whether a call that passes ran the test."""
        self.log.unlink(missing_ok=True)
        with contextlib.redirect_stdout(io.StringIO()) as self.output:
            code = tool_test.main(
                str(self.root / "tools/test-it.py"), self.root, self.store
            )
        self.assertEqual(code, 0)
        return self.log.exists()

    def reused(self) -> None:
        self.assertTrue(self.ran())
        self.assertFalse(self.ran(), self.output.getvalue())

    def test_a_pass_is_reused_until_a_file_it_read_changes(self) -> None:
        self.body("import helper\n(root / 'data/input.txt').read_text()")
        self.reused()
        self.write("src/unread.cpp", "int x;")
        self.assertFalse(self.ran())
        for name in ("data/input.txt", "tools/helper.py", "tools/test-it.py"):
            with self.subTest(name=name):
                before = (self.root / name).read_text()
                self.write(name, before + "\n# changed\n")
                self.assertTrue(self.ran())
                self.assertFalse(self.ran())
                # The state before is still known.
                self.write(name, before)
                self.assertFalse(self.ran())

    def test_a_child_process_reads_for_the_test(self) -> None:
        self.write("tools/child.py", "open('data/input.txt').read()\n")
        self.body("subprocess.run([sys.executable, 'tools/child.py'], cwd=root)")
        self.reused()
        for name in ("data/input.txt", "tools/child.py"):
            self.write(name, (self.root / name).read_text() + "\n# changed\n")
            self.assertTrue(self.ran(), name)

    def test_a_script_that_replaces_itself_is_followed(self) -> None:
        self.write(
            "tools/again.py",
            "import os, sys\n"
            "if len(sys.argv) == 1:\n"
            "    os.execvp(sys.executable, [sys.executable, __file__, 'again'])\n"
            "open('data/input.txt').read()\n",
        )
        self.body("subprocess.run([sys.executable, 'tools/again.py'], cwd=root)")
        self.reused()
        self.write("data/input.txt", "two")
        self.assertTrue(self.ran())

    def test_a_listed_folder_and_a_missing_file_are_inputs(self) -> None:
        self.body(
            "os.listdir(root / 'data')\n"
            "try:\n    open(root / 'late.txt')\nexcept OSError:\n    pass"
        )
        self.reused()
        self.write("data/other.txt", "")
        self.assertTrue(self.ran())
        self.write("late.txt", "")
        self.assertTrue(self.ran())

    def test_a_file_that_a_command_names_is_an_input(self) -> None:
        self.body("subprocess.run(['cat', 'data/input.txt'], cwd=root)")
        self.reused()
        self.write("data/input.txt", "two")
        self.assertTrue(self.ran())

    def test_what_git_answers_here_is_an_input(self) -> None:
        self.body("subprocess.run(['git', '-C', str(root), 'ls-files'])")
        self.reused()
        self.write("src/new.cpp", "")
        self.git("add", ".")
        self.assertTrue(self.ran())
        self.assertFalse(self.ran())

    def test_a_run_whose_record_can_miss_an_input_is_not_kept(self) -> None:
        for text, reason in (
            ("subprocess.run(['git', 'gc', '-q'], cwd=root)", "runs git"),
            (
                "subprocess.run(['git', 'cat-file', '--batch'], cwd=root, input=b'')",
                "runs git",
            ),
            ("subprocess.run([sys.executable, '-I', '-c', ''])", "misses"),
            ("subprocess.run([sys.executable, '-c', ''], env={})", "misses"),
            ("subprocess.run(['ls', 'data'], cwd=root)", "the folder data"),
            ("os.system('true')", "calls os.system"),
            (
                "p = root / 'data/input.txt'; p.read_text(); p.write_text('new')",
                "changed while it ran",
            ),
            (
                "os.listdir(root / 'data'); (root / f'data/{os.getpid()}').touch()",
                "data changed while it ran",
            ),
        ):
            with self.subTest(text=text):
                self.body(text)
                self.assertTrue(self.ran())
                self.assertIn(reason, self.output.getvalue())
                self.assertTrue(self.ran())

    def test_a_failure_is_never_kept(self) -> None:
        self.body("sys.exit(3)")
        for _ in range(2):
            self.log.unlink(missing_ok=True)
            code = tool_test.main(
                str(self.root / "tools/test-it.py"), self.root, self.store
            )
            self.assertEqual((code, self.log.exists()), (3, True))
        self.assertFalse(self.store.exists())

    def test_an_old_or_damaged_pass_is_not_used(self) -> None:
        self.body("pass")
        self.reused()
        store = self.store / "test-it.json"
        good = store.read_text()
        old = json.loads(good)
        old[0]["at"] -= tool_test.DAYS * 86400
        for text in (json.dumps(old), good[:-9], "[]", "[{}]", "7", '[{"at": "x"}]'):
            with self.subTest(text=text[:20]):
                store.write_text(text)
                self.assertTrue(self.ran())
                self.assertFalse(self.ran())


if __name__ == "__main__":
    unittest.main()
