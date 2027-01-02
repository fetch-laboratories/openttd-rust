"""Default two-client loopback observations through production game protocols."""

import errno
import json
import os
import re
import socket
import struct
import subprocess
import threading
import time
import zlib
from collections.abc import Callable
from dataclasses import dataclass, field
from functools import partial
from pathlib import Path
from typing import TypedDict, cast

from . import core, multiplayer, network_leave, network_map, network_talk
from .configuration import under_memcheck
from .console_adapter import CLOCK_STEP, RESOLVER_ORDER, console_adapter

NAME = "network-protocol-loopback"
# A rejected or dropped client leaves both processes running; without this the
# join waits last the per-game timeout. Closes and errors are expected only after
# the invalid admission, which sends one error.
JOIN_FAILURE = re.compile(
    r"SendError\(\)|Receive_SERVER_ERROR\(\)|Receive_CLIENT_ERROR\(\)"
    r"|closed connection|connection lost|has been disconnected"
)
SEND_ERROR = re.compile(
    r"SendError\(\)|Receive_SERVER_ERROR\(\)|Receive_CLIENT_ERROR\(\)"
)
INVALID_ADMISSION = re.compile(
    r"(?:\[\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\] dbg: \[net:9\] )?"
    r"client\[\d+\] SendError\(\): error=7"
)
# Each wait of a session, cleanup included, is bounded by this or the per-game
# timeout when smaller. A passing step takes about two seconds; the per-game
# timeout equals the shard job's limit, which cancelled the job before (#693).
STEP_LIMIT = 120
# Valgrind slows a game down this much or more: `simulate --memcheck` waits so many times
# longer, and a server allows its clients the most ticks that the settings take.
MEMCHECK_FACTOR = 10
MEMCHECK_PATIENCE = {
    f"max_{wait}_time": "32000" for wait in ("init", "join", "password", "lag")
}
REFUSAL = re.compile(r"only available to a network server|forbidden|Only the server")
# What only a server may run, for a client to try, and the log of its console.
SERVER_ONLY = (
    "pause",
    "unpause",
    "resetengines",
    "start_ai",
    "stop_ai 1",
    "reload_ai 1",
    "rescan_ai",
    "rescan_game",
)
# What a client says when the random state of a sync packet is not its own. It may also log
# "Missed frame for sync-test": the server sends a frame and its sync packet by two calls, and
# a client that reads between them runs the frame first. So the comparisons are counted.
SYNC_ERROR = re.compile(r"Sync error|sync_err", re.I)
SENT_SYNC = re.compile(
    r"client\[(\d+)\] SendSync\(\), frame_counter=(\d+), sync_seed_1=(\d+)"
)
# Ticks after the save's: the server stops for the clients' commands, and every peer saves.
HOLD_TICK, STOP_TICK = 4, 20
# The clear places of a client in the running game, and the commands that build on each.
LIVE_PLACES, PLACE_COMMANDS = 2, 4
LIVE_COMMANDS = LIVE_PLACES * PLACE_COMMANDS
# The server waits a second time, in the frame of this command of each client, until both have
# compared their states in a frame of an earlier one.
SECOND_HOLD = 4
# The least number of live frames from the last command's on that each client compares.
SYNC_CHECKS = 5
# How many commands the client may need until one runs in a frame with a comparison.
DRAWS = 50
CMD_ROAD_DEPOT, CMD_RENAME = 27, 63
# An address of this machine that only the scenario's own peers connect from.
BANNED = "127.0.0.3"
# What a server's console and log say of a ban, and of the peers that its listener meets.
BAN_LINE = re.compile(
    r"^(?:\[[-0-9: ]+\] )?(?:dbg: \[net:(?P<level>\d)\] )?"
    r"(?P<text>\[server\] .*|Banlist:|  \d+\) .*|Unbanned .*|.* banlist\.)$"
)
# How the server's game goes on: a sync check in each frame, and no limit on the bytes that it
# reads from a client in one. What is left of that limit depends on the frames since the client
# last sent any. One script, as the server reads one line of its console at a time.
LIVE = (
    "set network.sync_freq 1",
    "set network.bytes_per_frame 65535",
    "set network.bytes_per_frame_burst 65535",
    "unpause",
)
REFUSED = "exec scripts/refused.scr"
REFUSED_LOG = "refused.txt"
CALLBACK = "_Z30CcPlaySound_CONSTRUCTION_OTHER8CommandsRK11CommandCostN10StrongType7TypedefIj12TileIndexTagJNS3_7CompareENS3_7IntegerENS3_10CompatibleIiEENS8_IlEEEEE"


class Scenario(core.Scenario, total=False):
    network_protocol: bool


class Live(TypedDict):
    """The commands of the running game in the order of the server, each with its frame after
    the held one and which client sent it, and the random state after each of those frames."""

    commands: list[str]
    seeds: list[int]


class Summary(TypedDict):
    banned: list[str]
    command_payloads: list[str]
    callbacks: int
    game_info: list[str]
    left: network_leave.Left
    live: Live
    map: network_map.Observed
    replayed: int
    refused: list[str]
    rejected: str
    rng: list[int]
    said: dict[str, network_talk.Said]


class Result(core.Result, total=False):
    network_protocol: dict[str, Summary]


class StepExpired(RuntimeError):
    """A bounded wait of a session ended without what it waited for."""


def patient(limit: int) -> int:
    """The wait `limit`, longer for games under Valgrind."""
    return limit * MEMCHECK_FACTOR if under_memcheck() else limit


def patience() -> dict[str, str]:
    """The [network] settings of a server whose clients may run under Valgrind."""
    return MEMCHECK_PATIENCE if under_memcheck() else {}


def step_limit(timeout: int) -> int:
    return min(patient(STEP_LIMIT), timeout)


