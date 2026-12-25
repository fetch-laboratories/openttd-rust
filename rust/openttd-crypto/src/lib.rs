/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Pure-Rust Monocypher cryptographic constructions used by `OpenTTD`.
//!
//! Covers the maintained-crate replacements for `3rdparty/monocypher/{monocypher,monocypher-ed25519}.cpp`
//! and the hashing helpers from `misc.cpp` (`GenerateUid`) and `signature.cpp` (`CalculateHashV1`),
//! and for `3rdparty/md5/md5.cpp` with the loop its callers read a file in.
//! Isolates all external cryptographic dependencies in a feature-free crate with zero `unsafe` code
//! and no C++ FFI boundary; `openttd-kernels` owns assertion handling, key-exchange side dispatch,
//! session state, and native exports.
//!
//! Invariants:
//! - [`Aead`] keeps its 8-byte sub-nonce fixed and rotates its 32-byte key to the upper half of
//!   `ChaCha20` block zero after every successful `write` or `read`; failed `read` leaves state
//!   unchanged. Secret key and nonce bytes are zeroized on drop and omitted from [`fmt::Debug`].
//! - [`ed25519_check`] hashes `&signature[..32]`, `public`, and `message` incrementally via
//!   `Sha512::new()` with zero heap allocation, preserving Monocypher's cofactored verification
//!   semantics (including noncanonical point encodings).
//! - [`calculate_hash_v1`] preserves `feof`/`fread` test, read, and update order, including a
//!   trailing zero-byte read when EOF is observed only after reading zero bytes.

#![forbid(unsafe_code)]

use blake2::{Blake2b128, Blake2b256, Blake2b512, Digest};
use chacha20::{
    ChaCha20Legacy, R20,
    cipher::{KeyIvInit, StreamCipher},
    hchacha,
};
use curve25519_dalek::{
    edwards::{CompressedEdwardsY, EdwardsPoint},
    montgomery::MontgomeryPoint,
    scalar::Scalar,
    traits::IsIdentity,
};
use poly1305::{
    Poly1305,
    universal_hash::{KeyInit, UniversalHash},
};
use sha2::Sha512;
use std::fmt;
use subtle::ConstantTimeEq;

pub use zeroize::{Zeroize, Zeroizing};

enum HashInner {
    Short(Blake2b128),
    Medium(Blake2b256),
    Long(Blake2b512),
}

/// `crypto_blake2b_ctx` for the 16-, 32-, and 64-byte digests `OpenTTD` uses.
pub struct Hash(HashInner);

impl fmt::Debug for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hash").finish_non_exhaustive()
    }
}

impl Hash {
    /// `crypto_blake2b_init(&ctx, size)`.
    ///
    /// Returns `None` when `size` is not one of the supported digest sizes (16, 32, or 64 bytes).
    #[must_use]
    pub fn try_new(size: usize) -> Option<Self> {
        let inner = match size {
            16 => HashInner::Short(Blake2b128::new()),
            32 => HashInner::Medium(Blake2b256::new()),
            64 => HashInner::Long(Blake2b512::new()),
            _ => return None,
        };
        Some(Self(inner))
    }

    fn new_16() -> Self {
        Self(HashInner::Short(Blake2b128::new()))
    }

    fn new_32() -> Self {
        Self(HashInner::Medium(Blake2b256::new()))
    }

    /// `crypto_blake2b_update`.
    pub fn update(&mut self, bytes: &[u8]) {
        match &mut self.0 {
            HashInner::Short(hash) => hash.update(bytes),
            HashInner::Medium(hash) => hash.update(bytes),
            HashInner::Long(hash) => hash.update(bytes),
        }
    }

    /// `crypto_blake2b_final`.
    ///
    /// # Panics
    /// Panics if `out.len()` does not match the digest size passed to [`Hash::try_new`].
    pub fn finish(self, out: &mut [u8]) {
        match self.0 {
            HashInner::Short(hash) => out.copy_from_slice(&hash.finalize()),
            HashInner::Medium(hash) => out.copy_from_slice(&hash.finalize()),
            HashInner::Long(hash) => out.copy_from_slice(&hash.finalize()),
        }
    }
}

/// `crypto_x25519_public_key`.
#[must_use]
pub fn public_key(secret: &[u8; 32]) -> [u8; 32] {
    MontgomeryPoint::mul_base_clamped(*secret).to_bytes()
}

/// `crypto_x25519`.
#[must_use]
pub fn x25519(secret: &[u8; 32], peer: &[u8; 32]) -> [u8; 32] {
    MontgomeryPoint(*peer).mul_clamped(*secret).to_bytes()
}

/// Returns `true` if `key` is all zeros, compared in constant time.
#[must_use]
pub fn ct_is_zero_key(key: &[u8; 32]) -> bool {
    bool::from(key.ct_eq(&[0; 32]))
}

/// `crypto_aead_ctx` for `OpenTTD`'s incremental `XChaCha20-Poly1305` stream.
#[derive(Clone)]
pub struct Aead {
    key: [u8; 32],
    nonce: [u8; 8],
}

