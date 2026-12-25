/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of addresses against the original's answers, and of listening against `std::net`.

use super::{
    NetworkAddress, ServerAddress, SocketList, get_peer_address, get_sock_address, insert_or_assign,
};
use crate::company_type::CompanyID;
use crate::debug::tests::take;
use crate::os_abstraction::SOCKET;
use crate::os_abstraction::system::{
    AF_INET, AF_INET6, AF_UNSPEC, SOCK_STREAM, sockaddr, sockaddr_in6,
};
use std::io::ErrorKind;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

/// Winsock, which each process starts itself.
fn start() {
    assert_eq!(
        crate::network_core::openttd_rust_network_core_initialize(),
        1
    );
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("ASCII")
}

/// Every line of `cases.txt`, which holds the original's answers.
#[test]
fn addresses_and_connection_strings_are_the_originals() {
    start();
    take();
    let (mut addresses, mut servers) = (0, 0);
    for line in include_str!("cases.txt").lines() {
        let fields: Vec<&str> = line.split('|').collect();
        let number = |field: usize| fields[field].parse::<u16>().expect("a number");
        match fields[0] {
            "address" => {
                addresses += 1;
                let new = || NetworkAddress::new(fields[1].as_bytes(), number(2), AF_UNSPEC);
                assert_eq!(
                    [
                        text(&new().get_address_as_string(true)),
                        text(&new().get_address_as_string(false)),
                        text(new().get_hostname()),
                        &new().get_port().to_string(),
                        &u8::from(new().is_in_netmask(fields[3].as_bytes())).to_string(),
                    ],
                    fields[4..],
                    "{line}"
                );
            }
            "server" => {
                servers += 1;
                let mut company = CompanyID::from_base(7);
                let address =
                    ServerAddress::parse(fields[1].as_bytes(), number(2), Some(&mut company));
                assert_eq!(
                    [
                        &address.r#type.to_underlying().to_string(),
                        text(&address.connection_string),
                        &company.base().to_string(),
                    ],
                    fields[3..],
                    "{line}"
                );
            }
            comment => assert!(comment.starts_with('#'), "{line}"),
        }
    }
    assert_eq!((addresses, servers), (21, 34));
}

/// An address of the words `segments`, as the system gives it, without a lookup.
#[expect(
    unsafe_code,
    reason = "builds the system's address record from its bytes"
)]
fn ipv6(segments: [u16; 8], port: u16) -> NetworkAddress {
    let mut bytes = [0_u8; size_of::<sockaddr_in6>()];
    bytes[..2].copy_from_slice(&(AF_INET6 as u16).to_ne_bytes());
    bytes[2..4].copy_from_slice(&port.to_be_bytes());
    for (to, segment) in bytes[8..24].chunks_exact_mut(2).zip(segments) {
        to.copy_from_slice(&segment.to_be_bytes());
    }
    // SAFETY: The bytes are readable for their length, that of the address.
    unsafe { NetworkAddress::from_sockaddr(bytes.as_ptr().cast::<sockaddr>(), bytes.len() as i32) }
}

/// The texts are `getnameinfo`'s: an address compatible with IPv4 ends in its dotted form, which
/// `std::net` prints as `::102:304`.
#[test]
fn an_ipv6_address_prints_as_the_system_does() {
    start();
    for (segments, expected) in [
        ([0, 0, 0, 0, 0, 0, 0, 1], "[::1]:3979 (IPv6)"),
        ([0, 0, 0, 0, 0, 0, 0x102, 0x304], "[::1.2.3.4]:3979 (IPv6)"),
        (
            [0x2001, 0xDB8, 0, 0, 0, 0, 0, 0xAB],
            "[2001:db8::ab]:3979 (IPv6)",
        ),
        ([0; 8], "[::]:3979 (IPv6)"),
    ] {
        let mut address = ipv6(segments, 3979);
        assert_eq!(text(&address.get_address_as_string(true)), expected);
    }
}

/// The words of two IPv6 addresses compare one by one, under the part of the mask that covers
/// each. The mask is given as an address, since a lookup of its text depends on the machine.
#[test]
fn an_ipv6_mask_covers_whole_words_and_a_part() {
    use super::matches_prefix;
    let ip = [
        0x2001, 0xDB8, 0x1234, 0x5678, 0x9ABC, 0xDEF0, 0x1122, 0x3344,
    ];
    for (word, bit, cidr, expected) in [
        (7, 0x0001, 128, false),
        (7, 0x0001, 127, true),
        (7, 0x0002, 127, false),
        (4, 0x8000, 64, true),
        (4, 0x8000, 65, false),
        (3, 0x0001, 64, false),
        (2, 0x0100, 40, false),
        (2, 0x0080, 40, true),
        (0, 0x8000, 1, false),
        (0, 0x4000, 1, true),
    ] {
        let mut mask = ip;
        mask[word] ^= bit;
        let (ip, mask) = (ipv6(ip, 1), ipv6(mask, 2));
        assert_eq!(
            matches_prefix(&ip.bytes()[8..], &mask.bytes()[8..], cidr),
            expected,
            "word {word}, bit {bit:#x}, /{cidr}"
        );
    }
}

