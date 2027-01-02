"""Default observations of the Game Coordinator's client, STUN and TURN of each build.

A scripted Game Coordinator, STUN server, TURN server and game peer on loopback drive a
dedicated server and one real client that joins it through the TURN relay. Every build runs
unmodified under `rust/openttd-net-preload` (IPC mmap monotonic clock, loopback guard, and
game-thread `#1016` resolver ordering). The packets of each connection and the debug lines of
the three protocols are compared.
"""

import contextlib
import ctypes
import hashlib
import json
import mmap
import re
import selectors
import signal
import socket
import struct
import threading
import time
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path
from typing import Any, TypedDict, cast

from . import admin_protocol, core, multiplayer, preload
from .admin_protocol import text, u8, u16
from .network_protocol import Peer, StepExpired, clean_up, patience, patient

NAME = "coordinator-protocol"
HOST = "127.0.0.2"  # The game's server; the scripted ones use 127.0.0.1.
BANNED = "127.0.0.3"
STEP_LIMIT = 60
MAX_COLLISION_RETRIES = 2
DIAGNOSTIC_WAIT = 5.0
_PORTS = threading.Lock()

# PacketCoordinatorType (network/core/tcp_coordinator.h).
GC_ERROR, SERVER_REGISTER, GC_REGISTER_ACK, SERVER_UPDATE, CLIENT_LISTING = range(5)
GC_LISTING, CLIENT_CONNECT, GC_CONNECTING, CONNECT_FAILED = range(5, 9)
GC_CONNECT_FAILED, CLIENT_CONNECTED, GC_DIRECT_CONNECT = range(9, 12)
GC_STUN_REQUEST, STUN_RESULT, GC_STUN_CONNECT, GC_NEWGRF_LOOKUP = range(12, 16)
GC_TURN_CONNECT, UNKNOWN_TYPE = 16, 99
# PacketStunType and PacketTurnType.
SERCLI_STUN = 0
TURN_ERROR, TURN_SERCLI_CONNECT, TURN_CONNECTED, TURN_UNKNOWN = range(4)
# PacketGameType, as far as a peer without a game uses it.
SERVER_BANNED, SERVER_GAME_INFO, CLIENT_GAME_INFO = 1, 6, 7
# ConnectionType and NetworkCoordinatorErrorType.
ISOLATED, DIRECT, STUN, TURN, UNLISTED = 1, 2, 3, 4, 9
REGISTRATION_FAILED, INVALID_INVITE_CODE, REUSE_OF_INVITE_CODE = 1, 2, 3
# NewGRFSerializationType.
NST_GRFID_MD5_NAME, NST_LOOKUP_ID = 1, 2

# What the comparison takes of a game's log.
LINE = re.compile(
    r"dbg: \[net:(\d)\] ("
    r"(?:Coordinator|Stun|Turn)::.*|Receive_TURN_ERROR.*"
    r"|\[tcp/(?:coordinator|stun|turn)\].*"
    r"|Sending server update.*|Connection with Game Coordinator.*"
    r"|Game Coordinator registered.*|Your server is now registered.*"
    r"|  (?:Game type|Connection type|Invite code): .*|-{40}|Invalid error type.*"
    r"|\[\w+\] (?:Client connected|Banned ip).*)$"
)
CONSOLE = re.compile(
    r"^(?:\[[-0-9: ]+\] )?(.*Game Coordinator.*"
    r"|Server registration failed.*|Another server with the same invite-code .*"
    r"|Your server doesn't allow remote connections.*|Invite code: .*)$"
)
# The two families of a STUN request connect side by side and end in no fixed order.
FAMILY = re.compile(r"Stun::On\w+\(\): family=(\d+)|SendStunResult\(.*, (\d+), \w+\)")


class Scenario(core.Scenario, total=False):
    coordinator_protocol: bool


class ConnectFailure(RuntimeError):
    """A connection attempt failed or the game exited before connecting."""

    def __init__(
        self,
        message: str,
        *,
        token: str | None = None,
        tracking: int | None = None,
        local_endpoint: tuple[str, int] | None = None,
        details: tuple[str, ...] = (),
    ) -> None:
        super().__init__(message)
        self.token = token
        self.tracking = tracking
        self.local_endpoint = local_endpoint
        self.details = details


class PortCollision(ConnectFailure):
    """Proven EADDRINUSE local-port collision on a STUN peer bind."""


def format_endpoint(endpoint: tuple[str, int]) -> str:
    """Format `(host, port)` as `NetworkAddress::GetAddressAsString(true)` does."""
    host, port = endpoint
    return f"[{host}]:{port}" if ":" in host else f"{host}:{port}"


def connect_failure_line(token: str, tracking: int) -> str:
    return f"Coordinator::SendConnectFailure({token}, {tracking})"


def stun_result(token: str, family: int, *, succeeded: bool) -> bytes:
    return u8(STUN_RESULT) + u8(6) + text(token) + u8(family) + u8(succeeded)


def received_len(peer: Peer) -> int:
    """Snapshot the number of collected lines without advancing `peer.lines`."""
    with peer.condition:
        return len(peer.received)


def _attempt_window(
    lines: list[str],
    token: str,
    tracking: int,
    *,
    bounded_from_end: bool = False,
) -> list[str] | None:
    """Slice of `lines` covering the attempt ending at `(token, tracking)`."""
    marker = connect_failure_line(token, tracking)
    failure_idx = next(
        (idx for idx in range(len(lines) - 1, -1, -1) if marker in lines[idx]),
        None,
    )
    if failure_idx is None:
        return None
    start = 0
    if bounded_from_end:
        for idx in range(failure_idx - 1, -1, -1):
            if (
                "Coordinator::SendConnectFailure(" in lines[idx]
                or "Stun::" in lines[idx]
            ):
                start = idx + 1
                break
    return lines[start : failure_idx + 1]


