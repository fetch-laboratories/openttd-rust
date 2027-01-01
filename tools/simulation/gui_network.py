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
from .content_protocol import REVISION, SERVER_CONTENT, fixture_revision, packet
from .coordinator_protocol import (
    DIRECT,
    GC_CONNECT_FAILED,
    GC_CONNECTING,
    GC_LISTING,
    GC_REGISTER_ACK,
    GC_TURN_CONNECT,
    ISOLATED,
    TURN_CONNECTED,
    UNLISTED,
)
from .coordinator_protocol import (
    STUN as STUN_TYPE,
)
from .coordinator_protocol import (
    TURN as TURN_TYPE,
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
        "OPENTTD_GUI_NO_CERTS": "1",
    }


def traffic(run_dir: Path) -> list[str]:
    """The library makes the file at the start, so one that is missing was lost."""
    return (run_dir / TRAFFIC).read_text().splitlines()


def unasked(lines: list[str], peers: Iterable[str], sends: Iterable[str]) -> list[str]:
    """The peers to which the original sent nothing, and the texts that none of its lines has."""
    asked = {
        peer
        for _, _, peer, what in (line.split(" ", 3) for line in lines)
        if what not in ("connected", "joined", "closed", "refused")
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


# PacketGameType.
SERVER_FULL, SERVER_BANNED, CLIENT_JOIN, SERVER_ERROR = range(4)
SERVER_GAME_INFO = 6
SERVER_AUTH_REQUEST, CLIENT_AUTH_RESPONSE, SERVER_ENABLE_ENCRYPTION = range(10, 13)
CLIENT_IDENTIFY, SERVER_CHECK_NEWGRFS = 13, 14
SERVER_WELCOME, SERVER_CLIENT_INFO, CLIENT_GETMAP = 16, 17, 18
SERVER_WAIT, SERVER_MAP_BEGIN, SERVER_MAP_SIZE, SERVER_MAP_DATA = range(19, 23)
SERVER_MAP_DONE, CLIENT_MAP_OK, SERVER_JOIN, SERVER_FRAME = 23, 24, 25, 26
SERVER_COMMAND, SERVER_CHAT, SERVER_EXTERNAL_CHAT = 30, 32, 33
SERVER_MOVE, SERVER_CONFIG_UPDATE, SERVER_QUIT = 37, 39, 41
# NetworkErrorCode.
NOT_EXPECTED, WRONG_PASSWORD = 7, 10
# NetworkAuthenticationMethod.
KEY_EXCHANGE_ONLY, PASSWORD = 0, 1
# CompanyID and Owner constants.
OWNER_DEITY, COMPANY_NEW_COMPANY, COMPANY_SPECTATOR = 0x12, 0xFE, 0xFF
# NetworkAction.
ACTION_JOIN, ACTION_LEAVE, ACTION_SERVER_MESSAGE = 0, 1, 2
ACTION_CHAT, ACTION_CHAT_COMPANY, ACTION_CHAT_CLIENT = 3, 4, 5
# Commands::CustomNewsItem and NewsType::General (`command_type.h`, `news_type.h`).
CMD_CUSTOM_NEWS_ITEM, NEWS_GENERAL = 92, 15
# `STR_JUST_RAW_STRING` (`table/strings.h`) and `SCC_ENCODED_*` (`table/control_codes.h`).
STR_JUST_RAW_STRING = 0x883F
# ConnectionType values re-exported for host scenarios.
CONNECTION_TYPES = (ISOLATED, DIRECT, STUN_TYPE, TURN_TYPE, UNLISTED)
# Each encrypted packet fits inside SEND_MTU (1460) and each serve round fits under 32 KiB.
MAP_PACKET_BYTES, MAP_ROUND_BYTES = 1400, 28_000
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


def registered(code: str, connection_type: int, secret: str = "secret") -> bytes:
    """The Game Coordinator acknowledges a server's registration with an invite code and type."""
    return packet(GC_REGISTER_ACK, text(code, secret) + u8(connection_type))


def relayed() -> bytes:
    """The relay has the server at its other end, whose address it names."""
    return packet(TURN_CONNECTED, text("127.0.0.1"))


def content_download_metadata(
    kind: int, cid: int, filename: str | bytes, total_size: int
) -> bytes:
    """The opening `SERVER_CONTENT` metadata packet of a TCP content download."""
    raw_name = filename.encode() if isinstance(filename, str) else filename
    return packet(
        SERVER_CONTENT, u8(kind) + u32(cid) + u32(total_size) + raw_name + b"\0"
    )


def content_download_chunk(data: bytes) -> bytes:
    """One data chunk packet of a TCP content download."""
    return packet(SERVER_CONTENT, data)


def content_download_end() -> bytes:
    """The empty terminating `SERVER_CONTENT` packet of a TCP content download."""
    return packet(SERVER_CONTENT)


def _pack_rounds(packets: list[bytes]) -> list[bytes]:
    """Pack wire packets into serve rounds under the library's 32 KiB buffer limit."""
    rounds: list[bytes] = []
    current = bytearray()
    for wire in packets:
        if current and len(current) + len(wire) > MAP_ROUND_BYTES:
            rounds.append(bytes(current))
            current = bytearray()
        current += wire
    if current:
        rounds.append(bytes(current))
    return rounds


def content_download(
    kind: int,
    cid: int,
    filename: str | bytes,
    data: bytes,
    *,
    chunk_size: int = MAP_PACKET_BYTES,
) -> list[bytes]:
    """A full TCP content download split into serve rounds under `MAP_ROUND_BYTES`."""
    packets = [
        content_download_metadata(kind, cid, filename, len(data)),
        *(
            content_download_chunk(data[offset : offset + chunk_size])
            for offset in range(0, len(data), chunk_size)
        ),
        content_download_end(),
    ]
    return _pack_rounds(packets)


def _encrypted_packet(
    cipher: crypto_peer.Aead, kind: int, payload: bytes = b""
) -> bytes:
    """Frame and encrypt one game-protocol packet with `cipher`."""
    hidden, mac = cipher.write(u8(kind) + payload)
    return u16(2 + len(mac) + len(hidden)) + mac + hidden


class Admission:
    """The server's side of a join. The game's keys are made of the input library's random
    bytes, so what the server encrypts can be written beforehand, in the order it is sent."""

    SECRET, NONCE = bytes([0x33]) * 32, bytes([0x44]) * 24
    # Public key hex of a game whose client secret comes from `getrandom` (all 0x5A bytes).
    GUEST_KEY = crypto_peer.public_key(bytes([0x5A]) * 32).hex()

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
        return _encrypted_packet(self.cipher, kind, payload)

    def welcome(self, client_id: int = 2) -> bytes:
        """The server has no NewGRFs, and gives the game its client ID."""
        return self.packet(SERVER_CHECK_NEWGRFS, u8(0)) + self.packet(
            SERVER_WELCOME, u32(client_id)
        )

    def client_info(
        self, client_id: int, playas: int, name: str, key: str = ""
    ) -> bytes:
        """Inform the guest about a client's company, name and public key."""
        return self.packet(
            SERVER_CLIENT_INFO, u32(client_id) + u8(playas) + text(name, key)
        )

    def map_done(self) -> bytes:
        return self.packet(SERVER_MAP_DONE)

    def map_rounds(self, compressed: bytes, frame: int = 0) -> list[bytes]:
        """Split a compressed save into serve rounds under the library's 32 KiB buffer limit."""
        packets = [
            self.packet(SERVER_MAP_BEGIN, u32(frame)),
            self.packet(SERVER_MAP_SIZE, u32(len(compressed))),
            *(
                self.packet(
                    SERVER_MAP_DATA, compressed[offset : offset + MAP_PACKET_BYTES]
                )
                for offset in range(0, len(compressed), MAP_PACKET_BYTES)
            ),
            self.map_done(),
        ]
        return _pack_rounds(packets)

    def frame(
        self, counter: int, counter_max: int | None = None, token: int | None = None
    ) -> bytes:
        """Allow the guest to progress to `counter_max`, optionally carrying a sync token."""
        end = counter if counter_max is None else counter_max
        payload = u32(counter) + u32(end) + (b"" if token is None else u8(token))
        return self.packet(SERVER_FRAME, payload)

    def chat(
        self,
        action: int,
        client_id: int,
        message: str,
        *,
        self_send: bool = False,
        data: int = 0,
    ) -> bytes:
        """Deliver a chat message from or to `client_id`."""
        payload = (
            u8(action)
            + u32(client_id)
            + u8(int(self_send))
            + text(message)
            + data.to_bytes(8, "little", signed=True)
        )
        return self.packet(SERVER_CHAT, payload)

    def external_chat(self, source: str, colour: int, user: str, message: str) -> bytes:
        """Deliver an external chat message with an explicit console `TextColour`."""
        payload = text(source) + u16(colour) + text(user, message)
        return self.packet(SERVER_EXTERNAL_CHAT, payload)

    def quit(self, client_id: int) -> bytes:
        """Tell the guest that `client_id` has left."""
        return self.packet(SERVER_QUIT, u32(client_id))

    def move(self, client_id: int, company_id: int) -> bytes:
        """Tell the guest that `client_id` moved to `company_id`."""
        return self.packet(SERVER_MOVE, u32(client_id) + u8(company_id))

    def config_update(self, max_companies: int, server_name: str) -> bytes:
        """Update the guest's view of the server's name and company limit."""
        return self.packet(SERVER_CONFIG_UPDATE, u8(max_companies) + text(server_name))

    def custom_news(self, message: str, frame: int) -> bytes:
        """Queue `CmdCustomNewsItem` as `OWNER_DEITY` so the guest shows a newspaper."""
        encoded = f"\ue001{STR_JUST_RAW_STRING:x}\x1e\ue003{message}".encode()
        args = bytes((NEWS_GENERAL, COMPANY_SPECTATOR, 0)) + encoded + b"\0"
        payload = (
            u8(OWNER_DEITY)
            + u16(CMD_CUSTOM_NEWS_ITEM)
            + u16(0)
            + u16(len(args))
            + args
            + u8(0)
            + u32(frame)
            + u8(0)
        )
        return self.packet(SERVER_COMMAND, payload)


class Player:
    """The client's side of a join against a game acting as server. The server's secret and
    nonces come from the input library's random bytes (all 0x5A), so every encrypted packet
    the player sends can be prepared beforehand."""

    SERVER_SECRET, SERVER_NONCE = bytes([0x5A]) * 32, bytes([0x5A]) * 24

    def __init__(self, seed: int = 0x33, password: str = "") -> None:
        self.secret = bytes([seed]) * 32
        self.public = crypto_peer.public_key(self.secret)
        server_public = crypto_peer.public_key(self.SERVER_SECRET)
        self._auth, (key, _) = crypto_peer.auth_response(
            self.secret, server_public, self.SERVER_NONCE, password.encode()
        )
        self.cipher = crypto_peer.Aead(key, self.SERVER_NONCE)

    def join(self) -> bytes:
        return packet(CLIENT_JOIN, text(REVISION.decode()) + u32(NEWGRF_VERSION))

    def auth_response(self) -> bytes:
        return packet(CLIENT_AUTH_RESPONSE, self._auth)

    def packet(self, kind: int, payload: bytes = b"") -> bytes:
        return _encrypted_packet(self.cipher, kind, payload)

    def identify(self, name: str, company: int = COMPANY_SPECTATOR) -> bytes:
        """Identify the player; without NewGRFs the server welcomes it straight away."""
        return self.packet(CLIENT_IDENTIFY, text(name) + u8(company))

    def get_map(self) -> bytes:
        """Ask the server for the map dump so the client can advance past authorization."""
        return self.packet(CLIENT_GETMAP)

    def map_ok(self) -> bytes:
        """Acknowledge the map so the server promotes the client to `STATUS_PRE_ACTIVE`."""
        return self.packet(CLIENT_MAP_OK)
