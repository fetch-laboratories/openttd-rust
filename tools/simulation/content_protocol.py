"""Default content-client protocol, dependency and download observations against local servers.

A scripted TCP content server, HTTP mirror and self-signed HTTPS server on loopback replace
the live content and survey services. Unmodified production binaries run under
`rust/openttd-net-preload` (loopback-only guard and deterministic `#1016` resolver ordering,
plus an `SDL_QUIT` trigger for the exit-survey pass) across three deterministic passes:
1. Interactive `-D` content session (Phase A lists, installed-content upgrades, HTTP/redirect/
   untrusted-TLS/TCP-fallback downloads, odd gzip/tar archives, invalid content type; Phase B
   malformed-packet sequences).
2. Refused `-D` content server connection check.
3. `-vsdl` exit-survey pass triggering real `HandleExitGameRequest()` -> `POST /survey`.
"""

import gzip
import hashlib
import http.server
import io
import json
import re
import socket
import ssl
import struct
import subprocess
import tarfile
import threading
import time
from collections.abc import Container
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, cast

from . import admin_protocol, core, newgrf_loading, preload
from .network_protocol import Peer, StepExpired, clean_up, patience, patient

NAME = "content-protocol"
STEP_LIMIT = 60
CONSOLE_LOG = "content.txt"


class Scenario(core.Scenario, total=False):
    content_protocol: bool


Run = core.Run

BASE_GRAPHICS, NEWGRF, AI, AI_LIBRARY, SCENARIO, HEIGHTMAP, SOUNDS, MUSIC = (
    1,
    2,
    3,
    4,
    5,
    6,
    7,
    8,
)
GAME, GAME_LIBRARY = 9, 10
SERVER_INFO, SERVER_CONTENT = 4, 6
NULL_SOUNDS = int.from_bytes(b"NULL", "little")
MD5 = bytes(range(16))


def packet(kind: int, payload: bytes = b"") -> bytes:
    return struct.pack("<HB", len(payload) + 3, kind) + payload


def info_payload(
    kind: int,
    cid: int,
    size: int,
    name: bytes,
    *,
    version: bytes = b"1.0",
    url: bytes = b"",
    desc: bytes = b"",
    uid: int = 0,
    md5: bytes = MD5,
    deps: tuple[int, ...] = (),
    tags: tuple[bytes, ...] = (),
) -> bytes:
    payload = struct.pack("<BII", kind, cid, size)
    payload += b"".join(text + b"\0" for text in (name, version, url, desc))
    payload += struct.pack("<I", uid) + md5 + bytes([len(deps)])
    payload += b"".join(struct.pack("<I", d) for d in deps) + bytes([len(tags)])
    return payload + b"".join(tag + b"\0" for tag in tags)


def info(*args: Any, **kwargs: Any) -> bytes:  # noqa: ANN401
    return packet(SERVER_INFO, info_payload(*args, **kwargs))


def tarball(cid: int) -> bytes:
    data = f"content 667 fixture {cid}\n".encode()
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w", format=tarfile.USTAR_FORMAT) as tar:
        member = tarfile.TarInfo(f"s{cid}/readme.txt")
        member.size = len(data)
        tar.addfile(member, io.BytesIO(data))
    return buffer.getvalue()


def archive(cid: int) -> bytes:
    return gzip.compress(tarball(cid), mtime=0)


def odd_archives() -> dict[int, bytes]:
    """Archives that `GunzipFile` takes or refuses by what zlib says of their end."""
    split = tarball(132)
    return {
        # Cut short: inside its data, and before its checksum.
        129: archive(129)[:-60],
        130: archive(130)[:-8],
        # A wrong checksum.
        131: archive(131)[:-8] + bytes(4) + archive(131)[-4:],
        # Two members, bytes after the end, and a tar that is not compressed.
        132: b"".join(gzip.compress(p, mtime=0) for p in (split[:700], split[700:])),
        133: archive(133) + b"bytes after the end",
        134: tarball(134),
        # Base music, which the game takes out of its tar.
        135: archive(135),
    }


ODD = odd_archives()
DOWNLOAD_IDS = (120, 121, 122, 125, 126, 136, 137, 138)
FILES = {cid: archive(cid) for cid in DOWNLOAD_IDS} | ODD


def kind_of(cid: int) -> int:
    return MUSIC if cid == 135 else SCENARIO


def library(name: str, short: str, api: str = "AI") -> dict[str, bytes]:
    """An installed library's files, which the scanner registers (#1194)."""
    body = (
        f"class {name}Info extends {api}Library {{\n"
        '\tfunction GetAuthor() { return "OpenTTD-Rust"; }\n'
        f'\tfunction GetName() {{ return "{name}"; }}\n'
        f'\tfunction GetShortName() {{ return "{short}"; }}\n'
        '\tfunction GetDescription() { return "Installed content."; }\n'
        "\tfunction GetVersion() { return 1; }\n"
        '\tfunction GetDate() { return "2026-12-17"; }\n'
        f'\tfunction CreateInstance() {{ return "{name}"; }}\n'
        '\tfunction GetCategory() { return "content"; }\n'
        f"}}\nRegisterLibrary({name}Info());\n"
    )
    return {
        "library.nut": body.encode(),
        "main.nut": f"class {name} {{}}\n".encode(),
    }


def nut_checksum(files: dict[str, bytes]) -> bytes:
    """`ScriptFileChecksumCreator`: the XOR of each `.nut` file's MD5."""
    total = bytes(16)
    for data in files.values():
        total = bytes(
            a ^ b for a, b in zip(total, hashlib.md5(data).digest(), strict=True)
        )
    return total


# One library installed as a folder and one in a tar; each is offered with its files'
# checksum (already here) and with another (an upgrade), witnessing both branches of
# `IsSameScript`'s file scan.
INSTALLED = {"ContentFolder": "CFLD", "ContentTar": "CTAR"}
LIBRARIES = {name: library(name, short) for name, short in INSTALLED.items()}