def bind_collision_in_lines(
    lines: list[str],
    token: str,
    tracking: int,
    local_endpoint: tuple[str, int],
    *,
    bounded_from_end: bool = False,
) -> bool:
    """Whether `lines` proves EADDRINUSE on `local_endpoint` for `(token, tracking)`."""
    window = _attempt_window(lines, token, tracking, bounded_from_end=bounded_from_end)
    if window is None:
        return False
    pattern = re.compile(
        rf"Could not bind socket on {re.escape(format_endpoint(local_endpoint))}"
        r"(?: \([^)]*\))?: .*Address already in use"
    )
    return any(pattern.search(line) for line in window)


def _failure_details(
    lines: list[str],
    token: str | None = None,
    tracking: int | None = None,
    *,
    bounded_from_end: bool = False,
) -> tuple[str, ...]:
    """Relevant game diagnostic lines from `lines` for an aborted attempt or early exit."""
    if token is not None and tracking is not None:
        window = _attempt_window(
            lines, token, tracking, bounded_from_end=bounded_from_end
        )
        if window is not None:
            details = tuple(
                line
                for line in window
                if "Could not bind socket on " in line
                or "Coordinator::SendConnectFailure(" in line
                or "Could not connect" in line
            )
            if details:
                return details
            return tuple(line for line in window if line.strip())[-3:]
    # Without a matching attempt marker, report the current log tail instead of
    # scanning back into earlier expected refusals (e.g. client_all).
    return tuple(line for line in lines if line.strip())[-3:]


def _gc_aborted(gc: "Connection | None", failure_packet: bytes | None) -> str | None:
    """Whether `gc` already shows the scoped failure packet or closed."""
    if gc is None:
        return None
    if failure_packet is not None and failure_packet in gc.packets[gc.taken :]:
        return "failure packet"
    if gc.closed:
        return "GC connection closed"
    return None


def _peer_aborted(peer: Peer, start: int, failure_line: str | None) -> str | None:
    """Check `peer.received[start:]` and exit state without revealing `peer.lines`."""
    with peer.condition:
        if failure_line is not None and any(
            failure_line in line for line in peer.received[start:]
        ):
            return failure_line
        if peer.ended or peer.process.poll() is not None:
            return "game exited before connection"
    return None


@dataclass(frozen=True)
class AcceptWatch:
    """Scoped failure / early-exit watch context for `Network.accept`."""

    gc: "Connection | None" = None
    peer: Peer | None = None
    abort_event: threading.Event | None = None
    failure_packet: bytes | None = None
    failure_line: str | None = None
    expect_attempt: tuple[str, int, tuple[str, int] | None] | None = None
    log_start: int | None = None

    def for_attempt(
        self,
        token: str,
        tracking: int,
        local_endpoint: tuple[str, int] | None = None,
    ) -> "AcceptWatch":
        """Scope this watch to a direct, STUN-connect or TURN attempt."""
        return AcceptWatch(
            gc=self.gc,
            peer=self.peer,
            abort_event=self.abort_event,
            failure_packet=failure(token, tracking),
            failure_line=connect_failure_line(token, tracking),
            expect_attempt=(token, tracking, local_endpoint),
            log_start=self.log_start,
        )


def _raise_accept_failure(
    label: str,
    reason: str,
    watch: AcceptWatch,
    start: int,
    deadline: float,
) -> None:
    expect_attempt = watch.expect_attempt
    peer = watch.peer
    token = expect_attempt[0] if expect_attempt is not None else None
    tracking = expect_attempt[1] if expect_attempt is not None else None
    local_endpoint = expect_attempt[2] if expect_attempt is not None else None
    if peer is None:
        raise ConnectFailure(
            f"{label}: {reason}",
            token=token,
            tracking=tracking,
            local_endpoint=local_endpoint,
        )
    marker = (
        connect_failure_line(token, tracking)
        if token is not None and tracking is not None
        else None
    )
    wait_until = min(deadline, time.monotonic() + DIAGNOSTIC_WAIT)
    with peer.condition:
        if marker is not None:
            while not peer.ended and not any(
                marker in line for line in peer.received[start:]
            ):
                remaining = wait_until - time.monotonic()
                if remaining <= 0:
                    break
                peer.condition.wait(remaining)
        slice_lines = list(peer.received[start:])
    details = _failure_details(slice_lines, token, tracking)
    suffix = f" ({'; '.join(details[-3:])})" if details else ""
    if (
        token is not None
        and tracking is not None
        and local_endpoint is not None
        and bind_collision_in_lines(slice_lines, token, tracking, local_endpoint)
    ):
        raise PortCollision(
            f"{label}: {reason}{suffix}",
            token=token,
            tracking=tracking,
            local_endpoint=local_endpoint,
            details=details,
        )
    raise ConnectFailure(
        f"{label}: {reason}{suffix}",
        token=token,
        tracking=tracking,
        local_endpoint=local_endpoint,
        details=details,
    )


def _watch_abort_reason(watch: AcceptWatch, start: int) -> str | None:
    if reason := _gc_aborted(watch.gc, watch.failure_packet):
        return reason
    if watch.abort_event is not None and watch.abort_event.is_set():
        return "game exited before connection"
    if watch.peer is not None:
        return _peer_aborted(watch.peer, start, watch.failure_line)
    return None


