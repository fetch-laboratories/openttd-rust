/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Authentication handlers, method fallback, sessions and incremental encryption.
//! Calls are serialized. A server's handler reads its password and its authorized keys from
//! the settings it was given, at each use, since they may change in between; both outlive the
//! handler. No borrow of a setting spans more than the one check that reads it.
#![allow(unsafe_code)]

use crate::byte_strings::array_as_hex;
use crate::debug::debug;
use crate::industrytype::NativeVec;
use crate::network_crypto::{
    NetworkAuthenticationMethod, NetworkAuthenticationMethodMask, RequestResult, ResponseResult,
};
use crate::network_crypto_internal::{
    X25519_KEY_EXCHANGE_MESSAGE_SIZE, X25519_KEY_SIZE, X25519_MAC_SIZE, X25519_NONCE_SIZE,
    X25519DerivedKeys, X25519Key, X25519KeyExchangeMessage, X25519KeyExchangeSide, X25519Mac,
    X25519Nonce, X25519PublicKey, X25519SecretKey, client_to_server, create_random_nonce,
    create_random_secret_key, server_to_client,
};
use crate::network_type::{NetworkAuthorizedKeys, authorized_keys_contain};
use crate::random_func::random_bytes_with_fallback;
use crate::{
    crypto::{self, Aead},
    packet,
};
use openttd_crypto::{Zeroize, Zeroizing};
use std::ptr;

/// `RandomBytesWithFallback`, or a test's fixed bytes: fills the buffer.
pub(crate) type RandomBytes = fn(&mut [u8]);

/// `X25519AuthenticationHandler`: both peers exchange public keys and derive two
/// `BLAKE2b` keys from the shared secret, server public key, client public key and
/// optional password, in that order. The first key encrypts client-to-server
/// traffic; the second encrypts server-to-client traffic.
///
/// The server sends its nonce: admin-protocol clients have many implementations,
/// so the server cannot rely on them to generate a sufficiently good nonce.
/// It generates new keys for each session. The client encrypts eight random bytes
/// with XChaCha20-Poly1305, using its public key as additional authenticated data,
/// and returns its public key, MAC and encrypted message. The server derives the
/// same keys, verifies the MAC and message, then performs the method-specific check.
struct Session {
    secret: X25519SecretKey,
    public: X25519PublicKey,
    exchange_nonce: X25519Nonce,
    keys: X25519DerivedKeys,
    peer: X25519PublicKey,
    encryption_nonce: X25519Nonce,
}
impl Drop for Session {
    fn drop(&mut self) {
        // Ensure the nonce does not get leaked when we are done with it.
        self.encryption_nonce.zeroize();
        // Ensure the key and derived keys do not get leaked when we are done.
        self.peer.zeroize();
        self.keys.zeroize();
        // Ensure the nonce does not get leaked when we are done with it.
        self.exchange_nonce.zeroize();
        self.public.zeroize();
        self.secret.zeroize();
    }
}

/// The original's three single handler classes, one for each authentication method.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// `X25519KeyExchangeOnly{Client,Server}Handler`.
    KeyExchangeOnly,
    /// `X25519PAKE{Client,Server}Handler`.
    Pake,
    /// `X25519AuthorizedKey{Client,Server}Handler`.
    AuthorizedKey,
}

impl Class {
    /// The class's `GetAuthenticationMethod`.
    fn method(self) -> NetworkAuthenticationMethod {
        match self {
            Self::KeyExchangeOnly => NetworkAuthenticationMethod::X25519_KeyExchangeOnly,
            Self::Pake => NetworkAuthenticationMethod::X25519_PAKE,
            Self::AuthorizedKey => NetworkAuthenticationMethod::X25519_AuthorizedKey,
        }
    }
}

struct Single {
    session: Session,
    class: Class,
    server: bool,
    server_password: *const NativeVec<u8>,
    authorized: *const NetworkAuthorizedKeys,
}

/// `CombinedAuthenticationClientHandler` or `CombinedAuthenticationServerHandler`.
struct Combined {
    handlers: Vec<Handler>,
    /// The client's handler chosen by the server's request; a server's current handler is
    /// its last one.
    current: Option<usize>,
    server: bool,
}

