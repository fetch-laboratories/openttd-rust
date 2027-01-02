"""Default content-client protocol, dependency and download observations against local servers.

A scripted TCP content server and HTTP mirror on loopback replace the live content
service. Both record every request; the console adapter records callbacks, state and
errors. Inputs are synthesized here, so no third-party content is fetched or stored.
Transfers with redirects, errors and an untrusted certificate, a survey, and addresses and
listening sockets are observed on the same run. So is the game list: servers that answer a
query in every version of the game info, a peer that answers a search over UDP, servers added
by hand, and a rescan of the NewGRFs. Every server is this scenario's own.
"""

import gzip
import hashlib
import http.server
import io
import json
import re
import selectors
import socket
import ssl
import struct
import subprocess
import tarfile
import threading
from dataclasses import dataclass
from pathlib import Path
from typing import Any, cast

from . import core, newgrf_loading
from .console_adapter import CLOCK_STEP, RESOLVER_ORDER, console_adapter

NAME = "content-protocol"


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
FILES = {cid: archive(cid) for cid in (120, 121, 122, 123, 125, 126, 128)} | ODD


def kind_of(cid: int) -> int:
    return MUSIC if cid == 135 else SCENARIO


def library(name: str, short: str, api: str = "AI") -> dict[str, bytes]:
    """An installed library's files, which the scanner registers (#1194)."""
    info = (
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
        "library.nut": info.encode(),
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
    info = (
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
    return {"info.nut": info.encode(), "main.nut": main.encode()}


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

# A second NewGRF, which only the `rescan` step puts in place.
LATER_ID = b"OR\x13\x95"
LATER = newgrf_loading.grf(
    [b"\x08\x08" + LATER_ID + b"Later\0Found by a later scan.\0"], 1
)

# The revision both builds take here: that of no tag, so that its hash alone can match.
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
    """The game info as a server of the version sends it (`network_game_info.h`), with four
    NewGRFs, of which the first is installed and the last has no name."""

    version: int
    storage: int = 1
    revision: bytes = REVISION
    name: bytes = b"Server730"
    date: int = 730000
    start: int = 712000
    landscape: int = 1
    # Whether the server knows the names of its NewGRFs.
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
            # The companies, and once the most spectators.
            (version >= 2, bytes((9, 3, 77))),
            (True, self.name + b"\0" + self.revision + b"\0"),
            # Once the server's language.
            (version < 6, bytes([2])),
            (True, bytes((1, 25, 7, 4))),
            (version < 3, struct.pack("<HH", 20000, 11000)),
            (version < 6, b"An old map\0"),
            (True, struct.pack("<HHBB", 512, 1024, self.landscape, 1)),
        )
        return b"".join(data for sent, data in parts if sent)


OTHER_NAME = REVISION.replace(b"fixture", b"branch")
# What each scripted game server answers a query with.
GAMES = {
    **{f"V{version}": GameInfo(version).encode() for version in range(1, 8)},
    "V0": b"\0" + GameInfo(7).encode()[1:],
    "V8": b"\x08" + GameInfo(7).encode()[1:],
    **{
        f"V{version}S{storage}": GameInfo(version, storage=storage).encode()
        for version in (6, 7)
        for storage in (0, 2, 3)
    },
    "UNNAMED": GameInfo(7, names=False).encode(),
    "LANDSCAPE": GameInfo(7, landscape=4).encode(),
    "LATEST": GameInfo(7, date=0xFFFFFFFF, start=0xFFFFFFFF).encode(),
    "BACKWARDS": GameInfo(5, date=712000, start=730000).encode(),
    "LONG": GameInfo(7, name=b"n" * 100, revision=b"r" * 50).encode(),
    # The name has no end, and nothing follows it.
    "ENDLESS": GameInfo(7, name=b"cut").encode().partition(b"cut")[0] + b"cut",
    "HASH": GameInfo(7, revision=OTHER_NAME).encode(),
    "FOREIGN": GameInfo(7, revision=REVISION[:-1] + b"9").encode(),
    "NOHASH": GameInfo(7, revision=b"15.3").encode(),
    # The peer of the search, and two servers added by hand.
    "PEER": GameInfo(7, name=b"Peer730").encode(),
    "ADDED": GameInfo(7, name=b"Added730").encode(),
    "REMOVED": GameInfo(7, name=b"Removed730").encode(),
}
QUERIED = [name for name in GAMES if name not in ("PEER", "ADDED", "REMOVED")]

# What the servers that give no game info answer a query with: a packet, or nothing. The last
# keeps the connection, and the one before it closes it.
SERVER_FULL, SERVER_BANNED, SERVER_ERROR, SERVER_WELCOME = 0, 1, 3, 16
NOT_EXPECTED, KICKED = 7, 12
REFUSALS = {
    "FULL": packet(SERVER_FULL),
    "BANNED": packet(SERVER_BANNED),
    "TOO_OLD": packet(SERVER_ERROR, bytes([NOT_EXPECTED])),
    "ERROR": packet(SERVER_ERROR, bytes([KICKED])),
    "ILLEGAL": packet(SERVER_WELCOME, bytes(4)),
    "HANGUP": b"",
    "SILENT": b"",
}

LISTS = {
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
    # The installed items, each with its checksum and with another.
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
    # Invalid content type: the client closes.
    1: [info(0, 160, 10, b"invalid")],
    # Unknown and client-only packet types, then a valid info in a later batch.
    8: [packet(9, b"\1"), packet(0), info(8, 170, 10, b"music", uid=0x170)],
    # Truncated dependencies mark the socket quit; the next packet is invalid.
    9: [
        packet(
            SERVER_INFO, info_payload(9, 180, 10, b"short", deps=(100, 101, 102))[:-9]
        ),
        info(9, 181, 10, b"after"),
    ],
}
EXTRA = {
    103: info(AI, 103, 50, b"epsilon", deps=(100,), uid=0x46),
    # Same key as 100 with an empty name: the stub keeps its address and name.
    100: info(AI, 100, 1000, b"", deps=(101, 102), uid=0x41, version=b"2.0"),
    110: info(AI, 110, 10, b"", uid=0x4141, md5=bytes(16)),
}


class ContentServer:
    """One connection at a time, logging each client packet in order."""

    def __init__(self) -> None:
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        self.log: list[str] = []
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def serve(self) -> None:
        index = 0
        while True:
            try:
                conn, _ = self.listener.accept()
            except OSError:
                return
            with conn:
                self.handle(conn, index)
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

    def respond(self, request: bytes) -> bytes:
        kind, body = request[2], request[3:]
        if kind == 0:
            return b"".join(LISTS.get(body[0], []))
        if kind == 1:
            count = struct.unpack_from("<H", body)[0]
            ids = struct.unpack_from(f"<{count}I", body, 2)
            return b"".join(EXTRA.get(i, info(AI, i, 0, b"")) for i in ids)
        if kind in (2, 3):
            width = 21 if kind == 3 else 5
            keys = [body[1 + i * width : 6 + i * width] for i in range(body[0])]
            return b"".join(
                EXTRA[110]
                for key in keys
                if key == bytes([AI]) + struct.pack("<I", 0x4141)
            )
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
        if cid == 128:
            # The rest never arrives; the client cancels with the file open.
            return out + packet(SERVER_CONTENT, chunks[0])
        return (
            out
            + b"".join(packet(SERVER_CONTENT, chunk) for chunk in chunks)
            + packet(SERVER_CONTENT)
        )

    def close(self) -> None:
        self.listener.close()


# The original's answers to addresses and connection strings, which the Rust test reads too.
CASES = core.ROOT / "rust/openttd-kernels/src/address/cases.txt"


def agent(value: str | None) -> str:
    """The user agent without the revision, in which the two builds differ."""
    return re.sub(r"^OpenTTD/\S+$", "OpenTTD/<revision>", value or "-")


class Replies(http.server.BaseHTTPRequestHandler):
    """How the scenario's HTTP server answers."""

    protocol_version = "HTTP/1.0"

    def reply(self, status: int, body: bytes, length: int | None = None) -> None:
        self.send_response(status)
        self.send_header("Content-Length", str(len(body) if length is None else length))
        self.end_headers()
        self.wfile.write(body)
        self.wfile.flush()

    def fetch(self) -> None:
        """The transfers of the `fetch` steps."""
        _, _, kind, *rest = self.path.split("/")
        if kind == "redirect" and rest[0] != "0":
            self.send_response(302)
            self.send_header("Location", f"/fetch/redirect/{int(rest[0]) - 1}")
            self.send_header("Content-Length", "0")
            self.end_headers()
        elif kind == "short":
            self.reply(200, b"0123456789", 100)
        elif kind.isdigit():
            self.reply(int(kind), b"error")
        else:
            self.reply(200, b"arrived")


def mirror_line(cid: int, url: str, size: int | str | None = None) -> str:
    """The mirror's answer for one content."""
    return f"{cid},{SCENARIO},{len(FILES[cid]) if size is None else size},{url}\n"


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


def mirror_handler(log: list[str]) -> type[http.server.BaseHTTPRequestHandler]:
    class Mirror(Replies):
        def log_message(self, format: str, *args: Any) -> None:  # noqa: A002, ANN401
            pass

        def note(self) -> None:
            """What the server sees of a request."""
            headers = " ".join(
                f"{name}={self.headers.get(name, '-')}"
                for name in ("Content-Type", "Accept")
            )
            log.append(
                f"request {self.command} {self.path} {self.request_version} "
                f"{headers} agent={agent(self.headers.get('User-Agent'))}"
            )

        def do_POST(self) -> None:
            self.note()
            body = self.rfile.read(int(self.headers["Content-Length"]))
            if self.path == "/survey":
                # A survey names the time, machine and compiler, so only stable invariants are kept.
                log.extend(survey_summary(body))
                return self.reply(200, b"")
            if self.path.startswith("/fetch/"):
                log.append(f"fetch {body.decode()!r}")
                return self.fetch()
            log.append(f"post {body.decode()!r}")
            ids = [int(i) for i in body.split()]
            port = cast(http.server.HTTPServer, self.server).server_port
            files = f"http://127.0.0.1:{port}/files"
            if ids in ([121], [128]):
                return self.reply(500, b"")
            lines = {
                120: mirror_line(120, f"{files}/s120.tar.gz"),
                122: mirror_line(122, "ottd://fallback"),
                123: mirror_line(123, f"{files}/stall/s123.tar.gz"),
                125: mirror_line(125, f"{files}/s125.tar.gz", "abc"),
                126: mirror_line(126, f"{files}/s126tar"),
            }
            self.reply(200, "".join(lines[i] for i in ids if i in lines).encode())

        def do_GET(self) -> None:
            self.note()
            if self.path.startswith("/fetch/"):
                return self.fetch()
            log.append(f"get {self.path}")
            name = self.path.rsplit("/", 1)[-1]
            data = FILES[int(name[1:4])]
            if "/stall/" in self.path:
                # Half the body, then silence until the client gives up.
                self.reply(200, data[: len(data) // 2], len(data))
                threading.Event().wait(5)
                return
            self.reply(200, data)

    return Mirror


# The mark of a step that is a line of the console, not one of the fixture's.
TYPED = "> "
CONSOLE_LOG = "content.txt"

STEPS = [
    "listen",
    # Metadata, stubs and dependency resolution.
    f"update {AI}",
    "wait info 4",
    "state",
    "select 100",
    "idle 600",
    "wait info 1",
    "state",
    "tree 103",
    "tree 100",
    "select 104",
    "state",
    "unselect 100",
    "state",
    "toggle 102",
    "toggle 101",
    "state",
    "selectall",
    "state",
    "unselectall",
    "state",
    "extid 1 3:4141:00000000000000000000000000000000 3:4242:000102",
    "wait info 1",
    "extid 0 3:4141:00 4:5151:00",
    "wait info 1",
    "address 100",
    "ids 100 999",
    "wait info 1",
    "idle 300",
    "address 100",
    "state",
    f"update {SOUNDS}",
    "wait info 2",
    "upgrade",
    "state",
    # Installed AI libraries: already here, or an upgrade.
    f"update {AI_LIBRARY}",
    "wait info 4",
    "state",
    # The other installed content.
    f"update {NEWGRF}",
    f"wait info {2 * len(CONTENT)}",
    "state",
    # Downloads: HTTP, mirror failure, fallback URL, bad lines and cancellation.
    "unselectall",
    f"update {SCENARIO}",
    f"wait info {len(FILES) + 1}",
    *[
        step
        for cid in (120, 121, 122, 125, 126)
        for step in ("unselectall", f"select {cid}", "download 0", "wait complete 1")
    ],
    "unselectall",
    "select 124",
    "download 1",
    "wait disconnect 1",
    "state",
    "unselectall",
    "select 123",
    "mark",
    "download 0",
    "wait progress 1",
    "cancel",
    "idle 3000",
    "state",
    # Each of the odd archives, whose data and end come in one packet each.
    *[
        step
        for cid in ODD
        for step in (
            "unselectall",
            f"select {cid}",
            "mark",
            "download 1",
            f"wait progress {(len(ODD[cid]) + 999) // 1000 + 1}",
        )
    ],
    "state",
    # What a user types, with the console's own callback, up to the last connection.
    f"{TYPED}script <log>",
    "clear",
    "close",
    "mark",
    f"{TYPED}content",
    f"{TYPED}content update ai",
    "wait info 4",
    f"{TYPED}content state",
    f"{TYPED}content state ALPHA",
    f"{TYPED}content select",
    f"{TYPED}content select 100",
    f"{TYPED}content select",
    "idle 600",
    "wait info 1",
    f"{TYPED}content select",
    f"{TYPED}content select all",
    f"{TYPED}content select x",
    f"{TYPED}content unselect",
    f"{TYPED}content unselect x",
    f"{TYPED}content unselect 100",
    f"{TYPED}content select",
    f"{TYPED}content select 101",
    f"{TYPED}content unselect all",
    f"{TYPED}content select",
    f"{TYPED}content nothing",
    f"{TYPED}content update scenario",
    f"wait info {len(FILES) + 1}",
    f"update {SOUNDS}",
    "wait info 2",
    f"{TYPED}content upgrade",
    f"{TYPED}content select",
    f"{TYPED}content unselect all",
    f"{TYPED}content download",
    f"{TYPED}content select 120",
    f"{TYPED}content download",
    "wait complete 1",
    # Malformed packets.
    "update 1",
    "wait disconnect 1",
    "update 8",
    "wait info 1",
    "idle 300",
    "update 9",
    "wait info 1",
    "idle 600",
    "close",
    "wait disconnect 1",
    "state",
    # Fallback cancellation leaves the file open, as the original does.
    "unselectall",
    "select 128",
    "mark",
    "download 0",
    "wait progress 1",
    "cancel",
    "idle 300",
    "state",
    "clear",
    "state",
    # Transfers: the last redirect libcurl follows and the first it does not, errors of the
    # server and the connection, and a certificate nobody trusts.
    "fetch HTTP /fetch/redirect/5",
    "fetch HTTP /fetch/redirect/6",
    "fetch HTTP /fetch/404",
    "fetch HTTP /fetch/429",
    "fetch HTTP /fetch/short",
    "fetch CLOSED /fetch/closed",
    "fetch HTTPS /fetch/secure",
    "fetch HTTP /fetch/form a=1",
    "fetch HTTP /fetch/json {1}",
    "survey",
    "addresses",
    # Connecting: a server that refuses, and a name with two addresses of which one refuses.
    "mark",
    "env OTTD_CONTENT_SERVER_CS REFUSED",
    "connect",
    "wait fail 1",
    "env OTTD_CONTENT_SERVER_CS NAMED",
    "connect",
    "wait connect 1",
    "close",
    "wait disconnect 1",
    f"{TYPED}script",
    # Queries: no server, those that give no game info, and an invite code asked for twice
    # while the Game Coordinator refuses. The query of the server that hangs up stays until its
    # 5 seconds have passed, which they have before those of the silent one.
    "query REFUSED 1",
    *[f"query {name} 1" for name in REFUSALS],
    "query CODE 2",
    # The game info of every version, and what each answer leaves in the game list.
    *[step for name in QUERIED for step in (f"query {name} 1", f"game {name}")],
    # A search over UDP, whose peer answers with a good and with bad datagrams.
    "search",
    "game PEER",
    # Another search is sent only when the last one has run for 300 turns.
    "search-again",
    # Servers added by hand and not, one of them twice, and one removed.
    "add EMPTY 1 0",
    "add ADDED 0 0",
    "add ADDED 1 1",
    "add REMOVED 1 0",
    "add V7 1 0",
    "add REFUSED 0 1",
    "games",
    "remove REMOVED",
    "games",
    "hosts",
    # The last step: the scan runs after it, without one file and with another.
    "rescan offered.grf later.grf",
]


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


def install(scenario: dict[str, Any], run_dir: Path) -> None:
    if "content_protocol" not in scenario:
        return
    for item in CONTENT:
        target = run_dir / item.folder
        target.mkdir(parents=True, exist_ok=True)
        for file, data in item.files.items():
            (target / file).write_bytes(data)
    (run_dir / "newgrf" / "later.grf.off").write_bytes(LATER)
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


def game_args(scenario: Scenario) -> list[str]:
    """The lines on transfers, lookups, listening and connecting, for the run that has the
    steps."""
    probed = "content_protocol" in scenario and "console" in scenario
    return ["-d", "net=9"] if probed else []


def console_line(step: str, run_dir: Path) -> str:
    """The console's line for a step."""
    if step.startswith(TYPED):
        return step.removeprefix(TYPED).replace("<log>", str(run_dir / CONSOLE_LOG))
    return f"content_probe {step}"


def typed(run_dir: Path) -> list[str]:
    """What the console said while its log was open, without the times."""
    log = (run_dir / CONSOLE_LOG).read_text(errors="surrogateescape")
    return [
        "typed " + re.sub(r"^\[[-0-9: ]+\] ", "", line)
        for line in log.splitlines()
        if "Console log" not in line and line
    ]


def downloads(run_dir: Path) -> list[str]:
    """The files that the downloads left, each with its checksum."""
    folder = run_dir / "content_download"
    return [
        f"file {path.relative_to(folder)} {hashlib.md5(path.read_bytes()).hexdigest()}"
        for path in sorted(folder.rglob("*"))
        if path.is_file()
    ]


def installed_states(trace: list[str]) -> dict[int, str]:
    """The last state and upgrade flag of each offer of an installed item."""
    states: dict[int, str] = dict.fromkeys(INSTALLED_STATES, "absent")
    for line in trace:
        fields = line.split()
        if line.startswith("CONTENT state ") and int(fields[2]) in states:
            states[int(fields[2])] = " ".join(
                field for field in fields if field.startswith(("state=", "upgrade="))
            )
    return states


# Already here (state 3) for the matching checksum; an upgrade for the other.
INSTALLED_STATES = {
    cid: "state=0 upgrade=true" if cid % 2 else "state=3 upgrade=false"
    for cid in (
        *range(190, 190 + 2 * len(INSTALLED)),
        *range(FIRST_CONTENT, FIRST_CONTENT + 2 * len(CONTENT)),
    )
}


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    folder.mkdir(parents=True, exist_ok=True)
    source = folder / "content-protocol.cpp"
    # Relative include so ccache shares entries across worktrees (#1798).
    source.write_text(
        '#include "content_protocol-console.cpp"\n'
        + fixture_revision((build / "generated/rev.cpp").read_text())
    )
    return console_adapter(
        build,
        folder,
        env,
        source,
        "content_protocol",
        wraps=CLOCK_STEP + RESOLVER_ORDER,
        replace_objects=("generated/rev.cpp.o",),
        native_test_support=True,
    )


def observe(
    run: Run, server: ContentServer, mirror: list[str], ports: dict[int, str]
) -> list[str]:
    """Ordered callbacks, state, errors and requests; HTTP chunk sizes become totals, and
    this run's ports the names of what listens there."""
    log = [
        re.sub(
            r":(\d+)\b",
            lambda m: f":<{ports[int(m[1])]}>" if int(m[1]) in ports else m[0],
            line,
        )
        for line in run["log"]
    ]
    lines = [
        line
        for line in log
        if line.startswith("CONTENT ") or "[tcp/content]" in line or "integer" in line
    ]
    totals: dict[str, int] = {}
    trace = []
    for line in lines:
        if line.startswith("CONTENT progress "):
            _, _, cid, amount = line.split()
            if int(amount) > 0:
                totals[cid] = totals.get(cid, 0) + int(amount)
            continue
        trace.append(line)
    trace += [f"bytes {cid} {total}" for cid, total in sorted(totals.items())]
    # Lines of the worker thread have no order to those of the game's, so each kind has its own.
    trace += [
        line
        for pattern in LINES
        for line in log
        if re.match(r"dbg: \[net:\d\] " + pattern, line)
    ]
    trace += [line for line in log if line.startswith(("ADDRESS ", "server "))]
    return trace + server.log + mirror


# The kinds of debug lines the trace takes.
LINES = (
    # The sizes of a transfer's parts follow the transport.
    r"HTTP (?!callback: \d+ bytes)",
    r"(Using certificate|No certificate)",
    r"(getaddrinfo|Could not|Listening|Setting|Failed to get)",
    r"(Detected broadcast|  \d+\) )",
    r"Survey: ",
    # The connecter's own, from the game's thread and the resolver's.
    r"(\S+ (resolved in:|did not resolve)|- |Attempting to connect|Connected to|Timeout)",
    r"(NetworkQueryServer|Query::|Coordinator::)",
    # Discovery.
    r"(\[udp\]|Received a packet with|Searching server|Broadcasting to|sendto\(|Server response)",
    r"(Network revision name|Initializing UDP|Closed UDP|Starting network|Network online|Shutting)",
)


REQUIRED = (
    "CONTENT fetched /fetch/redirect/5 done 7",
    "CONTENT fetched /fetch/redirect/6 failed 0",
    "CONTENT fetched /fetch/404 failed 0",
    "CONTENT fetched /fetch/429 failed 0",
    "CONTENT fetched /fetch/short failed 10",
    "CONTENT fetched /fetch/closed failed 0",
    "CONTENT fetched /fetch/secure failed 0",
    "secure handshake refused",
    "CONTENT fetched /fetch/form done 7",
    "CONTENT fetched /fetch/json done 7",
    "fetch 'a=1'",
    "fetch '{1}'",
    "dbg: [net:1] Survey: survey results sent",
    "survey ['date', 'game', 'info', 'key', 'reason', 'schema', 'session']",
    "survey-fields schema=2 reason='exit' key=empty date_utc=True",
    "survey-session ['id', 'savegame_size', 'seconds']",
    "survey-info ['compiler', 'configuration', 'font', 'libraries', 'openttd', 'os', 'plugins']",
    "survey-game ['companies', 'game_script', 'grfs', 'settings', 'timers']",
    "dbg: [net:3] Detected broadcast addresses:",
    "dbg: [net:3] Listening on 127.0.0.1:0 (IPv4)",
    "CONTENT event connect true",
    "CONTENT event connect false",
    "dbg: [net:1] Could not connect to 127.0.0.1:<refused> (IPv4): Connection refused",
    "dbg: [net:6] - [::1]:<server> (IPv6)",
    "dbg: [net:3] Connected to localhost:<server>",
    "dbg: [net:5] - using 127.0.0.1:<server> (IPv4)",
    "CONTENT queried REFUSED status=0",
    "CONTENT queried FULL status=2",
    "CONTENT queried BANNED status=3",
    "CONTENT queried TOO_OLD status=4",
    "CONTENT queried ERROR status=0",
    "CONTENT queried ILLEGAL status=0",
    "CONTENT queried HANGUP status=0",
    "CONTENT patient SILENT",
    "CONTENT queried SILENT status=0",
    "dbg: [net:0] Timeout while waiting for response from 127.0.0.1:<HANGUP>",
    "dbg: [net:0] Timeout while waiting for response from 127.0.0.1:<SILENT>",
    "CONTENT queried CODE status=0",
    "dbg: [net:9] Coordinator::SendConnectToClient(+content574)",
    *[f"CONTENT queried {name} status=1" for name in QUERIED],
    "CONTENT ended search",
    "CONTENT searched again 0=true 299=false 300=true",
    "dbg: [net:0] [udp] Received illegal packet from 127.0.0.1:<PEER> (IPv4)",
    "dbg: [net:0] [udp] Received packet type 0 on wrong port from 127.0.0.1:<PEER> (IPv4)",
    "dbg: [net:1] Received a packet with mismatching size from 127.0.0.1:<PEER> (IPv4)",
    "dbg: [net:3] Server response from 127.0.0.1:<PEER> (IPv4)",
    "peer datagram 030000",
    "server 127.0.0.1:<ADDED>",
    "server 127.0.0.1:<V7>",
    "CONTENT rescanned",
    "CONTENT event complete 120",
    "get /files/s120.tar.gz",
    "get /files/stall/s123.tar.gz",
    "CONTENT event complete 121",
    "CONTENT event complete 122",
    "CONTENT event complete 125",
    "CONTENT event complete 126",
    "CONTENT event progress-failed 123",
    *[f"CONTENT event complete {cid}" for cid in (132, 133, 134, 135)],
    "CONTENT address 100 same=true",
    "typed Content server connection established.",
    "typed Content server connection failed.",
    "typed Content server connection closed.",
    "typed Completed download of 120.",
    f"typed 151, Base sound, Selected, newer, {NULL_SOUNDS:08X}, {MD5.hex().upper()}",
    "dbg: [net:0] [tcp/content] Received illegal packet",
    "dbg: [net:0] [tcp/content] Received illegal packet type 0",
    "dbg: [net:0] [tcp/content] Received invalid packet type 0",
)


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
        # Closing alone does not wake the thread that waits for a client.
        self.listener.shutdown(socket.SHUT_RDWR)
        self.thread.join(timeout=30)
        self.listener.close()
        if self.thread.is_alive():
            raise RuntimeError("the secure server does not end")


class GameServers:
    """A game server per answer of `REFUSALS` and `GAMES`, and the peer that a search over UDP
    finds.

    What waits at two sockets at once has no order that this thread can see, so each socket
    has a log of its own."""

    def __init__(self) -> None:
        self.datagrams: list[str] = []
        self.queries: dict[str, list[str]] = {name: [] for name in REFUSALS | GAMES}
        self.selector = selectors.DefaultSelector()
        self.ports: dict[int, str] = {}
        self.silent: list[socket.socket] = []
        for name in self.queries:
            listener = socket.create_server(("127.0.0.1", 0))
            self.ports[listener.getsockname()[1]] = name
            self.selector.register(listener, selectors.EVENT_READ, name)
        peer = next(port for port, name in self.ports.items() if name == "PEER")
        self.udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.udp.bind(("127.0.0.1", peer))
        self.selector.register(self.udp, selectors.EVENT_READ, "")
        self.wake, self.waker = socket.socketpair()
        self.selector.register(self.wake, selectors.EVENT_READ, None)
        self.answered = False
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def environment(self) -> dict[str, str]:
        """The address of each server, by its name."""
        out = {
            f"CONTENT_PROBE_{name}": f"127.0.0.1:{port}"
            for port, name in self.ports.items()
        }
        return out | {"CONTENT_PROBE_UDP": out["CONTENT_PROBE_PEER"].split(":")[1]}

    @property
    def log(self) -> list[str]:
        """The datagrams, then the queries to each server, in one order."""
        return self.datagrams + [line for log in self.queries.values() for line in log]

    def serve(self) -> None:
        stopping = False
        while True:
            events = self.selector.select(0 if stopping else None)
            ready = [key for key, _ in events if key.data is not None]
            if not ready:
                # Only the waker is ready. What came before it may show up in one more look.
                if stopping:
                    return
                stopping = True
            for key in ready:
                if key.data == "":
                    self.discover()
                else:
                    self.answer(cast(socket.socket, key.fileobj), key.data)

    def answer(self, listener: socket.socket, name: str) -> None:
        conn, _ = listener.accept()
        conn.settimeout(10)
        request = conn.recv(3)
        self.queries[name].append(f"game {name} {request.hex()}")
        if name == "SILENT":
            self.silent.append(conn)
            return
        with conn:
            conn.sendall(REFUSALS[name] if name in REFUSALS else packet(6, GAMES[name]))

    def discover(self) -> None:
        data, sender = self.udp.recvfrom(2048)
        self.datagrams.append(f"peer datagram {data.hex()}")
        if self.answered:
            return
        self.answered = True
        # A wrong size, no type, an unknown type, a client's own type, and the answer.
        for answer in ("090001", "0200", "030007", "030000", "030001"):
            self.udp.sendto(bytes.fromhex(answer), sender)

    def close(self) -> None:
        """End the servers; their log is complete afterwards."""
        self.waker.send(b"x")
        self.thread.join(timeout=30)
        alive = self.thread.is_alive()
        for key in list(self.selector.get_map().values()):
            cast(socket.socket, key.fileobj).close()
        for conn in self.silent:
            conn.close()
        self.waker.close()
        self.selector.close()
        if alive:
            raise RuntimeError("the game servers do not end")


def host_list(run_dir: Path) -> list[str]:
    """The servers the game keeps in its private configuration file."""
    text = (run_dir / "private.cfg").read_text()
    section = text.partition("\n[servers]\n")[2].partition("\n[")[0]
    return [
        f"server {line.partition(' =')[0]}" for line in section.splitlines() if line
    ]


def check_trace(role: str, trace: list[str], status: int | str | None) -> None:
    """A build's trace holds what every step provokes, and the original's answers."""
    missing = [marker for marker in REQUIRED if marker not in trace]
    missing += [
        f"{cid}: {state}"
        for cid, state in installed_states(trace).items()
        if state != INSTALLED_STATES[cid]
    ]
    cases = [
        f"ADDRESS {line}"
        for line in CASES.read_text().splitlines()
        if not line.startswith("#")
    ]
    answers = [line for line in trace if line.startswith("ADDRESS ")]
    if answers != cases:
        first = core.first_difference(cases, answers)
        raise RuntimeError(f"{role}: {CASES.name} differs at {first}")
    if status or missing or any("CONTENT timeout" in line for line in trace):
        raise RuntimeError(f"{role}: missing content protocol evidence {missing}")


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if "content_protocol" not in scenario:
        return scenario
    folder = job.out / scenario["name"] / "input"
    source, _ = core.normalize(Path(scenario["save"]), folder / "normalized")
    scenario = {**scenario, "save": str(source)}
    executables = job.prepared_console("content_protocol", adapter, folder)
    context = certificate(folder)
    traces: dict[str, list[str]] = {}
    for role in core.ROLES:
        server = ContentServer()
        mirror: list[str] = []
        httpd = http.server.ThreadingHTTPServer(
            ("127.0.0.1", 0), mirror_handler(mirror)
        )
        httpd.daemon_threads = True
        secure = SecureServer(context)
        # Bound but not listening: the port refuses, and nobody else can take it.
        closed = socket.socket()
        closed.bind(("127.0.0.1", 0))
        refused = closed.getsockname()[1]
        games = GameServers()
        run_dir = folder / role / "capture"
        address = f"http://127.0.0.1:{httpd.server_address[1]}"
        threading.Thread(target=httpd.serve_forever, daemon=True).start()
        try:
            capture = cast(
                core.Scenario,
                {
                    **scenario,
                    # The scan that the last step asks for runs in the next game loop.
                    "ticks": 4,
                    "console": [console_line(step, run_dir) for step in STEPS],
                },
            )
            run = core.run_game(
                capture,
                executables[role],
                job.builds[role],
                run_dir,
                job.timeout,
                {
                    **job.env,
                    **games.environment(),
                    "CONTENT_PROBE_NEWGRF": str(run_dir / "newgrf"),
                    "OTTD_CONTENT_SERVER_CS": f"127.0.0.1:{server.port}",
                    "OTTD_CONTENT_MIRROR_URI": address + "/mirror",
                    "OTTD_SURVEY_URI": address + "/survey",
                    "CONTENT_PROBE_CASES": str(CASES),
                    "CONTENT_PROBE_CLOSED": f"http://127.0.0.1:{refused}",
                    "CONTENT_PROBE_CODE": "+content574",
                    "CONTENT_PROBE_HTTP": address,
                    "CONTENT_PROBE_HTTPS": f"https://127.0.0.1:{secure.port}",
                    "CONTENT_PROBE_NAMED": f"localhost:{server.port}",
                    "CONTENT_PROBE_REFUSED": f"127.0.0.1:{refused}",
                    "OTTD_COORDINATOR_CS": f"127.0.0.1:{refused}",
                    "OTTD_STUN_CS": f"127.0.0.1:{refused}",
                },
                False,
                # The original HTTP queue requires its native HttpThread worker.
                native_threads=True,
            )
        finally:
            httpd.shutdown()
            httpd.server_close()
            server.close()
            secure.close()
            games.close()
            closed.close()
        ports = {server.port: "server", refused: "refused"}
        ports |= games.ports
        run["log"] += host_list(run_dir)
        traces[role] = observe(run, server, mirror + secure.log + games.log, ports)
        traces[role] += typed(run_dir) + downloads(run_dir)
        # Successful scenario directories are removed by the shared runner.
        (job.out / f"{NAME}-{role}-trace.json").write_text(
            json.dumps(traces[role], indent=2) + "\n"
        )
        check_trace(role, traces[role], run["exit"])
    if traces["reference"] != traces["candidate"]:
        first = core.first_difference(traces["reference"], traces["candidate"])
        raise RuntimeError(f"content protocol traces differ at {first}")
    core.findings(result)["content_protocol"] = len(traces["reference"])
    core.findings(result)["content_protocol_sha256"] = hashlib.sha256(
        json.dumps(traces["reference"]).encode()
    ).hexdigest()
    return {**scenario, "executables": executables}
