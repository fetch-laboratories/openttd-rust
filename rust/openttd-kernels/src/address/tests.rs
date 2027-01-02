/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of addresses against the original's answers, and of listening against `std::net`.

use super::{
    NetworkAddress, ServerAddress, SocketList, get_peer_address, get_sock_address, insert_or_assign,
};
use crate::company_type::CompanyID;
use crate::debug::tests::take;
use crate::os_abstraction::system::{
    self as system, AF_INET, AF_INET6, AF_UNSPEC, AI_ADDRCONFIG, AI_PASSIVE, SOCK_DGRAM,
    SOCK_STREAM, addrinfo, sockaddr_in6,
};
use crate::os_abstraction::{Socket, int_size_of};
use std::io::ErrorKind;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

/// Winsock, which each process starts itself.
fn start() {
    assert!(crate::network_core::network_core_initialize());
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
fn ipv6(segments: [u16; 8], port: u16) -> NetworkAddress {
    let mut address = NetworkAddress::new(b"", port, AF_INET6);
    let bytes = segments.map(u16::to_be_bytes);
    address.bytes_mut()[8..24].copy_from_slice(bytes.as_flattened());
    address.address_length = int_size_of::<sockaddr_in6>();
    address.resolved = true;
    address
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
    let mut address = NetworkAddress::new(b"::1", 1, AF_UNSPEC);
    assert!(!address.is_family(AF_INET));
    assert!(!address.resolved);
    let mut address = NetworkAddress::new(b"::1", 1, AF_INET);
    assert_eq!(address.get_address_length(), 0);
    assert!(address.resolved);
    assert_eq!(address.get_hostname(), b"::1");
    // An empty name and no port stand for every address during the lookup only.
    let mut any = NetworkAddress::new(b"", 0, AF_INET);
    any.get_address();
    assert!(any.hostname.is_empty());
    assert_eq!(any.get_hostname(), b"0.0.0.0");
}

/// The peer of a connection that waits, which this closes, or `None` when the call would block.
fn accept_peer(sock: Socket) -> Option<NetworkAddress> {
    let Some((peer, mut address)) = super::accept(sock) else {
        let error = crate::os_abstraction::NetworkError::get_last();
        assert!(error.would_block(), "{error:?}");
        return None;
    };
    assert!(address.matches(&mut get_peer_address(peer)));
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
    assert!(accept_peer(sock).is_none());

    let client = TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port))).expect("a client");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut peer = loop {
        if let Some(peer) = accept_peer(sock) {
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
    let sock = Socket::open(AF_INET, SOCK_STREAM, 0);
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
            Socket::numbered(sock),
            NetworkAddress::new(b"", port, AF_INET),
        );
    }
    let elements: Vec<_> = sockets
        .iter()
        .map(|entry| (entry.first.raw(), entry.second.get_port()))
        .collect();
    assert_eq!(elements, [(3, 2), (5, 4), (9, 3)]);
}

type NetmaskCase<'a> = (&'a [u8], &'a [(&'a [u8], bool)]);

const IPV6_NETMASK_CASES: [NetmaskCase<'static>; 5] = [
    (
        b"::1",
        &[
            (b"::/1", true),
            (b"::1", true),
            (b"::/64", true),
            (b"::/127", true),
            (b"2001:db8::/32", false),
            (b"2001:db8::/33", false),
            (b"fe80::/10", false),
            (b"8000::/1", false),
            (b"1.2.3.4", false),
        ],
    ),
    (
        b"::1.2.3.4",
        &[
            (b"::/1", true),
            (b"::1", false),
            (b"::/64", true),
            (b"::/127", false),
            (b"2001:db8::/32", false),
            (b"8000::/1", false),
            (b"1.2.3.4", false),
        ],
    ),
    (
        b"2001:db8::ab",
        &[
            (b"::/1", true),
            (b"::1", false),
            (b"::/64", false),
            (b"2001:db8::/32", true),
            (b"2001:db8::/33", true),
            (b"fe80::/10", false),
            (b"8000::/1", false),
            (b"1.2.3.4", false),
        ],
    ),
    (
        b"[::1]",
        &[
            (b"::/1", true),
            (b"::1", true),
            (b"::/64", true),
            (b"::/127", true),
            (b"8000::/1", false),
            (b"1.2.3.4", false),
        ],
    ),
    (
        b"::ffff:1.2.3.4",
        &[
            (b"::/1", true),
            (b"::1", false),
            (b"::/64", true),
            (b"fe80::/10", false),
            (b"8000::/1", false),
            (b"1.2.3.4", false),
        ],
    ),
];

