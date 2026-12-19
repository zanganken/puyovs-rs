//! Login and register through the handle, against a scripted server on the
//! loopback Transport. Server replies follow `Client/mainwindow.cpp`
//! (`loginResponse`, `nameDenied`).

mod common;

use common::{SECRET_MD5, ScriptedServer, connect, next_event};
use puyovs_net::packet::{ClientPacket, ServerPacket};
use puyovs_net::transport::LoopbackNetwork;
use puyovs_net::{Command, Event, LoginRejection, NetHandle, UserLevel};

const LOGIN: u8 = 2;
const REGISTER: u8 = 3;
const MOTD: u8 = 8;

fn login_request(id: u32, user: &str) -> ClientPacket {
    ClientPacket::MesServer {
        sender: id,
        subchannel: LOGIN,
        text: format!("{user}|{SECRET_MD5}"),
    }
}

/// Connects `alice` and answers up to her login request.
fn start(net: &LoopbackNetwork) -> (NetHandle, ScriptedServer) {
    let mut server = ScriptedServer::listen(net);
    let handle = NetHandle::spawn(net.client());
    connect(&handle, server.addr(), "alice");
    server.accept(7);
    assert_eq!(next_event(&handle), Event::Connected { id: 7 });
    assert_eq!(server.expect(), login_request(7, "alice"));
    (handle, server)
}

#[test]
fn login_success_sets_the_name_and_asks_for_the_motd() {
    let net = LoopbackNetwork::new();
    let (handle, mut server) = start(&net);

    server.reply(LOGIN, "ok:0");
    assert_eq!(
        server.expect(),
        ClientPacket::Name {
            id: 7,
            name: "alice".into()
        }
    );
    server.send(ServerPacket::NameAccepted {
        name: "alice".into(),
        old_name: String::new(),
    });
    assert_eq!(
        next_event(&handle),
        Event::LoggedIn {
            id: 7,
            name: "alice".into(),
            level: UserLevel::Player
        }
    );
    assert_eq!(
        server.expect(),
        ClientPacket::MesServer {
            sender: 7,
            subchannel: MOTD,
            text: String::new()
        }
    );
}

#[test]
fn a_plain_ok_and_the_staff_levels_also_log_in() {
    for (reply, level) in [
        ("ok", UserLevel::Player),
        ("ok:1", UserLevel::Admin),
        ("ok:2", UserLevel::Moderator),
    ] {
        let net = LoopbackNetwork::new();
        let (handle, mut server) = start(&net);
        server.reply(LOGIN, reply);
        server.expect();
        server.send(ServerPacket::NameAccepted {
            name: "alice".into(),
            old_name: String::new(),
        });
        assert_eq!(
            next_event(&handle),
            Event::LoggedIn {
                id: 7,
                name: "alice".into(),
                level
            },
            "{reply}"
        );
    }
}

#[test]
fn passfail_is_a_wrong_password_and_hangs_up() {
    let net = LoopbackNetwork::new();
    let (handle, mut server) = start(&net);

    server.reply(LOGIN, "passfail");
    assert_eq!(
        next_event(&handle),
        Event::LoginRejected(LoginRejection::WrongPassword)
    );
    server.expect_disconnect();
    assert_eq!(next_event(&handle), Event::Disconnected { requested: true });
}

#[test]
fn temp_banned_reports_the_seconds_left_and_hangs_up() {
    let net = LoopbackNetwork::new();
    let (handle, mut server) = start(&net);

    server.reply(LOGIN, "tempBanned|3600");
    assert_eq!(
        next_event(&handle),
        Event::LoginRejected(LoginRejection::TempBanned { seconds: 3600 })
    );
    server.expect_disconnect();
    assert_eq!(next_event(&handle), Event::Disconnected { requested: true });
}

#[test]
fn namefail_offers_register_which_logs_in_again() {
    let net = LoopbackNetwork::new();
    let (handle, mut server) = start(&net);

    server.reply(LOGIN, "namefail");
    assert_eq!(next_event(&handle), Event::UnknownAccount);

    handle.send(Command::Register);
    assert_eq!(
        server.expect(),
        ClientPacket::MesServer {
            sender: 7,
            subchannel: REGISTER,
            text: format!("alice|{SECRET_MD5}")
        }
    );
    server.reply(REGISTER, "ok");
    assert_eq!(next_event(&handle), Event::Registered);
    assert_eq!(server.expect(), login_request(7, "alice"));

    server.reply(LOGIN, "ok:0");
    server.expect();
    server.send(ServerPacket::NameAccepted {
        name: "alice".into(),
        old_name: String::new(),
    });
    assert!(matches!(next_event(&handle), Event::LoggedIn { .. }));
}

#[test]
fn a_refused_registration_hangs_up() {
    for (reply, rejection) in [
        ("countfail", LoginRejection::TooManyAccounts),
        ("fail", LoginRejection::RegistrationRefused),
    ] {
        let net = LoopbackNetwork::new();
        let (handle, mut server) = start(&net);
        server.reply(LOGIN, "namefail");
        assert_eq!(next_event(&handle), Event::UnknownAccount);
        handle.send(Command::Register);
        server.expect();
        server.reply(REGISTER, reply);
        assert_eq!(next_event(&handle), Event::LoginRejected(rejection));
        server.expect_disconnect();
    }
}

#[test]
fn declining_to_register_hangs_up() {
    let net = LoopbackNetwork::new();
    let (handle, mut server) = start(&net);
    server.reply(LOGIN, "namefail");
    assert_eq!(next_event(&handle), Event::UnknownAccount);

    handle.send(Command::Disconnect);
    server.expect_disconnect();
    assert_eq!(next_event(&handle), Event::Disconnected { requested: true });
}

#[test]
fn a_taken_name_is_retried_with_underscores_up_to_three() {
    let net = LoopbackNetwork::new();
    let (handle, mut server) = start(&net);
    server.reply(LOGIN, "ok:0");

    for name in ["alice", "alice_", "alice__", "alice___"] {
        assert_eq!(
            server.expect(),
            ClientPacket::Name {
                id: 7,
                name: name.into()
            }
        );
        server.send(ServerPacket::NameDenied);
    }
    assert_eq!(
        next_event(&handle),
        Event::LoginRejected(LoginRejection::NameNotAccepted)
    );
    server.expect_disconnect();
}

#[test]
fn a_server_that_never_answers_is_a_failed_connection() {
    let net = LoopbackNetwork::new();
    let handle = NetHandle::spawn(net.client());
    connect(&handle, "10.9.9.9:2424".parse().unwrap(), "alice");
    assert!(matches!(next_event(&handle), Event::ConnectFailed { .. }));
}

#[test]
fn losing_the_server_is_an_unrequested_disconnect() {
    let net = LoopbackNetwork::new();
    let (handle, server) = start(&net);
    drop(server);
    assert_eq!(
        next_event(&handle),
        Event::Disconnected { requested: false }
    );
}
