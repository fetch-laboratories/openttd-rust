#!/usr/bin/env python3
"""Regression checks for the admin-protocol scenario's masks, frames and checks."""

import copy
import datetime
import select
import socket
import struct
import sys
import threading
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from simulation import admin_protocol as admin


def date_packet(day: datetime.date) -> str:
    return (bytes([admin.DATE]) + struct.pack("<I", day.toordinal() + 365)).hex()


CLIENT = "02000000"
GAME_INFO = (b"Named574", b"AdminProtocolEcho")
PONG = f"{admin.PONG:02x}01000000"
QUIT_PACKET = f"{admin.CLIENT_QUIT:02x}{CLIENT}"
ERROR_PACKET = f"{admin.CLIENT_ERROR:02x}{CLIENT}03"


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
            elif value in (admin.SILENT, admin.PONGS):
                record["open"].append(label)
                record["packets"].setdefault(label, []).append("7e01000000")
            elif "," in value:
                record["packets"].setdefault(label, []).extend(
                    f"{int(kind):02x}" for kind in value.split(",")
                )
            else:
                kind, _, count = value.partition("*")
                record["packets"].setdefault(label, []).extend(
                    [f"{int(kind):02x}"] * int(count or 1)
                )
        steps[step] = record
    # The joined client is ID 2: in its join, the poll's reply, its quit and
    # its error (3, connection lost).
    events = steps["client-join"]["packets"]["events"]
    events[events.index(f"{admin.CLIENT_JOIN:02x}")] += CLIENT
    steps["poll-1-client"]["packets"]["polls"] = [
        f"{admin.CLIENT_INFO:02x}{CLIENT}",
        PONG,
    ]
    steps["client-quit"]["packets"]["events"] = [QUIT_PACKET, ERROR_PACKET]
    steps["game-info"]["packets"]["peer"] = [
        (b"\6" + b"".join(GAME_INFO) + bytes((flag, *bytes(9)))).hex()
        for flag in (0, 1, 0)
    ]
    weekly = [f"{admin.COMPANY_ECONOMY:02x}", f"{admin.COMPANY_STATS:02x}"]
    steps["pushes"]["packets"]["pushes"] = [
        date_packet(datetime.date(1950, 1, 29)),
        *weekly,
        date_packet(datetime.date(1950, 2, 1)),
        *weekly,
    ]
    return {
        "steps": steps,
        "debug": {},
        "chat": list(admin.CHATS),
        "client_commands": ["1d0001000000000000"],
        "allow_list": [
            admin.AUTHORIZED_KEY,
            admin.COMPANY_KEY_NONHEX,
            admin.COMPANY_KEY_UPPER,
        ],
    }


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
        self.assertEqual(admin.missing(run), ["poll-2-7: polls:pongs"])

    def test_a_poll_of_an_unknown_id_must_send_only_one_pong(self) -> None:
        for polls in (["67", PONG], [], [PONG, PONG]):
            run = complete()
            run["steps"]["poll-1-3e7"]["packets"]["polls"] = polls
            self.assertEqual(admin.missing(run), ["poll-1-3e7: polls:pongs"])

    def test_the_joined_client_poll_must_answer_once_with_its_id(self) -> None:
        server = f"{admin.CLIENT_INFO:02x}01000000"
        info = f"{admin.CLIENT_INFO:02x}{CLIENT}"
        for polls in (
            [server, PONG],
            [server, info, PONG],
        ):
            run = complete()
            run["steps"]["poll-1-client"]["packets"]["polls"] = polls
            self.assertEqual(
                admin.missing(run),
                ["poll-1-client: not one info for the joined client"],
            )
        for polls in ([info], [info, PONG, PONG]):
            run = complete()
            run["steps"]["poll-1-client"]["packets"]["polls"] = polls
            self.assertEqual(admin.missing(run), ["poll-1-client: not one pong"])

    def test_the_game_info_must_name_the_grf_and_script_and_no_static_grf(
        self,
    ) -> None:
        for text, held in ((GAME_INFO[0], 1), (GAME_INFO[1], 1), (b"Static574", 0)):
            run = complete()
            packets = run["steps"]["game-info"]["packets"]
            packets["peer"] = [
                info.replace(text.hex(), "")
                if held
                else text.hex().join((info[:2], info[2:]))
                for info in packets["peer"]
            ]
            self.assertEqual(admin.missing(run), [f"game-info: {text.decode()}"])

    def test_the_game_info_must_show_the_password_while_it_is_set(self) -> None:
        run = complete()
        packets = run["steps"]["game-info"]["packets"]
        packets["peer"][1] = packets["peer"][0]
        self.assertEqual(admin.missing(run), ["game-info: password flags [0, 0, 0]"])

    def test_masked_game_info_preserves_packet_type_prefix_and_field_checks(
        self,
    ) -> None:
        def build_v6(revision: bytes, use_password: int) -> bytes:
            # GameInfo version 6: type 6, ver 6, storage NST_GRFID_MD5_NAME (1),
            # gs_version (u32) + gs_name\0, grf_count=1 + grfid(4)+md5(16)+name\0,
            # game_date(4) + start_date(4), companies(3), server_name\0, revision\0,
            # tail with use_password at -10.
            return (
                b"\x06\x06\x01"
                + struct.pack("<I", 1)
                + b"AdminProtocolEcho\0"
                + b"\x01"
                + bytes(20)
                + b"Named574\0"
                + bytes(8)
                + bytes(3)
                + b"Admin574\0"
                + revision
                + b"\0"
                + bytes((use_password, *bytes(9)))
            )

        ref_masked = [
            admin.mask_game_info(build_v6(b"15.3", flag)) for flag in (0, 1, 0)
        ]
        cand_masked = [
            admin.mask_game_info(build_v6(b"20270102-rust-gabcdef", flag))
            for flag in (0, 1, 0)
        ]
        self.assertEqual(ref_masked, cand_masked)
        self.assertTrue(
            all(item.startswith("06") and "<revision>" in item for item in ref_masked)
        )
        run = complete()
        run["steps"]["game-info"]["packets"]["peer"] = ref_masked
        self.assertEqual(admin.missing(run), [])
        run["steps"]["game-info"]["packets"]["peer"][1] = ref_masked[0]
        self.assertEqual(admin.missing(run), ["game-info: password flags [0, 0, 0]"])

    def test_client_commands_must_be_present_and_equal(self) -> None:
        run = complete()
        run["client_commands"] = []
        self.assertEqual(admin.missing(run), ["client commands: none"])
        observations = observed(complete())
        observations["candidate"]["client_commands"] = ["1d0002000000000000"]
        with self.assertRaisesRegex(RuntimeError, "client's command packets differ"):
            admin.compare(observations)

    def test_truncated_console_packets_do_not_match_rcon_debug(self) -> None:
        valid = bytes([admin.CONSOLE]) + b"\0".join(admin.RCON_DEBUG) + b"\0"
        self.assertTrue(admin.is_rcon_debug(valid))
        for packet in (
            b"",
            bytes([admin.CONSOLE]),
            bytes([admin.CONSOLE]) + b"net",
            bytes([admin.CONSOLE]) + b"net\0",
            valid[:-1],
            bytes([admin.CONSOLE]) + admin.text("net", "other"),
        ):
            with self.subTest(packet=packet):
                self.assertFalse(admin.is_rcon_debug(packet))

    def test_the_joined_client_must_quit_then_err(self) -> None:
        wrong = "client-quit: not the joined client's quit, then its error"
        run = complete()
        run["steps"]["client-quit"]["packets"]["events"] = [ERROR_PACKET, QUIT_PACKET]
        self.assertEqual(admin.missing(run), ["client-quit: events:111,112", wrong])
        run = complete()
        run["steps"]["client-quit"]["packets"]["events"] = [
            QUIT_PACKET,
            f"{admin.CLIENT_ERROR:02x}0100000003",
        ]
        self.assertEqual(admin.missing(run), [wrong])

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


