"""Deep checks: the host-side tier for runs too slow for the per-PR Full (#503).

`python3 tools/migration.py deep [selectors]` runs every member of `DEEP_SET` on the
checked-out commit at idle CPU and I/O priority and writes one `report.json` under
`.local/deep/`. Members are ordinary driver actions, so they build, hold the shared
build locks and yield to a speed pass's timed collection like any other harness game.

Repeat `--member NAME` to run a subset once in canonical order; case selectors still
go to every selected member. Subsets are recorded as partial rotations. Before a
`simulate-sanitized` round without `simulate-soak`, run
`python3 tools/migration.py build --jobs 2` at the same source revision: reference-gap
probes link the ordinary candidate archive.
`complete` means the unfiltered full set produced source-coherent reports; `passed`
records success independently.

A run outlasts one call (#893). Each call ends itself within `--call-seconds`;
exit status 3 means unfinished, and `deep --continue` with the same options
continues the newest run where it stopped. `run.json` beside the logs records
the run's identity, each call and each member. The two whole-set members keep
one result per scenario in their own run directory, so a continued member runs
only the scenarios without one; the other members rerun whole when cut off.
"""

import fcntl
import json
import os
import re
import shutil
import subprocess
import sys
import time
from collections.abc import Callable, Generator, Sequence
from contextlib import contextmanager
from dataclasses import asdict, dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import NotRequired, TypedDict, cast

import vcs
from validation_execution import run_logged

# One exclusive clone-wide lock: a deep run and a speed pass's timed collection never overlap.
LOCK_NAME = "deep.lock"
# Idle-priority games run slowly under load.
GAME_TIMEOUT = 7200
SHOWN_DIFFERENCES = 3
# A Claude Code background job stops after 7,200 s; a call ends itself before.
CALL_SECONDS = 6600
# A whole-set child stops starting scenarios this long before the call's budget.
DEADLINE_MARGIN = 300
RECORD = "run.json"
RECORD_VERSION = 1
# The lines a whole-set child prints when it stops or refuses (simulation.continuation).
UNFINISHED = "Unfinished:"
REFUSED = "Continue refused:"
PASSED, FAILED, REFUSAL, UNFINISHED_RUN = 0, 1, 2, 3


@dataclass(frozen=True)
class Member:
    name: str
    command: Callable[[Path, int, Sequence[str]], list[str]]  # root, jobs, selectors
    # A whole-set member continues by scenario in its own run directory.
    continues: bool = False


def migration_command(
    *action: str, whole_set: bool = False
) -> Callable[[Path, int, Sequence[str]], list[str]]:
    """A member's driver command. A `whole_set` member runs every scenario when no
    selector narrows it, so it passes the `--all` a bare simulate requires."""

    def command(root: Path, jobs: int, selectors: Sequence[str]) -> list[str]:
        driver = str(root / "tools/migration.py")
        every = ["--all"] if whole_set and not selectors else []
        return [
            sys.executable,
            driver,
            *action,
            "--jobs",
            str(jobs),
            *every,
            *selectors,
        ]

    return command


DEEP_SET = (
    Member(
        "simulate-soak",
        migration_command(
            "simulate", "--soak", "--timeout", str(GAME_TIMEOUT), whole_set=True
        ),
        continues=True,
    ),
    # Runs second: reference-gap probes in scenario preparation link the ordinary
    # candidate archive, which the soak member has just built (#505).
    Member(
        "simulate-sanitized",
        migration_command(
            "simulate", "--sanitize", "--timeout", str(GAME_TIMEOUT), whole_set=True
        ),
        continues=True,
    ),
    Member(
        "simulate-threaded",
        migration_command("simulate", "--threaded", "--timeout", str(GAME_TIMEOUT)),
    ),
    Member(
        "simulate-tsan",
        migration_command(
            "simulate", "--threaded", "--tsan", "--timeout", str(GAME_TIMEOUT)
        ),
    ),
    Member(
        "simulate-multiplayer",
        migration_command("simulate", "--multiplayer", "--timeout", str(GAME_TIMEOUT)),
    ),
)


class Failure(TypedDict):
    scenario: str
    problems: list[str]
    differences: list[dict[str, object]]


@dataclass
class SourceState:
    commit: str
    status: str


def source_state(root: Path) -> SourceState:
    return SourceState(git(root, "rev-parse", "HEAD"), git(root, "status", "--short"))


