"""How a client of network-protocol-loopback has to leave, and what it needs to come back: a
kick, the server's password, and a ban that another client asks for, in the running game. Before
that the server lists, adds and removes authorized keys."""

import re
from collections.abc import Callable
from typing import TYPE_CHECKING, TypedDict

from . import multiplayer

if TYPE_CHECKING:
    from .network_protocol import Peer
    from .network_talk import Talk

# PacketGameType of the packets that are compared, with the first and the last byte of the
# client's ID, key or nonce in each, which differ between two sessions.
SERVER_BANNED, SERVER_ERROR = 1, 3
AUTH_REQUEST, AUTH_RESPONSE, ENABLE_ENCRYPTION = 10, 11, 12
SERVER_WELCOME, SERVER_RCON = 16, 35
SERVER_JOIN, SERVER_ERROR_QUIT = 25, 43
MASKED = {
    SERVER_BANNED: (0, 0),
    SERVER_ERROR: (0, 0),
    AUTH_REQUEST: (2, 58),
    AUTH_RESPONSE: (1, 57),
    ENABLE_ENCRYPTION: (1, 25),
    SERVER_WELCOME: (1, 5),
    SERVER_JOIN: (1, 5),
    SERVER_RCON: (0, 0),
    SERVER_ERROR_QUIT: (1, 5),
}
WRONG_PASSWORD, KICKED = 10, 12
# NetworkAuthenticationMethod::X25519_AuthorizedKey, the second byte of an AUTH_REQUEST.
BY_KEY = 2
PASSWORD = "door574"
# A key that nobody has, and the log of the server's console while it is added and removed.
KEY = "574a" * 16
KEYS_LOG = "keys.txt"
SERVER_FRAME, SERVER_COMMAND = 26, 30
# Where both clients connect from.
ADDRESS = "127.0.0.1"
# A line of the debug level `net` up to 3, without its date.
NET_LINE = re.compile(r"dbg: \[net:([0-3])\] (.*)")
NUMBERS = (
    (re.compile(r"on frame \d+"), "on frame <n>"),
    (re.compile(r"([Cc]lient #?)\d+"), r"\1<id>"),
)


class Left(TypedDict):
    """The packets of each peer by their order, the server's log, and what its console says of
    authorized keys."""

    keys: list[str]
    packets: dict[str, list[str]]
    server: list[str]


def shown(kind: int, data: bytes) -> str:
    """A packet in hex, with the bytes masked that belong to one session."""
    first, last = MASKED[kind]
    return (data[:first] + b"\0" * len(data[first:last]) + data[last:]).hex()


def authorize(talk: "Talk") -> list[str]:
    """The keys of every type, of a company, and what is no type, company, key or action."""
    server, issuer = talk.server, talk.issuer
    talk.act(server, f"script {server.folder / KEYS_LOG}")
    for line, posts in (
        ("list all", False),
        (f"add company:1 {KEY}", True),
        (f"add company:1 {KEY}", False),
        ("list company:1", False),
        (f"remove company:1 {KEY}", True),
        (f"delete company:1 {KEY}", False),
        ("list company:257", False),
        ("list company:0", False),
        ("list company:x", False),
        ("add admin 574a", False),
        ("add admin client:574", False),
        ("add admin", False),
        (f"add nobody {KEY}", False),
        ("take admin", False),
    ):
        talk.act(
            server,
            f"authorized_key {line}",
            *([(issuer, SERVER_COMMAND, 1)] if posts else []),
        )
        if posts:
            # The server runs the command in the frame after the one that sends it.
            talk.act(server, "echo posted", (issuer, SERVER_FRAME, 2))
    talk.act(server, "script")
    return talk.console(server, KEYS_LOG)


def seen(peer: "Peer", start_line: int, start_pkt: int) -> tuple[list[str], list[str]]:
    """What the peer received and logged from these positions on."""
    if peer.packet_log is None:
        raise RuntimeError(f"{peer.folder.name}: no packet log attached")
    packets = [
        shown(entry.kind, entry.data)
        for entry in peer.packet_log.snapshot(start_pkt)
        if entry.kind in MASKED
    ]
    log = []
    with peer.condition:
        lines = peer.lines[start_line:]
    for line in lines:
        if found := NET_LINE.search(line):
            text = found[2]
            for number, name in NUMBERS:
                text = number.sub(name, text)
            log.append(f"{found[1]} {text}")
    return packets, log


