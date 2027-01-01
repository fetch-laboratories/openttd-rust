"""Whether a PR's Rust and Python tools pass on the protected branch behind the queue (#1411, #1719).

PRs that merge without a text conflict can still fail together: one deletes
what the other calls, or drops an import a tool uses. The merge queue finds out
only after a group has built.

The joined tree is checked out into one kept folder of the clone, so Cargo compiles
again only the crates that differ from the last check. `ci.py enqueue`
holds `locked` until its PR is queued. `housekeeping.py` bounds the folder.
"""

import os
import re
import subprocess
from collections.abc import Generator, Iterable
from contextlib import contextmanager
from functools import partial
from pathlib import Path
from typing import NamedTuple

import stacked_base
import validation_execution
import vcs

FOLDER = "enqueue-check"
LOCK = f"{FOLDER}.lock"
# What `cargo check` reads: build.rs takes the string names from the language file.
RUST_INPUTS = (
    "rust",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "src/lang/english.txt",
)
# What Quick's `ruff check tools/` reads, including its pin in ci-quick.yml.
PYTHON_INPUTS = (
    "tools",
    "pyproject.toml",
    "ruff.toml",
    ".ruff.toml",
    ".github/workflows/ci-quick.yml",
)
# The feature adds code that only CI's native builds compile.
COMMAND = (
    *("cargo", "check", "--workspace", "--tests", "--locked"),
    *("--features", "openttd-kernels/native-test-support"),
)
# In the short format a compile error starts with its place, Cargo's own does not.
ERROR = re.compile(r"^[^\s:]+:\d+:\d+: error\b.*", re.M)
# In concise format each Ruff diagnostic starts with `path:line:col: ...`.
RUFF_ERROR = re.compile(r"^[^\s:]+:\d+:\d+: .+", re.M)
ERRORS_SHOWN = 5


class UntestedJoin(NamedTuple):
    """The joined commit and which checks need to run on it."""

    commit: str
    rust: bool
    python: bool


@contextmanager
def locked(local: Path, pr: int) -> Generator[None]:
    """Hold the clone's kept checkout, and its only way into the queue."""
    with validation_execution.file_lock(local / LOCK, label=f"enqueue of PR #{pr}"):
        yield


def joined_queue(run: stacked_base.Git, tip: str, ahead: Iterable[str]) -> str:
    """`tip` with the heads queued `ahead`, without those that conflict: the queue
    builds nothing on them."""
    joined = tip
    for head in ahead:
        try:
            joined = stacked_base.join(run, joined, [head])
        except subprocess.CalledProcessError as error:
            if error.returncode != 1:
                raise
    return joined


def same_files(
    run: stacked_base.Git, one: str, other: str, inputs: tuple[str, ...]
) -> bool:
    return not run("diff", "--name-only", one, other, "--", *inputs).strip()


def same_rust(run: stacked_base.Git, one: str, other: str) -> bool:
    return same_files(run, one, other, RUST_INPUTS)


def untested_join(
    run: stacked_base.Git, tip: str, head: str, ahead: list[str]
) -> UntestedJoin | None:
    """The commit holding `head` behind the queue and which checks need to run,
    or None where neither Rust nor Python tools differ from both the queue and
    `head`: the group ahead and the PR's Quick already check those. Quick checks
    the head alone, so a `tip` that has moved counts as well."""
    stacked_base.fetch(run, [tip, head, *ahead])
    queue = joined_queue(run, tip, ahead)
    joined = stacked_base.join(run, queue, [head])
    need_rust = not (
        same_files(run, joined, queue, RUST_INPUTS)
        or same_files(run, joined, head, RUST_INPUTS)
    )
    need_python = not (
        same_files(run, joined, queue, PYTHON_INPUTS)
        or same_files(run, joined, head, PYTHON_INPUTS)
    )
    if not need_rust and not need_python:
        return None
    return UntestedJoin(joined, need_rust, need_python)


def check_out(repository: Path, commit: str, folder: Path) -> Path:
    """Make the kept checkout hold `commit`, writing only the files that differ. It
    has an index of its own, so it is no worktree that Git or housekeeping lists."""
    tree = folder / "tree"
    tree.mkdir(parents=True, exist_ok=True)
    index = folder / "index"
    # Left by a killed run: this one holds LOCK.
    index.with_name("index.lock").unlink(missing_ok=True)
    subprocess.run(
        ["git", f"--work-tree={tree}", "read-tree", "--reset", "-u", commit],
        cwd=repository,
        env=os.environ | {"GIT_INDEX_FILE": str(index)},
        check=True,
    )
    return tree


