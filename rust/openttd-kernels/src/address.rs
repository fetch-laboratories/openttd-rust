/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/address.h`/`.cpp`: wrapper for network addresses.
//!
//! Safety contract: an address passed to the system is one the system itself wrote, or one whose
//! family and port the original's constructor set, in a buffer as large as `sockaddr_storage`.
//! An `addrinfo` list is read between its `getaddrinfo` and `freeaddrinfo` only. C++ passes each
//! export a live, initialized record that nothing else borrows for the call. Each `SAFETY` line
//! below cites this contract.

use crate::company_type::CompanyID;
use crate::consumer::SeparatorUsage;
use crate::debug::{Bytes, debug, format};
use crate::industrytype::NativeVec;
use crate::network_config::NETWORK_HOSTNAME_LENGTH;
use crate::network_internal::{parse_company_from_connection_string, parse_full_connection_string};
use crate::os_abstraction::{
    NetworkError, Socket, gai_strerror, int_size_of, set_no_delay, set_non_blocking,
    set_reuse_port, system,
};
use crate::services::ByteSpan;
use crate::services_assert::{native_assert, not_reached};
use crate::stdio::until_nul;
use openttd_core::string_consumer::StringConsumer;
use std::cmp::Ordering;
use std::convert::Infallible;
use std::ffi::{CStr, c_int, c_void};
use std::mem::offset_of;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::{Duration, Instant};
use system::{
    AF_INET, AF_INET6, AF_UNSPEC, AI_ADDRCONFIG, AI_PASSIVE, SOCK_DGRAM, SOCK_STREAM, addrinfo,
    sockaddr, sockaddr_in, sockaddr_in6, sockaddr_storage,
};

/// The storage of a `sockaddr_storage`, in words of its strictest alignment.
type Storage = [u64; 16];
const _: () = assert!(size_of::<Storage>() == size_of::<sockaddr_storage>());
const _: () = assert!(align_of::<Storage>() >= align_of::<sockaddr_storage>());

/// The port's place, which both families share.
const PORT: usize = offset_of!(sockaddr_in, sin_port);
const _: () = assert!(PORT == offset_of!(sockaddr_in6, sin6_port));
const _: () = assert!(offset_of!(sockaddr_storage, ss_family) == 0);

crate::abi::shared_records! {
    fn abi_record;
    /// `NetworkAddress`: wrapper for (un)resolved network addresses; there's no reason to
    /// transform a numeric IP to a string and then back again to pass it to functions. It
    /// furthermore allows easier delaying of the hostname lookup.
    #[derive(Clone, Debug)]
    "OpenTTDNetworkAddress" ["network_address"] => pub struct NetworkAddress {
        /// The hostname. Unless it is empty its bytes end in a NUL, which C++'s `c_str()` needs
        /// and `NetworkAddress::hostname` leaves out.
        pub hostname: NativeVec<u8> => "RustVector<uint8_t>",
        /// The length of the resolved address.
        pub address_length: i32,
        /// The resolved address: the system's `sockaddr_storage`.
        pub address: Storage => "sockaddr_storage",
        /// Whether the address has been (tried to be) resolved.
        pub resolved: bool,
    }
    /// An element of a [`SocketList`].
    #[derive(Debug)]
    "OpenTTDSocketListEntry" ["socket_list"] => pub struct SocketListEntry {
        /// The socket.
        pub first: Socket => "SOCKET",
        /// The address it is bound to.
        pub second: NetworkAddress => "NetworkAddress",
    }
}

/// `SocketList`: type for a mapping between address and socket, in ascending order of the
/// sockets.
pub(crate) type SocketList = NativeVec<SocketListEntry>;

/// `address_length` as the `size_t` of a copy or comparison.
#[expect(
    clippy::cast_sign_loss,
    reason = "the original converts the `int`, which is never negative"
)]
const fn byte_count(address_length: c_int) -> usize {
    address_length as usize
}

/// `sockets[first] = second`.
fn insert_or_assign(sockets: &mut SocketList, first: Socket, second: NetworkAddress) {
    match sockets.binary_search_by_key(&first, |entry| entry.first) {
        Ok(index) => sockets[index].second = second,
        Err(index) => sockets.insert(index, SocketListEntry { first, second }),
    }
}

/// The result of one `getaddrinfo`, freed when dropped.
pub(crate) struct AddrInfo(*mut addrinfo);

impl AddrInfo {
    /// `getaddrinfo(hostname, port_name, &hints, &ai)`, or its error. `hostname` and `port_name`
    /// each end in a NUL.
    #[expect(
        unsafe_code,
        reason = "a system call over local strings and a local result"
    )]
    pub(crate) fn lookup(
        hostname: Option<&CStr>,
        port_name: &CStr,
        (family, socktype, flags): (c_int, c_int, c_int),
    ) -> Result<Self, c_int> {
        let mut ai = std::ptr::null_mut();
        // SAFETY: The module's contract; zero is a valid value of each field of `addrinfo`, and
        // both strings end in a NUL.
        let e = unsafe {
            let mut hints: addrinfo = std::mem::zeroed();
            hints.ai_family = family;
            hints.ai_flags = flags;
            hints.ai_socktype = socktype;
            system::getaddrinfo(
                hostname.map_or(std::ptr::null(), CStr::as_ptr).cast(),
                port_name.as_ptr().cast(),
                &raw const hints,
                &raw mut ai,
            )
        };
        if e == 0 { Ok(Self(ai)) } else { Err(e) }
    }

    /// Each entry of the list.
    #[expect(unsafe_code, reason = "walks the system's linked list")]
    pub(crate) fn iter(&self) -> impl Iterator<Item = &addrinfo> {
        // SAFETY: The module's contract; `self` keeps the list for the borrows.
        std::iter::successors(unsafe { self.0.as_ref() }, |runp| unsafe {
            runp.ai_next.as_ref()
        })
    }
}

impl Drop for AddrInfo {
    #[expect(unsafe_code, reason = "frees the system's linked list")]
    fn drop(&mut self) {
        // SAFETY: The list of a lookup that succeeded, freed once.
        unsafe { system::freeaddrinfo(self.0) };
    }
}

/// An entry of a lookup's result, copied out of the system's list, so that it can go to another
/// thread.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AddrInfoEntry {
    /// `ai_family`.
    pub(crate) ai_family: c_int,
    /// `ai_socktype`.
    pub(crate) ai_socktype: c_int,
    /// `ai_protocol`.
    pub(crate) ai_protocol: c_int,
    /// What `ai_addr` points to.
    address: Storage,
    /// `ai_addrlen`.
    address_length: c_int,
}

impl AddrInfoEntry {
    /// The entry `runp` of the system's list.
    pub(crate) fn new(runp: &addrinfo) -> Self {
        let resolved = address_of(runp);
        Self {
            ai_family: runp.ai_family,
            ai_socktype: runp.ai_socktype,
            ai_protocol: runp.ai_protocol,
            address: resolved.address,
            address_length: resolved.address_length,
        }
    }

    /// `NetworkAddress(ai_addr, ai_addrlen)`.
    pub(crate) fn network_address(&self) -> NetworkAddress {
        NetworkAddress {
            hostname: NativeVec::new(),
            address_length: self.address_length,
            address: self.address,
            resolved: self.address_length != 0,
        }
    }
}

/// The address of `runp`.
#[expect(unsafe_code, reason = "reads the address the system's entry points to")]
fn address_of(runp: &addrinfo) -> NetworkAddress {
    // SAFETY: The module's contract; the entry's address is readable for its length.
    unsafe { NetworkAddress::from_sockaddr(runp.ai_addr, system::entry_length(runp)) }
}

/// Whether the first `cidr` bits of two addresses in network order are the same: the loop of
/// `NetworkAddress::IsInNetmask` over their words.
fn matches_prefix(ip: &[u8], mask: &[u8], mut cidr: c_int) -> bool {
    let (ip, _) = ip.as_chunks();
    let (mask, _) = mask.as_chunks();
    for (ip, mask) in ip.iter().zip(mask) {
        if cidr <= 0 {
            break;
        }
        let bits = if cidr >= 32 {
            u32::MAX
        } else {
            u32::MAX << (32 - cidr)
        };
        if u32::from_be_bytes(*mask) & bits != u32::from_be_bytes(*ip) & bits {
            return false;
        }

        cidr -= 32;
    }

    true
}

/// `NetworkAddress::Resolve`'s warning is shown once in a process.
static RESOLVE_TIMEOUT_ERROR_MESSAGE_SHOWN: AtomicBool = AtomicBool::new(false);

impl Default for NetworkAddress {
    /// `NetworkAddress()`.
    fn default() -> Self {
        Self::new(b"", 0, AF_UNSPEC)
    }
}

impl NetworkAddress {
    /// Create a network address based on a resolved IP and port: `NetworkAddress(address,
    /// address_length)`.
    ///
    /// # Safety
    /// `address` is readable for `address_length` bytes, at most those of `sockaddr_storage`.
    #[expect(
        unsafe_code,
        reason = "copies an address of the length the system gives"
    )]
    pub(crate) unsafe fn from_sockaddr(address: *const sockaddr, address_length: c_int) -> Self {
        let mut storage: Storage = [0; 16];
        // SAFETY: The caller's contract; `storage` has the size of `sockaddr_storage`.
        unsafe {
            std::ptr::copy_nonoverlapping(
                address.cast::<u8>(),
                (&raw mut storage).cast::<u8>(),
                byte_count(address_length),
            );
        }
        Self {
            hostname: NativeVec::new(),
            address_length,
            address: storage,
            resolved: address_length != 0,
        }
    }

    /// Create a network address based on a unresolved host, port and address family:
    /// `NetworkAddress(hostname, port, family)`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original assigns the `int` to `ss_family`"
    )]
    pub(crate) fn new(hostname: &[u8], port: u16, family: c_int) -> Self {
        let mut result = Self {
            hostname: NativeVec::new(),
            address_length: 0,
            address: [0; 16],
            resolved: false,
        };
        result.set_hostname(match hostname {
            [b'[', hostname @ .., b']'] => hostname,
            _ => hostname,
        });
        result.bytes_mut()[..2].copy_from_slice(&(family as u16).to_ne_bytes());
        result.set_port(port);
        result
    }

    /// The bytes of the address.
    #[expect(unsafe_code, reason = "views initialized words as bytes")]
    fn bytes(&self) -> &[u8; size_of::<Storage>()] {
        // SAFETY: Every byte of the words is initialized, and bytes need no alignment.
        unsafe { &*(&raw const self.address).cast() }
    }

    /// The bytes of the address, to write.
    #[expect(unsafe_code, reason = "views initialized words as bytes")]
    fn bytes_mut(&mut self) -> &mut [u8; size_of::<Storage>()] {
        // SAFETY: As `bytes`; every value of the bytes is one of the words.
        unsafe { &mut *(&raw mut self.address).cast() }
    }

    /// The bytes of the address in its internal representation, looking it up if that has not been
    /// tried: what `GetAddress` points to, `GetAddressLength` long.
    pub(crate) fn get_address_bytes(&mut self) -> &[u8] {
        let length = byte_count(self.get_address_length());
        &self.bytes()[..length]
    }

    /// The address as the system takes it.
    fn as_sockaddr(&self) -> *const sockaddr {
        (&raw const self.address).cast()
    }

    /// `ss_family` of the address as it is, without a lookup.
    pub(crate) fn ss_family(&self) -> c_int {
        let bytes = self.bytes();
        c_int::from(u16::from_ne_bytes([bytes[0], bytes[1]]))
    }

    /// `hostname`, without its NUL.
    fn hostname(&self) -> &[u8] {
        self.hostname.split_last().map_or(&[], |(_, name)| name)
    }

    /// `this->hostname = hostname`.
    fn set_hostname(&mut self, hostname: &[u8]) {
        self.hostname = if hostname.is_empty() {
            NativeVec::new()
        } else {
            NativeVec::from_vec([hostname, b"\0"].concat())
        };
    }

    /// `GetHostname`: get the hostname; in case it wasn't given the IPv4 dotted representation
    /// is given.
    #[expect(unsafe_code, reason = "a system call over a local buffer")]
    pub(crate) fn get_hostname(&mut self) -> &[u8] {
        if self.hostname.is_empty() && self.ss_family() != AF_UNSPEC {
            native_assert!(self.address_length != 0);
            let mut buffer = [0_u8; NETWORK_HOSTNAME_LENGTH];
            // SAFETY: The module's contract; the buffer is writable for its length, and there is
            // none for the service.
            unsafe {
                system::getnameinfo(
                    self.as_sockaddr(),
                    system::socklen(self.address_length),
                    buffer.as_mut_ptr().cast(),
                    int_size_of::<[u8; NETWORK_HOSTNAME_LENGTH]>().cast_unsigned(),
                    std::ptr::null_mut(),
                    0,
                    system::NI_NUMERICHOST,
                );
            }
            self.set_hostname(until_nul(&buffer));
        }
        self.hostname()
    }

    /// `GetPort`: get the port.
    pub(crate) fn get_port(&self) -> u16 {
        match self.ss_family() {
            AF_UNSPEC | AF_INET | AF_INET6 => {
                let bytes = self.bytes();
                u16::from_be_bytes([bytes[PORT], bytes[PORT + 1]])
            }
            _ => not_reached(),
        }
    }

    /// `SetPort`: set the port.
    pub(crate) fn set_port(&mut self, port: u16) {
        match self.ss_family() {
            AF_UNSPEC | AF_INET | AF_INET6 => {
                self.bytes_mut()[PORT..PORT + 2].copy_from_slice(&port.to_be_bytes());
            }
            _ => not_reached(),
        }
    }

    /// `GetAddressAsString`: get the address as a string, e.g. 127.0.0.1:12345. `with_family`
    /// says whether to add the family (e.g. `IPvX`).
    pub(crate) fn get_address_as_string(&mut self, with_family: bool) -> Vec<u8> {
        self.get_address();
        let family = self.ss_family();
        let port = self.get_port();
        let hostname = Bytes(self.get_hostname());
        /* The formatting string of an address for a given family. */
        match (family, with_family) {
            (AF_INET, true) => format(format_args!("{hostname}:{port} (IPv4)")),
            (AF_INET6, true) => format(format_args!("[{hostname}]:{port} (IPv6)")),
            (AF_INET6, false) => format(format_args!("[{hostname}]:{port}")),
            (_, true) => format(format_args!("{hostname}:{port} (IPv?)")),
            (_, false) => format(format_args!("{hostname}:{port}")),
        }
    }

    /// `GetAddress`: get the address in its internal representation, looking it up if that has
    /// not been tried; the record's `address` holds it.
    pub(crate) fn get_address(&mut self) {
        if !self.resolved {
            /* Here we try to resolve a network address. We use SOCK_STREAM as
             * socket type because some stupid OSes, like Solaris, cannot be
             * bothered to implement the specifications and allow '0' as value
             * that means "don't care whether it is SOCK_STREAM or SOCK_DGRAM".
             */
            self.resolve(self.ss_family(), SOCK_STREAM, AI_ADDRCONFIG, None);
            self.resolved = true;
        }
    }

    /// `GetAddressLength`: get the (valid) length of the address.
    pub(crate) fn get_address_length(&mut self) -> c_int {
        /* Resolve it if we didn't do it already */
        self.get_address();
        self.address_length
    }

    /// `IsFamily`: checks of this address is of the given family.
    pub(crate) fn is_family(&mut self, family: c_int) -> bool {
        if !self.resolved {
            // Unlike `get_address`, this leaves the address unresolved, to be looked up again.
            self.resolve(family, SOCK_STREAM, AI_ADDRCONFIG, None);
        }
        self.ss_family() == family
    }

    /// `IsInNetmask`: checks whether this IP address is contained by the given netmask, in CIDR
    /// notation. A netmask without /n assumes all bits need to match.
    pub(crate) fn is_in_netmask(&mut self, netmask: &[u8]) -> bool {
        /* Resolve it if we didn't do it already */
        self.get_address();

        let mut cidr: c_int = if self.ss_family() == AF_INET { 32 } else { 128 };

        let mut consumer = StringConsumer::new(netmask);
        /* Check for CIDR separator */
        let mut mask_address = Self::new(
            consumer.read_until_char(b'/', SeparatorUsage::SKIP_ONE_SEPARATOR),
            0,
            self.ss_family(),
        );
        if mask_address.get_address_length() == 0 {
            return false;
        }

        if consumer.any_bytes_left() {
            // Where the original reads its default, `cidr`, this reads zero: neither changes it.
            let Ok(tmp_cidr) = consumer.read_integer_base::<c_int, _>(10, |message| {
                debug!(misc, 0, "{}", Bytes(&message));
                Ok::<(), Infallible>(())
            });

            /* Invalid CIDR, treat as single host */
            if tmp_cidr > 0 && tmp_cidr < cidr {
                cidr = tmp_cidr;
            }
        }

        let ip = match self.ss_family() {
            AF_INET => offset_of!(sockaddr_in, sin_addr),
            AF_INET6 => offset_of!(sockaddr_in6, sin6_addr),
            _ => not_reached(),
        };
        matches_prefix(&self.bytes()[ip..], &mask_address.bytes()[ip..], cidr)
    }

    /// `CompareTo`: compare the address of this class with the address of another.
    fn compare_to(&mut self, address: &mut Self) -> Ordering {
        let length = self.get_address_length();
        length
            .cmp(&address.get_address_length())
            .then_with(|| self.ss_family().cmp(&address.ss_family()))
            .then_with(|| {
                self.bytes()[..byte_count(length)].cmp(&address.bytes()[..byte_count(length)])
            })
            .then_with(|| self.get_port().cmp(&address.get_port()))
    }

    /// `operator ==`: compare the address of this class with the address of another; true if
    /// both match.
    pub(crate) fn matches(&mut self, address: &mut Self) -> bool {
        self.compare_to(address) == Ordering::Equal
    }

    /// `Resolve`: resolve this address into a socket.
    ///
    /// Without `sockets` (the original's `ResolveLoopProc`) this takes the first entry as its own
    /// address. With them (`ListenLoopProc`) it adds a listening socket for each entry.
    /// - `family`: the type of 'protocol' (IPv4, IPv6)
    /// - `socktype`: the type of socket (TCP, UDP, etc)
    /// - `flags`: the flags to send to getaddrinfo
    /// - `sockets`: the list of sockets to add the sockets to
    fn resolve(
        &mut self,
        family: c_int,
        socktype: c_int,
        flags: c_int,
        sockets: Option<&mut SocketList>,
    ) {
        let port = self.get_port();
        let port_name = std::ffi::CString::new(port.to_string()).expect("digits hold no NUL");

        /* Setting both hostname to nullptr and port to 0 is not allowed.
         * As port 0 means bind to any port, the other must mean that
         * we want to bind to 'all' IPs. */
        let hostname: &[u8] = if self.hostname.is_empty() && self.address_length == 0 && port == 0 {
            let fam = match self.ss_family() {
                AF_UNSPEC => family,
                fam => fam,
            };
            if fam == AF_INET {
                b"0.0.0.0\0"
            } else {
                b"::\0"
            }
        } else {
            &self.hostname
        };
        // The name ends at its first NUL, as `c_str()` did; an empty one is none.
        let name = CStr::from_bytes_until_nul(hostname).ok();

        let start = Instant::now();
        let ai = AddrInfo::lookup(name, &port_name, (family, socktype, flags));
        let duration = start.elapsed();
        if duration >= Duration::from_secs(5)
            && !RESOLVE_TIMEOUT_ERROR_MESSAGE_SHOWN.load(AtomicOrdering::Relaxed)
        {
            debug!(
                net,
                0,
                "getaddrinfo for hostname \"{}\", port {}, address family {} and socket type {} took {} seconds",
                Bytes(hostname.split_last().map_or(&[], |(_, name)| name)),
                port,
                address_family_as_string(family),
                socket_type_as_string(socktype),
                duration.as_secs()
            );
            debug!(
                net,
                0,
                "  this is likely an issue in the DNS name resolver's configuration causing it to time out"
            );
            RESOLVE_TIMEOUT_ERROR_MESSAGE_SHOWN.store(true, AtomicOrdering::Relaxed);
        }

        let ai = match ai {
            Ok(ai) => ai,
            Err(e) => {
                if sockets.is_some() {
                    debug!(
                        net,
                        0,
                        "getaddrinfo for hostname \"{}\", port {}, address family {} and socket type {} failed: {}",
                        Bytes(self.hostname()),
                        port,
                        address_family_as_string(family),
                        socket_type_as_string(socktype),
                        Bytes(&gai_strerror(e))
                    );
                }
                return;
            }
        };

        let Some(sockets) = sockets else {
            /* We just want the first 'entry'. */
            if let Some(runp) = ai.iter().next() {
                native_assert!(size_of::<Storage>() >= byte_count(system::entry_length(runp)));
                let resolved = address_of(runp);
                self.address_length = resolved.address_length;
                let length = byte_count(resolved.address_length);
                self.bytes_mut()[..length].copy_from_slice(&resolved.bytes()[..length]);
            }
            return;
        };
        for runp in ai.iter() {
            /* When we are binding to multiple sockets, make sure we do not
             * connect to one with exactly the same address twice. That's
             * of course totally unneeded ;) */
            let mut address = address_of(runp);
            if sockets
                .iter_mut()
                .any(|entry| entry.second.matches(&mut address))
            {
                continue;
            }
            let sock = listen_loop_proc(runp);
            if sock == Socket::INVALID_SOCKET {
                continue;
            }
            insert_or_assign(sockets, sock, address);
        }
    }

    /// `Listen`: make the given socket listen.
    /// - `socktype`: the type of socket (TCP, UDP, etc)
    /// - `sockets`: the list of sockets to add the sockets to
    pub(crate) fn listen(&mut self, socktype: c_int, sockets: &mut SocketList) {
        const FLAGS: c_int = AI_ADDRCONFIG | AI_PASSIVE;

        /* Setting both hostname to "" and port to 0 is not allowed.
         * As port 0 means bind to any port, the other must mean that
         * we want to bind to 'all' IPs. */
        if self.address_length == 0
            && self.ss_family() == AF_UNSPEC
            && self.hostname.is_empty()
            && self.get_port() == 0
        {
            self.resolve(AF_INET, socktype, FLAGS, Some(&mut *sockets));
            self.resolve(AF_INET6, socktype, FLAGS, Some(sockets));
        } else {
            self.resolve(AF_UNSPEC, socktype, FLAGS, Some(sockets));
        }
    }
}

