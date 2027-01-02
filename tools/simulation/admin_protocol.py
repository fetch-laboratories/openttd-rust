"""Default admin-port protocol observations against a dedicated server of each build.

A Python admin peer speaks the admin protocol to a dedicated server of the
reference and of the candidate, which both still run the original's C++ admin
socket when this scenario is written, so every expectation is the original's.
A plain game client of the same build joins, founds a company and quits, and a
first-party Game Script answers admin-port events. Packets, connection states,
the server's admin debug lines and the client's chat log are compared per step.
The server is driven by RCON and its standard input; both games are unmodified
binaries preloaded with `libopenttd_net_preload.so`, and the client connects
through `network_proxy.py` so its decrypted commands are verified directly.
"""

import datetime
import hashlib
import json
import re
import shutil
import signal
import socket
import struct
import subprocess
import threading
import time
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path
from typing import TypedDict, cast

from . import (
    core,
    crypto_peer,
    multiplayer,
    network_protocol,
    newgrf_loading,
    preload,
)
from .network_protocol import Peer, StepExpired, clean_up, patience, patient
from .network_proxy import ProxySet, ProxyTarget

NAME = "admin-protocol"
HOST = "127.0.0.2"  # Host HTTP/TLS probes use 127.0.0.1 (#629).
BANNED = "127.0.0.3"
PASSWORD = "admin574"
CLIENT_COMMAND = 29  # PacketGameType::PACKET_CLIENT_COMMAND
SERVER_COMMAND = 30  # PacketGameType::PACKET_SERVER_COMMAND
VERSION = "574"
SEED, NEW_SEED = 1999, 2024
# The server's NewGRFs, by file: one of its game, and one of its [newgrf-static].
GRFS = {
    f"{name}.grf": newgrf_loading.grf(
        [b"\x08\x08OR\x57" + mark + f"{label}\0Fixture.\0".encode()], 1
    )
    for name, mark, label in (
        ("named", b"\x01", "Named574"),
        ("static", b"\x02", "Static574"),
    )
}
GAME = core.ROOT / "tools/simulation/admin-protocol-game"
# A real X25519 keypair authorized on the server, plus an unregistered client keypair.
AUTHORIZED_SECRET = bytes.fromhex(multiplayer.AUTH_SECRET)
AUTHORIZED_KEY = multiplayer.AUTH_PUBLIC
UNREGISTERED_SECRET = bytes(range(1, 33))
RCON_KEY = "CD" * 32
COMPANY_KEY_UPPER = "A" * 64
COMPANY_KEY_NONHEX = "z" * 64
MAX_ADMINS = 16
MONTH_SCRIPT = "client_month.scr"
CLIENT_CHAT, SELF_NAME = "client574", "Self574"
# Each wait of a session; the authorisation timeout alone takes ten seconds.
STEP_LIMIT = 60
# The game runs at its own speed for about 33 days of 74 ticks of 30 ms.
PUSH_LIMIT = 240
_PORTS = threading.Lock()

# PacketAdminType (network/core/tcp_admin.h).
JOIN, QUIT, UPDATE_FREQUENCY, POLL, CHAT, RCON, GAMESCRIPT, PING = range(8)
EXTERNAL_CHAT, JOIN_SECURE, AUTH_RESPONSE = range(8, 11)
FULL, BANNED_PACKET, ERROR, PROTOCOL, WELCOME, NEWGAME, SHUTDOWN = range(100, 107)
DATE, CLIENT_JOIN, CLIENT_INFO, CLIENT_UPDATE, CLIENT_QUIT = range(107, 112)
CLIENT_ERROR, COMPANY_NEW, COMPANY_INFO, COMPANY_UPDATE = range(112, 116)
COMPANY_REMOVE, COMPANY_ECONOMY, COMPANY_STATS, SERVER_CHAT = range(116, 120)
SERVER_RCON, CONSOLE, CMD_NAMES, _, SERVER_GAMESCRIPT, RCON_END = range(120, 126)
PONG, CMD_LOGGING, AUTH_REQUEST, ENABLE_ENCRYPTION = range(126, 130)
# NetworkAuthenticationMethod (network/network_crypto.h).
AUTH_PAKE, AUTH_AUTHORIZED_KEY = 1, 2
# AdminUpdateType and AdminUpdateFrequency's bits.
U_DATE, U_CLIENT, U_COMPANY, U_ECONOMY, U_STATS, U_CHAT, U_CONSOLE = range(7)
U_NAMES, U_LOGGING, U_SCRIPT, U_END = range(7, 11)
POLL_F, DAILY, WEEKLY, MONTHLY, AUTOMATIC = 1, 2, 4, 8, 64
ALL = 0xFFFFFFFF

LINE = re.compile(r"dbg: \[net:(\d)\] (\[(?:tcp/)?admin\] .*)$")
REVISION = re.compile(r"Network revision name: (.*)$")


class Scenario(core.Scenario, total=False):
    admin_protocol: bool


class Step(TypedDict):
    """One step's observations: each admin's compared packets, the admins
    open and closed at its end, and the server's admin lines."""

    packets: dict[str, list[str]]
    open: list[str]
    closed: list[str]
    lines: list[str]


class Observation(TypedDict):
    """One build's run: its steps, the console packets of debug origin each
    step received (kept, not compared), the client's chat log, and the
    decrypted `PACKET_CLIENT_COMMAND` wire bytes sent by the client."""

    steps: dict[str, Step]
    debug: dict[str, list[str]]
    chat: list[str]
    client_commands: list[str]
    allow_list: list[str]


def text(*parts: str) -> bytes:
    return b"".join(part.encode() + b"\0" for part in parts)


def u8(value: int) -> bytes:
    return bytes((value,))


def u16(value: int) -> bytes:
    return struct.pack("<H", value)


def u32(value: int) -> bytes:
    return struct.pack("<I", value)


def strings(data: bytes, offset: int, count: int) -> tuple[list[bytes], int]:
    """`count` NUL-terminated strings from `offset`, and the offset after them."""
    out = []
    for _ in range(count):
        end = data.index(b"\0", offset)
        out.append(data[offset:end])
        offset = end + 1
    return out, offset


