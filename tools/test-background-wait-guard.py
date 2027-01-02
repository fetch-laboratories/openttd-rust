#!/usr/bin/env python3
"""Check the Stop hook that refuses a T3 turn end leaving a background job unheld (#1168)."""

import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

GUARD = Path(__file__).with_name("background-wait-guard.py")
SETTINGS = GUARD.parent.parent / ".claude" / "settings.json"
AGY_HOOKS = GUARD.parent.parent / ".agents" / "hooks.json"
SPEC = importlib.util.spec_from_file_location("background_wait_guard", GUARD)
assert SPEC and SPEC.loader
guard = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = guard
SPEC.loader.exec_module(guard)

CLEAN = {
    key: value
    for key, value in os.environ.items()
    if key not in ("CLAUDE_CODE_ENTRYPOINT", "T3CODE_THREAD_ID")
}
T3 = {"T3CODE_THREAD_ID": "x"}


def line(
    kind: str, content: object, moment: str = "", origin: str = "", **message: object
) -> str:
    record: dict[str, object] = {"type": kind}
    if moment:
        record["timestamp"] = moment
    if origin:
        record["origin"] = {"kind": origin}
    if kind == "queue-operation":
        record["operation"] = "enqueue"
        record["content"] = content
    else:
        record["message"] = {"role": kind, "content": content, **message}
    return json.dumps(record)


def call(ident: str, name: str, arguments: dict[str, object]) -> str:
    block = {"type": "tool_use", "id": ident, "name": name, "input": arguments}
    return line("assistant", [block])


def result(ident: str, text: str, error: bool = False) -> str:
    block: dict[str, object] = {
        "type": "tool_result",
        "tool_use_id": ident,
        "content": [{"type": "text", "text": text}],
    }
    if error:
        block["is_error"] = True
    return line("user", [block])


def started(job: str) -> list[str]:
    text = f"Command running in background with ID: {job}. Output is being written to: /tmp/{job}"
    arguments: dict[str, object] = {"command": "sleep 600", "run_in_background": True}
    return [call(f"bash-{job}", "Bash", arguments), result(f"bash-{job}", text)]


def moved(job: str, limit: bool = True) -> list[str]:
    """A foreground command that Claude Code moved to the background."""
    text = (
        f"partial output\nCommand did not complete within its 120s timeout and was "
        f"moved to the background (ID: {job})."
        if limit
        else f"Command was manually backgrounded by user with ID: {job}."
    )
    record = json.loads(result(f"bash-{job}", text))
    record["toolUseResult"] = {"stdout": "partial output", "backgroundTaskId": job}
    return [
        call(f"bash-{job}", "Bash", {"command": "make"}),
        json.dumps(record),
    ]


def waited(
    *jobs: str, matched: list[str] | None = None, waiting: bool | None = None
) -> list[str]:
    arguments: dict[str, object] = {"taskIds": list(jobs)}
    if waiting is not None:
        arguments["waiting"] = waiting
    confirmed = list(jobs) if matched is None else matched
    unmatched = [job for job in jobs if job not in confirmed]
    ident = "wait-" + "-".join(jobs) + str(waiting)
    return [
        call(ident, "mcp__t3-code__t3_background_wait", arguments),
        result(ident, json.dumps({"matched": confirmed, "unmatched": unmatched})),
    ]


def notice(job: str, status: str = "completed", moment: str = "") -> str:
    text = f"<task-notification>\n<task-id>{job}</task-id>\n<status>{status}</status>\n</task-notification>"
    return line("queue-operation", text, moment)


def stopped(job: str) -> list[str]:
    text = json.dumps({"message": f"Successfully stopped task: {job} (sleep 600)"})
    return [
        call(f"stop-{job}", "TaskStop", {"task_id": job}),
        result(f"stop-{job}", text),
    ]


def end(ident: str, moment: str) -> str:
    block = {"type": "text", "text": "done"}
    return line("assistant", [block], moment, id=ident, stop_reason="end_turn")


def transcript(test: unittest.TestCase, *lines: str, name: str = "s.jsonl") -> str:
    folder = tempfile.mkdtemp()
    test.addCleanup(shutil.rmtree, folder)
    path = os.path.join(folder, name)
    with open(path, "w", encoding="utf-8") as handle:
        handle.write("\n".join(lines) + "\n")
    return path


