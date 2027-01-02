"""Zero-dependency OpenTTD X25519 + BLAKE2b + Monocypher XChaCha20-Poly1305 peer."""

import hashlib
import hmac
import struct

_P = (1 << 255) - 19
_A24 = 121665
_BASEPOINT = (9).to_bytes(32, "little")
_SIGMA = (0x61707865, 0x3320646E, 0x79622D32, 0x6B206574)
_MASK32 = 0xFFFFFFFF
_POLY_P = (1 << 130) - 5


def _rotl32(value: int, shift: int) -> int:
    return ((value << shift) & _MASK32) | (value >> (32 - shift))


def _quarter(state: list[int], a: int, b: int, c: int, d: int) -> None:
    state[a] = (state[a] + state[b]) & _MASK32
    state[d] = _rotl32(state[d] ^ state[a], 16)
    state[c] = (state[c] + state[d]) & _MASK32
    state[b] = _rotl32(state[b] ^ state[c], 12)
    state[a] = (state[a] + state[b]) & _MASK32
    state[d] = _rotl32(state[d] ^ state[a], 8)
    state[c] = (state[c] + state[d]) & _MASK32
    state[b] = _rotl32(state[b] ^ state[c], 7)


def _chacha_rounds(state: list[int]) -> None:
    for _ in range(10):
        _quarter(state, 0, 4, 8, 12)
        _quarter(state, 1, 5, 9, 13)
        _quarter(state, 2, 6, 10, 14)
        _quarter(state, 3, 7, 11, 15)
        _quarter(state, 0, 5, 10, 15)
        _quarter(state, 1, 6, 11, 12)
        _quarter(state, 2, 7, 8, 13)
        _quarter(state, 3, 4, 9, 14)


def _hchacha20(key: bytes, nonce16: bytes) -> bytes:
    state = [*_SIGMA, *struct.unpack("<8I", key), *struct.unpack("<4I", nonce16)]
    _chacha_rounds(state)
    return struct.pack(
        "<8I",
        state[0],
        state[1],
        state[2],
        state[3],
        state[12],
        state[13],
        state[14],
        state[15],
    )


def _chacha20_block(key: bytes, counter: int, nonce8: bytes) -> bytes:
    initial = [
        *_SIGMA,
        *struct.unpack("<8I", key),
        counter & _MASK32,
        (counter >> 32) & _MASK32,
        *struct.unpack("<2I", nonce8),
    ]
    state = initial[:]
    _chacha_rounds(state)
    return struct.pack(
        "<16I", *((a + b) & _MASK32 for a, b in zip(state, initial, strict=True))
    )


def _poly1305(key: bytes, ad: bytes, ciphertext: bytes) -> bytes:
    r = int.from_bytes(key[:16], "little") & 0x0FFFFFFC0FFFFFFC0FFFFFFC0FFFFFFF
    s = int.from_bytes(key[16:], "little")
    padded = (
        ad
        + bytes((-len(ad)) % 16)
        + ciphertext
        + bytes((-len(ciphertext)) % 16)
        + struct.pack("<QQ", len(ad), len(ciphertext))
    )
    acc = 0
    for offset in range(0, len(padded), 16):
        block = padded[offset : offset + 16]
        acc = ((acc + int.from_bytes(block + b"\x01", "little")) * r) % _POLY_P
    return ((acc + s) & ((1 << 128) - 1)).to_bytes(16, "little")


def x25519(secret: bytes, peer: bytes) -> bytes:
    """RFC 7748 X25519 scalar multiplication."""
    if len(secret) != 32 or len(peer) != 32:
        raise ValueError("X25519 keys must be 32 bytes")
    clamped = bytearray(secret)
    clamped[0] &= 248
    clamped[31] &= 127
    clamped[31] |= 64
    k = int.from_bytes(clamped, "little")
    u = (int.from_bytes(peer, "little") & ((1 << 255) - 1)) % _P

    x_1 = u
    x_2, z_2 = 1, 0
    x_3, z_3 = u, 1
    swap = 0
    for bit in range(254, -1, -1):
        k_t = (k >> bit) & 1
        swap ^= k_t
        if swap:
            x_2, x_3 = x_3, x_2
            z_2, z_3 = z_3, z_2
        swap = k_t
        a = (x_2 + z_2) % _P
        aa = (a * a) % _P
        b = (x_2 - z_2) % _P
        bb = (b * b) % _P
        e = (aa - bb) % _P
        c = (x_3 + z_3) % _P
        d = (x_3 - z_3) % _P
        da = (d * a) % _P
        cb = (c * b) % _P
        x_3 = pow(da + cb, 2, _P)
        z_3 = (x_1 * pow(da - cb, 2, _P)) % _P
        x_2 = (aa * bb) % _P
        z_2 = (e * (aa + _A24 * e)) % _P
    if swap:
        x_2, x_3 = x_3, x_2
        z_2, z_3 = z_3, z_2
    return ((x_2 * pow(z_2, _P - 2, _P)) % _P).to_bytes(32, "little")