def _send_frame(sock: socket.socket, kind: int, payload: bytes = b"") -> None:
    sock.sendall(admin.u16(len(payload) + 3) + admin.u8(kind) + payload)


def _recv_exact(sock: socket.socket, count: int) -> bytes:
    chunks = bytearray()
    while len(chunks) < count:
        chunk = sock.recv(count - len(chunks))
        if not chunk:
            raise EOFError(f"closed with {len(chunks)} of {count} bytes")
        chunks += chunk
    return bytes(chunks)


def _recv_frame(sock: socket.socket) -> tuple[int, bytes]:
    size = struct.unpack("<H", _recv_exact(sock, 2))[0]
    body = _recv_exact(sock, size - 2)
    return body[0], body[1:]


class _RefusalSession(admin.Session):
    def __init__(self, sock: socket.socket) -> None:
        self._sock = sock
        self.admins = []
        self.recorded: list[str] = []

    def connect(self, label: str, source: str = "127.0.0.1") -> admin.Admin:
        peer = admin.Admin(label, self._sock)
        self.admins.append(peer)
        return peer

    def record(self, step: str) -> None:
        self.recorded.append(step)


class Refusal(unittest.TestCase):
    def _pair(self) -> tuple[socket.socket, socket.socket]:
        ours, theirs = socket.socketpair()
        self.addCleanup(ours.close)
        self.addCleanup(theirs.close)
        theirs.settimeout(5.0)
        return ours, theirs

    def test_post_login_refusal_waits_for_welcome_before_invalid_packet(self) -> None:
        ours, theirs = self._pair()
        bad_payload = (
            admin.text("source574") + admin.u16(255) + admin.text("user574", "colour")
        )
        events: list[str] = []
        errors: list[BaseException] = []

        def server() -> None:
            try:
                if _recv_frame(theirs) != admin.login("refused"):
                    raise AssertionError("expected JOIN packet first")
                events.append("join")
                if select.select([theirs], [], [], 0.05)[0]:
                    raise AssertionError("invalid packet pipelined before PROTOCOL")
                _send_frame(theirs, admin.PROTOCOL, b"\x02\x00")
                events.append("protocol")
                if select.select([theirs], [], [], 0.05)[0]:
                    raise AssertionError("invalid packet pipelined before WELCOME")
                _send_frame(
                    theirs,
                    admin.WELCOME,
                    admin.text("Admin574", "15.3") + b"\x01",
                )
                events.append("welcome")
                if _recv_frame(theirs) != (admin.EXTERNAL_CHAT, bad_payload):
                    raise AssertionError("expected post-login refusal packet")
                events.append("external-chat")
            except BaseException as error:
                errors.append(error)
            finally:
                theirs.close()

        thread = threading.Thread(target=server)
        thread.start()
        session = _RefusalSession(ours)
        session.refusal(
            "external-chat-refused",
            admin.login("refused"),
            (admin.EXTERNAL_CHAT, bad_payload),
        )
        thread.join(5.0)
        self.assertFalse(thread.is_alive())
        self.assertEqual(errors, [])
        self.assertEqual(events, ["join", "protocol", "welcome", "external-chat"])
        self.assertEqual(
            [packet[0] for packet in session.admins[0].packets],
            [admin.PROTOCOL, admin.WELCOME],
        )
        self.assertTrue(session.admins[0].closed)
        self.assertEqual(session.recorded, ["external-chat-refused"])

    def test_post_login_refusal_fails_if_closed_before_welcome(self) -> None:
        ours, theirs = self._pair()
        errors: list[BaseException] = []

        def server() -> None:
            try:
                _recv_frame(theirs)
            except BaseException as error:
                errors.append(error)
            finally:
                theirs.close()

        thread = threading.Thread(target=server)
        thread.start()
        session = _RefusalSession(ours)
        with self.assertRaisesRegex(RuntimeError, "closed before 1 of packet 104"):
            session.refusal(
                "chat-refused",
                admin.login("refused"),
                (
                    admin.CHAT,
                    admin.u8(6) + admin.u8(0) + admin.u32(0) + admin.text("x"),
                ),
            )
        thread.join(5.0)
        self.assertFalse(thread.is_alive())
        self.assertEqual(errors, [])

    def test_pre_login_refusals_do_not_wait_for_welcome(self) -> None:
        cases: tuple[tuple[str, tuple[tuple[int, bytes], ...]], ...] = (
            ("poll-first", ((admin.POLL, admin.u8(admin.U_DATE) + admin.u32(0)),)),
            (
                "wrong-password",
                ((admin.JOIN, admin.text("wrong", "refused", admin.VERSION)),),
            ),
            (
                "empty-name",
                ((admin.JOIN, admin.text(admin.PASSWORD, "", admin.VERSION)),),
            ),
            (
                "insecure-off",
                ((admin.JOIN, admin.text(admin.PASSWORD, "insecure", admin.VERSION)),),
            ),
            (
                "secure-empty-name",
                ((admin.JOIN_SECURE, admin.text("", admin.VERSION) + admin.u16(6)),),
            ),
            ("secure-response-first", ((admin.AUTH_RESPONSE, bytes(56)),)),
            (
                "non-join-multi",
                (
                    (admin.POLL, admin.u8(admin.U_DATE) + admin.u32(0)),
                    (admin.PING, admin.u32(1)),
                ),
            ),
        )
        for step, packets in cases:
            with self.subTest(step=step):
                ours, theirs = self._pair()
                received: list[tuple[int, bytes]] = []
                errors: list[BaseException] = []

                def server(
                    peer: socket.socket = theirs,
                    expected: int = len(packets),
                    got: list[tuple[int, bytes]] = received,
                    failed: list[BaseException] = errors,
                ) -> None:
                    try:
                        for _ in range(expected):
                            got.append(_recv_frame(peer))
                    except BaseException as error:
                        failed.append(error)
                    finally:
                        peer.close()

                thread = threading.Thread(target=server)
                thread.start()
                session = _RefusalSession(ours)
                session.refusal(step, *packets)
                thread.join(5.0)
                self.assertFalse(thread.is_alive())
                self.assertEqual(errors, [])
                self.assertEqual(received, list(packets))
                self.assertEqual(session.admins[0].packets, [])
                self.assertTrue(session.admins[0].closed)
                self.assertEqual(session.recorded, [step])

    def test_post_login_refusal_steps_require_protocol_and_welcome(self) -> None:
        for step in (
            "frequency-end",
            "frequency-refused",
            "poll-refused",
            "chat-refused",
            "external-chat-refused",
        ):
            with self.subTest(step=step):
                run = complete()
                run["steps"][step]["packets"][step] = []
                self.assertEqual(
                    admin.missing(run),
                    [f"{step}: {step}:103", f"{step}: {step}:104"],
                )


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

    def test_enable_encryption_masks_its_nonce(self) -> None:
        packet = bytes([admin.ENABLE_ENCRYPTION]) + bytes(24)
        self.assertEqual(admin.masked(packet), "81<nonce: 24 bytes>")


