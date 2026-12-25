#!/usr/bin/env python3
"""Retry a pinned input's download after a transient error, and only then (#1445)."""

import contextlib
import hashlib
import http.server
import socket
import subprocess
import tempfile
import threading
import unittest
from collections.abc import Generator
from pathlib import Path
from unittest.mock import PropertyMock, patch

from simulation import community_ai, downloads, legacy_saves
from simulation import core as simulate

PAYLOAD = b"pinned input"
DIGEST = hashlib.sha256(PAYLOAD).hexdigest()
CUT = -1  # A 200 whose connection closes before the promised body.
STALL = -2  # No answer until the client gives up.


class Server(http.server.ThreadingHTTPServer):
    """Give the listed answers in order; `asked` counts the requests."""

    def __init__(self, answers: list[int]) -> None:
        super().__init__(("127.0.0.1", 0), Handler)
        self.answers = answers
        self.asked = 0
        self.closing = threading.Event()

    @property
    def url(self) -> str:
        return f"http://127.0.0.1:{self.server_address[1]}/input"


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self) -> None:
        server = self.server
        assert isinstance(server, Server)
        answer = server.answers[server.asked]
        server.asked += 1
        if answer == STALL:
            server.closing.wait(30)
            return
        self.send_response(200 if answer == CUT else answer)
        self.send_header("Content-Length", str(len(PAYLOAD)))
        self.end_headers()
        self.wfile.write(PAYLOAD[:3] if answer == CUT else PAYLOAD)

    def log_message(self, format: str, *args: object) -> None:
        pass


@contextlib.contextmanager
def serve(*answers: int) -> Generator[Server, None, None]:
    with Server(list(answers)) as server:
        thread = threading.Thread(target=server.serve_forever, args=(0.01,))
        thread.start()
        try:
            yield server
        finally:
            server.closing.set()
            server.shutdown()
            thread.join()


class DownloadTests(unittest.TestCase):
    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.path = self.root / "input.sav"
        sleep = patch.object(downloads.time, "sleep")
        self.sleep = sleep.start()
        self.addCleanup(sleep.stop)
        self.enterContext(patch.dict("os.environ", {"no_proxy": "127.0.0.1"}))

    def pauses(self) -> list[int]:
        return [call.args[0] for call in self.sleep.call_args_list]

    def fetch(self, server: Server) -> None:
        downloads.fetch_pinned(server.url, DIGEST, self.path)

    def test_transient_errors_are_retried_with_a_growing_pause(self) -> None:
        with serve(503, 429, 408, 522, CUT, 200) as server:
            self.fetch(server)
            self.assertEqual(self.path.read_bytes(), PAYLOAD)
            self.assertEqual(self.pauses(), [1, 2, 4, 8, 16])
            self.fetch(server)  # The cached copy.
            self.assertEqual(server.asked, 6)

    def test_a_timeout_is_retried(self) -> None:
        with (
            patch.object(downloads, "ATTEMPT_SECONDS", 1),
            serve(STALL, 200) as server,
        ):
            self.fetch(server)
        self.assertEqual(self.pauses(), [1])

    def test_a_lasting_error_fails_after_the_last_pause(self) -> None:
        with serve(*[503] * 6) as server:
            with self.assertRaises(subprocess.CalledProcessError):
                self.fetch(server)
            self.assertEqual(server.asked, 6)
        self.assertFalse(self.path.exists())

    def test_the_total_bounds_the_attempts_and_the_pauses(self) -> None:
        now = [0.0]  # Only a pause takes time.

        def pause(seconds: float) -> None:
            now[0] += seconds

        self.sleep.side_effect = pause
        with (
            patch.object(downloads, "TOTAL_SECONDS", 8),
            patch.object(downloads.time, "monotonic", side_effect=lambda: now[0]),
            serve(503, 503, 503, STALL) as server,
            self.assertRaises(subprocess.CalledProcessError) as raised,
        ):
            self.fetch(server)
        # The fourth attempt starts at 7 and gets the last second; the pause of 8
        # would end past the total.
        self.assertEqual(raised.exception.returncode, 28)
        self.assertEqual(self.pauses(), [1, 2, 4])

    def test_a_refused_connection_is_retried(self) -> None:
        with socket.socket() as unused:
            unused.bind(("127.0.0.1", 0))  # Bound and not listening: refused.
            url = f"http://127.0.0.1:{unused.getsockname()[1]}/input"
            with self.assertRaises(subprocess.CalledProcessError):
                downloads.download(url, self.path)
        self.assertEqual(self.pauses(), list(downloads.PAUSES))

    def test_a_missing_file_or_a_wrong_hash_fails_at_once(self) -> None:
        with serve(404) as server:
            with self.assertRaises(subprocess.CalledProcessError):
                self.fetch(server)
            self.assertEqual(server.asked, 1)
        with serve(200) as server:
            with self.assertRaisesRegex(RuntimeError, "download hash mismatch"):
                downloads.fetch_pinned(server.url, "0" * 64, self.path)
            self.assertEqual(server.asked, 1)
        self.assertEqual(self.pauses(), [])
        self.assertFalse(self.path.exists())

    def test_both_downloaders_retry(self) -> None:
        save = legacy_saves.Input("title", "test", {}, sha256=DIGEST)
        package = community_ai.Package(
            name="Test",
            version="1",
            kind="ai",
            uid="12345678",
            md5="1" * 32,
            sha256=DIGEST,
            license="test",
            metadata="test",
            publisher="test",
            dependencies=[],
        )
        with (
            serve(503, 200, 503, 200) as server,
            patch.object(legacy_saves, "CACHE", self.root / "legacy"),
            patch.object(legacy_saves, "inputs", return_value=[save]),
            patch.object(
                legacy_saves.Input, "url", new_callable=PropertyMock
            ) as save_url,
            patch.object(simulate, "ROOT", self.root),
            patch.object(community_ai, "packages", return_value=[package]),
            patch.object(
                community_ai.Package, "url", new_callable=PropertyMock
            ) as package_url,
        ):
            save_url.return_value = package_url.return_value = server.url
            self.assertEqual(legacy_saves.fetch()["title"].read_bytes(), PAYLOAD)
            fetched = community_ai.fetch()[package.filename]
            self.assertEqual(fetched.read_bytes(), PAYLOAD)
            self.assertEqual(server.asked, 4)


if __name__ == "__main__":
    unittest.main()