impl Combined {
    /// The handler the original's combined handler forwards to.
    fn active(&mut self) -> &mut Handler {
        if self.server {
            self.handlers
                .last_mut()
                .expect("server combined handler has at least one sub-handler")
        } else {
            &mut self.handlers[self
                .current
                .expect("client combined handler selects a sub-handler before forwarding")]
        }
    }
    /// The forwarded-to handler, if any: the original's null tests.
    fn current(&self) -> Option<&Handler> {
        if self.server {
            self.handlers.last()
        } else {
            self.current.map(|i| &self.handlers[i])
        }
    }
}

#[allow(clippy::large_enum_variant)] // Each original single handler embeds fixed key and nonce state.
enum Kind {
    Single(Single),
    Combined(Combined),
}
pub(crate) struct Handler {
    /// `RandomBytesWithFallback`.
    random_bytes: RandomBytes,
    kind: Kind,
}
pub(crate) struct Stream {
    context: Aead,
}

impl Stream {
    /// `NetworkEncryptionHandler::Encrypt`: encrypt the message and then write its MAC.
    /// # Safety
    /// `mac` is writable for the native 16-byte authentication tag.
    pub(crate) unsafe fn encrypt(&mut self, mac: *mut u8, message: &mut [u8]) {
        let tag = self.context.write(message, &[]);
        unsafe { ptr::copy_nonoverlapping(tag.as_ptr(), mac, X25519_MAC_SIZE) };
    }

    /// `NetworkEncryptionHandler::Decrypt`: authenticate and decrypt the message.
    pub(crate) fn decrypt(&mut self, mac: &X25519Mac, message: &mut [u8]) -> bool {
        self.context.read(message, mac, &[])
    }
}

impl Handler {
    unsafe fn single(&self) -> &Single {
        match &self.kind {
            Kind::Single(single) => single,
            Kind::Combined(combined) => unsafe {
                combined
                    .current()
                    .expect("combined handler has an active sub-handler")
                    .single()
            },
        }
    }
    unsafe fn active(owner: *mut Self) -> *mut Self {
        match unsafe { &mut (*owner).kind } {
            Kind::Single(_) => owner,
            Kind::Combined(combined) => unsafe { Self::active(combined.active()) },
        }
    }
    fn name(&self) -> &'static str {
        match &self.kind {
            Kind::Single(single) => match (single.class, single.server) {
                (Class::KeyExchangeOnly, false) => "X25519-KeyExchangeOnly-client",
                (Class::KeyExchangeOnly, true) => "X25519-KeyExchangeOnly-server",
                (Class::Pake, false) => "X25519-PAKE-client",
                (Class::Pake, true) => "X25519-PAKE-server",
                (Class::AuthorizedKey, false) => "X25519-AuthorizedKey-client",
                (Class::AuthorizedKey, true) => "X25519-AuthorizedKey-server",
            },
            Kind::Combined(combined) => combined.current().map_or("Unknown", Self::name),
        }
    }
    /// `GetPeerPublicKey`: the hexadecimal string representation of the peer's public key.
    #[expect(unsafe_code, reason = "reads the live session")]
    pub(crate) fn peer_public_key(&self) -> Vec<u8> {
        // SAFETY: The module's lifetime contract; the borrow ends with the copy.
        array_as_hex(unsafe { &self.single().session.peer })
    }

    pub(crate) fn method(&self) -> NetworkAuthenticationMethod {
        match &self.kind {
            Kind::Single(single) => single.class.method(),
            Kind::Combined(combined) => combined
                .current()
                .map_or(NetworkAuthenticationMethod::End, Self::method),
        }
    }
}

/// The single handler that does the work: the handler itself, or the one its combined
/// handler forwards to.
unsafe fn single_mut<'a>(owner: *mut Handler) -> &'a mut Single {
    match unsafe { &mut (*owner).kind } {
        Kind::Single(single) => single,
        Kind::Combined(combined) => unsafe { single_mut(combined.active()) },
    }
}

fn session_new(secret: &X25519SecretKey, random_bytes: RandomBytes) -> Session {
    let mut session = Session {
        secret: *secret,
        public: crypto::public_key(secret),
        exchange_nonce: [0; X25519_NONCE_SIZE],
        keys: [0; X25519_KEY_SIZE + X25519_KEY_SIZE],
        peer: [0; X25519_KEY_SIZE],
        encryption_nonce: [0; X25519_NONCE_SIZE],
    };
    create_random_nonce(&mut session.exchange_nonce, random_bytes);
    create_random_nonce(&mut session.encryption_nonce, random_bytes);
    session
}

