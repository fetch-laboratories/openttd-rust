"""PRs that stack on others: their gates' base, and what may merge with them (#1367).

A lower PR is one whose commits another PR, the upper one, contains. While it is
in the merge queue, the upper PR's base-relative gates compare with its head
(`gate_base`), so the upper PR answers for its own change only. A gate run here,
as preflight runs it, already does so while the lower PR is only open (#1449);
Quick, the queue and `ci.py enqueue` wait until it is queued.

The queue groups `ALLGREEN`, but that does not keep the lower PR's commits out
when the lower PR leaves: the upper head contains them, its rebuilt group has the
same tree, and ci-request.yml then carries the earlier group's pass without
running a gate. So `hold` lets an upper PR's group pass only once the group it was
built on is on the protected branch. No earlier pass exists to carry otherwise,
and a group built without the lower PR fails.

The queue is read from its branches with `git ls-remote`: most Quick steps have
no GitHub token.
"""

import json
import os
import re
import subprocess
import sys
import time
from collections.abc import Callable, Iterable
from dataclasses import dataclass
from functools import partial
from pathlib import Path
from typing import Any

import vcs

PROTECTED = "rust-migration"
QUEUE = f"refs/heads/gh-readonly-queue/{PROTECTED}/"
GROUP = re.compile(re.escape(QUEUE) + r"pr-([1-9][0-9]*)-[0-9a-f]{40}")
PULL = re.compile(r"refs/pull/([1-9][0-9]*)/head")
# Marks a local commit that joins lower heads, which `gate_base` returns as it is.
JOINED = "stacked-base@localhost"
# Every other event, a merge group's and a push's above all, keeps its real base.
STACKING_EVENTS = ("", "pull_request", "workflow_dispatch")
# A transfer that stalls fails, rather than hold a gate.
NETWORK = ("-c", "http.lowSpeedLimit=1", "-c", "http.lowSpeedTime=60")
# The queue drops a group after 90 minutes; end before it, with a reason.
HOLD_SECONDS = 75 * 60
HOLD_INTERVAL = 15
# GitHub deletes a merged group's branch around the time it moves the base.
MISSED_READS = 4

Git = Callable[..., str]


@dataclass(frozen=True)
class Remote:
    """One read of the remote: the protected tip, each queued group's PR by its
    commit, every PR's head, and the current branch's."""

    tip: str
    groups: dict[str, int]
    pulls: dict[int, str]
    own: str


def read_remote(run: Git, branch: str = "") -> Remote:
    tip = f"refs/heads/{PROTECTED}"
    own = f"refs/heads/{branch or PROTECTED}"
    patterns = (tip, own, f"{QUEUE}*", "refs/pull/*/head")
    listed = run(*NETWORK, "ls-remote", "origin", *patterns)
    rows = [line.split("\t") for line in listed.splitlines()]
    refs = {ref: sha for sha, ref in rows}
    if tip not in refs:
        raise ValueError(f"the remote lists no {PROTECTED}")
    return Remote(
        refs[tip],
        {sha: int(m[1]) for ref, sha in refs.items() if (m := GROUP.fullmatch(ref))},
        {int(m[1]): sha for ref, sha in refs.items() if (m := PULL.fullmatch(ref))},
        refs.get(own, ""),
    )


def commits(run: Git, *revisions: str) -> set[str]:
    return set(run("rev-list", *revisions, "--").split())


def fetch(run: Git, shas: Iterable[str]) -> None:
    """Fetch the commits this clone lacks."""
    missing = []
    for sha in dict.fromkeys(shas):
        try:
            run("rev-parse", "-q", "--verify", f"{sha}^{{commit}}")
        except subprocess.CalledProcessError:
            missing.append(sha)
    if missing:
        flags = ("--quiet", "--no-tags", "--no-write-fetch-head")
        run(*NETWORK, "fetch", *flags, "origin", *missing)


def contains(run: Git, commit: str, ancestor: str) -> bool:
    return not run("rev-list", "-n", "1", ancestor, f"^{commit}", "--").strip()