@dataclass
class Admin:
    """One admin-port connection; `packets` holds every packet it received."""

    label: str
    sock: socket.socket
    packets: list[bytes] = field(default_factory=list)
    closed: bool = False
    # Logged in: a ping ends its steps. Retired: closed and recorded.
    active: bool = False
    retired: bool = False
    taken: int = 0
    buffer: bytes = b""
    send_cipher: crypto_peer.Aead | None = None
    recv_cipher: crypto_peer.Aead | None = None
    pending_keys: tuple[bytes, bytes] | None = None

    def send(self, kind: int, payload: bytes = b"") -> None:
        if self.send_cipher is not None:
            ciphertext, mac = self.send_cipher.write(u8(kind) + payload)
            self.sock.sendall(u16(len(ciphertext) + 18) + mac + ciphertext)
            return
        self.sock.sendall(u16(len(payload) + 3) + u8(kind) + payload)

    def _decode_frame(self, raw: bytes, size: int) -> bytes:
        if self.recv_cipher is not None:
            if len(raw) < 17:
                raise RuntimeError(f"{self.label}: encrypted frame size {size}")
            return self.recv_cipher.read(raw[16:], raw[:16])
        if raw[0] == ENABLE_ENCRYPTION and self.pending_keys is not None:
            if len(raw) != 25:
                raise RuntimeError(f"{self.label}: enable-encryption size {len(raw)}")
            c2s, s2c = self.pending_keys
            nonce = raw[1:]
            self.send_cipher = crypto_peer.Aead(c2s, nonce)
            self.recv_cipher = crypto_peer.Aead(s2c, nonce)
            self.pending_keys = None
        return raw

    def pump(self, deadline: float) -> None:
        """Read what arrives before `deadline`; EOF or a reset marks it closed."""
        self.sock.settimeout(max(0.01, deadline - time.monotonic()))
        try:
            data = self.sock.recv(65536)
        except TimeoutError:
            return
        except ConnectionResetError:
            if self.buffer:
                raise RuntimeError(f"{self.label}: reset inside a frame") from None
            data = b""
        if not data:
            if self.buffer:
                raise RuntimeError(
                    f"{self.label}: closed inside a frame ({self.buffer.hex()})"
                )
            self.closed = True
            return
        self.buffer += data
        while len(self.buffer) >= 2:
            size = struct.unpack_from("<H", self.buffer)[0]
            # Packet::ParsePacketSize: a frame holds its size and type.
            if size < 3:
                raise RuntimeError(f"{self.label}: frame size {size}")
            if len(self.buffer) < size:
                break
            raw = self.buffer[2:size]
            self.buffer = self.buffer[size:]
            self.packets.append(self._decode_frame(raw, size))

    def until(
        self, done: Callable[[], bool], what: str, limit: int = STEP_LIMIT
    ) -> None:
        limit = patient(limit)
        deadline = time.monotonic() + limit
        while not done():
            if self.closed:
                raise RuntimeError(f"{self.label}: closed before {what}")
            if time.monotonic() >= deadline:
                raise StepExpired(f"{self.label}: no {what} within {limit} s")
            self.pump(deadline)

    def count(self, kind: int) -> int:
        return sum(packet[0] == kind for packet in self.packets[self.taken :])

    def expect(self, kind: int, count: int = 1) -> None:
        self.until(lambda: self.count(kind) >= count, f"{count} of packet {kind}")

    def ping(self, token: int) -> None:
        self.send(PING, u32(token))
        pong = u8(PONG) + u32(token)
        self.until(lambda: pong in self.packets[self.taken :], f"pong {token}")

    def wait_closed(self) -> None:
        limit = patient(STEP_LIMIT)
        deadline = time.monotonic() + limit
        while not self.closed:
            if time.monotonic() >= deadline:
                raise StepExpired(f"{self.label}: open {limit} s after refusal")
            self.pump(deadline)

    def take(self) -> list[bytes]:
        new, self.taken = self.packets[self.taken :], len(self.packets)
        return new


def masked(packet: bytes) -> str | None:
    """The packet as compared: hex, with the parts that differ by run masked.
    None for a console packet of debug origin, whose place is not compared."""
    kind = packet[0]
    if kind == WELCOME:
        (name, _revision), offset = strings(packet, 1, 2)
        return f"{packet[:1].hex()}{text(name.decode()).hex()}<revision>{packet[offset:].hex()}"
    if kind == AUTH_REQUEST:
        return f"{packet[:2].hex()}<key and nonce: {len(packet) - 2} bytes>"
    if kind == ENABLE_ENCRYPTION:
        return f"{packet[:1].hex()}<nonce: {len(packet) - 1} bytes>"
    if kind == CMD_LOGGING:
        return f"{packet[:-4].hex()}<frame>"
    if kind == CONSOLE and strings(packet, 1, 1)[0][0] != b"console":
        return None
    return packet.hex()


def console_text(packet: bytes) -> str:
    """A console packet as origin and text."""
    origin, text_ = strings(packet, 1, 2)[0]
    return f"{origin.decode()}: {text_.decode(errors='replace')}"


def debug_line(line: str) -> str | None:
    """A server line of the admin socket, as compared: its level and text,
    with the listener's frame cut."""
    if not (match := LINE.search(line)) or "Ping from 'monitor'" in match[2]:
        return None
    return f"{match[1]} " + re.sub(r" on frame \d+$", " on frame <frame>", match[2])


@dataclass
class Session:
    """One dedicated server and every admin connection of one run of the steps."""

    server: Peer
    admin_port: int
    game_port: int
    peers: list[Peer]
    admins: list[Admin] = field(default_factory=list)
    steps: dict[str, Step] = field(default_factory=dict)
    debug: dict[str, list[str]] = field(default_factory=dict)
    mark: int = 0
    token: int = 1000
    monitor: Admin | None = None
    revision: str = ""
    proxies: ProxySet | None = None
    client_commands: list[str] = field(default_factory=list)

    def __post_init__(self) -> None:
        # The server's waits within the steps last this scenario's step.
        self.server.wait_limit = patient(STEP_LIMIT)

    def connect(self, label: str, source: str = "127.0.0.1") -> Admin:
        sock = socket.create_connection(
            (HOST, self.admin_port),
            timeout=patient(STEP_LIMIT),
            source_address=(source, 0),
        )
        admin = Admin(label, sock)
        self.admins.append(admin)
        return admin

    def admin(self, label: str, *updates: tuple[int, int]) -> Admin:
        """A connection logged in with the plain password and registered for
        `updates`, each an update type and a frequency set."""
        admin = self.connect(label)
        admin.send(JOIN, text(PASSWORD, label, VERSION))
        admin.expect(WELCOME)
        admin.active = True
        for kind, frequency in updates:
            admin.send(UPDATE_FREQUENCY, u16(kind) + u16(frequency))
        if updates:
            # The registrations hold before any later packet of another admin.
            self.token += 1
            admin.ping(self.token)
        return admin

    def console(self, command: str) -> None:
        """A command typed on the server's standard input."""
        assert self.server.process.stdin is not None
        self.server.process.stdin.write(command + "\n")
        self.server.process.stdin.flush()

    def sync(self) -> None:
        """Wait until the server has handled what the monitor sent."""
        assert self.monitor is not None
        self.token += 1
        self.monitor.ping(self.token)

    def rcon(self, command: str) -> None:
        monitor = self.monitor
        assert monitor is not None
        monitor.send(RCON, text(command))
        end = u8(RCON_END) + text(command)
        monitor.until(
            lambda: end in monitor.packets[monitor.taken :], f"rcon {command}"
        )

    def lines(self, pattern: str, count: int = 1) -> None:
        """Wait until `count` server lines since the step began contain `pattern`."""
        self.server.wait(pattern, count, after=self.mark)

    def record(self, step: str) -> None:
        """Close a step: ping each logged-in open admin so that nothing more is
        on its way, ping the monitor to delimit the server's lines, and keep
        what each admin received, whether it is open, and the step's lines."""
        monitor = self.monitor
        assert monitor is not None
        current = [admin for admin in self.admins if not admin.retired]
        for admin in current:
            if admin.active and not admin.closed and admin is not monitor:
                self.token += 1
                admin.ping(self.token)
        self.token += 1
        marker = f"Ping from 'monitor' ({VERSION}): {self.token}"
        monitor.ping(self.token)
        self.lines(marker)
        lines = self.server.lines[self.mark :]
        end = next(n for n, line in enumerate(lines) if line.endswith(marker))
        self.mark += end + 1
        packets: dict[str, list[str]] = {}
        debug: list[str] = []
        for admin in current:
            new = admin.take()
            self.check_welcomes(admin, new)
            compared = [m for p in new if (m := masked(p)) is not None]
            debug += [console_text(p) for p in new if masked(p) is None]
            if admin is monitor:
                compared = [m for m in compared if not m.startswith(f"{PONG:x}")]
            if compared:
                packets[admin.label] = compared
            admin.retired = admin.closed
        self.debug[step] = debug
        self.steps[step] = {
            "packets": packets,
            "open": sorted(a.label for a in current if not a.closed),
            "closed": sorted(a.label for a in current if a.closed),
            "lines": [d for line in lines[:end] if (d := debug_line(line))],
        }

    def check_welcomes(self, admin: Admin, packets: list[bytes]) -> None:
        """Each welcome's masked revision is the one this build's server
        announced."""
        for packet in packets:
            if packet[0] == WELCOME:
                revision = strings(packet, 1, 2)[0][1].decode()
                if revision != self.revision:
                    raise RuntimeError(
                        f"{admin.label}: welcome revision {revision!r} is not "
                        f"the server's {self.revision!r}"
                    )

    def refusal(self, step: str, *packets: tuple[int, bytes]) -> None:
        """A fresh connection that sends `packets` and is closed for them. The
        server prints its lines before it closes the socket.

        When `packets` starts with `JOIN` followed by post-login packets, wait
        for `WELCOME` before sending the rest so the server flushes `PROTOCOL`
        and `WELCOME` before closing the socket.
        """
        admin = self.connect(step)
        if len(packets) > 1 and packets[0][0] == JOIN:
            admin.send(*packets[0])
            admin.expect(WELCOME)
            packets = packets[1:]
        for kind, payload in packets:
            admin.send(kind, payload)
        admin.wait_closed()
        self.record(step)

    def quit(self, admin: Admin) -> None:
        admin.send(QUIT)
        admin.wait_closed()


