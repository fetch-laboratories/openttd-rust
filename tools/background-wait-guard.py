#!/usr/bin/env python3
"""Stop hook for Claude Code and Antigravity: refuse a T3 turn end that leaves a background job unheld (#1168, #1800).

T3 Code stops a delegated child's process (or wakes its parent early) when a
turn ends with a running background job not held by `t3_background_wait`.
`.claude/settings.json` (Claude Code) and `.agents/hooks.json` (Antigravity)
run this file at each turn end. It reads the session's transcript and, in a T3
session, refuses the turn end once when a non-daemon background job has no
completion notice, was not stopped (`TaskStop` / `manage_task(kill)`) and is
not held by `t3_background_wait`. The agent then registers the job, stops it,
or ends the turn again: a second refusal in a row never comes, so the hook
cannot trap an agent.

    python3 tools/background-wait-guard.py < hook-input.json
    python3 tools/background-wait-guard.py --transcript SESSION.jsonl
    python3 tools/background-wait-guard.py --audit [--antigravity] [--since DAY] [SESSION.jsonl ...]

The second form prints the unheld job IDs at a session's end (Claude Code or
Antigravity). The third lists each turn end of a T3 child's session that left a
job unheld, whether the hook refused it, and what became of the job. With
`--antigravity` and no files it reads every Antigravity session under
`~/.t3/userdata/providers/antigravity/`.
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import re
import sys
from collections import deque
from collections.abc import Iterable
from dataclasses import dataclass, field

STARTED = re.compile(r"^Command running in background with ID: (\w+)")
NOTICE = re.compile(r"<task-id>(\w+)</task-id>.*?<status>(\w+)</status>", re.S)
STOP_SUCCEEDED = "Successfully stopped task: "
WAIT_TOOL = "t3_background_wait"
CHILD = "[T3 Code: the agent in T3 thread"
SESSIONS = "~/.claude/projects/*openttd-rust*/*.jsonl"
AGY_SESSIONS = (
    "~/.t3/userdata/providers/antigravity/*/antigravity-acp/brain/*/"
    ".system_generated/logs/transcript_full.jsonl"
)
AGY_TYPES = frozenset(
    {
        "USER_INPUT",
        "PLANNER_RESPONSE",
        "GENERIC",
        "SYSTEM_MESSAGE",
        "CHECKPOINT",
        "ERROR_MESSAGE",
    }
)
AGY_STARTED = re.compile(
    r"\A(?:Created At: [^\n]+\n)?Tool is running as a background task with task id: "
    r"([0-9a-fA-F-]+/task-\d+|\S+)"
)
AGY_NOTICE = re.compile(
    r'Task id "([0-9a-fA-F-]+/task-\d+|[^"\s]+)" '
    r"(finished|was canceled|was cancelled|failed|exited|completed|terminated|stopped)"
)
AGY_ALL_STOPPED = "All your subagents and background tasks have been stopped"
AGY_CANCEL = re.compile(
    r'Task "([0-9a-fA-F-]+/task-\d+|[^"\s]+)" (?:cancelled|canceled|is not running)'
)
AGY_STATUS = re.compile(r"Task: ([0-9a-fA-F-]+/task-\d+|\S+)\nStatus: (\w+)")
AGY_REFUSAL_MARKER = "is still running and not held by t3_background_wait."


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


def _parse_agy_arg(value: object) -> object:
    """Decode an Antigravity tool arg: dict/bool/str in transcript_full.jsonl,
    or JSON-encoded string in compact transcript.jsonl."""
    if isinstance(value, str):
        try:
            return json.loads(value)
        except ValueError:
            return value
    return value


def _agy_call_info(call: dict[str, object]) -> tuple[str, bool, bool]:
    """`(kind, is_daemon, waiting)` for one Antigravity `PLANNER_RESPONSE` tool call."""
    name = str(call.get("name") or "")
    args = _mapping(call.get("args"))
    if name == "run_command":
        return "run_command", _parse_agy_arg(args.get("IsDaemon")) is True, True
    if name == "mcp_t3-code_tool_call":
        target = _parse_agy_arg(args.get("name"))
        if target == WAIT_TOOL:
            inner = _mapping(_parse_agy_arg(args.get("arguments")))
            return WAIT_TOOL, False, inner.get("waiting") is not False
        return str(target or name), False, True
    if name.endswith(WAIT_TOOL):
        return WAIT_TOOL, False, _parse_agy_arg(args.get("waiting")) is not False
    return name, False, True


class AntigravityJobs:
    """Background jobs an Antigravity transcript has started, ended and held."""

    def __init__(self) -> None:
        self.running: dict[str, None] = {}
        self.ended: dict[str, Ending] = {}
        self.held: set[str] = set()
        self.pending_by_step: dict[int, tuple[str, bool, bool]] = {}
        self.pending_queue: deque[tuple[str, bool, bool]] = deque()

    def feed_record(self, record: dict[str, object]) -> None:
        kind = str(record.get("type") or "")
        moment = str(record.get("created_at") or "")
        content = record.get("content")
        text = content if isinstance(content, str) else ""
        if kind == "PLANNER_RESPONSE":
            self._planner(record)
        elif kind == "SYSTEM_MESSAGE":
            self._system(text, moment)
        elif kind == "GENERIC":
            self._generic(record, text, moment)

    def _planner(self, record: dict[str, object]) -> None:
        calls = record.get("tool_calls")
        if not isinstance(calls, list):
            return
        step_index = record.get("step_index")
        has_step = isinstance(step_index, int) and not isinstance(step_index, bool)
        for offset, raw in enumerate(calls, start=1):
            info = _agy_call_info(_mapping(raw))
            if has_step:
                self.pending_by_step[step_index + offset] = info
            else:
                self.pending_queue.append(info)

    def _pop_call(self, record: dict[str, object]) -> tuple[str, bool, bool] | None:
        step_index = record.get("step_index")
        if isinstance(step_index, int) and not isinstance(step_index, bool):
            if step_index in self.pending_by_step:
                return self.pending_by_step.pop(step_index)
        return self.pending_queue.popleft() if self.pending_queue else None

    def _system(self, text: str, moment: str) -> None:
        if AGY_ALL_STOPPED in text:
            for job in list(self.running):
                self._end(job, Ending(moment, "stopped"))
        for match in AGY_NOTICE.finditer(text):
            status = "stopped" if "cancel" in match.group(2) else match.group(2)
            self._end(match.group(1), Ending(moment, status))

    def _generic(self, record: dict[str, object], text: str, moment: str) -> None:
        call_info = self._pop_call(record)
        if record.get("status") == "ERROR" or record.get("error"):
            return
        kind = call_info[0] if call_info else ""
        is_daemon = call_info[1] if call_info else False
        waiting = call_info[2] if call_info else True
        started = AGY_STARTED.match(text)
        if started:
            if not is_daemon and kind in ("", "run_command"):
                job = started.group(1)
                if job not in self.ended:
                    self.running[job] = None
            return
        if kind in ("", "manage_task"):
            for match in AGY_CANCEL.finditer(text):
                self._end(match.group(1), Ending(moment, "stopped by the agent"))
            status = AGY_STATUS.search(text)
            if status and status.group(2) != "RUNNING":
                self._end(status.group(1), Ending(moment, status.group(2).lower()))
        if kind == WAIT_TOOL:
            matched = self._matched(text)
            if waiting:
                self.held.update(matched)
            else:
                self.held.difference_update(matched)

    @staticmethod
    def _matched(text: str) -> list[str]:
        start = text.find("{")
        if start < 0:
            return []
        try:
            matched = _mapping(json.loads(text[start:])).get("matched")
        except ValueError:
            return []
        return [str(job) for job in matched] if isinstance(matched, list) else []

    def _end(self, job: str, ending: Ending) -> None:
        self.ended.setdefault(job, ending)
        self.running.pop(job, None)

    def unheld(self) -> list[str]:
        return [job for job in self.running if job not in self.held]

    def fate(self, job: str) -> str:
        ending = self.ended.get(job)
        if ending is None:
            return "no notice"
        if ending.status in ("killed", "stopped"):
            return f"host-stopped at {ending.moment[11:19]}"
        return f"{ending.status} at {ending.moment[11:19]}"


def _is_antigravity_transcript(lines: list[str]) -> bool:
    for line in lines[:20]:
        try:
            record = _mapping(json.loads(line))
        except ValueError:
            continue
        if record.get("type") in AGY_TYPES:
            return True
    return False


def unheld_jobs(lines: Iterable[str]) -> list[str]:
    buffered = list(lines)
    if _is_antigravity_transcript(buffered):
        agy = AntigravityJobs()
        for line in buffered:
            try:
                record = _mapping(json.loads(line))
            except ValueError:
                continue
            if record:
                agy.feed_record(record)
        return agy.unheld()
    jobs = Jobs()
    for line in buffered:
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


def _is_antigravity_child(path: str, lines: list[str]) -> bool:
    if any(CHILD in line for line in lines[:20]):
        return True
    sibling = os.path.join(os.path.dirname(path), "transcript_full.jsonl")
    if os.path.basename(path) != "transcript_full.jsonl" and os.path.isfile(sibling):
        with open(sibling, encoding="utf-8", errors="replace") as full:
            return any(CHILD in full.readline() for _ in range(20))
    return False


def _audit_antigravity(path: str, lines: list[str], since: str) -> list[Row]:
    if not _is_antigravity_child(path, lines):
        return []
    jobs = AntigravityJobs()
    ends: list[TurnEnd] = []
    last: TurnEnd | None = None
    for line in lines:
        try:
            record = _mapping(json.loads(line))
        except ValueError:
            continue
        if not record:
            continue
        jobs.feed_record(record)
        kind = str(record.get("type") or "")
        content = record.get("content")
        if (
            kind == "SYSTEM_MESSAGE"
            and isinstance(content, str)
            and AGY_REFUSAL_MARKER in content
            and last is not None
        ):
            last.refused = True
        elif kind == "PLANNER_RESPONSE":
            last = None
            calls = record.get("tool_calls")
            if not calls:
                moment = str(record.get("created_at") or "")
                unheld = jobs.unheld()
                if unheld and moment >= since:
                    last = TurnEnd(moment, unheld)
                    ends.append(last)
    session = (
        os.path.basename(os.path.dirname(os.path.dirname(os.path.dirname(path))))[:8]
        or os.path.basename(path)[:8]
    )
    return [
        Row(session, end.moment[:19], job, end.refused, jobs.fate(job))
        for end in ends
        for job in end.jobs
    ]


def audit(path: str, since: str = "") -> list[Row]:
    """Each job a T3 child's turn end left unheld, with the turn end and the job's fate."""
    with open(path, encoding="utf-8", errors="replace") as transcript:
        lines = transcript.read().splitlines()
    if _is_antigravity_transcript(lines):
        return _audit_antigravity(path, lines, since)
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


def agy_refusal(jobs: list[str]) -> str:
    listed = ", ".join(f'"{job}"' for job in jobs)
    return (
        f"Background job {listed} is still running and not held by t3_background_wait. "
        "T3 Code stops an unheld job or wakes your parent early when your turn ends "
        "(docs/team.md#background-jobs). Before ending the turn, call "
        '`mcp_t3-code_tool_call` with `name: "t3_background_wait"` and '
        f'`arguments: {{"taskIds": [{listed}]}}`; or stop a job you no longer need '
        f'with `manage_task(Action="kill", TaskId=...)`. '
        "This hook refuses once: ending the turn again goes through."
    )


@dataclass(frozen=True)
class HookInput:
    """The fields of a Claude Code or Antigravity Stop hook input."""

    transcript_path: str
    stop_hook_active: bool
    antigravity: bool = False
    fully_idle: bool = False
    termination_reason: str = ""

    @classmethod
    def read(cls, value: object) -> HookInput:
        payload = _mapping(value)
        is_agy = (
            payload.get("hookEventName") == "Stop"
            or "transcriptPath" in payload
            or "continuationActive" in payload
        )
        if is_agy:
            path = payload.get("transcriptPath")
            reason = payload.get("terminationReason")
            return cls(
                path if isinstance(path, str) else "",
                payload.get("continuationActive") is True,
                antigravity=True,
                fully_idle=payload.get("fullyIdle") is True,
                termination_reason=reason if isinstance(reason, str) else "",
            )
        path = payload.get("transcript_path")
        return cls(
            path if isinstance(path, str) else "",
            payload.get("stop_hook_active") is True,
        )


def _hook_antigravity(payload: HookInput) -> dict[str, str]:
    allow = {"decision": "allow"}
    skip = (
        payload.stop_hook_active
        or payload.fully_idle
        or not in_t3()
        or bool(
            payload.termination_reason and payload.termination_reason != "NO_TOOL_CALL"
        )
        or not os.path.isfile(payload.transcript_path)
    )
    if skip:
        return allow
    with open(
        payload.transcript_path, encoding="utf-8", errors="replace"
    ) as transcript:
        jobs = unheld_jobs(transcript)
    return {"decision": "continue", "reason": agy_refusal(jobs)} if jobs else allow


def hook(payload: HookInput) -> dict[str, str] | None:
    if payload.antigravity:
        return _hook_antigravity(payload)
    if (
        payload.stop_hook_active
        or not in_t3()
        or not os.path.isfile(payload.transcript_path)
    ):
        return None
    with open(
        payload.transcript_path, encoding="utf-8", errors="replace"
    ) as transcript:
        jobs = unheld_jobs(transcript)
    return {"decision": "block", "reason": refusal(jobs)} if jobs else None


def print_audit(paths: list[str], since: str, antigravity: bool = False) -> None:
    ends: set[tuple[str, str]] = set()
    refused: set[tuple[str, str]] = set()
    stopped: set[tuple[str, str]] = set()
    pattern = AGY_SESSIONS if antigravity else SESSIONS
    for path in paths or sorted(glob.glob(os.path.expanduser(pattern))):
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
    parser.add_argument(
        "--antigravity",
        action="store_true",
        help="scan Antigravity session transcripts in --audit mode",
    )
    parser.add_argument("--since", default="", help="first day the audit counts")
    parser.add_argument("sessions", nargs="*", help="session files the audit reads")
    args = parser.parse_intermixed_args(argv)
    if args.audit:
        print_audit(args.sessions, args.since, antigravity=args.antigravity)
        return 0
    if args.transcript:
        with open(args.transcript, encoding="utf-8", errors="replace") as transcript:
            for job in unheld_jobs(transcript):
                print(job)
        return 0
    # A broken hook must never stop an agent's turn from ending.
    antigravity = False
    try:
        raw = json.load(sys.stdin)
        payload = HookInput.read(raw)
        antigravity = payload.antigravity
        decision = hook(payload)
    except Exception as error:
        print(f"background-wait-guard: {error}", file=sys.stderr)
        if antigravity:
            print(json.dumps({"decision": "allow"}))
        return 0
    if decision:
        print(json.dumps(decision))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
