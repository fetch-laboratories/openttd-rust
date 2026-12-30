#!/usr/bin/env python3
"""Check the PreToolUse hook that refuses stopping processes by name,
searching from the root folders, waiting in the foreground and closing an
issue by hand without an `Owed:` line."""

import importlib.util
import io
import json
import sys
import unittest
from pathlib import Path
from typing import Any
from unittest import mock

SPEC = importlib.util.spec_from_file_location(
    "job_stop_guard", Path(__file__).with_name("job-stop-guard.py")
)
assert SPEC and SPEC.loader
GUARD: Any = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = GUARD  # dataclasses read the module
SPEC.loader.exec_module(GUARD)


def run(event: object) -> tuple[int, str]:
    stdin = io.StringIO(event if isinstance(event, str) else json.dumps(event))
    stderr = io.StringIO()
    with mock.patch("sys.stdin", stdin), mock.patch("sys.stderr", stderr):
        return GUARD.main(), stderr.getvalue()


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


if __name__ == "__main__":
    unittest.main()
