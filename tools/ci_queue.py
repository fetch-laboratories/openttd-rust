"""Pure merge-queue queries, types, exceptions and formatting helpers for ci.py."""

from __future__ import annotations

from dataclasses import dataclass
from typing import NotRequired, TypedDict

QUEUE_STATE = """
query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      state
      mergeCommit { oid }
      mergeQueueEntry { state position headCommit { oid } }
      autoMergeRequest { enabledAt }
      mergeable
    }
  }
}
"""

# The queue of a branch, whatever PR is asking. The queue may hold more entries
# than the page asked for, so totalCount and not the page says whether it
# is empty.
BASE_QUEUE = """
query($owner: String!, $name: String!, $branch: String!) {
  repository(owner: $owner, name: $name) {
    mergeQueue(branch: $branch) {
      entries(first: 50) {
        totalCount
        nodes { state position pullRequest { number } }
      }
    }
  }
}
"""


class Commit(TypedDict):
    oid: str


class QueueEntry(TypedDict):
    state: str
    position: int
    # The merge group built for it, which QUEUE_STATE alone asks for.
    headCommit: NotRequired[Commit | None]


class QueueMember(QueueEntry):
    """A queued PR as BASE_QUEUE names it."""

    number: int


@dataclass(frozen=True)
class BranchQueue:
    """A branch's merge queue: the first entries and how many it holds in all."""

    entries: tuple[QueueMember, ...]
    total: int


class QueueUnread(Exception):
    """The merge queue could not be read, which is not an empty queue."""


class QueueState(TypedDict):
    """The fields of QUEUE_STATE's pull request that queue_wait reads."""

    state: str
    mergeCommit: Commit | None
    mergeQueueEntry: QueueEntry | None
    autoMergeRequest: dict[str, str] | None
    # MERGEABLE, CONFLICTING, or UNKNOWN while GitHub computes it.
    mergeable: NotRequired[str]


class QueueConflict(ValueError):
    """A PR conflicts with its base or a PR queued ahead of it: GitHub will not
    merge it, and a queue-wait would run to its timeout."""


class QueueRun(TypedDict):
    """The fields of a merge-group workflow run that removal reports."""

    id: int
    head_branch: str
    head_sha: str
    created_at: str
    status: str
    conclusion: str | None
    html_url: str
    run_attempt: NotRequired[int]


class QueueRemoved(Exception):
    """The PR left the merge queue without merging; `run_id` names its last
    merge-group run, if any, for the log summary."""

    def __init__(self, message: str, repository: str, run_id: int | None) -> None:
        super().__init__(message)
        self.repository = repository
        self.run_id = run_id


def entry_text(entry: QueueEntry) -> str:
    """A queue entry as `queued at position 2` or `queued awaiting_checks at ...`."""
    state = entry["state"].lower()
    words = "queued" if state == "queued" else f"queued {state}"
    return f"{words} at position {entry['position']}"


def queue_position(pull: QueueState) -> str | None:
    """The PR's place in the queue, or None once it reads as out of the queue."""
    if pull["state"] != "OPEN":
        return None
    if entry := pull["mergeQueueEntry"]:
        return entry_text(entry)
    return "awaiting entry to the merge queue" if pull["autoMergeRequest"] else None


def conflicting(pull: QueueState) -> bool:
    """An open PR armed for auto-merge, out of the queue, that conflicts."""
    return bool(
        pull["state"] == "OPEN"
        and not pull["mergeQueueEntry"]
        and pull["autoMergeRequest"]
        and pull.get("mergeable") == "CONFLICTING"
    )


def unmergeable(pull: QueueState) -> bool:
    """A queued PR that GitHub cannot merge behind those ahead of it, so it built
    no merge group. One whose group failed also reads UNMERGEABLE for a moment
    before GitHub removes it, but has the group's commit."""
    entry = pull["mergeQueueEntry"]
    return bool(
        pull["state"] == "OPEN"
        and entry
        and entry["state"] == "UNMERGEABLE"
        and not entry.get("headCommit")
    )