def last(talk: "Talk", peer: "Peer", kind: int) -> bytes:
    """The peer's last packet of a type."""
    return talk.received(peer, kind)[-1]


def connect(talk: "Talk", password: str | None, *expected: tuple[int, int]) -> None:
    """The joiner connects anew, gives a password if it is asked, and gets these packets."""
    joiner, server = talk.joiner, talk.server
    answers = [(joiner, *packet) for packet in expected]
    if password is None:
        talk.act(joiner, "reconnect 1", *answers)
        return
    talk.act(joiner, "reconnect 1", (joiner, AUTH_REQUEST, 1))
    talk.act(joiner, f"password {password}", (server, AUTH_RESPONSE, 1), *answers)


def admit(talk: "Talk", guest: "Peer", active: int) -> None:
    """The server takes a client by its key, which it lists, and asks for no password."""
    guest.wait("Client::status = ACTIVE")
    # The request comes after the guest's join starts, and the server's log orders nothing in
    # the guest's (#1705).
    guest.wait_packet(AUTH_REQUEST)
    talk.server.wait("status = ACTIVE", active)
    if last(talk, guest, AUTH_REQUEST)[1] != BY_KEY:
        raise RuntimeError("the listed key is not the server's first method")
    expected = (BY_KEY, bytes.fromhex(multiplayer.AUTH_PUBLIC))
    actual = guest.proxy.last_client_auth() if guest.proxy is not None else None
    if actual != expected:
        raise RuntimeError(
            f"authorized-key client presented {actual!r}, expected {expected!r}"
        )


def leave(
    talk: "Talk",
    peers: list["Peer"],
    start: Callable[[], "Peer"],
    *,
    set_password: Callable[[bytes], None] | None = None,
) -> Left:
    """The joiner is kicked and comes back with the password; then it and a guest, who joined
    by key, are banned at once, and the joiner stays out."""
    server, issuer, joiner = talk.peers
    start_lines = []
    start_pkts = []
    for peer in talk.peers:
        with peer.condition:
            start_lines.append(len(peer.lines))
        start_pkts.append(peer.packet_cursor())
    active = server.count("status = ACTIVE")
    keys = authorize(talk)
    out = [(joiner, SERVER_ERROR, 1), (issuer, SERVER_ERROR_QUIT, 1)]

    talk.act(server, f'kick {talk.identity(joiner)} "out 574"', *out)
    if last(talk, joiner, SERVER_ERROR) != bytes((3, KICKED)) + b"out 574\0":
        raise RuntimeError("the kick does not give its reason")

    talk.act(server, f"set network.server_password {PASSWORD}")
    if set_password is not None:
        set_password(PASSWORD.encode())
    connect(talk, "wrong574", (SERVER_ERROR, 1))
    if last(talk, joiner, SERVER_ERROR) != bytes((3, WRONG_PASSWORD)):
        raise RuntimeError("the server takes a wrong password")
    connect(talk, PASSWORD, (SERVER_WELCOME, 1))
    server.wait("status = ACTIVE", active + 1)

    talk.act(server, f"authorized_key add server {multiplayer.AUTH_PUBLIC}")
    guest = start()
    # The session ends every process of this list if a step fails.
    peers.append(guest)
    admit(talk, guest, active + 2)

    # All three clients have the address, and the one that asks for the ban stays.
    ban_cursor = issuer.packet_cursor()
    talk.act(
        issuer,
        f'rcon right574 "ban {talk.identity(joiner)}"',
        (joiner, SERVER_ERROR, 1),
        (guest, SERVER_ERROR, 1),
        (issuer, SERVER_ERROR_QUIT, 2),
    )
    # The console also sends its lines on the clients that leave, in packets before the answer.
    issuer.wait_packet_match(
        "rcon ban reply",
        lambda entry: (
            entry.kind == SERVER_RCON and b"Banned 2 client(s).\0" in entry.data
        ),
        after=ban_cursor,
    )
    connect(talk, None, (SERVER_BANNED, 1))
    talk.act(server, f"unban {ADDRESS}")
    server.wait(f"Unbanned {ADDRESS}.")

    guest.finish()
    peers.remove(guest)

    firsts = zip((*talk.peers, guest), (*start_lines, 0), (*start_pkts, 0), strict=True)
    found = {
        peer.folder.name: seen(peer, first_line, first_pkt)
        for peer, first_line, first_pkt in firsts
    }
    return {
        "keys": keys,
        "packets": {name: packets for name, (packets, _) in found.items()},
        "server": found[server.folder.name][1],
    }
