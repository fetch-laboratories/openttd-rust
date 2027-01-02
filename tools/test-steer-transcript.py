#!/usr/bin/env python3
"""Check docs/skills/steer/transcript.py Antigravity session listing and rendering."""

import contextlib
import importlib.util
import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[1] / "docs/skills/steer/transcript.py"
SPEC = importlib.util.spec_from_file_location("steer_transcript", SCRIPT)
assert SPEC and SPEC.loader
TRANSCRIPT = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = TRANSCRIPT
SPEC.loader.exec_module(TRANSCRIPT)


def write_jsonl(path: Path, rows: list[dict[str, object]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("".join(json.dumps(row) + "\n" for row in rows))


class AntigravityTranscriptTests(unittest.TestCase):
    def setUp(self) -> None:
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.claude = self.root / "claude"
        self.codex = self.root / "codex"
        self.antigravity = self.root / "antigravity"
        self.claude.mkdir()
        self.codex.mkdir()
        self.antigravity.mkdir()
        for attr, path in (
            ("CLAUDE", self.claude),
            ("CODEX", self.codex),
            ("ANTIGRAVITY", self.antigravity),
        ):
            self.enterContext(patch.object(TRANSCRIPT, attr, path))

    def make_brain(
        self,
        brain_id: str,
        compact_rows: list[dict[str, object]],
        *,
        full_rows: list[dict[str, object]] | None = None,
        mtime: float | None = None,
    ) -> Path:
        logs = (
            self.antigravity
            / "hash-a/antigravity-acp/brain"
            / brain_id
            / ".system_generated/logs"
        )
        compact = logs / "transcript.jsonl"
        write_jsonl(compact, compact_rows)
        if full_rows is not None:
            write_jsonl(logs / "transcript_full.jsonl", full_rows)
        if mtime is not None:
            os.utime(compact, (mtime, mtime))
        return compact

    def run_cli(self, *argv: str) -> str:
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            TRANSCRIPT.main(list(argv))
        return output.getvalue()

    def test_antigravity_lists_project_sessions_newest_first_with_full_prompt(
        self,
    ) -> None:
        # Older root session without transcript_full.jsonl.
        self.make_brain(
            "11111111-aaaa-bbbb-cccc-000000000001",
            [
                {
                    "type": "USER_INPUT",
                    "created_at": "2027-01-01T10:00:00Z",
                    "content": "<USER_REQUEST>\n/start-development in openttd-rust\n</USER_REQUEST>",
                },
                {
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2027-01-01T10:00:05Z",
                    "content": "Starting session.",
                },
            ],
            mtime=1000.0,
        )
        # Newer delegated session where compact transcript truncated before <user_request>.
        self.make_brain(
            "22222222-aaaa-bbbb-cccc-000000000002",
            [
                {
                    "type": "USER_INPUT",
                    "created_at": "2027-01-02T06:29:02Z",
                    "content": "<USER_REQUEST>\n<t3_code_instructions>\n...truncated...",
                    "truncated_fields": ["content"],
                },
            ],
            full_rows=[
                {
                    "type": "USER_INPUT",
                    "created_at": "2027-01-02T06:29:02Z",
                    "content": (
                        "<USER_REQUEST>\n<t3_code_instructions>rules</t3_code_instructions>\n\n"
                        "<user_request>\nImplement #1791 in openttd-rust\n</user_request>"
                        "<runtime_info>info</runtime_info>\n</USER_REQUEST>"
                    ),
                },
            ],
            mtime=2000.0,
        )
        # Unrelated project session must be omitted.
        self.make_brain(
            "33333333-aaaa-bbbb-cccc-000000000003",
            [
                {
                    "type": "USER_INPUT",
                    "created_at": "2027-01-02T07:00:00Z",
                    "content": "<USER_REQUEST>\nWork on another-repo\n</USER_REQUEST>",
                },
            ],
            mtime=3000.0,
        )

        lines = self.run_cli("--antigravity").splitlines()
        self.assertEqual(len(lines), 2)
        self.assertIn("22222222-aaaa-bbbb-cccc-000000000002", lines[0])
        self.assertIn("2027-01-02T06:29:02", lines[0])
        self.assertIn("Implement #1791 in openttd-rust", lines[0])
        self.assertIn("11111111-aaaa-bbbb-cccc-000000000001", lines[1])
        self.assertIn("/start-development in openttd-rust", lines[1])

    def test_print_antigravity_by_prefix_and_path_with_and_without_tools(self) -> None:
        compact = self.make_brain(
            "abcdef01-1234-5678-9abc-def012345678",
            [
                {
                    "type": "USER_INPUT",
                    "created_at": "2027-01-02T06:29:02Z",
                    "content": (
                        "<USER_REQUEST>\n<t3_code_instructions>rules</t3_code_instructions>\n"
                        "<user_request>\nCheck openttd-rust status\n</user_request>\n</USER_REQUEST>"
                    ),
                },
                {
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2027-01-02T06:29:05Z",
                    "tool_calls": [
                        {"name": "run_command", "args": {"CommandLine": "git status"}}
                    ],
                },
                {
                    "type": "GENERIC",
                    "created_at": "2027-01-02T06:29:06Z",
                    "content": "tool output ignored",
                },
                {
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2027-01-02T06:29:10Z",
                    "content": "Working tree is clean.",
                },
            ],
        )

        plain = self.run_cli("abcdef01")
        self.assertIn("[user 2027-01-02T06:29] Check openttd-rust status", plain)
        self.assertIn("[assistant 2027-01-02T06:29] Working tree is clean.", plain)
        self.assertNotIn("[tool ", plain)
        self.assertNotIn("tool output ignored", plain)

        with_tools = self.run_cli(str(compact), "--tools")
        self.assertIn(
            '[tool 2027-01-02T06:29] run_command: {"CommandLine": "git status"}',
            with_tools,
        )

    def test_explicit_claude_path_named_transcript_jsonl_uses_claude_parser(
        self,
    ) -> None:
        claude_export = self.root / "exported/transcript.jsonl"
        write_jsonl(
            claude_export,
            [
                {
                    "type": "user",
                    "timestamp": "2027-01-02T06:00:00Z",
                    "message": {"content": "Check open PRs"},
                },
                {
                    "type": "assistant",
                    "timestamp": "2027-01-02T06:00:05Z",
                    "message": {
                        "content": [
                            {"type": "text", "text": "Two PRs are open."},
                            {
                                "type": "tool_use",
                                "name": "Bash",
                                "input": {"command": "gh pr list"},
                            },
                        ]
                    },
                },
            ],
        )
        plain = self.run_cli(str(claude_export))
        self.assertIn("[user 2027-01-02T06:00] Check open PRs", plain)
        self.assertIn("[assistant 2027-01-02T06:00] Two PRs are open.", plain)
        self.assertNotIn("[tool ", plain)
        with_tools = self.run_cli(str(claude_export), "--tools")
        self.assertIn(
            '[tool 2027-01-02T06:00] Bash: {"command": "gh pr list"}',
            with_tools,
        )

    def test_find_rejects_missing_or_ambiguous_prefix(self) -> None:
        self.make_brain(
            "deadbeef-0001", [{"type": "USER_INPUT", "content": "openttd-rust"}]
        )
        self.make_brain(
            "deadbeef-0002", [{"type": "USER_INPUT", "content": "openttd-rust"}]
        )
        with self.assertRaises(SystemExit) as ambiguous:
            TRANSCRIPT.find("deadbeef")
        self.assertIn("2 sessions match deadbeef", str(ambiguous.exception))
        with self.assertRaises(SystemExit) as missing:
            TRANSCRIPT.find("cafebabe")
        self.assertIn("0 sessions match cafebabe", str(missing.exception))


if __name__ == "__main__":
    unittest.main()
