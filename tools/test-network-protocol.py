#!/usr/bin/env python3
"""Bound every wait of a network-protocol session."""

import contextlib
import os
import re
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from collections.abc import Generator
from pathlib import Path
from unittest.mock import patch

from simulation import network_protocol
from simulation.network_protocol import Peer, StepExpired

# A stub peer: prints its lines, then sleeps and ignores every trigger.
STUB = "import sys, time\nprint(sys.argv[1], flush=True)\ntime.sleep(60)\n"


class StubPeers:
    """Stub processes as peers, each in its own folder, with a short step."""

    def __init__(self, root: Path, step: int = 1) -> None:
        self.root = root
        self.timeout = step
        self.peers: list[Peer] = []

    def start(self, name: str, text: str, command: list[str] | None = None) -> Peer:
        folder = self.root / name
        folder.mkdir()
        process = subprocess.Popen(
            command or [sys.executable, "-c", STUB, text],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            start_new_session=True,
        )
        peer = Peer(process, folder, self.timeout)
        self.peers.append(peer)
        return peer

    def close(self) -> None:
        for peer in self.peers:
            # The whole session: a child that holds the log open ends with it.
            with contextlib.suppress(ProcessLookupError):
                os.killpg(peer.process.pid, signal.SIGKILL)
            peer.process.wait()
            if peer.process.stdin is not None:
                peer.process.stdin.close()
            peer.reader.join(5)


@contextlib.contextmanager
def stubs(step: int = 1) -> Generator[StubPeers]:
    with tempfile.TemporaryDirectory() as directory:
        found = StubPeers(Path(directory), step)
        try:
            yield found
        finally:
            found.close()


class StepLimitTests(unittest.TestCase):
    def test_a_missing_marker_fails_within_the_step_limit(self) -> None:
        # The per-game timeout is 1,200 seconds; the wait ends at the step limit.
        with stubs() as peers, patch.object(network_protocol, "STEP_LIMIT", 1):
            peers.timeout = 1200
            issuer = peers.start("issuer", "status = CONNECTING")
            started = time.monotonic()
            with self.assertRaises(StepExpired) as raised:
                issuer.wait("NET574 ready issuer", 2)
            self.assertLess(time.monotonic() - started, 10)
        message = str(raised.exception)
        for part in ("issuer", "NET574 ready issuer of 2", "status = CONNECTING"):
            self.assertIn(part, message)

    def test_the_invalid_admission_has_one_deadline_for_every_receive(self) -> None:
        # A server that sends its four bytes 0.45 s apart, past a one-second step.
        listener = socket.socket()
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        port = listener.getsockname()[1]

        def answer() -> None:
            connection, _ = listener.accept()
            with connection:
                connection.recv(3)
                for byte in (4, 0, 3, 7):
                    time.sleep(0.45)
                    with contextlib.suppress(OSError):
                        connection.sendall(bytes((byte,)))

        thread = threading.Thread(target=answer, daemon=True)
        thread.start()
        with stubs() as peers:
            server = peers.start("server", "NET574 ready server")
            started = time.monotonic()
            with self.assertRaisesRegex(StepExpired, "invalid admission: no full"):
                network_protocol.invalid_admission(server, "127.0.0.1", port)
            self.assertLess(time.monotonic() - started, 1.5)
        listener.close()

    def test_a_joiner_that_has_exited_does_not_block_its_release(self) -> None:
        with stubs() as peers:
            joiner = peers.start("joiner", "gone", [sys.executable, "-c", "pass"])
            os.mkfifo(joiner.folder / "map-release")
            joiner.process.wait()
            started = time.monotonic()
            with self.assertRaisesRegex(StepExpired, "joiner: map release not read"):
                joiner.release()
            self.assertLess(time.monotonic() - started, 10)

    def test_a_peer_that_ignores_its_exit_trigger_fails_within_the_step(self) -> None:
        with stubs() as peers:
            issuer = peers.start("issuer", "NET574 saved x")
            with self.assertRaisesRegex(StepExpired, "issuer: no exit within 1 s"):
                issuer.finish()

    def test_a_log_held_open_after_kill_is_reported_not_awaited(self) -> None:
        # A child keeps the pipe open after its parent is killed.
        held = [
            sys.executable,
            "-c",
            "import subprocess, sys, time\n"
            "subprocess.Popen(['sleep', '5'])\nprint('up', flush=True)\ntime.sleep(60)",
        ]
        with stubs() as peers:
            peer = peers.start("joiner", "", held)
            peer.wait("up")
            started = time.monotonic()
            problems = network_protocol.clean_up([peer])
            self.assertLess(time.monotonic() - started, 4)
        self.assertEqual(len(problems), 1)
        self.assertIn("joiner: log still open", problems[0])
        # Behind another failure, the cleanup problem stays in the reported text.
        with stubs() as peers:
            peer = peers.start("joiner", "", held)
            peer.wait("up")
            error = network_protocol.failure(RuntimeError("missing marker"), [peer])
        self.assertIn("missing marker; cleanup: joiner: log still open", str(error))