impl fmt::Debug for Aead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Aead").finish_non_exhaustive()
    }
}

impl Drop for Aead {
    fn drop(&mut self) {
        self.key.zeroize();
        self.nonce.zeroize();
    }
}

impl Aead {
    /// `crypto_aead_init_x`.
    #[must_use]
    pub fn new(key: &[u8; 32], nonce: &[u8; 24]) -> Self {
        let mut nonce_head = [0_u8; 16];
        nonce_head.copy_from_slice(&nonce[..16]);
        let mut nonce_tail = [0_u8; 8];
        nonce_tail.copy_from_slice(&nonce[16..]);
        let mut subkey = hchacha::<R20>(key.into(), &nonce_head.into());
        let mut key_out = [0_u8; 32];
        key_out.copy_from_slice(subkey.as_slice());
        subkey.zeroize();
        Self {
            key: key_out,
            nonce: nonce_tail,
        }
    }

    fn cipher(&self) -> (ChaCha20Legacy, Zeroizing<[u8; 64]>) {
        let mut cipher = ChaCha20Legacy::new((&self.key).into(), (&self.nonce).into());
        let mut block = Zeroizing::new([0; 64]);
        cipher.apply_keystream(block.as_mut());
        (cipher, block)
    }

    fn tag(key: &[u8], ad: &[u8], text: &[u8]) -> [u8; 16] {
        let mut poly = Poly1305::new(key.try_into().expect("Poly1305 key slice is 32 bytes"));
        poly.update_padded(ad);
        poly.update_padded(text);
        let mut sizes = [0; 16];
        sizes[..8].copy_from_slice(&(ad.len() as u64).to_le_bytes());
        sizes[8..].copy_from_slice(&(text.len() as u64).to_le_bytes());
        poly.update(&[sizes.into()]);
        poly.finalize().into()
    }

    /// `crypto_aead_write`, encrypting `text` in place and returning its tag.
    pub fn write(&mut self, text: &mut [u8], ad: &[u8]) -> [u8; 16] {
        let (mut cipher, block) = self.cipher();
        cipher.apply_keystream(text);
        let tag = Self::tag(&block[..32], ad, text);
        self.key.copy_from_slice(&block[32..]);
        tag
    }

    /// `crypto_aead_read`, decrypting `text` in place; returns `false` if `tag` does not match.
    pub fn read(&mut self, text: &mut [u8], tag: &[u8; 16], ad: &[u8]) -> bool {
        let (mut cipher, block) = self.cipher();
        let mut expected = Self::tag(&block[..32], ad, text);
        let valid = bool::from(expected.ct_eq(tag));
        expected.zeroize();
        if valid {
            cipher.apply_keystream(text);
            self.key.copy_from_slice(&block[32..]);
        }
        valid
    }
}

/// `crypto_ed25519_check`: whether `signature` signs `message` for `public`.
#[must_use]
pub fn ed25519_check(signature: &[u8; 64], public: &[u8; 32], message: &[u8]) -> bool {
    let Some(a) = CompressedEdwardsY(*public).decompress() else {
        return false;
    };
    let mut r_bytes = [0_u8; 32];
    r_bytes.copy_from_slice(&signature[..32]);
    let Some(r) = CompressedEdwardsY(r_bytes).decompress() else {
        return false;
    };
    let mut s_bytes = [0_u8; 32];
    s_bytes.copy_from_slice(&signature[32..]);
    let Some(s) = Option::<Scalar>::from(Scalar::from_canonical_bytes(s_bytes)) else {
        return false;
    };
    let mut hash = Sha512::new();
    hash.update(&signature[..32]);
    hash.update(public);
    hash.update(message);
    let h = Scalar::from_bytes_mod_order_wide(&hash.finalize().into());
    // Monocypher allows noncanonical point encodings and cofactored equations.
    (EdwardsPoint::vartime_double_scalar_mul_basepoint(&(-h), &a, &s) - r)
        .mul_by_cofactor()
        .is_identity()
}

/// Computes the `SHA-512` digest of `message` (used by known-answer vector checks).
#[must_use]
pub fn sha512(message: &[u8]) -> [u8; 64] {
    Sha512::digest(message).into()
}

/// `GenerateUid`'s digest: hashes `random`, then `text`, into `out`.
pub fn generate_uid_hash(out: &mut [u8; 16], random: &[u8; 32], text: &[u8]) {
    let mut hash = Hash::new_16();
    hash.update(random);
    hash.update(text);
    hash.finish(out);
}

/// `CalculateHashV1`: reads through `eof`/`read`, preserving test, read, and update order.
pub fn calculate_hash_v1(
    out: &mut [u8; 32],
    mut eof: impl FnMut() -> bool,
    mut read: impl FnMut(&mut [u8]) -> usize,
) {
    let mut hash = Hash::new_32();
    while !eof() {
        let mut buf = [0; 1024];
        let len = read(&mut buf);
        hash.update(&buf[..len]);
    }
    hash.finish(out);
}

