"""Small observable subprocess and file-lock helpers for validation tools."""

import codecs
import errno
import json
import os
import select
import signal
import socket
import subprocess
import sys
import time
import uuid
from collections.abc import Callable, Generator, Mapping, Sequence
from contextlib import ExitStack, contextmanager
from pathlib import Path
from typing import BinaryIO, Literal, NamedTuple, TypedDict, cast

HEARTBEAT_SECONDS = 15
PathArgument = str | os.PathLike[str]


class LockHolder(TypedDict):
    """Diagnostic metadata for one cooperating validation process."""

    pid: int
    host: str
    label: str
    mode: Literal["shared", "exclusive"]
    started_at: float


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
# The descriptor of the build slot this process holds, if any, which
# run_logged hands to the commands it supervises.
HELD_SLOTS: tuple[int, ...] = ()


# Added to the niceness of the commands agents run outside a build slot (#1357).
NICENESS = 10


def yield_priority() -> None:
    """Let the desktop and the builds in slots go before this process and its
    children, unless it runs inside a slot itself: ten agents' checks outside
    the slots took the CPU stall share to 61% (#1357)."""
    if os.name == "posix" and not os.environ.get(SLOT_VARIABLE):
        current = os.getpriority(os.PRIO_PROCESS, 0)
        os.nice(max(0, NICENESS - current))


class Slot(NamedTuple):
    """A held build slot: the whole seconds waited for it, and the descriptor of
    its lock file, which a child keeps the slot held by inheriting."""

    waited: int
    fileno: int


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
def holding(path: Path, label: str, shared: bool) -> Generator[None, None, None]:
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
    paths: list[Path], handles: list[BinaryIO], acquire: Callable[[BinaryIO], None]
) -> tuple[Path, BinaryIO] | None:
    for path, handle in zip(paths, handles, strict=True):
        try:
            acquire(handle)
            return path, handle
        except OSError as error:
            contended(error)
    return None


@contextmanager
def _hold_slot(
    path: Path,
    handle: BinaryIO,
    label: str,
    waited: int | None,
    release: Callable[[BinaryIO], None],
) -> Generator[Slot, None, None]:
    seconds = waited or 0
    previous = os.environ.get(SLOT_VARIABLE)
    global HELD_SLOTS
    try:
        # Records left by a holder killed with its slot are stale now.
        for stale in path.with_name(path.name + ".holders").glob("*.json"):
            stale.unlink(missing_ok=True)
        with holding(path, label, shared=False):
            if waited is not None:
                print(f"{label}: got {path.name} after {seconds}s", flush=True)
            os.environ[SLOT_VARIABLE] = str(path)
            HELD_SLOTS = (handle.fileno(),) if os.name == "posix" else ()
            yield Slot(seconds, handle.fileno())
    finally:
        HELD_SLOTS = ()
        if previous is None:
            os.environ.pop(SLOT_VARIABLE, None)
        else:
            os.environ[SLOT_VARIABLE] = previous
        release(handle)


@contextmanager
def try_build_slot(
    directory: PathArgument, *, label: str, slots: int = BUILD_SLOTS
) -> Generator[Slot | None, None, None]:
    """Acquire a free build slot without waiting, or yield None if all are held.

    Callers check SLOT_VARIABLE first so None unambiguously means every slot
    is contended.
    """
    directory = Path(directory)
    paths = [directory / f"build-slot-{number}.lock" for number in range(1, slots + 1)]
    acquire, release = lock_operations(shared=False)
    with ExitStack() as files:
        handles = [files.enter_context(open_lock(path)) for path in paths]
        held = _acquire_first(paths, handles, acquire)
        if held is None:
            yield None
            return
        with _hold_slot(held[0], held[1], label, None, release) as slot:
            yield slot


@contextmanager
def build_slot(
    directory: PathArgument,
    *,
    label: str,
    heartbeat: float = HEARTBEAT_SECONDS,
    slots: int = BUILD_SLOTS,
) -> Generator[Slot | None, None, None]:
    """Hold one of the clone's build slots for a full preflight or build.

    A process takes the first slot file it can lock; while every slot is held
    it waits, printing at once and then every heartbeat what it waits on, and
    once the seconds it waited when it gets one. A lone run takes an
    uncontended lock and prints nothing. A process whose environment already
    names a slot is inside one, takes none and yields None. While held, the
    slot's path is in SLOT_VARIABLE of os.environ, restored at release.
    """
    if os.environ.get(SLOT_VARIABLE):
        yield None
        return
    directory = Path(directory)
    paths = [directory / f"build-slot-{number}.lock" for number in range(1, slots + 1)]
    acquire, release = lock_operations(shared=False)
    with ExitStack() as files:
        handles = [files.enter_context(open_lock(path)) for path in paths]
        started = time.monotonic()
        next_notice = started
        waited = False
        held = None
        while held is None:
            held = _acquire_first(paths, handles, acquire)
            if held is not None:
                break
            waited = True
            now = time.monotonic()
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
            time.sleep(min(0.1, heartbeat))
        path, handle = held
        # An uncontended slot cost no wait, however long the lock call took.
        waited_seconds = round(time.monotonic() - started) if waited else None
        with _hold_slot(path, handle, label, waited_seconds, release) as slot:
            yield slot


if __name__ == "__main__":
    reader = int(sys.argv[1])
    held = tuple(int(fd) for fd in sys.argv[2].split(",") if fd)
    process = subprocess.Popen(sys.argv[3:], pass_fds=held)
    while process.poll() is None:
        ready, _, _ = select.select([reader], [], [], 0.1)
        if ready and not os.read(reader, 1):
            os.killpg(os.getpgrp(), signal.SIGKILL)
    returncode = cast(int, process.returncode)
    sys.exit(returncode if returncode >= 0 else 128 - returncode)
