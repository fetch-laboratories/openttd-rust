#!/usr/bin/env python3
"""Check preflight's reading of Quick and the pinned commit checker checkout."""

import argparse
import atexit
import contextlib
import importlib.util
import io
import json
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from collections.abc import Callable, Generator
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager, nullcontext
from functools import partial
from pathlib import Path
from subprocess import CompletedProcess
from types import ModuleType, SimpleNamespace
from typing import Any, cast
from unittest.mock import Mock, patch

import git_hooks
import preflight
import preflight_stamp
import quick_workflow
import validation_execution
import vcs
import yaml

REPO = Path(__file__).resolve().parents[1]

# These tests hold slots of their own: the agent's scope keeps its CPU weight.
os.environ[validation_execution.WEIGHT_VARIABLE] = "0"


def workflow(*steps: quick_workflow.Step) -> quick_workflow.Workflow:
    return {"jobs": {"quick": {"steps": list(steps)}}}


def fixture_commit(root: Path, title: str) -> str:
    """Commit everything in a scratch repository, creating it if needed."""
    if not (root / ".git").exists():
        vcs.git("init", "-q", cwd=root)
    vcs.git("add", "-A", cwd=root)
    vcs.git(
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@example.invalid",
        "commit",
        "-qm",
        title,
        cwd=root,
    )
    return vcs.git("rev-parse", "HEAD", cwd=root).strip()


# Passing stand-ins for the steps preflight adds to Quick's.
OWN_STEPS = dict.fromkeys(
    ("tools/compile-check.py", "tools/platform-clippy.py"), "pass\n"
)


class WorkflowTests(unittest.TestCase):
    def test_every_quick_run_step_is_run_or_skipped(self) -> None:
        # Every job's steps, so preflight still runs each gate after the split (#1063).
        quick = yaml.safe_load(preflight.WORKFLOW.read_text())
        names = {
            step.get("name", "")
            for job in quick["jobs"].values()
            for step in job["steps"]
            if "run" in step
        }
        ran = [step.name for step in preflight.workflow_steps(quick, "base")]
        self.assertEqual(len(ran), len(set(ran)), "a step runs twice")
        # The tool tests' step runs as one step a file, named after its step.
        whole = {name.split(": test-")[0] for name in ran}
        self.assertEqual(whole | set(preflight.SKIPPED), names, "unlisted step")
        self.assertFalse(set(ran) & set(preflight.SKIPPED))
        self.assertIn("Python complexity debt and lint policy", ran)

    def test_workflow_steps_read_every_job_in_file_order(self) -> None:
        """The Rust job's steps first, the reporting job's step skipped (#1063)."""
        quick: quick_workflow.Workflow = {
            "jobs": {
                "rust": {"steps": [{"name": "a", "run": "true"}]},
                "python": {"steps": [{"uses": "x"}, {"name": "b", "run": "true"}]},
                "quick": {
                    "needs": ["rust", "python"],
                    "steps": [
                        {
                            "name": "Require every Quick job to succeed",
                            "if": "needs.rust.result != 'success'",
                            "env": {"RESULTS": "${{ needs.rust.result }}"},
                            "run": "exit 1",
                        }
                    ],
                },
            }
        }
        ran = [step.name for step in preflight.workflow_steps(quick, "base")]
        self.assertEqual(ran, ["a", "b"])

    def test_the_tool_tests_step_runs_one_step_a_file(self) -> None:
        """Each tools/test-*.py is a step of its own, with its step's env, so
        preflight's jobs share the files instead of one job running them all
        one after another (#1170); any other step stays whole."""
        quick = workflow(
            {"name": "Lint", "run": "true"},
            {
                "name": "Tests",
                "run": f"{quick_workflow.TOOL_TESTS}\n",
                "env": {"A": "1"},
            },
        )
        steps = preflight.workflow_steps(quick, "base")
        tests = quick_workflow.tool_tests()
        self.assertGreater(len(tests), 1)
        self.assertEqual(
            [step.name for step in steps],
            ["Lint", *(f"Tests: {test.name}" for test in tests)],
        )
        self.assertEqual(
            [step.command for step in steps[1:]],
            [["python3", str(test)] for test in tests],
        )
        self.assertTrue(all(step.env == {"A": "1"} for step in steps[1:]))
        self.assertEqual(
            preflight.selected([s.name for s in steps], ["tests"]),
            [step.name for step in steps[1:]],
        )

    def test_quicks_tool_tests_step_runs_every_test_file_in_order(self) -> None:
        """Quick's own step, run as CI runs it on a scratch suite, runs every
        tools/test-*.py in parallel and nothing else, prints failures clearly,
        and exits non-zero if any fails: the files preflight splits (#1170)."""
        quick = yaml.safe_load(preflight.WORKFLOW.read_text())
        (run,) = [
            step["run"]
            for step in quick_workflow.steps(quick)
            if step.get("run", "").strip() == quick_workflow.TOOL_TESTS.strip()
        ]
        names = [test.name for test in quick_workflow.tool_tests()]
        self.assertEqual(
            names, sorted(path.name for path in (REPO / "tools").glob("test-*.py"))
        )
        self.assertIn("test-preflight.py", names)
        for failing, code in ((None, 0), ("b", 1)):
            with self.subTest(failing=failing), tempfile.TemporaryDirectory() as d:
                root = Path(d)
                (root / "tools").mkdir()
                for name in ("c", "a", "b", "x"):
                    exit = 1 if name == failing else 0
                    path = "tools/" + (
                        "helper.py" if name == "x" else f"test-{name}.py"
                    )
                    (root / path).write_text(
                        f"open('ran', 'a').write({name!r})\n"
                        f"import sys; print('boom-{name}', file=sys.stderr)\n"
                        f"raise SystemExit({exit})\n"
                    )
                result = subprocess.run(
                    [*preflight.SHELL, run], cwd=root, capture_output=True, text=True
                )
                self.assertEqual(result.returncode != 0, bool(code), result.stderr)
                self.assertEqual(sorted((root / "ran").read_text()), ["a", "b", "c"])
                if failing:
                    self.assertIn(
                        f"=== tools/test-{failing}.py (exit 1) ===", result.stdout
                    )
                    self.assertIn(f"boom-{failing}", result.stderr)
                else:
                    self.assertNotIn("===", result.stdout)

    def test_a_pending_suppression_passes_quicks_lint_policy_step(self) -> None:
        """Preflight runs Quick's lint-policy line with no event set, so a
        suppression awaiting its acceptance passes and the tree can stamp; the
        merge group's event fails it (#1013)."""
        quick = yaml.safe_load(preflight.WORKFLOW.read_text())
        (step,) = [
            step
            for step in preflight.workflow_steps(quick, "base")
            if "tools/lint-policy.py" in step.command[-1]
        ]
        (line,) = [
            line for line in step.command[-1].splitlines() if "lint-policy.py" in line
        ]
        source = "pub struct Native;\n"
        allowed = (
            "#[allow(non_upper_case_globals)]\nimpl Native { pub const N: u8 = 1; }\n"
        )
        site = "rust/x.rs | impl Native | allow non_upper_case_globals"
        record = {
            "kind": "suppression",
            "tool": "rust",
            "site": site,
            "before": 0,
            "after": 1,
            "operation": "Native::N",
            "source_contract": "original spelling",
            "reason": "keep the original's name",
            "retiring_owner": "owner",
            "retirement_condition": "when the API goes",
        }
        modules = (
            "lint-policy",
            "cleanup_contract",
            "code_lines",
            "result_store",
            "rust_syntax",
            "stacked_base",
            "vcs",
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "tools").mkdir()
            for name in modules:
                shutil.copy(REPO / "tools" / f"{name}.py", root / "tools")
            (root / "rust").mkdir()
            (root / "rust/x.rs").write_text(source)
            commit = partial(fixture_commit, root)
            base = commit("Add: fixture")
            (root / "rust/x.rs").write_text(source + allowed)
            records = root / "migration/cleanup-records/t3-x.json"
            records.parent.mkdir(parents=True)
            records.write_text(json.dumps([record]))
            commit("Add: pending suppression")
            # No GitHub: an unreadable discussion leaves the acceptance unchecked.
            stubs = root / "stubs"
            stubs.mkdir()
            (stubs / "gh").write_text("#!/bin/sh\nexit 1\n")
            (stubs / "gh").chmod(0o755)
            env = preflight.environment() | step.env | {"BASE_REF": base}
            env.pop("GITHUB_EVENT_NAME", None)
            env.pop("GITHUB_EVENT_PATH", None)
            env["PATH"] = f"{stubs}{os.pathsep}{env['PATH']}"
            for event, code in ((None, 0), ("merge_group", 1)):
                if event:
                    env["GITHUB_EVENT_NAME"] = event
                done = subprocess.run(
                    [*preflight.SHELL, line],
                    cwd=root,
                    env=env,
                    capture_output=True,
                    text=True,
                )
                with self.subTest(event=event):
                    self.assertEqual(done.returncode, code, done.stdout + done.stderr)
                    shown = "pending review" if code == 0 else "lacks its reviewer"
                    self.assertIn(shown, done.stdout)

    def test_a_new_run_step_runs_without_a_list_entry(self) -> None:
        steps = preflight.workflow_steps(
            workflow({"uses": "actions/checkout@v6"}, {"name": "New", "run": "true"}),
            "base",
        )
        self.assertEqual([step.name for step in steps], ["New"])
        self.assertEqual(steps[0].command[-1], "true")

    def test_base_ref_bound_and_tokens_left_local(self) -> None:
        (step,) = preflight.workflow_steps(
            workflow(
                {
                    "name": "Gate",
                    "run": 'gate --base-ref "$BASE_REF"',
                    "env": {
                        "BASE_REF": "${{ inputs.base-ref || github.event.before }}",
                        "GH_TOKEN": "${{ github.token }}",
                        "GITHUB_TOKEN": "${{ github.token }}",
                        "PACKAGES": "valgrind",
                    },
                }
            ),
            "abc123",
        )
        self.assertEqual(step.env, {"BASE_REF": "abc123", "PACKAGES": "valgrind"})

    def test_unknown_expressions_and_conditions_stop_naming_the_step(self) -> None:
        for entry in (
            {"name": "Gate", "run": "echo ${{ github.sha }}"},
            {"name": "Gate", "run": "true", "env": {"X": "${{ github.sha }}"}},
            {"name": "Gate", "run": "true", "env": {"GH_TOKEN": "${{ secrets.X }}"}},
            {"name": "Gate", "run": "true", "env": {"BASE_REF": "${{ github.sha }}"}},
            {
                "name": "Gate",
                "run": "true",
                "env": {"BASE_REF": "${{ inputs.base-ref || secrets.X }}"},
            },
            {"name": "Gate", "run": "true", "env": {"BASE_REF": "${{ x }}${{ y }}"}},
            {"name": "Gate", "run": "true", "if": "github.event_name == 'push'"},
        ):
            with self.assertRaisesRegex(ValueError, "step 'Gate'"):
                preflight.workflow_steps(
                    workflow(cast(quick_workflow.Step, entry)), "base"
                )

    def test_step_selection(self) -> None:
        names = ["Rust checks", "Ruff ratchet", "Strings"]
        self.assertEqual(preflight.selected(names, None), names)
        self.assertEqual(
            preflight.selected(names, ["ruff", "STRINGS"]), ["Ruff ratchet", "Strings"]
        )
        with self.assertRaisesRegex(ValueError, "no step matches 'nothing'"):
            preflight.selected(names, ["nothing"])


STEPS = ["--step", "Short", "--step", "Fails", "--step", "Long"]


def fake_popen() -> tuple[type, list[list[str]]]:
    """A Popen stand-in whose step fails when its command ends in `false`,
    and the list of commands it was started with."""
    calls: list[list[str]] = []

    class Popen:
        def __init__(self, command: list[str], **_: object) -> None:
            calls.append(command)
            self.pid = -1  # signal_group never signals it
            self.returncode = 1 if command[-1] == "false" else 0

        def wait(self, _timeout: float | None = None) -> int:
            return self.returncode

    return Popen, calls


def steps_of(*pairs: tuple[str, str]) -> list[preflight.Step]:
    return [preflight.Step(name, [command]) for name, command in pairs]