def join(run: Git, base: str, heads: Iterable[str]) -> str:
    """The commit holding `base` and every head: one of them where it contains the
    rest, else a local merge commit no ref names. A conflict raises
    CalledProcessError."""
    joined = base
    for head in heads:
        if contains(run, joined, head):
            continue
        if contains(run, head, joined):
            joined = head
            continue
        tree = run("merge-tree", "--write-tree", joined, head).split()[0]
        identity = ("-c", "user.name=stacked base", "-c", f"user.email={JOINED}")
        parents = ("-p", joined, "-p", head)
        message = ("-m", "Local base of a stacked PR")
        joined = run(*identity, "commit-tree", tree, *parents, *message).strip()
    return joined


CONFLICTED = re.compile(r"^[0-7]{6} [0-9a-f]+ [123]\t(.+)$", re.M)


def queue_clash(
    run: Git, tip: str, head: str, ahead: Iterable[tuple[int, str]]
) -> tuple[int | None, list[str]] | None:
    """The first of the queued PRs `ahead`, given in queue order with their heads,
    that `head` cannot merge behind, and the files that conflict; None in its place
    where `head` conflicts with `tip` itself. The queue merges each PR onto the ones
    before it, so each is joined to those before testing."""
    ahead = list(ahead)
    fetch(run, [tip, head, *(sha for _, sha in ahead)])
    joined = tip
    for number, sha in [(None, tip), *ahead]:
        try:
            joined = join(run, joined, [sha])
        except subprocess.CalledProcessError as error:
            # `git merge-tree` exits 1 on a conflict. The queue builds nothing on
            # an entry that conflicts with those ahead of it.
            if error.returncode != 1:
                raise
            continue
        try:
            join(run, joined, [head])
        except subprocess.CalledProcessError as error:
            if error.returncode != 1:
                raise
            return number, sorted(set(CONFLICTED.findall(error.output)))
    return None


def conflicts(run: Git, base: str, head: str) -> tuple[str, list[str]]:
    """The commit that joins `head` to `base`, or an empty name with the files that
    conflict."""
    try:
        return join(run, base, [head]), []
    except subprocess.CalledProcessError as error:
        # `git merge-tree` exits 1 on a conflict.
        if error.returncode != 1:
            raise
        return "", sorted(set(CONFLICTED.findall(error.output)))


def changed_files(run: Git, tip: str, head: str) -> set[str]:
    """Files `head` changed relative to its merge base(s) with `tip`."""
    bases = run("merge-base", "--all", tip, head).split()
    changed: set[str] = set()
    for base in bases:
        changed.update(run("diff", "--name-only", base, head).splitlines())
    return changed


def clashes(
    run: Git, tip: str, head: str, others: Iterable[tuple[int, str]]
) -> dict[int, list[str]]:
    """Those of the PRs `others`, given with their heads, that `head` cannot merge
    behind on the protected `tip`, each taken alone, and the files that conflict.
    A file either side conflicts on with `tip` is dropped only when it is a tip
    artifact (at least one side did not change it, or their direct merge is clean);
    a shared file both sides changed and directly conflict on is still named (#1442)."""
    others = list(others)
    fetch(run, [tip, head, *(sha for _, sha in others)])
    # Joined first: two heads alone also conflict over what the base has since
    # taken from one of them.
    ours, with_tip = conflicts(run, tip, head)
    own_changed: set[str] | None = None
    found = {}
    for number, sha in others:
        theirs, their_tip = conflicts(run, tip, sha)
        raw = conflicts(run, theirs or sha, ours or head)[1]
        stale = {*with_tip, *their_tip}
        files = [name for name in raw if name not in stale]
        if stale_hits := [name for name in raw if name in stale]:
            if own_changed is None:
                own_changed = changed_files(run, tip, head)
            both_changed = own_changed & changed_files(run, tip, sha)
            if shared_stale := [name for name in stale_hits if name in both_changed]:
                direct = set(conflicts(run, sha, head)[1])
                files.extend(name for name in shared_stale if name in direct)
        if files:
            found[number] = sorted(set(files))
    return found


def drawn_merge(run: Git, first: str, second: str) -> str:
    """A commit with the ancestry of a merge of `second` into `first`: one of them
    where it contains the other, else a local commit with `first`'s tree. Merge
    bases read the graph alone, and a merge that conflicts has no tree yet."""
    if contains(run, first, second):
        return first
    if contains(run, second, first):
        return second
    identity = ("-c", "user.name=stacked base", "-c", f"user.email={JOINED}")
    parents = ("-p", first, "-p", second)
    tree = f"{first}^{{tree}}"
    return run(*identity, "commit-tree", tree, *parents, "-m", "Drawn merge").strip()