/// IPv6 lookups, sockaddr round-trips, netmask checks, and an over-long label that is rejected
/// without a name-server lookup (replaces retired `AddressLookups`).
#[test]
#[expect(unsafe_code, reason = "round-trips the test's own resolved sockaddr")]
fn ipv6_lookups_and_netmasks_match_system_resolution() {
    start();
    for (host, masks) in IPV6_NETMASK_CASES {
        let mut address = NetworkAddress::new(host, 80, AF_UNSPEC);
        let length = address.get_address_length();
        assert!(length > 0, "failed to resolve {}", text(host));
        assert!(
            address.is_family(AF_INET6),
            "expected IPv6 for {}",
            text(host)
        );
        let printed = address.get_address_as_string(true);
        address.get_address();
        // SAFETY: `bytes()` holds the resolved `sockaddr_storage` valid for `length` bytes.
        let mut round_trip =
            unsafe { NetworkAddress::from_sockaddr(address.bytes().as_ptr().cast(), length) };
        assert_eq!(round_trip.get_address_as_string(true), printed);
        for &(mask, expected) in masks {
            assert_eq!(
                address.is_in_netmask(mask),
                expected,
                "{} in {}",
                text(host),
                text(mask)
            );
        }
    }

    // Scoped link-local address depends on the platform's loopback interface name (`lo` on Linux).
    let mut scoped = NetworkAddress::new(b"fe80::1%lo", 80, AF_UNSPEC);
    let scoped_len = scoped.get_address_length();
    if scoped_len > 0 {
        assert!(scoped.is_family(AF_INET6));
        assert!(scoped.is_in_netmask(b"fe80::/10"));
        assert!(scoped.is_in_netmask(b"8000::/1"));
        assert!(!scoped.is_in_netmask(b"::/1"));
    }

    // Over-long label (> 63 chars) must fail without a lookup.
    let overlong = vec![b'x'; 70];
    let mut unknown = NetworkAddress::new(&overlong, 80, AF_UNSPEC);
    assert_eq!(unknown.get_address_length(), 0);
    assert!(!unknown.is_family(AF_INET));
}

/// Independently probe whether the system resolves `::1` for `SOCK_DGRAM` under `OpenTTD`'s
/// `AI_ADDRCONFIG | AI_PASSIVE` flags and can bind an IPv6 loopback UDP socket.
#[expect(
    unsafe_code,
    reason = "calls system getaddrinfo/freeaddrinfo with AI_ADDRCONFIG | AI_PASSIVE to probe ::1"
)]
fn ipv6_dgram_available() -> bool {
    let mut ai = std::ptr::null_mut();
    // SAFETY: Zero-initialized `addrinfo` is valid; both strings are NUL-terminated static CStrs.
    let rc = unsafe {
        let mut hints: addrinfo = std::mem::zeroed();
        hints.ai_family = AF_UNSPEC;
        hints.ai_socktype = SOCK_DGRAM;
        hints.ai_flags = AI_ADDRCONFIG | AI_PASSIVE;
        system::getaddrinfo(
            c"::1".as_ptr().cast(),
            c"0".as_ptr().cast(),
            &raw const hints,
            &raw mut ai,
        )
    };
    if rc != 0 || ai.is_null() {
        return false;
    }
    let mut resolved_v6 = false;
    let mut cur = ai;
    while !cur.is_null() {
        // SAFETY: `cur` is a live node in the list returned by `getaddrinfo` before `freeaddrinfo`.
        let node = unsafe { &*cur };
        if node.ai_family == AF_INET6 {
            resolved_v6 = true;
            break;
        }
        cur = node.ai_next;
    }
    // SAFETY: `ai` was returned by a successful `getaddrinfo` call and is freed once here.
    unsafe { system::freeaddrinfo(ai) };
    resolved_v6 && std::net::UdpSocket::bind("[::1]:0").is_ok()
}

