"""A simulation run that outlasts one call: `tools/simulate.py --run-dir DIR`.

`deep` passes a run directory to its two whole-set members (#893). The child
keeps one result file per finished scenario there, so the next call runs only
the scenarios that have none, and refuses to continue on another commit, other
options or another build. A `--deadline` ends the call before `deep`'s budget:
the child starts no further scenario, ends its games and prints `Unfinished:`.
"""

import contextlib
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
from typing import Any, TypedDict, cast
from urllib.parse import quote

# A run record this code does not know is refused, not misread. Version 2
# records a sanitized run's ordinary candidate tree inputs (#1241).
VERSION = 2
RECORD = "run.json"
LOCK = "run.lock"
RESULTS = "results"
# What a refusal prints; deep reads it from the member's log.
REFUSED = "Continue refused:"
UNFINISHED = "Unfinished:"
# Exit status of a child ended at its deadline, or by a link input that changed,
# when no run_logged supervisor leads its process group.
STOPPED = 3


class RunOptions(TypedDict):
    """The child's options that shape a result; a continuing call repeats them."""

    soak: bool
    self: bool
    candidate: str | None
    frozen_runtimes: str | None
    jobs: int
    limit: int
    timeout: int
    names: list[str]
    sanitize: bool
    candidate_alone: bool
    memcheck: bool


class RunRecord(TypedDict):
    """`DIR/run.json`: what a continuing call must repeat, and the links."""

    version: int
    commit: str
    status: str
    options: RunOptions
    scenarios: list[str]
    # Each runtime copy's files by relative path, by role.
    build: dict[str, dict[str, str]]
    # Each live input a scenario linked or copied, by path.
    links: dict[str, str]
    calls: int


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


def own_group() -> None:
    """Lead a process group of this child and its games, so a stop ends them
    and nothing else. A supervisor that kills its own group no longer reaches
    them, so the child ends its group when its parent goes."""
    # The supervisor, sampled before leaving its group: one that dies during
    # the move is still seen to have gone.
    parent = os.getppid()
    try:
        os.setpgid(0, 0)
    except OSError:
        return

    def watch() -> None:
        while os.getppid() == parent:
            time.sleep(0.2)
        os.killpg(os.getpgrp(), signal.SIGKILL)

    threading.Thread(target=watch, daemon=True).start()


def stop(line: str) -> None:
    """Print `line`, then end this child and every game it started at once:
    one SIGKILL to the group it leads (`own_group`), so nothing more is
    written to the run directory. Without its own group, it kills what it
    started and exits."""
    print(line, flush=True)
    sys.stderr.flush()
    if os.getpgrp() == os.getpid():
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
        self.record: RunRecord | None = None
        # Whether this call passed the comparisons and owns the run's files.
        self.begun = False
        self.names: list[str] = []
        self.guard = threading.Lock()
        self.finished = threading.Event()

    @contextlib.contextmanager
    def held(self) -> Generator["RunDirectory"]:
        global active
        import fcntl  # Unix only: Windows imports this module and never continues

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
        links: Mapping[str, str],
    ) -> list[str]:
        """Compare with the record, before any file of the run is touched, then
        clear what a cut left. Returns the scenarios to run, cut ones first.
        `links` are the live trees' link inputs, captured under each tree's
        lock with its runtime copy."""
        self.names = list(names)
        path = self.folder / RECORD
        if path.is_file():
            record = json.loads(path.read_text())
            compare(record, {**identity, "scenarios": self.names}, build)
            compare_links(record["links"], links)
        else:
            record = {
                "version": VERSION,
                **identity,
                "scenarios": self.names,
                "build": {role: dict(files) for role, files in build.items()},
                "links": dict(links),
                "calls": 0,
            }
        self.record = record = cast(RunRecord, record)
        self.begun = True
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
        record["calls"] += 1
        write_json(path, record)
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
        """Inside the lock that protects a link or copy from a live build tree:
        each input the link reads is compared with the run's, which the first
        call captured with its runtime copies."""
        assert self.record is not None
        with self.guard:
            tree = f"{build.resolve()}/"
            recorded = {
                path: digest
                for path, digest in self.record["links"].items()
                if path.startswith(tree)
            }
            changed = changed_links(recorded, captured(build))
            if changed:
                self.finished.set()
                stop(f"{REFUSED} {changed}")


def captured(build: Path) -> dict[str, str]:
    """The digests of a live tree's link inputs. A digest is reused while its
    file's inode, size and modification time stay the same."""
    found = {}
    for path in link_inputs(build):
        state = path.stat()
        key = (str(path), state.st_ino, state.st_size, state.st_mtime_ns)
        if key not in DIGESTS:
            DIGESTS[key] = file_digest(path)
        found[str(path)] = DIGESTS[key]
    return found


DIGESTS: dict[tuple[str, int, int, int], str] = {}


def changed_links(recorded: Mapping[str, str], now: Mapping[str, str]) -> str | None:
    for path in sorted(recorded.keys() | now.keys()):
        if recorded.get(path) != now.get(path):
            return (
                f"link input {path}: recorded {recorded.get(path)}, now {now.get(path)}"
            )
    return None


def compare_links(recorded: Mapping[str, str], now: Mapping[str, str]) -> None:
    if changed := changed_links(recorded, now):
        raise Refused(changed)


# What an adapter compiles against beside the objects it links (#1221).
LINK_FILES = ("compile_commands.json", "build.ninja")
LINK_FOLDERS = ("generated", "generated-abi")


def link_inputs(build: Path) -> list[Path]:
    """What a scenario's link or copy reads from a live build tree: its game
    executable and the Rust archives an adapter or probe links instead and,
    in a Ninja tree, every object and archive inside the tree on the game's
    link line, the compile database, the Ninja file and the generated headers
    an adapter compiles against (#1221). A failing Ninja query raises."""
    import migration

    from . import console_adapter

    resolved = build.resolve()
    found = [
        path
        for path in (resolved / "openttd-rust", resolved / "openttd")
        if path.is_file()
    ][:1]
    for locate in (migration.rust_archive, migration.rust_test_archive):
        with contextlib.suppress(Exception):  # a tree without Rust has none
            found.append(locate(resolved))
    if (resolved / "build.ninja").is_file():
        for argument in console_adapter.link_line(resolved):
            path = (resolved / argument).resolve()
            # Libraries outside the tree are the toolchain's.
            if (
                argument.endswith((".o", ".a"))
                and path.is_relative_to(resolved)
                and path.is_file()
            ):
                found.append(path)
        found += [resolved / name for name in LINK_FILES if (resolved / name).is_file()]
        for folder in LINK_FOLDERS:
            found += sorted(
                path for path in (resolved / folder).rglob("*") if path.is_file()
            )
    return list(dict.fromkeys(found))


active: RunDirectory | None = None


def native_inputs(build: Path) -> None:
    """Called inside a native build lock before a scenario links or copies from
    the live tree; a no-op outside a `--run-dir` run."""
    if active is not None:
        active.native(build)


@contextlib.contextmanager
def candidate_link(build: Path) -> Generator[None]:
    """A probe's link from the live candidate tree: in a continued run, under
    the tree's shared build lock, after comparing its inputs."""
    if active is None:
        yield
        return
    import migration

    with migration.candidate_lock(build, shared=True):
        active.native(build)
        yield
