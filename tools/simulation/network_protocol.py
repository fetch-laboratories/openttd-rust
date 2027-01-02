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
from pathlib import Path
from typing import TypedDict, cast

from . import (
    core,
    multiplayer,
    network_leave,
    network_map,
    network_talk,
    preload,
    savegame,
)
from .configuration import under_memcheck
from .network_proxy import (
    PacketEntry,
    PacketLog,
    PeerProxy,
    ProxySet,
    ProxyTarget,
)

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
# compared their states in a frame of an earlier one. Five frames between holds flushes four
# complete frames (`H+1..H+4`), fitting both attempt 1 (`H+1` + probe `H+2`) and a full
# split-read retry (`H+3` + probe `H+4`) inside the flushed window.
SECOND_HOLD = 5
# The least number of live frames from the last command's on that each client compares.
SYNC_CHECKS = 5
CMD_TERRAFORM, CMD_ROAD_DEPOT, CMD_RENAME = 10, 27, 63
CMD_PLACE_SIGN, CMD_CLONE_VEHICLE = 67, 119
SLOPE_N = 8
CALLBACK_CONSTRUCTION_OTHER = 14
# 2000-12-31, with `74 - (STOP_TICK + 1) = 53` date_fract so `on-next-calendar-month`
# fires `scripts/stop.scr` on tick 21 before `timer_game_tick::elapsed(1)` (`initial + 20`).
STOP_DATE = 730850
STOP_DATE_FRACT = 74 - (STOP_TICK + 1)
STOP_DONE_LOG = "stop-done.txt"
ADMIN_PASSWORD = "stats574"
REVISION = re.compile(r"Network revision name: (.*)$")
VERSION_NUMBER = re.compile(r"^version_number\s*=\s*([0-9A-Fa-f]+)\s*$", re.M)
SYNCED_LINE = re.compile(r"^NET574 synced (\d+)$")
RECV_SYNC_LINE = re.compile(r"Client::Receive_SERVER_SYNC\(\): sync_frame=(\d+),")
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
    company_stats: list[str]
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
    proxy: PeerProxy | None = None
    packet_log: PacketLog | None = None
    is_server: bool = False
    sdl_cmd_file: Path | None = None
    admin_port: int = 0
    action_seq: int = 0
    reader: threading.Thread = field(init=False)

    def _notify_packet(self) -> None:
        with self.condition:
            self.condition.notify_all()

    def attach_packet_log(self, log: PacketLog) -> None:
        """Bind a proxy `PacketLog` so `wait_packet` wakes on arriving packets."""
        self.packet_log = log
        log.add_listener(self._notify_packet)

    def attach_proxy(self, proxy: PeerProxy) -> None:
        """Bind a client `PeerProxy` and observe its server-to-client packets."""
        self.proxy = proxy
        self.attach_packet_log(proxy.s2c)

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

    def packet_cursor(self) -> int:
        """Current entry count of the peer's packet log, for slicing later packets."""
        if self.packet_log is None:
            return 0
        return self.packet_log.length()

    def wait_packet_match(
        self,
        what: str,
        predicate: Callable[[PacketEntry], bool],
        count: int = 1,
        failure: re.Pattern[str] | None = None,
        after: int = 0,
    ) -> int:
        """Wait for the `count`th proxy-recorded packet matching `predicate` from `after` on."""
        if self.packet_log is None:
            raise RuntimeError(f"{self.folder.name}: no packet log attached")
        log = self.packet_log
        position = self.checked
        waited = self.step if self.wait_limit is None else self.wait_limit
        deadline = time.monotonic() + waited
        with self.condition:
            while True:
                while position < len(self.received):
                    line = self.received[position]
                    if failure is not None and failure.search(line):
                        self.reveal(position + 1)
                        raise RuntimeError(f"{self.folder.name}: {line} before {what}")
                    position += 1
                found = 0
                for index, entry in enumerate(log.snapshot(after), after):
                    if predicate(entry):
                        found += 1
                        if found >= count:
                            return index
                left = deadline - time.monotonic()
                if self.ended or left <= 0:
                    break
                self.condition.wait(left)
            self.reveal(len(self.received))
            why = "the process ended" if self.ended else f"{waited} s passed"
        raise StepExpired(
            f"{self.folder.name}: missing {what} ({why}); last line: {self.last()}"
        )

    def wait_packet(
        self,
        kind: int,
        count: int = 1,
        failure: re.Pattern[str] | None = None,
        after: int = 0,
    ) -> int:
        """Wait for the `count`th proxy-recorded packet of `kind` from `after` on."""
        return self.wait_packet_match(
            f"packet {kind} of {count}",
            lambda entry: entry.kind == kind,
            count=count,
            failure=failure,
            after=after,
        )

    def count(self, marker: str) -> int:
        """How many lines received so far hold `marker`: the baseline of a step's wait, read
        just before the action that it waits for, and nothing to check."""
        refuse_packet_marker(marker)
        with self.condition:
            return sum(marker in line for line in self.received)

    def count_packets(self, kind: int, start: int = 0) -> int:
        """How many proxy-recorded packets of `kind` arrived from `start` on."""
        if self.packet_log is None:
            raise RuntimeError(f"{self.folder.name}: no packet log attached")
        return self.packet_log.count(kind, start)

    def dismiss(self, marker: str) -> None:
        """Wait for a line the scenario itself provoked, and count none up to it as a failure."""
        self.checked = self.wait(marker, after=self.checked) + 1

    def last(self) -> str:
        """The peer's last received line, for a diagnostic."""
        with self.condition:
            return self.received[-1] if self.received else "(none)"

    def trigger(self, action: str) -> int:
        """Deliver a console command, password, or exit to the peer and return its sequence."""
        self.action_seq += 1
        seq = self.action_seq
        if self.is_server:
            scripts = self.folder / "scripts"
            scripts.mkdir(exist_ok=True)
            (scripts / f"act_{seq}.scr").write_text(
                f'{action}\necho "NET574 action {seq}"\n'
            )
            enter(self, f"exec scripts/act_{seq}.scr")
            return seq
        target = self.sdl_cmd_file or (self.folder / "sdl-cmd.txt")
        pending = target.with_suffix(".tmp")
        if action == "exit":
            line = f"{seq} exit\n"
        elif action.startswith("password "):
            line = f"{seq} {action}\n"
        else:
            line = f"{seq} console {action}\n"
        pending.write_text(line)
        pending.replace(target)
        return seq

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
        """Release the held map (through `PeerProxy`), held save `"save-n"`, or held tick
        `"tick-n"` (through its FIFO), bounded by `self.step`."""
        if held == "map" and self.proxy is not None:
            try:
                self.proxy.release_map_done(lambda: self.ended, self.step)
            except TimeoutError as error:
                raise StepExpired(f"{error}; last line: {self.last()}") from None
            return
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


