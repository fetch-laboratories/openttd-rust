#!/usr/bin/env python3
"""Cargo's runner for every Rust test binary: each test runs in a process of its own.

The tests of one crate share one binary, and libtest runs them as threads of
one process. Ported C++ globals stay process-wide statics (docs/porting.md), so
two tests that touch one of them at once raced: a freed vehicle in the tile
hash, a swapped window table, two locks taken in opposite orders, an allocator
that grew a block in place (#1021, #1378, #1414, #1425). Each fix covered one
static; the next test to touch another raced again (#1440). Here every test
has the process to itself, so no test can see another's state, and the tests
still run in parallel.

`.cargo/config.toml` names this script as the runner of every target, so
`cargo test` in CI, in preflight and by hand all run this way. A binary run by
hand, outside Cargo, runs its tests as threads as before.

For a test binary (Cargo writes those to a `deps` folder) the script lists the
selected tests with libtest's own filters, runs each with `--exact NAME`, and
prints libtest's lines and summary, `test result: ...` included. Each such
process has OPENTTD_TEST_PROCESS_ISOLATED=1, so a test that replaces the native
assertion policy does it there and starts no process of its own
(`services_assert.rs`); a binary run unchanged never has it. These run
unchanged: another binary, a run that selects one test or none, and `--list`
or `--help`. An argument this script does not know would put several tests in
one process again, so the script refuses it, unless OPENTTD_TEST_IN_PROCESS=1
asks for the binary unchanged. Ctrl-C or SIGTERM starts no further test and
stops the running ones.

A test whose path depends on the machine, such as on a sound or music device, says which one it
took in a line containing `observed: `, written to `std::io::stderr()`, which libtest does not
capture. Because stderr is merged into stdout, libtest's `test NAME ... ` prefix may precede it on
the same line; the script extracts from `observed: ` onward and prints it for passed tests too.

With CRASH_STACKS_DIR set (`tools/migration.py rust-checks`), a test that dies
by a signal prints every thread's stack (`crash_stacks.py`, Linux only). Its
status is never changed: a failure stays a failure, and nothing is retried.
"""

import contextlib
import os
import re
import signal
import subprocess
import sys
import threading
import time
from collections.abc import Generator, Sequence
from concurrent.futures import ThreadPoolExecutor, as_completed
from dataclasses import dataclass, field
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

# libtest's exit status when a test failed.
FAILED_STATUS = 101
# Arguments that choose tests; the listing takes them as the run would.
SELECTING = frozenset({"--exact", "--ignored", "--include-ignored", "--skip"})
IGNORED = frozenset({"--ignored", "--include-ignored"})
# Arguments each test's process takes as the whole run would.
PASSED = frozenset({"--nocapture", "--no-capture", "--show-output", "--color"})
QUIET = frozenset({"-q", "--quiet"})
# Arguments followed by a value, alone or after `=`.
VALUED = frozenset({"--skip", "--color", "--test-threads", "--format"})
THREADS = "--test-threads"
# Arguments that run no test: the binary reads them unchanged.
NO_TESTS = frozenset({"--list", "--help", "-h"})
# Set to 1, it runs a binary with arguments not known here unchanged.
IN_PROCESS = "OPENTTD_TEST_IN_PROCESS"
# Set to 1 only for a process that runs one test, which `services_assert.rs` reads.
ISOLATED = "OPENTTD_TEST_PROCESS_ISOLATED"
# Marker extracted from a passed test's output (even behind libtest's `test NAME ... ` prefix).
OBSERVED = "observed: "
# Exit status of a run stopped by a signal: 128 + the signal.
STOPPED = {signal.SIGINT: 130, signal.SIGTERM: 143}
SUMMARY = re.compile(
    r"^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored;", re.M
)


@dataclass
class Plan:
    """How to run a test binary's selected tests one process each."""

    select: list[str] = field(default_factory=list)
    passed: list[str] = field(default_factory=list)
    quiet: bool = False
    workers: int = 0
    ignored: bool = False


@dataclass
class Outcome:
    name: str
    status: str  # "ok", "ignored" or "FAILED"
    output: str


def is_test_binary(binary: str) -> bool:
    """Cargo writes test binaries, and no others it runs, to a `deps` folder."""
    return Path(binary).parent.name == "deps"


