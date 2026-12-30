#!/usr/bin/env python3
"""Exercise bounded validation, lock coordination, and runtime capture."""

import contextlib
import datetime
import inspect
import io
import itertools
import json
import os
import queue
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from collections.abc import Callable, Generator
from dataclasses import replace
from pathlib import Path
from types import SimpleNamespace
from typing import IO, Any, cast
from unittest.mock import call, patch

import validation_execution
from simulation import configuration, core, game
from validation_execution import file_lock, run_logged

import migration

TOOLS = Path(__file__).resolve().parent

# These tests hold slots of their own: the agent's scope keeps its CPU weight.
os.environ[validation_execution.WEIGHT_VARIABLE] = "0"


def running(pid: int) -> bool:
    """Return whether pid exists and is not a zombie; a reaped pid has exited."""
    try:
        state = Path(f"/proc/{pid}/stat").read_text()
    except (FileNotFoundError, ProcessLookupError):
        return False
    return state.split(") ", 1)[1][0] != "Z"


def ready_clock(log: Path, lines: int, limit: float = 30.0) -> SimpleNamespace:
    """Stand in for `run_logged`'s `time`, with a clock that starts at child readiness.

    The clock reads zero until the log holds `lines` lines, so a timeout or
    heartbeat window counts from the child's readiness, not from interpreter
    startup under host load. After `limit` real seconds without readiness it
    reports the real elapsed time, so a child that never becomes ready still
    times out and fails the test's log assertion.
    """
    real = time.monotonic
    origin = real()
    ready: list[float] = []

    def monotonic() -> float:
        now = real()
        if not ready:
            try:
                text = log.read_text()
            except FileNotFoundError:
                text = ""
            if len(text.splitlines()) < lines:
                return 0.0 if now - origin < limit else now - origin
            ready.append(now)
        return now - ready[0]

    return SimpleNamespace(monotonic=monotonic)


class HeartbeatSignal(io.StringIO):
    """Captured driver output that marks a file once a heartbeat line is written."""

    def __init__(self, marker: Path) -> None:
        super().__init__()
        self.marker = marker

    def write(self, text: str) -> int:
        written = super().write(text)
        if ": running " in text:
            self.marker.touch()
        return written