def write_config(folder: Path, binary: Path, network: dict[str, str]) -> None:
    folder.mkdir(parents=True)
    settings = {
        "gui": {"threaded_saves": "false"},
        "game_creation": {"map_x": "6", "map_y": "6"},
        # So that `start_ai` is refused.
        "ai": {"ai_in_multiplayer": "false"},
        "network": {"participate_survey": "no"} | network,
    }
    core.write_config(
        cast(core.Scenario, {"kind": "save", "settings": settings}),
        binary.parent,
        folder,
    )


def start(
    binary: Path,
    folder: Path,
    arguments: list[str],
    env: dict[str, str],
    output: int = subprocess.PIPE,
) -> subprocess.Popen[str]:
    """Start a game that writes to the file descriptor `output`, or to a pipe."""
    command = [str(binary), "-X", "-x", "-c", str(folder / "openttd.cfg"), "-snull"]
    command += ["-mnull", *arguments]
    (folder / "command.json").write_text(json.dumps(command))
    return core.open_own_game(
        command,
        folder,
        env
        | {
            "HOME": str(folder),
            "XDG_DATA_HOME": str(folder / "data"),
            "XDG_CONFIG_HOME": str(folder / "config"),
            "XDG_CACHE_HOME": str(folder / "cache"),
            "SDL_VIDEODRIVER": "offscreen",
        },
        output,
    )


def launch(
    binary: Path, folder: Path, arguments: list[str], timeout: int, env: dict[str, str]
) -> Peer:
    return Peer(start(binary, folder, arguments, env), folder, timeout)


def install_grfs(folder: Path) -> None:
    (folder / "newgrf").mkdir()
    for name, data in GRFS.items():
        (folder / "newgrf" / name).write_bytes(data)


def start_server(
    binary: Path,
    folder: Path,
    ports: tuple[int, int],
    timeout: int,
    env: dict[str, str],
) -> Peer:
    """A dedicated server of a generated map, paused from its first tick, with
    the echo Game Script, the plain admin login allowed and one authorized key."""
    admin_port, game_port = ports
    write_config(
        folder,
        binary,
        {
            "server_game_type": "local",
            "server_port": str(game_port),
            "server_admin_port": str(admin_port),
            "server_name": "Admin574",
            "admin_password": PASSWORD,
            "allow_insecure_admin_login": "true",
            # The join pause ends by a command whose frame races the client's.
            "pause_on_join": "false",
            **patience(),
        },
    )
    with (folder / "openttd.cfg").open("a") as config:
        config.write(
            f"\n[server_bind_addresses]\n{HOST} = \n"
            "[game_scripts]\nAdminProtocolEcho = \n"
            "[newgrf]\nnamed.grf = \n"
            "[newgrf-static]\nstatic.grf = \n"
            # A configuration without a version reads its private and secret
            # sections from this file too.
            f"[admin_authorized_keys]\n{AUTHORIZED_KEY} = \n"
        )
    shutil.copytree(GAME, folder / "game/admin-protocol-game")
    install_grfs(folder)
    (folder / "scripts").mkdir()
    (folder / "scripts/game_start.scr").write_text("pause\n")
    for name, script in SERVER_SCRIPTS.items():
        (folder / "scripts" / name).write_text(script)
    return launch(binary, folder, ["-D", "-G", str(SEED), "-d", "net=6"], timeout, env)


def start_client(
    binary: Path, folder: Path, port: int, timeout: int, env: dict[str, str]
) -> Peer:
    """A plain game client that asks for a new company (`#254`)."""
    # A fixed secret key, so the public key the company's allow list logs is
    # the same in every run.
    write_config(
        folder,
        binary,
        {"client_name": "Client574", "client_secret_key": multiplayer.AUTH_SECRET},
    )
    install_grfs(folder)
    # At the first month start after it connects, the client says a line and
    # renames itself: its own chat and set-name packets, paced by the date.
    scripts = folder / "scripts"
    scripts.mkdir()
    (scripts / "on_client.scr").write_text(
        f"schedule on-next-calendar-month scripts/{MONTH_SCRIPT}\n"
    )
    (scripts / MONTH_SCRIPT).write_text(f'say "{CLIENT_CHAT}"\nname {SELF_NAME}\n')
    arguments = ["-n", f"{HOST}:{port}#254", "-vsdl", "-b32bpp-anim", "-r", "640x480"]
    return launch(binary, folder, [*arguments, "-d", "net=3,desync=1"], timeout, env)


def date(packet: bytes) -> datetime.date:
    """A DATE packet's day: OpenTTD counts days from year 0, a leap year."""
    return datetime.date.fromordinal(struct.unpack_from("<I", packet, 1)[0] - 365)


def chat_log(folder: Path) -> list[str]:
    """The `msg:` lines the client's desync log holds, without their prefix.
    From the unpause on, their date is cut: the pause after the pushes lands
    on a day the run's speed decides."""
    logs = sorted(folder.rglob("commands-out.log"))
    if len(logs) != 1:
        raise RuntimeError(f"client: {len(logs)} desync logs")
    lines = []
    running = False
    for line in logs[0].read_text().splitlines():
        if "msg: " not in line:
            continue
        message = line[line.index("msg: ") :]
        running = running or "Game unpaused" in message
        lines.append(
            re.sub(r"^msg: \w+; \w+; ", "msg: <date>; ", message)
            if running
            else message
        )
    return lines


def login(label: str) -> tuple[int, bytes]:
    """The JOIN packet of a refusal that needs a logged-in admin."""
    return (JOIN, text(PASSWORD, label, VERSION))


