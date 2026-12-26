"""Default content-client protocol, dependency and download observations against local servers.

A scripted TCP content server and HTTP mirror on loopback replace the live content
service. Both record every request; the console adapter records callbacks, state and
errors. Inputs are synthesized here, so no third-party content is fetched or stored.
Transfers with redirects, errors and an untrusted certificate, a survey, and addresses and
listening sockets are observed on the same run; every server is this scenario's own.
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
from dataclasses import dataclass
from pathlib import Path
from typing import Any, cast

from . import core, newgrf_loading
from .console_adapter import RESOLVER_ORDER, console_adapter

NAME = "content-protocol"


class Scenario(core.Scenario, total=False):
    content_protocol: bool


Run = core.Run

NEWGRF, AI, AI_LIBRARY, SCENARIO, HEIGHTMAP, SOUNDS = 2, 3, 4, 5, 6, 7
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


def archive(cid: int) -> bytes:
    data = f"content 667 fixture {cid}\n".encode()
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w", format=tarfile.USTAR_FORMAT) as tar:
        member = tarfile.TarInfo(f"s{cid}/readme.txt")
        member.size = len(data)
        tar.addfile(member, io.BytesIO(data))
    return gzip.compress(buffer.getvalue(), mtime=0)


FILES = {cid: archive(cid) for cid in (120, 121, 122, 123, 125, 126, 128)}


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
        info(SCENARIO, cid, len(data), f"s{cid}".encode(), uid=cid)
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
            struct.pack("<BII", SCENARIO, cid, len(data)) + f"s{cid}\0".encode(),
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
                # A survey names the time and the machine, so only its form is kept.
                log.append(f"survey {sorted(json.loads(body))}")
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
    "ids 100 999",
    "wait info 1",
    "idle 300",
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
    "wait info 8",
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
    # Queries: no server, a full one, and an invite code asked for twice while the Game
    # Coordinator refuses.
    "query REFUSED 1",
    "query FULL 1",
    "query CODE 2",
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
    return console_adapter(
        build,
        folder,
        env,
        core.ROOT / "tools/simulation/content_protocol-console.cpp",
        "content_protocol",
        wraps=RESOLVER_ORDER,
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
    trace += [line for line in log if line.startswith("ADDRESS ")]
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
    "CONTENT queried CODE status=0",
    "dbg: [net:9] Coordinator::SendConnectToClient(+content574)",
    "CONTENT event complete 120",
    "get /files/s120.tar.gz",
    "get /files/stall/s123.tar.gz",
    "CONTENT event complete 121",
    "CONTENT event complete 122",
    "CONTENT event complete 125",
    "CONTENT event complete 126",
    "CONTENT event progress-failed 123",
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


class FullServer:
    """A game server that answers a query with `PACKET_SERVER_FULL`."""

    def __init__(self) -> None:
        self.log: list[str] = []
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def serve(self) -> None:
        try:
            conn, _ = self.listener.accept()
        except OSError:
            return
        with conn:
            conn.settimeout(10)
            self.log.append(f"query {conn.recv(3).hex()}")
            conn.sendall(packet(0))

    def close(self) -> None:
        """End the server; its log is complete afterwards."""
        # Closing alone does not wake a thread that still waits for a client.
        self.listener.shutdown(socket.SHUT_RDWR)
        self.thread.join(timeout=30)
        self.listener.close()


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if "content_protocol" not in scenario:
        return scenario
    folder = job.out / scenario["name"] / "input"
    source, _ = core.normalize(Path(scenario["save"]), folder / "normalized")
    scenario = {**scenario, "save": str(source)}
    executables = job.prepared_console("content_protocol", adapter, folder)
    context = certificate(folder)
    cases = [
        f"ADDRESS {line}"
        for line in CASES.read_text().splitlines()
        if not line.startswith("#")
    ]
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
        full = FullServer()
        address = f"http://127.0.0.1:{httpd.server_address[1]}"
        threading.Thread(target=httpd.serve_forever, daemon=True).start()
        try:
            capture = cast(
                core.Scenario,
                {**scenario, "console": [f"content_probe {step}" for step in STEPS]},
            )
            run = core.run_game(
                capture,
                executables[role],
                job.builds[role],
                folder / role / "capture",
                job.timeout,
                {
                    **job.env,
                    "OTTD_CONTENT_SERVER_CS": f"127.0.0.1:{server.port}",
                    "OTTD_CONTENT_MIRROR_URI": address + "/mirror",
                    "OTTD_SURVEY_URI": address + "/survey",
                    "CONTENT_PROBE_CASES": str(CASES),
                    "CONTENT_PROBE_CLOSED": f"http://127.0.0.1:{refused}",
                    "CONTENT_PROBE_CODE": "+content574",
                    "CONTENT_PROBE_FULL": f"127.0.0.1:{full.port}",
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
            full.close()
            closed.close()
        ports = {server.port: "server", refused: "refused", full.port: "full"}
        traces[role] = observe(run, server, mirror + secure.log + full.log, ports)
        # Successful scenario directories are removed by the shared runner.
        (job.out / f"{NAME}-{role}-trace.json").write_text(
            json.dumps(traces[role], indent=2) + "\n"
        )
        missing = [marker for marker in REQUIRED if marker not in traces[role]]
        states = installed_states(traces[role])
        missing += [
            f"{cid}: {state}"
            for cid, state in states.items()
            if state != INSTALLED_STATES[cid]
        ]
        answers = [line for line in traces[role] if line.startswith("ADDRESS ")]
        if answers != cases:
            first = core.first_difference(cases, answers)
            raise RuntimeError(f"{role}: {CASES.name} differs at {first}")
        if (
            run["exit"]
            or missing
            or any("CONTENT timeout" in line for line in traces[role])
        ):
            raise RuntimeError(f"{role}: missing content protocol evidence {missing}")
    if traces["reference"] != traces["candidate"]:
        first = core.first_difference(traces["reference"], traces["candidate"])
        raise RuntimeError(f"content protocol traces differ at {first}")
    core.findings(result)["content_protocol"] = len(traces["reference"])
    core.findings(result)["content_protocol_sha256"] = hashlib.sha256(
        json.dumps(traces["reference"]).encode()
    ).hexdigest()
    return {**scenario, "executables": executables}