def public_key(secret: bytes) -> bytes:
    """Derive the 32-byte X25519 public key for `secret`."""
    return x25519(secret, _BASEPOINT)


def derive_keys(
    secret: bytes, public: bytes, server_public: bytes, extra: bytes = b""
) -> tuple[bytes, bytes]:
    """Client-side `X25519DerivedKeys::Exchange`: `(client_to_server, server_to_client)`."""
    shared = x25519(secret, server_public)
    if shared == bytes(32):
        raise ValueError("peer sent an illegal X25519 public key")
    digest = hashlib.blake2b(
        shared + server_public + public + extra, digest_size=64
    ).digest()
    return digest[:32], digest[32:]


class Aead:
    """Monocypher incremental XChaCha20-Poly1305 stream (matches `openttd-crypto::Aead`)."""

    def __init__(self, key: bytes, nonce: bytes) -> None:
        if len(key) != 32 or len(nonce) != 24:
            raise ValueError("AEAD requires a 32-byte key and 24-byte nonce")
        self._key = _hchacha20(key, nonce[:16])
        self._nonce = nonce[16:]

    def _xor(self, data: bytes) -> bytes:
        out = bytearray(len(data))
        counter = 1
        for offset in range(0, len(data), 64):
            stream = _chacha20_block(self._key, counter, self._nonce)
            chunk = data[offset : offset + 64]
            for i, byte in enumerate(chunk):
                out[offset + i] = byte ^ stream[i]
            counter += 1
        return bytes(out)

    def write(self, plaintext: bytes, ad: bytes = b"") -> tuple[bytes, bytes]:
        """Encrypt `plaintext`, returning `(ciphertext, mac)` and rotating the stream key."""
        block0 = _chacha20_block(self._key, 0, self._nonce)
        ciphertext = self._xor(plaintext)
        mac = _poly1305(block0[:32], ad, ciphertext)
        self._key = block0[32:]
        return ciphertext, mac

    def read(self, ciphertext: bytes, mac: bytes, ad: bytes = b"") -> bytes:
        """Authenticate and decrypt `ciphertext`, rotating the stream key only on success."""
        block0 = _chacha20_block(self._key, 0, self._nonce)
        expected = _poly1305(block0[:32], ad, ciphertext)
        if not hmac.compare_digest(expected, mac):
            raise ValueError("AEAD MAC verification failed")
        plaintext = self._xor(ciphertext)
        self._key = block0[32:]
        return plaintext


def auth_response(
    secret: bytes,
    server_public: bytes,
    exchange_nonce: bytes,
    password: bytes = b"",
    message: bytes = b"admin574",
) -> tuple[bytes, tuple[bytes, bytes]]:
    """Build an `ADMIN_PACKET_ADMIN_AUTH_RESPONSE` payload and derived session keys."""
    if len(message) != 8:
        raise ValueError("key-exchange message must be 8 bytes")
    client_public = public_key(secret)
    keys = derive_keys(secret, client_public, server_public, password)
    ciphertext, mac = Aead(keys[0], exchange_nonce).write(message, client_public)
    return client_public + mac + ciphertext, keys


def auth_verify(
    server_secret: bytes,
    server_public: bytes,
    exchange_nonce: bytes,
    response_payload: bytes,
    password: bytes = b"",
) -> tuple[bytes, bytes] | None:
    """Verify a client's 56-byte `AUTH_RESPONSE` payload, returning `(c2s, s2c)` or `None`."""
    if len(response_payload) != 56:
        return None
    client_public = response_payload[:32]
    mac = response_payload[32:48]
    ciphertext = response_payload[48:56]
    shared = x25519(server_secret, client_public)
    if shared == bytes(32):
        return None
    digest = hashlib.blake2b(
        shared + server_public + client_public + password, digest_size=64
    ).digest()
    c2s, s2c = digest[:32], digest[32:]
    try:
        Aead(c2s, exchange_nonce).read(ciphertext, mac, client_public)
    except ValueError:
        return None
    return c2s, s2c
