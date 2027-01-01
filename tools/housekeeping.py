#!/usr/bin/env python3
"""List, and with `--apply` remove, stale worktrees and ad hoc `.local` output (#532).

A dry run prints each candidate with its size and reason; `--apply` removes exactly the
`remove` lines unless a live output handle appears before deletion. Worktrees go through `git worktree remove` without `--force`, so a dirty
or locked one is kept. Live output handles are checked again before removal. Output in a
live worktree's own `.local` stays with that worktree, but a removed worktree's newest
profile of a base tip moves to the main `.local/tip-profiles` first (#1728). A detached
checkout goes, wherever it lies, under the rules of a T3 task's.

A worktree that is kept still gives up its git-ignored `build-rust` (#824) once its work is
merged or closed, or, for a T3 task's checkout, once it has been idle for `--idle-hours`. Locked, referenced, evidence
and profile worktrees, a live cwd inside, a symlinked `build-rust` and one holding tracked
or staged files keep the build. Only
that directory is deleted, never the checkout or its staged or uncommitted files.
"""

import argparse
import contextlib
import errno
import fcntl
import json
import os
import re
import shutil
import signal
import stat
import subprocess
import sys
import time
from collections.abc import Callable
from dataclasses import dataclass, field, replace
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

import vcs

PROC_ROOT = Path("/proc")
BASE = "origin/rust-migration"
# Per-run output folders; every other `.local` entry is kept unless listed below.
# Stocktake profiles moved out of removed worktrees, beyond the simulator's pruning (#1728).
TIP_PROFILES = "tip-profiles"
OUTPUT = ("simulation", "verification", "coverage", "deep", TIP_PROFILES)
KEPT = {
    "reference": "pinned reference checkout",
    "compiler-cache": "cache",
    "instruction-cache": "cache",
    "cargo": "toolchain",
    "rustup": "toolchain",
    "valgrind": "toolchain",
    "deps": "bootstrapped dependencies",
    "downloads": "bootstrap downloads",
    "tooling": "commit hooks",
    "speed-reference-profiles": "retained speed reference profiles",
    "worktrees": "worktree root",
    "ci-requests": "CI request records read by tools/ci.py wait",
    "ci-logs": "cache of finished CI job logs; tools/ci.py log downloads them again",
}
# A run without report.json touched this recently may still be running.
RUNNING_SECONDS = 12 * 3600
# An unfinished T3 task's checkout touched this recently is kept: its agent may be
# between commands, holding no cwd.
TASK_ACTIVE_SECONDS = 4 * 3600
# A kept worktree's build-rust is reclaimed once its activity is this old (#824).
IDLE_HOURS = 2.0
BUILD = "build-rust"
# Retained profile checkouts; their builds are evidence, not cache.
PROFILES = "root-profile-"
# Keep the newest expanded Rust dumps under .local/growth-inputs (#1285).
GROWTH_KEEP_RS = 2
# Keep the most recently used results and locks under .local/commit-results (#1371).
COMMIT_RESULTS_KEEP = 200
# Keep the newest pre-push log dirs under .local/preflight (#1285).
PREFLIGHT_KEEP_PUSH = 20
# The compiled Rust that ci.py enqueue keeps may grow to this size (#1411).
ENQUEUE_TARGET_BYTES = 5 * 1024**3
# gh reads PRs 100 a page; a cap the repository outgrows sends every branch to
# its own query, which times out (#1728).
PR_LIST_LIMIT = 1_000_000
PR_STATE_PRECEDENCE = ("OPEN", "MERGED", "CLOSED")
# Session managers hide their cwd from their own user and never run agent work.
SESSION_MANAGERS = {"systemd", "(sd-pam)"}
REFERENCE = re.compile(r"\.local/(" + "|".join(OUTPUT) + r")/([^/\"\s]+)")


@dataclass(frozen=True)
class Item:
    path: Path
    remove: bool
    reason: str
    worktree: bool = False
    branch: str | None = None  # local branch deleted after its worktree
    unlock: bool = False  # stale lock released by --apply before removal
    prune: bool = False  # missing folder; --apply prunes its record
    completed: bool = False  # pushed completion bypasses only the activity fallback
    head: str = ""  # the commit planned for removal; a moved checkout is kept
    checkout: str | None = None  # the branch checked out when planned
    owner: Path | None = None  # kept worktree whose build-rust this item reclaims
    idle_seconds: float | None = None  # idle reclaim rechecks activity at removal
    profiles: tuple[Path, ...] = ()  # runs moved to the main .local/tip-profiles first
    identity: tuple[int, int] | None = field(init=False, default=None)

    def __post_init__(self) -> None:
        try:
            info = self.path.lstat()
            object.__setattr__(self, "identity", (info.st_dev, info.st_ino))
        except OSError:
            pass


@dataclass(frozen=True)
class Worktree:
    path: Path
    head: str
    branch: str | None
    locked: bool
    prunable: bool
    lock_note: str = ""


PrState = Callable[[Path, str], str | None]
IssueState = Callable[[Path, int], str]
# Issue and PR numbers a lock note names: #123 or an issues/pull URL.
NAMED = re.compile(r"(?:#|/(?:issues|pull)/)(\d+)\b")


def git(repo: Path, *arguments: str) -> str:
    return vcs.git(*arguments, cwd=repo)


def gh_pr_state(repo: Path, branch: str) -> str | None:
    """OPEN, MERGED or CLOSED across every PR from BRANCH, in that precedence."""
    command = ["gh", "pr", "list", "--state", "all", "--head", branch]
    command += ["--json", "state", "--jq", ".[].state"]
    states = vcs.gh(*command[1:], cwd=repo).split()
    return next((s for s in PR_STATE_PRECEDENCE if s in states), None)


def load_pr_states(repo: Path) -> tuple[dict[str, str], bool]:
    """Bulk-load PR states keyed by head branch, preferring OPEN > MERGED > CLOSED.

    Returns (states, truncated); when truncated is False every PR in the repo
    was returned so an absent branch has no PR."""
    raw = vcs.gh(
        "pr",
        "list",
        "--state",
        "all",
        "--limit",
        str(PR_LIST_LIMIT),
        "--json",
        "headRefName,state",
        cwd=repo,
    )
    rows = json.loads(raw)
    rank = {state: index for index, state in enumerate(PR_STATE_PRECEDENCE)}
    states: dict[str, str] = {}
    for row in rows:
        branch = row.get("headRefName")
        state = row.get("state")
        if not branch or state not in rank:
            continue
        current = states.get(branch)
        if current is None or rank[state] < rank[current]:
            states[branch] = state
    return states, len(rows) >= PR_LIST_LIMIT