@dataclass
class Result:
    name: str
    command: list[str]
    exit: int
    seconds: float
    log: str
    passed: bool = False
    simulation_report: str | None = None
    scenarios: int = 0
    scenario_seconds: float = 0.0
    failures: list[Failure] = field(default_factory=list)
    problems: list[str] = field(default_factory=list)
    source_before: SourceState | None = None
    source_after: SourceState | None = None
    # Sanitizer reports raised by both games, with their scenarios (#505).
    original_reports: dict[str, list[str]] = field(default_factory=dict)
    # One log per call that ran the member.
    logs: list[str] = field(default_factory=list)


def git(root: Path, *arguments: str) -> str:
    return vcs.git(*arguments, cwd=root).strip()


@contextmanager
def single_run(path: Path) -> Generator[bool]:
    """Yield False, without waiting, when another deep run holds the clone-wide lock."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a+b") as handle:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            yield False
            return
        try:
            yield True
        finally:
            fcntl.flock(handle, fcntl.LOCK_UN)


def low_priority(command: list[str]) -> list[str]:
    prefix = ["nice", "-n", "19"]
    if shutil.which("ionice"):
        prefix += ["ionice", "-c", "3"]
    return [*prefix, *command]


def summarize(result: Result, commit: str) -> None:
    """Fill the outcome from the `Report:` line of the member's simulate log."""
    found = re.findall(r"Report: (\S+report\.json)", Path(result.log).read_text())
    if not found:
        return
    result.simulation_report = found[-1]
    simulation = json.loads(Path(found[-1]).read_text())
    if simulation["candidate_commit"] != commit:
        result.problems.append("member commit differs from the deep-check commit")
    if simulation["candidate_status"]:
        result.problems.append("member ran from a dirty checkout")
    if sanitizers := simulation.get("sanitizers"):
        result.original_reports = sanitizers["original"]
    rows = simulation["results"]
    result.scenarios = len(rows)
    result.scenario_seconds = round(sum(row["seconds"] for row in rows), 1)
    result.failures = [
        {
            "scenario": row["scenario"],
            "problems": row["problems"],
            "differences": row["differences"][:SHOWN_DIFFERENCES],
        }
        for row in rows
        if not row["passed"]
    ]
    result.passed = (
        result.exit == 0
        and simulation["passed"]
        and not result.failures
        and not result.problems
    )


class SourcePayload(TypedDict):
    commit: str
    status: str


class ResultRecord(TypedDict):
    """A member's `Result` as `run.json` and the report hold it."""

    name: str
    command: list[str]
    exit: int
    seconds: float
    log: str
    passed: bool
    simulation_report: str | None
    scenarios: int
    scenario_seconds: float
    failures: list[Failure]
    problems: list[str]
    source_before: SourcePayload | None
    source_after: SourcePayload | None
    original_reports: dict[str, list[str]]
    logs: list[str]


class MemberState(TypedDict):
    """A member in `run.json`: running or done, across the calls that ran it."""

    done: bool
    run_dir: str | None
    logs: list[str]
    seconds: float
    # Full calls in a row that cut the member without a new result.
    streak: int
    result: ResultRecord | None
    # A whole-set member's scenarios, listed before its child first ran.
    scenarios: NotRequired[list[str]]


class CallEntry(TypedDict):
    """A call in `run.json`; one killed from outside has no end."""

    started_at: str
    ended_at: str | None
    seconds: float | None
    exit: int | None
    ended: str | None
    members: list[str]
    refusal: NotRequired[str]
    # The log of a member attempt the call refused, kept off the member.
    log: NotRequired[str]


class CallIdentity(TypedDict):
    jobs: int
    selectors: list[str]
    selected_members: list[str]
    member_names: list[str]


class RunRecord(CallIdentity):
    """`run.json` beside a deep run's logs."""

    version: int
    commit: str
    started_at: str
    call_seconds: float
    calls: list[CallEntry]
    members: dict[str, MemberState]
    # Why the run ended before its last member: the report is all that is left.
    stopped: NotRequired[str]


class Refusal(Exception):
    """A continuing call that is not the run's: nothing runs."""


def utc_now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def write_json(path: Path, value: object) -> None:
    """Write-then-rename: a call killed while writing leaves the previous file."""
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(json.dumps(value, indent=2) + "\n")
    temporary.replace(path)