def _wait_accept(
    listener: socket.socket,
    label: str,
    watch: AcceptWatch,
    start: int,
    limit: int,
) -> tuple[socket.socket, tuple[Any, ...]]:
    deadline = time.monotonic() + limit
    if reason := _watch_abort_reason(watch, start):
        _raise_accept_failure(label, reason, watch, start, deadline)
    gc = watch.gc
    with selectors.DefaultSelector() as selector:
        selector.register(listener, selectors.EVENT_READ, "listener")
        gc_registered = gc is not None and not gc.closed and gc.sock.fileno() >= 0
        if gc_registered:
            assert gc is not None
            selector.register(gc.sock, selectors.EVENT_READ, "gc")
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise StepExpired(f"no connection {label} within {limit} s")
            events = selector.select(min(0.05, remaining))
            if any(key.data == "listener" for key, _ in events):
                listener.settimeout(max(0.05, remaining))
                return listener.accept()
            if gc_registered and any(key.data == "gc" for key, _ in events):
                assert gc is not None
                gc.pump(min(deadline, time.monotonic() + 0.05))
                if gc.closed:
                    selector.unregister(gc.sock)
                    gc_registered = False
            if reason := _watch_abort_reason(watch, start):
                _raise_accept_failure(label, reason, watch, start, deadline)


class Observation(TypedDict):
    """One game's run: the packets of each connection that it made, its lines, and what
    it says of each family of a STUN request."""

    connections: dict[str, list[str]]
    families: dict[str, list[str]]
    lines: list[str]


@dataclass
class Connection(admin_protocol.Admin):
    """A connection that a game made to one of the scripted servers."""

    peer: tuple[str, int] = ("", 0)

    def next(self, kind: int) -> bytes:
        """The next packet of the kind after the last one that this returned."""

        def found() -> int | None:
            new = range(self.taken, len(self.packets))
            return next((n for n in new if self.packets[n][0] == kind), None)

        self.until(lambda: found() is not None, f"packet {kind}")
        index = cast(int, found())
        self.taken = index + 1
        return self.packets[index]

    def leave(self) -> None:
        self.sock.close()


def game_info_revision_span(packet: bytes, offset: int) -> tuple[int, int]:
    """Return `(rev_start, rev_end)` byte offsets of `server_revision` in a game-info packet."""
    pos = offset
    version = packet[pos]
    pos += 1
    if version >= 7:
        pos += 8
    storage = packet[pos] if version >= 6 else 0
    if version >= 6:
        pos += 1
    if version >= 5:
        pos = packet.index(0, pos + 4) + 1
    if version >= 4:
        count = packet[pos]
        pos += 1
        for _ in range(count):
            pos += 4 if storage == NST_LOOKUP_ID else 20
            if version >= 6 and storage == NST_GRFID_MD5_NAME:
                pos = packet.index(0, pos) + 1
    if version >= 3:
        pos += 8
    if version >= 2:
        pos += 3
    # Skip NUL-terminated server_name, then return span of NUL-terminated server_revision.
    rev_start = packet.index(0, pos) + 1
    rev_end = packet.index(0, rev_start)
    return rev_start, rev_end


def mask_game_info_revision(packet: bytes, offset: int) -> str:
    """Hex-encode a `SERVER_UPDATE` or `SERVER_GAME_INFO` packet with `server_revision` masked."""
    rev_start, rev_end = game_info_revision_span(packet, offset)
    return f"{packet[0]} {packet[1:rev_start].hex()}<revision>{packet[rev_end:].hex()}"


# Game-query socket labels whose packet type 6 is `SERVER_GAME_INFO`, not `CLIENT_CONNECT`.
GAME_QUERY_LABELS = frozenset(("server/direct", "server/reused", "server/turn"))
# Coordinator socket label prefixes whose packet type 3 is `SERVER_UPDATE`.
COORDINATOR_PREFIXES = (
    "server/first",
    "server/after-",
    "server/without-",
    "server/last",
)


def packet_line(packet: bytes, label: str = "") -> str:
    if packet[0] == SERVER_UPDATE and label.startswith(COORDINATOR_PREFIXES):
        return mask_game_info_revision(packet, 2)
    if packet[0] == SERVER_GAME_INFO and label in GAME_QUERY_LABELS:
        return mask_game_info_revision(packet, 1)
    return f"{packet[0]} {packet[1:].hex()}"


def refusing(host: str = "127.0.0.1", port: int = 0) -> socket.socket:
    """A socket that holds a port and refuses connections to it."""
    family = socket.AF_INET6 if ":" in host else socket.AF_INET
    held = socket.socket(family, socket.SOCK_STREAM)
    held.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    held.bind((host, port))
    return held


def listening(host: str = "127.0.0.1", port: int = 0) -> socket.socket:
    held = refusing(host, port)
    held.listen()
    return held


def port_of(sock: socket.socket) -> int:
    return int(sock.getsockname()[1])


def both_families(make: Callable[[str, int], socket.socket]) -> list[socket.socket]:
    """The sockets of ::1 and 127.0.0.1 on one port."""
    for _ in range(100):
        ipv4 = make("127.0.0.1", 0)
        try:
            return [make("::1", port_of(ipv4)), ipv4]
        except OSError:
            ipv4.close()
    raise RuntimeError("no port is free on both ::1 and 127.0.0.1")