/// `ListenLoopProc`: helper function to resolve a listening. Returns the opened socket or
/// `INVALID_SOCKET`.
#[expect(
    unsafe_code,
    reason = "system calls over the address of the system's entry"
)]
fn listen_loop_proc(runp: &addrinfo) -> Socket {
    let address = address_of(runp).get_address_as_string(true);

    let sock = Socket::open(runp.ai_family, runp.ai_socktype, runp.ai_protocol);
    if sock == Socket::INVALID_SOCKET {
        let mut error = NetworkError::get_last();
        debug!(
            net,
            0,
            "Could not create {} {} socket: {}",
            socket_type_as_string(runp.ai_socktype),
            address_family_as_string(runp.ai_family),
            Bytes(error.as_string())
        );
        return Socket::INVALID_SOCKET;
    }

    if runp.ai_socktype == SOCK_STREAM && !set_no_delay(sock) {
        debug!(
            net,
            1,
            "Setting no-delay mode failed: {}",
            Bytes(NetworkError::get_last().as_string())
        );
    }

    if !set_reuse_port(sock) {
        debug!(
            net,
            0,
            "Setting reuse-address mode failed: {}",
            Bytes(NetworkError::get_last().as_string())
        );
    }

    if runp.ai_family == AF_INET6 && !sock.set_option(system::IPPROTO_IPV6, system::IPV6_V6ONLY, 1)
    {
        debug!(
            net,
            3,
            "Could not disable IPv4 over IPv6: {}",
            Bytes(NetworkError::get_last().as_string())
        );
    }

    let length = system::socklen(system::entry_length(runp));
    // SAFETY: The module's contract; the entry's address is readable for its length.
    if unsafe { system::bind(sock.raw(), runp.ai_addr, length) } != 0 {
        debug!(
            net,
            0,
            "Could not bind socket on {}: {}",
            Bytes(&address),
            Bytes(NetworkError::get_last().as_string())
        );
        sock.close();
        return Socket::INVALID_SOCKET;
    }

    // SAFETY: The module's contract; the call takes no pointer.
    if runp.ai_socktype != SOCK_DGRAM && unsafe { system::listen(sock.raw(), 1) } != 0 {
        debug!(
            net,
            0,
            "Could not listen on socket: {}",
            Bytes(NetworkError::get_last().as_string())
        );
        sock.close();
        return Socket::INVALID_SOCKET;
    }

    /* Connection succeeded */

    if !set_non_blocking(sock) {
        debug!(
            net,
            0,
            "Setting non-blocking mode failed: {}",
            Bytes(NetworkError::get_last().as_string())
        );
    }

    debug!(net, 3, "Listening on {}", Bytes(&address));
    sock
}

