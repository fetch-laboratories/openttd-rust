#!/usr/bin/env python3
"""Tests of platform-clippy.py: which changes need it, and what it runs."""

import importlib.util
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "platform_clippy", Path(__file__).with_name("platform-clippy.py")
)
assert spec and spec.loader
CHECK = importlib.util.module_from_spec(spec)
spec.loader.exec_module(CHECK)

WORKFLOWS = CHECK.ROOT / ".github/workflows"


class PlatformClippyTests(unittest.TestCase):
    def setUp(self) -> None:
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def test_only_a_change_to_rust_needs_it(self) -> None:
        def git(*arguments: str) -> str:
            identity = ("-c", "user.name=t", "-c", "user.email=t@t")
            command = ["git", *identity, *arguments]
            return subprocess.check_output(command, cwd=self.root, text=True).strip()

        git("init", "-q")
        git("commit", "-q", "--allow-empty", "-m", "base")
        with patch.object(CHECK, "ROOT", self.root):
            for path, needed in (
                ("rust/k/src/a.rs", True),
                ("Cargo.lock", True),
                ("migration/lints/clippy.toml", True),
                ("src/rust/a.cpp", False),
                ("tools/a.py", False),
            ):
                with self.subTest(path=path):
                    base = git("rev-parse", "HEAD")
                    (self.root / path).parent.mkdir(parents=True, exist_ok=True)
                    (self.root / path).write_text("x")
                    git("add", "-A")
                    git("commit", "-qm", "x")
                    self.assertEqual(CHECK.rust_changed(base), needed)

    def test_ci_runs_the_same_command_for_each_target(self) -> None:
        for workflow, target in zip(
            ("ci-windows.yml", "ci-build.yml"), CHECK.TARGETS, strict=True
        ):
            with self.subTest(target=target):
                # The paid Windows runner leaves a crate out (test-ci-policy.py).
                text = (WORKFLOWS / workflow).read_text().replace(" $LEFT_OUT ", " ")
                self.assertIn(target, text)
                command = CHECK.migration.clippy_command("--target", '"$RUST_TARGET"')
                self.assertIn(" ".join(command), text)

    def test_missing_targets_are_added_once_and_any_failure_fails(self) -> None:
        windows, linux = CHECK.TARGETS
        libraries = self.root / "toolchain/lib/rustlib"
        (libraries / linux / "lib").mkdir(parents=True)
        toolchain = '[toolchain]\nchannel = "1.2.3"\n'
        (self.root / "rust-toolchain.toml").write_text(toolchain)
        ran: list[list[str]] = []

        def run(command: list[str], **_: object) -> subprocess.CompletedProcess[str]:
            ran.append(list(command))
            if command[0] == "rustup":
                (libraries / windows / "lib").mkdir(parents=True)
            code = 101 if windows in command and command[0] == "cargo" else 0
            return subprocess.CompletedProcess(command, code, "error: x\n")

        sysroot = f"{self.root / 'toolchain'}\n"
        with (
            patch.object(CHECK, "ROOT", self.root),
            patch.object(CHECK.subprocess, "run", side_effect=run),
            patch.object(CHECK.subprocess, "check_output", return_value=sysroot),
            patch.object(CHECK.migration, "COMMON_LOCAL", self.root / "local"),
            patch.object(CHECK.migration, "driver_environment", return_value={}),
            patch.object(CHECK.stacked_base, "gate_base", return_value="base") as base,
            patch.object(CHECK, "rust_changed", side_effect=[False, True, True]),
            patch("sys.argv", ["platform-clippy.py", "--base", "origin/x"]),
            patch("builtins.print"),
        ):
            self.assertEqual(CHECK.main(), 0)
            self.assertEqual(ran, [])
            base.assert_called_once_with("origin/x")
            self.assertEqual([CHECK.main(), CHECK.main()], [1, 1])
        add = ["rustup", "target", "add", windows, "--toolchain", "1.2.3"]
        both = [
            CHECK.migration.clippy_command("--target", target)
            for target in CHECK.TARGETS
        ]
        self.assertEqual(ran, [add, *both, *both])


if __name__ == "__main__":
    unittest.main()
