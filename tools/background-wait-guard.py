#!/usr/bin/env python3
"""Claude Code Stop hook: refuse a T3 turn end that leaves a background job unheld (#1168).

T3 Code stops a delegated child's Claude Code process within a minute of a turn
that ends with no job held by `t3_background_wait`, and the process takes its
background jobs with it. Nothing then wakes the child: its slot sits idle until
someone notices. `.claude/settings.json` runs this file at each turn end. It
reads the session's transcript and, in a T3 session, blocks the turn end once
when a job started with Bash `run_in_background`, or moved to the background when
it passed its time limit or the user asked, has no completion notice, was
not stopped with TaskStop and is not held by `t3_background_wait`. The agent
then registers the job, stops it, or ends the turn again: a second refusal in
a row never comes, so the hook cannot trap an agent.

    python3 tools/background-wait-guard.py < hook-input.json
    python3 tools/background-wait-guard.py --transcript SESSION.jsonl
    python3 tools/background-wait-guard.py --audit [--since DAY] [SESSION.jsonl ...]

The second form prints the unheld job IDs at a session's end. The third lists
each turn end of a T3 child's session that left a job unheld, whether the hook
refused it, and what became of the job: `host-stopped` when its first notice
says killed or stopped and the agent stopped nothing. Its last line counts each
host-stopped job once, and only after a turn end the hook let through. With no files it reads
every Claude Code session of this project's checkouts and worktrees.
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import re
import sys
from collections.abc import Iterable
from dataclasses import dataclass, field

STARTED = re.compile(r"^Command running in background with ID: (\w+)")
NOTICE = re.compile(r"<task-id>(\w+)</task-id>.*?<status>(\w+)</status>", re.S)
STOP_SUCCEEDED = "Successfully stopped task: "
WAIT_TOOL = "t3_background_wait"
CHILD = "[T3 Code: the agent in T3 thread"
SESSIONS = "~/.claude/projects/*openttd-rust*/*.jsonl"


def _mapping(value: object) -> dict[str, object]:
    return value if isinstance(value, dict) else {}


def _content_text(content: object) -> str:
    """A message's or tool result's text, whether a string or a list of text blocks."""
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "\n".join(
            str(_mapping(block).get("text", ""))
            for block in content
            if _mapping(block).get("type") == "text"
        )
    return ""


@dataclass(frozen=True)
class Block:
    """One content block of a user or assistant message."""

    kind: str
    text: str = ""
    call: str = ""
    name: str = ""
    arguments: dict[str, object] = field(default_factory=dict)
    error: bool = False

    @classmethod
    def read(cls, value: object) -> Block:
        block = _mapping(value)
        kind = str(block.get("type", ""))
        if kind == "tool_use":
            return cls(
                kind,
                call=str(block.get("id", "")),
                name=str(block.get("name", "")),
                arguments=_mapping(block.get("input")),
            )
        if kind == "tool_result":
            return cls(
                kind,
                text=_content_text(block.get("content")),
                call=str(block.get("tool_use_id", "")),
                error=block.get("is_error") is True,
            )
        return cls(kind, text=str(block.get("text", "")))


@dataclass(frozen=True)
class Entry:
    """One transcript line, reduced to what the guard reads."""

    kind: str
    moment: str = ""
    text: str = ""
    blocks: tuple[Block, ...] = ()
    stop_reason: str = ""
    message: str = ""
    stop_refused: bool = False
    notification: bool = False
    # The job a Bash result left running in the background.
    background: str = ""

    @classmethod
    def read(cls, line: str) -> Entry:
        try:
            record = _mapping(json.loads(line))
        except ValueError:
            return cls("")
        kind = str(record.get("type", ""))
        moment = str(record.get("timestamp") or "")
        if kind == "queue-operation":
            return cls(kind, moment, text=_content_text(record.get("content")))
        if kind == "attachment":
            attachment = _mapping(record.get("attachment"))
            refused = (
                attachment.get("type") == "hook_blocking_error"
                and attachment.get("hookEvent") == "Stop"
            )
            return cls(kind, moment, stop_refused=refused)
        message = _mapping(record.get("message"))
        content = message.get("content")
        blocks = content if isinstance(content, list) else []
        return cls(
            kind,
            moment,
            text=content if isinstance(content, str) else "",
            blocks=tuple(Block.read(block) for block in blocks),
            stop_reason=str(message.get("stop_reason") or ""),
            message=str(message.get("id", "")),
            notification=_mapping(record.get("origin")).get("kind")
            == "task-notification",
            background=str(
                _mapping(record.get("toolUseResult")).get("backgroundTaskId") or ""
            ),
        )


@dataclass(frozen=True)
class Ending:
    """When a job ended and how: a notice's status, or `stopped by the agent`."""

    moment: str
    status: str