/// `SocketTypeAsString`: convert the socket type into a string; only works for `SOCK_STREAM` and
/// `SOCK_DGRAM`.
pub(crate) fn socket_type_as_string(socktype: c_int) -> &'static str {
    match socktype {
        SOCK_STREAM => "tcp",
        SOCK_DGRAM => "udp",
        _ => "unsupported",
    }
}

/// `AddressFamilyAsString`: convert the address family into a string; only works for `AF_INET`,
/// `AF_INET6` and `AF_UNSPEC`.
pub(crate) fn address_family_as_string(family: c_int) -> &'static str {
    match family {
        AF_UNSPEC => "either IPv4 or IPv6",
        AF_INET => "IPv4",
        AF_INET6 => "IPv6",
        _ => "unsupported",
    }
}

/// The address that `name_of`, `getpeername` or `getsockname` for a socket, stores, or an empty
/// one and a message that says `whose` it is.
#[expect(unsafe_code, reason = "reads the address a system call wrote")]
fn address_from(
    whose: &str,
    name_of: impl FnOnce(*mut sockaddr, &mut system::socklen_t) -> c_int,
) -> NetworkAddress {
    let mut addr: Storage = [0; 16];
    let mut addr_len = system::socklen(int_size_of::<Storage>());
    if name_of((&raw mut addr).cast(), &mut addr_len) != 0 {
        debug!(
            net,
            0,
            "Failed to get address of the {}: {}",
            whose,
            Bytes(NetworkError::get_last().as_string())
        );
        return NetworkAddress::default();
    }
    // SAFETY: The module's contract; the length is that of the address in the buffer.
    unsafe { NetworkAddress::from_sockaddr((&raw const addr).cast(), system::length(addr_len)) }
}