def _distinct_port(host: str, taken: int) -> int:
    while (candidate := free_port(host)) == taken:
        pass
    return candidate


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
    is_server = mode == "server"
    admin_port = _distinct_port(host, port) if is_server else 0
    network_settings: dict[str, str] = {
        "server_game_type": "local",
        "server_port": str(port),
        # The held joiner takes the issuer's name, which the server makes unique.
        "client_name": "Protocol574" + ("issuer" if mode == "hold" else mode),
        "participate_survey": "no",
        "max_commands_in_queue": "128",
        # A client whose map the scenario holds must not time out.
        "max_download_time": "32000",
        "client_secret_key": multiplayer.AUTH_SECRET,
        **patience(),
    }
    if is_server:
        network_settings |= {
            "commands_per_frame": "1",
            "commands_per_frame_server": "1",
            "server_admin_port": str(admin_port),
            "admin_password": ADMIN_PASSWORD,
            "allow_insecure_admin_login": "true",
        }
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
                    "misc": {"savegame_format": "zlib" if is_server else "none"},
                    "network": network_settings,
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
        (
            "saveconfig\n"
            "setting network.frame_freq 0\n"
            f"authorized_key add company:1 {multiplayer.AUTH_PUBLIC}\n"
            'echo "NET574 ready server"\n'
        )
        if is_server
        else ""
    )
    (scripts / "on_client.scr").write_text("")
    refused = [f"script {folder / REFUSED_LOG}", *SERVER_ONLY, "script"]
    (scripts / "refused.scr").write_text("\n".join(refused) + "\n")
    (scripts / "live.scr").write_text("\n".join(LIVE) + "\n")
    (scripts / "stop.scr").write_text(
        'save stop\necho "NET574 saved"\n'
        if is_server
        else f"save stop\nscript {folder / STOP_DONE_LOG}\necho done\nscript\n"
    )
    if is_server:
        for held in (1, 2):
            os.mkfifo(folder / f"tick-{held}-release")
        for held in range(1, network_map.HELD_SAVES + 1):
            os.mkfifo(folder / f"save-{held}-release")
    arguments = (
        ["-D", "-g", str(source)]
        if is_server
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
    sdl_cmd_file = None if is_server else folder / "sdl-cmd.txt"
    peer_env = (
        {
            "OPENTTD_NET_HOLD_SAVE_DIR": str(folder),
            "OPENTTD_NET_HOLD_TICKS_DIR": str(folder),
        }
        if is_server
        else {
            "OPENTTD_NET_SDL_CMD_FILE": str(sdl_cmd_file),
            "OPENTTD_NET_CLIENT_SYNC_LOG": "1",
        }
    )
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
        }
        | peer_env,
    )
    return Peer(
        process,
        folder,
        timeout,
        is_server=is_server,
        sdl_cmd_file=sdl_cmd_file,
        admin_port=admin_port,
    )