def plan(args: Sequence[str]) -> Plan | None:
    """The run's arguments sorted, or None when one is not known here."""
    found = Plan()
    items = iter(args)
    for item in items:
        name, joined, value = item.partition("=")
        tokens = [item]
        if name in VALUED and not joined:
            value = next(items, None)
            if value is None:
                return None
            tokens.append(value)
        elif joined and name not in VALUED:
            return None
        if not take(found, name, value, tokens):
            return None
    return found


def take(found: Plan, name: str, value: str, tokens: list[str]) -> bool:
    """Sort one argument into the plan; False when it is not known here."""
    if name == THREADS:
        found.workers = int(value) if value.isdigit() else 0
        return found.workers > 0
    if name == "--format":
        found.quiet = value == "terse"
        return value in ("pretty", "terse")
    if name in QUIET:
        found.quiet = True
    elif name == "--test":
        pass  # Run the tests, as without it.
    elif name in SELECTING or not name.startswith("-"):  # Or a name filter.
        found.select += tokens
        found.ignored |= name in IGNORED
    elif name in PASSED:
        found.passed += tokens
    else:
        return False
    return True


def workers(found: Plan) -> int:
    if found.workers:
        return found.workers
    given = os.environ.get("RUST_TEST_THREADS", "")
    if given.isdigit() and int(given) > 0:
        return int(given)
    # The cores this process may use, as libtest counts them.
    if hasattr(os, "sched_getaffinity"):
        return len(os.sched_getaffinity(0)) or 1
    return os.cpu_count() or 1


class Stop:
    """Whether a signal stopped the run, and the test processes still running."""

    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.signal: int | None = None
        self.running: set[subprocess.Popen[str]] = set()

    def start(self, command: list[str]) -> subprocess.Popen[str] | None:
        """A test's process, or None once the run has stopped."""
        with self.lock:
            if self.signal is not None:
                return None
            process = subprocess.Popen(
                command,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                errors="replace",
                env=os.environ | {ISOLATED: "1"},
            )
            self.running.add(process)
            return process

    def finished(self, process: subprocess.Popen[str]) -> None:
        with self.lock:
            self.running.discard(process)

    def stop(self, number: int) -> None:
        """Start no further test, and end the running ones."""
        with self.lock:
            self.signal = number
            running = list(self.running)
        for process in running:
            process.terminate()


class Stopped(Exception):
    """A signal stopped the run."""


def listed(binary: str, select: Sequence[str]) -> list[str] | None:
    """The names of the tests the arguments select, or None if listing failed."""
    done = subprocess.run(
        [binary, *select, "--list", "--format", "terse"],
        capture_output=True,
        text=True,
        errors="replace",
    )
    if done.returncode:
        return None
    return [
        line.removesuffix(": test")
        for line in done.stdout.splitlines()
        if line.endswith(": test")
    ]


def crash_reporting() -> bool:
    return bool(os.environ.get("CRASH_STACKS_DIR")) and sys.platform == "linux"


def run_one(
    binary: str, name: str, found: Plan, cores: Path | None, stop: Stop
) -> Outcome | None:
    """The test's outcome, or None when the run stopped before or during it."""
    command = [binary, "--exact", name, THREADS, "1", *found.passed]
    if found.ignored:
        command.append("--include-ignored")
    started = time.time()
    process = stop.start(command)
    if process is None:
        return None
    output, _ = process.communicate()
    stop.finished(process)
    if stop.signal is not None:
        return None
    code = process.returncode
    if code < 0:
        output += (
            f"\nthe test's process died by signal {-code} ({signal_name(-code)})\n"
        )
        if crash_reporting():
            import crash_stacks

            try:
                crash_stacks.report(command, process.pid, -code, cores, started)
            except Exception as error:  # The crash's status stands regardless.
                crash_stacks.say(f"reading the stacks failed: {error}")
    # The last summary is the test's own: one that runs its binary again
    # (a death test) can print that run's first.
    counts = SUMMARY.findall(output)[-1:]
    if code == 0 and counts == [("0", "0", "1")]:
        return Outcome(name, "ignored", output)
    if code == 0 and counts == [("1", "0", "0")]:
        return Outcome(name, "ok", output)
    return Outcome(name, "FAILED", output)


def signal_name(number: int) -> str:
    try:
        return signal.Signals(number).name
    except ValueError:
        return "unknown"


def show(outcome: Outcome, found: Plan) -> None:
    """One finished test's line (or mark, under --quiet), as libtest prints it."""
    if found.quiet:
        mark = {"ok": ".", "ignored": "i"}.get(outcome.status, "F")
        print(mark, end="", flush=True)
    else:
        print(f"test {outcome.name} ... {outcome.status}", flush=True)
    if found.passed and outcome.status != "FAILED":
        print(outcome.output, end="", flush=True)
    elif outcome.status == "ok":
        for line in outcome.output.splitlines():
            if (at := line.find(OBSERVED)) != -1:
                print(line[at:], flush=True)


