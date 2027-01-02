#!/usr/bin/env python3
"""Print the conversation text of this project's Claude Code, Codex and Antigravity sessions.

Usage: transcript.py                     list Claude Code sessions, newest first
       transcript.py --codex             list top-level Codex sessions, newest first
       transcript.py --antigravity       list Antigravity sessions, newest first
       transcript.py <id|path> [--tools] print one session's user and assistant
                                         text; --tools adds a line per tool call

An id may be a unique prefix. A Codex id is the session id that ends a rollout
file name; an Antigravity id is the brain directory UUID. Codex list times are
local; printed timestamps are UTC.
"""

import itertools
import json
import sys
from collections import Counter
from collections.abc import Callable, Generator, Iterable, Sequence
from pathlib import Path
from typing import Any

CLAUDE = Path.home() / ".claude/projects/-home-fetch-projects-openttd-rust"
CODEX = Path.home() / ".codex/sessions"
ANTIGRAVITY = Path.home() / ".t3/userdata/providers/antigravity"
ANTIGRAVITY_GLOB = "*/antigravity-acp/brain/*/.system_generated/logs/transcript.jsonl"
CODEX_PREAMBLE = ("# AGENTS.md", "<environment_context>", "<skill>")
PROJECT_MARKER = "openttd-rust"
ANTIGRAVITY_TYPES = frozenset(
    {
        "USER_INPUT",
        "PLANNER_RESPONSE",
        "GENERIC",
        "SYSTEM_MESSAGE",
        "CHECKPOINT",
        "ERROR_MESSAGE",
    }
)
CODEX_TYPES = frozenset({"session_meta", "response_item", "event_msg", "turn_context"})
Item = tuple[str, str, str]


def records(path: Path) -> Generator[dict[str, Any]]:
    with path.open() as f:
        for line in f:
            try:
                yield json.loads(line)
            except ValueError:
                continue


def tool_line(name: object, args: object) -> str:
    return " ".join(f"{name}: {args}".split())[:200]


def claude_items(path: Path, tools: bool) -> Generator[Item]:
    for d in records(path):
        if d.get("isSidechain") or d.get("type") not in ("user", "assistant"):
            continue
        ts = d.get("timestamp", "")
        c = d["message"].get("content")
        blocks = [{"type": "text", "text": c}] if isinstance(c, str) else c or []
        for b in blocks:
            if b.get("type") == "text":
                yield d["type"], ts, b["text"]
            elif tools and b.get("type") == "tool_use":
                yield "tool", ts, tool_line(b.get("name"), json.dumps(b.get("input")))


def codex_items(path: Path, tools: bool) -> Generator[Item]:
    for d in records(path):
        p = d.get("payload") or {}
        if d.get("type") != "response_item":
            continue
        ts = d.get("timestamp", "")
        if p.get("type") == "message" and p.get("role") in ("user", "assistant"):
            parts = p.get("content") or []
            t = "\n".join(c.get("text", "") for c in parts if isinstance(c, dict))
            if p["role"] == "user" and t.startswith(CODEX_PREAMBLE):
                continue
            yield p["role"], ts, t
        elif tools and p.get("type") in ("function_call", "custom_tool_call"):
            args = p.get("arguments") or p.get("input") or ""
            yield "tool", ts, tool_line(p.get("name"), args)


def antigravity_source(path: Path) -> Path:
    """Prefer sibling transcript_full.jsonl when present so truncated prompts recover."""
    if path.name == "transcript.jsonl":
        full = path.with_name("transcript_full.jsonl")
        if full.is_file():
            return full
    return path


def antigravity_user_text(content: str) -> str:
    """Strip T3/Antigravity wrapper tags around the user prompt."""
    if "<user_request>" in content:
        inner = content.split("<user_request>", 1)[1]
        return inner.split("</user_request>", 1)[0].strip()
    if content.startswith("<USER_REQUEST>"):
        inner = content.removeprefix("<USER_REQUEST>")
        inner = inner.split("</USER_REQUEST>", 1)[0]
        if "</t3_code_instructions>" in inner:
            inner = inner.split("</t3_code_instructions>", 1)[1]
        return inner.split("<runtime_info>", 1)[0].strip()
    return content.strip()


def antigravity_items(path: Path, tools: bool) -> Generator[Item]:
    for d in records(antigravity_source(path)):
        ts = d.get("created_at", "")
        kind = d.get("type")
        if kind == "USER_INPUT":
            text = antigravity_user_text(d.get("content") or "")
            if text:
                yield "user", ts, text
        elif kind == "PLANNER_RESPONSE":
            if text := d.get("content"):
                yield "assistant", ts, text
            if tools:
                for call in d.get("tool_calls") or []:
                    if isinstance(call, dict):
                        yield (
                            "tool",
                            ts,
                            tool_line(call.get("name"), json.dumps(call.get("args"))),
                        )