def packets(peer: Peer, kind: int) -> list[bytes]:
    if peer.packet_log is None:
        raise RuntimeError(f"{peer.folder.name}: no packet log attached")
    return peer.packet_log.packets(kind)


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


def reconnect(server: Peer, issuer: Peer, joiner: Peer, host: str) -> None:
    """Let a joined client try what only a server may run, and then join anew."""
    network_talk.Talk(server, issuer, joiner, host).settle_join()
    seq = issuer.trigger(REFUSED)
    issuer.wait(f"NET574 action {seq}", failure=JOIN_FAILURE)
    seq = issuer.trigger("reconnect 1")
    issuer.wait(f"NET574 action {seq}", failure=SEND_ERROR)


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
    side: int

    def commands(self) -> list[tuple[int, bytes, int]]:
        """The `(cmd, args, callback)` packets that build every clear place."""
        out: list[tuple[int, bytes, int]] = []
        for tile in self.places:
            out.append(
                (CMD_CLONE_VEHICLE, struct.pack("<IIB", self.depot, self.vehicle, 1), 0)
            )
            out.append(
                (
                    CMD_PLACE_SIGN,
                    struct.pack("<I", tile) + self.sign.encode() + b"\0",
                    0,
                )
            )
            out.append(
                (
                    CMD_TERRAFORM,
                    struct.pack("<IBB", tile + 3 + 3 * self.side, SLOPE_N, 1),
                    0,
                )
            )
            out.append(
                (
                    CMD_ROAD_DEPOT,
                    struct.pack("<IBB", tile, 0, 0),
                    CALLBACK_CONSTRUCTION_OTHER,
                )
            )
        return out


def inject_renames(issuer: Peer) -> None:
    """Send 24 president-rename commands over `issuer`'s encrypted upstream leg."""
    assert issuer.proxy is not None
    for index in range(24):
        issuer.proxy.inject_client_command(
            0,
            CMD_RENAME,
            f"Protocol574_{index}\0".encode(),
            CALLBACK_CONSTRUCTION_OTHER,
        )


def inject_site(peer: Peer, site: Site) -> None:
    """Send every command of `site` over `peer`'s encrypted upstream leg."""
    assert peer.proxy is not None
    for cmd, args, callback in site.commands():
        peer.proxy.inject_client_command(0, cmd, args, callback)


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
    side = int(len(types) ** 0.5)
    paused = clear_places(chunks, range(-1, 6), 1, [])
    live = clear_places(chunks, range(5), 2 * LIVE_PLACES, paused)
    return [
        Site("Protocol574", bus, depot, paused, side),
        Site("First574", bus, depot, live[:LIVE_PLACES], side),
        Site("Second574", bus, depot, live[LIVE_PLACES:], side),
    ]


def _is_command(entry: PacketEntry, cmd: int) -> bool:
    return (
        entry.kind == 30
        and len(entry.data) >= 4
        and struct.unpack_from("<H", entry.data, 2)[0] == cmd
    )


