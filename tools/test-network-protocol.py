#!/usr/bin/env python3
"""Bound every wait of a network-protocol session."""

import contextlib
import os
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


# The sync packets that a client of the original received around the held tick of a run: three
# came in one loop, so that it compared its state with the last of them alone.
SYNC_LOG = """NET574 packet false 0 230 28 1ce70000009a0791aa
NET574 packet false 0 231 28 1ce8000000de4288ec
NET574 packet false 0 232 28 1ce9000000f4a33f92
NET574 packet false 0 232 28 1cea0000000ae1ac34
NET574 packet false 0 232 28 1ceb00000032a70e60
NET574 packet false 0 235 28 1cec000000c25d3dbc
NET574 packet false 0 236 28 1ced000000d34d613c"""


class SyncCheckTests(unittest.TestCase):
    def checks(self, log: str, since: int) -> set[int]:
        with stubs() as peers:
            client = peers.start("issuer", log)
            client.wait(log.splitlines()[-1])
            return network_protocol.sync_checks(client, since)

    def test_an_overtaken_sync_packet_is_no_check(self) -> None:
        # Frames 231, 232, 235 and 236: not 233 and 234, nor 237, which may not have run.
        states = {0xAA91079A, 0xEC8842DE, 0x600EA732, 0xBC3D5DC2}
        self.assertEqual(self.checks(SYNC_LOG, 231), states)
        self.assertEqual(self.checks(SYNC_LOG, 233), {0x600EA732, 0xBC3D5DC2})

    def test_a_sync_packet_after_its_frame_is_no_check(self) -> None:
        # The same packets for a client that had run each frame when its packet came.
        late = SYNC_LOG.replace(" 230 28", " 231 28").replace(" 235 28", " 236 28")
        self.assertEqual(self.checks(late, 231), {0xEC8842DE, 0x600EA732})

    def test_the_client_s_desync_line_is_an_error(self) -> None:
        line = "[2026-12-30 05:37:30] dbg: [net:0] Sync error detected"
        self.assertRegex(line, network_protocol.SYNC_ERROR)


if __name__ == "__main__":
    unittest.main()
