"""Small observable subprocess and file-lock helpers for validation tools."""

import codecs
import errno
import json
import os
import re
import select
import signal
import socket
import subprocess
import sys
import time
import uuid
from collections.abc import Callable, Generator, Mapping, Sequence
from contextlib import ExitStack, contextmanager, nullcontext, suppress
from datetime import datetime, timezone
from pathlib import Path
from typing import BinaryIO, Literal, NamedTuple, NotRequired, TypedDict, cast

HEARTBEAT_SECONDS = 15
PathArgument = str | os.PathLike[str]


class LockHolder(TypedDict):
    """Diagnostic metadata for one cooperating validation process."""

    pid: int
    host: str
    label: str
    mode: Literal["shared", "exclusive"]
    started_at: float
    # The scope whose CPU weight a build slot's holder raised (#1357).
    scope: NotRequired[str]


def run_logged(
    command: Sequence[PathArgument],
    *,
    cwd: PathArgument | None,
    env: Mapping[str, str] | None,
    log: PathArgument,
    phase: str,
    heartbeat: float = HEARTBEAT_SECONDS,
    stream: bool = False,
    timeout: float | None = None,
) -> int:
    """Retain complete output and report bounded progress even for quiet commands."""
    log = Path(log)
    print(f"{phase}: {' '.join(map(str, command))}; log: {log}", flush=True)
    started = time.monotonic()
    position = 0
    decoder = codecs.getincrementaldecoder("utf-8")("replace")
    next_heartbeat = started + heartbeat
    with log.open("w") as output:
        reader, writer = os.pipe() if os.name == "posix" else (None, None)
        # A held build slot stays held by the supervisor and the command until
        # both exit, not just until this driver does (#1178).
        held = HELD_SLOTS if reader is not None else ()
        supervised = [
            sys.executable,
            __file__,
            str(reader),
            ",".join(map(str, held)),
            *map(str, command),
        ]
        process = subprocess.Popen(
            supervised if reader is not None else command,
            cwd=cwd,
            env=env,
            stdout=output,
            stderr=subprocess.STDOUT,
            start_new_session=os.name == "posix",
            pass_fds=(reader, *held) if reader is not None else (),
        )
        if reader is not None:
            os.close(reader)
        try:
            while True:
                try:
                    code = process.wait(timeout=min(0.2, heartbeat))
                except subprocess.TimeoutExpired:
                    code = None
                now = time.monotonic()
                if code is None and timeout is not None and now - started >= timeout:
                    raise subprocess.TimeoutExpired(command, timeout)
                if stream:
                    with log.open("rb") as log_reader:
                        log_reader.seek(position)
                        text = decoder.decode(log_reader.read(), final=code is not None)
                        position = log_reader.tell()
                    if text:
                        print(text, end="", flush=True)
                if code is not None:
                    break
                if now >= next_heartbeat:
                    print(
                        f"{phase}: running {now - started:.1f}s; log bytes: {log.stat().st_size}; log: {log}",
                        flush=True,
                    )
                    next_heartbeat = now + heartbeat
        finally:
            # The supervisor owns the command's session. EOF kills its group even
            # when this driver dies from SIGKILL and cannot run Python cleanup.
            if writer is not None:
                os.close(writer)
            elif process.poll() is None:
                process.kill()
            process.wait()
    print(
        f"{phase}: exit {code} after {time.monotonic() - started:.1f}s; log: {log}",
        flush=True,
    )
    return code


