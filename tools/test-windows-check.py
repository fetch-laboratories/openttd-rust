#!/usr/bin/env python3
"""Tests of windows-check.py: which changes need it, on a scratch repository."""

import importlib.util
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "windows_check", Path(__file__).with_name("windows-check.py")
)
assert spec and spec.loader
CHECK = importlib.util.module_from_spec(spec)
spec.loader.exec_module(CHECK)

PATH = "rust/k/src/a.rs"
SOURCE = """\
fn plain() {}

#[cfg(windows)]
/// Its documentation.
#[must_use]
fn gated() -> u32 {
    1
}

struct Record {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    field: u32,
    other: u32,
}

fn mixed() {
    #[cfg(unix)]
    let a = 1;
    let b = if cfg!(windows) { 1 } else { 2 };
    let c = match b {
        #[cfg(windows)]
        1 => {
            30
        }
        _ => 40,
    };
    let d = Record {
        #[cfg(unix)]
        field: {
            50
        },
        other: 60,
    };
}

#[cfg(test)]
fn windows() {}
"""


class WindowsCheckTests(unittest.TestCase):
    def setUp(self) -> None:
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(CHECK, "ROOT", self.root))
        self.git("init", "-q")
        self.git("config", "user.name", "t")
        self.git("config", "user.email", "t@t")
        self.base = self.commit({PATH: SOURCE, "rust/k/src/lib.rs": "mod a;\n"})

    def git(self, *arguments: str) -> str:
        command = ["git", *arguments]
        return subprocess.check_output(command, cwd=self.root, text=True).strip()

    def commit(self, files: dict[str, str]) -> str:
        for name, text in files.items():
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / name).write_text(text)
        self.git("add", "-A")
        self.git("commit", "-qm", "x")
        return self.git("rev-parse", "HEAD")

    def touched(self, old: str, new: str) -> bool:
        """Whether replacing `old` in SOURCE needs the check, either way round."""
        self.assertEqual(SOURCE.count(old), 1, old)
        head = self.commit({PATH: SOURCE.replace(old, new)})
        there, back = CHECK.touched(self.base, head), CHECK.touched(head, self.base)
        self.commit({PATH: SOURCE})
        self.assertEqual(there, back)
        self.assertIn(there, (PATH, None))
        return there is not None

    def test_a_change_under_a_platform_cfg_needs_the_check(self) -> None:
        for old, new in (
            ("    1\n", "    2\n"),
            ("#[must_use]\n", ""),
            ("/// Its documentation.\n", "/// Its\n/// documentation.\n"),
            ("    field: u32,", "    field: u64,"),
            ("    let a = 1;", "    let a = 2;"),
            ("            30\n", "            31\n"),
            ("            50\n", "            51\n"),
            # The attribute itself: what loses or gains it is new on a platform.
            ("    #[cfg(unix)]\n    let", "    let"),
            ("#[cfg(windows)]\n///", "#[cfg(any(windows, test))]\n///"),
            ("fn plain() {}", "#[cfg(not(windows))]\nfn plain() {}"),
        ):
            with self.subTest(old=old, new=new):
                self.assertTrue(self.touched(old, new))

    def test_other_changes_need_none(self) -> None:
        for old, new in (
            ("fn plain() {}\n", "fn plain() {}\nfn more() {}\n"),
            ("    other: u32,", "    other: u64,"),
            ("_ => 40", "_ => 41"),
            ("other: 60", "other: 61"),
            # Both branches of `cfg!` compile on every platform.
            ("{ 1 } else { 2 }", "{ 3 } else { 4 }"),
            ("fn windows() {}", "fn windows() { gated(); }"),
        ):
            with self.subTest(old=old, new=new):
                self.assertFalse(self.touched(old, new))
        self.assertIsNone(CHECK.touched(self.base, self.base))

    def test_a_file_of_a_marked_module_needs_the_check(self) -> None:
        marked = "#[cfg(windows)]\nmod w;\nmod x;\n"
        self.commit(
            {
                "rust/k/src/lib.rs": f"{marked}mod a;\n",
                "rust/k/src/b.rs": marked,
            }
        )
        for path, needed in (
            ("rust/k/src/w.rs", True),
            ("rust/k/src/w/deep/mod.rs", True),
            ("rust/k/src/b/w.rs", True),
            ("rust/k/src/x.rs", False),
            ("rust/k/src/b/x.rs", False),
        ):
            with self.subTest(path=path):
                before = self.commit({path: "fn f() {}\n"})
                after = self.commit({path: "fn g() {}\n"})
                found = CHECK.touched(before, after)
                self.assertEqual(found, path if needed else None)

    def test_an_inner_attribute_marks_its_whole_file(self) -> None:
        source = "#![cfg(windows)]\nfn f() {}\n\nfn g() {}\n"
        before = self.commit({"rust/k/src/w.rs": source})
        after = self.commit({"rust/k/src/w.rs": source + "fn h() {}\n"})
        self.assertEqual(CHECK.touched(before, after), "rust/k/src/w.rs")

    def test_the_target_is_added_once_and_a_failed_check_fails(self) -> None:
        sysroot = self.root / "toolchain"
        library = sysroot / "lib/rustlib" / CHECK.TARGET / "lib"
        toolchain = '[toolchain]\nchannel = "1.2.3"\n'
        (self.root / "rust-toolchain.toml").write_text(toolchain)
        ran: list[list[str]] = []

        def run(
            command: list[str], env: dict[str, str], **_: object
        ) -> subprocess.CompletedProcess[str]:
            ran.append(list(command))
            self.assertEqual(env, {"CARGO_BUILD_WARNINGS": "deny"})
            if command[0] == "rustup":
                library.mkdir(parents=True)
            return subprocess.CompletedProcess(command, 101)

        with (
            patch.object(CHECK.subprocess, "run", side_effect=run),
            patch.object(CHECK.subprocess, "check_output", return_value=f"{sysroot}\n"),
            patch.object(CHECK.migration, "COMMON_LOCAL", self.root / "local"),
            patch.object(CHECK.migration, "driver_environment", return_value={}),
            patch.object(CHECK.stacked_base, "gate_base", return_value="base") as base,
            patch.object(CHECK, "touched", side_effect=[None, "a.rs", "a.rs"]) as asked,
            patch("sys.argv", ["windows-check.py", "--base", "origin/x"]),
            patch("builtins.print"),
        ):
            # Nothing is installed or compiled for a change that needs none.
            self.assertEqual(CHECK.main(), 0)
            self.assertEqual(ran, [])
            base.assert_called_once_with("origin/x")
            asked.assert_called_once_with("base", "HEAD")
            self.assertEqual([CHECK.main(), CHECK.main()], [101, 101])
        add = ["rustup", "target", "add", CHECK.TARGET, "--toolchain", "1.2.3"]
        self.assertEqual(ran, [add, list(CHECK.COMMAND), list(CHECK.COMMAND)])


if __name__ == "__main__":
    unittest.main()