def script(api: str, name: str, short: str) -> dict[str, bytes]:
    """An installed AI or game script's files, which the scanner registers."""
    body = (
        f"class {name}Info extends {api}Info {{\n"
        '\tfunction GetAuthor() { return "OpenTTD-Rust"; }\n'
        f'\tfunction GetName() {{ return "{name}"; }}\n'
        f'\tfunction GetShortName() {{ return "{short}"; }}\n'
        '\tfunction GetDescription() { return "Installed content."; }\n'
        "\tfunction GetVersion() { return 1; }\n"
        '\tfunction GetAPIVersion() { return "15"; }\n'
        '\tfunction GetDate() { return "2026-12-25"; }\n'
        f'\tfunction CreateInstance() {{ return "{name}"; }}\n'
        f"}}\nRegister{api}({name}Info());\n"
    )
    main = f"class {name} extends {api}Controller {{\n\tfunction Start() {{}}\n}}\n"
    return {"info.nut": body.encode(), "main.nut": main.encode()}


@dataclass(frozen=True)
class Content:
    """An installed item: its type, folder and files, and the ID and checksum it goes by."""

    kind: int
    folder: str
    files: dict[str, bytes]
    uid: int
    md5: bytes


def installed_script(
    kind: int, folder: str, short: str, files: dict[str, bytes]
) -> Content:
    uid = int.from_bytes(short.encode(), "little")
    return Content(kind, folder, files, uid, nut_checksum(files))


def installed_map(kind: int, folder: str, name: str, uid: int) -> Content:
    """A scenario or heightmap, whose ID the content service keeps in a file beside it."""
    data = f"content {name}".encode()
    files = {name: data, f"{name}.id": f"{uid}\n".encode()}
    return Content(kind, folder, files, uid, hashlib.md5(data).digest())


GRF_ID = b"OR\x13\x94"
GRF = newgrf_loading.grf([b"\x08\x08" + GRF_ID + b"Installed\0Installed content.\0"], 1)
# One item of each type that is no base set, offered as the libraries are: each check has an
# item only it finds.
CONTENT = (
    Content(
        NEWGRF,
        "newgrf",
        {"offered.grf": GRF},
        int.from_bytes(GRF_ID, "big"),
        hashlib.md5(GRF).digest(),
    ),
    installed_script(AI, "ai/OfferedAI", "OFAI", script("AI", "OfferedAI", "OFAI")),
    installed_script(GAME, "game/OfferedGS", "OFGS", script("GS", "OfferedGS", "OFGS")),
    installed_script(
        GAME_LIBRARY,
        "game/library/OfferedLib",
        "OFGL",
        library("OfferedLib", "OFGL", "GS"),
    ),
    installed_map(SCENARIO, "scenario", "offered.scn", 139401),
    installed_map(HEIGHTMAP, "scenario/heightmap", "offered.png", 139402),
)
FIRST_CONTENT = 200

# Retained exports used by sibling modules (`gui_network.py`, `gui.py`).
LATER_ID = b"OR\x13\x95"
LATER = newgrf_loading.grf(
    [b"\x08\x08" + LATER_ID + b"Later\0Found by a later scan.\0"], 1
)
GITHASH = "14ec60f248547d4d062a1160f0fc26d742319888"
REVISION = b"20261227-fixture-g14ec60f248"


def fixture_revision(text: str) -> str:
    """A build's `rev.cpp` with the fixture's revision."""
    for name, value in (
        ("_openttd_revision", f'"{REVISION.decode()}"'),
        ("_openttd_revision_hash", f'"{GITHASH}"'),
        ("_openttd_revision_modified", "0"),
        ("_openttd_revision_tagged", "0"),
    ):
        text, count = re.subn(
            rf"^(const .* {name} = ).*;$", rf"\g<1>{value};", text, flags=re.M
        )
        if count != 1:
            raise RuntimeError(f"missing/ambiguous fixture identity: {name}")
    return text


@dataclass(frozen=True)
class GameInfo:
    """The game info as a server of the version sends it (`network_game_info.h`)."""

    version: int
    storage: int = 1
    revision: bytes = REVISION
    name: bytes = b"Server730"
    date: int = 730000
    start: int = 712000
    landscape: int = 1
    names: bool = True

    def grfs(self) -> bytes:
        """The NewGRFs, each with its name in storage type 1."""
        out = b""
        for grfid, md5, name in (
            (GRF_ID, hashlib.md5(GRF).digest(), b"Known by the server"),
            (GRF_ID, bytes(16), b"Another version"),
            (LATER_ID, hashlib.md5(LATER).digest(), b"Later on the server"),
            (b"NONE", MD5, b""),
        ):
            out += grfid + md5
            if self.version >= 6 and self.storage == 1:
                out += (name if self.names else b"") + b"\0"
        return bytes([4]) + out

    def encode(self) -> bytes:
        version = self.version
        parts = (
            (True, bytes([version])),
            (version >= 7, struct.pack("<Q", 0x123456789A)),
            (version >= 6, bytes([self.storage])),
            (version >= 5, struct.pack("<I", 574) + b"Script730\0"),
            (version >= 4, self.grfs()),
            (version >= 3, struct.pack("<II", self.date, self.start)),
            (version >= 2, bytes((9, 3, 77))),
            (True, self.name + b"\0" + self.revision + b"\0"),
            (version < 6, bytes([2])),
            (True, bytes((1, 25, 7, 4))),
            (version < 3, struct.pack("<HH", 20000, 11000)),
            (version < 6, b"An old map\0"),
            (True, struct.pack("<HHBB", 512, 1024, self.landscape, 1)),
        )
        return b"".join(data for sent, data in parts if sent)