/// `GetPeerAddress`: get the peer address of a socket as `NetworkAddress`.
#[expect(unsafe_code, reason = "a system call over a buffer of the caller")]
pub(crate) fn get_peer_address(sock: Socket) -> NetworkAddress {
    address_from("peer", |addr, addr_len| {
        // SAFETY: The module's contract; `addr` is writable for `addr_len` bytes.
        unsafe { system::getpeername(sock.raw(), addr, addr_len) }
    })
}

/// `GetSockAddress`: get the local address of a socket as `NetworkAddress`.
#[expect(unsafe_code, reason = "a system call over a buffer of the caller")]
fn get_sock_address(sock: Socket) -> NetworkAddress {
    address_from("socket", |addr, addr_len| {
        // SAFETY: The module's contract; `addr` is writable for `addr_len` bytes.
        unsafe { system::getsockname(sock.raw(), addr, addr_len) }
    })
}

/// `accept(ls, ...)`: the socket of a connection that waits at a listening socket, and its peer;
/// `None` for `INVALID_SOCKET`.
#[expect(unsafe_code, reason = "a system call over local buffers")]
pub(crate) fn accept(ls: Socket) -> Option<(Socket, NetworkAddress)> {
    let mut sin: Storage = [0; 16];
    let mut sin_len = system::socklen(int_size_of::<Storage>());
    // SAFETY: The module's contract; `sin` is writable for `sin_len` bytes.
    let s = unsafe { ls.accept((&raw mut sin).cast(), &mut sin_len) };
    if s == Socket::INVALID_SOCKET {
        return None;
    }
    // SAFETY: As above; the length is that of the address in the buffer.
    let address =
        unsafe { NetworkAddress::from_sockaddr((&raw const sin).cast(), system::length(sin_len)) };
    Some((s, address))
}

