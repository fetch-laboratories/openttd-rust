#!/usr/bin/env python3
"""Exercise the deep-check action: commit report, failures, priority, skip and refusal."""

import contextlib
import io
import json
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
from collections.abc import Sequence
from functools import partial
from pathlib import Path
from types import ModuleType, SimpleNamespace
from typing import TypedDict, cast
from unittest.mock import patch

import deep
from simulation import speed

import migration

# Stands in for `migration.py simulate --soak`: records its own priority, writes a
# simulate-style report with one failing scenario and prints the `Report:` line.
FAKE_SIMULATE = """
import json, os, subprocess, sys
out = sys.argv[1]
with open(os.path.join(os.path.dirname(out), "invocations.jsonl"), "a") as log:
    print(json.dumps([os.path.basename(out), *sys.argv[2:]]), file=log)
head = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
status = subprocess.check_output(["git", "status", "--short"], text=True).strip()
ionice = subprocess.run(["ionice", "-p", str(os.getpid())], capture_output=True, text=True)
rows = [
    dict(scenario="a", seconds=2.5, passed=True, problems=[], differences=[]),
    dict(scenario="b", seconds=4.0, passed=False, problems=["end moments differ"],
         differences=[dict(chunk="PLYR", element=i) for i in range(5)]),
]
if "advance-head" in sys.argv[3:]:
    subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "commit",
                    "--allow-empty", "--quiet", "-m", "Add: next commit"], check=True)
if "dirty" in sys.argv[3:]:
    open("source.txt", "w").write("edit")
if any(s in sys.argv[3:] for s in ("pass", "advance-head", "dirty", "sanitized")):
    rows[1].update(passed=True, problems=[], differences=[])
passed = all(row["passed"] for row in rows)
report = os.path.join(out, "report.json")
sanitizers = dict(original={"UBSan src/a.cpp in f: overflow": ["a"]}, candidate_only={})
json.dump(dict(passed=passed, results=rows, candidate_commit=head, candidate_status=status,
               sanitizers=sanitizers if "sanitized" in sys.argv[3:] else None),
          open(report, "w"))
json.dump(dict(nice=os.nice(0), ionice=ionice.stdout, args=sys.argv[2:]),
          open(os.path.join(out, "priority.json"), "w"))
print("Report: " + report)
sys.exit(0 if passed else 1)
"""


class SourcePayload(TypedDict):
    commit: str
    status: str


class ResultPayload(TypedDict):
    name: str
    command: list[str]
    scenarios: int
    scenario_seconds: float
    failures: list[deep.Failure]
    problems: list[str]
    original_reports: dict[str, list[str]]
    source_before: SourcePayload
    source_after: SourcePayload


class ReportPayload(TypedDict):
    commit: str
    selected_members: list[str]
    rotation: bool
    partial: bool
    complete: bool
    passed: bool
    results: list[ResultPayload]