def bases_once_landed(run: Git, tip: str, branch: str, landing: Iterable[str]) -> int:
    """How many merge bases `branch` has with the protected branch once the heads
    `landing` have merged onto `tip`, each in a merge of its own as the queue lands
    it. Two where the branch holds such a head beside base commits that head lacks:
    GitHub then reads the branch as conflicting though Git finds no conflict, and
    only one more merge of the protected branch queues it (#1442, #1675)."""
    future = tip
    for head in landing:
        future = drawn_merge(run, future, head)
    return len(run("merge-base", "--all", branch, future).split())


def payload() -> dict[str, Any]:
    path = os.getenv("GITHUB_EVENT_PATH")
    return json.loads(Path(path).read_text()) if path else {}


def own_heads(run: Git, head: str, remote: Remote, event: str) -> set[str]:
    """Heads that are the checked change itself, so never a lower PR's."""
    own = {run("rev-parse", f"{head}^{{commit}}").strip(), remote.own}
    if event == "workflow_dispatch":
        # A requested run checks out GitHub's test merge of the PR's head.
        own.add(run("rev-parse", f"{head}^2").strip())
    found = payload() if event else {}
    number = found.get("number") or (found.get("inputs") or {}).get("pr")
    return own | {remote.pulls.get(int(number or 0), "")}


def open_pulls(numbers: Iterable[int]) -> list[int]:
    """Those of the PRs that are open. The remote also lists closed ones' heads.
    Where GitHub cannot be asked, none: the gate then counts their changes too."""
    try:
        return [
            n
            for n in numbers
            if json.loads(vcs.gh("api", f"repos/{{owner}}/{{repo}}/pulls/{n}"))["state"]
            == "open"
        ]
    except (OSError, subprocess.CalledProcessError, ValueError) as error:
        print(f"open PRs below this one not read: {error}", file=sys.stderr)
        return []


def lower_heads(
    run: Git, base: str, head: str, event: str, unqueued: bool
) -> tuple[list[str], str]:
    """What the change stacks on beyond `base`, with a description: the heads of
    queued PRs it contains, with `unqueued` those of open ones too, and, where it
    contains a PR merged since `base`, its merge bases with the live protected tip.
    A head on the protected branch is no PR's: it stacks on nothing, so that a gate
    can measure the window from `base` to it."""
    mine = commits(run, head, f"^{base}")
    if not mine or "origin" not in run("remote").split():
        return [], ""
    branch = run("rev-parse", "--abbrev-ref", "HEAD").strip()
    remote = read_remote(run, branch)
    own = own_heads(run, head, remote, event)
    others = {n: s for n, s in remote.pulls.items() if s in mine and s not in own}
    if not others:
        return [], ""
    queued = [n for n in dict.fromkeys(remote.groups.values()) if n in others]
    heads = [others[n] for n in queued]
    names = [f"queued #{n}" for n in queued]
    fetch(run, [remote.tip])
    unmerged = commits(run, head, f"^{base}", f"^{remote.tip}")
    if not unmerged:
        return [], ""
    # A detached head names no branch, so its own PR could pass for a lower one.
    if unqueued and branch != "HEAD":
        waiting = [n for n, s in others.items() if s in unmerged and n not in queued]
        opened = open_pulls(waiting)
        heads += [others[n] for n in opened]
        names += [f"open #{n}" for n in opened]
    if merged := [n for n, sha in others.items() if sha not in unmerged]:
        heads = [*run("merge-base", "--all", head, remote.tip).split(), *heads]
        names = [*(f"merged #{n}" for n in merged), *names]
    return heads, ", ".join(names)


def open_below(run: Git, base: str, head: str) -> dict[int, str]:
    """In a pull request's or a requested run's checks, the open PRs that `head`
    holds beyond `base`, with their heads; elsewhere none. `gate_base` moves up to
    the queued ones there, so these are the ones no queue tests yet."""
    event = os.getenv("GITHUB_EVENT_NAME") or ""
    if event not in ("pull_request", "workflow_dispatch"):
        return {}
    mine = commits(run, head, f"^{base}")
    remote = read_remote(run)
    own = own_heads(run, head, remote, event)
    held = {n: s for n, s in remote.pulls.items() if s in mine and s not in own}
    return {n: held[n] for n in open_pulls(held)}


