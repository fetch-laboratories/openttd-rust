"""Whether a PR's Rust compiles behind the PRs queued ahead of it (#1411).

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
COMMAND = ("cargo", "check", "--workspace", "--tests", "--locked")
ERROR = re.compile(r"^(?:[^\s:]+:\d+:\d+: )?error\b.*", re.M)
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
    the queue or of `head` on `tip`: the group ahead and the PR's own CI compile
    those."""
    stacked_base.fetch(run, [tip, head, *ahead])
    queue = joined_queue(run, tip, ahead)
    joined = stacked_base.join(run, queue, [head])
    own = stacked_base.join(run, tip, [head])
    if same_rust(run, joined, queue) or same_rust(run, joined, own):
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
    """The first errors of compiling the Rust of `commit`, or None."""
    import migration

    tree = check_out(repository, commit, folder)
    env = migration.environment() | {"CARGO_TARGET_DIR": str(folder / "target")}
    log = folder / "check.log"
    with log.open("w") as output:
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
    errors = [match[0] for match in ERROR.finditer(text)] or text.splitlines()[-5:]
    return "\n".join([*errors[:ERRORS_SHOWN], f"All of it: {log}"])


def refusal(
    checkout: Path, local: Path, head: str, tip: str, ahead: list[tuple[int, str]]
) -> str | None:
    """Why `head` cannot build behind the queued PRs `ahead`, which `queue_clash` has
    found to merge, or None."""
    run = partial(vcs.git, cwd=checkout)
    joined = untested_join(run, tip, head, [sha for _, sha in ahead]) if ahead else None
    if joined is None:
        return None
    names = ", ".join(f"#{number}" for number, _ in ahead)
    print(f"Compiling the Rust of this PR behind queued {names}", flush=True)
    errors = compile_errors(checkout, joined, local / FOLDER)
    if errors is None:
        return None
    return (
        f"the Rust does not compile behind {names}, queued ahead. Merge the head of "
        "the PR it clashes with into its branch (docs/workflow.md, Integration, step "
        f"1), adapt, push, wait for Quick and run enqueue again:\n{errors}"
    )
