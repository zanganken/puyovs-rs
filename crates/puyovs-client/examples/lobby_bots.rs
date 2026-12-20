//! Fills a dev relay's lobby for a look at the chat dock: a few players who
//! join the lobby, open the prototype's chatrooms and say the prototype's
//! lines (mixed scripts included), then stay until stopped.
//!
//! ```sh
//! puyovs-relay --bind 127.0.0.1:2424 &
//! cargo run -p puyovs-client --example lobby_bots -- 127.0.0.1 [extra players]
//! ```

use puyovs_net::subchannel::channel;
use puyovs_net::version::{ChannelKind, LOBBY};
use puyovs_net::{Command, Event, NetHandle};
use std::time::{Duration, Instant};

fn wait_for(handle: &NetHandle, wanted: impl Fn(&Event) -> bool) -> Option<Event> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        while let Some(event) = handle.poll() {
            if wanted(&event) {
                return Some(event);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

fn log_in(server: &str, name: &str) -> NetHandle {
    let handle = NetHandle::enet().expect("an ENet host");
    handle.send(Command::Connect {
        server: server.into(),
        username: name.into(),
        password_md5: puyovs_net::password_md5("secret"),
    });
    wait_for(&handle, |e| matches!(e, Event::LoggedIn { .. }))
        .unwrap_or_else(|| panic!("{name} could not log in to {server}"));
    handle.send(Command::JoinLobby);
    wait_for(&handle, |e| matches!(e, Event::ChannelJoined { .. }));
    handle
}

fn say(handle: &NetHandle, text: &str) {
    handle.send(Command::SendChannel {
        channel: ChannelKind::Chatroom.channel(LOBBY),
        subchannel: channel::CHAT,
        text: text.into(),
    });
    std::thread::sleep(Duration::from_millis(150));
}

fn main() {
    let mut args = std::env::args().skip(1);
    let server = args.next().unwrap_or_else(|| "127.0.0.1".into());
    let extra: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(0);

    let mira = log_in(&server, "Mira");
    let ollie = log_in(&server, "Ollie");
    let rin = log_in(&server, "Rin");
    let mut others = Vec::new();
    for name in ["Kaz", "Tomo", "Lin", "Ringo_fan", "Rika"] {
        others.push(log_in(&server, name));
    }
    for i in 0..extra {
        others.push(log_in(&server, &format!("Player_{i:02}")));
    }
    for (name, description) in [
        ("Fever", "Fever discussion"),
        ("Français", "Salon francophone"),
        ("日本語", "日本語チャット"),
        ("Tourney", "Weekend cup 🔒"),
    ] {
        ollie.send(Command::CreateChannel {
            channel: ChannelKind::Chatroom.channel(name),
            description: description.into(),
            status: 0,
            lock: false,
            autodestroy: true,
        });
    }
    std::thread::sleep(Duration::from_millis(300));
    say(&mira, "anyone up for fever?");
    say(&ollie, "ranked tsu queue is fast today");
    say(&rin, "gg ありがとう · 감사합니다 · 謝謝 · شكرا");
    println!("bots ready; Ctrl+C to stop");
    loop {
        for handle in [&mira, &ollie, &rin].into_iter().chain(others.iter()) {
            while handle.poll().is_some() {}
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