class Network:
    """The scripted servers, and every connection that a game made to one of them."""

    def __init__(self) -> None:
        self.connections: list[Connection] = []
        self.listen()
        # The kernel may give one port on two addresses, and a log line would then name
        # either of the two.
        while len(self.names) < 7:
            for sock in self.sockets:
                sock.close()
            self.listen()

    def listen(self) -> None:
        self.coordinator_port = refusing()
        self.coordinator = listening(port=port_of(self.coordinator_port))
        self.turn = listening()
        self.game = listening()
        self.banned = listening(BANNED)
        self.game6 = listening("::1")
        self.stun6, self.stun4 = both_families(listening)
        self.refused6, self.refused = both_families(refusing)
        # What has each port, also once the sockets are closed.
        self.names = {
            port_of(self.coordinator): "coordinator",
            port_of(self.turn): "turn",
            port_of(self.game): "game",
            port_of(self.banned): "banned",
            port_of(self.game6): "game6",
            port_of(self.stun4): "stun",
            port_of(self.refused): "refused",
        }

    @property
    def sockets(self) -> list[socket.socket]:
        return [
            *(self.coordinator_port, self.coordinator, self.turn),
            *(self.game, self.banned, self.game6),
            *(self.stun6, self.stun4, self.refused6, self.refused),
        ]

    def environment(self) -> dict[str, str]:
        refused = f"127.0.0.1:{port_of(self.refused)}"
        return {
            "OTTD_COORDINATOR_CS": f"127.0.0.1:{port_of(self.coordinator)}",
            "OTTD_STUN_CS": f"localhost:{port_of(self.stun4)}",
            "OTTD_CONTENT_SERVER_CS": refused,
            "OTTD_CONTENT_MIRROR_URI": f"http://{refused}/mirror",
            "OTTD_SURVEY_URI": f"http://{refused}/survey",
        }

    def accept(
        self,
        listener: socket.socket,
        label: str,
        watch: AcceptWatch | None = None,
    ) -> Connection:
        """The next connection to the listener, under a name of its own.

        Multiplexes `listener` with `watch.gc.sock` (when open) and checks scoped
        failure signals / early game exit so failures abort immediately instead
        of waiting out STEP_LIMIT. Never advances `peer.lines` on success.
        """
        if any(connection.label == label for connection in self.connections):
            raise RuntimeError(f"two connections {label}")
        active = watch or AcceptWatch()
        start = (
            active.log_start
            if active.log_start is not None
            else (received_len(active.peer) if active.peer is not None else 0)
        )
        sock, peer_addr = _wait_accept(
            listener, label, active, start, patient(STEP_LIMIT)
        )
        connection = Connection(label, sock, peer=peer_addr[:2])
        self.connections.append(connection)
        return connection

    def refuse_coordinator(self) -> None:
        """Refuse the game that looks for the Game Coordinator, on the same port, which
        `coordinator_port` holds all the time. A process that another thread is starting has
        a copy of the listener, which closing it here does not end."""
        self.coordinator.shutdown(socket.SHUT_RDWR)
        self.coordinator.close()

    def serve_coordinator(self) -> None:
        self.coordinator = listening(port=port_of(self.coordinator_port))

    def close(self) -> None:
        for connection in self.connections:
            connection.sock.close()
        for sock in self.sockets:
            sock.close()

    # What a Game Coordinator asks of a game, by its connection `gc`.

    def direct(
        self, gc: Connection, token: str, tracking: int, to: socket.socket
    ) -> None:
        payload = text(token) + u8(tracking) + text(host_of(to)) + u16(port_of(to))
        gc.send(GC_DIRECT_CONNECT, payload)

    def settle(self, gc: Connection, name: str) -> list[bytes]:
        """Wait until the game has handled every packet sent so far and sent what it had to
        say, which this returns: it reports that the peer of a token of its own refuses."""
        self.direct(gc, f"settle-{name}", 0, self.refused)
        end = failure(f"settle-{name}", 0)
        gc.until(lambda: end in gc.packets[gc.taken :], f"the end of {name}")
        index = gc.packets.index(end, gc.taken)
        said, gc.taken = gc.packets[gc.taken : index], index + 1
        return said

    def stun_request(
        self,
        gc: Connection,
        token: str,
        label: str,
        *,
        peer: Peer | None = None,
        abort_event: threading.Event | None = None,
    ) -> tuple[Connection, Connection]:
        """The STUN sessions of both families, once the game has reported on both."""
        gc.send(GC_STUN_REQUEST, text(token))
        sessions = (
            self.accept(
                self.stun6,
                f"{label}/stun6",
                AcceptWatch(
                    gc=gc,
                    peer=peer,
                    abort_event=abort_event,
                    failure_packet=stun_result(token, socket.AF_INET6, succeeded=False),
                ),
            ),
            self.accept(
                self.stun4,
                f"{label}/stun4",
                AcceptWatch(
                    gc=gc,
                    peer=peer,
                    abort_event=abort_event,
                    failure_packet=stun_result(token, socket.AF_INET, succeeded=False),
                ),
            ),
        )
        for session in sessions:
            session.next(SERCLI_STUN)
        results(gc, token, succeeded=True)
        return sessions

    def stun_connect(
        self,
        gc: Connection,
        token: str,
        tracking: int,
        to: socket.socket,
    ) -> None:
        payload = text(token) + u8(tracking) + u8(to.family) + text(host_of(to))
        gc.send(GC_STUN_CONNECT, payload + u16(port_of(to)))

    def turn_connect(
        self,
        gc: Connection,
        token: str,
        tracking: int,
        to: socket.socket | None = None,
    ) -> None:
        port = port_of(self.turn if to is None else to)
        ticket = f"ticket-{token}"
        payload = text(token) + u8(tracking) + text(ticket, f"127.0.0.1:{port}")
        gc.send(GC_TURN_CONNECT, payload)

    def turn_session(
        self,
        token: str,
        label: str,
        watch: AcceptWatch | None = None,
    ) -> Connection:
        """The game's connection to the TURN server, which has given its ticket."""
        session = self.accept(self.turn, label, watch)
        ticket = session.next(TURN_SERCLI_CONNECT)
        if not ticket.endswith(text(f"ticket-{token}")):
            raise RuntimeError(f"{label}: ticket {ticket.hex()}")
        return session


