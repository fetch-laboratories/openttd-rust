"""What the peers of network-protocol-loopback say to each other: names, chat, moves, remote
console and settings, while the game is paused."""

import re
import socket
import struct
import time
from typing import TYPE_CHECKING, TypedDict

if TYPE_CHECKING:
    from .network_protocol import Peer

# PacketGameType of the packets that every peer's receiver compares.
CLIENT_INFO = 17
CLIENT_CHAT, SERVER_CHAT = 31, 32
CLIENT_RCON, SERVER_RCON = 34, 35
CLIENT_MOVE, SERVER_MOVE = 36, 37
CLIENT_SET_NAME, SERVER_CONFIG_UPDATE = 38, 39
COMPARED = (CLIENT_INFO, *range(CLIENT_CHAT, SERVER_CONFIG_UPDATE + 1))
CONSOLE_LOG = "talk.txt"
LOG_PREFIX = re.compile(r"^\[[-0-9: ]+\] ")
Received = tuple["Peer", int, int] | tuple["Peer", int, int, int, int]
LAG = re.compile(r"frame-lag: \d+")
# Receiver-side production `-d net=9` handler logs, identical in original C++ and Rust.
# Waiting on these alongside proxy packets orders handler state mutation before dependent SDL actions.
SERVER_HANDLERS = {
    11: "Receive_CLIENT_AUTH_RESPONSE()",
    CLIENT_CHAT: "Receive_CLIENT_CHAT(): ",
    CLIENT_RCON: "Receive_CLIENT_RCON()",
    CLIENT_MOVE: "Receive_CLIENT_MOVE(): ",
    CLIENT_SET_NAME: "Receive_CLIENT_SET_NAME()",
}
CLIENT_HANDLERS = {
    1: "Client::Receive_SERVER_BANNED()",
    3: "Client::Receive_SERVER_ERROR(): ",
    10: "Client::Receive_SERVER_AUTH_REQUEST()",
    16: "Client::Receive_SERVER_WELCOME(): ",
    CLIENT_INFO: "Client::Receive_SERVER_CLIENT_INFO(): ",
    30: "Client::Receive_SERVER_COMMAND(): ",
    SERVER_CHAT: "Client::Receive_SERVER_CHAT(): ",
    SERVER_RCON: "Client::Receive_SERVER_RCON()",
    SERVER_MOVE: "Client::Receive_SERVER_MOVE(): ",
    SERVER_CONFIG_UPDATE: "Client::Receive_SERVER_CONFIG_UPDATE(): ",
    43: "Client::Receive_SERVER_ERROR_QUIT(): ",
}


class Said(TypedDict):
    """One peer's part: its received packets by type, its lines in the desync log up to the
    end of the pause, the text of those after it, its console, and what a server logs of its
    first days for a replay."""

    packets: dict[str, list[str]]
    messages: list[str]
    pauses: list[str]
    console: list[str]
    sync: list[str]


