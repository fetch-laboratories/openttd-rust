"""A simulation run that outlasts one call: `tools/simulate.py --run-dir DIR`.

`deep` passes a run directory to its two whole-set members (#893). The child
keeps one result file per finished scenario there, so the next call runs only
the scenarios that have none, and refuses to continue on another commit, other
options or another build. A `--deadline` ends the call before `deep`'s budget:
the child starts no further scenario, ends its games and prints `Unfinished:`.
"""

import contextlib
import fcntl
import hashlib
import json
import os
import shutil
import signal
import sys
import threading
import time
from collections.abc import Generator, Mapping, Sequence
from pathlib import Path
from typing import Any
from urllib.parse import quote

# A run record this code does not know is refused, not misread.
VERSION = 1
RECORD = "run.json"
LOCK = "run.lock"
RESULTS = "results"
# What a refusal prints; deep reads it from the member's log.
REFUSED = "Continue refused:"
UNFINISHED = "Unfinished:"
# Exit status of a child ended at its deadline, or by a link input that changed,
# when no run_logged supervisor leads its process group.
STOPPED = 3


class Refused(Exception):
    """The run directory cannot be continued by this call."""


def write_json(path: Path, value: object) -> None:
    """Write-then-rename: a call killed while writing leaves the old file."""
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(json.dumps(value, indent=2) + "\n")
    temporary.replace(path)


def file_digest(path: Path) -> str:
    sha = hashlib.sha256()
    with path.open("rb") as handle:
        while chunk := handle.read(1 << 20):
            sha.update(chunk)
    return sha.hexdigest()


def tree_digests(folder: Path) -> dict[str, str]:
    """Every file of one runtime copy, executables and data, by relative path."""
    return {
        str(path.relative_to(folder)): file_digest(path)
        for path in sorted(folder.rglob("*"))
        if path.is_file() and not path.is_symlink()
    }


def stop(line: str) -> None:
    """Print `line`, then end this child and every game it started at once.

    Under `run_logged` the supervisor leads the child's process group, so one
    SIGKILL to the group ends the games in flight with the child: nothing more
    is written to the run directory. Run directly, the child kills what it
    started and exits."""
    print(line, flush=True)
    sys.stderr.flush()
    if os.getpgrp() == os.getppid():
        os.killpg(os.getpgrp(), signal.SIGKILL)
    for _ in range(3):
        for pid in descendants(os.getpid()):
            with contextlib.suppress(ProcessLookupError):
                os.kill(pid, signal.SIGKILL)
    os._exit(STOPPED)


def descendants(root: int) -> list[int]:
    parents: dict[int, list[int]] = {}
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            fields = (entry / "stat").read_text().rsplit(")", 1)[1].split()
        except OSError:
            continue
        parents.setdefault(int(fields[1]), []).append(int(entry.name))
    found, pending = [], [root]
    while pending:
        for child in parents.get(pending.pop(), []):
            found.append(child)
            pending.append(child)
    return found


def compare(
    record: Mapping[str, Any],
    identity: Mapping[str, Any],
    build: Mapping[str, Mapping[str, str]],
) -> None:
    """Refuse a call that is not the recorded run's: its version, commit,
    options, scenario list or either build's files."""
    if record.get("version") != VERSION:
        raise Refused(
            f"record version: recorded {record.get('version')!r}, "
            f"this code reads {VERSION}"
        )
    for key, now in identity.items():
        if record.get(key) != now:
            raise Refused(f"{key}: recorded {record.get(key)!r}, now {now!r}")
    for role, files in build.items():
        recorded = record["build"].get(role, {})
        changed = sorted(
            name
            for name in {*recorded, *files}
            if recorded.get(name) != files.get(name)
        )
        if changed:
            raise Refused(
                f"{role} build: {len(changed)} files differ from the recorded "
                f"copy, first {changed[0]}"
            )


