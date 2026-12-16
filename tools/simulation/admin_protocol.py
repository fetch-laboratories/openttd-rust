"""Default admin-port protocol observations against a dedicated server of each build.

A Python admin peer speaks the admin protocol to a dedicated server of the
reference and of the candidate, which both still run the original's C++ admin
socket when this scenario is written, so every expectation is the original's.
A plain game client of the same build joins, founds a company and quits, and a
first-party Game Script answers admin-port events. Packets, connection states,
the server's admin debug lines and the client's chat log are compared per step.
No console C++ is added: the server is driven by RCON and its standard input.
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
import time
from collections.abc import Callable
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, cast

from . import core, multiplayer
from .network_protocol import Peer, StepExpired, clean_up

NAME = "admin-protocol"
HOST = "127.0.0.2"  # Host HTTP/TLS probes use 127.0.0.1 (#629).
BANNED = "127.0.0.3"
PASSWORD = "admin574"
VERSION = "574"
SEED, NEW_SEED = 1999, 2024
GAME = core.ROOT / "tools/simulation/admin-protocol-game"
# A public key the server accepts as authorized; no peer holds its secret.
AUTHORIZED_KEY = "AB" * 32
MAX_ADMINS = 16
# Each wait of a session; the authorisation timeout alone takes ten seconds.
STEP_LIMIT = 60
# The game runs at its own speed for about 33 days of 74 ticks of 30 ms.
PUSH_LIMIT = 240

# PacketAdminType (network/core/tcp_admin.h).
JOIN, QUIT, UPDATE_FREQUENCY, POLL, CHAT, RCON, GAMESCRIPT, PING = range(8)
EXTERNAL_CHAT, JOIN_SECURE, AUTH_RESPONSE = range(8, 11)
FULL, BANNED_PACKET, ERROR, PROTOCOL, WELCOME, NEWGAME, SHUTDOWN = range(100, 107)
DATE, CLIENT_JOIN, CLIENT_INFO, CLIENT_UPDATE, CLIENT_QUIT = range(107, 112)
CLIENT_ERROR, COMPANY_NEW, COMPANY_INFO, COMPANY_UPDATE = range(112, 116)
COMPANY_REMOVE, COMPANY_ECONOMY, COMPANY_STATS, SERVER_CHAT = range(116, 120)
SERVER_RCON, CONSOLE, CMD_NAMES, _, SERVER_GAMESCRIPT, RCON_END = range(120, 126)
PONG, CMD_LOGGING, AUTH_REQUEST = range(126, 129)
# AdminUpdateType and AdminUpdateFrequency's bits.
U_DATE, U_CLIENT, U_COMPANY, U_ECONOMY, U_STATS, U_CHAT, U_CONSOLE = range(7)
U_NAMES, U_LOGGING, U_SCRIPT, U_END = range(7, 11)
POLL_F, DAILY, WEEKLY, MONTHLY, AUTOMATIC = 1, 2, 4, 8, 64
ALL = 0xFFFFFFFF

LINE = re.compile(r"dbg: \[net:(\d)\] (\[(?:tcp/)?admin\] .*)$")
REVISION = re.compile(r"Network revision name: (.*)$")


class Scenario(core.Scenario, total=False):
    admin_protocol: bool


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

    def send(self, kind: int, payload: bytes = b"") -> None:
        self.sock.sendall(u16(len(payload) + 3) + u8(kind) + payload)

    def pump(self, deadline: float) -> None:
        """Read what arrives before `deadline`; EOF or a reset marks it closed."""
        self.sock.settimeout(max(0.01, deadline - time.monotonic()))
        try:
            data = self.sock.recv(65536)
        except TimeoutError:
            return
        except ConnectionResetError:
            data = b""
        if not data:
            self.closed = True
            return
        self.buffer += data
        while len(self.buffer) >= 2:
            size = struct.unpack_from("<H", self.buffer)[0]
            if len(self.buffer) < size:
                break
            self.packets.append(self.buffer[2:size])
            self.buffer = self.buffer[size:]

    def until(
        self, done: Callable[[], bool], what: str, limit: int = STEP_LIMIT
    ) -> None:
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
        deadline = time.monotonic() + STEP_LIMIT
        while not self.closed:
            if time.monotonic() >= deadline:
                raise StepExpired(f"{self.label}: open {STEP_LIMIT} s after refusal")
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
    if kind == CMD_LOGGING:
        return f"{packet[:-4].hex()}<frame>"
    if kind == CONSOLE and strings(packet, 1, 1)[0][0] != b"console":
        return None
    return packet.hex()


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
    steps: dict[str, dict[str, Any]] = field(default_factory=dict)
    debug: dict[str, list[str]] = field(default_factory=dict)
    mark: int = 0
    token: int = 1000
    monitor: Admin | None = None

    def connect(self, label: str, source: str = "127.0.0.1") -> Admin:
        sock = socket.create_connection(
            (HOST, self.admin_port), timeout=STEP_LIMIT, source_address=(source, 0)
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
        server = self.server

        def seen() -> int:
            return sum(pattern in line for line in server.lines[self.mark :])

        with server.condition:
            server.condition.wait_for(
                lambda: seen() >= count or server.ended, timeout=STEP_LIMIT
            )
            if seen() < count:
                raise StepExpired(
                    f"server: missing {pattern} of {count}; last line: {server.last()}"
                )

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
        with self.server.condition:
            lines = self.server.lines[self.mark :]
        end = next(n for n, line in enumerate(lines) if line.endswith(marker))
        self.mark += end + 1
        packets: dict[str, list[str]] = {}
        debug: list[str] = []
        for admin in current:
            new = admin.take()
            compared = [m for p in new if (m := masked(p)) is not None]
            debug += [strings(p, 1, 2)[0][1].decode() for p in new if not masked(p)]
            if admin is monitor:
                compared = [m for m in compared if not m.startswith(f"{PONG:x}")]
            if compared:
                packets[admin.label] = compared
            admin.retired = admin.closed
        self.debug[step] = debug
        self.steps[step] = {
            "packets": packets,
            "open": sorted(a.label for a in current if not a.closed),
            "lines": [d for line in lines[:end] if (d := debug_line(line))],
        }

    def refusal(self, step: str, *packets: tuple[int, bytes]) -> None:
        """A fresh connection that sends `packets` and is closed for them. The
        server prints its lines before it closes the socket."""
        admin = self.connect(step)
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
        "network": {"participate_survey": "no"} | network,
    }
    core.write_config(
        cast(core.Scenario, {"kind": "save", "settings": settings}),
        binary.parent,
        folder,
    )


def launch(
    binary: Path, folder: Path, arguments: list[str], timeout: int, env: dict[str, str]
) -> Peer:
    command = [str(binary), "-X", "-x", "-c", str(folder / "openttd.cfg"), "-snull"]
    command += ["-mnull", *arguments]
    (folder / "command.json").write_text(json.dumps(command))
    process = subprocess.Popen(
        command,
        cwd=folder,
        env=env
        | {
            "HOME": str(folder),
            "XDG_DATA_HOME": str(folder / "data"),
            "XDG_CONFIG_HOME": str(folder / "config"),
            "XDG_CACHE_HOME": str(folder / "cache"),
            "SDL_VIDEODRIVER": "offscreen",
        },
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        bufsize=1,
    )
    return Peer(process, folder, timeout)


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
        },
    )
    with (folder / "openttd.cfg").open("a") as config:
        config.write(
            f"\n[server_bind_addresses]\n{HOST} = \n"
            "[game_scripts]\nAdminProtocolEcho = \n"
            # A configuration without a version reads its private and secret
            # sections from this file too.
            f"[admin_authorized_keys]\n{AUTHORIZED_KEY} = \n"
        )
    shutil.copytree(GAME, folder / "game/admin-protocol-game")
    (folder / "scripts").mkdir()
    (folder / "scripts/game_start.scr").write_text("pause\n")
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
    cast_type = run.admin("frequency-cast", (0x0100, DAILY))
    run.record("frequency-cast")
    run.quit(cast_type)
    run.record("frequency-cast-quit")
    run.refusal(
        "frequency-refused",
        login("refused"),
        (UPDATE_FREQUENCY, u16(U_CHAT) + u16(POLL_F)),
    )


def session_steps(
    run: Session, binary: Path, folder: Path, timeout: int, env: dict[str, str]
) -> None:
    server = run.server
    revision = next(m[1] for line in server.lines if (m := REVISION.search(line)))
    run.monitor = monitor = run.admin("monitor")
    welcome = next(p for p in monitor.packets if p[0] == WELCOME)
    if strings(welcome, 1, 2)[0][1].decode() != revision:
        raise RuntimeError("the welcome's revision is not the server's")
    run.record("login")
    before_login(run)
    dispatch(run)
    events = subscribe(run)
    client = start_client(binary, folder / "client", run.game_port, timeout, env)
    run.peers.append(client)
    client_id = client_join(run, events)
    polls = poll(run, events, client_id)
    rcon_console(run)
    chat(run, events, client_id)
    game_script(run, events)
    pushes(run, polls)
    company_events(run, events, client, client_id)
    secure(run)
    newgame_and_exit(run)
    run.steps["client-chat"] = {"log": chat_log(folder / "client")}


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


def poll(run: Session, events: Admin, client_id: int) -> Admin:
    """Polls, while a raw game-port connection holds a socket with no info."""
    raw = socket.create_connection((HOST, run.game_port), timeout=STEP_LIMIT)
    run.lines("[server] Client connected from")
    polls = run.admin("polls")
    for kind, d1 in (
        (U_DATE, 0),
        (U_CLIENT, ALL),
        (U_CLIENT, 1),
        (U_CLIENT, client_id),
        (U_CLIENT, 999),
        (U_COMPANY, ALL),
        (U_COMPANY, 0),
        (U_COMPANY, 7),
        (U_ECONOMY, 0),
        (U_STATS, 0),
        (U_NAMES, 0),
    ):
        polls.send(POLL, u8(kind) + u32(d1))
        run.record(f"poll-{kind}-{d1:x}")
    raw.close()
    events.expect(CLIENT_ERROR)
    run.record("client-error")
    run.refusal("poll-refused", login("refused"), (POLL, u8(U_CHAT) + u32(0)))
    pinger = run.admin("ping")
    pinger.ping(0xDEADBEEF)
    run.record("ping")
    return polls


def rcon_console(run: Session) -> None:
    """RCON replies only to the issuing admin; a typed command reaches the
    console admin, and so does a debug line when the game loop drains it."""
    console = run.admin("console", (U_CONSOLE, AUTOMATIC))
    run.rcon("echo rcon574")
    run.console("echo stdin574")
    typed = text("console", "stdin574")
    console.until(
        lambda: typed in [p[1:] for p in console.packets[console.taken :]],
        "the typed command's output",
    )
    console.until(
        lambda: any(
            p[0] == CONSOLE and b"Rcon command from 'monitor'" in p
            for p in console.packets[console.taken :]
        ),
        "the rcon line from the debug drain",
    )
    run.record("rcon-console")
    run.quit(console)
    run.record("console-quit")


def chat(run: Session, events: Admin, client_id: int) -> None:
    """The admin's own chat reaches the client and not the chat admin."""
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