def gate_base(
    base_ref: str,
    head: str = "HEAD",
    *,
    run: Git = vcs.git,
    announce: bool = False,
    queued_only: bool = False,
) -> str:
    """The commit a base-relative gate compares with: `vcs.merge_base`, moved up to
    the PRs this change stacks on. In a GitHub event, or with `queued_only`, those
    are the queued ones alone. Where they cannot be read or joined the merge base
    stays, which also counts their changes as this change's."""
    base = vcs.merge_base(base_ref, head, run=run, announce=announce)
    event = os.getenv("GITHUB_EVENT_NAME") or ""
    if event not in STACKING_EVENTS:
        return base
    given = run("rev-parse", f"{base_ref}^{{commit}}").strip()
    if given != base and run("log", "-1", "--format=%ce", given).strip() == JOINED:
        return given
    try:
        unqueued = not event and not queued_only
        heads, names = lower_heads(run, base, head, event, unqueued)
        joined = join(run, base, heads)
    except (subprocess.CalledProcessError, ValueError) as error:
        print(f"PRs below this one not read or joined: {error}", file=sys.stderr)
        return base
    if joined != base and announce:
        print(f"comparing with {joined[:12]}: stacked on {names}", file=sys.stderr)
    return joined


@dataclass(frozen=True)
class Pull:
    number: int
    head: str
    branch: str


def unmerged_pulls(api: Callable[[str], str], repository: str) -> list[Pull]:
    """Every open PR, and those closed unmerged among the 100 updated last. `api`
    returns the text of `gh api ARGUMENTS`."""
    prefix = f"repos/{repository}/pulls?per_page=100"
    rows: list[dict[str, Any]] = []
    page = 1
    while len(found := json.loads(api(f"{prefix}&state=open&page={page}"))) == 100:
        rows += found
        page += 1
    closed = json.loads(api(f"{prefix}&state=closed&sort=updated&direction=desc"))
    rows += [*found, *(row for row in closed if not row["merged_at"])]
    return [Pull(r["number"], r["head"]["sha"], r["head"]["ref"]) for r in rows]


def branch_created(api: Callable[[str], str], repository: str, branch: str) -> str:
    """When the branch was first pushed, or nothing where GitHub does not say."""
    query = f"ref=refs/heads/{branch}&activity_type=branch_creation"
    path = f"repos/{repository}/activity?{query}&direction=asc&per_page=1"
    try:
        found = json.loads(api(path))
        return found[0]["timestamp"] if found else ""
    except (subprocess.CalledProcessError, ValueError) as error:
        print(f"first push of {branch} not read: {error}", file=sys.stderr)
        return ""


def foreign_commits(
    run: Git,
    own: Pull,
    pulls: Iterable[Pull],
    tip: str,
    created: Callable[[str], str] = lambda _branch: "",
) -> dict[int, set[str]]:
    """The commits of `own` not on `tip` that belong to another unmerged PR, by that
    PR's number.

    A PR's commits are those on its head's first-parent line. One on both PRs'
    lines, since one branch started from the other, belongs to the PR whose head
    the other contains or, where both moved on, to the one whose branch was
    `created` first (#1568: a lower PR may be opened after the PR above it), or
    without both times to the one with the lower number.
    A PR of the same branch is this one under an earlier number.
    """
    others = [p for p in pulls if p.number != own.number and p.branch != own.branch]
    fetch(run, [own.head, tip, *(pull.head for pull in others)])
    mine = commits(run, own.head, f"^{tip}")
    line = commits(run, "--first-parent", own.head, f"^{tip}")
    found = {}
    for pull in others:
        theirs = commits(run, "--first-parent", pull.head, f"^{tip}") & mine
        below = pull.head in mine and pull.head != own.head
        above = pull.head != own.head and contains(run, pull.head, own.head)
        shared = theirs & line
        if shared and not below and (above or is_older(own, pull, created)):
            theirs -= line
        if theirs:
            found[pull.number] = theirs
    return found


def is_older(own: Pull, other: Pull, created: Callable[[str], str]) -> bool:
    times = created(own.branch), created(other.branch)
    if all(times) and times[0] != times[1]:
        return times[0] < times[1]
    return own.number < other.number