# Full preflights and builds that may run at once on this clone, each holding
# one slot file (#1178). #1170's medians: a full preflight took 289 s alone,
# 452 s beside one other and 774 s beside two. With two slots, three runs end
# no later than three at once (a pair at 452 s, then the third alone at 289 s:
# about 741 s against 774 s) and the host never carries the three builds that
# overloaded it; one slot would take 867 s for the three.
BUILD_SLOTS = 2
# Set while a process holds a build slot, and inherited by its children: a
# preflight's steps run `migration.py` and tool tests that would otherwise
# wait for a third slot while their parent holds one.
SLOT_VARIABLE = "OPENTTD_BUILD_SLOT"
# The folder, beside the slot files, of the lane of early Rust checks. A run
# there names the lane's lock in SLOT_VARIABLE, but shares the host with every
# holder and has no share of the cores for `workers`.
LANE = "early-rust"
# The descriptor of the build slot this process holds, if any, which
# run_logged hands to the commands it supervises.
HELD_SLOTS: tuple[int, ...] = ()


# The CPU weight of an agent's scope while it holds a build slot, against the
# default 100 of the others; niceness ranks processes only within a scope. At a
# load of 38, four busy processes got 3.4 times the CPU time at 800 that they
# got at 100 (#1357). `0` in the variable leaves the weight alone, as tests must.
WEIGHT = "800"
WEIGHT_VARIABLE = "OPENTTD_SLOT_WEIGHT"
# Names the records, beside the slots', of runs that are `weighted` without a slot.
WEIGHTED = "weighted"
CGROUP = Path("/proc/self/cgroup")
# How often a waiter asks again whether its pull request is reviewed, and how
# long one answer may take.
ASK_SECONDS = 300
ANSWER_SECONDS = 60
# The first waiter polls faster than runs of older code, which poll every 0.1 s
# in no order: it takes most freed slots, and they still take some.
FIRST_POLL = 0.02


class Waiter(NamedTuple):
    """A run waiting for a build slot. Waiters sort in the order they are served:
    a run of a reviewed pull request, then a full preflight, then the longest
    wait (#1357)."""

    unreviewed: bool
    build: bool
    since: float
    pid: int
    label: str
    lane: bool = False  # it also waits for the lane of early Rust checks
    busy: bool = False  # it runs its Rust checks there, and needs a slot after


class Request(NamedTuple):
    """What decides a run's place among the waiters."""

    preflight: bool = False  # a full preflight, which goes before a build
    since: float | None = None  # when its wait began, if before now
    # A command that exits 0 when the run's pull request is reviewed and 1 when
    # it is not; any other status leaves the last answer.
    reviewed: Sequence[str] = ()
    was_reviewed: bool = False  # the answer until that command gives one
    weigh: bool = False  # raise the CPU weight of the agent's scope meanwhile
    lane: Path | None = None  # the folder of the lane of early Rust checks


FROM_NOW = Request()


# One line for each wait for a build slot, beside the slots themselves: a
# worktree's own logs go with it at housekeeping (#1604).
WAITS = "waits.jsonl"


class Wait(TypedDict):
    at: str  # when the wait ended, in UTC
    label: str
    seconds: int
    slot: str


def record_wait(directory: Path, label: str, seconds: int, slot: str) -> None:
    """Append one wait. A log that cannot be written never stops a build."""
    at = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    line = json.dumps(Wait(at=at, label=label, seconds=seconds, slot=slot))
    try:
        with open(directory / WAITS, "a", encoding="utf-8") as log:
            log.write(line + "\n")
    except OSError as error:
        print(f"{label}: wait not logged: {error}", flush=True)


def waits_since(directory: Path, since: datetime) -> list[int]:
    """The seconds of each wait logged since then; a broken line is skipped."""
    try:
        lines = (directory / WAITS).read_text(errors="replace").splitlines()
    except OSError:
        return []
    found = []
    for line in lines:
        try:
            entry = json.loads(line)
            if datetime.fromisoformat(entry["at"]) >= since:
                found.append(int(entry["seconds"]))
        except (ValueError, KeyError, TypeError):
            continue
    return found


def waiting_folder(directory: Path) -> Path:
    return directory / "waiting"


