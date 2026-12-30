/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Authentication/key-exchange vocabulary from `network/network_crypto.h`.
//! The server selects available key-exchange-only, password-authenticated (PAKE)
//! or authorized-key methods. Password requests use an asynchronous user callback;
//! the other methods can respond immediately. Failed authorized keys may fall back
//! to the password method. After authentication, the server can signal upgrading
//! the connection to encryption with the shared secret.
use crate::auth::RandomBytes;
use crate::byte_strings::{array_as_hex, hex_as_array};
use crate::debug::debug;
use crate::industrytype::NativeVec;
use crate::network_crypto_internal::{X25519_KEY_SIZE, X25519SecretKey, create_random_secret_key};
use openttd_crypto::{Zeroize as _, Zeroizing};

/* The length of the hexadecimal representation of a X25519 key must fit in the key length. */
const _: () = assert!(crate::network_config::NETWORK_SECRET_KEY_LENGTH > X25519_KEY_SIZE * 2);
const _: () = assert!(crate::network_type::NETWORK_PUBLIC_KEY_LENGTH > X25519_KEY_SIZE * 2);

/// The authentication method from `network_crypto.h`, retaining every byte.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct NetworkAuthenticationMethod(u8);
crate::enum_type::impl_underlying!(NetworkAuthenticationMethod, u8);

impl NetworkAuthenticationMethod {
    /// No authentication, only X25519 key exchange; unsupported for admin connections.
    pub(crate) const X25519_KeyExchangeOnly: Self = Self(0);
    /// Authentication using X25519 password-authenticated key agreement.
    pub(crate) const X25519_PAKE: Self = Self(1);
    /// Authentication using X25519 key exchange and authorized keys.
    pub(crate) const X25519_AuthorizedKey: Self = Self(2);
    /// Must ALWAYS be at the end of the list.
    pub(crate) const End: Self = Self(3);
}

/// Original `EnumBitSet<NetworkAuthenticationMethod, uint16_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct NetworkAuthenticationMethodMask(u16);
crate::strong_typedef_type::impl_base!(NetworkAuthenticationMethodMask, u16; from_base);

impl NetworkAuthenticationMethodMask {
    /// Every method, the original's default argument.
    pub(crate) const ALL: Self = Self(0b111);

    /// `EnumBitSet::Test` for an authentication method.
    pub(crate) fn test(self, method: NetworkAuthenticationMethod) -> bool {
        crate::bitmath_func::has_bit(self.0, method.0)
    }
}

/// `NetworkAuthenticationClientHandler::RequestResult`, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct RequestResult(u8);
crate::enum_type::impl_underlying!(RequestResult, u8; to_underlying);

impl RequestResult {
    /// We requested user input and must wait for it.
    pub(crate) const AwaitUserInput: Self = Self(0);
    /// No user input is needed; respond to the server immediately.
    pub(crate) const ReadyForResponse: Self = Self(1);
    /// The received request is invalid.
    pub(crate) const Invalid: Self = Self(2);
}

/// `NetworkAuthenticationServerHandler::ResponseResult`, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ResponseResult(u8);
crate::enum_type::impl_underlying!(ResponseResult, u8; to_underlying);

impl ResponseResult {
    /// The client authenticated successfully.
    pub(crate) const Authenticated: Self = Self(0);
    /// All authentications for this handler are exhausted.
    pub(crate) const NotAuthenticated: Self = Self(1);
    /// The client failed, but another method remains to try.
    pub(crate) const RetryNextMethod: Self = Self(2);
}

/// `NetworkAuthenticationClientHandler::EnsureValidSecretKeyAndUpdatePublicKey` of the settings'
/// key pair, with the secret key that `Create` makes its handler of.
#[expect(unsafe_code, reason = "borrows the settings' key pair")]
pub(crate) fn ensure_valid_secret_key_and_update_public_key() -> Zeroizing<X25519SecretKey> {
    let network = &crate::settings_type::settings_client().network;
    // SAFETY: Two live settings, which nothing else reaches until the call returns.
    let (secret_key, public_key) = unsafe {
        (
            &mut *network.client_secret_key.as_ptr(),
            &mut *network.client_public_key.as_ptr(),
        )
    };
    get_valid_secret_key_and_update_public_key(
        crate::random_func::random_bytes_with_fallback,
        secret_key,
        public_key,
    )
}

/// `X25519AuthorizedKeyClientHandler::GetValidSecretKeyAndUpdatePublicKey`: get the secret key from
/// the given string. If that is not a valid secret key, then create a new one. Furthermore update
/// the public key so it matches with the secret key.
/// - `secret_key`: the secret key to read/update.
/// - `public_key`: the public key to update.
///
/// Returns the valid secret key.
fn get_valid_secret_key_and_update_public_key(
    random_bytes: RandomBytes,
    secret_key: &mut NativeVec<u8>,
    public_key: &mut NativeVec<u8>,
) -> Zeroizing<X25519SecretKey> {
    let mut key = Zeroizing::new([0; X25519_KEY_SIZE]);
    if !hex_as_array(secret_key, &mut key[..]) {
        if secret_key.is_empty() {
            debug!(net, 3, "[crypto] Creating a new random key");
        } else {
            debug!(
                net,
                0, "[crypto] Found invalid secret key, creating a new random key"
            );
        }
        create_random_secret_key(&mut key, random_bytes);
        *secret_key = NativeVec::from_vec(array_as_hex(&key[..]));
    }

    let mut public = crate::crypto::public_key(&key);
    *public_key = NativeVec::from_vec(array_as_hex(&public));
    public.zeroize();
    key
}

#[cfg(test)]
mod tests {
    use super::{NativeVec, get_valid_secret_key_and_update_public_key};

    fn random(bytes: &mut [u8]) {
        bytes.fill(0xAB);
    }

    /// A valid key stays as it is written and gets its public key. An empty and an invalid one
    /// are replaced, each with its own line.
    #[test]
    fn a_secret_key_is_kept_or_replaced() {
        crate::debug::tests::take();
        let run = |secret: &[u8]| {
            let mut secret = NativeVec::from_vec(secret.to_vec());
            let mut public = NativeVec::from_vec(b"old".to_vec());
            let key = get_valid_secret_key_and_update_public_key(random, &mut secret, &mut public);
            let lines: Vec<_> = crate::debug::tests::take()
                .into_iter()
                .map(|(_, level, line)| (level, String::from_utf8(line).unwrap()))
                .collect();
            (*key, secret.to_vec(), public.to_vec(), lines)
        };
        let line = |level, text: &str| vec![(level, format!("[crypto] {text}"))];

        // The first iteration of RFC 7748, 5.2: the scalar 9 on the base point.
        let nine = b"0900000000000000000000000000000000000000000000000000000000000000";
        let (key, secret, public, lines) = run(nine);
        assert_eq!((key[0], key[31]), (9, 0));
        assert_eq!(secret, nine);
        assert_eq!(
            public,
            b"422C8E7A6227D7BCA1350B3E2BB7279F7897B87BB6854B783C60E80311AE3079"
        );
        assert_eq!(lines, []);

        for (secret, lines) in [
            (&b""[..], line(3, "Creating a new random key")),
            (
                &nine[..63],
                line(0, "Found invalid secret key, creating a new random key"),
            ),
        ] {
            let (key, replaced, public, printed) = run(secret);
            assert_eq!(key, [0xAB; 32]);
            assert_eq!(replaced, b"AB".repeat(32));
            assert_eq!(
                public,
                crate::byte_strings::array_as_hex(&crate::crypto::public_key(&key))
            );
            assert_eq!(printed, lines);
        }
    }
}