/// `recvfrom(sock, buffer, ...)` into `buffer`: the call's result, on -1 of which the system's last
/// error is the call's, and the sender.
#[expect(unsafe_code, reason = "a system call over local buffers")]
pub(crate) fn receive_from(sock: Socket, buffer: &mut [u8]) -> (isize, NetworkAddress) {
    let mut addr: Storage = [0; 16];
    let mut addr_len = system::socklen(int_size_of::<Storage>());
    // SAFETY: The module's contract; `addr` is writable for `addr_len` bytes.
    let nbytes = unsafe { sock.recv_from(buffer, (&raw mut addr).cast(), &mut addr_len) };
    if nbytes <= 0 {
        return (nbytes, NetworkAddress::default());
    }
    // SAFETY: As above; the length is that of the address in the buffer.
    let sender = unsafe {
        NetworkAddress::from_sockaddr((&raw const addr).cast(), system::length(addr_len))
    };
    (nbytes, sender)
}

/// `ServerAddressType`: types of server addresses we know. Sorting will prefer entries at the top
/// of this list above ones at the bottom.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ServerAddressType(u8);
crate::enum_type::impl_underlying!(ServerAddressType, u8; to_underlying);

impl ServerAddressType {
    /// Server-address is based on an hostname:port.
    pub(crate) const SERVER_ADDRESS_DIRECT: Self = Self(0);
    /// Server-address is based on an invite code.
    pub(crate) const SERVER_ADDRESS_INVITE_CODE: Self = Self(1);
}

