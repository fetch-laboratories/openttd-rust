#!/usr/bin/env python3
"""Bound every wait of a network-protocol session."""

import contextlib
import os
import re
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from collections.abc import Generator
from pathlib import Path
from unittest.mock import patch

from simulation import (
    crypto_peer,
    network_protocol,
    network_proxy,
    network_talk,
    savegame,
)
from simulation.network_protocol import Peer, StepExpired
from simulation.network_proxy import PacketLog, ProxySet, ProxyTarget

# A stub peer: prints its lines, then sleeps and ignores every trigger.
STUB = "import sys, time\nprint(sys.argv[1], flush=True)\ntime.sleep(60)\n"


def _remember(peer: Peer, line: str) -> None:
    with peer.condition:
        peer.received.append(line)
        peer.condition.notify_all()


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
    """Packets come from `PacketLog` by exact `kind`, never by text substring (#1710)."""

    def test_a_packet_of_another_type_is_not_counted(self) -> None:
        with stubs() as peers:
            peer = peers.start("issuer", "ready")
            log = PacketLog()
            peer.attach_packet_log(log)
            log.record("issuer", "s2c", bytes((20, 0x7B, 0x01, 0, 0)))
            log.record("issuer", "s2c", bytes((26, 0xA0, 0x01, 0, 0, 0xA0, 0x01, 0, 0)))
            log.record(
                "issuer", "s2c", bytes((32, 3, 1, 0, 0, 0, 0)) + b"server to all\0"
            )
            self.assertEqual(peer.count_packets(32), 1)
            self.assertEqual(peer.count_packets(20), 1)
            self.assertEqual(peer.wait_packet(32), 2)
            self.assertEqual(peer.packet_cursor(), 3)

    def test_a_wait_or_count_by_a_packet_marker_is_refused(self) -> None:
        with stubs() as peers:
            peer = peers.start("issuer", "ready")
            for marker in (" 32 20", "23 17"):
                with self.assertRaisesRegex(ValueError, "use wait_packet"):
                    peer.wait(marker)
                with self.assertRaisesRegex(ValueError, "use wait_packet"):
                    peer.count(marker)
            self.assertEqual(peer.lines, [])

    def test_wait_packet_wakes_on_arrival_and_aborts_on_failure_line(self) -> None:
        with stubs() as peers:
            peer = peers.start("issuer", "status = CONNECTING")
            log = PacketLog()
            peer.attach_packet_log(log)
            threading.Timer(
                0.05, log.record, args=("issuer", "s2c", bytes((23,)))
            ).start()
            self.assertEqual(peer.wait_packet(23), 0)

        with stubs() as peers:
            peer = peers.start("issuer", "Receive_SERVER_ERROR(): error=7")
            peer.attach_packet_log(PacketLog())
            with self.assertRaisesRegex(RuntimeError, "Receive_SERVER_ERROR"):
                peer.wait_packet(23, failure=network_protocol.JOIN_FAILURE)


