#!/usr/bin/env python3
"""Check the PreToolUse hook that refuses stopping processes by name."""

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