def antigravity_is_project(path: Path) -> bool:
    source = antigravity_source(path)
    with source.open(errors="replace") as f:
        if PROJECT_MARKER in f.read(65536):
            return True
        return PROJECT_MARKER in f.read()


def antigravity_created_at(path: Path) -> str:
    with path.open() as f:
        for line in f:
            try:
                return str(json.loads(line).get("created_at", ""))
            except ValueError:
                continue
    return ""


def first_prompt(items: Iterable[Item]) -> str:
    try:
        for role, _, t in itertools.islice(items, 200):
            if (
                role == "user"
                and not t.startswith("<")
                and "task-notification" not in t
            ):
                return t.replace("\n", " ")[:160]
    finally:
        if hasattr(items, "close"):
            items.close()
    return ""


def codex_sessions() -> None:
    top: list[tuple[Path, str]] = []
    agents: Counter[str | None] = Counter()
    for p in CODEX.glob("*/*/*/rollout-*.jsonl"):
        with p.open() as f:
            try:
                meta = json.loads(f.readline()).get("payload") or {}
            except ValueError:
                continue
        if PROJECT_MARKER not in meta.get("cwd", ""):
            continue
        source = meta.get("source")
        if isinstance(source, dict) and "subagent" in source:
            spawn = source["subagent"].get("thread_spawn") or {}
            agents[spawn.get("parent_thread_id")] += 1
        else:
            top.append((p, meta.get("id", "")))
    for p, sid in sorted(top, key=lambda s: s[0].name, reverse=True):
        size = p.stat().st_size // 1024
        prompt = first_prompt(codex_items(p, False))
        print(sid, p.name[8:27], size, "KB", f"+{agents[sid]} agents |", prompt)


def antigravity_sessions() -> None:
    paths = sorted(
        ANTIGRAVITY.glob(ANTIGRAVITY_GLOB),
        key=lambda p: p.stat().st_mtime,
        reverse=True,
    )
    for p in paths:
        if not antigravity_is_project(p):
            continue
        sid = p.parents[2].name
        ts = antigravity_created_at(p)[:19]
        size = p.stat().st_size // 1024
        prompt = first_prompt(antigravity_items(p, False))
        print(sid, ts, size, "KB |", prompt)


def find(arg: str) -> Path:
    a = Path(arg)
    if a.exists():
        return a
    matches = list(CLAUDE.glob(f"{arg}*.jsonl"))
    matches += CODEX.glob(f"*/*/*/rollout-*-{arg}*.jsonl")
    matches += ANTIGRAVITY.glob(
        f"*/antigravity-acp/brain/{arg}*/.system_generated/logs/transcript.jsonl"
    )
    if len(matches) != 1:
        sys.exit(f"{len(matches)} sessions match {arg}")
    return matches[0]


def items_for(path: Path) -> Callable[[Path, bool], Generator[Item]]:
    stream = records(path)
    try:
        for record in itertools.islice(stream, 10):
            kind = record.get("type")
            if kind in ANTIGRAVITY_TYPES or "step_index" in record:
                return antigravity_items
            if kind in CODEX_TYPES:
                return codex_items
            if kind in ("user", "assistant") and isinstance(
                record.get("message"), dict
            ):
                return claude_items
    finally:
        stream.close()
    if path.name.startswith("rollout-"):
        return codex_items
    return claude_items


def main(argv: Sequence[str] | None = None) -> None:
    argv = sys.argv[1:] if argv is None else list(argv)
    tools = "--tools" in argv
    args = [a for a in argv if a != "--tools"]
    if not args:
        for p in sorted(
            CLAUDE.glob("*.jsonl"), key=lambda p: p.stat().st_mtime, reverse=True
        ):
            print(
                p.stem,
                p.stat().st_size // 1024,
                "KB |",
                first_prompt(claude_items(p, False)),
            )
    elif args[0] == "--codex":
        codex_sessions()
    elif args[0] == "--antigravity":
        antigravity_sessions()
    else:
        p = find(args[0])
        for role, ts, t in items_for(p)(p, tools):
            print(
                f"  [tool {ts[:16]}] {t}"
                if role == "tool"
                else f"[{role} {ts[:16]}] {t}\n"
            )


if __name__ == "__main__":
    main()