def queued_below(
    run: Git,
    own: Pull,
    pulls: list[Pull],
    remote: Remote,
    created: Callable[[str], str] = lambda _branch: "",
) -> tuple[list[int], set[str]]:
    """The queued PRs that `own` stacks on, and the commits those PRs bring. Raise
    ValueError where it holds another unmerged PR's commits that no queued one
    does: the queue would merge them without that PR."""
    foreign = foreign_commits(run, own, pulls, remote.tip, created)
    if not foreign:
        return [], set()
    ahead = set(remote.groups.values()) - {own.number}
    heads = {p.number: p.head for p in pulls if p.number in ahead}
    brought = commits(run, *heads.values(), f"^{remote.tip}") if heads else set()
    if left := [n for n, theirs in foreign.items() if theirs - brought]:
        raise ValueError(
            f"PR #{own.number} contains commits of {names(left)}, which has not merged "
            "and whose group the merge queue is not testing; queue that PR first "
            "(docs/workflow.md#integration)"
        )
    return sorted(ahead & foreign.keys()), brought


def names(numbers: Iterable[int]) -> str:
    return ", ".join(f"#{number}" for number in sorted(numbers))


def retried(
    read: Callable[[], dict[int, set[str]]],
) -> dict[int, set[str]]:
    """`read`, tried again after a failed call: an unread GitHub fails the group."""
    for wait in (5, 20, 60):
        try:
            return read()
        except (subprocess.CalledProcessError, ValueError) as error:
            print(f"GitHub read failed ({error}); trying again in {wait}s", flush=True)
            time.sleep(wait)
    return read()


def held(run: Git, head: str) -> list[int]:
    """The PRs below the PR that merge group commit `head` merges. Raise SystemExit
    where the group it was built on lacks their commits."""
    group = payload()["merge_group"]
    match = GROUP.fullmatch(group["head_ref"])
    if not match or group["head_sha"] != run("rev-parse", head).strip():
        raise SystemExit("the checkout is not this event's merge group")
    number = int(match[1])
    parent, merged = run("rev-parse", f"{head}^1", f"{head}^2").split()
    repository = os.environ["GITHUB_REPOSITORY"]
    api = partial(vcs.gh, "api")

    def read() -> dict[int, set[str]]:
        # The tip last: a PR that merges between the reads is on it.
        pulls = unmerged_pulls(api, repository)
        own = next(p for p in pulls if p.number == number)
        if own.head != merged:
            raise SystemExit(f"PR #{own.number}'s head moved from {merged}")
        created = partial(branch_created, api, repository)
        return foreign_commits(run, own, pulls, read_remote(run).tip, created)

    foreign = retried(read)
    ahead = commits(run, parent)
    if missing := [n for n, theirs in foreign.items() if theirs - ahead]:
        raise SystemExit(
            f"PR #{number} contains commits of unmerged {names(missing)}, which "
            "this merge group does not merge first: queue it behind that PR, or once "
            "it has merged (docs/workflow.md#integration)"
        )
    return sorted(foreign)


def hold(
    run: Git,
    head: str,
    lower: list[int],
    *,
    sleep: Callable[[float], None] = time.sleep,
    clock: Callable[[], float] = time.monotonic,
) -> None:
    """Wait until the group that `head` was built on, which merges the `lower` PRs,
    is on the protected branch; raise SystemExit once the queue drops it. That
    group never waits for this one, so the two cannot block each other."""
    if not lower:
        return
    parent = run("rev-parse", f"{head}^1").strip()
    print(f"waiting for {names(lower)} to merge first", flush=True)
    deadline = clock() + HOLD_SECONDS
    missed = 0
    while True:
        try:
            remote = read_remote(run)
            fetch(run, [remote.tip])
            ahead = commits(run, "--first-parent", parent, f"^{remote.tip}")
            if not ahead:
                print(f"{names(lower)} merged", flush=True)
                return
            missed = 0 if ahead <= remote.groups.keys() else missed + 1
        except (subprocess.CalledProcessError, ValueError) as error:
            print(f"merge queue not read: {error}", flush=True)
        if missed >= MISSED_READS:
            raise SystemExit(
                f"the queue dropped the group that merges {names(lower)}, so this one "
                "may not merge their commits"
            )
        if clock() >= deadline:
            raise SystemExit(f"{names(lower)} did not merge in time")
        sleep(HOLD_INTERVAL)
