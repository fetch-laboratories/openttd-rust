"""How the server of network-protocol-loopback sends its map: the packets of each transfer, and
a client that leaves during its download while two others wait."""

import re
import struct
import time
from collections.abc import Callable
from itertools import groupby
from typing import TYPE_CHECKING, TypedDict

if TYPE_CHECKING:
    from .network_protocol import Peer

# PacketGameType of the packets that make or end a transfer.
SERVER_WELCOME, SERVER_WAIT = 16, 19
MAP_BEGIN, MAP_SIZE, MAP_DONE = 20, 21, 23
CLIENT_QUIT = 40
HELD = "NET574 save held"
# How many saves `leave` holds, one after the other.
HELD_SAVES = 3
# The game thread has cancelled the held save and waits for its end.
AWAITED = "NET574 save awaited"
# A line of the debug level `net`, without its date.
NET_LINE = re.compile(r"dbg: \[net:\d\] (.*)")


class Observed(TypedDict):
    """The bytes of a full data packet, the places in the queue that the waiting clients heard,
    and what the server logs from the leaver's quit to the end of its connection."""

    full: int
    issuer: list[int]
    joiner: list[int]
    closing: list[str]


def received(peer: "Peer", kind: int) -> list[bytes]:
    """The payloads of the peer's packets of a type so far."""
    with peer.condition:
        lines = list(peer.lines)
    return [
        bytes.fromhex(parts[6])
        for line in lines
        if line.startswith("NET574 packet ") and (parts := line.split())[5] == str(kind)
    ]


def places(peer: "Peer") -> list[int]:
    """The places in the queue that the peer heard, without the repetitions: the server tells
    a client that waits its place again every two seconds."""
    return [place for place, _ in groupby(p[1] for p in received(peer, SERVER_WAIT))]


def until(peer: "Peer", what: str, reached: Callable[[], bool]) -> None:
    """Wait at most a step for something in the peer's log."""
    deadline = time.monotonic() + peer.step
    while not reached():
        if time.monotonic() >= deadline or peer.ended:
            raise RuntimeError(
                f"{peer.folder.name}: missing {what}; last line: {peer.last()}"
            )
        time.sleep(0.02)


def quit_line(server: "Peer") -> int | None:
    """The index of the leaver's quit packet, the only one that comes with a save held."""
    held = False
    for index, line in enumerate(server.lines):
        held = held or line == HELD
        if held and re.match(rf"NET574 packet true \d+ \d+ {CLIENT_QUIT} ", line):
            leaver = leaver_id(server)
            if line.split()[3] == str(leaver):
                return index
    return None


def leaver_id(server: "Peer") -> int:
    """The client whose map was being saved when the save thread was first held."""
    before = server.lines[: server.lines.index(HELD)]
    first = [m for line in before if (m := FIRST_PACKET.search(line))]
    return int(first[-1][1])


FIRST_PACKET = re.compile(r"client\[(\d+)\] SendMap\(\): first_packet")


def leave(peers: list["Peer"], start: Callable[[], "Peer"]) -> None:
    """A fourth client leaves while the server saves the map for it. The two others join anew
    and wait for their maps meanwhile, so its end starts the next one's save."""
    server, issuer, joiner = peers
    hold = server.folder / "hold-save"
    hold.touch()
    leaver = start()
    # The session ends every process of this list if a step fails.
    peers.append(leaver)
    server.wait(HELD)
    hold.touch()
    for waiting in (issuer, joiner):
        waits = len(received(waiting, SERVER_WAIT))
        waiting.trigger("reconnect 1")
        until(
            waiting,
            "its place in the queue",
            lambda peer=waiting, count=waits: len(received(peer, SERVER_WAIT)) > count,
        )
    leaver.finish()
    server.wait(AWAITED)
    server.release("save-1")
    # The issuer stays in its download until the joiner has heard that it is the next, and the
    # joiner in its own until the issuer has joined.
    server.wait(HELD, 2)
    until(joiner, "its next place in the queue", lambda: places(joiner) == [2, 1])
    hold.touch()
    server.release("save-2")
    issuer.wait("NET574 ready issuer", 3)
    server.wait("status = ACTIVE", 4)
    server.wait(HELD, 3)
    server.release("save-3")
    joiner.wait("NET574 ready hold", 2)
    server.wait("status = ACTIVE", 5)
    peers.remove(leaver)