def run(arguments: list[str], payload: object, environment: dict[str, str]) -> str:
    process = subprocess.run(
        [sys.executable, str(GUARD), *arguments],
        input=json.dumps(payload),
        capture_output=True,
        text=True,
        env={**CLEAN, **environment},
        check=True,
    )
    return process.stdout


class UnheldJobsTests(unittest.TestCase):
    def test_a_started_job_with_nothing_after_it_is_unheld(self) -> None:
        self.assertEqual(guard.unheld_jobs(started("bvcyssvvk")), ["bvcyssvvk"])

    def test_a_command_moved_to_the_background_is_a_job(self) -> None:
        for limit in (True, False):
            with self.subTest(limit=limit):
                lines = moved("b7", limit)
                self.assertEqual(guard.unheld_jobs(lines), ["b7"])
                self.assertEqual(guard.unheld_jobs([*lines, *waited("b7")]), [])
                self.assertEqual(guard.unheld_jobs([*lines, notice("b7")]), [])
        request, reply = moved("b7")
        self.assertEqual(guard.unheld_jobs([request, notice("b7"), reply]), [])

    def test_a_job_the_wait_matched_is_held(self) -> None:
        self.assertEqual(guard.unheld_jobs([*started("b1"), *waited("b1")]), [])

    def test_a_rejected_or_unmatched_wait_holds_nothing(self) -> None:
        request = call("w", "mcp__t3-code__t3_background_wait", {"taskIds": ["b1"]})
        rejected = result("w", "task_not_found: b1", error=True)
        self.assertEqual(guard.unheld_jobs([*started("b1"), request, rejected]), ["b1"])
        partial = waited("b1", "b2", matched=["b2"])
        lines = [*started("b1"), *started("b2"), *partial]
        self.assertEqual(guard.unheld_jobs(lines), ["b1"])

    def test_clearing_the_wait_unholds_only_what_it_matched(self) -> None:
        lines = [*started("b1"), *started("b2"), *waited("b1", "b2")]
        cleared = waited("b1", "b2", matched=["b1"], waiting=False)
        self.assertEqual(guard.unheld_jobs([*lines, *cleared]), ["b1"])

    def test_a_job_ends_with_a_queued_or_delivered_notice(self) -> None:
        text = "<task-notification><task-id>b2</task-id><status>failed</status>"
        delivered = line("user", text, origin="task-notification")
        lines = [*started("b1"), *started("b2"), notice("b1"), delivered]
        self.assertEqual(guard.unheld_jobs(lines), [])

    def test_a_notice_pasted_into_a_message_does_not_end_the_job(self) -> None:
        text = "<task-notification><task-id>b1</task-id><status>killed</status>"
        pasted = [line("user", text), line("user", [{"type": "text", "text": text}])]
        self.assertEqual(guard.unheld_jobs([*started("b1"), *pasted]), ["b1"])

    def test_a_notice_queued_before_the_start_result_still_ends_the_job(self) -> None:
        request, reply = started("b1")
        self.assertEqual(guard.unheld_jobs([request, notice("b1"), reply]), [])

    def test_a_task_stop_ends_its_job(self) -> None:
        self.assertEqual(guard.unheld_jobs([*started("b1"), *stopped("b1")]), [])

    def test_quoted_stops_starts_and_notices_are_not_events(self) -> None:
        quoted = "<task-notification><task-id>b1</task-id><status>killed</status>"
        text = f"Successfully stopped task: b1\nCommand running in background with ID: b9\n{quoted}"
        lines = [
            *started("b1"),
            call("grep", "Bash", {"command": "grep -r task"}),
            result("grep", text),
            line("assistant", [{"type": "text", "text": quoted}]),
        ]
        self.assertEqual(guard.unheld_jobs(lines), ["b1"])

    def test_unreadable_lines_are_skipped(self) -> None:
        lines = ["not json", "[]", *started("b1")]
        self.assertEqual(guard.unheld_jobs(lines), ["b1"])