class RunDirectory:
    """One `--run-dir`, held under its lock for the child's whole life."""

    def __init__(self, folder: Path) -> None:
        self.folder = folder
        self.results = folder / RESULTS
        self.record: dict[str, Any] = {}
        self.names: list[str] = []
        self.guard = threading.Lock()
        self.digests: dict[tuple[str, int, int, int], str] = {}
        self.finished = threading.Event()

    @contextlib.contextmanager
    def held(self) -> Generator["RunDirectory"]:
        global active
        self.folder.mkdir(parents=True, exist_ok=True)
        with (self.folder / LOCK).open("a+b") as handle:
            try:
                fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except OSError:
                raise Refused(
                    f"another process holds {self.folder / LOCK}; "
                    "a writer from an earlier call is still alive"
                ) from None
            active = self
            try:
                yield self
            finally:
                active = None
                self.finished.set()

    def published(self) -> dict[str, Any] | None:
        path = self.folder / "report.json"
        return json.loads(path.read_text()) if path.is_file() else None

    def result_path(self, name: str) -> Path:
        return self.results / f"{quote(name, safe='')}.json"

    def done(self) -> set[str]:
        return {name for name in self.names if self.result_path(name).is_file()}

    def begin(
        self,
        identity: Mapping[str, Any],
        names: Sequence[str],
        build: Mapping[str, Mapping[str, str]],
    ) -> list[str]:
        """Compare with the record, before any file of the run is touched, then
        clear what a cut left. Returns the scenarios to run, cut ones first."""
        self.names = list(names)
        path = self.folder / RECORD
        if path.is_file():
            self.record = json.loads(path.read_text())
            compare(self.record, {**identity, "scenarios": self.names}, build)
        else:
            self.record = {
                "version": VERSION,
                **identity,
                "scenarios": self.names,
                "build": {role: dict(files) for role, files in build.items()},
                "links": {},
                "calls": 0,
            }
        done = self.done()
        cut = [n for n in self.names if n not in done and (self.folder / n).exists()]
        for name in self.names:
            if name not in done:
                shutil.rmtree(self.folder / name, ignore_errors=True)
        for leftover in ("reference-runtime", "candidate-runtime", "scenario-ai"):
            shutil.rmtree(self.folder / leftover, ignore_errors=True)
        self.results.mkdir(exist_ok=True)
        for stale in self.results.glob("*.tmp"):
            stale.unlink()
        self.record["calls"] += 1
        write_json(path, self.record)
        rest = [n for n in self.names if n not in done and n not in cut]
        return cut + rest

    def save(self, result: Mapping[str, Any]) -> None:
        with self.guard:
            write_json(self.result_path(result["scenario"]), result)

    def close(self) -> None:
        """Every scenario has run: the deadline no longer ends this call."""
        with self.guard:
            self.finished.set()

    def load(self) -> list[dict[str, Any]]:
        return [
            json.loads(self.result_path(name).read_text())
            for name in self.names
            if self.result_path(name).is_file()
        ]

    def remove_results(self) -> None:
        shutil.rmtree(self.results, ignore_errors=True)

    def watch(self, deadline: float | None) -> None:
        """End the call at `deadline` unless every scenario finished first."""
        if deadline is None:
            return

        def wait() -> None:
            if self.finished.wait(max(0.0, deadline - time.time())):
                return
            with self.guard:
                if self.finished.is_set():
                    return
                left = len(self.names) - len(self.done()) if self.names else "all"
                stop(f"{UNFINISHED} {left} scenarios")

        threading.Thread(target=wait, daemon=True).start()

    def native(self, build: Path) -> None:
        """Inside the lock that protects a link from a live build tree: the
        first link records the tree's game executable, later links compare."""
        resolved = build.resolve()
        executable = next(
            (
                path
                for path in (resolved / "openttd-rust", resolved / "openttd")
                if path.is_file()
            ),
            None,
        )
        if executable is None:
            return
        state = executable.stat()
        key = (str(executable), state.st_ino, state.st_size, state.st_mtime_ns)
        with self.guard:
            if key not in self.digests:
                self.digests[key] = file_digest(executable)
            digest = self.digests[key]
            links = self.record.setdefault("links", {})
            recorded = links.setdefault(str(executable), digest)
            if recorded != digest:
                self.finished.set()
                stop(
                    f"{REFUSED} link input {executable}: recorded {recorded}, "
                    f"now {digest}"
                )
            write_json(self.folder / RECORD, self.record)


active: RunDirectory | None = None


def native_inputs(build: Path) -> None:
    """Called inside a native build lock before a scenario links or copies from
    the live tree; a no-op outside a `--run-dir` run."""
    if active is not None:
        active.native(build)
