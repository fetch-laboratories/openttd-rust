#!/usr/bin/env python3
"""Regression checks for the admin-protocol scenario's masks and its check."""

import copy
import struct
import sys
import unittest
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))

from simulation import admin_protocol as admin


def complete() -> dict[str, dict[str, Any]]:
    """Steps holding exactly what REQUIRED names."""
    steps: dict[str, dict[str, Any]] = {}
    for step, needs in admin.REQUIRED.items():
        record: dict[str, Any] = {"packets": {}, "open": [], "lines": []}
        for need in needs:
            label, _, value = need.partition(":")
            if label == "line":
                record["lines"].append(f"3 [admin] {value}")
            elif value == "open":
                record["open"].append(label)
            elif value != "closed":
                record["packets"].setdefault(label, []).append(f"{int(value):02x}")
        steps[step] = record
    steps["client-chat"] = {"log": ["msg: 000ade1f; 00; chat574 3"]}
    return steps


def observed(steps: dict[str, dict[str, Any]]) -> dict[str, dict[str, Any]]:
    return {
        role: {"steps": copy.deepcopy(steps)} for role in ("reference", "candidate")
    }


class Check(unittest.TestCase):
    def test_complete_steps_pass(self) -> None:
        self.assertEqual(admin.missing(complete()), [])
        admin.compare(observed(complete()))

    def test_a_step_that_did_not_run_fails(self) -> None:
        steps = complete()
        del steps["timeout"]
        self.assertIn("timeout: did not run", admin.missing(steps))
        with self.assertRaisesRegex(RuntimeError, "timeout: did not run"):
            admin.compare(observed(steps))

    def test_a_missing_packet_state_or_line_fails(self) -> None:
        steps = complete()
        steps["listener-full"]["packets"]["full"] = []
        steps["server-type"]["open"] = []
        steps["invalid-type"]["lines"] = []
        steps["client-chat"]["log"] = []
        self.assertEqual(
            admin.missing(steps),
            [
                "listener-full: full:100",
                "server-type: dispatch:open",
                "invalid-type: line:invalid packet type 200",
                "client-chat: the admin's chat in the client's log",
            ],
        )

    def test_a_refused_connection_left_open_fails(self) -> None:
        steps = complete()
        steps["poll-first"]["open"] = ["poll-first"]
        self.assertEqual(admin.missing(steps), ["poll-first: poll-first:closed"])

    def test_builds_that_differ_fail_at_the_step(self) -> None:
        observations = observed(complete())
        observations["candidate"]["steps"]["chat"]["packets"]["events"].append("7e")
        with self.assertRaisesRegex(RuntimeError, "differs at step chat"):
            admin.compare(observations)


class Masks(unittest.TestCase):
    def test_welcome_masks_only_the_revision(self) -> None:
        packet = bytes([admin.WELCOME]) + admin.text("Admin574", "15.3") + b"\1\2"
        self.assertEqual(
            admin.masked(packet),
            "68" + admin.text("Admin574").hex() + "<revision>0102",
        )

    def test_authentication_request_keeps_its_method(self) -> None:
        packet = bytes([admin.AUTH_REQUEST, 2]) + bytes(56)
        self.assertEqual(admin.masked(packet), "8002<key and nonce: 56 bytes>")

    def test_command_log_masks_its_frame(self) -> None:
        packet = bytes([admin.CMD_LOGGING]) + bytes(5) + struct.pack("<I", 1234)
        self.assertEqual(admin.masked(packet), "7f0000000000<frame>")

    def test_console_packets_of_debug_origin_are_not_compared(self) -> None:
        debug = bytes([admin.CONSOLE]) + admin.text("debug", "line")
        console = bytes([admin.CONSOLE]) + admin.text("console", "line")
        self.assertIsNone(admin.masked(debug))
        self.assertEqual(admin.masked(console), console.hex())

    def test_date_counts_from_year_zero(self) -> None:
        packet = bytes([admin.DATE]) + struct.pack("<I", 0x000ADE1F)
        self.assertEqual(str(admin.date(packet)), "1950-01-01")

    def test_debug_lines_keep_level_and_cut_the_frame(self) -> None:
        line = "[2026-12-16 08:17:32] dbg: [net:3] [admin] Client connected from 127.0.0.1 on frame 212"
        self.assertEqual(
            admin.debug_line(line),
            "3 [admin] Client connected from 127.0.0.1 on frame <frame>",
        )
        monitor = "dbg: [net:6] [admin] Ping from 'monitor' (574): 1001"
        self.assertIsNone(admin.debug_line(monitor))
        self.assertIsNone(admin.debug_line("dbg: [net:3] [server] Client connected"))


if __name__ == "__main__":
    unittest.main()