class StaleTests(unittest.TestCase):
    def test_the_stale_check_reads_the_compile_checks_verdict(self) -> None:
        reason = "build-rust predates the base merge abc"
        for code, out, expected in (
            (1, reason, reason),
            (0, "", ""),
            (1, "", ""),
            (2, "", ""),
        ):
            script = f"import sys; print({out!r}); sys.exit({code})"
            with (
                self.subTest(code=code, out=out),
                patch.object(preflight, "STALE", [sys.executable, "-c", script]),
                patch("builtins.print"),
            ):
                self.assertEqual(preflight.stale("base"), expected)

    def test_a_stop_during_the_stale_checks_start_still_ends_it(self) -> None:
        # The stop lands once the child exists and before stale()'s cleanup is in
        # place, whatever the host's load: Popen's __enter__ is that window (#1221).
        # Without the held signals the stop would leave the child running.
        with tempfile.TemporaryDirectory() as directory:
            started = Path(directory) / "pid"
            script = (
                "import os, sys, time;"
                " open(sys.argv[1], 'w').write(str(os.getpid())); time.sleep(60)"
            )
            children: list[subprocess.Popen[bytes]] = []

            class Popen(subprocess.Popen[bytes]):
                def __enter__(self) -> "Popen":
                    children.append(self)
                    os.kill(os.getpid(), signal.SIGTERM)
                    return super().__enter__()

            previous = signal.signal(signal.SIGTERM, preflight.interrupt)
            reaped: list[int | None] = []
            try:
                with (
                    patch.object(preflight, "STALE", [sys.executable, "-c", script]),
                    patch.object(preflight.subprocess, "Popen", Popen),
                    self.assertRaises(KeyboardInterrupt),
                ):
                    preflight.stale(str(started))
            finally:
                signal.signal(signal.SIGTERM, previous)
                for child in children:
                    # stale()'s stop reaps the child; one it left running (a
                    # mutation run) is ended here and fails the test below.
                    reaped.append(child.returncode)
                    with contextlib.suppress(ProcessLookupError):
                        os.killpg(child.pid, signal.SIGKILL)
                    child.wait()
            self.assertEqual(len(reaped), 1)
            self.assertIsNotNone(reaped[0])

    def test_a_child_starts_without_the_blocked_stop_signals(self) -> None:
        """#1221: the stale check and a step started on the main thread get the
        mask from before the block, so a stop's SIGTERM reaches them at once."""
        stops = {signal.SIGHUP, signal.SIGINT, signal.SIGTERM}
        script = (
            "import sys; print(next(line.split()[1] for line in"
            " open('/proc/self/status') if line.startswith('SigBlk:'))); sys.exit(1)"
        )

        def blocked(text: str) -> set[int]:
            mask = int(text.strip(), 16)
            return {number for number in stops if mask >> (number - 1) & 1}

        with patch.object(preflight, "STALE", [sys.executable, "-c", script]):
            self.assertEqual(blocked(preflight.stale("base")), set())
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "step.log"
            step = preflight.Step("mask", [sys.executable, "-c", script])
            with patch("builtins.print"):
                process = preflight.launch(step, dict(os.environ), log)
            assert process is not None
            try:
                process.wait(timeout=60)
            finally:
                preflight.unblock()
                preflight.ACTIVE.discard(process)
            self.assertEqual(blocked(log.read_text()), set())
        # The parent's own mask is restored after the start.
        self.assertEqual(stops & signal.pthread_sigmask(signal.SIG_BLOCK, set()), set())

    def test_a_stop_ends_the_stale_check_and_its_group(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            started = Path(directory) / "pid"
            script = (
                "import os, sys, time; open(sys.argv[1], 'w').write(str(os.getpid()));"
                " time.sleep(60)"
            )

            def signal_once_started() -> None:
                deadline = time.monotonic() + 20
                while not started.exists() or not started.read_text():
                    if time.monotonic() > deadline:
                        return
                    time.sleep(0.05)
                os.kill(os.getpid(), signal.SIGTERM)

            previous = signal.signal(signal.SIGTERM, preflight.interrupt)
            sender = threading.Thread(target=signal_once_started)
            try:
                with patch.object(preflight, "STALE", [sys.executable, "-c", script]):
                    sender.start()
                    with self.assertRaises(KeyboardInterrupt):
                        preflight.stale(str(started))
            finally:
                sender.join()
                signal.signal(signal.SIGTERM, previous)
            with self.assertRaises(ProcessLookupError):
                os.kill(int(started.read_text()), 0)


class RunTests(unittest.TestCase):
    def setUp(self) -> None:
        # The stale-build check runs compile-check; a test of it patches it.
        stale = patch.object(preflight, "stale", return_value="")
        stale.start()
        self.addCleanup(stale.stop)

    def test_steps_do_not_inherit_the_driver_target_folder(self) -> None:
        # #1138: run from a `migration.py env` shell, Quick's Python tests built
        # their scratch crates into the worktree's target folder.
        exported = str(preflight.migration.CARGO_TARGET_DIR)
        with patch.dict(os.environ, {"CARGO_TARGET_DIR": exported}):
            self.assertNotIn("CARGO_TARGET_DIR", preflight.environment())

    def test_execute_exports_preflight_base_to_steps(self) -> None:
        seen_envs: list[dict[str, str]] = []

        def fake_serial(
            _chosen: list[preflight.Step],
            env: dict[str, str],
            _logs: Path,
            _keep_going: bool,
        ) -> preflight.Verdicts:
            seen_envs.append(dict(env))
            return preflight.Verdicts([], [])

        options = argparse.Namespace(jobs=1, keep_going=False, step=["Only"])
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight, "serial", side_effect=fake_serial),
            patch.object(preflight, "needs_slot", return_value=False),
        ):
            preflight.execute(
                options,
                [preflight.Step("Only", ["true"])],
                Path(directory),
                "headsha",
                "basesha",
            )
        self.assertEqual(len(seen_envs), 1)
        self.assertEqual(seen_envs[0].get("OPENTTD_PREFLIGHT_BASE"), "basesha")

    def run_steps(self, argv: list[str], timings: dict[str, float]) -> tuple:
        """main over three steps, the middle one failing, with these recorded
        timings: its code, commands, printed lines, saved timings and logs."""
        quick = workflow(
            {"name": "Short", "run": "true"},
            {"name": "Fails", "run": "false"},
            {"name": "Long", "run": "true"},
        )
        popen, calls = fake_popen()
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight, "hooks_checkout", return_value=Path("/hooks")),
            patch.object(preflight, "git", return_value="sha"),
            patch.object(preflight.yaml, "safe_load", return_value=quick),
            patch.object(preflight.migration, "LOCAL", Path(directory)),
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch.object(preflight.subprocess, "Popen", popen),
            patch.object(sys, "argv", ["preflight.py", *STEPS, *argv]),
            patch("builtins.print") as printed,
        ):
            (Path(directory) / preflight.TIMINGS).parent.mkdir(parents=True)
            (Path(directory) / preflight.TIMINGS).write_text(json.dumps(timings))
            code = preflight.main()
            saved = json.loads((Path(directory) / preflight.TIMINGS).read_text())
            logs = sorted(p.name for p in Path(directory).glob("preflight/2*/*.log"))
        lines = "\n".join(str(call.args[0]) for call in printed.call_args_list)
        commands = [command[-1] for command in calls]
        return code, commands, lines, saved, logs

    def test_steps_run_longest_first_and_report_in_step_order(self) -> None:
        timings = {"Short": 1.0, "Fails": 5.0, "Long": 90.0, "Gone": 3.0}
        code, commands, lines, saved, logs = self.run_steps(["--jobs", "1"], timings)
        self.assertEqual(code, 1)
        self.assertEqual(commands, ["true", "false", "true"])  # workflow order
        code, commands, lines, saved, logs = self.run_steps(["--jobs", "2"], timings)
        self.assertEqual(code, 1)
        self.assertEqual(sorted(commands), ["false", "true", "true"])
        self.assertEqual(logs, ["01.log", "02.log", "03.log"])
        self.assertIn("failed: Fails;", lines)
        self.assertEqual(set(saved), {"Short", "Fails", "Long"})
        self.assertLess(saved["Long"], 90)  # this run's time replaces the last
        # A step's result is printed whole, after its start line.
        self.assertRegex(lines, r"--> Fails\n(.*\n)*    exit 1; full output: .*02\.log")

    def test_step_run_prunes_stale_timings_and_keeps_skipped_valid_steps(
        self,
    ) -> None:
        quick = workflow(
            {"name": "Short", "run": "true"},
            {"name": "Fails", "run": "false"},
            {"name": "Long", "run": "true"},
        )
        timings = {"Short": 1.0, "Fails": 5.0, "Long": 90.0, "Gone": 3.0}
        popen, _ = fake_popen()
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight, "hooks_checkout", return_value=Path("/hooks")),
            patch.object(preflight, "git", return_value="sha"),
            patch.object(preflight.yaml, "safe_load", return_value=quick),
            patch.object(preflight.migration, "LOCAL", Path(directory)),
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch.object(preflight.subprocess, "Popen", popen),
            patch.object(
                sys, "argv", ["preflight.py", "--step", "Short", "--jobs", "2"]
            ),
            patch("builtins.print"),
        ):
            path = Path(directory) / preflight.TIMINGS
            path.parent.mkdir(parents=True)
            path.write_text(json.dumps(timings))
            self.assertEqual(preflight.main(), 0)
            saved = json.loads(path.read_text())
        self.assertEqual(set(saved), {"Short", "Fails", "Long"})
        self.assertEqual(saved["Fails"], 5.0)
        self.assertEqual(saved["Long"], 90.0)
        self.assertNotIn("Gone", saved)

        # --fast does not touch timings.json at all.
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight, "hooks_checkout", return_value=Path("/hooks")),
            patch.object(preflight, "git", return_value="sha"),
            patch.object(preflight.migration, "LOCAL", Path(directory)),
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch.object(preflight, "run", return_value=True),
            patch.object(sys, "argv", ["preflight.py", "--fast"]),
            patch("builtins.print"),
        ):
            path = Path(directory) / preflight.TIMINGS
            path.parent.mkdir(parents=True)
            path.write_text(json.dumps(timings))
            self.assertEqual(preflight.main(), 0)
            self.assertEqual(json.loads(path.read_text()), timings)

    def test_steps_overlap_up_to_jobs(self) -> None:
        """Two steps each wait for the other: only a run of both at once ends."""
        for jobs, overlaps in ((2, True), (1, False)):
            meeting = threading.Barrier(2, timeout=1)

            def meet(
                *_: object, meeting: threading.Barrier = meeting
            ) -> preflight.Outcome:
                meeting.wait()
                return preflight.Outcome(True, 0.0)

            with (
                tempfile.TemporaryDirectory() as directory,
                patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
                patch.object(preflight, "timed", side_effect=meet),
            ):
                steps = steps_of(("a", "true"), ("b", "true"))
                if overlaps:
                    self.assertEqual(
                        preflight.run_steps(steps, {}, Path(), jobs).failed, []
                    )
                else:
                    with self.assertRaises(threading.BrokenBarrierError):
                        preflight.run_steps(steps, {}, Path(), jobs)

    def test_a_verdict_belongs_to_its_step_not_its_name(self) -> None:
        """Steps that share a name, or start out of order, keep their own result."""
        popen, _ = fake_popen()
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch.object(preflight.subprocess, "Popen", popen),
            patch("builtins.print"),
        ):
            preflight.save_timings({"c": 9.0, "a": 1.0})
            for jobs in (1, 2):
                same = steps_of(("Same", "false"), ("Same", "true"))
                self.assertEqual(
                    preflight.run_steps(same, {}, Path(directory), jobs).failed,
                    ["Same"],
                )
                three = steps_of(("a", "false"), ("b", "true"), ("c", "false"))
                self.assertEqual(
                    preflight.run_steps(three, {}, Path(directory), jobs).failed,
                    ["a", "c"],
                )

    def test_an_interrupt_or_stop_signal_stops_every_running_step(self) -> None:
        """SIGINT or SIGTERM to a parallel run ends it promptly and leaves no
        step running, even steps that ignore SIGINT and have children."""
        for number in (signal.SIGINT, signal.SIGTERM):
            with tempfile.TemporaryDirectory() as directory:
                self.stop_run(Path(directory), number)

    def stop_run(self, root: Path, number: int) -> None:
        step = "trap '' INT; sleep 60 & echo $! > {}; touch {}; wait"
        script = (
            "import sys\nfrom pathlib import Path\n"
            f"sys.path.insert(0, {str(REPO / 'tools')!r})\n"
            "import preflight\n"
            f"root = Path({str(root)!r})\n"
            "preflight.migration.LOCAL = preflight.migration.COMMON_LOCAL = root\n"
            f"step = {step!r}\n"
            "steps = [preflight.Step(n, ['sh', '-c', step.format("
            "root / f'{n}.pid', root / f'{n}.started')]) for n in ('zzq1', 'zzq2')]\n"
            "preflight.workflow_steps = lambda *_: list(steps)\n"
            "sys.argv = ['preflight.py', '--step', 'zzq', '--jobs', '2']\n"
            "sys.exit(preflight.main())\n"
        )
        child = subprocess.Popen(
            [sys.executable, "-c", script],
            cwd=REPO,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        deadline = time.monotonic() + 30
        while not all((root / f"zzq{n}.started").exists() for n in "12"):
            self.assertLess(time.monotonic(), deadline, "steps did not start")
            self.assertIsNone(child.poll(), "preflight exited before its steps")
            time.sleep(0.05)
        started = time.monotonic()
        child.send_signal(number)
        self.assertEqual(child.wait(20), 130)
        self.assertLess(time.monotonic() - started, preflight.STOP_SECONDS + 3)
        for name in "12":
            pid = int((root / f"zzq{name}.pid").read_text())
            with self.assertRaises(ProcessLookupError):
                os.kill(pid, 0)

    def test_a_stop_signal_on_a_workers_thread_ends_the_run(self) -> None:
        """#1357: a signal handler runs on the main thread only, which must wake
        from its wait on the steps to run it. Each wait is covered: on any
        step, on the Rust gate, and on the gate with its chained step."""
        script = (
            "import signal, sys, threading, time\nfrom pathlib import Path\n"
            f"sys.path.insert(0, {str(REPO / 'tools')!r})\n"
            "import preflight\n"
            "root, *names = sys.argv[1:]\n"
            "preflight.migration.LOCAL = preflight.migration.COMMON_LOCAL = Path(root)\n"
            "real = preflight.launch\n"
            "main = threading.main_thread().ident\n"
            "def waiting():\n"
            "    frame, calls = sys._current_frames()[main], []\n"
            "    while frame:\n"
            "        calls.append(frame.f_code.co_name)\n"
            "        frame = frame.f_back\n"
            "    # Submitting a step waits too, for its worker's start.\n"
            "    return calls[0] == 'wait' and 'submit' not in calls\n"
            "def launch(step, env, log):\n"
            "    process = real(step, env, log)\n"
            "    if step.name == names[0]:\n"
            "        while not waiting():\n"
            "            time.sleep(0.01)\n"
            "        print('signalled', flush=True)\n"
            "        signal.pthread_kill(threading.get_ident(), signal.SIGTERM)\n"
            "    return process\n"
            "preflight.launch = launch\n"
            "steps = [preflight.Step(name, ['sleep', '60']) for name in names]\n"
            "preflight.workflow_steps = lambda *_: list(steps)\n"
            "chosen = [part for name in names for part in ('--step', name)]\n"
            "sys.argv = ['preflight.py', *chosen, '--jobs', '2']\n"
            "sys.exit(preflight.main())\n"
        )

        def stopped(names: tuple[str, ...]) -> subprocess.CompletedProcess[str]:
            with tempfile.TemporaryDirectory() as directory:
                return subprocess.run(
                    [sys.executable, "-c", script, directory, *names],
                    cwd=REPO,
                    capture_output=True,
                    text=True,
                    timeout=30,
                    check=False,
                )

        cases = (
            ("zzq1", "zzq2"),
            (preflight.RUST_CHECKS, "zzq"),
            (preflight.RUST_CHECKS, preflight.FORCE_WARN),
        )
        with ThreadPoolExecutor(len(cases)) as pool:
            futures = {names: pool.submit(stopped, names) for names in cases}
        for names, future in futures.items():
            with self.subTest(names):
                child = future.result()
                self.assertEqual(child.returncode, 130, child.stderr)
                self.assertIn("signalled", child.stdout)

    def test_a_stop_during_a_launch_still_stops_that_step(self) -> None:
        """A SIGTERM that arrives after a step's process exists but before
        preflight has registered it, serial and parallel."""
        for jobs in ("1", "2"):
            with tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                script = (
                    "import os, signal, sys, time\nfrom pathlib import Path\n"
                    f"sys.path.insert(0, {str(REPO / 'tools')!r})\n"
                    "import preflight\n"
                    f"root = Path({directory!r})\n"
                    "preflight.migration.LOCAL = root\n"
                    "preflight.migration.COMMON_LOCAL = root\n"
                    "real = preflight.subprocess.Popen\n"
                    "def late(*args, **kwargs):\n"
                    "    process = real(*args, **kwargs)\n"
                    "    if args[0] != ['sleep', '60']:\n"
                    "        return process\n"
                    "    (root / 'pid').write_text(str(process.pid))\n"
                    "    os.kill(os.getpid(), signal.SIGTERM)\n"
                    "    time.sleep(0.5)\n"
                    "    return process\n"
                    "preflight.subprocess.Popen = late\n"
                    "steps = [preflight.Step('zzq', ['sleep', '60'])]\n"
                    "preflight.workflow_steps = lambda *_: list(steps)\n"
                    f"sys.argv = ['preflight.py', '--step', 'zzq', '--jobs', {jobs!r}]\n"
                    "sys.exit(preflight.main())\n"
                )
                child = subprocess.run(
                    [sys.executable, "-c", script],
                    cwd=REPO,
                    capture_output=True,
                    timeout=30,
                    check=False,
                )
                self.assertEqual(child.returncode, 130, child.stderr)
                self.assertIn(b"--> zzq", child.stdout)  # the stop came in the launch
                with self.assertRaises(ProcessLookupError):
                    os.kill(int((root / "pid").read_text()), 0)

    def test_concurrent_timing_saves_keep_every_step(self) -> None:
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
        ):

            def save(prefix: str) -> None:
                for number in range(40):
                    preflight.save_timings({f"{prefix}{number}": 1.0})

            writers = [threading.Thread(target=save, args=(p,)) for p in "xy"]
            for writer in writers:
                writer.start()
            for writer in writers:
                writer.join()
            self.assertEqual(len(preflight.last_timings()), 80)

    def test_full_runs_are_logged_and_subsets_are_not(self) -> None:
        quick = workflow({"name": "Only", "run": "true"})
        popen, _ = fake_popen()
        with (
            tempfile.TemporaryDirectory() as local,
            tempfile.TemporaryDirectory() as common,
            patch.object(preflight, "hooks_checkout", return_value=Path("/hooks")),
            patch.object(preflight, "git", return_value="sha"),
            patch.object(preflight, "uncommitted", return_value=""),
            patch.object(preflight, "stamp", return_value="stamp: test"),
            patch.object(preflight.yaml, "safe_load", return_value=quick),
            patch.object(preflight.migration, "LOCAL", Path(local)),
            patch.object(preflight.migration, "COMMON_LOCAL", Path(common)),
            patch.object(preflight.subprocess, "Popen", popen),
            patch("builtins.print"),
        ):
            # Serial first: it saves no timings, so only record_run makes the folder.
            for argv in (["--jobs", "1"], [], ["--step", "Only"]):
                with patch.object(sys, "argv", ["preflight.py", *argv]):
                    self.assertEqual(preflight.main(), 0)
            runs, unreadable = preflight.read_runs(Path(common) / preflight.RUNS)
        self.assertEqual([run["jobs"] for run in runs], [1, preflight.JOBS])
        self.assertEqual(unreadable, 0)
        for run in runs:
            self.assertGreaterEqual(run["cpu_seconds"], 0)
            self.assertGreaterEqual(run["load"], 0)

    def test_a_step_records_the_cpu_seconds_of_its_descendants(self) -> None:
        spin = "import time\nwhile time.process_time() < 0.5: pass"
        nested = (
            f"import subprocess, sys; subprocess.run([sys.executable, '-c', {spin!r}])"
        )
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.dict(preflight.STEP_CPU, clear=True),
            patch("builtins.print"),
        ):
            step = preflight.Step("Spin", [sys.executable, "-c", nested])
            self.assertTrue(preflight.run(step, {}, Path(directory) / "log"))
            self.assertGreaterEqual(preflight.STEP_CPU["Spin"], 0.45)

    def test_a_line_without_the_cpu_fields_still_reads(self) -> None:
        older = {
            "at": "2026-12-22T08:00:00Z",
            "head": "a",
            "jobs": 4,
            "seconds": 300,
            "failed": [],
            "waited": 0,
            "keep_going": False,
        }
        newer = older | {"cpu_seconds": 900, "probe_cpu_seconds": 40, "load": 3.5}
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "runs.jsonl"
            broken = newer | {"load": "high"}
            log.write_text(
                "".join(json.dumps(line) + "\n" for line in (older, newer, broken))
            )
            self.assertEqual(preflight.read_runs(log), ([older, newer], 1))

    def test_runs_are_counted_since_a_utc_time(self) -> None:
        rows = [
            ("2026-11-25T08:00:00Z", "a", 900, []),
            ("2026-11-25T11:00:00Z", "a", 200, []),
            ("2026-11-25T12:00:00Z", "a", 100, ["Gate"]),
            ("2026-11-25T13:00:00Z", "b", 480, []),
        ]
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch("builtins.print") as printed,
        ):
            log = Path(directory) / preflight.RUNS
            log.parent.mkdir()
            log.write_bytes(
                "".join(
                    json.dumps(
                        {"at": a, "head": h, "jobs": 4, "seconds": s, "failed": f}
                    )
                    + "\n"
                    for a, h, s, f in rows
                ).encode()
                + b'{"at": "2026-11-25T11:30:00Z", "seconds": 5}\n'
                + b"\xff\xfe not a run\n"
                + b'{"at": "2026-11-25T14:00'
            )
            # A run appended after a truncated line still counts.
            stamped = "2026-11-25T15:00:00Z"
            with patch.object(preflight.time, "strftime", return_value=stamped):
                preflight.record_run("c", 4, 300.0, [])
            self.assertEqual(preflight.report_runs("2026-11-25 10:00:00"), 0)
            self.assertEqual(preflight.report_runs("2999-01-01"), 0)
            self.assertEqual(preflight.report_runs("yesterday"), 2)
        lines = [str(call.args[0]) for call in printed.call_args_list]
        self.assertEqual(
            lines[:4],
            [
                "skipped 3 unreadable lines in preflight/runs.jsonl",
                "4 full runs since 2026-11-25 10:00:00 on 3 heads, 1 failed "
                "(0 with --keep-going); median 250s, longest 480s, 18 minutes in all, "
                "0 minutes waited for a build slot",
                "skipped 3 unreadable lines in preflight/runs.jsonl",
                "no full runs since 2999-01-01",
            ],
        )

    def test_the_longest_step_of_the_last_run_starts_first(self) -> None:
        started: list[str] = []
        steps = [preflight.Step(name, [name]) for name in ("a", "b", "c", "d")]

        def record(step: preflight.Step, *_: object) -> preflight.Outcome:
            started.append(step.name)
            return preflight.Outcome(True, 1.0)

        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch.object(preflight, "timed", side_effect=record),
        ):
            preflight.save_timings({"a": 1.0, "b": 30.0, "c": 2.0})
            verdicts = preflight.run_steps(steps, {}, Path(directory), 1)
        # d has no time, so it may be the longest; then b, c and a.
        self.assertEqual(started, ["d", "b", "c", "a"])
        self.assertEqual(verdicts, ([], []))

    def stopping_run(
        self, root: Path, sibling: list[str], jobs: int, keep_going: bool = False
    ) -> tuple[preflight.Verdicts, float, dict[str, float], str]:
        """Steps "Sibling", the Rust checks and "Queued", with recorded times
        that queue Queued last. The Rust checks fail once Sibling has written
        the marker given as its last argument, within 30 s. Returns the
        verdicts, the seconds taken, the saved timings and the printed lines."""
        marker = root / "sibling started"
        wait = 'i=0; until [ -e "$1" ]; do i=$((i+1)); [ $i -gt 600 ] && exit 2; '
        rust = [*preflight.SHELL, wait + "sleep 0.05; done; exit 1", "sh", str(marker)]
        steps = [
            preflight.Step("Sibling", [*sibling, str(marker)]),
            preflight.Step(preflight.RUST_CHECKS, rust if jobs == 2 else ["false"]),
            preflight.Step("Queued", ["touch", str(root / "queued ran")]),
        ]
        with (
            patch.object(preflight.migration, "COMMON_LOCAL", root),
            patch("builtins.print") as printed,
        ):
            preflight.save_timings({"Sibling": 90.0, "Queued": 5.0})
            began = time.monotonic()
            verdicts = preflight.run_steps(steps, {}, root, jobs, keep_going)
            took = time.monotonic() - began
            saved = preflight.last_timings()
        if jobs == 2:
            self.assertTrue(marker.exists(), "the Rust checks did not see Sibling")
        lines = "\n".join(str(call.args[0]) for call in printed.call_args_list)
        return verdicts, took, saved, lines

    def test_a_rust_failure_stops_running_steps_and_starts_no_queued_one(
        self,
    ) -> None:
        """The stopped steps keep their last times, and no queued step starts,
        serially or in parallel; --keep-going runs them all."""
        rust = preflight.RUST_CHECKS
        slow = [*preflight.SHELL, 'touch "$1"; sleep 60', "sh"]
        for jobs in (1, 2):
            with tempfile.TemporaryDirectory(prefix="pre flight ") as directory:
                root = Path(directory)
                verdicts, took, saved, lines = self.stopping_run(root, slow, jobs)
                self.assertEqual(verdicts, ([rust], ["Sibling", "Queued"]))
                self.assertFalse((root / "queued ran").exists())
                self.assertFalse((root / "03.log").exists())  # no log, no start
                self.assertLess(took, preflight.STOP_SECONDS + 5)
                self.assertEqual((saved["Sibling"], saved["Queued"]), (90.0, 5.0))
                self.assertIn(rust, saved)
                self.assertNotIn("--> Queued", lines)
        with tempfile.TemporaryDirectory(prefix="pre flight ") as directory:
            root = Path(directory)
            quick = [*preflight.SHELL, 'touch "$1"', "sh"]
            verdicts, _, saved, _ = self.stopping_run(root, quick, 2, keep_going=True)
            self.assertEqual(verdicts, ([rust], []))
            self.assertTrue((root / "queued ran").exists())
            self.assertLess(saved["Sibling"], 90.0)

    def test_a_step_that_passes_while_the_run_stops_counts_as_passed(self) -> None:
        """Its printed result, its verdict and its saved time agree."""
        finisher = [*preflight.SHELL, "trap '' TERM; touch \"$1\"; sleep 1", "sh"]
        with tempfile.TemporaryDirectory(prefix="pre flight ") as directory:
            verdicts, _, saved, lines = self.stopping_run(Path(directory), finisher, 2)
        self.assertEqual(verdicts, ([preflight.RUST_CHECKS], ["Queued"]))
        self.assertRegex(lines, r"\npass \d+s Sibling")
        self.assertNotIn("stopped 0s Sibling", lines)
        self.assertLess(saved["Sibling"], 90.0)

    def test_a_stop_ends_processes_a_step_started_in_their_own_session(
        self,
    ) -> None:
        detach = (
            "import subprocess, sys\n"
            "child = subprocess.Popen(['sleep', '60'], start_new_session=True)\n"
            "open(sys.argv[1], 'w').write(str(child.pid))\n"
            "child.wait()\n"
        )
        with tempfile.TemporaryDirectory(prefix="pre flight ") as directory:
            root = Path(directory)
            sibling = [sys.executable, "-c", detach]
            verdicts, _, _, _ = self.stopping_run(root, sibling, 2)
            pid = int((root / "sibling started").read_text())
        self.assertEqual(verdicts.stopped, ["Sibling", "Queued"])
        deadline = time.monotonic() + 5
        while Path(f"/proc/{pid}").exists() and "Z" not in self.state(pid):
            self.assertLess(time.monotonic(), deadline, "the detached sleep survived")
            time.sleep(0.05)

    def test_a_stop_ends_a_process_started_in_its_own_session_while_stopping(
        self,
    ) -> None:
        """A step that starts a detached process when terminated."""
        detach = (
            "import signal, subprocess, sys, time\n"
            "def detach(*_):\n"
            "    child = subprocess.Popen(['sleep', '60'], start_new_session=True)\n"
            "    open(sys.argv[1] + ' pid', 'w').write(str(child.pid))\n"
            "    sys.exit(1)\n"
            "signal.signal(signal.SIGTERM, detach)\n"
            "open(sys.argv[1], 'w').close()\n"
            "time.sleep(60)\n"
        )
        with tempfile.TemporaryDirectory(prefix="pre flight ") as directory:
            root = Path(directory)
            sibling = [sys.executable, "-c", detach]
            verdicts, _, _, _ = self.stopping_run(root, sibling, 2)
            pid = int((root / "sibling started pid").read_text())
        self.assertEqual(verdicts.stopped, ["Sibling", "Queued"])
        self.assertFalse(Path(f"/proc/{pid}").exists(), "the detached sleep survived")

    def test_a_step_that_failed_before_the_rust_checks_keeps_its_failure(
        self,
    ) -> None:
        failing = [*preflight.SHELL, "exit 23", "sh"]
        with tempfile.TemporaryDirectory(prefix="pre flight ") as directory:
            marker = Path(directory) / "sibling started"
            timed = preflight.timed

            def marked(
                step: preflight.Step, env: dict[str, str], log: Path, gate: bool
            ) -> preflight.Outcome:
                # The Rust checks fail only once Sibling's failure is collected:
                # a marker from the step itself can beat its exit (#1604).
                outcome = timed(step, env, log, gate)
                if step.name == "Sibling":
                    marker.touch()
                return outcome

            with patch.object(preflight, "timed", marked):
                verdicts, _, saved, lines = self.stopping_run(
                    Path(directory), failing, 2
                )
        # Sibling's worker takes Queued before the Rust checks fail.
        self.assertEqual(verdicts.failed, ["Sibling", preflight.RUST_CHECKS])
        self.assertNotIn("Sibling", verdicts.stopped)
        self.assertIn("exit 23", lines)
        self.assertLess(saved["Sibling"], 90.0)

    @staticmethod
    def state(pid: int) -> str:
        try:
            return Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0]
        except (OSError, IndexError):
            return "Z"

    def test_a_stopped_run_lists_the_stopped_steps_and_records_no_stamp(
        self,
    ) -> None:
        rust = preflight.RUST_CHECKS
        quick = workflow(
            {"name": rust, "run": "false"}, {"name": "Second", "run": "true"}
        )
        # The commit checker and the Rust checks run; the other three only
        # with --keep-going.
        for extra, commands_run in (([], 2), (["--keep-going"], 5)):
            popen, commands = fake_popen()
            with (
                tempfile.TemporaryDirectory() as directory,
                patch.object(preflight, "hooks_checkout", return_value=Path("/hooks")),
                patch.object(preflight, "git", return_value="sha"),
                patch.object(preflight, "stamp") as stamp,
                patch.object(preflight.yaml, "safe_load", return_value=quick),
                patch.object(preflight.migration, "LOCAL", Path(directory)),
                patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
                patch.object(preflight.subprocess, "Popen", popen),
                patch.object(sys, "argv", ["preflight.py", "--jobs", "1", *extra]),
                patch("builtins.print") as printed,
            ):
                self.assertEqual(preflight.main(), 1)
                runs, _ = preflight.read_runs(Path(directory) / preflight.RUNS)
            stamp.assert_not_called()
            self.assertEqual(len(commands), commands_run)
            self.assertEqual([run["failed"] for run in runs], [[rust]])
            lines = "\n".join(str(call.args[0]) for call in printed.call_args_list)
            if extra:
                self.assertNotIn("stopped", lines)
            else:
                self.assertIn("1/5 passed in", lines)
                self.assertIn("stopped: Second\n", lines)
                self.assertIn(f"stopped: {preflight.PLATFORMS}", lines)
                self.assertIn(f"stopped: {preflight.PROBES}", lines)

    def test_the_rust_checks_are_a_step_of_quick(self) -> None:
        quick = preflight.yaml.safe_load(preflight.WORKFLOW.read_text())
        names = [step.name for step in preflight.workflow_steps(quick, "base")]
        self.assertIn(preflight.RUST_CHECKS, names)

    def test_every_step_runs_and_any_failure_fails(self) -> None:
        quick = workflow(
            {"name": "First", "run": "false"}, {"name": "Second", "run": "true"}
        )
        popen, commands = fake_popen()
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight, "hooks_checkout", return_value=Path("/hooks")),
            patch.object(preflight, "git", return_value="sha"),
            patch.object(preflight.yaml, "safe_load", return_value=quick),
            patch.object(preflight.migration, "LOCAL", Path(directory)),
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch.object(preflight.subprocess, "Popen", popen),
            patch.object(sys, "argv", ["preflight.py"]),
            patch("builtins.print"),
        ):
            self.assertEqual(preflight.main(), 1)
            self.assertEqual(len(commands), 5)
            self.assertIn(["sh", "/hooks/hooks/check-commits.sh", "sha..sha"], commands)
            self.assertEqual(
                sorted(command[-1] for command in commands),
                ["false", "sha", "sha", "sha..sha", "true"],
            )
            self.assertIn(
                ["python3", "tools/compile-check.py", "--base", "sha"], commands
            )
            self.assertIn(
                ["python3", "tools/platform-clippy.py", "--base", "sha"], commands
            )

    def test_a_stale_build_refuses_the_run_before_any_step(self) -> None:
        quick = workflow({"name": "Only", "run": "true"})
        popen, commands = fake_popen()
        stale = Mock(return_value="build-rust predates the base merge abc")
        for argv, refused in (
            (["preflight.py"], True),
            (["preflight.py", "--step", "probes"], True),
            (["preflight.py", "--stale-build"], False),
            (["preflight.py", "--step", "only"], False),
        ):
            commands.clear()
            stale.reset_mock()
            with (
                self.subTest(argv=argv),
                tempfile.TemporaryDirectory() as directory,
                patch.object(preflight, "hooks_checkout", return_value=Path("/h")),
                patch.object(preflight, "git", return_value="sha"),
                patch.object(preflight, "stale", stale),
                patch.object(preflight.yaml, "safe_load", return_value=quick),
                patch.object(preflight.migration, "LOCAL", Path(directory)),
                patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
                patch.object(preflight.subprocess, "Popen", popen),
                patch.object(sys, "argv", argv),
                patch("builtins.print") as printed,
            ):
                self.assertEqual(preflight.main(), int(refused))
                self.assertEqual(not commands, refused)
                self.assertEqual(
                    stale.called, "--stale-build" not in argv and argv[-1] != "only"
                )
                if refused:
                    self.assertIn("refused before any step", printed.call_args.args[0])
                    self.assertFalse(
                        (Path(directory) / preflight.RUNS).exists(),
                        "a refusal is no run",
                    )

    def test_selected_steps_skip_the_commit_checker(self) -> None:
        quick = workflow({"name": "Only", "run": "true"})
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight, "hooks_checkout") as hooks,
            patch.object(preflight, "git", return_value="sha"),
            patch.object(preflight.yaml, "safe_load", return_value=quick),
            patch.object(preflight.migration, "LOCAL", Path(directory)),
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch.object(sys, "argv", ["preflight.py", "--step", "only"]),
            patch("builtins.print"),
        ):
            self.assertEqual(preflight.main(), 0)
            hooks.assert_not_called()

    def test_changed_tracked_files_warn_at_start_and_in_summary(self) -> None:
        quick = workflow({"name": "Only", "run": "true"})
        changed = " M tools/preflight.py"
        for statuses, warnings in (
            (["", ""], 0),
            ([changed, changed], 2),
            (["", changed], 1),
        ):

            def git(
                _repo: Path, *arguments: str, statuses: list[str] = statuses
            ) -> str:
                return statuses.pop(0) if arguments[0] == "status" else "sha"

            with (
                tempfile.TemporaryDirectory() as directory,
                patch.object(preflight, "git", side_effect=git),
                patch.object(preflight.yaml, "safe_load", return_value=quick),
                patch.object(preflight.migration, "LOCAL", Path(directory)),
                patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
                patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
                patch.object(sys, "argv", ["preflight.py", "--step", "only"]),
                patch("builtins.print") as printed,
            ):
                self.assertEqual(preflight.main(), 0)
                lines = [str(call.args[0]) for call in printed.call_args_list]
                self.assertEqual(
                    sum("not the commit CI tests" in line for line in lines), warnings
                )
                if warnings:
                    self.assertIn("not the commit CI tests", lines[-1])

    def test_supplied_checker_must_match_pin_and_be_clean(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with patch.object(preflight.migration, "COMMON_LOCAL", root):
                with patch.object(preflight, "git", side_effect=["bad revision"]):
                    with self.assertRaisesRegex(ValueError, "pinned revision"):
                        preflight.hooks_checkout(root)
                with patch.object(
                    preflight,
                    "git",
                    side_effect=[preflight.HOOKS_REVISION, " M hooks/check-diff.py"],
                ):
                    with self.assertRaisesRegex(ValueError, "dirty"):
                        preflight.hooks_checkout(root)


# A loaded compile check's scratch tree and lock, apart from the worktree's:
# a test that reached the real lock waited out preflight's own probe step, which
# holds it, and so held the Python tests step for that step's length (#1170).
SCRATCH = Path(tempfile.mkdtemp(prefix="test-preflight-"))
atexit.register(shutil.rmtree, SCRATCH, ignore_errors=True)


def tool(name: str) -> ModuleType:
    """Import a hyphenated tool script; a compile check's tree is scratch."""
    spec = importlib.util.spec_from_file_location(
        name.replace("-", "_"), REPO / f"tools/{name}.py"
    )
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    if name == "compile-check":
        vars(module)["OUT"] = Path(tempfile.mkdtemp(dir=SCRATCH)) / "compile-check"
    return module


def commit(repo: Path, title: str, files: dict[str, str]) -> str:
    for name, text in files.items():
        (repo / name).parent.mkdir(parents=True, exist_ok=True)
        (repo / name).write_text(text)
    subprocess.run(["git", "add", "-A"], cwd=repo, check=True)
    subprocess.run(["git", "commit", "-qm", title], cwd=repo, check=True)
    return preflight_stamp.git("rev-parse", "HEAD")


@contextmanager
def scratch_repo() -> Generator[Path]:
    """A repository whose base commit origin/rust-migration names; ROOT points at it."""
    with tempfile.TemporaryDirectory() as directory:
        repo = Path(directory)
        identity = {
            "GIT_AUTHOR_NAME": "Seed",
            "GIT_AUTHOR_EMAIL": "seed@example.invalid",
            "GIT_COMMITTER_NAME": "Seed",
            "GIT_COMMITTER_EMAIL": "seed@example.invalid",
        }
        subprocess.run(["git", "init", "-q", "-b", "work", str(repo)], check=True)
        (repo / ".git/info/exclude").write_text(".local/\n")
        with (
            patch.dict(os.environ, identity),
            patch.object(preflight_stamp, "ROOT", repo),
            patch.object(preflight.migration, "ROOT", repo),
        ):
            base = commit(repo, "Add: Base", {"src/a.cpp": "int a;\n"})
            preflight_stamp.git(
                "update-ref", "refs/remotes/origin/rust-migration", base
            )
            yield repo


def seeded_push(repo: Path) -> str:
    """One commit carrying each fast-tier failure #920 names."""
    toolchain = (REPO / "rust-toolchain.toml").read_text()
    return commit(
        repo,
        "Merge: Seeded failures",
        {
            "rust-toolchain.toml": toolchain,
            # The empty table stops Cargo from looking for a workspace above it (#1528).
            "Cargo.toml": '[workspace]\n[package]\nname = "seed"\nversion = "0.1.0"\n',
            "src/lib.rs": "pub fn f( ) {}\n",
            "tools/seed.py": "import os\nx=1\n",
            "rust/oracle.txt": "row \n",
        },
    )


# Imports preflight with its shared folder at argv[1], takes the run's build
# slot, launches one step that sleeps and prints the step's pid and the slot,
# then waits to be killed.
KILLED_PREFLIGHT = """
import sys, time
from pathlib import Path
from types import SimpleNamespace
import preflight
preflight.migration.COMMON_LOCAL = Path(sys.argv[1])
options = SimpleNamespace(step=None)
with preflight.slot(options, []):
    step = preflight.Step("sleeps", [sys.executable, "-c", "import time; time.sleep(120)"])
    process = preflight.launch(step, dict(preflight.os.environ), Path(sys.argv[1]) / "step.log")
    print(process.pid, preflight.os.environ["OPENTTD_BUILD_SLOT"], flush=True)
    time.sleep(120)
"""


@unittest.skipUnless(os.name == "posix", "POSIX cross-process locks")
class SlotTests(unittest.TestCase):
    """The build slot a run takes (#1178), with the outer run's slot, when a
    preflight runs these tests, cleared."""

    def setUp(self) -> None:
        cleared = {
            key: value
            for key, value in os.environ.items()
            if key != validation_execution.SLOT_VARIABLE
        }
        environment = patch.dict(os.environ, cleared, clear=True)
        environment.start()
        self.addCleanup(environment.stop)
        stale = patch.object(preflight, "stale", return_value="")
        stale.start()
        self.addCleanup(stale.stop)

    @contextmanager
    def preflight_run(
        self, argv: list[str], quick: quick_workflow.Workflow, popen: object = None
    ) -> Generator[Path, None, None]:
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight, "hooks_checkout", return_value=Path("/hooks")),
            patch.object(preflight, "git", return_value="sha"),
            patch.object(preflight, "uncommitted", return_value=""),
            patch.object(preflight, "stamp", return_value="stamp: test"),
            patch.object(preflight.yaml, "safe_load", return_value=quick),
            patch.object(preflight.migration, "LOCAL", Path(directory)),
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch.object(preflight.subprocess, "Popen", popen)
            if popen
            else nullcontext(),
            patch.object(sys, "argv", ["preflight.py", *argv]),
            patch("builtins.print"),
        ):
            yield Path(directory)

    def test_a_full_run_holds_a_slot_for_its_steps_and_a_refusal_none(self) -> None:
        seen: list[tuple[str | None, object]] = []

        class Popen:
            def __init__(self, command: list[str], **options: object) -> None:
                env = cast(dict[str, str], options["env"])
                seen.append(
                    (env.get(validation_execution.SLOT_VARIABLE), options["pass_fds"])
                )
                self.pid, self.returncode = -1, 0

            def wait(self, _timeout: float | None = None) -> int:
                return 0

        quick = workflow({"name": "Only", "run": "true"})
        with self.preflight_run([], quick, Popen) as directory:
            self.assertEqual(preflight.main(), 0)
        self.assertEqual(len(seen), 4)
        # The commit check is one of the FIRST_GATES, which run before the wait.
        self.assertEqual(seen.pop(0), (None, ()))
        for slot, descriptors in seen:
            self.assertEqual(
                Path(cast(str, slot)).parent,
                directory / preflight.migration.BUILD_SLOTS,
            )
            self.assertEqual(len(cast(tuple, descriptors)), 1)
        self.assertNotIn(validation_execution.SLOT_VARIABLE, os.environ)
        self.assertEqual(validation_execution.HELD_SLOTS, ())
        taken = Mock(side_effect=AssertionError("slot taken before the refusal"))
        with (
            self.preflight_run([], quick, Popen),
            patch.object(preflight, "stale", return_value="build-rust is stale"),
            patch.object(preflight.migration, "build_slot", taken),
        ):
            self.assertEqual(preflight.main(), 1)

    def test_a_steps_child_takes_no_slot_while_both_are_held(self) -> None:
        child = (
            "from validation_execution import build_slot; import sys; "
            "\nwith build_slot(sys.argv[1], label='child', heartbeat=.05) as slot: "
            "print('child slot', slot)"
        )
        with tempfile.TemporaryDirectory() as directory:
            slots = Path(directory) / "slots"
            command = f"cd tools && timeout 30 {sys.executable} -c {shlex.quote(child)} {slots}"
            quick = workflow({"name": "Child", "run": command})
            with (
                self.preflight_run(["--step", "Child"], quick) as common,
                patch.object(preflight.migration, "BUILD_SLOTS", str(slots)),
                validation_execution.build_slot(slots, label="other run"),
            ):
                os.environ.pop(validation_execution.SLOT_VARIABLE)
                code = preflight.main()
                log = next(common.glob("preflight/2*/01.log")).read_text()
                self.assertEqual(code, 0, log)
            self.assertIn("child slot None", log)
            self.assertNotIn("waiting", log)
        self.assertNotIn(validation_execution.SLOT_VARIABLE, os.environ)

    def test_a_step_keeps_the_slot_after_its_preflight_is_killed(self) -> None:
        import fcntl

        with tempfile.TemporaryDirectory() as directory:
            driver = subprocess.Popen(
                [sys.executable, "-c", KILLED_PREFLIGHT, directory],
                cwd=REPO / "tools",
                env=dict(os.environ),
                stdout=subprocess.PIPE,
                text=True,
            )
            with driver:
                output = cast(io.TextIOBase, driver.stdout)
                line = output.readline()
                while line.startswith("-->"):  # the step's start line
                    line = output.readline()
                pid, slot = line.split()
                step = int(pid)
                try:
                    driver.kill()
                    driver.wait()
                    with open(slot, "a+b") as handle:
                        with self.assertRaises(BlockingIOError):
                            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
                        os.kill(step, signal.SIGKILL)
                        deadline = time.monotonic() + 30
                        while True:
                            try:
                                fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
                                break
                            except BlockingIOError:
                                self.assertLess(time.monotonic(), deadline)
                                time.sleep(0.05)
                finally:
                    with contextlib.suppress(ProcessLookupError):
                        os.kill(step, signal.SIGKILL)

    def test_a_runs_wait_is_logged_and_left_out_of_its_seconds(self) -> None:
        clock = [1000.0]

        @contextmanager
        def slot(
            _label: str, **_place: object
        ) -> Generator[validation_execution.Slot, None, None]:
            clock[0] += 420  # the run waits seven minutes for its slot
            yield validation_execution.Slot(420, -1)

        popen, _ = fake_popen()
        quick = workflow({"name": "Only", "run": "true"})
        with (
            self.preflight_run(["--jobs", "1"], quick, popen) as directory,
            patch.object(preflight.migration, "build_slot", slot),
            patch.object(preflight.time, "monotonic", lambda: clock[0]),
        ):
            self.assertEqual(preflight.main(), 0)
            (run,), _ = preflight.read_runs(directory / preflight.RUNS)
        self.assertEqual((run["waited"], run["seconds"]), (420, 0))

    def test_which_step_runs_take_a_slot(self) -> None:
        def needs(argv_steps: list[str] | None, names: list[str]) -> bool:
            options = argparse.Namespace(step=argv_steps)
            return preflight.needs_slot(options, steps_of(*[(n, "x") for n in names]))

        recorded = {
            "Gate": 3.0,
            "Lint": 40.0,
            "Tests": 30.0,
            preflight.RUST_CHECKS: 12.0,
            preflight.PROBES: 20.0,
            preflight.PLATFORMS: 4.0,
        }
        with patch.object(preflight, "last_timings", return_value=recorded):
            self.assertTrue(needs(None, ["Gate"]), "a full run")
            self.assertFalse(needs(["gate"], ["Gate"]))
            self.assertFalse(needs(["gate", "lint"], ["Gate", "Lint"]))
            self.assertTrue(needs(["lint", "tests"], ["Lint", "Tests"]), "70 s")
            self.assertTrue(needs(["new"], ["Gate", "New"]), "unrecorded")
            # A failed attempt recorded these under 60 s; they build regardless.
            self.assertTrue(needs(["rust"], [preflight.RUST_CHECKS]))
            self.assertTrue(needs(["probes"], [preflight.PROBES]))
            self.assertTrue(needs(["clippy for"], [preflight.PLATFORMS]))

    def test_the_wait_is_recorded_and_an_older_line_reads_as_none(self) -> None:
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch("builtins.print") as printed,
        ):
            log = Path(directory) / preflight.RUNS
            log.parent.mkdir()
            older = {"at": "2026-12-10T08:00:00Z", "head": "a", "jobs": 4}
            log.write_text(json.dumps(older | {"seconds": 300, "failed": []}) + "\n")
            with patch.object(
                preflight.time, "strftime", return_value="2026-12-10T09:00:00Z"
            ):
                preflight.record_run("b", 4, 400.0, [], waited=240)
            runs, unreadable = preflight.read_runs(log)
            self.assertEqual(preflight.report_runs("2026-12-10"), 0)
        self.assertEqual(unreadable, 0)
        self.assertEqual([run["waited"] for run in runs], [0, 240])
        self.assertEqual(
            printed.call_args.args[0],
            "2 full runs since 2026-12-10 on 2 heads, 0 failed "
            "(0 with --keep-going); median 350s, "
            "longest 400s, 12 minutes in all, 4 minutes waited for a build slot",
        )