def host_of(sock: socket.socket) -> str:
    host = sock.getsockname()[0]
    return f"[{host}]" if ":" in host else host


def failure(token: str, tracking: int) -> bytes:
    return u8(CONNECT_FAILED) + u8(6) + text(token) + u8(tracking)


def results(gc: Connection, token: str, *, succeeded: bool) -> None:
    """Wait for the result of both families of a STUN request, in either order."""
    wanted = {
        u8(STUN_RESULT) + u8(6) + text(token) + u8(family) + u8(succeeded)
        for family in (socket.AF_INET6, socket.AF_INET)
    }
    gc.until(lambda: wanted <= set(gc.packets), f"both STUN results of {token}")


def failed(gc: Connection, token: str, tracking: int) -> None:
    """Wait for the report that this attempt failed."""
    packet = gc.next(CONNECT_FAILED)
    if packet != failure(token, tracking):
        raise RuntimeError(f"{gc.label}: {packet.hex()} for {token} {tracking}")


def same_port(peer: Connection, session: Connection) -> None:
    """The game connects from the address that it had at the STUN server."""
    if peer.peer != session.peer:
        raise RuntimeError(f"{peer.label}: from {peer.peer}, not {session.peer}")


# --- The game that is a server ---------------------------------------------------


@dataclass
class Server:
    """A dedicated server and the scripted servers that it meets."""

    peer: Peer
    network: Network
    port: int
    clock: mmap.mmap
    mark: int = 0
    ack_mark: int = 0
    seq: int = 0
    offset: int = 0

    def __post_init__(self) -> None:
        # The server's waits within the steps last this scenario's step.
        self.peer.wait_limit = patient(STEP_LIMIT)

    def _send_line(self, line: str) -> None:
        assert self.peer.process.stdin is not None
        self.peer.process.stdin.write(line + "\n")
        self.peer.process.stdin.flush()

    def step(self, seconds: int, command: str = "") -> None:
        """Run a console command via a one-line script exchange, advance the mmap clock,
        and pump completed `NetworkBackgroundLoop` turns without advancing `self.mark`."""
        self.seq += 1
        seq = self.seq
        if command:
            script = self.peer.folder / f"scripts/step_{seq}.scr"
            script.write_text(f"{command}\necho STEP_CMD_{seq}\n")
            self._send_line(f"exec scripts/step_{seq}.scr")
            self.ack_mark = self.peer.wait(f"STEP_CMD_{seq}", after=self.ack_mark) + 1
        if seconds != 0:
            self.offset += seconds
            ctypes.c_int64.from_buffer(self.clock).value = self.offset
        turns = 2 if (seconds == 0 and command) else 4
        for idx in range(turns):
            marker = f"TURN_{seq}_{idx}"
            self._send_line(f"echo {marker}")
            self.ack_mark = self.peer.wait(marker, after=self.ack_mark) + 1

    def line(self, marker: str) -> None:
        """Wait for a line after the last one that this waited for."""
        self.mark = self.peer.wait(marker, after=self.mark) + 1

    def registered(
        self, label: str, code: str = "+served", secret: str = "secret668"
    ) -> Connection:
        """The server's next connection to the Game Coordinator, which has asked for a
        registration with this invite code and its secret."""
        gc = self.network.accept(
            self.network.coordinator, label, AcceptWatch(peer=self.peer)
        )
        packet = gc.next(SERVER_REGISTER)
        port = u16(self.port)
        if packet[3:5] != port:
            raise RuntimeError(f"{label}: registers port {packet[3:5].hex()}")
        if packet[5:] != text(code, secret):
            raise RuntimeError(f"{label}: registers with {packet[5:]!r}")
        gc.packets[gc.taken - 1] = packet[:3] + b"<port>" + packet[5:]
        return gc

    def acknowledge(self, gc: Connection, kind: int) -> None:
        gc.send(GC_REGISTER_ACK, text("+served", "secret668") + u8(kind))

    def lost(self, end: Callable[[], None]) -> None:
        """End the connection by `end`, until the server has seen that. At first it only
        notes the time, a second after its last attempt to connect."""
        self.step(3)
        end()
        self.step(0)

    def attempts(self) -> int:
        lines = self.peer.lines
        return sum("Connection with Game Coordinator lost" in line for line in lines)


def no_update(said: list[bytes], why: str) -> None:
    if any(packet[0] == SERVER_UPDATE for packet in said):
        raise RuntimeError(f"server: an update {why}")


def registration(server: Server) -> Connection:
    """The first registration, an answer of each type of connection, and the updates."""
    network = server.network
    gc = server.registered("server/first", "", "")
    for kind in (DIRECT, ISOLATED, STUN, TURN, UNLISTED):
        server.acknowledge(gc, kind)
        gc.next(SERVER_UPDATE)
    # With a type that is unknown there are no updates.
    server.acknowledge(gc, 0)
    no_update(network.settle(gc, "unknown"), "without a type")
    server.step(31)
    no_update(network.settle(gc, "31-seconds"), "without a type")
    server.acknowledge(gc, DIRECT)
    gc.next(SERVER_UPDATE)
    server.step(20)
    no_update(network.settle(gc, "20-seconds"), "before 30 seconds")
    server.step(11)
    gc.next(SERVER_UPDATE)
    # The code that the game shows is the one of the answer.
    server.step(0, "server_info")
    return gc