def build(issuer: Peer, joiner: Peer, site: Site) -> None:
    """With the joiner in the game, the client builds and gets its last command's result."""
    joiner.wait("Client::status = ACTIVE", failure=JOIN_FAILURE)
    cursors = [peer.packet_cursor() for peer in (issuer, joiner)]
    inject_site(issuer, site)
    for peer, start_cursor in zip((issuer, joiner), cursors, strict=True):
        peer.wait_packet_match(
            "paused depot command",
            lambda entry: _is_command(entry, CMD_ROAD_DEPOT),
            after=start_cursor,
            failure=JOIN_FAILURE,
        )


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
) -> tuple[tuple[Peer, Peer], dict[int, int]]:
    """Both clients build at once in the running game. The server waits inside a tick until the
    commands of both are in its sockets, so it runs them in the same ticks each time, and once
    more until both have compared their states between the commands."""
    server.wait("NET574 held")
    held = held_frame(server)
    builders = in_server_order(server, clients)
    live_starts = {
        identity(peer): peer.proxy.c2s.length()
        for peer in builders
        if peer.proxy is not None
    }
    for peer, site in zip(builders, sites, strict=True):
        inject_site(peer, site)
    # Pre-arm STEP_ONE on BOTH clients BEFORE releasing tick-1 so no live frame in
    # `held + 1 .. held + SECOND_HOLD - 1` can slip past un-gated.
    first = held + 1
    for peer in clients:
        assert peer.proxy is not None
        peer.proxy.arm_sync_gate(first)
    server.release("tick-1")
    server.wait("NET574 held", 2)
    for peer in clients:
        await_sync(peer, range(first, first + SECOND_HOLD - 1), 1)
    server.release("tick-2")
    return builders, live_starts


def held_frame(server: Peer) -> int:
    """The frame in which the server first waited."""
    return next(
        int(line.split()[2]) for line in server.lines if line.startswith("NET574 held ")
    )


def sync_error(peer: Peer) -> str | None:
    with peer.condition:
        return next((line for line in peer.lines if SYNC_ERROR.search(line)), None)


def await_sync(client: Peer, frames: range, count: int) -> None:
    """Step `client` through `count` gated sync comparisons inside `frames`, confirming each
    by releasing `FRAME(F+1)` followed by a tagged no-op `SERVER_MOVE` sentinel on the same
    stream and waiting for confirmation at the next game-thread `select()` so neither coalesced
    overwrites nor split reads can be mistaken for a completed comparison."""
    assert client.proxy is not None
    proxy = client.proxy
    if not proxy.is_sync_armed():
        proxy.arm_sync_gate(frames.start)
    counted = 0
    last_gated: int | None = None
    try:
        while counted < count:
            try:
                frame = proxy.wait_gated_frame(last_gated, client.step)
            except TimeoutError as error:
                raise StepExpired(f"{error}; last line: {client.last()}") from None
            last_gated = frame
            client.wait(f"NET574 synced {frame}", failure=SYNC_ERROR)
            proxy.release_probe_frame()
            client.wait(f"NET574 confirmed {frame}", failure=SYNC_ERROR)
            missed = any(
                f"Missed frame for sync-test: {frame} /" in line
                for line in client.lines
            )
            if not missed and frame in frames:
                counted += 1
            if counted >= count:
                break
            if frame + 3 >= frames.stop:
                raise RuntimeError(
                    f"{client.folder.name}: only {counted} of {count} sync checks in {frames}"
                )
            proxy.advance_sync_gate(frame + 2)
    finally:
        proxy.set_sync_pass()
    if error := sync_error(client):
        raise RuntimeError(f"{client.folder.name}: {error}")


