//! The `puyovs-relay` binary serves real ENet, and a net handle logs in.

use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::process::{Child, Command as Process, Stdio};
use std::time::{Duration, Instant};

use puyovs_net::{Command, Event, NetHandle};

struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn the_relay_binary_logs_a_handle_in() {
    let mut child = Process::new(env!("CARGO_BIN_EXE_puyovs-relay"))
        .args(["--bind", "127.0.0.1:0"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("start puyovs-relay");
    let stdout = child.stdout.take().unwrap();
    let _relay = Killed(child);
    let mut line = String::new();
    BufReader::new(stdout).read_line(&mut line).unwrap();
    let addr: SocketAddr = line
        .trim()
        .strip_prefix("listening on ")
        .unwrap_or_else(|| panic!("unexpected first line {line:?}"))
        .parse()
        .unwrap();

    let handle = NetHandle::enet().unwrap();
    handle.send(Command::Connect {
        server: addr.to_string(),
        username: "alice".into(),
        password_md5: puyovs_net::password_md5("secret"),
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < deadline, "timed out logging in");
        match handle.poll() {
            Some(Event::LoggedIn { name, .. }) => {
                assert_eq!(name, "alice");
                break;
            }
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

#[test]
fn the_relay_binary_says_it_is_a_test_fake() {
    let out = Process::new(env!("CARGO_BIN_EXE_puyovs-relay"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("a test fake, not a server port"));
}
