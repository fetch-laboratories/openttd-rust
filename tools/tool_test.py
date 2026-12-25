#!/usr/bin/env python3
"""Run one tools/test-*.py unless it has passed before with the same inputs (#1452).

    python3 tools/tool_test.py tools/test-vcs.py

Preflight runs every tool test this way; Quick runs each one whatever its history.

A run records what the test and each Python process it starts read of this checkout:
files, listed folders, files a command names, and what Git answers about this
repository (`tool_test_trace`). When it passes, those names and a digest of their
contents go to `.local/tool-test-passes`, which every
worktree shares. A later run whose names give the same digest passes without running.

A pass is stored only when the record can be complete. It is not when the test runs a
Git command here that writes or reads its input, when it starts a Python that the
record misses, or when an input changed meanwhile. Two
reads stay unseen: whether a file exists, and what a program that is neither Python nor
Git reads without being given its name.
"""

import contextlib
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
import tempfile
import time
from collections.abc import Iterable
from pathlib import Path
from typing import NamedTuple

import vcs

ROOT = Path(__file__).resolve().parents[1]
FOLDER = ".local/tool-test-passes"
TRACE = "OPENTTD_TOOL_TEST_TRACE"
# Sets of inputs kept for one test, the latest used first: about a day of branches.
KEPT = 40
# A pass this old is tested again, in case the host itself has changed.
DAYS = 7
# What a build, a cache or Git writes, which no test may depend on.
IGNORED = re.compile(
    r"(^|/)(\.git|\.local|__pycache__|build-rust[^/]*|\.ruff_cache)(/|$)"
)
COMPILED = re.compile(r"__pycache__/([^/]+?)\.[^/]*\.pyc$")
PYTHON = re.compile(r"^python(3(\.\d+)?)?$")
# Git commands on this repository whose answer no commit, index or branch changes.
FOLDERS = {"--git-common-dir", "--show-toplevel", "--absolute-git-dir", "--git-dir"}
HASH = re.compile(r"[0-9a-f]{40}(\^\{commit\}|:.*)?")
# Git commands that only read, whose answer is compared as a file's content is.
READING = {"diff", "grep", "log", "ls-files", "ls-tree", "merge-base", "rev-parse"}
READING |= {"show", "status", "symbolic-ref"}


class Inputs(NamedTuple):
    files: list[str]
    folders: list[str]
    # Each a folder relative to the checkout and the arguments given to Git there.
    questions: list[list[str]]


class Unknown(Exception):
    """Why a run's record may miss an input."""


def git_is_fixed(command: list[str]) -> bool:
    """Whether a Git command's answer depends on nothing that a change can move."""
    arguments = command[1:]
    if arguments[:1] in (["--version"], ["interpret-trailers"], ["config"]):
        return True
    if arguments[:1] == ["rev-parse"]:
        rest = {a for a in arguments[1:] if not a.startswith("--path-format=")}
        return bool(rest) and rest <= FOLDERS
    if arguments[:1] == ["show"] or arguments[:2] == ["cat-file", "-e"]:
        named = [a for a in arguments[1:] if not a.startswith("-")]
        return bool(named) and all(HASH.fullmatch(name) for name in named)
    return False


def within(path: str, root: Path) -> str | None:
    """The path relative to the checkout, or None outside it or where IGNORED."""
    try:
        relative = str(Path(os.path.realpath(path)).relative_to(root))
    except ValueError:
        return None
    if compiled := COMPILED.search(relative):
        return relative[: compiled.start()] + compiled[1] + ".py"
    return None if IGNORED.search(relative) else relative


def git_question(command: list[str], cwd: str, root: Path) -> list[str] | None:
    """What a Git command asks about this checkout, or None where the answer is
    fixed or comes from another repository."""
    at = 1
    while command[at : at + 1] in (["-C"], ["-c"]):
        if command[at] == "-C":
            cwd = os.path.join(cwd, command[at + 1])
        at += 2
    place = within(os.path.join(cwd, "x"), root)
    if place is None or git_is_fixed(["git", *command[at:]]):
        return None
    if command[at] not in READING:
        raise Unknown(f"runs git {' '.join(command[at:])[:60]!r} here")
    return [str(Path(place).parent), *command[at:]]


def command_files(command: list[str], cwd: str, traced: bool, root: Path) -> list[str]:
    """The files of the checkout that a command names; Unknown if it can read more."""
    program = Path(command[0]).name if command else ""
    isolated = any(
        re.fullmatch(r"-[bBdOqsuvx]*[EIS]\w*", part) for part in command[1:2]
    )
    if PYTHON.match(program) and (isolated or not traced):
        raise Unknown("starts a Python that the record misses")
    named = []
    for part in command:
        path = os.path.join(cwd, part.removeprefix("-I"))
        relative = within(path, root)
        if relative in (None, ".") or not os.path.exists(path):
            continue
        if os.path.isdir(path):
            raise Unknown(f"gives {program} the folder {relative}")
        named.append(relative)
    return named


