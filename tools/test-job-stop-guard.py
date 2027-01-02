#!/usr/bin/env python3
"""Check the PreToolUse hook that refuses stopping processes by name,
searching from the root folders, waiting in the foreground and closing an
issue by hand without an `Owed:` line."""

import importlib.util
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from collections.abc import Mapping
from pathlib import Path
from typing import Any
from unittest import mock

GUARD_PATH = Path(__file__).with_name("job-stop-guard.py")
AGY_HOOKS = GUARD_PATH.parent.parent / ".agents" / "hooks.json"
SPEC = importlib.util.spec_from_file_location("job_stop_guard", GUARD_PATH)
assert SPEC and SPEC.loader
GUARD: Any = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = GUARD  # dataclasses read the module
SPEC.loader.exec_module(GUARD)


def run(event: object) -> tuple[int, str]:
    stdin = io.StringIO(event if isinstance(event, str) else json.dumps(event))
    stderr = io.StringIO()
    with mock.patch("sys.stdin", stdin), mock.patch("sys.stderr", stderr):
        return GUARD.main(), stderr.getvalue()


def run_agy(event: object) -> tuple[int, dict[str, Any]]:
    stdin = io.StringIO(event if isinstance(event, str) else json.dumps(event))
    stdout = io.StringIO()
    stderr = io.StringIO()
    with (
        mock.patch("sys.stdin", stdin),
        mock.patch("sys.stdout", stdout),
        mock.patch("sys.stderr", stderr),
    ):
        code = GUARD.main()
    return code, json.loads(stdout.getvalue())


def agy(name: str, args: Mapping[str, object], **extra: object) -> dict[str, object]:
    return {
        "hookEventName": "PreToolUse",
        "toolCall": {"id": "call_1", "name": name, "args": args},
        **extra,
    }


def bash(command: str) -> dict[str, object]:
    return {"tool_name": "Bash", "tool_input": {"command": command}}


class CloseTests(unittest.TestCase):
    def test_closing_an_issue_without_owed_is_refused_with_the_listing(self) -> None:
        for command in (
            "gh issue close 1400",
            "gh issue close -c 'Finished with #1602.' 1400",
            "cd x && gh issue close https://github.com/o/r/issues/1400 -r completed",
            "gh issue close 1400 -c 'The Owed: line comes later.'",
        ):
            with self.subTest(command=command):
                code, err = run(bash(command))
                self.assertEqual(code, 2)
                self.assertIn("residue_holders.py owed 1400", err)

    def test_an_owed_here_document_covers_only_its_own_close(self) -> None:
        owed = "gh issue close 1400 --comment \"$(cat <<'EOF'\nDone.\nOwed: nothing\nEOF\n)\""
        self.assertEqual(run(bash(owed))[0], 0)
        for after in (" && gh issue close 5", "\nfind / -name x"):
            with self.subTest(after=after):
                self.assertEqual(run(bash(owed + after))[0], 2)

    def test_a_literal_backslash_n_in_double_quotes_is_no_line(self) -> None:
        self.assertEqual(run(bash('gh issue close 1 -c "Done.\\nOwed: x"'))[0], 2)
        self.assertEqual(run(bash('gh issue close 1 --comment="Owed: x"'))[0], 0)

    def test_an_owed_line_or_another_gh_command_passes(self) -> None:
        for command in (
            "gh issue close 1400 --comment $'Finished.\\nOwed: #736 row on #1523.'",
            "gh issue close 1400 --comment \"$(cat <<'EOF'\nDone.\nOwed: nothing\nEOF\n)\"",
            "gh issue view 1400",
            "gh issue comment 1400 --body 'gh issue close'",
            "echo gh issue close 1400",
        ):
            with self.subTest(command=command):
                self.assertEqual(run(bash(command))[0], 0)