class Jobs:
    """Background jobs a transcript has started, ended and handed to `t3_background_wait`."""

    def __init__(self) -> None:
        self.running: dict[str, None] = {}
        self.ended: dict[str, Ending] = {}
        self.held: set[str] = set()
        self.starts: set[str] = set()
        self.commands: set[str] = set()
        self.stops: dict[str, str] = {}
        self.waits: dict[str, bool] = {}

    def feed(self, entry: Entry) -> None:
        if entry.kind == "queue-operation" or entry.notification:
            self._notices(entry.text, entry.moment)
        for block in entry.blocks:
            if entry.kind == "assistant" and block.kind == "tool_use":
                self._call(block)
            elif entry.kind == "user" and block.kind == "tool_result":
                self._result(block, entry.moment, entry.background)
            elif entry.notification and block.kind == "text":
                self._notices(block.text, entry.moment)

    def _call(self, block: Block) -> None:
        if block.name == "Bash":
            background = block.arguments.get("run_in_background") is True
            (self.starts if background else self.commands).add(block.call)
        elif block.name == "TaskStop":
            task = block.arguments.get("task_id") or block.arguments.get("shell_id")
            self.stops[block.call] = str(task)
        elif block.name.endswith(WAIT_TOOL):
            self.waits[block.call] = block.arguments.get("waiting") is not False

    def _result(self, block: Block, moment: str, background: str) -> None:
        if block.call in self.starts:
            started = STARTED.match(block.text)
            if started and started.group(1) not in self.ended:
                self.running[started.group(1)] = None
        elif block.call in self.commands:
            if background and background not in self.ended:
                self.running[background] = None
        elif block.call in self.stops and not block.error:
            job = self.stops[block.call]
            if STOP_SUCCEEDED + job in block.text:
                self._end(job, Ending(moment, "stopped by the agent"))
        elif block.call in self.waits and not block.error:
            matched = self._matched(block.text)
            if self.waits[block.call]:
                self.held.update(matched)
            else:
                self.held.difference_update(matched)

    @staticmethod
    def _matched(text: str) -> list[str]:
        """The IDs a `t3_background_wait` result confirms it matched."""
        try:
            matched = _mapping(json.loads(text)).get("matched")
        except ValueError:
            return []
        return [str(job) for job in matched] if isinstance(matched, list) else []

    def _notices(self, text: str, moment: str) -> None:
        if not text.lstrip().startswith("<task-notification>"):
            return
        for match in NOTICE.finditer(text):
            self._end(match.group(1), Ending(moment, match.group(2)))

    def _end(self, job: str, ending: Ending) -> None:
        self.ended.setdefault(job, ending)
        self.running.pop(job, None)

    def unheld(self) -> list[str]:
        """Jobs still running and not held, in start order."""
        return [job for job in self.running if job not in self.held]

    def fate(self, job: str) -> str:
        ending = self.ended.get(job)
        if ending is None:
            return "no notice"
        if ending.status in ("killed", "stopped"):
            return f"host-stopped at {ending.moment[11:19]}"
        return f"{ending.status} at {ending.moment[11:19]}"


def unheld_jobs(lines: Iterable[str]) -> list[str]:
    jobs = Jobs()
    for line in lines:
        jobs.feed(Entry.read(line))
    return jobs.unheld()


@dataclass
class TurnEnd:
    """A turn end that left jobs unheld, and whether the hook refused it."""

    moment: str
    jobs: list[str]
    refused: bool = False
    # The assistant message it ended; its later streamed chunks keep it open.
    message: str = ""


@dataclass(frozen=True)
class Row:
    session: str
    moment: str
    job: str
    refused: bool
    fate: str


