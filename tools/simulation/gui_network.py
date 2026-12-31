"""The network of a `gui-*` script: the peers that its lines play, and the bytes they send.

The input library is the peer, on the game's own thread (`rust/openttd-gui-input/src/peer.rs`),
so a script holds every byte that a server sends beforehand. Both games take one revision, as a
server's has to be the game's own. No script reaches a live service: the library leads the
addresses that a script listens for to itself, and refuses all others.
"""

import re
from collections.abc import Iterable
from dataclasses import dataclass
from pathlib import Path

from . import crypto_peer
from .admin_protocol import text, u8, u16, u32
from .console_adapter import console_adapter
from .content_protocol import REVISION, fixture_revision, packet
from .coordinator_protocol import (
    GC_CONNECT_FAILED,
    GC_CONNECTING,
    GC_LISTING,
    GC_TURN_CONNECT,
    TURN_CONNECTED,
)

# The version of the original's release for NewGRFs.
NEWGRF_VERSION = 0x1F386D64
# What a game did on the network, a line each (`exports.rs`).
TRAFFIC = "gui-network.txt"
COORDINATOR, STUN, CONTENT, TURN = 3976, 3975, 3978, 3974
SERVER = 3979


def relinked(build: Path, folder: Path, env: dict[str, str], kind: str) -> Path:
    """The game of a build with the revision that both games take."""
    folder.mkdir(parents=True, exist_ok=True)
    source = folder / "revision.cpp"
    revision = fixture_revision((build / "generated/rev.cpp").read_text())
    # A join sends this number, and by its bit for a release the title screen hides a warning.
    revision, count = re.subn(
        r"^(const .* _openttd_newgrf_version = ).*;$",
        rf"\g<1>{NEWGRF_VERSION:#x};",
        revision,
        flags=re.M,
    )
    if count != 1:
        raise RuntimeError(f"{build}: no single _openttd_newgrf_version")
    source.write_text(revision)
    return console_adapter(
        build,
        folder,
        env,
        source,
        kind,
        wraps=None,
        replace_objects=("generated/rev.cpp.o",),
    )


def environment() -> dict[str, str]:
    """The project's services, all on this machine."""
    return {
        "OTTD_COORDINATOR_CS": f"127.0.0.1:{COORDINATOR}",
        "OTTD_STUN_CS": f"127.0.0.1:{STUN}",
        "OTTD_CONTENT_SERVER_CS": f"127.0.0.1:{CONTENT}",
        "OTTD_CONTENT_MIRROR_URI": "http://127.0.0.1:9/bananas",
        "OTTD_SURVEY_URI": "http://127.0.0.1:9/survey",
    }


def traffic(run_dir: Path) -> list[str]:
    """The library makes the file at the start, so one that is missing was lost."""
    return (run_dir / TRAFFIC).read_text().splitlines()


def unasked(lines: list[str], peers: Iterable[str], sends: Iterable[str]) -> list[str]:
    """The peers to which the original sent nothing, and the texts that none of its lines has."""
    asked = {
        peer
        for _, _, peer, what in (line.split(" ", 3) for line in lines)
        if what not in ("connected", "closed", "refused")
    }
    return [
        *(
            f"the original sent nothing to {peer}"
            for peer in peers
            if peer not in asked
        ),
        *(
            f"the original did nothing like {text!r} on the network"
            for text in sends
            if not any(text in line for line in lines)
        ),
    ]


# PacketGameType, as far as a server answers a game that is no player yet.
SERVER_FULL, SERVER_BANNED, _, SERVER_ERROR = range(4)
SERVER_GAME_INFO = 6
SERVER_AUTH_REQUEST, _, SERVER_ENABLE_ENCRYPTION = range(10, 13)
SERVER_CHECK_NEWGRFS, _, SERVER_WELCOME = range(14, 17)
SERVER_WAIT, SERVER_MAP_BEGIN, SERVER_MAP_SIZE, SERVER_MAP_DATA = range(19, 23)
# NetworkErrorCode.
NOT_EXPECTED, WRONG_PASSWORD = 7, 10
# NetworkAuthenticationMethod.
KEY_EXCHANGE_ONLY, PASSWORD = 0, 1
TICKS_PER_HOUR = 60 * 60 * 1000 // 27