class JobStopGuardTests(unittest.TestCase):
    def test_stopping_by_name_is_refused_with_the_remedy(self) -> None:
        for command in (
            "pkill -f x",
            "sudo killall x",
            "/usr/bin/pkill x",
            "kill $(pgrep -f x)",
            "kill -9 `pidof openttd`",
            "pgrep -f x | xargs kill -9",
            "pgrep -f x | xargs -n 1 kill",
            "cd build && pkill -f openttd",
            "FOO=1 timeout 5 pkill x",
            "echo ; pkill x",
            'echo "$(pkill x)"',
            "echo first\npkill -f x",
            'git commit -m "use ; pkill is a word" && pkill -f x',
            "(pkill x)",
            "pgrep -f x |\nxargs kill",
            "pgrep -f x | \\\n  xargs kill",
            '"pk\\\nill" -f x',
            "pk\\\nill -f x",
            "cat <<'EOF'\nit's text\nEOF\npkill -f x",
            "cat <<EOF\n$(pkill x)\nEOF",
            "cat <<-EOF\n\tbody\n\tEOF\npkill x",
            "cat <<< 'text'\npkill -f x",
            "cat <<EO\\\nF\n$(pkill x)\nEOF",
            # #1221: a redirection ends the command word.
            "pkill<<<x",
            "pkill<<<'' -f foo",
            "pkill>/dev/null foo",
            "pkill&>/dev/null foo",
            "killall</dev/null foo",
        ):
            with self.subTest(command=command):
                code, reason = run(bash(command))
                self.assertEqual(code, 2)
                self.assertIn("task ID", reason)

    def test_a_redirection_or_nice_before_the_command_word_is_refused(self) -> None:
        for command in (
            ">/dev/null pkill x",
            "2>&1 pkill x",
            '>"$(pkill x)"',
            "nice pkill x",
            "nice -n 19 killall x",
            "ionice -c 3 pkill x",
        ):
            with self.subTest(command=command):
                code, reason = run(bash(command))
                self.assertEqual(code, 2)
                self.assertIn("task ID", reason)

    def test_kill_fed_through_a_loop_a_variable_or_ps_is_refused(self) -> None:
        for command in (
            "for p in $(pgrep -f x); do kill $p; done",
            "for p in `pidof x`\ndo\n  kill -9 ${p}\ndone",
            "pgrep -f x | while read p; do kill $p; done",
            'pgrep x | grep -v $$ | while IFS= read -r p; do kill "$p"; done',
            "while read p; do kill $p; done < <(pgrep x)",
            "while read p; do for i in 1 2; do kill $p; done; done < <(pgrep x)",
            "read p < <(pgrep x); kill $p",
            "mapfile -t pids < <(pgrep x); kill ${pids[@]}",
            "pids=$(pgrep x); kill $pids",
            'pids=($(pgrep x)); kill "${pids[@]}"',
            "local pids=$(pgrep x)\nkill $pids",
            "pids+=$(pgrep x); kill $pids",
            'pids=(); pids+=($(pgrep x)); kill "${pids[@]}"',
            "pids=$(pgrep x); pids+=' 12'; kill $pids",
            "pids=$(pgrep x); for p in $pids; do kill $p; done",
            "pids=$(pgrep x); echo $pids | xargs kill",
            "pids=$(pgrep x); echo $(kill $pids)",
            "ps aux | grep x | awk '{print $2}' | xargs kill",
            "kill $(ps aux | grep x | awk '{print $2}')",
            "kill $(ps aux | awk '/x/ {print $2}')",
            "kill $(ps -C x -o pid=)",
            "kill $(ps -Cx -o pid=)",
            "kill $(ps -fCx)",
        ):
            with self.subTest(command=command):
                code, reason = run(bash(command))
                self.assertEqual(code, 2)
                self.assertIn("task ID", reason)

    def test_a_wrapper_before_the_command_word_is_refused(self) -> None:
        for command in (
            "command pkill x",
            "command -p pkill x",
            "setsid pkill x",
            "setsid -f pkill x",
            "time pkill x",
            "time -p pkill x",
            "/usr/bin/time -f %e pkill x",
        ):
            with self.subTest(command=command):
                self.assertEqual(run(bash(command))[0], 2)

    def test_stopping_a_known_process_passes(self) -> None:
        for command in (
            "sleep 9 & pid=$!; kill $pid",
            "pids=$(pgrep x); echo $pids",
            "pid=$(pgrep x); echo $pid; pid=$!; kill $pid",
            "pgrep x | while read p; do ps -p $p; done; kill 1234",
            "for p in 12 34; do kill $p; done",
            "kill $(cat job.pid)",
            "while read p; do kill $p; done < job.pids",
            "ps --ppid 1234 -o pid= | awk '{print $1}' | xargs kill",
            "ps aux | grep x",
            "pids=12; pids+=' 34'; kill $pids",
            "kill $(ps -oCMD= -p 12)",
            "kill $(ps -uCarol -o pid=)",
            "command -v pkill",
            "command -p -v pkill",
            "command -v pgrep || kill 1234",
            "time -p kill 1234",
        ):
            with self.subTest(command=command):
                self.assertEqual(run(bash(command)), (0, ""))

    def test_commands_that_only_mention_the_names_pass(self) -> None:
        for command in (
            "kill 1234",
            "pgrep -f x",
            "grep -rn pkill docs",
            'git commit -m "no pkill"',
            'echo "a; pkill b"',
            'echo ";" pkill',
            "echo '$(pkill x)'",
            r"echo \; pkill",
            "ls 2>&1 | grep killall",
            "# pkill x",
            "cat <<'EOF'\npkill example\nEOF",
            'cat <<"EOF"\n$(pkill x)\nEOF',
            "cat <<EOF\npkill example\nEOF\necho done",
            "cat <<< 'pkill x'",
        ):
            with self.subTest(command=command):
                self.assertEqual(run(bash(command)), (0, ""))

    def test_a_search_from_the_root_folders_is_refused(self) -> None:
        for command in (
            "find /",
            "find / -xdev -name x",
            "find / -maxdepth 0",
            "find //",
            "find /./mnt/../",
            "find -L /mnt",
            "find ~ /mnt/storage",
            "find -- /",
            "find -D tree /mnt/",
            "find 2>/dev/null /",
            "sudo find /mnt/storage/ -maxdepth 1",
            "du -sh /mnt/storage/*",
            "du -s /*",
            "grep -rn x /",
            "grep -rne x /",
            "grep x / -r",
            "grep -d recurse x /",
            "grep -drecurse x /",
            "grep --directories=recurse x /",
            "grep --directories recurse x /",
            "grep -r 2>/dev/null x /",
            "grep -r '123'>/dev/null /",
            "grep -r 123&>/dev/null /",
            "grep -r 2147483648>/dev/null /",
            "grep -r 123&>>/dev/null /",
            "grep -r \u0661>/dev/null /",
            "grep -r -f <(printf 'x\\n') /",
            "grep -r x < <(printf 'x\\n') /",
            "grep -d rec x /",
            "grep -d skip -r x /",
            "egrep -R x /mnt",
            "rg x /",
            "rg --files /mnt",
            "ls -R /",
            "ls -lR /mnt",
            "nice -n 19 find /",
            "ionice -c 3 du -s /mnt",
            "echo $(find / -name x)",
            "diff <(find / -name x) y",
            "cd build && find / -name x",
        ):
            with self.subTest(command=command):
                code, reason = run(bash(command))
                self.assertEqual(code, 2)
                self.assertIn("~/storage", reason)
                self.assertNotIn("task ID", reason)

    def test_searches_elsewhere_and_patterns_naming_a_root_pass(self) -> None:
        for command in (
            "grep -v //",
            "grep -n /// file",
            "grep -rn / src",
            "grep -rA 3 / src",
            "grep -r --include '*.py' / tools",
            "grep -r 2>/dev/null / tools",
            "grep x /",
            "grep -r -d skip x /",
            "grep -d re x /",
            "grep -d recurse --directories=read x /",
            "grep 123>/dev/null /",
            "grep -r 0002147483647>/dev/null / tools",
            "grep -r 2\\\n>/dev/null / tools",
            "rg / src",
            "rg -e x -- src",
            "ls /mnt",
            "ls -R -I / src",
            "du -s --exclude / -- tools",
            "du -d 1 src",
            "find . -path '/mnt/*'",
            "find ~ -lname '/mnt/*'",
            "find /mnt/storage/openttd-rust -name x",
            "find . > /dev/null",
            'git commit -m "find /"',
            "echo '>' /",
        ):
            with self.subTest(command=command):
                self.assertEqual(run(bash(command)), (0, ""))

    def test_a_foreground_wait_is_refused_with_the_remedy(self) -> None:
        for command in (
            "sleep 45; tail -n 3 .local/logs/build.log",
            "sleep 6",
            "sleep 1m",
            "sleep 0.1h; cat out",
            'sleep "$N"; cat out',
            "sleep 3; git status; sleep 3",
            "git commit -qam x; sleep 75; cat .local/std.log",
            "for i in 1 2 3; do grep -q done f && break; sleep 5; done",
            "for i in $(seq 9)\ndo\n  sleep 1\ndone",
            "until grep -q 'exited with code' out; do sleep 2; done",
            "while ! test -f x; do sleep 0.5; done",
            "while sleep 1; do echo; done",
            "timeout 590 bash -c 'sleep 580'",
            "bash -lc 'sleep 30; tail out'",
            "sh -c 'for i in 1 2; do sleep 1; done'",
            "echo $(sleep 10)",
            "cd x && nice sleep 20 && ls",
            "cat <<'EOF' > n.md\ntext\nEOF\nsleep 60; tail out",
            "bash -o pipefail -c 'sleep 6; tail out'",
            "bash -c -- 'sleep 6; tail out'",
            "bash -eo pipefail -c 'sleep 6'",
            "bash +O extglob -c 'sleep 6'",
            "bash --norc -c 'sleep 6'",
            "bash --rcfile x -c 'sleep 6'",
            "sleep 9 & sleep 6",
            "read -t 240 < <(tail -f out)",
            "read -rt6 line",
            'read -t "$N"',
            "for i in 1 2; do read -t 1; done",
            "sleep 3; read -t 3",
            "tail --pid=123 -f /dev/null",
            "timeout 500 tail -f --pid 123 out; cat out",
        ):
            with self.subTest(command=command):
                code, reason = run(bash(command))
                self.assertEqual(code, 2)
                self.assertIn("t3_background_wait", reason)

    def test_short_sleeps_mentions_and_background_calls_pass(self) -> None:
        for command in (
            "sleep 2; cat out",
            "sleep 5",
            "kill 1234; sleep 1; kill -0 1234 || echo gone",
            "sleep 3; git status; sleep 2",
            "sleep 99 & pid=$!; kill $pid",
            "sleep 6 >/dev/null 2>&1 &",
            "sleep 6 &\necho $!",
            "bash -c 'sleep 6' >/dev/null 2>&1 & echo queued",
            "echo $(sleep 9) &",
            "bash -o pipefail x.sh",
            "bash -- x.sh -c 'sleep 9'",
            "grep -rn 'sleep 60' docs",
            'git commit -m "x; sleep 60"',
            "echo sleep 600",
            "read -t 5 line",
            "while read -r line; do echo $line; done < f",
            "read -p '-t 60' line",
            "tail -n 3 out",
            "tail --pid=123 -f /dev/null &",
            "grep -- --pid f",
            "python3 -c 'import time; time.sleep(30)'",
            "python3 - <<'E2'\nimport time\nwhile True:\n    time.sleep(60)\nE2",
            "cat <<EOF\nfor i in 1 2; do sleep 9; done\nEOF",
            "bash tools/run.sh",
            "bash -c 'echo hi'",
            "for p in 1 2; do gh pr view $p; done",
        ):
            with self.subTest(command=command):
                self.assertEqual(run(bash(command)), (0, ""))
        for command in ("sleep 300; exec python3 tools/ci.py queue-wait 1", "sleep 60"):
            event = {
                "tool_name": "Bash",
                "tool_input": {"command": command, "run_in_background": True},
            }
            with self.subTest(command=command, background=True):
                self.assertEqual(run(event), (0, ""))

    def test_a_background_call_still_may_not_stop_by_name(self) -> None:
        event = {
            "tool_name": "Bash",
            "tool_input": {"command": "pkill -f x", "run_in_background": True},
        }
        code, reason = run(event)
        self.assertEqual(code, 2)
        self.assertIn("task ID", reason)

    def test_input_it_cannot_read_and_other_tools_pass(self) -> None:
        for event in (
            bash('echo "unterminated; pkill x'),
            bash("echo $(pkill x"),
            {"tool_name": "Read", "tool_input": {"command": "pkill x"}},
            {"tool_name": "Bash", "tool_input": "pkill x"},
            "not json",
        ):
            with self.subTest(event=event):
                self.assertEqual(run(event), (0, ""))