# Phase A lists: normal content updates (BASE_GRAPHICS, MUSIC, GAME stay empty so
# an all-types `content update` never disconnects prematurely).
LISTS_PHASE_A = {
    AI: [
        info(AI, 100, 1000, b"alpha", deps=(101, 102), uid=0x41, tags=(b"x", b"y")),
        info(AI, 101, 500, b"beta", deps=(103,), uid=0x42),
        # Over-long name, invalid UTF-8 and CR LF in the description.
        info(AI, 102, 200, b"g" * 40, desc=b"line\r\nnext\xff", uid=0x43),
        info(
            AI,
            104,
            300,
            b"delta",
            deps=(100,),
            uid=0x44,
            url=b"https://example.invalid/d",
        ),
        info(AI, 105, 0, b"missing", uid=0x45),
    ],
    SOUNDS: [
        info(SOUNDS, 150, 10, b"here", uid=NULL_SOUNDS, md5=bytes(16)),
        info(SOUNDS, 151, 10, b"newer", uid=NULL_SOUNDS),
        info(SOUNDS, 152, 0, b"gone", uid=0x99),
    ],
    AI_LIBRARY: [
        info(
            AI_LIBRARY,
            190 + index * 2 + other,
            10,
            name.lower().encode(),
            uid=int.from_bytes(short.encode(), "little"),
            md5=bytes(16) if other else nut_checksum(LIBRARIES[name]),
        )
        for index, (name, short) in enumerate(INSTALLED.items())
        for other in (0, 1)
    ],
    SCENARIO: [
        info(kind_of(cid), cid, len(data), f"s{cid}".encode(), uid=cid)
        for cid, data in FILES.items()
    ]
    + [info(SCENARIO, 124, 10, b"s124", uid=124)],
    NEWGRF: [
        info(
            item.kind,
            FIRST_CONTENT + index * 2 + other,
            10,
            item.folder.encode(),
            uid=item.uid,
            md5=bytes(16) if other else item.md5,
        )
        for index, item in enumerate(CONTENT)
        for other in (0, 1)
    ],
}

# Phase B lists: malformed packets sent after Phase A's 124 disconnect.
LISTS_PHASE_B = {
    # Invalid content type: Receive_SERVER_INFO closes silently.
    BASE_GRAPHICS: [info(0, 160, 10, b"invalid")],
    # Unknown and client-only packet types, followed by a valid heightmap info.
    HEIGHTMAP: [
        packet(9, b"\1"),
        packet(0),
        info(HEIGHTMAP, 170, 10, b"heightmap", uid=0x170),
    ],
    # Truncated dependencies mark the socket quit; the next packet logs invalid type 0.
    AI: [
        packet(
            SERVER_INFO,
            info_payload(GAME, 180, 10, b"short", deps=(100, 101, 102))[:-9],
        ),
        info(GAME, 181, 10, b"after"),
    ],
}

EXTRA = {
    103: info(AI, 103, 50, b"epsilon", deps=(100,), uid=0x46),
}

INSTALLED_PAIR_IDS = (
    150,
    151,
    *range(190, 190 + 2 * len(INSTALLED)),
    *range(FIRST_CONTENT, FIRST_CONTENT + 2 * len(CONTENT)),
)


class ContentServer:
    """One connection at a time, logging each client packet in order across Phase A and B."""

    def __init__(self) -> None:
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        self.log: list[str] = []
        self.condition = threading.Condition()
        self.phase_b = False
        self.active: socket.socket | None = None
        self.requests = 0
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def enter_phase_b(self) -> None:
        with self.condition:
            self.phase_b = True

    def request_count(self) -> int:
        with self.condition:
            return self.requests

    def wait_requests(self, target: int) -> None:
        deadline = time.monotonic() + patient(STEP_LIMIT)
        with self.condition:
            while self.requests < target:
                left = deadline - time.monotonic()
                if left <= 0:
                    raise StepExpired(
                        f"content server saw {self.requests}/{target} requests"
                    )
                self.condition.wait(left)

    def close_active(self) -> None:
        with self.condition:
            conn = self.active
        if conn is not None:
            try:
                conn.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    def serve(self) -> None:
        index = 0
        while True:
            try:
                conn, _ = self.listener.accept()
            except OSError:
                return
            with self.condition:
                self.active = conn
            with conn:
                self.handle(conn, index)
            with self.condition:
                if self.active is conn:
                    self.active = None
            index += 1

    def handle(self, conn: socket.socket, index: int) -> None:
        buffer = b""
        while True:
            try:
                data = conn.recv(65536)
            except OSError:
                data = b""
            if not data:
                self.log.append(f"tcp {index} closed")
                return
            buffer += data
            while (
                len(buffer) >= 2 and len(buffer) >= struct.unpack_from("<H", buffer)[0]
            ):
                size = struct.unpack_from("<H", buffer)[0]
                request, buffer = buffer[:size], buffer[size:]
                self.log.append(f"tcp {index} {request.hex()}")
                try:
                    conn.sendall(self.respond(request))
                except OSError:
                    pass
                with self.condition:
                    self.requests += 1
                    self.condition.notify_all()

    def respond(self, request: bytes) -> bytes:
        kind, body = request[2], request[3:]
        if kind == 0:
            table = LISTS_PHASE_B if self.phase_b else LISTS_PHASE_A
            return b"".join(table.get(body[0], []))
        if kind == 1:
            count = struct.unpack_from("<H", body)[0]
            ids = struct.unpack_from(f"<{count}I", body, 2)
            return b"".join(EXTRA.get(i, info(AI, i, 0, b"")) for i in ids)
        if kind == 5:
            count = struct.unpack_from("<H", body)[0]
            return b"".join(
                self.content(i) for i in struct.unpack_from(f"<{count}I", body, 2)
            )
        return b""

    def content(self, cid: int) -> bytes:
        if cid == 124:
            return packet(SERVER_CONTENT, struct.pack("<BII", 0, cid, 10) + b"s124\0")
        data = FILES[cid]
        out = packet(
            SERVER_CONTENT,
            struct.pack("<BII", kind_of(cid), cid, len(data)) + f"s{cid}\0".encode(),
        )
        chunks = [data[i : i + 1000] for i in range(0, len(data), 1000)]
        return (
            out
            + b"".join(packet(SERVER_CONTENT, chunk) for chunk in chunks)
            + packet(SERVER_CONTENT)
        )

    def close(self) -> None:
        self.close_active()
        try:
            self.listener.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        self.listener.close()
        self.thread.join(timeout=30)


def agent(value: str | None) -> str:
    """The user agent without the revision, in which the two builds differ."""
    return re.sub(r"^OpenTTD/\S+$", "OpenTTD/<revision>", value or "-")


def mirror_line(cid: int, url: str, size: int | str | None = None) -> str:
    """The mirror's answer for one content."""
    return f"{cid},{kind_of(cid)},{len(FILES[cid]) if size is None else size},{url}\n"


SURVEY_DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2} \(UTC\)$")