def memoized_pr_state(delegate: PrState) -> PrState:
    """Memoize PR state lookups per (repo, branch); bulk-load when using gh_pr_state."""
    cache: dict[tuple[Path, str], str | None] = {}
    bulk: dict[Path, tuple[dict[str, str], bool]] = {}

    def lookup(repo: Path, branch: str) -> str | None:
        key = (repo, branch)
        if key in cache:
            return cache[key]
        if delegate is gh_pr_state:
            if repo not in bulk:
                bulk[repo] = load_pr_states(repo)
            states, truncated = bulk[repo]
            if not truncated or states.get(branch) == "OPEN":
                result = states.get(branch)
                cache[key] = result
                return result
        result = delegate(repo, branch)
        cache[key] = result
        return result

    return lookup


@dataclass
class PlanCache:
    """Per-run read-only git cache shared across planning phases, never during --apply."""

    first_parent: set[str]
    ancestors: dict[str, bool] = field(default_factory=dict)
    on_origin_heads: dict[str, bool] = field(default_factory=dict)
    origin_heads: dict[str, str] = field(default_factory=dict)

    @classmethod
    def build(cls, main: Path) -> "PlanCache":
        return cls(set(git(main, "rev-list", "--first-parent", BASE).split()))

    def is_ancestor(self, main: Path, head: str) -> bool:
        if head not in self.ancestors:
            result = subprocess.run(
                ["git", "-C", str(main), "merge-base", "--is-ancestor", head, BASE],
                capture_output=True,
            )
            self.ancestors[head] = result.returncode == 0
        return self.ancestors[head]

    def head_on_origin(self, main: Path, head: str) -> bool:
        if head not in self.on_origin_heads:
            self.on_origin_heads[head] = on_origin(main, head)
        return self.on_origin_heads[head]

    def remote_head(self, main: Path, branch: str) -> str:
        if branch not in self.origin_heads:
            self.origin_heads[branch] = origin_head(main, branch)
        return self.origin_heads[branch]


def gh_issue_state(repo: Path, number: int) -> str:
    """OPEN or CLOSED for an issue or PR; a merged PR is closed."""
    command = ["gh", "api", f"repos/{{owner}}/{{repo}}/issues/{number}"]
    return vcs.gh(*command[1:], "--jq", ".state", cwd=repo)


def stale_lock(main: Path, note: str, issue_state: IssueState) -> str | None:
    """The closed numbers when every issue or PR the note names is closed."""
    named = sorted(set(NAMED.findall(note)), key=int)
    states = [issue_state(main, int(number)).strip().upper() for number in named]
    if not named or "OPEN" in states:
        return None
    return ", ".join(f"#{number}" for number in named)


def lock_age(tree: Path) -> str:
    try:
        admin = Path(git(tree, "rev-parse", "--absolute-git-dir").strip())
        days = (time.time() - (admin / "locked").stat().st_mtime) / 86400
    except (OSError, subprocess.CalledProcessError):
        return "age unknown"
    return f"{days:.0f} days old"


def on_origin(main: Path, head: str) -> bool:
    refs = git(main, "for-each-ref", "--contains", head, "refs/remotes/origin")
    return bool(refs.strip())


def list_worktrees(repo: Path) -> list[Worktree]:
    found = []
    for block in git(repo, "worktree", "list", "--porcelain").strip().split("\n\n"):
        fields = dict(line.partition(" ")[::2] for line in block.splitlines())
        branch = fields.get("branch", "").removeprefix("refs/heads/") or None
        found.append(
            Worktree(
                Path(fields["worktree"]),
                fields.get("HEAD", ""),
                branch,
                "locked" in fields,
                "prunable" in fields,
                fields.get("locked", ""),
            )
        )
    return found


def origin_head(main: Path, branch: str) -> str:
    return subprocess.run(
        ["git", "-C", str(main), "rev-parse", "--verify", "--quiet"]
        + [f"refs/remotes/origin/{branch}"],
        capture_output=True,
        text=True,
    ).stdout.strip()


@dataclass
class PlanContext:
    """Per-run inputs and read-only caches shared across planning phases."""

    main: Path
    pr_state: PrState
    references: str = ""
    issue_state: IssueState = gh_issue_state
    cache: PlanCache | None = None
    entries: list[Worktree] | None = None

    def plan_cache(self) -> PlanCache:
        if self.cache is None:
            self.cache = PlanCache.build(self.main)
        return self.cache

    def worktrees(self) -> list[Worktree]:
        if self.entries is None:
            self.entries = list_worktrees(self.main)
        return self.entries


def _classify_unmerged(
    ctx: PlanContext,
    tree: Worktree,
    state: str | None,
    task: bool,
) -> tuple[str, str | None, bool]:
    """Reason, branch to delete and keep flag when HEAD is not merged into BASE."""
    plan_cache = ctx.plan_cache()
    if state in ("MERGED", "CLOSED"):
        return finished_pr(ctx.main, tree, state, plan_cache)
    fresh = tree.head in plan_cache.first_parent
    if task and fresh:
        # A base-chain head holds no unpublished commits to delete.
        return f"finished {task_kind(tree)}; no commits beyond base", tree.branch, False
    if not fresh and plan_cache.head_on_origin(ctx.main, tree.head):
        # Review and update checkouts push to another branch's PR.
        branch = (
            tree.branch
            if tree.branch is not None
            and plan_cache.remote_head(ctx.main, tree.branch) == tree.head
            else None
        )
        return "no PR; head pushed to origin", branch, False
    if task and not fresh and started_from_main(ctx.main, tree):
        # Root held its docs commits back, then rebased or amended them.
        return "no PR; no commits beyond the main checkout's own", tree.branch, False
    reason = "no PR; branch at a base commit" if fresh else "no PR; unmerged"
    return reason, tree.branch, True


def head_log(tree: Path) -> list[tuple[str, str]]:
    """The old and new commit of each entry of TREE's HEAD reflog, oldest first."""
    log = Path(git(tree, "rev-parse", "--absolute-git-dir").strip()) / "logs/HEAD"
    lines = log.read_text(errors="replace").splitlines() if log.exists() else []
    entries = [line.split(" ", 2) for line in lines]
    return [(entry[0], entry[1]) for entry in entries if len(entry) == 3]


def started_from_main(main: Path, tree: Worktree) -> bool:
    """Whether TREE is still at the commit it was made at, and the main checkout
    was at it too: the task committed nothing, and the main checkout's reflog
    keeps the commit. Only the creation entry, whose old commit is all zeros,
    proves the start: once expiry drops it, the oldest entry may be the task's
    own commit. Comparing patches or authors took distinct work for published
    (#1728)."""
    created = ("0" * len(tree.head), tree.head)
    return head_log(tree.path)[:1] == [created] and any(
        new == tree.head for _, new in head_log(main)
    )


def task_kind(tree: Worktree) -> str:
    return (
        "T3 task" if ".t3/worktrees/" in tree.path.as_posix() else "detached checkout"
    )