def before_login(run: Session) -> None:
    # The listener: the pool holds MAX_ADMINS, the monitor among them.
    held = [run.connect(f"held{n}") for n in range(MAX_ADMINS - 1)]
    run.lines("Client connected from", MAX_ADMINS - 1)
    run.connect("full").wait_closed()
    for admin in held:
        admin.sock.close()
        admin.closed = True
    run.lines("has disconnected", MAX_ADMINS - 1)
    run.record("listener-full")
    run.rcon(f"ban {BANNED}")
    run.connect("banned", BANNED).wait_closed()
    run.rcon(f"unban {BANNED}")
    run.record("listener-banned")
    # Send's authorisation timeout, then Receive_ADMIN_JOIN's refusals.
    run.connect("silent").wait_closed()
    run.record("timeout")
    run.refusal("poll-first", (POLL, u8(U_DATE) + u32(0)))
    run.refusal("wrong-password", (JOIN, text("wrong", "refused", VERSION)))
    run.refusal("empty-name", (JOIN, text(PASSWORD, "", VERSION)))
    again = run.admin("join-twice")
    again.send(JOIN, text(PASSWORD, "join-twice", VERSION))
    again.wait_closed()
    run.record("join-twice")
    run.rcon("setting allow_insecure_admin_login off")
    run.refusal("insecure-off", (JOIN, text(PASSWORD, "insecure", VERSION)))
    run.rcon("setting allow_insecure_admin_login on")
    run.record("insecure-on")


def dispatch(run: Session) -> None:
    typed = run.admin("dispatch")
    typed.send(DATE)
    run.record("server-type")
    typed.send(200)
    typed.wait_closed()
    run.record("invalid-type")
    run.quit(run.admin("quit"))
    run.record("quit")
    # Every type with each frequency it allows, each type's whole set, then
    # the console's registration cleared.
    allowed = {
        U_DATE: (1, 2, 4, 8, 16, 32),
        U_CLIENT: (1, 64),
        U_COMPANY: (1, 64),
        U_ECONOMY: (1, 4, 8, 16, 32),
        U_STATS: (1, 4, 8, 16, 32),
        U_CHAT: (64,),
        U_CONSOLE: (64,),
        U_NAMES: (1,),
        U_LOGGING: (64,),
        U_SCRIPT: (64,),
    }
    frequencies = run.admin(
        "frequencies",
        *((kind, bit) for kind, bits in allowed.items() for bit in bits),
        *((kind, sum(bits)) for kind, bits in allowed.items()),
        (U_CONSOLE, 0),
    )
    run.record("frequencies")
    run.quit(frequencies)
    run.record("frequencies-quit")
    run.refusal(
        "frequency-end",
        login("end"),
        (UPDATE_FREQUENCY, u16(U_END) + u16(POLL_F)),
    )
    # The type is read as 16 bits and cast to 8: 0x0100 is the date.
    # It stays open until the pushes, whose daily dates show the cast.
    run.admin("frequency-cast", (0x0100, DAILY))
    run.record("frequency-cast")
    run.refusal(
        "frequency-refused",
        login("refused"),
        (UPDATE_FREQUENCY, u16(U_CHAT) + u16(POLL_F)),
    )


def session_steps(
    run: Session, binary: Path, folder: Path, timeout: int, env: dict[str, str]
) -> None:
    server = run.server
    run.revision = next(m[1] for line in server.lines if (m := REVISION.search(line)))
    run.monitor = run.admin("monitor")
    run.record("login")
    before_login(run)
    dispatch(run)
    events = subscribe(run)
    assert run.proxies is not None
    client_proxy = run.proxies.add("client")
    client = start_client(binary, folder / "client", client_proxy.port, timeout, env)
    client.attach_proxy(client_proxy)
    run.peers.append(client)
    client_id = client_join(run, events)
    game_info(run)
    polls = poll(run, events, client_id)
    rcon_console(run)
    server_commands(run)
    authorized_keys(run, events)
    chat(run, events, client_id)
    game_script(run, events)
    client_moves(run, events, client_id)
    pushes(run, polls, events)
    company_events(run, events, client)
    secure(run)
    newgame_and_exit(run)


def subscribe(run: Session) -> Admin:
    """The client and company admins: one registered for Automatic company
    info alone, one for Poll and Automatic."""
    events = run.admin(
        "events",
        (U_CLIENT, AUTOMATIC),
        (U_COMPANY, AUTOMATIC),
        (U_CHAT, AUTOMATIC),
        (U_LOGGING, AUTOMATIC),
    )
    run.admin("poll-and-automatic", (U_COMPANY, POLL_F | AUTOMATIC))
    run.record("subscribe")
    return events


def client_join(run: Session, events: Admin) -> int:
    """The client, started after `subscribe`, joins and founds a company: the
    founding, the move into the company, then the client's own commands (its
    key on the company's allow list and its president's name), each followed
    by a company update. Returns the client's ID."""
    events.expect(COMPANY_INFO)
    events.expect(CLIENT_UPDATE)
    events.expect(CMD_LOGGING, 3)
    events.expect(COMPANY_UPDATE, 2)
    client_id = struct.unpack_from(
        "<I", next(p for p in events.packets if p[0] == CLIENT_JOIN), 1
    )[0]
    run.record("client-join")
    return client_id


def mask_game_info(raw: bytes) -> str:
    """Hex-encode `PACKET_SERVER_GAME_INFO` with `server_revision` masked while
    preserving the leading `06` packet-type prefix expected by `holds("peer:6")`."""
    from . import coordinator_protocol

    rev_start, rev_end = coordinator_protocol.game_info_revision_span(raw, 1)
    return f"{raw[:rev_start].hex()}<revision>{raw[rev_end:].hex()}"


def decode_game_info(info: str) -> bytes:
    """Decode a plain or `<revision>`-masked hex game-info packet for field checks."""
    head, _, tail = info.partition("<revision>")
    return bytes.fromhex(head) + bytes.fromhex(tail)


def game_info(run: Session) -> None:
    """What the server tells a peer of its game: its NewGRF, its Game Script and
    its password, which is set and cleared while the server runs."""
    answers = [network_protocol.game_info(HOST, run.game_port)]
    for password in ("join574", "*"):
        run.rcon(f"setting network.server_password {password}")
        answers.append(network_protocol.game_info(HOST, run.game_port))
    run.record("game-info")
    run.steps["game-info"]["packets"]["peer"] = [
        mask_game_info(info[2:]) for info in answers
    ]


def poll(run: Session, events: Admin, client_id: int) -> Admin:
    """Polls, while a raw game-port connection holds a socket with no info."""
    with socket.create_connection((HOST, run.game_port), timeout=patient(STEP_LIMIT)):
        run.lines("[server] Client connected from")
        polls = run.admin("polls")
        for kind, d1 in (
            (U_DATE, 0),
            (U_CLIENT, ALL),
            (U_CLIENT, 1),
            (U_CLIENT, client_id),
            (U_CLIENT, UNKNOWN_CLIENT),
            (U_COMPANY, ALL),
            (U_COMPANY, 0),
            (U_COMPANY, INVALID_COMPANY),
            (U_ECONOMY, 0),
            (U_STATS, 0),
            (U_NAMES, 0),
        ):
            polls.send(POLL, u8(kind) + u32(d1))
            # The joined client's ID differs by nothing between builds, but
            # the step name stays fixed whatever it is.
            run.record(f"poll-{kind}-{'client' if d1 == client_id else f'{d1:x}'}")
    events.expect(CLIENT_ERROR)
    run.record("client-error")
    run.refusal("poll-refused", login("refused"), (POLL, u8(U_CHAT) + u32(0)))
    pinger = run.admin("ping")
    pinger.ping(0xDEADBEEF)
    run.record("ping")
    return polls


def is_rcon_debug(packet: bytes) -> bool:
    """Whether `packet` is a CONSOLE packet carrying RCON_DEBUG's two strings."""
    return packet[:1] == bytes((CONSOLE,)) and packet[1:].startswith(
        b"\0".join(RCON_DEBUG) + b"\0"
    )