class LogViewTests(unittest.TestCase):
    """A step reads a peer's log only as far as its own waits on that peer went (#1705)."""

    LINES = ["one", "packet 10", "two", "packet 10", "three"]
    SCRIPT = (
        "import sys, time\n"
        "print('\\n'.join(sys.argv[1:]), flush=True)\n"
        "time.sleep(int(sys.stdin.readline() or 0))\n"
    )

    def start(self, peers: StubPeers, name: str) -> Peer:
        peer = peers.start(name, "", [sys.executable, "-c", self.SCRIPT, *self.LINES])
        # Every line is received before the first wait.
        with peer.condition:
            peer.condition.wait_for(lambda: len(peer.received) == len(self.LINES), 5)
        return peer

    def test_a_wait_shows_the_log_up_to_the_line_that_it_found(self) -> None:
        with stubs() as peers:
            peer = self.start(peers, "guest")
            self.assertEqual(peer.lines, [])
            self.assertEqual(peer.wait("packet 10"), 1)
            self.assertEqual(peer.lines, self.LINES[:2])
            # A count reads what was received, for a baseline, and shows nothing.
            self.assertEqual(peer.count("packet 10"), 2)
            self.assertEqual(peer.lines, self.LINES[:2])
            self.assertEqual(peer.wait("packet 10", 2), 3)
            self.assertEqual(peer.lines, self.LINES[:4])
            # An earlier line leaves the log where it is.
            self.assertEqual(peer.wait("one"), 0)
            self.assertEqual(peer.lines, self.LINES[:4])

    def test_a_wait_on_one_peer_shows_nothing_of_another(self) -> None:
        with stubs() as peers:
            server, guest = self.start(peers, "server"), self.start(peers, "guest")
            server.wait("three")
            self.assertEqual(server.lines, self.LINES)
            self.assertEqual(guest.lines, [])

    def test_a_dismissed_line_and_those_before_it_are_no_failure(self) -> None:
        with stubs() as peers:
            peer = self.start(peers, "server")
            peer.dismiss("packet 10")
            self.assertEqual(peer.checked, 2)
            with self.assertRaisesRegex(RuntimeError, "server: packet 10 before three"):
                peer.wait("three", failure=re.compile("packet"))

    def test_the_whole_log_shows_once_joined_sees_the_reader_end(self) -> None:
        with stubs() as peers:
            peer = self.start(peers, "joiner")
            assert peer.process.stdin is not None
            peer.process.stdin.write("0\n")
            peer.process.stdin.close()
            peer.process.wait(5)
            self.assertTrue(peer.joined())
            self.assertEqual(peer.lines, self.LINES)


class PacketWaitTests(unittest.TestCase):
    """A packet is found by its type field, never by a part of its line (#1710)."""

    # The issuer of merge-queue run 52207000361 (#1626), in this order: SERVER_MAP_BEGIN (20)
    # in frame 32, which " 32 20" also matched, then the chat (32) that the step waited for.
    LINES = [
        "NET574 packet false 0 32 20 147b010000",
        "NET574 packet false 0 416 26 1aa0010000a0010000",
        "NET574 packet false 0 416 32 2003010000000073657276657220746f20616c6c00",
    ]

    def start(self, peers: StubPeers) -> Peer:
        script = "import sys, time\nprint('\\n'.join(sys.argv[1:]), flush=True)\ntime.sleep(5)"
        peer = peers.start("issuer", "", [sys.executable, "-c", script, *self.LINES])
        with peer.condition:
            peer.condition.wait_for(lambda: len(peer.received) == len(self.LINES), 5)
        return peer

    def test_a_packet_of_another_type_in_that_frame_is_not_counted(self) -> None:
        with stubs() as peers:
            peer = self.start(peers)
            # The old marker counted two chats here, one of them the map's beginning.
            self.assertEqual(sum(" 32 20" in line for line in self.LINES), 2)
            self.assertEqual(peer.count_packets(32), 1)
            self.assertEqual(peer.count_packets(20), 1)
            self.assertEqual(peer.wait_packet(32), 2)
            self.assertEqual(peer.lines, self.LINES)

    def test_a_wait_or_count_by_a_packet_marker_is_refused(self) -> None:
        with stubs() as peers:
            peer = self.start(peers)
            for marker in (" 32 20", "23 17"):
                with self.assertRaisesRegex(ValueError, "use wait_packet"):
                    peer.wait(marker)
                with self.assertRaisesRegex(ValueError, "use wait_packet"):
                    peer.count(marker)
            self.assertEqual(peer.lines, [])

    def test_the_line_of_another_kind_is_no_packet(self) -> None:
        self.assertIsNone(Peer.kind_of("NET574 data 11 4096"))
        self.assertIsNone(Peer.kind_of("NET574 action say 32 20"))
        self.assertEqual(Peer.kind_of(self.LINES[0]), 20)


class SessionTests(unittest.TestCase):
    def test_a_peer_that_never_connects_ends_the_session_cleanup_included(
        self,
    ) -> None:
        texts = {
            "server": "NET574 ready server\nNET574 allowed",
            "issuer": "CONNECTING",
        }
        started = time.monotonic()
        with stubs() as peers:

            def start(*args: object, **_: object) -> Peer:
                name = Path(str(args[1])).name
                return peers.start(name, texts[name])

            with (
                patch.object(network_protocol, "start", side_effect=start),
                patch.object(
                    network_protocol.core, "game_slot", contextlib.nullcontext
                ),
                patch.object(network_protocol, "observe_discovery", return_value=[]),
                patch.object(network_protocol, "observe_ban", return_value=[]),
                self.assertRaisesRegex(
                    StepExpired, "issuer: missing NET574 ready issuer of 1"
                ),
            ):
                network_protocol.session(
                    {"reference": Path("r"), "candidate": Path("c")},
                    Path("source.sav"),
                    peers.root,
                    "reference",
                    1,
                    {},
                )
            self.assertLess(time.monotonic() - started, 10)
            self.assertTrue(
                all(peer.process.poll() is not None for peer in peers.peers)
            )


if __name__ == "__main__":
    unittest.main()