/// Constructor inputs for one original authentication sub-handler.
#[derive(Clone, Copy)]
struct SingleArgs<'a> {
    class: Class,
    server: bool,
    secret: &'a X25519SecretKey,
    server_password: *const NativeVec<u8>,
    authorized: *const NetworkAuthorizedKeys,
}

fn new_single(random_bytes: RandomBytes, args: SingleArgs<'_>) -> Handler {
    let SingleArgs {
        class,
        server,
        secret,
        server_password,
        authorized,
    } = args;
    Handler {
        random_bytes,
        kind: Kind::Single(Single {
            session: session_new(secret, random_bytes),
            class,
            server,
            server_password,
            authorized,
        }),
    }
}

#[expect(unsafe_code, reason = "reads the live handler and its settings")]
unsafe fn can_be_used(owner: *const Handler) -> bool {
    // SAFETY: The caller's contract: a live handler.
    match unsafe { &(*owner).kind } {
        // SAFETY: The settings outlive the handler, and each borrow ends with its test.
        Kind::Single(single) => unsafe {
            match single.class {
                Class::KeyExchangeOnly => true,
                Class::Pake => !(&*single.server_password).is_empty(),
                Class::AuthorizedKey => !(&*single.authorized).is_empty(),
            }
        },
        Kind::Combined(combined) => !combined.handlers.is_empty(),
    }
}

/// Read server key-exchange data. On `AwaitUserInput` the caller asks for the password.
/// # Safety
/// The handler and the packet are live.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_request(
    owner: *mut Handler,
    packet: *mut packet::State,
) -> RequestResult {
    if let Kind::Combined(combined) = unsafe { &mut (*owner).kind } {
        // The packet read touches no handler.
        let method =
            NetworkAuthenticationMethod::from_underlying(unsafe { packet::recv_uint8(packet) });
        let Some(index) = combined
            .handlers
            .iter()
            .position(|handler| handler.method() == method)
        else {
            return RequestResult::Invalid;
        };
        combined.current = Some(index);
        debug!(net, 9, "Received {} authentication request", unsafe {
            (*owner).name()
        });
        let active = unsafe { Handler::active(owner) };
        return unsafe { receive_request(active, packet) };
    }
    if unsafe { (*packet).remaining() } != X25519_KEY_SIZE + X25519_NONCE_SIZE {
        debug!(
            net,
            1, "[crypto] Received auth response of illegal size; authentication aborted."
        );
        return RequestResult::Invalid;
    }
    unsafe {
        let single = single_mut(owner);
        (*packet).recv_bytes(&mut single.session.peer);
        (*packet).recv_bytes(&mut single.session.exchange_nonce);
    }
    // SAFETY: The caller's contract: a live handler and packet.
    if unsafe { single_mut(owner) }.class == Class::Pake {
        RequestResult::AwaitUserInput
    } else {
        RequestResult::ReadyForResponse
    }
}

/// Perform key exchange and fill the outgoing response when it succeeds. Only the password
/// method uses `password`, the one that the user entered.
/// # Safety
/// The handler and the packet are live.
#[expect(unsafe_code, reason = "writes to the live packet")]
pub(crate) unsafe fn send_response(
    owner: *mut Handler,
    packet: *mut packet::State,
    password: &[u8],
) -> bool {
    if matches!(unsafe { &(*owner).kind }, Kind::Combined(_)) {
        debug!(net, 9, "Sending {} authentication response", unsafe {
            (*owner).name()
        });
        // SAFETY: The caller's contract: a live handler and packet.
        return unsafe { send_response(Handler::active(owner), packet, password) };
    }
    let password = if unsafe { (*owner).method() } == NetworkAuthenticationMethod::X25519_PAKE {
        password
    } else {
        &[]
    };
    let valid = unsafe {
        let single = single_mut(owner);
        crypto::exchange(
            &mut single.session.keys,
            &single.session.secret,
            &single.session.public,
            &single.session.peer,
            X25519KeyExchangeSide::CLIENT,
            password,
        )
    };
    if !valid {
        debug!(
            net,
            0, "[crypto] Peer sent an illegal public key; authentication aborted."
        );
        return false;
    }
    let mut message: Zeroizing<X25519KeyExchangeMessage> =
        Zeroizing::new([0; X25519_KEY_EXCHANGE_MESSAGE_SIZE]);
    (unsafe { (*owner).random_bytes })(&mut message[..]);
    unsafe {
        let single = single_mut(owner);
        let mut context = Aead::new(
            client_to_server(&single.session.keys),
            &single.session.exchange_nonce,
        );
        let mac = context.write(message.as_mut(), &single.session.public);
        (*packet).send_bytes(&single.session.public);
        (*packet).send_bytes(&mac);
        (*packet).send_bytes(message.as_ref());
    }
    true
}