class StampTests(unittest.TestCase):
    def test_built_docs_match_cmake_and_the_workflows(self) -> None:
        root = REPO
        sources = [root / "CMakeLists.txt", *sorted((root / "cmake").glob("*.cmake"))]
        built = {
            match
            for path in sources
            for match in re.findall(
                r"\$\{CMAKE_SOURCE_DIR\}/docs/([^\s\"@)]+)", path.read_text()
            )
        }
        # Doxygen's docs target takes each `@image` a source names from IMAGE_PATH.
        self.assertIn(
            "IMAGE_PATH             = ./docs/\n", (root / "Doxyfile.in").read_text()
        )
        images = subprocess.run(
            [
                "git",
                "grep",
                "-h",
                "-o",
                "-I",
                "-E",
                r"[@\\]image[[:space:]]+.*",
                "--",
                "src",
            ],
            cwd=root,
            text=True,
            capture_output=True,
        )
        # Git ends with 1 when no source names an image.
        self.assertIn(images.returncode, (0, 1), images.stderr)
        named = {line.split()[2].strip('"') for line in images.stdout.splitlines()}
        for name in named:
            self.assertTrue((root / "docs" / name).is_file(), name)
        self.assertEqual(set(preflight_stamp.BUILT_DOCS), built | named)
        plan = (root / ".github/workflows/ci-request.yml").read_text()
        listed = re.search(r"const builtDocs = \[(.*?)\];", plan, re.S)
        assert listed
        self.assertEqual(
            re.findall(r"'([^']+)'", listed[1]), list(preflight_stamp.BUILT_DOCS)
        )

    def test_a_stamp_covers_its_tree_and_docs_only_differences(self) -> None:
        with scratch_repo() as repo:
            code = commit(repo, "Add: Code", {"tools/x.py": "x = 1\n"})
            preflight_stamp.record("base", code)
            docs = commit(
                repo,
                "Doc: Note",
                {
                    "docs/note.md": "note\n",
                    "AGENTS.md": "a\n",
                    "docs/skills/x/agents/openai.yaml": "interface: {}\n",
                    ".github/PULL_REQUEST_TEMPLATE.md": "## Checks\n",
                    ".github/ISSUE_TEMPLATE/bug.yaml": "name: Bug\n",
                    ".codex/config.toml": 'model = "m"\n',
                    # Git quotes this name in line output; the stamp reads it raw.
                    "docs/skills/caf\u00e9/agents/openai.yaml": "interface: {}\n",
                    # A name that is not UTF-8, as Git and this filesystem allow.
                    os.fsdecode(b"docs/caf\xe9.yaml"): "interface: {}\n",
                },
            )
            self.assertEqual((preflight_stamp.stamp_for(docs) or {}).get("head"), code)
            for name, text in (
                ("docs/fonts.md", "built\n"),
                ("docs/obg_format.txt", "built\n"),
                ("docs/openttd.6", "built\n"),
                ("docs/skills/x/issues.py", "x = 1\n"),
                ("docs/skills/x/run.sh", "true\n"),
                (".github/workflows/x.yml", "on: push\n"),
                (".github/dependabot.yml", "version: 2\n"),
            ):
                with self.subTest(name):
                    read = commit(
                        repo, "Change: Read by a build or check", {name: text}
                    )
                    self.assertIsNone(preflight_stamp.stamp_for(read))
                    subprocess.run(
                        ["git", "reset", "-q", "--hard", docs], cwd=repo, check=True
                    )
            tooling = commit(repo, "Change: Tool", {"tools/x.py": "x = 2\n"})
            self.assertIsNone(preflight_stamp.stamp_for(tooling))

    def test_only_a_complete_clean_run_on_a_protected_base_stamps(self) -> None:
        with scratch_repo() as repo:
            base = preflight_stamp.git("rev-parse", "HEAD")
            head = commit(repo, "Add: Work", {"tools/y.py": "y = 1\n"})
            options = preflight.argparse.Namespace(step=None)
            with patch.object(preflight.migration, "COMMON_LOCAL", repo / ".local"):
                results = preflight.Results(base, head, [preflight.Step("Rust", [])])
                for passed, warning, checked, against, expected in (
                    (False, "", head, base, "not passed at this head: Rust"),
                    (True, "a.py differs", head, base, "no stamp: a.py differs"),
                    (True, "", base, base, "not the checked-out commit"),
                    (True, "", head, head, "is not on origin/rust-migration"),
                    (True, "", head, base, "stamp: recorded"),
                ):
                    with self.subTest(expected=expected):
                        results.update({"Rust": passed}, "1", anew=True)
                        message = preflight.stamp(
                            options, against, checked, warning, results
                        )
                        self.assertIn(expected, message)
            self.assertEqual((preflight_stamp.stamp_for(head) or {}).get("base"), base)

    @contextmanager
    def steps_at(self, repo: Path) -> Generator[Callable[..., str]]:
        """Runs preflight.main on steps Q1 and Q2, the commit checker and the probe
        step, each of which passes unless its name is in `failing`; returns what
        it printed. The names and commands of Q1 and Q2 can be given."""
        (repo / ".git/info/exclude").write_text(".local/\nfail-*\n")
        clock = iter(range(1000))
        check = 'test ! -e "fail-$0"'

        def run(
            *argv: str,
            failing: str = "",
            quick: tuple[str, ...] = ("Q1", "Q2"),
            body: str = "",
        ) -> str:
            for old in repo.glob("fail-*"):
                old.unlink()
            for name in failing.split():
                (repo / f"fail-{name}").write_text("")

            def step(name: str, command: str) -> preflight.Step:
                return preflight.Step(name, ["sh", "-c", check + command, name[:6]])

            listed = [step(name, body) for name in quick]
            with (
                patch.object(preflight, "workflow_steps", lambda *_: list(listed)),
                patch.object(
                    preflight, "commit_step", lambda *_: step(preflight.COMMITS, "")
                ),
                patch.object(preflight, "PROBES", "Probes"),
                patch.object(preflight, "hooks_checkout"),
                patch.object(preflight, "stale", return_value=""),
                patch.object(preflight.migration, "LOCAL", repo / ".local"),
                patch.object(preflight.migration, "COMMON_LOCAL", repo / ".local"),
                patch.object(
                    preflight.time, "strftime", lambda *_: f"run-{next(clock)}"
                ),
                patch.object(sys, "argv", ["preflight.py", "--jobs", "1", *argv]),
                patch("sys.stdout", new_callable=io.StringIO) as out,
            ):
                preflight.main()
            return out.getvalue()

        yield run

    def stamped(self) -> bool:
        return preflight_stamp.stamp_for("HEAD") is not None

    def test_rerunning_the_failed_steps_completes_the_stamp(self) -> None:
        """#1383: 60 of 61 steps had passed when a flaky one cost a full rerun."""
        with scratch_repo() as repo, self.steps_at(repo) as run:
            commit(repo, "Add: Work", OWN_STEPS)
            run(failing="Q1 Q2")
            self.assertIn("no stamp: not passed at this head: Q2", run("--step", "Q1"))
            self.assertFalse(self.stamped())
            text = run("--step", "Q2")
            self.assertTrue(self.stamped())
            self.assertEqual(len(re.findall(r"^from run ", text, re.M)), 3, text)
            self.assertRegex(text, r"(?m)^from run run-\d+: Q2$")

    def test_the_latest_result_of_a_step_counts(self) -> None:
        with scratch_repo() as repo, self.steps_at(repo) as run:
            commit(repo, "Add: Work", OWN_STEPS)
            run(failing="Q1")
            # A rerun that fails names what is missing too.
            self.assertIn(
                "no stamp: not passed at this head: Q1, Q2",
                run("--step", "Q2", failing="Q2"),
            )
            self.assertIn("at this head: Q2", run("--step", "Q1"))
            self.assertFalse(self.stamped())
            # A full run starts anew: nothing before it counts.
            run("--step", "Q2")
            stamps = repo / ".local/preflight/stamps"
            for path in stamps.glob("*.json"):
                path.unlink()
            run(failing="Q2")
            self.assertIn("at this head: Q2", run("--step", "Q1"))

    def test_a_changed_head_base_or_step_list_starts_from_nothing(self) -> None:
        # The probe step's command names the merge base too, so ask directly.
        self.assertNotEqual(
            preflight.Results("base", "head", []).path,
            preflight.Results("other", "head", []).path,
        )

        def head(repo: Path) -> dict[str, Any]:
            commit(repo, "Change: Work", {"tools/z.py": "z = 2\n"})
            return {}

        def base(repo: Path) -> dict[str, Any]:
            preflight_stamp.git(
                "update-ref", "refs/remotes/origin/rust-migration", "HEAD^"
            )
            return {}

        for name, change in (
            ("head", head),
            ("base", base),
            ("steps", lambda _: {"quick": ("Q1", "Q2", "Q3")}),
            ("command", lambda _: {"body": " || false"}),
        ):
            with (
                self.subTest(name),
                scratch_repo() as repo,
                self.steps_at(repo) as run,
            ):
                commit(repo, "Add: Check", OWN_STEPS)
                commit(repo, "Add: Work", {"tools/z.py": "z = 1\n"})
                run(failing="Q1")
                text = run("--step", "Q1", **change(repo))
                self.assertIn("no stamp: not passed at this head: ", text)
                self.assertIn(preflight.COMMITS, text)
                self.assertFalse(self.stamped())

    def test_a_dirty_tree_neither_gives_nor_takes_a_result(self) -> None:
        with scratch_repo() as repo, self.steps_at(repo) as run:
            commit(repo, "Add: Work", OWN_STEPS)
            run(failing="Q1")
            (repo / "src/a.cpp").write_text("int b;\n")
            self.assertIn("tracked files differ", run("--step", "Q1"))
            run("--step", "Q2", failing="Q2")
            preflight_stamp.git("checkout", "-q", "--", "src/a.cpp")
            self.assertIn("at this head: Q1", run("--step", "Q2"))
            run("--step", "Q1")
            self.assertTrue(self.stamped())

    def test_a_file_left_out_of_git_is_named_and_gives_no_stamp(self) -> None:
        with scratch_repo() as repo, self.steps_at(repo) as run:
            commit(repo, "Add: Work", OWN_STEPS)
            forgotten = repo / "tools/forgotten.py"
            forgotten.write_text("x = 1\n")
            text = run()
            self.assertIn("no stamp: 1 files are not in Git: tools/forgotten.py", text)
            self.assertFalse(self.stamped())
            forgotten.unlink()
            self.assertIn("no stamp: not passed at this head", run("--step", "Q1"))
            run()
            self.assertTrue(self.stamped())

    def test_a_run_that_leaves_its_clean_head_gives_no_result(self) -> None:
        """The step dirties the tree or moves HEAD, or --head is another commit."""
        empty = "git -c user.name=t -c user.email=t@t commit -q --allow-empty -m x"
        for name, argv, body in (
            ("dirtied", (), "; echo >> src/a.cpp"),
            ("moved", (), f"; {empty}"),
            ("not checked out", ("--head", "HEAD^"), ""),
        ):
            with (
                self.subTest(name),
                scratch_repo() as repo,
                self.steps_at(repo) as run,
            ):
                commit(repo, "Add: Check", OWN_STEPS)
                head = commit(repo, "Add: Work", {"tools/z.py": "z = 1\n"})
                run(*argv, body=body)
                preflight_stamp.git("reset", "-q", "--hard", head)
                if argv:
                    preflight_stamp.git("checkout", "-q", "HEAD^")
                # Nothing that run passed counts at the head it named.
                text = run("--step", "Probes", body=body)
                self.assertIn("at this head: ", text)
                self.assertIn("Q1", text)

    def test_a_stopped_or_unstarted_step_is_not_passed(self) -> None:
        verdicts = preflight.Verdicts([], ["Q2"])
        with scratch_repo() as repo, self.steps_at(repo) as run:
            commit(repo, "Add: Work", OWN_STEPS)
            with patch.object(preflight, "execute", return_value=verdicts):
                self.assertIn("at this head: Q2", run())
            run()
            for path in (repo / ".local/preflight/stamps").glob("*.json"):
                path.unlink()
            # Interrupted: the steps it was to run have no pass left.
            with patch.object(preflight, "execute", side_effect=KeyboardInterrupt):
                run("--step", "Q2")
            self.assertIn("at this head: Q2", run("--step", "Q1"))
            self.assertFalse(self.stamped())

    def test_a_tree_whose_only_open_item_is_a_pending_suppression_stamps(
        self,
    ) -> None:
        """preflight.main runs Quick's real lint-policy line, with the commit
        checker and compile probes stubbed: a suppression awaiting its
        acceptance passes and the tree stamps; the merge group's event fails it
        and records no stamp (#1013)."""
        for event, code in (("", 0), ("merge_group", 1)):
            with self.subTest(event=event), scratch_repo() as repo:
                head = pending_suppression(repo)
                self.assertEqual(self.preflight(repo, event), code)
                stamped = preflight_stamp.stamp_for(head)
                self.assertEqual(stamped is not None, code == 0)

    def preflight(self, repo: Path, event: str) -> int:
        quick = yaml.safe_load(preflight.WORKFLOW.read_text())
        (entry,) = [
            quick_workflow.Step(**step)
            for step in quick_workflow.steps(quick)
            if "tools/lint-policy.py" in step.get("run", "")
        ]
        entry["run"] = next(
            line for line in entry["run"].splitlines() if "lint-policy.py" in line
        )
        stubs = repo / ".local/stubs"
        stubs.mkdir(parents=True)
        (stubs / "gh").write_text("#!/bin/sh\nexit 1\n")
        (stubs / "gh").chmod(0o755)
        env = {
            key: value
            for key, value in preflight.environment().items()
            if key not in ("GITHUB_EVENT_NAME", "GITHUB_EVENT_PATH")
        }
        env["PATH"] = f"{stubs}{os.pathsep}{env['PATH']}"
        if event:
            env["GITHUB_EVENT_NAME"] = event
        passing = preflight.Step(preflight.COMMITS, ["true"])
        with (
            patch.object(preflight.yaml, "safe_load", return_value=workflow(entry)),
            patch.object(preflight, "hooks_checkout", return_value=Path("/hooks")),
            patch.object(preflight, "commit_step", return_value=passing),
            patch.object(preflight, "environment", return_value=env),
            patch.object(preflight.migration, "LOCAL", repo / ".local"),
            patch.object(preflight.migration, "COMMON_LOCAL", repo / ".local"),
            patch.object(sys, "argv", ["preflight.py"]),
            patch("builtins.print"),
        ):
            return preflight.main()