@contextmanager
def waiting_run(path: Path, until: float) -> Generator[tuple[bool, bool]]:
    """Yield whether the clone-wide lock was taken before `until` (monotonic),
    and whether another holder made this call wait for it."""
    path.parent.mkdir(parents=True, exist_ok=True)
    contended = False
    with path.open("a+b") as handle:
        while True:
            try:
                fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except OSError:
                contended = True
                if time.monotonic() >= until:
                    yield False, contended
                    return
                time.sleep(min(1.0, max(0.0, until - time.monotonic())))
        try:
            yield True, contended
        finally:
            fcntl.flock(handle, fcntl.LOCK_UN)


def newest_run(local: Path) -> Path | None:
    """The newest deep directory with a run record, finished or not."""
    runs = sorted(
        (path.parent for path in (local / "deep").glob(f"*/{RECORD}")),
        key=lambda path: path.name,
    )
    return runs[-1] if runs else None


def select_members(
    members: Sequence[Member], member_names: Sequence[str]
) -> list[Member]:
    names = set(member_names)
    if unknown := names - {member.name for member in members}:
        raise ValueError(
            f"unknown deep members: {', '.join(sorted(unknown))}; "
            f"choose from: {', '.join(member.name for member in members)}"
        )
    return [member for member in members if not names or member.name in names]


@dataclass(frozen=True)
class CallOptions:
    """What a call asks for beyond its jobs and selectors."""

    member_names: Sequence[str] = ()
    resume: bool = False
    seconds: float = CALL_SECONDS


ONE_CALL = CallOptions()


@dataclass
class Caller:
    """Where a call runs and until when."""

    root: Path
    local: Path
    common_local: Path
    members: Sequence[Member]
    budget_end: float
    seconds: float
    identity: CallIdentity
    # Another holder of `deep.lock` made this call wait: no member had it whole.
    contended: bool = False


def run_deep(
    root: Path,
    local: Path,
    common_local: Path,
    jobs: int,
    selectors: Sequence[str],
    members: Sequence[Member] = DEEP_SET,
    *,
    options: CallOptions = ONE_CALL,
) -> int:
    """One call: start a run, or with `options.resume` continue the newest one.

    Exit status: 0 report written and passed, 1 report written with failures,
    2 refused, 3 unfinished and to be continued."""
    selected = select_members(members, options.member_names)
    if not DEADLINE_MARGIN < options.seconds <= CALL_SECONDS:
        raise ValueError(
            f"--call-seconds must be more than {DEADLINE_MARGIN:g}, the margin a "
            f"whole-set child keeps before the call's end, and at most {CALL_SECONDS}: "
            "a background job stops after 7,200 s"
        )
    names = [member.name for member in selected]
    caller = Caller(
        root,
        local,
        common_local,
        members,
        time.monotonic() + options.seconds,
        options.seconds,
        {
            "jobs": jobs,
            "selectors": list(selectors),
            "selected_members": names,
            "member_names": names if options.member_names else [],
        },
    )
    if options.resume:
        return continue_run(caller)
    return start_run(caller, selected, options.seconds)


def start_run(caller: Caller, selected: Sequence[Member], seconds: float) -> int:
    commit = git(caller.root, "rev-parse", "HEAD")
    if git(caller.root, "status", "--short"):
        sys.exit("deep requires a clean checkout: the report names its commit")
    with single_run(caller.common_local / LOCK_NAME) as acquired:
        if not acquired:
            print("deep: another deep run is active; skipped", flush=True)
            return 0
        stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
        out = caller.local / "deep" / f"{stamp}-{commit[:12]}"
        out.mkdir(parents=True)
        simulation = caller.local / "simulation"
        record: RunRecord = {
            "version": RECORD_VERSION,
            "commit": commit,
            "started_at": stamp,
            **caller.identity,
            "call_seconds": seconds,
            "calls": [],
            "members": {
                member.name: {
                    "done": False,
                    "run_dir": str(simulation / f"{stamp}-{member.name}")
                    if member.continues
                    else None,
                    "logs": [],
                    "seconds": 0.0,
                    "streak": 0,
                    "result": None,
                }
                for member in selected
            },
        }
        write_json(out / RECORD, record)
        return DeepCall(caller, out, record).run()


