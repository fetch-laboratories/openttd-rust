/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/host.cpp`: functions related to getting host specific data (IPs).
//!
//! Safety contract: the broadcast list is filled once at startup and then used by the game loop
//! only, which the game-state mutex serializes. The system's interface list is read between the
//! calls that make and free it. Each `SAFETY` line below cites this contract.

use crate::address::NetworkAddress;
use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::network_config::NETWORK_DEFAULT_PORT;
use crate::os_abstraction::int_size_of;

/// `_broadcast_list`: list of broadcast addresses.
static BROADCAST_LIST: GameState<Vec<NetworkAddress>> = GameState::new(Vec::new());

/// Add `addr` to the list unless it is there.
fn add(broadcast: &mut Vec<NetworkAddress>, mut addr: NetworkAddress) {
    if !broadcast.iter_mut().any(|elem| elem.matches(&mut addr)) {
        broadcast.push(addr);
    }
}

/// `NetworkFindBroadcastIPsInternal`: internal implementation for finding the broadcast IPs.
#[cfg(windows)]
#[expect(unsafe_code, reason = "system calls over local buffers")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's cast of the size to `DWORD`"
)]
fn network_find_broadcast_ips_internal(broadcast: &mut Vec<NetworkAddress>) {
    use crate::os_abstraction::Socket;
    use crate::os_abstraction::system::{AF_INET, SOCK_DGRAM, sockaddr};
    use windows_sys::Win32::Networking::WinSock::{
        IFF_BROADCAST, IFF_LOOPBACK, INTERFACE_INFO, SOCKADDR_IN, WSAEFAULT, WSAGetLastError,
        WSAIoctl,
    };
    /// `_IOR('t', 127, u_long)`, which the bindings leave out.
    const SIO_GET_INTERFACE_LIST: u32 = 0x4004_747F;

    let sock = Socket::open(AF_INET, SOCK_DGRAM, 0);
    if sock == Socket::INVALID_SOCKET {
        return;
    }

    let mut ifos = vec![INTERFACE_INFO::default(); 2];

    loop {
        let mut len = 0;
        // SAFETY: The module's contract; `ifos` is writable for the size given.
        let result = unsafe {
            WSAIoctl(
                sock.raw(),
                SIO_GET_INTERFACE_LIST,
                std::ptr::null(),
                0,
                ifos.as_mut_ptr().cast(),
                size_of_val(ifos.as_slice()) as u32,
                &raw mut len,
                std::ptr::null_mut(),
                None,
            )
        };
        if result == 0 {
            ifos.truncate(len as usize / size_of::<INTERFACE_INFO>());
            break;
        }
        // SAFETY: The module's contract; the call takes nothing.
        if unsafe { WSAGetLastError() } != WSAEFAULT {
            sock.close();
            return;
        }
        ifos.resize(ifos.len() * 2, INTERFACE_INFO::default());
    }

    for ifo in &ifos {
        if ifo.iiFlags & IFF_LOOPBACK != 0 {
            continue;
        }
        if ifo.iiFlags & IFF_BROADCAST == 0 {
            continue;
        }

        // SAFETY: Plain data that the system wrote, or zeros, whichever member is read.
        let addr = unsafe {
            /* iiBroadcast is unusable, because it always seems to be set to 255.255.255.255. */
            let mut address: SOCKADDR_IN = ifo.iiAddress.AddressIn;
            address.sin_addr.S_un.S_addr |= !ifo.iiNetmask.AddressIn.sin_addr.S_un.S_addr;
            NetworkAddress::from_sockaddr((&raw const address).cast(), int_size_of::<sockaddr>())
        };
        add(broadcast, addr);
    }

    sock.close();
}

/// `NetworkFindBroadcastIPsInternal`: internal implementation for finding the broadcast IPs.
#[cfg(unix)]
#[expect(unsafe_code, reason = "walks the system's interface list")]
fn network_find_broadcast_ips_internal(broadcast: &mut Vec<NetworkAddress>) {
    let mut ifap = std::ptr::null_mut();
    // SAFETY: The module's contract; each entry and address of the list lives until `freeifaddrs`,
    // and an `AF_INET` address has the size of `sockaddr`.
    unsafe {
        if libc::getifaddrs(&raw mut ifap) != 0 {
            return;
        }

        let mut next = ifap;
        while let Some(ifa) = next.as_ref() {
            next = ifa.ifa_next;
            if ifa.ifa_flags & libc::IFF_BROADCAST.cast_unsigned() == 0 {
                continue;
            }
            // `ifa_broadaddr`.
            let Some(broadaddr) = ifa.ifa_ifu.as_ref() else {
                continue;
            };
            if i32::from(broadaddr.sa_family) != libc::AF_INET {
                continue;
            }

            let addr = NetworkAddress::from_sockaddr(ifa.ifa_ifu, int_size_of::<libc::sockaddr>());
            add(broadcast, addr);
        }
        libc::freeifaddrs(ifap);
    }
}

/// `NetworkFindBroadcastIPs`: find the IPv4 broadcast addresses; IPv6 uses a completely different
/// strategy for broadcasting.
fn network_find_broadcast_ips(broadcast: &mut Vec<NetworkAddress>) {
    network_find_broadcast_ips_internal(broadcast);

    /* Now display to the debug all the detected ips */
    debug!(net, 3, "Detected broadcast addresses:");
    for (i, addr) in broadcast.iter_mut().enumerate() {
        addr.set_port(NETWORK_DEFAULT_PORT);
        debug!(net, 3, "  {}) {}", i, Bytes(addr.get_hostname()));
    }
}

/// `NetworkFindBroadcastIPs(&_broadcast_list)` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_find_broadcast_ips() {
    // SAFETY: The module's contract; nothing below reaches the list again.
    network_find_broadcast_ips(unsafe { &mut *BROADCAST_LIST.get() });
}

/// `_broadcast_list` for C++, which walks it in place: its first element, and its size in `count`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_broadcast_list(count: &mut usize) -> *mut NetworkAddress {
    // SAFETY: The module's contract; the borrow ends with the call.
    let broadcast = unsafe { &mut *BROADCAST_LIST.get() };
    *count = broadcast.len();
    broadcast.as_mut_ptr()
}