/// The `Md5` of at most `size` bytes, read a block at a time until `read` returns none, as
/// `MD5File::CheckMD5` and `CalcGRFMD5Sum` read a file.
pub fn calculate_md5(size: usize, mut read: impl FnMut(&mut [u8]) -> usize) -> [u8; 16] {
    let mut checksum = md5::Md5::new();
    let mut buffer = [0; 1024];
    let mut left = size;
    while left != 0 {
        let block = &mut buffer[..left.min(1024)];
        let len = read(block);
        if len == 0 {
            break;
        }
        checksum.update(&block[..len]);
        left -= len;
    }
    checksum.finalize().into()
}

#[cfg(test)]
mod tests {
    use super::{Hash, calculate_hash_v1, calculate_md5, ct_is_zero_key, generate_uid_hash};
    use std::cell::Cell;

    #[test]
    fn hash_try_new_accepts_only_supported_sizes() {
        for size in [0, 15, 17, 31, 33, 63, 65] {
            assert!(Hash::try_new(size).is_none(), "unexpected Some for {size}");
        }
        for size in [16, 32, 64] {
            assert!(Hash::try_new(size).is_some(), "unexpected None for {size}");
        }
    }

    /// The digests of RFC 1321's test suite, and a limit below, at and above the data's length,
    /// over reads that return less than they are asked for.
    #[test]
    fn calculate_md5_hashes_at_most_the_size() {
        let digest = |data: &[u8], size: usize| {
            let mut left = data;
            let digest = calculate_md5(size, |block| {
                let len = left.len().min(block.len()).min(700);
                block[..len].copy_from_slice(&left[..len]);
                left = &left[len..];
                len
            });
            digest.map(|byte| format!("{byte:02x}")).concat()
        };
        assert_eq!(digest(b"", 9), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(digest(b"abc", 3), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(digest(b"abcdef", 3), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            digest(b"abc", usize::MAX),
            "900150983cd24fb0d6963f7d28e17f72"
        );
        let long = vec![b'a'; 5000];
        assert_eq!(digest(&long, 3000), digest(&long[..3000], 3000));
        assert_ne!(digest(&long, 3000), digest(&long, 5000));
    }

    #[test]
    fn generate_uid_hash_hashes_random_then_text() {
        let random: [u8; 32] = std::array::from_fn(|i| u8::try_from(i).expect("index fits in u8"));
        let text = b"12345OpenTTD Savegame ID";

        let mut actual = [0_u8; 16];
        generate_uid_hash(&mut actual, &random, text);

        let mut expected = [0_u8; 16];
        let mut hash = Hash::try_new(16).unwrap();
        hash.update(&random);
        hash.update(text);
        hash.finish(&mut expected);
        assert_eq!(actual, expected);

        let mut reversed = [0_u8; 16];
        let mut hash = Hash::try_new(16).unwrap();
        hash.update(text);
        hash.update(&random);
        hash.finish(&mut reversed);
        assert_ne!(actual, reversed);
    }

    #[test]
    fn calculate_hash_v1_preserves_eof_chunks_and_trailing_zero_read() {
        let mut empty_out = [0_u8; 32];
        let mut empty_reads = 0;
        calculate_hash_v1(
            &mut empty_out,
            || true,
            |_| {
                empty_reads += 1;
                0
            },
        );
        assert_eq!(empty_reads, 0);
        let mut empty_expected = [0_u8; 32];
        Hash::try_new(32).unwrap().finish(&mut empty_expected);
        assert_eq!(empty_out, empty_expected);

        // Exact multiple of 1024 bytes: real `fread` returns two full chunks without setting EOF,
        // then returns 0 and sets EOF on the following read.
        let data: Vec<u8> = (0..2048_usize)
            .map(|i| u8::try_from(i % 251).expect("remainder mod 251 fits in u8"))
            .collect();
        let mut offset = 0;
        let reached_eof = Cell::new(false);
        let mut read_sizes = Vec::new();
        let mut actual = [0_u8; 32];
        calculate_hash_v1(
            &mut actual,
            || reached_eof.get(),
            |buf| {
                let n = buf.len().min(data.len() - offset);
                buf[..n].copy_from_slice(&data[offset..offset + n]);
                offset += n;
                if n == 0 {
                    reached_eof.set(true);
                }
                read_sizes.push(n);
                n
            },
        );
        assert_eq!(read_sizes, [1024, 1024, 0]);

        let mut expected = [0_u8; 32];
        let mut hash = Hash::try_new(32).unwrap();
        hash.update(&data);
        hash.finish(&mut expected);
        assert_eq!(actual, expected);
    }

    #[test]
    fn ct_is_zero_key_distinguishes_zero_and_nonzero() {
        assert!(ct_is_zero_key(&[0; 32]));

        let mut first = [0; 32];
        first[0] = 1;
        assert!(!ct_is_zero_key(&first));

        let mut last = [0; 32];
        last[31] = 0x80;
        assert!(!ct_is_zero_key(&last));
    }
}
