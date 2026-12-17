//! Interop check against a peer built on C ENet 1.3.6, the version the Legacy
//! Source vendors. This is the one test allowed outside the `puyovs-net`
//! handle seam. It needs the C peer, so it is ignored by default; run it with
//! `crates/puyovs-net/tests/enet-interop/run.sh`, which builds the peer and
//! sets `PUYOVS_ENET_PEER`.

use std::io::{BufRead, BufReader};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use puyovs_net::transport::{EnetTransport, PeerId, Transport, TransportEvent};

const IGNORE: &str = "needs a C ENet 1.3.6 peer: run crates/puyovs-net/tests/enet-interop/run.sh";

/// What the C peer sends once connected: see `enet-interop/peer.c`.
fn c_big_packet() -> Vec<u8> {
    (0..4000u32).map(|i| (i * 7) as u8).collect()
}

fn rust_big_packet() -> Vec<u8> {
    (0..3000u32).map(|i| (i * 13 + 1) as u8).collect()
}

fn c_peer(role: &str, port: u16) -> Child {
    let path = std::env::var("PUYOVS_ENET_PEER").unwrap_or_else(|_| panic!("{IGNORE}"));
    Command::new(path)
        .args([role, &port.to_string()])
        .stdout(Stdio::piped())
        .spawn()
        .expect("start the C ENet peer")
}

fn free_udp_port() -> u16 {
    UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|s| s.local_addr())
        .expect("find a free UDP port")
        .port()
}

/// Runs the exchange described in `peer.c` from the Rust side, through the
/// `Transport` seam only. `peer` is known up front when we dialled out.
fn exchange(transport: &mut dyn Transport, mut peer: Option<PeerId>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut got = Vec::new();
    let expected = [
        b"hello from C".to_vec(),
        c_big_packet(),
        b"echo:hello from Rust".to_vec(),
        [b"echo:".as_slice(), &rust_big_packet()].concat(),
    ];
    let mut bye_sent = false;
    loop {
        assert!(
            Instant::now() < deadline,
            "timed out; got {} packets",
            got.len()
        );
        let Some(event) = transport.poll().expect("poll the transport") else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        match event {
            TransportEvent::Connected(p) => {
                if let Some(known) = peer {
                    assert_eq!(p, known);
                }
                peer = Some(p);
                transport.send(p, b"hello from Rust").unwrap();
                transport.send(p, &rust_big_packet()).unwrap();
            }
            TransportEvent::Received { peer: p, data } => {
                assert_eq!(Some(p), peer);
                got.push(data);
                if got.len() == expected.len() {
                    // Order across the two directions can interleave; within
                    // each direction ENet keeps reliable packets in order.
                    let mut sorted_got = got.clone();
                    let mut sorted_expected = expected.to_vec();
                    sorted_got.sort();
                    sorted_expected.sort();
                    assert_eq!(sorted_got, sorted_expected);
                    let from_c: Vec<_> = got.iter().filter(|d| !d.starts_with(b"echo:")).collect();
                    assert_eq!(from_c, [&expected[0], &expected[1]]);
                    transport.send(p, b"bye").unwrap();
                    bye_sent = true;
                }
            }
            TransportEvent::Disconnected(p) => {
                assert_eq!(Some(p), peer);
                assert!(
                    bye_sent,
                    "the C peer disconnected before the exchange finished"
                );
                return;
            }
        }
    }
}

/// Keeps servicing the transport (so the C peer gets its disconnect ack)
/// until the C peer exits, then checks it reported success.
fn assert_c_peer_succeeded(transport: &mut dyn Transport, mut child: Child) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait for the C peer") {
            break status;
        }
        assert!(Instant::now() < deadline, "the C peer did not exit");
        while transport.poll().expect("poll the transport").is_some() {}
        std::thread::sleep(Duration::from_millis(2));
    };
    assert!(status.success(), "the C peer reported a failure: {status}");
}

fn forward_stdout(stdout: impl std::io::Read + Send + 'static) {
    let mut stdout = BufReader::new(stdout);
    std::thread::spawn(move || std::io::copy(&mut stdout, &mut std::io::stdout()));
}

#[test]
#[ignore = "needs a C ENet 1.3.6 peer: run crates/puyovs-net/tests/enet-interop/run.sh"]
fn rust_client_exchanges_reliable_packets_with_c_enet_server() {
    let port = free_udp_port();
    let mut child = c_peer("server", port);
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "C: listening");
    forward_stdout(stdout);

    let mut transport = EnetTransport::client().expect("create the client host");
    let peer = transport
        .connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
        .expect("start connecting");
    exchange(&mut transport, Some(peer));
    assert_c_peer_succeeded(&mut transport, child);
}

#[test]
#[ignore = "needs a C ENet 1.3.6 peer: run crates/puyovs-net/tests/enet-interop/run.sh"]
fn c_enet_client_exchanges_reliable_packets_with_rust_server() {
    let mut transport = EnetTransport::server(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)), 1)
        .expect("create the server host");
    let port = transport.local_addr().unwrap().port();
    let mut child = c_peer("client", port);
    forward_stdout(child.stdout.take().unwrap());
    exchange(&mut transport, None);
    assert_c_peer_succeeded(&mut transport, child);
}