def _finish_worktree_item(
    ctx: PlanContext,
    tree: Worktree,
    reason: str,
    branch: str | None,
    state: str | None,
) -> Item:
    unlock = False
    if tree.locked:
        closed = stale_lock(ctx.main, tree.lock_note, ctx.issue_state)
        if not closed:
            hold = f"locked ({tree.lock_note or 'no note'}; {lock_age(tree.path)})"
            return Item(tree.path, False, f"{reason}, but {hold}", True)
        reason, unlock = f"{reason}; stale lock: {closed} closed", True
    if git(tree.path, "status", "--porcelain").strip():
        return Item(tree.path, False, f"{reason}, but dirty", True, None, unlock)
    # Only the checkout's own PR finishes its task: a checkout with no PR,
    # such as a reviewer's at a head that has since merged, may be live.
    completed = state in ("MERGED", "CLOSED") and ctx.plan_cache().head_on_origin(
        ctx.main, tree.head
    )
    refusal = worktree_refusal(ctx.main, tree.path, ctx.references, completed)
    profiles = (
        ()
        if refusal
        else newer_profiles(ctx.main, tree.path, ctx.plan_cache().first_parent)
    )
    if profiles:
        reason += f"; moves {len(profiles)} profile run(s) to .local/{TIP_PROFILES}"
    return Item(
        tree.path,
        not refusal,
        refusal or reason,
        True,
        branch,
        unlock,
        completed=completed,
        head=tree.head,
        checkout=tree.branch,
        profiles=profiles,
    )


def _plan_one_worktree(ctx: PlanContext, tree: Worktree) -> Item | None:
    if tree.path.is_relative_to(ctx.main / ".local/reference"):
        return None
    if tree.prunable or not tree.path.exists():
        reason = f"folder missing; {'locked' if tree.locked else 'prune its record'}"
        return Item(tree.path, not tree.locked, reason, True, prune=True)
    # A detached checkout is a task's too, wherever it lies: a stocktake's or a
    # scratch tree holds no branch to finish, only commits and output (#1728).
    task = tree.branch is None or ".t3/worktrees/" in tree.path.as_posix()
    state = ctx.pr_state(ctx.main, tree.branch) if tree.branch else None
    if state == "OPEN":
        return Item(tree.path, False, "open PR", True)
    plan_cache = ctx.plan_cache()
    merged = tree.head not in plan_cache.first_parent and plan_cache.is_ancestor(
        ctx.main, tree.head
    )
    if merged:
        reason, branch = f"merged into {BASE}", tree.branch
    else:
        reason, branch, kept = _classify_unmerged(ctx, tree, state, task)
        if kept:
            return Item(tree.path, False, reason, True)
    return _finish_worktree_item(ctx, tree, reason, branch, state)


def _plan_worktrees(ctx: PlanContext, entries: list[Worktree]) -> list[Item]:
    # A head on the base's first-parent chain is a fresh branch, not merged work.
    ctx.plan_cache()
    items = [
        item for tree in entries if (item := _plan_one_worktree(ctx, tree)) is not None
    ]
    return protect_outputs(items)


def plan_worktrees(
    main: Path,
    entries: list[Worktree],
    pr_state: PrState,
    references: str = "",
    issue_state: IssueState = gh_issue_state,
) -> list[Item]:
    return _plan_worktrees(
        PlanContext(main, pr_state, references, issue_state), entries
    )


def finished_pr(
    main: Path,
    tree: Worktree,
    state: str,
    cache: PlanCache | None = None,
) -> tuple[str, str | None, bool]:
    """Why a checkout of a merged or closed PR whose head is not merged into the
    base goes or stays, the branch to delete with it, and whether it stays: a
    head that origin lacks holds unpushed commits, so the checkout stays."""
    remote = cache.remote_head if cache is not None else origin_head
    has_origin = cache.head_on_origin if cache is not None else on_origin
    if state == "CLOSED" and tree.branch and remote(main, tree.branch) == tree.head:
        return "PR closed; origin keeps the branch", tree.branch, False
    if not has_origin(main, tree.head):
        return (
            f"PR {state.lower()}; origin lacks this head, commits unpushed",
            None,
            True,
        )
    if state == "MERGED":
        return "PR merged; local branch has unmerged commits, kept", None, False
    return "PR closed; head on origin under another branch, branch kept", None, False


def _with_builds(ctx: PlanContext, items: list[Item], idle_hours: float) -> list[Item]:
    """Follow each kept worktree with its build-rust row (#824)."""
    trees = {tree.path: tree for tree in ctx.worktrees()[1:]}
    kept = [
        trees[item.path]
        for item in items
        if item.worktree and not item.remove and item.path in trees
    ]
    builds = [_plan_build(ctx, tree, idle_hours) for tree in kept]
    protected = iter(protect_outputs([build for build in builds if build]))
    owners = {tree.path for tree, build in zip(kept, builds, strict=True) if build}
    result = []
    for item in items:
        result.append(item)
        if item.worktree and not item.remove and item.path in owners:
            result.append(next(protected))
    return result


def with_builds(
    main: Path,
    items: list[Item],
    pr_state: PrState,
    references: str,
    idle_hours: float,
) -> list[Item]:
    """Follow each kept worktree with its build-rust row (#824)."""
    return _with_builds(PlanContext(main, pr_state, references), items, idle_hours)


def _plan_build(ctx: PlanContext, tree: Worktree, idle_hours: float) -> Item | None:
    """A kept worktree's build-rust: reclaimed when idle or its work is finished."""
    build = tree.path / BUILD
    if not build.is_dir() and not build.is_symlink():
        return None
    label = "build-rust of kept worktree"
    if exclusion := build_exclusion(ctx.main, tree, ctx.references):
        return Item(build, False, f"{label}: {exclusion}")
    newest = latest_activity(tree.path)
    shown = "unknown" if newest is None else stamp(newest)
    idle = 0.0 if newest is None else time.time() - newest
    task = ".t3/worktrees/" in tree.path.as_posix()
    # Ruling B (#824): only a T3 task's checkout is reclaimed for idleness.
    if task and newest is not None and idle >= idle_hours * 3600:
        why = f"idle {idle / 3600:.0f}h; newest activity {shown}"
        seconds = idle_hours * 3600
        return Item(
            build, True, f"{label}: {why}", owner=tree.path, idle_seconds=seconds
        )
    if work_done(ctx.main, tree, ctx.pr_state, cache=ctx.plan_cache()):
        why = f"merged/closed; newest activity {shown}"
        return Item(build, True, f"{label}: {why}", owner=tree.path)
    if not task:
        return Item(build, False, f"{label}: not a T3 task; work not merged or closed")
    return Item(build, False, f"{label}: active within {idle_hours:g}h ({shown})")


def plan_build(
    main: Path, tree: Worktree, pr_state: PrState, references: str, idle_hours: float
) -> Item | None:
    """A kept worktree's build-rust: reclaimed when idle or its work is finished."""
    return _plan_build(PlanContext(main, pr_state, references), tree, idle_hours)