class SessionTests(unittest.TestCase):
    def test_a_peer_that_never_connects_ends_the_session_cleanup_included(
        self,
    ) -> None:
        texts = {
            "server": "Network revision name: 15.3\nNET574 ready server",
            "issuer": "CONNECTING",
        }
        started = time.monotonic()
        with stubs() as peers:

            def start(*args: object, **_: object) -> Peer:
                folder = Path(str(args[1]))
                name = folder.name
                peer = peers.start(name, texts[name])
                if name == "server":
                    (folder / "openttd.cfg").write_text(
                        "[version]\nversion_number = 1F380000\n"
                    )
                return peer

            with (
                patch.object(network_protocol, "start", side_effect=start),
                patch.object(network_protocol, "await_authorized_key"),
                patch.object(
                    network_protocol.core, "game_slot", contextlib.nullcontext
                ),
                patch.object(network_protocol, "observe_discovery", return_value=[]),
                patch.object(network_protocol, "observe_ban", return_value=[]),
                self.assertRaisesRegex(
                    StepExpired, "issuer: missing Client::status = ACTIVE of 1"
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


class CompareMixedSavesTests(unittest.TestCase):
    """Exercise `compare_mixed_saves` through real `core.compare_saves` using the real checked-in
    `migration/saves/padhattan-ridge-2000.sav` and a real OpenTTD-written `GLOG[1]` load row."""

    REAL_SAVE = (
        Path(__file__).resolve().parents[1] / "migration/saves/padhattan-ridge-2000.sav"
    )
    # Verbatim 71-byte GLOG[1] element emitted by OpenTTD when loading `padhattan-ridge-2000.sav`
    # (`at=1` GLAT_LOAD, `tick=298286`, `action[0]/ct=1` GLCT_REVISION, `slver=362`).
    REAL_LOAD_ROW = bytes.fromhex(
        "010000000000048d2e01010001296d6266353636353635633162313331623839"
        "65356164636134643939343038323865336464663030321f306d64016a020000"
        "00000000000000"
    )
    LOAD_TICK = 298286

    @classmethod
    def _with_glog_rows(cls, base_raw: bytes, extra_rows: list[bytes]) -> bytes:
        """Append `extra_rows` right before the `0x00` table terminator of `GLOG`."""
        glog_end = savegame.parse_save(base_raw)["GLOG"]["span"][1]
        appended = b"".join(savegame.gamma(len(row) + 1) + row for row in extra_rows)
        return base_raw[: glog_end - 1] + appended + base_raw[glog_end - 1 :]

    def test_accepts_only_single_client_load_revision_row_at_load_tick(self) -> None:
        base_raw = savegame.uncompressed(self.REAL_SAVE.read_bytes())
        row1 = self.REAL_LOAD_ROW
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            server = root / "server.sav"
            client = root / "client.sav"
            server.write_bytes(base_raw)
            client.write_bytes(self._with_glog_rows(base_raw, [row1]))
            network_protocol.compare_mixed_saves(
                server, client, load_tick=self.LOAD_TICK
            )

            # Identical saves (no GLOG[1]) fail.
            with self.assertRaisesRegex(RuntimeError, "semantic worlds differ"):
                network_protocol.compare_mixed_saves(
                    server, server, load_tick=self.LOAD_TICK
                )

            # Extra non-GLOG chunk diff (DATE byte mutated on the real save) fails.
            mixed = self._with_glog_rows(base_raw, [row1])
            date_span = savegame.parse_save(mixed)["DATE"]["span"]
            extra_raw = bytearray(mixed)
            extra_raw[date_span[1] - 2] ^= 1
            extra_client = root / "extra-date.sav"
            extra_client.write_bytes(bytes(extra_raw))
            with self.assertRaisesRegex(RuntimeError, "semantic worlds differ"):
                network_protocol.compare_mixed_saves(
                    server, extra_client, load_tick=self.LOAD_TICK
                )

            # Single-field mutations of the real GLOG[1] row all fail:
            # byte 0 = at, bytes 1..9 = tick (u64 BE), byte 9 = len(action), byte 10 = action[0]/ct,
            # bytes 58..60 = revision.slver (u16 BE, 0x016a = 362).
            bad_tick = row1[:1] + struct.pack(">Q", 999) + row1[9:]
            bad_at = bytes((2,)) + row1[1:]
            bad_ct = row1[:10] + bytes((2,)) + row1[11:]
            extra_action = row1[:9] + bytes((2,)) + row1[10:] + row1[10:]
            slver_pos = row1.index(struct.pack(">H", 362))
            bad_slver = (
                row1[:slver_pos] + struct.pack(">H", 363) + row1[slver_pos + 2 :]
            )
            bad_cases = (
                ("wrong-tick", [bad_tick]),
                ("wrong-at", [bad_at]),
                ("wrong-ct", [bad_ct]),
                ("extra-action", [extra_action]),
                ("wrong-slver", [bad_slver]),
                ("extra-row", [row1, row1]),
            )
            for label, extra_rows in bad_cases:
                with self.subTest(label=label):
                    bad = root / f"{label}.sav"
                    bad.write_bytes(self._with_glog_rows(base_raw, extra_rows))
                    with self.assertRaises(RuntimeError):
                        network_protocol.compare_mixed_saves(
                            server, bad, load_tick=self.LOAD_TICK
                        )


def _wire_frame(payload: bytes, cipher: crypto_peer.Aead | None = None) -> bytes:
    if cipher is not None:
        ciphertext, mac = cipher.write(payload)
        return struct.pack("<H", 18 + len(ciphertext)) + mac + ciphertext
    return struct.pack("<H", 2 + len(payload)) + payload


def _read_wire_frame(
    sock: socket.socket, cipher: crypto_peer.Aead | None = None
) -> bytes:
    raw = network_proxy._read_packet(sock, lambda: cipher)
    assert raw is not None
    return raw


class NetworkProxyTests(unittest.TestCase):
    """Exercise `network_proxy.py`: auth, revision rewrite, MAP_DONE, injection, SyncGate, teardown."""

    def _start_server(self) -> tuple[socket.socket, int]:
        sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.bind(("127.0.0.1", 0))
        sock.listen(4)
        self.addCleanup(sock.close)
        return sock, sock.getsockname()[1]

    def _handshake(
        self,
        client_sock: socket.socket,
        server_sock: socket.socket,
        method: int,
        passwords: tuple[bytes, bytes] = (b"", b""),
        client_secret: bytes = bytes(range(50, 82)),
    ) -> tuple[
        tuple[crypto_peer.Aead, crypto_peer.Aead] | None,
        tuple[crypto_peer.Aead, crypto_peer.Aead] | None,
    ]:
        password, client_password = passwords
        server_secret = bytes(range(10, 42))
        server_pub = crypto_peer.public_key(server_secret)
        server_nonce = bytes(range(24))

        server_sock.sendall(
            _wire_frame(
                bytes((network_proxy.AUTH_REQUEST, method)) + server_pub + server_nonce
            )
        )
        req = _read_wire_frame(client_sock)
        self.assertEqual(req[0], network_proxy.AUTH_REQUEST)
        self.assertEqual(req[1], method)
        body, client_keys = crypto_peer.auth_response(
            client_secret, req[2:34], req[34:58], client_password
        )
        client_sock.sendall(_wire_frame(bytes((network_proxy.AUTH_RESPONSE,)) + body))
        up_resp = _read_wire_frame(server_sock)
        self.assertEqual(up_resp[0], network_proxy.AUTH_RESPONSE)
        server_keys = crypto_peer.auth_verify(
            server_secret, server_pub, server_nonce, up_resp[1:], password
        )
        if server_keys is None:
            return None, None
        enc_nonce = bytes(range(100, 124))
        server_sock.sendall(
            _wire_frame(bytes((network_proxy.ENABLE_ENCRYPTION,)) + enc_nonce)
        )
        enc_pkt = _read_wire_frame(client_sock)
        self.assertEqual(enc_pkt, bytes((network_proxy.ENABLE_ENCRYPTION,)) + enc_nonce)
        client_ciphers = (
            crypto_peer.Aead(client_keys[0], enc_nonce),
            crypto_peer.Aead(client_keys[1], enc_nonce),
        )
        server_ciphers = (
            crypto_peer.Aead(server_keys[0], enc_nonce),
            crypto_peer.Aead(server_keys[1], enc_nonce),
        )
        return client_ciphers, server_ciphers

    def test_join_rewrite_pake_auth_map_done_hold_and_command_injection(self) -> None:
        listener, port = self._start_server()
        auth_secret = bytes(range(1, 33))
        proxies = ProxySet(
            ProxyTarget(
                "127.0.0.1",
                port,
                auth_secret,
                server_revision=("15.3-server", 0x1F380000),
                listen_host="127.0.0.1",
            )
        )
        self.addCleanup(proxies.close, 2.0)
        proxies.server_password = b"door574"
        proxy = proxies.add("joiner", hold_map_done=True)

        client = socket.create_connection((proxy.host, proxy.port), timeout=5.0)
        self.addCleanup(client.close)
        server, _ = listener.accept()
        self.addCleanup(server.close)
        client.settimeout(5.0)
        server.settimeout(5.0)

        # CLIENT_JOIN revision rewrite.
        client.sendall(
            _wire_frame(
                bytes((network_proxy.CLIENT_JOIN,))
                + b"cand-rev\0"
                + struct.pack("<I", 0x1F300000)
            )
        )
        joined = _read_wire_frame(server)
        self.assertEqual(
            joined,
            bytes((network_proxy.CLIENT_JOIN,))
            + b"15.3-server\0"
            + struct.pack("<I", 0x1F380000),
        )

        # Wrong PAKE password fails server-side auth_verify; right password succeeds.
        self.assertEqual(
            self._handshake(
                client,
                server,
                network_proxy.AUTH_PAKE,
                (b"door574", b"wrong"),
            ),
            (None, None),
        )
        c_ciphers, s_ciphers = self._handshake(
            client,
            server,
            network_proxy.AUTH_PAKE,
            (b"door574", b"door574"),
        )
        assert c_ciphers is not None and s_ciphers is not None
        _c_send, c_recv = c_ciphers
        s_recv, s_send = s_ciphers

        # MAP_DONE is recorded in s2c immediately and held until release_map_done().
        server.sendall(_wire_frame(bytes((network_proxy.MAP_DONE,)), s_send))
        deadline = time.monotonic() + 2.0
        while (
            proxy.s2c.count(network_proxy.MAP_DONE) < 1 and time.monotonic() < deadline
        ):
            time.sleep(0.01)
        self.assertEqual(proxy.s2c.count(network_proxy.MAP_DONE), 1)
        client.settimeout(0.1)
        with self.assertRaises(TimeoutError):
            client.recv(16)
        client.settimeout(5.0)
        proxy.release_map_done(lambda: False, 2.0)
        self.assertEqual(
            _read_wire_frame(client, c_recv), bytes((network_proxy.MAP_DONE,))
        )

        # Command injection encrypts and delivers PACKET_CLIENT_COMMAND to the server.
        sent = proxy.inject_client_command(0, 63, b"Protocol574_0\0", 14)
        self.assertEqual(_read_wire_frame(server, s_recv), sent)
        self.assertEqual(proxy.c2s.packets(network_proxy.CLIENT_COMMAND), [sent])
        self.assertEqual(
            proxies.server_log.packets(network_proxy.CLIENT_COMMAND), [sent]
        )

    def test_step_one_prearmed_drain_probe_and_corrupt_hold(self) -> None:
        listener, port = self._start_server()
        proxies = ProxySet(
            ProxyTarget("127.0.0.1", port, bytes(range(1, 33)), listen_host="127.0.0.1")
        )
        self.addCleanup(proxies.close, 2.0)
        proxy = proxies.add("issuer")

        client = socket.create_connection((proxy.host, proxy.port), timeout=5.0)
        self.addCleanup(client.close)
        server, _ = listener.accept()
        self.addCleanup(server.close)
        client.settimeout(5.0)
        server.settimeout(5.0)

        c_ciphers, s_ciphers = self._handshake(
            client, server, network_proxy.AUTH_KEY_EXCHANGE_ONLY
        )
        assert c_ciphers is not None and s_ciphers is not None
        _c_send, c_recv = c_ciphers
        _s_recv, s_send = s_ciphers

        # Pre-arm STEP_ONE(5) BEFORE server sends coalesced frames 5, 6, 7.
        proxy.arm_sync_gate(5)
        batch = b"".join(
            _wire_frame(
                bytes((network_proxy.SERVER_FRAME,)) + struct.pack("<I", f), s_send
            )
            + _wire_frame(
                bytes((network_proxy.SERVER_SYNC,)) + struct.pack("<II", f, 0x100 + f),
                s_send,
            )
            for f in (5, 6, 7)
        )
        server.sendall(batch)

        self.assertEqual(proxy.wait_gated_frame(None, 2.0), 5)
        self.assertEqual(
            _read_wire_frame(client, c_recv),
            bytes((network_proxy.SERVER_FRAME,)) + struct.pack("<I", 5),
        )
        self.assertEqual(
            _read_wire_frame(client, c_recv),
            bytes((network_proxy.SERVER_SYNC,)) + struct.pack("<II", 5, 0x105),
        )
        # FRAME(6) is held until release_probe_frame().
        client.settimeout(0.1)
        with self.assertRaises(TimeoutError):
            client.recv(16)
        client.settimeout(5.0)

        # Probe sends FRAME(6) followed by the unrecorded SERVER_MOVE sentinel (SYNC(6) stays held).
        proxy.release_probe_frame()
        self.assertEqual(
            _read_wire_frame(client, c_recv),
            bytes((network_proxy.SERVER_FRAME,)) + struct.pack("<I", 6),
        )
        self.assertEqual(
            _read_wire_frame(client, c_recv),
            bytes((network_proxy.SERVER_MOVE,))
            + struct.pack(
                "<IB",
                network_proxy.SYNC_PROBE_CLIENT_BASE | 5,
                network_proxy.SYNC_PROBE_COMPANY,
            ),
        )
        self.assertEqual(proxy.s2c.count(network_proxy.SERVER_MOVE), 0)
        client.settimeout(0.1)
        with self.assertRaises(TimeoutError):
            client.recv(16)
        client.settimeout(5.0)

        # Advancing gate to 7 delivers [SYNC(6), FRAME(7), SYNC(7)].
        proxy.advance_sync_gate(7)
        self.assertEqual(proxy.wait_gated_frame(5, 2.0), 7)
        self.assertEqual(
            _read_wire_frame(client, c_recv),
            bytes((network_proxy.SERVER_SYNC,)) + struct.pack("<II", 6, 0x106),
        )
        self.assertEqual(
            _read_wire_frame(client, c_recv),
            bytes((network_proxy.SERVER_FRAME,)) + struct.pack("<I", 7),
        )
        self.assertEqual(
            _read_wire_frame(client, c_recv),
            bytes((network_proxy.SERVER_SYNC,)) + struct.pack("<II", 7, 0x107),
        )

        # Switch to CORRUPT_AND_HOLD: frame 8's seed is inverted and frame 9 stays held.
        proxy.arm_corrupt_sync(8)
        server.sendall(
            _wire_frame(
                bytes((network_proxy.SERVER_FRAME,)) + struct.pack("<I", 8), s_send
            )
            + _wire_frame(
                bytes((network_proxy.SERVER_SYNC,)) + struct.pack("<II", 8, 0x12345678),
                s_send,
            )
            + _wire_frame(
                bytes((network_proxy.SERVER_FRAME,)) + struct.pack("<I", 9), s_send
            )
        )
        self.assertEqual(proxy.wait_corrupted_frame(None, 2.0), 8)
        self.assertEqual(
            _read_wire_frame(client, c_recv),
            bytes((network_proxy.SERVER_FRAME,)) + struct.pack("<I", 8),
        )
        self.assertEqual(
            _read_wire_frame(client, c_recv),
            bytes((network_proxy.SERVER_SYNC,))
            + struct.pack("<II", 8, 0x12345678 ^ 0xFFFFFFFF),
        )
        client.settimeout(0.1)
        with self.assertRaises(TimeoutError):
            client.recv(16)

        # ProxySet.close() unwinds mid-hold cleanly without lingering threads.
        started = time.monotonic()
        self.assertEqual(proxies.close(2.0), [])
        self.assertLess(time.monotonic() - started, 2.0)

    def test_await_sync_retries_inside_flushed_window_after_missed_first_sync(
        self,
    ) -> None:
        listener, port = self._start_server()
        proxies = ProxySet(
            ProxyTarget("127.0.0.1", port, bytes(range(1, 33)), listen_host="127.0.0.1")
        )
        self.addCleanup(proxies.close, 2.0)
        proxy = proxies.add("issuer")

        client = socket.create_connection((proxy.host, proxy.port), timeout=5.0)
        self.addCleanup(client.close)
        server, _ = listener.accept()
        self.addCleanup(server.close)
        client.settimeout(5.0)
        server.settimeout(5.0)

        c_ciphers, s_ciphers = self._handshake(
            client, server, network_proxy.AUTH_KEY_EXCHANGE_ONLY
        )
        assert c_ciphers is not None and s_ciphers is not None
        _c_send, c_recv = c_ciphers
        _s_recv, s_send = s_ciphers

        # Pre-arm STEP_ONE(5) and flush ONLY H+1..H+4 (frames 5..8), simulating hold #2 at H+5=9.
        first = 5
        proxy.arm_sync_gate(first)
        flushed = range(first, first + network_protocol.SECOND_HOLD - 1)
        self.assertEqual(list(flushed), [5, 6, 7, 8])
        server.sendall(
            b"".join(
                _wire_frame(
                    bytes((network_proxy.SERVER_FRAME,)) + struct.pack("<I", f), s_send
                )
                + _wire_frame(
                    bytes((network_proxy.SERVER_SYNC,))
                    + struct.pack("<II", f, 0x100 + f),
                    s_send,
                )
                for f in flushed
            )
        )

        # Real Peer driving real `await_sync`: attempt 1 (frame 5) logs a split-read miss on
        # probe 6, so `await_sync` must retry on frame 7 and confirm with probe 8 inside `flushed`.
        with tempfile.TemporaryDirectory() as folder:
            stubs = StubPeers(Path(folder), step=3)
            try:
                peer = stubs.start("issuer", "started")
                peer.proxy = proxy

                def emulate_client() -> None:
                    # Frame 5 + SYNC(5) arrive -> synced 5.
                    self.assertEqual(
                        _read_wire_frame(client, c_recv)[0], network_proxy.SERVER_FRAME
                    )
                    self.assertEqual(
                        _read_wire_frame(client, c_recv)[0], network_proxy.SERVER_SYNC
                    )
                    _remember(peer, "NET574 synced 5")
                    # Probe FRAME(6) + sentinel -> split-read missed 5, confirmed 5.
                    self.assertEqual(
                        _read_wire_frame(client, c_recv)[0], network_proxy.SERVER_FRAME
                    )
                    self.assertEqual(
                        _read_wire_frame(client, c_recv)[0], network_proxy.SERVER_MOVE
                    )
                    _remember(peer, "Missed frame for sync-test: 5 / 6")
                    _remember(peer, "NET574 confirmed 5")
                    # Retry advances gate to 7: SYNC(6), FRAME(7), SYNC(7) arrive -> synced 7.
                    self.assertEqual(
                        _read_wire_frame(client, c_recv)[0], network_proxy.SERVER_SYNC
                    )
                    self.assertEqual(
                        _read_wire_frame(client, c_recv)[0], network_proxy.SERVER_FRAME
                    )
                    self.assertEqual(
                        _read_wire_frame(client, c_recv)[0], network_proxy.SERVER_SYNC
                    )
                    _remember(peer, "NET574 synced 7")
                    # Probe FRAME(8) + sentinel -> clean confirmation on 7 (frame 9 never needed!).
                    self.assertEqual(
                        _read_wire_frame(client, c_recv)[0], network_proxy.SERVER_FRAME
                    )
                    self.assertEqual(
                        _read_wire_frame(client, c_recv)[0], network_proxy.SERVER_MOVE
                    )
                    _remember(peer, "NET574 confirmed 7")

                worker = threading.Thread(target=emulate_client, daemon=True)
                worker.start()
                network_protocol.await_sync(peer, flushed, 1)
                worker.join(2.0)
                self.assertFalse(worker.is_alive())
            finally:
                stubs.close()

    def test_authorized_key_rejects_mismatched_client_public_key(self) -> None:
        listener, port = self._start_server()
        expected_secret = bytes(range(1, 33))
        wrong_secret = bytes(range(90, 122))
        proxies = ProxySet(
            ProxyTarget("127.0.0.1", port, expected_secret, listen_host="127.0.0.1")
        )
        self.addCleanup(proxies.close, 2.0)
        proxy = proxies.add("guest")

        # 1. A client ignoring client_secret_key and sending a fresh key is rejected.
        client_bad = socket.create_connection((proxy.host, proxy.port), timeout=5.0)
        self.addCleanup(client_bad.close)
        server_bad, _ = listener.accept()
        self.addCleanup(server_bad.close)
        client_bad.settimeout(5.0)
        server_bad.settimeout(5.0)
        self.assertEqual(
            self._handshake(
                client_bad,
                server_bad,
                network_proxy.AUTH_AUTHORIZED_KEY,
                client_secret=wrong_secret,
            ),
            (None, None),
        )
        self.assertIsNone(proxy.last_client_auth())

        # 2. A client authenticating with the expected authorized key succeeds and is recorded.
        client_ok = socket.create_connection((proxy.host, proxy.port), timeout=5.0)
        self.addCleanup(client_ok.close)
        server_ok, _ = listener.accept()
        self.addCleanup(server_ok.close)
        client_ok.settimeout(5.0)
        server_ok.settimeout(5.0)
        c_ciphers, s_ciphers = self._handshake(
            client_ok,
            server_ok,
            network_proxy.AUTH_AUTHORIZED_KEY,
            client_secret=expected_secret,
        )
        self.assertIsNotNone(c_ciphers)
        self.assertIsNotNone(s_ciphers)
        self.assertEqual(
            proxy.last_client_auth(),
            (
                network_proxy.AUTH_AUTHORIZED_KEY,
                crypto_peer.public_key(expected_secret),
            ),
        )

    def test_packet_log_wait_count_waits_for_delayed_client_quit(self) -> None:
        log = PacketLog()
        self.assertFalse(log.wait_count(40, 1, 0.05))

        def deliver() -> None:
            time.sleep(0.05)
            log.record("leaver", "c2s", bytes((40,)))

        worker = threading.Thread(target=deliver, daemon=True)
        worker.start()
        self.assertTrue(log.wait_count(40, 1, 1.0))
        worker.join(1.0)

    def test_talk_act_correlates_client_id_and_company_against_pre_action_baseline(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as folder:
            stubs = StubPeers(Path(folder), step=3)
            try:
                server = stubs.start("server", "started")
                issuer = stubs.start("issuer", "started")
                joiner = stubs.start("joiner", "started")
                for peer in (server, issuer, joiner):
                    peer.attach_packet_log(PacketLog())
                talk = network_talk.Talk(server, issuer, joiner)
                assert issuer.packet_log is not None

                # Pre-action in-flight CLIENT_INFO for (10, 0) is already in the proxy log, NOT yet
                # logged by issuer's handler, plus an unrelated client 99 update.
                info_10_0 = (
                    bytes((network_talk.CLIENT_INFO,))
                    + struct.pack("<IB", 10, 0)
                    + b"a\0k\0"
                )
                info_99_0 = (
                    bytes((network_talk.CLIENT_INFO,))
                    + struct.pack("<IB", 99, 0)
                    + b"b\0k\0"
                )
                issuer.packet_log.record("issuer", "s2c", info_10_0)
                issuer.packet_log.record("issuer", "s2c", info_99_0)

                from concurrent.futures import ThreadPoolExecutor

                def run_act() -> None:
                    with patch.object(issuer, "trigger", return_value=1):
                        talk.act(
                            issuer,
                            "name x",
                            (issuer, network_talk.CLIENT_INFO, 1, 10, 0),
                        )

                with ThreadPoolExecutor(max_workers=1) as pool:
                    future = pool.submit(run_act)
                    time.sleep(0.05)
                    _remember(issuer, "NET574 action 1")
                    # 1. Handler processes the pre-action unrelated client 99 and in-flight 1st (10, 0):
                    #    act() MUST stay blocked until the 2nd (10, 0) packet AND its 2nd handler log arrive.
                    _remember(
                        issuer,
                        "Client::Receive_SERVER_CLIENT_INFO(): client_id=99, playas=0",
                    )
                    _remember(
                        issuer,
                        "Client::Receive_SERVER_CLIENT_INFO(): client_id=10, playas=0",
                    )
                    issuer.packet_log.record("issuer", "s2c", info_10_0)
                    time.sleep(0.08)
                    self.assertFalse(
                        future.done(), "act() returned before 2nd (10, 0) handler log"
                    )
                    # 2. Handler applies the new (10, 0) packet -> act() completes immediately.
                    _remember(
                        issuer,
                        "Client::Receive_SERVER_CLIENT_INFO(): client_id=10, playas=0",
                    )
                    future.result(timeout=1.0)
            finally:
                stubs.close()

    def test_release_map_done_times_out_when_peer_exits_and_close_cancels_mid_hold(
        self,
    ) -> None:
        listener, port = self._start_server()
        proxies = ProxySet(
            ProxyTarget("127.0.0.1", port, bytes(range(1, 33)), listen_host="127.0.0.1")
        )
        proxy = proxies.add("joiner", hold_map_done=True)
        with self.assertRaisesRegex(TimeoutError, "joiner: map release not read"):
            proxy.release_map_done(lambda: True, 0.5)

        client = socket.create_connection((proxy.host, proxy.port), timeout=5.0)
        self.addCleanup(client.close)
        server, _ = listener.accept()
        self.addCleanup(server.close)
        server.sendall(_wire_frame(bytes((network_proxy.MAP_DONE,))))
        deadline = time.monotonic() + 2.0
        while (
            proxy.s2c.count(network_proxy.MAP_DONE) < 1 and time.monotonic() < deadline
        ):
            time.sleep(0.01)
        started = time.monotonic()
        self.assertEqual(proxies.close(2.0), [])
        self.assertLess(time.monotonic() - started, 2.0)


if __name__ == "__main__":
    unittest.main()