def lose_sync(peers: list[Peer], client: Peer) -> None:
    """Corrupt one `PACKET_SERVER_SYNC` seed and hold all subsequent `s2c` packets so the
    client must detect the mismatch, report `CLIENT_ERROR(DESYNC)`, and perform no further
    sync comparisons up to exit (#1685)."""
    for peer in peers:
        if error := sync_error(peer):
            raise RuntimeError(f"{peer.folder.name}: {error}")
    assert client.proxy is not None
    proxy = client.proxy
    proxy.arm_corrupt_sync()
    last_corrupted: int | None = None
    corrupted = 0
    for _ in range(3):
        try:
            corrupted = proxy.wait_corrupted_frame(last_corrupted, client.step)
        except TimeoutError as error:
            raise StepExpired(f"{error}; last line: {client.last()}") from None
        last_corrupted = corrupted
        marker = f"NET574 synced {corrupted}"
        index = client.wait_until(
            f"sync error on frame {corrupted}",
            lambda line, m=marker: "Sync error detected" in line or line == m,
        )
        if "Sync error detected" in client.lines[index]:
            break
        proxy.release_probe_frame()
        client.wait(f"NET574 confirmed {corrupted}")
        if not any(
            f"Missed frame for sync-test: {corrupted} /" in line
            for line in client.lines
        ):
            raise RuntimeError(
                f"{client.folder.name}: ignored corrupted sync seed on frame {corrupted}"
            )
        proxy.advance_sync_gate(corrupted + 2)
    else:
        raise RuntimeError(
            f"{client.folder.name}: repeated split reads prevented sync error detection"
        )
    peers[0].wait("Receive_CLIENT_ERROR(): errorno=1")
    client.finish()
    # The whole log up to exit: zero sync completions at/after `corrupted` and zero later syncs (#1685).
    after_synced = [
        int(match[1])
        for line in client.lines
        if (match := SYNCED_LINE.match(line)) and int(match[1]) >= corrupted
    ]
    after_recv = [
        int(match[1])
        for line in client.lines
        if (match := RECV_SYNC_LINE.search(line)) and int(match[1]) > corrupted
    ]
    if after_synced or after_recv:
        raise RuntimeError(
            f"{client.folder.name}: sync activity after frame {corrupted}: "
            f"synced={after_synced}, received={after_recv}"
        )


def await_stop_save(peer: Peer) -> None:
    """Wait until `scripts/stop.scr` has written and closed `save/stop.sav`."""
    if peer.is_server:
        peer.wait("NET574 saved", failure=SYNC_ERROR)
        return
    done_file = peer.folder / STOP_DONE_LOG
    deadline = time.monotonic() + peer.step
    while True:
        with peer.condition:
            bad = next(
                (line for line in peer.received if SYNC_ERROR.search(line)), None
            )
            ended = peer.ended
        if bad:
            raise RuntimeError(f"{peer.folder.name}: {bad}")
        if done_file.is_file() and "Console log file closed." in done_file.read_text(
            errors="replace"
        ):
            return
        if ended or time.monotonic() >= deadline:
            why = "the process ended" if ended else f"{peer.step} s passed"
            raise StepExpired(
                f"{peer.folder.name}: missing stop save marker ({why}); last line: {peer.last()}"
            )
        time.sleep(0.05)


def run_live(
    server: Peer, clients: tuple[Peer, Peer], sites: list[Site]
) -> tuple[tuple[Peer, Peer], Live]:
    """End the pause, let both clients build, and wait until every peer has saved its world and
    each client has compared its state."""
    for peer in (server, *clients):
        seq = peer.trigger("schedule on-next-calendar-month scripts/stop.scr")
        peer.wait(f"NET574 action {seq}", failure=SYNC_ERROR)
    (server.folder / "hold-ticks").touch()
    enter(server, "exec scripts/live.scr")
    builders, live_starts = build_live(server, clients, sites)
    # A client that finds a difference says so before the server hears of it.
    for peer in (*clients, server):
        await_stop_save(peer)
    live = observe_live(server, builders, live_starts)
    last = held_frame(server) + LIVE_COMMANDS
    for peer in clients:
        await_sync(peer, range(last, 1 << 32), SYNC_CHECKS)
    return builders, live


def observe_live(
    server: Peer, builders: tuple[Peer, Peer], live_starts: dict[int, int]
) -> Live:
    """The server runs one command of each client in each frame after the held one, and tells
    both clients the same; only its sender gets a command as its own, with its callback."""
    held = held_frame(server)
    sent: dict[int, list[bytes]] = {}
    for peer in builders:
        assert peer.proxy is not None
        peer_id = identity(peer)
        sent[peer_id] = peer.proxy.c2s.packets(29, live_starts[peer_id])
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