/// Listening with `SOCK_DGRAM` deduplicates identical addresses, ignores unbindable and over-long
/// hosts, sorts by socket descriptor, binds an ephemeral port, and sets `SO_REUSEPORT` /
/// `IPV6_V6ONLY` (replaces retired `AddressListen(SOCK_DGRAM)`).
#[test]
#[cfg_attr(
    unix,
    expect(unsafe_code, reason = "reads socket options on the test's own sockets")
)]
fn dgram_listening_sockets_deduplicate_order_and_set_socket_options() {
    start();
    let has_ipv6 = ipv6_dgram_available();
    let overlong = vec![b'x'; 70];
    let mut sockets = SocketList::new();
    for host in [
        &b"127.0.0.1"[..],
        b"127.0.0.1",
        b"::1",
        b"192.0.2.1",
        overlong.as_slice(),
    ] {
        NetworkAddress::new(host, 0, AF_UNSPEC).listen(SOCK_DGRAM, &mut sockets);
    }
    assert!(!sockets.is_empty());
    assert!(sockets.len() <= 2);

    let mut last = Socket::INVALID_SOCKET;
    let mut saw_ipv4 = false;
    let mut saw_ipv6 = false;
    for entry in &mut sockets {
        let sock = entry.first;
        if last != Socket::INVALID_SOCKET {
            assert!(
                sock.raw() > last.raw(),
                "socket list not ordered by descriptor"
            );
        }
        last = sock;

        let mut bound = get_sock_address(sock);
        assert_ne!(bound.get_port(), 0);
        let family = entry.second.ss_family();
        if family == AF_INET {
            assert_eq!(bound.get_hostname(), b"127.0.0.1");
            assert!(!saw_ipv4, "127.0.0.1 must not be bound twice");
            saw_ipv4 = true;
        } else {
            assert_eq!(family, AF_INET6);
            assert_eq!(bound.get_hostname(), b"::1");
            assert!(!saw_ipv6, "::1 must not be bound twice");
            saw_ipv6 = true;
        }

        #[cfg(unix)]
        {
            let mut reuse: libc::c_int = 0;
            let mut len = libc::socklen_t::try_from(size_of::<libc::c_int>()).unwrap();
            // SAFETY: Valid descriptor owned by this test; `reuse` and `len` are local.
            let rc = unsafe {
                libc::getsockopt(
                    sock.raw(),
                    libc::SOL_SOCKET,
                    libc::SO_REUSEPORT,
                    (&raw mut reuse).cast(),
                    &raw mut len,
                )
            };
            assert_eq!(rc, 0);
            assert_ne!(reuse, 0);

            if family == AF_INET6 {
                let mut v6only: libc::c_int = 0;
                let mut v6len = libc::socklen_t::try_from(size_of::<libc::c_int>()).unwrap();
                // SAFETY: Valid IPv6 descriptor owned by this test.
                let v6rc = unsafe {
                    libc::getsockopt(
                        sock.raw(),
                        libc::IPPROTO_IPV6,
                        libc::IPV6_V6ONLY,
                        (&raw mut v6only).cast(),
                        &raw mut v6len,
                    )
                };
                assert_eq!(v6rc, 0);
                assert_ne!(v6only, 0);
            }
        }
    }
    assert!(saw_ipv4);
    assert_eq!(
        saw_ipv6, has_ipv6,
        "IPv6 datagram socket must be opened whenever ::1 is bindable"
    );

    for entry in &sockets {
        entry.first.close();
    }
}
