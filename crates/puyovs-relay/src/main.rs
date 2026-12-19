//! `puyovs-relay`: the dev relay, a test fake for running Rust Clients
//! without the live server. See the library docs for what it imitates.

use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use puyovs_net::transport::{EnetTransport, LEGACY_PORT};
use puyovs_relay::Relay;

/// `PVS_Server`'s `N_MAXCLIENTS`.
const PEER_LIMIT: usize = 1000;

const USAGE: &str = "\
puyovs-relay: the PuyoVS dev relay (a test fake, not a server port).

Copies the public PVS_Server relay (names, channels, messages) and logs in
anyone. No accounts, no ranked. Never expose it as a real server.

Usage: puyovs-relay [--bind ADDR]
  --bind ADDR   UDP address to serve on (default 0.0.0.0:2424; port 0 picks one)

Prints `listening on <addr>` once ready.";

fn main() -> ExitCode {
    let mut bind = SocketAddr::from(([0, 0, 0, 0], LEGACY_PORT));
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => match args.next().map(|a| a.parse()) {
                Some(Ok(addr)) => bind = addr,
                _ => {
                    eprintln!("--bind needs an address like 127.0.0.1:2424\n\n{USAGE}");
                    return ExitCode::FAILURE;
                }
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown argument {other}\n\n{USAGE}");
                return ExitCode::FAILURE;
            }
        }
    }

    let transport = match EnetTransport::server(bind, PEER_LIMIT) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("puyovs-relay: cannot bind {bind}: {e}");
            return ExitCode::FAILURE;
        }
    };
    match transport.local_addr() {
        Ok(addr) => println!("listening on {addr}"),
        Err(_) => println!("listening on {bind}"),
    }
    let mut relay = Relay::new(transport);
    match relay.run(&AtomicBool::new(false)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("puyovs-relay: {e}");
            ExitCode::FAILURE
        }
    }
}