/// Read client key-exchange data and check authentication.
/// # Safety
/// The handler, its settings and the packet are live.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_response(
    owner: *mut Handler,
    packet: *mut packet::State,
) -> ResponseResult {
    if let Kind::Combined(combined) = unsafe { &mut (*owner).kind } {
        debug!(
            net,
            9,
            "Receiving {} authentication response",
            combined.current().map_or("Unknown", Handler::name)
        );
        // SAFETY: The caller's contract: a live handler and packet.
        let result = unsafe { receive_response(combined.active(), packet) };
        if result != ResponseResult::NotAuthenticated {
            return result;
        }
        combined.handlers.pop();
        return if combined.handlers.is_empty() {
            ResponseResult::NotAuthenticated
        } else {
            ResponseResult::RetryNextMethod
        };
    }
    let password: &[u8] =
        // SAFETY: The caller's contract: a live handler and packet.
        if unsafe { (*owner).method() } == NetworkAuthenticationMethod::X25519_PAKE {
            // SAFETY: The setting outlives the handler, and nothing stores it before the borrow
            // ends.
            unsafe { &*single_mut(owner).server_password }
        } else {
            &[]
        };
    if unsafe { (*packet).remaining() }
        != X25519_KEY_SIZE + X25519_MAC_SIZE + X25519_KEY_EXCHANGE_MESSAGE_SIZE
    {
        debug!(
            net,
            1, "[crypto] Received auth response of illegal size; authentication aborted."
        );
        return ResponseResult::NotAuthenticated;
    }
    let mut message: Zeroizing<X25519KeyExchangeMessage> =
        Zeroizing::new([0; X25519_KEY_EXCHANGE_MESSAGE_SIZE]);
    let mut mac: X25519Mac = [0; X25519_MAC_SIZE];
    let valid = unsafe {
        let single = single_mut(owner);
        (*packet).recv_bytes(&mut single.session.peer);
        (*packet).recv_bytes(&mut mac);
        (*packet).recv_bytes(message.as_mut());
        crypto::exchange(
            &mut single.session.keys,
            &single.session.secret,
            &single.session.public,
            &single.session.peer,
            X25519KeyExchangeSide::SERVER,
            password,
        )
    };
    if !valid {
        debug!(
            net,
            0, "[crypto] Peer sent an illegal public key; authentication aborted."
        );
        return ResponseResult::NotAuthenticated;
    }
    let valid = unsafe {
        let single = single_mut(owner);
        Aead::new(
            client_to_server(&single.session.keys),
            &single.session.exchange_nonce,
        )
        .read(message.as_mut(), &mac, &single.session.peer)
    };
    if !valid {
        /* The ciphertext and MAC do not match the encryption key. Most likely
         * the password is invalid, or possibly the client has a bug. */
        return ResponseResult::NotAuthenticated;
    }
    if unsafe { (*owner).method() } == NetworkAuthenticationMethod::X25519_AuthorizedKey {
        // SAFETY: The caller's contract: a live handler and packet.
        let single = unsafe { single_mut(owner) };
        let peer = array_as_hex(&single.session.peer);
        // SAFETY: The setting outlives the handler, and nothing stores it before the borrow ends.
        if !authorized_keys_contain(unsafe { &*single.authorized }, &peer) {
            return ResponseResult::NotAuthenticated;
        }
    }
    ResponseResult::Authenticated
}

/// `NetworkAuthenticationClientHandler::Create`, once the secret key is valid: the client's
/// authentication handlers in method order.
pub(crate) fn client_new(random_bytes: RandomBytes, secret: &X25519SecretKey) -> Box<Handler> {
    let handlers = [Class::KeyExchangeOnly, Class::Pake, Class::AuthorizedKey]
        .map(|class| {
            new_single(
                random_bytes,
                SingleArgs {
                    class,
                    server: false,
                    secret,
                    server_password: ptr::null(),
                    authorized: ptr::null(),
                },
            )
        })
        .into();
    Box::new(Handler {
        random_bytes,
        kind: Kind::Combined(Combined {
            handlers,
            current: None,
            server: false,
        }),
    })
}