class DeepTests(unittest.TestCase):
    def setUp(self) -> None:
        self.scratch = tempfile.TemporaryDirectory()
        self.addCleanup(self.scratch.cleanup)
        self.root = Path(self.scratch.name) / "repo"
        self.root.mkdir()
        (self.root / "source.txt").write_text("original")
        for command in (
            ["init", "--quiet"],
            ["add", "source.txt"],
            ["-c", "user.name=t", "-c", "user.email=t@t", "commit", "--allow-empty"]
            + ["--quiet", "-m", "Add: nothing"],
        ):
            subprocess.run(["git", *command], cwd=self.root, check=True)
        (self.root / ".git/info/exclude").write_text(".local/\n")
        self.head = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=self.root, text=True
        ).strip()
        self.fake = Path(self.scratch.name) / "fake_simulate.py"
        self.fake.write_text(FAKE_SIMULATE)
        self.drop = Path(self.scratch.name) / "drop"
        self.drop.mkdir()
        self.members = (deep.Member("fake", self.command),)
        self.local = self.root / ".local"
        self.common = Path(self.scratch.name) / "common"

    def command(self, root: Path, jobs: int, selectors: Sequence[str]) -> list[str]:
        return [sys.executable, str(self.fake), str(self.drop), str(jobs), *selectors]

    def run_deep(
        self, selectors: Sequence[str] = (), member_names: Sequence[str] = ()
    ) -> tuple[int, str]:
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            code = deep.run_deep(
                self.root,
                self.local,
                self.common,
                3,
                selectors,
                self.members,
                member_names=member_names,
            )
        return code, output.getvalue()

    def fixture_members(self) -> None:
        def member(name: str) -> deep.Member:
            drop = self.drop / name
            drop.mkdir()

            def command(root: Path, jobs: int, selectors: Sequence[str]) -> list[str]:
                return [
                    sys.executable,
                    str(self.fake),
                    str(drop),
                    str(jobs),
                    *selectors,
                ]

            return deep.Member(name, command)

        self.members = tuple(member(item.name) for item in deep.DEEP_SET)

    def run_cli(self, *arguments: str) -> int:
        with (
            patch.object(migration, "ROOT", self.root),
            patch.object(migration, "LOCAL", self.local),
            patch.object(migration, "COMMON_LOCAL", self.common),
            patch.object(
                deep, "run_deep", partial(deep.run_deep, members=self.members)
            ),
            patch.object(sys, "argv", ["migration.py", *arguments]),
            contextlib.redirect_stdout(io.StringIO()),
            contextlib.redirect_stderr(io.StringIO()),
            self.assertRaises(SystemExit) as stopped,
        ):
            migration.main()
        return cast(int, stopped.exception.code)

    def only_report(self) -> ReportPayload:
        (path,) = (self.local / "deep").glob("*/report.json")
        self.assertTrue(path.parent.name.endswith(self.head[:12]))
        return cast(ReportPayload, json.loads(path.read_text()))

    def test_report_names_commit_and_failures_at_idle_priority(self) -> None:
        code, output = self.run_deep(["sel"])
        self.assertEqual(code, 1)
        self.assertIn("FAIL fake: 2 scenarios, 1 failed, exit 1", output)
        report = self.only_report()
        self.assertEqual(report["commit"], self.head)
        self.assertEqual((report["partial"], report["passed"]), (True, False))
        (result,) = report["results"]
        self.assertEqual(result["scenarios"], 2)
        self.assertEqual(result["scenario_seconds"], 6.5)
        (failure,) = result["failures"]
        self.assertEqual(failure["scenario"], "b")
        self.assertEqual(failure["problems"], ["end moments differ"])
        self.assertEqual(len(failure["differences"]), deep.SHOWN_DIFFERENCES)
        priority = json.loads((self.drop / "priority.json").read_text())
        self.assertEqual(priority["args"], ["3", "sel"])
        self.assertEqual(priority["nice"], 19)
        if shutil.which("ionice"):
            self.assertIn("idle", priority["ionice"])

    def test_active_run_is_skipped_without_a_report(self) -> None:
        with deep.single_run(self.common / deep.LOCK_NAME) as held:
            self.assertTrue(held)
            code, output = self.run_deep()
        self.assertEqual(code, 0)
        self.assertIn("skipped", output)
        self.assertFalse((self.local / "deep").exists())
        self.assertFalse((self.drop / "priority.json").exists())

    def test_deep_skips_while_a_speed_collection_holds_the_lock(self) -> None:
        driver = cast(ModuleType, SimpleNamespace(COMMON_LOCAL=self.common))
        with speed.collection_lock(driver):
            code, output = self.run_deep()
        self.assertEqual(code, 0)
        self.assertIn("skipped", output)
        self.assertFalse((self.local / "deep").exists())
        self.assertFalse((self.drop / "priority.json").exists())

    def test_speed_collection_waits_while_deep_runs(self) -> None:
        driver = cast(ModuleType, SimpleNamespace(COMMON_LOCAL=self.common))
        started, entered = threading.Event(), threading.Event()

        def collect() -> None:
            started.set()
            with speed.collection_lock(driver):
                entered.set()

        waiter = threading.Thread(target=collect)
        with deep.single_run(self.common / deep.LOCK_NAME) as held:
            self.assertTrue(held)
            waiter.start()
            self.assertTrue(started.wait(5))
            self.assertFalse(entered.wait(0.5))
        self.assertTrue(entered.wait(5))
        waiter.join()

    def test_clean_matching_member_passes(self) -> None:
        code, _ = self.run_deep(["pass"])
        self.assertEqual(code, 0)
        self.assertTrue(self.only_report()["passed"])

    def test_default_cli_runs_all_members_and_reports_complete_failure(self) -> None:
        self.fixture_members()
        self.assertEqual(self.run_cli("deep", "--jobs", "2"), 1)
        report = self.only_report()
        expected = [member.name for member in deep.DEEP_SET]
        self.assertEqual(report["selected_members"], expected)
        self.assertEqual([row["name"] for row in report["results"]], expected)
        self.assertEqual(
            (
                report["rotation"],
                report["partial"],
                report["complete"],
                report["passed"],
            ),
            (False, False, True, False),
        )

    def test_cli_selection_deduplicates_orders_and_forwards_cases_to_each(self) -> None:
        self.fixture_members()
        self.assertEqual(
            self.run_cli(
                "deep",
                "--member",
                "simulate-multiplayer",
                "pass",
                "--member",
                "simulate-threaded",
                "--member",
                "simulate-threaded",
                "--jobs",
                "2",
            ),
            0,
        )
        expected = ["simulate-threaded", "simulate-multiplayer"]
        report = self.only_report()
        self.assertEqual(report["selected_members"], expected)
        self.assertEqual([row["name"] for row in report["results"]], expected)
        self.assertEqual(
            [
                json.loads(line)
                for line in (self.drop / "invocations.jsonl").read_text().splitlines()
            ],
            [[name, "2", "pass"] for name in expected],
        )
        self.assertEqual(
            (
                report["rotation"],
                report["partial"],
                report["complete"],
                report["passed"],
            ),
            (True, True, False, True),
        )

    def test_explicit_full_selection_without_cases_is_complete(self) -> None:
        self.fixture_members()
        code, _ = self.run_deep(
            member_names=[member.name for member in reversed(self.members)]
        )
        self.assertEqual(code, 1)
        report = self.only_report()
        self.assertFalse(report["rotation"])
        self.assertFalse(report["partial"])
        self.assertTrue(report["complete"])

    def test_sanitized_only_without_case_selectors_is_still_partial(self) -> None:
        self.fixture_members()
        self.assertEqual(self.run_cli("deep", "--member", "simulate-sanitized"), 1)
        report = self.only_report()
        self.assertEqual(report["selected_members"], ["simulate-sanitized"])
        self.assertTrue(report["rotation"])
        self.assertTrue(report["partial"])
        self.assertFalse(report["complete"])
        (result,) = report["results"]
        self.assertEqual(result["name"], "simulate-sanitized")
        self.assertTrue((self.drop / "simulate-sanitized/report.json").exists())

    def test_whole_set_members_pass_all_only_without_selectors(self) -> None:
        """A bare simulate refuses without `--all` (#1100), so the soak and
        sanitized members pass it when no selector narrows them; the threaded,
        TSan and multiplayer members run fixed sets and never carry it."""
        whole = {"simulate-soak", "simulate-sanitized"}
        root = Path("/checkout")
        for member in deep.DEEP_SET:
            for selectors in ([], ["CASE"]):
                with self.subTest(member.name, selectors=selectors):
                    command = member.command(root, 4, selectors)
                    expected = member.name in whole and not selectors
                    self.assertEqual("--all" in command, expected)
                    self.assertEqual(
                        command[len(command) - len(selectors) :], selectors
                    )
                    parser, args, simulate_args = migration.arguments(command[2:])
                    with (
                        patch.object(migration, "SANITIZE", False),
                        patch.object(migration, "TSAN", False),
                    ):
                        migration.check_options(parser, args, simulate_args)

    def test_invalid_member_or_other_action_is_rejected_before_execution(self) -> None:
        self.fixture_members()
        for arguments in (
            ("deep", "--member", "simulate-soak", "--member", "unknown"),
            ("build", "--member", "simulate-soak"),
        ):
            with self.subTest(arguments=arguments):
                self.assertEqual(self.run_cli(*arguments), 2)
                self.assertFalse((self.local / "deep").exists())
                self.assertFalse((self.drop / "invocations.jsonl").exists())

    def test_original_sanitizer_reports_are_recorded_without_failing(self) -> None:
        code, output = self.run_deep(["sanitized"])
        self.assertEqual(code, 0)
        (result,) = self.only_report()["results"]
        self.assertEqual(
            result["original_reports"], {"UBSan src/a.cpp in f: overflow": ["a"]}
        )
        self.assertIn("1 sanitizer reports also in the original", output)

    def sentinel(self, root: Path, jobs: int, selectors: Sequence[str]) -> list[str]:
        self.fail("a second member must not run after source drift")

    def drifting_member(self) -> None:
        self.members += (deep.Member("sentinel", self.sentinel),)

    def test_source_drift_before_member_prevents_execution(self) -> None:
        def drift(root: Path, jobs: int, selectors: Sequence[str]) -> list[str]:
            (root / "source.txt").write_text("edited before launch")
            return self.command(root, jobs, selectors)

        self.members = (
            deep.Member("drift", drift),
            deep.Member("sentinel", self.sentinel),
        )
        code, _ = self.run_deep(["pass"])
        self.assertEqual(code, 1)
        report = self.only_report()
        self.assertFalse(report["complete"])
        (result,) = report["results"]
        self.assertIn("before", result["problems"][0])
        self.assertFalse((self.drop / "priority.json").exists())
        with deep.single_run(self.common / deep.LOCK_NAME) as free:
            self.assertTrue(free)

    def test_member_from_a_later_commit_is_rejected(self) -> None:
        self.drifting_member()
        code, _ = self.run_deep(["advance-head"])
        report = self.only_report()
        self.assertEqual(code, 1)
        self.assertFalse(report["passed"])
        self.assertEqual(report["commit"], self.head)
        (result,) = report["results"]
        self.assertIn("commit", result["problems"][0])
        self.assertEqual(result["source_before"], {"commit": self.head, "status": ""})
        self.assertNotEqual(result["source_after"]["commit"], self.head)
        with deep.single_run(self.common / deep.LOCK_NAME) as free:
            self.assertTrue(free)

    def test_member_from_a_dirty_checkout_is_rejected(self) -> None:
        self.drifting_member()
        code, _ = self.run_deep(["dirty"])
        report = self.only_report()
        self.assertEqual(code, 1)
        self.assertFalse(report["passed"])
        (result,) = report["results"]
        self.assertIn("dirty", result["problems"][0])
        self.assertEqual(result["source_after"]["status"], "M source.txt")
        with deep.single_run(self.common / deep.LOCK_NAME) as free:
            self.assertTrue(free)

    def test_lock_is_released_after_a_run(self) -> None:
        self.run_deep()
        with deep.single_run(self.common / deep.LOCK_NAME) as free:
            self.assertTrue(free)

    def test_dirty_checkout_is_refused(self) -> None:
        (self.root / "stray.txt").write_text("edit")
        with self.assertRaises(SystemExit):
            self.run_deep()
        self.assertFalse((self.drop / "priority.json").exists())


if __name__ == "__main__":
    unittest.main()