def continue_run(caller: Caller) -> int:
    """The newest run, chosen under the lock, unless it is finished, another
    call holds the lock or this call is not the run's."""
    lock = caller.common_local / LOCK_NAME
    with waiting_run(lock, caller.budget_end) as (acquired, caller.contended):
        if not acquired:
            print(
                "deep --continue: another deep run or a speed collection holds "
                "the lock for this whole call; continue again",
                flush=True,
            )
            return UNFINISHED_RUN
        out = newest_run(caller.local)
        if out is None or (out / "report.json").is_file():
            print(
                f"deep --continue refused: no run record under {caller.local / 'deep'}"
                if out is None
                else f"deep --continue refused: the newest run {out.name} has its "
                "report; start a new run with deep"
            )
            return REFUSAL
        record = cast(RunRecord, json.loads((out / RECORD).read_text()))
        try:
            check_continuation(caller.root, record, caller.identity)
        except Refusal as refusal:
            print(f"deep --continue refused: {refusal}", flush=True)
            if isinstance(record.get("calls"), list):
                now = utc_now()
                record["calls"].append(
                    {
                        "started_at": now,
                        "ended_at": now,
                        "seconds": 0.0,
                        "exit": REFUSAL,
                        "ended": "refused",
                        "refusal": str(refusal),
                        "members": [],
                    }
                )
                write_json(out / RECORD, record)
            return REFUSAL
        return DeepCall(caller, out, record).run()


def check_continuation(root: Path, record: RunRecord, identity: CallIdentity) -> None:
    """Decision 7 of #893's plan: the tip, the checkout, the call, the record."""
    if record.get("version") != RECORD_VERSION:
        raise Refusal(
            f"record version: recorded {record.get('version')!r}, "
            f"this deep reads {RECORD_VERSION}"
        )
    head = git(root, "rev-parse", "HEAD")
    if head != record["commit"]:
        raise Refusal(f"commit: recorded {record['commit']}, now {head}")
    if status := git(root, "status", "--short"):
        raise Refusal(f"checkout: recorded clean, now {status}")
    for key, now in (
        ("jobs", identity["jobs"]),
        ("selectors", identity["selectors"]),
        ("selected_members", identity["selected_members"]),
    ):
        if record.get(key) != now:
            raise Refusal(f"{key}: recorded {record.get(key)!r}, now {now!r}")


def scenario_progress(run_dir: str | None) -> tuple[int, list[str]]:
    """A whole-set member's results so far and the scenarios still without one."""
    if run_dir is None:
        return 0, []
    folder = Path(run_dir)
    try:
        names = json.loads((folder / RECORD).read_text())["scenarios"]
    except (OSError, ValueError, KeyError):
        return 0, []
    if (folder / "report.json").is_file():
        return len(names), []
    done = {path.name for path in (folder / "results").glob("*.json")}
    from urllib.parse import quote

    left = [name for name in names if f"{quote(name, safe='')}.json" not in done]
    return len(names) - len(left), left


@dataclass
class Attempt:
    """One member in one call."""

    member: Member
    command: list[str]
    commit: str
    state: MemberState
    log: Path
    # The member started the call with its whole budget (decision 6).
    from_start: bool
    progress_before: int
    seconds_before: float
    before: SourceState
    code: int = 1
    stopped: bool = False

    @property
    def coherent(self) -> bool:
        return self.before.commit == self.commit and not self.before.status


