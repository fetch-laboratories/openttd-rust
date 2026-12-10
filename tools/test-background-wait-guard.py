#!/usr/bin/env python3
"""Check the Stop hook that refuses a T3 turn end leaving a background job unheld (#1168)."""

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

GUARD = Path(__file__).with_name("background-wait-guard.py")
SPEC = importlib.util.spec_from_file_location("background_wait_guard", GUARD)
assert SPEC and SPEC.loader
guard = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(guard)


def result(call: str, text: str) -> str:
    block = {"type": "tool_result", "tool_use_id": call, "content": text}
    return json.dumps({"type": "user", "message": {"role": "user", "content": [block]}})


def bash(call: str, background: bool) -> str:
    arguments = {"command": "sleep 600", "run_in_background": background}
    block = {"type": "tool_use", "id": call, "name": "Bash", "input": arguments}
    return json.dumps(
        {"type": "assistant", "message": {"role": "assistant", "content": [block]}}
    )


def started(job: str) -> list[str]:
    text = f"Command running in background with ID: {job}. Output is being written to: /tmp/{job}.output"
    return [bash(f"call-{job}", True), result(f"call-{job}", text)]


def waited(*jobs: str, waiting: bool | None = None) -> str:
    arguments: dict[str, object] = {"taskIds": list(jobs)}
    if waiting is not None:
        arguments["waiting"] = waiting
    block = {
        "type": "tool_use",
        "id": "w",
        "name": "mcp__t3-code__t3_background_wait",
        "input": arguments,
    }
    return json.dumps(
        {"type": "assistant", "message": {"role": "assistant", "content": [block]}}
    )


def notice(job: str, status: str = "completed", queued: bool = True) -> str:
    text = f"<task-notification>\n<task-id>{job}</task-id>\n<status>{status}</status>\n</task-notification>"
    if queued:
        return json.dumps(
            {"type": "queue-operation", "operation": "enqueue", "content": text}
        )
    return json.dumps({"type": "user", "message": {"role": "user", "content": text}})


def stopped(job: str) -> str:
    result = json.dumps({"message": f"Successfully stopped task: {job} (sleep 600)"})
    return json.dumps(
        {
            "type": "user",
            "message": {
                "role": "user",
                "content": [
                    {"type": "tool_result", "tool_use_id": "s", "content": result}
                ],
            },
        }
    )


class UnheldJobsTests(unittest.TestCase):
    def test_a_started_job_with_nothing_after_it_is_unheld(self) -> None:
        self.assertEqual(guard.unheld_jobs([*started("bvcyssvvk")]), ["bvcyssvvk"])

    def test_a_registered_job_is_held(self) -> None:
        self.assertEqual(guard.unheld_jobs([*started("b1"), waited("b1")]), [])

    def test_a_job_ends_with_a_queued_or_delivered_notice(self) -> None:
        self.assertEqual(
            guard.unheld_jobs(
                [
                    *started("b1"),
                    *started("b2"),
                    notice("b1"),
                    notice("b2", "failed", queued=False),
                ]
            ),
            [],
        )

    def test_a_stopped_job_has_ended(self) -> None:
        self.assertEqual(guard.unheld_jobs([*started("b1"), stopped("b1")]), [])

    def test_clearing_the_wait_unholds_its_jobs(self) -> None:
        lines = [
            *started("b1"),
            *started("b2"),
            waited("b1", "b2"),
            waited("b1", waiting=False),
        ]
        self.assertEqual(guard.unheld_jobs(lines), ["b1"])
        self.assertEqual(
            guard.unheld_jobs([*lines, waited(waiting=False)]), ["b1", "b2"]
        )

    def test_only_the_unregistered_job_of_several_is_named(self) -> None:
        self.assertEqual(
            guard.unheld_jobs([*started("b1"), *started("b2"), waited("b2")]), ["b1"]
        )

    def test_a_start_quoted_in_other_output_is_not_a_job(self) -> None:
        quoted = "grep found: Command running in background with ID: bq56bn6iw."
        lines = [bash("c1", False), result("c1", quoted), result("c2", quoted)]
        self.assertEqual(guard.unheld_jobs(lines), [])

    def test_unreadable_lines_are_skipped(self) -> None:
        self.assertEqual(guard.unheld_jobs(["not json", "[]", *started("b1")]), ["b1"])


class HookTests(unittest.TestCase):
    def transcript(self, *lines: str) -> str:
        handle = tempfile.NamedTemporaryFile("w", suffix=".jsonl", delete=False)
        self.addCleanup(os.unlink, handle.name)
        with handle:
            handle.write("\n".join(lines) + "\n")
        return handle.name

    def run_hook(self, payload: dict[str, object], environment: dict[str, str]) -> str:
        env = {
            key: value
            for key, value in os.environ.items()
            if key not in ("CLAUDE_CODE_ENTRYPOINT", "T3CODE_THREAD_ID")
        }
        env.update(environment)
        process = subprocess.run(
            [sys.executable, str(GUARD)],
            input=json.dumps(payload),
            capture_output=True,
            text=True,
            env=env,
            check=True,
        )
        return process.stdout

    def test_a_t3_turn_end_with_an_unheld_job_is_refused_naming_it(self) -> None:
        path = self.transcript(*started("bvcyssvvk"))
        output = json.loads(
            self.run_hook(
                {"transcript_path": path, "stop_hook_active": False},
                {"T3CODE_THREAD_ID": "x"},
            )
        )
        self.assertEqual(output["decision"], "block")
        self.assertIn('{"taskIds": ["bvcyssvvk"]}', output["reason"])
        self.assertIn("select:mcp__t3-code__t3_background_wait", output["reason"])

    def test_the_second_turn_end_in_a_row_goes_through(self) -> None:
        path = self.transcript(*started("b1"))
        self.assertEqual(
            self.run_hook(
                {"transcript_path": path, "stop_hook_active": True},
                {"CLAUDE_CODE_ENTRYPOINT": "t3-code"},
            ),
            "",
        )

    def test_outside_t3_nothing_is_refused(self) -> None:
        path = self.transcript(*started("b1"))
        self.assertEqual(self.run_hook({"transcript_path": path}, {}), "")

    def test_a_held_job_or_a_missing_transcript_is_not_refused(self) -> None:
        held = self.transcript(*started("b1"), waited("b1"))
        self.assertEqual(
            self.run_hook({"transcript_path": held}, {"T3CODE_THREAD_ID": "x"}), ""
        )
        self.assertEqual(
            self.run_hook(
                {"transcript_path": "/nonexistent.jsonl"}, {"T3CODE_THREAD_ID": "x"}
            ),
            "",
        )

    def test_bad_input_lets_the_turn_end(self) -> None:
        with mock.patch.dict(os.environ, {"T3CODE_THREAD_ID": "x"}):
            process = subprocess.run(
                [sys.executable, str(GUARD)],
                input="{",
                capture_output=True,
                text=True,
                check=False,
            )
        self.assertEqual((process.returncode, process.stdout), (0, ""))

    def test_the_project_settings_run_this_hook_at_each_turn_end(self) -> None:
        settings = json.loads(
            (GUARD.parent.parent / ".claude" / "settings.json").read_text()
        )
        commands = [
            hook["command"]
            for entry in settings["hooks"]["Stop"]
            for hook in entry["hooks"]
        ]
        self.assertIn(
            'python3 "$CLAUDE_PROJECT_DIR/tools/background-wait-guard.py"', commands
        )


if __name__ == "__main__":
    unittest.main()
