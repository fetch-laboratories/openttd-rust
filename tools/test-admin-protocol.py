#!/usr/bin/env python3
"""Regression checks for the admin-protocol scenario's masks, frames and checks."""

import copy
import datetime
import socket
import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from simulation import admin_protocol as admin


def date_packet(day: datetime.date) -> str:
    return (bytes([admin.DATE]) + struct.pack("<I", day.toordinal() + 365)).hex()


def complete() -> admin.Observation:
    """A run holding exactly what REQUIRED, the pushes and the chats need."""
    steps: dict[str, admin.Step] = {}
    for step, needs in admin.REQUIRED.items():
        record: admin.Step = {"packets": {}, "open": [], "closed": [], "lines": []}
        for need in needs:
            label, _, value = need.partition(":")
            if label == "line":
                record["lines"].append(f"3 [admin] {value}")
            elif value in ("open", "closed"):
                record[value].append(label)
            elif value == admin.SILENT:
                record["open"].append(label)
                record["packets"].setdefault(label, []).append("7e01000000")
            else:
                kind, _, count = value.partition("*")
                record["packets"].setdefault(label, []).extend(
                    [f"{int(kind):02x}"] * int(count or 1)
                )
        steps[step] = record
    weekly = [f"{admin.COMPANY_ECONOMY:02x}", f"{admin.COMPANY_STATS:02x}"]
    steps["pushes"]["packets"]["pushes"] = [
        date_packet(datetime.date(1950, 1, 29)),
        *weekly,
        date_packet(datetime.date(1950, 2, 1)),
        *weekly,
    ]
    return {"steps": steps, "debug": {}, "chat": list(admin.CHATS)}


def observed(run: admin.Observation) -> dict[str, admin.Observation]:
    return {role: copy.deepcopy(run) for role in ("reference", "candidate")}


class Check(unittest.TestCase):
    def test_complete_steps_pass(self) -> None:
        self.assertEqual(admin.missing(complete()), [])
        admin.compare(observed(complete()))

    def test_a_step_that_did_not_run_or_was_not_planned_fails(self) -> None:
        run = complete()
        del run["steps"]["poll-1-client"]
        run["steps"]["extra"] = copy.deepcopy(run["steps"]["ping"])
        self.assertEqual(
            admin.missing(run),
            ["extra: not planned", "poll-1-client: did not run"],
        )
        with self.assertRaisesRegex(RuntimeError, "poll-1-client: did not run"):
            admin.compare(observed(run))

    def test_a_missing_packet_state_count_or_line_fails(self) -> None:
        run = complete()
        steps = run["steps"]
        steps["listener-full"]["packets"]["full"] = []
        steps["listener-full"]["closed"] = []
        steps["server-type"]["open"] = []
        steps["invalid-type"]["lines"] = []
        steps["poll-7-0"]["packets"]["polls"] = ["7a"]
        self.assertEqual(
            admin.missing(run),
            [
                "listener-full: full:100",
                "listener-full: full:closed",
                "listener-full: held0:closed",
                "server-type: dispatch:silent",
                "invalid-type: line:invalid packet type 200",
                "poll-7-0: polls:122*2",
            ],
        )

    def test_a_reply_to_a_poll_that_sends_nothing_fails(self) -> None:
        run = complete()
        run["steps"]["poll-2-7"]["packets"]["polls"].insert(0, "72")
        self.assertEqual(admin.missing(run), ["poll-2-7: polls:silent"])

    def test_pushes_need_weekly_and_monthly_packets(self) -> None:
        run = complete()
        run["steps"]["pushes"]["packets"]["pushes"] = run["steps"]["pushes"]["packets"][
            "pushes"
        ][:4]
        self.assertEqual(
            admin.missing(run),
            ["pushes: no monthly packet 117", "pushes: no monthly packet 118"],
        )

    def test_each_chat_must_reach_the_client(self) -> None:
        run = complete()
        run["chat"] = [line for line in run["chat"] if line != admin.CLIENT_CHAT]
        self.assertEqual(admin.missing(run), [f"client chat: {admin.CLIENT_CHAT}"])

    def test_builds_that_differ_fail_at_the_step(self) -> None:
        observations = observed(complete())
        observations["candidate"]["steps"]["chat"]["packets"]["events"].append("7e")
        with self.assertRaisesRegex(RuntimeError, "differs at step chat"):
            admin.compare(observations)
        observations = observed(complete())
        observations["candidate"]["chat"].append("msg: extra")
        with self.assertRaisesRegex(RuntimeError, "chat logs differ"):
            admin.compare(observations)


class Frames(unittest.TestCase):
    def reader(self, data: bytes) -> admin.Admin:
        ours, theirs = socket.socketpair()
        self.addCleanup(ours.close)
        theirs.sendall(data)
        theirs.close()
        return admin.Admin("peer", ours)

    def test_a_close_between_frames_is_a_close(self) -> None:
        peer = self.reader(bytes((4, 0, admin.PONG, 1)))
        peer.wait_closed()
        self.assertEqual(peer.packets, [bytes((admin.PONG, 1))])

    def test_a_close_inside_a_frame_fails(self) -> None:
        peer = self.reader(bytes((5, 0, admin.PONG)))
        with self.assertRaisesRegex(RuntimeError, "closed inside a frame"):
            peer.wait_closed()

    def test_a_frame_shorter_than_its_header_fails(self) -> None:
        peer = self.reader(bytes((2, 0)))
        with self.assertRaisesRegex(RuntimeError, "frame size 2"):
            peer.wait_closed()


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
