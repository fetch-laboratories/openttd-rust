#!/usr/bin/env python3
"""Print the Codex account's used share of each usage window, for root to read
before it dispatches an implementer (docs/root-workflow.md, Integration).

It asks `codex app-server` over stdio with the documented
`account/rateLimits/read` request. It prints no account id, plan or credit field.
Exit 0 with a reading, 3 when the account reports its limit reached or ordinary
usage not allowed, and 1 when no reading came.
"""

from __future__ import annotations

import contextlib
import json
import queue
import signal
import subprocess
import sys
import threading
import time
from datetime import datetime, timezone
from types import FrameType
from typing import IO, TypedDict, cast

COMMAND = ("codex", "app-server")
TIMEOUT = 20
REQUEST = 2
LIMITED = 3


class Window(TypedDict, total=False):
    """A usage window as the app server describes it; only usedPercent is
    always present."""

    usedPercent: int
    windowDurationMins: int | None
    resetsAt: int | None


class Snapshot(TypedDict, total=False):
    """The fields of the answer's rateLimits snapshot that are printed."""

    primary: Window | None
    secondary: Window | None
    rateLimitReachedType: str | None


class Answer(TypedDict, total=False):
    """The fields of account/rateLimits/read's result that are printed; the
    account, plan and credit fields are left out on purpose."""

    rateLimits: Snapshot
    ordinaryUsageAllowed: bool | None


def lines_of(stream: IO[str], into: queue.Queue[str | None]) -> None:
    for line in stream:
        into.put(line)
    into.put(None)


def read_limits(command: tuple[str, ...], timeout: float) -> Answer:
    """The app server's answer to account/rateLimits/read, or raise ValueError.
    Whatever ends the read once the server has started, SIGTERM included, ends
    the server."""
    process: subprocess.Popen[str] | None = None
    reader: threading.Thread | None = None
    try:
        try:
            process = subprocess.Popen(
                command,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                text=True,
            )
        except OSError as error:
            raise ValueError(f"cannot start {' '.join(command)}: {error}") from error
        assert process.stdin and process.stdout
        lines: queue.Queue[str | None] = queue.Queue()
        reader = threading.Thread(
            target=lines_of, args=(process.stdout, lines), daemon=True
        )
        reader.start()
        info = {"name": "openttd-rust-review-allowance", "version": "1"}
        for message in (
            {"id": 1, "method": "initialize", "params": {"clientInfo": info}},
            {"method": "initialized"},
            {"id": REQUEST, "method": "account/rateLimits/read"},
        ):
            process.stdin.write(json.dumps(message) + "\n")
        process.stdin.flush()
        deadline = time.monotonic() + timeout
        while (left := deadline - time.monotonic()) > 0:
            try:
                line = lines.get(timeout=left)
            except queue.Empty:
                break
            if line is None:
                raise ValueError("the app server ended without an answer")
            try:
                message = json.loads(line)
            except json.JSONDecodeError:
                continue
            if isinstance(message, dict) and message.get("id") == REQUEST:
                return answer_of(cast(Reply, message))
        raise ValueError(f"no answer from the app server within {timeout} seconds")
    except BrokenPipeError as error:
        raise ValueError("the app server closed its input") from error
    finally:
        if process is not None:
            end(process, reader)


def answer_of(message: Reply) -> Answer:
    """The result of the reply, or raise naming only the error's code: an
    error's message and data may carry account fields."""
    if "error" in message:
        error = message["error"]
        code = error.get("code") if isinstance(error, dict) else None
        named = f" with code {code}" if isinstance(code, int) else ""
        raise ValueError(f"the app server refused the request{named}")
    result = message.get("result")
    return cast(Answer, result) if isinstance(result, dict) else Answer()


def end(process: subprocess.Popen[str], reader: threading.Thread | None) -> None:
    """Kill the app server; its output then ends, so the reader stops and the
    pipes close."""
    process.kill()
    process.wait()
    # A signal can arrive before the reader started.
    if reader is not None and reader.ident is not None:
        reader.join(timeout=5)
    with contextlib.suppress(OSError):
        if process.stdin:
            process.stdin.close()
    if process.stdout:
        process.stdout.close()


class Reply(TypedDict, total=False):
    """A JSON-RPC reply from the app server, with the fields read here."""

    id: int
    result: object
    error: object


def length(minutes: object) -> str:
    if not isinstance(minutes, int) or minutes <= 0:
        return "length not reported"
    for unit, size in (("day", 1440), ("hour", 60)):
        if minutes % size == 0:
            return f"{minutes // size}-{unit} window"
    return f"{minutes}-minute window"


def reset(at: object) -> str:
    if not isinstance(at, int):
        return "reset not reported"
    try:
        moment = datetime.fromtimestamp(at, timezone.utc)
    except (OverflowError, OSError, ValueError):
        return "reset not reported"
    return f"resets {moment:%Y-%m-%d %H:%M} UTC"


def report(answer: Answer) -> tuple[list[str], int]:
    """The lines to print and the exit status. Permission comes from
    ordinaryUsageAllowed alone, never from a percentage or a reset time."""
    limits = answer.get("rateLimits")
    if not isinstance(limits, dict):
        return ["the app server's answer has no rateLimits"], 1
    lines = []
    for name in ("primary", "secondary"):
        window = limits.get(name)
        if isinstance(window, dict):
            used = window.get("usedPercent")
            lines.append(
                f"{name}: {used}% used, {length(window.get('windowDurationMins'))}, "
                f"{reset(window.get('resetsAt'))}"
            )
    reached = limits.get("rateLimitReachedType")
    if reached:
        lines.append(f"limit reached: {reached}")
    allowed = answer.get("ordinaryUsageAllowed")
    words = {True: "yes", False: "no"}.get(allowed, "not reported")
    lines.append(f"ordinary usage allowed: {words}")
    return lines, LIMITED if allowed is False or reached else 0


def stop(signum: int, _frame: FrameType | None) -> None:
    """End on SIGTERM through read_limits' cleanup, which ends the app server."""
    raise SystemExit(128 + signum)


def main() -> int:
    signal.signal(signal.SIGTERM, stop)
    try:
        answer = read_limits(COMMAND, TIMEOUT)
    except ValueError as error:
        print(f"review-allowance: {error}", file=sys.stderr)
        return 1
    lines, status = report(answer)
    if status == 1:
        print(f"review-allowance: {lines[0]}", file=sys.stderr)
        return 1
    print("\n".join(lines))
    return status


if __name__ == "__main__":
    raise SystemExit(main())