def scenarios(soak: bool) -> list[Scenario]:
    return [
        {
            "name": NAME,
            "kind": "save",
            "save": str(core.ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            "ticks": 1,
            "short_checkpoint": True,
            "network_protocol": True,
        }
    ]


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    import migration

    folder.mkdir(parents=True, exist_ok=True)
    source = core.ROOT / "tools/simulation/network_protocol-console.cpp"
    candidate = (build / "openttd-rust").is_file()
    replaced: tuple[str, ...] = ()
    if candidate:
        revision = multiplayer.fixture_revision(
            (build / "generated/rev.cpp").read_text(),
            (migration.REFERENCE_BUILD / "generated/rev.cpp").read_text(),
        )
        combined = folder / "network-protocol.cpp"
        # Relative include so ccache shares entries across worktrees (#1798).
        combined.write_text('#include "network_protocol-console.cpp"\n' + revision)
        source = combined
        replaced = ("generated/rev.cpp.o",)
    return console_adapter(
        build,
        folder,
        env,
        source,
        "network_protocol",
        wraps=(
            "pthread_setname_np",
            *(
                ("pthread_join",)
                if candidate
                else (
                    CALLBACK,
                    "_ZN23NetworkTCPSocketHandler13ReceivePacketEv",
                    "_ZNSt6thread4joinEv",
                )
            ),
            *CLOCK_STEP,
            *RESOLVER_ORDER,
        ),
        replace_objects=replaced,
        native_test_support=True,
    )


# A packet's type and its first byte, which is also a frame and the next packet's type.
PACKET_MARKER = re.compile(r" ?\d+ [0-9a-f]{2}")


def refuse_packet_marker(marker: str) -> None:
    """Fail a wait or count of a packet by a part of its line, which `wait_packet` replaces."""
    if PACKET_MARKER.fullmatch(marker):
        raise ValueError(
            f"{marker!r} also matches the frame and type of another packet: "
            "use wait_packet or count_packets (#1710)"
        )


@dataclass
class Peer:
    """A game whose output a reader thread collects. The scenario sees that output only as far as
    it has waited on this game: `lines` ends at the line that satisfied the last wait on it, or
    holds everything once `joined()` has seen the reader end, as `finish()` and `clean_up` do;
    a wait that succeeds after the end still shows only its own prefix. So what a step reads depends on its waits, never
    on how far the reader or another game has got. To read a line, wait for it or for a later
    one on the same game: a wait on another game orders nothing here (#1705)."""

    process: subprocess.Popen[str]
    folder: Path
    timeout: int
    # What the scenario may read, a prefix of `received`.
    lines: list[str] = field(default_factory=list)
    # Everything the reader has collected so far; only waits and `count` look at it.
    received: list[str] = field(default_factory=list)
    condition: threading.Condition = field(default_factory=threading.Condition)
    step: int = field(init=False)
    ended: bool = False
    # The lines before it hold no failure.
    checked: int = 0
    # How long a wait lasts where a scenario's steps are shorter than `step`.
    wait_limit: int | None = None
    reader: threading.Thread = field(init=False)

    @staticmethod
    def kind_of(line: str) -> int | None:
        """The type of the packet that a line `NET574 packet SERVER CLIENT FRAME TYPE BYTES`
        logs, or None for any other line. Match packets by this field and never by a part of
        the line: " 32 20" is also a frame 32 and a type 20, and a count of it went one past
        what the game had sent (#1710)."""
        if not line.startswith("NET574 packet "):
            return None
        return int(line.split()[5])

    def __post_init__(self) -> None:
        self.step = step_limit(self.timeout)
        self.reader = threading.Thread(target=self.collect, daemon=True)
        self.reader.start()

    def collect(self) -> None:
        assert self.process.stdout is not None
        try:
            with (
                self.process.stdout as output,
                (self.folder / "stderr.log").open("w") as log,
            ):
                for line in output:
                    log.write(line)
                    log.flush()
                    with self.condition:
                        self.received.append(line.rstrip())
                        self.condition.notify_all()
        except OSError as error:
            # How a pseudo-terminal ends once no process has it open.
            if error.errno != errno.EIO:
                raise
        finally:
            with self.condition:
                self.ended = True
                self.condition.notify_all()

    def reveal(self, end: int) -> None:
        """Let the scenario read the received lines before `end`. Hold the condition."""
        if end > len(self.lines):
            self.lines.extend(self.received[len(self.lines) : end])

    def wait_until(
        self,
        what: str,
        reached: Callable[[str], bool],
        after: int = 0,
        failure: re.Pattern[str] | None = None,
        allowed: re.Pattern[str] | None = None,
    ) -> int:
        """Show `reached` each line from `after` on, in order, until it returns true, and return
        that line's index; `lines` then ends there, unless it already went further. A line of
        `failure` since the last dismissed one fails the wait, except one full match of
        `allowed`. It lasts `wait_limit` seconds, or a step."""
        position = min(after, self.checked)
        used = False
        waited = self.step if self.wait_limit is None else self.wait_limit
        deadline = time.monotonic() + waited
        with self.condition:
            while True:
                while position < len(self.received):
                    line = self.received[position]
                    if (
                        failure is not None
                        and position >= self.checked
                        and failure.search(line)
                    ):
                        if not used and allowed is not None and allowed.fullmatch(line):
                            used = True
                        else:
                            self.reveal(position + 1)
                            raise RuntimeError(
                                f"{self.folder.name}: {line} before {what}"
                            )
                    if position >= after and reached(line):
                        self.reveal(position + 1)
                        return position
                    position += 1
                left = deadline - time.monotonic()
                if self.ended or left <= 0:
                    break
                self.condition.wait(left)
            self.reveal(len(self.received))
            why = "the process ended" if self.ended else f"{waited} s passed"
        raise StepExpired(
            f"{self.folder.name}: missing {what} ({why}); last line: {self.last()}"
        )

    def wait(
        self,
        marker: str,
        count: int = 1,
        failure: re.Pattern[str] | None = None,
        allowed: re.Pattern[str] | None = None,
        after: int = 0,
    ) -> int:
        """Wait for the `count`th line from `after` on that holds `marker`, and return its
        index. A line of `failure` before it fails, except one full match of `allowed`."""
        refuse_packet_marker(marker)
        found = 0

        def reached(line: str) -> bool:
            nonlocal found
            found += marker in line
            return found >= count

        return self.wait_until(f"{marker} of {count}", reached, after, failure, allowed)

    def wait_packet(
        self,
        kind: int,
        count: int = 1,
        failure: re.Pattern[str] | None = None,
        after: int = 0,
    ) -> int:
        """Wait for the line of the `count`th received packet of this type from `after` on,
        and return its index. The game logs a packet before its handler runs; the wait may
        end before or after the handler."""
        found = 0

        def reached(line: str) -> bool:
            nonlocal found
            found += self.kind_of(line) == kind
            return found >= count

        return self.wait_until(f"packet {kind} of {count}", reached, after, failure)

    def count(self, marker: str) -> int:
        """How many lines received so far hold `marker`: the baseline of a step's wait, read
        just before the action that it waits for, and nothing to check."""
        refuse_packet_marker(marker)
        with self.condition:
            return sum(marker in line for line in self.received)

    def count_packets(self, kind: int) -> int:
        """How many packets of this type the game received so far, as `count`."""
        with self.condition:
            return sum(self.kind_of(line) == kind for line in self.received)

    def dismiss(self, marker: str) -> None:
        """Wait for a line the scenario itself provoked, and count none up to it as a failure."""
        self.checked = self.wait(marker, after=self.checked) + 1

    def last(self) -> str:
        """The peer's last received line, for a diagnostic."""
        with self.condition:
            return self.received[-1] if self.received else "(none)"

    def trigger(self, action: str) -> None:
        pending = self.folder / "trigger.tmp"
        pending.write_text(action + "\n")
        pending.replace(self.folder / "trigger.txt")

    def exited(self, what: str) -> int:
        """The process's status, waiting at most one step for it to exit."""
        try:
            return self.process.wait(timeout=self.step)
        except subprocess.TimeoutExpired:
            raise StepExpired(
                f"{self.folder.name}: no exit within {self.step} s of {what}; "
                f"last line: {self.last()}"
            ) from None

    def joined(self) -> bool:
        """Whether the log reader finished within one step; if so, every line is read."""
        self.reader.join(self.step)
        if self.reader.is_alive():
            return False
        with self.condition:
            self.reveal(len(self.received))
        return True

    def finish(self) -> None:
        self.trigger("exit")
        if self.exited("its exit trigger") != 0:
            raise RuntimeError(f"{self.folder.name}: failed process exit")
        if not self.joined():
            raise StepExpired(
                f"{self.folder.name}: its log stayed open {self.step} s after exit; "
                f"last line: {self.last()}"
            )

    def release(self, held: str = "map") -> None:
        """Release the held map, the held save "save-n" or the held tick "tick-n", each through its own FIFO. That
        opens without blocking, retried until the step limit, so a peer that died cannot hold
        the session."""
        deadline = time.monotonic() + self.step
        while True:
            try:
                handle = os.open(
                    self.folder / f"{held}-release", os.O_WRONLY | os.O_NONBLOCK
                )
                break
            except OSError as error:
                # ENXIO: the peer has not opened its end, or never will.
                if error.errno != errno.ENXIO or time.monotonic() >= deadline:
                    raise StepExpired(
                        f"{self.folder.name}: {held} release not read within "
                        f"{self.step} s ({error.strerror}); last line: {self.last()}"
                    ) from None
                time.sleep(0.05)
        with os.fdopen(handle, "w") as release:
            release.write("release\n")


def start(
    binary: Path,
    folder: Path,
    source: Path,
    host: str,
    port: int,
    mode: str,
    timeout: int,
    env: dict[str, str],
) -> Peer:
    folder.mkdir(parents=True)
    core.write_config(
        # write_config reads only the kind and settings of a save game.
        cast(
            core.Scenario,
            {
                "kind": "save",
                "settings": {
                    "locale": {
                        key.removeprefix("locale."): str(value)
                        for key, value in core.rows(source, "PATS")[0].items()
                        if key.startswith("locale.")
                    },
                    "gui": {"threaded_saves": "false"},
                    # The server compresses the map that it sends, on its save thread.
                    "misc": {"savegame_format": "zlib" if mode == "server" else "none"},
                    "network": {
                        "server_game_type": "local",
                        "server_port": str(port),
                        # The held joiner takes the issuer's name, which the server makes unique.
                        "client_name": "Protocol574"
                        + ("issuer" if mode == "hold" else mode),
                        "participate_survey": "no",
                        "max_commands_in_queue": "128",
                        # A client whose map the scenario holds must not time out.
                        "max_download_time": "32000",
                        "client_secret_key": multiplayer.AUTH_SECRET,
                        **patience(),
                    },
                },
            },
        ),
        binary.parent,
        folder,
    )
    with (folder / "openttd.cfg").open("a") as config:
        config.write(f"\n[server_bind_addresses]\n{host} = \n")
    scripts = folder / "scripts"
    scripts.mkdir()
    (scripts / "game_start.scr").write_text(
        "network574 server\n" if mode == "server" else ""
    )
    (scripts / "on_client.scr").write_text(f"network574 {mode}\n")
    refused = [f"script {folder / REFUSED_LOG}", *SERVER_ONLY, "script"]
    (scripts / "refused.scr").write_text("\n".join(refused) + "\n")
    (scripts / "live.scr").write_text("\n".join(LIVE) + "\n")
    if mode == "hold":
        (folder / "hold-map").touch()
        os.mkfifo(folder / "map-release")
    if mode == "server":
        for held in (1, 2):
            os.mkfifo(folder / f"tick-{held}-release")
        for held in range(1, network_map.HELD_SAVES + 1):
            os.mkfifo(folder / f"save-{held}-release")
    arguments = (
        ["-D", "-g", str(source)]
        if mode == "server"
        else ["-n", f"{host}:{port}#1", "-vsdl", "-b32bpp-anim", "-r", "640x480"]
    )
    command = [
        str(binary),
        "-X",
        "-x",
        "-c",
        str(folder / "openttd.cfg"),
        "-snull",
        "-mnull",
        *arguments,
        "-d",
        "net=9,desync=1,sl=1",
    ]
    (folder / "command.json").write_text(json.dumps(command))
    process = core.open_own_game(
        command,
        folder,
        env
        | {
            "HOME": str(folder),
            "XDG_DATA_HOME": str(folder / "data"),
            "XDG_CONFIG_HOME": str(folder / "config"),
            "XDG_CACHE_HOME": str(folder / "cache"),
            "SDL_VIDEODRIVER": "offscreen",
            "OPENTTD_PROTOCOL_KEY": multiplayer.AUTH_PUBLIC,
            "OPENTTD_PROTOCOL_STOP": str(
                core.rows(source, "DATE")[0]["tick_counter"] + STOP_TICK
            ),
            "OPENTTD_PROTOCOL_HOLD": str(
                core.rows(source, "DATE")[0]["tick_counter"] + HOLD_TICK
            ),
        },
    )
    return Peer(process, folder, timeout)


def packets(peer: Peer, kind: int) -> list[bytes]:
    return [
        bytes.fromhex(parts[6])
        for line in peer.lines
        if line.startswith("NET574 packet ") and (parts := line.split())[5] == str(kind)
    ]


@dataclass
class Command:
    payload: bytes
    callback: int
    frame: int
    own: bool


def command(data: bytes) -> Command:
    # Company, u16 command/error, u16 native argument-buffer length, callback, frame, own.
    size = struct.unpack_from("<H", data, 6)[0]
    end = 8 + size
    if len(data) != end + 6:
        raise RuntimeError("unexpected server command envelope")
    return Command(
        data[1:end],
        data[end],
        struct.unpack_from("<I", data, end + 1)[0],
        bool(data[-1]),
    )


def check_reconnect_seen(joiner: Peer, welcomes: list[int]) -> None:
    """The joiner, still active, receives the issuer's reconnect: Receive_SERVER_QUIT for the
    first identity, for a client it knows (the unknown-client branch logs), and
    Receive_SERVER_JOIN for the second. The join trace precedes the lookup, so it shows the
    receiver ran, not which branch."""
    for receiver, client_id in (
        ("Receive_SERVER_QUIT", welcomes[0]),
        ("Receive_SERVER_JOIN", welcomes[1]),
    ):
        trace = re.compile(rf"Client::{receiver}\(\): client_id={client_id}$")
        if not any(trace.search(line) for line in joiner.lines):
            raise RuntimeError(f"joiner missed {receiver} for client {client_id}")
    if any("Unknown client (" in line for line in joiner.lines):
        raise RuntimeError("joiner received a quit for an unknown client")


def reconnect(server: Peer, issuer: Peer, joiner: Peer) -> None:
    """Let a joined client try what only a server may run, and then join anew."""
    network_talk.Talk(server, issuer, joiner).settle_join()
    issuer.trigger(REFUSED)
    issuer.wait(f"NET574 action {REFUSED}", failure=JOIN_FAILURE)
    issuer.trigger("reconnect 1")


def refused_lines(issuer: Peer) -> list[str]:
    """What the issuer's console said of the commands that only a server may run: one line for
    each, which names the command it refuses."""
    log = (issuer.folder / REFUSED_LOG).read_text().splitlines()
    refused = [
        re.sub(r"^\[[-0-9: ]+\] ", "", line)
        for line in log
        if "Console log" not in line
    ]
    wrong = [line for line in refused if not REFUSAL.search(line)]
    if len(refused) != len(SERVER_ONLY) or wrong:
        raise RuntimeError(f"the client's refused commands logged {refused}")
    return refused


def check_threaded_saves(peers: list[Peer]) -> None:
    """The server's save thread wrote the maps that it sent."""
    if any(
        "Cannot create savegame thread" in line for peer in peers for line in peer.lines
    ):
        raise RuntimeError("the server saved a map without its thread")


def unpack(save: Path) -> None:
    """Rewrite the server's compressed save as the uncompressed one that is compared."""
    packed = save.read_bytes()
    if packed[:4] != b"OTTZ":
        raise RuntimeError("the server's save is not compressed")
    save.write_bytes(b"OTTN" + packed[4:8] + zlib.decompress(packed[8:]))


@dataclass
class Site:
    """What one client builds: at each clear place a depot, raised land and a sign with a name
    of its own, and a copy of the vehicle in the depot."""

    sign: str
    vehicle: int
    depot: int
    places: list[int]

    def action(self) -> str:
        """The adapter's `build` line."""
        numbers = (self.vehicle, self.depot, *self.places)
        return " ".join(("build", self.sign, *map(str, numbers)))


def clear_places(
    chunks: core.Chunks, reach: range, count: int, taken: list[int]
) -> list[int]:
    """The first `count` tiles that are clear and flat as far as `reach` in both directions,
    each 8 tiles from the others and from the ones taken."""
    types, heights = (cast(bytes, chunks[cid]["raw"]) for cid in ("MAPT", "MAPH"))
    side = int(len(types) ** 0.5)
    square = [dx + dy * side for dx in reach for dy in reach]
    found: list[int] = []
    for tile in range(8 * side + 8, len(types) - 8 * side):
        # Tile type 0 is clear land.
        if (
            8 <= tile % side < side - 8
            and all(
                max(abs(tile % side - x % side), abs(tile // side - x // side)) >= 8
                for x in taken + found
            )
            and all(
                types[tile + step] >> 4 == 0 and heights[tile + step] == heights[tile]
                for step in square
            )
        ):
            found.append(tile)
            if len(found) == count:
                return found
    raise RuntimeError(f"the save has {len(found)} clear places, not {count}")


def construction(source: Path) -> list[Site]:
    """The sites of the paused game's builder and of the running game's two: a bus of their
    company 0, a depot of its road type and clear flat places, all from the save that both
    games load."""
    chunks = core.read_save(source)
    prefix = "roadveh[0]/common[0]/"
    bus = next(
        number
        for number, row in core.rows(chunks, "VEHS").items()
        if row["type"] == 1
        and row[prefix + "owner"] == 0
        and row[prefix + "subtype"] & 1
    )
    types = cast(bytes, chunks["MAPT"]["raw"])
    # MP_ROAD is 2.
    depot = next(
        row["xy"]
        for row in core.rows(chunks, "DEPT").values()
        if types[row["xy"]] >> 4 == 2
    )
    paused = clear_places(chunks, range(-1, 6), 1, [])
    live = clear_places(chunks, range(5), 2 * LIVE_PLACES, paused)
    return [
        Site("Protocol574", bus, depot, paused),
        Site("First574", bus, depot, live[:LIVE_PLACES]),
        Site("Second574", bus, depot, live[LIVE_PLACES:]),
    ]


def build(issuer: Peer, joiner: Peer, site: Site) -> None:
    """With the joiner in the game, the client builds and gets its last command's result."""
    joiner.wait("NET574 ready hold", failure=JOIN_FAILURE)
    issuer.trigger(site.action())
    issuer.wait("NET574 callback ", 25, failure=JOIN_FAILURE)


def identity(peer: Peer) -> int:
    """The client ID of the peer's last welcome."""
    return struct.unpack_from("<I", packets(peer, 16)[-1], 1)[0]


def in_server_order(server: Peer, clients: tuple[Peer, Peer]) -> tuple[Peer, Peer]:
    """The clients in the order in which the server goes through their sockets, as it logs its
    last sync packets. It accepts a connection before it reads a quit, so whether a client that
    joined anew has its old place depends on the time between the two."""
    with server.condition:
        sent = [m for line in server.lines if (m := SENT_SYNC.search(line))][-2:]
    order = [int(found[1]) for found in sent]
    known = {identity(peer): peer for peer in clients}
    if sorted(order) != sorted(known) or len({found[2] for found in sent}) != 1:
        raise RuntimeError(f"the last sync packets went to {order}, not {list(known)}")
    return known[order[0]], known[order[1]]


def build_live(
    server: Peer, clients: tuple[Peer, Peer], sites: list[Site]
) -> tuple[Peer, Peer]:
    """Both clients build at once in the running game. The server waits inside a tick until the
    commands of both are in its sockets, so it runs them in the same ticks each time, and once
    more until both have compared their states between the commands."""
    server.wait("NET574 held")
    builders = in_server_order(server, clients)
    sent = [peer.count("NET574 sent") for peer in builders]
    for peer, site in zip(builders, sites, strict=True):
        peer.trigger(site.action())
    for peer, before in zip(builders, sent, strict=True):
        peer.wait("NET574 sent", before + 1, SYNC_ERROR)
    server.release("tick-1")
    server.wait("NET574 held", 2)
    first = held_frame(server) + 1
    for peer in clients:
        await_sync(peer, range(first, first + SECOND_HOLD - 1), 1)
    server.release("tick-2")
    return builders


def held_frame(server: Peer) -> int:
    """The frame in which the server first waited."""
    return next(
        int(line.split()[3]) for line in server.lines if line.startswith("NET574 held ")
    )


def sync_error(peer: Peer) -> str | None:
    with peer.condition:
        return next((line for line in peer.lines if SYNC_ERROR.search(line)), None)


def compared(client: Peer) -> list[int]:
    """The live frames that ended with a comparison of the client's state."""
    with client.condition:
        return [
            int(line.split()[2])
            for line in client.lines
            if line.startswith("NET574 compares ")
        ]


def await_sync(client: Peer, frames: range, count: int) -> None:
    """Wait until the client has compared its state in so many of these live frames. States that
    differ stay so: a comparison in any later frame shows it."""
    found = 0

    def reached(line: str) -> bool:
        nonlocal found
        if line.startswith("NET574 compares "):
            found += int(line.split()[2]) in frames
        return found >= count or bool(SYNC_ERROR.search(line))

    client.wait_until(f"{count} sync checks from frame {frames.start} on", reached)
    if error := sync_error(client):
        raise RuntimeError(f"{client.folder.name}: {error}")


def lose_sync(peers: list[Peer], client: Peer) -> None:
    """The comparisons are real, those of a command's frame too: none failed so far, and the
    client loses its sync in the very frame of its command in which it left the server's
    sequence of random numbers, which the console calls `drew`. It tells the server, which
    closes the connection, and ends."""
    for peer in peers:
        if error := sync_error(peer):
            raise RuntimeError(f"{peer.folder.name}: {error}")
    # It leaves it only where a sync packet waits for the frame, which not every frame has.
    for attempt in range(1, DRAWS + 1):
        client.trigger("draw")
        client.wait("NET574 drew ", attempt)
        with client.condition:
            draws = [line for line in client.lines if line.startswith("NET574 drew ")]
        drew, due = draws[-1].split()[2:]
        if due == "true":
            break
    else:
        raise RuntimeError(f"{client.folder.name}: no sync check in {draws}")
    client.wait("Sync error detected")
    peers[0].wait("Receive_CLIENT_ERROR(): errorno=1")
    client.finish()
    # The whole log, up to the client's exit: no comparison after the error either (#1685).
    after = [frame for frame in compared(client) if frame >= int(drew)]
    if after != [int(drew)]:
        raise RuntimeError(
            f"{client.folder.name}: its state differs since frame {drew}, and it compared it "
            f"in frames {after} until it ended"
        )


def run_live(
    server: Peer, clients: tuple[Peer, Peer], sites: list[Site]
) -> tuple[tuple[Peer, Peer], Live]:
    """End the pause, let both clients build, and wait until every peer has saved its world and
    each client has compared its state."""
    enter(server, "exec scripts/live.scr")
    builders = build_live(server, clients, sites)
    # A client that finds a difference says so before the server hears of it.
    for peer in (*clients, server):
        peer.wait("NET574 saved ", failure=SYNC_ERROR)
    live = observe_live(server, builders)
    last = held_frame(server) + LIVE_COMMANDS
    for peer in clients:
        await_sync(peer, range(last, 1 << 32), SYNC_CHECKS)
    return builders, live


def observe_live(server: Peer, builders: tuple[Peer, Peer]) -> Live:
    """The server runs one command of each client in each frame after the held one, and tells
    both clients the same; only its sender gets a command as its own, with its callback."""
    held = held_frame(server)
    sent: dict[int, list[bytes]] = {identity(peer): [] for peer in builders}
    # Both queues were full before the first pair ran: the server read them in one loop, after
    # the held frame and before the next.
    for line in server.lines:
        if (
            line.startswith("NET574 packet true ")
            and (parts := line.split())[5] == "29"
        ):
            if int(parts[4]) == held:
                sent.setdefault(int(parts[3]), []).append(bytes.fromhex(parts[6]))
    if [len(data) for data in sent.values()] != [LIVE_COMMANDS] * 2:
        raise RuntimeError(
            f"the clients sent {[len(data) for data in sent.values()]} live commands "
            f"by the held frame, not {LIVE_COMMANDS} each"
        )
    turns = [
        (place, sender, data[1:-1], data[-1])
        for place, pair in enumerate(zip(*sent.values(), strict=True), 1)
        for sender, data in enumerate(pair)
    ]
    for number, peer in enumerate(builders):
        expected = [
            Command(data, callback if own else 0, held + place, own)
            for place, sender, data, callback in turns
            for own in (sender == number,)
        ]
        received = [
            found for data in packets(peer, 30) if (found := command(data)).frame > held
        ]
        if received != expected:
            wrong = next(
                (i for i, item in enumerate(expected) if received[i : i + 1] != [item]),
                len(expected),
            )
            raise RuntimeError(
                f"{peer.folder.name}: live command {wrong} of {len(expected)} is "
                f"{received[wrong : wrong + 1]}, not {expected[wrong : wrong + 1]}"
            )
    seeds = {
        int(found[2]): int(found[3])
        for line in server.lines
        if (found := SENT_SYNC.search(line))
    }
    states = [seeds[held + place] for place in range(LIVE_COMMANDS + 1)]
    if len(set(states)) != len(states):
        raise RuntimeError(f"the random state stands still between commands: {states}")
    return {
        "commands": [
            f"{place} {sender} {data.hex()} {callback}"
            for place, sender, data, callback in turns
        ],
        "seeds": states,
    }


def check_callbacks(
    server: Peer, builders: tuple[Peer, Peer], sites: list[Site]
) -> int:
    """Each client got the results of its own commands and of no other: the issuer's renames
    and the depots of each builder. The number of all."""
    paused, *live = sites
    count = 0
    for peer in (server, *builders):
        found = [
            line.split()[3:]
            for line in peer.lines
            if line.startswith("NET574 callback ")
        ]
        issuer = peer.folder.name == "issuer"
        places = paused.places if issuer else []
        if peer is not server:
            places = places + live[builders.index(peer)].places
        renames = [(str(CMD_RENAME), "true", "0")] * (24 if issuer else 0)
        if [(x[0], x[1], x[2]) for x in found[: len(renames)]] != renames or [
            (x[0], x[1], x[3]) for x in found[len(renames) :]
        ] != [(str(CMD_ROAD_DEPOT), "true", str(place)) for place in places]:
            raise RuntimeError(f"{peer.folder.name}: callback results are {found}")
        count += len(found)
    return count


def check_construction(source: Path, save: Path, sites: list[Site]) -> None:
    """The clients' vehicles, signs, depots and raised land are in the world that every peer
    saved, each sign with its builder's name at its builder's place."""
    before, after = core.read_save(source), core.read_save(save)
    old, new = (cast(bytes, chunks["MAPH"]["raw"]) for chunks in (before, after))
    side = int(len(old) ** 0.5)
    built = sorted((site.sign, place) for site in sites for place in site.places)
    signs = sorted(
        (str(row["name"]), row["x"] // 16 + row["y"] // 16 * side)
        for row in core.rows(after, "SIGN").values()
    )
    if signs != built:
        raise RuntimeError(f"the clients' signs are {signs}, not {built}")
    depots = {row["xy"] for row in core.rows(after, "DEPT").values()} - {
        row["xy"] for row in core.rows(before, "DEPT").values()
    }
    if depots != {place for _, place in built}:
        raise RuntimeError(f"the clients' new depots are at {sorted(depots)}")
    subtype = "roadveh[0]/common[0]/subtype"
    fronts = [
        sum(
            row["type"] == 1 and row[subtype] & 1
            for row in core.rows(chunks, "VEHS").values()
        )
        for chunks in (before, after)
    ]
    if fronts[1] != fronts[0] + len(built):
        raise RuntimeError(f"the clients built {fronts[1] - fronts[0]} vehicles")
    for _, place in built:
        raised = place + 3 + 3 * side
        if new[raised] != old[raised] + 1:
            raise RuntimeError(f"the land that a client raised at {raised} is not")


def observe(
    peers: list[Peer],
    rejected: bytes,
    source: Path,
    builders: tuple[Peer, Peer],
    sites: list[Site],
) -> Summary:
    server, issuer, joiner = peers
    sent = [
        data
        for data in packets(server, 29)
        if len(data) >= 4 and struct.unpack_from("<H", data, 2)[0] == 63
    ]
    first = [
        command(data)
        for data in packets(issuer, 30)
        if struct.unpack_from("<H", data, 2)[0] == 63
    ]
    second = [
        command(data)
        for data in packets(joiner, 30)
        if struct.unpack_from("<H", data, 2)[0] == 63
    ]
    if len(sent) != 24 or len(first) != 24 or len(second) != 24:
        raise RuntimeError("missing command transport/replay records")
    payloads = [item.payload for item in first]
    if payloads != [item.payload for item in second] or payloads != [
        data[1:-1] for data in sent
    ]:
        raise RuntimeError("command bytes/order differ across production endpoints")
    frames = [item.frame for item in first]
    if frames != sorted(set(frames)) or frames != [item.frame for item in second]:
        raise RuntimeError("quota of one, replay frame or command ordering differs")
    if any(item.callback == 0 or not item.own for item in first) or any(
        item.callback != 0 or item.own for item in second
    ):
        raise RuntimeError("callback/my-command recipient differs")
    # The joiner's first frame follows MAP_OK, after the held map's queued commands replay.
    replay_frame = struct.unpack_from("<I", packets(joiner, 26)[0], 1)[0]
    replayed = sum(item.frame <= replay_frame for item in second)
    if replayed < 8:
        raise RuntimeError("missing commands accumulated while the joiner held its map")
    welcomes = [struct.unpack_from("<I", data, 1)[0] for data in packets(issuer, 16)]
    if len(welcomes) != 3 or len(set(welcomes)) != 3:
        raise RuntimeError("reconnect did not allocate a fresh client identity")
    if len(packets(server, 40)) < 4 or rejected != bytes((4, 0, 3, 7)):
        raise RuntimeError("quit or invalid-admission reason differs")
    check_reconnect_seen(joiner, welcomes)
    saves = [peer.folder / "save/stop.sav" for peer in peers]
    unpack(saves[0])
    stats: core.Stats = core.empty_stats()
    for save in saves[1:]:
        if core.compare_saves(saves[0], save, stats=stats):
            raise RuntimeError("controlled-tick client/server semantic worlds differ")
    check_construction(source, saves[0], sites)
    initial, final = core.rows(source, "DATE")[0], core.rows(saves[0], "DATE")[0]
    if final["tick_counter"] != initial["tick_counter"] + STOP_TICK or any(
        final[f"random_state[{i}]"] == initial[f"random_state[{i}]"] for i in (0, 1)
    ):
        raise RuntimeError("missing controlled simulation/RNG progress")
    check_threaded_saves(peers)
    return {
        "banned": [],
        "command_payloads": [data.hex() for data in payloads],
        "callbacks": check_callbacks(server, builders, sites),
        "game_info": [],
        "left": {"keys": [], "packets": {}, "server": []},
        "live": {"commands": [], "seeds": []},
        "map": network_map.observe(server, (issuer, 3), (joiner, 3)),
        "replayed": replayed,
        "refused": refused_lines(issuer),
        "rejected": rejected.hex(),
        "rng": [final[f"random_state[{i}]"] for i in (0, 1)],
        "said": {},
    }


def invalid_admission(server: Peer, host: str, port: int) -> bytes:
    """The server's answer to a client whose first packet is
    PACKET_CLIENT_COMMAND (29) before it has joined: the original's
    Receive_CLIENT_COMMAND admission guard sends an error. Connection, send and
    every receive share one step deadline."""
    deadline = time.monotonic() + server.step

    def remaining() -> float:
        left = deadline - time.monotonic()
        if left <= 0:
            raise StepExpired(
                f"invalid admission: no full answer within {server.step} s; "
                f"server's last line: {server.last()}"
            )
        return left

    try:
        with socket.create_connection((host, port), timeout=remaining()) as invalid:
            invalid.settimeout(remaining())
            invalid.sendall(bytes((3, 0, 29)))

            def read(count: int) -> bytes:
                data = b""
                while len(data) < count:
                    invalid.settimeout(remaining())
                    chunk = invalid.recv(count - len(data))
                    if not chunk:
                        break
                    data += chunk
                return data

            header = read(2)
            if len(header) != 2:
                raise RuntimeError("missing invalid-admission response header")
            size = struct.unpack("<H", header)[0]
            if size != 4:
                raise RuntimeError("invalid-admission response size differs")
            return header + read(size - 2)
    except TimeoutError:
        raise StepExpired(
            f"invalid admission: no full answer within {server.step} s; "
            f"server's last line: {server.last()}"
        ) from None


def closed_services() -> tuple[socket.socket, dict[str, str]]:
    """A port that refuses while the socket is held, and the variables that send every
    public service there."""
    closed = socket.socket()
    closed.bind(("127.0.0.1", 0))
    address = f"127.0.0.1:{closed.getsockname()[1]}"
    return closed, {
        "OTTD_COORDINATOR_CS": address,
        "OTTD_STUN_CS": address,
        "OTTD_CONTENT_SERVER_CS": address,
        "OTTD_CONTENT_MIRROR_URI": f"http://{address}/mirror",
        "OTTD_SURVEY_URI": f"http://{address}/survey",
    }


def game_info(host: str, port: int, source: str = "") -> bytes:
    """The server's answer to PACKET_CLIENT_GAME_INFO (7), which needs no join, to a peer
    whose address is `source`, or any."""
    with socket.create_connection(
        (host, port), timeout=patient(STEP_LIMIT), source_address=(source, 0)
    ) as query:
        query.sendall(bytes((3, 0, 7)))
        data = b""
        while len(data) < 2 or len(data) < struct.unpack_from("<H", data)[0]:
            chunk = query.recv(65536)
            if not chunk:
                raise RuntimeError(f"game info: closed after {data.hex()}")
            data += chunk
    if data[2] != 6:
        raise RuntimeError(f"game info: answered with packet {data[2]}")
    return data


def discover(host: str, port: int) -> bytes:
    """The server's answer to PACKET_UDP_CLIENT_FIND_SERVER on its own port."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as peer:
        peer.settimeout(patient(STEP_LIMIT))
        # A client's own type first, which a server does not answer.
        peer.sendto(bytes((3, 0, 1)), (host, port))
        peer.sendto(bytes((3, 0, 0)), (host, port))
        data, sender = peer.recvfrom(2048)
    if sender != (host, port) or data != bytes((3, 0, 1)):
        raise RuntimeError(f"discovery: {data.hex()} from {sender}")
    return data


def observe_discovery(server: Peer, host: str, port: int) -> list[str]:
    """What a peer learns of the server without joining it."""
    found = [game_info(host, port).hex(), discover(host, port).hex()]
    # The peer of the game info has left.
    server.dismiss("closed connection")
    return found


def check_discovery(server: Peer, found: list[str]) -> list[str]:
    """The answers before and after the clients joined, which the info counts."""
    server.wait("[udp] Received packet type 1 on wrong port", 2)
    if found[0] == found[2]:
        raise RuntimeError("the joined clients left the game info unchanged")
    return found


def enter(server: Peer, command: str) -> None:
    """Type a command at the console of the dedicated server."""
    assert server.process.stdin is not None
    server.process.stdin.write(command + "\n")
    server.process.stdin.flush()


def observe_ban(server: Peer, host: str, port: int) -> list[str]:
    """The listener refuses a banned address, and serves it again once it is not banned: the
    bytes it sends, and what the server says of it."""
    with server.condition:
        start = len(server.lines)
    enter(server, f"ban {BANNED}")
    server.wait("address added to banlist")
    with socket.create_connection(
        (host, port), timeout=patient(STEP_LIMIT), source_address=(BANNED, 0)
    ) as banned:
        refusal = b""
        while chunk := banned.recv(16):
            refusal += chunk
    if refusal != bytes((3, 0, 1)):
        raise RuntimeError(f"a banned address: answered with {refusal.hex()}")
    server.wait("Banned ip tried to join")
    enter(server, "banlist")
    server.wait(f"  1) {BANNED}")
    enter(server, f"unban {BANNED}")
    server.wait(f"Unbanned {BANNED}.")
    answers = [refusal.hex(), game_info(host, port, BANNED).hex()]
    server.dismiss("closed connection")
    with server.condition:
        said = [
            found for line in server.lines[start:] if (found := BAN_LINE.match(line))
        ]
    return answers + [
        f"{line['level']} " + re.sub(r"on frame \d+", "on frame <n>", line["text"])
        for line in said
    ]


def finish_server(server: Peer) -> None:
    """Let the server see every client quit, and then exit. It logs no quit of the one that
    left during its download, the issuer ended with an error, and the joiner was banned."""
    server.wait("Receive_CLIENT_QUIT()", 3)
    enter(server, "exit")
    if server.exited("its exit command") != 0:
        raise RuntimeError("server exit failed")
    if not server.joined():
        raise StepExpired(
            f"server: its log stayed open {server.step} s after exit; "
            f"last line: {server.last()}"
        )


def free_port(host: str) -> int:
    """A port of the host that nothing listens on."""
    with socket.socket() as probe:
        probe.bind((host, 0))
        return probe.getsockname()[1]


def session(
    binaries: dict[str, Path],
    source: Path,
    folder: Path,
    server_role: str,
    timeout: int,
    env: dict[str, str],
) -> tuple[Path, Summary]:
    peers: list[Peer] = []
    host = "127.0.0.2"  # Host HTTP/TLS probes use 127.0.0.1 (#629).
    port = free_port(host)
    client_role = "candidate" if server_role == "reference" else "reference"
    try:
        with core.game_slot():
            launch = partial(
                start, source=source, host=host, port=port, timeout=timeout, env=env
            )
            server = launch(binaries[server_role], folder / "server", mode="server")
            peers.append(server)
            server.wait("NET574 ready server")
            server.wait("NET574 allowed")
            found, banned = (
                observe_discovery(server, host, port),
                observe_ban(server, host, port),
            )
            issuer = launch(binaries[client_role], folder / "issuer", mode="issuer")
            peers.append(issuer)
            issuer.wait("NET574 ready issuer", failure=JOIN_FAILURE)
            server.wait("status = ACTIVE", failure=JOIN_FAILURE)
            joiner = launch(binaries[client_role], folder / "joiner", mode="hold")
            peers.append(joiner)
            # Decrypted SERVER_MAP_DONE, before its handler runs.
            joiner.wait_packet(23, failure=JOIN_FAILURE)
            issuer.trigger("issue")
            issuer.wait("NET574 callback ", 8)
            joiner.release()
            issuer.wait("NET574 callback ", 24)
            paused, *others = sites = construction(source)
            build(issuer, joiner, paused)
            server.wait("status = ACTIVE", 2, JOIN_FAILURE)
            found += observe_discovery(server, host, port)
            rejected = invalid_admission(server, host, port)
            reconnect(server, issuer, joiner)
            issuer.wait("NET574 ready issuer", 2, SEND_ERROR)
            server.wait("status = ACTIVE", 3, SEND_ERROR, allowed=INVALID_ADMISSION)
            network_map.leave(
                peers,
                lambda: launch(binaries[client_role], folder / "leaver", mode="leaver"),
            )
            talk = network_talk.Talk(server, issuer, joiner)
            talk.before()
            builders, live = run_live(server, (issuer, joiner), others)
            talk.after()
            left = network_leave.leave(
                talk,
                peers,
                lambda: launch(binaries[client_role], folder / "guest", mode="leaver"),
            )
            lose_sync(peers, issuer)
            joiner.finish()
            finish_server(server)
            summary = observe(peers, rejected, source, builders, sites)
            summary |= {
                "banned": banned,
                "game_info": check_discovery(server, found),
                "left": left,
                "live": live,
                "said": talk.said,
            }
    except Exception as error:
        raise failure(error, peers) from error
    except BaseException:
        clean_up(peers)
        raise
    if problems := clean_up(peers):
        raise StepExpired("cleanup: " + "; ".join(problems))
    return server.folder / "save/stop.sav", summary


def failure(error: Exception, peers: list[Peer]) -> Exception:
    """The session's error, with any cleanup problem in its message."""
    if problems := clean_up(peers):
        return RuntimeError(f"{error}; cleanup: " + "; ".join(problems))
    return error


def clean_up(peers: list[Peer]) -> list[str]:
    """Kill what is left; a cleanup wait that expires is reported, not repeated."""
    problems = []
    for peer in peers:
        if peer.process.poll() is None:
            peer.process.kill()
        try:
            peer.process.wait(timeout=peer.step)
        except subprocess.TimeoutExpired:
            problems.append(
                f"{peer.folder.name}: still running {peer.step} s after kill; "
                f"last line: {peer.last()}"
            )
        if peer.process.stdin is not None:
            try:
                peer.process.stdin.close()
            except OSError:
                pass
        if not peer.joined():
            problems.append(
                f"{peer.folder.name}: log still open {peer.step} s after kill; "
                f"last line: {peer.last()}"
            )
    return problems


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("network_protocol"):
        return scenario
    folder = job.out / NAME / "input"
    normalized, _ = core.normalize(Path(scenario["save"]), folder / "source")
    # A client builds before the pause ends, and the company must be able to pay for it all.
    source = folder / "source/paused-building.sav"
    core.patch(
        normalized,
        source,
        {
            "PATS": {0: {"construction.command_pause_level": 3}},
            "PLYR": {0: {"money": 1_000_000}},
        },
    )
    executables = job.prepared_console("network_protocol", adapter, folder)
    saves: dict[str, Path] = {}
    summaries: dict[str, Summary] = {}
    closed, services = closed_services()
    with closed:
        for role in core.ROLES:
            saves[role], summaries[role] = session(
                executables,
                source,
                folder / role,
                role,
                job.timeout,
                job.env | services,
            )
    for key in (
        "banned",
        "command_payloads",
        "callbacks",
        "game_info",
        "left",
        "live",
        "map",
        "refused",
        "rejected",
        "rng",
    ):
        if summaries["reference"][key] != summaries["candidate"][key]:
            raise RuntimeError(f"mixed server-role {key} differs")
    network_talk.compare(summaries["reference"]["said"], summaries["candidate"]["said"])
    if core.compare_pair(saves):
        raise RuntimeError("mixed server-role semantic worlds differ")
    result["network_protocol"] = summaries
    (folder / "observations.json").write_text(json.dumps(summaries, indent=2) + "\n")
    # The actual binaries record their own revisions again on the subsequent reload.
    for role, save in saves.items():
        saves[role], _ = core.normalize(save, folder / role / "reload-input")
    return {
        **scenario,
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
    }