def check_callbacks(builders: tuple[Peer, Peer], sites: list[Site]) -> int:
    """Each client received `(callback == 14, own == True)` for its own rename and depot
    commands and `(callback == 0, own == False)` for the other client's commands."""
    paused, *live = sites
    count = 0
    for peer in builders:
        is_issuer = peer.folder.name == "issuer"
        places = (paused.places if is_issuer else []) + live[
            builders.index(peer)
        ].places
        expected = [(CMD_RENAME, 0)] * (24 if is_issuer else 0) + [
            (CMD_ROAD_DEPOT, place) for place in places
        ]
        found: list[tuple[int, int]] = []
        for data in packets(peer, 30):
            item = command(data)
            cmd = struct.unpack_from("<H", item.payload, 1)[0]
            if item.callback != 0:
                if item.callback != CALLBACK_CONSTRUCTION_OTHER or not item.own:
                    raise RuntimeError(
                        f"{peer.folder.name}: unexpected callback {item}"
                    )
                tile = (
                    struct.unpack_from("<I", item.payload, 7)[0]
                    if cmd == CMD_ROAD_DEPOT
                    else 0
                )
                found.append((cmd, tile))
            elif cmd in (CMD_RENAME, CMD_ROAD_DEPOT) and item.own:
                raise RuntimeError(f"{peer.folder.name}: missing callback on own {cmd}")
        if found != expected:
            raise RuntimeError(
                f"{peer.folder.name}: callback envelopes {found} != {expected}"
            )
        count += len(found)
    return count