class GhWatchTests(unittest.TestCase):
    def test_gh_watch_commands_are_refused_in_foreground_and_background(self) -> None:
        for command in (
            "gh run watch 12345 --exit-status",
            "gh run watch 12345 && gh run view 12345",
            "gh pr watch 1800",
            "gh pr checks 1800 --watch",
            "gh pr checks 1800 -w",
            "gh pr checks -i 10 -w 1800",
            "gh pr checks --watch=true 1800",
        ):
            for bg in (False, True):
                event = {
                    "tool_name": "Bash",
                    "tool_input": {"command": command, "run_in_background": bg},
                }
                with self.subTest(command=command, bg=bg):
                    code, err = run(event)
                    self.assertEqual(code, 2)
                    self.assertIn("tools/ci.py", err)

    def test_gh_status_snapshots_and_mentions_pass(self) -> None:
        for command in (
            "gh run view 12345 --json status,conclusion",
            "gh run list --limit 5",
            "gh pr checks 1800",
            "gh pr checks 1800 --json name,state",
            "gh pr checks 1800 -- -w",
            "echo gh run watch 12345",
            'git commit -m "Avoid gh run watch"',
        ):
            with self.subTest(command=command):
                self.assertEqual(run(bash(command)), (0, ""))


class AntigravityPreToolUseTests(unittest.TestCase):
    def _transcript(self, *records: Mapping[str, object]) -> str:
        folder = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, folder)
        path = os.path.join(folder, "transcript_full.jsonl")
        with open(path, "w", encoding="utf-8") as handle:
            for record in records:
                handle.write(json.dumps(record) + "\n")
        return path

    def test_run_command_enforces_all_shell_guards(self) -> None:
        denied = [
            ("pkill -f openttd", 5000, "manage_task"),
            ("find / -name x", 5000, "~/storage"),
            ("sleep 30", 5000, "WaitMsBeforeAsync"),
            ("gh issue close 1800 -c 'done'", 5000, "residue_holders.py owed 1800"),
            ("gh run watch 12345 --exit-status", 500, "tools/ci.py"),
            ("pkill -f openttd", 500, "manage_task"),
        ]
        for command, wait_ms, needle in denied:
            with self.subTest(command=command, wait_ms=wait_ms):
                code, reply = run_agy(
                    agy(
                        "run_command",
                        {"CommandLine": command, "WaitMsBeforeAsync": wait_ms},
                    )
                )
                self.assertEqual(code, 0)
                self.assertEqual(reply["decision"], "deny")
                self.assertIn(needle, reply["reason"])

    def test_run_command_allows_safe_and_background_waits(self) -> None:
        allowed = [
            {"CommandLine": "git status", "WaitMsBeforeAsync": 5000},
            {"CommandLine": "sleep 30", "WaitMsBeforeAsync": 500},
            {"CommandLine": "sleep 30", "WaitMsBeforeAsync": 5000, "IsDaemon": True},
            {"CommandLine": "sleep 3", "WaitMsBeforeAsync": 5000},
            {
                "CommandLine": "gh issue close 1800 --comment $'Done.\\nOwed: nothing'",
                "WaitMsBeforeAsync": 5000,
            },
        ]
        for args in allowed:
            with self.subTest(args=args):
                code, reply = run_agy(agy("run_command", args))
                self.assertEqual((code, reply), (0, {"decision": "allow"}))

    def test_manage_task_status_denied_unless_unconsumed_timeout_notice(self) -> None:
        tid = "3247095c-c3f6-4571-9e32-e3122393ccbc/task-5"
        # No transcript -> denied.
        code, reply = run_agy(agy("manage_task", {"Action": "status", "TaskId": tid}))
        self.assertEqual(code, 0)
        self.assertEqual(reply["decision"], "deny")
        self.assertIn("t3_background_wait", reply["reason"])

        # Non-status actions always pass.
        for action in ("kill", "list", "send_input"):
            with self.subTest(action=action):
                self.assertEqual(
                    run_agy(agy("manage_task", {"Action": action, "TaskId": tid})),
                    (0, {"decision": "allow"}),
                )

        # Unconsumed timeout notice -> allowed once.
        notice = {
            "type": "SYSTEM_MESSAGE",
            "content": (
                f"[Message] sender={tid} content=Background command is still "
                "running after 900s: python3 tools/preflight.py"
            ),
        }
        path = self._transcript(notice)
        self.assertEqual(
            run_agy(
                agy(
                    "manage_task",
                    {"Action": "status", "TaskId": tid},
                    transcriptPath=path,
                )
            ),
            (0, {"decision": "allow"}),
        )

        # Once a DONE status result appears after the notice, a second poll is denied.
        done_status = {
            "type": "GENERIC",
            "status": "DONE",
            "content": f"Created At: 2027-01-01T00:00:00Z\nTask: {tid}\nStatus: RUNNING",
        }
        path_used = self._transcript(notice, done_status)
        code, reply = run_agy(
            agy(
                "manage_task",
                {"Action": "status", "TaskId": tid},
                transcriptPath=path_used,
            )
        )
        self.assertEqual((code, reply["decision"]), (0, "deny"))

        # A second timeout notice re-enables one check.
        path_again = self._transcript(notice, done_status, notice)
        self.assertEqual(
            run_agy(
                agy(
                    "manage_task",
                    {"Action": "status", "TaskId": tid},
                    transcriptPath=path_again,
                )
            ),
            (0, {"decision": "allow"}),
        )

    def test_schedule_denies_timers_and_non_daemon_crons(self) -> None:
        for args in (
            {
                "DurationSeconds": 180,
                "Prompt": "Check build",
                "TimerCondition": "t/task-1",
            },
            {"DurationSeconds": 60, "Prompt": "Check CI"},
            {"CronExpression": "*/5 * * * *", "Prompt": "Poll build"},
        ):
            with self.subTest(args=args):
                code, reply = run_agy(agy("schedule", args))
                self.assertEqual((code, reply["decision"]), (0, "deny"))
                self.assertIn("t3_background_wait", reply["reason"])
        standing = {
            "CronExpression": "0 9 * * *",
            "IsDaemon": True,
            "Prompt": "Daily summary",
        }
        self.assertEqual(run_agy(agy("schedule", standing)), (0, {"decision": "allow"}))

    def test_watch_pull_request_is_denied(self) -> None:
        for event in (
            agy(
                "mcp_t3-code_tool_call",
                {"name": "watch_pull_request", "arguments": {"url": "https://x"}},
            ),
            agy("mcp_t3-code_watch_pull_request", {"url": "https://x"}),
        ):
            with self.subTest(event=event):
                code, reply = run_agy(event)
                self.assertEqual((code, reply["decision"]), (0, "deny"))
                self.assertIn("tools/ci.py", reply["reason"])
        self.assertEqual(
            run_agy(
                agy(
                    "mcp_t3-code_tool_call",
                    {"name": "t3_background_wait", "arguments": {"taskIds": ["x"]}},
                )
            ),
            (0, {"decision": "allow"}),
        )

    def test_agents_hooks_json_dispatches_pre_tool_use(self) -> None:
        config = json.loads(AGY_HOOKS.read_text(encoding="utf-8"))
        entries = config["openttd-rust-guards"]["PreToolUse"]
        self.assertEqual(len(entries), 1)
        command = entries[0]["hooks"][0]["command"]
        payload = agy("schedule", {"DurationSeconds": 60, "Prompt": "poll"})
        process = subprocess.run(
            command,
            shell=True,
            cwd=AGY_HOOKS.parent,
            input=json.dumps(payload),
            capture_output=True,
            text=True,
            check=True,
        )
        self.assertEqual(json.loads(process.stdout)["decision"], "deny")


if __name__ == "__main__":
    unittest.main()