def survey_summary(body: bytes) -> list[str]:
    """Stable invariants of a `/survey` JSON payload without timestamps or secrets."""
    payload = json.loads(body)
    if not isinstance(payload, dict):
        return [f"survey invalid-root {type(payload).__name__}"]
    key = payload.get("key")
    key_state = (
        "empty"
        if key == ""
        else ("non-empty" if isinstance(key, str) else type(key).__name__)
    )
    date = payload.get("date")
    date_valid = isinstance(date, str) and bool(SURVEY_DATE_RE.fullmatch(date))
    session = payload.get("session")
    info_section = payload.get("info")
    game = payload.get("game")
    openttd = info_section.get("openttd") if isinstance(info_section, dict) else None
    config = (
        info_section.get("configuration") if isinstance(info_section, dict) else None
    )
    return [
        f"survey {sorted(payload)}",
        (
            f"survey-fields schema={payload.get('schema')!r} "
            f"reason={payload.get('reason')!r} key={key_state} date_utc={date_valid}"
        ),
        f"survey-session {sorted(session) if isinstance(session, dict) else None}",
        f"survey-info {sorted(info_section) if isinstance(info_section, dict) else None}",
        f"survey-game {sorted(game) if isinstance(game, dict) else None}",
        (
            "survey-stable "
            f"endian={openttd.get('endian') if isinstance(openttd, dict) else None!r} "
            f"bits={openttd.get('bits') if isinstance(openttd, dict) else None!r} "
            f"dedicated={openttd.get('dedicated_build') if isinstance(openttd, dict) else None!r} "
            f"network={config.get('network') if isinstance(config, dict) else None!r}"
        ),
    ]


class _MirrorServer(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, log: list[str], secure_port: int) -> None:
        self.mirror_log = log
        self.secure_port = secure_port
        super().__init__(("127.0.0.1", 0), _MirrorHandler)


class _MirrorHandler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.0"

    def log_message(self, format: str, *args: object) -> None:
        pass

    def _mirror_server(self) -> _MirrorServer:
        return cast(_MirrorServer, self.server)

    def reply(self, status: int, body: bytes) -> None:
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        self.wfile.flush()

    def redirect(self, location: str) -> None:
        self.send_response(302)
        self.send_header("Location", location)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def note(self) -> None:
        headers = " ".join(
            f"{name}={self.headers.get(name, '-')}"
            for name in ("Content-Type", "Accept")
        )
        self._mirror_server().mirror_log.append(
            f"request {self.command} {self.path} {self.request_version} "
            f"{headers} agent={agent(self.headers.get('User-Agent'))}"
        )

    def do_POST(self) -> None:
        self.note()
        log = self._mirror_server().mirror_log
        body = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path == "/survey":
            log.extend(survey_summary(body))
            return self.reply(200, b"")
        log.append(f"post {body.decode()!r}")
        ids = [int(i) for i in body.split()]
        base = f"http://127.0.0.1:{self._mirror_server().server_port}"
        if any(cid in (121, 124, *ODD) for cid in ids):
            return self.reply(500, b"")
        lines = {
            120: mirror_line(120, f"{base}/files/s120.tar.gz"),
            122: mirror_line(122, "ottd://fallback"),
            125: mirror_line(125, f"{base}/files/s125.tar.gz", "abc"),
            126: mirror_line(126, f"{base}/files/s126tar"),
            136: mirror_line(136, f"{base}/redirect/5/s136.tar.gz"),
            137: mirror_line(137, f"{base}/redirect/6/s137.tar.gz"),
            138: mirror_line(138, f"{base}/secure/s138.tar.gz"),
        }
        self.reply(200, "".join(lines[i] for i in ids if i in lines).encode())

    def do_GET(self) -> None:
        self.note()
        server = self._mirror_server()
        server.mirror_log.append(f"get {self.path}")
        parts = self.path.strip("/").split("/")
        if parts[0] == "redirect":
            left, name = int(parts[1]), parts[2]
            if left > 0:
                return self.redirect(f"/redirect/{left - 1}/{name}")
            return self.reply(200, FILES[int(name[1:4])])
        if parts[0] == "secure":
            return self.redirect(
                f"https://127.0.0.1:{server.secure_port}/files/{parts[1]}"
            )
        name = parts[-1]
        self.reply(200, FILES[int(name[1:4])])


def certificate(folder: Path) -> ssl.SSLContext:
    """A context with a certificate made here, which no store of the system trusts."""
    folder.mkdir(parents=True, exist_ok=True)
    key, cert = folder / "key.pem", folder / "cert.pem"
    subprocess.run(
        ["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2"]
        + ["-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1"]
        + ["-keyout", str(key), "-out", str(cert)],
        check=True,
        capture_output=True,
    )
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert, key)
    return context


class SecureServer:
    """A server whose handshake every client that checks certificates breaks off."""

    def __init__(self, context: ssl.SSLContext) -> None:
        self.context = context
        self.log: list[str] = []
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def serve(self) -> None:
        while True:
            try:
                conn, _ = self.listener.accept()
            except OSError:
                return
            conn.settimeout(10)
            try:
                with self.context.wrap_socket(conn, server_side=True) as secure:
                    if data := secure.recv(65536):
                        self.log.append(f"secure request {data[:20]!r}")
            except OSError:
                self.log.append("secure handshake refused")

    def close(self) -> None:
        """End the server; its log is complete afterwards."""
        self.listener.shutdown(socket.SHUT_RDWR)
        self.thread.join(timeout=30)
        self.listener.close()
        if self.thread.is_alive():
            raise RuntimeError("the secure server does not end")


