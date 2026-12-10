#!/usr/bin/env python3
"""Claude Code Stop hook: refuse a T3 turn end that leaves a background job unheld (#1168).

T3 Code stops a delegated child's Claude Code process within a minute of a turn
that ends with no job held by `t3_background_wait`, and the process takes its
background jobs with it. Nothing then wakes the child: its slot sits idle until
someone notices. `.claude/settings.json` runs this file at each turn end. It
reads the session's transcript and, in a T3 session, blocks the turn end once
when a job started with Bash `run_in_background` has no completion notice, was
not stopped with TaskStop and is not held by `t3_background_wait`. The agent
then registers the job, stops it, or ends the turn again: a second refusal in
a row never comes, so the hook cannot trap an agent.

    python3 tools/background-wait-guard.py < hook-input.json
    python3 tools/background-wait-guard.py --transcript SESSION.jsonl

The second form prints the unheld job IDs, for checking a past session.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from collections.abc import Iterable

STARTED = re.compile(r"running in background with ID: (\w+)")
NOTICE = re.compile(r"<task-id>(\w+)</task-id>.*?<status>\w+</status>", re.S)
STOPPED = re.compile(r"Successfully stopped task: (\w+)")
WAIT_TOOL = "t3_background_wait"


def _text(content: object) -> str:
    if isinstance(content, str):
        return content
    return json.dumps(content)


class Jobs:
    """Background jobs a transcript has started, ended and handed to `t3_background_wait`."""

    def __init__(self) -> None:
        self.running: dict[str, None] = {}
        self.held: set[str] = set()

    def feed(self, line: str) -> None:
        try:
            record = json.loads(line)
        except ValueError:
            return
        if not isinstance(record, dict):
            return
        kind = record.get("type")
        if kind == "queue-operation":
            self._notices(_text(record.get("content", "")))
            return
        message = record.get("message")
        if kind not in ("user", "assistant") or not isinstance(message, dict):
            return
        content = message.get("content")
        blocks = (
            content
            if isinstance(content, list)
            else [{"type": "text", "text": content}]
        )
        for block in blocks:
            if not isinstance(block, dict):
                continue
            if block.get("type") == "tool_result":
                result = _text(block.get("content"))
                for match in STARTED.finditer(result):
                    self.running[match.group(1)] = None
                for match in STOPPED.finditer(result):
                    self.running.pop(match.group(1), None)
            elif block.get("type") == "text" and kind == "user":
                self._notices(_text(block.get("text", "")))
            elif block.get("type") == "tool_use" and str(
                block.get("name", "")
            ).endswith(WAIT_TOOL):
                arguments = block.get("input") or {}
                ids = [str(task) for task in arguments.get("taskIds") or []]
                if arguments.get("waiting") is False:
                    self.held.difference_update(ids or list(self.held))
                else:
                    self.held.update(ids)

    def _notices(self, text: str) -> None:
        for match in NOTICE.finditer(text):
            self.running.pop(match.group(1), None)

    def unheld(self) -> list[str]:
        """Jobs still running and not held, in start order."""
        return [job for job in self.running if job not in self.held]


def unheld_jobs(lines: Iterable[str]) -> list[str]:
    jobs = Jobs()
    for line in lines:
        jobs.feed(line)
    return jobs.unheld()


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


def hook(payload: dict[str, object]) -> dict[str, str] | None:
    if payload.get("stop_hook_active") or not in_t3():
        return None
    path = payload.get("transcript_path")
    if not isinstance(path, str) or not os.path.isfile(path):
        return None
    with open(path, encoding="utf-8", errors="replace") as transcript:
        jobs = unheld_jobs(transcript)
    if not jobs:
        return None
    return {"decision": "block", "reason": refusal(jobs)}


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--transcript",
        help="print the unheld jobs of this session file instead of acting as a hook",
    )
    args = parser.parse_args(argv)
    if args.transcript:
        with open(args.transcript, encoding="utf-8", errors="replace") as transcript:
            for job in unheld_jobs(transcript):
                print(job)
        return 0
    try:
        payload = json.load(sys.stdin)
        decision = hook(payload if isinstance(payload, dict) else {})
    # A broken hook must never stop an agent's turn from ending.
    except Exception as error:
        print(f"background-wait-guard: {error}", file=sys.stderr)
        return 0
    if decision:
        print(json.dumps(decision))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