def build_exclusion(main: Path, tree: Worktree, references: str) -> str | None:
    """Builds that stay with their worktree: links, evidence, profiles, locks, live cwd."""
    checks: list[tuple[Callable[[], bool], str]] = [
        ((tree.path / BUILD).is_symlink, "symlinked"),
        (
            lambda: tree.path.is_relative_to(main / ".local/reference"),
            "pinned reference",
        ),
        (lambda: tree.path.name.startswith(PROFILES), "retained profile"),
        (lambda: tree.locked, "locked"),
    ]
    found = next((reason for check, reason in checks if check()), None)
    return (
        found
        or indexed_refusal(tree.path)
        or retained_refusal(main, tree.path, references)
        or cwd_refusal(tree.path)
    )


def indexed_refusal(tree: Path) -> str | None:
    """Ignore rules do not protect files already tracked or staged under build-rust.

    A worktree removed since planning, by this run or another agent, refuses
    its build's row instead of failing the run (#1213)."""
    if not tree.is_dir():
        return "worktree gone since planning"
    try:
        listed = git(tree, "ls-files", "--cached", "-z", "--", BUILD)
    except OSError:
        return "worktree gone since planning"
    except subprocess.CalledProcessError as error:
        return f"cannot inspect index: {error}"
    return "tracked or staged files under build-rust" if listed.strip("\0") else None


def work_done(
    main: Path,
    tree: Worktree,
    pr_state: PrState,
    first_parent: set[str] | None = None,
    cache: PlanCache | None = None,
) -> bool:
    """Merged into the base off its first-parent chain, or its branch's PR merged or closed."""
    if tree.branch and pr_state(main, tree.branch) in ("MERGED", "CLOSED"):
        return True
    parents = (
        cache.first_parent
        if cache is not None
        else first_parent
        if first_parent is not None
        else set(git(main, "rev-list", "--first-parent", BASE).split())
    )
    if tree.head in parents:
        return False
    if cache is not None:
        return cache.is_ancestor(main, tree.head)
    ancestor = subprocess.run(
        ["git", "-C", str(main), "merge-base", "--is-ancestor", tree.head, BASE],
        capture_output=True,
    )
    return ancestor.returncode == 0


def stamp(when: float) -> str:
    return datetime.fromtimestamp(when, UTC).strftime("%Y-%m-%d %H:%M UTC")


def latest_activity(tree: Path) -> float | None:
    """Newest of the worktree's activity marks, every top-level file, tracked or not
    (a task's logs and scratch files), and every entry under its build-rust."""
    newest = activity(tree)
    for entry in tree.iterdir() if tree.is_dir() else []:
        try:
            info = entry.lstat()
        except OSError:
            continue
        if not stat.S_ISDIR(info.st_mode):
            newest = info.st_mtime if newest is None else max(newest, info.st_mtime)
    for folder, directories, files in os.walk(tree / BUILD):
        for name in directories + files:
            try:
                when = os.lstat(os.path.join(folder, name)).st_mtime
            except OSError:
                continue
            newest = when if newest is None else max(newest, when)
    return newest


def worktree_references(main: Path) -> str:
    """Open issues include PRs; paginate so no retained task is silently omitted."""
    bodies = subprocess.check_output(
        [
            "gh",
            "api",
            "--paginate",
            "repos/{owner}/{repo}/issues?state=open&per_page=100",
            "--jq",
            ".[].body",
        ],
        cwd=main,
        text=True,
    )
    roadmap = main / "docs/roadmap.md"
    # Keep all explicit roadmap references, including shortened T3 names. This
    # conservatively includes the resume checkpoint without depending on its title.
    return bodies + (roadmap.read_text() if roadmap.exists() else "")


def last_reflog(log: Path) -> list[float]:
    """The time of a reflog's last entry, if any. Its file time says less: `git gc
    --auto` in any worktree rewrites every worktree's reflog (#1568)."""
    lines = log.read_text(errors="replace").splitlines() if log.exists() else []
    entry = re.search(r"> (\d+) [-+]\d{4}(?:\t|$)", lines[-1]) if lines else None
    return [float(entry[1])] if entry else []


def activity(tree: Path) -> float | None:
    """Newest git or top-level file write; Codex delegates hold no cwd between commands."""
    try:
        admin = tree / (tree / ".git").read_text().removeprefix("gitdir:").strip()
        marks = [admin / "HEAD", admin / "index"]
        marks += [
            tree / name
            for name in git(tree, "ls-files", "-z").split("\0")
            if name and "/" not in name
        ]
        times = [m.stat().st_mtime for m in marks if m.exists()]
        return max(times + last_reflog(admin / "logs/HEAD"), default=None)
    except OSError:
        return None


def recently_active(tree: Path) -> bool:
    newest = activity(tree)
    return newest is not None and time.time() - newest < TASK_ACTIVE_SECONDS


def worktree_refusal(
    main: Path, path: Path, references: str, completed: bool = False
) -> str | None:
    if refusal := retained_refusal(main, path, references) or cwd_refusal(path):
        return refusal
    if not completed and task_checkout(path) and recently_active(path):
        return f"task active within {TASK_ACTIVE_SECONDS // 3600} hours"
    return None


def task_checkout(path: Path) -> bool:
    """A T3 task's checkout or any detached one: its agent may hold no cwd."""
    if ".t3/worktrees/" in path.as_posix():
        return True
    branch = ["git", "-C", str(path), "symbolic-ref", "--quiet", "HEAD"]
    return subprocess.run(branch, capture_output=True).returncode != 0


def named(name: str, references: str) -> bool:
    """Whether the text names the whole folder, alone or in a path. A name that is
    also a plain word counts only in a path or marked as code."""
    before = r"[/`]" if re.fullmatch(r"[A-Za-z]+", name) else r"(?<![\w.-])"
    return bool(re.search(rf"{before}{re.escape(name)}(?![\w-]|\.\w)", references))


def retained_refusal(main: Path, path: Path, references: str) -> str | None:
    """Roadmap or issue references and retained evidence keep a worktree whole."""
    if named(path.name, references):
        return "referenced by roadmap or open issue/PR"
    local = main / ".local"
    deep = max(local.glob("deep/*/report.json"), default=None)
    evidence = deep.read_text() if deep else ""
    anchors = main / "tools/simulation/instructions.py"
    if anchors.exists():
        evidence += anchors.read_text()
    if (path / ".local").exists() and (str(path) in evidence or path.name in evidence):
        return "output named by current deep report or speed anchors"
    if any((path / ".local").rglob("provenance.json")):
        return "pinned runtime (provenance.json)"
    if unfinished_deep_runs(path / ".local"):
        return "unfinished deep run; deep --continue continues it here"
    return None


def unfinished_deep_runs(local: Path) -> list[Path]:
    """Deep runs with a run record and no report: a later call continues them."""
    return sorted(
        record.parent
        for record in local.glob("deep/*/run.json")
        if not (record.parent / "report.json").exists()
    )