@dataclass
class ConsoleSession:
    """One-line-per-exchange controller for an unmodified `-D` game."""

    peer: Peer
    ack_mark: int = 0
    obs_mark: int = 0
    seq: int = 0
    poll_seq: int = 0

    def __post_init__(self) -> None:
        self.peer.wait_limit = patient(STEP_LIMIT)

    def _send_line(self, line: str) -> None:
        assert self.peer.process.stdin is not None
        self.peer.process.stdin.write(line + "\n")
        self.peer.process.stdin.flush()

    def run(self, command: str) -> None:
        """Execute one command via a 2-line script and wait for its acknowledgment."""
        self.seq += 1
        marker = f"STEP_DONE_{self.seq}"
        script_path = self.peer.folder / f"scripts/cmd_{self.seq}.scr"
        script_path.write_text(f"{command}\necho {marker}\n")
        self._send_line(f"exec scripts/cmd_{self.seq}.scr")
        self.ack_mark = self.peer.wait(marker, after=self.ack_mark) + 1

    def wait_line(self, marker: str) -> None:
        """Wait for a protocol or console line from the observation cursor."""
        self.obs_mark = self.peer.wait(marker, after=self.obs_mark) + 1

    def poll_state(self, expected_substrings: tuple[str, ...]) -> None:
        """Poll `content state` inside bracketed scripts until every expected row arrives."""
        deadline = time.monotonic() + patient(STEP_LIMIT)
        while True:
            self.poll_seq += 1
            begin = f"POLL_BEGIN_{self.poll_seq}"
            end = f"POLL_END_{self.poll_seq}"
            script_path = self.peer.folder / f"scripts/poll_{self.poll_seq}.scr"
            script_path.write_text(f"echo {begin}\ncontent state\necho {end}\n")
            self._send_line(f"exec scripts/poll_{self.poll_seq}.scr")
            start_idx = self.peer.wait(begin, after=self.ack_mark)
            end_idx = self.peer.wait(end, after=start_idx + 1)
            self.ack_mark = end_idx + 1
            snapshot = "\n".join(self.peer.lines[start_idx + 1 : end_idx])
            if all(needle in snapshot for needle in expected_substrings):
                return
            if time.monotonic() >= deadline:
                missing = [n for n in expected_substrings if n not in snapshot]
                raise StepExpired(f"content state missing {missing}")
            time.sleep(0.02)

    def exit_cleanly(self) -> None:
        self._send_line("exit")
        if self.peer.exited("its exit command") != 0:
            raise RuntimeError(f"{self.peer.folder.name}: failed exit")
        if not self.peer.joined():
            raise StepExpired(f"{self.peer.folder.name}: log open after exit")