def rcon_console(run: Session) -> None:
    """RCON replies only to the issuing admin; a typed command reaches the
    console admin, and so does the RCON line, in the `net` category's debug
    packet, when the game loop drains it."""
    console = run.admin("console", (U_CONSOLE, AUTOMATIC))
    run.rcon("echo rcon574")
    run.console("echo stdin574")
    typed = text("console", "stdin574")
    console.until(
        lambda: typed in [p[1:] for p in console.packets[console.taken :]],
        "the typed command's output",
    )
    console.until(
        lambda: any(is_rcon_debug(p) for p in console.packets[console.taken :]),
        "the rcon line from the debug drain",
    )
    run.record("rcon-console")
    run.quit(console)
    run.record("console-quit")


# What a server's admin runs by RCON, each of whose lines is a packet. The last five are refused:
# in multiplayer, by the settings, and on a dedicated server.
SERVER_COMMANDS = (
    "companies",
    "list_cmds",
    "dump_info railtypes",
    "exec scripts/outer.scr",
    "resetengines",
    "start_ai",
    "part",
    "fps_wnd",
    "reload_newgrfs",
)
SERVER_SCRIPTS = {
    "outer.scr": 'echo "outer begins"\nexec scripts/inner.scr\necho "outer ends"\n',
    "inner.scr": 'echo "inner returns"\nreturn\necho never\n',
}


def server_commands(run: Session) -> None:
    """The output of commands that a remote console runs on the server."""
    for command in SERVER_COMMANDS:
        run.rcon(command)
    run.record("server-commands")


def authorized_keys(run: Session, events: Admin) -> None:
    """A key is added to a settings list, refused in the other case, listed, removed
    in the other case, and refused again; then company:1's allow_list exercises live
    CMD_COMPANY_ALLOW_LIST_CTRL (add, case-insensitive duplicate refusal, nonhex add,
    case-insensitive remove, missing remove refusal, re-add) delimited per phase with
    `run.record`, and saved to `allowlist.sav` before company deletion."""
    lower, upper = RCON_KEY.lower(), RCON_KEY
    for command in (
        f"add rcon {upper}",
        f"add rcon {lower}",
        "list rcon",
        f"remove rcon {lower}",
        f"remove rcon {upper}",
        "list rcon",
    ):
        run.rcon(f"authorized_key {command}")
    run.record("authorized-keys")

    company_upper, company_lower = COMPANY_KEY_UPPER, COMPANY_KEY_UPPER.lower()
    run.rcon(f"authorized_key add company:1 {company_upper}")
    events.expect(CMD_LOGGING)
    run.sync()
    run.rcon("authorized_key list company:1")
    run.record("company-allow-add")

    run.rcon(f"authorized_key add company:1 {company_lower}")
    run.rcon(f"authorized_key add company:1 {COMPANY_KEY_NONHEX}")
    events.expect(CMD_LOGGING)
    run.sync()
    run.rcon("authorized_key list company:1")
    run.record("company-allow-dup")

    run.rcon(f"authorized_key remove company:1 {company_lower}")
    events.expect(CMD_LOGGING)
    run.sync()
    run.rcon("authorized_key list company:1")
    run.record("company-allow-remove")

    run.rcon(f"authorized_key remove company:1 {company_upper}")
    run.rcon(f"authorized_key add company:1 {company_upper}")
    events.expect(CMD_LOGGING)
    run.sync()
    run.rcon("authorized_key list company:1")
    run.rcon("save allowlist")
    run.record("company-allow-restore")


def chat(run: Session, events: Admin, client_id: int) -> None:
    """The admin's own chat reaches the client and not the chat admin; the
    server's own `say` reaches both."""
    monitor = run.monitor
    assert monitor is not None
    for action, dest_type, dest in ((3, 0, 0), (5, 2, client_id), (4, 1, 0), (2, 0, 0)):
        monitor.send(
            CHAT, u8(action) + u8(dest_type) + u32(dest) + text(f"chat574 {action}")
        )
    monitor.send(
        EXTERNAL_CHAT, text("source574") + u16(0) + text("user574", "external574")
    )
    run.sync()
    run.console('say "server574"')
    events.expect(SERVER_CHAT)
    run.record("chat")
    run.refusal(
        "chat-refused",
        login("refused"),
        (CHAT, u8(6) + u8(0) + u32(0) + text("money")),
    )
    run.refusal(
        "external-chat-refused",
        login("refused"),
        (EXTERNAL_CHAT, text("source574") + u16(255) + text("user574", "colour")),
    )


def game_script(run: Session, events: Admin) -> None:
    """An echo, and a rename the company admin sees."""
    script = run.admin("script", (U_SCRIPT, AUTOMATIC))
    script.send(GAMESCRIPT, text('{"echo": 574}'))
    script.expect(SERVER_GAMESCRIPT)
    script.send(GAMESCRIPT, text('{"rename": 0, "name": "Admin574 Transport"}'))
    script.expect(SERVER_GAMESCRIPT, 2)
    events.expect(COMPANY_UPDATE)
    run.record("game-script")


def client_moves(run: Session, events: Admin, client_id: int) -> None:
    """The server renames the client and moves it to spectators, so that it
    holds no company while the game runs for the pushes."""
    run.console(f"client_name {client_id} Renamed574")
    events.expect(CLIENT_UPDATE)
    run.record("client-rename")
    run.console(f"move {client_id} 255")
    events.expect(CLIENT_UPDATE)
    run.record("client-move")


def pushes(run: Session, polls: Admin, events: Admin) -> None:
    """The game runs from its paused start to the second day of the next month
    for an admin registered for daily dates and weekly and monthly economy and
    statistics, and for the admin registered by type 0x0100. The packets
    before that day's date are compared. At the month start the client says
    its line and renames itself."""
    admin = run.admin(
        "pushes",
        (U_DATE, DAILY),
        (U_ECONOMY, WEEKLY | MONTHLY),
        (U_STATS, WEEKLY | MONTHLY),
    )
    run.record("push-subscribe")
    cast_type = next(a for a in run.admins if a.label == "frequency-cast")
    start = date(next(p for p in polls.packets if p[0] == DATE))
    second = (start.replace(day=1) + datetime.timedelta(days=32)).replace(day=2)

    def before(stream: Admin) -> int | None:
        new = stream.packets[stream.taken :]
        return next(
            (n for n, p in enumerate(new) if p[0] == DATE and date(p) >= second), None
        )

    run.console("unpause")
    for stream in (admin, cast_type):
        stream.until(
            lambda stream=stream: before(stream) is not None,
            f"the date push of {second}",
            PUSH_LIMIT,
        )
    events.expect(SERVER_CHAT)
    events.expect(CLIENT_UPDATE)
    run.console("pause")
    kept = {
        stream.label: stream.packets[
            stream.taken : stream.taken + cast(int, before(stream))
        ]
        for stream in (admin, cast_type)
    }
    run.quit(admin)
    run.quit(cast_type)
    run.record("pushes")
    for label, packets in kept.items():
        run.steps["pushes"]["packets"][label] = [p.hex() for p in packets]


def check_command_frames(logged: list[bytes], received: list[bytes]) -> None:
    """The log names the frame in which each command runs, which the comparison masks
    because it differs by run. So compare it within the run: a client got the same
    commands, each with its frame, from PACKET_SERVER_COMMAND."""
    # The company, the command and its arguments, then the frame.
    log = {(p[5:-4], struct.unpack("<I", p[-4:])[0]) for p in logged}
    commands = [network_protocol.command(p) for p in received]
    # The client's copy has the error message between the command and the arguments.
    sent = {(c.payload[:3] + c.payload[5:], c.frame) for c in commands}
    if not sent:
        raise RuntimeError("client: received no command")
    if lost := sent - log:
        command, frame = min(lost)
        raise RuntimeError(f"events: no log of {command.hex()} for frame {frame}")