def visit(server: Server, peer: Connection, address: str = "127.0.0.1") -> None:
    """The peer is a client of the server: it asks for the game info, and leaves."""
    server.line(f"Client connected from {address}")
    peer.send(CLIENT_GAME_INFO)
    peer.next(SERVER_GAME_INFO)
    peer.leave()


def server_connections(server: Server, gc: Connection) -> None:
    """Each way to connect the server with a client, to success and to failure."""
    network = server.network
    log_start = received_len(server.peer)
    network.direct(gc, "direct", 1, network.game)
    visit(
        server,
        network.accept(
            network.game,
            "server/direct",
            AcceptWatch(gc=gc, peer=server.peer, log_start=log_start).for_attempt(
                "direct", 1
            ),
        ),
    )
    network.direct(gc, "refused", 7, network.refused)
    failed(gc, "refused", 7)

    # The server refuses a client by its address, and keeps the token's STUN sessions.
    stun6, stun4 = network.stun_request(gc, "stun", "server", peer=server.peer)
    server.step(0, f"ban {BANNED}")
    log_start = received_len(server.peer)
    network.stun_connect(gc, "stun", 1, network.banned)
    banned = network.accept(
        network.banned,
        "server/banned",
        AcceptWatch(gc=gc, peer=server.peer, log_start=log_start).for_attempt(
            "stun", 1, stun4.peer
        ),
    )
    same_port(banned, stun4)
    banned.next(SERVER_BANNED)
    banned.wait_closed()
    log_start = received_len(server.peer)
    network.stun_connect(gc, "stun", 2, network.game)
    peer = network.accept(
        network.game,
        "server/reused",
        AcceptWatch(gc=gc, peer=server.peer, log_start=log_start).for_attempt(
            "stun", 2, stun4.peer
        ),
    )
    same_port(peer, stun4)
    visit(server, peer)
    stun6.wait_closed()
    stun4.wait_closed()

    # A server connects to the relay without a question.
    log_start = received_len(server.peer)
    network.turn_connect(gc, "turn", 3)
    relay = network.turn_session(
        "turn",
        "server/turn",
        AcceptWatch(gc=gc, peer=server.peer, log_start=log_start).for_attempt(
            "turn", 3
        ),
    )
    relay.send(TURN_SERCLI_CONNECT)
    relay.send(TURN_UNKNOWN)
    relay.send(TURN_CONNECTED, text("203.0.113.9"))
    visit(server, relay, "203.0.113.9")
    network.turn_connect(gc, "no-turn", 4, network.refused)
    failed(gc, "no-turn", 4)
    network.settle(gc, "connections")


def server_errors(server: Server, gc: Connection) -> Connection:
    """The errors that end a registration, and a server that changes its type."""
    for kind, back in (
        (REGISTRATION_FAILED, "public"),
        (REUSE_OF_INVITE_CODE, "invite-only"),
    ):
        gc.send(GC_ERROR, u8(kind) + text("detail668"))
        gc.wait_closed()
        # A local server does not come back by itself.
        server.step(40)
        server.step(0, f"setting network.server_game_type {back}")
        gc = server.registered(f"server/after-{kind}")
        server.acknowledge(gc, DIRECT)
        gc.next(SERVER_UPDATE)
    for kind in (0, 77):

        def end(gc: Connection = gc, kind: int = kind) -> None:
            gc.send(GC_ERROR, u8(kind) + text("detail668"))
            gc.wait_closed()

        server.lost(end)
        server.step(3)
        gc = server.registered(f"server/after-{kind}")
    server.acknowledge(gc, DIRECT)
    gc.next(SERVER_UPDATE)
    # Without its secret a code is not sent, nor a secret without its code.
    for lost in ("server_invite_code_secret", "server_invite_code"):
        server.step(0, "setting network.server_game_type local")
        gc.wait_closed()
        server.step(0, f'setting network.{lost} ""')
        server.step(0, "setting network.server_game_type public")
        gc = server.registered(f"server/without-{lost}", "", "")
        server.acknowledge(gc, TURN)
        gc.next(SERVER_UPDATE)
    return gc


def relay(source: Connection, target: Connection) -> threading.Thread:
    """Pass what one end sends on to the other, until it leaves."""

    def run() -> None:
        with contextlib.suppress(OSError):
            source.sock.settimeout(None)
            while data := source.sock.recv(65536):
                target.sock.sendall(data)
        with contextlib.suppress(OSError):
            target.sock.shutdown(socket.SHUT_WR)

    thread = threading.Thread(target=run, daemon=True)
    thread.start()
    return thread


def handover(server: Server, gc: Connection, launch: Callable[[], Peer]) -> None:
    """A real client joins the server by its invite code, through the relay."""
    network = server.network
    client = launch()
    asks = network.accept(network.coordinator, "joiner", AcceptWatch(peer=client))
    asks.next(CLIENT_CONNECT)
    asks.send(GC_CONNECTING, text("join", "+served"))
    server_start = received_len(server.peer)
    network.turn_connect(gc, "join", 1)
    served = network.turn_session(
        "join",
        "server/relay",
        AcceptWatch(gc=gc, peer=server.peer, log_start=server_start).for_attempt(
            "join", 1
        ),
    )
    joiner_start = received_len(client)
    network.turn_connect(asks, "join", 1)
    joins = network.turn_session(
        "join",
        "joiner/relay",
        AcceptWatch(gc=asks, peer=client, log_start=joiner_start).for_attempt(
            "join", 1
        ),
    )
    served.send(TURN_CONNECTED, text("203.0.113.10"))
    server.line("Client connected from 203.0.113.10")
    joins.send(TURN_CONNECTED, text("203.0.113.11"))
    threads = [relay(served, joins), relay(joins, served)]
    asks.next(CLIENT_CONNECTED)
    server.line("status = ACTIVE")
    client.process.send_signal(signal.SIGTERM)
    if client.exited("its quit signal") != 0:
        raise RuntimeError("client: failed exit")
    if not client.joined():
        raise StepExpired(f"client: log open after exit; last line: {client.last()}")
    asks.wait_closed()
    for thread in threads:
        thread.join(patient(STEP_LIMIT))