/// A failed lookup marks the address as resolved, so that it is not tried again; `IsFamily` does
/// not.
#[test]
fn only_get_address_remembers_a_failed_lookup() {
    start();
    let mut address = NetworkAddress::new(b"::1", 1, AF_INET);
    assert!(!address.is_family(AF_INET6));
    assert!(!address.resolved);
    assert_eq!(address.get_address_length(), 0);
    assert!(address.resolved);
    // Without a family the same name, which the record still holds, would be found.
    assert_eq!(address.get_hostname(), b"::1");
    // An empty name and no port stand for every address during the lookup only.
    let mut any = NetworkAddress::new(b"", 0, AF_INET);
    any.get_address();
    assert!(any.hostname.is_empty());
    assert_eq!(any.get_hostname(), b"0.0.0.0");
}

/// `accept`, as the callers of the list do it: the peer, or `None` when it would block.
#[expect(unsafe_code, reason = "a system call without buffers")]
fn accept(sock: SOCKET) -> Option<NetworkAddress> {
    #[cfg(unix)]
    use libc::accept;
    #[cfg(windows)]
    use windows_sys::Win32::Networking::WinSock::accept;
    // SAFETY: A null address asks for none.
    let peer = unsafe { accept(sock.raw(), std::ptr::null_mut(), std::ptr::null_mut()) };
    if peer == SOCKET::INVALID_SOCKET.raw() {
        let error = crate::os_abstraction::NetworkError::get_last();
        assert!(error.would_block(), "{error:?}");
        return None;
    }
    let peer = SOCKET::from_raw(peer);
    let address = get_peer_address(peer);
    peer.close();
    Some(address)
}

/// The listening sockets of the list take a client of `std::net`, without blocking; a second call
/// adds nothing for an address in the list.
#[test]
fn listening_sockets_accept_without_blocking_and_are_not_doubled() {
    start();
    take();
    // The system's choice of a free port, which another process could take only now.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("a free port")
        .port();
    let mut address = NetworkAddress::new(b"127.0.0.1", port, AF_UNSPEC);
    let mut sockets = SocketList::new();
    address.listen(SOCK_STREAM, &mut sockets);
    address.listen(SOCK_STREAM, &mut sockets);
    assert_eq!(sockets.len(), 1);
    let expected = format!("127.0.0.1:{port} (IPv4)");
    assert_eq!(
        take(),
        [(
            String::from("net"),
            3,
            format!("Listening on {expected}").into_bytes()
        )]
    );

    let sock = sockets[0].first;
    assert_eq!(
        text(&sockets[0].second.get_address_as_string(true)),
        expected
    );
    assert_eq!(
        text(&get_sock_address(sock).get_address_as_string(true)),
        expected
    );
    assert!(accept(sock).is_none());

    let client = TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port))).expect("a client");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut peer = loop {
        if let Some(peer) = accept(sock) {
            break peer;
        }
        assert!(Instant::now() < deadline, "no client came");
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(
        text(&peer.get_address_as_string(false)),
        client.local_addr().expect("a local address").to_string()
    );

    sock.close();
    let refused = TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port)));
    assert_eq!(
        refused.expect_err("the socket is closed").kind(),
        ErrorKind::ConnectionRefused
    );
}

/// A socket that names no connection has no peer: the address is empty, and the message says so.
#[test]
fn a_socket_without_a_peer_gives_an_empty_address() {
    start();
    take();
    let sock = SOCKET::open(AF_INET, SOCK_STREAM, 0);
    let mut address = get_peer_address(sock);
    sock.close();
    assert_eq!(address.get_hostname(), b"");
    let lines = take();
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0]
            .2
            .starts_with(b"Failed to get address of the peer: ")
    );
}

/// The list is a map in the order of its sockets: an element of a socket it holds is replaced.
#[test]
fn the_socket_list_is_ordered_by_socket() {
    let mut sockets = SocketList::new();
    for (sock, port) in [(5, 1), (3, 2), (9, 3), (5, 4)] {
        insert_or_assign(
            &mut sockets,
            SOCKET::from_raw(sock),
            NetworkAddress::new(b"", port, AF_INET),
        );
    }
    let elements: Vec<_> = sockets
        .iter()
        .map(|entry| (entry.first.raw(), entry.second.get_port()))
        .collect();
    assert_eq!(elements, [(3, 2), (5, 4), (9, 3)]);
}