def _foreign_or_gone(process: Path) -> bool:
    """True if PROCESS exited or is owned by another user."""
    try:
        return process.stat().st_uid != os.geteuid()
    except OSError as error:
        if error.errno in (errno.ENOENT, errno.ESRCH):
            return True
        raise


def _cwd_permission_ignored(process: Path, path: Path) -> bool:
    """Whether a PermissionError inspecting PROCESS's cwd can safely be skipped."""
    if _foreign_or_gone(process) or command(process) in SESSION_MANAGERS:
        return True
    start, creation = started(process), created(path)
    return start is not None and creation is not None and start < creation


def cwd_refusal(path: Path) -> str | None:
    try:
        target = path.resolve()
        for process in PROC_ROOT.iterdir():
            if not process.name.isdecimal():
                continue
            try:
                # Another user's process (init, system daemons) hides its cwd.
                if _foreign_or_gone(process):
                    continue
                cwd = (process / "cwd").resolve(strict=True)
                if cwd == target or cwd.is_relative_to(target):
                    return "live process cwd inside worktree"
            except OSError as error:
                if error.errno in (errno.ENOENT, errno.ESRCH):
                    continue
                # A non-dumpable process (`(sd-pam)`) hides its cwd from its own user.
                if isinstance(error, PermissionError) and _cwd_permission_ignored(
                    process, path
                ):
                    continue
                return f"cannot inspect process cwd: {error}"
    except OSError as error:
        return f"cannot inspect process cwd: {error}"
    return None


def command(process: Path) -> str | None:
    try:
        return (process / "comm").read_text().strip()
    except OSError:
        return None


def started(process: Path) -> float | None:
    """Upper bound on start time in epoch seconds; unknown prevents removal."""
    try:
        boot = re.search(r"^btime (\d+)$", (PROC_ROOT / "stat").read_text(), re.M)
        # Field 22 of /proc/PID/stat; the command name may contain spaces and parentheses.
        ticks = int((process / "stat").read_text().rsplit(")", 1)[1].split()[19])
        frequency = os.sysconf("SC_CLK_TCK")
        if boot is None or ticks < 0 or frequency <= 0:
            return None
        # btime truncates seconds and starttime truncates clock ticks.
        return int(boot[1]) + 1 + (ticks + 1) / frequency
    except (OSError, IndexError, ValueError):
        return None


def created(tree: Path) -> float | None:
    """`git worktree add` writes the admin directory's commondir once."""
    try:
        admin = (tree / ".git").read_text().removeprefix("gitdir:").strip()
        return (tree / admin / "commondir").stat().st_mtime
    except OSError:
        return None


@dataclass(frozen=True)
class OutputHandle:
    path: Path
    device: int
    inode: int


def open_outputs() -> tuple[list[OutputHandle], str | None]:
    """Snapshot writable regular-file FDs; an unreadable live process prevents removal,
    but for the user's session managers, which never let their own user read them."""
    handles: list[OutputHandle] = []
    try:
        for process in PROC_ROOT.iterdir():
            if not process.name.isdecimal():
                continue
            try:
                if _foreign_or_gone(process):
                    continue
                for fd in (process / "fd").iterdir():
                    try:
                        info = fd.stat()
                        if not stat.S_ISREG(info.st_mode):
                            continue
                        fields = dict(
                            line.split(":", 1)
                            for line in (process / "fdinfo" / fd.name)
                            .read_text()
                            .splitlines()
                        )
                        if int(fields["flags"], 8) & os.O_ACCMODE == os.O_RDONLY:
                            continue
                        handles.append(
                            OutputHandle(fd.resolve(), info.st_dev, info.st_ino)
                        )
                    except OSError as error:
                        if error.errno not in (errno.ENOENT, errno.ESRCH):
                            raise
            except OSError as error:
                if not (
                    error.errno in (errno.ENOENT, errno.ESRCH)
                    or isinstance(error, PermissionError)
                    and (
                        _foreign_or_gone(process)
                        or command(process) in SESSION_MANAGERS
                    )
                ):
                    raise
    except OSError as error:
        return handles, f"cannot inspect live output handles: {error}"
    return handles, None


def output_info(path: Path) -> os.stat_result:
    """A dangling link, or one that leads back to itself, has no target whose open
    writers need protection."""
    try:
        return path.stat()
    except OSError as error:
        if error.errno not in (errno.ENOENT, errno.ELOOP):
            raise
        info = path.lstat()
        if not stat.S_ISLNK(info.st_mode):
            raise
        return info


def lease_refusal(paths: list[Path]) -> str | None:
    """Check for writers through the kernel when proc hides a process's descriptors."""
    for path in paths:
        try:
            if not stat.S_ISREG(output_info(path).st_mode):
                continue
            descriptor = os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_CLOEXEC)
            try:
                # Lease breaks use the normally ignored SIGURG instead of fatal SIGIO.
                fcntl.fcntl(descriptor, fcntl.F_SETOWN, os.getpid())
                fcntl.fcntl(descriptor, fcntl.F_SETSIG, signal.SIGURG)
                fcntl.fcntl(descriptor, fcntl.F_SETLEASE, fcntl.F_RDLCK)
            finally:
                os.close(descriptor)
        except OSError as error:
            if error.errno == errno.EAGAIN:
                return "live open output handle"
            return f"cannot inspect output candidate: {error}"
    return None


def output_refusal(
    path: Path, handles: list[OutputHandle], error: str | None
) -> str | None:
    target = path.resolve()
    if any(
        handle.path == target or handle.path.is_relative_to(target)
        for handle in handles
    ):
        return "live open output handle"
    identities = {(handle.device, handle.inode) for handle in handles}
    try:
        paths = [path]
        if path.is_dir() and not path.is_symlink():

            def unreadable(inspection_error: OSError) -> None:
                raise inspection_error

            for folder, directories, files in os.walk(path, onerror=unreadable):
                paths.extend(Path(folder) / name for name in directories + files)
        if any(
            (info.st_dev, info.st_ino) in identities
            for info in (output_info(p) for p in paths)
        ):
            return "live open output handle"
    except OSError as inspection_error:
        return f"cannot inspect output candidate: {inspection_error}"
    if error is not None:
        return lease_refusal(paths)
    return None


def protect_outputs(items: list[Item]) -> list[Item]:
    handles, error = open_outputs()
    return [
        replace(item, remove=False, reason=reason)
        if item.remove
        and not item.prune
        and (reason := output_refusal(item.path, handles, error))
        else item
        for item in items
    ]


def touched(path: Path) -> float:
    children = path.iterdir() if path.is_dir() else []
    return max([path.stat().st_mtime] + [c.lstat().st_mtime for c in children])