def backoff(server: Server, gc: Connection) -> None:
    """The Game Coordinator hangs up and refuses the server for a while."""
    network = server.network

    def hang_up() -> None:
        network.refuse_coordinator()
        gc.leave()

    server.lost(hang_up)
    port = port_of(network.coordinator_port)
    before = server.attempts()
    # The pause doubles, up to 32 seconds. The short ones are not measured from below,
    # as a slow machine takes that long by itself.
    for attempt, (early, rest) in enumerate(
        ((0, 3), (0, 5), (0, 9), (10, 7), (22, 11), (22, 11)), before
    ):
        if early:
            server.step(early)
        if server.attempts() != attempt:
            raise RuntimeError(f"server: attempt {attempt} too early")
        server.step(rest)
        server.line(f"Could not connect to 127.0.0.1:{port}")
        # The connecter ends in the turn after.
        server.step(0)
        if server.attempts() != attempt + 1:
            raise RuntimeError(f"server: attempt {attempt} did not come alone")
    network.serve_coordinator()
    server.step(22)
    server.step(11)
    gc = server.registered("server/last")
    server.acknowledge(gc, DIRECT)
    gc.next(SERVER_UPDATE)


def start_server(
    binary: Path, folder: Path, port: int, timeout: int, env: dict[str, str]
) -> Peer:
    """A dedicated server of a generated map, paused from its first tick."""
    admin_protocol.write_config(
        folder,
        binary,
        {
            "server_game_type": "public",
            "server_port": str(port),
            "server_name": "Coordinator668",
            "client_name": "Server668",
            # The join pause ends by a command whose frame races the client's.
            "pause_on_join": "false",
            **patience(),
        },
    )
    with (folder / "openttd.cfg").open("a") as config:
        config.write(f"\n[server_bind_addresses]\n{HOST} = \n")
    (folder / "scripts").mkdir()
    (folder / "scripts/game_start.scr").write_text("pause\n")
    arguments = ["-D", "-G", "1999", "-d", "net=9"]
    return admin_protocol.launch(binary, folder, arguments, timeout, env)


def start_client(binary: Path, folder: Path, timeout: int, env: dict[str, str]) -> Peer:
    """A game client that joins the server by its invite code."""
    admin_protocol.write_config(
        folder,
        binary,
        {
            "client_name": "Client668",
            "client_secret_key": multiplayer.AUTH_SECRET,
            "use_relay_service": "allow",
        },
    )
    arguments = ["-n", "+served", "-vsdl", "-b32bpp-anim", "-r", "640x480"]
    arguments += ["-d", "net=9"]
    return admin_protocol.launch(binary, folder, arguments, timeout, env)


def _serve_once(
    binary: Path, folder: Path, timeout: int, base_env: dict[str, str]
) -> dict[str, Observation]:
    """One attempt of the server and the client that joins it."""
    network = Network()
    env = base_env | network.environment()
    folder.mkdir(parents=True, exist_ok=True)
    clock_path = folder / "clock.bin"
    clock_path.write_bytes(struct.pack("<q", 0))
    clock_file = clock_path.open("r+b")
    clock_map = mmap.mmap(clock_file.fileno(), 8)
    server_env = env | {"OPENTTD_NET_CLOCK_FILE": str(clock_path)}
    peers: list[Peer] = []
    problems: list[str] = []
    try:
        with core.game_slot():
            # Held until the server listens, so that the other build's cannot choose the
            # same port.
            with _PORTS:
                port = admin_protocol.free_ports()[0]
                while port in network.names:
                    port = admin_protocol.free_ports()[0]
                peer = start_server(
                    binary, folder / "server", port, timeout, server_env
                )
                peers.append(peer)
                peer.wait("Game paused")
            server = Server(peer, network, port, clock_map)
            gc = registration(server)
            server_connections(server, gc)
            gc = server_errors(server, gc)

            def launch() -> Peer:
                peers.append(start_client(binary, folder / "client", timeout, env))
                return peers[-1]

            handover(server, gc, launch)
            backoff(server, gc)
            assert peer.process.stdin is not None
            peer.process.stdin.write("exit\n")
            peer.process.stdin.flush()
            if peer.exited("its exit command") != 0:
                raise RuntimeError("server: failed exit")
            if not peer.joined():
                raise StepExpired("server: its log stayed open after exit")
    finally:
        clock_map.close()
        clock_file.close()
        network.close()
        problems = clean_up(peers)
        if problems:
            raise StepExpired("cleanup: " + "; ".join(problems))
    names = network.names | {port: "server"}
    return {
        "server": observe(peers[0].lines, network, names, ("server/",)),
        "joiner": observe(peers[1].lines, network, names, ("joiner",)),
    }


def serve(
    binary: Path, folder: Path, timeout: int, base_env: dict[str, str]
) -> dict[str, Observation]:
    """The run of the server and of the client that joins it, retrying proven
    STUN local-port bind collisions in fresh per-attempt folders."""
    for attempt in range(MAX_COLLISION_RETRIES + 1):
        try:
            return _serve_once(binary, folder / f"attempt-{attempt}", timeout, base_env)
        except PortCollision:
            if attempt == MAX_COLLISION_RETRIES:
                raise
    raise AssertionError("unreachable")