def company_events(run: Session, events: Admin, client: Peer) -> None:
    run.console("reset_company 1")
    events.expect(COMPANY_REMOVE)
    run.record("company-remove")
    client.process.send_signal(signal.SIGTERM)
    events.expect(CLIENT_QUIT)
    events.expect(CLIENT_ERROR)
    if client.exited("its quit signal") != 0:
        raise RuntimeError("client: failed exit")
    if not client.joined():
        raise StepExpired(f"client: log open after exit; last line: {client.last()}")
    check_command_frames(
        [p for p in events.packets if p[0] == CMD_LOGGING],
        network_protocol.packets(client, SERVER_COMMAND),
    )
    assert client.proxy is not None
    run.client_commands = [p.hex() for p in client.proxy.c2s.packets(CLIENT_COMMAND)]
    if not run.client_commands:
        raise RuntimeError("client: sent no PACKET_CLIENT_COMMAND")
    run.record("client-quit")


def _auth_answer(admin: Admin, request: bytes, secret: bytes, password: bytes) -> None:
    if len(request) != 2 + 32 + 24:
        raise RuntimeError(f"{admin.label}: auth request size {len(request)}")
    payload, keys = crypto_peer.auth_response(
        secret, request[2:34], request[34:58], password
    )
    admin.pending_keys = keys
    admin.send(AUTH_RESPONSE, payload)


def _secure_session(
    run: Session,
    name: str,
    mask: int,
    attempts: tuple[tuple[int, bytes, bytes], ...],
    ping_token: int,
) -> None:
    """Complete a real X25519 secure login, verify encrypted traffic, and quit."""
    admin = run.connect(name)
    admin.send(JOIN_SECURE, text(name, VERSION) + u16(mask))
    for index, (expected_method, secret, password) in enumerate(attempts, 1):
        admin.expect(AUTH_REQUEST, index)
        requests = [p for p in admin.packets[admin.taken :] if p[0] == AUTH_REQUEST]
        request = requests[index - 1]
        if request[1] != expected_method:
            raise RuntimeError(
                f"{name}: expected auth method {expected_method}, got {request[1]}"
            )
        _auth_answer(admin, request, secret, password)
    admin.expect(ENABLE_ENCRYPTION)
    admin.expect(PROTOCOL)
    admin.expect(WELCOME)
    admin.ping(ping_token)
    run.quit(admin)
    run.record(name)


def secure(run: Session) -> None:
    """Secure login refusals, real X25519 PAKE and AuthorizedKey logins, method
    fallback, and encrypted post-auth traffic. Method mask bits: 1 key exchange
    only, 2 password (PAKE), 4 authorized key."""
    run.refusal("secure-empty-name", (JOIN_SECURE, text("", VERSION) + u16(6)))
    run.refusal(
        "secure-key-exchange-only", (JOIN_SECURE, text("secure", VERSION) + u16(1))
    )
    failed = bytes(32 + 16 + 8)
    for name, mask, responses in (("secure-password", 2, 1), ("secure-both", 6, 2)):
        admin = run.connect(name)
        admin.send(JOIN_SECURE, text(name, VERSION) + u16(mask))
        for answer in range(responses):
            admin.expect(AUTH_REQUEST, answer + 1)
            admin.send(AUTH_RESPONSE, failed)
        admin.wait_closed()
        run.record(name)
    run.refusal("secure-response-first", (AUTH_RESPONSE, failed))
    _secure_session(
        run,
        "secure-password-ok",
        2,
        ((AUTH_PAKE, UNREGISTERED_SECRET, PASSWORD.encode()),),
        0xCAFE0001,
    )
    _secure_session(
        run,
        "secure-key-ok",
        4,
        ((AUTH_AUTHORIZED_KEY, AUTHORIZED_SECRET, b""),),
        0xCAFE0002,
    )
    _secure_session(
        run,
        "secure-fallback-ok",
        6,
        (
            (AUTH_AUTHORIZED_KEY, UNREGISTERED_SECRET, b""),
            (AUTH_PAKE, UNREGISTERED_SECRET, PASSWORD.encode()),
        ),
        0xCAFE0003,
    )


def newgame_and_exit(run: Session) -> None:
    server = run.server
    active = [a for a in run.admins if a.active and not a.closed]
    run.console(f"newgame {NEW_SEED}")
    for admin in active:
        admin.expect(NEWGAME)
        admin.expect(WELCOME)
    run.record("newgame")
    run.console("exit")
    for admin in active:
        admin.expect(SHUTDOWN)
        admin.wait_closed()
    if server.exited("its exit command") != 0:
        raise RuntimeError("server: failed exit")
    if not server.joined():
        raise StepExpired(f"server: log open after exit; last line: {server.last()}")
    packets = {a.label: a.take() for a in active}
    for admin in active:
        run.check_welcomes(admin, packets[admin.label])
    run.steps["shutdown"] = {
        "packets": {
            label: [m for p in new if (m := masked(p))]
            for label, new in packets.items()
        },
        "open": [],
        "closed": sorted(a.label for a in active),
        "lines": [d for line in server.lines[run.mark :] if (d := debug_line(line))],
    }


def free_ports() -> tuple[int, int]:
    """Two free ports, both probes held while choosing, so they differ."""
    with socket.socket() as first, socket.socket() as second:
        first.bind((HOST, 0))
        second.bind((HOST, 0))
        return int(first.getsockname()[1]), int(second.getsockname()[1])


def close(admins: list[Admin]) -> None:
    for admin in admins:
        admin.sock.close()


def saved_allow_list(folder: Path) -> list[str]:
    """Company 0's saved `PLYR.allow_list` entries from `allowlist.sav`."""
    saves = sorted(folder.rglob("allowlist.sav"))
    if len(saves) != 1:
        raise RuntimeError(f"server: expected 1 allowlist.sav, found {len(saves)}")
    return [
        str(value)
        for field_name, value in core.rows(saves[0], "PLYR")[0].items()
        if field_name.startswith("allow_list[")
    ]


def session(
    binary: Path, folder: Path, timeout: int, env: dict[str, str]
) -> Observation:
    """Every step against one build's server; its observations."""
    peers: list[Peer] = []
    admins: list[Admin] = []
    proxies: ProxySet | None = None
    try:
        with core.game_slot():
            # Held until the server listens, so that the other build's session cannot
            # choose the same free ports.
            with _PORTS:
                ports = free_ports()
                server = start_server(binary, folder / "server", ports, timeout, env)
                peers.append(server)
                server.wait("Game paused")
            proxies = ProxySet(ProxyTarget(HOST, ports[1], AUTHORIZED_SECRET))
            run = Session(server, *ports, peers, admins, proxies=proxies)
            session_steps(run, binary, folder, timeout, env)
    except Exception as error:
        close(admins)
        problems = (
            proxies.close(patient(STEP_LIMIT)) if proxies is not None else []
        ) + clean_up(peers)
        if problems:
            raise RuntimeError(f"{error}; cleanup: " + "; ".join(problems)) from error
        raise
    except BaseException:
        close(admins)
        if proxies is not None:
            proxies.close(patient(STEP_LIMIT))
        clean_up(peers)
        raise
    close(admins)
    problems = (
        proxies.close(patient(STEP_LIMIT)) if proxies is not None else []
    ) + clean_up(peers)
    if problems:
        raise StepExpired("cleanup: " + "; ".join(problems))
    return {
        "steps": run.steps,
        "debug": run.debug,
        "chat": chat_log(folder / "client"),
        "client_commands": run.client_commands,
        "allow_list": saved_allow_list(folder / "server"),
    }