@dataclass(frozen=True)
class Game:
    """The game info of a server (`network_game_info.cpp`), in its latest version. By default
    the game can join it."""

    name: str
    revision: str = REVISION.decode()
    clients: tuple[int, int] = (4, 25)
    companies: tuple[int, int] = (3, 15)
    size: tuple[int, int] = (256, 256)
    # 1 January 1990 and 1 January 1950.
    dates: tuple[int, int] = (726834, 712224)
    hours: float = 1.5
    landscape: int = 0
    password: bool = False
    # The names of NewGRFs that the game does not have.
    newgrfs: tuple[str, ...] = ()
    script: tuple[str, int] | None = None

    def encode(self) -> bytes:
        script, version = self.script or ("", 0xFFFFFFFF)
        newgrfs = (
            b"NON" + u8(index) + bytes(16) + text(name)
            for index, name in enumerate(self.newgrfs)
        )
        ticks = int(self.hours * TICKS_PER_HOUR)
        return b"".join(
            (
                u8(7),
                ticks.to_bytes(8, "little"),
                # Each NewGRF comes with its name.
                u8(1),
                u32(version),
                text(script),
                u8(len(self.newgrfs)),
                *newgrfs,
                *map(u32, self.dates),
                # The companies, and in place of the most spectators the most clients.
                bytes((self.companies[1], self.companies[0], self.clients[1])),
                text(self.name, self.revision),
                bytes((self.password, self.clients[1], self.clients[0], 1)),
                *map(u16, self.size),
                u8(self.landscape),
                # Whether it is a dedicated server.
                u8(1),
            )
        )

    def answer(self) -> bytes:
        """What the server answers a query with."""
        return packet(SERVER_GAME_INFO, self.encode())


def error(code: int) -> bytes:
    return packet(SERVER_ERROR, u8(code))


def listed(servers: dict[str, Game]) -> bytes:
    """The Game Coordinator's list, by the address or the invite code of each server."""
    described = b"".join(
        text(address) + game.encode() for address, game in servers.items()
    )
    return packet(GC_LISTING, u16(len(servers)) + described) + packet(
        GC_LISTING, u16(0)
    )


def connecting(token: str, code: str) -> bytes:
    """The Game Coordinator takes up the wish to join the server of an invite code."""
    return packet(GC_CONNECTING, text(token, code))


def relay(token: str, port: int = TURN) -> bytes:
    """The Game Coordinator has only its relay left to connect the two."""
    address = f"127.0.0.1:{port}"
    return packet(GC_TURN_CONNECT, text(token) + u8(1) + text("ticket", address))


def connect_failed(token: str) -> bytes:
    return packet(GC_CONNECT_FAILED, text(token))


def relayed() -> bytes:
    """The relay has the server at its other end, whose address it names."""
    return packet(TURN_CONNECTED, text("127.0.0.1"))


class Admission:
    """The server's side of a join. The game's keys are made of the input library's random
    bytes, so what the server encrypts can be written beforehand, in the order it is sent."""

    SECRET, NONCE = bytes([0x33]) * 32, bytes([0x44]) * 24

    def __init__(self, password: str = "") -> None:
        client = crypto_peer.public_key(bytes([0x5A]) * 32)
        self.public = crypto_peer.public_key(self.SECRET)
        # The server derives the client's side too: the secret that both share is the same.
        _, key = crypto_peer.derive_keys(
            bytes([0x5A]) * 32, client, self.public, password.encode()
        )
        self.method = PASSWORD if password else KEY_EXCHANGE_ONLY
        self.cipher = crypto_peer.Aead(key, self.NONCE)

    def ask(self) -> bytes:
        """Ask for the game's key, and for the password where there is one."""
        payload = u8(self.method) + self.public + self.NONCE
        return packet(SERVER_AUTH_REQUEST, payload)

    def admit(self) -> bytes:
        """From here on both sides encrypt. The game has to answer who it is."""
        return packet(SERVER_ENABLE_ENCRYPTION, self.NONCE)

    def packet(self, kind: int, payload: bytes = b"") -> bytes:
        hidden, mac = self.cipher.write(u8(kind) + payload)
        return u16(2 + len(mac) + len(hidden)) + mac + hidden

    def welcome(self) -> bytes:
        """The server has no NewGRFs, and makes the game its second client."""
        return self.packet(SERVER_CHECK_NEWGRFS, u8(0)) + self.packet(
            SERVER_WELCOME, u32(2)
        )