def finished(main: Path, report: Path) -> tuple[bool, str]:
    """A finished run is removable once the commit its report names is integrated."""
    try:
        value = json.loads(report.read_text())
    except (OSError, UnicodeDecodeError, json.JSONDecodeError):
        value = None
    # Simulation and verification reports name candidate_commit; deep reports, commit.
    fields = value if isinstance(value, dict) else {}
    commit = fields.get("candidate_commit", fields.get("commit"))
    if not isinstance(commit, str) or not commit:
        return False, "unclassified run output"
    ancestor = subprocess.run(
        ["git", "-C", str(main), "merge-base", "--is-ancestor", commit, BASE],
        capture_output=True,
    )
    if ancestor.returncode:
        return False, f"candidate {commit[:12]} not integrated; may be open-PR evidence"
    return True, f"finished run of integrated {commit[:12]}"


def retained_runs(local: Path) -> dict[Path, str]:
    """Run folders kept whatever their age: the current deep report, an
    unfinished deep run and what either names, and current profiles."""
    keep: dict[Path, str] = {}
    deep = max((r.parent for r in local.glob("deep/*/report.json")), default=None)
    named = [
        (run, "run.json", "unfinished deep run", "named by an unfinished deep run")
        for run in unfinished_deep_runs(local)
    ]
    if deep is not None:
        named.append(
            (
                deep,
                "report.json",
                "current deep report",
                "referenced by the deep report",
            )
        )
    for run, record, reason, reference in named:
        keep[run] = reason
        for folder, name in REFERENCE.findall((run / record).read_text()):
            keep.setdefault(local / folder / name, reference)
    for run in current_profiles(local / "simulation").values():
        keep.setdefault(run, "current candidate profile")
    for run in current_profiles(local / TIP_PROFILES, measured).values():
        keep.setdefault(run, "current tip profile")
    return keep


def current_profiles(
    simulation: Path, eligible: Callable[[Path, str], bool] | None = None
) -> dict[Path, Path]:
    """The newest run folder holding each scenario's candidate profile, among
    the runs ELIGIBLE for it: a failed retry must not hide a usable one."""
    profiles: dict[Path, Path] = {}
    for out in sorted(simulation.glob("*/**/candidate/callgrind.out")):
        relative = out.relative_to(simulation)
        run = simulation / relative.parts[0]
        if eligible is None or eligible(run, relative.parts[1]):
            profiles[Path(*relative.parts[1:])] = run
    return profiles


def run_report(run: Path) -> dict[str, Any]:
    """RUN's report, or an empty one."""
    try:
        report = json.loads((run / "report.json").read_text())
    except (OSError, ValueError):
        return {}
    return report if isinstance(report, dict) else {}


def measured(run: Path, scenario: str) -> bool:
    """Whether RUN's report holds SCENARIO's candidate count. A count that only
    the anchor guard failed is usable; a failed comparison records none."""
    return not run.is_symlink() and any(
        result.get("scenario") == scenario
        and (result.get("instruction_speed") or {}).get("candidate")
        for result in run_report(run).get("results", [])
    )


def newer_profiles(main: Path, tree: Path, tips: set[str]) -> tuple[Path, ...]:
    """TREE's runs that measured a base tip and are newer, for some scenario,
    than the kept tip profile: speed.md attributes against the last
    stocktake's profile, so removing a stocktake's tree must not take it (#1728)."""
    kept = current_profiles(main / ".local" / TIP_PROFILES, measured)
    candidates = current_profiles(
        tree / ".local/simulation",
        lambda run, scenario: (
            measured(run, scenario) and run_report(run).get("candidate_commit") in tips
        ),
    )
    runs = {
        run
        for scenario, run in candidates.items()
        if run.name > kept.get(scenario, Path()).name
    }
    return tuple(sorted(runs))


def move_profiles(main: Path, item: Item) -> str | None:
    """Move ITEM's planned profile runs into .local/tip-profiles, out of the
    reach of the simulator's own pruning of .local/simulation."""
    profiles = main / ".local" / TIP_PROFILES
    for run in item.profiles:
        if (profiles / run.name).exists():
            return f"profile run {run.name} already in {profiles}"
    profiles.mkdir(parents=True, exist_ok=True)
    for run in item.profiles:
        shutil.move(run, profiles / run.name)
    return None


def plan_growth_inputs(entry: Path, now: float) -> list[Item]:
    """Prune stale expanded Rust dumps under .local/growth-inputs; keep the rest."""
    dumps: list[tuple[float, Path]] = []
    for child in entry.iterdir():
        if not child.name.endswith(".rs") or child.is_symlink():
            continue
        try:
            info = child.lstat()
        except OSError:
            continue
        if stat.S_ISREG(info.st_mode):
            dumps.append((info.st_mtime, child))
    dumps.sort(key=lambda pair: (pair[0], pair[1].name), reverse=True)
    items = [Item(entry, False, "growth-inputs cache")]
    for mtime, dump in dumps[GROWTH_KEEP_RS:]:
        if now - mtime >= RUNNING_SECONDS:
            items.append(
                Item(
                    dump,
                    True,
                    f"stale expanded Rust dump; idle {RUNNING_SECONDS // 3600} hours",
                )
            )
    return items


def plan_commit_results(entry: Path, now: float) -> list[Item]:
    """Prune the longest unused results, locks and leftovers of commit_cache.py."""
    files: list[tuple[float, Path]] = []
    for child in entry.iterdir():
        with contextlib.suppress(OSError):
            info = child.lstat()
            if stat.S_ISREG(info.st_mode):
                files.append((info.st_mtime, child))
    files.sort(reverse=True)
    reason = f"commit result; unused {RUNNING_SECONDS // 3600} hours"
    return [Item(entry, False, "commit result cache")] + [
        Item(path, True, reason)
        for used, path in files[COMMIT_RESULTS_KEEP:]
        if now - used >= RUNNING_SECONDS
    ]


def plan_preflight(entry: Path, now: float) -> list[Item]:
    """Prune stale push-* log dirs under .local/preflight; keep records and caches."""
    pushes: list[tuple[float, Path]] = []
    for child in entry.iterdir():
        if (
            not child.name.startswith("push-")
            or child.is_symlink()
            or not child.is_dir()
        ):
            continue
        try:
            pushes.append((touched(child), child))
        except OSError:
            continue
    pushes.sort(key=lambda pair: (pair[0], pair[1].name), reverse=True)
    items = [Item(entry, False, "preflight records and caches")]
    for mtime, folder in pushes[PREFLIGHT_KEEP_PUSH:]:
        if now - mtime >= RUNNING_SECONDS:
            items.append(
                Item(
                    folder,
                    True,
                    f"stale pre-push logs; idle {RUNNING_SECONDS // 3600} hours",
                )
            )
    return items