/// `NetworkAuthenticationServerHandler::Create`: the available server handlers, in the order of
/// the fallback. `password` and `authorized` are settings, or null for a method that the
/// connection does not have.
/// # Safety
/// Both settings outlive the handler.
#[expect(
    unsafe_code,
    reason = "takes the settings that the handler reads later"
)]
pub(crate) unsafe fn server_new(
    random_bytes: RandomBytes,
    password: *const NativeVec<u8>,
    authorized: *const NetworkAuthorizedKeys,
    mask: NetworkAuthenticationMethodMask,
) -> Box<Handler> {
    let mut secret = Zeroizing::new([0; X25519_KEY_SIZE]);
    create_random_secret_key(&mut secret, random_bytes);
    let mut handlers = Vec::new();
    if !password.is_null() && mask.test(NetworkAuthenticationMethod::X25519_PAKE) {
        let handler = new_single(
            random_bytes,
            SingleArgs {
                class: Class::Pake,
                server: true,
                secret: &secret,
                server_password: password,
                authorized: ptr::null(),
            },
        );
        /* Is the handler configured correctly, e.g. does it have a password? */
        // SAFETY: The handler made above, whose settings the caller vouches for.
        if unsafe { can_be_used(&raw const handler) } {
            handlers.push(handler);
        }
    }
    if !authorized.is_null() && mask.test(NetworkAuthenticationMethod::X25519_AuthorizedKey) {
        let handler = new_single(
            random_bytes,
            SingleArgs {
                class: Class::AuthorizedKey,
                server: true,
                secret: &secret,
                server_password: ptr::null(),
                authorized,
            },
        );
        /* Is the handler configured correctly, e.g. does it have a password? */
        // SAFETY: The handler made above, whose settings the caller vouches for.
        if unsafe { can_be_used(&raw const handler) } {
            handlers.push(handler);
        }
    }
    if handlers.is_empty() && mask.test(NetworkAuthenticationMethod::X25519_KeyExchangeOnly) {
        /* Fall back to the plain handler when neither passwords nor authorized
         * keys are configured. */
        handlers.push(new_single(
            random_bytes,
            SingleArgs {
                class: Class::KeyExchangeOnly,
                server: true,
                secret: &secret,
                server_password: ptr::null(),
                authorized: ptr::null(),
            },
        ));
    }
    Box::new(Handler {
        random_bytes,
        kind: Kind::Combined(Combined {
            handlers,
            current: None,
            server: true,
        }),
    })
}

// Exports for C++'s handler of an admin. Success values are 0-or-1 u8 (#644).

