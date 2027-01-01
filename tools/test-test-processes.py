#!/usr/bin/env python3
"""Check test_processes.py, the Cargo runner that gives each Rust test a process."""

import contextlib
import io
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import tomllib
import unittest
from pathlib import Path
from unittest.mock import patch

import crash_stacks
import test_processes

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).with_name("test_processes.py")

# A stand-in for a libtest binary. FAKE_TESTS maps each test to what it does;
# every run appends its PID and arguments to FAKE_LOG.
FAKE = r"""
import json, os, resource, signal, sys
tests = json.loads(os.environ["FAKE_TESTS"])
args = sys.argv[1:]
with open(os.environ["FAKE_LOG"], "a") as log:
    isolated = os.environ.get("OPENTTD_TEST_PROCESS_ISOLATED")
    log.write(json.dumps({"pid": os.getpid(), "args": args, "isolated": isolated}) + "\n")
if "--format" in args and args[args.index("--format") + 1] == "json":
    print("{}")
    sys.exit(0)
exact = "--exact" in args
skips = [args[i + 1] for i, a in enumerate(args) if a == "--skip"]
values = {args[i + 1] for i, a in enumerate(args) if a in ("--skip", "--test-threads", "--format", "--color")}
args = [a.split("=")[0] if a.startswith("--format=") else a for a in args]
filters = [a for a in args if not a.startswith("-") and a not in values]
ignored_only = "--ignored" in args
with_ignored = ignored_only or "--include-ignored" in args
def chosen(name):
    if ignored_only and tests[name] != "ignored":
        return False
    if any(s in name for s in skips):
        return False
    if not filters:
        return True
    return any(name == f if exact else f in name for f in filters)
names = [n for n in tests if chosen(n)]
if "--list" in args:
    for name in names:
        print(f"{name}: test")
    sys.exit(0)
passed = failed = ignored = 0
for name in names:
    what = tests[name]
    if what == "ignored" and not with_ignored:
        ignored += 1
        print(f"test {name} ... ignored")
    elif what == "segv":
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
        os.kill(os.getpid(), signal.SIGSEGV)
    elif what == "sleep":
        import time
        time.sleep(30)
    elif what == "fail":
        failed += 1
        print(f"output of {name}: assertion failed")
    elif what == "observes":
        passed += 1
        print("observed: no device", file=sys.stderr)
        print("other output")
    elif what == "observes_prefixed":
        passed += 1
        print(f"test {name} ... observed: prefixed device", file=sys.stderr)
        print("other output")
    elif what == "death":
        passed += 1
        print("test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 9 filtered out; finished in 0.00s")
    else:
        passed += 1
        print(f"test {name} ... ok")
result = "FAILED" if failed else "ok"
print(f"test result: {result}. {passed} passed; {failed} failed; {ignored} ignored; 0 measured; {len(tests) - len(names)} filtered out; finished in 0.00s")
sys.exit(101 if failed else 0)
"""