def run_tests(binary: str, names: list[str], found: Plan) -> list[Outcome]:
    """Each test in a process of its own, `workers` at a time."""
    prepared = None
    if crash_reporting():
        import crash_stacks

        prepared = crash_stacks.prepare_cores()
        # Each test's process inherits the limit; no preexec_fn beside threads.
        crash_stacks.raise_core_limit()
    cores = prepared[0] if prepared else None
    outcomes: list[Outcome] = []
    stop = Stop()
    pool = ThreadPoolExecutor(workers(found))
    try:
        with stopping(stop):
            futures = [
                pool.submit(run_one, binary, name, found, cores, stop) for name in names
            ]
            for future in as_completed(futures):
                if (outcome := future.result()) is not None:
                    outcomes.append(outcome)
                    show(outcome, found)
    finally:
        pool.shutdown(wait=True, cancel_futures=True)
        if prepared is not None:
            import crash_stacks

            crash_stacks.restore_cores(prepared)
    if found.quiet:
        print()
    return outcomes


@contextlib.contextmanager
def stopping(stop: Stop) -> Generator[None]:
    """On SIGINT or SIGTERM, stop the run, then raise Stopped."""

    def handle(number: int, _frame: object) -> None:
        stop.stop(number)
        raise Stopped(number)

    previous = {number: signal.signal(number, handle) for number in STOPPED}
    try:
        yield
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)


def summarize(outcomes: list[Outcome], filtered: int, seconds: float) -> int:
    """libtest's failure report and summary line; the run's exit status."""
    failed = sorted(o.name for o in outcomes if o.status == "FAILED")
    if failed:
        print("\nfailures:\n")
        for outcome in sorted(outcomes, key=lambda o: o.name):
            if outcome.status == "FAILED":
                print(f"---- {outcome.name} (its own process) ----\n{outcome.output}")
        print("\nfailures:")
        for name in failed:
            print(f"    {name}")
    passed = sum(o.status == "ok" for o in outcomes)
    ignored = sum(o.status == "ignored" for o in outcomes)
    result = "FAILED" if failed else "ok"
    print(
        f"\ntest result: {result}. {passed} passed; {len(failed)} failed; "
        f"{ignored} ignored; 0 measured; {filtered} filtered out; "
        f"finished in {seconds:.2f}s\n",
        flush=True,
    )
    return FAILED_STATUS if failed else 0


def run_all(binary: str, names: list[str], total: int, found: Plan) -> int:
    print(
        f"\nrunning {len(names)} tests, each in a process of its own, "
        f"{workers(found)} at a time"
    )
    start = time.monotonic()
    try:
        outcomes = run_tests(binary, names, found)
    except Stopped as stopped:
        (number,) = stopped.args
        print(f"\nstopped by {signal_name(number)}; no further test started")
        return STOPPED[number]
    return summarize(outcomes, total - len(names), time.monotonic() - start)


def unchanged(command: list[str]) -> int:
    """Run the binary as Cargo would without this runner."""
    if crash_reporting():
        import crash_stacks

        return crash_stacks.run(command)
    if os.name == "posix":
        os.execv(command[0], command)
    return subprocess.run(command).returncode


def main(argv: Sequence[str]) -> int:
    if not argv:
        print("usage: test_processes.py BINARY [ARGUMENTS...]", file=sys.stderr)
        return 2
    binary, args = argv[0], list(argv[1:])
    os.environ.pop(ISOLATED, None)  # Only `Stop.start` vouches for one test.
    if not is_test_binary(binary):
        return unchanged([binary, *args])
    found = plan(args)  # Reads `--skip --help` as a skip, not as --help.
    if found is None:
        if NO_TESTS & set(args) or os.environ.get(IN_PROCESS) == "1":
            return unchanged([binary, *args])
        print(
            f"test_processes.py: an argument in {args} is not known here, and "
            "running it unchanged would put several tests in one process "
            f"(#1440); set {IN_PROCESS}=1 to run the binary unchanged",
            file=sys.stderr,
        )
        return 2
    names = listed(binary, found.select)
    if names is None or len(names) < 2:
        return unchanged([binary, *args])
    total = listed(binary, ["--include-ignored"] if found.ignored else [])
    return run_all(binary, names, len(total or names), found)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