class DeepCall:
    """One call of a run: the members not done yet, in `DEEP_SET`'s order."""

    def __init__(self, caller: Caller, out: Path, record: RunRecord) -> None:
        self.root, self.out, self.record = caller.root, out, record
        self.members = caller.members
        self.by_name = {member.name: member for member in caller.members}
        self.budget_end, self.contended = caller.budget_end, caller.contended
        self.env = dict(os.environ, PYTHONUNBUFFERED="1")

    def save(self) -> None:
        write_json(self.out / RECORD, self.record)

    def run(self) -> int:
        calls = self.record["calls"]
        for earlier in calls:
            if earlier["ended_at"] is None and earlier["ended"] is None:
                earlier["ended"] = "killed"
        self.index = len(calls)
        self.call: CallEntry = {
            "started_at": utc_now(),
            "ended_at": None,
            "seconds": None,
            "exit": None,
            "ended": None,
            "members": [],
        }
        calls.append(self.call)
        self.save()
        self.started = time.monotonic()
        outcome = "finished"
        for name in self.record["selected_members"]:
            if self.record["members"][name]["done"] or "stopped" in self.record:
                continue
            if self.budget_end - time.monotonic() <= 0:
                outcome = "cut"
                break
            outcome = self.member(self.by_name[name])
            if outcome != "done":
                break
        if outcome == "refused":
            return self.end(REFUSAL, "refused")
        if outcome == "cut":
            code = self.end(UNFINISHED_RUN, "cut")
            print(f"deep: unfinished; continue with: {self.continuation()}", flush=True)
            return code
        return self.report()

    def member(self, member: Member) -> str:
        """Run one member in this call: done, drift, cut or refused."""
        attempt = self.launch(member)
        if attempt.coherent:
            self.execute(attempt)
        attempt.state["seconds"] = round(
            attempt.state["seconds"] + time.monotonic() - self.begun, 1
        )
        text = attempt.log.read_text(errors="replace")
        refused = re.findall(rf"^{REFUSED} .*$", text, re.M)
        if attempt.coherent and not attempt.stopped and refused:
            print(f"deep: {member.name}: {refused[-1]}", flush=True)
            # Decision 7: the record gains the refused call and nothing else.
            attempt.state["seconds"] = attempt.seconds_before
            attempt.state["logs"].remove(str(attempt.log))
            self.call["refusal"], self.call["log"] = refused[-1], str(attempt.log)
            return "refused"
        after = source_state(self.root)
        drifted = after.commit != self.record["commit"] or bool(after.status)
        cut = attempt.coherent and (
            attempt.stopped or (member.continues and UNFINISHED in text)
        )
        if cut and not drifted:
            return self.cut(attempt)
        if not attempt.coherent or drifted:
            # A later call publishes the report and runs no further member.
            self.record["stopped"] = f"source drift at {member.name}"
            self.conclude(attempt, after, cut)
            return "drift"
        self.conclude(attempt, after, cut)
        return "done"

    def launch(self, member: Member) -> Attempt:
        state = self.record["members"][member.name]
        from_start = not self.call["members"] and not self.contended
        self.call["members"].append(member.name)
        seconds_before = state["seconds"]
        if not member.continues:
            # A member that reruns whole keeps nothing of a cut attempt.
            state["logs"], state["seconds"] = [], 0.0
        log = self.out / f"{member.name}.{self.index}.log"
        state["logs"].append(str(log))
        self.save()
        command = member.command(
            self.root, self.record["jobs"], self.record["selectors"]
        )
        # An empty listing (timeout, budget, failed driver) is not stored, so a
        # later call lists again, a run that stored [] included (#1221).
        if member.continues and not state.get("scenarios"):
            if listed := self.listing(command):
                state["scenarios"] = listed
                self.save()
        before = source_state(self.root)
        progress_before, _ = scenario_progress(state["run_dir"])
        self.begun = time.monotonic()
        log.touch()
        return Attempt(
            member,
            command,
            self.record["commit"],
            state,
            log,
            from_start,
            progress_before,
            seconds_before,
            before,
        )

    def execute(self, attempt: Attempt) -> None:
        """The member's command, stopped at the call's budget at the latest."""
        state = attempt.state
        launched = list(attempt.command)
        if attempt.member.continues:
            deadline = time.time() + (
                self.budget_end - time.monotonic() - DEADLINE_MARGIN
            )
            launched += [f"--run-dir={state['run_dir']}", f"--deadline={deadline:.3f}"]
        try:
            attempt.code = run_logged(
                low_priority(launched),
                cwd=self.root,
                env=self.env,
                log=attempt.log,
                phase=attempt.member.name,
                timeout=max(0.1, self.budget_end - time.monotonic()),
            )
        except subprocess.TimeoutExpired:
            attempt.stopped = True

    def conclude(self, attempt: Attempt, after: SourceState, cut: bool) -> None:
        """A member that ran to its end, or one the checkout drifted under."""
        commit = self.record["commit"]
        result = self.result(attempt, attempt.code)
        result.source_before, result.source_after = attempt.before, after
        if attempt.coherent and not cut:
            summarize(result, commit)
        if cut:
            result.problems.append("member was cut off at the call's budget")
        for phase, source in (("before", attempt.before), ("after", after)):
            if source.commit != commit:
                result.problems.append(
                    f"source commit drift {phase} member: {source.commit}"
                )
            if source.status:
                result.problems.append(f"source dirty {phase} member: {source.status}")
        if result.problems:
            result.passed = False
        self.done(attempt, result)

    def result(self, attempt: Attempt, code: int) -> Result:
        state = attempt.state
        return Result(
            attempt.member.name,
            attempt.command,
            code,
            state["seconds"],
            str(attempt.log),
            logs=state["logs"],
        )

    def done(self, attempt: Attempt, result: Result) -> None:
        record = cast(ResultRecord, asdict(result))
        attempt.state["done"], attempt.state["result"] = True, record
        self.save()

    def cut(self, attempt: Attempt) -> str:
        """A member cut at the budget; two full calls in a row without a new
        result end it as incomplete evidence (decision 6)."""
        state = attempt.state
        progress_after, left = scenario_progress(state["run_dir"])
        if attempt.from_start:
            state["streak"] = (
                0 if progress_after > attempt.progress_before else state["streak"] + 1
            )
        if state["streak"] < 2:
            self.save()
            return "cut"
        result = self.result(attempt, attempt.code)
        if attempt.member.continues and not left and not progress_after:
            # The child never recorded its list: the build or the sanitized
            # Cargo tests outlasted both calls. The driver listed it.
            left = state.get("scenarios", [])
            if not left:
                result.problems.append(
                    "no progress in two calls: the scenario list could not be "
                    "read, from the child's record or the driver's listing"
                )
                self.done(attempt, result)
                return "done"
        result.problems.append(
            f"no progress in two calls: {len(left)} scenarios never ran to a "
            f"result: {', '.join(left)}"
            if attempt.member.continues
            else "no progress in two calls: the member did not finish in either"
        )
        self.done(attempt, result)
        return "done"

    def listing(self, command: list[str]) -> list[str]:
        """The member's scenarios, from its driver's listing, which builds
        nothing; within the call's budget."""
        remaining = self.budget_end - time.monotonic()
        if remaining <= 0:
            return []
        try:
            listed = subprocess.run(
                [*command, "--list"],
                cwd=self.root,
                capture_output=True,
                text=True,
                timeout=min(60.0, remaining),
                check=False,
            )
        except (OSError, subprocess.TimeoutExpired):
            return []
        return listed.stdout.split() if listed.returncode == 0 else []

    def end(self, code: int, ended: str) -> int:
        self.call.update(
            ended_at=utc_now(),
            seconds=round(time.monotonic() - self.started, 1),
            exit=code,
            ended=ended,
        )
        self.save()
        return code

    def continuation(self) -> str:
        record = self.record
        members = [f"--member {name}" for name in record["member_names"]]
        return " ".join(
            [
                "python3 tools/migration.py deep --continue",
                f"--jobs {record['jobs']}",
                *members,
                f"--call-seconds {record['call_seconds']:g}",
                *record["selectors"],
            ]
        )

    def report(self) -> int:
        record = self.record
        results = [
            result
            for name in record["selected_members"]
            if (result := record["members"][name]["result"]) is not None
        ]
        selectors = record["selectors"]
        rotation = len(record["selected_members"]) < len(self.members)
        partial = bool(selectors) or rotation
        passed = all(result["passed"] for result in results)
        code = PASSED if passed else FAILED
        self.end(code, "finished")
        calls = record["calls"]
        report = {
            "schema_version": 2,
            "commit": record["commit"],
            "started_at": record["started_at"],
            "selectors": selectors,
            "selected_members": record["selected_members"],
            "rotation": rotation,
            "partial": partial,
            "complete": not partial
            and len(results) == len(self.members)
            and all(
                result["simulation_report"] is not None and not result["problems"]
                for result in results
            ),
            "jobs": record["jobs"],
            "seconds": round(
                sum(call["seconds"] for call in calls if call["seconds"] is not None),
                1,
            ),
            "calls_without_end": sum(call["ended_at"] is None for call in calls),
            "calls": calls,
            "results": results,
            "passed": passed,
        }
        write_json(self.out / "report.json", report)
        for result in results:
            status = "ok  " if result["passed"] else "FAIL"
            print(
                f"{status} {result['name']}: {result['scenarios']} scenarios, "
                f"{len(result['failures'])} failed, exit {result['exit']}, "
                f"{result['seconds']} s",
                flush=True,
            )
            for problem in result["problems"]:
                print(f"     {problem}", flush=True)
            if result["original_reports"]:
                print(
                    f"     {len(result['original_reports'])} sanitizer reports also "
                    "in the original",
                    flush=True,
                )
        print(f"Deep report: {self.out / 'report.json'}", flush=True)
        return code
