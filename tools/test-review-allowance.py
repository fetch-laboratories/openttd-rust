#!/usr/bin/env python3
"""review-allowance.py against a recorded app-server answer, with the
`codex app-server` process replaced by a script that gives it."""

import contextlib
import importlib.util
import io
import os
import signal
import subprocess
import sys
import tempfile
import textwrap
import time
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "review_allowance", Path(__file__).with_name("review-allowance.py")
)
assert spec and spec.loader
allowance = importlib.util.module_from_spec(spec)
spec.loader.exec_module(allowance)

ACCOUNT = "acct-0123456789"
WINDOW = {"usedPercent": 7, "windowDurationMins": 10080, "resetsAt": 1797347820}
# The answer's shape as codex 0.174.0 gives it, with the fields it must not print.
ANSWER: dict[str, Any] = {
    "accountId": ACCOUNT,
    "ordinaryUsageAllowed": True,
    "rateLimits": {
        "limitId": "codex",
        "planType": "pro",
        "credits": {"hasCredits": True, "unlimited": False, "balance": "41"},
        "primary": WINDOW,
        "secondary": None,
        "rateLimitReachedType": None,
    },
    "rateLimitResetCredits": {"credits": [{"amount": 5}]},
    "rateLimitsByLimitId": {"codex": {"planType": "pro", "primary": WINDOW}},
}


def server(answer: object | None, reply: object | None = None) -> str:
    """A stand-in app server: it writes its pid to the file named by its
    argument, reads the three lines, sends a notification, then `reply` whole,
    or the answer to request 2, or nothing at all when both are None."""
    if reply is not None:
        last = f"print(json.dumps({reply!r}), flush=True)"
    elif answer is not None:
        last = f"print(json.dumps({{'id': 2, 'result': {answer!r}}}), flush=True)"
    else:
        last = "time.sleep(30)"
    return textwrap.dedent(
        f"""\
        import json, os, sys, time
        open(sys.argv[1], 'w').write(str(os.getpid()))
        for _ in range(3):
            sys.stdin.readline()
        print(json.dumps({{'id': 1, 'result': {{}}}}), flush=True)
        print('not json', flush=True)
        print(json.dumps({{'method': 'account/rateLimits/updated'}}), flush=True)
        {last}
        """
    )


