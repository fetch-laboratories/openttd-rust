#!/usr/bin/env python3
"""Reject incomplete mixed-network evidence using real save decoding/comparison."""

import json
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

from simulation import core, game, multiplayer, network_protocol

SERVER = """MIXED_READY
client[2] Receive_CLIENT_ACK(): frame=24
client[2] status = ACTIVE
client[2] SendSync(), frame_counter=24, sync_seed_1=10
client[2] SendSync(), frame_counter=124, sync_seed_1=20
client[2] Receive_CLIENT_QUIT()
"""
CLIENT = """MIXED_FIXTURE revision 15.3 tagged 1 newgrf 523791716
using thread for game-loop
Client::status = ACTIVE
Client::Receive_SERVER_SYNC(): sync_frame=24, sync_seed_1=10
Client::Receive_SERVER_SYNC(): sync_frame=124, sync_seed_1=20
Client::SendQuit()
"""


class MultiplayerTests(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.source, _ = core.normalize(multiplayer.SOURCE, self.root / "input")
        self.stop = self.root / "stop.sav"
        core.patch(
            self.source,
            self.stop,
            {
                "DATE": {
                    0: {
                        "date": multiplayer.STOP[0],
                        "date_fract": 0,
                        "economy_date": multiplayer.STOP[0] - 1,
                        "economy_date_fract": 73,
                        "tick_counter": multiplayer.STOP[2],
                        "random_state[0]": 100,
                        "random_state[1]": 200,
                    }
                }
            },
        )
        self.session = multiplayer.Session(
            "reference", str(self.root / "session"), exits={"server": 0, "client": 0}
        )
        for side, log in (("server", SERVER), ("client", CLIENT)):
            folder = Path(self.session.directory) / side
            (folder / "save").mkdir(parents=True)
            (folder / "stderr.log").write_text(log)
            (folder / "console.log").write_text("MIXED_STOP\n")
            shutil.copy2(self.stop, folder / "save/stop.sav")

    def test_missing_protocol_exit_identity_and_disconnect_fail(self) -> None:
        multiplayer.check(self.session, self.source)
        for side, before, after in (
            ("server", "MIXED_READY", ""),
            ("server", "status = ACTIVE", "status = AUTHORIZED"),
            ("server", "Receive_CLIENT_QUIT()", ""),
            ("client", "Client::SendQuit()", ""),
            ("client", "using thread", "using no thread"),
            ("client", "MIXED_FIXTURE", "missing identity"),
            ("client", "sync_frame=124", "sync_frame=125"),
            ("client", "sync_seed_1=20", "sync_seed_1=21"),
        ):
            path = Path(self.session.directory) / side / "stderr.log"
            old = path.read_text()
            path.write_text(old.replace(before, after))
            with self.subTest(before=before), self.assertRaises(RuntimeError):
                multiplayer.check(self.session, self.source)
            path.write_text(old)
        # Beside complete logs, so only the search for these errors can fail them.
        for side, line in (
            ("client", "Sync error detected"),
            ("server", "SendError(): error=8"),
        ):
            path = Path(self.session.directory) / side / "stderr.log"
            old = path.read_text()
            path.write_text(f"{old}{line}\n")
            with (
                self.subTest(line=line),
                self.assertRaisesRegex(RuntimeError, "desync"),
            ):
                multiplayer.check(self.session, self.source)
            path.write_text(old)
        for code in (-9, 1):
            self.session.exits["client"] = code
            with self.assertRaises(RuntimeError):
                multiplayer.check(self.session, self.source)
        self.session.exits.clear()
        with self.assertRaises(RuntimeError):
            multiplayer.check(self.session, self.source)
        self.session.exits = {"server": 0, "client": 0}
        for side in ("server", "client"):
            path = Path(self.session.directory) / side / "stderr.log"
            old = path.read_text()
            path.write_text(
                "\n".join(line for line in old.splitlines() if "sync_" not in line)
            )
            with self.assertRaises(RuntimeError):
                multiplayer.check(self.session, self.source)
            path.write_text(old)

    def test_requested_authentication_method_must_be_observed(self) -> None:
        for mode, method in (("password", "PAKE"), ("authorized-key", "AuthorizedKey")):
            self.session.authentication = mode
            with self.subTest(mode=mode), self.assertRaises(RuntimeError):
                multiplayer.check(self.session, self.source)
            for side, prefix, suffix in (
                ("server", "Sending", "server"),
                ("client", "Received", "client"),
            ):
                path = Path(self.session.directory) / side / "stderr.log"
                original = SERVER if side == "server" else CLIENT
                path.write_text(
                    original
                    + f"{prefix} X25519-{method}-{suffix} authentication request\n"
                )
            multiplayer.check(self.session, self.source)
            for side, original in (("server", SERVER), ("client", CLIENT)):
                (Path(self.session.directory) / side / "stderr.log").write_text(
                    original
                )

    def test_missing_save_phase_and_rng_progress_fail(self) -> None:
        path = Path(self.session.directory) / "client/save/stop.sav"
        path.unlink()
        with self.assertRaises(RuntimeError):
            multiplayer.check(self.session, self.source)
        for fields in (
            {"tick_counter": multiplayer.STOP[2] - 1},
            {"random_state[1]": 999},
            {"date_fract": 1},
        ):
            core.patch(self.stop, path, {"DATE": {0: fields}})
            with self.subTest(fields=fields), self.assertRaises(RuntimeError):
                multiplayer.check(self.session, self.source)
        for side in ("server", "client"):
            path = Path(self.session.directory) / side / "save/stop.sav"
            fields = {
                f"random_state[{i}]": core.rows(self.source, "DATE")[0][
                    f"random_state[{i}]"
                ]
                for i in (0, 1)
            }
            core.patch(self.stop, path, {"DATE": {0: fields}})
        with self.assertRaises(RuntimeError):
            multiplayer.check(self.session, self.source)

    def test_received_sync_that_skips_rng_comparison_fails(self) -> None:
        path = Path(self.session.directory) / "client/stderr.log"
        path.write_text(CLIENT + "Missed frame for sync-test: 124 / 125\n")
        with self.assertRaises(RuntimeError):
            multiplayer.check(self.session, self.source)

    def test_swapped_sessions_compare_every_chunk_including_aipl(self) -> None:
        other = self.root / "other-session"
        shutil.copytree(self.session.directory, other)
        result = multiplayer.Result(
            sessions=[self.session, multiplayer.Session("candidate", str(other))]
        )
        multiplayer.compare(result)
        self.assertTrue(result.passed)
        self.assertEqual(set(result.comparisons), {"server", "client"})
        path = other / "client/save/stop.sav"
        path.write_bytes(
            core.set_ai_slots(path.read_bytes(), {0: core.ai_config(b"Different")})
        )
        multiplayer.compare(result)
        self.assertFalse(result.passed)
        self.assertEqual(result.differences[0]["chunk"], "AIPL")
        with self.assertRaises(RuntimeError):
            multiplayer.compare(
                multiplayer.Result(sessions=[self.session, self.session])
            )

    def test_revision_fixture_changes_only_exact_identity_constants(self) -> None:
        candidate = (
            'const std::string _openttd_revision = "fork";\n'
            'const std::string_view _openttd_revision_hash = "candidate";\n'
            "const uint8_t _openttd_revision_modified = 2;\n"
            "const uint8_t _openttd_revision_tagged = 0;\n"
            "const uint32_t _openttd_newgrf_version = 10;\n"
            'const std::string_view _openttd_revision_year = "2026";\n'
        )
        reference = (
            'const std::string _openttd_revision = "original";\n'
            'const std::string_view _openttd_revision_hash = "reference";\n'
            "const uint8_t _openttd_revision_modified = 0;\n"
            "const uint8_t _openttd_revision_tagged = 1;\n"
            "const uint32_t _openttd_newgrf_version = 20;\n"
        )
        self.assertEqual(
            multiplayer.fixture_revision(candidate, reference),
            reference + 'const std::string_view _openttd_revision_year = "2026";\n',
        )
        for invalid in (
            reference.replace("_openttd_revision_tagged", "absent"),
            reference + reference,
        ):
            with self.assertRaises(RuntimeError):
                multiplayer.fixture_revision(candidate, invalid)
        build = self.root / "build"
        obj = build / "CMakeFiles/openttd_lib.dir/game.o"
        obj.parent.mkdir(parents=True)
        obj.write_bytes(b"game object")
        (build / "compile_commands.json").write_text(json.dumps([{"output": str(obj)}]))
        before = multiplayer.game_objects(build, False)
        obj.write_bytes(b"changed object")
        self.assertNotEqual(before, multiplayer.game_objects(build, False))

    def test_server_errors_and_closes_stop_only_unexpected_sessions(self) -> None:
        # A rejected client stays at the menu and the server keeps running, so
        # only the reported error ends the session before the per-game timeout.
        quit_message = (
            "[2026-11-06 04:00:00] dbg: [net:9] client[2] Receive_CLIENT_QUIT()"
        )
        close = (
            "[2026-11-06 04:00:00] dbg: [net:3] [server] Client #2 closed connection"
        )
        for name, lines, failure in (
            ("rejected", ["client[1] SendError(): error=8"], True),
            ("preauth-close", [close], True),
            (
                "different-client-close",
                [quit_message, close.replace("#2", "#3")],
                True,
            ),
            ("close-before-quit", [close, quit_message], True),
            ("duplicate-close", [quit_message, close, close], True),
            ("normal-quit-close", [quit_message, close], False),
        ):
            binaries = {}
            for role, body in (
                (
                    "reference",
                    "echo MIXED_READY\nsleep 0.2\n"
                    + "".join(f"echo '{line}'\n" for line in lines)
                    + "read command\n",
                ),
                ("candidate", f"exec sleep {60 if failure else 1}\n"),
            ):
                binary = self.root / name / role / "openttd"
                binary.parent.mkdir(parents=True)
                binary.write_text("#!/bin/sh\n" + body)
                binary.chmod(0o755)
                binaries[role] = binary
            folder = self.root / name / "session"
            started = time.monotonic()
            with (
                self.subTest(name=name),
                patch.object(game, "GAME_LOCK", self.root / "game.lock"),
            ):
                if failure:
                    error = close if name == "close-before-quit" else lines[-1]
                    with self.assertRaisesRegex(
                        RuntimeError, f"failure: {re.escape(error)}"
                    ):
                        multiplayer.session(
                            binaries, self.source, folder, "reference", 60
                        )
                else:
                    session = multiplayer.session(
                        binaries, self.source, folder, "reference", 60
                    )
                    self.assertEqual(session.exits, {"client": 0, "server": 0})
                self.assertLess(time.monotonic() - started, 20)
                execution = json.loads((folder / "execution.json").read_text())
                self.assertEqual(execution["exits"]["client"] != 0, failure)

    def test_protocol_waits_fail_at_once_on_errors_beyond_those_allowed(self) -> None:
        def peer(name: str, lines: list[str]) -> network_protocol.Peer:
            folder = self.root / name
            folder.mkdir()
            script = "".join(f"print({line!r}, flush=True)\n" for line in lines)
            process = subprocess.Popen(
                [sys.executable, "-c", script + "import time; time.sleep(60)"],
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
            )
            self.addCleanup(process.wait)
            self.addCleanup(process.kill)
            return network_protocol.Peer(process, folder, 60)

        error = "client[1] SendError(): error=8"
        expected = "client[4] SendError(): error=7"
        allowed = network_protocol.INVALID_ADMISSION
        for name, lines, failure, exemption, message in (
            ("rejected", [error], network_protocol.JOIN_FAILURE, None, error),
            (
                "dropped",
                ["Client #1 closed connection"],
                network_protocol.JOIN_FAILURE,
                None,
                "closed connection",
            ),
            (
                "invalid",
                [expected, "status = ACTIVE"],
                network_protocol.SEND_ERROR,
                allowed,
                None,
            ),
            (
                "logged-invalid",
                [f"[2026-11-06 04:00:00] dbg: [net:9] {expected}", "status = ACTIVE"],
                network_protocol.SEND_ERROR,
                allowed,
                None,
            ),
            *(
                (
                    name,
                    [*lines, "status = ACTIVE"],
                    network_protocol.SEND_ERROR,
                    allowed,
                    lines[-1],
                )
                for name, lines in (
                    ("wrong-reason", [error]),
                    ("server-error", ["client[4] Receive_SERVER_ERROR(): error=7"]),
                    ("client-error", ["client[4] Receive_CLIENT_ERROR(): error=7"]),
                    ("client-method", ["Client::SendError(): error=7"]),
                    ("trailing-text", [expected + " extra"]),
                    ("second", [expected, expected]),
                    ("second-client", [expected, "client[5] SendError(): error=7"]),
                )
            ),
        ):
            with self.subTest(name=name):
                server = peer(name, lines)
                started = time.monotonic()
                if message is None:
                    server.wait("status = ACTIVE", failure=failure, allowed=exemption)
                else:
                    with self.assertRaisesRegex(
                        RuntimeError,
                        f"{name}: .*{re.escape(message)}.* before status = ACTIVE of 1",
                    ):
                        server.wait(
                            "status = ACTIVE", failure=failure, allowed=exemption
                        )
                self.assertLess(time.monotonic() - started, 20)
                server.process.kill()
                server.reader.join()


if __name__ == "__main__":
    unittest.main()