def transfers(peer: "Peer") -> list[tuple[int, list[int]]]:
    """The size that the server told, and the lengths of the data packets, of each map that the
    peer received whole. The size comes first and nothing after the end."""
    found = []
    size: int | None = None
    lengths: list[int] | None = None
    for line in peer.lines:
        parts = line.split()
        if line.startswith("NET574 data "):
            if lengths is None:
                raise RuntimeError(f"{peer.folder.name}: map data outside a transfer")
            lengths.append(int(parts[3]))
        elif line.startswith("NET574 packet "):
            kind, payload = int(parts[5]), bytes.fromhex(parts[6])
            if kind == MAP_BEGIN:
                size, lengths = None, []
            elif kind == MAP_SIZE:
                if size is not None or lengths is None:
                    raise RuntimeError(f"{peer.folder.name}: a second map size")
                size = struct.unpack_from("<I", payload, 1)[0]
            elif kind == MAP_DONE:
                if size is None or lengths is None:
                    raise RuntimeError(
                        f"{peer.folder.name}: a map end without its size"
                    )
                found.append((size, lengths))
                lengths = None
    return found


def observe(server: "Peer", *clients: tuple["Peer", int]) -> Observed:
    """What the maps' packets and the leaver's end show; each client joined so often."""
    full = set()
    for client, joins in clients:
        maps = transfers(client)
        if len(maps) != joins:
            raise RuntimeError(f"{client.folder.name}: {len(maps)} maps, not {joins}")
        for size, lengths in maps:
            if sum(lengths) != size:
                raise RuntimeError(f"{client.folder.name}: a map of a wrong size")
            if len(lengths) < 2 or lengths[-1] > lengths[0]:
                raise RuntimeError(f"{client.folder.name}: a map in {lengths}")
            full.update(lengths[:-1])
    if len(full) != 1:
        raise RuntimeError(f"data packets of {sorted(full)} bytes before the last one")
    (issuer, _), (joiner, _) = clients
    return {
        "full": full.pop(),
        "issuer": places(issuer),
        "joiner": places(joiner),
        "closing": closing(server, issuer, joiner),
    }


def closing(server: "Peer", issuer: "Peer", joiner: "Peer") -> list[str]:
    """The server's log of the leaver's end: its save is cancelled while the thread is still
    held, the next client's save starts, and the other one hears its new place, all before the
    connection closes."""
    start = quit_line(server)
    if start is None:
        raise RuntimeError("the leaver's quit is not in the server's log")
    lines = []
    for line in server.lines[start:]:
        if line == AWAITED:
            lines.append(line)
        elif found := NET_LINE.search(line):
            lines.append(found[1])
            if lines[-1].endswith(f"Client #{leaver_id(server)} closed connection"):
                break
    # The issuer had joined twice before, and the joiner once, which joins again later.
    first, second = (
        struct.unpack_from("<I", received(peer, SERVER_WELCOME)[joins], 1)[0]
        for peer, joins in ((issuer, 2), (joiner, 1))
    )
    places_in_log = [
        lines.index(line) if line in lines else -1
        for line in (
            AWAITED,
            f"client[{first}] SendMap(): first_packet",
            f"client[{second}] SendWait()",
        )
    ]
    if -1 in places_in_log or places_in_log != sorted(places_in_log):
        raise RuntimeError(f"the leaver's end is logged as {lines}")
    return lines