class AllowanceTests(unittest.TestCase):
    def run_tool(
        self, answer: object | None, reply: object | None = None
    ) -> tuple[int, str, str]:
        with tempfile.TemporaryDirectory() as directory:
            script = Path(directory) / "server.py"
            script.write_text(server(answer, reply))
            command = (sys.executable, str(script), str(Path(directory) / "pid"))
            out, err = io.StringIO(), io.StringIO()
            with (
                patch.object(allowance, "COMMAND", command),
                patch.object(allowance.signal, "signal"),
                patch.object(allowance, "TIMEOUT", 2),
                contextlib.redirect_stdout(out),
                contextlib.redirect_stderr(err),
            ):
                code = allowance.main()
        return code, out.getvalue(), err.getvalue()

    def test_a_window_prints_its_share_length_and_reset_and_no_account(self) -> None:
        code, out, _ = self.run_tool(ANSWER)
        self.assertEqual(code, 0)
        self.assertEqual(
            out.splitlines(),
            [
                "primary: 7% used, 7-day window, resets 2026-12-15 15:17 UTC",
                "ordinary usage allowed: yes",
            ],
        )
        for private in (ACCOUNT, "pro", "credit", "41", "codex"):
            self.assertNotIn(private, out)

    def test_usage_not_allowed_or_a_reached_limit_exits_3(self) -> None:
        code, out, _ = self.run_tool(dict(ANSWER, ordinaryUsageAllowed=False))
        self.assertEqual(code, 3)
        self.assertIn("ordinary usage allowed: no", out)
        reached = dict(ANSWER["rateLimits"], rateLimitReachedType="primary")
        code, out, _ = self.run_tool(dict(ANSWER, rateLimits=reached))
        self.assertEqual(code, 3)
        self.assertIn("limit reached: primary", out)

    def test_no_answer_or_no_rate_limits_exits_1_with_one_line(self) -> None:
        for answer, said in (
            (None, "no answer"),
            ({"accountId": ACCOUNT}, "rateLimits"),
        ):
            with self.subTest(said):
                code, out, err = self.run_tool(answer)
                self.assertEqual((code, out), (1, ""))
                self.assertEqual(len(err.splitlines()), 1, err)
                self.assertIn(said, err)
                self.assertNotIn(ACCOUNT, err)
        with (
            patch.object(allowance, "COMMAND", ("/nonexistent/codex", "app-server")),
            contextlib.redirect_stderr(io.StringIO()) as err,
        ):
            self.assertEqual(allowance.main(), 1)
        self.assertIn("cannot start", err.getvalue())

    def test_missing_values_are_not_reported_and_never_read_as_allowed(self) -> None:
        sparse = {
            key: value for key, value in ANSWER.items() if key != "ordinaryUsageAllowed"
        }
        sparse["rateLimits"] = dict(
            ANSWER["rateLimits"],
            primary={"usedPercent": 100, "windowDurationMins": 300},
        )
        code, out, _ = self.run_tool(sparse)
        self.assertEqual(code, 0)
        self.assertEqual(
            out.splitlines(),
            [
                "primary: 100% used, 5-hour window, reset not reported",
                "ordinary usage allowed: not reported",
            ],
        )
        self.assertNotIn("allowed: yes", out)
        lines, _ = allowance.report(
            {"rateLimits": {"primary": {"usedPercent": 3}, "secondary": WINDOW}}
        )
        self.assertEqual(
            lines[0], "primary: 3% used, length not reported, reset not reported"
        )
        self.assertTrue(lines[1].startswith("secondary: 7% used"))

    def test_an_error_reply_prints_only_its_code(self) -> None:
        error = {"code": -32603, "message": ACCOUNT, "data": ANSWER}
        code, out, err = self.run_tool(None, {"id": 2, "error": error})
        self.assertEqual((code, out), (1, ""))
        self.assertEqual(
            err,
            "review-allowance: the app server refused the request with code -32603\n",
        )

    def test_a_malformed_result_or_an_unrepresentable_reset_is_handled(self) -> None:
        for result in ([1, 2], "text", None):
            with self.subTest(result=result):
                code, out, err = self.run_tool(None, {"id": 2, "result": result})
                self.assertEqual((code, out), (1, ""))
                self.assertIn("no rateLimits", err)
        far = dict(WINDOW, resetsAt=2**63 - 1)
        code, out, _ = self.run_tool(dict(ANSWER, rateLimits={"primary": far}))
        self.assertEqual(code, 0)
        self.assertIn("primary: 7% used, 7-day window, reset not reported", out)

    def terminate(self, at_start: bool) -> None:
        """Run the tool on a stand-in server that never answers and send the
        tool SIGTERM, from its reader's start or while it waits; the server
        must end with the tool."""
        with tempfile.TemporaryDirectory() as directory:
            script = Path(directory) / "server.py"
            script.write_text(server(None))
            pid = Path(directory) / "pid"
            tool = Path(__file__).with_name("review-allowance.py")
            hook = (
                # The reader's start sends the signal once the server is up.
                "def start(self):\n"
                "    while not pid.exists() or not pid.read_text():\n"
                "        time.sleep(0.05)\n"
                "    os.kill(os.getpid(), signal.SIGTERM)\n"
                "    time.sleep(5)\n"
                "module.threading.Thread.start = start\n"
                if at_start
                else ""
            )
            runner = (
                "import importlib.util, os, signal, sys, time\n"
                "from pathlib import Path\n"
                f"pid = Path({str(pid)!r})\n"
                f"spec = importlib.util.spec_from_file_location('r', {str(tool)!r})\n"
                "module = importlib.util.module_from_spec(spec)\n"
                "spec.loader.exec_module(module)\n"
                f"module.COMMAND = (sys.executable, {str(script)!r}, str(pid))\n"
                + hook
                + "sys.exit(module.main())\n"
            )
            process = subprocess.Popen(
                [sys.executable, "-c", runner],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            deadline = time.monotonic() + 10
            while not pid.exists() or not pid.read_text():
                self.assertLess(time.monotonic(), deadline)
                time.sleep(0.05)
            if not at_start:
                # The server has read its input and waits; so does the tool.
                time.sleep(0.3)
                process.send_signal(signal.SIGTERM)
            self.assertEqual(process.wait(timeout=10), 128 + signal.SIGTERM)
            with self.assertRaises(ProcessLookupError):
                os.kill(int(pid.read_text()), 0)

    def test_a_terminated_read_ends_the_app_server(self) -> None:
        for at_start in (True, False):
            with self.subTest(at_start=at_start):
                self.terminate(at_start)


if __name__ == "__main__":
    unittest.main()