def read_trace(trace: Path, test: str, root: Path) -> Inputs:
    """What a run read of the checkout, from its trace."""
    files, folders, questions = {test}, set(), []
    for line in trace.read_text().splitlines():
        kind, *entry = json.loads(line)
        if kind == "untraced":
            raise Unknown(f"calls {entry[0]}")
        if kind == "run" and Path(entry[0][0]).name == "git":
            question = git_question(entry[0], entry[1], root)
            if question is not None and question not in questions:
                questions.append(question)
        elif kind == "run":
            files.update(command_files(*entry, root))
        elif (relative := within(entry[0], root)) is not None:
            (files if kind == "file" else folders).add(relative)
    return Inputs(sorted(files), sorted(folders), sorted(questions))


def listing(folder: Path) -> str:
    """The names in a folder, without what IGNORED leaves out."""
    try:
        return "\n".join(sorted(n for n in os.listdir(folder) if not IGNORED.search(n)))
    except OSError:
        return "missing"


def content(path: Path) -> bytes:
    try:
        return hashlib.sha256(path.read_bytes()).digest()
    except OSError:
        return b"missing"


def digest(inputs: Inputs, root: Path, tracer: Iterable[Path] = ()) -> str:
    """The inputs' contents, with the Python and the system that ran the test and
    the scripts that recorded it."""
    found = hashlib.sha256(f"{sys.version}\0{platform.platform()}".encode())
    for path in (*tracer, *(root / name for name in inputs.files)):
        found.update(str(path.name).encode() + b"\0" + content(path))
    for name in inputs.folders:
        found.update(f"{name}\0{listing(root / name)}\0".encode())
    for place, *question in inputs.questions:
        answer = subprocess.run(
            ["git", *question], cwd=root / place, capture_output=True, check=False
        )
        found.update(json.dumps([place, *question, answer.returncode]).encode())
        found.update(hashlib.sha256(answer.stdout).digest())
    return found.hexdigest()


def tracer() -> list[Path]:
    here = Path(__file__).resolve()
    return [here, here.with_name("tool_test_trace") / "sitecustomize.py"]


def listings(root: Path) -> dict[str, str]:
    """The names in every folder of the checkout, before a test runs."""
    found = {}
    for parent, folders, _ in os.walk(root):
        folders[:] = [name for name in folders if not IGNORED.search(name)]
        found[os.path.relpath(parent, root)] = listing(Path(parent))
    return found


def changed_since(
    inputs: Inputs, root: Path, started: float, before: dict[str, str]
) -> str | None:
    """An input that changed after the test started, which may have read either
    state of it."""
    for name in inputs.folders:
        if listing(root / name) != before.get(name, "missing"):
            return name
    for name in inputs.files:
        with contextlib.suppress(OSError):
            if (root / name).is_file() and (root / name).stat().st_mtime >= started:
                return name
    return None


def passes(store: Path) -> list[dict]:
    """The stored passes; none where the file is damaged or of another shape."""
    try:
        kept = [p for p in json.loads(store.read_text()) if p["at"] > oldest()]
        return [
            p
            for p in kept
            if isinstance(p["files"] + p["folders"] + p["questions"], list)
        ]
    except (OSError, ValueError, TypeError, KeyError):
        return []


def oldest() -> float:
    return time.time() - DAYS * 86400


def passed_before(store: Path, root: Path) -> dict | None:
    for entry in passes(store):
        inputs = Inputs(entry["files"], entry["folders"], entry["questions"])
        if entry.get("digest") == digest(inputs, root, tracer()):
            return entry
    return None


def keep(store: Path, entry: dict) -> None:
    """Put a pass first. Two runs at once can lose one, which costs a run."""
    others = [p for p in passes(store) if p["digest"] != entry["digest"]]
    store.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile("w", dir=store.parent, delete=False) as handle:
        json.dump([entry, *others][:KEPT], handle)
    os.replace(handle.name, store)


def run(test: str, trace: Path) -> int:
    folder = str(tracer()[1].parent)
    paths = [folder, *filter(None, [os.environ.get("PYTHONPATH")])]
    env = os.environ | {TRACE: str(trace), "PYTHONPATH": os.pathsep.join(paths)}
    return subprocess.run([sys.executable, test], env=env).returncode


def main(test: str, root: Path = ROOT, store: Path | None = None) -> int:
    test = str(Path(test).resolve().relative_to(root))
    if store is None:
        common = vcs.git("rev-parse", "--path-format=absolute", "--git-common-dir")
        store = Path(common.strip()).parent / FOLDER
    store = store / f"{Path(test).stem}.json"
    if entry := passed_before(store, root):
        keep(store, entry)
        when = time.strftime("%Y-%m-%d %H:%M:%SZ", time.gmtime(entry["at"]))
        print(
            f"{test} passed at {when} with the same {len(entry['files'])} files; "
            f"python3 {test} runs it anyway"
        )
        return 0
    with tempfile.TemporaryDirectory() as directory:
        trace = Path(directory) / "trace"
        before, started = listings(root), time.time()
        code = run(str(root / test), trace)
        if code:
            return code
        try:
            inputs = read_trace(trace, test, root)
            if changed := changed_since(inputs, root, started, before):
                raise Unknown(f"{changed} changed while it ran")
        except Unknown as reason:
            print(f"{test}: pass not kept: it {reason}")
            return 0
    keep(
        store,
        {"at": started, **inputs._asdict(), "digest": digest(inputs, root, tracer())},
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