/// [`server_new`] with the system's entropy.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports the shim under its C name")]
pub(crate) unsafe extern "C" fn openttd_rust_auth_server_new(
    password: *const NativeVec<u8>,
    authorized: *const NetworkAuthorizedKeys,
    mask: u16,
) -> *mut Handler {
    let mask = NetworkAuthenticationMethodMask::from_base(mask);
    // SAFETY: The caller's contract: both settings outlive the handler.
    Box::into_raw(unsafe { server_new(random_bytes_with_fallback, password, authorized, mask) })
}
/// Release the original handler owner and its destruction-time wipes.
/// # Safety
/// `owner` is live, uniquely owned and was allocated by its constructor.
pub(crate) unsafe fn destroy_handler(owner: *mut Handler) {
    unsafe {
        drop(Box::from_raw(owner));
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_auth_handler_destroy(owner: *mut Handler) {
    unsafe {
        destroy_handler(owner);
    }
}
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_auth_handler_name(
    owner: *const Handler,
    size: *mut usize,
) -> *const u8 {
    let name = unsafe { (*owner).name() };
    unsafe {
        *size = name.len();
    }
    name.as_ptr()
}
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_auth_handler_can_be_used(owner: *const Handler) -> u8 {
    u8::from(unsafe { can_be_used(owner) })
}
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_auth_handler_receive_response(
    owner: *mut Handler,
    packet: *mut packet::State,
) -> u8 {
    unsafe { receive_response(owner, packet).to_underlying() }
}
/// Send the active server request, with its method prefix for combined handlers.
/// # Safety
/// The handler and the packet are live.
pub(crate) unsafe fn send_request(owner: *mut Handler, packet: *mut packet::State) {
    if matches!(unsafe { &(*owner).kind }, Kind::Combined(_)) {
        unsafe {
            debug!(net, 9, "Sending {} authentication request", (*owner).name());
            (*packet).send_uint8((*owner).method().to_underlying());
        }
    }
    unsafe {
        let active = Handler::active(owner);
        let session = &single_mut(active).session;
        (*packet).send_bytes(&session.public);
        (*packet).send_bytes(&session.exchange_nonce);
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_auth_handler_send_request(
    owner: *mut Handler,
    packet: *mut packet::State,
) {
    unsafe { send_request(owner, packet) }
}
/// Send the active session nonce to enable encryption.
/// # Safety
/// The handler and the packet are live.
pub(crate) unsafe fn send_enable(owner: *mut Handler, packet: *mut packet::State) {
    unsafe {
        let session = &single_mut(Handler::active(owner)).session;
        (*packet).send_bytes(&session.encryption_nonce);
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_auth_handler_send_enable(
    owner: *mut Handler,
    packet: *mut packet::State,
) {
    unsafe { send_enable(owner, packet) }
}
/// Read the active session nonce for enabling encryption.
/// # Safety
/// The handler and the packet are live.
pub(crate) unsafe fn receive_enable(owner: *mut Handler, packet: *mut packet::State) -> bool {
    unsafe {
        let session = &mut single_mut(Handler::active(owner)).session;
        (*packet).recv_bytes(&mut session.encryption_nonce) == X25519_NONCE_SIZE
    }
}

/// The two ends of an encryption with a fixed key, for the socket that a test sends to.
#[cfg(test)]
pub(crate) fn test_streams() -> [*mut Stream; 2] {
    std::array::from_fn(|_| new_stream(&X25519Key::default(), &X25519Nonce::default()))
}

/// `X25519EncryptionHandler`: a stream over one derived key and the nonce.
fn new_stream(key: &X25519Key, nonce: &X25519Nonce) -> *mut Stream {
    Box::into_raw(Box::new(Stream {
        context: Aead::new(key, nonce),
    }))
}

/// `CreateClientToServerEncryptionHandler`: a stream over the client-to-server key.
/// `owner` is a live handler, as this module's lifetime contract states.
pub(crate) fn create_client_to_server_encryption_handler(owner: *const Handler) -> *mut Stream {
    let session = unsafe { &(*owner).single().session };
    new_stream(client_to_server(&session.keys), &session.encryption_nonce)
}

/// `CreateServerToClientEncryptionHandler`: a stream over the server-to-client key.
/// `owner` is a live handler, as this module's lifetime contract states.
pub(crate) fn create_server_to_client_encryption_handler(owner: *const Handler) -> *mut Stream {
    let session = unsafe { &(*owner).single().session };
    new_stream(server_to_client(&session.keys), &session.encryption_nonce)
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_auth_create_client_to_server_encryption_handler(
    owner: *const Handler,
) -> *mut Stream {
    create_client_to_server_encryption_handler(owner)
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_auth_create_server_to_client_encryption_handler(
    owner: *const Handler,
) -> *mut Stream {
    create_server_to_client_encryption_handler(owner)
}

/// Release the original stream owner and its destruction-time wipes.
/// # Safety
/// `owner` is live, uniquely owned and was allocated by its constructor.
pub(crate) unsafe fn destroy_stream(owner: *mut Stream) {
    unsafe {
        drop(Box::from_raw(owner));
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_auth_stream_destroy(owner: *mut Stream) {
    unsafe {
        destroy_stream(owner);
    }
}

#[cfg(test)]
mod evidence_tests;

#[cfg(test)]
mod tests {
    use super::{
        Class, Handler, NativeVec, NetworkAuthorizedKeys, SingleArgs, client_new, new_single,
        receive_request, receive_response, send_request, send_response, server_new,
    };
    use crate::network_config::COMPAT_MTU;
    use crate::network_crypto::{NetworkAuthenticationMethodMask, RequestResult, ResponseResult};
    use crate::network_crypto_internal::X25519_KEY_SIZE;
    use crate::packet;
    use std::ptr;

    fn random(bytes: &mut [u8]) {
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = i.to_le_bytes()[0].wrapping_mul(37).wrapping_add(11);
        }
    }
    extern "C" fn check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        panic!("a native assertion failed");
    }

    /// The server's request and the client's response with this password, until the server's
    /// answer. `between` runs before the server reads the response.
    #[expect(unsafe_code, reason = "drives the test's own handlers")]
    fn exchange(
        server: &mut Handler,
        client: &mut Handler,
        password: &[u8],
        between: impl FnOnce(),
    ) -> (RequestResult, ResponseResult) {
        let mut socket = crate::network_core::NetworkSocketHandler::new();
        let mut request = packet::State::new(COMPAT_MTU, &raw mut socket);
        let mut response = packet::State::new(COMPAT_MTU, &raw mut socket);
        // SAFETY: The caller's handlers, and packets and a socket that outlive the exchange.
        unsafe {
            send_request(server, &raw mut request);
            let asked = receive_request(client, &raw mut request);
            assert!(send_response(client, &raw mut response, password));
            between();
            (asked, receive_response(server, &raw mut response))
        }
    }

    /// Upstream `Authentication_PAKE` sections on the single PAKE handlers, including the
    /// empty server password that the production server factory never offers.
    fn pake(server: &[u8], client: &[u8]) -> ResponseResult {
        let server_password = NativeVec::from_vec(server.to_vec());
        let new = |is_server: bool, secret: u8| -> Handler {
            new_single(
                random,
                SingleArgs {
                    class: Class::Pake,
                    server: is_server,
                    secret: &[secret; X25519_KEY_SIZE],
                    server_password: &raw const server_password,
                    authorized: ptr::null(),
                },
            )
        };
        let (asked, result) = exchange(&mut new(true, 1), &mut new(false, 2), client, || ());
        assert!(asked == RequestResult::AwaitUserInput);
        result
    }

    #[test]
    fn pake_handlers_match_upstream_sections() {
        crate::services_assert::isolate_test!(isolate_test_check, check);
        assert!(pake(b"", b"") == ResponseResult::Authenticated);
        assert!(pake(b"sikrit", b"sikrit") == ResponseResult::Authenticated);
        assert!(pake(b"sikrit", b"secret") == ResponseResult::NotAuthenticated);
        assert!(pake(b"", b"secret") == ResponseResult::NotAuthenticated);
    }

    /// The handler reads its settings when the response arrives, not when it was created.
    #[test]
    #[expect(unsafe_code, reason = "changes the test's own settings")]
    fn a_setting_that_changes_after_the_request_counts() {
        crate::services_assert::isolate_test!(isolate_test_check, check);
        let mask = NetworkAuthenticationMethodMask::from_base(7);
        let secret = [2; X25519_KEY_SIZE];
        let password = &raw mut *crate::test_kit::leak_mut(NativeVec::from_vec(b"old".to_vec()));
        // SAFETY: The settings live as long as the test.
        let mut server = unsafe { server_new(random, password, ptr::null(), mask) };
        let mut client = client_new(random, &secret);
        let result = exchange(&mut server, &mut client, b"new", || {
            // SAFETY: The test's own setting, which nothing borrows between the two packets.
            unsafe { *password = NativeVec::from_vec(b"new".to_vec()) };
        });
        assert!(result == (RequestResult::AwaitUserInput, ResponseResult::Authenticated));

        let key = |hex: Vec<u8>| NativeVec::from_vec(vec![NativeVec::from_vec(hex)]);
        let keys: *mut NetworkAuthorizedKeys =
            &raw mut *crate::test_kit::leak_mut(key(b"another key".to_vec()));
        // SAFETY: The settings live as long as the test.
        let mut server = unsafe { server_new(random, ptr::null(), keys, mask) };
        // The comparison ignores the case.
        let public = crate::byte_strings::array_as_hex(&crate::crypto::public_key(&secret));
        let result = exchange(&mut server, &mut client, b"", || {
            // SAFETY: As above.
            unsafe { *keys = key(public.to_ascii_lowercase()) };
        });
        assert!(
            result
                == (
                    RequestResult::ReadyForResponse,
                    ResponseResult::Authenticated
                )
        );
        // SAFETY: The settings live as long as the test.
        let mut server = unsafe { server_new(random, ptr::null(), keys, mask) };
        let result = exchange(&mut server, &mut client, b"", || {
            // SAFETY: As above.
            unsafe { *keys = key(b"another key".to_vec()) };
        });
        assert!(
            result
                == (
                    RequestResult::ReadyForResponse,
                    ResponseResult::NotAuthenticated
                )
        );
    }
}
