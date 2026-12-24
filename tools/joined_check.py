"""Whether a PR's Rust compiles on the protected branch behind the queue (#1411).

PRs that merge without a text conflict can still not compile together: one deletes
what the other calls. The merge queue finds out only after a group has built.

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
# The feature adds code that only CI's native builds compile.
COMMAND = (
    *("cargo", "check", "--workspace", "--tests", "--locked"),
    *("--features", "openttd-kernels/native-test-support"),
)
# In the short format a compile error starts with its place, Cargo's own does not.
ERROR = re.compile(r"^[^\s:]+:\d+:\d+: error\b.*", re.M)
ERRORS_SHOWN = 5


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


def same_rust(run: stacked_base.Git, one: str, other: str) -> bool:
    return not run("diff", "--name-only", one, other, "--", *RUST_INPUTS).strip()


def untested_join(
    run: stacked_base.Git, tip: str, head: str, ahead: list[str]
) -> str | None:
    """The commit holding `head` behind the queue, or None where its Rust is that of
    the queue or of `head`: the group ahead and the PR's Quick compile those. Quick
    compiles the head alone, so a `tip` that has moved counts as well."""
    stacked_base.fetch(run, [tip, head, *ahead])
    queue = joined_queue(run, tip, ahead)
    joined = stacked_base.join(run, queue, [head])
    if same_rust(run, joined, queue) or same_rust(run, joined, head):
        return None
    return joined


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


def compile_errors(repository: Path, commit: str, folder: Path) -> str | None:
    """The first errors of compiling the Rust of `commit`, or None. Raise ValueError
    where Cargo fails without one, as on a download."""
    import migration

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
    """Why `head` cannot build on `tip` behind the queued PRs `ahead`, or None.
    `queue_clash` has found that it merges."""
    run = partial(vcs.git, cwd=checkout)
    joined = untested_join(run, tip, head, [sha for _, sha in ahead])
    if joined is None:
        return None
    names = ", ".join([stacked_base.PROTECTED, *(f"queued #{n}" for n, _ in ahead)])
    print(f"Compiling the Rust of this PR on {names}", flush=True)
    errors = compile_errors(checkout, joined, local / FOLDER)
    if errors is None:
        return None
    return (
        f"the Rust does not compile on {names}. Merge what it clashes with, "
        f"origin/{stacked_base.PROTECTED} or a queued PR's head, into its branch "
        "(docs/workflow.md, Integration, step 1), adapt, push, wait for Quick and run "
        f"enqueue again:\n{errors}"
    )