def pending_suppression(repo: Path) -> str:
    """Commit the gate's modules as the protected base, then a Rust item
    suppression and its unaccepted record as the head."""
    modules = (
        "lint-policy",
        "cleanup_contract",
        "code_lines",
        "result_store",
        "rust_syntax",
        "stacked_base",
        "vcs",
    )
    files = {
        f"tools/{name}.py": (REPO / "tools" / f"{name}.py").read_text()
        for name in modules
    }
    files |= OWN_STEPS
    files["rust/x.rs"] = "pub struct Native;\n"
    files[".gitignore"] = "__pycache__/\n"
    base = commit(repo, "Add: Gate", files)
    preflight_stamp.git("update-ref", "refs/remotes/origin/rust-migration", base)
    site = "rust/x.rs | impl Native | allow non_upper_case_globals"
    record = {
        "kind": "suppression",
        "tool": "rust",
        "site": site,
        "before": 0,
        "after": 1,
        "operation": "Native::N",
        "source_contract": "original spelling",
        "reason": "keep the original's name",
        "retiring_owner": "owner",
        "retirement_condition": "when the API goes",
    }
    return commit(
        repo,
        "Add: Pending suppression",
        {
            "rust/x.rs": "pub struct Native;\n#[allow(non_upper_case_globals)]\n"
            "impl Native { pub const N: u8 = 1; }\n",
            "migration/cleanup-records/work.json": json.dumps([record]),
        },
    )


class BaseTests(unittest.TestCase):
    def test_a_moved_base_is_read_at_the_merge_base(self) -> None:
        with scratch_repo() as repo:
            fork = preflight_stamp.git("rev-parse", "HEAD")
            head = commit(repo, "Add: Work", {"tools/y.py": "y = 1\n"})
            preflight_stamp.git("checkout", "-q", "-b", "base", fork)
            tip = commit(repo, "Add: Later base", {"tools/z.py": "z = 1\n"})
            preflight_stamp.git("checkout", "-q", "work")
            preflight_stamp.git("update-ref", "refs/remotes/origin/rust-migration", tip)
            for given in ("origin/rust-migration", fork):
                with self.subTest(given=given), patch("builtins.print"):
                    options = preflight.argparse.Namespace(base=given, head="HEAD")
                    self.assertEqual(preflight.bases(options), (fork, head))
            run = partial(vcs.git, cwd=repo)
            self.assertEqual(vcs.merge_base(tip, run=run), fork)
            self.assertEqual(vcs.merge_base(fork, run=run), fork)
            preflight_stamp.git("checkout", "-q", "--orphan", "unrelated")
            commit(repo, "Add: Unrelated", {"a.txt": "a\n"})
            with self.assertRaises(SystemExit), patch("sys.stderr"):
                vcs.merge_base(tip, run=run)


def need_commit_checker(case: unittest.TestCase) -> None:
    """Skip the test where the pinned checker cannot be fetched, outside CI only;
    a checkout that is wrong in any other way fails it."""
    try:
        preflight.hooks_checkout()
    except subprocess.CalledProcessError as error:
        if "fetch" not in error.cmd or os.environ.get("CI"):
            raise
        case.skipTest(f"pinned commit checker unavailable: {error}")


class CommitCheckerTests(unittest.TestCase):
    def test_only_a_failed_download_outside_ci_skips_a_test(self) -> None:
        failed = subprocess.CalledProcessError
        for error, ci, expected in (
            (failed(128, ["git", "fetch", "--quiet"]), "", unittest.SkipTest),
            (failed(128, ["git", "fetch", "--quiet"]), "true", failed),
            (failed(1, ["git", "checkout"]), "", failed),
            (ValueError("not at the pinned revision"), "", ValueError),
        ):
            with (
                self.subTest(error=error, ci=ci),
                patch.object(preflight, "hooks_checkout", side_effect=error),
                patch.dict(os.environ, {"CI": ci}),
                self.assertRaises(expected),
            ):
                need_commit_checker(self)


class PushTests(unittest.TestCase):
    def push(self, repo: Path, sha: str, **environ: str) -> str:
        base = preflight.revision(preflight.PROTECTED)
        logs = repo / ".local/push"
        logs.mkdir(parents=True, exist_ok=True)
        with patch.dict(os.environ, environ), patch("builtins.print"):
            env = preflight.environment()
            return git_hooks.check_push("refs/heads/seed", sha, base, env, logs)

    def test_each_seeded_failure_is_refused_and_named(self) -> None:
        need_commit_checker(self)
        with scratch_repo() as repo:
            refusal = self.push(repo, seeded_push(repo), PREFLIGHT_CHECKPOINT="seed")
            # The control fixes each seed, so the tools ran and judged the content.
            clean = {"src/lib.rs": "pub fn f() {}\n", "tools/seed.py": "x = 1\n"}
            subprocess.run(["git", "reset", "-q", "HEAD~"], cwd=repo, check=True)
            (repo / "rust/oracle.txt").write_text("row\n")
            control = self.push(repo, commit(repo, "Add: Control", clean))
        self.assertIn("no preflight stamp", control)
        self.assertIn("fast tier failed", refusal)
        for name in (
            preflight.COMMITS,
            "cargo fmt --check",
            "ruff check",
            "ruff format",
        ):
            self.assertIn(name, refusal)

    def test_stamp_override_and_ready_pr_decide_a_passing_fast_tier(self) -> None:
        passing = [preflight.Step("Fast", ["true"])]
        with (
            scratch_repo() as repo,
            patch.object(git_hooks, "fast_tier", return_value=passing),
            patch.object(preflight_stamp, "common_local", return_value=repo / ".local"),
        ):
            docs = commit(repo, "Doc: Only", {"docs/x.md": "x\n"})
            self.assertEqual(self.push(repo, docs), "")
            code = commit(repo, "Add: Code", {"tools/z.py": "z = 1\n"})
            self.assertIn("no preflight stamp", self.push(repo, code))
            with patch.object(git_hooks, "ready_pr", return_value=920):
                refusal = self.push(repo, code, PREFLIGHT_CHECKPOINT="wip")
                self.assertIn("PR #920 is ready", refusal)
            with patch.object(git_hooks, "ready_pr", return_value=None):
                self.assertEqual(self.push(repo, code, PREFLIGHT_CHECKPOINT="wip"), "")
            (entry,) = (repo / ".local/overrides.log").read_text().splitlines()
            self.assertEqual(json.loads(entry)["reason"], "wip")
            preflight_stamp.record("base", code)
            self.assertEqual(self.push(repo, code), "")

    def test_only_githubs_answer_shows_that_a_branch_has_no_ready_pr(self) -> None:
        ready, draft = ({"number": n, "isDraft": n == 8} for n in (7, 8))
        for answer, number in (([], None), ([draft], None), ([draft, ready], 7)):
            with patch.object(git_hooks.vcs, "gh", return_value=json.dumps(answer)):
                self.assertEqual(git_hooks.ready_pr("work"), number)
        failed = subprocess.CalledProcessError(1, ["gh"], "", "HTTP 502")
        with (
            patch.object(git_hooks.vcs, "gh", side_effect=failed),
            self.assertRaises(subprocess.CalledProcessError),
        ):
            git_hooks.ready_pr("work")

    def hook_push(
        self, repo: Path, sha: str, ref: str, url: str, queue: object
    ) -> tuple[int, str, Mock, Mock]:
        """Run the production pre-push entry with the queue reader patched; queue
        is the BranchQueue it returns or the exception it raises."""
        reader = Mock(side_effect=queue) if isinstance(queue, Exception) else Mock()
        reader.return_value = queue
        fast = Mock(return_value=[preflight.Step("Fast", ["true"])])
        stdin = io.StringIO(f"refs/heads/work {sha} {ref} {git_hooks.ZERO}\n")
        output, errors = io.StringIO(), io.StringIO()
        with (
            patch.object(git_hooks.ci, "branch_queue", reader),
            patch.object(git_hooks, "fast_tier", fast),
            patch.object(preflight.migration, "LOCAL", repo / ".local"),
            patch.object(preflight_stamp, "common_local", return_value=repo / ".local"),
            patch.object(sys, "stdin", stdin),
            contextlib.redirect_stdout(output),
            contextlib.redirect_stderr(errors),
        ):
            code = git_hooks.main(["git_hooks.py", "pre-push", "origin", url])
        return code, output.getvalue() + errors.getvalue(), reader, fast

    def test_a_push_to_the_base_waits_for_an_empty_merge_queue(self) -> None:
        base = "refs/heads/rust-migration"
        url = "https://github.com/owner/name.git"
        queued = git_hooks.ci.BranchQueue(
            (git_hooks.ci.QueueMember(state="QUEUED", position=1, number=1066),), 1
        )
        empty = git_hooks.ci.BranchQueue((), 0)
        with scratch_repo() as repo:
            docs = commit(repo, "Doc: Only", {"docs/x.md": "x\n"})
            code, output, reader, fast = self.hook_push(repo, docs, base, url, queued)
            self.assertEqual(code, 1)
            self.assertIn("#1066 queued at position 1", output)
            self.assertIn("push when the queue is empty", output)
            reader.assert_called_once_with("owner/name", "rust-migration")
            fast.assert_not_called()  # Refused before any fast-tier work.
            code, output, _, fast = self.hook_push(repo, docs, base, url, empty)
            self.assertEqual(code, 0)  # On to the docs-only decision.
            self.assertIn("docs-only change", output)
            fast.assert_called_once()
            work = commit(repo, "Add: Code", {"tools/z.py": "z = 1\n"})
            code, output, _, _ = self.hook_push(repo, work, base, url, empty)
            self.assertEqual(code, 1)  # And to the stamp decision.
            self.assertIn("no preflight stamp", output)

    def test_a_push_of_another_ref_reads_no_queue(self) -> None:
        queued = git_hooks.ci.BranchQueue(
            (git_hooks.ci.QueueMember(state="QUEUED", position=1, number=1066),), 1
        )
        with scratch_repo() as repo:
            docs = commit(repo, "Doc: Only", {"docs/x.md": "x\n"})
            code, _, reader, _ = self.hook_push(
                repo, docs, "refs/heads/t3/work", "https://github.com/o/n", queued
            )
        self.assertEqual(code, 0)
        reader.assert_not_called()

    def test_a_queue_larger_than_its_page_is_counted(self) -> None:
        page = tuple(
            git_hooks.ci.QueueMember(state="AWAITING_CHECKS", position=n, number=n)
            for n in range(1, 11)
        )
        with scratch_repo() as repo:
            docs = commit(repo, "Doc: Only", {"docs/x.md": "x\n"})
            code, output, _, _ = self.hook_push(
                repo,
                docs,
                "refs/heads/rust-migration",
                "https://github.com/o/n",
                git_hooks.ci.BranchQueue(page, 12),
            )
        self.assertEqual(code, 1)
        self.assertIn("holds 12 PRs", output)
        self.assertIn("#10 queued awaiting_checks at position 10 and 2 more", output)

    def test_a_failed_queue_read_refuses_the_push(self) -> None:
        with scratch_repo() as repo:
            docs = commit(repo, "Doc: Only", {"docs/x.md": "x\n"})
            for error in (
                git_hooks.ci.QueueUnread("no merge queue reads for o/n"),
                subprocess.CalledProcessError(1, ["gh"], stderr="HTTP 500"),
            ):
                with self.subTest(error=type(error).__name__):
                    code, output, _, fast = self.hook_push(
                        repo,
                        docs,
                        "refs/heads/rust-migration",
                        "git@github.com:o/n.git",
                        error,
                    )
                    self.assertEqual(code, 1)
                    self.assertIn("pre-push check could not run", output)
                    fast.assert_not_called()
                    self.assertIn(str(error), output)

    def test_the_queue_read_is_for_the_push_destination(self) -> None:
        """A clone may fetch from one repository and push to another."""
        empty = git_hooks.ci.BranchQueue((), 0)
        with scratch_repo() as repo:
            subprocess.run(
                ["git", "remote", "add", "origin", "https://github.com/fetch/other"],
                cwd=repo,
                check=True,
            )
            docs = commit(repo, "Doc: Only", {"docs/x.md": "x\n"})
            for url in (
                "https://github.com/push/dest.git",
                "git@github.com:push/dest.git",
                "ssh://git@github.com/push/dest",
                "ssh://git@ssh.github.com:443/push/dest.git",
                "https://GitHub.com/push/dest.git",
                "https://github.com:443/push/dest.git",
                "https://github.com:0443/push/dest",
            ):
                with self.subTest(url=url):
                    _, _, reader, _ = self.hook_push(
                        repo, docs, "refs/heads/rust-migration", url, empty
                    )
                    reader.assert_called_once_with("push/dest", "rust-migration")
            code, _, reader, _ = self.hook_push(
                repo, docs, "refs/heads/rust-migration", str(repo), empty
            )
        self.assertEqual(code, 0)
        reader.assert_not_called()  # A path destination has no merge queue.

    def test_pre_commit_runs_the_pinned_diff_rules_on_staged_files(self) -> None:
        need_commit_checker(self)
        with scratch_repo() as repo:
            for text, code in (("clean\n", 0), ("trailing \n", 1)):
                (repo / "rust/oracle.txt").parent.mkdir(exist_ok=True)
                (repo / "rust/oracle.txt").write_text(text)
                subprocess.run(["git", "add", "-A"], cwd=repo, check=True)
                with self.subTest(text=text), patch("sys.stderr"):
                    self.assertEqual(bool(git_hooks.pre_commit()), bool(code))

    def test_pre_commit_hook_under_gits_variables_in_main_and_linked(self) -> None:
        # #933: git exports GIT_DIR (linked worktree) or an absolute
        # GIT_INDEX_FILE (`commit -a`) to the hook; neither may reach the checker.
        need_commit_checker(self)
        with tempfile.TemporaryDirectory() as directory:
            main, linked, runner = (Path(directory) / name for name in ("m", "l", "r"))
            runner.write_text(
                "import subprocess, sys\nfrom pathlib import Path\n"
                f"sys.path.insert(0, {str(REPO / 'tools')!r})\n"
                "import git_hooks, migration\n"
                "top = subprocess.check_output(['git', 'rev-parse', "
                "'--show-toplevel'], text=True)\n"
                "migration.ROOT = Path(top.strip())\n"
                f"migration.COMMON_LOCAL = Path({str(preflight.migration.COMMON_LOCAL)!r})\n"
                "sys.exit(git_hooks.pre_commit())\n"
            )
            env = {
                key: value
                for key, value in os.environ.items()
                if key not in preflight.REPOSITORY_VARIABLES
            } | {"GIT_AUTHOR_NAME": "Seed", "GIT_AUTHOR_EMAIL": "s@example.invalid"}
            env |= {"GIT_COMMITTER_NAME": "Seed", "GIT_COMMITTER_EMAIL": "s@x.invalid"}

            def git(cwd: Path, *arguments: str) -> CompletedProcess[str]:
                return subprocess.run(
                    ["git", *arguments],
                    cwd=cwd,
                    env=env,
                    capture_output=True,
                    text=True,
                    check=False,
                )

            git(Path(directory), "init", "-q", "-b", "work", str(main))
            (main / "a.cpp").write_text("int a;\n")
            git(main, "add", "a.cpp")
            git(main, "commit", "-qm", "Add: Base")
            git(main, "worktree", "add", "-q", "-b", "side", str(linked))
            hook = main / ".git/hooks/pre-commit"
            hook.write_text(f"#!/bin/sh\nexec {sys.executable} {runner}\n")
            hook.chmod(0o755)
            for checkout in (main, linked):
                for text, refused in (("int a; \n", True), ("int b;\n", False)):
                    (checkout / "a.cpp").write_text(text)
                    result = git(checkout, "commit", "-qam", "Change: A")
                    with self.subTest(checkout=checkout.name, text=text):
                        self.assertNotIn("unavailable", result.stdout + result.stderr)
                        self.assertEqual(result.returncode != 0, refused, result)

    def test_installer_writes_shims_and_keeps_foreign_hooks(self) -> None:
        with tempfile.TemporaryDirectory() as directory, patch("builtins.print"):
            hooks = Path(directory)
            (hooks / "pre-push").write_text("#!/bin/sh\nexit 0\n")
            self.assertEqual(git_hooks.install(hooks, force=False), 1)
            self.assertEqual(git_hooks.install(hooks, force=True), 0)
            self.assertEqual(git_hooks.install(hooks, force=False), 0)
            for hook in git_hooks.HOOKS:
                shim = (hooks / hook).read_text()
                self.assertIn(f'tools/git_hooks.py" {hook}', shim)
                self.assertTrue(os.access(hooks / hook, os.X_OK))


