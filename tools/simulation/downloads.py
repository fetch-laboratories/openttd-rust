"""Download pinned inputs, retrying the errors a server or network gets over (#1445)."""

import hashlib
import subprocess
import tempfile
import time
from pathlib import Path

ATTEMPT_SECONDS = 120
# No attempt runs or starts past this many seconds after the first one started.
TOTAL_SECONDS = 300
PAUSES = (1, 2, 4, 8, 16)
HTTP_ERROR = 22
# curl's exit codes for a failed connection or transfer: name lookup, refused, HTTP/2
# framing, partial file, timeout, TLS handshake, empty reply, send, receive, HTTP/2
# stream.
TRANSIENT_EXITS = {6, 7, 16, 18, 28, 35, 52, 55, 56, 92}


def transient(code: int, status: int) -> bool:
    if code == HTTP_ERROR:
        return status in (408, 429) or status >= 500
    return code in TRANSIENT_EXITS


def download(url: str, path: Path) -> None:
    """Write `url` to `path`. Any other failure, such as a 404, raises at once."""
    deadline = time.monotonic() + TOTAL_SECONDS
    for pause in (*PAUSES, None):
        left = min(ATTEMPT_SECONDS, deadline - time.monotonic())
        run = subprocess.run(
            [
                "curl",
                "--fail",
                "--location",
                "--silent",
                "--show-error",
                "--write-out",
                "%{http_code}",
                "--max-time",
                # curl reads 0 as no limit.
                f"{max(left, 0.1):.1f}",
                url,
                "--output",
                str(path),
            ],
            check=False,
            stdout=subprocess.PIPE,
            text=True,
        )
        if run.returncode == 0:
            return
        if (
            pause is None
            or not transient(run.returncode, int(run.stdout or 0))
            or time.monotonic() + pause >= deadline
        ):
            run.check_returncode()
        else:
            print(f"{url}: download failed; retrying in {pause}s", flush=True)
            time.sleep(pause)


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def fetch_pinned(url: str, digest: str, path: Path) -> None:
    """Download `url` to `path` once; a cached copy is checked again. The caller
    holds the lock of `path`'s folder."""
    if not path.exists():
        with tempfile.TemporaryDirectory(dir=path.parent) as temporary:
            fresh = Path(temporary) / path.name
            download(url, fresh)
            if sha256(fresh) != digest:
                raise RuntimeError(f"download hash mismatch: {path.name}")
            fresh.replace(path)
    if sha256(path) != digest:
        raise RuntimeError(f"cached input hash mismatch: {path.name}")
