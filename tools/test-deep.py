#!/usr/bin/env python3
"""Exercise the deep-check action: commit report, failures, priority, skip and refusal."""

import contextlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
from collections.abc import Callable, Generator, Sequence
from functools import partial
from pathlib import Path
from types import ModuleType, SimpleNamespace
from typing import Any, TypedDict, cast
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


TOOLS = Path(__file__).resolve().parent

# Stands in for a whole-set member's `tools/simulate.py --run-dir`: one result
# file per scenario, the deadline through the real `continuation.stop`, a game
# per scenario that the stop must end, and the published report adopted again.
FAKE_WHOLE = """
import json, os, subprocess, sys, time
from urllib.parse import quote
sys.path.insert(0, TOOLS)
from simulation import continuation
drop = os.environ["FAKE_DROP"]
path = os.path.join(drop, "control.json")
control = json.load(open(path)) if os.path.exists(path) else {}
names = control.get("scenarios", ["a", "b", "c", "d"])
if "--list" in sys.argv:
    if control.get("list_fails"):  # a listing that fails or times out
        sys.exit(1)
    print(" ".join(names))
    sys.exit(0)
value = lambda name: next(a.split("=", 1)[1] for a in sys.argv if a.startswith(name + "="))
run_dir, deadline = value("--run-dir"), float(value("--deadline"))
member = os.path.basename(run_dir).split("-", 1)[1]
control = {**control, **control.get(member, {})}
continuation.own_group()
def note(*row):
    with open(os.path.join(drop, "events.jsonl"), "a") as log:
        print(json.dumps([member, *row]), file=log)
note("pid", os.getpid())
if control.get("refuse"):
    print("Continue refused: " + control["refuse"], flush=True)
    sys.exit(2)
if control.get("no_record"):  # the build outlasted the call: no child list yet
    print("Unfinished: all scenarios", flush=True)
    sys.exit(3)
report = os.path.join(run_dir, "report.json")
if os.path.exists(report):
    print("Report: " + report, flush=True)
    sys.exit(0 if json.load(open(report))["passed"] else 1)
results = os.path.join(run_dir, "results")
os.makedirs(results, exist_ok=True)
if not os.path.exists(os.path.join(run_dir, "run.json")):
    json.dump(dict(scenarios=names), open(os.path.join(run_dir, "run.json"), "w"))
result = lambda name: os.path.join(results, quote(name, safe="") + ".json")
left = lambda: sum(not os.path.exists(result(name)) for name in names)
def stop():
    if not control.get("ignore_deadline"):
        continuation.stop(f"Unfinished: {left()} scenarios")
ran = 0
for name in names:
    if os.path.exists(result(name)):
        continue
    if ran == control.get("stop_after") or time.time() >= deadline:
        stop()
    note("scenario", name)
    game = subprocess.Popen(["sleep", "600"])
    note("game", game.pid)
    ends = time.time() + control.get("seconds", 0)
    while time.time() < ends or (control.get("hang") and ran >= control.get("hang_after", 0)):
        if time.time() >= deadline:
            stop()
        time.sleep(0.05)
    game.kill()
    game.wait()
    passed = name not in control.get("fail", ["c"])
    row = dict(scenario=name, seconds=1.5, passed=passed,
               problems=[] if passed else ["timeout"], differences=[])
    json.dump(row, open(result(name) + ".tmp", "w"))
    os.replace(result(name) + ".tmp", result(name))
    ran += 1
head = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
status = subprocess.check_output(["git", "status", "--short"], text=True).strip()
rows = [json.load(open(result(name))) for name in names]
json.dump(dict(passed=all(r["passed"] for r in rows), results=rows, candidate_commit=head,
               candidate_status=status, sanitizers=None), open(report + ".tmp", "w"))
os.replace(report + ".tmp", report)
for name in names:
    os.remove(result(name))
print("Report: " + report, flush=True)
sys.exit(0 if all(r["passed"] for r in rows) else 1)
""".replace("TOOLS", repr(str(TOOLS)))