# --- The comparison --------------------------------------------------------------


def observe(
    log: list[str],
    network: Network,
    names: dict[int, str],
    prefixes: tuple[str, ...],
) -> Observation:
    """What is compared of one game: a port has the name of what listens there."""
    lines: list[str] = []
    families: dict[str, list[str]] = {}
    for line in log:
        if match := LINE.search(line):
            # The server's frames go on by its own speed.
            found = f"{match[1]} " + re.sub(
                r" on frame \d+$", " on frame <frame>", match[2]
            )
        elif match := CONSOLE.match(line):
            found = match[1]
        else:
            continue
        found = re.sub(
            r"\b\d{4,5}\b",
            lambda m: f"<{names[int(m[0])]}>" if int(m[0]) in names else m[0],
            found,
        )
        if match := FAMILY.search(found):
            families.setdefault(match[1] or match[2], []).append(found)
        else:
            lines.append(found)
    connections = {}
    for connection in network.connections:
        if not connection.label.startswith(prefixes):
            continue
        packets = []
        for packet in connection.packets:
            if packet[0] == STUN_RESULT:
                family = str(packet[-2])
                families.setdefault(family, []).append(
                    packet_line(packet, connection.label)
                )
            else:
                packets.append(packet_line(packet, connection.label))
        if connection.closed:
            packets.append("closed by the game")
        connections[connection.label] = packets
    return {
        "connections": connections,
        "families": dict(sorted(families.items())),
        "lines": lines,
    }


# A line that each game must have, beyond the packets that the scripts wait for.
REQUIRED = {
    "server": (
        "3   Connection type: Remote players can't connect",
        "3   Connection type: Public",
        "3   Connection type: Behind NAT",
        "3   Connection type: Via relay",
        "3   Connection type: Unknown",
        "3   Game type:       Public",
        "3   Game type:       Invite only",
        "9 Coordinator::SendRegister(1, <server>, )",
        "9 Coordinator::SendRegister(2, <server>, +served)",
        "9 Coordinator::SendRegister(1, <server>, +served)",
        "Server registration failed",
        'Another server with the same invite-code registered itself. Switching to "local"'
        " game-type.",
        "Your server doesn't allow remote connections"
        " Other players won't be able to connect to your server",
        "Invite code:                +served",
        "1 Connection with Game Coordinator lost; reconnecting...",
        "0 Invalid error type 77 received from Game Coordinator",
        "0 [tcp/turn] Received illegal packet type 1",
        "0 [tcp/turn] Received invalid packet type 3",
    ),
    "joiner": (
        "9 Coordinator::SendConnectSuccess(join)",
        "9 Turn::Receive_TURN_CONNECTED(203.0.113.11)",
    ),
}


def missing(observed: dict[str, Observation]) -> list[str]:
    """What the run lacks that the scripts do not wait for."""
    absent = [
        f"{game}: {line}"
        for game, needs in REQUIRED.items()
        for line in needs
        if line not in observed[game]["lines"]
    ]
    updates = [
        packet
        for name, packets in observed["server"]["connections"].items()
        for packet in packets
        if name.startswith("server/") and packet.startswith(f"{SERVER_UPDATE} 06")
    ]
    # The version, the info's version and ticks, then how it has the NewGRFs.
    absent += [
        f"server: update {packet}"
        for packet in updates
        if packet[len("3 06" + "07") + 16 :][:2] != f"{NST_GRFID_MD5_NAME:02x}"
    ]
    return absent


# Not `check`: the scenario runner calls a family's `check` as a hook.
def compare(observations: dict[str, dict[str, Observation]]) -> None:
    """Both builds did every step, and did the same."""
    for role, observed in observations.items():
        if absent := missing(observed):
            raise RuntimeError(f"{role}: " + "; ".join(absent[:5]))
    reference, candidate = (
        json.dumps(observations[role], indent=1).splitlines() for role in core.ROLES
    )
    if reference != candidate:
        first = core.first_difference(reference, candidate)
        raise RuntimeError(f"coordinator protocol differs at {first}")


def scenarios(soak: bool) -> list[Scenario]:
    return [
        Scenario(
            name=NAME,
            kind="save",
            coordinator_protocol=True,
            save=str(core.ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            ticks=1,
            short_checkpoint=True,
            prepare_only=True,
        )
    ]


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if "coordinator_protocol" not in scenario:
        return scenario
    folder = job.out / NAME / "input"
    net_preload = preload.net_preload(job.out, job.env, is_sanitized=core.sanitized())
    base_env = job.env | {"LD_PRELOAD": net_preload, "OPENTTD_NET_LOOPBACK": "1"}
    observations: dict[str, dict[str, Observation]] = {}

    def session(role: str) -> dict[str, Observation]:
        return serve(
            job.binaries[role],
            folder / "server" / role / "session",
            job.timeout,
            base_env,
        )

    with ThreadPoolExecutor(len(core.ROLES)) as pool:
        running = {role: pool.submit(session, role) for role in core.ROLES}
    for role, future in running.items():
        observations[role] = future.result()
    # Successful scenario directories are removed by the shared runner.
    (job.out / f"{NAME}-observations.json").write_text(
        json.dumps(observations, indent=1) + "\n"
    )
    compare(observations)
    reference = observations["reference"]
    count = sum(
        len(packets)
        for observed in reference.values()
        for packets in observed["connections"].values()
    )
    core.findings(result)["coordinator_protocol"] = count
    core.findings(result)["coordinator_protocol_sha256"] = hashlib.sha256(
        json.dumps(reference).encode()
    ).hexdigest()
    return scenario
