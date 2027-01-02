"""Loopback game-protocol test relay for deterministic local OpenTTD parity comparisons."""

import contextlib
import enum
import os
import socket
import struct
import threading
import time
from collections.abc import Callable
from dataclasses import dataclass, field

from . import crypto_peer

# PacketGameType values inspected or manipulated by the proxy.
CLIENT_JOIN = 2
AUTH_REQUEST = 10
AUTH_RESPONSE = 11
ENABLE_ENCRYPTION = 12
MAP_DATA = 22
MAP_DONE = 23
SERVER_FRAME = 26
SERVER_SYNC = 28
CLIENT_COMMAND = 29
SERVER_MOVE = 37

# Synthetic no-op `PACKET_SERVER_MOVE` client-ID base appended right after `FRAME(F+1)` on the
# wire (unrecorded in `s2c`) so `openttd-net-preload` only confirms `F` after `FRAME(F+1)` and
# the sentinel have been completely received and handled on the game thread.
SYNC_PROBE_CLIENT_BASE = 0x5740_0000
SYNC_PROBE_TAG_MASK = 0xFFFF
SYNC_PROBE_COMPANY = 255

# NetworkAuthenticationMethod values.
AUTH_KEY_EXCHANGE_ONLY = 0
AUTH_PAKE = 1
AUTH_AUTHORIZED_KEY = 2


class SyncMode(enum.Enum):
    """Pacing mode of a `PeerProxy`'s server-to-client relay."""

    PASS = "pass"
    STEP_ONE = "step_one"
    CORRUPT_AND_HOLD = "corrupt_and_hold"


@dataclass(frozen=True)
class PacketEntry:
    """One decrypted game packet recorded by a proxy."""

    peer: str
    direction: str  # "s2c" or "c2s"
    kind: int
    data: bytes
    data_len: int = 0