# The real `migration.py simulate` with its reference and build steps faked:
# deep -> run_logged -> this driver -> its own run_logged -> the fake child.
FAKE_DRIVER = """
import os, sys
from pathlib import Path
sys.path.insert(0, TOOLS)
import migration
root = Path.cwd()
migration.ROOT, migration.LOCAL = root, root / ".local"
migration.COMMON_LOCAL = Path(os.environ["FAKE_COMMON"])
migration.build_games = lambda execution: None
migration.ensure_reference = lambda: None
migration.simulate_command = lambda args, child: [sys.executable, os.environ["FAKE_CHILD"], *child]
with open(os.path.join(os.environ["FAKE_DROP"], "events.jsonl"), "a") as log:
    print('["driver", "pid", %d]' % os.getpid(), file=log)
sys.argv = ["migration.py", "simulate", *sys.argv[1:]]
migration.main()
""".replace("TOOLS", repr(str(TOOLS)))


class Killed(BaseException):
    """A kill from outside: the call ends without recording its end."""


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
        self.whole = Path(self.scratch.name) / "fake_whole.py"
        self.whole.write_text(FAKE_WHOLE)
        self.driver = Path(self.scratch.name) / "fake_driver.py"
        self.driver.write_text(FAKE_DRIVER)
        environment = patch.dict(
            os.environ,
            FAKE_DROP=str(self.drop),
            FAKE_COMMON=str(self.common),
            FAKE_CHILD=str(self.whole),
        )
        environment.start()
        self.addCleanup(environment.stop)

    def command(self, root: Path, jobs: int, selectors: Sequence[str]) -> list[str]:
        return [sys.executable, str(self.fake), str(self.drop), str(jobs), *selectors]

    def run_deep(
        self,
        selectors: Sequence[str] = (),
        member_names: Sequence[str] = (),
        *,
        resume: bool = False,
        call_seconds: float = deep.CALL_SECONDS,
        jobs: int = 3,
    ) -> tuple[int, str]:
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            code = deep.run_deep(
                self.root,
                self.local,
                self.common,
                jobs,
                selectors,
                self.members,
                options=deep.CallOptions(member_names, resume, call_seconds),
            )
        return code, output.getvalue()

    def continuing(
        self, name: str = "simulate-soak", driver: bool = False
    ) -> deep.Member:
        """A whole-set member: the fake child, or the real driver around it."""
        script = self.driver if driver else self.whole

        def command(root: Path, jobs: int, selectors: Sequence[str]) -> list[str]:
            every = ["--all"] if driver and not selectors else []
            return [
                sys.executable,
                str(script),
                "--jobs",
                str(jobs),
                *every,
                *selectors,
            ]

        return deep.Member(name, command, continues=True)

    def plain(self, name: str, script: str | None = None) -> deep.Member:
        drop = self.drop / name
        drop.mkdir()
        fake = self.fake
        if script is not None:
            fake = Path(self.scratch.name) / f"{name}.py"
            fake.write_text(script)

        def command(root: Path, jobs: int, selectors: Sequence[str]) -> list[str]:
            return [sys.executable, str(fake), str(drop), str(jobs), *selectors]

        return deep.Member(name, command)

    def control(self, **values: object) -> None:
        (self.drop / "control.json").write_text(json.dumps(values))

    def events(self, kind: str, member: str = "simulate-soak") -> list[object]:
        path = self.drop / "events.jsonl"
        rows = [json.loads(line) for line in path.read_text().splitlines()]
        return [row[2] for row in rows if row[:2] == [member, kind]]

    def invocations(self) -> list[str]:
        path = self.drop / "invocations.jsonl"
        if not path.exists():
            return []
        return [json.loads(line)[0] for line in path.read_text().splitlines()]

    def record(self) -> dict:
        (path,) = (self.local / "deep").glob("*/run.json")
        return cast(dict, json.loads(path.read_text()))

    def kill_before(self, name: str) -> contextlib.AbstractContextManager[object]:
        """Kill the call from outside as `name` is about to start."""
        original = deep.DeepCall.member

        def member(call: deep.DeepCall, chosen: deep.Member) -> str:
            if chosen.name == name:
                raise Killed
            return original(call, chosen)

        return patch.object(deep.DeepCall, "member", member)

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
        return self.run_cli_output(*arguments)[0]

    def run_cli_output(self, *arguments: str) -> tuple[int, str]:
        output = io.StringIO()
        with (
            patch.object(migration, "ROOT", self.root),
            patch.object(migration, "LOCAL", self.local),
            patch.object(migration, "COMMON_LOCAL", self.common),
            patch.object(
                deep, "run_deep", partial(deep.run_deep, members=self.members)
            ),
            patch.object(sys, "argv", ["migration.py", *arguments]),
            contextlib.redirect_stdout(output),
            contextlib.redirect_stderr(output),
            self.assertRaises(SystemExit) as stopped,
        ):
            migration.main()
        return cast(int, stopped.exception.code), output.getvalue()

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

    # What differs between an uncut run and a continued one: the clock, the
    # paths of logs and run directories, and the calls themselves.
    CLOCK_AND_PATHS = ("started_at", "seconds", "calls", "calls_without_end")
    RESULT_CLOCK_AND_PATHS = ("seconds", "log", "logs", "simulation_report")

    def comparable(self, report: dict) -> dict:
        for key in self.CLOCK_AND_PATHS:
            del report[key]
        for result in report["results"]:
            for key in self.RESULT_CLOCK_AND_PATHS:
                del result[key]
        return report

    def report_path(self) -> Path:
        (path,) = (self.local / "deep").glob("*/report.json")
        return path

    def run_dir(self, member: str = "simulate-soak") -> Path:
        (path,) = (self.local / "simulation").glob(f"*-{member}")
        return path

    def reset(self) -> None:
        shutil.rmtree(self.local)
        for name in ("events.jsonl", "invocations.jsonl", "control.json"):
            (self.drop / name).unlink(missing_ok=True)

    def test_continued_run_reports_what_an_uncut_run_reports(self) -> None:
        self.members = (
            self.continuing(),
            self.plain("simulate-threaded"),
            self.plain("simulate-tsan"),
        )
        self.assertEqual(self.run_deep()[0], 1)
        uncut = json.loads(self.report_path().read_text())
        self.assertEqual(self.events("scenario"), ["a", "b", "c", "d"])
        self.reset()
        self.control(stop_after=2)
        self.assertEqual(self.run_deep()[0], 3)
        self.assertFalse(list((self.local / "deep").glob("*/report.json")))
        self.control()
        with self.kill_before("simulate-tsan"), self.assertRaises(Killed):
            self.run_deep(resume=True)
        code, output = self.run_deep(resume=True)
        self.assertEqual(code, 1, output)
        continued = json.loads(self.report_path().read_text())
        self.assertEqual(self.comparable(continued), self.comparable(uncut))
        self.assertEqual(self.events("scenario"), ["a", "b", "c", "d"])
        self.assertEqual(self.invocations(), ["simulate-threaded", "simulate-tsan"])
        calls = self.record()["calls"]
        self.assertEqual([c["ended"] for c in calls], ["cut", "killed", "finished"])
        self.assertIsNone(calls[1]["ended_at"])
        report = json.loads(self.report_path().read_text())
        self.assertEqual(report["calls_without_end"], 1)
        self.assertEqual(report["schema_version"], 2)
        self.assertEqual(len(report["results"][0]["logs"]), 2)

    def test_refused_continuations_change_nothing_but_the_record(self) -> None:
        self.members = (self.continuing(driver=True), self.plain("simulate-threaded"))
        self.control(stop_after=1)
        self.assertEqual(self.run_deep()[0], 3)
        results = self.run_dir() / "results"
        kept = {path.name: path.read_bytes() for path in results.iterdir()}
        self.assertEqual(len(kept), 1)

        def git(*arguments: str) -> None:
            subprocess.run(
                ["git", "-c", "user.name=t", "-c", "user.email=t@t", *arguments],
                cwd=self.root,
                check=True,
                capture_output=True,
            )

        def version(value: int) -> None:
            (path,) = (self.local / "deep").glob("*/run.json")
            record = json.loads(path.read_text())
            path.write_text(json.dumps({**record, "version": value}))

        stray = self.root / "stray.txt"
        cases: dict[str, tuple[Callable[[], object], Callable[[], object], Any]] = {
            "commit": (
                lambda: git("commit", "--allow-empty", "-q", "-m", "Add: other tip"),
                lambda: git("reset", "-q", "--hard", "HEAD~1"),
                {},
            ),
            "checkout": (lambda: stray.write_text("edit"), stray.unlink, {}),
            "jobs": (lambda: None, lambda: None, {"jobs": 4}),
            "selectors": (lambda: None, lambda: None, {"selectors": ["x"]}),
            "selected_members": (
                lambda: None,
                lambda: None,
                {"member_names": ["simulate-soak"]},
            ),
            "record version": (lambda: version(99), lambda: version(1), {}),
            "Continue refused: reference build": (
                lambda: self.control(refuse="reference build: 1 files differ"),
                self.control,
                {},
            ),
        }
        for field_name, (change, undo, options) in cases.items():
            with self.subTest(field_name):
                before = len(self.record()["calls"])
                members = self.record()["members"]
                change()
                try:
                    code, output = self.run_deep(resume=True, **options)
                finally:
                    undo()
                self.assertEqual(code, 2, output)
                self.assertIn(field_name, output)
                self.assertFalse(list((self.local / "deep").glob("*/report.json")))
                self.assertFalse((self.run_dir() / "report.json").exists())
                self.assertEqual(
                    {path.name: path.read_bytes() for path in results.iterdir()}, kept
                )
                calls = self.record()["calls"]
                self.assertEqual(len(calls), before + 1)
                self.assertEqual(calls[-1]["ended"], "refused")
                self.assertEqual(self.record()["members"], members)
        self.assertEqual(self.invocations(), [])
        self.assertIn("simulate-soak.", self.record()["calls"][-1]["log"])
        with patch.object(self, "local", self.root / ".local-none"):
            code, output = self.run_deep(resume=True)
        self.assertEqual(code, 2)
        self.assertIn("no run record", output)

    def test_publication_boundaries(self) -> None:
        self.members = (self.continuing(), self.plain("simulate-threaded"))
        with self.subTest("the child published, deep did not save"):
            self.control(stop_after=2)
            self.assertEqual(self.run_deep()[0], 3)
            self.control()
            subprocess.run(
                [
                    sys.executable,
                    str(self.whole),
                    f"--run-dir={self.run_dir()}",
                    "--deadline=1e12",
                ],
                cwd=self.root,
                check=False,
                capture_output=True,
            )
            self.assertTrue((self.run_dir() / "report.json").is_file())
            ran = self.events("scenario")
            self.assertEqual(ran, ["a", "b", "c", "d"])
            (path,) = (self.local / "deep").glob("*/run.json")
            (path.parent / "report.json.tmp").write_text("{")
            self.assertEqual(self.run_deep(resume=True)[0], 1)
            self.assertEqual(self.events("scenario"), ran)
            report = json.loads(self.report_path().read_text())
            self.assertEqual(report["results"][0]["scenarios"], 4)
        self.reset()
        with self.subTest("a plain member published, deep did not save"):
            original = deep.summarize
            killed: list[str] = []

            def summarize(result: deep.Result, commit: str) -> None:
                if result.name == "simulate-threaded" and not killed:
                    killed.append(result.log)
                    raise Killed
                original(result, commit)

            with patch.object(deep, "summarize", summarize), self.assertRaises(Killed):
                self.run_deep()
            self.assertTrue((self.drop / "simulate-threaded/report.json").exists())
            self.assertEqual(self.run_deep(resume=True)[0], 1)
            self.assertEqual(
                self.invocations(), ["simulate-threaded", "simulate-threaded"]
            )
            result = json.loads(self.report_path().read_text())["results"][1]
            self.assertEqual(result["logs"], [result["log"]])
            self.assertNotEqual(result["log"], killed[0])

    def test_no_progress_in_two_full_calls_ends_the_member(self) -> None:
        self.members = (self.continuing(), self.plain("simulate-threaded"))
        with self.subTest("two full calls without a result"):
            self.control(stop_after=0)
            self.assertEqual(self.run_deep()[0], 3)
            code, _ = self.run_deep(resume=True)
            self.assertEqual(code, 1)
            report = json.loads(self.report_path().read_text())
            whole = report["results"][0]
            self.assertIsNone(whole["simulation_report"])
            self.assertIn("a, b, c, d", whole["problems"][0])
            self.assertFalse(report["complete"])
            self.assertEqual(self.invocations(), ["simulate-threaded"])
        self.reset()
        with self.subTest("one cut; a harness timeout is a failing result"):
            self.control(stop_after=0)
            self.assertEqual(self.run_deep()[0], 3)
            self.control()
            self.assertEqual(self.run_deep(resume=True)[0], 1)
            report = json.loads(self.report_path().read_text())
            self.assertEqual(report["results"][0]["problems"], [])
            self.assertEqual(
                report["results"][0]["failures"][0]["problems"], ["timeout"]
            )
            self.assertEqual((report["complete"], report["passed"]), (True, False))
        self.reset()
        with self.subTest("a killed call does not count"):
            with self.kill_before("simulate-soak"), self.assertRaises(Killed):
                self.run_deep()
            self.control(stop_after=0)
            self.assertEqual(self.run_deep(resume=True)[0], 3)
            self.control()
            self.assertEqual(self.run_deep(resume=True)[0], 1)
            self.assertTrue(json.loads(self.report_path().read_text())["complete"])
        self.reset()
        with self.subTest("a cut in a call the member did not start does not count"):
            self.members = (self.plain("simulate-sanitized"), self.continuing())
            self.control(stop_after=0)
            self.assertEqual(self.run_deep()[0], 3)
            self.assertEqual(self.run_deep(resume=True)[0], 3)
            self.control()
            self.assertEqual(self.run_deep(resume=True)[0], 1)
            report = json.loads(self.report_path().read_text())
            self.assertTrue(report["complete"])

    def test_continued_selection_keeps_its_partial_mark(self) -> None:
        self.members = (self.continuing(), self.plain("simulate-threaded"))
        for selectors, names in ((["pass"], []), ([], ["simulate-soak"])):
            with self.subTest(selectors=selectors, names=names):
                self.control(stop_after=1)
                code, output = self.run_deep(selectors, names)
                self.assertEqual(code, 3, output)
                self.control()
                code, output = self.run_deep(selectors, names, resume=True)
                self.assertIn(code, (0, 1), output)
                report = json.loads(self.report_path().read_text())
                self.assertEqual((report["partial"], report["complete"]), (True, False))
                self.reset()
        shutil.rmtree(self.drop / "simulate-threaded")
        self.members = (
            self.continuing("simulate-soak"),
            self.continuing("simulate-sanitized"),
            *(self.plain(name) for name in ("simulate-threaded", "simulate-tsan")),
            self.plain("simulate-multiplayer"),
        )
        names = [member.name for member in reversed(self.members)]
        self.control(**{"simulate-sanitized": {"stop_after": 1}})
        self.assertEqual(self.run_deep(member_names=names)[0], 3)
        self.control()
        self.assertEqual(self.run_deep(member_names=names, resume=True)[0], 1)
        report = json.loads(self.report_path().read_text())
        self.assertEqual(
            (report["rotation"], report["partial"], report["complete"]),
            (False, False, True),
        )

    def assert_ended(self, pids: Sequence[object]) -> None:
        def alive(pid: object) -> bool:
            try:
                stat = Path(f"/proc/{pid}/stat").read_text()
            except OSError:
                return False
            return stat.rsplit(")", 1)[1].split()[0] != "Z"

        for _ in range(100):
            if not any(map(alive, pids)):
                return
            threading.Event().wait(0.05)
        self.fail(f"still alive: {[pid for pid in pids if alive(pid)]}")

    def test_a_report_published_while_waiting_is_not_continued(self) -> None:
        """Review finding 2: the run is chosen under the lock."""
        self.members = (self.continuing(), self.plain("simulate-threaded"))
        self.control(stop_after=1)
        self.assertEqual(self.run_deep()[0], 3)
        (path,) = (self.local / "deep").glob("*/run.json")
        waiting = deep.waiting_run

        @contextlib.contextmanager
        def published(lock: Path, until: float) -> Generator[tuple[bool, bool]]:
            (path.parent / "report.json").write_text("{}")
            with waiting(lock, until) as acquired:
                yield acquired

        with (
            patch.object(deep, "waiting_run", published),
            patch.object(deep.DeepCall, "run", side_effect=AssertionError("ran")),
        ):
            code, output = self.run_deep(resume=True)
        self.assertEqual(code, 2)
        self.assertIn("has its report", output)

    def test_a_drift_stop_survives_a_kill_before_the_report(self) -> None:
        """Review finding 3: the stop is in the record, not only in the call."""
        self.members = (
            self.plain("simulate-threaded"),
            deep.Member("simulate-tsan", self.sentinel),
        )
        with (
            patch.object(deep.DeepCall, "report", side_effect=Killed),
            self.assertRaises(Killed),
        ):
            self.run_deep(["dirty"])
        (self.root / "source.txt").write_text("original")
        self.assertEqual(self.run_deep(["dirty"], resume=True)[0], 1)
        report = json.loads(self.report_path().read_text())
        self.assertEqual([r["name"] for r in report["results"]], ["simulate-threaded"])
        self.assertIn("dirty after", report["results"][0]["problems"][0])

    def test_a_direct_child_stops_only_its_own_group(self) -> None:
        """Review finding 6: a stop does not reach the invoking process group."""
        sibling = subprocess.Popen(["sleep", "30"])
        self.addCleanup(sibling.kill)
        child = subprocess.run(
            [
                sys.executable,
                str(self.whole),
                f"--run-dir={self.local / 'simulation/20260101T000000Z-simulate-soak'}",
                "--deadline=1",
            ],
            cwd=self.root,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertIn("Unfinished: 4 scenarios", child.stdout)
        self.assertIsNone(sibling.poll())

    def test_a_member_without_a_child_list_is_named_by_the_driver(self) -> None:
        """Review finding 7: the build outlasting two calls names the set."""
        self.members = (self.continuing(), self.plain("simulate-threaded"))
        self.control(no_record=True)
        self.assertEqual(self.run_deep()[0], 3)
        self.assertEqual(self.run_deep(resume=True)[0], 1)
        whole = json.loads(self.report_path().read_text())["results"][0]
        self.assertIn(
            "4 scenarios never ran to a result: a, b, c, d", whole["problems"][0]
        )

    def test_a_failed_listing_is_not_stored_and_is_tried_again(self) -> None:
        """#1221: an empty listing latched no list; the next call lists again."""
        self.members = (self.continuing(), self.plain("simulate-threaded"))
        self.control(no_record=True, list_fails=True)
        self.assertEqual(self.run_deep()[0], 3)
        self.assertNotIn("scenarios", self.record()["members"]["simulate-soak"])
        self.control(no_record=True)
        self.assertEqual(self.run_deep(resume=True)[0], 1)
        whole = json.loads(self.report_path().read_text())["results"][0]
        self.assertIn(
            "4 scenarios never ran to a result: a, b, c, d", whole["problems"][0]
        )

    def test_a_list_never_read_is_named_as_such(self) -> None:
        self.members = (self.continuing(), self.plain("simulate-threaded"))
        self.control(no_record=True, list_fails=True)
        self.assertEqual(self.run_deep()[0], 3)
        self.assertEqual(self.run_deep(resume=True)[0], 1)
        whole = json.loads(self.report_path().read_text())["results"][0]
        self.assertIn("the scenario list could not be read", whole["problems"][0])
        self.assertNotIn("0 scenarios never ran", whole["problems"][0])

    def test_a_record_holding_an_empty_list_lists_again(self) -> None:
        """A run.json that an earlier tool latched at [] recovers."""
        self.members = (self.continuing(), self.plain("simulate-threaded"))
        self.control(no_record=True, list_fails=True)
        self.assertEqual(self.run_deep()[0], 3)
        (path,) = (self.local / "deep").glob("*/run.json")
        latched = json.loads(path.read_text())
        latched["members"]["simulate-soak"]["scenarios"] = []
        path.write_text(json.dumps(latched))
        self.control(no_record=True)
        self.run_deep(resume=True)
        self.assertEqual(
            self.record()["members"]["simulate-soak"]["scenarios"],
            ["a", "b", "c", "d"],
        )

    def test_a_call_that_waited_for_the_lock_is_no_strike(self) -> None:
        """Review finding 7: a member counts a cut only when the call had the
        lock at once; one that waited for it did not have the whole budget."""
        self.members = (self.continuing(), self.plain("simulate-threaded"))
        self.control(stop_after=0)
        self.assertEqual(self.run_deep()[0], 3)
        for _ in range(2):
            held = threading.Event()

            def hold(held: threading.Event = held) -> None:
                with deep.single_run(self.common / deep.LOCK_NAME):
                    held.set()
                    threading.Event().wait(0.3)

            holder = threading.Thread(target=hold)
            holder.start()
            held.wait(5)
            self.assertEqual(self.run_deep(resume=True)[0], 3)
            holder.join()
        state = self.record()["members"]["simulate-soak"]
        self.assertEqual((state["streak"], state["done"]), (1, False))
        self.assertEqual(state["scenarios"], ["a", "b", "c", "d"])

    def test_budget_ends_the_call_through_the_real_nesting(self) -> None:
        self.members = (self.continuing(driver=True), self.plain("simulate-threaded"))
        arguments = (
            "deep",
            "--jobs",
            "2",
            "--member",
            "simulate-soak",
            "--member",
            "simulate-threaded",
        )
        self.assertEqual(self.run_cli(*arguments, "--call-seconds", "6601"), 2)
        self.assertFalse((self.local / "deep").exists())
        # A timing test: the child runs at normal priority, not idle disk and
        # nice 19, which on a busy host held its start past the budget, and has
        # 10 s between its deadline and the budget's end; its four scenarios
        # outlast the deadline (#1170).
        with (
            patch.object(deep, "low_priority", lambda command: command),
            patch.object(deep, "DEADLINE_MARGIN", 10),
        ):
            with self.subTest("the child stops at its deadline"):
                self.control(seconds=3)
                code, output = self.run_cli_output(
                    *arguments, "--call-seconds", "14", "sel"
                )
                self.assertEqual(code, 3, output)
                self.assertIn(
                    "deep --continue --jobs 2 --member simulate-soak --member "
                    "simulate-threaded --call-seconds 14 sel",
                    output,
                )
                log = Path(self.record()["members"]["simulate-soak"]["logs"][0])
                self.assertIn("Unfinished: ", log.read_text())
                self.assert_ended(
                    self.events("pid")
                    + self.events("game")
                    + self.events("pid", "driver")
                )
                ran = len(self.events("scenario"))
                self.assertLess(ran, 4)
            with (
                self.subTest("the budget stops a child that ignores its deadline"),
                # A call must outlast the margin; this child ignores its deadline.
                patch.object(deep, "DEADLINE_MARGIN", 3),
            ):
                # One quick result, so a loaded host's first call that saw
                # none does not end the member as no progress.
                self.control(seconds=0.1, ignore_deadline=True, hang=True, hang_after=1)
                code, output = self.run_cli_output(
                    *arguments, "--continue", "--call-seconds", "4", "sel"
                )
                self.assertEqual(code, 3, output)
                self.assert_ended(
                    self.events("pid")
                    + self.events("game")
                    + self.events("pid", "driver")
                )
                calls = self.record()["calls"]
                self.assertEqual([c["ended"] for c in calls], ["cut", "cut"])
                self.assertTrue(all(c["ended_at"] for c in calls))
                self.assertLess(calls[1]["seconds"], 6)
            self.control()
            code, output = self.run_cli_output(*arguments, "--continue", "sel")
            self.assertEqual(code, 1, output)
        report = json.loads(self.report_path().read_text())
        self.assertEqual(report["results"][0]["scenarios"], 4)
        self.assertEqual(self.invocations(), ["simulate-threaded"])

    def test_a_call_within_the_margin_is_refused_before_it_writes(self) -> None:
        self.members = (self.continuing(), self.plain("simulate-threaded"))
        margin = f"{deep.DEADLINE_MARGIN:g}"
        code, output = self.run_cli_output("deep", "--call-seconds", margin)
        self.assertEqual(code, 2)
        self.assertIn("more than 300", output)
        self.assertFalse((self.local / "deep").exists())
        self.control(stop_after=1)
        self.assertEqual(self.run_cli("deep", "--jobs", "2"), 3)
        (record,) = (self.local / "deep").glob("*/run.json")
        before = record.read_bytes()
        code, output = self.run_cli_output(
            "deep", "--continue", "--jobs", "2", "--call-seconds", margin
        )
        self.assertEqual(code, 2)
        self.assertIn("more than 300", output)
        self.assertEqual(record.read_bytes(), before)
        self.control()
        code, output = self.run_cli_output(
            "deep", "--continue", "--jobs", "2", "--call-seconds", "301"
        )
        self.assertNotEqual(code, 2, output)
        self.assertNotEqual(record.read_bytes(), before)

    def test_continue_chooses_the_newest_run_and_waits_for_the_lock(self) -> None:
        self.members = (self.continuing(), self.plain("simulate-threaded"))
        self.control(stop_after=1)
        self.assertEqual(self.run_cli("deep", "--jobs", "2"), 3)
        with (
            deep.single_run(self.common / deep.LOCK_NAME) as held,
            # The call waits on the lock and never starts a child.
            patch.object(deep, "DEADLINE_MARGIN", 0),
        ):
            self.assertTrue(held)
            code, output = self.run_cli_output(
                "deep", "--continue", "--jobs", "2", "--call-seconds", "1"
            )
            self.assertEqual(code, 3, output)
            self.assertEqual(self.run_cli("deep", "--jobs", "2"), 0)
        threading.Event().wait(1.1)  # the next run's directory has a later name
        self.control()
        self.assertEqual(self.run_cli("deep", "--jobs", "2"), 1)
        code, output = self.run_cli_output("deep", "--continue", "--jobs", "2")
        self.assertEqual(code, 2)
        self.assertIn("has its report", output)

    def test_source_drift_in_a_later_call_ends_the_run(self) -> None:
        self.members = (
            self.continuing(),
            self.plain("simulate-threaded"),
            deep.Member("simulate-tsan", self.sentinel),
        )
        self.control(stop_after=1)
        self.assertEqual(self.run_deep(["dirty"])[0], 3)
        self.control()
        code, _ = self.run_deep(["dirty"], resume=True)
        self.assertEqual(code, 1)
        report = json.loads(self.report_path().read_text())
        self.assertFalse(report["complete"])
        self.assertEqual(len(report["results"]), 2)
        self.assertIn("dirty after", report["results"][1]["problems"][0])


if __name__ == "__main__":
    unittest.main()