def plan_enqueue_check(entry: Path, now: float) -> list[Item]:
    """Remove the compiled Rust of joined_check.py once it is large and unused."""
    items = [Item(entry, False, "checkout and compiled Rust of ci.py enqueue")]
    target = entry / "target"
    with contextlib.suppress(OSError):
        used = (entry / "check.log").stat().st_mtime
        if now - used >= RUNNING_SECONDS and size(target) > ENQUEUE_TARGET_BYTES:
            reason = f"outgrown compiled Rust; unused {RUNNING_SECONDS // 3600} hours"
            items.append(Item(target, True, reason))
    return items


def _plan_output_entry(
    entry: Path, local: Path, now: float, keep: dict[Path, str], references: str
) -> list[Item]:
    items = []
    for run in sorted(entry.iterdir()):
        # Bare names cover .local, resolved, inner-file and listed forms.
        if re.search(r"(?<![\w.-])" + re.escape(run.name) + r"(?![\w.-])", references):
            keep.setdefault(run, "referenced by roadmap or open issue/PR")
        if run in keep:
            items.append(Item(run, False, keep[run]))
        elif (run / "report.json").exists():
            items.append(Item(run, *finished(local.parent, run / "report.json")))
        elif now - touched(run) < RUNNING_SECONDS:
            items.append(Item(run, False, "no report.json; may be running"))
        else:
            items.append(
                Item(
                    run,
                    True,
                    f"no report.json; idle {RUNNING_SECONDS // 3600} hours",
                )
            )
    return items


def _classify_local(entry: Path) -> Item:
    name = entry.name
    if name in KEPT:
        return Item(entry, False, KEPT[name])
    if name.startswith("build-"):
        return Item(entry, False, "shared build")
    if name.endswith((".lock", ".gate", ".holders")):
        return Item(entry, False, "lock")
    if (entry / "provenance.json").exists():
        return Item(entry, False, "pinned runtime (provenance.json)")
    if name == "comparison-logs" or (entry.is_file() and name.endswith(".log")):
        return Item(entry, True, "ad hoc log")
    return Item(entry, False, "unknown; remove by hand if ad hoc output")


def _plan_local_entry(
    entry: Path, local: Path, now: float, keep: dict[Path, str], references: str
) -> list[Item]:
    name = entry.name
    if entry.is_dir():
        if name in OUTPUT:
            return _plan_output_entry(entry, local, now, keep, references)
        if name == "growth-inputs":
            return plan_growth_inputs(entry, now)
        if name == "commit-results":
            return plan_commit_results(entry, now)
        if name == "enqueue-check":
            return plan_enqueue_check(entry, now)
        if name == "preflight":
            return plan_preflight(entry, now)
    return [_classify_local(entry)]


def plan_local(local: Path, now: float, references: str = "") -> list[Item]:
    keep = retained_runs(local)
    items = []
    for entry in sorted(local.iterdir()) if local.is_dir() else []:
        items.extend(_plan_local_entry(entry, local, now, keep, references))
    return protect_outputs(items)


def nested_worktrees(trees: list[Worktree], path: Path) -> list[Worktree]:
    """Worktrees whose folder lies inside PATH: removing PATH deletes them too."""
    return [
        tree for tree in trees if tree.path != path and tree.path.is_relative_to(path)
    ]


def hold_kept(
    main: Path, items: list[Item], entries: list[Worktree] | None = None
) -> list[Item]:
    """Keep every row whose recursive removal would delete a kept worktree.

    `git worktree remove` and `rmtree` take a nested worktree with its
    container, locked or dirty, so a container of one that is not removed
    stays; repeated for nests deeper than two (#1213)."""
    trees = entries if entries is not None else list_worktrees(main)
    while True:
        removed = {item.path for item in items if item.remove and item.worktree}
        changed = False
        for index, item in enumerate(items):
            if not item.remove or item.prune:
                continue
            kept = [
                tree
                for tree in nested_worktrees(trees, item.path)
                if tree.path not in removed
            ]
            if kept:
                reason = f"holds kept worktree {kept[0].path.name}"
                items[index] = replace(item, remove=False, reason=reason)
                changed = True
        if not changed:
            return items


def inner_first(items: list[Item]) -> list[Item]:
    """Each row after the rows that lie under its path, otherwise in order."""
    paths = {item.path for item in items}
    children: dict[Path, list[Item]] = {}
    for item in items:
        for parent in item.path.parents:
            if parent in paths:
                children.setdefault(parent, []).append(item)
    placed: list[Item] = []
    seen: set[int] = set()

    def place(item: Item) -> None:
        if id(item) in seen:
            return
        seen.add(id(item))
        for other in children.get(item.path, ()):
            place(other)
        placed.append(item)

    for item in items:
        place(item)
    return placed


def contained(item: Item, items: list[Item]) -> bool:
    """A removed row inside another removed row: the outer row's size holds it."""
    return any(
        other is not item
        and other.remove
        and other.path != item.path
        and item.path.is_relative_to(other.path)
        for other in items
    )


def _plan(ctx: PlanContext, now: float) -> list[Item]:
    _, *linked = ctx.worktrees()
    trees = _plan_worktrees(ctx, linked)
    return trees + plan_local(ctx.main / ".local", now, ctx.references)


def plan(
    repo: Path,
    pr_state: PrState,
    now: float,
    references: str = "",
    issue_state: IssueState = gh_issue_state,
) -> list[Item]:
    main, *linked = list_worktrees(repo)
    ctx = PlanContext(
        main.path, pr_state, references, issue_state, entries=[main, *linked]
    )
    return _plan(ctx, now)


def size(path: Path) -> int:
    if not path.is_dir() or path.is_symlink():
        return path.lstat().st_size
    walk = os.walk(path)
    return sum(
        os.lstat(os.path.join(d, f)).st_size for d, _, files in walk for f in files
    )


def human(count: int) -> str:
    if count < 1024:
        return f"{count}B"
    scaled = float(count)
    for unit in "KMGT":
        scaled /= 1024
        if scaled < 1024 or unit == "T":
            break
    return f"{scaled:.1f}{unit}"


def writable(path: Path) -> None:
    """Extracted runtimes ship read-only folders that block removal."""
    for folder, subfolders, _ in os.walk(path):
        for name in subfolders:
            target = os.path.join(folder, name)
            if not os.path.islink(target):
                os.chmod(target, os.lstat(target).st_mode | stat.S_IWUSR)
    if path.is_dir() and not path.is_symlink():
        path.chmod(path.stat().st_mode | stat.S_IWUSR)