class HookTests(unittest.TestCase):
    def test_a_t3_turn_end_with_an_unheld_job_is_refused_naming_it(self) -> None:
        path = transcript(self, *started("bvcyssvvk"))
        payload = {"transcript_path": path, "stop_hook_active": False}
        output = json.loads(run([], payload, T3))
        self.assertEqual(output["decision"], "block")
        self.assertIn('{"taskIds": ["bvcyssvvk"]}', output["reason"])
        self.assertIn("select:mcp__t3-code__t3_background_wait", output["reason"])

    def test_the_second_turn_end_in_a_row_goes_through(self) -> None:
        path = transcript(self, *started("b1"))
        payload = {"transcript_path": path, "stop_hook_active": True}
        self.assertEqual(run([], payload, {"CLAUDE_CODE_ENTRYPOINT": "t3-code"}), "")

    def test_outside_t3_nothing_is_refused(self) -> None:
        path = transcript(self, *started("b1"))
        self.assertEqual(run([], {"transcript_path": path}, {}), "")

    def test_a_held_job_or_a_missing_transcript_is_not_refused(self) -> None:
        held = transcript(self, *started("b1"), *waited("b1"))
        self.assertEqual(run([], {"transcript_path": held}, T3), "")
        self.assertEqual(run([], {"transcript_path": "/nonexistent.jsonl"}, T3), "")

    def test_bad_input_lets_the_turn_end(self) -> None:
        process = subprocess.run(
            [sys.executable, str(GUARD)],
            input="{",
            capture_output=True,
            text=True,
            env={**CLEAN, **T3},
            check=False,
        )
        self.assertEqual((process.returncode, process.stdout), (0, ""))

    def test_the_project_settings_dispatch_this_hook_at_each_turn_end(self) -> None:
        entries = json.loads(SETTINGS.read_text())["hooks"]["Stop"]
        commands = [
            handler["command"]
            for entry in entries
            for handler in entry["hooks"]
            if handler.get("type") == "command"
        ]
        self.assertEqual(len(commands), 1)
        path = transcript(self, *started("b1"))
        process = subprocess.run(
            commands[0],
            shell=True,
            input=json.dumps({"transcript_path": path}),
            capture_output=True,
            text=True,
            env={**CLEAN, **T3, "CLAUDE_PROJECT_DIR": str(SETTINGS.parent.parent)},
            check=True,
        )
        self.assertEqual(json.loads(process.stdout)["decision"], "block")