def scenarios(soak: bool) -> list[Scenario]:
    return [
        Scenario(
            name=NAME,
            kind="save",
            content_protocol=True,
            save=str(core.ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            ticks=1,
            short_checkpoint=True,
            prepare_only=True,
        )
    ]


def install_content_files(run_dir: Path) -> None:
    """Install the fixture NewGRF, scripts, maps and AI libraries into `run_dir`."""
    for item in CONTENT:
        target = run_dir / item.folder
        target.mkdir(parents=True, exist_ok=True)
        for file, data in item.files.items():
            (target / file).write_bytes(data)
    folder = run_dir / "ai" / "library"
    for name, files in LIBRARIES.items():
        if name == "ContentTar":
            folder.mkdir(parents=True, exist_ok=True)
            with tarfile.open(
                folder / f"{name}.tar", "w", format=tarfile.USTAR_FORMAT
            ) as tar:
                for file, data in files.items():
                    member = tarfile.TarInfo(f"{name}/{file}")
                    member.size = len(data)
                    tar.addfile(member, io.BytesIO(data))
            continue
        (folder / name).mkdir(parents=True)
        for file, data in files.items():
            (folder / name / file).write_bytes(data)


def install(scenario: dict[str, Any], run_dir: Path) -> None:
    if "content_protocol" in scenario:
        install_content_files(run_dir)


def typed(run_dir: Path) -> list[str]:
    """Recorded console lines without timestamps, step echoes, or bracketed poll reads."""
    log = (run_dir / CONSOLE_LOG).read_text(errors="surrogateescape")
    out: list[str] = []
    in_poll = False
    for raw in log.splitlines():
        if "Console log" in raw or not raw:
            continue
        clean = re.sub(r"^\[[-0-9: ]+\] ", "", raw)
        if clean.startswith("POLL_BEGIN_"):
            in_poll = True
            continue
        if clean.startswith("POLL_END_"):
            in_poll = False
            continue
        if in_poll or clean.startswith("STEP_DONE_"):
            continue
        out.append("typed " + clean)
    return out


def downloads(run_dir: Path) -> list[str]:
    """The files that the downloads left, each with its checksum."""
    folder = run_dir / "content_download"
    return [
        f"file {path.relative_to(folder)} {hashlib.md5(path.read_bytes()).hexdigest()}"
        for path in sorted(folder.rglob("*"))
        if path.is_file()
    ]


LINES = (
    # The sizes of a transfer's parts follow the transport.
    r"HTTP (?!callback: \d+ bytes)",
    r"(Using certificate|No certificate)",
    r"(getaddrinfo|Could not|Setting|Failed to get)",
    r"Survey: ",
    r"(\S+ (resolved in:|did not resolve)|- |Attempting to connect|Connected to|Timeout)",
    r"(Network revision name|Starting network|Network online|Shutting)",
)


def normalize_log(lines: list[str], ports: dict[int, str]) -> list[str]:
    """Replace ephemeral ports and build revision strings so both builds compare equal."""
    out = []
    for line in lines:
        normalized = re.sub(
            r":(\d+)\b",
            lambda m: f":<{ports[int(m[1])]}>" if int(m[1]) in ports else m[0],
            line,
        )
        normalized = re.sub(
            r"Network revision name: .*$",
            "Network revision name: <revision>",
            normalized,
        )
        out.append(normalized)
    return out


def observe_lines(log: list[str]) -> list[str]:
    """Extract deterministic protocol debug lines in per-category order."""
    trace = [line for line in log if "[tcp/content]" in line or "integer" in line]
    trace += [
        line
        for pattern in LINES
        for line in log
        if re.match(r"^(?:\[[-0-9: ]+\] )?dbg: \[net:\d\] " + pattern, line)
    ]
    return [re.sub(r"^\[[-0-9: ]+\] ", "", line) for line in trace]


def installed_snapshots(
    typed_lines: list[str],
) -> tuple[dict[int, str], dict[int, str]]:
    """Extract the state column of every installed-pair ID before and after `content upgrade`."""
    sections: list[dict[int, str]] = []
    current: dict[int, str] | None = None
    pair_ids = set(INSTALLED_PAIR_IDS)
    for line in typed_lines:
        body = line.removeprefix("typed ")
        if body == "id, type, state, name":
            if current is not None and len(current) == len(pair_ids):
                sections.append(current)
            current = {}
            continue
        if current is None:
            continue
        parts = [part.strip() for part in body.split(",")]
        if len(parts) >= 3 and parts[0].isdigit() and int(parts[0]) in pair_ids:
            current[int(parts[0])] = parts[2]
    if current is not None and len(current) == len(pair_ids):
        sections.append(current)
    if len(sections) < 2:
        raise RuntimeError(
            f"expected pre/post-upgrade content state snapshots, got {len(sections)}"
        )
    return sections[0], sections[1]


REQUIRED = (
    "dbg: [net:6] - [::1]:<server> (IPv6)",
    "dbg: [net:3] Connected to localhost:<server>",
    "dbg: [net:5] - using 127.0.0.1:<server> (IPv4)",
    "dbg: [net:1] Could not connect to 127.0.0.1:<refused> (IPv4): Connection refused",
    "dbg: [net:1] Survey: survey results sent",
    "survey ['date', 'game', 'info', 'key', 'reason', 'schema', 'session']",
    "survey-fields schema=2 reason='exit' key=empty date_utc=True",
    "survey-session ['id', 'savegame_size', 'seconds']",
    "survey-info ['compiler', 'configuration', 'font', 'libraries', 'openttd', 'os', 'plugins']",
    "survey-game ['companies', 'game_script', 'grfs', 'settings', 'timers']",
    "get /files/s120.tar.gz",
    "get /redirect/0/s136.tar.gz",
    "get /redirect/1/s137.tar.gz",
    "get /secure/s138.tar.gz",
    "secure handshake refused",
    "typed Content server connection established.",
    "typed Content server connection closed.",
    *[
        f"typed Completed download of {cid}."
        for cid in (*DOWNLOAD_IDS, 132, 133, 134, 135)
    ],
    f"typed 151, Base sound, Selected, newer, {NULL_SOUNDS:08X}, {MD5.hex().upper()}",
    "dbg: [net:0] [tcp/content] Received illegal packet",
    "dbg: [net:0] [tcp/content] Received illegal packet type 0",
    "dbg: [net:0] [tcp/content] Received invalid packet type 0",
    "refusal Content server connection failed.",
)


def check_trace(role: str, trace: list[str], typed_lines: list[str]) -> None:
    """Verify every required protocol marker and installed-pair upgrade transition."""
    missing = [marker for marker in REQUIRED if marker not in trace]
    before, after = installed_snapshots(typed_lines)
    for cid in INSTALLED_PAIR_IDS:
        want_before = "Not selected" if cid % 2 else "Installed"
        want_after = "Selected" if cid % 2 else "Installed"
        if before.get(cid) != want_before:
            missing.append(f"pre-upgrade {cid}: {before.get(cid)} != {want_before}")
        if after.get(cid) != want_after:
            missing.append(f"post-upgrade {cid}: {after.get(cid)} != {want_after}")
    if missing:
        raise RuntimeError(f"{role}: missing content protocol evidence {missing}")


# Distinct from 127.0.0.1 (#629 host/HTTP/TLS probes) and 127.0.0.2..4 peer scenarios.
DEDICATED_HOST = "127.0.0.5"


def _free_dedicated_port(avoid: Container[int] = ()) -> int:
    """Choose a port free on both TCP and UDP at `DEDICATED_HOST`, excluding `avoid`."""
    held: list[socket.socket] = []
    try:
        for _ in range(64):
            tcp = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            held.append(tcp)
            tcp.bind((DEDICATED_HOST, 0))
            port = int(tcp.getsockname()[1])
            if port in avoid:
                continue
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
                try:
                    udp.bind((DEDICATED_HOST, port))
                except OSError:
                    continue
            return port
    finally:
        for sock in held:
            sock.close()
    raise RuntimeError(f"no unmapped TCP+UDP port free on {DEDICATED_HOST}")


def _write_dedicated_config(
    run_dir: Path, binary: Path, game_port: int, start_script: str
) -> None:
    admin_protocol.write_config(
        run_dir,
        binary,
        {
            "server_game_type": "local",
            "server_port": str(game_port),
            "participate_survey": "no",
            **patience(),
        },
    )
    cfg = run_dir / "openttd.cfg"
    text = core.set_option(cfg.read_text(), "gui", "autosave_on_exit = false")
    cfg.write_text(text + f"\n[server_bind_addresses]\n{DEDICATED_HOST} = \n")
    (run_dir / "scripts").mkdir()
    (run_dir / "scripts/game_start.scr").write_text(start_script)


def _drive_phase_a_lists(session: ConsoleSession, server: ContentServer) -> None:
    """Exercise console help, AI/deps/selection, installed content, and upgrades."""
    session.run(f"script {session.peer.folder / CONSOLE_LOG}")
    session.run("content")
    session.run("content update ai")
    session.wait_line("Content server connection established.")
    session.poll_state(("100, AI,", "101, AI,", "102, AI,", "104, AI,"))
    session.run("content state")
    session.run("content state ALPHA")
    session.run("content select")
    session.run("content select 100")
    session.poll_state(("103, AI, Not selected, epsilon",))
    session.run("content select 100")
    session.poll_state(("103, AI, Dep Selected, epsilon",))
    for cmd in (
        "content select",
        "content select all",
        "content select x",
        "content unselect",
        "content unselect x",
        "content unselect 100",
        "content select",
        "content select 101",
        "content unselect all",
        "content select",
        "content nothing",
    ):
        session.run(cmd)

    session.run("content update ailib")
    session.poll_state(("190, AI library,", "193, AI library,"))
    session.run("content update newgrf")
    session.poll_state(
        (
            f"{FIRST_CONTENT}, NewGRF,",
            f"{FIRST_CONTENT + 2 * len(CONTENT) - 1}, Heightmap,",
        )
    )
    before_all = server.request_count()
    session.run("content update")
    server.wait_requests(before_all + 10)
    session.poll_state(
        (
            "150, Base sound,",
            "151, Base sound,",
            "120, Scenario,",
            "135, Base music,",
            "138, Scenario,",
            "124, Scenario,",
        )
    )
    # Pre-upgrade snapshot, upgrade, post-upgrade snapshot, then clear selection.
    session.run("content state")
    session.run("content upgrade")
    session.run("content state")
    session.run("content select")
    session.run("content unselect all")


def _drive_phase_a_downloads(session: ConsoleSession, server: ContentServer) -> None:
    """Exercise HTTP, redirect, untrusted-TLS, TCP-fallback, odd-archive, and bad-type downloads."""
    before_scen = server.request_count()
    session.run("content update scenario")
    server.wait_requests(before_scen + 1)
    session.poll_state(("120, Scenario,", "124, Scenario,"))
    session.run("content download")
    for cid in DOWNLOAD_IDS:
        session.run("content unselect all")
        session.run(f"content select {cid}")
        session.run("content download")
        session.wait_line(f"Completed download of {cid}.")

    # Odd gzip/tar archives: failing 129-131 precede succeeding 132-135 in one batch.
    session.run("content unselect all")
    for cid in (129, 130, 131, 132, 133, 134, 135):
        session.run(f"content select {cid}")
    session.run("content download")
    for cid in (132, 133, 134, 135):
        session.wait_line(f"Completed download of {cid}.")

    # Invalid content type on download closes the connection.
    session.run("content unselect all")
    session.run("content select 124")
    session.run("content download")
    session.wait_line("Content server connection closed.")


def _drive_phase_b_malformed(session: ConsoleSession, server: ContentServer) -> None:
    """Exercise invalid content type, unknown/client packet types, and truncated dependencies."""
    server.enter_phase_b()
    session.run("content update base")
    session.wait_line("Content server connection established.")
    session.wait_line("Content server connection closed.")

    session.run("content update heightmap")
    session.wait_line("Content server connection established.")
    session.wait_line("[tcp/content] Received illegal packet")
    session.wait_line("[tcp/content] Received illegal packet type 0")
    session.poll_state(("170, Heightmap,",))

    session.run("content update ai")
    session.wait_line("[tcp/content] Received invalid packet type 0")
    server.close_active()
    session.wait_line("Content server connection closed.")
    session.run("script")


@dataclass
class PassContext:
    """Shared local endpoints and runtime settings for one role's three passes."""

    binary: Path
    source: Path
    role_dir: Path
    timeout: int
    base_env: dict[str, str]
    server: ContentServer
    httpd_port: int
    secure_port: int
    refused: int
    ports: dict[int, str] = field(default_factory=dict)


def _run_pass_main(ctx: PassContext) -> tuple[list[str], list[str], list[str]]:
    """Pass 1: `-D` content session covering Phase A and Phase B."""
    run_dir = ctx.role_dir / "pass1-main"
    game_port = _free_dedicated_port(ctx.ports)
    ctx.ports[game_port] = "game1"
    _write_dedicated_config(
        run_dir, ctx.binary, game_port, "pause\necho CONTENT_READY\n"
    )
    install_content_files(run_dir)
    env = ctx.base_env | {
        "OTTD_CONTENT_SERVER_CS": f"localhost:{ctx.server.port}",
        "OTTD_CONTENT_MIRROR_URI": f"http://127.0.0.1:{ctx.httpd_port}/mirror",
        "OTTD_SURVEY_URI": f"http://127.0.0.1:{ctx.refused}/survey",
        "OTTD_COORDINATOR_CS": f"127.0.0.1:{ctx.refused}",
        "OTTD_STUN_CS": f"127.0.0.1:{ctx.refused}",
    }
    peers: list[Peer] = []
    try:
        with core.game_slot():
            peer = admin_protocol.launch(
                ctx.binary,
                run_dir,
                ["-D", "-g", str(ctx.source), "-d", "net=9"],
                ctx.timeout,
                env,
            )
            peers.append(peer)
            session = ConsoleSession(peer)
            session.ack_mark = peer.wait("CONTENT_READY") + 1
            _drive_phase_a_lists(session, ctx.server)
            _drive_phase_a_downloads(session, ctx.server)
            _drive_phase_b_malformed(session, ctx.server)
            session.exit_cleanly()
    finally:
        if problems := clean_up(peers):
            raise StepExpired("pass1 cleanup: " + "; ".join(problems))
    return peer.lines, typed(run_dir), downloads(run_dir)


def _run_pass_refusal(ctx: PassContext) -> list[str]:
    """Pass 2: `-D` refusal check against a closed loopback port."""
    run_dir = ctx.role_dir / "pass2-refusal"
    game_port = _free_dedicated_port(ctx.ports)
    ctx.ports[game_port] = "game2"
    _write_dedicated_config(
        run_dir, ctx.binary, game_port, "pause\necho REFUSAL_READY\n"
    )
    env = ctx.base_env | {
        "OTTD_CONTENT_SERVER_CS": f"127.0.0.1:{ctx.refused}",
        "OTTD_CONTENT_MIRROR_URI": f"http://127.0.0.1:{ctx.refused}/mirror",
        "OTTD_SURVEY_URI": f"http://127.0.0.1:{ctx.refused}/survey",
        "OTTD_COORDINATOR_CS": f"127.0.0.1:{ctx.refused}",
        "OTTD_STUN_CS": f"127.0.0.1:{ctx.refused}",
    }
    peers: list[Peer] = []
    try:
        with core.game_slot():
            peer = admin_protocol.launch(
                ctx.binary,
                run_dir,
                ["-D", "-g", str(ctx.source), "-d", "net=9"],
                ctx.timeout,
                env,
            )
            peers.append(peer)
            session = ConsoleSession(peer)
            session.ack_mark = peer.wait("REFUSAL_READY") + 1
            session.run("content update ai")
            session.wait_line("Content server connection failed.")
            peer.wait(
                f"Could not connect to 127.0.0.1:{ctx.refused} (IPv4): Connection refused"
            )
            session.exit_cleanly()
    finally:
        if problems := clean_up(peers):
            raise StepExpired("pass2 cleanup: " + "; ".join(problems))
    return peer.lines


def _wait_survey_ready(peer: Peer, ready_log: Path) -> None:
    """Wait until `scripts/game_start.scr` flushes `SURVEY_READY` into `ready_log`."""
    deadline = time.monotonic() + patient(STEP_LIMIT)
    while True:
        if ready_log.is_file() and "SURVEY_READY" in ready_log.read_text(
            errors="surrogateescape"
        ):
            return
        with peer.condition:
            if peer.ended or peer.process.poll() is not None:
                raise RuntimeError(
                    f"pass3 exited before SURVEY_READY; last line: {peer.last()}"
                )
        if time.monotonic() >= deadline:
            raise StepExpired(
                f"pass3 missing SURVEY_READY in {ready_log}; last line: {peer.last()}"
            )
        time.sleep(0.01)


def _run_pass_survey(ctx: PassContext) -> list[str]:
    """Pass 3: `-vsdl` exit-survey run triggered via `OPENTTD_NET_SDL_QUIT_FILE`."""
    run_dir = ctx.role_dir / "pass3-survey"
    run_dir.mkdir(parents=True)
    ready_log = run_dir / "survey-ready.log"
    quit_file = run_dir / "quit-now"
    core.write_config(
        cast(
            core.Scenario,
            {
                "kind": "save",
                "settings": {
                    "gui": {"autosave_on_exit": "true", "threaded_saves": "false"},
                    "network": {"participate_survey": "yes"},
                },
            },
        ),
        ctx.binary.parent,
        run_dir,
    )
    (run_dir / "scripts").mkdir()
    (run_dir / "scripts/game_start.scr").write_text(
        f"script {ready_log}\necho SURVEY_READY\nscript\n"
    )
    env = ctx.base_env | {
        "OPENTTD_NET_SDL_QUIT_FILE": str(quit_file),
        "OTTD_SURVEY_URI": f"http://127.0.0.1:{ctx.httpd_port}/survey",
        "OTTD_CONTENT_SERVER_CS": f"127.0.0.1:{ctx.refused}",
        "OTTD_CONTENT_MIRROR_URI": f"http://127.0.0.1:{ctx.refused}/mirror",
        "OTTD_COORDINATOR_CS": f"127.0.0.1:{ctx.refused}",
        "OTTD_STUN_CS": f"127.0.0.1:{ctx.refused}",
    }
    args = [
        "-vsdl",
        "-b32bpp-anim",
        "-r",
        "640x480",
        "-g",
        str(ctx.source),
        "-d",
        "net=9,driver=1",
    ]
    peers: list[Peer] = []
    try:
        with core.game_slot():
            peer = admin_protocol.launch(ctx.binary, run_dir, args, ctx.timeout, env)
            peers.append(peer)
            peer.wait_limit = patient(STEP_LIMIT)
            peer.wait("[driver:1] using thread for game-loop")
            _wait_survey_ready(peer, ready_log)
            quit_file.touch()
            if peer.exited("SDL_QUIT") != 0:
                raise RuntimeError("pass3: failed exit")
            if not peer.joined():
                raise StepExpired("pass3: log open after exit")
    finally:
        if problems := clean_up(peers):
            raise StepExpired("pass3 cleanup: " + "; ".join(problems))
    return peer.lines


@dataclass(frozen=True)
class RoleSetup:
    """Shared scenario inputs for running all three content-protocol passes."""

    source: Path
    folder: Path
    context: ssl.SSLContext
    net_preload: str


def _run_role(
    role: str, setup: RoleSetup, job: core.Job
) -> tuple[list[str], list[str]]:
    """Run all three passes for one role and return `(trace, typed_lines)`."""
    server = ContentServer()
    mirror: list[str] = []
    secure = SecureServer(setup.context)
    httpd = _MirrorServer(mirror, secure.port)
    closed = socket.socket()
    closed.bind(("127.0.0.1", 0))
    refused = closed.getsockname()[1]
    threading.Thread(target=httpd.serve_forever, daemon=True).start()
    ctx = PassContext(
        binary=job.binaries[role],
        source=setup.source,
        role_dir=setup.folder / role,
        timeout=job.timeout,
        base_env=job.env
        | {"LD_PRELOAD": setup.net_preload, "OPENTTD_NET_LOOPBACK": "1"},
        server=server,
        httpd_port=httpd.server_address[1],
        secure_port=secure.port,
        refused=refused,
        ports={
            server.port: "server",
            refused: "refused",
            httpd.server_address[1]: "http",
            secure.port: "secure",
        },
    )
    try:
        pass1_log, typed_lines, download_lines = _run_pass_main(ctx)
        pass2_log = _run_pass_refusal(ctx)
        pass3_log = _run_pass_survey(ctx)
    finally:
        httpd.shutdown()
        httpd.server_close()
        server.close()
        secure.close()
        closed.close()

    trace = observe_lines(normalize_log(pass1_log, ctx.ports))
    trace += observe_lines(normalize_log(pass2_log, ctx.ports))
    trace += [
        "refusal Content server connection failed."
        for line in pass2_log
        if "Content server connection failed." in line
    ]
    trace += observe_lines(normalize_log(pass3_log, ctx.ports))
    trace += server.log + mirror + secure.log + typed_lines + download_lines
    return trace, typed_lines


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if "content_protocol" not in scenario:
        return scenario
    folder = job.out / scenario["name"] / "input"
    source, _ = core.normalize(Path(scenario["save"]), folder / "normalized")
    scenario = {**scenario, "save": str(source)}
    setup = RoleSetup(
        source=source,
        folder=folder,
        context=certificate(folder),
        net_preload=preload.net_preload(
            job.out, job.env, is_sanitized=core.sanitized()
        ),
    )
    traces: dict[str, list[str]] = {}
    for role in core.ROLES:
        trace, typed_lines = _run_role(role, setup, job)
        traces[role] = trace
        (job.out / f"{NAME}-{role}-trace.json").write_text(
            json.dumps(trace, indent=2) + "\n"
        )
        check_trace(role, trace, typed_lines)
    if traces["reference"] != traces["candidate"]:
        first = core.first_difference(traces["reference"], traces["candidate"])
        raise RuntimeError(f"content protocol traces differ at {first}")
    core.findings(result)["content_protocol"] = len(traces["reference"])
    core.findings(result)["content_protocol_sha256"] = hashlib.sha256(
        json.dumps(traces["reference"]).encode()
    ).hexdigest()
    return scenario