def audit(path: str, since: str = "") -> list[Row]:
    """Each job a T3 child's turn end left unheld, with the turn end and the job's fate."""
    with open(path, encoding="utf-8", errors="replace") as transcript:
        lines = transcript.read().splitlines()
    if not any(CHILD in line for line in lines[:20]):
        return []
    jobs = Jobs()
    ends: list[TurnEnd] = []
    seen: set[str] = set()
    last: TurnEnd | None = None
    for line in lines:
        entry = Entry.read(line)
        jobs.feed(entry)
        if entry.stop_refused and last is not None:
            last.refused = True
        if entry.kind != "assistant":
            continue
        # A message streams in several entries: only another message ends the
        # turn end's wait for its refusal (#1221).
        if last is not None and entry.message != last.message:
            last = None
        if entry.stop_reason == "end_turn" and entry.message not in seen:
            seen.add(entry.message)
            unheld = jobs.unheld()
            if unheld and entry.moment >= since:
                last = TurnEnd(entry.moment, unheld, message=entry.message)
                ends.append(last)
    session = os.path.basename(path)[:8]
    return [
        Row(session, end.moment[:19], job, end.refused, jobs.fate(job))
        for end in ends
        for job in end.jobs
    ]


def in_t3() -> bool:
    return (
        os.environ.get("CLAUDE_CODE_ENTRYPOINT") == "t3-code"
        or "T3CODE_THREAD_ID" in os.environ
    )


def refusal(jobs: list[str]) -> str:
    listed = ", ".join(f'"{job}"' for job in jobs)
    return (
        f"Background job {listed} is still running and not held by t3_background_wait. "
        "T3 Code stops an unheld job within a minute of your turn end, and nothing wakes you "
        "(docs/team.md#background-jobs). Before ending the turn, load the tool with ToolSearch "
        f'"select:mcp__t3-code__t3_background_wait" and call it with {{"taskIds": [{listed}]}}; '
        "or stop a job you no longer need with TaskStop. "
        "This hook refuses once: ending the turn again goes through."
    )


@dataclass(frozen=True)
class HookInput:
    """The fields of Claude Code's Stop hook input that the guard reads."""

    transcript_path: str
    stop_hook_active: bool

    @classmethod
    def read(cls, value: object) -> HookInput:
        payload = _mapping(value)
        path = payload.get("transcript_path")
        return cls(
            path if isinstance(path, str) else "",
            payload.get("stop_hook_active") is True,
        )


def hook(payload: HookInput) -> dict[str, str] | None:
    if payload.stop_hook_active or not in_t3():
        return None
    if not os.path.isfile(payload.transcript_path):
        return None
    with open(
        payload.transcript_path, encoding="utf-8", errors="replace"
    ) as transcript:
        jobs = unheld_jobs(transcript)
    if not jobs:
        return None
    return {"decision": "block", "reason": refusal(jobs)}


def print_audit(paths: list[str], since: str) -> None:
    ends: set[tuple[str, str]] = set()
    refused: set[tuple[str, str]] = set()
    stopped: set[tuple[str, str]] = set()
    for path in paths or sorted(glob.glob(os.path.expanduser(SESSIONS))):
        for row in audit(path, since):
            state = "refused" if row.refused else "ended"
            print(f"{row.session} {row.moment} {state} {row.job} {row.fate}")
            ends.add((row.session, row.moment))
            if row.refused:
                refused.add((row.session, row.moment))
            elif row.fate.startswith("host-stopped"):
                stopped.add((row.session, row.job))
    print(
        f"{len(ends)} turn ends left a job unheld, {len(refused)} of them refused "
        f"by the hook; the host stopped {len(stopped)} jobs a turn end let through unheld"
    )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--transcript",
        help="print the unheld jobs of this session file instead of acting as a hook",
    )
    mode.add_argument(
        "--audit",
        action="store_true",
        help="list the turn ends of T3 children's sessions that left a job unheld",
    )
    parser.add_argument("--since", default="", help="first day the audit counts")
    parser.add_argument("sessions", nargs="*", help="session files the audit reads")
    args = parser.parse_intermixed_args(argv)
    if args.audit:
        print_audit(args.sessions, args.since)
        return 0
    if args.transcript:
        with open(args.transcript, encoding="utf-8", errors="replace") as transcript:
            for job in unheld_jobs(transcript):
                print(job)
        return 0
    # A broken hook must never stop an agent's turn from ending.
    try:
        decision = hook(HookInput.read(json.load(sys.stdin)))
    except Exception as error:
        print(f"background-wait-guard: {error}", file=sys.stderr)
        return 0
    if decision:
        print(json.dumps(decision))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