SILENT, PONGS = "silent", "pongs"
QUIET = {f"{kind:02x}" for kind in (PROTOCOL, WELCOME, PONG)}
# What each step must hold on every build before the builds are compared, for
# every step the session runs and no other: `label:type` a packet of that
# type, `label:type*n` at least n of them, `label:open` or `label:closed` a
# connection's state at the step's end, `label:silent` an open admin that
# received nothing but its login and its pongs, `label:pongs` nothing but the
# one pong that ends the step, `label:a,b` a packet of type a followed later by one of type b, and
# `line:text` a server line.
REQUIRED: dict[str, tuple[str, ...]] = {
    "login": ("monitor:103", "monitor:104"),
    "listener-full": (
        "full:100",
        "full:closed",
        "held0:closed",
        "line:Client connected from 127.0.0.1",
    ),
    "listener-banned": ("banned:101", "banned:closed", "line:Banned ip tried to join"),
    "timeout": ("silent:closed", "line:did not send its authorisation"),
    "poll-first": ("poll-first:closed", "line:made an error"),
    "wrong-password": ("wrong-password:closed", "line:made an error"),
    "empty-name": ("empty-name:closed", "line:made an error"),
    "join-twice": ("join-twice:103", "join-twice:closed", "line:made an error"),
    "insecure-off": ("insecure-off:closed", "line:made an error"),
    "insecure-on": ("monitor:125",),
    "server-type": ("dispatch:silent", "line:illegal packet type 107"),
    "invalid-type": ("dispatch:closed", "line:invalid packet type 200"),
    "quit": ("quit:closed", "line:'quit' (574) has disconnected"),
    "frequencies": ("frequencies:silent",),
    "frequencies-quit": ("frequencies:closed",),
    "frequency-end": (
        "frequency-end:103",
        "frequency-end:104",
        "frequency-end:closed",
        "line:Not supported update frequency",
    ),
    "frequency-cast": ("frequency-cast:silent",),
    "frequency-refused": (
        "frequency-refused:103",
        "frequency-refused:104",
        "frequency-refused:closed",
        "line:Not supported update",
    ),
    "subscribe": ("events:silent", "poll-and-automatic:silent"),
    "client-join": (
        "events:108",
        "events:109",
        "events:110",
        "events:113",
        "events:114",
        "events:115*2",
        "events:127*3",
        "poll-and-automatic:silent",
    ),
    "game-info": ("peer:6",),
    "poll-0-0": ("polls:107",),
    "poll-1-ffffffff": ("polls:109*2",),
    "poll-1-1": ("polls:109",),
    "poll-1-client": ("polls:109",),
    f"poll-1-{0x3E7:x}": ("polls:pongs",),
    "poll-2-ffffffff": ("polls:114",),
    "poll-2-0": ("polls:114",),
    "poll-2-7": ("polls:pongs",),
    "poll-3-0": ("polls:117",),
    "poll-4-0": ("polls:118",),
    "poll-7-0": ("polls:122*2",),
    "client-error": ("events:112",),
    "poll-refused": (
        "poll-refused:103",
        "poll-refused:104",
        "poll-refused:closed",
        "line:Not supported poll",
    ),
    "ping": ("ping:126*2",),
    "rcon-console": ("monitor:120", "monitor:125", "console:121"),
    "console-quit": ("console:closed",),
    # The list of the commands, the rail types, and what the others print.
    "server-commands": ("monitor:120*101", "monitor:125*9"),
    # A reply per add, remove and refusal, two lists' titles and one key.
    "authorized-keys": ("monitor:120*7", "monitor:125*6"),
    "company-allow-add": ("monitor:120*4", "monitor:125*2", "events:127"),
    "company-allow-dup": ("monitor:120*6", "monitor:125*3", "events:127"),
    "company-allow-remove": ("monitor:120*4", "monitor:125*2", "events:127"),
    "company-allow-restore": ("monitor:120*8", "monitor:125*4", "events:127"),
    "chat": ("events:119",),
    "chat-refused": (
        "chat-refused:103",
        "chat-refused:104",
        "chat-refused:closed",
        "line:Invalid chat action",
    ),
    "external-chat-refused": (
        "external-chat-refused:103",
        "external-chat-refused:104",
        "external-chat-refused:closed",
        "line:chat colour",
    ),
    "game-script": ("script:124*2", "events:115", "events:127"),
    "client-rename": ("events:110",),
    "client-move": ("events:110",),
    "push-subscribe": ("pushes:silent",),
    "pushes": (
        "pushes:closed",
        "frequency-cast:107",
        "frequency-cast:closed",
        "events:119",
        "events:110",
    ),
    "company-remove": ("events:116", "poll-and-automatic:116", "monitor:116"),
    "client-quit": ("events:111,112",),
    "secure-empty-name": ("secure-empty-name:closed", "line:made an error"),
    "secure-key-exchange-only": ("secure-key-exchange-only:closed", "line:made an"),
    "secure-password": ("secure-password:128", "secure-password:closed"),
    "secure-both": ("secure-both:128*2", "secure-both:closed", "line:trying next"),
    "secure-response-first": ("secure-response-first:closed", "line:made an error"),
    "secure-password-ok": (
        "secure-password-ok:128",
        "secure-password-ok:129",
        "secure-password-ok:103",
        "secure-password-ok:104",
        "secure-password-ok:126",
        "secure-password-ok:closed",
        "line:authenticated",
    ),
    "secure-key-ok": (
        "secure-key-ok:128",
        "secure-key-ok:129",
        "secure-key-ok:103",
        "secure-key-ok:104",
        "secure-key-ok:126",
        "secure-key-ok:closed",
        "line:authenticated",
    ),
    "secure-fallback-ok": (
        "secure-fallback-ok:128*2",
        "secure-fallback-ok:129",
        "secure-fallback-ok:103",
        "secure-fallback-ok:104",
        "secure-fallback-ok:126",
        "secure-fallback-ok:closed",
        "line:trying next",
        "line:authenticated",
    ),
    "newgame": ("monitor:105", "monitor:104", "events:105", "events:104"),
    "shutdown": ("monitor:106", "monitor:closed", "line:has disconnected"),
}
# Every chat the client receives, among them its own line.
CHATS = (
    "chat574 2",
    "chat574 3",
    "chat574 4",
    "chat574 5",
    "external574",
    "server574",
    CLIENT_CHAT,
    f"has changed their name to {SELF_NAME}",
)
UNKNOWN_CLIENT, INVALID_COMPANY = 0x3E7, 7
# The RCON line as the debug drain sends it: its category, then its text.
RCON_DEBUG = [
    b"net",
    f"[admin] Rcon command from 'monitor' ({VERSION}): echo rcon574".encode(),
]


def holds(record: Step, need: str) -> bool:
    label, _, value = need.partition(":")
    if label == "line":
        return any(value in line for line in record["lines"])
    if value in ("open", "closed"):
        return label in record[value]
    packets = record["packets"].get(label, [])
    if value == SILENT:
        return label in record["open"] and all(p[:2] in QUIET for p in packets)
    if value == PONGS:
        # Exactly the pong that ends the step.
        return label in record["open"] and [p[:2] for p in packets] == [f"{PONG:02x}"]
    if "," in value:
        first, then = (f"{int(kind):02x}" for kind in value.split(","))
        kinds = [p[:2] for p in packets]
        return first in kinds and then in kinds[kinds.index(first) + 1 :]
    kind, _, count = value.partition("*")
    return sum(p.startswith(f"{int(kind):02x}") for p in packets) >= int(count or 1)