/// `ServerAddress`: address to a game server. This generalises addresses which are based on
/// different identifiers.
#[derive(Debug)]
pub(crate) struct ServerAddress {
    /// The type of this `ServerAddress`.
    pub(crate) r#type: ServerAddressType,
    /// The connection string for this `ServerAddress`.
    pub(crate) connection_string: Vec<u8>,
}

impl ServerAddress {
    /// `Parse`: convert a string containing either "hostname", "hostname:port" or invite code to
    /// a `ServerAddress`, where the string can be postfixed with "#company" to indicate the
    /// requested company.
    /// - `connection_string`: the string to parse.
    /// - `default_port`: the default port to set port to if not in `connection_string`.
    /// - `company_id`: the company variable to set iff indicated.
    pub(crate) fn parse(
        connection_string: &[u8],
        default_port: u16,
        company_id: Option<&mut CompanyID>,
    ) -> Self {
        if connection_string.starts_with(b"+") {
            let invite_code = parse_company_from_connection_string(connection_string, company_id);
            return Self {
                r#type: ServerAddressType::SERVER_ADDRESS_INVITE_CODE,
                connection_string: invite_code.to_vec(),
            };
        }

        let mut port = default_port;
        let ip = parse_full_connection_string(connection_string, &mut port, company_id);
        Self {
            r#type: ServerAddressType::SERVER_ADDRESS_DIRECT,
            connection_string: format(format_args!("{}:{}", Bytes(ip), port)),
        }
    }
}