class ExecutionTests(unittest.TestCase):
    def test_package_module_import_needs_no_pythonpath(self) -> None:
        subprocess.run(
            [
                sys.executable,
                "-c",
                "from tools.simulation import core; import migration; assert core.file_lock and migration.COMMON_LOCAL",
            ],
            cwd=TOOLS.parent,
            env=dict(os.environ, PYTHONPATH=""),
            check=True,
        )

    def capture(
        self, script: str, directory: str, phase: str, **options: bool
    ) -> tuple[int, Path, str]:
        log, output = Path(directory) / f"{phase}.log", io.StringIO()
        with contextlib.redirect_stdout(output):
            code = run_logged(
                [sys.executable, "-c", script],
                cwd=directory,
                env=None,
                log=log,
                phase=phase,
                heartbeat=0.02,
                **options,
            )
        return code, log, output.getvalue()

    def test_quiet_child_reports_heartbeat_and_failure(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            # The quiet child exits only after the driver has reported a heartbeat
            # (bounded at 30 s), so the claim holds however the host schedules it.
            log, marker = Path(directory) / "quiet.log", Path(directory) / "heartbeat"
            output = HeartbeatSignal(marker)
            script = (
                "import os,time; deadline=time.monotonic()+30\n"
                + f"while not os.path.exists({str(marker)!r}) and time.monotonic()<deadline: time.sleep(.01)\n"
                + "print('retained'); raise SystemExit(7)"
            )
            with contextlib.redirect_stdout(output):
                code = run_logged(
                    [sys.executable, "-c", script],
                    cwd=directory,
                    env=None,
                    log=log,
                    phase="quiet",
                    heartbeat=0.02,
                )
            self.assertEqual(code, 7)
            self.assertEqual(log.read_text(), "retained\n")
            for expected in ("quiet: running", str(log), "exit 7"):
                self.assertIn(expected, output.getvalue())

    def test_streaming_preserves_split_utf8_and_complete_log(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            code, log, output = self.capture(
                "import os,time; os.write(1,b'\\xe2'); time.sleep(.08); os.write(1,b'\\x82\\xac\\n')",
                directory,
                "stream",
                stream=True,
            )
            self.assertEqual(code, 0)
            self.assertEqual(log.read_text(), "€\n")
            self.assertIn("€\n", output)
            self.assertNotIn("�", output)

    def test_timeout_reaps_child_and_retains_output(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "timeout.log"
            supervisors: list[subprocess.Popen[bytes]] = []
            popen = cast("Callable[..., subprocess.Popen[bytes]]", subprocess.Popen)

            def recorded(*args: object, **kwargs: object) -> subprocess.Popen[bytes]:
                supervisors.append(popen(*args, **kwargs))
                return supervisors[-1]

            # The 0.09 s timeout counts from the child's `started` line.
            with (
                contextlib.redirect_stdout(io.StringIO()),
                patch.object(validation_execution, "time", ready_clock(log, 1)),
                patch.object(validation_execution.subprocess, "Popen", recorded),
            ):
                with self.assertRaises(subprocess.TimeoutExpired):
                    run_logged(
                        [
                            sys.executable,
                            "-c",
                            "import time; print('started', flush=True); time.sleep(20)",
                        ],
                        cwd=directory,
                        env=None,
                        log=log,
                        phase="timeout",
                        heartbeat=0.03,
                        timeout=0.09,
                    )
            self.assertEqual(log.read_text(), "started\n")
            # run_logged waited on its supervisor before raising: it is reaped (#847).
            self.assertEqual(len(supervisors), 1)
            self.assertIsNotNone(supervisors[0].returncode)

    @unittest.skipUnless(sys.platform == "linux", "Linux descendant process state")
    def test_killed_driver_group_or_timeout_leaves_no_running_descendants(self) -> None:
        signals = (signal.SIGTERM, signal.SIGHUP, signal.SIGKILL, None)
        for index, killed in enumerate(signals * 2):
            with (
                self.subTest(signal=killed),
                tempfile.TemporaryDirectory() as directory,
            ):
                log = Path(directory) / "descendant.log"
                child = "import os,signal,time; signal.signal(signal.SIGTERM,signal.SIG_IGN); print(os.getpid(),flush=True); time.sleep(60)"
                command = (
                    "import os,subprocess,sys,time; print(os.getpid(),flush=True); "
                    + f"subprocess.Popen([sys.executable,'-c',{child!r}]); time.sleep(60)"
                )
                # In the timeout case the driver's 0.5 s timeout counts from both
                # descendants having logged their pids.
                driver = (
                    "import time\nfrom pathlib import Path\nfrom types import SimpleNamespace\n"
                    + inspect.getsource(ready_clock)
                    + "import validation_execution\n"
                    + f"validation_execution.time = ready_clock(Path({str(log)!r}), 2)\n"
                    + f"validation_execution.run_logged({[sys.executable, '-c', command]!r},cwd={directory!r},env=None,log={str(log)!r},phase='kill',timeout={None if killed else 0.5!r})"
                )
                process = subprocess.Popen(
                    [sys.executable, "-c", driver],
                    cwd=TOOLS,
                    start_new_session=True,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )
                descendants: list[int] = []
                try:
                    deadline = time.monotonic() + 30
                    while not log.exists() or len(log.read_text().splitlines()) < 2:
                        if time.monotonic() >= deadline:
                            self.fail("descendants did not start")
                        time.sleep(0.01)
                    descendants = list(map(int, log.read_text().splitlines()))
                    if killed:
                        (os.killpg if index < len(signals) else os.kill)(
                            process.pid, killed
                        )
                    process.wait(timeout=30)
                    for descendant in descendants:
                        while running(descendant):
                            if time.monotonic() >= deadline:
                                self.fail(
                                    f"descendant {descendant} survived driver death"
                                )
                            time.sleep(0.01)
                finally:
                    process.kill() if process.poll() is None else None
                    process.wait()
                    for descendant in descendants:
                        try:
                            os.kill(descendant, signal.SIGKILL)
                        except ProcessLookupError:
                            pass

    @unittest.skipUnless(os.name == "posix", "POSIX cross-process locks")
    def test_wait_reports_holder_and_releases(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            lock = Path(directory) / "held.lock"
            script = (
                "from validation_execution import file_lock; import sys; "
                "\nwith file_lock(sys.argv[1], heartbeat=.03, label='child'): print('entered', flush=True)"
            )
            with file_lock(lock, label="parent"):
                child = subprocess.Popen(
                    [sys.executable, "-c", script, str(lock)],
                    cwd=TOOLS,
                    stdout=subprocess.PIPE,
                    text=True,
                )
                line = cast(IO[str], child.stdout).readline()
                self.assertIn("waiting", line)
                self.assertIn(f'"pid": {os.getpid()}', line)
                self.assertIn('"label": "parent"', line)
                self.assertIsNone(child.poll())
            with child:
                remaining = cast(IO[str], child.stdout).read()
                self.assertEqual(child.wait(timeout=5), 0)
            self.assertIn("acquired", remaining)
            self.assertIn("entered", remaining)
            self.assertEqual(
                list(lock.with_name(lock.name + ".holders").glob("*.json")), []
            )


class RuntimeTests(unittest.TestCase):
    def initialize_repo(self, root: Path) -> None:
        for arguments in (
            ("init", "-q"),
            ("config", "user.email", "test@example.invalid"),
            ("config", "user.name", "Fixture"),
        ):
            subprocess.run(["git", "-C", str(root), *arguments], check=True)
        (root / ".gitignore").write_text(".local/\nbuild-rust/\nreference-build/\n")
        (root / "source").write_text("initial")
        subprocess.run(
            ["git", "-C", str(root), "add", "source", ".gitignore"], check=True
        )
        subprocess.run(
            ["git", "-C", str(root), "commit", "-qm", "Add: Fixture"], check=True
        )

    @unittest.skipUnless(os.name == "posix", "POSIX cross-process locks")
    def test_capture_waits_for_build_and_copies_completed_runtime(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build = root / "build"
            build.mkdir()
            binary = build / "openttd-rust"
            binary.write_text("old")
            (build / "CMakeCache.txt").write_text("configuration")
            script = (
                "from simulation.core import copy_runtime; from pathlib import Path; import sys; "
                "copy_runtime(Path(sys.argv[1]),Path(sys.argv[2]),Path(sys.argv[3]),candidate=True)"
            )
            with migration.candidate_lock(build):
                child = subprocess.Popen(
                    [
                        sys.executable,
                        "-c",
                        script,
                        str(build),
                        str(binary),
                        str(root / "frozen"),
                    ],
                    cwd=TOOLS,
                    stdout=subprocess.PIPE,
                    text=True,
                )
                self.assertIn(
                    "candidate capture: waiting", cast(IO[str], child.stdout).readline()
                )
                self.assertFalse((root / "frozen").exists())
                binary.write_text("new")
            with child:
                cast(IO[str], child.stdout).read()
                self.assertEqual(child.wait(timeout=5), 0)
            self.assertEqual((root / "frozen/openttd-rust").read_text(), "new")

    def test_direct_game_call_initializes_clone_lock(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            with (
                patch.object(
                    configuration,
                    "_current",
                    replace(
                        configuration.configuration(), common_local=Path(directory)
                    ),
                ),
                patch.object(game, "GAME_LOCK", None),
            ):
                with core.game_slot():
                    self.assertTrue((Path(directory) / "simulation-game.lock").exists())

    @unittest.skipUnless(os.name == "posix", "POSIX cross-process locks")
    def test_benchmark_enters_while_another_shared_game_is_running(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            lock = Path(directory) / "simulation-game.lock"
            script = (
                "from simulation import core, game, configuration; from pathlib import Path; import sys\n"
                "game.GAME_LOCK = Path(sys.argv[1])\n"
                "with core.game_slot(): print('entered', flush=True)\n"
            )
            with file_lock(lock, shared=True, label="ordinary game"):
                with subprocess.Popen(
                    [sys.executable, "-c", script, str(lock)],
                    cwd=TOOLS,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    text=True,
                ) as child:
                    try:
                        output, errors = child.communicate(timeout=5)
                    finally:
                        if child.poll() is None:
                            child.kill()
                            child.communicate(timeout=5)
                    self.assertEqual(child.returncode, 0, errors)
                    self.assertIn("entered", output)
            self.assertEqual(
                list(lock.with_name(lock.name + ".holders").glob("*.json")), []
            )


# A process that holds a build slot until its stdin closes, printing when it
# has one; with `fork`, it first starts a child that inherits the slot's
# descriptor and lives until it is killed.
SLOT_HOLDER = """
import os, subprocess, sys
from validation_execution import build_slot
with build_slot(sys.argv[1], label=sys.argv[2], heartbeat=.05) as slot:
    child = None
    if sys.argv[3:] == ["fork"]:
        child = subprocess.Popen(
            [sys.executable, "-c", "import time; time.sleep(120)"],
            pass_fds=(slot.fileno,), start_new_session=True,
        )
        print("child", child.pid, flush=True)
    print("held", os.environ["OPENTTD_BUILD_SLOT"], slot.waited, flush=True)
    sys.stdin.read()
"""


# Holds a build slot while run_logged supervises a command that writes its pid
# to the log at argv[2] and sleeps.
SUPERVISED_DRIVER = """
import sys
from validation_execution import build_slot, run_logged
with build_slot(sys.argv[1], label="driver"):
    run_logged(
        [sys.executable, "-c", "import os, time; print(os.getpid(), flush=True); time.sleep(120)"],
        cwd=None, env=None, log=sys.argv[2], phase="build",
    )
"""
# Seconds a slot test waits for a line or a lock before it fails.
LINE_SECONDS = 30


@unittest.skipUnless(os.name == "posix", "POSIX cross-process locks")
class BuildSlotTests(unittest.TestCase):
    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.slots = Path(directory.name)
        self.lines: dict[int, queue.Queue[str]] = {}
        self.environment = {
            key: value
            for key, value in os.environ.items()
            if key != validation_execution.SLOT_VARIABLE
        }

    def holder(self, label: str, *extra: str) -> subprocess.Popen[str]:
        process = subprocess.Popen(
            [sys.executable, "-c", SLOT_HOLDER, str(self.slots), label, *extra],
            cwd=TOOLS,
            env=self.environment,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
        )
        self.addCleanup(self.end, process)
        # Lines arrive through a reader thread, so a read that never comes
        # fails the test at its deadline instead of hanging it.
        lines: queue.Queue[str] = queue.Queue()
        self.lines[process.pid] = lines
        threading.Thread(
            target=lambda: [lines.put(line) for line in cast(IO[str], process.stdout)],
            daemon=True,
        ).start()
        return process

    @staticmethod
    def end(process: subprocess.Popen[Any]) -> None:
        if process.poll() is None:
            process.kill()
        process.wait()
        for stream in (process.stdin, process.stdout):
            if stream:
                stream.close()

    @staticmethod
    def kill(pid: int, number: int = signal.SIGKILL) -> None:
        with contextlib.suppress(ProcessLookupError):
            os.kill(pid, number)

    def line(self, process: subprocess.Popen[str], deadline: float = 0) -> str:
        """The process's next line, by a deadline shared with the caller's
        other reads, or LINE_SECONDS from now."""
        deadline = deadline or time.monotonic() + LINE_SECONDS
        try:
            return self.lines[process.pid].get(
                timeout=max(0.0, deadline - time.monotonic())
            )
        except queue.Empty:
            self.fail(f"no line from process {process.pid} by its deadline")

    def locked(self, path: Path) -> bool:
        """Whether another process holds the lock file at path."""
        import fcntl

        with path.open("a+b") as handle:
            try:
                fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                return True
            fcntl.flock(handle, fcntl.LOCK_UN)
            return False

    def until_free(self, path: Path) -> None:
        deadline = time.monotonic() + LINE_SECONDS
        while self.locked(path):
            self.assertLess(time.monotonic(), deadline, f"{path} stayed held")
            time.sleep(0.05)

    def test_two_holders_each_get_a_slot_at_once(self) -> None:
        first, second = self.holder("first"), self.holder("second")
        held = {self.line(first).split()[1], self.line(second).split()[1]}
        self.assertEqual(
            held, {str(self.slots / f"build-slot-{n}.lock") for n in (1, 2)}
        )

    def test_third_waits_naming_the_holders_until_one_releases(self) -> None:
        first, second = self.holder("first run"), self.holder("second run")
        self.line(first), self.line(second)
        third = self.holder("third run")
        waiting = self.line(third)
        self.assertIn("third run: waiting", waiting)
        self.assertIn("first run", waiting)
        self.assertIn("second run", waiting)
        self.assertIsNone(third.poll())
        cast(IO[str], first.stdin).close()
        self.assertEqual(first.wait(timeout=10), 0)
        deadline = time.monotonic() + LINE_SECONDS
        lines = [self.line(third, deadline)]
        while not lines[-1].startswith("held "):  # any number of waiting lines
            lines.append(self.line(third, deadline))
        self.assertTrue(any("third run: got build-slot-" in line for line in lines))
        # The wait is kept beside the slots, and the uncontended runs log none.
        log = self.slots / validation_execution.WAITS
        (entry,) = [json.loads(line) for line in log.read_text().splitlines()]
        self.assertEqual(entry["label"], "third run")
        self.assertRegex(entry["slot"], r"^build-slot-[12]$")
        with log.open("a") as broken:
            broken.write('{"at": "2026-12-2\n[]\n')
        day = datetime.timedelta(days=1)
        now = datetime.datetime.now(datetime.timezone.utc)
        since = validation_execution.waits_since
        self.assertEqual(since(self.slots, now - day), [entry["seconds"]])
        self.assertEqual(since(self.slots, now + day), [])

    def waiting(self, count: int) -> list[str]:
        """The labels of the live waiters in order, once there are COUNT."""
        deadline = time.monotonic() + LINE_SECONDS
        while len(found := validation_execution.waiters(self.slots)) != count:
            self.assertLess(time.monotonic(), deadline, found)
            time.sleep(0.02)
        return [waiter.label for waiter in found]

    def queued(
        self, label: str, request: str, lane: Path | None = None
    ) -> subprocess.Popen[str]:
        """A process that waits for a slot, or the lane if given one, with the
        given Request arguments, prints `held` once it has it and holds it
        until its input ends."""
        code = (
            "import sys; from pathlib import Path\n"
            "from validation_execution import Request, build_slot\n"
            "lane = Path(sys.argv[3]) if sys.argv[3:] else None\n"
            "with build_slot(sys.argv[1], label=sys.argv[2], heartbeat=60, "
            f"request=Request({request})._replace(lane=lane)):\n"
            "    print('held', flush=True); sys.stdin.read()\n"
        )
        process = subprocess.Popen(
            [
                sys.executable,
                "-c",
                code,
                str(self.slots),
                label,
                *([str(lane)] if lane else []),
            ],
            cwd=TOOLS,
            env=self.environment,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
        )
        self.addCleanup(self.end, process)
        return process

    def test_waiters_are_served_reviewed_then_preflights_then_the_longest(
        self,
    ) -> None:
        holders = [self.holder("first"), self.holder("second")]
        for holder in holders:
            self.line(holder)
        yes, no = (
            f"reviewed=[{sys.executable!r}, '-c', 'raise SystemExit({code})']"
            for code in (0, 1)
        )
        waiting = {
            label: self.queued(label, request)
            for label, request in (
                ("new build", "since=300"),
                ("old build", f"since=100, {no}"),
                ("new preflight", "True, 400"),
                ("old preflight", "True, 200"),
                ("reviewed build", f"since=500, {yes}"),
                ("killed", "True, 1"),
            )
        }
        self.waiting(6)
        waiting["killed"].kill()
        waiting["killed"].wait()
        order = [
            "reviewed build",
            "old preflight",
            "new preflight",
            "old build",
            "new build",
        ]
        deadline = time.monotonic() + LINE_SECONDS
        while self.waiting(5) != order:  # until the review's answer is in
            self.assertLess(time.monotonic(), deadline)
            time.sleep(0.02)
        # One slot goes round, and each holder is the next in order.
        cast(IO[str], holders[0].stdin).close()
        holders[0].wait(LINE_SECONDS)
        for index, label in enumerate(order):
            self.assertEqual(self.waiting(4 - index), order[index + 1 :])
            output = cast(IO[str], waiting[label].stdout)
            # A wait of under a second prints nothing before it.
            self.assertIn("held\n", iter(output.readline, ""))
            self.end(waiting[label])

    def test_the_lane_serves_the_same_order_and_a_busy_run_keeps_its_place(
        self,
    ) -> None:
        def turn(
            pid: int, preflight: bool, reviewed: bool, lane: bool
        ) -> validation_execution._Turn:
            request = validation_execution.Request(preflight, float(pid))
            made = validation_execution._Turn(self.slots, str(pid), request, lane)
            made.waiter = made.waiter._replace(pid=pid, unreviewed=not reviewed)
            made.join()
            self.addCleanup(made.leave)
            return made

        plain = turn(1, True, False, True)
        reviewed = turn(2, True, True, True)
        build = turn(3, False, False, False)
        everyone = (plain, reviewed, build)
        self.assertEqual([t.first() for t in everyone], [False, True, False])
        self.assertEqual([t.first_in_lane() for t in everyone[:2]], [False, True])
        reviewed.start_lane()
        # The next preflight may have any free slot; the build leaves it one.
        self.assertEqual([t.first() for t in everyone], [True, True, False])
        self.assertEqual([t.reserved() for t in everyone], [0, 0, 1])
        plain.leave()
        self.assertEqual((build.first(), build.reserved()), (True, 1))
        reviewed.leave()
        self.assertEqual((build.first(), build.reserved()), (True, 0))

    def test_a_build_leaves_one_free_slot_to_each_busy_run_before_it(self) -> None:
        request = validation_execution.Request

        def busy(pid: int) -> None:
            """Another process's preflight in its early Rust checks."""
            turn = validation_execution._Turn(
                self.slots, "busy", request(True, 1.0), lane=True
            )
            turn.waiter = turn.waiter._replace(pid=pid)
            turn.start_lane()
            self.addCleanup(turn.leave)

        def tried(asked: validation_execution.Request) -> bool:
            with validation_execution.try_build_slot(
                self.slots, label="now", request=asked
            ) as slot:
                return slot is not None

        build, preflight = request(), request(True, 2.0)
        with patch.dict(os.environ, self.environment, clear=True):
            busy(1)
            self.assertTrue(tried(build))
            holder = self.holder("one slot")
            self.line(holder)
            self.assertFalse(tried(build))
            self.assertTrue(tried(preflight))
            # The free slot it looked at is free again, and it takes one of two.
            waiting = self.queued("build", "")
            self.waiting(2)
            time.sleep(0.5)  # many polls of the free slot
            self.assertEqual(len(self.waiting(2)), 2)
            self.end(holder)
            output = cast(IO[str], waiting.stdout)
            self.assertIn("held\n", iter(output.readline, ""))
            self.end(waiting)
            busy(2)
            self.assertFalse(tried(build))
            self.assertTrue(tried(preflight))

    def test_a_free_lane_waits_for_the_first_waiter(self) -> None:
        for holder in (self.holder("first"), self.holder("second")):
            self.line(holder)
        turn = validation_execution._Turn(
            self.slots, "ahead", validation_execution.Request(True, 1.0), lane=True
        )
        turn.join()
        self.addCleanup(turn.leave)
        lane = self.slots / "lane"
        behind = self.queued("behind", "True, 2", lane)
        self.assertEqual(self.waiting(2), ["ahead", "behind"])
        time.sleep(0.5)  # many polls of a free lane
        self.assertFalse(self.locked(lane / "build-slot-1.lock"))
        turn.leave()
        output = cast(IO[str], behind.stdout)
        self.assertIn("held\n", iter(output.readline, ""))
        self.assertTrue(self.locked(lane / "build-slot-1.lock"))

    def test_a_waiter_takes_the_lane_or_a_slot_whichever_is_free_first(self) -> None:
        holders = [self.holder("first"), self.holder("second")]
        for holder in holders:
            self.line(holder)
        lane = self.slots / "lane"

        def hold() -> contextlib.AbstractContextManager[
            validation_execution.Slot | None
        ]:
            os.environ.pop(validation_execution.SLOT_VARIABLE, None)
            return validation_execution.build_slot(
                self.slots, label="x", request=validation_execution.Request(lane=lane)
            )

        with patch.dict(os.environ, self.environment, clear=True):
            with hold() as slot:
                self.assertTrue(cast(validation_execution.Slot, slot).lane)
                self.assertFalse(cast(validation_execution.Slot, slot).reviewed)
                (waiter,) = validation_execution.waiters(self.slots)
                self.assertTrue(waiter.busy)
                self.assertTrue(waiter.unreviewed)
            # What an earlier wait knew of the review places this one, and comes back.
            known = validation_execution.Request(was_reviewed=True, lane=lane)
            os.environ.pop(validation_execution.SLOT_VARIABLE, None)
            with validation_execution.build_slot(
                self.slots, label="x", request=known
            ) as slot:
                self.assertTrue(cast(validation_execution.Slot, slot).reviewed)
                (waiter,) = validation_execution.waiters(self.slots)
                self.assertFalse(waiter.unreviewed)
            # It keeps its place until it waits for a slot, and then has only one.
            (waiter,) = validation_execution.waiters(self.slots)
            self.assertTrue(waiter.busy)
            cast(IO[str], holders[0].stdin).close()
            holders[0].wait(LINE_SECONDS)
            with hold() as slot:
                self.assertFalse(cast(validation_execution.Slot, slot).lane)
                self.assertEqual(validation_execution.waiters(self.slots), [])

    def test_a_run_leaving_the_lane_joins_again_before_it_gives_up_its_place(
        self,
    ) -> None:
        for holder in (self.holder("first"), self.holder("second")):
            self.line(holder)
        request = validation_execution.Request(True, 1.0, lane=self.slots / "lane")
        seen: list[list[bool]] = []

        class Turn(validation_execution._Turn):
            def leave(self) -> None:
                found = validation_execution.waiters(self.directory)
                seen.append([waiter.busy for waiter in found])
                super().leave()

        with (
            patch.dict(os.environ, self.environment, clear=True),
            patch.object(validation_execution, "_Turn", Turn),
        ):
            with validation_execution.build_slot(
                self.slots, label="x", request=request
            ):
                pass
            self.assertEqual(seen, [])
            with validation_execution.build_slot(
                self.slots, label="x", request=request
            ):
                self.assertEqual(seen, [[False, True]])
            validation_execution.leave_kept()
        self.assertEqual(validation_execution.waiters(self.slots), [])

    def test_a_run_overtaken_as_it_locks_a_slot_gives_it_back(self) -> None:
        answers = [True, False, True, True]
        with (
            patch.dict(os.environ, self.environment, clear=True),
            patch.object(validation_execution._Turn, "first", side_effect=answers),
            patch.object(
                validation_execution,
                "_acquire_first",
                side_effect=validation_execution._acquire_first,
            ) as acquired,
            validation_execution.build_slot(self.slots, label="x"),
        ):
            self.assertEqual(acquired.call_count, 2)

    def test_a_run_that_cannot_wait_leaves_a_free_slot_to_an_earlier_waiter(
        self,
    ) -> None:
        request = validation_execution.Request
        turn = validation_execution._Turn(self.slots, "waiter", request(True, 1.0))
        turn.waiter = turn.waiter._replace(pid=1)  # another process's
        turn.join()
        self.addCleanup(turn.leave)
        with patch.dict(os.environ, self.environment, clear=True):
            for asked, taken in ((request(True), False), (request(True, 0.5), True)):
                with validation_execution.try_build_slot(
                    self.slots, label="now", request=asked
                ) as slot:
                    self.assertEqual(slot is not None, taken)

    def test_a_holder_raises_its_scopes_weight_until_no_run_there_holds(self) -> None:
        name = "t3code-claude-1a2b.scope"
        group = self.slots / "cgroup"
        request = validation_execution.Request(weigh=True)
        environment = {
            key: value
            for key, value in self.environment.items()
            if key != validation_execution.WEIGHT_VARIABLE
        }
        with (
            patch.dict(os.environ, environment, clear=True),
            patch.object(validation_execution, "CGROUP", group),
            patch.object(validation_execution, "set_weight") as weight,
        ):

            def hold(
                asked: validation_execution.Request = request,
            ) -> contextlib.AbstractContextManager[validation_execution.Slot | None]:
                os.environ.pop(validation_execution.SLOT_VARIABLE, None)
                return validation_execution.build_slot(
                    self.slots, label="x", request=asked
                )

            for line in (
                "0::/user.slice/app-1.scope\n",
                f"4:cpu:/{name}\n0::/{name}\n",  # not cgroup v2 alone
            ):
                group.write_text(line)
                with hold():
                    pass
            group.write_text(f"0::/agents.slice/{name}\n")
            with hold(validation_execution.Request()):
                pass
            with patch.dict(os.environ, {validation_execution.WEIGHT_VARIABLE: "0"}):
                with hold():
                    pass
            weight.assert_not_called()
            # Two runs of one agent: the first to end leaves the weight.
            with hold():
                with hold():
                    pass
                self.assertNotIn(call(name, ""), weight.mock_calls)
            raised = call(name, validation_execution.WEIGHT)
            self.assertEqual(weight.mock_calls, [raised, raised, call(name, "")])
            # A killed holder's weight is unset by the slot's next holder.
            weight.reset_mock()
            record = self.slots / "build-slot-1.lock.holders/killed.json"
            record.write_text(
                json.dumps(
                    {
                        "pid": 2**22 + 1,
                        "host": socket.gethostname(),
                        "label": "killed",
                        "mode": "exclusive",
                        "started_at": 1.0,
                        "scope": "t3code-claude-dead.scope",
                    }
                )
            )
            with hold(validation_execution.Request()):
                weight.assert_called_once_with("t3code-claude-dead.scope", "")

    @unittest.skipIf(os.name == "nt", "scopes and their weights are systemd's")
    def test_a_weighted_run_resets_the_weight_as_it_leaves_or_is_killed(self) -> None:
        name = "t3code-claude-1a2b.scope"
        (self.slots / "cgroup").write_text(f"0::/agents.slice/{name}\n")
        log = self.slots / "systemctl.log"
        fake = self.slots / "bin/systemctl"
        fake.parent.mkdir()
        fake.write_text(f'#!/bin/sh\nfor last; do :; done\necho "$last" >> {log}\n')
        fake.chmod(0o755)
        lane = self.slots / "lane"
        code = (
            "import sys; from pathlib import Path\n"
            "import validation_execution as v\n"
            "slots = Path(sys.argv[1]); v.CGROUP = slots / 'cgroup'\n"
            "request = v.Request(weigh=True, lane=slots / 'lane')\n"
            "with v.weighted(slots) if sys.argv[2:] else "
            "v.build_slot(slots, label='x', request=request):\n"
            "    print('held', flush=True); sys.stdin.read()\n"
        )
        environment = self.environment | {
            "PATH": f"{fake.parent}{os.pathsep}{os.environ['PATH']}"
        }
        del environment[validation_execution.WEIGHT_VARIABLE]
        raised = f"CPUWeight={validation_execution.WEIGHT}"

        def run(kill: bool, alone: bool) -> list[str]:
            """The weights set by a run that waits, then is killed or leaves."""
            log.unlink(missing_ok=True)
            process = subprocess.Popen(
                [sys.executable, "-c", code, str(self.slots), *["alone"] * alone],
                cwd=TOOLS,
                env=environment,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                text=True,
                start_new_session=True,
            )
            self.addCleanup(self.end, process)
            self.assertIn("held\n", iter(cast(IO[str], process.stdout).readline, ""))
            self.assertEqual(log.read_text().split(), [raised])
            if kill:
                # Not reaped yet, so its PID still answers.
                os.killpg(process.pid, signal.SIGKILL)
            else:
                cast(IO[str], process.stdin).close()
            records = self.slots / f"{validation_execution.WEIGHTED}.holders"
            deadline = time.monotonic() + LINE_SECONDS
            while list(records.iterdir()) or len(log.read_text().split()) < 2:
                if time.monotonic() > deadline:
                    break
                time.sleep(0.02)
            process.wait(LINE_SECONDS)
            return log.read_text().split()

        for kill in (False, True):
            with self.subTest(kill=kill):
                self.assertEqual(run(kill, alone=True), [raised, "CPUWeight="])
        for holder in (self.holder("first"), self.holder("second")):
            self.line(holder)
        # In the lane of early Rust checks, with both slots held.
        self.assertEqual(run(False, alone=False), [raised, "CPUWeight="])
        self.assertFalse(self.locked(lane / "build-slot-1.lock"))

    def test_a_weighted_run_leaves_the_weight_to_a_slot_holder_of_its_scope(
        self,
    ) -> None:
        name = "t3code-claude-1a2b.scope"
        slot = self.slots / "build-slot-1.lock"
        slot.touch()
        slot.with_name(slot.name + ".holders").mkdir()
        with (
            patch.object(validation_execution, "set_weight") as weight,
            patch("sys.stdin", io.StringIO()),
        ):
            with validation_execution.holding(slot, "x", False, name):
                validation_execution.reset_weight(self.slots, name, "1")
            weight.assert_not_called()
            # Nor does a slot holder unset it under a weighted run.
            weighted = self.slots / validation_execution.WEIGHTED
            weighted.with_name(weighted.name + ".holders").mkdir()
            with validation_execution.holding(weighted, "x", True, name):
                validation_execution.unweigh(self.slots, name)
            weight.assert_not_called()
            validation_execution.unweigh(self.slots, name)
            weight.assert_called_once_with(name, "")

    def test_a_lone_run_prints_nothing_and_waits_nothing(self) -> None:
        output = io.StringIO()
        # A clock that moves five seconds a read: a slow but uncontended lock
        # still waited for nothing.
        clock = itertools.count(0, 5)
        with (
            patch.dict(os.environ, self.environment, clear=True),
            contextlib.redirect_stdout(output),
            patch.object(validation_execution.time, "monotonic", lambda: next(clock)),
        ):
            with validation_execution.build_slot(self.slots, label="lone") as slot:
                self.assertIsNotNone(slot)
                self.assertEqual(cast(validation_execution.Slot, slot).waited, 0)
                self.assertIn(validation_execution.SLOT_VARIABLE, os.environ)
            self.assertNotIn(validation_execution.SLOT_VARIABLE, os.environ)
        self.assertEqual(output.getvalue(), "")

    def test_killed_holder_frees_its_slot_only_when_its_child_exits(self) -> None:
        killed, other = self.holder("killed", "fork"), self.holder("other")
        child = int(self.line(killed).split()[1])
        self.addCleanup(self.kill, child)
        self.line(killed), self.line(other)
        killed.kill()
        killed.wait()
        third = self.holder("third")
        waiting = self.line(third)
        self.assertIn("third: waiting", waiting)
        # The killed holder's label stays while its child keeps the slot.
        self.assertIn("killed", waiting)
        # The child holds the killed holder's slot; ending it frees the slot.
        os.kill(child, signal.SIGKILL)
        deadline = time.monotonic() + LINE_SECONDS
        line = self.line(third, deadline)
        while line.startswith("third: waiting"):
            line = self.line(third, deadline)
        self.assertIn("third: got build-slot-", line)

    @unittest.skipUnless(sys.platform.startswith("linux"), "reads /proc")
    def test_a_supervised_command_keeps_its_killed_drivers_slot(self) -> None:
        log = self.slots / "build.log"
        driver = subprocess.Popen(
            [sys.executable, "-c", SUPERVISED_DRIVER, str(self.slots), str(log)],
            cwd=TOOLS,
            env=self.environment,
            stdout=subprocess.DEVNULL,
        )
        self.addCleanup(self.end, driver)
        deadline = time.monotonic() + LINE_SECONDS
        while not (log.exists() and log.read_text().strip()):
            self.assertLess(time.monotonic(), deadline, "the command never started")
            time.sleep(0.05)
        command = int(log.read_text().split()[0])
        self.addCleanup(self.kill, command)
        supervisor = int(
            Path(f"/proc/{command}/stat").read_text().split(") ")[1].split()[1]
        )
        self.addCleanup(self.kill, supervisor)
        slot = self.slots / "build-slot-1.lock"
        # Paused, the supervisor has not yet seen its driver end.
        os.kill(supervisor, signal.SIGSTOP)
        driver.kill()
        driver.wait()
        self.assertTrue(self.locked(slot), "the slot ended with its driver")
        # Killed, the supervisor never ends its command, which keeps the slot.
        os.kill(supervisor, signal.SIGKILL)
        deadline = time.monotonic() + LINE_SECONDS
        while running(supervisor):
            self.assertLess(time.monotonic(), deadline, "the supervisor lived on")
            time.sleep(0.05)
        self.assertTrue(running(command))
        self.assertTrue(self.locked(slot), "the slot ended with its supervisor")
        os.kill(command, signal.SIGKILL)
        self.until_free(slot)

    def test_a_process_inside_a_slot_takes_none(self) -> None:
        first, second = self.holder("first"), self.holder("second")
        self.line(first), self.line(second)
        nested = subprocess.run(
            [
                sys.executable,
                "-c",
                "from validation_execution import build_slot; import sys\n"
                "with build_slot(sys.argv[1], label='nested') as slot: print(slot)",
                str(self.slots),
            ],
            cwd=TOOLS,
            env=self.environment
            | {validation_execution.SLOT_VARIABLE: "held by parent"},
            capture_output=True,
            text=True,
            timeout=30,
            check=True,
        )
        self.assertEqual(nested.stdout, "None\n")


class NarrowChecksTests(unittest.TestCase):
    initialize_repo = RuntimeTests.initialize_repo

    def exercise_checks(self, *, failing: bool = False) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.initialize_repo(root)
            bin_dir = root / "bin"
            bin_dir.mkdir()
            cargo = bin_dir / "cargo"
            cargo.write_text(
                f"#!{sys.executable}\nimport os,sys,json\n"
                "print(json.dumps({'args':sys.argv[1:],'jobs':os.environ.get('CARGO_BUILD_JOBS')}))\n"
                + ("sys.exit(3 if sys.argv[1]=='clippy' else 0)\n" if failing else "")
            )
            cargo.chmod(0o755)
            git = migration.git
            env = dict(os.environ, PATH=str(bin_dir) + os.pathsep + os.environ["PATH"])
            with (
                patch.object(migration, "ROOT", root),
                patch.object(migration, "LOCAL", root / ".local"),
                # Its own build slots, not the host's (#1178).
                patch.object(migration, "COMMON_LOCAL", root / ".local"),
                patch.object(
                    migration, "git", side_effect=lambda *args: git(*args, cwd=root)
                ),
                patch.object(migration, "environment", return_value=env),
                patch.object(
                    migration,
                    "ensure_reference",
                    side_effect=AssertionError("reference preparation"),
                ),
                patch.object(
                    migration,
                    "reference_lock",
                    side_effect=AssertionError("reference lock"),
                ),
                patch.object(
                    migration.shutil,
                    "which",
                    side_effect=AssertionError("cache preparation"),
                ),
                # Without --jobs the driver takes the free cores, 8 - round(2.4).
                patch.object(migration.os, "cpu_count", return_value=8),
                patch.object(migration.os, "getloadavg", return_value=(2.4, 9, 9)),
                patch.object(
                    sys,
                    "argv",
                    ["migration.py", "rust-checks"]
                    + ([] if failing else ["--jobs", "2"]),
                ),
                contextlib.redirect_stdout(io.StringIO()),
                contextlib.redirect_stderr(io.StringIO()),
            ):
                if failing:
                    with self.assertRaises(RuntimeError):
                        migration.main()
                else:
                    migration.main()
            report = json.loads(
                next((root / ".local/verification").glob("*/report.json")).read_text()
            )
            self.assertEqual(report["schema_version"], 1)
            self.assertEqual(report["action"], "rust-checks")
            self.assertFalse(report["candidate_rust_enabled"])
            self.assertFalse(report["compiler_cache"]["enabled"])
            self.assertEqual(report["passed"], not failing)
            names = [c["name"] for c in report["commands"]]
            self.assertEqual(
                names,
                ["rust-fmt", "rust-check", "rust-clippy"]
                + ([] if failing else ["rust-tests"]),
            )
            for command in report["commands"]:
                log = json.loads((root / command["log"]).read_text())
                self.assertEqual(log["jobs"], "6" if failing else "2")

    def test_a_slot_holder_gets_its_share_of_a_loaded_host(self) -> None:
        slot, lane = "/x/build-slot-1.lock", "/x/early-rust/build-slot-1.lock"
        for held, load, expected in (
            ("", 7.6, 2),
            ("", 1.0, 7),
            (slot, 7.6, 4),  # 8 cores between two slots
            (slot, 1.0, 7),
            (lane, 7.6, 2),
        ):
            with (
                self.subTest(held=held, load=load),
                patch.object(os, "cpu_count", return_value=8),
                patch.object(os, "getloadavg", return_value=(load, 0, 0)),
                patch.dict(os.environ, {validation_execution.SLOT_VARIABLE: held}),
            ):
                self.assertEqual(validation_execution.workers(), expected)

    def test_rust_checks_never_prepares_native_or_reference_build(self) -> None:
        self.exercise_checks()

    def test_rust_checks_retains_failure_log(self) -> None:
        self.exercise_checks(failing=True)


class NativeJobLimitTests(unittest.TestCase):
    initialize_repo = RuntimeTests.initialize_repo

    @contextlib.contextmanager
    def build_fixture(
        self, argv: list[str], *extra: contextlib.AbstractContextManager[object]
    ) -> Generator[tuple[Path, dict[str, object]], None, None]:
        """`migration.py ARGV` over fake cargo and cmake in a scratch repository:
        its root and report. The shared reference caches stay as they were."""
        shared_caches = {
            migration.COMMON_LOCAL / f"build-reference{suffix}" / "CMakeCache.txt": None
            for suffix in ("", "-sanitized")
        }
        for cache in shared_caches:
            shared_caches[cache] = cache.read_bytes() if cache.exists() else None
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.initialize_repo(root)
            bin_dir = root / "bin"
            bin_dir.mkdir()
            cargo = bin_dir / "cargo"
            cargo.write_text(
                f"#!{sys.executable}\nimport os\nprint('nested cargo jobs='+os.environ['CARGO_BUILD_JOBS'])\n"
            )
            cargo.chmod(0o755)
            cmake = bin_dir / "cmake"
            cmake.write_text(
                f"#!{sys.executable}\nimport sys,subprocess\nfrom pathlib import Path\n"
                "args=sys.argv[1:]\n"
                "root=Path(__file__).resolve().parents[1]\n"
                "for flag in ('-S', '-B', '--build'):\n"
                "    if flag in args: Path(args[args.index(flag)+1]).resolve().relative_to(root)\n"
                "if '--build' in args:\n"
                "    build=Path(args[args.index('--build')+1])\n"
                "    subprocess.run(['cargo'],check=True)\n"
                "    (build/('openttd-rust' if build.name=='build-rust' else 'openttd')).write_text('built')\n"
                "else:\n"
                "    build=Path(args[args.index('-B')+1]); build.mkdir(parents=True,exist_ok=True)\n"
                "    (build/'CMakeCache.txt').write_text('fixture configuration')\n"
            )
            cmake.chmod(0o755)
            git = migration.git
            env = dict(os.environ, PATH=str(bin_dir) + os.pathsep + os.environ["PATH"])
            with (
                patch.object(migration, "ROOT", root),
                patch.object(migration, "LOCAL", root / ".local"),
                patch.object(migration, "COMMON_LOCAL", root / ".local"),
                patch.object(migration, "REFERENCE", root / "reference"),
                patch.object(migration, "REFERENCE_BUILD", root / "reference-build"),
                patch.object(migration, "CANDIDATE_BUILD", root / "build-rust"),
                patch.object(migration, "SANITIZE", False),
                patch.object(
                    migration, "git", side_effect=lambda *args: git(*args, cwd=root)
                ),
                patch.object(migration, "environment", return_value=env),
                patch.object(migration, "ensure_reference"),
                patch.object(
                    migration, "reference_lock", return_value=contextlib.nullcontext()
                ),
                patch.object(
                    migration, "verify_compiler_cache_options", return_value={}
                ),
                patch.object(migration, "rust_configuration", return_value={}),
                patch.object(migration, "cmake_cache", return_value={}),
                patch.object(migration, "supply_graphics"),
                patch.object(sys, "argv", ["migration.py", *argv]),
                contextlib.redirect_stdout(io.StringIO()),
                contextlib.ExitStack() as stack,
            ):
                for manager in extra:
                    stack.enter_context(manager)
                migration.main()
            report = json.loads(
                next((root / ".local/verification").glob("*/report.json")).read_text()
            )
            yield root, report
        for cache, before in shared_caches.items():
            self.assertEqual(cache.read_bytes() if cache.exists() else None, before)

    def test_the_default_is_read_once_the_run_has_its_slot(self) -> None:
        """#1408: read in the parser, it was two jobs on a busy host, whatever
        the host did by the time the slot came."""
        for action in ("build", "rust-checks"):
            for argv, load, expected in (
                ((), 2.0, 6),
                ((), 7.6, 4),
                (("--jobs", "3"), 2.0, 3),
            ):
                with self.subTest(action=action, argv=argv, load=load):
                    self.assertEqual(
                        self.jobs_after_waiting(action, *argv, waited_load=load),
                        expected,
                    )

    def jobs_after_waiting(self, *argv: str, waited_load: float) -> int:
        """The --jobs of a run on eight cores whose load was 8 when it started
        and is `waited_load` once it has its slot, as every reader sees it."""
        load = [8.0]
        real = migration.slot_lock

        @contextlib.contextmanager
        def wait(
            directory: Path, *, label: str, request: validation_execution.Request
        ) -> Generator[validation_execution.Slot | None]:
            with real(directory, label=label, request=request) as slot:
                load[0] = waited_load
                yield slot

        cleared = {
            key: value
            for key, value in os.environ.items()
            if key != validation_execution.SLOT_VARIABLE
        }
        with (
            patch.dict(os.environ, cleared, clear=True),
            self.build_fixture(
                [*argv, "--no-ccache"],
                patch.object(os, "cpu_count", return_value=8),
                patch.object(os, "getloadavg", lambda: (load[0], 0.0, 0.0)),
                patch.object(migration, "slot_lock", wait),
            ) as (root, found),
        ):
            report = cast(dict[str, Any], found)
            seen = {report["jobs"]}
            for command in report["commands"]:
                line = command["argv"]
                if "--parallel" in line:
                    seen.add(int(line[line.index("--parallel") + 1]))
                text = (root / command["log"]).read_text()
                nested = re.findall(r"cargo jobs=(\d+)", text)
                self.assertEqual(bool(nested), "configure" not in command["name"])
                seen |= {int(jobs) for jobs in nested}
        (jobs,) = seen
        return jobs

    def test_cmake_child_cargo_inherits_driver_job_budget(self) -> None:
        with self.build_fixture(["build", "--jobs", "2", "--no-ccache"]) as (
            root,
            report,
        ):
            self.assertTrue(report["passed"])
            for role in ("reference", "candidate"):
                build = root / (
                    "reference-build" if role == "reference" else "build-rust"
                )
                self.assertEqual(
                    (build / "CMakeCache.txt").read_text(), "fixture configuration"
                )
                command = next(
                    c
                    for c in cast(list[dict[str, Any]], report["commands"])
                    if c["name"] == f"{role}-build"
                )
                self.assertEqual(command["argv"][-2:], ["--parallel", "2"])
                self.assertIn(
                    "nested cargo jobs=2", (root / command["log"]).read_text()
                )

    def test_a_builds_cache_commands_run_inside_its_slot(self) -> None:
        seen: list[str | None] = []

        def settings(_executable: str, env: dict[str, str]) -> tuple[dict, str]:
            seen.append(env.get(validation_execution.SLOT_VARIABLE))
            return {}, ""

        def statistics(_executable: str, env: dict[str, str]) -> dict[str, int]:
            seen.append(env.get(validation_execution.SLOT_VARIABLE))
            return {}

        bin_dir = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, bin_dir)
        ccache = bin_dir / "ccache"
        ccache.write_text(f"#!{sys.executable}\nprint('ccache version 4.9')\n")
        ccache.chmod(0o755)
        path = str(bin_dir) + os.pathsep + os.environ["PATH"]
        # Outside any preflight's slot, so this build takes its own.
        outside = {
            key: value
            for key, value in os.environ.items()
            if key != validation_execution.SLOT_VARIABLE
        }
        with (
            patch.dict(os.environ, outside | {"PATH": path}, clear=True),
            self.build_fixture(
                ["build", "--jobs", "2", "--ccache"],
                patch.object(migration, "compiler_cache_settings", settings),
                patch.object(migration, "compiler_cache_statistics", statistics),
                patch.object(
                    migration,
                    "compiler_cache_environment",
                    lambda env, *_, **__: dict(env),
                ),
            ) as (root, report),
        ):
            self.assertTrue(report["passed"])
        slots = str(root / ".local" / migration.BUILD_SLOTS)
        # Each role's settings and first statistics run in the slot; the
        # statistics after the builds run once it is released.
        inside = [value for value in seen if value]
        self.assertEqual(len(inside), 4, seen)
        self.assertTrue(all(value.startswith(slots) for value in inside))


if __name__ == "__main__":
    unittest.main()