class Crypto(unittest.TestCase):
    VECTORS = (
        Path(__file__).resolve().parents[1]
        / "rust/openttd-kernels/src/crypto/vectors.txt"
    )

    @classmethod
    def vector_rows(cls) -> list[list[str]]:
        return [
            line.split()
            for line in cls.VECTORS.read_text().splitlines()
            if line and not line.startswith("#")
        ]

    @staticmethod
    def raw(field: str) -> bytes:
        return b"" if field == "-" else bytes.fromhex(field)

    def test_authorized_keypair_and_x25519_kdf_vectors(self) -> None:
        from simulation import crypto_peer

        self.assertEqual(
            crypto_peer.public_key(admin.AUTHORIZED_SECRET).hex().upper(),
            admin.AUTHORIZED_KEY,
        )
        # Independent known-answer vectors captured from pinned 3rdparty/monocypher.
        checked = {"x": 0, "public": 0, "kdf": 0}
        for parts in self.vector_rows():
            kind = parts[0]
            if kind == "x":
                self.assertEqual(
                    crypto_peer.x25519(self.raw(parts[1]), self.raw(parts[2])),
                    self.raw(parts[3]),
                )
                checked["x"] += 1
            elif kind == "public":
                self.assertEqual(
                    crypto_peer.public_key(self.raw(parts[1])), self.raw(parts[2])
                )
                checked["public"] += 1
            elif kind == "kdf":
                server_secret, client_secret = self.raw(parts[1]), self.raw(parts[2])
                server_pub = crypto_peer.public_key(server_secret)
                client_pub = crypto_peer.public_key(client_secret)
                c2s, s2c = crypto_peer.derive_keys(
                    client_secret, client_pub, server_pub, self.raw(parts[3])
                )
                self.assertEqual(c2s + s2c, self.raw(parts[4]))
                checked["kdf"] += 1
        for kind, count in checked.items():
            self.assertGreater(count, 0, kind)

    def test_monocypher_aead_and_rekey_vectors(self) -> None:
        from simulation import crypto_peer

        writer = crypto_peer.Aead(bytes(32), bytes(24))
        reader = crypto_peer.Aead(bytes(32), bytes(24))
        checked = {"message": 0, "lock": 0}
        for parts in self.vector_rows():
            kind = parts[0]
            if kind == "stream":
                writer = crypto_peer.Aead(self.raw(parts[1]), self.raw(parts[2]))
                reader = crypto_peer.Aead(self.raw(parts[1]), self.raw(parts[2]))
            elif kind == "message":
                plain, ad, expected, mac = (self.raw(parts[i]) for i in range(1, 5))
                ciphertext, tag = writer.write(plain, ad)
                self.assertEqual((ciphertext, tag), (expected, mac))
                bad_mac = bytes([mac[0] ^ 1, *mac[1:]])
                with self.assertRaises(ValueError):
                    reader.read(ciphertext, bad_mac, ad)
                self.assertEqual(reader.read(ciphertext, mac, ad), plain)
                checked["message"] += 1
            elif kind == "lock":
                key, nonce, plain, ad, expected, mac = (
                    self.raw(parts[i]) for i in range(1, 7)
                )
                ciphertext, tag = crypto_peer.Aead(key, nonce).write(plain, ad)
                self.assertEqual((ciphertext, tag), (expected, mac))
                self.assertEqual(
                    crypto_peer.Aead(key, nonce).read(ciphertext, mac, ad), plain
                )
                checked["lock"] += 1
        self.assertGreater(checked["lock"], 0)
        self.assertGreaterEqual(checked["message"], 2)

    def test_command_log_masks_its_frame(self) -> None:
        packet = bytes([admin.CMD_LOGGING]) + bytes(5) + struct.pack("<I", 1234)
        self.assertEqual(admin.masked(packet), "7f0000000000<frame>")

    def test_command_log_names_the_frame_of_the_command(self) -> None:
        def logged(frame: int, company: int = 0) -> bytes:
            body = admin.u8(company) + admin.u16(63) + admin.u16(2) + b"hi"
            return admin.u8(admin.CMD_LOGGING) + admin.u32(2) + body + admin.u32(frame)

        body = admin.u8(0) + admin.u16(63) + admin.u16(7) + admin.u16(2) + b"hi"
        received = admin.u8(admin.SERVER_COMMAND) + body + b"\1" + admin.u32(31) + b"\0"
        # The log may hold commands from before the client joined.
        admin.check_command_frames([logged(5, 1), logged(31)], [received])
        for frame in (0, 30, 32):
            with self.assertRaisesRegex(RuntimeError, "for frame 31"):
                admin.check_command_frames([logged(frame)], [received])
        with self.assertRaisesRegex(RuntimeError, "received no command"):
            admin.check_command_frames([logged(31)], [])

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