/// `NetworkAddress(hostname, port, family)` for C++, stored in `address`, which holds none yet.
///
/// # Safety
/// The module's contract, and `hostname` is readable.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_network_address_new(
    address: &mut NetworkAddress,
    hostname: ByteSpan,
    port: u16,
    family: c_int,
) {
    // SAFETY: The caller's contract.
    *address = NetworkAddress::new(unsafe { hostname.bytes() }, port, family);
}

/// `NetworkAddress(const NetworkAddress &)` for C++, stored in `address`, which holds none yet.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_address_copy(
    address: &mut NetworkAddress,
    other: &NetworkAddress,
) {
    *address = other.clone();
}

/// `NetworkAddress::~NetworkAddress` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_address_free(address: &mut NetworkAddress) {
    drop(std::mem::take(&mut address.hostname));
}

/// `NetworkAddress::GetHostname` for C++; the record's `hostname` holds it.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_address_get_hostname(address: &mut NetworkAddress) {
    address.get_hostname();
}

/// `NetworkAddress::GetAddressAsString` for C++, appended to `text`.
///
/// # Safety
/// The module's contract, and `text` is a live `std::string`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_network_address_as_string(
    address: &mut NetworkAddress,
    with_family: bool,
    text: *mut c_void,
) {
    let string = address.get_address_as_string(with_family);
    // SAFETY: The caller's contract.
    unsafe { crate::string_services::append(text, &string) };
}