class Talk:
    """The steps of one session, each ordered by the last packet or line that it causes."""

    def __init__(
        self, server: "Peer", issuer: "Peer", joiner: "Peer", host: str = "127.0.0.2"
    ) -> None:
        self.server, self.issuer, self.joiner = server, issuer, joiner
        self.host = host
        self.peers = (server, issuer, joiner)
        self.clients = (issuer, joiner)
        self.said: dict[str, Said] = {}
        self.marks: dict[str, int] = {}
        self.company_stats: list[str] = []

    def received(self, peer: "Peer", kind: int) -> list[bytes]:
        if peer.packet_log is None:
            raise RuntimeError(f"{peer.folder.name}: no packet log attached")
        return peer.packet_log.packets(kind)

    def _handler_marker(
        self,
        receiver: "Peer",
        kind: int,
        identity: tuple[int, int] | None = None,
    ) -> str | None:
        if identity is not None and receiver is not self.server:
            client_id, company = identity
            if kind == CLIENT_INFO:
                return (
                    f"Client::Receive_SERVER_CLIENT_INFO(): "
                    f"client_id={client_id}, playas={company}"
                )
            if kind == SERVER_MOVE:
                return (
                    f"Client::Receive_SERVER_MOVE(): "
                    f"client_id={client_id}, company_id={company}"
                )
        table = SERVER_HANDLERS if receiver is self.server else CLIENT_HANDLERS
        return table.get(kind)

    @staticmethod
    def _matches_identity(data: bytes, kind: int, client_id: int, company: int) -> bool:
        if len(data) < 6 or data[0] != kind:
            return False
        got_client, got_company = struct.unpack_from("<IB", data, 1)
        return got_client == client_id and got_company == company

    def act(self, peer: "Peer", action: str, *expected: Received) -> None:
        """Run a console line at `peer`; `expected` holds a receiver, a packet type, how many
        packets the line causes there, and optionally `(client_id, company)` to correlate both
        the proxy packet and receiver handler log against the pre-action baseline."""
        baselines: list[
            tuple[Peer, int, int, tuple[int, int] | None, int, int, str | None, int]
        ] = []
        for item in expected:
            receiver, kind, count = item[0], item[1], item[2]
            ident = (item[3], item[4]) if len(item) == 5 else None
            start_pkt = receiver.count_packets(kind)
            start_ident_pkt = (
                sum(
                    self._matches_identity(pkt, kind, ident[0], ident[1])
                    for pkt in self.received(receiver, kind)
                )
                if ident is not None
                else 0
            )
            marker = self._handler_marker(receiver, kind, ident)
            start_log = receiver.count(marker) if marker is not None else 0
            baselines.append(
                (
                    receiver,
                    kind,
                    count,
                    ident,
                    start_pkt,
                    start_ident_pkt,
                    marker,
                    start_log,
                )
            )
        seq = peer.trigger(action)
        peer.wait(f"NET574 action {seq}")
        for (
            receiver,
            kind,
            count,
            ident,
            start_pkt,
            start_ident_pkt,
            marker,
            start_log,
        ) in baselines:
            receiver.wait_packet(kind, start_pkt + count)
            if ident is not None:
                cid, comp = ident
                receiver.wait_packet_match(
                    f"packet {kind} (client={cid}, company={comp}) of {start_ident_pkt + count}",
                    lambda entry, k=kind, c=cid, co=comp: self._matches_identity(
                        entry.data, k, c, co
                    ),
                    count=start_ident_pkt + count,
                )
            if marker is not None:
                baseline = (
                    max(start_log, start_ident_pkt) if ident is not None else start_log
                )
                receiver.wait(marker, baseline + count)

    def both(self, kind: int, count: int = 1) -> list[Received]:
        return [(peer, kind, count) for peer in self.clients]

    def both_info(self, client_id: int, company: int, count: int = 1) -> list[Received]:
        return [(peer, CLIENT_INFO, count, client_id, company) for peer in self.clients]

    def desync(self, peer: "Peer", *kinds: str) -> list[str]:
        """The lines of these kinds in the peer's desync log."""
        log = peer.folder / "save/autosave/commands-out.log"
        found = [
            LOG_PREFIX.sub("", line)
            for line in log.read_text(errors="surrogateescape").splitlines()
        ]
        return [line for line in found if line.startswith(kinds)]

    def messages(self, peer: "Peer") -> list[str]:
        """The peer's text messages and client changes, which only the desync log holds."""
        return self.desync(peer, "msg: ", "client: ")

    def wait_text(self, peer: "Peer", text: str, count: int = 1) -> None:
        """Wait for messages with this text after the peer's mark."""
        deadline = time.monotonic() + peer.step
        start = self.marks.get(peer.folder.name, 0)
        while sum(text in line for line in self.messages(peer)[start:]) < count:
            if time.monotonic() >= deadline or peer.ended:
                raise RuntimeError(
                    f"{peer.folder.name}: missing message {text!r} of {count}"
                )
            time.sleep(0.05)

    def identity(self, peer: "Peer") -> int:
        """The client ID of the peer's last welcome."""
        return struct.unpack_from("<I", self.received(peer, 16)[-1], 1)[0]

    def settle_join(self) -> None:
        """Wait until every peer has heard that the joiner's join is over. Its pause ends
        by a command, so a quit packet can overtake it where a frame takes long."""
        for peer, count in ((self.server, 2), (self.issuer, 2), (self.joiner, 1)):
            self.wait_text(peer, "still paused (manual)", count)

    def begin(self) -> None:
        """Open the consoles' logs, once every peer has heard that the last join is over: it
        ends a pause by a command, and the two of a further reason follow it."""
        deadline = time.monotonic() + self.server.step
        while "still paused (manual)" not in self.messages(self.server)[-1]:
            if time.monotonic() >= deadline or self.server.ended:
                raise RuntimeError("server: the last join did not end its pause")
            time.sleep(0.05)
        self.still_paused()
        for peer in self.peers:
            self.act(peer, f"script {peer.folder / CONSOLE_LOG}")

    def refusals(self) -> None:
        """What each command says of a client, a company or a peer that it does not take. The
        numbers of `reset_company` are cut to 8 bits: 257 is company 1."""
        server, issuer = self.server, self.issuer
        client = self.identity(self.joiner)
        for line in (
            "server_info",
            "kick 574",
            "kick 1",
            "ban x",
            "client_name 1 Renamed574",
            "client_name 574 Renamed574",
            f'client_name {client} " "',
            "client_name x",
            "move 574 1",
            "move 574 x",
            "move 1 255",
            f"move {client} 9",
            f"move {client} 1",
            "reset_company 1",
            "reset_company 257",
            "reset_company 9",
            "say_company 9 nobody",
            "connect 127.0.0.1",
            "join 1",
        ):
            self.act(server, line)
        for line in ("join 9", "join 1", "join x", "kick 1"):
            self.act(issuer, line)

    def names(self) -> None:
        """A free, a used and the same name; the server's rename, name and limit."""
        server, issuer = self.server, self.issuer
        issuer_id, joiner_id = self.identity(issuer), self.identity(self.joiner)
        named = [(server, CLIENT_SET_NAME, 1), *self.both_info(issuer_id, 0)]
        self.act(issuer, "name Protocol574free", *named)
        self.act(issuer, "name Protocol574server", *named)
        # It has this name since the last step, so no packet follows.
        self.act(issuer, 'name "Protocol574server #1"')
        self.act(
            server,
            f"client_name {joiner_id} Renamed574",
            *self.both_info(joiner_id, 0),
        )
        self.act(server, f"client_name {joiner_id} Renamed574")
        self.act(server, "server_name Talk574", *self.both(SERVER_CONFIG_UPDATE))
        self.act(
            server, "set network.max_companies 12", *self.both(SERVER_CONFIG_UPDATE)
        )

    def chat(self) -> None:
        """Every destination, from the server and from a client."""
        server, issuer, joiner = self.peers
        first, second = map(self.identity, self.clients)
        heard = self.both(SERVER_CHAT)
        said = (server, CLIENT_CHAT, 1)
        self.act(server, 'say "server to all"', *heard)
        self.act(issuer, 'say "issuer to all"', said, *heard)
        self.act(joiner, 'say "joiner to all"', said, *heard)
        self.act(server, f'say_client {first} "server"', (issuer, SERVER_CHAT, 1))
        self.act(server, 'say_client 1 "server to itself"')
        self.act(server, 'say_client 574 "server to nobody"')
        self.act(issuer, f'say_client {second} "issuer"', said, *heard)
        self.act(issuer, 'say_client 1 "issuer"', said, (issuer, SERVER_CHAT, 1))
        self.act(issuer, f'say_client {first} "own"', said, (issuer, SERVER_CHAT, 1))
        self.act(server, 'say_company 1 "server"', *heard)
        self.act(issuer, 'say_company 1 "issuer"', said, *heard)
        # Wait for SERVER_CHAT's NetworkTextMessage/IConsolePrint before local `join 255`.
        self.wait_text(issuer, "[Team] Protocol574server #1:")

    def moves(self) -> None:
        """To the spectators by the server and back by request, with chat to a company that
        has no member, one member, and an author outside it."""
        server, issuer, joiner = self.peers
        said = (server, CLIENT_CHAT, 1)
        self.act(issuer, "join 255")
        for peer in self.clients:
            pid = self.identity(peer)
            self.act(
                server,
                f"move {pid} 255",
                (peer, SERVER_MOVE, 1, pid, 255),
                *self.both_info(pid, 255),
                *self.both(SERVER_CHAT),
            )
        self.act(server, 'say_company 1 "server to no member"')
        self.act(issuer, 'say_company 1 "issuer to no member"', said)
        for peer in self.clients:
            pid = self.identity(peer)
            self.act(
                peer,
                "join 1",
                (server, CLIENT_MOVE, 1),
                (peer, SERVER_MOVE, 1, pid, 0),
                *self.both_info(pid, 0),
                *self.both(SERVER_CHAT),
            )
            if peer is issuer:
                self.act(server, 'say_company 1 "server"', (issuer, SERVER_CHAT, 1))
                self.act(
                    joiner,
                    'say_company 1 "from outside"',
                    said,
                    *self.both(SERVER_CHAT),
                )

    def remote_console(self) -> None:
        """No password set, a wrong and a right one, and an authorized key."""
        server, issuer = self.server, self.issuer
        key = f"rcon client:{self.identity(issuer)}"
        asked = (server, CLIENT_RCON, 1)
        self.act(issuer, "rcon wrong574 status", asked)
        self.act(server, "rcon_pw right574")
        self.act(issuer, "rcon wrong574 status", asked)
        server.wait("[rcon] Wrong password from client-id")
        self.act(issuer, "rcon right574 status", asked, (issuer, SERVER_RCON, 2))
        self.act(issuer, "rcon right574 clients", asked, (issuer, SERVER_RCON, 3))
        self.act(server, f"authorized_key add {key}")
        self.act(issuer, 'rcon wrong574 "echo by_key"', asked, (issuer, SERVER_RCON, 1))
        self.act(server, f"authorized_key remove {key}")
        for peer in self.peers:
            self.act(peer, "clients")
        self.act(server, "status")
        self.company_stats = self.poll_company_stats()

    def poll_company_stats(self) -> list[str]:
        """Query `ADMIN_PACKET_SERVER_COMPANY_STATS` once via the admin port."""
        from . import admin_protocol, network_protocol

        sock = socket.create_connection(
            (self.host, self.server.admin_port),
            timeout=network_protocol.patient(network_protocol.STEP_LIMIT),
        )
        admin = admin_protocol.Admin("stats574", sock)
        try:
            admin.send(
                admin_protocol.JOIN,
                admin_protocol.text(network_protocol.ADMIN_PASSWORD, "stats574", "574"),
            )
            admin.expect(admin_protocol.WELCOME)
            admin.take()
            admin.send(
                admin_protocol.POLL,
                admin_protocol.u8(admin_protocol.U_STATS) + admin_protocol.u32(0),
            )
            admin.ping(1)
            stats = [
                packet.hex()
                for packet in admin.take()
                if packet[0] == admin_protocol.COMPANY_STATS
            ]
            if not stats:
                raise RuntimeError("admin stats poll returned no company stats")
            admin.send(admin_protocol.QUIT)
            admin.wait_closed()
            return stats
        finally:
            sock.close()

    def still_paused(self) -> None:
        """A second reason to pause, and its end, while the first one holds."""
        for players, text in ((5, "(manual, number of players)"), (0, "(manual)")):
            for peer in self.peers:
                self.marks[peer.folder.name] = len(self.messages(peer))
            self.act(self.server, f"set network.min_active_clients {players}")
            for peer in self.peers:
                self.wait_text(peer, text)

    def before(self) -> None:
        """Everything that is said before the game goes on."""
        self.begin()
        self.refusals()
        self.names()
        self.chat()
        self.moves()
        self.remote_console()
        self.still_paused()
        for peer in self.peers:
            self.act(peer, "script")
            self.marks[peer.folder.name] = len(self.messages(peer))
            self.said[peer.folder.name] = {
                "packets": {},
                "messages": self.messages(peer),
                "pauses": [],
                "console": self.console(peer),
                "sync": [],
            }
        for peer in self.peers:
            self.said[peer.folder.name]["packets"] = {
                str(kind): [
                    self.shown(kind, data) for data in self.received(peer, kind)
                ]
                for kind in COMPARED
            }

    def after(self) -> None:
        """The game stops and goes on once more, after its world was saved."""
        for command, text in (("pause", "Game paused"), ("unpause", "Game unpaused")):
            count = 1 if command == "pause" else 2
            self.act(self.server, command)
            for peer in self.peers:
                self.wait_text(peer, text, count)
        for peer in self.peers:
            said = self.said[peer.folder.name]
            # Each peer pauses at a date of its own run.
            said["pauses"] = [
                line.split("; ", 2)[2]
                for line in self.messages(peer)[self.marks[peer.folder.name] :]
            ]
        self.said[self.server.folder.name]["sync"] = self.days()

    def days(self) -> list[str]:
        """The first two days that start in the server's game, whose lines hold the date and the
        state of the random numbers. More days may start before the server ends."""
        deadline = time.monotonic() + self.server.step
        while len(found := self.desync(self.server, "sync: ")) < 2:
            if time.monotonic() >= deadline or self.server.ended:
                raise RuntimeError(
                    f"server: {len(found)} days in the desync log, not 2"
                )
            time.sleep(0.05)
        return found[:2]

    def shown(self, kind: int, data: bytes) -> str:
        """A packet in hex; the answers of `status` hold a lag, which is masked."""
        if kind != SERVER_RCON:
            return data.hex()
        text = data[3:].decode(errors="surrogateescape")
        return f"{data[:3].hex()} {LAG.sub('frame-lag: <lag>', text)!a}"

    def console(self, peer: "Peer", name: str = CONSOLE_LOG) -> list[str]:
        """What the peer's console wrote to one of its logs."""
        log = (peer.folder / name).read_text(errors="surrogateescape")
        return [
            LAG.sub("frame-lag: <lag>", LOG_PREFIX.sub("", line))
            for line in log.splitlines()
            if "Console log" not in line and "NET574 action " not in line
        ]


def compare(reference: dict[str, Said], candidate: dict[str, Said]) -> None:
    """Fail on the first difference between the sessions of the two servers."""
    for name, first in reference.items():
        second = candidate[name]
        for part, one, other in (
            *(
                (f"packets {kind}", first["packets"][kind], second["packets"][kind])
                for kind in first["packets"]
            ),
            ("messages", first["messages"], second["messages"]),
            ("pauses", first["pauses"], second["pauses"]),
            ("console", first["console"], second["console"]),
            ("sync", first["sync"], second["sync"]),
        ):
            if one == other:
                continue
            index = next(
                (i for i, (a, b) in enumerate(zip(one, other, strict=False)) if a != b),
                min(len(one), len(other)),
            )
            raise RuntimeError(
                f"{name}: {part} differ at {index}: "
                f"reference {one[index : index + 1]}, candidate {other[index : index + 1]}"
            )