def company_events(run: Session, events: Admin, client: Peer, client_id: int) -> None:
    run.console(f"client_name {client_id} Renamed574")
    events.expect(CLIENT_UPDATE)
    run.record("client-rename")
    run.console(f"move {client_id} 255")
    events.expect(CLIENT_UPDATE)
    run.record("client-move")
    run.console("reset_company 1")
    events.expect(COMPANY_REMOVE)
    run.record("company-remove")
    client.process.send_signal(signal.SIGTERM)
    events.expect(CLIENT_QUIT)
    if client.exited("its quit signal") != 0:
        raise RuntimeError("client: failed exit")
    run.record("client-quit")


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
    run.steps["shutdown"] = {
        "packets": {a.label: [m for p in a.take() if (m := masked(p))] for a in active},
        "open": [],
        "lines": [d for line in server.lines[run.mark :] if (d := debug_line(line))],
    }


def pushes(run: Session, polls: Admin) -> None:
    """The game runs from its paused start to the second day of the next month
    for an admin registered for daily dates and weekly and monthly economy and
    statistics; the packets before that day's date are compared."""
    admin = run.admin(
        "pushes",
        (U_DATE, DAILY),
        (U_ECONOMY, WEEKLY | MONTHLY),
        (U_STATS, WEEKLY | MONTHLY),
    )
    run.record("push-subscribe")
    start = date(next(p for p in polls.packets if p[0] == DATE))
    second = (start.replace(day=1) + datetime.timedelta(days=32)).replace(day=2)

    def reached() -> int | None:
        new = admin.packets[admin.taken :]
        return next(
            (n for n, p in enumerate(new) if p[0] == DATE and date(p) >= second), None
        )

    run.console("unpause")
    admin.until(lambda: reached() is not None, f"the date push of {second}", PUSH_LIMIT)
    run.console("pause")
    kept = admin.packets[admin.taken : admin.taken + cast(int, reached())]
    run.quit(admin)
    run.record("pushes")
    run.steps["pushes"]["packets"]["pushes"] = [p.hex() for p in kept]