class AuditTests(unittest.TestCase):
    def session(self, *lines: str) -> str:
        opening = line(
            "user",
            '[T3 Code: the agent in T3 thread "x" sent this message, not the user.]',
        )
        return transcript(self, opening, *lines, name="1c2cad83-test.jsonl")

    def test_a_host_stop_after_an_unrefused_turn_end_is_counted(self) -> None:
        path = self.session(
            *started("bcw7vr2df"),
            end("m1", "2026-12-09T09:40:34Z"),
            notice("bcw7vr2df", "killed", "2026-12-09T09:41:02Z"),
        )
        rows = [(row.job, row.refused, row.fate) for row in guard.audit(path)]
        self.assertEqual(rows, [("bcw7vr2df", False, "host-stopped at 09:41:02")])

    def test_a_refused_turn_end_the_agent_then_held_is_marked_refused(self) -> None:
        refusal = json.dumps(
            {
                "type": "attachment",
                "attachment": {"type": "hook_blocking_error", "hookEvent": "Stop"},
            }
        )
        path = self.session(
            *started("b1"),
            end("m1", "2026-12-10T02:23:40Z"),
            refusal,
            *waited("b1"),
            end("m2", "2026-12-10T02:23:50Z"),
        )
        rows = [(row.moment, row.refused) for row in guard.audit(path)]
        self.assertEqual(rows, [("2026-12-10T02:23:40", True)])

    def test_a_turn_end_streamed_in_two_chunks_is_still_marked_refused(self) -> None:
        """#1221: the second chunk of the same message keeps the turn end open
        for the refusal that follows (da8b5335, #1214); another message ends it."""
        refusal = json.dumps(
            {
                "type": "attachment",
                "attachment": {"type": "hook_blocking_error", "hookEvent": "Stop"},
            }
        )
        path = self.session(
            *started("b1"),
            end("m1", "2026-12-10T02:23:40Z"),
            end("m1", "2026-12-10T02:23:41Z"),
            refusal,
            *waited("b1"),
            end("m2", "2026-12-10T02:23:50Z"),
        )
        rows = [(row.moment, row.refused) for row in guard.audit(path)]
        self.assertEqual(rows, [("2026-12-10T02:23:40", True)])
        other = line(
            "assistant",
            [{"type": "text", "text": "x"}],
            "2026-12-10T02:23:42Z",
            id="m9",
        )
        path = self.session(
            *started("b1"),
            end("m1", "2026-12-10T02:23:40Z"),
            other,
            refusal,
        )
        rows = [(row.moment, row.refused) for row in guard.audit(path)]
        self.assertEqual(rows, [("2026-12-10T02:23:40", False)])

    def test_the_audit_takes_a_day_and_session_files_in_any_order(self) -> None:
        path = self.session(*started("b1"), end("m1", "2026-12-10T02:23:40Z"))
        output = run(["--audit", "--since", "2026-12-10", path], {}, {})
        self.assertIn("1c2cad83 2026-12-10T02:23:40 ended b1 no notice", output)
        self.assertIn("1 turn ends left a job unheld, 0 of them refused", output)
        later = run([path, "--since", "2026-12-11", "--audit"], {}, {})
        self.assertIn("0 turn ends left a job unheld", later)
        both = run(["--audit", path, "--since", "2026-12-10", path], {}, {})
        self.assertIn("1 turn ends left a job unheld", both)

    def test_each_host_stop_counts_once_and_only_after_a_let_through_end(self) -> None:
        refusal = json.dumps(
            {
                "type": "attachment",
                "attachment": {"type": "hook_blocking_error", "hookEvent": "Stop"},
            }
        )
        killed = notice("b1", "killed", "2026-12-10T02:24:21Z")
        let_through = self.session(
            *started("b1"),
            end("m1", "2026-12-10T02:23:40Z"),
            refusal,
            end("m2", "2026-12-10T02:23:43Z"),
            killed,
        )
        output = run(["--audit", let_through], {}, {})
        self.assertIn("refused by the hook; the host stopped 1 jobs", output)
        held = self.session(
            *started("b1"),
            end("m1", "2026-12-10T02:23:40Z"),
            refusal,
            *waited("b1"),
            end("m2", "2026-12-10T02:23:50Z"),
            killed,
        )
        output = run(["--audit", held], {}, {})
        self.assertIn("1 of them refused by the hook; the host stopped 0 jobs", output)


def agy_plan(
    step_index: int,
    calls: list[dict[str, object]],
    moment: str = "2027-01-01T10:00:00Z",
) -> str:
    record: dict[str, object] = {
        "step_index": step_index,
        "type": "PLANNER_RESPONSE",
        "status": "DONE",
        "created_at": moment,
        "content": "",
    }
    if calls:
        record["tool_calls"] = calls
    return json.dumps(record)


def agy_generic(
    step_index: int,
    content: str,
    status: str = "DONE",
    error: str | None = None,
    moment: str = "2027-01-01T10:00:01Z",
) -> str:
    record: dict[str, object] = {
        "step_index": step_index,
        "type": "GENERIC",
        "status": status,
        "created_at": moment,
        "content": content,
    }
    if error is not None:
        record["error"] = error
    return json.dumps(record)


def agy_sys(content: str, moment: str = "2027-01-01T10:00:05Z") -> str:
    return json.dumps(
        {
            "type": "SYSTEM_MESSAGE",
            "status": "DONE",
            "created_at": moment,
            "content": content,
        }
    )


