//! Dev tasks: `cargo xtask <command>`. Commands (`conformance`, `fetch-assets`, `dist`) land in later tickets.
use std::process::ExitCode;

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some(other) => {
            eprintln!("unknown xtask command: {other}");
            ExitCode::FAILURE
        }
        None => {
            eprintln!("usage: cargo xtask <command>");
            ExitCode::FAILURE
        }
    }
}