class TestProcessesTests(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.log = self.root / "calls.jsonl"

    def binary(self, folder: str = "deps") -> Path:
        path = self.root / folder / "kernels-0123456789abcdef"
        path.parent.mkdir(exist_ok=True)
        path.write_text(f"#!{sys.executable}\n{FAKE}")
        path.chmod(0o755)
        return path

    def run_runner(
        self,
        tests: dict[str, str],
        *args: str,
        folder: str = "deps",
        extra: dict[str, str] | None = None,
    ) -> tuple[int, str, list[dict]]:
        """Run the runner in a process of its own, as Cargo does."""
        env = os.environ | {"FAKE_TESTS": json.dumps(tests), "FAKE_LOG": str(self.log)}
        env |= extra or {}
        env.pop("CRASH_STACKS_DIR", None)
        self.log.touch()
        done = subprocess.run(
            [sys.executable, str(SCRIPT), str(self.binary(folder)), *args],
            capture_output=True,
            text=True,
            env=env,
        )
        calls = [json.loads(line) for line in self.log.read_text().splitlines()]
        return done.returncode, done.stdout + done.stderr, calls

    @staticmethod
    def runs(calls: list[dict]) -> list[dict]:
        return [call for call in calls if "--list" not in call["args"]]

    def test_a_passed_test_shows_only_what_it_observed(self) -> None:
        code, shown, _ = self.run_runner(
            {"a::one": "observes", "a::prefixed": "observes_prefixed", "a::two": "ok"}
        )
        self.assertEqual(code, 0)
        self.assertIn("test a::one ... ok\nobserved: no device\n", shown)
        self.assertIn("test a::prefixed ... ok\nobserved: prefixed device\n", shown)
        self.assertNotIn("other output", shown)

    def test_each_selected_test_runs_in_a_process_of_its_own(self) -> None:
        tests = {"a::one": "ok", "a::two": "death", "b::three": "ok"}
        code, shown, calls = self.run_runner(tests)
        self.assertEqual(code, 0)
        runs = self.runs(calls)
        self.assertEqual(
            sorted(run["args"][1] for run in runs), ["a::one", "a::two", "b::three"]
        )
        self.assertEqual(len({run["pid"] for run in runs}), 3)
        for run in runs:
            self.assertEqual(run["args"][0], "--exact")
            self.assertEqual(run["args"][2:4], ["--test-threads", "1"])
        self.assertIn("test a::two ... ok", shown)
        self.assertIn(
            "test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; "
            "0 filtered out;",
            shown,
        )

    def test_a_failure_and_a_crash_fail_the_run_and_the_rest_still_run(self) -> None:
        tests = {"a::bad": "fail", "a::crash": "segv", "a::good": "ok"}
        code, shown, calls = self.run_runner(tests)
        self.assertEqual(code, test_processes.FAILED_STATUS)
        self.assertEqual(len(self.runs(calls)), 3)
        self.assertIn("test a::good ... ok", shown)
        self.assertIn("---- a::bad (its own process) ----", shown)
        self.assertIn("output of a::bad: assertion failed", shown)
        self.assertIn("died by signal 11 (SIGSEGV)", shown)
        self.assertIn("failures:\n    a::bad\n    a::crash", shown)
        self.assertIn("test result: FAILED. 1 passed; 2 failed; 0 ignored;", shown)

    def test_filters_and_skips_choose_tests_as_libtest_does(self) -> None:
        tests = {"a::one": "ok", "a::two": "ok", "b::one": "ok", "b::two": "ok"}
        code, shown, calls = self.run_runner(tests, "one", "--skip", "b::", "a::two")
        self.assertEqual(code, 0)
        self.assertEqual(
            sorted(run["args"][1] for run in self.runs(calls)), ["a::one", "a::two"]
        )
        self.assertIn(
            "2 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out", shown
        )

    def test_ignored_tests_report_as_ignored_or_run_when_asked(self) -> None:
        tests = {"a::one": "ok", "a::slow": "ignored"}
        _, shown, _ = self.run_runner(tests)
        self.assertIn("test a::slow ... ignored", shown)
        self.assertIn("1 passed; 0 failed; 1 ignored;", shown)
        self.log.unlink()
        _, shown, calls = self.run_runner(tests | {"a::slow2": "ignored"}, "--ignored")
        self.assertIn(
            "2 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out", shown
        )
        for run in self.runs(calls):
            self.assertIn("--include-ignored", run["args"])

    def test_quiet_prints_one_mark_a_test(self) -> None:
        _, shown, _ = self.run_runner({"a": "ok", "b": "ok", "c": "fail"}, "-q")
        marks = next(
            line for line in shown.splitlines() if line and set(line) <= set(".F")
        )
        self.assertEqual(sorted(marks), [".", ".", "F"])
        self.assertNotIn("test a ... ok", shown)

    def test_other_runs_are_left_to_the_binary_unchanged(self) -> None:
        tests = {"a::one": "ok", "a::two": "ok"}
        for folder, args in (
            ("release", ()),  # A binary that is not a test binary.
            ("deps", ("a::one", "--exact")),  # One test selected.
            ("deps", ("--list",)),
            ("deps", ("--help",)),
        ):
            with self.subTest(folder=folder, args=args):
                self.log.unlink(missing_ok=True)
                _, shown, calls = self.run_runner(tests, *args, folder=folder)
                self.assertEqual(calls[-1]["args"], list(args))
                self.assertNotIn("each in a process of its own", shown)

    def test_capture_and_format_options_keep_a_process_a_test(self) -> None:
        tests = {"a::one": "ok", "a::two": "ok", "a::three": "ok"}
        for args in (("--no-capture",), ("--format=terse", "--show-output")):
            with self.subTest(args=args):
                self.log.unlink(missing_ok=True)
                code, shown, calls = self.run_runner(tests, *args)
                self.assertEqual(code, 0, shown)
                runs = self.runs(calls)
                self.assertEqual(len({run["pid"] for run in runs}), 3)
                self.assertIn("each in a process of its own", shown)

    def test_a_skip_named_like_an_option_keeps_a_process_a_test(self) -> None:
        tests = {"a::one": "ok", "a::two": "ok", "a::--help": "ok"}
        code, shown, calls = self.run_runner(tests, "--skip", "--help")
        self.assertEqual(code, 0, shown)
        self.assertEqual(
            sorted(run["args"][1] for run in self.runs(calls)), ["a::one", "a::two"]
        )

    def test_an_unknown_argument_is_refused_unless_asked_for_in_process(self) -> None:
        tests = {"a::one": "ok", "a::two": "ok"}
        code, shown, calls = self.run_runner(tests, "--format", "json")
        self.assertEqual((code, calls), (2, []))
        self.assertIn("OPENTTD_TEST_IN_PROCESS=1", shown)
        code, shown, calls = self.run_runner(
            tests, "--format", "json", extra={"OPENTTD_TEST_IN_PROCESS": "1"}
        )
        self.assertEqual(code, 0)
        self.assertEqual(calls[-1]["args"], ["--format", "json"])

    def test_only_a_process_of_one_test_is_marked_isolated(self) -> None:
        tests = {"a::one": "ok", "a::two": "ok"}
        inherited = {test_processes.ISOLATED: "1"}
        _, _, calls = self.run_runner(tests)
        self.assertEqual([run["isolated"] for run in self.runs(calls)], ["1", "1"])
        for args, extra in (
            (("--format", "json"), {"OPENTTD_TEST_IN_PROCESS": "1"}),
            (("a::one", "--exact"), {}),
        ):
            with self.subTest(args=args):
                self.log.unlink()
                _, _, calls = self.run_runner(tests, *args, extra=inherited | extra)
                self.assertEqual(calls[-1]["args"], list(args))
                self.assertEqual({call["isolated"] for call in calls}, {None})

    def test_a_signal_starts_no_further_test_and_ends_the_running_one(self) -> None:
        tests = {"a::one": "sleep", "a::two": "ok", "a::three": "ok"}
        env = os.environ | {"FAKE_TESTS": json.dumps(tests), "FAKE_LOG": str(self.log)}
        env.pop("CRASH_STACKS_DIR", None)
        self.log.touch()
        for number, status in ((signal.SIGINT, 130), (signal.SIGTERM, 143)):
            with self.subTest(signal=number):
                self.log.write_text("")
                runner = subprocess.Popen(
                    [
                        sys.executable,
                        str(SCRIPT),
                        str(self.binary()),
                        "--test-threads",
                        "1",
                    ],
                    stdout=subprocess.PIPE,
                    stderr=subprocess.STDOUT,
                    text=True,
                    env=env,
                )
                deadline = time.monotonic() + 20
                while not any(
                    "a::one" in line for line in self.log.read_text().splitlines()
                ):
                    self.assertLess(time.monotonic(), deadline)
                    time.sleep(0.05)
                (sleeper,) = self.runs(
                    [json.loads(line) for line in self.log.read_text().splitlines()]
                )
                runner.send_signal(number)
                shown, _ = runner.communicate(timeout=20)
                self.assertEqual(runner.returncode, status, shown)
                self.assertIn("no further test started", shown)
                calls = [json.loads(x) for x in self.log.read_text().splitlines()]
                self.assertEqual(
                    [run["args"][1] for run in self.runs(calls)], ["a::one"]
                )
                with self.assertRaises(ProcessLookupError):
                    os.kill(sleeper["pid"], 0)

    def test_the_default_worker_count_follows_the_cores_allowed(self) -> None:
        with (
            patch.dict(os.environ, {"RUST_TEST_THREADS": ""}),
            patch.object(test_processes.os, "sched_getaffinity", return_value={0, 3}),
        ):
            self.assertEqual(test_processes.workers(test_processes.Plan()), 2)

    def test_plan_reads_libtest_arguments(self) -> None:
        found = test_processes.plan(
            ["x", "--skip=y", "--test-threads", "3", "--nocapture", "--color", "never"]
        )
        assert found is not None
        self.assertEqual(found.select, ["x", "--skip=y"])
        self.assertEqual(found.passed, ["--nocapture", "--color", "never"])
        self.assertEqual(test_processes.workers(found), 3)
        self.assertIsNone(test_processes.plan(["--test-threads", "0"]))
        self.assertIsNone(test_processes.plan(["--skip"]))
        self.assertIsNone(test_processes.plan(["--bench"]))
        self.assertIsNone(test_processes.plan(["--format", "json"]))
        self.assertIsNone(test_processes.plan(["-Z", "unstable-options"]))
        with patch.dict(os.environ, {"RUST_TEST_THREADS": "5"}):
            self.assertEqual(test_processes.workers(test_processes.Plan()), 5)

    def test_with_crash_stacks_a_crashed_test_reports_its_stacks(self) -> None:
        reported: list[list[str]] = []
        env = {
            "CRASH_STACKS_DIR": str(self.root / "stacks"),
            "FAKE_TESTS": json.dumps({"a::crash": "segv", "a::good": "ok"}),
            "FAKE_LOG": str(self.log),
        }
        stdout = io.StringIO()
        with (
            patch.dict(os.environ, env),
            patch.object(test_processes.sys, "platform", "linux"),
            patch.object(crash_stacks, "prepare_cores", return_value=None),
            patch.object(crash_stacks, "raise_core_limit", lambda: None),
            patch.object(
                crash_stacks, "report", lambda command, *_: reported.append(command)
            ),
            contextlib.redirect_stdout(stdout),
        ):
            code = test_processes.main([str(self.binary())])
        self.assertEqual(code, test_processes.FAILED_STATUS)
        (command,) = reported
        self.assertEqual(command[1:3], ["--exact", "a::crash"])
        self.assertIn("died by signal 11 (SIGSEGV)", stdout.getvalue())

    def test_cargo_runs_every_test_binary_through_the_script(self) -> None:
        config = tomllib.loads((ROOT / ".cargo/config.toml").read_text())
        variable = config["env"]["OPENTTD_TEST_PROCESSES"]
        self.assertEqual((ROOT / variable["value"]).resolve(), SCRIPT.resolve())
        unix = config["target"]["cfg(unix)"]["runner"]
        windows = config["target"]["cfg(windows)"]["runner"]
        self.assertEqual(unix[1:], windows[1:])
        # The runner as Cargo starts it, from a package's folder.
        env = os.environ | {
            "OPENTTD_TEST_PROCESSES": str(SCRIPT),
            "FAKE_TESTS": json.dumps({"a": "ok", "b": "ok"}),
            "FAKE_LOG": str(self.log),
        }
        env.pop("CRASH_STACKS_DIR", None)
        done = subprocess.run(
            [sys.executable, *unix[1:], str(self.binary())],
            capture_output=True,
            text=True,
            env=env,
            cwd=ROOT / "rust/openttd-kernels",
        )
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("each in a process of its own", done.stdout)
        self.assertEqual(
            len(self.runs([json.loads(x) for x in self.log.read_text().splitlines()])),
            2,
        )


if __name__ == "__main__":
    unittest.main()