def agy_started(
    step_index: int,
    job: str,
    *,
    is_daemon: bool = False,
    compact: bool = False,
) -> list[str]:
    args: dict[str, object] = {"CommandLine": "sleep 60", "WaitMsBeforeAsync": 500}
    if is_daemon:
        args["IsDaemon"] = "true" if compact else True
    if compact:
        args["CommandLine"] = json.dumps("sleep 60")
        args["WaitMsBeforeAsync"] = "500"
    content = (
        f"Created At: 2027-01-01T10:00:01Z\n"
        f"Tool is running as a background task with task id: {job}\n"
        f"Task Description: sleep 60"
    )
    return [
        agy_plan(step_index, [{"name": "run_command", "args": args}]),
        agy_generic(step_index + 1, content, status="RUNNING"),
    ]


def agy_waited(
    step_index: int,
    *jobs: str,
    matched: list[str] | None = None,
    waiting: bool | None = None,
    compact: bool = False,
    error: str | None = None,
) -> list[str]:
    inner: dict[str, object] = {"taskIds": list(jobs)}
    if waiting is not None:
        inner["waiting"] = waiting
    args: dict[str, object] = (
        {"name": json.dumps("t3_background_wait"), "arguments": json.dumps(inner)}
        if compact
        else {"name": "t3_background_wait", "arguments": inner}
    )
    confirmed = list(jobs) if matched is None else matched
    unmatched = [job for job in jobs if job not in confirmed]
    body = (
        f"Encountered error: {error}"
        if error
        else "Created At: 2027-01-01T10:00:02Z\n"
        + json.dumps({"matched": confirmed, "unmatched": unmatched})
    )
    return [
        agy_plan(step_index, [{"name": "mcp_t3-code_tool_call", "args": args}]),
        agy_generic(
            step_index + 1,
            body,
            status="ERROR" if error else "DONE",
            error=error,
        ),
    ]