def secure(run: Session) -> None:
    """The secure login as far as a peer without the cipher reaches. The
    method mask's bits: 1 key exchange only, 2 password, 4 authorized key."""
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


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind((HOST, 0))
        return int(probe.getsockname()[1])


def close(admins: list[Admin]) -> None:
    for admin in admins:
        admin.sock.close()


def session(
    binary: Path, folder: Path, timeout: int, env: dict[str, str]
) -> dict[str, Any]:
    """Every step against one build's server; its observations."""
    peers: list[Peer] = []
    admins: list[Admin] = []
    ports = (free_port(), free_port())
    try:
        with core.game_slot():
            server = start_server(binary, folder / "server", ports, timeout, env)
            peers.append(server)
            server.wait("Game paused")
            run = Session(server, *ports, peers, admins)
            session_steps(run, binary, folder, timeout, env)
    except Exception as error:
        close(admins)
        if problems := clean_up(peers):
            raise RuntimeError(f"{error}; cleanup: " + "; ".join(problems)) from error
        raise
    except BaseException:
        close(admins)
        clean_up(peers)
        raise
    close(admins)
    if problems := clean_up(peers):
        raise StepExpired("cleanup: " + "; ".join(problems))
    return {"steps": run.steps, "debug": run.debug}


# What each step must hold on every build before the builds are compared:
# `label:type` a packet of that type, `label:open` or `label:closed` a
# connection's state, and `line:text` a server line.
REQUIRED: dict[str, tuple[str, ...]] = {
    "login": ("monitor:103", "monitor:104"),
    "listener-full": (
        "full:100",
        "full:closed",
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
    "server-type": ("dispatch:open", "line:illegal packet type 107"),
    "invalid-type": ("dispatch:closed", "line:invalid packet type 200"),
    "quit": ("quit:closed", "line:'quit' (574) has disconnected"),
    "frequencies": ("frequencies:open",),
    "frequency-end": ("frequency-end:closed", "line:Not supported update frequency"),
    "frequency-cast": ("frequency-cast:open",),
    "frequency-refused": ("frequency-refused:closed", "line:Not supported update"),
    "client-join": (
        "events:108",
        "events:109",
        "events:113",
        "events:114",
        "events:127",
    ),
    "poll-0-0": ("polls:107",),
    "poll-1-ffffffff": ("polls:109",),
    "poll-1-1": ("polls:109",),
    "poll-2-ffffffff": ("polls:114",),
    "poll-2-0": ("polls:114",),
    "poll-3-0": ("polls:117",),
    "poll-4-0": ("polls:118",),
    "poll-7-0": ("polls:122",),
    "client-error": ("events:112",),
    "poll-refused": ("poll-refused:closed", "line:Not supported poll"),
    "ping": ("ping:126",),
    "rcon-console": ("monitor:120", "monitor:125", "console:121"),
    "console-quit": ("console:closed",),
    "chat": ("events:119",),
    "chat-refused": ("chat-refused:closed", "line:Invalid chat action"),
    "external-chat-refused": ("external-chat-refused:closed", "line:chat colour"),
    "game-script": ("script:124", "events:115"),
    "pushes": ("pushes:107", "pushes:117", "pushes:118"),
    "client-rename": ("events:110",),
    "client-move": ("events:110",),
    "company-remove": ("events:116", "poll-and-automatic:116"),
    "client-quit": ("events:111",),
    "secure-empty-name": ("secure-empty-name:closed", "line:made an error"),
    "secure-key-exchange-only": ("secure-key-exchange-only:closed", "line:made an"),
    "secure-password": ("secure-password:128", "secure-password:closed"),
    "secure-both": ("secure-both:128", "secure-both:closed", "line:trying next"),
    "secure-response-first": ("secure-response-first:closed", "line:made an error"),
    "newgame": ("monitor:105", "monitor:104", "events:105"),
    "shutdown": ("monitor:106", "line:has disconnected"),
}


def missing(steps: dict[str, dict[str, Any]]) -> list[str]:
    """The requirements of REQUIRED that a run's steps do not hold."""
    absent = []
    for step, needs in REQUIRED.items():
        record = steps.get(step)
        if record is None:
            absent.append(f"{step}: did not run")
            continue
        for need in needs:
            label, _, value = need.partition(":")
            if label == "line":
                held = any(value in line for line in record["lines"])
            elif value in ("open", "closed"):
                held = (label in record["open"]) == (value == "open")
            else:
                held = any(
                    p.startswith(f"{int(value):02x}")
                    for p in record["packets"].get(label, [])
                )
            if not held:
                absent.append(f"{step}: {need}")
    if "chat574" not in " ".join(steps.get("client-chat", {}).get("log", [])):
        absent.append("client-chat: the admin's chat in the client's log")
    return absent


# Not `check`: the scenario runner calls a family's `check` as a hook.
def compare(observations: dict[str, dict[str, Any]]) -> None:
    """Every step ran and held what it provoked on both builds, then the two
    builds' steps are equal."""
    for role, observed in observations.items():
        if absent := missing(observed["steps"]):
            raise RuntimeError(f"{role}: " + "; ".join(absent[:5]))
    reference, candidate = (observations[role]["steps"] for role in core.ROLES)
    if list(reference) != list(candidate):
        raise RuntimeError("the builds ran different steps")
    for step, record in reference.items():
        if record != candidate[step]:
            first = core.first_difference(
                json.dumps(record, indent=1).splitlines(),
                json.dumps(candidate[step], indent=1).splitlines(),
            )
            raise RuntimeError(f"admin protocol differs at step {step}: {first}")


def scenarios(soak: bool) -> list[Scenario]:
    return [
        Scenario(
            name=NAME,
            kind="save",
            admin_protocol=True,
            save=str(core.ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            ticks=1,
            short_checkpoint=True,
        )
    ]


def prepare(
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: core.Result,
) -> Scenario:
    if not scenario.get("admin_protocol"):
        return scenario
    folder = out / NAME / "input"
    observations: dict[str, dict[str, Any]] = {
        role: session(binaries[role], folder / role, timeout, env)
        for role in core.ROLES
    }
    # Successful scenario directories are removed by the shared runner.
    (out / f"{NAME}-observations.json").write_text(
        json.dumps(observations, indent=1) + "\n"
    )
    compare(observations)
    steps = observations["reference"]["steps"]
    core.findings(result)["admin_protocol"] = len(steps)
    core.findings(result)["admin_protocol_sha256"] = hashlib.sha256(
        json.dumps(steps).encode()
    ).hexdigest()
    # The scenario's own game is content-protocol's: one tick of the save,
    # normalized so that neither build's revision enters its game log.
    source, _ = core.normalize(Path(scenario["save"]), folder / "normalized")
    return {**scenario, "save": str(source)}