def waiters(directory: Path) -> list[Waiter]:
    """The live waiters, first served first. Each holds a lock on its own file,
    so the file of one that was killed is unlocked, and is removed."""
    if os.name == "nt":
        return []
    import fcntl

    found = []
    for path in waiting_folder(directory).glob("*.json"):
        try:
            with path.open("rb") as handle:
                try:
                    fcntl.flock(handle, fcntl.LOCK_SH | fcntl.LOCK_NB)
                except BlockingIOError:
                    found.append(Waiter(*json.loads(handle.read())))
                else:
                    path.unlink(missing_ok=True)
        except (OSError, ValueError, TypeError):
            continue
    return sorted(found)


class _Turn:
    """This process's place among the waiters of a directory."""

    def __init__(
        self, directory: Path, label: str, request: Request, lane: bool = False
    ) -> None:
        self.directory, self.request = directory, request
        since = time.time() if request.since is None else request.since
        self.waiter = Waiter(
            not request.was_reviewed,
            not request.preflight,
            since,
            os.getpid(),
            label,
            lane,
        )
        self.path: Path | None = None
        self.handle: BinaryIO | None = None
        self.question: subprocess.Popen[bytes] | None = None
        self.asked = -float(ASK_SECONDS)

    def join(self) -> None:
        """Appear among the waiters, under a file that is locked before it has a
        name they read."""
        if os.name == "nt":
            return
        import fcntl

        folder = waiting_folder(self.directory)
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / f"{os.getpid()}-{uuid.uuid4().hex}.json"
        temporary = path.with_suffix(".tmp")
        handle = cast(BinaryIO, temporary.open("w+b"))
        fcntl.flock(handle, fcntl.LOCK_EX)
        handle.write(json.dumps(self.waiter).encode())
        handle.flush()
        temporary.replace(path)
        # On a change of place the old file goes only now, so that this process
        # is always among the waiters.
        self._withdraw()
        self.path, self.handle = path, handle

    def first(self) -> bool:
        """Whether no other live waiter goes before this one to a build slot. A
        busy one cannot take it yet."""
        return not any(not other.busy for other in self.ahead())

    def reserved(self) -> int:
        """How many free slots this run leaves to the busy waiters before it, one
        each. Only a build leaves any: it holds a slot for longer than their Rust
        checks last (#1411)."""
        return sum(other.busy for other in self.ahead()) if self.waiter.build else 0

    def ahead(self) -> list[Waiter]:
        return [
            other
            for other in waiters(self.directory)
            if other.pid != self.waiter.pid and other < self.waiter
        ]

    def first_in_lane(self) -> bool:
        """Whether no other live waiter goes before this one to the lane."""
        return not any(
            other < self.waiter
            for other in waiters(self.directory)
            if other.pid != self.waiter.pid and other.lane and not other.busy
        )

    def start_lane(self) -> None:
        """Stay in the queue while the Rust checks run in the lane."""
        self.waiter = self.waiter._replace(busy=True)
        self.join()

    def ask(self) -> None:
        """Read the answer on the pull request's review, or ask for it, without
        waiting: the first waiter must not hold up the others."""
        now = time.monotonic()
        if self.question is None:
            if self.request.reviewed and now - self.asked >= ASK_SECONDS:
                self.asked = now
                self.question = subprocess.Popen(
                    self.request.reviewed,
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    start_new_session=True,
                )
            return
        code = self.question.poll()
        if code is None and now - self.asked < ANSWER_SECONDS:
            return
        self._end_question()
        if code in (0, 1) and self.waiter.unreviewed != bool(code):
            self.waiter = self.waiter._replace(unreviewed=bool(code))
            self.join()

    def _end_question(self) -> None:
        if self.question is not None:
            if self.question.poll() is None:
                # Windows has no process group to end, and no queue to leave.
                if os.name == "posix":
                    os.killpg(self.question.pid, signal.SIGKILL)
                else:
                    self.question.kill()
            self.question.wait()
            self.question = None

    def leave(self) -> None:
        self._end_question()
        self._withdraw()

    def _withdraw(self) -> None:
        if self.path is not None:
            self.path.unlink(missing_ok=True)
        if self.handle is not None:
            self.handle.close()
        self.path = self.handle = None