def compare_mixed_saves(
    server_save: Path, client_save: Path, *, load_tick: int
) -> None:
    """Compare server and mixed-build client `stop.sav`: identical except for the client's
    single `GLOG[1]` `GLAT_LOAD` / `GLCT_REVISION` row recording its own revision."""
    diffs = core.compare_saves(server_save, client_save, stats=core.empty_stats())
    if len(diffs) != 1:
        raise RuntimeError(
            f"controlled-tick client/server semantic worlds differ: {diffs[:5]}"
        )
    diff = diffs[0]
    if (
        diff["chunk"] != "GLOG"
        or diff["element"] != "1"
        or diff["field"] != "element"
        or diff["reference"] != repr("absent")
        or diff["candidate"] != repr("present")
    ):
        raise RuntimeError(
            f"controlled-tick client/server semantic worlds differ: {diff}"
        )
    glog = core.read_save(client_save)["GLOG"]
    rows = {
        index: cast(dict[str, object], savegame.decode_element(glog, body))
        for index, body in glog["elements"]
    }
    first, second = rows.get(0), rows.get(1)
    if (
        first is None
        or second is None
        or second.get("at") != 1
        or second.get("tick") != load_tick
        or second.get("action[0]/ct") != 1
        or "action[1]/ct" in second
        or second.get("action[0]/revision[0]/revision.slver")
        != first.get("action[0]/revision[0]/revision.slver")
    ):
        raise RuntimeError(f"unexpected mixed-build client GLOG[1]: {second}")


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
    initial, final = core.rows(source, "DATE")[0], core.rows(saves[0], "DATE")[0]
    for save in saves[1:]:
        compare_mixed_saves(saves[0], save, load_tick=initial["tick_counter"])
    if core.compare_saves(saves[1], saves[2], stats=core.empty_stats()):
        raise RuntimeError("controlled-tick client semantic worlds differ")
    check_construction(source, saves[0], sites)
    if final["tick_counter"] != initial["tick_counter"] + STOP_TICK or any(
        final[f"random_state[{i}]"] == initial[f"random_state[{i}]"] for i in (0, 1)
    ):
        raise RuntimeError("missing controlled simulation/RNG progress")
    check_threaded_saves(peers)
    return {
        "banned": [],
        "command_payloads": [data.hex() for data in payloads],
        "callbacks": check_callbacks(builders, sites),
        "company_stats": [],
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


def masked_game_info(host: str, port: int, source: str = "") -> str:
    """`PACKET_SERVER_GAME_INFO` with `server_revision` masked for mixed-build comparison."""
    from . import coordinator_protocol

    raw = game_info(host, port, source)
    return coordinator_protocol.mask_game_info_revision(raw[2:], 1)


def observe_discovery(server: Peer, host: str, port: int) -> list[str]:
    """What a peer learns of the server without joining it."""
    found = [masked_game_info(host, port), discover(host, port).hex()]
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
    answers = [refusal.hex(), masked_game_info(host, port, BANNED)]
    server.dismiss("closed connection")
    with server.condition:
        said = [
            found for line in server.lines[start:] if (found := BAN_LINE.match(line))
        ]
    return answers + [
        f"{line['level']} " + re.sub(r"on frame \d+", "on frame <n>", line["text"])
        for line in said
    ]


def server_revision_info(server: Peer) -> tuple[str, int]:
    """Read `(server_revision, _openttd_newgrf_version)` announced by the server."""
    rev = next(
        (m[1] for line in server.lines if (m := REVISION.search(line))),
        None,
    )
    if rev is None:
        raise RuntimeError("server: missing Network revision name line")
    cfg = (server.folder / "openttd.cfg").read_text()
    match = VERSION_NUMBER.search(cfg)
    if match is None:
        raise RuntimeError("server: missing version_number in saved openttd.cfg")
    return rev, int(match[1], 16)


def await_authorized_key(server: Peer) -> None:
    """Wait until company 1's allow list holds the client's public key."""
    needle = f"  {multiplayer.AUTH_PUBLIC}"
    deadline = time.monotonic() + server.step
    while True:
        with server.condition:
            start = len(server.lines)
        seq = server.trigger("authorized_key list company:1")
        server.wait(f"NET574 action {seq}", after=start)
        with server.condition:
            if any(needle in line for line in server.lines[start:]):
                return
        if time.monotonic() >= deadline or server.ended:
            raise StepExpired(
                f"server: missing company 1 authorized key within {server.step} s"
            )
        time.sleep(0.05)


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


def _join_and_build_paused(
    server: Peer,
    launch_client: Callable[..., Peer],
    peers: list[Peer],
    source: Path,
) -> tuple[Peer, Peer, list[Site]]:
    """Join `issuer` and `joiner`, replay held renames, and build the paused site."""
    issuer = launch_client("issuer", "issuer")
    peers.append(issuer)
    issuer.wait("Client::status = ACTIVE", failure=JOIN_FAILURE)
    server.wait("status = ACTIVE", failure=JOIN_FAILURE)
    joiner = launch_client("joiner", "hold", hold_map_done=True)
    peers.append(joiner)
    # Decrypted SERVER_MAP_DONE, held by proxy before reaching joiner.
    joiner.wait_packet(23, failure=JOIN_FAILURE)
    renames_cursor = issuer.packet_cursor()
    inject_renames(issuer)
    issuer.wait_packet_match(
        "8 rename commands",
        lambda entry: _is_command(entry, CMD_RENAME),
        count=8,
        after=renames_cursor,
        failure=JOIN_FAILURE,
    )
    joiner.release()
    issuer.wait_packet_match(
        "24 rename commands",
        lambda entry: _is_command(entry, CMD_RENAME),
        count=24,
        after=renames_cursor,
        failure=JOIN_FAILURE,
    )
    sites = construction(source)
    build(issuer, joiner, sites[0])
    server.wait("status = ACTIVE", 2, JOIN_FAILURE)
    return issuer, joiner, sites


def session(
    binaries: dict[str, Path],
    source: Path,
    folder: Path,
    server_role: str,
    timeout: int,
    env: dict[str, str],
) -> tuple[Path, Summary]:
    peers: list[Peer] = []
    proxies: ProxySet | None = None
    host = "127.0.0.2"  # Host HTTP/TLS probes use 127.0.0.1 (#629).
    port = free_port(host)
    client_role = "candidate" if server_role == "reference" else "reference"
    try:
        with core.game_slot():
            server = start(
                binaries[server_role],
                folder / "server",
                source,
                host,
                port,
                "server",
                timeout,
                env,
            )
            peers.append(server)
            server.wait("NET574 ready server")
            await_authorized_key(server)
            proxies = ProxySet(
                ProxyTarget(
                    host,
                    port,
                    bytes.fromhex(multiplayer.AUTH_SECRET),
                    server_revision_info(server),
                )
            )
            server.attach_packet_log(proxies.server_log)

            def launch_client(
                name: str, mode: str, *, hold_map_done: bool = False
            ) -> Peer:
                assert proxies is not None
                proxy = proxies.add(name, hold_map_done=hold_map_done)
                peer = start(
                    binaries[client_role],
                    folder / name,
                    source,
                    proxy.host,
                    proxy.port,
                    mode,
                    timeout,
                    env,
                )
                peer.attach_proxy(proxy)
                return peer

            found, banned = (
                observe_discovery(server, host, port),
                observe_ban(server, host, port),
            )
            issuer, joiner, sites = _join_and_build_paused(
                server, launch_client, peers, source
            )
            found += observe_discovery(server, host, port)
            rejected = invalid_admission(server, host, port)
            reconnect(server, issuer, joiner, host)
            issuer.wait("Client::status = ACTIVE", 2, SEND_ERROR)
            server.wait("status = ACTIVE", 3, SEND_ERROR, allowed=INVALID_ADMISSION)
            network_map.leave(peers, lambda: launch_client("leaver", "leaver"))
            talk = network_talk.Talk(server, issuer, joiner, host)
            talk.before()
            builders, live = run_live(server, (issuer, joiner), sites[1:])
            talk.after()

            def set_password(password: bytes) -> None:
                assert proxies is not None
                proxies.server_password = password

            left = network_leave.leave(
                talk,
                peers,
                lambda: launch_client("guest", "leaver"),
                set_password=set_password,
            )
            lose_sync(peers, issuer)
            joiner.finish()
            finish_server(server)
            summary = observe(peers, rejected, source, builders, sites)
            summary |= {
                "banned": banned,
                "company_stats": talk.company_stats,
                "game_info": check_discovery(server, found),
                "left": left,
                "live": live,
                "said": talk.said,
            }
    except Exception as error:
        raise failure(error, peers, proxies) from error
    except BaseException:
        if proxies is not None:
            proxies.close(patient(STEP_LIMIT))
        clean_up(peers)
        raise
    problems = (
        proxies.close(patient(STEP_LIMIT)) if proxies is not None else []
    ) + clean_up(peers)
    if problems:
        raise StepExpired("cleanup: " + "; ".join(problems))
    return server.folder / "save/stop.sav", summary


def failure(
    error: Exception, peers: list[Peer], proxies: ProxySet | None = None
) -> Exception:
    """The session's error, with any cleanup problem in its message."""
    problems = (
        proxies.close(patient(STEP_LIMIT)) if proxies is not None else []
    ) + clean_up(peers)
    if problems:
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
    # A client builds before the pause ends, the calendar date lands on month-end at
    # `STOP_TICK`, the unclamped viewport matches across `-D` and `-vsdl`, and link-graph
    # jobs cannot fire a nondeterministic join pause at month-end (#1657).
    source = folder / "source/paused-building.sav"
    jobs = core.rows(core.read_save(normalized), "LGRJ")
    core.patch(
        normalized,
        source,
        {
            "DATE": {
                0: {
                    "date": STOP_DATE,
                    "economy_date": STOP_DATE,
                    "days_since_last_month": 30,
                    "date_fract": STOP_DATE_FRACT,
                    "economy_date_fract": STOP_DATE_FRACT,
                }
            },
            "VIEW": {0: {"x": 0, "y": 8192, "zoom": 0}},
            "LGRJ": {index: {"join_date": STOP_DATE + 4500} for index in jobs},
            "PATS": {
                0: {
                    "construction.command_pause_level": 3,
                    "linkgraph.recalc_time": 9000,
                }
            },
            "PLYR": {0: {"money": 1_000_000}},
        },
    )
    net_preload = preload.net_preload(job.out, job.env, is_sanitized=core.sanitized())
    saves: dict[str, Path] = {}
    summaries: dict[str, Summary] = {}
    closed, services = closed_services()
    run_env = (
        job.env
        | services
        | {
            "LD_PRELOAD": net_preload,
            "OPENTTD_NET_LOOPBACK": "1",
        }
    )
    with closed:
        for role in core.ROLES:
            saves[role], summaries[role] = session(
                job.binaries,
                source,
                folder / role,
                role,
                job.timeout,
                run_env,
            )
    for key in (
        "banned",
        "command_payloads",
        "callbacks",
        "company_stats",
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