def ruff_command(tree: Path) -> list[str]:
    """Quick's pinned `ruff check` argv from the joined tree's workflow (or ours)."""
    import quick_workflow

    import migration

    workflow = tree / ".github/workflows/ci-quick.yml"
    if not workflow.is_file():
        workflow = quick_workflow.WORKFLOW
    return migration.ruff_command(quick_workflow.ruff_lines(workflow), "check")


def ruff_errors(tree: Path, folder: Path) -> str | None:
    """The first Ruff diagnostics on `tree`, or None. Raise ValueError when Ruff
    fails without diagnostics (e.g. a uvx or configuration error)."""
    import preflight

    log = folder / "ruff.log"
    command = [*ruff_command(tree), "--output-format", "concise"]
    with log.open("w") as output:
        code = subprocess.run(
            command,
            cwd=tree,
            env=preflight.environment(),
            stdout=output,
            stderr=subprocess.STDOUT,
            check=False,
        ).returncode
    if code == 0:
        return None
    text = log.read_text(errors="replace")
    if code == 1 and (errors := [match[0] for match in RUFF_ERROR.finditer(text)]):
        return "\n".join([*errors[:ERRORS_SHOWN], f"All of it: {log}"])
    end = "\n".join(text.splitlines()[-ERRORS_SHOWN:])
    raise ValueError(
        f"ruff check of the PR behind the queue failed without diagnostics; run "
        f"enqueue again once this is settled:\n{end}\nAll of it: {log}"
    )


def compile_errors(
    repository: Path, commit: str, folder: Path, tree: Path | None = None
) -> str | None:
    """The first errors of compiling the Rust of `commit`, or None. Raise ValueError
    where Cargo fails without one, as on a download."""
    import migration

    if tree is None:
        tree = check_out(repository, commit, folder)
    env = migration.environment() | {"CARGO_TARGET_DIR": str(folder / "target")}
    log = folder / "check.log"
    # The queue waits for this compile, which takes no build slot.
    slots = migration.COMMON_LOCAL / migration.BUILD_SLOTS
    with validation_execution.weighted(slots), log.open("w") as output:
        code = subprocess.run(
            [*COMMAND, "--message-format", "short"],
            cwd=tree,
            env=env,
            stdout=output,
            stderr=subprocess.STDOUT,
            check=False,
        ).returncode
    if code == 0:
        return None
    text = log.read_text(errors="replace")
    if errors := [match[0] for match in ERROR.finditer(text)]:
        return "\n".join([*errors[:ERRORS_SHOWN], f"All of it: {log}"])
    end = "\n".join(text.splitlines()[-ERRORS_SHOWN:])
    raise ValueError(
        f"cargo check of the PR behind the queue failed without a compile error; run "
        f"enqueue again once this is settled:\n{end}\nAll of it: {log}"
    )


def refusal(
    checkout: Path, local: Path, head: str, tip: str, ahead: list[tuple[int, str]]
) -> str | None:
    """Why `head` cannot pass on `tip` behind the queued PRs `ahead`, or None.
    `queue_clash` has found that it merges."""
    run = partial(vcs.git, cwd=checkout)
    work = untested_join(run, tip, head, [sha for _, sha in ahead])
    if work is None:
        return None
    names = ", ".join([stacked_base.PROTECTED, *(f"queued #{n}" for n, _ in ahead)])
    folder = local / FOLDER
    tree = check_out(checkout, work.commit, folder)
    if work.python:
        print(f"Checking Python tools of this PR on {names}", flush=True)
        errors = ruff_errors(tree, folder)
        if errors is not None:
            return (
                f"the Python tools fail ruff check on {names}. Merge what it clashes "
                f"with, origin/{stacked_base.PROTECTED} or a queued PR's head, into "
                "its branch (docs/workflow.md, Integration, step 1), adapt, push, "
                f"wait for Quick and run enqueue again:\n{errors}"
            )
    if work.rust:
        print(f"Compiling the Rust of this PR on {names}", flush=True)
        errors = compile_errors(checkout, work.commit, folder, tree=tree)
        if errors is not None:
            return (
                f"the Rust does not compile on {names}. Merge what it clashes with, "
                f"origin/{stacked_base.PROTECTED} or a queued PR's head, into its "
                "branch (docs/workflow.md, Integration, step 1), adapt, push, wait "
                f"for Quick and run enqueue again:\n{errors}"
            )
    return None