def remove(main: Path, item: Item, references: str = "") -> str | None:
    """Remove ITEM; return the refusal when git keeps it."""
    if item.prune:
        git(main, "worktree", "prune")
        listed = {tree.path for tree in list_worktrees(main)}
        return "record not pruned" if item.path in listed else None
    if refusal := ownership_refusal(main, item, references):
        return refusal
    handles, error = open_outputs()
    if refusal := output_refusal(item.path, handles, error) or identity_refusal(item):
        # A build whose worktree went during the scans is that, not unreadable.
        owner = item.owner
        return (
            "worktree gone since planning" if owner and not owner.is_dir() else refusal
        )
    if not item.worktree:
        return delete_output(main, item)
    command = ["git", "-C", str(main), "worktree", "remove", str(item.path)]
    writable(item.path)
    # Last, after the slow permission walk: only `worktree remove` itself follows.
    if refusal := (
        changed_refusal(item)
        or nested_refusal(main, item.path)
        or move_profiles(main, item)
    ):
        return refusal
    removed = subprocess.run(command, capture_output=True, text=True)
    if removed.returncode:
        return removed.stderr.strip()
    return delete_branch(main, item)


def identity_refusal(item: Item) -> str | None:
    try:
        info = item.path.lstat()
    except OSError as error:
        return f"cannot inspect output candidate: {error}"
    if item.identity is None or item.identity != (info.st_dev, info.st_ino):
        return "output candidate identity changed since planning"
    return None


def changed_refusal(item: Item) -> str | None:
    """A checkout that became dirty, or whose HEAD or branch is not the planned one."""
    if git(item.path, "status", "--porcelain").strip():
        return "worktree became dirty"
    if not item.head:
        return None
    head = git(item.path, "rev-parse", "HEAD").strip()
    checkout = subprocess.run(
        ["git", "-C", str(item.path), "symbolic-ref", "--quiet", "--short", "HEAD"],
        capture_output=True,
        text=True,
    ).stdout.strip()
    if head != item.head or (checkout or None) != item.checkout:
        return (
            f"head moved since planning (now {head[:10]} on {checkout or 'no branch'})"
        )
    # Again here, last: a writer needs a process inside the tree.
    return cwd_refusal(item.path)


def delete_branch(main: Path, item: Item) -> str | None:
    """Delete the removed checkout's branch while its tip is still the planned head.

    `update-ref -d` with the planned head deletes only that tip, atomically. A
    branch another worktree has checked out stays, as `branch -D` would keep it,
    and the branch's configuration goes with it. The plan checked origin, so
    there is no upstream comparison as `branch -d` makes.
    """
    if item.branch is None:
        return None
    if any(tree.branch == item.branch for tree in list_worktrees(main)):
        return f"worktree removed; branch {item.branch} kept: checked out elsewhere"
    deleted = subprocess.run(
        ["git", "-C", str(main), "update-ref", "-d", f"refs/heads/{item.branch}"]
        + ([item.head] if item.head else []),
        capture_output=True,
        text=True,
    )
    if deleted.returncode:
        return f"worktree removed; branch {item.branch} kept: {deleted.stderr.strip()}"
    section = ["config", "--remove-section", f"branch.{item.branch}"]
    subprocess.run(["git", "-C", str(main), *section], capture_output=True)
    return None


def nested_refusal(main: Path, path: Path) -> str | None:
    """Last before a recursive removal: a worktree still listed inside PATH,
    one this run kept or refused, or one made since planning."""
    for tree in nested_worktrees(list_worktrees(main), path):
        if tree.path.exists():
            return f"holds kept worktree {tree.path.name}"
    return None


def delete_output(main: Path, item: Item) -> str | None:
    """Delete a non-worktree item; a build first rechecks after the output scans."""
    if item.owner is not None and (
        refusal := indexed_refusal(item.owner) or idle_refusal(item)
    ):
        return refusal
    writable(item.path)
    # Last, after the slow permission walk: only the recursive removal follows.
    if refusal := nested_refusal(main, item.path):
        return refusal
    if item.path.is_dir() and not item.path.is_symlink():
        shutil.rmtree(item.path)
    else:
        item.path.unlink()
    return None


def idle_refusal(item: Item) -> str | None:
    if item.idle_seconds is None or item.owner is None:
        return None
    newest = latest_activity(item.owner)
    if newest is None or time.time() - newest < item.idle_seconds:
        return "activity since planning"
    return None


def ownership_refusal(main: Path, item: Item, references: str) -> str | None:
    """Recheck a worktree, or a kept worktree's build, just before deletion."""
    if item.worktree:
        return worktree_refusal(main, item.path, references, item.completed)
    return build_refusal(main, item, references) if item.owner else None


def build_refusal(main: Path, item: Item, references: str) -> str | None:
    owner = item.owner
    assert owner is not None
    if item.path.is_symlink():
        return "build-rust became a symlink"
    if any(tree.locked for tree in list_worktrees(main) if tree.path == owner):
        return "worktree became locked"
    if refusal := (
        indexed_refusal(owner)
        or retained_refusal(main, owner, references)
        or cwd_refusal(owner)
    ):
        return refusal
    return idle_refusal(item)


def main(
    argv: list[str] | None = None,
    pr_state: PrState = gh_pr_state,
    references_reader: Callable[[Path], str] = worktree_references,
    issue_state: IssueState = gh_issue_state,
) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--apply", action="store_true", help="remove the listed items")
    parser.add_argument(
        "--fetch",
        action="store_true",
        help="fetch and prune origin refs before planning (always done with --apply)",
    )
    parser.add_argument(
        "--repo", type=Path, default=Path(__file__).resolve().parents[1]
    )
    parser.add_argument(
        "--idle-hours",
        type=float,
        default=IDLE_HOURS,
        help="reclaim a kept worktree's build-rust after this long idle (default: %(default)g)",
    )
    args = parser.parse_args(argv)
    entries = list_worktrees(args.repo)
    main_root = entries[0].path
    if args.apply or args.fetch:
        git(main_root, "fetch", "--prune", "--quiet", "origin")
    pr_lookup = memoized_pr_state(pr_state)
    cache = PlanCache.build(main_root)
    references = references_reader(main_root)
    ctx = PlanContext(
        main_root, pr_lookup, references, issue_state, cache=cache, entries=entries
    )
    items = _plan(ctx, time.time())
    items = hold_kept(main_root, items, entries=entries)
    items = _with_builds(ctx, items, args.idle_hours)
    items = inner_first(hold_kept(main_root, items, entries=entries))
    total = 0
    removed = [row for row in items if row.remove]
    for item in items:
        bytes_ = size(item.path) if item.remove and item.path.exists() else 0
        # Dry, an outer row's size already holds the rows inside it; applied,
        # the inner rows are gone before the outer row is sized.
        if bytes_ and (args.apply or not contained(item, removed)):
            total += bytes_
        shown = human(bytes_) if item.remove else "-"
        label = "remove" if item.remove else "keep  "
        print(f"{label} {shown:>7} {item.path} ({item.reason})", flush=True)
        if item.unlock and args.apply:
            git(main_root, "worktree", "unlock", str(item.path))
        if item.remove and args.apply:
            refusal = remove(main_root, item, references)
            if refusal:
                total -= bytes_
                print(f"       kept: {refusal}", flush=True)
    verb = "removed" if args.apply else "removable; rerun with --apply"
    print(f"{human(total)} {verb}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