class OracleCaptureTests(unittest.TestCase):
    def test_capture_programs_are_tab_indented_without_trailing_whitespace(
        self,
    ) -> None:
        capture = tool("oracle-capture")
        text = "int f()\n{\n    if (x) {  \n\t    g(); \n  }\n}\n"
        self.assertEqual(
            capture.tabbed(text), "int f()\n{\n\tif (x) {\n\t\tg();\n\t}\n}\n"
        )


@contextmanager
def stale_history(
    check: ModuleType, differ: list[str]
) -> Generator[tuple[Callable[..., None], Path, Path]]:
    """A dated repository: base at 100, work at 200, base moving at 300, work
    checked out at 400; and a configured build linked at 250 (#1170)."""
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        ids = {"GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.invalid"}
        ids |= {"GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.invalid"}

        def at(when: int, *arguments: str) -> None:
            date = f"@{when} +0000"
            env = {"GIT_COMMITTER_DATE": date, "GIT_AUTHOR_DATE": date}
            with patch.dict(os.environ, ids | env):
                vcs.git(*arguments, cwd=root)

        at(100, "init", "-q", "-b", "base")
        at(100, "commit", "-q", "--allow-empty", "-m", "Base")
        at(200, "checkout", "-q", "-b", "work")
        at(200, "commit", "-q", "--allow-empty", "-m", "Work")
        at(300, "checkout", "-q", "base")
        at(300, "commit", "-q", "--allow-empty", "-m", "Base moves")
        at(400, "checkout", "-q", "work")
        build = root / "build-rust"
        build.mkdir()
        for name in ("compile_commands.json", "CMakeCache.txt", "openttd-rust"):
            (build / name).write_text("")
        os.utime(build / "openttd-rust", (250, 250))
        with (
            patch.object(check, "ROOT", root),
            patch.object(check, "BUILD", build),
            patch.object(check, "generated_abi_changed", return_value=differ),
        ):
            yield at, root, build / "openttd-rust"