def pushed(record: Step) -> list[str]:
    """Weekly pushes before the month start and monthly ones on it."""
    absent = []
    packets = [bytes.fromhex(p) for p in record["packets"].get("pushes", [])]
    first = next(
        (n for n, p in enumerate(packets) if p[0] == DATE and date(p).day == 1), None
    )
    if first is None:
        return ["pushes: no date push on a month start"]
    for kind in (COMPANY_ECONOMY, COMPANY_STATS):
        if not any(p[0] == kind for p in packets[:first]):
            absent.append(f"pushes: no weekly packet {kind}")
        if not any(p[0] == kind for p in packets[first:]):
            absent.append(f"pushes: no monthly packet {kind}")
    return absent


def joined_client(steps: dict[str, Step]) -> list[str]:
    """The joined client's own packets carry the ID its CLIENT_JOIN carried:
    its poll answers with one CLIENT_INFO for it beside the step's pong, and
    it quits, then errs, under that ID. A step that did not run is reported
    as such."""
    if any(
        step not in steps for step in ("client-join", "poll-1-client", "client-quit")
    ):
        return []
    joins = [
        p[2:10]
        for p in steps["client-join"]["packets"].get("events", [])
        if p.startswith(f"{CLIENT_JOIN:02x}")
    ]
    if len(joins) != 1:
        return [f"client-join: {len(joins)} client joins"]
    client = joins[0]
    absent = []
    replies = steps["poll-1-client"]["packets"].get("polls", [])
    answers = [p for p in replies if not p.startswith(f"{PONG:02x}")]
    pongs = [p for p in replies if p.startswith(f"{PONG:02x}")]
    if len(answers) != 1 or not answers[0].startswith(f"{CLIENT_INFO:02x}{client}"):
        absent.append("poll-1-client: not one info for the joined client")
    if len(pongs) != 1:
        absent.append("poll-1-client: not one pong")
    departure = [
        p[:10]
        for p in steps["client-quit"]["packets"].get("events", [])
        if p[:2] in (f"{CLIENT_QUIT:02x}", f"{CLIENT_ERROR:02x}")
    ]
    if departure != [f"{CLIENT_QUIT:02x}{client}", f"{CLIENT_ERROR:02x}{client}"]:
        absent.append("client-quit: not the joined client's quit, then its error")
    return absent


def described(record: Step) -> list[str]:
    """The game info names the NewGRF and the Game Script, and no static NewGRF.
    Only its second answer has the flag of a password, ten bytes before its end."""
    answers = [decode_game_info(info) for info in record["packets"].get("peer", [])]
    info = b"".join(answers)
    flags = [answer[-10] for answer in answers]
    absent = [] if flags == [0, 1, 0] else [f"game-info: password flags {flags}"]
    return absent + [
        f"game-info: {text.decode()}"
        for text, held in (
            (b"Named574", True),
            (b"Static574", False),
            (b"AdminProtocolEcho", True),
        )
        if (text in info) != held
    ]


def missing(observed: Observation) -> list[str]:
    """What a run lacks of REQUIRED, the pushes and the client's chats, and
    any step it ran that REQUIRED does not plan."""
    steps = observed["steps"]
    absent = [f"{step}: not planned" for step in steps if step not in REQUIRED]
    for step, needs in REQUIRED.items():
        record = steps.get(step)
        if record is None:
            absent.append(f"{step}: did not run")
            continue
        absent += [f"{step}: {need}" for need in needs if not holds(record, need)]
    if "pushes" in steps:
        absent += pushed(steps["pushes"])
    if "game-info" in steps:
        absent += described(steps["game-info"])
    absent += joined_client(steps)
    log = " ".join(observed["chat"])
    absent += [f"client chat: {chat}" for chat in CHATS if chat not in log]
    if not observed["client_commands"]:
        absent.append("client commands: none")
    expected_allow_list = [AUTHORIZED_KEY, COMPANY_KEY_NONHEX, COMPANY_KEY_UPPER]
    if observed["allow_list"] != expected_allow_list:
        absent.append(
            f"allowlist.sav PLYR[0].allow_list: got {observed['allow_list']!r}, "
            f"expected {expected_allow_list!r}"
        )
    return absent


# Not `check`: the scenario runner calls a family's `check` as a hook.
def compare(observations: dict[str, Observation]) -> None:
    """Every step ran and held what it provoked on both builds, then the two
    builds' steps, client chat logs, and client command wire bytes are equal."""
    for role, observed in observations.items():
        if absent := missing(observed):
            raise RuntimeError(f"{role}: " + "; ".join(absent[:5]))
    reference, candidate = (observations[role] for role in core.ROLES)
    if list(reference["steps"]) != list(candidate["steps"]):
        raise RuntimeError("the builds ran different steps")
    for step, record in reference["steps"].items():
        if record != candidate["steps"][step]:
            first = core.first_difference(
                json.dumps(record, indent=1).splitlines(),
                json.dumps(candidate["steps"][step], indent=1).splitlines(),
            )
            raise RuntimeError(f"admin protocol differs at step {step}: {first}")
    if reference["chat"] != candidate["chat"]:
        first = core.first_difference(reference["chat"], candidate["chat"])
        raise RuntimeError(f"the client's chat logs differ: {first}")
    if reference["client_commands"] != candidate["client_commands"]:
        first = core.first_difference(
            reference["client_commands"], candidate["client_commands"]
        )
        raise RuntimeError(f"the client's command packets differ: {first}")
    if reference["allow_list"] != candidate["allow_list"]:
        raise RuntimeError(
            f"allowlist.sav PLYR[0].allow_list differs: "
            f"{reference['allow_list']!r} != {candidate['allow_list']!r}"
        )


def scenarios(soak: bool) -> list[Scenario]:
    return [
        Scenario(
            name=NAME,
            kind="save",
            admin_protocol=True,
            save=str(core.ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            ticks=1,
            short_checkpoint=True,
            prepare_only=True,
        )
    ]


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if not scenario.get("admin_protocol"):
        return scenario
    folder = job.out / NAME / "input"
    net_preload = preload.net_preload(job.out, job.env, is_sanitized=core.sanitized())
    closed, services = network_protocol.closed_services()
    run_env = (
        job.env
        | services
        | {
            "LD_PRELOAD": net_preload,
            "OPENTTD_NET_LOOPBACK": "1",
        }
    )
    # Each session waits out a game month at the game's own speed, nearly idle, so the
    # two builds' sessions run side by side.
    with closed, ThreadPoolExecutor(len(core.ROLES)) as pool:
        running = {
            role: pool.submit(
                session,
                job.binaries[role],
                folder / role / "session",
                job.timeout,
                run_env,
            )
            for role in core.ROLES
        }
    observations: dict[str, Observation] = {
        role: future.result() for role, future in running.items()
    }
    # Successful scenario directories are removed by the shared runner.
    (job.out / f"{NAME}-observations.json").write_text(
        json.dumps(observations, indent=1) + "\n"
    )
    compare(observations)
    steps = observations["reference"]["steps"]
    core.findings(result)["admin_protocol"] = len(steps)
    core.findings(result)["admin_protocol_sha256"] = hashlib.sha256(
        json.dumps(steps).encode()
    ).hexdigest()
    return scenario