# The place a run keeps as it leaves the lane, until its wait for a slot has one of
# its own: a build would take the slot in between (#1411).
KEPT: list[_Turn] = []


def leave_kept() -> None:
    while KEPT:
        KEPT.pop().leave()


def own_scope() -> str | None:
    """The systemd scope T3 Code runs this process's agent in; None elsewhere,
    and without cgroup v2, whose one line starts `0::`."""
    try:
        group = CGROUP.read_text()
    except OSError:
        return None
    found = re.fullmatch(r"0::\S*/(t3code-claude-[\w-]+\.scope)\n", group)
    return found[1] if found else None


def set_weight(scope: str, weight: str) -> None:
    """Set a scope's CPU weight, or unset it with an empty one. A failure costs
    speed only."""
    with suppress(OSError, subprocess.SubprocessError):
        subprocess.run(
            [
                "systemctl", "--user", "set-property", "--runtime",
                scope, f"CPUWeight={weight}",
            ],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=10,
            check=False,
        )  # fmt: skip


def unweigh(directory: Path, scope: str) -> None:
    """Unset the weight of a scope in which no live process holds a slot or is
    `weighted`."""
    held = {
        owner.get("scope")
        for path in (*directory.glob("build-slot-*.lock"), directory / WEIGHTED)
        for owner in holders(path)
    }
    if scope not in held:
        set_weight(scope, "")


@contextmanager
def weighted(directory: Path) -> Generator[None, None, None]:
    """Run at a slot holder's CPU weight without a slot; DIRECTORY is that of the
    slots. A process of its own resets the weight once this one leaves or dies,
    which it sees by the end of its input: a killed one cannot, and no next holder
    would, as for a slot (#1411)."""
    scope = own_scope() if os.environ.get(WEIGHT_VARIABLE) != "0" else None
    if scope is None:
        yield
        return
    path = directory / WEIGHTED
    path.with_name(path.name + ".holders").mkdir(parents=True, exist_ok=True)
    reset = [sys.executable, __file__, "unweigh", str(directory), scope]
    with (
        subprocess.Popen(
            [*reset, str(os.getpid())], stdin=subprocess.PIPE, start_new_session=True
        ),
        holding(path, "weighted", True, scope),
    ):
        set_weight(scope, WEIGHT)
        yield


def reset_weight(directory: Path, scope: str, pid: str) -> None:
    """Wait until the `weighted` process PID leaves or dies, then unset the weight.
    Its record goes first: a killed process may still have a PID."""
    sys.stdin.read()
    for record in (directory / f"{WEIGHTED}.holders").glob(f"{pid}-*.json"):
        record.unlink(missing_ok=True)
    unweigh(directory, scope)