class PacketLog:
    """Thread-safe ordered log of decrypted game packets."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._cond = threading.Condition(self._lock)
        self._entries: list[PacketEntry] = []
        self._listeners: list[Callable[[], None]] = []

    def add_listener(self, callback: Callable[[], None]) -> None:
        with self._lock:
            self._listeners.append(callback)

    def record(self, peer: str, direction: str, payload: bytes) -> None:
        if not payload:
            return
        kind = payload[0]
        if kind == MAP_DATA:
            # Map compression differs between builds; record length only.
            entry = PacketEntry(peer, direction, kind, b"", len(payload) - 1)
        else:
            entry = PacketEntry(peer, direction, kind, payload, len(payload))
        with self._cond:
            self._entries.append(entry)
            listeners = list(self._listeners)
            self._cond.notify_all()
        for callback in listeners:
            callback()

    def snapshot(self, start: int = 0) -> list[PacketEntry]:
        with self._lock:
            return list(self._entries[start:])

    def length(self) -> int:
        with self._lock:
            return len(self._entries)

    def count(self, kind: int, start: int = 0) -> int:
        with self._lock:
            return sum(entry.kind == kind for entry in self._entries[start:])

    def wait_count(
        self, kind: int, minimum: int, timeout: float, start: int = 0
    ) -> bool:
        """Wait up to `timeout` seconds until at least `minimum` packets of `kind` arrive."""
        deadline = time.monotonic() + timeout
        with self._cond:
            while sum(entry.kind == kind for entry in self._entries[start:]) < minimum:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    return False
                self._cond.wait(remaining)
            return True

    def packets(self, kind: int, start: int = 0) -> list[bytes]:
        with self._lock:
            return [entry.data for entry in self._entries[start:] if entry.kind == kind]

    def has_match(
        self, predicate: Callable[[PacketEntry], bool], start: int = 0
    ) -> bool:
        with self._lock:
            return any(predicate(entry) for entry in self._entries[start:])


@dataclass
class _PendingAuth:
    method: int
    server_pk: bytes
    server_nonce: bytes
    proxy_secret: bytes
    proxy_pk: bytes
    proxy_nonce: bytes


@dataclass
class _RelayConn:
    """Active proxied TCP connection between one game client and the server."""

    down_sock: socket.socket
    up_sock: socket.socket
    lock: threading.Lock = field(default_factory=threading.Lock)
    up_write_lock: threading.Lock = field(default_factory=threading.Lock)
    down_write_lock: threading.Lock = field(default_factory=threading.Lock)
    pending_auth: _PendingAuth | None = None
    pending_down_keys: tuple[bytes, bytes] | None = None
    pending_up_keys: tuple[bytes, bytes] | None = None
    up_send_cipher: crypto_peer.Aead | None = None
    up_recv_cipher: crypto_peer.Aead | None = None
    down_send_cipher: crypto_peer.Aead | None = None
    down_recv_cipher: crypto_peer.Aead | None = None
    encrypted_ready: threading.Event = field(default_factory=threading.Event)
    closed: threading.Event = field(default_factory=threading.Event)

    def encode_up(self, payload: bytes) -> bytes:
        cipher = self.up_send_cipher
        if cipher is not None:
            ciphertext, mac = cipher.write(payload)
            return struct.pack("<H", 18 + len(ciphertext)) + mac + ciphertext
        return struct.pack("<H", 2 + len(payload)) + payload

    def encode_down(self, payload: bytes) -> bytes:
        cipher = self.down_send_cipher
        if cipher is not None:
            ciphertext, mac = cipher.write(payload)
            return struct.pack("<H", 18 + len(ciphertext)) + mac + ciphertext
        return struct.pack("<H", 2 + len(payload)) + payload

    def send_up(self, payload: bytes) -> None:
        with self.up_write_lock:
            self.up_sock.sendall(self.encode_up(payload))

    def send_down_batch(self, payloads: list[bytes]) -> None:
        with self.down_write_lock:
            wire = b"".join(self.encode_down(payload) for payload in payloads)
            if wire:
                self.down_sock.sendall(wire)


def _recv_exact(sock: socket.socket, count: int) -> bytes | None:
    chunks = bytearray()
    while len(chunks) < count:
        try:
            chunk = sock.recv(count - len(chunks))
        except OSError:
            return None
        if not chunk:
            return None
        chunks += chunk
    return bytes(chunks)


def _read_packet(
    sock: socket.socket, get_cipher: Callable[[], crypto_peer.Aead | None]
) -> bytes | None:
    header = _recv_exact(sock, 2)
    if header is None:
        return None
    size = struct.unpack("<H", header)[0]
    if size < 3:
        return None
    raw = _recv_exact(sock, size - 2)
    if raw is None:
        return None
    cipher = get_cipher()
    if cipher is None:
        return raw
    if len(raw) < 17:
        return None
    return cipher.read(raw[16:], raw[:16])


def _wait_outq_empty(sock: socket.socket, deadline: float) -> None:
    """Wait until the kernel TCP send queue for `sock` is ACKed by the peer."""
    import fcntl
    import termios

    while True:
        buf = bytearray(4)
        fcntl.ioctl(sock.fileno(), termios.TIOCOUTQ, buf)
        if struct.unpack("i", buf)[0] == 0:
            return
        if time.monotonic() >= deadline:
            raise TimeoutError("proxy upstream socket send queue did not drain")
        time.sleep(0.005)


def _corrupt_sync_payload(payload: bytes) -> bytes:
    sync_frame, seed = struct.unpack_from("<II", payload, 1)
    return (
        bytes((SERVER_SYNC,))
        + struct.pack("<II", sync_frame, seed ^ 0xFFFFFFFF)
        + payload[9:]
    )


def _shutdown_close(sock: socket.socket) -> None:
    with contextlib.suppress(OSError):
        sock.shutdown(socket.SHUT_RDWR)
    with contextlib.suppress(OSError):
        sock.close()


@dataclass(frozen=True)
class ProxyTarget:
    """Upstream server address, client key, and optional mixed-build revision rewrite."""

    server_host: str
    server_port: int
    auth_secret: bytes
    server_revision: tuple[str, int] | None = None
    listen_host: str = "127.0.0.2"
    upstream_source: str = "127.0.0.1"


class PeerProxy:
    """Per-peer loopback game-protocol test listener owned by a [`ProxySet`]."""

    def __init__(
        self,
        name: str,
        target: ProxyTarget,
        server_log: PacketLog,
        get_password: Callable[[], bytes],
        *,
        hold_map_done: bool = False,
    ) -> None:
        self.name = name
        self._target = target
        self.s2c = PacketLog()
        self.c2s = PacketLog()
        self._server_log = server_log
        self._get_password = get_password
        self._hold_map_done = hold_map_done

        self._stop = threading.Event()
        self._cond = threading.Condition()
        self._sockets: set[socket.socket] = set()
        self._threads: list[threading.Thread] = []
        self._active_conn: _RelayConn | None = None
        self._map_done_held = False
        self._map_done_released = False
        self._map_done_used = False

        self._sync_mode = SyncMode.PASS
        self._sync_min_frame = 0
        self._gated_frame: int | None = None
        self._probe_allowed = False
        self._probe_sent = False
        self._advance_allowed = False
        self._corrupted_frame: int | None = None
        self._corrupt_probe_allowed = False
        self._s2c_closed = False
        self._last_client_auth: tuple[int, bytes] | None = None

        self._listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self._listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self._listener.bind((target.listen_host, 0))
        self._listener.listen(8)
        self.host, self.port = self._listener.getsockname()

        acceptor = threading.Thread(
            target=self._accept_loop, name=f"proxy-accept-{name}", daemon=True
        )
        self._threads.append(acceptor)
        acceptor.start()

    def _register_socket(self, sock: socket.socket) -> bool:
        with self._cond:
            if self._stop.is_set():
                return False
            self._sockets.add(sock)
            return True

    def _unregister_socket(self, sock: socket.socket) -> None:
        with self._cond:
            self._sockets.discard(sock)
        _shutdown_close(sock)

    def _accept_loop(self) -> None:
        while not self._stop.is_set():
            try:
                down_sock, _ = self._listener.accept()
            except OSError:
                break
            down_sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            if not self._register_socket(down_sock):
                _shutdown_close(down_sock)
                break
            try:
                up_sock = socket.create_connection(
                    (self._target.server_host, self._target.server_port),
                    timeout=10.0,
                    source_address=(self._target.upstream_source, 0),
                )
            except OSError:
                self._unregister_socket(down_sock)
                continue
            up_sock.settimeout(None)
            up_sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            if not self._register_socket(up_sock):
                self._unregister_socket(down_sock)
                _shutdown_close(up_sock)
                break
            conn = _RelayConn(down_sock, up_sock)
            with self._cond:
                self._active_conn = conn
                self._s2c_closed = False
                c2s = threading.Thread(
                    target=self._relay_c2s,
                    args=(conn,),
                    name=f"proxy-c2s-{self.name}",
                    daemon=True,
                )
                s2c = threading.Thread(
                    target=self._relay_s2c,
                    args=(conn,),
                    name=f"proxy-s2c-{self.name}",
                    daemon=True,
                )
                self._threads.extend((c2s, s2c))
            c2s.start()
            s2c.start()

    def _rewrite_join(self, payload: bytes) -> bytes:
        if self._target.server_revision is None:
            return payload
        rev, newgrf_version = self._target.server_revision
        return (
            bytes((CLIENT_JOIN,))
            + rev.encode()
            + b"\0"
            + struct.pack("<I", newgrf_version)
        )

    def last_client_auth(self) -> tuple[int, bytes] | None:
        """`(method, client_public_key)` of the last verified client `AUTH_RESPONSE`, if any."""
        with self._cond:
            return self._last_client_auth

    def _handle_c2s_auth_response(self, conn: _RelayConn, payload: bytes) -> bytes:
        with conn.lock:
            pending = conn.pending_auth
            conn.pending_auth = None
        if pending is None:
            return payload
        password = self._get_password() if pending.method == AUTH_PAKE else b""
        client_pk = payload[1:33] if len(payload) >= 33 else b""
        down_keys = crypto_peer.auth_verify(
            pending.proxy_secret,
            pending.proxy_pk,
            pending.proxy_nonce,
            payload[1:],
            password,
        )
        if down_keys is not None and pending.method == AUTH_AUTHORIZED_KEY:
            expected_pk = crypto_peer.public_key(self._target.auth_secret)
            if client_pk != expected_pk:
                down_keys = None
        with self._cond:
            self._last_client_auth = (
                (pending.method, client_pk) if down_keys is not None else None
            )
        if down_keys is not None:
            up_body, up_keys = crypto_peer.auth_response(
                self._target.auth_secret,
                pending.server_pk,
                pending.server_nonce,
                password,
            )
            with conn.lock:
                conn.pending_down_keys = down_keys
                conn.pending_up_keys = up_keys
        else:
            # Forward a provably invalid response so the server sends its real error.
            up_body, _ = crypto_peer.auth_response(
                self._target.auth_secret,
                pending.server_pk,
                pending.server_nonce,
                password + b"!",
            )
            with conn.lock:
                conn.pending_down_keys = None
                conn.pending_up_keys = None
        return bytes((AUTH_RESPONSE,)) + up_body

    def _relay_c2s(self, conn: _RelayConn) -> None:
        def get_cipher() -> crypto_peer.Aead | None:
            with conn.lock:
                return conn.down_recv_cipher

        try:
            while not self._stop.is_set():
                payload = _read_packet(conn.down_sock, get_cipher)
                if payload is None:
                    break
                kind = payload[0]
                out = payload
                if kind == CLIENT_JOIN:
                    out = self._rewrite_join(payload)
                elif kind == AUTH_RESPONSE:
                    out = self._handle_c2s_auth_response(conn, payload)
                self.c2s.record(self.name, "c2s", out)
                self._server_log.record(self.name, "c2s", out)
                conn.send_up(out)
        except OSError:
            pass
        finally:
            conn.closed.set()
            with self._cond:
                self._cond.notify_all()
            self._unregister_socket(conn.down_sock)
            self._unregister_socket(conn.up_sock)

    def _handle_s2c_auth_request(self, conn: _RelayConn, payload: bytes) -> bytes:
        method = payload[1]
        server_pk = payload[2:34]
        server_nonce = payload[34:58]
        proxy_secret = os.urandom(32)
        proxy_pk = crypto_peer.public_key(proxy_secret)
        proxy_nonce = os.urandom(24)
        with conn.lock:
            conn.pending_auth = _PendingAuth(
                method, server_pk, server_nonce, proxy_secret, proxy_pk, proxy_nonce
            )
        return bytes((AUTH_REQUEST, method)) + proxy_pk + proxy_nonce

    def _handle_s2c_enable_encryption(self, conn: _RelayConn, payload: bytes) -> None:
        nonce = payload[1:25]
        with conn.lock:
            down_keys = conn.pending_down_keys
            up_keys = conn.pending_up_keys
            conn.pending_down_keys = None
            conn.pending_up_keys = None
            if down_keys is None or up_keys is None:
                raise RuntimeError(
                    f"{self.name}: ENABLE_ENCRYPTION without verified keys"
                )
            # Install c2s-side ciphers before delivering ENABLE_ENCRYPTION to the client so the
            # c2s thread is guaranteed to see them before the client sends its first encrypted packet.
            conn.down_recv_cipher = crypto_peer.Aead(down_keys[0], nonce)
            conn.up_send_cipher = crypto_peer.Aead(up_keys[0], nonce)
        self.s2c.record(self.name, "s2c", payload)
        conn.send_down_batch([payload])
        with conn.lock:
            conn.down_send_cipher = crypto_peer.Aead(down_keys[1], nonce)
            conn.up_recv_cipher = crypto_peer.Aead(up_keys[1], nonce)
        conn.encrypted_ready.set()

    def _maybe_hold_map_done(self, conn: _RelayConn) -> bool:
        """If configured to hold the first MAP_DONE, block until released or stopped."""
        with self._cond:
            if not self._hold_map_done or self._map_done_used:
                return True
            self._map_done_used = True
            self._map_done_held = True
            self._cond.notify_all()
            while (
                not self._map_done_released
                and not self._stop.is_set()
                and not conn.closed.is_set()
            ):
                self._cond.wait()
            return not self._stop.is_set() and not conn.closed.is_set()

    def _read_s2c(self, conn: _RelayConn) -> bytes | None:
        def get_cipher() -> crypto_peer.Aead | None:
            with conn.lock:
                return conn.up_recv_cipher

        return _read_packet(conn.up_sock, get_cipher)

    def _deliver_s2c(self, conn: _RelayConn, payloads: list[bytes]) -> None:
        for payload in payloads:
            self.s2c.record(self.name, "s2c", payload)
        conn.send_down_batch(payloads)

    def _collect_frame_and_sync(
        self, conn: _RelayConn, frame_payload: bytes, target_frame: int
    ) -> list[bytes] | None:
        batch = [frame_payload]
        while not self._stop.is_set():
            nxt = self._read_s2c(conn)
            if nxt is None:
                return None
            batch.append(nxt)
            if (
                nxt[0] == SERVER_SYNC
                and struct.unpack_from("<I", nxt, 1)[0] == target_frame
            ):
                return batch
        return None

    def _forward_probe_frame(self, conn: _RelayConn, target_frame: int) -> bool:
        """Forward queued packets up to and including the next `PACKET_SERVER_FRAME`, followed
        by an unrecorded no-op `PACKET_SERVER_MOVE` sentinel for `target_frame`."""
        probe_batch: list[bytes] = []
        while not self._stop.is_set():
            nxt = self._read_s2c(conn)
            if nxt is None:
                return False
            probe_batch.append(nxt)
            if nxt[0] == SERVER_FRAME:
                for payload in probe_batch:
                    self.s2c.record(self.name, "s2c", payload)
                probe_move = bytes((SERVER_MOVE,)) + struct.pack(
                    "<IB",
                    SYNC_PROBE_CLIENT_BASE | (target_frame & SYNC_PROBE_TAG_MASK),
                    SYNC_PROBE_COMPANY,
                )
                conn.send_down_batch([*probe_batch, probe_move])
                return True
        return False

    def _run_step_one(
        self, conn: _RelayConn, pre_batch: list[bytes], frame_payload: bytes, frame: int
    ) -> bool:
        paired = self._collect_frame_and_sync(conn, frame_payload, frame)
        if paired is None:
            return False
        self._deliver_s2c(conn, [*pre_batch, *paired])
        pre_batch.clear()
        with self._cond:
            self._gated_frame = frame
            self._probe_allowed = False
            self._probe_sent = False
            self._advance_allowed = False
            self._cond.notify_all()
            while (
                self._sync_mode == SyncMode.STEP_ONE
                and not self._probe_allowed
                and not self._stop.is_set()
                and not conn.closed.is_set()
            ):
                self._cond.wait()
            if self._stop.is_set() or conn.closed.is_set():
                return False
            if self._sync_mode != SyncMode.STEP_ONE:
                return True
        if not self._forward_probe_frame(conn, frame):
            return False
        with self._cond:
            self._probe_sent = True
            self._cond.notify_all()
            while (
                self._sync_mode == SyncMode.STEP_ONE
                and not self._advance_allowed
                and not self._stop.is_set()
                and not conn.closed.is_set()
            ):
                self._cond.wait()
            return not self._stop.is_set() and not conn.closed.is_set()

    def _run_corrupt_and_hold(
        self, conn: _RelayConn, pre_batch: list[bytes], frame_payload: bytes, frame: int
    ) -> bool:
        paired = self._collect_frame_and_sync(conn, frame_payload, frame)
        if paired is None:
            return False
        paired[-1] = _corrupt_sync_payload(paired[-1])
        self._deliver_s2c(conn, [*pre_batch, *paired])
        pre_batch.clear()
        with self._cond:
            self._corrupted_frame = frame
            self._corrupt_probe_allowed = False
            self._probe_sent = False
            self._advance_allowed = False
            self._cond.notify_all()
            while (
                self._sync_mode == SyncMode.CORRUPT_AND_HOLD
                and not self._corrupt_probe_allowed
                and not self._stop.is_set()
                and not conn.closed.is_set()
            ):
                self._cond.wait()
            if self._stop.is_set() or conn.closed.is_set():
                return False
            if self._sync_mode != SyncMode.CORRUPT_AND_HOLD:
                return True
        if not self._forward_probe_frame(conn, frame):
            return False
        with self._cond:
            self._probe_sent = True
            self._cond.notify_all()
            while (
                self._sync_mode == SyncMode.CORRUPT_AND_HOLD
                and not self._advance_allowed
                and not self._stop.is_set()
                and not conn.closed.is_set()
            ):
                self._cond.wait()
            return not self._stop.is_set() and not conn.closed.is_set()

    def _handle_s2c_gated(
        self, conn: _RelayConn, payload: bytes, pre_batch: list[bytes]
    ) -> bool:
        with self._cond:
            mode = self._sync_mode
            min_frame = self._sync_min_frame
        if mode == SyncMode.PASS:
            if pre_batch:
                self._deliver_s2c(conn, [*pre_batch, payload])
                pre_batch.clear()
            else:
                self._deliver_s2c(conn, [payload])
            return True
        if payload[0] == SERVER_FRAME:
            frame = struct.unpack_from("<I", payload, 1)[0]
            if frame < min_frame:
                self._deliver_s2c(conn, [*pre_batch, payload])
                pre_batch.clear()
                return True
            if mode == SyncMode.STEP_ONE:
                return self._run_step_one(conn, pre_batch, payload, frame)
            return self._run_corrupt_and_hold(conn, pre_batch, payload, frame)
        # Buffer packets (such as SYNC(F+1) after a probe) until the next gated frame.
        pre_batch.append(payload)
        return True

    def _relay_s2c(self, conn: _RelayConn) -> None:
        pre_batch: list[bytes] = []
        try:
            while not self._stop.is_set():
                payload = self._read_s2c(conn)
                if payload is None:
                    break
                kind = payload[0]
                if kind == AUTH_REQUEST:
                    out = self._handle_s2c_auth_request(conn, payload)
                    self._deliver_s2c(conn, [out])
                    continue
                if kind == ENABLE_ENCRYPTION:
                    self._handle_s2c_enable_encryption(conn, payload)
                    continue
                if kind == MAP_DONE:
                    self.s2c.record(self.name, "s2c", payload)
                    if not self._maybe_hold_map_done(conn):
                        break
                    conn.send_down_batch([payload])
                    continue
                if not self._handle_s2c_gated(conn, payload, pre_batch):
                    break
        except OSError:
            pass
        finally:
            with self._cond:
                self._s2c_closed = True
                self._cond.notify_all()
            self._unregister_socket(conn.down_sock)
            self._unregister_socket(conn.up_sock)

    def release_map_done(self, is_ended: Callable[[], bool], timeout: float) -> None:
        """Release a held `PACKET_SERVER_MAP_DONE`, failing boundedly if never held."""
        deadline = time.monotonic() + timeout
        with self._cond:
            while not self._map_done_held:
                remaining = deadline - time.monotonic()
                if is_ended() or self._stop.is_set() or remaining <= 0:
                    raise TimeoutError(
                        f"{self.name}: map release not read within {timeout} s"
                    )
                self._cond.wait(min(0.05, remaining))
            self._map_done_released = True
            self._cond.notify_all()

    def arm_sync_gate(self, min_frame: int) -> None:
        with self._cond:
            self._sync_mode = SyncMode.STEP_ONE
            self._sync_min_frame = min_frame
            self._gated_frame = None
            self._probe_allowed = False
            self._probe_sent = False
            self._advance_allowed = False
            self._cond.notify_all()

    def is_sync_armed(self) -> bool:
        with self._cond:
            return self._sync_mode == SyncMode.STEP_ONE

    def wait_gated_frame(self, after: int | None, timeout: float) -> int:
        deadline = time.monotonic() + timeout
        with self._cond:
            while self._gated_frame is None or self._gated_frame == after:
                remaining = deadline - time.monotonic()
                if self._stop.is_set() or self._s2c_closed or remaining <= 0:
                    raise TimeoutError(
                        f"{self.name}: no gated sync frame within {timeout} s"
                    )
                self._cond.wait(min(0.05, remaining))
            return self._gated_frame

    def release_probe_frame(self) -> None:
        with self._cond:
            if self._sync_mode == SyncMode.STEP_ONE:
                self._probe_allowed = True
            elif self._sync_mode == SyncMode.CORRUPT_AND_HOLD:
                self._corrupt_probe_allowed = True
            self._cond.notify_all()

    def advance_sync_gate(self, next_min_frame: int) -> None:
        with self._cond:
            self._sync_min_frame = next_min_frame
            self._advance_allowed = True
            self._cond.notify_all()

    def set_sync_pass(self) -> None:
        with self._cond:
            self._sync_mode = SyncMode.PASS
            self._probe_allowed = True
            self._advance_allowed = True
            self._corrupt_probe_allowed = True
            self._cond.notify_all()

    def arm_corrupt_sync(self, min_frame: int = 0) -> None:
        with self._cond:
            self._sync_mode = SyncMode.CORRUPT_AND_HOLD
            self._sync_min_frame = min_frame
            self._corrupted_frame = None
            self._corrupt_probe_allowed = False
            self._probe_sent = False
            self._advance_allowed = False
            self._cond.notify_all()

    def wait_corrupted_frame(self, after: int | None, timeout: float) -> int:
        deadline = time.monotonic() + timeout
        with self._cond:
            while self._corrupted_frame is None or self._corrupted_frame == after:
                remaining = deadline - time.monotonic()
                if self._stop.is_set() or self._s2c_closed or remaining <= 0:
                    raise TimeoutError(
                        f"{self.name}: no corrupted sync frame within {timeout} s"
                    )
                self._cond.wait(min(0.05, remaining))
            return self._corrupted_frame

    def inject_client_command(
        self,
        company: int,
        cmd: int,
        args: bytes,
        callback: int = 0,
    ) -> bytes:
        """Encrypt and deliver one `PACKET_CLIENT_COMMAND` to the server, awaiting TCP ACK."""
        deadline = time.monotonic() + 30.0
        conn = self._active_conn
        if conn is None:
            raise RuntimeError(
                f"{self.name}: no active connection for command injection"
            )
        if not conn.encrypted_ready.wait(max(0.0, deadline - time.monotonic())):
            raise TimeoutError(f"{self.name}: connection did not enable encryption")
        payload = (
            struct.pack("<BBHHH", CLIENT_COMMAND, company, cmd, 0, len(args))
            + args
            + struct.pack("<B", callback)
        )
        self.c2s.record(self.name, "c2s", payload)
        self._server_log.record(self.name, "c2s", payload)
        conn.send_up(payload)
        _wait_outq_empty(conn.up_sock, deadline)
        return payload

    def begin_close(self) -> None:
        self._stop.set()
        with self._cond:
            self._cond.notify_all()
            sockets = list(self._sockets)
        _shutdown_close(self._listener)
        for sock in sockets:
            _shutdown_close(sock)

    def join_workers(self, deadline: float) -> list[str]:
        with self._cond:
            threads = list(self._threads)
        problems = []
        for thread in threads:
            remaining = max(0.0, deadline - time.monotonic())
            thread.join(remaining)
            if thread.is_alive():
                problems.append(f"{self.name}: proxy thread {thread.name} still alive")
        return problems


class ProxySet:
    """Session-scoped owner of every `PeerProxy` listener and worker thread."""

    def __init__(self, target: ProxyTarget) -> None:
        self._target = target
        self.server_log = PacketLog()
        self._lock = threading.Lock()
        self._server_password = b""
        self._proxies: list[PeerProxy] = []

    @property
    def server_password(self) -> bytes:
        with self._lock:
            return self._server_password

    @server_password.setter
    def server_password(self, value: bytes) -> None:
        with self._lock:
            self._server_password = value

    def add(self, name: str, *, hold_map_done: bool = False) -> PeerProxy:
        proxy = PeerProxy(
            name,
            self._target,
            self.server_log,
            lambda: self.server_password,
            hold_map_done=hold_map_done,
        )
        with self._lock:
            self._proxies.append(proxy)
        return proxy

    def close(self, timeout: float = 10.0) -> list[str]:
        deadline = time.monotonic() + timeout
        with self._lock:
            proxies = list(self._proxies)
        for proxy in proxies:
            proxy.begin_close()
        problems: list[str] = []
        for proxy in proxies:
            problems.extend(proxy.join_workers(deadline))
        return problems