class AntigravityGuardTests(unittest.TestCase):
    TID1 = "3247095c-c3f6-4571-9e32-e3122393ccbc/task-2"
    TID2 = "3247095c-c3f6-4571-9e32-e3122393ccbc/task-6"

    def test_started_held_cleared_and_ended_in_full_and_compact_transcripts(
        self,
    ) -> None:
        for compact in (False, True):
            with self.subTest(compact=compact):
                lines = agy_started(1, self.TID1, compact=compact)
                self.assertEqual(guard.unheld_jobs(lines), [self.TID1])
                held = [*lines, *agy_waited(3, self.TID1, compact=compact)]
                self.assertEqual(guard.unheld_jobs(held), [])
                cleared = [
                    *held,
                    *agy_waited(5, self.TID1, waiting=False, compact=compact),
                ]
                self.assertEqual(guard.unheld_jobs(cleared), [self.TID1])
                finished = [
                    *cleared,
                    agy_sys(f'content=Task id "{self.TID1}" finished with result:'),
                ]
                self.assertEqual(guard.unheld_jobs(finished), [])

    def test_daemons_cancellations_restarts_and_timeout_notices(self) -> None:
        # Daemons are excluded from t3_background_wait.
        self.assertEqual(
            guard.unheld_jobs(agy_started(1, self.TID1, is_daemon=True)), []
        )
        # Timeout "still running" notice keeps the task open.
        still = [
            *agy_started(1, self.TID1),
            agy_sys(f"sender={self.TID1} content=Background command is still running"),
        ]
        self.assertEqual(guard.unheld_jobs(still), [self.TID1])
        # `was canceled`, `manage_task(kill)`, status DONE, and server restart all end it.
        for ending in (
            agy_sys(f'content=Task id "{self.TID1}" was canceled with result:'),
            agy_sys(
                "[Notice] All your subagents and background tasks have been stopped "
                "due to server restart."
            ),
            agy_generic(10, f'Task "{self.TID1}" cancelled.'),
            agy_generic(10, f"Task: {self.TID1}\nStatus: DONE\nLog: /x"),
        ):
            with self.subTest(ending=ending):
                self.assertEqual(guard.unheld_jobs([*still, ending]), [])

    def test_parallel_calls_and_quoted_output_are_correlated_by_step_index(
        self,
    ) -> None:
        # Parallel manage_task + t3_background_wait in one PLANNER_RESPONSE.
        lines = [
            *agy_started(1, self.TID1),
            agy_plan(
                3,
                [
                    {"name": "manage_task", "args": {"Action": "list"}},
                    {
                        "name": "mcp_t3-code_tool_call",
                        "args": {
                            "name": "t3_background_wait",
                            "arguments": {"taskIds": [self.TID1], "waiting": True},
                        },
                    },
                ],
            ),
            # Out-of-order completion: step 5 before step 4.
            agy_generic(5, json.dumps({"matched": [self.TID1], "unmatched": []})),
            agy_generic(4, "You have 1 background task(s) currently running"),
        ]
        self.assertEqual(guard.unheld_jobs(lines), [])

        # Quoted matched JSON from a run_command does not hold the job.
        quoted = [
            *agy_started(1, self.TID1),
            agy_plan(3, [{"name": "run_command", "args": {"CommandLine": "echo x"}}]),
            agy_generic(4, json.dumps({"matched": [self.TID1], "unmatched": []})),
        ]
        self.assertEqual(guard.unheld_jobs(quoted), [self.TID1])

        # Rejected t3_background_wait does not hold the job.
        rejected = [
            *agy_started(1, self.TID1),
            *agy_waited(3, self.TID1, error="task_not_found"),
        ]
        self.assertEqual(guard.unheld_jobs(rejected), [self.TID1])

    def test_antigravity_stop_hook_contract(self) -> None:
        path = transcript(self, *agy_started(1, self.TID1))
        base_payload = {
            "hookEventName": "Stop",
            "transcriptPath": path,
            "continuationActive": False,
            "fullyIdle": False,
            "terminationReason": "NO_TOOL_CALL",
        }
        out = json.loads(run([], base_payload, T3))
        self.assertEqual(out["decision"], "continue")
        self.assertIn(self.TID1, out["reason"])
        self.assertIn("mcp_t3-code_tool_call", out["reason"])
        self.assertIn("manage_task", out["reason"])

        # Second attempt, fullyIdle, non-normal termination, or outside T3 -> allow.
        for overrides, env in (
            ({"continuationActive": True}, T3),
            ({"fullyIdle": True}, T3),
            ({"terminationReason": "ERROR"}, T3),
            ({"terminationReason": "USER_CANCELED"}, T3),
            ({}, {}),
            ({"transcriptPath": "/nonexistent.jsonl"}, T3),
        ):
            with self.subTest(overrides=overrides, env=env):
                out = json.loads(run([], {**base_payload, **overrides}, env))
                self.assertEqual(out, {"decision": "allow"})

    def test_agents_hooks_json_dispatches_stop_hook(self) -> None:
        config = json.loads(AGY_HOOKS.read_text(encoding="utf-8"))
        entries = config["openttd-rust-guards"]["Stop"]
        self.assertEqual(len(entries), 1)
        command = entries[0]["command"]
        path = transcript(self, *agy_started(1, self.TID1))
        payload = {
            "hookEventName": "Stop",
            "transcriptPath": path,
            "continuationActive": False,
            "fullyIdle": False,
            "terminationReason": "NO_TOOL_CALL",
        }
        process = subprocess.run(
            command,
            shell=True,
            cwd=AGY_HOOKS.parent,
            input=json.dumps(payload),
            capture_output=True,
            text=True,
            env={**CLEAN, **T3},
            check=True,
        )
        self.assertEqual(json.loads(process.stdout)["decision"], "continue")

    def test_antigravity_audit_counts_unheld_and_refused_turn_ends(self) -> None:
        opening = json.dumps(
            {
                "type": "USER_INPUT",
                "content": '[T3 Code: the agent in T3 thread "x" sent this message]',
            }
        )
        path = transcript(
            self,
            opening,
            *agy_started(1, self.TID1),
            agy_plan(3, [], moment="2027-01-01T10:01:00Z"),
            agy_sys(
                f'Background job "{self.TID1}" is still running and not held by '
                "t3_background_wait."
            ),
            *agy_waited(5, self.TID1),
            agy_plan(7, [], moment="2027-01-01T10:01:10Z"),
            name="transcript.jsonl",
        )
        output = run(
            ["--audit", "--antigravity", "--since", "2027-01-01", path], {}, {}
        )
        self.assertIn("refused", output)
        self.assertIn("1 turn ends left a job unheld, 1 of them refused", output)


if __name__ == "__main__":
    unittest.main()
