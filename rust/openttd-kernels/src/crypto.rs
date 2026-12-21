/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Kernel adapter over [`openttd_crypto`]'s pure-Rust Monocypher constructions.
//! Maps unsupported digest sizes to `native_check!(false)` + abort and keeps
//! `X25519DerivedKeys::Exchange` over `network_crypto_internal::X25519KeyExchangeSide`.

use crate::network_crypto_internal::{
    X25519DerivedKeys, X25519KeyExchangeSide, X25519PublicKey, X25519SecretKey,
};
use crate::services_assert::native_check;
use openttd_crypto::{Zeroizing, ct_is_zero_key};

pub(crate) use openttd_crypto::{
    Aead, calculate_hash_v1, ed25519_check, generate_uid_hash, public_key, x25519,
};

/// `crypto_blake2b_ctx`, for the digest sizes `OpenTTD` uses.
pub(crate) struct Hash(openttd_crypto::Hash);

impl Hash {
    /// `crypto_blake2b_init(&ctx, size)`.
    pub(crate) fn new(size: usize) -> Self {
        let Some(inner) = openttd_crypto::Hash::try_new(size) else {
            // OpenTTD hashes only 16-, 32- and 64-byte digests.
            native_check!(false);
            std::process::abort()
        };
        Self(inner)
    }

    /// `crypto_blake2b_update`.
    pub(crate) fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    /// `crypto_blake2b_final`.
    pub(crate) fn finish(self, out: &mut [u8]) {
        self.0.finish(out);
    }
}

/// `X25519DerivedKeys::Exchange`: perform the actual key exchange. `side` is
/// the side of the exchange; it orders the public keys in the hash. Returns
/// false when an illegal public key was given.
pub(crate) fn exchange(
    keys: &mut X25519DerivedKeys,
    secret: &X25519SecretKey,
    public: &X25519PublicKey,
    peer: &X25519PublicKey,
    side: X25519KeyExchangeSide,
    extra: &[u8],
) -> bool {
    let shared = Zeroizing::new(x25519(secret, peer));
    if ct_is_zero_key(&shared) {
        /* A shared secret of all zeros means that the peer tried to force the shared secret to a known constant. */
        return false;
    }
    let mut hash = Hash::new(keys.len());
    hash.update(shared.as_ref());
    match side {
        X25519KeyExchangeSide::SERVER => {
            hash.update(public);
            hash.update(peer);
        }
        X25519KeyExchangeSide::CLIENT => {
            hash.update(peer);
            hash.update(public);
        }
        _ => crate::services_assert::not_reached(),
    }
    hash.update(extra);
    hash.finish(keys);
    true
}

#[cfg(test)]
mod tests;

mod ffi;