class CompileCheckTests(unittest.TestCase):
    def test_inputs_select_headers_abi_probes_and_adapters_only(self) -> None:
        check = tool("compile-check")
        for path, selected in (
            ("src/station_base.h", True),
            ("src/rust/abi_ffi.h", True),
            ("tools/generate-abi.py", True),
            ("tools/admin-conversion-comparison.py", True),
            ("tools/migration/admin-conversion-comparison.cpp", True),
            ("tools/simulation/station-resolver-console.hpp", True),
            ("tools/simulation/stations.py", True),
            ("src/station_cmd.cpp", False),
            ("rust/openttd-kernels/src/station.rs", False),
            ("tools/preflight.py", False),
        ):
            with self.subTest(path=path):
                self.assertEqual(bool(check.INPUTS.match(path)), selected)

    def test_definitions_select_game_and_rust_sources_but_not_fork_tests(self) -> None:
        # #1072: #1056 removed a definition that engines-console.cpp declared itself.
        check = tool("compile-check")
        for path, selected in (
            ("src/engine.cpp", True),
            ("src/saveload/company_sl.cpp", True),
            ("rust/openttd-kernels/src/company.rs", True),
            ("src/tests/station.cpp", False),
            ("src/engine_func.h", False),
            ("tools/preflight.py", False),
        ):
            with self.subTest(path=path):
                self.assertEqual(bool(check.DEFINITIONS.match(path)), selected)

    def test_each_adapter_builds_against_both_games_without_compile_only(self) -> None:
        # #1072: #1059's orders console compiled for the candidate only, and
        # failed on CI against the reference's headers.
        check = tool("compile-check")
        modules = [SimpleNamespace(__name__=f"simulation.{n}") for n in ("a", "b")]
        with (
            patch("simulation.registry.adapter_modules", return_value=modules),
            patch("simulation.registry.probe_modules", return_value=[]),
        ):
            listed = check.jobs(False, check.ROLES)
        self.assertEqual(
            [name for name, _ in listed],
            ["adapter a candidate", "adapter a reference"]
            + ["adapter b candidate", "adapter b reference"],
        )
        self.assertEqual(listed[1][1][-2:], ["--role", "reference"])
        with (
            patch("simulation.registry.adapter_modules", return_value=modules[:1]),
            patch("simulation.registry.probe_modules", return_value=[]),
        ):
            compiled = check.jobs(False, check.ROLES, link_reference=False)
        names = [name for name, _ in compiled]
        self.assertEqual(
            names, ["adapter a candidate", "adapter a reference, compile only"]
        )
        self.assertEqual([check.adapter_job(name) for name in names], [True, False])
        seen: dict[str, dict[str, str]] = {}
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(check, "BUILD", Path(directory)),
            patch.object(check, "OUT", Path(directory) / "out"),
            patch.object(check.migration, "REFERENCE_BUILD", Path(directory)),
            patch.object(check, "changed", return_value=["src/engine.cpp"]),
            patch.object(check, "warning_pass", return_value=True),
            patch.object(check, "generated_abi_changed", return_value=[]),
            patch.object(check.shutil, "which", return_value=None),
            patch.object(check, "jobs", return_value=listed),
            patch.object(
                check,
                "run",
                side_effect=lambda name, _c, env: (
                    seen.setdefault(name, env) and (name, 0, Path(directory))
                ),
            ),
            patch("builtins.print"),
        ):
            for name in ("CMakeCache.txt", "compile_commands.json"):
                (Path(directory) / name).write_text("")
            self.assertEqual(check.check("base"), 0)
        self.assertEqual(sorted(seen), sorted(name for name, _ in listed))
        for env in seen.values():
            self.assertNotIn("PROBE_COMPILE_ONLY", env)

    def test_compile_check_scopes_simulation_python_and_reference_links(self) -> None:
        check = tool("compile-check")
        modules = [
            SimpleNamespace(__name__=f"simulation.{n}") for n in ("gui", "towns")
        ]
        probes = [SimpleNamespace(__name__="simulation.clocks")]
        with (
            patch("simulation.registry.adapter_modules", return_value=modules),
            patch("simulation.registry.probe_modules", return_value=probes),
            patch.object(check, "_available_roles", return_value=check.ROLES),
            patch.object(check, "comparisons", return_value=[Path("c.py")]),
        ):
            # Non-adapter pure-Python scenario file skips completely (#1798).
            self.assertIsNone(
                check._planned_jobs(["tools/simulation/newgrf_snowline.py"], [])
            )
            # Adapter-owning Python file alone builds only that adapter.
            gui_only = check._planned_jobs(["tools/simulation/gui.py"], [])
            assert gui_only is not None
            self.assertEqual(
                [name for name, _ in gui_only],
                ["adapter gui candidate", "adapter gui reference"],
            )
            # Port touching src/gui.h + gui.py links only gui reference; other refs compile-only.
            port_gui = check._planned_jobs(["src/gui.h", "tools/simulation/gui.py"], [])
            assert port_gui is not None
            self.assertEqual(
                [name for name, _ in port_gui],
                [
                    "probes clocks",
                    "c",
                    "adapter gui candidate",
                    "adapter gui reference",
                    "adapter towns candidate",
                    "adapter towns reference, compile only",
                ],
            )
            # Shared harness change links every reference adapter.
            shared = check._planned_jobs(["tools/simulation/console_adapter.py"], [])
            assert shared is not None
            self.assertEqual(
                [name for name, _ in shared],
                [
                    "probes clocks",
                    "adapter gui candidate",
                    "adapter gui reference",
                    "adapter towns candidate",
                    "adapter towns reference",
                ],
            )

    def test_each_family_with_scenario_probes_builds_them_linked(self) -> None:
        # #1104: a family's probe compiled only inside its scenario, so
        # #1035, #1087 and #1102 failed on CI after a passing preflight.
        check = tool("compile-check")
        family = SimpleNamespace(__name__="simulation.p")
        with (
            patch("simulation.registry.adapter_modules", return_value=[]),
            patch("simulation.registry.probe_modules", return_value=[family]),
        ):
            listed = check.jobs(False, check.ROLES)
            fresh = check.jobs(False, check.ROLES, fresh_candidate=True)
        self.assertEqual(listed, [("probes p", listed[0][1])])
        self.assertEqual(listed[0][1][-2:], ["--probes", "p"])
        names = [name for name, _ in fresh]
        self.assertEqual(names, ["probes p", "probes p, compile only"])
        self.assertEqual([check.adapter_job(name) for name in names], [True, False])

    def test_a_scenario_probe_that_does_not_compile_fails_the_check(self) -> None:
        # #1102: a removed forward declaration broke a probe's compile; the
        # family's probes() is the compile its scenario runs.
        check = tool("compile-check")
        import probe

        for body, code in (("int main() {}\n", 0), ("Town *t;\n", check.FAILED)):
            with self.subTest(body=body), tempfile.TemporaryDirectory() as d:
                root = Path(d).resolve()
                (root / "probe.cpp").write_text(body)

                def probes(
                    build: Path, folder: Path, env: dict[str, str], root: Path = root
                ) -> None:
                    command = ["c++", str(root / "probe.cpp"), "-o", folder / "p"]
                    probe.compile(command, folder / "build.log", env)

                family = SimpleNamespace(__name__="simulation.fixture", probes=probes)
                with (
                    patch("simulation.registry.probe_modules", return_value=[family]),
                    patch.object(check, "OUT", root / "out"),
                    patch.object(
                        check.migration, "candidate_lock", return_value=nullcontext()
                    ),
                    patch.object(sys, "addaudithook"),
                    patch("sys.stderr", new_callable=io.StringIO) as stderr,
                ):
                    self.assertEqual(check.child(None, None, probes="fixture"), code)
                # The compiler's error reaches the job's log.
                self.assertEqual("Town" in stderr.getvalue(), bool(code))
                # A built probe is deleted unrun; a failed one keeps its log.
                folder = root / "out/probes/linked/fixture"
                self.assertFalse((folder / "p").exists())
                self.assertEqual((folder / "build.log").exists(), bool(code))

    def test_a_compile_only_probe_reads_the_fresh_abi_and_logs_its_error(
        self,
    ) -> None:
        # Review of #1116: environment() put the build's generated ABI back
        # before the fresh one, and a compile-only failure exits through
        # SystemExit, not CalledProcessError. `abi.h` declares Town only in the
        # build's copy; the probe reaches it through CPATH alone.
        child = (
            "import importlib.util, sys\n"
            "from contextlib import nullcontext\n"
            "from pathlib import Path\n"
            "from types import SimpleNamespace\n"
            "import probe, simulation.registry as registry\n"
            "root, script = Path(sys.argv[1]), sys.argv[2]\n"
            "spec = importlib.util.spec_from_file_location('check', script)\n"
            "g = importlib.util.module_from_spec(spec)\n"
            "spec.loader.exec_module(g)\n"
            "g.BUILD, g.OUT = root / 'build-rust', root / 'out'\n"
            "g.migration.CANDIDATE_BUILD = g.BUILD\n"
            "g.migration.candidate_lock = lambda *a, **k: nullcontext()\n"
            "def probes(build, folder, env):\n"
            "    command = ['c++', root / 'probe.cpp', '-o', folder / 'p']\n"
            "    probe.compile(command, folder / 'build.log', env)\n"
            "family = SimpleNamespace(__name__='simulation.fixture', probes=probes)\n"
            "registry.probe_modules = lambda: [family]\n"
            "sys.exit(g.child(None, None, probes='fixture'))\n"
        )
        check = tool("compile-check")
        with tempfile.TemporaryDirectory() as d:
            root = Path(d).resolve()
            stale, fresh = root / "build-rust/generated-abi", root / "fresh"
            # The change deleted abi.h: only the build's stale copy remains.
            stale.mkdir(parents=True)
            fresh.mkdir()
            (stale / "abi.h").write_text("struct Town;\n")
            (root / "probe.cpp").write_text(
                '#include "abi.h"\nTown *t;\nint main() {}\n'
            )
            base = {k: v for k, v in os.environ.items() if k != "PROBE_COMPILE_ONLY"}
            for compile_only, code in (("", 0), (str(fresh), check.FAILED)):
                env = {**base, "CPATH": compile_only or str(stale)}
                if compile_only:
                    env["PROBE_COMPILE_ONLY"] = compile_only
                with self.subTest(compile_only=bool(compile_only)):
                    result = subprocess.run(
                        [sys.executable, "-c", child, str(root), str(check.__file__)],
                        cwd=REPO / "tools",
                        env=env,
                        capture_output=True,
                        text=True,
                    )
                    self.assertEqual(result.returncode, code, result.stderr)
                    self.assertEqual("abi.h" in result.stderr, bool(code))

    def test_each_probe_family_builds_what_its_scenario_compiles(self) -> None:
        # Review of #1116: the compile check's child for each family must
        # request exactly the compiles its scenario makes, recorded at
        # probe.compile, the one compiler boundary both use.
        check = tool("compile-check")
        import probe
        from simulation import clocks, registry

        import migration

        build = REPO / "build-rust"
        scenarios = {
            "clocks": clocks.native_probes,
        }
        families = {m.__name__.rsplit(".", 1)[-1]: m for m in registry.probe_modules()}
        self.assertEqual(sorted(families), sorted(scenarios))

        # Each compile and each first run of a built probe, in order.
        events: list[str] = []

        def ran(argv: list[object], **kwargs: object) -> CompletedProcess[object]:
            # The clock policy cases abort with an assertion report only under
            # assertions; a release build with assertions reports the failed
            # assertion's site and text through `FatalError`.
            policy = argv[1:] in (
                ["duplicate"],
                ["setdate-calendar"],
                ["setdate-economy"],
            )
            build = Path(str(argv[0])).parent.name
            asserted = policy and not build.endswith("-release")
            fatal = policy and build.endswith("-asserting-release")
            code = -signal.SIGABRT if asserted or fatal else 0
            if not policy:
                events.append("run")
            out = "" if kwargs.get("text") else b""
            err = b"Assertion failed" if asserted else out
            if fatal:
                file, expression = clocks.SETDATE_CALENDAR[build.split("-")[0]]
                err = b"Assertion failed at line 1 of %s: %s" % (
                    file.encode(),
                    expression,
                )
            return CompletedProcess([str(a) for a in argv], code, out, err)

        with tempfile.TemporaryDirectory() as d:
            reference = Path(d) / "reference/src"
            (reference / "timer").mkdir(parents=True)
            for clock, start in (
                ("common", "#define M("),
                ("calendar", "TimerGameCalendar::Year TimerGame"),
                ("economy", "TimerGameEconomy::Year TimerGame"),
            ):
                (reference / f"timer/timer_game_{clock}.cpp").write_text(start)
            recorded: dict[tuple[str, str], list[list[str]]] = {}
            for name in scenarios:
                for entry in ("probes", "scenario"):
                    folder = Path(d) / name / entry
                    if entry == "probes":
                        folder = Path(d) / "out/probes/linked" / name
                    else:
                        folder.mkdir(parents=True)
                    calls = recorded.setdefault((name, entry), [])

                    def compiled(
                        command: list[object],
                        _log: object,
                        _env: object = None,
                        folder: Path = folder,
                        calls: list[list[str]] = calls,
                    ) -> None:
                        events.append("compile")
                        calls.append(
                            [str(a).replace(str(folder), "<out>") for a in command]
                        )

                    with (
                        patch.object(probe, "compile", side_effect=compiled),
                        patch.object(probe, "output", side_effect=lambda _n, f: f),
                        patch.object(probe, "compiler", return_value="c++"),
                        patch.object(probe, "target_flags", return_value=[]),
                        patch.object(probe, "rust", return_value=["-DWITH_RUST"]),
                        patch.object(
                            probe,
                            "LABELS",
                            (("reference", reference.parent), ("candidate", REPO)),
                        ),
                        patch.object(
                            probe,
                            "execute",
                            side_effect=lambda *_a, **_k: (
                                events.append("run")
                                or b"CLOCK exception-snapshot-cleanup true"
                            ),
                        ),
                        patch.object(probe, "same"),
                        patch.object(migration, "REFERENCE", reference.parent),
                        patch.object(
                            migration, "rust_archive", return_value=Path("/rust.a")
                        ),
                        patch.object(
                            migration, "rust_test_archive", return_value=Path("/t.a")
                        ),
                        patch.object(subprocess, "run", side_effect=ran),
                        patch.object(check, "BUILD", build),
                        patch.object(check, "OUT", Path(d) / "out"),
                        patch.object(
                            check.migration,
                            "candidate_lock",
                            return_value=nullcontext(),
                        ),
                        patch.object(sys, "addaudithook"),
                        patch.dict(os.environ, {"PROBE_COMPILE_ONLY": ""}),
                    ):
                        os.environ.pop("PROBE_COMPILE_ONLY")
                        events.clear()
                        if entry == "probes":
                            self.assertEqual(check.child(None, None, probes=name), 0)
                            # Preflight runs nothing it builds.
                            self.assertNotIn("run", events)
                        else:
                            scenarios[name](folder, {})
                            # The scenario runs each probe as soon as it is
                            # built, so a later failed compile keeps the
                            # evidence of the runs before it. Each probe runs
                            # one or more compile steps before its run.
                            self.assertEqual(
                                [
                                    event
                                    for i, event in enumerate(events)
                                    if i == 0 or event != events[i - 1]
                                ],
                                ["compile", "run"] * events.count("run"),
                            )
                with self.subTest(family=name):
                    self.assertTrue(recorded[name, "scenario"])
                    self.assertEqual(
                        recorded[name, "probes"], recorded[name, "scenario"]
                    )

    def test_every_harness_source_a_scenario_compiles_is_built_by_the_check(
        self,
    ) -> None:
        # #1104: the check builds a family's C++ through its adapter() or
        # probes(). A harness source compiled anywhere else in a scenario
        # family is compiled first on CI.
        import ast

        from simulation import registry

        harness = {
            path.name
            for folder in ("tools/simulation", "tools/migration")
            for path in (REPO / folder).glob("*.cpp")
        }

        def named(node: ast.AST) -> set[str]:
            return {
                Path(n.value).name
                for n in ast.walk(node)
                if isinstance(n, ast.Constant)
                and isinstance(n.value, str)
                and Path(n.value).name in harness
            }

        unbuilt = []
        for module in registry.scenario_modules():
            tree = ast.parse(Path(str(module.__file__)).read_text())
            constants = {
                target.id: named(node.value)
                for node in tree.body
                if isinstance(node, ast.Assign)
                for target in node.targets
                if isinstance(target, ast.Name)
            }
            functions = {n.name: n for n in tree.body if isinstance(n, ast.FunctionDef)}
            names = {
                name: {n.id for n in ast.walk(f) if isinstance(n, ast.Name)}
                for name, f in functions.items()
            }
            reached: set[str] = set()
            pending = [name for name in ("adapter", "probes") if name in functions]
            while pending:
                name = pending.pop()
                if name not in reached:
                    reached.add(name)
                    pending += sorted(names[name] & functions.keys())
            for name, function in functions.items():
                sources = named(function).union(
                    *(constants.get(n, set()) for n in names[name])
                )
                if sources and name not in reached:
                    unbuilt.append(f"{module.__name__}.{name}: {sorted(sources)}")
        self.assertEqual(unbuilt, [])

    def fixture_build(self, root: Path, defined: bool) -> Path:
        """A one-object game whose ninja link line the adapter reads, and a
        console that calls a definition the game may have removed."""
        build = root / "build-rust"
        (build / "src/script").mkdir(parents=True)
        body = "void Removed() {}\n" if defined else ""
        (build / "src/game.cpp").write_text(body + "int main() { return 0; }\n")
        (build / "src/script/squirrel.cpp").write_text("")
        (build / "build.ninja").write_text(
            "rule cxx\n  command = c++ -c $in -o $out\n"
            "rule link\n  command = c++ $in -o $out\n"
            "build game.o: cxx src/game.cpp\n"
            "build openttd-rust: link game.o\n"
        )
        subprocess.run(["ninja", "-C", str(build)], check=True, capture_output=True)
        entry = {
            "file": str(build / "src/script/squirrel.cpp"),
            "directory": str(build),
            "command": f"c++ -std=c++20 -I{root} -o console.o -c {build / 'src/script/squirrel.cpp'}",
        }
        (build / "compile_commands.json").write_text(json.dumps([entry]))
        (root / "abi.h").write_text("void Removed();\n")
        source = root / "fixture-console.cpp"
        source.write_text(
            '#include "abi.h"\n'
            'extern "C" void __wrap__Z22IConsoleStdLibRegisterv() { Removed(); }\n'
        )
        return source

    def adapter_check(self, root: Path, source: Path, compile_only: str = "") -> int:
        """The check's child for one adapter whose build is the fixture."""
        check = tool("compile-check")
        import simulation.console_adapter as consoles

        def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
            return consoles.console_adapter(build, folder, env, source, "fixture")

        module = SimpleNamespace(__name__="simulation.fixture", adapter=adapter)
        environ = {k: v for k, v in os.environ.items() if k != "PROBE_COMPILE_ONLY"}
        if compile_only:
            environ["PROBE_COMPILE_ONLY"] = compile_only
        with (
            patch("simulation.registry.adapter_modules", return_value=[module]),
            patch.object(check, "BUILD", root / "build-rust"),
            patch.object(check, "OUT", root / "out"),
            patch.object(check.migration, "candidate_lock", return_value=nullcontext()),
            patch.object(check.migration, "environment", return_value=environ),
            patch.dict(os.environ, environ, clear=True),
            patch.object(sys, "addaudithook"),
            patch("sys.stderr"),
        ):
            return check.child(None, "fixture", "candidate")

    def test_an_adapter_calling_a_removed_definition_fails_at_its_link(self) -> None:
        # #1072: engines-console.cpp declared ClearEnginesHiddenFlagOfCompany
        # itself, so only CI's link of the adapter failed on #1056.
        if not shutil.which("ninja"):
            self.skipTest("no ninja on this host")
        check = tool("compile-check")
        for defined, code in ((True, 0), (False, check.FAILED)):
            with self.subTest(defined=defined), tempfile.TemporaryDirectory() as d:
                root = Path(d).resolve()
                source = self.fixture_build(root, defined)
                self.assertEqual(self.adapter_check(root, source), code)
                # A linked adapter is deleted, pass or fail.
                self.assertFalse(
                    (
                        root / "out/adapters/candidate/linked/fixture/openttd-fixture"
                    ).exists()
                )

    def test_a_fresh_abi_header_fails_beside_a_link_against_the_built_one(self) -> None:
        # Re-check of #1079: one console and one include, `abi.h`, whose
        # build-rust/generated-abi copy declares Removed and whose fresh copy,
        # from current Rust declarations, does not. Each job runs as its own
        # process with the environment check() chose for it.
        if not shutil.which("ninja"):
            self.skipTest("no ninja on this host")
        check = tool("compile-check")
        child = (
            "import importlib.util, sys\n"
            "from contextlib import nullcontext\n"
            "from pathlib import Path\n"
            "from types import SimpleNamespace\n"
            "import probe, simulation.registry as registry\n"
            "import simulation.console_adapter as consoles\n"
            "root, role, script, source = sys.argv[1:5]\n"
            "build = Path(root) / 'build-rust'\n"
            "spec = importlib.util.spec_from_file_location('check', script)\n"
            "g = importlib.util.module_from_spec(spec)\n"
            "spec.loader.exec_module(g)\n"
            "g.BUILD, g.OUT, probe.BUILD = build, Path(root) / 'out', build\n"
            "g.migration.candidate_lock = lambda *a, **k: nullcontext()\n"
            "def adapter(b, folder, env):\n"
            "    return consoles.console_adapter(b, folder, env, Path(source), 'fixture')\n"
            "module = SimpleNamespace(__name__='simulation.fixture', adapter=adapter)\n"
            "registry.adapter_modules = lambda: [module]\n"
            "sys.exit(g.child(None, 'fixture', role))\n"
        )
        with tempfile.TemporaryDirectory() as d:
            root = Path(d).resolve()
            source = self.fixture_build(root, defined=True)
            build = root / "build-rust"
            (root / "abi.h").unlink()
            (build / "generated-abi").mkdir()
            (build / "generated-abi/abi.h").write_text("void Removed();\n")
            (root / "out/generated-abi").mkdir(parents=True)
            (root / "out/generated-abi/abi.h").write_text("void Renamed();\n")
            commands = json.loads((build / "compile_commands.json").read_text())
            commands[0]["command"] += f" -I{build / 'generated-abi'}"
            (build / "compile_commands.json").write_text(json.dumps(commands))
            script = str(REPO / "tools/compile-check.py")

            def run(
                name: str, command: list[str], env: dict[str, str]
            ) -> tuple[str, int, Path]:
                role = command[command.index("--role") + 1]
                log = root / "out/logs" / f"{name.replace(' ', '-')}.log"
                argv = [
                    sys.executable,
                    "-c",
                    child,
                    str(root),
                    role,
                    script,
                    str(source),
                ]
                with log.open("w") as handle:
                    code = subprocess.run(
                        argv,
                        cwd=REPO / "tools",
                        env=env,
                        stdout=handle,
                        stderr=subprocess.STDOUT,
                    ).returncode
                return name, code, log

            module = SimpleNamespace(__name__="simulation.fixture")
            environ = {k: v for k, v in os.environ.items() if k != "PROBE_COMPILE_ONLY"}
            with (
                patch("simulation.registry.adapter_modules", return_value=[module]),
                patch("simulation.registry.probe_modules", return_value=[]),
                patch.object(check, "BUILD", build),
                patch.object(check, "OUT", root / "out"),
                patch.object(check.migration, "REFERENCE_BUILD", root / "none"),
                patch.object(check.migration, "environment", return_value=environ),
                patch.object(check, "changed", return_value=["src/engine.cpp"]),
                patch.object(check, "warning_pass", return_value=True),
                patch.object(check, "generated_abi_changed", return_value=["abi.h"]),
                patch.object(check.shutil, "which", return_value=None),
                patch.object(check, "run", side_effect=run),
                patch.object(check, "comparisons", return_value=[]),
                patch("builtins.print") as printed,
            ):
                (build / "CMakeCache.txt").write_text("")
                self.assertEqual(check.check("base"), 1)
            lines = [call.args[0] for call in printed.call_args_list]
            failed = [line for line in lines if line.startswith("FAIL")]
            self.assertEqual(len(failed), 1, lines)
            self.assertIn("adapter fixture candidate, compile only", failed[0])
            log = root / "out/logs/adapter-fixture-candidate,-compile-only.log"
            self.assertIn("Removed", log.read_text())

    def test_each_child_holds_the_scratch_lock_until_it_exits(self) -> None:
        # Re-check of #1079: a check stopped alone left children writing.
        check = tool("compile-check")
        with (
            tempfile.TemporaryDirectory() as d,
            patch.object(check, "OUT", Path(d) / "out"),
        ):
            with check.exclusive():
                (Path(d) / "out/logs").mkdir()
                (held,) = check.HELD
                probe_fd = "import os, sys; os.fstat(int(sys.argv[1]))"
                command = [sys.executable, "-c", probe_fd, str(held)]
                self.assertEqual(check.run("lock", command, dict(os.environ))[1], 0)
            self.assertEqual(check.HELD, [])
            # With no lock held, a child gets no descriptor to keep.
            (Path(d) / "out/logs").mkdir(exist_ok=True)
            self.assertNotEqual(check.run("lock", command, dict(os.environ))[1], 0)

    def test_a_link_names_changed_sources_newer_than_the_candidate_game(self) -> None:
        check = tool("compile-check")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "build-rust").mkdir()
            (root / "src").mkdir()
            game = root / "build-rust/openttd-rust"
            game.write_text("")
            os.utime(game, (100, 100))
            (root / "src/engine.cpp").write_text("")
            (root / "src/old.cpp").write_text("")
            os.utime(root / "src/old.cpp", (50, 50))
            with (
                patch.object(check, "ROOT", root),
                patch.object(check, "BUILD", root / "build-rust"),
            ):
                paths = ["src/engine.cpp", "src/old.cpp", "docs/x.md"]
                self.assertEqual(check.newer_than_build(paths), ["src/engine.cpp"])

    def test_a_build_older_than_the_latest_base_merge_is_stale(self) -> None:
        # #1170: 5 runs on 2026-12-09/10 failed the probe step after 273 to
        # 880 s, each on a merge of the base newer than the build.
        check = tool("compile-check")
        differ = ["abi-record-vehicle.h"]
        with stale_history(check, differ) as (at, root, game):
            # No merge on the branch yet: the check decides as before.
            self.assertEqual(check.stale_build("base"), "")
            at(500, "merge", "-q", "--no-edit", "base")
            merge = vcs.git("rev-parse", "--short", "HEAD", cwd=root).strip()
            reason = check.stale_build("base")
            self.assertIn(f"base merge {merge}", reason)
            self.assertIn("abi-record-vehicle.h", reason)
            self.assertIn("python3 tools/migration.py build", reason)
            # An ABI the merge left alone links as before.
            differ.clear()
            self.assertEqual(check.stale_build("base"), "")
            differ.append("abi-record-vehicle.h")
            # A build after the merge is current.
            os.utime(game, (600, 600))
            self.assertEqual(check.stale_build("base"), "")
            # Without a CMake cache the check skips, so this stays silent.
            os.utime(game, (250, 250))
            (game.parent / "CMakeCache.txt").unlink()
            self.assertEqual(check.stale_build("base"), "")
            (game.parent / "CMakeCache.txt").write_text("")
            # No linked game: nothing to judge.
            game.unlink()
            self.assertEqual(check.stale_build("base"), "")

    def test_only_a_two_parent_merge_from_base_is_a_base_update(self) -> None:
        check = tool("compile-check")
        with stale_history(check, ["abi-record-vehicle.h"]) as (at, root, game):
            at(500, "merge", "-q", "--no-edit", "base")
            merge = vcs.git("rev-parse", "--short", "HEAD", cwd=root).strip()
            # A later merge of a side branch brings nothing from base.
            at(700, "checkout", "-q", "-b", "side", "work~1")
            at(700, "commit", "-q", "--allow-empty", "-m", "Side")
            at(800, "checkout", "-q", "work")
            at(800, "merge", "-q", "--no-edit", "side")
            # Nor, under base_update's rule, does a merge of three parents.
            at(900, "checkout", "-q", "base")
            at(900, "commit", "-q", "--allow-empty", "-m", "Base again")
            at(900, "checkout", "-q", "-b", "side2", "work~1")
            at(900, "commit", "-q", "--allow-empty", "-m", "Side again")
            at(950, "checkout", "-q", "work")
            at(950, "merge", "-q", "--no-edit", "base", "side2")
            parents = vcs.git("log", "-1", "--format=%P", cwd=root).split()
            self.assertEqual(len(parents), 3)
            self.assertIn(f"base merge {merge}", check.stale_build("base"))
            os.utime(game, (600, 600))
            self.assertEqual(check.stale_build("base"), "")

    def test_skips_with_a_notice_without_a_configured_build(self) -> None:
        check = tool("compile-check")
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(check, "BUILD", Path(directory)),
            patch.object(check, "changed") as changed,
            patch("builtins.print") as printed,
        ):
            self.assertEqual(check.check("base"), 0)
            changed.assert_not_called()
        self.assertIn("no configured build-rust", printed.call_args.args[0])
        self.assertIn("NOT checked", printed.call_args.args[0])

    def test_a_loaded_check_never_takes_the_worktrees_lock(self) -> None:
        """A test's check locks a scratch tree, so it does not wait while
        preflight's probe step holds this worktree's lock (#1170)."""
        check = tool("compile-check")
        real = REPO / ".local/preflight/compile-check"
        self.assertNotEqual(check.OUT, real)
        self.assertTrue(check.OUT.is_relative_to(SCRATCH))

    def test_seeded_removed_member_fails_the_probe_by_name(self) -> None:
        probe = tool("probe")
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            (out / "shared.h").write_text("struct Station { int town; };\n")
            fixture = out / "probe.cpp"
            fixture.write_text(
                '#include "shared.h"\nint main() { return Station{}.town; }\n'
            )
            command = [
                "c++",
                "-std=c++20",
                "-I",
                out,
                fixture,
                "-o",
                out / "probe",
                "lib.a",
            ]
            with patch.object(probe, "GENERATED", str(out / "abi")):
                self.assertNotIn("lib.a", probe.compile_only(command) or [])
                # A generator run and a link alone are not compiles; neither runs.
                self.assertIsNone(probe.compile_only([out / "strgen", "-L", out]))
                link = probe.compile_only(["c++", out / "a.o", "-o", out / "a"])
                self.assertIsNone(link)
                probe.compile(command, out / "pass.log")
                self.assertFalse((out / "probe").exists())
                (out / "shared.h").write_text("struct Station { };\n")
                with patch("sys.stderr"), self.assertRaises(SystemExit) as stopped:
                    probe.compile(command, out / "fail.log")
                self.assertEqual(stopped.exception.code, probe.COMPILE_FAILED)
                self.assertIn("town", (out / "fail.log").read_text())
                with patch.object(probe, "RUN", False):
                    with self.assertRaisesRegex(RuntimeError, "runs nothing"):
                        probe.execute([out / "probe"], out / "run")
        check = tool("compile-check")
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(check, "OUT", Path(directory)),
        ):
            (Path(directory) / "logs").mkdir()
            failing = [sys.executable, "-c", f"raise SystemExit({check.FAILED})"]
            name, code, log = check.run(
                "admin-conversion-comparison", failing, dict(os.environ)
            )
            self.assertEqual(
                (name, code), ("admin-conversion-comparison", check.FAILED)
            )

    def test_a_child_refuses_every_program_but_compilers_and_reads(self) -> None:
        # Review of #927: a comparison must not start a built binary (#923).
        script = REPO / "tools/compile-check.py"
        for program, code in (
            ("git --version", 0),
            ("true", 4),
            ("./reference", 4),
            ("ccache g++ --version", 0 if shutil.which("ccache") else 1),
            ("ccache ./reference", 4),
            ("ccache git --version", 4),
            ("ccache --clear", 4),
            ("ccache", 4),
        ):
            with self.subTest(program=program):
                body = (
                    "import runpy, subprocess, sys; sys.argv = ['x']; "
                    f"check = runpy.run_path({str(script)!r}); check['guard'](); "
                    f"subprocess.run({program.split()!r}, capture_output=True)"
                )
                result = subprocess.run(
                    [sys.executable, "-c", body],
                    cwd=REPO / "tools",
                    capture_output=True,
                    check=False,
                )
                self.assertEqual(result.returncode, code, result.stderr)

    def test_a_missing_generated_input_is_a_named_skip_not_a_failure(self) -> None:
        # #933: script-list-comparison read bindings its skipped cmake -P writes.
        check = tool("compile-check")
        with tempfile.TemporaryDirectory() as directory:
            seeded = Path(directory) / "seeded-comparison.py"
            seeded.write_text(f"open({str(Path(directory) / 'gen.hpp')!r})\n")
            with (
                patch("sys.stderr"),
                patch.object(sys, "addaudithook"),
                # The scratch tree's lock, not the worktree's real builds' (#1221).
                patch.object(check, "BUILD", Path(directory)),
            ):
                self.assertEqual(check.child(str(seeded), None), check.MISSING)
            done = [("seeded", check.MISSING, Path(directory) / "log")]
            with (
                patch.object(check, "BUILD", Path(directory)),
                patch.object(check, "OUT", Path(directory) / "out"),
                patch.object(check, "generated_abi_changed", return_value=["seeded.h"]),
                patch.object(check, "changed", return_value=[]),
                patch.object(check.shutil, "which", return_value=None),
                patch.object(check, "jobs", return_value=[("seeded", [])]),
                patch.object(check, "run", return_value=done[0]),
                patch("builtins.print") as printed,
            ):
                for name in ("CMakeCache.txt", "compile_commands.json"):
                    (Path(directory) / name).write_text("")
                self.assertEqual(check.check("base"), 0)
            lines = [call.args[0] for call in printed.call_args_list]
            self.assertTrue(any(line.startswith("SKIP seeded") for line in lines))
            self.assertTrue(any(line.startswith("0/1 built in ") for line in lines))
            self.assertTrue(any(", 1 skipped" in line for line in lines), lines)

    def test_a_comparison_runs_under_the_shared_candidate_lock(self) -> None:
        """#1221: a concurrent build waits for a comparison that links its archive."""
        check = tool("compile-check")
        with tempfile.TemporaryDirectory() as directory:
            build = Path(directory) / "build-rust"
            build.mkdir()
            seen = Path(directory) / "seen"
            seeded = Path(directory) / "seeded-comparison.py"
            seeded.write_text(
                "import fcntl\n"
                f"lock = open({str(build / '.migration.lock')!r}, 'a+b')\n"
                "try:\n"
                "    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)\n"
                "    held = 'free'\n"
                "except BlockingIOError:\n"
                "    fcntl.flock(lock, fcntl.LOCK_SH | fcntl.LOCK_NB)\n"
                "    held = 'shared'\n"
                f"open({str(seen)!r}, 'w').write(held)\n"
            )
            with (
                patch("sys.stderr"),
                patch.object(sys, "addaudithook"),
                patch.object(check, "BUILD", build),
            ):
                self.assertEqual(check.child(str(seeded), None), 0)
            self.assertEqual(seen.read_text(), "shared")

    def test_clang_fails_a_missing_initializer_only_behind_a_touched_file(self) -> None:
        # #933: GCC does not report -Wmissing-field-initializers here (#885, #929).
        if not shutil.which("clang++"):
            self.skipTest("no clang++ on this host")
        check = tool("compile-check")
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory).resolve()
            (out / "tools").mkdir()
            (out / "services.h").write_text("struct S { int a; int b; };\n")
            (out / "tools/probe.inc").write_text("S s{ .a = 1 };\n")
            source = out / "tools/probe.cpp"
            source.write_text('#include "../services.h"\n#include "probe.inc"\n')
            command = f"/usr/bin/c++ -std=c++20 -O2 -flifetime-dse=1 -o x.o -c {source}"
            entry = {"file": str(source), "directory": str(out), "command": command}
            (out / "compile_commands.json").write_text(json.dumps([entry]))
            (out / "clang").mkdir()
            with (
                patch.object(check, "BUILD", out),
                patch.object(check, "OUT", out),
                patch.object(check, "ROOT", out),
            ):
                (warning,), checked, listed = check.clang_pass(
                    {out / "services.h"}, out
                )
                self.assertEqual((checked, listed), (1, 1))
                self.assertIn("probe.inc:1", warning)
                self.assertIn("-Wmissing-field-initializers", warning)
                untouched = check.clang_pass({out / "other.h"}, out)
                self.assertEqual(untouched, ([], 0, 1))
                if not shutil.which("ccache"):
                    return
                # A cache that cannot be written ends ccache before Clang runs.
                (out / "file").write_text("")
                env = dict(os.environ) | {"PROBE_COMPILE_ONLY": str(out)}
                with (
                    patch.object(check.migration, "COMMON_LOCAL", out / "file"),
                    patch.object(check.migration, "LOCAL", out),
                ):
                    (failure,), _, _ = check.clang_pass({out / "services.h"}, out, env)
                self.assertIn(f"{source}: exit 1: ccache: error:", failure)

    def test_comparisons_guard_their_runs_and_abi_is_always_regenerated(self) -> None:
        check = tool("compile-check")
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(check, "BUILD", Path(directory)),
            patch.object(check, "OUT", Path(directory) / "out"),
            patch.object(check, "changed", return_value=["src/shared.h"]),
            patch.object(check, "include_removed", return_value=False),
            patch.object(check, "generated_abi_changed", return_value=[]) as abi,
            patch.object(check.shutil, "which", return_value=None),
            patch.object(check, "jobs", return_value=[]),
            patch("builtins.print"),
        ):
            for name in ("CMakeCache.txt", "compile_commands.json"):
                (Path(directory) / name).write_text("")
            (Path(directory) / "out/generated-abi").mkdir(parents=True)
            self.assertEqual(check.check("base"), 0)
            abi.assert_called_once()

    def test_only_an_include_removed_from_a_header_starts_the_dedicated_pass(
        self,
    ) -> None:
        check = tool("compile-check")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            names = ("src/a.h", "src/b.cpp", "tools/c.h")
            before = '#include "x.h"\n#\tinclude <y>\nint a;\n'
            for name in names:
                (root / name).parent.mkdir(exist_ok=True)
                (root / name).write_text(before)
            fixture_commit(root, "base")
            for name, after, removed in (
                ("src/a.h", before.replace('#include "x.h"\n', ""), True),
                ("src/a.h", before.replace("#\tinclude <y>\n", ""), True),
                ("src/a.h", before.replace("int a;\n", ""), False),
                ("src/a.h", before + '#include "z.h"\n', False),
                ("src/b.cpp", "int a;\n", False),
                ("tools/c.h", "int a;\n", False),
            ):
                (root / name).write_text(after)
                with self.subTest(name, after=after), patch.object(check, "ROOT", root):
                    self.assertIs(check.include_removed("HEAD", [name]), removed)
                (root / name).write_text(before)

    def test_an_error_behind_a_dedicated_option_fails_without_clang(self) -> None:
        """#1358: a header lost the include that a source needs only under
        RANDOM_DEBUG, and only the merge queue compiled it so."""
        check = tool("compile-check")
        bodies = {
            "random.cpp": "#ifdef RANDOM_DEBUG\nMissing m;\n#endif\n",
            "both.cpp": "#if defined(X) || \\\n!defined(DEDICATED)\nint f() {}\n#endif\n",
            "warned.cpp": "#\tifndef DEDICATED\n#else\n#warning w\n#endif\n",
            "comment.cpp": "#if 0\n#endif /* DEDICATED */\nMissing m;\n",
        }
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            (root / "src").mkdir()
            entries = []
            for name, body in bodies.items():
                source = root / "src" / name
                source.write_text(body)
                command = f"/usr/bin/c++ -std=c++20 -Wall -o x.o -c {source}"
                entries.append(
                    {"file": str(source), "directory": str(root), "command": command}
                )
            # A source deleted since the build was configured.
            entries.append(entries[0] | {"file": str(root / "src/deleted.cpp")})
            (root / "compile_commands.json").write_text(json.dumps(entries))
            (root / "CMakeCache.txt").write_text("")
            for removed, code in ((True, 1), (False, 0)):
                with (
                    self.subTest(removed=removed),
                    patch.object(check, "BUILD", root),
                    patch.object(check, "ROOT", root),
                    patch.object(check, "OUT", root / "out"),
                    patch.object(check.migration, "LOCAL", root),
                    patch.object(check.migration, "COMMON_LOCAL", root),
                    patch.object(check, "changed", return_value=["src/a.h"]),
                    patch.object(check, "include_removed", return_value=removed),
                    patch.object(check, "generated_abi_changed", return_value=[]),
                    patch.object(check.shutil, "which", return_value=None),
                    patch.object(check, "jobs", return_value=[]),
                    patch("sys.stdout", new_callable=io.StringIO) as out,
                ):
                    self.assertEqual(check.check("base"), code, out.getvalue())
                failures = [
                    line for line in out.getvalue().splitlines() if "FAIL" in line
                ]
                self.assertEqual(len(failures), code, failures)
                if removed:
                    self.assertIn("src/random.cpp", failures[0])
                    self.assertIn("Missing", failures[0])
                    self.assertIn("2/3 sources compiled", out.getvalue())

    def test_a_warning_msvc_shares_fails_only_in_a_changed_file(self) -> None:
        """#1553: #1549 left a header's parameter unused, which only MSVC's job in
        the merge queue reported in a way that counts."""
        if not shutil.which("ninja"):
            self.skipTest("no ninja on this host")
        check = tool("compile-check")
        unused = "inline int F{}(int param) {{ return 0; }}\n"
        files = {
            "src/debug.h": unused.format(1),
            "src/other.h": unused.format(2),
            "src/clean.h": "inline int F3(int) { return 0; }\nstatic void G() {}\n",
            "src/windows.h": unused.format(4),
            "src/a.cpp": '#include "debug.h"\n#include "other.h"\n',
            "src/debug.cpp": '#include "debug.h"\n#include "other.h"\n',
            "src/local.cpp": '#include "clean.h"\nvoid L() { int unread = 1; }\n',
        }
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            build = root / "build-rust"
            build.mkdir()
            (root / "out").mkdir()
            (root / "src").mkdir()
            for name, text in files.items():
                (root / name).write_text(text)
            (build / "CMakeCache.txt").write_text(
                f"CMAKE_MAKE_PROGRAM:FILEPATH={shutil.which('ninja')}\n"
            )
            (build / "build.ninja").write_text(
                "rule cxx\n  command = c++ -Wall -Wextra -MD -MT $out -MF $out.d "
                "-o $out -c $in\n  deps = gcc\n  depfile = $out.d\n"
                f"build a.o: cxx {root}/src/a.cpp\n"
                f"build debug.o: cxx {root}/src/debug.cpp\n"
                f"build local.o: cxx {root}/src/local.cpp\n"
            )
            subprocess.run(["ninja", "-C", str(build)], check=True, capture_output=True)
            # A source deleted since, which read the header too.
            (root / "src/a.cpp").unlink()
            (root / "src/lang").mkdir()
            (root / "src/tests").mkdir()
            for name in ("src/lang/a.txt", "src/tests/a.cpp"):
                (root / name).write_text("")
            before = sorted(build.iterdir())
            for changed, failures, summary in (
                (["src/debug.h"], ["src/debug.h:1: unused parameter"], "1 compiles"),
                (["src/debug.cpp"], [], "1 compiles"),
                (["src/local.cpp"], ["src/local.cpp:2: unused variable"], "1 comp"),
                # -Wunused-function has no counterpart at the build's MSVC level.
                (["src/clean.h"], [], "1 compiles"),
                (["src/windows.h"], [], "not checked in src/windows.h: no compile"),
                (["src/deleted.h", "src/tests/a.cpp", "src/lang/a.txt"], [], ""),
            ):
                with (
                    self.subTest(changed=changed),
                    patch.object(check, "BUILD", build),
                    patch.object(check, "ROOT", root),
                    patch.object(check, "OUT", root / "out"),
                    patch.object(check.migration, "COMMON_LOCAL", root),
                    patch("sys.stdout", new_callable=io.StringIO) as out,
                ):
                    self.assertIs(check.warning_pass(changed), not failures)
                    text = out.getvalue()
                    found = [line for line in text.splitlines() if "FAIL" in line]
                    self.assertEqual(len(found), len(failures), text)
                    for line, wanted in zip(found, failures, strict=True):
                        self.assertIn(wanted, line)
                    self.assertIn(summary, text)
                    self.assertEqual(bool(text), bool(summary))
            # The build's own objects and dependencies stay as they were.
            left = [path for path in sorted(build.iterdir()) if "lock" not in path.name]
            self.assertEqual(left, before)

    def test_a_shared_warning_fails_the_check(self) -> None:
        check = tool("compile-check")
        for passed, code in ((True, 0), (False, 1)):
            with (
                self.subTest(passed=passed),
                tempfile.TemporaryDirectory() as directory,
                patch.object(check, "BUILD", Path(directory)),
                patch.object(check, "OUT", Path(directory) / "out"),
                patch.object(check, "changed", return_value=["src/a.cpp"]),
                patch.object(check, "generated_abi_changed", return_value=[]),
                patch.object(check.shutil, "which", return_value=None),
                patch.object(check, "jobs", return_value=[]),
                patch.object(check, "warning_pass", return_value=passed),
                patch("builtins.print"),
            ):
                for name in ("CMakeCache.txt", "compile_commands.json"):
                    (Path(directory) / name).write_text("")
                self.assertEqual(check.check("base"), code)

    def test_the_dedicated_options_are_those_of_cis_dedicated_job(self) -> None:
        check = tool("compile-check")
        workflow = (REPO / ".github/workflows/ci-build.yml").read_text()
        flavour = re.search(
            r"extra-cmake-parameters:.*matrix\.flavour == 'dedicated' && '([^']*)'",
            workflow,
        )
        assert flavour is not None
        defined = {"DEDICATED"} if "-DOPTION_DEDICATED=ON" in flavour[1] else set()
        flags = re.search(r'CMAKE_CXX_FLAGS_INIT="([^"]*)"', flavour[1])
        assert flags is not None
        defined |= {flag.removeprefix("-D") for flag in flags[1].split()}
        self.assertEqual(defined, set(check.DEDICATED))

    def test_a_fork_test_source_alone_runs_only_the_clang_pass(self) -> None:
        # #933: c11ad644db's warning was in src/tests/station_service.cpp alone.
        check = tool("compile-check")
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(check, "BUILD", Path(directory)),
            patch.object(check, "OUT", Path(directory) / "out"),
            patch.object(check, "changed", return_value=["src/tests/station.cpp"]),
            patch.object(check, "generated_abi_changed", return_value=[]),
            patch.object(check.shutil, "which", return_value="clang++"),
            patch.object(check, "jobs") as jobs,
            patch.object(
                check, "clang_pass", return_value=(["x:1:1: warning: w"], 1, 1)
            ),
            patch("builtins.print"),
        ):
            for name in ("CMakeCache.txt", "compile_commands.json"):
                (Path(directory) / name).write_text("")
            self.assertEqual(check.check("base"), 1)
            jobs.assert_not_called()