def workers() -> int:
    """Processes to run at once: the cores the 1-minute load leaves idle, and in
    a build slot at least the slot's share of the cores. The load counts what the
    slots already bound, so on a busy host it left each build two compiles while
    a third of the CPU was idle (#1408)."""
    cores = os.cpu_count() or 2
    free = max(2, cores - round(os.getloadavg()[0]))
    held = os.environ.get(SLOT_VARIABLE)
    if not held or Path(held).parent.name == LANE:
        return free
    return max(free, cores // BUILD_SLOTS)


class Slot(NamedTuple):
    """A held build slot: the whole seconds waited for it, and the descriptor of
    its lock file, which a child keeps the slot held by inheriting; or, with
    lane, the lane of early Rust checks instead. REVIEWED is the last answer on
    the run's pull request, for its second wait."""

    waited: int
    fileno: int
    lane: bool = False
    reviewed: bool = False


def lock_operations(
    shared: bool,
) -> tuple[Callable[[BinaryIO], None], Callable[[BinaryIO], None]]:
    """Nonblocking acquire and release of a lock file, for this platform.

    POSIX shared locks let ordinary games overlap. Windows uses exclusive byte
    locks for both modes."""
    if os.name == "nt":
        import msvcrt

        def acquire(handle: BinaryIO) -> None:
            handle.seek(0)
            msvcrt.locking(handle.fileno(), msvcrt.LK_NBLCK, 1)

        def release(handle: BinaryIO) -> None:
            handle.seek(0)
            msvcrt.locking(handle.fileno(), msvcrt.LK_UNLCK, 1)
    else:
        import fcntl

        def acquire(handle: BinaryIO) -> None:
            fcntl.flock(
                handle, (fcntl.LOCK_SH if shared else fcntl.LOCK_EX) | fcntl.LOCK_NB
            )

        def release(handle: BinaryIO) -> None:
            fcntl.flock(handle, fcntl.LOCK_UN)

    return acquire, release


def open_lock(path: Path) -> BinaryIO:
    """A lock file opened for locking, with the byte Windows locks."""
    path.parent.mkdir(parents=True, exist_ok=True)
    path.with_name(path.name + ".holders").mkdir(exist_ok=True)
    handle = cast(BinaryIO, path.open("a+b"))
    if os.name == "nt" and path.stat().st_size == 0:
        handle.write(b"\0")
        handle.flush()
    return handle


def contended(error: OSError) -> bool:
    """Whether a nonblocking acquire failed because another process holds it."""
    if error.errno not in (errno.EAGAIN, errno.EACCES, errno.EDEADLK):
        raise error
    return True


def holders(path: Path, live: bool = True) -> list[LockHolder]:
    """The recorded holders of a lock file; with live, only those whose
    process still runs."""
    owners: list[LockHolder] = []
    for owner in path.with_name(path.name + ".holders").glob("*.json"):
        try:
            data = cast(LockHolder, json.loads(owner.read_text()))
            if live and os.name == "posix" and data["host"] == socket.gethostname():
                os.kill(data["pid"], 0)
            owners.append(data)
        except (OSError, ValueError, KeyError):
            continue
    return owners


@contextmanager
def holding(
    path: Path, label: str, shared: bool, scope: str | None = None
) -> Generator[None, None, None]:
    """Record this process as a holder of a lock it has taken, while it holds it."""
    owner = (
        path.with_name(path.name + ".holders")
        / f"{os.getpid()}-{uuid.uuid4().hex}.json"
    )
    holder: LockHolder = {
        "pid": os.getpid(),
        "host": socket.gethostname(),
        "label": label,
        "mode": "shared" if shared else "exclusive",
        "started_at": time.time(),
    }
    if scope is not None:
        holder["scope"] = scope
    try:
        owner.write_text(json.dumps(holder))
        yield
    finally:
        owner.unlink(missing_ok=True)


@contextmanager
def file_lock(
    path: PathArgument,
    *,
    shared: bool = False,
    label: str | None = None,
    heartbeat: float = HEARTBEAT_SECONDS,
) -> Generator[None, None, None]:
    """Coordinate cooperating processes and expose waiting/holder metadata.

    POSIX shared locks let ordinary games overlap. Windows uses exclusive byte
    locks for both modes. Metadata is diagnostic only; OS locks enforce exclusion.
    """
    path = Path(path)
    label = label or str(path)
    acquire, release = lock_operations(shared)
    with open_lock(path) as handle:
        started = time.monotonic()
        next_notice = started
        waited = False
        while True:
            try:
                acquire(handle)
                break
            except OSError as error:
                waited = contended(error)
                now = time.monotonic()
                if now >= next_notice:
                    print(
                        f"{label}: waiting {now - started:.1f}s; holders: {json.dumps(holders(path))}; lock: {path}",
                        flush=True,
                    )
                    next_notice = now + heartbeat
                time.sleep(min(0.1, heartbeat))
        try:
            with holding(path, label, shared):
                if waited:
                    print(
                        f"{label}: acquired after {time.monotonic() - started:.1f}s; lock: {path}",
                        flush=True,
                    )
                yield
        finally:
            release(handle)


def _acquire_first(
    paths: list[Path], handles: list[BinaryIO], reserved: int = 0
) -> tuple[Path, BinaryIO] | None:
    """Lock the first free path if RESERVED others are free too. Only their locks
    tell, so it takes those for a moment."""
    acquire, release = lock_operations(shared=False)
    taken: list[tuple[Path, BinaryIO]] = []
    for path, handle in zip(paths, handles, strict=True):
        try:
            acquire(handle)
        except OSError as error:
            contended(error)
            continue
        taken.append((path, handle))
        if len(taken) > reserved:
            break
    first = taken.pop(0) if len(taken) > reserved else None
    for _, handle in taken:
        release(handle)
    return first


def _take_slot(
    turn: _Turn, paths: list[Path], handles: list[BinaryIO]
) -> tuple[tuple[Path, BinaryIO] | None, bool]:
    """The slot this run may take now, if any, and whether it is next to take one."""
    if not turn.first():
        return None, False
    reserved = turn.reserved()
    held = _acquire_first(paths, handles, reserved)
    if held is not None and not turn.first():
        # One that goes before this run joined since: it gets the slot.
        lock_operations(shared=False)[1](held[1])
        return None, False
    return held, not reserved


@contextmanager
def _hold_slot(
    path: Path,
    handle: BinaryIO,
    label: str,
    waited: int | None,
    weigh: bool,
) -> Generator[Slot, None, None]:
    seconds = waited or 0
    scope = None
    previous = os.environ.get(SLOT_VARIABLE)
    global HELD_SLOTS
    try:
        # Records left by a holder killed with its slot are stale now, and so is
        # the weight it raised.
        left = {owner.get("scope") for owner in holders(path, live=False)}
        for stale in path.with_name(path.name + ".holders").glob("*.json"):
            stale.unlink(missing_ok=True)
        for killed in left - {None}:
            unweigh(path.parent, cast(str, killed))
        if weigh and os.environ.get(WEIGHT_VARIABLE) != "0":
            scope = own_scope()
        with holding(path, label, False, scope):
            if scope is not None:
                set_weight(scope, WEIGHT)
            if waited is not None:
                print(f"{label}: got {path.name} after {seconds}s", flush=True)
            os.environ[SLOT_VARIABLE] = str(path)
            HELD_SLOTS = (handle.fileno(),) if os.name == "posix" else ()
            yield Slot(seconds, handle.fileno())
    finally:
        HELD_SLOTS = ()
        if scope is not None:
            unweigh(path.parent, scope)
        if previous is None:
            os.environ.pop(SLOT_VARIABLE, None)
        else:
            os.environ[SLOT_VARIABLE] = previous
        lock_operations(shared=False)[1](handle)


@contextmanager
def try_build_slot(
    directory: PathArgument,
    *,
    label: str,
    slots: int = BUILD_SLOTS,
    request: Request = FROM_NOW,
) -> Generator[Slot | None, None, None]:
    """Acquire a free build slot without waiting, or yield None if all are held
    or another run waits for one before this one.

    Callers check SLOT_VARIABLE first so None unambiguously means every slot
    is contended.
    """
    directory = Path(directory)
    paths = [directory / f"build-slot-{number}.lock" for number in range(1, slots + 1)]
    with ExitStack() as files:
        handles = [files.enter_context(open_lock(path)) for path in paths]
        turn = _Turn(directory, label, request)
        held, _ = _take_slot(turn, paths, handles)
        leave_kept()
        if held is None:
            yield None
            return
        with _hold_slot(held[0], held[1], label, None, request.weigh) as slot:
            yield slot


@contextmanager
def build_slot(
    directory: PathArgument,
    *,
    label: str,
    heartbeat: float = HEARTBEAT_SECONDS,
    slots: int = BUILD_SLOTS,
    request: Request = FROM_NOW,
) -> Generator[Slot | None, None, None]:
    """Hold one of the clone's build slots for a full preflight or build.

    A process takes the first slot file it can lock; while every slot is held
    it waits, printing at once and then every heartbeat what it waits on, and
    once the seconds it waited when it gets one. A lone run takes an
    uncontended lock and prints nothing. A process whose environment already
    names a slot is inside one, takes none and yields None. While held, the
    slot's path is in SLOT_VARIABLE of os.environ, restored at release.

    Waiters are served in Waiter's order: only the first tries the slot files. A
    build behind runs busy in the lane leaves each of them one free slot.
    A run of code from before the order joins no queue and tries them beside it.

    With ``request.lane``, a waiter takes that folder's one lock instead when it comes
    free before a slot, and stays among the waiters as busy while it holds it and
    until this process waits again or ends.
    """
    if os.environ.get(SLOT_VARIABLE):
        yield None
        return
    directory = Path(directory)
    paths = [directory / f"build-slot-{number}.lock" for number in range(1, slots + 1)]
    with ExitStack() as files:
        handles = [files.enter_context(open_lock(path)) for path in paths]
        started = time.monotonic()
        next_notice = started
        waited = False
        held = None
        lane_path = request.lane and request.lane / "build-slot-1.lock"
        if lane_path is not None:
            lane_handle = files.enter_context(open_lock(lane_path))
        turn = _Turn(directory, label, request, lane_path is not None)
        in_lane = False
        files.callback(lambda: KEPT.append(turn) if in_lane else turn.leave())
        turn.join()
        leave_kept()
        while held is None:
            held, first = _take_slot(turn, paths, handles)
            if held is None and lane_path is not None and turn.first_in_lane():
                held = _acquire_first([lane_path], [lane_handle])
                in_lane = held is not None
            if held is not None:
                break
            now = time.monotonic()
            if not first and now - started < 1:
                # Runs that start together pass through the queue one by one,
                # which is no wait while slots are free.
                time.sleep(FIRST_POLL)
                continue
            waited = True
            turn.ask()
            if now >= next_notice:
                # A slot's one record names its holder even after a killed
                # driver's children keep it: a new holder clears the old.
                waiting = [
                    owner for path in paths for owner in holders(path, live=False)
                ]
                print(
                    f"{label}: waiting {now - started:.0f}s for a build slot; "
                    f"holders: {', '.join(owner['label'] for owner in waiting) or 'unrecorded'}; "
                    f"slots: {directory}",
                    flush=True,
                )
                next_notice = now + heartbeat
            time.sleep(min(FIRST_POLL if first else 0.1, heartbeat))
        if in_lane:
            turn.start_lane()
        else:
            turn.leave()
        path, handle = held
        # An uncontended slot cost no wait, however long the lock call took.
        waited_seconds = round(time.monotonic() - started) if waited else None
        if waited_seconds is not None:
            # A lane is named apart: it is no build slot.
            name = LANE if in_lane else path.stem
            record_wait(directory, label, waited_seconds, name)
        weigh = request.weigh and not in_lane
        # The lane compiles with two jobs beside two builds: at the default weight
        # one compile took 19 to 24 s, at theirs 9 s (#1411).
        raised = weighted(directory) if request.weigh and in_lane else nullcontext()
        with raised, _hold_slot(path, handle, label, waited_seconds, weigh) as slot:
            yield slot._replace(lane=in_lane, reviewed=not turn.waiter.unreviewed)


if __name__ == "__main__":
    if sys.argv[1] == "unweigh":
        reset_weight(Path(sys.argv[2]), *sys.argv[3:])
        sys.exit()
    reader = int(sys.argv[1])
    held = tuple(int(fd) for fd in sys.argv[2].split(",") if fd)
    process = subprocess.Popen(sys.argv[3:], pass_fds=held)
    while process.poll() is None:
        ready, _, _ = select.select([reader], [], [], 0.1)
        if ready and not os.read(reader, 1):
            os.killpg(os.getpgrp(), signal.SIGKILL)
    returncode = cast(int, process.returncode)
    sys.exit(returncode if returncode >= 0 else 128 - returncode)