/// `NetworkAddress::GetAddress` for C++; the record's `address` holds it.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_address_get_address(address: &mut NetworkAddress) {
    address.get_address();
}

/// `NetworkAddress::GetPort` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_address_get_port(address: &NetworkAddress) -> u16 {
    address.get_port()
}

/// `NetworkAddress::SetPort` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_address_set_port(address: &mut NetworkAddress, port: u16) {
    address.set_port(port);
}

/// `NetworkAddress::IsFamily` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_address_is_family(
    address: &mut NetworkAddress,
    family: c_int,
) -> u8 {
    u8::from(address.is_family(family))
}

/// `NetworkAddress::IsInNetmask` for C++.
///
/// # Safety
/// The module's contract, and `netmask` is readable.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_network_address_is_in_netmask(
    address: &mut NetworkAddress,
    netmask: ByteSpan,
) -> u8 {
    // SAFETY: The caller's contract.
    u8::from(address.is_in_netmask(unsafe { netmask.bytes() }))
}

/// `NetworkAddress::Listen` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_address_listen(
    address: &mut NetworkAddress,
    socktype: c_int,
    sockets: &mut SocketList,
) {
    address.listen(socktype, sockets);
}

/// `NetworkAddress::SocketTypeAsString` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_socket_type_as_string(socktype: c_int) -> ByteSpan {
    ByteSpan::of(socket_type_as_string(socktype).as_bytes())
}

/// `NetworkAddress::AddressFamilyAsString` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_address_family_as_string(family: c_int) -> ByteSpan {
    ByteSpan::of(address_family_as_string(family).as_bytes())
}

/// `NetworkAddress::GetPeerAddress` for C++, stored in `address`, which holds none yet.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_get_peer_address(sock: Socket, address: &mut NetworkAddress) {
    *address = get_peer_address(sock);
}

/// `NetworkAddress::GetSockAddress` for C++, stored in `address`, which holds none yet.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_get_sock_address(sock: Socket, address: &mut NetworkAddress) {
    *address = get_sock_address(sock);
}

/// `SocketList::clear` and its destructor for C++; closes no socket.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_socket_list_clear(sockets: &mut SocketList) {
    drop(std::mem::take(sockets));
}

/// `ServerAddress::Parse` for C++: returns the type, and appends the connection string to
/// `resolved`. `company_id` may be null.
///
/// # Safety
/// `connection_string` is readable, and `resolved` is a live `std::string` outside it.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_server_address_parse(
    connection_string: ByteSpan,
    default_port: u16,
    company_id: Option<&mut CompanyID>,
    resolved: *mut c_void,
) -> u8 {
    // SAFETY: The caller's contract.
    let connection_string = unsafe { connection_string.bytes() };
    let address = ServerAddress::parse(connection_string, default_port, company_id);
    // SAFETY: As above.
    unsafe { crate::string_services::append(resolved, &address.connection_string) };
    address.r#type.to_underlying()
}

#[cfg(test)]
mod tests;