class FastTests(unittest.TestCase):
    """--fast: the pre-push fast tier and Quick's ty line, with no stamp."""

    @contextmanager
    def fakes(self, failing: str = "") -> Generator[Path]:
        """Fake cargo, uvx and commit checker that log each call and fail when
        their arguments contain `failing`."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            calls = root / "calls"
            script = (
                f'#!/bin/sh\necho "$(basename "$0") $*" >> {calls}\n'
                f'case "$*" in *"{failing or "-never-"}"*) exit 1;; esac\n'
            )
            for name in ("bin/cargo", "bin/uvx", "hooks/hooks/check-commits.sh"):
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text(script)
                (root / name).chmod(0o755)
            path = f"{root / 'bin'}{os.pathsep}{os.environ['PATH']}"
            with (
                patch.object(preflight, "revision", return_value="sha"),
                patch.object(preflight, "hooks_checkout", return_value=root / "hooks"),
                patch.object(preflight, "environment", return_value={"PATH": path}),
                patch.object(preflight.migration, "LOCAL", root / "local"),
                patch.object(preflight_stamp, "record") as record,
            ):
                yield calls
            record.assert_not_called()

    def fast(self, *argv: str) -> tuple[int, list[str]]:
        with (
            patch.object(sys, "argv", ["preflight.py", "--fast", *argv]),
            patch("builtins.print") as printed,
        ):
            code = preflight.main()
        return code, [" ".join(map(str, call.args)) for call in printed.call_args_list]

    def test_runs_the_fast_tier_and_ty_once_each_without_a_stamp(self) -> None:
        quick = [
            *preflight.quick_workflow.ruff_lines(),
            preflight.quick_workflow.ty_line(),
        ]
        with self.fakes() as calls:
            code, lines = self.fast()
            self.assertEqual(code, 0)
            self.assertEqual(
                calls.read_text().splitlines(),
                [
                    "check-commits.sh sha..sha",
                    "cargo fmt --all -- --check",
                    *quick,
                ],
            )
        self.assertIn("5/5 passed", lines[-1])
        self.assertIn("no stamp", lines[-1])

    def test_a_failed_step_prints_the_command_that_fixes_it(self) -> None:
        with self.fakes(failing="format") as calls:
            code, lines = self.fast()
            self.assertEqual(len(calls.read_text().splitlines()), 5)
        self.assertEqual(code, 1)
        failed = [line for line in lines if line.startswith("failed: ")]
        self.assertEqual(len(failed), 1)
        self.assertIn("ruff format --check", failed[0])
        self.assertTrue(failed[0].endswith("; fix: python3 tools/migration.py fmt"))
        with self.fakes(failing="ty@") as calls:
            code, lines = self.fast()
        self.assertEqual(code, 1)
        (failed_ty,) = [line for line in lines if line.startswith("failed: ")]
        self.assertNotIn("fix:", failed_ty)

    def test_list_names_the_steps_and_runs_nothing(self) -> None:
        with (
            self.fakes() as calls,
            patch.object(preflight, "hooks_checkout") as hooks,
        ):
            code, lines = self.fast("--list")
            self.assertFalse(calls.exists())
            hooks.assert_not_called()
        self.assertEqual(code, 0)
        self.assertEqual(lines[0].splitlines()[0], preflight.COMMITS)
        self.assertEqual(len(lines[0].splitlines()), 5)

    def test_fast_cannot_be_combined_with_step(self) -> None:
        with (
            patch.object(sys, "argv", ["preflight.py", "--fast", "--step", "ruff"]),
            patch("sys.stderr", new_callable=io.StringIO) as stderr,
            self.assertRaises(SystemExit) as stopped,
        ):
            preflight.main()
        self.assertEqual(stopped.exception.code, 2)
        self.assertIn("not allowed with argument --fast", stderr.getvalue())


class CommitMsgTests(unittest.TestCase):
    """The commit-msg hook: the pinned message check, then this fork's remedy."""

    @contextmanager
    def repo(self, missing_checker: bool = False) -> Generator[Path]:
        """A repository on branch work whose commit-msg hook runs this git_hooks,
        with origin/rust-migration one commit ahead of the shared base."""
        if not missing_checker:
            need_commit_checker(self)
        with tempfile.TemporaryDirectory() as directory:
            repo = Path(directory) / "repo"
            runner = Path(directory) / "runner.py"
            gone = (
                "def gone() -> None:\n    raise ValueError('no checkout')\n"
                "preflight.hooks_checkout = gone\n"
            )
            runner.write_text(
                f"import sys\nsys.path.insert(0, {str(REPO / 'tools')!r})\n"
                "import git_hooks, preflight, review_start\n"
                # This checkout's own reviewer starts would add the Found-by notice.
                f"review_start.LEDGER = review_start.Path({directory!r})\n"
                # Another worktree's hold on the host's lock would print a wait.
                "checkout = preflight.pinned_hooks()\n"
                "preflight.pinned_hooks = lambda: checkout\n"
                f"preflight.migration.COMMON_LOCAL = review_start.Path({directory!r})\n"
                + (gone if missing_checker else "")
                + "sys.exit(git_hooks.main(['git_hooks.py', 'commit-msg', *sys.argv[1:]]))\n"
            )
            self.git(Path(directory), "init", "-q", "-b", "work", str(repo))
            self.write(repo, "a.txt", "a\n")
            self.git(repo, "commit", "-qm", "Add: Base", "--no-verify")
            self.git(repo, "switch", "-qc", "base")
            self.write(repo, "b.txt", "b\n")
            self.git(repo, "commit", "-qm", "Add: Base change", "--no-verify")
            self.git(repo, "update-ref", "refs/remotes/origin/rust-migration", "HEAD")
            self.git(repo, "switch", "-q", "work")
            hook = repo / ".git/hooks/commit-msg"
            hook.write_text(f'#!/bin/sh\nexec {sys.executable} {runner} "$@"\n')
            hook.chmod(0o755)
            yield repo

    def git(self, cwd: Path, *arguments: str) -> CompletedProcess[str]:
        env = {
            key: value
            for key, value in os.environ.items()
            if key not in preflight.REPOSITORY_VARIABLES
        }
        env |= {"GIT_AUTHOR_NAME": "Seed", "GIT_AUTHOR_EMAIL": "s@example.invalid"}
        env |= {"GIT_COMMITTER_NAME": "Seed", "GIT_COMMITTER_EMAIL": "s@x.invalid"}
        return subprocess.run(
            ["git", *arguments],
            cwd=cwd,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )

    def write(self, repo: Path, name: str, text: str) -> None:
        (repo / name).parent.mkdir(parents=True, exist_ok=True)
        (repo / name).write_text(text)
        self.git(repo, "add", "-A")

    def commit(self, repo: Path, message: str) -> CompletedProcess[str]:
        self.write(repo, "c.txt", message)
        return self.git(repo, "commit", "-qm", message)

    def test_each_refusal_names_its_fix(self) -> None:
        with self.repo() as repo:
            for message, expected in (
                ("Tools: Add a thing", "Accepted prefixes: Add, Feature, Change"),
                ("Fix: A dash \u2014 here", "line 1 column 13: U+2014 EM DASH"),
                ("Fix: Body\n\nhas\ta tab", "line 3 column 4: a tab"),
                ("fixup! Fix: Body", "A `fixup!` title is refused here"),
                ("squash! Fix: Body", "Give the commit a normal title"),
                ("amend! Fix: Body", "the commit checker refuses it at push"),
            ):
                with self.subTest(message=message):
                    result = self.commit(repo, message)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn("***", result.stderr)
                    self.assertIn(expected, result.stderr)
            accepted = self.commit(repo, "Fix #12: A plain title")
            self.assertEqual(accepted.returncode, 0, accepted.stderr)
            self.assertEqual(accepted.stderr, "")
            refused = self.commit(repo, "Fix: Body\n\nhas\ta tab")
            self.assertNotIn("Accepted prefixes", refused.stderr)

    def test_a_base_update_prints_its_parents_and_the_exact_command(self) -> None:
        with self.repo() as repo:
            self.write(repo, "w.txt", "w\n")
            self.git(repo, "commit", "-qm", "Add: Work", "--no-verify")
            merge = self.git(repo, "merge", "--no-edit", "origin/rust-migration")
            self.assertNotEqual(merge.returncode, 0)
            self.assertIn("This is a base update", merge.stderr)
            self.assertIn("parent 1 (HEAD):       ", merge.stderr)
            self.assertIn("Add: Work\n", merge.stderr)
            self.assertIn("parent 2 (MERGE_HEAD): ", merge.stderr)
            self.assertIn("Add: Base change", merge.stderr)
            command = 'git commit -m "Update: Merge rust-migration into work"'
            self.assertIn(f"commit-msg:   {command}\n", merge.stderr)
            done = self.git(
                repo, "commit", "-m", "Update: Merge rust-migration into work"
            )
            self.assertEqual(done.returncode, 0, done.stderr)
            parents = self.git(repo, "rev-list", "--parents", "-n1", "HEAD").stdout
            self.assertEqual(len(parents.split()), 3)

    def test_a_merge_of_another_branch_gets_no_command(self) -> None:
        with self.repo() as repo:
            self.git(repo, "switch", "-qc", "other", "work")
            self.write(repo, "o.txt", "o\n")
            self.git(repo, "commit", "-qm", "Add: Other", "--no-verify")
            self.git(repo, "switch", "-q", "work")
            self.write(repo, "w.txt", "w\n")
            self.git(repo, "commit", "-qm", "Add: Work", "--no-verify")
            merge = self.git(repo, "merge", "--no-edit", "other")
            self.assertNotEqual(merge.returncode, 0)
            self.assertIn("This merge is not a base update", merge.stderr)
            self.assertIn("Accepted prefixes", merge.stderr)
            self.assertNotIn("git commit -m", merge.stderr)

    def test_a_missing_checker_lets_the_commit_through_with_a_notice(self) -> None:
        with self.repo(missing_checker=True) as repo:
            result = self.commit(repo, "Tools: Add a thing")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("pinned checker unavailable, not checked", result.stderr)

    def notice(
        self,
        message: str,
        ledger: str | None = None,
        merging: bool = False,
        verdict: int = 0,
    ) -> tuple[int, str]:
        """Run commit_msg on `message` with a checker that returns `verdict` and
        this checkout's ledger for PR 170 holding `ledger`."""
        with tempfile.TemporaryDirectory() as directory:
            ledgers = Path(directory) / "reviewers"
            ledgers.mkdir()
            if ledger is not None:
                (ledgers / "170.json").write_text(ledger)
            path = Path(directory) / "COMMIT_EDITMSG"
            path.write_text(message)
            stderr = io.StringIO()
            with (
                patch.object(preflight, "hooks_checkout", return_value=Path("/hooks")),
                patch.object(git_hooks, "run_checker", return_value=verdict),
                patch.object(git_hooks, "message_remedies", return_value=[]),
                patch.object(
                    git_hooks, "merge_heads", return_value=["m"] if merging else []
                ),
                patch.object(git_hooks.review_start, "LEDGER", ledgers),
                patch("sys.stderr", stderr),
            ):
                return git_hooks.commit_msg(path), stderr.getvalue()

    START = json.dumps(
        [{"name": "review-170-behaviour", "kind": "behaviour", "at": "t"}]
    )

    def test_a_started_review_brings_the_found_by_notice(self) -> None:
        code, err = self.notice("Fix: A finding\n", self.START)
        self.assertEqual(code, 0)
        self.assertIn("no `Found-by:` trailer", err)
        self.assertIn("`review`", err)
        self.assertEqual(self.notice("Fix: A finding\n"), (0, ""))
        self.assertEqual(self.notice("Fix: A finding\n", "[]"), (0, ""))

    def test_a_merge_or_a_trailered_message_gets_no_notice(self) -> None:
        marked = "Fix: A finding\n\nFound-by: review\n"
        self.assertEqual(self.notice(marked, self.START), (0, ""))
        merge = "Update: Merge rust-migration into work\n"
        self.assertEqual(self.notice(merge, self.START, merging=True), (0, ""))
        for exempt in ("Cleanup #1227: Accept a record\n", "Doc: Correct a count\n"):
            self.assertEqual(self.notice(exempt, self.START), (0, ""))

    def test_found_by_outside_the_trailer_block_is_refused(self) -> None:
        """#1213: #1204's form, a blank line before `Co-Authored-By:`, and
        prose after the line, with or without a started review."""
        for message in (
            "Fix: A finding\n\nFound-by: review\n\nCo-Authored-By: A <a@b>\n",
            "Fix: A finding\n\nFound-by: review\n\nProse after it.\n",
            "Doc: A finding\n\nFound-by: review\n\nProse after it.\n",
        ):
            for ledger in (self.START, None):
                with self.subTest(message=message, started=ledger is not None):
                    code, err = self.notice(message, ledger)
                    self.assertEqual(code, 1)
                    self.assertIn("outside its trailer block", err)
                    self.assertIn("Co-Authored-By:", err)
                    self.assertNotIn("no `Found-by:` trailer", err)
        trailer = "Fix: A finding\n\nFound-by: review\nCo-Authored-By: A <a@b>\n"
        self.assertEqual(self.notice(trailer, self.START), (0, ""))

    def test_the_checker_decides_with_or_without_the_notice(self) -> None:
        code, err = self.notice("Tools: A finding\n", self.START, verdict=1)
        self.assertEqual(code, 1)
        self.assertNotIn("Found-by", err)
        code, err = self.notice("Fix: A finding\n", self.START)
        self.assertEqual(code, 0)

    def test_a_corrupt_ledger_prints_nothing_and_the_verdict_stands(self) -> None:
        for verdict in (0, 1):
            with self.subTest(verdict=verdict):
                self.assertEqual(
                    self.notice("Fix: A finding\n", "{not json", verdict=verdict),
                    (verdict, ""),
                )

    def test_install_names_a_foreign_commit_msg_hook_and_keeps_it(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            hooks = Path(directory)
            foreign = '#!/usr/bin/env python3\n"""Catch message failures."""\n'
            (hooks / "commit-msg").write_text(foreign)
            with patch("builtins.print") as printed:
                self.assertEqual(git_hooks.install(hooks, force=False), 1)
            message = printed.call_args.args[0]
            self.assertIn("Catch message failures", message)
            self.assertIn("install --force", message)
            self.assertEqual((hooks / "commit-msg").read_text(), foreign)
            with patch("builtins.print"):
                self.assertEqual(git_hooks.install(hooks, force=True), 0)
            self.assertIn(git_hooks.MARKER, (hooks / "commit-msg").read_text())

    def run_shim(self, repo: Path, hook: str, python: Path) -> CompletedProcess[str]:
        """Run an installed shim in repo with a recording python3 first on PATH."""
        env = os.environ | {"PATH": f"{python.parent}{os.pathsep}{os.environ['PATH']}"}
        shim = repo / ".git/hooks" / hook
        return subprocess.run(
            [str(shim), "argument"], cwd=repo, env=env, text=True, capture_output=True
        )

    @contextmanager
    def shimmed(self) -> Generator[tuple[Path, Path, Path]]:
        """A repository with every shim installed, a python3 that records its
        arguments instead of running anything, and the record it writes."""
        with tempfile.TemporaryDirectory() as directory:
            repo = Path(directory) / "repo"
            self.git(Path(directory), "init", "-q", "-b", "work", str(repo))
            with patch("builtins.print"):
                self.assertEqual(git_hooks.install(repo / ".git/hooks", force=False), 0)
            record = Path(directory) / "record"
            python = Path(directory) / "bin/python3"
            python.parent.mkdir()
            python.write_text(f'#!/bin/sh\necho "$@" >> {record}\n')
            python.chmod(0o755)
            yield repo, python, record

    def test_every_installed_shim_runs_this_file_for_its_hook(self) -> None:
        # A shim that stopped recognising this file would do nothing, silently.
        with self.shimmed() as (repo, python, record):
            production = (REPO / "tools/git_hooks.py").read_text()
            self.write(repo, "tools/git_hooks.py", production)
            for hook in git_hooks.HOOKS:
                with self.subTest(hook=hook):
                    record.unlink(missing_ok=True)
                    result = self.run_shim(repo, hook, python)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    ran = record.read_text().split()
                    self.assertEqual(ran[1:], [hook, "argument"])
                    # Git names the repository by its physical path.
                    self.assertTrue(Path(ran[0]).samefile(repo / "tools/git_hooks.py"))

    def test_every_hook_name_reaches_its_handler(self) -> None:
        handlers = {
            "pre-push": "pre_push",
            "pre-commit": "pre_commit",
            "commit-msg": "commit_msg",
        }
        self.assertEqual(set(handlers), set(git_hooks.HOOKS))
        for hook, handler in handlers.items():
            with (
                self.subTest(hook=hook),
                patch.object(git_hooks, handler, return_value=7) as called,
                patch("sys.stdin", io.StringIO("")),
            ):
                self.assertEqual(git_hooks.main(["git_hooks.py", hook, "argument"]), 7)
                called.assert_called_once()

    def test_a_shim_does_nothing_where_the_file_does_not_list_its_hook(self) -> None:
        with self.shimmed() as (repo, python, record):
            older = 'HOOKS = ("pre-push", "pre-commit")\n'
            self.write(repo, "tools/git_hooks.py", older)
            result = self.run_shim(repo, "commit-msg", python)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertFalse(record.exists())
            for hook in ("pre-push", "pre-commit"):
                self.run_shim(repo, hook, python)
            self.assertEqual(len(record.read_text().splitlines()), 2)
            (repo / "tools/git_hooks.py").unlink()
            record.unlink()
            self.assertEqual(self.run_shim(repo, "pre-push", python).returncode, 0)
            self.assertFalse(record.exists())


class Fathom1170RegressionTests(unittest.TestCase):
    """Regressions fixed in fathom #1170 round 3."""

    def test_keep_going_is_logged_and_reported_and_backwards_compatible(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / preflight.RUNS
            log.parent.mkdir(parents=True, exist_ok=True)
            log.write_text(
                json.dumps(
                    {
                        "at": "2026-12-01T00:00:00Z",
                        "head": "old",
                        "jobs": 4,
                        "seconds": 100,
                        "failed": [],
                    }
                )
                + "\n"
            )
            with patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)):
                preflight.append_run(
                    preflight.Run(
                        at="2026-12-19T00:00:00Z",
                        head="new",
                        jobs=4,
                        seconds=200,
                        failed=[],
                        waited=15,
                        keep_going=True,
                    )
                )
                runs, bad = preflight.read_runs(log)
                self.assertEqual(bad, 0)
                self.assertEqual([r["keep_going"] for r in runs], [False, True])
                output = io.StringIO()
                with contextlib.redirect_stdout(output):
                    self.assertEqual(preflight.report_runs("2026-12-01"), 0)
                self.assertIn("1 with --keep-going", output.getvalue())

    def test_steps_on_one_cargo_directory_run_one_by_one(self) -> None:
        for keep_going, rust_rc, expect_fw in (
            (False, 0, True),
            (False, 1, False),
            (True, 1, True),
            (False, None, True),
        ):
            with (
                self.subTest(keep_going=keep_going, rust_rc=rust_rc),
                tempfile.TemporaryDirectory() as directory,
                patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
                patch("builtins.print"),
            ):
                root = Path(directory)
                order_log = root / "events.log"
                rust_cmd = [
                    *preflight.SHELL,
                    f"echo rust-start >> {order_log}; sleep 0.05; "
                    f"echo rust-end >> {order_log}; exit {rust_rc}",
                ]
                fw_cmd = [
                    *preflight.SHELL,
                    f"echo fw-start >> {order_log}; sleep 0.05; echo fw-end >> {order_log}",
                ]
                feat_cmd = [
                    *preflight.SHELL,
                    f"echo feat-start >> {order_log}; sleep 0.02; echo feat-end >> {order_log}",
                ]
                platforms = [*preflight.SHELL, f"echo platforms >> {order_log}"]
                steps = [
                    preflight.Step(preflight.PLATFORMS, platforms),
                    preflight.Step(preflight.RUST_CHECKS, rust_cmd),
                    preflight.Step(preflight.FEATURE_POWERSET, feat_cmd),
                    preflight.Step(preflight.FORCE_WARN, fw_cmd),
                ]
                if rust_rc is None:  # They ran before, in the early lane.
                    del steps[1]
                preflight.run_steps(steps, {}, root, 2, keep_going=keep_going)
                events = order_log.read_text().splitlines()
                expected = ["rust-start", "rust-end"] if rust_rc is not None else []
                if expect_fw:
                    expected += [
                        "fw-start",
                        "fw-end",
                        "feat-start",
                        "feat-end",
                        "platforms",
                    ]
                self.assertEqual(events, expected)

    def test_needs_slot_includes_feature_powerset(self) -> None:
        with patch.object(
            preflight, "last_timings", return_value={preflight.FEATURE_POWERSET: 1.0}
        ):
            options = argparse.Namespace(step=[preflight.FEATURE_POWERSET])
            step = preflight.Step(preflight.FEATURE_POWERSET, ["true"])
            self.assertTrue(preflight.needs_slot(options, [step]))

    def test_stopped_message_does_not_suggest_keep_going(self) -> None:
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            preflight.summary(
                [preflight.Step(preflight.RUST_CHECKS, ["false"])],
                preflight.Verdicts([preflight.RUST_CHECKS], ["Other"]),
                10.0,
                "",
            )
        self.assertNotIn("--keep-going", output.getvalue())

    @unittest.skipUnless(os.name == "posix", "POSIX cross-process locks")
    def test_rust_checks_runs_in_early_slot_when_both_build_slots_are_held(
        self,
    ) -> None:
        cleared = {
            k: v
            for k, v in os.environ.items()
            if k != validation_execution.SLOT_VARIABLE
        }
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.dict(os.environ, cleared, clear=True),
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch("builtins.print"),
        ):
            slots = Path(directory) / preflight.migration.BUILD_SLOTS
            with validation_execution.build_slot(slots, label="hold-1") as slot_1:
                self.assertIsNotNone(slot_1)
                self.assertEqual(
                    Path(os.environ[validation_execution.SLOT_VARIABLE]),
                    slots / "build-slot-1.lock",
                )
                os.environ.pop(validation_execution.SLOT_VARIABLE)
                with validation_execution.build_slot(slots, label="hold-2") as slot_2:
                    self.assertIsNotNone(slot_2)
                    self.assertNotEqual(slot_1, slot_2)
                    self.assertEqual(
                        Path(os.environ[validation_execution.SLOT_VARIABLE]),
                        slots / "build-slot-2.lock",
                    )
                    os.environ.pop(validation_execution.SLOT_VARIABLE)
                    options = argparse.Namespace(jobs=2, keep_going=False, step=None)
                    chosen = [
                        preflight.Step(preflight.RUST_CHECKS, ["false"]),
                        preflight.Step(
                            "Other", ["touch", str(Path(directory) / "ran")]
                        ),
                    ]
                    # Both build slots stay held for the whole call; RUST_CHECKS
                    # must still run immediately and stop early without deadlocking.
                    verdicts = preflight.execute(
                        options, chosen, Path(directory), "head", "base"
                    )
                    self.assertEqual(verdicts, ([preflight.RUST_CHECKS], ["Other"]))
                    self.assertFalse((Path(directory) / "ran").exists())
                    runs, _ = preflight.read_runs(Path(directory) / preflight.RUNS)
                    self.assertEqual(runs[0]["waited"], 0)
                    self.assertFalse(runs[0]["keep_going"])

    def first_gates(
        self, gate: str, *, jobs: int = 2, keep_going: bool = False
    ) -> tuple[preflight.Verdicts, list[str], list[str]]:
        """A full run whose first gate runs GATE: its verdicts, what ran and
        asked for a slot in turn, and its logs."""
        events: list[str] = []

        @contextmanager
        def slot(*_args: object, **_kwargs: object) -> Generator[int]:
            events.append("slot")
            yield 0

        name = "Python formatting and lint"
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch.object(preflight, "slot", slot),
            patch("builtins.print"),
        ):
            log = Path(directory, "events")

            def writes(word: str) -> list[str]:
                return [*preflight.SHELL, f"echo {word} >> {log}"]

            chosen = [
                preflight.Step("Slow", writes("slow")),
                preflight.Step(name, [*preflight.SHELL, gate]),
                preflight.Step("Other", writes("other")),
            ]
            options = argparse.Namespace(jobs=jobs, keep_going=keep_going, step=None)
            verdicts = preflight.execute(options, chosen, Path(directory), "head")
            ran = log.read_text().split() if log.is_file() else []
            logs = sorted(path.name for path in Path(directory).glob("*.log"))
            (entry,), _ = preflight.read_runs(Path(directory) / preflight.RUNS)
            self.assertEqual(entry["failed"], verdicts.failed)
        return verdicts, events + sorted(ran), logs

    def test_a_failed_first_gate_stops_the_run_before_its_slot(self) -> None:
        gate = "Python formatting and lint"
        verdicts, events, logs = self.first_gates("false")
        self.assertEqual(verdicts, ([gate], ["Slow", "Other"]))
        self.assertEqual((events, logs), ([], ["02.log"]))
        # Once it passes, the others run in the slot under their own numbers.
        verdicts, events, logs = self.first_gates("true")
        self.assertEqual(verdicts, ([], []))
        self.assertEqual(events, ["slot", "other", "slow"])
        self.assertEqual(logs, ["01.log", "02.log", "03.log"])
        # --keep-going and --jobs 1 keep every step in its place.
        for jobs, keep_going in ((2, True), (1, False)):
            with self.subTest(jobs=jobs, keep_going=keep_going):
                verdicts, events, _ = self.first_gates(
                    "false", jobs=jobs, keep_going=keep_going
                )
                self.assertEqual(verdicts, ([gate], []))
                self.assertEqual(events, ["slot", "other", "slow"])

    def test_quick_still_names_the_first_gates(self) -> None:
        quick = preflight.yaml.safe_load(preflight.WORKFLOW.read_text())
        steps = preflight.workflow_steps(quick, "base")
        names = {preflight.COMMITS, *(step.name for step in steps)}
        self.assertLessEqual(preflight.FIRST_GATES, names)

    def test_each_run_asks_for_its_slot_with_its_place_in_the_queue(self) -> None:
        """The order and the CPU weight come from what preflight passes on."""
        asked: list[validation_execution.Request] = []

        @contextmanager
        def none(
            _directory: Path, *, label: str, request: validation_execution.Request
        ) -> Generator[None]:
            asked.append(request)
            yield None

        @contextmanager
        def slot(
            _directory: Path,
            *,
            label: str,
            request: validation_execution.Request,
        ) -> Generator[validation_execution.Slot]:
            asked.append(request)
            yield validation_execution.Slot(
                5, -1, request.lane is not None, reviewed=True
            )

        chosen = [
            preflight.Step(preflight.RUST_CHECKS, ["true"]),
            preflight.Step("Other", ["true"]),
        ]
        cleared = {
            key: value
            for key, value in os.environ.items()
            if key != validation_execution.SLOT_VARIABLE
        }
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.dict(os.environ, cleared, clear=True),
            patch.object(preflight.migration, "COMMON_LOCAL", Path(directory)),
            patch.object(preflight.migration, "slot_lock", slot),
            patch.object(validation_execution, "try_build_slot", none),
            patch("builtins.print"),
        ):
            began = time.time()
            for step in (None, ["Rust"]):
                options = argparse.Namespace(jobs=2, keep_going=False, step=step)
                verdicts = preflight.execute(options, chosen, Path(directory), "head")
                self.assertEqual(verdicts, ([], []))
            runs, _ = preflight.read_runs(Path(directory) / preflight.RUNS)
            self.assertEqual([run["waited"] for run in runs], [10])
        tried, early, rest, partial = asked
        self.assertEqual(
            [request.preflight for request in (tried, early, rest, partial)],
            [True, True, True, False],
        )
        lanes = [request.lane and request.lane.name for request in asked]
        self.assertEqual(lanes, [None, "early-rust", None, None])
        # The second wait counts from the first; the others count from now.
        self.assertEqual([tried.since, early.since, partial.since], [None] * 3)
        self.assertTrue(rest.since is not None and began <= rest.since <= time.time())
        # So does what the first wait learnt of the pull request.
        self.assertEqual(
            [request.was_reviewed for request in (tried, early, rest, partial)],
            [False, False, True, False],
        )
        for request in (tried, early, rest, partial):
            self.assertEqual(request.reviewed[-2:], ["slots", "--reviewed"])
            self.assertTrue(request.weigh)

    def test_stale_build_refuses_missing_object_or_archive(self) -> None:
        module = tool("compile-check")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            build = root / "build-rust"
            build.mkdir()
            target = "x86_64-unknown-linux-gnu"
            target_dir = build / "cargo"
            archive = target_dir / target / "release" / "libopenttd_gui.a"
            (build / "CMakeCache.txt").write_text(
                f"RUST_TARGET:STRING={target}\n"
                "RUST_PLATFORM:STRING=Linux\n"
                "RUST_POINTER_WIDTH:STRING=8\n"
                f"RUST_TARGET_DIR:PATH={target_dir}\n"
                f"RUST_ARCHIVE:FILEPATH={archive}\n"
            )
            (build / "openttd-rust").write_text("")
            missing_obj = build / "CMakeFiles/openttd_lib.dir/rev.cpp.o"
            (build / "compile_commands.json").write_text(
                json.dumps(
                    [
                        {
                            "directory": str(build),
                            "command": "c++ -c rev.cpp",
                            "file": str(root / "rev.cpp"),
                            "output": str(missing_obj),
                        }
                    ]
                )
            )
            with (
                patch.object(module, "ROOT", root),
                patch.object(module, "BUILD", build),
            ):
                reason = module.stale_build("origin/rust-migration")
                self.assertIn("incomplete", reason)
                self.assertIn("libopenttd_gui.a", reason)
                archive.parent.mkdir(parents=True)
                archive.write_text("")
                reason = module.stale_build("origin/rust-migration")
                self.assertIn("incomplete", reason)
                self.assertIn("rev.cpp.o", reason)
                missing_obj.parent.mkdir(parents=True)
                missing_obj.write_text("")
                with patch.object(module, "base_merge", return_value=None):
                    self.assertEqual(module.stale_build("origin/rust-migration"), "")

    def test_compile_check_runs_queued_prefix_and_clears_stale_queue(self) -> None:
        module = tool("compile-check")
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory) / "compile-check"
            queues = out / "queues"
            queues.mkdir(parents=True)
            (out / "logs").mkdir(parents=True)
            bad = Path(directory) / "bad.cpp"
            bad.write_text("#error queued failure\n")
            good = Path(directory) / "good.cpp"
            good.write_text("int ok = 1;\n")
            stale_queue = queues / "comp.jsonl"
            stale_queue.write_text(
                json.dumps(
                    {
                        "argv": ["c++", "-fsyntax-only", str(bad)],
                        "cwd": directory,
                        "log": str(out / "stale.log"),
                    }
                )
                + "\n"
            )
            script = (
                "import json, os, sys; from pathlib import Path\n"
                "with Path(os.environ['PROBE_COMPILE_QUEUE']).open('a') as handle:\n"
                "    handle.write(json.dumps({'argv': json.loads(sys.argv[2]), "
                "'cwd': sys.argv[3], 'log': sys.argv[4]}) + '\\n')\n"
                "sys.exit(int(sys.argv[5]))\n"
            )
            cmd_ok = [
                sys.executable,
                "-c",
                script,
                "--comparison",
                json.dumps(["c++", "-fsyntax-only", str(good)]),
                directory,
                str(out / "good.log"),
                "0",
            ]
            # First run must discard the stale queued `#error` command.
            with patch.object(module, "OUT", out):
                early, queued, _ = module._collect_comparisons([("comp", cmd_ok)], {})
            self.assertEqual(early, [])
            self.assertEqual(len(queued), 1)
            self.assertEqual(queued[0][1][-1], str(good))
            # A comparison that queues `#error` and then exits MISSING (5) must
            # still execute the queued prefix and surface FAILED (3).
            bad_cmd = [
                sys.executable,
                "-c",
                script,
                "--comparison",
                json.dumps(["c++", "-fsyntax-only", str(bad)]),
                directory,
                str(out / "bad.log"),
                str(module.MISSING),
            ]
            with (
                patch.object(module, "OUT", out),
                patch.object(module, "BUILD", Path(directory)),
                patch.object(
                    module.migration,
                    "candidate_lock",
                    lambda *_a, **_kw: nullcontext(),
                ),
            ):
                results, _ = module._run_jobs([("comp", bad_cmd)], {}, {})
            codes = {name: code for name, code, _ in results}
            self.assertEqual(codes["comp"], module.MISSING)
            self.assertIn(module.FAILED, codes.values())

    def test_split_compile_only_splits_multi_tu_and_keeps_x_whole(self) -> None:
        import probe

        self.assertEqual(
            probe.split_compile_only(
                ["g++", "-std=c++20", "-O0", "a.cpp", "b.cpp", "-fsyntax-only"]
            ),
            [
                ["g++", "-std=c++20", "-O0", "-fsyntax-only", "a.cpp"],
                ["g++", "-std=c++20", "-O0", "-fsyntax-only", "b.cpp"],
            ],
        )
        with_x = ["g++", "-x", "c++", "a.cpp", "b.cpp", "-fsyntax-only"]
        self.assertEqual(probe.split_compile_only(with_x), [with_x])


if __name__ == "__main__":
    unittest.main()
